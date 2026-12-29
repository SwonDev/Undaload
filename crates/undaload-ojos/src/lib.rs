//! Leer y manejar una web sin enseñarla.
//!
//! Lo hace [Blood Browser](https://github.com/context-dot-dev/blood-browser), un navegador entero en un archivo, sin
//! ventana. Aquí solo ejecuta la página: va en una [`jaula`] sin red, y cada cosa que pide le llega por una [`tuberia`] a
//! la app, que decide si se trae y la trae ella ([`red`]) por el intermediario del navegador, que es quien pone la VPN, Tor
//! y lo de no llegar a la red de casa. Así el cifrado con las webs es siempre el nuestro, y el suyo no se usa.
//!
//! [`Ojos`] solo lee: ni pulsa ni escribe. Cada lectura empieza de cero, sin galletas de la anterior, y lo que no puede leer
//! lo dice pronto para que se abra en el navegador de siempre. [`mesa::Mesa`] se queda con la página abierta para tocarla.
//! Ninguno de los dos entra en ninguna cuenta.

#[cfg(test)]
use undaload_encierro as _;

mod jaula;
mod lectura;
pub mod mesa;
mod red;
mod salida;
mod trafico;
mod tuberia;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use lectura::Que;
pub use red::{Pide, PorElCamino, Recadero, SinTraer, Trae, Traido, Trayendo};
pub use salida::Salida;
use undaload_navega::criba::Criba;
pub use undaload_navega::puerta::Puerta;

/// Lo que sigue abierto sin que se le pida nada.
const REPOSO: Duration = Duration::from_secs(3 * 60);

/// Lo que se ha leído.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leida {
    /// De qué web es. Lo dice la dirección de la que se ha traído, no la página.
    pub sitio: String,
    pub titulo: String,
    /// Lo que se vería, sin lo escondido.
    pub texto: String,
}

/// Una página con cómo está hecha: para reconocer cómo se busca en una web.
///
/// **No es para el asistente.** Aquí va también lo que no se ve, y ahí es donde se esconden las órdenes. A él solo se le da
/// [`Leida`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vista {
    pub leida: Leida,
    /// La dirección de la que se ha traído, después de lo que haya redirigido dentro de su web.
    pub direccion: String,
    /// Como queda después de sus guiones.
    pub html: String,
    /// Lo que han consultado sus guiones y ha contestado datos.
    pub consultas: Vec<Consulta>,
    /// Hay un campo de contraseña a la vista y poco más.
    pub pide_entrar: bool,
}

/// Algo que ha pedido un guion de una página, y lo que le han contestado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consulta {
    pub direccion: String,
    /// Lo que dice ser (`content-type`).
    pub clase: String,
    pub cuerpo: Vec<u8>,
}

/// Un archivo que ha dado una web en vez de una página. Es ajeno: se lee encerrado.
#[derive(Clone, PartialEq, Eq)]
pub struct Documento {
    pub cuerpo: Vec<u8>,
    /// De dónde se ha traído, después de lo que haya redirigido.
    pub direccion: String,
    /// Sus cabeceras `Content-Type` y `Content-Disposition`, tal cual.
    pub tipo: Option<String>,
    pub disposicion: Option<String>,
}

impl Documento {
    pub(crate) fn de(url: &url::Url, traido: &Traido) -> Self {
        let dice = |cual| traido.dice(cual).map(str::to_owned);
        Self {
            cuerpo: traido.cuerpo.clone(),
            direccion: url.to_string(),
            tipo: dice("content-type"),
            disposicion: dice("content-disposition"),
        }
    }
}

impl std::fmt::Debug for Documento {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Documento de {} bytes", self.cuerpo.len())
    }
}

/// Por qué no hay texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinLeer {
    /// Lleva a esta otra web, y de ella no se ha traído nada.
    OtraWeb(String),
    /// No es una página, pero se puede leer: aquí está entero.
    Documento(Documento),
    /// Solo la puede pasar la persona, y en esta dirección.
    Puerta(Puerta, String),
    /// Así no se puede. El motivo es para el diario, y no lleva nada de la página.
    NoPuede(&'static str),
}

/// Con qué se lee.
#[derive(Clone)]
pub struct Con {
    /// El programa.
    pub programa: PathBuf,
    /// Una carpeta con letras en `Library/Fonts`, para manejar una página y para las fotos. Sin ella solo pinta las latinas.
    pub letras: Option<PathBuf>,
    /// En qué idioma se piden las páginas.
    pub idioma: String,
}

/// Quien lee para una conversación. El proceso arranca con la primera lectura y se cierra al soltar esto o a los pocos
/// minutos sin usarlo.
pub struct Ojos {
    con: Con,
    criba: Criba,
    abierto: tokio::sync::Mutex<Option<tuberia::Blood>>,
    usado: Mutex<Instant>,
}

impl std::fmt::Debug for Ojos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ojos")
    }
}

impl Ojos {
    /// Los prepara. No arranca nada.
    #[must_use]
    pub fn nuevos(con: Con, criba: Criba) -> Arc<Self> {
        Arc::new(Self {
            con,
            criba,
            abierto: tokio::sync::Mutex::default(),
            usado: Mutex::new(Instant::now()),
        })
    }

    /// Lee esa página con lo que traiga `red`, en ese `plazo` como mucho. De una en una: la siguiente espera a que acabe
    /// esta.
    ///
    /// # Errors
    /// Si lleva a otra web o si así no se puede leer.
    pub async fn leer(
        self: &Arc<Self>,
        direccion: &str,
        red: &dyn Trae,
        plazo: Duration,
    ) -> Result<Leida, SinLeer> {
        let vista = self.abrir(direccion, red, plazo, Que::Texto).await?;
        Ok(vista.leida)
    }

    /// Como [`Self::leer`], y además cómo está hecha. Con la puerta de una cuenta también contesta, y lo dice.
    ///
    /// # Errors
    /// Si lleva a otra web o si así no se puede leer.
    pub async fn ver(
        self: &Arc<Self>,
        direccion: &str,
        red: &dyn Trae,
        plazo: Duration,
    ) -> Result<Vista, SinLeer> {
        self.abrir(direccion, red, plazo, Que::Entera).await
    }

    async fn abrir(
        self: &Arc<Self>,
        direccion: &str,
        red: &dyn Trae,
        plazo: Duration,
        que: Que,
    ) -> Result<Vista, SinLeer> {
        let direccion = lectura::vale(direccion)?;
        let mut abierto = self.abierto.lock().await;
        let blood = match abierto.take().filter(tuberia::Blood::vive) {
            Some(blood) => blood,
            None => tuberia::Blood::arrancar(&self.con.programa, None, &self.con.idioma)
                .map_err(|_| SinLeer::NoPuede("no arranca"))?,
        };
        let idioma = &self.con.idioma;
        let (vista, sano) =
            lectura::leer(&blood, red, &self.criba, &direccion, idioma, plazo, que).await;
        // Si se ha atascado o no ha cerrado la página, el siguiente empieza con otro.
        if sano && blood.vive() {
            *abierto = Some(blood);
            self.cerrar_luego();
        }
        vista
    }

    /// ¿Hay un proceso abierto ahora?
    pub async fn abierto(&self) -> bool {
        self.abierto.lock().await.is_some()
    }

    fn cerrar_luego(self: &Arc<Self>) {
        let ahora = Instant::now();
        *self.usado.lock().unwrap_or_else(PoisonError::into_inner) = ahora;
        // Sin retenerlo: al acabar la conversación se cierra ya, y no cuando toque esto.
        let suyo: Weak<Self> = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(REPOSO).await;
            let Some(suyo) = suyo.upgrade() else { return };
            let mut abierto = suyo.abierto.lock().await;
            if *suyo.usado.lock().unwrap_or_else(PoisonError::into_inner) == ahora {
                abierto.take();
            }
        });
    }
}

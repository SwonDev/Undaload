//! Red privada con Tor incrustado (`arti-client`, licencia MIT OR Apache-2.0).
//!
//! Este módulo lleva **exclusivamente** las consultas HTTP de búsqueda y las descargas de
//! archivos `.torrent` a través de Tor, con aislamiento de circuito por fuente.
//!
//! **Importante**: el tráfico de datos por **BitTorrent** (descarga y compartición con pares)
//! **NO va por Tor**. El propio Proyecto Tor pide expresamente no cursar tráfico BitTorrent por
//! la red Tor porque satura los nodos de salida y puede filtrar la dirección IP real a través
//! del protocolo del cliente BitTorrent.
//!
//! Garantías de seguridad del transporte:
//! - Arranque perezoso: [`RedPrivada::nueva`] no toca la red ni crea directorios hasta que se
//!   llama a [`RedPrivada::encender`].
//! - Estado persistente (consenso, directorios y guardias) en la carpeta indicada.
//! - Aislamiento de circuito (`IsolationToken`) distinto por cada [`SourceKind`] o etiqueta.
//! - Solo HTTPS con validación normal de certificados (`webpki-roots` + `rustls`), o servicios
//!   `.onion` (donde `http://` está permitido porque Tor cifra y autentica de extremo a extremo).
//! - Resolución DNS **exclusivamente dentro de Tor**: nunca llama a `lookup_host` ni
//!   `getaddrinfo`, y [`HttpTransport::pin`] es un no-op intencionado.
//! - Nunca cae a la red normal en silencio: si Tor no está listo, espera hasta el timeout o
//!   falla con un mensaje claro. Quien sigue por la normal es [`ConAviso`], y solo cuando [`Relevo`] ya ha avisado.
//! - Mientras siga encendida se arregla sola: la lleva [`vigia`], que vuelve a arrancarla si no entra, si se cae, al
//!   despertar el Mac o al cambiar de red.

#[cfg(feature = "tor")]
mod arti;
#[cfg(feature = "tor")]
mod atenta;
#[cfg(feature = "tor")]
mod ensayo;
mod relevo;
#[cfg(feature = "tor")]
mod vigia;
mod vuelta;

#[cfg(feature = "tor")]
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "tor")]
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;

use crate::net::transport::{HttpTransport, MAX_RESPONSE_BYTES, Request, Response, TransportError};
use crate::source::SourceKind;

pub use relevo::{PARA_LEERLO, Relevo, Via};
#[cfg(feature = "tor")]
pub use vigia::Conexion;
#[cfg(feature = "tor")]
use vigia::{Cliente, De, Mal, Motor, Vigia};
pub use vuelta::ConAviso;

/// Timeout por defecto para una petición HTTP cursada por Tor (45 s).
pub const TIMEOUT_TOR_DEFECTO: Duration = Duration::from_secs(45);

/// Máximo de redirecciones seguidas dentro de Tor por petición `get`.
#[cfg(feature = "tor")]
const MAX_REDIRECTS_TOR: usize = 10;

#[cfg(feature = "tor")]
const SIN_LLEGAR: &str = "Tor no ha llegado a estar listo a tiempo; no se usará la red normal";

/// Estado observable del cliente Tor incrustado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EstadoTor {
    /// Tor está apagado (arranque perezoso o apagado explícito).
    Apagada,
    /// Arranque en curso con porcentaje aproximado (`0..=100`).
    Conectando(u8),
    /// Circuito Tor operativo y listo para recibir consultas.
    Lista,
    /// Se ha caído o no ha entrado, y se está volviendo a conectar. Las consultas esperan.
    Volviendo,
    /// No puede, y por qué. Se sigue intentando, cada vez más despacio.
    Fallo(String),
}

impl EstadoTor {
    /// ¿Tor está operativo?
    pub fn esta_lista(&self) -> bool {
        matches!(self, Self::Lista)
    }
}

/// Controlador de red privada con Tor incrustado (`arti-client`).
///
/// La persona la enciende para todas las fuentes o la deja apagada; **nunca** encamina tráfico
/// de compartición BitTorrent por Tor.
#[derive(Clone)]
pub struct RedPrivada {
    inner: Arc<RedPrivadaInner>,
}

struct RedPrivadaInner {
    /// Quien espera a que cambie se entera siempre: el valor y el aviso son lo mismo.
    estado: tokio::sync::watch::Sender<EstadoTor>,
    #[cfg(feature = "tor")]
    carpeta: PathBuf,
    #[cfg(feature = "tor")]
    motor: Arc<dyn Motor>,
    #[cfg(feature = "tor")]
    cliente: Mutex<Option<Arc<dyn Cliente>>>,
    #[cfg(feature = "tor")]
    aislamientos: Mutex<HashMap<String, arti_client::IsolationToken>>,
    /// Se está comprobando si contesta.
    #[cfg(feature = "tor")]
    dudando: std::sync::atomic::AtomicBool,
    /// Las veces que se ha dejado de estar en Tor.
    #[cfg(feature = "tor")]
    caidas: std::sync::atomic::AtomicU32,
    /// La última vez que ha llegado algo por Tor, y la última que se comprobó que iba.
    #[cfg(feature = "tor")]
    oido: Mutex<Option<tokio::time::Instant>>,
    #[cfg(feature = "tor")]
    comprobado: Mutex<Option<tokio::time::Instant>>,
    /// Quien la mantiene encendida. Al soltarlo deja de hacerlo.
    #[cfg(feature = "tor")]
    vigia: Mutex<Option<Vigia>>,
    /// A quién se le cuenta cada cambio, mientras siga encendida.
    #[cfg(feature = "tor")]
    oyentes: Mutex<Vec<Oyente>>,
    /// Por qué interfaz se entra en Tor.
    #[cfg(feature = "tor")]
    donde: Mutex<crate::tor_atado::Donde>,
}

#[cfg(feature = "tor")]
type Oyente = Arc<dyn Fn(EstadoTor) + Send + Sync>;

#[cfg(feature = "tor")]
fn abrir<T>(cerrojo: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RedPrivada {
    /// Crea un controlador Tor perezoso que guardará su estado persistente en `carpeta`.
    /// No inicia conexiones de red hasta llamar a [`Self::encender`].
    pub fn nueva(carpeta: impl Into<PathBuf>) -> Self {
        #[cfg(feature = "tor")]
        {
            Self::con_motor(carpeta, Arc::new(arti::DeVerdad))
        }
        #[cfg(not(feature = "tor"))]
        {
            let _ = carpeta.into();
            Self {
                inner: Arc::new(RedPrivadaInner {
                    estado: tokio::sync::watch::channel(EstadoTor::Apagada).0,
                }),
            }
        }
    }

    #[cfg(feature = "tor")]
    fn con_motor(carpeta: impl Into<PathBuf>, motor: Arc<dyn Motor>) -> Self {
        Self {
            inner: Arc::new(RedPrivadaInner {
                estado: tokio::sync::watch::channel(EstadoTor::Apagada).0,
                carpeta: carpeta.into(),
                motor,
                cliente: Mutex::default(),
                aislamientos: Mutex::default(),
                dudando: std::sync::atomic::AtomicBool::new(false),
                caidas: std::sync::atomic::AtomicU32::new(0),
                oido: Mutex::default(),
                comprobado: Mutex::default(),
                vigia: Mutex::default(),
                oyentes: Mutex::default(),
                donde: Mutex::new(crate::tor_atado::cualquiera()),
            }),
        }
    }

    /// Uno que entra al momento, para probar la app sin salir a Internet. Avisa a `entra` en cada arranque, y cada conexión
    /// la abre `abre` con el servidor al que se va.
    #[cfg(feature = "tor")]
    #[doc(hidden)]
    #[must_use]
    pub fn de_ensayo(
        entra: impl Fn() + Send + Sync + 'static,
        abre: impl Fn(&str) -> tokio::io::DuplexStream + Send + Sync + 'static,
    ) -> Self {
        Self::con_motor(
            PathBuf::new(),
            Arc::new(ensayo::DeEnsayo::nuevo(entra, abre)),
        )
    }

    /// Entra en Tor por la interfaz que diga `donde` en cada momento, y por ninguna otra. Hay que decirlo antes
    /// de encenderla.
    #[cfg(feature = "tor")]
    #[must_use]
    pub fn por(self, donde: crate::tor_atado::Donde) -> Self {
        *abrir(&self.inner.donde) = donde;
        self
    }

    /// Estado actual de la red privada Tor.
    pub fn estado(&self) -> EstadoTor {
        self.inner.estado.borrow().clone()
    }

    /// Enciende el cliente Tor incrustado e informa por `avisar` de cada cambio mientras siga encendido.
    ///
    /// Acaba en cuanto está listo o falla la primera vez. Después sigue encendido y arreglándose solo hasta
    /// [`Self::apagar`], aunque nadie espere: quien se canse a medias no deja nada a medias. Las llamadas a la vez
    /// comparten el mismo arranque.
    ///
    /// # Errors
    /// Si no ha entrado a la primera.
    #[cfg(feature = "tor")]
    pub async fn encender<F>(&self, avisar: F) -> Result<(), String>
    where
        F: Fn(EstadoTor) + Send + Sync + 'static,
    {
        let mut mira = self.inner.estado.subscribe();
        {
            let mut vigia = abrir(&self.inner.vigia);
            let oyente: Oyente = Arc::new(avisar);
            // Lo que se esté haciendo, a quien llega ahora.
            if vigia.is_some() {
                oyente(self.estado());
            }
            abrir(&self.inner.oyentes).push(oyente);
            if vigia.is_none() {
                self.contar(EstadoTor::Conectando(0));
                *vigia = Some(Vigia::empezar(self));
            }
        }
        loop {
            let ahora = mira.borrow_and_update().clone();
            match ahora {
                EstadoTor::Lista => return Ok(()),
                EstadoTor::Fallo(motivo) => return Err(motivo),
                EstadoTor::Volviendo => return Err("está volviendo a conectar".to_owned()),
                EstadoTor::Apagada => return Err("se ha apagado".to_owned()),
                EstadoTor::Conectando(_) => {}
            }
            if mira.changed().await.is_err() {
                return Err("se ha apagado".to_owned());
            }
        }
    }

    /// Versión cuando el crate se compila sin la feature `tor`.
    #[cfg(not(feature = "tor"))]
    pub async fn encender<F>(&self, avisar: F) -> Result<(), String>
    where
        F: Fn(EstadoTor) + Send + Sync + 'static,
    {
        let msg = "Tor incrustado no disponible: compila con la feature `tor`".to_owned();
        self.inner
            .estado
            .send_replace(EstadoTor::Fallo(msg.clone()));
        avisar(EstadoTor::Fallo(msg.clone()));
        Err(msg)
    }

    /// Apaga la red privada, invalida los circuitos en curso y devuelve el estado a
    /// [`EstadoTor::Apagada`]. Quien la estuviera esperando se entera en el acto.
    pub fn apagar(&self) {
        #[cfg(feature = "tor")]
        {
            let mut vigia = abrir(&self.inner.vigia);
            *vigia = None;
            abrir(&self.inner.oyentes).clear();
            abrir(&self.inner.aislamientos).clear();
            *abrir(&self.inner.cliente) = None;
            self.inner.estado.send_replace(EstadoTor::Apagada);
        }
        #[cfg(not(feature = "tor"))]
        self.inner.estado.send_replace(EstadoTor::Apagada);
    }

    /// El Mac ha despertado o está en otra red: lo que hubiera abierto ya no vale. Se vuelve a entrar ahora, sin esperar a
    /// que se note. Apagada no hace nada. Dice si había a quién pedírselo.
    pub fn volver_a_entrar(&self) -> bool {
        #[cfg(feature = "tor")]
        if let Some(vigia) = &*abrir(&self.inner.vigia) {
            vigia.sacudir();
            return true;
        }
        false
    }

    /// Pone el estado y se lo cuenta a quien lo haya pedido.
    #[cfg(feature = "tor")]
    fn contar(&self, nuevo: EstadoTor) {
        self.inner.estado.send_replace(nuevo.clone());
        let oyentes = abrir(&self.inner.oyentes).clone();
        for oyente in oyentes {
            oyente(nuevo.clone());
        }
    }

    /// Para seguir cómo va.
    #[must_use]
    pub fn mirar(&self) -> tokio::sync::watch::Receiver<EstadoTor> {
        self.inner.estado.subscribe()
    }

    /// Mira cómo va y decide por `relevo` qué se hace si no puede. Acaba al apagarlo. `contar` se llama en cada cambio.
    pub fn relevar<F>(&self, relevo: &Relevo, contar: F) -> impl Future<Output = ()> + Send + use<F>
    where
        F: Fn(Via) + Send + Sync + 'static,
    {
        relevo
            .clone()
            .vigilar(self.mirar(), relevo::Aguante::default(), Arc::new(contar))
    }

    /// Lo mismo, sin aguantarle ni dar para leerlo más que `rato`. Solo para las pruebas de la app.
    #[doc(hidden)]
    pub fn relevar_con<F>(
        &self,
        relevo: &Relevo,
        rato: Duration,
        contar: F,
    ) -> impl Future<Output = ()> + Send + use<F>
    where
        F: Fn(Via) + Send + Sync + 'static,
    {
        let aguante = relevo::Aguante {
            entrar: rato,
            volver: rato,
            leerlo: rato,
        };
        relevo
            .clone()
            .vigilar(self.mirar(), aguante, Arc::new(contar))
    }

    /// Nadie puede unir lo que se pida desde ahora con lo de antes: cada uno va por un camino nuevo.
    pub fn identidad_nueva(&self) {
        #[cfg(feature = "tor")]
        abrir(&self.inner.aislamientos).clear();
    }

    /// Lo de esa etiqueta va desde ahora por otro camino, con otra salida.
    pub fn otra_salida(&self, etiqueta: &str) {
        #[cfg(feature = "tor")]
        abrir(&self.inner.aislamientos)
            .retain(|suya, _| suya != etiqueta && *suya != format!("{etiqueta} aparte"));
        #[cfg(not(feature = "tor"))]
        let _ = etiqueta;
    }

    /// Crea un [`TorTransport`] con aislamiento de circuito dedicado a `fuente`.
    pub fn transporte(&self, fuente: SourceKind) -> TorTransport {
        self.transporte_aislado(fuente.id(), TIMEOUT_TOR_DEFECTO)
    }

    /// Crea un [`TorTransport`] con aislamiento de circuito para una etiqueta arbitraria
    /// (p. ej. `"wikidata"` o un indexador Torznab concreto).
    pub fn transporte_aislado(
        &self,
        etiqueta: impl Into<String>,
        timeout: Duration,
    ) -> TorTransport {
        TorTransport {
            #[cfg(feature = "tor")]
            red: self.clone(),
            etiqueta: etiqueta.into(),
            timeout,
            max_response_bytes: MAX_RESPONSE_BYTES,
        }
    }

    /// Una conexión con `servidor` por Tor, con circuitos propios de `etiqueta`. El nombre va tal cual por el
    /// túnel: aquí no se pregunta por él en ningún momento.
    ///
    /// # Errors
    /// [`TransportError::SinTor`] si lo que falla es Tor, y los demás si es el servidor.
    #[cfg(feature = "tor")]
    pub async fn conectar(
        &self,
        etiqueta: &str,
        servidor: &str,
        puerto: u16,
        plazo: Duration,
    ) -> Result<Conexion, TransportError> {
        let limite = tokio::time::Instant::now() + plazo;
        let caducado = || TransportError::Timeout {
            url: servidor.to_owned(),
        };
        loop {
            let cliente = self.esperar_cliente(limite).await?;
            let abrir_una = tokio::time::timeout_at(
                limite,
                self.abrir_pronto(&cliente, etiqueta, servidor, puerto),
            );
            let fin = tokio::select! {
                biased;
                fin = abrir_una => fin,
                // Se ha caído mientras se abría: no se ha llegado a pedir nada, y se abre con el que venga.
                () = self.deja_de_ser(&cliente) => continue,
            };
            let Ok(fin) = fin else {
                self.dudar(&cliente);
                return Err(if self.estado().esta_lista() {
                    caducado()
                } else {
                    TransportError::SinTor(SIN_LLEGAR.to_owned())
                });
            };
            match fin {
                Ok(conexion) => {
                    self.apuntar_acierto();
                    let conexion = atenta::Atenta::nueva(conexion, self, cliente);
                    return Ok(Box::new(conexion));
                }
                Err(mal) if matches!(mal.de, De::ElServidor | De::Duda) => {
                    if mal.de == De::Duda {
                        self.dudar(&cliente);
                    } else {
                        self.apuntar_acierto();
                    }
                    return Err(TransportError::Connect {
                        url: servidor.to_owned(),
                        message: mal.detalle,
                    });
                }
                // Por Tor no se ha llegado a pedir nada: si se está arreglando, se espera a que vuelva.
                Err(mal) => {
                    self.apuntar_fallo(mal);
                    let queda = limite.saturating_duration_since(tokio::time::Instant::now());
                    if queda < Duration::from_millis(300) {
                        return Err(TransportError::SinTor(SIN_LLEGAR.to_owned()));
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
        }
    }

    /// Abre por el camino de esa etiqueta. Si se atasca, lo intenta a la vez por otro y se queda con el primero que
    /// conteste: un nodo lento no se nota, y lo siguiente ya no pasa por él.
    #[cfg(feature = "tor")]
    async fn abrir_pronto(
        &self,
        cliente: &Arc<dyn Cliente>,
        etiqueta: &str,
        servidor: &str,
        puerto: u16,
    ) -> Result<Conexion, Mal> {
        use futures::StreamExt as _;
        /// Lo que se le deja a un camino antes de probar otro. Lo normal es que conteste en uno o dos segundos.
        const SE_ATASCA: Duration = Duration::from_secs(7);
        // A un servicio de Tor se llega dando más vueltas: por otro camino habría que darlas todas otra vez.
        let otros = if servidor.ends_with(".onion") { 0 } else { 2 };
        let suya = self.token_aislamiento(etiqueta);
        let intento =
            |aislada| async move { (aislada, cliente.abrir(aislada, servidor, puerto).await) };
        let mut en_marcha = futures::stream::FuturesUnordered::new();
        en_marcha.push(intento(suya));
        let mut van = 0;
        loop {
            let atasco = async {
                if van < otros {
                    tokio::time::sleep(SE_ATASCA).await;
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                Some((aislada, fin)) = en_marcha.next() => match fin {
                    Ok(conexion) => {
                        if aislada != suya {
                            abrir(&self.inner.aislamientos).insert(etiqueta.to_owned(), aislada);
                        }
                        return Ok(conexion);
                    }
                    // Otro camino sigue intentándolo.
                    Err(_) if !en_marcha.is_empty() => {}
                    // No se ha llegado a pedir nada, y por otra salida puede que sí se llegue.
                    Err(mal) if mal.de == De::Duda && van < otros => {
                        van += 1;
                        en_marcha.push(intento(arti_client::IsolationToken::new()));
                    }
                    Err(mal) => return Err(mal),
                },
                () = atasco => {
                    van += 1;
                    // A la vez se mira si es cosa de Tor: así, si se ha caído, se sabe antes de que se note.
                    self.dudar(cliente);
                    en_marcha.push(intento(arti_client::IsolationToken::new()));
                }
            }
        }
    }

    /// Nadie contesta, y puede ser la web o puede ser Tor. Se prueba con una que siempre está: si tampoco, se ha caído, y se
    /// vuelve a entrar ya, sin esperar a que falle nada más.
    #[cfg(feature = "tor")]
    fn dudar(&self, cliente: &Arc<dyn Cliente>) {
        use std::sync::atomic::Ordering;
        if self.inner.dudando.swap(true, Ordering::AcqRel) {
            return;
        }
        let (red, cliente) = (self.clone(), cliente.clone());
        tokio::spawn(async move {
            let va = vigia::llega_a_alguna_parte(&*cliente).await;
            red.inner.dudando.store(false, Ordering::Release);
            // Si entretanto se ha vuelto a entrar, lo que se ha mirado es el de antes.
            if !red.sigue_siendo(&cliente) {
                return;
            }
            if va {
                *abrir(&red.inner.comprobado) = Some(tokio::time::Instant::now());
                red.apuntar_acierto();
            } else if let Some(vigia) = &*abrir(&red.inner.vigia) {
                vigia.se_ha_caido(Mal::sin_tor(
                    "no contesta a tiempo",
                    &"ningún camino contesta",
                ));
            }
        });
    }

    /// ¿Es con el que se está saliendo ahora?
    #[cfg(feature = "tor")]
    fn sigue_siendo(&self, cliente: &Arc<dyn Cliente>) -> bool {
        let ahora = abrir(&self.inner.cliente);
        ahora.as_ref().is_some_and(|c| Arc::ptr_eq(c, cliente))
    }

    /// Acaba cuando ya no se sale con él.
    #[cfg(feature = "tor")]
    async fn deja_de_ser(&self, cliente: &Arc<dyn Cliente>) {
        let mut mira = self.inner.estado.subscribe();
        while self.sigue_siendo(cliente) {
            if mira.changed().await.is_err() {
                return;
            }
        }
    }

    #[cfg(feature = "tor")]
    fn apuntar_fallo(&self, mal: Mal) {
        if let Some(vigia) = &*abrir(&self.inner.vigia) {
            vigia.ha_fallado(mal);
        }
    }

    #[cfg(feature = "tor")]
    fn apuntar_acierto(&self) {
        if let Some(vigia) = &*abrir(&self.inner.vigia) {
            vigia.ha_ido_bien();
        }
    }

    #[cfg(feature = "tor")]
    fn token_aislamiento(&self, etiqueta: &str) -> arti_client::IsolationToken {
        *abrir(&self.inner.aislamientos)
            .entry(etiqueta.to_owned())
            .or_insert_with(arti_client::IsolationToken::new)
    }

    /// Espera a que Tor esté listo. Si está apagado, lo dice en el acto; si no podía, se prueba otra vez.
    #[cfg(feature = "tor")]
    async fn esperar_cliente(
        &self,
        limite: tokio::time::Instant,
    ) -> Result<Arc<dyn Cliente>, TransportError> {
        let mut mira = self.inner.estado.subscribe();
        let mut pedido = false;
        loop {
            let ahora = mira.borrow_and_update().clone();
            match ahora {
                EstadoTor::Lista => {
                    if let Some(cliente) = abrir(&self.inner.cliente).clone() {
                        return Ok(cliente);
                    }
                }
                EstadoTor::Apagada => {
                    return Err(TransportError::SinTor(
                        "Tor está apagado. Enciende la búsqueda privada para usarlo: sin avisarte no se pregunta por tu conexión normal".to_owned(),
                    ));
                }
                EstadoTor::Fallo(_) if !pedido => {
                    pedido = true;
                    if let Some(vigia) = &*abrir(&self.inner.vigia) {
                        vigia.preguntan();
                    }
                }
                EstadoTor::Fallo(motivo) => {
                    return Err(TransportError::SinTor(format!(
                        "Tor no está disponible ({motivo}); no se usará la red normal"
                    )));
                }
                EstadoTor::Conectando(_) | EstadoTor::Volviendo => {}
            }
            if !matches!(
                tokio::time::timeout_at(limite, mira.changed()).await,
                Ok(Ok(()))
            ) {
                return Err(TransportError::SinTor(SIN_LLEGAR.to_owned()));
            }
        }
    }
}

/// Transporte [`HttpTransport`] que cursa todas sus peticiones exclusivamente por [`RedPrivada`].
///
/// Cada instancia lleva un identificador de aislamiento (`etiqueta`), de modo que dos fuentes
/// distintas nunca comparten circuito Tor. El DNS se resuelve exclusivamente dentro de Tor y el
/// tráfico BitTorrent nunca pasa por aquí.
#[derive(Clone)]
#[cfg_attr(
    not(feature = "tor"),
    expect(dead_code, reason = "sin Tor no se guarda ni se pide nada")
)]
pub struct TorTransport {
    #[cfg(feature = "tor")]
    red: RedPrivada,
    etiqueta: String,
    timeout: Duration,
    max_response_bytes: usize,
}

impl TorTransport {
    #[cfg(feature = "tor")]
    async fn ejecutar_una(
        &self,
        request: &Request,
        url_actual: &str,
        limit: usize,
    ) -> Result<Response, TransportError> {
        let caidas = || {
            self.red
                .inner
                .caidas
                .load(std::sync::atomic::Ordering::Acquire)
        };
        let antes = caidas();
        let fin = self.preguntar(request, url_actual, limit).await;
        match fin {
            // Se ha caído con ella a medias: la culpa no es de la web, y se puede volver a preguntar.
            Err(e) if request.cuerpo.is_none() && caidas() != antes => {
                Err(TransportError::SinTor(e.to_string()))
            }
            fin => fin,
        }
    }

    #[cfg(feature = "tor")]
    async fn preguntar(
        &self,
        request: &Request,
        url_actual: &str,
        limit: usize,
    ) -> Result<Response, TransportError> {
        /// Lo que se espera a que una web empiece a contestar antes de preguntarle también por otro camino.
        const NO_CONTESTA: Duration = Duration::from_secs(12);
        let una = self.empezar(&self.etiqueta, request, url_actual);
        // Lo que manda algo no se repite, y a un servicio de Tor se tarda en llegar.
        let repetible = request.cuerpo.is_none() && validar_url_tor(url_actual)?.2;
        if !repetible {
            return leer_todo(una.await?, url_actual, self.timeout, limit).await;
        }
        let otra = async {
            tokio::time::sleep(NO_CONTESTA).await;
            let aparte = format!("{} aparte", self.etiqueta);
            self.empezar(&aparte, request, url_actual).await
        };
        let (mut una, mut otra) = (std::pin::pin!(una), std::pin::pin!(otra));
        let empezada = tokio::select! {
            biased;
            fin = &mut una => fin,
            fin = &mut otra => match fin {
                Ok(suya) => Ok(suya),
                // La primera sigue en ello.
                Err(_) => una.await,
            },
        };
        leer_todo(empezada?, url_actual, self.timeout, limit).await
    }

    /// Conecta por el camino de `etiqueta`, pide y espera a que empiece a contestar.
    #[cfg(feature = "tor")]
    async fn empezar(
        &self,
        etiqueta: &str,
        request: &Request,
        url_actual: &str,
    ) -> Result<hyper::Response<hyper::body::Incoming>, TransportError> {
        let (host, port, usa_tls, path_y_query) = validar_url_tor(url_actual)?;
        let data_stream = self
            .red
            .conectar(etiqueta, &host, port, self.timeout)
            .await
            .map_err(|e| {
                let url = crate::net::client::sanitizar_url(url_actual);
                match e {
                    TransportError::Timeout { .. } => TransportError::Timeout { url },
                    TransportError::Connect { message, .. } => TransportError::Connect {
                        url,
                        message: format!("Tor connect: {message}"),
                    },
                    // Lo de no tener Tor listo ya se explica solo.
                    e => e,
                }
            })?;

        let host_header = if (usa_tls && port == 443) || (!usa_tls && port == 80) {
            host.clone()
        } else {
            format!("{host}:{port}")
        };

        let metodo = if request.cuerpo.is_some() {
            hyper::Method::POST
        } else {
            hyper::Method::GET
        };
        let mut builder = hyper::Request::builder()
            .method(metodo)
            .uri(&path_y_query)
            .header(hyper::header::HOST, host_header)
            .header(hyper::header::ACCEPT_ENCODING, "identity")
            .header(hyper::header::CONNECTION, "close");

        let con_nombre = crate::net::nombre::hay_que_decirlo(&host, &self.etiqueta);
        let mut tiene_ua = false;
        for (nombre, valor) in &request.headers {
            if nombre.eq_ignore_ascii_case("host")
                || nombre.eq_ignore_ascii_case("accept-encoding")
                || nombre.eq_ignore_ascii_case("connection")
            {
                continue;
            }
            if nombre.eq_ignore_ascii_case("user-agent") {
                if !con_nombre {
                    continue;
                }
                tiene_ua = true;
            }
            builder = builder.header(nombre.as_str(), valor.as_str());
        }
        if con_nombre && !tiene_ua {
            builder = builder.header(hyper::header::USER_AGENT, crate::agente());
        }

        if let Some(cuerpo) = &request.cuerpo {
            builder = builder
                .header(hyper::header::CONTENT_TYPE, "application/json")
                .header(hyper::header::CONTENT_LENGTH, cuerpo.len());
        }
        let cuerpo = request.cuerpo.clone().unwrap_or_default();
        let http_req = builder
            .body(http_body_util::Full::new(bytes::Bytes::from(cuerpo)))
            .map_err(|e| TransportError::Other(format!("petición HTTP inválida: {e}")))?;

        let resp = if usa_tls {
            let tls_cfg = configuracion_tls()?;
            let connector = tokio_rustls::TlsConnector::from(tls_cfg);
            let server_name = rustls::pki_types::ServerName::try_from(host.clone())
                .map_err(|e| TransportError::Other(format!("nombre TLS inválido: {e}")))?;
            let tls_stream =
                tokio::time::timeout(self.timeout, connector.connect(server_name, data_stream))
                    .await
                    .map_err(|_| TransportError::Timeout {
                        url: crate::net::client::sanitizar_url(url_actual),
                    })?
                    .map_err(|e| TransportError::Connect {
                        url: crate::net::client::sanitizar_url(url_actual),
                        message: format!("TLS por Tor: {e}"),
                    })?;
            enviar_http1(tls_stream, http_req, url_actual, self.timeout).await?
        } else {
            enviar_http1(data_stream, http_req, url_actual, self.timeout).await?
        };
        Ok(resp)
    }

    #[cfg(feature = "tor")]
    async fn ejecutar(
        &self,
        request: Request,
        seguir_redirecciones: bool,
    ) -> Result<Response, TransportError> {
        let limit = request
            .max_response_bytes
            .unwrap_or(self.max_response_bytes);
        let mut actual = request.url.clone();
        for salto in 0..=MAX_REDIRECTS_TOR {
            let resp = self.ejecutar_una(&request, &actual, limit).await?;
            if !seguir_redirecciones || !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
                return Ok(resp);
            }
            if salto == MAX_REDIRECTS_TOR {
                return Err(TransportError::Other(
                    "demasiadas redirecciones por Tor".to_owned(),
                ));
            }
            let Some(location) = resp.header("location").map(str::trim) else {
                return Ok(resp);
            };
            if location.to_ascii_lowercase().starts_with("magnet:") {
                return Ok(resp);
            }
            let base = reqwest::Url::parse(&actual)
                .map_err(|e| TransportError::Other(format!("URL base inválida: {e}")))?;
            let siguiente = base
                .join(location)
                .map_err(|e| TransportError::Other(format!("redirección inválida: {e}")))?;
            actual = siguiente.to_string();
            // Valida el destino de la redirección (bloquea degradación a http:// fuera de .onion o IPs locales).
            validar_url_tor(&actual)?;
        }
        Err(TransportError::Other(
            "demasiadas redirecciones por Tor".to_owned(),
        ))
    }

    #[cfg(not(feature = "tor"))]
    async fn ejecutar(
        &self,
        request: Request,
        _seguir_redirecciones: bool,
    ) -> Result<Response, TransportError> {
        let _ = validar_url_tor(&request.url)?;
        Err(TransportError::Other(
            "Tor incrustado no disponible: compila con la feature `tor` (nunca se cae a la red normal en silencio)".to_owned(),
        ))
    }
}

#[cfg(feature = "tor")]
fn configuracion_tls() -> Result<Arc<rustls::ClientConfig>, TransportError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| TransportError::Other(format!("configuración TLS inválida: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Lo que se espera a un cuerpo del que ya han llegado `llegado` bytes: `timeout`, y más según avanza. Uno grande que
/// baja bien no se corta; uno que llega a gotas, sí.
#[cfg(feature = "tor")]
fn plazo_del_cuerpo(timeout: Duration, llegado: usize) -> Duration {
    /// Bytes por segundo. Por debajo no está bajando: gotea.
    const GOTEO: u64 = 4 * 1024;
    timeout + Duration::from_millis(llegado as u64 * 1000 / GOTEO)
}

#[cfg(feature = "tor")]
async fn enviar_http1<S>(
    stream: S,
    req: hyper::Request<http_body_util::Full<bytes::Bytes>>,
    url: &str,
    timeout: Duration,
) -> Result<hyper::Response<hyper::body::Incoming>, TransportError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, conn) =
        tokio::time::timeout(timeout, hyper::client::conn::http1::handshake(io))
            .await
            .map_err(|_| TransportError::Timeout {
                url: crate::net::client::sanitizar_url(url),
            })?
            .map_err(|e| TransportError::Connect {
                url: crate::net::client::sanitizar_url(url),
                message: format!("handshake HTTP por Tor: {e}"),
            })?;

    tokio::spawn(async move {
        let _ = conn.await;
    });

    tokio::time::timeout(timeout, sender.send_request(req))
        .await
        .map_err(|_| TransportError::Timeout {
            url: crate::net::client::sanitizar_url(url),
        })?
        .map_err(|e| TransportError::Connect {
            url: crate::net::client::sanitizar_url(url),
            message: format!("respuesta HTTP por Tor: {e}"),
        })
}

#[cfg(feature = "tor")]
async fn leer_todo(
    response: hyper::Response<hyper::body::Incoming>,
    url: &str,
    timeout: Duration,
    limit: usize,
) -> Result<Response, TransportError> {
    use http_body_util::BodyExt;

    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or("").to_owned()))
        .collect();

    let mut body_stream = response.into_body();
    let mut body = Vec::new();
    let desde = tokio::time::Instant::now();
    while let Some(frame_res) = tokio::time::timeout_at(
        (tokio::time::Instant::now() + timeout).min(desde + plazo_del_cuerpo(timeout, body.len())),
        body_stream.frame(),
    )
    .await
    .map_err(|_| TransportError::Timeout {
        url: crate::net::client::sanitizar_url(url),
    })? {
        let frame = frame_res
            .map_err(|e| TransportError::Other(format!("lectura de cuerpo por Tor: {e}")))?;
        if let Ok(chunk) = frame.into_data() {
            if body.len().saturating_add(chunk.len()) > limit {
                return Err(TransportError::ResponseTooLarge {
                    url: crate::net::client::sanitizar_url(url),
                    limit,
                });
            }
            body.extend_from_slice(&chunk);
        }
    }

    Ok(Response {
        status,
        headers,
        body,
    })
}

/// Valida que una URL pueda cursarse por Tor:
/// - Solo `https://` en la web normal (con validación normal de certificados TLS).
/// - `http://` o `https://` para servicios `.onion`.
/// - Rechaza hosts locales/privados (`localhost`, `127.0.0.1`, `.local`, rangos privados).
///
/// Devuelve `(host, puerto, usa_tls, path_y_query)`.
pub(crate) fn validar_url_tor(url: &str) -> Result<(String, u16, bool, String), TransportError> {
    let parsed = reqwest::Url::parse(url.trim())
        .map_err(|e| TransportError::Other(format!("URL inválida para Tor: {e}")))?;
    let Some(host) = parsed.host_str() else {
        return Err(TransportError::Other("URL sin host para Tor".to_owned()));
    };
    let host_limpio = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let es_onion = host_limpio.to_ascii_lowercase().ends_with(".onion");
    if crate::net::client::url_es_local(url) {
        return Err(TransportError::Other(format!(
            "dirección local/privada bloqueada en Tor: {}",
            crate::net::client::sanitizar_url(url)
        )));
    }
    let usa_tls = match parsed.scheme() {
        "https" => true,
        "http" if es_onion => false,
        "http" => {
            return Err(TransportError::Other(format!(
                "solo HTTPS o servicios .onion permitidos por Tor: {}",
                crate::net::client::sanitizar_url(url)
            )));
        }
        otro => {
            return Err(TransportError::Other(format!(
                "esquema `{otro}` no permitido por Tor"
            )));
        }
    };
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if usa_tls { 443 } else { 80 });
    let mut path_y_query = parsed.path().to_owned();
    if path_y_query.is_empty() {
        path_y_query.push('/');
    }
    if let Some(q) = parsed.query() {
        path_y_query.push('?');
        path_y_query.push_str(q);
    }
    Ok((host_limpio, port, usa_tls, path_y_query))
}

#[async_trait]
impl HttpTransport for TorTransport {
    async fn get(&self, request: Request) -> Result<Response, TransportError> {
        self.ejecutar(request, true).await
    }

    async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
        self.ejecutar(request, false).await
    }

    /// **Sin resolución DNS local**: siempre devuelve `Ok(None)` para impedir que
    /// `SourceClient` invoque `getaddrinfo`/`lookup_host` fuera de Tor.
    async fn resolver_y_verificar_publico(
        &self,
        _host: &str,
        _port: u16,
    ) -> Result<Option<std::net::SocketAddr>, TransportError> {
        Ok(None)
    }

    /// No-op intencionado: no se fija una IP local/DoH sobre un circuito Tor.
    fn pin(&self, _host: &str, _ip: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Se apuntaba el fallo en ninguna parte y Tor arrancaba con sus carpetas abiertas a los demás usuarios.
    #[cfg(all(target_os = "macos", feature = "tor"))]
    #[tokio::test]
    async fn sin_cerrar_sus_carpetas_a_los_demas_tor_no_arranca() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("undaload-tor-abierta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        use super::arti::cerrar_a_los_demas;
        let estado = dir.join("estado");
        std::fs::create_dir_all(&estado).unwrap();
        std::fs::set_permissions(&estado, std::fs::Permissions::from_mode(0o755)).unwrap();
        cerrar_a_los_demas(&estado).unwrap();
        let modo = std::fs::metadata(&estado).unwrap().permissions().mode();
        assert_eq!(modo & 0o777, 0o700);
        std::fs::set_permissions(&estado, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Con esta marca, macOS no deja cambiarle los permisos ni a su dueño.
        let marcar = |marca: &str| {
            let orden = std::process::Command::new("/usr/bin/chflags")
                .arg(marca)
                .arg(&estado)
                .status();
            assert!(orden.unwrap().success());
        };
        marcar("uchg");
        let red = RedPrivada::nueva(&dir);
        let fin = red.encender(|_| {}).await;
        marcar("nouchg");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(fin.is_err_and(|e| e.contains("permisos")));
        assert!(matches!(red.estado(), EstadoTor::Fallo(_)));
    }

    #[test]
    fn arranque_perezoso_y_apagado() {
        let dir = std::env::temp_dir().join(format!("undaload-tor-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let red = RedPrivada::nueva(&dir);
        assert_eq!(red.estado(), EstadoTor::Apagada);
        assert!(!dir.exists(), "nueva() no debe tocar disco ni red");
        red.apagar();
        assert_eq!(red.estado(), EstadoTor::Apagada);
    }
}

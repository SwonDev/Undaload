//! El proxy de la persona: qué va por él, cuándo, y qué se hace si falla. Cómo se habla con uno está en
//! `undaload_sources::net::proxy`, y allí está también la regla de lo que pasa con una VPN o con Tor.

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_sources::net::proxy::{self as red, Clase, Fallo};

use crate::errores::Sujeto;
use crate::preferencias::Preferencias;
use crate::runtime::{self, Evento, LLAVERO};
use crate::state::{Dialogo, State, Tono};

/// Cómo se llama su contraseña en el Llavero.
pub(crate) const CUENTA: &str = "proxy-de-salida";
/// Cada cuánto se mira si ha vuelto.
const ENTRE_INTENTOS: std::time::Duration = std::time::Duration::from_secs(15);

/// Lo que se guarda en los ajustes. La contraseña no: está en el Llavero.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proxy {
    pub encendido: bool,
    pub socks: bool,
    pub servidor: String,
    pub puerto: u16,
    /// Vacío si no pide cuenta.
    pub usuario: String,
    /// También los torrents, con lo que pierden por el camino.
    pub torrents: bool,
}

impl Proxy {
    #[must_use]
    pub fn hay(&self) -> bool {
        !self.servidor.is_empty() && self.puerto != 0
    }

    /// «proxy.ejemplo:1080».
    #[must_use]
    pub fn donde(&self) -> String {
        format!("{}:{}", self.servidor, self.puerto)
    }

    fn con(&self, clave: Option<&str>) -> red::Proxy {
        red::Proxy {
            clase: if self.socks {
                Clase::Socks5
            } else {
                Clase::Http
            },
            servidor: self.servidor.clone(),
            puerto: self.puerto,
            cuenta: clave.map(|c| (self.usuario.clone(), c.to_owned())),
        }
    }
}

/// Lo que se sabe de su contraseña.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum Clave {
    /// Aún no se ha leído, o no se ha podido: no sale nada.
    #[default]
    SinLeer,
    Leida(String),
}

impl std::fmt::Debug for Clave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SinLeer => "SinLeer",
            Self::Leida(_) => "Leida",
        })
    }
}

/// Por dónde sale cada cosa; nada es por cualquier sitio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Salidas {
    pub torrents: Option<String>,
    /// Lo que no son torrents, si no va por la misma.
    pub propia: Option<String>,
}

impl Salidas {
    /// La de búsquedas, fichas, descargas directas y todo lo que pide la propia app.
    pub(crate) fn de_la_app(&self) -> Option<String> {
        self.propia.clone().or_else(|| self.torrents.clone())
    }
}

/// Lo que toca con esos ajustes.
pub(crate) fn salidas(p: &Preferencias, clave: &Clave) -> Salidas {
    let vpn = Some(p.interfaz.clone()).filter(|i| !i.trim().is_empty());
    if !p.proxy.encendido || p.interfaz == RED_POR_ELEGIR {
        return Salidas {
            torrents: vpn,
            propia: None,
        };
    }
    let por = match clave {
        _ if p.proxy.usuario.is_empty() => red::poner(p.proxy.con(None), vpn.clone()),
        Clave::Leida(clave) => red::poner(p.proxy.con(Some(clave)), vpn.clone()),
        Clave::SinLeer => red::SIN_LISTO.to_owned(),
    };
    Salidas {
        torrents: if p.proxy.torrents {
            Some(por.clone())
        } else {
            vpn
        },
        propia: Some(por),
    }
}

/// Fija por dónde sale todo desde ahora mismo: lo que iba por otro sitio se corta antes de volver. Dice si cambia algo
/// para los torrents.
pub(crate) fn fijar(s: &mut State, p: &Preferencias) -> bool {
    let nuevas = salidas(p, &s.entorno.clave_proxy);
    let cambian = s
        .entorno
        .motores()
        .fijar_red(nuevas.torrents.clone(), nuevas.propia.clone());
    s.entorno.salida.elegir(nuevas.de_la_app());
    let antes = std::mem::replace(&mut s.entorno.proxy_puesto, nuevas.propia);
    if antes != s.entorno.proxy_puesto {
        s.fallo_proxy = None;
        if let Some(antes) = antes {
            red::quitar(&antes);
        }
        vigilar(s);
    }
    cambian
}

/// Avisa de cuándo falla y de cuándo vuelve.
pub(crate) fn vigilar(s: &State) {
    let Some(por) = s.entorno.proxy_puesto.clone() else {
        return;
    };
    let Some(mut mira) = red::mirar(&por) else {
        return;
    };
    let buzon = s.entorno.buzon();
    let motores = s.entorno.motores();
    s.entorno.lanzar(async move {
        let mut antes = None;
        loop {
            let ahora = *mira.borrow_and_update();
            if ahora != antes {
                antes = ahora;
                buzon.enviar(Evento::FallaElProxy(por.clone(), ahora));
                if ahora.is_none() {
                    motores.hay_red();
                }
            }
            if ahora.is_some() {
                // Nadie lo va a decir si no se prueba: las búsquedas esperan a la persona.
                tokio::select! {
                    fin = mira.changed() => if fin.is_err() { return },
                    () = tokio::time::sleep(ENTRE_INTENTOS) => {
                        let _ = red::comprobar(&por).await;
                    }
                }
            } else if mira.changed().await.is_err() {
                return;
            }
        }
    });
}

/// Después de [`fijar`], pone en marcha lo que toca.
fn aplicar(s: &mut State) {
    let p = s.preferencias.clone();
    let torrents = fijar(s, &p);
    runtime::al_cambiar_la_salida(s, torrents, runtime::Sale::PorElProxy);
}

/// Ha llegado su contraseña del Llavero.
pub(crate) fn clave_leida(s: &mut State, clave: Option<String>) {
    let Some(clave) = clave else { return };
    s.entorno.clave_proxy = Clave::Leida(clave);
    if s.preferencias.proxy.encendido {
        aplicar(s);
    }
}

/// Falla o ha vuelto.
pub(crate) fn falla(s: &mut State, por: &str, fallo: Option<Fallo>) {
    if s.entorno.proxy_puesto.as_deref() != Some(por) {
        return;
    }
    let antes = std::mem::replace(&mut s.fallo_proxy, fallo);
    match (antes, fallo) {
        (None, Some(f)) => s.avisar_de(
            Tono::Mal(Sujeto::LaApp),
            crate::formato::mayuscula(f.dicho()),
            t!("No sale nada hasta que vuelva. Las descargas seguirán solas"),
        ),
        (Some(_), None) => s.avisar(Tono::Bien, t!("El proxy ya contesta")),
        _ => {}
    }
}

/// Lo que hay que saber de él ahora, para su fila.
pub(crate) fn como_va(s: &State) -> String {
    let p = &s.preferencias.proxy;
    if !p.hay() {
        return t!("Para que las búsquedas y las descargas directas salgan por otro servidor")
            .to_owned();
    }
    let donde = p.donde();
    if !p.encendido {
        return tf!("Apagado. Está puesto {donde}");
    }
    if s.entorno.proxy_puesto.as_deref() == Some(red::SIN_LISTO) {
        return t!("No sale nada: no se ha podido leer su contraseña del Llavero").to_owned();
    }
    match s.fallo_proxy {
        Some(f) => tf!("No sale nada: {}", f.dicho()),
        None if p.torrents => tf!("Todo sale por {donde}; si falla, no sale nada"),
        None => tf!("Todo menos los torrents sale por {donde}; si falla, no sale nada"),
    }
}

/// Lo que se está escribiendo.
#[derive(Clone, Debug)]
pub struct Cuadro {
    pub socks: bool,
    pub servidor: TextEdit,
    pub puerto: TextEdit,
    pub usuario: TextEdit,
    pub clave: TextEdit,
    pub torrents: bool,
    pub probando: bool,
    pub fallo: Option<String>,
}

/// Abre el cuadro con lo que haya puesto.
pub fn abrir(s: &mut State) {
    let p = &s.preferencias.proxy;
    let puerto = if p.puerto == 0 {
        String::new()
    } else {
        p.puerto.to_string()
    };
    let cuadro = Cuadro {
        socks: p.socks,
        servidor: TextEdit::new(p.servidor.clone()),
        puerto: TextEdit::new(puerto),
        usuario: TextEdit::new(p.usuario.clone()),
        clave: TextEdit::new("").secure(),
        torrents: p.torrents,
        probando: false,
        fallo: None,
    };
    s.abrir(Dialogo::Proxy(Box::new(cuadro)));
}

/// «socks5://ana:clave@proxy.ejemplo:1080», como lo dan muchos sitios, repartido en su hueco.
fn repartir(c: &mut Cuadro) {
    let texto = c.servidor.text.trim().to_owned();
    let (clase, resto) = match texto.split_once("://") {
        Some((clase, resto)) => (Some(clase.to_ascii_lowercase()), resto),
        None => (None, texto.as_str()),
    };
    if let Some(clase) = &clase {
        c.socks = clase.starts_with("socks");
    }
    let resto = resto.trim_end_matches('/');
    let (cuenta, donde) = match resto.rsplit_once('@') {
        Some((cuenta, donde)) => (Some(cuenta), donde),
        None => (None, resto),
    };
    if let Some(cuenta) = cuenta {
        let (usuario, clave) = cuenta.split_once(':').unwrap_or((cuenta, ""));
        c.usuario = TextEdit::new(usuario);
        c.clave = TextEdit::new(clave).secure();
    }
    // Una IPv6 lleva dos puntos dentro: solo con corchetes se sabe cuál es el puerto.
    let con_puerto = donde
        .rsplit_once(':')
        .filter(|(s, p)| (!s.contains(':') || s.ends_with(']')) && p.parse::<u16>().is_ok());
    if let Some((servidor, puerto)) = con_puerto {
        c.puerto = TextEdit::new(puerto);
        c.servidor = TextEdit::new(servidor);
    } else {
        c.servidor = TextEdit::new(donde);
    }
}

/// Lee lo escrito. La contraseña vacía es la que ya había, si el usuario no ha cambiado.
fn leer(
    c: &mut Cuadro,
    antes: &Proxy,
    guardada: &Clave,
) -> Result<(Proxy, Option<String>), String> {
    repartir(c);
    let servidor = c.servidor.text.trim().to_owned();
    if servidor.is_empty() || servidor.contains(char::is_whitespace) || servidor.contains('/') {
        return Err(
            t!("Escribe el servidor del proxy, como proxy.ejemplo.com o 203.0.113.5").to_owned(),
        );
    }
    let puerto = c.puerto.text.trim().parse::<u16>().ok().filter(|p| *p > 0);
    let puerto = puerto.ok_or(t!(
        "El puerto es un número entre 1 y 65535. Te lo da quien te da el proxy"
    ))?;
    let usuario = c.usuario.text.trim().to_owned();
    if usuario.contains([':', '\n', '\r']) || c.clave.text.contains(['\n', '\r']) {
        return Err(t!("El usuario no puede llevar dos puntos").to_owned());
    }
    let nuevo = Proxy {
        encendido: true,
        socks: c.socks,
        servidor,
        puerto,
        usuario,
        torrents: c.torrents,
    };
    if nuevo.usuario.is_empty() {
        return if c.clave.text.is_empty() {
            Ok((nuevo, None))
        } else {
            Err(t!("Has escrito una contraseña sin usuario").to_owned())
        };
    }
    // La que ya había no se manda a otro servidor sin que la persona la escriba.
    let la_misma = nuevo.usuario == antes.usuario
        && nuevo.servidor == antes.servidor
        && nuevo.puerto == antes.puerto;
    match (c.clave.text.as_str(), guardada) {
        ("", Clave::Leida(clave)) if la_misma => Ok((nuevo, Some(clave.clone()))),
        ("", _) => Err(t!("Escribe la contraseña de ese usuario").to_owned()),
        (escrita, _) => Ok((nuevo, Some(escrita.to_owned()))),
    }
}

/// Prueba lo escrito y, si va, lo pone.
pub fn comprobar_y_usar(s: &mut State) {
    let vpn = Some(s.preferencias.interfaz.clone()).filter(|i| !i.trim().is_empty());
    let (antes, guardada) = (s.preferencias.proxy.clone(), s.entorno.clave_proxy.clone());
    let Some(Dialogo::Proxy(c)) = &mut s.dialogo else {
        return;
    };
    if c.probando {
        return;
    }
    let (nuevo, clave) = match leer(c, &antes, &guardada) {
        Ok(bien) => bien,
        Err(motivo) => {
            c.fallo = Some(motivo);
            return;
        }
    };
    c.probando = true;
    c.fallo = None;
    let por = red::poner(nuevo.con(clave.as_deref()), vpn);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let fin = red::comprobar(&por)
            .await
            .map_err(|m| crate::formato::mayuscula(&m));
        buzon.enviar(Evento::ProxyProbado(
            Box::new(Probado { nuevo, clave, por }),
            fin,
        ));
    });
}

/// El que se acaba de probar.
pub struct Probado {
    nuevo: Proxy,
    clave: Option<String>,
    /// La salida que se abrió para probarlo.
    por: String,
}

/// Lleva la contraseña: no se enseña ni al depurar.
impl std::fmt::Debug for Probado {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Probado").finish_non_exhaustive()
    }
}

/// Ya se sabe si va.
pub(crate) fn probado(s: &mut State, que: Probado, fin: Result<(), String>) {
    let Probado { nuevo, clave, por } = que;
    match &mut s.dialogo {
        Some(Dialogo::Proxy(c)) if c.probando => {
            c.probando = false;
            match fin {
                Ok(()) => usar(s, nuevo, clave),
                Err(motivo) => c.fallo = Some(motivo),
            }
        }
        // Si se cerró el cuadro, la persona cambió de idea.
        _ => {}
    }
    if s.entorno.proxy_puesto.as_ref() != Some(&por) {
        red::quitar(&por);
    }
}

fn usar(s: &mut State, nuevo: Proxy, clave: Option<String>) {
    s.dialogo = None;
    if let Some(clave) = &clave {
        guardar_clave(s, clave.clone());
    } else if !s.preferencias.proxy.usuario.is_empty() {
        runtime::olvidar_del_llavero(s, CUENTA, t!("Su contraseña"));
    }
    s.entorno.clave_proxy = clave.map_or(Clave::SinLeer, Clave::Leida);
    let torrents = nuevo.torrents;
    runtime::preferir(s, |p| p.proxy = nuevo);
    aplicar(s);
    let detalle = if torrents {
        t!(
            "También los torrents. eD2k y los vídeos de páginas se quedan parados: no saben ir por él"
        )
    } else {
        t!("Los torrents siguen por tu conexión. eD2k y los vídeos de páginas se quedan parados")
    };
    let detalle = crate::de_windows::y_los_que_siguen(s, detalle);
    s.avisar_de(Tono::Bien, t!("Ya se sale por el proxy"), &detalle);
}

/// El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
fn guardar_clave(s: &State, clave: String) {
    let (buzon, llavero) = (s.entorno.buzon(), s.entorno.llavero());
    s.entorno.lanzar(async move {
        let fin = tokio::task::spawn_blocking(move || {
            llavero.write_account(LLAVERO, CUENTA, clave.as_bytes())
        })
        .await;
        if runtime::sin_guardar(fin) {
            buzon.enviar(Evento::NoSePudo(Sujeto::LaApp, t!("La contraseña del proxy no se ha podido guardar en el Llavero: habrá que escribirla otra vez al volver a abrir la app").to_owned()));
        }
    });
}

/// Lo enciende o lo apaga sin olvidar cuál es.
pub fn alternar(s: &mut State) {
    if !s.preferencias.proxy.hay() {
        abrir(s);
        return;
    }
    let encendido = !s.preferencias.proxy.encendido;
    runtime::preferir(s, |p| p.proxy.encendido = encendido);
    if encendido
        && !s.preferencias.proxy.usuario.is_empty()
        && s.entorno.clave_proxy == Clave::SinLeer
    {
        runtime::releer_proxy(s);
    }
    aplicar(s);
    crate::de_windows::decir_los_que_siguen(s);
}

/// Lo quita del todo, con su contraseña.
pub fn quitar(s: &mut State) {
    let con_cuenta = !s.preferencias.proxy.usuario.is_empty();
    runtime::preferir(s, |p| p.proxy = Proxy::default());
    s.entorno.clave_proxy = Clave::SinLeer;
    if con_cuenta {
        runtime::olvidar_del_llavero(s, CUENTA, t!("Su contraseña"));
    }
    s.dialogo = None;
    aplicar(s);
    s.avisar(Tono::Bien, t!("Ya no se sale por el proxy"));
}

#[cfg(test)]
mod pruebas;

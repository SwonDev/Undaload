//! El lado de la app: abre el navegador en su proceso, le pone el camino por el que sale, le trae el filtro y
//! atiende lo que manda. Lo que llega de él lo ha elegido la persona en una web: enlaces y archivos pasan por
//! donde pasan todos, el cuadro de añadir y el análisis.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rune::Tx;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::{mpsc, oneshot};
use undaload_cuenta::Galleta;
use undaload_engines::camino::{Camino, NOMBRES_DEL_ROUTER};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::puertos::Protocolo;
use undaload_engines::verificacion::{Resumen, verificar_contenido};
use undaload_navega::dicho::{
    self, Aspecto, Aviso, Como, Contestado, Credencial, Empezar, EnFuente, Entra, Fuente, Orden,
    Parado, Pedido, PlataformaWeb, Por,
};
use undaload_navega::filtro;
use undaload_navega::puerta::Puerta;
use undaload_navega::router::{Encargo, Puerto, Sobra};
use undaload_sistema::diario;
use undaload_sources::cuentas::Sitio;
use undaload_sources::red_privada::{EstadoTor, Via};

use crate::avisos_del_mac::{self, AvisoDelMac};
use crate::corte::Paso as Seguir;
use crate::descarga::{self, Tinte};
use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::runtime::{self, Buzon, Evento};
use crate::state::{State, Tono, Verificacion};

/// Lo que valen las listas del filtro; es lo que dicen ellas mismas.
const VALEN: Duration = Duration::from_secs(4 * 86_400);
/// Lo que se le deja para apuntar lo que tenía abierto e irse.
const PARA_IRSE: Duration = Duration::from_secs(3);
/// Al llegar a una red, lo que se espera a que macOS sepa cuál es.
const MIRADAS: u32 = 10;
const ENTRE_MIRADAS: Duration = Duration::from_secs(1);
/// Enlaces que se admiten de una vez.
const MAX_ENLACES: usize = 500;

/// Dónde se ha quedado lo del router.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EnElRouter {
    /// La guía no puede seguir sin la persona.
    Parado(Parado),
    /// Las reglas están puestas. Si llegan desde fuera, y qué se sabe.
    Comprobado(bool, String),
}

/// Lo que ha bajado el navegador desde que se abrió la app. Lo cuenta ella, y no la web ni quien la lleva.
#[derive(Debug, Default)]
pub struct Bajadas {
    /// Enlaces del asistente que han llegado a Undaload. Aún no hay nada bajado: se le enseñan a la persona para que diga dónde.
    pub pedidas: AtomicUsize,
    archivos: Mutex<Archivos>,
}

/// Los que baja el propio navegador para el asistente. Los que baja la persona por su cuenta no están: si acaban a la vez, no se
/// pueden tomar por lo que ella le ha pedido a él.
#[derive(Debug, Default)]
struct Archivos {
    /// Los que esperan a que la persona conteste, los que están llegando y los que se están analizando.
    en_marcha: Vec<EnMarcha>,
    /// Cuándo se le preguntó por cada uno de los que no ha querido guardar.
    negados: Vec<Instant>,
    /// Cuándo empezó a bajar cada uno de los que, ya analizados, están en la Biblioteca, y cómo se llaman.
    acabados: Vec<(Instant, String)>,
}

#[derive(Debug)]
struct EnMarcha {
    nombre: String,
    desde: Instant,
    va: Va,
    /// Se le ha dicho a la persona que se le avisa.
    se_avisa: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Va {
    /// Falta que la persona conteste si lo guarda.
    PorGuardar,
    Llegando,
    /// Ha llegado entero y se está analizando: ya no depende del navegador.
    Analizando,
}

impl Bajadas {
    fn archivos(&self) -> MutexGuard<'_, Archivos> {
        self.archivos.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn pregunta(&self, nombre: String) {
        self.archivos().en_marcha.push(EnMarcha {
            nombre,
            desde: Instant::now(),
            va: Va::PorGuardar,
            se_avisa: false,
        });
    }

    /// Ha dicho que sí a uno de los que se le han preguntado.
    fn empieza(&self, nombre: &str) {
        self.pasa(nombre, Va::PorGuardar, Va::Llegando);
    }

    fn dice_que_no(&self, nombre: &str) {
        let mut archivos = self.archivos();
        let suya = |a: &EnMarcha| a.nombre == nombre && a.va == Va::PorGuardar;
        if let Some(i) = archivos.en_marcha.iter().position(suya) {
            let desde = archivos.en_marcha.remove(i).desde;
            archivos.negados.push(desde);
        }
    }

    /// ¿Falta que conteste por alguno de los que se le han preguntado desde entonces?
    pub(crate) fn falta_su_si_desde(&self, cuando: Instant) -> bool {
        let archivos = self.archivos();
        let mut suyas = archivos.en_marcha.iter().filter(|a| a.desde >= cuando);
        suyas.any(|a| a.va == Va::PorGuardar)
    }

    pub(crate) fn dijo_que_no_desde(&self, cuando: Instant) -> bool {
        self.archivos().negados.iter().any(|a| *a >= cuando)
    }

    pub(crate) fn acaba(&self, empezo: Instant, nombre: &str) {
        self.archivos().acabados.push((empezo, nombre.to_owned()));
    }

    /// ¿Está llegando o analizándose alguna de las de entonces acá?
    pub(crate) fn baja_una_desde(&self, cuando: Instant) -> bool {
        let archivos = self.archivos();
        let mut suyas = archivos.en_marcha.iter().filter(|a| a.desde >= cuando);
        suyas.any(|a| a.va != Va::PorGuardar)
    }

    /// Avisará cuando acaben las de entonces acá, también las que esperan a que ella conteste que sí.
    pub(crate) fn avisar_de_las_de(&self, cuando: Instant) {
        for a in &mut self.archivos().en_marcha {
            a.se_avisa |= a.desde >= cuando;
        }
    }

    fn ha_llegado(&self, nombre: &str) {
        self.pasa(nombre, Va::Llegando, Va::Analizando);
    }

    fn pasa(&self, nombre: &str, de: Va, a: Va) {
        let mut archivos = self.archivos();
        let suya = |x: &&mut EnMarcha| x.nombre == nombre && x.va == de;
        if let Some(x) = archivos.en_marcha.iter_mut().find(suya) {
            x.va = a;
        }
    }

    /// Ya no está en marcha. Contesta si se había dicho que se avisaría. De lo que no llegó a guardar no hay nada que decir.
    fn deja(&self, nombre: &str) -> bool {
        let mut archivos = self.archivos();
        let suya = archivos.en_marcha.iter().position(|a| a.nombre == nombre);
        let suya = suya.map(|i| archivos.en_marcha.remove(i));
        suya.is_some_and(|a| a.se_avisa && a.va != Va::PorGuardar)
    }

    /// El navegador se ha cerrado: lo que no había llegado ya no llega. Contesta de cuáles se había dicho que se avisaría.
    fn corta(&self) -> Vec<String> {
        let mut archivos = self.archivos();
        let (siguen, cortadas) = std::mem::take(&mut archivos.en_marcha)
            .into_iter()
            .partition::<Vec<_>, _>(|a| a.va == Va::Analizando);
        archivos.en_marcha = siguen;
        let avisadas = cortadas
            .into_iter()
            .filter(|a| a.se_avisa && a.va == Va::Llegando);
        avisadas.map(|a| a.nombre).collect()
    }

    /// Cómo se llaman las que han acabado de las que han empezado desde entonces. Una que ya venía bajando es de otra cosa.
    pub(crate) fn han_acabado_desde(&self, cuando: Instant) -> Vec<String> {
        let archivos = self.archivos();
        let suyos = archivos.acabados.iter().filter(|(a, _)| *a >= cuando);
        suyos.map(|(_, nombre)| nombre.clone()).collect()
    }
}

/// El navegador, visto desde la app.
#[derive(Default)]
pub struct Puente {
    pub bajadas: Arc<Bajadas>,
    abierto: Option<Abierto>,
    /// El que entra en el router sin enseñarse, y su número. Va en un proceso suyo: no toca lo que tenga abierto la persona.
    callado: Option<(u64, Abierto)>,
    /// La persona ha querido ver cómo va.
    a_la_vista: bool,
    /// Cuántos ha habido.
    callados: u64,
    #[cfg(test)]
    pub(crate) del_callado: Option<mpsc::UnboundedReceiver<Orden>>,
    /// Cuántas veces se ha abierto: lo que llegue de uno que ya se cerró no cuenta.
    vez: u64,
    siguiente: u64,
    /// Lo que se le ha pedido para el asistente y aún no ha contestado.
    esperan: HashMap<u64, oneshot::Sender<Contestado>>,
    /// La persona ha parado al asistente: hasta que le pida otra cosa no vuelve a tocar la página.
    parado: bool,
    /// El router que se está configurando.
    router: Option<Destino>,
    /// Cómo va lo del router, para quien lo espera.
    en_el_router: Option<EnElRouter>,
    /// Cuántas veces se ha mirado dónde está este Mac: lo que se mirara antes de moverse no cuenta.
    mirada: u64,
    /// Las reglas están puestas y se espera a saber si llegan desde fuera.
    comprueba: Comprueba,
    entrando: Entrando,
    pasan: Pasan,
}

/// El router al que se le deja llegar, y hacia dónde van a ir los puertos.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Destino {
    ip: Ipv4Addr,
    /// La salida de esta red: casi siempre, él mismo.
    puerta: Ipv4Addr,
    /// Este Mac.
    mac: Ipv4Addr,
    /// Con qué se reconoce su red: con otro wifi, la misma dirección es otro aparato.
    red: Option<String>,
    /// La persona solo quería verla, sin guía.
    a_solas: bool,
    /// Lo lleva el que no se enseña.
    callado: bool,
}

/// Los números de los que no se enseñan empiezan aquí: no se confunden con los del navegador de la persona.
const CALLADOS: u64 = 1 << 63;

/// Dónde está este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aqui {
    router: Option<IpAddr>,
    mac: IpAddr,
    red: Option<String>,
}

/// Lo que espera la ventana del router para saber si los puertos llegan desde fuera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Comprueba {
    #[default]
    Nada,
    /// Hay una en marcha de antes de poner las reglas: cuando acabe, otra.
    LaSiguiente,
    Esta,
}

/// Por qué no se puede pedir nada de la página.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinPagina {
    /// El navegador no está abierto.
    Cerrado,
    /// La persona ha dicho que sigue ella.
    Parado,
}

struct Abierto {
    manda: mpsc::UnboundedSender<Orden>,
    /// Al soltarlo se cierra el proceso.
    _vive: oneshot::Sender<()>,
    por: Por,
    aspecto: Aspecto,
    /// Lo último que se le ha dicho del candado.
    tapado: bool,
    /// Lo último que se le ha dicho de cómo va Tor, si va por él.
    tor: Option<dicho::Tor>,
    /// Qué proceso es; cero mientras arranca.
    pid: Arc<AtomicI32>,
    /// Cómo se le deja entrar sin cifrar en un servidor.
    camino: Arc<Mutex<Option<Camino>>>,
}

/// Lo que llega del navegador.
#[derive(Debug)]
pub enum Noticia {
    Dice(Aviso),
    /// Se ha cerrado, y por qué si no ha sido la persona.
    Cerrado(Option<String>),
    /// Dónde está este Mac, mirado para el router. Con el número de la mirada.
    Router(u64, Option<Aqui>),
    /// El puerto de antes y el de ahora de lo que ha dejado los que en el router tenía otro aparato, o por qué no.
    OtrosPuertos(Result<Vec<(u16, u16)>, String>),
    /// Las listas del filtro están en esa carpeta, o por qué no.
    Filtro(Result<PathBuf, String>),
    /// Un archivo suyo, ya analizado.
    Analizado {
        ruta: PathBuf,
        nombre: String,
        /// Si es para el asistente, cuándo empezó a bajar.
        empezo: Option<Instant>,
        resumen: Result<Box<Resumen>, String>,
    },
}

/// Por dónde saldría ahora, o por qué no puede.
pub(crate) fn por_donde(s: &State) -> Result<Por, String> {
    // Si no está, espera él, y dice por qué.
    if s.preferencias.privada {
        return Ok(Por::Tor);
    }
    if s.preferencias.proxy.encendido {
        Ok(Por::Proxy)
    } else if s.preferencias.interfaz.is_empty() {
        Ok(Por::Normal)
    } else {
        Ok(Por::Vpn(s.preferencias.interfaz.clone()))
    }
}

fn aspecto(s: &State) -> Aspecto {
    let p = &s.preferencias;
    Aspecto {
        tema: s.tema.id().to_owned(),
        identidad: p.identidad.clone(),
        suyo: match s.apariencia.cual() {
            crate::apariencia::Cual::Suyo(t) => t.escribir(),
            crate::apariencia::Cual::DeSerie(_) => String::new(),
        },
        transparencia: p.transparencia,
        densidad: p.densidad.clone(),
        efectos: p.efectos.clone(),
        letra: p.letra.clone(),
    }
}

/// Abre el navegador, o lo trae delante si ya lo está. Con una dirección, en otra pestaña.
pub fn abrir(s: &mut State, url: Option<String>) {
    abrir_con(s, url, Entra::Suya);
}

fn abrir_con(s: &mut State, url: Option<String>, entra: Entra) {
    if let Some(a) = &s.navegador.abierto {
        let orden = match url.clone() {
            Some(url) if entra == Entra::Suya => Orden::Abrir(url),
            Some(url) => Orden::AbrirCon(url, entra),
            None => Orden::Delante,
        };
        let pid = a.pid.load(Ordering::Acquire);
        if pid > 0 {
            undaload_navega::motor::ceder(pid);
        }
        if a.manda.send(orden).is_ok() {
            return;
        }
    }
    let por = match por_donde(s) {
        Ok(por) => por,
        Err(motivo) => return s.avisar(Tono::Mal(Sujeto::llamado(t!("Navegador"))), motivo),
    };
    let Some(carpeta) = s.entorno.junto_a_ajustes("navegador") else {
        return s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Sin tus datos no se puede abrir el navegador"),
        );
    };
    let tor = match &por {
        Por::Tor => match s.entorno.infra().por_tor() {
            Some(tor) => Some(tor),
            None => {
                return s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("La búsqueda privada no está disponible"),
                );
            }
        },
        _ => None,
    };
    s.navegador.vez += 1;
    let vez = s.navegador.vez;
    s.navegador.abierto = Some(arrancar(s, vez, por, tor, carpeta, url, entra));
}

/// Pone en marcha un proceso y se queda con cómo hablarle. Con un número de los de [`CALLADOS`], no se enseña.
fn arrancar(
    s: &State,
    vez: u64,
    por: Por,
    tor: Option<undaload_engines::camino::PorTor>,
    carpeta: PathBuf,
    url: Option<String>,
    entra: Entra,
) -> Abierto {
    let (manda, ordenes) = mpsc::unbounded_channel();
    let (vive, dejado) = oneshot::channel();
    let (camino, pid) = (Arc::default(), Arc::default());
    let aspecto = aspecto(s);
    let abierto = Abierto {
        manda,
        _vive: vive,
        por: por.clone(),
        aspecto: aspecto.clone(),
        // Lo que vale en uno recién abierto: si está echado, se le dice en la vuelta siguiente.
        tapado: false,
        tor: None,
        pid: Arc::clone(&pid),
        camino: Arc::clone(&camino),
    };
    let (salida, buzon) = (s.entorno.salida.clone(), s.entorno.buzon());
    let via = tor.is_some().then(|| s.entorno.infra().relevo().mirar());
    // En privado ya va todo por Tor.
    let infra = s.entorno.infra();
    let rodeo = tor.is_none().then(|| infra.cortadas().para_el_navegador());
    s.entorno.lanzar(async move {
        let fin = async {
            let suyo = Camino::abrir_con(salida, tor, via)
                .await
                .map_err(undaload_engines::fallos::en_frase)?
                .con_rodeo(rodeo);
            let empezar = Empezar {
                camino: dicho::Camino {
                    puerto: suyo.puerto(),
                    clave: suyo.clave().to_owned(),
                    por,
                },
                // Una por vez: en la de antes puede haber algo analizándose todavía.
                espera: carpeta
                    .join("espera")
                    .join(format!("{}-{vez}", std::process::id())),
                carpeta,
                aspecto,
                abrir: url,
                entra,
                callado: vez >= CALLADOS,
            };
            if let Ok(mut sitio) = camino.lock() {
                *sitio = Some(suyo);
            }
            hablar(empezar, ordenes, dejado, &buzon, vez, &pid).await
        }
        .await
        .err();
        // El camino se cierra aquí, haya acabado como haya acabado.
        if let Ok(mut sitio) = camino.lock() {
            sitio.take();
        }
        buzon.enviar(Evento::DelNavegador(vez, Noticia::Cerrado(fin)));
    });
    abierto
}

/// Lo que hay que poner en el router, si es de los que se pueden abrir aquí: el de casa, con su dirección de siempre,
/// y sin Tor, que no llega a él.
#[must_use]
pub fn encargo_del_router(s: &State) -> Option<Encargo> {
    let puertos = s.puertos.as_ref().filter(|p| !p.bien)?;
    let guia = puertos.guia.as_ref()?;
    // Con otra dirección u otro router, lo que falta no son reglas.
    if puertos.mudanza.is_some() || guia.por_recuperar().is_some() {
        return None;
    }
    de_esa_guia(s, guia)
}

/// Lo mismo, para hacerlo sin la persona: si solo ha cambiado la dirección de este Mac, se quitan las reglas que puso la app
/// hacia la de antes y se ponen otra vez. Lo que puso ella a mano no se toca.
pub(crate) fn encargo_solo(s: &State, huella: &str) -> Option<Encargo> {
    use undaload_engines::manager::Causa;
    let puertos = s.puertos.as_ref().filter(|p| !p.bien)?;
    let en_la_misma_red = puertos
        .mudanza
        .as_ref()
        .is_none_or(|m| matches!(m.causa, Causa::OtraDireccion { intruso: None }));
    let guia = puertos.guia.as_ref().filter(|_| en_la_misma_red)?;
    let mut e = de_esa_guia(s, guia)?;
    e.tarjeta = guia.reserva.as_ref().map(|r| r.tarjeta.clone());
    huella.clone_into(&mut e.red);
    let sigue = |r: &crate::router::ReglaPuesta| {
        r.mac == e.mac && e.puertos.iter().any(|p| p.puerto == r.puerto)
    };
    e.sobran = crate::router::las_de(s, e.ip, huella)
        .filter(|r| !sigue(r))
        .map(crate::router::ReglaPuesta::sobra)
        .collect();
    Some(e)
}

/// Lo que hay que quitar del router para que no quede ninguna de la app.
pub(crate) fn encargo_de_quitar(s: &State, ip: Ipv4Addr, huella: &str) -> Option<Encargo> {
    let sobran: Vec<Sobra> = crate::router::las_de(s, ip, huella)
        .map(crate::router::ReglaPuesta::sobra)
        .collect();
    let mac = sobran.first()?.mac;
    (!s.preferencias.privada).then(|| Encargo {
        ip,
        nombres: NOMBRES_DEL_ROUTER.map(str::to_owned).into(),
        mac,
        puertos: Vec::new(),
        tarjeta: None,
        sobran,
        red: huella.to_owned(),
        conocido: None,
    })
}

fn de_esa_guia(s: &State, guia: &crate::state::GuiaPuertos) -> Option<Encargo> {
    // Por Tor no se llega a él.
    if s.preferencias.privada {
        return None;
    }
    let (Some(IpAddr::V4(ip)), Some(IpAddr::V4(mac))) = (guia.router, guia.mac) else {
        return None;
    };
    let mut suyos: Vec<Puerto> = Vec::new();
    for r in &guia.reglas {
        let i = suyos.iter().position(|p| p.puerto == r.puerto);
        let i = i.unwrap_or_else(|| {
            suyos.push(Puerto {
                puerto: r.puerto,
                tcp: false,
                udp: false,
            });
            suyos.len() - 1
        });
        match r.protocolo {
            Protocolo::Tcp => suyos[i].tcp = true,
            Protocolo::Udp => suyos[i].udp = true,
        }
    }
    (ip.is_private() && mac.is_private() && !suyos.is_empty()).then(|| Encargo {
        ip,
        nombres: NOMBRES_DEL_ROUTER.map(str::to_owned).into(),
        mac,
        puertos: suyos,
        tarjeta: None,
        sobran: Vec::new(),
        red: String::new(),
        conocido: None,
    })
}

/// Abre la página del router en su ventana y acompaña hasta que los puertos están abiertos.
pub fn abrir_router(s: &mut State) {
    let como = Como {
        con_clave: crate::claves::hay_del_router(s),
        encargado: false,
        a_solas: false,
    };
    let Some(mut encargo) = encargo_del_router(s) else {
        return s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no hay nada que cambiar en el router"),
        );
    };
    encargo.red = crate::router::solo::red_de(s, encargo.ip);
    ir_al_router(s, encargo, como, None);
}

/// Abre la página del router, o la de otro aparato que hace de router por el camino, en la ventana aparte que solo llega a
/// él y sin guía delante. Dice si se encarga él: por Tor no hay red de casa, y a lo que no es de ella se va por otro lado.
/// Si se encarga y el navegador no se abre, se dice por qué y se ofrece otra vez.
pub(crate) fn abrir_router_a_solas(s: &mut State, ip: IpAddr) -> bool {
    let suyos = s.puertos.as_ref().and_then(|p| p.guia.as_ref());
    let suyos = suyos.and_then(|g| Some((g.router?, g.mac?)));
    let (IpAddr::V4(ip), Some((IpAddr::V4(puerta), IpAddr::V4(mac)))) = (ip, suyos) else {
        return false;
    };
    if s.preferencias.privada || ![ip, puerta, mac].iter().all(Ipv4Addr::is_private) {
        return false;
    }
    let encargo = Encargo {
        ip,
        nombres: NOMBRES_DEL_ROUTER.map(str::to_owned).into(),
        mac,
        puertos: Vec::new(),
        tarjeta: None,
        sobran: Vec::new(),
        red: String::new(),
        conocido: None,
    };
    let como = Como {
        a_solas: true,
        ..Como::default()
    };
    ir_al_router(s, encargo, como, Some(puerta));
    if s.navegador.abierto.is_none() {
        otra_vez_el_router(s, ip);
    }
    true
}

/// Al aviso de que el navegador no se ha abierto se le pone con qué volver a intentarlo.
fn otra_vez_el_router(s: &mut State, ip: Ipv4Addr) {
    let ultimo = s.avisos_detras.back_mut().or(s.aviso.as_mut());
    if let Some(a) = ultimo.filter(|a| a.tono.malo()) {
        a.lleva = Some(crate::errores::Lleva::Router(ip.into()));
    }
}

/// `puerta` es la salida de la red, si no es ese mismo router.
fn ir_al_router(s: &mut State, encargo: Encargo, como: Como, puerta: Option<Ipv4Addr>) {
    // Dos a la vez en la misma página se estorbarían, y muchos routers solo dejan entrar a uno.
    dejar_al_callado(s);
    abrir(s, None);
    if s.navegador.abierto.is_none() {
        return;
    }
    s.navegador.router = Some(Destino {
        ip: encargo.ip,
        puerta: puerta.unwrap_or(encargo.ip),
        mac: encargo.mac,
        red: None,
        a_solas: como.a_solas,
        callado: false,
    });
    s.navegador.comprueba = Comprueba::Nada;
    s.navegador.en_el_router = None;
    decir(s, Orden::Router(Box::new(encargo), como));
}

/// Entra en el router sin enseñarse y hace lo que dice el encargo. Dice si se ha puesto a ello.
pub(crate) fn entrar_callado(s: &mut State, encargo: Encargo) -> bool {
    if s.navegador.router.is_some() || s.preferencias.privada {
        return false;
    }
    let numero = CALLADOS + s.navegador.callados + 1;
    let Some(abierto) = arrancar_callado(s, numero) else {
        return false;
    };
    s.navegador.callados += 1;
    s.navegador.callado = Some((numero, abierto));
    s.navegador.a_la_vista = false;
    s.navegador.router = Some(Destino {
        ip: encargo.ip,
        puerta: encargo.ip,
        mac: encargo.mac,
        red: None,
        a_solas: false,
        callado: true,
    });
    s.navegador.comprueba = Comprueba::Nada;
    s.navegador.en_el_router = None;
    let como = Como {
        con_clave: true,
        encargado: true,
        a_solas: false,
    };
    decir_al_del_router(s, Orden::Router(Box::new(encargo), como));
    true
}

#[cfg(not(test))]
fn arrancar_callado(s: &State, numero: u64) -> Option<Abierto> {
    let por = por_donde(s).ok()?;
    let carpeta = s.entorno.junto_a_ajustes("navegador")?.join("router");
    Some(arrancar(s, numero, por, None, carpeta, None, Entra::Suya))
}

/// En las pruebas no se abre ningún proceso: lo que se le manda queda en `del_callado`.
#[cfg(test)]
fn arrancar_callado(s: &mut State, _: u64) -> Option<Abierto> {
    let (manda, ordenes) = mpsc::unbounded_channel();
    s.navegador.del_callado = Some(ordenes);
    Some(Abierto {
        manda,
        _vive: oneshot::channel().0,
        por: Por::Normal,
        aspecto: aspecto(s),
        tapado: false,
        tor: None,
        pid: Arc::default(),
        camino: Arc::default(),
    })
}

/// Hay uno trabajando sin enseñarse.
#[must_use]
pub(crate) fn hay_callado(s: &State) -> bool {
    s.navegador.callado.is_some()
}

/// La persona tiene abierta la página del router: por ella va ella.
#[must_use]
pub(crate) fn va_ella_por_el_router(s: &State) -> bool {
    s.navegador.router.as_ref().is_some_and(|d| !d.callado)
}

/// Enseña por dónde va.
pub fn ver_como_va(s: &mut State) {
    let Some((_, a)) = &s.navegador.callado else {
        return;
    };
    let pid = a.pid.load(Ordering::Acquire);
    if pid > 0 {
        undaload_navega::motor::ceder(pid);
    }
    let _ = a.manda.send(Orden::Delante);
    s.navegador.a_la_vista = true;
}

/// Ha acabado, o ya no hace falta. Si la persona lo está mirando se le deja, con lo que haya quedado escrito.
pub(crate) fn soltar_al_callado(s: &mut State) {
    if !s.navegador.a_la_vista {
        dejar_al_callado(s);
    }
}

/// Lo cierra, esté como esté. Se queda dicho cómo iba.
pub(crate) fn dejar_al_callado(s: &mut State) {
    if s.navegador.callado.take().is_none() {
        return;
    }
    s.navegador.a_la_vista = false;
    if s.navegador.router.as_ref().is_some_and(|d| d.callado) {
        (s.navegador.router, s.navegador.comprueba) = (None, Comprueba::Nada);
        s.navegador.mirada += 1;
    }
}

/// Lo que se está comprobando desde fuera es lo que acaba de poner él: se cuenta a su manera.
#[must_use]
pub(crate) fn lo_comprueba_el_callado(s: &State) -> bool {
    s.navegador.comprueba != Comprueba::Nada
        && s.navegador.router.as_ref().is_some_and(|d| d.callado)
}

/// Cómo acabó la última vez que se entró en el router. Nada, si no se ha entrado o sigue en ello.
pub(crate) fn lo_dicho_del_router(s: &State) -> Option<EnElRouter> {
    s.navegador.en_el_router.clone()
}

/// Se pide otra vez: lo que se dijo de la anterior ya no cuenta.
pub(crate) fn otra_vez_al_router(s: &mut State) {
    s.navegador.en_el_router = None;
}

/// Antes de dejar que el navegador llegue a él se mira que siga siendo la puerta de enlace, y que este Mac siga teniendo
/// la dirección a la que irán los puertos: si no, irían a otro aparato. Se le pregunta a macOS; al router no se le manda
/// nada.
fn dejar_router(s: &mut State) {
    if s.navegador.router.is_none() {
        return;
    }
    s.navegador.mirada += 1;
    let mirada = s.navegador.mirada;
    let suyo = s.navegador.router.as_ref().is_some_and(|d| d.callado);
    let del_callado = s.navegador.callado.as_ref().filter(|_| suyo);
    let vez = del_callado.map_or(s.navegador.vez, |(n, _)| *n);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mut aqui = None;
        for _ in 0..MIRADAS {
            aqui = donde_estoy().await;
            // Recién llegado a una red, macOS aún no sabe de quién es.
            if aqui
                .as_ref()
                .is_some_and(|a| a.router.is_some() && a.red.is_some())
            {
                break;
            }
            tokio::time::sleep(ENTRE_MIRADAS).await;
        }
        buzon.enviar(Evento::DelNavegador(vez, Noticia::Router(mirada, aqui)));
    });
}

async fn donde_estoy() -> Option<Aqui> {
    let (hoy, redes) = tokio::join!(
        undaload_engines::puertos::donde_estoy(),
        undaload_engines::tele::redes()
    );
    let (router, mac) = hoy?;
    let suya = redes.iter().find(|r| IpAddr::V4(r.ip()) == mac);
    Some(Aqui {
        router,
        mac,
        red: suya.and_then(|r| r.cual().map(str::to_owned)),
    })
}

/// El Mac se duerme o se queda sin red: hasta saber dónde despierta, al router no se llega.
pub(crate) fn cortar_router(s: &mut State) {
    if s.navegador.router.is_some() {
        s.navegador.mirada += 1;
        llevar_al_router(s, None);
    }
}

/// Puede ser otra red: se corta y se vuelve a mirar. En la misma, sigue por donde iba.
pub(crate) fn revisar_router(s: &mut State) {
    cortar_router(s);
    dejar_router(s);
}

/// El router de la red en la que está este Mac ahora, y su huella. Solo se le pregunta a macOS.
pub(crate) async fn router_de_ahora() -> Option<(Ipv4Addr, String)> {
    let aqui = donde_estoy().await?;
    let ip = crate::claves::de_casa(aqui.router)?;
    aqui.red.filter(|h| !h.is_empty()).map(|h| (ip, h))
}

/// Le da la clave a la guía, si sigue siendo ese router en esa red: mientras la persona ponía el dedo ha podido cambiar.
pub(crate) fn dar_la_clave_del_router(
    s: &mut State,
    ip: Ipv4Addr,
    huella: &str,
    con: Option<Credencial>,
) {
    let sigue = s
        .navegador
        .router
        .as_ref()
        .is_some_and(|d| d.ip == ip && !huella.is_empty() && d.red.as_deref() == Some(huella));
    decir_al_del_router(s, Orden::ClaveRouter(con.filter(|_| sigue)));
}

/// Entra en la web que se ve con esa cuenta. Si ya es de otro origen, la propia página no la acepta.
pub(crate) fn entrar_en_la_web(s: &mut State, origen: String, con: Option<Credencial>) {
    let Some(responde) = s.claves.quien_entra() else {
        return;
    };
    let _ = responde.send(match con {
        Some(con) => pedir(s, Pedido::Entrar(origen, con)),
        None => {
            let (contesta, llega) = oneshot::channel();
            let _ = contesta.send(Contestado::No(t!("No hay clave para esta web").to_owned()));
            Ok(llega)
        }
    });
}

/// Ha llegado dónde está este Mac.
fn router_mirado(s: &mut State, aqui: Option<Aqui>) {
    let Some(d) = s.navegador.router.clone() else {
        return;
    };
    let ya_estaba = d.red.is_some();
    let vale = aqui.filter(|a| {
        a.router == Some(IpAddr::V4(d.puerta))
            && a.mac == IpAddr::V4(d.mac)
            && (!ya_estaba || a.red == d.red)
    });
    if let Some(aqui) = vale
        && llevar_al_router(s, Some(d.ip))
    {
        if let Some(d) = &mut s.navegador.router {
            // Sin saber cuál es, al menor cambio se cierra.
            d.red = Some(aqui.red.unwrap_or_default());
        }
        if !ya_estaba {
            decir_al_del_router(s, Orden::RouterListo(Ok(())));
        }
        return;
    }
    llevar_al_router(s, None);
    let motivo = t!(
        "Este Mac ha cambiado de red o de dirección, y las reglas irían a otro aparato. Comprueba otra vez los \
                  puertos en Ajustes"
    );
    decir_al_del_router(s, Orden::RouterListo(Err(motivo.to_owned())));
    if d.callado {
        // En la red nueva se vuelve a mirar todo desde el principio.
        dejar_al_callado(s);
    }
    s.navegador.router = None;
}

/// Se ha cerrado el router, o la app se abre otra vez, con reglas mandadas guardar y sin saber cómo han quedado.
pub(crate) fn contar_lo_del_router(s: &mut State) {
    if s.preferencias.en_el_router.is_empty() {
        return;
    }
    let mut suyas = Vec::new();
    runtime::preferir(s, |p| suyas = std::mem::take(&mut p.en_el_router));
    s.avisar(Tono::Mal(Sujeto::LaApp), tf!(
            "El router se ha quedado a medias, y puede tener ya abierto hacia este Mac: {}. Si no lo quieres, quita sus \
             reglas en la página del router; se llaman Undaload",
            suyas.join(", ")
        ));
}

/// Le dice al intermediario a qué router lleva, o que a ninguno.
fn llevar_al_router(s: &State, cual: Option<Ipv4Addr>) -> bool {
    el_del_router(s).is_some_and(|a| {
        a.camino
            .lock()
            .is_ok_and(|c| c.as_ref().is_some_and(|c| c.dejar_router(cual)))
    })
}

/// El que tiene la página del router.
fn el_del_router(s: &State) -> Option<&Abierto> {
    if va_callado(s) {
        s.navegador.callado.as_ref().map(|(_, a)| a)
    } else {
        s.navegador.abierto.as_ref()
    }
}

fn va_callado(s: &State) -> bool {
    s.navegador.router.as_ref().is_some_and(|d| d.callado)
}

fn decir_al_del_router(s: &State, orden: Orden) {
    if let Some(a) = el_del_router(s) {
        let _ = a.manda.send(orden);
    }
}

/// Los que se le han pedido a esa página.
fn puertos_pedidos(s: &State) -> Option<Vec<Puerto>> {
    if va_callado(s) {
        crate::router::solo::puertos_de_ahora(s)
    } else {
        encargo_del_router(s).map(|e| e.puertos)
    }
}

/// En el router ese puerto es de otro aparato, y su regla no se toca: aquí se usa otro. Solo vale para los que se le habían
/// pedido a la página, que es quien lo dice.
fn dejar_ese_puerto(s: &mut State, puerto: u16) {
    let suyo = puertos_pedidos(s).is_some_and(|l| l.iter().any(|p| p.puerto == puerto));
    if s.navegador.router.is_none() || !suyo {
        let motivo = t!("Ahora no hay nada que cambiar en el router").to_owned();
        return decir_al_del_router(s, Orden::RouterPuertos(Err(motivo)));
    }
    let callado = s.navegador.callado.as_ref().map(|(n, _)| *n);
    let vez = callado.filter(|_| va_callado(s)).unwrap_or(s.navegador.vez);
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let cambian = motores.dejar_ese_puerto(puerto).await;
        let cambian = cambian.map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::DelNavegador(vez, Noticia::OtrosPuertos(cambian)));
    });
}

/// La guía sigue con los de ahora.
fn con_otros_puertos(s: &mut State, cambian: Result<Vec<(u16, u16)>, String>) {
    let cambian = match cambian {
        Ok(cambian) => cambian,
        Err(motivo) => return decir_al_del_router(s, Orden::RouterPuertos(Err(motivo))),
    };
    runtime::guardar_mudado(s);
    let guia = s.puertos.as_mut().and_then(|p| p.guia.as_mut());
    for regla in guia.into_iter().flat_map(|g| &mut g.reglas) {
        if let Some((_, nuevo)) = cambian.iter().find(|(viejo, _)| *viejo == regla.puerto) {
            regla.puerto = *nuevo;
        }
    }
    crate::router::solo::cambian_de_puerto(s, &cambian);
    let puertos = puertos_pedidos(s)
        .ok_or_else(|| t!("Ahora no hay nada que cambiar en el router").to_owned());
    decir_al_del_router(s, Orden::RouterPuertos(puertos));
}

/// Las reglas están puestas: se mira desde fuera como siempre.
fn comprobar_router(s: &mut State) {
    if s.comprobando_puertos {
        s.navegador.comprueba = Comprueba::LaSiguiente;
        return;
    }
    s.navegador.comprueba = Comprueba::Esta;
    runtime::abrir_puertos(s);
    if !s.comprobando_puertos {
        s.navegador.comprueba = Comprueba::Nada;
        let dice = t!("No se ha podido comprobar. Mira en Ajustes por qué red descarga Undaload")
            .to_owned();
        s.navegador.en_el_router = Some(EnElRouter::Comprobado(false, dice.clone()));
        decir_al_del_router(s, Orden::RouterFin { bien: false, dice });
        if hay_callado(s) {
            crate::router::solo::acabado(s, false);
        }
    }
}

/// Ya se sabe cómo están los puertos: si lo esperaba la ventana del router, se le cuenta.
pub(crate) fn al_saber_los_puertos(s: &mut State) {
    match std::mem::take(&mut s.navegador.comprueba) {
        Comprueba::Nada => return,
        Comprueba::LaSiguiente => return comprobar_router(s),
        Comprueba::Esta => {}
    }
    let (bien, dice) = s
        .puertos
        .as_ref()
        .map_or_else(Default::default, crate::puertos::como_han_quedado);
    if bien {
        // Ya se le dice que están abiertos.
        runtime::preferir(s, |p| p.en_el_router.clear());
    }
    s.navegador.en_el_router = Some(EnElRouter::Comprobado(bien, dice.clone()));
    decir_al_del_router(s, Orden::RouterFin { bien, dice });
    if s.navegador.router.as_ref().is_some_and(|d| d.callado) {
        crate::router::solo::acabado(s, bien);
    }
}

/// Arranca el proceso y lleva los recados de un lado a otro hasta que se cierra.
async fn hablar(
    empezar: Empezar,
    mut ordenes: mpsc::UnboundedReceiver<Orden>,
    dejado: oneshot::Receiver<()>,
    buzon: &Buzon,
    vez: u64,
    pid: &AtomicI32,
) -> Result<(), String> {
    let no_abre = |e: std::io::Error| {
        tf!(
            "No se pudo abrir el navegador: {}",
            undaload_engines::fallos::causa(&e)
        )
    };
    olvidar_lo_viejo(&empezar.espera).await;
    tokio::fs::create_dir_all(&empezar.espera)
        .await
        .map_err(no_abre)?;
    let mut proceso = undaload_navega::orden()
        .map(tokio::process::Command::from)
        .and_then(|mut orden| {
            orden
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                // Al cerrarse la app se queda sin entrada y se va él, después de apuntar lo que estaba abierto.
                .kill_on_drop(false)
                .spawn()
        })
        .map_err(no_abre)?;
    let suyo = proceso.id().and_then(|n| i32::try_from(n).ok());
    pid.store(suyo.unwrap_or_default(), Ordering::Release);
    let (mut entrada, salida) = proceso
        .stdin
        .take()
        .zip(proceso.stdout.take())
        .ok_or(t!("No se pudo hablar con el navegador"))?;
    let escribir = async {
        let primera = Orden::Empezar(Box::new(empezar));
        let mut orden = Some(primera);
        while let Some(una) = orden {
            let mut linea = serde_json::to_vec(&una).unwrap_or_default();
            linea.push(b'\n');
            if entrada.write_all(&linea).await.is_err() {
                break;
            }
            orden = ordenes.recv().await;
        }
        // Sin órdenes no se acaba: la entrada sigue abierta mientras viva la ventana.
        std::future::pending::<()>().await;
    };
    let leer = async {
        let mut lineas = BufReader::new(salida);
        loop {
            let mut linea = Vec::new();
            let leido = (&mut lineas)
                .take(dicho::MAX_LINEA)
                .read_until(b'\n', &mut linea)
                .await;
            if !leido.is_ok_and(|n| n > 0) || !linea.ends_with(b"\n") {
                return;
            }
            if let Some(aviso) = std::str::from_utf8(&linea).ok().and_then(dicho::entender) {
                buzon.enviar(Evento::DelNavegador(vez, Noticia::Dice(aviso)));
            }
        }
    };
    let pedido = tokio::select! {
        () = escribir => false,
        () = leer => false,
        // Ya no se quiere: se le cierra la entrada, y él apunta lo que tenía abierto y se va.
        _ = dejado => true,
    };
    drop(entrada);
    match tokio::time::timeout(PARA_IRSE, proceso.wait()).await {
        Ok(Ok(fin)) if fin.success() => Ok(()),
        Ok(fin) => {
            diario::anotar("navegador", format!("ha acabado mal: {fin:?}"));
            Err(t!("El navegador se ha cerrado de golpe").to_owned())
        }
        Err(plazo) => {
            diario::anotar("navegador", format!("no se iba: {plazo}"));
            let _ = proceso.kill().await;
            if pedido {
                Ok(())
            } else {
                Err(t!("El navegador no contestaba y se ha cerrado").to_owned())
            }
        }
    }
}

/// Quita lo que dejaron otras veces en la carpeta de espera. Lo de hace menos de un día puede estar
/// analizándose.
async fn olvidar_lo_viejo(espera: &Path) {
    const VIEJO: Duration = Duration::from_secs(86_400);
    let Some(todas) = espera.parent().map(Path::to_owned) else {
        return;
    };
    let _ = tokio::task::spawn_blocking(move || {
        for una in std::fs::read_dir(todas).into_iter().flatten().flatten() {
            let edad = una.metadata().and_then(|m| m.modified()).ok();
            if edad.is_some_and(|m| m.elapsed().is_ok_and(|e| e > VIEJO)) {
                let _ = std::fs::remove_dir_all(una.path());
            }
        }
    })
    .await;
}

/// Cierra el navegador, si está abierto.
fn cerrar(s: &mut State) -> bool {
    let del_callado = s.navegador.router.take_if(|d| d.callado);
    for nombre in s.navegador.bajadas.corta() {
        let dicho = tf!("«{nombre}» no ha acabado de descargarse: se ha cerrado el navegador");
        s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), dicho);
        avisar_fuera(s, false, t!("Mira por qué en Undaload"));
    }
    s.navegador.esperan.clear();
    if s.navegador.router.take().is_some() {
        s.navegador.comprueba = Comprueba::Nada;
    }
    // Lo que hace el otro no depende de este.
    s.navegador.router = del_callado;
    s.navegador.abierto.take().is_some()
}

/// Se ha elegido otra VPN, o ninguna. Lo que hubiera en marcha ya se ha cortado: sigue por la nueva.
pub(crate) fn al_cambiar_de_red(s: &mut State) {
    let Ok(por) = por_donde(s) else { return };
    if let Some(a) = &mut s.navegador.abierto
        && a.por != Por::Tor
        && a.por != por
    {
        a.por = por.clone();
        let _ = a.manda.send(Orden::Por(por));
    }
}

/// Se ha encendido o apagado la búsqueda privada. Las sesiones de antes no pueden seguir por el otro lado: quien
/// las viera ataría a la misma persona las dos direcciones.
pub(crate) fn al_cambiar_la_privada(s: &mut State) {
    if cerrar(s) {
        contar_lo_del_router(s);
        s.avisar(
            Tono::Bien,
            if s.preferencias.privada {
                t!("El navegador se ha cerrado. Al abrirlo otra vez irá por Tor")
            } else {
                t!("El navegador se ha cerrado: iba por Tor, y ya no toca")
            },
        );
    }
}

/// ¿Tiene la persona delante el navegador? Mientras lo mira, el candado no se cierra solo.
pub(crate) fn delante(s: &State) -> bool {
    s.navegador.abierto.as_ref().is_some_and(|a| {
        let pid = a.pid.load(Ordering::Acquire);
        pid > 0 && undaload_navega::motor::esta_delante(pid)
    })
}

/// Cómo va Tor, dicho para él.
fn como_va_tor(tor: &EstadoTor, via: Via) -> dicho::Tor {
    match via {
        Via::Tor => {}
        Via::Avisando => return dicho::Tor::Avisando,
        Via::Esperando => return dicho::Tor::Esperando,
        Via::Normal => return dicho::Tor::Normal,
    }
    match tor {
        EstadoTor::Conectando(va) => dicho::Tor::Conectando(*va),
        EstadoTor::Lista => dicho::Tor::Listo,
        // Se acaba de pedir: está a punto de empezar.
        EstadoTor::Apagada => dicho::Tor::Conectando(0),
        EstadoTor::Volviendo => dicho::Tor::Volviendo,
        EstadoTor::Fallo(motivo) => dicho::Tor::No(motivo.clone()),
    }
}

/// Le cuenta los cambios de aspecto, del candado y de Tor. Se llama en cada vuelta.
pub(crate) fn al_dia(s: &mut State) {
    if s.navegador.abierto.is_none() {
        return;
    }
    let (ahora, tapado) = (aspecto(s), crate::candado::cerrado(s));
    let tor = s.preferencias.privada.then(|| como_va_tor(&s.tor, s.via));
    let Some(a) = &mut s.navegador.abierto else {
        return;
    };
    if a.aspecto != ahora {
        a.aspecto = ahora.clone();
        let _ = a.manda.send(Orden::Aspecto(ahora));
    }
    if a.tapado != tapado {
        a.tapado = tapado;
        let _ = a.manda.send(Orden::Candado(tapado));
    }
    if let Some(tor) = tor.filter(|_| a.por == Por::Tor)
        && a.tor.as_ref() != Some(&tor)
    {
        a.tor = Some(tor.clone());
        let _ = a.manda.send(Orden::Tor(tor));
    }
}

/// Una página no se ha abierto: mira si la corta el operador y le dice qué hacer con ella. Se contesta siempre: puede estar
/// esperándola el asistente.
fn mirar_si_la_cortan(s: &State, pestana: u64, url: String) {
    let Some(manda) = s.navegador.abierto.as_ref().map(|a| a.manda.clone()) else {
        return;
    };
    let infra = s.entorno.infra();
    s.entorno.lanzar(async move {
        // Si se ha cerrado entretanto, no hay a quién decírselo.
        let decir = |que| {
            let _ = manda.send(Orden::Corte(pestana, url.clone(), que));
        };
        let cortadas = infra.cortadas();
        let paso = cortadas.mirar(&url, || decir(dicho::Corte::Probando)).await;
        decir(match paso {
            Seguir::NoEsCorte => dicho::Corte::No,
            Seguir::PorTor(_) => dicho::Corte::PorTor,
            Seguir::HayQuePreguntar => dicho::Corte::Preguntar,
            Seguir::TorNoPuede(motivo) => dicho::Corte::TorNoPuede(motivo),
        });
    });
}

fn decir(s: &State, orden: Orden) {
    if let Some(a) = &s.navegador.abierto {
        let _ = a.manda.send(orden);
    }
}

/// Llega algo del que entra en el router sin enseñarse. De él solo se atiende lo del router.
fn recibir_del_callado(s: &mut State, que: Noticia) {
    match que {
        Noticia::Dice(
            aviso @ (Aviso::PideRouter
            | Aviso::RouterGuarda(_)
            | Aviso::RouterQuita(_)
            | Aviso::RouterOcupado(_)
            | Aviso::PideClaveRouter
            | Aviso::RouterPuesto),
        ) => atender(s, aviso),
        Noticia::Dice(Aviso::RouterParado(por)) => {
            s.navegador.en_el_router = Some(EnElRouter::Parado(por.clone()));
            crate::router::solo::parado(s, por);
        }
        Noticia::Dice(Aviso::RouterSinMirar) => s.navegador.a_la_vista = false,
        // La persona ha cerrado la ventana con lo que quedaba.
        Noticia::Dice(Aviso::RouterFuera) => {
            dejar_al_callado(s);
            contar_lo_del_router(s);
            crate::router::solo::dejado(s);
        }
        Noticia::Dice(Aviso::Impedido(motivo)) => {
            diario::anotar("router", format!("no se abre: {motivo}"));
            crate::router::solo::parado(s, Parado::NoAbre);
        }
        Noticia::Router(mirada, aqui) if mirada == s.navegador.mirada => router_mirado(s, aqui),
        Noticia::OtrosPuertos(cambian) => con_otros_puertos(s, cambian),
        Noticia::Cerrado(motivo) => {
            if let Some(motivo) = motivo {
                diario::anotar("router", format!("se ha cerrado: {motivo}"));
            }
            dejar_al_callado(s);
            contar_lo_del_router(s);
            crate::router::solo::parado(s, Parado::NoAbre);
        }
        // Ni enlaces, ni archivos, ni nada del asistente.
        _ => {}
    }
}

/// Llega algo del navegador.
pub(crate) fn recibir(s: &mut State, vez: u64, que: Noticia) {
    if s.navegador.callado.as_ref().is_some_and(|(n, _)| *n == vez) {
        return recibir_del_callado(s, que);
    }
    // Lo que ya se estaba analizando se acaba de guardar aunque se haya cerrado.
    if vez != s.navegador.vez && !matches!(que, Noticia::Analizado { .. }) {
        return;
    }
    match que {
        Noticia::Dice(aviso) => atender(s, aviso),
        Noticia::Cerrado(motivo) => {
            // Se ha ido sin decir nada de estas: nadie ha entrado.
            for (_, al_acabar) in std::mem::take(&mut s.navegador.entrando.0) {
                al_acabar(s, None);
            }
            for (_, al_acabar) in std::mem::take(&mut s.navegador.pasan.0) {
                al_acabar(s, false);
            }
            let router = s
                .navegador
                .router
                .as_ref()
                .filter(|d| d.a_solas)
                .map(|d| d.ip);
            let estaba = cerrar(s);
            if let Some(motivo) = motivo.filter(|_| estaba) {
                s.avisar(Tono::Mal(Sujeto::llamado(t!("Navegador"))), motivo);
                if let Some(ip) = router {
                    otra_vez_el_router(s, ip);
                }
            }
            contar_lo_del_router(s);
        }
        // Mientras se miraba pudo cerrarse la ventana, pedirse otro o cambiar otra vez la red.
        Noticia::Router(mirada, aqui) if mirada == s.navegador.mirada => router_mirado(s, aqui),
        Noticia::Router(..) => {}
        Noticia::OtrosPuertos(cambian) => con_otros_puertos(s, cambian),
        Noticia::Filtro(Ok(carpeta)) => decir(s, Orden::Filtro(carpeta)),
        Noticia::Filtro(Err(motivo)) => decir(s, Orden::SinFiltro(motivo)),
        Noticia::Analizado {
            ruta,
            nombre,
            empezo,
            resumen,
        } => analizado(s, &ruta, &nombre, empezo, resumen),
    }
}

fn con_el_camino<T>(s: &State, hacer: impl FnOnce(&Camino) -> T) -> Option<T> {
    let camino = &s.navegador.abierto.as_ref()?.camino;
    camino.lock().ok()?.as_ref().map(hacer)
}

/// Lo que se busque y se navegue desde ahora por Tor no se puede unir con lo de antes. Primero se olvidan los caminos y
/// después se corta lo abierto: al revés, lo nuevo podría entrar por los de antes.
pub(crate) fn identidad_nueva(s: &mut State) {
    s.entorno.infra().identidad_nueva();
    let _ = con_el_camino(s, Camino::identidad_nueva);
    decir(s, Orden::IdentidadNueva);
}

/// Desde Ajustes: ahí no se ve el navegador, y hay que decir que se ha hecho.
pub(crate) fn pedir_identidad_nueva(s: &mut State) {
    if s.preferencias.privada {
        identidad_nueva(s);
        s.avisar(
            Tono::Bien,
            t!("Identidad nueva: lo de ahora no se puede unir con lo de antes"),
        );
    }
}

fn atender(s: &mut State, aviso: Aviso) {
    match aviso {
        Aviso::Listo => preparar_filtro(s),
        Aviso::Impedido(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Navegador"))), motivo),
        Aviso::Bajar(enlaces) => {
            bajar(s, enlaces);
        }
        Aviso::BajarParaElAsistente(enlaces) => {
            let cuantos = bajar(s, enlaces);
            let pedidas = &s.navegador.bajadas.pedidas;
            pedidas.fetch_add(cuantos, Ordering::Relaxed);
        }
        Aviso::PideGuardar(nombre) => s.navegador.bajadas.pregunta(nombre),
        Aviso::NoGuarda(nombre) => s.navegador.bajadas.dice_que_no(&nombre),
        Aviso::Baja(nombre) => s.navegador.bajadas.empieza(&nombre),
        Aviso::NoBaja(nombre) => no_llega(s, &nombre),
        Aviso::Archivo {
            ruta,
            nombre,
            hace,
            del_asistente,
        } => {
            let ahora = Instant::now();
            let empezo = ahora.checked_sub(hace).unwrap_or(ahora);
            recoger(s, ruta, nombre, del_asistente.then_some(empezo));
        }
        Aviso::DelMac { enlaces, archivos } => {
            crate::sistema::abrir_ventana();
            if let Some(uno) = enlaces.first() {
                runtime::abrir_enlace(s, uno);
            }
            if !archivos.is_empty() {
                runtime::recibir_archivos(s, &archivos);
            }
        }
        Aviso::Vuelve(donde) => {
            crate::sistema::abrir_ventana();
            crate::compras::entrar::vuelve(s, &donde);
        }
        Aviso::SesionDeFuente(fuente, galletas) => {
            crate::sistema::abrir_ventana();
            acaba_de_entrar(s, fuente, galletas);
        }
        Aviso::HaPasado(numero, pasa) => {
            if let Some(al_acabar) = s.navegador.pasan.0.remove(&numero) {
                // Lo que la persona haya tocado ahí era para esto: el asistente puede volver.
                s.navegador.parado = false;
                al_acabar(s, pasa);
            }
        }
        Aviso::NoLlega(pestana, url) => mirar_si_la_cortan(s, pestana, url),
        Aviso::QuiereCortadas(si, pestana, url) => {
            crate::corte::elegir(s, si);
            if si {
                mirar_si_la_cortan(s, pestana, url);
            }
        }
        Aviso::PideTor if s.preferencias.privada => runtime::volver_a_probar_tor(s),
        Aviso::PideTor => {}
        Aviso::EsperaATor if s.preferencias.privada => crate::si_tor_falla::esperar(s),
        Aviso::EsperaATor => {}
        Aviso::PideOtraSalida(sitio) if s.preferencias.privada => {
            if con_el_camino(s, |c| c.otra_salida(&sitio)).is_some() {
                decir(s, Orden::OtraSalida(sitio));
            }
        }
        Aviso::PideMiConexion(numero) if s.preferencias.privada => {
            if con_el_camino(s, |c| c.dejar_por_la_normal(numero)).is_some() {
                decir(s, Orden::PorMiConexion(numero));
            }
        }
        Aviso::PideIdentidadNueva if s.preferencias.privada => identidad_nueva(s),
        Aviso::PideOtraSalida(_) | Aviso::PideMiConexion(_) | Aviso::PideIdentidadNueva => {}
        Aviso::PideSinCifrar(servidor) => {
            if con_el_camino(s, |c| c.dejar_sin_cifrar(&servidor)) == Some(true) {
                decir(s, Orden::SinCifrar(servidor));
            }
        }
        Aviso::Contesta(numero, que) => {
            if let Some(quien) = s.navegador.esperan.remove(&numero) {
                let _ = quien.send(que);
            }
        }
        Aviso::PideRouter => dejar_router(s),
        Aviso::RouterGuarda(puerto) => {
            let dicho = puerto.dicho();
            if !s.preferencias.en_el_router.contains(&dicho) {
                runtime::preferir(s, |p| p.en_el_router.push(dicho));
            }
            // Sin saber qué router es, después no se podría decir que es suya.
            if let Some((d, huella)) = s.navegador.router.clone().and_then(|d| {
                let huella = d.red.clone()?;
                Some((d, huella))
            }) {
                crate::router::apuntar(
                    s,
                    crate::router::ReglaPuesta {
                        router: d.ip,
                        huella,
                        mac: d.mac,
                        puerto: puerto.puerto,
                        tcp: puerto.tcp,
                        udp: puerto.udp,
                    },
                );
            }
        }
        Aviso::RouterOcupado(puerto) => dejar_ese_puerto(s, puerto.puerto),
        Aviso::RouterQuita(cual) => {
            if let Some(d) = s.navegador.router.clone() {
                crate::router::olvidar(s, d.ip, &d.red.unwrap_or_default(), cual);
            }
        }
        Aviso::PideClaveRouter => {
            if let Some(d) = s.navegador.router.clone() {
                crate::claves::para_el_router(s, d.ip, &d.red.unwrap_or_default());
            }
        }
        Aviso::RouterParado(por) => {
            s.navegador.en_el_router = Some(EnElRouter::Parado(por));
        }
        // Al quitarlas no hay nada que mirar desde fuera.
        Aviso::RouterPuesto if crate::router::solo::quitando(s) => {
            crate::router::solo::acabado(s, true);
        }
        Aviso::RouterPuesto if s.navegador.router.is_some() => comprobar_router(s),
        Aviso::RouterPuesto => {}
        Aviso::RouterFuera => {
            (s.navegador.router, s.navegador.comprueba) = (None, Comprueba::Nada);
            s.navegador.mirada += 1;
            llevar_al_router(s, None);
            if !s.preferencias.en_el_router.is_empty() {
                // Se ha cerrado la que estaba delante.
                crate::sistema::abrir_ventana();
            }
            contar_lo_del_router(s);
        }
        Aviso::RouterSinMirar => {}
        // A quien esperaba se le cierra la puerta: lo que pidió ya no se hace.
        Aviso::SesionOlvidada(suya) => s.avisar(Tono::Bien, sin_sesion(suya)),
        Aviso::LoLlevaLaPersona => {
            s.navegador.parado = true;
            s.navegador.esperan.clear();
        }
    }
}

/// Lo que se ha pedido bajar sale en el cuadro de siempre: ahí se elige y se dice que sí.
///
/// Contesta cuántos han salido.
pub(crate) fn bajar(s: &mut State, enlaces: Vec<String>) -> usize {
    let enlaces: Vec<String> = enlaces
        .into_iter()
        .take(MAX_ENLACES)
        .filter(|e| Enlace::de_fuera(e).is_some())
        .collect();
    let fin = match enlaces.as_slice() {
        [] => Err(t!("Undaload no sabe descargar eso").to_owned()),
        [uno] => {
            runtime::abrir_enlace(s, uno);
            Ok(t!("Está en Undaload: ahí eliges cómo descargarlo").to_owned())
        }
        varios => {
            runtime::pegar(s, &varios.join("\n"));
            Ok(tf!(
                "Los {} están en Undaload: ahí los eliges",
                varios.len()
            ))
        }
    };
    if fin.is_ok() {
        crate::sistema::abrir_ventana();
    }
    decir(s, Orden::Bajado(fin));
    enlaces.len()
}

/// Lo dice macOS si la app no está delante, sin el nombre: lo puede leer cualquiera.
fn avisar_fuera(s: &State, bien: bool, que: &str) {
    if s.preferencias.avisar {
        let titular = if bien {
            t!("Ha acabado la descarga que pediste")
        } else {
            t!("La descarga que pediste no se ha guardado")
        };
        let aviso = AvisoDelMac::nuevo(
            "navegador",
            titular,
            que,
            avisos_del_mac::Destino::Asistente,
        );
        crate::sistema::avisar(s.permiso_avisos, &aviso);
    }
}

/// Uno que no se va a guardar. En el navegador ya se ha dicho; aquí, solo si se había dicho que se avisaría.
fn no_llega(s: &mut State, nombre: &str) {
    if s.navegador.bajadas.deja(nombre) {
        s.avisar(
            Tono::Mal(Sujeto::llamado(nombre)),
            tf!("No ha llegado entero: {nombre}"),
        );
        avisar_fuera(s, false, t!("Mira por qué en Undaload"));
    }
}

/// Un archivo que ha dejado una web con su sesión. Hasta que el análisis lo dé por bueno no sale de la carpeta
/// de espera. `empezo`, si es para el asistente: cuándo empezó a bajar.
fn recoger(s: &mut State, ruta: PathBuf, nombre: String, empezo: Option<Instant>) {
    let del_asistente = empezo.is_some();
    let Some(espera) = s
        .entorno
        .junto_a_ajustes("navegador")
        .map(|c| c.join("espera"))
    else {
        if del_asistente {
            no_llega(s, &nombre);
        }
        return;
    };
    // Solo de ahí, y siendo un archivo: la ruta la dice otro proceso.
    let suya = espera
        .canonicalize()
        .ok()
        .zip(ruta.canonicalize().ok())
        .is_some_and(|(espera, real)| {
            real.starts_with(espera) && ruta.symlink_metadata().is_ok_and(|m| m.is_file())
        });
    if !suya {
        if del_asistente {
            no_llega(s, &nombre);
        }
        return;
    }
    if runtime::es_torrent(&ruta) {
        if del_asistente && s.navegador.bajadas.deja(&nombre) {
            avisar_fuera(s, true, t!("El torrent está en Undaload"));
        }
        crate::sistema::abrir_ventana();
        if s.preferencias.privada {
            // Un torrent no va por Tor: antes de que salga nada se dice, y se elige.
            runtime::abrir_enlace(s, &ruta.to_string_lossy());
        } else {
            runtime::recibir_archivos(s, &[ruta]);
        }
        decir(
            s,
            Orden::Bajado(Ok(t!("El torrent está en Undaload").to_owned())),
        );
        return;
    }
    let Some(gate) = s.entorno.analizador() else {
        let motivo = t!("Ahora no se puede analizar: no se guarda");
        if del_asistente && s.navegador.bajadas.deja(&nombre) {
            s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo);
            avisar_fuera(s, false, motivo);
        }
        decir(s, Orden::Bajado(Err(motivo.to_owned())));
        return;
    };
    if del_asistente {
        s.navegador.bajadas.ha_llegado(&nombre);
    }
    let (vez, buzon) = (s.navegador.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let asa = tokio::runtime::Handle::current();
        let suya = ruta.clone();
        let mirado = tokio::task::spawn_blocking(move || {
            let gate = gate();
            let id = format!("navegador:{}", suya.display());
            asa.block_on(verificar_contenido(&gate, &id, &suya))
        })
        .await;
        let resumen = match mirado {
            Ok(Ok(resumen)) => Ok(Box::new(resumen)),
            Ok(Err(e)) => Err(undaload_engines::fallos::en_frase(e)),
            Err(e) => {
                diario::anotar("navegador", format!("análisis: {e}"));
                Err(t!("el análisis se ha cerrado de golpe").to_owned())
            }
        };
        buzon.enviar(Evento::DelNavegador(
            vez,
            Noticia::Analizado {
                ruta,
                nombre,
                empezo,
                resumen,
            },
        ));
    });
}

fn analizado(
    s: &mut State,
    ruta: &Path,
    nombre: &str,
    empezo: Option<Instant>,
    resumen: Result<Box<Resumen>, String>,
) {
    // Lo que se dice fuera de la app va sin nombres.
    let (fin, fuera, analisis) = match resumen {
        Ok(r) if runtime::con_malware(&r) => (
            Err(tf!(
                "Se ha apartado «{nombre}»: el análisis ha encontrado malware"
            )),
            t!("El análisis ha encontrado malware y se ha apartado"),
            None,
        ),
        Ok(r) => {
            crate::biblioteca::acciones::traer_a_undaload(s, &[ruta.to_owned()], true);
            if let Some(empezo) = empezo {
                s.navegador.bajadas.acaba(empezo, nombre);
            }
            let analisis = descarga::en_corto(&Verificacion::Hecha(*r), false);
            let fuera = if analisis.tinte == Tinte::Bien {
                t!("Está en tu Biblioteca. El análisis no ha encontrado malware conocido")
            } else {
                t!("Está en tu Biblioteca. Antes de abrirla, mira en Undaload qué dice el análisis")
            };
            (
                Ok(tf!("«{nombre}» está en tu Biblioteca")),
                fuera,
                Some(analisis),
            )
        }
        // Sin analizar no se entrega.
        Err(motivo) => (
            Err(tf!("«{nombre}» no se ha guardado: {motivo}")),
            t!("Mira por qué en Undaload"),
            None,
        ),
    };
    let se_avisa = empezo.is_some() && s.navegador.bajadas.deja(nombre);
    match &fin {
        Err(motivo) => {
            let sobra = ruta.to_owned();
            s.entorno.en_fila(move || {
                let _ = std::fs::remove_file(sobra);
            });
            s.avisar(Tono::Mal(Sujeto::llamado(nombre)), motivo.clone());
        }
        Ok(dicho) if se_avisa => {
            let bien = analisis.as_ref().is_some_and(|a| a.tinte == Tinte::Bien);
            let tono = if bien { Tono::Bien } else { Tono::Ojo };
            let analisis = analisis.map(|a| a.texto).unwrap_or_default();
            s.poner_aviso(crate::errores::Aviso {
                texto: dicho.clone(),
                detalle: analisis,
                tono,
                hasta: None,
                lleva: None,
            });
        }
        Ok(_) => {}
    }
    if se_avisa {
        avisar_fuera(s, fin.is_ok(), fuera);
    }
    decir(s, Orden::Bajado(fin));
}

// ----------------------------------------------------------------------------------------------- el filtro

/// Le da las listas que haya y, si ya no valen, trae otras por el mismo camino que las páginas.
fn preparar_filtro(s: &State) {
    let Some(carpeta) = s
        .entorno
        .junto_a_ajustes("navegador")
        .map(|c| c.join("filtro"))
    else {
        return;
    };
    let Some(camino) = s.navegador.abierto.as_ref().map(|a| a.camino.clone()) else {
        return;
    };
    let (vez, buzon) = (s.navegador.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let suya = carpeta.clone();
        let _ = tokio::task::spawn_blocking(move || recuperar_filtro(&suya)).await;
        let edad = tokio::fs::metadata(&carpeta)
            .await
            .and_then(|m| m.modified())
            .ok()
            .map(|m| m.elapsed().unwrap_or_default());
        let decir = |fin| buzon.enviar(Evento::DelNavegador(vez, Noticia::Filtro(fin)));
        if edad.is_some() {
            decir(Ok(carpeta.clone()));
        }
        if edad.is_some_and(|e| e < VALEN) {
            return;
        }
        // La clave y el puerto se copian: el cerrojo no se puede tener mientras se espera a la red.
        let Some(recado) = camino
            .lock()
            .ok()
            .and_then(|c| c.as_ref().map(Camino::recado))
        else {
            return;
        };
        decir(traer_filtro(&recado, &carpeta).await.map(|()| carpeta));
    });
}

/// Trae las listas a esa carpeta si faltan o ya no valen, por donde diga ese recado.
pub(crate) async fn filtro_al_dia(
    recado: &undaload_engines::camino::Recado,
    carpeta: &Path,
) -> Result<(), String> {
    let edad = std::fs::metadata(carpeta)
        .and_then(|m| m.modified())
        .ok()
        .map(|m| m.elapsed().unwrap_or_default());
    if edad.is_some_and(|e| e < VALEN) {
        return Ok(());
    }
    traer_filtro(recado, carpeta).await
}

async fn traer_filtro(
    recado: &undaload_engines::camino::Recado,
    carpeta: &Path,
) -> Result<(), String> {
    let mut textos = Vec::new();
    for (_, url) in filtro::LISTAS {
        let texto = recado
            .traer(url, filtro::MAX_LISTA)
            .await
            .map_err(undaload_engines::fallos::en_frase)?;
        if !filtro::es_una_lista(&texto) {
            return Err(t!("la lista no ha llegado entera").to_owned());
        }
        textos.push(texto);
    }
    let carpeta = carpeta.to_owned();
    tokio::task::spawn_blocking(move || poner_filtro(&textos, &carpeta))
        .await
        .map_err(|e| {
            diario::anotar("navegador", format!("listas: {e}"));
            t!("no se han podido preparar las listas").to_owned()
        })?
}

/// Si la app se cerró a medio cambiar las listas, las de antes siguen apartadas: vuelven a su sitio. Solo entran si no
/// hay otras puestas, que a una carpeta con algo dentro no se le puede dar su nombre.
fn recuperar_filtro(carpeta: &Path) {
    if std::fs::rename(carpeta.with_extension("viejo"), carpeta).is_ok() {
        diario::anotar("navegador", "listas: vuelven las que se quedaron apartadas");
    }
}

/// Escribe las reglas al lado y las cambia de una vez: un corte no deja medio filtro. Si no se puede cambiar, sigue el
/// que había; y si tampoco puede volver, se queda apartado hasta la próxima vez.
fn poner_filtro(textos: &[String], carpeta: &Path) -> Result<(), String> {
    // Con el navegador cerrado y vuelto a abrir puede haber dos trayéndolas: mezcladas quedarían a medias, y con fecha de
    // hoy.
    static DE_UNO_EN_UNO: Mutex<()> = Mutex::new(());
    let _turno = DE_UNO_EN_UNO.lock().unwrap_or_else(PoisonError::into_inner);
    let textos: Vec<&str> = textos.iter().map(String::as_str).collect();
    // Antes de tocar nada: si no caben, sigue entero el que hay.
    let Some(tandas) = filtro::pasar(&textos) else {
        diario::anotar("navegador", "listas: no caben; siguen las que había");
        return Err(t!("las listas ocupan demasiado").to_owned());
    };
    let nueva = carpeta.with_extension("nuevo");
    let fallo = |e: std::io::Error| undaload_engines::fallos::causa(&e);
    let _ = std::fs::remove_dir_all(&nueva);
    std::fs::create_dir_all(&nueva).map_err(fallo)?;
    for (i, tanda) in tandas.iter().enumerate() {
        std::fs::write(nueva.join(format!("{i:02}.json")), tanda).map_err(fallo)?;
    }
    // Borrarlo antes de poner el otro lo dejaría a medias, y con fecha de hoy pasaría por bueno.
    recuperar_filtro(carpeta);
    let viejo = carpeta.with_extension("viejo");
    let _ = std::fs::remove_dir_all(&viejo);
    let habia = std::fs::rename(carpeta, &viejo).is_ok();
    poner_el_nuevo(&nueva, carpeta, habia.then_some(viejo.as_path())).map_err(fallo)
}

/// El último paso, con el de antes ya apartado. No se borra hasta que el nuevo está en su sitio.
fn poner_el_nuevo(nueva: &Path, carpeta: &Path, viejo: Option<&Path>) -> std::io::Result<()> {
    let fin = std::fs::rename(nueva, carpeta);
    if let Some(viejo) = viejo {
        if fin.is_ok() {
            let _ = std::fs::remove_dir_all(viejo);
        } else {
            let _ = std::fs::rename(viejo, carpeta).ha_fallado("navegador");
        }
    }
    fin
}

// ------------------------------------------------------------------------------------------ para el asistente

/// Está abierto, y se le puede pedir algo.
#[must_use]
pub fn abierto(s: &State) -> bool {
    s.navegador.abierto.is_some()
}

/// Pide algo de la página que la persona tiene delante. Aquí no se decide si se puede: eso lo mira antes quien
/// lleva los permisos. Quien espera se entera si se cierra o si la persona sigue ella.
///
/// # Errors
/// Si no hay navegador, o la persona ha parado al asistente y aún no le ha pedido otra cosa.
pub fn pedir(s: &mut State, que: Pedido) -> Result<oneshot::Receiver<Contestado>, SinPagina> {
    let a = s.navegador.abierto.as_ref().ok_or(SinPagina::Cerrado)?;
    if s.navegador.parado {
        return Err(SinPagina::Parado);
    }
    s.navegador.siguiente += 1;
    let numero = s.navegador.siguiente;
    a.manda
        .send(Orden::Asistente(numero, que))
        .map_err(|_| SinPagina::Cerrado)?;
    let (contesta, espera) = oneshot::channel();
    s.navegador.esperan.insert(numero, contesta);
    Ok(espera)
}

/// La persona le ha pedido otra cosa al asistente: puede volver a la página.
pub fn otra_tarea(s: &mut State) {
    s.navegador.parado = false;
}

/// Abre una página donde haya elegido la persona: aquí, sin dejar rastro, o en su navegador de siempre.
pub fn abrir_web(s: &mut State, url: &str, tx: &mut Tx) {
    let _ = se_abre_la_web(s, url, tx);
}

/// Lo mismo, y dice si se ha abierto. Si no, ya se ha avisado.
pub fn se_abre_la_web(s: &mut State, url: &str, tx: &mut Tx) -> bool {
    if s.preferencias.paginas_aqui {
        abrir_aqui(s, url);
        s.navegador.abierto.is_some()
    } else {
        se_abre_en_el_mac(s, url, tx)
    }
}

/// La abre en el navegador de Undaload. Si la persona tiene cuenta en ese sitio, con su sesión.
pub fn abrir_aqui(s: &mut State, url: &str) {
    let entra = con_su_cuenta(s, url).map_or(Entra::SinRastro, Entra::Con);
    abrir_con(s, Some(url.to_owned()), entra);
}

/// Abre aquí una web en la que se entra, que al acabar manda a `vuelta`: una dirección de este Mac en la que espera la
/// app. El navegador no va a ella, se la cuenta a la app. Dice si se ha abierto.
pub(crate) fn abrir_para_entrar(s: &mut State, url: &str, vuelta: &str) -> bool {
    if s.navegador.abierto.is_none() {
        abrir(s, None);
    }
    let Some(a) = &s.navegador.abierto else {
        return false;
    };
    let pid = a.pid.load(Ordering::Acquire);
    if pid > 0 {
        undaload_navega::motor::ceder(pid);
    }
    decir(
        s,
        Orden::AbrirParaEntrar {
            url: url.to_owned(),
            vuelta: vuelta.to_owned(),
        },
    );
    true
}

/// Lo que hace quien ha pedido entrar en una fuente cuando la persona acaba: con las galletas de su origen, que pueden ser
/// ninguna, o sin ellas si ha cerrado la página sin decir que ya está.
type AlEntrar = Box<dyn FnOnce(&mut State, Option<Vec<Galleta>>) + Send>;

/// En qué fuentes está entrando la persona, y a quién se le dice.
#[derive(Default)]
struct Entrando(HashMap<Fuente, AlEntrar>);

impl std::fmt::Debug for Entrando {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Entrando").field(&self.0.len()).finish()
    }
}

/// Abre la web de una fuente para que la persona entre en ella. `al_acabar` se llama una vez, pase lo que pase.
pub(crate) fn entrar_en_fuente(
    s: &mut State,
    que: EnFuente,
    al_acabar: impl FnOnce(&mut State, Option<Vec<Galleta>>) + Send + 'static,
) {
    // Si ya se estaba entrando en ella, quien lo pidió antes deja de esperar.
    acaba_de_entrar(s, que.fuente, None);
    if s.navegador.abierto.is_none() {
        abrir(s, None);
    }
    let Some(a) = &s.navegador.abierto else {
        // Por qué no se abre ya está dicho.
        return al_acabar(s, None);
    };
    let pid = a.pid.load(Ordering::Acquire);
    if pid > 0 {
        undaload_navega::motor::ceder(pid);
    }
    let fuente = que.fuente;
    let _ = s.navegador.entrando.0.insert(fuente, Box::new(al_acabar));
    decir(s, Orden::EntrarEnFuente(que));
}

/// Lo que hace quien espera a que la persona pase algo: con `true`, ya puede seguir en esa página.
type AlPasar = Box<dyn FnOnce(&mut State, bool) + Send>;

#[derive(Default)]
struct Pasan(HashMap<u64, AlPasar>);

/// Algo que solo puede pasar la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Paso {
    /// Dónde está. Sin dirección, en la página que tiene delante.
    pub url: Option<String>,
    pub para: Puerta,
}

/// Le pone delante lo que tiene que pasar ella, y llama a `al_acabar` en cuanto pasa, sin que tenga que decir nada. Se llama
/// una vez, pase lo que pase: con `false`, si lo deja o se cierra el navegador.
pub(crate) fn que_pase_ella(
    s: &mut State,
    paso: Paso,
    al_acabar: impl FnOnce(&mut State, bool) + Send + 'static,
) {
    if s.navegador.abierto.is_none() && paso.url.is_some() {
        abrir(s, None);
    }
    let Some(a) = &s.navegador.abierto else {
        return al_acabar(s, false);
    };
    let pid = a.pid.load(Ordering::Acquire);
    if pid > 0 {
        undaload_navega::motor::ceder(pid);
    }
    s.navegador.siguiente += 1;
    let numero = s.navegador.siguiente;
    let _ = s.navegador.pasan.0.insert(numero, Box::new(al_acabar));
    decir(
        s,
        Orden::QuePaseElla {
            numero,
            url: paso.url,
            para: paso.para,
        },
    );
}

/// Lo que ha dejado el navegador para leer, y lo borra. Solo de su carpeta de espera: la ruta la dice otro proceso.
///
/// Se borra se pueda leer o no: es una copia de algo de la persona, y nadie más la recogería. La web sigue teniendo el
/// suyo, y al volver a leer la página se trae otra. Sin nada, quien llama dice que no se ha podido.
pub(crate) fn recoger_para_leer(espera: &Path, ruta: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let suya = ruta
        .symlink_metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    let (real, espera) = (ruta.canonicalize().ok()?, espera.canonicalize().ok()?);
    let nombre = real.file_name()?.to_str()?;
    if !real.starts_with(&espera) || !nombre.starts_with("leer-") {
        return None;
    }
    let tope = undaload_navega::documento::MAX_DE_WEB as u64;
    let archivo = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&real)
        .ok();
    let _ = std::fs::remove_file(&real);
    let mut b = Vec::new();
    archivo?.take(tope + 1).read_to_end(&mut b).ok()?;
    (suya.len() <= tope && b.len() as u64 <= tope).then_some(b)
}

/// Un nombre que nadie puede adivinar.
pub(super) fn al_azar() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    let mitad = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("{:016x}{:016x}", mitad(), mitad())
}

pub(crate) fn acaba_de_entrar(s: &mut State, fuente: Fuente, galletas: Option<Vec<Galleta>>) {
    if let Some(al_acabar) = s.navegador.entrando.0.remove(&fuente) {
        al_acabar(s, galletas);
    }
}

/// Borra la sesión que haya quedado en el navegador de una fuente que ya no está.
pub(crate) fn olvidar_fuente(s: &mut State, fuente: Fuente) {
    if let Some(a) = &s.navegador.abierto {
        let _ = a.manda.send(Orden::OlvidarFuente(fuente));
    } else if !s.entorno.mudo {
        undaload_navega::motor::olvidar_fuente(fuente, || {});
    }
}

/// Dónde se conecta la cuenta de cada plataforma en la que se puede entrar.
const CUENTAS: [(PlataformaWeb, Sitio); 2] = [
    (PlataformaWeb::Civitai, Sitio::Civitai),
    (PlataformaWeb::HuggingFace, Sitio::HuggingFace),
];

/// La plataforma de esa página, si la persona tiene su cuenta puesta en Fuentes. Con ella recuerda la sesión que abra
/// la persona al entrar en su web; sin ella no se guarda nada.
fn con_su_cuenta(s: &State, url: &str) -> Option<PlataformaWeb> {
    let (suya, sitio) = CUENTAS.into_iter().find(|(p, _)| p.admite(url))?;
    crate::cuentas::nombre(s, sitio).map(|_| suya)
}

/// Las plataformas que recuerdan la sesión de su web.
pub(crate) fn con_sesion(s: &State) -> impl Iterator<Item = PlataformaWeb> + '_ {
    let puesta = |sitio| crate::cuentas::nombre(s, sitio).is_some();
    CUENTAS
        .into_iter()
        .filter(move |(_, sitio)| puesta(*sitio))
        .map(|(p, _)| p)
}

/// La abre en el navegador del Mac, que va por su cuenta: ni por la VPN o Tor de la app, ni con lo que sepa ella.
pub fn abrir_en_el_mac(s: &mut State, url: &str, tx: &mut Tx) {
    let _ = se_abre_en_el_mac(s, url, tx);
}

/// Lo mismo, y dice si se ha abierto.
fn se_abre_en_el_mac(s: &mut State, url: &str, tx: &mut Tx) -> bool {
    let se_abre = !tx.open_url(url).ha_fallado("macOS");
    if !se_abre {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se pudo abrir el navegador"),
        );
    } else {
        decir_que_va_por_fuera(s);
    }
    se_abre
}

/// Se ha abierto algo en el navegador del Mac, que no va por donde ha elegido la persona que salga la app.
pub(crate) fn decir_que_va_por_fuera(s: &mut State) {
    use crate::red::PorFuera;
    crate::red::mirar_el_mac(s);
    let dicho = if s.preferencias.privada {
        t!("Abierta en el navegador del Mac, que no va por Tor")
    } else {
        match crate::red::por_fuera(s) {
            Some(PorFuera::DeLaVpn) => t!("Abierta en el navegador del Mac, que no va por tu VPN"),
            Some(PorFuera::DelProxy) => {
                t!("Abierta en el navegador del Mac, que no va por tu proxy")
            }
            None => return,
        }
    };
    s.avisar(Tono::Bien, dicho);
}

/// Al quitar la cuenta de un sitio se va también la sesión de su web.
pub(crate) fn olvidar_la_de(s: &mut State, sitio: Sitio) {
    if let Some((suya, _)) = CUENTAS.into_iter().find(|(_, de)| *de == sitio) {
        olvidar_sesion(s, suya, false);
    }
}

/// Cierra la sesión de la web de una plataforma y borra lo que guardara en este Mac. La clave de su API no se toca.
pub fn olvidar_sesion(s: &mut State, suya: PlataformaWeb, decirlo: bool) {
    // Con el navegador abierto lo hace él, que antes tiene que cerrar sus páginas.
    if let Some(a) = &s.navegador.abierto {
        let _ = a.manda.send(Orden::OlvidarSesion(suya));
        return;
    }
    // Una app de prueba no guarda sesiones: no hay nada que borrar, y se dice igual.
    if s.entorno.mudo {
        if decirlo {
            s.avisar(Tono::Bien, sin_sesion(suya));
        }
        return;
    }
    let buzon = s.entorno.buzon();
    undaload_navega::motor::olvidar_sesion(suya, move || {
        if decirlo {
            buzon.enviar(Evento::AvisoDeVisor(Tono::Bien, sin_sesion(suya)));
        }
    });
}

fn sin_sesion(suya: PlataformaWeb) -> String {
    tf!("Se ha cerrado tu sesión en la web de {}", suya.nombre())
}

/// Uno abierto de mentira: lo que se le manda queda a la vista.
#[cfg(test)]
pub(crate) fn de_mentira(s: &mut State, por: Por) -> mpsc::UnboundedReceiver<Orden> {
    let (manda, ordenes) = mpsc::unbounded_channel();
    s.navegador.abierto = Some(Abierto {
        manda,
        _vive: oneshot::channel().0,
        por,
        aspecto: aspecto(s),
        tapado: false,
        tor: None,
        pid: Arc::default(),
        camino: Arc::default(),
    });
    ordenes
}

/// Los puertos sin abrir en un router que no deja que las apps los abran.
#[cfg(test)]
pub(crate) fn sin_abrir() -> crate::state::Puertos {
    let regla = |puerto, protocolo| crate::state::ReglaPuerto {
        puerto,
        protocolo,
        para: "eD2k",
    };
    crate::state::Puertos {
        bien: false,
        texto: "No llegan".to_owned(),
        guia: Some(crate::state::GuiaPuertos {
            router: Some("10.255.77.1".parse().expect("dirección")),
            mac: Some("10.255.77.50".parse().expect("dirección")),
            reglas: vec![
                regla(51413, Protocolo::Tcp),
                regla(51413, Protocolo::Udp),
                regla(4662, Protocolo::Tcp),
            ],
            reserva: None,
        }),
        falta_permiso: None,
        id_alta: None,
        mudanza: None,
        filtrada: false,
        cortafuegos: false,
        delante: None,
        partes: crate::state::Partes {
            torrents: crate::state::Llegan::No,
            ..Default::default()
        },
    }
}

/// Lo que dice el que entra en el router sin enseñarse.
#[cfg(test)]
pub(crate) fn dice_el_callado(s: &mut State, que: Aviso) {
    let numero = s.navegador.callado.as_ref().map_or(0, |(n, _)| *n);
    recibir(s, numero, Noticia::Dice(que));
}

/// Los motores han dejado un puerto que tenía otro aparato, y usan otro.
#[cfg(test)]
pub(crate) fn cambia_de_puerto(s: &mut State, viejo: u16, nuevo: u16) {
    let numero = s.navegador.callado.as_ref().map_or(0, |(n, _)| *n);
    recibir(s, numero, Noticia::OtrosPuertos(Ok(vec![(viejo, nuevo)])));
}

/// La red del router que se está configurando ya se sabe cuál es.
#[cfg(test)]
pub(crate) fn en_su_red(s: &mut State, huella: &str) {
    if let Some(d) = &mut s.navegador.router {
        d.red = Some(huella.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use undaload_navega::pagina::Mirada;

    use super::*;
    use crate::state::Dialogo;

    const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Una";

    #[test]
    fn lo_que_se_baja_sale_en_el_cuadro_y_lo_raro_se_dice() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        atender(&mut s, Aviso::BajarParaElAsistente(vec![IMAN.to_owned()]));
        assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == IMAN));
        assert!(matches!(ordenes.try_recv(), Ok(Orden::Bajado(Ok(_)))));
        s.dialogo = None;
        let raro = vec!["javascript:alert(1)".to_owned()];
        atender(&mut s, Aviso::BajarParaElAsistente(raro));
        assert!(s.dialogo.is_none());
        assert!(matches!(ordenes.try_recv(), Ok(Orden::Bajado(Err(_)))));
        // El enlace que ha llegado cuenta como pedido, y lo que no se sabe bajar no cuenta.
        let van = &s.navegador.bajadas;
        assert_eq!(van.pedidas.load(Ordering::Relaxed), 1);
        assert!(van.archivos().acabados.is_empty());
        // Lo que baja la persona por su cuenta sale igual, y no cuenta como de él.
        atender(&mut s, Aviso::Bajar(vec![IMAN.to_owned()]));
        assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { .. })));
        assert_eq!(s.navegador.bajadas.pedidas.load(Ordering::Relaxed), 1);
    }

    /// Bajó otra cosa en otra pestaña, con el mismo nombre y antes: no es la pedida, y la pedida sigue en marcha.
    #[test]
    fn lo_que_baja_ella_por_su_cuenta_no_es_lo_que_ha_pedido() {
        let mut s = State::default();
        let _ordenes = de_mentira(&mut s, Por::Normal);
        let (vez, al_empezar) = (s.navegador.vez, Instant::now());
        let acaba = |empezo| Noticia::Analizado {
            ruta: PathBuf::from("/no/existe/mapa.pdf"),
            nombre: "mapa.pdf".to_owned(),
            empezo,
            resumen: Ok(Box::default()),
        };
        atender(&mut s, Aviso::PideGuardar("mapa.pdf".to_owned()));
        atender(&mut s, Aviso::Baja("mapa.pdf".to_owned()));
        s.navegador.bajadas.avisar_de_las_de(al_empezar);
        recibir(&mut s, vez, acaba(None));
        let van = &s.navegador.bajadas;
        assert!(van.han_acabado_desde(al_empezar).is_empty());
        assert!(van.baja_una_desde(al_empezar), "la suya sigue");
        assert!(s.aviso.is_none(), "aún no hay de qué avisar");
        recibir(&mut s, vez, acaba(Some(Instant::now())));
        assert_eq!(
            s.navegador.bajadas.han_acabado_desde(al_empezar),
            ["mapa.pdf"]
        );
        assert!(s.aviso.is_some());
    }

    #[test]
    fn con_la_privada_puesta_o_quitada_se_cierra_y_con_otra_vpn_sigue() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        s.preferencias.interfaz = "utun4".to_owned();
        al_cambiar_de_red(&mut s);
        assert_eq!(
            ordenes.try_recv(),
            Ok(Orden::Por(Por::Vpn("utun4".to_owned())))
        );
        s.preferencias.privada = true;
        al_cambiar_la_privada(&mut s);
        assert!(s.navegador.abierto.is_none());
        assert!(s.aviso.is_some());
    }

    /// El router se abre aquí, a solas, también el que hay por el camino. Por Tor y a lo que no es de casa, no.
    #[test]
    fn el_router_se_abre_a_solas_en_su_ventana() {
        let suyo: IpAddr = "10.255.77.1".parse().expect("dirección");
        let otro: IpAddr = "10.255.78.1".parse().expect("dirección");
        for ip in [suyo, otro] {
            let mut s = State {
                puertos: Some(sin_abrir()),
                ..State::default()
            };
            let mut ordenes = de_mentira(&mut s, Por::Normal);
            assert!(abrir_router_a_solas(&mut s, ip));
            assert_eq!(ordenes.try_recv(), Ok(Orden::Delante));
            let Ok(Orden::Router(encargo, como)) = ordenes.try_recv() else {
                panic!("no se abre")
            };
            assert!(como.a_solas && !como.encargado && encargo.puertos.is_empty());
            assert_eq!(IpAddr::V4(encargo.ip), ip);
            let d = s.navegador.router.as_ref().expect("a cuál");
            // Lo que se comprueba es la salida de la red, aunque se vaya a otro.
            assert_eq!((IpAddr::V4(d.ip), IpAddr::V4(d.puerta)), (ip, suyo));
            // Sin saber en qué red se está, o por Tor, no.
            s.preferencias.privada = true;
            assert!(!abrir_router_a_solas(&mut s, ip));
            s.preferencias.privada = false;
            assert!(!abrir_router_a_solas(
                &mut s,
                "1.1.1.1".parse().expect("dirección")
            ));
            s.puertos = None;
            assert!(!abrir_router_a_solas(&mut s, ip));
        }
    }

    /// Si el navegador no llega a abrirse, o se cae, no se da por hecho: se dice, y desde el aviso se vuelve a intentar.
    #[test]
    fn si_el_router_no_se_abre_se_dice_y_se_puede_volver_a_intentar() {
        use crate::errores::Lleva;
        let ip: IpAddr = "10.255.77.1".parse().expect("dirección");
        // La de prueba no tiene dónde guardar lo del navegador: no puede abrirlo.
        let mut s = State {
            puertos: Some(sin_abrir()),
            ..State::default()
        };
        assert!(abrir_router_a_solas(&mut s, ip));
        let aviso = s.aviso.take().expect("lo dice");
        assert_eq!(
            (aviso.tono.malo(), aviso.lleva),
            (true, Some(Lleva::Router(ip)))
        );

        let mut ordenes = de_mentira(&mut s, Por::Normal);
        assert!(abrir_router_a_solas(&mut s, ip) && s.aviso.is_none());
        while ordenes.try_recv().is_ok() {}
        recibir(
            &mut s,
            0,
            Noticia::Cerrado(Some("Se ha cerrado de golpe".to_owned())),
        );
        let aviso = s.aviso.take().expect("lo dice");
        assert_eq!(
            (aviso.tono.malo(), aviso.lleva),
            (true, Some(Lleva::Router(ip)))
        );
    }

    /// Entrar en una web que contesta a este Mac: el navegador sabe a qué esperar antes de abrir la página.
    #[test]
    fn para_entrar_primero_se_dice_adonde_vuelve() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        assert!(abrir_para_entrar(
            &mut s,
            "https://itch.io/user/oauth",
            "http://127.0.0.1:9/v"
        ));
        // Van juntas: con dos entradas a la vez, cada página espera la suya.
        let orden = Orden::AbrirParaEntrar {
            url: "https://itch.io/user/oauth".to_owned(),
            vuelta: "http://127.0.0.1:9/v".to_owned(),
        };
        assert_eq!(ordenes.try_recv(), Ok(orden));
    }

    /// Todo queda dentro de Undaload: una web se abre en el navegador de la app, o donde la persona haya elegido, y quien
    /// lo decide es [`abrir_web`]. Aquí está cada sitio que va por su cuenta, con su porqué.
    #[test]
    fn nada_manda_a_otro_navegador_por_su_cuenta() {
        const PUEDEN: [(&str, &str); 4] = [
            ("navegador/puente.rs", "es quien lo decide"),
            (
                "compras/entrar.rs",
                "en el navegador del Mac, si la persona ha elegido ese",
            ),
            (
                "vista/dialogos.rs",
                "la página del router, si la persona ha elegido el navegador del Mac",
            ),
            ("visor/documento.rs", "un correo, en la app de correo"),
        ];
        fn mirar(en: &Path, raiz: &Path, hallados: &mut Vec<String>) {
            for e in std::fs::read_dir(en).expect("carpeta").flatten() {
                let ruta = e.path();
                if ruta.is_dir() {
                    mirar(&ruta, raiz, hallados);
                } else if ruta.extension().is_some_and(|e| e == "rs")
                    && std::fs::read_to_string(&ruta)
                        .expect("leer")
                        .contains(concat!(".open_", "url("))
                {
                    let suya = ruta.strip_prefix(raiz).expect("de aquí");
                    hallados.push(suya.to_string_lossy().into_owned());
                }
            }
        }
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut hallados = Vec::new();
        mirar(&raiz, &raiz, &mut hallados);
        hallados.retain(|h| !PUEDEN.iter().any(|(p, _)| p == h));
        assert!(hallados.is_empty(), "que vayan por abrir_web: {hallados:?}");

        // Y se abren de verdad.
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        let mut tx = Tx::default();
        crate::cuentas::abrir_pagina(&mut s, Sitio::HuggingFace, &mut tx);
        let va = ordenes.try_recv();
        assert!(
            matches!(&va, Ok(Orden::AbrirCon(url, _)) if url.starts_with("https://huggingface.co")),
            "{va:?}"
        );
    }

    #[test]
    fn el_candado_se_le_cuenta_una_vez() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        al_dia(&mut s);
        assert!(ordenes.try_recv().is_err());
        s.preferencias.con_candado = true;
        al_dia(&mut s);
        al_dia(&mut s);
        assert_eq!(ordenes.try_recv(), Ok(Orden::Candado(true)));
        assert!(ordenes.try_recv().is_err());
        s.preferencias.con_candado = false;
        al_dia(&mut s);
        assert_eq!(ordenes.try_recv(), Ok(Orden::Candado(false)));
    }

    /// El navegador va en otro proceso: si no se le cuenta cómo va Tor, la persona ve una página que no llega y nada más.
    #[test]
    fn como_va_tor_se_le_cuenta_cada_vez_que_cambia() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Tor);
        s.preferencias.privada = true;
        for (como, dicho) in [
            (EstadoTor::Conectando(45), dicho::Tor::Conectando(45)),
            (EstadoTor::Lista, dicho::Tor::Listo),
            (EstadoTor::Volviendo, dicho::Tor::Volviendo),
            (
                EstadoTor::Fallo("no hay conexión".to_owned()),
                dicho::Tor::No("no hay conexión".to_owned()),
            ),
        ] {
            s.tor = como;
            al_dia(&mut s);
            al_dia(&mut s);
            assert_eq!(ordenes.try_recv(), Ok(Orden::Tor(dicho)));
            assert!(ordenes.try_recv().is_err(), "una vez");
        }
        // Al que no va por él, no.
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        al_dia(&mut s);
        assert!(ordenes.try_recv().is_err());
    }

    /// Aunque Tor no esté, se abre: la página espera dentro, y ahí se dice qué pasa y se puede esperar.
    #[test]
    fn sin_tor_se_abre_por_tor_y_se_le_cuenta_que_pasa() {
        let mut s = State::default();
        s.preferencias.privada = true;
        s.tor = EstadoTor::Fallo("no contesta".to_owned());
        assert_eq!(por_donde(&s), Ok(Por::Tor));
        let mut ordenes = de_mentira(&mut s, Por::Tor);
        for (via, dice) in [
            (Via::Tor, dicho::Tor::No("no contesta".to_owned())),
            (Via::Avisando, dicho::Tor::Avisando),
            (Via::Normal, dicho::Tor::Normal),
            (Via::Esperando, dicho::Tor::Esperando),
        ] {
            s.via = via;
            al_dia(&mut s);
            assert_eq!(ordenes.try_recv(), Ok(Orden::Tor(dice)));
        }
    }

    #[test]
    fn quien_espera_para_el_asistente_se_entera_si_sigue_la_persona() {
        let mut s = State::default();
        assert_eq!(pedir(&mut s, Pedido::Leer).err(), Some(SinPagina::Cerrado));
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        let mut espera = pedir(&mut s, Pedido::Leer).expect("está abierto");
        let Ok(Orden::Asistente(numero, Pedido::Leer)) = ordenes.try_recv() else {
            panic!("no ha llegado");
        };
        atender(&mut s, Aviso::LoLlevaLaPersona);
        assert!(espera.try_recv().is_err());
        // Aunque estuviera pensando, no vuelve a la página hasta que se le pida otra cosa.
        assert_eq!(pedir(&mut s, Pedido::Leer).err(), Some(SinPagina::Parado));
        assert!(ordenes.try_recv().is_err());
        s.navegador.parado = false;
        // Lo que conteste tarde no es de nadie.
        atender(
            &mut s,
            Aviso::Contesta(numero, Contestado::No(String::new())),
        );
        let mut espera = pedir(&mut s, Pedido::Elementos).expect("está abierto");
        atender(
            &mut s,
            Aviso::Contesta(numero + 1, Contestado::Elementos(Mirada::default())),
        );
        assert_eq!(
            espera.try_recv(),
            Ok(Contestado::Elementos(Mirada::default()))
        );
    }

    /// El asistente dijo «te aviso cuando acabe»: se avisa siempre, haya ido como haya ido, y solo si lo dijo.
    #[test]
    fn se_avisa_de_lo_que_se_dijo_que_se_avisaria() {
        let analizado = |resumen| Noticia::Analizado {
            ruta: PathBuf::from("/no/existe/mapa.pdf"),
            nombre: "mapa.pdf".to_owned(),
            empezo: Some(Instant::now()),
            resumen,
        };
        let dudoso = Resumen {
            dudosos: vec!["mapa.pdf".to_owned()],
            ..Resumen::default()
        };
        let malo = Resumen {
            aislados: vec!["mapa.pdf".to_owned()],
            ..Resumen::default()
        };
        let casos = [
            (
                Some(analizado(Ok(Box::default()))),
                "Sin malware conocido",
                "no ha encontrado malware",
            ),
            (
                Some(analizado(Ok(Box::new(dudoso)))),
                "Sin garantías",
                "qué dice el análisis",
            ),
            (
                Some(analizado(Ok(Box::new(malo)))),
                "malware",
                "se ha apartado",
            ),
            (
                Some(analizado(Err("no se deja leer".to_owned()))),
                "no se deja leer",
                "Mira por qué",
            ),
            (
                Some(Noticia::Dice(Aviso::NoBaja("mapa.pdf".to_owned()))),
                "No ha llegado entero",
                "Mira por qué",
            ),
            // Se cierra el navegador.
            (None, "se ha cerrado el navegador", "Mira por qué"),
        ];
        let fuera = || -> Vec<String> {
            let suyos = crate::recorridos::mac::avisos().into_iter();
            suyos
                .filter(|a| a.id == "navegador")
                .map(|a| a.cuerpo)
                .collect()
        };
        for (que, dentro, cuerpo) in casos {
            let mut s = State::default();
            let _ordenes = de_mentira(&mut s, Por::Normal);
            let (vez, al_empezar, antes) = (s.navegador.vez, Instant::now(), fuera().len());
            // Se le dice que falta su sí, y al darlo sigue como las demás.
            atender(&mut s, Aviso::PideGuardar("mapa.pdf".to_owned()));
            assert!(s.navegador.bajadas.falta_su_si_desde(al_empezar));
            assert!(!s.navegador.bajadas.baja_una_desde(al_empezar));
            s.navegador.bajadas.avisar_de_las_de(al_empezar);
            atender(&mut s, Aviso::Baja("mapa.pdf".to_owned()));
            assert!(!s.navegador.bajadas.falta_su_si_desde(al_empezar));
            assert!(s.navegador.bajadas.baja_una_desde(al_empezar));
            match que {
                Some(que) => recibir(&mut s, vez, que),
                None => assert!(cerrar(&mut s)),
            }
            let aviso = s.aviso.as_ref().expect("se avisa");
            let dicho = format!("{} {}", aviso.texto, aviso.detalle);
            assert!(
                dicho.contains(dentro) && dicho.contains("mapa.pdf"),
                "{dicho}"
            );
            let suyos = fuera();
            assert_eq!(suyos.len(), antes + 1, "{dentro}");
            let suyo = suyos.last().expect("uno más");
            assert!(suyo.contains(cuerpo) && !suyo.contains("mapa"), "{suyo}");
            assert!(s.navegador.bajadas.archivos().en_marcha.is_empty());
        }
        // Si no quiere guardarlo, o cierra sin contestar, no hay nada de lo que avisar.
        for (que, negado) in [
            (Some(Aviso::NoGuarda("mapa.pdf".to_owned())), true),
            (Some(Aviso::NoBaja("mapa.pdf".to_owned())), false),
            (None, false),
        ] {
            let mut s = State::default();
            let _ordenes = de_mentira(&mut s, Por::Normal);
            let (al_empezar, antes) = (Instant::now(), fuera().len());
            atender(&mut s, Aviso::PideGuardar("mapa.pdf".to_owned()));
            s.navegador.bajadas.avisar_de_las_de(al_empezar);
            match que {
                Some(que) => atender(&mut s, que),
                None => assert!(cerrar(&mut s)),
            }
            assert!(s.aviso.is_none() && fuera().len() == antes);
            assert!(!s.navegador.bajadas.falta_su_si_desde(al_empezar));
            assert_eq!(s.navegador.bajadas.dijo_que_no_desde(al_empezar), negado);
        }
        // Si nadie dijo que se avisaría, como siempre.
        let mut s = State::default();
        let _ordenes = de_mentira(&mut s, Por::Normal);
        let (vez, antes) = (s.navegador.vez, fuera().len());
        atender(&mut s, Aviso::PideGuardar("mapa.pdf".to_owned()));
        atender(&mut s, Aviso::Baja("mapa.pdf".to_owned()));
        recibir(&mut s, vez, analizado(Ok(Box::default())));
        assert!(s.aviso.is_none() && fuera().len() == antes);
    }

    /// Lo que ya se está analizando no depende del navegador: aunque se cierre, se acaba y se avisa entonces.
    #[test]
    fn cerrar_el_navegador_no_corta_lo_que_se_analiza() {
        let van = Bajadas::default();
        let al_empezar = Instant::now();
        for nombre in ["uno", "otro"] {
            van.pregunta(nombre.to_owned());
            van.empieza(nombre);
        }
        van.pregunta("sin contestar".to_owned());
        van.ha_llegado("uno");
        van.avisar_de_las_de(al_empezar);
        assert_eq!(van.corta(), ["otro"]);
        assert!(van.baja_una_desde(al_empezar));
        assert!(van.deja("uno") && !van.deja("uno"));
    }

    /// Un archivo que no está donde los deja el navegador no se toca, lo diga quien lo diga.
    #[test]
    fn solo_se_recoge_lo_de_la_carpeta_de_espera() {
        let mut s = State::default();
        let ajeno = std::env::temp_dir().join(format!("undaload-ajeno-{}", std::process::id()));
        std::fs::write(&ajeno, "mío").expect("escribe");
        recoger(&mut s, ajeno.clone(), "ajeno".to_owned(), None);
        assert!(ajeno.exists());
        std::fs::remove_file(ajeno).expect("limpia");
    }

    #[test]
    fn al_router_se_va_con_lo_justo_y_solo_si_sirve() {
        let mut s = State::default();
        assert!(encargo_del_router(&s).is_none());
        s.puertos = Some(sin_abrir());
        let e = encargo_del_router(&s).expect("se puede");
        let dichos: Vec<String> = e.puertos.iter().map(Puerto::dicho).collect();
        assert_eq!(dichos, ["51413 TCP y UDP", "4662 TCP"]);
        // Por Tor no se llega; con los puertos bien no hace falta; y uno de fuera no es el de casa.
        s.preferencias.privada = true;
        assert!(encargo_del_router(&s).is_none());
        s.preferencias.privada = false;
        let con = |router: &str| {
            let mut p = sin_abrir();
            if let Some(g) = &mut p.guia {
                g.router = router.parse().ok();
            }
            p
        };
        for ajeno in ["203.0.113.1", "fe80::1"] {
            s.puertos = Some(con(ajeno));
            assert!(encargo_del_router(&s).is_none(), "{ajeno}");
        }
        s.puertos = Some(crate::state::Puertos {
            bien: true,
            ..sin_abrir()
        });
        assert!(encargo_del_router(&s).is_none());
    }

    /// Cerrar a medias, que se caiga el navegador o la app: se dice qué puede haber quedado abierto, una vez.
    #[test]
    fn a_medias_no_se_calla_lo_que_puede_haber_quedado_abierto() {
        let puerto = Puerto {
            puerto: 4662,
            tcp: true,
            udp: false,
        };
        let dice = |s: &mut State| s.aviso.take().is_some_and(|a| a.texto.contains("4662 TCP"));
        let cierra: [fn(&mut State); 4] = [
            al_cambiar_la_privada,
            |s| atender(s, Aviso::RouterFuera),
            |s| recibir(s, 0, Noticia::Cerrado(None)),
            contar_lo_del_router,
        ];
        for cerrar in cierra {
            let mut s = State::default();
            let _ordenes = de_mentira(&mut s, Por::Normal);
            atender(&mut s, Aviso::RouterGuarda(puerto));
            atender(&mut s, Aviso::RouterGuarda(puerto));
            assert_eq!(s.preferencias.en_el_router, ["4662 TCP"]);
            cerrar(&mut s);
            assert!(dice(&mut s));
            contar_lo_del_router(&mut s);
            assert!(!dice(&mut s), "una vez basta");
        }
        // Comprobado desde fuera, ya se ha dicho que está abierto.
        let mut s = State::default();
        let _ordenes = de_mentira(&mut s, Por::Normal);
        atender(&mut s, Aviso::RouterGuarda(puerto));
        s.puertos = Some(crate::state::Puertos {
            bien: true,
            ..sin_abrir()
        });
        s.navegador.comprueba = Comprueba::Esta;
        al_saber_los_puertos(&mut s);
        atender(&mut s, Aviso::RouterFuera);
        assert!(!dice(&mut s));
    }

    /// Lo que se pone en la página del router se recuerda aunque haya salido bien: si no, nadie podría quitarlo.
    #[test]
    fn las_reglas_puestas_en_la_pagina_quedan_apuntadas() {
        let puerto = Puerto {
            puerto: 51413,
            tcp: true,
            udp: true,
        };
        let mut s = State::default();
        let _ordenes = de_mentira(&mut s, Por::Normal);
        // Sin saber en qué router, no.
        atender(&mut s, Aviso::RouterGuarda(puerto));
        assert!(s.preferencias.reglas_del_router.is_empty());
        let (ip, mac) = (
            Ipv4Addr::new(10, 255, 77, 1),
            Ipv4Addr::new(10, 255, 77, 50),
        );
        s.navegador.router = Some(Destino {
            ip,
            puerta: ip,
            mac,
            red: Some("la de casa".to_owned()),
            a_solas: false,
            callado: false,
        });
        for _ in 0..2 {
            atender(&mut s, Aviso::RouterGuarda(puerto));
        }
        s.puertos = Some(crate::state::Puertos {
            bien: true,
            ..sin_abrir()
        });
        s.navegador.comprueba = Comprueba::Esta;
        al_saber_los_puertos(&mut s);
        assert!(
            s.preferencias.en_el_router.is_empty(),
            "ya consta que llegan"
        );
        let suya = crate::router::ReglaPuesta {
            router: ip,
            huella: "la de casa".to_owned(),
            mac,
            puerto: 51413,
            tcp: true,
            udp: true,
        };
        assert_eq!(
            s.preferencias.reglas_del_router,
            std::slice::from_ref(&suya)
        );
        let escrito = serde_json::to_string(&s.preferencias).expect("se guarda");
        let leido: crate::preferencias::Preferencias =
            serde_json::from_str(&escrito).expect("se lee");
        assert_eq!(leido.reglas_del_router, std::slice::from_ref(&suya));
        // No crecen sin fin, y se quedan las últimas.
        for n in 0..200 {
            let otra = crate::router::ReglaPuesta {
                puerto: n,
                ..suya.clone()
            };
            crate::router::apuntar(&mut s, otra);
        }
        let quedan = &s.preferencias.reglas_del_router;
        assert_eq!((quedan.len(), quedan[63].puerto), (64, 199));
    }

    /// Se le pide a macOS si sigue siendo el de esta red, y el resultado de fuera vuelve a su ventana una vez.
    #[test]
    fn en_otra_red_no_se_abre_y_lo_de_fuera_se_cuenta_una_vez() {
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        let ip = Ipv4Addr::new(10, 255, 77, 1);
        // Con un intermediario de verdad: que se niegue es por la red, y no porque falte.
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let suyo = rt.block_on(Camino::abrir(s.entorno.salida.clone(), None));
        if let Some(a) = &s.navegador.abierto {
            *a.camino.lock().expect("candado") = suyo.ok();
        }
        let destino = Destino {
            ip,
            puerta: ip,
            mac: Ipv4Addr::new(10, 255, 77, 50),
            red: None,
            a_solas: false,
            callado: false,
        };
        let aqui = Aqui {
            router: Some(ip.into()),
            mac: destino.mac.into(),
            red: Some("casa".to_owned()),
        };
        let mirado = |s: &mut State, aqui: Option<&Aqui>| {
            let mirada = s.navegador.mirada;
            recibir(s, 0, Noticia::Router(mirada, aqui.cloned()));
        };
        let otro = |cambia: fn(&mut Aqui)| {
            let mut a = aqui.clone();
            cambia(&mut a);
            a
        };
        // Los puertos irían a quien tenga ahora la dirección que tenía este Mac.
        let otro_mac = otro(|a| a.mac = Ipv4Addr::new(10, 255, 77, 51).into());
        let otro_router = otro(|a| a.router = None);
        for no in [None, Some(&otro_mac), Some(&otro_router)] {
            s.navegador.router = Some(destino.clone());
            mirado(&mut s, no);
            assert!(matches!(ordenes.try_recv(), Ok(Orden::RouterListo(Err(_)))));
            assert!(s.navegador.router.is_none());
        }
        let deja = |s: &State| {
            let a = s.navegador.abierto.as_ref().expect("abierto");
            let c = a.camino.lock().expect("candado");
            c.as_ref().expect("suyo").router()
        };
        s.navegador.router = Some(destino.clone());
        mirado(&mut s, Some(&aqui));
        assert_eq!(ordenes.try_recv(), Ok(Orden::RouterListo(Ok(()))));
        assert_eq!(deja(&s), Some(ip));
        // Un aviso de la red: se corta hasta saberlo, y en la misma sigue sin volver a empezar.
        let vieja = s.navegador.mirada;
        cortar_router(&mut s);
        assert_eq!(deja(&s), None);
        recibir(&mut s, 0, Noticia::Router(vieja, Some(aqui.clone())));
        assert_eq!(deja(&s), None, "lo mirado antes de moverse no vale");
        mirado(&mut s, Some(&aqui));
        assert_eq!(deja(&s), Some(ip));
        assert!(ordenes.try_recv().is_err());
        // Otro wifi con las mismas direcciones: ese router es de otro.
        cortar_router(&mut s);
        mirado(&mut s, Some(&otro(|a| a.red = Some("bar".to_owned()))));
        assert!(matches!(ordenes.try_recv(), Ok(Orden::RouterListo(Err(_)))));
        assert_eq!((deja(&s), s.navegador.router.is_none()), (None, true));

        s.navegador.router = Some(destino);
        mirado(&mut s, Some(&aqui));
        assert_eq!(ordenes.try_recv(), Ok(Orden::RouterListo(Ok(()))));
        s.puertos = Some(crate::state::Puertos {
            bien: true,
            ..sin_abrir()
        });
        s.navegador.comprueba = Comprueba::Esta;
        al_saber_los_puertos(&mut s);
        al_saber_los_puertos(&mut s);
        assert!(matches!(
            ordenes.try_recv(),
            Ok(Orden::RouterFin { bien: true, .. })
        ));
        assert!(ordenes.try_recv().is_err());
        // Una que ya estaba en marcha no cuenta: empezó antes de poner las reglas.
        s.comprobando_puertos = true;
        atender(&mut s, Aviso::RouterPuesto);
        assert_eq!(s.navegador.comprueba, Comprueba::LaSiguiente);
        assert!(ordenes.try_recv().is_err());
        s.comprobando_puertos = false;
        // Cerrada la ventana, no se comprueba nada aunque lo pida.
        atender(&mut s, Aviso::RouterFuera);
        atender(&mut s, Aviso::RouterPuesto);
        assert!(!s.comprobando_puertos && ordenes.try_recv().is_err());
    }

    /// El intermediario y el navegador hablan del mismo.
    #[test]
    fn la_sesion_del_router_se_llama_igual_en_los_dos_lados() {
        assert_eq!(
            undaload_engines::camino::ROUTER,
            undaload_navega::router::QUIEN
        );
        assert_eq!(
            undaload_engines::camino::CORTADA,
            undaload_navega::motor::CORTADA
        );
    }

    #[test]
    fn el_filtro_se_cambia_de_una_vez() {
        use std::os::unix::fs::PermissionsExt;
        let carpeta = std::env::temp_dir().join(format!("undaload-filtro-{}", std::process::id()));
        let lista = "[Adblock Plus 2.0]\n||anuncios.example^\n".to_owned();
        poner_filtro(std::slice::from_ref(&lista), &carpeta).expect("pone");
        std::fs::write(carpeta.join("99.json"), "vieja").expect("escribe");
        poner_filtro(std::slice::from_ref(&lista), &carpeta).expect("pone");
        let quedan = std::fs::read_dir(&carpeta).expect("carpeta").count();
        assert_eq!(quedan, 1);

        // Con algo dentro que no se deja borrar, antes quedaba medio de cada uno.
        let cerrada = carpeta.join("cerrada");
        std::fs::create_dir(&cerrada).expect("crea");
        std::fs::write(cerrada.join("a"), "a").expect("escribe");
        let permisos = |de: &Path, modo| {
            let modo = <std::fs::Permissions as PermissionsExt>::from_mode(modo);
            std::fs::set_permissions(de, modo).expect("permisos");
        };
        permisos(&cerrada, 0o500);
        poner_filtro(&[lista], &carpeta).expect("pone");
        let quedan = std::fs::read_dir(&carpeta).expect("carpeta").count();
        assert_eq!(quedan, 1, "solo el nuevo");
        let viejo = carpeta.with_extension("viejo");
        permisos(&viejo.join("cerrada"), 0o700);
        std::fs::remove_dir_all(viejo).expect("limpia");
        std::fs::remove_dir_all(carpeta).expect("limpia");
    }

    /// A quien pidió entrar en una fuente se le contesta una vez: con lo que haya, o con que se ha dejado.
    #[test]
    fn quien_pide_entrar_en_una_fuente_se_entera_de_como_acaba() {
        let galleta = |nombre: &str| Galleta {
            dominio: ".foro.example".to_owned(),
            ruta: "/".to_owned(),
            nombre: nombre.to_owned(),
            valor: "secreto".to_owned(),
            caduca: None,
            segura: true,
            solo_http: true,
        };
        let que = |n: u8| EnFuente {
            fuente: Fuente([n; 16]),
            url: "https://foro.example/entrar".to_owned(),
            origen: "https://foro.example".to_owned(),
            nombre: "Foro".to_owned(),
            para: undaload_navega::dicho::Para::Entrar,
        };
        let mut s = State::default();
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        type Dicho = Vec<(u8, Option<usize>)>;
        let dicho: Arc<Mutex<Dicho>> = Arc::default();
        let pedir = |s: &mut State, n: u8| {
            let dicho = dicho.clone();
            entrar_en_fuente(s, que(n), move |_, g| {
                dicho.lock().expect("candado").push((n, g.map(|g| g.len())));
            });
        };
        let van = || std::mem::take(&mut *dicho.lock().expect("candado"));
        pedir(&mut s, 1);
        assert_eq!(ordenes.try_recv(), Ok(Orden::EntrarEnFuente(que(1))));
        // Pedirla otra vez deja la de antes.
        pedir(&mut s, 1);
        assert_eq!(van(), [(1, None)]);
        for (n, trae) in [
            (1, Some(vec![galleta("a")])),
            (2, Some(Vec::new())),
            (3, None),
        ] {
            if n > 1 {
                pedir(&mut s, n);
            }
            let cuantas = trae.as_ref().map(Vec::len);
            acaba_de_entrar(&mut s, Fuente([n; 16]), trae.clone());
            acaba_de_entrar(&mut s, Fuente([n; 16]), trae);
            assert_eq!(van(), [(n, cuantas)], "una sola vez");
        }
        // El navegador se cierra de golpe.
        pedir(&mut s, 4);
        recibir(&mut s, 0, Noticia::Cerrado(None));
        assert_eq!(van(), [(4, None)]);
        assert!(
            !format!(
                "{:?}",
                Aviso::SesionDeFuente(Fuente([1; 16]), Some(vec![galleta("a")]))
            )
            .contains("secreto")
        );
    }

    /// Dos que las traen a la vez, y otro que lee: siempre están enteras.
    #[test]
    fn dos_que_ponen_el_filtro_a_la_vez_no_lo_mezclan() {
        let base = std::env::temp_dir().join(format!("undaload-a-la-vez-{}", std::process::id()));
        let carpeta = base.join("filtro");
        let lista = |n: usize| {
            let reglas: String = (0..4000)
                .map(|i| format!("||anuncios{i}-{n}.example^\n"))
                .collect();
            format!("[Adblock Plus 2.0]\n{reglas}")
        };
        std::thread::scope(|hilos| {
            for n in 0..2 {
                let (carpeta, lista) = (&carpeta, lista(n));
                hilos.spawn(move || {
                    for _ in 0..8 {
                        poner_filtro(std::slice::from_ref(&lista), carpeta).expect("pone");
                    }
                });
            }
        });
        let suyos = |n: usize| {
            let sale = filtro::pasar(&[&lista(n)]).expect("caben");
            sale.iter().map(|t| t.to_string()).collect::<Vec<String>>()
        };
        let mut hay: Vec<PathBuf> = std::fs::read_dir(&carpeta)
            .expect("está")
            .flatten()
            .map(|e| e.path())
            .collect();
        hay.sort();
        let hay: Vec<String> = hay
            .iter()
            .map(|r| std::fs::read_to_string(r).expect("se lee"))
            .collect();
        assert!(
            hay == suyos(0) || hay == suyos(1),
            "de uno o del otro, entero"
        );
        std::fs::remove_dir_all(base).expect("limpia");
    }

    /// Quien espera a que la persona pase algo se entera una vez, y desde ahí puede seguir.
    #[test]
    fn quien_espera_a_que_pase_ella_se_entera_una_vez() {
        let mut s = State::default();
        let dicho: Arc<Mutex<Vec<bool>>> = Arc::default();
        let paso = Paso {
            url: None,
            para: Puerta::Comprobar,
        };
        let pedir = |s: &mut State| {
            let dicho = dicho.clone();
            que_pase_ella(s, paso.clone(), move |s, si| {
                assert!(!s.navegador.parado);
                dicho.lock().expect("candado").push(si);
            });
        };
        let van = || std::mem::take(&mut *dicho.lock().expect("candado"));
        // Sin navegador no hay nada delante.
        pedir(&mut s);
        assert_eq!(van(), [false]);
        let mut ordenes = de_mentira(&mut s, Por::Normal);
        for si in [true, false] {
            pedir(&mut s);
            let Ok(Orden::QuePaseElla {
                numero,
                url: None,
                para,
            }) = ordenes.try_recv()
            else {
                panic!("no lo pide")
            };
            assert_eq!(para, Puerta::Comprobar);
            // Al escribir su clave ha tocado la página, y eso para al asistente.
            s.navegador.parado = true;
            atender(&mut s, Aviso::HaPasado(numero, si));
            atender(&mut s, Aviso::HaPasado(numero, si));
            assert_eq!(van(), [si]);
        }
        pedir(&mut s);
        recibir(&mut s, 0, Noticia::Cerrado(None));
        assert_eq!(van(), [false]);
    }

    #[test]
    fn lo_que_deja_para_leer_se_lee_una_vez_y_solo_de_su_carpeta() {
        use std::os::unix::fs::PermissionsExt as _;
        let base = std::env::temp_dir().join(format!("undaload-leer-{}", std::process::id()));
        let espera = base.join("espera");
        std::fs::create_dir_all(&espera).expect("carpeta");
        let poner = |r: &Path| std::fs::write(r, "acta").expect("escribe");
        let bien = espera.join("leer-1");
        poner(&bien);
        assert_eq!(
            recoger_para_leer(&espera, &bien).as_deref(),
            Some(&b"acta"[..])
        );
        assert!(!bien.exists());
        assert_eq!(recoger_para_leer(&espera, &bien), None);
        let (fuera, otro, enlace) = (
            base.join("leer-2"),
            espera.join("otro"),
            espera.join("leer-3"),
        );
        poner(&fuera);
        poner(&otro);
        std::os::unix::fs::symlink(&fuera, &enlace).expect("enlaza");
        for r in [&fuera, &otro, &enlace, &espera.join("../leer-2")] {
            assert_eq!(recoger_para_leer(&espera, r), None, "{r:?}");
        }
        assert!(
            fuera.exists() && otro.exists(),
            "lo que no es suyo no se borra"
        );
        // Lo que no cabe, o no se puede abrir, tampoco se queda ahí.
        let (grande, cerrado) = (espera.join("leer-4"), espera.join("leer-5"));
        let tope = undaload_navega::documento::MAX_DE_WEB as u64;
        let f = std::fs::File::create(&grande).expect("crea");
        f.set_len(tope + 1).expect("con hueco, sin ocupar");
        poner(&cerrado);
        std::fs::set_permissions(&cerrado, std::fs::Permissions::from_mode(0o000)).expect("cierra");
        for r in [&grande, &cerrado] {
            assert_eq!(recoger_para_leer(&espera, r), None, "{r:?}");
            assert!(!r.exists(), "{r:?}");
        }
        assert_ne!(al_azar(), al_azar());
        std::fs::remove_dir_all(base).expect("limpia");
    }

    /// Los dos cortes que se llevaban las listas: otro programa ocupa el sitio, o la app se cierra a medias.
    #[test]
    fn un_corte_no_se_lleva_las_listas_que_habia() {
        let base = std::env::temp_dir().join(format!("undaload-corte-{}", std::process::id()));
        let carpeta = base.join("filtro");
        let (nueva, viejo) = (
            carpeta.with_extension("nuevo"),
            carpeta.with_extension("viejo"),
        );
        let hay = |en: &Path| std::fs::read_to_string(en.join("00.json")).ok();
        let poner = |en: &Path, que: &str| {
            std::fs::create_dir_all(en).expect("crea");
            std::fs::write(en.join("00.json"), que).expect("escribe");
        };

        // Con las de antes apartadas, alguien crea la carpeta: ni entran las nuevas ni pueden volver.
        poner(&viejo, "antes");
        poner(&nueva, "nuevas");
        std::fs::create_dir(&carpeta).expect("crea");
        std::fs::write(carpeta.join("ajeno"), "").expect("escribe");
        assert!(poner_el_nuevo(&nueva, &carpeta, Some(&viejo)).is_err());
        assert_eq!(hay(&viejo).as_deref(), Some("antes"));

        // La app se cierra ahí. Al abrir, sin nadie en su sitio, vuelven; también si la carpeta está vacía.
        std::fs::remove_file(carpeta.join("ajeno")).expect("borra");
        recuperar_filtro(&carpeta);
        assert_eq!(hay(&carpeta).as_deref(), Some("antes"));
        assert!(!viejo.exists());
        std::fs::rename(&carpeta, &viejo).expect("aparta");
        recuperar_filtro(&carpeta);
        assert_eq!(hay(&carpeta).as_deref(), Some("antes"));

        // Con unas puestas, las apartadas no las pisan.
        poner(&viejo, "más viejas");
        recuperar_filtro(&carpeta);
        assert_eq!(hay(&carpeta).as_deref(), Some("antes"));

        // Y si solo quedaban las apartadas, traer otras tampoco las pierde por el camino.
        std::fs::remove_dir_all(&viejo).expect("limpia");
        std::fs::rename(&carpeta, &viejo).expect("aparta");
        let lista = "[Adblock Plus 2.0]\n||anuncios.example^\n".to_owned();
        poner_filtro(&[lista], &carpeta).expect("pone");
        assert!(hay(&carpeta).is_some_and(|t| t.contains("anuncios")));
        assert!(!viejo.exists() && !nueva.exists());
        std::fs::remove_dir_all(base).expect("limpia");
    }
}

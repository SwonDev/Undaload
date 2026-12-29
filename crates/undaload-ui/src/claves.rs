//! Las claves que la persona guarda para que el asistente entre por ella: la de su router y las de sus webs.
//!
//! La clave va del campo al Llavero y del Llavero al campo de su sitio, y a ningún otro lado. El asistente pide «entra»
//! y no la ve: ni en lo que lee, ni en lo que se le contesta, ni en un error. En los ajustes solo queda para qué es, y
//! nada de esto viaja con la copia. El Llavero es el de este Mac: hay que tenerlo desbloqueado, y macOS solo se la da a
//! Undaload.
//!
//! Cada una vale para un sitio. La del router, para la puerta de enlace con la misma dirección y la misma huella: en
//! otra wifi, `192.168.1.1` es otro aparato. La de una web, para su origen exacto y cifrado: «banco.example.acceso.net»
//! no es «banco.example».

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use undaload_brain::claves::TAPADA;
use undaload_navega::dicho::{Contestado, Credencial};
use undaload_navega::direccion;

use crate::candado::Dice;
use crate::errores::Sujeto;
use crate::formato;
use crate::navegador::puente::{self, SinPagina};
use crate::runtime::{Evento, LLAVERO, preferir, sin_guardar};
use crate::state::{Dialogo, State, Tono};

/// Para qué es una.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Para {
    Router {
        ip: Ipv4Addr,
        /// Con qué se reconoce: ver `undaload_engines::tele::Red::cual`.
        huella: String,
    },
    /// «https://biblioteca.example».
    Web { origen: String },
}

impl Para {
    /// Cómo se llama en pantalla.
    #[must_use]
    pub fn dicho(&self) -> String {
        match self {
            Self::Router { ip, .. } => tf!("Tu router, {ip}"),
            Self::Web { origen } => origen.trim_start_matches("https://").to_owned(),
        }
    }
}

/// Lo que se apunta de una en los ajustes. Ni ella ni el usuario.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardada {
    pub id: String,
    pub para: Para,
}

impl Guardada {
    fn en_el_llavero(&self) -> String {
        format!("clave-guardada:{}", self.id)
    }
}

/// Lo que se recuerda la que se dice en la conversación, si la tarea no acaba antes.
const DICHA: Duration = Duration::from_secs(900);

/// Lo que hay de paso, y a quién se le está dando una.
#[derive(Debug, Default)]
pub struct DePaso {
    /// La del router que se ha escrito en la conversación, y cuándo. Vale para esa tarea y no se guarda.
    router: Option<(Instant, Credencial)>,
    /// La tarea para la que se dijo.
    tarea: Option<u64>,
    /// Cuál se espera del Llavero: lo que llegue de antes no vale.
    vez: u64,
    /// A quién se le dice cómo ha ido entrar en la web que se ve.
    web: Option<Entra>,
}

/// Dónde se contesta a quien lleva la página.
pub type Entra = oneshot::Sender<Result<oneshot::Receiver<Contestado>, SinPagina>>;

impl DePaso {
    /// La del router que se acaba de decir.
    fn la_dicha(&self) -> Option<&Credencial> {
        let (cuando, con) = self.router.as_ref()?;
        (cuando.elapsed() < DICHA).then_some(con)
    }

    /// Se ha dicho la del router, y se usará en cuanto haga falta.
    #[must_use]
    pub(crate) fn hay_dicha(&self) -> bool {
        self.la_dicha().is_some()
    }

    pub(crate) fn quien_entra(&mut self) -> Option<Entra> {
        self.web.take()
    }
}

/// Para qué se ha pedido una al Llavero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uso {
    /// La guía del router, en la red que había al pedirla.
    Router { ip: Ipv4Addr, huella: String },
    /// Una web, en ese origen.
    Web { origen: String },
    /// Enseñársela a la persona.
    Ver(String),
}

/// El cuadro para guardar una, cambiarla o verla.
#[derive(Clone, Debug)]
pub struct Cuadro {
    /// La que se cambia; nada si es nueva.
    pub id: Option<String>,
    pub router: bool,
    /// La dirección de la web.
    pub donde: TextEdit,
    pub usuario: TextEdit,
    pub clave: TextEdit,
    /// Se espera a ella para entrar ya en el router.
    pub ahora: bool,
    /// «Guardarla para la próxima».
    pub recordar: bool,
    pub guardando: bool,
    pub fallo: Option<String>,
}

impl Cuadro {
    fn nuevo(router: bool) -> Self {
        Self {
            id: None,
            router,
            donde: TextEdit::new(""),
            usuario: TextEdit::new(""),
            clave: TextEdit::new("").secure(),
            ahora: false,
            recordar: true,
            guardando: false,
            fallo: None,
        }
    }

    /// Hay algo que perder si se cierra.
    pub fn con_algo_escrito(&self) -> bool {
        !self.clave.text.is_empty() || self.id.is_none() && !self.donde.text.is_empty()
    }
}

fn id_nuevo() -> String {
    static SIGUIENTE: AtomicU64 = AtomicU64::new(0);
    let n = SIGUIENTE.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{n}", crate::consultor::ahora(), std::process::id())
}

// ------------------------------------------------------------------------------------------ guardarlas y quitarlas

/// Abre el cuadro para guardar una nueva.
pub fn abrir(s: &mut State, router: bool) {
    s.abrir(Dialogo::Clave(Box::new(Cuadro::nuevo(router))));
}

/// La pide para entrar ya en el router y abrir los puertos. Con `fallo`, la que había no ha valido.
pub(crate) fn pedir_para_entrar(s: &mut State, fallo: Option<&str>) {
    let mut cuadro = Cuadro::nuevo(true);
    cuadro.ahora = true;
    cuadro.fallo = fallo.map(str::to_owned);
    s.abrir(Dialogo::Clave(Box::new(cuadro)));
}

/// Se guarda, o vale solo para esta vez.
pub fn alternar_recordar(s: &mut State) {
    if let Some(Dialogo::Clave(c)) = &mut s.dialogo {
        c.recordar = !c.recordar;
    }
}

/// Abre el cuadro para poner otra en su lugar.
pub fn cambiar(s: &mut State, id: &str) {
    let Some(g) = s.preferencias.claves.iter().find(|g| g.id == id) else {
        return;
    };
    let mut cuadro = Cuadro::nuevo(matches!(g.para, Para::Router { .. }));
    cuadro.id = Some(g.id.clone());
    if let Para::Web { origen } = &g.para {
        cuadro.donde = TextEdit::new(origen);
    }
    s.abrir(Dialogo::Clave(Box::new(cuadro)));
}

/// Guarda lo escrito en el cuadro. La del router se ata al que hay ahora: por eso hay que estar en su red.
pub fn guardar(s: &mut State) {
    let Some(Dialogo::Clave(c)) = &mut s.dialogo else {
        return;
    };
    if c.guardando {
        return;
    }
    let web = (!c.router).then(|| direccion::origen_cifrado(&c.donde.text));
    if c.clave.text.is_empty() || web == Some(None) {
        c.fallo = Some(
            if c.clave.text.is_empty() {
                t!("Escribe la clave")
            } else {
                t!("Escribe la dirección de la web, como biblioteca.example. Tiene que ir cifrada, con https")
            }
            .to_owned(),
        );
        return;
    }
    let con = Credencial {
        usuario: c.usuario.text.trim().to_owned(),
        clave: c.clave.text.clone(),
    };
    if c.ahora && !c.recordar {
        // Solo para esta vez: se olvida en cuanto entre, o si no lo consigue.
        (s.claves.router, s.claves.tarea) = (Some((Instant::now(), con)), None);
        s.dialogo = None;
        return crate::router::solo::con_clave(s);
    }
    (c.guardando, c.fallo) = (true, None);
    let id = c.id.clone().unwrap_or_else(id_nuevo);
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = async {
            let para = match web.flatten() {
                Some(origen) => Para::Web { origen },
                None => puente::router_de_ahora()
                    .await
                    .map(|(ip, huella)| Para::Router { ip, huella })
                    .ok_or_else(|| {
                        t!("Ahora no sé cuál es tu router. Conéctate a su red y prueba otra vez")
                            .to_owned()
                    })?,
            };
            let guardada = Guardada { id, para };
            let suya = guardada.clone();
            // El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
            let escrita = tokio::task::spawn_blocking(move || {
                let bytes = serde_json::to_vec(&con).unwrap_or_default();
                llavero.write_account(LLAVERO, &suya.en_el_llavero(), &bytes)
            })
            .await;
            if sin_guardar(escrita) {
                return Err(t!("No se pudo guardar la clave en el Llavero").to_owned());
            }
            Ok(guardada)
        }
        .await;
        buzon.enviar(Evento::ClaveGuardada(fin));
    });
}

/// Ya está en el Llavero, o no se ha podido.
pub(crate) fn guardada(s: &mut State, fin: Result<Guardada, String>) {
    match fin {
        Ok(g) => {
            // Una por sitio: la de antes sobra.
            let sobran: Vec<Guardada> = s
                .preferencias
                .claves
                .iter()
                .filter(|v| v.para == g.para && v.id != g.id)
                .cloned()
                .collect();
            for v in sobran {
                quitar(s, &v.id);
            }
            let de = g.para.dicho();
            preferir(s, |p| {
                p.claves.retain(|v| v.id != g.id);
                p.claves.push(g);
            });
            let ahora = matches!(&s.dialogo, Some(Dialogo::Clave(c)) if c.ahora);
            if matches!(s.dialogo, Some(Dialogo::Clave(_))) {
                s.dialogo = None;
            }
            if ahora {
                // Lo siguiente que se ve es que ya está en ello.
                return crate::router::solo::con_clave(s);
            }
            s.avisar(Tono::Bien, tf!("Clave guardada: {de}"));
        }
        Err(motivo) => {
            if let Some(Dialogo::Clave(c)) = &mut s.dialogo {
                (c.guardando, c.fallo) = (false, Some(motivo));
            } else {
                s.avisar(Tono::Mal(Sujeto::llamado(t!("Fuentes"))), motivo);
            }
        }
    }
}

/// La borra del Llavero y de los ajustes.
pub fn quitar(s: &mut State, id: &str) {
    let Some(g) = s.preferencias.claves.iter().find(|g| g.id == id).cloned() else {
        return;
    };
    preferir(s, |p| p.claves.retain(|v| v.id != g.id));
    let llavero = s.entorno.llavero();
    s.entorno.lanzar(async move {
        let borrada = tokio::task::spawn_blocking(move || {
            llavero.delete_account(LLAVERO, &g.en_el_llavero())
        });
        sin_guardar(borrada.await);
    });
}

/// Pide Touch ID, o la contraseña del Mac, cada vez que se vaya a usar una. Dejar de pedirlo también lo pide.
pub fn alternar_touch(s: &mut State) {
    if !s.preferencias.claves_con_touch {
        return preferir(s, |p| p.claves_con_touch = true);
    }
    preguntar(s, t!("dejar de pedírtelo"), Evento::ClavesSinTouch);
}

fn preguntar(
    s: &State,
    motivo: &'static str,
    evento: impl Fn(Dice) -> Evento + Send + Sync + 'static,
) {
    let (buzon, pulso) = (s.entorno.buzon(), s.entorno.pulso.clone());
    (s.candado.portero.clone())(
        motivo,
        Box::new(move |dice| {
            buzon.enviar(evento(dice));
            pulso.notify_one();
        }),
    );
}

/// Lo que ha contestado macOS a dejar de pedirlo.
pub(crate) fn sin_touch(s: &mut State, dice: &Dice) {
    match dice {
        Dice::Es => preferir(s, |p| p.claves_con_touch = false),
        Dice::No => {}
        Dice::SinForma => crate::candado::sin_forma(s),
    }
}

// -------------------------------------------------------------------------------------------------- usarlas

fn la_de(s: &State, vale: impl Fn(&Para) -> bool) -> Option<&Guardada> {
    s.preferencias.claves.iter().find(|g| vale(&g.para))
}

/// ¿Hay una para el router que se va a abrir? Que sea de verdad el suyo se mira al darla.
#[must_use]
pub fn hay_del_router(s: &State) -> bool {
    let Some(ip) = puente::encargo_del_router(s).map(|e| e.ip) else {
        return false;
    };
    s.claves.hay_dicha()
        || la_de(s, |p| matches!(p, Para::Router { ip: i, .. } if *i == ip)).is_some()
}

/// ¿Hay una para ese router, en esa red?
#[must_use]
pub(crate) fn hay_para_el_router(s: &State, ip: Ipv4Addr, huella: &str) -> bool {
    let suyo = |p: &Para| matches!(p, Para::Router { ip: i, huella: h } if *i == ip && h == huella);
    s.claves.hay_dicha() || la_de(s, suyo).is_some()
}

/// Ya ha acabado lo del router: la que era solo para esta vez se olvida. La que se dijo para una tarea, con ella.
pub(crate) fn ya_ha_entrado(s: &mut State) {
    if s.claves.tarea.is_none() {
        s.claves.router = None;
    }
}

/// Las que hay, para que quien piensa sepa que puede entrar. De qué webs no se le dice: puede haber leído un texto ajeno que
/// quiera saberlo.
#[must_use]
pub(crate) fn para_el_modelo(s: &State) -> Option<&'static str> {
    let router = s.claves.hay_dicha() || la_de(s, |p| matches!(p, Para::Router { .. })).is_some();
    undaload_brain::agente::web::claves_guardadas(router, !origenes(s).is_empty())
}

/// Los orígenes de las webs para las que hay.
#[must_use]
pub(crate) fn origenes(s: &State) -> Vec<String> {
    let de = |g: &Guardada| match &g.para {
        Para::Web { origen } => Some(origen.clone()),
        Para::Router { .. } => None,
    };
    s.preferencias.claves.iter().filter_map(de).collect()
}

/// Lo que la persona acaba de escribir en este Mac lleva la clave de su router: se usa para lo que pide y se olvida. A
/// quien piensa le llega el mensaje ya sin ella. `entero` es lo que escribió; `limpio`, lo que queda. La de antes se
/// olvida siempre.
pub(crate) fn oir(s: &mut State, entero: &str, limpio: &str) {
    (s.claves.router, s.claves.tarea) = (None, None);
    let habla = |t: &str| formato::llano(t).contains("router");
    // También vale contestar solo con ella a una pregunta sobre el router.
    let del_router = habla(limpio) || s.mensajes.last().is_some_and(|m| habla(&m.texto));
    // Con dos no se sabe cuál es cuál.
    if s.casa.movil.habla || !del_router || limpio.matches(TAPADA).count() != 1 {
        return;
    }
    let (antes, despues) = limpio.split_once(TAPADA).unwrap_or_default();
    let suya = entero
        .strip_prefix(antes)
        .and_then(|t| t.strip_suffix(despues))
        // La coma que sigue y las comillas son de la frase. Un «!» puede ser de la clave.
        .map(|t| t.trim().trim_end_matches([',', '.', ';', ':']))
        .map(|t| t.trim_matches(['«', '»', '"', '“', '”', '`']))
        .filter(|t| !t.is_empty());
    s.claves.router = suya.map(|clave| {
        let con = Credencial {
            usuario: String::new(),
            clave: clave.to_owned(),
        };
        (Instant::now(), con)
    });
}

/// La que se acaba de decir es para esa tarea, que es la que empieza.
pub(crate) fn es_para(s: &mut State, tarea: u64) {
    if s.claves.router.is_some() && s.claves.tarea.is_none() {
        s.claves.tarea = Some(tarea);
    }
}

/// Acaba esa tarea: lo que se dijo para ella se olvida. Que acabe otra de antes no la quita.
pub(crate) fn olvidar_la_de(s: &mut State, tarea: u64) {
    if s.claves.tarea == Some(tarea) {
        (s.claves.router, s.claves.tarea) = (None, None);
    }
}

/// Pide una al Llavero, con Touch ID delante si la persona lo quiere. Llega por [`leida`].
fn leer(s: &mut State, cual: &Guardada, uso: Uso) {
    s.claves.vez += 1;
    let vez = s.claves.vez;
    let cuenta = cual.en_el_llavero();
    let siempre = matches!(uso, Uso::Ver(_));
    if s.preferencias.claves_con_touch || siempre {
        let motivo = if siempre {
            t!("enseñarte la clave")
        } else {
            t!("usar la clave que guardaste")
        };
        return preguntar(s, motivo, move |dice| {
            Evento::ClavePermitida(vez, cuenta.clone(), uso.clone(), dice)
        });
    }
    sacar(s, vez, cuenta, uso);
}

/// Lo que ha contestado macOS a si se puede usar.
pub(crate) fn permitida(s: &mut State, vez: u64, cuenta: String, uso: Uso, dice: &Dice) {
    if s.claves.vez != vez {
        return;
    }
    match (dice, &uso) {
        (Dice::Es, _) => return sacar(s, vez, cuenta, uso),
        // Ha dicho que no: no hay nada que contarle.
        (Dice::No, Uso::Ver(_)) => return,
        (Dice::SinForma, _) => crate::candado::sin_forma(s),
        (Dice::No, _) => {}
    }
    if !matches!(uso, Uso::Ver(_)) {
        leida(s, vez, uso, None);
    }
}

fn sacar(s: &State, vez: u64, cuenta: String, uso: Uso) {
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let hay = tokio::task::spawn_blocking(move || llavero.read_account(LLAVERO, &cuenta)).await;
        // El motivo no se enseña: puede llevar algo de dentro.
        let con = hay
            .ok()
            .and_then(Result::ok)
            .flatten()
            .and_then(|c| serde_json::from_slice::<Credencial>(c.secret()).ok());
        buzon.enviar(Evento::ClaveLeida(vez, uso, con));
    });
}

/// Ha llegado del Llavero. Antes de darla se mira otra vez que su sitio siga siendo ese.
pub(crate) fn leida(s: &mut State, vez: u64, uso: Uso, con: Option<Credencial>) {
    if s.claves.vez != vez {
        return;
    }
    match uso {
        Uso::Router { ip, huella } => puente::dar_la_clave_del_router(s, ip, &huella, con),
        Uso::Web { origen } => puente::entrar_en_la_web(s, origen, con),
        Uso::Ver(id) => {
            let suya = s.preferencias.claves.iter().find(|g| g.id == id);
            let (Some(g), Some(con)) = (suya, con) else {
                return s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("Aún no se ha podido leer tu clave del Llavero. Prueba otra vez"),
                );
            };
            let mut cuadro = Cuadro::nuevo(matches!(g.para, Para::Router { .. }));
            cuadro.id = Some(id);
            if let Para::Web { origen } = &g.para {
                cuadro.donde = TextEdit::new(origen);
            }
            cuadro.usuario = TextEdit::new(&con.usuario);
            // Se ve: para eso se ha pedido.
            cuadro.clave = TextEdit::new(&con.clave);
            s.abrir(Dialogo::Clave(Box::new(cuadro)));
        }
    }
}

/// Enseña una. macOS comprueba antes quién es.
pub fn ver(s: &mut State, id: &str) {
    if let Some(g) = s.preferencias.claves.iter().find(|g| g.id == id).cloned() {
        leer(s, &g, Uso::Ver(g.id.clone()));
    }
}

/// La guía ha llegado a la página que pide la clave, en ese router.
pub(crate) fn para_el_router(s: &mut State, ip: Ipv4Addr, huella: &str) {
    // Sin saber qué router es no se le da ninguna: ni la de paso.
    if huella.is_empty() {
        return puente::dar_la_clave_del_router(s, ip, huella, None);
    }
    if let Some(con) = s.claves.la_dicha().cloned() {
        return puente::dar_la_clave_del_router(s, ip, huella, Some(con));
    }
    let suya = Para::Router {
        ip,
        huella: huella.to_owned(),
    };
    match la_de(s, |p| *p == suya).cloned() {
        Some(g) => {
            let huella = huella.to_owned();
            leer(s, &g, Uso::Router { ip, huella });
        }
        None => puente::dar_la_clave_del_router(s, ip, huella, None),
    }
}

/// El asistente quiere entrar en la web que se ve, que dice ser de ese origen.
pub(crate) fn para_la_web(s: &mut State, origen: &str, responde: Entra) {
    s.claves.web = Some(responde);
    let suya = la_de(s, |p| matches!(p, Para::Web { origen: o } if o == origen)).cloned();
    let origen = origen.to_owned();
    match suya {
        Some(g) => leer(s, &g, Uso::Web { origen }),
        None => puente::entrar_en_la_web(s, origen, None),
    }
}

/// La puerta de enlace, si es de una red de casa.
pub(crate) fn de_casa(router: Option<IpAddr>) -> Option<Ipv4Addr> {
    match router {
        Some(IpAddr::V4(ip)) if ip.is_private() => Some(ip),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

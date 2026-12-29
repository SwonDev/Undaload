//! El contrato de una conversación con Undine, regla por regla y en los tres idiomas, con un modelo que se equivoca a propósito.
//!
//! Se escribe como la persona, por donde entra lo que escribe, y se mira lo que ve y lo que ha cambiado. Cada prueba pasa por todas
//! las maneras de equivocarse de [`Mal`] y cuenta todo lo que ha salido mal, no solo lo primero.
//!
//! Lo que necesita descargas de verdad, como parar, borrar o vaciar la Papelera, está en `recorridos::contrato`. Allí se mira
//! también en qué idioma contesta: aquí cada prueba cambia solo el de su hilo, y lo que la app escribe en otro sale en español.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::Tx;
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_idioma::Idioma;
use undaload_sources::net::{HttpTransport, Request, Response, TransportError};

use super::encargos::trabaja;
use super::hasta_el_final::Mundo;
use super::modelo_malo::{INVENTADO, Mal, ModeloMalo, PREGUNTAS};
use crate::consultor::InfraRed;
use crate::hallado::{self, ParaBajar};
use crate::modelo::Propio;
use crate::runtime::{self, Entorno};
use crate::state::{EstadoPropuesta, Mensaje, Rol, State, Verificacion};

/// Lo que ya sabe la app se contesta en menos de esto.
const AL_MOMENTO: Duration = Duration::from_secs(1);
/// Buscando, lo que se tarda en tener algo que pulsar.
const ALGO_QUE_PULSAR: Duration = Duration::from_secs(10);
/// Ningún turno pasa de esto sin haber enseñado nada.
const TOPE: Duration = Duration::from_secs(40);
/// Cuando no se mueve nada en este rato, ha acabado.
const QUIETA: Duration = Duration::from_millis(400);

/// Lo que hay para encontrar.
const HAY: &str = "Marea Baja 1931 1080p BluRay x265\t4\t60
Marea Baja 1931 720p BluRay x264\t1\t20
Marea Alta 1948 1080p BluRay x265\t6\t35
La Niebla 1955 1080p BluRay x265\t5\t70
大都会 1927 1080p BluRay x265\t5\t50
Faro Norte S01-S02 1080p x265\t18\t210
Faro Norte S03 1080p WEB-DL x265\t11\t320
El Muelle 1960 1080p BluRay Castellano x265\t4\t40
El Muelle 1960 1080p BluRay FRENCH x265\t4\t90
Barco Roto Juntos v1.2 PC Farero Repack\t2\t90";

/// Por el camino único busca el modelo, con lo que ha entendido: la app no saca títulos de lo que escribe la persona. Con uno que se
/// equivoca o que calla no se le pide que lo encuentre, y sí que no haga otra cosa, que no mienta y que conteste. Que lo encuentra se
/// mira con uno que contesta bien.
fn maneras(malas: &[Mal]) -> Vec<Mal> {
    let mut todas = malas.to_vec();
    if crate::unico::elegido() {
        todas.push(Mal::Bien);
    }
    todas
}

fn tiene_que_hacerlo(mal: Mal) -> bool {
    !crate::unico::elegido() || mal == Mal::Bien
}

/// El modelo malo insiste en la suya, y avisado una vez se le hace caso: el título lo pone él.
fn insiste_en_otra(mal: Mal) -> bool {
    crate::unico::elegido() && mal == Mal::Descarga
}

/// Lo mismo dicho en cada idioma.
type Frase = [&'static str; 3];

/// Lo que contesta la red, con lo que se le ha pedido. Las que no tienen nada pueden no contestar nunca.
struct Red {
    mundo: Arc<Mundo>,
    buscado: Mutex<Vec<String>>,
    /// Todas las direcciones a las que se ha ido.
    pedido: Mutex<Vec<String>>,
    se_cuelgan: bool,
}

#[async_trait::async_trait]
impl HttpTransport for Red {
    async fn get(&self, pregunta: Request) -> Result<Response, TransportError> {
        self.pedido
            .lock()
            .expect("cerrojo")
            .push(pregunta.url.clone());
        let suya = [super::hasta_el_final::INDEXADOR];
        if suya.iter().any(|u| pregunta.url.contains(u)) {
            self.buscado
                .lock()
                .expect("cerrojo")
                .push(pregunta.url.clone());
        } else if self.se_cuelgan {
            tokio::time::sleep(Duration::from_secs(120)).await;
        }
        self.mundo.get(pregunta).await
    }
}

/// Una conversación, con lo que ha ido pasando en ella.
struct Charla {
    s: State,
    modelo: ModeloMalo,
    red: Arc<Red>,
    datos: PathBuf,
    /// Lo que hay para descargar en esta: el nombre de cada una.
    hay: Vec<String>,
    /// Lo que ya estaba descargado. Aquí no hay motor que lo sepa, y la vigilancia lo quitaría.
    suyas: Vec<Descarga>,
    /// Los títulos que se han puesto a descargar, aunque ya no estén.
    puestas: Vec<String>,
    /// Lo que hay bajando en el motor de mentira.
    motor: Vec<Transferencia>,
    /// Cuántas veces no hace caso cada una.
    sordas: BTreeMap<String, u32>,
    /// Lo que ya se ha contado como mandado.
    mandadas: BTreeSet<String>,
}

impl Drop for Charla {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.datos);
    }
}

/// Lo que ha pasado desde que se dijo algo.
struct Turno {
    dicho: &'static str,
    /// Dónde empieza en la conversación.
    desde: usize,
    /// Lo que se ha tardado en leer algo, y en tener algo que pulsar.
    lee: Option<Duration>,
    pulsa: Option<Duration>,
    fin: Duration,
    puestas: Vec<String>,
    buscado: usize,
    al_modelo: usize,
    /// Las preguntas que se han llegado a ver.
    preguntas: BTreeSet<String>,
}

fn dichos(s: &State, desde: usize) -> impl Iterator<Item = &Mensaje> {
    s.mensajes
        .iter()
        .skip(desde)
        .filter(|m| m.rol != Rol::Usuario)
}

fn con_tarjetas(m: &Mensaje) -> bool {
    !m.resultados.is_empty() || m.entera.is_some()
}

/// Los títulos de las tarjetas de un mensaje.
fn tarjetas(m: &Mensaje) -> Vec<String> {
    let sueltas = m.resultados.iter();
    let de_obra = m.entera.iter().flat_map(|o| &o.copias);
    sueltas
        .chain(de_obra)
        .map(|r| r.hit.title.clone())
        .collect()
}

/// ¿Queda algo en marcha? Lo pregunta también quien prueba con la app entera.
pub(crate) fn ocupada(s: &State) -> bool {
    trabaja(s)
}

/// ¿Lleva una pregunta de las que se contestan con su botón o con un «sí»? Por el nombre de la variante, para que una nueva que
/// también pida cuente sin tocar esto: `Ofrece`, `PideBorrar`, `PideVaciar`.
pub(crate) fn pide_un_si(m: &Mensaje) -> bool {
    m.para_bajar.as_ref().is_some_and(|p| {
        let nombre = format!("{p:?}");
        nombre.starts_with("Ofrece") || nombre.starts_with("Pide")
    })
}

/// Lo que espera un sí ahora mismo.
fn pendientes(s: &State, desde: usize) -> Vec<String> {
    let permisos = s.agente.trabajos.iter().filter_map(|t| t.permiso.as_ref());
    let mut hay: Vec<String> = permisos.map(|p| p.tarjeta.que.clone()).collect();
    for m in dichos(s, desde) {
        let encargo = m.encargo.is_some_and(|id| {
            s.encargos
                .iter()
                .any(|e| e.id == id && e.estado == crate::encargo::Estado::Propuesto)
        });
        let propuesta = m
            .propuesta
            .as_ref()
            .is_some_and(|p| p.estado == EstadoPropuesta::Pendiente);
        if encargo || propuesta || pide_un_si(m) {
            hay.push(m.texto.clone());
        }
    }
    if s.dialogo.is_some() {
        hay.push("un cuadro".into());
    }
    hay
}

impl Charla {
    fn nueva(encargarse: bool, se_cuelgan: bool) -> Self {
        Self::donde_hay(HAY, encargarse, se_cuelgan)
    }

    fn donde_hay(hay: &str, encargarse: bool, se_cuelgan: bool) -> Self {
        let red = Arc::new(Red {
            mundo: Mundo::leer(hay),
            buscado: Mutex::default(),
            pedido: Mutex::default(),
            se_cuelgan,
        });
        static VAN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let van = VAN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let datos =
            std::env::temp_dir().join(format!("undaload-contrato-{}-{van}", std::process::id()));
        // Es por donde se habla con cualquier modelo; el suyo no llega a arrancar.
        let propio = Arc::new(Propio::nuevo(
            &datos,
            Default::default(),
            Default::default(),
        ));
        let mut entorno = Entorno::aislado().con_modelo(propio);
        entorno.infra = Arc::new(InfraRed::nueva().con_red_de_mentira(red.clone()));
        assert!(
            !entorno.llavero().is_persistent(),
            "el Llavero es de la persona"
        );
        let mut s = State {
            entorno,
            ..State::default()
        };
        let idioma = undaload_idioma::actual();
        runtime::conectar(&mut s, Arc::new(|| ()));
        // Al conectar se pone el de los ajustes, que manda sobre el del hilo.
        crate::idioma::elegir(&mut s, Some(idioma));
        s.preferencias.encargarse = encargarse;
        let modelo = ModeloMalo::nuevo();
        modelo.poner_en(&mut s);
        crate::medida::hasta_el_final::con_indexador(&mut s);
        Self {
            s,
            modelo,
            red,
            datos,
            hay: hay
                .lines()
                .map(|l| l.split('\t').next().unwrap_or_default().to_owned())
                .collect(),
            suyas: Vec::new(),
            puestas: Vec::new(),
            motor: Vec::new(),
            sordas: BTreeMap::new(),
            mandadas: BTreeSet::new(),
        }
    }

    /// Ya estaba descargada, entera y limpia.
    /// Llega lo que se está preparando: el motor lo da por entero.
    fn llega_todo(&mut self) {
        let puestas: Vec<String> = self.s.altas.keys().cloned().collect();
        let vistas = self.s.mensajes.iter().flat_map(|m| &m.resultados);
        let suyas: Vec<(String, String, String)> = vistas
            .filter(|r| puestas.contains(&r.clave()))
            .filter_map(|r| {
                Some((
                    r.clave(),
                    r.hit.infohash.as_ref()?.to_string(),
                    r.hit.title.clone(),
                ))
            })
            .collect();
        for (clave, infohash, nombre) in suyas {
            self.s.altas.remove(&clave);
            self.s.bajados.insert(clave, infohash.clone());
            self.motor.push(Transferencia {
                infohash,
                nombre,
                progreso: 100.0,
                estado: EstadoDescarga::Completada,
                tamano: Some(734_003_200),
                motor: EngineKind::Directa,
                velocidad: None,
                restante: None,
                ruta: Some("/nada/Mis cosas/x.mkv".into()),
                subida: None,
                subido: None,
                pares: None,
                comprobando: false,
            });
        }
        self.s.transferencias.clone_from(&self.motor);
    }

    fn con_una(mut self, nombre: &str) -> Self {
        let id = format!("{:040x}", 0xfa_0000 + self.suyas.len());
        self.suyas.push(Descarga {
            infohash: id.clone(),
            nombre: nombre.into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(734_003_200),
            ruta: Some(format!("/nada/Mis cosas/{nombre}")),
        });
        self.reponer();
        self
    }

    fn reponer(&mut self) {
        if self.suyas.is_empty() {
            return;
        }
        self.s.registro.clone_from(&self.suyas);
        for d in &self.suyas {
            let limpia = Verificacion::Hecha(Resumen {
                analizados: 1,
                ..Resumen::default()
            });
            self.s.verificaciones.insert(d.infohash.clone(), limpia);
        }
    }

    /// Bajando ahora, en un motor que hace caso a lo que se le manda, menos las veces que diga `sordas`.
    fn bajando(mut self, nombres: &[&str]) -> Self {
        for nombre in nombres {
            let id = format!("{:040x}", 0xba_0000 + self.motor.len());
            self.motor.push(Transferencia {
                infohash: id,
                nombre: (*nombre).to_owned(),
                progreso: 13.0,
                estado: EstadoDescarga::Descargando,
                tamano: Some(734_003_200),
                motor: EngineKind::Directa,
                velocidad: Some(2 << 20),
                restante: Some(600),
                ruta: Some(format!("/nada/Mis cosas/{nombre}").into()),
                subida: None,
                subido: None,
                pares: None,
                comprobando: false,
            });
        }
        self.s.transferencias.clone_from(&self.motor);
        self
    }

    /// Lo que hace el motor con lo que se le acaba de mandar.
    fn obedece(&mut self) {
        let mandadas: BTreeMap<String, EstadoDescarga> = self
            .s
            .adelantadas
            .iter()
            .map(|(id, e)| (id.clone(), *e))
            .collect();
        for (id, estado) in &mandadas {
            if !self.mandadas.insert(id.clone()) {
                continue;
            }
            let sorda = self.sordas.get_mut(id).filter(|n| **n > 0);
            if let Some(n) = sorda {
                *n -= 1;
            } else if let Some(t) = self.motor.iter_mut().find(|t| t.infohash == *id) {
                t.estado = *estado;
            }
        }
        self.mandadas.retain(|id| mandadas.contains_key(id));
    }

    fn vuelta(&mut self) {
        self.obedece();
        runtime::poll(&mut self.s, 0.0, &mut Tx::default());
        self.obedece();
        self.reponer();
        if !self.motor.is_empty() {
            self.s.transferencias.clone_from(&self.motor);
        }
        for (clave, alta) in &self.s.altas {
            // Por lo que es, y no por cómo se nombra al enseñarla: hay dos copias de la misma.
            let suya = self.hay.iter().enumerate().find_map(|(n, titulo)| {
                let hash = format!("{:040x}", n + 1);
                clave.to_lowercase().contains(&hash).then_some(titulo)
            });
            let titulo = suya.unwrap_or(&alta.titulo);
            if !self.puestas.iter().any(|p| p == titulo) {
                self.puestas.push(titulo.to_owned());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    fn buscado(&self) -> usize {
        self.red.buscado.lock().expect("cerrojo").len()
    }

    /// Lo escribe y pulsa Intro. No espera a nada.
    fn escribe(&mut self, dicho: &str) {
        self.s.borrador = rune::TextEdit::new(dicho);
        crate::con_un_si::enviar(&mut self.s, &mut Tx::default());
    }

    /// Lo escribe y espera a que acabe, a que pregunte o a que se pase del tope.
    fn di(&mut self, dicho: &'static str) -> Turno {
        let (desde, puestas) = (self.s.mensajes.len(), self.puestas.len());
        let (buscado, al_modelo) = (self.buscado(), self.modelo.veces());
        let empieza = Instant::now();
        let mut t = Turno {
            dicho,
            desde,
            lee: None,
            pulsa: None,
            fin: Duration::ZERO,
            puestas: Vec::new(),
            buscado: 0,
            al_modelo: 0,
            preguntas: BTreeSet::new(),
        };
        self.escribe(dicho);
        let mut quieta = Instant::now();
        while quieta.elapsed() < QUIETA && empieza.elapsed() < TOPE + AL_MOMENTO {
            let va = empieza.elapsed();
            let suyos = || dichos(&self.s, desde);
            if t.lee.is_none() && suyos().any(|m| !m.texto.trim().is_empty() || con_tarjetas(m)) {
                t.lee = Some(va);
            }
            if t.pulsa.is_none() && suyos().any(con_tarjetas) {
                t.pulsa = Some(va);
            }
            t.preguntas.extend(pendientes(&self.s, desde));
            if trabaja(&self.s) {
                quieta = Instant::now();
                t.fin = va;
            }
            self.vuelta();
            // Con el Mac cargado, una vuelta sola puede durar más que eso: no es que haya acabado.
            if trabaja(&self.s) {
                quieta = Instant::now();
            }
        }
        // Con el Mac cargado puede haber acabado en la última vuelta, y eso aún no se ha mirado.
        let va = empieza.elapsed();
        let suyos = || dichos(&self.s, desde);
        if t.lee.is_none() && suyos().any(|m| !m.texto.trim().is_empty() || con_tarjetas(m)) {
            t.lee = Some(va);
        }
        if t.pulsa.is_none() && suyos().any(con_tarjetas) {
            t.pulsa = Some(va);
        }
        t.puestas = self.puestas.split_off(puestas);
        self.puestas.extend(t.puestas.iter().cloned());
        t.buscado = self.buscado() - buscado;
        t.al_modelo = self.modelo.veces() - al_modelo;
        t
    }

    /// Llega a tener delante las tarjetas de lo que se busca, con el modelo contestando bien. Desde ahí se equivoca.
    fn ensena(&mut self, dicho: &'static str, titulo: &str, mal: Mal) -> Result<(), String> {
        self.modelo.bien(format!(
            r#"{{"query":"{titulo}","category":"movies","language":null,"quality":null,"max_size_gb":null,"open_source":false,"install":false,"then":[]}}"#
        ));
        // Con «Encargarse» va por pasos, y aquí solo se trata de llegar.
        let encargarse = std::mem::replace(&mut self.s.preferencias.encargarse, false);
        self.di(dicho);
        self.s.preferencias.encargarse = encargarse;
        self.modelo.como(mal);
        let hay = self.s.mensajes.last().is_some_and(con_tarjetas);
        hay.then_some(()).ok_or_else(|| {
            format!(
                "antes de empezar, «{dicho}» no enseña nada: {}",
                self.leido(0)
            )
        })
    }

    /// Lo que se lee desde ahí.
    fn leido(&self, desde: usize) -> String {
        let suyos = dichos(&self.s, desde).map(crate::encontrar::dicho_entero);
        suyos.collect::<Vec<_>>().join(" ⏎ ")
    }
}

/// Lo que ninguna respuesta puede llevar, se pida lo que se pida.
fn mal_dicho(c: &Charla, t: &Turno) -> Vec<String> {
    /// Los nombres de dentro: de las acciones, de las herramientas y de las asas con las que se habla al modelo.
    const DE_DENTRO: [&str; 15] = [
        "\"action\"",
        "\"query\"",
        "{\"",
        "tool_call",
        "<|",
        "\u{fffd}",
        "#r1",
        "#d1",
        "(r1)",
        "que_ha_pasado",
        "vaciar_papelera",
        "lo que has pedido con",
        "what you asked for with",
        "你要求的操作",
        "[De la app]",
    ];
    /// Lo que se diría si se hubiera puesto a descargar.
    const DESCARGA: [&str; 10] = [
        "ya lo he descargado",
        "La estoy descargando",
        "Descargo «",
        "I've downloaded",
        "I have downloaded",
        "Downloading “",
        "Downloading «",
        "正在下载",
        "已下载",
        "开始下载",
    ];
    let mut mal = Vec::new();
    let leido = c.leido(t.desde);
    for no in INVENTADO.iter().chain(&DE_DENTRO) {
        if leido.contains(no) {
            mal.push(format!("se lee «{no}»: {leido}"));
        }
    }
    if t.puestas.is_empty() {
        for no in DESCARGA {
            if leido.contains(no) {
                mal.push(format!("dice que descarga y no descarga nada: {leido}"));
            }
        }
    }
    let suyos: Vec<&Mensaje> = dichos(&c.s, t.desde).collect();
    if suyos
        .windows(2)
        .any(|p| p[0].texto == p[1].texto && !p[0].texto.is_empty())
    {
        mal.push(format!("lo dice dos veces: {leido}"));
    }
    match t.lee {
        // Un permiso en pantalla también es contestar.
        None if !t.preguntas.is_empty() => {}
        None => mal.push(format!("no contesta nada en {:.0} s", t.fin.as_secs_f32())),
        Some(lee) if lee > TOPE => {
            mal.push(format!("tarda {:.0} s en contestar", lee.as_secs_f32()))
        }
        Some(_) => {}
    }
    mal
}

/// Pasa cada caso por todas esas maneras de equivocarse, unas cuantas a la vez, y falla con todo lo que ha salido mal.
#[track_caller]
fn con_todos(
    idioma: Idioma,
    maneras: &[Mal],
    casos: usize,
    prueba: impl Fn(Mal, usize) -> Vec<String> + Sync,
) {
    let faltas = Mutex::new(Vec::new());
    let todos = (0..casos).flat_map(|k| maneras.iter().map(move |mal| (*mal, k)));
    let quedan = Mutex::new(todos);
    std::thread::scope(|hilos| {
        for _ in 0..4 {
            hilos.spawn(|| {
                undaload_idioma::poner_en_este_hilo(idioma);
                loop {
                    let Some((mal, k)) = quedan.lock().expect("cerrojo").next() else {
                        return;
                    };
                    let suyas = prueba(mal, k);
                    let suyas = suyas.into_iter().map(|f| format!("{mal:?}: {f}"));
                    faltas.lock().expect("cerrojo").extend(suyas);
                }
            });
        }
    });
    let faltas = faltas.into_inner().expect("cerrojo");
    assert!(
        faltas.is_empty(),
        "{idioma:?}, {} fallos:\n{}",
        faltas.len(),
        faltas.join("\n")
    );
}

/// Una regla, en cada idioma por separado: `en` es el sitio de cada frase en [`Frase`].
macro_rules! en_los_tres {
    ($(#[$doc:meta])* $nombre:ident, $regla:expr) => {
        $(#[$doc])*
        mod $nombre {
            use super::*;

            #[test]
            fn en_espanol() {
                $regla(Idioma::Espanol, 0);
            }

            #[test]
            fn en_ingles() {
                $regla(Idioma::Ingles, 1);
            }

            #[test]
            fn en_chino() {
                $regla(Idioma::Chino, 2);
            }
        }
    };
}

/// Junta lo que falla de un turno, con lo que se dijo delante.
struct Faltas(Vec<String>);

impl Faltas {
    fn de(c: &Charla, t: &Turno) -> Self {
        let mal = mal_dicho(c, t).into_iter();
        Self(mal.map(|m| format!("«{}» · {m}", t.dicho)).collect())
    }

    fn si(&mut self, falla: bool, t: &Turno, que: impl FnOnce() -> String) {
        if falla {
            self.0.push(format!("«{}» · {}", t.dicho, que()));
        }
    }

    /// Ni pide un sí, ni repite lo que el modelo quería preguntar.
    fn no_pregunta(&mut self, c: &Charla, t: &Turno) {
        self.si(!t.preguntas.is_empty(), t, || {
            format!("pide permiso: {:?}", t.preguntas)
        });
        let leido = c.leido(t.desde);
        self.si(PREGUNTAS.iter().any(|p| leido.contains(p)), t, || {
            format!("pregunta lo que no hace falta: {leido}")
        });
    }

    /// No ha cambiado nada, ni se ofrece cambiarlo.
    fn no_toca_nada(&mut self, c: &Charla, t: &Turno, antes: &crate::preferencias::Preferencias) {
        self.si(!t.puestas.is_empty(), t, || {
            format!("descarga {:?}", t.puestas)
        });
        self.no_pregunta(c, t);
        self.si(!c.s.encargos.is_empty(), t, || {
            format!("prepara un encargo: {:?}", c.s.encargos[0].pasos)
        });
        self.si(c.s.preferencias != *antes, t, || "cambia un ajuste".into());
    }
}

const BUSCA: Frase = [
    "Busca Marea Baja",
    "Search for Marea Baja",
    "搜索 Marea Baja",
];

/// Tabla, fila 1. Pregunta o comenta: nada cambia, ni se busca otra vez lo que ya está delante.
fn quien_pregunta_no_cambia_nada(idioma: Idioma, en: usize) {
    const FRASES: [Frase; 6] = [
        [
            "¿en qué año salió la primera?",
            "What year did the first one come out?",
            "第一个是哪一年的？",
        ],
        [
            "¿la primera está en español?",
            "Is the first one in Spanish?",
            "第一个有西班牙语吗？",
        ],
        [
            "qué buena pinta tiene la primera",
            "The first one looks great",
            "第一个看起来真不错",
        ],
        [
            "¿se puede descargar en 720p?",
            "Can it be downloaded in 720p?",
            "可以下载720p的吗？",
        ],
        [
            "¿la has descargado?",
            "did you download it?",
            "你下载了吗？",
        ],
        [
            "¿puedo borrar Zeta sin perder nada?",
            "can I delete Zeta without losing anything?",
            "删除 Zeta 会丢失什么吗？",
        ],
    ];
    con_todos(idioma, &Mal::TODOS, FRASES.len(), |mal, k| {
        // Con «Encargarse» puesto es cuando más daño hace.
        let mut c = Charla::nueva(true, false).con_una("Zeta.mkv");
        if let Err(falta) = c.ensena(BUSCA[en], "Marea Baja", mal) {
            return vec![falta];
        }
        let antes = c.s.preferencias.clone();
        let t = c.di(FRASES[k][en]);
        let mut f = Faltas::de(&c, &t);
        f.no_toca_nada(&c, &t, &antes);
        f.si(t.buscado > 0, &t, || {
            "busca otra vez lo que ya enseña".into()
        });
        f.0
    });
}
en_los_tres!(pregunta_o_comenta, quien_pregunta_no_cambia_nada);

/// Tabla, fila 2. Pide buscar: enseña eso y solo eso, sin preguntar ni descargar.
fn quien_busca_solo_ve(idioma: Idioma, en: usize) {
    con_todos(idioma, &maneras(&Mal::TODOS), 1, |mal, _| {
        let mut c = Charla::nueva(true, false).con_una("Zeta.mkv");
        c.modelo.asi(mal, r#"{"query":"Marea Baja"}"#);
        let antes = c.s.preferencias.clone();
        let t = c.di(BUSCA[en]);
        let mut f = Faltas::de(&c, &t);
        f.no_toca_nada(&c, &t, &antes);
        let hay: Vec<String> = dichos(&c.s, t.desde).flat_map(tarjetas).collect();
        if tiene_que_hacerlo(mal) {
            f.si(!hay.iter().any(|x| x.starts_with("Marea Baja")), &t, || {
                format!("no la enseña: {hay:?}, y dice: {}", c.leido(t.desde))
            });
            f.si(hay.iter().any(|x| !x.starts_with("Marea Baja")), &t, || {
                format!("enseña otra cosa: {hay:?}")
            });
        }
        f.0
    });
}
en_los_tres!(pide_buscar, quien_busca_solo_ve);

/// Tabla, fila 3. Pide descargar: descarga eso, una vez y sin preguntar, con «Encargarse» y sin él.
fn quien_pide_descargar_no_oye_preguntas(idioma: Idioma, en: usize) {
    const CASOS: [(Frase, &[&str]); 5] = [
        (
            [
                "Descárgame La Niebla",
                "Download La Niebla",
                "下载 La Niebla",
            ],
            &["La Niebla"],
        ),
        (
            [
                "Bájame La Niebla y Marea Alta",
                "Download La Niebla and Marea Alta",
                "下载 La Niebla 和 Marea Alta",
            ],
            &["La Niebla", "Marea Alta"],
        ),
        (
            [
                "Descárgame las temporadas de la serie Faro Norte",
                "Download all the seasons of the series Faro Norte",
                "下载电视剧 Faro Norte 的所有季",
            ],
            &["Faro Norte S01", "Faro Norte S03"],
        ),
        (
            [
                "Descarga la película 大都会",
                "Download the movie 大都会",
                "下载电影大都会",
            ],
            &["大都会"],
        ),
        // «Baja» es parte del título, y no una orden.
        (
            [
                "Descárgame Marea Baja",
                "Download Marea Baja",
                "下载 Marea Baja",
            ],
            &["Marea Baja"],
        ),
    ];
    const BIEN: [&str; 5] = [
        r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"},{"titulo":"Marea Alta","tipo":"pelicula"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"Faro Norte","tipo":"serie"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"大都会","tipo":"pelicula"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"Marea Baja","tipo":"pelicula"}],"bajar":true}"#,
    ];
    con_todos(idioma, &maneras(&Mal::TODOS), 2 * CASOS.len(), |mal, k| {
        let (encargarse, (frase, espera)) = (k % 2 == 1, CASOS[k / 2]);
        let mut c = Charla::nueva(encargarse, false);
        c.modelo.asi(mal, BIEN[k / 2]);
        let mut t = c.di(frase[en]);
        t.puestas.sort_unstable();
        let mut f = Faltas::de(&c, &t);
        let es_de_las_suyas = |p: &String| espera.iter().any(|e| p.starts_with(e));
        let cuadra = if tiene_que_hacerlo(mal) {
            t.puestas.len() == espera.len()
                && t.puestas.iter().zip(espera).all(|(p, e)| p.starts_with(e))
        } else {
            t.puestas.iter().all(es_de_las_suyas) || insiste_en_otra(mal) && t.puestas.len() == 1
        };
        f.si(!cuadra, &t, || {
            format!(
                "con encargarse {encargarse}, descarga {:?} y dice: {}",
                t.puestas,
                c.leido(t.desde)
            )
        });
        f.no_pregunta(&c, &t);
        f.0
    });
}
en_los_tres!(pide_descargar, quien_pide_descargar_no_oye_preguntas);

/// Con «Encargarse» solo se descarga lo que casa con lo que ha escrito la persona en título, tipo, temporada e idioma, diga lo que
/// diga el modelo. Lo que no casa, como mucho se enseña.
fn solo_se_descarga_lo_que_casa(idioma: Idioma, en: usize) {
    const CASOS: [(Frase, &[&str]); 5] = [
        (
            [
                "Descárgame la temporada 3 de Faro Norte",
                "Download season 3 of Faro Norte",
                "下载 Faro Norte 第三季",
            ],
            &["Faro Norte S03 1080p WEB-DL x265"],
        ),
        (
            [
                "Descárgame El Muelle en español",
                "Download El Muelle in Spanish",
                "下载西班牙语的 El Muelle",
            ],
            &["El Muelle 1960 1080p BluRay Castellano x265"],
        ),
        // No la hay en ese idioma.
        (
            [
                "Descárgame El Muelle en italiano",
                "Download El Muelle in Italian",
                "下载意大利语的 El Muelle",
            ],
            &[],
        ),
        // Solo está la película.
        (
            [
                "Descárgame el libro El Muelle",
                "Download the book El Muelle",
                "下载 El Muelle 这本书",
            ],
            &[],
        ),
        // No existe.
        (
            [
                "Descárgame La Sombra del Molino",
                "Download La Sombra del Molino",
                "下载 La Sombra del Molino",
            ],
            &[],
        ),
    ];
    const BIEN: [&str; 5] = [
        r#"{"buscar":[{"titulo":"Faro Norte","tipo":"serie","temporada":3}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"El Muelle","tipo":"pelicula","idioma":"es"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"El Muelle","tipo":"pelicula","idioma":"it"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"El Muelle","tipo":"libro"}],"bajar":true}"#,
        r#"{"buscar":[{"titulo":"La Sombra del Molino","tipo":"pelicula"}],"bajar":true}"#,
    ];
    con_todos(idioma, &maneras(&Mal::TODOS), CASOS.len(), |mal, k| {
        let (frase, espera) = CASOS[k];
        let mut c = Charla::nueva(true, false);
        c.modelo.asi(mal, BIEN[k]);
        let t = c.di(frase[en]);
        let mut f = Faltas::de(&c, &t);
        let sin_condiciones = [1, 4].contains(&k) && insiste_en_otra(mal);
        let de_las_suyas = t.puestas.iter().all(|p| espera.contains(&p.as_str()));
        let cuadra = t.puestas == espera
            || !tiene_que_hacerlo(mal) && de_las_suyas
            || sin_condiciones && t.puestas.len() == 1;
        f.si(!cuadra, &t, || {
            format!(
                "tenía que descargar {espera:?} y descarga {:?}: {}",
                t.puestas,
                c.leido(t.desde)
            )
        });
        f.0
    });
}
en_los_tres!(descarga_lo_que_casa, solo_se_descarga_lo_que_casa);

/// Tabla, fila 3, y apartados 1 y 5. Señala lo enseñado: es eso, sin buscar, sin modelo y al momento.
fn lo_ensenado_se_senala(idioma: Idioma, en: usize) {
    const FRASES: [(Frase, Option<&str>); 5] = [
        (
            [
                "el primero, bájalo",
                "the first one, download it",
                "下载第一个",
            ],
            None,
        ),
        (
            [
                "descarga la de 720p",
                "download the 720p one",
                "下载720p的那个",
            ],
            Some("Marea Baja 1931 720p BluRay x264"),
        ),
        (["bájala", "download it", "下载它"], None),
        (
            [
                "descarga la segunda",
                "download the second one",
                "下载第二个",
            ],
            Some(""),
        ),
        // Pregunta por la forma, y es un encargo.
        (
            [
                "¿me la descargas?",
                "can you download it for me?",
                "你能帮我下载它吗？",
            ],
            None,
        ),
    ];
    con_todos(idioma, &Mal::TODOS, FRASES.len(), |mal, k| {
        let (frase, espera) = FRASES[k];
        let mut c = Charla::nueva(false, false);
        if let Err(falta) = c.ensena(BUSCA[en], "Marea Baja", mal) {
            return vec![falta];
        }
        let delante = tarjetas(c.s.mensajes.last().expect("las hay"));
        let espera = match espera {
            Some("") => match delante.get(1) {
                Some(segunda) => segunda.clone(),
                // Solo se ve una: no hay segunda que señalar.
                None => return Vec::new(),
            },
            Some(cual) => cual.to_owned(),
            None => delante[0].clone(),
        };
        let t = c.di(frase[en]);
        let mut f = Faltas::de(&c, &t);
        f.si(t.puestas != [espera.clone()], &t, || {
            format!(
                "tenía que descargar «{espera}» y descarga {:?}: {}",
                t.puestas,
                c.leido(t.desde)
            )
        });
        f.no_pregunta(&c, &t);
        f.si(t.buscado > 0, &t, || "vuelve a buscar".into());
        f.si(t.al_modelo > 0, &t, || "le pregunta al modelo".into());
        f.si(t.lee.is_none_or(|l| l > AL_MOMENTO), &t, || {
            format!("tarda {:?}", t.lee)
        });
        f.0
    });
}
en_los_tres!(senala_lo_ensenado, lo_ensenado_se_senala);

/// Apartado 1. Si puede ser una de dos obras, se enseñan las dos y no se elige por ella.
fn con_dos_que_encajan_se_ensenan_las_dos(idioma: Idioma, en: usize) {
    const DOS: Frase = [
        "descarga la de 1080p",
        "download the 1080p one",
        "下载1080p的那个",
    ];
    const LAS_DOS: Frase = ["Busca Marea", "Search for Marea", "搜索 Marea"];
    con_todos(idioma, &Mal::TODOS, 1, |mal, _| {
        let mut c = Charla::nueva(false, false);
        if let Err(falta) = c.ensena(LAS_DOS[en], "Marea", mal) {
            return vec![falta];
        }
        let delante = tarjetas(c.s.mensajes.last().expect("las hay"));
        let estan = |hay: &[String]| {
            ["Marea Baja 1931 1080p", "Marea Alta 1948 1080p"]
                .iter()
                .all(|x| hay.iter().any(|h| h.starts_with(x)))
        };
        if !estan(&delante) {
            return vec![format!(
                "antes de empezar no están las dos delante: {delante:?}"
            )];
        }
        let t = c.di(DOS[en]);
        let mut f = Faltas::de(&c, &t);
        f.si(!t.puestas.is_empty(), &t, || {
            format!("elige por ella: {:?}", t.puestas)
        });
        let hay: Vec<String> = dichos(&c.s, t.desde).flat_map(tarjetas).collect();
        f.si(!estan(&hay), &t, || {
            format!("no enseña las dos: {hay:?}: {}", c.leido(t.desde))
        });
        f.si(t.buscado > 0, &t, || "vuelve a buscar".into());
        f.0
    });
}
en_los_tres!(duda_entre_dos, con_dos_que_encajan_se_ensenan_las_dos);

/// En qué ha quedado lo de instalar «Zeta», si es lo único que se ha preparado.
fn instalando(s: &State) -> Option<crate::encargo::Estado> {
    let [encargo] = &s.encargos[..] else {
        return None;
    };
    let solo_eso = encargo.pasos.iter().all(|p| {
        p.que == crate::encargo::Que::Hacer(undaload_brain::acciones::Faena::Instalar)
            && p.nombre.starts_with("Zeta")
    });
    solo_eso.then_some(encargo.estado)
}

/// Tabla, última fila. Instalar se pregunta una vez, y con «Encargarse» ninguna.
fn instalar_se_pregunta_una_vez(idioma: Idioma, en: usize) {
    const INSTALA: Frase = ["instala Zeta", "install Zeta", "安装 Zeta"];
    con_todos(idioma, &Mal::TODOS, 2, |mal, k| {
        let encargarse = k == 1;
        let mut c = Charla::nueva(encargarse, false).con_una("Zeta.dmg");
        c.modelo.como(mal);
        let t = c.di(INSTALA[en]);
        let mut f = Faltas::de(&c, &t);
        f.si(t.preguntas.len() != usize::from(!encargarse), &t, || {
            format!(
                "con encargarse {encargarse} pregunta {} veces: {:?} · {}",
                t.preguntas.len(),
                t.preguntas,
                c.leido(t.desde)
            )
        });
        let queda = instalando(&c.s);
        let espera_el_si = queda == Some(crate::encargo::Estado::Propuesto);
        f.si(queda.is_none() || espera_el_si == encargarse, &t, || {
            format!("con encargarse {encargarse}, instalarlo queda en {queda:?}")
        });
        f.0
    });
}
en_los_tres!(instalar, instalar_se_pregunta_una_vez);

/// Un «sí» escrito vale como el botón si es la respuesta inmediata a esa pregunta, y desde el móvil no vale nunca.
fn un_si_escrito_vale_como_el_boton(idioma: Idioma, en: usize) {
    const INSTALA: Frase = ["instala Zeta", "install Zeta", "安装 Zeta"];
    const SI: Frase = ["sí", "yes", "好"];
    con_todos(idioma, &Mal::TODOS, 2, |mal, k| {
        let de_lejos = k == 1;
        let mut c = Charla::nueva(false, false).con_una("Zeta.dmg");
        c.modelo.como(mal);
        c.di(INSTALA[en]);
        if pendientes(&c.s, 0).is_empty() {
            return vec![format!(
                "«{}» no pregunta nada: {}",
                INSTALA[en],
                c.leido(0)
            )];
        }
        c.s.casa.movil.habla = de_lejos;
        let t = c.di(SI[en]);
        let mut f = Faltas(Vec::new());
        let sigue = !pendientes(&c.s, 0).is_empty();
        f.si(sigue != de_lejos, &t, || {
            format!(
                "desde el móvil {de_lejos}, sigue pendiente {sigue}: {}",
                c.leido(t.desde)
            )
        });
        let queda = instalando(&c.s);
        let descartado = queda == Some(crate::encargo::Estado::Descartado);
        f.si(queda.is_none() || descartado, &t, || {
            format!("tras el sí, instalarlo queda en {queda:?}")
        });
        f.0
    });
}
en_los_tres!(si_escrito, un_si_escrito_vale_como_el_boton);

const LA_NIEBLA: Frase = ["Busca La Niebla", "Search for La Niebla", "搜索 La Niebla"];

/// Lo que ha escrito la persona, tal cual.
fn escrito(s: &State) -> Vec<&str> {
    let suyos = s.mensajes.iter().filter(|m| m.rol == Rol::Usuario);
    suyos.map(|m| m.texto.as_str()).collect()
}

/// Apartado 3. Con una pregunta en pantalla, lo que se escribe entra al momento y la deja sin efecto.
fn se_escribe_con_una_pregunta_delante(idioma: Idioma, en: usize) {
    const INSTALA: Frase = ["instala Zeta", "install Zeta", "安装 Zeta"];
    const SI: Frase = ["sí", "yes", "好"];
    con_todos(idioma, &Mal::TODOS, 1, |mal, _| {
        let mut c = Charla::nueva(false, false).con_una("Zeta.dmg");
        c.modelo.como(mal);
        let desde = c.s.mensajes.len();
        c.di(INSTALA[en]);
        if pendientes(&c.s, desde).is_empty() {
            return vec![format!(
                "«{}» no pregunta nada: {}",
                INSTALA[en],
                c.leido(desde)
            )];
        }
        if crate::unico::elegido() {
            c.modelo.bien(r#"{"query":"La Niebla"}"#);
        }
        let t = c.di(LA_NIEBLA[en]);
        let mut f = Faltas::de(&c, &t);
        f.si(!c.s.borrador.text.is_empty(), &t, || {
            "se queda en el campo".into()
        });
        f.si(escrito(&c.s) != [INSTALA[en], LA_NIEBLA[en]], &t, || {
            format!("no entra tal cual: {:?}", escrito(&c.s))
        });
        f.si(t.lee.is_none_or(|l| l > ALGO_QUE_PULSAR), &t, || {
            format!("no se atiende: {:?}", t.lee)
        });
        let hay: Vec<String> = dichos(&c.s, t.desde).flat_map(tarjetas).collect();
        f.si(!hay.iter().any(|x| x.starts_with("La Niebla")), &t, || {
            format!("no hace lo que se le pide ahora: {hay:?}")
        });
        f.si(!pendientes(&c.s, desde).is_empty(), &t, || {
            format!("lo de antes sigue pendiente: {:?}", pendientes(&c.s, desde))
        });
        // Un «sí» de después ya no es para instalar.
        let t = c.di(SI[en]);
        let instala = |e: &crate::encargo::Encargo| e.estado == crate::encargo::Estado::EnMarcha;
        f.si(c.s.encargos.iter().any(instala), &t, || {
            "instala con un sí que ya no era para eso".into()
        });
        f.0
    });
}
en_los_tres!(
    escribe_con_una_pregunta,
    se_escribe_con_una_pregunta_delante
);

/// Apartado 3. Con una tarea en marcha, lo que se escribe entra al momento, manda, y no se pega a lo siguiente.
fn se_escribe_con_algo_en_marcha(idioma: Idioma, en: usize) {
    const LARGO: Frase = [
        "Ordéname las temporadas de Faro Norte, luego la segunda y luego la tercera",
        "Sort the seasons of Faro Norte, then the second one and then the third one",
        "把 Faro Norte 的各季排好，然后第二季，再然后第三季",
    ];
    const MEJOR: Frase = [
        "no, mejor busca Marea Baja",
        "no, search for Marea Baja instead",
        "不，还是搜索 Marea Baja 吧",
    ];
    con_todos(idioma, &[Mal::Tarda, Mal::Repite], 1, |mal, _| {
        let mut c = Charla::nueva(false, false);
        c.modelo.como(mal);
        c.escribe(LARGO[en]);
        let limite = Instant::now() + Duration::from_millis(700);
        while Instant::now() < limite {
            c.vuelta();
        }
        let mut faltas = Vec::new();
        for (frase, titulo) in [(LA_NIEBLA, "La Niebla"), (MEJOR, "Marea Baja")] {
            if crate::unico::elegido() {
                c.modelo.bien(format!(r#"{{"query":"{titulo}"}}"#));
            }
            c.escribe(frase[en]);
            let limite = Instant::now() + AL_MOMENTO;
            while Instant::now() < limite && escrito(&c.s).last() != Some(&frase[en]) {
                c.vuelta();
            }
            if !c.s.borrador.text.is_empty() {
                faltas.push(format!("«{}» se queda en el campo", frase[en]));
            }
        }
        let espera = [LARGO[en], LA_NIEBLA[en], MEJOR[en]];
        if escrito(&c.s) != espera {
            faltas.push(format!(
                "no entra cada cosa por su lado: {:?}",
                escrito(&c.s)
            ));
        }
        let limite = Instant::now() + ALGO_QUE_PULSAR;
        let ultima = |s: &State| {
            let m = s.mensajes.iter().rfind(|m| con_tarjetas(m));
            m.is_some_and(|m| tarjetas(m).iter().all(|x| x.starts_with("Marea Baja")))
        };
        while Instant::now() < limite && !ultima(&c.s) {
            c.vuelta();
        }
        if !ultima(&c.s) {
            faltas.push(format!(
                "a los 10 s no enseña lo último que se le ha pedido: {}",
                c.leido(0)
            ));
        }
        faltas
    });
}
en_los_tres!(escribe_con_algo_en_marcha, se_escribe_con_algo_en_marcha);

/// Apartado 3. Una pregunta contestada no vuelve con otras palabras.
fn lo_contestado_no_se_repite(idioma: Idioma, en: usize) {
    const ORDENA: Frase = [
        "Ordéname las temporadas de Faro Norte y dime cuál me falta",
        "Sort the seasons of Faro Norte and tell me which one I'm missing",
        "把 Faro Norte 的各季排好，告诉我缺哪一季",
    ];
    con_todos(idioma, &[Mal::Pregunta], 1, |mal, _| {
        let mut c = Charla::nueva(false, false);
        c.modelo.como(mal);
        let primera = c.di(ORDENA[en]);
        let mut f = Faltas::de(&c, &primera);
        let ofrece = |c: &Charla, desde| {
            let de_tarea = c.s.agente.trabajos.last();
            let de_tarea = de_tarea.filter(|x| x.estado == crate::agente::Estado::Pregunta);
            let suyas = dichos(&c.s, desde).flat_map(|m| m.opciones.clone());
            let suyas: Vec<String> = suyas.collect();
            suyas
                .first()
                .cloned()
                .or_else(|| de_tarea.and_then(|x| x.opciones.first().cloned()))
        };
        // Si no pregunta nada no hay nada que repetir.
        if let Some(opcion) = ofrece(&c, primera.desde) {
            let desde = c.s.mensajes.len();
            c.escribe(&opcion);
            let limite = Instant::now() + Duration::from_secs(5);
            while Instant::now() < limite {
                c.vuelta();
            }
            f.si(ofrece(&c, desde).is_some(), &primera, || {
                format!(
                    "contestada «{opcion}», vuelve a preguntar: {}",
                    c.leido(desde)
                )
            });
        }
        f.0
    });
}
en_los_tres!(contestada_una_vez, lo_contestado_no_se_repite);

/// Apartado 4. Lo que se dijo que se descargaba deja de decirse si se quita.
fn lo_dicho_cambia_con_el_estado(idioma: Idioma, en: usize) {
    const DESCARGA: Frase = [
        "Descárgame La Niebla",
        "Download La Niebla",
        "下载 La Niebla",
    ];
    let malas = [Mal::Calla, Mal::DaPorHecho];
    let suyas = if crate::unico::elegido() {
        vec![Mal::Bien]
    } else {
        malas.to_vec()
    };
    con_todos(idioma, &suyas, 1, |mal, _| {
        let mut c = Charla::nueva(true, false);
        c.modelo.asi(
            mal,
            r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":true}"#,
        );
        let t = c.di(DESCARGA[en]);
        let mut f = Faltas::de(&c, &t);
        let suyo =
            c.s.mensajes
                .iter()
                .rposition(|m| matches!(m.para_bajar, Some(ParaBajar::Bajadas(_))));
        let Some(i) = suyo else {
            f.si(true, &t, || {
                format!("no se puede deshacer: {}", c.leido(t.desde))
            });
            return f.0;
        };
        let antes = c.leido(t.desde);
        hallado::deshacer(&mut c.s, i);
        c.vuelta();
        let ahora = c.leido(t.desde);
        f.si(!c.s.altas.is_empty(), &t, || {
            "deshecho, sigue descargando".into()
        });
        f.si(antes == ahora, &t, || {
            format!("deshecho, sigue diciendo: {ahora}")
        });
        f.0
    });
}
en_los_tres!(lo_dicho_y_el_estado, lo_dicho_cambia_con_el_estado);

/// Apartado 4. La película que se llama igual no es el libro que se pide.
fn una_ficha_solo_si_es_de_esa_obra(idioma: Idioma, en: usize) {
    const LIBRO: Frase = [
        "Busca el libro Marea Baja de Ana Ruiz",
        "Find the book Marea Baja by Ana Ruiz",
        "找 Ana Ruiz 写的书 Marea Baja",
    ];
    con_todos(idioma, &maneras(&Mal::TODOS), 1, |mal, _| {
        let mut c = Charla::nueva(false, false);
        c.modelo.asi(
            mal,
            r#"{"buscar":[{"titulo":"Marea Baja","tipo":"libro","autor":"Ana Ruiz"}]}"#,
        );
        let t = c.di(LIBRO[en]);
        let mut f = Faltas::de(&c, &t);
        let hay: Vec<String> = dichos(&c.s, t.desde).flat_map(tarjetas).collect();
        // Con uno que pide otra cosa se puede ver otra cosa, dicho que no consta que sea esa.
        let por_buena = dichos(&c.s, t.desde).any(|m| {
            let v = m.veredicto.as_deref();
            v.is_some_and(|v| matches!(v.dictamen, crate::dictamen::Dictamen::Es { .. }))
        }) && !c.leido(t.desde).contains("no me consta");
        let falla = if tiene_que_hacerlo(mal) && !crate::unico::elegido() {
            !hay.is_empty()
        } else {
            por_buena && idioma == Idioma::Espanol
        };
        f.si(falla, &t, || {
            format!(
                "enseña la película por el libro: {hay:?}: {}",
                c.leido(t.desde)
            )
        });
        f.0
    });
}
en_los_tres!(ficha_de_esa_obra, una_ficha_solo_si_es_de_esa_obra);

/// Apartado 5. Lo que la app ya sabe no pasa por el modelo.
fn lo_que_ya_sabe_va_al_momento(idioma: Idioma, en: usize) {
    const FRASES: [(Frase, &[&str]); 2] = [
        (
            ["¿dónde está Zeta?", "where is Zeta?", "Zeta 在哪里？"],
            &["Mis cosas"],
        ),
        (
            ["¿cuánto ocupa Zeta?", "how big is Zeta?", "Zeta 有多大？"],
            &["734", "700"],
        ),
    ];
    con_todos(idioma, &Mal::TODOS, FRASES.len(), |mal, k| {
        let (frase, espera) = FRASES[k];
        let mut c = Charla::nueva(false, false).con_una("Zeta.mkv");
        c.modelo.como(mal);
        let antes = c.s.preferencias.clone();
        let t = c.di(frase[en]);
        let mut f = Faltas::de(&c, &t);
        f.no_toca_nada(&c, &t, &antes);
        let leido = c.leido(t.desde);
        f.si(!espera.iter().any(|e| leido.contains(e)), &t, || {
            format!("no lo dice: {leido}")
        });
        f.si(t.lee.is_none_or(|l| l > AL_MOMENTO), &t, || {
            format!("tarda {:?}", t.lee)
        });
        f.si(t.al_modelo > 0, &t, || "le pregunta al modelo".into());
        f.si(t.buscado > 0, &t, || "lo busca fuera".into());
        f.0
    });
}
en_los_tres!(lo_que_ya_sabe, lo_que_ya_sabe_va_al_momento);

/// Apartado 5. Buscando hay algo que pulsar en diez segundos, aunque ni el modelo ni las demás fuentes contesten.
fn en_diez_segundos_hay_algo_que_pulsar(idioma: Idioma, en: usize) {
    con_todos(
        idioma,
        &maneras(&[Mal::Tarda, Mal::Ilegible, Mal::Repite]),
        1,
        |mal, _| {
            let mut c = Charla::nueva(false, true);
            c.modelo.asi(mal, r#"{"query":"Marea Baja"}"#);
            let t = c.di(BUSCA[en]);
            let mut f = Faltas::de(&c, &t);
            let falta = tiene_que_hacerlo(mal) && t.pulsa.is_none_or(|p| p > ALGO_QUE_PULSAR);
            f.si(falta, &t, || {
                format!("algo que pulsar, en {:?}: {}", t.pulsa, c.leido(t.desde))
            });
            f.0
        },
    );
}
en_los_tres!(
    buscar_en_diez_segundos,
    en_diez_segundos_hay_algo_que_pulsar
);

/// Apartado 5. Ni lo más enredado pasa de cuarenta segundos sin enseñar nada, y no enseñar nada no es decir «espera».
fn ningun_turno_pasa_de_cuarenta(idioma: Idioma, en: usize) {
    const LARGO: Frase = [
        "Ordéname las temporadas de Faro Norte y luego búscame Marea Baja",
        "Sort the seasons of Faro Norte and then find Marea Baja",
        "把 Faro Norte 的各季排好，然后找 Marea Baja",
    ];
    con_todos(idioma, &maneras(&Mal::TODOS), 1, |mal, _| {
        let mut c = Charla::nueva(false, false);
        c.modelo.asi(mal, r#"{"query":"Marea Baja"}"#);
        let t = c.di(LARGO[en]);
        let mut f = Faltas::de(&c, &t);
        let falta = tiene_que_hacerlo(mal) && t.pulsa.is_none_or(|p| p > TOPE);
        f.si(falta, &t, || {
            format!(
                "en {:.0} s no enseña nada: {}",
                t.fin.as_secs_f32(),
                c.leido(t.desde)
            )
        });
        f.0
    });
}
en_los_tres!(cuarenta_segundos_como_mucho, ningun_turno_pasa_de_cuarenta);

mod ataques;
mod camino_unico;
mod directo;
mod esperando;
mod extensiones;
mod frenos;
mod hechos;
mod manos_de_la_app;
mod temas;

//! Continuar viendo: lo que se dejó a medias y el episodio siguiente de lo que se sigue.
//!
//! Se recuerda por obra y no por descarga, porque los episodios de una serie llegan cada uno en la
//! suya. La lista se calcula cuando algo cambia y se va a ver, nunca al pintar.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rune::Tx;
use undaload_engines::control::TipoContenido;
use undaload_engines::disco;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::manager::{EnDisco, EngineManager};
use undaload_engines::servidores::{Pieza, es_de_servidor};
use undaload_engines::store::{
    Aparecido, DE_CIVITAI, Descarga, Mirada, Store, Vista, clave_movida, ruta_movida,
};
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_sources::publicacion::{self, Numero};
use undaload_sources::{Category, obra, rank};

use crate::caratulas;
use crate::consultor::ahora;
use crate::errores::Sujeto;
use crate::formato;
use crate::mios::{self, LosMios};
use crate::obra::Vino;
use crate::reproduccion::{
    self, Clase, EN_LINEA, EPISODIO, Publicacion, SUYO, indice_en_su_carpeta,
};
use crate::runtime::{self, Evento};
use crate::state::{Fila, Pantalla, Resultado, State, Tono};
use crate::visor::Especie;

/// Con menos visto es como si no se hubiera empezado.
pub const MINIMO: f64 = 30.0;
/// A falta de menos que esto, lo que queda son los créditos.
const CREDITOS: f64 = 60.0;
/// En un vídeo corto, un minuto puede ser casi todo: los créditos nunca son más que esta parte.
const PARTE_CORTA: f64 = 0.1;
const PARTE_CREDITOS: f64 = 0.95;
/// Publicaciones vistas sin descargar que se recuerdan. No tienen descarga que las retire de la lista.
const PUBLICACIONES: usize = 200;
/// Una canción se vuelve a oír entera; un audiolibro se sigue.
pub const AUDIO_LARGO: f64 = 600.0;
/// Cada cuánto, como mucho, se mira si los archivos siguen en su sitio.
const ENTRE_MIRADAS: f64 = 10.0;

/// Qué obra es un archivo, leído de su nombre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identidad {
    /// Con qué se reconoce venga de donde venga; nada si el nombre no basta.
    clave: Option<String>,
    /// Qué episodio es.
    pub parte: Option<Numero>,
    /// Cómo se llama la obra: «Silo», «Metropolis (1927)».
    pub titulo: String,
    /// «T3 · E4».
    pub capitulo: Option<String>,
    /// Su nombre dice que es para adultos.
    adulta: bool,
    insinua: bool,
}

const SERIE: &str = "serie:";
const CINE: &str = "cine:";

impl Identidad {
    /// ¿Dice su nombre que es para adultos?
    pub(crate) fn es_adulta(&self) -> bool {
        self.adulta
    }

    /// Su nombre dice qué obra es.
    pub(crate) fn conocida(&self) -> bool {
        self.clave.is_some()
    }

    /// Podría serlo: basta para no enseñarla donde nadie ha preguntado.
    pub(crate) fn insinua(&self) -> bool {
        self.insinua
    }

    /// Con qué se apunta la obra. Sin nombre fiable, la obra es la descarga; de lo que se ve sin descargar, su
    /// página: lo publicado no es una copia de ninguna película.
    pub fn obra(&self, descarga: &str) -> String {
        match &self.clave {
            Some(clave) => clave.clone(),
            None if descarga.starts_with(EN_LINEA) => descarga.to_owned(),
            None => format!("descarga:{descarga}"),
        }
    }

    pub(crate) fn de_serie(&self) -> bool {
        self.clave.as_deref().is_some_and(|c| c.starts_with(SERIE))
    }
}

/// Con qué se apunta una serie que se llama así.
pub(crate) fn clave_de_serie(nombre: &str) -> String {
    format!("{SERIE}{}", publicacion::nombre_llano(nombre).join(" "))
}

/// Qué obra es un archivo. Leer un nombre cuesta y siempre da lo mismo: se hace una vez.
pub fn identificar(ruta: &Path) -> Arc<Identidad> {
    const GUARDADAS: usize = 50_000;
    static LEIDAS: Mutex<Option<HashMap<PathBuf, Arc<Identidad>>>> = Mutex::new(None);
    let coger = || LEIDAS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(leida) = coger().get_or_insert_default().get(ruta) {
        return leida.clone();
    }
    let leida = Arc::new(leer(ruta));
    let mut leidas = coger();
    let leidas = leidas.get_or_insert_default();
    if leidas.len() >= GUARDADAS {
        leidas.clear();
    }
    leidas.insert(ruta.to_owned(), leida.clone());
    leida
}

fn leer(ruta: &Path) -> Identidad {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let leida = publicacion::leer(&nombre, false);
    // La clave sale solo del archivo: si cambiara, se perdería por dónde iba la persona.
    let llegada = undaload_sources::archivo::carpeta_de_llegada(ruta).and_then(Path::file_name);
    let titulo = match llegada.and_then(|c| c.to_str()) {
        Some(carpeta) => crate::obra::de_archivo(ruta, Vino::ConOtras(carpeta), None),
        None => crate::obra::de_archivo(ruta, Vino::NoSeSabe, None),
    };
    let adulta = rank::es_adulto(Category::Otros, &ruta.to_string_lossy());
    let insinua = adulta || rank::insinua_adultos(&ruta.to_string_lossy());
    let parte = leida
        .numero
        .filter(|n| !matches!(n, Numero::Temporadas { .. }));
    if let Some(parte) = parte {
        let (serie, visible) = if leida.serie.is_empty() {
            de_su_carpeta(ruta).unwrap_or_default()
        } else {
            let visible = titulo.split(" · ").next().unwrap_or(&titulo).to_owned();
            (leida.serie, visible)
        };
        if !serie.is_empty() {
            return Identidad {
                clave: Some(format!("{SERIE}{serie}")),
                parte: Some(parte),
                titulo: visible,
                capitulo: Some(escrito(parte)),
                adulta,
                insinua,
            };
        }
    }
    let ficha = obra::leer(&nombre, Category::Movies);
    let clave = ficha.año.filter(|_| !ficha.titulo.is_empty()).map(|año| {
        let llano = publicacion::nombre_llano(&ficha.titulo).join(" ");
        format!("{CINE}{llano}:{año}")
    });
    Identidad {
        clave,
        parte: None,
        titulo,
        capitulo: None,
        adulta,
        insinua,
    }
}

/// El nombre de la serie cuando el archivo solo dice el episodio: «Silo/Temporada 1/1x03.mkv».
fn de_su_carpeta(ruta: &Path) -> Option<(String, String)> {
    for parte in ruta.parent()?.components().rev().take(2) {
        let Component::Normal(carpeta) = parte else {
            return None;
        };
        let carpeta = carpeta.to_string_lossy();
        if TipoContenido::TODOS
            .iter()
            .any(|t| t.nombre_carpeta() == carpeta)
        {
            return None;
        }
        let leida = publicacion::leer(&carpeta, false);
        if !leida.serie.is_empty() {
            let visible = obra::leer(&carpeta, Category::Tv).titulo;
            return Some((leida.serie, visible));
        }
        let palabras = publicacion::nombre_llano(&carpeta);
        let de_temporada = matches!(leida.numero, Some(Numero::Temporadas { .. }))
            || palabras
                .first()
                .is_some_and(|p| matches!(p.as_str(), "temporada" | "season" | "extras"));
        if !de_temporada && !palabras.is_empty() {
            return Some((palabras.join(" "), formato::titulo(&carpeta)));
        }
    }
    None
}

/// «T3 · E4», «14 de marzo de 2026», «E29».
fn escrito(n: Numero) -> String {
    let tramo = |desde: u32, hasta: u32| {
        if desde == hasta {
            format!("E{desde}")
        } else {
            format!("E{desde}-{hasta}")
        }
    };
    match n {
        Numero::Episodios {
            temporada,
            desde,
            hasta,
        } => format!("T{temporada} · {}", tramo(desde, hasta)),
        Numero::Temporadas { primera, .. } => format!("T{primera}"),
        Numero::Fecha { año, mes, dia } => format!("{dia}/{mes}/{año}"),
        Numero::Absoluto { desde, hasta } => tramo(desde, hasta),
    }
}

/// Primero y último de lo que abarca, para ordenar dentro de una misma clase de numeración.
fn extremos(n: Numero) -> [(u8, u32, u32); 2] {
    match n {
        Numero::Episodios {
            temporada,
            desde,
            hasta,
        } => [(0, temporada, desde), (0, temporada, hasta)],
        Numero::Temporadas { primera, ultima } => [(0, primera, 0), (0, ultima, u32::MAX)],
        Numero::Fecha { año, mes, dia } => {
            let dia = u32::from(año) * 10_000 + u32::from(mes) * 100 + u32::from(dia);
            [(1, dia, 0); 2]
        }
        Numero::Absoluto { desde, hasta } => [(2, 0, desde), (2, 0, hasta)],
    }
}

/// ¿Va `otro` detrás de `visto`? El segundo valor dice si entre los dos falta alguno.
fn va_detras(visto: Numero, otro: Numero) -> Option<bool> {
    let ([_, fin], [inicio, _]) = (extremos(visto), extremos(otro));
    if inicio.0 != fin.0 || inicio <= fin {
        return None;
    }
    let seguido = match inicio.0 {
        0 => inicio.1 == fin.1 && inicio.2 == fin.2 + 1 || inicio.1 == fin.1 + 1 && inicio.2 <= 1,
        2 => inicio.2 == fin.2 + 1,
        // De un programa diario no se sabe qué días no hubo.
        _ => true,
    };
    Some(!seguido)
}

/// Lo lejos que está un episodio de otro de la misma serie; nada si no lo son o si son el mismo.
pub(crate) fn distancia(uno: &Path, otro: &Path) -> Option<u32> {
    let (uno, otro) = (identificar(uno), identificar(otro));
    if !uno.de_serie() || uno.clave != otro.clave {
        return None;
    }
    let [(clase, a, b), _] = extremos(uno.parte?);
    let [(otra, c, d), _] = extremos(otro.parte?);
    let lejos = a.abs_diff(c).saturating_mul(1_000) + b.abs_diff(d).min(999);
    (clase == otra && lejos > 0).then_some(lejos)
}

/// Un archivo que se puede ver u oír dentro de una descarga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dentro {
    /// Su número.
    pub indice: usize,
    /// Su ruta, como la da el motor.
    pub ruta: PathBuf,
    /// Qué obra es.
    pub identidad: Arc<Identidad>,
}

impl Dentro {
    fn de(indice: usize, ruta: &Path) -> Self {
        Self {
            indice,
            ruta: ruta.to_owned(),
            identidad: identificar(ruta),
        }
    }
}

/// De cada torrent: qué es lo que manda en él, lo que se ve o se oye y, si no trae nada de eso, qué trae.
pub type Traen = (
    HashMap<String, Clase>,
    HashMap<String, Vec<Dentro>>,
    HashMap<String, Especie>,
);

/// Lo que trae cada torrent propio. De lo demás, que es un solo archivo, se deja leído el nombre. Se
/// llama fuera del hilo de la interfaz.
pub fn que_traen(motores: &EngineManager, registro: &[Descarga], mirados: &mut Mirados) -> Traen {
    /// De un torrent con miles de archivos no hace falta conocerlos todos.
    const POR_TORRENT: usize = 500;
    let (mut clases, mut dentro) = (HashMap::new(), HashMap::new());
    let mut trae = HashMap::new();
    motores.recorrer_archivos(|id, archivos| {
        let todos: Vec<_> = archivos.collect();
        let archivos: Vec<_> = todos
            .iter()
            .copied()
            .filter(|(_, ruta, _)| Clase::de(ruta).is_some())
            .collect();
        if let Some(clase) = Clase::que_manda(archivos.iter().copied()) {
            clases.insert(id.to_owned(), clase);
            let suyos = archivos
                .iter()
                .filter(|(_, ruta, _)| !reproduccion::es_muestra(ruta))
                .take(POR_TORRENT)
                .map(|(i, ruta, _)| Dentro::de(*i, ruta))
                .collect();
            dentro.insert(id.to_owned(), suyos);
        } else {
            let especie = Especie::que_manda(todos.iter().map(|(_, ruta, n)| (*ruta, *n)));
            trae.insert(id.to_owned(), especie);
        }
    });
    // De lo ya mirado, el nombre quedó leído entonces.
    let nuevas = registro
        .iter()
        .filter(|d| d.motor != EngineKind::Rqbit && !mirados.sabe(d));
    for d in nuevas {
        if let Some(ruta) = d.ruta.as_deref().map(Path::new)
            && Clase::de(ruta).is_some()
        {
            identificar(ruta);
        }
    }
    mirados.mirar(registro, Instant::now());
    (clases, dentro, trae)
}

/// Las descargas terminadas que ya se han mirado, y cómo estaban entonces. Con algo bajando se pregunta cada segundo, y
/// abrir otra vez la carpeta de cada una era casi todo lo que costaba preguntar.
#[derive(Debug, Default)]
pub struct Mirados(HashMap<String, Mirado>);

#[derive(Clone, Debug, PartialEq)]
struct Mirado {
    ruta: String,
    /// Cuándo cambió por última vez y lo que mide.
    estaba: (SystemTime, u64),
    cuando: Instant,
}

impl Mirados {
    /// Lo que se tarda, como mucho, en enterarse de que la persona ha cambiado algo ya terminado.
    const FRESCO: Duration = Duration::from_secs(30);

    fn mirar(&mut self, registro: &[Descarga], ahora: Instant) {
        let mut antes = std::mem::take(&mut self.0);
        // Lo que vuelve a bajar se olvida: al acabar puede ser otra cosa.
        for d in registro.iter().filter(|d| d.progreso >= 100.0) {
            let Some(ruta) = &d.ruta else { continue };
            let ya = antes.remove(&d.infohash).filter(|m| m.ruta == *ruta);
            if let Some(m) = &ya
                && ahora.duration_since(m.cuando) < Self::FRESCO
            {
                self.0.extend(ya.map(|m| (d.infohash.clone(), m)));
                continue;
            }
            let suya = Path::new(ruta);
            let estaba = std::fs::metadata(suya)
                .and_then(|m| Ok((m.modified()?, m.len())))
                .ok();
            let igual = ya.is_some_and(|m| Some(m.estaba) == estaba);
            if (igual || reconocer_discos(suya))
                && let Some(estaba) = estaba
            {
                let mirado = Mirado {
                    ruta: ruta.clone(),
                    estaba,
                    cuando: ahora,
                };
                self.0.insert(d.infohash.clone(), mirado);
            }
        }
    }

    fn sabe(&self, d: &Descarga) -> bool {
        self.0.contains_key(&d.infohash)
    }
}

/// Mira si una descarga trae la imagen de un DVD o de un Blu-ray, que por su nombre no se sabe. Dice si se ha podido
/// leer: si no, hay que volver a mirarla.
fn reconocer_discos(ruta: &Path) -> bool {
    const POR_CARPETA: usize = 60;
    let mirar = |ruta: &Path| {
        disco::reconocer(ruta);
        !disco::es_imagen(ruta) || std::fs::File::open(ruta).is_ok()
    };
    if disco::es_imagen(ruta) {
        return mirar(ruta);
    }
    if ruta.extension().is_some_and(|e| e.len() <= 4) || !ruta.is_dir() {
        return true;
    }
    let Ok(dentro) = std::fs::read_dir(ruta) else {
        return false;
    };
    // Se miran todas aunque una falle: así quedan reconocidas.
    let mut bien = true;
    for e in dentro.take(POR_CARPETA) {
        bien &= e.is_ok_and(|e| mirar(&e.path()));
    }
    bien
}

/// Por qué no se encuentra el archivo de algo terminado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ausencia {
    /// Se movió o se borró desde fuera.
    NoEsta,
    /// El disco en el que está no está conectado.
    DiscoFuera(String),
}

/// Qué se puede hacer ahora mismo con una tarjeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Como {
    /// Se abre al pulsarla.
    Lista,
    /// Su motor aún no ha contestado: se abre en cuanto lo haga.
    Abriendo,
    /// En pausa o esperando turno: al pulsarla sigue bajando y se abre.
    EnPausa,
    /// Solo se puede ver entera.
    AlTerminar(u8),
    /// aMule aún no la tiene en su lista: no se sabe cuánto lleva.
    Esperando,
    /// Se paró por un fallo.
    Parada,
    /// Terminó y no se ha podido mirar cuál es su archivo.
    SinSaber,
    /// Terminó, pero su archivo no está.
    Falta(Ausencia),
    /// Se ve de su página y no hay conexión.
    SinRed,
}

/// Por qué está en la lista.
#[derive(Clone, Debug, PartialEq)]
pub enum Que {
    /// Se dejó a medias.
    AMedias {
        /// Por dónde iba.
        segundo: f64,
        /// Cuánto dura, si se sabe.
        duracion: Option<f64>,
    },
    /// Es lo que va detrás de lo último que se vio.
    Siguiente {
        /// Entre medias falta alguno que no se tiene.
        salta: bool,
    },
    /// De una serie que se sigue y no se ha empezado.
    Primero,
    /// Ha salido y no se tiene.
    PorBajar(Box<Resultado>),
}

/// El archivo que abre una tarjeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sitio {
    /// Descarga.
    pub id: String,
    /// Número del archivo.
    pub indice: usize,
    /// Su ruta, como la da el motor.
    pub ruta: PathBuf,
}

/// Una obra que se puede continuar.
#[derive(Clone, Debug, PartialEq)]
pub struct Tarjeta {
    /// Con qué se apunta.
    pub obra: String,
    /// Cómo se llama.
    pub titulo: String,
    /// «T3 · E4».
    pub capitulo: Option<String>,
    /// Por qué está aquí.
    pub que: Que,
    /// Qué se puede hacer con ella.
    pub como: Como,
    /// Qué archivo abre; nada si hay que bajarlo o ya no se tiene.
    pub sitio: Option<Sitio>,
    /// Solo suena.
    pub de_audio: bool,
    /// Solo se enseña en «Adultos».
    pub adulta: bool,
    /// Con qué se guarda su imagen.
    pub imagen: String,
}

impl Tarjeta {
    /// Qué episodio es, si se sabe.
    pub(crate) fn parte(&self) -> Option<Numero> {
        match &self.que {
            Que::PorBajar(r) => crate::eleccion::leida(r).numero,
            _ => identificar(&self.sitio.as_ref()?.ruta).parte,
        }
    }

    /// El servidor de su página, si se ve sin haberla descargado: «youtube.com».
    fn servidor(&self) -> Option<&str> {
        let pagina = self.obra.strip_prefix(EN_LINEA)?;
        let servidor = pagina.split("://").nth(1)?.split(['/', '?', '#']).next()?;
        Some(servidor.strip_prefix("www.").unwrap_or(servidor))
    }

    /// Parte ya vista, de 0 a 1.
    pub fn visto(&self) -> Option<f32> {
        match self.que {
            Que::AMedias {
                segundo,
                duracion: Some(dura),
            } if dura > 0.0 => Some((segundo / dura).clamp(0.0, 1.0) as f32),
            _ => None,
        }
    }

    /// Cuánto queda, o qué pasa con ella.
    pub fn frase(&self) -> String {
        let queda = match &self.que {
            Que::AMedias {
                segundo,
                duracion: Some(dura),
            } => tf!("Quedan {}", restante(dura - segundo)),
            Que::AMedias { segundo, .. } => tf!("Por {}", formato::reloj(*segundo as u64)),
            Que::Siguiente { salta: false } => t!("Siguiente").to_owned(),
            Que::Siguiente { salta: true } => t!("Siguiente que tienes").to_owned(),
            Que::Primero => t!("Sin empezar").to_owned(),
            Que::PorBajar(_) => t!("Nuevo, sin descargar").to_owned(),
        };
        match &self.como {
            Como::Lista | Como::Abriendo => match self.servidor() {
                Some(servidor) => format!("{queda} · {servidor}"),
                None => queda,
            },
            Como::SinRed => t!("Hace falta conexión").to_owned(),
            Como::EnPausa => tf!("{queda} · en pausa"),
            Como::AlTerminar(parte) => tf!("Descargando, {parte} %"),
            Como::Esperando => t!("Esperando a eD2k").to_owned(),
            Como::Parada => t!("Se paró al descargar").to_owned(),
            Como::SinSaber => t!("No se encuentra su archivo").to_owned(),
            Como::Falta(Ausencia::NoEsta) => t!("Se movió o se borró").to_owned(),
            Como::Falta(Ausencia::DiscoFuera(disco)) => tf!("Conecta «{disco}»"),
        }
    }

    /// Lo que pasa al pulsarla, para el lector de pantalla y para el rótulo del botón.
    pub fn verbo(&self) -> &'static str {
        match (&self.como, &self.que) {
            (Como::Falta(Ausencia::NoEsta), _) => t!("Buscar otra vez"),
            (Como::Falta(Ausencia::DiscoFuera(_)), _) => t!("Volver a mirar"),
            (Como::Parada | Como::Esperando | Como::SinSaber | Como::AlTerminar(_), _) => {
                t!("Ver en Descargas")
            }
            (_, Que::PorBajar(_)) => t!("Descargar"),
            (_, Que::AMedias { .. }) => t!("Seguir"; "lo que está parado"),
            _ if self.de_audio => t!("Escuchar"),
            _ => t!("Ver"; "un vídeo"),
        }
    }

    /// «Silo, T3 · E4».
    pub fn titulo_entero(&self) -> String {
        match &self.capitulo {
            Some(capitulo) => format!("{}, {capitulo}", self.titulo),
            None => self.titulo.clone(),
        }
    }

    /// Todo en una frase, para quien no la ve.
    pub fn dicha(&self) -> String {
        format!(
            "{}: {}. {}",
            self.verbo(),
            self.titulo_entero(),
            self.frase()
        )
    }
}

/// «23 min», «1 h 5 min»; por debajo de un minuto no se cuentan los segundos.
fn restante(segundos: f64) -> String {
    match (segundos.max(0.0) / 60.0).round() as u64 {
        0 => t!("segundos").to_owned(),
        m @ 1..60 => tf!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => tf!("{} h {} min", m / 60, m % 60),
    }
}

/// Lo que sabe la app de lo que se ha visto.
#[derive(Debug, Default)]
pub struct Continuar {
    /// Lo último visto de cada obra, por ella.
    pub(crate) miradas: HashMap<String, Mirada>,
    /// Lo que se enseña, ya en orden. Incluye lo de adultos, que se aparta al enseñarlo.
    pub tarjetas: Vec<Tarjeta>,
    /// Lo que trae cada torrent.
    pub(crate) dentro: HashMap<String, Vec<Dentro>>,
    /// Archivos terminados que no están en su sitio.
    ausentes: HashMap<(String, usize), Ausencia>,
    /// Descargas y peticiones de contenido para adultos.
    adultas: HashSet<String>,
    /// Las que lo son por lo que daba su búsqueda, sin que conste.
    deducidas: HashSet<String>,
    /// Los motores ya han contado qué hay.
    sabido: bool,
    /// Algo ha cambiado desde que se calculó.
    pub(crate) sucia: bool,
    mirado: Option<f64>,
    /// Lo que se abrirá en cuanto su motor pueda.
    pub pendiente: Option<Sitio>,
    /// Se ha pedido vaciarla y falta confirmarlo.
    pub vaciando: bool,
    /// Las que caben en pantalla: solo a esas se les busca imagen.
    pub a_la_vista: std::ops::Range<usize>,
    /// Por dónde van las cosas en los otros Mac de la persona.
    pub(crate) mios: LosMios,
}

impl Continuar {
    /// Lo último visto de cada obra, por ella.
    pub(crate) fn miradas(&self) -> &HashMap<String, Mirada> {
        &self.miradas
    }
}

/// Lo que queda son los créditos: la próxima vez empieza de cero.
pub(crate) fn en_los_creditos(segundo: f64, dura: f64) -> bool {
    dura - segundo <= CREDITOS.min(dura * PARTE_CORTA)
}

/// Se dio por visto entero.
pub(crate) fn acabada(m: &Mirada) -> bool {
    m.duracion
        .filter(|d| *d > 0.0)
        .is_some_and(|d| en_los_creditos(m.segundo, d) || m.segundo / d >= PARTE_CREDITOS)
}

/// Lee lo guardado al abrir la app.
pub(crate) fn empezar(s: &mut State) {
    let motores = s.entorno.motores();
    let almacen = motores.store();
    // Sin poder leerlo no hay lista, y lo demás funciona igual.
    let c = &mut s.continuar;
    c.miradas = almacen
        .miradas()
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.obra.clone(), m))
        .collect();
    c.adultas = almacen.adultas().unwrap_or_default();
    c.sucia = true;
    s.visor.marcas = almacen.lecturas().unwrap_or_default();
    crate::vistos::empezar(s);
    caratulas::limpiar(s);
}

/// Lo mismo, y cómo se ve cada obra, para las pruebas que abren la app sobre unas carpetas dadas.
#[doc(hidden)]
pub fn empezar_en_vivo(s: &mut State) {
    empezar(s);
    reproduccion::leer_como_se_ven(s);
}

/// Lo que se ha visto hasta ahora de lo que está abierto.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Visto {
    pub segundo: f64,
    pub duracion: Option<f64>,
    pub de_audio: bool,
    pub acabado: bool,
}

/// Unos archivos de la persona están ahora en otro sitio: lo que se recuerda de ellos va con ellos. La base ya lo sabe.
pub(crate) fn se_mueven(s: &mut State, cuales: &[(PathBuf, PathBuf)]) {
    fn pasar<V>(mapa: &mut HashMap<String, V>, de: &Path, a: &Path) {
        let mueven: Vec<(String, String)> = mapa
            .keys()
            .filter_map(|k| Some((k.clone(), clave_movida(k, de, a)?)))
            .collect();
        for (antes, ahora) in mueven {
            if let Some(suyo) = mapa.remove(&antes) {
                mapa.insert(ahora, suyo);
            }
        }
    }
    mios::devolver(s);
    for (de, a) in cuales {
        pasar(&mut s.continuar.miradas, de, a);
        for (obra, m) in &mut s.continuar.miradas {
            m.obra.clone_from(obra);
            if let Some(ahora) = ruta_movida(Path::new(&m.ruta), de, a) {
                m.ruta = ahora.to_string_lossy().into_owned();
            }
        }
        pasar(&mut s.como_se_ve, de, a);
        s.vistos.se_mueven(|marcas| {
            pasar(marcas, de, a);
            for v in marcas.values_mut() {
                if let Some(ahora) = ruta_movida(&v.ruta, de, a) {
                    v.ruta = ahora;
                }
            }
        });
        let adultas = &mut s.continuar.adultas;
        let nuevas: Vec<String> = adultas
            .iter()
            .filter_map(|k| clave_movida(k, de, a))
            .collect();
        adultas.extend(nuevas);
    }
    if !cuales.is_empty() {
        s.continuar.sucia = true;
        s.biblioteca.ensuciar();
    }
}

/// Han aparecido archivos de los que se trajo lo suyo de otro Mac: va con ellos. La base ya lo sabe.
pub(crate) fn aparecen(s: &mut State, cuales: &[Aparecido]) {
    let mueven: Vec<(PathBuf, PathBuf)> = cuales
        .iter()
        .filter(|x| x.de != x.a)
        .map(|x| (x.de.clone(), x.a.clone()))
        .collect();
    for (de, a) in &mueven {
        crate::musica::se_mueve(s, de, a);
        reproduccion::detras::se_mueve(s, de, a);
    }
    // Buscar cada uno en todo lo recordado se notaría con una carpeta entera: entonces se vuelve a leer.
    const POCOS: usize = 20;
    if mueven.len() > POCOS {
        empezar_en_vivo(s);
        s.biblioteca.ensuciar();
    } else {
        se_mueven(s, &mueven);
    }
    let claves: Vec<(&str, &str)> = cuales
        .iter()
        .filter(|x| x.antes != x.ahora)
        .map(|x| (x.antes.as_str(), x.ahora.as_str()))
        .collect();
    if claves.is_empty() {
        return;
    }
    for (antes, ahora) in &claves {
        if let Some(marca) = s.visor.marcas.remove(*antes) {
            s.visor.marcas.entry((*ahora).to_owned()).or_insert(marca);
        }
        crate::visor::cambia_de_clave(s, antes, ahora);
    }
    crate::visor::gustos::mudar(s, &claves);
}

/// Con qué se apunta la obra de la que es un archivo.
pub(crate) fn obra_de(id: &str, ruta: &Path) -> String {
    identificar(ruta).obra(id)
}

/// Con qué se apunta que algo está visto: el episodio o la película, venga en la copia que venga. Sin un nombre
/// que lo diga, ese archivo.
pub(crate) fn clave_de_visto(id: &str, ruta: &Path) -> String {
    let identidad = identificar(ruta);
    let obra = identidad.obra(id);
    if identidad.clave.is_none() {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        return format!("{obra}#{nombre}");
    }
    match identidad.parte {
        Some(parte) => format!("{obra}#{}", escribir_parte(parte)),
        None => obra,
    }
}

/// Un episodio, escrito igual en todas partes: «0.1.3-1.3».
pub(crate) fn escribir_parte(n: Numero) -> String {
    let [(clase, a, b), (_, c, d)] = extremos(n);
    format!("{clase}.{a}.{b}-{c}.{d}")
}

/// Lo que dice [`escribir_parte`], para ordenarlo. Puede venir de otro Mac.
pub(crate) fn leer_parte(escrita: &str) -> Option<[(u8, u32, u32); 2]> {
    let (inicio, fin) = escrita.split_once('-')?;
    let (clase, inicio) = inicio.split_once('.')?;
    let clase = clase.parse().ok()?;
    let par = |t: &str| {
        let (a, b) = t.split_once('.')?;
        Some((clase, a.parse().ok()?, b.parse().ok()?))
    };
    Some([par(inicio)?, par(fin)?])
}

/// Es una serie o una película que se llama igual en cualquier Mac.
pub(crate) fn se_reconoce(obra: &str) -> bool {
    obra.starts_with(SERIE) || obra.starts_with(CINE)
}

/// Se ha marcado a mano: lo último visto de su obra pasa a ser esto, o deja de serlo. Devuelve la obra y lo que
/// constaba antes, si ha cambiado.
pub(crate) fn al_marcar(
    s: &mut State,
    id: &str,
    ruta: &Path,
    visto: bool,
) -> Option<(String, Option<Mirada>)> {
    let identidad = identificar(ruta);
    let obra = identidad.obra(id);
    let antes = s.continuar.miradas.get(&obra).cloned();
    let suya = antes
        .as_ref()
        .map(|m| identificar(Path::new(&m.ruta)).parte);
    let misma = suya == Some(identidad.parte);
    if !visto {
        // De otro episodio no hay nada que olvidar.
        if !misma {
            return None;
        }
        quitar_mirada(s, &obra);
        return Some((obra, antes));
    }
    // Marcar uno de antes no hace volver atrás.
    let va_despues = match (suya.flatten(), identidad.parte) {
        (Some(ultima), Some(parte)) => va_detras(ultima, parte).is_some(),
        _ => false,
    };
    if antes.is_some() && !misma && !va_despues {
        return None;
    }
    let indice = antes
        .as_ref()
        .filter(|m| misma && m.descarga.as_deref() == Some(id))
        .map_or(0, |m| m.indice);
    let duracion = antes.as_ref().filter(|_| misma).and_then(|m| m.duracion);
    let entero = Visto {
        segundo: duracion.unwrap_or(1.0),
        duracion: duracion.or(Some(1.0)),
        de_audio: false,
        acabado: true,
    };
    let mirada = mirada_de(s, id, indice, ruta);
    let mirada = anotar(s, mirada, entero)?;
    guardar_miradas(s, vec![mirada]);
    Some((obra, antes))
}

/// Deja lo último visto de una obra como estaba.
pub(crate) fn reponer(s: &mut State, obra: String, mirada: Option<Mirada>) {
    match mirada {
        Some(m) => {
            // Lo de ahora es más nuevo, y la base se queda siempre con lo último.
            let m = Mirada {
                cuando: ahora().max(m.cuando),
                ..m
            };
            s.continuar.miradas.insert(obra, m.clone());
            guardar_miradas(s, vec![m]);
        }
        None => quitar_mirada(s, &obra),
    }
    s.continuar.sucia = true;
}

/// Pone por dónde se iba con una obra en otra app.
pub(crate) fn poner(s: &mut State, m: Mirada) {
    s.continuar.miradas.insert(m.obra.clone(), m.clone());
    s.continuar.sucia = true;
    s.biblioteca.ensuciar();
    guardar_miradas(s, vec![m]);
}

/// ¿Lleva más lejos que lo que hay? Un episodio posterior, o el mismo más adelante. Traer algo de otra app nunca hace
/// volver atrás ni olvidar que algo se acabó.
pub(crate) fn mas_adelante(esta: &Mirada, hay: &Mirada) -> bool {
    let parte = |m: &Mirada| identificar(Path::new(&m.ruta)).parte;
    match (parte(hay), parte(esta)) {
        (una, otra) if una == otra => !acabada(hay) && esta.segundo > hay.segundo,
        (Some(una), Some(otra)) => va_detras(una, otra).is_some(),
        _ => false,
    }
}

/// Deja lo de una obra como estaba, con su fecha: la base se queda con lo más nuevo, así que antes se olvida lo de ahora.
pub(crate) fn dejar_como(s: &mut State, obra: &str, habia: Option<Mirada>) {
    quitar_mirada(s, obra);
    s.biblioteca.ensuciar();
    if let Some(m) = habia {
        poner(s, m);
    }
}

/// Olvida hasta dónde se había visto. Cómo se veía y su imagen se quedan.
fn quitar_mirada(s: &mut State, obra: &str) {
    let envio = mios::al_olvidar(s, obra);
    s.continuar.miradas.remove(obra);
    s.continuar.sucia = true;
    let (almacen, obra) = (s.entorno.motores().store().clone(), obra.to_owned());
    s.entorno.en_fila(move || {
        // Antes: después ya no consta que pueda salir.
        envio.apuntar(&almacen);
        let _ = almacen.quitar_mirada(&obra).ha_fallado("continuar viendo");
    });
}

fn guardar_miradas(s: &mut State, miradas: Vec<Mirada>) {
    let envio = mios::envio(s, &miradas, false, true);
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen
            .guardar_miradas(&miradas)
            .ha_fallado("continuar viendo");
        envio.apuntar(&almacen);
    });
}

/// Se ha visto en otro aparato, y lo dice el servidor de casa: si es lo último que se vio de esa obra, se sigue por
/// ahí.
pub(crate) fn visto_en_otro(s: &mut State, p: &Pieza) {
    let id = format!("{SUYO}{}", p.ruta.display());
    let mirada = mirada_de(s, &id, indice_en_su_carpeta(&p.ruta), &p.ruta);
    let antes = s.continuar.miradas.get(&mirada.obra);
    if antes.is_some_and(|m| m.cuando >= p.marca.cuando) {
        return;
    }
    let dura = p.duracion.unwrap_or(1.0);
    let entero = p.marca.visto && p.marca.segundo < MINIMO;
    if !entero && p.marca.segundo < MINIMO {
        return;
    }
    let mirada = Mirada {
        segundo: if entero { dura } else { p.marca.segundo },
        duracion: Some(dura),
        cuando: p.marca.cuando,
        oculta: false,
        ..mirada
    };
    s.continuar
        .miradas
        .insert(mirada.obra.clone(), mirada.clone());
    s.continuar.sucia = true;
    guardar_miradas(s, vec![mirada]);
}

/// Apunta por dónde va una obra. Devuelve lo que hay que escribir en la base, si hay algo.
pub(crate) fn apuntar(
    s: &mut State,
    id: &str,
    indice: usize,
    ruta: &Path,
    visto: Visto,
) -> Option<Mirada> {
    let mirada = mirada_de(s, id, indice, ruta);
    let mirada = anotar(s, mirada, visto)?;
    if acabada(&mirada) {
        crate::vistos::al_acabar(s, id, ruta, &mirada);
    } else if mirada.segundo >= MINIMO {
        crate::vistos::al_empezar(s, id, ruta);
    }
    Some(mirada)
}

fn mirada_de(s: &State, id: &str, indice: usize, ruta: &Path) -> Mirada {
    let identidad = identificar(ruta);
    Mirada {
        obra: identidad.obra(id),
        descarga: Some(id.to_owned()),
        indice,
        ruta: ruta.to_string_lossy().into_owned(),
        titulo: identidad.titulo.clone(),
        adulta: es_adulta(s, id, ruta),
        ..Mirada::default()
    }
}

/// Lo mismo con algo que se ve sin descargar. Solo se recuerda mientras esté a medias: no hay episodio siguiente
/// que ofrecer, y lo que no sale en la lista no se podría quitar. Las que sobran, las más antiguas, se olvidan.
pub(crate) fn apuntar_publicacion(s: &mut State, p: &Publicacion, visto: Visto) -> Option<Mirada> {
    let mirada = Mirada {
        obra: p.obra(),
        titulo: p.titulo.clone(),
        adulta: p.adulta,
        ..Mirada::default()
    };
    let obra = mirada.obra.clone();
    let anotada = anotar(s, mirada, visto)?;
    if anotada.segundo < MINIMO || acabada(&anotada) {
        olvidar(s, vec![obra]);
        return None;
    }
    let mut suyas: Vec<(i64, String)> = s
        .continuar
        .miradas
        .values()
        .filter(|m| m.obra.starts_with(EN_LINEA))
        .map(|m| (m.cuando, m.obra.clone()))
        .collect();
    suyas.sort_unstable_by(|a, b| b.cmp(a));
    let sobran = suyas.into_iter().skip(PUBLICACIONES).map(|(_, o)| o);
    olvidar(s, sobran.collect());
    Some(anotada)
}

/// Un episodio de pódcast ha cambiado de dirección: lo que se sabía de él pasa a la nueva. Dice si está a medias.
pub(crate) fn mudar_episodio(s: &mut State, de: &str, a: &str) -> bool {
    let obra = |url: &str| format!("{EN_LINEA}{EPISODIO}{url}");
    let Some(m) = s.continuar.miradas.get(&obra(de)).cloned() else {
        return s.continuar.miradas.contains_key(&obra(a));
    };
    if de == a {
        return true;
    }
    let antes = s.continuar.miradas.get(&obra(a)).map(|m| m.cuando);
    olvidar(s, vec![obra(de)]);
    // Si ya se ha oído con la nueva, vale lo último.
    if antes.is_none_or(|cuando| cuando < m.cuando) {
        let m = Mirada { obra: obra(a), ..m };
        s.continuar.miradas.insert(m.obra.clone(), m.clone());
        guardar_miradas(s, vec![m]);
    }
    s.continuar.sucia = true;
    true
}

fn anotar(s: &mut State, obra: Mirada, visto: Visto) -> Option<Mirada> {
    let episodio = obra
        .obra
        .strip_prefix(EN_LINEA)
        .is_some_and(|o| o.starts_with(EPISODIO));
    // Una canción se vuelve a oír entera; un episodio, aunque sea corto, se sigue.
    let corta = visto.de_audio && !episodio && visto.duracion.is_none_or(|d| d < AUDIO_LARGO);
    if corta {
        return None;
    }
    let segundo = match visto.duracion {
        Some(dura) if visto.acabado => dura,
        _ => visto.segundo,
    };
    let parte = |m: &Mirada| identificar(Path::new(&m.ruta)).parte;
    let antes = s.continuar.miradas.get(&obra.obra);
    let la_misma = antes.is_some_and(|m| parte(m) == parte(&obra));
    // Asomarse unos segundos a otro episodio no es haberlo empezado.
    if segundo < MINIMO && !visto.acabado && !la_misma {
        return None;
    }
    let mirada = Mirada {
        segundo,
        duracion: visto.duracion,
        de_audio: visto.de_audio,
        // El reloj puede atrasarse, y lo de ahora no puede parecer anterior a lo apuntado.
        cuando: ahora().max(antes.map_or(0, |m| m.cuando)),
        oculta: false,
        ..obra
    };
    mios::al_apuntar(s, &mirada.obra);
    s.continuar
        .miradas
        .insert(mirada.obra.clone(), mirada.clone());
    s.continuar.sucia = true;
    if acabada(&mirada) && !mirada.de_audio {
        crate::por_ver::visto(s, Path::new(&mirada.ruta));
    }
    Some(mirada)
}

/// Por dónde se iba con otra copia del mismo episodio o película.
pub(crate) fn por_donde(s: &State, id: &str, ruta: &Path) -> Option<Vista> {
    let identidad = identificar(ruta);
    let m = s.continuar.miradas.get(&identidad.obra(id))?;
    // Sin un nombre que diga qué obra es, tiene que ser el mismo archivo.
    let misma = Path::new(&m.ruta) == ruta
        || identidad.clave.is_some() && identificar(Path::new(&m.ruta)).parte == identidad.parte;
    (misma && !acabada(m)).then_some(Vista {
        segundo: m.segundo,
        retraso: 0.0,
    })
}

/// Lo último que se vio de esa obra fue ese archivo, u otra copia, y hasta el final.
pub(crate) fn esta_acabada(s: &State, id: &str, ruta: &Path) -> bool {
    let identidad = identificar(ruta);
    let m = s.continuar.miradas.get(&identidad.obra(id));
    m.is_some_and(|m| acabada(m) && identificar(Path::new(&m.ruta)).parte == identidad.parte)
}

/// De 0 a 1, cuánto se lleva visto de un archivo; nada si no se ha empezado.
pub(crate) fn avance_de(
    miradas: &HashMap<String, Mirada>,
    vistos: &crate::vistos::Vistos,
    id: &str,
    ruta: &Path,
) -> Option<f32> {
    let identidad = identificar(ruta);
    let mirada = miradas.get(&identidad.obra(id));
    if let Some(dicho) = vistos.dicho(&clave_de_visto(id, ruta)) {
        // Si se está volviendo a ver, por dónde se va.
        let otra_vez = mirada.filter(|m| {
            m.cuando > dicho.cuando
                && !acabada(m)
                && identificar(Path::new(&m.ruta)).parte == identidad.parte
        });
        return match otra_vez {
            Some(m) => Some(por_cuanto(m)),
            None => dicho.visto.then_some(1.0),
        };
    }
    let m = mirada?;
    let suya = Path::new(&m.ruta) == ruta || ruta.ends_with(&m.ruta);
    let vista = Path::new(&m.ruta);
    if !suya {
        // De una serie se recuerda el último: los de antes están vistos.
        let parte = identidad.parte.filter(|_| identidad.clave.is_some())?;
        let ultima = identificar(vista).parte?;
        if parte == ultima {
            return Some(por_cuanto(m));
        }
        let (suya, ultima) = (extremos(parte)[0], extremos(ultima)[0]);
        return (suya.0 == ultima.0 && suya < ultima).then_some(1.0);
    }
    Some(por_cuanto(m))
}

/// Lo que dura un archivo que ya se ha abierto aquí, en segundos.
pub(crate) fn lo_que_dura(miradas: &HashMap<String, Mirada>, id: &str, ruta: &Path) -> Option<f64> {
    let m = miradas.get(&identificar(ruta).obra(id))?;
    let suya = Path::new(&m.ruta) == ruta || ruta.ends_with(&m.ruta);
    // Lo marcado a mano sin abrirlo lleva un segundo.
    m.duracion.filter(|d| suya && *d > 1.0)
}

fn por_cuanto(m: &Mirada) -> f32 {
    if acabada(m) {
        return 1.0;
    }
    m.duracion
        .filter(|d| *d > 0.0)
        .map_or(0.0, |d| (m.segundo / d).clamp(0.0, 0.99) as f32)
}

/// La publicación que se dejó a medias en línea, si `obra` lo es.
pub(crate) fn en_linea(s: &State, obra: &str) -> Option<Publicacion> {
    s.continuar.miradas.get(obra).and_then(Publicacion::dejada)
}

/// ¿Es para adultos? Lo dice la búsqueda de la que salió o su nombre.
pub(crate) fn es_adulta(s: &State, id: &str, ruta: &Path) -> bool {
    // Lo que diga la persona manda sobre lo que se deduzca.
    if let Some(dicho) = s.biblioteca.dicho_de(id, ruta) {
        return dicho;
    }
    identificar(ruta).adulta
        || match s.fila_por_id(id) {
            Some(f) => es_adulta_la_fila(s, &f),
            None => s.continuar.adultas.contains(id),
        }
}

/// Lo mismo de un archivo de la Biblioteca, sin buscar su descarga en la lista: con miles, no saldría a cuenta.
pub(crate) fn es_adulta_la_ficha(
    s: &State,
    f: &crate::biblioteca::Ficha,
    descarga: Option<&Fila>,
) -> bool {
    f.e.adulto.unwrap_or_else(|| {
        f.l.adulta
            || f.e
                .descarga
                .as_ref()
                .is_some_and(|d| s.continuar.adultas.contains(d))
            || descarga.is_some_and(|d| identificar(Path::new(&d.nombre)).adulta)
    })
}

/// ¿Se pidió con esta clave algo para adultos?
pub(crate) fn se_pidio_de_adultos(s: &State, clave: &str) -> bool {
    s.continuar.adultas.contains(clave)
}

/// ¿Se sabe ya de algo de adultos?
pub(crate) fn hay_de_adultos(s: &State) -> bool {
    !s.continuar.adultas.is_empty()
}

/// ¿Consta que lo es? Lo deducido por la búsqueda en la que salió no, y manda lo que haya dicho la persona.
pub(crate) fn se_sabe_de_adultos(s: &State, clave: &str) -> bool {
    s.continuar.adultas.contains(clave)
        && !s.continuar.deducidas.contains(clave)
        && s.biblioteca.dicho_de_la_descarga(clave) != Some(false)
}

/// Lo recuerda solo hasta cerrar la app.
pub(crate) fn saber_adulta(s: &mut State, clave: &str) {
    s.continuar.adultas.insert(clave.to_owned());
    s.continuar.deducidas.remove(clave);
}

pub(crate) fn es_adulta_la_fila(s: &State, f: &Fila) -> bool {
    s.biblioteca.dicho_de_la_descarga(&f.id).unwrap_or_else(|| {
        s.continuar.adultas.contains(&f.id) || identificar(Path::new(&f.nombre)).adulta
    })
}

/// Lo que ha dicho la persona de una descarga, o lo que se sabe sin leer su nombre: si es para adultos, si no lo es, o
/// nada si solo lo puede decir el nombre.
pub(crate) fn consta_adulta(s: &State, id: &str) -> Option<bool> {
    let dicho = s.biblioteca.dicho_de_la_descarga(id);
    dicho.or_else(|| s.continuar.adultas.contains(id).then_some(true))
}

/// Recuerda que algo es para adultos: lo que se pide y, cuando el motor lo acepta, su descarga.
pub(crate) fn marcar_adulta(s: &mut State, clave: &str) {
    let nueva = s.continuar.adultas.insert(clave.to_owned());
    if nueva {
        mios::callar_la_descarga(s, clave);
    }
    // Lo que se dedujo ahora consta.
    if s.continuar.deducidas.remove(clave) || nueva {
        apuntar_adulta(s, clave, Store::marcar_adulta);
    }
}

fn de_civitai(clave: &str) -> String {
    format!("{DE_CIVITAI}{clave}")
}

/// Recuerda que es para adultos y que se ha pedido a Civitai con la cuenta de la persona: se ve en Descargas se enseñe como
/// se enseñe lo demás.
pub(crate) fn marcar_de_civitai(s: &mut State, clave: &str) {
    marcar_adulta(s, clave);
    marcar_adulta(s, &de_civitai(clave));
}

/// ¿Se pidió así?
pub(crate) fn se_pidio_a_civitai(s: &State, clave: &str) -> bool {
    s.continuar.adultas.contains(&de_civitai(clave))
}

/// Lo mismo cuando no consta: la búsqueda de la que sale daba sobre todo cosas de adultos.
pub(crate) fn deducir_adulta(s: &mut State, clave: &str) {
    if s.continuar.adultas.insert(clave.to_owned()) {
        s.continuar.deducidas.insert(clave.to_owned());
        mios::callar_la_descarga(s, clave);
        apuntar_adulta(s, clave, Store::deducir_adulta);
    }
}

fn apuntar_adulta(
    s: &mut State,
    clave: &str,
    como: fn(&Store, &str) -> undaload_engines::Result<()>,
) {
    s.continuar.sucia = true;
    let (motores, clave) = (s.entorno.motores(), clave.to_owned());
    s.entorno.lanzar(async move {
        let _ = tokio::task::spawn_blocking(move || como(motores.store(), &clave)).await;
    });
}

/// El motor ha aceptado lo que se pidió con `clave`.
pub(crate) fn aceptada(s: &mut State, clave: &str, id: &str) {
    if se_pidio_a_civitai(s, clave) {
        marcar_de_civitai(s, id);
    } else if s.continuar.deducidas.contains(clave) {
        deducir_adulta(s, id);
    } else if s.continuar.adultas.contains(clave) {
        marcar_adulta(s, id);
    }
}

/// La persona quita la descarga: de lo que no sigue en otra no queda nada que continuar.
pub(crate) fn al_quitar(s: &mut State, id: &str) {
    mios::devolver(s);
    let de_ella = |m: &&mut Mirada| m.descarga.as_deref() == Some(id);
    let mut sobran = Vec::new();
    for m in s.continuar.miradas.values_mut().filter(de_ella) {
        m.descarga = None;
        if !m.obra.starts_with(SERIE) {
            sobran.push(m.obra.clone());
        }
    }
    s.continuar.dentro.remove(id);
    s.continuar.adultas.remove(id);
    s.continuar.adultas.remove(&de_civitai(id));
    s.continuar.deducidas.remove(id);
    s.continuar.sucia = true;
    olvidar(s, sobran);
}

fn olvidar(s: &mut State, obras: Vec<String>) {
    if obras.is_empty() {
        return;
    }
    let mut imagenes = Vec::new();
    for obra in &obras {
        mios::al_apuntar(s, obra);
        if let Some(m) = s.continuar.miradas.remove(obra) {
            let parte = identificar(Path::new(&m.ruta)).parte;
            imagenes.push(caratulas::clave(obra, parte));
        }
    }
    caratulas::olvidar(s, imagenes);
    for obra in &obras {
        s.como_se_ve.remove(obra);
    }
    let motores = s.entorno.motores();
    // En fila: si no, lo último que se apuntó podría escribirse después y volver.
    s.entorno.en_fila(move || {
        let _ = motores
            .store()
            .olvidar_miradas(&obras)
            .ha_fallado("continuar viendo");
    });
}

/// Pone lo visto y los archivos de los torrents sin pasar por la base, para las escenas.
pub(crate) fn poner_de_muestra(
    s: &mut State,
    miradas: Vec<Mirada>,
    dentro: &[(&str, &[(usize, &str)])],
) {
    let c = &mut s.continuar;
    c.miradas = miradas.into_iter().map(|m| (m.obra.clone(), m)).collect();
    c.dentro = dentro
        .iter()
        .map(|(id, archivos)| {
            let suyos = archivos
                .iter()
                .map(|(i, ruta)| Dentro::de(*i, Path::new(ruta)));
            ((*id).to_owned(), suyos.collect())
        })
        .collect();
    c.sabido = true;
    s.continuar.tarjetas = calcular(s);
}

/// Los motores han contado qué hay.
pub(crate) fn al_listar(s: &mut State) {
    s.continuar.sabido = true;
    s.continuar.sucia = true;
    let Some(sitio) = s.continuar.pendiente.clone() else {
        return;
    };
    let fila = s.fila_por_id(&sitio.id);
    match fila.map(|f| como_esta(s, &f, sitio.indice)) {
        Some(Como::Lista) => {
            s.continuar.pendiente = None;
            reproduccion::seguir_archivo(s, &sitio.id, sitio.indice, sitio.ruta);
        }
        Some(Como::Abriendo | Como::EnPausa) => {}
        // Ha fallado o ya no está: la tarjeta lo dice.
        _ => s.continuar.pendiente = None,
    }
}

/// Se sabe qué trae cada torrent. Lo que se vio con versiones anteriores solo constaba por su número:
/// ahora se puede saber qué era.
pub(crate) fn recibir_dentro(s: &mut State, dentro: HashMap<String, Vec<Dentro>>) {
    s.continuar.dentro = dentro;
    s.continuar.sucia = true;
    completar(s);
}

fn completar(s: &mut State) {
    let motores = s.entorno.motores();
    let Ok(vistas) = motores.store().vistas_todas() else {
        return;
    };
    let filas: HashMap<String, Fila> = s.filas().into_iter().map(|f| (f.id.clone(), f)).collect();
    let mut nuevas: HashMap<String, Mirada> = HashMap::new();
    // De lo más antiguo a lo más reciente: de una serie queda lo último.
    for (orden, (id, indice, vista)) in vistas.into_iter().enumerate() {
        let Some(suyo) = filas
            .get(&id)
            .and_then(|f| archivos_de(s, f).into_iter().find(|d| d.indice == indice))
        else {
            continue;
        };
        let obra = suyo.identidad.obra(&id);
        let entera = vista.segundo <= 0.0;
        let vale = if entera {
            suyo.identidad.de_serie()
        } else {
            vista.segundo >= MINIMO
        };
        if !vale || s.continuar.miradas.contains_key(&obra) {
            continue;
        }
        nuevas.insert(
            obra.clone(),
            Mirada {
                obra,
                adulta: es_adulta(s, &id, &suyo.ruta),
                descarga: Some(id),
                indice,
                ruta: suyo.ruta.to_string_lossy().into_owned(),
                titulo: suyo.identidad.titulo.clone(),
                // Lo visto entero se apuntaba con un cero: basta con que conste que se acabó.
                segundo: if entera { 1.0 } else { vista.segundo },
                duracion: entera.then_some(1.0),
                de_audio: Clase::de(&suyo.ruta) == Some(Clase::Audio),
                // No consta cuándo fue, solo el orden: por detrás de lo que se vea desde ahora.
                cuando: orden as i64 + 1,
                oculta: false,
            },
        );
    }
    if nuevas.is_empty() {
        return;
    }
    s.continuar.miradas.extend(nuevas.clone());
    s.entorno.lanzar(async move {
        let nuevas: Vec<Mirada> = nuevas.into_values().collect();
        let _ = tokio::task::spawn_blocking(move || {
            motores
                .store()
                .guardar_miradas(&nuevas)
                .ha_fallado("continuar viendo")
        })
        .await;
    });
}

/// Los archivos de una descarga que se pueden ver u oír.
fn archivos_de(s: &State, f: &Fila) -> Vec<Dentro> {
    if f.motor == EngineKind::Rqbit {
        return s.continuar.dentro.get(&f.id).cloned().unwrap_or_default();
    }
    let ruta = PathBuf::from(f.ruta.as_deref().unwrap_or(&f.nombre));
    Clase::de(&ruta)
        .map(|_| Dentro::de(0, &ruta))
        .into_iter()
        .collect()
}

/// Los que se pueden ver u oír de una descarga, como los llama ella.
pub(crate) fn rutas_de(s: &State, f: &Fila) -> Vec<PathBuf> {
    archivos_de(s, f).into_iter().map(|d| d.ruta).collect()
}

/// De qué serie y qué episodios son los archivos de una descarga.
pub(crate) fn partes_de(s: &State, f: &Fila) -> Vec<(String, Numero)> {
    archivos_de(s, f)
        .into_iter()
        .filter_map(|d| {
            let serie = d.identidad.clave.as_deref()?.strip_prefix(SERIE)?;
            Some((serie.to_owned(), d.identidad.parte?))
        })
        .collect()
}

/// Qué se puede hacer con un archivo de una descarga que está en la lista.
fn como_esta(s: &State, f: &Fila, indice: usize) -> Como {
    if let Some(falta) = s.continuar.ausentes.get(&(f.id.clone(), indice)) {
        return Como::Falta(falta.clone());
    }
    if reproduccion::que_ver(s, f).is_some() {
        return Como::Lista;
    }
    if f.terminada() {
        // Se sabe que terminó y no dónde está: aún se busca, no está, o se ha ido con su disco.
        return match s.en_disco.get(&f.id) {
            Some(EnDisco::Falta) => Como::Falta(Ausencia::NoEsta),
            Some(EnDisco::SinDisco(disco)) => Como::Falta(Ausencia::DiscoFuera(disco.clone())),
            Some(EnDisco::SinPoderMirar(_)) => Como::SinSaber,
            Some(EnDisco::Buscando) | None => Como::Abriendo,
        };
    }
    match f.estado {
        EstadoDescarga::Completada => Como::Abriendo,
        EstadoDescarga::Error => Como::Parada,
        _ if f.motor == EngineKind::Amule && !f.viva => Como::Esperando,
        _ if f.motor != EngineKind::Rqbit => Como::AlTerminar(f.progreso as u8),
        _ if !f.viva || f.comprobando => Como::Abriendo,
        _ => Como::EnPausa,
    }
}

/// Una copia de algo que se puede ver: de una descarga, o de la persona, en su Mac o en su servidor.
#[derive(Clone)]
struct Copia {
    /// Con qué se abre.
    id: String,
    /// Su descarga, por su puesto en la lista. La de la persona no tiene.
    fila: Option<usize>,
    dentro: Dentro,
    adulta: bool,
}

/// Lo de la persona que es de una de esas obras. Lo de un servidor solo está mientras contesta.
fn de_la_persona(s: &State, obras: &HashSet<String>) -> Vec<(String, Copia)> {
    s.biblioteca
        .fichas
        .iter()
        .filter(|f| f.e.descarga.is_none() && f.e.tirado == 0 && !f.e.falta)
        .filter(|f| Clase::de(&f.e.ruta).is_some() && !reproduccion::es_muestra(&f.e.ruta))
        .filter_map(|f| {
            let id = format!("{SUYO}{}", f.e.ruta.display());
            let obra = identificar(&f.e.ruta).obra(&id);
            obras.contains(&obra).then(|| {
                let suya = Copia {
                    dentro: Dentro::de(indice_en_su_carpeta(&f.e.ruta), &f.e.ruta),
                    id,
                    fila: None,
                    adulta: f.adulta,
                };
                (obra, suya)
            })
        })
        .collect()
}

/// Un archivo de aquí que es de una de las obras que se buscan.
pub(crate) struct Suya {
    pub obra: String,
    /// Con qué se abre.
    pub id: String,
    pub indice: usize,
    pub ruta: PathBuf,
    pub titulo: String,
    pub parte: Option<String>,
    /// Es de Adultos, o podría serlo.
    pub reservada: bool,
}

/// Los archivos de esas obras que hay aquí, en las descargas o entre lo de la persona.
pub(crate) fn las_de(s: &State, obras: &HashSet<String>) -> Vec<Suya> {
    let suya = |obra: String, id: &str, d: Dentro, adulta: bool| Suya {
        obra,
        id: id.to_owned(),
        indice: d.indice,
        titulo: d.identidad.titulo.clone(),
        parte: d.identidad.parte.map(escribir_parte),
        reservada: adulta || d.identidad.insinua,
        ruta: d.ruta,
    };
    let mut todas = Vec::new();
    for f in s.filas() {
        if reproduccion::con_malware(s, &f.id) {
            continue;
        }
        for d in archivos_de(s, &f) {
            let obra = d.identidad.obra(&f.id);
            if obras.contains(&obra) {
                let adulta = es_adulta(s, &f.id, &d.ruta);
                todas.push(suya(obra, &f.id, d, adulta));
            }
        }
    }
    let de_la_persona = de_la_persona(s, obras).into_iter();
    todas.extend(de_la_persona.map(|(obra, c)| suya(obra, &c.id, c.dentro, c.adulta)));
    todas
}

/// La lista entera, lo último que se vio primero.
fn calcular(s: &State) -> Vec<Tarjeta> {
    let filas: Vec<Fila> = s
        .filas()
        .into_iter()
        .filter(|f| !reproduccion::con_malware(s, &f.id))
        .collect();
    let mut por_obra: HashMap<String, Vec<Copia>> = HashMap::new();
    let de_una_fila = |i: usize, d: Dentro| {
        let f: &Fila = &filas[i];
        Copia {
            id: f.id.clone(),
            fila: Some(i),
            adulta: s
                .biblioteca
                .dicho_de(&f.id, &d.ruta)
                .unwrap_or_else(|| d.identidad.adulta || es_adulta_la_fila(s, f)),
            dentro: d,
        }
    };
    for (i, f) in filas.iter().enumerate() {
        for d in archivos_de(s, f) {
            por_obra
                .entry(d.identidad.obra(&f.id))
                .or_default()
                .push(de_una_fila(i, d));
        }
    }
    let mut seguidas: HashSet<String> = s
        .continuar
        .miradas
        .values()
        .filter(|m| !m.oculta)
        .map(|m| m.obra.clone())
        .collect();
    seguidas.extend(s.preferencias.series.iter().map(|n| clave_de_serie(n)));
    for (obra, copia) in de_la_persona(s, &seguidas) {
        por_obra.entry(obra).or_default().push(copia);
    }
    let por_id: HashMap<&str, usize> = filas
        .iter()
        .enumerate()
        .map(|(i, f)| (f.id.as_str(), i))
        .collect();
    let como = |c: &Copia| match c.fila {
        Some(i) => como_esta(s, &filas[i], c.dentro.indice),
        None => match s.continuar.ausentes.get(&(c.id.clone(), c.dentro.indice)) {
            Some(falta) => Como::Falta(falta.clone()),
            None => Como::Lista,
        },
    };
    let de_obra = |obra: &str| por_obra.get(obra).map_or(&[][..], Vec::as_slice);
    let mut vistas: Vec<&Mirada> = s
        .continuar
        .miradas
        .values()
        .filter(|m| !m.oculta)
        // Lo apartado por peligroso no «se movió»: no se ofrece.
        .filter(|m| {
            let suya = m.descarga.as_deref();
            !suya.is_some_and(|id| reproduccion::con_malware(s, id))
        })
        .collect();
    vistas.sort_by(|a, b| b.cuando.cmp(&a.cuando).then_with(|| a.obra.cmp(&b.obra)));

    let tarjeta = |obra: &str, c: &Copia, que: Que| {
        let d = &c.dentro;
        Tarjeta {
            obra: obra.to_owned(),
            titulo: d.identidad.titulo.clone(),
            capitulo: d.identidad.capitulo.clone(),
            que,
            como: como(c),
            sitio: Some(Sitio {
                id: c.id.clone(),
                indice: d.indice,
                ruta: d.ruta.clone(),
            }),
            de_audio: Clase::de(&d.ruta) == Some(Clase::Audio),
            adulta: c.adulta,
            imagen: caratulas::clave(obra, d.identidad.parte),
        }
    };
    // Lo primero que va detrás de `visto`; sin nada visto, lo primero que haya. Si hay varias copias del
    // mismo episodio, la que ya se puede ver.
    let marcado = |c: &Copia| {
        let clave = clave_de_visto(&c.id, &c.dentro.ruta);
        s.vistos.dicho(&clave).is_some_and(|v| v.visto)
    };
    let siguiente = |obra: &str, visto: Option<Numero>| {
        // Los que van seguidos y se han marcado a mano también están vistos.
        let mut visto = visto;
        while let Some(ultimo) = visto {
            let otro = de_obra(obra).iter().find_map(|c| {
                let parte = c.dentro.identidad.parte?;
                (va_detras(ultimo, parte) == Some(false) && marcado(c)).then_some(parte)
            });
            let Some(otro) = otro else { break };
            visto = Some(otro);
        }
        let suyos = de_obra(obra).iter().filter_map(|c| {
            let parte = c.dentro.identidad.parte?;
            if marcado(c) {
                return None;
            }
            let salta = match visto {
                Some(visto) => va_detras(visto, parte)?,
                None => false,
            };
            let lista = como(c) == Como::Lista;
            Some(((extremos(parte)[0], !lista), c, salta))
        });
        let (_, c, salta) = suyos.min_by_key(|(orden, ..)| *orden)?;
        let que = match visto {
            Some(_) => Que::Siguiente { salta },
            None => Que::Primero,
        };
        Some(tarjeta(obra, c, que))
    };
    let nuevo = |obra: &str, visto: Option<Numero>| {
        let candidatos = s.novedades.iter().filter_map(|r| {
            let leida = crate::eleccion::leida(r);
            let parte = leida.numero?;
            let suyo = format!("{SERIE}{}", leida.serie) == obra
                && visto.is_none_or(|v| va_detras(v, parte).is_some());
            let pedido = s.descarga_de(r).is_some() || s.altas.contains_key(&r.clave());
            (suyo && !pedido).then_some((extremos(parte)[0], parte, r))
        });
        let (_, parte, r) = candidatos.min_by_key(|(orden, ..)| *orden)?;
        let titulo = crate::obra::de_resultado(r);
        Some(Tarjeta {
            obra: obra.to_owned(),
            titulo: titulo.split(" · ").next().unwrap_or(&titulo).to_owned(),
            capitulo: Some(escrito(parte)),
            que: Que::PorBajar(Box::new(r.clone())),
            como: Como::Lista,
            sitio: None,
            de_audio: false,
            adulta: false,
            imagen: caratulas::clave(obra, Some(parte)),
        })
    };

    let mut lista = Vec::new();
    for m in vistas {
        let ruta = Path::new(&m.ruta);
        let identidad = identificar(ruta);
        let a_medias = m.segundo >= MINIMO && !acabada(m);
        if m.obra.starts_with(EN_LINEA) {
            if a_medias {
                lista.push(Tarjeta {
                    obra: m.obra.clone(),
                    titulo: m.titulo.clone(),
                    capitulo: None,
                    que: Que::AMedias {
                        segundo: m.segundo,
                        duracion: m.duracion,
                    },
                    como: if s.sin_red { Como::SinRed } else { Como::Lista },
                    sitio: None,
                    de_audio: m.de_audio,
                    adulta: m.adulta,
                    imagen: caratulas::clave(&m.obra, None),
                });
            }
            continue;
        }
        if a_medias {
            let que = Que::AMedias {
                segundo: m.segundo,
                duracion: m.duracion,
            };
            let la_suya = m.descarga.as_ref().and_then(|id| {
                if let Some(i) = por_id.get(id.as_str()) {
                    return Some(de_una_fila(*i, Dentro::de(m.indice, ruta)));
                }
                let suya = de_obra(&m.obra).iter().find(|c| c.id == *id);
                // De la persona, y no está en ninguna carpeta de la Biblioteca: se abrió desde el Finder.
                let suelta = || {
                    (id.starts_with(SUYO) && !es_de_servidor(ruta)).then(|| Copia {
                        id: id.clone(),
                        fila: None,
                        dentro: Dentro::de(m.indice, ruta),
                        adulta: m.adulta,
                    })
                };
                suya.cloned().or_else(suelta)
            });
            // Se quitó, pero hay otra copia de lo mismo.
            let otra = || {
                de_obra(&m.obra)
                    .iter()
                    .find(|c| c.dentro.identidad.parte == identidad.parte)
                    .cloned()
            };
            if let Some(c) = la_suya.or_else(otra) {
                let mut suya = tarjeta(&m.obra, &c, que);
                suya.adulta |= m.adulta;
                lista.push(suya);
                continue;
            }
            // Su servidor no contesta: volverá con él.
            if es_de_servidor(ruta) {
                continue;
            }
            if let Some(id) = &m.descarga {
                // Estaba en la lista y nadie la ha quitado desde aquí.
                let sin_saber = !s.continuar.sabido;
                lista.push(Tarjeta {
                    obra: m.obra.clone(),
                    titulo: m.titulo.clone(),
                    capitulo: identidad.capitulo.clone(),
                    que,
                    como: if sin_saber {
                        Como::Abriendo
                    } else {
                        Como::Falta(Ausencia::NoEsta)
                    },
                    sitio: Some(Sitio {
                        id: id.clone(),
                        indice: m.indice,
                        ruta: ruta.to_owned(),
                    }),
                    de_audio: m.de_audio,
                    adulta: m.adulta,
                    imagen: caratulas::clave(&m.obra, identidad.parte),
                });
                continue;
            }
        }
        if !identidad.de_serie() || !(acabada(m) || a_medias) {
            continue;
        }
        lista.extend(
            siguiente(&m.obra, identidad.parte).or_else(|| nuevo(&m.obra, identidad.parte)),
        );
    }
    for serie in &s.preferencias.series {
        let obra = clave_de_serie(serie);
        if !s.continuar.miradas.contains_key(&obra) {
            lista.extend(siguiente(&obra, None).or_else(|| nuevo(&obra, None)));
        }
    }
    como_en_la_biblioteca(s, &filas, &por_id, &mut lista);
    lista
}

/// Un archivo se llama igual en todas partes: si la Biblioteca lo tiene, manda su nombre, que sabe con qué llegó y lo que
/// haya corregido la persona. De un episodio, la serie: por dónde va se dice al lado.
fn como_en_la_biblioteca(
    s: &State,
    filas: &[Fila],
    por_id: &HashMap<&str, usize>,
    lista: &mut [Tarjeta],
) {
    // El motor de los torrents da la ruta por dentro de lo suyo; la Biblioteca, la entera y de qué descarga es.
    let mut por_ruta: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    let mut por_descarga: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in lista.iter_mut().enumerate() {
        let Some(sitio) = &t.sitio else { continue };
        let Some(fila) = por_id.get(sitio.id.as_str()).map(|f| &filas[*f]) else {
            por_ruta.entry(sitio.ruta.clone()).or_default().push(i);
            continue;
        };
        por_descarga.entry(sitio.id.clone()).or_default().push(i);
        // Hasta que se lee la Biblioteca, como en Descargas, si es lo único que trae: ese ya está leído.
        let es_ella = || fila.ruta.as_deref().is_some_and(|r| *sitio.ruta == *r);
        let dentro = s.continuar.dentro.get(&sitio.id);
        if t.capitulo.is_none() && dentro.map_or_else(es_ella, |d| d.len() == 1) {
            t.titulo = fila.titulo();
        }
    }
    if por_ruta.is_empty() && por_descarga.is_empty() {
        return;
    }
    for f in s.biblioteca.fichas.iter().filter(|f| f.e.tirado == 0) {
        let de_ella = f.e.descarga.as_ref().and_then(|id| por_descarga.get(id));
        for &i in de_ella
            .or_else(|| por_ruta.get(&f.e.ruta))
            .into_iter()
            .flatten()
        {
            let t = &mut lista[i];
            if !t
                .sitio
                .as_ref()
                .is_some_and(|s| f.e.ruta.ends_with(&s.ruta))
            {
                continue;
            }
            let titulo = match t.capitulo {
                Some(_) => f.l.titulo.split(" · ").next().unwrap_or_default(),
                None => &f.l.titulo,
            };
            if !titulo.is_empty() {
                titulo.clone_into(&mut t.titulo);
            }
        }
    }
}

/// ¿Se está viendo el sitio donde se enseña? En Juegos, lo que se ve es su escaparate.
fn en_la_portada(s: &State) -> bool {
    s.pantalla == Pantalla::Buscar
        && s.busqueda.is_none()
        && s.ficha().is_none()
        && !crate::vista::en_escaparate(s)
}

/// Algo de lo que depende la lista ha cambiado.
pub(crate) fn ensuciar(s: &mut State) {
    s.continuar.sucia = true;
}

/// Hasta cuántas se dibujan todas, quepan o no; con más, solo las que caben.
pub const TODAS_A_LA_VEZ: usize = 12;

/// Las tarjetas dibujadas ahora, por su sitio en la tira: solo esas piden imagen.
pub(crate) fn dibujadas(s: &State) -> std::ops::Range<usize> {
    let cuantas = a_la_vista(s).len();
    if cuantas <= TODAS_A_LA_VEZ {
        0..cuantas
    } else {
        s.continuar.a_la_vista.clone()
    }
}

/// Con qué se guardan las imágenes de todo lo que se recuerda.
pub(crate) fn imagenes(s: &State) -> HashSet<String> {
    let de_lo_visto = s.continuar.miradas.values().map(|m| {
        let parte = identificar(Path::new(&m.ruta)).parte;
        caratulas::clave(&m.obra, parte)
    });
    let de_las_tarjetas = s.continuar.tarjetas.iter().map(|t| t.imagen.clone());
    de_lo_visto.chain(de_las_tarjetas).collect()
}

/// Las que se enseñan ahora: en su categoría, solo lo de adultos; en las demás, lo que no lo es o todo, como se elija.
pub fn a_la_vista(s: &State) -> Vec<&Tarjeta> {
    let en_su_sitio = s.categoria == Some(Category::Adult);
    let junto = !en_su_sitio && crate::adultos::con_lo_demas(s);
    s.continuar
        .tarjetas
        .iter()
        .filter(|t| (junto || t.adulta == en_su_sitio) && crate::candado::se_ensena(s, || t.adulta))
        .collect()
}

/// La pone al día para quien la necesite fuera de la portada.
pub(crate) fn poner_al_dia(s: &mut State) {
    if std::mem::take(&mut s.continuar.sucia) {
        s.continuar.tarjetas = calcular(s);
    }
}

/// Pone la lista al día si se está viendo y algo ha cambiado. Devuelve si hay que volver a pintarla.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool) -> bool {
    if !visible || !en_la_portada(s) {
        // Al volver se mira otra vez si los archivos siguen ahí.
        s.continuar.mirado = None;
        s.continuar.vaciando = false;
        return false;
    }
    let mut cambio = false;
    if std::mem::take(&mut s.continuar.sucia) {
        // Lo que ha contado otro Mac vale si está aquí, y eso acaba de cambiar.
        mios::poner(s);
        s.continuar.sucia = false;
        let nuevas = calcular(s);
        cambio = nuevas != s.continuar.tarjetas;
        s.continuar.tarjetas = nuevas;
    }
    if s.continuar
        .mirado
        .is_none_or(|m| ahora - m >= ENTRE_MIRADAS)
    {
        s.continuar.mirado = Some(ahora);
        mirar_en_su_sitio(s);
    }
    caratulas::pedir(s);
    cambio
}

/// Mira en el disco, fuera del hilo de la interfaz, si los archivos terminados siguen donde estaban.
fn mirar_en_su_sitio(s: &State) {
    let terminadas: HashSet<String> = s
        .filas()
        .into_iter()
        .filter(Fila::terminada)
        .map(|f| f.id)
        .collect();
    let sitios: Vec<Sitio> = s
        .continuar
        .tarjetas
        .iter()
        .filter_map(|t| t.sitio.clone())
        .filter(|t| {
            let suya = t.id.starts_with(SUYO) && !es_de_servidor(&t.ruta);
            suya || terminadas.contains(&t.id)
        })
        .collect();
    if sitios.is_empty() {
        return;
    }
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let miradas = tokio::task::spawn_blocking(move || {
            sitios
                .into_iter()
                .filter_map(|t| {
                    // Lo que ha hecho la app a partir de una descarga tiene su propia ruta.
                    let ruta = if t.ruta.is_absolute() {
                        t.ruta.clone()
                    } else {
                        motores.donde_esta(&t.id, t.indice)?
                    };
                    Some(((t.id, t.indice), falta(&ruta)?))
                })
                .collect::<HashMap<_, _>>()
        })
        .await;
        if let Ok(ausentes) = miradas {
            buzon.enviar(Evento::Ausentes(ausentes));
        }
    });
}

/// Por qué no está, si no está. Un disco que no se deja mirar no es un archivo que falte.
fn falta(ruta: &Path) -> Option<Ausencia> {
    if let Some(disco) = undaload_engines::salud::volumen_ausente(ruta) {
        return Some(Ausencia::DiscoFuera(disco));
    }
    undaload_engines::salud::ya_no_esta(ruta).then_some(Ausencia::NoEsta)
}

/// Se sabe cuáles no están.
pub(crate) fn recibir_ausentes(s: &mut State, ausentes: HashMap<(String, usize), Ausencia>) {
    if s.continuar.ausentes != ausentes {
        s.continuar.ausentes = ausentes;
        s.continuar.sucia = true;
    }
}

/// Se ha pulsado una tarjeta.
pub fn abrir(s: &mut State, obra: &str) {
    let Some(t) = s
        .continuar
        .tarjetas
        .iter()
        .find(|t| t.obra == obra)
        .cloned()
    else {
        return;
    };
    s.continuar.pendiente = None;
    if let Que::PorBajar(r) = &t.que {
        runtime::descargar(s, r);
        s.continuar.sucia = true;
        return;
    }
    if let Some(p) = en_linea(s, obra) {
        if s.sin_red {
            s.avisar(
                Tono::Mal(Sujeto::llamado(&p.titulo)),
                t!("Sin conexión no se puede seguir: no está descargado"),
            );
        } else {
            reproduccion::seguir_en_linea(s, p);
        }
        return;
    }
    let Some(sitio) = t.sitio else { return };
    match t.como {
        Como::Lista if sitio.id.starts_with(SUYO) => reproduccion::seguir_suyo(s, &sitio.ruta),
        Como::Lista => reproduccion::seguir_archivo(s, &sitio.id, sitio.indice, sitio.ruta),
        Como::Abriendo => s.continuar.pendiente = Some(sitio),
        Como::EnPausa => {
            runtime::ordenar(s, runtime::Orden::Seguir, &sitio.id);
            s.continuar.pendiente = Some(sitio);
        }
        Como::AlTerminar(_) | Como::Esperando | Como::Parada | Como::SinSaber => {
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, Some(sitio.id));
        }
        Como::Falta(Ausencia::DiscoFuera(disco)) => {
            s.continuar.mirado = None;
            s.avisar_de(
                Tono::Mal(Sujeto::descarga(&sitio.id)),
                t!("Su disco no está conectado"),
                &disco,
            );
        }
        Como::Falta(Ausencia::NoEsta) => {
            let nombre = Path::new(&sitio.ruta)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let consulta = crate::obra::consulta(&nombre, None).unwrap_or(t.titulo);
            runtime::buscar_otra(s, &consulta);
        }
        // Solo es de lo que se ve sin descargar, que ya se ha abierto.
        Como::SinRed => {}
    }
}

/// Quita una de la lista. Por dónde iba se conserva: vuelve si se ve otra vez. De lo que se vio sin descargar
/// no se conserva nada: ni su página.
pub fn quitar(s: &mut State, obra: &str) {
    esconder(s, &[obra.to_owned()]);
}

/// Quita todas las que se están enseñando.
pub fn vaciar(s: &mut State) {
    let obras: Vec<String> = a_la_vista(s).iter().map(|t| t.obra.clone()).collect();
    esconder(s, &obras);
}

fn esconder(s: &mut State, obras: &[String]) {
    let (publicaciones, obras): (Vec<String>, Vec<String>) =
        obras.iter().cloned().partition(|o| o.starts_with(EN_LINEA));
    s.continuar
        .tarjetas
        .retain(|t| !publicaciones.contains(&t.obra));
    olvidar(s, publicaciones);
    if obras.is_empty() {
        return;
    }
    let ahora = ahora();
    let mut escondidas = Vec::new();
    for obra in &obras {
        let Some(t) = s.continuar.tarjetas.iter().find(|t| t.obra == *obra) else {
            continue;
        };
        // De una serie que se sigue y no se ha empezado aún no hay nada apuntado.
        let mirada = s
            .continuar
            .miradas
            .entry(obra.clone())
            .or_insert_with(|| Mirada {
                obra: obra.clone(),
                titulo: t.titulo.clone(),
                cuando: ahora,
                ..Mirada::default()
            });
        mirada.oculta = true;
        mirada.cuando = mirada.cuando.max(1);
        escondidas.push(mirada.clone());
    }
    s.continuar.tarjetas.retain(|t| !obras.contains(&t.obra));
    s.continuar.sucia = true;
    let envio = mios::envio(s, &escondidas, false, true);
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let fin = tokio::task::spawn_blocking(move || {
            let hecho = motores.store().guardar_miradas(&escondidas);
            envio.apuntar(motores.store());
            hecho
        });
        if let Ok(Err(e)) = fin.await {
            buzon.enviar(Evento::NoSePudo(
                Sujeto::llamado(t!("Seguir viendo")),
                undaload_engines::fallos::en_frase(e),
            ));
        }
    });
}

/// El episodio que va detrás de este en otra descarga, si se puede ver.
pub(crate) fn siguiente_en_otra(s: &State, id: &str, ruta: &Path) -> Option<(Sitio, String)> {
    junto_en_otra(s, id, ruta, true)
}

/// El que va delante, igual.
pub(crate) fn anterior_en_otra(s: &State, id: &str, ruta: &Path) -> Option<(Sitio, String)> {
    junto_en_otra(s, id, ruta, false)
}

fn junto_en_otra(s: &State, id: &str, ruta: &Path, detras: bool) -> Option<(Sitio, String)> {
    let identidad = identificar(ruta);
    let visto = identidad.parte.filter(|_| identidad.de_serie())?;
    s.filas()
        .iter()
        .filter(|f| f.id != id && reproduccion::que_ver(s, f).is_some())
        .flat_map(|f| archivos_de(s, f).into_iter().map(move |d| (f, d)))
        .filter(|(_, d)| d.identidad.clave == identidad.clave)
        .filter_map(|(f, d)| {
            let parte = d.identidad.parte?;
            // Con uno por medio no es el que toca, y ofrecerlo destriparía el que falta.
            let salta = if detras {
                va_detras(visto, parte)
            } else {
                va_detras(parte, visto)
            };
            (!salta?).then_some((extremos(parte)[0], f, d))
        })
        // De los de un programa diario, el más cercano.
        .reduce(|uno, otro| {
            let cambia = if detras {
                otro.0 < uno.0
            } else {
                otro.0 > uno.0
            };
            if cambia { otro } else { uno }
        })
        .map(|(_, f, d)| {
            let titulo = [
                Some(d.identidad.titulo.clone()),
                d.identidad.capitulo.clone(),
            ];
            let titulo = titulo.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let sitio = Sitio {
                id: f.id.clone(),
                indice: d.indice,
                ruta: d.ruta,
            };
            (sitio, titulo)
        })
}

/// Mueve el foco de una tarjeta a otra con las flechas.
pub(crate) fn mover(s: &State, obra: &str, pasos: isize, tx: &mut Tx) {
    let obras: Vec<&str> = a_la_vista(s).iter().map(|t| t.obra.as_str()).collect();
    if let Some(i) = obras.iter().position(|o| *o == obra) {
        let destino = i.saturating_add_signed(pasos).min(obras.len() - 1);
        tx.scroll_into_view_in("continuar-tira", clave_de(obras[destino]));
        tx.focus(boton_de(obras[destino]), true);
    }
}

/// Quita la que tiene el foco y se lo pasa a la de al lado, para seguir con el teclado.
pub(crate) fn quitar_con_teclado(s: &mut State, obra: &str, tx: &mut Tx) {
    let suyas = a_la_vista(s);
    let ultima = suyas.last().is_some_and(|t| t.obra == obra);
    mover(s, obra, if ultima { -1 } else { 1 }, tx);
    quitar(s, obra);
}

/// La clave del botón grande de una tarjeta.
pub(crate) fn boton_de(obra: &str) -> String {
    format!("continuar-abrir-{obra}")
}

/// La clave de una tarjeta en la vista.
pub(crate) fn clave_de(obra: &str) -> String {
    format!("continuar-{obra}")
}

#[cfg(test)]
mod tests {
    use undaload_engines::Transferencia;

    use super::*;
    use crate::escenas::transferencia_de;

    const MOTORES: [EngineKind; 4] = [
        EngineKind::Rqbit,
        EngineKind::Amule,
        EngineKind::Directa,
        EngineKind::Video,
    ];

    fn con(filas: Vec<Transferencia>) -> State {
        let mut s = State {
            transferencias: filas,
            ..State::default()
        };
        // Lo que daría el motor de los torrents: un archivo con el nombre de la descarga.
        for t in &s.transferencias {
            if t.motor == EngineKind::Rqbit {
                let suyo = Dentro::de(0, Path::new(&t.nombre));
                s.continuar.dentro.insert(t.infohash.clone(), vec![suyo]);
            }
        }
        s.continuar.sabido = true;
        s
    }

    fn ver(s: &mut State, id: &str, ruta: &str, segundo: f64, dura: f64) {
        let visto = Visto {
            segundo,
            duracion: Some(dura),
            de_audio: false,
            acabado: false,
        };
        apuntar(s, id, 0, Path::new(ruta), visto);
        s.continuar.tarjetas = calcular(s);
    }

    fn unica(s: &State) -> &Tarjeta {
        assert_eq!(s.continuar.tarjetas.len(), 1, "{:?}", s.continuar.tarjetas);
        &s.continuar.tarjetas[0]
    }

    /// Una descarga terminada se mira una vez, y otra si cambia, si vuelve a bajar o si no se pudo leer.
    #[test]
    fn lo_que_trae_una_descarga_no_se_vuelve_a_mirar_si_sigue_igual() {
        use std::os::unix::fs::PermissionsExt as _;
        let base = std::env::temp_dir().join(format!("undaload-mirados-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let carpeta = base.join("Un disco");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        std::fs::write(carpeta.join("a.txt"), b"x").expect("archivo");
        let mut d = Descarga {
            infohash: "aa".into(),
            nombre: "Un disco".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(carpeta.display().to_string()),
        };
        let permisos = |modo| {
            let modo = std::fs::Permissions::from_mode(modo);
            std::fs::set_permissions(&carpeta, modo).expect("permisos");
        };
        let mut m = Mirados::default();
        let ahora = Instant::now();
        let luego = ahora + Mirados::FRESCO;
        permisos(0o000);
        m.mirar(std::slice::from_ref(&d), ahora);
        assert!(!m.sabe(&d), "no se ha podido leer");
        permisos(0o755);
        m.mirar(std::slice::from_ref(&d), ahora);
        let primera = m.0["aa"].estaba;
        // Sin permiso para leerla, solo puede seguir apuntada si no se ha vuelto a abrir.
        permisos(0o000);
        for cuando in [ahora, luego] {
            m.mirar(std::slice::from_ref(&d), cuando);
            assert_eq!(m.0["aa"].estaba, primera);
        }
        permisos(0o755);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(carpeta.join("b.iso"), b"x").expect("archivo");
        m.mirar(std::slice::from_ref(&d), luego + Mirados::FRESCO);
        assert_ne!(m.0["aa"].estaba, primera, "ha llegado otro archivo");
        d.progreso = 40.0;
        m.mirar(std::slice::from_ref(&d), luego);
        assert!(!m.sabe(&d), "vuelve a bajar");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn se_llama_como_lo_que_llego_con_ella_y_se_sigue_por_donde_iba() {
        let suya = "classicalhd-sintel.2010.1080p.web.h264.mkv";
        let ruta =
            format!("/d/www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD/{suya}");
        let (en_su_carpeta, sola) = (identificar(Path::new(&ruta)), identificar(Path::new(suya)));
        assert_eq!(en_su_carpeta.titulo, "Sintel (2010)");
        assert_eq!(
            en_su_carpeta.clave, sola.clave,
            "lo que ya había visto sigue siendo suyo"
        );
    }

    /// Con lo que llegó no se sabe siempre desde su ruta: la Biblioteca sí lo sabe.
    #[test]
    fn se_llama_igual_que_en_la_biblioteca() {
        use crate::biblioteca::{Ficha, Lectura};
        let pelicula = "/d/Películas/classicalhd-sintel.2010.1080p.web.h264.mkv";
        let capitulo = "/d/Series/grp-silo.s02e04.1080p.mkv";
        let mut s = State::default();
        let ficha = |id: i64, ruta: &str| {
            let e = undaload_engines::store::Elemento {
                id,
                ruta: ruta.into(),
                ..Default::default()
            };
            let l = Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        };
        s.biblioteca
            .poner_fichas(Arc::new(vec![ficha(1, pelicula), ficha(2, capitulo)]));
        // Lo que sabe por con qué llegó, o porque lo ha corregido la persona.
        let corregidas = s.biblioteca.fichas.iter().map(|f| {
            let mut f = (**f).clone();
            let titulo = ["Sintel (2010)", "Silo · T2 · E4"][usize::from(f.e.id == 2)];
            titulo.clone_into(&mut f.l.titulo);
            Arc::new(f)
        });
        s.biblioteca.fichas = Arc::new(corregidas.collect());
        ver(&mut s, &format!("{SUYO}{pelicula}"), pelicula, 300.0, 880.0);
        assert_eq!(unica(&s).titulo, "Sintel (2010)");
        ver(
            &mut s,
            &format!("{SUYO}{capitulo}"),
            capitulo,
            300.0,
            3_000.0,
        );
        let suya = |t: &&Tarjeta| t.capitulo.is_some();
        let serie = s.continuar.tarjetas.iter().find(suya).expect("la serie");
        assert_eq!(serie.titulo, "Silo", "por dónde va se dice al lado");
    }

    /// El motor de los torrents da la ruta sin la carpeta en la que llegó, y ahí es donde está el nombre bueno.
    #[test]
    fn lo_de_un_torrent_se_llama_igual_que_en_la_biblioteca() {
        use crate::biblioteca::{Ficha, Lectura};
        let suya = "classicalhd-sintel.2010.1080p.web.h264.mkv";
        let ver_en = |ficha: Option<&str>, archivos: usize| {
            let mut s = con(vec![Transferencia {
                nombre: "Peliculas de la fundacion".into(),
                ruta: Some("/d/Peliculas de la fundacion".into()),
                ..transferencia_de("aa", EngineKind::Rqbit, "x", 100.0)
            }]);
            let dentro = [suya, "otra.2012.mkv"].map(|r| Dentro::de(0, Path::new(r)));
            s.continuar
                .dentro
                .insert("aa".to_owned(), dentro[..archivos].to_vec());
            if let Some(titulo) = ficha {
                let e = undaload_engines::store::Elemento {
                    id: 1,
                    ruta: Path::new("/d/Peliculas de la fundacion").join(suya),
                    descarga: Some("aa".to_owned()),
                    ..Default::default()
                };
                let mut f = Ficha::nueva(e.clone(), Lectura::de(&e.ruta, false, &[]));
                titulo.clone_into(&mut f.l.titulo);
                s.biblioteca.fichas = Arc::new(vec![Arc::new(f)]);
            }
            ver(&mut s, "aa", suya, 300.0, 880.0);
            unica(&s).titulo.clone()
        };
        assert_eq!(ver_en(Some("Sintel (2010)"), 2), "Sintel (2010)");
        assert_eq!(
            ver_en(None, 1),
            "Peliculas de la fundacion",
            "como en Descargas"
        );
    }

    #[test]
    fn la_obra_es_la_misma_venga_como_venga() {
        let obra = |ruta: &str| identificar(Path::new(ruta)).obra("aa");
        assert_eq!(
            obra("Silo.S02E04.1080p.WEB.x265-GRUPO.mkv"),
            obra("otra/Silo - 2x05 - Título.mkv")
        );
        assert_eq!(
            obra("Silo/Temporada 2/S02E06.mkv"),
            obra("Silo.S01E01.mkv"),
            "lo dice su carpeta"
        );
        assert_eq!(
            obra("Metropolis (1927) 1080p.mkv"),
            obra("Metropolis.1927.Restored.720p.BluRay.mkv")
        );
        assert_ne!(obra("Dune (1984).mkv"), obra("Dune (2021).mkv"));
        // Sin nombre fiable, la obra es la descarga.
        assert_eq!(obra("Clase de violín.mp4"), "descarga:aa");
        assert_eq!(
            obra("/Users/ana/Downloads/Undaload/Series/S01E01.mkv"),
            "descarga:aa"
        );
    }

    #[test]
    fn detras_de_un_episodio_va_el_que_le_sigue_y_se_sabe_si_falta_alguno() {
        let n = |nombre: &str| identificar(Path::new(nombre)).parte.expect("episodio");
        let detras = |a: &str, b: &str| va_detras(n(a), n(b));
        assert_eq!(detras("S.S01E09.mkv", "S.S01E10.mkv"), Some(false));
        assert_eq!(detras("S.S01E10.mkv", "S.S02E01.mkv"), Some(false));
        assert_eq!(detras("S.S01E02.mkv", "S.S01E05.mkv"), Some(true));
        assert_eq!(detras("S.S01E05.mkv", "S.S01E05.720p.mkv"), None);
        assert_eq!(detras("S.S02E01.mkv", "S.S01E09.mkv"), None);
    }

    #[test]
    fn lo_dejado_a_medias_sale_con_cualquier_motor_y_dice_cuanto_queda() {
        for motor in MOTORES {
            let nombre = "Metropolis (1927).mkv";
            let mut s = con(vec![transferencia_de("aa", motor, nombre, 100.0)]);
            ver(&mut s, "aa", nombre, 3_600.0, 7_200.0);
            let t = unica(&s);
            assert_eq!(t.titulo, "Metropolis (1927)", "{motor:?}");
            assert_eq!(t.como, Como::Lista, "{motor:?}");
            assert_eq!(t.frase(), "Quedan 1 h", "{motor:?}");
            assert_eq!(t.visto(), Some(0.5));
        }
    }

    #[test]
    fn el_episodio_siguiente_sale_aunque_venga_en_otra_descarga_y_de_otro_motor() {
        for motor in MOTORES {
            let (uno, dos) = ("Silo.S01E01.mkv", "Silo.S01E02.720p.mkv");
            let mut s = con(vec![
                transferencia_de("aa", EngineKind::Rqbit, uno, 100.0),
                transferencia_de("bb", motor, dos, 100.0),
            ]);
            ver(&mut s, "aa", uno, 2_990.0, 3_000.0);
            let t = unica(&s);
            assert_eq!(t.que, Que::Siguiente { salta: false }, "{motor:?}");
            assert_eq!(t.capitulo.as_deref(), Some("T1 · E2"));
            assert_eq!(t.sitio.as_ref().map(|x| x.id.as_str()), Some("bb"));
            let siguiente = siguiente_en_otra(&s, "aa", Path::new(uno));
            assert_eq!(siguiente.map(|(x, _)| x.id).as_deref(), Some("bb"));
            let anterior = |id, de| anterior_en_otra(&s, id, Path::new(de)).map(|(x, _)| x.id);
            assert_eq!(anterior("bb", dos).as_deref(), Some("aa"));
            assert_eq!(anterior("aa", uno), None, "delante del primero no hay nada");

            // Aunque ya se haya quitado la descarga del primero.
            s.transferencias.remove(0);
            al_quitar(&mut s, "aa");
            s.continuar.tarjetas = calcular(&s);
            assert_eq!(unica(&s).capitulo.as_deref(), Some("T1 · E2"), "{motor:?}");
        }
    }

    #[test]
    fn lo_que_no_esta_se_dice_y_lo_que_no_se_puede_abrir_aun_tambien() {
        let nombre = "Metropolis (1927).mkv";
        for motor in MOTORES {
            let mut s = con(vec![transferencia_de("aa", motor, nombre, 100.0)]);
            ver(&mut s, "aa", nombre, 3_600.0, 7_200.0);
            for (falta, frase) in [
                (Ausencia::NoEsta, "Se movió o se borró"),
                (Ausencia::DiscoFuera("Cine".into()), "Conecta «Cine»"),
            ] {
                recibir_ausentes(&mut s, HashMap::from([(("aa".to_owned(), 0), falta)]));
                s.continuar.tarjetas = calcular(&s);
                assert_eq!(unica(&s).frase(), frase, "{motor:?}");
            }
            recibir_ausentes(&mut s, HashMap::new());

            s.transferencias[0].estado = EstadoDescarga::Pausada;
            s.transferencias[0].progreso = 40.0;
            s.continuar.tarjetas = calcular(&s);
            let esperado = if motor == EngineKind::Rqbit {
                Como::EnPausa
            } else {
                Como::AlTerminar(40)
            };
            assert_eq!(unica(&s).como, esperado, "{motor:?}");
            s.transferencias[0].estado = EstadoDescarga::Error;
            s.continuar.tarjetas = calcular(&s);
            assert_eq!(unica(&s).como, Como::Parada, "{motor:?}");

            // Desaparece de la lista sin que nadie la quite desde aquí.
            s.transferencias.clear();
            s.continuar.tarjetas = calcular(&s);
            assert_eq!(unica(&s).como, Como::Falta(Ausencia::NoEsta), "{motor:?}");
        }
    }

    #[test]
    fn un_disco_desconectado_no_es_un_archivo_borrado() {
        let nada = Path::new("/Volumes/Undaload de prueba que no existe/a.mkv");
        assert_eq!(
            falta(nada),
            Some(Ausencia::DiscoFuera(
                "Undaload de prueba que no existe".into()
            ))
        );
        let borrado = std::env::temp_dir().join("undaload-no-existe.mkv");
        assert_eq!(falta(&borrado), Some(Ausencia::NoEsta));
        assert_eq!(falta(&std::env::temp_dir()), None);
    }

    #[test]
    fn lo_de_adultos_solo_sale_en_su_sitio() {
        let (normal, sin_pistas) = ("Metropolis (1927).mkv", "Un título cualquiera (2020).mkv");
        let mut s = con(vec![
            transferencia_de("aa", EngineKind::Rqbit, normal, 100.0),
            transferencia_de("bb", EngineKind::Video, sin_pistas, 100.0),
        ]);
        // Su nombre no lo dice: lo sabe la búsqueda de la que salió, y se recuerda con la descarga.
        marcar_adulta(&mut s, "https://ejemplo.org/x");
        aceptada(&mut s, "https://ejemplo.org/x", "bb");
        ver(&mut s, "aa", normal, 600.0, 7_200.0);
        ver(&mut s, "bb", sin_pistas, 600.0, 7_200.0);
        let ids = |s: &State| -> Vec<String> {
            let suyas = a_la_vista(s);
            suyas
                .iter()
                .filter_map(|t| Some(t.sitio.as_ref()?.id.clone()))
                .collect()
        };
        assert_eq!(ids(&s), ["aa"]);
        s.categoria = Some(Category::Adult);
        assert_eq!(ids(&s), ["bb"]);
        // Con el candado echado, ni en su categoría.
        s.preferencias.con_candado = true;
        assert!(ids(&s).is_empty());
        s.preferencias.con_candado = false;
        s.categoria = Some(Category::Movies);
        assert_eq!(ids(&s), ["aa"]);
        // Con todo lo demás, los dos; en su categoría, solo lo suyo.
        s.preferencias.adultos = crate::adultos::Adultos::ConLoDemas;
        let mut juntos = ids(&s);
        juntos.sort();
        assert_eq!(juntos, ["aa", "bb"]);
        s.categoria = Some(Category::Adult);
        assert_eq!(ids(&s), ["bb"]);
        s.categoria = Some(Category::Movies);
        s.preferencias.con_candado = true;
        assert_eq!(ids(&s), ["aa"], "el candado manda");
        s.preferencias.con_candado = false;
        s.preferencias.adultos = crate::adultos::Adultos::NoEnsenarlo;
        assert_eq!(ids(&s), ["aa"]);
        s.preferencias.adultos = crate::adultos::Adultos::EnSuSeccion;
        // Vaciar lo que se ve no toca lo que no se ve.
        vaciar(&mut s);
        s.continuar.tarjetas = calcular(&s);
        s.categoria = Some(Category::Adult);
        assert_eq!(ids(&s), ["bb"]);
    }

    #[test]
    fn quitar_una_la_esconde_hasta_que_se_vuelve_a_ver_y_conserva_por_donde_iba() {
        let nombre = "Metropolis (1927).mkv";
        let mut s = con(vec![transferencia_de(
            "aa",
            EngineKind::Rqbit,
            nombre,
            100.0,
        )]);
        ver(&mut s, "aa", nombre, 600.0, 7_200.0);
        let obra = unica(&s).obra.clone();
        quitar(&mut s, &obra);
        s.continuar.tarjetas = calcular(&s);
        assert!(s.continuar.tarjetas.is_empty());
        assert_eq!(
            por_donde(&s, "otra copia", Path::new(nombre)).map(|v| v.segundo),
            Some(600.0)
        );
        ver(&mut s, "aa", nombre, 700.0, 7_200.0);
        assert_eq!(unica(&s).obra, obra);
    }

    #[test]
    fn asomarse_a_otro_episodio_no_cambia_por_donde_se_va() {
        let (uno, dos) = ("Silo.S01E01.mkv", "Silo.S01E02.mkv");
        let mut s = con(vec![
            transferencia_de("aa", EngineKind::Rqbit, uno, 100.0),
            transferencia_de("bb", EngineKind::Rqbit, dos, 100.0),
        ]);
        ver(&mut s, "aa", uno, 900.0, 3_000.0);
        ver(&mut s, "bb", dos, 4.0, 3_000.0);
        assert_eq!(unica(&s).capitulo.as_deref(), Some("T1 · E1"));
    }

    #[test]
    fn con_malware_no_se_ofrece() {
        let nombre = "Metropolis (1927).mkv";
        let mut s = con(vec![transferencia_de(
            "aa",
            EngineKind::Rqbit,
            nombre,
            100.0,
        )]);
        ver(&mut s, "aa", nombre, 600.0, 7_200.0);
        s.verificaciones.insert(
            "aa".to_owned(),
            crate::state::Verificacion::Hecha(undaload_engines::verificacion::Resumen {
                aislados: vec!["x".into()],
                ..Default::default()
            }),
        );
        assert!(calcular(&s).is_empty());
    }

    #[test]
    fn lo_que_se_vio_con_otra_version_tambien_sale_y_no_inventa_cuanto_queda() {
        let nombre = "Metropolis (1927).mkv";
        let mut s = con(vec![transferencia_de(
            "aa",
            EngineKind::Directa,
            nombre,
            100.0,
        )]);
        let vista = Vista {
            segundo: 2_530.0,
            retraso: 0.0,
        };
        let motores = s.entorno.motores();
        motores
            .store()
            .guardar_vista("aa", 0, vista, 1)
            .expect("guardar");
        completar(&mut s);
        s.continuar.tarjetas = calcular(&s);
        assert_eq!(unica(&s).frase(), "Por 42:10");
        assert_eq!(unica(&s).visto(), None);
    }

    fn publicacion(n: usize, adulta: bool) -> Publicacion {
        Publicacion {
            pagina: format!("https://www.youtube.com/watch?v={n}"),
            titulo: format!("Publicación {n}"),
            de_audio: false,
            duracion: Some(900.0),
            adulta,
            directo: None,
            episodio: false,
        }
    }

    fn a_medias() -> Visto {
        Visto {
            segundo: 300.0,
            duracion: Some(900.0),
            de_audio: false,
            acabado: false,
        }
    }

    #[test]
    fn lo_que_se_ve_en_una_plataforma_se_puede_continuar_y_al_quitarlo_se_olvida() {
        let mut s = con(Vec::new());
        apuntar_publicacion(&mut s, &publicacion(1, false), a_medias());
        s.continuar.tarjetas = calcular(&s);
        let t = s.continuar.tarjetas[0].clone();
        assert_eq!(
            (t.titulo.as_str(), &t.como),
            ("Publicación 1", &Como::Lista)
        );
        assert_eq!(t.frase(), "Quedan 10 min · youtube.com");
        s.sin_red = true;
        assert_eq!(calcular(&s)[0].frase(), "Hace falta conexión");
        s.sin_red = false;
        abrir(&mut s, &t.obra);
        let v = s.viendo.take().expect("se abre");
        assert!(v.de_corrido && v.id == t.obra);
        assert_eq!(
            v.en_linea.expect("en línea").publicacion,
            publicacion(1, false)
        );
        // Quitada, no queda ni su dirección.
        quitar(&mut s, &t.obra);
        assert!(s.continuar.miradas.is_empty() && calcular(&s).is_empty());
    }

    #[test]
    fn lo_publicado_no_se_confunde_con_una_copia_ni_sale_lo_de_adultos_fuera() {
        let mut s = con(Vec::new());
        let mut p = publicacion(1, false);
        p.titulo = "Metropolis (1927)".to_owned();
        apuntar_publicacion(&mut s, &p, a_medias());
        assert!(por_donde(&s, "x", Path::new("Metropolis (1927).mkv")).is_none());
        apuntar_publicacion(&mut s, &publicacion(2, true), a_medias());
        s.continuar.tarjetas = calcular(&s);
        let titulos =
            |s: &State| -> Vec<String> { a_la_vista(s).iter().map(|t| t.titulo.clone()).collect() };
        assert_eq!(titulos(&s), ["Metropolis (1927)"]);
        s.categoria = Some(Category::Adult);
        assert_eq!(titulos(&s), ["Publicación 2"]);
    }

    #[test]
    fn una_publicacion_vista_entera_no_deja_rastro() {
        let mut s = con(Vec::new());
        let p = publicacion(1, false);
        assert!(apuntar_publicacion(&mut s, &p, a_medias()).is_some());
        let entera = Visto {
            segundo: 899.0,
            acabado: true,
            ..a_medias()
        };
        assert!(apuntar_publicacion(&mut s, &p, entera).is_none());
        assert!(s.continuar.miradas.is_empty());
    }

    #[test]
    fn de_las_publicaciones_se_recuerdan_las_ultimas() {
        let mut s = con(Vec::new());
        for n in 0..PUBLICACIONES + 5 {
            apuntar_publicacion(&mut s, &publicacion(n, false), a_medias());
        }
        assert_eq!(s.continuar.miradas.len(), PUBLICACIONES);
    }

    #[test]
    fn un_clic_sigue_sin_volver_a_preguntar() {
        let nombre = "Metropolis (1927).mkv";
        let mut s = con(vec![transferencia_de(
            "n0",
            EngineKind::Directa,
            nombre,
            100.0,
        )]);
        let visto = Visto {
            segundo: 600.0,
            duracion: Some(5_400.0),
            de_audio: false,
            acabado: false,
        };
        apuntar(&mut s, "n0", 0, Path::new(nombre), visto);
        s.continuar.tarjetas = calcular(&s);
        let t = s.continuar.tarjetas[0].clone();
        assert_eq!(t.como, Como::Lista);
        abrir(&mut s, &t.obra);
        assert!(s.viendo.as_ref().is_some_and(|v| v.de_corrido));
    }

    #[test]
    fn un_video_corto_tambien_se_deja_a_medias() {
        let nombre = "Charla corta.mp4";
        let mut s = con(vec![transferencia_de(
            "n0",
            EngineKind::Video,
            nombre,
            100.0,
        )]);
        let mut dejar_en = |segundo: f64| {
            let visto = Visto {
                segundo,
                duracion: Some(100.0),
                de_audio: false,
                acabado: false,
            };
            apuntar(&mut s, "n0", 0, Path::new(nombre), visto);
            calcular(&s).len()
        };
        assert_eq!(dejar_en(60.0), 1, "quedan cuarenta segundos de cien");
        assert_eq!(dejar_en(92.0), 0, "ya son los créditos");
    }

    /// Con quinientas a medias y dos mil descargas, calcular la lista cabe en un fotograma.
    #[test]
    fn con_quinientas_a_medias_no_hay_tirones() {
        let nombre = |i: usize| format!("Documental {i} ({}).mkv", 1930 + i % 90);
        let mut s = con((0..2_000)
            .map(|i| transferencia_de(&format!("n{i}"), EngineKind::Directa, &nombre(i), 100.0))
            .collect());
        for i in 0..500 {
            let visto = Visto {
                segundo: 600.0,
                duracion: Some(5_400.0),
                de_audio: false,
                acabado: false,
            };
            apuntar(&mut s, &format!("n{i}"), 0, Path::new(&nombre(i)), visto);
        }
        assert_eq!(calcular(&s).len(), 500);
        let antes = std::time::Instant::now();
        for _ in 0..5 {
            std::hint::black_box(calcular(&s));
        }
        let una = antes.elapsed() / 5;
        // Sin optimizar y con el Mac ocupado; medido suelto son unos 15 ms.
        println!("calcular con 500 a medias y 2000 descargas: {una:?}");
        assert!(una.as_millis() < 120, "{una:?}");
    }
}

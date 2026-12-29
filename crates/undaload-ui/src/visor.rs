//! Cómo se abre cada cosa. Es el único sitio que lo decide: la Biblioteca, Descargas, los menús, los
//! atajos y el asistente preguntan a [`como_se_abre`], y abren con [`abrir`].
//!
//! Un vídeo y un audio van al reproductor. Lo demás va al visor propio de su especie, si está en
//! [`PROPIOS`], o a lo que sabe hacer macOS. Lo que no se puede abrir dice por qué, y nunca hay un botón
//! que no haga nada. El análisis manda como en [`descarga::acceso`]: aquí no se repite.
//!
//! El escenario (cabecera, cápsula de abajo, Escape, pantalla completa, controles que se apartan, por dónde
//! se iba y pasar al siguiente) es el mismo para todos y está en `vista/visor.rs`. Un visor nuevo solo pone
//! lo suyo: implementa [`Visor`] en su archivo y añade una línea a [`PROPIOS`].

mod comic;
mod comprimido;
pub mod documento;
pub mod gustos;
mod hojear;
mod imagen;
pub(crate) use imagen::poner_de_fondo;
mod lamina;
mod mandos;
pub(crate) use mandos::{desde_el_centro, sin_carril};
mod mesa;
pub(crate) mod muestras;
pub(crate) mod otras;
mod paquete;
pub(crate) mod pieza;
mod regreso;

use std::any::Any;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::{Color, El, Key, KeyEvent, TextEdit, Tx};
use undaload_engines::formatos::{self, Familia};
use undaload_engines::politica::TipoArchivo;
use undaload_engines::salud::{se_llega_a, volumen_ausente};
use undaload_engines::store::{Aparecido, Marca, Store};
use undaload_engines::{EngineKind, descomprimir, restos};

use crate::descarga::{self, Acceso, Que};
use crate::errores::Sujeto;
use crate::icons;
use crate::menus::Linea;
use crate::reproduccion::{self, Clase, natural};
use crate::runtime::Evento;
use crate::state::{Fila, State, Tono};
use crate::teclas::{self, Tecla, tecla as una};
use crate::vista::Lienzo;
pub(crate) use hojear::HOJA;
pub use hojear::Pasar;
pub(crate) use mesa::LUZ;

/// Segundos sin mover el puntero hasta que se esconden los controles, como en el reproductor.
const SIN_TOCAR: f64 = 2.6;
/// Archivos que se miran de una carpeta para saber qué trae.
const MAX_MIRADOS: usize = 20_000;
const MAX_HONDO: usize = 8;

/// Qué es un archivo a la hora de abrirlo, por su nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Especie {
    /// Se ve.
    Video,
    /// Se escucha.
    Musica,
    /// Un cómic en un solo archivo: CBZ, CBR, CB7 o CBT.
    Comic,
    /// Un libro que se recoloca: EPUB, FB2, MOBI…
    Libro,
    /// Una foto o un dibujo.
    Imagen,
    /// Texto, PDF u ofimática.
    Documento,
    /// Un comprimido que se sabe abrir.
    Comprimido,
    /// Puede ejecutar código: de él se enseña qué es y qué lleva, y no se abre nunca desde aquí.
    Programa,
    /// Los pesos de un modelo de IA.
    Modelo,
    /// Una carpeta en la que nada de lo de arriba manda.
    Carpeta,
    /// No se sabe.
    Otro,
}

impl Especie {
    /// Todas.
    pub const TODAS: [Self; 11] = [
        Self::Video,
        Self::Musica,
        Self::Comic,
        Self::Libro,
        Self::Imagen,
        Self::Documento,
        Self::Comprimido,
        Self::Programa,
        Self::Modelo,
        Self::Carpeta,
        Self::Otro,
    ];

    /// La de un archivo. Una carpeta se conoce por lo que trae: [`Self::que_manda`].
    pub fn de(ruta: &Path) -> Self {
        // Una imagen con un DVD o un Blu-ray no trae programas que abrir: se ve.
        if undaload_engines::disco::es_de_video(ruta) {
            return Self::Video;
        }
        // Antes que nada: «película.mkv.command» no es un vídeo.
        let tipo = TipoArchivo::de(ruta);
        // Uno de Office con macros se analiza como un programa, y se lee como los demás: aquí no se ejecutan.
        if tipo.alto_riesgo()
            && formatos::de(ruta).is_some_and(|f| f.al_abrir == formatos::AlAbrir::Macros)
        {
            return Self::Documento;
        }
        if tipo.alto_riesgo() {
            return Self::Programa;
        }
        if descomprimir::es_comprimido(ruta) {
            return Self::Comprimido;
        }
        formatos::de(ruta).map_or(Self::Otro, |f| match f.familia {
            Familia::Video => Self::Video,
            Familia::Musica => Self::Musica,
            Familia::Comic => Self::Comic,
            Familia::Libro => Self::Libro,
            Familia::Imagen => Self::Imagen,
            Familia::Documento => Self::Documento,
            Familia::Comprimido => Self::Comprimido,
            Familia::Programa => Self::Programa,
            Familia::Modelo => Self::Modelo,
            Familia::Otro => Self::Otro,
        })
    }

    /// La de lo que más ocupa entre todos, que es lo que da nombre a una carpeta: las fotos de un álbum
    /// aunque lleve un texto, y el vídeo aunque lleve su carátula.
    pub fn que_manda<'a>(archivos: impl IntoIterator<Item = (&'a Path, u64)>) -> Self {
        let mut suman = [0_u64; Self::TODAS.len()];
        for (ruta, tamano) in archivos {
            // Uno vacío también cuenta: con uno solo, es lo que hay.
            suman[Self::de(ruta) as usize] += tamano.max(1);
        }
        Self::TODAS
            .into_iter()
            .filter(|e| *e != Self::Carpeta && suman[*e as usize] > 0)
            // A igualdad, la que va antes.
            .rev()
            .max_by_key(|e| suman[*e as usize])
            .unwrap_or(Self::Carpeta)
    }

    /// Lo que sabe hacer la app con ella sin un visor propio.
    fn sin_visor(self) -> Con {
        match self {
            Self::Video => Con::Reproductor(Clase::Video),
            Self::Musica => Con::Reproductor(Clase::Audio),
            Self::Imagen | Self::Documento | Self::Comprimido | Self::Otro => Con::VistaRapida,
            Self::Comic | Self::Libro | Self::Carpeta => Con::App,
            Self::Programa | Self::Modelo => Con::Finder,
        }
    }

    /// Cómo se llama uno.
    pub(crate) fn nombre(self) -> &'static str {
        match self {
            Self::Video => t!("Vídeo"),
            Self::Musica => t!("Música"),
            Self::Libro => t!("Libro"),
            Self::Comic => t!("Cómic"),
            Self::Imagen => t!("Imagen"),
            Self::Documento => t!("Documento"),
            Self::Comprimido => t!("Comprimido"),
            Self::Programa => t!("Programa"),
            Self::Modelo => t!("Modelo de IA"),
            Self::Carpeta => t!("Carpeta"),
            Self::Otro => t!("Archivo"),
        }
    }

    pub(crate) fn icono(self) -> &'static rune::Icon {
        match self {
            Self::Video => &icons::PELICULA,
            Self::Musica => &icons::MUSICA,
            Self::Libro => &icons::LIBRO,
            Self::Comic => &icons::COMIC,
            Self::Imagen => &icons::IMAGEN,
            Self::Documento => &icons::DOCUMENTO,
            Self::Programa => &icons::PROGRAMA,
            Self::Modelo => &icons::MODELO,
            Self::Carpeta => &icons::CARPETA,
            Self::Comprimido | Self::Otro => &icons::OTROS,
        }
    }

    /// Lo que pone el botón de su visor.
    pub fn verbo(self) -> &'static str {
        match self {
            Self::Video => t!("Ver"; "un vídeo"),
            Self::Imagen => t!("Ver"),
            Self::Musica => t!("Escuchar"),
            Self::Comic | Self::Libro | Self::Documento => t!("Leer"),
            Self::Comprimido => t!("Ver lo que trae"),
            Self::Programa => t!("Ver qué lleva"),
            Self::Modelo | Self::Carpeta | Self::Otro => t!("Abrir"),
        }
    }
}

/// Con qué se abre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Con {
    /// El reproductor.
    Reproductor(Clase),
    /// El visor propio de su especie.
    Visor,
    /// La vista rápida de macOS.
    VistaRapida,
    /// Su app.
    App,
    /// Nada: se enseña dónde está.
    Finder,
}

impl Con {
    /// La opción de una descarga que hace esto mismo: así hay un solo camino.
    pub fn que(self) -> Que {
        match self {
            Self::Reproductor(_) | Self::Visor => Que::Ver,
            Self::VistaRapida => Que::Mirar,
            Self::App => Que::Abrir,
            Self::Finder => Que::Finder,
        }
    }
}

/// Cómo se abre algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apertura {
    pub especie: Especie,
    pub con: Con,
    /// Lo que pone su botón.
    pub verbo: &'static str,
    /// Por qué ahora no.
    pub no: Option<String>,
}

/// Algo que se quiere abrir.
#[derive(Clone, Copy, Debug)]
pub enum Cosa<'a> {
    /// Una descarga: lo que mande en ella, o por donde se iba.
    Descarga(&'a Fila),
    /// Un archivo concreto de una descarga.
    DeDescarga(&'a Fila, &'a Path),
    /// Un archivo o una carpeta de la persona, que no viene de ninguna descarga.
    Suya(&'a Path),
}

/// Qué es una descarga, por lo que trae.
pub fn especie_de(s: &State, f: &Fila) -> Especie {
    if let Some(clase) = s.para_ver.get(&f.id) {
        return match clase {
            Clase::Video => Especie::Video,
            Clase::Audio => Especie::Musica,
        };
    }
    if let Some(especie) = s.visor.trae.get(&f.id) {
        return *especie;
    }
    let ruta = f.ruta.as_deref().filter(|r| !r.is_empty());
    let ruta = Path::new(ruta.unwrap_or(&f.nombre));
    match Especie::de(ruta) {
        // De una carpeta todavía no se sabe qué trae. Solo un torrent puede serlo: lo demás es un archivo.
        Especie::Otro if ruta.extension().is_none() && f.motor == EngineKind::Rqbit => {
            Especie::Carpeta
        }
        especie => especie,
    }
}

/// Cómo se abre `cosa`. No toca el disco: vale para pintar.
pub fn como_se_abre(s: &State, cosa: Cosa<'_>) -> Apertura {
    let (especie, fila) = match cosa {
        Cosa::Descarga(f) => (especie_de(s, f), Some(f)),
        Cosa::DeDescarga(f, ruta) => (Especie::de(ruta), Some(f)),
        Cosa::Suya(ruta) => (Especie::de(ruta), None),
    };
    let suya = match cosa {
        Cosa::Descarga(f) => Path::new(f.ruta.as_deref().unwrap_or(&f.nombre)),
        Cosa::DeDescarga(_, ruta) | Cosa::Suya(ruta) => ruta,
    };
    let (con, verbo) = con_que(especie, suya);
    let archivo = match cosa {
        Cosa::DeDescarga(_, ruta) => Some(ruta),
        Cosa::Descarga(_) | Cosa::Suya(_) => None,
    };
    let no = fila.and_then(|f| por_que_no(s, f, archivo, con));
    Apertura {
        especie,
        con,
        verbo,
        no,
    }
}

/// Lo que pone el botón de abrir una descarga, se pueda ya o no. Lo pregunta quien hace la lista de lo que se puede,
/// que es de donde sale el porqué: [`como_se_abre`] le devolvería la pregunta.
pub(crate) fn verbo_de(s: &State, f: &Fila) -> &'static str {
    con_que(
        especie_de(s, f),
        Path::new(f.ruta.as_deref().unwrap_or(&f.nombre)),
    )
    .1
}

/// Con qué se abre algo de esa especie, y cómo se dice.
fn con_que(especie: Especie, suya: &Path) -> (Con, &'static str) {
    let con = if tiene_visor(especie) && !(especie == Especie::Programa && es_carpeta(suya)) {
        Con::Visor
    } else {
        especie.sin_visor()
    };
    let se_mira = suya
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(formatos::se_mira);
    let verbo = match con {
        Con::Visor if especie == Especie::Documento && se_oye(suya) => t!("Escuchar"),
        Con::Visor if especie == Especie::Documento && se_mira => t!("Ver"),
        Con::Reproductor(_) | Con::Visor => especie.verbo(),
        Con::VistaRapida => t!("Vista rápida"),
        Con::App => t!("Abrir"),
        Con::Finder => t!("Mostrar en el Finder"),
    };
    (con, verbo)
}

/// Una app o un complemento de macOS es una carpeta, aunque el Finder la enseñe como un archivo: no hay qué leer.
fn es_carpeta(ruta: &Path) -> bool {
    const PAQUETES: [&str; 17] = [
        "app",
        "framework",
        "kext",
        "plugin",
        "prefpane",
        "saver",
        "qlgenerator",
        "mdimporter",
        "component",
        "vst",
        "vst3",
        "aaxplugin",
        "clap",
        "workflow",
        "action",
        "scptd",
        "mpkg",
    ];
    let suya = ruta.extension().and_then(|e| e.to_str());
    suya.is_some_and(|e| PAQUETES.iter().any(|p| e.eq_ignore_ascii_case(p)))
}

fn se_oye(ruta: &Path) -> bool {
    undaload_engines::taller::melodia::lo_parece(&ruta.to_string_lossy())
}

/// Por qué no se puede llegar a lo de una descarga todavía, o a uno de sus archivos.
fn por_que_no(s: &State, f: &Fila, archivo: Option<&Path>, con: Con) -> Option<String> {
    // Un vídeo que está bajando ya se puede ver, y lo que no se dio por bueno se ve tras explicarlo.
    if let Con::Reproductor(_) = con {
        return (!descarga::se_puede_ver(s, f)).then(|| falta(s, f));
    }
    let entera = f.terminada() || s.propias.contains(&f.id);
    let llega = archivo.map_or_else(
        || descarga::acceso_para_trabajar(s, f),
        |ruta| descarga::acceso_de(s, f, ruta),
    );
    let libre = entera && llega == Acceso::Libre;
    (!libre).then(|| falta(s, f))
}

fn falta(s: &State, f: &Fila) -> String {
    descarga::opciones(s, f)
        .into_iter()
        .find(|o| o.que == Que::Mirar)
        .and_then(|o| o.no)
        .unwrap_or_else(|| {
            if reproduccion::con_malware(s, &f.id) {
                t!("el análisis encontró malware").to_owned()
            } else if f.terminada() {
                t!("falta analizarla").to_owned()
            } else {
                t!("aún no ha terminado de descargarse").to_owned()
            }
        })
}

/// Lo que se está viendo en un visor.
#[derive(Clone, Debug, PartialEq)]
pub struct Pase {
    /// De qué descarga es, si es de alguna.
    pub descarga: Option<String>,
    pub especie: Especie,
    /// Cómo se llama, para la cabecera.
    pub titulo: String,
    /// Los de su misma especie que van con él, por orden, incluido él: las fotos del álbum, los números de
    /// la serie, las pistas del disco.
    pub hermanos: Vec<PathBuf>,
    /// Cuál de ellos es.
    pub puesto: usize,
    /// Con qué se recuerda por dónde se iba: aguanta que se renombre, se mueva o se duplique.
    pub clave: String,
    /// Por dónde se dejó la última vez.
    pub marca: Option<Marca>,
    /// El visor quiere cerrarse: lo hace el escenario en cuanto acabe lo que esté haciendo.
    cierra: bool,
}

impl Pase {
    /// El archivo que se está viendo.
    pub fn ruta(&self) -> &Path {
        &self.hermanos[self.puesto]
    }

    /// De qué se habla si algo sale mal con él.
    pub(crate) fn sujeto(&self) -> crate::errores::Sujeto {
        crate::errores::Sujeto::archivo(self.ruta())
    }

    /// Pide que se cierre el visor.
    pub fn cerrar(&mut self) {
        self.cierra = true;
    }
}

/// Lo que un visor pone en el escenario.
pub(crate) struct Partes {
    /// El contenido: ocupa la ventana entera, por debajo de la cabecera y de la cápsula.
    pub escenario: El,
    /// Lo que va bajo el título: «14–15 de 48».
    pub detalle: Option<String>,
    /// Botones a la derecha de la cabecera.
    pub acciones: Vec<El>,
    /// Lo que va en la cápsula de vidrio de abajo.
    pub capsula: Option<El>,
    /// La cápsula mide lo que lleva dentro, y no lo más que puede.
    pub abraza: bool,
    /// Lo que se abre encima de todo: menús, paneles.
    pub capas: Vec<El>,
    /// Los controles no se apartan solos.
    pub fijos: bool,
}

impl Partes {
    /// Solo el contenido.
    pub fn de(escenario: El) -> Self {
        Self {
            escenario,
            detalle: None,
            acciones: Vec::new(),
            capsula: None,
            abraza: false,
            capas: Vec::new(),
            fijos: false,
        }
    }
}

/// Lo que un trabajo de fondo le cuenta a su visor.
pub type Noticia = Box<dyn Any + Send>;

/// Un visor propio. Mientras se le llama está fuera de [`Visores::abierto`]: lo suyo es `self`, y lo de la app,
/// `s`. Lo que tarde (leer el disco, decodificar) va aparte y vuelve por [`avisar`]; lo que venga de
/// Internet se abre y se decodifica encerrado, en `undaload-engines`, nunca aquí.
pub(crate) trait Visor: Any + Debug {
    /// Lo que se ve. Los botones llegan a él con [`con`].
    fn pintar(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes;

    /// Se mira a oscuras: fotos, viñetas. Lo que se lee sigue el tema de la app.
    fn de_noche(&self) -> bool {
        false
    }

    /// Una tecla sin ⌘, ⌃ ni ⌥, antes que el escenario. Dice si es suya.
    fn tecla(&mut self, _s: &mut State, _pase: &mut Pase, _ev: &KeyEvent, _tx: &mut Tx) -> bool {
        false
    }

    /// Ya se ve lo suyo: una captura espera a esto.
    fn listo(&self) -> bool {
        true
    }

    /// ⌘C. Dice si es suya.
    fn copiar(&mut self, _s: &mut State, _pase: &mut Pase, _tx: &mut Tx) -> bool {
        false
    }

    /// Las páginas o la foto que se están mirando, para leer el texto que haya escrito en ellas.
    fn a_la_vista(&self) -> Vec<(undaload_engines::taller::Documento, u32)> {
        Vec::new()
    }

    /// Se puede llevar a su propia ventana, para leer otra cosa a la vez.
    fn se_lleva(&self) -> bool {
        false
    }

    /// Hay un campo en el que se escribe: las letras son suyas, y no atajos.
    fn escribe(&self) -> bool {
        false
    }

    /// Enseña el mar en calma, que entonces tiene que moverse.
    fn agua(&self, _s: &State) -> bool {
        false
    }

    /// Una tecla con ⌘: buscar dentro, imprimir, la letra más grande. Dice si es suya.
    fn orden(&mut self, _s: &mut State, _pase: &mut Pase, _ev: &KeyEvent, _tx: &mut Tx) -> bool {
        false
    }

    /// El color del papel, si no es el de la app. El escenario pone sus controles a juego.
    fn papel(&self, _s: &State) -> Option<Color> {
        None
    }

    /// Guarda lo que se esté escribiendo y lo da por acabado. Dice si había algo. Solo se tira lo que se quita a propósito.
    fn a_salvo(&mut self, _s: &mut State) -> bool {
        false
    }

    /// Escape: cierra lo que tenga abierto encima. Si no hay nada, se cierra el visor.
    fn escapar(&mut self) -> bool {
        false
    }

    /// En cada vuelta de `poll`, para lo que se mueve. Dice si hay que volver a pintar.
    fn latir(&mut self, _s: &mut State, _pase: &mut Pase, _ahora: f64, _tx: &mut Tx) -> bool {
        false
    }

    /// Ha acabado algo que pidió con [`avisar`].
    fn recibir(&mut self, _s: &mut State, _pase: &mut Pase, _noticia: Noticia) {}

    /// Lo que ofrece en su menú, además de lo que se hace con cualquier archivo.
    fn ofrece(&self, _s: &State, _pase: &Pase) -> Vec<Linea> {
        Vec::new()
    }

    /// Hace una de las que ofrece.
    fn hacer(&mut self, _s: &mut State, _pase: &mut Pase, _orden: &str, _tx: &mut Tx) {}

    /// Han cambiado por fuera el archivo que se está viendo: desde ahora se recuerda con otra clave.
    fn otra_clave(&mut self, _clave: &str) {}

    /// Por dónde se va, para guardarlo al cerrar o al pasar a otro.
    fn marca(&self) -> Option<Marca> {
        None
    }
}

type Crear = fn(&mut State, &Pase) -> Box<dyn Visor>;

/// Los visores propios.
const PROPIOS: &[(Especie, Crear)] = &[
    (Especie::Comprimido, comprimido::nuevo),
    (Especie::Comic, comic::nuevo),
    (Especie::Imagen, imagen::nuevo),
    (Especie::Libro, documento::nuevo),
    (Especie::Documento, documento::nuevo),
    (Especie::Modelo, documento::nuevo),
    (Especie::Programa, paquete::nuevo),
    (Especie::Otro, documento::nuevo),
];

/// ¿Se abre en un visor propio, y no en el reproductor ni fuera?
pub fn tiene_visor(especie: Especie) -> bool {
    propio(especie).is_some()
}

fn propio(especie: Especie) -> Option<Crear> {
    PROPIOS
        .iter()
        .find(|(e, _)| *e == especie)
        .map(|(_, crear)| *crear)
}

/// Todo lo de los visores que hay que recordar.
#[derive(Debug, Default)]
pub struct Visores {
    /// El que se está viendo.
    pub abierto: Option<Box<Abierto>>,
    /// En qué ventana está. Nada es la de la app.
    pub(crate) ventana: otras::Ventana,
    /// De qué es, mientras el escenario se lo presta a su visor.
    pub(crate) en_uso: Option<crate::errores::Sujeto>,
    /// Lo que trae cada torrent que no es vídeo ni audio.
    pub trae: HashMap<String, Especie>,
    /// Por dónde se dejó cada archivo, por su [`clave`].
    pub marcas: HashMap<String, Marca>,
    /// Lo que se estaba leyendo cuando se apagó la búsqueda privada: hasta que se vuelva a abrir, no se apunta.
    pub(crate) en_privado: HashSet<String>,
    /// Cómo se lee cada serie; nada hasta que se abre el primer cómic.
    pub gustos: Option<gustos::Recuerdo>,
    /// Con qué se arranca el taller, si no es con este programa: lo ponen las pruebas.
    pub lanzador: Option<undaload_engines::taller::Lanzador>,
    /// El visor pide pasar a otro hermano: se hace al devolverlo a su sitio.
    pub(crate) pasa: Option<isize>,
    /// El visor pide enseñar los controles, o quitarlos si ya están.
    pub(crate) alternar: bool,
    /// Lo que medía la ventana la última vez que se pintó con un visor.
    medida: Cell<[f32; 2]>,
    /// El alto de la hoja que se lee: de él sale el agua que cabe debajo.
    pub(crate) hoja: Cell<f32>,
    /// Lo que se escribe para buscar dentro, y lo que se escribe en una nota o en una casilla. Van aquí
    /// porque los campos de texto llegan a ellos desde el estado.
    pub(crate) busca: TextEdit,
    /// Lo que hay que buscar al abrir ese archivo, y en qué página o parte está.
    pub(crate) por_buscar: Option<(PathBuf, String, u32)>,
    /// La nota por la que se abre ese archivo: se va a ella.
    pub(crate) por_nota: Option<(PathBuf, Option<String>, documento::todas::Donde)>,
    /// OpenDyslexic ya se puede usar.
    pub(crate) con_letra: bool,
    /// La contraseña que se escribe para un comprimido.
    pub(crate) clave: TextEdit,
    pub(crate) escribe: TextEdit,
    /// El que sigue en el sitio del que está trabajando: quien abre un archivo aún no sabe con qué se ve.
    pub(crate) relevo: Option<Box<dyn Visor>>,
    /// Lo que está de paso mientras suena una música escrita.
    pub(crate) suena: Option<documento::Suelta>,
    /// Lo que se ha sacado de un comprimido y hay que enseñar encima en cuanto el visor suelte el estado.
    por_entrar: Option<(PathBuf, String)>,
    /// Los que esperan debajo: el comprimido del que se ha sacado lo que se está viendo.
    debajo: Vec<Abierto>,
    /// La ventana está a pantalla completa; lo mira la vista.
    pub(crate) entero: Cell<bool>,
    /// El de ahora: lo que llegue para otro no vale.
    numero: u64,
    /// Lo que se ha pedido abrir y aún se busca en el disco.
    pedido: Option<Pedido>,
}

/// Un archivo que se ha pedido abrir.
#[derive(Debug)]
struct Pedido {
    numero: u64,
    descarga: Option<String>,
    /// Ese o, si no se ha dicho cuál, donde está la descarga.
    ruta: PathBuf,
}

impl Visores {
    /// Qué se está viendo, si se ve algo.
    pub fn especie(&self) -> Option<Especie> {
        self.abierto.as_ref().map(|a| a.pase.especie)
    }
}

impl Visores {
    /// No hay ningún visor a medio abrir.
    #[must_use]
    pub fn listo(&self) -> bool {
        self.pedido.is_none() && self.abierto.as_ref().is_none_or(|a| a.visor.listo())
    }

    /// ¿Hay algo abierto, a la vista o debajo?
    pub(crate) fn hay_alguno(&self) -> bool {
        self.abierto.is_some() || !self.debajo.is_empty()
    }

    /// El alto de la ventana la última vez que se pintó.
    pub(crate) fn alto(&self) -> f32 {
        self.medida.get()[1]
    }

    /// La ventana ya no mide lo que medía cuando el visor abierto colocó lo suyo.
    pub(crate) fn cambia_de_tamano(&self, mide: [f32; 2]) -> bool {
        self.abierto.is_some() && self.medida.replace(mide) != mide
    }
}

/// Un visor abierto, con lo que el escenario sabe de él.
#[derive(Debug)]
pub struct Abierto {
    pub(crate) pase: Pase,
    pub(crate) visor: Box<dyn Visor>,
    /// Los controles están a la vista.
    pub(crate) controles: bool,
    /// Se ha movido el puntero o se ha pulsado algo.
    pub(crate) movido: Cell<bool>,
    quieto_desde: f64,
    /// Los controles no se apartan; lo dice lo último que se pintó.
    pub(crate) fijos: Cell<bool>,
    /// Lo hizo otro visor que el de su especie; los hermanos se abren igual.
    crear: Option<Crear>,
}

/// Algo que se ha pedido abrir, mientras se mira en el disco.
#[derive(Debug)]
pub struct Hallado {
    numero: u64,
    descarga: Option<String>,
    especie: Especie,
    hermanos: Vec<PathBuf>,
    puesto: usize,
    clave: String,
    /// Se pidió ese archivo y no lo que hubiera.
    elegido: bool,
    /// Lo suyo vino de otro Mac y esperaba a que apareciera.
    esperado: Option<Aparecido>,
}

/// Abre `cosa` por donde le toque. De lo que no se puede dice por qué.
pub fn abrir(s: &mut State, cosa: Cosa<'_>, tx: &mut Tx) {
    // Lo de «sin apuntarlo» es de lo que se abrió así, no de lo siguiente que se elija.
    s.cine.sin_apuntar = false;
    let como = como_se_abre(s, cosa);
    if let Cosa::Descarga(f) | Cosa::DeDescarga(f, _) = cosa
        && let Some(no) = como.no
    {
        // El mismo camino que su menú, que ofrece repetir el análisis si es lo que falta.
        if matches!(cosa, Cosa::Descarga(_)) || !f.terminada() {
            crate::entregar::hacer(s, &f.id, Que::Mirar, tx);
        } else {
            s.avisar(
                Tono::Mal(Sujeto::descarga(&f.id)),
                tf!("Ahora no se puede: {no}"),
            );
        }
        return;
    }
    let ruta = match cosa {
        Cosa::Descarga(f) => f.ruta.as_deref().map(Path::new),
        Cosa::DeDescarga(_, ruta) | Cosa::Suya(ruta) => Some(ruta),
    };
    // Un `.strm` solo lleva una dirección: se deja en Añadir, como con doble clic.
    if let Some(ruta) = ruta.filter(|r| undaload_engines::strm::lo_es(r))
        && crate::runtime::atender_archivos(s, &[ruta.to_owned()]).is_empty()
    {
        return;
    }
    match (como.con, cosa) {
        (Con::Reproductor(_), Cosa::Descarga(f)) => reproduccion::ver_descarga(s, &f.id, false),
        (Con::Reproductor(_), Cosa::DeDescarga(f, ruta)) => {
            reproduccion::ver_de_descarga(s, &f.id, ruta);
        }
        (Con::Reproductor(_), Cosa::Suya(ruta)) => reproduccion::ver_suyo(s, ruta),
        (Con::Visor, Cosa::Descarga(f)) => {
            let raices = descarga::lo_suyo(s, f);
            buscar(s, Some(f.id.clone()), como.especie, raices, None);
        }
        (Con::Visor, Cosa::DeDescarga(f, ruta)) => {
            let raices = descarga::lo_suyo(s, f);
            let id = Some(f.id.clone());
            buscar(s, id, como.especie, raices, Some(ruta.to_owned()));
        }
        (Con::Visor, Cosa::Suya(ruta)) => {
            // Los de al lado, y no los de más adentro: puede ser la carpeta de toda la vida.
            let raices = al_lado(ruta);
            buscar(s, None, como.especie, raices, Some(ruta.to_owned()));
        }
        (Con::VistaRapida | Con::App | Con::Finder, Cosa::Descarga(f)) => {
            crate::entregar::hacer(s, &f.id, como.con.que(), tx);
        }
        (con @ (Con::VistaRapida | Con::App | Con::Finder), Cosa::DeDescarga(_, ruta))
        | (con @ (Con::VistaRapida | Con::App | Con::Finder), Cosa::Suya(ruta)) => {
            crate::entregar::entregar_archivo(s, ruta, con.que(), tx);
        }
    }
}

/// Abre la imagen de una ficha, que no está en el disco ni pasa por él.
pub(crate) fn abrir_imagen_de_muestra(
    s: &mut State,
    titulo: &str,
    ancho: u32,
    alto: u32,
    mut rgba: Vec<u8>,
) -> bool {
    let Some(cuantos) = (ancho as usize)
        .checked_mul(alto as usize)
        .and_then(|pixeles| pixeles.checked_mul(4))
    else {
        return false;
    };
    if ancho == 0 || alto == 0 || ancho > 1_440 || alto > 1_440 || rgba.len() != cuantos {
        return false;
    }
    for punto in rgba.as_chunks_mut::<4>().0 {
        punto.swap(0, 2);
    }
    let cuadro = lamina::Cuadro::inventado(ancho, alto, rgba);
    let hoja = mesa::Hoja {
        nombre: titulo.chars().take(120).collect(),
        de: mesa::De::Nada,
        numero: 0,
        medida: Some([ancho as f32, alto as f32]),
        trazos: false,
        fallo: None,
    };
    let imagen = imagen::Imagen::de_muestra(s, hoja, cuadro);
    let pase = Pase {
        descarga: None,
        especie: Especie::Imagen,
        titulo: titulo.chars().take(120).collect(),
        // El visor de una muestra no usa esta ruta: sus bytes ya están en `mesa`.
        hermanos: vec![PathBuf::from("muestra-de-internet.jpg")],
        puesto: 0,
        clave: "muestra-de-internet".to_owned(),
        marca: None,
        cierra: false,
    };
    s.visor.gustos = Some(gustos::Recuerdo::default());
    s.visor.abierto = Some(Box::new(Abierto {
        pase,
        visor: Box::new(imagen),
        controles: true,
        movido: Cell::new(false),
        quieto_desde: 0.0,
        fijos: Cell::new(false),
        crear: None,
    }));
    true
}

/// Abre un archivo como lo que es por dentro, diga lo que diga su nombre.
pub(crate) fn abrir_como(s: &mut State, descarga: Option<&str>, ruta: &Path, especie: Especie) {
    match especie {
        Especie::Video | Especie::Musica => match descarga {
            Some(id) => reproduccion::ver_de_descarga(s, id, ruta),
            None => reproduccion::ver_suyo(s, ruta),
        },
        _ => buscar(
            s,
            descarga.map(str::to_owned),
            especie,
            vec![ruta.to_owned()],
            Some(ruta.to_owned()),
        ),
    }
}

/// Enseña el paquete de una descarga de la que ya se sabe qué trae: para las escenas.
pub(crate) fn de_muestra_paquete(s: &mut State, id: &str, nombre: &str) {
    let ruta = Path::new("/Users/ana/Downloads/Undaload").join(nombre);
    let pase = Pase {
        descarga: Some(id.to_owned()),
        especie: Especie::Programa,
        titulo: titulo(&ruta),
        hermanos: vec![ruta],
        puesto: 0,
        clave: String::new(),
        marca: None,
        cierra: false,
    };
    poner(s, 0, pase, None);
}

/// Abre en su visor un archivo suelto, sin más: para las escenas.
pub(crate) fn abrir_suelto(s: &mut State, ruta: &Path) {
    buscar(
        s,
        None,
        Especie::de(ruta),
        al_lado(ruta),
        Some(ruta.to_owned()),
    );
}

/// Qué parte de lo que hay junto a un archivo de la persona se mira.
fn al_lado(ruta: &Path) -> Vec<PathBuf> {
    ruta.parent().map(Path::to_owned).into_iter().collect()
}

/// Mira en el disco qué hay que enseñar, fuera del hilo de la interfaz: puede ser de red o estar dormido.
fn buscar(
    s: &mut State,
    descarga: Option<String>,
    especie: Especie,
    raices: Vec<PathBuf>,
    pedido: Option<PathBuf>,
) {
    let numero = s.entorno.numero();
    s.visor.pedido = Some(Pedido {
        numero,
        descarga: descarga.clone(),
        ruta: pedido
            .clone()
            .or_else(|| raices.first().cloned())
            .unwrap_or_default(),
    });
    let hondo = if descarga.is_some() { MAX_HONDO } else { 0 };
    let empezados: HashMap<String, bool> = s
        .visor
        .marcas
        .iter()
        .map(|(clave, m)| (clave.clone(), m.avance() < 1.0))
        .collect();
    let (buzon, motores) = (s.entorno.buzon(), s.entorno.motores());
    s.entorno.lanzar(async move {
        let hallado = tokio::task::spawn_blocking(move || {
            let (mut hermanos, mut puesto, clave) =
                hermanos(&raices, hondo, especie, pedido.as_deref(), &empezados)?;
            let esperado = se_esperaba(motores.store(), &hermanos[puesto]);
            // Una foto llamada «.txt» es una foto. Se mira solo el que se va a abrir.
            let suya = formatos::por_dentro(&hermanos[puesto]).ok().flatten();
            let real = suya
                .map(|e| Especie::de(Path::new(&format!("x.{e}"))))
                .filter(|e| Especie::de(&hermanos[puesto]) == especie && *e != especie);
            if real.is_some() {
                (hermanos, puesto) = (vec![hermanos.swap_remove(puesto)], 0);
            }
            let especie = real.unwrap_or(especie);
            Some(Hallado {
                numero,
                descarga,
                especie,
                hermanos,
                puesto,
                clave,
                elegido: pedido.is_some(),
                esperado,
            })
        })
        .await
        .ok()
        .flatten();
        buzon.enviar(Evento::ParaVisor(numero, hallado));
    });
}

/// Si lo suyo vino de otro Mac y aún no había aparecido, desde ahora es de este.
fn se_esperaba(store: &Store, ruta: &Path) -> Option<Aparecido> {
    use std::os::unix::fs::MetadataExt as _;
    let datos = ruta.metadata().ok()?;
    store
        .se_abre(ruta, datos.len(), datos.mtime())
        .inspect_err(|e| undaload_sistema::diario::anotar("visor", e))
        .ok()?
}

/// Los archivos de una especie que hay en unas rutas, por orden, y cuál se abre: el pedido; si no, el que se
/// dejó a medias; si no, el primero.
fn hermanos(
    raices: &[PathBuf],
    hondo: usize,
    especie: Especie,
    pedido: Option<&Path>,
    empezados: &HashMap<String, bool>,
) -> Option<(Vec<PathBuf>, usize, String)> {
    let mut todos: Vec<(PathBuf, String)> = recorrer(raices, hondo)
        .into_iter()
        .filter(|(ruta, _)| Especie::de(ruta) == especie || pedido == Some(ruta))
        .map(|(ruta, datos)| {
            let clave = clave(&ruta, &datos);
            (ruta, clave)
        })
        .collect();
    todos.sort_by_cached_key(|(ruta, _)| natural(&crate::formato::llano(&ruta.to_string_lossy())));
    // Se ha pedido ese: si macOS no deja mirar su carpeta, está oculto o es un enlace, se ve él solo.
    if let Some(pedido) = pedido
        && !todos.iter().any(|(ruta, _)| ruta == pedido)
    {
        let real = pedido.canonicalize().ok()?;
        let datos = real.metadata().ok().filter(std::fs::Metadata::is_file)?;
        let clave = clave(&real, &datos);
        return Some((vec![real], 0, clave));
    }
    let puesto = match pedido {
        Some(pedido) => todos.iter().position(|(ruta, _)| ruta == pedido)?,
        None => todos
            .iter()
            .position(|(_, clave)| empezados.get(clave) == Some(&true))
            .unwrap_or(0),
    };
    let clave = todos.get(puesto)?.1.clone();
    Some((
        todos.into_iter().map(|(ruta, _)| ruta).collect(),
        puesto,
        clave,
    ))
}

/// Lo que dice el disco de un archivo. Nada también si su disco es de la red y no contesta: aquí no se espera por él.
fn datos_de(ruta: &Path) -> Option<std::fs::Metadata> {
    volumen_ausente(ruta)
        .is_none()
        .then(|| ruta.symlink_metadata().ok())?
}

/// Los archivos de unas rutas, sin seguir enlaces ni contar lo oculto.
pub(crate) fn recorrer(raices: &[PathBuf], hondo: usize) -> Vec<(PathBuf, std::fs::Metadata)> {
    let mut hay = Vec::new();
    let mut pendientes: Vec<(PathBuf, usize)> = raices.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((ruta, nivel)) = pendientes.pop() {
        let oculto = nivel > 0
            && ruta
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        let Ok(datos) = ruta.symlink_metadata() else {
            continue;
        };
        if oculto || restos::es_resto(&datos) {
            continue;
        }
        if datos.is_dir() && nivel <= hondo {
            let dentro = std::fs::read_dir(&ruta).into_iter().flatten().flatten();
            pendientes.extend(dentro.map(|e| (e.path(), nivel + 1)));
        } else if datos.is_file() {
            hay.push((ruta, datos));
        }
        if hay.len() + pendientes.len() > MAX_MIRADOS {
            break;
        }
    }
    hay
}

/// Con qué se recuerda por dónde se iba en un archivo. Renombrarlo, moverlo o clonarlo no cambia ni lo que
/// mide ni su fecha.
pub fn clave(ruta: &Path, datos: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt as _;
    clave_de(ruta, datos.len(), datos.mtime())
}

/// Como [`clave`], con lo que ya se sabe del archivo.
pub fn clave_de(ruta: &Path, tamano: u64, modificado: i64) -> String {
    undaload_engines::store::clave_de_lectura(ruta, tamano, modificado)
}

/// Ha llegado lo que se pidió abrir.
pub(crate) fn recibir_hallado(s: &mut State, numero: u64, hallado: Option<Hallado>) {
    let lo_pidio = |v: &Visores| v.pedido.as_ref().is_some_and(|p| p.numero == numero);
    otras::con_quien(s, lo_pidio, |s| poner_hallado(s, numero, hallado));
}

fn poner_hallado(s: &mut State, numero: u64, hallado: Option<Hallado>) {
    // Si entre tanto se pidió otra cosa, no vale.
    let Some(pedido) = s.visor.pedido.take_if(|p| p.numero == numero) else {
        return;
    };
    let Some(mut h) = hallado else {
        crate::movido::decir(s, pedido.descarga.as_deref(), &pedido.ruta);
        return;
    };
    if let Some(suyo) = h.esperado.take() {
        crate::continuar::aparecen(s, &[suyo]);
    }
    // Mientras se buscaba pudo salir algo del análisis.
    if let Some(id) = &h.descarga {
        let f = s.fila_por_id(id);
        let llega = |ruta: &PathBuf| {
            f.as_ref()
                .is_some_and(|f| descarga::acceso_de(s, f, ruta) == Acceso::Libre)
        };
        if !llega(&h.hermanos[h.puesto]) {
            s.avisar(
                Tono::Mal(Sujeto::archivo(&h.hermanos[h.puesto])),
                t!("Ahora no se puede abrir"),
            );
            return;
        }
        // De los que van con él, solo los que también se pueden abrir.
        let este = h.hermanos[h.puesto].clone();
        h.hermanos.retain(llega);
        h.puesto = h.hermanos.iter().position(|r| *r == este).unwrap_or(0);
    }
    if !tiene_visor(h.especie) {
        // Por dentro no es lo que decía su nombre, y aquí no se enseña.
        let ruta = &h.hermanos[h.puesto];
        match h.especie {
            Especie::Video | Especie::Musica => {
                abrir_como(s, h.descarga.as_deref(), ruta, h.especie);
            }
            _ => crate::que_es::abrir(s, h.descarga.clone(), ruta, None),
        }
        return;
    }
    let marca = s.visor.marcas.get(&h.clave).cloned();
    let titulo = titulo(&h.hermanos[h.puesto]);
    // Una carpeta que se dejó a medias leyéndola como un cómic sigue siéndolo, salvo que se pida una imagen suya.
    let como_comic = !h.elegido
        && h.especie == Especie::Imagen
        && marca.as_ref().is_some_and(|m| m.avance() < 1.0)
        && comic::es_de_carpeta(marca.as_ref());
    poner(
        s,
        h.numero,
        Pase {
            descarga: h.descarga,
            especie: h.especie,
            titulo,
            hermanos: h.hermanos,
            puesto: h.puesto,
            clave: h.clave,
            marca,
            cierra: false,
        },
        como_comic.then_some(comic::de_imagenes as Crear),
    );
}

fn titulo(ruta: &Path) -> String {
    let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
    crate::obra::titulo(&nombre)
}

fn poner(s: &mut State, numero: u64, pase: Pase, otro: Option<Crear>) {
    let Some(crear) = otro.or_else(|| propio(pase.especie)) else {
        return;
    };
    cerrar(s);
    s.visor.busca = TextEdit::default();
    if reproduccion::en_la_ventana(s).is_some() {
        reproduccion::apartar(s);
    }
    s.visor.numero = numero;
    s.visor.medida.set([0.0; 2]);
    s.visor.en_privado.remove(&pase.clave);
    let visor = crear(s, &pase);
    s.foco = None;
    s.visor.abierto = Some(Box::new(Abierto {
        pase,
        visor,
        controles: true,
        movido: Cell::new(true),
        quieto_desde: 0.0,
        fijos: Cell::new(false),
        crear: otro,
    }));
}

/// Lo que se buscaba al abrir este archivo, si se ha abierto por eso.
pub(crate) fn lo_buscado(s: &mut State, pase: &Pase) -> Option<u32> {
    let (ruta, texto, sitio) = s.visor.por_buscar.take()?;
    if ruta != pase.ruta() {
        return None;
    }
    s.visor.busca = TextEdit::new(texto);
    Some(sitio)
}

/// Pasa al hermano que está `paso` puestos más allá. Dice si lo hay.
pub fn pasar(s: &mut State, paso: isize) -> bool {
    let Some(a) = &s.visor.abierto else {
        return false;
    };
    let Some(puesto) = a
        .pase
        .puesto
        .checked_add_signed(paso)
        .filter(|p| *p < a.pase.hermanos.len())
    else {
        return false;
    };
    let ruta = a.pase.hermanos[puesto].clone();
    let Some(datos) = datos_de(&ruta) else {
        s.avisar(
            Tono::Mal(Sujeto::archivo(&ruta)),
            t!("Ese ya no está donde se guardó"),
        );
        return false;
    };
    apuntar(s);
    let clave = clave(&ruta, &datos);
    let marca = s.visor.marcas.get(&clave).cloned();
    let Some(a) = s.visor.abierto.take() else {
        return false;
    };
    let numero = s.entorno.numero();
    let controles = a.controles;
    poner(
        s,
        numero,
        Pase {
            titulo: titulo(&ruta),
            puesto,
            clave,
            marca,
            ..a.pase
        },
        a.crear,
    );
    if let Some(a) = &mut s.visor.abierto {
        a.controles = controles;
    }
    true
}

/// Trabaja con el visor abierto, que es un `V`: es como llegan a él sus botones.
pub(crate) fn con<V: Visor>(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut V, &mut State, &mut Pase, &mut Tx),
) {
    tx.request_poll();
    otras::con_la_suya(s, tx, |s, tx| {
        fuera(s, |a, s| {
            a.movido.set(true);
            let visor: &mut dyn Any = &mut *a.visor;
            if let Some(visor) = visor.downcast_mut::<V>() {
                hacer(visor, s, &mut a.pase, tx);
            }
        })
    });
}

/// El visor abierto, si es un `V`: para los campos en los que se escribe, que piden el texto y nada más.
pub(crate) fn abierto_como<V: Visor>(s: &mut State) -> Option<&mut V> {
    let visor: &mut dyn Any = &mut *otras::el_activo(s).abierto.as_mut()?.visor;
    visor.downcast_mut()
}

/// El visor que se está pintando, si es un `V`. Una fila que se pinta al llegar a ella va dentro de [`otras::pintando`].
pub(crate) fn de_abierto<V: Visor>(s: &State) -> Option<&V> {
    let visor: &dyn Any = &*otras::este(s).abierto.as_ref()?.visor;
    visor.downcast_ref()
}

/// Hace una orden del menú de lo que se está viendo.
pub(crate) fn hacer_del_menu(s: &mut State, orden: &str, tx: &mut Tx) {
    tx.request_poll();
    otras::con_la_suya(s, tx, |s, tx| {
        fuera(s, |a, s| {
            a.movido.set(true);
            if orden != "copiar" || !a.visor.copiar(s, &mut a.pase, tx) {
                a.visor.hacer(s, &mut a.pase, orden, tx);
            }
        })
    });
}

/// Como [`con`], desde donde no hay con qué pedir nada a la ventana: un deslizador.
pub(crate) fn llegar<V: Visor>(s: &mut State, hacer: impl FnOnce(&mut V, &mut State, &mut Pase)) {
    let activa = otras::activa(s);
    llegar_a(s, &activa, hacer);
}

/// Lo mismo al de esa ventana: lo que pide una lista al enseñar otras filas no lo ha tocado nadie.
pub(crate) fn llegar_a<V: Visor>(
    s: &mut State,
    ventana: &otras::Ventana,
    hacer: impl FnOnce(&mut V, &mut State, &mut Pase),
) {
    otras::con(s, ventana, |s| {
        fuera(s, |a, s| {
            let visor: &mut dyn Any = &mut *a.visor;
            if let Some(visor) = visor.downcast_mut::<V>() {
                hacer(visor, s, &mut a.pase);
            }
        })
    });
}

/// Como [`con`], sin enseñar los controles: lo que se hace encima del contenido no los llama.
pub(crate) fn sin_despertar<V: Visor>(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut V, &mut State, &mut Pase, &mut Tx),
) {
    otras::con_la_suya(s, tx, |s, tx| {
        fuera(s, |a, s| {
            let visor: &mut dyn Any = &mut *a.visor;
            if let Some(visor) = visor.downcast_mut::<V>() {
                hacer(visor, s, &mut a.pase, tx);
            }
        })
    });
}

/// Saca el visor del estado mientras se trabaja con él, y lo devuelve si nadie ha abierto otro.
fn fuera<T>(s: &mut State, hacer: impl FnOnce(&mut Abierto, &mut State) -> T) -> Option<T> {
    let mut a = s.visor.abierto.take()?;
    s.visor.en_uso = Some(a.pase.sujeto());
    let fin = hacer(&mut a, s);
    let (pasa, alternar) = (s.visor.pasa.take(), std::mem::take(&mut s.visor.alternar));
    if let Some(visor) = s.visor.relevo.take() {
        a.visor = visor;
    }
    if s.visor.abierto.is_none() {
        if alternar && a.controles {
            a.movido.set(false);
            a.quieto_desde = f64::NEG_INFINITY;
        } else if alternar {
            a.movido.set(true);
        }
        let cierra = a.pase.cierra;
        s.visor.abierto = Some(a);
        if cierra {
            cerrar(s);
        } else if let Some(paso) = pasa {
            pasar(s, paso);
        } else if let Some((ruta, clave)) = s.visor.por_entrar.take()
            && !entrar(s, &ruta, clave)
        {
            crate::entregar::ensenar_copia(s, ruta);
        }
    }
    Some(fin)
}

/// Le cuenta a un visor, desde otro hilo, que ha acabado algo. Si ya no es el mismo, se pierde.
pub(crate) fn avisar(s: &mut State, trabajo: impl FnOnce() -> Noticia + Send + 'static) {
    let (numero, buzon) = (s.visor.numero, s.entorno.buzon());
    s.entorno.lanzar(async move {
        if let Ok(noticia) = tokio::task::spawn_blocking(trabajo).await {
            buzon.enviar(Evento::DeVisor(numero, noticia));
        }
    });
}

pub(crate) fn recibir(s: &mut State, numero: u64, noticia: Noticia) {
    let es_suya = |v: &Visores| v.numero == numero;
    otras::con_quien(s, es_suya, |s| {
        if s.visor.numero == numero {
            fuera(s, |a, s| a.visor.recibir(s, &mut a.pase, noticia));
        }
    });
}

/// Si se ha llegado al final desde que se abrió, Undine lo sabrá. Una hoja suelta no se acaba de leer: se mira.
fn leido(s: &mut State, marca: &Marca) {
    const HOJAS: u32 = 5;
    const AL_FINAL: f32 = 0.99;
    let Some(a) = &mut s.visor.abierto else {
        return;
    };
    let se_lee = matches!(
        a.pase.especie,
        Especie::Libro | Especie::Comic | Especie::Documento
    );
    let estaba = a.pase.marca.as_ref().map_or(0.0, Marca::avance);
    if !se_lee || marca.de < HOJAS || estaba >= AL_FINAL || marca.avance() < AL_FINAL {
        return;
    }
    a.pase.marca = Some(marca.clone());
    let (id, ruta) = (
        a.pase.descarga.clone().unwrap_or_default(),
        a.pase.ruta().to_owned(),
    );
    crate::vista::undine::apuntar_acabado(s, crate::vista::undine::Cosa::Leido, &id, &ruta);
}

/// Lo que se estuviera escribiendo en el visor, guardado. Dice si había algo.
fn a_salvo(s: &mut State) -> bool {
    s.visor.en_uso = s.visor.abierto.as_ref().map(|a| a.pase.sujeto());
    let Some(mut a) = s.visor.abierto.take() else {
        return false;
    };
    let habia = a.visor.a_salvo(s);
    s.visor.abierto = Some(a);
    habia
}

/// De lo que se lee con la búsqueda privada puesta no se apunta por dónde se va. Lo que se escribe a mano, sí.
pub(crate) fn en_privado(s: &State, clave: &str) -> bool {
    s.preferencias.privada || s.visor.en_privado.contains(clave)
}

/// Se va a encender la búsqueda privada: lo de hasta ahora se apunta.
pub(crate) fn al_encender_privada(s: &mut State) {
    otras::con_todos(s, apuntar);
}

/// Se va a apagar: lo que se está leyendo sigue sin apuntarse.
pub(crate) fn al_apagar_privada(s: &mut State) {
    otras::con_todos(s, sigue_sin_apuntarse);
}

fn sigue_sin_apuntarse(s: &mut State) {
    let abiertos = s.visor.abierto.as_deref().into_iter();
    let claves: Vec<String> = abiertos
        .chain(&s.visor.debajo)
        .map(|a| a.pase.clave.clone())
        .collect();
    s.visor.en_privado.extend(claves);
}

/// Guarda por dónde se va, y lo que se estuviera escribiendo.
fn apuntar(s: &mut State) {
    a_salvo(s);
    let Some(a) = &s.visor.abierto else { return };
    let Some(marca) = a.visor.marca() else { return };
    let clave = a.pase.clave.clone();
    if en_privado(s, &clave) {
        return;
    }
    leido(s, &marca);
    if s.visor.marcas.get(&clave) == Some(&marca) {
        return;
    }
    s.visor.marcas.insert(clave.clone(), marca.clone());
    let motores = s.entorno.motores();
    let cuando = crate::consultor::ahora();
    s.entorno.en_fila(move || {
        if let Err(e) = motores.store().guardar_lectura(&clave, &marca, cuando) {
            undaload_sistema::diario::anotar("visor", e);
        }
    });
}

/// El archivo que se recordaba con una clave tiene otra. Si es el que se está viendo, lo que se guarde va con la nueva.
pub(crate) fn cambia_de_clave(s: &mut State, antes: &str, ahora: &str) {
    otras::con_todos(s, |s| {
        let abiertos = s.visor.abierto.as_deref_mut().into_iter();
        for a in abiertos.chain(&mut s.visor.debajo) {
            if a.pase.clave == antes {
                ahora.clone_into(&mut a.pase.clave);
                a.visor.otra_clave(ahora);
            }
        }
    });
}

/// Cierra el visor y guarda por dónde se iba.
pub fn cerrar(s: &mut State) {
    apuntar(s);
    s.visor.abierto = None;
    s.visor.debajo.clear();
}

/// Abre un archivo encima del que se está viendo, que espera debajo tal como está: al cerrarlo se vuelve a
/// él. Es lo que se saca de un comprimido. Dice si tiene visor.
fn entrar(s: &mut State, ruta: &Path, clave: String) -> bool {
    let especie = Especie::de(ruta);
    if !tiene_visor(especie) {
        return false;
    }
    if !(se_llega_a(ruta) && ruta.is_file()) {
        return false;
    }
    apuntar(s);
    let Some(antes) = s.visor.abierto.take() else {
        return false;
    };
    let debajo = std::mem::take(&mut s.visor.debajo);
    let numero = s.entorno.numero();
    let marca = s.visor.marcas.get(&clave).cloned();
    let descarga = antes.pase.descarga.clone();
    poner(
        s,
        numero,
        Pase {
            descarga,
            especie,
            titulo: titulo(ruta),
            hermanos: vec![ruta.to_owned()],
            puesto: 0,
            clave,
            marca,
            cierra: false,
        },
        None,
    );
    s.visor.debajo = debajo;
    s.visor.debajo.push(*antes);
    true
}

/// Quita el de encima y deja ver el que esperaba, si lo hay.
fn volver_al_de_debajo(s: &mut State) -> bool {
    let Some(antes) = s.visor.debajo.pop() else {
        return false;
    };
    apuntar(s);
    // Lo que tuviera pedido llega con el número de quien lo pidió, que ya no es: vuelve quieto.
    s.visor.numero = s.entorno.numero();
    s.visor.busca = TextEdit::default();
    antes.movido.set(true);
    s.visor.abierto = Some(Box::new(antes));
    true
}

/// Al salir de la app.
pub fn al_salir(s: &mut State) {
    otras::al_salir(s);
}

/// Pone el visor a pantalla completa, o lo quita, en la ventana en la que está.
pub(crate) fn alternar_entera(s: &mut State, tx: &mut Tx) {
    otras::con_la_suya(s, tx, |s, tx| tx.set_full_screen(!s.visor.entero.get()));
}

/// Deja la pantalla completa, si se estaba.
fn salir_de_entera(s: &State, tx: &mut Tx) {
    if s.visor.abierto.is_some() && s.visor.entero.get() {
        tx.set_full_screen(false);
    }
}

/// Como [`cerrar`], y deja la pantalla completa si se estaba.
pub fn salir(s: &mut State, tx: &mut Tx) {
    otras::con_la_suya(s, tx, |s, tx| {
        if volver_al_de_debajo(s) {
            return;
        }
        salir_de_entera(s, tx);
        cerrar(s);
    });
}

/// Enseña en el Finder el archivo que se está viendo.
pub fn mostrar_en_finder(s: &mut State, tx: &mut Tx) {
    entregar(s, Que::Finder, tx);
}

fn entregar(s: &mut State, que: Que, tx: &mut Tx) {
    otras::con_la_suya(s, tx, |s, tx| {
        if let Some(a) = &s.visor.abierto {
            let ruta = a.pase.ruta().to_owned();
            crate::entregar::entregar_archivo(s, &ruta, que, tx);
        }
    });
}

/// Envía a alguien el archivo que se está viendo.
pub fn enviar(s: &mut State, tx: &mut Tx) {
    entregar(s, Que::Enviar, tx);
}

/// Lo que se está viendo, leído como un cómic: una carpeta de imágenes o un documento con páginas (PDF).
pub(crate) fn leer_como_comic(s: &mut State, tx: &mut Tx) {
    otras::con_la_suya(s, tx, |s, _| pasar_a_comic(s));
}

fn pasar_a_comic(s: &mut State) {
    apuntar(s);
    let Some(a) = s.visor.abierto.take() else {
        return;
    };
    s.visor.numero = s.entorno.numero();
    s.visor.medida.set([0.0; 2]);
    let mut pase = a.pase;
    // Se empiece por la que se empiece, una carpeta es siempre el mismo cómic.
    if pase.especie == Especie::Imagen
        && let Some(primera) = pase.hermanos.first()
        && let Some(datos) = datos_de(primera)
    {
        pase.clave = clave(primera, &datos);
    }
    if let Some(marca) = s.visor.marcas.get(&pase.clave) {
        pase.marca = Some(marca.clone());
    }
    let crear: Crear = if pase.especie == Especie::Imagen {
        comic::de_imagenes
    } else {
        comic::nuevo
    };
    let visor = crear(s, &pase);
    s.visor.abierto = Some(Box::new(Abierto {
        pase,
        visor,
        crear: Some(crear),
        ..*a
    }));
}

/// Una descarga se quita o resulta tener malware: si se estaba viendo algo suyo, se deja de ver.
pub fn soltar(s: &mut State, id: &str) {
    otras::con_todos(s, |s| soltar_este(s, id));
}

fn soltar_este(s: &mut State, id: &str) {
    if s.visor
        .abierto
        .as_ref()
        .is_some_and(|a| a.pase.descarga.as_deref() == Some(id))
    {
        a_salvo(s);
        s.visor.abierto = None;
        s.visor.debajo.clear();
    }
}

/// Las páginas o la foto que se están mirando.
pub(crate) fn a_la_vista(s: &State) -> Vec<(undaload_engines::taller::Documento, u32)> {
    s.visor
        .abierto
        .as_ref()
        .map(|a| a.visor.a_la_vista())
        .unwrap_or_default()
}

/// Escape: lo que el visor tenga abierto, la pantalla completa o el visor, en ese orden.
pub fn escapar(s: &mut State, tx: &mut Tx) {
    otras::con_la_suya(s, tx, escapar_de_este);
}

fn escapar_de_este(s: &mut State, tx: &mut Tx) {
    let escribia = a_salvo(s);
    let Some(a) = &mut s.visor.abierto else {
        return;
    };
    a.movido.set(true);
    if escribia || a.visor.escapar() {
        return;
    }
    if volver_al_de_debajo(s) {
        return;
    }
    if s.visor.entero.get() {
        tx.set_full_screen(false);
    } else {
        cerrar(s);
    }
}

/// Las teclas mientras hay un visor, antes de que lleguen a lo que tenga el foco. Con un diálogo delante no actúan.
pub fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    otras::con_la_suya(s, tx, |s, tx| tecla_de_este(s, ev, tx))
}

fn tecla_de_este(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if teclas::apagada(s, ev, tx) {
        return false;
    }
    if s.dialogo.is_none() && ev.is_command('c') && ev.mods.shift {
        reproduccion::captura::leer_lo_que_se_ve(s);
        return true;
    }
    if ev.mods.cmd {
        if s.visor.abierto.is_none() || s.dialogo.is_some() || ev.mods.ctrl || ev.mods.alt {
            return false;
        }
        // Otra vez ⌘F sin haber escrito nada: no es aquí donde se quiere buscar.
        let en_su_campo = CAMPOS.iter().any(|c| tx.focus_within(c));
        if ev.is_command('f') && en_su_campo && s.visor.busca.text.trim().is_empty() {
            return false;
        }
        tx.request_poll();
        return fuera(s, |a, s| {
            ev.is_command('c') && a.visor.copiar(s, &mut a.pase, tx)
                || a.visor.orden(s, &mut a.pase, ev, tx)
        }) == Some(true);
    }
    if es_de_su_control(ev, tx) {
        return false;
    }
    atender(s, ev, tx)
}

/// Las que no ha querido el control que tiene el foco: una flecha en un botón pasa la página igual.
pub(crate) fn tecla_sobrante(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    otras::con_la_suya(s, tx, |s, tx| {
        es_de_su_control(ev, tx) && !teclas::apagada(s, ev, tx) && atender(s, ev, tx)
    })
}

/// Se ha llegado con el teclado a uno de los controles del visor y esta tecla puede ser para él: pulsarlo, mover
/// un tirador, elegir otra opción.
fn es_de_su_control(ev: &KeyEvent, tx: &Tx) -> bool {
    let puede = match &ev.key {
        Key::Left | Key::Right | Key::Up | Key::Down => true,
        Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Enter => true,
        Key::Text(t) => t.as_str() == " ",
        _ => false,
    };
    puede && tx.focus_visible() && tx.focused().is_some_and(|foco| foco != "visor")
}

fn atender(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.visor.abierto.is_none()
        || s.dialogo.is_some()
        || ev.mods.ctrl
        || ev.mods.alt
        || ev.mods.cmd
    {
        return false;
    }
    if s.visor.abierto.as_ref().is_some_and(|a| a.visor.escribe()) && ev.key != Key::Escape {
        return false;
    }
    // En un campo se escribe: ni la «f» pone la pantalla completa ni el espacio pasa página.
    if tx.text_focused() {
        return false;
    }
    tx.request_poll();
    let suya = fuera(s, |a, s| a.visor.tecla(s, &mut a.pase, ev, tx));
    suya == Some(true) || teclas::hacer(&TECLAS[..], &mut (), s, ev, tx)
}

textos! { /// Las que valen en cualquier visor.
pub(crate) const TECLAS: Vec<Tecla<()>> = vec![
    una("F", t!("Pantalla completa"), |(), s, tx| {
        tx.set_full_screen(!s.visor.entero.get());
    }),
    una("N", t!("Abrir el siguiente"), |(), s, _| _ = pasar(s, 1)),
]; }

/// Las teclas de lo que se lee, para la ayuda.
pub(crate) fn ayuda_de_leer() -> [(&'static str, Vec<(&'static str, String)>); 4] {
    [
        (
            t!("Mientras se lee un libro"),
            teclas::ayuda(&documento::libro::TECLAS[..]),
        ),
        (t!("Un PDF"), teclas::ayuda(&documento::papel::TECLAS[..])),
        (t!("Un cómic"), teclas::ayuda(&comic::TECLAS[..])),
        (
            t!("Cualquiera de ellos, o una imagen"),
            teclas::ayuda(&TECLAS[..]),
        ),
    ]
}

/// Los campos de buscar de los visores.
const CAMPOS: [&str; 4] = [
    "busca-aqui",
    "busca-en-libro",
    "busca-en-papel",
    "busca-en-notas",
];

/// «Buscar» en el menú de la app mientras hay un visor es buscar en lo que se ve. Dice si se puede: en una imagen o un
/// cómic no hay qué.
pub(crate) fn buscar_dentro(s: &mut State, tx: &mut Tx) -> bool {
    con_orden(s, 'f', tx)
}

/// «Ampliar todo» y «Reducir» en el menú de la app, con un documento delante, son de su letra o de su página. Dice si
/// lo ha hecho él; si no sabe, se amplía la app.
pub(crate) fn ampliar_dentro(s: &mut State, mas: bool, tx: &mut Tx) -> bool {
    con_orden(s, if mas { '+' } else { '-' }, tx)
}

/// «Volver a donde estabas» en el menú de la app, mientras se lee, es de lo que se lee. Dice si lo hay.
pub(crate) fn volver_dentro(s: &mut State, tx: &mut Tx) -> bool {
    con_orden(s, '[', tx)
}

/// Le pasa al visor abierto esa letra con ⌘. Dice si era suya.
fn con_orden(s: &mut State, letra: char, tx: &mut Tx) -> bool {
    let ev = KeyEvent {
        key: Key::Command(letra),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    };
    otras::con_la_suya(s, tx, |s, tx| {
        s.visor.abierto.is_some() && tecla_de_este(s, &ev, tx)
    })
}

/// Una vuelta del reloj: los controles se apartan y el visor mueve lo suyo.
pub(crate) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let tapado = s.dialogo.is_some();
    fuera(s, |a, s| {
        let mut cambio = a.visor.latir(s, &mut a.pase, ahora, tx);
        if a.movido.take() {
            a.quieto_desde = ahora;
        }
        let restan = SIN_TOCAR - (ahora - a.quieto_desde);
        // Lo que no se ve tampoco lo encuentra VoiceOver: con él, los controles se quedan.
        let visibles = tapado || a.fijos.get() || tx.system_screen_reader() || restan > 0.0;
        if visibles && restan > 0.0 {
            tx.wake_after(Duration::from_secs_f64(restan + 0.05));
        }
        cambio |= std::mem::replace(&mut a.controles, visibles) != visibles;
        cambio
    })
    .unwrap_or_default()
}

/// Un visor ya hecho, para las escenas.
pub(crate) fn poner_muestra(
    s: &mut State,
    especie: Especie,
    archivo: &str,
    hacer: impl FnOnce(&mut State, &Pase) -> Box<dyn Visor>,
) {
    let ruta = PathBuf::from("/tmp").join(archivo);
    let pase = Pase {
        descarga: None,
        especie,
        titulo: titulo(&ruta),
        hermanos: vec![ruta],
        puesto: 0,
        clave: String::new(),
        marca: None,
        cierra: false,
    };
    s.visor.numero = s.entorno.numero();
    let visor = hacer(s, &pase);
    s.visor.abierto = Some(Box::new(Abierto {
        pase,
        visor,
        controles: true,
        movido: Cell::new(true),
        quieto_desde: 0.0,
        fijos: Cell::new(false),
        crear: None,
    }));
}

/// Un comprimido abierto, para las escenas, con lo que trae o por qué no se puede leer.
pub(crate) fn de_muestra(s: &mut State, trae: Option<Result<Vec<(String, u64)>, String>>) {
    let visor = comprimido::de_muestra(trae);
    s.visor.abierto = Some(Box::new(Abierto {
        pase: Pase {
            descarga: None,
            especie: Especie::Comprimido,
            titulo: t!("Faros del Atlántico").to_owned(),
            hermanos: vec!["/tmp/Faros del Atlántico.zip".into()],
            puesto: 0,
            clave: String::new(),
            marca: None,
            cierra: false,
        },
        visor,
        controles: true,
        movido: Cell::new(false),
        quieto_desde: 0.0,
        fijos: Cell::new(true),
        crear: None,
    }));
}

#[cfg(test)]
mod tests;

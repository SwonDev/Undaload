//! Lo que la persona tiene en las apps con las que veía, leía y oía: por dónde iba, lo visto, lo que subrayó, los
//! pódcast que seguía y su música. En ellas no se escribe nada.
//!
//! [`hay`] solo dice qué apps están, sin abrir nada suyo. [`leer`] lo lee cuando la persona lo pide. Los datos de Libros
//! y de Podcasts los guarda macOS y pregunta por ellos: van aparte, en [`leer_de_apple`], para que esa pregunta no salga
//! sin haberla pedido. Lo que viene en un archivo ([`de_un_archivo`]) puede ser de cualquiera: se mira con topes, y lo
//! que no se entiende se salta.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

mod apple;
mod base;
mod leidos;
mod listas;
mod lua;
mod musica;
mod plist;
mod vistos;

/// Lo más que se trae de cada clase.
const MAXIMO: usize = 20_000;
/// Lo más que mide un archivo de los que se leen enteros.
const MAX_BYTES: u64 = 64 << 20;
/// Lo más largo de un subrayado o de una nota, en letras.
const MAX_LETRAS: usize = 20_000;

/// Como llama Apple Music al archivo de su biblioteca en los idiomas de aquí, y como la llamaba iTunes.
const LA_MUSICA: [&str; 5] = [
    "library.xml",
    "biblioteca.xml",
    "资料库.xml",
    "itunes library.xml",
    "itunes music library.xml",
];

/// De dónde viene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum App {
    Mpv,
    Iina,
    Vlc,
    Kodi,
    Calibre,
    KoReader,
    Libros,
    Podcasts,
    AppleMusic,
    Kindle,
    Trakt,
    Letterboxd,
    Imdb,
    Simkl,
    /// Una lista de pódcast, de la app que sea.
    Opml,
}

impl App {
    /// Como la conoce la persona.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Mpv => "mpv",
            Self::Iina => "IINA",
            Self::Vlc => "VLC",
            Self::Kodi => "Kodi",
            Self::Calibre => "calibre",
            Self::KoReader => "KOReader",
            Self::Libros => t!("Libros de Apple"),
            Self::Podcasts => t!("Podcasts de Apple"),
            Self::AppleMusic => "Apple Music",
            Self::Kindle => "Kindle",
            Self::Trakt => "Trakt",
            Self::Letterboxd => "Letterboxd",
            Self::Imdb => "IMDb",
            Self::Simkl => "Simkl",
            Self::Opml => t!("Tu lista de pódcast"),
        }
    }
}

/// Por dónde se iba en un archivo.
#[derive(Clone, Debug, PartialEq)]
pub struct Punto {
    /// Dónde está o, si ya no está, dónde estaba.
    pub ruta: PathBuf,
    pub segundo: f64,
    pub duracion: Option<f64>,
    /// Segundos Unix; cero si no consta.
    pub cuando: i64,
}

/// Una película o un episodio que se dio por visto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visto {
    pub que: Que,
    /// Segundos Unix; cero si no consta.
    pub cuando: i64,
}

/// Qué es lo que se vio.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    Archivo(PathBuf),
    Pelicula {
        titulo: String,
        año: Option<u16>,
        /// «tt0017136»: con él se reconoce aunque aquí se llame de otra manera.
        imdb: Option<String>,
    },
    Episodio {
        serie: String,
        imdb: Option<String>,
        temporada: u32,
        episodio: u32,
    },
}

/// De qué color se subrayó, en los que las apps comparten.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tinta {
    #[default]
    Amarillo,
    Verde,
    Azul,
    Rojo,
    Morado,
}

/// Algo que se subrayó.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subrayado {
    pub dice: String,
    pub nota: String,
    pub tinta: Tinta,
    /// Segundos Unix; cero si no consta.
    pub cuando: i64,
}

/// Un libro, con lo que se dejó en él.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Libro {
    pub titulo: String,
    pub autor: String,
    /// Dónde está, si se sabe.
    pub ruta: Option<PathBuf>,
    /// Por dónde se iba, de cero a uno.
    pub parte: Option<f32>,
    /// En el orden del libro.
    pub subrayados: Vec<Subrayado>,
}

/// Un pódcast que se seguía.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programa {
    pub titulo: String,
    pub autor: Option<String>,
    pub imagen: Option<String>,
    /// La dirección de su canal.
    pub canal: String,
}

/// Un episodio que se dejó a medias.
#[derive(Clone, Debug, PartialEq)]
pub struct Oido {
    pub titulo: String,
    /// Dónde está su sonido.
    pub url: String,
    pub segundo: f64,
    pub duracion: Option<f64>,
    pub cuando: i64,
}

/// Una canción de la biblioteca de otra app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cancion {
    pub titulo: String,
    pub artista: String,
    /// Segundos; cero si no consta.
    pub duracion: f64,
    /// Dónde está, si es un archivo que suena fuera de ella.
    pub ruta: Option<PathBuf>,
    /// Bytes. Cero hasta que se comprueba que está.
    pub tamano: u64,
    /// Las veces que se ha oído.
    pub veces: u32,
    /// Cuándo fue la última, en segundos Unix; cero si no consta.
    pub ultima: i64,
    /// De una a cinco.
    pub estrellas: Option<u8>,
    pub favorita: bool,
}

/// Una lista de canciones de otra app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListaDeMusica {
    pub nombre: String,
    /// Por su puesto en [`DeUna::canciones`].
    pub canciones: Vec<usize>,
}

/// Lo que hay en una app.
#[derive(Clone, Debug, PartialEq)]
pub struct DeUna {
    pub app: App,
    pub puntos: Vec<Punto>,
    pub vistos: Vec<Visto>,
    pub libros: Vec<Libro>,
    pub programas: Vec<Programa>,
    pub oidos: Vec<Oido>,
    pub canciones: Vec<Cancion>,
    pub listas: Vec<ListaDeMusica>,
    /// Dónde guarda ella la música.
    pub carpeta: Option<PathBuf>,
    /// Lo que se dejó a medias y no se sabe qué archivo es.
    pub sin_reconocer: usize,
}

impl DeUna {
    /// Una sin nada.
    #[must_use]
    pub fn nueva(app: App) -> Self {
        Self {
            app,
            puntos: Vec::new(),
            vistos: Vec::new(),
            libros: Vec::new(),
            programas: Vec::new(),
            oidos: Vec::new(),
            canciones: Vec::new(),
            listas: Vec::new(),
            carpeta: None,
            sin_reconocer: 0,
        }
    }

    /// ¿No hay nada que traer?
    #[must_use]
    pub fn vacia(&self) -> bool {
        self.puntos.is_empty()
            && self.vistos.is_empty()
            && self.libros.is_empty()
            && self.programas.is_empty()
            && self.oidos.is_empty()
            && self.canciones.is_empty()
    }
}

/// Lo de una app, o por qué no se ha podido leer.
pub type Leida = (App, crate::Result<DeUna>);

/// La carpeta personal a la que pertenece `~/Library/Application Support`. Nada si no es esa: así, con otros datos, no se
/// mira la de nadie.
#[must_use]
pub fn casa_de(soporte: &Path) -> Option<&Path> {
    soporte
        .ends_with("Library/Application Support")
        .then(|| soporte.ancestors().nth(2))
        .flatten()
}

/// Las apps de las que puede haber algo, sin abrir nada suyo.
#[must_use]
pub fn hay(casa: &Path) -> Vec<App> {
    let soporte = casa.join("Library/Application Support");
    let mpv = vistos::carpetas_de_mpv(casa);
    let estan = [
        (
            App::Iina,
            vistos::con_algo(&vistos::puntos_de_iina(&soporte)),
        ),
        (App::Mpv, mpv.iter().any(|c| vistos::con_algo(c))),
        (App::Vlc, vistos::ajustes_de_vlc(casa).is_file()),
        (App::Kodi, vistos::base_de_kodi(&soporte).is_some()),
        (App::Calibre, leidos::ajustes_de_calibre(casa).is_file()),
    ];
    estan
        .into_iter()
        .filter_map(|(app, esta)| esta.then_some(app))
        .collect()
}

/// Lee lo de las apps que hay. `conocidos` son los archivos de la Biblioteca: mpv e IINA apuntan una huella de la ruta y
/// no la ruta, y KOReader deja lo suyo junto a cada libro. Bloquea.
#[must_use]
pub fn leer(casa: &Path, conocidos: &[PathBuf]) -> Vec<Leida> {
    let soporte = casa.join("Library/Application Support");
    let huellas = vistos::Huellas::de(conocidos);
    let mut salen: Vec<Leida> = hay(casa)
        .into_iter()
        .map(|app| {
            let suyo = match app {
                App::Iina => Ok(vistos::iina(&soporte, &huellas)),
                App::Mpv => Ok(vistos::mpv(casa, &huellas)),
                App::Vlc => vistos::vlc(casa),
                App::Kodi => vistos::kodi(&soporte),
                _ => leidos::calibre(casa),
            };
            (app, suyo)
        })
        .collect();
    salen.push((App::KoReader, Ok(leidos::koreader_junto_a(conocidos))));
    salen.retain(|(_, suyo)| {
        suyo.as_ref()
            .map_or(true, |d| !d.vacia() || d.sin_reconocer > 0)
    });
    salen
}

/// Lee lo de Libros y Podcasts, que son de macOS: la primera vez pregunta si se deja. Bloquea hasta que se le conteste.
#[must_use]
pub fn leer_de_apple(casa: &Path) -> Vec<Leida> {
    let mut salen = vec![
        (App::Libros, apple::libros(casa)),
        (App::Podcasts, apple::podcasts(casa)),
    ];
    salen.retain(|(_, suyo)| suyo.as_ref().map_or(true, |d| !d.vacia()));
    salen
}

/// ¿Parece, por su nombre, uno de los que sabe leer [`de_un_archivo`]? Solo los que no se confunden con otra cosa: un CSV
/// o un ZIP cualquiera no lo son hasta que la persona dice que lo son.
#[must_use]
pub fn lo_parece(ruta: &Path) -> bool {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = nombre.to_lowercase();
    nombre.ends_with(".opml") || nombre == "my clippings.txt" || LA_MUSICA.contains(&&*nombre)
}

/// Lee lo que otra app o su web dejan llevarse en un archivo, o la carpeta de un lector de libros. Bloquea.
///
/// # Errors
/// Si no se puede leer o no es de ninguna de las que se conocen.
pub fn de_un_archivo(ruta: &Path) -> crate::Result<DeUna> {
    let suyo = if ruta.is_dir() {
        let clippings = ruta.join("documents/My Clippings.txt");
        if clippings.is_file() {
            leidos::kindle(&clippings)?
        } else {
            leidos::koreader_en(ruta)
        }
    } else if musica::lo_es(ruta) {
        musica::leer(ruta)?
    } else {
        listas::leer(ruta)?
    };
    if suyo.vacia() {
        return Err(t!("ahí no hay nada que se pueda traer").into());
    }
    Ok(suyo)
}

/// Un archivo entero, si no es desmesurado.
fn entero(ruta: &Path) -> crate::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut b = Vec::new();
    std::fs::File::open(ruta)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut b)?;
    if b.len() as u64 > MAX_BYTES {
        return Err(t!("es demasiado grande").into());
    }
    Ok(b)
}

/// Sin lo que no se ve y con un tope. Se quedan los saltos de línea: un subrayado puede coger dos párrafos.
fn limpio(texto: &str) -> String {
    let suyo: String = texto
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .filter(|c| !matches!(c, '\u{200b}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(MAX_LETRAS)
        .collect();
    suyo.trim().to_owned()
}

/// Lo mismo, en un renglón corto: un título, un nombre.
fn renglon(texto: &str) -> String {
    let suyo = limpio(texto).replace('\n', " ");
    suyo.chars().take(300).collect::<String>().trim().to_owned()
}

/// Junta los subrayados de cada libro, en el orden en que llegan.
#[derive(Default)]
struct PorLibro {
    libros: Vec<Libro>,
    cual: HashMap<String, usize>,
}

impl PorLibro {
    fn de(&mut self, clave: &str, nuevo: impl FnOnce() -> Libro) -> &mut Libro {
        let i = *self.cual.entry(clave.to_owned()).or_insert_with(|| {
            self.libros.push(nuevo());
            self.libros.len() - 1
        });
        &mut self.libros[i]
    }

    /// Los que tienen algo que traer.
    fn acabar(self) -> Vec<Libro> {
        self.libros
            .into_iter()
            .filter(|l| !l.titulo.is_empty() && (!l.subrayados.is_empty() || l.parte.is_some()))
            .take(MAXIMO)
            .collect()
    }
}

#[cfg(test)]
mod pruebas;

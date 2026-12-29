//! Las reglas de la persona: «lo de esta serie, a tal carpeta y en castellano», «los cómics, a Cómics», «lo de
//! más de 20 GB, al disco grande». Cada una se lee como una frase, se prueba contra lo que ya hay antes de
//! guardarla y consta en cada descarga a la que se aplica.
//!
//! Se decide en dos momentos. Al pedirla, con lo que se sepa: la serie, el tipo y, si lo dice alguien, el
//! tamaño. Lo que entonces no se sabía se mira al saberse el tamaño y, si no, al llegar. Lo que la persona
//! elige a mano manda siempre.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_engines::EngineKind;
use undaload_engines::manager::CambioDeSitio;
use undaload_engines::salud::{volumen_ausente, volumen_de};
use undaload_sources::Category;
use undaload_sources::publicacion;

use crate::biblioteca::acciones::en_fondo;
use crate::biblioteca::{Clase, Ficha, Lectura, filas_por_id};
use crate::descarga::Acceso;
use crate::eleccion::Criterio;
use crate::enlace::Enlace;
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::formato;
use crate::runtime::{self, Evento};
use crate::seguimiento;
use crate::state::{Dialogo, Resultado, State, Tono};

/// Desde cuántos bytes algo es grande, si la persona no dice otra cosa.
pub const GRANDE: u64 = 20_000_000_000;
/// Los tamaños que se ofrecen.
pub const TAMANOS: [u64; 4] = [5_000_000_000, 10_000_000_000, GRANDE, 50_000_000_000];
/// Los idiomas que se ofrecen, por su código; sin ninguno, cualquiera.
pub const IDIOMAS: [Option<&str>; 3] = [None, Some("es"), Some("en")];
/// Las calidades y los tamaños de un episodio que se ofrecen como máximo.
pub const CALIDADES: [Option<u32>; 4] = [None, Some(720), Some(1080), Some(2160)];
pub const POR_EPISODIO: [Option<u64>; 5] = [
    None,
    Some(1_000_000_000),
    Some(2_000_000_000),
    Some(4_000_000_000),
    Some(8_000_000_000),
];

/// A qué se aplica una regla.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cuando {
    /// Lo de una serie, por su nombre.
    Serie(String),
    /// Lo que ocupe más de tantos bytes.
    MasDe(u64),
    /// Un tipo de contenido.
    Clase(Clase),
    /// Lo que venga de una web, por su servidor: «archive.org».
    Web(String),
    /// Lo que lleve estas palabras en el nombre.
    Nombre(String),
}

/// Lo que se hace con lo que le toca.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regla {
    pub cuando: Cuando,
    /// A dónde va.
    pub carpeta: PathBuf,
    /// En qué idioma se quiere, por su código. Solo de una serie: es lo que se vuelve a buscar solo.
    #[serde(default)]
    pub idioma: Option<String>,
    /// Hasta cuánto. También solo de una serie.
    #[serde(default)]
    pub limite: Limite,
}

/// Lo más que se quiere de cada episodio de una serie. Sin nada, lo mejor que haya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limite {
    /// Líneas de la imagen.
    pub lineas: Option<u32>,
    /// Bytes.
    pub bytes: Option<u64>,
}

impl Limite {
    /// « de hasta 1080p y 3 GB», para ir detrás de lo demás.
    fn frase(self) -> String {
        let partes: Vec<String> = [
            self.lineas.map(calidad_dicha),
            self.bytes.map(formato::tamano),
        ]
        .into_iter()
        .flatten()
        .collect();
        if partes.is_empty() {
            return String::new();
        }
        tf!(", con episodios de hasta {}", partes.join(t!(" y ")))
    }
}

/// Cómo se dice una calidad.
pub fn calidad_dicha(lineas: u32) -> String {
    match lineas {
        2160 => "4K".to_owned(),
        otra => format!("{otra}p"),
    }
}

/// Lo que se sabe de algo que se va a bajar o que ya se tiene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cosa {
    pub clase: Option<Clase>,
    pub serie: Option<String>,
    pub tamano: Option<u64>,
    /// Cómo se llama lo que se baja.
    pub nombre: Option<String>,
    /// Los servidores de los que viene: el de su página y el de su archivo.
    pub webs: Vec<String>,
}

/// Lo que se recuerda de las reglas.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Guardadas", into = "Guardadas")]
pub struct Reglas {
    /// Las que hay, en el orden en que mandan.
    pub todas: Vec<Regla>,
    /// Lo que ya se ha preguntado si es siempre así: no se vuelve a preguntar.
    pub ofrecidas: Vec<String>,
    /// Qué regla se aplicó a cada descarga, con sus palabras de entonces.
    pub aplicadas: BTreeMap<String, String>,
    /// Las descargas a las que quizá les toque alguna cuando se sepa más de ellas.
    pub esperan: Vec<String>,
}

/// Cómo se guardan. Hasta la 0.66 no se conocen las de una web ni las de un nombre, y una que no entiende le haría dar por
/// dañados todos los ajustes si se vuelve a ella: van aparte.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Guardadas {
    todas: Vec<Regla>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    por_web_o_nombre: Vec<Regla>,
    ofrecidas: Vec<String>,
    aplicadas: BTreeMap<String, String>,
    esperan: Vec<String>,
}

impl From<Guardadas> for Reglas {
    fn from(g: Guardadas) -> Self {
        let mut todas = g.todas;
        todas.extend(g.por_web_o_nombre);
        todas.sort_by_key(|r| r.cuando.puesto());
        Self {
            todas,
            ofrecidas: g.ofrecidas,
            aplicadas: g.aplicadas,
            esperan: g.esperan,
        }
    }
}

impl From<Reglas> for Guardadas {
    fn from(r: Reglas) -> Self {
        let nueva = |r: &Regla| matches!(r.cuando, Cuando::Web(_) | Cuando::Nombre(_));
        let (por_web_o_nombre, todas) = r.todas.into_iter().partition(nueva);
        Self {
            todas,
            por_web_o_nombre,
            ofrecidas: r.ofrecidas,
            aplicadas: r.aplicadas,
            esperan: r.esperan,
        }
    }
}

/// Qué se hace con lo nuevo de una serie que se sigue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoNuevo {
    Avisar,
    Bajar,
    /// Sale en Descargas y en la semana, sin interrumpir.
    Callar,
}

impl LoNuevo {
    pub const TODOS: [Self; 3] = [Self::Avisar, Self::Bajar, Self::Callar];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Avisar => t!("Avisarme"),
            Self::Bajar => t!("Descargarla sola"; "al lado de «Avisarme», en poco sitio"),
            Self::Callar => t!("Sin avisos"),
        }
    }

    /// Lo que va a pasar, dicho entero.
    pub fn frase(self) -> &'static str {
        match self {
            Self::Avisar => t!("Te aviso de los episodios nuevos"),
            Self::Bajar => t!("Los episodios nuevos se descargan solos, y te aviso"),
            Self::Callar => t!("Los episodios nuevos salen en Descargas, sin avisarte"),
        }
    }
}

/// Lo que se hace con lo nuevo de `serie`: lo que se dijo de ella o, si no, lo que diga Ajustes para todas.
pub fn lo_nuevo_de(s: &State, serie: &str) -> LoNuevo {
    let suyo = s.preferencias.lo_nuevo.get(&llano(serie)).copied();
    suyo.unwrap_or(if s.preferencias.bajar_series {
        LoNuevo::Bajar
    } else {
        LoNuevo::Avisar
    })
}

/// Decide lo de una serie, y solo de ella.
pub fn elegir_lo_nuevo(s: &mut State, serie: &str, que: LoNuevo) {
    let suya = llano(serie);
    runtime::preferir(s, |p| {
        p.lo_nuevo.insert(suya, que);
    });
}

/// Para comparar nombres de serie: sin tildes, mayúsculas ni signos.
fn llano(serie: &str) -> String {
    publicacion::nombre_llano(serie).join(" ")
}

/// Cómo se dice un idioma en una frase.
pub fn idioma_dicho(codigo: &str) -> &'static str {
    match codigo {
        "es" => t!("en castellano"),
        "en" => t!("en inglés"),
        "fr" => t!("en francés"),
        "it" => t!("en italiano"),
        "de" => t!("en alemán"),
        "pt" => t!("en portugués"),
        "ja" => t!("en japonés"),
        _ => t!("en su idioma"),
    }
}

impl Cuando {
    fn vale(&self, c: &Cosa) -> bool {
        match self {
            Self::Serie(suya) => c.serie.as_ref().is_some_and(|s| llano(s) == llano(suya)),
            Self::MasDe(bytes) => c.tamano.is_some_and(|t| t > *bytes),
            Self::Clase(clase) => c.clase == Some(*clase),
            Self::Web(suya) => {
                let suya = suya.as_str();
                // «ejemplo.org» vale para «descargas.ejemplo.org», y no para «otroejemplo.org».
                let de_ella = |web: &String| {
                    let resto = web.strip_suffix(suya);
                    resto.is_some_and(|r| r.is_empty() || r.ends_with('.'))
                };
                !suya.is_empty() && c.webs.iter().any(de_ella)
            }
            Self::Nombre(palabras) => c.nombre.as_ref().is_some_and(|n| {
                let nombre = en_palabras(n);
                let suyas = en_palabras(palabras);
                !suyas.is_empty() && suyas.iter().all(|p| nombre.contains(p))
            }),
        }
    }

    /// Lo que manda antes, primero: la serie es lo más concreto; de dos nombres, el que más dice, y de dos tamaños, el mayor.
    fn puesto(&self) -> (u8, u64) {
        match self {
            Self::Serie(_) => (0, 0),
            Self::Nombre(n) => (1, u64::MAX - n.chars().count() as u64),
            Self::Web(w) => (2, u64::MAX - w.len() as u64),
            Self::MasDe(bytes) => (3, u64::MAX - bytes),
            Self::Clase(clase) => (4, *clase as u64),
        }
    }

    /// ¿Habla de lo mismo que `otra`? Dos reglas para lo mismo se contradirían.
    fn es_de_lo_mismo(&self, otra: &Self) -> bool {
        match (self, otra) {
            (Self::Serie(a), Self::Serie(b)) => llano(a) == llano(b),
            (Self::Nombre(a), Self::Nombre(b)) => en_palabras(a) == en_palabras(b),
            _ => self == otra,
        }
    }

    /// Con qué se recuerda que ya se ha preguntado.
    fn clave(&self) -> String {
        match self {
            Self::Serie(s) => format!("serie {}", llano(s)),
            Self::MasDe(bytes) => format!("tamano {bytes}"),
            Self::Clase(c) => format!("clase {}", c.id()),
            Self::Web(w) => format!("web {w}"),
            Self::Nombre(n) => format!("nombre {}", formato::llano(n)),
        }
    }

    /// «Lo de «Silo»», «Los cómics», «Lo de más de 20 GB».
    pub fn frase(&self) -> String {
        match self {
            Self::Serie(s) => tf!("Lo de «{s}»"),
            Self::MasDe(bytes) => tf!("Lo de más de {}", formato::tamano(*bytes)),
            Self::Web(w) => tf!("Lo de la web {w}"),
            Self::Nombre(n) => tf!("Lo que lleve «{n}» en el nombre"),
            Self::Clase(c) => match c {
                Clase::Peliculas => t!("Las películas"),
                Clase::Series => t!("Las series"),
                Clase::Videos => t!("Los vídeos"),
                Clase::Musica => t!("La música"),
                Clase::Comics => t!("Los cómics"),
                Clase::Libros => t!("Los libros"),
                Clase::Imagenes => t!("Las imágenes"),
                Clase::Juegos => t!("Los juegos"),
                Clase::Programas => t!("Los programas"),
                Clase::Modelos => t!("Los modelos de IA"),
                Clase::Documentos => t!("Los documentos"),
                Clase::Recursos => t!("El material para crear"),
                Clase::Android => t!("Las aplicaciones de Android"),
                Clase::Otros => t!("Lo que no se sabe qué es"),
            }
            .to_owned(),
        }
    }
}

/// «a «Cómics»», «a «Cine», en el disco «Grande»», «al disco «Grande»».
fn a_donde(carpeta: &Path) -> String {
    let nombre = carpeta
        .file_name()
        .map_or_else(|| carpeta.to_string_lossy(), |n| n.to_string_lossy());
    let Some(disco) = volumen_de(carpeta) else {
        return tf!("a «{nombre}»");
    };
    if disco == carpeta {
        return tf!("al disco «{nombre}»");
    }
    let disco = disco.file_name().unwrap_or_default().to_string_lossy();
    tf!("a «{nombre}», en el disco «{disco}»")
}

impl Reglas {
    /// Añade una, si no hay ya otra para lo mismo.
    pub(crate) fn sumar(&mut self, regla: Regla) {
        if !self
            .todas
            .iter()
            .any(|r| r.cuando.es_de_lo_mismo(&regla.cuando))
        {
            self.todas = con_esta(&self.todas, &regla, None);
        }
    }
}

impl Regla {
    /// ¿Se entiende? La puede traer un archivo de otro Mac.
    pub(crate) fn vale(&self) -> bool {
        const MAS_LARGO: usize = 200;
        let corta = |t: &str| t.chars().count() <= MAS_LARGO && !t.chars().any(char::is_control);
        let idioma = self.idioma.as_deref();
        let cuando = match &self.cuando {
            Cuando::Serie(nombre) => !llano(nombre).is_empty() && corta(nombre),
            Cuando::Nombre(palabras) => !en_palabras(palabras).is_empty() && corta(palabras),
            Cuando::Web(web) => servidor_de(web).as_ref() == Some(web),
            Cuando::MasDe(bytes) => *bytes > 0,
            Cuando::Clase(_) => true,
        };
        let limite =
            CALIDADES.contains(&self.limite.lineas) && POR_EPISODIO.contains(&self.limite.bytes);
        cuando && limite && (idioma.is_none() || IDIOMAS.contains(&idioma))
    }

    /// La regla entera, como se dice: «Lo de «Silo», a «Series» y en castellano».
    pub fn frase(&self) -> String {
        let idioma = self
            .idioma
            .as_deref()
            .map_or_else(String::new, |i| tf!(" y {}", idioma_dicho(i)));
        format!(
            "{}, {}{idioma}{}",
            self.cuando.frase(),
            a_donde(&self.carpeta),
            self.limite.frase()
        )
    }
}

impl Cosa {
    /// Lo que se sabe de un resultado de la búsqueda.
    pub fn de_resultado(r: &Resultado) -> Self {
        let clase = match r.hit.category {
            Category::Libros => clase_por_su_nombre(&r.hit.title),
            otra => clase_de(otra),
        };
        Self {
            clase,
            serie: seguimiento::serie_de(r).map(str::to_owned),
            tamano: r.hit.size,
            nombre: Some(r.hit.title.to_string()),
            webs: [
                &r.hit.source_url,
                &r.hit.descarga_directa,
                &r.hit.torrent_url,
            ]
            .into_iter()
            .filter_map(|u| servidor_de(u.as_deref()?))
            .collect(),
        }
    }

    /// Lo mismo, sabiendo además de qué dirección viene.
    pub fn de_la_web(mut self, url: &str) -> Self {
        self.webs.extend(servidor_de(url));
        self
    }

    /// Lo que dice un nombre, que es todo lo que se sabe de un enlace pegado.
    pub fn de_nombre(nombre: &str, tamano: Option<u64>) -> Self {
        let publicado = publicacion::leer(nombre, false);
        let serie = publicado.numero.is_some() && !publicado.serie.is_empty();
        let leida = crate::obra::leer(nombre, None);
        let clase = clase_por_su_nombre(nombre).or_else(|| match leida.clase {
            // Un libro suelto y un cómic no se distinguen sin su extensión: se mira al llegar.
            Category::Libros | Category::Otros => None,
            otra => clase_de(otra),
        });
        Self {
            clase: clase.or(serie.then_some(Clase::Series)),
            serie: serie.then(|| {
                let titulo = leida.titulo.split(" · ").next().unwrap_or_default();
                titulo.to_owned()
            }),
            tamano,
            nombre: Some(nombre.to_owned()),
            webs: Vec::new(),
        }
    }

    /// Lo que se sabe de un enlace sin preguntar a nadie.
    pub fn de_enlace(e: &Enlace) -> Self {
        let nombre = e.nombre();
        // De una dirección se enseña también el servidor, que no es parte del nombre.
        let suyo = match e {
            Enlace::Pagina(_) => nombre.rsplit_once(" · ").map_or(&*nombre, |(n, _)| n),
            _ => &nombre,
        };
        let c = Self::de_nombre(suyo, e.tamano());
        match e {
            Enlace::Pagina(url) | Enlace::Torrent(url) => c.de_la_web(url),
            Enlace::Magnet(_) | Enlace::Ed2k(_) | Enlace::Archivo(_) => c,
        }
    }

    /// Lo que se sabe de un archivo que ya está en la Biblioteca.
    pub fn de_ficha(f: &Ficha) -> Self {
        let con_serie = matches!(f.l.clase, Clase::Series | Clase::Comics);
        let grupo = f.l.grupo.as_ref().filter(|_| con_serie);
        Self {
            clase: Some(f.l.clase),
            serie: grupo.map(|g| {
                let titulo = g.titulo.as_str();
                titulo
                    .rsplit_once(" · T")
                    .map_or(titulo, |(serie, _)| serie)
                    .to_owned()
            }),
            tamano: Some(f.e.tamano),
            nombre: f
                .e
                .ruta
                .file_name()
                .map(|n| n.to_string_lossy().into_owned()),
            // De dónde vino ya se miró al pedirlo.
            webs: Vec::new(),
        }
    }
}

/// Las palabras de un nombre de archivo, sin tildes, mayúsculas ni signos.
fn en_palabras(texto: &str) -> Vec<String> {
    formato::llano(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// «https://www.Archive.org/details/x» y «archive.org» son «archive.org». Nada si no tiene forma de web.
pub(crate) fn servidor_de(texto: &str) -> Option<String> {
    let texto = texto.trim();
    let entera = if texto.contains("://") {
        texto.to_owned()
    } else {
        format!("https://{texto}")
    };
    let url = reqwest::Url::parse(&entera).ok()?;
    let servidor = url.host_str()?.to_ascii_lowercase();
    let servidor = servidor.strip_prefix("www.").unwrap_or(&servidor);
    servidor.contains('.').then(|| servidor.to_owned())
}

fn clase_de(c: Category) -> Option<Clase> {
    match c {
        Category::Movies => Some(Clase::Peliculas),
        Category::Tv | Category::Anime => Some(Clase::Series),
        Category::Music => Some(Clase::Musica),
        Category::Games => Some(Clase::Juegos),
        Category::Programas => Some(Clase::Programas),
        Category::Modelos => Some(Clase::Modelos),
        Category::Recursos => Some(Clase::Recursos),
        Category::Android => Some(Clase::Android),
        Category::Libros | Category::Adult | Category::Otros => None,
    }
}

/// Lo que dice la extensión, si el nombre la lleva y dice algo.
fn clase_por_su_nombre(nombre: &str) -> Option<Clase> {
    let clase = Lectura::de(Path::new(nombre), false, &[]).clase;
    matches!(
        clase,
        Clase::Comics
            | Clase::Libros
            | Clase::Musica
            | Clase::Imagenes
            | Clase::Documentos
            | Clase::Programas
            | Clase::Modelos
    )
    .then_some(clase)
}

/// La que le toca: la primera que vale, porque van de la más concreta a la menos.
pub fn cual<'a>(reglas: &'a [Regla], c: &Cosa) -> Option<&'a Regla> {
    reglas.iter().find(|r| r.cuando.vale(c))
}

/// Cómo se quiere una serie: lo de siempre, con lo que diga su regla encima.
pub fn criterio_de(reglas: &[Regla], serie: &str, siempre: &Criterio) -> Criterio {
    let c = Cosa {
        serie: Some(serie.to_owned()),
        ..Cosa::default()
    };
    let mut criterio = siempre.clone();
    if let Some(suya) = cual(reglas, &c) {
        if suya.idioma.is_some() {
            criterio.idioma.clone_from(&suya.idioma);
        }
        criterio.limite = suya.limite;
    }
    criterio
}

/// Dónde va algo que se está pidiendo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decidido {
    /// Nada: donde vaya siempre.
    pub carpeta: Option<PathBuf>,
    /// La regla que lo ha decidido, como se dice.
    pub regla: Option<String>,
    /// Puede que le toque una cuando se sepa más.
    pub espera: bool,
}

/// Decide dónde va `c`. Lo elegido a mano manda; si coincide con lo que dice una regla, consta.
///
/// # Errors
/// Si la regla lo lleva a un disco que no está: no se guarda en otro sitio sin decirlo.
pub fn decidir(
    reglas: &[Regla],
    c: &Cosa,
    a_mano: Option<PathBuf>,
) -> std::result::Result<Decidido, String> {
    let suya = cual(reglas, c);
    if let Some(carpeta) = a_mano {
        return Ok(Decidido {
            regla: suya.filter(|r| r.carpeta == carpeta).map(Regla::frase),
            carpeta: Some(carpeta),
            espera: false,
        });
    }
    let Some(regla) = suya else {
        return Ok(Decidido {
            espera: !reglas.is_empty(),
            ..Decidido::default()
        });
    };
    if let Some(disco) = volumen_ausente(&regla.carpeta) {
        // En español, como lo que dicen los motores: se guarda con el alta y se traduce al enseñarlo.
        return Err(undaload_idioma::con(
            undaload_idioma::Idioma::Espanol,
            || {
                tf!(
                    "Tu regla lo lleva al disco «{disco}», que no está conectado. Conéctalo y reinténtalo"
                )
            },
        ));
    }
    Ok(Decidido {
        carpeta: Some(regla.carpeta.clone()),
        regla: Some(regla.frase()),
        // Sin saber cuánto ocupa, una de tamaño puede mandar más que la de su tipo.
        espera: c.tamano.is_none()
            && reglas
                .iter()
                .take_while(|r| *r != regla)
                .any(|r| matches!(r.cuando, Cuando::MasDe(_))),
    })
}

/// Ha entrado una descarga con lo que se decidió de ella.
pub(crate) fn al_entrar(s: &mut State, id: &str, decidido: &Decidido) {
    if decidido.regla.is_none() && !decidido.espera {
        return;
    }
    runtime::preferir(s, |p| {
        if let Some(frase) = &decidido.regla {
            p.reglas.aplicadas.insert(id.to_owned(), frase.clone());
        }
        if decidido.espera && !p.reglas.esperan.iter().any(|e| e == id) {
            p.reglas.esperan.push(id.to_owned());
        }
    });
}

/// Llega la lista de los motores: a las que esperaban a que se supiera cuánto ocupan ya se les puede aplicar
/// una de tamaño, antes de que llenen el disco que no es. Se olvida lo de las que ya no están.
pub(crate) fn al_listar(s: &mut State) {
    let r = &s.preferencias.reglas;
    if r.esperan.is_empty() && r.aplicadas.is_empty() {
        return;
    }
    let en_vano = &s.reglas_en_vano;
    let sigue = |id: &String| {
        s.registro.iter().any(|d| d.infohash == *id)
            || s.transferencias.iter().any(|t| t.infohash == *id)
    };
    // Sin lista no se sabe nada: al arrancar llega vacía.
    if s.registro.is_empty() && s.transferencias.is_empty() {
        return;
    }
    let idas: Vec<String> = r
        .esperan
        .iter()
        .chain(r.aplicadas.keys())
        .filter(|id| !sigue(id))
        .cloned()
        .collect();
    let por_mover: Vec<(String, Regla)> = r
        .esperan
        .iter()
        .filter_map(|id| {
            let t = s.transferencias.iter().find(|t| t.infohash == *id)?;
            // Solo un torrent se puede llevar a otra carpeta mientras baja.
            let no = en_vano.contains(id) || t.terminada() || t.comprobando;
            if t.motor != EngineKind::Rqbit || no {
                return None;
            }
            let regla = cual(&r.todas, &Cosa::de_nombre(&t.nombre, Some(t.tamano?)))?;
            let ya = t.ruta.as_ref()?.starts_with(&regla.carpeta);
            (!ya && volumen_ausente(&regla.carpeta).is_none()).then(|| (id.clone(), regla.clone()))
        })
        .collect();
    if idas.is_empty() && por_mover.is_empty() {
        return;
    }
    runtime::preferir(s, |p| {
        p.reglas
            .esperan
            .retain(|id| !idas.contains(id) && !por_mover.iter().any(|(suyo, _)| suyo == id));
        for id in &idas {
            p.reglas.aplicadas.remove(id);
        }
    });
    for (id, regla) in por_mover {
        let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
        s.entorno.runtime.spawn(async move {
            let fin = motores.mover_datos(&id, &regla.carpeta).await;
            let fin = fin
                .map(|_| regla.frase())
                .map_err(undaload_engines::fallos::en_frase);
            buzon.enviar(Evento::ReglaAplicada(id, fin));
        });
    }
}

/// Se ha llevado una descarga a donde dice su regla, o no se ha podido.
pub(crate) fn aplicada(s: &mut State, id: String, fin: std::result::Result<String, String>) {
    match fin {
        Ok(frase) => {
            s.anuncios.push(tf!("Por tu regla: {frase}"));
            runtime::preferir(s, |p| {
                p.reglas.aplicadas.insert(id, frase);
            });
        }
        // Se vuelve a mirar cuando llegue, y no antes: repetirlo a cada vuelta fallaría igual.
        Err(motivo) => {
            let suya = Sujeto::descarga(&id);
            s.reglas_en_vano.insert(id.clone());
            runtime::preferir(s, |p| p.reglas.esperan.push(id));
            s.avisar_de(
                Tono::Mal(suya),
                t!("No se ha podido aplicar tu regla"),
                &motivo,
            );
        }
    }
}

/// Ha cambiado la Biblioteca: lo que esperaba y ya está entero y limpio va a donde diga su regla. Dice cuáles
/// ha colocado, para que ordenar lo que llega no lo vuelva a mover.
pub(crate) fn lo_que_llega(s: &mut State) {
    if s.preferencias.reglas.esperan.is_empty() || s.biblioteca.en_marcha.is_some() {
        return;
    }
    let filas = filas_por_id(s);
    let mut hechas = Vec::new();
    let mut llevar = None;
    for id in &s.preferencias.reglas.esperan {
        let Some(fila) = filas.get(id).filter(|f| f.terminada()) else {
            continue;
        };
        let suyas = s.biblioteca.fichas.iter();
        let suyas: Vec<&Ficha> = suyas
            .map(std::sync::Arc::as_ref)
            .filter(|f: &&Ficha| f.e.descarga.as_ref() == Some(id))
            .collect();
        let Some(mayor) = suyas.iter().max_by_key(|f| f.e.tamano) else {
            continue;
        };
        // Lo que el análisis no da por bueno se queda donde está, a la vista.
        if crate::descarga::acceso(s, fila) != Acceso::Libre {
            continue;
        }
        let c = Cosa {
            tamano: Some(suyas.iter().map(|f| f.e.tamano).sum()),
            ..Cosa::de_ficha(mayor)
        };
        let ruta = fila.ruta.as_deref().map(PathBuf::from);
        let (Some(regla), Some(de)) = (cual(&s.preferencias.reglas.todas, &c), ruta) else {
            hechas.push(id.clone());
            continue;
        };
        if volumen_ausente(&regla.carpeta).is_some() {
            continue;
        }
        hechas.push(id.clone());
        if de.starts_with(&regla.carpeta) {
            continue;
        }
        llevar = Some((id.clone(), regla.clone(), de, fila.titulo(), mayor.adulta));
        // De una en una: la siguiente, cuando acabe esta.
        break;
    }
    if hechas.is_empty() {
        return;
    }
    runtime::preferir(s, |p| {
        p.reglas.esperan.retain(|id| !hechas.contains(id));
    });
    let Some((id, regla, de, titulo, adulta)) = llevar else {
        return;
    };
    let Some(nombre) = de.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
        return;
    };
    // Consta cuando esté allí, no antes.
    s.regla_en_marcha = Some((id, regla.frase()));
    let cual = if adulta {
        t!("Algo de Adultos").to_owned()
    } else {
        tf!("«{titulo}»")
    };
    let titulo = tf!("Mover {}", formato::minuscula(&cual));
    let dicho = tf!("{cual}, {} por tu regla", a_donde(&regla.carpeta));
    let cambio = CambioDeSitio {
        de,
        carpeta: regla.carpeta,
        nombre,
    };
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            motores
                .cambiar_de_sitio(&titulo, vec![cambio], avance)
                .await
        })
    });
}

/// Ha acabado lo que se estaba moviendo en la Biblioteca: si era por una regla, ya consta; si no se ha podido,
/// se queda donde estaba y ya se ha dicho.
pub(crate) fn movida(s: &mut State, bien: bool) {
    if let Some((id, frase)) = s.regla_en_marcha.take().filter(|_| bien) {
        runtime::preferir(s, |p| {
            p.reglas.aplicadas.insert(id, frase);
        });
    }
}

/// La persona acaba de elegir a mano dónde va algo que se llama `nombre`: se le pregunta una vez si es siempre
/// así.
pub(crate) fn ofrecer(s: &mut State, c: &Cosa, carpeta: &Path, nombre: &str) {
    use undaload_sources::idioma::{Idioma, detectar};
    // Si la ha elegido en castellano, es parte de la costumbre.
    let idioma = (detectar(nombre) == Idioma::Castellano).then_some("es");
    let cuando = if let Some(serie) = &c.serie {
        Cuando::Serie(serie.clone())
    } else if c.tamano.is_some_and(|t| t > GRANDE) && volumen_de(carpeta).is_some() {
        Cuando::MasDe(GRANDE)
    } else {
        match c.clase {
            // De lo que no se sabe qué es no se saca ninguna costumbre.
            None | Some(Clase::Otros | Clase::Videos) => return,
            Some(clase) => Cuando::Clase(clase),
        }
    };
    let clave = cuando.clave();
    let r = &s.preferencias.reglas;
    let ya = r.ofrecidas.contains(&clave) || r.todas.iter().any(|r| r.cuando.vale(c));
    if ya {
        return;
    }
    let de_serie = matches!(cuando, Cuando::Serie(_));
    s.regla_por_ofrecer = Some(Regla {
        cuando,
        carpeta: carpeta.to_owned(),
        idioma: idioma.filter(|_| de_serie).map(str::to_owned),
        limite: crate::reglas::Limite::default(),
    });
}

/// Pregunta «¿Siempre así?» cuando no hay nada más que leer. Dice si ha salido.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.regla_por_ofrecer.is_none()
        || s.aviso.is_some()
        || s.dialogo.is_some()
        || s.viendo.is_some()
    {
        return false;
    }
    let Some(regla) = &s.regla_por_ofrecer else {
        return false;
    };
    let (clave, frase) = (regla.cuando.clave(), regla.frase());
    // Ya se preguntó y el aviso se ha ido sin un sí: no se insiste.
    if s.preferencias.reglas.ofrecidas.contains(&clave) {
        s.regla_por_ofrecer = None;
        return false;
    }
    // Consta en cuanto se pregunta: si no contesta, es que no.
    runtime::preferir(s, |p| p.reglas.ofrecidas.push(clave));
    s.poner_aviso(Aviso {
        texto: t!("¿Siempre así?").to_owned(),
        detalle: frase,
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::Siempre),
    });
    true
}

/// Lo que pasaría con lo que ya se tiene si la regla valiera desde antes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prueba {
    /// Las que están ya donde dice.
    pub en_su_sitio: usize,
    /// Las que habrían ido allí y están en otro sitio, con cómo se llaman.
    pub irian: Vec<String>,
    /// Las que cumplen, pero manda otra regla más concreta.
    pub de_otra: usize,
}

/// Una regla que se está escribiendo.
#[derive(Clone, Debug)]
pub struct Borrador {
    pub regla: Regla,
    /// Lo que se escribe: el nombre de la serie, la web o las palabras.
    pub texto: TextEdit,
    /// La que se está cambiando.
    pub de: Option<Regla>,
    pub prueba: Prueba,
    pub fallo: Option<String>,
}

/// Prueba `regla` con las demás puestas contra lo que hay en la Biblioteca.
pub fn probar(s: &State, regla: &Regla, en_lugar_de: Option<&Regla>) -> Prueba {
    let todas = con_esta(&s.preferencias.reglas.todas, regla, en_lugar_de);
    let mut prueba = Prueba::default();
    // Lo que se bajó junto cuenta una vez: es lo que se mueve entero.
    let mut vistas = std::collections::HashSet::new();
    for f in s.biblioteca.fichas.iter() {
        if f.e.tirado != 0 || f.e.falta || !f.e.bajado {
            continue;
        }
        let c = Cosa::de_ficha(f);
        if !regla.cuando.vale(&c) {
            continue;
        }
        if let Some(d) = &f.e.descarga
            && !vistas.insert(d)
        {
            continue;
        }
        if cual(&todas, &c) != Some(regla) {
            prueba.de_otra += 1;
        } else if f.e.ruta.starts_with(&regla.carpeta) {
            prueba.en_su_sitio += 1;
        } else {
            prueba.irian.push(if f.adulta {
                t!("Algo de Adultos").to_owned()
            } else {
                f.l.titulo.clone()
            });
        }
    }
    prueba
}

/// Las que quedarían con `regla` puesta, en su orden.
fn con_esta(todas: &[Regla], regla: &Regla, en_lugar_de: Option<&Regla>) -> Vec<Regla> {
    let mut quedan: Vec<Regla> = todas
        .iter()
        .filter(|r| Some(*r) != en_lugar_de && !r.cuando.es_de_lo_mismo(&regla.cuando))
        .cloned()
        .collect();
    quedan.push(regla.clone());
    quedan.sort_by_key(|r| r.cuando.puesto());
    quedan
}

/// Abre el cuadro con una regla ya pensada, para verla antes de guardarla.
pub fn abrir(s: &mut State, regla: Regla, de: Option<Regla>) {
    let texto = match &regla.cuando {
        Cuando::Serie(t) | Cuando::Web(t) | Cuando::Nombre(t) => t.clone(),
        Cuando::MasDe(_) | Cuando::Clase(_) => String::new(),
    };
    let prueba = probar(s, &regla, de.as_ref());
    s.abrir(Dialogo::Regla(Box::new(Borrador {
        regla,
        texto: TextEdit::new(texto),
        de,
        prueba,
        fallo: None,
    })));
}

/// La de una serie, para decir dónde va y con qué calidad: la que tenga o, sin ninguna, una que la deja donde va hoy.
pub fn de_una_serie(s: &mut State, serie: &str) {
    let cuando = Cuando::Serie(serie.to_owned());
    let todas = &s.preferencias.reglas.todas;
    if let Some(suya) = todas.iter().find(|r| r.cuando.es_de_lo_mismo(&cuando)) {
        let suya = suya.clone();
        return abrir(s, suya.clone(), Some(suya));
    }
    let cosa = Cosa {
        clase: Some(Clase::Series),
        serie: Some(serie.to_owned()),
        ..Cosa::default()
    };
    let carpeta = cual(todas, &cosa).map_or_else(|| general(s), |r| r.carpeta.clone());
    let regla = Regla {
        cuando,
        carpeta,
        idioma: None,
        limite: Limite::default(),
    };
    abrir(s, regla, None);
}

/// Donde va lo que no tiene regla.
pub(crate) fn general(s: &State) -> PathBuf {
    let general = s.biblioteca.general.clone();
    general
        .or_else(|| s.entorno.descargas.clone())
        .unwrap_or_default()
}

/// La que se acaba de ofrecer.
pub fn abrir_la_ofrecida(s: &mut State) {
    if let Some(regla) = s.regla_por_ofrecer.take() {
        abrir(s, regla, None);
    }
}

/// Una desde cero: los cómics es el ejemplo que se entiende.
pub fn nueva(s: &mut State) {
    let carpeta = general(s);
    let clase = Clase::TODAS
        .into_iter()
        .find(|c| {
            let suya = Cuando::Clase(*c);
            let reglas = &s.preferencias.reglas.todas;
            matches!(c, Clase::Comics | Clase::Peliculas | Clase::Musica)
                && !reglas.iter().any(|r| r.cuando == suya)
        })
        .unwrap_or(Clase::Comics);
    let regla = Regla {
        cuando: Cuando::Clase(clase),
        // En el disco se llama siempre igual, hable la app lo que hable.
        carpeta: undaload_idioma::con(undaload_idioma::Idioma::Espanol, || {
            carpeta.join(clase.titulo())
        }),
        idioma: None,
        limite: crate::reglas::Limite::default(),
    };
    abrir(s, regla, None);
}

/// Cambia la que se está escribiendo y la vuelve a probar.
pub fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Regla)) {
    let Some(Dialogo::Regla(b)) = &mut s.dialogo else {
        return;
    };
    cambio(&mut b.regla);
    if !matches!(b.regla.cuando, Cuando::Serie(_)) {
        b.regla.idioma = None;
        b.regla.limite = Limite::default();
    }
    b.fallo = None;
    let (regla, de) = (b.regla.clone(), b.de.clone());
    let prueba = probar(s, &regla, de.as_ref());
    if let Some(Dialogo::Regla(b)) = &mut s.dialogo {
        b.prueba = prueba;
    }
}

/// Se ha escrito el nombre de la serie, la web o las palabras.
pub fn al_escribir(s: &mut State) {
    let Some(Dialogo::Regla(b)) = &s.dialogo else {
        return;
    };
    let dicho = b.texto.text.trim().to_owned();
    cambiar(s, |r| {
        r.cuando = match &r.cuando {
            // Lo que aún no tiene forma de web se queda como está escrito: al guardar se dice.
            Cuando::Web(_) => Cuando::Web(servidor_de(&dicho).unwrap_or(dicho)),
            Cuando::Nombre(_) => Cuando::Nombre(dicho),
            _ => Cuando::Serie(dicho),
        };
    });
}

/// Elige la carpeta de la que se está escribiendo.
pub fn elegir_carpeta(tx: &mut rune::Tx) {
    runtime::elegir_carpeta(tx, |s, carpeta| cambiar(s, |r| r.carpeta = carpeta));
}

/// Guarda la del cuadro.
pub fn guardar(s: &mut State) {
    let Some(Dialogo::Regla(b)) = &mut s.dialogo else {
        return;
    };
    let falta = match &b.regla.cuando {
        Cuando::Serie(nombre) if llano(nombre).is_empty() => {
            Some(t!("Escribe el nombre de la serie"))
        }
        Cuando::Web(web) if servidor_de(web).is_none() => Some(t!(
            "Eso no es una web. Escríbela como en el navegador: archive.org"
        )),
        Cuando::Nombre(palabras) if en_palabras(palabras).is_empty() => {
            Some(t!("Escribe qué palabras lleva"))
        }
        _ => None,
    };
    if let Some(falta) = falta {
        b.fallo = Some(falta.to_owned());
        return;
    }
    if let Some(disco) = volumen_ausente(&b.regla.carpeta) {
        b.fallo = Some(tf!("Conecta el disco «{disco}» o elige otra carpeta"));
        return;
    }
    let (regla, de) = (b.regla.clone(), b.de.clone());
    s.dialogo = None;
    s.regla_por_ofrecer = None;
    // Lo que se guarde ahí tiene que poder analizarse.
    runtime::recordar_destino(s, &regla.carpeta);
    let todas = con_esta(&s.preferencias.reglas.todas, &regla, de.as_ref());
    runtime::preferir(s, |p| p.reglas.todas = todas);
    s.avisar_de(Tono::Bien, t!("Desde ahora, siempre así"), "");
    if let Some(a) = &mut s.aviso {
        a.detalle = regla.frase();
    }
}

/// Quita una. Lo que ya está en su carpeta se queda.
pub fn quitar(s: &mut State, regla: &Regla) {
    runtime::preferir(s, |p| p.reglas.todas.retain(|r| r != regla));
    s.regla_quitada = Some(regla.clone());
    s.poner_aviso(Aviso {
        texto: t!("Regla quitada").to_owned(),
        detalle: regla.frase(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::ReponerRegla),
    });
}

/// Vuelve a poner la última que se quitó.
pub fn reponer(s: &mut State) {
    if let Some(regla) = s.regla_quitada.take() {
        let todas = con_esta(&s.preferencias.reglas.todas, &regla, None);
        runtime::preferir(s, |p| p.reglas.todas = todas);
    }
}

#[cfg(test)]
mod tests;

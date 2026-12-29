//! Qué es una obra y qué partes tiene, según fichas públicas que no piden cuenta.
//!
//! | De dónde | Qué se pide | Licencia (leída el 23-dic-2026) |
//! |---|---|---|
//! | TVmaze | temporadas y episodios emitidos | CC BY-SA: se nombra y se enlaza |
//! | Wikidata | qué obras se llaman así y sus nombres, y las películas de alguien | CC0 |
//! | `MusicBrainz` | los discos de quien hace música | CC0; una pregunta por segundo |
//! | Open Library | los libros de quien escribe | sin derechos propios; una pregunta por segundo |
//! | `DBpedia` | lo mismo que la Wikipedia en inglés, si las demás no contestan | CC BY-SA: se nombra y se enlaza |
//! | Wikipedia en español | de qué va una obra que ya se tiene | CC BY-SA: se nombra y se enlaza |
//!
//! AniList no está: sus condiciones prohíben guardar lo que contesta y usarla en programas que siguen series.
//! Solo se manda el título. Todo viene de internet: lo que no encaja se descarta.

pub mod consta;
mod de_golpe;
mod descripcion;
pub mod detalle;
pub mod ediciones;
pub mod enciclopedia;
pub mod fila;
pub mod para_quien;
pub mod parientes;
mod pedida;

pub use pedida::Pedida;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::autoria;
use crate::category::Category;
use crate::entera::{Clase, Episodio, Familia, Nombres};
use crate::idioma::plegar_acentos;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;
use crate::texto::cambia_el_sentido;

const WIKIDATA: &str = "https://www.wikidata.org/w/api.php?format=json&maxlag=5";
const TVMAZE: &str = "https://api.tvmaze.com";
/// Cómo se dice que una serie es de dibujos.
pub(crate) const ANIMACION: &str = "Serie de animación";
/// Obras que se leen como mucho de una ficha.
const OBRAS: usize = 150;
/// Letras de lo que cuenta de una serie su ficha.
const CUENTA: usize = 900;
/// `MusicBrainz` no admite más de una pregunta por segundo.
const PAUSA: std::time::Duration = std::time::Duration::from_millis(1_100);
/// Lo que se esperan los discos o los libros de alguien: sin ellos, al menos se sabe quién es.
const PLAZO_DE_OBRAS: std::time::Duration = std::time::Duration::from_secs(5);

/// Lo que se espera a cada pregunta: si Wikidata está ocupada, no se pierde lo que ha contestado TVmaze. Por Tor, más.
const PLAZO_DE_UNA: std::time::Duration = std::time::Duration::from_secs(5);
const PLAZO_DE_UNA_POR_TOR: std::time::Duration = std::time::Duration::from_secs(20);

/// Qué clase de cosa es algo que se llama como lo buscado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tipo {
    /// Serie o anime.
    Serie,
    /// Una película.
    Pelicula,
    /// Varias películas.
    Saga,
    /// Quien hace música.
    Artista,
    /// Quien escribe.
    Autoria,
    /// Quien dirige películas o sale en ellas.
    Cine,
    /// Libro, novela o cómic.
    Libro,
    /// Juego.
    Juego,
    /// Programa.
    Programa,
    /// Un disco o una canción.
    Disco,
    /// Lo demás: una ciudad, un apellido.
    Otra,
}

impl Tipo {
    /// La familia que le toca.
    #[must_use]
    pub fn familia(self) -> Familia {
        match self {
            Self::Serie => Familia::Serie,
            Self::Pelicula | Self::Saga | Self::Cine => Familia::Cine,
            Self::Artista => Familia::Artista,
            Self::Autoria => Familia::Autoria,
            Self::Libro => Familia::Libro,
            Self::Juego => Familia::Juego,
            Self::Programa => Familia::Programa,
            Self::Disco | Self::Otra => Familia::Varios,
        }
    }

    /// Lo que dice una descripción corta de Wikidata, en español o en inglés.
    fn de(descripcion: &str) -> Self {
        let llano = nombre_llano(descripcion);
        let hay = |lista: &[&str]| llano.iter().any(|p| lista.contains(&p.as_str()));
        let frase = |f: &[&str]| llano.windows(f.len()).any(|w| w.iter().eq(f.iter()));
        // Quien sale en una obra no es la obra.
        if hay(&[
            "personaje",
            "character",
            "personajes",
            "episodio",
            "episode",
        ]) {
            return Self::Otra;
        }
        // Va antes que las películas: «American film director» no es una.
        if DIRIGE.iter().any(|f| frase(f)) {
            return Self::Cine;
        }
        if frase(&["serie", "de", "peliculas"])
            || frase(&["film", "series"])
            || hay(&["trilogia", "trilogy", "saga", "franquicia"]) && !hay(&["novelas", "libros"])
        {
            return Self::Saga;
        }
        if hay(&[
            "album",
            "cancion",
            "sencillo",
            "single",
            "song",
            "soundtrack",
        ]) || frase(&["banda", "sonora"])
        {
            return Self::Disco;
        }
        if hay(&["videojuego", "videojuegos"]) || frase(&["video", "game"]) {
            return Self::Juego;
        }
        if hay(&["manga", "historieta", "comic", "comics", "manhwa"])
            || hay(&[
                "novela", "novelas", "libro", "libros", "novel", "novels", "book", "cuento",
            ])
            || frase(&["obra", "literaria"])
        {
            return Self::Libro;
        }
        if hay(&[
            "television",
            "anime",
            "miniserie",
            "telenovela",
            "teleserie",
            "webserie",
        ]) {
            return Self::Serie;
        }
        if hay(&["pelicula", "film", "largometraje", "cortometraje", "movie"]) {
            return Self::Pelicula;
        }
        // «Actor, cómico y compositor» hace cine: lo primero que se dice de alguien es por lo que se le conoce.
        let primero = |lista: &[&str]| llano.iter().position(|p| lista.contains(&p.as_str()));
        let oficios = [
            (primero(&DE_MUSICA), Self::Artista),
            (primero(&DE_LETRAS), Self::Autoria),
            (primero(&DE_CINE), Self::Cine),
        ];
        let suyo = oficios
            .into_iter()
            .filter_map(|(donde, tipo)| Some((donde?, tipo)))
            .min_by_key(|(donde, _)| *donde);
        let de_un_grupo = hay(&["grupo", "banda", "band", "duo", "group"])
            && hay(&[
                "rock", "musical", "musica", "pop", "metal", "musicos", "band", "punk", "jazz",
                "banda",
            ]);
        if let Some((_, tipo)) = suyo {
            return tipo;
        }
        if de_un_grupo {
            return Self::Artista;
        }
        if hay(&["software", "aplicacion", "navegador"])
            || frase(&["programa", "informatico"])
            || frase(&["sistema", "operativo"])
        {
            return Self::Programa;
        }
        Self::Otra
    }
}

/// Con lo que se dice de alguien que hace música, que escribe o que hace cine.
const DE_MUSICA: [&str; 14] = [
    "cantante",
    "singer",
    "rapper",
    "rapero",
    "rapera",
    "musico",
    "musician",
    "dj",
    "compositor",
    "compositora",
    "composer",
    "cantautor",
    "cantautora",
    "guitarrista",
];
const DE_LETRAS: [&str; 13] = [
    "escritor",
    "escritora",
    "novelista",
    "autor",
    "autora",
    "writer",
    "author",
    "poeta",
    "novelist",
    "dramaturgo",
    "ensayista",
    "historietista",
    "mangaka",
];
const DE_CINE: [&str; 5] = ["actor", "actriz", "actress", "cineasta", "filmmaker"];
/// «Director», a secas, puede ser de orquesta.
const DIRIGE: [&[&str]; 6] = [
    &["director", "de", "cine"],
    &["directora", "de", "cine"],
    &["film", "director"],
    &["movie", "director"],
    &["film", "actor"],
    &["film", "producer"],
];

/// Algo que se llama como lo buscado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lectura {
    /// Su número en Wikidata.
    pub id: String,
    /// Qué es.
    pub tipo: Tipo,
    /// Cómo se llama.
    pub nombre: String,
    /// Lo que lo distingue: «película de 1984 dirigida por David Lynch».
    pub dato: String,
    /// El otro nombre suyo por el que ha salido: «Gilbert M. Anderson», de Broncho Billy Anderson.
    #[serde(default)]
    pub tambien: Option<String>,
}

impl Lectura {
    /// ¿Es uno de esos nombres el suyo, o el otro por el que ha salido?
    fn se_llama(&self, nombres: &Nombres) -> bool {
        std::iter::once(&self.nombre)
            .chain(&self.tambien)
            .any(|n| nombres.es_uno(&nombre_llano(n)))
    }
}

/// Una temporada y sus episodios.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporadaPublica {
    /// Qué número hace.
    pub numero: u32,
    /// Sus episodios, también los anunciados.
    pub episodios: Vec<Episodio>,
}

/// Una serie.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Serie {
    /// Cómo se llama en su ficha.
    pub nombre: String,
    /// Su página, que hay que enlazar.
    pub url: String,
    /// Año de estreno.
    pub estreno: Option<u16>,
    /// Sigue en emisión.
    pub sigue: bool,
    /// «Serie de animación», «Serie documental».
    pub clase: String,
    /// Sus temporadas.
    pub temporadas: Vec<TemporadaPublica>,
    /// Su ficha cuenta por años y no por temporadas: aquí van seguidos en una sola, como los numera todo el mundo.
    #[serde(default)]
    pub corrida: bool,
    /// De qué va, en español: «Drama», «Ciencia ficción».
    #[serde(default)]
    pub generos: Vec<String>,
    /// Qué nota le dan, en décimas: 81 es un 8,1.
    #[serde(default)]
    pub nota: Option<u8>,
    /// Lo que dura un episodio.
    #[serde(default)]
    pub minutos: Option<u32>,
    /// De qué va, en inglés, como lo cuenta su ficha.
    #[serde(default)]
    pub cuenta: String,
}

impl Serie {
    /// El año del último episodio, si ya no se hacen más.
    fn acabo(&self) -> Option<u16> {
        if self.sigue {
            return None;
        }
        self.temporadas
            .iter()
            .flat_map(|t| &t.episodios)
            .filter_map(|e| e.fecha.get(..4)?.parse().ok())
            .max()
    }
}

/// Una película, un disco o un libro de los suyos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Obra {
    /// Identificador estable.
    pub id: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Todos sus nombres, en palabras y sin el de la saga o el de quien la firma.
    pub llanos: Vec<Vec<String>>,
    /// De qué año es.
    pub año: Option<u16>,
    /// En qué bloque va.
    pub clase: Clase,
    /// Cómo la llaman fuera, que es como la escriben casi todas las fuentes. Nada si es igual.
    #[serde(default)]
    pub fuera: Option<String>,
}

impl Obra {
    fn nueva(id: String, nombre: &str, otros: &[String], año: Option<u16>, clase: Clase) -> Self {
        let mut llanos: Vec<Vec<String>> = Vec::new();
        for n in std::iter::once(nombre).chain(otros.iter().map(String::as_str)) {
            let llano = palabras_propias(n);
            if !llano.is_empty() && !llanos.contains(&llano) {
                llanos.push(llano);
            }
        }
        Self {
            id,
            nombre: nombre.to_owned(),
            llanos,
            año,
            clase,
            fuera: None,
        }
    }

    /// ¿Se llama así? Vale que le falten o le sobren artículos.
    #[must_use]
    pub fn se_llama(&self, palabras: &[&str]) -> bool {
        let suyas: Vec<&str> = palabras.iter().copied().filter(|p| !vacia(p)).collect();
        !suyas.is_empty() && self.llanos.iter().any(|l| l.iter().eq(suyas.iter()))
    }
}

impl Obra {
    /// ¿Empiezan esas palabras por uno de sus nombres? Detrás de un disco viene cómo se copió.
    #[must_use]
    pub fn empieza_como(&self, palabras: &[&str]) -> bool {
        let suyas: Vec<&str> = palabras.iter().copied().filter(|p| !vacia(p)).collect();
        self.llanos.iter().any(|l| {
            !l.is_empty() && l.len() <= suyas.len() && l.iter().zip(&suyas).all(|(a, b)| a == b)
        })
    }

    /// Cuántas palabras tiene el nombre suyo que está seguido entre esas, y si empiezan por él.
    pub(crate) fn esta_en(&self, palabras: &[String]) -> Option<(usize, bool)> {
        let dichas: Vec<&String> = palabras.iter().filter(|p| !vacia(p)).collect();
        let donde = |l: &Vec<String>| {
            let mut tramos = dichas.windows(l.len().max(1));
            tramos.position(|t| t.iter().copied().eq(l.iter()))
        };
        self.llanos
            .iter()
            .filter(|l| !l.is_empty())
            .filter_map(|l| Some((l.len(), donde(l)? == 0)))
            .max()
    }

    /// ¿Empieza alguno de sus nombres por esas palabras y sigue con más?
    pub(crate) fn sigue_a(&self, palabras: &[&str]) -> bool {
        let suyas: Vec<&str> = palabras.iter().copied().filter(|p| !vacia(p)).collect();
        !suyas.is_empty()
            && self
                .llanos
                .iter()
                .any(|l| l.len() > suyas.len() && l.iter().zip(&suyas).all(|(a, b)| a == b))
    }
}

fn vacia(palabra: &str) -> bool {
    matches!(
        palabra,
        "the" | "el" | "la" | "los" | "las" | "a" | "an" | "de" | "del" | "of" | "y" | "and"
    )
}

fn palabras_propias(nombre: &str) -> Vec<String> {
    nombre_llano(nombre)
        .into_iter()
        .filter(|p| !vacia(p))
        .collect()
}

/// Quien hace la música, las películas o los libros.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quien {
    /// Qué hace.
    pub tipo: Tipo,
    /// Cómo se llama.
    pub nombre: String,
    /// Su página.
    pub url: String,
}

/// Lo que se sabe de una obra.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ficha {
    /// Cómo se llama, en español si tiene nombre en español.
    pub nombre: String,
    /// Los demás: original, transcrito, abreviado.
    pub nombres: Vec<String>,
    /// Todo lo que se llama así.
    pub lecturas: Vec<Lectura>,
    /// Si hay una serie, sus temporadas.
    pub serie: Option<Serie>,
    /// Sus películas, discos o libros.
    pub obras: Vec<Obra>,
    /// Si es de alguien.
    pub quien: Option<Quien>,
    /// Alguna de las fichas no ha contestado: puede faltar algo, y no conviene recordarla.
    #[serde(skip)]
    pub a_medias: bool,
}

impl Ficha {
    /// ¿Dice algo?
    #[must_use]
    pub fn sirve(&self) -> bool {
        !self.nombre.is_empty()
    }

    /// Qué es, en una frase corta y en español. De varias que se llaman igual, la del `año` que se ha pedido.
    #[must_use]
    pub fn que_es(&self, familia: Familia, año: Option<u16>) -> String {
        if familia == Familia::Serie
            && let Some(s) = &self.serie
        {
            let cuantas = s.temporadas.iter().filter(|t| t.numero > 0).count();
            let desde = match (s.estreno, s.sigue) {
                (Some(a), true) => tf!("desde {a}"),
                // «2008-2013»: que ha acabado también se quiere saber.
                (Some(a), false) => match s.acabo() {
                    Some(b) if b > a => format!("{a}-{b}"),
                    _ => a.to_string(),
                },
                (None, _) => String::new(),
            };
            let temporadas = match cuantas {
                0 => String::new(),
                _ if s.corrida => tf!("{} episodios", s.temporadas[0].episodios.len()),
                1 => t!("1 temporada").to_owned(),
                n => tf!("{n} temporadas"),
            };
            return [s.clase.as_str(), &desde, &temporadas]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
        }
        let del_año = año.and_then(|a| {
            self.lecturas
                .iter()
                .find(|l| l.tipo.familia() == familia && año_en(&l.dato) == Some(a))
        });
        del_año
            .or_else(|| self.lectura_de(familia))
            .map(|l| con_mayuscula(&descripcion::en_espanol(l)))
            .unwrap_or_default()
    }

    /// La que se cuenta de la obra: de las de su clase, la que se llama justo así.
    #[must_use]
    pub fn lectura_de(&self, familia: Familia) -> Option<&Lectura> {
        // De quien hace cine se dice quién es, y no la película que se titula como él.
        let quien = self.quien.as_ref().map(|q| q.tipo);
        let suya = |l: &&Lectura| quien == Some(l.tipo) && l.tipo.familia() == familia;
        // Sin nadie detrás, lo que hay de música es un disco: «Kind of Blue» es de Miles Davis, y no un grupo.
        let vale = |l: &&Lectura| {
            l.tipo.familia() == familia
                || familia == Familia::Artista && quien.is_none() && l.tipo == Tipo::Disco
        };
        let nombres = self.sus_nombres();
        let exacta = |l: &&Lectura| vale(l) && l.se_llama(&nombres);
        let otra = || self.lecturas.iter().find(vale);
        self.lecturas
            .iter()
            .find(suya)
            .or_else(|| self.lecturas.iter().find(exacta))
            .or_else(otra)
    }

    /// Cómo se llama lo que se enseña, si es de esa clase. Un libro no toma el nombre de una película: el de su ficha o, si no
    /// ha salido ninguna, nada. El de una serie sí, que un manga se conoce por ella.
    #[must_use]
    pub fn nombre_para(&self, familia: Familia) -> Option<&str> {
        let suya = self.lecturas.iter().find(|l| l.nombre == self.nombre);
        let de_cine = suya.is_some_and(|l| l.tipo.familia() == Familia::Cine);
        let nombre = if familia == Familia::Libro && self.quien.is_none() && de_cine {
            let nombres = self.sus_nombres();
            self.lecturas
                .iter()
                .find(|l| l.tipo == Tipo::Libro && l.se_llama(&nombres))
                .map(|l| l.nombre.as_str())
        } else {
            Some(self.nombre.as_str())
        };
        nombre
            .map(sin_lo_que_la_distingue)
            .filter(|n| !n.is_empty())
    }

    fn sus_nombres(&self) -> Nombres {
        Nombres::nuevos(
            std::iter::once(self.nombre.as_str()).chain(self.nombres.iter().map(String::as_str)),
        )
    }

    /// ¿Es de alguien que hace cine? Entonces sus obras son sus películas.
    #[must_use]
    pub fn de_cine(&self) -> bool {
        self.quien.as_ref().is_some_and(|q| q.tipo == Tipo::Cine)
    }

    /// ¿Es un disco, y no quien lo hizo?
    #[must_use]
    pub fn es_un_disco(&self) -> bool {
        self.quien.is_none()
            && self
                .lectura_de(Familia::Artista)
                .is_some_and(|l| l.tipo == Tipo::Disco)
    }

    /// Si es un disco, de quién, en palabras; vacío si no consta.
    pub(crate) fn disco_de(&self) -> Option<Vec<String>> {
        let suya = self.lectura_de(Familia::Artista);
        suya.filter(|_| self.es_un_disco())
            .map(|l| pedida::a_quien_nombra(&l.dato))
    }

    /// Las otras cosas que se llaman igual, para que nadie se quede con la que no era.
    #[must_use]
    pub fn otras_lecturas(&self, familia: Familia) -> Vec<String> {
        const CABEN: usize = 4;
        let suya = self.lectura_de(familia).map(|l| l.id.as_str());
        let su_tipo = self.lectura_de(familia).map(|l| l.tipo);
        let un_disco = familia == Familia::Artista && self.es_un_disco();
        let exacta = self.sus_nombres();
        // Cada edición de un libro tiene su ficha, y es el mismo libro.
        let mut vistas: Vec<_> = self.lectura_de(familia).into_iter().map(cual_es).collect();
        let mut dichas = std::collections::BTreeSet::new();
        self.lecturas
            .iter()
            .filter(|l| Some(l.id.as_str()) != suya)
            .filter(|l| !matches!(l.tipo, Tipo::Otra | Tipo::Disco | Tipo::Saga))
            // De un disco no se dice que también hay un grupo que se llama así.
            .filter(|l| l.tipo != Tipo::Artista || !un_disco)
            .filter(|l| exacta.es_uno(&nombre_llano(&l.nombre)))
            // «También hay una serie de animación», y esta lo es: sin decir de cuándo ni de quién, no distingue nada.
            .filter(|l| {
                let (tipo, de_quien, año) = cual_es(l);
                Some(tipo) != su_tipo || !de_quien.is_empty() || año.is_some()
            })
            .filter(|l| {
                let esta = cual_es(l);
                let nueva = esta.1.is_empty() || !vistas.contains(&esta);
                vistas.push(esta);
                nueva
            })
            .map(descripcion::en_espanol)
            // Dos con el mismo nombre y sin nada que las distinga se dirían igual.
            .filter(|d| !d.is_empty() && dichas.insert(d.clone()))
            .take(CABEN)
            .collect()
    }
}

/// «Veinte mil leguas bajo el mar (película de 1907)»: lo de entre paréntesis dice cuál es de las que se llaman así, y no es
/// parte de su nombre. Si no dice qué es, o va con mayúscula, sí: «The Beatles (The White Album)».
fn sin_lo_que_la_distingue(nombre: &str) -> &str {
    let describe = |dentro: &str| {
        !dentro.starts_with(char::is_uppercase)
            && matches!(
                Tipo::de(dentro),
                Tipo::Pelicula | Tipo::Serie | Tipo::Libro | Tipo::Juego
            )
    };
    nombre
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(antes, dentro)| !antes.trim().is_empty() && describe(dentro))
        .map_or(nombre, |(antes, _)| antes.trim_end())
}

/// De qué clase es, de quién y de cuándo.
fn cual_es(l: &Lectura) -> (Tipo, Vec<String>, Option<u16>) {
    (l.tipo, pedida::a_quien_nombra(&l.dato), año_en(&l.dato))
}

fn con_mayuscula(frase: &str) -> String {
    let mut letras = frase.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

fn leer(cuerpo: &str) -> Result<Value, String> {
    serde_json::from_str(cuerpo).map_err(|_| "la ficha no se entiende".to_owned())
}

fn texto<'a>(v: &'a Value, campo: &str) -> &'a str {
    v.get(campo)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

/// Un texto que se va a enseñar o a buscar. A Wikidata y a TVmaze les escribe cualquiera: sin caracteres que
/// cambien el sentido de lo escrito ni saltos.
fn legible(v: &Value, campo: &str) -> String {
    texto(v, campo)
        .chars()
        .filter(|c| !cambia_el_sentido(*c) && !c.is_control())
        .take(300)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn lista<'a>(v: &'a Value, campo: &str) -> impl Iterator<Item = &'a Value> {
    v.get(campo)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(OBRAS)
}

/// El primer año que aparece en un texto: «película de 2001», «2015-10-06».
fn año_en(texto: &str) -> Option<u16> {
    texto
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| n.len() == 4)
        .find_map(|n| n.parse().ok().filter(|a| (1880..2100).contains(a)))
}

/// Identificadores de Wikidata: «Q» y cifras, y nada más.
fn es_ficha(id: &str) -> bool {
    id.len() <= 14
        && id
            .strip_prefix('Q')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Lo que en Wikidata se llama como lo buscado o empieza igual.
pub fn lecturas(cuerpo: &str) -> Result<Vec<Lectura>, String> {
    let v = leer(cuerpo)?;
    if v.get("error").is_some() {
        return Err("ahora mismo no contesta".to_owned());
    }
    Ok(lista(&v, "search")
        .filter(|e| es_ficha(texto(e, "id")))
        .filter_map(|e| {
            let nombre = legible(e, "label");
            let dato = legible(e, "description");
            let por = e.get("match").cloned().unwrap_or_default();
            (!nombre.is_empty() && !dato.is_empty()).then(|| Lectura {
                id: texto(e, "id").to_owned(),
                tipo: Tipo::de(&dato),
                nombre,
                dato,
                tambien: (texto(&por, "type") == "alias").then(|| legible(&por, "text")),
            })
        })
        .collect())
}

/// «Peach», «Durian», «GOT»: un apodo de una palabra corta es también el nombre de otra cosa, y buscarlo trae ruido.
/// «Duna» no lo es: solo cambia la última letra del nombre.
fn es_apodo_corto(apodo: &str, rotulos: &[String]) -> bool {
    const CORTO: usize = 8;
    let letras = apodo.chars().count();
    let casi_igual = |r: &String| {
        let iguales = r.chars().zip(apodo.chars()).take_while(|(a, b)| a == b);
        letras > 3 && r.chars().count() == letras && iguales.count() + 1 >= letras
    };
    apodo.is_ascii() && !apodo.contains(' ') && letras <= CORTO && !rotulos.iter().any(casi_igual)
}

/// Los nombres de unas fichas de Wikidata en español, en inglés y en su idioma, por su identificador.
fn nombres_de(v: &Value) -> Vec<(String, Vec<String>, String)> {
    let Some(fichas) = v.get("entities").and_then(Value::as_object) else {
        return Vec::new();
    };
    fichas
        .iter()
        .filter(|(id, _)| es_ficha(id))
        .map(|(id, f)| {
            let mut nombres = Vec::new();
            let rotulos: Vec<String> = ["es", "en", "mul"]
                .iter()
                .filter_map(|i| f.pointer(&format!("/labels/{i}")))
                .map(|l| legible(l, "value"))
                .collect();
            // «mul» es el nombre que vale en todos los idiomas.
            for idioma in ["es", "en", "mul", "ja"] {
                let dicho = |campo: &str| f.pointer(&format!("/{campo}/{idioma}"));
                nombres.extend(dicho("labels").map(|l| legible(l, "value")));
                nombres.extend(
                    dicho("aliases")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .take(6)
                        .map(|a| legible(a, "value"))
                        .filter(|a| !es_apodo_corto(a, &rotulos)),
                );
            }
            nombres.retain(|n| !n.is_empty() && n.len() <= 120);
            let dato = ["es", "en"]
                .iter()
                .find_map(|i| f.pointer(&format!("/descriptions/{i}/value"))?.as_str())
                .unwrap_or_default()
                .to_owned();
            (id.clone(), nombres, dato)
        })
        .collect()
}

/// Las series que ofrece TVmaze: su número, su nombre y si es de las conocidas.
fn series_halladas(v: &Value) -> Vec<(u64, String, u64)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let s = r.get("show")?;
            Some((
                s.get("id")?.as_u64()?,
                texto(s, "name").to_owned(),
                s.get("weight").and_then(Value::as_u64).unwrap_or(0),
            ))
        })
        .collect()
}

/// El título de un episodio, si es que lo es: «Episode 5», «Capítulo 5» y «TBA» son que no se sabe. «Episode 131» en el
/// primero de su temporada sí dice algo, y se queda.
fn titulo_de_episodio(titulo: &str, numero: u32) -> &str {
    /// Cómo se llama a un episodio en cada idioma, delante de su número o detrás.
    const PALABRAS: [&str; 14] = [
        "episode",
        "episodio",
        "episódio",
        "épisode",
        "capítulo",
        "capitulo",
        "chapitre",
        "chapter",
        "folge",
        "第",
        "話",
        "话",
        "集",
        "회",
    ];
    let mut resto = titulo.to_lowercase();
    // «001», a secas, es un título de «El juego del calamar».
    let mut lo_llama_episodio = false;
    for palabra in PALABRAS {
        if let Some(sin) = resto
            .strip_prefix(palabra)
            .or_else(|| resto.strip_suffix(palabra))
        {
            resto = sin.trim().to_owned();
            lo_llama_episodio = true;
        }
    }
    // «○△□» también lo es: vacío es lo que solo lleva guiones o puntos.
    let nada = resto
        .chars()
        .all(|c| c.is_whitespace() || "-–—.…?#".contains(c));
    // «Episode #1.5»: la temporada y el episodio.
    let suyo = resto
        .trim_start_matches('#')
        .rsplit('.')
        .next()
        .and_then(|n| n.parse::<u32>().ok());
    let sin_mas = lo_llama_episodio && suyo == Some(numero);
    if nada || sin_mas || matches!(resto.as_str(), "tba" | "tbd" | "to be announced") {
        ""
    } else {
        titulo
    }
}

/// Una serie de TVmaze con sus episodios y sus otros nombres.
pub fn serie(cuerpo: &str) -> Result<(Serie, Vec<String>), String> {
    let v = leer(cuerpo)?;
    let nombre = legible(&v, "name");
    let url = texto(&v, "url");
    if nombre.is_empty() || !url.starts_with("https://www.tvmaze.com/") {
        return Err("la ficha no dice qué serie es".to_owned());
    }
    let dentro = v.get("_embedded").cloned().unwrap_or_default();
    let mut temporadas: Vec<TemporadaPublica> = Vec::new();
    // Una serie diaria tiene miles.
    let episodios = dentro
        .get("episodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(5_000);
    for e in episodios {
        let cifra = |campo: &str| {
            e.get(campo)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
        };
        // Los especiales no llevan número.
        let (Some(t), Some(numero)) = (cifra("season"), cifra("number")) else {
            continue;
        };
        let fecha = texto(e, "airdate").to_owned();
        let episodio = Episodio {
            numero,
            fecha,
            titulo: titulo_de_episodio(&legible(e, "name"), numero).to_owned(),
        };
        match temporadas.iter_mut().find(|x| x.numero == t) {
            Some(suya) => suya.episodios.push(episodio),
            None => temporadas.push(TemporadaPublica {
                numero: t,
                episodios: vec![episodio],
            }),
        }
    }
    temporadas.sort_by_key(|t| t.numero);
    for t in &mut temporadas {
        t.episodios.sort_by_key(|e| e.numero);
        t.episodios.dedup_by_key(|e| e.numero);
    }
    // «Naruto» está fichada como las temporadas de 2002 a 2007: nadie la busca así.
    let corrida = temporadas.iter().any(|t| t.numero > 1_900);
    if corrida {
        let todos = temporadas
            .iter()
            .flat_map(|t| t.episodios.iter())
            .zip(1..)
            .map(|(e, numero)| Episodio {
                numero,
                fecha: e.fecha.clone(),
                titulo: titulo_de_episodio(&e.titulo, numero).to_owned(),
            })
            .collect();
        temporadas = vec![TemporadaPublica {
            numero: 1,
            episodios: todos,
        }];
    }
    // De los nombres de cada país, los que sirven aquí: en español, en inglés y el original en japonés.
    const PAISES: [&str; 7] = ["ES", "MX", "AR", "CL", "CO", "US", "GB"];
    let japonesa = texto(&v, "language") == "Japanese";
    let otros = lista(&dentro, "akas")
        .filter(|a| {
            let pais = a
                .get("country")
                .and_then(|c| c.get("code"))
                .and_then(Value::as_str);
            pais.is_some_and(|p| PAISES.contains(&p) || p == "JP" && japonesa)
        })
        .map(|a| legible(a, "name"))
        .filter(|n| !n.is_empty() && n.len() <= 120)
        .collect();
    let clase = match texto(&v, "type") {
        "Animation" => ANIMACION,
        "Documentary" => "Serie documental",
        "Reality" | "Talk Show" | "Game Show" | "Variety" | "Panel Show" | "News" => {
            "Programa de televisión"
        }
        _ => "Serie de televisión",
    };
    Ok((
        Serie {
            nombre,
            url: url.to_owned(),
            estreno: año_en(texto(&v, "premiered")),
            sigue: texto(&v, "status") != "Ended",
            clase: clase.to_owned(),
            temporadas,
            corrida,
            generos: detalle::generos(&v),
            nota: v
                .pointer("/rating/average")
                .and_then(Value::as_f64)
                .filter(|n| (0.0..=10.0).contains(n))
                .map(|n| (n * 10.0).round() as u8),
            minutos: ["averageRuntime", "runtime"]
                .iter()
                .find_map(|c| v.get(c)?.as_u64())
                .and_then(|m| u32::try_from(m).ok()),
            cuenta: crate::explorar::sin_html(texto(&v, "summary"), CUENTA),
        },
        otros,
    ))
}

/// Los discos de un artista de `MusicBrainz`, cada uno en su bloque.
pub fn discos(cuerpo: &str) -> Result<Vec<Obra>, String> {
    let v = leer(cuerpo)?;
    if v.get("error").is_some() {
        return Err("ahora mismo no contesta".to_owned());
    }
    Ok(lista(&v, "release-groups")
        .filter_map(|d| {
            let (id, titulo) = (texto(d, "id"), legible(d, "title"));
            if id.is_empty() || titulo.is_empty() {
                return None;
            }
            let tipos: Vec<&str> = lista(d, "secondary-types")
                .filter_map(Value::as_str)
                .collect();
            let clase = if tipos.contains(&"Compilation") {
                Clase::Recopilatorios
            } else if tipos.contains(&"Live") {
                Clase::Directos
            } else if tipos.contains(&"Soundtrack") || tipos.is_empty() {
                Clase::Discos
            } else {
                return None;
            };
            Some(Obra::nueva(
                format!("mb:{id}"),
                &titulo,
                &[],
                año_en(texto(d, "first-release-date")),
                clase,
            ))
        })
        .collect())
}

/// Los libros de una autora de Open Library.
pub fn libros(cuerpo: &str) -> Result<Vec<Obra>, String> {
    Ok(lista(&leer(cuerpo)?, "docs")
        // Con una sola edición casi siempre es una traducción o un estudio con su nombre.
        .filter(|l| l.get("edition_count").and_then(Value::as_u64).unwrap_or(0) > 1)
        .filter_map(|l| {
            let titulo = legible(l, "title");
            let id = texto(l, "key").trim_start_matches("/works/");
            let año = l
                .get("first_publish_year")
                .and_then(Value::as_u64)
                .and_then(|a| u16::try_from(a).ok());
            (!titulo.is_empty() && !id.is_empty())
                .then(|| Obra::nueva(format!("ol:{id}"), &titulo, &[], año, Clase::Libros))
        })
        .collect())
}

/// Si lo que se pide es lo que ha hecho alguien.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoDe {
    /// No se dice: «Mary Shelley» puede ser ella o la película.
    #[default]
    NoConsta,
    /// «Lo de Granados».
    Alguien,
    /// «Libros de Mary Shelley»: de quien hace eso.
    QuienHace(Tipo),
    /// Con la búsqueda privada no se pregunta a Wikidata qué ha hecho nadie.
    EnPrivado,
}

/// La persona de la que se habla y lo que hace, con su ficha si se sabe cuál es.
fn la_persona<'a>(
    consulta: &str,
    halladas: &'a [Lectura],
    categoria: Option<Category>,
    lo_de: LoDe,
) -> Option<(Tipo, Option<&'a Lectura>)> {
    let escrito = Nombres::nuevos([consulta]);
    let justa = |l: &&Lectura| escrito.es_uno(&nombre_llano(&l.nombre));
    let por_otro_nombre = |l: &&Lectura| {
        let otro = l.tambien.as_deref().unwrap_or_default();
        !otro.is_empty() && escrito.es_uno(&nombre_llano(otro))
    };
    let hay = |t: Tipo| halladas.iter().filter(justa).any(|l| l.tipo == t);
    let de = |vale: &dyn Fn(Tipo) -> bool| {
        let suyas = || halladas.iter().filter(|l| vale(l.tipo));
        suyas()
            .find(justa)
            .or_else(|| suyas().find(por_otro_nombre))
    };
    let persona = |t: Tipo| matches!(t, Tipo::Artista | Tipo::Autoria | Tipo::Cine);
    // Una obra que se llama así. Van de más a menos conocido: si sale antes que la persona, no se habla de ella.
    let obra_antes_de = |persona_suya: &Lectura| {
        halladas
            .iter()
            .take_while(|l| l.id != persona_suya.id)
            .filter(|l| !persona(l.tipo) && l.tipo != Tipo::Otra)
            .any(|l| justa(&l) || por_otro_nombre(&l))
    };
    let hay_de_cine = [Tipo::Serie, Tipo::Pelicula, Tipo::Saga]
        .into_iter()
        .any(hay);
    // «Kind of Blue» es un disco de Miles Davis, y también un grupo que casi nadie conoce. Van de más a menos conocido, y
    // «Metallica», de Metallica, no cuenta.
    let es_un_disco = halladas
        .iter()
        .filter(|l| justa(l) || por_otro_nombre(l))
        .find(|l| l.tipo == Tipo::Disco || persona(l.tipo))
        .is_some_and(|l| {
            l.tipo == Tipo::Disco && !escrito.es_uno(&pedida::a_quien_nombra(&l.dato))
        });
    let pedida = match lo_de {
        LoDe::QuienHace(t) => de(&|x| x == t),
        LoDe::Alguien => de(&persona),
        LoDe::NoConsta | LoDe::EnPrivado => None,
    };
    if let Some(l) = pedida {
        return Some((l.tipo, Some(l)));
    }
    let en_privado = lo_de == LoDe::EnPrivado;
    match (lo_de, categoria) {
        (_, Some(Category::Music) | None) if es_un_disco => None,
        (_, Some(Category::Music)) => Some((Tipo::Artista, de(&|t| t == Tipo::Artista))),
        (_, Some(Category::Libros)) => (hay(Tipo::Autoria) || !hay(Tipo::Libro))
            .then(|| (Tipo::Autoria, de(&|t| t == Tipo::Autoria))),
        (_, Some(Category::Movies | Category::Tv | Category::Anime))
            if !hay_de_cine && !en_privado =>
        {
            de(&|t| t == Tipo::Cine).map(|l| (l.tipo, Some(l)))
        }
        (_, None) if hay(Tipo::Artista) && !hay(Tipo::Serie) && !hay(Tipo::Pelicula) => {
            Some((Tipo::Artista, de(&|t| t == Tipo::Artista)))
        }
        (_, None) if hay(Tipo::Autoria) => Some((Tipo::Autoria, de(&|t| t == Tipo::Autoria))),
        // Un apodo de una palabra lo es también de otras mil cosas: «Granados» es un pueblo.
        (_, None) if !en_privado => de(&persona)
            .filter(|l| justa(l) || nombre_llano(consulta).len() > 1)
            .filter(|l| !obra_antes_de(l))
            .map(|l| (l.tipo, Some(l))),
        _ => None,
    }
}

/// Pregunta quién y qué se llama así, y reúne lo que hace falta para ordenarlo.
///
/// Lo que no conteste se queda sin saber: solo falla si no contesta nadie.
///
/// # Errors
/// Si ninguna ficha contesta.
pub async fn averiguar(
    red: &dyn HttpTransport,
    consulta: &str,
    categoria: Option<Category>,
    lo_de: LoDe,
) -> Result<Ficha, String> {
    let consulta = consulta.trim();
    // Un título no es una frase larga.
    if consulta.is_empty() || consulta.split_whitespace().count() > 9 {
        return Ok(Ficha::default());
    }
    let de_cine = matches!(
        categoria,
        None | Some(Category::Movies | Category::Tv | Category::Anime)
    );
    let plazo = if lo_de == LoDe::EnPrivado {
        PLAZO_DE_UNA_POR_TOR
    } else {
        PLAZO_DE_UNA
    };
    let (halladas, series) = tokio::join!(a_tiempo(plazo, buscar_lecturas(red, consulta)), async {
        if de_cine {
            a_tiempo(plazo, buscar_series(red, consulta)).await
        } else {
            Ok(Vec::new())
        }
    });
    let fallan = halladas.is_err() && (series.is_err() || !de_cine);
    let mut a_medias = halladas.is_err() || series.is_err();
    let halladas = halladas.unwrap_or_default();
    let escrito = Nombres::nuevos([consulta]);
    let exactas: Vec<&Lectura> = halladas
        .iter()
        .filter(|l| escrito.es_uno(&nombre_llano(&l.nombre)))
        .collect();
    let mut ficha = Ficha {
        lecturas: halladas.clone(),
        ..Ficha::default()
    };
    if let Some((tipo, suya)) = la_persona(consulta, &halladas, categoria, lo_de) {
        let hallado = match suya {
            Some(l) if tipo == Tipo::Cine => Ok(Some(quien_hace_cine(red, l).await)),
            _ => de_alguien(red, suya.map_or(consulta, |l| &l.nombre), tipo).await,
        };
        match hallado {
            Ok(Some((quien, obras))) => {
                ficha.nombre.clone_from(&quien.nombre);
                // «Granados» es «Enrique Granados»: sus copias dicen cualquiera de los dos.
                if nombre_llano(&quien.nombre) != nombre_llano(consulta) {
                    ficha.nombres.push(consulta.to_owned());
                }
                ficha.quien = Some(quien);
                ficha.a_medias = a_medias || obras.is_err();
                ficha.obras = obras.unwrap_or_default();
                return Ok(ficha);
            }
            Ok(None) => {}
            Err(_) => a_medias = true,
        }
    }
    let (serie, peliculas) = tokio::join!(
        a_tiempo(
            plazo,
            la_serie(red, consulta, &halladas, series.unwrap_or_default())
        ),
        a_tiempo(
            plazo,
            las_peliculas(red, consulta, &halladas, de_cine, categoria)
        )
    );
    ficha.a_medias = a_medias || serie.is_err() || peliculas.is_err();
    let serie = serie.unwrap_or_default();
    let (peliculas, nombres) = peliculas.unwrap_or_default();
    ficha.obras = peliculas;
    if let Some((s, otros)) = serie {
        ficha.nombres.push(s.nombre.clone());
        ficha.nombres.extend(otros);
        ficha.serie = Some(s);
    }
    ficha.nombres.extend(nombres);
    // En español si se llama así de verdad; si no, como lo llame su ficha.
    ficha.nombre = exactas
        .iter()
        .find(|l| l.tipo != Tipo::Otra)
        .map(|l| l.nombre.clone())
        // El nombre que tiene en España, si es el que se ha escrito.
        .or_else(|| {
            ficha
                .nombres
                .iter()
                .find(|n| escrito.es_uno(&nombre_llano(n)))
                .cloned()
        })
        .or_else(|| ficha.serie.as_ref().map(|s| s.nombre.clone()))
        .or_else(|| {
            // «one punch» es el principio de una sola cosa.
            ficha
                .lecturas
                .iter()
                .find(|l| l.tipo != Tipo::Otra)
                .map(|l| l.nombre.clone())
        })
        .unwrap_or_default();
    let (nombre, mut vistos) = (ficha.nombre.clone(), Vec::new());
    ficha.nombres.retain(|n| {
        let nuevo = *n != nombre && !vistos.contains(n);
        vistos.push(n.clone());
        nuevo
    });
    ficha.nombres.truncate(16);
    if fallan {
        return Err("las fichas públicas no contestan".to_owned());
    }
    Ok(ficha)
}

async fn a_tiempo<T>(
    plazo: std::time::Duration,
    pregunta: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(plazo, pregunta)
        .await
        .unwrap_or_else(|_| Err("no contesta a tiempo".to_owned()))
}

async fn buscar_lecturas(red: &dyn HttpTransport, consulta: &str) -> Result<Vec<Lectura>, String> {
    const INTENTOS: u32 = 4;
    let url = crate::idioma::busqueda_en_wikidata(consulta, "es");
    // A ratos dice que está ocupada, y suele pasársele enseguida.
    let mut fallo = String::new();
    for intento in 1..=INTENTOS {
        match lecturas(&autoria::pedir(red, url.clone()).await?) {
            Ok(halladas) => return Ok(halladas),
            Err(motivo) => fallo = motivo,
        }
        if intento < INTENTOS {
            tokio::time::sleep(PAUSA * intento).await;
        }
    }
    Err(fallo)
}

async fn buscar_series(
    red: &dyn HttpTransport,
    consulta: &str,
) -> Result<Vec<(u64, String, u64)>, String> {
    let url = format!("{TVMAZE}/search/shows?q={}", encode_component(consulta));
    Ok(series_halladas(&leer(&autoria::pedir(red, url).await?)?))
}

/// La serie que se llama así. Con una sola palabra tiene que ser justo esa; con dos o más vale que empiece igual,
/// porque «one punch» solo puede ser una cosa.
async fn la_serie(
    red: &dyn HttpTransport,
    consulta: &str,
    halladas: &[Lectura],
    series: Vec<(u64, String, u64)>,
) -> Result<Option<(Serie, Vec<String>)>, String> {
    const CONOCIDA: u64 = 60;
    let nombres = Nombres::nuevos([consulta]);
    let suya = series
        .iter()
        .find(|(_, n, _)| nombres.es_uno(&nombre_llano(n)))
        .map(|(id, ..)| (*id, true))
        .or_else(|| {
            let (id, _, peso) = series.first()?;
            (*peso >= CONOCIDA).then_some((*id, false))
        });
    let Some((id, exacta)) = suya else {
        return Ok(None);
    };
    let url = format!("{TVMAZE}/shows/{id}?embed%5B%5D=episodes&embed%5B%5D=akas");
    let (serie, otros) = serie(&autoria::pedir(red, url).await?)?;
    if exacta {
        return Ok(Some((serie, otros)));
    }
    // «juego de tronos» la encuentra por su nombre en España: tiene que constar en algún sitio.
    let escrito = nombre_llano(consulta);
    let consta = std::iter::once(&serie.nombre).chain(&otros).any(|n| {
        let llano = nombre_llano(n);
        nombres.es_uno(&llano) || escrito.len() > 1 && llano.starts_with(&escrito)
    });
    let hay_serie_asi = halladas
        .iter()
        .any(|l| l.tipo == Tipo::Serie && nombres.es_uno(&nombre_llano(&l.nombre)));
    Ok((consta || hay_serie_asi && escrito.len() > 1).then_some((serie, otros)))
}

/// Las películas de la saga y los nombres en otros idiomas de lo que se llama justo así.
async fn las_peliculas(
    red: &dyn HttpTransport,
    consulta: &str,
    halladas: &[Lectura],
    de_cine: bool,
    categoria: Option<Category>,
) -> Result<(Vec<Obra>, Vec<String>), String> {
    let nombres = Nombres::nuevos([consulta]);
    let exacta = |l: &Lectura| nombres.es_uno(&nombre_llano(&l.nombre));
    let de_la_saga = async {
        let Some(saga) = halladas
            .iter()
            .find(|l| de_cine && l.tipo == Tipo::Saga && exacta(l))
        else {
            return Ok(Vec::new());
        };
        // P179 es «forma parte de la serie».
        let url = format!(
            "{WIKIDATA}&action=query&list=search&srlimit=30&srsearch={}",
            encode_component(&format!("haswbstatement:P179={}", saga.id))
        );
        fichas_halladas(&autoria::pedir(red, url).await?)
    };
    let mut ids: Vec<String> = halladas
        .iter()
        .filter(|l| {
            l.tipo == Tipo::Pelicula && de_cine
                || exacta(l)
                    && !matches!(l.tipo, Tipo::Otra | Tipo::Disco)
                    // Cómo llaman fuera a un libro no es otro nombre del disco que se titula igual.
                    && categoria.is_none_or(|c| pedida::es_de(l.tipo, c))
        })
        .map(|l| l.id.clone())
        .collect();
    for id in de_la_saga.await? {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.truncate(40);
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let url = format!(
        "{WIKIDATA}&action=wbgetentities&props=labels%7Caliases%7Cdescriptions&languages=es%7Cen%7Cmul%7Cja&ids={}",
        ids.join("%7C")
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    let mut fichas = nombres_de(&v);
    fichas.sort_by_key(|(id, ..)| ids.iter().position(|x| x == id));
    let mut suyos = Vec::new();
    let mut obras = Vec::new();
    for (id, nombres_suyos, dato) in fichas {
        let Some(nombre) = nombres_suyos.first() else {
            continue;
        };
        let tipo = Tipo::de(&dato);
        let igual = halladas.iter().any(|l| l.id == id && exacta(l));
        if igual
            && matches!(
                tipo,
                Tipo::Serie | Tipo::Saga | Tipo::Pelicula | Tipo::Juego | Tipo::Libro
            )
        {
            suyos.extend(nombres_suyos.iter().take(6).cloned());
        }
        if de_cine && tipo == Tipo::Pelicula {
            obras.push((id, nombre.clone(), nombres_suyos.clone(), año_en(&dato)));
        }
    }
    // Lo que distingue a cada película es lo que sigue al nombre de la saga.
    let saga = Nombres::nuevos(std::iter::once(consulta).chain(suyos.iter().map(String::as_str)));
    let obras = obras
        .into_iter()
        .map(|(id, nombre, otros, año)| {
            let cola: Vec<String> = otros
                .iter()
                .filter_map(|n| match saga.relacion(&nombre_llano(n), &[]) {
                    crate::entera::Relacion::Deriva(resto) => Some(resto.join(" ")),
                    crate::entera::Relacion::Es => None,
                    _ => Some(n.clone()),
                })
                .collect();
            let mut obra = Obra::nueva(format!("wd:{id}"), &nombre, &cola, año, Clase::Peliculas);
            // Su nombre entero no distingue: es lo que queda detrás del de la saga lo que se compara.
            if !cola.is_empty() {
                obra.llanos.remove(0);
            }
            obra
        })
        .filter(|o| o.año.is_some())
        .collect();
    Ok((obras, suyos))
}

/// Los identificadores de una lista de Wikidata.
fn fichas_halladas(cuerpo: &str) -> Result<Vec<String>, String> {
    let v = leer(cuerpo)?;
    let halladas = v
        .pointer("/query/search")
        .and_then(Value::as_array)
        .ok_or("Wikidata no ha dado la lista")?;
    let ids = halladas.iter().map(|r| texto(r, "title").to_owned());
    Ok(ids.filter(|id| es_ficha(id)).collect())
}

/// Quien hace cine, con sus películas: las que dirigió y en las que sale, lo más conocido delante.
async fn quien_hace_cine(
    red: &dyn HttpTransport,
    suya: &Lectura,
) -> (Quien, Result<Vec<Obra>, String>) {
    /// Las que caben en una pregunta por sus nombres.
    const CABEN: usize = 50;
    let quien = Quien {
        tipo: Tipo::Cine,
        nombre: suya.nombre.clone(),
        url: format!("https://www.wikidata.org/wiki/{}", suya.id),
    };
    // Con las menos preguntas: Wikidata deja muy pocas por minuto. P57 es quien la dirige y P161, quien sale en ella.
    let obras = async {
        let suyas = format!("haswbstatement:P57={0}|P161={0}", suya.id);
        let url = format!(
            "{WIKIDATA}&action=query&list=search&srlimit={CABEN}&srsort=incoming_links_desc&srsearch={}",
            encode_component(&suyas)
        );
        let ids = fichas_halladas(&autoria::pedir(red, url).await?)?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!(
            "{WIKIDATA}&action=wbgetentities&props=labels%7Caliases%7Cdescriptions&languages=es%7Cen%7Cmul%7Cja&ids={}",
            ids.join("%7C")
        );
        let v = leer(&autoria::pedir(red, url).await?)?;
        Ok(filmografia(&v, &ids, &nombre_llano(&suya.nombre)))
    };
    (quien, obras.await)
}

/// Las películas de esas fichas que dicen de qué año son. Van de más a menos conocidas, y una de cada: la que dirigió, que
/// lo dice su descripción, y en la que sale. Hay quien ha dirigido mucho y se le conoce por salir en otra.
fn filmografia(v: &Value, ids: &[String], quien: &[String]) -> Vec<Obra> {
    let mut fichas = nombres_de(v);
    fichas.sort_by_key(|(id, ..)| ids.iter().position(|x| x == id));
    let (mut dirige, mut sale) = (Vec::new(), Vec::new());
    for (id, nombres, dato) in fichas {
        let (Tipo::Pelicula, Some(año), Some(nombre)) =
            (Tipo::de(&dato), año_en(&dato), nombres.first())
        else {
            continue;
        };
        // «El hombre orquesta (película de 1900)»: lo de detrás es para distinguirla allí.
        let nombre = nombre.split(" (").next().unwrap_or(nombre);
        // «mul» es el nombre que vale en todos los idiomas: hay fichas que no tienen otro.
        let fuera = ["en", "mul"]
            .iter()
            .find_map(|i| v.pointer(&format!("/entities/{id}/labels/{i}")));
        let fuera = fuera.map(|l| legible(l, "value"));
        let id = format!("wd:{id}");
        let obra = Obra {
            fuera: fuera.filter(|n| !n.is_empty() && n != nombre),
            ..Obra::nueva(id, nombre, &nombres, Some(año), Clase::Peliculas)
        };
        let dicho = nombre_llano(&dato);
        if quien.iter().all(|p| dicho.contains(p)) {
            dirige.push(obra);
        } else {
            sale.push(obra);
        }
    }
    let (mut dirige, mut sale) = (dirige.into_iter(), sale.into_iter());
    let mut obras = Vec::new();
    loop {
        let par = [dirige.next(), sale.next()];
        if par.iter().all(Option::is_none) {
            return obras;
        }
        obras.extend(par.into_iter().flatten());
    }
}

/// Quien se llama así, con sus discos o sus libros.
async fn de_alguien(
    red: &dyn HttpTransport,
    nombre: &str,
    tipo: Tipo,
) -> Result<Option<(Quien, Result<Vec<Obra>, String>)>, String> {
    let fichas = if tipo == Tipo::Artista {
        autoria::buscar_artistas(red, nombre).await?
    } else {
        autoria::buscar_autores(red, nombre).await?
    };
    let Some(suya) = autoria::quienes(nombre, fichas).into_iter().next() else {
        return Ok(None);
    };
    let Some((_, id)) = suya.id.split_once(':') else {
        return Ok(None);
    };
    let a_tiempo = |url: String| async move {
        tokio::time::timeout(PLAZO_DE_OBRAS, autoria::pedir(red, url))
            .await
            .map_err(|_| "no contesta a tiempo".to_owned())?
    };
    let (url, obras) = if tipo == Tipo::Artista {
        tokio::time::sleep(PAUSA).await;
        let pagina = format!(
            "https://musicbrainz.org/ws/2/release-group?artist={id}&type=album&limit=100&fmt=json&release-group-status=website-default"
        );
        let obras = a_tiempo(pagina).await.and_then(|c| discos(&c));
        (format!("https://musicbrainz.org/artist/{id}"), obras)
    } else {
        let pagina = format!(
            "https://openlibrary.org/search.json?author_key={id}&sort=editions&limit=100&fields=key,title,first_publish_year,edition_count"
        );
        let obras = a_tiempo(pagina).await.and_then(|c| libros(&c));
        (format!("https://openlibrary.org/authors/{id}"), obras)
    };
    Ok(Some((
        Quien {
            tipo,
            nombre: suya.nombre,
            url,
        },
        obras,
    )))
}

/// Lo escrito, plegado: con lo que se guarda una ficha.
#[must_use]
pub fn clave(consulta: &str, categoria: Option<Category>) -> String {
    // Con el «2», las que se guardaron tomando un disco por un grupo se vuelven a pedir.
    format!("{} {categoria:?} 2", plegar_acentos(consulta.trim()))
}

#[cfg(test)]
mod pruebas;

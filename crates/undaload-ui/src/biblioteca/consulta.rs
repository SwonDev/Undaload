//! Lo que se escribe en el buscador de la Biblioteca. Además de palabras entiende «de los 80 sin ver», «más de 4 GB»,
//! «>4 GB», «ext:mkv», «-tag» y «esto | aquello». Guardada, es una colección que se hace sola.

use super::obras::{DeCasa, Saber};
use super::{Clase, Ficha, lenguas};
use crate::formato;

/// Una pregunta: basta con que se cumpla una de sus alternativas, y de ella, todo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Consulta {
    alternativas: Vec<Vec<Condicion>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Condicion {
    /// «-tag»: que no lo cumpla.
    no: bool,
    que: Que,
}

#[derive(Clone, Debug, PartialEq)]
enum Que {
    /// Está en su título, su archivo o sus etiquetas.
    Palabra(String),
    Extension(String),
    Etiqueta(String),
    Clase(Clase),
    /// Quien la escribe, la dirige, la canta o sale en ella.
    Persona(String),
    Genero(String),
    /// Desde y hasta, los dos incluidos.
    Año(u16, u16),
    /// Más, menos, o entre tantos bytes.
    Tamano(RangoTamano),
    /// Al menos tantas.
    Estrellas(u8),
    Visto(Visto),
    Favorito,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Visto {
    Si,
    No,
    AMedias,
}

/// Lo que se mira de un archivo, para no calcularlo por cada condición.
pub struct Mirado<'a> {
    pub f: &'a Ficha,
    pub saber: &'a Saber,
    pub avance: Option<f32>,
}

impl Consulta {
    pub fn leer(texto: &str) -> Self {
        let trozos = trozos(texto);
        let mut alternativas = vec![Vec::new()];
        let mut i = 0;
        // «A o B» solo separa si alguna de las partes es una orden: «vivo o muerto» es un título.
        let con_ordenes = trozos.iter().any(es_orden);
        while i < trozos.len() {
            let t = &trozos[i];
            if !t.literal && (t.texto == "|" || con_ordenes && t.texto == "o") {
                alternativas.push(Vec::new());
                i += 1;
                continue;
            }
            let (no, resto) = match t.texto.strip_prefix('-') {
                Some(r) if !t.literal && !r.is_empty() => (true, r),
                _ => (false, t.texto.as_str()),
            };
            let (que, gasta) = if t.literal {
                (vec![Que::Palabra(resto.to_owned())], 1)
            } else {
                condicion(resto, &trozos[i + 1..])
            };
            if let Some(ultima) = alternativas.last_mut() {
                ultima.extend(que.into_iter().map(|que| Condicion { no, que }));
            }
            i += gasta;
        }
        alternativas.retain(|a| !a.is_empty());
        Self { alternativas }
    }

    pub fn vacia(&self) -> bool {
        self.alternativas.is_empty()
    }

    /// ¿Pide algo más que palabras? Entonces tiene sentido guardarla.
    pub fn con_condiciones(&self) -> bool {
        self.alternativas.len() > 1
            || self
                .alternativas
                .iter()
                .flatten()
                .any(|c| c.no || !matches!(c.que, Que::Palabra(_)))
    }

    /// ¿Hace falta saber por dónde va cada uno?
    pub fn cumple(&self, m: &Mirado<'_>) -> bool {
        self.vacia()
            || self
                .alternativas
                .iter()
                .any(|a| a.iter().all(|c| c.que.cumple(m) != c.no))
    }
}

pub(crate) struct Trozo {
    pub(crate) texto: String,
    /// Iba entre comillas.
    pub(crate) literal: bool,
}

/// Las palabras, sin tildes ni mayúsculas; lo que va entre comillas, de una pieza.
pub(crate) fn trozos(texto: &str) -> Vec<Trozo> {
    let mut hay = Vec::new();
    let texto: String = texto.chars().map(lenguas::signo).collect();
    // El Mac cambia solo las comillas rectas por las curvas.
    let comillas = ['"', '«', '»', '“', '”'];
    for (i, parte) in texto.split(comillas).enumerate() {
        if i % 2 == 1 {
            let texto = formato::llano(parte.trim());
            if !texto.is_empty() {
                hay.push(Trozo {
                    texto,
                    literal: true,
                });
            }
            continue;
        }
        hay.extend(formato::llano(parte).split_whitespace().map(|p| Trozo {
            texto: p.to_owned(),
            literal: false,
        }));
    }
    lenguas::al_espanol(hay)
}

pub(crate) fn es_orden(t: &Trozo) -> bool {
    !t.literal && (t.texto.contains(':') || t.texto.starts_with(['>', '<', '-']))
}

/// Qué pide una palabra, y cuántas se lleva con las que siguen.
fn condicion(palabra: &str, siguen: &[Trozo]) -> (Vec<Que>, usize) {
    let mas = |n: usize| {
        siguen
            .get(n)
            .filter(|t| !t.literal)
            .map(|t| t.texto.as_str())
    };
    if let Some((campo, valor)) = palabra.split_once(':') {
        // «autor: galdós», y «autor:"benito pérez"».
        let (valor, gasta) = if valor.is_empty() {
            match siguen.first() {
                Some(t) => (t.texto.as_str(), 2),
                None => return (Vec::new(), 1),
            }
        } else {
            (valor, 1)
        };
        if let Some(que) = de_campo(campo, valor) {
            return (vec![que], gasta);
        }
        return (vec![Que::Palabra(palabra.to_owned())], 1);
    }
    if let Some((op, cifra)) = palabra
        .strip_prefix(">=")
        .map(|c| (">=", c))
        .or_else(|| palabra.strip_prefix("<=").map(|c| ("<=", c)))
        .or_else(|| palabra.strip_prefix('>').map(|c| (">", c)))
        .or_else(|| palabra.strip_prefix('<').map(|c| ("<", c)))
    {
        // «>4gb», «>4 gb», «> 4 gb».
        let intentos = [
            (cifra.to_owned(), 1),
            (format!("{cifra}{}", mas(0).unwrap_or_default()), 2),
            (
                format!(
                    "{cifra}{}{}",
                    mas(0).unwrap_or_default(),
                    mas(1).unwrap_or_default()
                ),
                3,
            ),
        ];
        for (texto, gasta) in intentos {
            if gasta <= siguen.len() + 1
                && let Some(rango) = RangoTamano::leer(&format!("{op}{texto}"))
            {
                return (vec![Que::Tamano(rango)], gasta);
            }
        }
    }
    // «más de 4 gb» y «menos de 700mb», con su unidad: «Más de 100 mentiras» es un título.
    if let ("mas" | "menos", Some("de"), Some(cifra)) = (palabra, mas(0), mas(1)) {
        let op = if palabra == "mas" { ">" } else { "<" };
        let junto = cifra.ends_with('b').then(|| (cifra.to_owned(), 3));
        let aparte = mas(2)
            .filter(|unidad| unidad.ends_with('b'))
            .map(|unidad| (format!("{cifra}{unidad}"), 4));
        if let Some((texto, gasta)) = junto.or(aparte)
            && let Some(rango) = RangoTamano::leer(&format!("{op}{texto}"))
        {
            return (vec![Que::Tamano(rango)], gasta);
        }
    }
    match (palabra, mas(0), mas(1)) {
        ("sin", Some("ver" | "leer" | "oir" | "terminar" | "empezar"), _) => {
            return (vec![Que::Visto(Visto::No)], 2);
        }
        ("a", Some("medias"), _) => return (vec![Que::Visto(Visto::AMedias)], 2),
        ("de", Some("los"), Some(decada)) => {
            if let Some((desde, hasta)) = de_la_decada(decada) {
                return (vec![Que::Año(desde, hasta)], 3);
            }
        }
        ("de", Some(a), _) => {
            if let Some(a) = un_año(a) {
                return (vec![Que::Año(a, a)], 2);
            }
        }
        (n, Some("estrella" | "estrellas"), _) => {
            if let Some(n) = n.parse().ok().filter(|n| (1..=5).contains(n)) {
                return (vec![Que::Estrellas(n)], 2);
            }
        }
        ("visto" | "vistos" | "vista" | "vistas" | "leido" | "leidos", ..) => {
            return (vec![Que::Visto(Visto::Si)], 1);
        }
        ("favoritos" | "favoritas", ..) => return (vec![Que::Favorito], 1),
        _ => {}
    }
    (vec![Que::Palabra(palabra.to_owned())], 1)
}

fn de_campo(campo: &str, valor: &str) -> Option<Que> {
    let suyo = valor.to_owned();
    Some(match campo {
        "ext" | "extension" | "formato" => Que::Extension(valor.trim_start_matches('.').to_owned()),
        "tag" | "etiqueta" => Que::Etiqueta(suyo),
        "autor" | "autora" | "con" | "director" | "directora" | "actor" | "actriz" | "artista" => {
            Que::Persona(suyo)
        }
        "titulo" => Que::Palabra(suyo),
        "genero" => Que::Genero(suyo),
        "tipo" | "clase" => Que::Clase(
            Clase::TODAS
                .into_iter()
                .find(|c| c.id().starts_with(valor) && valor.len() > 2)?,
        ),
        "año" | "ano" => match valor.split_once("..").or_else(|| valor.split_once('-')) {
            Some((a, b)) => Que::Año(un_año(a)?, un_año(b)?),
            None => {
                let a = un_año(valor)?;
                Que::Año(a, a)
            }
        },
        "tamaño" | "tamano" => Que::Tamano(RangoTamano::leer(valor)?),
        "estrellas" | "nota" => Que::Estrellas(valor.parse().ok().filter(|n| (1..=5).contains(n))?),
        _ => return None,
    })
}

fn un_año(texto: &str) -> Option<u16> {
    let a = (texto.len() == 4).then(|| texto.parse().ok())??;
    (1850..=2100).contains(&a).then_some(a)
}

/// «80» son los ochenta del siglo pasado; «20», los veinte de este no: aún no han acabado, y nadie los dice así.
fn de_la_decada(texto: &str) -> Option<(u16, u16)> {
    let desde = match texto {
        "veinte" => 1920,
        "treinta" => 1930,
        "cuarenta" => 1940,
        "cincuenta" => 1950,
        "sesenta" => 1960,
        "setenta" => 1970,
        "ochenta" => 1980,
        "noventa" => 1990,
        "dosmil" | "2000" => 2000,
        t if t.len() == 2 => 1900 + t.parse::<u16>().ok().filter(|n| n % 10 == 0 && *n > 0)?,
        t => un_año(t).filter(|a| a % 10 == 0)?,
    };
    Some((desde, desde + 9))
}

/// Un filtro de tamaño (`>1gb`, `>=500mb`, `<2gb`, `<=100mb`, `1gb..4gb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RangoTamano {
    min: Option<(u64, bool)>,
    max: Option<(u64, bool)>,
}

impl RangoTamano {
    pub(crate) fn leer(valor: &str) -> Option<Self> {
        if let Some((a, b)) = valor.split_once("..") {
            let min = if a.is_empty() {
                None
            } else {
                Some((bytes(a)?, true))
            };
            let max = if b.is_empty() {
                None
            } else {
                Some((bytes(b)?, true))
            };
            return (min.is_some() || max.is_some()).then_some(Self { min, max });
        }
        if let Some(r) = valor.strip_prefix(">=") {
            return Some(Self {
                min: Some((bytes(r)?, true)),
                max: None,
            });
        }
        if let Some(r) = valor.strip_prefix("<=") {
            return Some(Self {
                min: None,
                max: Some((bytes(r)?, true)),
            });
        }
        if let Some(r) = valor.strip_prefix('>') {
            return Some(Self {
                min: Some((bytes(r)?, false)),
                max: None,
            });
        }
        if let Some(r) = valor.strip_prefix('<') {
            return Some(Self {
                min: None,
                max: Some((bytes(r)?, false)),
            });
        }
        None
    }

    pub(crate) fn cumple(self, n: u64) -> bool {
        let ok_min = self
            .min
            .is_none_or(|(m, inc)| if inc { n >= m } else { n > m });
        let ok_max = self
            .max
            .is_none_or(|(m, inc)| if inc { n <= m } else { n < m });
        ok_min && ok_max
    }
}

/// «4gb», «700mb», «1,5gb».
pub(crate) fn bytes(texto: &str) -> Option<u64> {
    let corte = texto.find(|c: char| c.is_ascii_alphabetic())?;
    let cifra: f64 = texto[..corte].replace(',', ".").parse().ok()?;
    let unidad = match &texto[corte..] {
        "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return None,
    };
    (cifra.is_finite() && cifra >= 0.0).then_some((cifra * unidad) as u64)
}

impl Que {
    fn cumple(&self, m: &Mirado<'_>) -> bool {
        let f = m.f;
        let detalle = || {
            let o: &DeCasa = f.obra.as_ref()?;
            m.saber.detalle(&o.clave)
        };
        match self {
            Self::Palabra(p) => f.llano.contains(p.as_str()),
            Self::Extension(e) => {
                f.e.ruta
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(e))
            }
            Self::Etiqueta(t) => f.e.etiquetas.iter().any(|x| formato::llano(x).contains(t)),
            Self::Clase(c) => f.l.clase == *c,
            Self::Persona(p) => {
                let suya = |n: &str| formato::llano(n).contains(p.as_str());
                f.de_quien().is_some_and(suya)
                    || detalle().is_some_and(|d| {
                        d.direccion.iter().any(|n| suya(n))
                            || d.reparto.iter().any(|q| suya(&q.nombre))
                    })
            }
            Self::Genero(g) => {
                detalle().is_some_and(|d| d.generos.iter().any(|x| formato::llano(x).contains(g)))
            }
            Self::Año(desde, hasta) => f.año().is_some_and(|a| (*desde..=*hasta).contains(&a)),
            Self::Tamano(rango) => rango.cumple(f.e.tamano),
            Self::Estrellas(n) => m
                .saber
                .marca(f)
                .and_then(|a| a.estrellas)
                .is_some_and(|e| e >= *n),
            Self::Visto(Visto::Si) => m.avance.is_some_and(|a| a >= 1.0),
            Self::Visto(Visto::No) => m.avance.is_none(),
            Self::Visto(Visto::AMedias) => m.avance.is_some_and(|a| a < 1.0),
            Self::Favorito => f.e.favorito,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;
    use std::sync::Arc;

    use undaload_engines::store::{Apuntada, Elemento};
    use undaload_sources::fichas::detalle::{Detalle, Quien};

    use super::*;
    use crate::biblioteca::obras::Averiguada;
    use crate::biblioteca::{Biblioteca, Lectura};

    fn biblioteca() -> Biblioteca {
        let mut b = Biblioteca::default();
        let fichas = [
            (
                "Películas/Blade.Runner.1982.1080p.mkv",
                9_000_000_000,
                false,
            ),
            ("Películas/Brazil (1985).avi", 700_000_000, false),
            ("Películas/Vivo o muerto (1952).mkv", 2_000_000_000, true),
            ("Libros/Niebla.epub", 1_000_000, false),
        ]
        .into_iter()
        .zip(1..)
        .map(|((r, tamano, favorito), id)| {
            let ruta = PathBuf::from("/yo").join(r);
            let l = Lectura::de(&ruta, false, &["/yo".into()]);
            let e = Elemento {
                id,
                ruta,
                tamano,
                favorito,
                etiquetas: if id == 2 {
                    vec!["Raras".into()]
                } else {
                    Vec::new()
                },
                ..Elemento::default()
            };
            Ficha::nueva(e, l)
        })
        .collect();
        b.poner_fichas(Arc::new(fichas));
        let d = Detalle {
            generos: vec!["Ciencia ficción".into()],
            direccion: vec!["Ridley Scott".into()],
            reparto: vec![Quien {
                nombre: "Harrison Ford".into(),
                papel: None,
            }],
            ..Detalle::default()
        };
        let saber = Arc::make_mut(&mut b.saber);
        saber.averiguadas.insert(
            "cine:blade runner:1982".into(),
            Averiguada::Una(Arc::new(d)),
        );
        let clave = "cine:brazil:1985".to_owned();
        saber.apuntadas.insert(
            clave.clone(),
            Apuntada {
                clave,
                estrellas: Some(4),
                ..Apuntada::default()
            },
        );
        b
    }

    #[test]
    fn se_entiende_lo_que_se_pide() {
        let b = biblioteca();
        let salen = |texto: &str| -> Vec<i64> {
            let c = Consulta::leer(texto);
            b.fichas
                .iter()
                // Brazil está vista; la primera, a medias.
                .filter(|f| {
                    let avance = [Some(0.4), Some(1.0), None, None][f.e.id as usize - 1];
                    c.cumple(&Mirado {
                        f,
                        saber: &b.saber,
                        avance,
                    })
                })
                .map(|f| f.e.id)
                .collect()
        };
        for (texto, ids) in [
            ("", &[1, 2, 3, 4][..]),
            ("blade", &[1]),
            ("de los 80", &[1, 2]),
            ("de los ochenta visto", &[2]),
            ("sin ver", &[3, 4]),
            ("a medias", &[1]),
            (">4 GB", &[1]),
            (">4gb", &[1]),
            ("más de 4 GB", &[1]),
            ("menos de 800mb ext:avi", &[2]),
            ("más de 100 mentiras", &[]),
            ("> 1,5 GB", &[1, 3]),
            ("<800MB ext:avi", &[2]),
            ("ext:mkv -blade", &[3]),
            ("-etiqueta:raras tipo:películas", &[1, 3]),
            ("autor:scott | autor:\"harrison ford\"", &[1]),
            ("género:ciencia", &[1]),
            ("title:blade creator:scott", &[1]),
            ("ext:epub o ext:avi", &[2, 4]),
            ("vivo o muerto", &[3]),
            ("año:1950..1960", &[3]),
            ("de 1985", &[2]),
            ("4 estrellas", &[2]),
            ("favoritos", &[3]),
            ("\"vivo o\"", &[3]),
            ("nada:raro", &[]),
        ] {
            assert_eq!(salen(texto), ids, "«{texto}»");
        }
    }

    /// Lo que encuentran Spotlight, Raycast y Alfred entre los archivos de uno: a medias, sin tildes y por quien lo firma.
    #[test]
    fn las_obras_se_encuentran_a_medias_sin_tildes_y_por_su_autor() {
        let archivos = [
            "Pride and Prejudice — Jane Austen.epub",
            "Les Misérables — Victor Hugo.epub",
            "Le tour du monde en quatre-vingts jours — Jules Verne.epub",
            "The Great Train Robbery (1903).mkv",
            "The Time Machine — H. G. Wells.epub",
            "A Christmas Carol — Charles Dickens.epub",
            "Dracula — Bram Stoker.epub",
            "A Trip to the Moon (1902).mp4",
            "Alice's Adventures in Wonderland — Lewis Carroll.epub",
            "Moby-Dick — Herman Melville.epub",
        ];
        let fichas: Vec<Ficha> = archivos
            .iter()
            .zip(1..)
            .map(|(nombre, id)| {
                let ruta = PathBuf::from("/yo").join(nombre);
                let l = Lectura::de(&ruta, false, &["/yo".into()]);
                let e = Elemento {
                    id,
                    ruta,
                    ..Elemento::default()
                };
                Ficha::nueva(e, l)
            })
            .collect();
        for (texto, cual) in [
            ("Pride and Prej", 1),
            ("Pride Prej", 1),
            ("Les Miserables", 2),
            ("Le tour du monde en quatre-vingts jours", 3),
            ("The Great Train Robbery 1903", 4),
            ("The Time Machine H. G. Wells", 5),
            ("A Christmas Carol", 6),
            ("Dracula", 7),
            ("A Trip to the Moon", 8),
            ("Alice Lewis Carroll", 9),
            ("Moby-Dick", 10),
        ] {
            let c = Consulta::leer(texto);
            let salen: Vec<i64> = fichas
                .iter()
                .filter(|f| {
                    c.cumple(&Mirado {
                        f,
                        saber: &Saber::default(),
                        avance: None,
                    })
                })
                .map(|f| f.e.id)
                .collect();
            assert_eq!(salen, [cual], "«{texto}»");
        }
    }

    #[test]
    fn solo_se_ofrece_guardar_lo_que_es_mas_que_un_titulo() {
        assert!(!Consulta::leer("blade runner").con_condiciones());
        assert!(!Consulta::leer("vivo o muerto").con_condiciones());
        assert!(!Consulta::leer("más de 100 mentiras").con_condiciones());
        assert!(Consulta::leer("más de 4 GB").con_condiciones());
        assert!(Consulta::leer("de los 80 sin ver").con_condiciones());
        assert!(Consulta::leer("-raro").con_condiciones());
        assert!(Consulta::leer("a | b").con_condiciones());
    }
}

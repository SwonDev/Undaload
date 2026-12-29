//! Los catálogos de `textos/`, en el formato de gettext: `msgid` es el español tal como está en el código,
//! `msgctxt` su sentido cuando tiene varios, y `#, frase` marca lo que [`crate::frase`] puede reconocer.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::Idioma;
use crate::frases::Plantilla;

/// Una entrada de un `.po`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entrada {
    pub sentido: String,
    pub espanol: String,
    pub traducido: String,
    pub es_frase: bool,
}

pub(crate) struct Catalogo {
    /// Por español y sentido: la clave tal como está escrita y su traducción.
    textos: HashMap<(&'static str, &'static str), (&'static str, &'static str)>,
    /// Las frases sin huecos que pueden llegar ya escritas.
    pub(crate) frases: HashMap<&'static str, &'static str>,
    pub(crate) plantillas: Vec<Plantilla>,
}

impl Catalogo {
    pub(crate) fn leer(po: &str) -> Self {
        let mut suyo = Self {
            textos: HashMap::new(),
            frases: HashMap::new(),
            plantillas: Vec::new(),
        };
        for e in entradas(po) {
            if e.traducido.is_empty() {
                continue;
            }
            // Viven lo que la app: se leen una vez y no se sueltan.
            let espanol: &'static str = e.espanol.leak();
            let traducido: &'static str = e.traducido.leak();
            if e.es_frase {
                // «¿Pauso #2?» llega con el nombre ya puesto: «¿Pauso «Sintel»?».
                if espanol.contains("#{") {
                    let con_nombre = |t: &str| -> &'static str { t.replace("#{", "{").leak() };
                    suyo.plantillas
                        .extend(Plantilla::nueva(con_nombre(espanol), con_nombre(traducido)));
                }
                match Plantilla::nueva(espanol, traducido) {
                    Some(plantilla) => suyo.plantillas.push(plantilla),
                    None => {
                        suyo.frases.insert(espanol, traducido);
                    }
                }
            }
            suyo.textos
                .insert((espanol, e.sentido.leak()), (espanol, traducido));
        }
        // La que más dice, primero: «No se pudo abrir {x}: {y}» antes que «No se pudo abrir {x}».
        suyo.plantillas
            .sort_by_key(|p| std::cmp::Reverse(p.letras()));
        suyo
    }

    /// La clave tal como está en el código, si la hay.
    pub(crate) fn clave(&self, espanol: &str) -> Option<&'static str> {
        let clave: (&str, &str) = (espanol, "");
        self.textos.get(&clave).map(|(suya, _)| *suya)
    }

    /// ¿Es un texto suyo, en español o traducido?
    pub(crate) fn lo_dice(&self, texto: &str) -> bool {
        self.clave(texto).is_some() || self.textos.values().any(|(_, suya)| *suya == texto)
    }

    /// Con su sentido o, si no se ha traducido aparte, sin él.
    pub(crate) fn buscar(&self, espanol: &str, sentido: &str) -> Option<&'static str> {
        // Las claves son de siempre y lo que se busca no: se comparan por lo que dicen.
        let en = |sentido: &str| {
            let clave: (&str, &str) = (espanol, sentido);
            self.textos.get(&clave).map(|(_, suya)| *suya)
        };
        en(sentido).or_else(|| if sentido.is_empty() { None } else { en("") })
    }
}

impl Catalogo {
    /// Lo traducido con un sentido, de lo más largo a lo más corto: lo que va dentro de otra cosa, después.
    pub(crate) fn del_sentido(&self, sentido: &str) -> Vec<(&'static str, &'static str)> {
        let suyos = self.textos.iter().filter(|((_, suyo), _)| *suyo == sentido);
        let mut suyos: Vec<_> = suyos.map(|(_, par)| *par).collect();
        suyos.sort_by_key(|(clave, _)| (std::cmp::Reverse(clave.len()), *clave));
        suyos
    }
}

/// El de un idioma, que se lee la primera vez que hace falta.
pub(crate) fn de(idioma: Idioma) -> &'static Catalogo {
    static INGLES: LazyLock<Catalogo> =
        LazyLock::new(|| Catalogo::leer(include_str!("../textos/en.po")));
    static CHINO: LazyLock<Catalogo> =
        LazyLock::new(|| Catalogo::leer(include_str!("../textos/zh-Hans.po")));
    match idioma {
        Idioma::Chino => &CHINO,
        _ => &INGLES,
    }
}

/// Las entradas de un `.po`. Lo que no entiende lo salta: los archivos son nuestros y los mira una prueba.
pub(crate) fn entradas(po: &str) -> Vec<Entrada> {
    #[derive(Clone, Copy)]
    enum Campo {
        Sentido,
        Espanol,
        Traducido,
    }
    let mut todas = Vec::new();
    for parrafo in po.replace("\r\n", "\n").split("\n\n") {
        let mut entrada = Entrada::default();
        let mut campo = None;
        for linea in parrafo.lines().map(str::trim) {
            if let Some(marcas) = linea.strip_prefix("#,") {
                entrada.es_frase = marcas.split(',').any(|m| m.trim() == "frase");
                continue;
            }
            if linea.starts_with('#') {
                continue;
            }
            let cita = if let Some(cita) = linea.strip_prefix("msgctxt ") {
                campo = Some(Campo::Sentido);
                cita
            } else if let Some(cita) = linea.strip_prefix("msgid ") {
                campo = Some(Campo::Espanol);
                cita
            } else if let Some(cita) = linea.strip_prefix("msgstr ") {
                campo = Some(Campo::Traducido);
                cita
            } else {
                linea
            };
            let dicho = sin_comillas(cita);
            match campo {
                Some(Campo::Sentido) => entrada.sentido.push_str(&dicho),
                Some(Campo::Espanol) => entrada.espanol.push_str(&dicho),
                Some(Campo::Traducido) => entrada.traducido.push_str(&dicho),
                None => {}
            }
        }
        // La primera, sin `msgid`, es la cabecera.
        if !entrada.espanol.is_empty() {
            todas.push(entrada);
        }
    }
    todas
}

fn sin_comillas(cita: &str) -> String {
    let dentro = cita
        .trim()
        .strip_prefix('"')
        .and_then(|c| c.strip_suffix('"'))
        .unwrap_or_default();
    let mut dicho = String::with_capacity(dentro.len());
    let mut letras = dentro.chars();
    while let Some(c) = letras.next() {
        dicho.push(match c {
            '\\' => match letras.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(otra) => otra,
                None => break,
            },
            otra => otra,
        });
    }
    dicho
}

/// Un trozo de un texto con huecos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trozo<'a> {
    Letra(&'a str),
    /// Con su nombre, o su número si va por orden.
    Hueco(&'a str),
}

/// Los números de los huecos que van por orden. Un texto con más no se lee.
const ORDEN: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub(crate) fn trozos(texto: &str) -> Vec<Trozo<'_>> {
    let mut partes = Vec::new();
    let mut por_orden = ORDEN.into_iter();
    let mut resto = texto;
    while let Some(i) = resto.find(['{', '}']) {
        let doble = resto[i + 1..].starts_with(&resto[i..=i]);
        if doble || resto.as_bytes()[i] == b'}' {
            partes.push(Trozo::Letra(&resto[..=i]));
            resto = &resto[i + 1 + usize::from(doble)..];
            continue;
        }
        let Some(fin) = resto[i..].find('}').map(|n| i + n) else {
            break;
        };
        if i > 0 {
            partes.push(Trozo::Letra(&resto[..i]));
        }
        let nombre = resto[i + 1..fin]
            .split(':')
            .next()
            .unwrap_or_default()
            .trim();
        partes.push(Trozo::Hueco(if nombre.is_empty() {
            por_orden.next().unwrap_or_default()
        } else {
            nombre
        }));
        resto = &resto[fin + 1..];
    }
    if !resto.is_empty() {
        partes.push(Trozo::Letra(resto));
    }
    partes
}

pub(crate) fn con_huecos<'v>(
    texto: &'v str,
    valor: impl Fn(&str) -> Option<Cow<'v, str>>,
) -> String {
    trozos(texto)
        .into_iter()
        .map(|t| match t {
            Trozo::Letra(letra) => Cow::Borrowed(letra),
            Trozo::Hueco(nombre) => valor(nombre).unwrap_or_default(),
        })
        .collect()
}

/// El texto entre marcas y un tercio más largo. Se guarda uno por texto, así que no crece.
pub(crate) fn marcado(espanol: &'static str) -> &'static str {
    static HECHOS: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let largo = espanol.chars().count();
    let marcado = format!("⟦{espanol}{}⟧", "~".repeat(largo.div_ceil(3)));
    let mut hechos = HECHOS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hecho) = hechos.get(marcado.as_str()) {
        return hecho;
    }
    let nuevo: &'static str = marcado.leak();
    hechos.insert(nuevo);
    nuevo
}

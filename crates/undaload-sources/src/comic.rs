//! De qué serie es un cómic y cuál es: su tomo, su número o su capítulo, y si es un anual, un especial o un recopilatorio.
//! «Le Train des lucioles T.4 ch. 16,5 (2021) [fr].cbz» es «Le Train des lucioles», tomo 4, capítulo 16.5.
//!
//! Solo se lee lo que el nombre dice. Un número suelto es el del cómic si va al final del título, detrás de algo que lo
//! nombre: «300.cbz» y «Historia 1999.cbz» se llaman así.

use std::fmt;

use crate::idioma::plegar_acentos;
use crate::publicacion::en_chino;
use crate::rotulo::{self, Trozo};

/// Un número como los de los cómics, con hasta dos decimales: «7», «7.5», «½».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cifra {
    centesimas: u32,
}

impl Cifra {
    /// Uno sin decimales.
    #[must_use]
    pub fn entera(n: u32) -> Self {
        Self {
            centesimas: n.saturating_mul(100),
        }
    }

    /// Lo que va delante de la coma.
    #[must_use]
    pub fn entero(self) -> u32 {
        self.centesimas / 100
    }

    /// Lo que va detrás, en centésimas: 50, de «7.5».
    #[must_use]
    pub fn decimales(self) -> u32 {
        self.centesimas % 100
    }

    /// Con el entero de al menos esas cifras, para que los archivos se ordenen solos: «007.5».
    #[must_use]
    pub fn con_ceros(self, cifras: usize) -> String {
        let entero = format!("{:0cifras$}", self.entero());
        match self.decimales() {
            0 => entero,
            d if d % 10 == 0 => format!("{entero}.{}", d / 10),
            d => format!("{entero}.{d:02}"),
        }
    }

    pub(crate) fn leer(entero: &str, decimales: &str) -> Option<Self> {
        let cifras = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        if entero.len() > 4 || decimales.len() > 2 || !cifras(entero) || !cifras(decimales) {
            return None;
        }
        if entero.is_empty() && decimales.is_empty() {
            return None;
        }
        let entero: u32 = if entero.is_empty() {
            0
        } else {
            entero.parse().ok()?
        };
        let centesimas = format!("{decimales:0<2}").parse::<u32>().ok()?;
        Some(Self {
            centesimas: entero * 100 + centesimas,
        })
    }
}

impl fmt::Display for Cifra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.con_ceros(1))
    }
}

/// Los números o los capítulos que trae.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numero {
    pub desde: Cifra,
    /// Igual que el primero si es uno solo.
    pub hasta: Cifra,
    /// La de una portada o una mitad distinta: «2A».
    pub letra: Option<char>,
}

impl Numero {
    fn uno(cifra: Cifra) -> Self {
        Self {
            desde: cifra,
            hasta: cifra,
            letra: None,
        }
    }

    /// «007.5», «001-006», «02A».
    #[must_use]
    pub fn con_ceros(self, cifras: usize) -> String {
        let mut dicho = self.desde.con_ceros(cifras);
        if self.hasta > self.desde {
            dicho.push('-');
            dicho.push_str(&self.hasta.con_ceros(cifras));
        }
        dicho.extend(self.letra);
        dicho
    }
}

/// Lo que se publica de una serie fuera de su numeración.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Clase {
    /// El de cada año.
    Anual,
    /// Un especial, o una historia que empieza y acaba en él.
    Especial,
    /// Varios juntos: un omnibus, un integral, un TPB.
    Recopilatorio,
}

/// Lo que dice el nombre de un cómic.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comic {
    /// La serie, como se escribe. Vacía si el nombre solo lleva los números.
    pub serie: String,
    pub tomo: Option<Cifra>,
    pub numero: Option<Numero>,
    /// Qué es, si no es uno de los numerados, y con qué palabra lo dice: «Annual», «総集編».
    pub especial: Option<(Clase, String)>,
    /// El de ese ejemplar: de «(2012) 09 (2019)», el segundo.
    pub año: Option<u16>,
}

impl Comic {
    /// Cuál es de los de su serie: «#38», «T4 #21», «T2», «Annual #1». Nada si no lo dice.
    #[must_use]
    pub fn parte(&self) -> Option<String> {
        self.dicha(1, "T")
    }

    /// Lo mismo, como se escribe en un archivo para que se ordene solo y se vuelva a leer igual: «v04 #021».
    #[must_use]
    pub fn parte_de_archivo(&self) -> Option<String> {
        self.dicha(2, "v")
    }

    fn dicha(&self, cifras: usize, tomo: &str) -> Option<String> {
        let especial = self.especial.as_ref().map(|(_, dicho)| dicho.clone());
        let tomo = self.tomo.map(|t| format!("{tomo}{}", t.con_ceros(cifras)));
        let numero = self.numero.map(|n| format!("#{}", n.con_ceros(cifras)));
        let partes: Vec<String> = [especial, tomo, numero].into_iter().flatten().collect();
        (!partes.is_empty()).then(|| partes.join(" "))
    }

    /// Su número o, si solo dice el tomo, ese.
    #[must_use]
    pub fn cual(&self) -> Option<Cifra> {
        self.numero.map(|n| n.desde).or(self.tomo)
    }
}

/// Lo que cuenta una marca.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Marca {
    Tomo,
    Numero,
}

/// Las que van sueltas, con su número detrás.
const DE_TOMO: [&str; 10] = [
    "v", "vol", "vols", "volume", "volumen", "volumes", "tomo", "tomos", "tome", "band",
];
const DE_NUMERO: [&str; 24] = [
    "nº",
    "no",
    "nos",
    "num",
    "numero",
    "numeros",
    "number",
    "issue",
    "issues",
    "c",
    "ch",
    "chap",
    "chapter",
    "chapters",
    "chapitre",
    "cap",
    "caps",
    "capitulo",
    "capitulos",
    "ep",
    "episodio",
    "episode",
    "episodes",
    "kapitel",
];

const ANUAL: [&str; 4] = ["annual", "anual", "annuel", "almanaque"];
const ESPECIAL: [&str; 9] = [
    "special",
    "especial",
    "oneshot",
    "extra",
    "番外",
    "番外篇",
    "番外編",
    "特別編",
    "外伝",
];
const RECOPILATORIO: [&str; 14] = [
    "omnibus",
    "integral",
    "integrale",
    "compendium",
    "tpb",
    "hc",
    "collected",
    "recopilatorio",
    "recopilacion",
    "総集編",
    "合集",
    "合本",
    "单行本",
    "単行本",
];

/// Lo que puede ir suelto detrás del número sin ser de su título.
const DE_DETRAS: [&str; 14] = [
    "es", "en", "fr", "it", "de", "pt", "ja", "digital", "cbz", "cbr", "scan", "hd", "color",
    "final",
];

struct Palabra<'a> {
    /// Como se escribe.
    texto: &'a str,
    llana: String,
    /// Lo que la separa de la anterior.
    antes: &'a str,
    /// Dónde acaba.
    fin: usize,
}

/// Lee el nombre de un cómic, con su extensión o sin ella.
#[must_use]
pub fn leer(nombre: &str) -> Comic {
    let nombre = crate::texto::al_derecho(nombre);
    let nombre = en_claro(sin_extension(nombre.trim()));
    // Lo de fuera es el título y sus números; lo de dentro, el año, quién lo publica y quién lo escaneó.
    let (mut fuera, mut dentro) = (String::new(), Vec::new());
    for trozo in rotulo::partir(&nombre) {
        match trozo {
            Trozo::Suelto(t) => fuera.push_str(t),
            Trozo::Corchetes(t) | Trozo::Parentesis(t) => {
                let de_corchetes = matches!(trozo, Trozo::Corchetes(_));
                dentro.push((t, de_corchetes, fuera.trim().is_empty()));
                fuera.push_str(HUECO);
            }
        }
    }
    let p = palabras(&fuera);
    let mut c = Comic {
        año: dentro.iter().rev().find_map(|(t, ..)| el_año(t)),
        ..Comic::default()
    };
    // Dónde acaba la serie y desde dónde puede ir el número sin marca: el primero nunca, que sería el nombre.
    let (mut corte, mut desde) = (p.len(), 1);
    let mut i = 0;
    while i < p.len() {
        let Some((marca, numero, detras)) = marcado(&p, i) else {
            i += 1;
            continue;
        };
        match marca {
            Marca::Tomo if c.tomo.is_none() => c.tomo = Some(numero.desde),
            Marca::Numero if c.numero.is_none() => c.numero = Some(numero),
            _ => {}
        }
        // «TPB1» y «HC 2» dicen las dos cosas.
        if matches!(p[i].llana.get(..2), Some("tp" | "hc")) {
            let dicho = p[i].texto.trim_end_matches(|c: char| c.is_ascii_digit());
            c.especial = Some((Clase::Recopilatorio, dicho.to_owned()));
        }
        corte = corte.min(i);
        i = detras;
        desde = detras;
    }
    if c.numero.is_none()
        && let Some((donde, numero)) = suelto(&p, desde)
    {
        c.numero = Some(numero);
        corte = corte.min(donde);
    }
    // «Marea Annual 2025 #1»: el año va con él.
    let mut fin = corte;
    let con_año = fin > 1 && el_año(p[fin - 1].texto).is_some();
    if con_año && de_que_clase(&p, fin - 2).is_some() {
        c.año = c.año.or_else(|| el_año(p[fin - 1].texto));
        fin -= 1;
    }
    while fin > 1
        && let Some((clase, cuantas)) = de_que_clase(&p, fin - 1)
        && fin > cuantas
    {
        fin -= cuantas;
        let hasta = p[fin + cuantas - 1].fin;
        let desde = p[fin].fin - p[fin].texto.len();
        c.especial = Some((clase, fuera[desde..hasta].to_owned()));
    }
    for (t, de_corchetes, delante) in dentro {
        let suyas = palabras(t);
        if c.especial.is_none()
            && let Some((clase, cuantas)) = suyas
                .len()
                .checked_sub(1)
                .and_then(|ultima| de_que_clase(&suyas, ultima))
            && cuantas == suyas.len()
        {
            c.especial = Some((clase, t.trim().to_owned()));
        }
        // «Saga [03]»: el número también puede ir entre corchetes, detrás del nombre.
        if c.numero.is_none() && c.tomo.is_none() && !delante {
            c.numero = match marcado(&suyas, 0) {
                Some((Marca::Numero, n, _)) => Some(n),
                // «[v2]» es la segunda vez que se escanea.
                Some((Marca::Tomo, n, _)) if suyas[0].llana != "v" => {
                    c.tomo = Some(n.desde);
                    None
                }
                _ if de_corchetes && suyas.len() == 1 && suyas[0].texto.len() < 4 => {
                    Cifra::leer(suyas[0].texto, "").map(Numero::uno)
                }
                _ => None,
            };
        }
    }
    let serie = fin
        .checked_sub(1)
        .and_then(|ultima| p.get(ultima))
        .map_or("", |ultima| &fuera[..ultima.fin]);
    c.serie = serie
        .split(HUECO)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches([' ', '-', '–', '—', ',', ':', '.', '#'])
        .to_owned();
    c
}

/// Lo que queda en el sitio de unos corchetes o de un paréntesis.
const HUECO: &str = " \u{1} ";

fn sin_extension(nombre: &str) -> &str {
    const ACABAN: [&str; 10] = [
        "cbz", "cbr", "cb7", "cbt", "zip", "rar", "7z", "pdf", "epub", "tar",
    ];
    nombre
        .rsplit_once('.')
        .filter(|(_, e)| ACABAN.contains(&e.to_ascii_lowercase().as_str()))
        .map_or(nombre, |(antes, _)| antes)
}

/// Con los espacios puestos y las marcas de otras letras dichas como las de aquí: «第3巻 第10話» es «vol 3 ch 10».
fn en_claro(nombre: &str) -> String {
    let nombre = nombre.replace('_', " ").replace('＃', "#");
    // «Cuadernos.de.Marea.nº.4»: sin espacios, los hacen los puntos.
    let nombre = if nombre.trim().contains(' ') {
        nombre
    } else {
        nombre.replace('.', " ")
    };
    let mut salida = String::with_capacity(nombre.len());
    let mut resto = nombre.as_str();
    while let Some(c) = resto.chars().next() {
        let detras = &resto[c.len_utf8()..];
        let contada = if c == '第' {
            de_oriente(detras)
        } else if c.is_ascii_digit() && !salida.ends_with(|c: char| c.is_ascii_digit()) {
            de_oriente(resto)
        } else {
            None
        };
        if let Some((marca, n, sigue)) = contada {
            let marca = if marca == Marca::Tomo { "vol" } else { "ch" };
            salida.push_str(&format!(" {marca} {n} "));
            resto = sigue;
        } else {
            salida.push(c);
            resto = detras;
        }
    }
    salida
}

/// «3巻», «十話», «7.5话»: qué cuenta, cuántos y lo que va detrás.
fn de_oriente(texto: &str) -> Option<(Marca, String, &str)> {
    // Lo que más ocupa es «二十三» o «1999.5»: más allá no hay que buscar, que un título de fuera puede ser larguísimo.
    const LARGO: usize = 7;
    let (fin, _) = texto
        .char_indices()
        .take(LARGO)
        .find(|(_, c)| matches!(c, '巻' | '卷' | '册' | '冊' | '話' | '话' | '回' | '章'))?;
    let marca = texto[fin..].chars().next()?;
    let sigue = &texto[fin + marca.len_utf8()..];
    let numero = &texto[..fin];
    let con_punto = numero.split_once('.').unwrap_or((numero, ""));
    let n = Cifra::leer(con_punto.0, con_punto.1)
        .map(|n| n.to_string())
        .or_else(|| en_chino(numero).map(|n| n.to_string()))?;
    let cuenta = if matches!(marca, '巻' | '卷' | '册' | '冊') {
        Marca::Tomo
    } else {
        Marca::Numero
    };
    Some((cuenta, n, sigue))
}

fn palabras(texto: &str) -> Vec<Palabra<'_>> {
    let mut palabras = Vec::new();
    let mut hecho = 0;
    // El apóstrofo no separa: «L’Horloge».
    let es_letra = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’');
    let mut resto = texto;
    while let Some(i) = resto.find(es_letra) {
        let desde = texto.len() - resto.len() + i;
        let largo = texto[desde..]
            .find(|c| !es_letra(c))
            .unwrap_or(texto.len() - desde);
        let fin = desde + largo;
        palabras.push(Palabra {
            texto: &texto[desde..fin],
            llana: plegar_acentos(&texto[desde..fin]),
            antes: &texto[hecho..desde],
            fin,
        });
        hecho = fin;
        resto = &texto[fin..];
    }
    palabras
}

/// El último año que dice: «2024», «Oct 2024», «2009-».
fn el_año(texto: &str) -> Option<u16> {
    texto
        .split(|c: char| !c.is_ascii_alphanumeric())
        .rev()
        .filter(|t| t.len() == 4)
        .find_map(|t| t.parse().ok().filter(|a| (1900..2100).contains(a)))
}

/// El número que empieza en la palabra `i`, con sus decimales, su letra o el otro extremo, y qué palabra va detrás.
/// `pegado` es lo que va delante de las cifras en la misma palabra: la «v» de «v04».
fn numero_en(p: &[Palabra<'_>], i: usize, pegado: usize) -> Option<(Numero, usize)> {
    let palabra = p.get(i)?;
    let texto = palabra.texto.get(pegado..)?;
    let corte = texto
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(texto.len());
    let (cifras, cola) = texto.split_at(corte);
    let media = match cola {
        "½" => Some("5"),
        "¼" => Some("25"),
        "¾" => Some("75"),
        _ => None,
    };
    if let Some(media) = media {
        return Cifra::leer(cifras, media).map(|n| (Numero::uno(n), i + 1));
    }
    // «#.5».
    if cola.is_empty() && pegado == 0 && palabra.antes.ends_with("#.") {
        return Cifra::leer("", cifras).map(|n| (Numero::uno(n), i + 1));
    }
    if cifras.is_empty() {
        return None;
    }
    let mut letras = cola.chars();
    let letra = letras.next().filter(char::is_ascii_alphabetic);
    if !cola.is_empty() && (letra.is_none() || letras.next().is_some()) {
        return None;
    }
    if letra.is_some() {
        let desde = Cifra::leer(cifras, "")?;
        let letra = letra.map(|l| l.to_ascii_uppercase());
        return Some((
            Numero {
                desde,
                hasta: desde,
                letra,
            },
            i + 1,
        ));
    }
    let solo_cifras = |j: usize| {
        p.get(j)
            .filter(|x| x.texto.bytes().all(|b| b.is_ascii_digit()))
    };
    let con_decimales = |cifras: &str, j: usize| {
        let decimales =
            solo_cifras(j).filter(|x| matches!(x.antes, "." | ",") && x.texto.len() < 3);
        match decimales {
            Some(d) => Some((Cifra::leer(cifras, d.texto)?, j + 1)),
            None => Some((Cifra::leer(cifras, "")?, j)),
        }
    };
    let (desde, detras) = con_decimales(cifras, i + 1)?;
    // «1-4», «c001-c006»: pegados, son un tramo.
    let otro = p.get(detras).filter(|x| matches!(x.antes, "-" | "–" | "~"));
    let otro = otro.and_then(|x| {
        let cifras = x
            .texto
            .trim_start_matches(|c: char| c.is_ascii_alphabetic());
        con_decimales(cifras, detras + 1).filter(|(hasta, _)| *hasta > desde)
    });
    let (hasta, detras) = otro.unwrap_or((desde, detras));
    Some((
        Numero {
            desde,
            hasta,
            letra: None,
        },
        detras,
    ))
}

/// Lo que cuenta la palabra `i`, si es una marca con su número: «#5», «v04», «Tomo 3», «T.2», «ch 7.5».
fn marcado(p: &[Palabra<'_>], i: usize) -> Option<(Marca, Numero, usize)> {
    let palabra = &p[i];
    if palabra.antes.trim_end().ends_with('#') || palabra.antes.ends_with("#.") {
        let (n, detras) = numero_en(p, i, 0)?;
        return Some((Marca::Numero, n, detras));
    }
    let letras = palabra
        .texto
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(palabra.texto.len());
    let nombre = plegar_acentos(&palabra.texto[..letras]);
    // La «T» de tomo va en mayúscula, pegada o con su punto: «T3», «T.3».
    let de_tomo = DE_TOMO.contains(&nombre.as_str())
        || matches!(nombre.as_str(), "tpb" | "hc")
        || nombre == "t" && palabra.texto.starts_with('T');
    let marca = if de_tomo {
        Marca::Tomo
    } else if DE_NUMERO.contains(&nombre.as_str()) || matches!(nombre.as_str(), "n" | "n°") {
        Marca::Numero
    } else {
        return None;
    };
    if letras < palabra.texto.len() {
        // Pegada a su número. Al principio puede ser el nombre: «V8».
        let (n, detras) = numero_en(p, i, letras).filter(|_| i > 0 || nombre.len() > 1)?;
        return Some((marca, n, detras));
    }
    let siguiente = p.get(i + 1)?;
    // Con una sola letra hace falta su punto: «no 3» es un número, y «Faro N 3», quizá no.
    let con_punto = siguiente.antes.trim_end().ends_with(['.', '°', 'º']);
    let vale = match nombre.as_str() {
        "t" | "n" | "v" | "c" => con_punto,
        _ => siguiente
            .antes
            .chars()
            .all(|c| matches!(c, ' ' | '.' | '°' | ':' | '#')),
    };
    let (n, detras) = numero_en(p, i + 1, 0).filter(|_| vale)?;
    Some((marca, n, detras))
}

/// El número sin marca: el último del título, o el que tiene detrás su nombre, «Ultimate Spiderman 01 - Duende 1 y 2». Con
/// el tomo ya dicho, el que va detrás de él.
fn suelto(p: &[Palabra<'_>], desde: usize) -> Option<(usize, Numero)> {
    let candidato = |i: usize| {
        // El 5 de «006.5» no es otro número.
        let de_otro = matches!(p[i].antes, "." | ",")
            && p[i - 1].texto.ends_with(|c: char| c.is_ascii_digit());
        let (n, detras) = numero_en(p, i, 0).filter(|_| !de_otro)?;
        // Un año no es un número, y una letra pegada, sin marca, es de un nombre: «Área 51B».
        let vale = el_año(p[i].texto).is_none() && n.letra.is_none();
        let acaba = p.get(detras).is_none_or(|sigue| {
            sigue.antes.contains(HUECO.trim())
                || sigue.antes.contains(" - ")
                || matches!(sigue.llana.as_str(), "of" | "de")
                    && p.get(detras + 1)
                        .is_some_and(|x| numero_en(p, detras + 1, 0).is_some() && x.antes == " ")
                || p[detras..]
                    .iter()
                    .all(|x| DE_DETRAS.contains(&x.llana.as_str()))
        });
        (vale && (acaba || p[i].texto.starts_with('0'))).then_some((i, n))
    };
    let con_nombre = (desde..p.len()).find_map(|i| {
        let (i, n) = candidato(i)?;
        let sigue = p.get(i + 1)?;
        let letras = |x: &Palabra<'_>| x.texto.chars().filter(|c| c.is_alphabetic()).count() > 2;
        (sigue.antes.contains(" - ") && p[i + 1..].iter().any(letras)).then_some((i, n))
    });
    con_nombre.or_else(|| (desde..p.len()).rev().find_map(candidato))
}

/// Si la palabra `ultima` acaba de decir que es un anual, un especial o un recopilatorio, y cuántas palabras lo dicen.
fn de_que_clase(p: &[Palabra<'_>], ultima: usize) -> Option<(Clase, usize)> {
    let esta = p.get(ultima)?.llana.as_str();
    let anterior = ultima.checked_sub(1).map_or("", |i| p[i].llana.as_str());
    match (anterior, esta) {
        ("one", "shot") | ("hors", "serie") => Some((Clase::Especial, 2)),
        ("trade", "paperback") | ("hard", "cover") => Some((Clase::Recopilatorio, 2)),
        (_, "特别章") => Some((Clase::Especial, 1)),
        _ if ANUAL.contains(&esta) => Some((Clase::Anual, 1)),
        _ if ESPECIAL.contains(&esta) => Some((Clase::Especial, 1)),
        _ if RECOPILATORIO.contains(&esta) => Some((Clase::Recopilatorio, 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «Serie | parte | año», con lo que haya.
    fn dice(nombre: &str) -> String {
        let c = leer(nombre);
        let parte = c.parte().unwrap_or_default();
        let año = c.año.map(|a| a.to_string()).unwrap_or_default();
        format!("{} | {parte} | {año}", c.serie)
    }

    #[test]
    fn el_tomo_y_el_numero_van_cada_uno_por_su_lado() {
        for (nombre, es) in [
            (
                "Niebla de Cal v1 #001 (2024).cbz",
                "Niebla de Cal | T1 #1 | 2024",
            ),
            (
                "Marea Tomo 3 Número 12 (2025) [es].cbz",
                "Marea | T3 #12 | 2025",
            ),
            (
                "Les Veilleurs d’Opale T.2 no 3 (2023) [fr].cbz",
                "Les Veilleurs d’Opale | T2 #3 | 2023",
            ),
            ("Faro de Noche Vol12 ch76.cbz", "Faro de Noche | T12 #76 | "),
            (
                "Faro_de_Noche_v01_ch01_[Grupo]_v1.1.zip",
                "Faro de Noche | T1 #1 | ",
            ),
            ("Faro - v6 - 11 - (2021).cbr", "Faro | T6 #11 | 2021"),
            ("Faro CC v02.cbz", "Faro CC | T2 | "),
            ("Vol. 00 Ch. 000.cbz", " | T0 #0 | "),
        ] {
            assert_eq!(dice(nombre), es, "{nombre}");
        }
    }

    #[test]
    fn hay_medios_numeros_tramos_y_portadas() {
        for (nombre, es) in [
            (
                "Faro Norte - Otro Día 006.5 (2019) (Digital).cbz",
                "Faro Norte - Otro Día | #6.5 | 2019",
            ),
            (
                "Le Train des lucioles T.4 ch. 16,5 (2021) [fr].cbz",
                "Le Train des lucioles | T4 #16.5 | 2021",
            ),
            (
                "Jardín de Humo #.5 (2023).cbz",
                "Jardín de Humo | #0.5 | 2023",
            ),
            (
                "Cuaderno de los Vientos #1½ (2020).cbz",
                "Cuaderno de los Vientos | #1.5 | 2020",
            ),
            (
                "Mecánica Lunar #2A (2022).cbz",
                "Mecánica Lunar | #2A | 2022",
            ),
            (
                "El Mapa de los Gatos c001-006 (2023).cbz",
                "El Mapa de los Gatos | #1-6 | 2023",
            ),
        ] {
            assert_eq!(dice(nombre), es, "{nombre}");
        }
        // Se ordenan como números: el 7.5 va entre el 7 y el 8, y el 10, detrás.
        let cual = |n: &str| leer(n).cual().expect("lo dice");
        assert!(cual("Faro 7.cbz") < cual("Faro 7.5.cbz"));
        assert!(cual("Faro 7.5.cbz") < cual("Faro 8.cbz"));
        assert!(cual("Faro 9.cbz") < cual("Faro 10.cbz"));
    }

    #[test]
    fn un_anual_un_especial_o_un_recopilatorio_no_son_un_numero_mas() {
        for (nombre, es) in [
            (
                "The Lantern Cartographers Annual v2 #1 (2025).cbz",
                "The Lantern Cartographers | Annual T2 #1 | 2025",
            ),
            (
                "Faro de Sal Annual 2025 #01.cbz",
                "Faro de Sal | Annual #1 | 2025",
            ),
            (
                "Marea de Vidrio Special (2020).cbz",
                "Marea de Vidrio | Special | 2020",
            ),
            (
                "The Clockwork Heron One-Shot (2021).cbz",
                "The Clockwork Heron | One-Shot | 2021",
            ),
            (
                "The Orchard Below Omnibus Vol. 1 (2024).cbz",
                "The Orchard Below | Omnibus T1 | 2024",
            ),
            (
                "Cartas del Invierno TPB1 (2019).cbz",
                "Cartas del Invierno | TPB T1 | 2019",
            ),
            (
                "North Window Collected Issues 1-4 (2023).cbz",
                "North Window | Collected #1-4 | 2023",
            ),
            (
                "夜汽車の図書館 総集編 第1巻 (2024) [ja].cbz",
                "夜汽車の図書館 | 総集編 T1 | 2024",
            ),
        ] {
            assert_eq!(dice(nombre), es, "{nombre}");
        }
        // Al principio es el nombre.
        assert_eq!(
            dice("Special Agent Marea 3.cbz"),
            "Special Agent Marea | #3 | "
        );
    }

    #[test]
    fn se_cuenta_tambien_en_japones_y_en_chino() {
        for (nombre, es) in [
            (
                "蒼灯の旅 第01巻 第003話 (2025) [ja].cbz",
                "蒼灯の旅 | T1 #3 | 2025",
            ),
            (
                "山影邮局 第三卷 第十话 (2024).cbz",
                "山影邮局 | T3 #10 | 2024",
            ),
            ("云海钟楼 第2卷 第7.5话.cbz", "云海钟楼 | T2 #7.5 | "),
            ("七つの灯 第7話 (2024).cbz", "七つの灯 | #7 | 2024"),
        ] {
            assert_eq!(dice(nombre), es, "{nombre}");
        }
    }

    #[test]
    fn un_numero_del_nombre_se_queda_en_el() {
        for (nombre, es) in [
            ("300.cbz", "300 |  | "),
            ("Historia 1999.cbz", "Historia 1999 |  | "),
            ("Los 4 de Marea.cbz", "Los 4 de Marea |  | "),
            ("Año 2099 #3.cbz", "Año 2099 | #3 | "),
            ("Ronin 47 05.cbz", "Ronin 47 | #5 | "),
            ("Manga 100 v02.cbz", "Manga 100 | T2 | "),
            (
                "La Rueda del Musgo (2012) 09 (2019).cbz",
                "La Rueda del Musgo | #9 | 2019",
            ),
            ("Faros 01 - Duende 1 y 2.cbz", "Faros | #1 | "),
            ("Saga [03] [Norma][CRG].cbr", "Saga | #3 | "),
            (
                "[Grupo] Cuadernos de Marea v04 [1080p].cbz",
                "Cuadernos de Marea | T4 | ",
            ),
            ("Cuadernos.de.Marea.nº.4.cbt", "Cuadernos de Marea | #4 | "),
            ("PC_ep_38_es.cbz", "PC | #38 | "),
        ] {
            assert_eq!(dice(nombre), es, "{nombre}");
        }
    }

    #[test]
    fn lo_que_se_escribe_en_un_archivo_se_vuelve_a_leer_igual() {
        for nombre in [
            "Marea v4 #7.5.cbz",
            "Marea Annual #1.cbz",
            "Marea c001-006.cbz",
            "Marea #2A.cbz",
            "Marea Tomo 3.cbz",
            "Marea Omnibus Vol. 1.cbz",
        ] {
            let c = leer(nombre);
            let escrito = format!("{} {}.cbz", c.serie, c.parte_de_archivo().expect("la dice"));
            assert_eq!(leer(&escrito), c, "{nombre}: {escrito}");
        }
    }

    /// Un título de fuera puede traer cualquier cosa.
    #[test]
    fn lo_raro_no_rompe_nada() {
        for nombre in [
            "",
            ".cbz",
            "#",
            "#.cbz",
            "第巻.cbz",
            "((((",
            "v",
            "½",
            "1.2.3.4.5",
            "＃９９９９９９",
        ] {
            let _ = leer(nombre);
        }
        let _ = leer(&"第1".repeat(20_000));
        let _ = leer(&"(1) ".repeat(20_000));
    }
}

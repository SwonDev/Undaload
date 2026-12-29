//! HTML y XHTML, y cualquier XML que se lea seguido. Aguanta lo mal cerrado, no ejecuta nada y no pide
//! nada: de una dirección solo queda su texto.

use std::borrow::Cow;
use std::ops::Range;

use crate::css::{Hojas, Regla};
use crate::entidades;
use crate::formula::{self, Trozo};
use crate::modelo::{Alinea, Clase, Medio, estilo};
use crate::obra::Obra;

/// Etiquetas abiertas a la vez. Las de más adentro cuentan como si no estuvieran.
const MAX_HONDO: usize = 256;

/// Un trozo de un marcado.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pieza<'a> {
    Abre {
        nombre: Cow<'a, str>,
        atributos: &'a str,
        sola: bool,
    },
    Cierra(Cow<'a, str>),
    /// Texto con sus entidades sin traducir.
    Letras(&'a str),
    /// Texto que no lleva entidades: el de un CDATA.
    Tal(&'a str),
}

/// Recorre un marcado sin guardar nada.
pub(crate) struct Piezas<'a> {
    resto: &'a str,
    /// Dentro de `script` y `style` no hay etiquetas hasta que se cierran.
    mudo: Option<&'static str>,
}

impl<'a> Piezas<'a> {
    pub(crate) fn de(marcado: &'a str) -> Self {
        Self {
            resto: marcado,
            mudo: None,
        }
    }

    /// Lo que falta por leer.
    pub(crate) fn resto(&self) -> &'a str {
        self.resto
    }
}

/// El nombre sin su prefijo y en minúsculas: «svg:image» es «image».
fn sin_prefijo(nombre: &str) -> Cow<'_, str> {
    let nombre = nombre.rsplit(':').next().unwrap_or(nombre);
    if nombre.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(nombre.to_ascii_lowercase())
    } else {
        Cow::Borrowed(nombre)
    }
}

/// Lo que sigue a un DOCTYPE con declaraciones entre corchetes, que llevan sus propios «>». Nada si no las lleva.
fn tras_las_declaraciones(dentro: &str) -> Option<&str> {
    let suyo = dentro.get(..8)?.eq_ignore_ascii_case("!doctype");
    let abre = dentro
        .find(['[', '>'])
        .filter(|i| suyo && dentro[*i..].starts_with('['))?;
    dentro[abre..]
        .match_indices(']')
        .find_map(|(i, _)| dentro[abre + i + 1..].trim_start().strip_prefix('>'))
}

impl<'a> Iterator for Piezas<'a> {
    type Item = Pieza<'a>;

    fn next(&mut self) -> Option<Pieza<'a>> {
        loop {
            if let Some(cual) = self.mudo.take() {
                let fin = self
                    .resto
                    .match_indices("</")
                    .find(|(i, _)| {
                        self.resto
                            .get(i + 2..i + 2 + cual.len())
                            .is_some_and(|n| n.eq_ignore_ascii_case(cual))
                    })
                    .map_or(self.resto.len(), |(i, _)| i);
                self.resto = &self.resto[fin..];
            }
            if self.resto.is_empty() {
                return None;
            }
            let Some(dentro) = self.resto.strip_prefix('<') else {
                let fin = self.resto.find('<').unwrap_or(self.resto.len());
                let (letras, resto) = self.resto.split_at(fin);
                self.resto = resto;
                return Some(Pieza::Letras(letras));
            };
            let hasta =
                |r: &'a str, marca: &str| r.find(marca).map_or("", |f| &r[f + marca.len()..]);
            if let Some(r) = dentro.strip_prefix("!--") {
                self.resto = hasta(r, "-->");
                continue;
            }
            if let Some(r) = dentro.strip_prefix("![CDATA[") {
                let fin = r.find("]]>").unwrap_or(r.len());
                self.resto = r.get(fin + 3..).unwrap_or("");
                return Some(Pieza::Tal(&r[..fin]));
            }
            if dentro.starts_with(['!', '?']) {
                self.resto = tras_las_declaraciones(dentro).unwrap_or_else(|| hasta(dentro, ">"));
                continue;
            }
            let empieza = dentro.strip_prefix('/').unwrap_or(dentro);
            if !empieza.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // Un «<» suelto es una letra más.
                self.resto = dentro;
                return Some(Pieza::Tal("<"));
            }
            let fin = fin_de_etiqueta(dentro);
            let cuerpo = &dentro[..fin];
            self.resto = dentro.get(fin + 1..).unwrap_or("");
            if let Some(nombre) = cuerpo.strip_prefix('/') {
                return Some(Pieza::Cierra(sin_prefijo(nombre.trim())));
            }
            let sola = cuerpo.ends_with('/');
            let cuerpo = cuerpo.trim_end_matches('/');
            let corte = cuerpo
                .find(|c: char| c.is_ascii_whitespace() || c == '/')
                .unwrap_or(cuerpo.len());
            let nombre = sin_prefijo(&cuerpo[..corte]);
            // «style:style» y «w:style» son de Office y llevan etiquetas dentro.
            if !sola && !cuerpo[..corte].contains(':') {
                self.mudo = ["script", "style"].into_iter().find(|m| *m == nombre);
            }
            return Some(Pieza::Abre {
                nombre,
                atributos: &cuerpo[corte..],
                sola,
            });
        }
    }
}

/// Dónde acaba una etiqueta, sin contar los «>» que van entre comillas.
fn fin_de_etiqueta(dentro: &str) -> usize {
    let mut comilla = None;
    for (i, b) in dentro.bytes().enumerate() {
        match (comilla, b) {
            (None, b'>') => return i,
            (None, b'"' | b'\'') => comilla = Some(b),
            (Some(c), b) if c == b => comilla = None,
            // Una comilla sin cerrar no se come el resto del libro.
            (Some(_), b'<') if i > 8192 => break,
            _ => {}
        }
    }
    dentro.find('>').unwrap_or(dentro.len())
}

/// El valor de un atributo, con o sin su prefijo: «href» también encuentra «xlink:href».
pub(crate) fn atributo(atributos: &str, cual: &str) -> Option<String> {
    let mut resto = atributos;
    loop {
        resto = resto.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if resto.is_empty() {
            return None;
        }
        let fin = resto
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(resto.len());
        let nombre = &resto[..fin];
        resto = resto[fin..].trim_start();
        let mut valor = "";
        if let Some(r) = resto.strip_prefix('=') {
            let r = r.trim_start();
            (valor, resto) = match r.chars().next() {
                Some(c @ ('"' | '\'')) => {
                    let r = &r[1..];
                    let fin = r.find(c).unwrap_or(r.len());
                    (&r[..fin], r.get(fin + 1..).unwrap_or(""))
                }
                _ => r.split_at(r.find(|c: char| c.is_ascii_whitespace()).unwrap_or(r.len())),
            };
        } else if fin == 0 {
            return None;
        }
        let suyo = nombre.eq_ignore_ascii_case(cual)
            || nombre
                .rsplit_once(':')
                .is_some_and(|(_, n)| n.eq_ignore_ascii_case(cual));
        if suyo {
            return Some(entidades::sin(valor));
        }
    }
}

/// A dónde va un enlace. En un MOBI antiguo es un byte del texto.
pub(crate) fn destino(atributos: &str) -> Option<String> {
    atributo(atributos, "href")
        .filter(|d| !d.is_empty())
        .or_else(|| atributo(atributos, "filepos").map(|n| format!("filepos:{n}")))
}

/// Lo que hereda lo que va dentro de una etiqueta.
#[derive(Clone, Debug)]
struct Marco {
    nombre: String,
    como: u8,
    clase: Clase,
    alinea: Alinea,
    oculto: bool,
    tal: bool,
    /// Es un bloque: al cerrarse acaba el párrafo.
    bloque: bool,
    /// De un enlace, dónde empezó, a dónde va y si llama a una nota.
    enlace: Option<(u32, String, bool)>,
}

struct Lista {
    numerada: bool,
    va: u32,
}

const BLOQUES: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "li",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "section",
    "article",
    "aside",
    "header",
    "footer",
    "main",
    "nav",
    "figure",
    "figcaption",
    "pre",
    "address",
    "center",
    "body",
    "caption",
    "details",
    "summary",
    "form",
    "fieldset",
    "hgroup",
];

const OCULTAS: &[&str] = &[
    "head",
    "script",
    "style",
    "title",
    "template",
    "rt",
    "rp",
    "iframe",
    "object",
    "canvas",
    "select",
    "textarea",
    "annotation",
    "annotation-xml",
    "metadata",
    "desc",
];

const SIN_CIERRE: &[&str] = &[
    "br", "hr", "img", "image", "input", "link", "meta", "col", "wbr", "source", "area", "base",
];

/// Lo que hace falta de fuera para leer un marcado.
pub(crate) struct Entorno<'a> {
    pub(crate) hojas: &'a Hojas,
    /// De la dirección de una imagen, cuál es, si se trae.
    pub(crate) imagen: &'a mut dyn FnMut(&str) -> Option<u32>,
    /// Lo mismo de un dibujo escrito dentro de la página: de dónde a dónde va, y lo que mide. Nada, si no se guardan.
    pub(crate) dibujo: Option<Dibujos<'a>>,
    /// Lo mismo que `imagen`, de un vídeo, un sonido o sus subtítulos. Nada, si de ese formato no se sacan.
    pub(crate) medio: Option<Medios<'a>>,
}

/// De una dirección, qué medio es, si se saca.
pub(crate) type Medios<'a> = &'a mut dyn FnMut(&str) -> Option<u32>;
pub(crate) type Dibujos<'a> = &'a mut dyn FnMut(Range<usize>, (u32, u32)) -> u32;

/// Lee un marcado y lo va poniendo en `obra`.
pub(crate) fn leer(marcado: &str, entorno: &mut Entorno<'_>, obra: &mut Obra) {
    let mut pila = vec![Marco {
        nombre: String::new(),
        como: 0,
        clase: Clase::Normal,
        alinea: Alinea::Suya,
        oculto: false,
        tal: false,
        bloque: false,
        enlace: None,
    }];
    let mut listas: Vec<Lista> = Vec::new();
    let mut texto = String::new();
    let mut piezas = Piezas::de(marcado);
    while let Some(pieza) = piezas.next() {
        if obra.lleno {
            break;
        }
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola: false,
            } if nombre == "math" && !pila[pila.len() - 1].oculto => {
                let Some(m) = pila.last() else { break };
                poner_formula(&mut piezas, atributos, m, obra);
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } if nombre == "svg" || nombre == "video" || nombre == "audio" => {
                let oculto = pila[pila.len() - 1].oculto;
                let tras = marcado.len() - piezas.resto().len();
                if nombre != "svg" {
                    if !oculto
                        && let Some(fin) =
                            poner_medio(&nombre, atributos, sola, piezas.resto(), entorno, obra)
                    {
                        piezas = Piezas::de(&marcado[tras + fin..]);
                        continue;
                    }
                } else if !sola
                    && !oculto
                    && let Some(fin) = poner_dibujo(marcado, tras, entorno, obra)
                {
                    piezas = Piezas::de(&marcado[fin..]);
                    continue;
                }
                abrir(
                    &nombre,
                    atributos,
                    sola,
                    &mut pila,
                    &mut listas,
                    entorno,
                    obra,
                );
            }
            Pieza::Letras(crudo) | Pieza::Tal(crudo) => {
                let m = &pila[pila.len() - 1];
                if m.oculto {
                    continue;
                }
                obra.como(m.clase, m.alinea);
                if matches!(pieza, Pieza::Tal(_)) {
                    obra.escribir(crudo, m.como, m.tal);
                } else {
                    texto.clear();
                    entidades::poner(crudo, &mut texto);
                    obra.escribir(&texto, m.como, m.tal);
                }
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => abrir(
                &nombre,
                atributos,
                sola,
                &mut pila,
                &mut listas,
                entorno,
                obra,
            ),
            Pieza::Cierra(nombre) => {
                if nombre == "q" && !pila[pila.len() - 1].oculto {
                    obra.escribir("»", 0, false);
                }
                if let Some(desde) = pila.iter().rposition(|m| m.nombre == *nombre)
                    && desde > 0
                {
                    cerrar_hasta(desde, &mut pila, obra);
                }
                match &*nombre {
                    "ul" | "ol" => {
                        listas.pop();
                    }
                    "table" => obra.cerrar_tabla(),
                    _ => {}
                }
            }
        }
    }
    cerrar_hasta(1, &mut pila, obra);
}

/// Un dibujo escrito dentro de la página, que empieza en la etiqueta que acaba en `tras`. Dice dónde termina, si se ha
/// puesto como imagen: si no, sus letras se leen como las demás.
fn poner_dibujo(
    marcado: &str,
    tras: usize,
    entorno: &mut Entorno<'_>,
    obra: &mut Obra,
) -> Option<usize> {
    /// Más pequeño es un icono, un adorno o una letra dibujada.
    const LADO: u32 = 64;
    const TRAZOS: [&str; 7] = [
        "<path", "<rect", "<circle", "<ellipse", "<line", "<poly", "<text",
    ];
    let dibujo = entorno.dibujo.as_mut()?;
    // En medio de un párrafo o de una tabla lo partiría.
    if obra.en_tabla() || obra.aqui() > 0 {
        return None;
    }
    let desde = marcado[..tras].rfind('<')?;
    let hasta = tras + fin_del_dibujo(&marcado[tras..])?;
    let suyo = &marcado[desde..hasta];
    // El que solo envuelve una foto se lee como la foto.
    if suyo.contains("<image") || suyo.contains("<foreignObject") {
        return None;
    }
    if !TRAZOS.iter().any(|t| suyo.contains(t)) {
        return None;
    }
    let medida = crate::imagen::medida(suyo.as_bytes())?;
    if medida.0 < LADO || medida.1 < LADO {
        return None;
    }
    let cual = dibujo(desde..hasta, medida);
    obra.imagen(cual, crate::modelo::una_linea(&que_dice(suyo)));
    Some(hasta)
}

/// Dónde se cierra un dibujo ya abierto, aunque lleve otros dentro.
fn fin_del_dibujo(dentro: &str) -> Option<usize> {
    const CIERRA: &str = "</svg>";
    let (mut va, mut hondo) = (0, 1);
    loop {
        let cierra = va + dentro[va..].find(CIERRA)?;
        hondo += dentro[va..cierra].matches("<svg").count();
        hondo -= 1;
        va = cierra + CIERRA.len();
        if hondo == 0 {
            return Some(va);
        }
    }
}

/// Lo que dice un dibujo a quien no lo ve: su título o, si no lo tiene, sus letras.
fn que_dice(dibujo: &str) -> String {
    let (mut titulo, mut letras) = (String::new(), String::new());
    let mut en = "";
    for pieza in Piezas::de(dibujo) {
        match pieza {
            Pieza::Abre { nombre, .. } => {
                en = match &*nombre {
                    "title" => "title",
                    "style" | "script" | "desc" | "metadata" => "nada",
                    _ => "",
                };
                letras.push(' ');
            }
            Pieza::Cierra(_) => en = "",
            Pieza::Letras(t) if en == "title" => entidades::poner(t, &mut titulo),
            Pieza::Letras(t) if en.is_empty() => entidades::poner(t, &mut letras),
            _ => {}
        }
    }
    if titulo.trim().is_empty() {
        letras
    } else {
        titulo
    }
}

/// Un vídeo o un sonido. Si va dentro del libro, se pone para verlo u oírlo ahí mismo, y dice dónde acaba: lo que trae para
/// quien no pueda no hace falta. Si no, se lee eso y, si tampoco lo trae, se dice que falta.
fn poner_medio(
    nombre: &str,
    atributos: &str,
    sola: bool,
    resto: &str,
    entorno: &mut Entorno<'_>,
    obra: &mut Obra,
) -> Option<usize> {
    let dicho = |cual| atributo(atributos, cual).unwrap_or_default();
    let de_el = [dicho("aria-label"), dicho("title")];
    let de_el = de_el.into_iter().find(|d| !d.trim().is_empty());
    let foto = (entorno.imagen)(&dicho("poster"));
    let cierra = format!("</{nombre}>");
    let (dentro, fin) = match resto.find(&cierra).filter(|_| !sola) {
        Some(i) => (&resto[..i], i + cierra.len()),
        None => ("", 0),
    };
    let video = nombre == "video";
    let mut subtitulos = Vec::new();
    let mut citas = vec![dicho("src")];
    let mut trae = false;
    for p in Piezas::de(dentro) {
        match p {
            Pieza::Abre {
                nombre, atributos, ..
            } => {
                let cita = atributo(atributos, "src").unwrap_or_default();
                match &*nombre {
                    "source" => citas.push(cita),
                    "track" => {
                        let lengua = atributo(atributos, "srclang").unwrap_or_default();
                        subtitulos.push((cita, lengua));
                    }
                    _ => {}
                }
            }
            Pieza::Letras(t) => trae |= !t.trim().is_empty(),
            _ => {}
        }
    }
    if let Some(cual) = &mut entorno.medio
        // Los hay en varios formatos: vale el primero que traiga.
        && let Some(recurso) = citas.iter().find_map(|c| cual(c))
        && !obra.en_tabla()
    {
        let subtitulos = subtitulos
            .into_iter()
            .filter_map(|(cita, lengua)| Some((cual(&cita)?, lengua)))
            .collect();
        obra.medio(Medio {
            recurso,
            video,
            foto: foto.filter(|_| video),
            subtitulos,
            nombre: crate::modelo::una_linea(&de_el.unwrap_or_default()),
        });
        return Some(fin);
    }
    if let Some(foto) = foto
        && !obra.en_tabla()
    {
        obra.imagen(foto, de_el.clone().unwrap_or_default());
    }
    if trae {
        return None;
    }
    let que = if video {
        t!("Aquí iba un vídeo, que no viene en el archivo")
    } else {
        t!("Aquí iba un sonido, que no viene en el archivo")
    };
    if !obra.en_tabla() {
        obra.cortar();
    }
    obra.escribir(que, estilo::CURSIVA, false);
    if let Some(de_el) = de_el {
        obra.escribir(&format!(": {}", de_el.trim()), estilo::CURSIVA, false);
    }
    if !obra.en_tabla() {
        obra.cortar();
    }
    None
}

/// Una fórmula. Si no se entiende y dice con palabras lo que es, eso; si no, sus letras como vengan.
fn poner_formula(piezas: &mut Piezas<'_>, atributos: &str, m: &Marco, obra: &mut Obra) {
    let aparte = atributo(atributos, "display").is_some_and(|d| d == "block") && !obra.en_tabla();
    if aparte {
        obra.cortar();
    }
    obra.como(m.clase, if aparte { Alinea::Centro } else { m.alinea });
    match formula::leer(piezas, obra.en_tabla()) {
        Some(trozos) => {
            for t in trozos {
                match t {
                    Trozo::Texto(t, como) => obra.escribir(&t, m.como | como, false),
                    Trozo::Linea => obra.linea(),
                }
            }
        }
        None => {
            if let Some(dicho) = atributo(atributos, "alttext") {
                obra.escribir(&dicho, m.como, false);
            }
        }
    }
    if aparte {
        obra.cortar();
    }
}

fn cerrar_hasta(desde: usize, pila: &mut Vec<Marco>, obra: &mut Obra) {
    while pila.len() > desde {
        let Some(m) = pila.pop() else { return };
        if let Some((de, destino, nota)) = m.enlace {
            obra.enlace(de, destino, nota);
        }
        if m.bloque {
            obra.cortar();
        }
    }
}

fn abrir(
    nombre: &str,
    atributos: &str,
    sola: bool,
    pila: &mut Vec<Marco>,
    listas: &mut Vec<Lista>,
    entorno: &mut Entorno<'_>,
    obra: &mut Obra,
) {
    let es_bloque = BLOQUES.contains(&nombre);
    // Un párrafo no lleva otro dentro: el que se quedó abierto acaba aquí.
    if es_bloque && let Some(i) = pila.iter().rposition(|m| m.bloque) {
        let abierto = &pila[i].nombre;
        if abierto == "p" || (abierto == "li" && nombre == "li") {
            cerrar_hasta(i, pila, obra);
        }
    }
    let dicho = |cual: &str| atributo(atributos, cual);
    let regla = if atributos.is_empty() {
        entorno.hojas.de(nombre, "", "")
    } else {
        entorno.hojas.de(
            nombre,
            &dicho("class").unwrap_or_default(),
            &dicho("style").unwrap_or_default(),
        )
    };
    let mut m = pila[pila.len() - 1].clone();
    m.nombre = nombre.to_owned();
    m.enlace = None;
    m.bloque = es_bloque;
    m.oculto |=
        OCULTAS.contains(&nombre) || regla.oculto == Some(true) || dicho("hidden").is_some();
    if es_bloque {
        obra.cortar();
    }
    if let Some(id) = dicho("id").or_else(|| (nombre == "a").then(|| dicho("name")).flatten()) {
        obra.ancla(id);
    }
    let papel = atributo(atributos, "epub:type")
        .into_iter()
        .chain(dicho("role"))
        .collect::<Vec<_>>()
        .join(" ");
    vestir(nombre, &regla, &papel, &mut m);
    if m.oculto {
        // Dentro no hay nada que leer, pero hay que saber cuándo se cierra.
        if !sola && !SIN_CIERRE.contains(&nombre) && pila.len() < MAX_HONDO {
            pila.push(m);
        }
        return;
    }
    if regla.salto == Some(true) && !obra.en_tabla() {
        obra.cortar();
        obra.salto_de_pagina();
    }
    match nombre {
        "br" => obra.linea(),
        "hr" => obra.raya(),
        "img" | "image" => {
            // Un MOBI antiguo dice qué número de imagen es.
            let cual = dicho("src")
                .or_else(|| dicho("href"))
                .or_else(|| dicho("recindex").map(|n| format!("recindex:{n}")))
                .unwrap_or_default();
            let descripcion = dicho("alt").unwrap_or_default();
            // Las fórmulas de Wikipedia van envueltas en una orden de TeX que no dice nada.
            let descripcion = match descripcion.strip_prefix("{\\displaystyle ") {
                Some(formula) => formula
                    .strip_suffix('}')
                    .unwrap_or(formula)
                    .trim()
                    .to_owned(),
                None => descripcion,
            };
            if let Some(cual) = (entorno.imagen)(&cual) {
                obra.imagen(cual, crate::modelo::una_linea(&descripcion));
            } else if !descripcion.is_empty() {
                obra.escribir(&descripcion, m.como | estilo::CURSIVA, false);
            }
        }
        "ul" | "ol" => {
            let desde = dicho("start").and_then(|n| n.trim().parse().ok());
            if listas.len() < MAX_HONDO {
                listas.push(Lista {
                    numerada: nombre == "ol",
                    va: desde.unwrap_or(1),
                });
            }
        }
        "li" => {
            let hondo = u8::try_from(listas.len().clamp(1, 8)).unwrap_or(8) - 1;
            m.clase = Clase::Punto(hondo);
            obra.marca(match listas.last_mut() {
                Some(l) if l.numerada => {
                    l.va = dicho("value").and_then(|n| n.parse().ok()).unwrap_or(l.va);
                    let marca = format!("{}.", l.va);
                    l.va = l.va.saturating_add(1);
                    marca
                }
                _ => ["•", "◦", "▪"][usize::from(hondo) % 3].to_owned(),
            });
        }
        "table" => obra.abrir_tabla(),
        "tr" => obra.fila(),
        "td" | "th" => {
            let ancho = dicho("colspan").and_then(|n| n.trim().parse().ok());
            let alto = dicho("rowspan").and_then(|n| n.trim().parse().ok());
            obra.abrir_celda_alta(nombre == "th", ancho.unwrap_or(1), alto.unwrap_or(1));
        }
        "a" => {
            if let Some(destino) = destino(atributos) {
                let nota = papel.contains("noteref");
                obra.abrir_enlace(&destino);
                m.enlace = Some((obra.aqui(), destino, nota));
            }
        }
        "q" => obra.escribir("«", m.como, false),
        _ => {}
    }
    if !sola && !SIN_CIERRE.contains(&nombre) && pila.len() < MAX_HONDO {
        pila.push(m);
    } else if es_bloque {
        obra.cortar();
    }
}

/// Lo que cambia en el texto lo que va dentro de una etiqueta.
fn vestir(nombre: &str, regla: &Regla, papel: &str, m: &mut Marco) {
    let bit = match nombre {
        "b" | "strong" | "dt" => estilo::NEGRITA,
        "i" | "em" | "cite" | "dfn" | "var" => estilo::CURSIVA,
        "code" | "kbd" | "samp" | "tt" => estilo::MONO,
        "sup" => estilo::SUBIDO,
        "sub" => estilo::BAJADO,
        "s" | "strike" | "del" => estilo::TACHADO,
        "u" | "ins" => estilo::SUBRAYADO,
        _ => 0,
    };
    m.como |= bit;
    match nombre {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            m.clase = Clase::Titulo(nombre.as_bytes()[1] - b'0');
        }
        "blockquote" => m.clase = Clase::Cita,
        "figcaption" | "caption" => m.alinea = Alinea::Centro,
        "center" => m.alinea = Alinea::Centro,
        "pre" => {
            m.clase = Clase::Tal;
            m.tal = true;
        }
        _ => {}
    }
    if ["footnote", "endnote", "rearnote"]
        .iter()
        .any(|n| papel.contains(n))
    {
        m.clase = Clase::Nota;
    }
    m.como = (m.como & !regla.quita) | regla.pone;
    // Los títulos ya van en negrita: la suya no dice nada.
    if matches!(m.clase, Clase::Titulo(_)) {
        m.como &= !estilo::NEGRITA;
    }
    m.alinea = regla.alinea.unwrap_or(m.alinea);
    if let Some(tal) = regla.tal
        && m.bloque
    {
        m.tal = tal;
        if tal {
            m.clase = Clase::Tal;
        }
    }
}

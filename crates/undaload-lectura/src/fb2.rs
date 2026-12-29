//! FictionBook 2: un solo XML con el texto, los datos y las imágenes en base64.

use std::collections::HashMap;

use crate::entidades;
use crate::html::{Pieza, Piezas, atributo};
use crate::imagen;
use crate::modelo::{Alinea, Capitulo, Clase, Destino, Libro, Recurso, Sitio, estilo, una_linea};
use crate::obra::{Ancla, Obra};
use crate::paquete::{MAX_PIEZA, Paquete};
use crate::{Falla, Res, texto};

const MAX_IMAGENES: usize = 5000;
const MAX_HONDO: usize = 64;

pub(crate) fn parece(cabeza: &[u8]) -> bool {
    String::from_utf8_lossy(cabeza).contains("<FictionBook")
}

/// Un «.fb2.zip» lleva dentro un solo libro.
pub(crate) fn unico(p: &Paquete<'_>) -> Option<String> {
    let mut suyos = p.nombres().filter(|n| !n.ends_with('/'));
    let primero = suyos.next()?;
    (primero.to_ascii_lowercase().ends_with(".fb2") && suyos.next().is_none())
        .then(|| primero.to_owned())
}

pub(crate) fn de_paquete(p: &mut Paquete<'_>) -> Res<Libro> {
    let nombre = unico(p).ok_or(Falla::NoEs)?;
    leer(&p.leer(&nombre, MAX_PIEZA)?)
}

pub(crate) fn leer(b: &[u8]) -> Res<Libro> {
    let marcado = texto::descifrar_marcado(b);
    let mut libro = Libro {
        formato: "FictionBook 2".to_owned(),
        ..Libro::default()
    };
    let imagenes = imagenes(&marcado, &mut libro);
    datos(&marcado, &imagenes, &mut libro);
    let mut anclas = Vec::new();
    cuerpo(&marcado, &imagenes, &mut libro, &mut anclas);
    if libro.vacio() {
        return Err(Falla::Vacio);
    }
    resolver(&mut libro, &anclas);
    libro.indice_de_titulos();
    Ok(libro)
}

/// Las imágenes van al final, pero hay que saber cuáles hay antes de llegar al texto.
fn imagenes(marcado: &str, libro: &mut Libro) -> HashMap<String, u32> {
    let mut cual = HashMap::new();
    let mut resto = marcado;
    while let Some(i) = resto.find("<binary") {
        resto = &resto[i + 7..];
        let Some(fin) = resto.find('>') else { break };
        let atributos = &resto[..fin];
        let datos = resto[fin + 1..].split('<').next().unwrap_or_default();
        resto = &resto[fin + 1 + datos.len()..];
        if let Some(id) = atributo(atributos, "id")
            && libro.recursos.len() < MAX_IMAGENES
        {
            let cabeza = &datos[..datos.floor_char_boundary(imagen::CABECERA)];
            cual.insert(id.clone(), libro.recursos.len() as u32);
            libro.recursos.push(Recurso {
                nombre: id,
                medida: imagen::medida(&base64(cabeza)),
            });
        }
    }
    cual
}

pub(crate) fn recurso(b: &[u8], nombre: &str) -> Res<Vec<u8>> {
    let marcado = texto::descifrar_marcado(b);
    let mut resto = marcado.as_str();
    while let Some(i) = resto.find("<binary") {
        resto = &resto[i + 7..];
        let fin = resto.find('>').ok_or(Falla::Danado)?;
        if atributo(&resto[..fin], "id").as_deref() == Some(nombre) {
            let datos = resto[fin + 1..].split('<').next().unwrap_or_default();
            return Ok(base64(datos));
        }
    }
    Err(Falla::NoEs)
}

/// Lo que no es de su alfabeto se salta: va partido en líneas.
pub(crate) fn base64(texto: &str) -> Vec<u8> {
    let mut sale = Vec::with_capacity(texto.len() / 4 * 3);
    let (mut junto, mut bits) = (0_u32, 0);
    for b in texto.bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        junto = (junto << 6) | u32::from(n);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            sale.push((junto >> bits) as u8);
            junto &= (1 << bits) - 1;
        }
    }
    sale
}

fn datos(marcado: &str, imagenes: &HashMap<String, u32>, libro: &mut Libro) {
    let mut pila: Vec<String> = Vec::new();
    let mut nombre_de: Vec<String> = Vec::new();
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                if nombre == "body" {
                    return;
                }
                if nombre == "image"
                    && pila.iter().any(|p| p == "coverpage")
                    && let Some(cual) = atributo(atributos, "href")
                {
                    libro.portada = imagenes.get(cual.trim_start_matches('#')).copied();
                }
                if nombre == "author" {
                    nombre_de.clear();
                }
                if !matches!(&*nombre, "emphasis" | "strong" | "a") {
                    texto.clear();
                }
                if !sola && pila.len() < MAX_HONDO {
                    pila.push(nombre.into_owned());
                }
            }
            Pieza::Letras(t) => entidades::poner(t, &mut texto),
            Pieza::Tal(t) => texto.push_str(t),
            Pieza::Cierra(nombre) => {
                let del_titulo = pila.iter().any(|p| p == "title-info");
                let dicho = una_linea(&texto);
                match &*nombre {
                    "book-title" if del_titulo && !dicho.is_empty() => libro.titulo = Some(dicho),
                    "lang" if del_titulo && !dicho.is_empty() => libro.idioma = Some(dicho),
                    "first-name" | "middle-name" | "last-name" if !dicho.is_empty() => {
                        nombre_de.push(dicho);
                    }
                    "author" if del_titulo && !nombre_de.is_empty() && libro.autores.len() < 50 => {
                        libro.autores.push(nombre_de.join(" "));
                    }
                    "publisher" if !dicho.is_empty() => libro.editorial = Some(dicho),
                    "year" if !dicho.is_empty() => libro.fecha = Some(dicho),
                    "p" if pila.iter().any(|p| p == "annotation") && del_titulo => {
                        let resumen = libro.resumen.get_or_insert_default();
                        if !resumen.is_empty() {
                            resumen.push(' ');
                        }
                        resumen.push_str(&dicho);
                    }
                    _ => {}
                }
                // «texto» se vacía al cerrar lo que lleva datos, no una cursiva de en medio.
                if !matches!(&*nombre, "emphasis" | "strong" | "a") {
                    texto.clear();
                }
                if let Some(i) = pila.iter().rposition(|p| *p == *nombre) {
                    pila.truncate(i);
                }
            }
        }
    }
}

struct Montaje<'a> {
    libro: &'a mut Libro,
    anclas: &'a mut Vec<Vec<Ancla>>,
    obra: Obra,
}

impl Montaje<'_> {
    /// Un capítulo nuevo, si en este ya hay algo.
    fn capitulo(&mut self) {
        let obra = std::mem::take(&mut self.obra).acabar();
        if obra.bloques.is_empty() {
            // Lo que se señaló sin texto vale para lo que venga.
            self.obra.anclas = obra.anclas;
            return;
        }
        self.libro.capitulos.push(Capitulo {
            bloques: obra.bloques,
        });
        self.anclas.push(obra.anclas);
    }
}

fn cuerpo(
    marcado: &str,
    imagenes: &HashMap<String, u32>,
    libro: &mut Libro,
    anclas: &mut Vec<Vec<Ancla>>,
) {
    let mut m = Montaje {
        libro,
        anclas,
        obra: Obra::default(),
    };
    let mut pila: Vec<String> = Vec::new();
    let mut como: Vec<(String, u8)> = Vec::new();
    let mut enlace: Option<(u32, String, bool)> = None;
    let mut dentro = false;
    let mut en_notas = false;
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        if m.obra.lleno {
            m.libro
                .reparos
                .push("es tan largo que se ha dejado el final fuera".to_owned());
            break;
        }
        match pieza {
            Pieza::Letras(crudo) | Pieza::Tal(crudo) if dentro => {
                texto.clear();
                entidades::poner(crudo, &mut texto);
                let estilo = como.iter().fold(0, |a, (_, b)| a | b);
                m.obra.escribir(&texto, estilo, false);
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                if nombre == "body" {
                    dentro = true;
                    en_notas = atributo(atributos, "name")
                        .is_some_and(|n| matches!(n.as_str(), "notes" | "comments" | "footnotes"));
                    m.capitulo();
                    continue;
                }
                if !dentro {
                    continue;
                }
                let secciones = pila.iter().filter(|p| *p == "section").count();
                if nombre == "section" && secciones < 2 && !en_notas {
                    m.capitulo();
                }
                if let Some(id) = atributo(atributos, "id") {
                    m.obra.cortar();
                    m.obra.ancla(id);
                }
                let esta = |cual: &str| pila.iter().any(|p| p == cual);
                let clase = if esta("title") {
                    if en_notas && esta("section") {
                        Clase::Nota
                    } else {
                        Clase::Titulo(u8::try_from(secciones.clamp(1, 6)).unwrap_or(6))
                    }
                } else if en_notas {
                    Clase::Nota
                } else if esta("stanza") {
                    Clase::Verso
                } else if esta("epigraph") || esta("cite") || esta("annotation") {
                    Clase::Cita
                } else {
                    Clase::Normal
                };
                match &*nombre {
                    // Las líneas de un título son un solo título.
                    "p" if esta("title") && m.obra.aqui() > 0 => m.obra.linea(),
                    "v" if m.obra.aqui() > 0 => m.obra.linea(),
                    "p" | "v" => {
                        if !esta("title") && nombre == "p" {
                            m.obra.cortar();
                        }
                        m.obra.como(clase, Alinea::Suya);
                    }
                    "subtitle" => {
                        m.obra.cortar();
                        m.obra.como(Clase::Titulo(5), Alinea::Centro);
                    }
                    "text-author" | "date" => {
                        m.obra.cortar();
                        m.obra.como(clase, Alinea::Final);
                        como.push((nombre.to_string(), estilo::CURSIVA));
                    }
                    "empty-line" => {
                        m.obra.cortar();
                    }
                    "title" | "stanza" | "poem" | "cite" | "epigraph" | "section" => {
                        m.obra.cortar()
                    }
                    "image" => {
                        if let Some(n) = atributo(atributos, "href")
                            .and_then(|h| imagenes.get(h.trim_start_matches('#')))
                        {
                            let dicho = atributo(atributos, "alt")
                                .or_else(|| atributo(atributos, "title"))
                                .unwrap_or_default();
                            m.obra.imagen(*n, dicho);
                        }
                    }
                    "a" => {
                        let nota = atributo(atributos, "type").as_deref() == Some("note");
                        if let Some(destino) = atributo(atributos, "href") {
                            enlace = Some((m.obra.aqui(), destino, nota));
                        }
                    }
                    "table" => m.obra.abrir_tabla(),
                    "tr" => m.obra.fila(),
                    "td" | "th" => {
                        let ancho = atributo(atributos, "colspan").and_then(|n| n.parse().ok());
                        let alto = atributo(atributos, "rowspan").and_then(|n| n.parse().ok());
                        m.obra.abrir_celda_alta(
                            nombre == "th",
                            ancho.unwrap_or(1),
                            alto.unwrap_or(1),
                        );
                    }
                    "emphasis" => como.push((nombre.to_string(), estilo::CURSIVA)),
                    "strong" => como.push((nombre.to_string(), estilo::NEGRITA)),
                    "strikethrough" => como.push((nombre.to_string(), estilo::TACHADO)),
                    "code" => como.push((nombre.to_string(), estilo::MONO)),
                    "sup" => como.push((nombre.to_string(), estilo::SUBIDO)),
                    "sub" => como.push((nombre.to_string(), estilo::BAJADO)),
                    _ => {}
                }
                if sola {
                    como.retain(|(n, _)| *n != *nombre);
                } else if pila.len() < MAX_HONDO * 4 {
                    pila.push(nombre.into_owned());
                }
            }
            Pieza::Cierra(nombre) if dentro => {
                match &*nombre {
                    "body" => {
                        dentro = false;
                        pila.clear();
                        como.clear();
                    }
                    "a" => {
                        if let Some((de, destino, nota)) = enlace.take() {
                            m.obra.enlace(de, destino, nota);
                        }
                    }
                    "table" => m.obra.cerrar_tabla(),
                    "p" if !pila.iter().any(|p| p == "title") => m.obra.cortar(),
                    "title" | "stanza" | "poem" | "cite" | "epigraph" | "section" | "subtitle"
                    | "text-author" | "date" => m.obra.cortar(),
                    _ => {}
                }
                if let Some(i) = como.iter().rposition(|(n, _)| *n == *nombre) {
                    como.truncate(i);
                }
                if let Some(i) = pila.iter().rposition(|p| *p == *nombre) {
                    pila.truncate(i);
                }
            }
            _ => {}
        }
    }
    m.capitulo();
}

fn resolver(libro: &mut Libro, anclas: &[Vec<Ancla>]) {
    let mut sitios = HashMap::new();
    for (c, suyas) in anclas.iter().enumerate() {
        let ultimo = (libro.capitulos[c].bloques.len() as u32).saturating_sub(1);
        for a in suyas {
            sitios.entry(a.nombre.clone()).or_insert(Sitio {
                capitulo: c as u32,
                bloque: a.bloque.min(ultimo),
                byte: 0,
            });
        }
    }
    for capitulo in &mut libro.capitulos {
        for bloque in &mut capitulo.bloques {
            let crate::Bloque::Parrafo(p) = bloque else {
                continue;
            };
            p.enlaces.retain_mut(|e| {
                let Destino::Fuera(cita) = &e.destino else {
                    return true;
                };
                match cita.strip_prefix('#').map(|a| sitios.get(a)) {
                    Some(Some(sitio)) => {
                        e.destino = Destino::Dentro(*sitio);
                        true
                    }
                    Some(None) => false,
                    None => {
                        e.nota = false;
                        ["http://", "https://", "mailto:"]
                            .iter()
                            .any(|s| cita.starts_with(s))
                    }
                }
            });
        }
    }
}

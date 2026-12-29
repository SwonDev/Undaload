//! Los documentos de Hancom, el procesador de textos de Corea. `.hwpx` es un ZIP con XML; `.hwp`, desde la versión 5, un
//! envoltorio como el de Office antiguo, con cada sección comprimida y hecha de registros. Se leen el texto, las tablas,
//! las notas y las imágenes.

use std::collections::HashMap;
use std::io::{Read as _, Seek};

use cfb::CompoundFile;

use crate::html::{Pieza, Piezas, atributo};
use crate::modelo::{Alinea, Clase, Libro, Recurso, estilo};
use crate::obra::Obra;
use crate::paquete::Paquete;
use crate::{Falla, Fuente, Res, entidades, imagen, ole, texto};

const INDICE: &str = "Contents/content.hpf";
const MAX_SECCIONES: usize = 4000;
/// Lo más que ocupa una sección al deshacerla.
const MAX_SECCION: u64 = 128 << 20;
const MAX_IMAGEN: u64 = 64 << 20;

fn libro() -> Libro {
    Libro {
        formato: t!("Documento de Hancom").to_owned(),
        ..Libro::default()
    }
}

/// De un título, su nivel: «개요 1» es «Esquema 1», que es con lo que se hacen.
fn clase_de(nombre: &str) -> Clase {
    let llano = nombre.to_lowercase();
    if llano == "title" || llano == "제목" {
        return Clase::Titulo(1);
    }
    let nivel = ["heading ", "outline ", "제목 ", "개요 "]
        .iter()
        .find_map(|t| llano.strip_prefix(t)?.trim().parse::<u8>().ok());
    match nivel {
        Some(n @ 1..=6) => Clase::Titulo(n),
        _ => Clase::Normal,
    }
}

// ---------------------------------------------------------------------------------------------- .hwpx

pub(crate) fn lo_es(p: &mut Paquete<'_>) -> bool {
    p.tiene(INDICE)
        && p.cabeza("mimetype", 60)
            .is_ok_and(|t| t.starts_with(b"application/hwp+zip"))
}

/// Cómo es cada letra, cada párrafo y cada estilo, por su número.
#[derive(Default)]
struct Estilos {
    letra: HashMap<String, u8>,
    parrafo: HashMap<String, Alinea>,
    estilo: HashMap<String, Clase>,
}

impl Estilos {
    fn de(marcado: &str) -> Self {
        let mut e = Self::default();
        let (mut letra, mut parrafo) = (None, None);
        for pieza in Piezas::de(marcado) {
            let Pieza::Abre {
                nombre, atributos, ..
            } = pieza
            else {
                continue;
            };
            let dice = |cual| atributo(atributos, cual);
            match &*nombre {
                "charpr" => letra = dice("id"),
                "parapr" => parrafo = dice("id"),
                "bold" | "italic" | "underline" | "strikeout" => {
                    // Subrayado y tachado están siempre, y dicen de qué tipo: «NONE» es que no.
                    let bit = match &*nombre {
                        "bold" => estilo::NEGRITA,
                        "italic" => estilo::CURSIVA,
                        "underline" if dice("type").is_some_and(|t| t != "NONE") => {
                            estilo::SUBRAYADO
                        }
                        "strikeout" if dice("shape").is_some_and(|t| t != "NONE" && t != "3D") => {
                            estilo::TACHADO
                        }
                        _ => continue,
                    };
                    if let Some(id) = &letra {
                        *e.letra.entry(id.clone()).or_default() |= bit;
                    }
                }
                "align" => {
                    if let Some(id) = parrafo.clone() {
                        let como = match dice("horizontal").as_deref() {
                            Some("CENTER") => Alinea::Centro,
                            Some("RIGHT") => Alinea::Final,
                            _ => Alinea::Suya,
                        };
                        e.parrafo.insert(id, como);
                    }
                }
                "style" => {
                    let clase = [dice("engName"), dice("name")]
                        .iter()
                        .flatten()
                        .map(|n| clase_de(n))
                        .find(|c| *c != Clase::Normal);
                    if let (Some(id), Some(clase)) = (dice("id"), clase) {
                        e.estilo.insert(id, clase);
                    }
                }
                _ => {}
            }
        }
        e
    }
}

pub(crate) fn de_paquete(p: &mut Paquete<'_>) -> Res<Libro> {
    let indice = p.texto(INDICE)?;
    let estilos = Estilos::de(&p.texto("Contents/header.xml").unwrap_or_default());
    let mut libro = libro();
    let (mut piezas, mut van, mut dentro) = (HashMap::new(), Vec::new(), None);
    for pieza in Piezas::de(&indice) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => match &*nombre {
                "item" => {
                    if let (Some(id), Some(ruta)) =
                        (atributo(atributos, "id"), atributo(atributos, "href"))
                    {
                        piezas.insert(id, ruta);
                    }
                }
                "itemref" => van.extend(atributo(atributos, "idref")),
                "title" | "creator" => dentro = Some(nombre.to_string()),
                _ => dentro = None,
            },
            Pieza::Letras(t) | Pieza::Tal(t) => {
                let t = entidades::sin(t).trim().to_owned();
                match dentro.as_deref() {
                    Some("title") if !t.is_empty() => libro.titulo = Some(t),
                    Some("creator") if !t.is_empty() => libro.autores.push(t),
                    _ => {}
                }
            }
            Pieza::Cierra(_) => dentro = None,
        }
    }
    let mut secciones: Vec<String> = van
        .iter()
        .filter_map(|id| piezas.get(id))
        .filter(|r| r.to_lowercase().contains("section"))
        .cloned()
        .collect();
    if secciones.is_empty() {
        secciones = (0..MAX_SECCIONES)
            .map(|i| format!("Contents/section{i}.xml"))
            .take_while(|r| p.tiene(r))
            .collect();
    }
    let mut obra = Obra::default();
    let mut notas = Obra::default();
    let mut puestas = HashMap::new();
    for ruta in secciones.iter().take(MAX_SECCIONES) {
        let marcado = match p.texto(ruta) {
            Ok(m) => m,
            Err(Falla::Demasiado) => return Err(Falla::Demasiado),
            Err(_) => continue,
        };
        let mut imagen_de = |id: &str| -> Option<u32> {
            if let Some(ya) = puestas.get(id) {
                return *ya;
            }
            let ruta = piezas.get(id)?;
            let medida = p
                .cabeza(ruta, 64 << 10)
                .ok()
                .and_then(|b| imagen::medida(&b));
            // Las que no son imágenes de las que se ven, como un dibujo de Windows, no se citan.
            let cual = medida.map(|m| {
                libro.recursos.push(Recurso {
                    nombre: ruta.clone(),
                    medida: Some(m),
                });
                libro.recursos.len() as u32 - 1
            });
            puestas.insert(id.to_owned(), cual);
            cual
        };
        seccion(&marcado, &estilos, &mut obra, &mut notas, &mut imagen_de);
        obra.cortar();
    }
    obra.pegar(notas.acabar());
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

/// Lo que ocupa cada casilla, en el orden en que se abren: el XML lo dice al final de cada una, y hace falta al empezar.
fn casillas(marcado: &str) -> Vec<(u16, u16)> {
    let mut todas = Vec::new();
    let mut abiertas = Vec::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => match &*nombre {
                "tc" => {
                    if !sola {
                        abiertas.push(todas.len());
                    }
                    todas.push((1, 1));
                }
                "cellspan" => {
                    let dice = |cual| {
                        atributo(atributos, cual)
                            .and_then(|n| n.parse::<u16>().ok())
                            .unwrap_or(1)
                            .max(1)
                    };
                    if let Some(suya) = abiertas.last().and_then(|i| todas.get_mut(*i)) {
                        *suya = (dice("colSpan"), dice("rowSpan"));
                    }
                }
                _ => {}
            },
            Pieza::Cierra(nombre) if nombre == "tc" => _ = abiertas.pop(),
            _ => {}
        }
    }
    todas
}

fn seccion(
    marcado: &str,
    estilos: &Estilos,
    obra: &mut Obra,
    notas: &mut Obra,
    imagen_de: &mut dyn FnMut(&str) -> Option<u32>,
) {
    let (mut letra, mut en_nota, mut en_texto, mut mudo) = (0_u8, 0_usize, false, 0_usize);
    let mut tablas = 0_usize;
    let mut casillas = casillas(marcado).into_iter();
    for pieza in Piezas::de(marcado) {
        let o = if en_nota > 0 { &mut *notas } else { &mut *obra };
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => match &*nombre {
                // Encabezados y pies salen en todas las páginas, y aquí no hay páginas.
                "header" | "footer" | "secpr" if !sola => mudo += 1,
                "tc" => {
                    let (ancho, alto) = casillas.next().unwrap_or((1, 1));
                    if tablas == 1 && mudo == 0 {
                        o.abrir_celda_alta(
                            atributo(atributos, "header").as_deref() == Some("1"),
                            ancho,
                            alto,
                        );
                    }
                }
                _ if mudo > 0 => {}
                "p" => {
                    let dice = |cual| atributo(atributos, cual).unwrap_or_default();
                    o.cortar();
                    let clase = if en_nota > 0 {
                        Clase::Nota
                    } else {
                        estilos
                            .estilo
                            .get(&dice("styleIDRef"))
                            .copied()
                            .unwrap_or(Clase::Normal)
                    };
                    let alinea = estilos.parrafo.get(&dice("paraPrIDRef")).copied();
                    o.como(clase, alinea.unwrap_or(Alinea::Suya));
                    if dice("pageBreak") == "1" {
                        o.salto_de_pagina();
                    }
                }
                "run" => {
                    let cual = atributo(atributos, "charPrIDRef").unwrap_or_default();
                    letra = estilos.letra.get(&cual).copied().unwrap_or(0);
                }
                "t" => en_texto = !sola,
                "tab" if en_texto => o.escribir("\t", letra, false),
                "linebreak" => o.linea(),
                "nbspace" | "fwspace" => o.escribir("\u{a0}", letra, false),
                "tbl" if !sola => {
                    tablas += 1;
                    o.abrir_tabla();
                }
                "tr" if tablas == 1 => o.fila(),
                "footnote" | "endnote" if !sola => en_nota += 1,
                "img" => {
                    if let Some(cual) =
                        atributo(atributos, "binaryItemIDRef").and_then(|id| imagen_de(&id))
                    {
                        o.imagen(cual, String::new());
                    }
                }
                _ => {}
            },
            Pieza::Cierra(nombre) => match &*nombre {
                "header" | "footer" | "secpr" => mudo = mudo.saturating_sub(1),
                _ if mudo > 0 => {}
                "t" => en_texto = false,
                "p" => o.cortar(),
                "tbl" => {
                    tablas = tablas.saturating_sub(1);
                    if tablas == 0 {
                        o.cerrar_tabla();
                    }
                }
                "footnote" | "endnote" => {
                    o.cortar();
                    en_nota = en_nota.saturating_sub(1);
                }
                _ => {}
            },
            Pieza::Letras(t) if en_texto && mudo == 0 => {
                o.escribir(&entidades::sin(t), letra, false);
            }
            Pieza::Tal(t) if en_texto && mudo == 0 => o.escribir(t, letra, false),
            Pieza::Letras(_) | Pieza::Tal(_) => {}
        }
    }
}

// ----------------------------------------------------------------------------------------------- .hwp

const CABECERA: &str = "/FileHeader";
const FIRMA: &[u8] = b"HWP Document File";

pub(crate) fn es_de_ole<F: std::io::Read + Seek>(partes: &CompoundFile<F>) -> bool {
    partes.exists(CABECERA) && partes.exists("/DocInfo")
}

/// Los registros de una parte: de qué clase es cada uno, a qué hondura va y lo que lleva.
struct Registros<'a>(&'a [u8]);

impl<'a> Iterator for Registros<'a> {
    type Item = (u16, u16, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (cabeza, resto) = self.0.split_first_chunk::<4>()?;
        let v = u32::from_le_bytes(*cabeza);
        let (clase, hondo, corto) = (v & 0x3ff, (v >> 10) & 0x3ff, v >> 20);
        let (mide, resto) = if corto == 0xfff {
            let (largo, resto) = resto.split_first_chunk::<4>()?;
            (u32::from_le_bytes(*largo) as usize, resto)
        } else {
            (corto as usize, resto)
        };
        // Uno cortado se da hasta donde llega, y ya no hay más.
        let (suyo, resto) = resto.split_at(mide.min(resto.len()));
        self.0 = resto;
        Some((clase as u16, hondo as u16, suyo))
    }
}

fn corto(b: &[u8], en: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(en..)?.first_chunk()?))
}

fn largo(b: &[u8], en: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(en..)?.first_chunk()?))
}

fn deshacer<F: std::io::Read + Seek>(
    partes: &mut CompoundFile<F>,
    ruta: &str,
    comprimido: bool,
    tope: u64,
) -> Res<Vec<u8>> {
    let b = ole::parte(partes, ruta).ok_or(Falla::Danado)?;
    if !comprimido {
        return Ok(b);
    }
    let mut sale = Vec::new();
    let leido = flate2::read::DeflateDecoder::new(&*b)
        .take(tope + 1)
        .read_to_end(&mut sale);
    if sale.len() as u64 > tope {
        return Err(Falla::Demasiado);
    }
    // Lo que se haya podido deshacer vale: el final suele venir sin cerrar.
    match leido {
        Err(_) if sale.is_empty() => Err(Falla::Danado),
        _ => Ok(sale),
    }
}

/// Lo que hay que saber antes de leer las secciones.
#[derive(Default)]
struct Indice {
    letras: Vec<u8>,
    parrafos: Vec<Alinea>,
    estilos: Vec<Clase>,
    /// Dónde está cada imagen, y si va comprimida.
    imagenes: Vec<Option<String>>,
}

fn indice(b: &[u8], comprimido: bool) -> Indice {
    let mut i = Indice::default();
    for (clase, _, d) in Registros(b) {
        match clase {
            // Un archivo metido dentro: su número y su extensión.
            18 => {
                let como = corto(d, 0).unwrap_or(0);
                let ext = corto(d, 4)
                    .and_then(|n| d.get(6..6 + usize::from(n) * 2))
                    .map(utf16)
                    .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()));
                let suya = match (como & 0xf, corto(d, 2), ext) {
                    (1, Some(id), Some(ext)) => {
                        let prensada = match (como >> 4) & 3 {
                            0 => comprimido,
                            n => n == 1,
                        };
                        Some(format!("{}/BinData/BIN{id:04X}.{ext}", u8::from(prensada)))
                    }
                    _ => None,
                };
                i.imagenes.push(suya);
            }
            // Una letra: siete tipos y sus medidas, lo que mide y cómo es.
            21 => {
                let como = largo(d, 46).unwrap_or(0);
                let mut e = 0;
                for (hay, bit) in [
                    (como & 2 != 0, estilo::NEGRITA),
                    (como & 1 != 0, estilo::CURSIVA),
                    ((como >> 2) & 3 != 0, estilo::SUBRAYADO),
                    ((como >> 18) & 7 != 0, estilo::TACHADO),
                ] {
                    e |= if hay { bit } else { 0 };
                }
                i.letras.push(e);
            }
            25 => i.parrafos.push(match (largo(d, 0).unwrap_or(0) >> 2) & 7 {
                2 => Alinea::Final,
                3 => Alinea::Centro,
                _ => Alinea::Suya,
            }),
            26 => {
                let suyo = corto(d, 0).map_or(0, usize::from);
                let de = |en: usize, n: usize| d.get(en..en + n * 2).map(utf16).unwrap_or_default();
                let otro = 2 + suyo * 2;
                let ingles = de(otro + 2, corto(d, otro).map_or(0, usize::from));
                i.estilos.push(match clase_de(&ingles) {
                    Clase::Normal => clase_de(&de(2, suyo)),
                    c => c,
                });
            }
            _ => {}
        }
    }
    i
}

fn utf16(b: &[u8]) -> String {
    let unidades = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    char::decode_utf16(unidades)
        .map(|c| c.unwrap_or('\u{fffd}'))
        .collect()
}

pub(crate) fn de_ole<F: std::io::Read + Seek>(partes: &mut CompoundFile<F>) -> Res<Libro> {
    let cabecera = ole::parte(partes, CABECERA).ok_or(Falla::Danado)?;
    if !cabecera.starts_with(FIRMA) {
        return Err(Falla::NoEs);
    }
    let como = largo(&cabecera, 36).ok_or(Falla::Danado)?;
    if como & 2 != 0 {
        return Err(Falla::ConClave);
    }
    // «Para distribuir»: quien lo hizo no quiso que se copiara, y su texto va cifrado.
    if como & (4 | 16) != 0 {
        return Err(Falla::ConDrm);
    }
    let comprimido = como & 1 != 0;
    let i = indice(
        &deshacer(partes, "/DocInfo", comprimido, MAX_SECCION)?,
        comprimido,
    );
    let mut libro = libro();
    let (mut obra, mut notas) = (Obra::default(), Obra::default());
    let mut puestas: HashMap<usize, Option<u32>> = HashMap::new();
    let mut quedan = MAX_SECCION;
    for n in 0..MAX_SECCIONES {
        let ruta = format!("/BodyText/Section{n}");
        if !partes.exists(&ruta) {
            break;
        }
        let b = deshacer(partes, &ruta, comprimido, quedan)?;
        quedan -= b.len() as u64;
        let mut imagen_de = |n: usize| -> Option<u32> {
            *puestas.entry(n).or_insert_with(|| {
                let nombre = i.imagenes.get(n.checked_sub(1)?)?.clone()?;
                let b = una_imagen(partes, &nombre).ok()?;
                let medida = Some(imagen::medida(&b)?);
                libro.recursos.push(Recurso { nombre, medida });
                Some(libro.recursos.len() as u32 - 1)
            })
        };
        cuerpo(&b, &i, &mut obra, &mut notas, &mut imagen_de);
        obra.cerrar_tabla();
        obra.cortar();
    }
    obra.pegar(notas.acabar());
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

/// Una imagen por su nombre: «1/BinData/BIN0001.png», con un uno delante si va comprimida.
fn una_imagen<F: std::io::Read + Seek>(partes: &mut CompoundFile<F>, nombre: &str) -> Res<Vec<u8>> {
    let (prensada, ruta) = nombre.split_once('/').ok_or(Falla::NoEs)?;
    if !ruta.starts_with("BinData/") {
        return Err(Falla::NoEs);
    }
    deshacer(partes, &format!("/{ruta}"), prensada == "1", MAX_IMAGEN)
}

pub(crate) fn recurso(fuente: &mut dyn Fuente, nombre: &str) -> Res<Vec<u8>> {
    una_imagen(&mut ole::abrir(fuente)?, nombre)
}

fn cuerpo(
    b: &[u8],
    i: &Indice,
    obra: &mut Obra,
    notas: &mut Obra,
    imagen_de: &mut dyn FnMut(usize) -> Option<u32>,
) {
    // Qué hay abierto y a qué hondura: una tabla, una nota o algo que no se enseña.
    #[derive(PartialEq)]
    enum Abierto {
        Tabla { fila: Option<u16> },
        Nota,
        Mudo,
    }
    let mut abiertos: Vec<(u16, Abierto)> = Vec::new();
    let mut texto: &[u8] = &[];
    let (mut clase, mut alinea) = (Clase::Normal, Alinea::Suya);
    for (que, hondo, d) in Registros(b) {
        while let Some((_, cierra)) = abiertos.pop_if(|(h, _)| hondo <= *h) {
            if matches!(cierra, Abierto::Tabla { .. })
                && !abiertos
                    .iter()
                    .any(|(_, a)| matches!(a, Abierto::Tabla { .. }))
            {
                let en_nota = abiertos.iter().any(|(_, a)| *a == Abierto::Nota);
                if en_nota { &mut *notas } else { &mut *obra }.cerrar_tabla();
            }
        }
        if abiertos.iter().any(|(_, a)| *a == Abierto::Mudo) {
            continue;
        }
        let en_nota = abiertos.iter().any(|(_, a)| *a == Abierto::Nota);
        let tablas = abiertos
            .iter()
            .filter(|(_, a)| matches!(a, Abierto::Tabla { .. }))
            .count();
        let o = if en_nota { &mut *notas } else { &mut *obra };
        match que {
            // Empieza un párrafo.
            66 => {
                o.cortar();
                let suyo = corto(d, 8).and_then(|n| i.parrafos.get(usize::from(n)).copied());
                alinea = suyo.unwrap_or(Alinea::Suya);
                clase = match d.get(10).and_then(|n| i.estilos.get(usize::from(*n))) {
                    _ if en_nota => Clase::Nota,
                    Some(c) => *c,
                    None => Clase::Normal,
                };
                o.como(clase, alinea);
                texto = &[];
            }
            67 => texto = d,
            // Desde dónde vale cada letra. Va siempre detrás del texto, y con él ya se puede escribir.
            68 => {
                o.como(clase, alinea);
                escribir(o, std::mem::take(&mut texto), d, i);
            }
            // Un mando: tabla, dibujo, nota, encabezado… Va escrito del revés.
            71 => {
                let suyo = d.first_chunk::<4>().map(|c| [c[3], c[2], c[1], c[0]]);
                match suyo.as_ref().map(<[u8; 4]>::as_slice) {
                    Some(b"tbl ") => {
                        o.abrir_tabla();
                        abiertos.push((hondo, Abierto::Tabla { fila: None }));
                    }
                    Some(b"fn  " | b"en  ") => abiertos.push((hondo, Abierto::Nota)),
                    Some(b"head" | b"foot" | b"tcmt") => abiertos.push((hondo, Abierto::Mudo)),
                    _ => {}
                }
            }
            // Una casilla, o lo que lleva escrito un cuadro.
            72 if tablas == 1 => {
                if let Some((h, Abierto::Tabla { fila })) = abiertos.last_mut()
                    && hondo == *h + 1
                    && let (Some(suya), Some(ancho)) = (corto(d, 10), corto(d, 12))
                {
                    if *fila != Some(suya) {
                        *fila = Some(suya);
                        o.fila();
                    }
                    let alto = corto(d, 14).unwrap_or(1).max(1);
                    o.abrir_celda_alta(false, ancho, alto);
                }
            }
            // Una imagen: a qué archivo de dentro va.
            85 => {
                if let Some(cual) = corto(d, 71).and_then(|n| imagen_de(usize::from(n))) {
                    o.imagen(cual, String::new());
                }
            }
            _ => {}
        }
    }
}

/// El texto de un párrafo, con cada letra como toca. Entre lo escrito van mandos, que ocupan uno u ocho huecos.
fn escribir(o: &mut Obra, texto: &[u8], letras: &[u8], i: &Indice) {
    let cambia: Vec<(usize, u8)> = letras
        .as_chunks::<8>()
        .0
        .iter()
        .filter_map(|c| {
            let letra = i.letras.get(largo(c, 4)? as usize).copied().unwrap_or(0);
            Some((largo(c, 0)? as usize, letra))
        })
        .collect();
    let en = |n: usize| {
        cambia
            .iter()
            .rev()
            .find(|(de, _)| *de <= n)
            .map_or(0, |(_, l)| *l)
    };
    let unidades: Vec<u16> = texto
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let mut junto: Vec<u16> = Vec::new();
    let (mut va, mut letra) = (0, en(0));
    let soltar = |o: &mut Obra, junto: &mut Vec<u16>, letra: u8| {
        if !junto.is_empty() {
            o.escribir(&String::from_utf16_lossy(junto), letra, false);
            junto.clear();
        }
    };
    while let Some(u) = unidades.get(va).copied() {
        let suya = en(va);
        if suya != letra {
            soltar(o, &mut junto, letra);
            letra = suya;
        }
        match u {
            10 => {
                soltar(o, &mut junto, letra);
                o.linea();
            }
            24 => junto.push(u16::from(b'-')),
            30 | 31 => junto.push(0xa0),
            0 | 13 | 25..=29 => {}
            1..=23 => {
                if u == 9 {
                    junto.push(9);
                }
                va += 7;
            }
            _ => junto.push(u),
        }
        va += 1;
    }
    soltar(o, &mut junto, letra);
}

#[cfg(test)]
mod pruebas {
    use std::io::{Cursor, Write as _};

    use super::*;
    use crate::modelo::{Bloque, Celda};
    use crate::{Lectura, leer};

    /// De cuatro por tres puntos.
    const PNG: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x04\x00\x00\x00\x03\x08\x00\x00\x00\x00\x91\x9f\xf1\x1a\x00\x00\x00\x0eIDATx\x9cch\x00\x02\x068\x01\x00-\x0f\x06\x01\xad\x02\xe3^\x00\x00\x00\x00IEND\xaeB`\x82";

    fn hwpx(seccion: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let cabecera = r#"<hh:head><hh:charPr id="0"><hh:underline type="NONE"/></hh:charPr><hh:charPr id="1"><hh:bold/></hh:charPr><hh:paraPr id="5"><hh:align horizontal="CENTER"/></hh:paraPr><hh:style id="2" name="개요 1" engName="Outline 1"/></hh:head>"#;
        let indice = r#"<opf:package><opf:metadata><opf:title>Mareas</opf:title></opf:metadata><opf:manifest><opf:item id="header" href="Contents/header.xml"/><opf:item id="image1" href="BinData/image1.png"/><opf:item id="s" href="Contents/section0.xml"/></opf:manifest><opf:spine><opf:itemref idref="header"/><opf:itemref idref="s"/></opf:spine></opf:package>"#;
        let caja = r#"<container><rootfiles><rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></rootfiles></container>"#;
        for (nombre, datos) in [
            ("mimetype", &b"application/hwp+zip"[..]),
            ("META-INF/container.xml", caja.as_bytes()),
            (INDICE, indice.as_bytes()),
            ("Contents/header.xml", cabecera.as_bytes()),
            ("Contents/section0.xml", seccion.as_bytes()),
            ("BinData/image1.png", PNG),
        ] {
            z.start_file(nombre, zip::write::SimpleFileOptions::default())
                .expect("sitio");
            z.write_all(datos).expect("escribir");
        }
        z.finish().expect("cerrar").into_inner()
    }

    fn registro(clase: u32, hondo: u32, d: &[u8]) -> Vec<u8> {
        let mide = d.len() as u32;
        let mut b = (clase | hondo << 10 | mide.min(0xfff) << 20)
            .to_le_bytes()
            .to_vec();
        if mide >= 0xfff {
            b.extend(mide.to_le_bytes());
        }
        b.extend(d);
        b
    }

    fn en16(t: &str) -> Vec<u8> {
        t.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// Un párrafo con todo en la misma letra.
    fn parrafo(hondo: u32, estilo: u8, texto: &[u8], letra: u32) -> Vec<u8> {
        let mut cabeza = vec![0; 22];
        cabeza[10] = estilo;
        let como = [0_u32.to_le_bytes(), letra.to_le_bytes()].concat();
        [
            registro(66, hondo, &cabeza),
            registro(67, hondo + 1, texto),
            registro(68, hondo + 1, &como),
        ]
        .concat()
    }

    fn hwp(como: u32, seccion: &[u8]) -> Vec<u8> {
        let prensar = |b: &[u8]| {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            z.write_all(b).expect("prensa");
            z.finish().expect("cierra")
        };
        let mut cabecera = FIRMA.to_vec();
        cabecera.resize(32, 0);
        cabecera.extend([0_u32.to_le_bytes(), como.to_le_bytes()].concat());
        let mut negrita = vec![0; 72];
        negrita[46] = 2;
        let nombre = |t: &str| {
            [
                (t.encode_utf16().count() as u16).to_le_bytes().to_vec(),
                en16(t),
            ]
            .concat()
        };
        let imagen = [
            &1_u16.to_le_bytes()[..],
            &1_u16.to_le_bytes(),
            &nombre("png"),
        ]
        .concat();
        let indice = [
            registro(18, 1, &imagen),
            registro(21, 1, &[0; 72]),
            registro(21, 1, &negrita),
            registro(26, 1, &[nombre("바탕글"), nombre("Normal")].concat()),
            registro(26, 1, &[nombre("개요 2"), nombre("Outline 2")].concat()),
        ]
        .concat();
        let mut c = CompoundFile::create(Cursor::new(Vec::new())).expect("crea");
        c.create_storage("/BodyText").expect("carpeta");
        c.create_storage("/BinData").expect("carpeta");
        let indice = prensar(&indice);
        let (seccion, foto) = (prensar(seccion), prensar(PNG));
        for (ruta, b) in [
            (CABECERA, &cabecera),
            ("/DocInfo", &indice),
            ("/BodyText/Section0", &seccion),
            ("/BinData/BIN0001.png", &foto),
        ] {
            c.create_stream(ruta)
                .expect("parte")
                .write_all(b)
                .expect("escribe");
        }
        c.flush().expect("cierra");
        c.into_inner().into_inner()
    }

    fn bloques(b: &[u8], nombre: &str) -> (Libro, Vec<Bloque>) {
        match leer(&mut Cursor::new(b), nombre).expect(nombre) {
            Lectura::Libro(l) => {
                let suyos = l.capitulos.iter().flat_map(|c| c.bloques.clone()).collect();
                (*l, suyos)
            }
            otra => panic!("{otra:?}"),
        }
    }

    fn dice(b: &Bloque) -> (&str, Clase, bool) {
        let Bloque::Parrafo(p) = b else {
            panic!("{b:?}")
        };
        (
            &p.texto,
            p.clase,
            p.tramos.iter().any(|t| t.estilo & estilo::NEGRITA != 0),
        )
    }

    #[test]
    fn un_hwpx_sale_con_sus_titulos_sus_tablas_y_sus_imagenes() {
        let casilla = |t: &str, ancho: u8, alto: u8| {
            format!(
                r#"<hp:tc><hp:subList><hp:p styleIDRef="0"><hp:run charPrIDRef="0"><hp:t>{t}</hp:t></hp:run></hp:p></hp:subList><hp:cellSpan colSpan="{ancho}" rowSpan="{alto}"/></hp:tc>"#
            )
        };
        let marcado = format!(
            r#"<hs:sec><hp:p paraPrIDRef="5" styleIDRef="2"><hp:run charPrIDRef="0"><hp:secPr><hp:p><hp:t>no se ve</hp:t></hp:p></hp:secPr><hp:t>Mareas &amp; lunas</hp:t></hp:run></hp:p>
<hp:p styleIDRef="0"><hp:run charPrIDRef="1"><hp:t>Pleamar</hp:t></hp:run><hp:run charPrIDRef="0"><hp:t> y bajamar</hp:t><hp:ctrl><hp:footNote><hp:subList><hp:p><hp:run><hp:t>Una nota</hp:t></hp:run></hp:p></hp:subList></hp:footNote><hp:header><hp:p><hp:run><hp:t>arriba</hp:t></hp:run></hp:p></hp:header></hp:ctrl></hp:run></hp:p>
<hp:p><hp:run><hp:tbl><hp:tr>{}{}</hp:tr><hp:tr>{}</hp:tr></hp:tbl></hp:run></hp:p><hp:p><hp:run><hp:pic><hc:img binaryItemIDRef="image1"/></hp:pic></hp:run></hp:p></hs:sec>"#,
            casilla("alta", 1, 2),
            casilla("a", 1, 1),
            casilla("b", 1, 1)
        );
        let b = hwpx(&marcado);
        let (libro, b1) = bloques(&b, "mareas.hwpx");
        assert_eq!(libro.titulo.as_deref(), Some("Mareas"));
        assert_eq!(dice(&b1[0]), ("Mareas & lunas", Clase::Titulo(1), false));
        assert_eq!(dice(&b1[1]), ("Pleamar y bajamar", Clase::Normal, true));
        let Bloque::Tabla(filas) = &b1[2] else {
            panic!("{b1:?}")
        };
        let textos: Vec<Vec<&str>> = filas
            .iter()
            .map(|f| f.iter().map(|c: &Celda| &*c.texto).collect())
            .collect();
        assert_eq!(
            textos,
            [["alta", "a"], ["", "b"]],
            "la segunda fila deja el hueco de la alta"
        );
        assert!(matches!(b1[3], Bloque::Imagen { recurso: 0, .. }));
        assert_eq!(dice(b1.last().expect("la nota")).0, "Una nota");
        assert!(!format!("{b1:?}").contains("arriba") && !format!("{b1:?}").contains("no se ve"));
        assert_eq!(
            crate::recurso(&mut Cursor::new(&b), &libro, 0).as_deref(),
            Ok(PNG)
        );
    }

    #[test]
    fn un_hwp_sale_con_lo_mismo() {
        let mando = |cual: &[u8; 4]| cual.iter().rev().copied().collect::<Vec<u8>>();
        // Un mando ocupa ocho huecos, y lo que sigue es texto.
        let con_mando = [
            &[11_u8, 0][..],
            &[0x41; 12],
            &[11, 0],
            &en16("sigue\u{a}abajo\u{d}"),
        ]
        .concat();
        let casilla = |fila: u16, columna: u16| {
            let d: Vec<u8> = [1, 0, 0, 0, columna, fila, 1, 1]
                .iter()
                .flat_map(|n: &u16| n.to_le_bytes())
                .collect();
            registro(72, 2, &d)
        };
        let mut foto = vec![0; 80];
        foto[71] = 1;
        let seccion = [
            parrafo(0, 1, &en16("Mareas\u{d}"), 0),
            parrafo(0, 0, &con_mando, 1),
            registro(71, 1, &mando(b"tbl ")),
            registro(77, 2, &[0; 22]),
            casilla(0, 0),
            parrafo(2, 0, &en16("a"), 0),
            casilla(0, 1),
            parrafo(2, 0, &en16("b"), 0),
            casilla(1, 0),
            parrafo(2, 0, &en16("c"), 0),
            casilla(1, 1),
            parrafo(2, 0, &en16("d"), 0),
            parrafo(0, 0, &en16("Con foto"), 0),
            registro(71, 1, &mando(b"head")),
            parrafo(2, 0, &en16("arriba"), 0),
            registro(71, 1, &mando(b"gso ")),
            registro(85, 3, &foto),
        ]
        .concat();
        let b = hwp(1, &seccion);
        let (libro, b1) = bloques(&b, "mareas.hwp");
        assert_eq!(dice(&b1[0]), ("Mareas", Clase::Titulo(2), false));
        assert_eq!(dice(&b1[1]), ("sigue\nabajo", Clase::Normal, true));
        let Bloque::Tabla(filas) = &b1[2] else {
            panic!("{b1:?}")
        };
        let textos: Vec<Vec<&str>> = filas
            .iter()
            .map(|f| f.iter().map(|c| &*c.texto).collect())
            .collect();
        assert_eq!(textos, [["a", "b"], ["c", "d"]]);
        assert_eq!(dice(&b1[3]).0, "Con foto");
        assert!(matches!(b1[4], Bloque::Imagen { recurso: 0, .. }), "{b1:?}");
        assert!(!format!("{b1:?}").contains("arriba"));
        assert_eq!(
            crate::recurso(&mut Cursor::new(&b), &libro, 0).as_deref(),
            Ok(PNG)
        );
        // Con contraseña, o de los que su autor no deja copiar, se dice.
        let falla = |como| leer(&mut Cursor::new(hwp(como, &seccion)), "a.hwp").err();
        assert_eq!(
            (falla(3), falla(5)),
            (Some(Falla::ConClave), Some(Falla::ConDrm))
        );
    }

    #[test]
    fn los_hechos_para_hacer_dano_se_paran() {
        // Unos pocos bytes que al deshacerlos no acaban nunca.
        let bomba = vec![0; MAX_SECCION as usize + 1024];
        assert_eq!(
            leer(&mut Cursor::new(hwp(1, &bomba)), "a.hwp").err(),
            Some(Falla::Demasiado)
        );
        // Registros que dicen medir más de lo que hay, casillas sin tabla, y una casilla más ancha que todo.
        let ancha: Vec<u8> = [1_u16, 0, 0, 0, 0, 0, u16::MAX, u16::MAX]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        let rara = [
            registro(72, 2, &ancha),
            registro(71, 1, b" lbt"),
            registro(72, 2, &ancha),
            parrafo(2, 200, &en16("a"), 99),
            registro(85, 9, &[0xff; 80]),
            (66_u32 | 0xfff << 20).to_le_bytes().to_vec(),
            u32::MAX.to_le_bytes().to_vec(),
        ]
        .concat();
        let (_, b) = bloques(&hwp(1, &rara), "a.hwp");
        assert_eq!(b.len(), 1);
        for hondo in [1, 50_000] {
            let marcado = "<hp:tbl><hp:tr><hp:tc><hp:p><hp:t>x</hp:t>".repeat(hondo);
            let _ = leer(&mut Cursor::new(hwpx(&marcado)), "a.hwpx");
        }
        let entero = hwp(1, &rara);
        for corte in (0..entero.len()).step_by(97) {
            let _ = leer(&mut Cursor::new(&entero[..corte]), "a.hwp");
        }
    }
}

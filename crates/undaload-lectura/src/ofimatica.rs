//! Office y OpenDocument: el texto con su estructura, las hojas y las diapositivas. Es una vista de lectura:
//! ni la maqueta ni las macros, que no se tocan.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::datos::Tabla;
use crate::entidades;
use crate::epub::es_de_fuera;
use crate::formula::Trozo;
use crate::html::{Pieza, Piezas, atributo};
use crate::imagen;
use crate::modelo::{
    Alinea, Capitulo, Clase, Hoja, Libro, Punto, Recurso, Sitio, estilo, una_linea,
};
use crate::obra::Obra;
use crate::paquete::{Paquete, junto_a};
use crate::{Falla, Lectura, Res, texto};

pub(crate) const MAX_HOJAS: usize = 256;
pub(crate) const MAX_FILAS: usize = 200_000;
pub(crate) const MAX_COLUMNAS: usize = 512;
pub(crate) const MAX_CASILLAS: usize = 3_000_000;
const MAX_DIAPOSITIVAS: usize = 5000;

pub(crate) fn leer(p: &mut Paquete<'_>) -> Res<Lectura> {
    if p.tiene("word/document.xml") {
        return Ok(Lectura::Libro(Box::new(word(p)?)));
    }
    if p.tiene("xl/workbook.xml") {
        return excel(p);
    }
    if p.tiene("ppt/presentation.xml") {
        return Ok(Lectura::Libro(Box::new(powerpoint(p)?)));
    }
    let tipo = p.cabeza("mimetype", 200).unwrap_or_default();
    let mut tipo = String::from_utf8_lossy(&tipo).into_owned();
    if !p.tiene("content.xml") {
        return Err(Falla::NoEs);
    }
    if !tipo.contains("opendocument") {
        // Los de OpenOffice de antes de 2005 (.sxw, .sxc, .sxi) lo dicen dentro.
        let cabeza = p.cabeza("content.xml", 16 << 10).unwrap_or_default();
        tipo = de_que_es(&String::from_utf8_lossy(&cabeza)).ok_or(Falla::NoEs)?;
    }
    if p.texto("META-INF/manifest.xml")
        .is_ok_and(|m| m.contains("encryption-data"))
    {
        return Err(Falla::ConClave);
    }
    let marcado = p.texto("content.xml")?;
    let suyos = p.texto("meta.xml").unwrap_or_default();
    segun_su_tipo(&tipo, &marcado, &suyos, Some(p))
}

/// Un OpenDocument de un solo archivo (.fodt, .fods, .fodp), que es lo mismo sin comprimir. Nada si no lo es.
pub(crate) fn de_uno_solo(marcado: &str) -> Option<Res<Lectura>> {
    let hasta = marcado.floor_char_boundary(16 << 10);
    let tipo = de_que_es(marcado.get(..hasta)?)
        .filter(|_| marcado[..hasta].contains("<office:document "))?;
    let suyos = marcado
        .split_once("<office:meta>")
        .and_then(|(_, resto)| resto.split_once("</office:meta>"))
        .map_or("", |(suyos, _)| suyos);
    Some(segun_su_tipo(&tipo, marcado, suyos, None))
}

/// Lo que dice ser en su primera etiqueta: «office:mimetype» desde OpenDocument, «office:class» antes.
fn de_que_es(cabeza: &str) -> Option<String> {
    Piezas::de(cabeza).find_map(|pieza| match pieza {
        Pieza::Abre {
            nombre, atributos, ..
        } if nombre.starts_with("document") => {
            atributo(atributos, "office:mimetype").or_else(|| atributo(atributos, "office:class"))
        }
        _ => None,
    })
}

fn segun_su_tipo(
    tipo: &str,
    marcado: &str,
    suyos: &str,
    p: Option<&mut Paquete<'_>>,
) -> Res<Lectura> {
    if tipo.contains("spreadsheet") {
        return calc(marcado);
    }
    let mut libro = Libro::default();
    datos_de(suyos, &mut libro);
    if tipo.contains("formula") {
        formula(marcado, &mut libro)?;
    } else {
        writer(p, marcado, tipo.contains("presentation"), &mut libro)?;
    }
    Ok(Lectura::Libro(Box::new(libro)))
}

/// Una fórmula suelta de LibreOffice.
fn formula(marcado: &str, libro: &mut Libro) -> Res<()> {
    t!("Fórmula de LibreOffice").clone_into(&mut libro.formato);
    let mut piezas = Piezas::de(marcado);
    let hay =
        piezas.any(|p| matches!(p, Pieza::Abre { nombre, sola: false, .. } if &*nombre == "math"));
    let trozos = hay
        .then(|| crate::formula::leer(&mut piezas, false))
        .flatten();
    let mut obra = Obra::default();
    obra.como(Clase::Normal, Alinea::Centro);
    for trozo in trozos.ok_or(Falla::Vacio)? {
        match trozo {
            Trozo::Texto(t, como) => obra.escribir(&t, como, false),
            Trozo::Linea => obra.linea(),
        }
    }
    texto::un_capitulo(libro, obra)
}

/// Título y autor, que en los dos se llaman igual.
fn datos(p: &mut Paquete<'_>, donde: &str, libro: &mut Libro) {
    if let Ok(marcado) = p.texto(donde) {
        datos_de(&marcado, libro);
    }
}

fn datos_de(marcado: &str, libro: &mut Libro) {
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre { .. } => texto.clear(),
            Pieza::Letras(t) => entidades::poner(t, &mut texto),
            Pieza::Tal(t) => texto.push_str(t),
            Pieza::Cierra(nombre) => {
                let dicho = una_linea(&texto);
                if !dicho.is_empty() {
                    match &*nombre {
                        "title" => libro.titulo = Some(dicho),
                        "creator" | "initial-creator" => libro.autores = vec![dicho],
                        "language" => libro.idioma = Some(dicho),
                        "description" => libro.resumen = Some(dicho),
                        _ => {}
                    }
                }
                texto.clear();
            }
        }
    }
}

/// Las relaciones de una pieza: de cada clave, a dónde lleva y si es fuera.
fn relaciones(p: &mut Paquete<'_>, de: &str) -> HashMap<String, (String, bool)> {
    let (carpeta, nombre) = de.rsplit_once('/').unwrap_or(("", de));
    let Ok(marcado) = p.texto(&format!("{carpeta}/_rels/{nombre}.rels")) else {
        return HashMap::new();
    };
    Piezas::de(&marcado)
        .filter_map(|pieza| {
            let Pieza::Abre {
                nombre, atributos, ..
            } = pieza
            else {
                return None;
            };
            if nombre != "relationship" {
                return None;
            }
            let destino = atributo(atributos, "Target")?;
            let fuera = atributo(atributos, "TargetMode").as_deref() == Some("External");
            let destino = if fuera {
                destino
            } else {
                junto_a(de, &destino)
            };
            Some((atributo(atributos, "Id")?, (destino, fuera)))
        })
        .collect()
}

/// Las imágenes de un documento, cada una una vez.
#[derive(Default)]
struct Imagenes {
    cual: HashMap<String, Option<u32>>,
}

impl Imagenes {
    fn de(&mut self, ruta: &str, p: &mut Paquete<'_>, libro: &mut Libro) -> Option<u32> {
        if let Some(n) = self.cual.get(ruta) {
            return *n;
        }
        // Los dibujos de Windows (EMF, WMF) no se saben pintar.
        let medida = p
            .cabeza(ruta, imagen::CABECERA as u64)
            .ok()
            .and_then(|b| imagen::medida(&b));
        let n = medida.map(|m| {
            libro.recursos.push(Recurso {
                nombre: ruta.to_owned(),
                medida: Some(m),
            });
            libro.recursos.len() as u32 - 1
        });
        self.cual.insert(ruta.to_owned(), n);
        n
    }
}

fn encendido(atributos: &str) -> bool {
    !matches!(
        atributo(atributos, "val").as_deref(),
        Some("0" | "false" | "none" | "off")
    )
}

// ——— Word

fn word(p: &mut Paquete<'_>) -> Res<Libro> {
    const CUERPO: &str = "word/document.xml";
    let mut libro = Libro {
        formato: t!("Word").to_owned(),
        ..Libro::default()
    };
    datos(p, "docProps/core.xml", &mut libro);
    let estilos = estilos_de_word(p);
    let listas = listas_de_word(p);
    let cuerpo = p.texto(CUERPO)?;
    let vinculos = relaciones(p, CUERPO);
    let mut m = DeWord {
        estilos,
        listas,
        imagenes: Imagenes::default(),
        cuentas: HashMap::new(),
    };
    let mut obra = Obra::default();
    m.leer(&cuerpo, &vinculos, p, &mut libro, &mut obra);
    for (cual, marca) in [("footnotes", "nota"), ("endnotes", "final")] {
        let ruta = format!("word/{cual}.xml");
        if let Ok(notas) = p.texto(&ruta) {
            let vinculos = relaciones(p, &ruta);
            obra.raya();
            m.notas(&notas, marca, &vinculos, p, &mut libro, &mut obra);
        }
    }
    if matches!(obra.bloques.last(), Some(crate::Bloque::Raya)) {
        obra.bloques.pop();
    }
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

/// De cada estilo de párrafo, qué título es, si lo es.
fn estilos_de_word(p: &mut Paquete<'_>) -> HashMap<String, Clase> {
    let mut estilos = HashMap::new();
    let Ok(marcado) = p.texto("word/styles.xml") else {
        return estilos;
    };
    let mut va = String::new();
    for pieza in Piezas::de(&marcado) {
        let Pieza::Abre {
            nombre, atributos, ..
        } = pieza
        else {
            continue;
        };
        let valor = || atributo(atributos, "val").unwrap_or_default();
        match &*nombre {
            "style" => va = atributo(atributos, "styleId").unwrap_or_default(),
            "name" => {
                let dicho = valor().to_lowercase();
                let clase = if let Some(n) = dicho.strip_prefix("heading ") {
                    n.parse().ok().map(|n: u8| Clase::Titulo(n.clamp(1, 6)))
                } else if dicho == "title" {
                    Some(Clase::Titulo(1))
                } else if dicho.contains("quote") {
                    Some(Clase::Cita)
                } else {
                    None
                };
                if let Some(clase) = clase {
                    estilos.insert(va.clone(), clase);
                }
            }
            "outlinelvl" => {
                if let Ok(n) = valor().parse::<u8>()
                    && n < 6
                {
                    estilos.entry(va.clone()).or_insert(Clase::Titulo(n + 1));
                }
            }
            _ => {}
        }
    }
    estilos
}

/// De cada lista y su nivel, si va numerada.
fn listas_de_word(p: &mut Paquete<'_>) -> HashMap<(String, u8), bool> {
    let Ok(marcado) = p.texto("word/numbering.xml") else {
        return HashMap::new();
    };
    let mut moldes: HashMap<(String, u8), bool> = HashMap::new();
    let mut listas = HashMap::new();
    let (mut molde, mut nivel, mut lista) = (String::new(), 0, String::new());
    for pieza in Piezas::de(&marcado) {
        let Pieza::Abre {
            nombre, atributos, ..
        } = pieza
        else {
            continue;
        };
        let dicho = |cual: &str| atributo(atributos, cual).unwrap_or_default();
        match &*nombre {
            "abstractnum" => {
                molde = dicho("abstractNumId");
                lista.clear();
            }
            "lvl" => nivel = dicho("ilvl").parse().unwrap_or(0),
            "numfmt" if lista.is_empty() => {
                let numerada = !matches!(dicho("val").as_str(), "bullet" | "none");
                moldes.insert((molde.clone(), nivel), numerada);
            }
            "num" => lista = dicho("numId"),
            "abstractnumid" => {
                let suyo = dicho("val");
                for n in 0..9 {
                    if let Some(numerada) = moldes.get(&(suyo.clone(), n)) {
                        listas.insert((lista.clone(), n), *numerada);
                    }
                }
            }
            _ => {}
        }
    }
    listas
}

struct DeWord {
    estilos: HashMap<String, Clase>,
    listas: HashMap<(String, u8), bool>,
    imagenes: Imagenes,
    cuentas: HashMap<(String, u8), u32>,
}

impl DeWord {
    fn notas(
        &mut self,
        marcado: &str,
        marca: &str,
        vinculos: &HashMap<String, (String, bool)>,
        p: &mut Paquete<'_>,
        libro: &mut Libro,
        obra: &mut Obra,
    ) {
        let etiqueta = if marca == "nota" {
            "footnote"
        } else {
            "endnote"
        };
        let mut resto = marcado;
        while let Some(i) = resto.find(&format!("<w:{etiqueta} ")) {
            resto = &resto[i..];
            let fin = resto
                .find(&format!("</w:{etiqueta}>"))
                .unwrap_or(resto.len());
            let una = &resto[..fin];
            resto = &resto[fin..];
            let cabeza = &una[..una.find('>').unwrap_or(0)];
            // Las que tienen tipo son las rayas que las separan del texto.
            if atributo(cabeza.get(3..).unwrap_or(""), "type").is_some() {
                continue;
            }
            let Some(id) = atributo(cabeza.split_once(' ').map_or("", |c| c.1), "id") else {
                continue;
            };
            obra.cortar();
            obra.ancla(format!("{marca}-{id}"));
            obra.como(Clase::Nota, Alinea::Suya);
            obra.marca(format!("{id}."));
            self.leer(una, vinculos, p, libro, obra);
            if obra.lleno {
                return;
            }
        }
    }

    fn leer(
        &mut self,
        marcado: &str,
        vinculos: &HashMap<String, (String, bool)>,
        p: &mut Paquete<'_>,
        libro: &mut Libro,
        obra: &mut Obra,
    ) {
        let (mut como, mut en_texto, mut en_propias) = (0_u8, false, false);
        let mut enlace: Option<(u32, String)> = None;
        let mut lista: Option<(String, u8)> = None;
        let mut nivel = 0_u8;
        let mut texto = String::new();
        for pieza in Piezas::de(marcado) {
            if obra.lleno {
                return;
            }
            match pieza {
                Pieza::Letras(t) if en_texto => {
                    texto.clear();
                    entidades::poner(t, &mut texto);
                    obra.escribir(&texto, como, true);
                }
                Pieza::Cierra(nombre) => match &*nombre {
                    "t" => en_texto = false,
                    "p" => obra.cortar(),
                    "ppr" => {
                        en_propias = false;
                        if let Some(l) = lista.take() {
                            self.punto(l, obra);
                        }
                    }
                    "tbl" => obra.cerrar_tabla(),
                    "hyperlink" => {
                        if let Some((de, destino)) = enlace.take() {
                            obra.enlace(de, destino, false);
                        }
                    }
                    _ => {}
                },
                Pieza::Abre {
                    nombre,
                    atributos,
                    sola,
                } => {
                    let dicho = |cual: &str| atributo(atributos, cual).unwrap_or_default();
                    let mut letra = |bit: u8, si: bool| {
                        if !en_propias {
                            como = if si { como | bit } else { como & !bit };
                        }
                    };
                    match &*nombre {
                        "t" => en_texto = !sola,
                        "ppr" => {
                            en_propias = !sola;
                            nivel = 0;
                        }
                        "pstyle" => {
                            if let Some(clase) = self.estilos.get(&dicho("val")) {
                                obra.como(*clase, Alinea::Suya);
                            }
                        }
                        "ilvl" => nivel = dicho("val").parse().unwrap_or(0),
                        "numid" if en_propias => {
                            let cual = dicho("val");
                            lista = (cual != "0").then_some((cual, nivel.min(8)));
                        }
                        "jc" if en_propias => obra.arrimar(match dicho("val").as_str() {
                            "center" => Alinea::Centro,
                            "right" | "end" => Alinea::Final,
                            _ => Alinea::Suya,
                        }),
                        "pagebreakbefore" => obra.salto_de_pagina(),
                        "r" => como = 0,
                        "b" => letra(estilo::NEGRITA, encendido(atributos)),
                        "i" => letra(estilo::CURSIVA, encendido(atributos)),
                        "u" => letra(estilo::SUBRAYADO, encendido(atributos)),
                        "strike" | "dstrike" => letra(estilo::TACHADO, encendido(atributos)),
                        "vertalign" => {
                            letra(estilo::SUBIDO, dicho("val") == "superscript");
                            letra(estilo::BAJADO, dicho("val") == "subscript");
                        }
                        "tab" if !en_propias => obra.escribir(" ", como, true),
                        "nobreakhyphen" => obra.escribir("-", como, true),
                        "br" => {
                            if dicho("type") == "page" {
                                obra.cortar();
                                obra.salto_de_pagina();
                            } else {
                                obra.linea();
                            }
                        }
                        "hyperlink" => {
                            let destino = vinculos
                                .get(&dicho("id"))
                                .map(|(d, _)| d.clone())
                                .or_else(|| atributo(atributos, "anchor").map(|a| format!("#{a}")));
                            enlace = destino.map(|d| (obra.aqui(), d));
                        }
                        "bookmarkstart" => obra.ancla(dicho("name")),
                        "footnotereference" | "endnotereference" => {
                            let id = dicho("id");
                            let marca = if nombre == "footnotereference" {
                                "nota"
                            } else {
                                "final"
                            };
                            let de = obra.aqui();
                            obra.escribir(&id, estilo::SUBIDO, true);
                            obra.enlace(de, format!("#{marca}-{id}"), true);
                        }
                        "blip" => {
                            if let Some((ruta, false)) = vinculos.get(&dicho("embed"))
                                && let Some(n) = self.imagenes.de(ruta, p, libro)
                            {
                                obra.imagen(n, String::new());
                            }
                        }
                        "tbl" => obra.abrir_tabla(),
                        "tr" => obra.fila(),
                        "tc" => obra.abrir_celda(false, 1),
                        "gridspan" => obra.ensanchar(dicho("val").parse().unwrap_or(1)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn punto(&mut self, (lista, nivel): (String, u8), obra: &mut Obra) {
        obra.como(Clase::Punto(nivel), Alinea::Suya);
        let clave = (lista, nivel);
        if self.listas.get(&clave) == Some(&true) {
            let n = self.cuentas.entry(clave.clone()).or_default();
            *n += 1;
            obra.marca(format!("{n}."));
            // Lo de más adentro vuelve a empezar.
            self.cuentas
                .retain(|(l, hondo), _| *l != clave.0 || *hondo <= nivel);
        } else {
            obra.marca(["•", "◦", "▪"][usize::from(nivel) % 3].to_owned());
        }
    }
}

// ——— PowerPoint

fn powerpoint(p: &mut Paquete<'_>) -> Res<Libro> {
    const INDICE: &str = "ppt/presentation.xml";
    let mut libro = Libro {
        formato: "PowerPoint".to_owned(),
        ..Libro::default()
    };
    datos(p, "docProps/core.xml", &mut libro);
    let marcado = p.texto(INDICE)?;
    let vinculos = relaciones(p, INDICE);
    let orden: Vec<String> = Piezas::de(&marcado)
        .filter_map(|pieza| match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } if nombre == "sldid" => atributo(atributos, "r:id"),
            _ => None,
        })
        .filter_map(|id| vinculos.get(&id).map(|v| v.0.clone()))
        .take(MAX_DIAPOSITIVAS)
        .collect();
    let mut imagenes = Imagenes::default();
    for (n, ruta) in orden.iter().enumerate() {
        let Ok(marcado) = p.texto(ruta) else { continue };
        let vinculos = relaciones(p, ruta);
        let mut obra = Obra::default();
        let mut titulo = None;
        let (mut como, mut en_texto, mut de_titulo) = (0, false, false);
        let mut texto = String::new();
        for pieza in Piezas::de(&marcado) {
            match pieza {
                Pieza::Letras(t) if en_texto => {
                    texto.clear();
                    entidades::poner(t, &mut texto);
                    if de_titulo {
                        titulo.get_or_insert_with(String::new).push_str(&texto);
                    }
                    obra.escribir(&texto, como, true);
                }
                Pieza::Cierra(nombre) => match &*nombre {
                    "t" => en_texto = false,
                    "p" => obra.cortar(),
                    "sp" => de_titulo = false,
                    "tbl" => obra.cerrar_tabla(),
                    _ => {}
                },
                Pieza::Abre {
                    nombre, atributos, ..
                } => {
                    let dicho = |cual: &str| atributo(atributos, cual);
                    match &*nombre {
                        "ph" => {
                            de_titulo = dicho("type")
                                .is_some_and(|t| matches!(t.as_str(), "title" | "ctrTitle"));
                        }
                        "p" if de_titulo => obra.como(Clase::Titulo(2), Alinea::Suya),
                        "ppr" if !de_titulo => {
                            let nivel = dicho("lvl").and_then(|n| n.parse().ok()).unwrap_or(0_u8);
                            if nivel > 0 {
                                obra.como(Clase::Punto(nivel.min(8)), Alinea::Suya);
                                obra.marca("•".to_owned());
                            }
                        }
                        "t" => en_texto = true,
                        "br" => obra.linea(),
                        "r" => como = 0,
                        "rpr" => {
                            como = 0;
                            if dicho("b").as_deref() == Some("1") {
                                como |= estilo::NEGRITA;
                            }
                            if dicho("i").as_deref() == Some("1") {
                                como |= estilo::CURSIVA;
                            }
                        }
                        "blip" => {
                            if let Some((ruta, false)) =
                                dicho("embed").and_then(|e| vinculos.get(&e))
                                && let Some(n) = imagenes.de(ruta, p, &mut libro)
                            {
                                obra.imagen(n, String::new());
                            }
                        }
                        "tbl" => obra.abrir_tabla(),
                        "tr" => obra.fila(),
                        "tc" => obra.abrir_celda(false, 1),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        let obra = obra.acabar();
        if obra.bloques.is_empty() {
            continue;
        }
        let titulo = titulo.map(|t| una_linea(&t)).filter(|t| !t.is_empty());
        libro.indice.push(Punto {
            titulo: match titulo {
                Some(t) => format!("{}. {t}", n + 1),
                None => tf!("Diapositiva {}", n + 1),
            },
            nivel: 0,
            sitio: Sitio {
                capitulo: libro.capitulos.len() as u32,
                ..Sitio::default()
            },
        });
        libro.capitulos.push(Capitulo {
            bloques: obra.bloques,
        });
    }
    if libro.vacio() {
        return Err(Falla::Vacio);
    }
    Ok(libro)
}

// ——— Excel

fn excel(p: &mut Paquete<'_>) -> Res<Lectura> {
    const LIBRO: &str = "xl/workbook.xml";
    let marcado = p.texto(LIBRO)?;
    let vinculos = relaciones(p, LIBRO);
    let mut desde_1904 = false;
    let mut cuales = Vec::new();
    for pieza in Piezas::de(&marcado) {
        if let Pieza::Abre {
            nombre, atributos, ..
        } = pieza
        {
            match &*nombre {
                "workbookpr" => {
                    desde_1904 = atributo(atributos, "date1904")
                        .is_some_and(|v| matches!(v.as_str(), "1" | "true"));
                }
                "sheet" if cuales.len() < MAX_HOJAS => {
                    if let Some((ruta, false)) =
                        atributo(atributos, "r:id").and_then(|id| vinculos.get(&id))
                    {
                        cuales.push((
                            atributo(atributos, "name").unwrap_or_default(),
                            ruta.clone(),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    let textos = textos_de_excel(p);
    let fechas = fechas_de_excel(p);
    let mut hojas = Vec::new();
    let mut quedan = Quedan::TODO;
    for (nombre, ruta) in cuales {
        let Ok(marcado) = p.texto(&ruta) else {
            continue;
        };
        let (filas, recortada) = hoja_de_excel(&marcado, &textos, &fechas, desde_1904, &mut quedan);
        hojas.push(Hoja {
            nombre,
            tabla: Tabla::de_filas(filas, recortada),
        });
    }
    if hojas
        .iter()
        .all(|h| h.tabla.filas.is_empty() && h.tabla.cabecera.is_empty())
    {
        return Err(Falla::Vacio);
    }
    Ok(Lectura::Hojas(hojas))
}

fn textos_de_excel(p: &mut Paquete<'_>) -> Vec<String> {
    let Ok(marcado) = p.texto("xl/sharedStrings.xml") else {
        return Vec::new();
    };
    let mut textos = Vec::new();
    let mut va = String::new();
    let (mut en_texto, mut fonetico) = (false, false);
    for pieza in Piezas::de(&marcado) {
        match pieza {
            Pieza::Letras(t) if en_texto && !fonetico => entidades::poner(t, &mut va),
            Pieza::Abre { nombre, sola, .. } => match &*nombre {
                "t" => en_texto = !sola,
                "rph" => fonetico = !sola,
                "si" if sola => textos.push(String::new()),
                _ => {}
            },
            Pieza::Cierra(nombre) => match &*nombre {
                "t" => en_texto = false,
                "rph" => fonetico = false,
                "si" => textos.push(std::mem::take(&mut va)),
                _ => {}
            },
            _ => {}
        }
    }
    textos
}

/// De cada estilo de casilla, si lo que enseña es una fecha: el número por dentro es un día.
fn fechas_de_excel(p: &mut Paquete<'_>) -> Vec<bool> {
    let Ok(marcado) = p.texto("xl/styles.xml") else {
        return Vec::new();
    };
    let mut propios: HashMap<u32, bool> = HashMap::new();
    let mut estilos = Vec::new();
    let mut dentro = false;
    for pieza in Piezas::de(&marcado) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => {
                let numero = || atributo(atributos, "numFmtId").and_then(|n| n.parse().ok());
                match &*nombre {
                    "numfmt" => {
                        let como = atributo(atributos, "formatCode").unwrap_or_default();
                        if let Some(n) = numero() {
                            propios.insert(n, es_de_fecha(&como));
                        }
                    }
                    "cellxfs" => dentro = true,
                    "xf" if dentro => {
                        let n = numero().unwrap_or(0);
                        let suya = matches!(n, 14..=22 | 45..=47);
                        estilos.push(propios.get(&n).copied().unwrap_or(suya));
                    }
                    _ => {}
                }
            }
            Pieza::Cierra(nombre) if nombre == "cellxfs" => dentro = false,
            _ => {}
        }
    }
    estilos
}

fn es_de_fecha(como: &str) -> bool {
    // Lo que va entre comillas o corchetes es texto o color.
    let mut fuera = String::new();
    let mut cierre = None;
    for c in como.chars() {
        match (cierre, c) {
            (Some(f), c) if c == f => cierre = None,
            (Some(_), _) => {}
            (None, '"') => cierre = Some('"'),
            (None, '[') => cierre = Some(']'),
            (None, c) => fuera.push(c.to_ascii_lowercase()),
        }
    }
    fuera.contains(['y', 'd', 'h']) || fuera.contains("mm")
}

/// «2026-12-23» o «2026-12-23 11:05», de un número de días.
pub(crate) fn fecha(dias: f64, desde_1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&dias) {
        return None;
    }
    let minutos = ((dias.fract() * 1440.0).round()) as i64;
    let hora = format!("{:02}:{:02}", minutos / 60 % 24, minutos % 60);
    if dias < 1.0 {
        return Some(hora);
    }
    // El día cero de Excel es el 30 de diciembre de 1899; de ahí al 1 de enero de 1970 van 25569.
    let dias = dias as i64 - if desde_1904 { 24107 } else { 25569 };
    let (ano, mes, dia) = crate::correo::del_dia(dias)?;
    let dia = format!("{ano:04}-{mes:02}-{dia:02}");
    Some(if minutos == 0 {
        dia
    } else {
        format!("{dia} {hora}")
    })
}

/// «BC12» es la columna 54, contando desde cero.
fn columna(sitio: &str) -> Option<usize> {
    let mut n = 0_usize;
    for b in sitio.bytes().take_while(u8::is_ascii_alphabetic).take(4) {
        n = n * 26 + usize::from(b.to_ascii_uppercase() - b'A') + 1;
    }
    n.checked_sub(1)
}

/// Lo que aún cabe en las hojas de un archivo. Una frase guardada una vez puede salir en cien mil casillas: unos kilobytes
/// dentro serían gigas aquí.
struct Quedan {
    casillas: usize,
    letras: usize,
}

impl Quedan {
    const TODO: Self = Self {
        casillas: MAX_CASILLAS,
        letras: crate::MAX_TEXTO,
    };

    /// Aparta el sitio de esas casillas y de esas letras, si lo hay.
    fn caben(&mut self, casillas: usize, letras: usize) -> bool {
        let quedan = self.casillas.checked_sub(casillas);
        let quedan = quedan.zip(self.letras.checked_sub(letras));
        if let Some((casillas, letras)) = quedan {
            *self = Self { casillas, letras };
        }
        quedan.is_some()
    }
}

fn hoja_de_excel(
    marcado: &str,
    textos: &[String],
    fechas: &[bool],
    desde_1904: bool,
    quedan: &mut Quedan,
) -> (Vec<Vec<String>>, bool) {
    let mut filas: Vec<Vec<String>> = Vec::new();
    let mut fila: Vec<String> = Vec::new();
    let (mut tipo, mut estilo, mut donde) = (String::new(), 0_usize, 0);
    let (mut valor, mut formula) = (String::new(), String::new());
    let (mut leyendo, mut en_formula) = (false, false);
    let mut recortada = false;
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Letras(t) if leyendo => entidades::poner(t, &mut valor),
            Pieza::Letras(t) if en_formula => entidades::poner(t, &mut formula),
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => match &*nombre {
                "row" => {
                    // Las filas vacías no vienen, pero cuentan: hasta un hueco razonable.
                    let suya = atributo(atributos, "r").and_then(|n| n.parse::<usize>().ok());
                    while suya.is_some_and(|n| n > filas.len() + 1 && n < filas.len() + 100) {
                        filas.push(Vec::new());
                    }
                    fila.clear();
                }
                "c" => {
                    donde = atributo(atributos, "r")
                        .and_then(|r| columna(&r))
                        .unwrap_or(fila.len());
                    tipo = atributo(atributos, "t").unwrap_or_default();
                    estilo = atributo(atributos, "s")
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    valor.clear();
                    formula.clear();
                }
                "v" | "t" => leyendo = !sola,
                "f" => en_formula = !sola,
                _ => {}
            },
            Pieza::Cierra(nombre) => match &*nombre {
                "v" | "t" => leyendo = false,
                "f" => en_formula = false,
                // Quien no calcula al guardar deja la cuenta sin su resultado: en blanco, parecería que no hay nada.
                "c" if !valor.is_empty() || !formula.trim().is_empty() => {
                    if donde >= MAX_COLUMNAS || quedan.casillas == 0 {
                        recortada = true;
                        continue;
                    }
                    let dicho: Cow<'_, str> = match tipo.as_str() {
                        _ if valor.is_empty() => format!("={}", formula.trim()).into(),
                        "s" => {
                            let suyo = valor.trim().parse::<usize>().ok();
                            let suyo = suyo.and_then(|n| textos.get(n));
                            suyo.map_or("", String::as_str).into()
                        }
                        "b" => if valor.trim() == "1" {
                            t!("Verdadero")
                        } else {
                            t!("Falso")
                        }
                        .into(),
                        "" | "n" => {
                            let n = valor.trim().parse::<f64>().ok();
                            n.filter(|_| fechas.get(estilo) == Some(&true))
                                .and_then(|n| fecha(n, desde_1904))
                                .unwrap_or_else(|| n.map_or_else(|| valor.clone(), corto))
                                .into()
                        }
                        _ => valor.as_str().into(),
                    };
                    if !quedan.caben(1, dicho.len()) {
                        recortada = true;
                        continue;
                    }
                    if fila.len() <= donde {
                        fila.resize(donde + 1, String::new());
                    }
                    fila[donde] = dicho.into_owned();
                }
                "row" => {
                    if filas.len() >= MAX_FILAS {
                        return (filas, true);
                    }
                    filas.push(std::mem::take(&mut fila));
                }
                _ => {}
            },
            _ => {}
        }
    }
    while filas.last().is_some_and(Vec::is_empty) {
        filas.pop();
    }
    (filas, recortada)
}

/// Un número como lo enseñaría Excel: sin la basura del decimal catorce.
pub(crate) fn corto(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{n:.0}");
    }
    let redondo = format!("{n:.10}");
    let redondo = redondo.trim_end_matches('0').trim_end_matches('.');
    if redondo.is_empty() || redondo == "0" || redondo == "-0" {
        format!("{n}")
    } else {
        redondo.to_owned()
    }
}

// ——— OpenDocument

/// «of:=SUM([.A1:.B1])», como se escribe en una hoja: «=SUM(A1:B1)».
fn en_letras(formula: &str) -> Option<String> {
    let (_, cuenta) = formula.split_once('=')?;
    let cuenta = cuenta.replace("[.", "").replace(":.", ":");
    let cuenta = cuenta.replace(['[', ']'], "");
    (!cuenta.trim().is_empty()).then(|| format!("={}", cuenta.trim()))
}

fn calc(marcado: &str) -> Res<Lectura> {
    let mut hojas: Vec<Hoja> = Vec::new();
    let mut filas: Vec<Vec<String>> = Vec::new();
    let mut fila: Vec<String> = Vec::new();
    let mut nombre_de = String::new();
    let (mut veces_fila, mut veces, mut parrafos) = (1_usize, 1_usize, 0);
    let mut casilla: Option<String> = None;
    let mut formula = None;
    let mut quedan = Quedan::TODO;
    let mut recortada = false;
    // Dice si cabía entera. Se cuenta al acabar la fila, que es cuando se sabe cuántas veces va.
    let poner = |fila: &mut Vec<String>, dicho: String, veces: usize, quedan: &Quedan| {
        // Las vacías del final de la hoja vienen repetidas miles de veces.
        let caben = MAX_COLUMNAS.saturating_sub(fila.len()).min(veces);
        // Si no caben todas, al menos una: que se vea lo que dice.
        let van = [caben, caben.min(1)]
            .into_iter()
            .find(|n| n * dicho.len() <= quedan.letras)
            .unwrap_or(0);
        let entera = dicho.is_empty() || van == veces;
        fila.extend(std::iter::repeat_n(dicho, van));
        entera
    };
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Letras(t) => {
                if let Some(c) = &mut casilla {
                    entidades::poner(t, c);
                }
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                let repetida = |cual: &str| {
                    atributo(atributos, cual)
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(1_usize)
                };
                match &*nombre {
                    "table" => nombre_de = atributo(atributos, "table:name").unwrap_or_default(),
                    "table-row" => {
                        fila.clear();
                        veces_fila = repetida("number-rows-repeated");
                    }
                    "table-cell" | "covered-table-cell" => {
                        veces = repetida("number-columns-repeated");
                        parrafos = 0;
                        formula = atributo(atributos, "formula").and_then(|f| en_letras(&f));
                        if sola {
                            let dicho = formula.take().unwrap_or_default();
                            recortada |= !poner(&mut fila, dicho, veces, &quedan);
                        } else {
                            casilla = Some(String::new());
                        }
                    }
                    "p" => {
                        parrafos += 1;
                        if parrafos > 1
                            && let Some(c) = &mut casilla
                        {
                            c.push('\n');
                        }
                    }
                    "s" => {
                        if let Some(c) = &mut casilla {
                            c.push(' ');
                        }
                    }
                    _ => {}
                }
            }
            Pieza::Cierra(nombre) => match &*nombre {
                "table-cell" | "covered-table-cell" => {
                    if let Some(mut c) = casilla.take() {
                        if c.is_empty() {
                            c = formula.take().unwrap_or_default();
                        }
                        recortada |= !poner(&mut fila, c, veces, &quedan);
                    }
                }
                "table-row" => {
                    while fila.last().is_some_and(String::is_empty) {
                        fila.pop();
                    }
                    let vacia = fila.is_empty();
                    let caben = MAX_FILAS.saturating_sub(filas.len());
                    let cuantas = veces_fila.min(if vacia { 100 } else { 1000 }).min(caben);
                    let letras = fila.iter().map(String::len).sum::<usize>();
                    let entra = |quedan: &mut Quedan, cuantas: usize| {
                        cuantas > 0 && quedan.caben(fila.len() * cuantas, letras * cuantas)
                    };
                    // Si no caben todas las repetidas, al menos una.
                    let entran = [cuantas, cuantas.min(1)]
                        .into_iter()
                        .find(|n| entra(&mut quedan, *n));
                    recortada |= entran != Some(cuantas) || !vacia && cuantas < veces_fila;
                    let suya = std::mem::take(&mut fila);
                    filas.extend(std::iter::repeat_n(suya, entran.unwrap_or(0)));
                }
                "table" => {
                    while filas.last().is_some_and(Vec::is_empty) {
                        filas.pop();
                    }
                    if hojas.len() < MAX_HOJAS {
                        hojas.push(Hoja {
                            nombre: std::mem::take(&mut nombre_de),
                            tabla: Tabla::de_filas(std::mem::take(&mut filas), recortada),
                        });
                    }
                }
                _ => {}
            },
            Pieza::Tal(_) => {}
        }
    }
    if hojas.iter().all(|h| h.tabla.columnas == 0) {
        return Err(Falla::Vacio);
    }
    Ok(Lectura::Hojas(hojas))
}

/// Sin `p`, que es de donde salen, va sin sus imágenes.
fn writer(
    mut p: Option<&mut Paquete<'_>>,
    marcado: &str,
    diapositivas: bool,
    libro: &mut Libro,
) -> Res<()> {
    libro.formato = if diapositivas {
        t!("Presentación OpenDocument")
    } else {
        t!("Texto OpenDocument")
    }
    .to_owned();
    let mut estilos: HashMap<String, (u8, Alinea)> = HashMap::new();
    let mut va = String::new();
    let mut imagenes = Imagenes::default();
    let mut obra = Obra::default();
    let mut notas = Obra::default();
    let (mut dentro, mut listas, mut notas_hay) = (false, 0_usize, 0_u32);
    let mut como: Vec<u8> = Vec::new();
    let mut enlace: Option<(u32, String)> = None;
    let mut en_nota = false;
    let (mut muda, mut sin_imagenes) = (false, false);
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        // Una nota va escrita en medio del texto; aquí se junta con las demás al final.
        let o = if en_nota { &mut notas } else { &mut obra };
        match pieza {
            Pieza::Letras(t) if dentro && !muda => {
                texto.clear();
                entidades::poner(t, &mut texto);
                o.escribir(&texto, como.iter().fold(0, |a, b| a | b), false);
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                let dicho = |cual: &str| atributo(atributos, cual);
                let suyo = |estilos: &HashMap<String, (u8, Alinea)>| {
                    dicho("style-name")
                        .and_then(|n| estilos.get(&n).copied())
                        .unwrap_or_default()
                };
                match &*nombre {
                    "style" => va = dicho("style:name").unwrap_or_default(),
                    // En los de antes, todo va en una sola etiqueta.
                    "text-properties" | "properties" if !dentro => {
                        let e = estilos.entry(va.clone()).or_default();
                        for (cual, bit, si) in [
                            ("font-weight", estilo::NEGRITA, "bold"),
                            ("font-style", estilo::CURSIVA, "italic"),
                            ("text-underline-style", estilo::SUBRAYADO, "solid"),
                            ("text-line-through-style", estilo::TACHADO, "solid"),
                            ("text-underline", estilo::SUBRAYADO, "single"),
                            ("text-crossing-out", estilo::TACHADO, "single-line"),
                        ] {
                            if dicho(cual).as_deref() == Some(si) {
                                e.0 |= bit;
                            }
                        }
                        if let Some(sitio) = dicho("text-position") {
                            if sitio.starts_with("super") {
                                e.0 |= estilo::SUBIDO;
                            } else if sitio.starts_with("sub") {
                                e.0 |= estilo::BAJADO;
                            }
                        }
                        if &*nombre == "properties" {
                            e.1 = alineado(dicho("text-align").as_deref());
                        }
                    }
                    "paragraph-properties" if !dentro => {
                        estilos.entry(va.clone()).or_default().1 =
                            alineado(dicho("text-align").as_deref());
                    }
                    "body" => dentro = true,
                    _ if !dentro => {}
                    "h" => {
                        let n = dicho("outline-level")
                            .or_else(|| dicho("level"))
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(1_u8);
                        o.cortar();
                        o.como(Clase::Titulo(n.clamp(1, 6)), suyo(&estilos).1);
                    }
                    "p" => {
                        let (letra, alinea) = suyo(&estilos);
                        o.cortar();
                        if en_nota {
                            o.como(Clase::Nota, alinea);
                        } else if listas > 0 {
                            o.como(Clase::Punto((listas - 1).min(8) as u8), alinea);
                        } else {
                            o.como(Clase::Normal, alinea);
                        }
                        if !sola {
                            como.push(letra);
                        }
                    }
                    "span" if !sola => como.push(suyo(&estilos).0),
                    "s" => {
                        let n = dicho("c").and_then(|n| n.parse().ok()).unwrap_or(1_usize);
                        o.escribir(&" ".repeat(n.min(80)), 0, true);
                    }
                    "tab" => o.escribir(" ", 0, false),
                    "line-break" => o.linea(),
                    "list" | "ordered-list" | "unordered-list" => {
                        o.cortar();
                        listas += 1;
                    }
                    "list-item" => o.marca("•".to_owned()),
                    "a" => enlace = dicho("href").map(|h| (o.aqui(), h)),
                    "bookmark" | "bookmark-start" => o.ancla(dicho("name").unwrap_or_default()),
                    "note" | "footnote" | "endnote" => {
                        notas_hay += 1;
                        let de = o.aqui();
                        o.escribir(&notas_hay.to_string(), estilo::SUBIDO, true);
                        o.enlace(de, format!("#nota-{notas_hay}"), true);
                    }
                    "note-citation" | "footnote-citation" | "endnote-citation"
                    | "tracked-changes" | "notes" => muda = !sola,
                    "note-body" | "footnote-body" | "endnote-body" => {
                        en_nota = true;
                        notas.cortar();
                        notas.ancla(format!("nota-{notas_hay}"));
                        notas.como(Clase::Nota, Alinea::Suya);
                        notas.marca(format!("{notas_hay}."));
                    }
                    "image" => {
                        // Los de antes las citan como «#Pictures/…».
                        if let Some(ruta) = dicho("href").filter(|h| !es_de_fuera(h))
                            && let Some(p) = &mut p
                            && let Some(n) =
                                imagenes.de(&junto_a("", ruta.trim_start_matches('#')), p, libro)
                        {
                            o.imagen(n, String::new());
                        }
                    }
                    // En uno de un solo archivo van dentro del texto, y no se sacan.
                    "binary-data" if p.is_none() => sin_imagenes = true,
                    "table" => o.abrir_tabla(),
                    "table-row" => o.fila(),
                    // Las que tapa no cuentan: su hueco se deja al pasar de fila.
                    "table-cell" => {
                        let suyo = |que| dicho(que).and_then(|n| n.parse().ok()).unwrap_or(1);
                        let ancho = suyo("number-columns-spanned");
                        o.abrir_celda_alta(false, ancho, suyo("number-rows-spanned"));
                    }
                    "page" if diapositivas => {
                        let obra = std::mem::take(&mut obra).acabar();
                        diapositiva(libro, obra);
                    }
                    _ => {}
                }
            }
            Pieza::Cierra(nombre) if dentro => match &*nombre {
                "h" => o.cortar(),
                "p" => {
                    o.cortar();
                    como.pop();
                }
                "span" => {
                    como.pop();
                }
                "list" | "ordered-list" | "unordered-list" => {
                    o.cortar();
                    listas = listas.saturating_sub(1);
                }
                "a" => {
                    if let Some((de, destino)) = enlace.take() {
                        o.enlace(de, destino, false);
                    }
                }
                "table" => o.cerrar_tabla(),
                "note-citation" | "footnote-citation" | "endnote-citation" | "tracked-changes"
                | "notes" => muda = false,
                "note-body" | "footnote-body" | "endnote-body" => en_nota = false,
                _ => {}
            },
            _ => {}
        }
    }
    if sin_imagenes {
        libro.reparos.push("se lee sin sus imágenes".to_owned());
    }
    if diapositivas {
        diapositiva(libro, obra.acabar());
        return if libro.vacio() {
            Err(Falla::Vacio)
        } else {
            Ok(())
        };
    }
    obra.cortar();
    obra.pegar(notas.acabar());
    texto::un_capitulo(libro, obra)
}

fn alineado(como: Option<&str>) -> Alinea {
    match como {
        Some("center") => Alinea::Centro,
        Some("end" | "right") => Alinea::Final,
        _ => Alinea::Suya,
    }
}

fn diapositiva(libro: &mut Libro, obra: Obra) {
    if obra.bloques.is_empty() || libro.capitulos.len() >= MAX_DIAPOSITIVAS {
        return;
    }
    let n = libro.capitulos.len();
    let dicho = obra.bloques.iter().find_map(crate::Bloque::texto);
    let dicho: String = una_linea(dicho.unwrap_or_default())
        .chars()
        .take(80)
        .collect();
    libro.indice.push(Punto {
        titulo: if dicho.is_empty() {
            tf!("Diapositiva {}", n + 1)
        } else {
            format!("{}. {dicho}", n + 1)
        },
        nivel: 0,
        sitio: Sitio {
            capitulo: n as u32,
            ..Sitio::default()
        },
    });
    libro.capitulos.push(Capitulo {
        bloques: obra.bloques,
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_numero_de_excel_es_la_fecha_que_era() {
        assert_eq!(fecha(46_379.0, false).as_deref(), Some("2026-12-23"));
        assert_eq!(fecha(46_379.5, false).as_deref(), Some("2026-12-23 12:00"));
        assert_eq!(fecha(0.25, false).as_deref(), Some("06:00"));
        assert_eq!(fecha(f64::NAN, false), None);
        assert!(
            es_de_fecha("dd/mm/yyyy")
                && !es_de_fecha("#,##0.00 \"dólares\"")
                && !es_de_fecha("[Red]0")
        );
        assert_eq!(
            (columna("A1"), columna("BC12"), columna("7")),
            (Some(0), Some(54), None)
        );
        assert_eq!(
            (corto(0.1 + 0.2), corto(1234.0), corto(1e-12)),
            ("0.3".into(), "1234".into(), "0.000000000001".into())
        );
    }
}

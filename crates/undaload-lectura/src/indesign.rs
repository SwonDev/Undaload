//! IDML, la maquetación de InDesign para compartir: un ZIP con cada texto en su XML. Se leen los textos en el orden de las
//! páginas, con sus títulos, sus tablas y sus notas. Las imágenes no vienen dentro: solo dónde estaban en otro disco.

use std::collections::HashSet;

use crate::html::{Pieza, Piezas, atributo};
use crate::modelo::{Alinea, Clase, Libro, estilo};
use crate::obra::Obra;
use crate::paquete::{Paquete, junto_a};
use crate::{Falla, Res, entidades, texto};

const INDICE: &str = "designmap.xml";
const MAX_TEXTOS: usize = 20_000;

pub(crate) fn lo_es(p: &mut Paquete<'_>) -> bool {
    p.tiene(INDICE)
        && p.cabeza("mimetype", 100)
            .is_ok_and(|t| t.starts_with(b"application/vnd.adobe.indesign-idml-package"))
}

/// Lo que cita un XML en las etiquetas de ese nombre.
fn citas(marcado: &str, etiqueta: &str, cual: &str) -> Vec<String> {
    Piezas::de(marcado)
        .filter_map(|pieza| match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } if nombre == etiqueta => atributo(atributos, cual),
            _ => None,
        })
        .take(MAX_TEXTOS)
        .collect()
}

pub(crate) fn leer(p: &mut Paquete<'_>) -> Res<Libro> {
    let indice = p.texto(INDICE)?;
    let suyos = citas(&indice, "story", "src");
    let mut van: Vec<String> = Vec::new();
    let mut puestos = HashSet::new();
    for pliego in citas(&indice, "spread", "src") {
        let Ok(pliego) = p.texto(&junto_a(INDICE, &pliego)) else {
            continue;
        };
        for texto in citas(&pliego, "textframe", "ParentStory") {
            // Uno que sigue en otra caja sale una vez.
            if puestos.insert(texto.clone()) {
                van.push(format!("Stories/Story_{texto}.xml"));
            }
        }
    }
    // Los que no están en ninguna página van al final.
    let sueltos: Vec<String> = suyos
        .iter()
        .map(|s| junto_a(INDICE, s))
        .filter(|s| !van.contains(s))
        .collect();
    van.extend(sueltos);
    let mut libro = Libro {
        formato: t!("Maquetación de InDesign").to_owned(),
        ..Libro::default()
    };
    let mut obra = Obra::default();
    let mut notas = Notas::default();
    for uno in van.iter().take(MAX_TEXTOS) {
        match p.texto(uno) {
            Ok(marcado) => historia(&marcado, &mut obra, &mut notas),
            Err(Falla::Demasiado) => return Err(Falla::Demasiado),
            Err(_) => {}
        }
        obra.cortar();
    }
    obra.pegar(notas.obra.acabar());
    libro.reparos.push("se lee sin sus imágenes".to_owned());
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

#[derive(Default)]
struct Notas {
    obra: Obra,
    van: u32,
}

/// El nombre de un estilo dice si es un título: «Título 1», «Heading 2», «Titular».
fn clase_de(estilo: &str) -> Clase {
    let nombre = estilo.rsplit(['/', ':']).next().unwrap_or(estilo);
    let nombre = nombre.to_lowercase();
    let titulo = [
        "título",
        "titulo",
        "titular",
        "title",
        "heading",
        "headline",
        "überschrift",
        "titre",
        "标题",
    ]
    .iter()
    .any(|t| nombre.contains(t));
    if !titulo || nombre.contains("sub") && nombre.contains("pie") {
        return Clase::Normal;
    }
    let nivel = nombre
        .chars()
        .find_map(|c| c.to_digit(10))
        .unwrap_or(if nombre.contains("sub") { 2 } else { 1 });
    Clase::Titulo(nivel.clamp(1, 6) as u8)
}

fn historia(marcado: &str, obra: &mut Obra, notas: &mut Notas) {
    let (mut clase, mut alinea) = (vec![Clase::Normal], vec![Alinea::Suya]);
    let mut letra = vec![0_u8];
    let (mut en_nota, mut dentro, mut mudo) = (false, false, 0_usize);
    let mut fila = None;
    let mut dicho = String::new();
    for pieza in Piezas::de(marcado) {
        let o = if en_nota { &mut notas.obra } else { &mut *obra };
        let como = |c: &[Clase]| {
            if en_nota {
                Clase::Nota
            } else {
                *c.last().unwrap_or(&Clase::Normal)
            }
        };
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => match &*nombre {
                "paragraphstylerange" if !sola => {
                    clase.push(clase_de(
                        &atributo(atributos, "AppliedParagraphStyle").unwrap_or_default(),
                    ));
                    alinea.push(match atributo(atributos, "Justification").as_deref() {
                        Some("CenterAlign" | "CenterJustified") => Alinea::Centro,
                        Some("RightAlign" | "RightJustified") => Alinea::Final,
                        _ => Alinea::Suya,
                    });
                }
                "characterstylerange" if !sola => {
                    let que = atributo(atributos, "FontStyle").unwrap_or_default();
                    let si = |cual| atributo(atributos, cual).as_deref() == Some("true");
                    let mut e = 0;
                    for (hay, bit) in [
                        (
                            que.contains("Bold") || que.contains("Black"),
                            estilo::NEGRITA,
                        ),
                        (
                            que.contains("Italic") || que.contains("Oblique"),
                            estilo::CURSIVA,
                        ),
                        (si("Underline"), estilo::SUBRAYADO),
                        (si("StrikeThru"), estilo::TACHADO),
                    ] {
                        if hay {
                            e |= bit;
                        }
                    }
                    letra.push(e);
                }
                "content" if !sola => dentro = true,
                "br" => o.cortar(),
                "table" if !sola => {
                    o.cortar();
                    o.abrir_tabla();
                    fila = None;
                }
                "cell" if !sola => {
                    // Se llaman por su sitio: «columna:fila».
                    let suya = atributo(atributos, "Name");
                    let suya = suya.and_then(|n| n.split_once(':')?.1.parse::<u32>().ok());
                    if fila.is_none() || suya != fila {
                        o.fila();
                        fila = suya.or(Some(0));
                    }
                    let mide = |cual| {
                        let n = atributo(atributos, cual).and_then(|n| n.parse::<u16>().ok());
                        n.unwrap_or(1).max(1)
                    };
                    o.abrir_celda_alta(false, mide("ColumnSpan"), mide("RowSpan"));
                }
                "footnote" | "endnote" if !sola && !en_nota => {
                    notas.van += 1;
                    let n = notas.van;
                    let de = o.aqui();
                    o.escribir(&n.to_string(), estilo::SUBIDO, true);
                    o.enlace(de, format!("#nota-{n}"), true);
                    en_nota = true;
                    notas.obra.cortar();
                    notas.obra.ancla(format!("nota-{n}"));
                    notas.obra.como(Clase::Nota, Alinea::Suya);
                    notas.obra.marca(format!("{n}."));
                }
                // Lo tachado con el control de cambios ya no está.
                "change" if !sola => {
                    mudo += usize::from(
                        mudo > 0
                            || atributo(atributos, "ChangeType").as_deref() == Some("DeletedText"),
                    );
                }
                _ => {}
            },
            Pieza::Letras(t) if dentro && mudo == 0 => {
                dicho.clear();
                entidades::poner(t, &mut dicho);
                escribir(o, &dicho, como(&clase), &alinea, &letra);
            }
            Pieza::Tal(t) if dentro && mudo == 0 => escribir(o, t, como(&clase), &alinea, &letra),
            Pieza::Cierra(nombre) => match &*nombre {
                "paragraphstylerange" if clase.len() > 1 => {
                    clase.pop();
                    alinea.pop();
                }
                "characterstylerange" if letra.len() > 1 => {
                    letra.pop();
                }
                "content" => dentro = false,
                "table" => o.cerrar_tabla(),
                "footnote" | "endnote" => {
                    o.cortar();
                    en_nota = false;
                }
                "change" => mudo = mudo.saturating_sub(1),
                _ => {}
            },
            _ => {}
        }
    }
}

/// Dentro de un trozo, U+2028 pasa de renglón y U+2029, de párrafo. Y hay letras que solo mandan a InDesign.
fn escribir(o: &mut Obra, t: &str, clase: Clase, alinea: &[Alinea], letra: &[u8]) {
    for (i, parrafo) in t.split('\u{2029}').enumerate() {
        if i > 0 {
            o.cortar();
        }
        o.como(clase, alinea.last().copied().unwrap_or_default());
        for (i, renglon) in parrafo.split('\u{2028}').enumerate() {
            if i > 0 {
                o.linea();
            }
            let limpio: String = renglon
                .chars()
                .filter(|c| !matches!(c, '\u{fffc}' | '\u{feff}' | '\u{8}'))
                .collect();
            o.escribir(&limpio, letra.last().copied().unwrap_or(0), false);
        }
    }
}

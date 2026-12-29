//! Escribir libros: lo leído, en un archivo que abre otro lector. Sale del [`Libro`] y no del archivo de origen, así
//! que vale para cualquiera de los que se leen aquí.

mod epub;
mod kobo;
mod mobi;
mod paginas;

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub use kobo::para_kobo;
pub use paginas::{DeUnPdf, Suelto, de_paginas};

use crate::modelo::{
    Alinea, Bloque, Celda, Clase, Destino, Enlace, Libro, Parrafo, Sitio, Tramo, estilo,
};
use crate::{Falla, Res};

/// En qué se escribe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Envase {
    /// Lo abre casi cualquier lector, y no un Kindle por cable.
    Epub,
    /// El EPUB como lo quieren los Kobo.
    Kepub,
    /// El que abre cualquier Kindle por cable.
    Mobi,
}

impl Envase {
    /// Cómo acaba su nombre, sin el punto.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Epub => "epub",
            // Con esto un Kobo sabe que no es un EPUB de los demás.
            Self::Kepub => "kepub.epub",
            Self::Mobi => "mobi",
        }
    }

    /// ¿Se puede meter esta imagen tal cual? Si no, hay que darla en JPEG.
    #[must_use]
    pub fn admite(self, imagen: &[u8]) -> bool {
        match TipoImagen::de(imagen) {
            Some(TipoImagen::Jpeg | TipoImagen::Gif) => true,
            Some(TipoImagen::Png | TipoImagen::Svg) => self != Self::Mobi,
            None => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TipoImagen {
    Jpeg,
    Png,
    Gif,
    Svg,
}

impl TipoImagen {
    fn de(b: &[u8]) -> Option<Self> {
        if b.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if b.starts_with(b"GIF8") {
            Some(Self::Gif)
        } else {
            let principio = String::from_utf8_lossy(&b[..b.len().min(1024)]);
            principio.contains("<svg").then_some(Self::Svg)
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Svg => "svg",
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
        }
    }
}

/// Lo que da quien escribe además del libro.
pub struct Material<'a> {
    /// Los bytes de una de sus imágenes, ya en algo que [`Envase::admite`]. Sin nada, se queda fuera.
    pub imagen: &'a mut dyn FnMut(u32) -> Option<Vec<u8>>,
    /// Se pregunta de vez en cuando: con un no, se deja.
    pub seguir: &'a dyn Fn() -> bool,
    /// Segundos Unix de ahora.
    pub ahora: i64,
}

/// Escribe un libro.
///
/// # Errors
/// Si no trae nada que leer, no cabe en el formato o se ha dejado de seguir.
pub fn escribir(libro: &Libro, en: Envase, con: &mut Material<'_>) -> Result<Vec<u8>, Falla> {
    let letras = libro.letras().last().copied().unwrap_or(0);
    if letras == 0 {
        return Err(Falla::Vacio);
    }
    match en {
        Envase::Epub => epub::escribir(libro, con),
        Envase::Kepub => {
            let epub = epub::escribir(libro, con)?;
            para_kobo(&mut std::io::Cursor::new(epub), con.seguir)
        }
        Envase::Mobi => mobi::escribir(libro, con),
    }
}

fn sigue(con: &Material<'_>) -> Res<()> {
    if (con.seguir)() {
        Ok(())
    } else {
        Err(Falla::Demasiado)
    }
}

/// Un número para el libro, el mismo cada vez que se pasa: así el lector sabe que es el que ya tenía.
fn numero_de(libro: &Libro) -> String {
    let mut suma = [0xcbf2_9ce4_8422_2325_u64, 0x9e37_79b9_7f4a_7c15];
    let dichos = libro
        .titulo
        .iter()
        .chain(&libro.autores)
        .map(String::as_str)
        .chain(
            libro
                .capitulos
                .iter()
                .flat_map(|c| &c.bloques)
                .filter_map(Bloque::texto)
                .take(200),
        );
    for b in dichos.flat_map(|t| t.bytes().chain([0])) {
        for (i, s) in suma.iter_mut().enumerate() {
            *s = (*s ^ (u64::from(b) + i as u64)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    // La versión y la variante de un UUID hecho a medida.
    let a = suma[0] & 0xffff_ffff_ffff_0fff | 0x8000;
    let b = suma[1] & 0x3fff_ffff_ffff_ffff | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

/// Año, mes y día de unos segundos Unix.
fn dia_de(ahora: i64) -> (i64, u32, u32) {
    crate::correo::del_dia(ahora.div_euclid(86_400)).unwrap_or((1970, 1, 1))
}

/// Para ponerlo dentro de una etiqueta o de un atributo. Lo que XML no admite se quita.
fn limpio(texto: &str) -> String {
    let mut sale = String::with_capacity(texto.len() + 16);
    for c in texto.chars() {
        match c {
            '&' => sale.push_str("&amp;"),
            '<' => sale.push_str("&lt;"),
            '>' => sale.push_str("&gt;"),
            '"' => sale.push_str("&quot;"),
            '\n' | '\t' => sale.push(c),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => sale.push(c),
        }
    }
    sale
}

/// En qué lengua de etiquetas se escribe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Habla {
    Xhtml,
    /// El HTML de los Kindle de siempre: sin hojas de estilo, con los márgenes en las etiquetas.
    Kindle,
}

/// Los sitios a los que se va desde otra parte: solo esos llevan señal.
fn senalados(libro: &Libro) -> HashSet<(u32, u32)> {
    let de = |s: Sitio| (s.capitulo, s.bloque);
    let enlaces = libro
        .capitulos
        .iter()
        .flat_map(|c| &c.bloques)
        .filter_map(|b| match b {
            Bloque::Parrafo(p) => Some(&p.enlaces),
            _ => None,
        })
        .flatten()
        .filter_map(|e| match e.destino {
            Destino::Dentro(s) => Some(de(s)),
            Destino::Fuera(_) | Destino::Articulo { .. } => None,
        });
    enlaces
        .chain(libro.indice.iter().map(|p| de(p.sitio)))
        .chain([de(libro.comienzo)])
        .collect()
}

/// Escribe los bloques de un libro, uno detrás de otro.
struct Escriba<'a> {
    habla: Habla,
    senalados: &'a HashSet<(u32, u32)>,
    /// Cómo se cita cada imagen; las que no están no salen.
    imagenes: &'a HashMap<u32, String>,
    /// La etiqueta con la que se abre un enlace. Nada si no se puede ir.
    enlace: &'a dyn Fn(&Enlace) -> Option<String>,
    /// La lista que está abierta: si va numerada y lo honda que está.
    lista: Option<(bool, u8)>,
    /// En qué byte ha empezado cada señalado.
    donde: HashMap<(u32, u32), usize>,
}

impl<'a> Escriba<'a> {
    fn nuevo(
        habla: Habla,
        senalados: &'a HashSet<(u32, u32)>,
        imagenes: &'a HashMap<u32, String>,
        enlace: &'a dyn Fn(&Enlace) -> Option<String>,
    ) -> Self {
        Self {
            habla,
            senalados,
            imagenes,
            enlace,
            lista: None,
            donde: HashMap::new(),
        }
    }

    fn acabar_lista(&mut self, sale: &mut String) {
        if let Some((numerada, _)) = self.lista.take() {
            sale.push_str(if numerada { "</ol>\n" } else { "</ul>\n" });
        }
    }

    fn bloque(&mut self, sale: &mut String, capitulo: u32, cual: u32, b: &Bloque) {
        let de_lista = match b {
            Bloque::Parrafo(p) => match p.clase {
                Clase::Punto(hondo) => Some((numero_de_marca(p).is_some(), hondo)),
                _ => None,
            },
            _ => None,
        };
        if self.lista != de_lista {
            self.acabar_lista(sale);
            if let Some((numerada, hondo)) = de_lista {
                let desde = match b {
                    Bloque::Parrafo(p) => numero_de_marca(p).filter(|n| *n != 1),
                    _ => None,
                };
                let desde = desde.map_or_else(String::new, |n| format!(" start=\"{n}\""));
                let clase = match self.habla {
                    Habla::Xhtml if hondo > 0 => format!(" class=\"n{}\"", hondo.min(6)),
                    _ => String::new(),
                };
                sale.push_str(&format!(
                    "<{}{clase}{desde}>\n",
                    if numerada { "ol" } else { "ul" }
                ));
                self.lista = de_lista;
            }
        }
        let senal = self.senalados.contains(&(capitulo, cual));
        if senal {
            self.donde.insert((capitulo, cual), sale.len());
        }
        let id = if senal && self.habla == Habla::Xhtml {
            format!(" id=\"b{cual}\"")
        } else {
            String::new()
        };
        match b {
            Bloque::Parrafo(p) => self.parrafo(sale, p, &id),
            Bloque::Imagen {
                recurso,
                descripcion,
            } => {
                if !self.lamina(sale, *recurso, descripcion, &id) && !id.is_empty() {
                    // Que quien enlaza aquí siga teniendo a dónde ir.
                    sale.push_str(&format!("<p{id}>{}</p>\n", limpio(descripcion)));
                }
            }
            Bloque::Tabla(filas) => tabla(sale, filas, &id, self.habla),
            Bloque::Raya => sale.push_str(&format!("<hr{id}/>\n")),
            // Los otros lectores no lo ponen en marcha: va su foto o, si no la trae, su nombre.
            Bloque::Medio(m) => {
                let con_foto = m.foto.is_some_and(|f| self.lamina(sale, f, &m.nombre, &id));
                if !con_foto && !(m.nombre.is_empty() && id.is_empty()) {
                    sale.push_str(&format!("<p{id}>{}</p>\n", limpio(&m.nombre)));
                }
            }
        }
    }

    /// Pone una imagen. Dice si la hay.
    fn lamina(&self, sale: &mut String, cual: u32, descripcion: &str, id: &str) -> bool {
        let Some(cita) = self.imagenes.get(&cual) else {
            return false;
        };
        let dicho = limpio(&descripcion.replace('\n', " "));
        sale.push_str(&match self.habla {
            Habla::Xhtml => {
                format!("<p class=\"lamina\"{id}><img {cita} alt=\"{dicho}\"/></p>\n")
            }
            Habla::Kindle => {
                format!("<p align=\"center\"><img {cita} alt=\"{dicho}\" /></p>\n")
            }
        });
        true
    }

    fn parrafo(&self, sale: &mut String, p: &Parrafo, id: &str) {
        let dentro = self.por_dentro(p);
        let kindle = self.habla == Habla::Kindle;
        let mut clases: Vec<&str> = Vec::new();
        match p.alinea {
            Alinea::Suya => {}
            Alinea::Centro => clases.push("centro"),
            Alinea::Final => clases.push("final"),
        }
        if p.salto {
            clases.push("salto");
            // Dos seguidos dejarían una página en blanco.
            if kindle && !sale.ends_with("<mbp:pagebreak/>\n") {
                sale.push_str("<mbp:pagebreak/>\n");
            }
        }
        match p.clase {
            Clase::Verso => clases.push("verso"),
            Clase::Normal if p.sin_sangria => clases.push("seguido"),
            _ => {}
        }
        let atributos = if kindle {
            let lado = match p.alinea {
                Alinea::Suya => "",
                Alinea::Centro => " align=\"center\"",
                Alinea::Final => " align=\"right\"",
            };
            let sangria = match p.clase {
                Clase::Normal if !p.sin_sangria && p.alinea == Alinea::Suya => "",
                _ => " width=\"0\"",
            };
            format!("{lado}{sangria}")
        } else if clases.is_empty() {
            id.to_owned()
        } else {
            format!("{id} class=\"{}\"", clases.join(" "))
        };
        sale.push_str(&match p.clase {
            Clase::Titulo(n) => {
                let n = n.clamp(1, 6);
                format!("<h{n}{atributos}>{dentro}</h{n}>\n")
            }
            Clase::Cita => format!("<blockquote{id}><p{}>{dentro}</p></blockquote>\n", {
                atributos.strip_prefix(id).unwrap_or(&atributos)
            }),
            Clase::Punto(_) => format!("<li{atributos}>{dentro}</li>\n"),
            Clase::Tal => format!("<pre{atributos}>{dentro}</pre>\n"),
            Clase::Nota if !kindle => {
                format!("<aside epub:type=\"footnote\"{id}><p>{dentro}</p></aside>\n")
            }
            Clase::Normal | Clase::Nota | Clase::Verso => {
                format!("<p{atributos}>{dentro}</p>\n")
            }
        });
    }

    /// Lo que pone, con su manera de escribirse y sus enlaces.
    fn por_dentro(&self, p: &Parrafo) -> String {
        let t = &p.texto;
        let corte = |n: u32| t.floor_char_boundary((n as usize).min(t.len()));
        let mut cortes: Vec<usize> = p
            .tramos
            .iter()
            .flat_map(|x| [x.de, x.a])
            .chain(p.enlaces.iter().flat_map(|x| [x.de, x.a]))
            .map(corte)
            .chain([0, t.len()])
            .collect();
        cortes.sort_unstable();
        cortes.dedup();
        let mut sale = String::new();
        let mut abierto: Option<usize> = None;
        for par in cortes.windows(2) {
            let (de, a) = (par[0], par[1]);
            let suyo = p
                .enlaces
                .iter()
                .position(|e| corte(e.de) <= de && a <= corte(e.a));
            if suyo != abierto {
                if abierto.is_some() {
                    sale.push_str("</a>");
                }
                abierto = suyo.filter(|i| {
                    let abre = (self.enlace)(&p.enlaces[*i]);
                    sale.push_str(abre.as_deref().unwrap_or_default());
                    abre.is_some()
                });
            }
            let como = p
                .tramos
                .iter()
                .filter(|x| corte(x.de) <= de && a <= corte(x.a))
                .fold(0, |junto, x: &Tramo| junto | x.estilo);
            let puestas: Vec<&str> = ESTILOS
                .iter()
                .filter(|(e, _)| como & e != 0)
                .map(|(_, etiqueta)| *etiqueta)
                .collect();
            for e in &puestas {
                sale.push_str(&format!("<{e}>"));
            }
            let dicho = limpio(&t[de..a]);
            if p.clase == Clase::Tal {
                sale.push_str(&dicho);
            } else {
                sale.push_str(&dicho.replace('\n', "<br/>"));
            }
            for e in puestas.iter().rev() {
                sale.push_str(&format!("</{e}>"));
            }
        }
        if abierto.is_some() {
            sale.push_str("</a>");
        }
        sale
    }
}

const ESTILOS: [(u8, &str); 7] = [
    (estilo::NEGRITA, "b"),
    (estilo::CURSIVA, "i"),
    (estilo::MONO, "code"),
    (estilo::SUBIDO, "sup"),
    (estilo::BAJADO, "sub"),
    (estilo::TACHADO, "s"),
    (estilo::SUBRAYADO, "u"),
];

/// El tres de «3.».
fn numero_de_marca(p: &Parrafo) -> Option<u32> {
    let marca = p.marca.as_deref()?.trim();
    marca.trim_end_matches(['.', ')']).parse().ok()
}

fn tabla(sale: &mut String, filas: &[Vec<Celda>], id: &str, habla: Habla) {
    let borde = if habla == Habla::Kindle {
        " border=\"1\""
    } else {
        ""
    };
    sale.push_str(&format!("<table{id}{borde}>\n"));
    for fila in filas {
        sale.push_str("<tr>");
        for c in fila {
            let e = if c.cabecera { "th" } else { "td" };
            let ancho = if c.ancho > 1 {
                format!(" colspan=\"{}\"", c.ancho)
            } else {
                String::new()
            };
            let dicho = limpio(&c.texto).replace('\n', "<br/>");
            sale.push_str(&format!("<{e}{ancho}>{dicho}</{e}>"));
        }
        sale.push_str("</tr>\n");
    }
    sale.push_str("</table>\n");
}

/// Las imágenes que de verdad se ven, la portada la primera.
fn las_que_salen(libro: &Libro) -> Vec<u32> {
    let mut hay: Vec<u32> = Vec::new();
    let mut ya = HashSet::new();
    let suyas = libro
        .capitulos
        .iter()
        .flat_map(|c| &c.bloques)
        .filter_map(|b| match b {
            Bloque::Imagen { recurso, .. } => Some(*recurso),
            Bloque::Medio(m) => m.foto,
            _ => None,
        });
    for n in libro.portada.into_iter().chain(suyas) {
        if (n as usize) < libro.recursos.len() && ya.insert(n) {
            hay.push(n);
        }
    }
    hay
}

#[cfg(test)]
mod pruebas;

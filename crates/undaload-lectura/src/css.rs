//! De las hojas de estilo de un libro, lo que cambia lo que se lee: cursiva, negrita, centrado, oculto y
//! salto de página. La letra, el cuerpo, los colores y los márgenes los pone quien lee.

use std::collections::HashMap;

use crate::modelo::{Alinea, estilo};

const MAX_REGLAS: usize = 20_000;

/// Lo que dice una regla. Lo que no dice, no está.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Regla {
    pub(crate) pone: u8,
    pub(crate) quita: u8,
    pub(crate) alinea: Option<Alinea>,
    pub(crate) oculto: Option<bool>,
    /// Empieza página, o pide no empezarla.
    pub(crate) salto: Option<bool>,
    /// Conserva los espacios y los saltos.
    pub(crate) tal: Option<bool>,
}

impl Regla {
    fn sumar(&mut self, otra: Self) {
        self.pone = (self.pone & !otra.quita) | otra.pone;
        self.quita = (self.quita & !otra.pone) | otra.quita;
        self.alinea = otra.alinea.or(self.alinea);
        self.oculto = otra.oculto.or(self.oculto);
        self.tal = otra.tal.or(self.tal);
        self.salto = otra.salto.or(self.salto);
    }
}

/// Las reglas de un libro: por etiqueta, por clase y por las dos juntas.
#[derive(Debug, Default)]
pub(crate) struct Hojas {
    reglas: HashMap<String, Regla>,
}

impl Hojas {
    /// Suma una hoja. Solo se entienden los selectores de una pieza: «p», «.nota», «p.nota».
    pub(crate) fn sumar(&mut self, css: &str) {
        let css = sin_comentarios(css);
        let mut resto = css.as_str();
        while let Some(abre) = resto.find('{') {
            let selectores = &resto[..abre];
            resto = &resto[abre + 1..];
            // De «@media print» y parecidos no se hace caso; dentro llevan otras llaves.
            if selectores.trim_start().starts_with('@') {
                let mut hondo = 1_usize;
                let fin = resto.bytes().position(|b| {
                    match b {
                        b'{' => hondo += 1,
                        b'}' => hondo -= 1,
                        _ => {}
                    }
                    hondo == 0
                });
                resto = fin.map_or("", |f| &resto[f + 1..]);
                continue;
            }
            let cierra = resto.find('}').unwrap_or(resto.len());
            let regla = de_declaraciones(&resto[..cierra]);
            resto = resto.get(cierra + 1..).unwrap_or("");
            if regla == Regla::default() {
                continue;
            }
            for selector in selectores.split(',') {
                let s = selector.trim();
                let simple = !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
                    && s.matches('.').count() <= 1;
                if simple && self.reglas.len() < MAX_REGLAS {
                    self.reglas.entry(s.to_owned()).or_default().sumar(regla);
                }
            }
        }
    }

    /// Lo que le toca a una etiqueta con esas clases y ese `style`.
    pub(crate) fn de(&self, etiqueta: &str, clases: &str, suyo: &str) -> Regla {
        let mut suma = Regla::default();
        if !self.reglas.is_empty() {
            let mut mirar = |clave: &str| {
                if let Some(r) = self.reglas.get(clave) {
                    suma.sumar(*r);
                }
            };
            mirar(etiqueta);
            for clase in clases.split_whitespace().take(16) {
                mirar(&format!(".{clase}"));
                mirar(&format!("{etiqueta}.{clase}"));
            }
        }
        if !suyo.is_empty() {
            suma.sumar(de_declaraciones(suyo));
        }
        suma
    }
}

fn sin_comentarios(css: &str) -> String {
    let mut limpio = String::with_capacity(css.len());
    let mut resto = css;
    while let Some(abre) = resto.find("/*") {
        limpio.push_str(&resto[..abre]);
        resto = resto[abre + 2..]
            .find("*/")
            .map_or("", |fin| &resto[abre + 2 + fin + 2..]);
    }
    limpio.push_str(resto);
    limpio
}

fn de_declaraciones(cuerpo: &str) -> Regla {
    let mut r = Regla::default();
    for declaracion in cuerpo.split(';') {
        let Some((que, valor)) = declaracion.split_once(':') else {
            continue;
        };
        let valor = valor
            .trim()
            .trim_end_matches("!important")
            .trim_end()
            .to_ascii_lowercase();
        let v = valor.as_str();
        let mut letra = |bit: u8, si: bool| {
            if si {
                r.pone |= bit;
                r.quita &= !bit;
            } else {
                r.quita |= bit;
                r.pone &= !bit;
            }
        };
        match que.trim().to_ascii_lowercase().as_str() {
            "font-style" => letra(estilo::CURSIVA, matches!(v, "italic" | "oblique")),
            "font-weight" => {
                let gorda = v
                    .parse::<u16>()
                    .map_or(matches!(v, "bold" | "bolder"), |n| n >= 600);
                letra(estilo::NEGRITA, gorda);
            }
            "text-decoration" | "text-decoration-line" => {
                letra(estilo::SUBRAYADO, v.contains("underline"));
                letra(estilo::TACHADO, v.contains("line-through"));
            }
            "vertical-align" => {
                letra(estilo::SUBIDO, v == "super");
                letra(estilo::BAJADO, v == "sub");
            }
            "text-align" => {
                r.alinea = Some(match v {
                    "center" => Alinea::Centro,
                    "right" | "end" => Alinea::Final,
                    _ => Alinea::Suya,
                });
            }
            "display" => r.oculto = Some(v == "none"),
            "visibility" if v == "hidden" => r.oculto = Some(true),
            "white-space" => r.tal = Some(v.starts_with("pre")),
            "page-break-before" | "break-before" => {
                r.salto = match v {
                    "always" | "page" | "left" | "right" | "recto" | "verso" => Some(true),
                    "avoid" | "avoid-page" => Some(false),
                    _ => r.salto,
                };
            }
            _ => {}
        }
    }
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_una_hoja_sale_lo_que_cambia_lo_que_se_lee() {
        let mut h = Hojas::default();
        h.sumar(
            "/* p{font-style:italic} */ @media print { p { display:none } .x { display: none } }\n\
             p, .cursiva { font-style: italic; color: red } div p { font-weight: bold }\n\
             span.no { font-style: normal !important } .c{text-align:center;page-break-before:always",
        );
        assert_eq!(h.de("p", "", "").pone, estilo::CURSIVA);
        assert_eq!(h.de("span", "cursiva no", "").quita, estilo::CURSIVA);
        assert_eq!(h.de("div", "x", "").oculto, None);
        let c = h.de("h1", "c", "font-weight:700");
        assert!(
            c.salto == Some(true) && c.alinea == Some(Alinea::Centro) && c.pone == estilo::NEGRITA
        );
        // Un título que pide seguir en la página de antes gana a la regla de todos.
        h.sumar("h2 { page-break-before: always } .no-break { page-break-before: avoid }");
        assert_eq!(h.de("h2", "", "").salto, Some(true));
        assert_eq!(h.de("h2", "no-break", "").salto, Some(false));
        h.sumar("a{b{c{");
        h.sumar("@@@{{{{");
    }
}

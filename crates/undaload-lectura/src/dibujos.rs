//! Dibujos por páginas que no son un PDF ni un SVG: cada página sale en un SVG, medido en puntos, y el taller las junta. Aquí
//! va lo que comparten: escribir figuras y colocar un texto en su caja.

use std::fmt::Write as _;

use crate::arbol::Matriz;
use crate::{Falla, Fuente, Res};

/// Lo que ocupan todas las páginas.
pub(crate) const MAX_TODO: usize = 256 << 20;
pub(crate) const MAX_PAGINAS: usize = 2000;

/// Una página dibujada.
pub struct Hoja {
    /// En puntos.
    pub ancho: f64,
    pub alto: f64,
    pub svg: String,
}

/// ¿Acaba como uno de estos?
#[must_use]
pub fn se_llama(nombre: &str) -> bool {
    matches!(
        crate::extension(nombre).as_str(),
        "odg" | "otg" | "fodg" | "sxd" | "std" | "vsdx" | "vstx" | "vsdm" | "vstm"
    )
}

/// Las páginas de un dibujo. Nada, si no es de estos.
///
/// # Errors
/// Si está dañado, no trae nada o pasa de los topes.
pub fn paginas(fuente: &mut dyn Fuente, nombre: &str) -> Result<Option<Vec<Hoja>>, Falla> {
    if !se_llama(nombre) {
        return Ok(None);
    }
    if crate::extension(nombre).starts_with("vs") {
        crate::vsdx::leer(fuente).map(Some)
    } else {
        crate::odg::leer(fuente).map(Some)
    }
}

pub(crate) fn mide(hojas: &[Hoja]) -> Res<()> {
    if hojas.is_empty() {
        return Err(Falla::Vacio);
    }
    if hojas.len() > MAX_PAGINAS || hojas.iter().map(|h| h.svg.len()).sum::<usize>() > MAX_TODO {
        return Err(Falla::Demasiado);
    }
    Ok(())
}

pub(crate) fn hoja(ancho: f64, alto: f64, dentro: &str) -> Hoja {
    let (ancho, alto) = (ancho.clamp(1.0, 14_400.0), alto.clamp(1.0, 14_400.0));
    Hoja {
        ancho,
        alto,
        svg: format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{ancho:.2}" height="{alto:.2}" viewBox="0 0 {ancho:.2} {alto:.2}">{dentro}</svg>"#
        ),
    }
}

/// Un número corto, como lo quiere un SVG.
pub(crate) fn n(x: f64) -> String {
    if !x.is_finite() {
        return "0".to_owned();
    }
    let t = format!("{x:.2}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" { "0" } else { t }.to_owned()
}

pub(crate) fn en_svg(m: Matriz) -> String {
    format!(
        "matrix({:.5} {:.5} {:.5} {:.5} {:.3} {:.3})",
        m[0], m[1], m[2], m[3], m[4], m[5]
    )
}

/// Texto que no puede cerrar una etiqueta ni un atributo.
pub(crate) fn seguro(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&#39;"),
            '\t' | '\n' => s.push(' '),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => s.push(c),
        }
    }
    s
}

/// Una imagen, lista para citarla en un SVG. Solo las que macOS sabe abrir ahí.
pub(crate) fn imagen(b: &[u8]) -> Option<String> {
    let clases: [(&[u8], &str); 5] = [
        (b"\x89PNG", "png"),
        (b"\xff\xd8", "jpeg"),
        (b"GIF8", "gif"),
        (b"II*\0", "tiff"),
        (b"MM\0*", "tiff"),
    ];
    let (_, clase) = clases.iter().find(|(m, _)| b.starts_with(m))?;
    Some(format!("data:image/{clase};base64,{}", en_letras(b)))
}

fn en_letras(b: &[u8]) -> String {
    const LETRAS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for t in b.chunks(3) {
        let junto = u32::from(t[0]) << 16
            | u32::from(t.get(1).copied().unwrap_or(0)) << 8
            | u32::from(t.get(2).copied().unwrap_or(0));
        for i in 0..4 {
            s.push(if i > t.len() {
                '='
            } else {
                char::from(LETRAS[(junto >> (18 - 6 * i) & 63) as usize])
            });
        }
    }
    s
}

/// Un color, si es de los de seis cifras.
pub(crate) fn color(t: &str) -> Option<String> {
    let t = t.trim();
    let h = t.strip_prefix('#')?;
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_owned())
}

/// Con qué se escribe.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Letra {
    pub(crate) familia: String,
    /// En puntos.
    pub(crate) cuerpo: f64,
    pub(crate) color: String,
    pub(crate) negrita: bool,
    pub(crate) cursiva: bool,
    pub(crate) subrayada: bool,
    pub(crate) tachada: bool,
}

impl Default for Letra {
    fn default() -> Self {
        Self {
            familia: "Helvetica".to_owned(),
            cuerpo: 18.0,
            color: "#000000".to_owned(),
            negrita: false,
            cursiva: false,
            subrayada: false,
            tachada: false,
        }
    }
}

impl Letra {
    fn atributos(&self) -> String {
        let mut s = format!(
            r#"font-family="{}" font-size="{}" fill="{}""#,
            seguro(del_mac(&self.familia)),
            n(self.cuerpo),
            self.color
        );
        if self.negrita {
            s.push_str(r#" font-weight="bold""#);
        }
        if self.cursiva {
            s.push_str(r#" font-style="italic""#);
        }
        match (self.subrayada, self.tachada) {
            (true, true) => s.push_str(r#" text-decoration="underline line-through""#),
            (true, false) => s.push_str(r#" text-decoration="underline""#),
            (false, true) => s.push_str(r#" text-decoration="line-through""#),
            _ => {}
        }
        s
    }

    /// Lo que mide un texto, a ojo: aquí no hay ninguna letra que medir. Con las anchuras de Helvetica, que son las de casi
    /// todas las que se usan en un dibujo.
    fn mide(&self, t: &str) -> f64 {
        let cada = |c: char| match c {
            'i' | 'j' | 'l' | '\'' | '|' => 0.222,
            ' ' | '!' | ',' | '.' | '/' | ':' | ';' | 'I' | 'f' | 't' | '\\' | '[' | ']' | 'í'
            | 'ì' => 0.278,
            '(' | ')' | '-' | 'r' | '`' | '{' | '}' => 0.333,
            'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' | 'ç' => 0.5,
            'm' | 'M' => 0.833,
            'w' | 'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 0.722,
            'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' | '&' => 0.667,
            'F' | 'T' | 'Z' => 0.611,
            'G' | 'O' | 'Q' => 0.778,
            'W' => 0.944,
            '@' => 1.015,
            // Los chinos y los emojis ocupan un cuadrado.
            c if c as u32 >= 0x1100 => 1.0,
            _ => 0.556,
        };
        t.chars().map(cada).sum::<f64>() * self.cuerpo * if self.negrita { 1.06 } else { 1.0 }
    }
}

/// La letra que hay en el Mac y más se le parece. macOS no mira más que la primera que se le dice, y si no la tiene pone una
/// con remates.
fn del_mac(familia: &str) -> &str {
    const HAY: [&str; 24] = [
        "Helvetica",
        "Helvetica Neue",
        "Arial",
        "Arial Narrow",
        "Arial Black",
        "Times New Roman",
        "Times",
        "Courier New",
        "Courier",
        "Georgia",
        "Verdana",
        "Tahoma",
        "Trebuchet MS",
        "Comic Sans MS",
        "Impact",
        "Palatino",
        "Baskerville",
        "Futura",
        "Gill Sans",
        "Optima",
        "Avenir",
        "Menlo",
        "Monaco",
        "Symbol",
    ];
    if let Some(suya) = HAY.iter().find(|h| h.eq_ignore_ascii_case(familia)) {
        return suya;
    }
    let f = familia.to_lowercase();
    let dice = |t: &[&str]| t.iter().any(|t| f.contains(t));
    if dice(&["mono", "courier", "consol", "code"]) {
        "Courier New"
    } else if dice(&["sans", "gothic", "grotesk"]) {
        "Helvetica"
    } else if dice(&[
        "serif", "roman", "times", "garamond", "book", "cambria", "mincho", "song",
    ]) {
        "Times New Roman"
    } else {
        "Helvetica"
    }
}

/// Encoge la letra hasta que el texto quepa en su caja a lo alto.
pub(crate) fn encoger(parrafos: &mut [Parrafo], ancho: f64, alto: f64) {
    for _ in 0..12 {
        let ocupa: f64 = renglones(parrafos, ancho, true)
            .iter()
            .map(|r| r.2 * RENGLON)
            .sum();
        if ocupa <= alto * 1.02 || ocupa <= 0.0 || alto <= 0.0 {
            return;
        }
        let k = (alto / ocupa).sqrt().clamp(0.05, 0.98);
        for p in parrafos.iter_mut() {
            p.letra.cuerpo *= k;
            for (_, l) in &mut p.trozos {
                l.cuerpo *= k;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Lado {
    #[default]
    Principio,
    Medio,
    Final,
}

/// Un párrafo: sus trozos con su letra, hacia dónde va y cuánto se sangra.
#[derive(Clone, Debug, Default)]
pub(crate) struct Parrafo {
    pub(crate) trozos: Vec<(String, Letra)>,
    pub(crate) lado: Lado,
    pub(crate) sangra: f64,
    /// La que manda en un párrafo vacío, que también ocupa.
    pub(crate) letra: Letra,
}

/// Lo que hay de un renglón a otro.
const RENGLON: f64 = 1.17;

/// Un renglón: sus trozos, lo que mide de ancho, el cuerpo de su letra más grande y de qué párrafo es.
type Renglon<'a> = (Vec<(String, Letra)>, f64, f64, &'a Parrafo);

fn renglones(parrafos: &[Parrafo], ancho: f64, pasa: bool) -> Vec<Renglon<'_>> {
    const TOPE: usize = 20_000;
    let mut renglones: Vec<Renglon<'_>> = Vec::new();
    for p in parrafos {
        let ancho = if pasa {
            (ancho - p.sangra).max(1.0)
        } else {
            f64::MAX
        };
        let mut va: Vec<(String, Letra)> = Vec::new();
        let (mut lleva, mut mayor) = (0.0, 0.0_f64);
        for (texto, letra) in &p.trozos {
            for (i, seguido) in texto.split('\n').enumerate() {
                if i > 0 {
                    let mide = if mayor > 0.0 { mayor } else { letra.cuerpo };
                    renglones.push((std::mem::take(&mut va), lleva, mide, p));
                    (lleva, mayor) = (0.0, 0.0);
                }
                for palabra in seguido.split_inclusive([' ', '-']) {
                    // De un texto sin huecos, como los chinos, se parte por cualquier letra.
                    let trozos: Vec<String> = if letra.mide(palabra.trim_end()) > ancho {
                        palabra.chars().map(String::from).collect()
                    } else {
                        vec![palabra.to_owned()]
                    };
                    for t in trozos {
                        let mide = letra.mide(&t);
                        if lleva > 0.0 && lleva + letra.mide(t.trim_end()) > ancho * 1.01 {
                            renglones.push((std::mem::take(&mut va), lleva, mayor, p));
                            (lleva, mayor) = (0.0, 0.0);
                        }
                        lleva += mide;
                        mayor = mayor.max(letra.cuerpo);
                        match va.last_mut() {
                            Some((junto, l)) if l == letra => junto.push_str(&t),
                            _ => va.push((t, letra.clone())),
                        }
                    }
                }
            }
        }
        let mide = if mayor > 0.0 { mayor } else { p.letra.cuerpo };
        renglones.push((va, lleva, mide, p));
        if renglones.len() > TOPE {
            break;
        }
    }
    renglones
}

/// Escribe unos párrafos en una caja: `x, y, ancho, alto`. Los que no caben a lo ancho pasan de renglón; a lo alto, se salen.
pub(crate) fn escribir(
    s: &mut String,
    parrafos: &[Parrafo],
    caja: [f64; 4],
    alto: Lado,
    pasa: bool,
) {
    let renglones = renglones(parrafos, caja[2], pasa);
    let ocupa: f64 = renglones.iter().map(|r| r.2 * RENGLON).sum();
    let mut y = match alto {
        Lado::Principio => caja[1],
        Lado::Medio => caja[1] + (caja[3] - ocupa) / 2.0,
        Lado::Final => caja[1] + caja[3] - ocupa,
    };
    for (trozos, mide, cuerpo, p) in &renglones {
        let base = y + cuerpo * 0.93;
        y += cuerpo * RENGLON;
        if trozos.iter().all(|(t, _)| t.trim().is_empty()) {
            continue;
        }
        // El hueco del final correría lo que va centrado.
        let sobra = trozos
            .last()
            .map_or(0.0, |(t, l)| l.mide(t) - l.mide(t.trim_end()));
        let mut uno = |x: f64, ancla: &str, t: &str, l: &Letra| {
            let _ = write!(
                s,
                r#"<text xml:space="preserve" x="{}" y="{}" text-anchor="{ancla}" {}>{}</text>"#,
                n(x),
                n(base),
                l.atributos(),
                seguro(t)
            );
        };
        // macOS solo hace caso de la letra que se dice en el propio texto: cada trozo va en el suyo. Si es uno solo, lo coloca
        // él, que sí sabe lo que mide.
        if let [(t, l)] = &trozos[..] {
            let (x, ancla) = match p.lado {
                Lado::Principio => (caja[0] + p.sangra, "start"),
                Lado::Medio => (caja[0] + f64::midpoint(p.sangra, caja[2]), "middle"),
                Lado::Final => (caja[0] + caja[2], "end"),
            };
            uno(x, ancla, t.trim_end(), l);
            continue;
        }
        let mide = mide - sobra;
        let mut x = match p.lado {
            Lado::Principio => caja[0] + p.sangra,
            Lado::Medio => caja[0] + (caja[2] + p.sangra - mide) / 2.0,
            Lado::Final => caja[0] + caja[2] - mide,
        };
        for (t, l) in trozos {
            if !t.trim().is_empty() {
                uno(x, "start", t, l);
            }
            x += l.mide(t);
        }
    }
}

//! Las tablas de Lua en las que KOReader guarda lo de cada libro. Se leen; no se ejecuta nada.

use std::collections::BTreeMap;
use std::iter::Peekable;
use std::str::Chars;

/// Tablas dentro de tablas.
const HONDO: u8 = 32;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Valor {
    Nada,
    Si(bool),
    Numero(f64),
    Texto(String),
    /// Con sus claves de texto y, aparte, las que son un número, en su orden.
    Tabla(BTreeMap<String, Valor>, BTreeMap<i64, Valor>),
}

impl Valor {
    pub(super) fn de(&self, clave: &str) -> Option<&Self> {
        match self {
            Self::Tabla(t, _) => t.get(clave),
            _ => None,
        }
    }

    pub(super) fn numeradas(&self) -> impl Iterator<Item = &Self> {
        let suyas = match self {
            Self::Tabla(_, n) => Some(n.values()),
            _ => None,
        };
        suyas.into_iter().flatten()
    }

    pub(super) fn texto(&self) -> Option<&str> {
        match self {
            Self::Texto(t) => Some(t),
            _ => None,
        }
    }

    pub(super) fn numero(&self) -> Option<f64> {
        match self {
            Self::Numero(n) => Some(*n),
            _ => None,
        }
    }
}

/// La tabla que devuelve un archivo: comentarios, `return` y ella.
pub(super) fn leer(texto: &str) -> Option<Valor> {
    let mut c = texto.chars().peekable();
    saltar(&mut c);
    for esperada in "return".chars() {
        c.next_if_eq(&esperada)?;
    }
    valor(&mut c, HONDO)
}

fn saltar(c: &mut Peekable<Chars<'_>>) {
    loop {
        while c.next_if(|x| x.is_whitespace()).is_some() {}
        if c.peek() != Some(&'-') {
            return;
        }
        // Un menos solo puede ir delante de un número, y eso no se salta.
        let mut mira = c.clone();
        mira.next();
        if mira.peek() != Some(&'-') {
            return;
        }
        while c.next_if(|x| *x != '\n').is_some() {}
    }
}

fn valor(c: &mut Peekable<Chars<'_>>, quedan: u8) -> Option<Valor> {
    saltar(c);
    match *c.peek()? {
        '{' => tabla(c, quedan.checked_sub(1)?),
        '"' | '\'' => cadena(c).map(Valor::Texto),
        '-' | '0'..='9' => {
            let mut n = String::new();
            while let Some(x) = c.next_if(|x| x.is_ascii_alphanumeric() || "+-.".contains(*x)) {
                n.push(x);
            }
            n.parse().ok().map(Valor::Numero)
        }
        _ => {
            let mut palabra = String::new();
            while let Some(x) = c.next_if(|x| x.is_ascii_alphanumeric() || "_./".contains(*x)) {
                palabra.push(x);
            }
            match palabra.as_str() {
                "true" => Some(Valor::Si(true)),
                "false" => Some(Valor::Si(false)),
                // `nil`, y los infinitos, que Lua escribe como una cuenta.
                "" => None,
                _ => Some(Valor::Nada),
            }
        }
    }
}

fn tabla(c: &mut Peekable<Chars<'_>>, quedan: u8) -> Option<Valor> {
    c.next_if_eq(&'{')?;
    let (mut con_nombre, mut numeradas) = (BTreeMap::new(), BTreeMap::new());
    let mut siguiente = 1;
    loop {
        saltar(c);
        if c.next_if_eq(&'}').is_some() {
            return Some(Valor::Tabla(con_nombre, numeradas));
        }
        let clave = if c.next_if_eq(&'[').is_some() {
            let suya = valor(c, quedan)?;
            saltar(c);
            c.next_if_eq(&']')?;
            saltar(c);
            c.next_if_eq(&'=')?;
            suya
        } else {
            siguiente += 1;
            Valor::Numero(f64::from(siguiente - 1))
        };
        let suyo = valor(c, quedan)?;
        match clave {
            Valor::Texto(t) => {
                con_nombre.insert(t, suyo);
            }
            Valor::Numero(n) => {
                numeradas.insert(n as i64, suyo);
            }
            _ => {}
        }
        saltar(c);
        if c.next_if(|x| matches!(x, ',' | ';')).is_none() && c.peek() != Some(&'}') {
            return None;
        }
    }
}

/// Una cadena como la escribe `%q`: un salto de línea va detrás de una barra.
fn cadena(c: &mut Peekable<Chars<'_>>) -> Option<String> {
    let cierre = c.next()?;
    let mut dice = String::new();
    loop {
        match c.next()? {
            x if x == cierre => return Some(dice),
            '\\' => match c.next()? {
                'n' => dice.push('\n'),
                't' => dice.push('\t'),
                'r' => dice.push('\r'),
                x if x.is_ascii_digit() => {
                    let mut n = x.to_digit(10)?;
                    for _ in 0..2 {
                        let Some(d) = c.next_if(char::is_ascii_digit) else {
                            break;
                        };
                        n = n * 10 + d.to_digit(10)?;
                    }
                    // Los de más de un byte van tal cual, así que aquí solo salen signos de control.
                    dice.extend(char::from_u32(n).filter(char::is_ascii));
                }
                x => dice.push(x),
            },
            x => dice.push(x),
        }
    }
}

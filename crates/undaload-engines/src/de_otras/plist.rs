//! Una lista de propiedades de macOS en binario: los ajustes de VLC y el historial de IINA. Foundation no deja ver los
//! enlaces de un archivo guardado con `NSKeyedArchiver`, y con ellos se junta cada vídeo con su fecha.

use std::collections::HashMap;

use crate::Result;

/// Vueltas que se dan como mucho: uno que se contenga a sí mismo no acabaría nunca.
const HONDO: u8 = 24;
/// Valores que se leen en total.
const MAX_VALORES: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Valor {
    Numero(f64),
    Texto(String),
    Lista(Vec<Valor>),
    Dic(HashMap<String, Valor>),
    /// El número de otro valor, en un archivo de `NSKeyedArchiver`.
    Enlace(usize),
    Otro,
}

impl Valor {
    pub(super) fn de(&self, clave: &str) -> Option<&Self> {
        match self {
            Self::Dic(d) => d.get(clave),
            _ => None,
        }
    }

    pub(super) fn numero(&self) -> Option<f64> {
        match self {
            Self::Numero(n) => Some(*n),
            _ => None,
        }
    }

    pub(super) fn texto(&self) -> Option<&str> {
        match self {
            Self::Texto(t) => Some(t),
            _ => None,
        }
    }

    pub(super) fn lista(&self) -> &[Self] {
        match self {
            Self::Lista(l) => l,
            _ => &[],
        }
    }
}

struct Lector<'a> {
    b: &'a [u8],
    /// Dónde empieza cada valor.
    sitios: Vec<usize>,
    /// Lo que mide el número de un valor.
    ancho: usize,
    leidos: usize,
}

fn mal() -> Box<dyn std::error::Error + Send + Sync> {
    t!("no se puede leer: puede ser de otra versión").into()
}

/// Un número escrito con lo más grande delante.
fn entero(b: &[u8], de: usize, cuanto: usize) -> Option<u64> {
    let suyo = b.get(de..de.checked_add(cuanto)?)?;
    (cuanto <= 8).then(|| suyo.iter().fold(0, |n, x| n << 8 | u64::from(*x)))
}

pub(super) fn leer(b: &[u8]) -> Result<Valor> {
    let cola = b
        .len()
        .checked_sub(32)
        .filter(|_| b.starts_with(b"bplist0"));
    let cola = cola.ok_or_else(mal)?;
    let numero = |de: usize, cuanto: usize| {
        entero(b, cola + de, cuanto)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(mal)
    };
    let (salto, ancho) = (numero(6, 1)?, numero(7, 1)?);
    let (cuantos, raiz, tabla) = (numero(8, 8)?, numero(16, 8)?, numero(24, 8)?);
    if !(1..=8).contains(&salto) || !(1..=8).contains(&ancho) || cuantos > b.len() {
        return Err(mal());
    }
    let sitios = (0..cuantos)
        .map(|i| {
            let suyo = entero(b, tabla.checked_add(i * salto)?, salto)?;
            usize::try_from(suyo).ok()
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(mal)?;
    let mut lector = Lector {
        b,
        sitios,
        ancho,
        leidos: 0,
    };
    lector.valor(raiz, HONDO).ok_or_else(mal)
}

impl Lector<'_> {
    fn valor(&mut self, cual: usize, quedan: u8) -> Option<Valor> {
        self.leidos += 1;
        if quedan == 0 || self.leidos > MAX_VALORES {
            return None;
        }
        let i = *self.sitios.get(cual)?;
        let marca = *self.b.get(i)?;
        let (clase, bajo) = (marca >> 4, usize::from(marca & 0x0f));
        Some(match clase {
            0x1 => {
                // Los de dieciséis bytes solo salen con números que aquí no hacen falta.
                let n = entero(self.b, i + 1, 1 << bajo.min(4));
                n.map_or(Valor::Otro, |n| Valor::Numero(n as i64 as f64))
            }
            0x2 | 0x3 => {
                let n = entero(self.b, i + 1, 1 << bajo.min(4))?;
                Valor::Numero(match bajo {
                    2 => f64::from(f32::from_bits(n as u32)),
                    3 => f64::from_bits(n),
                    _ => return Some(Valor::Otro),
                })
            }
            0x5 | 0x6 => {
                let (de, letras) = self.cuanto(i, bajo)?;
                let bytes = letras.checked_mul(if clase == 0x6 { 2 } else { 1 })?;
                let suyo = self.b.get(de..de.checked_add(bytes)?)?;
                Valor::Texto(if clase == 0x5 {
                    String::from_utf8_lossy(suyo).into_owned()
                } else {
                    let (pares, _) = suyo.as_chunks::<2>();
                    let unidades: Vec<u16> =
                        pares.iter().copied().map(u16::from_be_bytes).collect();
                    String::from_utf16_lossy(&unidades)
                })
            }
            0x8 => Valor::Enlace(usize::try_from(entero(self.b, i + 1, bajo + 1)?).ok()?),
            0xa | 0xc => {
                let (de, cuantos) = self.cuanto(i, bajo)?;
                let mut lista = Vec::new();
                for n in 0..cuantos {
                    let suyo = self.enlace(de, n)?;
                    lista.push(self.valor(suyo, quedan - 1)?);
                }
                Valor::Lista(lista)
            }
            0xd => {
                let (de, cuantos) = self.cuanto(i, bajo)?;
                let mut dic = HashMap::new();
                for n in 0..cuantos {
                    let (clave, suyo) = (self.enlace(de, n)?, self.enlace(de, cuantos + n)?);
                    if let Valor::Texto(clave) = self.valor(clave, quedan - 1)? {
                        let suyo = self.valor(suyo, quedan - 1)?;
                        dic.insert(clave, suyo);
                    }
                }
                Valor::Dic(dic)
            }
            _ => Valor::Otro,
        })
    }

    /// Dónde empieza lo que lleva y cuánto es.
    fn cuanto(&self, i: usize, bajo: usize) -> Option<(usize, usize)> {
        let (de, cuantos) = if bajo < 0x0f {
            (i + 1, bajo)
        } else {
            let ancho = 1_usize << (self.b.get(i + 1)? & 0x0f).min(4);
            let n = usize::try_from(entero(self.b, i + 2, ancho)?).ok()?;
            (i + 2 + ancho, n)
        };
        (cuantos <= self.b.len()).then_some((de, cuantos))
    }

    fn enlace(&self, de: usize, n: usize) -> Option<usize> {
        let aqui = de.checked_add(n.checked_mul(self.ancho)?)?;
        usize::try_from(entero(self.b, aqui, self.ancho)?).ok()
    }
}

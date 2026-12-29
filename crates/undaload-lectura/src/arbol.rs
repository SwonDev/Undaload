//! Un XML entero en memoria, con topes, para los formatos que hay que mirar de un lado a otro: los dibujos.

use std::borrow::Cow;

use crate::html::{Pieza, Piezas, atributo};
use crate::{Falla, Res};

const MAX_NODOS: usize = 2_000_000;
const MAX_HONDO: usize = 64;

/// Una etiqueta con las suyas dentro. El nombre va sin prefijo y en minúsculas.
pub(crate) struct Nodo<'a> {
    pub(crate) nombre: Cow<'a, str>,
    pub(crate) atributos: &'a str,
    pub(crate) hijos: Vec<Nodo<'a>>,
    /// Lo escrito delante de cada hijo, y al final lo de detrás del último. Vacío, si no se han pedido las letras.
    pub(crate) letras: Vec<Cow<'a, str>>,
}

impl<'a> Nodo<'a> {
    fn nuevo(nombre: Cow<'a, str>, atributos: &'a str) -> Self {
        Self {
            nombre,
            atributos,
            hijos: Vec::new(),
            letras: Vec::new(),
        }
    }

    pub(crate) fn dice(&self, cual: &str) -> Option<String> {
        atributo(self.atributos, cual).filter(|v| !v.trim().is_empty())
    }

    pub(crate) fn numero(&self, cual: &str) -> Option<f64> {
        numeros(&self.dice(cual)?).first().copied()
    }

    /// El primero que se llame así, a un paso.
    pub(crate) fn hijo(&self, nombre: &str) -> Option<&Self> {
        self.hijos.iter().find(|h| h.nombre == nombre)
    }

    pub(crate) fn todos<'b>(&'b self, nombre: &'b str) -> impl Iterator<Item = &'b Self> {
        self.hijos.iter().filter(move |h| h.nombre == nombre)
    }

    /// Lo escrito delante del hijo `i`.
    pub(crate) fn letras(&self, i: usize) -> &str {
        self.letras.get(i).map_or("", |t| t)
    }
}

/// El XML entero. De uno cortado, lo que haya.
pub(crate) fn leer(marcado: &str, con_letras: bool) -> Res<Nodo<'_>> {
    let mut abiertos = vec![Nodo::nuevo("".into(), "")];
    let mut cuantos = 0;
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                cuantos += 1;
                if cuantos > MAX_NODOS || abiertos.len() > MAX_HONDO {
                    return Err(Falla::Demasiado);
                }
                let suyo = Nodo::nuevo(nombre, atributos);
                match abiertos.last_mut() {
                    Some(padre) if sola => padre.hijos.push(suyo),
                    _ => abiertos.push(suyo),
                }
            }
            Pieza::Cierra(nombre) if abiertos.len() > 1 => {
                if abiertos.last().is_some_and(|a| a.nombre == nombre) {
                    cerrar(&mut abiertos);
                }
            }
            Pieza::Letras(t) if con_letras => {
                if let Some(a) = abiertos.last_mut() {
                    let mut dicho = String::new();
                    crate::entidades::poner(t, &mut dicho);
                    a.escribir(dicho.into());
                }
            }
            Pieza::Tal(t) if con_letras => {
                if let Some(a) = abiertos.last_mut() {
                    a.escribir(t.into());
                }
            }
            _ => {}
        }
    }
    while abiertos.len() > 1 {
        cerrar(&mut abiertos);
    }
    let raiz = abiertos.pop().ok_or(Falla::Danado)?;
    raiz.hijos.into_iter().next().ok_or(Falla::Danado)
}

impl<'a> Nodo<'a> {
    fn escribir(&mut self, t: Cow<'a, str>) {
        let i = self.hijos.len();
        self.letras.resize(i, "".into());
        match self.letras.get_mut(i) {
            Some(ya) => ya.to_mut().push_str(&t),
            None => self.letras.push(t),
        }
    }
}

fn cerrar(abiertos: &mut Vec<Nodo<'_>>) {
    if let Some(suyo) = abiertos.pop()
        && let Some(padre) = abiertos.last_mut()
    {
        padre.hijos.push(suyo);
    }
}

/// Los números de una lista, separados por comas o espacios. Uno imposible corta la lista.
pub(crate) fn numeros(t: &str) -> Vec<f64> {
    t.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|n| !n.is_empty())
        .map_while(|n| n.parse::<f64>().ok().filter(|n| n.is_finite()))
        .map(|n| n.clamp(-1e7, 1e7))
        .collect()
}

pub(crate) type Matriz = [f64; 6];

pub(crate) const IGUAL: Matriz = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Primero `a` y después `b`.
pub(crate) fn junta(a: Matriz, b: Matriz) -> Matriz {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

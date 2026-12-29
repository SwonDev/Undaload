//! Las sílabas grabadas de una voz, y cómo se compone con ellas una que no está.

use std::fmt;

use crate::{Leida, RITMO};

/// Un trozo grabado, en una pista: una sílaba, un diptongo o una vocal con su final.
#[derive(Clone, Debug, PartialEq)]
struct Trozo {
    arranque: Box<str>,
    nucleo: Box<str>,
    coda: Box<str>,
    /// La altura a la que se grabó, en hercios.
    tono: f32,
    /// Muestra donde empieza la vocal.
    vocal: usize,
    /// Muestra donde cambia: de una vocal a la otra o de la vocal al final.
    cambio: usize,
    datos: Vec<f32>,
}

/// Todos los de una voz en un idioma.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Banco {
    trozos: Vec<Trozo>,
}

/// La lista de trozos no casa con el sonido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BancoRoto {
    renglon: usize,
}

impl fmt::Display for BancoRoto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "el renglón {} de la lista de sílabas no se entiende o se sale del sonido",
            self.renglon
        )
    }
}

impl std::error::Error for BancoRoto {}

/// Cuánto se parece lo que va a sonar a lo escrito.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ajuste {
    /// Todo está grabado: su arranque, su vocal o diptongo y su final.
    Justo,
    /// Falta el final o la segunda vocal.
    Casi,
    /// Suena otro arranque u otra vocal.
    Otro,
}

/// Una sílaba lista para sonar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pieza {
    pub tono: f32,
    pub datos: Vec<f32>,
}

/// Lo que se deja oír de la primera vocal antes de pasar a la segunda, y de la vocal antes del final. En muestras de
/// la grabación, que luego va casi al doble de deprisa.
const ANTES_DE_LA_SEGUNDA: usize = RITMO as usize * 26 / 1000;
const ANTES_DEL_FINAL: usize = RITMO as usize * 92 / 1000;
/// Lo que se coge de la unión hacia atrás, para que se oiga el paso de una a otra.
const PASO: usize = RITMO as usize * 22 / 1000;
/// Lo que se oye de una consonante que va delante de otra.
const CONSONANTE: usize = RITMO as usize * 45 / 1000;
/// Lo que se funden dos trozos.
const FUNDE: usize = RITMO as usize * 9 / 1000;

impl Banco {
    /// Los corta de una sola grabación. Cada renglón de la lista: arranque, núcleo y final (o «-»), muestra donde
    /// empieza, cuántas dura, su altura en hercios, y a cuántas muestras empieza la vocal y cambia.
    ///
    /// # Errors
    ///
    /// Si un renglón no se entiende o apunta fuera de la grabación.
    pub fn cortar(lista: &str, sonido: &[f32]) -> Result<Self, BancoRoto> {
        let mut trozos = Vec::new();
        for (n, renglon) in lista.lines().enumerate() {
            if renglon.trim().is_empty() {
                continue;
            }
            trozos.push(uno(renglon, sonido).ok_or(BancoRoto { renglon: n + 1 })?);
        }
        Ok(Self { trozos })
    }

    /// Cuánto se va a parecer una sílaba.
    #[must_use]
    pub fn ajuste(&self, s: &Leida) -> Ajuste {
        let (delante, arranque) = s.arranque.rsplit_once('+').unwrap_or(("", s.arranque));
        let entero = self.hay(arranque, s.nucleo, "").is_some();
        let abre = entero || arranque.is_empty() || self.con(arranque).is_some();
        let grupo = delante
            .split('+')
            .all(|c| c.is_empty() || self.con(c).is_some());
        let nucleo = entero || self.hay("", s.nucleo, "").is_some();
        let coda = s.coda.is_empty()
            || self.hay("", s.cierra, s.coda).is_some()
            || self.con(s.coda).is_some();
        match (abre && grupo, nucleo && coda) {
            (true, true) => Ajuste::Justo,
            (true, false) => Ajuste::Casi,
            _ => Ajuste::Otro,
        }
    }

    fn hay(&self, arranque: &str, nucleo: &str, coda: &str) -> Option<&Trozo> {
        self.trozos
            .iter()
            .find(|t| &*t.arranque == arranque && &*t.nucleo == nucleo && &*t.coda == coda)
    }

    /// Un trozo cualquiera con ese arranque.
    fn con(&self, arranque: &str) -> Option<&Trozo> {
        self.trozos
            .iter()
            .find(|t| &*t.arranque == arranque && t.coda.is_empty())
    }

    /// La sílaba, de una pieza si está grabada así y, si no, compuesta con lo que hay.
    pub(crate) fn montar(&self, s: &Leida) -> Option<Pieza> {
        // «s+t+r»: las de delante solo ponen su consonante.
        let (delante, arranque) = s.arranque.rsplit_once('+').unwrap_or(("", s.arranque));
        let entero = self.hay(arranque, s.nucleo, "");
        let parecido = || {
            let mut este = arranque;
            // De «rr» a «r» y de ahí a «l», hasta dar con uno grabado.
            while let Some((_, otro)) = PARECIDOS.iter().find(|(a, _)| *a == este) {
                este = otro;
                if let Some(trozo) = self.hay(este, s.abre, "") {
                    return Some(trozo);
                }
            }
            None
        };
        let base = entero
            .or_else(|| self.hay(arranque, s.abre, ""))
            .or_else(parecido)
            .or_else(|| self.con(arranque))
            .or_else(|| self.hay("", s.nucleo, ""))
            .or_else(|| self.trozos.first())?;
        let mut pieza = Pieza {
            tono: base.tono,
            datos: base.datos.clone(),
        };
        let mut vocal = base.vocal;
        if entero.is_none()
            && let Some(nucleo) = self.hay("", s.nucleo, "")
        {
            vocal += ANTES_DE_LA_SEGUNDA;
            unir(
                &mut pieza,
                vocal,
                nucleo,
                nucleo.cambio.saturating_sub(PASO).max(nucleo.vocal),
            );
        }
        if !s.coda.is_empty() {
            let hasta = (base.vocal + ANTES_DEL_FINAL).max(vocal + PASO);
            if let Some(junta) = self.hay("", s.cierra, s.coda) {
                unir(
                    &mut pieza,
                    hasta,
                    junta,
                    junta.cambio.saturating_sub(PASO).max(junta.vocal),
                );
            } else if let Some(suelta) = self.con(s.coda) {
                // No está grabada al final: se le pone la consonante de cuando empieza.
                let solo = Trozo {
                    datos: suelta.datos[..suelta.vocal].to_vec(),
                    ..suelta.clone()
                };
                unir(&mut pieza, hasta + PASO, &solo, 0);
            }
        }
        for consonante in delante.rsplit('+').filter(|c| !c.is_empty()) {
            if let Some(suelta) = self.con(consonante) {
                anteponer(&mut pieza, suelta);
            }
        }
        Some(pieza)
    }
}

/// Cuando no hay grupo grabado con esa vocal, el arranque que más se le parece.
const PARECIDOS: &[(&str, &str)] = &[
    ("tr", "t"),
    ("pr", "p"),
    ("br", "b"),
    ("kr", "k"),
    ("gr", "g"),
    ("kl", "k"),
    ("bl", "b"),
    ("pl", "p"),
    ("fr", "f"),
    ("fl", "f"),
    ("gl", "g"),
    ("dr", "d"),
    ("ñ", "n"),
    ("rr", "r"),
    ("r", "l"),
    ("d", "t"),
    ("g", "k"),
    ("j", "k"),
    ("y", "l"),
    ("f", "p"),
];

/// Corta la pieza en `hasta` y sigue con el trozo por `desde`.
fn unir(pieza: &mut Pieza, hasta: usize, trozo: &Trozo, desde: usize) {
    // Al leer el trozo a este paso queda a la altura de la pieza.
    let paso = pieza.tono / trozo.tono;
    let hasta = hasta.min(pieza.datos.len());
    let funde = FUNDE.min(hasta);
    let antes = &pieza.datos[hasta - funde..hasta];
    // Que las dos ondas suban y bajen a la vez: se prueba dentro de un periodo y se queda la que más coincide.
    let periodo = (RITMO as f32 / trozo.tono) as usize;
    let igual = |d: usize| -> f32 {
        let lee = |i: usize| entre(&trozo.datos, (desde + d) as f32 + i as f32 * paso);
        (0..funde).step_by(4).map(|i| antes[i] * lee(i)).sum()
    };
    let corre = (0..periodo)
        .step_by(6)
        .max_by(|&a, &b| igual(a).total_cmp(&igual(b)))
        .unwrap_or(0);
    let desde = (desde + corre) as f32;
    let quedan = ((trozo.datos.len() as f32 - desde) / paso).max(0.0) as usize;
    pieza.datos.truncate(hasta);
    for i in 0..quedan {
        let nueva = entre(&trozo.datos, desde + i as f32 * paso);
        if i < funde {
            let va = (i as f32 + 0.5) / funde as f32;
            let vieja = &mut pieza.datos[hasta - funde + i];
            *vieja = *vieja * (1.0 - va) + nueva * va;
        } else {
            pieza.datos.push(nueva);
        }
    }
}

/// Pone delante lo último de una consonante, fundido con lo que ya hay.
fn anteponer(pieza: &mut Pieza, trozo: &Trozo) {
    let consonante = &trozo.datos[trozo.vocal.saturating_sub(CONSONANTE)..trozo.vocal];
    let funde = FUNDE.min(consonante.len()).min(pieza.datos.len());
    let solas = consonante.len() - funde;
    for (i, m) in consonante[solas..].iter().enumerate() {
        let va = (i as f32 + 0.5) / funde as f32;
        pieza.datos[i] = m * (1.0 - va) + pieza.datos[i] * va;
    }
    pieza
        .datos
        .splice(0..0, consonante[..solas].iter().copied());
}

fn entre(datos: &[f32], donde: f32) -> f32 {
    let i = donde as usize;
    let a = datos.get(i).copied().unwrap_or(0.0);
    let b = datos.get(i + 1).copied().unwrap_or(0.0);
    a + (b - a) * (donde - i as f32)
}

fn uno(renglon: &str, sonido: &[f32]) -> Option<Trozo> {
    let mut partes = renglon.split_whitespace();
    let mut nombre = || {
        partes
            .next()
            .map(|n| Box::from(if n == "-" { "" } else { n }))
    };
    let (arranque, nucleo, coda) = (nombre()?, nombre()?, nombre()?);
    let desde: usize = partes.next()?.parse().ok()?;
    let cuantas: usize = partes.next()?.parse().ok()?;
    let tono: f32 = partes.next()?.parse().ok()?;
    let vocal: usize = partes.next()?.parse().ok()?;
    let cambio: usize = partes.next()?.parse().ok()?;
    let datos = sonido.get(desde..desde.checked_add(cuantas)?)?.to_vec();
    let vale = (60.0..2000.0).contains(&tono) && vocal < cuantas && cambio < cuantas;
    vale.then_some(Trozo {
        arranque,
        nucleo,
        coda,
        tono,
        vocal,
        cambio,
        datos,
    })
}

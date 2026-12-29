//! La música de la frase: a qué altura, cuándo y cuánto suena cada sílaba.

use crate::{Final, Frase, Leida, Pausa, Tono};

/// Cómo está Undine al decirlo. Cambia el tono, el ritmo y cuánto sube y baja.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Animo {
    #[default]
    Tranquila,
    Contenta,
    /// Una celebración.
    Entusiasmada,
    /// Algo no ha salido.
    Apenada,
    Curiosa,
}

/// La manera de hablar de una voz: lo que la distingue además del timbre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caracter {
    /// Su altura de siempre, en hercios.
    pub tono: f32,
    /// Lo que dura una sílaba normal, en segundos.
    pub silaba: f32,
    /// Cuánto sube y baja al hablar: 1 es lo corriente.
    pub vaiven: f32,
    /// Lo que salta sola de una sílaba a otra, en semitonos.
    pub brinco: f32,
    /// Cuánto se funde una sílaba con la siguiente, en segundos.
    pub ligado: f32,
    /// Si cae siempre en notas de una escala, y entonces parece que canta.
    pub escala: Option<&'static [i32]>,
}

/// Una sílaba con su sitio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Nota {
    pub silaba: Leida,
    /// Cuándo empieza, en segundos.
    pub cuando: f32,
    /// Lo que dura, con lo que se funde con la siguiente.
    pub dura: f32,
    /// Hercios al empezar y al acabar.
    pub desde: f32,
    pub hasta: f32,
    pub fuerza: f32,
    /// Lo que tarda en apagarse.
    pub apaga: f32,
}

/// Azar repetible, sin dependencias (SplitMix64).
pub(crate) struct Azar(pub u64);

impl Azar {
    pub fn uno(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Entre −1 y 1.
    pub fn vaiven(&mut self) -> f32 {
        (self.uno() >> 40) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// Lo que cambia el ánimo: semitonos, ritmo y vaivén.
fn del_animo(animo: Animo) -> (f32, f32, f32) {
    match animo {
        Animo::Tranquila => (0.0, 1.0, 1.0),
        Animo::Contenta => (1.5, 0.95, 1.2),
        Animo::Entusiasmada => (3.0, 0.88, 1.55),
        Animo::Apenada => (-2.0, 1.2, 0.7),
        Animo::Curiosa => (0.8, 1.0, 1.25),
    }
}

/// Por dónde empieza cada tono y cuánto cambia, en semitonos.
fn del_tono(tono: Tono, al_final: bool) -> Option<(f32, f32)> {
    match tono {
        Tono::Libre => None,
        Tono::Alto => Some((3.0, 0.0)),
        Tono::Sube => Some((-1.5, 4.5)),
        // Entero, baja y vuelve; en medio de una frase se queda abajo.
        Tono::Bajo if al_final => Some((-4.0, 1.5)),
        Tono::Bajo => Some((-3.0, -1.5)),
        Tono::Cae => Some((4.0, -7.0)),
        Tono::Suelto => Some((-0.5, -1.0)),
    }
}

/// La pausa de una coma.
const COMA: f32 = 0.09;
/// Lo que se alarga la última.
const ULTIMA: f32 = 1.7;
/// Lo que se alarga la que lleva el acento.
const FUERTE: f32 = 1.16;
/// Lo que se alarga la que acaba en consonante, para que se oiga.
const CON_CODA: f32 = 1.1;
/// Lo que se guarda del tope para que la última se apague.
const COLA: f32 = 0.06;

/// La música de una frase, sin pasar de esos segundos.
pub(crate) fn entonar(
    frase: &Frase,
    c: &Caracter,
    animo: Animo,
    semilla: u64,
    tope: f32,
) -> Vec<Nota> {
    let (sube, ritmo, abre) = del_animo(animo);
    let mut azar = Azar(semilla);
    let dura = |i: usize, ultima: usize| {
        let s = frase.silabas[i];
        let larga = if i == ultima {
            ULTIMA
        } else if s.fuerte {
            FUERTE
        } else {
            1.0
        };
        let pausa = if s.despues == Pausa::Coma && i != ultima {
            COMA
        } else {
            0.0
        };
        let larga = if s.tono == Tono::Suelto && i != ultima {
            larga * 0.8
        } else {
            larga
        };
        let larga = if s.coda.is_empty() {
            larga
        } else {
            larga * CON_CODA
        };
        (c.silaba * ritmo * larga, pausa)
    };
    let (cuantas, acaba) = que_cabe(frase, tope, |hasta| {
        (0..=hasta)
            .map(|i| dura(i, hasta))
            .map(|(d, p)| d + p)
            .sum::<f32>()
            + COLA
            + c.ligado
    });
    let ultima = cuantas - 1;
    // La última con acento: ahí cambia el tono de una pregunta o de una exclamación.
    let clave = (0..cuantas)
        .rev()
        .find(|&i| frase.silabas[i].fuerte)
        .unwrap_or(ultima);

    let mut notas = Vec::with_capacity(cuantas);
    let mut cuando = 0.0;
    for (i, s) in frase.silabas[..cuantas].iter().enumerate() {
        let va = if ultima == 0 {
            0.5
        } else {
            i as f32 / ultima as f32
        };
        // Al hablar se empieza arriba y se va bajando.
        let mut alto = 1.6 - 3.2 * va + if s.fuerte { 2.2 } else { 0.0 };
        let mut resbala = if s.fuerte { 0.5 } else { -0.3 };
        match acaba {
            Final::Pregunta => {
                alto += 1.6 * va;
                if i >= clave {
                    let falta = if ultima == clave {
                        1.0
                    } else {
                        (i - clave) as f32 / (ultima - clave) as f32
                    };
                    alto = -0.8 + 5.2 * falta;
                }
                if i == ultima {
                    resbala = 3.6;
                }
            }
            Final::Exclama => {
                if i == clave {
                    alto += 3.4;
                    resbala = 1.2;
                }
                if i == ultima {
                    resbala = -2.6;
                }
            }
            Final::Cuenta if i == ultima => {
                alto -= 1.2;
                resbala = -2.0;
            }
            Final::Sigue if i == ultima => {
                alto = 0.6;
                resbala = 0.4;
            }
            Final::Cuenta | Final::Sigue => {}
        }
        if s.despues == Pausa::Coma && i != ultima {
            alto += 1.0;
            resbala = 1.4;
        }
        // En chino el tono es parte de la palabra: la frase solo lo mueve un poco.
        let suyo = del_tono(s.tono, i == ultima);
        if let Some((desde, cambia)) = suyo {
            alto = alto * 0.3 + desde;
            resbala = cambia
                + if i == ultima && acaba == Final::Pregunta {
                    1.5
                } else {
                    0.0
                };
        }
        let mut semitonos = alto * c.vaiven * abre + azar.vaiven() * c.brinco;
        if let Some(escala) = c.escala {
            semitonos = a_la_escala(semitonos, escala);
            if suyo.is_none() {
                resbala *= 0.35;
            }
        }
        let desde = c.tono * (2f32).powf((semitonos + sube) / 12.0);
        let hasta = desde * (2f32).powf(resbala * c.vaiven / 12.0);
        let (larga, pausa) = dura(i, ultima);
        let larga = larga * (1.0 + 0.06 * azar.vaiven() * f32::from(u8::from(i != ultima)));
        let suelta = i == ultima || pausa > 0.0;
        notas.push(Nota {
            silaba: *s,
            cuando,
            dura: larga + c.ligado,
            desde,
            hasta,
            fuerza: (if s.fuerte { 1.0 } else { 0.8 })
                * (1.0 - 0.14 * va)
                * (1.0 + 0.05 * azar.vaiven()),
            apaga: if suelta {
                larga * 0.55
            } else {
                c.ligado.max(0.012) * 1.6
            },
        });
        cuando += larga + pausa;
    }
    notas
}

/// Cuántas sílabas caben. Si no caben todas se corta donde acaba una palabra, mejor en una coma, y queda en el aire.
fn que_cabe(frase: &Frase, segundos: f32, mide: impl Fn(usize) -> f32) -> (usize, Final) {
    let todas = frase.silabas.len();
    // El 6 % es lo que puede alargarlas el azar.
    let cabe = |cuantas: usize| mide(cuantas - 1) * 1.06 <= segundos;
    if cabe(todas) {
        return (todas, frase.acaba);
    }
    let tope = (1..todas).rev().find(|&n| cabe(n)).unwrap_or(1);
    let en = |que: Pausa, desde: usize| {
        (desde..=tope)
            .rev()
            .find(|&n| frase.silabas[n - 1].despues == que)
    };
    let cuantas = en(Pausa::Coma, tope / 2 + 1)
        .or_else(|| en(Pausa::Palabra, 1))
        .unwrap_or(tope);
    // Una pregunta larga sigue sonando a pregunta.
    let acaba = match frase.acaba {
        Final::Pregunta => Final::Pregunta,
        Final::Exclama => Final::Exclama,
        Final::Cuenta | Final::Sigue => Final::Sigue,
    };
    (cuantas, acaba)
}

fn a_la_escala(semitonos: f32, escala: &[i32]) -> f32 {
    let octava = (semitonos / 12.0).floor();
    let dentro = semitonos - octava * 12.0;
    let cerca = escala
        .iter()
        .map(|&n| n as f32)
        .chain([12.0])
        .min_by(|a, b| (a - dentro).abs().total_cmp(&(b - dentro).abs()));
    octava * 12.0 + cerca.unwrap_or(dentro)
}

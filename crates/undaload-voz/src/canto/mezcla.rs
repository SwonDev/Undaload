//! Encadenar las sílabas: cada una a su altura, a su hora y sin chasquidos.

use super::banco::Banco;
use super::entona::Nota;
use crate::{RITMO, TOPE};

/// Lo que tarda en entrar cada una: quita el chasquido sin comerse la consonante.
const ENTRA: f32 = 0.002;
/// De aquí no pasa nada, ni sumando dos que se funden.
const TECHO: f32 = 0.84;

pub(crate) fn encadenar(banco: &Banco, notas: &[Nota]) -> Vec<f32> {
    let mut salida: Vec<f32> = Vec::new();
    for nota in notas {
        let Some(silaba) = banco.montar(&nota.silaba) else {
            continue;
        };
        let desde = (nota.cuando * RITMO as f32) as usize;
        let cuantas = (nota.dura * RITMO as f32) as usize;
        if salida.len() < desde + cuantas {
            salida.resize(desde + cuantas, 0.0);
        }
        // Dónde se lee la grabación: más deprisa, más agudo.
        let mut donde = 0.0f64;
        for i in 0..cuantas {
            let Some(muestra) = leer(&silaba.datos, donde) else {
                break;
            };
            let va = i as f32 / cuantas as f32;
            let tono = nota.desde + (nota.hasta - nota.desde) * va * va;
            donde += f64::from(tono / silaba.tono);
            let t = i as f32 / RITMO as f32;
            // Lo que queda, de la nota o de la grabación: por donde acabe antes, se apaga.
            let queda_grabado =
                (silaba.datos.len() as f64 - donde) as f32 / (tono / silaba.tono) / RITMO as f32;
            let queda = (nota.dura - t).min(queda_grabado).max(0.0);
            salida[desde + i] +=
                muestra * nota.fuerza * suave(t / ENTRA) * suave(queda / nota.apaga);
        }
    }
    // Si a la última le sobra sitio, no se espera callando.
    let acaba = salida.iter().rposition(|m| *m != 0.0).map_or(0, |i| i + 1);
    salida.truncate(acaba.min((TOPE * RITMO as f32) as usize));
    for m in &mut salida {
        *m = techo(*m);
    }
    salida
}

/// De 0 a 1 sin esquinas.
fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Deja igual lo que cabe y dobla lo que se pasa.
fn techo(x: f32) -> f32 {
    let codo = TECHO * 0.75;
    if x.abs() <= codo {
        return x;
    }
    let sobra = (x.abs() - codo) / (TECHO - codo);
    x.signum() * (codo + (TECHO - codo) * sobra.tanh())
}

/// La muestra que hay entre dos, con una curva por las cuatro de alrededor (Hermite).
fn leer(datos: &[f32], donde: f64) -> Option<f32> {
    let i = donde as usize;
    let b = *datos.get(i)?;
    let a = if i == 0 { b } else { datos[i - 1] };
    let c = datos.get(i + 1).copied().unwrap_or(0.0);
    let d = datos.get(i + 2).copied().unwrap_or(0.0);
    let t = (donde - i as f64) as f32;
    let (c1, c2) = (0.5 * (c - a), a - 2.5 * b + 2.0 * c - 0.5 * d);
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    Some(((c3 * t + c2) * t + c1) * t + b)
}

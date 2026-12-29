//! Cuentas sueltas: la hora, el azar y las curvas del ecualizador.

use std::time::{SystemTime, UNIX_EPOCH};

use undaload_reproductor::BANDAS;

use super::Ajustes;

/// Segundos Unix.
pub fn ahora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().cast_signed())
}

/// Un número cualquiera menor que `n`.
pub(super) fn al_azar(n: usize) -> usize {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()));
    // Los nanosegundos seguidos se parecen: se revuelven.
    let revuelto = nanos.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20;
    (revuelto % n.max(1) as u64) as usize
}

textos! { /// Las curvas que trae la app, en decibelios por banda.
pub const CURVAS: [(&str, [f32; BANDAS.len()]); 7] = [
    (t!("Plana"), [0.0; BANDAS.len()]),
    (
        t!("Más graves"),
        [5.0, 4.5, 3.5, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        t!("Más agudos"),
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.0, 4.5],
    ),
    (
        t!("Voz"),
        [-4.0, -3.0, -1.5, 0.5, 2.5, 3.5, 3.0, 1.5, 0.0, -1.0],
    ),
    (
        t!("Volumen bajo"),
        [6.0, 4.5, 2.0, 0.0, -0.5, 0.0, 0.5, 2.0, 3.5, 4.0],
    ),
    (
        t!("Altavoz pequeño"),
        [-6.0, -3.0, 2.5, 3.0, 1.0, 0.0, 0.0, 1.0, 1.5, 1.0],
    ),
    (
        t!("De noche"),
        [-6.0, -4.5, -2.0, 0.0, 1.0, 1.5, 1.0, 0.0, -1.5, -3.0],
    ),
]; }

/// Cómo se llama la curva puesta; nada si se ha tocado a mano.
pub fn curva_puesta(a: &Ajustes) -> Option<&str> {
    let igual =
        |b: &[f32; BANDAS.len()]| b.iter().zip(&a.bandas).all(|(x, y)| (x - y).abs() < 0.05);
    let suyas = a.curvas.iter().find(|(_, b)| igual(b));
    suyas
        .map(|(n, _)| n.as_str())
        .or_else(|| CURVAS.iter().find(|(_, b)| igual(b)).map(|(n, _)| *n))
}

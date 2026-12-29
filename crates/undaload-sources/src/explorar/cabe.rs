//! ¿Cabe en este Mac? Es una cuenta con lo que ocupa el modelo y la memoria que hay, y así se dice: lo que
//! manda de verdad es el programa que lo abra y lo que haya abierto.

use super::Clase;

/// Lo que hay que saber de este Mac.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Equipo {
    /// Memoria, en GiB.
    pub memoria_gib: f64,
}

/// ¿Cabe?
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encaje {
    /// Con sitio para lo demás.
    Bien,
    /// Cabe, cerrando otras cosas.
    Justo,
    /// No.
    No,
    /// Ocupa poco, pero va con otro modelo, que es el que cuenta.
    ConSuBase,
    /// No se sabe lo que ocupa, o la memoria de este Mac.
    NoSeSabe,
}

impl Encaje {
    /// Dicho a la persona.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::Bien => "Cabe en tu Mac",
            Self::Justo => "Cabe justo en tu Mac",
            Self::No => "Pide más memoria de la que tiene tu Mac",
            Self::ConSuBase => "Ocupa poco; cuenta el modelo con el que se usa",
            Self::NoSeSabe => "No se sabe si cabe",
        }
    }
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Parte de la memoria que un modelo puede ocupar sin estorbar a lo demás.
const HOLGADO: f64 = 0.5;

/// Lo más que macOS deja usar a la gráfica: dos tercios, y tres cuartos si hay más de 36 GiB.
fn tope(equipo: Equipo) -> f64 {
    equipo.memoria_gib
        * if equipo.memoria_gib > 36.0 {
            0.75
        } else {
            0.667
        }
}

/// Lo que hace falta además del modelo, en GiB: la conversación, o la imagen que se está haciendo.
fn aparte(clase: Clase) -> f64 {
    match clase {
        Clase::Chat => 1.0,
        Clase::Imagen | Clase::TresD | Clase::Adultos => 1.5,
        Clase::Video => 3.0,
        _ => 0.5,
    }
}

/// ¿Cabe en este Mac un modelo de esa clase que ocupa `bytes`?
#[must_use]
pub fn encaje(clase: Clase, bytes: Option<u64>, equipo: Equipo) -> Encaje {
    if clase.es_complemento() {
        return Encaje::ConSuBase;
    }
    let Some(bytes) = bytes.filter(|b| *b > 0 && equipo.memoria_gib > 0.0) else {
        return Encaje::NoSeSabe;
    };
    let pide = bytes as f64 / GIB + aparte(clase);
    if pide <= equipo.memoria_gib * HOLGADO {
        Encaje::Bien
    } else if pide <= tope(equipo) {
        Encaje::Justo
    } else {
        Encaje::No
    }
}

/// Lo que ocupa un modelo de conversación de tantos millones de parámetros, comprimido a unos 4 bits por
/// número, que es como se usan en casa.
#[must_use]
pub fn comprimido(millones: f64) -> u64 {
    (millones * 1e6 * 0.61) as u64
}

/// Los parámetros, en miles de millones, del modelo de conversación más grande que cabe.
#[must_use]
pub fn mayor_que_cabe(equipo: Equipo) -> u32 {
    let gib = (tope(equipo) - aparte(Clase::Chat)).max(0.5);
    (gib * GIB / 0.61 / 1e9).floor().max(1.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn se_dice_segun_la_memoria_y_la_clase() {
        let mac = |memoria_gib| Equipo { memoria_gib };
        let chat = |gb, m| encaje(Clase::Chat, Some(gb * GB), mac(m));
        assert_eq!(chat(5, 24.0), Encaje::Bien);
        assert_eq!(chat(14, 24.0), Encaje::Justo);
        assert_eq!(chat(18, 24.0), Encaje::No);
        assert_eq!(chat(18, 64.0), Encaje::Bien);
        assert_eq!(chat(5, 8.0), Encaje::No);
        assert_eq!(encaje(Clase::Chat, None, mac(24.0)), Encaje::NoSeSabe);
        assert_eq!(encaje(Clase::Chat, Some(GB), mac(0.0)), Encaje::NoSeSabe);
        assert_eq!(encaje(Clase::Lora, Some(GB), mac(8.0)), Encaje::ConSuBase);
    }

    #[test]
    fn lo_que_se_pregunta_y_lo_que_se_dice_van_a_una() {
        for memoria_gib in [8.0, 16.0, 24.0, 36.0, 64.0, 128.0] {
            let mac = Equipo { memoria_gib };
            let mayor = f64::from(mayor_que_cabe(mac)) * 1000.0;
            assert_ne!(
                encaje(Clase::Chat, Some(comprimido(mayor)), mac),
                Encaje::No
            );
            let otro = comprimido(mayor + 1000.0);
            assert_eq!(
                encaje(Clase::Chat, Some(otro), mac),
                Encaje::No,
                "{memoria_gib}"
            );
        }
    }
}

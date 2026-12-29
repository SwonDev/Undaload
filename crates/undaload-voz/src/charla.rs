//! Cuánto habla Undine: cada vez menos si la conversación sigue, para que no canse.

use crate::Medida;

/// Por qué iba a hablar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// Contesta a la persona.
    Contesta,
    /// Le pregunta algo que tiene que contestar.
    Pregunta,
    /// No ha salido lo que la persona acaba de pedir.
    NoSale,
    /// Saluda al abrirla.
    Saluda,
    /// Celebra algo.
    Celebra,
}

/// Lo que lleva hablado.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Charla {
    /// Cuándo habló la última vez, en segundos.
    ultima: Option<f64>,
    /// Cuándo saludó.
    saludo: Option<f64>,
    /// Las respuestas seguidas que lleva.
    seguidas: u32,
}

/// Sin hablar todo esto, vuelve a empezar con la voz entera.
const DESCANSO: f64 = 120.0;
/// Entre un saludo y otro.
const ENTRE_SALUDOS: f64 = 600.0;

impl Charla {
    /// Cuánto dice ahora, o nada. Y se lo apunta.
    pub fn toca(&mut self, motivo: Motivo, ahora: f64) -> Option<Medida> {
        if self.ultima.is_none_or(|u| ahora - u >= DESCANSO) {
            self.seguidas = 0;
        }
        let medida = match motivo {
            Motivo::Saluda if self.saludo.is_some_and(|u| ahora - u < ENTRE_SALUDOS) => {
                return None;
            }
            Motivo::Saluda => {
                self.saludo = Some(ahora);
                return Some(Medida::Frase);
            }
            // Hay que enterarse: entera, y sin gastar turno.
            Motivo::Pregunta | Motivo::NoSale | Motivo::Celebra => Medida::Frase,
            Motivo::Contesta => {
                self.seguidas += 1;
                match self.seguidas {
                    1 => Medida::Frase,
                    2 | 3 => Medida::Trozo,
                    _ => Medida::Poco,
                }
            }
        };
        self.ultima = Some(ahora);
        Some(medida)
    }

    /// Lo que baja la voz cuando dice [`Medida::Poco`], en decibelios. Poco a poco: de golpe parecería un fallo.
    #[must_use]
    pub fn baja(&self) -> f32 {
        if self.seguidas > 4 { 6.0 } else { 3.0 }
    }
}

/// Lo que hace sola, sin que nadie se lo pida: bostezar, tararear. Se oye muy de vez en cuando.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ratos {
    /// Cuándo se oyeron los de la última hora.
    oidos: Vec<f64>,
}

/// Como mucho estos en una hora, y con esto entre uno y otro.
const POR_HORA: usize = 2;
const ENTRE: f64 = 900.0;

impl Ratos {
    /// ¿Se puede oír otro? Si dice que sí, se lo apunta.
    pub fn toca(&mut self, ahora: f64) -> bool {
        self.oidos.retain(|t| ahora - t < 3600.0);
        let vale =
            self.oidos.len() < POR_HORA && self.oidos.last().is_none_or(|t| ahora - t >= ENTRE);
        if vale {
            self.oidos.push(ahora);
        }
        vale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habla_menos_cuanto_mas_se_charla() {
        let mut c = Charla::default();
        let mut dice = |motivo, ahora| c.toca(motivo, ahora);
        assert_eq!(dice(Motivo::Contesta, 0.0), Some(Medida::Frase));
        assert_eq!(dice(Motivo::Contesta, 20.0), Some(Medida::Trozo));
        assert_eq!(dice(Motivo::Contesta, 40.0), Some(Medida::Trozo));
        assert_eq!(
            dice(Motivo::Contesta, 60.0),
            Some(Medida::Poco),
            "desde la cuarta, muy poco"
        );
        assert_eq!(
            dice(Motivo::Pregunta, 80.0),
            Some(Medida::Frase),
            "si pregunta, entera"
        );
        assert_eq!(dice(Motivo::Contesta, 100.0), Some(Medida::Poco));
        assert_eq!(
            dice(Motivo::Contesta, 221.0),
            Some(Medida::Frase),
            "tras dos minutos callada, de nuevo"
        );
    }

    #[test]
    fn baja_la_voz_poco_a_poco() {
        let mut c = Charla::default();
        let mut baja = Vec::new();
        for n in 0..6 {
            if c.toca(Motivo::Contesta, f64::from(n) * 20.0) == Some(Medida::Poco) {
                baja.push(c.baja());
            }
        }
        assert_eq!(baja, [3.0, 6.0, 6.0]);
    }

    #[test]
    fn saluda_una_vez_cada_diez_minutos() {
        let mut c = Charla::default();
        assert!(c.toca(Motivo::Saluda, 5.0).is_some());
        assert_eq!(c.toca(Motivo::Saluda, 500.0), None);
        assert!(c.toca(Motivo::Saluda, 606.0).is_some());
        assert_eq!(
            c.toca(Motivo::Contesta, 607.0),
            Some(Medida::Frase),
            "saludar no gasta turno"
        );
    }

    #[test]
    fn sola_se_la_oye_dos_veces_por_hora() {
        let mut r = Ratos::default();
        let oidos: Vec<u32> = (0..240).filter(|m| r.toca(f64::from(*m) * 60.0)).collect();
        assert_eq!(oidos, [0, 15, 60, 75, 120, 135, 180, 195]);
    }
}

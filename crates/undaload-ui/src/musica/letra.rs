//! La letra de lo que suena: de dónde sale y por qué verso va.

use undaload_engines::musica::Letra;

/// De dónde ha salido una letra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeDonde {
    /// Un `.lrc` junto a la canción.
    AlLado,
    /// Venía dentro.
    Dentro,
}

/// La letra puesta.
#[derive(Clone, Debug, Default)]
pub struct Letrero {
    /// Se está buscando.
    pub buscando: bool,
    /// Entera, si la hay.
    pub letra: Letra,
    /// De dónde.
    pub de: Option<DeDonde>,
    /// El verso por el que va.
    pub verso: Option<usize>,
}

impl Letrero {
    /// Se coloca en ese segundo. Dice si ha cambiado de verso y cuánto falta para el siguiente.
    pub(crate) fn latir(&mut self, segundo: f64) -> (bool, Option<f64>) {
        let verso = self.letra.en(segundo);
        let cambia = std::mem::replace(&mut self.verso, verso) != verso;
        (cambia, self.letra.cambia(segundo).map(|t| t - segundo))
    }

    /// El verso que se canta ahora, si dice algo.
    pub fn ahora(&self) -> Option<&str> {
        let v = self.letra.0.get(self.verso?)?;
        Some(v.texto.as_str()).filter(|t| !t.is_empty())
    }

    /// No hay ninguna.
    pub fn vacio(&self) -> bool {
        self.letra.0.is_empty()
    }
}

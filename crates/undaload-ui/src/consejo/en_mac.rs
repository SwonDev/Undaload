//! Cómo va en este Mac lo que se aconseja: para qué procesador es y si hace falta Rosetta.

use std::collections::HashSet;

use undaload_sistema::Arquitectura;
use undaload_sources::abierto;
use undaload_sources::abierto::Procesador;
use undaload_sources::source::SourceKind;

use crate::state::Resultado;

/// Lo que se dice de un juego o un programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnMac {
    Funciona,
    /// Es para Intel y en este Mac no hay con qué abrirlo.
    FaltaRosetta,
    /// Nadie dice para qué procesador es.
    SinDecir,
}

impl EnMac {
    pub fn frase(self) -> &'static str {
        match self {
            Self::Funciona => t!("Funciona en tu Mac"),
            Self::FaltaRosetta => t!("Necesita instalar Rosetta"),
            Self::SinDecir => t!("Para Mac"),
        }
    }
}

/// El Mac en el que se va a abrir.
#[derive(Clone, Debug)]
pub(super) struct EsteMac {
    pub procesador: Arquitectura,
    /// Los de Homebrew que solo se publican para Intel.
    pub solo_intel: HashSet<String>,
    pub abre_los_de_intel: fn() -> bool,
}

impl EsteMac {
    fn para_cual(&self, r: &Resultado) -> Option<Procesador> {
        match &r.proyecto {
            Some(p) if p.forja == SourceKind::HomebrewCasks => {
                Some(if self.solo_intel.contains(&p.id) {
                    Procesador::Intel
                } else {
                    Procesador::Universal
                })
            }
            _ => abierto::procesador(&r.hit.title),
        }
    }

    /// Lo que está hecho para este procesador, primero; lo que no se puede abrir de ninguna manera, nada.
    pub fn preferencia(&self, r: &Resultado) -> Option<u8> {
        match (self.para_cual(r), self.procesador) {
            (None, _) => Some(1),
            (Some(Procesador::Intel), Arquitectura::Arm64) => Some(0),
            (Some(Procesador::Apple), Arquitectura::X86_64) => None,
            _ => Some(2),
        }
    }

    pub fn como_va(&self, r: &Resultado) -> EnMac {
        match self.preferencia(r) {
            Some(1) | None => EnMac::SinDecir,
            Some(0) if !(self.abre_los_de_intel)() => EnMac::FaltaRosetta,
            Some(_) => EnMac::Funciona,
        }
    }
}

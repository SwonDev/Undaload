//! La ola que va de un aparato a otro mientras se manda algo (`paso.wgsl`).

use std::cell::Cell;
use std::sync::LazyLock;

use rune::{Color, El, ElementShader, Live, ShaderSpec, ShaderUniforms, el};

use super::Lienzo;
use crate::state::State;

pub(crate) static PASO: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("paso.wgsl")));

/// Celda de los puntos.
const CELDA: f32 = 3.0;
/// En una captura el tiempo no corre: este es un momento en que la ola se entiende.
const RETRATO: f32 = 3.4;

/// El tiempo de la ola. Solo corre mientras pasa algo y se está viendo.
pub struct Paso {
    tiempo: Live<f32>,
    antes: Option<f64>,
    puesta: Cell<bool>,
}

impl Default for Paso {
    fn default() -> Self {
        Self {
            tiempo: Live::new(RETRATO),
            antes: None,
            puesta: Cell::new(false),
        }
    }
}

impl Paso {
    /// Avanza hasta `ahora`. Dice si hace falta otro fotograma.
    #[must_use]
    pub(crate) fn avanzar(&mut self, ahora: f64, visible: bool, calma: bool) -> bool {
        if !self.puesta.get() || !visible || calma {
            self.antes = None;
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        self.tiempo.set((self.tiempo.get() + dt) % 1_000.0);
        true
    }

    /// Empieza otra vista: nadie la ha puesto todavía.
    pub(crate) fn otra_vista(&self) {
        self.puesta.set(false);
    }
}

/// Qué hace la ola.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hace {
    /// Nada: agua en calma.
    Nada,
    /// Va y viene, a ver si alguien contesta.
    Busca,
    /// Lleva algo al otro aparato, y ha pasado esta parte.
    Va(f32),
    /// Lo trae.
    Viene(f32),
}

/// La ola, a lo ancho de lo que haya.
pub(super) fn ola(s: &State, l: &Lienzo, alto: f32, hace: Hace) -> El {
    let viva = hace != Hace::Nada;
    let (pasado, viene) = match hace {
        Hace::Nada | Hace::Busca => (0.0, false),
        Hace::Va(pasado) => (pasado, false),
        Hace::Viene(pasado) => (pasado, true),
    };
    s.paso.puesta.set(s.paso.puesta.get() || viva);
    let ajustes = ShaderUniforms::new()
        .live_f32(&s.paso.tiempo)
        .f32(CELDA)
        .f32(pasado.clamp(0.0, 1.0))
        .f32(f32::from(u8::from(viene)));
    let ajustes =
        l.tk.marea
            .iter()
            .fold(ajustes, |a, tinta: &Color| a.color(*tinta))
            .f32(f32::from(u8::from(viva)))
            .f32(0.30)
            .f32(f32::from(u8::from(hace == Hace::Busca)));
    el().key("ola-de-paso")
        .grow(1.0)
        .min_w(0.0)
        .h(alto)
        .a11y_hidden()
        .shader(
            ElementShader::new(&*PASO)
                .uniforms(ajustes)
                .hide_while_compiling(),
        )
}

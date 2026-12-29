//! Lo que se cuenta de cada pieza: a la persona en Ajustes, y al asistente.

use crate::pieza::Pieza;

/// Cómo está una pieza.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situacion {
    /// Puesta, funciona y no hay otra mejor.
    AlDia,
    /// Hay otra que aún no se ha puesto.
    HayNueva(String),
    /// Se está bajando, probando o cambiando.
    Preparando,
    /// La nueva espera a algo: a que nadie use la de ahora, a la batería o a otra red.
    Esperando(String),
    /// No funciona, y por qué.
    Averiada(String),
    /// Este Mac no puede con ella.
    NoCompatible(String),
    /// No hace falta todavía.
    SinInstalar,
}

impl Situacion {
    /// Cómo se llama al contársela al asistente.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        match self {
            Self::AlDia => "al_dia",
            Self::HayNueva(_) => "hay_nueva",
            Self::Preparando => "preparando",
            Self::Esperando(_) => "esperando",
            Self::Averiada(_) => "averiada",
            Self::NoCompatible(_) => "no_compatible",
            Self::SinInstalar => "sin_instalar",
        }
    }

    /// El porqué, si lo hay.
    #[must_use]
    pub fn motivo(&self) -> Option<&str> {
        match self {
            Self::Esperando(m) | Self::Averiada(m) | Self::NoCompatible(m) => Some(m),
            _ => None,
        }
    }
}

/// Lo que se sabe de una pieza ahora mismo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstadoPieza {
    /// Cuál.
    pub pieza: Pieza,
    /// La versión puesta, si se sabe.
    pub version: Option<String>,
    /// A la que se puede volver.
    pub anterior: Option<String>,
    /// Una más nueva que se ha dejado aparte porque falló aquí o porque la persona volvió a la de antes.
    pub apartada: Option<String>,
    /// Cómo está.
    pub situacion: Situacion,
}

/// Qué ha pasado al intentar poner una al día.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hecho {
    /// No había nada que cambiar.
    YaEstaba,
    /// Se ha cambiado: la de antes y la de ahora.
    Cambiada {
        /// La que había.
        de: String,
        /// La que hay.
        a: String,
    },
    /// Está lista, pero alguien usa la de ahora. Se cambia sola en cuanto pueda.
    EnUso(String),
    /// Aún no se puede bajar, y por qué.
    Espera(String),
}

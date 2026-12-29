//! Por qué no se ha podido, con las palabras que se enseñan.

/// Lo que puede salir mal con otro aparato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// Este Mac no está en ninguna red de casa.
    SinRed,
    /// No se ha llegado a él.
    NoContesta,
    /// Contesta otro con su dirección: el certificado no es el suyo.
    NoEsEl,
    /// Tiene el cifrado apagado.
    SinCifrar,
    /// Ha dicho que no.
    Rechazado,
    /// Está con otra cosa.
    Ocupado,
    /// Pide una clave; `true` si se le ha dado una y no era.
    PideClave(bool),
    /// No le cabe.
    SinSitio,
    /// Se ha parado aquí o allí.
    Parado,
    /// Se ha escrito mal demasiadas veces el número para emparejarse.
    Agotado,
    /// Se ha pasado el tiempo para emparejarse.
    Caducado,
    /// Se cortó a medias.
    Cortado,
    /// Ha cambiado o ya no está lo que se iba a mandar.
    YaNoEsta(String),
    /// Lo demás.
    Otro(String),
}

impl Fallo {
    /// Algo que no depende de la persona: se le dice `frase`, y el porqué queda en el diario.
    pub(crate) fn por_dentro(frase: &str, porque: impl std::fmt::Display) -> Self {
        undaload_sistema::diario::anotar("casa", porque);
        Self::Otro(frase.to_owned())
    }
}

impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SinRed => "este Mac no está conectado a ninguna red de casa",
            Self::NoContesta => "no contesta: mira que tenga la app abierta y esté en la misma red",
            Self::NoEsEl => "contesta otro aparato en su lugar, así que no se le ha mandado nada",
            Self::SinCifrar => {
                "tiene el cifrado apagado: enciéndelo en los ajustes de su LocalSend"
            }
            Self::Rechazado => "ha dicho que no",
            Self::Ocupado => "está recibiendo otra cosa: prueba dentro de un momento",
            Self::PideClave(false) => "pide una clave para recibir",
            Self::PideClave(true) => "esa clave no es la suya",
            Self::SinSitio => "no le queda sitio para todo",
            Self::Parado => "se ha parado",
            Self::Agotado => "se ha escrito mal el número demasiadas veces",
            Self::Caducado => "se ha pasado el tiempo",
            Self::Cortado => "se cortó la conexión a medias",
            Self::YaNoEsta(cual) => return write!(f, "«{cual}» ha cambiado o ya no está"),
            Self::Otro(motivo) => motivo,
        })
    }
}

impl std::error::Error for Fallo {}

impl From<std::io::Error> for Fallo {
    fn from(e: std::io::Error) -> Self {
        Self::Otro(undaload_engines::fallos::frase(&e))
    }
}

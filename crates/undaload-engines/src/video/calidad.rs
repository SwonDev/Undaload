use std::borrow::Cow;

/// Calidad con la que se baja un vídeo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Calidad {
    /// La mayor resolución que haya.
    Mejor,
    /// Hasta esta resolución: 1080 es 1080p.
    Hasta(u16),
    /// Solo el sonido, tal como está en la página.
    SoloAudio,
    /// Solo el sonido, en MP3.
    Mp3,
}

impl Default for Calidad {
    fn default() -> Self {
        Self::P1080
    }
}

impl Calidad {
    /// Hasta 1080p.
    pub const P1080: Self = Self::Hasta(1080);
    /// Hasta 720p.
    pub const P720: Self = Self::Hasta(720);

    /// Entre las que se elige sin saber qué hay, de mayor a menor: en una lista, cada vídeo tiene las suyas.
    pub const DE_LISTA: [Self; 7] = [
        Self::Mejor,
        Self::Hasta(2160),
        Self::P1080,
        Self::P720,
        Self::Hasta(480),
        Self::SoloAudio,
        Self::Mp3,
    ];

    /// Nombre para mostrar.
    #[must_use]
    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Self::Mejor => t!("La mejor").into(),
            Self::Hasta(2160) => "4K".into(),
            Self::Hasta(4320) => "8K".into(),
            Self::Hasta(alto) => format!("{alto}p").into(),
            Self::SoloAudio => t!("Solo audio").into(),
            Self::Mp3 => t!("Solo audio, en MP3").into(),
        }
    }

    /// ¿Se queda solo con el sonido?
    #[must_use]
    pub const fn es_audio(self) -> bool {
        matches!(self, Self::SoloAudio | Self::Mp3)
    }

    /// Con qué se guarda. Las de versiones anteriores siguen valiendo.
    #[must_use]
    pub fn clave(self) -> Cow<'static, str> {
        match self {
            Self::Mejor => "mejor".into(),
            Self::Hasta(alto) => alto.to_string().into(),
            Self::SoloAudio => "audio".into(),
            Self::Mp3 => "mp3".into(),
        }
    }

    /// La que se guardó con [`Self::clave`].
    #[must_use]
    pub fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "mejor" => Some(Self::Mejor),
            "audio" => Some(Self::SoloAudio),
            "mp3" => Some(Self::Mp3),
            alto => alto.parse().ok().filter(|a| *a > 0).map(Self::Hasta),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_clave_va_y_vuelve_y_las_de_antes_valen() {
        for calidad in Calidad::DE_LISTA.into_iter().chain([Calidad::Hasta(818)]) {
            assert_eq!(Calidad::desde_clave(&calidad.clave()), Some(calidad));
        }
        for (de_antes, calidad) in [
            ("mejor", Calidad::Mejor),
            ("1080", Calidad::P1080),
            ("720", Calidad::P720),
            ("audio", Calidad::SoloAudio),
        ] {
            assert_eq!(calidad.clave(), de_antes);
        }
        for mala in ["", "0", "-3", "grande", "99999"] {
            assert_eq!(Calidad::desde_clave(mala), None, "{mala}");
        }
    }
}

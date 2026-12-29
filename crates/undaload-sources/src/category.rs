//! Categorías de contenido y su traducción a códigos de fuente.

/// Categoría de contenido de una búsqueda.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    /// Películas.
    Movies,
    /// Series de TV.
    Tv,
    /// Juegos (repacks, ISOs).
    Games,
    /// Música.
    Music,
    /// Anime.
    Anime,
    /// Adulto.
    Adult,
    /// Modelos de IA.
    Modelos,
    /// Libros, ebooks, cómics y audiolibros.
    Libros,
    /// Programas, aplicaciones y sistemas operativos.
    Programas,
    /// Material para crear: texturas, HDRI, modelos 3D, partituras y mods.
    Recursos,
    /// Aplicaciones para Android: no son programas para este Mac.
    Android,
    /// Lo demás que no encaja en una categoría específica.
    Otros,
}

impl Category {
    /// Todas las categorías en orden canónico.
    pub const ALL: [Self; 12] = [
        Self::Movies,
        Self::Tv,
        Self::Games,
        Self::Music,
        Self::Anime,
        Self::Adult,
        Self::Modelos,
        Self::Libros,
        Self::Programas,
        Self::Recursos,
        Self::Android,
        Self::Otros,
    ];

    /// Identificador estable.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Movies => "movies",
            Self::Tv => "tv",
            Self::Games => "games",
            Self::Music => "music",
            Self::Anime => "anime",
            Self::Adult => "adult",
            Self::Modelos => "modelos",
            Self::Libros => "libros",
            Self::Programas => "programas",
            Self::Recursos => "recursos",
            Self::Android => "android",
            Self::Otros => "otros",
        }
    }

    /// Nombre legible para UI.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Movies => t!("Películas"),
            Self::Tv => t!("Series"),
            Self::Games => t!("Juegos"),
            Self::Music => t!("Música"),
            Self::Anime => t!("Anime"),
            Self::Adult => t!("Adultos"),
            Self::Modelos => t!("Modelos de IA"),
            Self::Libros => t!("Libros"),
            Self::Programas => t!("Programas"),
            Self::Recursos => t!("Recursos"),
            Self::Android => t!("Apps de Android"),
            Self::Otros => t!("Otros"),
        }
    }

    /// Códigos Torznab que cubren esta categoría al consultar `cat=` (p. ej. Juegos pide
    /// consolas 1000 y juegos PC 4050).
    pub fn torznab_codes(&self) -> Option<&'static [u32]> {
        match self {
            Self::Movies => Some(&[2000]),
            Self::Tv => Some(&[5000]),
            Self::Games => Some(&[1000, 4050]),
            Self::Music => Some(&[3000]),
            Self::Anime => Some(&[5070]),
            Self::Adult => Some(&[6000]),
            Self::Modelos => Some(&[8000, 8010, 8020]),
            Self::Libros => Some(&[7000]),
            Self::Programas => Some(&[4000]),
            Self::Recursos | Self::Android | Self::Otros => None,
        }
    }

    /// Categoría inferida desde un código Torznab (especificación 1.3 / Newznab).
    ///
    /// - `1000..=1999` → consolas (`Games`)
    /// - `2000..=2999` → películas (`Movies`)
    /// - `3000..=3999` → audio (`Music`)
    /// - `4050` → juegos de PC (`Games`)
    /// - `4000..=4999` → programas de PC (`Programas`)
    /// - `5070` → anime (`Anime`)
    /// - `5000..=5999` → series (`Tv`)
    /// - `6000..=6999` → adultos (`Adult`)
    /// - `7000..=7999` → libros (`Libros`)
    /// - `8000 | 8010 | 8020` → modelos de IA de openface (`Modelos`)
    ///
    /// Cualquier otro código devuelve `None` (quien llama cae a [`Category::Otros`], nunca a
    /// `Movies`).
    pub fn from_torznab_code(code: u32) -> Option<Self> {
        match code {
            1000..=1999 => Some(Self::Games),
            2000..=2999 => Some(Self::Movies),
            3000..=3999 => Some(Self::Music),
            4050 => Some(Self::Games),
            4000..=4999 => Some(Self::Programas),
            5070 => Some(Self::Anime),
            5000..=5999 => Some(Self::Tv),
            6000..=6999 => Some(Self::Adult),
            7000..=7999 => Some(Self::Libros),
            8000 | 8010 | 8020 => Some(Self::Modelos),
            _ => None,
        }
    }

    /// Dadas varias etiquetas `category` Torznab, elige la más específica conocida.
    /// Si ninguna es conocida, devuelve `(Category::Otros, primer_codigo_si_hay)`.
    pub fn from_torznab_codes(codes: &[u32]) -> (Self, Option<u32>) {
        let mut mejor: Option<([u8; 5], Self, u32)> = None;
        for &code in codes {
            let Some(cat) = Self::from_torznab_code(code) else {
                continue;
            };
            let rango = [
                1u8,
                u8::from(cat != Self::Otros),
                u8::from(matches!(code, 4050 | 5070 | 8010 | 8020)),
                u8::from(code % 1000 != 0),
                u8::from(code % 100 != 0),
            ];
            if mejor.as_ref().is_none_or(|(r, _, _)| rango > *r) {
                mejor = Some((rango, cat, code));
            }
        }
        match mejor {
            Some((_, cat, code)) => (cat, Some(code)),
            None => (Self::Otros, codes.first().copied()),
        }
    }
}

/// Qué clase de material es un resultado de «Recursos». Va en [`crate::hit::SearchHit::category_code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recurso {
    /// Texturas y materiales.
    Textura,
    /// Panoramas de luz.
    Hdri,
    /// Modelos y escaneos en tres dimensiones.
    Modelo3d,
    /// Partituras y sus MIDI.
    Partitura,
    /// Mods y paquetes para juegos.
    Mod,
    /// Familias tipográficas.
    Tipografia,
    /// Dibujos vectoriales.
    Ilustracion,
    /// Mapas y sus datos.
    Mapa,
}

impl Recurso {
    /// Todos, en el orden en que se ofrecen como filtro.
    pub const ALL: [Self; 8] = [
        Self::Textura,
        Self::Hdri,
        Self::Modelo3d,
        Self::Partitura,
        Self::Mod,
        Self::Tipografia,
        Self::Ilustracion,
        Self::Mapa,
    ];

    /// Identificador estable.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Textura => "textura",
            Self::Hdri => "hdri",
            Self::Modelo3d => "modelo3d",
            Self::Partitura => "partitura",
            Self::Mod => "mod",
            Self::Tipografia => "tipografia",
            Self::Ilustracion => "ilustracion",
            Self::Mapa => "mapa",
        }
    }

    /// Nombre del filtro.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Textura => t!("Texturas"),
            Self::Hdri => "HDRI",
            Self::Modelo3d => t!("Modelos 3D"),
            Self::Partitura => t!("Partituras"),
            Self::Mod => t!("Mods"),
            Self::Tipografia => t!("Tipografías"),
            Self::Ilustracion => t!("Ilustraciones"),
            Self::Mapa => t!("Mapas"),
        }
    }

    /// El recurso que dice el código de categoría de un resultado.
    #[must_use]
    pub fn de(codigo: Option<&str>) -> Option<Self> {
        let codigo = codigo?;
        Self::ALL.into_iter().find(|r| r.id() == codigo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos_torznab_a_categoria() {
        // Bloques Torznab/Newznab + openface.
        assert_eq!(Category::from_torznab_code(1000), Some(Category::Games));
        assert_eq!(Category::from_torznab_code(1030), Some(Category::Games));
        assert_eq!(Category::from_torznab_code(2000), Some(Category::Movies));
        assert_eq!(Category::from_torznab_code(2040), Some(Category::Movies));
        assert_eq!(Category::from_torznab_code(3000), Some(Category::Music));
        assert_eq!(Category::from_torznab_code(3040), Some(Category::Music));
        assert_eq!(Category::from_torznab_code(4000), Some(Category::Programas));
        assert_eq!(Category::from_torznab_code(4050), Some(Category::Games));
        assert_eq!(Category::from_torznab_code(5000), Some(Category::Tv));
        assert_eq!(Category::from_torznab_code(5040), Some(Category::Tv));
        assert_eq!(Category::from_torznab_code(5070), Some(Category::Anime));
        assert_eq!(Category::from_torznab_code(6000), Some(Category::Adult));
        assert_eq!(Category::from_torznab_code(6001), Some(Category::Adult));
        assert_eq!(Category::from_torznab_code(7000), Some(Category::Libros));
        assert_eq!(Category::from_torznab_code(7020), Some(Category::Libros));
        assert_eq!(Category::from_torznab_code(8000), Some(Category::Modelos));
        assert_eq!(Category::from_torznab_code(8010), Some(Category::Modelos));
        assert_eq!(Category::from_torznab_code(8020), Some(Category::Modelos));
        assert_eq!(Category::from_torznab_code(9999), None);
        // Varias categorías: gana la más específica conocida.
        assert_eq!(
            Category::from_torznab_codes(&[5000, 5070]),
            (Category::Anime, Some(5070))
        );
        assert_eq!(
            Category::from_torznab_codes(&[5070, 5000]),
            (Category::Anime, Some(5070))
        );
        assert_eq!(
            Category::from_torznab_codes(&[4000, 4050]),
            (Category::Games, Some(4050))
        );
        assert_eq!(
            Category::from_torznab_codes(&[5000, 5040, 9999]),
            (Category::Tv, Some(5040))
        );
        assert_eq!(
            Category::from_torznab_codes(&[8000, 8020]),
            (Category::Modelos, Some(8020))
        );
        assert_eq!(
            Category::from_torznab_codes(&[9999]),
            (Category::Otros, Some(9999))
        );
        assert_eq!(Category::from_torznab_codes(&[]), (Category::Otros, None));
    }
}

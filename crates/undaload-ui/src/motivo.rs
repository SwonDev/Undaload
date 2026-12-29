//! Por qué no hay nada nuevo de lo que se sigue, dicho en una línea.

/// El porqué.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// Ninguna fuente contestó.
    SinFuentes,
    /// No sale ningún episodio con ese nombre.
    SinEpisodios,
    /// El último salió hace tantos días.
    Ultimo(i64),
    /// Recién salido: se espera una copia mejor.
    Esperando,
    /// Hay copias, pero nadie las comparte.
    SinNadie,
    /// Hay copias, pero no en el idioma pedido.
    SinIdioma(&'static str),
    /// No cabe en el disco.
    NoCabe,
    /// Todas pasan de la calidad o el tamaño que se dijo para esa serie.
    SePasan,
    /// El canal acaba de prepararse: lo que ya tenía no se baja.
    CanalPreparado(usize),
    /// Las fichas públicas no tienen nada posterior a cuando se empezó a seguir.
    SinObrasNuevas,
    /// Hay una obra nueva y ninguna fuente la tiene todavía.
    SinCopias,
    /// De la película que se quiere ver no hay ninguna copia.
    SinEstrenar,
    /// Solo las hay grabadas en el cine o de poca calidad.
    SoloMalas,
}

/// Lo que se puede hacer con un porqué que tiene arreglo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida {
    /// Ver qué le pasa a cada fuente.
    Fuentes,
    /// Buscarlo a mano, en todas partes.
    Buscar,
    /// Hacer sitio en el disco.
    HacerSitio,
}

impl Salida {
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Fuentes => t!("Ver las fuentes"),
            Self::Buscar => t!("Buscarlo"),
            Self::HacerSitio => t!("Hacer sitio"),
        }
    }

    /// Lo hace; `cual` es lo que se sigue.
    pub fn ir(self, s: &mut crate::state::State, cual: &str) {
        match self {
            Self::Fuentes => s.ir_a(crate::state::Pantalla::Fuentes),
            Self::Buscar => crate::runtime::buscar_texto(s, cual),
            Self::HacerSitio => crate::sitio::hacer(s),
        }
    }
}

impl Motivo {
    /// Lo que lo arregla. Nada si no hay nada que arreglar: que el último saliera ayer no es un fallo.
    pub fn salida(self) -> Option<Salida> {
        match self {
            Self::SinFuentes => Some(Salida::Fuentes),
            Self::SinEpisodios
            | Self::SinNadie
            | Self::SinIdioma(_)
            | Self::SinCopias
            | Self::SePasan => Some(Salida::Buscar),
            Self::NoCabe => Some(Salida::HacerSitio),
            Self::Ultimo(_)
            | Self::Esperando
            | Self::CanalPreparado(_)
            | Self::SinObrasNuevas
            | Self::SinEstrenar
            | Self::SoloMalas => None,
        }
    }

    /// Hay copias, pero no en `idioma` (por defecto, español).
    pub fn sin_idioma(idioma: Option<&str>) -> Self {
        Self::SinIdioma(match idioma {
            Some("en") => t!("inglés"),
            Some("fr") => t!("francés"),
            Some("de") => t!("alemán"),
            Some("it") => "italiano",
            Some("pt") => t!("portugués"),
            Some("ja") => t!("japonés"),
            Some("ru") => "ruso",
            Some("zh") => "chino",
            Some("ar") => t!("árabe"),
            _ => t!("español"),
        })
    }

    /// La línea que se enseña.
    pub fn frase(self) -> String {
        match self {
            Self::SinFuentes => t!("Las fuentes no contestan").to_owned(),
            Self::SinEpisodios => t!("Todavía no hay ningún episodio").to_owned(),
            Self::Ultimo(0) => t!("El último capítulo salió hoy").to_owned(),
            Self::Ultimo(1) => t!("El último capítulo salió ayer").to_owned(),
            Self::Ultimo(dias) => tf!("El último capítulo salió hace {dias} días"),
            Self::Esperando => t!("Recién salido: esperando una copia mejor").to_owned(),
            Self::SinNadie => t!("Hay copias, pero nadie las comparte").to_owned(),
            Self::SinIdioma(idioma) => tf!("Hay copias, pero no en {idioma}"),
            Self::NoCabe => t!("No cabe en el disco").to_owned(),
            Self::SePasan => t!("Hay copias, pero pasan del máximo que pusiste").to_owned(),
            Self::CanalPreparado(0) => t!("Canal preparado: aún no tiene nada").to_owned(),
            Self::CanalPreparado(1) => {
                t!("Canal preparado: lo anterior (1) no se descarga").to_owned()
            }
            Self::CanalPreparado(n) => tf!("Canal preparado: lo anterior ({n}) no se descarga"),
            Self::SinObrasNuevas => t!("Nada nuevo desde que empezaste a seguir").to_owned(),
            Self::SinCopias => t!("Hay obra nueva, pero aún sin copias").to_owned(),
            Self::SinEstrenar => t!("Aún no hay ninguna copia").to_owned(),
            Self::SoloMalas => t!("Solo hay copias malas, como las grabadas en el cine").to_owned(),
        }
    }
}

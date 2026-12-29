//! Lo que hay que saber de un juego antes de bajarlo: cómo es, con qué permiso se reparte y si
//! funcionará en este Mac. Lo que nadie dice se queda en «no consta»: aquí no se adivina.

/// Con qué permiso se reparte.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Permiso {
    /// La fuente no dice nada.
    #[default]
    NoConsta,
    /// Está publicado, pero nadie ha dicho que se pueda repartir: solo se abre su página.
    SinComprobar,
    /// Tiene un permiso explícito, con estas palabras.
    Dado(String),
    /// Se consigue en su tienda, con la cuenta de la persona.
    EnSuTienda,
}

/// ¿Funcionará en este Mac?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encaje {
    /// Nadie lo dice.
    #[default]
    NoConsta,
    /// Hay una versión para este procesador y este sistema.
    Funciona,
    /// Lo dice quien lo publica, sin concretar para qué procesador o qué sistema.
    SegunSuAutor,
    /// Es para otros sistemas.
    No,
    /// Sus autores aún no han publicado nada para Mac.
    TodaviaNo,
}

impl Encaje {
    /// Dicho a la persona.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::NoConsta => t!("No consta"),
            Self::Funciona => t!("Funciona en tu Mac"),
            Self::SegunSuAutor => t!("El autor dice que es para Mac"),
            Self::No => t!("No es para Mac"),
            Self::TodaviaNo => t!("Todavía no hay para Mac"),
        }
    }
}

/// Un regalo de una tienda, que se acaba.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regalo {
    /// Qué tienda lo da.
    pub tienda: &'static str,
    /// Cuándo se acaba, en segundos Unix.
    pub hasta: i64,
}

/// Un archivo de los que hacen falta para jugar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieza {
    /// Con qué nombre se guarda.
    pub nombre: String,
    /// Dirección, siempre `https://`.
    pub url: String,
    /// Tamaño en bytes.
    pub tamano: Option<u64>,
    /// SHA-256 publicado, en hexadecimal y en minúsculas.
    pub sha256: String,
}

/// Un juego que se abre con `ScummVM`: sus archivos y en qué idioma se juega.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partida {
    /// Los archivos, el juego delante y sus añadidos detrás.
    pub piezas: Vec<Pieza>,
    /// Idioma con el que se abre, como lo llama `ScummVM`.
    pub idioma: String,
}

/// La ficha de un juego.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Juego {
    /// Imagen de la portada, `https://`.
    pub caratula: Option<String>,
    /// Qué clase de juego es.
    pub genero: Option<String>,
    /// Otras palabras por las que se le encuentra: la etiqueta por la que se preguntó.
    pub temas: Vec<String>,
    /// En qué idiomas está.
    pub idioma: Option<String>,
    /// Qué edición es, cuando hay varias.
    pub edicion: Option<&'static str>,
    /// Con qué permiso se reparte.
    pub permiso: Permiso,
    /// El de los gráficos y el sonido, que puede no ser el del programa.
    pub graficos: Option<String>,
    /// ¿Funcionará en este Mac?
    pub encaje: Encaje,
    /// Se puede jugar desde aquí.
    pub partida: Option<Partida>,
    /// Es un regalo que se acaba.
    pub regalo: Option<Regalo>,
}

impl Juego {
    /// ¿Sigue vigente? Lo que no es un regalo no caduca.
    #[must_use]
    pub fn vigente(&self, ahora: i64) -> bool {
        self.regalo.as_ref().is_none_or(|r| r.hasta > ahora)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_regalo_deja_de_estarlo_a_su_hora() {
        let juego = Juego {
            regalo: Some(Regalo {
                tienda: "Epic Games",
                hasta: 1_000,
            }),
            ..Juego::default()
        };
        assert!(juego.vigente(999));
        assert!(!juego.vigente(1_000));
        assert!(Juego::default().vigente(i64::MAX));
    }
}

//! Una escena dicha con palabras: quién sale, dónde, a qué hora, con qué tiempo y qué pasa.

use serde::{Deserialize, Serialize};

/// Cuando cambian los dibujos o lo que se entiende, lo guardado ya no vale.
pub const VERSION: u8 = 2;

macro_rules! con_nombre {
    ($(#[$doc:meta])* $tipo:ident { $($(#[$d:meta])* $caso:ident = $nombre:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $tipo { #[default] $($(#[$d])* $caso,)+ }

        impl $tipo {
            /// Los que hay.
            pub const TODOS: &[Self] = &[$(Self::$caso,)+];

            pub(crate) fn de(nombre: &str) -> Option<Self> {
                Some(match nombre { $($nombre => Self::$caso,)+ _ => return None })
            }

            /// Cómo se llama en el léxico.
            pub fn nombre(self) -> &'static str {
                match self { $(Self::$caso => $nombre,)+ }
            }
        }
    };
}

con_nombre! {
    /// Dónde pasa.
    Lugar {
        Nada = "nada", Mar = "mar", Costa = "costa", Ciudad = "ciudad", Pueblo = "pueblo",
        Bosque = "bosque", Jungla = "jungla", Desierto = "desierto", Dunas = "dunas",
        Montanas = "montanas", Nieve = "nieve", Campo = "campo", Espacio = "espacio",
        Cielo = "cielo", Cueva = "cueva", Muros = "muros", Teatro = "teatro",
        Habitacion = "habitacion", Calle = "calle", Cementerio = "cementerio",
        Ruinas = "ruinas", Fondo = "fondo_marino", Estadio = "estadio", Llamas = "llamas",
        Japon = "japon", Carretera = "carretera",
    }
}

impl Lugar {
    /// Desde aquí no se ve el cielo.
    pub(crate) fn cerrado(self) -> bool {
        matches!(
            self,
            Self::Cueva
                | Self::Muros
                | Self::Teatro
                | Self::Habitacion
                | Self::Fondo
                | Self::Espacio
                | Self::Llamas
        )
    }
}

con_nombre! {
    /// Qué hora es.
    Hora {
        Cualquiera = "nada", Noche = "noche", Luna = "luna", Dia = "dia", Amanecer = "amanecer",
        /// Un astro enorme detrás del sujeto.
        Disco = "disco", Eclipse = "eclipse",
    }
}

con_nombre! {
    /// Qué tiempo hace.
    Tiempo {
        Calma = "nada", Lluvia = "lluvia", Nieve = "nieve", Niebla = "niebla",
        Tormenta = "tormenta", Viento = "viento",
    }
}

con_nombre! {
    /// Qué le pasa a quien sale.
    Gesto {
        Ninguno = "nada", Onda = "onda", Rayos = "rayos", Velocidad = "velocidad",
        Destellos = "destellos", Corazones = "corazones", Humo = "humo", Notas = "notas",
        Burbujas = "burbujas", Explosion = "explosion", Foco = "foco", Reflejo = "reflejo",
    }
}

con_nombre! {
    /// El color que nombra el título.
    Tinta { Cualquiera = "nada", Rojo = "rojo", Violeta = "violeta", Azul = "azul", Verde = "verde", }
}

/// Lo que se dibuja de una obra. Con la misma, siempre sale lo mismo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escena {
    /// Quien sale. Vacío, el oleaje de su propio título.
    pub sujeto: String,
    /// Quien le acompaña, más pequeño.
    pub companero: Option<String>,
    pub cuantos: u8,
    pub lugar: Lugar,
    pub hora: Hora,
    pub tiempo: Tiempo,
    pub gesto: Gesto,
    pub tinta: Tinta,
    /// El oleaje: lo largas que son las palabras del título.
    pub oleaje: Vec<u8>,
    /// Lo que distingue a la obra.
    pub semilla: u64,
    /// Cuál de la familia es: la temporada, el disco. Cero, la obra.
    pub variacion: u16,
}

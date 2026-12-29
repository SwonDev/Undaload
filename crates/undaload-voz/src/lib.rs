//! La voz de Undine y los sonidos de la app.
//!
//! La voz es un parloteo que suena a la frase que se lee, sin decir palabras. [`Frase`] saca de un texto sus sílabas,
//! con su acento y sus pausas, y [`Voz::decir`] las encadena con las que hay grabadas. [`Altavoz`] las hace sonar, junto
//! con los demás sonidos, desde su propio hilo: nace con el primero y se va solo cuando lleva un rato callado.
//!
//! Cuánto habla lo decide [`Charla`], y si se puede sonar ahora en este Mac, [`oidos`].

#[cfg(test)]
use undaload_encierro as _;

mod altavoz;
mod canto;
mod charla;
mod guion;
mod mac;
mod perla;
mod reloj;
mod seguida;
mod sonidos;
mod texto;

pub mod oidos {
    //! Lo que está pasando con el sonido del Mac, sin escuchar nada ni pedir permiso.
    pub(crate) use crate::mac::lo_que_tarda_en_salir;
    pub use crate::mac::{efectos_de_interfaz, microfono_en_uso, sin_volumen, sonando_algo};
}

pub use altavoz::{Altavoz, Como, Cuando, Va, Volumen};
pub use canto::{Ajuste, Animo, Banco, BancoRoto, Caracter};
pub use charla::{Charla, Motivo, Ratos};
pub use guion::{Silaba, guion};
pub use perla::perla;
pub use seguida::{Escrito, Seguida};
pub use sonidos::{Gesto, Sonido};
pub use texto::silabas;

/// Muestras por segundo, a la entrada y a la salida.
pub const RITMO: u32 = 48_000;

/// Lo más que habla de una vez, en segundos.
pub const TOPE: f32 = 2.5;

/// Lo más que habla cuando ya ha hablado bastante.
pub const POCO: f32 = 1.2;

impl Medida {
    /// Los segundos que puede hablar.
    #[must_use]
    pub fn tope(self) -> f32 {
        match self {
            Self::Frase | Self::Trozo => TOPE,
            Self::Poco => POCO,
        }
    }
}

/// En qué idioma está lo que se dice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Idioma {
    Espanol,
    Ingles,
    Chino,
}

/// Cuánto se dice de un texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medida {
    /// La primera frase.
    Frase,
    /// Hasta la primera coma.
    Trozo,
    /// Hasta la primera coma, y sin pasar de [`POCO`].
    Poco,
}

/// Una sílaba leída: los nombres de sus sonidos en el banco de su idioma, vacíos si no los tiene.
///
/// De «tien»: arranque `t`, abre con `i`, núcleo `ie`, cierra con `e` y final `n`. De «la», todo es `a`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leida {
    pub arranque: &'static str,
    /// Con qué vocal se junta el arranque.
    pub abre: &'static str,
    pub nucleo: &'static str,
    /// Con qué vocal se junta el final.
    pub cierra: &'static str,
    pub coda: &'static str,
    pub tono: Tono,
    /// Lleva el acento de su palabra.
    pub fuerte: bool,
    pub despues: Pausa,
}

/// El tono propio de una sílaba. Solo el chino los tiene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tono {
    /// Sin tono: manda la entonación de la frase.
    Libre,
    /// Primero: alto y quieto.
    Alto,
    /// Segundo: sube.
    Sube,
    /// Tercero: bajo.
    Bajo,
    /// Cuarto: cae.
    Cae,
    /// Neutro: corto y flojo.
    Suelto,
}

/// Lo que viene detrás de una sílaba.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pausa {
    /// Otra de la misma palabra.
    Ninguna,
    /// Acaba la palabra.
    Palabra,
    /// Una coma, dos puntos o un paréntesis.
    Coma,
}

/// Con qué tono acaba.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Final {
    /// Baja.
    Cuenta,
    /// Sube.
    Pregunta,
    /// Salta y cae.
    Exclama,
    /// Se queda en el aire: «…», o no cabía entera.
    Sigue,
}

/// Lo que se va a decir: la primera frase de un texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frase {
    pub silabas: Vec<Leida>,
    /// El octeto del texto donde acaba cada una.
    pub hasta: Vec<usize>,
    pub acaba: Final,
}

impl Frase {
    /// La primera frase de un texto. Sin ninguna letra que decir, no hay frase.
    #[must_use]
    pub fn leer(texto: &str, idioma: Idioma) -> Option<Self> {
        match idioma {
            Idioma::Espanol => texto::espanol::leer(texto),
            Idioma::Ingles => texto::ingles::leer(texto),
            Idioma::Chino => {
                let mut frase = texto::chino::leer(&mac::a_pinyin(texto)?)?;
                // Lo leído es el pinyin: hay que volver a lo escrito.
                frase.hasta = texto::chino::donde_acaban(texto, frase.silabas.len());
                Some(frase)
            }
        }
    }

    /// Solo hasta la primera coma, si no se queda en nada.
    #[must_use]
    pub fn a_medida(mut self, medida: Medida) -> Self {
        /// Menos que esto no llega a sonar a nada.
        const BASTA: usize = 3;
        if medida != Medida::Frase
            && let Some(coma) = self
                .silabas
                .iter()
                .position(|s| s.despues == Pausa::Coma)
                .filter(|&c| c + 1 >= BASTA)
        {
            self.silabas.truncate(coma + 1);
            self.hasta.truncate(coma + 1);
            self.acaba = Final::Sigue;
        }
        self
    }
}

/// Una voz entera: sus sílabas grabadas y su manera de hablar.
#[derive(Clone, Debug)]
pub struct Voz {
    pub banco: Banco,
    pub caracter: Caracter,
}

impl Voz {
    /// La frase hecha sonido, en una sola pista. Nunca pasa de [`TOPE`].
    ///
    /// La semilla decide las pequeñas diferencias: la misma da siempre lo mismo.
    #[must_use]
    pub fn decir(&self, frase: &Frase, animo: Animo, semilla: u64) -> Vec<f32> {
        self.decir_en(frase, animo, semilla, TOPE)
    }

    /// Lo mismo, sin pasar de esos segundos.
    fn decir_en(&self, frase: &Frase, animo: Animo, semilla: u64, tope: f32) -> Vec<f32> {
        self.con_notas(frase, animo, semilla, tope).0
    }

    /// Lo mismo, con las notas de las que sale.
    fn con_notas(
        &self,
        frase: &Frase,
        animo: Animo,
        semilla: u64,
        tope: f32,
    ) -> (Vec<f32>, Vec<canto::Nota>) {
        let notas = canto::entonar(frase, &self.caracter, animo, semilla, tope.min(TOPE));
        (canto::encadenar(&self.banco, &notas), notas)
    }
}

//! La app en español, inglés y chino. El español se escribe en el código y hace de clave: `t!("Pausar")` y
//! `tf!("Quedan {cuantas} fuentes")`. Las traducciones van en `textos/*.po`; si falta una, sale el español.
//!
//! - **Plurales:** los de siempre, una rama para uno y otra para los demás, cada una con su `t!`. El inglés parte
//!   igual que el español y el chino repite la misma frase en las dos.
//! - **Lo que se guarda, se compara o viaja entre procesos** se queda en español y se pasa por [`frase`] al
//!   enseñarlo: así se entiende lo apuntado con otro idioma puesto.
//! - **Tablas y constantes:** dentro de [`textos!`], que las prepara una vez por idioma.

#[cfg(test)]
use undaload_encierro as _;

// `tf!` nombra el crate por fuera, también en las pruebas de aquí.
#[cfg(test)]
extern crate self as undaload_idioma;

mod catalogo;
mod cifras;
mod frases;

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;
use std::ops::Deref;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

pub use cifras::{con_su_coma, con_sus_medidas, dia, enumerar, fecha, mes, nombre_del_mes};
pub use frases::frase;
pub use undaload_idioma_macros::tf;

/// Con qué variable se le dice el idioma a los otros procesos de la app.
pub const VARIABLE: &str = "UNDALOAD_IDIOMA";

/// Un idioma de la app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Idioma {
    #[default]
    Espanol,
    Ingles,
    Chino,
    /// No es un idioma: deja cada texto entre `⟦⟧` y un tercio más largo. En una captura se ve lo que nadie ha
    /// pasado por aquí y lo que no cabría.
    Marcas,
}

impl Idioma {
    /// Los que se pueden elegir.
    pub const TODOS: [Self; 3] = [Self::Espanol, Self::Ingles, Self::Chino];

    /// Con el que se guarda, que es también su código.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Espanol => "es",
            Self::Ingles => "en",
            Self::Chino => "zh-Hans",
            Self::Marcas => "marcas",
        }
    }

    /// Cómo se llama a sí mismo: quien lo busca puede no entender el que hay puesto.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Espanol => "Español",
            Self::Ingles => "English",
            Self::Chino => "简体中文",
            Self::Marcas => "⟦⟧",
        }
    }

    #[must_use]
    pub fn de_id(id: &str) -> Option<Self> {
        [Self::Espanol, Self::Ingles, Self::Chino, Self::Marcas]
            .into_iter()
            .find(|i| i.id() == id)
    }

    /// El primero de los del Mac que la app habla. Si no habla ninguno, el inglés, que es el que más gente lee.
    #[must_use]
    pub fn del_mac(preferidos: &[String]) -> Self {
        preferidos
            .iter()
            .find_map(|codigo| match codigo.split(['-', '_']).next()? {
                "es" => Some(Self::Espanol),
                "en" => Some(Self::Ingles),
                "zh" => Some(Self::Chino),
                _ => None,
            })
            .unwrap_or(Self::Ingles)
    }

    fn de_numero(n: u8) -> Self {
        match n {
            1 => Self::Ingles,
            2 => Self::Chino,
            3 => Self::Marcas,
            _ => Self::Espanol,
        }
    }
}

/// El de toda la app. Empieza en español y solo lo cambia quien arranca la app: las pruebas no dependen del Mac.
static PUESTO: AtomicU8 = AtomicU8::new(Idioma::Espanol as u8);

thread_local! {
    static EN_ESTE_HILO: Cell<Option<Idioma>> = const { Cell::new(None) };
}

/// El idioma en el que se habla ahora.
#[must_use]
pub fn actual() -> Idioma {
    EN_ESTE_HILO.get().unwrap_or_else(de_la_app)
}

/// El de toda la app, aunque en este momento se esté escribiendo en otro: para lo que se queda en el disco.
#[must_use]
pub fn de_la_app() -> Idioma {
    Idioma::de_numero(PUESTO.load(Ordering::Relaxed))
}

/// Cambia el de toda la app.
pub fn poner(idioma: Idioma) {
    PUESTO.store(idioma as u8, Ordering::Relaxed);
}

/// Cambia el de este hilo y no el de los demás.
pub fn poner_en_este_hilo(idioma: Idioma) {
    EN_ESTE_HILO.set(Some(idioma));
}

/// Pone el que dijo la app al lanzar este proceso, si dijo alguno.
pub fn poner_el_del_entorno() {
    if let Some(suyo) = std::env::var(VARIABLE)
        .ok()
        .and_then(|id| Idioma::de_id(&id))
    {
        poner(suyo);
    }
}

/// Hace algo en otro idioma, solo en este hilo.
pub fn con<T>(idioma: Idioma, hacer: impl FnOnce() -> T) -> T {
    struct Volver(Option<Idioma>);
    impl Drop for Volver {
        fn drop(&mut self) {
            EN_ESTE_HILO.set(self.0);
        }
    }
    let _volver = Volver(EN_ESTE_HILO.replace(Some(idioma)));
    hacer()
}

/// ¿Se habla en español? Lo pregunta [`tf!`].
#[must_use]
pub fn en_espanol() -> bool {
    actual() == Idioma::Espanol
}

/// La traducción de un texto escrito en el código. Lo pide [`t!`].
#[must_use]
pub fn texto(espanol: &'static str) -> &'static str {
    con_sentido(espanol, "")
}

/// Lo mismo cuando la palabra tiene varios sentidos y aquí es este.
#[must_use]
pub fn con_sentido(espanol: &'static str, sentido: &'static str) -> &'static str {
    match actual() {
        Idioma::Espanol => espanol,
        Idioma::Marcas => catalogo::marcado(espanol),
        otro => catalogo::de(otro)
            .buscar(espanol, sentido)
            .unwrap_or(espanol),
    }
}

/// Todo lo que se ha traducido con un `sentido`, para lo que se escribe fuera de Rust: la página del móvil. En español no
/// hay nada que cambiar.
#[must_use]
pub fn del_sentido(sentido: &str) -> Vec<(&'static str, &'static str)> {
    match actual() {
        Idioma::Espanol => Vec::new(),
        Idioma::Marcas => catalogo::de(Idioma::Ingles)
            .del_sentido(sentido)
            .into_iter()
            .map(|(clave, _)| (clave, catalogo::marcado(clave)))
            .collect(),
        otro => catalogo::de(otro).del_sentido(sentido),
    }
}

/// La traducción de una palabra de la app que llega de otro sitio: el género que se guardó con una ficha. Solo donde se
/// sabe que es suya: un archivo de la persona puede llamarse igual.
#[must_use]
pub fn rotulo(espanol: &str) -> Cow<'_, str> {
    let suyo = match actual() {
        Idioma::Espanol => None,
        // Una marca se queda para siempre: solo se hace de lo que está en el catálogo.
        Idioma::Marcas => catalogo::de(Idioma::Ingles)
            .clave(espanol)
            .map(catalogo::marcado),
        otro => catalogo::de(otro).buscar(espanol, ""),
    };
    suyo.map_or(Cow::Borrowed(espanol), Cow::Borrowed)
}

/// ¿Es un texto de la app: el nombre de un botón, de un ajuste o de una pantalla?
#[must_use]
pub fn es_de_la_app(texto: &str) -> bool {
    let otro = match actual() {
        Idioma::Espanol => Idioma::Ingles,
        otro => otro,
    };
    catalogo::de(otro).lo_dice(texto)
}

/// Rellena la traducción de un texto con huecos. Lo pide [`tf!`].
#[must_use]
pub fn rellenar(espanol: &'static str, valores: &[(&str, String)]) -> String {
    catalogo::con_huecos(texto(espanol), |nombre| {
        valores
            .iter()
            .find(|(suyo, _)| *suyo == nombre)
            // Lo que va dentro puede ser de un motor: «No se pudo abrir: el disco está lleno».
            .map(|(_, valor)| frase(valor))
    })
}

/// Un texto de la app en el idioma que haya puesto: `t!("Pausar")`. Si la palabra tiene varios sentidos, se dice
/// cuál: `t!("Bajar"; "mover hacia abajo")`.
#[macro_export]
macro_rules! t {
    ($texto:literal) => {
        $crate::texto($texto)
    };
    ($texto:literal; $sentido:literal) => {
        $crate::con_sentido($texto, $sentido)
    };
}

/// Una tabla de textos: se prepara la primera vez que se pide en cada idioma, y se usa como si fuera la tabla.
pub struct PorIdioma<T: 'static> {
    hacer: fn() -> T,
    hechas: [OnceLock<T>; 4],
}

impl<T> PorIdioma<T> {
    #[must_use]
    pub const fn nueva(hacer: fn() -> T) -> Self {
        Self {
            hacer,
            hechas: [const { OnceLock::new() }; 4],
        }
    }
}

impl<T> Deref for PorIdioma<T> {
    type Target = T;

    fn deref(&self) -> &T {
        let idioma = actual();
        // Con el idioma fijo: si cambia a mitad, la tabla no queda mezclada.
        self.hechas[idioma as usize].get_or_init(|| con(idioma, self.hacer))
    }
}

impl<T: fmt::Display> fmt::Display for PorIdioma<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

/// Constantes con textos dentro:
///
/// ```
/// use undaload_idioma::{t, textos};
///
/// textos! {
///     /// Los pasos.
///     const PASOS: [&str; 2] = [t!("Buscar"), t!("Bajar")];
/// }
/// assert_eq!(PASOS.len(), 2);
/// ```
#[macro_export]
macro_rules! textos {
    ($($(#[$dicho:meta])* $ve:vis const $nombre:ident: $tipo:ty = $valor:expr;)+) => {
        $(
            $(#[$dicho])*
            $ve static $nombre: $crate::PorIdioma<$tipo> = $crate::PorIdioma::nueva(|| $valor);
        )+
    };
}

#[cfg(test)]
mod tests;

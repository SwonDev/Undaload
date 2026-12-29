//! Las contraseñas de los comprimidos que se saben en esta sesión. Se prueban solas antes de preguntar: las
//! demás partes, y lo demás de la misma fuente, suelen llevar la misma. No salen de la memoria: guardarlas en
//! el Llavero lo hace quien pregunta, si la persona quiere.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Las que se recuerdan. Probar cada una cuesta: quien la inventó quiso que costara.
const RECORDADAS: usize = 24;
/// Más larga no la admite ningún formato.
const LARGO: usize = 512;

/// Una contraseña. No se puede enseñar sin querer.
#[derive(Clone, PartialEq, Eq)]
pub struct Clave(String);

impl Clave {
    /// # Errors
    /// Si está vacía, es larguísima o lleva saltos de línea.
    pub fn nueva(texto: &str) -> Result<Self, &'static str> {
        if texto.is_empty() {
            Err("Escribe la contraseña")
        } else if texto.len() > LARGO {
            Err("Es demasiado larga para ser la contraseña")
        } else if texto.contains(['\n', '\r', '\0']) {
            Err("Una contraseña va en una sola línea")
        } else {
            Ok(Self(texto.to_owned()))
        }
    }

    /// Tal cual, para dársela a quien abre el comprimido o al Llavero.
    #[must_use]
    pub fn en_claro(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Clave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clave(…)")
    }
}

/// La última que valió, primero.
static SABIDAS: Mutex<VecDeque<Clave>> = Mutex::new(VecDeque::new());

fn sabidas() -> MutexGuard<'static, VecDeque<Clave>> {
    SABIDAS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// La tiene en cuenta desde ahora, por delante de las demás.
pub fn recordar(clave: Clave) {
    let mut hay = sabidas();
    hay.retain(|c| *c != clave);
    hay.push_front(clave);
    hay.truncate(RECORDADAS);
}

/// La tiene en cuenta por detrás de las que ya han valido: es una sospecha.
#[cfg(test)]
pub fn sospechar(clave: Clave) {
    let mut hay = sabidas();
    if !hay.contains(&clave) {
        if hay.len() == RECORDADAS {
            hay.pop_back();
        }
        hay.push_back(clave);
    }
}

/// Las que hay que probar, por orden.
pub(crate) fn candidatas() -> Vec<Clave> {
    sabidas().iter().cloned().collect()
}

/// Las que vienen escritas en un nombre o en lo que cuenta la página de una descarga: «(clave: x)»,
/// «[password=x]», «contraseña: x». Son datos ajenos: solo se prueban, no se hace nada más con ellas.
#[must_use]
pub fn en_el_texto(texto: &str) -> Vec<Clave> {
    const PALABRAS: [&str; 12] = [
        "contraseña",
        "contrasena",
        "contraseñas",
        "password",
        "passwort",
        "passwd",
        "mot de passe",
        "senha",
        "clave",
        "pass",
        "pwd",
        "pw",
    ];
    // En minúsculas puede cambiar de largo: entonces los sitios no casan y no se busca.
    let bajo = texto.to_lowercase();
    if bajo.len() != texto.len() {
        return Vec::new();
    }
    let mut hay: Vec<Clave> = Vec::new();
    for palabra in PALABRAS {
        for (en, _) in bajo.match_indices(palabra) {
            let suelta = !bajo[..en]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
            let resto = texto[en + palabra.len()..].trim_start_matches([' ', '\u{a0}']);
            // Sin dos puntos o un igual no se dice cuál es: «con contraseña» no la da.
            let Some(resto) = resto.strip_prefix([':', '=']).filter(|_| suelta) else {
                continue;
            };
            let resto = resto.trim_start_matches([' ', '\u{a0}', '"', '\'', '«', '`']);
            let fin = resto
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '»' | '`' | ']' | ')' | '}' | '<')
                })
                .unwrap_or(resto.len());
            // Pegada a la extensión: «libro pw=hola.rar».
            let mut suya = &resto[..fin];
            for extension in [".rar", ".zip", ".7z", ".part1", ".part01", ".001"] {
                suya = suya.strip_suffix(extension).unwrap_or(suya);
            }
            if let Ok(clave) = Clave::nueva(suya)
                && !hay.contains(&clave)
            {
                hay.push(clave);
            }
        }
    }
    hay.truncate(6);
    hay
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_la_que_viene_escrita_y_no_se_inventa_ninguna() {
        let claves = |t: &str| -> Vec<String> {
            en_el_texto(t)
                .iter()
                .map(|c| c.en_claro().to_owned())
                .collect()
        };
        for (texto, esperada) in [
            ("Libro (clave: hola123).rar", "hola123"),
            ("Juego [password=www.sitio.org].7z", "www.sitio.org"),
            ("libro pw=hola.rar", "hola"),
            ("Contraseña: «ñandú»", "ñandú"),
            ("Tamaño 3 GB\nPassword : aB_9\nIdioma", "aB_9"),
        ] {
            assert_eq!(claves(texto), [esperada], "{texto}");
        }
        for sin in [
            "Comprimido con contraseña",
            "Password Manager 3.2",
            "compass: norte",
            "clave:",
            "",
        ] {
            assert!(claves(sin).is_empty(), "{sin}");
        }
    }

    #[test]
    fn no_se_enseña_ni_se_acepta_cualquiera() {
        let suya = Clave::nueva("secreta").expect("vale");
        assert!(!format!("{suya:?}").contains("secreta"));
        for mala in ["", "a\nb", "a\0"] {
            assert!(Clave::nueva(mala).is_err());
        }
        assert!(Clave::nueva(&"x".repeat(LARGO + 1)).is_err());
    }

    #[test]
    fn la_que_ha_valido_va_delante() {
        let clave = |t| Clave::nueva(t).expect("vale");
        sospechar(clave("prueba-dudosa"));
        recordar(clave("prueba-buena"));
        sospechar(clave("prueba-buena"));
        let puesto = |t: &str| candidatas().iter().position(|c| c.en_claro() == t);
        assert!(puesto("prueba-buena") < puesto("prueba-dudosa"));
        let veces = candidatas()
            .iter()
            .filter(|c| c.en_claro() == "prueba-buena")
            .count();
        assert_eq!(veces, 1);
    }
}

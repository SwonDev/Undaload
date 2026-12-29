//! El país que tiene puesto este Mac, para lo que una tienda o una web da según el país. Lo dice la app al arrancar, y es el
//! de sus fechas y su moneda: no se averigua dónde está nadie.

use std::sync::atomic::{AtomicU16, Ordering};

/// España, hasta que la app diga otro: las pruebas no dependen del Mac.
static PUESTA: AtomicU16 = AtomicU16::new(u16::from_be_bytes(*b"ES"));

/// Con el identificador de macOS: «es_ES», «zh-Hans_CN» o «en_US@rg=gbzzzz». Si no lleva país, el que más habla ese idioma.
pub fn poner(identificador: &str) {
    PUESTA.store(u16::from_be_bytes(leer(identificador)), Ordering::Relaxed);
}

fn leer(identificador: &str) -> [u8; 2] {
    let sin_mas = identificador.split('@').next().unwrap_or_default();
    let mut partes = sin_mas.split(['_', '-']);
    let idioma = partes.next().unwrap_or_default();
    let pais = partes.find_map(|p| {
        let letras: [u8; 2] = p.as_bytes().try_into().ok()?;
        letras
            .iter()
            .all(u8::is_ascii_alphabetic)
            .then(|| letras.map(|l| l.to_ascii_uppercase()))
    });
    pais.unwrap_or(match idioma {
        "en" => *b"US",
        "zh" => *b"CN",
        _ => *b"ES",
    })
}

/// Sus dos letras: «ES».
#[must_use]
pub fn pais() -> String {
    let letras = PUESTA.load(Ordering::Relaxed).to_be_bytes();
    letras.map(char::from).iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_el_pais_de_como_lo_escribe_macos() {
        for (escrito, pais) in [
            ("es_ES", "ES"),
            ("es_MX", "MX"),
            ("en-US", "US"),
            ("en_GB@currency=EUR", "GB"),
            ("zh-Hans_CN", "CN"),
            ("zh-Hant-TW", "TW"),
            ("es_419", "ES"),
            ("en", "US"),
            ("zh-Hans", "CN"),
            ("", "ES"),
        ] {
            assert_eq!(leer(escrito), pais.as_bytes(), "{escrito}");
        }
        assert_eq!(pais(), "ES", "nadie lo ha cambiado");
    }
}

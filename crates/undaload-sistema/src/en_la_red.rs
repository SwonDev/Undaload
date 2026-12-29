//! Cómo se llama este Mac en su red, con el nombre que macOS ya anuncia por Bonjour. No cambia al cambiar de dirección.

use std::ffi::{CStr, c_char, c_void};

type Ref = *const c_void;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;
/// Lo que mide, como mucho, cada parte de un nombre.
const CABEN: usize = 63;

#[link(name = "SystemConfiguration", kind = "framework")]
unsafe extern "C" {
    fn SCDynamicStoreCopyLocalHostName(almacen: Ref) -> Ref;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(que: Ref);
    fn CFStringGetCString(texto: Ref, donde: *mut c_char, cabe: isize, letras: u32) -> u8;
}

/// «mac-de-ana.local», en minúsculas, como lo escribe un navegador. Nada si no tiene o no es de los que se escriben en
/// una dirección.
#[must_use]
pub fn nombre() -> Option<String> {
    let mut hueco = [0 as c_char; 256];
    // SAFETY: sin almacén se usa uno de paso. Lo que da es nuestro: se comprueba que no sea nulo y se suelta una vez.
    let cabe = unsafe {
        let suyo = SCDynamicStoreCopyLocalHostName(std::ptr::null());
        if suyo.is_null() {
            return None;
        }
        let cabe = CFStringGetCString(suyo, hueco.as_mut_ptr(), hueco.len() as isize, UTF8);
        CFRelease(suyo);
        cabe != 0
    };
    // SAFETY: si ha cabido, acaba en cero dentro de `hueco`, que sigue vivo.
    let dicho = cabe.then(|| unsafe { CStr::from_ptr(hueco.as_ptr()) });
    con_su_final(dicho?.to_str().ok()?)
}

fn con_su_final(suyo: &str) -> Option<String> {
    let vale = (1..=CABEN).contains(&suyo.len())
        && suyo.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !suyo.starts_with('-')
        && !suyo.ends_with('-');
    vale.then(|| format!("{}.local", suyo.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_vale_lo_que_se_escribe_en_una_direccion() {
        assert_eq!(
            con_su_final("Mac-de-Ana").as_deref(),
            Some("mac-de-ana.local")
        );
        for no in ["", "-mac", "mac-", "mac.casa", "mac de ana", "mác", "a/b"] {
            assert_eq!(con_su_final(no), None, "{no}");
        }
        assert_eq!(con_su_final(&"a".repeat(64)), None);
        // El de este Mac, sea cual sea, sale como se escribe.
        assert!(nombre().is_none_or(|n| n.ends_with(".local") && !n.contains(' ')));
    }
}

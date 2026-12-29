//! El secreto de un enlace, y lo que sale de él.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;

/// Lo más que mide un mensaje abierto: la presentación de un navegador no llega a ocho kilobytes.
const TOPE: usize = 64 * 1024;

/// Quién escribe un mensaje. Cada uno va a una sala distinta: así nadie lee lo suyo, y uno copiado no vale al revés.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum De {
    /// El navegador de quien recibe.
    Navegador,
    /// Este Mac.
    Mac,
}

impl De {
    const fn nombre(self) -> &'static str {
        match self {
            Self::Navegador => "navegador",
            Self::Mac => "mac",
        }
    }
}

/// 256 bits al azar que van en el enlace. Quien lo tenga puede bajar el archivo.
pub struct Llave([u8; 32]);

impl std::fmt::Debug for Llave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Llave")
    }
}

impl Default for Llave {
    fn default() -> Self {
        Self::nueva()
    }
}

impl Llave {
    #[must_use]
    pub fn nueva() -> Self {
        Self(rand::random())
    }

    /// La que va en un enlace ya hecho.
    #[must_use]
    pub fn leer(secreto: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(secreto).ok()?;
        Some(Self(bytes.try_into().ok()?))
    }

    #[cfg(test)]
    pub(crate) fn de(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// La dirección que se da: la página, el secreto y por qué repetidores se encuentran.
    #[must_use]
    pub fn enlace(&self, pagina: &str, repetidores: &[String]) -> String {
        let secreto = URL_SAFE_NO_PAD.encode(self.0);
        format!("{pagina}#1.{secreto}.{}", repetidores.join("~"))
    }

    /// HKDF-SHA256 con la sal vacía: lo mismo que hace el navegador con `crypto.subtle`.
    fn sacar(&self, para: &str) -> [u8; 32] {
        let firma = |clave: &[u8], partes: &[&[u8]]| -> [u8; 32] {
            let mut h = Hmac::<Sha256>::new_from_slice(clave).unwrap_or_else(|_| unreachable!());
            partes.iter().for_each(|p| h.update(p));
            h.finalize().into_bytes().into()
        };
        let base = firma(&[0; 32], &[&self.0]);
        firma(&base, &[para.as_bytes(), &[1]])
    }

    /// Cómo se llama la sala donde escribe uno de los dos. No dice nada del enlace ni de lo que se manda.
    #[must_use]
    pub fn sala(&self, de: De) -> String {
        let sala = self.sacar(&format!("undaload enlace 1 sala {}", de.nombre()));
        sala[..16].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn clave(&self, de: De) -> Option<LessSafeKey> {
        let clave = self.sacar(&format!("undaload enlace 1 clave {}", de.nombre()));
        Some(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &clave).ok()?,
        ))
    }

    /// Cierra un mensaje: solo lo abre quien tenga el enlace.
    #[must_use]
    pub fn cerrar(&self, de: De, texto: &str) -> Option<String> {
        let sal: [u8; NONCE_LEN] = rand::random();
        let mut datos = texto.as_bytes().to_vec();
        let nonce = Nonce::assume_unique_for_key(sal);
        let clave = self.clave(de)?;
        clave
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut datos)
            .ok()?;
        let junto = [sal.as_slice(), &datos].concat();
        Some(URL_SAFE_NO_PAD.encode(junto))
    }

    /// Lo abre, si lo cerró quien dice con este mismo enlace.
    #[must_use]
    pub fn abrir(&self, de: De, cerrado: &str) -> Option<String> {
        if cerrado.len() > TOPE * 4 / 3 {
            return None;
        }
        let mut junto = URL_SAFE_NO_PAD.decode(cerrado).ok()?;
        let datos = junto.split_off_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(&junto).ok()?;
        let mut datos = datos;
        let abierto = self
            .clave(de)?
            .open_in_place(nonce, Aad::empty(), &mut datos)
            .ok()?;
        String::from_utf8(abierto.to_vec()).ok()
    }
}

/// `Vec::split_off` sin caerse si es más corto.
trait SplitOff {
    fn split_off_checked(&mut self, en: usize) -> Option<Vec<u8>>;
}

impl SplitOff for Vec<u8> {
    fn split_off_checked(&mut self, en: usize) -> Option<Vec<u8>> {
        (self.len() > en).then(|| self.split_off(en))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_lo_abre_quien_tiene_el_enlace_y_en_su_direccion() {
        let (llave, otra) = (Llave::nueva(), Llave::nueva());
        let cerrado = llave.cerrar(De::Mac, "hola, año").expect("cierra");
        assert_eq!(llave.abrir(De::Mac, &cerrado).as_deref(), Some("hola, año"));
        assert_eq!(llave.abrir(De::Navegador, &cerrado), None);
        assert_eq!(otra.abrir(De::Mac, &cerrado), None);
        let mut tocado = cerrado.clone().into_bytes();
        tocado[20] ^= 1;
        assert_eq!(
            llave.abrir(De::Mac, &String::from_utf8_lossy(&tocado)),
            None
        );
        for mala in ["", "AAAA", "no es base64 ñ"] {
            assert_eq!(llave.abrir(De::Mac, mala), None);
        }
        assert_ne!(cerrado, llave.cerrar(De::Mac, "hola, año").expect("cierra"));
    }

    #[test]
    fn las_salas_no_dicen_el_secreto_y_son_distintas() {
        let llave = Llave::de([7; 32]);
        let (uno, otro) = (llave.sala(De::Mac), llave.sala(De::Navegador));
        assert_eq!((uno.len(), otro.len()), (32, 32));
        assert_ne!(uno, otro);
        assert_ne!(uno, Llave::de([8; 32]).sala(De::Mac));
    }

    /// Lo mismo que tiene que dar la página. Sacado con `crypto.subtle` en `tests/pagina.mjs`.
    #[test]
    fn sale_lo_mismo_que_en_el_navegador() {
        let llave = Llave::de([7; 32]);
        assert_eq!(
            llave.sala(De::Mac),
            include_str!("../tests/sala-mac.txt").trim()
        );
    }

    #[test]
    fn todo_lo_secreto_va_detras_de_la_almohadilla() {
        let llave = Llave::de([7; 32]);
        let e = llave.enlace(
            "https://ejemplo.org/enviar/",
            &["uno.org".into(), "dos.org".into()],
        );
        let (delante, detras) = e.split_once('#').expect("almohadilla");
        assert_eq!(delante, "https://ejemplo.org/enviar/");
        assert_eq!(
            detras,
            "1.BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc.uno.org~dos.org"
        );
    }
}

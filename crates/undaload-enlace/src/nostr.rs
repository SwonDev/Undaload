//! Lo justo de Nostr (NIP-01): mensajes sueltos y firmados que un repetidor pasa a quien escucha y no guarda.

use k256::schnorr::SigningKey;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// Lo más que se lee de un repetidor de una vez.
pub const TOPE: usize = 128 * 1024;

/// Quien firma los mensajes de un enlace: una clave que nace y muere con él.
pub struct Firma(SigningKey);

impl Default for Firma {
    fn default() -> Self {
        Self::nueva()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// De qué clase es lo de una sala: una de las que los repetidores no guardan, repartidas para que no digan de quién son.
#[must_use]
pub fn clase(sala: &str) -> u32 {
    let suma = Sha256::digest(sala.as_bytes());
    20_000 + (u32::from(suma[0]) << 8 | u32::from(suma[1])) % 10_000
}

impl Firma {
    #[must_use]
    pub fn nueva() -> Self {
        loop {
            // Casi cualquier número vale; el que no, se vuelve a tirar.
            if let Ok(clave) = SigningKey::from_slice(&rand::random::<[u8; 32]>()) {
                return Self(clave);
            }
        }
    }

    /// Un mensaje para esa sala, listo para mandar.
    #[must_use]
    pub fn mensaje(&self, sala: &str, contenido: &str, ahora: u64) -> Option<String> {
        let quien = hex(&self.0.verifying_key().to_bytes());
        let (clase, marcas) = (clase(sala), json!([["x", sala]]));
        let id = json!([0, quien, ahora, clase, marcas, contenido]).to_string();
        let id = Sha256::digest(id.as_bytes());
        let sello = self.0.sign_raw(&id, &rand::random()).ok()?;
        let mensaje = json!(["EVENT", {
            "id": hex(&id), "pubkey": quien, "created_at": ahora, "kind": clase,
            "tags": marcas, "content": contenido, "sig": hex(&sello.to_bytes()),
        }]);
        Some(mensaje.to_string())
    }
}

/// Lo que hay que decir para oír una sala.
#[must_use]
pub fn oir(sala: &str) -> String {
    json!(["REQ", "u", {"kinds": [clase(sala)], "#x": [sala]}]).to_string()
}

/// Lo que dice un repetidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dicho {
    /// Alguien ha escrito en la sala.
    Mensaje(String),
    /// Ya se está oyendo.
    SeOye,
    /// No deja oír o escribir.
    No,
    Otro,
}

/// Lee lo que manda un repetidor. No se comprueba la firma: lo que vale lo dice abrirlo con la llave del enlace.
#[must_use]
pub fn leer(texto: &str, sala: &str) -> Dicho {
    #[derive(Deserialize)]
    struct Mensaje {
        content: String,
        tags: Vec<Vec<String>>,
    }
    let Ok(Value::Array(partes)) = serde_json::from_str(texto) else {
        return Dicho::Otro;
    };
    match partes.first().and_then(Value::as_str) {
        Some("EVENT") => {
            let suyo = partes.into_iter().nth(2);
            let suyo = suyo.and_then(|m| serde_json::from_value::<Mensaje>(m).ok());
            suyo.filter(|m| m.tags.iter().any(|t| t.get(1).is_some_and(|s| s == sala)))
                .map_or(Dicho::Otro, |m| Dicho::Mensaje(m.content))
        }
        Some("EOSE") => Dicho::SeOye,
        Some("CLOSED" | "AUTH") => Dicho::No,
        Some("OK") if partes.get(2) == Some(&Value::Bool(false)) => Dicho::No,
        _ => Dicho::Otro,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use k256::schnorr::{Signature, VerifyingKey};

    #[test]
    fn el_mensaje_va_firmado_como_pide_el_protocolo() {
        let sala = "00112233445566778899aabbccddeeff";
        let dicho = Firma::nueva().mensaje(sala, "cerrado \"y\" con ñ", 1_800_000_000);
        let v: Value = serde_json::from_str(&dicho.expect("firma")).expect("es JSON");
        let m = &v[1];
        let id = json!([
            0,
            m["pubkey"],
            m["created_at"],
            m["kind"],
            m["tags"],
            m["content"]
        ]);
        let id = Sha256::digest(id.to_string().as_bytes());
        assert_eq!(m["id"], hex(&id));
        let bytes = |c: &str| -> Vec<u8> {
            let t = m[c].as_str().expect("texto");
            (0..t.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&t[i..i + 2], 16).expect("hex"))
                .collect()
        };
        let quien = VerifyingKey::from_slice(&bytes("pubkey")).expect("clave");
        let sello = Signature::try_from(bytes("sig").as_slice()).expect("sello");
        assert!(quien.verify_raw(&id, &sello).is_ok());
        let clase = m["kind"].as_u64().expect("número");
        assert!((20_000..30_000).contains(&clase), "no se guarda");
    }

    #[test]
    fn se_lee_lo_de_la_sala_y_lo_demas_no_estorba() {
        let m = |sala: &str| {
            json!(["EVENT", "u", {"content": "hola", "tags": [["x", sala]]}]).to_string()
        };
        assert_eq!(leer(&m("a"), "a"), Dicho::Mensaje("hola".into()));
        assert_eq!(leer(&m("b"), "a"), Dicho::Otro);
        assert_eq!(leer(r#"["EOSE","u"]"#, "a"), Dicho::SeOye);
        assert_eq!(leer(r#"["OK","1",false,"blocked"]"#, "a"), Dicho::No);
        for basura in [
            "",
            "{}",
            "[]",
            "[1]",
            r#"["EVENT"]"#,
            r#"["EVENT","u",{"content":1}]"#,
        ] {
            assert_eq!(leer(basura, "a"), Dicho::Otro, "{basura}");
        }
    }
}

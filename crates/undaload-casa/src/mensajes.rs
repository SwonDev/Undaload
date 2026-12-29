//! Lo que se dicen los aparatos, como lo define LocalSend 2.2.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub(crate) const VERSION: &str = "2.2";
pub(crate) const RAIZ: &str = "/api/localsend/v2";
/// Dice que al otro lado hay otro Undaload. Va donde LocalSend pone el modelo, y así lo enseña.
const MODELO: &str = "Mac con Undaload";

/// Un aparato, dicho por él mismo.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Presentacion {
    pub alias: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    #[serde(default)]
    pub fingerprint: String,
    /// No viene en las respuestas: ahí ya se sabe.
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub download: bool,
    /// Solo en lo que se dice a todos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
}

impl Presentacion {
    pub fn mia(alias: &str, huella: &crate::Huella, puerto: u16) -> Self {
        Self {
            alias: alias.to_owned(),
            version: VERSION.to_owned(),
            device_model: Some(MODELO.to_owned()),
            device_type: Some("desktop".to_owned()),
            fingerprint: huella.to_string(),
            port: puerto,
            protocol: "https".to_owned(),
            download: false,
            announce: None,
        }
    }

    pub fn es_undaload(&self) -> bool {
        self.device_model.as_deref() == Some(MODELO)
    }
}

/// Un archivo que se ofrece.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ficha {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    #[serde(default)]
    pub file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// El texto, si lo que se manda es un mensaje.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Fechas>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Fechas {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
}

/// ¿Me dejas mandarte esto?
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Oferta {
    pub info: Presentacion,
    pub files: HashMap<String, Ficha>,
}

/// Sí, y con esto se manda cada uno.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Acuerdo {
    pub session_id: String,
    pub files: HashMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_lo_que_dice_localsend_aunque_falten_cosas() {
        let p: Presentacion = serde_json::from_str(
            r#"{"alias":"Nice Orange","version":"2.0","deviceModel":"Samsung","deviceType":"nevera",
                "fingerprint":"x","port":53317,"protocol":"https","download":true,"announce":true,"nuevo":1}"#,
        )
        .unwrap();
        assert_eq!((p.port, p.announce), (53317, Some(true)));
        assert!(!p.es_undaload());
        let corta: Presentacion = serde_json::from_str(r#"{"alias":"A"}"#).unwrap();
        assert_eq!(corta.port, 0);
        let mia = Presentacion::mia(
            "Estudio",
            &crate::Huella::leer(&"AB".repeat(32)).unwrap(),
            5,
        );
        let texto = serde_json::to_string(&mia).unwrap();
        assert!(texto.contains(r#""deviceType":"desktop""#) && !texto.contains("announce"));
        assert!(
            serde_json::from_str::<Presentacion>(&texto)
                .unwrap()
                .es_undaload()
        );
    }
}

//! Cuánta conversación admite el modelo que atiende, dicho por quien lo sirve, y hasta dónde conviene llenarla.
//!
//! Cada servidor lo cuenta a su manera y alguno no lo cuenta: entonces se mira en el catálogo de modelos de la persona, que solo se lee.

use std::time::Duration;

use serde_json::Value;

use crate::client::ChatClient;

/// Lo que se espera a que conteste cada pregunta: o lo dice enseguida, o no lo dice.
const PLAZO: Duration = Duration::from_secs(2);
/// Una ficha de modelos mayor no la manda nadie.
const MAX_FICHA: usize = 1 << 20;
/// Con menos no cabe ni lo que Undine sabe de la app, y más no lo tiene ningún modelo: es que se ha leído otra cosa.
const CREIBLE: std::ops::RangeInclusive<u64> = 2_048..=16_777_216;
/// Lo que se llena como mucho de lo que admite: hace falta sitio para la respuesta y para resumir.
const PARTE: f64 = 0.7;
/// Los catálogos de modelos que puede tener la persona en su carpeta.
const CATALOGOS: [&str; 2] = [
    "~/.config/modelos-locales/catalogo-studio.json",
    "~/.minimax/modelos-locales.json",
];

/// Cuánta conversación cabe, en tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contexto {
    /// Lo que admite el modelo.
    pub tope: u32,
    /// Desde aquí conviene resumir lo viejo: más allá sigue cabiendo, pero la charla va pesada.
    pub resumir: u32,
}

/// Lo que se llena como mucho si la persona prefiere que resuma tarde: resumir también necesita sitio.
const PARTE_TARDE: f64 = 0.8;

impl Contexto {
    /// Con ese tope, y ligera hasta `ligera`.
    #[must_use]
    pub fn nuevo(tope: u32, ligera: u32) -> Self {
        let lleno = (f64::from(tope) * PARTE) as u32;
        Self {
            tope,
            resumir: ligera.min(lleno),
        }
    }

    /// Desde dónde se resume si la persona ha dicho cuántos tokens. Con cero lo decide la app.
    #[must_use]
    pub fn resumir_desde(self, elegido: u32) -> u32 {
        if elegido == 0 {
            return self.resumir;
        }
        elegido.min((f64::from(self.tope) * PARTE_TARDE) as u32)
    }
}

fn creible(v: &Value) -> Option<u32> {
    let n = v.as_u64().filter(|n| CREIBLE.contains(n))?;
    u32::try_from(n).ok()
}

/// La ficha de ese modelo en una lista. Si solo hay uno, es ese aunque lo llame de otra manera.
fn ficha<'a>(lista: &'a Value, modelo: &str) -> Option<&'a Value> {
    let todas = ["data", "models"]
        .iter()
        .find_map(|k| lista[*k].as_array())?;
    let se_llama = |f: &&Value| {
        ["id", "name", "model", "key"]
            .iter()
            .any(|k| f[*k].as_str() == Some(modelo))
    };
    todas
        .iter()
        .find(se_llama)
        .or_else(|| todas.first().filter(|_| todas.len() == 1))
}

/// En `/v1/models`: Splash y vLLM, `max_model_len`; otros, `context_length`; `llama-server`, dentro de `meta`.
fn en_la_lista(lista: &Value, modelo: &str) -> Option<u32> {
    let f = ficha(lista, modelo)?;
    [
        &f["loaded_context_length"],
        &f["max_model_len"],
        &f["context_length"],
        &f["context_window"],
        &f["meta"]["n_ctx"],
    ]
    .into_iter()
    .find_map(creible)
}

/// En lo que cuentan aparte `llama-server` (`/props`), Ollama (`/api/ps`) y LM Studio (`/api/v0/models`). De los dos últimos vale el
/// que tienen puesto: lo que admite el modelo de fábrica no es lo que van a dejar usar.
fn aparte(props: &Value, ollama: &Value, studio: &Value, modelo: &str) -> Option<u32> {
    let puesto = |lista: &Value, clave: &str| creible(&ficha(lista, modelo)?[clave]);
    creible(&props["default_generation_settings"]["n_ctx"])
        .or_else(|| puesto(ollama, "context_length"))
        .or_else(|| puesto(studio, "loaded_context_length"))
}

/// En un catálogo de la persona, con cada modelo por su nombre.
fn en_el_catalogo(catalogo: &Value, modelo: &str) -> Option<u32> {
    creible(&catalogo[modelo]["contexto"])
}

fn deja_pedir(lista: &Value, modelo: &str) -> bool {
    let de_quien = ficha(lista, modelo).and_then(|f| f["owned_by"].as_str());
    match de_quien {
        Some("splash") => true,
        Some("gestor-local") => modelo.contains("muse-glimmer"),
        _ => false,
    }
}

fn de_los_catalogos(modelo: &str) -> Option<u32> {
    CATALOGOS
        .iter()
        .filter_map(|ruta| std::fs::read(crate::expand_home(ruta)).ok())
        .filter_map(|datos| serde_json::from_slice::<Value>(&datos).ok())
        .filter_map(|catalogo| en_el_catalogo(&catalogo, modelo))
        .min()
}

impl ChatClient {
    /// Los tokens que admite ese modelo en este servidor. Nada, si no hay manera de saberlo.
    pub async fn contexto(&self, modelo: &str) -> Option<u32> {
        let base = self.base().trim_end_matches('/').to_owned();
        let lista = self.leer(&format!("{base}/models")).await;
        if let Some(n) = en_la_lista(&lista, modelo) {
            return Some(n);
        }
        // Lo demás solo se le pregunta a uno de este Mac o de casa: a uno de Internet no se le va llamando a otras puertas.
        if !crate::ocurrente::es_de_este_mac(&base) {
            return None;
        }
        let raiz = base.trim_end_matches("/v1").to_owned();
        let otras = [
            format!("{raiz}/props"),
            format!("{raiz}/api/ps"),
            format!("{raiz}/api/v0/models"),
        ];
        let (props, ollama, studio) = tokio::join!(
            self.leer(&otras[0]),
            self.leer(&otras[1]),
            self.leer(&otras[2])
        );
        if let Some(n) = aparte(&props, &ollama, &studio, modelo) {
            return Some(n);
        }
        let modelo = modelo.to_owned();
        tokio::task::spawn_blocking(move || de_los_catalogos(&modelo))
            .await
            .ok()?
    }

    /// ¿Deja quien lo sirve pedir herramientas que solo se han leído en la charla? Otros solo dejan las declaradas. Comprobado con estos el
    /// 29-12-2026.
    pub async fn deja_pedir_lo_leido(&self, modelo: &str) -> bool {
        let base = self.base().trim_end_matches('/');
        deja_pedir(&self.leer(&format!("{base}/models")).await, modelo)
    }

    async fn leer(&self, url: &str) -> Value {
        tokio::time::timeout(PLAZO, self.ficha_de(url, MAX_FICHA))
            .await
            .ok()
            .flatten()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cada_servidor_lo_dice_a_su_manera() {
        let de = |ficha: Value| en_la_lista(&json!({"object": "list", "data": [ficha]}), "uno");
        assert_eq!(
            de(json!({"id": "uno", "max_model_len": 262_144, "context_length": 262_144})),
            Some(262_144)
        );
        assert_eq!(
            de(json!({"id": "uno", "meta": {"n_ctx_train": 1_048_576, "n_ctx": 65_536}})),
            Some(65_536)
        );
        // El gestor del Studio lista los modelos y no dice cuánto admiten.
        assert_eq!(de(json!({"id": "uno", "display_name": "Uno"})), None);
        // Un cero, o un disparate, es que no se sabe.
        assert_eq!(de(json!({"id": "uno", "context_length": 0})), None);
        assert_eq!(de(json!({"id": "uno", "context_length": "mucho"})), None);
    }

    #[test]
    fn lo_leido_solo_se_pide_donde_se_ha_comprobado() {
        let de = |quien: &str, modelo: &str| {
            deja_pedir(
                &json!({"data": [{"id": modelo, "owned_by": quien}]}),
                modelo,
            )
        };
        assert!(de("splash", "qwen4-35b") && de("gestor-local", "muse-glimmer-1.5-30b"));
        assert!(!de("gestor-local", "otro") && !de("llamacpp", "qwen4-35b"));
        assert!(!deja_pedir(&Value::Null, "uno"));
    }

    #[test]
    fn con_varios_modelos_solo_vale_lo_del_que_atiende() {
        let lista = json!({"data": [
            {"id": "uno", "context_length": 8_192},
            {"id": "dos", "context_length": 131_072},
        ]});
        assert_eq!(en_la_lista(&lista, "dos"), Some(131_072));
        assert_eq!(en_la_lista(&lista, "tres"), None);
    }

    #[test]
    fn de_ollama_y_lm_studio_cuenta_el_puesto_y_no_el_de_fabrica() {
        let nada = Value::Null;
        let ollama = json!({"models": [{"name": "uno", "context_length": 32_768}]});
        assert_eq!(aparte(&nada, &ollama, &nada, "uno"), Some(32_768));
        let studio = json!({"data": [
            {"id": "uno", "max_context_length": 1_048_576, "loaded_context_length": 16_384},
            {"id": "dos", "max_context_length": 1_048_576},
        ]});
        assert_eq!(aparte(&nada, &nada, &studio, "uno"), Some(16_384));
        assert_eq!(aparte(&nada, &nada, &studio, "dos"), None);
        let props = json!({"default_generation_settings": {"n_ctx": 65_536}});
        assert_eq!(aparte(&props, &nada, &nada, "uno"), Some(65_536));
    }

    #[test]
    fn del_catalogo_de_la_persona_se_lee_el_que_tiene_puesto() {
        let catalogo = json!({"muse": {"contexto": 524_288, "contexto_max": 1_048_576}, "raro": 3});
        assert_eq!(en_el_catalogo(&catalogo, "muse"), Some(524_288));
        assert_eq!(en_el_catalogo(&catalogo, "raro"), None);
        assert_eq!(en_el_catalogo(&catalogo, "otro"), None);
    }

    #[test]
    fn se_resume_antes_de_que_pese_y_siempre_antes_del_tope() {
        assert_eq!(Contexto::nuevo(262_144, 29_000).resumir, 29_000);
        let corto = Contexto::nuevo(32_768, 100_000);
        assert_eq!((corto.tope, corto.resumir), (32_768, 22_937));
        // Lo que elija la persona manda, mientras quepa.
        let largo = Contexto::nuevo(524_288, 192_000);
        assert_eq!(largo.resumir_desde(0), 192_000);
        assert_eq!(largo.resumir_desde(100_000), 100_000);
        assert_eq!(largo.resumir_desde(400_000), 400_000);
        assert_eq!(corto.resumir_desde(400_000), 26_214);
    }
}

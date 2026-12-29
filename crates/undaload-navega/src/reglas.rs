//! Lo que se cumple siempre, con filtro o sin él y en cualquier web: nada llega a este Mac, nada va sin
//! cifrar y nadie deja galletas en la página de otro.

use serde_json::{Value, json};

/// Webs en las que se deja todo menos esto llevan solo [`de_siempre`]; las demás, también [`de_otros`].
///
/// WebKit no pasa por el intermediario lo que va a `127.0.0.1` ni a `localhost`: va derecho, y en este Mac
/// atienden los motores de la app. Se corta aquí, también al redirigir, desde un trabajador y por WebSocket.
/// `WebKit` ya ha pasado a cifras corrientes las direcciones escritas raras (`2130706433`, `127.1`).
#[must_use]
pub fn de_siempre(sin_cifrar: &[String]) -> String {
    let corta =
        |filtro: &str| json!({"trigger": {"url-filter": filtro}, "action": {"type": "block"}});
    let mut reglas = vec![
        corta(r"^[a-z]+://([^/?#]*@)?127\."),
        corta(r"^[a-z]+://([^/?#]*@)?0\."),
        corta(r"^[a-z]+://([^/?#]*@)?localhost\.?[:/]"),
        corta(r"^[a-z]+://[^/?#]*\.localhost\.?[:/]"),
        // Por su número de IPv6 no se llega a ninguna web corriente, y sí a este Mac.
        corta(r"^[a-z]+://([^/?#]*@)?\["),
    ];
    reglas.push(json!({
        "trigger": {"url-filter": "^http://"},
        "action": {"type": "make-https"},
    }));
    // Van detrás de la de cifrar y solo la quitan a ella: las de arriba se repiten después.
    let deja: Vec<Value> = std::iter::once(".onion")
        .map(|t| format!("^http://[^/?#]*{}[:/]", escapar(t)))
        .chain(sin_cifrar.iter().map(|s| format!("^http://{}[:/]", escapar(s))))
        .map(|filtro| {
            json!({"trigger": {"url-filter": filtro}, "action": {"type": "ignore-previous-rules"}})
        })
        .collect();
    let de_este_mac = reglas[..5].to_vec();
    reglas.extend(deja);
    reglas.extend(de_este_mac);
    Value::Array(reglas).to_string()
}

/// Con el router no se sale de él: ni un dibujo de fuera, que diría a otro qué router es.
#[must_use]
pub fn del_router(suyos: &[String]) -> String {
    let mut reglas = vec![json!({"trigger": {"url-filter": ".*"}, "action": {"type": "block"}})];
    let deja = suyos
        .iter()
        .flat_map(|s| ["https?", "wss?"].map(|e| format!("^{e}://{}[:/]", escapar(s))))
        .chain(["data", "blob", "about"].map(|e| format!("^{e}:")));
    reglas.extend(deja.map(|filtro| {
        json!({"trigger": {"url-filter": filtro}, "action": {"type": "ignore-previous-rules"}})
    }));
    Value::Array(reglas).to_string()
}

/// Mientras el asistente prueba un mando sin que la persona haya dicho que sí, los guiones de la página no hablan con nadie:
/// ni piden, ni mandan, ni dejan una baliza, ni abren un canal. Se cierra todo porque `WebKit` no distingue lo que pide de
/// lo que manda: `request-method` mira cómo se abrió la página, y no cómo va cada petición.
#[must_use]
pub fn sin_hablar() -> String {
    json!([{
        "trigger": {"url-filter": ".*", "resource-type": ["fetch", "websocket", "ping", "raw", "other"]},
        "action": {"type": "block"},
    }])
    .to_string()
}

/// Las galletas de terceros y unos cuantos rastreadores que están en media Internet, para que el navegador no
/// salga desnudo mientras llegan las listas.
#[must_use]
pub fn de_otros() -> String {
    /// Solo sirven para seguir a la gente o para poner anuncios.
    const RASTREAN: [&str; 24] = [
        "2mdn.net",
        "adnxs.com",
        "adsrvr.org",
        "amazon-adsystem.com",
        "bluekai.com",
        "casalemedia.com",
        "criteo.com",
        "criteo.net",
        "demdex.net",
        "doubleclick.net",
        "google-analytics.com",
        "googleadservices.com",
        "googlesyndication.com",
        "hotjar.com",
        "krxd.net",
        "moatads.com",
        "outbrain.com",
        "pubmatic.com",
        "quantserve.com",
        "rubiconproject.com",
        "scorecardresearch.com",
        "smartadserver.com",
        "taboola.com",
        "teads.tv",
    ];
    let mut reglas = vec![json!({
        "trigger": {"url-filter": ".*", "load-type": ["third-party"]},
        "action": {"type": "block-cookies"},
    })];
    reglas.extend(RASTREAN.iter().map(|servidor| {
        json!({
            "trigger": {
                "url-filter": format!("^[^:]+://+([^:/]+\\.)?{}[:/]", escapar(servidor)),
                "load-type": ["third-party"],
            },
            "action": {"type": "block"},
        })
    }));
    Value::Array(reglas).to_string()
}

fn escapar(servidor: &str) -> String {
    servidor.replace('.', "\\.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_de_este_mac_manda_sobre_cualquier_permiso() {
        let reglas: Vec<Value> =
            serde_json::from_str(&de_siempre(&["viejo.example".to_owned()])).expect("json");
        let ultimo_permiso = reglas
            .iter()
            .rposition(|r| r["action"]["type"] == "ignore-previous-rules")
            .expect("hay permisos");
        let detras: Vec<&str> = reglas[ultimo_permiso + 1..]
            .iter()
            .map(|r| r["trigger"]["url-filter"].as_str().expect("filtro"))
            .collect();
        assert_eq!(detras.len(), 5);
        assert!(detras[0].contains("127"));
        assert!(de_siempre(&["viejo.example".to_owned()]).contains(r"^http://viejo\\.example[:/]"));
    }
}

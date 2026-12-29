//! Lo que tienen en común leer una web y manejarla: cómo cuenta Blood lo que pide una página y cómo se le contesta.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use undaload_navega::{direccion, documento};
use undaload_sources::veto::{self, Donde};
use url::Url;

use crate::red::{Pide, Traido};
use crate::tuberia::Blood;

/// Ni se ven aquí ni cambian el texto. Lo que va por su propia conexión tampoco tendría por dónde salir.
pub(crate) const NO_HACEN_FALTA: [&str; 11] = [
    "Image",
    "Media",
    "Font",
    "TextTrack",
    "Ping",
    "Prefetch",
    "Manifest",
    "EventSource",
    "WebSocket",
    "CSPViolationReport",
    "SignedExchange",
];

/// Lo que se lee como página.
const SE_LEEN: [&str; 3] = ["text/html", "application/xhtml+xml", "text/plain"];

pub(crate) fn sitio(u: &Url) -> String {
    direccion::sitio(u.as_str()).unwrap_or_default()
}

pub(crate) fn de_texto(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// Lo que manda, byte a byte: en `postData` lo que no es texto llega cambiado. Nada si dice que manda algo y no se ve. Un
/// flujo no lo dice y sale vacío: lo que no se ve no sale nunca.
fn cuerpo_de(pide: &Value) -> Option<Option<Vec<u8>>> {
    let Some(trozos) = pide["postDataEntries"].as_array() else {
        return (pide["hasPostData"] != json!(true)).then_some(None);
    };
    let mut todo = Vec::new();
    for trozo in trozos {
        todo.extend(STANDARD.decode(trozo["bytes"].as_str()?).ok()?);
    }
    Some(Some(todo))
}

/// Lo que se le dice de lo que ha contestado el servidor. El cuerpo ya va entero y sin comprimir, y una cabecera que no
/// admita haría que se quedara esperando.
fn pasa(nombre: &str, valor: &str) -> bool {
    const NO: [&str; 6] = [
        "content-encoding",
        "content-length",
        "transfer-encoding",
        "connection",
        "keep-alive",
        "strict-transport-security",
    ];
    !NO.contains(&nombre.to_ascii_lowercase().as_str())
        && valor.chars().all(|c| c == '\t' || !c.is_control())
}

/// Lo que pide una página, tal como lo cuenta Blood. Nada si no se entiende o dice que manda algo y no se ve.
pub(crate) fn pide(suyo: &Value, idiomas: &str, principal: bool) -> Option<Pide> {
    let cabeceras = suyo["headers"].as_object().into_iter().flatten();
    let mut cabeceras: Vec<_> = cabeceras.map(|(n, v)| (n.clone(), de_texto(v))).collect();
    // La pone quien habla con la red, y Blood no llega a hacerlo.
    cabeceras.push(("accept-language".to_owned(), idiomas.to_owned()));
    Some(Pide {
        url: Url::parse(suyo["url"].as_str()?).ok()?,
        metodo: suyo["method"].as_str()?.to_owned(),
        cabeceras,
        cuerpo: cuerpo_de(suyo)?,
        principal,
    })
}

/// ¿Es de lo que Undaload no abre?
pub(crate) fn vetada(direccion: &str, titulo: &str) -> bool {
    veto::enlace_vetado(direccion) || veto::vetado(titulo, Donde::Corriente)
}

/// Se queda sin ello, y la página sigue.
pub(crate) fn negar(blood: &Blood, sesion: &str, id: &str, por: &str) {
    let no = json!({"requestId": id, "errorReason": por});
    blood.mandar("Fetch.failRequest", sesion, &no);
}

/// Le da lo que ha contestado el servidor.
pub(crate) fn dar(blood: &Blood, sesion: &str, id: &str, traido: &Traido) {
    let cabeceras: Vec<Value> = traido
        .cabeceras
        .iter()
        .filter(|(n, v)| pasa(n, v))
        .map(|(n, v)| json!({"name": n, "value": v}))
        .collect();
    contestar(
        blood,
        sesion,
        id,
        traido.estado,
        &json!(cabeceras),
        &traido.cuerpo,
    );
}

/// Le dice que vaya a la misma dirección, cifrada.
pub(crate) fn cifrar(blood: &Blood, sesion: &str, id: &str, url: Url) {
    let va = json!([{"name": "Location", "value": direccion::cifrada(url).as_str()}]);
    contestar(blood, sesion, id, 307, &va, &[]);
}

/// No hay página nueva: se queda en la que está.
pub(crate) fn nada(blood: &Blood, sesion: &str, id: &str) {
    contestar(blood, sesion, id, 204, &json!([]), &[]);
}

fn contestar(blood: &Blood, sesion: &str, id: &str, estado: u16, cabeceras: &Value, cuerpo: &[u8]) {
    let si = json!({
        "requestId": id, "responseCode": estado, "responseHeaders": cabeceras,
        "body": STANDARD.encode(cuerpo),
    });
    blood.mandar("Fetch.fulfillRequest", sesion, &si);
}

/// ¿Es algo que se lee, y no un archivo?
pub(crate) fn es_pagina(traido: &Traido) -> bool {
    let clase = traido.dice("content-type").unwrap_or("text/html");
    let clase = clase.split(';').next().unwrap_or_default().trim();
    let de_bajar = traido.dice("content-disposition").is_some_and(|d| {
        d.trim_start()
            .to_ascii_lowercase()
            .starts_with("attachment")
    });
    !de_bajar && SE_LEEN.iter().any(|s| clase.eq_ignore_ascii_case(s))
}

/// ¿Es un archivo de los que sabe leer Undaload?
pub(crate) fn es_documento(url: &Url, traido: &Traido) -> bool {
    documento::es_de_leer(
        traido.dice("content-type"),
        traido.dice("content-disposition"),
        url.as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_manda_va_entero_o_no_va() {
        let con = |mas: Value| {
            let mut pide = json!({"method": "POST"});
            for (n, v) in mas.as_object().expect("objeto") {
                pide[n] = v.clone();
            }
            cuerpo_de(&pide)
        };
        let trozos = json!([{"bytes": "/wBB"}, {"bytes": "QkM="}]);
        let binario = con(json!({"hasPostData": true, "postDataEntries": trozos}));
        assert_eq!(binario, Some(Some(vec![255, 0, 65, 66, 67])));
        assert_eq!(con(json!({})), Some(None));
        assert_eq!(con(json!({"hasPostData": true})), None);
        assert_eq!(con(json!({"postDataEntries": [{"bytes": "¡no!"}]})), None);
    }
}

//! Otra opinión sobre un archivo: se le pregunta a VirusTotal, que lo compara con decenas de antivirus.
//!
//! Solo va la huella, que no permite reconstruir el archivo, y la clave de la persona, que va en su cabecera y en
//! ninguna otra parte. El archivo no se envía nunca: aquí no hay ninguna función que lo haga. Que no lo conozcan no
//! quiere decir que esté limpio.

use serde_json::Value;

use crate::cuentas::{Clave, Sitio};
use crate::net::Request;

const ARCHIVOS: &str = "https://www.virustotal.com/api/v3/files/";
/// La página de una huella, para verla con el navegador.
const PAGINA: &str = "https://www.virustotal.com/gui/file/";

/// Lo que contesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opinion {
    /// Nadie se la ha enseñado antes.
    NoLaConoce,
    /// Lo que dijeron la última vez que se miró.
    Conocida {
        /// Los que dicen que es malo.
        malos: u64,
        /// Los que lo ven raro.
        raros: u64,
        /// Todos los que dijeron algo.
        miraron: u64,
        /// Cuándo, en segundos Unix.
        cuando: Option<i64>,
    },
}

/// ¿Es una huella SHA-256? Lo que no lo sea no sale.
fn es_huella(texto: &str) -> bool {
    texto.len() == 64 && texto.bytes().all(|b| b.is_ascii_hexdigit())
}

/// La pregunta por una huella. Nada si no lo es.
#[must_use]
pub fn pregunta(huella: &str, clave: &Clave) -> Option<Request> {
    es_huella(huella).then(|| {
        Request::get(
            format!("{ARCHIVOS}{}", huella.to_ascii_lowercase()),
            cabeceras(clave),
        )
    })
}

/// Con qué se presenta: la clave de la persona y nada más.
pub(crate) fn cabeceras(clave: &Clave) -> Vec<(String, String)> {
    vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("x-apikey".to_owned(), clave.en_claro().to_owned()),
    ]
}

/// Dónde se ve en su web.
#[must_use]
pub fn pagina(huella: &str) -> Option<String> {
    es_huella(huella).then(|| format!("{PAGINA}{}", huella.to_ascii_lowercase()))
}

/// Entiende lo que ha contestado.
///
/// # Errors
/// Lo que hay que decirle a la persona si la clave no vale, si se han gastado las preguntas o si no se entiende.
pub fn leer(estado: u16, cuerpo: &str) -> Result<Opinion, String> {
    let nombre = Sitio::VirusTotal.nombre();
    match estado {
        200 => {}
        404 => return Ok(Opinion::NoLaConoce),
        401 | 403 => {
            return Err(format!(
                "{nombre} ya no reconoce tu clave. Conéctala otra vez en Ajustes"
            ));
        }
        429 => {
            return Err(format!(
                "Has gastado las preguntas que {nombre} da gratis. Son 4 por minuto y 500 al día: prueba más tarde"
            ));
        }
        _ => return Err(format!("{nombre} no contesta ahora mismo")),
    }
    let raro = || format!("{nombre} ha contestado algo que no se entiende");
    let v: Value = serde_json::from_str(cuerpo).map_err(|_| raro())?;
    let suyo = &v["data"]["attributes"];
    let cuentas = suyo["last_analysis_stats"].as_object().ok_or_else(raro)?;
    let de = |que: &str| cuentas.get(que).and_then(Value::as_u64).unwrap_or(0);
    let (malos, raros) = (de("malicious"), de("suspicious"));
    let miraron = malos + raros + de("undetected") + de("harmless");
    if miraron == 0 {
        // La conoce, pero nadie la ha mirado: no se sabe más que si no la conociera.
        return Ok(Opinion::NoLaConoce);
    }
    Ok(Opinion::Conocida {
        malos,
        raros,
        miraron,
        cuando: suyo["last_analysis_date"].as_i64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUELLA: &str = "275A021BBFB6489E54D471899F7DB9D1663FC695EC2FE2A2C4538AABF651FD0F";

    #[test]
    fn solo_sale_la_huella_y_la_clave_va_en_su_cabecera() {
        let clave = Clave::nueva("abc123").expect("vale");
        let p = pregunta(HUELLA, &clave).expect("es una huella");
        assert_eq!(p.url, format!("{ARCHIVOS}{}", HUELLA.to_lowercase()));
        assert!(!p.url.contains("abc123"));
        assert_eq!(p.header("x-apikey"), Some("abc123"));
        for no in [
            "",
            "/Users/ana/Documents/nomina.pdf",
            &HUELLA[1..],
            &format!("{HUELLA}?x"),
        ] {
            assert!(pregunta(no, &clave).is_none(), "{no}");
            assert!(pagina(no).is_none(), "{no}");
        }
    }

    #[test]
    fn se_entiende_lo_que_contesta() {
        let cuerpo = r#"{"data":{"attributes":{"last_analysis_date":1700000000,"last_analysis_stats":{"malicious":61,"suspicious":1,"undetected":8,"harmless":0,"timeout":2}}}}"#;
        assert_eq!(
            leer(200, cuerpo),
            Ok(Opinion::Conocida {
                malos: 61,
                raros: 1,
                miraron: 70,
                cuando: Some(1_700_000_000)
            })
        );
        assert_eq!(leer(404, "{}"), Ok(Opinion::NoLaConoce));
        assert!(leer(401, "{}").expect_err("clave").contains("clave"));
        assert!(leer(429, "{}").expect_err("tope").contains("más tarde"));
        assert!(leer(500, "").is_err() && leer(200, "<html>").is_err() && leer(200, "{}").is_err());
    }
}

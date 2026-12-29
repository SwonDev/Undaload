//! Análisis de cabeceras HTTP, rangos y validadores para descargas directas.

use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_TYPE, ETAG, LAST_MODIFIED,
};

use super::rutas::{dividir_extension, nombre_desde_content_disposition};
use super::{DE_EMISION, PAGINAS};

/// Rango válido extraído de `Content-Range: bytes inicio-fin/total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RangoContenido {
    pub(super) inicio: u64,
    pub(super) fin: u64,
    pub(super) total: u64,
}

/// Cabeceras relevantes de una respuesta HTTP leídas en un único punto.
#[derive(Clone, Debug, Default)]
pub(super) struct MetadatosRespuesta {
    pub(super) etag: Option<String>,
    pub(super) last_modified: Option<String>,
    pub(super) content_length: Option<u64>,
    pub(super) content_range: Option<RangoContenido>,
    /// Tamaño total estimado del archivo (para `206`, el de `Content-Range`; si no, `Content-Length`).
    pub(super) total_estimado: Option<u64>,
    pub(super) acepta_rangos: bool,
    pub(super) tipo: String,
    pub(super) es_adjunto: bool,
    pub(super) nombre_disposicion: Option<String>,
    /// La huella del archivo entero, si la dice el almacén.
    pub(super) huella: Option<String>,
    /// Lo que llega viene comprimido de esa manera, aunque no se haya pedido así.
    pub(super) comprimida: Option<String>,
}

impl MetadatosRespuesta {
    pub(super) fn desde(resp: &reqwest::Response) -> Self {
        let headers = resp.headers();
        let texto = |nombre| {
            headers
                .get(nombre)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let etag = texto(ETAG);
        let last_modified = texto(LAST_MODIFIED);
        let content_length = texto(CONTENT_LENGTH).and_then(|s| s.trim().parse::<u64>().ok());
        let content_range = texto(CONTENT_RANGE)
            .as_deref()
            .and_then(parsear_content_range);
        let total_estimado = if resp.status() == StatusCode::PARTIAL_CONTENT {
            content_range.map(|r| r.total)
        } else {
            content_length
        };
        let acepta_rangos =
            texto(ACCEPT_RANGES).is_some_and(|v| v.trim().eq_ignore_ascii_case("bytes"));
        let tipo = texto(CONTENT_TYPE).unwrap_or_default().to_ascii_lowercase();
        // Muchos escriben ahí el nombre con sus tildes, sin codificar.
        let disposicion = headers.get(CONTENT_DISPOSITION).map(|v| {
            String::from_utf8(v.as_bytes().to_vec())
                .unwrap_or_else(|e| e.as_bytes().iter().map(|b| char::from(*b)).collect())
        });
        let es_adjunto = disposicion.as_deref().is_some_and(|d| {
            d.trim_start()
                .to_ascii_lowercase()
                .starts_with("attachment")
        });
        let nombre_disposicion = disposicion
            .as_deref()
            .and_then(nombre_desde_content_disposition);
        // De uno guardado comprimido, la huella es la de lo comprimido y no la de lo que llega.
        let tal_cual = |nombre: &str| {
            let dice = headers.get(nombre).and_then(|v| v.to_str().ok());
            dice.is_none_or(|v| v.trim() == "identity")
        };
        let huella = headers
            .get_all("x-goog-hash")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(md5_de_google)
            .filter(|_| tal_cual("content-encoding") && tal_cual("x-goog-stored-content-encoding"));
        let comprimida = texto(CONTENT_ENCODING)
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty() && v != "identity");
        Self {
            comprimida,
            etag,
            last_modified,
            content_length,
            content_range,
            total_estimado,
            acepta_rangos,
            tipo,
            es_adjunto,
            nombre_disposicion,
            huella,
        }
    }
}

/// El MD5 en hexadecimal de «crc32c=…,md5=…», que Google Cloud Storage escribe en base64. itch.io guarda ahí.
fn md5_de_google(cabecera: &str) -> Option<String> {
    use base64::Engine as _;
    let suya = cabecera
        .split(',')
        .find_map(|p| p.trim().strip_prefix("md5="))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(suya.trim())
        .ok()?;
    (bytes.len() == 16).then(|| crate::hash::hexadecimal(&bytes))
}

/// Parsea `Content-Range: bytes inicio-fin/total`, rechazando totales desconocidos (`*`).
pub(super) fn parsear_content_range(header: &str) -> Option<RangoContenido> {
    let cuerpo = header.trim().strip_prefix("bytes")?.trim();
    let (intervalo, total_str) = cuerpo.split_once('/')?;
    if total_str.trim() == "*" {
        return None;
    }
    let total = total_str.trim().parse::<u64>().ok()?;
    let (ini_str, fin_str) = intervalo.split_once('-')?;
    let inicio = ini_str.trim().parse::<u64>().ok()?;
    let fin = fin_str.trim().parse::<u64>().ok()?;
    (inicio <= fin && fin < total).then_some(RangoContenido { inicio, fin, total })
}

/// ¿Hay que descomprimir lo que llega para tener el archivo? Uno que ya es un `.gz` se guarda como viene: hay servidores que
/// lo cuentan como si lo comprimieran ellos.
pub(super) fn hay_que_abrirla(meta: &MetadatosRespuesta, nombre: &str) -> Option<bool> {
    const YA_LO_ES: [&str; 6] = ["gz", "tgz", "taz", "svgz", "emz", "wmz"];
    let como = meta.comprimida.as_deref()?;
    let extension = dividir_extension(nombre).1.map(str::to_ascii_lowercase);
    if extension.is_some_and(|e| YA_LO_ES.contains(&e.as_str())) {
        return Some(false);
    }
    matches!(como, "gzip" | "x-gzip").then_some(true)
}

/// ¿Ya no vale el enlace? Repetir la petición no lo arregla: hace falta otro.
pub(super) fn enlace_perdido(status: StatusCode) -> bool {
    matches!(status.as_u16(), 401 | 403 | 404 | 410)
}

/// ¿Ha llegado una página o un aviso donde tenía que haber un archivo que se llama `nombre`?
/// `seguro`: ya consta que ahí había un archivo, así que no hace falta que el nombre lo diga.
pub(super) fn es_pagina_y_no_archivo(
    meta: &MetadatosRespuesta,
    nombre: &str,
    seguro: bool,
) -> bool {
    let tipo = meta.tipo.split(';').next().unwrap_or_default().trim();
    let extension = dividir_extension(nombre).1.map(str::to_ascii_lowercase);
    let extension = extension.as_deref();
    let es_de = |suyas: &[&str]| extension.is_some_and(|e| suyas.contains(&e));
    let sospechoso = match tipo {
        "text/html" | "application/xhtml+xml" => !es_de(&PAGINAS),
        _ if DE_EMISION.iter().any(|t| tipo.contains(t)) => !es_de(&PAGINAS),
        "application/json" | "application/problem+json" => !es_de(&["json", "geojson", "map"]),
        _ => false,
    };
    sospechoso && !meta.es_adjunto && (seguro || extension.is_some())
}

/// Al empezar desde cero solo vale `200 OK` o un `206` que empiece en 0 y declare el total.
pub(super) fn respuesta_completa_valida(status: StatusCode, meta: &MetadatosRespuesta) -> bool {
    match status {
        StatusCode::OK => true,
        StatusCode::PARTIAL_CONTENT => meta.content_range.is_some_and(|r| r.inicio == 0),
        _ => false,
    }
}

/// RFC 9110 §13.1.5: `If-Range` no admite ETags débiles (`W/"..."`).
pub(super) fn if_range_fuerte<'a>(
    etag: Option<&'a str>,
    last_modified: Option<&'a str>,
) -> Option<&'a str> {
    etag_fuerte(etag).or_else(|| last_modified.map(str::trim).filter(|lm| !lm.is_empty()))
}

/// Un `ETag` que promete los mismos bytes.
pub(super) fn etag_fuerte(etag: Option<&str>) -> Option<&str> {
    let etag = etag.map(str::trim).filter(|e| !e.is_empty())?;
    (!etag.starts_with("W/") && !etag.starts_with("w/")).then_some(etag)
}

/// ¿Dice la respuesta que ahora hay otra versión de lo que se tenía? Un trozo que no repite el `ETag` ni
/// la fecha no lo dice.
pub(super) fn es_otra_version(
    etag_antes: Option<&str>,
    fecha_antes: Option<&str>,
    ahora: &MetadatosRespuesta,
) -> bool {
    let fecha = |f: Option<&str>| {
        f.map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
    };
    match (etag_fuerte(etag_antes), etag_fuerte(ahora.etag.as_deref())) {
        (Some(antes), Some(ahora)) => antes != ahora,
        _ => fecha(fecha_antes)
            .zip(fecha(ahora.last_modified.as_deref()))
            .is_some_and(|(antes, ahora)| antes != ahora),
    }
}

/// ¿Se puede asegurar que otro servidor tiene el mismo archivo por lo que dice de él? Que no diga nada no
/// basta.
pub(super) fn consta_que_es_igual(
    etag_ref: Option<&str>,
    fecha_ref: Option<&str>,
    otro: &MetadatosRespuesta,
) -> bool {
    let consta = |uno: Option<&str>, otro: Option<&str>| {
        uno.map(str::trim).filter(|u| !u.is_empty()).is_some()
            && uno.map(str::trim) == otro.map(str::trim)
    };
    !es_otra_version(etag_ref, fecha_ref, otro)
        && (etag_fuerte(etag_ref).is_some()
            && etag_fuerte(etag_ref) == etag_fuerte(otro.etag.as_deref())
            || consta(fecha_ref, otro.last_modified.as_deref()))
}

/// Comprueba coherencia de `ETag` (preferente) o `Last-Modified` entre partes o espejos.
pub(super) fn validadores_coherentes(
    etag_ref: Option<&str>,
    lm_ref: Option<&str>,
    etag_resp: Option<&str>,
    lm_resp: Option<&str>,
) -> bool {
    if let Some(tag) = etag_ref.map(str::trim).filter(|s| !s.is_empty()) {
        return etag_resp.map(str::trim) == Some(tag);
    }
    if let Some(lm) = lm_ref.map(str::trim).filter(|s| !s.is_empty()) {
        return lm_resp.map(str::trim) == Some(lm);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_content_range_y_rechaza_invalidos() {
        assert_eq!(
            parsear_content_range("bytes 0-15/16"),
            Some(RangoContenido {
                inicio: 0,
                fin: 15,
                total: 16
            })
        );
        assert_eq!(parsear_content_range("bytes 0-5/*"), None);
        assert_eq!(parsear_content_range("bytes 10-5/16"), None);
        assert_eq!(parsear_content_range("bytes 0-16/16"), None);
        assert_eq!(parsear_content_range("items 0-5/16"), None);
    }

    #[test]
    fn if_range_omite_etag_debil_y_exige_coherencia() {
        assert_eq!(
            if_range_fuerte(Some("W/\"debil\""), Some("Mon, 1 Jan 2024")),
            Some("Mon, 1 Jan 2024")
        );
        assert_eq!(
            if_range_fuerte(Some("\"fuerte\""), Some("Mon, 1 Jan 2024")),
            Some("\"fuerte\"")
        );
        assert_eq!(if_range_fuerte(Some("W/\"debil\""), None), None);

        assert!(validadores_coherentes(
            Some("\"v1\""),
            None,
            Some("\"v1\""),
            None
        ));
        assert!(!validadores_coherentes(
            Some("\"v1\""),
            None,
            Some("\"v2\""),
            None
        ));
        assert!(!validadores_coherentes(Some("\"v1\""), None, None, None));
        assert!(validadores_coherentes(
            None,
            Some("Mon, 1 Jan 2024"),
            None,
            Some("Mon, 1 Jan 2024")
        ));
        assert!(!validadores_coherentes(
            None,
            Some("Mon, 1 Jan 2024"),
            None,
            Some("Tue, 2 Jan 2024")
        ));
    }

    #[test]
    fn una_pagina_solo_lo_es_donde_se_esperaba_otra_cosa() {
        let con = |tipo: &str, es_adjunto| MetadatosRespuesta {
            tipo: tipo.to_owned(),
            es_adjunto,
            ..Default::default()
        };
        let html = con("text/html; charset=utf-8", false);
        assert!(es_pagina_y_no_archivo(&html, "disco.iso", false));
        assert!(es_pagina_y_no_archivo(&html, "descarga", true));
        assert!(!es_pagina_y_no_archivo(&html, "descarga", false));
        assert!(!es_pagina_y_no_archivo(&html, "libro.html", true));
        let adjunta = con("text/html", true);
        assert!(!es_pagina_y_no_archivo(&adjunta, "disco.iso", true));
        let aviso = con("application/json", false);
        assert!(es_pagina_y_no_archivo(&aviso, "disco.iso", true));
        assert!(!es_pagina_y_no_archivo(&aviso, "datos.json", true));
        let emision = con("application/vnd.apple.mpegurl", false);
        assert!(es_pagina_y_no_archivo(&emision, "película.mp4", false));
        assert!(!es_pagina_y_no_archivo(&emision, "película.m3u8", true));
        let archivo = con("application/octet-stream", false);
        assert!(!es_pagina_y_no_archivo(&archivo, "disco.iso", true));
    }

    #[test]
    fn se_lee_la_huella_que_dice_el_almacen() {
        // La del texto vacío.
        let suya = Some("d41d8cd98f00b204e9800998ecf8427e".to_owned());
        assert_eq!(md5_de_google("md5=1B2M2Y8AsgTpgAmY7PhCfg=="), suya);
        assert_eq!(
            md5_de_google("crc32c=AAAAAA==, md5=1B2M2Y8AsgTpgAmY7PhCfg=="),
            suya
        );
        for no in ["crc32c=AAAAAA==", "md5=AAAA", "md5=¿?", ""] {
            assert_eq!(md5_de_google(no), None, "{no}");
        }
    }

    #[test]
    fn respuesta_completa_exige_200_o_206_desde_cero_con_total() {
        let ok_meta = MetadatosRespuesta::default();
        assert!(respuesta_completa_valida(StatusCode::OK, &ok_meta));
        assert!(!respuesta_completa_valida(StatusCode::CREATED, &ok_meta));
        assert!(!respuesta_completa_valida(
            StatusCode::PARTIAL_CONTENT,
            &ok_meta
        ));

        let desde_cero = MetadatosRespuesta {
            content_range: Some(RangoContenido {
                inicio: 0,
                fin: 9,
                total: 10,
            }),
            ..Default::default()
        };
        assert!(respuesta_completa_valida(
            StatusCode::PARTIAL_CONTENT,
            &desde_cero
        ));

        let desplazado = MetadatosRespuesta {
            content_range: Some(RangoContenido {
                inicio: 4,
                fin: 9,
                total: 10,
            }),
            ..Default::default()
        };
        assert!(!respuesta_completa_valida(
            StatusCode::PARTIAL_CONTENT,
            &desplazado
        ));
    }
}

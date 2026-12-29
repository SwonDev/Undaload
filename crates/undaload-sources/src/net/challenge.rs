//! Retos de Cloudflare o ddos-guard: se reconocen por la cabecera o por la página que ponen en medio.
//! La app no los resuelve: la fuente se da por bloqueada y descansa como tras cualquier fallo.

/// Detecta challenge Cloudflare/ddos-guard: la cabecera `cf-mitigated: challenge` o, solo en
/// respuestas HTML, los marcadores del interstitial (`Just a moment`, `_cf_chl_opt`,
/// `challenges.cloudflare.com`, `cf-turnstile`, `ddos-guard`, «Checking your browser»). En un JSON
/// o un XML esas palabras son datos: un título que las lleve no es un bloqueo.
pub fn detect_challenge(response: &super::transport::Response) -> bool {
    if response
        .header("cf-mitigated")
        .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
    {
        return true;
    }
    let body = String::from_utf8_lossy(&response.body);
    if es_json_o_xml(response.header("content-type"), &body) {
        return false;
    }
    body.contains("Just a moment")
        || body.contains("_cf_chl_opt")
        || body.contains("challenges.cloudflare.com")
        || body.contains("cf-turnstile")
        || body.contains("ddos-guard")
        || body.contains("Checking your browser")
}

/// ¿Son datos y no una página? Manda el cuerpo, porque hay servidores que declaran `text/html` o
/// `text/plain` para su JSON o su RSS; si no se reconoce, se atiende a lo que declaran.
fn es_json_o_xml(tipo: Option<&str>, cuerpo: &str) -> bool {
    let inicio: String = cuerpo
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .take(9)
        .collect::<String>()
        .to_ascii_lowercase();
    if ["{", "[", "<?xml", "<rss", "<feed", "<rdf"]
        .iter()
        .any(|marca| inicio.starts_with(marca))
    {
        return true;
    }
    tipo.is_some_and(|t| {
        let t = t.to_ascii_lowercase();
        !t.contains("html") && (t.contains("json") || t.contains("xml"))
    })
}

#[cfg(test)]
mod tests {
    use super::super::transport::Response;
    use super::*;

    fn response(status: u16, body: &'static str) -> Response {
        Response {
            status,
            headers: vec![],
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn deteccion_por_header_y_marcadores() {
        let mut challenged = response(403, "<html>ok</html>");
        challenged
            .headers
            .push(("CF-Mitigated".to_owned(), "challenge".to_owned()));
        assert!(detect_challenge(&challenged));
        assert!(detect_challenge(&response(
            403,
            "<html>Just a moment...</html>"
        )));
        assert!(detect_challenge(&response(
            200,
            "<script>_cf_chl_opt</script>"
        )));
        assert!(detect_challenge(&response(
            200,
            "challenges.cloudflare.com"
        )));
        assert!(detect_challenge(&response(200, "ddos-guard.net")));
        assert!(!detect_challenge(&response(200, "<html>results</html>")));
    }

    #[test]
    fn un_titulo_con_las_mismas_palabras_no_es_un_reto() {
        for cuerpo in [
            r#"<?xml version="1.0"?><rss><channel><item><title>Just a moment</title></item></channel></rss>"#,
            "<rss version=\"2.0\"><channel><item><title>ddos-guard</title></item></channel></rss>",
            r#"[{"title":"Just a moment"}]"#,
            r#"  {"title":"Checking your browser"}"#,
        ] {
            assert!(!detect_challenge(&response(200, cuerpo)), "{cuerpo}");
        }
        let mut declarado = response(200, "Just a moment");
        declarado.headers.push((
            "Content-Type".to_owned(),
            "application/json; charset=utf-8".to_owned(),
        ));
        assert!(!detect_challenge(&declarado));
        // La cabecera de Cloudflare manda diga lo que diga el cuerpo.
        declarado
            .headers
            .push(("cf-mitigated".to_owned(), "challenge".to_owned()));
        assert!(detect_challenge(&declarado));
    }
}

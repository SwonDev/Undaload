//! Las webs que se mudan. Solo cuenta lo que dice la propia web: que manda a otra dirección para siempre, o que en su página
//! lo anuncia. Ni se buscan réplicas ni se prueban dominios parecidos.

use reqwest::Url;

use super::reconocer::Llegada;
use super::texto_de;
use super::vias::mismo_sitio;
use crate::rank::plegar;

/// Letras y cifras, sin nada más.
fn junto(texto: &str) -> String {
    let llano = plegar(texto).to_lowercase();
    llano.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Cómo se llama en su dirección: «open-research-europe.ec.europa.eu» es «openresearcheurope».
fn en_su_direccion(servidor: &str) -> Vec<String> {
    const DE_TODAS: [&str; 12] = [
        "www", "com", "org", "net", "edu", "gov", "gob", "web", "blog", "search", "catalog",
        "library",
    ];
    let partes = servidor.split('.').map(junto);
    partes
        .filter(|p| p.len() > 3 && !DE_TODAS.contains(&&**p))
        .collect()
}

/// ¿Se llama igual la que hay ahora ahí, en su página o en su dirección? `servidor` y `nombre` son los de antes, y `pedida`, la
/// dirección de la que se viene. No basta para fiarse, que eso se copia: solo para que valga la pena preguntárselo a la persona.
#[must_use]
pub fn es_la_misma(servidor: &str, nombre: &str, pedida: &str, llega: &Llegada) -> bool {
    let Ok(nueva) = Url::parse(&llega.direccion) else {
        return false;
    };
    let suyo = nueva.host_str().unwrap_or_default();
    let antes = en_su_direccion(servidor);
    // «ejemplo.org» que pasa a «ejemplo.net». De «ejemplo.otra.net» el nombre es «otra»: el de delante lo elige cualquiera.
    let registrado = super::vias::registrado(suyo);
    let suyo = registrado.split('.').next().map(junto).unwrap_or_default();
    if antes.contains(&suyo) {
        return true;
    }
    let html = texto_de(&llega.respuesta);
    let titulos = junto(&lo_que_se_llama(&html));
    let nombre = junto(nombre);
    // Muchas ponen en el título lo que se busca: «Buscar: faros» no es llamarse «faros».
    let buscado = pedida.split_once('?').map(|(_, q)| junto(q));
    antes
        .iter()
        .filter(|p| !buscado.as_ref().is_some_and(|b| b.contains(p.as_str())))
        .any(|p| titulos.contains(p.as_str()))
        || nombre.chars().count() > 4 && titulos.contains(&*nombre)
}

/// Su título y cómo dice que se llama.
fn lo_que_se_llama(html: &str) -> String {
    let bajo = html.get(..200_000).unwrap_or(html);
    let mut dicho = String::new();
    if let Some(i) = bajo.find("<title") {
        let resto = &bajo[i..];
        let fin = resto.find("</title").unwrap_or(0);
        dicho.push_str(resto[..fin].split_once('>').map_or("", |(_, t)| t));
    }
    for marca in ["og:site_name", "application-name"] {
        if let Some(i) = bajo.find(marca) {
            let resto: String = bajo[i..].chars().take(300).collect();
            if let Some((_, c)) = resto.split_once("content=") {
                dicho.push(' ');
                dicho.push_str(
                    c.trim_start_matches(['"', '\''])
                        .split(['"', '\''])
                        .next()
                        .unwrap_or_default(),
                );
            }
        }
    }
    dicho
}

/// «Nos hemos mudado a…»: a dónde, si su página lo dice con un enlace al lado.
#[must_use]
pub fn se_anuncia(llega: &Llegada) -> Option<String> {
    const LO_DICE: [&str; 14] = [
        "nos hemos mudado",
        "se ha mudado",
        "se ha trasladado",
        "nueva dirección",
        "nuestra nueva web",
        "nuevo sitio web",
        "has moved",
        "have moved",
        "moved to a new",
        "our new website",
        "our new site",
        "new address",
        "a déménagé",
        "ist umgezogen",
    ];
    let direccion = Url::parse(&llega.direccion).ok()?;
    let html = texto_de(&llega.respuesta);
    let bajo = html.to_lowercase();
    // Al pasar a minúsculas pueden cambiar las letras de sitio: entonces no se mira.
    if bajo.len() != html.len() {
        return None;
    }
    LO_DICE.iter().find_map(|d| {
        let i = bajo.find(d)?;
        let desde = (0..=i.saturating_sub(300))
            .rev()
            .find(|f| html.is_char_boundary(*f))?;
        let hasta = (i + 600).min(html.len());
        let hasta = (0..=hasta).rev().find(|f| html.is_char_boundary(*f))?;
        let cerca = &html[desde..hasta];
        cerca.match_indices("href=").find_map(|(j, _)| {
            let resto = cerca[j + 5..].trim_start_matches(['"', '\'']);
            let escrita = resto.split(['"', '\'', ' ', '>']).next()?;
            let otra = direccion.join(escrita).ok()?;
            let es_otra = !mismo_sitio(otra.host_str()?, direccion.host_str()?);
            // Donde lo cuentan, no a donde se ha ido.
            let red_social = [
                "twitter.com",
                "x.com",
                "facebook.com",
                "instagram.com",
                "youtube.com",
                "linkedin.com",
                "t.me",
            ]
            .iter()
            .any(|r| mismo_sitio(otra.host_str().unwrap_or_default(), r));
            (es_otra && !red_social && otra.scheme() == "https" && super::de_fuera(otra.as_str()))
                .then(|| otra.into())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Response;

    fn llega(direccion: &str, html: &str) -> Llegada {
        Llegada {
            direccion: direccion.to_owned(),
            respuesta: Response {
                status: 200,
                headers: Vec::new(),
                body: html.as_bytes().to_vec(),
            },
        }
    }

    #[test]
    fn es_la_misma_si_se_llama_igual() {
        let nueva = llega(
            "https://ore.eu/",
            "<title>Home | Open Research Europe</title>",
        );
        assert!(es_la_misma(
            "open-research-europe.ec.europa.eu",
            "",
            "",
            &nueva
        ));
        assert!(es_la_misma(
            "almanaque.org",
            "",
            "",
            &llega("https://almanaque.net/", "<title>Hola</title>")
        ));
        assert!(es_la_misma(
            "viejo.org",
            "Archivo de faros",
            "",
            &llega(
                "https://otro.net/",
                "<meta property='og:site_name' content='Archivo de Faros'>"
            )
        ));
        // Lleva su nombre delante, que lo pone quien quiere.
        assert!(!es_la_misma(
            "faros.org",
            "",
            "",
            &llega("https://faros.atacante.example/", "<title>Hola</title>")
        ));
        // Repite lo que se buscaba.
        assert!(!es_la_misma(
            "faros.org",
            "Almanaque",
            "https://faros.org/buscar?q=faros",
            &llega(
                "https://tienda.example/",
                "<title>Buscar: faros · Ofertas</title>"
            )
        ));
        // Una web cualquiera, aunque lo diga una redirección.
        for no in [
            "<title>Ofertas de hoy</title>",
            "",
            "<title>www com org</title>",
        ] {
            assert!(
                !es_la_misma(
                    "www.faros.org",
                    "Archivo de faros",
                    "",
                    &llega("https://otra.example/", no)
                ),
                "{no}"
            );
        }
    }

    #[test]
    fn solo_vale_lo_que_anuncia_con_su_enlace() {
        let de = |html: &str| se_anuncia(&llega("https://viejo.org/", html));
        assert_eq!(
            de("<p>Nos hemos mudado: <a href='https://twitter.com/x'>Twitter</a> <a href='https://nuevo.org/'>aquí</a></p>").as_deref(),
            Some("https://nuevo.org/")
        );
        for no in [
            "<p>Visita <a href='https://nuevo.org/'>esta otra</a></p>",
            "<p>We have moved: <a href='https://192.168.1.1/'>aquí</a></p>",
            "<p>We have moved: <a href='http://nuevo.org/'>aquí</a></p>",
            "<p>We have moved: <a href='/mapa'>aquí</a></p>",
        ] {
            assert_eq!(de(no), None, "{no}");
        }
    }
}

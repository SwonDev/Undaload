//! Qué webs salen en la página de un buscador. Da igual cuál sea: se leen los enlaces que salen de él, por orden. De aquí
//! solo sale a qué webs preguntar; cómo se busca en cada una se averigua y se prueba como en cualquier otra.

use reqwest::Url;

use super::pagina::Pagina;
use super::{Llegada, NoVale, mismo_sitio, texto_de};

/// Una web que ha salido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnLaWeb {
    /// Su portada.
    pub direccion: String,
    /// La página que ha salido, por si su portada no basta.
    pub pagina: String,
    /// Cómo la titula el buscador.
    pub titulo: String,
}

/// Letras de un enlace que ya es un título, y no «Más» ni «2».
const TITULO: usize = 8;

/// Las webs que salen en la página de resultados de un buscador, cada una una vez y como mucho `tope`.
///
/// # Errors
/// Si en lugar de resultados pide comprobar que se es una persona.
pub fn webs_que_salen(l: &Llegada, tope: usize) -> Result<Vec<EnLaWeb>, NoVale> {
    let suyo = Url::parse(&l.direccion).ok();
    let (Some(buscador), Some(pagina)) = (
        suyo.as_ref().and_then(Url::host_str),
        Pagina::leer(&texto_de(&l.respuesta), &l.direccion),
    ) else {
        return Ok(Vec::new());
    };
    let mut salen: Vec<EnLaWeb> = Vec::new();
    for (enlace, texto) in pagina.enlaces() {
        if salen.len() >= tope {
            break;
        }
        let texto = texto.trim();
        if texto.chars().count() < TITULO {
            continue;
        }
        let Some(url) = a_donde_va(&enlace, buscador) else {
            continue;
        };
        let servidor = url.host_str().unwrap_or_default();
        let ya = |s: &EnLaWeb| {
            Url::parse(&s.direccion)
                .ok()
                .and_then(|u| u.host_str().map(|h| mismo_sitio(h, servidor)))
                .unwrap_or_default()
        };
        if salen.iter().any(ya) {
            continue;
        }
        salen.push(EnLaWeb {
            direccion: format!("{}/", url.origin().ascii_serialization()),
            titulo: texto.chars().take(120).collect(),
            pagina: url.into(),
        });
    }
    if salen.is_empty() && pagina.pide_persona {
        return Err(NoVale::PidePersona);
    }
    Ok(salen)
}

/// Algo que ha salido al buscar en internet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sale {
    pub direccion: String,
    pub titulo: String,
    /// Lo que cuenta el buscador de esa página, si lo cuenta.
    pub resumen: String,
}

/// Lo que ha salido en un buscador, por su orden: de un mismo sitio pueden salir varias páginas. `texto` es lo que se lee en la suya.
///
/// # Errors
/// Si en lugar de resultados pide comprobar que se es una persona.
pub fn lo_que_sale(
    html: &str,
    direccion: &str,
    texto: &str,
    tope: usize,
) -> Result<Vec<Sale>, NoVale> {
    /// Letras de lo que se cuenta de cada una.
    const RESUMEN: usize = 280;
    let suyo = Url::parse(direccion).ok();
    let (Some(buscador), Some(pagina)) = (
        suyo.as_ref().and_then(Url::host_str),
        Pagina::leer(html, direccion),
    ) else {
        return Ok(Vec::new());
    };
    let mut salen: Vec<Sale> = Vec::new();
    for (enlace, titulo) in pagina.enlaces() {
        let titulo = titulo.trim();
        let Some(mut url) = a_donde_va(&enlace, buscador) else {
            continue;
        };
        url.set_fragment(None);
        // Donde se lee la dirección también es un enlace, y no un título.
        let es_la_direccion = titulo.contains("://")
            || !titulo.contains(' ') && titulo.contains('.')
            || titulo.contains(" › ");
        if titulo.chars().count() < TITULO
            || es_la_direccion
            || salen.iter().any(|s| s.direccion == url.as_str())
        {
            continue;
        }
        salen.push(Sale {
            direccion: url.into(),
            titulo: titulo.chars().take(120).collect(),
            resumen: String::new(),
        });
        if salen.len() == tope {
            break;
        }
    }
    if salen.is_empty() && pagina.pide_persona {
        return Err(NoVale::PidePersona);
    }
    // Lo que va entre un título y el siguiente es lo que cuenta de él.
    let mut desde = 0;
    let sitios: Vec<Option<(usize, usize)>> = salen
        .iter()
        .map(|s| {
            let aqui = desde + texto.get(desde..)?.find(&s.titulo)?;
            desde = aqui + s.titulo.len();
            Some((aqui, desde))
        })
        .collect();
    for n in 0..salen.len() {
        let Some((_, acaba)) = sitios[n] else {
            continue;
        };
        let siguiente = sitios[n + 1..].iter().flatten().next();
        let hasta = siguiente.map_or(texto.len(), |(empieza, _)| *empieza);
        // El título era un enlace: lo que sigue empieza por su dirección. Del siguiente, solo ha quedado su corchete.
        let suyo = format!("[{}", &texto[acaba..hasta]);
        let suyo = crate::leida::con_otros_enlaces(&suyo, |pone, _| pone.to_owned());
        let suyo = suyo.replace("**", "");
        let suyo = suyo.trim().trim_start_matches('[').trim_end_matches('[');
        let junto = suyo.split_whitespace().collect::<Vec<_>>().join(" ");
        salen[n].resumen = junto.chars().take(RESUMEN).collect();
    }
    Ok(salen)
}

/// Los enlaces que se ven en una página, con lo que pone en cada uno. Cada dirección, una vez.
#[must_use]
pub fn enlaces_de(html: &str, direccion: &str) -> Vec<(String, String)> {
    let Some(pagina) = Pagina::leer(html, direccion) else {
        return Vec::new();
    };
    let mut vistos = std::collections::BTreeSet::new();
    let vale = |e: &String| {
        ["https://", "http://", "magnet:", "ed2k://", "ftp://"]
            .iter()
            .any(|p| e.starts_with(p))
    };
    pagina
        .enlaces()
        .into_iter()
        .map(|(e, t)| (e.split('#').next().unwrap_or_default().to_owned(), t))
        .filter(|(e, _)| vale(e) && vistos.insert(e.clone()))
        .collect()
}

/// La web de fuera a la que lleva un enlace del buscador, si lleva a una. Los hay que pasan antes por él y la llevan dentro.
/// Lo que detrás de eso vuelve a llevar otra dirección es de quien cuenta los clics de un anuncio.
fn a_donde_va(enlace: &str, buscador: &str) -> Option<Url> {
    let de_fuera = |u: &Url| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.host_str().is_some_and(|h| {
                // Un número o un nombre suelto son de la red de casa o de este Mac.
                let con_nombre = h.contains('.') && h.parse::<std::net::IpAddr>().is_err();
                con_nombre && !h.starts_with('[') && !mismo_sitio(h, buscador)
            })
    };
    let dentro = |u: &Url| {
        u.query_pairs().find_map(|(_, v)| {
            (v.starts_with("https://") || v.starts_with("http://"))
                .then(|| Url::parse(&v).ok())
                .flatten()
        })
    };
    let url = Url::parse(enlace).ok()?;
    let fin = if de_fuera(&url) { url } else { dentro(&url)? };
    (de_fuera(&fin) && dentro(&fin).is_none()).then_some(fin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Response;

    fn salen(html: &str, tope: usize) -> Result<Vec<EnLaWeb>, NoVale> {
        let l = Llegada {
            direccion: "https://www.buscador.example/?q=partituras+de+guitarra".into(),
            respuesta: Response {
                status: 200,
                headers: Vec::new(),
                body: html.as_bytes().to_vec(),
            },
        };
        webs_que_salen(&l, tope)
    }

    #[test]
    fn salen_las_de_fuera_una_vez_y_por_orden() {
        let html = r#"<a href="/ajustes">Ajustes del buscador</a><a href="https://ayuda.buscador.example/x">Cómo funciona esto</a>
          <a href="https://partituras.example/guitarra?p=1">Partituras de guitarra gratis</a>
          <a href="https://www.partituras.example/piano">Más partituras del mismo sitio</a>
          <a href="/l/?uddg=https%3A%2F%2Farchivo.example.org%2Fmusica%2Fguitarra&rut=9">Archivo de música impresa</a>
          <a href="/y.js?u=https%3A%2F%2Fanuncios.example%2Fclic%3Fa%3Dhttps%253A%252F%252Ftienda.example%252F">Compra partituras con descuento</a>
          <a href="https://sin-titulo.example/">Más</a><a href="http://sin-cifrar.example/">Una web que no va cifrada</a>
          <a href="https://192.168.1.1/">Tu propio router de casa</a><a href="https://localhost/">Algo de este mismo Mac</a>"#;
        let hay = salen(html, 8).expect("salen");
        let donde: Vec<&str> = hay.iter().map(|w| &*w.direccion).collect();
        assert_eq!(
            donde,
            [
                "https://partituras.example/",
                "https://archivo.example.org/"
            ]
        );
        assert_eq!(hay[1].pagina, "https://archivo.example.org/musica/guitarra");
        assert_eq!(hay[1].titulo, "Archivo de música impresa");
        assert_eq!(salen(html, 1).expect("salen").len(), 1);
    }

    #[test]
    fn de_lo_que_sale_se_da_la_pagina_y_lo_que_cuenta() {
        let html = r#"<a href="https://uno.example/a">Guitarra clásica: partituras</a><a href="https://uno.example/a">uno.example › a</a>
          <p>Doscientas partituras para bajar.</p><a href="https://uno.example/b#x">Las más tocadas de este mes</a><p>Solo cinco.</p>"#;
        let texto = "Guitarra clásica: partituras\nuno.example › a\nDoscientas partituras para bajar.\nLas más tocadas de este mes\nSolo cinco.";
        let hay = lo_que_sale(html, "https://buscador.example/?q=x", texto, 8).expect("salen");
        let donde: Vec<&str> = hay.iter().map(|s| &*s.direccion).collect();
        assert_eq!(donde, ["https://uno.example/a", "https://uno.example/b"]);
        assert!(
            hay[0]
                .resumen
                .ends_with("Doscientas partituras para bajar.")
        );
        assert_eq!(hay[1].resumen, "Solo cinco.");
        let enlaces = enlaces_de(html, "https://buscador.example/");
        assert_eq!(enlaces.len(), 2, "{enlaces:?}");
    }

    #[test]
    fn si_quiere_ver_a_una_persona_se_dice() {
        let html = r#"<title>Un momento</title><div class="g-recaptcha" data-sitekey="x"></div>"#;
        assert_eq!(salen(html, 8), Err(NoVale::PidePersona));
        assert_eq!(salen("<p>Nada</p>", 8), Ok(Vec::new()));
    }
}

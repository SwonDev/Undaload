//! Lo que se escribe en la barra, y cómo se enseña dónde se está.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

use url::{Host, Url};

/// Lo más que se admite escrito.
const MAX_ESCRITO: usize = 8 * 1024;

/// Con qué se busca lo que no es una dirección.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buscador {
    #[default]
    DuckDuckGo,
    Startpage,
    Brave,
    Google,
}

impl Buscador {
    /// Todos, en el orden en que se ofrecen.
    pub const TODOS: [Self; 4] = [Self::DuckDuckGo, Self::Startpage, Self::Brave, Self::Google];

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Startpage => "Startpage",
            Self::Brave => "Brave Search",
            Self::Google => "Google",
        }
    }

    /// La página con lo que encuentra.
    #[must_use]
    pub fn buscar(self, texto: &str) -> String {
        let (base, clave) = match self {
            Self::DuckDuckGo => ("https://duckduckgo.com/", "q"),
            Self::Startpage => ("https://www.startpage.com/sp/search", "query"),
            Self::Brave => ("https://search.brave.com/search", "q"),
            Self::Google => ("https://www.google.com/search", "q"),
        };
        let mut url = Url::parse(base).expect("escrita a mano");
        url.query_pairs_mut().append_pair(clave, texto);
        url.into()
    }
}

/// Lo que la persona ha querido decir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entrada {
    /// Ir a una web. Cifrada, salvo que se haya escrito «http://»: entonces lo intenta cifrada el motor, que
    /// sabe decir si es que solo está sin cifrar.
    Ir(String),
    /// Buscar.
    Buscar(String),
    /// Un enlace que no se ve: se baja.
    Bajar(String),
    /// No se abre, y por qué.
    No(&'static str),
    /// No ha escrito nada.
    Nada,
}

/// Entiende lo escrito en la barra.
#[must_use]
pub fn entender(escrito: &str) -> Entrada {
    let escrito = escrito.trim();
    if escrito.is_empty() {
        return Entrada::Nada;
    }
    if escrito.len() > MAX_ESCRITO {
        return Entrada::No("Eso es demasiado largo para una dirección");
    }
    if es_de_bajar(escrito) {
        return Entrada::Bajar(escrito.to_owned());
    }
    let esquema = escrito
        .split_once("://")
        .map(|(e, _)| e.to_ascii_lowercase());
    match esquema.as_deref() {
        Some("https" | "http") => return ir(escrito),
        Some(e) if e.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            return Entrada::No("Undaload solo abre páginas web");
        }
        _ => {}
    }
    if parece_un_servidor(escrito) {
        return ir(&format!("https://{escrito}"));
    }
    Entrada::Buscar(escrito.to_owned())
}

fn ir(url: &str) -> Entrada {
    match Url::parse(url) {
        Ok(u) if es_de_este_mac(&u) => {
            Entrada::No("Esa dirección es de tu Mac o de tu red de casa: ábrela con tu navegador")
        }
        Ok(u) => Entrada::Ir(u.into()),
        Err(_) => Entrada::Buscar(url.to_owned()),
    }
}

/// La misma, cifrada. Un servicio de Tor va cifrado por dentro y muchos no tienen otra.
#[must_use]
pub fn cifrada(mut u: Url) -> Url {
    if u.scheme() == "http" && !es_de_tor(&u) {
        let de_siempre = u.port_or_known_default() == Some(80);
        let _ = u.set_scheme("https");
        if de_siempre {
            let _ = u.set_port(None);
        }
    }
    u
}

/// «example.org», «example.org/a», «example.org:8443»: sin espacios y con un final que existe.
fn parece_un_servidor(escrito: &str) -> bool {
    if escrito.contains(char::is_whitespace) {
        return false;
    }
    let servidor = escrito.split(['/', '?', '#']).next().unwrap_or_default();
    if servidor.contains('@') {
        return false;
    }
    let (servidor, puerto) = servidor.split_once(':').unwrap_or((servidor, "443"));
    if puerto.parse::<u16>().is_err() {
        return false;
    }
    if servidor.eq_ignore_ascii_case("localhost") || servidor.parse::<std::net::Ipv4Addr>().is_ok()
    {
        return true;
    }
    let Some((antes, ultima)) = servidor.trim_end_matches('.').rsplit_once('.') else {
        return false;
    };
    // «informe.pdf» se busca; «informe.pdf/algo» no puede ser otra cosa que una dirección.
    let de_archivo = [
        "pdf", "txt", "jpg", "png", "mp3", "mkv", "avi", "exe", "dmg", "doc",
    ];
    !antes.is_empty()
        && !antes.contains("..")
        && ultima.chars().count() >= 2
        && ultima.chars().all(char::is_alphabetic)
        && (escrito.contains('/') || !de_archivo.contains(&ultima.to_ascii_lowercase().as_str()))
}

/// Lo que no abre ninguna página y se baja en Undaload.
#[must_use]
pub fn es_de_bajar(url: &str) -> bool {
    let empieza = |con: &str| {
        url.get(..con.len())
            .is_some_and(|e| e.eq_ignore_ascii_case(con))
    };
    empieza("magnet:") || empieza("ed2k://")
}

/// ¿Es un servicio de Tor?
#[must_use]
pub fn es_de_tor(u: &Url) -> bool {
    u.host_str()
        .is_some_and(|h| h.trim_end_matches('.').ends_with(".onion"))
}

/// ¿Lleva a este Mac o a la red de casa? El intermediario tampoco deja; esto es para decirlo antes.
#[must_use]
pub fn es_de_este_mac(u: &Url) -> bool {
    let de_casa = |ip: Ipv4Addr| {
        ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
    };
    match u.host() {
        Some(Host::Ipv4(ip)) => de_casa(ip),
        Some(Host::Ipv6(ip)) => {
            let suya = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || suya & 0xfe00 == 0xfc00
                || suya & 0xffc0 == 0xfe80
                || ip.to_ipv4_mapped().is_some_and(de_casa)
        }
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local")
        }
        None => true,
    }
}

/// ¿Es de una web de este mismo Mac? A esas WebKit va derecho, tenga o no intermediario.
#[must_use]
pub fn se_salta_el_camino(u: &Url) -> bool {
    if !matches!(u.scheme(), "https" | "http") {
        return false;
    }
    let de_aqui = |ip: Ipv4Addr| ip.is_loopback() || ip.is_unspecified();
    match u.host() {
        Some(Host::Ipv4(ip)) => de_aqui(ip),
        Some(Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4_mapped().is_some_and(de_aqui)
        }
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            d == "localhost" || d.ends_with(".localhost")
        }
        None => false,
    }
}

/// El servidor de una dirección, sin «www.» y como se lee. Nada si no es de una web.
#[must_use]
pub fn sitio(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "https" | "http") {
        return None;
    }
    let servidor = u.host_str()?.trim_end_matches('.');
    Some(leible(servidor.strip_prefix("www.").unwrap_or(servidor)))
}

/// El origen de una dirección escrita a mano, si es de una web cifrada: «biblioteca.example/entrar» es de
/// «https://biblioteca.example».
#[must_use]
pub fn origen_cifrado(escrito: &str) -> Option<String> {
    let escrito = escrito.trim();
    let entera = if escrito.contains("://") {
        escrito.to_owned()
    } else {
        format!("https://{escrito}")
    };
    let u = Url::parse(&entera).ok()?;
    let con_nombre = u.domain().is_some_and(|h| h.contains('.'));
    let vale = u.scheme() == "https" && con_nombre && u.username().is_empty();
    vale.then(|| u.origin().ascii_serialization())
}

/// El sitio de un documento, por el origen que dice él: «https://www.example.org:444». Con su puerto y su «www.», que son
/// parte de quién es, y diciendo si va sin cifrar.
#[must_use]
pub fn de_origen(origen: &str) -> Option<String> {
    let u = Url::parse(origen).ok()?;
    let servidor = leible(u.host_str()?);
    let puerto = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    match u.scheme() {
        "https" => Some(format!("{servidor}{puerto}")),
        "http" => Some(format!("http://{servidor}{puerto}")),
        _ => None,
    }
}

/// Un nombre con tildes o eñes se enseña como se escribe. Con letras de otro alfabeto se queda en «xn--»: una
/// «а» cirílica se ve igual que la nuestra y no es la misma web.
fn leible(servidor: &str) -> String {
    if !servidor.contains("xn--") {
        return servidor.to_owned();
    }
    let (escrito, bien) = idna::domain_to_unicode(servidor);
    let nuestra = |c: char| c.is_ascii() || matches!(c, 'à'..='ö' | 'ø'..='ÿ' | 'œ' | 'ŀ');
    if bien.is_ok() && escrito.chars().all(nuestra) {
        escrito
    } else {
        servidor.to_owned()
    }
}

/// ¿Es la misma web, aunque se entre por otro de sus servidores? «cuentas.foro.example» y «foro.example», sí.
#[must_use]
pub fn mismo_sitio(una: &str, otra: &str) -> bool {
    let llano = |s: &str| s.trim_start_matches("www.").to_owned();
    let (una, otra) = (llano(una), llano(otra));
    let cuelga = |a: &str, b: &str| {
        a.strip_suffix(b)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    };
    // Un nombre de una sola pieza no es de nadie: «.com» lo llevan todas.
    una.contains('.') && otra.contains('.') && (cuelga(&una, &otra) || cuelga(&otra, &una))
}

/// Lo mismo, con dos direcciones enteras.
#[must_use]
pub fn misma_web(una: &str, otra: &str) -> bool {
    matches!((sitio(una), sitio(otra)), (Some(a), Some(b)) if mismo_sitio(&a, &b))
}

/// ¿Es un servicio de Tor? Por fuera de él no hay manera de llegar.
#[must_use]
pub fn solo_por_tor(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| es_de_tor(&u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distingue_una_direccion_de_una_busqueda() {
        for (escrito, sale) in [
            ("example.org", "https://example.org/"),
            ("http://example.org/a", "http://example.org/a"),
            ("example.org:8443/x?y", "https://example.org:8443/x?y"),
            ("informe.pdf/algo", "https://informe.pdf/algo"),
            ("http://abc.onion/a", "http://abc.onion/a"),
            ("españa.es", "https://xn--espaa-rta.es/"),
        ] {
            assert_eq!(entender(escrito), Entrada::Ir(sale.to_owned()), "{escrito}");
        }
        for busca in [
            "metropolis 1927",
            "informe.pdf",
            "qué es",
            "3.14",
            "a..b",
            "yo@casa.es",
            "c++",
        ] {
            assert_eq!(
                entender(busca),
                Entrada::Buscar(busca.to_owned()),
                "{busca}"
            );
        }
        assert_eq!(entender("  "), Entrada::Nada);
        assert!(matches!(entender("MAGNET:?xt=urn"), Entrada::Bajar(_)));
        assert!(matches!(entender("ed2k://|file|"), Entrada::Bajar(_)));
        assert!(matches!(entender("file:///etc/passwd"), Entrada::No(_)));
        // Sin barras no es un esquema que se abra: se busca, no se ejecuta.
        assert!(matches!(
            entender("javascript:alert(1)"),
            Entrada::Buscar(_)
        ));
    }

    #[test]
    fn lo_que_no_va_cifrado_se_cifra() {
        for (antes, despues) in [
            ("HTTP://Example.org:80/a", "https://example.org/a"),
            ("http://example.org:8080/", "https://example.org:8080/"),
            ("https://example.org/", "https://example.org/"),
            ("http://abc.onion/a", "http://abc.onion/a"),
        ] {
            let u = Url::parse(antes).expect("dirección");
            assert_eq!(String::from(cifrada(u)), despues);
        }
    }

    #[test]
    fn nada_de_este_mac_ni_de_casa() {
        for casa in [
            "http://127.0.0.1:8737",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fe80::1]/",
            "192.168.1.1",
            "localhost:3000",
            "http://a.localhost/",
            "http://router.local/",
        ] {
            assert!(matches!(entender(casa), Entrada::No(_)), "{casa}");
        }
    }

    /// Una dirección de cuatro números puede ir escrita dentro de una de las largas: es la que es.
    #[test]
    fn una_publica_escrita_a_la_larga_no_es_de_este_mac() {
        let u = |ip: &str| Url::parse(&format!("https://[{ip}]/")).expect("dirección");
        for fuera in ["::ffff:8.8.8.8", "::ffff:1.1.1.1", "2606:4700::1111"] {
            assert!(
                !se_salta_el_camino(&u(fuera)) && !es_de_este_mac(&u(fuera)),
                "{fuera}"
            );
        }
        for aqui in ["::ffff:127.0.0.1", "::ffff:0.0.0.0", "::1", "::"] {
            assert!(
                se_salta_el_camino(&u(aqui)) && es_de_este_mac(&u(aqui)),
                "{aqui}"
            );
        }
        for casa in [
            "::ffff:192.168.1.1",
            "::ffff:169.254.169.254",
            "fe80::1",
            "fd00::1",
        ] {
            assert!(
                !se_salta_el_camino(&u(casa)) && es_de_este_mac(&u(casa)),
                "{casa}"
            );
        }
    }

    #[test]
    fn el_sitio_se_lee_y_no_enganan_las_letras() {
        assert_eq!(
            sitio("https://www.example.org/a").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            sitio("https://banco.es@malo.example/").as_deref(),
            Some("malo.example")
        );
        assert_eq!(sitio("https://españa.es/").as_deref(), Some("españa.es"));
        // «аpple.com» con la primera letra cirílica.
        assert_eq!(
            sitio("https://аpple.com/").as_deref(),
            Some("xn--pple-43d.com")
        );
        assert_eq!(sitio("about:blank"), None);
        for (origen, es) in [
            ("https://a.example", Some("a.example")),
            ("https://www.a.example", Some("www.a.example")),
            ("https://a.example:444", Some("a.example:444")),
            ("http://a.example", Some("http://a.example")),
            ("https://xn--espaa-rta.es", Some("españa.es")),
            ("", None),
            ("null", None),
            ("data://x", None),
        ] {
            assert_eq!(de_origen(origen).as_deref(), es, "{origen}");
        }
    }

    #[test]
    fn lo_buscado_va_entero_y_escapado() {
        assert_eq!(
            Buscador::DuckDuckGo.buscar("a&b=c ñ"),
            "https://duckduckgo.com/?q=a%26b%3Dc+%C3%B1"
        );
    }
}

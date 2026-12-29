//! Por dónde se busca en una web, según lo que dice ella misma: su descripción OpenSearch, la interfaz que anuncia para
//! programas o el formulario que tiene a la vista. Aquí solo se lee; si vale o no se sabe al probarlo.

use reqwest::Url;

use super::pagina::{Marca, limpio, tras_el_cierre};
use super::plantilla::{Plantilla, secreta};
use crate::texto::desescapar;

/// Más formularios y anuncios que estos no se miran.
const MAX_VIAS: usize = 6;
const MAX_CAMPOS: usize = 40;
const MAX_VALOR: usize = 200;

/// Lo que anuncia una portada.
#[derive(Debug, Default)]
pub(super) struct Portada {
    /// Documentos OpenSearch que hay que leer antes de saber cómo se pregunta.
    pub descripciones: Vec<String>,
    /// Interfaces para programas, listas para probar.
    pub interfaces: Vec<Plantilla>,
    /// Formularios de búsqueda, el que más lo parece delante.
    pub formularios: Vec<Plantilla>,
    /// Cómo se llama, si lo dice aparte del título.
    pub nombre: Option<String>,
    /// Canales y catálogos: no dicen cómo se busca, pero llevan lo último.
    pub canales: Vec<String>,
}

/// Enlaces de la portada que llevan a donde se busca o a donde cuenta cómo le preguntan los programas.
#[derive(Debug, Default)]
pub(super) struct UnPasoMas {
    pub buscadores: Vec<String>,
    pub para_programas: Vec<String>,
}

/// Una portada que solo dice «sigue en…», como se hacía antes de las redirecciones. A otra web no se va.
pub(super) fn a_donde_manda(html: &str, direccion: &Url) -> Option<String> {
    let mut resto = html.get(..20_000).unwrap_or(html);
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        let de_mandar = m.etiqueta == "meta"
            && m.valor("http-equiv")
                .is_some_and(|v| v.eq_ignore_ascii_case("refresh"));
        if !de_mandar {
            continue;
        }
        let que = m.valor("content")?;
        let (espera, adonde) = que.split_once([';', ','])?;
        let (como, adonde) = adonde.split_once('=')?;
        if espera.trim().parse::<f32>().ok()? > 10.0 || !como.trim().eq_ignore_ascii_case("url") {
            return None;
        }
        let otra = direccion
            .join(adonde.trim().trim_matches(['\'', '"']))
            .ok()?;
        let suya = mismo_sitio(otra.host_str()?, direccion.host_str()?);
        return (suya && otra.scheme() == "https" && otra != *direccion).then(|| otra.into());
    }
    None
}

pub(super) fn un_paso_mas(enlaces: &[(String, String)], direccion: &Url) -> UnPasoMas {
    const DE_PROGRAMAS: [&str; 12] = [
        "api",
        "apis",
        "developer",
        "developers",
        "desarrolladores",
        "sru",
        "oai",
        "opensearch",
        "opds",
        "webservices",
        "z3950",
        "datos",
    ];
    let aqui = direccion.host_str().unwrap_or_default();
    let mut hay = UnPasoMas::default();
    for (url, texto) in enlaces {
        let Ok(u) = Url::parse(url) else { continue };
        let suyo = u
            .host_str()
            .is_some_and(|h| mismo_sitio(h, aqui) && !es_de_otra_cosa(h, aqui));
        let esta = u.host_str() == direccion.host_str()
            && u.path() == direccion.path()
            && u.query() == direccion.query();
        if !suyo || esta {
            continue;
        }
        let palabras = |t: &str| -> Vec<String> {
            t.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .map(str::to_owned)
                .collect()
        };
        // El nombre del servidor también lo dice: «search.ejemplo.org», «api.ejemplo.org».
        let mut dichas = palabras(texto);
        dichas.extend(palabras(u.path()));
        dichas.extend(palabras(u.host_str().unwrap_or_default()));
        let corto = texto.chars().count() <= 40;
        let lista = if dichas.iter().any(|p| DE_PROGRAMAS.contains(&&**p)) {
            &mut hay.para_programas
        } else if corto
            && (dice_buscar(texto)
                // «Encuentra un libro», que lleva a «/csearch.php».
                || u.query().is_none() && dice_buscar(u.path())
                || [
                    "catalog",
                    "catalogue",
                    "catálogo",
                    "catalogo",
                    "packages",
                    "collections",
                    "colecciones",
                ]
                .iter()
                .any(|c| dichas.iter().any(|p| p == c))
                || u.host_str().is_some_and(dice_buscar))
        {
            &mut hay.buscadores
        } else {
            continue;
        };
        let sin_ancla = url.split('#').next().unwrap_or_default().to_owned();
        if lista.len() < MAX_VIAS && !lista.contains(&sin_ancla) {
            lista.push(sin_ancla);
        }
    }
    hay
}

/// Los ejemplos que pone una web al contar cómo se le pregunta: «https://api.ejemplo.org/works?query=faros». Lo que va detrás
/// de «query» o «q» es donde se escribe.
pub(super) fn ejemplos(html: &str, direccion: &Url) -> Vec<Plantilla> {
    const SE_ESCRIBE: [&str; 9] = [
        "q",
        "query",
        "search",
        "searchterm",
        "term",
        "keyword",
        "keywords",
        "search_query",
        "text",
    ];
    let aqui = direccion.host_str().unwrap_or_default();
    let mut hay: Vec<Plantilla> = Vec::new();
    let mut resto = html;
    while let Some(i) = resto.find("https://") {
        resto = &resto[i..];
        let fin = resto
            .find(|c: char| c.is_whitespace() || "\"'<>`)]}\\|".contains(c))
            .unwrap_or(resto.len());
        let (escrita, sigue) = resto.split_at(fin.max(8));
        resto = sigue;
        if hay.len() >= MAX_VIAS || escrita.len() > 400 {
            continue;
        }
        let escrita = desescapar(escrita);
        let Ok(url) = Url::parse(escrita.trim_end_matches(['.', ',', ';'])) else {
            continue;
        };
        if !url.host_str().is_some_and(|h| mismo_sitio(h, aqui)) {
            continue;
        }
        let Some((antes, consulta)) = url.as_str().split_once('?') else {
            continue;
        };
        let mut puesto = false;
        let campos: Vec<String> = consulta
            .split('&')
            .filter_map(|c| {
                let (nombre, _) = c.split_once('=')?;
                if !puesto && SE_ESCRIBE.contains(&&*nombre.to_ascii_lowercase()) {
                    puesto = true;
                    return Some(format!("{nombre}={{palabras+}}"));
                }
                // Lo de cada uno no se copia de un ejemplo.
                (!secreta(nombre)
                    && !["email", "mailto", "callback", "cursor", "offset", "page"]
                        .contains(&&*nombre.to_ascii_lowercase()))
                .then(|| c.to_owned())
            })
            .collect();
        if puesto
            && let Ok(p) = Plantilla::nueva(&format!("{antes}?{}", campos.join("&")))
            && !hay.contains(&p)
        {
            hay.push(p);
        }
    }
    hay
}

/// La misma búsqueda pidiendo cincuenta, si pide unos pocos: los ejemplos de las interfaces para programas piden uno.
pub(super) fn con_mas(via: &Plantilla) -> Option<Plantilla> {
    const CUANTOS: [&str; 14] = [
        "limit",
        "rows",
        "per_page",
        "perpage",
        "page_size",
        "pagesize",
        "page[size]",
        "size",
        "count",
        "max_results",
        "maxresults",
        "maximumrecords",
        "retmax",
        "rpp",
    ];
    if via.cuerpo().is_some() {
        return None;
    }
    let (antes, consulta) = via.texto().split_once('?')?;
    let mut cambia = false;
    let campos: Vec<String> = consulta
        .split('&')
        .map(|c| {
            let Some((n, v)) = c.split_once('=') else {
                return c.to_owned();
            };
            let suyo = crate::magnet::decodificar(n).to_ascii_lowercase();
            let pocos = v.parse::<u32>().is_ok_and(|v| v < 20);
            if pocos && CUANTOS.contains(&&*suyo) {
                cambia = true;
                format!("{n}=50")
            } else {
                c.to_owned()
            }
        })
        .collect();
    cambia
        .then(|| Plantilla::nueva(&format!("{antes}?{}", campos.join("&"))).ok())
        .flatten()
}

/// Un MediaWiki, si algo se llama justo como lo buscado, lleva a esa página y no a la lista. Así da siempre la lista.
pub(super) fn siempre_la_lista(via: Plantilla) -> Plantilla {
    let t = via.texto();
    let es_wiki = (t.contains("/index.php?") || t.contains("/wiki/"))
        && t.contains("search={palabras")
        && !t.contains("fulltext=");
    if !es_wiki || via.cuerpo().is_some() {
        return via;
    }
    Plantilla::nueva(&format!("{t}&fulltext=1")).unwrap_or(via)
}

/// Dónde se pregunta en los programas con los que están hechas muchas webs de archivos, repositorios y datos abiertos: cómo se
/// nombran en su página y su interfaz. Primero los que diga la portada.
pub(super) fn de_programas_conocidos(portada: &Url, html: &str) -> Vec<Plantilla> {
    const SON: [(&str, &str); 9] = [
        (
            "dspace",
            "/server/opensearch/search?format=atom&rpp=50&query={palabras+}",
        ),
        (
            "dspace",
            "/open-search/?format=atom&rpp=50&query={palabras+}",
        ),
        (
            "dspace",
            "/server/api/discover/search/objects?dsoType=item&size=50&query={palabras+}",
        ),
        ("ckan", "/api/3/action/package_search?rows=50&q={palabras+}"),
        ("udata", "/api/1/datasets/?page_size=50&q={palabras+}"),
        ("invenio", "/api/records?size=20&q={palabras+}"),
        (
            "dataverse",
            "/api/search?type=dataset&per_page=50&q={palabras+}",
        ),
        (
            "peertube",
            "/api/v1/search/videos?count=50&search={palabras+}",
        ),
        ("socrata", "/api/catalog/v1?limit=50&q={palabras+}"),
    ];
    let html = html.to_lowercase();
    let origen = portada.origin().ascii_serialization();
    // CKAN suele estar en una carpeta: «ejemplo.org/data/es».
    let carpeta = portada
        .path_segments()
        .and_then(|mut t| t.next())
        .filter(|t| !t.is_empty() && !t.contains('.'));
    let mut hay: Vec<(bool, String)> = Vec::new();
    for (nombre, ruta) in SON {
        let lo_dice = html.contains(nombre);
        if let Some(carpeta) = carpeta.filter(|_| nombre == "ckan") {
            hay.push((lo_dice, format!("{origen}/{carpeta}{ruta}")));
        }
        hay.push((lo_dice, format!("{origen}{ruta}")));
    }
    hay.sort_by_key(|(lo_dice, _)| !lo_dice);
    hay.iter()
        .filter_map(|(_, r)| Plantilla::nueva(r).ok())
        .collect()
}

/// Dónde tienen el buscador casi todas las webs hechas con un guion.
pub(super) fn donde_suelen(portada: &Url) -> Vec<Plantilla> {
    let origen = portada.origin().ascii_serialization();
    ["/search?q=", "/search?query=", "/?q=", "/buscar?q="]
        .iter()
        .filter_map(|r| Plantilla::nueva(&format!("{origen}{r}{{palabras+}}")).ok())
        .collect()
}

/// La misma, escribiendo en «q»: hay formularios que cambian el nombre al enviarse.
pub(super) fn con_q(via: &Plantilla) -> Option<Plantilla> {
    if via.cuerpo().is_some() {
        return None;
    }
    let (antes, consulta) = via.texto().split_once('?')?;
    let hueco = consulta.split('&').find(|p| p.contains("{palabras"))?;
    let (nombre, _) = hueco.split_once('=')?;
    (!nombre.eq_ignore_ascii_case("q"))
        .then(|| Plantilla::nueva(&format!("{antes}?q={{palabras+}}")).ok())?
}

/// Cómo se pregunta por SRU, la norma de los catálogos de bibliotecas, en esa dirección.
pub(super) fn sru(base: &str) -> Option<Plantilla> {
    let base = base.split(['?', '#']).next()?;
    Plantilla::nueva(&format!(
        "{base}?operation=searchRetrieve&version=1.2&maximumRecords=50&query=%22{{palabras+}}%22"
    ))
    .ok()
}

#[derive(Default)]
struct Formulario {
    accion: Option<String>,
    envia: bool,
    campos: Vec<(String, String)>,
    /// Dónde se escribe, y cuánto parece el campo de buscar.
    hueco: Option<(usize, i32)>,
    puntos: i32,
    /// Es de entrar, de escribir a alguien o de subir algo.
    de_otra_cosa: bool,
}

impl Formulario {
    fn de(m: &Marca) -> Self {
        let valor = |n: &str| m.valor(n).unwrap_or_default().to_ascii_lowercase();
        let accion = m.valor("action").map(|a| desescapar(a.trim()).into_owned());
        let habla = format!(
            "{} {} {} {}",
            valor("role"),
            valor("class"),
            valor("id"),
            accion.as_deref().unwrap_or_default().to_ascii_lowercase()
        );
        Self {
            accion,
            envia: valor("method") == "post",
            puntos: if dice_buscar(&habla) { 3 } else { 0 },
            ..Self::default()
        }
    }

    fn campo(&mut self, m: &Marca) {
        let tipo = m.valor("type").unwrap_or_default().to_ascii_lowercase();
        match tipo.as_str() {
            "password" | "file" | "email" | "tel" => {
                self.de_otra_cosa = true;
                return;
            }
            "submit" | "button" | "image" | "reset" => return,
            "checkbox" | "radio" if m.valor("checked").is_none() => return,
            _ => {}
        }
        let Some(nombre) = m.valor("name").filter(|n| !n.trim().is_empty()) else {
            return;
        };
        let valor = m.valor("value").unwrap_or_default();
        let se_escribe = matches!(tipo.as_str(), "" | "text" | "search");
        // Lo que vale una sola vez no se puede guardar.
        if !se_escribe && (secreta(&nombre) || valor.len() > MAX_VALOR) {
            return;
        }
        if self.campos.len() >= MAX_CAMPOS {
            return;
        }
        self.campos.push((
            desescapar(&nombre).into_owned(),
            desescapar(&valor).into_owned(),
        ));
        if !se_escribe {
            return;
        }
        let bajo = nombre.to_ascii_lowercase();
        let habla = format!(
            "{bajo} {} {} {}",
            m.valor("placeholder").unwrap_or_default(),
            m.valor("aria-label").unwrap_or_default(),
            m.valor("id").unwrap_or_default()
        );
        let puntos = i32::from(tipo == "search") * 4
            + i32::from(
                [
                    "q", "s", "query", "search", "buscar", "term", "keyword", "keywords",
                ]
                .contains(&&*bajo),
            ) * 4
            + i32::from(dice_buscar(&habla)) * 2;
        if self.hueco.is_none_or(|(_, p)| puntos > p) {
            self.hueco = Some((self.campos.len() - 1, puntos));
        }
    }

    /// Su dirección, si es de buscar y no lleva a otra web.
    fn plantilla(self, base: &Url) -> Option<(i32, Plantilla)> {
        let (hueco, suyos) = self.hueco?;
        let mut puntos = self.puntos + suyos;
        if self.de_otra_cosa || puntos == 0 {
            return None;
        }
        let mut url = match &self.accion {
            Some(a) => base.join(a).ok()?,
            None => base.clone(),
        };
        subir_a_cifrado(&mut url, base);
        let (suyo, aqui) = (url.host_str()?, base.host_str()?);
        if !mismo_sitio(suyo, aqui) || es_de_otra_cosa(suyo, aqui) {
            return None;
        }
        // El de arriba suele buscar en toda la organización; el de esta web, en lo que tiene.
        puntos += i32::from(url.host_str() == base.host_str()) * 3;
        url.set_fragment(None);
        let campos: Vec<String> = self
            .campos
            .iter()
            .enumerate()
            .map(|(i, (nombre, valor))| {
                let codifica = crate::magnet::encode_component;
                let valor = if i == hueco {
                    "{palabras+}".to_owned()
                } else {
                    codifica(valor)
                };
                format!("{}={valor}", codifica(nombre))
            })
            .collect();
        let campos = campos.join("&");
        let plantilla = if self.envia {
            Plantilla::con_cuerpo(url.as_str(), Some(&campos))
        } else {
            // Como el navegador: lo que llevara la dirección detrás de «?» lo cambia el formulario.
            url.set_query(None);
            Plantilla::nueva(&format!("{url}?{campos}"))
        };
        Some((puntos, plantilla.ok()?))
    }
}

fn dice_buscar(texto: &str) -> bool {
    let bajo = texto.to_lowercase();
    [
        "search",
        "busca",
        "búsque",
        "busque",
        "cerca",
        "suche",
        "recherche",
        "chercher",
        "pesquis",
        "zoek",
        "sök",
        "szuk",
        "поиск",
        "搜索",
        "検索",
    ]
    .iter()
    .any(|p| bajo.contains(p))
}

/// Muchas webs cifradas aún anuncian su dirección de antes.
fn subir_a_cifrado(url: &mut Url, base: &Url) {
    if url.scheme() == "http" && base.scheme() == "https" && url.port().is_none() {
        // Entre http y https siempre se puede.
        let _ = url.set_scheme("https");
    }
}

/// El dominio que alguien registró: de «catalogo.museo.org.uk», «museo.org.uk». Lo que hay debajo de uno que se reparte entre
/// muchos, como «github.io», es de cada cual: lo dice la lista de dominios públicos. Una IP es ella misma.
#[must_use]
pub fn registrado(servidor: &str) -> String {
    let h = servidor.trim_end_matches('.').to_ascii_lowercase();
    if h.parse::<std::net::IpAddr>().is_ok() || h.starts_with('[') {
        return h;
    }
    super::dominios::registrado(&h).map_or_else(|| h.clone(), str::to_owned)
}

/// ¿Es la ayuda, las cuentas o el empleo de esa web? Su buscador no encuentra lo que ella tiene. Si es la que se ha dicho, sí
/// vale.
fn es_de_otra_cosa(servidor: &str, aqui: &str) -> bool {
    const DE_OTRA_COSA: [&str; 14] = [
        "support", "help", "ayuda", "soporte", "aide", "hilfe", "faq", "status", "accounts",
        "account", "login", "careers", "jobs", "policies",
    ];
    let primero = servidor.split('.').next().unwrap_or_default();
    servidor != aqui && DE_OTRA_COSA.contains(&primero.to_ascii_lowercase().as_str())
}

/// ¿Son de la misma web? «catalogo.museo.org.uk» y «www.museo.org.uk» sí; dos museos de «org.uk», no.
#[must_use]
pub fn mismo_sitio(a: &str, b: &str) -> bool {
    registrado(a) == registrado(b)
}

/// Lee lo que anuncia una portada. `direccion` es donde se ha llegado de verdad.
pub(super) fn de_portada(html: &str, direccion: &Url) -> Portada {
    let mut portada = Portada::default();
    let mut base = direccion.clone();
    let mut formularios: Vec<(i32, Plantilla)> = Vec::new();
    let mut abierto: Option<Formulario> = None;
    // Lo elegido en la lista desplegable que se está leyendo.
    let mut lista: Option<(String, Option<String>)> = None;
    let mut resto = html;
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        if let Some(r) = resto.strip_prefix("<!--") {
            resto = r.find("-->").map_or("", |f| &r[f + 3..]);
            continue;
        }
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        match (&*m.etiqueta, m.cierra) {
            ("script" | "style" | "template", false) => resto = tras_el_cierre(resto, &m.etiqueta),
            ("base", false) => {
                if let Some(b) = m.valor("href").and_then(|h| direccion.join(&h).ok()) {
                    base = b;
                }
            }
            ("meta", false) => {
                let cual = m.valor("property").or_else(|| m.valor("name"));
                if cual.is_some_and(|c| c.eq_ignore_ascii_case("og:site_name"))
                    && let Some(suyo) = m.valor("content")
                {
                    let suyo: String = limpio(&suyo).chars().take(60).collect();
                    portada.nombre = Some(suyo).filter(|n| !n.is_empty());
                }
            }
            ("link", false) => anuncio(&m, &base, &mut portada),
            ("form", cierra) => {
                formularios.extend(abierto.take().and_then(|f| f.plantilla(&base)));
                abierto = (!cierra).then(|| Formulario::de(&m));
            }
            ("input", false) => {
                if let Some(f) = &mut abierto {
                    f.campo(&m);
                }
            }
            ("textarea", false) => {
                if let Some(f) = &mut abierto {
                    f.de_otra_cosa = true;
                }
                resto = tras_el_cierre(resto, "textarea");
            }
            ("select", false) => lista = m.valor("name").map(|n| (n, None)),
            ("option", false) => {
                if let Some((_, elegida)) = &mut lista
                    && (elegida.is_none() || m.valor("selected").is_some())
                {
                    *elegida = Some(m.valor("value").unwrap_or_default());
                }
            }
            ("select", true) => {
                if let (Some(f), Some((nombre, Some(valor)))) = (&mut abierto, lista.take())
                    && f.campos.len() < MAX_CAMPOS
                    && valor.len() <= MAX_VALOR
                {
                    f.campos.push((
                        desescapar(&nombre).into_owned(),
                        desescapar(&valor).into_owned(),
                    ));
                }
            }
            _ => {}
        }
    }
    formularios.extend(abierto.and_then(|f| f.plantilla(&base)));
    // A igualdad, el primero de la página.
    formularios.sort_by_key(|(puntos, _)| std::cmp::Reverse(*puntos));
    for (_, p) in formularios {
        if portada.formularios.len() < MAX_VIAS && !portada.formularios.contains(&p) {
            portada.formularios.push(p);
        }
    }
    portada
}

/// ¿Dice la propia página que es para adultos? Es la etiqueta que leen los controles parentales.
pub(super) fn se_dice_de_adultos(html: &str) -> bool {
    /// Va al principio, con lo que no se ve.
    const CABEZA: usize = 200_000;
    let mut fin = html.len().min(CABEZA);
    while !html.is_char_boundary(fin) {
        fin -= 1;
    }
    let mut resto = &html[..fin];
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        let suya = m.etiqueta == "meta"
            && m.valor("name")
                .is_some_and(|n| n.trim().eq_ignore_ascii_case("rating"));
        if suya {
            let dice = m.valor("content").unwrap_or_default();
            let dice = dice.trim().to_ascii_lowercase();
            if ["adult", "mature", "restricted"].contains(&&*dice) || dice.starts_with("rta-") {
                return true;
            }
        }
    }
    false
}

/// Lo que dice un `<link>`.
fn anuncio(m: &Marca, base: &Url, portada: &mut Portada) {
    let valor = |n: &str| m.valor(n).unwrap_or_default().to_ascii_lowercase();
    let (rel, tipo) = (valor("rel"), valor("type"));
    let Some(url) = m
        .valor("href")
        .and_then(|h| enlace(&desescapar(h.trim()), base))
    else {
        return;
    };
    let mut poner = |en: fn(&mut Portada) -> &mut Vec<String>| {
        let lista = en(portada);
        if lista.len() < MAX_VIAS && !lista.contains(&url) {
            lista.push(url.clone());
        }
    };
    if rel.split_ascii_whitespace().any(|r| r == "search") {
        poner(|p| &mut p.descripciones);
    } else if rel.split_ascii_whitespace().any(|r| r == "alternate" || r == "start")
        && (tipo.contains("atom+xml") || tipo.contains("rss+xml") || tipo.contains("opds+json"))
        // Ni los comentarios ni las ofertas de trabajo son lo que publica.
        && !["comments", "jobs", "recruit", "careers", "empleo"]
            .iter()
            .any(|no| url.contains(no))
    {
        poner(|p| &mut p.canales);
    } else if rel == "https://api.w.org/" {
        // WordPress: la misma dirección en todos los que la tienen abierta.
        let suya = if url.contains('?') {
            format!("{url}wp/v2/search&per_page=50&search={{palabras+}}")
        } else {
            format!(
                "{}/wp/v2/search?per_page=50&search={{palabras+}}",
                url.trim_end_matches('/')
            )
        };
        portada.interfaces.extend(Plantilla::nueva(&suya).ok());
    }
}

/// Un enlace de la propia web, entero y cifrado.
fn enlace(href: &str, base: &Url) -> Option<String> {
    let mut url = base.join(href).ok()?;
    subir_a_cifrado(&mut url, base);
    let suyo = mismo_sitio(url.host_str()?, base.host_str()?);
    (suyo && matches!(url.scheme(), "https" | "http")).then(|| url.into())
}

/// Lo que dice una descripción OpenSearch: su nombre y cómo se le pregunta, lo que es para programas delante.
pub(super) fn de_descripcion(xml: &str, direccion: &Url) -> (Option<String>, Vec<Plantilla>) {
    let mut nombre = None;
    let mut halladas: Vec<(u8, Plantilla)> = Vec::new();
    // La dirección abierta, con los parámetros que se le van sumando.
    let mut abierta: Option<(Marca, Vec<(String, String)>)> = None;
    let mut resto = xml;
    let cerrar = |(m, params): (Marca, Vec<(String, String)>), en: &mut Vec<(u8, Plantilla)>| {
        en.extend(de_url(&m, &params, direccion));
    };
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        // Con espacio de nombres o sin él.
        let etiqueta = m.etiqueta.rsplit(':').next().unwrap_or_default().to_owned();
        match (&*etiqueta, m.cierra) {
            ("shortname", false) if nombre.is_none() => {
                let fin = resto.find("</").unwrap_or(resto.len());
                let suyo: String = limpio(&resto[..fin]).chars().take(60).collect();
                nombre = (!suyo.is_empty()).then_some(suyo);
            }
            ("url", false) => {
                if let Some(antes) = abierta.take() {
                    cerrar(antes, &mut halladas);
                }
                let sola = m.sola;
                abierta = Some((m, Vec::new()));
                if sola && let Some(suya) = abierta.take() {
                    cerrar(suya, &mut halladas);
                }
            }
            ("url", true) => {
                if let Some(suya) = abierta.take() {
                    cerrar(suya, &mut halladas);
                }
            }
            ("param" | "parameter", false) => {
                if let (Some((_, params)), Some(n), Some(v)) =
                    (&mut abierta, m.valor("name"), m.valor("value"))
                    && params.len() < MAX_CAMPOS
                {
                    params.push((n, v));
                }
            }
            _ => {}
        }
    }
    if let Some(suya) = abierta {
        cerrar(suya, &mut halladas);
    }
    halladas.sort_by_key(|(orden, _)| *orden);
    let vias = halladas
        .into_iter()
        .map(|(_, p)| p)
        .take(MAX_VIAS)
        .collect();
    (nombre, vias)
}

fn de_url(m: &Marca, params: &[(String, String)], direccion: &Url) -> Option<(u8, Plantilla)> {
    let tipo = m.valor("type").unwrap_or_default().to_ascii_lowercase();
    let rel = m.valor("rel").unwrap_or_default().to_ascii_lowercase();
    // Las sugerencias completan lo que se escribe, no buscan.
    if tipo.contains("suggestions") || rel.contains("suggestions") || rel.contains("self") {
        return None;
    }
    let orden = match tipo.as_str() {
        t if t.contains("rss") || t.contains("atom") || t.contains("opds") => 0,
        t if t.contains("json") => 1,
        t if t.contains("html") => 2,
        "" => 3,
        _ => return None,
    };
    let molde = desescapar(m.valor("template")?.trim()).into_owned();
    let plantilla = de_molde(&molde, params, m, direccion)?;
    Some((orden, plantilla))
}

fn de_molde(
    molde: &str,
    params: &[(String, String)],
    m: &Marca,
    direccion: &Url,
) -> Option<Plantilla> {
    let (ruta, consulta) = molde.split_once('?').unwrap_or((molde, ""));
    let mut url = rellenar_molde(ruta, "{palabras}");
    let mut consulta = rellenar_molde(consulta, "{palabras+}");
    let campos: Vec<String> = params
        .iter()
        .map(|(n, v)| {
            let n = crate::magnet::encode_component(&desescapar(n));
            format!("{n}={}", rellenar_molde(&desescapar(v), "{palabras+}"))
        })
        .collect();
    let envia = m
        .valor("method")
        .is_some_and(|v| v.eq_ignore_ascii_case("post"));
    if !campos.is_empty() && !envia {
        consulta = [consulta, campos.join("&")]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("&");
    }
    // «Url::join» codificaría las llaves del hueco: solo se usa para lo que va delante.
    if !url.contains("://") {
        let origen = direccion.origin().ascii_serialization();
        url = format!("{origen}/{}", url.trim_start_matches('/'));
    } else if let Some(r) = url
        .strip_prefix("http://")
        .filter(|_| direccion.scheme() == "https")
    {
        url = format!("https://{r}");
    }
    if !consulta.is_empty() {
        url = format!("{url}?{consulta}");
    }
    let plantilla = if envia {
        Plantilla::con_cuerpo(&url, Some(&campos.join("&")))
    } else {
        Plantilla::nueva(&url)
    }
    .ok()?;
    let suyo = Url::parse(&plantilla.para("x")).ok()?;
    mismo_sitio(suyo.host_str()?, direccion.host_str()?).then_some(plantilla)
}

/// Un molde de OpenSearch con lo que se sabe puesto, y lo que se puede dejar en blanco, en blanco.
fn rellenar_molde(molde: &str, hueco: &str) -> String {
    let mut hecho = String::with_capacity(molde.len());
    let mut resto = molde;
    while let Some(i) = resto.find('{') {
        hecho.push_str(&resto[..i]);
        let Some(fin) = resto[i..].find('}') else {
            resto = &resto[i..];
            break;
        };
        let nombre = resto[i + 1..i + fin].trim_end_matches('?');
        hecho.push_str(match nombre.rsplit(':').next().unwrap_or_default() {
            "searchTerms" => hueco,
            "count" => "50",
            "startIndex" | "startPage" => "1",
            "language" => "*",
            "inputEncoding" | "outputEncoding" => "UTF-8",
            _ => "",
        });
        resto = &resto[i + fin + 1..];
    }
    hecho.push_str(resto);
    hecho
}

/// Los «busca aquí» de un canal o de un catálogo: la descripción que hay que leer, o ya el molde.
pub(super) fn buscadores_de_un_canal(
    cabeza: &str,
    direccion: &Url,
) -> Vec<(String, Option<Plantilla>)> {
    let mut hay = Vec::new();
    let mut poner = |href: &str| {
        let href = href.trim();
        if href.contains("{searchTerms") {
            hay.extend(suelto(href, direccion).map(|p| (p.texto().to_owned(), Some(p))));
        } else if let Some(url) = enlace(href, direccion) {
            hay.push((url, None));
        }
    };
    if let Some(v) = como_json(cabeza) {
        let links = v.get("links").and_then(serde_json::Value::as_array);
        for l in links.into_iter().flatten().take(MAX_CAMPOS) {
            let es = l.get("rel").is_some_and(|r| {
                r == "search"
                    || r.as_array()
                        .is_some_and(|r| r.iter().any(|r| r == "search"))
            });
            if let (true, Some(href)) = (es, l.get("href").and_then(serde_json::Value::as_str)) {
                poner(&de_rfc6570(href));
            }
        }
    } else {
        let mut resto = cabeza;
        while let Some(i) = resto.find('<') {
            resto = &resto[i..];
            let Some((m, sigue)) = Marca::leer(resto) else {
                resto = &resto[1..];
                continue;
            };
            resto = sigue;
            let es = m.etiqueta.rsplit(':').next() == Some("link")
                && m.valor("rel")
                    .is_some_and(|r| r.eq_ignore_ascii_case("search"));
            if let (true, Some(href)) = (es, m.valor("href")) {
                poner(&desescapar(&href));
            }
        }
    }
    hay.truncate(MAX_VIAS);
    hay
}

fn suelto(molde: &str, direccion: &Url) -> Option<Plantilla> {
    let sin_nada = Marca {
        etiqueta: String::new(),
        cierra: false,
        sola: true,
        atributos: Vec::new(),
    };
    de_molde(molde, &[], &sin_nada, direccion)
}

/// «/buscar{?query,title}», que es como lo dicen los OPDS en JSON, en la forma de los demás moldes.
fn de_rfc6570(href: &str) -> String {
    let Some((antes, campos)) = href
        .strip_suffix('}')
        .and_then(|h| h.split_once("{?").or_else(|| h.split_once("{&")))
    else {
        return href.replace("{query}", "{searchTerms}");
    };
    let suyo = campos
        .split(',')
        .map(str::trim)
        .find(|c| ["query", "q", "searchTerms"].contains(c));
    let union = if antes.contains('?') { '&' } else { '?' };
    match suyo {
        Some(c) => format!("{antes}{union}{c}={{searchTerms}}"),
        None => antes.to_owned(),
    }
}

fn como_json(texto: &str) -> Option<serde_json::Value> {
    let texto = texto.trim_start_matches('\u{feff}').trim_start();
    texto
        .starts_with('{')
        .then(|| serde_json::from_str(texto).ok())?
}

/// Cómo se llama un canal, por lo que va antes de su primera entrada.
pub(super) fn titulo_de_un_canal(cabeza: &str) -> Option<String> {
    let dicho = if let Some(v) = como_json(cabeza) {
        v.pointer("/metadata/title")?.as_str()?.to_owned()
    } else {
        let desde = cabeza.find("<title")?;
        let dentro = &cabeza[desde + cabeza[desde..].find('>')? + 1..];
        dentro[..dentro.find("</title")?]
            .trim()
            .trim_start_matches("<![CDATA[")
            .trim_end_matches("]]>")
            .to_owned()
    };
    let limpio: String = limpio(&dicho).chars().take(60).collect();
    (!limpio.is_empty()).then_some(limpio)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(u: &str) -> Url {
        Url::parse(u).expect("dirección")
    }

    fn textos(vias: &[Plantilla]) -> Vec<&str> {
        vias.iter().map(Plantilla::texto).collect()
    }

    #[test]
    fn una_web_dice_si_es_para_adultos() {
        for (html, es) in [
            (r#"<head><meta name="rating" content="adult"></head>"#, true),
            (
                r#"<meta NAME=RATING content="RTA-5042-1996-1400-1577-RTA">"#,
                true,
            ),
            (r#"<meta name="rating" content="general">"#, false),
            (
                r#"<meta name="description" content="adult education">"#,
                false,
            ),
            ("<p>rating adult</p>", false),
        ] {
            assert_eq!(se_dice_de_adultos(html), es, "{html}");
        }
    }

    #[test]
    fn se_encuentra_el_formulario_de_buscar_y_no_los_demas() {
        let html = r#"<form action="/entrar" method=post><input name=u><input type=password name=p></form>
          <form action="/boletin"><input type=email name=correo></form>
          <!-- <form action="/no"><input type=search name=q></form> -->
          <form role="search" action="/catalogo/?viejo=1" id=buscador>
            <input type=hidden name="tipo" value="mapas &amp; planos"><input type=hidden name=csrf_token value=abc123>
            <select name=orden><option value=fecha>Fecha<option value=relevancia selected>Mejores</select>
            <input type=checkbox name=con value=1><input type=checkbox name=libre value=1 checked>
            <input type="text" name="consulta" placeholder="Buscar en el catálogo"><input type=submit name=ir value=Ir></form>"#;
        let p = de_portada(html, &base("https://www.ejemplo.org/inicio"));
        assert_eq!(
            textos(&p.formularios),
            [
                "https://www.ejemplo.org/catalogo/?tipo=mapas%20%26%20planos&orden=relevancia&libre=1&consulta={palabras+}"
            ]
        );
    }

    #[test]
    fn uno_que_envia_guarda_lo_que_se_envia_y_el_de_otra_web_no_vale() {
        let html = r#"<form action="https://buscador.example/search"><input name=q></form>
          <form action="http://ejemplo.org/b.php?x=1" method=POST><input name=s><input type=hidden name=n value=20></form>"#;
        let p = de_portada(html, &base("https://ejemplo.org/"));
        let [una] = &p.formularios[..] else {
            panic!("{:?}", p.formularios)
        };
        let pide = una.pregunta("dos mares");
        assert_eq!(pide.url, "https://ejemplo.org/b.php?x=1");
        assert_eq!(pide.cuerpo.as_deref(), Some("s=dos+mares&n=20"));
    }

    #[test]
    fn lo_que_anuncia_para_programas() {
        let html = r#"<link rel="search" type="application/opensearchdescription+xml" href="/os.xml" title="X">
          <link rel='https://api.w.org/' href='https://ejemplo.org/wp-json/' />
          <link rel=alternate type="application/rss+xml" href="/feed/"><link rel=alternate type="application/rss+xml" href="/comments/feed/">
          <link rel="search" href="https://otra.example/os.xml"><link rel=alternate hreflang=en href="/en">"#;
        let p = de_portada(html, &base("https://ejemplo.org/"));
        assert_eq!(p.descripciones, ["https://ejemplo.org/os.xml"]);
        assert_eq!(p.canales, ["https://ejemplo.org/feed/"]);
        assert_eq!(
            textos(&p.interfaces),
            ["https://ejemplo.org/wp-json/wp/v2/search?per_page=50&search={palabras+}"]
        );
    }

    #[test]
    fn una_descripcion_pone_delante_lo_que_es_para_programas() {
        let xml = r#"<?xml version="1.0"?><OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/"><ShortName>Mapas &amp; planos</ShortName>
          <Url type="application/x-suggestions+json" template="https://ejemplo.org/s?q={searchTerms}"/>
          <Url type="text/html" template="https://ejemplo.org/b/{searchTerms}?p={startPage?}&amp;l={language?}&amp;z={otra:cosa?}"/>
          <Url type="application/atom+xml" template="http://www.ejemplo.org/atom?n={count}&amp;q={searchTerms}"/>
          <Url type="text/html" method="post" template="https://ejemplo.org/p"><Param name="q" value="{searchTerms}"/></Url>
          <Url type="text/html" template="https://otra.example/?q={searchTerms}"/></OpenSearchDescription>"#;
        let (nombre, vias) = de_descripcion(xml, &base("https://ejemplo.org/os.xml"));
        assert_eq!(nombre.as_deref(), Some("Mapas & planos"));
        assert_eq!(
            textos(&vias),
            [
                "https://www.ejemplo.org/atom?n=50&q={palabras+}",
                "https://ejemplo.org/b/{palabras}?p=1&l=*&z=",
                "https://ejemplo.org/p"
            ]
        );
        assert_eq!(vias[2].pregunta("a b").cuerpo.as_deref(), Some("q=a+b"));
    }

    #[test]
    fn un_catalogo_dice_donde_se_busca_en_xml_y_en_json() {
        let aqui = base("https://ejemplo.org/opds/");
        let xml = r#"<feed><title>Libros &amp; más</title><link rel="search" href="os.xml"/><link rel="search" href="/b?q={searchTerms}&amp;p={startPage?}"/>"#;
        let hay = buscadores_de_un_canal(xml, &aqui);
        assert_eq!(hay[0], ("https://ejemplo.org/opds/os.xml".to_owned(), None));
        assert_eq!(hay[1].0, "https://ejemplo.org/b?q={palabras+}&p=1");
        assert_eq!(titulo_de_un_canal(xml).as_deref(), Some("Libros & más"));
        let json = r#"{"metadata":{"title":"Libre"},"links":[{"rel":"self","href":"/x"},{"rel":"search","href":"/b{?query,title}","templated":true}]}"#;
        let hay = buscadores_de_un_canal(json, &aqui);
        assert_eq!(hay.len(), 1);
        assert_eq!(hay[0].0, "https://ejemplo.org/b?query={palabras+}");
        assert_eq!(titulo_de_un_canal(json).as_deref(), Some("Libre"));
    }

    #[test]
    fn de_los_programas_conocidos_va_delante_el_que_dice_la_portada() {
        let hay =
            de_programas_conocidos(&base("https://a.org/data/es"), "<meta content='ckan 2.10'>");
        assert_eq!(
            textos(&hay)[..2],
            [
                "https://a.org/data/api/3/action/package_search?rows=50&q={palabras+}",
                "https://a.org/api/3/action/package_search?rows=50&q={palabras+}"
            ]
        );
        let q = |t: &str| con_q(&Plantilla::nueva(t).expect("vale")).map(|p| p.texto().to_owned());
        assert_eq!(
            q("https://a.org/b?lang=es&term={palabras+}").as_deref(),
            Some("https://a.org/b?q={palabras+}")
        );
        assert_eq!(q("https://a.org/b?q={palabras+}"), None);
    }

    #[test]
    fn una_portada_que_solo_manda_a_otra_dice_a_cual() {
        let manda = |html: &str| a_donde_manda(html, &base("https://a.org/"));
        assert_eq!(
            manda("<meta http-equiv='Refresh' content='0; URL=es/inicio.do'>").as_deref(),
            Some("https://a.org/es/inicio.do")
        );
        for no in [
            "<meta http-equiv=refresh content='300'>",
            "<meta http-equiv=refresh content='0;url=https://otra.net/'>",
            "<meta http-equiv=refresh content='0;url=http://a.org/x'>",
            "<meta http-equiv=refresh content='900;url=/x'>",
            "<meta http-equiv=refresh content='0;url=/'>",
        ] {
            assert_eq!(manda(no), None, "{no}");
        }
    }

    #[test]
    fn de_la_portada_se_va_a_donde_se_busca_y_a_donde_lo_cuenta() {
        let e = |u: &str, t: &str| (u.to_owned(), t.to_owned());
        let hay = un_paso_mas(
            &[
                e("https://ejemplo.org/noticias/1", "Una noticia sobre faros"),
                e("https://search.ejemplo.org/", "Metadatos"),
                e("https://ejemplo.org/documentacion/api/", "REST API"),
                e("https://otra.example/api", "API"),
                e("https://ejemplo.org/catalogo#x", "Catálogo"),
            ],
            &base("https://www.ejemplo.org/"),
        );
        assert_eq!(
            hay.buscadores,
            [
                "https://search.ejemplo.org/",
                "https://ejemplo.org/catalogo"
            ]
        );
        assert_eq!(
            hay.para_programas,
            ["https://ejemplo.org/documentacion/api/"]
        );
    }

    #[test]
    fn los_ejemplos_dicen_como_se_pregunta() {
        let html = r#"<code>https://api.ejemplo.org/works?query=mar+azul&amp;rows=5&amp;mailto=yo@ejemplo.org</code>
          <a href="https://otra.example/?q=1">x</a> https://ejemplo.org/x?id=3 <a href='https://ejemplo.org/b?q=uno&apikey=abc'>y</a>."#;
        assert_eq!(
            textos(&ejemplos(html, &base("https://www.ejemplo.org/api"))),
            [
                "https://api.ejemplo.org/works?query={palabras+}&rows=5",
                "https://ejemplo.org/b?q={palabras+}"
            ]
        );
    }

    #[test]
    fn se_piden_mas_y_la_lista() {
        let p = |t: &str| Plantilla::nueva(t).expect(t);
        assert_eq!(
            con_mas(&p("https://a.org/w?q={palabras}&page%5Bsize%5D=1&x=1"))
                .as_ref()
                .map(Plantilla::texto),
            Some("https://a.org/w?q={palabras}&page%5Bsize%5D=50&x=1")
        );
        assert_eq!(con_mas(&p("https://a.org/w?q={palabras}&rows=100")), None);
        assert_eq!(
            siempre_la_lista(p("https://a.org/w/index.php?search={palabras+}")).texto(),
            "https://a.org/w/index.php?search={palabras+}&fulltext=1"
        );
        let otra = p("https://a.org/b?search={palabras+}");
        assert_eq!(siempre_la_lista(otra.clone()), otra);
    }

    #[test]
    fn el_buscador_de_la_ayuda_no_es_el_de_la_web() {
        let enlaces = |a: &str| [(a.to_owned(), "Buscar".to_owned())];
        let desde = |u: &str| Url::parse(u).expect("vale");
        let hay = |a: &str, de: &str| !un_paso_mas(&enlaces(a), &desde(de)).buscadores.is_empty();
        assert!(!hay(
            "https://support.museo.org/search",
            "https://fondos.museo.org/"
        ));
        assert!(hay(
            "https://catalogo.museo.org/search",
            "https://fondos.museo.org/"
        ));
        // La persona ha dicho justo esa.
        assert!(hay(
            "https://support.museo.org/search",
            "https://support.museo.org/"
        ));
    }

    #[test]
    fn dos_webs_no_son_la_misma_por_acabar_igual() {
        for (a, b, si) in [
            ("www.museo.org", "catalogo.museo.org", true),
            ("museo.org", "otro.org", false),
            ("uno.org.uk", "dos.org.uk", false),
            ("a.uno.org.uk", "uno.org.uk", true),
            ("10.0.0.1", "10.9.0.1", false),
            ("museo.org.malo.example", "museo.org", false),
            ("a.github.io", "b.github.io", false),
            ("www.a.github.io", "a.github.io", true),
            ("github.io", "a.github.io", false),
            ("uno.blogspot.com", "dos.blogspot.com", false),
            ("uno.kyoto.jp", "dos.kyoto.jp", false),
            ("museo.prueba", "www.museo.prueba", true),
            ("nas", "otro", false),
        ] {
            assert_eq!(mismo_sitio(a, b), si, "{a} {b}");
        }
    }

    #[test]
    fn con_mala_idea_no_se_cuelga() {
        for trozo in [
            "<form>",
            "<input name=q>",
            "<link rel=search href=/x>",
            "<select name=a>",
            "<",
        ] {
            let _ = de_portada(&trozo.repeat(60_000), &base("https://a.org/"));
            let _ = de_descripcion(&trozo.repeat(60_000), &base("https://a.org/"));
        }
        assert_eq!(rellenar_molde("a{b", "x"), "a{b");
    }
}

//! Capa Torznab/RSS configurable: indexadores compatibles con Jackett, Prowlarr o un daemon
//! BoltTorrent, con comprobación previa (`t=caps`), paginación, varios indexadores y traducción
//! de errores `<error code description>`.
//!
//! Contrato mínimo:
//! - Comprobar: `GET <endpoint>?t=caps` (sin clave) → [`Capabilities`] (nombre y categorías).
//! - Buscar: `GET <endpoint>?t=search&q=…&cat=…&limit=…&offset=…&apikey=…` (clave codificada en
//!   la URL y ocultada en todo mensaje de error o registro).
//!
//! Mapeo a [`SearchHit`]:
//! - `magnet` ← attr `magneturl`, elemento `magneturi`, `enclosure` con `magnet:` o `magnet:?…`
//!   en `description`/`content`; `infohash` ← attr/elemento `infohash` o `parse_magnet(magnet)`.
//! - `torrent_url` ← `enclosure url="…"` (RSS) o `<link rel="enclosure" href="…">` (Atom) si es
//!   `http`/`https` y no es imagen, audio, vídeo, EPUB ni PDF; y cualquier `<link>` o `enclosure`
//!   que acabe en `.torrent`.
//! - `descarga_directa` ← solo cuando no hay torrent ni magnet: `enclosure` `https` de audio, vídeo,
//!   EPUB o PDF, o enlace de adquisición OPDS (`acquisition` u `open-access`, sin precio).
//! - `size` ← attr `size`, `length` del enclosure (> 0) o elementos `size`/`contentlength`.
//! - `seeders` ← attr/elemento `seeders`; `leechers` ← attr/elemento `leechers` o, en su ausencia,
//!   `peers.saturating_sub(seeders)`.
//! - `grabs` ← attr/elemento `grabs`; `file_count` ← attr/elemento `files`.
//! - `category` ← la más específica conocida entre todas las etiquetas `category`
//!   ([`Category::from_torznab_codes`]); si ninguna es conocida, [`Category::Otros`].
//! - `added` ← `pubDate`/`published`/`date`/`updated` (RFC 822 / RFC 3339).

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::adaptadores::comunes::{fecha, magnet_en_texto, tamaño};
use crate::adaptadores::rss::{attr, attrs, lower};
use crate::category::Category;
use crate::hash::InfoHash;
use crate::hit::{SearchHit, parse_quality};
use crate::magnet::{decode_component, encode_component, parse_magnet};
use crate::net::client::{SourceClient, es_url_http, sanitizar_texto_clave};
use crate::source::SourceKind;

/// Configuración de un indexador Torznab (Jackett, Prowlarr u otro compatible).
#[derive(Clone, PartialEq, Eq)]
pub struct TorznabConfig {
    /// Identificador estable del indexador (para caché, estado y logs).
    pub id: String,
    /// Nombre visible (del usuario o obtenido mediante `t=caps`).
    pub nombre: String,
    /// URL base tal como la copian Jackett o Prowlarr.
    ///
    /// Ejemplos válidos:
    /// - Jackett: `http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/api?apikey=…`
    /// - Jackett (sin `/api`): `http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab`
    /// - Prowlarr: `http://127.0.0.1:9696/1/api`
    pub base: String,
    /// Clave de API (vacía = no se envía; si `base` ya llevaba `apikey=` y `clave` está vacía,
    /// se reutiliza la de `base`).
    pub clave: String,
}

impl std::fmt::Debug for TorznabConfig {
    /// Sin la clave ni la dirección, que puede llevarla dentro.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TorznabConfig")
            .field("id", &self.id)
            .field("nombre", &self.nombre)
            .finish_non_exhaustive()
    }
}

impl TorznabConfig {
    /// Crea la configuración de un indexador Torznab.
    pub fn nueva(
        id: impl Into<String>,
        nombre: impl Into<String>,
        base: impl Into<String>,
        clave: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            nombre: nombre.into(),
            base: base.into(),
            clave: clave.into(),
        }
    }

    /// URL del endpoint normalizada (sin parámetros transitorios ni `apikey`).
    pub fn endpoint(&self) -> String {
        normalizar_endpoint(&self.base).0
    }

    /// Clave efectiva (la explícita o la que venía incrustada en `base`).
    fn clave_efectiva(&self) -> String {
        if !self.clave.is_empty() {
            return self.clave.clone();
        }
        normalizar_endpoint(&self.base).1.unwrap_or_default()
    }
}

/// Categoría anunciada por un indexador en `t=caps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorznabCategory {
    /// Código numérico Torznab (p. ej. `2000`, `5070`).
    pub id: u32,
    /// Nombre visible devuelto por el indexador.
    pub nombre: String,
    /// Categoría equivalente en Undaload.
    pub categoria: Category,
}

/// Capacidades devueltas por `t=caps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Nombre del indexador (`<server title="…">`).
    pub nombre: String,
    /// Versión declarada del servidor, si viene.
    pub version: Option<String>,
    /// Límite de resultados por defecto por página.
    pub limit_default: Option<u32>,
    /// Límite máximo de resultados por página.
    pub limit_max: Option<u32>,
    /// Categorías y subcategorías ofrecidas.
    pub categorias: Vec<TorznabCategory>,
    /// Tipos de búsqueda anunciados (`search`, `tvsearch`, `movie`…).
    pub busquedas: Vec<String>,
}

impl Capabilities {
    /// ¿El indexador declara soporte para `t=tvsearch`?
    pub fn soporta_tvsearch(&self) -> bool {
        self.busquedas
            .iter()
            .any(|b| b == "tv-search" || b == "tvsearch")
    }

    /// ¿El indexador declara soporte para `t=movie`?
    pub fn soporta_movie(&self) -> bool {
        self.busquedas
            .iter()
            .any(|b| b == "movie-search" || b == "movie")
    }
}

/// Modo de búsqueda Torznab elegido según capacidades y consulta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModoBusqueda {
    /// Búsqueda general (`t=search`).
    Search,
    /// Búsqueda de series (`t=tvsearch`, con `season`/`ep` cuando proceda).
    TvSearch,
    /// Búsqueda de películas (`t=movie`).
    Movie,
}

/// Resultado de analizar una consulta frente a las capacidades del indexador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsultaTorznab {
    /// Modo (`search`, `tvsearch` o `movie`).
    pub modo: ModoBusqueda,
    /// Texto de búsqueda (sin el marcador de temporada/episodio en `tvsearch`).
    pub q: String,
    /// Temporada detectada (p. ej. `2` en `s02e05`, `2x05` o `s02`).
    pub season: Option<u32>,
    /// Episodio detectado (p. ej. `5` en `s02e05` o `2x05`).
    pub ep: Option<u32>,
}

/// Extrae `(q_limpio, season, ep)` de marcadores `s02e05`, `2x05`, `s02` o `season 2`.
fn extraer_temporada_episodio(consulta: &str) -> (String, Option<u32>, Option<u32>) {
    let palabras: Vec<&str> = consulta.split_whitespace().collect();
    let mut season = None;
    let mut ep = None;
    let mut restantes = Vec::with_capacity(palabras.len());
    let mut i = 0usize;
    while i < palabras.len() {
        let p = palabras[i];
        let lower = p.to_ascii_lowercase();
        if season.is_none()
            && let Some((s, e)) = parse_sxxexx(&lower)
        {
            season = Some(s);
            ep = e;
            i += 1;
            continue;
        }
        if season.is_none()
            && matches!(lower.as_str(), "season" | "temporada" | "temp")
            && let Some(sig) = palabras.get(i + 1)
            && let Ok(s) = sig.parse::<u32>()
        {
            season = Some(s);
            i += 2;
            continue;
        }
        restantes.push(p);
        i += 1;
    }
    let limpio = restantes.join(" ");
    let q = if limpio.is_empty() {
        consulta.trim().to_owned()
    } else {
        limpio
    };
    (q, season, ep)
}

fn parse_sxxexx(lower: &str) -> Option<(u32, Option<u32>)> {
    let limpio = lower.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    // s02e05 o s02
    if let Some(resto) = limpio.strip_prefix('s') {
        if let Some((s_str, e_str)) = resto.split_once('e')
            && !s_str.is_empty()
            && !e_str.is_empty()
            && s_str.bytes().all(|b| b.is_ascii_digit())
            && e_str.bytes().all(|b| b.is_ascii_digit())
        {
            return Some((s_str.parse().ok()?, Some(e_str.parse().ok()?)));
        }
        if !resto.is_empty() && resto.len() <= 2 && resto.bytes().all(|b| b.is_ascii_digit()) {
            return Some((resto.parse().ok()?, None));
        }
    }
    // 2x05
    if let Some((s_str, e_str)) = limpio.split_once('x')
        && !s_str.is_empty()
        && !e_str.is_empty()
        && s_str.bytes().all(|b| b.is_ascii_digit())
        && e_str.bytes().all(|b| b.is_ascii_digit())
    {
        return Some((s_str.parse().ok()?, Some(e_str.parse().ok()?)));
    }
    None
}

/// Elige `t=tvsearch`, `t=movie` o `t=search` según `caps`, la categoría y la consulta.
pub fn elegir_modo(
    consulta: &str,
    categoria: Option<Category>,
    caps: Option<&Capabilities>,
) -> ConsultaTorznab {
    let (q_limpio, season, ep) = extraer_temporada_episodio(consulta);
    if (season.is_some() || ep.is_some()) && caps.is_some_and(Capabilities::soporta_tvsearch) {
        return ConsultaTorznab {
            modo: ModoBusqueda::TvSearch,
            q: q_limpio,
            season,
            ep,
        };
    }
    if categoria == Some(Category::Movies) && caps.is_some_and(Capabilities::soporta_movie) {
        return ConsultaTorznab {
            modo: ModoBusqueda::Movie,
            q: consulta.trim().to_owned(),
            season: None,
            ep: None,
        };
    }
    ConsultaTorznab {
        modo: ModoBusqueda::Search,
        q: consulta.to_owned(),
        season: None,
        ep: None,
    }
}

/// Normaliza una URL copiada de Jackett o Prowlarr.
///
/// Devuelve `(endpoint_limpio, apikey_extraida_si_habia)`.
/// - Elimina fragmentos `#…` y parámetros `t`, `q`, `cat`, `limit`, `offset`, `apikey`.
/// - Añade `/api` si la ruta no acaba en `/api`, `.php` ni `/search`.
pub fn normalizar_endpoint(raw: &str) -> (String, Option<String>) {
    let sin_frag = raw.trim().split('#').next().unwrap_or("").trim();
    let (base, query) = match sin_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (sin_frag, None),
    };
    let mut apikey = None;
    let mut extras = Vec::new();
    if let Some(q) = query {
        for par in q.split('&') {
            if par.is_empty() {
                continue;
            }
            let (k, v) = match par.split_once('=') {
                Some((k, v)) => (k, v),
                None => (par, ""),
            };
            match k.to_ascii_lowercase().as_str() {
                "apikey" => {
                    let dec = decode_component(v);
                    if !dec.is_empty() {
                        apikey = Some(dec);
                    }
                }
                "t" | "q" | "cat" | "limit" | "offset" => {}
                _ => extras.push(par),
            }
        }
    }
    let mut endpoint = base.trim_end_matches('/').to_owned();
    let path = match endpoint.split_once("://") {
        Some((_, resto)) => resto.find('/').map_or("", |i| &resto[i..]),
        None => endpoint.as_str(),
    };
    let lower_path = path.to_ascii_lowercase();
    let ya_es_endpoint = lower_path.ends_with("/api")
        || lower_path.ends_with("/api/torznab")
        || lower_path.ends_with("/search")
        || lower_path.ends_with(".php");
    if !endpoint.is_empty() && !ya_es_endpoint {
        endpoint.push_str("/api");
    }
    if !extras.is_empty() {
        endpoint.push('?');
        endpoint.push_str(&extras.join("&"));
    }
    (endpoint, apikey)
}

fn agregar_param(url: &mut String, clave: &str, valor: &str) {
    let sep = if url.contains('?') { '&' } else { '?' };
    url.push(sep);
    url.push_str(clave);
    url.push('=');
    url.push_str(valor);
}

/// URL para comprobar un indexador (`t=caps`, sin clave).
pub fn url_caps(config: &TorznabConfig) -> String {
    let mut url = config.endpoint();
    agregar_param(&mut url, "t", "caps");
    url
}

/// URL de búsqueda usando `t=tvsearch` o `t=movie` cuando `caps` lo declare y la consulta
/// incluya temporada/episodio o la categoría sea películas; en caso contrario, `t=search`.
pub fn url_busqueda_con_caps(
    config: &TorznabConfig,
    consulta: &str,
    categoria: Option<Category>,
    caps: Option<&Capabilities>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> String {
    let plan = elegir_modo(consulta, categoria, caps);
    let mut url = config.endpoint();
    let tipo = match plan.modo {
        ModoBusqueda::Search => "search",
        ModoBusqueda::TvSearch => "tvsearch",
        ModoBusqueda::Movie => "movie",
    };
    agregar_param(&mut url, "t", tipo);
    let q = encode_component(&plan.q);
    agregar_param(&mut url, "q", &q);
    if let Some(season) = plan.season {
        agregar_param(&mut url, "season", &season.to_string());
    }
    if let Some(ep) = plan.ep {
        agregar_param(&mut url, "ep", &ep.to_string());
    }
    if let Some(codes) = categoria.and_then(|c| c.torznab_codes()) {
        let lista = codes
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        agregar_param(&mut url, "cat", &lista);
    }
    if let Some(limit) = limit {
        agregar_param(&mut url, "limit", &limit.to_string());
    }
    if let Some(offset) = offset {
        agregar_param(&mut url, "offset", &offset.to_string());
    }
    let clave = config.clave_efectiva();
    if !clave.is_empty() {
        let codificada = encode_component(&clave);
        agregar_param(&mut url, "apikey", &codificada);
    }
    url
}

/// Elimina cualquier aparición de la clave (en crudo o codificada) y parámetros sensibles.
fn redactar_error(config: &TorznabConfig, texto: String) -> String {
    let mut out = sanitizar_texto_clave(&texto);
    let clave = config.clave_efectiva();
    if !clave.is_empty() {
        out = out.replace(&clave, "***");
        let codificada = encode_component(&clave);
        if !codificada.is_empty() {
            out = out.replace(&codificada, "***");
        }
    }
    out
}

/// Comprueba un indexador mediante `t=caps` antes de guardarlo.
pub async fn comprobar(
    cliente: &SourceClient,
    config: &TorznabConfig,
) -> Result<Capabilities, String> {
    let url = url_caps(config);
    let respuesta = cliente
        .get(&url)
        .await
        .map_err(|e| redactar_error(config, format!("torznab: {}", e.message())))?;
    if !respuesta.ok() {
        return Err(redactar_error(
            config,
            format!(
                "torznab: ese buscador ha contestado con un error {}",
                respuesta.status
            ),
        ));
    }
    parse_caps(&respuesta.body_text()).map_err(|e| redactar_error(config, e))
}

/// Consulta un indexador Torznab con paginación (`limit`/`offset`).
pub async fn buscar_paginado(
    cliente: &SourceClient,
    config: &TorznabConfig,
    consulta: &str,
    categoria: Option<Category>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<SearchHit>, String> {
    buscar_con_caps(cliente, config, consulta, categoria, None, limit, offset).await
}

/// Consulta un indexador eligiendo `tvsearch`, `movie` o `search` según sus `caps`.
pub async fn buscar_con_caps(
    cliente: &SourceClient,
    config: &TorznabConfig,
    consulta: &str,
    categoria: Option<Category>,
    caps: Option<&Capabilities>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<SearchHit>, String> {
    let url = url_busqueda_con_caps(config, consulta, categoria, caps, limit, offset);
    let respuesta = cliente
        .get(&url)
        .await
        .map_err(|e| redactar_error(config, format!("torznab: {}", e.message())))?;
    if !respuesta.ok() {
        return Err(redactar_error(
            config,
            format!(
                "torznab: ese buscador ha contestado con un error {}",
                respuesta.status
            ),
        ));
    }
    parse_feed(&respuesta.body_text()).map_err(|e| redactar_error(config, e))
}

/// Traduce un `<error code description>` de Torznab/Newznab a una frase clara en español.
fn traducir_error_torznab(code: &str, description: &str) -> String {
    let desc = sanitizar_texto_clave(description.trim());
    let frase = match code.trim() {
        "100" => "Su clave no vale",
        "101" => "Te han suspendido la cuenta en ese buscador",
        "102" => "Tu cuenta no tiene permiso para buscar ahí",
        "103" => "Ese buscador no admite cuentas nuevas",
        "104" => "Tu cuenta en ese buscador hay que renovarla",
        "105" => "Su clave ya no vale: la han retirado",
        "106" => "Falta verificar tu cuenta en ese buscador",
        "107" => "Tu cuenta en ese buscador ha caducado",
        "200" => "Ese buscador dice que a la pregunta le falta algo",
        "201" => "Ese buscador no entiende la pregunta",
        "202" | "9100" => "Ese buscador no sabe hacer eso",
        "203" => "Ese buscador no puede hacer eso ahora",
        "300" => "No se encontraron resultados",
        "429" | "500" | "501" => "Ese buscador no admite más preguntas por ahora",
        "900" => "Ese buscador ha fallado por dentro",
        "910" => "Ese buscador tiene cerrado el paso a otros programas",
        _ => "",
    };
    // Lo que escribe el indexador suele venir en inglés: al diario.
    if !desc.is_empty() {
        undaload_sistema::diario::anotar("indexador", &desc);
    }
    if frase.is_empty() {
        format!("torznab: ese buscador ha contestado con un error {code}")
    } else {
        format!("torznab: {frase} (error {code})")
    }
}

/// Parsea la respuesta XML de `t=caps`.
pub fn parse_caps(texto: &str) -> Result<Capabilities, String> {
    let mut reader = Reader::from_str(texto);
    {
        let c = reader.config_mut();
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
    }
    let mut raiz: Option<String> = None;
    let mut nombre = String::new();
    let mut version = None;
    let mut limit_default = None;
    let mut limit_max = None;
    let mut categorias = Vec::new();
    let mut busquedas = Vec::new();

    loop {
        let evento = match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(e) => e,
            Err(_) => {
                return Err(
                    "torznab: ese buscador ha contestado algo que no se entiende".to_owned(),
                );
            }
        };
        let (e, _) = match evento {
            Event::Start(e) => (e, false),
            Event::Empty(e) => (e, true),
            _ => continue,
        };
        let tag = lower(e.local_name().as_ref());
        let a = attrs(&e);
        if raiz.is_none() {
            match tag.as_str() {
                "caps" => {
                    raiz = Some(tag);
                    continue;
                }
                "error" => {
                    let code = attr(&a, "code").unwrap_or("?");
                    let desc = attr(&a, "description").unwrap_or("");
                    return Err(traducir_error_torznab(code, desc));
                }
                _ => {
                    return Err(
                        "torznab: ese buscador ha contestado algo que no se entiende".to_owned(),
                    );
                }
            }
        }
        match tag.as_str() {
            "server" => {
                if let Some(t) = attr(&a, "title") {
                    nombre = t.to_owned();
                }
                if let Some(v) = attr(&a, "version") {
                    version = Some(v.to_owned());
                }
            }
            "limits" => {
                limit_default = attr(&a, "default").and_then(|v| v.parse::<u32>().ok());
                limit_max = attr(&a, "max").and_then(|v| v.parse::<u32>().ok());
            }
            "search" | "tv-search" | "tvsearch" | "movie-search" | "movie" | "music-search"
            | "book-search" => {
                let disponible = attr(&a, "available").unwrap_or("yes");
                if disponible.eq_ignore_ascii_case("yes") && !busquedas.contains(&tag) {
                    busquedas.push(tag);
                }
            }
            "category" | "subcat" => {
                if let (Some(id_str), Some(name)) = (attr(&a, "id"), attr(&a, "name"))
                    && let Ok(id) = id_str.parse::<u32>()
                {
                    let categoria = Category::from_torznab_code(id).unwrap_or(Category::Otros);
                    if !categorias.iter().any(|c: &TorznabCategory| c.id == id) {
                        categorias.push(TorznabCategory {
                            id,
                            nombre: name.to_owned(),
                            categoria,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    if raiz.is_none() {
        return Err("torznab: ese buscador ha contestado algo que no se entiende".to_owned());
    }
    Ok(Capabilities {
        nombre,
        version,
        limit_default,
        limit_max,
        categorias,
        busquedas,
    })
}

/// Item crudo de un feed (campos que mapean a [`SearchHit`]).
#[derive(Default)]
struct Item {
    title: String,
    link: Option<String>,
    alternate: Option<String>,
    /// Su propio catálogo, en los OPDS que no dan el archivo hasta entrar en él.
    seccion: Option<String>,
    comments: Option<String>,
    magnet: Option<String>,
    torrent_url: Option<String>,
    directa: Option<Directa>,
    /// Enlace de adquisición OPDS a la espera de saber si lleva precio.
    adquisicion: Option<Directa>,
    infohash: Option<InfoHash>,
    size: Option<u64>,
    seeders: Option<u64>,
    leechers: Option<u64>,
    peers: Option<u64>,
    grabs: Option<u64>,
    file_count: Option<u64>,
    categories: Vec<String>,
    added: Option<i64>,
}

/// Parsea un feed RSS 2.0 / Atom / Torznab a [`SearchHit`]. Perdona XML sucio
/// (`check_end_names` off); un `<error code=…>` del indexador es Err traducido.
pub fn parse_feed(texto: &str) -> Result<Vec<SearchHit>, String> {
    leer_canal(texto, None)
}

/// Como [`parse_feed`], con los enlaces a medias («/libro/1.epub») completados desde `base`: los catálogos OPDS los
/// llevan casi siempre así.
pub(crate) fn parse_feed_en(texto: &str, base: &reqwest::Url) -> Result<Vec<SearchHit>, String> {
    leer_canal(texto, Some(base))
}

fn leer_canal(texto: &str, base: Option<&reqwest::Url>) -> Result<Vec<SearchHit>, String> {
    let mut reader = Reader::from_str(texto);
    {
        let c = reader.config_mut();
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
    }
    let mut stack: Vec<String> = Vec::new();
    let mut root: Option<String> = None;
    let mut item: Option<(usize, Item)> = None;
    let mut texto_buf = String::new();
    let mut hits = Vec::new();
    loop {
        let evento = match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(e) => e,
            Err(e) => {
                if hits.is_empty() && item.is_none() {
                    undaload_sistema::diario::anotar("indexador", e);
                    return Err(
                        "torznab: ese buscador ha contestado algo que no se entiende".to_owned(),
                    );
                }
                break;
            }
        };
        match evento {
            Event::Start(e) if root.is_none() => {
                let nombre = root_de(&e)?;
                root = Some(nombre.clone());
                stack.push(nombre);
            }
            Event::Empty(e) if root.is_none() => {
                root = Some(root_de(&e)?);
            }
            Event::Start(e) => {
                let nombre = lower(e.local_name().as_ref());
                let a = completos(attrs(&e), base);
                elemento(&nombre, &a, &stack, &mut item);
                texto_buf.clear();
                stack.push(nombre);
            }
            Event::Empty(e) => {
                let nombre = lower(e.local_name().as_ref());
                let a = completos(attrs(&e), base);
                elemento(&nombre, &a, &stack, &mut item);
            }
            Event::Text(t) => {
                texto_buf.push_str(&t.xml10_content());
            }
            Event::CData(t) => {
                texto_buf.push_str(&t);
            }
            Event::GeneralRef(r) => {
                let nombre: &str = &r;
                match r.resolve_char_ref() {
                    Ok(Some(c)) => texto_buf.push(c),
                    _ => match quick_xml::escape::resolve_predefined_entity(nombre) {
                        Some(v) => texto_buf.push_str(v),
                        None => match nombre {
                            "nbsp" => texto_buf.push(' '),
                            _ => {
                                texto_buf.push('&');
                                texto_buf.push_str(nombre);
                                texto_buf.push(';');
                            }
                        },
                    },
                }
            }
            Event::End(e) => {
                let nombre = lower(e.local_name().as_ref());
                let Some(pos) = stack.iter().rposition(|n| *n == nombre) else {
                    continue;
                };
                stack.truncate(pos);
                let valor = texto_buf.trim().to_owned();
                texto_buf.clear();
                texto_de(&nombre, valor, &stack, &mut item, &mut hits);
            }
            _ => {}
        }
    }
    if root.is_none() {
        return Err("torznab: ese buscador ha contestado algo que no se entiende".to_owned());
    }
    if let Some((_, item)) = item {
        hits.push(hit_de(item));
    }
    Ok(hits)
}

/// Los enlaces de un elemento, enteros.
fn completos(mut a: Vec<(String, String)>, base: Option<&reqwest::Url>) -> Vec<(String, String)> {
    let Some(base) = base else { return a };
    for (clave, valor) in &mut a {
        if (clave.eq_ignore_ascii_case("href") || clave.eq_ignore_ascii_case("url"))
            && !valor.contains(':')
            && let Ok(entero) = base.join(valor.trim())
        {
            *valor = entero.into();
        }
    }
    a
}

/// El primer elemento distingue un feed de un error del indexador o una página web.
fn root_de(e: &BytesStart) -> Result<String, String> {
    let nombre = lower(e.local_name().as_ref());
    match nombre.as_str() {
        "rss" | "feed" | "rdf" | "channel" => Ok(nombre),
        "error" => {
            let a = attrs(e);
            let code = attr(&a, "code").unwrap_or("?");
            let description = attr(&a, "description").unwrap_or("");
            Err(traducir_error_torznab(code, description))
        }
        _ => Err("torznab: ese buscador ha contestado algo que no se entiende".to_owned()),
    }
}

/// Archivo que se baja tal cual, sin torrent.
struct Directa {
    url: String,
    length: Option<u64>,
    es_epub: bool,
}

/// Extensiones que dicen que un `enclosure` es el propio archivo.
const EXTENSIONES_DIRECTAS: [&str; 13] = [
    ".mp3", ".m4a", ".m4b", ".ogg", ".opus", ".flac", ".mp4", ".m4v", ".mkv", ".webm", ".ogv",
    ".epub", ".pdf",
];

/// Ruta de la dirección en minúsculas, sin consulta ni fragmento.
fn ruta_de(url: &str) -> String {
    let sin_ancla = url.split('#').next().unwrap_or_default();
    sin_ancla
        .split('?')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn acaba_en_torrent(url: &str) -> bool {
    ruta_de(url).ends_with(".torrent") || url.to_ascii_lowercase().ends_with(".torrent")
}

/// ¿Es audio, vídeo, EPUB o PDF, según su tipo o su extensión?
fn es_archivo_directo(url: &str, mime: Option<&str>) -> bool {
    let mime = mime.unwrap_or_default().to_ascii_lowercase();
    if mime.contains("bittorrent") || mime.starts_with("image/") {
        return false;
    }
    mime.starts_with("audio/")
        || mime.starts_with("video/")
        || mime == "application/epub+zip"
        || mime == "application/pdf"
        || {
            let ruta = ruta_de(url);
            EXTENSIONES_DIRECTAS.iter().any(|e| ruta.ends_with(e))
        }
}

fn directa_de(url: &str, mime: Option<&str>, length: Option<&str>) -> Option<Directa> {
    SearchHit::es_descarga_directa_valida(url).then(|| Directa {
        url: url.to_owned(),
        length: length.and_then(|l| l.parse().ok()).filter(|&n| n > 0),
        es_epub: mime.is_some_and(|m| m.eq_ignore_ascii_case("application/epub+zip"))
            || ruta_de(url).ends_with(".epub"),
    })
}

/// Se queda el primero, salvo que llegue un EPUB.
fn preferir(actual: &mut Option<Directa>, nueva: Option<Directa>) {
    if let Some(nueva) = nueva
        && actual.as_ref().is_none_or(|a| nueva.es_epub && !a.es_epub)
    {
        *actual = Some(nueva);
    }
}

/// Adquisición OPDS gratuita: ni compra, ni préstamo, ni suscripción, ni muestra.
fn es_adquisicion_libre(rel: &str) -> bool {
    matches!(
        rel.to_ascii_lowercase().as_str(),
        "http://opds-spec.org/acquisition" | "http://opds-spec.org/acquisition/open-access"
    )
}

fn guardar_enclosure(item: &mut Item, url: &str, mime: Option<&str>, length: Option<&str>) {
    if url.to_ascii_lowercase().starts_with("magnet:") {
        if item.magnet.is_none() {
            item.magnet = Some(url.to_owned());
        }
        return;
    }
    if !acaba_en_torrent(url) {
        if es_archivo_directo(url, mime) {
            preferir(&mut item.directa, directa_de(url, mime, length));
            return;
        }
        if mime.is_some_and(|m| m.to_ascii_lowercase().starts_with("image/")) {
            return;
        }
    }
    if item.torrent_url.is_none() && es_url_http(url) {
        item.torrent_url = Some(url.to_owned());
    }
    if let Some(longitud) = length
        && let Ok(n) = longitud.parse::<u64>()
        && n > 0
    {
        item.size = item.size.or(Some(n));
    }
}

/// Atributos de un `item`/`entry` y de sus elementos (href de Atom, attrs Torznab, enclosure).
fn elemento(
    nombre: &str,
    a: &[(String, String)],
    stack: &[String],
    item: &mut Option<(usize, Item)>,
) {
    if nombre == "item" || nombre == "entry" {
        *item = Some((stack.len(), Item::default()));
        return;
    }
    let Some((profundidad, item)) = item.as_mut() else {
        return;
    };
    let directo = stack.len() == *profundidad + 1;
    match nombre {
        "link" if directo => {
            let Some(href) = attr(a, "href") else {
                return;
            };
            let rel = attr(a, "rel").unwrap_or("alternate");
            let mime = attr(a, "type");
            let torrent = mime.is_some_and(|t| t.to_ascii_lowercase().contains("bittorrent"))
                || acaba_en_torrent(href);
            let enclosure = rel.eq_ignore_ascii_case("enclosure") || torrent;
            let anterior = item.adquisicion.take();
            preferir(&mut item.directa, anterior);
            if enclosure {
                guardar_enclosure(item, href, mime, attr(a, "length"));
            } else if es_adquisicion_libre(rel) {
                // Una página o un catálogo intermedio no son el archivo.
                let es_pagina = mime.is_some_and(|t| {
                    let t = t.to_ascii_lowercase();
                    t.contains("html") || t.contains("atom+xml")
                });
                if !es_pagina {
                    item.adquisicion = directa_de(href, mime, attr(a, "length"));
                }
            } else if rel.eq_ignore_ascii_case("alternate") && item.alternate.is_none() {
                item.alternate = Some(href.to_owned());
            } else if rel.eq_ignore_ascii_case("subsection") && item.seccion.is_none() {
                item.seccion = Some(href.to_owned());
            }
        }
        // `<opds:price>` dentro del enlace: es de pago.
        "price" if stack.last().is_some_and(|padre| padre == "link") => item.adquisicion = None,
        "attr" => {
            let (Some(clave), Some(valor)) = (attr(a, "name"), attr(a, "value")) else {
                return;
            };
            match clave.to_ascii_lowercase().as_str() {
                "magneturl" => item.magnet = Some(valor.to_owned()),
                "infohash" => item.infohash = InfoHash::parse(valor).or(item.infohash),
                "category" => item.categories.push(valor.to_owned()),
                "size" => item.size = valor.parse::<u64>().ok().or(item.size),
                "seeders" => item.seeders = valor.parse::<u64>().ok(),
                "leechers" => item.leechers = valor.parse::<u64>().ok(),
                "peers" => item.peers = valor.parse::<u64>().ok(),
                "grabs" => item.grabs = valor.parse::<u64>().ok(),
                "files" => item.file_count = valor.parse::<u64>().ok(),
                _ => {}
            }
        }
        "enclosure" => {
            if let Some(url) = attr(a, "url") {
                guardar_enclosure(item, url, attr(a, "type"), attr(a, "length"));
            } else if let Some(longitud) = attr(a, "length")
                && let Ok(n) = longitud.parse::<u64>()
                && n > 0
            {
                item.size = item.size.or(Some(n));
            }
        }
        _ => {}
    }
}

/// Texto de un elemento del item (título, enlace, comments, fecha, magnet en description…).
fn texto_de(
    nombre: &str,
    valor: String,
    stack: &[String],
    item: &mut Option<(usize, Item)>,
    hits: &mut Vec<SearchHit>,
) {
    if nombre == "item" || nombre == "entry" {
        if let Some((_, item)) = item.take() {
            hits.push(hit_de(item));
        }
        return;
    }
    let Some((profundidad, item)) = item.as_mut() else {
        return;
    };
    if stack.len() != *profundidad + 1 || valor.is_empty() {
        return;
    }
    match nombre {
        "title" => item.title = valor,
        "link" => {
            if valor.to_ascii_lowercase().starts_with("magnet:") {
                if item.magnet.is_none() {
                    item.magnet = Some(valor);
                }
            } else {
                item.link = Some(valor);
            }
        }
        // «slash:comments» es cuántos hay, y no dónde están.
        "comments" if es_url_http(&valor) => item.comments = Some(valor),
        "pubdate" | "published" | "date" | "updated" => item.added = fecha(&valor),
        "size" | "contentlength" => item.size = tamaño(&valor).or(item.size),
        "magneturi" => item.magnet = Some(valor),
        "infohash" => item.infohash = InfoHash::parse(&valor).or(item.infohash),
        "seeders" | "seeds" => item.seeders = valor.parse::<u64>().ok(),
        "leechers" => item.leechers = valor.parse::<u64>().ok(),
        "peers" => item.peers = valor.parse::<u64>().ok(),
        "grabs" => item.grabs = valor.parse::<u64>().ok(),
        "files" => item.file_count = valor.parse::<u64>().ok(),
        "category" => item.categories.push(valor),
        "description" | "encoded" | "content" | "summary" => {
            if item.magnet.is_none()
                && let Some(magnet) = magnet_en_texto(&valor)
            {
                item.magnet = Some(magnet);
            }
        }
        _ => {}
    }
}

/// Item crudo → [`SearchHit`] normalizado.
fn hit_de(item: Item) -> SearchHit {
    let parsed = item.magnet.as_deref().and_then(parse_magnet);
    let codigos: Vec<u32> = item
        .categories
        .iter()
        .filter_map(|c| c.parse::<u32>().ok())
        .collect();
    let (category, elegido) = Category::from_torznab_codes(&codigos);
    let category_code = elegido
        .map(|c| c.to_string())
        .or_else(|| item.categories.first().cloned());
    // Por especificación Torznab, `peers` incluye a los que siembran:
    // leechers = peers - seeders cuando no llega el atributo `leechers` explícito.
    let leechers = item.leechers.or_else(|| {
        item.peers.map(|peers| match item.seeders {
            Some(seeders) => peers.saturating_sub(seeders),
            None => peers,
        })
    });
    let infohash = item
        .infohash
        .or_else(|| parsed.as_ref().and_then(|m| m.infohash));
    let quality = Some(parse_quality(&item.title));
    let idioma = crate::idioma::detectar(&item.title);
    let torrent_url = item.torrent_url.or_else(|| {
        [&item.link, &item.alternate]
            .into_iter()
            .flatten()
            .find(|u| es_url_http(u) && acaba_en_torrent(u))
            .cloned()
    });
    // El torrent no es una página que enseñar.
    let source_url = [item.comments, item.link, item.alternate, item.seccion]
        .into_iter()
        .flatten()
        .find(|u| !acaba_en_torrent(u));
    let mut directa = item.directa;
    preferir(&mut directa, item.adquisicion);
    // Si hay torrent o magnet, por ahí se baja.
    let directa = directa.filter(|_| torrent_url.is_none() && item.magnet.is_none());
    let size_directa = directa.as_ref().and_then(|d| d.length);
    SearchHit {
        title: item.title,
        source: SourceKind::Torznab,
        category,
        category_code,
        infohash,
        magnet: item.magnet,
        torrent_url,
        descarga_directa: directa.map(|d| d.url),
        idioma,
        size: item
            .size
            .or(size_directa)
            .or_else(|| parsed.as_ref().and_then(|m| m.size)),
        trackers: parsed.map(|m| m.trackers).unwrap_or_default(),
        seeders: item.seeders,
        leechers,
        file_count: item.file_count,
        grabs: item.grabs,
        added: item.added,
        imdb_id: None,
        sha256s: vec![],
        quality,
        source_url,
        private: false,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::Category;
    use crate::health::HealthBoard;
    use crate::net::transport::{HttpTransport, Request, Response, TransportError};
    use crate::net::{
        Cache, DohResolver, PacerConfig, RetryPolicy, Singleflight, SnapshotStore, SourceClient,
    };
    use crate::source::SourceKind;
    use async_trait::async_trait;
    use std::sync::{Arc, Mutex};

    const CAPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<caps>
  <server title="Jackett" version="0.22"/>
  <limits default="50" max="100"/>
  <searching>
    <search available="yes" supportedParams="q"/>
    <tv-search available="yes" supportedParams="q,season,ep"/>
    <movie-search available="no" supportedParams="q,imdbid"/>
  </searching>
  <categories>
    <category id="2000" name="Movies">
      <subcat id="2040" name="Movies/HD"/>
    </category>
    <category id="5000" name="TV">
      <subcat id="5070" name="TV/Anime"/>
    </category>
    <category id="8000" name="Models"/>
  </categories>
</caps>"#;

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Indexador</title>
    <item>
      <title>The Witch 2015 1080p BluRay</title>
      <link>https://index.example/details/1</link>
      <comments>https://index.example/comments/1</comments>
      <pubDate>Tue, 12 Mar 2024 10:30:00 +0000</pubDate>
      <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&amp;dn=Sintel&amp;tr=udp%3A%2F%2Ftracker.example%3A1%2Fannounce"/>
      <torznab:attr name="seeders" value="120"/>
      <torznab:attr name="peers" value="155"/>
      <torznab:attr name="grabs" value="430"/>
      <torznab:attr name="files" value="3"/>
      <torznab:attr name="category" value="2000"/>
      <torznab:attr name="category" value="2040"/>
      <enclosure url="https://index.example/download/1.torrent" length="25123456789" type="application/x-bittorrent"/>
    </item>
  </channel>
</rss>"#;

    const RSS_SOLO_TORRENT_Y_INFOHASH: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Privado</title>
    <item>
      <title>Frieren S01E01 1080p</title>
      <pubDate>Tue, 12 Mar 2024 10:30:00 +0000</pubDate>
      <torznab:attr name="infohash" value="536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c"/>
      <torznab:attr name="category" value="5000"/>
      <torznab:attr name="category" value="5070"/>
      <torznab:attr name="seeders" value="10"/>
      <torznab:attr name="leechers" value="4"/>
      <torznab:attr name="peers" value="99"/>
      <enclosure url="https://index.example/download/2.torrent" length="987654321" type="application/x-bittorrent"/>
    </item>
  </channel>
</rss>"#;

    const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <title>feed</title>
  <entry>
    <title>Qwen 2.5 32B GGUF</title>
    <updated>2024-03-12T10:30:00Z</updated>
    <link href="https://index.example/entry/2" rel="alternate"/>
    <link href="https://index.example/dl/2.torrent" rel="enclosure" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="8000"/>
    <torznab:attr name="category" value="8020"/>
    <torznab:attr name="size" value="1288490188"/>
  </entry>
</feed>"#;

    #[test]
    fn url_busqueda_codifica_clave_y_pagina() {
        let config = TorznabConfig::nueva(
            "jackett",
            "Jackett",
            "http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/api",
            "clave+con&simbolo=1",
        );
        assert_eq!(
            url_caps(&config),
            "http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/api?t=caps"
        );
        assert_eq!(
            url_busqueda_con_caps(
                &config,
                "the witch",
                Some(Category::Games),
                None,
                Some(50),
                Some(100)
            ),
            "http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/api?t=search&q=the%20witch&cat=1000,4050&limit=50&offset=100&apikey=clave%2Bcon%26simbolo%3D1"
        );
        // Sin clave ni categoría.
        let sin_clave =
            TorznabConfig::nueva("prowlarr", "Prowlarr", "http://127.0.0.1:9696/1/", "");
        assert_eq!(
            url_busqueda_con_caps(&sin_clave, "flux", None, None, None, None),
            "http://127.0.0.1:9696/1/api?t=search&q=flux"
        );
    }

    #[test]
    fn parse_caps_extrae_nombre_limites_y_categorias() {
        let caps = parse_caps(CAPS).expect("caps");
        assert_eq!(caps.nombre, "Jackett");
        assert_eq!(caps.version.as_deref(), Some("0.22"));
        assert_eq!(caps.limit_default, Some(50));
        assert_eq!(caps.limit_max, Some(100));
        assert_eq!(caps.busquedas, vec!["search", "tv-search"]);
        assert_eq!(caps.categorias.len(), 5);
        assert_eq!(caps.categorias[3].id, 5070);
        assert_eq!(caps.categorias[3].categoria, Category::Anime);
        assert_eq!(caps.categorias[4].id, 8000);
        assert_eq!(caps.categorias[4].categoria, Category::Modelos);

        let err = parse_caps(r#"<error code="100" description="Invalid API Key"/>"#)
            .expect_err("error 100");
        assert!(err.contains("Su clave no vale"), "{err}");
    }

    #[test]
    fn parse_feed_rss_peers_grabs_files_y_enclosure() {
        let hits = parse_feed(RSS).expect("parse_feed");
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!(h.source, SourceKind::Torznab);
        assert_eq!(h.category, Category::Movies);
        assert_eq!(h.category_code.as_deref(), Some("2040"), "más específica");
        assert_eq!(h.seeders, Some(120));
        assert_eq!(h.leechers, Some(35), "leechers = peers(155) - seeders(120)");
        assert_eq!(h.grabs, Some(430));
        assert_eq!(h.file_count, Some(3));
        assert_eq!(
            h.torrent_url.as_deref(),
            Some("https://index.example/download/1.torrent")
        );
        assert_eq!(h.size, Some(25123456789));
        assert_eq!(h.added, Some(1710239400));
    }

    #[test]
    fn parse_feed_infohash_leechers_explicito_y_categoria_especifica() {
        let hits = parse_feed(RSS_SOLO_TORRENT_Y_INFOHASH).expect("solo torrent");
        let h = &hits[0];
        assert_eq!(h.category, Category::Anime);
        assert_eq!(h.category_code.as_deref(), Some("5070"));
        assert_eq!(
            h.infohash.unwrap().to_hex(),
            "536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c"
        );
        assert_eq!(h.magnet, None);
        assert_eq!(
            h.torrent_url.as_deref(),
            Some("https://index.example/download/2.torrent")
        );
        assert_eq!(h.leechers, Some(4), "leechers explícito prevalece");
    }

    #[test]
    fn parse_feed_atom_modelos_openface_y_desconocido_es_otros() {
        let hits = parse_feed(ATOM).expect("atom");
        assert_eq!(hits[0].category, Category::Modelos);
        assert_eq!(hits[0].category_code.as_deref(), Some("8020"));
        assert_eq!(
            hits[0].torrent_url.as_deref(),
            Some("https://index.example/dl/2.torrent")
        );

        let desc = r#"<rss><channel><item><title>Sin cat</title></item></channel></rss>"#;
        let hits = parse_feed(desc).expect("sin cat");
        assert_eq!(hits[0].category, Category::Otros);
    }

    #[test]
    fn parse_feed_errores_traducidos() {
        let err = parse_feed(
            r#"<?xml version="1.0"?><error code="9100" description="No such feature"/>"#,
        )
        .expect_err("9100");
        assert!(err.contains("no sabe hacer eso"), "{err}");
        let err2 = parse_feed(r#"<error code="100" description="Bad key"/>"#).expect_err("100");
        assert!(err2.contains("Su clave no vale"), "{err2}");
        assert!(parse_feed("<html><body>hola</body></html>").is_err());
    }

    struct StubTransporte {
        status: u16,
        cuerpo: String,
        fallo: Option<TransportError>,
        urls: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl HttpTransport for StubTransporte {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            self.urls.lock().expect("lock").push(request.url.clone());
            if let Some(err) = &self.fallo {
                return Err(err.clone());
            }
            Ok(Response {
                status: self.status,
                headers: vec![],
                body: self.cuerpo.clone().into_bytes(),
            })
        }
    }

    fn cliente_stub(
        status: u16,
        cuerpo: &str,
        fallo: Option<TransportError>,
        urls: Arc<Mutex<Vec<String>>>,
    ) -> SourceClient {
        cliente_stub_en(status, cuerpo, fallo, urls, "http://127.0.0.1:9696")
    }

    fn cliente_stub_en(
        status: u16,
        cuerpo: &str,
        fallo: Option<TransportError>,
        urls: Arc<Mutex<Vec<String>>>,
        casa: &str,
    ) -> SourceClient {
        SourceClient::new(crate::net::client::SourceClientConfig {
            kind: SourceKind::Torznab,
            transport: Arc::new(StubTransporte {
                status,
                cuerpo: cuerpo.to_owned(),
                fallo,
                urls,
            }),
            chain: vec![casa.to_owned()],
            ua: "undaload-test".to_owned(),
            policy: RetryPolicy::one_shot(),
            pacer: PacerConfig {
                concurrency: 2,
                interval: std::time::Duration::ZERO,
            },
            cache: Arc::new(Cache::new()),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: Arc::new(SnapshotStore::new()),
            jitter_seed: 1,
        })
    }

    #[tokio::test]
    async fn comprobar_y_buscar_sin_filtrar_clave_en_errores() {
        let urls = Arc::new(Mutex::new(Vec::new()));
        let cliente = cliente_stub(200, CAPS, None, urls.clone());
        let config = TorznabConfig::nueva(
            "j1",
            "Jackett",
            "http://127.0.0.1:9696/1/",
            "MI_CLAVE_SECRETA+1",
        );
        let caps = comprobar(&cliente, &config).await.expect("comprobar");
        assert_eq!(caps.nombre, "Jackett");
        assert!(!urls.lock().expect("lock")[0].contains("apikey"));

        let err_cliente = cliente_stub(
            0,
            "",
            Some(TransportError::Connect {
                url: "http://127.0.0.1:9696/1/api?apikey=MI_CLAVE_SECRETA%2B1".to_owned(),
                message: "fallo con MI_CLAVE_SECRETA+1".to_owned(),
            }),
            Arc::new(Mutex::new(Vec::new())),
        );
        let peliculas = Some(Category::Movies);
        let err = buscar_paginado(&err_cliente, &config, "witch", peliculas, None, None)
            .await
            .expect_err("error con clave");
        assert!(
            !err.contains("MI_CLAVE_SECRETA"),
            "la clave no debe filtrarse: {err}"
        );
    }

    #[test]
    fn url_elige_tvsearch_movie_o_search_segun_caps() {
        let caps = parse_caps(CAPS).expect("caps");
        assert!(caps.soporta_tvsearch());
        assert!(!caps.soporta_movie());
        let config = TorznabConfig::nueva("j1", "Jackett", "http://127.0.0.1:9117/api", "k");
        let tv = url_busqueda_con_caps(
            &config,
            "the last of us s02e05",
            Some(Category::Tv),
            Some(&caps),
            None,
            None,
        );
        assert_eq!(
            tv,
            "http://127.0.0.1:9117/api?t=tvsearch&q=the%20last%20of%20us&season=2&ep=5&cat=5000&apikey=k"
        );
        let tv2 = url_busqueda_con_caps(
            &config,
            "the last of us 2x05",
            Some(Category::Tv),
            Some(&caps),
            None,
            None,
        );
        assert_eq!(tv2, tv);
        let tv_temp = url_busqueda_con_caps(
            &config,
            "the last of us s02",
            Some(Category::Tv),
            Some(&caps),
            None,
            None,
        );
        assert_eq!(
            tv_temp,
            "http://127.0.0.1:9117/api?t=tvsearch&q=the%20last%20of%20us&season=2&cat=5000&apikey=k"
        );
        let peli_fallback = url_busqueda_con_caps(
            &config,
            "matrix 1999",
            Some(Category::Movies),
            Some(&caps),
            None,
            None,
        );
        assert!(peli_fallback.contains("?t=search&q=matrix%201999"));
        let mut caps_peli = caps.clone();
        caps_peli.busquedas.push("movie-search".to_owned());
        let peli = url_busqueda_con_caps(
            &config,
            "matrix 1999",
            Some(Category::Movies),
            Some(&caps_peli),
            None,
            None,
        );
        assert_eq!(
            peli,
            "http://127.0.0.1:9117/api?t=movie&q=matrix%201999&cat=2000&apikey=k"
        );
    }

    #[test]
    fn un_enlace_que_acaba_en_torrent_es_un_torrent() {
        let rss = r#"<rss><channel>
          <item><title>Por enlace</title><link>https://a.example/dl/uno.torrent?k=1</link></item>
          <item><title>Por enclosure</title><link>https://a.example/pagina</link>
            <enclosure url="https://a.example/dos.TORRENT" type="video/mp4" length="7"/></item>
        </channel></rss>"#;
        let hits = parse_feed(rss).expect("rss");
        assert_eq!(
            hits[0].torrent_url.as_deref(),
            Some("https://a.example/dl/uno.torrent?k=1")
        );
        assert_eq!(hits[0].source_url, None, "el torrent no es una página");
        assert_eq!(
            hits[1].torrent_url.as_deref(),
            Some("https://a.example/dos.TORRENT")
        );
        assert_eq!(hits[1].descarga_directa, None);
        assert_eq!(
            hits[1].source_url.as_deref(),
            Some("https://a.example/pagina")
        );

        let atom = r#"<feed><entry><title>Atom</title>
            <link href="https://a.example/tres.torrent"/></entry></feed>"#;
        let hits = parse_feed(atom).expect("atom");
        assert_eq!(
            hits[0].torrent_url.as_deref(),
            Some("https://a.example/tres.torrent")
        );
    }

    #[test]
    fn un_enclosure_https_de_audio_video_o_libro_se_baja_directo() {
        let casos = [
            ("https://a.example/e1.mp3", "audio/mpeg"),
            ("https://a.example/v.bin", "video/mp4"),
            ("https://a.example/libro", "application/epub+zip"),
            ("https://a.example/doc.pdf", "application/octet-stream"),
        ];
        for (url, tipo) in casos {
            let rss = format!(
                r#"<rss><channel><item><title>T</title><enclosure url="{url}" type="{tipo}" length="42"/></item></channel></rss>"#
            );
            let hit = parse_feed(&rss).expect("rss").remove(0);
            assert_eq!(hit.descarga_directa.as_deref(), Some(url), "{tipo}");
            assert_eq!(hit.torrent_url, None, "{tipo}");
            assert_eq!(hit.size, Some(42), "{tipo}");
        }
        for (url, tipo) in [
            ("http://a.example/e1.mp3", "audio/mpeg"),
            ("https://a.example/foto.jpg", "image/jpeg"),
        ] {
            let rss = format!(
                r#"<rss><channel><item><title>T</title><enclosure url="{url}" type="{tipo}"/></item></channel></rss>"#
            );
            let hit = parse_feed(&rss).expect("rss").remove(0);
            assert_eq!(hit.descarga_directa, None, "{url}");
            assert_eq!(hit.torrent_url, None, "{url}");
        }
        // Con magnet, se baja por el magnet.
        let rss = r#"<rss><channel><item><title>T</title>
            <link>magnet:?xt=urn:btih:536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c</link>
            <enclosure url="https://a.example/e1.mp3" type="audio/mpeg"/></item></channel></rss>"#;
        assert_eq!(parse_feed(rss).expect("rss")[0].descarga_directa, None);
    }

    #[test]
    fn opds_solo_las_adquisiciones_gratis() {
        let feed = |enlaces: &str| {
            let xml = format!(
                r#"<feed xmlns:opds="http://opds-spec.org/2010/catalog"><entry><title>Libro</title>{enlaces}</entry></feed>"#
            );
            parse_feed(&xml).expect("opds").remove(0)
        };
        let libre = "http://opds-spec.org/acquisition/open-access";
        let normal = "http://opds-spec.org/acquisition";
        let hit = feed(&format!(
            r#"<link rel="{libre}" type="application/x-mobipocket-ebook" href="https://a.example/l.mobi"/>
               <link rel="{libre}" type="application/epub+zip" href="https://a.example/l.epub"/>"#
        ));
        assert_eq!(
            hit.descarga_directa.as_deref(),
            Some("https://a.example/l.epub"),
            "se prefiere el EPUB"
        );
        let hit = feed(&format!(
            r#"<link rel="{normal}" type="application/epub+zip" href="https://a.example/gratis.epub"></link>"#
        ));
        assert_eq!(
            hit.descarga_directa.as_deref(),
            Some("https://a.example/gratis.epub")
        );
        for enlaces in [
            format!(
                r#"<link rel="{normal}" type="application/epub+zip" href="https://a.example/pago.epub"><opds:price currencycode="EUR">5</opds:price></link>"#
            ),
            format!(
                r#"<link rel="{normal}/buy" type="application/epub+zip" href="https://a.example/c.epub"/>"#
            ),
            format!(
                r#"<link rel="{normal}/borrow" type="application/epub+zip" href="https://a.example/p.epub"/>"#
            ),
            format!(
                r#"<link rel="{normal}/sample" type="application/epub+zip" href="https://a.example/m.epub"/>"#
            ),
            format!(r#"<link rel="{normal}" type="text/html" href="https://a.example/ficha"/>"#),
        ] {
            let hit = feed(&enlaces);
            assert_eq!(hit.descarga_directa, None, "{enlaces}");
            assert_eq!(hit.torrent_url, None, "{enlaces}");
        }
    }
}

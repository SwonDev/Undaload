//! Lo que alguien puede pegar, arrastrar o abrir para descargar.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use undaload_engines::credenciales::sin_credenciales;
use undaload_engines::directa::id_con_huella;
use undaload_engines::engine::magnet_infohash;
use undaload_engines::video::{Calidad, Manifiesto, id_para};
use undaload_sources::magnet::{con_su_interrogacion, decodificar};
use zeroize::Zeroize;

/// Enlaces que se añaden de una vez como mucho.
pub const MAX_ENLACES: usize = 100;

/// Largo máximo razonable de un enlace; más es basura pegada por error.
const MAXIMO: usize = 32 * 1024;
const MAX_CLAVES_MEGA_EN_MEMORIA: usize = 100;

/// Clave que vive solo en memoria y se borra al salir del mapa.
struct ClaveVolatil(Vec<u8>);

impl Drop for ClaveVolatil {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

struct ClaveGuardada {
    valor: ClaveVolatil,
    vence: Instant,
}

/// Dirección temporal con la clave: se borra al salir de la consulta de MEGA.
pub(crate) struct UrlVolatil(String);

impl UrlVolatil {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for UrlVolatil {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

fn claves_mega() -> &'static Mutex<HashMap<String, ClaveGuardada>> {
    static CLAVES: OnceLock<Mutex<HashMap<String, ClaveGuardada>>> = OnceLock::new();
    CLAVES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Quita la clave del texto antes de que entre en el estado de la app; la conserva en memoria para
/// que el motor directo pueda descifrar el archivo. Al abrir la página del alojamiento se elimina.
fn url_mega_sin_clave(texto: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(texto.trim()).ok()?;
    let host_original = url.host_str()?;
    let host = host_original.strip_prefix("www.").unwrap_or(host_original);
    if !matches!(host, "mega.nz" | "mega.co.nz") {
        return None;
    }
    let partes: Vec<String> = url
        .path_segments()?
        .filter(|parte| !parte.is_empty())
        .map(str::to_owned)
        .collect();
    let mut clave = url.fragment().map(str::to_owned);
    let (tipo, id) = match (partes.first(), partes.get(1)) {
        (Some(tipo), Some(id))
            if matches!(tipo.as_str(), "file" | "folder" | "embed") && mega_id_valido(id) =>
        {
            (tipo.clone(), id.clone())
        }
        (None, None) => {
            let fragmento = clave.take()?;
            let (tipo, resto) = match fragmento.strip_prefix("F!") {
                Some(resto) => ("folder", resto),
                None => ("file", fragmento.strip_prefix('!')?),
            };
            let (id, llave) = resto.split_once('!')?;
            if !mega_id_valido(id) || llave.is_empty() {
                return None;
            }
            clave = Some(llave.to_owned());
            (tipo.to_owned(), id.to_owned())
        }
        // No se sabe qué es, pero lo de detrás de la almohadilla puede ser una clave.
        _ => {
            url.set_fragment(None);
            return Some(url.into());
        }
    };
    url.set_fragment(None);
    if partes.is_empty() {
        let mut segmentos = url.path_segments_mut().ok()?;
        segmentos.clear().push(&tipo).push(&id);
    }
    let segura: String = url.into();
    if let Some(clave) = clave.filter(|k| !k.is_empty() && k.len() <= 2048)
        && let Ok(mut guardia) = claves_mega().lock()
    {
        let ahora = Instant::now();
        guardia.retain(|_, guardada| guardada.vence > ahora);
        if guardia.len() >= MAX_CLAVES_MEGA_EN_MEMORIA
            && !guardia.contains_key(&segura)
            && let Some(vieja) = guardia.keys().next().cloned()
        {
            guardia.remove(&vieja);
        }
        guardia.insert(
            segura.clone(),
            ClaveGuardada {
                valor: ClaveVolatil(clave.into_bytes()),
                vence: ahora + Duration::from_secs(10 * 60),
            },
        );
    }
    Some(segura)
}

fn mega_id_valido(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// URL que se puede guardar en la lista sin la clave de MEGA.
pub(crate) fn url_para_web(url: &str) -> String {
    if let Ok(mut guardia) = claves_mega().lock() {
        guardia.remove(url);
    }
    url.to_owned()
}

/// Recupera por un instante la clave solo para pasársela al motor directo.
pub(crate) fn url_para_motor(url: &str) -> UrlVolatil {
    let segura = || UrlVolatil(url.to_owned());
    let Ok(mut guardia) = claves_mega().lock() else {
        return segura();
    };
    if guardia
        .get(url)
        .is_some_and(|guardada| guardada.vence <= Instant::now())
    {
        guardia.remove(url);
        return segura();
    }
    let Some(guardada) = guardia.get(url) else {
        return segura();
    };
    let mut bytes =
        zeroize::Zeroizing::new(Vec::with_capacity(url.len() + guardada.valor.0.len() + 1));
    bytes.extend_from_slice(url.as_bytes());
    bytes.push(b'#');
    bytes.extend_from_slice(&guardada.valor.0);
    let texto = std::str::from_utf8(&bytes)
        .map(str::to_owned)
        .unwrap_or_else(|_| url.to_owned());
    UrlVolatil(texto)
}

/// Conserva el texto pegado, pero elimina los fragmentos secretos de los enlaces MEGA.
pub(crate) fn sin_claves_mega(texto: &str) -> String {
    // Los espacios y los saltos se quedan: una ruta de este Mac ocupa su renglón entero.
    texto
        // Cada trozo lleva detrás su espacio o su salto de línea, que se quedan.
        .split_inclusive(char::is_whitespace)
        .map(|trozo| {
            let enlace = pelado(trozo.trim_end());
            match url_mega_sin_clave(enlace) {
                Some(seguro) => trozo.replacen(enlace, &seguro, 1),
                None => sin_lo_de_detras(trozo),
            }
        })
        .collect()
}

/// Un enlace de MEGA mal escrito o sin `https://` no se puede bajar, pero su clave sigue siendo una clave.
fn sin_lo_de_detras(trozo: &str) -> String {
    let llano = trozo.to_ascii_lowercase();
    let de_mega = ["mega.nz/", "mega.co.nz/"]
        .iter()
        .any(|m| llano.contains(m));
    match trozo.split_once('#') {
        Some((antes, _)) if de_mega => format!("{antes}{}", &trozo[trozo.trim_end().len()..]),
        _ => trozo.to_owned(),
    }
}

/// Un enlace descargable, ya reconocido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enlace {
    /// Magnet de BitTorrent.
    Magnet(String),
    /// Enlace de eD2k.
    Ed2k(String),
    /// Dirección de un archivo `.torrent`.
    Torrent(String),
    /// Ruta de un `.torrent` que ya está en este Mac.
    Archivo(String),
    /// Cualquier otra dirección: un vídeo, un archivo alojado… Hay que mirar qué es.
    Pagina(String),
}

/// Un enlace con rango que se ha desplegado, para decir cuántos salían.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangoVisto {
    pub plantilla: String,
    /// Cuántos enlaces salen en total, saturando si es enorme.
    pub salen: usize,
    /// Cuántos se llegaron a generar (como mucho `MAX_ENLACES`).
    pub caben: usize,
}

/// Lo que hay en un texto pegado, tal como está: también lo que se repite y lo que no vale.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hallado {
    /// Los que se pueden bajar, en su orden y tantas veces como salen.
    pub enlaces: Vec<Enlace>,
    /// Lo que empieza como un enlace y está cortado o mal escrito.
    pub cortados: Vec<String>,
    /// La huella que acompaña a cada dirección, si la lleva al lado.
    pub huellas: Vec<(String, String)>,
    /// Rangos encontrados (`[01-20]`, `[a-f]`) y cuántos enlaces generan.
    pub rangos: Vec<RangoVisto>,
}

/// Con qué empieza un enlace, esté donde esté dentro de lo pegado.
const PRINCIPIOS: [&str; 9] = [
    "magnet:?",
    "magnet:%3f",
    "ed2k://",
    "https://",
    "http://",
    "ftps://",
    "sftp://",
    "ftp://",
    "rtsp://",
];

fn empieza_un_enlace(trozo: &str) -> bool {
    PRINCIPIOS.iter().any(|con| {
        let principio = trozo.get(..con.len());
        principio.is_some_and(|p| p.eq_ignore_ascii_case(con))
    })
}

/// Un trozo de texto sin lo que lo rodea: «(https://a.example/x).» es «https://a.example/x».
fn pelado(trozo: &str) -> &str {
    let minusculas = trozo.to_ascii_lowercase();
    let desde = PRINCIPIOS.iter().filter_map(|p| minusculas.find(p)).min();
    let mut dentro = &trozo[desde.unwrap_or(0)..];
    if desde.is_none() {
        return dentro.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/');
    }
    while let Some(ultima) = dentro.chars().next_back() {
        // Una dirección puede acabar en paréntesis si antes lo ha abierto.
        let suelta = match ultima {
            ')' => dentro.matches('(').count() < dentro.matches(')').count(),
            ']' => dentro.matches('[').count() < dentro.matches(']').count(),
            ',' | ';' | '.' | '!' | '?' | '"' | '\'' | '»' | '>' | '”' | '’' => true,
            _ => false,
        };
        if !suelta {
            break;
        }
        dentro = &dentro[..dentro.len() - ultima.len_utf8()];
    }
    dentro
}

/// ¿Es una huella? MD5, SHA-1, SHA-256 o SHA-512, sola o con su nombre delante: «sha256:3b1f…».
fn huella(trozo: &str) -> Option<String> {
    // Un magnet, o una dirección que acaba en una, es otro enlace: no la del anterior.
    if empieza_un_enlace(trozo) {
        return None;
    }
    let suya = trozo.rsplit([':', '=']).next()?;
    let vale =
        matches!(suya.len(), 32 | 40 | 64 | 128) && suya.bytes().all(|b| b.is_ascii_hexdigit());
    vale.then(|| suya.to_ascii_lowercase())
}

impl Hallado {
    /// Lee un texto con enlaces y lo que lleven por medio.
    pub fn en(texto: &str) -> Self {
        let mut hay = Self::default();
        for linea in texto.lines() {
            // Una ruta puede llevar espacios: ocupa la línea entera.
            if let Some(archivo @ Enlace::Archivo(_)) = Enlace::leer(linea) {
                hay.enlaces.push(archivo);
                continue;
            }
            // Un eD2k puede llevar espacios en el nombre: se sacan enteros antes de partir el resto.
            let minusculas = linea.to_ascii_lowercase();
            let mut hecho = 0;
            while let Some(inicio) = minusculas[hecho..].find("ed2k://|file|").map(|i| hecho + i)
                && let Some(largo) = linea[inicio..].find("|/")
            {
                hay.trocear(&linea[hecho..inicio]);
                hecho = inicio + largo + 2;
                hay.apuntar(&linea[inicio..hecho]);
            }
            hay.trocear(&linea[hecho..]);
        }
        hay
    }

    fn trocear(&mut self, texto: &str) {
        for trozo in texto.split_whitespace() {
            self.apuntar(pelado(trozo));
        }
    }

    fn apuntar(&mut self, trozo: &str) {
        // Una huella detrás de una dirección es la suya. Suelta, puede ser un torrent.
        if let Some(huella) = huella(trozo)
            && let Some(Enlace::Pagina(url)) = self.enlaces.last()
            && !self.huellas.iter().any(|(de, _)| de == url)
        {
            self.huellas.push((url.clone(), huella));
            return;
        }
        if let Some(rango) = expandir_rango(trozo, self.enlaces.len()) {
            match rango {
                Expansion::Hecha {
                    enlaces,
                    salen,
                    caben,
                } => {
                    self.rangos.push(RangoVisto {
                        plantilla: trozo.to_owned(),
                        salen,
                        caben,
                    });
                    self.enlaces.extend(enlaces);
                }
                Expansion::Malformada => self.cortados.push(trozo.to_owned()),
            }
            return;
        }
        if let Some(enlace) = Enlace::leer(trozo) {
            self.enlaces.push(enlace);
            return;
        }
        if empieza_un_enlace(trozo) {
            self.cortados.push(trozo.to_owned());
        }
    }
}

impl Enlace {
    /// Reconoce un magnet, un infohash suelto, un eD2k o la dirección de un `.torrent`.
    pub fn leer(texto: &str) -> Option<Self> {
        let original = con_su_interrogacion(texto.trim());
        let limpia = url_mega_sin_clave(&original);
        let texto = limpia.as_deref().unwrap_or(&original);
        if texto.is_empty() || texto.len() > MAXIMO || texto.chars().any(char::is_control) {
            return None;
        }
        // Algunas webs dan los eD2k con el nombre sin codificar.
        let con_espacios;
        let mut texto = texto;
        if texto
            .get(..13)
            .is_some_and(|p| p.eq_ignore_ascii_case("ed2k://|file|"))
            && texto.ends_with("|/")
            && texto.matches("|/").count() == 1
        {
            con_espacios = texto.replace(' ', "%20");
            texto = &con_espacios;
        }
        if texto.starts_with('/') && texto.to_ascii_lowercase().ends_with(".torrent") {
            return Some(Self::Archivo(texto.to_owned()));
        }
        if texto.contains(char::is_whitespace) {
            return None;
        }
        let empieza = |con: &str| {
            texto
                .get(..con.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(con))
        };
        if empieza("magnet:") {
            return magnet_infohash(texto).map(|_| Self::Magnet(texto.to_owned()));
        }
        if empieza("ed2k://|file|") {
            // Nombre, tamaño y huella: cortado a medias no sirve para bajar nada.
            let mut campos = texto.split('|').skip(3);
            let tamano = campos.next()?.parse::<u64>().is_ok();
            let huella = campos.next()?;
            return (tamano && huella.len() == 32 && huella.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| Self::Ed2k(texto.to_owned()));
        }
        if [
            "https://", "http://", "ftp://", "ftps://", "sftp://", "rtsp://",
        ]
        .into_iter()
        .any(empieza)
        {
            let ruta = texto.split(['?', '#']).next()?;
            if ruta.to_ascii_lowercase().ends_with(".torrent") {
                return Some(Self::Torrent(texto.to_owned()));
            }
            // «https://a» a medio escribir no es todavía una dirección.
            let servidor = texto.split("://").nth(1)?.split(['/', '?', '#']).next()?;
            return servidor
                .trim_end_matches('.')
                .contains('.')
                .then(|| Self::Pagina(texto.to_owned()));
        }
        (texto.len() == 40 && texto.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self::Magnet(format!("magnet:?xt=urn:btih:{}", texto.to_lowercase())))
    }

    /// Lo mismo, si lo manda otro: un aparato, un móvil o una web no pueden señalar un archivo de este Mac.
    pub fn de_fuera(texto: &str) -> Option<Self> {
        Self::leer(texto).filter(|e| !matches!(e, Self::Archivo(_)))
    }

    /// Todos los enlaces de un texto, sin repetir: uno por línea, o separados por espacios.
    pub fn varios(texto: &str) -> Vec<Self> {
        let mut enlaces: Vec<Self> = Vec::new();
        for enlace in Hallado::en(texto).enlaces {
            if enlaces.len() == MAX_ENLACES {
                break;
            }
            if !enlaces.contains(&enlace) {
                enlaces.push(enlace);
            }
        }
        enlaces
    }

    /// Lo que ocupa, si el propio enlace lo dice.
    pub fn tamano(&self) -> Option<u64> {
        match self {
            Self::Ed2k(e) => e.split('|').nth(3)?.parse().ok(),
            Self::Magnet(m) => {
                let (_, datos) = m.split_once('?')?;
                let xl = datos.split('&').find_map(|d| d.strip_prefix("xl="))?;
                xl.parse().ok()
            }
            Self::Torrent(_) | Self::Archivo(_) | Self::Pagina(_) => None,
        }
    }

    /// Nombre para enseñar mientras no se sabe otro.
    pub fn nombre(&self) -> String {
        let nombre = match self {
            Self::Magnet(m) => undaload_engines::engine::magnet_nombre(m)
                .map(|n| n.replace('+', " "))
                .or_else(|| magnet_infohash(m).map(|h| tf!("Torrent {}", &h[..8]))),
            Self::Ed2k(e) => e.split('|').nth(2).map(decodificar),
            Self::Torrent(u) => u
                .split(['?', '#'])
                .next()
                .and_then(|r| r.rsplit('/').next())
                .map(|n| decodificar(n.trim_end_matches(".torrent"))),
            Self::Archivo(r) => std::path::Path::new(r)
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned()),
            // Con varias del mismo sitio, solo el final de la dirección las distingue.
            Self::Pagina(u) if Manifiesto::leer(u).is_some_and(|m| m.titulo.is_some()) => {
                Manifiesto::leer(u).and_then(|m| m.titulo)
            }
            Self::Pagina(u) => sin_credenciales(u).split("://").nth(1).map(|r| {
                let r = r.split('#').next().unwrap_or(r).trim_end_matches('/');
                let (servidor, resto) = r.split_once('/').unwrap_or((r, ""));
                let servidor = servidor.trim_start_matches("www.");
                match resto.rsplit('/').next().filter(|f| !f.is_empty()) {
                    Some(fin) => format!("{} · {servidor}", decodificar(fin)),
                    None => servidor.to_owned(),
                }
            }),
        };
        nombre
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| t!("Descarga sin nombre").to_owned())
    }

    /// Identificadores que tendría su descarga, según lo que resulte ser; el mismo vídeo en otra
    /// calidad es otra descarga. De un `.torrent` no se sabe ninguno hasta leerlo.
    pub fn identificadores(&self, calidad: Calidad) -> Vec<String> {
        match self {
            Self::Magnet(m) => magnet_infohash(m).into_iter().collect(),
            Self::Ed2k(e) => e
                .split('|')
                .nth(4)
                .map(str::to_lowercase)
                .into_iter()
                .collect(),
            Self::Torrent(_) | Self::Archivo(_) => Vec::new(),
            Self::Pagina(u) => vec![id_para(u, calidad), id_con_huella(u, None)],
        }
    }

    /// El enlace tal cual.
    pub fn texto(&self) -> &str {
        match self {
            Self::Magnet(t)
            | Self::Ed2k(t)
            | Self::Torrent(t)
            | Self::Archivo(t)
            | Self::Pagina(t) => t,
        }
    }
}

/// Resultado de intentar expandir rangos `[01-20]` o `[a-f]` en un enlace web.
enum Expansion {
    Hecha {
        enlaces: Vec<Enlace>,
        salen: usize,
        caben: usize,
    },
    Malformada,
}

#[derive(Clone, Debug)]
enum Serie {
    Numero {
        desde: u64,
        hasta: u64,
        paso: u64,
        ancho: usize,
    },
    Letra {
        desde: u8,
        hasta: u8,
        paso: u64,
    },
}

impl Serie {
    fn cuantos(&self) -> usize {
        let n = match self {
            Self::Numero {
                desde, hasta, paso, ..
            } => (hasta - desde) / paso + 1,
            Self::Letra {
                desde, hasta, paso, ..
            } => u64::from(hasta - desde) / paso + 1,
        };
        usize::try_from(n).unwrap_or(usize::MAX)
    }

    fn valor(&self, indice: usize) -> String {
        match self {
            Self::Numero {
                desde, paso, ancho, ..
            } => {
                let n = desde.saturating_add((indice as u64).saturating_mul(*paso));
                if *ancho > 0 {
                    format!("{n:0ancho$}")
                } else {
                    n.to_string()
                }
            }
            Self::Letra { desde, paso, .. } => {
                let c = desde.saturating_add((indice as u64).saturating_mul(*paso) as u8);
                char::from(c).to_string()
            }
        }
    }
}

enum ParteRango {
    Vale(Serie),
    Mal,
    Literal,
}

/// Interpreta el interior de `[...]` sin las llaves.
fn leer_serie(dentro: &str) -> ParteRango {
    let (rango, paso) = match dentro.split_once(':') {
        Some((r, p)) => {
            if p.contains(':') {
                return ParteRango::Literal;
            }
            let Ok(paso) = p.parse::<u64>() else {
                return ParteRango::Literal;
            };
            (r, Some(paso))
        }
        None => (dentro, None),
    };
    let Some((izq, der)) = rango.split_once('-') else {
        return ParteRango::Literal;
    };
    if izq.is_empty() || der.is_empty() || der.contains('-') {
        return ParteRango::Literal;
    }
    let son_digitos = |s: &str| s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit());
    if son_digitos(izq) && son_digitos(der) {
        let (Ok(desde), Ok(hasta)) = (izq.parse::<u64>(), der.parse::<u64>()) else {
            return ParteRango::Mal;
        };
        let paso = paso.unwrap_or(1);
        if paso == 0 || desde > hasta {
            return ParteRango::Mal;
        }
        let con_ceros =
            (izq.starts_with('0') && izq.len() > 1) || (der.starts_with('0') && der.len() > 1);
        let ancho = if con_ceros {
            izq.len().max(der.len())
        } else {
            0
        };
        return ParteRango::Vale(Serie::Numero {
            desde,
            hasta,
            paso,
            ancho,
        });
    }
    if izq.len() == 1 && der.len() == 1 {
        let (a, b) = (izq.as_bytes()[0], der.as_bytes()[0]);
        if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() {
            let misma_caja = a.is_ascii_lowercase() == b.is_ascii_lowercase();
            let paso = paso.unwrap_or(1);
            if !misma_caja || paso == 0 || a > b {
                return ParteRango::Mal;
            }
            return ParteRango::Vale(Serie::Letra {
                desde: a,
                hasta: b,
                paso,
            });
        }
    }
    ParteRango::Literal
}

/// Expande rangos `[01-20]` / `[a-f]` (con paso opcional `:2`) solo en rutas/parámetros HTTP(S)/FTP.
fn expandir_rango(trozo: &str, ya_hay: usize) -> Option<Expansion> {
    let web = ["https://", "http://", "ftp://", "ftps://", "sftp://"]
        .into_iter()
        .any(|p| {
            trozo
                .get(..p.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(p))
        });
    if !web || trozo.len() > MAXIMO || trozo.chars().any(char::is_control) {
        return None;
    }
    if trozo.contains(char::is_whitespace) {
        return None;
    }
    // Solo se miran corchetes después de la autoridad, para no tocar direcciones IPv6 como `[::1]`.
    let tras_esquema = trozo.find("://")? + 3;
    let inicio_ruta = trozo[tras_esquema..]
        .find(['/', '?', '#'])
        .map(|i| tras_esquema + i)?;
    let mut huecos: Vec<(usize, usize, Serie)> = Vec::new();
    let mut cursor = inicio_ruta;
    while let Some(rel_abre) = trozo[cursor..].find('[') {
        let abre = cursor + rel_abre;
        let Some(rel_cierra) = trozo[abre + 1..].find(']') else {
            break;
        };
        let cierra = abre + 1 + rel_cierra;
        match leer_serie(&trozo[abre + 1..cierra]) {
            ParteRango::Vale(serie) => huecos.push((abre, cierra + 1, serie)),
            ParteRango::Mal => return Some(Expansion::Malformada),
            ParteRango::Literal => {}
        }
        cursor = cierra + 1;
    }
    if huecos.is_empty() {
        return None;
    }
    let salen = huecos
        .iter()
        .fold(1_usize, |acc, (_, _, s)| acc.saturating_mul(s.cuantos()));
    // Tope de seguridad si se pegan muchos rangos seguidos en un mismo texto.
    let presupuesto = (MAX_ENLACES * 4).saturating_sub(ya_hay).min(MAX_ENLACES);
    let generar = salen.min(presupuesto);
    let construir = |mut n: usize| {
        let mut indices = vec![0_usize; huecos.len()];
        for (i, (_, _, serie)) in huecos.iter().enumerate().rev() {
            let c = serie.cuantos();
            indices[i] = n % c;
            n /= c;
        }
        let mut url = String::with_capacity(trozo.len());
        let mut pos = 0;
        for ((abre, cierra, serie), idx) in huecos.iter().zip(indices) {
            url.push_str(&trozo[pos..*abre]);
            url.push_str(&serie.valor(idx));
            pos = *cierra;
        }
        url.push_str(&trozo[pos..]);
        url
    };
    if Enlace::leer(&construir(0)).is_none() {
        return Some(Expansion::Malformada);
    }
    let mut enlaces = Vec::with_capacity(generar);
    for n in 0..generar {
        if let Some(e) = Enlace::leer(&construir(n)) {
            enlaces.push(e);
        }
    }
    let caben = enlaces.len();
    Some(Expansion::Hecha {
        enlaces,
        salen,
        caben,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "08ada5a7a6183aae1e09d831df6748d566095a10";

    #[test]
    fn se_reconoce_lo_que_la_gente_pega() {
        let magnet = format!("magnet:?xt=urn:btih:{HASH}&dn=Sintel+4K");
        assert_eq!(
            Enlace::leer(&format!("  {magnet}\n")),
            Some(Enlace::Magnet(magnet.clone()))
        );
        assert_eq!(Enlace::leer(&magnet).unwrap().nombre(), "Sintel 4K");
        assert_eq!(
            Enlace::leer(&HASH.to_uppercase()),
            Some(Enlace::Magnet(format!("magnet:?xt=urn:btih:{HASH}")))
        );
        let url = "https://ejemplo.org/a/Mi%20peli.torrent?k=1";
        assert_eq!(Enlace::leer(url).unwrap().nombre(), "Mi peli");
        assert!(matches!(
            Enlace::leer("ed2k://|file|Libro%20uno.epub|123|0123456789abcdef0123456789abcdef|/"),
            Some(Enlace::Ed2k(_))
        ));
    }

    #[test]
    fn una_direccion_cualquiera_es_una_pagina_que_mirar() {
        let url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
        let enlace = Enlace::leer(url).unwrap();
        assert_eq!(enlace, Enlace::Pagina(url.to_owned()));
        assert_eq!(enlace.nombre(), "watch?v=aqz-KE-bpKQ · youtube.com");
        let nombre = |u: &str| Enlace::leer(u).unwrap().nombre();
        assert_eq!(nombre("https://www.youtube.com/"), "youtube.com");
        // Dos libros del mismo sitio no pueden llamarse igual.
        assert_eq!(
            nombre("https://www.gutenberg.org/ebooks/84.epub.noimages"),
            "84.epub.noimages · gutenberg.org"
        );
        assert_ne!(
            nombre("https://www.gutenberg.org/ebooks/84.epub.noimages"),
            nombre("https://www.gutenberg.org/ebooks/1080.epub.noimages")
        );
    }

    #[test]
    fn la_clave_de_mega_solo_se_pasa_al_motor_y_no_a_la_web() {
        let clave = "clave-que-no-va-al-diario";
        let compartido = format!("https://mega.nz/file/id23456#{clave}");
        let enlace = Enlace::leer(&compartido).expect("se reconoce");
        let seguro = "https://mega.nz/file/id23456";
        assert_eq!(enlace, Enlace::Pagina(seguro.to_owned()));
        assert!(!format!("{enlace:?}").contains(clave));
        let temporal = url_para_motor(seguro);
        assert_eq!(temporal.as_str(), compartido);
        assert_eq!(url_para_web(seguro), seguro);
        assert_eq!(url_para_web(seguro), seguro);
        assert_eq!(url_para_motor(seguro).as_str(), seguro);

        let legado = "https://mega.nz/#!legacy123!otra-clave-privada";
        let enlace = Enlace::leer(legado).expect("formato antiguo");
        assert_eq!(enlace.texto(), "https://mega.nz/file/legacy123");
        assert_eq!(
            sin_claves_mega(&format!("uno {legado} dos")),
            "uno https://mega.nz/file/legacy123 dos"
        );
        assert!(!sin_claves_mega(legado).contains("otra-clave-privada"));
        assert_eq!(
            sin_claves_mega("está en mega.nz/file/legacy123#otra-clave-privada y ya"),
            "está en mega.nz/file/legacy123 y ya"
        );
        // Lo demás no se toca: cada ruta sigue en su renglón.
        let rutas = "/Users/ana/Mis  cosas/uno.torrent\n/Users/ana/dos.torrent\n";
        assert_eq!(sin_claves_mega(rutas), rutas);
        assert_eq!(Enlace::varios(rutas).len(), 2);
    }

    #[test]
    fn saca_todos_los_enlaces_de_lo_pegado() {
        let ed2k = "ed2k://|file|un nombre.avi|10|8b54a3c20fae9e4b9f7e0c2c8c01b6b1|/";
        let limpio = ed2k.replace(' ', "%20");
        assert_eq!(Enlace::varios(ed2k), [Enlace::Ed2k(limpio.clone())]);
        let pegado = format!(
            "Mira esto:\nhttps://a.example/v1 https://b.example/x.torrent\n{ed2k}\n\
             https://a.example/v1\n"
        );
        assert_eq!(
            Enlace::varios(&pegado),
            [
                Enlace::Pagina("https://a.example/v1".into()),
                Enlace::Torrent("https://b.example/x.torrent".into()),
                Enlace::Ed2k(limpio),
            ]
        );
        // Los dos en la misma línea, y uno cortado.
        assert_eq!(
            Enlace::varios(&format!("https://a.example/v1 {ed2k} https://a.example/v2")).len(),
            3
        );
        assert!(Enlace::varios("ed2k://|file|un nombre.avi|10").is_empty());
        assert!(Enlace::varios("una búsqueda cualquiera").is_empty());
        let ruta = "/Users/a/Mis cosas/Serie 1.torrent";
        assert_eq!(Enlace::varios(ruta), [Enlace::Archivo(ruta.into())]);
        assert_eq!(Enlace::varios(ruta)[0].nombre(), "Serie 1");
        assert!(Enlace::varios("/etc/passwd").is_empty());
    }

    #[test]
    fn los_enlaces_salen_de_entre_el_texto_que_los_rodea() {
        let magnet = format!("magnet:?xt=urn:btih:{HASH}&dn=Sintel&xl=129241752");
        let pegado = format!(
            "Hola: (https://a.example/uno.zip), y [este](https://b.example/dos_(1).zip).\n\
             1) {magnet};\n«https://c.example/tres» «ed2k://|file|cortado.avi|10»\n\
             otra vez https://a.example/uno.zip"
        );
        let hay = Hallado::en(&pegado);
        let textos: Vec<&str> = hay.enlaces.iter().map(Enlace::texto).collect();
        assert_eq!(
            textos,
            [
                "https://a.example/uno.zip",
                "https://b.example/dos_(1).zip",
                magnet.as_str(),
                "https://c.example/tres",
                "https://a.example/uno.zip",
            ]
        );
        assert_eq!(hay.cortados, ["ed2k://|file|cortado.avi|10"]);
        assert_eq!(hay.enlaces[2].tamano(), Some(129_241_752));
    }

    #[test]
    fn el_mismo_video_en_otra_calidad_es_otra_descarga() {
        let video = Enlace::leer("https://www.youtube.com/watch?v=aqz-KE-bpKQ").unwrap();
        let en_alta = video.identificadores(Calidad::P1080);
        let en_media = video.identificadores(Calidad::P720);
        assert_ne!(en_alta[0], en_media[0]);
        // Si es un archivo suelto, la calidad no cuenta.
        assert_eq!(en_alta[1], en_media[1]);
    }

    /// Al pegarlo solo y al sacarlo de un texto.
    #[test]
    fn un_magnet_con_la_interrogacion_codificada_es_el_mismo() {
        let bueno = Some(Enlace::Magnet(format!("magnet:?xt=urn:btih:{HASH}")));
        let codificado = format!("magnet:%3Fxt=urn:btih:{HASH}");
        assert_eq!(Enlace::leer(&codificado), bueno);
        let suelto = Hallado::en(&format!("mira esto: {codificado}, y ya"));
        assert_eq!(suelto.enlaces.first(), bueno.as_ref());
    }

    #[test]
    fn admite_magnets_de_la_version_2_y_de_las_dos() {
        let v2 = format!("magnet:?xt=urn:btmh:1220{}", "ab".repeat(32));
        assert_eq!(Enlace::leer(&v2), Some(Enlace::Magnet(v2.clone())));
        assert_eq!(Enlace::leer(&v2).unwrap().nombre(), "Torrent abababab");
        let hibrido = format!("{v2}&xt=urn:btih:{HASH}");
        assert_eq!(
            Enlace::leer(&hibrido),
            Some(Enlace::Magnet(hibrido.clone()))
        );
    }

    #[test]
    fn lo_demas_es_una_busqueda() {
        for texto in [
            "matrix 1999",
            "",
            "https://ejemplo",
            "file:///etc/passwd.torrent",
            "magnet:?xt=urn:btih:corto",
            "javascript:alert(1)//.torrent",
        ] {
            assert_eq!(Enlace::leer(texto), None, "{texto}");
        }
    }

    /// Pegado detrás de una web, un magnet es otra descarga y no la huella de ella.
    #[test]
    fn un_magnet_tras_una_web_no_es_su_huella() {
        const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";
        let web = "https://a.example/faro.zip";
        for otro in [
            format!("magnet:?xt=urn:btih:{SHA1}"),
            format!("https://b.example/baja?id={SHA1}"),
        ] {
            let hay = Hallado::en(&format!("{web} {otro}"));
            assert_eq!(hay.enlaces.len(), 2, "{otro}");
            assert!(hay.huellas.is_empty(), "{otro}");
        }
        let hay = Hallado::en(&format!("{web} sha1:{SHA1}"));
        assert_eq!((hay.enlaces.len(), hay.huellas.len()), (1, 1));
    }

    #[test]
    fn un_manifiesto_se_llama_como_la_pagina_en_que_suena() {
        let con = "https://c.example/a/m.m3u8#undaload=%7B%22titulo%22%3A%22La%20charla%22%7D";
        let enlaces = Enlace::varios(con);
        assert_eq!(enlaces, [Enlace::Pagina(con.to_owned())]);
        assert_eq!(enlaces[0].nombre(), "La charla");
        // Es el mismo vídeo con lo añadido que sin ello.
        let solo = Enlace::Pagina("https://c.example/a/m.m3u8".to_owned());
        let calidad = Calidad::default();
        assert_eq!(
            solo.identificadores(calidad)[0],
            enlaces[0].identificadores(calidad)[0]
        );
        assert_eq!(solo.nombre(), "m.m3u8 · c.example");
    }

    #[test]
    fn expande_rangos_numericos_y_de_letras_con_tope() {
        let hay = Hallado::en("https://ejemplo.org/ep-[01-04].cbz");
        let urls: Vec<&str> = hay.enlaces.iter().map(Enlace::texto).collect();
        assert_eq!(
            urls,
            [
                "https://ejemplo.org/ep-01.cbz",
                "https://ejemplo.org/ep-02.cbz",
                "https://ejemplo.org/ep-03.cbz",
                "https://ejemplo.org/ep-04.cbz",
            ]
        );
        assert_eq!(hay.rangos.len(), 1);
        assert_eq!((hay.rangos[0].salen, hay.rangos[0].caben), (4, 4));

        // Paso opcional y mayúsculas.
        let letras = Hallado::en("https://ejemplo.org/vol-[A-F:2].zip");
        assert_eq!(
            letras.enlaces.iter().map(Enlace::texto).collect::<Vec<_>>(),
            [
                "https://ejemplo.org/vol-A.zip",
                "https://ejemplo.org/vol-C.zip",
                "https://ejemplo.org/vol-E.zip",
            ]
        );

        // Producto cartesiano de varios rangos.
        let multi = Hallado::en("https://ejemplo.org/t[1-2]/e[a-b].mkv");
        assert_eq!(multi.enlaces.len(), 4);
        assert_eq!(multi.enlaces[0].texto(), "https://ejemplo.org/t1/ea.mkv");
        assert_eq!(multi.enlaces[3].texto(), "https://ejemplo.org/t2/eb.mkv");

        // Tope de seguridad sin asignar de más.
        let enorme = Hallado::en("https://ejemplo.org/f-[001-250].zip");
        assert_eq!(enorme.enlaces.len(), MAX_ENLACES);
        assert_eq!(enorme.rangos[0].salen, 250);
        assert_eq!(enorme.rangos[0].caben, MAX_ENLACES);

        // Corchetes que no son rangos se quedan tal cual, e IPv6 no se toca.
        let literal = Hallado::en("https://ejemplo.org/Peli.[1080p].[2024].mkv");
        assert_eq!(
            literal.enlaces,
            [Enlace::Pagina(
                "https://ejemplo.org/Peli.[1080p].[2024].mkv".into()
            )]
        );
        assert!(literal.rangos.is_empty());
        assert!(literal.cortados.is_empty());

        let ipv6 = Hallado::en("http://[::1]:8080/a-[1-2].zip");
        assert_eq!(ipv6.enlaces.len(), 0, "IPv6 sin punto no es host público");

        // Magnet y eD2k no se expanden.
        let magnet = format!("magnet:?xt=urn:btih:{HASH}&dn=Serie-[01-03]");
        let sin_expandir = Hallado::en(&magnet);
        assert_eq!(sin_expandir.enlaces.len(), 1);
        assert!(sin_expandir.rangos.is_empty());

        // Rangos mal formados van a cortados.
        for malo in [
            "https://ejemplo.org/e-[20-01].zip",
            "https://ejemplo.org/e-[f-a].zip",
            "https://ejemplo.org/e-[a-F].zip",
            "https://ejemplo.org/e-[01-10:0].zip",
        ] {
            let h = Hallado::en(malo);
            assert!(h.enlaces.is_empty(), "{malo}");
            assert_eq!(h.cortados, [malo], "{malo}");
        }
    }
}

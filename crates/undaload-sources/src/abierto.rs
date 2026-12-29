//! Proyectos abiertos: buscar, ver su última versión y elegir el archivo que sirve. Los programas
//! salen de GitHub, GitLab y [`crate::homebrew`]; los modelos, de [`crate::huggingface`].
//!
//! Solo funciones puras: la red la pone la capa común. Todo lo que llega de fuera se trata como
//! texto ajeno: nada se ejecuta y solo se aceptan enlaces `https://`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::adaptadores::comunes::recortado;
use crate::magnet::encode_component;
use crate::source::SourceKind;
use crate::{homebrew, huggingface};

/// Un proyecto encontrado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proyecto {
    /// Dónde está: GitHub, GitLab, Homebrew o Hugging Face.
    pub forja: SourceKind,
    /// Identificador para pedir sus versiones: `autor/nombre` en GitHub y Hugging Face, un número en
    /// GitLab y el nombre del `cask` en Homebrew.
    pub id: String,
    /// Quién lo publica.
    pub autor: String,
    /// Nombre corto.
    pub nombre: String,
    /// Qué hace, en sus palabras.
    pub descripcion: String,
    /// Personas que lo han marcado.
    pub estrellas: u64,
    /// Licencia, por su identificador SPDX.
    pub licencia: Option<String>,
    /// Lenguaje principal.
    pub lenguaje: Option<String>,
    /// Último cambio, en segundos Unix.
    pub actualizado: Option<i64>,
    /// El autor ya no lo mantiene.
    pub archivado: bool,
    /// Página del proyecto.
    pub web: String,
    /// Rama principal; en Hugging Face, la revisión exacta que se vio.
    pub rama: String,
}

/// La última versión publicada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// Etiqueta: `v1.2.0`.
    pub etiqueta: String,
    /// Fecha, en segundos Unix.
    pub fecha: Option<i64>,
    /// Archivos que se pueden bajar.
    pub archivos: Vec<Adjunto>,
}

/// Un archivo de una versión.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjunto {
    /// Nombre.
    pub nombre: String,
    /// Dirección, siempre `https://`.
    pub url: String,
    /// Tamaño en bytes.
    pub tamano: Option<u64>,
    /// SHA-256 publicado por la forja, en hexadecimal.
    pub sha256: Option<String>,
    /// La huella de git de los archivos pequeños que acompañan a un modelo, que es la única que se publica de ellos.
    pub git: Option<String>,
}

/// Resultados por consulta.
const POR_PAGINA: u8 = 30;
/// Lo más largo que se guarda de una descripción.
const MAX_DESCRIPCION: usize = 300;

/// ¿Es un catálogo de proyectos abiertos, con versiones y archivos?
#[must_use]
pub fn es_forja(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::GitHub
            | SourceKind::GitLab
            | SourceKind::Homebrew
            | SourceKind::HomebrewCasks
            | SourceKind::HuggingFace
    )
}

/// Ruta de búsqueda en GitHub o GitLab.
#[must_use]
pub fn ruta_busqueda(forja: SourceKind, texto: &str) -> String {
    // GitHub contesta un error 422 a una pregunta larga.
    let q = encode_component(recortado(texto, 120));
    if forja == SourceKind::GitLab {
        format!(
            "/api/v4/projects?search={q}&order_by=star_count&sort=desc&visibility=public&per_page={POR_PAGINA}"
        )
    } else {
        // Las copias no ayudan a encontrar el programa.
        format!("/search/repositories?q={q}+fork:false&per_page={POR_PAGINA}")
    }
}

/// Lee los proyectos de una búsqueda.
pub fn parse_busqueda(forja: SourceKind, cuerpo: &str) -> Result<Vec<Proyecto>, String> {
    match forja {
        SourceKind::Homebrew => return homebrew::parse_busqueda(cuerpo),
        SourceKind::HuggingFace => return huggingface::parse_busqueda(cuerpo),
        _ => {}
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("{}: {e}", forja.id()))?;
    let lista = if forja == SourceKind::GitLab {
        v.as_array()
    } else {
        v["items"].as_array()
    };
    let lista = lista.ok_or_else(|| format!("{}: respuesta sin lista", forja.id()))?;
    Ok(lista
        .iter()
        .filter_map(|p| {
            if forja == SourceKind::GitLab {
                proyecto_gitlab(p)
            } else {
                proyecto_github(p)
            }
        })
        .collect())
}

/// Etiquetas con las que un proyecto dice que es un juego, además de las que acaban en «-game».
const DE_JUEGO: [&str; 11] = [
    "game",
    "games",
    "videogame",
    "videogames",
    "roguelike",
    "roguelite",
    "platformer",
    "rts",
    "rpg",
    "turn-based-strategy",
    "mmorpg",
];

/// Lo que va de juegos sin ser uno: con qué se hacen, con qué se abren o con qué se les hace trampa.
const NO_ES_JUEGO: [&str; 26] = [
    "emulator",
    "emulators",
    "emulation",
    "engine",
    "game-engine",
    "gameengine",
    "launcher",
    "framework",
    "library",
    "sdk",
    "editor",
    "tool",
    "tools",
    "wine",
    "game-porting-toolkit",
    "cheat",
    "cheats",
    "trainer",
    "mod-manager",
    "mod",
    "tutorial",
    "template",
    "boilerplate",
    "awesome-list",
    "server",
    "wrapper",
];

/// ¿Es un juego? Lo tiene que decir él, en sus etiquetas o en su descripción, y no ser una herramienta.
fn es_juego(p: &Value) -> bool {
    let etiquetas: Vec<String> = p["topics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_ascii_lowercase)
        .collect();
    let dice = palabras(p["description"].as_str().unwrap_or_default());
    let lleva = |lista: &[&str]| etiquetas.iter().any(|e| lista.contains(&e.as_str()));
    let nombra = |lista: &[&str]| dice.iter().any(|d| lista.contains(&d.as_str()));
    // «Un motor libre para…» se delata en la descripción aunque se etiquete «game».
    let otra_cosa = nombra(&[
        "emulator",
        "emulators",
        "engine",
        "launcher",
        "framework",
        "library",
        "sdk",
        "editor",
        "trainer",
        "wrapper",
        "toolkit",
        "template",
        "manager",
    ]);
    let de_juego = lleva(&DE_JUEGO) || etiquetas.iter().any(|e| e.ends_with("-game"));
    (de_juego || nombra(&["game", "juego", "roguelike", "platformer"]))
        && !lleva(&NO_ES_JUEGO)
        && !otra_cosa
}

/// Los juegos de una búsqueda en GitHub o GitLab, los que más se parecen a lo pedido primero. En GitHub,
/// solo los que tienen licencia; GitLab no la dice hasta pedir la ficha ([`ruta_licencia`]).
pub fn parse_juegos(forja: SourceKind, cuerpo: &str, texto: &str) -> Result<Vec<Proyecto>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("{}: {e}", forja.id()))?;
    let lista = if forja == SourceKind::GitLab {
        v.as_array()
    } else {
        v["items"].as_array()
    };
    let lista = lista.ok_or_else(|| format!("{}: respuesta sin lista", forja.id()))?;
    let mut juegos: Vec<Proyecto> = lista
        .iter()
        .filter(|p| es_juego(p))
        .filter_map(|p| {
            if forja == SourceKind::GitLab {
                proyecto_gitlab(p)
            } else {
                proyecto_github(p).filter(|p| p.licencia.is_some())
            }
        })
        .collect();
    juegos.sort_by_key(|p| std::cmp::Reverse((puntuar(p, texto) * 1e6) as i64));
    Ok(juegos)
}

/// La ficha de un proyecto de GitLab con su licencia, que la búsqueda no trae.
#[must_use]
pub fn ruta_licencia(p: &Proyecto) -> String {
    format!("/api/v4/projects/{}?license=true", p.id)
}

/// La licencia que dice esa ficha. «Otra» no es una licencia.
#[must_use]
pub fn parse_licencia(cuerpo: &str) -> Option<String> {
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let clave = v["license"]["key"].as_str()?;
    (!clave.is_empty() && clave != "other").then(|| limpio(clave).to_uppercase())
}

fn proyecto_github(p: &Value) -> Option<Proyecto> {
    let completo = p["full_name"].as_str()?;
    let (autor, nombre) = completo.split_once('/')?;
    if !es_segmento(autor) || !es_segmento(nombre) {
        return None;
    }
    Some(Proyecto {
        forja: SourceKind::GitHub,
        id: completo.to_owned(),
        autor: autor.to_owned(),
        nombre: nombre.to_owned(),
        descripcion: descripcion(&p["description"]),
        estrellas: p["stargazers_count"].as_u64().unwrap_or(0),
        licencia: p["license"]["spdx_id"]
            .as_str()
            .filter(|l| !l.is_empty() && *l != "NOASSERTION")
            .map(limpio),
        lenguaje: p["language"].as_str().map(limpio),
        actualizado: p["pushed_at"].as_str().and_then(fecha),
        archivado: p["archived"].as_bool().unwrap_or(false),
        web: format!("https://github.com/{completo}"),
        rama: rama(&p["default_branch"]),
    })
}

fn proyecto_gitlab(p: &Value) -> Option<Proyecto> {
    let id = p["id"].as_u64()?;
    let ruta = p["path_with_namespace"].as_str()?;
    let (autor, nombre) = ruta.rsplit_once('/')?;
    if !es_segmento(nombre) || !autor.split('/').all(es_segmento) {
        return None;
    }
    Some(Proyecto {
        forja: SourceKind::GitLab,
        id: id.to_string(),
        autor: autor.to_owned(),
        nombre: nombre.to_owned(),
        descripcion: descripcion(&p["description"]),
        estrellas: p["star_count"].as_u64().unwrap_or(0),
        licencia: None,
        lenguaje: None,
        actualizado: p["last_activity_at"].as_str().and_then(fecha),
        archivado: p["archived"].as_bool().unwrap_or(false),
        web: format!("https://gitlab.com/{ruta}"),
        rama: rama(&p["default_branch"]),
    })
}

/// Nombre de usuario o de proyecto válido: va dentro de direcciones.
fn es_segmento(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Una rama o etiqueta va en una dirección: sin nada raro.
fn es_referencia(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'+'))
}

fn rama(v: &Value) -> String {
    v.as_str()
        .filter(|r| es_referencia(r))
        .unwrap_or("main")
        .to_owned()
}

pub(crate) fn limpio(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(80).collect()
}

fn descripcion(v: &Value) -> String {
    let texto = v.as_str().unwrap_or_default();
    texto
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_DESCRIPCION)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Segundos Unix de una fecha ISO 8601 en UTC (`2026-12-21T09:29:47Z`).
pub(crate) fn fecha(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<u32>().ok();
    let (a, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let dias = undaload_sistema::calendario::dias(a.into(), m, d);
    let hora = n(11..13).unwrap_or(0) * 3600 + n(14..16).unwrap_or(0) * 60;
    Some(dias * 86_400 + i64::from(hora))
}

/// Ruta de su última versión publicada.
#[must_use]
pub fn ruta_version(p: &Proyecto) -> String {
    match p.forja {
        SourceKind::GitLab => format!("/api/v4/projects/{}/releases?per_page=1", p.id),
        SourceKind::Homebrew => homebrew::ruta_version(p),
        SourceKind::HuggingFace => huggingface::ruta_version(p),
        _ => {
            format!("/repos/{}/releases/latest", p.id)
        }
    }
}

/// Lee la última versión; `None` si no publica ninguna.
pub fn parse_version(p: &Proyecto, cuerpo: &str) -> Result<Option<Version>, String> {
    match p.forja {
        SourceKind::Homebrew => return homebrew::parse_version(cuerpo),
        SourceKind::HuggingFace => return huggingface::parse_version(p, cuerpo),
        _ => {}
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("{}: {e}", p.forja.id()))?;
    if p.forja == SourceKind::GitLab {
        let Some(r) = v.as_array().and_then(|l| l.first()) else {
            return Ok(None);
        };
        let archivos = r["assets"]["links"]
            .as_array()
            .map(|l| l.iter().filter_map(|a| adjunto(a, "url", false)).collect())
            .unwrap_or_default();
        return Ok(version(&r["tag_name"], &r["released_at"], archivos));
    }
    Ok(version_de_github(&v))
}

/// Una versión publicada en GitHub.
pub(crate) fn version_de_github(v: &Value) -> Option<Version> {
    let archivos = v["assets"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|a| adjunto(a, "browser_download_url", true))
                .collect()
        })
        .unwrap_or_default();
    version(&v["tag_name"], &v["published_at"], archivos)
}

fn version(etiqueta: &Value, cuando: &Value, archivos: Vec<Adjunto>) -> Option<Version> {
    let etiqueta = etiqueta.as_str().filter(|e| es_referencia(e))?;
    Some(Version {
        etiqueta: etiqueta.to_owned(),
        fecha: cuando.as_str().and_then(fecha),
        archivos,
    })
}

fn adjunto(a: &Value, clave: &str, de_github: bool) -> Option<Adjunto> {
    let url = a[clave].as_str()?;
    // GitHub sirve los suyos; en GitLab el autor puede enlazar a su propio servidor.
    if !url.starts_with("https://") || de_github && !url.starts_with("https://github.com/") {
        return None;
    }
    let nombre = a["name"].as_str()?.trim();
    if nombre.is_empty() || nombre.contains(['/', '\\']) || nombre.chars().any(char::is_control) {
        return None;
    }
    Some(Adjunto {
        nombre: nombre.to_owned(),
        url: url.to_owned(),
        tamano: a["size"].as_u64(),
        sha256: a["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase),
        git: None,
    })
}

/// ¿Se puede bajar su código fuente desde aquí?
#[must_use]
pub fn tiene_codigo(p: &Proyecto) -> bool {
    matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab)
}

/// Dirección del código fuente: el de la versión, o el de la rama principal si no publica ninguna.
/// `None` donde no hay código que bajar.
#[must_use]
pub fn codigo_fuente(p: &Proyecto, version: Option<&Version>) -> Option<Adjunto> {
    if !tiene_codigo(p) {
        return None;
    }
    let referencia = version.map_or(p.rama.as_str(), |v| v.etiqueta.as_str());
    let limpia = referencia.replace('/', "-");
    let nombre = format!("{}-{limpia}-codigo.zip", p.nombre);
    let url = match (p.forja, version) {
        (SourceKind::GitLab, _) => format!(
            "{}/-/archive/{}/{}-{limpia}.zip",
            p.web,
            encode_component(referencia),
            p.nombre
        ),
        (_, Some(_)) => format!("{}/archive/refs/tags/{referencia}.zip", p.web),
        (_, None) => format!("{}/archive/refs/heads/{referencia}.zip", p.web),
    };
    Some(Adjunto {
        nombre,
        url,
        tamano: None,
        sha256: None,
        git: None,
    })
}

/// ¿Lo que publica para Mac es solo para los de Intel?
#[must_use]
pub fn solo_intel(p: &Proyecto, version: &Version) -> bool {
    let suelto = zip_suelto_vale(p, version);
    para_este_mac(p, version).is_none()
        && version
            .archivos
            .iter()
            .any(|a| puntos_en_mac(&a.nombre, suelto).is_some())
}

/// El archivo para los Mac con Intel, cuando no publica otro para Mac.
#[must_use]
pub fn para_mac_intel<'v>(p: &Proyecto, version: &'v Version) -> Option<&'v Adjunto> {
    if !solo_intel(p, version) {
        return None;
    }
    let suelto = zip_suelto_vale(p, version);
    version
        .archivos
        .iter()
        .filter_map(|a| puntos_en_mac(&a.nombre, suelto).map(|puntos| (puntos, a)))
        // A igualdad, el primero que publicó el autor.
        .min_by_key(|(puntos, _)| std::cmp::Reverse(*puntos))
        .map(|(_, a)| a)
}

/// ¿Es un proyecto para Mac, por su lenguaje o por cómo se presenta?
fn es_de_mac(p: &Proyecto) -> bool {
    matches!(
        p.lenguaje.as_deref(),
        Some("Swift" | "Objective-C" | "Objective-C++")
    ) || palabras(&format!("{} {}", p.id, p.descripcion))
        .iter()
        .any(|t| ["mac", "macos", "osx"].contains(&t.as_str()))
}

/// ¿Un `Nombre-1.2.zip`, sin más señas, es la app de Mac? Lo es si el proyecto es de Mac y la versión
/// no trae nada para otros sistemas: así publican muchos.
fn zip_suelto_vale(p: &Proyecto, version: &Version) -> bool {
    es_de_mac(p)
        && !version.archivos.iter().any(|a| {
            palabras(&a.nombre)
                .iter()
                .any(|t| AJENO.contains(&t.as_str()))
        })
}

/// Palabras que delatan que un archivo es para otro sistema.
const AJENO: [&str; 17] = [
    "windows", "win", "win32", "win64", "linux", "ubuntu", "debian", "android", "freebsd", "ios",
    "ipa", "appimage", "deb", "rpm", "exe", "msi", "apk",
];

fn palabras(texto: &str) -> Vec<String> {
    texto
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// El archivo que conviene en un Mac con Apple Silicon; `None` si ninguno es para él. De un modelo,
/// el que basta por sí solo.
#[must_use]
pub fn para_este_mac<'v>(p: &Proyecto, version: &'v Version) -> Option<&'v Adjunto> {
    match p.forja {
        // El cask ya es el instalador de Mac, se llame como se llame.
        SourceKind::Homebrew | SourceKind::HomebrewCasks => return version.archivos.first(),
        SourceKind::HuggingFace => {
            return huggingface::por_defecto(&version.archivos)
                .and_then(|i| version.archivos.get(i));
        }
        _ => {}
    }
    let suelto = zip_suelto_vale(p, version);
    version
        .archivos
        .iter()
        .filter_map(|a| puntos_en_mac(&a.nombre, suelto).map(|p| (p, a)))
        .filter(|(p, _)| *p >= CHIP_SIN_DECIR)
        // A igualdad, el primero que publicó el autor.
        .rev()
        .max_by_key(|(p, _)| *p)
        .map(|(_, a)| a)
}

/// Puntos de un archivo que no dice para qué procesador es; por debajo solo quedan los de Intel.
const CHIP_SIN_DECIR: i32 = 50;

/// Para qué procesador es la versión de Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Procesador {
    /// Apple Silicon.
    Apple,
    /// Los dos.
    Universal,
    /// Solo Intel: en un Mac con Apple Silicon necesita Rosetta.
    Intel,
    /// Nadie lo dice.
    NoConsta,
}

/// Para qué procesador es lo que se llama así, si lo dice: «simutrans 125 - macOS (Apple Silicon) (aarch64)».
#[must_use]
pub fn procesador(nombre: &str) -> Option<Procesador> {
    let n = nombre.to_ascii_lowercase();
    let palabras = palabras(&n);
    let hay = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    let intel = hay(&["intel", "x64", "amd64", "x86", "86"]);
    // «apple-darwin» va con los dos procesadores: solo decide si no se nombra el otro.
    let apple =
        hay(&["arm64", "aarch64", "silicon", "m1", "arm"]) || n.contains("apple-") && !intel;
    match (apple, intel) {
        _ if hay(&["universal", "universal2"]) => Some(Procesador::Universal),
        (true, true) => Some(Procesador::Universal),
        (true, false) => Some(Procesador::Apple),
        (false, true) => Some(Procesador::Intel),
        (false, false) => None,
    }
}

/// Cuánto conviene un archivo en este Mac, por su nombre; `None` si no es un programa para Mac.
fn puntos_en_mac(nombre: &str, zip_suelto: bool) -> Option<i32> {
    let n = nombre.to_ascii_lowercase();
    let palabras = palabras(&n);
    let hay = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    // Ni programas de otro sistema, ni símbolos, código, firmas o huellas.
    if hay(&AJENO)
        || hay(&[
            "dsym",
            "dsyms",
            "symbols",
            "debug",
            "pdbs",
            "source",
            "sources",
            "src",
            "sha256",
            "sha256sum",
            "sha512",
            "sig",
            "asc",
            "blockmap",
            "yml",
            "json",
            "txt",
            "sbom",
        ])
    {
        return None;
    }
    let de_mac = hay(&["mac", "macos", "osx", "darwin", "apple", "macosx"]);
    let formato = if n.ends_with(".dmg") {
        40
    } else if n.ends_with(".pkg") {
        20
    } else if n.ends_with(".app.zip") || n.ends_with(".zip") && (de_mac || zip_suelto) {
        30
    } else if (n.ends_with(".tar.gz") || n.ends_with(".tgz") || n.ends_with(".tar.xz")) && de_mac {
        10
    } else {
        return None;
    };
    let chip = match procesador(&n) {
        Some(Procesador::Apple | Procesador::Universal) => 100,
        Some(Procesador::Intel) => 0,
        Some(Procesador::NoConsta) | None => CHIP_SIN_DECIR,
    };
    Some(chip + formato)
}

/// Qué tal responde un proyecto a lo que se busca, de 0 a 1: manda el nombre, luego la gente que lo
/// conoce; lo abandonado baja.
#[must_use]
pub fn puntuar(p: &Proyecto, texto: &str) -> f64 {
    let junto = |s: &str| -> String {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    };
    let (nombre, pedido) = (junto(&p.nombre), junto(texto));
    // «alt-tab-macos» es el AltTab del Mac: la coletilla no lo aleja de lo pedido.
    let nombre = ["macos", "mac", "osx"]
        .iter()
        .find_map(|c| nombre.strip_suffix(c))
        .filter(|n| *n == pedido)
        .map_or(nombre.clone(), str::to_owned);
    let descripcion = p.descripcion.to_lowercase();
    let palabras: Vec<String> = texto
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let cubiertas = palabras
        .iter()
        .filter(|w| nombre.contains(&junto(w)) || descripcion.contains(w.as_str()))
        .count() as f64
        / palabras.len().max(1) as f64;
    let por_nombre = if pedido.is_empty() {
        0.0
    } else if nombre == pedido {
        1.0
    } else if nombre.starts_with(&pedido) || pedido.starts_with(&nombre) && nombre.len() > 2 {
        0.7
    } else {
        0.45 * cubiertas
    };
    // Homebrew no cuenta estrellas, pero su lista es de programas que todo el mundo conoce.
    let de_homebrew = p.forja == SourceKind::Homebrew;
    let fama = if de_homebrew {
        0.8
    } else {
        ((p.estrellas as f64 + 1.0).log10() / 5.0).min(1.0)
    };
    // Se busca desde un Mac: a parecido igual, antes lo que es para él.
    let para_mac = if de_homebrew || es_de_mac(p) {
        0.05
    } else {
        0.0
    };
    let base = (0.55 * por_nombre + 0.45 * fama + para_mac).min(1.0);
    if p.archivado { base * 0.6 } else { base }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_juego_se_reconoce_por_cualquiera_de_sus_etiquetas() {
        let es = |etiquetas: &[&str], descripcion: &str| {
            es_juego(&serde_json::json!({ "topics": etiquetas, "description": descripcion }))
        };
        assert!(es(
            &["4x", "4x-strategy-game", "android"],
            "Remake of Civ V"
        ));
        assert!(es(&["roguelike"], ""));
        assert!(!es(&["game-engine", "card-game"], ""));
        assert!(!es(&["android"], "Remake of Civ V"));
    }

    fn version_con(nombres: &[&str]) -> Version {
        Version {
            etiqueta: "v1".into(),
            fecha: None,
            archivos: nombres
                .iter()
                .map(|n| Adjunto {
                    nombre: (*n).into(),
                    url: format!("https://github.com/a/b/{n}"),
                    tamano: None,
                    sha256: None,
                    git: None,
                })
                .collect(),
        }
    }

    #[test]
    fn elige_el_programa_para_apple_silicon_y_no_otra_cosa() {
        let casos: &[(&[&str], Option<&str>)] = &[
            (
                &[
                    "OBS-Studio-33.0.3-macOS-Apple-dSYMs.tar.xz",
                    "OBS-Studio-33.0.3-macOS-Intel.dmg",
                    "OBS-Studio-33.0.3-macOS-Apple.dmg",
                    "OBS-Studio-33.0.3-Windows-arm64.zip",
                    "OBS-Studio-33.0.3-Sources.tar.gz",
                ],
                Some("OBS-Studio-33.0.3-macOS-Apple.dmg"),
            ),
            (
                &["app-x64.dmg", "app-arm64.dmg.sha256", "app-arm64.dmg"],
                Some("app-arm64.dmg"),
            ),
            (&["app_1.0_x64.dmg", "app.exe"], None),
            (
                &["tool-linux-arm64.tar.gz", "tool-darwin-arm64.tar.gz"],
                Some("tool-darwin-arm64.tar.gz"),
            ),
            (&["app-win64.zip", "app.AppImage", "app.deb"], None),
            (&["app-1.0.zip"], None),
        ];
        for (nombres, esperado) in casos {
            let v = version_con(nombres);
            assert_eq!(
                para_este_mac(&proyecto("C", "Una app"), &v).map(|a| a.nombre.as_str()),
                *esperado,
                "{nombres:?}"
            );
        }
    }

    #[test]
    fn distingue_lo_que_solo_vale_para_intel() {
        let p = proyecto("C", "Una app");
        assert!(solo_intel(
            &p,
            &version_con(&["app_1.0_x64.dmg", "app.exe"])
        ));
        assert!(!solo_intel(
            &p,
            &version_con(&["app-x64.dmg", "app-arm64.dmg"])
        ));
        assert!(!solo_intel(&p, &version_con(&["app.exe"])));
        let suyo =
            |nombres: &[&str]| para_mac_intel(&p, &version_con(nombres)).map(|a| a.nombre.clone());
        assert_eq!(
            suyo(&["app.exe", "app_1.0_x64.dmg"]).as_deref(),
            Some("app_1.0_x64.dmg")
        );
        assert_eq!(suyo(&["app-x64.dmg", "app-arm64.dmg"]), None);
        assert_eq!(suyo(&["app.exe"]), None);
    }

    #[test]
    fn un_zip_sin_senas_vale_si_el_proyecto_es_de_mac() {
        let elige =
            |p: &Proyecto, n: &[&str]| para_este_mac(p, &version_con(n)).map(|a| a.nombre.clone());
        let (swift, js) = (
            proyecto("Swift", ""),
            proyecto("JavaScript", "Una biblioteca"),
        );
        // Así publican AltTab, Ice y Maccy.
        assert_eq!(
            elige(
                &swift,
                &[
                    "AltTab-11.12.0.zip",
                    "AltTab.app.dSYM.zip",
                    "Sparkle.framework.dSYM.zip"
                ]
            )
            .as_deref(),
            Some("AltTab-11.12.0.zip")
        );
        assert_eq!(elige(&swift, &["Ice.zip"]).as_deref(), Some("Ice.zip"));
        assert_eq!(
            elige(&js, &["Maccy.app.zip"]).as_deref(),
            Some("Maccy.app.zip")
        );
        assert_eq!(
            elige(&proyecto("C++", "Editor for macOS"), &["Ed.zip"]).as_deref(),
            Some("Ed.zip")
        );
        assert_eq!(elige(&js, &["lib-1.0.zip"]), None);
        assert_eq!(elige(&swift, &["app-1.0.zip", "app-linux.tar.gz"]), None);
    }

    fn proyecto(lenguaje: &str, descripcion: &str) -> Proyecto {
        Proyecto {
            forja: SourceKind::GitHub,
            id: "autor/app".into(),
            autor: "autor".into(),
            nombre: "app".into(),
            descripcion: descripcion.into(),
            estrellas: 1,
            licencia: None,
            lenguaje: Some(lenguaje.into()),
            actualizado: None,
            archivado: false,
            web: "https://github.com/autor/app".into(),
            rama: "main".into(),
        }
    }

    #[test]
    fn lee_github_y_descarta_lo_que_no_es_suyo() {
        let cuerpo = r#"{"items":[{"full_name":"obsproject/obs-studio","description":"Free\u0007 software","stargazers_count":65000,"license":{"spdx_id":"GPL-2.0"},"language":"C","pushed_at":"2026-12-21T09:29:47Z","archived":false,"default_branch":"master"},{"full_name":"../../etc/passwd"}]}"#;
        let p = parse_busqueda(SourceKind::GitHub, cuerpo).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].web, "https://github.com/obsproject/obs-studio");
        assert_eq!(p[0].descripcion, "Free software");
        assert_eq!(p[0].actualizado, Some(1_797_845_340));
        let sha = "a".repeat(64);
        let version = format!(
            r#"{{"tag_name":"33.0.3","published_at":"2026-11-22T02:06:35Z","assets":[
            {{"name":"OBS.dmg","browser_download_url":"https://github.com/obsproject/obs-studio/releases/download/33.0.3/OBS.dmg","size":9,"digest":"sha256:{sha}"}},
            {{"name":"malo.dmg","browser_download_url":"https://otro.example/malo.dmg"}},
            {{"name":"../x.dmg","browser_download_url":"https://github.com/x"}}]}}"#
        );
        let v = parse_version(&p[0], &version).unwrap().unwrap();
        assert_eq!(v.archivos.len(), 1);
        assert_eq!(v.archivos[0].sha256.as_deref(), Some(sha.as_str()));
        assert_eq!(
            codigo_fuente(&p[0], Some(&v)).unwrap().url,
            "https://github.com/obsproject/obs-studio/archive/refs/tags/33.0.3.zip"
        );
        assert!(
            codigo_fuente(&p[0], None)
                .unwrap()
                .url
                .ends_with("/refs/heads/master.zip")
        );
    }

    #[test]
    fn el_del_mac_va_antes_que_su_tocayo_de_otro_sistema() {
        let mut mac = proyecto("Swift", "Windows alt-tab on macOS");
        (mac.nombre, mac.estrellas) = ("alt-tab-macos".into(), 16_676);
        let mut otro = proyecto("C", "The task switcher for X11");
        (otro.nombre, otro.estrellas) = ("alttab".into(), 441);
        assert!(puntuar(&mac, "AltTab") > puntuar(&otro, "AltTab"));
    }

    #[test]
    fn el_nombre_exacto_va_antes_que_uno_famoso_que_solo_lo_menciona() {
        let proyecto = |nombre: &str, estrellas| Proyecto {
            forja: SourceKind::GitHub,
            id: format!("a/{nombre}"),
            autor: "a".into(),
            nombre: nombre.into(),
            descripcion: "a list with obs studio plugins".into(),
            estrellas,
            licencia: None,
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: String::new(),
            rama: "main".into(),
        };
        let pedido = "obs studio";
        assert!(
            puntuar(&proyecto("obs-studio", 60_000), pedido)
                > puntuar(&proyecto("awesome-streaming", 200_000), pedido)
        );
    }
}

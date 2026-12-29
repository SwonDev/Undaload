//! Programas libres que Homebrew sabe de dónde bajar y que no publican en GitHub ni en GitLab.
//! Funciones puras; [`crate::abierto`] los usa como otro catálogo de proyectos.
//!
//! La ficha de un `cask` no dice su licencia, así que «solo libre» no se puede deducir de Homebrew:
//! la lista es cerrada, con la licencia que declara cada proyecto. De Homebrew se toma lo que
//! cambia: la versión, la dirección y el SHA-256. Las fórmulas quedan fuera: son órdenes de Terminal
//! y sus binarios no se sirven sin cuenta, así que el instalador de la app no puede con ellas.

use serde_json::Value;

use crate::abierto::{Adjunto, Proyecto, Version, limpio};
use crate::juego::Encaje;
use crate::source::SourceKind;

/// Un programa de la lista.
struct Libre {
    token: &'static str,
    nombre: &'static str,
    descripcion: &'static str,
    licencia: &'static str,
    web: &'static str,
}

const fn libre(
    token: &'static str,
    nombre: &'static str,
    descripcion: &'static str,
    licencia: &'static str,
    web: &'static str,
) -> Libre {
    Libre {
        token,
        nombre,
        descripcion,
        licencia,
        web,
    }
}

/// Comprobados el 22-dic-2026: `dmg` o `zip` para Apple Silicon, con SHA-256, sin versión de Mac en
/// las versiones de GitHub ni de GitLab, que ya salen por su cuenta, y con la licencia que declaran
/// su web o su archivo de licencia. Tor Browser se quedó fuera por no poder confirmarla.
const LIBRES: [Libre; 17] = [
    libre(
        "blender",
        "Blender",
        "Modelado, animación y vídeo en 3D",
        "GPL-3.0",
        "https://www.blender.org/",
    ),
    libre(
        "element",
        "Element",
        "Mensajería cifrada sobre Matrix",
        "AGPL-3.0-or-later",
        "https://element.io/",
    ),
    libre(
        "firefox",
        "Firefox",
        "Navegador web de Mozilla (en inglés)",
        "MPL-2.0",
        "https://www.mozilla.org/firefox/",
    ),
    libre(
        "gimp",
        "GIMP",
        "Editor de imágenes y retoque fotográfico",
        "GPL-3.0",
        "https://www.gimp.org/",
    ),
    libre(
        "inkscape",
        "Inkscape",
        "Editor de dibujo vectorial",
        "GPL-2.0",
        "https://inkscape.org/",
    ),
    libre(
        "kdenlive",
        "Kdenlive",
        "Editor de vídeo",
        "GPL-3.0-only",
        "https://kdenlive.org/",
    ),
    libre(
        "krita",
        "Krita",
        "Pintura e ilustración digital",
        "GPL-3.0",
        "https://krita.org/",
    ),
    libre(
        "libreoffice",
        "LibreOffice",
        "Suite ofimática: textos, hojas de cálculo y presentaciones",
        "MPL-2.0",
        "https://www.libreoffice.org/",
    ),
    libre(
        "mixxx",
        "Mixxx",
        "Mesa de mezclas para pinchar música",
        "GPL-2.0-or-later",
        "https://mixxx.org/",
    ),
    libre(
        "openttd",
        "OpenTTD",
        "Juego de gestión de transportes",
        "GPL-2.0",
        "https://www.openttd.org/",
    ),
    libre(
        "qgis",
        "QGIS",
        "Sistema de información geográfica y mapas",
        "GPL-2.0",
        "https://qgis.org/",
    ),
    libre(
        "scribus",
        "Scribus",
        "Maquetación y diseño de publicaciones",
        "GPL-2.0-or-later",
        "https://www.scribus.net/",
    ),
    libre(
        "signal",
        "Signal",
        "Mensajería privada",
        "AGPL-3.0",
        "https://signal.org/",
    ),
    libre(
        "thunderbird",
        "Thunderbird",
        "Correo, calendario y contactos (en inglés)",
        "MPL-2.0",
        "https://www.thunderbird.net/",
    ),
    libre(
        "vlc",
        "VLC",
        "Reproductor de vídeo y audio",
        "GPL-2.0",
        "https://www.videolan.org/vlc/",
    ),
    libre(
        "wireshark-app",
        "Wireshark",
        "Analizador del tráfico de red",
        "GPL-2.0",
        "https://www.wireshark.org/",
    ),
    libre(
        "zotero",
        "Zotero",
        "Gestor de bibliografía y referencias",
        "AGPL-3.0",
        "https://www.zotero.org/",
    ),
];

/// Un juego de la lista: el programa, su género y con qué licencia van los gráficos y el sonido, que
/// casi nunca es la del código.
struct Jugable {
    libre: Libre,
    genero: &'static str,
    graficos: &'static str,
}

/// Comprobados el 23-dic-2026: `dmg` o `zip` con SHA-256 y las licencias que declara cada proyecto en
/// su repositorio. Fuera los que piden los datos de un juego comercial (OpenRA, OpenMW, VCMI) y los que
/// Homebrew ha retirado.
const JUEGOS: [Jugable; 8] = [
    Jugable {
        libre: libre(
            "0-ad",
            "0 A.D.",
            "Estrategia histórica en tiempo real",
            "GPL-2.0-or-later",
            "https://play0ad.com/",
        ),
        genero: "Estrategia",
        graficos: "CC BY-SA 3.0",
    },
    Jugable {
        libre: libre(
            "ddnet",
            "DDNet",
            "Plataformas cooperativo en línea, derivado de Teeworlds",
            "Zlib",
            "https://ddnet.org/",
        ),
        genero: "Plataformas",
        graficos: "CC BY-SA 3.0",
    },
    Jugable {
        libre: libre(
            "flightgear",
            "FlightGear",
            "Simulador de vuelo",
            "GPL-2.0-or-later",
            "https://www.flightgear.org/",
        ),
        genero: "Simulación",
        graficos: "",
    },
    Jugable {
        libre: libre(
            "luanti",
            "Luanti",
            "Mundos de bloques para explorar y construir (antes Minetest)",
            "LGPL-2.1-or-later",
            "https://www.luanti.org/",
        ),
        genero: "Construcción",
        graficos: "CC BY-SA 3.0",
    },
    Jugable {
        libre: libre(
            "openttd",
            "OpenTTD",
            "Juego de gestión de transportes",
            "GPL-2.0",
            "https://www.openttd.org/",
        ),
        genero: "Gestión",
        graficos: "GPL-2.0 (OpenGFX)",
    },
    Jugable {
        libre: libre(
            "shattered-pixel-dungeon",
            "Shattered Pixel Dungeon",
            "Mazmorras por turnos que cambian en cada partida",
            "GPL-3.0",
            "https://shatteredpixel.com/",
        ),
        genero: "Rol",
        graficos: "",
    },
    Jugable {
        libre: libre(
            "supertuxkart",
            "SuperTuxKart",
            "Carreras de karts",
            "GPL-3.0-or-later",
            "https://supertuxkart.net/",
        ),
        genero: "Carreras",
        graficos: "Varias libres: GPL, CC BY y CC BY-SA",
    },
    Jugable {
        libre: libre(
            "the-battle-for-wesnoth",
            "The Battle for Wesnoth",
            "Estrategia por turnos en un mundo de fantasía",
            "GPL-2.0-or-later",
            "https://www.wesnoth.org/",
        ),
        genero: "Estrategia",
        graficos: "",
    },
];

/// El motor que abre las aventuras gráficas clásicas: lo publica su equipo y
/// Homebrew da su dirección y su huella.
#[must_use]
pub fn motor_scummvm() -> Proyecto {
    proyecto(&libre(
        "scummvm-app",
        "ScummVM",
        "Abre aventuras gráficas clásicas",
        "GPL-3.0-or-later",
        "https://www.scummvm.org/",
    ))
}

/// Cómo llama Homebrew a cada macOS.
const SISTEMAS: [(u32, &str); 7] = [
    (27, "golden_gate"),
    (26, "tahoe"),
    (15, "sequoia"),
    (14, "sonoma"),
    (13, "ventura"),
    (12, "monterey"),
    (11, "big_sur"),
];

/// ¿Vale este `cask` para un Mac con Apple Silicon y ese macOS? Homebrew lo dice de los dos: los sistemas
/// que admite y si le hace falta Rosetta. De un sistema que no se conoce, solo se sabe que es para Mac.
pub fn encaje(cuerpo: &str, macos: Option<u32>) -> Encaje {
    let Ok(v) = ficha(cuerpo) else {
        return Encaje::NoConsta;
    };
    let suyo = SISTEMAS
        .iter()
        .find(|(n, _)| Some(*n) == macos)
        .map(|(_, nombre)| format!("arm64_{nombre}"));
    let (Some(suyo), Some(admite)) = (suyo, v["supported_platforms"].as_array()) else {
        return Encaje::SegunSuAutor;
    };
    let admitido = admite.iter().any(|a| a.as_str() == Some(suyo.as_str()));
    let nativo = v["caveats_rosetta"].is_null();
    match (admitido, nativo) {
        (true, true) => Encaje::Funciona,
        (true, false) => Encaje::SegunSuAutor,
        (false, _) => Encaje::No,
    }
}

/// El género de un juego de la lista y la licencia de sus gráficos, si no es la del código.
#[must_use]
pub fn de_juego(token: &str) -> Option<(&'static str, Option<&'static str>)> {
    let j = JUEGOS.iter().find(|j| j.libre.token == token)?;
    Some((j.genero, Some(j.graficos).filter(|g| !g.is_empty())))
}

/// El juego de la lista que se llama así, sin contar mayúsculas: hay uno para Mac.
#[must_use]
pub fn juego_llamado(titulo: &str) -> Option<&'static str> {
    let buscado = titulo.trim().to_lowercase();
    JUEGOS
        .iter()
        .map(|j| j.libre.nombre)
        .find(|n| n.to_lowercase() == buscado)
}

/// Los juegos de la lista que responden a todas las palabras.
#[must_use]
pub fn rutas_de_juegos(texto: &str) -> Vec<String> {
    let palabras = crate::rank::palabras_clave(texto);
    if palabras.is_empty() {
        return Vec::new();
    }
    JUEGOS
        .iter()
        .filter(|j| {
            let l = &j.libre;
            let pajar = llano(&format!(
                "{} {} {} {}",
                l.token, l.nombre, l.descripcion, j.genero
            ));
            crate::adaptadores::comunes::contiene_todos(&pajar, &palabras)
        })
        .map(|j| ruta(j.libre.token))
        .collect()
}

/// Fichas que se piden como mucho por búsqueda.
const MAXIMO: usize = 8;

/// En minúsculas y sin tildes: «video» encuentra «vídeo».
fn llano(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            otro => otro,
        })
        .collect()
}

fn ruta(token: &str) -> String {
    format!("/api/cask/{token}.json")
}

/// Una ficha por programa de la lista que responde a todas las palabras; ninguna si nada responde.
#[must_use]
pub fn rutas_busqueda(texto: &str) -> Vec<String> {
    let palabras: Vec<String> = texto.split_whitespace().map(llano).collect();
    if palabras.is_empty() {
        return Vec::new();
    }
    LIBRES
        .iter()
        .filter(|l| {
            let pajar = llano(&format!("{} {} {}", l.token, l.nombre, l.descripcion));
            palabras.iter().all(|p| pajar.contains(p.as_str()))
        })
        .take(MAXIMO)
        .map(|l| ruta(l.token))
        .collect()
}

pub(crate) fn ruta_version(p: &Proyecto) -> String {
    ruta(&p.id)
}

fn ficha(cuerpo: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("homebrew: {e}"))?;
    if v["token"].is_string() {
        Ok(v)
    } else {
        Err("homebrew: respuesta sin ficha".to_owned())
    }
}

/// El archivo de la ficha, si se puede instalar y comprobar: nada retirado ni sin huella.
fn adjunto(v: &Value) -> Option<Adjunto> {
    if v["deprecated"] == Value::Bool(true) || v["disabled"] == Value::Bool(true) {
        return None;
    }
    // La dirección principal es la de Apple Silicon con el macOS más nuevo.
    let url = v["url"].as_str()?;
    let sha256 = v["sha256"]
        .as_str()
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
        return None;
    }
    let ultimo = url.split(['?', '#']).next()?.rsplit('/').next()?;
    let nombre = ultimo.replace("%20", " ");
    let minusculas = nombre.to_ascii_lowercase();
    if !(minusculas.ends_with(".dmg") || minusculas.ends_with(".zip"))
        || nombre.contains('\\')
        || nombre.chars().any(char::is_control)
    {
        return None;
    }
    Some(Adjunto {
        nombre,
        url: url.to_owned(),
        tamano: None,
        sha256: Some(sha256.to_ascii_lowercase()),
        git: None,
    })
}

/// La ficha de un programa de la lista, si hoy se puede instalar.
pub(crate) fn parse_busqueda(cuerpo: &str) -> Result<Vec<Proyecto>, String> {
    let v = ficha(cuerpo)?;
    let suyo = |l: &&Libre| v["token"].as_str() == Some(l.token);
    let Some(l) = LIBRES
        .iter()
        .chain(JUEGOS.iter().map(|j| &j.libre))
        .find(suyo)
    else {
        return Ok(Vec::new());
    };
    if adjunto(&v).is_none() {
        return Ok(Vec::new());
    }
    Ok(vec![proyecto(l)])
}

fn proyecto(l: &Libre) -> Proyecto {
    let dominio = l
        .web
        .trim_start_matches("https://")
        .trim_start_matches("www.")
        .split('/')
        .next()
        .unwrap_or_default();
    Proyecto {
        forja: SourceKind::Homebrew,
        id: l.token.to_owned(),
        autor: dominio.to_owned(),
        nombre: l.nombre.to_owned(),
        descripcion: l.descripcion.to_owned(),
        estrellas: 0,
        licencia: Some(l.licencia.to_owned()),
        lenguaje: None,
        actualizado: None,
        archivado: false,
        web: l.web.to_owned(),
        rama: String::new(),
    }
}

pub(crate) fn parse_version(cuerpo: &str) -> Result<Option<Version>, String> {
    let v = ficha(cuerpo)?;
    // «3.0.24,7»: tras la coma va un número interno.
    let etiqueta = limpio(
        v["version"]
            .as_str()
            .unwrap_or_default()
            .split(',')
            .next()
            .unwrap_or_default(),
    );
    Ok(adjunto(&v).map(|a| Version {
        etiqueta,
        fecha: None,
        archivos: vec![a],
    }))
}

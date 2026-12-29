//! Las aplicaciones de Android que su autor publica en GitHub. Solo las de licencia libre y con un `.apk` en su última
//! versión: lo que no lo trae habría que compilarlo.
//!
//! Aquí nadie ha revisado nada, a diferencia de F-Droid: lo que hay para comprobar un archivo es la huella que da GitHub,
//! la que publique su autor y, si la hay, su firma.

use crate::abierto::{self, Adjunto, Proyecto, Version};
use crate::adaptadores::comunes::recortado;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::rank;
use crate::source::SourceKind;

/// Versiones retocadas de aplicaciones de pago o ajenas.
const RETOCADAS: [&str; 9] = [
    "cracked", "crack", "modded", "patched", "unlocked", "modapk", "apkmod", "nulled", "pirated",
];

/// Lo que va en un `.apk` que no es para usar en un teléfono.
const NO_ES_PARA_USAR: [&str; 7] = [
    "debug",
    "androidtest",
    "instrumentation",
    "unsigned",
    "unaligned",
    "benchmark",
    "test",
];

/// Lo que se le pregunta a GitHub.
#[must_use]
pub fn ruta(texto: &str) -> String {
    // GitHub contesta un error a una pregunta larga.
    let q = encode_component(recortado(texto, 120));
    format!("/search/repositories?q={q}+topic:android+fork:false&per_page=30")
}

/// Los proyectos libres de una respuesta: primero los que más se parecen a lo buscado y, al final, los abandonados.
///
/// # Errors
/// Si la respuesta no se entiende.
pub fn proyectos(cuerpo: &str, texto: &str) -> Result<Vec<Proyecto>, String> {
    let mut hay: Vec<Proyecto> = abierto::parse_busqueda(SourceKind::GitHub, cuerpo)?
        .into_iter()
        .filter(|p| p.licencia.is_some() && !es_retocada(p))
        .collect();
    // Los que su autor ya no mantiene, al final.
    hay.sort_by_key(|p| {
        let puntos = (abierto::puntuar(p, texto) * 1e6) as i64;
        (p.archivado, std::cmp::Reverse(puntos))
    });
    Ok(hay)
}

fn es_retocada(p: &Proyecto) -> bool {
    let dice = rank::tokens(&format!("{} {}", p.nombre, p.descripcion));
    dice.iter().any(|t| RETOCADAS.contains(&t.as_str()))
        || dice
            .windows(2)
            .any(|par| par[0] == "mod" && par[1] == "apk")
}

/// `autor/nombre` de la dirección de un proyecto en GitHub, en minúsculas.
#[must_use]
pub fn repositorio_de(url: &str) -> Option<String> {
    let ruta = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))?;
    let ruta = ruta.strip_prefix("www.").unwrap_or(ruta);
    let mut partes = ruta.strip_prefix("github.com/")?.split(['/', '?', '#']);
    let autor = partes.next().filter(|p| !p.is_empty())?;
    let nombre = partes.next()?;
    let nombre = nombre.strip_suffix(".git").unwrap_or(nombre);
    (!nombre.is_empty()).then(|| format!("{autor}/{nombre}").to_lowercase())
}

/// El `.apk` que va en casi cualquier teléfono: el que vale para todos o, si no lo hay, el de 64 bits.
#[must_use]
pub fn apk(version: &Version) -> Option<&Adjunto> {
    let mut mejor: Option<(i32, &Adjunto)> = None;
    for a in &version.archivos {
        // A igualdad, el primero.
        if let Some(puntos) = puntos(&a.nombre)
            && mejor.is_none_or(|(antes, _)| puntos > antes)
        {
            mejor = Some((puntos, a));
        }
    }
    mejor.map(|(_, a)| a)
}

fn puntos(nombre: &str) -> Option<i32> {
    let nombre = nombre.to_lowercase();
    let dice = rank::tokens(nombre.strip_suffix(".apk")?);
    let hay = |cuales: &[&str]| dice.iter().any(|t| cuales.contains(&t.as_str()));
    if hay(&NO_ES_PARA_USAR) {
        return None;
    }
    let procesador = if hay(&["universal", "all"]) {
        30
    } else if hay(&["arm64", "aarch64"]) {
        20
    } else if hay(&["armeabi", "armv7", "armv7a", "arm", "v7a"]) {
        10
    } else if hay(&["x86", "x64", "i686", "amd64"]) {
        0
    } else {
        25
    };
    let de_otro_aparato = i32::from(hay(&["wear", "wearos", "tv", "automotive"])) * 12;
    let de_prueba = i32::from(hay(&["nightly", "beta", "alpha", "preview"])) * 3;
    Some(procesador - de_otro_aparato - de_prueba)
}

/// La firma suelta que su autor publica junto a ese archivo.
#[must_use]
pub fn firma<'v>(version: &'v Version, apk: &Adjunto) -> Option<&'v Adjunto> {
    [".asc", ".sig", ".minisig"].iter().find_map(|fin| {
        let suya = format!("{}{fin}", apk.nombre);
        version.archivos.iter().find(|a| a.nombre == suya)
    })
}

/// Dónde publica su autor la huella, si GitHub no la da: en un archivo propio o en una lista.
#[must_use]
pub fn sumas<'v>(version: &'v Version, apk: &Adjunto) -> Option<&'v Adjunto> {
    /// Una lista de huellas ocupa poco: lo demás no lo es.
    const TOPE: u64 = 256 * 1024;
    let suya = [".sha256", ".sha256sum"].map(|fin| format!("{}{fin}", apk.nombre).to_lowercase());
    let es_suya = |a: &&Adjunto| suya.contains(&a.nombre.to_lowercase());
    let es_lista = |a: &&Adjunto| {
        matches!(
            a.nombre.to_lowercase().as_str(),
            "sha256sums"
                | "sha256sums.txt"
                | "sha256sum.txt"
                | "checksums.txt"
                | "checksums.sha256"
        )
    };
    let archivos = || {
        let cabe = |a: &&Adjunto| a.tamano.is_none_or(|t| t <= TOPE);
        version.archivos.iter().filter(cabe)
    };
    archivos()
        .find(es_suya)
        .or_else(|| archivos().find(es_lista))
}

/// La huella de `archivo` en lo que publica su autor. Un archivo con una sola huella y sin nombre habla de él.
#[must_use]
pub fn huella_en(sumas: &str, archivo: &str) -> Option<String> {
    let huella = |linea: &str| {
        linea
            .split_whitespace()
            .find(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
    };
    let lo_nombra = |linea: &&str| {
        linea
            .split_whitespace()
            .any(|t| t.trim_start_matches(['*', '(']).trim_end_matches(')') == archivo)
    };
    if let Some(suya) = sumas.lines().find(lo_nombra) {
        return huella(suya);
    }
    let mut con_algo = sumas.lines().filter(|l| !l.trim().is_empty());
    let (unica, otra) = (con_algo.next()?.trim(), con_algo.next());
    (otra.is_none() && !unica.contains(char::is_whitespace)).then(|| huella(unica))?
}

/// La fila de un proyecto con lo que se baja de él. Nada si su última versión no trae un `.apk`.
#[must_use]
pub fn resultado(p: &Proyecto, version: &Version) -> Option<SearchHit> {
    let archivo = apk(version)?;
    let numero = version.etiqueta.trim_start_matches(['v', 'V']);
    let mut titulo = format!("{} {numero}", nombre(&p.nombre));
    if !p.descripcion.is_empty() {
        titulo = format!("{titulo} — {}", p.descripcion);
    }
    let mut hit = crate::adaptadores::resultado(SourceKind::GitHub, Category::Android, titulo);
    hit.category_code = Some("apk".to_owned());
    hit.descarga_directa = Some(archivo.url.clone());
    hit.size = archivo.tamano;
    hit.added = version.fecha;
    hit.file_count = Some(1);
    hit.source_url = Some(p.web.clone());
    hit.procedencia.autor = Some(p.autor.clone());
    hit.procedencia.licencia.clone_from(&p.licencia);
    hit.procedencia.huella.clone_from(&archivo.sha256);
    hit.procedencia.firma = firma(version, archivo).map(|a| a.nombre.clone());
    hit.procedencia.codigo = Some(p.web.clone());
    hit.procedencia.estrellas = Some(p.estrellas);
    hit.procedencia.abandonado = p.archivado;
    Some(hit)
}

/// «deltachat-android» es «deltachat»: que es de Android ya se sabe.
fn nombre(repositorio: &str) -> String {
    let palabras: Vec<&str> = repositorio
        .split(['-', '_'])
        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("android"))
        .collect();
    if palabras.is_empty() {
        repositorio.to_owned()
    } else {
        palabras.join(" ")
    }
}

/// ¿Es la misma aplicación que da un catálogo de Android?
#[must_use]
pub fn ya_esta(hit: &SearchHit, repositorios: &std::collections::HashSet<String>) -> bool {
    hit.source == SourceKind::GitHub
        && hit.category == Category::Android
        && hit
            .procedencia
            .codigo
            .as_deref()
            .and_then(repositorio_de)
            .is_some_and(|r| repositorios.contains(&r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(nombres: &[&str]) -> Version {
        Version {
            etiqueta: "v1.2.0".to_owned(),
            fecha: Some(1_790_000_000),
            archivos: nombres
                .iter()
                .map(|n| Adjunto {
                    nombre: (*n).to_owned(),
                    url: format!(
                        "https://github.com/ana/faro-android/releases/download/v1.2.0/{n}"
                    ),
                    tamano: Some(1_000),
                    sha256: None,
                    git: None,
                })
                .collect(),
        }
    }

    #[test]
    fn se_baja_el_que_va_en_cualquier_telefono() {
        for (nombres, suyo) in [
            (
                &[
                    "faro-x86_64.apk",
                    "faro-arm64-v8a.apk",
                    "faro-universal.apk",
                ][..],
                "faro-universal.apk",
            ),
            (
                &["faro-armeabi-v7a.apk", "faro-arm64-v8a.apk", "faro-x86.apk"],
                "faro-arm64-v8a.apk",
            ),
            (&["faro-debug.apk", "faro.apk", "faro-wear.apk"], "faro.apk"),
            (
                &["faro-tv-universal.apk", "faro-1.2.0.apk"],
                "faro-1.2.0.apk",
            ),
        ] {
            let v = version(nombres);
            assert_eq!(
                apk(&v).map(|a| a.nombre.as_str()),
                Some(suyo),
                "{nombres:?}"
            );
        }
        for nombres in [&["faro.aab", "faro.apk.asc"][..], &["faro-debug.apk"], &[]] {
            assert_eq!(apk(&version(nombres)), None, "{nombres:?}");
        }
    }

    #[test]
    fn la_firma_y_la_huella_son_las_de_ese_archivo() {
        let v = version(&[
            "faro.apk",
            "otro.apk.asc",
            "faro.apk.asc",
            "SHA256SUMS",
            "faro.apk.sha256",
        ]);
        let suyo = apk(&v).expect("hay uno");
        assert_eq!(
            firma(&v, suyo).map(|a| a.nombre.as_str()),
            Some("faro.apk.asc")
        );
        assert_eq!(
            sumas(&v, suyo).map(|a| a.nombre.as_str()),
            Some("faro.apk.sha256")
        );
        let (una, otra) = ("a".repeat(64), "b".repeat(64));
        let lista = format!("{una}  otro.apk\n{otra} *faro.apk\n");
        assert_eq!(huella_en(&lista, "faro.apk"), Some(otra.clone()));
        assert_eq!(
            huella_en(&format!("SHA256 (faro.apk) = {otra}"), "faro.apk"),
            Some(otra)
        );
        assert_eq!(
            huella_en(&format!("{una}\n"), "faro.apk"),
            Some(una.clone())
        );
        // Una lista que no lo nombra no dice nada de él.
        assert_eq!(huella_en(&format!("{una}  otro.apk"), "faro.apk"), None);
        assert_eq!(huella_en("", "faro.apk"), None);
    }

    #[test]
    fn solo_lo_libre_y_sin_retocar() {
        let uno = |nombre: &str, descripcion: &str, licencia: Option<&str>, archivado: bool| {
            serde_json::json!({
                "full_name": format!("ana/{nombre}"),
                "description": descripcion,
                "stargazers_count": 10,
                "license": licencia.map(|l| serde_json::json!({"spdx_id": l})),
                "archived": archivado,
                "default_branch": "main",
            })
        };
        let cuerpo = serde_json::json!({"items": [
            uno("faro-android", "Un lector de mareas", Some("GPL-3.0"), false),
            uno("faro-sin-licencia", "Un lector", None, false),
            uno("faro-propio", "Un lector", Some("NOASSERTION"), false),
            uno("faro-viejo", "Un lector", Some("MIT"), true),
            uno("faro-premium", "Faro unlocked", Some("MIT"), false),
            uno("faro-pro", "Faro Pro MOD APK", Some("MIT"), false),
        ]})
        .to_string();
        let hay = proyectos(&cuerpo, "faro").expect("se entiende");
        let nombres: Vec<&str> = hay.iter().map(|p| p.nombre.as_str()).collect();
        assert_eq!(nombres, ["faro-android", "faro-viejo"]);
        let v = version(&["faro.apk", "faro.apk.asc"]);
        let hit = resultado(&hay[0], &v).expect("trae un apk");
        assert_eq!(hit.title, "faro 1.2.0 — Un lector de mareas");
        assert_eq!(hit.procedencia.licencia.as_deref(), Some("GPL-3.0"));
        assert_eq!(hit.procedencia.firma.as_deref(), Some("faro.apk.asc"));
        assert_eq!(hit.procedencia.estrellas, Some(10));
        assert!(!hit.procedencia.abandonado);
        let viejo = resultado(&hay[1], &v).expect("también se da");
        assert!(viejo.procedencia.abandonado);
        assert!(ya_esta(&hit, &["ana/faro-android".to_owned()].into()));
        assert!(!ya_esta(&hit, &["ana/faro".to_owned()].into()));
        assert_eq!(resultado(&hay[0], &version(&["faro.aab"])), None);
        assert!(proyectos(r#"{"message":"API rate limit exceeded"}"#, "faro").is_err());
    }

    #[test]
    fn el_repositorio_se_reconoce_como_se_escriba() {
        for url in [
            "https://github.com/Ana/Faro",
            "https://github.com/ana/faro/",
            "http://www.github.com/ana/faro.git",
            "https://github.com/ana/faro/tree/main/app",
        ] {
            assert_eq!(repositorio_de(url).as_deref(), Some("ana/faro"), "{url}");
        }
        for url in [
            "https://gitlab.com/ana/faro",
            "https://github.com/ana",
            "https://github.com/",
            "",
        ] {
            assert_eq!(repositorio_de(url), None, "{url}");
        }
    }
}

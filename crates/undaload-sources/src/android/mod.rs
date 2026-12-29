//! Aplicaciones libres para Android, de F-Droid y de `IzzyOnDroid`. Cada repositorio publica un índice
//! firmado: se comprueba la firma, el índice con su huella y, al bajar, cada APK con la suya.
//!
//! Funciones puras: la red la pone quien llama.

mod firma;
pub mod github;

use std::collections::BTreeMap;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::caratulas::admitida;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::procedencia::huella;
use crate::rank::{palabras_clave, plegar};
use crate::source::SourceKind;

pub use firma::entrada_firmada;

/// Un repositorio con índice firmado.
#[derive(Clone, Copy, Debug)]
pub struct Repositorio {
    /// Qué fuente es.
    pub fuente: SourceKind,
    /// Servidor.
    pub base: &'static str,
    /// Carpeta del repositorio dentro de él.
    pub ruta: &'static str,
    /// SHA-256 del certificado con el que firma, como lo publica su web.
    pub certificado: &'static str,
    /// Página de cada aplicación, a falta de su identificador.
    web: &'static str,
}

/// Huellas tomadas el 23-dic-2026 de la documentación de F-Droid y de la ficha del repositorio de
/// `IzzyOnDroid`.
pub const REPOSITORIOS: [Repositorio; 2] = [
    Repositorio {
        fuente: SourceKind::Fdroid,
        base: "https://f-droid.org",
        ruta: "/repo",
        certificado: "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab",
        web: "https://f-droid.org/es/packages/",
    },
    Repositorio {
        fuente: SourceKind::IzzyOnDroid,
        base: "https://apt.izzysoft.de",
        ruta: "/fdroid/repo",
        certificado: "3bf0d6abfeae2f401707b6d966be743bf0eee49c2561b9ba39073711f628937a",
        web: "https://apt.izzysoft.de/fdroid/index/apk/",
    },
];

/// El repositorio de esa fuente.
#[must_use]
pub fn repositorio(fuente: SourceKind) -> Option<&'static Repositorio> {
    REPOSITORIOS.iter().find(|r| r.fuente == fuente)
}

/// Lo que ocupa como mucho un índice: el de F-Droid ronda los 80 MB.
pub const TOPE_INDICE: usize = 128 * 1024 * 1024;

/// Un índice más viejo que esto es de un espejo parado, o uno antiguo servido a propósito.
const CADUCA: i64 = 60 * 24 * 60 * 60;

/// El índice que dice la entrada firmada.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Indice {
    /// Ruta dentro del repositorio.
    pub name: String,
    /// Su SHA-256.
    pub sha256: String,
}

#[derive(Deserialize)]
struct Entrada {
    timestamp: i64,
    index: Indice,
}

/// Qué índice toca bajar, si la entrada está bien firmada y es reciente.
///
/// # Errors
/// Si la firma no vale, el índice es antiguo o nombra un archivo raro.
pub fn indice(jar: &[u8], repositorio: &Repositorio, ahora: i64) -> Result<Indice, String> {
    let entrada = entrada_firmada(jar, repositorio.certificado)?;
    let entrada: Entrada =
        serde_json::from_slice(&entrada).map_err(|_| "El índice no se entiende".to_owned())?;
    if ahora - entrada.timestamp / 1000 > CADUCA {
        return Err("El índice publicado es demasiado antiguo".to_owned());
    }
    let nombre = entrada.index.name.trim_start_matches('/');
    let sano = !nombre.is_empty()
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    let suma = huella(&entrada.index.sha256).filter(|h| h.len() == 64);
    match suma {
        Some(sha256) if sano => Ok(Indice {
            name: format!("/{nombre}"),
            sha256,
        }),
        _ => Err("El índice no se entiende".to_owned()),
    }
}

/// Una aplicación, con lo que se enseña de ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aplicacion {
    id: String,
    nombre: String,
    resumen: String,
    autor: Option<String>,
    licencia: Option<String>,
    /// Dónde está su código.
    codigo: Option<String>,
    icono: Option<String>,
    muestras: Vec<String>,
    version: String,
    archivo: String,
    sha256: String,
    tamano: Option<u64>,
    publicada: Option<i64>,
    /// Nombre, resumen e identificador, plegados para buscar.
    dicho: String,
}

type Traducido = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Archivo {
    name: String,
    sha256: Option<String>,
    size: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Datos {
    name: Traducido,
    summary: Traducido,
    license: Option<String>,
    author_name: Option<String>,
    source_code: Option<String>,
    icon: BTreeMap<String, Archivo>,
    #[serde(default)]
    phone_screenshots: Vec<String>,
    #[serde(default)]
    seven_inch_screenshots: Vec<String>,
    #[serde(default)]
    ten_inch_screenshots: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Manifiesto {
    version_name: Option<String>,
    version_code: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    added: Option<i64>,
    file: Archivo,
    #[serde(default)]
    manifest: Manifiesto,
    #[serde(default)]
    release_channels: Vec<String>,
}

#[derive(Deserialize)]
struct Paquete {
    #[serde(default)]
    metadata: Datos,
    #[serde(default)]
    versions: BTreeMap<String, Version>,
}

#[derive(Deserialize)]
struct Catalogo {
    packages: BTreeMap<String, Paquete>,
}

/// En español si lo hay; si no, en inglés o como venga.
fn elegir<T>(mapa: &BTreeMap<String, T>) -> Option<&T> {
    ["es-ES", "es", "en-US", "en"]
        .iter()
        .find_map(|i| mapa.get(*i))
        .or_else(|| mapa.values().next())
}

/// Un archivo del repositorio con un nombre sin sorpresas: `/a.b_7.apk`.
fn ruta_sana(nombre: &str) -> bool {
    nombre.starts_with('/')
        && nombre.len() <= 200
        && !nombre.contains("..")
        && !nombre.contains("//")
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.+=".contains(&b))
}

/// ¿Es ese el índice que dice la entrada firmada?
#[must_use]
pub fn es_ese(cuerpo: &[u8], sha256: &str) -> bool {
    firma::hex(&Sha256::digest(cuerpo)) == sha256
}

/// Lee un índice que tiene que ser el que dice la entrada firmada.
///
/// # Errors
/// Si no es ese o no se entiende.
pub fn aplicaciones(
    cuerpo: &[u8],
    indice: &Indice,
    repositorio: &Repositorio,
) -> Result<Vec<Aplicacion>, String> {
    if !es_ese(cuerpo, &indice.sha256) {
        return Err("El índice no coincide con el que está firmado".to_owned());
    }
    let catalogo: Catalogo =
        serde_json::from_slice(cuerpo).map_err(|_| "El índice no se entiende".to_owned())?;
    let raiz = format!("{}{}", repositorio.base, repositorio.ruta);
    Ok(catalogo
        .packages
        .into_iter()
        .filter_map(|(id, paquete)| {
            let ultima = paquete
                .versions
                .into_values()
                .filter(|v| v.release_channels.is_empty())
                .max_by_key(|v| v.manifest.version_code)?;
            let sha256 = huella(ultima.file.sha256.as_deref()?).filter(|h| h.len() == 64)?;
            if !ruta_sana(&ultima.file.name) || !ultima.file.name.ends_with(".apk") {
                return None;
            }
            let datos = paquete.metadata;
            let nombre = elegir(&datos.name).cloned().unwrap_or_else(|| id.clone());
            let resumen = elegir(&datos.summary).cloned().unwrap_or_default();
            let icono = elegir(&datos.icon)
                .filter(|a| ruta_sana(&a.name))
                .map(|a| format!("{raiz}{}", a.name))
                .filter(|u| admitida(u));
            let muestras = datos
                .phone_screenshots
                .iter()
                .chain(&datos.seven_inch_screenshots)
                .chain(&datos.ten_inch_screenshots)
                .filter(|ruta| ruta_sana(ruta))
                .map(|ruta| format!("{raiz}{ruta}"))
                .filter(|url| admitida(url))
                .take(12)
                .collect();
            Some(Aplicacion {
                dicho: plegar(&format!("{nombre} {resumen} {id}")),
                version: ultima.manifest.version_name.unwrap_or_default(),
                archivo: format!("{raiz}{}", ultima.file.name),
                sha256,
                tamano: ultima.file.size,
                publicada: ultima.added.map(|a| a / 1000),
                autor: datos.author_name.filter(|a| !a.trim().is_empty()),
                licencia: datos.license.filter(|l| !l.trim().is_empty()),
                codigo: datos
                    .source_code
                    .filter(|url| url.starts_with("https://") && url.len() <= 300),
                icono,
                muestras,
                nombre,
                resumen,
                id,
            })
        })
        .collect())
}

/// Los proyectos de GitHub de los que ya salen estas aplicaciones, como los da [`github::repositorio_de`].
pub fn en_github(apps: &[Aplicacion]) -> impl Iterator<Item = String> {
    apps.iter()
        .filter_map(|a| github::repositorio_de(a.codigo.as_deref()?))
}

/// Cuántas como mucho de una misma búsqueda.
const TOPE: usize = 40;

/// Las que llevan todas las palabras, primero las que las llevan en el nombre.
#[must_use]
pub fn buscar(apps: &[Aplicacion], texto: &str, repositorio: &Repositorio) -> Vec<SearchHit> {
    let palabras = palabras_clave(texto);
    if palabras.is_empty() {
        return Vec::new();
    }
    let lleva = |pajar: &str| crate::adaptadores::contiene_todos(pajar, &palabras);
    let mut encontradas: Vec<&Aplicacion> = apps.iter().filter(|a| lleva(&a.dicho)).collect();
    encontradas.sort_by_cached_key(|a| (!lleva(&a.nombre), a.nombre.to_lowercase(), a.id.clone()));
    encontradas
        .into_iter()
        .take(TOPE)
        .map(|a| {
            // El resumen dice qué es: muchas se llaman de forma que no lo cuenta.
            let mut titulo = format!("{} {}", a.nombre, a.version);
            if !a.resumen.is_empty() {
                titulo = format!("{titulo} — {}", a.resumen);
            }
            let mut hit =
                crate::adaptadores::resultado(repositorio.fuente, Category::Android, titulo);
            hit.category_code = Some("apk".to_owned());
            hit.descarga_directa = Some(a.archivo.clone());
            hit.size = a.tamano;
            hit.added = a.publicada;
            hit.file_count = Some(1);
            hit.source_url = Some(format!("{}{}", repositorio.web, a.id));
            hit.procedencia.autor.clone_from(&a.autor);
            hit.procedencia.licencia.clone_from(&a.licencia);
            hit.procedencia.miniatura.clone_from(&a.icono);
            hit.procedencia.muestras.clone_from(&a.muestras);
            hit.procedencia.huella = Some(a.sha256.clone());
            hit.procedencia.codigo.clone_from(&a.codigo);
            hit
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_fichas_de_ambos_repositorios_conservan_sus_capturas() {
        let body = serde_json::json!({
            "packages": {
                "org.example.preview": {
                    "metadata": {
                        "name": {"en-US": "Preview Example"},
                        "sourceCode": "https://github.com/Ana/Preview",
                        "summary": {"en-US": "Application for screenshot tests"},
                        "phoneScreenshots": ["/org.example.preview/en-US/phone.png"],
                        "sevenInchScreenshots": ["/org.example.preview/en-US/tablet.png"],
                        "tenInchScreenshots": ["https://outside.example/foreign.png"]
                    },
                    "versions": {
                        "1": {
                            "file": {
                                "name": "/org.example.preview_1.apk",
                                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                                "size": 1234
                            },
                            "manifest": {"versionName": "1.0", "versionCode": 1}
                        }
                    }
                }
            }
        })
        .to_string();
        let indice = Indice {
            name: "/index-v1.json".to_owned(),
            sha256: firma::hex(&Sha256::digest(body.as_bytes())),
        };

        for repositorio in &REPOSITORIOS {
            let apps =
                aplicaciones(body.as_bytes(), &indice, repositorio).expect("índice de prueba");
            let hits = buscar(&apps, "preview", repositorio);
            assert_eq!(hits.len(), 1, "{}", repositorio.fuente.id());
            assert_eq!(en_github(&apps).collect::<Vec<_>>(), ["ana/preview"]);
            assert_eq!(
                hits[0].procedencia.muestras,
                [
                    format!(
                        "{}{}/org.example.preview/en-US/phone.png",
                        repositorio.base, repositorio.ruta
                    ),
                    format!(
                        "{}{}/org.example.preview/en-US/tablet.png",
                        repositorio.base, repositorio.ruta
                    )
                ],
                "{}: solo capturas que pertenecen al repositorio",
                repositorio.fuente.id()
            );
        }
    }
}

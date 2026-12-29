//! Sistemas operativos libres, leídos de donde los publica cada proyecto: los torrents oficiales de
//! las distribuciones Linux y las imágenes de `FreeBSD`, `OpenBSD`, `NetBSD` y Haiku, con su huella.
//! En la app son una sola fuente, «Sistemas», aunque cada uno tiene su servidor y su formato.
//!
//! Se pide el índice de cada uno como mucho una vez al día y el archivo solo al descargar. Donde el
//! servidor oficial de descargas no admite programas (`robots.txt`), la imagen se baja de un espejo
//! que sí y se comprueba con la huella del sitio oficial.

use serde_json::Value;

use crate::category::Category;
use crate::hit::{SearchHit, tokenize};
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{fecha, resultado, texto_json};
use super::rss;

/// Cómo publica una distribución sus torrents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Formato {
    /// Canal RSS con un elemento por torrent.
    Rss,
    /// JSON de versiones de Arch.
    Arch,
    /// Un listado (`SHA256SUMS` o el índice de una carpeta) que nombra los `.torrent`.
    Listado,
    /// Un índice de versiones y, dentro de cada una, su listado.
    Ubuntu,
    /// Lo mismo, donde están las de los demás procesadores. De ellas, las de ARM.
    UbuntuArm,
    /// Un listado de imágenes: el servidor da el torrent añadiendo `.torrent`.
    Suse,
    /// La lista de versiones de `FreeBSD` y, de la que toque, sus sumas.
    FreeBsd,
    /// Las carpetas de `OpenBSD` y, de la más nueva, su `SHA256`.
    OpenBsd,
    /// Las carpetas de imágenes de `NetBSD` y, de la más nueva, su `SHA512`.
    NetBsd,
    /// Las carpetas de Haiku y, de la más nueva, la suma de cada imagen.
    Haiku,
}

impl Formato {
    /// Las que no son Linux solo se preguntan a quien las nombra.
    fn es_linux(self) -> bool {
        !matches!(
            self,
            Self::FreeBsd | Self::OpenBsd | Self::NetBsd | Self::Haiku
        )
    }
}

/// Una distribución: su servidor y lo que hay que pedirle.
#[derive(Debug)]
pub struct Distribucion {
    /// Nombre, como se llama a sí misma.
    pub nombre: &'static str,
    /// Servidor de sus índices.
    pub base: &'static str,
    /// Rutas de partida.
    pub rutas: &'static [&'static str],
    /// Página de descargas, para la persona.
    web: &'static str,
    formato: Formato,
    /// Palabras con las que la persona la nombra.
    claves: &'static [&'static str],
}

/// Comprobadas el 23-dic-2026. Mint se queda fuera: sus direcciones llevan identificadores que
/// cambian.
pub const DISTRIBUCIONES: [Distribucion; 11] = [
    Distribucion {
        nombre: "Fedora",
        base: "https://torrent.fedoraproject.org",
        rutas: &["/rss20.xml"],
        web: "https://torrent.fedoraproject.org/",
        formato: Formato::Rss,
        claves: &["fedora"],
    },
    Distribucion {
        nombre: "Debian",
        base: "https://cdimage.debian.org",
        rutas: &[
            "/debian-cd/current/amd64/bt-cd/SHA256SUMS",
            "/debian-cd/current/amd64/bt-dvd/SHA256SUMS",
            "/debian-cd/current/arm64/bt-cd/SHA256SUMS",
            "/debian-cd/current/arm64/bt-dvd/SHA256SUMS",
        ],
        web: "https://www.debian.org/CD/torrent-cd/",
        formato: Formato::Listado,
        claves: &["debian"],
    },
    Distribucion {
        nombre: "Ubuntu",
        base: "https://releases.ubuntu.com",
        rutas: &["/"],
        web: "https://ubuntu.com/download/alternative-downloads",
        formato: Formato::Ubuntu,
        claves: &["ubuntu"],
    },
    // La de ARM, que es la que arranca en un Mac con Apple Silicon, está en otro servidor.
    Distribucion {
        nombre: "Ubuntu",
        base: "https://cdimage.ubuntu.com",
        rutas: &["/ubuntu/releases/"],
        web: "https://ubuntu.com/download/desktop",
        formato: Formato::UbuntuArm,
        claves: &["ubuntu"],
    },
    Distribucion {
        nombre: "Arch Linux",
        base: "https://archlinux.org",
        rutas: &["/releng/releases/json/"],
        web: "https://archlinux.org/download/",
        formato: Formato::Arch,
        claves: &["arch", "archlinux"],
    },
    Distribucion {
        nombre: "openSUSE",
        base: "https://download.opensuse.org",
        rutas: &["/distribution/openSUSE-stable/offline/", "/tumbleweed/iso/"],
        web: "https://get.opensuse.org/",
        formato: Formato::Suse,
        claves: &["opensuse", "suse", "tumbleweed", "leap", "microos"],
    },
    Distribucion {
        nombre: "Kali Linux",
        base: "https://cdimage.kali.org",
        rutas: &["/current/SHA256SUMS"],
        web: "https://www.kali.org/get-kali/",
        formato: Formato::Listado,
        claves: &["kali"],
    },
    Distribucion {
        nombre: "FreeBSD",
        base: "https://www.freebsd.org",
        rutas: &["/releases/"],
        web: "https://www.freebsd.org/where/",
        formato: Formato::FreeBsd,
        claves: &["freebsd", "bsd"],
    },
    Distribucion {
        nombre: "OpenBSD",
        base: "https://cdn.openbsd.org",
        rutas: &["/pub/OpenBSD/"],
        web: "https://www.openbsd.org/faq/faq4.html",
        formato: Formato::OpenBsd,
        claves: &["openbsd", "bsd"],
    },
    Distribucion {
        nombre: "NetBSD",
        base: "https://cdn.netbsd.org",
        rutas: &["/pub/NetBSD/images/"],
        web: "https://www.netbsd.org/releases/",
        formato: Formato::NetBsd,
        claves: &["netbsd", "bsd"],
    },
    Distribucion {
        nombre: "Haiku",
        base: "https://ftp.osuosl.org",
        rutas: &["/pub/haiku/"],
        web: "https://www.haiku-os.org/get-haiku/",
        formato: Formato::Haiku,
        claves: &["haiku"],
    },
];

/// El espejo de `FreeBSD` y el de `NetBSD`: sus servidores de descargas no admiten programas.
const ESPEJO_FREEBSD: &str = "https://ftp.lysator.liu.se/pub/FreeBSD/releases/ISO-IMAGES";
const ESPEJO_NETBSD: &str = "https://mirrors.mit.edu/NetBSD/images";

/// A qué distribuciones merece la pena preguntar: a las que nombra la búsqueda; si no nombra
/// ninguna, a todas cuando se piden programas o «linux», y a ninguna en una búsqueda cualquiera.
#[must_use]
pub fn a_preguntar(texto: &str, categoria: Option<Category>) -> Vec<&'static Distribucion> {
    let palabras = tokenize(texto);
    let nombradas: Vec<&Distribucion> = DISTRIBUCIONES
        .iter()
        .filter(|d| palabras.iter().any(|p| d.claves.contains(&p.as_str())))
        .collect();
    if !nombradas.is_empty() {
        return nombradas;
    }
    if categoria == Some(Category::Programas) || palabras.iter().any(|p| p == "linux") {
        DISTRIBUCIONES
            .iter()
            .filter(|d| d.formato.es_linux())
            .collect()
    } else {
        Vec::new()
    }
}

/// Las rutas que descubre un índice; vacío si la respuesta de `ruta` ya trae los torrents. De
/// Ubuntu se miran la versión más nueva y la última de soporte largo.
#[must_use]
pub fn siguientes(distribucion: &Distribucion, ruta: &str, cuerpo: &str) -> Vec<String> {
    if !distribucion.rutas.contains(&ruta) {
        return Vec::new();
    }
    match distribucion.formato {
        Formato::Ubuntu | Formato::UbuntuArm => {}
        Formato::FreeBsd => return de_freebsd(cuerpo),
        Formato::OpenBsd => {
            return ultima_version(carpetas(cuerpo).filter_map(version))
                .map(|(a, b)| {
                    ["amd64", "arm64"]
                        .map(|m| format!("/pub/OpenBSD/{a}.{b}/{m}/SHA256"))
                        .to_vec()
                })
                .unwrap_or_default();
        }
        Formato::NetBsd => {
            return ultima_version(carpetas(cuerpo).filter_map(version))
                .map(|(a, b)| vec![format!("/pub/NetBSD/images/{a}.{b}/SHA512")])
                .unwrap_or_default();
        }
        Formato::Haiku => {
            return carpetas(cuerpo)
                .filter_map(|c| c.strip_prefix("r1beta")?.parse::<u32>().ok())
                .max()
                .map(|n| {
                    ["x86_64", "x86_gcc2h"]
                        .map(|m| {
                            format!("/pub/haiku/r1beta{n}/haiku-r1beta{n}-{m}-anyboot.iso.sha256")
                        })
                        .to_vec()
                })
                .unwrap_or_default();
        }
        _ => return Vec::new(),
    }
    let mut versiones: Vec<(u32, u32)> = cuerpo
        .split("href=\"")
        .skip(1)
        .filter_map(|resto| {
            let carpeta = resto.split('"').next()?.strip_suffix('/')?;
            let (año, mes) = carpeta.split_once('.')?;
            if año.len() != 2 || mes.len() != 2 {
                return None;
            }
            Some((año.parse().ok()?, mes.parse().ok()?))
        })
        .collect();
    // En el de ARM está también la carpeta de la que aún no ha salido.
    versiones.retain(|v| *v <= hoy());
    versiones.sort_unstable();
    let ultima = versiones.last().copied();
    let larga = versiones
        .iter()
        .rev()
        .find(|(año, mes)| año % 2 == 0 && *mes == 4)
        .copied();
    let mut elegidas: Vec<(u32, u32)> = ultima.into_iter().chain(larga).collect();
    elegidas.dedup();
    elegidas
        .into_iter()
        .map(|(año, mes)| match distribucion.formato {
            Formato::UbuntuArm => format!("/ubuntu/releases/{año:02}.{mes:02}/release/"),
            _ => format!("/{año:02}.{mes:02}/"),
        })
        .collect()
}

/// Año, con sus dos cifras, y mes.
fn hoy() -> (u32, u32) {
    const UN_ANO: f64 = 365.2425 * 86_400.0;
    let desde_1970 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() / UN_ANO);
    let mes = (desde_1970.fract() * 12.0) as u32 + 1;
    ((desde_1970 as u32 + 1970) % 100, mes)
}

/// Las carpetas de un listado de servidor.
fn carpetas(cuerpo: &str) -> impl Iterator<Item = &str> {
    cuerpo
        .split("href=\"")
        .skip(1)
        .filter_map(|resto| resto.split('"').next()?.strip_suffix('/'))
}

/// `15.2` como par de números.
fn version(texto: &str) -> Option<(u32, u32)> {
    let (a, b) = texto.split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn ultima_version(versiones: impl Iterator<Item = (u32, u32)>) -> Option<(u32, u32)> {
    versiones.max()
}

/// Las sumas de la versión más nueva y de la última de la rama anterior, que sigue mantenida.
fn de_freebsd(cuerpo: &str) -> Vec<String> {
    let mut versiones: Vec<(u32, u32)> = cuerpo
        .split("/releases/")
        .skip(1)
        .filter_map(|resto| version(resto.split_once("R/signatures")?.0))
        .collect();
    versiones.sort_unstable();
    let ultima = versiones.last().copied();
    let anterior = ultima.and_then(|(mayor, _)| {
        versiones
            .iter()
            .rev()
            .find(|(a, _)| *a + 1 == mayor)
            .copied()
    });
    ultima
        .into_iter()
        .chain(anterior)
        .flat_map(|(a, b)| {
            ["amd64", "arm64-aarch64"].map(|m| {
                format!(
                    "/releases/{a}.{b}R/checksums/CHECKSUM.SHA256-FreeBSD-{a}.{b}-RELEASE-{m}.asc"
                )
            })
        })
        .collect()
}

/// Las líneas `SHA256 (archivo) = huella` de una lista de sumas.
fn sumas(cuerpo: &str) -> impl Iterator<Item = (&str, String)> {
    cuerpo.lines().filter_map(|linea| {
        let resto = linea.trim().strip_prefix("SHA")?.split_once(" (")?.1;
        let (nombre, suma) = resto.split_once(") = ")?;
        Some((nombre, crate::procedencia::huella(suma)?))
    })
}

/// Las imágenes de instalación de una lista de sumas, con la dirección desde la que se bajan.
fn de_sumas(distribucion: &Distribucion, ruta: &str, cuerpo: &str) -> Vec<SearchHit> {
    let carpeta = ruta.rsplit_once('/').map_or("", |(c, _)| c);
    let version = carpeta.split('/').rev().find(|t| version(t).is_some());
    sumas(cuerpo)
        .filter(|(nombre, _)| es_archivo(nombre))
        .filter_map(|(nombre, suma)| {
            let imagen = nombre.ends_with(".iso") || nombre.ends_with(".img");
            let (titulo, url) = match distribucion.formato {
                Formato::FreeBsd => {
                    let version = nombre.strip_prefix("FreeBSD-")?.split_once('-')?.0;
                    let url = format!("{ESPEJO_FREEBSD}/{version}/{nombre}");
                    (imagen.then(|| nombre.to_owned())?, url)
                }
                Formato::OpenBsd => {
                    let maquina = carpeta.rsplit('/').next()?;
                    let instalable =
                        imagen && (nombre.starts_with("install") || nombre.starts_with("cd"));
                    let url = format!("{}{carpeta}/{nombre}", distribucion.base);
                    let titulo = format!("OpenBSD {} {maquina} · {nombre}", version?);
                    (instalable.then_some(titulo)?, url)
                }
                Formato::NetBsd => {
                    let instalable = nombre.ends_with(".iso")
                        && ["amd64", "evbarm-aarch64", "i386"]
                            .iter()
                            .any(|m| nombre.contains(m));
                    let url = format!("{ESPEJO_NETBSD}/{}/{nombre}", version?);
                    (instalable.then(|| nombre.to_owned())?, url)
                }
                Formato::Haiku => {
                    let url = format!("{}{carpeta}/{nombre}", distribucion.base);
                    (imagen.then(|| nombre.to_owned())?, url)
                }
                _ => return None,
            };
            let mut hit = resultado(SourceKind::Sistemas, Category::Programas, titulo);
            hit.descarga_directa = Some(url);
            hit.procedencia.huella = Some(suma);
            hit.procedencia.autor = Some(distribucion.nombre.to_owned());
            hit.file_count = Some(1);
            hit.source_url = Some(distribucion.web.to_owned());
            hit.trusted = Some(true);
            Some(hit)
        })
        .collect()
}

/// Los torrents de la respuesta a `ruta` que responden a todas las palabras de `texto`, enteras.
pub fn parse(
    distribucion: &Distribucion,
    ruta: &str,
    cuerpo: &str,
    texto: &str,
) -> Result<Vec<SearchHit>, String> {
    let palabras = tokenize(texto);
    if palabras.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = match distribucion.formato {
        Formato::Rss => de_rss(distribucion, cuerpo)?,
        Formato::Arch => de_arch(distribucion, cuerpo)?,
        Formato::Listado | Formato::Ubuntu => {
            let nombres = piezas(cuerpo).filter_map(|p| p.strip_suffix(".torrent"));
            de_nombres(distribucion, ruta, nombres)
        }
        Formato::UbuntuArm => {
            let nombres = piezas(cuerpo).filter_map(|p| p.strip_suffix(".torrent"));
            de_nombres(
                distribucion,
                ruta,
                nombres.filter(|n| n.ends_with("arm64.iso")),
            )
        }
        Formato::Suse => {
            let nombres = piezas(cuerpo)
                .map(|p| p.trim_start_matches("./"))
                // Las de cada compilación duplican las estables y caducan.
                .filter(|p| {
                    p.ends_with(".iso")
                        && !p.contains("Build")
                        && !p.contains("Snapshot")
                        && (p.contains("x86_64") || p.contains("aarch64"))
                });
            de_nombres(distribucion, ruta, nombres)
        }
        Formato::FreeBsd | Formato::OpenBsd | Formato::NetBsd | Formato::Haiku => {
            de_sumas(distribucion, ruta, cuerpo)
        }
    };
    let linux = if distribucion.formato.es_linux() {
        " linux"
    } else {
        ""
    };
    hits.retain(|h| {
        // Las de prueba no son lo que se busca y desaparecen al salir la definitiva.
        if h.title.contains("-beta-") {
            return false;
        }
        let pajar = tokenize(&format!(
            "{} {}{linux} {}",
            distribucion.nombre,
            distribucion.claves.join(" "),
            h.title
        ));
        palabras.iter().all(|p| pajar.contains(p))
    });
    Ok(hits)
}

/// Lo que hay entre espacios, comillas y etiquetas.
fn piezas(cuerpo: &str) -> impl Iterator<Item = &str> {
    cuerpo.split(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>'))
}

/// ¿Es un nombre de archivo sin sorpresas?
fn es_archivo(nombre: &str) -> bool {
    !nombre.is_empty()
        && !nombre.starts_with('.')
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
}

fn de_nombres<'c>(
    distribucion: &Distribucion,
    ruta: &str,
    nombres: impl Iterator<Item = &'c str>,
) -> Vec<SearchHit> {
    // La carpeta del listado es la de sus torrents.
    let carpeta = ruta.rsplit_once('/').map_or("", |(c, _)| c);
    let mut vistos = std::collections::BTreeSet::new();
    nombres
        .filter(|n| es_archivo(n) && vistos.insert(*n))
        .map(|nombre| {
            let url = format!(
                "{}{carpeta}/{}.torrent",
                distribucion.base,
                encode_component(nombre)
            );
            hit(distribucion, nombre.to_owned(), url)
        })
        .collect()
}

fn hit(distribucion: &Distribucion, titulo: String, torrent: String) -> SearchHit {
    let mut hit = resultado(SourceKind::Sistemas, Category::Programas, titulo);
    hit.category_code = Some("linux".to_owned());
    hit.torrent_url = Some(torrent);
    hit.source_url = Some(distribucion.web.to_owned());
    hit.trusted = Some(true);
    hit.procedencia.autor = Some(distribucion.nombre.to_owned());
    hit
}

fn de_rss(distribucion: &Distribucion, cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let propio = format!("{}/", distribucion.base);
    let items = rss::rss_items(cuerpo).map_err(|e| format!("sistemas: {e}"))?;
    Ok(items
        .into_iter()
        .filter_map(|item| {
            let titulo = item.title.trim().to_owned();
            let enlace = item.link.as_deref()?.trim();
            if titulo.is_empty() || !enlace.starts_with(&propio) || !enlace.ends_with(".torrent") {
                return None;
            }
            let mut resultado = hit(distribucion, titulo, enlace.to_owned());
            resultado.added = item.campo("pubdate").and_then(fecha);
            Some(resultado)
        })
        .collect())
}

/// Solo la versión más nueva que sigue publicada: la lista trae años de historia.
fn de_arch(distribucion: &Distribucion, cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("sistemas: {e}"))?;
    let versiones = v["releases"]
        .as_array()
        .ok_or("sistemas: Arch sin versiones")?;
    let ultima = versiones
        .iter()
        .filter(|r| r["available"] == Value::Bool(true))
        .max_by_key(|r| texto_json(&r["release_date"]));
    Ok(ultima
        .and_then(|r| {
            let version = texto_json(&r["version"])?;
            let torrent = texto_json(&r["torrent_url"])
                .filter(|t| t.starts_with('/') && !t.starts_with("//"))?;
            let mut resultado = hit(
                distribucion,
                format!("Arch Linux {version} x86_64"),
                format!("{}{torrent}", distribucion.base),
            );
            resultado.size = r["torrent"]["file_length"].as_u64();
            resultado.added = texto_json(&r["release_date"]).and_then(fecha);
            Some(resultado)
        })
        .into_iter()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La de ARM está en otro servidor, junto a las de los demás procesadores y a la carpeta de la que aún no ha salido.
    #[test]
    fn de_ubuntu_sale_tambien_la_de_arm() {
        let suya = DISTRIBUCIONES
            .iter()
            .find(|d| d.formato == Formato::UbuntuArm)
            .expect("está");
        let indice = r#"<a href="24.04/">24.04/</a><a href="26.04/">26.04/</a><a href="26.10/">26.10/</a><a href="98.04/">98.04/</a>"#;
        assert_eq!(
            siguientes(suya, suya.rutas[0], indice),
            [
                "/ubuntu/releases/26.10/release/",
                "/ubuntu/releases/26.04/release/"
            ]
        );
        let lista = r#"<a href="ubuntu-26.10-desktop-arm64.iso.torrent">x</a>
            <a href="ubuntu-26.10-desktop-riscv64.iso.torrent">x</a>
            <a href="ubuntu-26.10-live-server-arm64+largemem.iso.torrent">x</a>
            <a href="ubuntu-26.10-desktop-amd64v3.iso.torrent">x</a>"#;
        let ruta = "/ubuntu/releases/26.10/release/";
        let hits = parse(suya, ruta, lista, "ubuntu").expect("se entiende");
        let urls: Vec<_> = hits
            .iter()
            .filter_map(|h| h.torrent_url.as_deref())
            .collect();
        assert_eq!(
            urls,
            [
                "https://cdimage.ubuntu.com/ubuntu/releases/26.10/release/ubuntu-26.10-desktop-arm64.iso.torrent"
            ]
        );
    }
}

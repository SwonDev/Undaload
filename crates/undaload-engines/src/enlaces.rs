//! Enlaces públicos de alojamientos que no apuntan al archivo, sino a su página.
//!
//! Convierte el enlace que comparte la gente en la dirección del archivo, con la API pública o el
//! formato documentado de cada sitio: Internet Archive (con espejos), Dropbox, pCloud, Pixeldrain,
//! SourceForge, Codeberg, Gitea, Zenodo, Figshare, Hugging Face, Wikimedia Commons, Google Drive,
//! OneDrive, SharePoint y Box. Las carpetas públicas de Pixeldrain se enumeran archivo a archivo.
//! MEGA se resuelve en `directa`, que mantiene la clave solo en memoria; MediaFire, WeTransfer,
//! GoFile y las carpetas sin lectura pública documentada se dejan para el navegador cuando la casa
//! exige cuenta, una clave de desarrollador o una página web.
//! [`crate::directa`] guarda el enlace original y lo vuelve a resolver en cada intento, porque
//! muchas de estas direcciones caducan.
//!
//! Documentación de referencia:
//! - Internet Archive Metadata API: `https://archive.org/developers/metadata-schema/index.html`
//! - SourceForge Downloading Files: `https://sourceforge.net/p/forge/documentation/Downloading%20Files/`
//! - Gitea / Forgejo API v1 (Codeberg y Gitea): `https://codeberg.org/api/swagger`
//! - Zenodo REST API: `https://developers.zenodo.org/`
//! - Figshare API v2: `https://docs.figshare.com/`
//! - Hugging Face Hub API: `https://huggingface.co/docs/hub/api`
//! - MediaWiki API `prop=imageinfo` (Wikimedia Commons): `https://www.mediawiki.org/wiki/API:Imageinfo`
//! - Descargas y claves de recursos de Google Drive: `https://developers.google.com/drive/api/guides/manage-downloads`
//! - Enlaces compartidos de Dropbox: `https://help.dropbox.com/share/force-download`
//! - Descargas de archivos de Microsoft Graph: `https://learn.microsoft.com/graph/api/driveitem-get-content`
//! - Enlaces compartidos de Box: `https://developer.box.com/guides/shared-links/`
//! - API de Pixeldrain: `https://pixeldrain.com/api`
//! - API de GoFile: `https://gofile.io/api`
//! - API Core de MediaFire: `https://www.mediafire.com/developers/core_api/1.5/getting_started/`
//! - Condiciones de MediaFire: `https://www.mediafire.com/tos`
//!
//! Si el sitio pide un captcha, una contraseña o una cuenta, o ha llegado a su límite, se dice y se
//! para ahí.

use reqwest::Url;
use serde_json::Value;

use crate::directa::{decodificar_porcentaje, nombre_desde_url, sanear_nombre};

/// Tope de espejos devueltos para un mismo archivo.
const MAX_ESPEJOS: usize = 6;

/// Sitio que se sabe resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Alojamiento {
    /// archive.org.
    InternetArchive,
    /// dropbox.com.
    Dropbox,
    /// pcloud.com y pcloud.link.
    Pcloud,
    /// pixeldrain.com.
    Pixeldrain,
    /// sourceforge.net.
    SourceForge,
    /// codeberg.org.
    Codeberg,
    /// gitea.com.
    Gitea,
    /// zenodo.org.
    Zenodo,
    /// figshare.com y subdominios institucionales.
    Figshare,
    /// huggingface.co.
    HuggingFace,
    /// commons.wikimedia.org.
    WikimediaCommons,
    /// Google Drive.
    GoogleDrive,
    /// OneDrive y SharePoint.
    Microsoft,
    /// Box.
    Box,
    /// MediaFire.
    MediaFire,
    /// MEGA.
    Mega,
    /// WeTransfer.
    WeTransfer,
    /// GoFile.
    GoFile,
}

impl Alojamiento {
    /// Nombre para mostrar.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::InternetArchive => "Internet Archive",
            Self::Dropbox => "Dropbox",
            Self::Pcloud => "pCloud",
            Self::Pixeldrain => "Pixeldrain",
            Self::SourceForge => "SourceForge",
            Self::Codeberg => "Codeberg",
            Self::Gitea => "Gitea",
            Self::Zenodo => "Zenodo",
            Self::Figshare => "Figshare",
            Self::HuggingFace => "Hugging Face",
            Self::WikimediaCommons => "Wikimedia Commons",
            Self::GoogleDrive => "Google Drive",
            Self::Microsoft => "OneDrive y SharePoint",
            Self::Box => "Box",
            Self::MediaFire => "MediaFire",
            Self::Mega => "MEGA",
            Self::WeTransfer => "WeTransfer",
            Self::GoFile => "GoFile",
        }
    }
}

/// Archivo que hay detrás de un enlace público.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resuelto {
    /// Sitio que lo aloja.
    pub alojamiento: Alojamiento,
    /// Dirección del archivo. Puede caducar: lo que se guarda es el enlace original.
    pub url: String,
    /// Direcciones alternativas del mismo archivo (espejos), además de `url`.
    pub espejos: Vec<String>,
    /// Nombre, si el sitio lo dice.
    pub nombre: Option<String>,
    /// Tamaño en bytes, si el sitio lo dice.
    pub tamano: Option<u64>,
    /// SHA-256 que publica el sitio.
    pub sha256: Option<String>,
    /// Archivos de una carpeta pública. Cada dirección sigue siendo la compartida original para
    /// que el motor pueda volver a resolverla si caduca.
    pub archivos: Vec<ArchivoCompartido>,
}

/// Un archivo dentro de una carpeta pública.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivoCompartido {
    /// Enlace estable del archivo, no una dirección temporal de descarga.
    pub url: String,
    /// Nombre saneado que se enseñará y guardará.
    pub nombre: String,
    /// Tamaño en bytes, si el alojamiento lo publica.
    pub tamano: Option<u64>,
    /// SHA-256 que publica el alojamiento.
    pub sha256: Option<String>,
}

/// Por qué no se pudo resolver un enlace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FalloEnlace {
    /// Volver a intentarlo no cambia nada.
    Definitivo(String),
    /// El enlace ya no lleva a ningún archivo: hace falta otro.
    Perdido(String),
    /// Un problema de red o del servidor.
    Pasajero(String),
    /// El sitio pide algo de la cuenta de la persona.
    Cuenta(undaload_sources::cuentas::Falta),
}

/// Respuesta de una API: código HTTP y cuerpo.
pub(crate) type Respuesta = (u16, String);

/// Enlace reconocido, con lo que hace falta para preguntar por él.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Enlace {
    Archive {
        id: String,
        archivo: Option<String>,
    },
    Dropbox(String),
    DescargaDirecta {
        alojamiento: Alojamiento,
        url: String,
    },
    DriveArchivo {
        id: String,
        clave_recurso: Option<String>,
    },
    NoDisponible {
        alojamiento: Alojamiento,
        motivo: &'static str,
    },
    Pcloud(String),
    PixeldrainArchivo(String),
    PixeldrainLista(String),
    SourceForge {
        url: String,
        nombre: Option<String>,
    },
    ForjaRaw {
        alojamiento: Alojamiento,
        url: String,
        nombre: Option<String>,
    },
    ForjaRelease {
        alojamiento: Alojamiento,
        host: &'static str,
        owner: String,
        repo: String,
        tag: Option<String>,
    },
    Zenodo {
        id: String,
        archivo: Option<String>,
    },
    Figshare {
        id: String,
        version: Option<String>,
    },
    HuggingFace {
        tipo_api: &'static str,
        prefijo_url: &'static str,
        owner: Option<String>,
        repo: String,
        rev: String,
        ruta: String,
    },
    WikimediaCommons {
        titulo: String,
    },
}

/// ¿Es un enlace de un sitio que se sabe resolver?
#[must_use]
pub fn reconocer(url: &str) -> Option<Alojamiento> {
    Some(match leer(url)? {
        Enlace::Archive { .. } => Alojamiento::InternetArchive,
        Enlace::Dropbox(_) => Alojamiento::Dropbox,
        Enlace::DescargaDirecta { alojamiento, .. } | Enlace::NoDisponible { alojamiento, .. } => {
            alojamiento
        }
        Enlace::DriveArchivo { .. } => Alojamiento::GoogleDrive,
        Enlace::Pcloud(_) => Alojamiento::Pcloud,
        Enlace::PixeldrainArchivo(_) | Enlace::PixeldrainLista(_) => Alojamiento::Pixeldrain,
        Enlace::SourceForge { .. } => Alojamiento::SourceForge,
        Enlace::ForjaRaw { alojamiento, .. } | Enlace::ForjaRelease { alojamiento, .. } => {
            alojamiento
        }
        Enlace::Zenodo { .. } => Alojamiento::Zenodo,
        Enlace::Figshare { .. } => Alojamiento::Figshare,
        Enlace::HuggingFace { .. } => Alojamiento::HuggingFace,
        Enlace::WikimediaCommons { .. } => Alojamiento::WikimediaCommons,
    })
}

fn leer(url: &str) -> Option<Enlace> {
    let url = Url::parse(url.trim()).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|port| port != 443)
    {
        return None;
    }
    let servidor_orig = url.host_str()?;
    let servidor = servidor_orig.strip_prefix("www.").unwrap_or(servidor_orig);
    let partes: Vec<&str> = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    match servidor {
        "archive.org" => {
            let [seccion @ ("details" | "download"), id, resto @ ..] = partes.as_slice() else {
                return None;
            };
            let archivo = (!resto.is_empty()).then(|| decodificar_porcentaje(&resto.join("/")));
            // Una dirección que ya es de un archivo se baja tal cual, también si es una página web.
            if *seccion == "download" && archivo.is_some() {
                return None;
            }
            es_codigo(id).then(|| Enlace::Archive {
                id: (*id).to_owned(),
                archivo,
            })
        }
        "dropbox.com" => {
            if !matches!(partes.first(), Some(&("s" | "sh" | "scl"))) || partes.len() < 3 {
                return None;
            }
            if partes.first() == Some(&"sh") || partes.get(1) == Some(&"fo") {
                return Some(Enlace::NoDisponible {
                    alojamiento: Alojamiento::Dropbox,
                    motivo: "Dropbox comparte una carpeta: ábrela en el navegador de Undaload para elegir sus archivos",
                });
            }
            if partes.first() == Some(&"scl") && partes.get(1) != Some(&"fi") {
                return None;
            }
            let otros: Vec<(String, String)> = url
                .query_pairs()
                .filter(|(clave, _)| clave != "dl" && clave != "raw")
                .map(|(c, v)| (c.into_owned(), v.into_owned()))
                .collect();
            let mut directa = url.clone();
            directa.set_fragment(None);
            directa
                .query_pairs_mut()
                .clear()
                .extend_pairs(otros)
                .append_pair("dl", "1");
            Some(Enlace::Dropbox(directa.into()))
        }
        "drive.google.com" | "docs.google.com" => leer_drive(&url, &partes),
        "1drv.ms" | "onedrive.live.com" => leer_microsoft(&url, Alojamiento::Microsoft),
        h if es_host_sharepoint(h) => leer_microsoft(&url, Alojamiento::Microsoft),
        "box.com" | "app.box.com" => leer_box(&url, &partes),
        "mediafire.com" => {
            if matches!(partes.first(), Some(&("file" | "download"))) {
                Some(Enlace::NoDisponible {
                    alojamiento: Alojamiento::MediaFire,
                    motivo: "MediaFire empieza la descarga gratuita en una página con publicidad; ábrela en el navegador de Undaload para continuar",
                })
            } else {
                None
            }
        }
        "mega.nz" | "mega.co.nz" => {
            if mega_comparte_archivo_o_carpeta(&partes, url.fragment()) {
                // Este lector no tiene el almacén volátil que usa `directa` para descifrar MEGA.
                Some(Enlace::NoDisponible {
                    alojamiento: Alojamiento::Mega,
                    motivo: "MEGA necesita el enlace completo para descifrar; vuelve a pegarlo o ábrelo en el navegador de Undaload",
                })
            } else {
                None
            }
        }
        "wetransfer.com" | "we.tl" => {
            if partes.first() == Some(&"t") || partes.first() == Some(&"downloads") {
                Some(Enlace::NoDisponible {
                    alojamiento: Alojamiento::WeTransfer,
                    motivo: "WeTransfer mantiene la descarga en la página del envío; ábrela en el navegador de Undaload para continuar",
                })
            } else {
                None
            }
        }
        "gofile.io" => {
            if matches!(partes.first(), Some(&("d" | "download"))) {
                Some(Enlace::NoDisponible {
                    alojamiento: Alojamiento::GoFile,
                    motivo: "GoFile no ofrece una forma documentada de preparar el enlace sin cuenta; ábrelo en el navegador de Undaload para continuar",
                })
            } else {
                None
            }
        }
        "u.pcloud.link" | "e.pcloud.link" | "u.pcloud.com" | "e.pcloud.com" | "my.pcloud.com" => {
            // El código va en la consulta o, en los enlaces antiguos, detrás de `#page=publink`.
            let fragmento = url.fragment().unwrap_or_default().to_owned();
            url.query_pairs()
                .find(|(clave, _)| clave == "code")
                .map(|(_, codigo)| codigo.into_owned())
                .or_else(|| {
                    fragmento
                        .split('&')
                        .find_map(|p| p.strip_prefix("code="))
                        .map(str::to_owned)
                })
                .filter(|codigo| es_codigo(codigo))
                .map(Enlace::Pcloud)
        }
        "pixeldrain.com" => match partes.as_slice() {
            ["u", id] | ["api", "file", id] if es_codigo(id) => {
                Some(Enlace::PixeldrainArchivo((*id).to_owned()))
            }
            ["l", id] if es_codigo(id) => Some(Enlace::PixeldrainLista((*id).to_owned())),
            _ => None,
        },
        "sourceforge.net" => leer_sourceforge(&url, &partes),
        "codeberg.org" => leer_forja(Alojamiento::Codeberg, "codeberg.org", &partes),
        "gitea.com" => leer_forja(Alojamiento::Gitea, "gitea.com", &partes),
        "zenodo.org" => leer_zenodo(&partes),
        h if es_host_figshare(h) => leer_figshare(&partes),
        "huggingface.co" => leer_huggingface(&partes),
        "commons.wikimedia.org" => leer_wikimedia_commons(&url, &partes),
        _ => None,
    }
}

fn leer_drive(url: &Url, partes: &[&str]) -> Option<Enlace> {
    let clave_recurso = url
        .query_pairs()
        .find(|(clave, _)| clave == "resourcekey")
        .map(|(_, valor)| valor.into_owned())
        .filter(|clave| es_codigo(clave));
    let archivo = match partes {
        ["file", "d", id, ..] if es_codigo(id) => Some((*id).to_owned()),
        ["uc"] | ["open"] => url
            .query_pairs()
            .find(|(clave, _)| clave == "id")
            .map(|(_, valor)| valor.into_owned())
            .filter(|id| es_codigo(id)),
        ["document", "d", id, ..] if url.host_str() == Some("docs.google.com") && es_codigo(id) => {
            return Some(Enlace::NoDisponible {
                alojamiento: Alojamiento::GoogleDrive,
                motivo: "Ese enlace es un documento de Google y requiere exportarlo en su página; ábrelo en el navegador de Undaload",
            });
        }
        ["drive", "folders", id, ..] | ["drive", "u", "0", "folders", id, ..] if es_codigo(id) => {
            return Some(Enlace::NoDisponible {
                alojamiento: Alojamiento::GoogleDrive,
                motivo: "Google Drive no da una lista pública de carpetas sin una clave de API; ábrela en el navegador de Undaload para elegir archivos",
            });
        }
        _ => None,
    };
    archivo.map(|id| Enlace::DriveArchivo { id, clave_recurso })
}

fn leer_microsoft(url: &Url, alojamiento: Alojamiento) -> Option<Enlace> {
    let id_compartido = url
        .query_pairs()
        .any(|(clave, _)| matches!(clave.as_ref(), "id" | "resid"));
    if url.path() == "/" && !(url.host_str() == Some("onedrive.live.com") && id_compartido) {
        return None;
    }
    let partes: Vec<&str> = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    if partes.first() == Some(&":f:") {
        return Some(Enlace::NoDisponible {
            alojamiento,
            motivo: "SharePoint comparte una carpeta: ábrela en el navegador de Undaload para elegir sus archivos",
        });
    }
    Some(Enlace::DescargaDirecta {
        alojamiento,
        url: con_parametro(url, "download", "1"),
    })
}

fn es_host_sharepoint(host: &str) -> bool {
    host.strip_suffix(".sharepoint.com")
        .is_some_and(|prefijo| !prefijo.is_empty() && !prefijo.contains('.'))
}

fn leer_box(url: &Url, partes: &[&str]) -> Option<Enlace> {
    if !matches!(partes, ["s", id, ..] if es_codigo(id)) {
        return None;
    }
    Some(Enlace::DescargaDirecta {
        alojamiento: Alojamiento::Box,
        url: con_parametro(url, "download", "1"),
    })
}

fn con_parametro(url: &Url, clave: &str, valor: &str) -> String {
    let otros: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k != clave)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut directa = url.clone();
    directa.set_fragment(None);
    directa
        .query_pairs_mut()
        .clear()
        .extend_pairs(otros)
        .append_pair(clave, valor);
    directa.into()
}

fn mega_comparte_archivo_o_carpeta(partes: &[&str], fragmento: Option<&str>) -> bool {
    (matches!(partes.first(), Some(&("file" | "folder")))
        && partes.get(1).is_some_and(|id| es_codigo(id)))
        || (partes.is_empty()
            && fragmento.is_some_and(|f| f.starts_with('!') || f.starts_with('F')))
}

fn leer_sourceforge(url: &Url, partes: &[&str]) -> Option<Enlace> {
    let ["projects", project, "files", resto @ ..] = partes else {
        return None;
    };
    if !es_codigo(project) || resto.is_empty() {
        return None;
    }
    let termina_en_download = resto.last() == Some(&"download");
    if !termina_en_download && url.path().ends_with('/') {
        return None;
    }
    let ruta_archivo = if termina_en_download {
        &resto[..resto.len() - 1]
    } else {
        resto
    };
    if ruta_archivo.is_empty() || !segmentos_ruta_seguros(ruta_archivo) {
        return None;
    }
    let mut directa = Url::parse("https://sourceforge.net/").ok()?;
    {
        let mut segs = directa.path_segments_mut().ok()?;
        segs.pop_if_empty()
            .push("projects")
            .push(project)
            .push("files");
        for seg in ruta_archivo {
            segs.push(&decodificar_porcentaje(seg));
        }
        segs.push("download");
    }
    if let Some((_, mirror)) = url.query_pairs().find(|(k, _)| k == "use_mirror")
        && es_codigo(&mirror)
    {
        directa.query_pairs_mut().append_pair("use_mirror", &mirror);
    }
    let ultimo = decodificar_porcentaje(ruta_archivo.last()?);
    let nombre = (ultimo != "latest" && ultimo.contains('.')).then_some(ultimo);
    Some(Enlace::SourceForge {
        url: directa.into(),
        nombre,
    })
}

fn leer_forja(alojamiento: Alojamiento, host: &'static str, partes: &[&str]) -> Option<Enlace> {
    match partes {
        [
            owner,
            repo,
            "src",
            kind @ ("branch" | "tag" | "commit"),
            reference,
            ruta @ ..,
        ] if es_codigo(owner)
            && es_codigo(repo)
            && es_codigo(reference)
            && !ruta.is_empty()
            && segmentos_ruta_seguros(ruta) =>
        {
            let mut directa = Url::parse(&format!("https://{host}/")).ok()?;
            {
                let mut segs = directa.path_segments_mut().ok()?;
                segs.pop_if_empty()
                    .push(owner)
                    .push(repo)
                    .push("raw")
                    .push(kind)
                    .push(reference);
                for seg in ruta {
                    segs.push(&decodificar_porcentaje(seg));
                }
            }
            let nombre = ruta.last().map(|s| decodificar_porcentaje(s));
            Some(Enlace::ForjaRaw {
                alojamiento,
                url: directa.into(),
                nombre,
            })
        }
        [owner, repo, "releases", "latest"] if es_codigo(owner) && es_codigo(repo) => {
            Some(Enlace::ForjaRelease {
                alojamiento,
                host,
                owner: (*owner).to_owned(),
                repo: (*repo).to_owned(),
                tag: None,
            })
        }
        [owner, repo, "releases", "tag", tag]
            if es_codigo(owner) && es_codigo(repo) && es_codigo(tag) =>
        {
            Some(Enlace::ForjaRelease {
                alojamiento,
                host,
                owner: (*owner).to_owned(),
                repo: (*repo).to_owned(),
                tag: Some((*tag).to_owned()),
            })
        }
        _ => None,
    }
}

fn leer_zenodo(partes: &[&str]) -> Option<Enlace> {
    match partes {
        ["records" | "record", id] if es_digitos(id) => Some(Enlace::Zenodo {
            id: (*id).to_owned(),
            archivo: None,
        }),
        ["records" | "record", id, "files", resto @ ..]
            if es_digitos(id) && !resto.is_empty() && segmentos_ruta_seguros(resto) =>
        {
            let archivo = decodificar_porcentaje(&resto.join("/"));
            Some(Enlace::Zenodo {
                id: (*id).to_owned(),
                archivo: Some(archivo),
            })
        }
        _ => None,
    }
}

fn es_host_figshare(host: &str) -> bool {
    if host == "figshare.com" {
        return true;
    }
    let Some(sub) = host.strip_suffix(".figshare.com") else {
        return false;
    };
    !sub.is_empty()
        && !matches!(sub, "api" | "ndownloader" | "help" | "docs" | "support")
        && sub
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
}

fn leer_figshare(partes: &[&str]) -> Option<Enlace> {
    let ["articles", resto @ ..] = partes else {
        return None;
    };
    // Formatos: /articles/{tipo}/{slug}/{id}[/{version}] o /articles/{slug}/{id}[/{version}].
    match resto {
        [.., id, version] if es_digitos(id) && es_digitos(version) && resto.len() >= 3 => {
            Some(Enlace::Figshare {
                id: (*id).to_owned(),
                version: Some((*version).to_owned()),
            })
        }
        [.., id] if es_digitos(id) && resto.len() >= 2 => Some(Enlace::Figshare {
            id: (*id).to_owned(),
            version: None,
        }),
        _ => None,
    }
}

fn leer_huggingface(partes: &[&str]) -> Option<Enlace> {
    const RESERVADAS: &[&str] = &[
        "api",
        "docs",
        "settings",
        "organizations",
        "login",
        "join",
        "models",
        "datasets",
        "spaces",
        "blog",
        "posts",
        "papers",
        "collections",
    ];
    let (tipo_api, prefijo_url, owner, repo, rev, ruta) = match partes {
        ["datasets", owner, repo, "blob" | "resolve", rev, ruta @ ..] => {
            ("datasets", "datasets/", Some(*owner), *repo, *rev, ruta)
        }
        ["datasets", repo, "blob" | "resolve", rev, ruta @ ..] => {
            ("datasets", "datasets/", None, *repo, *rev, ruta)
        }
        ["spaces", owner, repo, "blob" | "resolve", rev, ruta @ ..] => {
            ("spaces", "spaces/", Some(*owner), *repo, *rev, ruta)
        }
        ["spaces", repo, "blob" | "resolve", rev, ruta @ ..] => {
            ("spaces", "spaces/", None, *repo, *rev, ruta)
        }
        [owner, repo, "blob" | "resolve", rev, ruta @ ..] if !RESERVADAS.contains(owner) => {
            ("models", "", Some(*owner), *repo, *rev, ruta)
        }
        [repo, "blob" | "resolve", rev, ruta @ ..] if !RESERVADAS.contains(repo) => {
            ("models", "", None, *repo, *rev, ruta)
        }
        _ => return None,
    };
    if owner.is_some_and(|o| !es_codigo(o))
        || !es_codigo(repo)
        || !es_codigo(rev)
        || ruta.is_empty()
        || !segmentos_ruta_seguros(ruta)
    {
        return None;
    }
    let ruta_dec: Vec<String> = ruta.iter().map(|s| decodificar_porcentaje(s)).collect();
    Some(Enlace::HuggingFace {
        tipo_api,
        prefijo_url,
        owner: owner.map(str::to_owned),
        repo: repo.to_owned(),
        rev: rev.to_owned(),
        ruta: ruta_dec.join("/"),
    })
}

fn leer_wikimedia_commons(url: &Url, partes: &[&str]) -> Option<Enlace> {
    let raw = match partes {
        ["wiki", titulo] => decodificar_porcentaje(titulo),
        ["w", "index.php"] => url
            .query_pairs()
            .find(|(k, _)| k == "title")
            .map(|(_, v)| v.into_owned())?,
        _ => return None,
    };
    let limpio = raw.trim().replace('_', " ");
    let resto = limpio
        .strip_prefix("File:")
        .or_else(|| limpio.strip_prefix("file:"))
        .or_else(|| limpio.strip_prefix("Image:"))
        .or_else(|| limpio.strip_prefix("image:"))?;
    let resto = resto.trim();
    if resto.is_empty() || resto.chars().any(char::is_control) {
        return None;
    }
    Some(Enlace::WikimediaCommons {
        titulo: format!("File:{resto}"),
    })
}

/// Identificador sin nada que pueda alterar la dirección en la que se mete.
fn es_codigo(texto: &str) -> bool {
    (1..=200).contains(&texto.len())
        && texto
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !texto.starts_with('.')
}

fn es_digitos(texto: &str) -> bool {
    (1..=20).contains(&texto.len()) && texto.bytes().all(|b| b.is_ascii_digit())
}

fn segmentos_ruta_seguros(segmentos: &[&str]) -> bool {
    segmentos.iter().all(|s| {
        let dec = decodificar_porcentaje(s);
        !dec.is_empty()
            && dec != "."
            && dec != ".."
            && !dec.contains('/')
            && !dec.contains('\\')
            && !dec.chars().any(char::is_control)
    })
}

/// Resuelve `url`, preguntando al sitio con `pedir` cuando hace falta.
pub(crate) async fn resolver<P, F>(url: &str, pedir: P) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    match leer(url).ok_or_else(|| definitivo("Ese enlace no es de un sitio conocido"))? {
        Enlace::Archive { id, archivo } => {
            let datos = pedir_json(&pedir, format!("https://archive.org/metadata/{id}")).await?;
            elegir_en_archive(&id, archivo.as_deref(), &datos)
        }
        Enlace::Dropbox(directa) => Ok(Resuelto {
            alojamiento: Alojamiento::Dropbox,
            // El de una carpeta llega comprimido y su nombre lo pone el servidor.
            nombre: nombre_desde_url(&directa).filter(|n| n.contains('.')),
            url: directa,
            espejos: Vec::new(),
            tamano: None,
            sha256: None,
            archivos: Vec::new(),
        }),
        Enlace::DescargaDirecta { alojamiento, url } => Ok(Resuelto {
            alojamiento,
            url,
            espejos: Vec::new(),
            nombre: None,
            tamano: None,
            sha256: None,
            archivos: Vec::new(),
        }),
        Enlace::DriveArchivo { id, clave_recurso } => {
            let mut url =
                Url::parse("https://drive.usercontent.google.com/download").map_err(|e| {
                    definitivo(format!(
                        "La dirección de Google Drive no es válida: {}",
                        crate::fallos::causa(&e)
                    ))
                })?;
            url.query_pairs_mut()
                .append_pair("id", &id)
                .append_pair("export", "download");
            if let Some(clave_recurso) = clave_recurso {
                url.query_pairs_mut()
                    .append_pair("resourcekey", &clave_recurso);
            }
            Ok(Resuelto {
                alojamiento: Alojamiento::GoogleDrive,
                url: url.into(),
                espejos: Vec::new(),
                nombre: None,
                tamano: None,
                sha256: None,
                archivos: Vec::new(),
            })
        }
        Enlace::NoDisponible { motivo, .. } => Err(definitivo(motivo)),
        Enlace::Pcloud(codigo) => resolver_pcloud(&codigo, &pedir).await,
        Enlace::PixeldrainLista(id) => resolver_pixeldrain_lista(&id, &pedir).await,
        Enlace::PixeldrainArchivo(id) => {
            let datos =
                pedir_json(&pedir, format!("https://pixeldrain.com/api/file/{id}/info")).await?;
            leer_pixeldrain(&datos)
        }
        Enlace::SourceForge { url, nombre } => Ok(Resuelto {
            alojamiento: Alojamiento::SourceForge,
            url,
            espejos: Vec::new(),
            nombre,
            tamano: None,
            sha256: None,
            archivos: Vec::new(),
        }),
        Enlace::ForjaRaw {
            alojamiento,
            url,
            nombre,
        } => Ok(Resuelto {
            alojamiento,
            url,
            espejos: Vec::new(),
            nombre,
            tamano: None,
            sha256: None,
            archivos: Vec::new(),
        }),
        Enlace::ForjaRelease {
            alojamiento,
            host,
            owner,
            repo,
            tag,
        } => resolver_forja_release(alojamiento, host, &owner, &repo, tag.as_deref(), &pedir).await,
        Enlace::Zenodo { id, archivo } => resolver_zenodo(&id, archivo.as_deref(), &pedir).await,
        Enlace::Figshare { id, version } => {
            resolver_figshare(&id, version.as_deref(), &pedir).await
        }
        Enlace::HuggingFace {
            tipo_api,
            prefijo_url,
            owner,
            repo,
            rev,
            ruta,
        } => {
            resolver_huggingface(
                tipo_api,
                prefijo_url,
                owner.as_deref(),
                &repo,
                &rev,
                &ruta,
                &pedir,
            )
            .await
        }
        Enlace::WikimediaCommons { titulo } => resolver_wikimedia_commons(&titulo, &pedir).await,
    }
}

fn definitivo(texto: impl Into<String>) -> FalloEnlace {
    FalloEnlace::Definitivo(texto.into())
}

fn perdido(texto: impl Into<String>) -> FalloEnlace {
    FalloEnlace::Perdido(texto.into())
}

/// Pide una dirección de una API y devuelve código HTTP y JSON.
async fn pedir_json_con_estado<P, F>(pedir: &P, url: String) -> Result<(u16, Value), FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let (codigo, cuerpo) = pedir(url).await?;
    if codigo == 429 {
        return Err(FalloEnlace::Pasajero(
            "el sitio ha pedido una pausa y se volverá a intentar".to_owned(),
        ));
    }
    if codigo >= 500 {
        return Err(FalloEnlace::Pasajero(format!(
            "el sitio ha contestado con un error {codigo}"
        )));
    }
    let valor = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
    if matches!(
        valor["error"]["code"].as_str(),
        Some("maxlag" | "ratelimited")
    ) {
        return Err(FalloEnlace::Pasajero(
            "Wikimedia ha pedido una pausa y se volverá a intentar".to_owned(),
        ));
    }
    Ok((codigo, valor))
}

/// Pide una dirección de una API. Un error con JSON se devuelve como tal, porque dice el motivo.
async fn pedir_json<P, F>(pedir: &P, url: String) -> Result<Value, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let (_, datos) = pedir_json_con_estado(pedir, url).await?;
    if datos.is_null() {
        return Err(definitivo("El sitio no ha contestado lo que se esperaba"));
    }
    Ok(datos)
}

fn elegir_en_archive(
    id: &str,
    pedido: Option<&str>,
    datos: &Value,
) -> Result<Resuelto, FalloEnlace> {
    if datos["is_dark"].as_bool() == Some(true) {
        return Err(perdido("Internet Archive ha retirado ese elemento"));
    }
    let Some(archivos) = datos["files"].as_array().filter(|f| !f.is_empty()) else {
        return Err(perdido("Ese elemento no existe en Internet Archive"));
    };
    if datos["metadata"]["access-restricted-item"].as_str() == Some("true") {
        return Err(definitivo(
            "Internet Archive solo presta ese elemento con una cuenta",
        ));
    }
    let nombre = |f: &Value| f["name"].as_str().map(str::to_owned);
    let elegido = match pedido {
        Some(pedido) => archivos
            .iter()
            .find(|f| f["name"].as_str() == Some(pedido))
            .ok_or_else(|| perdido("Ese archivo ya no está en Internet Archive"))?,
        None => {
            // Lo que subió la gente, sin las versiones ni las fichas que genera el sitio.
            let propios: Vec<&Value> = archivos
                .iter()
                .filter(|f| {
                    f["source"].as_str() == Some("original")
                        && f["format"].as_str() != Some("Metadata")
                        && !nombre(f).is_some_and(|n| n.starts_with("__ia_thumb"))
                })
                .collect();
            match propios.as_slice() {
                &[unico] => unico,
                [] => {
                    return Err(definitivo(
                        "Ese elemento de Internet Archive no tiene archivos para descargar",
                    ));
                }
                _ => {
                    return Err(definitivo(
                        "Ese elemento de Internet Archive tiene varios archivos: abre la página y copia el enlace del que quieras",
                    ));
                }
            }
        }
    };
    if elegido["private"].as_str() == Some("true") {
        return Err(definitivo("Internet Archive no deja descargar ese archivo"));
    }
    let nombre =
        nombre(elegido).ok_or_else(|| definitivo("Internet Archive no dice qué archivo es"))?;
    let mut url = Url::parse("https://archive.org/download/").map_err(|e| {
        definitivo(format!(
            "La dirección no es válida: {}",
            crate::fallos::causa(&e)
        ))
    })?;
    url.path_segments_mut()
        .map_err(|()| definitivo("La dirección no es válida"))?
        .pop_if_empty()
        .push(id)
        .extend(nombre.split('/'));
    let url_principal: String = url.into();
    let espejos = espejos_en_archive(datos, &nombre, &url_principal);
    Ok(Resuelto {
        alojamiento: Alojamiento::InternetArchive,
        url: url_principal,
        espejos,
        nombre: nombre.rsplit('/').next().map(str::to_owned),
        tamano: elegido["size"].as_str().and_then(|t| t.parse().ok()),
        sha256: None,
        archivos: Vec::new(),
    })
}

/// Construye las URLs de espejos públicos de Internet Archive a partir de sus metadatos.
fn espejos_en_archive(datos: &Value, nombre: &str, url_principal: &str) -> Vec<String> {
    let mut espejos = Vec::new();
    let dir_base = datos["dir"].as_str();
    let mut candidatos: Vec<(&str, &str)> = Vec::new();
    if let Some(dir) = dir_base {
        if let Some(servidores) = datos["workable_servers"].as_array() {
            for s in servidores.iter().filter_map(Value::as_str) {
                candidatos.push((s, dir));
            }
        }
        for clave in ["d1", "d2"] {
            if let Some(s) = datos[clave].as_str() {
                candidatos.push((s, dir));
            }
        }
    }
    for clave in ["workable", "servers"] {
        if let Some(lista) = datos["alternate_locations"][clave].as_array() {
            for item in lista {
                if let (Some(s), Some(dir)) = (item["server"].as_str(), item["dir"].as_str()) {
                    candidatos.push((s, dir));
                }
            }
        }
    }
    for (servidor, dir) in candidatos {
        if espejos.len() >= MAX_ESPEJOS {
            break;
        }
        if !es_codigo(servidor) || !servidor.ends_with(".archive.org") {
            continue;
        }
        if !dir.starts_with('/')
            || dir.contains('?')
            || dir.contains('#')
            || dir.chars().any(char::is_control)
        {
            continue;
        }
        let dir_segs: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
        if dir_segs.is_empty() || !segmentos_ruta_seguros(&dir_segs) {
            continue;
        }
        let Ok(mut espejo) = Url::parse(&format!("https://{servidor}/")) else {
            continue;
        };
        let Ok(mut segs) = espejo.path_segments_mut() else {
            continue;
        };
        segs.pop_if_empty()
            .extend(dir_segs)
            .extend(nombre.split('/'));
        drop(segs);
        let texto: String = espejo.into();
        if texto != url_principal && !espejos.contains(&texto) {
            espejos.push(texto);
        }
    }
    espejos
}

async fn resolver_pcloud<P, F>(codigo: &str, pedir: &P) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    // Cada cuenta vive en una región, y la otra dice que el código no existe.
    for servidor in ["api.pcloud.com", "eapi.pcloud.com"] {
        let datos = pedir_json(
            pedir,
            format!("https://{servidor}/showpublink?code={codigo}"),
        )
        .await?;
        if datos["result"].as_u64() == Some(7001) {
            continue;
        }
        fallo_pcloud(&datos)?;
        let meta = &datos["metadata"];
        if meta["isfolder"].as_bool() == Some(true) {
            return Err(definitivo(
                "Ese enlace de pCloud es de una carpeta: abre la página y copia el del archivo que quieras",
            ));
        }
        let enlace = pedir_json(
            pedir,
            format!("https://{servidor}/getpublinkdownload?code={codigo}"),
        )
        .await?;
        fallo_pcloud(&enlace)?;
        let (Some(anfitrion), Some(ruta)) = (enlace["hosts"][0].as_str(), enlace["path"].as_str())
        else {
            return Err(definitivo("pCloud no ha dado la dirección del archivo"));
        };
        // La respuesta decide a qué servidor se va: solo valen los suyos.
        if !es_codigo(anfitrion) || !anfitrion.ends_with(".pcloud.com") || !ruta.starts_with('/') {
            return Err(definitivo(
                "pCloud ha dado una dirección que no es de este sitio",
            ));
        }
        return Ok(Resuelto {
            alojamiento: Alojamiento::Pcloud,
            url: format!("https://{anfitrion}{ruta}"),
            espejos: Vec::new(),
            nombre: meta["name"].as_str().map(str::to_owned),
            tamano: meta["size"].as_u64(),
            sha256: None,
            archivos: Vec::new(),
        });
    }
    Err(perdido("Ese enlace de pCloud no existe"))
}

fn fallo_pcloud(datos: &Value) -> Result<(), FalloEnlace> {
    let texto = match datos["result"].as_u64() {
        Some(0) => return Ok(()),
        Some(1000 | 2000) => "pCloud pide una cuenta o una contraseña para ese enlace",
        Some(7001 | 2009) => return Err(perdido("Ese enlace de pCloud no existe")),
        Some(7002) => return Err(perdido("Su dueño ha borrado ese enlace de pCloud")),
        Some(7004) => return Err(perdido("Ese enlace de pCloud ha caducado")),
        Some(7005 | 7006) => "Ese enlace de pCloud ha llegado a su límite de descargas",
        Some(5000..=5999) => {
            return Err(FalloEnlace::Pasajero(
                "pCloud no puede dar el archivo ahora".to_owned(),
            ));
        }
        _ => "pCloud no deja descargar ese enlace",
    };
    Err(definitivo(texto))
}

fn fallo_pixeldrain(datos: &Value) -> Result<(), FalloEnlace> {
    if datos["success"].as_bool() != Some(false) {
        return Ok(());
    }
    let valor = datos["value"].as_str().unwrap_or_default();
    if valor.contains("not_found") {
        return Err(perdido("Ese archivo no existe en Pixeldrain o ha caducado"));
    }
    Err(definitivo(
        if valor.contains("captcha") || valor.contains("rate_limit") {
            "Pixeldrain pide un captcha o ha llegado a su límite para ese archivo"
        } else {
            "Pixeldrain no deja descargar ese archivo"
        },
    ))
}

async fn resolver_pixeldrain_lista<P, F>(id: &str, pedir: &P) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    const MAX_ARCHIVOS: usize = 10_000;
    let datos = pedir_json(pedir, format!("https://pixeldrain.com/api/list/{id}")).await?;
    fallo_pixeldrain(&datos)?;
    let elementos = datos["files"]
        .as_array()
        .filter(|archivos| !archivos.is_empty())
        .ok_or_else(|| perdido("Esa carpeta de Pixeldrain está vacía o ya no existe"))?;
    if elementos.len() > MAX_ARCHIVOS {
        return Err(definitivo(
            "Esa carpeta tiene demasiados archivos para mostrarla de una vez",
        ));
    }
    let mut archivos = Vec::with_capacity(elementos.len());
    for elemento in elementos {
        let id = elemento["id"]
            .as_str()
            .filter(|id| es_codigo(id))
            .ok_or_else(|| {
                definitivo("Pixeldrain no ha dado una dirección válida para un archivo")
            })?;
        let nombre = elemento["name"]
            .as_str()
            .map(sanear_nombre)
            .unwrap_or_else(|| "descarga".to_owned());
        let tamano = elemento["size"].as_u64();
        if tamano.is_some_and(|t| t > crate::directa::MAX_TAMANO_BYTES) {
            return Err(definitivo(format!(
                "«{nombre}» supera el límite de tamaño de Undaload"
            )));
        }
        let disponible = elemento["availability"].as_str().unwrap_or_default();
        if disponible.contains("virus") || disponible.contains("malware") {
            return Err(definitivo(format!(
                "Pixeldrain avisa de que «{nombre}» puede llevar malware"
            )));
        }
        if !disponible.is_empty() || elemento["can_download"].as_bool() == Some(false) {
            return Err(definitivo(format!(
                "Pixeldrain ha puesto un captcha o un límite a «{nombre}»; ábrelo en el navegador de Undaload"
            )));
        }
        archivos.push(ArchivoCompartido {
            url: format!("https://pixeldrain.com/u/{id}"),
            nombre,
            tamano,
            sha256: huella_sha256_valida(elemento["hash_sha256"].as_str()),
        });
    }
    Ok(Resuelto {
        alojamiento: Alojamiento::Pixeldrain,
        url: format!("https://pixeldrain.com/l/{id}"),
        espejos: Vec::new(),
        nombre: datos["title"].as_str().map(sanear_nombre),
        tamano: None,
        sha256: None,
        archivos,
    })
}

fn leer_pixeldrain(datos: &Value) -> Result<Resuelto, FalloEnlace> {
    fallo_pixeldrain(datos)?;
    let disponible = datos["availability"].as_str().unwrap_or_default();
    if disponible.contains("virus") || disponible.contains("malware") {
        return Err(definitivo(
            "Pixeldrain avisa de que ese archivo lleva malware",
        ));
    }
    if !disponible.is_empty() || datos["can_download"].as_bool() == Some(false) {
        return Err(definitivo(
            "Pixeldrain pide un captcha o ha llegado a su límite para ese archivo",
        ));
    }
    let id = datos["id"]
        .as_str()
        .filter(|id| es_codigo(id))
        .ok_or_else(|| definitivo("Pixeldrain no ha contestado lo que se esperaba"))?;
    let tamano = datos["size"].as_u64();
    if tamano.is_some_and(|t| t > crate::directa::MAX_TAMANO_BYTES) {
        return Err(definitivo(
            "Ese archivo supera el límite de tamaño de Undaload",
        ));
    }
    Ok(Resuelto {
        alojamiento: Alojamiento::Pixeldrain,
        url: format!("https://pixeldrain.com/api/file/{id}?download"),
        espejos: Vec::new(),
        nombre: datos["name"].as_str().map(sanear_nombre),
        tamano,
        sha256: huella_sha256_valida(datos["hash_sha256"].as_str()),
        archivos: Vec::new(),
    })
}

fn huella_sha256_valida(cruda: Option<&str>) -> Option<String> {
    cruda
        .map(str::trim)
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

async fn resolver_forja_release<P, F>(
    alojamiento: Alojamiento,
    host: &str,
    owner: &str,
    repo: &str,
    tag: Option<&str>,
    pedir: &P,
) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let api_url = match tag {
        Some(t) => format!("https://{host}/api/v1/repos/{owner}/{repo}/releases/tags/{t}"),
        None => format!("https://{host}/api/v1/repos/{owner}/{repo}/releases/latest"),
    };
    let (codigo, datos) = pedir_json_con_estado(pedir, api_url).await?;
    let sitio = alojamiento.nombre();
    if codigo == 404 {
        return Err(perdido(format!("Esa versión no existe en {sitio}")));
    }
    if codigo == 401 || codigo == 403 {
        return Err(definitivo(format!(
            "{sitio} pide permiso o una cuenta para esa versión"
        )));
    }
    let Some(activos) = datos["assets"].as_array() else {
        return Err(definitivo(format!(
            "{sitio} no ha contestado lo que se esperaba"
        )));
    };
    let validos: Vec<&Value> = activos
        .iter()
        .filter(|a| {
            a["browser_download_url"]
                .as_str()
                .and_then(|u| Url::parse(u).ok())
                .is_some_and(|u| u.scheme() == "https" && u.host_str() == Some(host))
        })
        .collect();
    let elegido = match validos.as_slice() {
        &[unico] => unico,
        [] => {
            return Err(definitivo(format!(
                "Esa versión de {sitio} no tiene archivos para descargar"
            )));
        }
        _ => {
            return Err(definitivo(format!(
                "Esa versión de {sitio} tiene varios archivos: abre la página y copia el enlace del que quieras"
            )));
        }
    };
    let url = elegido["browser_download_url"]
        .as_str()
        .ok_or_else(|| definitivo(format!("{sitio} no ha dado la dirección del archivo")))?
        .to_owned();
    Ok(Resuelto {
        alojamiento,
        url,
        espejos: Vec::new(),
        nombre: elegido["name"].as_str().map(str::to_owned),
        tamano: elegido["size"].as_u64(),
        sha256: None,
        archivos: Vec::new(),
    })
}

async fn resolver_zenodo<P, F>(
    id: &str,
    pedido: Option<&str>,
    pedir: &P,
) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let (codigo, datos) =
        pedir_json_con_estado(pedir, format!("https://zenodo.org/api/records/{id}")).await?;
    if codigo == 404 {
        return Err(perdido("Ese registro no existe en Zenodo"));
    }
    if codigo == 401 || codigo == 403 {
        return Err(definitivo(
            "Zenodo pide permiso o una cuenta para ese registro",
        ));
    }
    if let Some(acceso) = datos["metadata"]["access_right"].as_str()
        && acceso != "open"
    {
        return Err(definitivo(
            "Zenodo solo deja descargar ese registro con acceso o una cuenta",
        ));
    }
    let Some(archivos) = datos["files"].as_array().filter(|f| !f.is_empty()) else {
        return Err(definitivo("Ese registro de Zenodo no tiene archivos"));
    };
    let elegido = match pedido {
        Some(nombre_pedido) => archivos
            .iter()
            .find(|f| f["key"].as_str() == Some(nombre_pedido))
            .ok_or_else(|| perdido("Ese archivo ya no está en Zenodo"))?,
        None => match archivos.as_slice() {
            [unico] => unico,
            _ => {
                return Err(definitivo(
                    "Ese registro de Zenodo tiene varios archivos: abre la página y copia el enlace del que quieras",
                ));
            }
        },
    };
    let key = elegido["key"]
        .as_str()
        .filter(|k| !k.is_empty())
        .ok_or_else(|| definitivo("Zenodo no dice qué archivo es"))?;
    let id_canonico = datos["id"]
        .as_u64()
        .map_or_else(|| id.to_owned(), |n| n.to_string());
    let mut url_web = Url::parse("https://zenodo.org/").map_err(|e| {
        definitivo(format!(
            "La dirección no es válida: {}",
            crate::fallos::causa(&e)
        ))
    })?;
    url_web
        .path_segments_mut()
        .map_err(|()| definitivo("La dirección no es válida"))?
        .pop_if_empty()
        .push("records")
        .push(&id_canonico)
        .push("files")
        .extend(key.split('/'));
    url_web.query_pairs_mut().append_pair("download", "1");
    let url_principal: String = url_web.into();

    let mut espejos = Vec::new();
    if let Some(self_url) = elegido["links"]["self"].as_str()
        && let Ok(parsed) = Url::parse(self_url)
        && parsed.scheme() == "https"
        && parsed.host_str() == Some("zenodo.org")
        && self_url != url_principal
    {
        espejos.push(self_url.to_owned());
    }
    let sha256 = elegido["checksum"]
        .as_str()
        .and_then(|c| c.strip_prefix("sha256:"))
        .and_then(|h| huella_sha256_valida(Some(h)));
    Ok(Resuelto {
        alojamiento: Alojamiento::Zenodo,
        url: url_principal,
        espejos,
        nombre: key.rsplit('/').next().map(str::to_owned),
        tamano: elegido["size"].as_u64(),
        sha256,
        archivos: Vec::new(),
    })
}

async fn resolver_figshare<P, F>(
    id: &str,
    version: Option<&str>,
    pedir: &P,
) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let api_url = match version {
        Some(v) => format!("https://api.figshare.com/v2/articles/{id}/versions/{v}"),
        None => format!("https://api.figshare.com/v2/articles/{id}"),
    };
    let (codigo, datos) = pedir_json_con_estado(pedir, api_url).await?;
    if codigo == 404 {
        return Err(perdido("Ese artículo no existe en Figshare"));
    }
    if codigo == 401 || codigo == 403 {
        return Err(definitivo(
            "Figshare pide permiso o una cuenta para ese artículo",
        ));
    }
    let Some(archivos) = datos["files"].as_array() else {
        return Err(definitivo("Figshare no ha contestado lo que se esperaba"));
    };
    let bajables: Vec<&Value> = archivos
        .iter()
        .filter(|f| f["is_link_only"].as_bool() != Some(true))
        .collect();
    let elegido = match bajables.as_slice() {
        &[unico] => unico,
        [] => {
            return Err(definitivo(
                "Ese artículo de Figshare no tiene archivos para descargar",
            ));
        }
        _ => {
            return Err(definitivo(
                "Ese artículo de Figshare tiene varios archivos: abre la página y copia el enlace del que quieras",
            ));
        }
    };
    let download_url = elegido["download_url"]
        .as_str()
        .ok_or_else(|| definitivo("Figshare no ha dado la dirección del archivo"))?;
    let Ok(parsed) = Url::parse(download_url) else {
        return Err(definitivo("Figshare ha dado una dirección no válida"));
    };
    let host_valido = parsed.host_str().is_some_and(|h| {
        h == "ndownloader.figshare.com" || h == "figshare.com" || h.ends_with(".figshare.com")
    });
    if parsed.scheme() != "https" || !host_valido {
        return Err(definitivo(
            "Figshare ha dado una dirección que no es de este sitio",
        ));
    }
    Ok(Resuelto {
        alojamiento: Alojamiento::Figshare,
        url: download_url.to_owned(),
        espejos: Vec::new(),
        nombre: elegido["name"].as_str().map(str::to_owned),
        tamano: elegido["size"].as_u64(),
        sha256: None,
        archivos: Vec::new(),
    })
}

async fn resolver_huggingface<P, F>(
    tipo_api: &str,
    prefijo_url: &str,
    owner: Option<&str>,
    repo: &str,
    rev: &str,
    ruta: &str,
    pedir: &P,
) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let carpeta_padre = ruta.rsplit_once('/').map(|(p, _)| p);
    let mut api = Url::parse("https://huggingface.co/").map_err(|e| {
        definitivo(format!(
            "La dirección no es válida: {}",
            crate::fallos::causa(&e)
        ))
    })?;
    {
        let mut segs = api
            .path_segments_mut()
            .map_err(|()| definitivo("La dirección no es válida"))?;
        segs.pop_if_empty().push("api").push(tipo_api);
        if let Some(o) = owner {
            segs.push(o);
        }
        segs.push(repo).push("tree").push(rev);
        if let Some(padre) = carpeta_padre {
            segs.extend(padre.split('/'));
        }
    }
    let (codigo, datos) = pedir_json_con_estado(pedir, api.into()).await?;
    if codigo == 401 || codigo == 403 {
        return Err(definitivo(
            "Hugging Face pide permiso o una cuenta para ese archivo",
        ));
    }
    if codigo == 404 {
        return Err(perdido("Ese archivo no existe en Hugging Face"));
    }
    let Some(entradas) = datos.as_array() else {
        return Err(definitivo(
            "Hugging Face no ha contestado lo que se esperaba",
        ));
    };
    let entry = entradas
        .iter()
        .find(|e| e["path"].as_str() == Some(ruta) && e["type"].as_str() == Some("file"))
        .ok_or_else(|| perdido("Ese archivo no existe en Hugging Face"))?;
    let mut url = Url::parse("https://huggingface.co/").map_err(|e| {
        definitivo(format!(
            "La dirección no es válida: {}",
            crate::fallos::causa(&e)
        ))
    })?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|()| definitivo("La dirección no es válida"))?;
        segs.pop_if_empty();
        if !prefijo_url.is_empty() {
            segs.push(prefijo_url.trim_end_matches('/'));
        }
        if let Some(o) = owner {
            segs.push(o);
        }
        segs.push(repo)
            .push("resolve")
            .push(rev)
            .extend(ruta.split('/'));
    }
    let tamano = entry["lfs"]["size"]
        .as_u64()
        .or_else(|| entry["size"].as_u64());
    let sha256 = huella_sha256_valida(entry["lfs"]["oid"].as_str());
    Ok(Resuelto {
        alojamiento: Alojamiento::HuggingFace,
        url: url.into(),
        espejos: Vec::new(),
        nombre: ruta.rsplit('/').next().map(str::to_owned),
        tamano,
        sha256,
        archivos: Vec::new(),
    })
}

async fn resolver_wikimedia_commons<P, F>(titulo: &str, pedir: &P) -> Result<Resuelto, FalloEnlace>
where
    P: Fn(String) -> F,
    F: Future<Output = Result<Respuesta, FalloEnlace>>,
{
    let mut api = Url::parse("https://commons.wikimedia.org/w/api.php").map_err(|e| {
        definitivo(format!(
            "La dirección no es válida: {}",
            crate::fallos::causa(&e)
        ))
    })?;
    api.query_pairs_mut()
        .append_pair("action", "query")
        .append_pair("titles", titulo)
        .append_pair("prop", "imageinfo")
        .append_pair("iiprop", "url|size|sha1|mime")
        .append_pair("format", "json")
        .append_pair("maxlag", "5");
    let datos = pedir_json(pedir, api.into()).await?;
    let Some(paginas) = datos["query"]["pages"].as_object() else {
        return Err(definitivo(
            "Wikimedia Commons no ha contestado lo que se esperaba",
        ));
    };
    let Some(pagina) = paginas.values().next() else {
        return Err(perdido("Ese archivo no existe en Wikimedia Commons"));
    };
    if pagina.get("missing").is_some() {
        return Err(perdido("Ese archivo no existe en Wikimedia Commons"));
    }
    let Some(info) = pagina["imageinfo"].as_array().and_then(|a| a.first()) else {
        return Err(definitivo(
            "Ese archivo no tiene dirección pública en Wikimedia Commons",
        ));
    };
    let url = info["url"]
        .as_str()
        .ok_or_else(|| definitivo("Wikimedia Commons no ha dado la dirección del archivo"))?;
    let Ok(parsed) = Url::parse(url) else {
        return Err(definitivo(
            "Wikimedia Commons ha dado una dirección no válida",
        ));
    };
    let host_valido = parsed
        .host_str()
        .is_some_and(|h| h == "upload.wikimedia.org" || h.ends_with(".wikimedia.org"));
    if parsed.scheme() != "https" || !host_valido {
        return Err(definitivo(
            "Wikimedia Commons ha dado una dirección que no es de este sitio",
        ));
    }
    let nombre = pagina["title"]
        .as_str()
        .and_then(|t| {
            t.strip_prefix("File:")
                .or_else(|| t.strip_prefix("Image:"))
                .map(str::to_owned)
        })
        .or_else(|| nombre_desde_url(url));
    Ok(Resuelto {
        alojamiento: Alojamiento::WikimediaCommons,
        url: url.to_owned(),
        espejos: Vec::new(),
        nombre,
        tamano: info["size"].as_u64(),
        sha256: None,
        archivos: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resuelve con respuestas grabadas: pares de trozo de dirección y cuerpo.
    async fn con(url: &str, respuestas: &[(&str, &str)]) -> Result<Resuelto, FalloEnlace> {
        resolver(url, |pedida| {
            let cuerpo = respuestas
                .iter()
                .find(|(trozo, _)| pedida.contains(trozo))
                .map(|(_, cuerpo)| (*cuerpo).to_owned());
            async move {
                cuerpo
                    .map(|c| (200, c))
                    .ok_or_else(|| FalloEnlace::Pasajero(format!("sin respuesta para {pedida}")))
            }
        })
        .await
    }

    fn motivo(resultado: Result<Resuelto, FalloEnlace>) -> String {
        match resultado {
            Err(FalloEnlace::Definitivo(texto) | FalloEnlace::Perdido(texto)) => texto,
            otro => panic!("se esperaba un fallo definitivo: {otro:?}"),
        }
    }

    #[test]
    fn reconoce_solo_los_enlaces_que_sabe_resolver() {
        let casos = [
            (
                "https://archive.org/details/BigBuckBunny_124",
                Some(Alojamiento::InternetArchive),
            ),
            ("https://archive.org/download/x/libro.pdf", None),
            ("https://archive.org/details/../../x", None),
            ("https://archive.org/search?query=x", None),
            (
                "https://www.dropbox.com/scl/fi/abc/a.zip?rlkey=k&dl=0",
                Some(Alojamiento::Dropbox),
            ),
            ("https://www.dropbox.com/login", None),
            (
                "https://u.pcloud.link/publink/show?code=XZabc",
                Some(Alojamiento::Pcloud),
            ),
            (
                "https://my.pcloud.com/#page=publink&code=XZabc",
                Some(Alojamiento::Pcloud),
            ),
            ("https://u.pcloud.link/publink/show?code=a%26b", None),
            (
                "https://pixeldrain.com/u/abc123",
                Some(Alojamiento::Pixeldrain),
            ),
            (
                "https://pixeldrain.com/l/lista123",
                Some(Alojamiento::Pixeldrain),
            ),
            (
                "https://drive.google.com/file/d/archivo_123/view",
                Some(Alojamiento::GoogleDrive),
            ),
            (
                "https://drive.google.com/drive/folders/carpeta_123",
                Some(Alojamiento::GoogleDrive),
            ),
            (
                "https://1drv.ms/u/s!archivo?e=abc",
                Some(Alojamiento::Microsoft),
            ),
            (
                "https://equipo.sharepoint.com/:f:/s/Compartidos/abc",
                Some(Alojamiento::Microsoft),
            ),
            ("https://app.box.com/s/enlace123", Some(Alojamiento::Box)),
            (
                "https://www.mediafire.com/file/abc/archivo.zip/file",
                Some(Alojamiento::MediaFire),
            ),
            (
                "https://mega.nz/file/archivo123#clave-privada",
                Some(Alojamiento::Mega),
            ),
            ("https://we.tl/t/transfer123", Some(Alojamiento::WeTransfer)),
            ("https://gofile.io/d/archivo123", Some(Alojamiento::GoFile)),
            (
                "https://sourceforge.net/projects/sevenzip/files/7-Zip/24.09/7z2409.exe/download",
                Some(Alojamiento::SourceForge),
            ),
            (
                "https://sourceforge.net/projects/sevenzip/files/7-Zip/24.09/",
                None,
            ),
            (
                "https://codeberg.org/forgejo/forgejo/releases/tag/v17.0.4",
                Some(Alojamiento::Codeberg),
            ),
            (
                "https://codeberg.org/forgejo/forgejo/src/branch/forgejo/README.md",
                Some(Alojamiento::Codeberg),
            ),
            (
                "https://gitea.com/gitea/tea/releases/latest",
                Some(Alojamiento::Gitea),
            ),
            (
                "https://zenodo.org/records/25515213",
                Some(Alojamiento::Zenodo),
            ),
            (
                "https://zenodo.org/records/25515213/files/ActaCAMU-72-78.pdf?download=1",
                Some(Alojamiento::Zenodo),
            ),
            (
                "https://acs.figshare.com/articles/journal_contribution/titulo/35461350",
                Some(Alojamiento::Figshare),
            ),
            ("https://api.figshare.com/v2/articles/35461350", None),
            (
                "https://huggingface.co/gpt2/blob/main/model.safetensors",
                Some(Alojamiento::HuggingFace),
            ),
            (
                "https://huggingface.co/datasets/squad/resolve/main/README.md",
                Some(Alojamiento::HuggingFace),
            ),
            ("https://huggingface.co/docs/hub/api", None),
            (
                "https://commons.wikimedia.org/wiki/File:Example.jpg",
                Some(Alojamiento::WikimediaCommons),
            ),
            (
                "https://commons.wikimedia.org/w/index.php?title=File:Example.jpg",
                Some(Alojamiento::WikimediaCommons),
            ),
            ("http://pixeldrain.com/u/abc123", None),
            ("https://pixeldrain.com.malo.example/u/abc123", None),
            ("https://www.www.dropbox.com/s/abc123/archivo.zip", None),
            ("https://usuario@dropbox.com/s/abc123/archivo.zip", None),
            ("https://dropbox.com:8443/s/abc123/archivo.zip", None),
            ("https://ejemplo.org/a.zip", None),
        ];
        for (url, esperado) in casos {
            assert_eq!(reconocer(url), esperado, "{url}");
        }
    }

    #[tokio::test]
    async fn dropbox_pide_el_archivo_y_conserva_su_clave() {
        let r = con(
            "https://www.dropbox.com/scl/fi/abc/a%20b.zip?rlkey=k1&dl=0",
            &[],
        )
        .await
        .expect("dropbox");
        assert_eq!(
            r.url,
            "https://www.dropbox.com/scl/fi/abc/a%20b.zip?rlkey=k1&dl=1"
        );
        assert_eq!(r.nombre.as_deref(), Some("a b.zip"));
    }

    #[tokio::test]
    async fn enlaces_directos_normalizan_descargas_y_no_exponen_la_clave_mega() {
        let drive = con("https://drive.google.com/file/d/archivo_123/view", &[])
            .await
            .expect("Google Drive no pide una API para encaminar el archivo público");
        assert_eq!(
            drive.url,
            "https://drive.usercontent.google.com/download?id=archivo_123&export=download"
        );

        let drive_con_clave = con(
            "https://drive.google.com/file/d/archivo_123/view?resourcekey=0-llave_publica",
            &[],
        )
        .await
        .expect("Google Drive conserva la clave pública del recurso");
        assert_eq!(
            drive_con_clave.url,
            "https://drive.usercontent.google.com/download?id=archivo_123&export=download&resourcekey=0-llave_publica"
        );

        let onedrive = con("https://1drv.ms/u/s!archivo?e=abc", &[])
            .await
            .expect("OneDrive");
        assert_eq!(onedrive.url, "https://1drv.ms/u/s!archivo?e=abc&download=1");
        let viejo_onedrive = con(
            "https://onedrive.live.com/?cid=abc&id=abc%21123&authkey=def",
            &[],
        )
        .await
        .expect("OneDrive conserva los enlaces compartidos antiguos");
        assert_eq!(
            viejo_onedrive.url,
            "https://onedrive.live.com/?cid=abc&id=abc%21123&authkey=def&download=1"
        );
        let box_link = con("https://app.box.com/s/enlace123?x=1", &[])
            .await
            .expect("Box");
        assert_eq!(
            box_link.url,
            "https://app.box.com/s/enlace123?x=1&download=1"
        );

        let clave = "no-debe-aparecer-en-registros";
        let url = format!("https://mega.nz/file/archivo123#{clave}");
        let enlace = leer(&url).expect("se reconoce el enlace de MEGA");
        let descrito = format!("{enlace:?}");
        assert!(!descrito.contains(clave));
        let motivo = motivo(con(&url, &[]).await);
        assert!(!motivo.contains(clave));
        assert!(motivo.contains("navegador de Undaload"));
    }

    #[test]
    fn los_hosts_de_sharepoint_y_las_carpetas_no_se_ensanchan() {
        assert_eq!(
            reconocer("https://equipo.sharepoint.com/:u:/g/personal/a/archivo"),
            Some(Alojamiento::Microsoft)
        );
        assert_eq!(
            reconocer("https://intruso.equipo.sharepoint.com/:u:/g/a/archivo"),
            None
        );
        assert_eq!(
            reconocer("https://equipo.sharepoint.com/:f:/g/personal/a/carpeta"),
            Some(Alojamiento::Microsoft)
        );
    }

    #[tokio::test]
    async fn las_listas_pixeldrain_se_presentan_archivo_a_archivo_con_su_huella() {
        let sha = "c".repeat(64);
        let datos = format!(
            r#"{{"title":"Carpeta pública","files":[
                {{"id":"a123","name":"../uno.zip","size":91,"hash_sha256":"{sha}"}},
                {{"id":"b456","name":"dos.txt","size":12}}
            ]}}"#
        );
        let lista = con(
            "https://pixeldrain.com/l/lista123",
            &[("/api/list/lista123", &datos)],
        )
        .await
        .expect("lista pública");
        assert_eq!(lista.nombre.as_deref(), Some("Carpeta pública"));
        assert_eq!(lista.url, "https://pixeldrain.com/l/lista123");
        assert_eq!(lista.archivos.len(), 2);
        assert_eq!(lista.archivos[0].nombre, "uno.zip");
        assert_eq!(lista.archivos[0].tamano, Some(91));
        assert_eq!(lista.archivos[0].sha256.as_deref(), Some(sha.as_str()));
        assert_eq!(lista.archivos[1].url, "https://pixeldrain.com/u/b456");

        let carpeta_vacia = motivo(
            con(
                "https://pixeldrain.com/l/lista123",
                &[("/api/list/lista123", r#"{"files":[]}"#)],
            )
            .await,
        );
        assert!(carpeta_vacia.contains("vacía"));

        let carpeta_con_limite = motivo(
            con(
                "https://pixeldrain.com/l/lista123",
                &[(
                    "/api/list/lista123",
                    r#"{"title":"Lista","files":[{"id":"a123","name":"uno.zip","size":91,"availability":"file_rate_limited_captcha_required","can_download":false}]}"#,
                )],
            )
            .await,
        );
        assert!(carpeta_con_limite.contains("captcha o un límite"));
        assert!(carpeta_con_limite.contains("navegador de Undaload"));
    }

    #[tokio::test]
    async fn los_alojamientos_sin_resolvedor_muestran_una_salida_web_con_un_motivo() {
        for (url, contiene) in [
            (
                "https://www.mediafire.com/file/abc/archivo.zip/file",
                "MediaFire",
            ),
            ("https://we.tl/t/transfer123", "WeTransfer"),
            ("https://gofile.io/d/archivo123", "cuenta"),
            ("https://www.dropbox.com/sh/clave/carpeta?dl=0", "carpeta"),
            (
                "https://drive.google.com/drive/folders/carpeta_123",
                "carpetas",
            ),
        ] {
            let error = motivo(con(url, &[]).await);
            assert!(error.contains(contiene), "{url}: {error}");
            assert!(error.contains("navegador de Undaload"), "{url}: {error}");
        }
    }

    #[tokio::test]
    async fn archive_elige_el_unico_original_o_el_pedido() {
        let datos = r#"{"files":[
            {"name":"Carpeta/mi vídeo.mp4","source":"original","format":"h.264","size":"1234"},
            {"name":"mini.gif","source":"derivative","format":"Animated GIF"},
            {"name":"x_meta.xml","source":"original","format":"Metadata"}],"metadata":{}}"#;
        let r = con("https://archive.org/details/x", &[("/metadata/x", datos)])
            .await
            .expect("único");
        assert_eq!(
            r.url,
            "https://archive.org/download/x/Carpeta/mi%20v%C3%ADdeo.mp4"
        );
        assert_eq!(r.nombre.as_deref(), Some("mi vídeo.mp4"));
        assert_eq!(r.tamano, Some(1234));
        let r = con(
            "https://archive.org/details/x/mini.gif",
            &[("/metadata/x", datos)],
        )
        .await
        .expect("pedido");
        assert!(r.url.ends_with("/x/mini.gif"));

        let varios = r#"{"files":[{"name":"a.mp3","source":"original"},{"name":"b.mp3","source":"original"}]}"#;
        for (cuerpo, dice) in [
            (varios, "varios archivos"),
            ("{}", "no existe"),
            (r#"{"is_dark":true}"#, "retirado"),
            (
                r#"{"files":[{"name":"a.pdf","source":"original"}],"metadata":{"access-restricted-item":"true"}}"#,
                "cuenta",
            ),
        ] {
            let m = motivo(con("https://archive.org/details/x", &[("/metadata/x", cuerpo)]).await);
            assert!(m.contains(dice), "{m}");
        }
    }

    #[tokio::test]
    async fn pcloud_prueba_las_dos_regiones_y_solo_acepta_sus_servidores() {
        let url = "https://e.pcloud.link/publink/show?code=XZa";
        let no_esta = (
            "//api.pcloud.com/",
            r#"{"result":7001,"error":"Invalid link 'code'."}"#,
        );
        let ficha = (
            "eapi.pcloud.com/showpublink",
            r#"{"result":0,"metadata":{"isfolder":false,"name":"foto.jpg","size":77}}"#,
        );
        let r = con(
            url,
            &[
                no_esta,
                ficha,
                (
                    "eapi.pcloud.com/getpublinkdownload",
                    r#"{"result":0,"path":"/hash/foto.jpg","hosts":["c63.pcloud.com"]}"#,
                ),
            ],
        )
        .await
        .expect("pcloud");
        assert_eq!(r.url, "https://c63.pcloud.com/hash/foto.jpg");
        assert_eq!(
            (r.nombre.as_deref(), r.tamano),
            (Some("foto.jpg"), Some(77))
        );

        for ajeno in [
            r#"{"result":0,"path":"/x","hosts":["malo.example"]}"#,
            r#"{"result":0,"path":"/x","hosts":["malo.example/x.pcloud.com"]}"#,
        ] {
            let m = motivo(con(url, &[no_esta, ficha, ("getpublinkdownload", ajeno)]).await);
            assert!(m.contains("no es de este sitio"), "{m}");
        }
        let limite = r#"{"result":7005,"error":"This link has reached its traffic limit."}"#;
        let m = motivo(con(url, &[no_esta, ficha, ("getpublinkdownload", limite)]).await);
        assert!(m.contains("límite"), "{m}");
        let m = motivo(con(url, &[("pcloud.com", no_esta.1)]).await);
        assert!(m.contains("no existe"), "{m}");
    }

    #[tokio::test]
    async fn pixeldrain_da_la_huella_y_se_para_ante_captcha_o_limite() {
        let url = "https://pixeldrain.com/u/abc";
        let huella = "a".repeat(64);
        let bien = format!(
            r#"{{"success":true,"id":"abc","name":"a.zip","size":5,"availability":"","can_download":true,"hash_sha256":"{huella}"}}"#
        );
        let r = con(url, &[("/api/file/abc/info", &bien)])
            .await
            .expect("pixeldrain");
        assert_eq!(r.url, "https://pixeldrain.com/api/file/abc?download");
        assert_eq!(r.sha256, Some(huella));
        for (cuerpo, dice) in [
            (
                r#"{"id":"abc","availability":"file_rate_limited_captcha_required"}"#,
                "captcha",
            ),
            (
                r#"{"id":"abc","availability":"virus_detected_captcha_required"}"#,
                "malware",
            ),
            (r#"{"success":false,"value":"not_found"}"#, "no existe"),
        ] {
            let m = motivo(con(url, &[("/info", cuerpo)]).await);
            assert!(m.contains(dice), "{m}");
        }
    }

    #[tokio::test]
    async fn los_limites_y_averias_quedan_como_pasajeros() {
        let con_codigo = |codigo| {
            resolver("https://pixeldrain.com/u/abc", move |_| async move {
                Ok((codigo, String::new()))
            })
        };
        assert!(matches!(
            con_codigo(429).await,
            Err(FalloEnlace::Pasajero(_))
        ));
        assert!(matches!(
            con_codigo(503).await,
            Err(FalloEnlace::Pasajero(_))
        ));
    }

    #[tokio::test]
    async fn maxlag_de_mediawiki_se_clasifica_como_pasajero() {
        let resultado = pedir_json_con_estado(
            &|_| async { Ok((200, r#"{"error":{"code":"maxlag"}}"#.to_owned())) },
            "https://commons.wikimedia.org/w/api.php".to_owned(),
        )
        .await;

        assert!(matches!(resultado, Err(FalloEnlace::Pasajero(_))));
    }

    #[tokio::test]
    async fn archive_extrae_espejos_y_descarta_servidores_ajenos() {
        let datos = r#"{
            "dir": "/0/items/Sintel",
            "d1": "dn601208.us.archive.org",
            "d2": "malo.example",
            "workable_servers": ["dn601208.us.archive.org"],
            "alternate_locations": {
                "workable": [{"server": "dn720709.ca.archive.org", "dir": "/0/items/Sintel"}],
                "servers": [{"server": "evil.example", "dir": "/0/items/Sintel"}]
            },
            "files": [{"name": "Poster.jpg", "source": "original", "size": "457811"}],
            "metadata": {}
        }"#;
        let r = con(
            "https://archive.org/details/Sintel/Poster.jpg",
            &[("/metadata/Sintel", datos)],
        )
        .await
        .expect("archive");
        assert_eq!(r.url, "https://archive.org/download/Sintel/Poster.jpg");
        assert_eq!(
            r.espejos,
            vec![
                "https://dn601208.us.archive.org/0/items/Sintel/Poster.jpg",
                "https://dn720709.ca.archive.org/0/items/Sintel/Poster.jpg",
            ]
        );
    }

    #[tokio::test]
    async fn sourceforge_y_forjas_raw_y_releases() {
        let sf = con(
            "https://sourceforge.net/projects/sevenzip/files/7-Zip/24.09/7z2409.exe",
            &[],
        )
        .await
        .expect("sourceforge");
        assert_eq!(
            sf.url,
            "https://sourceforge.net/projects/sevenzip/files/7-Zip/24.09/7z2409.exe/download"
        );
        assert_eq!(sf.nombre.as_deref(), Some("7z2409.exe"));

        let sf_latest = con(
            "https://sourceforge.net/projects/sevenzip/files/latest/download",
            &[],
        )
        .await
        .expect("sf latest");
        assert_eq!(sf_latest.nombre, None);

        let cb_raw = con(
            "https://codeberg.org/forgejo/forgejo/src/branch/forgejo/README.md",
            &[],
        )
        .await
        .expect("codeberg raw");
        assert_eq!(
            cb_raw.url,
            "https://codeberg.org/forgejo/forgejo/raw/branch/forgejo/README.md"
        );
        assert_eq!(cb_raw.nombre.as_deref(), Some("README.md"));

        let rel_uno = r#"{"assets":[{"name":"app.tar.xz","size":123,"browser_download_url":"https://gitea.com/o/r/releases/download/v1/app.tar.xz"}]}"#;
        let gitea = con(
            "https://gitea.com/o/r/releases/latest",
            &[("/api/v1/repos/o/r/releases/latest", rel_uno)],
        )
        .await
        .expect("gitea release");
        assert_eq!(gitea.nombre.as_deref(), Some("app.tar.xz"));
        assert_eq!(gitea.tamano, Some(123));

        let rel_ajeno = r#"{"assets":[{"name":"app.tar.xz","browser_download_url":"https://malo.example/app.tar.xz"}]}"#;
        let m = motivo(
            con(
                "https://codeberg.org/o/r/releases/tag/v1",
                &[("/api/v1/repos/o/r/releases/tags/v1", rel_ajeno)],
            )
            .await,
        );
        assert!(m.contains("no tiene archivos"), "{m}");
    }

    #[tokio::test]
    async fn zenodo_figshare_huggingface_y_commons() {
        let sha = "b".repeat(64);
        let zenodo_json = format!(
            r#"{{
                "id": 25515213,
                "metadata": {{"access_right": "open"}},
                "files": [{{
                    "key": "dato.pdf",
                    "size": 1024,
                    "checksum": "sha256:{sha}",
                    "links": {{"self": "https://zenodo.org/api/records/25515213/files/dato.pdf/content"}}
                }}]
            }}"#
        );
        let z = con(
            "https://zenodo.org/records/25515213",
            &[("/api/records/25515213", &zenodo_json)],
        )
        .await
        .expect("zenodo");
        assert_eq!(
            z.url,
            "https://zenodo.org/records/25515213/files/dato.pdf?download=1"
        );
        assert_eq!(
            z.espejos,
            vec!["https://zenodo.org/api/records/25515213/files/dato.pdf/content"]
        );
        assert_eq!(z.sha256, Some(sha.clone()));

        let restringido =
            r#"{"id":1,"metadata":{"access_right":"restricted"},"files":[{"key":"a.bin"}]}"#;
        let m = motivo(
            con(
                "https://zenodo.org/records/1",
                &[("/api/records/1", restringido)],
            )
            .await,
        );
        assert!(m.contains("cuenta"), "{m}");

        let figshare_json = r#"{"files":[
            {"name":"link.txt","is_link_only":true,"download_url":"https://ndownloader.figshare.com/files/1"},
            {"name":"ao.pdf","size":3072404,"is_link_only":false,"download_url":"https://ndownloader.figshare.com/files/72900804"}
        ]}"#;
        let f = con(
            "https://acs.figshare.com/articles/journal_contribution/titulo/35461350",
            &[("api.figshare.com/v2/articles/35461350", figshare_json)],
        )
        .await
        .expect("figshare");
        assert_eq!(f.url, "https://ndownloader.figshare.com/files/72900804");
        assert_eq!(f.tamano, Some(3072404));

        let fig_malo = r#"{"files":[{"name":"x","download_url":"https://malo.example/x"}]}"#;
        let m = motivo(
            con(
                "https://figshare.com/articles/dataset/x/9",
                &[("api.figshare.com/v2/articles/9", fig_malo)],
            )
            .await,
        );
        assert!(m.contains("no es de este sitio"), "{m}");

        let hf_json = format!(
            r#"[{{"type":"file","path":"sub/model.safetensors","size":500,"lfs":{{"oid":"{sha}","size":500}}}}]"#
        );
        let hf = con(
            "https://huggingface.co/openai-community/gpt2/blob/main/sub/model.safetensors",
            &[("/api/models/openai-community/gpt2/tree/main/sub", &hf_json)],
        )
        .await
        .expect("hf");
        assert_eq!(
            hf.url,
            "https://huggingface.co/openai-community/gpt2/resolve/main/sub/model.safetensors"
        );
        assert_eq!(hf.sha256, Some(sha));
        assert_eq!(hf.tamano, Some(500));

        let wc_json = r#"{"query":{"pages":{"1":{"title":"File:Example.jpg","imageinfo":[{"url":"https://upload.wikimedia.org/wikipedia/commons/a/a9/Example.jpg","size":9022}]}}}}"#;
        let wc = con(
            "https://commons.wikimedia.org/wiki/File:Example.jpg",
            &[("commons.wikimedia.org/w/api.php", wc_json)],
        )
        .await
        .expect("commons");
        assert_eq!(
            wc.url,
            "https://upload.wikimedia.org/wikipedia/commons/a/a9/Example.jpg"
        );
        assert_eq!(wc.nombre.as_deref(), Some("Example.jpg"));
        assert_eq!(wc.tamano, Some(9022));

        let wc_missing = r#"{"query":{"pages":{"-1":{"title":"File:Nada.jpg","missing":""}}}}"#;
        let m = motivo(
            con(
                "https://commons.wikimedia.org/wiki/File:Nada.jpg",
                &[("commons.wikimedia.org/w/api.php", wc_missing)],
            )
            .await,
        );
        assert!(m.contains("no existe"), "{m}");
    }
}

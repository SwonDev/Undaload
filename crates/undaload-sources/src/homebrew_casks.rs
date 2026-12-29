//! Índice oficial completo de Homebrew Casks, buscado en local y con descarga segura cuando hay huella.
//! Incluye aplicaciones gratuitas y de pago; una licencia ausente no se presume libre.

use std::path::Path;

use serde_json::Value;

use crate::abierto::{Adjunto, Proyecto, Version};
use crate::source::SourceKind;

/// Catálogo validado que puede conservarse en caché local durante un día.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cask {
    /// Datos visibles en la búsqueda.
    pub proyecto: Proyecto,
    /// Instalador oficial y huella que publica Homebrew.
    pub version: Version,
    /// En un Mac con Apple Silicon necesita Rosetta: solo lo publican para Intel.
    pub pide_rosetta: bool,
    /// Desde qué macOS funciona, si lo dice.
    pub macos: Option<String>,
    /// Cómo se llaman en Aplicaciones las que pone: «OBS.app».
    pub apps: Vec<String>,
}

/// Convierte el índice completo de `formulae.brew.sh/api/cask.json` en entradas descargables.
pub fn parse_catalogo(cuerpo: &str) -> Result<Vec<Cask>, String> {
    let datos: Value = serde_json::from_str(cuerpo).map_err(|e| {
        format!(
            "Homebrew Casks: JSON no válido en línea {}, columna {}",
            e.line(),
            e.column()
        )
    })?;
    let lista = datos
        .as_array()
        .ok_or_else(|| "Homebrew Casks: respuesta sin catálogo".to_owned())?;
    Ok(lista.iter().filter_map(cask).collect())
}

/// Selecciona localmente coincidencias de nombre, token, descripción y página oficial.
#[must_use]
pub fn buscar<'a>(catalogo: &'a [Cask], consulta: &str) -> Vec<&'a Cask> {
    let palabras = crate::rank::palabras_clave(consulta);
    let mut encontrados: Vec<_> = catalogo
        .iter()
        .filter(|c| {
            let texto = crate::rank::palabras_clave(&format!(
                "{} {} {} {}",
                c.proyecto.id, c.proyecto.nombre, c.proyecto.descripcion, c.proyecto.web
            ))
            .join(" ");
            palabras.iter().all(|p| texto.contains(p))
        })
        .collect();
    encontrados.sort_by_key(|c| {
        let nombre = c.proyecto.nombre.to_lowercase();
        (!nombre.starts_with(&consulta.to_lowercase()), nombre)
    });
    encontrados.truncate(50);
    encontrados
}

/// Versión por token, sin pedir otra ficha a la red.
#[must_use]
pub fn version(catalogo: &[Cask], token: &str) -> Option<Version> {
    catalogo
        .iter()
        .find(|c| c.proyecto.id == token)
        .map(|c| c.version.clone())
}

fn cask(v: &Value) -> Option<Cask> {
    let token = texto(&v["token"])?;
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let homepage = https(&v["homepage"])?;
    let nombre = v["name"]
        .as_array()
        .and_then(|a| a.iter().filter_map(Value::as_str).next())
        .unwrap_or(token);
    let desc = texto(&v["desc"]).unwrap_or("Aplicación para macOS publicada como cask");
    let licencia = match texto(&v["license"]) {
        // Lo que no se sabe no se enseña.
        None => String::new(),
        Some(l)
            if l.eq_ignore_ascii_case(":commercial") || l.eq_ignore_ascii_case("commercial") =>
        {
            "Licencia comercial (Homebrew lo indica; puede ser de pago)".to_owned()
        }
        Some(l) => l.to_owned(),
    };
    let version = texto(&v["version"]).unwrap_or("versión sin indicar");
    let archivo = adjunto(v);
    let proyecto = Proyecto {
        forja: SourceKind::HomebrewCasks,
        id: token.to_owned(),
        autor: reqwest::Url::parse(homepage)
            .ok()?
            .host_str()?
            .trim_start_matches("www.")
            .to_owned(),
        nombre: nombre.to_owned(),
        descripcion: desc.to_owned(),
        estrellas: 0,
        licencia: Some(licencia).filter(|l| !l.is_empty()),
        lenguaje: None,
        actualizado: None,
        archivado: v["deprecated"] == Value::Bool(true) || v["disabled"] == Value::Bool(true),
        web: homepage.to_owned(),
        rama: String::new(),
    };
    if proyecto.archivado {
        return None;
    }
    Some(Cask {
        proyecto,
        version: Version {
            etiqueta: version.to_owned(),
            fecha: None,
            archivos: archivo.into_iter().collect(),
        },
        pide_rosetta: v["caveats_rosetta"] == Value::Bool(true),
        macos: v["depends_on"]["macos"][">="]
            .as_array()
            .and_then(|a| a.first())
            .and_then(texto)
            .filter(|m| m.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .map(str::to_owned),
        apps: apps(v),
    })
}

/// Un cask puede ponerle otro nombre al instalar: `["Faro 2.app", {"target": "Faro.app"}]`.
fn apps(v: &Value) -> Vec<String> {
    let piezas = v["artifacts"].as_array().into_iter().flatten();
    piezas
        .filter_map(|p| p["app"].as_array())
        .filter_map(|a| {
            let destino = a.iter().find_map(|x| texto(&x["target"]));
            destino.or_else(|| a.first().and_then(texto))
        })
        .filter_map(|n| n.rsplit('/').next())
        .filter(|n| undaload_sistema::es_app(Path::new(n)))
        .map(str::to_owned)
        .collect()
}

fn adjunto(v: &Value) -> Option<Adjunto> {
    let download = https(&v["url"])?;
    let filename = download
        .split(['?', '#'])
        .next()?
        .rsplit('/')
        .next()?
        .replace("%20", " ");
    let extension = filename.to_ascii_lowercase();
    if !(extension.ends_with(".dmg") || extension.ends_with(".zip") || extension.ends_with(".pkg"))
        || filename.contains(['\\', '\n', '\r'])
    {
        return None;
    }
    let sha256 = texto(&v["sha256"])?;
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Adjunto {
        nombre: filename,
        url: download.to_owned(),
        tamano: None,
        sha256: Some(sha256.to_ascii_lowercase()),
        git: None,
    })
}

fn texto(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn https(v: &Value) -> Option<&str> {
    let url = texto(v)?;
    let parsed = reqwest::Url::parse(url).ok()?;
    (parsed.scheme() == "https" && parsed.host_str().is_some()).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDICE: &str = r#"[
      {"token":"editor","name":["Editor"],"desc":"Editor de vídeo","homepage":"https://editor.example/","url":"https://editor.example/Editor.zip","version":"2.0","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","license":null},
      {"token":"pro","name":["Pro"],"desc":"Editor de pago","homepage":"https://pro.example/","url":"https://pro.example/Pro.dmg","version":"3.0","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","license":":commercial"},
      {"token":"sin-huella","name":["No válido"],"homepage":"https://example/","url":"https://example/a.dmg","sha256":"no_check"},
      {"token":"instalador","name":["Instalador"],"homepage":"https://example/","url":"https://example/a.pkg","sha256":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"}
    ]"#;

    #[test]
    fn filtra_en_local_y_conserva_permiso_y_sha256() {
        let catalogo = parse_catalogo(INDICE).expect("catálogo");
        assert_eq!(catalogo.len(), 4);
        assert_eq!(buscar(&catalogo, "vídeo").len(), 1);
        assert_eq!(catalogo[0].proyecto.licencia.as_deref(), None);
        assert_eq!(
            catalogo[1].proyecto.licencia.as_deref(),
            Some("Licencia comercial (Homebrew lo indica; puede ser de pago)")
        );
        assert_eq!(
            catalogo[0].version.archivos[0].sha256.as_deref(),
            Some("a".repeat(64).as_str())
        );
        assert_eq!(
            version(&catalogo, "pro").map(|v| v.etiqueta),
            Some("3.0".to_owned())
        );
        assert!(version(&catalogo, "sin-huella").is_some_and(|v| v.archivos.is_empty()));
        assert_eq!(
            version(&catalogo, "instalador")
                .and_then(|v| v.archivos.first().cloned())
                .map(|a| a.nombre),
            Some("a.pkg".to_owned())
        );
    }

    /// Como lo publican OBS, `OpenRA` y uno que cambia de nombre, el 26-dic-2026.
    #[test]
    fn dice_que_macos_pide_y_como_se_llama_lo_que_pone() {
        let de = |token: &str, resto: &str| {
            let cuerpo =
                format!(r#"[{{"token":"{token}","homepage":"https://ejemplo.org/",{resto}}}]"#);
            parse_catalogo(&cuerpo).expect("catálogo").remove(0)
        };
        let obs = de(
            "obs",
            r#""depends_on":{"macos":{">=":["13"]}},"artifacts":[{"uninstall":[]},{"app":["OBS.app"]}]"#,
        );
        assert_eq!(obs.macos.as_deref(), Some("13"));
        assert_eq!(obs.apps, ["OBS.app"]);
        let openra = de(
            "openra",
            r#""depends_on":{"macos":{}},"artifacts":[{"app":["OpenRA - Dune 2000.app"]},{"app":["OpenRA - Red Alert.app"]}]"#,
        );
        assert_eq!((openra.macos, openra.apps.len()), (None, 2));
        let otro = de(
            "faro",
            r#""depends_on":{"macos":{">=":["<b>13</b>"]}},"artifacts":[{"app":["sub/Faro 2.app",{"target":"Faro.app"}]},{"pkg":["a.pkg"]}]"#,
        );
        assert_eq!((otro.macos, otro.apps), (None, vec!["Faro.app".to_owned()]));
    }

    #[test]
    fn acepta_el_cask_vlc_de_la_respuesta_guardada() {
        let body = format!(
            "[{}]",
            include_str!("../tests/fixtures/homebrew_cask_vlc.json")
        );
        let catalogo = parse_catalogo(&body).expect("cask guardado");
        assert_eq!(catalogo[0].proyecto.id, "vlc");
        assert_eq!(
            catalogo[0].version.archivos[0].sha256.as_deref(),
            Some("64a89d93cdd30b0e97131743e246373db82d6826ea882d265d46d74b136da2b7")
        );
    }
}

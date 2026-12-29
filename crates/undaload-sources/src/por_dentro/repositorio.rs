//! GitHub y GitLab: las versiones que ha publicado un proyecto y lo que cambia en cada una.

use serde_json::Value;

use super::{Publicada, llano};
use crate::abierto::{self, Proyecto};
use crate::explorar::Escrito;
use crate::source::SourceKind;

/// Versiones que se piden.
const VERSIONES: usize = 8;

/// Ruta de sus últimas versiones; `None` si esa forja no las da.
#[must_use]
pub fn ruta_de_versiones(p: &Proyecto) -> Option<String> {
    match p.forja {
        SourceKind::GitHub => Some(format!("/repos/{}/releases?per_page={VERSIONES}", p.id)),
        SourceKind::GitLab => Some(format!(
            "/api/v4/projects/{}/releases?per_page={VERSIONES}",
            p.id
        )),
        _ => None,
    }
}

/// Lee sus versiones, la más nueva delante.
#[must_use]
pub fn leer_versiones(p: &Proyecto, cuerpo: &str) -> Vec<Publicada> {
    let Ok(Value::Array(lista)) = serde_json::from_str(cuerpo) else {
        return Vec::new();
    };
    let de_gitlab = p.forja == SourceKind::GitLab;
    lista
        .iter()
        .filter(|v| v["draft"] != Value::Bool(true))
        .filter_map(|v| {
            let nombre = llano(v["tag_name"].as_str()?, 60);
            let (cuando, dice) = if de_gitlab {
                ("released_at", "description")
            } else {
                ("published_at", "body")
            };
            let version = (!de_gitlab)
                .then(|| abierto::version_de_github(v))
                .flatten();
            let tamano = version
                .as_ref()
                .and_then(|v| abierto::para_este_mac(p, v))
                .and_then(|a| a.tamano);
            (!nombre.is_empty()).then(|| Publicada {
                nombre,
                fecha: v[cuando].as_str().and_then(abierto::fecha),
                tamano,
                novedades: Escrito::de_markdown(v[dice].as_str().unwrap_or_default()),
                de_prueba: v["prerelease"] == Value::Bool(true),
            })
        })
        .take(VERSIONES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSIONES_DE_UNO: &str = include_str!("../../tests/fixtures/github_versiones.json");

    fn proyecto(forja: SourceKind, id: &str) -> Proyecto {
        Proyecto {
            forja,
            id: id.to_owned(),
            autor: "exelban".to_owned(),
            nombre: "stats".to_owned(),
            descripcion: String::new(),
            estrellas: 0,
            licencia: None,
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: String::new(),
            rama: "master".to_owned(),
        }
    }

    #[test]
    fn cada_version_dice_que_cambia_cuando_salio_y_si_es_de_prueba() {
        let p = proyecto(SourceKind::GitHub, "exelban/stats");
        let v = leer_versiones(&p, VERSIONES_DE_UNO);
        assert_eq!(v.len(), 3);
        assert_eq!(
            (v[0].nombre.as_str(), v[0].tamano),
            ("v3.1.6", Some(9_013_507))
        );
        assert!(v[0].fecha.is_some() && !v[0].de_prueba && v[1].de_prueba);
        assert!(matches!(&v[0].novedades, Escrito::Markdown(m) if m.contains("## Bug fixes")));
        assert!(leer_versiones(&p, "{\"message\":\"Not Found\"}").is_empty());
    }

    #[test]
    fn solo_se_pregunta_a_quien_las_da() {
        let ruta = |f, id| ruta_de_versiones(&proyecto(f, id));
        assert_eq!(
            ruta(SourceKind::GitHub, "a/b").as_deref(),
            Some("/repos/a/b/releases?per_page=8")
        );
        assert!(ruta(SourceKind::GitLab, "12").is_some());
        assert_eq!(ruta(SourceKind::Homebrew, "x"), None);
    }
}

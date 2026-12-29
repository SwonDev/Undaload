//! Mods y paquetes de Modrinth, con su juego, versión, cargador y licencia. Solo se abre su página:
//! el servidor de sus archivos e iconos no admite programas (`robots.txt`).

use serde_json::Value;

use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{fecha, json_u64, resultado, texto_json};

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    format!("/v2/search?query={}&limit=30", encode_component(texto))
}

/// Las etiquetas que dicen con qué cargador funciona.
const CARGADORES: [(&str, &str); 6] = [
    ("fabric", "Fabric"),
    ("forge", "Forge"),
    ("neoforge", "NeoForge"),
    ("quilt", "Quilt"),
    ("paper", "Paper"),
    ("datapack", "Datapack"),
];

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("modrinth: {e}"))?;
    let Some(proyectos) = v["hits"].as_array() else {
        return Err("modrinth: respuesta sin resultados".to_owned());
    };
    Ok(proyectos.iter().filter_map(uno).collect())
}

fn uno(proyecto: &Value) -> Option<SearchHit> {
    let nombre = texto_json(&proyecto["title"])?;
    let slug = texto_json(&proyecto["slug"]).filter(|s| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-!@$()+,'".contains(&b))
    })?;
    let (tipo, clase) = match texto_json(&proyecto["project_type"])? {
        "mod" => ("mod", "Mod"),
        "modpack" => ("modpack", "Paquete de mods"),
        "resourcepack" => ("resourcepack", "Paquete de recursos"),
        "shader" => ("shader", "Shader"),
        "plugin" => ("plugin", "Plugin"),
        "datapack" => ("datapack", "Datapack"),
        _ => return None,
    };
    let etiquetas: Vec<&str> = proyecto["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let cargadores: Vec<&str> = CARGADORES
        .iter()
        .filter(|(id, _)| etiquetas.contains(id))
        .map(|(_, n)| *n)
        .collect();
    // La última versión del juego, sin las candidatas.
    let version = proyecto["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .rfind(|v| v.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
    let mut titulo = format!("{nombre} · {clase} de Minecraft");
    if let Some(version) = version {
        titulo.push_str(&format!(" {version}"));
    }
    if !cargadores.is_empty() {
        titulo.push_str(&format!(" · {}", cargadores.join(", ")));
    }
    let mut hit = resultado(SourceKind::Modrinth, Category::Recursos, titulo);
    hit.category_code = Some(Recurso::Mod.id().to_owned());
    hit.source_url = Some(format!("https://modrinth.com/{tipo}/{slug}"));
    hit.grabs = json_u64(&proyecto["downloads"]);
    hit.added = proyecto["date_modified"].as_str().and_then(fecha);
    hit.procedencia.autor = texto_json(&proyecto["author"]).map(str::to_owned);
    hit.procedencia.licencia = texto_json(&proyecto["license"]).map(str::to_owned);
    Some(hit)
}

//! Internet Archive, y LibriVox, que guarda ahí lo suyo: lo que se cuenta de una obra, sus pistas, sus archivos y lo que
//! opina la gente. Todo va en una respuesta, la de sus metadatos.

use serde_json::Value;

use super::{Pista, PorDentro, Que, Resena, llano};
use crate::adaptadores::comunes::fecha;
use crate::explorar::Escrito;
use crate::magnet::encode_component;

/// Lo que se enseña de cada cosa.
const PISTAS: usize = 300;
const ARCHIVOS: usize = 200;
const RESENAS: usize = 12;
const ETIQUETAS: usize = 12;

/// Lee los metadatos de `id`.
#[must_use]
pub fn leer(id: &str, v: &Value) -> PorDentro {
    let m = &v["metadata"];
    let nada = Vec::new();
    let archivos = v["files"].as_array().unwrap_or(&nada);
    let mut p = PorDentro::default();
    if let Some(cuenta) = varios(&m["description"]).first() {
        p.textos.push((Que::Cuenta, Escrito::de_html(cuenta)));
    }
    p.etiquetas = varios(&m["subject"])
        .iter()
        .flat_map(|s| s.split(';'))
        .map(|e| llano(e, 40))
        .filter(|e| !e.is_empty())
        .take(ETIQUETAS)
        .collect();
    for (nombre, cual) in [
        ("Autor", "creator"),
        ("Año", "year"),
        ("Duración", "runtime"),
    ] {
        let dicho: Vec<String> = varios(&m[cual])
            .iter()
            .map(|t| llano(t, 120))
            .filter(|t| !t.is_empty())
            .take(3)
            .collect();
        if !dicho.is_empty() {
            p.datos.push((nombre, dicho.join(", ")));
        }
    }
    p.pistas = pistas(id, archivos);
    p.archivos = archivos
        .iter()
        .filter(|a| a["source"].as_str() == Some("original"))
        .filter(|a| a["format"].as_str() != Some("Metadata"))
        .filter_map(|a| Some((nombre(a)?.to_owned(), numero(&a["size"]))))
        .take(ARCHIVOS)
        .collect();
    let resenas = v["reviews"].as_array().unwrap_or(&nada);
    let notas: Vec<f32> = resenas
        .iter()
        .filter_map(|r| numero(&r["stars"]))
        .filter(|n| (1..=5).contains(n))
        .map(|n| n as f32)
        .collect();
    if !notas.is_empty() {
        p.nota = Some((notas.iter().sum::<f32>() / notas.len() as f32, notas.len()));
    }
    p.resenas = resenas.iter().filter_map(resena).take(RESENAS).collect();
    p
}

/// Un campo puede ser un texto o una lista de ellos.
fn varios(v: &Value) -> Vec<&str> {
    match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(l) => l.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Sus números van unas veces como número y otras como texto.
fn numero(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn nombre(a: &Value) -> Option<&str> {
    a["name"].as_str().filter(|n| {
        !n.is_empty()
            && n.len() <= 240
            && !n.starts_with('/')
            && !n.split('/').any(|t| matches!(t, "" | "." | ".."))
            && !n.chars().any(|c| c.is_control() || c == '\\')
    })
}

/// Lo que se oye, en su orden. De cada pista hay varias copias: basta la pequeña.
fn pistas(id: &str, archivos: &[Value]) -> Vec<Pista> {
    let de = |formato: &str| -> Vec<&Value> {
        archivos
            .iter()
            .filter(|a| a["format"].as_str() == Some(formato))
            .collect()
    };
    let suyas = ["64Kbps MP3", "128Kbps MP3", "VBR MP3", "Ogg Vorbis"]
        .into_iter()
        .map(de)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let mut lista: Vec<(&str, Pista)> = suyas
        .into_iter()
        .filter_map(|a| {
            let archivo = nombre(a)?;
            let titulo = a["title"]
                .as_str()
                .map(|t| llano(t, 160))
                .filter(|t| !t.is_empty());
            let titulo = titulo.unwrap_or_else(|| {
                let solo = archivo.rsplit('/').next().unwrap_or(archivo);
                solo.rsplit_once('.')
                    .map_or(solo, |(n, _)| n)
                    .replace('_', " ")
            });
            Some((
                archivo,
                Pista {
                    titulo,
                    segundos: a["length"].as_str().and_then(segundos),
                    url: direccion(id, archivo),
                },
            ))
        })
        .collect();
    lista.sort_by_key(|(a, _)| *a);
    lista.into_iter().map(|(_, p)| p).take(PISTAS).collect()
}

fn direccion(id: &str, archivo: &str) -> String {
    let ruta: Vec<String> = archivo.split('/').map(encode_component).collect();
    format!(
        "https://archive.org/download/{}/{}",
        encode_component(id),
        ruta.join("/")
    )
}

/// «1670.78», «27:50» o «1:02:03».
fn segundos(dicho: &str) -> Option<u32> {
    let mut total = 0.0_f64;
    for parte in dicho.trim().split(':') {
        total = total * 60.0
            + parte
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.0)?;
    }
    (1.0..1e7).contains(&total).then(|| total.round() as u32)
}

fn resena(r: &Value) -> Option<Resena> {
    let texto = llano(r["reviewbody"].as_str()?, 1_200);
    (!texto.is_empty()).then(|| Resena {
        quien: llano(r["reviewer"].as_str().unwrap_or_default(), 60),
        nota: numero(&r["stars"])
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| (1..=5).contains(n)),
        titulo: llano(r["reviewtitle"].as_str().unwrap_or_default(), 120),
        texto,
        fecha: r["reviewdate"].as_str().and_then(fecha),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIJOTE: &str = include_str!("../../tests/fixtures/archive_quijote_metadatos.json");

    #[test]
    fn de_un_audiolibro_salen_sus_capitulos_y_lo_que_opinan() {
        let v: Value = serde_json::from_str(QUIJOTE).unwrap();
        let p = leer("don_quijote_vol1_0706_librivox", &v);
        assert_eq!(p.pistas.len(), 3);
        assert_eq!(p.pistas[0].titulo, "01: Tasa & El Rey");
        assert_eq!(p.pistas[0].segundos, Some(420));
        assert!(
            p.pistas[0]
                .url
                .ends_with("/quijote_vol1_01_cervantes_64kb.mp3")
        );
        assert!(matches!(&p.textos[..], [(Que::Cuenta, Escrito::Html(h))] if h.contains("<i>")));
        assert!(p.etiquetas.contains(&"adventure".to_owned()));
        assert_eq!(
            p.datos[0],
            ("Autor", "Miguel de Cervantes Saavedra".to_owned())
        );
        assert_eq!(p.resenas.len(), 2);
        // Una pregunta no lleva nota.
        assert_eq!((p.resenas[0].nota, p.resenas[1].nota), (Some(4), None));
        assert_eq!(p.nota, Some((4.0, 1)));
        assert!(p.archivos.iter().all(|(n, _)| !n.contains("64kb")));
    }

    #[test]
    fn lo_raro_no_lleva_fuera_de_su_carpeta() {
        let v = serde_json::json!({"files": [
            {"name": "../x.mp3", "format": "VBR MP3", "source": "original"},
            {"name": "a b/1.mp3", "format": "VBR MP3", "source": "original", "length": "1:02:03"},
            {"name": "c\\d.mp3", "format": "VBR MP3", "source": "original"},
        ]});
        let p = leer("x", &v);
        assert_eq!(p.pistas.len(), 1);
        assert_eq!(
            p.pistas[0].url,
            "https://archive.org/download/x/a%20b/1.mp3"
        );
        assert_eq!(p.pistas[0].segundos, Some(3_723));
        assert_eq!(p.archivos.len(), 1);
        assert_eq!(leer("x", &Value::Null), PorDentro::default());
    }
}

//! Ninguna respuesta grabada ni ninguna lista del código puede llevar nada de lo que se veta. Dice en qué archivo está
//! y cuántos hay, nunca qué pone.

use undaload_encierro as _;

use std::collections::HashSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use undaload_sources::veto::{Donde, enlace_vetado, vetado};

const SE_LEEN: [&str; 9] = [
    "json", "jsonl", "tsv", "csv", "txt", "xml", "html", "rss", "gz",
];

fn juntar(carpeta: &Path, archivos: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            if ruta.file_name().is_none_or(|n| n != "target") {
                juntar(&ruta, archivos);
            }
        } else if ruta.ends_with("undaload-sources/datos/veto.txt") {
            // Las raíces del filtro van codificadas: sus letras salen al azar y no son títulos.
        } else if ruta
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| SE_LEEN.contains(&e))
        {
            archivos.push(ruta);
        }
    }
}

fn leer(ruta: &Path) -> String {
    let bytes = std::fs::read(ruta).unwrap_or_default();
    let mut suelto = Vec::new();
    if ruta.extension().is_some_and(|e| e == "gz")
        && flate2::read::GzDecoder::new(bytes.as_slice())
            .read_to_end(&mut suelto)
            .is_ok()
    {
        return String::from_utf8_lossy(&suelto).into_owned();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Los textos de un archivo: los de un JSON, o los trozos de cada línea de lo demás.
fn textos(contenido: &str) -> HashSet<String> {
    fn de_json(valor: &serde_json::Value, textos: &mut HashSet<String>) {
        match valor {
            serde_json::Value::String(t) => {
                textos.insert(t.clone());
            }
            serde_json::Value::Array(lista) => lista.iter().for_each(|v| de_json(v, textos)),
            serde_json::Value::Object(campos) => campos.values().for_each(|v| de_json(v, textos)),
            _ => {}
        }
    }
    let mut textos = HashSet::new();
    if let Ok(json) = serde_json::from_str(contenido) {
        de_json(&json, &mut textos);
    } else {
        let trozos = contenido.split(['\n', '\t', '<', '>', '"']);
        textos.extend(trozos.map(str::to_owned));
    }
    textos
}

#[test]
fn ninguna_cinta_ni_lista_lleva_nada_vetado() {
    let codigo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("la carpeta de los crates");
    let mut archivos = Vec::new();
    juntar(codigo, &mut archivos);
    assert!(archivos.len() > 100, "no se han encontrado las cintas");
    let siguiente = AtomicUsize::new(0);
    let malos: Vec<String> = std::thread::scope(|hilos| {
        let mirando: Vec<_> = (0..8)
            .map(|_| {
                hilos.spawn(|| {
                    let mut suyos = Vec::new();
                    while let Some(ruta) = archivos.get(siguiente.fetch_add(1, Ordering::Relaxed)) {
                        let textos = textos(&leer(ruta));
                        let caen = textos
                            .iter()
                            .filter(|t| t.len() > 5)
                            .filter(|t| {
                                vetado(t, Donde::Corriente) || t.contains("://") && enlace_vetado(t)
                            })
                            .count();
                        if caen > 0 {
                            let corta = ruta.strip_prefix(codigo).unwrap_or(ruta);
                            suyos.push(format!("{} ({caen})", corta.display()));
                        }
                    }
                    suyos
                })
            })
            .collect();
        mirando
            .into_iter()
            .flat_map(|h| h.join().expect("se lee"))
            .collect()
    });
    assert!(malos.is_empty(), "llevan algo vetado: {malos:?}");
}

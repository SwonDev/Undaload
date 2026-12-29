//! Modelos de Hugging Face: solo los de licencia abierta y sin acceso restringido. Funciones puras;
//! [`crate::abierto`] las usa como otro catálogo de proyectos.
//!
//! Cada archivo de pesos se baja fijado a la versión vista y con el SHA-256 que publica el propio
//! catálogo, así que lo que llega es exactamente lo que se enseñó.

use serde_json::Value;

use crate::abierto::{Adjunto, Proyecto, Version, fecha, limpio};
use crate::cuentas::Sitio;
use crate::explorar::plan::{self, Hoja};
use crate::explorar::{Clase, Encaje, Equipo, Licencia, Opcion, Tarjeta};
use crate::magnet::{decodificar, encode_component};
use crate::source::SourceKind;

/// Licencias que dejan usar, estudiar, cambiar y redistribuir el modelo para cualquier fin. Las
/// propias de cada empresa (`llama`, `gemma`, `openrail`, `other`) ponen condiciones de uso.
const LIBRES: [&str; 17] = [
    "apache-2.0",
    "mit",
    "bsd-2-clause",
    "bsd-3-clause",
    "isc",
    "zlib",
    "bsl-1.0",
    "artistic-2.0",
    "unlicense",
    "cc0-1.0",
    "cc-by-4.0",
    "cc-by-sa-4.0",
    "mpl-2.0",
    "gpl-3.0",
    "lgpl-3.0",
    "agpl-3.0",
    "cdla-permissive-2.0",
];

/// Modelos por consulta.
const POR_PAGINA: u8 = 50;

/// Ruta de búsqueda, los más descargados primero.
#[must_use]
pub fn ruta_busqueda(texto: &str) -> String {
    let q = encode_component(texto.trim());
    let campos: String = [
        "gated",
        "private",
        "tags",
        "likes",
        "sha",
        "lastModified",
        "pipeline_tag",
    ]
    .map(|c| format!("&expand%5B%5D={c}"))
    .concat();
    format!("/api/models?search={q}&sort=downloads&limit={POR_PAGINA}{campos}")
}

/// Lee una búsqueda.
pub(crate) fn parse_busqueda(cuerpo: &str) -> Result<Vec<Proyecto>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("huggingface: {e}"))?;
    let lista = v.as_array().ok_or("huggingface: respuesta sin lista")?;
    Ok(lista.iter().filter_map(modelo).collect())
}

/// Un modelo, si es de todos: sin formularios de acceso y con licencia libre.
fn modelo(m: &Value) -> Option<Proyecto> {
    // `gated` es `false` o el tipo de formulario: solo vale lo primero.
    if m["gated"] != Value::Bool(false) || m["private"] == Value::Bool(true) {
        return None;
    }
    let id = m["id"].as_str()?;
    let (autor, nombre) = id.split_once('/')?;
    if !es_nombre(autor) || !es_nombre(nombre) {
        return None;
    }
    let licencia = m["tags"]
        .as_array()?
        .iter()
        .filter_map(|t| t.as_str()?.strip_prefix("license:"))
        .find(|l| LIBRES.contains(l))?;
    let revision = m["sha"].as_str().filter(|s| es_hexadecimal(s, 40))?;
    Some(Proyecto {
        forja: SourceKind::HuggingFace,
        id: id.to_owned(),
        autor: autor.to_owned(),
        nombre: nombre.to_owned(),
        descripcion: m["pipeline_tag"]
            .as_str()
            .map(|t| format!("Modelo de IA ({})", limpio(t)))
            .unwrap_or_else(|| "Modelo de IA".to_owned()),
        estrellas: m["likes"].as_u64().unwrap_or(0),
        licencia: Some(licencia.to_owned()),
        lenguaje: None,
        actualizado: m["lastModified"].as_str().and_then(fecha),
        archivado: false,
        web: format!("https://huggingface.co/{id}"),
        rama: revision.to_owned(),
    })
}

fn es_nombre(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub(crate) fn es_hexadecimal(s: &str, largo: usize) -> bool {
    s.len() == largo && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Ruta de los archivos de la versión vista.
pub(crate) fn ruta_version(p: &Proyecto) -> String {
    format!("/api/models/{}/tree/{}?recursive=true", p.id, p.rama)
}

/// Los archivos de pesos: los que Hugging Face guarda aparte y firma con SHA-256. El `oid` de los
/// demás es el de git y no sirve como huella.
pub(crate) fn parse_version(p: &Proyecto, cuerpo: &str) -> Result<Option<Version>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("huggingface: {e}"))?;
    let lista = v.as_array().ok_or("huggingface: respuesta sin lista")?;
    let mut archivos: Vec<Adjunto> = lista.iter().filter_map(|a| archivo(p, a)).collect();
    if archivos.is_empty() {
        return Ok(None);
    }
    archivos.extend(lista.iter().filter_map(|a| de_al_lado(p, a)));
    // El que conviene, el primero: la ficha no enseña más que un número de archivos.
    if let Some(i) = por_defecto(&archivos) {
        archivos[..=i].rotate_right(1);
    }
    Ok(Some(Version {
        etiqueta: p.rama.chars().take(7).collect(),
        fecha: p.actualizado,
        archivos,
    }))
}

fn archivo(p: &Proyecto, a: &Value) -> Option<Adjunto> {
    let sha256 = a["lfs"]["oid"].as_str().filter(|h| es_hexadecimal(h, 64))?;
    adjunto(p, a, a["lfs"]["size"].as_u64(), Some(sha256), None)
}

/// Los ajustes, el vocabulario y el código que acompañan a un modelo: son pequeños y solo llevan la huella de git.
fn de_al_lado(p: &Proyecto, a: &Value) -> Option<Adjunto> {
    const VALEN: [&str; 8] = [
        ".json",
        ".txt",
        ".model",
        ".jinja",
        ".tiktoken",
        ".vocab",
        ".spm",
        ".py",
    ];
    let ruta = a["path"].as_str()?;
    let git = a["oid"].as_str().filter(|h| es_hexadecimal(h, 40))?;
    (a["lfs"].is_null() && VALEN.iter().any(|e| ruta.ends_with(e)))
        .then(|| adjunto(p, a, a["size"].as_u64(), None, Some(git)))
        .flatten()
}

fn adjunto(
    p: &Proyecto,
    a: &Value,
    tamano: Option<u64>,
    sha256: Option<&str>,
    git: Option<&str>,
) -> Option<Adjunto> {
    let ruta = a["path"].as_str()?;
    if ruta.split('/').any(|t| matches!(t, "" | "." | ".."))
        || ruta.chars().any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let codificada: Vec<String> = ruta.split('/').map(encode_component).collect();
    Some(Adjunto {
        nombre: ruta.replace('/', "-"),
        url: format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            p.id,
            p.rama,
            codificada.join("/")
        ),
        tamano,
        sha256: sha256.map(str::to_ascii_lowercase),
        git: git.map(str::to_ascii_lowercase),
    })
}

/// Lo que se baja de un modelo sin elegir a mano.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elegido {
    /// Lo mismo que se elegiría en Explorar.
    pub opcion: Opcion,
    /// Sus archivos, en el mismo orden: delante, el modelo o su primera parte; detrás, lo que necesita al lado.
    pub archivos: Vec<Adjunto>,
    /// Qué distingue a esta compresión, si es la que conviene en este Mac y se sabe su memoria.
    pub porque: Option<&'static str>,
    /// Si cabe.
    pub encaje: Encaje,
}

/// Lo que conviene bajar de esa versión con la memoria de `equipo`, entero. Si no cabe ninguno, el de siempre, diciéndolo.
/// `None` si hay que saber cuál se quiere.
#[must_use]
pub fn elegido(p: &Proyecto, version: &Version, equipo: Option<Equipo>) -> Option<Elegido> {
    let clase = clase(p);
    let de_siempre = por_defecto(&version.archivos).map(|i| ruta_de(&version.archivos[i]));
    let opciones = plan::opciones(&p.id, &p.rama, clase, &hojas(version), equipo);
    let lleva = |o: &&Opcion| {
        let suyo = |ruta: &String| o.archivos.iter().any(|x| x.ruta == *ruta);
        de_siempre.as_ref().is_some_and(suyo)
    };
    let opcion = opciones
        .iter()
        .find(|o| o.recomendada)
        .or_else(|| opciones.iter().find(lleva))
        .or_else(|| opciones.first().filter(|_| opciones.len() == 1))?
        .clone();
    let suyo = |ruta: &str| {
        version
            .archivos
            .iter()
            .find(|a| ruta_de(a) == ruta)
            .cloned()
    };
    let archivos: Option<Vec<Adjunto>> = opcion.archivos.iter().map(|x| suyo(&x.ruta)).collect();
    Some(Elegido {
        archivos: archivos.filter(|a| !a.is_empty())?,
        porque: equipo
            .filter(|_| opcion.recomendada)
            .map(|_| opcion.explicacion),
        encaje: opcion.encaje(clase, equipo),
        opcion,
    })
}

/// Qué clase es, por la tarea que dice su ficha.
fn clase(p: &Proyecto) -> Clase {
    match &p.descripcion {
        d if d.contains("-to-image") => Clase::Imagen,
        d if d.contains("-to-video") => Clase::Video,
        d if d.contains("speech-recognition") => Clase::Transcribir,
        d if d.contains("-to-speech") => Clase::Voz,
        _ => Clase::Chat,
    }
}

/// El mismo modelo, como lo conoce Explorar.
#[must_use]
pub fn tarjeta(p: &Proyecto) -> Tarjeta {
    Tarjeta {
        sitio: Sitio::HuggingFace,
        id: p.id.clone(),
        nombre: p.nombre.clone(),
        autor: p.autor.clone(),
        clase: clase(p),
        muestras: Vec::new(),
        base: None,
        licencia: Licencia::default(),
        condiciones: None,
        bajadas: 0,
        gusta: p.estrellas,
        publicado: p.actualizado,
        millones: None,
        ocupa: None,
        a_ojo: false,
        disparadores: Vec::new(),
        adultos: false,
        revision: Some(p.rama.clone()),
        web: p.web.clone(),
    }
}

fn hojas(version: &Version) -> Vec<Hoja> {
    let hoja = |a: &Adjunto| Hoja {
        ruta: ruta_de(a),
        tamano: a.tamano,
        sha256: a.sha256.clone(),
        git: a.git.clone(),
    };
    version.archivos.iter().map(hoja).collect()
}

/// Dónde está en el repositorio: lo dice su dirección. El nombre con que se baja lleva sus carpetas pegadas.
fn ruta_de(a: &Adjunto) -> String {
    let tras_la_revision = a
        .url
        .split_once("/resolve/")
        .and_then(|(_, r)| r.split_once('/'));
    tras_la_revision.map_or_else(
        || a.nombre.clone(),
        |(_, ruta)| {
            let tramos: Vec<String> = ruta.split('/').map(decodificar).collect();
            tramos.join("/")
        },
    )
}

/// El archivo que basta por sí solo: un GGUF entero (mejor `Q4_K_M`) o el único `safetensors`.
/// `None` si el modelo va en trozos o hay que saber cuál se quiere.
pub(crate) fn por_defecto(archivos: &[Adjunto]) -> Option<usize> {
    // Complementos de otro modelo, no el modelo.
    const COMPLEMENTOS: [&str; 6] = ["mmproj", "mtp", "dflash", "draft", "imatrix", "lora"];
    let enteros = |extension: &str| -> Vec<(usize, String)> {
        archivos
            .iter()
            .enumerate()
            .map(|(i, a)| (i, a.nombre.to_ascii_lowercase()))
            .filter(|(_, n)| {
                n.ends_with(extension)
                    && !n.contains("-of-")
                    && !COMPLEMENTOS.iter().any(|c| n.contains(c))
            })
            .collect()
    };
    let mut gguf = enteros(".gguf");
    // Los de la raíz del repositorio son los principales; lo de las carpetas, variantes.
    gguf.sort_by_key(|(i, _)| {
        let tras_la_revision = archivos[*i].url.split("/resolve/").nth(1);
        tras_la_revision.map_or(0, |r| r.matches('/').count())
    });
    let preferido = ["q4_k_m", "q4_k", "q4"]
        .iter()
        .find_map(|marca| gguf.iter().find(|(_, n)| n.contains(marca)));
    if let Some((i, _)) = preferido {
        return Some(*i);
    }
    match (gguf.as_slice(), enteros(".safetensors").as_slice()) {
        ([(i, _)], _) | ([], [(i, _)]) => Some(*i),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn modelo(archivos: &[(&str, u64)]) -> (Proyecto, Version) {
        let p = Proyecto {
            forja: SourceKind::HuggingFace,
            id: "a/Faro-8B-GGUF".to_owned(),
            autor: "a".to_owned(),
            nombre: "Faro-8B-GGUF".to_owned(),
            descripcion: "Modelo de IA (text-generation)".to_owned(),
            estrellas: 0,
            licencia: Some("mit".to_owned()),
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: "https://huggingface.co/a/Faro-8B-GGUF".to_owned(),
            rama: "c".repeat(40),
        };
        let hojas: Vec<Value> = archivos
            .iter()
            .map(|(ruta, bytes)| {
                serde_json::json!({"path": ruta, "lfs": {"oid": "a".repeat(64), "size": bytes}})
            })
            .collect();
        let version = parse_version(&p, &Value::from(hojas).to_string());
        (p.clone(), version.expect("se lee").expect("tiene archivos"))
    }

    fn baja(archivos: &[(&str, u64)], memoria_gib: f64) -> (Vec<String>, Elegido) {
        let (p, v) = modelo(archivos);
        let e = elegido(&p, &v, Some(Equipo { memoria_gib })).expect("hay uno");
        (e.archivos.iter().map(|a| a.nombre.clone()).collect(), e)
    }

    #[test]
    fn se_baja_lo_que_conviene_a_la_memoria_con_lo_que_va_junto() {
        let archivos = [
            ("Faro-8B-Q2_K.gguf", 3 * GB),
            ("Faro-8B-Q4_K_M.gguf", 5 * GB),
            ("Faro-8B-Q6_K.gguf", 7 * GB),
            ("Faro-8B-Q8_0.gguf", 9 * GB),
            ("Faro-8B-LoRA.gguf", GB / 10),
            ("mmproj-F16.gguf", GB),
        ];
        let (nombres, e) = baja(&archivos, 24.0);
        assert_eq!(nombres, ["Faro-8B-Q6_K.gguf", "mmproj-F16.gguf"]);
        assert_eq!((e.opcion.tamano(), e.encaje), (Some(8 * GB), Encaje::Bien));
        assert!(e.porque.is_some());
        // Con ocho, el de siempre pide demasiado, y hay uno que cabe.
        let (nombres, e) = baja(&archivos, 8.0);
        assert_eq!(nombres, ["Faro-8B-Q2_K.gguf", "mmproj-F16.gguf"]);
        assert_eq!(e.encaje, Encaje::Justo);
        // Sin saber la memoria, el de siempre.
        let (p, v) = modelo(&archivos);
        let e = elegido(&p, &v, None).expect("hay uno");
        assert_eq!(e.archivos[0].nombre, "Faro-8B-Q4_K_M.gguf");
        assert_eq!((e.porque, e.encaje), (None, Encaje::NoSeSabe));
    }

    #[test]
    fn el_que_va_en_partes_se_baja_entero() {
        let (nombres, _) = baja(
            &[
                ("Q4_K_M/Faro-Q4_K_M-00001-of-00002.gguf", 5 * GB),
                ("Q4_K_M/Faro-Q4_K_M-00002-of-00002.gguf", 4 * GB),
                ("Q8_0/Faro-Q8_0-00001-of-00002.gguf", 9 * GB),
                ("Q8_0/Faro-Q8_0-00002-of-00002.gguf", 9 * GB),
            ],
            64.0,
        );
        assert_eq!(
            nombres,
            [
                "Q4_K_M-Faro-Q4_K_M-00001-of-00002.gguf",
                "Q4_K_M-Faro-Q4_K_M-00002-of-00002.gguf"
            ]
        );
    }

    /// Con lo que lleva al lado, que solo tiene la huella de git.
    fn con_ajustes(grandes: &[(&str, u64)], pequenos: &[&str]) -> (Proyecto, Version) {
        let (p, _) = modelo(grandes);
        let grandes = grandes.iter().map(|(ruta, bytes)| {
            serde_json::json!({"path": ruta, "lfs": {"oid": "a".repeat(64), "size": bytes}})
        });
        let pequenos = pequenos
            .iter()
            .map(|ruta| serde_json::json!({"path": ruta, "oid": "b".repeat(40), "size": 900}));
        let todo: Vec<Value> = grandes.chain(pequenos).collect();
        let version = parse_version(&p, &Value::from(todo).to_string());
        (p, version.expect("se lee").expect("tiene archivos"))
    }

    #[test]
    fn un_repositorio_en_partes_va_entero_y_con_sus_carpetas() {
        let (p, v) = con_ajustes(
            &[
                ("model-00001-of-00002.safetensors", 3 * GB),
                ("model-00002-of-00002.safetensors", 2 * GB),
            ],
            &[
                "README.md",
                "config.json",
                "model.safetensors.index.json",
                "modeling_faro.py",
                "tokenizer/voces raras.json",
            ],
        );
        let e = elegido(&p, &v, Some(Equipo { memoria_gib: 24.0 })).expect("hay uno");
        let rutas: Vec<_> = e.opcion.archivos.iter().map(|a| a.ruta.as_str()).collect();
        assert_eq!(
            rutas,
            [
                "model-00001-of-00002.safetensors",
                "model-00002-of-00002.safetensors",
                "config.json",
                "model.safetensors.index.json"
            ]
        );
        assert!(e.opcion.juntos && e.opcion.con_codigo && e.porque.is_some());
        // Los pequeños no llevan otra huella, y sin ninguna no se bajarían.
        assert_eq!(e.archivos.len(), 4);
        assert!(
            e.archivos
                .iter()
                .all(|a| a.sha256.is_some() != a.git.is_some())
        );
        // De una dirección se vuelve a la ruta tal como es.
        let raro = v.archivos.iter().find(|a| a.nombre.contains("voces"));
        assert_eq!(ruta_de(raro.expect("está")), "tokenizer/voces raras.json");
        assert_eq!(tarjeta(&p).revision.as_deref(), Some(p.rama.as_str()));
    }

    #[test]
    fn los_de_una_pareja_se_bajan_los_dos() {
        let (mut p, v) = modelo(&[
            ("HighNoise/Faro-8B-HighNoise-Q4_K_M.gguf", 9 * GB),
            ("LowNoise/Faro-8B-LowNoise-Q4_K_M.gguf", 9 * GB),
        ]);
        p.descripcion = "Modelo de IA (image-to-video)".to_owned();
        let e = elegido(&p, &v, Some(Equipo { memoria_gib: 24.0 })).expect("hay uno");
        assert_eq!(e.archivos.len(), 2);
        // Se turnan en la memoria, pero en el disco están los dos.
        assert_eq!((e.opcion.tamano(), e.encaje), (Some(18 * GB), Encaje::Bien));
    }

    #[test]
    fn si_no_cabe_ninguno_se_dice_y_sigue_siendo_el_de_siempre() {
        let grandes = [("Faro-Q2_K.gguf", 40 * GB), ("Faro-Q4_K_M.gguf", 70 * GB)];
        let (nombres, e) = baja(&grandes, 16.0);
        assert_eq!(nombres, ["Faro-Q4_K_M.gguf"]);
        assert_eq!((e.porque, e.encaje), (None, Encaje::No));
    }
}

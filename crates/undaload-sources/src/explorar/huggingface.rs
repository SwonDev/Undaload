//! Lo que se pregunta a Hugging Face para explorar y cómo se lee. La búsqueda de siempre
//! ([`crate::huggingface`]) solo enseña licencias libres; aquí se ven también las que ponen condiciones,
//! diciendo cuáles.

use serde_json::Value;

use super::plan::{self, Hoja};
use super::{
    Clase, Condiciones, Equipo, Escrito, Ficha, Filtros, Licencia, Muestra, Orden, POR_PAGINA,
    Pagina, Receta, Sigue, Tarjeta, Version, cabe, licencia, vetado,
};
use crate::abierto::fecha;
use crate::cuentas::Sitio;
use crate::huggingface::es_hexadecimal;
use crate::magnet::encode_component;
use crate::rank;

const CASA: &str = "https://huggingface.co/";

/// Lo más reciente que cuenta como nuevo.
const NUEVO: i64 = 45 * 24 * 60 * 60;

/// Ejemplos que se toman de un modelo.
const MUESTRAS: usize = 12;

/// Con qué se pregunta por una clase: cada consulta es una página aparte. Vacío: no hay de eso.
fn consultas(clase: Clase) -> &'static [&'static str] {
    match clase {
        // Lo más movido casi siempre conversa: sin preguntar aparte por lo que se ve, no habría más.
        Clase::Todo => &[
            "",
            "pipeline_tag=text-to-image",
            "pipeline_tag=text-to-video",
        ],
        // Lo que se abre en un Mac: comprimido para llama.cpp, o hecho para Apple.
        Clase::Chat => &[
            "pipeline_tag=text-generation&filter=gguf",
            "pipeline_tag=image-text-to-text&filter=gguf",
            "pipeline_tag=text-generation&filter=mlx",
        ],
        Clase::Imagen => &["pipeline_tag=text-to-image"],
        Clase::Video => &["pipeline_tag=text-to-video", "pipeline_tag=image-to-video"],
        Clase::Transcribir => &["pipeline_tag=automatic-speech-recognition"],
        Clase::Voz => &["pipeline_tag=text-to-speech"],
        Clase::Musica => &["pipeline_tag=text-to-audio"],
        Clase::TresD => &["pipeline_tag=image-to-3d", "pipeline_tag=text-to-3d"],
        Clase::Lora => &[
            "filter=lora&pipeline_tag=text-to-image",
            "filter=lora&pipeline_tag=text-to-video",
        ],
        Clase::ControlNet => &["filter=controlnet"],
        Clase::Vae => &["filter=vae"],
        Clase::Ampliar => &["filter=super-resolution"],
        Clase::Adultos => &["filter=not-for-all-audiences"],
    }
}

/// En cuántas partes se pregunta por una clase.
#[must_use]
pub fn partes(clase: Clase) -> usize {
    consultas(clase).len()
}

/// Ruta de una página; `None` si no hay nada que preguntar. `parte` es una de las de [`partes`].
#[must_use]
pub fn ruta(f: &Filtros, parte: usize, sigue: &Sigue) -> Option<String> {
    let consulta = consultas(f.clase).get(parte)?;
    let autor = f.de_quien(Sitio::HuggingFace).ok()?;
    match sigue {
        Sigue::Fin => return None,
        Sigue::Desde(ruta) => return Some(ruta.clone()),
        Sigue::Principio => {}
    }
    let orden = match f.orden {
        Orden::Destacados if autor.is_some() => "downloads",
        // Lo recién publicado que no ha mirado nadie son pruebas: lo nuevo sale de lo que se mueve.
        Orden::Destacados | Orden::Nuevos => "trendingScore",
        Orden::MasBajados => "downloads",
    };
    let mut ruta = format!("/api/models?sort={orden}&limit={POR_PAGINA}");
    let mut poner = |que: &str| {
        ruta.push('&');
        ruta.push_str(que);
    };
    if !consulta.is_empty() {
        poner(consulta);
    }
    if let Some(autor) = autor {
        poner(&format!("author={}", encode_component(autor)));
    }
    // Son las mismas palabras de su buscador: con las dos cosas tienen que salir las dos.
    let palabras: Vec<&str> = f
        .de_familia()
        .map(|f| f.hf)
        .into_iter()
        .chain(Some(f.texto.trim()).filter(|t| !t.is_empty()))
        .collect();
    if !palabras.is_empty() {
        poner(&format!("search={}", encode_component(&palabras.join(" "))));
    }
    if f.clase == Clase::Chat
        && let Some(equipo) = f.cabe
    {
        poner(&format!(
            "num_parameters=min:0,max:{}B",
            cabe::mayor_que_cabe(equipo)
        ));
    }
    for campo in [
        "gated",
        "tags",
        "likes",
        "downloads",
        "sha",
        "pipeline_tag",
        "safetensors",
        "gguf",
        "cardData",
        "createdAt",
        "widgetData",
        "siblings",
    ] {
        poner(&format!("expand%5B%5D={campo}"));
    }
    Some(ruta)
}

/// Lee una página. `siguiente` es su cabecera `Link`, que lleva por dónde se sigue.
///
/// # Errors
/// Si no es lo que contesta siempre.
pub fn leer(
    cuerpo: &str,
    siguiente: Option<&str>,
    f: &Filtros,
    ahora: i64,
) -> Result<Pagina, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("huggingface: {e}"))?;
    let lista = v.as_array().ok_or("huggingface: respuesta sin lista")?;
    let tarjetas = lista
        .iter()
        .filter_map(|m| tarjeta(m, f.clase))
        .filter(|t| f.deja_pasar(t))
        .filter(|t| f.orden != Orden::Nuevos || t.publicado.is_some_and(|p| ahora - p < NUEVO))
        .collect();
    Ok(Pagina {
        tarjetas,
        sigue: siguiente
            .and_then(ruta_siguiente)
            .map_or(Sigue::Fin, Sigue::Desde),
    })
}

/// La ruta que va detrás, solo si sigue siendo de Hugging Face.
fn ruta_siguiente(link: &str) -> Option<String> {
    let (url, resto) = link.strip_prefix('<')?.split_once('>')?;
    let ruta = url.strip_prefix("https://huggingface.co")?;
    (resto.contains("rel=\"next\"")
        && ruta.starts_with("/api/models?")
        && ruta.bytes().all(|b| b.is_ascii_graphic()))
    .then(|| ruta.to_owned())
}

/// Sus autores casi nunca lo etiquetan, así que se mira también el nombre, aunque vaya todo junto.
fn parece_erotico(nombre: &str) -> bool {
    let nombre = nombre.to_ascii_lowercase();
    ["nsfw", "sexy", "hentai", "erotic", "nude", "lewd", "porn"]
        .iter()
        .any(|p| nombre.contains(p))
}

fn etiquetas(m: &Value) -> Vec<&str> {
    let lista = m["tags"].as_array();
    lista
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Qué clase es, por lo que dice su ficha.
fn clase_de(m: &Value, etiquetas: &[&str]) -> Clase {
    let con = |e: &str| etiquetas.iter().any(|t| t.eq_ignore_ascii_case(e));
    let tarea = m["pipeline_tag"].as_str().unwrap_or_default();
    // Muchos modelos de conversación llevan esa etiqueta porque se afinaron así, y van enteros.
    if con("lora")
        && !m["gguf"].is_object()
        && (tarea.is_empty() || tarea.ends_with("-to-image") || tarea.ends_with("-to-video"))
    {
        return Clase::Lora;
    }
    if con("controlnet") {
        return Clase::ControlNet;
    }
    if con("vae") {
        return Clase::Vae;
    }
    match tarea {
        "text-generation" | "image-text-to-text" | "any-to-any" | "conversational" => Clase::Chat,
        "text-to-image" | "image-to-image" => Clase::Imagen,
        "text-to-video" | "image-to-video" | "video-to-video" => Clase::Video,
        "automatic-speech-recognition" => Clase::Transcribir,
        "text-to-speech" => Clase::Voz,
        "text-to-audio" => Clase::Musica,
        "image-to-3d" | "text-to-3d" => Clase::TresD,
        _ if con("super-resolution") => Clase::Ampliar,
        _ => Clase::Todo,
    }
}

/// Un modelo de la lista. `pedida` es la clase por la que se ha preguntado.
fn tarjeta(m: &Value, pedida: Clase) -> Option<Tarjeta> {
    let id = m["id"].as_str().filter(|id| es_repositorio(id))?;
    if m["private"] == Value::Bool(true) || m["disabled"] == Value::Bool(true) {
        return None;
    }
    let (autor, nombre) = id.split_once('/')?;
    let etiquetas = etiquetas(m);
    let adultos = etiquetas.iter().any(|e| {
        ["nsfw", "not-for-all-audiences", "porn"]
            .iter()
            .any(|n| e.eq_ignore_ascii_case(n))
    }) || rank::es_adulto(crate::Category::Modelos, nombre)
        || parece_erotico(nombre);
    if vetado(nombre, &etiquetas, adultos) {
        return None;
    }
    let clase = match (pedida, clase_de(m, &etiquetas)) {
        // Una LoRA de vídeo sigue siendo una LoRA aunque se busque vídeo.
        (_, propia) if propia.es_complemento() => propia,
        (Clase::Todo | Clase::Adultos, propia) => propia,
        (pedida, _) => pedida,
    };
    // De lo que no se sabe qué es (clasificar textos, medir parecidos…) no hay nada que enseñar.
    if clase == Clase::Todo {
        return None;
    }
    let ficha = &m["cardData"];
    let millones = millones(m, nombre);
    let (ocupa, a_ojo) = ocupa(m, clase, millones);
    let propia = ficha["license_name"].as_str();
    let corta = etiquetas
        .iter()
        .find_map(|e| e.strip_prefix("license:"))
        .unwrap_or_default();
    let base = match &ficha["base_model"] {
        Value::String(b) => Some(b.as_str()),
        Value::Array(lista) => lista.first().and_then(Value::as_str),
        _ => None,
    };
    Some(Tarjeta {
        sitio: Sitio::HuggingFace,
        id: id.to_owned(),
        nombre: nombre.replace('_', " "),
        autor: autor.to_owned(),
        clase,
        muestras: muestras(m, id, clase),
        base: base
            .filter(|b| es_repositorio(b))
            .and_then(|b| b.split_once('/'))
            .map(|(_, b)| b.to_owned()),
        licencia: la_licencia(corta, propia, id),
        condiciones: match &m["gated"] {
            Value::String(como) if como == "manual" => Some(Condiciones::ConPermiso),
            Value::Bool(false) | Value::Null => None,
            _ => Some(Condiciones::AlMomento),
        },
        bajadas: m["downloads"].as_u64().unwrap_or(0),
        gusta: m["likes"].as_u64().unwrap_or(0),
        publicado: m["createdAt"].as_str().and_then(fecha),
        millones,
        ocupa,
        a_ojo,
        disparadores: ficha["instance_prompt"]
            .as_str()
            .map(super::nombre_llano)
            .filter(|t| !t.is_empty())
            .into_iter()
            .collect(),
        adultos,
        revision: m["sha"]
            .as_str()
            .filter(|s| es_hexadecimal(s, 40))
            .map(str::to_owned),
        web: format!("{CASA}{id}"),
    })
}

fn la_licencia(corta: &str, propia: Option<&str>, id: &str) -> Licencia {
    licencia::de_huggingface(
        corta,
        propia,
        (!corta.is_empty()).then(|| format!("{CASA}{id}")),
    )
}

/// ¿Es `autor/nombre`, sin nada que pueda llevar a otro sitio?
fn es_repositorio(id: &str) -> bool {
    let vale = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    id.split_once('/').is_some_and(|(a, n)| vale(a) && vale(n))
}

/// Millones de parámetros. Hay repositorios que cuentan solo los de una pieza, así que manda el nombre
/// («35B») si dice más.
fn millones(m: &Value, nombre: &str) -> Option<f64> {
    let dicho = ["gguf", "safetensors"]
        .iter()
        .filter_map(|de| m[*de]["total"].as_f64())
        .fold(0.0, f64::max)
        / 1e6;
    let en_el_nombre = nombre
        .split(['-', '_', ' '])
        .filter_map(|p| {
            let p = p.to_ascii_lowercase();
            let miles = p.strip_suffix('b')?.parse::<f64>().ok()?;
            (0.05..=2_000.0).contains(&miles).then_some(miles * 1e3)
        })
        .fold(0.0, f64::max);
    let mayor = dicho.max(en_el_nombre);
    // Algunos repositorios cuentan solo un complemento del modelo: por debajo de esto, sin que el nombre lo
    // confirme, no se da por bueno.
    const DUDOSO: f64 = 300.0;
    let dudoso = m["gguf"].is_object() && mayor < DUDOSO && !dice_millones(nombre);
    (mayor > 0.0 && !dudoso).then_some(mayor)
}

/// ¿Lleva en el nombre un tamaño en millones, como «135M»?
fn dice_millones(nombre: &str) -> bool {
    nombre.split(['-', '_', '/', ' ']).any(|p| {
        p.strip_suffix(['m', 'M'])
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Lo que ocuparía lo que se baje, y si es una cuenta.
fn ocupa(m: &Value, clase: Clase, millones: Option<f64>) -> (Option<u64>, bool) {
    if m["gguf"].is_object() && clase == Clase::Chat {
        return (millones.map(cabe::comprimido), true);
    }
    let por_tipo = m["safetensors"]["parameters"].as_object();
    let bytes: f64 = por_tipo
        .into_iter()
        .flatten()
        .map(|(tipo, cuantos)| cuantos.as_f64().unwrap_or(0.0) * de_cada_uno(tipo))
        .sum();
    if bytes > 0.0 {
        // Un repositorio de varias piezas puede contar solo una: es una cuenta.
        return (Some(bytes as u64), true);
    }
    (None, false)
}

/// Bytes de cada número, por su tipo.
fn de_cada_uno(tipo: &str) -> f64 {
    match tipo {
        "F64" | "I64" | "U64" => 8.0,
        "F32" | "I32" | "U32" => 4.0,
        "F16" | "BF16" | "I16" | "U16" => 2.0,
        t if t.contains('4') => 0.5,
        _ => 1.0,
    }
}

/// Los ejemplos que su autor ha puesto en la ficha o, si no hay, las fotos que lleva el repositorio. Solo
/// de lo que se ve: en uno de conversar serían gráficas.
fn muestras(m: &Value, id: &str, clase: Clase) -> Vec<Muestra> {
    let de_la_ficha = del_autor(m, id);
    let se_ve = !matches!(
        clase,
        Clase::Chat | Clase::Transcribir | Clase::Voz | Clase::Musica
    );
    // De uno cerrado no da ni las fotos.
    if !matches!(m["gated"], Value::Bool(false) | Value::Null) {
        return Vec::new();
    }
    if de_la_ficha.is_empty() && se_ve {
        fotos(m, id)
    } else {
        de_la_ficha
    }
}

/// Las fotos del repositorio que parecen ejemplos: delante, las que lo dicen.
fn fotos(m: &Value, id: &str) -> Vec<Muestra> {
    let revision = m["sha"].as_str().filter(|s| es_hexadecimal(s, 40));
    let Some((revision, lista)) = revision.zip(m["siblings"].as_array()) else {
        return Vec::new();
    };
    let mut rutas: Vec<(bool, &str)> = lista
        .iter()
        .filter_map(|h| h["rfilename"].as_str())
        .filter_map(|ruta| Some((!es_ejemplo(ruta)?, ruta)))
        .collect();
    rutas.sort_by_key(|(sin_decirlo, _)| *sin_decirlo);
    rutas
        .into_iter()
        .filter_map(|(_, ruta)| {
            let ruta: Vec<String> = ruta.split('/').map(encode_component).collect();
            let url = format!("{CASA}{id}/resolve/{revision}/{}", ruta.join("/"));
            imagen_suya(&url, id)
        })
        .take(MUESTRAS)
        .map(|url| Muestra {
            mini: url.clone(),
            grande: url,
            ..Muestra::default()
        })
        .collect()
}

/// ¿Es una foto de lo que hace? `Some(true)` si lo dice su ruta, `Some(false)` si no dice nada y `None` si
/// es otra cosa: un logotipo, una gráfica, una figura del artículo. Se mira palabra por palabra: «stable»
/// no es una tabla ni «photograph» una gráfica.
fn es_ejemplo(ruta: &str) -> Option<bool> {
    const LO_SON: [&str; 6] = ["galler", "showcase", "sample", "example", "demo", "case"];
    const NO_SON: [&str; 24] = [
        "logo",
        "banner",
        "archit",
        "chart",
        "bench",
        "figure",
        "diagram",
        "plot",
        "graph",
        "table",
        "workflow",
        "overview",
        "pipeline",
        "leaderboard",
        "compar",
        "metric",
        "result",
        "eval",
        "reason",
        "reward",
        "training",
        "reference",
        "performance",
        "screenshot",
    ];
    const NI_ENTERAS: [&str; 25] = [
        "arch", "avatar", "badge", "bbox", "comp", "curve", "data", "dit", "dmd", "dmdr", "elo",
        "fig", "gsb", "icon", "moe", "pareto", "qr", "rating", "res", "speed", "train", "vae",
        "vben", "vs", "wechat",
    ];
    let (carpeta, archivo) = ruta.rsplit_once('/').unwrap_or(("", ruta));
    let (nombre, extension) = archivo.rsplit_once('.')?;
    let imagen = ["png", "jpg", "jpeg", "webp"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e));
    let (carpeta, nombre) = (palabras(carpeta), palabras(nombre));
    let no_es = |donde: &[String]| {
        donde
            .iter()
            .any(|p| NI_ENTERAS.contains(&p.as_str()) || NO_SON.iter().any(|n| p.starts_with(n)))
    };
    if !imagen || no_es(&nombre) {
        return None;
    }
    let lo_dice = carpeta
        .iter()
        .chain(&nombre)
        .any(|p| p == "hero" || LO_SON.iter().any(|n| p.starts_with(n)));
    (lo_dice || !no_es(&carpeta)).then_some(lo_dice)
}

/// Las palabras de una ruta, en minúsculas. «GenreShowcase» son dos.
fn palabras(ruta: &str) -> Vec<String> {
    let mut todas = vec![String::new()];
    let mut antes = ' ';
    for c in ruta.chars() {
        if !c.is_alphabetic() || antes.is_lowercase() && c.is_uppercase() {
            todas.push(String::new());
        }
        if c.is_alphabetic()
            && let Some(ultima) = todas.last_mut()
        {
            ultima.extend(c.to_lowercase());
        }
        antes = c;
    }
    todas.retain(|p| !p.is_empty());
    todas
}

fn del_autor(m: &Value, id: &str) -> Vec<Muestra> {
    let Some(lista) = m["widgetData"].as_array() else {
        return Vec::new();
    };
    lista
        .iter()
        .filter_map(|ejemplo| {
            let url = imagen_suya(ejemplo["output"]["url"].as_str()?, id)?;
            let extension = url
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let peticion = ejemplo["text"]
                .as_str()
                .map(|t| super::en_parrafos(t, 2_000))
                .filter(|t| !t.is_empty() && t != "-");
            let receta = peticion.map(|peticion| Receta {
                peticion,
                evitar: ejemplo["parameters"]["negative_prompt"]
                    .as_str()
                    .map(|t| super::en_parrafos(t, 1_000))
                    .filter(|t| !t.is_empty()),
                ajustes: Vec::new(),
            });
            // De un vídeo no hay fotograma suelto que enseñar en la rejilla.
            let es_imagen = ["png", "jpg", "jpeg", "webp", "gif"].contains(&extension.as_str());
            es_imagen.then(|| Muestra {
                mini: url.clone(),
                grande: url,
                receta,
                ..Muestra::default()
            })
        })
        .take(MUESTRAS)
        .collect()
}

/// La dirección de un ejemplo, si está en el propio repositorio.
fn imagen_suya(url: &str, id: &str) -> Option<String> {
    let dentro = url.strip_prefix(CASA)?.strip_prefix(id)?;
    let ruta = dentro.strip_prefix("/resolve/")?;
    let limpia = ruta.bytes().all(|b| b.is_ascii_graphic())
        && !ruta.contains(['?', '#', '\\'])
        && !ruta.split('/').any(|t| matches!(t, "" | "." | ".."));
    (limpia && url.len() <= 500).then(|| url.to_owned())
}

/// Ruta de lo que hace falta para la ficha: sus datos.
#[must_use]
pub fn ruta_de_ficha(id: &str) -> Option<String> {
    es_repositorio(id).then(|| {
        let campos: String = [
            "gated",
            "tags",
            "likes",
            "downloads",
            "sha",
            "pipeline_tag",
            "safetensors",
            "gguf",
            "cardData",
            "createdAt",
            "widgetData",
            "siblings",
        ]
        .map(|c| format!("&expand%5B%5D={c}"))
        .concat();
        format!("/api/models/{id}?{}", campos.trim_start_matches('&'))
    })
}

/// Ruta de sus archivos, en la revisión exacta que se ha visto.
#[must_use]
pub fn ruta_de_archivos(t: &Tarjeta) -> Option<String> {
    let revision = t.revision.as_deref()?;
    es_repositorio(&t.id).then(|| format!("/api/models/{}/tree/{revision}?recursive=true", t.id))
}

/// Dirección de lo que cuenta su autor, en esa misma revisión.
#[must_use]
pub fn ruta_de_presentacion(t: &Tarjeta) -> Option<String> {
    let revision = t.revision.as_deref()?;
    es_repositorio(&t.id).then(|| format!("{CASA}{}/raw/{revision}/README.md", t.id))
}

/// Etiquetas que se enseñan de un modelo.
const ETIQUETAS: usize = 16;

/// Lee los datos de la ficha, con sus etiquetas.
///
/// # Errors
/// Si no es lo que contesta siempre o no se puede enseñar.
pub fn leer_datos(cuerpo: &str, vista: &Tarjeta) -> Result<(Tarjeta, Vec<String>), String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("huggingface: {e}"))?;
    let nueva = tarjeta(&v, vista.clase).ok_or("huggingface: modelo sin datos")?;
    if nueva.id != vista.id || nueva.adultos && !vista.adultos {
        return Err("huggingface: no es el modelo que se vio".to_owned());
    }
    let suyas = etiquetas(&v)
        .into_iter()
        // Las que llevan dos puntos y las de lengua son para máquinas: «region:us», «license:mit», «en».
        .filter(|e| !e.contains(':') && e.chars().count() > 3)
        .map(super::nombre_llano)
        .take(ETIQUETAS)
        .collect();
    Ok((nueva, suyas))
}

/// Monta la ficha con sus archivos y su presentación.
///
/// # Errors
/// Si la lista de archivos no se entiende.
pub fn leer_ficha(
    (t, etiquetas): (Tarjeta, Vec<String>),
    archivos: &str,
    presentacion: Option<&str>,
    equipo: Option<Equipo>,
) -> Result<Ficha, String> {
    let v: Value = serde_json::from_str(archivos).map_err(|e| format!("huggingface: {e}"))?;
    let lista = v.as_array().ok_or("huggingface: respuesta sin lista")?;
    let hojas: Vec<Hoja> = lista.iter().filter_map(hoja).collect();
    let revision = t.revision.clone().unwrap_or_default();
    let opciones = plan::opciones(&t.id, &revision, t.clase, &hojas, equipo);
    let version = Version {
        id: revision.clone(),
        nombre: tf!("Revisión {}", revision.get(..7).unwrap_or_default()),
        base: t.base.clone(),
        fecha: t.publicado,
        disparadores: t.disparadores.clone(),
        novedades: Escrito::Nada,
        muestras: t.muestras.clone(),
        cerrada: opciones
            .is_empty()
            .then_some("No publica el modelo en un formato que se pueda descargar suelto"),
        opciones,
    };
    Ok(Ficha {
        descripcion: presentacion.map_or(Escrito::Nada, Escrito::de_markdown),
        etiquetas,
        comentarios: None,
        versiones: vec![version],
        tarjeta: t,
    })
}

fn hoja(a: &Value) -> Option<Hoja> {
    let ruta = a["path"].as_str()?;
    if a["type"] != "file"
        || ruta.len() > 400
        || ruta.split('/').any(|t| matches!(t, "" | "." | ".."))
        || ruta.chars().any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let sha256 = a["lfs"]["oid"].as_str().filter(|h| es_hexadecimal(h, 64));
    let git = a["oid"]
        .as_str()
        .filter(|h| a["lfs"].is_null() && es_hexadecimal(h, 40));
    // Sin ninguna huella no se puede saber si lo que llega es lo que se vio.
    if sha256.is_none() && git.is_none() {
        return None;
    }
    Some(Hoja {
        ruta: ruta.to_owned(),
        tamano: a["lfs"]["size"].as_u64().or_else(|| a["size"].as_u64()),
        sha256: sha256.map(str::to_ascii_lowercase),
        git: git.map(str::to_ascii_lowercase),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorar::Encaje;

    const LISTA: &str = include_str!("../../tests/fixtures/explorar_hf_lista.json");
    const LORAS: &str = include_str!("../../tests/fixtures/explorar_hf_loras.json");
    const CERRADO: &str = include_str!("../../tests/fixtures/explorar_hf_cerrado.json");
    const ARCHIVOS: &str = include_str!("../../tests/fixtures/explorar_hf_archivos.json");
    /// 23-dic-2026.
    const AHORA: i64 = 1_798_000_000;

    fn filtros(clase: Clase) -> Filtros {
        Filtros {
            clase,
            ..Filtros::default()
        }
    }

    #[test]
    fn se_pregunta_por_la_clase_la_familia_y_lo_que_cabe() {
        let mut f = filtros(Clase::Chat);
        f.familia = Some("Qwen");
        f.texto = "coder ñ".into();
        f.cabe = Some(Equipo { memoria_gib: 24.0 });
        let r = ruta(&f, 0, &Sigue::Principio).unwrap();
        assert!(r.starts_with(
            "/api/models?sort=trendingScore&limit=24&pipeline_tag=text-generation&filter=gguf"
        ));
        assert!(r.contains("search=qwen%20coder%20%C3%B1"), "{r}");
        assert!(r.contains("num_parameters=min:0,max:26B"), "{r}");
        assert!(
            ruta(&f, 1, &Sigue::Principio)
                .unwrap()
                .contains("image-text-to-text")
        );
        assert!(
            ruta(&f, 2, &Sigue::Principio)
                .unwrap()
                .contains("filter=mlx")
        );
        assert_eq!(ruta(&f, 3, &Sigue::Principio), None);
        assert_eq!(ruta(&f, 0, &Sigue::Fin), None);
        assert_eq!(partes(Clase::Video), 2);
    }

    #[test]
    fn se_sigue_solo_dentro_de_hugging_face() {
        let link = r#"<https://huggingface.co/api/models?limit=2&cursor=abc%3D>; rel="next""#;
        assert_eq!(
            ruta_siguiente(link).as_deref(),
            Some("/api/models?limit=2&cursor=abc%3D")
        );
        for malo in [
            r#"<https://example.org/api/models?x>; rel="next""#,
            r#"<https://huggingface.co.example.org/api/models?x>; rel="next""#,
            r#"<https://huggingface.co/api/whoami-v2>; rel="next""#,
            r#"<https://huggingface.co/api/models?x>; rel="prev""#,
            "nada",
        ] {
            assert_eq!(ruta_siguiente(malo), None, "{malo}");
        }
        let p = leer(LISTA, Some(link), &filtros(Clase::Chat), AHORA).unwrap();
        assert!(matches!(p.sigue, Sigue::Desde(_)));
        let p = leer(LISTA, None, &filtros(Clase::Chat), AHORA).unwrap();
        assert_eq!(p.sigue, Sigue::Fin);
    }

    #[test]
    fn de_la_lista_salen_tarjetas_con_lo_que_se_sabe() {
        let p = leer(LISTA, None, &filtros(Clase::Chat), AHORA).unwrap();
        assert!(!p.tarjetas.is_empty());
        for t in &p.tarjetas {
            assert_eq!(t.clase, Clase::Chat);
            assert!(
                !t.adultos && t.revision.is_some() && !t.licencia.nombre.is_empty(),
                "{t:?}"
            );
            assert_eq!(t.web, format!("https://huggingface.co/{}", t.id));
        }
        let con_tamano = p.tarjetas.iter().find(|t| t.ocupa.is_some()).unwrap();
        assert!(con_tamano.a_ojo);
        assert_ne!(
            con_tamano.encaje(Equipo {
                memoria_gib: 1024.0
            }),
            Encaje::NoSeSabe
        );
    }

    #[test]
    fn las_imagenes_solo_del_propio_repositorio() {
        let p = leer(LORAS, None, &filtros(Clase::Lora), AHORA).unwrap();
        let con = p.tarjetas.iter().find(|t| !t.muestras.is_empty()).unwrap();
        for m in &con.muestras {
            assert!(
                m.grande
                    .starts_with(&format!("https://huggingface.co/{}/resolve/", con.id))
            );
            assert!(m.receta.as_ref().is_none_or(|r| !r.peticion.is_empty()));
        }
        for mala in [
            "https://example.org/a.png",
            "https://huggingface.co/otro/repo/resolve/main/a.png",
            "https://huggingface.co/a/b/resolve/main/../../../x.png",
            "https://huggingface.co/a/b/resolve/main/a.png?x=1",
            "https://huggingface.co/a/b-otro/resolve/main/a.png",
        ] {
            assert_eq!(imagen_suya(mala, "a/b"), None, "{mala}");
        }
    }

    #[test]
    fn las_condiciones_y_la_licencia_se_dicen() {
        let v: Value = serde_json::from_str(CERRADO).unwrap();
        let t = tarjeta(&v, Clase::Chat).unwrap();
        assert_eq!(t.condiciones, Some(Condiciones::ConPermiso));
        assert_eq!(t.licencia.nombre, "llama3.2");
        assert!(t.licencia.permite[0].contains("normas"));
    }

    #[test]
    fn lo_de_adultos_no_sale_fuera_de_su_clase() {
        let modelo = |tags: &str, nombre: &str| {
            format!(
                r#"[{{"id":"a/{nombre}","gated":false,"pipeline_tag":"text-to-image","tags":[{tags}]}}]"#
            )
        };
        let cuantas = |cuerpo: &str, clase| {
            leer(cuerpo, None, &filtros(clase), AHORA)
                .unwrap()
                .tarjetas
                .len()
        };
        let normal = modelo("\"diffusers\"", "faro");
        assert_eq!(
            (
                cuantas(&normal, Clase::Imagen),
                cuantas(&normal, Clase::Adultos)
            ),
            (1, 0)
        );
        for (tags, nombre) in [
            ("\"nsfw\"", "faro"),
            ("\"not-for-all-audiences\"", "faro"),
            ("\"diffusers\"", "Faro_NSFW_v2"),
        ] {
            let suyo = modelo(tags, nombre);
            assert_eq!(cuantas(&suyo, Clase::Imagen), 0, "{tags} {nombre}");
            assert_eq!(cuantas(&suyo, Clase::Adultos), 1, "{tags} {nombre}");
        }
        assert_eq!(
            cuantas(&modelo("\"celebrity\"", "alguien"), Clase::Imagen),
            0
        );
    }

    #[test]
    fn el_nombre_manda_si_dice_mas_parametros() {
        let m = serde_json::json!({"gguf": {"total": 49_909_760u64}});
        assert_eq!(millones(&m, "Qwen4-35B-A3B-GGUF"), Some(35_000.0));
        assert_eq!(millones(&serde_json::json!({}), "whisper-tiny"), None);
        let m = serde_json::json!({"safetensors": {"total": 8_030_261_248u64}});
        assert_eq!(millones(&m, "Llama-3-8B").map(f64::round), Some(8_030.0));
    }

    #[test]
    fn un_tamano_que_no_cuadra_no_se_dice() {
        let de = |id: &str, total: u64| {
            let m = serde_json::json!({"id": id, "gguf": {"total": total}});
            ocupa(
                &m,
                Clase::Chat,
                millones(&m, id.split('/').next_back().unwrap()),
            )
            .0
        };
        // De verdad, el 23-dic-2026: cuenta un complemento, y el modelo ocupa cientos de GB.
        assert_eq!(de("a/DeepSeek-V4.1-Flash-1214-GGUF", 114_925_568), None);
        assert!(de("a/SmolLM2-135M-Instruct-GGUF", 134_515_008).is_some());
        assert!(de("a/Nanbeige4.3-3B-GGUF", 4_169_800_704).is_some());
    }

    /// Rutas de verdad, de repositorios de los más movidos.
    #[test]
    fn se_distingue_un_ejemplo_de_una_grafica() {
        for si in [
            "assets/gallery/bedroom.webp",
            "figures/00_gallery.jpg",
            "assets/showcase_realistic.png",
            "assets/DWD_UltraFrame_GenreShowcase_8Grid.jpg",
            "examples/i2v_input.JPG",
            "demo/super_feet_01.png",
        ] {
            assert_eq!(es_ejemplo(si), Some(true), "{si}");
        }
        for puede in [
            "images/00.jpg",
            "assets/stable_photograph.png",
            "medieval-search.png",
        ] {
            assert_eq!(es_ejemplo(puede), Some(false), "{puede}");
        }
        for no in [
            "assets/comp_effic.png",
            "assets/performance.png",
            "assets/moe_2.png",
            "assets/vae.png",
            "assets/vben_1.3b_vs_sota.png",
            "assets/data_for_diff_stage.jpg",
            "assets/t2v_res.jpg",
            "assets/T2V_GSB.png",
            "assets/I2V_Rating.png",
            "assets/speed.png",
            "assets/hy_video_1_5_dit.png",
            "assets/DMDR.webp",
            "assets/figures/sphere.webp",
            "assets/v1_1_la2b_compare.jpg",
            "minimax_h3/workflows/screenshot_4step_15s.png",
            "README.md",
        ] {
            assert_eq!(es_ejemplo(no), None, "{no}");
        }
    }

    #[test]
    fn lo_erotico_sin_etiquetar_se_reconoce_por_el_nombre() {
        for nombre in ["Anima-SexyFeet-Lora", "Flux_NSFW_v2", "wan-hentai"] {
            assert!(parece_erotico(nombre), "{nombre}");
        }
        for nombre in ["Qwen4-35B-A3B", "Z-Image-Turbo", "Anima-Gem-2.9B"] {
            assert!(!parece_erotico(nombre), "{nombre}");
        }
    }

    #[test]
    fn sin_ejemplos_valen_las_fotos_del_repositorio_y_no_sus_graficas() {
        let sha = "b".repeat(40);
        let m = serde_json::json!({"sha": sha, "siblings": [
            {"rfilename": "README.md"}, {"rfilename": "assets/logo.png"},
            {"rfilename": "bench_elo.jpg"}, {"rfilename": "fotos/un faro.jpg"},
            {"rfilename": "../fuera.png"}, {"rfilename": "grid.webp"},
            {"rfilename": "figures/arquitectura.png"}, {"rfilename": "figures/gallery_wall.jpg"}]});
        let urls: Vec<_> = muestras(&m, "a/b", Clase::Imagen)
            .into_iter()
            .map(|m| m.mini)
            .collect();
        let base = format!("https://huggingface.co/a/b/resolve/{sha}");
        assert_eq!(
            urls,
            [
                format!("{base}/figures/gallery_wall.jpg"),
                format!("{base}/fotos/un%20faro.jpg"),
                format!("{base}/grid.webp")
            ]
        );
        let mut cerrado = m.clone();
        cerrado["gated"] = "auto".into();
        assert!(
            muestras(&cerrado, "a/b", Clase::Imagen).is_empty(),
            "no da ni las fotos"
        );
        assert!(muestras(&m, "a/b", Clase::Chat).is_empty());
    }

    #[test]
    fn la_ficha_lleva_sus_archivos_fijados_y_con_huella() {
        let v: Value = serde_json::from_str(CERRADO).unwrap();
        let mut t = tarjeta(&v, Clase::Chat).unwrap();
        t.id = "bartowski/SmolLM2-135M-Instruct-GGUF".into();
        t.revision = Some("a".repeat(40));
        assert!(
            ruta_de_archivos(&t)
                .unwrap()
                .contains(&format!("/tree/{}", "a".repeat(40)))
        );
        let texto = "---\nlicense: mit\n---\n# Título\n\n![foto](x.png)\n\nEs un **modelo** pequeño de [Alguien](https://example.org) para conversar en cualquier ordenador.\n\n```\ncódigo que no se enseña de ninguna de las maneras\n```\n";
        let mac = Some(Equipo { memoria_gib: 24.0 });
        let f = leer_ficha((t, vec!["gguf".to_owned()]), ARCHIVOS, Some(texto), mac).unwrap();
        assert_eq!(f.descripcion, Escrito::Markdown(texto.trim().to_owned()));
        assert_eq!(f.etiquetas, ["gguf"]);
        let opciones = &f.versiones[0].opciones;
        assert!(opciones.len() > 5);
        for a in opciones.iter().flat_map(|o| &o.archivos) {
            assert!(a.url.contains(&"a".repeat(40)) && a.sha256.is_some() && a.tamano.is_some());
        }
        assert_eq!(opciones.iter().filter(|o| o.recomendada).count(), 1);
    }

    #[test]
    fn lo_roto_no_se_enseña() {
        for malo in ["", "{", "<html></html>", "{\"error\":\"x\"}"] {
            assert!(
                leer(malo, None, &filtros(Clase::Todo), AHORA).is_err(),
                "{malo}"
            );
        }
        for id in ["", "solo", "../../etc", "a/b/c", "a/..", "a b/c"] {
            assert!(!es_repositorio(id), "{id}");
            assert_eq!(ruta_de_ficha(id), None);
        }
    }

    #[test]
    fn un_archivo_del_repositorio_no_se_guarda_fuera_de_su_carpeta() {
        let de = |ruta: &str| {
            let git = "a".repeat(40);
            hoja(&serde_json::json!({"type": "file", "path": ruta, "size": 1, "oid": git}))
        };
        assert!(de("vae/modelo.gguf").is_some());
        for fuera in [
            "../x.gguf",
            "a/../../x.gguf",
            "/x.gguf",
            "a//x.gguf",
            "a\\..\\x.gguf",
            "a\n.gguf",
        ] {
            assert!(de(fuera).is_none(), "{fuera:?}");
        }
    }
}

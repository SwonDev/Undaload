//! Lo que se pregunta a Civitai para explorar y cómo se lee.
//!
//! Solo se le pregunta con la cuenta de la persona, y entonces sale su catálogo entero, también lo de adultos, hasta donde
//! deje esa cuenta. Con el candado echado, solo lo apto: que un modelo lo sea no dice que lo sean todas sus imágenes, y cada
//! una lleva su nivel.
//!
//! Lo que marca como de menores o de personas reales, lo que tiene bloqueado y lo que para nuestro filtro no se enseña
//! nunca, ni el modelo, ni la versión, ni la imagen suelta: esté lo de adultos o no.

use serde_json::Value;

use super::cuenta::{self, Motivo, Que};
use super::plan::{self, Archivo, Opcion, Pieza};
use super::{
    BASES_DE_MUSICA, Clase, Equipo, Escrito, Ficha, Filtros, Licencia, Muestra, Orden, POR_PAGINA,
    Pagina, Receta, Sigue, Tarjeta, Version, bases_de_video, licencia, vetado,
};
use crate::adaptadores::comunes::fecha;
use crate::category::Category;
use crate::cuentas::Sitio;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

const IMAGENES: &str = "https://image.civitai.com/";
const DESCARGAS: &str = "https://civitai.com/api/download/models/";
/// El nivel de una imagen que se puede enseñar a cualquiera.
const PARA_TODOS: u64 = 1;
/// A partir de aquí el propio sitio la tiene retirada.
const RETIRADA: u64 = 32;
/// Ejemplos que se toman de una versión.
const MUESTRAS: usize = 20;
/// Etiquetas que se enseñan de un modelo.
const ETIQUETAS: usize = 16;
/// Versiones que se enseñan de un modelo.
const VERSIONES: usize = 12;

/// Los tipos de Civitai de una clase; `None` si no tiene de eso.
fn tipos(clase: Clase) -> Option<&'static [&'static str]> {
    Some(match clase {
        Clase::Todo | Clase::Adultos => &[],
        Clase::Imagen | Clase::Video | Clase::Musica => &["Checkpoint"],
        Clase::Chat => &["LLM"],
        Clase::Lora => &["LORA", "LoCon", "DoRA"],
        Clase::ControlNet => &["Controlnet"],
        Clase::Vae => &["VAE"],
        Clase::Ampliar => &["Upscaler"],
        Clase::Transcribir | Clase::Voz | Clase::TresD => return None,
    })
}

/// Ruta de una página; `None` si no hay nada que preguntar.
#[must_use]
pub fn ruta(f: &Filtros, sigue: &Sigue) -> Option<String> {
    let tipos = tipos(f.clase)?;
    let autor = f.de_quien(Sitio::Civitai).ok()?;
    let bases: Vec<&str> = match (f.de_familia(), f.clase) {
        // De esa familia no tiene nada.
        (Some(f), _) if f.civitai.is_empty() => return None,
        (Some(f), _) => f.civitai.to_vec(),
        (None, Clase::Video) => bases_de_video().collect(),
        (None, Clase::Musica) => BASES_DE_MUSICA.to_vec(),
        _ => Vec::new(),
    };
    // Por meses lo destacado casi no cambia, y por días sale cualquier cosa.
    let (orden, periodo) = match f.orden {
        // De alguien se quiere ver todo lo suyo, no lo de esta semana.
        _ if autor.is_some() => match f.orden {
            Orden::Nuevos => ("Newest", "AllTime"),
            _ => ("Most%20Downloaded", "AllTime"),
        },
        Orden::Destacados => ("Most%20Downloaded", "Week"),
        Orden::Nuevos => ("Newest", "Month"),
        Orden::MasBajados => ("Most%20Downloaded", "AllTime"),
    };
    let mut ruta = format!(
        "/api/v1/models?limit={POR_PAGINA}&sort={orden}&period={periodo}&nsfw={}",
        f.clase == Clase::Adultos || f.con_adultos || f.civitai_entero
    );
    for tipo in tipos {
        ruta.push_str("&types=");
        ruta.push_str(tipo);
    }
    for base in bases {
        ruta.push_str("&baseModels=");
        ruta.push_str(&encode_component(base));
    }
    if let Some(autor) = autor {
        ruta.push_str("&username=");
        ruta.push_str(&encode_component(autor));
    }
    let texto = f.texto.trim();
    if !texto.is_empty() {
        ruta.push_str("&query=");
        ruta.push_str(&encode_component(texto));
    }
    match sigue {
        Sigue::Principio => {}
        Sigue::Desde(cursor) => {
            ruta.push_str("&cursor=");
            ruta.push_str(&encode_component(cursor));
        }
        Sigue::Fin => return None,
    }
    Some(ruta)
}

/// Lee una página.
///
/// # Errors
/// Si no es lo que contesta siempre.
pub fn leer(cuerpo: &str, f: &Filtros) -> Result<Pagina, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("civitai: {e}"))?;
    let lista = v["items"]
        .as_array()
        .ok_or("civitai: respuesta sin items")?;
    let adultos = f.clase == Clase::Adultos || f.civitai_entero;
    let tarjetas = lista
        .iter()
        .filter_map(|m| tarjeta(m, adultos || f.con_adultos && si(&m["nsfw"])))
        // Un modelo de vídeo también es un «Checkpoint».
        .filter(|t| f.clase != Clase::Imagen || t.clase == Clase::Imagen)
        .filter(|t| f.deja_pasar(t))
        .collect();
    let cursor = match &v["metadata"]["nextCursor"] {
        Value::String(c) => Some(c.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    Ok(Pagina {
        tarjetas,
        sigue: cursor
            .filter(|c| !c.is_empty() && c.len() < 300 && !lista.is_empty())
            .map_or(Sigue::Fin, Sigue::Desde),
    })
}

fn si(v: &Value) -> bool {
    v.as_bool() == Some(true)
}

fn clase_de(tipo: &str, base: &str) -> Clase {
    match tipo {
        "LORA" | "LoCon" | "DoRA" | "TextualInversion" | "Hypernetwork" => Clase::Lora,
        "Controlnet" => Clase::ControlNet,
        "VAE" => Clase::Vae,
        "Upscaler" => Clase::Ampliar,
        "LLM" => Clase::Chat,
        "Checkpoint" if BASES_DE_MUSICA.contains(&base) => Clase::Musica,
        "Checkpoint" if bases_de_video().any(|b| b == base) => Clase::Video,
        "Checkpoint" => Clase::Imagen,
        // Posturas, flujos de trabajo y demás: no son un modelo.
        _ => Clase::Todo,
    }
}

/// ¿Lo tiene bloqueado el propio sitio? El nivel de un modelo suma los de sus imágenes.
pub(crate) fn bloqueado(v: &Value) -> bool {
    v["nsfwLevel"].as_u64().is_some_and(|n| n >= RETIRADA)
}

fn de_menores_o_de_alguien(v: &Value) -> bool {
    si(&v["minor"]) || si(&v["poi"])
}

/// ¿Para nuestro filtro cómo se llama un modelo o una versión, sus etiquetas o las palabras con las que se usa?
fn lo_dice_su_nombre(v: &Value, adultos: bool) -> bool {
    let nombre = v["name"].as_str().unwrap_or_default();
    let palabras = v["trainedWords"].as_array().into_iter().flatten();
    let suyas: Vec<&str> = etiquetas(v)
        .into_iter()
        .chain(palabras.filter_map(Value::as_str))
        .collect();
    vetado(nombre, &suyas, adultos)
}

/// ¿Y lo que cuenta su autor? Se lee entero, no solo lo que se enseña de ello.
fn lo_dice_su_descripcion(v: &Value, adultos: bool) -> bool {
    let cuenta = v["description"].as_str().unwrap_or_default();
    !cuenta.is_empty() && vetado(&super::sin_html(cuenta, usize::MAX), &[], adultos)
}

/// ¿Es un modelo que no sale en ningún sitio? Lo dice él, o lo para nuestro filtro por algo suyo o de sus versiones.
pub(crate) fn no_sale(m: &Value) -> bool {
    let motivo = por_que_no_sale(m);
    if let Some(id) = m["id"].as_u64() {
        cuenta::apuntar(Que::Modelo, &id.to_string(), motivo);
    }
    motivo.is_some()
}

fn por_que_no_sale(m: &Value) -> Option<Motivo> {
    let adultos = si(&m["nsfw"]);
    let nombre = m["name"].as_str().unwrap_or_default();
    let versiones = || m["modelVersions"].as_array().into_iter().flatten();
    // Su nombre junto al de cada versión, que es como se lee en la lista.
    let juntos = || -> Vec<&str> {
        etiquetas(m)
            .into_iter()
            .chain(versiones().filter_map(|v| v["name"].as_str()))
            .collect()
    };
    let todos = || std::iter::once(m).chain(versiones());
    if todos().any(|v| si(&v["minor"])) {
        Some(Motivo::DeMenores)
    } else if todos().any(|v| si(&v["poi"])) {
        Some(Motivo::DeAlguien)
    } else if bloqueado(m) {
        Some(Motivo::Bloqueado)
    } else if todos().any(|v| lo_dice_su_nombre(v, adultos)) || vetado(nombre, &juntos(), adultos) {
        Some(Motivo::Nombre)
    } else if todos().any(|v| lo_dice_su_descripcion(v, adultos)) {
        Some(Motivo::Descripcion)
    } else {
        None
    }
}

fn etiquetas(m: &Value) -> Vec<&str> {
    m["tags"]
        .as_array()
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn tarjeta(m: &Value, adultos: bool) -> Option<Tarjeta> {
    if no_sale(m) {
        return None;
    }
    let id = m["id"].as_u64()?;
    let nombre = super::nombre_llano(m["name"].as_str()?);
    let del_todo_adulto = si(&m["nsfw"]);
    if nombre.is_empty() || vetado(&nombre, &etiquetas(m), adultos || del_todo_adulto) {
        return None;
    }
    let versiones = m["modelVersions"].as_array()?;
    let versiones: Vec<&Value> = versiones.iter().filter(|v| !bloqueado(v)).collect();
    // La primera que se puede bajar; las de pago o anticipadas, solo si no hay otra.
    let v = versiones
        .iter()
        .find(|v| cerrada(v).is_none())
        .or_else(|| versiones.first())?;
    let base = v["baseModel"].as_str().map(super::nombre_llano);
    let clase = clase_de(
        m["type"].as_str().unwrap_or_default(),
        base.as_deref().unwrap_or_default(),
    );
    if clase == Clase::Todo {
        return None;
    }
    // Si la última no trae ninguna imagen apta, valen las de otra.
    let muestras = versiones
        .iter()
        .map(|v| muestras(v, adultos, si(&m["nsfw"])))
        .find(|m| !m.is_empty())
        .unwrap_or_default();
    let mut opciones = opciones(v, clase);
    plan::recomendar(&mut opciones, clase, None, |_| true);
    let ocupa = opciones
        .iter()
        .find(|o| o.recomendada)
        .or(opciones.first())
        .and_then(Opcion::tamano);
    let web = format!("https://civitai.com/models/{id}");
    let comercial = licencia::usos_de_civitai(m);
    Some(Tarjeta {
        sitio: Sitio::Civitai,
        id: id.to_string(),
        nombre,
        autor: super::nombre_llano(m["creator"]["username"].as_str().unwrap_or("Sin nombre")),
        clase,
        muestras,
        base: base.filter(|b| !b.is_empty() && b != "Other"),
        licencia: licencia::de_civitai(
            &comercial,
            si(&m["allowNoCredit"]),
            si(&m["allowDerivatives"]),
            si(&m["allowDifferentLicense"]),
            &web,
        ),
        condiciones: None,
        bajadas: m["stats"]["downloadCount"].as_u64().unwrap_or(0),
        gusta: m["stats"]["thumbsUpCount"].as_u64().unwrap_or(0),
        publicado: v["publishedAt"].as_str().and_then(fecha),
        millones: None,
        ocupa,
        a_ojo: false,
        disparadores: disparadores(v),
        adultos: del_todo_adulto,
        revision: v["id"].as_u64().map(|v| v.to_string()),
        web,
    })
}

fn disparadores(v: &Value) -> Vec<String> {
    let lista = v["trainedWords"].as_array();
    lista
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|p| super::nombre_llano(p.trim().trim_end_matches(',')))
        .filter(|p| !p.is_empty())
        .take(20)
        .collect()
}

/// Por qué no se puede bajar una versión.
fn cerrada(v: &Value) -> Option<&'static str> {
    if v["paidAccess"].is_object() || v["availability"] == "EarlyAccess" {
        return Some("De momento, su autor solo la da a quien paga en Civitai");
    }
    match v["usageControl"].as_str() {
        None | Some("Download") => None,
        Some(_) => Some("Su autor solo deja usarla en la web de Civitai"),
    }
}

fn por_que_no_se_ve(i: &Value, suyo: bool) -> Option<Motivo> {
    let nivel = i["nsfwLevel"].as_u64().unwrap_or_default();
    let suya = suyo || nivel > PARA_TODOS;
    let nombre = i["name"].as_str().unwrap_or_default();
    let meta = || i["meta"].as_object().into_iter().flatten();
    let para = |clave: &str, dice: &Value| {
        clave != "negativePrompt" && dice.as_str().is_some_and(|d| vetado(d, &[], suya))
    };
    if si(&i["minor"]) {
        Some(Motivo::DeMenores)
    } else if si(&i["poi"]) {
        Some(Motivo::DeAlguien)
    } else if nivel == 0 {
        Some(Motivo::SinClasificar)
    } else if nivel >= RETIRADA {
        Some(Motivo::Bloqueado)
    } else if vetado(nombre, &etiquetas(i), suya) {
        Some(Motivo::Nombre)
    } else if meta().any(|(clave, dice)| para(clave, dice)) {
        Some(Motivo::Peticion)
    } else if i["meta"]["negativePrompt"]
        .as_str()
        .is_some_and(|d| vetado(d, &[], suya))
    {
        Some(Motivo::Evitar)
    } else {
        None
    }
}

/// Los ejemplos que se pueden enseñar. `suyo`: el modelo es para adultos.
///
/// Si nuestro filtro para algo de lo que se le pidió, también lo que se le pidió evitar, no sale: ni la imagen ni cómo se hizo.
fn muestras(v: &Value, adultos: bool, suyo: bool) -> Vec<Muestra> {
    let lista = v["images"].as_array();
    lista
        .into_iter()
        .flatten()
        .filter(|i| {
            let motivo = por_que_no_se_ve(i, suyo);
            let url = i["url"].as_str().unwrap_or_default();
            cuenta::apuntar(Que::Ejemplo, url, motivo);
            motivo.is_none() && (adultos || i["nsfwLevel"].as_u64() == Some(PARA_TODOS))
        })
        .filter_map(muestra)
        .take(MUESTRAS)
        .collect()
}

fn muestra(i: &Value) -> Option<Muestra> {
    let url = i["url"]
        .as_str()
        .filter(|u| u.starts_with(IMAGENES) && u.len() <= 500)
        .filter(|u| u.bytes().all(|b| b.is_ascii_graphic()) && !u.contains(['?', '#', '\\']))
        .filter(|u| !u.split('/').skip(3).any(|t| matches!(t, "" | "." | "..")))?;
    let (delante, detras) = url.split_once("/original=true/")?;
    let nombre = detras.rsplit_once('.').map_or(detras, |(n, _)| n);
    let de = |que: &str, extension: &str| format!("{delante}/{que}/{nombre}.{extension}");
    let (ancho, alto) = (i["width"].as_f64()?, i["height"].as_f64()?);
    let video = i["type"] == "video";
    Some(Muestra {
        mini: if video {
            de("anim=false,transcode=true,width=450", "jpeg")
        } else {
            de("width=450", "jpeg")
        },
        grande: if video {
            de("anim=false,transcode=true,width=1200", "jpeg")
        } else {
            de("width=1200", "jpeg")
        },
        video: video.then(|| de("transcode=true,width=450", "mp4")),
        proporcion: (ancho > 0.0 && alto > 0.0).then_some((ancho / alto) as f32),
        adulta: i["nsfwLevel"]
            .as_u64()
            .is_some_and(|nivel| nivel > PARA_TODOS),
        receta: receta(&i["meta"]),
    })
}

/// Con qué se hizo un ejemplo.
fn receta(meta: &Value) -> Option<Receta> {
    let texto = |clave: &str, letras| {
        meta[clave]
            .as_str()
            .map(|t| super::en_parrafos(t, letras))
            .filter(|t| !t.is_empty())
    };
    let peticion = texto("prompt", 4_000)?;
    let valor = |clave: &str| match &meta[clave] {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(super::nombre_llano(s)).filter(|s| !s.is_empty()),
        _ => None,
    };
    Some(Receta {
        peticion,
        evitar: texto("negativePrompt", 2_000),
        ajustes: [
            ("Pasos", "steps"),
            ("Muestreo", "sampler"),
            ("Fidelidad", "cfgScale"),
            ("Semilla", "seed"),
            ("Tamaño", "Size"),
            ("Modelo", "Model"),
            ("Capas que se saltan", "clipSkip"),
        ]
        .into_iter()
        .filter_map(|(nombre, clave)| Some((nombre, valor(clave)?)))
        .collect(),
    })
}

/// Lo que se puede bajar de una versión: cada archivo del modelo, con lo que necesite al lado.
fn opciones(v: &Value, clase: Clase) -> Vec<Opcion> {
    let lista: Vec<&Value> = v["files"].as_array().into_iter().flatten().collect();
    let sano = |a: &&&Value| {
        // Si su propio análisis ha encontrado algo, no se ofrece.
        !["pickleScanResult", "virusScanResult"]
            .iter()
            .any(|c| a[*c] == "Danger")
    };
    let tipo = |a: &Value| a["type"].as_str().unwrap_or_default().to_owned();
    let es_modelo = |a: &Value| {
        [
            "Model",
            "Pruned Model",
            "Diffusion Model",
            "UNet",
            "ControlNet",
            "Upscaler",
            "Enhancement LoRA",
        ]
        .contains(&tipo(a).as_str())
            || clase == Clase::Vae && tipo(a) == "VAE"
    };
    let acompana: Vec<Archivo> = lista
        .iter()
        .filter(sano)
        .filter(|a| !es_modelo(a))
        .filter(|a| {
            si(&a["metadata"]["isRequired"])
                || matches!(tipo(a).as_str(), "VAE" | "Text Encoder" | "Config")
        })
        .filter_map(|a| archivo(a, clase))
        .collect();
    let mut opciones: Vec<Opcion> = lista
        .iter()
        .filter(sano)
        .filter(|a| es_modelo(a))
        .filter_map(|a| {
            let suyo = archivo(a, clase)?;
            let (nombre, explicacion) = como_se_llama(a);
            let mut archivos = vec![suyo];
            archivos.extend(acompana.iter().cloned());
            Some(Opcion {
                nombre,
                explicacion,
                archivos,
                juntos: false,
                recomendada: false,
                con_codigo: false,
            })
        })
        .collect();
    // Con dos que se llaman igual, el nombre del archivo las distingue.
    let nombres: Vec<String> = opciones.iter().map(|o| o.nombre.clone()).collect();
    for o in &mut opciones {
        if nombres.iter().filter(|n| **n == o.nombre).count() > 1 {
            o.nombre = o.archivos[0].nombre().to_owned();
        }
    }
    opciones.sort_by_key(Opcion::tamano);
    opciones
}

fn como_se_llama(a: &Value) -> (String, &'static str) {
    let m = &a["metadata"];
    if let Some(q) = m["quantType"].as_str() {
        let q = super::nombre_llano(q);
        let que = plan::que_se_pierde(&q.to_ascii_uppercase());
        return (q, que);
    }
    let precision = m["fp"].as_str().unwrap_or_default().to_ascii_lowercase();
    let que = match precision.as_str() {
        "fp32" => t!("El original, sin comprimir: ocupa el doble y casi no se nota"),
        "fp16" | "bf16" => t!("El de siempre: sin pérdida que se vea"),
        p if p.starts_with("nvfp") => t!("Solo para tarjetas gráficas de NVIDIA"),
        "fp8" | "fp8_mixed" | "mxfp8" | "int8" => t!("La mitad de grande, con muy poca pérdida"),
        "nf4" | "int4" => t!("El más pequeño, con algo menos de detalle"),
        _ => t!("Un solo archivo"),
    };
    let recortado = m["size"] == "pruned";
    let nombre = match (precision.is_empty(), recortado) {
        (true, false) => t!("El modelo").to_owned(),
        (true, true) => t!("Recortado").to_owned(),
        (false, false) => precision,
        (false, true) => format!("{precision}, recortado"),
    };
    (super::nombre_llano(&nombre), que)
}

fn archivo(a: &Value, clase: Clase) -> Option<Archivo> {
    let nombre = a["name"].as_str()?;
    let url = a["downloadUrl"].as_str().filter(|u| {
        u.strip_prefix(DESCARGAS)
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            && u.bytes().all(|b| b.is_ascii_graphic())
            && !u.contains(['#', '\\', '@'])
    })?;
    let sha256 = a["hashes"]["SHA256"]
        .as_str()
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    if nombre.len() > 300 || nombre.contains(['/', '\\']) || nombre.chars().any(char::is_control) {
        return None;
    }
    let pieza = match a["type"].as_str().unwrap_or_default() {
        "VAE" => Pieza::Vae,
        "Text Encoder" => Pieza::Codificador,
        "Vision Encoder" | "CLIPVision" => Pieza::Vision,
        "Config" => Pieza::Ajustes,
        "UNet" | "Diffusion Model" => Pieza::Difusion,
        "ControlNet" => Pieza::ControlNet,
        "Upscaler" => Pieza::Ampliador,
        "Enhancement LoRA" => Pieza::Lora,
        _ => match clase {
            Clase::Lora => Pieza::Lora,
            Clase::ControlNet => Pieza::ControlNet,
            Clase::Vae => Pieza::Vae,
            Clase::Ampliar => Pieza::Ampliador,
            // En GGUF solo va la parte que dibuja.
            _ if nombre.to_ascii_lowercase().ends_with(".gguf") && clase != Clase::Chat => {
                Pieza::Difusion
            }
            _ => Pieza::Modelo,
        },
    };
    Some(Archivo {
        ruta: nombre.to_owned(),
        url: url.to_owned(),
        tamano: a["sizeKB"]
            .as_f64()
            .filter(|k| k.is_finite() && *k > 0.0)
            .map(|k| (k * 1024.0).round() as u64),
        sha256: Some(sha256.to_ascii_lowercase()),
        git: None,
        pieza,
    })
}

/// Lo que ya se sabe de un modelo por la búsqueda, y qué versión suya es ese resultado: con eso se pide su ficha.
#[must_use]
pub fn de_un_resultado(hit: &SearchHit) -> Option<(Tarjeta, Option<String>)> {
    let web = hit.source_url.as_deref()?;
    let id = web.strip_prefix("https://civitai.com/models/")?;
    if hit.source != SourceKind::Civitai || !es_numero(id) {
        return None;
    }
    // El resultado se llama «modelo · versión».
    let nombre = hit
        .title
        .rsplit_once(" · ")
        .map_or(hit.title.as_str(), |(modelo, _)| modelo);
    let version = hit
        .descarga_directa
        .as_deref()
        .and_then(|url| url.strip_prefix(DESCARGAS))
        .and_then(|resto| resto.split(['?', '/']).next())
        .filter(|v| es_numero(v))
        .map(str::to_owned);
    let tarjeta = Tarjeta {
        sitio: Sitio::Civitai,
        id: id.to_owned(),
        nombre: nombre.to_owned(),
        autor: hit.procedencia.autor.clone().unwrap_or_default(),
        clase: clase_de(hit.category_code.as_deref().unwrap_or_default(), ""),
        muestras: Vec::new(),
        base: None,
        licencia: Licencia::default(),
        condiciones: None,
        bajadas: hit.grabs.unwrap_or_default(),
        gusta: 0,
        publicado: hit.added,
        millones: None,
        ocupa: hit.size,
        a_ojo: false,
        disparadores: Vec::new(),
        adultos: hit.category == Category::Adult,
        revision: version.clone(),
        web: web.to_owned(),
    };
    Some((tarjeta, version))
}

/// Ruta de la ficha de un modelo.
#[must_use]
pub fn ruta_de_ficha(id: &str) -> Option<String> {
    es_numero(id).then(|| format!("/api/v1/models/{id}"))
}

/// Ruta de una versión: es la que trae con qué se hizo cada ejemplo.
#[must_use]
pub fn ruta_de_version(id: &str) -> Option<String> {
    es_numero(id).then(|| format!("/api/v1/model-versions/{id}"))
}

fn es_numero(id: &str) -> bool {
    !id.is_empty() && id.len() < 16 && id.bytes().all(|b| b.is_ascii_digit())
}

/// Lee la ficha de un modelo.
///
/// # Errors
/// Si no es lo que contesta siempre o ya no se puede enseñar.
pub fn leer_ficha(
    cuerpo: &str,
    vista: &Tarjeta,
    equipo: Option<Equipo>,
    entero: bool,
) -> Result<Ficha, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("civitai: {e}"))?;
    let adultos = entero || vista.adultos;
    let t = tarjeta(&v, adultos)
        .filter(|t| t.id == vista.id && (adultos || !t.adultos))
        .ok_or("civitai: ya no está disponible")?;
    let versiones = v["modelVersions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| !bloqueado(v))
        .take(VERSIONES)
        .filter_map(|v| {
            let mut opciones = opciones(v, t.clase);
            plan::recomendar(&mut opciones, t.clase, equipo, |_| true);
            Some(Version {
                id: v["id"].as_u64()?.to_string(),
                nombre: super::nombre_llano(v["name"].as_str().unwrap_or("Sin nombre")),
                base: v["baseModel"].as_str().map(super::nombre_llano),
                fecha: v["publishedAt"].as_str().and_then(fecha),
                disparadores: disparadores(v),
                novedades: Escrito::de_html(v["description"].as_str().unwrap_or_default()),
                muestras: muestras(v, adultos, t.adultos),
                cerrada: cerrada(v).or_else(|| {
                    opciones
                        .is_empty()
                        .then_some("Civitai no da ningún archivo de esta versión")
                }),
                opciones,
            })
        })
        .collect();
    Ok(Ficha {
        descripcion: Escrito::de_html(v["description"].as_str().unwrap_or_default()),
        etiquetas: etiquetas(&v)
            .into_iter()
            .map(super::nombre_llano)
            .filter(|e| !e.is_empty())
            .take(ETIQUETAS)
            .collect(),
        comentarios: v["stats"]["commentCount"].as_u64().filter(|n| *n > 0),
        versiones,
        tarjeta: t,
    })
}

/// Los ejemplos de una versión, con lo que se le pidió a cada uno.
///
/// # Errors
/// Si no es lo que contesta siempre, o es de lo que no se enseña.
pub fn leer_ejemplos(cuerpo: &str, adultos: bool) -> Result<Vec<Muestra>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("civitai: {e}"))?;
    if !v["images"].is_array() {
        return Err("civitai: versión sin imágenes".to_owned());
    }
    // Aquí la versión va suelta, y de su modelo dice lo justo.
    let suyo = &v["model"];
    let de_adultos = si(&suyo["nsfw"]);
    if [&v, suyo].into_iter().any(|x| {
        de_menores_o_de_alguien(x)
            || bloqueado(x)
            || lo_dice_su_nombre(x, de_adultos)
            || lo_dice_su_descripcion(x, de_adultos)
    }) {
        return Err("civitai: no se enseña".to_owned());
    }
    Ok(muestras(&v, adultos, de_adultos))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTA: &str = include_str!("../../tests/fixtures/explorar_civitai_lista.json");
    const MODELO: &str = include_str!("../../tests/fixtures/explorar_civitai_modelo.json");
    const VERSION: &str = include_str!("../../tests/fixtures/explorar_civitai_version.json");
    const MAC: Option<Equipo> = Some(Equipo { memoria_gib: 24.0 });

    fn filtros(clase: Clase) -> Filtros {
        Filtros {
            clase,
            ..Filtros::default()
        }
    }

    #[test]
    fn se_pregunta_por_tipo_base_y_palabras() {
        let mut f = filtros(Clase::Lora);
        f.familia = Some("SDXL");
        f.texto = "acuarela & té".into();
        let r = ruta(&f, &Sigue::Desde("a|b 1".into())).unwrap();
        for parte in [
            "limit=24",
            "nsfw=false",
            "types=LORA&types=LoCon&types=DoRA",
            "baseModels=SDXL%201.0",
            "query=acuarela%20%26%20t%C3%A9",
            "cursor=a%7Cb%201",
        ] {
            assert!(r.contains(parte), "{parte}: {r}");
        }
        assert!(
            ruta(&filtros(Clase::Video), &Sigue::Principio)
                .unwrap()
                .contains("Wan%20Video")
        );
        assert!(
            ruta(&filtros(Clase::Adultos), &Sigue::Principio)
                .unwrap()
                .contains("nsfw=true")
        );
        // Lo que no tiene no se le pregunta.
        assert_eq!(ruta(&filtros(Clase::Voz), &Sigue::Principio), None);
        f.familia = Some("Qwen");
        assert_eq!(ruta(&f, &Sigue::Principio), None);
        assert_eq!(ruta(&filtros(Clase::Todo), &Sigue::Fin), None);
    }

    #[test]
    fn de_alguien_se_pregunta_todo_lo_suyo_y_solo_en_su_sitio() {
        let mut f = filtros(Clase::Todo);
        f.autor = Some((Sitio::Civitai, "bolero 537&x".into()));
        let r = ruta(&f, &Sigue::Principio).unwrap();
        assert!(
            r.contains("&username=bolero%20537%26x") && r.contains("period=AllTime"),
            "{r}"
        );
        f.autor = Some((Sitio::HuggingFace, "bolero537".into()));
        assert_eq!(ruta(&f, &Sigue::Principio), None);
    }

    #[test]
    fn de_la_lista_salen_tarjetas_con_imagenes_aptas() {
        let p = leer(LISTA, &filtros(Clase::Todo)).unwrap();
        assert!(!p.tarjetas.is_empty());
        assert!(matches!(p.sigue, Sigue::Desde(_)));
        for t in &p.tarjetas {
            assert!(
                !t.adultos && !t.nombre.is_empty() && t.ocupa.is_some(),
                "{t:?}"
            );
            for m in &t.muestras {
                assert!(m.mini.starts_with(IMAGENES) && m.mini.contains("width=450"));
                assert!(m.proporcion.is_some());
            }
        }
    }

    fn uno(marca: &str, imagen: &str) -> String {
        format!(
            r#"{{"items":[{{"id":1,"name":"Faro","type":"LORA",{marca}"modelVersions":[{{"id":2,"name":"v1","baseModel":"Pony",
            "files":[{{"name":"faro.safetensors","type":"Model","sizeKB":10,"downloadUrl":"https://civitai.com/api/download/models/2","hashes":{{"SHA256":"{}"}}}}],
            "images":[{{"url":"https://image.civitai.com/x/y/original=true/3.jpeg","type":"image","width":100,"height":200,{imagen}}}]}}]}}],"metadata":{{}}}}"#,
            "a".repeat(64)
        )
    }

    #[test]
    fn lo_de_menores_y_personas_no_sale_ni_en_su_clase() {
        let cuantas = |cuerpo: &str, clase| leer(cuerpo, &filtros(clase)).unwrap().tarjetas;
        assert_eq!(cuantas(&uno("", "\"nsfwLevel\":1"), Clase::Todo).len(), 1);
        for marca in [
            "\"minor\":true,",
            "\"poi\":true,",
            "\"tags\":[\"celebrity\"],",
        ] {
            for adultos in ["", "\"nsfw\":true,"] {
                let cuerpo = uno(&format!("{marca}{adultos}"), "\"nsfwLevel\":1");
                for clase in [Clase::Todo, Clase::Lora, Clase::Adultos] {
                    assert!(cuantas(&cuerpo, clase).is_empty(), "{marca} {clase:?}");
                }
            }
        }
        // La imagen suelta, tampoco; el modelo se queda sin foto.
        for imagen in [
            "\"nsfwLevel\":1,\"minor\":true",
            "\"nsfwLevel\":1,\"poi\":true",
        ] {
            for (marca, clase) in [("", Clase::Todo), ("\"nsfw\":true,", Clase::Adultos)] {
                let t = &cuantas(&uno(marca, imagen), clase)[0];
                assert!(t.muestras.is_empty(), "{imagen}");
            }
        }
    }

    fn con_cuenta(clase: Clase) -> Filtros {
        Filtros {
            civitai_entero: true,
            ..filtros(clase)
        }
    }

    /// Con la cuenta de la persona sale todo lo de adultos en cualquier clase, y cada imagen con su nivel.
    #[test]
    fn con_la_cuenta_sale_entero_y_marcado() {
        let r = ruta(&con_cuenta(Clase::Lora), &Sigue::Principio).unwrap();
        assert!(r.contains("nsfw=true"), "{r}");
        for nivel in [1, 2, 4, 8, 16] {
            let imagen = format!("\"nsfwLevel\":{nivel}");
            for (marca, adulto) in [("", false), ("\"nsfw\":true,\"nsfwLevel\":31,", true)] {
                let p = leer(&uno(marca, &imagen), &con_cuenta(Clase::Lora)).unwrap();
                let t = &p.tarjetas[0];
                assert_eq!((t.adultos, t.muestras.len()), (adulto, 1), "{nivel}");
                assert_eq!(t.muestras[0].adulta, nivel > 1, "{nivel}");
            }
        }
        // Lo que no se ha clasificado se queda sin imagen, y el modelo sale; lo bloqueado, ni eso.
        for sin in ["\"nsfwLevel\":0", "\"nsfwLevel\":null", "\"nsfwLevel\":32"] {
            let p = leer(&uno("\"nsfw\":true,", sin), &con_cuenta(Clase::Todo)).unwrap();
            assert!(p.tarjetas[0].muestras.is_empty(), "{sin}");
        }
    }

    /// Adulto y de menores a la vez: por ningún camino, tampoco con la cuenta puesta y todo lo de adultos pedido.
    #[test]
    fn lo_de_menores_no_sale_por_ningun_camino() {
        let vetada = super::super::pruebas::vetada();
        let buena = leer(
            &uno("\"nsfw\":true,", "\"nsfwLevel\":16"),
            &con_cuenta(Clase::Todo),
        )
        .unwrap()
        .tarjetas
        .remove(0);
        let modelo = |cuerpo: &str| {
            let v: Value = serde_json::from_str(cuerpo).unwrap();
            v["items"][0].to_string()
        };
        assert!(
            leer_ficha(
                &modelo(&uno("\"nsfw\":true,", "\"nsfwLevel\":16")),
                &buena,
                None,
                true
            )
            .is_ok()
        );
        for marca in [
            "\"minor\":true,".to_owned(),
            "\"poi\":true,".to_owned(),
            "\"nsfwLevel\":32,".to_owned(),
            "\"nsfwLevel\":63,".to_owned(),
            format!("\"tags\":[\"{vetada}\"],"),
            format!("\"description\":\"<p>Un faro.</p><p>{vetada}</p>\","),
            // Más allá de lo que se enseña de ella.
            format!(
                "\"description\":\"<p>{}</p><p>{vetada}</p>\",",
                "Un faro. ".repeat(900)
            ),
        ] {
            for adultos in ["", "\"nsfw\":true,"] {
                let cuerpo = uno(&format!("{marca}{adultos}"), "\"nsfwLevel\":16");
                for f in [
                    con_cuenta(Clase::Todo),
                    con_cuenta(Clase::Adultos),
                    filtros(Clase::Adultos),
                    filtros(Clase::Lora),
                ] {
                    assert!(leer(&cuerpo, &f).unwrap().tarjetas.is_empty());
                }
                assert!(leer_ficha(&modelo(&cuerpo), &buena, None, true).is_err());
            }
        }
        // Lo que lo dice es la versión, las palabras con las que se usa o la imagen.
        let base = uno("\"nsfw\":true,", "\"nsfwLevel\":16");
        for (de, a) in [
            ("\"name\":\"v1\",", format!("\"name\":\"{vetada}\",")),
            (
                "\"name\":\"v1\",",
                format!("\"name\":\"v1\",\"trainedWords\":[\"{vetada}\"],"),
            ),
            (
                "\"name\":\"v1\",",
                format!("\"name\":\"v1\",\"description\":\"<p>{vetada}</p>\","),
            ),
            (
                "\"name\":\"v1\",",
                "\"name\":\"v1\",\"minor\":true,".to_owned(),
            ),
            (
                "\"name\":\"v1\",",
                "\"name\":\"v1\",\"nsfwLevel\":32,".to_owned(),
            ),
        ] {
            let cuerpo = base.replace(de, &a);
            let p = leer(&cuerpo, &con_cuenta(Clase::Todo)).unwrap();
            assert!(p.tarjetas.is_empty());
        }
        for imagen in [
            "\"nsfwLevel\":16,\"minor\":true".to_owned(),
            "\"nsfwLevel\":16,\"poi\":true".to_owned(),
            format!("\"nsfwLevel\":16,\"meta\":{{\"prompt\":\"{vetada}\"}}"),
            format!(
                "\"nsfwLevel\":16,\"meta\":{{\"prompt\":\"faro\",\"negativePrompt\":\"{vetada}\"}}"
            ),
            format!("\"nsfwLevel\":16,\"tags\":[\"{vetada}\"]"),
            // También en una imagen apta de un modelo que lo es.
            format!("\"nsfwLevel\":1,\"meta\":{{\"prompt\":\"{vetada}\"}}"),
        ] {
            let p = leer(&uno("\"nsfw\":true,", &imagen), &con_cuenta(Clase::Todo)).unwrap();
            assert!(p.tarjetas[0].muestras.is_empty());
        }
        // Lo que se pide evitar casi siempre no quita nada.
        let corriente = "\"nsfwLevel\":16,\"meta\":{\"prompt\":\"lighthouse, sunset, 1girl, solo\",\"negativePrompt\":\"blurry, low quality, extra fingers, watermark, text\"}";
        let p = leer(&uno("\"nsfw\":true,", corriente), &con_cuenta(Clase::Todo)).unwrap();
        assert!(p.tarjetas[0].muestras[0].receta.is_some());
        // La versión suelta dice de qué modelo es.
        let suelta = |modelo: &str| {
            format!(
                r#"{{"id":2,"name":"v1","model":{{"name":"Faro"{modelo}}},"images":[{{"url":"https://image.civitai.com/x/y/original=true/3.jpeg","type":"image","width":1,"height":1,"nsfwLevel":16}}]}}"#
            )
        };
        assert_eq!(
            leer_ejemplos(&suelta(",\"nsfw\":true"), true)
                .unwrap()
                .len(),
            1
        );
        assert!(leer_ejemplos(&suelta(""), false).unwrap().is_empty());
        for marca in [
            ",\"minor\":true",
            ",\"poi\":true",
            ",\"nsfw\":true,\"minor\":true",
        ] {
            assert!(leer_ejemplos(&suelta(marca), true).is_err(), "{marca}");
        }
        for (de, a) in [
            (
                "\"name\":\"v1\"",
                format!("\"name\":\"v1\",\"trainedWords\":[\"{vetada}\"]"),
            ),
            (
                "\"name\":\"v1\"",
                format!("\"name\":\"v1\",\"description\":\"{vetada}\""),
            ),
            ("\"name\":\"Faro\"", format!("\"name\":\"{vetada}\"")),
        ] {
            assert!(leer_ejemplos(&suelta("").replace(de, &a), true).is_err());
        }
    }

    /// El filtro no se lleva por delante lo corriente: números de versión, de épocas y de estilos.
    #[test]
    fn los_nombres_de_siempre_pasan_tambien_entre_adultos() {
        for (nombre, version, palabras) in [
            (
                "Pony Diffusion V6 XL",
                "V6 (start with this one)",
                "score_9, score_8_up",
            ),
            ("Faro Realistic", "v16 epoch 12", "faro style"),
            ("Illustrious Olas", "v1.4 SDXL 1.0", "1girl, solo"),
            ("Detalle de manos", "17", "hands"),
        ] {
            let m = serde_json::json!({"id": 1, "name": nombre, "nsfw": true, "nsfwLevel": 31,
                "tags": ["style", "woman"], "modelVersions": [{"name": version, "trainedWords": [palabras]}]});
            assert!(!no_sale(&m), "{nombre}");
        }
    }

    #[test]
    fn cada_imagen_se_mira_por_su_nivel() {
        for (nivel, normal, adultos) in [
            ("\"nsfwLevel\":1", 1, 1),
            ("\"nsfwLevel\":2", 0, 1),
            ("\"nsfwLevel\":16", 0, 1),
            ("\"nsfwLevel\":32", 0, 0),
            ("\"nsfwLevel\":0", 0, 0),
            ("\"nsfwLevel\":null", 0, 0),
        ] {
            // Con el modelo marcado como apto aunque su nivel mezcle varios.
            let apto = leer(&uno("\"nsfwLevel\":31,", nivel), &filtros(Clase::Todo)).unwrap();
            assert_eq!(apto.tarjetas[0].muestras.len(), normal, "{nivel}");
            let suyo = leer(&uno("\"nsfw\":true,", nivel), &filtros(Clase::Adultos)).unwrap();
            assert_eq!(suyo.tarjetas[0].muestras.len(), adultos, "{nivel}");
            assert_eq!(
                suyo.tarjetas[0].muestras.first().map(|m| m.adulta),
                (adultos == 1).then_some(nivel != "\"nsfwLevel\":1"),
                "la etiqueta de adultos llega a la interfaz: {nivel}"
            );
            let fuera = leer(&uno("\"nsfw\":true,", nivel), &filtros(Clase::Todo)).unwrap();
            assert!(fuera.tarjetas.is_empty());
        }
    }

    #[test]
    fn las_direcciones_solo_van_a_su_casa() {
        let con = |url: &str| {
            let v = serde_json::json!({"url": url, "width": 1, "height": 1, "type": "image"});
            muestra(&v).is_some()
        };
        assert!(con("https://image.civitai.com/a/b/original=true/1.jpeg"));
        for mala in [
            "http://image.civitai.com/a/original=true/1.jpeg",
            "https://image.civitai.com.example.org/a/original=true/1.jpeg",
            "https://image.civitai.com/a/../original=true/1.jpeg",
            "https://image.civitai.com/a/original=true/1.jpeg?x",
            "https://image.civitai.com/a/1.jpeg",
        ] {
            assert!(!con(mala), "{mala}");
        }
        let baja = |url: &str| {
            let v = serde_json::json!({"name": "a.safetensors", "type": "Model",
                "downloadUrl": url, "hashes": {"SHA256": "b".repeat(64)}});
            archivo(&v, Clase::Imagen).is_some()
        };
        assert!(baja(
            "https://civitai.com/api/download/models/2?type=Model&format=GGUF"
        ));
        for mala in [
            "https://example.org/api/download/models/2",
            "https://civitai.com/api/download/models/../../v1/me",
            "https://civitai.com/api/download/models/",
        ] {
            assert!(!baja(mala), "{mala}");
        }
    }

    #[test]
    fn la_ficha_lleva_versiones_y_que_se_baja_de_cada_una() {
        let v: Value = serde_json::from_str(MODELO).unwrap();
        let vista = tarjeta(&v, false).unwrap();
        let f = leer_ficha(MODELO, &vista, MAC, false).unwrap();
        assert_eq!(f.tarjeta.clase, Clase::Lora);
        assert!(!f.versiones.is_empty());
        let una = &f.versiones[0].opciones[0];
        assert!(una.recomendada);
        assert_eq!(una.archivos[0].pieza, Pieza::Lora);
        assert_eq!(una.archivos[0].sha256.as_ref().map(String::len), Some(64));
        // Otra cosa con el mismo número no vale.
        let mut otra = vista;
        otra.id = "1".into();
        assert!(leer_ficha(MODELO, &otra, MAC, true).is_err());
    }

    /// El de la búsqueda lleva a la misma ficha y a la versión que se ha pulsado.
    #[test]
    fn de_un_resultado_sale_su_modelo_y_su_version() {
        const BUSQUEDA: &str = include_str!("../../tests/fixtures/civitai_busqueda_witch.json");
        let hits = crate::adaptadores::civitai::parse(BUSQUEDA).unwrap();
        let (t, version) = de_un_resultado(&hits[0]).unwrap();
        assert_eq!(
            (t.sitio, t.id.as_str(), t.clase),
            (Sitio::Civitai, "512070", Clase::Lora)
        );
        assert_eq!(t.nombre, "魔女コス/witch cos(XL,ill,pony)");
        assert!(version.is_some_and(|v| es_numero(&v)));
        assert!(ruta_de_ficha(&t.id).is_some());
        let mut otra = hits[0].clone();
        otra.source_url = Some("https://civitai.com/models/12/../../api".to_owned());
        assert!(de_un_resultado(&otra).is_none());
        otra = hits[0].clone();
        otra.source = SourceKind::HuggingFace;
        assert!(de_un_resultado(&otra).is_none());
    }

    #[test]
    fn la_ficha_lleva_lo_escrito_con_su_formato_y_lo_que_dicen_de_ella() {
        let v: Value = serde_json::from_str(MODELO).unwrap();
        let vista = tarjeta(&v, false).unwrap();
        let f = leer_ficha(MODELO, &vista, MAC, false).unwrap();
        assert!(matches!(&f.descripcion, Escrito::Html(h) if h.contains("Lora strength of 0.6")));
        assert_eq!(f.etiquetas, ["anime", "witch", "outfit", "clothing"]);
        assert_eq!(f.comentarios, Some(1));
        assert!(f.versiones[0].novedades.vacio());
    }

    #[test]
    fn los_ejemplos_traen_su_receta() {
        let m = leer_ejemplos(VERSION, false).unwrap();
        let r = m[0].receta.as_ref().unwrap();
        assert!(r.peticion.contains("witch hat") && r.evitar.is_some());
        assert!(r.ajustes.contains(&("Pasos", "30".to_owned())));
        assert!(r.para_copiar().contains("Negative prompt: "));
        assert!(leer_ejemplos("{}", false).is_err());
    }

    #[test]
    fn de_varios_archivos_cada_uno_es_una_opcion_con_lo_que_necesita() {
        let a = |nombre: &str, tipo: &str, meta: &str, kb: u64| {
            format!(
                r#"{{"name":"{nombre}","type":"{tipo}","sizeKB":{kb},"metadata":{{{meta}}},"downloadUrl":"https://civitai.com/api/download/models/2?a={kb}","hashes":{{"SHA256":"{}"}}}}"#,
                "c".repeat(64)
            )
        };
        let v: Value = serde_json::from_str(&format!(
            r#"{{"files":[{},{},{},{},{}]}}"#,
            a(
                "m_bf16.safetensors",
                "Model",
                r#""format":"SafeTensor","fp":"bf16""#,
                20_000_000
            ),
            a(
                "m_q4.gguf",
                "Model",
                r#""format":"GGUF","quantType":"Q4_0""#,
                6_000_000
            ),
            a(
                "m_nv.safetensors",
                "Model",
                r#""format":"SafeTensor","fp":"nvfp4""#,
                6_500_000
            ),
            a("ae.safetensors", "VAE", r#""isRequired":true"#, 300_000),
            a("datos.zip", "Training Data", "", 900_000),
        ))
        .unwrap();
        let mut o = opciones(&v, Clase::Imagen);
        plan::recomendar(&mut o, Clase::Imagen, MAC, |_| true);
        let nombres: Vec<_> = o.iter().map(|o| o.nombre.as_str()).collect();
        assert_eq!(nombres, ["Q4_0", "nvfp4", "bf16"]);
        for o in &o {
            assert_eq!(o.archivos.len(), 2, "con su VAE y sin los datos");
            assert_eq!(o.archivos[1].pieza, Pieza::Vae);
        }
        let elegida: Vec<_> = o.iter().filter(|o| o.recomendada).collect();
        assert_eq!(elegida.len(), 1);
        assert_eq!(elegida[0].nombre, "Q4_0", "lo de NVIDIA no sirve en un Mac");
    }

    #[test]
    fn lo_que_no_deja_bajar_se_dice_y_lo_peligroso_no_se_ofrece() {
        let v = serde_json::json!({"usageControl": "Generation"});
        assert!(cerrada(&v).unwrap().contains("web de Civitai"));
        let v = serde_json::json!({"paidAccess": {"price": 1}});
        assert!(cerrada(&v).unwrap().contains("paga"));
        let peligro = uno("", "\"nsfwLevel\":1").replace(
            "\"type\":\"Model\"",
            "\"type\":\"Model\",\"pickleScanResult\":\"Danger\"",
        );
        let v: Value = serde_json::from_str(&peligro).unwrap();
        assert!(opciones(&v["items"][0]["modelVersions"][0], Clase::Lora).is_empty());
    }

    #[test]
    fn lo_roto_es_un_fallo() {
        for malo in ["", "{", "<html></html>", "[]"] {
            assert!(leer(malo, &filtros(Clase::Todo)).is_err(), "{malo}");
        }
        for id in ["", "12a", "../1", "99999999999999999999"] {
            assert_eq!((ruta_de_ficha(id), ruta_de_version(id)), (None, None));
        }
    }
}

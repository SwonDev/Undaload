//! Parte libros, PDF, subtítulos, fotos y conversaciones en trozos breves con su sitio exacto.
//! Todo lo leído viene de archivos o mensajes no fiables: se acotan tamaños, se rechazan enlaces
//! simbólicos y se limpian etiquetas y caracteres de control (incluidas las marcas de fragmento).

use std::path::{Path, PathBuf};

use crate::sueltos;
use crate::textos::{ABRE, CIERRA};

/// Máximo de bytes que se leen de un archivo de subtítulos (igual que `undaload_sources::subtitulos`).
pub const MAX_SUB_BYTES: u64 = 4 * 1024 * 1024;
/// Tamaño objetivo de un trozo de texto o libro para buscar por significado.
pub const MAX_TROZO_CHARS: usize = 900;
/// Solapamiento entre trozos consecutivos del mismo bloque de texto.
const SOLAPE_CHARS: usize = 120;
/// Máximo de caracteres guardados para enseñar como fragmento en la interfaz.
pub const MAX_MUESTRA_CHARS: usize = 240;
/// Topes de trozos por fuente para que una obra gigante no monopolice el índice ni el disco.
pub const MAX_TROZOS_LIBRO: usize = 320;
pub const MAX_TROZOS_SUB: usize = 300;
pub const MAX_TROZOS_CONV: usize = 80;
/// Ventana objetivo al agrupar subtítulos en un mismo recuerdo.
const VENTANA_SUB_CHARS: usize = 520;
const VENTANA_SUB_SEGS: u32 = 35;

/// Un trozo listo para guardarse en `recuerdos.db`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrozoNuevo {
    /// Página de PDF (0..), parte de libro (0..), segundo de vídeo (0..), 0 en foto o índice de mensaje.
    pub sitio: u32,
    /// Texto normalizado que se indexa en FTS5 y se pasa al modelo de embeddings.
    pub contenido: String,
    /// Extracto corto y limpio para enseñar junto al resultado.
    pub muestra: String,
}

impl TrozoNuevo {
    /// Construye un trozo saneando caracteres de control y acotando la muestra visible.
    #[must_use]
    pub fn nuevo(sitio: u32, texto: &str) -> Option<Self> {
        let contenido = limpiar_texto(texto, MAX_TROZO_CHARS);
        if contenido.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
            return None;
        }
        let muestra = recortar_muestra(&contenido, MAX_MUESTRA_CHARS);
        Some(Self {
            sitio,
            contenido,
            muestra,
        })
    }
}

/// Formatea un segundo en `M:SS` o `H:MM:SS`.
#[must_use]
pub fn formatear_segundo(segundo: u32) -> String {
    let h = segundo / 3600;
    let m = (segundo % 3600) / 60;
    let s = segundo % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Elimina caracteres de control (incluidas las marcas de fragmento `\u{2}` y `\u{3}`),
/// colapsa espacios y recorta por límite de palabra sin partir caracteres UTF-8.
#[must_use]
pub fn limpiar_texto(texto: &str, max_chars: usize) -> String {
    let mut salida = String::with_capacity(texto.len().min(max_chars + 16));
    let mut espacio_pendiente = false;
    let mut cuenta = 0usize;
    for c in texto.chars() {
        if c == ABRE || c == CIERRA || c.is_control() {
            if c == ABRE || c == CIERRA || c == '\n' || c == '\r' || c == '\t' {
                espacio_pendiente = !salida.is_empty();
            }
            continue;
        }
        if c.is_whitespace() {
            espacio_pendiente = !salida.is_empty();
            continue;
        }
        if espacio_pendiente {
            if cuenta >= max_chars {
                break;
            }
            salida.push(' ');
            cuenta += 1;
            espacio_pendiente = false;
        }
        if cuenta >= max_chars {
            break;
        }
        salida.push(c);
        cuenta += 1;
    }
    salida.trim().to_owned()
}

/// Recorta un texto limpio a `max_chars` intentando no partir la última palabra.
#[must_use]
pub fn recortar_muestra(texto: &str, max_chars: usize) -> String {
    let total = texto.chars().count();
    if total <= max_chars {
        return texto.to_owned();
    }
    let limite = max_chars.saturating_sub(1);
    let corte: String = texto.chars().take(limite).collect();
    let limpio = corte
        .rfind(' ')
        .filter(|&p| p > corte.len() / 2)
        .map_or(corte.as_str(), |p| &corte[..p]);
    format!("{}…", limpio.trim_end_matches([',', ';', ':', ' ']))
}

/// Parte un bloque de texto (página de PDF o parte de libro) en trozos con solapamiento.
#[must_use]
pub fn partir_texto(sitio: u32, texto: &str, max_trozos: usize) -> Vec<TrozoNuevo> {
    if max_trozos == 0 {
        return Vec::new();
    }
    let tope_chars = max_trozos
        .saturating_mul(MAX_TROZO_CHARS)
        .saturating_add(16_000)
        .min(320_000);
    let limpio = limpiar_texto(texto, tope_chars);
    if limpio.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = limpio.chars().collect();
    let mut salida = Vec::new();
    let mut inicio = 0usize;
    while inicio < chars.len() && salida.len() < max_trozos {
        let mut fin = (inicio + MAX_TROZO_CHARS).min(chars.len());
        if fin < chars.len() {
            // Busca final de frase o espacio para no cortar palabras.
            let min_corte = inicio + MAX_TROZO_CHARS / 2;
            let frase = (min_corte..fin)
                .rev()
                .find(|&i| matches!(chars[i], '.' | '!' | '?') && chars.get(i + 1) == Some(&' '));
            let espacio = (min_corte..fin).rev().find(|&i| chars[i] == ' ');
            if let Some(p) = frase.map(|i| i + 1).or(espacio) {
                fin = p;
            }
        }
        let pedazo: String = chars[inicio..fin].iter().collect();
        if let Some(t) = TrozoNuevo::nuevo(sitio, &pedazo) {
            salida.push(t);
        }
        if fin >= chars.len() {
            break;
        }
        let siguiente_bruto = fin.saturating_sub(SOLAPE_CHARS);
        let siguiente = (siguiente_bruto..fin)
            .find(|&i| chars[i] == ' ')
            .map_or(fin, |i| i + 1);
        inicio = if siguiente <= inicio { fin } else { siguiente };
    }
    salida
}

/// Parte todos los trozos ya extraídos de `textos.db` respetando el tope por libro/PDF.
#[must_use]
pub fn partir_documento(trozos: &[crate::textos::Trozo]) -> Vec<TrozoNuevo> {
    let mut salida = Vec::new();
    for t in trozos {
        if salida.len() >= MAX_TROZOS_LIBRO {
            break;
        }
        let quedan = MAX_TROZOS_LIBRO - salida.len();
        salida.extend(partir_texto(t.sitio, &t.texto, quedan));
    }
    salida
}

/// Los subtítulos sueltos de una carpeta y de la suya de subtítulos. Se miran una vez para todos sus vídeos. Nada si
/// no se puede leer: su disco puede no estar.
#[must_use]
pub fn subtitulos_de(carpeta: &Path) -> Option<Vec<PathBuf>> {
    const CARPETAS: [&str; 5] = ["subs", "sub", "subtitles", "subtitulos", "subtítulos"];
    const MAX_ENTRADAS: usize = 20_000;
    let mut rutas = Vec::new();
    for e in std::fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .take(MAX_ENTRADAS)
    {
        let nombre = e.file_name().to_string_lossy().to_lowercase();
        if CARPETAS.contains(&nombre.as_str()) && e.file_type().is_ok_and(|t| t.is_dir()) {
            let dentro = std::fs::read_dir(e.path()).into_iter().flatten().flatten();
            rutas.extend(dentro.take(MAX_ENTRADAS).map(|s| s.path()));
        } else {
            rutas.push(e.path());
        }
    }
    rutas.retain(|r| {
        let visible = r
            .file_name()
            .is_some_and(|n| !n.to_string_lossy().starts_with('.'));
        visible
            && sueltos::es_de_subtitulos(r)
            && r.symlink_metadata()
                .is_ok_and(|m| m.is_file() && (1..=MAX_SUB_BYTES).contains(&m.len()))
    });
    rutas.sort();
    Some(rutas)
}

/// De esos subtítulos, los que llevan el nombre del vídeo.
#[must_use]
pub fn los_del_video(video: &Path, subtitulos: &[PathBuf]) -> Vec<PathBuf> {
    const MAX_SUBS: usize = 6;
    let base = video.file_stem().unwrap_or_default();
    let base = base.to_string_lossy().to_lowercase();
    let suyo = |r: &&PathBuf| {
        r.file_name()
            .is_some_and(|n| sueltos::lleva_el_nombre(&n.to_string_lossy().to_lowercase(), &base))
    };
    if base.is_empty() {
        return Vec::new();
    }
    subtitulos
        .iter()
        .filter(suyo)
        .take(MAX_SUBS)
        .cloned()
        .collect()
}

/// Lee y parte un archivo de subtítulos externo, con la misma lectura que el reproductor.
#[must_use]
pub fn leer_subtitulos(ruta: &Path) -> Vec<TrozoNuevo> {
    let Ok(meta) = std::fs::symlink_metadata(ruta) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SUB_BYTES {
        return Vec::new();
    }
    let Ok(leidos) = sueltos::leer(ruta, None) else {
        return Vec::new();
    };
    partir_subtitulos(&leidos.texto, leidos.extension)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LineaSub {
    segundo: u32,
    texto: String,
}

/// Parte el texto ya decodificado de un archivo SRT, VTT, ASS o SSA en ventanas temporales con segundo exacto.
#[must_use]
pub fn partir_subtitulos(texto: &str, ext: &str) -> Vec<TrozoNuevo> {
    let lineas = match ext {
        "ass" | "ssa" => leer_ass(texto),
        _ => leer_srt_o_vtt(texto),
    };
    agrupar_lineas(&lineas)
}

fn leer_srt_o_vtt(texto: &str) -> Vec<LineaSub> {
    let mut salida = Vec::new();
    let mut actual_seg: Option<u32> = None;
    let mut buf: Vec<String> = Vec::new();
    let mut cerrar = |seg: &mut Option<u32>, buf: &mut Vec<String>| {
        if let Some(s) = seg.take()
            && !buf.is_empty()
        {
            let junto = limpiar_etiquetas(&buf.join(" "));
            let limpio = limpiar_texto(&junto, MAX_TROZO_CHARS);
            if !limpio.is_empty() && salida.last().is_none_or(|l: &LineaSub| l.texto != limpio) {
                salida.push(LineaSub {
                    segundo: s,
                    texto: limpio,
                });
            }
        }
        buf.clear();
    };

    for raw in texto.lines() {
        let linea = raw.trim();
        if linea.is_empty() {
            cerrar(&mut actual_seg, &mut buf);
            continue;
        }
        if linea.starts_with("WEBVTT") || linea.starts_with("NOTE") || linea.starts_with("STYLE") {
            cerrar(&mut actual_seg, &mut buf);
            continue;
        }
        if let Some((inicio, _)) = linea.split_once("-->")
            && let Some(seg) = parsear_tiempo(inicio.trim())
        {
            cerrar(&mut actual_seg, &mut buf);
            actual_seg = Some(seg);
            continue;
        }
        if actual_seg.is_some() {
            buf.push(linea.to_owned());
        }
    }
    cerrar(&mut actual_seg, &mut buf);
    salida
}

fn leer_ass(texto: &str) -> Vec<LineaSub> {
    let mut salida = Vec::new();
    for raw in texto.lines() {
        let Some(resto) = raw.trim_start().strip_prefix("Dialogue:") else {
            continue;
        };
        let campos: Vec<&str> = resto.splitn(10, ',').collect();
        if campos.len() < 10 {
            continue;
        }
        let Some(seg) = parsear_tiempo(campos[1].trim()) else {
            continue;
        };
        let sin_saltos = campos[9]
            .replace("\\N", " ")
            .replace("\\n", " ")
            .replace("\\h", " ");
        let limpio = limpiar_texto(&limpiar_etiquetas(&sin_saltos), MAX_TROZO_CHARS);
        if !limpio.is_empty() && salida.last().is_none_or(|l: &LineaSub| l.texto != limpio) {
            salida.push(LineaSub {
                segundo: seg,
                texto: limpio,
            });
        }
    }
    salida
}

fn parsear_tiempo(hora: &str) -> Option<u32> {
    let sin_ms = hora.split_whitespace().next()?.split([',', '.']).next()?;
    let partes: Vec<u32> = sin_ms
        .split(':')
        .map(|p| p.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    match partes.as_slice() {
        [h, m, s] => Some(
            h.saturating_mul(3600)
                .saturating_add(m * 60)
                .saturating_add(*s),
        ),
        [m, s] => Some(m.saturating_mul(60).saturating_add(*s)),
        _ => None,
    }
}

/// Quita bloques ASS `{...}` y etiquetas HTML/VTT breves `<...>`, sin comerse comparaciones matemáticas.
fn limpiar_etiquetas(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let chars: Vec<char> = texto.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                // Solo se salta si cierra pronto (un `{` suelto no se come todo el subtítulo).
                if let Some(rel) = chars[i + 1..chars.len().min(i + 200)]
                    .iter()
                    .position(|&c| c == '}')
                {
                    i += rel + 2;
                    out.push(' ');
                    continue;
                }
            }
            '<' => {
                let siguiente = chars.get(i + 1).copied();
                if siguiente.is_some_and(|c| c.is_ascii_alphabetic() || c == '/')
                    && let Some(rel) = chars[i + 1..chars.len().min(i + 120)]
                        .iter()
                        .position(|&c| c == '>')
                {
                    i += rel + 2;
                    out.push(' ');
                    continue;
                }
            }
            _ => {}
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn agrupar_lineas(lineas: &[LineaSub]) -> Vec<TrozoNuevo> {
    let mut salida = Vec::new();
    let mut i = 0;
    while i < lineas.len() && salida.len() < MAX_TROZOS_SUB {
        let inicio_seg = lineas[i].segundo;
        let mut junto = String::new();
        let mut j = i;
        while j < lineas.len() {
            let l = &lineas[j];
            let duracion = l.segundo.saturating_sub(inicio_seg);
            if j > i
                && (duracion > VENTANA_SUB_SEGS
                    || junto.len() + l.texto.len() + 1 > VENTANA_SUB_CHARS)
            {
                break;
            }
            if !junto.is_empty() {
                junto.push(' ');
            }
            junto.push_str(&l.texto);
            j += 1;
        }
        if let Some(t) = TrozoNuevo::nuevo(inicio_seg, &junto) {
            salida.push(t);
        }
        if j >= lineas.len() {
            break;
        }
        // Solape de 1 línea cuando la ventana tenía al menos 3, para no partir diálogos.
        i = if j - i >= 3 { j - 1 } else { j };
    }
    salida
}

/// Lo que se ve en una foto y cómo se llama.
#[must_use]
pub fn de_foto(titulo: &str, ve: &[String]) -> Option<TrozoNuevo> {
    let ve: Vec<String> = ve.iter().take(12).map(|v| limpiar_texto(v, 48)).collect();
    let titulo = limpiar_texto(titulo, 120);
    TrozoNuevo::nuevo(0, &format!("{}. {titulo}", ve.join(", ")))
}

/// Parte una conversación ya guardada en el disco (`(es_usuario, texto)`), ignorando errores o vacíos.
#[must_use]
pub fn de_conversacion(titulo: &str, mensajes: &[(bool, String)]) -> Vec<TrozoNuevo> {
    let mut salida = Vec::new();
    let titulo = limpiar_texto(titulo, 100);
    let mut i = 0;
    while i < mensajes.len() && salida.len() < MAX_TROZOS_CONV {
        let (es_usuario, ref texto) = mensajes[i];
        let sitio = u32::try_from(i).unwrap_or(u32::MAX);
        if es_usuario {
            let mut bloque = limpiar_texto(texto, 380);
            if let Some((false, resp)) = mensajes.get(i + 1) {
                let r = limpiar_texto(resp, 460);
                if !r.is_empty() {
                    if !bloque.is_empty() {
                        bloque.push_str(" — ");
                    }
                    bloque.push_str(&r);
                    i += 1;
                }
            }
            if !titulo.is_empty() && !bloque.is_empty() {
                bloque = format!("{titulo}: {bloque}");
            }
            if let Some(t) = TrozoNuevo::nuevo(sitio, &bloque) {
                salida.push(t);
            }
        } else {
            let quedan = MAX_TROZOS_CONV - salida.len();
            salida.extend(partir_texto(sitio, texto, quedan.min(4)));
        }
        i += 1;
    }
    salida
}

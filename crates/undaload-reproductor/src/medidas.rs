//! Lo que pasa por dentro mientras se ve: se pregunta a mpv una vez por segundo, y solo si alguien lo mira.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::mensajes::{Medidas, Suceso};
use crate::mpv::Mpv;

/// Cada cuánto se pregunta.
const CADA: Duration = Duration::from_secs(1);
/// Sube al empezar y al parar: quien estuviera contando lo deja.
static TURNO: AtomicU64 = AtomicU64::new(0);

/// Empieza a contarlo, o lo deja.
pub(crate) fn medir(mpv: &'static Mpv, si: bool, contar: fn(&Suceso)) {
    let suyo = TURNO.fetch_add(1, Ordering::AcqRel) + 1;
    if !si {
        return;
    }
    std::thread::spawn(move || {
        while TURNO.load(Ordering::Acquire) == suyo {
            contar(&Suceso::Medidas(Box::new(leer(|que| mpv.leer(que)))));
            std::thread::sleep(CADA);
        }
    });
}

/// `de` da una propiedad de mpv escrita; las que tienen partes, en JSON.
fn leer(de: impl Fn(&str) -> Option<String>) -> Medidas {
    let texto = |que: &str| de(que).filter(|t| !t.trim().is_empty() && t != "no");
    let numero = |que: &str| de(que)?.parse::<f64>().ok().filter(|n| n.is_finite());
    let partes = |que: &str| {
        de(que)
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or_default()
    };
    let (imagen, sonido) = (partes("video-params"), partes("audio-params"));
    let entero = |v: &Value, que: &str| v.get(que)?.as_u64()?.try_into().ok();
    let palabra = |v: &Value, que: &str| Some(v.get(que)?.as_str()?.to_owned());
    let puntos = palabra(&imagen, "hw-pixelformat").or_else(|| palabra(&imagen, "pixelformat"));
    Medidas {
        envase: texto("file-format"),
        imagen: entero(&imagen, "w")
            .zip(entero(&imagen, "h"))
            .map(|(ancho, alto)| [ancho, alto]),
        codec: texto("video-format"),
        por_el_chip: texto("hwdec-current").is_some(),
        bits: puntos.as_deref().and_then(bits),
        luz: palabra(&imagen, "gamma"),
        color: palabra(&imagen, "primaries"),
        fotogramas: numero("container-fps"),
        perdidos: (numero("frame-drop-count").unwrap_or_default()
            + numero("decoder-frame-drop-count").unwrap_or_default()) as u64,
        sin_rayas: de("deinterlace-active").as_deref() == Some("yes"),
        caudal_imagen: numero("video-bitrate"),
        sonido: texto("audio-codec-name"),
        muestreo: entero(&sonido, "samplerate"),
        canales: entero(&sonido, "channel-count"),
        caudal_sonido: numero("audio-bitrate"),
        por_delante: numero("demuxer-cache-duration"),
    }
}

/// Bits por color, por cómo se llama el formato: «p010», «yuv420p10».
fn bits(formato: &str) -> Option<u32> {
    if ["p010", "p210", "p410"].contains(&formato) || formato.contains("p10") {
        Some(10)
    } else if formato.starts_with("p016") || formato.contains("p16") {
        Some(16)
    } else if formato.starts_with("p012") || formato.contains("p12") {
        Some(12)
    } else {
        (formato.starts_with("nv12") || formato.starts_with("yuv") || formato.starts_with("rgb"))
            .then_some(8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_lo_que_haya_y_lo_que_falta_no_se_inventa() {
        let m = leer(|que| {
            Some(
                match que {
                    "video-params" => {
                        r#"{"w":3840,"h":2160,"gamma":"pq","primaries":"bt.2020","pixelformat":"videotoolbox","hw-pixelformat":"p010"}"#
                    }
                    "video-format" => "hevc",
                    "hwdec-current" => "videotoolbox",
                    "container-fps" => "23.976024",
                    "frame-drop-count" => "2",
                    "deinterlace-active" => "no",
                    "video-bitrate" => "nan",
                    _ => return None,
                }
                .to_owned(),
            )
        });
        assert_eq!(m.imagen, Some([3840, 2160]));
        assert_eq!((m.bits, m.por_el_chip, m.perdidos), (Some(10), true, 2));
        assert_eq!(m.luz.as_deref(), Some("pq"));
        assert_eq!(
            (m.caudal_imagen, m.sonido, m.sin_rayas),
            (None, None, false)
        );
        assert_eq!(leer(|_| None), Medidas::default());
    }
}

//! Los datos técnicos de lo que se ve, sobre la imagen, mientras se quieran mirar.

use undaload_reproductor::{Medidas, Orden};

use super::Viendo;
use crate::formato;
use crate::state::State;

/// Los enseña, o los quita.
pub fn alternar(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let si = v.medidas.is_none();
    v.medidas = si.then(Box::default);
    v.ordenar(Orden::Medir(si));
}

/// Han llegado los de este segundo.
pub(super) fn recibir(v: &mut Viendo, medidas: Box<Medidas>) {
    if v.medidas.is_some() {
        v.medidas = Some(medidas);
    }
}

/// Un caudal con palabras: «6,2 Mb/s», «192 kb/s».
pub fn caudal(bits: f64) -> String {
    if bits >= 1_000_000.0 {
        format!("{} Mb/s", formato::decimal(bits / 1_000_000.0))
    } else {
        format!("{:.0} kb/s", bits / 1_000.0)
    }
}

/// Cómo se llama una codificación fuera de los programas.
pub fn codec(nombre: &str) -> String {
    match nombre {
        "h264" => "H.264",
        "hevc" => "HEVC (H.265)",
        "vvc" => "VVC (H.266)",
        "av1" => "AV1",
        "vp9" => "VP9",
        "vp8" => "VP8",
        "mpeg2video" => "MPEG-2",
        "mpeg1video" => "MPEG-1",
        "mpeg4" => "MPEG-4",
        "msmpeg4v3" | "msmpeg4v2" => t!("DivX antiguo"),
        "vc1" | "wmv3" | "wmv2" | "wmv1" => t!("Windows Media"),
        "prores" => "ProRes",
        "mjpeg" => t!("Motion JPEG"),
        "aac" => "AAC",
        "ac3" => t!("Dolby Digital"),
        "eac3" => t!("Dolby Digital Plus"),
        "truehd" => t!("Dolby TrueHD"),
        "dts" => "DTS",
        "flac" => "FLAC",
        "alac" => t!("Apple Lossless"),
        "opus" => t!("Opus"),
        "vorbis" => t!("Vorbis"),
        "mp3" | "mp3float" => "MP3",
        "mp2" => "MP2",
        otro if otro.starts_with("pcm") => t!("PCM, sin comprimir"),
        otro => return otro.to_uppercase(),
    }
    .to_owned()
}

/// Canales con palabras.
pub fn canales(cuantos: u32) -> String {
    match cuantos {
        1 => "mono".to_owned(),
        2 => t!("estéreo").to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        n => tf!("{n} canales"),
    }
}

/// La luz, dicha como en la caja de una tele. Sin nada si es la de siempre.
pub fn luz(curva: &str) -> Option<&'static str> {
    match curva {
        "pq" | "smpte2084" => Some("HDR10"),
        "hlg" | "arib-std-b67" => Some(t!("HDR (HLG)")),
        _ => None,
    }
}

/// «23,976», «25»: imágenes por segundo.
pub fn por_segundo(fps: f64) -> String {
    let cifras = format!("{fps:.3}");
    let cifras = cifras.trim_end_matches('0').trim_end_matches('.');
    tf!(
        "{} imágenes por segundo",
        undaload_idioma::con_su_coma(cifras)
    )
}

/// Cada dato con su nombre, en el orden en que se enseña. Lo que no se sabe no sale.
pub fn renglones(m: &Medidas) -> Vec<(&'static str, String)> {
    let mut lista = Vec::new();
    let mut hay = |que: &'static str, partes: Vec<Option<String>>| {
        let partes: Vec<String> = partes.into_iter().flatten().collect();
        if !partes.is_empty() {
            lista.push((que, partes.join(" · ")));
        }
    };
    hay(
        t!("Imagen"),
        vec![
            m.imagen.map(|[ancho, alto]| format!("{ancho} × {alto}")),
            m.codec.as_deref().map(codec),
            m.luz.as_deref().and_then(luz).map(str::to_owned),
            m.bits.filter(|b| *b > 8).map(|b| tf!("{b} bits")),
        ],
    );
    hay(
        t!("Ritmo"),
        vec![m.fotogramas.map(por_segundo), m.caudal_imagen.map(caudal)],
    );
    hay(
        t!("La abre"),
        vec![m.codec.is_some().then(|| {
            if m.por_el_chip {
                t!("el chip de vídeo")
            } else {
                t!("el procesador")
            }
            .to_owned()
        })],
    );
    hay(
        t!("Imágenes perdidas"),
        vec![m.codec.is_some().then(|| m.perdidos.to_string())],
    );
    hay(
        t!("Entrelazado"),
        vec![m.sin_rayas.then(|| t!("quitando las rayas").to_owned())],
    );
    hay(
        t!("Sonido"),
        vec![
            m.sonido.as_deref().map(codec),
            m.canales.map(canales),
            m.muestreo
                .map(|h| format!("{} kHz", formato::decimal(f64::from(h) / 1_000.0))),
            m.caudal_sonido.map(caudal),
        ],
    );
    hay(
        t!("Leído por delante"),
        vec![
            m.por_delante
                .map(|s| format!("{} s", formato::decimal(s.max(0.0)))),
        ],
    );
    hay(
        t!("Archivo"),
        vec![m.envase.as_deref().map(str::to_uppercase)],
    );
    lista
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_dicen_con_palabras_y_sin_huecos() {
        let m = Medidas {
            imagen: Some([3840, 2160]),
            codec: Some("hevc".into()),
            luz: Some("pq".into()),
            bits: Some(10),
            por_el_chip: true,
            fotogramas: Some(24_000.0 / 1_001.0),
            caudal_imagen: Some(18_250_000.0),
            sonido: Some("eac3".into()),
            canales: Some(6),
            muestreo: Some(48_000),
            ..Medidas::default()
        };
        let dichos = renglones(&m);
        let de = |que: &str| {
            let suyo = dichos.iter().find(|(q, _)| *q == que);
            suyo.map(|(_, valor)| valor.as_str())
        };
        assert_eq!(
            de("Imagen"),
            Some("3840 × 2160 · HEVC (H.265) · HDR10 · 10 bits")
        );
        assert!(de("Ritmo").is_some_and(|r| r.starts_with("23,976 imágenes por segundo · 18,")));
        assert!(de("Sonido").is_some_and(|r| r.starts_with("Dolby Digital Plus · 5.1 · 48")));
        assert_eq!(de("Entrelazado"), None);
        assert!(renglones(&Medidas::default()).is_empty());
        assert_eq!(caudal(191_600.0), "192 kb/s");
    }
}

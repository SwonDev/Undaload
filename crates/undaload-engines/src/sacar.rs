//! Sacar algo de un vídeo o de un sonido a un archivo nuevo, a su lado: solo el sonido, solo un trozo, o el
//! mismo sin las pistas que no se quieren. El original no se toca.

use std::path::Path;

use crate::Result;
use crate::componentes::{Componente, EstadoComponente, GestorComponentes};
use crate::convertir::{Convertido, Entrada, Trabajo, correr};
use crate::dentro;
use crate::fallos::{Sirve, con_arreglo};
use crate::ordenar::extension;
use crate::para_tele::Subtitulos;
use crate::salud::{self, CausaFallo, ESPACIO_MINIMO_BYTES};
use crate::sin_hdr;
use crate::tecnica::{self, Imagen, Luz, Tecnica};

/// Un trozo más corto que esto no se oye ni se ve.
const MINIMO: f64 = 0.1;

/// Cómo se guarda el sonido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sonido {
    /// El que abre cualquier cosa.
    Mp3,
    /// Ocupa menos y suena igual de bien.
    Aac,
    /// Sin perder nada.
    Flac,
}

impl Sonido {
    /// Todos, en el orden en que se ofrecen.
    pub const TODOS: [Self; 3] = [Self::Mp3, Self::Aac, Self::Flac];

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::Aac => "AAC",
            Self::Flac => "FLAC",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Aac => "m4a",
            Self::Flac => "flac",
        }
    }

    fn argumentos(self) -> &'static [&'static str] {
        match self {
            Self::Mp3 => &[
                "-c:a",
                "libmp3lame",
                "-b:a",
                "320k",
                "-id3v2_version",
                "3",
                "-f",
                "mp3",
            ],
            Self::Aac => &[
                "-c:a",
                "aac_at",
                "-b:a",
                "256k",
                "-movflags",
                "+faststart",
                "-f",
                "ipod",
            ],
            Self::Flac => &["-c:a", "flac", "-f", "flac"],
        }
    }
}

/// A qué se pasa un vídeo entero, o un trozo suyo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    /// La misma imagen en menos sitio.
    Hevc,
    /// Lo que piden los programas de montaje. Ocupa mucho.
    ProRes,
    /// Un momento, sin sonido y en bucle.
    Gif,
}

/// Lo que dura un GIF, como mucho, en segundos. Uno más largo pesa más que el vídeo, y el conversor lo guarda entero en
/// la memoria para elegirle los colores.
const DE_GIF: f64 = 30.0;

impl Formato {
    /// Todos, en el orden en que se ofrecen.
    pub const TODOS: [Self; 3] = [Self::Hevc, Self::ProRes, Self::Gif];

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Hevc => "HEVC",
            Self::ProRes => "ProRes",
            Self::Gif => "GIF",
        }
    }

    /// Los bits por segundo de una imagen así, si se sabe que son muchos.
    fn ritmo(self, i: &Imagen) -> f64 {
        /// Bits por punto del ProRes 422, el mismo con cualquier imagen.
        const POR_PUNTO: f64 = 2.4;
        let puntos = f64::from(i.ancho) * f64::from(i.alto) * i.fotogramas.unwrap_or(30.0);
        match self {
            Self::ProRes => puntos * POR_PUNTO,
            Self::Hevc => puntos * 0.15,
            Self::Gif => 0.0,
        }
    }
}

/// Qué se saca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Que {
    /// Solo el sonido de una pista, contando desde cero entre las de sonido.
    Sonido(Sonido, usize),
    /// El vídeo, con todas sus pistas de sonido.
    Video,
    /// El vídeo, en otro formato.
    En(Formato),
    /// Tal cual, con solo ese sonido y, si se quiere, esos subtítulos. No se vuelve a codificar nada.
    Solo {
        /// Cuál de sus sonidos, desde cero.
        sonido: usize,
        /// Cuál de sus subtítulos, desde cero.
        textos: Option<usize>,
    },
}

/// Lo que se pide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pedido {
    /// Qué.
    pub que: Que,
    /// De qué segundo a cuál; sin nada, entero.
    pub trozo: Option<(f64, f64)>,
}

/// Lo hace y dice dónde ha quedado y qué no ha cabido. `avance` recibe de 0 a 1. Si se suelta a medias, no queda nada.
///
/// # Errors
/// Si no se puede leer, no trae lo que se pide o el conversor no puede con él.
pub async fn sacar(
    ruta: &Path,
    donde: &Path,
    pedido: Pedido,
    componentes: Option<&GestorComponentes>,
    avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<Convertido> {
    let componentes = componentes.ok_or("falta el conversor")?;
    let ffmpeg = componentes.asegurar_conversor(avisar).await?;
    let tecnica = tecnica::mirar(ruta, componentes).await?;
    let (nombre, argumentos) = preparar(ruta, &tecnica, pedido)?;
    cabe(&tecnica, pedido, donde)?;
    let trabajo = Trabajo::nuevo(donde)?;
    let hecho = trabajo.0.join(&nombre);
    let suelto = ruta.to_owned();
    let archivo = tokio::task::spawn_blocking(move || dentro::abrir_suelto(&suelto)).await??;
    let dura = pedido
        .trozo
        .map(|(desde, hasta)| hasta - desde)
        .or(tecnica.segundos);
    let entrada = pedido
        .trozo
        .map_or(Entrada::Entera, |(desde, _)| Entrada::Desde(desde));
    correr(
        &ffmpeg,
        archivo,
        por_adaptar(&tecnica, pedido.que),
        entrada,
        &argumentos,
        dura,
        &trabajo.0,
        &hecho,
        avance,
    )
    .await?;
    Ok(Convertido {
        ruta: crate::biblioteca::mover_a_libre(&hecho, donde, &nombre)?,
        videos: 1,
        sin_subtitulos: match pedido.que {
            Que::Video | Que::En(Formato::Hevc | Formato::ProRes) => {
                tecnica.textos.len() - de_texto(&tecnica).count()
            }
            Que::Sonido(..) | Que::Solo { .. } | Que::En(Formato::Gif) => 0,
        },
    })
}

/// Cuáles de sus subtítulos son de texto, contando desde cero. Los que son dibujos, como los de un disco, no caben en un
/// MP4.
fn de_texto(t: &Tecnica) -> impl Iterator<Item = usize> {
    let suyos = t.textos.iter().enumerate();
    suyos
        .filter(|(_, x)| Subtitulos::enviables(&x.codec))
        .map(|(i, _)| i)
}

/// ¿Hay sitio? Solo de lo que puede ocupar mucho más que el original.
fn cabe(t: &Tecnica, p: Pedido, donde: &Path) -> Result<()> {
    let (Que::En(como), Some(i)) = (p.que, &t.imagen) else {
        return Ok(());
    };
    let dura = p.trozo.map(|(desde, hasta)| hasta - desde).or(t.segundos);
    let ocupa = (como.ritmo(i) * dura.unwrap_or_default() / 8.0) as u64;
    let hace_falta = ocupa.saturating_add(ESPACIO_MINIMO_BYTES);
    match salud::espacio_libre_bytes(donde) {
        Some(libre) if libre < hace_falta => Err(CausaFallo::DiscoLleno
            .mensaje_puntual(Some(hace_falta))
            .into()),
        _ => Ok(()),
    }
}

/// La luz que hay que quitarle. Al recodificar solo la pierde un Dolby Vision puro, que deja de decir que lo es; en un GIF
/// no cabe ninguna.
fn por_adaptar(t: &Tecnica, que: Que) -> Option<Luz> {
    let luz = t.imagen.as_ref()?.luz;
    let quitar = match que {
        Que::Video | Que::En(Formato::Hevc | Formato::ProRes) => luz == Luz::DolbySola,
        Que::En(Formato::Gif) => sin_hdr::hace_falta(luz),
        Que::Sonido(..) | Que::Solo { .. } => false,
    };
    quitar.then_some(luz)
}

/// Un vídeo entero en otro formato: qué extensión lleva y qué se le dice al conversor.
fn en_otro_formato(
    t: &Tecnica,
    como: Formato,
    dura: Option<f64>,
) -> Result<(&'static str, Vec<String>)> {
    let i = t.imagen.as_ref().ok_or("no trae imagen")?;
    let luz = por_adaptar(t, Que::En(como));
    let mut a: Vec<String> = Vec::new();
    let mut poner = |partes: &[&str]| a.extend(partes.iter().map(|&t| t.to_owned()));
    if como == Formato::Gif {
        if dura.is_none_or(|d| d > DE_GIF) {
            return Err(con_arreglo(
                Sirve::AMano,
                "un GIF es de 30 segundos como mucho: marca ese trozo en el reproductor y guárdalo desde ahí",
            ));
        }
        // Nunca más grande que el original. Con pocos colores, unos puntos bien puestos disimulan los escalones.
        let (ancho, alto) = ("'min(640,iw)'", "-2");
        let chico = format!("fps=15,scale={ancho}:{alto}:flags=lanczos");
        let luz = luz.and_then(|l| sin_hdr::pasos(l, None));
        let antes = luz.map_or(chico.clone(), |l| format!("{l},{chico}"));
        poner(&["-map", "0:V:0", "-an", "-sn", "-dn", "-vf"]);
        poner(&[&format!(
            "{antes},split[a][b];[a]palettegen=stats_mode=diff[p];\
             [b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle"
        )]);
        poner(&["-loop", "0", "-f", "gif"]);
        return Ok(("gif", a));
    }
    poner(&["-map", "0:V:0", "-map", "0:a?"]);
    let textos: Vec<String> = de_texto(t).map(|i| format!("0:s:{i}")).collect();
    for cual in &textos {
        poner(&["-map", cual]);
    }
    let pasos = luz.and_then(|l| sin_hdr::pasos(l, None));
    if let Some(pasos) = &pasos {
        poner(&["-vf", pasos]);
    }
    let bits = if pasos.is_some() { 8 } else { i.bits };
    if como == Formato::ProRes {
        poner(&[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "standard",
            "-vendor",
            "apl0",
        ]);
        poner(&["-pix_fmt", "yuv422p10le"]);
        // En un montaje el sonido va sin comprimir.
        poner(&["-c:a", if bits > 8 { "pcm_s24le" } else { "pcm_s16le" }]);
    } else {
        if i.codec == "hevc" && pasos.is_none() {
            return Err(con_arreglo(
                Sirve::AMano,
                "ese vídeo ya es HEVC: pasarlo otra vez solo le quitaría calidad",
            ));
        }
        poner(&["-c:v", "hevc_videotoolbox"]);
        poner(&calidad("60", i));
        if bits > 8 {
            poner(&["-profile:v", "main10", "-pix_fmt", "p010le"]);
        } else {
            poner(&["-pix_fmt", "nv12"]);
        }
        // Con la otra etiqueta, los aparatos de Apple no lo abren.
        poner(&["-tag:v", "hvc1"]);
        for (n, s) in t.sonidos.iter().enumerate() {
            let codec = format!("-c:a:{n}");
            if ["aac", "ac3", "eac3", "alac"].contains(&&*s.codec) {
                poner(&[&codec, "copy"]);
            } else {
                poner(&[&codec, "aac_at", &format!("-b:a:{n}"), "256k"]);
            }
        }
    }
    if !textos.is_empty() {
        poner(&["-c:s", "mov_text"]);
    }
    poner(&["-dn", "-map_chapters", "0", "-movflags", "+faststart", "-f"]);
    Ok(if como == Formato::ProRes {
        poner(&["mov"]);
        ("mov", a)
    } else {
        poner(&["mp4"]);
        ("mp4", a)
    })
}

/// Cómo de bien queda la imagen. En un Mac con Intel el codificador no entiende de calidad, solo de bits por segundo.
fn calidad(buena: &'static str, i: &Imagen) -> [&'static str; 2] {
    match i.alto {
        _ if cfg!(target_arch = "aarch64") => ["-q:v", buena],
        0..=720 => ["-b:v", "5M"],
        721..=1080 => ["-b:v", "10M"],
        _ => ["-b:v", "30M"],
    }
}

/// Con qué se vuelve a codificar esa imagen. `pasos` son los que le quitan una luz que se perdería.
pub(crate) fn imagen_de_nuevo(i: &Imagen, pasos: Option<&str>) -> Vec<String> {
    let mut a: Vec<&str> = pasos.map_or(Vec::new(), |p| vec!["-vf", p]);
    // Con más de ocho bits, o si ya lo era, se queda en HEVC: en H.264 perdería el HDR.
    if pasos.is_none() && (i.bits > 8 || i.codec == "hevc") {
        a.extend(["-c:v", "hevc_videotoolbox"]);
        a.extend(calidad("68", i));
        if i.bits > 8 {
            a.extend(["-profile:v", "main10", "-pix_fmt", "p010le"]);
        }
    } else {
        a.extend(["-c:v", "h264_videotoolbox", "-pix_fmt", "yuv420p"]);
        a.extend(calidad("68", i));
    }
    a.into_iter().map(str::to_owned).collect()
}

/// «1.05.30»: en un nombre de archivo del Mac no caben los dos puntos.
fn reloj(segundos: f64) -> String {
    let s = segundos as u64;
    let (h, m, s) = (s / 3_600, s % 3_600 / 60, s % 60);
    if h > 0 {
        format!("{h}.{m:02}.{s:02}")
    } else {
        format!("{m}.{s:02}")
    }
}

/// Cómo se llamará y qué se le dice al conversor.
fn preparar(ruta: &Path, t: &Tecnica, p: Pedido) -> Result<(String, Vec<String>)> {
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let mut a: Vec<String> = Vec::new();
    let mut poner = |partes: &[&str]| a.extend(partes.iter().map(|&t| t.to_owned()));
    let mut detras = String::new();
    if let Some((desde, hasta)) = p.trozo {
        let vale =
            desde.is_finite() && hasta.is_finite() && desde >= 0.0 && hasta - desde >= MINIMO;
        if !vale {
            return Err("ese trozo no es ninguno".into());
        }
        poner(&["-t", &format!("{:.3}", hasta - desde)]);
        detras = tf!(" ({} a {})", reloj(desde), reloj(hasta));
    }
    let hay = |cual: usize| {
        if cual < t.sonidos.len() {
            Ok(())
        } else {
            Err("no trae ese sonido")
        }
    };
    let extension = match p.que {
        Que::Sonido(como, cual) => {
            hay(cual)?;
            poner(&["-map", &format!("0:a:{cual}")]);
            if t.imagen.is_none() && p.trozo.is_none() {
                // La carátula de un disco va con él.
                poner(&[
                    "-map",
                    "0:v?",
                    "-c:v",
                    "copy",
                    "-disposition:v",
                    "attached_pic",
                ]);
            } else {
                poner(&["-vn"]);
            }
            poner(&["-sn", "-dn", "-map_metadata", "0"]);
            poner(como.argumentos());
            como.extension()
        }
        Que::Video => {
            let i = t.imagen.as_ref().ok_or("no trae imagen")?;
            poner(&["-map", "0:V:0", "-map", "0:a?"]);
            // Uno que no quepa no deja fuera a los demás.
            let textos: Vec<String> = de_texto(t).map(|i| format!("0:s:{i}")).collect();
            for cual in &textos {
                poner(&["-map", cual]);
            }
            let pasos = por_adaptar(t, p.que).and_then(|luz| sin_hdr::pasos(luz, None));
            let imagen = imagen_de_nuevo(i, pasos.as_deref());
            if imagen.iter().any(|x| x == "hevc_videotoolbox") {
                poner(&["-tag:v", "hvc1"]);
            }
            poner(&imagen.iter().map(String::as_str).collect::<Vec<_>>());
            poner(&["-c:a", "aac_at", "-b:a", "256k"]);
            if !textos.is_empty() {
                poner(&["-c:s", "mov_text"]);
            }
            poner(&[
                "-dn",
                "-map_chapters",
                "-1",
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
            ]);
            "mp4"
        }
        Que::En(como) => {
            let dura = p.trozo.map(|(desde, hasta)| hasta - desde).or(t.segundos);
            let (extension, suyos) = en_otro_formato(t, como, dura)?;
            // El trozo ya dice que es otro. Entero, «Silo.mp4» no puede pisar ni confundirse con el original.
            if p.trozo.is_none() && como != Formato::Gif {
                detras = format!(" ({})", como.nombre());
            }
            poner(&suyos.iter().map(String::as_str).collect::<Vec<_>>());
            extension
        }
        Que::Solo { sonido, textos } => {
            hay(sonido)?;
            poner(&["-map", "0:V?", "-map", &format!("0:a:{sonido}")]);
            if let Some(cual) = textos {
                if cual >= t.textos.len() {
                    return Err("no trae esos subtítulos".into());
                }
                poner(&["-map", &format!("0:s:{cual}")]);
            }
            poner(&["-c", "copy", "-map_chapters", "0"]);
            let idioma = t.sonidos[sonido].idioma.as_deref().unwrap_or("un sonido");
            detras.push_str(&format!(" ({idioma})"));
            if matches!(extension(ruta).as_str(), "mp4" | "m4v" | "mov") {
                poner(&["-movflags", "+faststart", "-f", "mp4"]);
                "mp4"
            } else {
                poner(&["-f", "matroska"]);
                "mkv"
            }
        }
    };
    Ok((format!("{base}{detras}.{extension}"), a))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::tecnica::{Imagen, Sonido as Pista, Texto};

    fn pelicula() -> Tecnica {
        Tecnica {
            segundos: Some(90.0),
            imagen: Some(Imagen {
                codec: "h264".into(),
                ancho: 640,
                alto: 360,
                bits: 8,
                ..Imagen::default()
            }),
            sonidos: ["spa", "eng"]
                .map(|i| Pista {
                    codec: "aac".into(),
                    idioma: Some(i.into()),
                    canales: 2,
                    ..Pista::default()
                })
                .to_vec(),
            textos: vec![Texto {
                codec: "subrip".into(),
                idioma: None,
            }],
            ..Tecnica::default()
        }
    }

    fn de(que: Que, trozo: Option<(f64, f64)>) -> Result<(String, String)> {
        let (nombre, a) = preparar(
            Path::new("/v/Silo S01E01.mkv"),
            &pelicula(),
            Pedido { que, trozo },
        )?;
        Ok((nombre, a.join(" ")))
    }

    #[test]
    fn un_trozo_en_hdr_sigue_siendolo_salvo_que_sea_dolby_vision_puro() {
        let con = |luz| {
            let mut t = pelicula();
            let i = t.imagen.as_mut().expect("imagen");
            (i.codec, i.bits, i.luz) = ("hevc".into(), 10, luz);
            let pedido = Pedido {
                que: Que::Video,
                trozo: Some((1.0, 5.0)),
            };
            let (_, a) = preparar(Path::new("/v/a.mkv"), &t, pedido).expect("vale");
            (a.join(" "), por_adaptar(&t, Que::Video))
        };
        let (a, luz) = con(Luz::DolbyVision);
        assert!(
            a.contains("hevc_videotoolbox") && !a.contains("-vf") && luz.is_none(),
            "{a}"
        );
        let (a, luz) = con(Luz::DolbySola);
        assert!(
            a.contains("h264_videotoolbox") && a.contains(sin_hdr::TABLA),
            "{a}"
        );
        assert_eq!(luz, Some(Luz::DolbySola));
    }

    #[test]
    fn cada_cosa_tiene_su_nombre_y_solo_lleva_lo_pedido() {
        let (nombre, a) = de(Que::Sonido(Sonido::Mp3, 1), None).expect("sonido");
        assert_eq!(nombre, "Silo S01E01.mp3");
        assert!(a.contains("-map 0:a:1") && a.contains("-vn") && a.contains("libmp3lame"));

        let (nombre, a) = de(Que::Video, Some((65.0, 80.5))).expect("trozo");
        assert_eq!(nombre, "Silo S01E01 (1.05 a 1.20).mp4");
        assert!(a.starts_with("-t 15.500") && a.contains("h264_videotoolbox"));

        let (nombre, a) = de(
            Que::Solo {
                sonido: 0,
                textos: Some(0),
            },
            None,
        )
        .expect("solo");
        assert_eq!(nombre, "Silo S01E01 (spa).mkv");
        assert!(a.contains("-map 0:s:0") && a.contains("-c copy") && !a.contains("0:a:1"));
    }

    #[test]
    fn a_otro_formato_va_con_todo_lo_que_cabe() {
        let (nombre, a) = de(Que::En(Formato::Hevc), None).expect("HEVC");
        assert_eq!(nombre, "Silo S01E01 (HEVC).mp4");
        for lleva in [
            "hevc_videotoolbox",
            "-tag:v hvc1",
            "-c:a:1 copy",
            "-map 0:s:0",
        ] {
            assert!(a.contains(lleva), "{lleva}: {a}");
        }
        let (nombre, a) = de(Que::En(Formato::ProRes), None).expect("ProRes");
        assert_eq!(nombre, "Silo S01E01 (ProRes).mov");
        assert!(a.contains("prores_ks") && a.contains("yuv422p10le") && a.contains("pcm_s16le"));

        let mut t = pelicula();
        t.imagen.as_mut().expect("imagen").codec = "hevc".into();
        let entero = |que| Pedido { que, trozo: None };
        let otra_vez = preparar(Path::new("/v/a.mkv"), &t, entero(Que::En(Formato::Hevc)));
        assert!(otra_vez.is_err_and(|e| e.to_string().contains("ya es HEVC")));
    }

    #[test]
    fn un_gif_es_de_un_momento() {
        assert!(de(Que::En(Formato::Gif), None).is_err(), "dura 90 segundos");
        assert!(de(Que::En(Formato::Gif), Some((0.0, 31.0))).is_err());
        let (nombre, a) = de(Que::En(Formato::Gif), Some((5.0, 9.0))).expect("GIF");
        assert_eq!(nombre, "Silo S01E01 (0.05 a 0.09).gif");
        assert!(a.starts_with("-t 4.000") && a.contains("paletteuse") && !a.contains("0:a"));
        // En un GIF no cabe el HDR: se le quita antes de elegir los colores.
        let mut t = pelicula();
        t.imagen.as_mut().expect("imagen").luz = Luz::Hdr10;
        assert_eq!(por_adaptar(&t, Que::En(Formato::Gif)), Some(Luz::Hdr10));
        assert_eq!(por_adaptar(&t, Que::En(Formato::Hevc)), None);
    }

    /// Una película en ProRes son cientos de gigas: se dice antes de empezar, no al llenar el disco.
    #[test]
    fn si_no_cabe_se_dice_antes() {
        let mut t = pelicula();
        t.segundos = Some(1e9);
        let pedido = |que| Pedido { que, trozo: None };
        let aqui = std::env::temp_dir();
        assert!(cabe(&t, pedido(Que::En(Formato::ProRes)), &aqui).is_err());
        assert!(cabe(&t, pedido(Que::Video), &aqui).is_ok());
    }

    /// Los que son dibujos no caben, pero los de texto que van con ellos sí.
    #[test]
    fn un_trozo_se_lleva_los_subtitulos_que_caben() {
        let mut t = pelicula();
        let suyo = |codec: &str| Texto {
            codec: codec.into(),
            idioma: None,
        };
        t.textos = ["hdmv_pgs_subtitle", "subrip", "dvd_subtitle", "ass"]
            .map(suyo)
            .to_vec();
        let pedido = Pedido {
            que: Que::Video,
            trozo: Some((1.0, 9.0)),
        };
        let (_, a) = preparar(Path::new("/v/Uno.mkv"), &t, pedido).expect("trozo");
        let a = a.join(" ");
        assert!(
            a.contains("-map 0:s:1 -map 0:s:3 ") && a.contains("-c:s mov_text"),
            "{a}"
        );
        assert!(!a.contains("0:s:0") && !a.contains("0:s:2"), "{a}");
        assert_eq!(de_texto(&t).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn lo_que_no_hay_no_se_inventa() {
        assert!(de(Que::Sonido(Sonido::Flac, 2), None).is_err());
        assert!(de(Que::Video, Some((9.0, 9.0))).is_err());
        assert!(de(Que::Video, Some((f64::NAN, 9.0))).is_err());
        let solo = Que::Solo {
            sonido: 0,
            textos: Some(4),
        };
        assert!(de(solo, None).is_err());
    }

    /// `UNDALOAD_FFMPEG_DATOS=carpeta UNDALOAD_MUESTRAS=/tmp/m cargo test -p undaload-engines saca_de_verdad -- --ignored`
    #[tokio::test]
    #[ignore = "necesita el conversor instalado en UNDALOAD_FFMPEG_DATOS y las muestras de scripts/muestras-de-video.sh"]
    async fn saca_de_verdad() {
        let datos = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG_DATOS").expect("datos"));
        let muestras = PathBuf::from(std::env::var_os("UNDALOAD_MUESTRAS").expect("muestras"));
        let g = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
        let carpeta = std::env::temp_dir().join(format!("undaload-sacar-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let suyo = carpeta.join("caps.mkv");
        std::fs::copy(muestras.join("caps.mkv"), &suyo).expect("copia");
        let hacer = async |que, trozo| {
            let ruta = sacar(
                &suyo,
                suyo.parent().unwrap(),
                Pedido { que, trozo },
                Some(&g),
                &|_, _| {},
                &|_| {},
            )
            .await
            .expect("sale")
            .ruta;
            let t = tecnica::mirar(&ruta, &g).await.expect("se lee");
            (ruta, t)
        };
        for como in Sonido::TODOS {
            let (ruta, t) = hacer(Que::Sonido(como, 0), None).await;
            assert_eq!(extension(&ruta), como.extension());
            assert!(t.imagen.is_none() && t.sonidos.len() == 1);
            assert!(
                t.segundos.is_some_and(|d| (89.0..91.0).contains(&d)),
                "{t:?}"
            );
        }
        let (_, t) = hacer(Que::Video, Some((20.2, 25.4))).await;
        // El último subtítulo puede acabar un poco después que la imagen.
        assert!(t.segundos.is_some_and(|d| (5.0..7.2).contains(&d)), "{t:?}");
        assert!(t.imagen.is_some_and(|i| i.codec == "h264"));
        assert_eq!(t.textos.len(), 2);
        let solo = Que::Solo {
            sonido: 0,
            textos: Some(1),
        };
        let (_, t) = hacer(solo, None).await;
        assert_eq!((t.sonidos.len(), t.textos.len(), t.capitulos), (1, 1, 3));
        // Ni restos ni nada encima del original.
        let quedan = std::fs::read_dir(&carpeta).expect("carpeta").count();
        assert_eq!(quedan, 6);
        let _ = std::fs::remove_dir_all(carpeta);
    }
}

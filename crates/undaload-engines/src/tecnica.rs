//! La ficha técnica de un vídeo o de un sonido: con qué está hecho, sin reproducirlo.
//!
//! La dice el conversor, encerrado y con el archivo ya abierto. Lo que imprime lleva también títulos que
//! escribió quien hizo el archivo: solo se leen los campos que tienen forma fija, y acotados.

use std::fs::File;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use crate::Result;
use crate::componentes::GestorComponentes;
use crate::convertir::{A_PESAR_DE_TODO, encerrado};
use crate::dentro;

/// Un archivo dañado puede tener al conversor buscando un buen rato.
const PLAZO: Duration = Duration::from_secs(20);
/// Más pistas que estas no se enumeran.
const MAX_PISTAS: usize = 64;

/// La imagen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imagen {
    /// Con qué está codificada, como lo llama ffmpeg.
    pub codec: String,
    pub ancho: u32,
    pub alto: u32,
    /// Imágenes por segundo.
    pub fotogramas: Option<f64>,
    /// Bits por color.
    pub bits: u32,
    pub luz: Luz,
    /// Viene a rayas, como la tele de antes.
    pub entrelazada: bool,
}

/// El margen de luz que trae.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Luz {
    /// La de siempre.
    #[default]
    Normal,
    Hdr10,
    Hlg,
    /// Con otra imagen debajo, para quien no lo entienda.
    DolbyVision,
    /// Sin ella: quien no lo entienda lo ve verde y morado.
    DolbySola,
}

impl Luz {
    /// La de una pista, por lo que dice de ella el conversor: «hevc (Main 10), yuv420p10le(tv, bt2020nc/bt2020/smpte2084)».
    pub(crate) fn de_la_pista(detalle: &str) -> Self {
        let partes = trozos(detalle);
        let puntos = partes.get(1).copied().unwrap_or_default();
        if puntos.contains("smpte2084") {
            Self::Hdr10
        } else if puntos.contains("arib-std-b67") {
            Self::Hlg
        } else {
            Self::Normal
        }
    }

    /// Lo que dice la línea de Dolby Vision que va detrás de una pista, si es esa línea.
    pub(crate) fn de_dolby(linea: &str) -> Option<Dolby> {
        let resto = linea
            .trim_start()
            .strip_prefix("DOVI configuration record: ")?;
        let numero = |que: &str| {
            let (_, valor) = resto.split_once(que)?;
            valor.split(',').next()?.trim().parse::<u8>().ok()
        };
        let debajo = numero("compatibility id: ");
        let sola = match numero(" profile: ") {
            Some(5) => true,
            // En AV1 el perfil es siempre el 10.
            Some(10) => debajo == Some(0),
            _ => false,
        };
        Some(Dolby { sola, debajo })
    }
}

/// Lo que cuenta de sí un Dolby Vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dolby {
    /// No lleva otra imagen debajo.
    pub sola: bool,
    /// Cuál lleva, con el número que le da Dolby.
    debajo: Option<u8>,
}

impl Dolby {
    /// La luz con la que lo ve quien no entiende Dolby Vision. `dicha` es la que cuenta la pista.
    pub fn sin_entenderlo(self, dicha: Luz) -> Luz {
        match (dicha, self.debajo) {
            _ if self.sola => Luz::DolbySola,
            (Luz::Normal, Some(1 | 6)) => Luz::Hdr10,
            (Luz::Normal, Some(4)) => Luz::Hlg,
            _ => dicha,
        }
    }
}

/// Una pista de sonido.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sonido {
    pub codec: String,
    /// Como venga escrito, si lo dice.
    pub idioma: Option<String>,
    pub canales: u32,
    pub hercios: Option<u32>,
    /// Kilobits por segundo.
    pub caudal: Option<u32>,
    /// Lleva Dolby Atmos o DTS:X.
    pub envolvente: bool,
}

/// Unos subtítulos que van dentro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texto {
    pub codec: String,
    pub idioma: Option<String>,
}

/// Todo lo que trae.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tecnica {
    pub segundos: Option<f64>,
    /// Kilobits por segundo, entre todo.
    pub caudal: Option<u32>,
    pub imagen: Option<Imagen>,
    pub sonidos: Vec<Sonido>,
    pub textos: Vec<Texto>,
    pub capitulos: usize,
}

/// Mira cómo es un archivo por dentro. No instala nada: sin el conversor, no se sabe.
///
/// # Errors
/// Si no está el conversor, no se puede leer o no es un vídeo ni un sonido.
pub async fn mirar(ruta: &Path, componentes: &GestorComponentes) -> Result<Tecnica> {
    let conversor = componentes
        .detectar(crate::componentes::Componente::Conversor)
        .ok_or("falta el conversor")?;
    let suelto = ruta.to_owned();
    let archivo = tokio::task::spawn_blocking(move || dentro::abrir_suelto(&suelto)).await??;
    let salida = encerrado(&conversor.ruta, archivo, None)?
        .args(["-i", "fd:"])
        .stdout(Stdio::null())
        .output();
    let salida = tokio::time::timeout(PLAZO, salida).await??;
    let tecnica = leer(&String::from_utf8_lossy(&salida.stderr));
    if tecnica.imagen.is_none() && tecnica.sonidos.is_empty() {
        return Err("no es un vídeo ni un sonido".into());
    }
    Ok(tecnica)
}

/// Lo mismo con uno que está mal: busca más adentro y da también lo que ha dicho el conversor, que es de donde sale qué le
/// pasa. Sin nada que se pueda leer, viene vacía.
pub(crate) async fn mirar_a_fondo(ffmpeg: &Path, archivo: File) -> Result<(Tecnica, String)> {
    let salida = encerrado(ffmpeg, archivo, None)?
        .args(A_PESAR_DE_TODO)
        .args(["-i", "fd:"])
        .stdout(Stdio::null())
        .output();
    let salida = tokio::time::timeout(PLAZO * 3, salida).await??;
    let dicho = String::from_utf8_lossy(&salida.stderr).into_owned();
    Ok((leer(&dicho), dicho))
}

fn leer(texto: &str) -> Tecnica {
    let mut t = Tecnica::default();
    // Lo que se dice detrás de una pista, con más sangría, es de ella.
    let mut en_la_imagen = false;
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix("  Duration: ") {
            t.segundos = t.segundos.or_else(|| duracion(resto));
            t.caudal = t.caudal.or_else(|| {
                let (_, ritmo) = resto.rsplit_once("bitrate: ")?;
                ritmo.strip_suffix(" kb/s")?.trim().parse().ok()
            });
        } else if linea.starts_with("    Chapter #0:") {
            t.capitulos += 1;
        } else if en_la_imagen
            && let Some(dolby) = Luz::de_dolby(linea)
            && let Some(i) = &mut t.imagen
        {
            i.luz = if dolby.sola {
                Luz::DolbySola
            } else {
                Luz::DolbyVision
            };
        } else if let Some(resto) = linea.strip_prefix("  Stream #0:") {
            en_la_imagen = false;
            let Some((marca, que)) = resto.split_once(": ") else {
                continue;
            };
            let Some((clase, detalle)) = que.split_once(": ") else {
                continue;
            };
            let idioma = idioma(marca);
            match clase {
                // La carátula de un disco también es una pista de imagen.
                "Video" if t.imagen.is_none() && !detalle.contains("(attached pic)") => {
                    t.imagen = imagen(detalle);
                    en_la_imagen = t.imagen.is_some();
                }
                "Audio" if t.sonidos.len() < MAX_PISTAS => t.sonidos.push(sonido(detalle, idioma)),
                "Subtitle" if t.textos.len() < MAX_PISTAS => t.textos.push(Texto {
                    codec: palabra(detalle),
                    idioma,
                }),
                _ => {}
            }
        }
    }
    t
}

fn duracion(resto: &str) -> Option<f64> {
    let mut segundos = 0.0;
    for parte in resto.split(',').next()?.split(':') {
        segundos = segundos * 60.0 + parte.trim().parse::<f64>().ok()?;
    }
    Some(segundos)
}

/// «1(spa)» o «1[0x2](spa)».
fn idioma(marca: &str) -> Option<String> {
    let (_, suyo) = marca.rsplit_once('(')?;
    let suyo = suyo.strip_suffix(')')?;
    let vale = suyo != "und" && suyo.len() <= 12 && !suyo.is_empty();
    vale.then(|| suyo.to_owned())
}

fn palabra(detalle: &str) -> String {
    detalle
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(32)
        .collect()
}

/// Los trozos de una descripción, separados por comas que no estén entre paréntesis.
fn trozos(detalle: &str) -> Vec<&str> {
    let (mut hondo, mut desde, mut lista) = (0_i32, 0, Vec::new());
    for (i, c) in detalle.char_indices() {
        match c {
            '(' | '[' => hondo += 1,
            ')' | ']' => hondo -= 1,
            ',' if hondo <= 0 => {
                lista.push(detalle[desde..i].trim());
                desde = i + 1;
            }
            _ => {}
        }
    }
    lista.push(detalle[desde..].trim());
    lista
}

fn imagen(detalle: &str) -> Option<Imagen> {
    let partes = trozos(detalle);
    let (ancho, alto) = partes.iter().skip(1).find_map(|trozo| {
        let (ancho, resto) = trozo.split_once('x')?;
        let alto = resto.split(' ').next()?;
        Some((
            ancho.parse().ok().filter(|a: &u32| *a > 0)?,
            alto.parse().ok()?,
        ))
    })?;
    // Cómo se guarda cada punto: «yuv420p10le(tv, bt2020nc/bt2020/smpte2084, progressive)».
    let puntos = partes.get(1).copied().unwrap_or_default();
    let formato = puntos.split('(').next().unwrap_or_default();
    let bits = if ["10", "p010", "p210"].iter().any(|b| formato.contains(b)) {
        10
    } else if formato.contains("p12") {
        12
    } else if formato.contains("p16") || formato.contains("48") {
        16
    } else {
        8
    };
    let fotogramas = partes.iter().find_map(|p| {
        let n = p.strip_suffix(" fps")?;
        // «1k», como mucho: nada va a miles de imágenes por segundo.
        n.parse::<f64>()
            .ok()
            .filter(|n| (0.1..=1_000.0).contains(n))
    });
    Some(Imagen {
        codec: palabra(detalle),
        ancho,
        alto,
        fotogramas,
        bits,
        luz: Luz::de_la_pista(detalle),
        entrelazada: [
            "top first",
            "bottom first",
            "top coded first",
            "bottom coded first",
        ]
        .iter()
        .any(|e| puntos.contains(e)),
    })
}

fn sonido(detalle: &str, idioma: Option<String>) -> Sonido {
    let partes = trozos(detalle);
    let hercios = partes
        .iter()
        .find_map(|p| p.strip_suffix(" Hz")?.parse().ok());
    let canales = partes.iter().find_map(|p| canales(p)).unwrap_or_default();
    let caudal = partes.iter().find_map(|p| {
        let (n, resto) = p.split_once(" kb/s")?;
        (resto.is_empty() || resto.starts_with(' ')).then(|| n.parse().ok())?
    });
    let primera = partes.first().copied().unwrap_or_default();
    Sonido {
        codec: palabra(detalle),
        idioma,
        canales,
        hercios,
        caudal,
        envolvente: ["Atmos", "DTS:X"].iter().any(|a| primera.contains(a)),
    }
}

/// «stereo», «5.1(side)», «7.1», «3 channels».
fn canales(trozo: &str) -> Option<u32> {
    match trozo {
        "mono" => return Some(1),
        "stereo" | "downmix" => return Some(2),
        "quad" => return Some(4),
        "hexagonal" => return Some(6),
        "octagonal" => return Some(8),
        _ => {}
    }
    if let Some(n) = trozo.strip_suffix(" channels") {
        return n.parse().ok().filter(|n| *n <= 64);
    }
    let disposicion = trozo.split('(').next()?;
    let mut suma = 0;
    let partes: Vec<&str> = disposicion.split('.').collect();
    if !(2..=3).contains(&partes.len()) {
        return None;
    }
    for p in partes {
        suma += p.parse::<u32>().ok().filter(|n| *n <= 24)?;
    }
    Some(suma)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_una_pelicula_con_de_todo() {
        let t = leer(concat!(
            "Input #0, matroska,webm, from 'fd:':\n",
            "  Metadata:\n    title           : Duration: 99:00:00, bitrate: 1 kb/s\n",
            "  Duration: 02:28:07.50, start: 0.000000, bitrate: 54321 kb/s\n",
            "  Chapters:\n    Chapter #0:0: start 0.0, end 60.0\n    Chapter #0:1: start 60.0, end 90.0\n",
            "  Stream #0:0(eng): Video: hevc (Main 10), yuv420p10le(tv, bt2020nc/bt2020/smpte2084, \
             progressive), 3840x2160 [SAR 1:1 DAR 16:9], 23.98 fps, 23.98 tbr, 1k tbn (default)\n",
            "    Side data:\n",
            "      DOVI configuration record: version: 1.0, profile: 8, level: 6\n",
            "  Stream #0:1(eng): Audio: truehd (Dolby TrueHD + Dolby Atmos), 48000 Hz, 7.1, s32 (24 bit) \
             (default)\n",
            "  Stream #0:2[0x3](spa): Audio: ac3, 48000 Hz, 5.1(side), fltp, 640 kb/s\n",
            "  Stream #0:3(und): Subtitle: hdmv_pgs_subtitle (pgssub), 1920x1080\n",
            "  Stream #0:4: Video: mjpeg (Baseline), yuvj420p(pc), 600x900, 90k tbr (attached pic)\n",
        ));
        let i = t.imagen.expect("imagen");
        assert_eq!((i.ancho, i.alto, i.bits), (3840, 2160, 10));
        assert_eq!((i.codec.as_str(), i.luz), ("hevc", Luz::DolbyVision));
        assert_eq!((i.fotogramas, i.entrelazada), (Some(23.98), false));
        assert_eq!((t.segundos, t.caudal), (Some(8_887.5), Some(54_321)));
        assert_eq!(t.capitulos, 2);
        assert!(t.sonidos[0].envolvente && !t.sonidos[1].envolvente);
        assert_eq!((t.sonidos[0].canales, t.sonidos[1].canales), (8, 6));
        assert_eq!(t.sonidos[1].caudal, Some(640));
        assert_eq!(t.sonidos[1].idioma.as_deref(), Some("spa"));
        assert_eq!(
            t.textos,
            [Texto {
                codec: "hdmv_pgs_subtitle".into(),
                idioma: None
            }]
        );
    }

    #[test]
    fn se_sabe_que_ve_quien_no_entiende_dolby_vision() {
        let dice = |perfil: u8, debajo: u8| {
            Luz::de_dolby(&format!(
                "      DOVI configuration record: version: 1.0, profile: {perfil}, level: 6, rpu flag: 1, \
                 el flag: 0, bl flag: 1, compatibility id: {debajo}, compression: 0"
            ))
            .expect("es de Dolby Vision")
        };
        assert_eq!(dice(5, 0).sin_entenderlo(Luz::Normal), Luz::DolbySola);
        assert_eq!(dice(10, 0).sin_entenderlo(Luz::Normal), Luz::DolbySola);
        assert_eq!(dice(8, 1).sin_entenderlo(Luz::Normal), Luz::Hdr10);
        assert_eq!(dice(7, 6).sin_entenderlo(Luz::Hdr10), Luz::Hdr10);
        assert_eq!(dice(8, 4).sin_entenderlo(Luz::Normal), Luz::Hlg);
        assert_eq!(dice(8, 2).sin_entenderlo(Luz::Normal), Luz::Normal);
        // Una línea a medias no se inventa nada, y las demás no son de esto.
        let corta = Luz::de_dolby("DOVI configuration record: version: 1.0").expect("lo es");
        assert_eq!(corta.sin_entenderlo(Luz::Hdr10), Luz::Hdr10);
        assert_eq!(
            Luz::de_dolby("    title : DOVI configuration record: x"),
            None
        );
    }

    #[test]
    fn se_lee_la_tele_de_antes_y_un_disco() {
        let t = leer(
            "  Stream #0:0[0x1e0]: Video: mpeg2video (Main), yuv420p(tv, top first), 720x576 [SAR 16:15 DAR \
             4:3], 25 fps, 25 tbr, 90k tbn\n",
        );
        assert!(t.imagen.is_some_and(|i| i.entrelazada && i.bits == 8));
        let t = leer("  Stream #0:0: Audio: flac, 96000 Hz, stereo, s32 (24 bit)\n");
        assert_eq!(
            (t.sonidos[0].hercios, t.sonidos[0].canales),
            (Some(96_000), 2)
        );
        assert_eq!(leer("no es nada"), Tecnica::default());
    }
}

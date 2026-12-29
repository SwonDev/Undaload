//! Qué versiones hay de un vídeo de verdad, cuál se baja con cada calidad y lo que pesa. Se decide aquí y
//! se le dice a `yt-dlp` por su nombre: así lo que se enseña es lo que se baja.

use super::*;
use crate::del_mac::DelMac;

/// Alturas con nombre propio.
const CONOCIDAS: [u32; 10] = [144, 240, 360, 480, 720, 1080, 1440, 2160, 2880, 4320];
/// Lo que pesa un segundo de MP3 a [`KBPS_MP3`].
const MP3_POR_SEGUNDO: f64 = KBPS_MP3 as f64 * 125.0;
/// Calidad del MP3 que se hace: por encima de lo que trae casi cualquier página.
pub(super) const KBPS_MP3: u32 = 192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    H264,
    Hevc,
    Vp9,
    Av1,
    Otro,
}

impl Codec {
    fn de(texto: Option<&str>) -> Self {
        let texto = texto.unwrap_or_default().to_ascii_lowercase();
        let empieza = |con: &[&str]| con.iter().any(|c| texto.starts_with(c));
        if empieza(&["avc", "h264"]) {
            Self::H264
        } else if empieza(&["hev", "hvc", "h265", "hevc", "dvh"]) {
            Self::Hevc
        } else if empieza(&["vp9", "vp09"]) {
            Self::Vp9
        } else if empieza(&["av01.1", "av01.2"]) {
            // Los perfiles de estudio no los abre ningún Mac por hardware.
            Self::Otro
        } else if empieza(&["av01", "av1"]) {
            Self::Av1
        } else {
            Self::Otro
        }
    }

    /// Cuántos aparatos lo abren; de los que no todos, antes el que este Mac decodifica por hardware.
    const fn compatible(self, mac: DelMac) -> u8 {
        match self {
            Self::H264 => 5,
            Self::Hevc => 4,
            Self::Av1 if mac.av1 => 3,
            Self::Vp9 => 2,
            Self::Av1 => 1,
            Self::Otro => 0,
        }
    }

    /// En qué se guarda, para que lo abra cualquier programa del Mac sin recodificarlo.
    const fn envase(self, mac: DelMac) -> Envase {
        match self {
            Self::Hevc if mac.hevc => Envase::Mp4Hevc,
            Self::Av1 if mac.av1 => Envase::Mp4,
            _ => Envase::ElQueQuepa,
        }
    }

    /// Lo poco que ocupa con la misma imagen.
    const fn ligero(self) -> u8 {
        match self {
            Self::Av1 => 4,
            Self::Hevc => 3,
            Self::Vp9 => 2,
            Self::H264 => 1,
            Self::Otro => 0,
        }
    }
}

/// En qué tipo de archivo se deja un vídeo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Envase {
    /// MP4 si cabe todo y, si no, MKV.
    #[default]
    ElQueQuepa,
    /// MP4: el Mac abre esa imagen, y el sonido Opus también cabe.
    Mp4,
    /// Lo mismo, con la etiqueta sin la que los aparatos de Apple no abren el HEVC.
    Mp4Hevc,
}

#[derive(Clone, Debug, PartialEq)]
struct Imagen {
    /// Su lado menor, que es por lo que `yt-dlp` ordena.
    menor: u32,
    /// Con el que se la conoce: una película de 1920×818 es «1080p».
    nominal: u32,
    fps: u32,
    hdr: bool,
    codec: Codec,
}

#[derive(Clone, Debug, PartialEq)]
struct Sonido {
    idioma: Option<String>,
    /// La del original es mayor que la de un doblaje.
    preferencia: i64,
    canales: u64,
    /// Lo abre cualquier aparato.
    compatible: bool,
    /// Con los picos recortados: es otra mezcla.
    comprimido: bool,
}

/// Una de las versiones que ofrece la página.
#[derive(Clone, Debug, PartialEq)]
struct Formato {
    id: String,
    imagen: Option<Imagen>,
    sonido: Option<Sonido>,
    bytes: Option<Peso>,
    kbps: f64,
}

/// Lo que ocupa algo que aún no se ha bajado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peso {
    /// Bytes.
    pub bytes: u64,
    /// Lo ha dicho la página; si no, es una cuenta.
    pub exacto: bool,
}

/// Lo que se bajaría con una calidad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// La calidad que la pide.
    pub calidad: Calidad,
    /// Resolución por la que se la conoce; nada si es solo sonido.
    pub alto: Option<u32>,
    /// Imágenes por segundo, si pasan de las normales.
    pub fps: Option<u32>,
    /// Lo que ocupa, si se puede saber.
    pub peso: Option<Peso>,
    /// Lo que ocupa cada segundo, en bytes, si lo dice la página.
    pub por_segundo: Option<u64>,
    /// Los formatos, como los pide `yt-dlp`.
    pub(super) formatos: String,
    pub(super) envase: Envase,
}

/// Todas las versiones que ofrece la página de un vídeo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Formatos {
    todos: Arc<Vec<Formato>>,
    segundos: Option<f64>,
    mac: DelMac,
}

impl Formatos {
    /// Los lee de la ficha de `yt-dlp`.
    #[must_use]
    pub fn leer(datos: &Value) -> Self {
        Self::leer_en(datos, DelMac::este())
    }

    fn leer_en(datos: &Value, mac: DelMac) -> Self {
        let segundos = datos["duration"].as_f64().filter(|s| *s > 0.0);
        let todos = datos["formats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| Formato::leer(f, segundos))
            .collect();
        Self {
            todos: Arc::new(todos),
            segundos,
            mac,
        }
    }

    /// Resoluciones que hay, de mayor a menor y sin dos con el mismo nombre.
    fn alturas(&self) -> Vec<(u32, u32)> {
        let mut alturas: Vec<(u32, u32)> =
            self.imagenes().map(|(_, i)| (i.nominal, i.menor)).collect();
        alturas.sort_unstable_by(|a, b| b.cmp(a));
        alturas.dedup_by_key(|(nominal, _)| *nominal);
        alturas
    }

    fn imagenes(&self) -> impl Iterator<Item = (&Formato, &Imagen)> {
        self.todos
            .iter()
            .filter_map(|f| f.imagen.as_ref().map(|i| (f, i)))
    }

    /// ¿Hay algo que oír?
    fn suena(&self) -> bool {
        self.todos.iter().any(|f| f.sonido.is_some())
    }

    /// Calidades entre las que tiene sentido elegir: las que hay de verdad.
    #[must_use]
    pub fn calidades(&self) -> Vec<Calidad> {
        let mut calidades: Vec<Calidad> = self
            .alturas()
            .into_iter()
            .enumerate()
            .filter_map(|(i, (_, menor))| match i {
                0 => Some(Calidad::Mejor),
                _ => u16::try_from(menor).ok().map(Calidad::Hasta),
            })
            .collect();
        if self.suena() {
            calidades.extend([Calidad::SoloAudio, Calidad::Mp3]);
        }
        calidades
    }

    /// Idiomas en los que se puede oír, el original primero. Ninguno si solo hay uno.
    #[must_use]
    pub fn sonidos(&self) -> Vec<String> {
        let mut idiomas: Vec<(i64, &str)> = self
            .todos
            .iter()
            .filter(|f| f.imagen.is_none())
            .filter_map(|f| {
                let sonido = f.sonido.as_ref()?;
                Some((sonido.preferencia, sonido.idioma.as_deref()?))
            })
            .collect();
        idiomas.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let mut vistos: Vec<String> = Vec::new();
        for (_, idioma) in idiomas {
            if !vistos.iter().any(|v| v == idioma) {
                vistos.push(idioma.to_owned());
            }
        }
        if vistos.len() < 2 {
            vistos.clear();
        }
        vistos
    }

    /// Qué se bajaría con esa calidad; nada si no se sabe qué hay.
    #[must_use]
    pub fn version(&self, calidad: Calidad, opciones: &Opciones) -> Option<Version> {
        let mut version = self.entera(calidad, opciones)?;
        if let Some(trozo) = &opciones.trozo {
            // Lo que toca a su parte: es una cuenta.
            let parte = self.segundos.and_then(|total| {
                let dura = trozo.dura(Duration::try_from_secs_f64(total).ok())?;
                Some(f64::from(dura) / total)
            });
            version.peso = version.peso.zip(parte).map(|(peso, parte)| Peso {
                bytes: (peso.bytes as f64 * parte) as u64,
                exacto: false,
            });
        }
        Some(version)
    }

    fn entera(&self, calidad: Calidad, opciones: &Opciones) -> Option<Version> {
        let audio = self.mejor_sonido(opciones.sonido.as_deref());
        if calidad.es_audio() {
            // Sin pista suelta se saca del vídeo, y entonces no se sabe cuánto queda.
            let formatos = audio.map(|a| a.id.clone()).unwrap_or_default();
            let peso = match calidad {
                Calidad::Mp3 => self.segundos.map(|s| Peso {
                    bytes: (s * MP3_POR_SEGUNDO) as u64,
                    exacto: false,
                }),
                _ => audio.and_then(|a| a.bytes),
            };
            return self.suena().then_some(Version {
                calidad,
                alto: None,
                fps: None,
                peso,
                por_segundo: audio.map(|a| (a.kbps * 125.0) as u64).filter(|b| *b > 0),
                formatos,
                envase: Envase::default(),
            });
        }
        let (video, imagen) = self.mejor_imagen(calidad, opciones.ligero)?;
        let suelto = audio.filter(|_| video.sonido.is_none());
        let peso = match suelto {
            None => video.bytes,
            Some(audio) => video.bytes.zip(audio.bytes).map(|(v, a)| Peso {
                bytes: v.bytes.saturating_add(a.bytes),
                exacto: v.exacto && a.exacto,
            }),
        };
        Some(Version {
            calidad,
            alto: Some(imagen.nominal),
            fps: Some(imagen.fps).filter(|f| *f > 30),
            peso,
            por_segundo: Some(((video.kbps + suelto.map_or(0.0, |a| a.kbps)) * 125.0) as u64)
                .filter(|b| *b > 0),
            formatos: match suelto {
                Some(audio) => format!("{}+{}", video.id, audio.id),
                None => video.id.clone(),
            },
            envase: imagen.codec.envase(self.mac),
        })
    }

    fn mejor_imagen(&self, calidad: Calidad, ligero: bool) -> Option<(&Formato, &Imagen)> {
        let tope = match calidad {
            Calidad::Hasta(alto) => u32::from(alto),
            _ => u32::MAX,
        };
        let menores = || self.imagenes().map(|(_, i)| i.menor);
        // Si todas pasan, la que menos.
        let elegida = menores()
            .filter(|m| *m <= tope)
            .max()
            .or_else(|| menores().min())?;
        self.imagenes()
            .filter(|(_, i)| i.menor == elegida)
            .max_by(|(f, i), (g, j)| {
                let clave = |f: &Formato, i: &Imagen| {
                    let codec = if ligero {
                        i.codec.ligero()
                    } else {
                        i.codec.compatible(self.mac)
                    };
                    let conocido = f.bytes.is_some_and(|p| p.exacto);
                    if ligero {
                        (i.fps, u8::from(!i.hdr), codec, 0, conocido)
                    } else {
                        (0, codec, u8::from(!i.hdr), i.fps, conocido)
                    }
                };
                clave(f, i)
                    .cmp(&clave(g, j))
                    .then(f.kbps.total_cmp(&g.kbps))
                    // De una emisión, mejor la que ya trae el sonido.
                    .then(f.sonido.is_some().cmp(&g.sonido.is_some()))
            })
    }

    fn mejor_sonido(&self, idioma: Option<&str>) -> Option<&Formato> {
        self.todos
            .iter()
            .filter(|f| f.imagen.is_none())
            .filter_map(|f| f.sonido.as_ref().map(|s| (f, s)))
            .max_by(|(f, s), (g, t)| {
                let clave = |f: &Formato, s: &Sonido| {
                    (
                        idioma.is_some() && s.idioma.as_deref() == idioma,
                        s.preferencia,
                        !s.comprimido,
                        s.canales <= 2,
                        s.compatible,
                        f.bytes.is_some_and(|p| p.exacto),
                    )
                };
                clave(f, s)
                    .cmp(&clave(g, t))
                    .then(f.kbps.total_cmp(&g.kbps))
            })
            .map(|(f, _)| f)
    }
}

impl Formato {
    fn leer(f: &Value, segundos: Option<f64>) -> Option<Self> {
        // Va en los argumentos de `yt-dlp`, donde un signo querría decir otra cosa.
        let id = f["format_id"].as_str().filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })?;
        if f["has_drm"].as_bool() == Some(true) {
            return None;
        }
        let (video, audio) = (f["vcodec"].as_str(), f["acodec"].as_str());
        // Las hojas de miniaturas también tienen alto, pero ninguna pista.
        if video == Some("none") && audio == Some("none") {
            return None;
        }
        let nota = f["format_note"].as_str().unwrap_or_default();
        // Sin decir qué lleva, lo que tiene alto es un vídeo con su sonido.
        let imagen = numero(&f["height"])
            .and_then(|alto| u32::try_from(alto).ok())
            .filter(|alto| *alto > 0 && video != Some("none"))
            .map(|alto| {
                let ancho = numero(&f["width"])
                    .and_then(|a| u32::try_from(a).ok())
                    .unwrap_or(alto);
                Imagen {
                    menor: alto.min(ancho),
                    nominal: nominal(alto.min(ancho), alto.max(ancho)),
                    fps: numero(&f["fps"])
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0),
                    hdr: f["dynamic_range"].as_str().is_some_and(|d| d != "SDR"),
                    codec: Codec::de(video),
                }
            });
        let suelto = video == Some("none")
            || f["resolution"].as_str() == Some("audio only")
            || id.to_ascii_lowercase().contains("audio");
        if imagen.is_none() && !suelto {
            return None;
        }
        let sonido = (audio != Some("none")).then(|| Sonido {
            idioma: texto(&f["language"]).filter(|i| codigo_valido(i)),
            preferencia: f["language_preference"].as_i64().unwrap_or(-1),
            canales: numero(&f["audio_channels"]).unwrap_or(2),
            compatible: audio.is_none_or(|a| {
                ["mp4a", "aac", "mp3", "alac", "flac"]
                    .iter()
                    .any(|c| a.to_ascii_lowercase().starts_with(c))
            }),
            comprimido: id.ends_with("-drc") || nota.contains("DRC"),
        });
        let kbps = f["tbr"].as_f64().filter(|t| *t > 0.0).unwrap_or(0.0);
        let bytes = numero(&f["filesize"])
            .map(|bytes| Peso {
                bytes,
                exacto: true,
            })
            .or_else(|| {
                let por_cuenta = || {
                    let segundos = segundos.filter(|_| kbps > 0.0)?;
                    Some((segundos * kbps * 125.0) as u64)
                };
                numero(&f["filesize_approx"])
                    .or_else(por_cuenta)
                    .map(|bytes| Peso {
                        bytes,
                        exacto: false,
                    })
            })
            .filter(|p| p.bytes > 0);
        Some(Self {
            id: id.to_owned(),
            imagen,
            sonido,
            bytes,
            kbps,
        })
    }
}

/// La resolución por la que se conoce una imagen: los cortes de cine tienen el ancho de la suya y menos alto.
fn nominal(menor: u32, mayor: u32) -> u32 {
    let alto = menor.max(mayor * 9 / 16);
    CONOCIDAS
        .into_iter()
        .find(|c| alto.abs_diff(*c) * 25 <= *c)
        .unwrap_or(menor)
}

/// ¿Tiene forma de código de idioma? Lo escribe la página y acaba en unos argumentos.
pub(super) fn codigo_valido(codigo: &str) -> bool {
    (2..=24).contains(&codigo.len())
        && codigo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str, alto: u32, codec: &str, bytes: u64) -> Value {
        json!({
            "format_id": id, "height": alto, "width": alto * 16 / 9, "vcodec": codec,
            "acodec": "none", "filesize": bytes, "fps": 60, "tbr": bytes / 1000,
        })
    }

    fn youtube() -> Formatos {
        youtube_en(DelMac::default())
    }

    fn youtube_en(mac: DelMac) -> Formatos {
        let dice = json!({"duration": 100, "formats": [
            {"format_id": "sb0", "height": 180, "width": 320, "vcodec": "none", "acodec": "none"},
            {"format_id": "140-drc", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 11,
             "tbr": 130, "language": "en", "language_preference": 10, "format_note": "medium, DRC"},
            {"format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 10,
             "tbr": 129, "language": "en", "language_preference": 10},
            {"format_id": "140-es", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 12,
             "tbr": 129, "language": "es", "language_preference": -1},
            {"format_id": "251", "vcodec": "none", "acodec": "opus", "filesize": 9, "tbr": 140,
             "language": "en", "language_preference": 10},
            {"format_id": "258", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 30,
             "tbr": 380, "audio_channels": 6, "language": "en", "language_preference": 10},
            video("299", 1080, "avc1.64002A", 2000),
            video("399", 1080, "av01.0.09M.08", 900),
            {"format_id": "312", "height": 1080, "width": 1920, "vcodec": "avc1", "acodec": "none",
             "tbr": 9000, "fps": 60},
            video("298", 720, "avc1.4D4020", 1000),
            video("315", 2160, "vp9", 9000),
            video("401", 2160, "av01.0.13M.08", 5000),
            {"format_id": "robo/best", "height": 4320, "vcodec": "avc1", "acodec": "none"},
        ]});
        Formatos::leer_en(&dice, mac)
    }

    /// En 4K no hay H.264: de lo que queda, lo que abre el Mac sin esfuerzo, y en un MP4.
    #[test]
    fn si_el_mac_decodifica_av1_va_antes_que_vp9_y_se_queda_como_viene() {
        let normal = Opciones::default();
        let con_av1 = youtube_en(DelMac {
            hevc: true,
            av1: true,
        });
        let version = |f: &Formatos, calidad| f.version(calidad, &normal).expect("hay");
        let alta = version(&con_av1, Calidad::Mejor);
        assert_eq!(
            (alta.formatos.as_str(), alta.envase),
            ("401+140", Envase::Mp4)
        );
        let alta = version(&youtube(), Calidad::Mejor);
        assert_eq!(
            (alta.formatos.as_str(), alta.envase),
            ("315+140", Envase::ElQueQuepa)
        );
        // Si lo hay en H.264, que lo abre todo, sigue siendo ese.
        assert_eq!(version(&con_av1, Calidad::P1080).formatos, "299+140");
        assert_eq!(Codec::de(Some("av01.2.13M.10")), Codec::Otro);
    }

    #[test]
    fn se_ofrece_lo_que_hay_y_se_dice_lo_que_pesa_de_verdad() {
        let f = youtube();
        assert_eq!(
            f.calidades(),
            [
                Calidad::Mejor,
                Calidad::P1080,
                Calidad::P720,
                Calidad::SoloAudio,
                Calidad::Mp3
            ]
        );
        let normal = Opciones::default();
        let de = |calidad| f.version(calidad, &normal).expect("hay");
        let alta = de(Calidad::P1080);
        // H.264 con el sonido original, ni doblado ni recortado ni en 5.1.
        assert_eq!(alta.formatos, "299+140");
        assert_eq!(
            alta.peso,
            Some(Peso {
                bytes: 2010,
                exacto: true
            })
        );
        assert_eq!((alta.alto, alta.fps), (Some(1080), Some(60)));
        assert_eq!(de(Calidad::Mejor).formatos, "315+140");
        assert_eq!(de(Calidad::SoloAudio).formatos, "140");
        // El MP3 se hace aquí: lo que ocupará es una cuenta.
        assert_eq!(
            de(Calidad::Mp3).peso,
            Some(Peso {
                bytes: 2_400_000,
                exacto: false
            })
        );
        // Por debajo de lo que hay, lo más pequeño.
        assert_eq!(de(Calidad::Hasta(240)).formatos, "298+140");
    }

    #[test]
    fn lo_que_menos_ocupa_y_el_doblaje_solo_si_se_piden() {
        let f = youtube();
        let ligero = Opciones {
            ligero: true,
            ..Opciones::default()
        };
        assert_eq!(
            f.version(Calidad::P1080, &ligero).expect("hay").formatos,
            "399+140"
        );
        assert_eq!(f.sonidos(), ["en", "es"]);
        let doblado = Opciones {
            sonido: Some("es".to_owned()),
            ..Opciones::default()
        };
        assert_eq!(
            f.version(Calidad::P720, &doblado).expect("hay").formatos,
            "298+140-es"
        );
    }

    /// Lo que dan `PeerTube` y otras webs: pistas juntas, sin decir los códecs o sin tamaño.
    #[test]
    fn sin_codecs_ni_tamanos_no_se_inventa_nada() {
        let f = Formatos::leer(&json!({"duration": 10, "formats": [
            {"format_id": "Audio_only", "height": null, "filesize": 50},
            {"format_id": "480p-1", "height": 480, "filesize": 200},
            {"format_id": "6", "height": 818, "width": 1920, "vcodec": "avc1", "acodec": "mp4a",
             "tbr": 800},
        ]}));
        let normal = Opciones::default();
        let mejor = f.version(Calidad::Mejor, &normal).expect("hay");
        assert_eq!((mejor.formatos.as_str(), mejor.alto), ("6", Some(1080)));
        assert_eq!(
            mejor.peso,
            Some(Peso {
                bytes: 1_000_000,
                exacto: false
            })
        );
        assert_eq!(
            f.version(Calidad::Hasta(480), &normal).expect("hay").peso,
            Some(Peso {
                bytes: 200,
                exacto: true
            })
        );
        let nada = Formatos::leer(&json!({"formats": [
            {"format_id": "1", "height": 480, "vcodec": "avc1", "acodec": "mp4a"},
        ]}));
        assert_eq!(
            nada.version(Calidad::Mejor, &normal).expect("hay").peso,
            None
        );
        assert_eq!(
            nada.version(Calidad::SoloAudio, &normal)
                .expect("suena")
                .peso,
            None
        );
    }

    #[test]
    fn un_video_de_pie_se_llama_por_su_ancho() {
        assert_eq!(nominal(1080, 1920), 1080);
        assert_eq!(nominal(818, 1920), 1080);
        assert_eq!(nominal(1600, 3840), 2160);
        assert_eq!(nominal(480, 854), 480);
        assert_eq!(nominal(1080, 1440), 1080);
        assert_eq!(nominal(606, 1078), 606);
    }
}

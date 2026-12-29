//! Una emisora de radio: una respuesta que no se acaba. Se reconoce por sus cabeceras y se va pasando a quien la
//! escuche, sin los títulos que lleva metidos entre el sonido, que se dan aparte.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;
use tokio::io::{AsyncWrite, AsyncWriteExt as _};

use super::respuesta::MetadatosRespuesta;
use super::{Directas, ErrorIntento, bloquear};
use crate::Result;

/// Veces seguidas que se vuelve a llamar cuando se corta.
const INTENTOS: u32 = 5;
/// Si ha sonado este rato, el corte es otro y se empieza a contar de nuevo.
const HA_SONADO: Duration = Duration::from_secs(30);
/// Sin que llegue nada en este tiempo, se ha cortado.
const CALLADA: Duration = Duration::from_secs(20);
const MAX_NOMBRE: usize = 200;

/// Lo que dice de sí misma.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeEmisora {
    pub nombre: Option<String>,
    pub genero: Option<String>,
    pub kbps: Option<u32>,
    /// En qué viene, como lo llama ffmpeg. Nada, si tiene que averiguarlo él.
    pub(crate) formato: Option<&'static str>,
}

/// Lo que suena ahora, según ella.
pub(crate) type Suena = Arc<Mutex<Option<String>>>;

/// ¿Es una emisora? Lo dice ella, o es un sonido del que no se sabe cuándo acaba.
pub(super) fn reconocer(cabeceras: &HeaderMap, meta: &MetadatosRespuesta) -> Option<DeEmisora> {
    let dice = |nombre: &str| {
        let suyo = String::from_utf8_lossy(cabeceras.get(nombre)?.as_bytes());
        let limpio: String = suyo.chars().filter(|c| !c.is_control()).collect();
        let limpio: String = limpio.trim().chars().take(MAX_NOMBRE).collect();
        (!limpio.is_empty()).then_some(limpio)
    };
    let tipo = meta.tipo.split(';').next().unwrap_or_default().trim();
    let formato = match tipo {
        "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" => Some("mp3"),
        "audio/aac" | "audio/aacp" | "audio/x-aac" => Some("aac"),
        "audio/ogg" | "application/ogg" | "audio/opus" => Some("ogg"),
        _ => None,
    };
    let lista = ["mpegurl", "scpls", "xspf"]
        .iter()
        .any(|l| tipo.contains(l));
    let suena = formato.is_some() || tipo.starts_with("audio/");
    let lo_dice = ["icy-name", "icy-br", "icy-metaint"]
        .iter()
        .any(|c| cabeceras.contains_key(*c));
    let sin_fin = meta.total_estimado.is_none() && !meta.es_adjunto;
    (!lista && sin_fin && (suena || lo_dice && !tipo.starts_with("text/"))).then(|| DeEmisora {
        nombre: dice("icy-name"),
        genero: dice("icy-genre"),
        kbps: dice("icy-br").and_then(|b| b.split(',').next()?.trim().parse().ok()),
        formato,
    })
}

/// Una emisora abierta, o un sonido suelto: un episodio de un pódcast.
pub struct Emisora {
    pub(crate) de: DeEmisora,
    directas: Directas,
    url: String,
    respuesta: reqwest::Response,
    /// Lo que mide y cómo saber que sigue siendo el mismo, si se acaba.
    acaba: Option<Acaba>,
}

#[derive(Clone, Debug, Default)]
struct Acaba {
    total: Option<u64>,
    etag: Option<String>,
    fecha: Option<String>,
}

impl std::fmt::Debug for Emisora {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emisora")
            .field("de", &self.de)
            .finish_non_exhaustive()
    }
}

impl Directas {
    /// Se pone a escuchar una emisora, con la misma comprobación de direcciones que lo que se baja.
    ///
    /// # Errors
    /// Con un texto para la persona, si no contesta o no lo es.
    pub async fn abrir_emisora(&self, url: &str) -> Result<Emisora> {
        let directas = Self {
            con_titulos: true,
            ..self.clone()
        };
        let (de, respuesta) = directas.por_esta_red(directas.llamar_emisora(url)).await?;
        Ok(Emisora {
            de,
            directas,
            url: url.to_owned(),
            respuesta,
            acaba: None,
        })
    }

    /// Lo mismo con un sonido que se acaba, para oírlo mientras llega. Si se corta, sigue por donde iba.
    ///
    /// # Errors
    /// Con un texto para la persona, si no contesta o ahí no hay sonido.
    pub async fn abrir_sonido(&self, url: &str) -> Result<Emisora> {
        let abierta = async {
            let abierta = self.abrir_respuesta_segura(url.trim(), 0, None, None, None);
            Ok(abierta.await.map_err(ErrorIntento::into_motivo)?)
        };
        let respuesta: reqwest::Response = self.por_esta_red(abierta).await?;
        if !respuesta.status().is_success() {
            let codigo = respuesta.status().as_u16();
            return Err(format!("su servidor no lo da (error {codigo})").into());
        }
        let meta = MetadatosRespuesta::desde(&respuesta);
        if meta.tipo.contains("html") {
            return Err("ahí hay una página, y no un episodio".into());
        }
        let formato = match meta.tipo.split(';').next().unwrap_or_default().trim() {
            "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" => Some("mp3"),
            _ => None,
        };
        Ok(Emisora {
            de: DeEmisora {
                formato,
                ..DeEmisora::default()
            },
            directas: self.clone(),
            url: url.to_owned(),
            respuesta,
            acaba: Some(Acaba {
                total: meta.total_estimado,
                etag: meta.etag,
                fecha: meta.last_modified,
            }),
        })
    }

    /// Sigue un sonido desde ese byte. Nada, si ya no es el mismo.
    async fn seguir_sonido(&self, url: &str, desde: u64, a: &Acaba) -> Option<reqwest::Response> {
        let (etag, fecha) = (a.etag.as_deref(), a.fecha.as_deref());
        let abierta = self.abrir_respuesta_segura(url, desde, None, etag, fecha);
        let respuesta = abierta.await.ok()?;
        let suyo = MetadatosRespuesta::desde(&respuesta).content_range;
        suyo.is_some_and(|r| r.inicio == desde).then_some(respuesta)
    }

    async fn llamar_emisora(&self, url: &str) -> Result<(DeEmisora, reqwest::Response)> {
        let abierta = self.abrir_respuesta_segura(url.trim(), 0, None, None, None);
        let respuesta = abierta.await.map_err(ErrorIntento::into_motivo)?;
        if !respuesta.status().is_success() {
            let codigo = respuesta.status().as_u16();
            return Err(format!("la emisora no contesta (error {codigo})").into());
        }
        let meta = MetadatosRespuesta::desde(&respuesta);
        let de = reconocer(respuesta.headers(), &meta).ok_or("ahí ya no hay una emisora")?;
        Ok((de, respuesta))
    }
}

impl Emisora {
    /// Pasa lo que suena a `salida` hasta que se cierre, se cambie de red o la emisora se dé por perdida.
    pub(crate) async fn volcar(self, mut salida: impl AsyncWrite + Unpin, suena: Suena) {
        let Self {
            directas,
            url,
            respuesta,
            acaba,
            ..
        } = self;
        let escucha = async {
            let mut respuesta = Some(respuesta);
            let (mut cortes, mut llevados) = (0, 0);
            while cortes < INTENTOS {
                let desde = Instant::now();
                if let Some(r) = respuesta.take()
                    && !una_vez(r, &mut salida, &suena, &mut llevados).await
                {
                    return Ok(());
                }
                // Sin decir lo que mide, se ha acabado cuando deja de llegar.
                if acaba
                    .as_ref()
                    .is_some_and(|a| a.total.is_none_or(|t| llevados >= t))
                {
                    return Ok(());
                }
                cortes = if desde.elapsed() > HA_SONADO {
                    1
                } else {
                    cortes + 1
                };
                tokio::time::sleep(Duration::from_secs(u64::from(cortes))).await;
                respuesta = match &acaba {
                    Some(a) => directas.seguir_sonido(&url, llevados, a).await,
                    None => directas.llamar_emisora(&url).await.ok().map(|(_, r)| r),
                };
            }
            Ok(())
        };
        let _ = directas.por_esta_red(escucha).await;
        let _ = salida.shutdown().await;
    }
}

/// Pasa una conexión entera. Falso si ya no escucha nadie.
async fn una_vez(
    mut respuesta: reqwest::Response,
    salida: &mut (impl AsyncWrite + Unpin),
    suena: &Suena,
    llevados: &mut u64,
) -> bool {
    let cada = respuesta.headers().get("icy-metaint");
    let cada = cada.and_then(|c| c.to_str().ok()?.trim().parse().ok());
    let mut corte = Corte::cada(cada.unwrap_or(0));
    let mut sonido = Vec::new();
    while let Ok(Ok(Some(trozo))) = tokio::time::timeout(CALLADA, respuesta.chunk()).await {
        sonido.clear();
        if let Some(titulo) = corte.pasar(&trozo, &mut sonido) {
            *bloquear(suena) = titulo;
        }
        if salida.write_all(&sonido).await.is_err() {
            return false;
        }
        *llevados += trozo.len() as u64;
    }
    true
}

/// Separa el sonido de los títulos: cada tantos bytes de sonido hay uno que dice, de dieciséis en dieciséis, lo que
/// mide el título que va detrás. Casi siempre, cero.
#[derive(Debug)]
struct Corte {
    /// Cero, si no lleva títulos.
    cada: usize,
    /// Lo que queda de sonido hasta el siguiente.
    faltan: usize,
    /// Lo que queda por leer del título. Nada, si se está con el sonido.
    del_titulo: Option<usize>,
    titulo: Vec<u8>,
}

impl Corte {
    fn cada(cada: usize) -> Self {
        Self {
            cada,
            faltan: cada,
            del_titulo: None,
            titulo: Vec::new(),
        }
    }

    /// Deja en `sonido` lo que suena. Si ha llegado un título entero, lo da: vacío, `None`.
    fn pasar(&mut self, mut trozo: &[u8], sonido: &mut Vec<u8>) -> Option<Option<String>> {
        if self.cada == 0 {
            sonido.extend_from_slice(trozo);
            return None;
        }
        let mut nuevo = None;
        while !trozo.is_empty() {
            match self.del_titulo {
                None if self.faltan > 0 => {
                    let (suyo, resto) = trozo.split_at(self.faltan.min(trozo.len()));
                    sonido.extend_from_slice(suyo);
                    self.faltan -= suyo.len();
                    trozo = resto;
                }
                None => {
                    self.faltan = self.cada;
                    self.del_titulo = Some(usize::from(trozo[0]) * 16).filter(|n| *n > 0);
                    trozo = &trozo[1..];
                }
                Some(quedan) => {
                    let (suyo, resto) = trozo.split_at(quedan.min(trozo.len()));
                    self.titulo.extend_from_slice(suyo);
                    trozo = resto;
                    self.del_titulo = Some(quedan - suyo.len()).filter(|n| *n > 0);
                    if self.del_titulo.is_none() {
                        nuevo = Some(titulo_de(&std::mem::take(&mut self.titulo)));
                    }
                }
            }
        }
        nuevo
    }
}

/// `StreamTitle='Autora - Canción';StreamUrl='';`
fn titulo_de(dicho: &[u8]) -> Option<String> {
    let dicho = match std::str::from_utf8(dicho) {
        Ok(bien) => bien.to_owned(),
        // Las antiguas no escriben en Unicode.
        Err(_) => dicho.iter().map(|b| char::from(*b)).collect(),
    };
    let (_, detras) = dicho.split_once("StreamTitle='")?;
    let suyo = detras
        .split_once("';")
        .map_or_else(|| detras.trim_end_matches(['\0', '\'']), |(suyo, _)| suyo);
    let limpio: String = suyo
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NOMBRE)
        .collect();
    let limpio = limpio.trim();
    (!limpio.is_empty() && limpio != "-").then(|| limpio.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cabeceras(suyas: &[(&'static str, &'static str)]) -> HeaderMap {
        suyas
            .iter()
            .map(|(n, v)| (n.parse().expect("nombre"), v.parse().expect("valor")))
            .collect()
    }

    #[test]
    fn se_reconoce_por_lo_que_dice_o_porque_no_se_acaba() {
        let mira = |suyas: &[(&'static str, &'static str)], tipo: &str, total: Option<u64>| {
            let meta = MetadatosRespuesta {
                tipo: tipo.to_owned(),
                total_estimado: total,
                ..MetadatosRespuesta::default()
            };
            reconocer(&cabeceras(suyas), &meta)
        };
        let radio = mira(
            &[
                ("icy-name", " Radio Sur "),
                ("icy-br", "128,128"),
                ("icy-genre", "Jazz"),
            ],
            "audio/mpeg",
            None,
        )
        .expect("lo es");
        assert_eq!(radio.nombre.as_deref(), Some("Radio Sur"));
        assert_eq!((radio.kbps, radio.formato), (Some(128), Some("mp3")));
        assert!(mira(&[], "audio/aacp", None).is_some());
        assert!(
            mira(&[], "audio/mpeg", Some(4_000_000)).is_none(),
            "una canción"
        );
        assert!(mira(&[], "audio/x-scpls", None).is_none(), "una lista");
        assert!(mira(&[], "application/zip", None).is_none());
        assert!(
            mira(&[("icy-name", "x")], "text/html", None).is_none(),
            "su página"
        );
    }

    #[test]
    fn los_titulos_se_quitan_del_sonido_llegue_como_llegue() {
        let mut flujo = b"abcd".to_vec();
        flujo.push(0);
        flujo.extend(b"efgh");
        let titulo = b"StreamTitle='Ana - L'amour';";
        flujo.push(2);
        flujo.extend(titulo);
        flujo.resize(flujo.len() + 32 - titulo.len(), 0);
        flujo.extend(b"ijkl");
        flujo.push(0);
        flujo.extend(b"mn");
        for de_en in [1, 3, 7, flujo.len()] {
            let mut corte = Corte::cada(4);
            let (mut sonido, mut titulos) = (Vec::new(), Vec::new());
            for trozo in flujo.chunks(de_en) {
                titulos.extend(corte.pasar(trozo, &mut sonido));
            }
            assert_eq!(sonido, b"abcdefghijklmn", "de {de_en} en {de_en}");
            assert_eq!(titulos, [Some("Ana - L'amour".to_owned())]);
        }
        let mut sonido = Vec::new();
        assert_eq!(Corte::cada(0).pasar(&flujo, &mut sonido), None);
        assert_eq!(sonido, flujo, "sin títulos no se toca nada");
        assert_eq!(
            titulo_de(b"StreamTitle='Canci\xf3n';").as_deref(),
            Some("Canción")
        );
        assert_eq!(titulo_de(b"StreamTitle='';StreamUrl='';"), None);
    }
}

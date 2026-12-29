//! Dónde empieza cada frase de algo que se oye y no trae subtítulos: un audiolibro o un pódcast.
//!
//! Se escucha solo el trozo que rodea a donde se va, en el momento, y se buscan las pausas de quien habla. La
//! forma de onda guardada no sirve: en un libro de diez horas cada uno de sus momentos dura más que una pausa.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _};

use crate::Result;
use crate::convertir::encerrado_con;
use crate::procesos::Testigo;

const MUESTREO: usize = 8_000;
/// Momentos por segundo.
const MOMENTOS: usize = 50;
/// Lo que se escucha de una vez, en segundos.
const TROZO: f64 = 90.0;
/// Lo que se escucha del otro lado de donde se va: por si se salta hacia allí justo después.
const DEL_OTRO: f64 = 10.0;
/// Callar menos que esto es respirar o una coma.
const PAUSA: f64 = 0.34;
/// Lo que se deja delante de la primera palabra.
const MARGEN: f64 = 0.08;
/// Con menos diferencia entre lo que suena y lo que no, no hay silencios: es música.
const DIFERENCIA: f32 = 14.0;
const PLAZO: Duration = Duration::from_secs(8);

/// Las frases que empiezan en un trozo de un audio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frases {
    /// El trozo que se ha escuchado, en segundos.
    desde: f64,
    hasta: f64,
    /// El audio se acaba en este trozo.
    entero: bool,
    empiezan: Vec<f64>,
}

/// Dónde está la frase que se busca.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Donde {
    /// En ese segundo.
    En(f64),
    /// No hay ninguna más por ahí.
    Ninguna,
    /// Hay que escuchar otro trozo para saberlo.
    Mas,
}

impl Frases {
    /// La siguiente a ese segundo o, hacia atrás, el principio de la que suena; recién empezada, la de antes.
    #[must_use]
    pub fn desde(&self, segundo: f64, adelante: bool) -> Donde {
        /// Con menos oído de una frase, volver es ir a la anterior.
        const RECIEN: f64 = 1.2;
        if !(self.desde..=self.hasta).contains(&segundo) {
            return Donde::Mas;
        }
        let cual = if adelante {
            self.empiezan.iter().find(|t| **t > segundo + 0.15)
        } else {
            self.empiezan.iter().rfind(|t| **t < segundo - RECIEN)
        };
        match cual {
            Some(t) => Donde::En(*t),
            None if adelante && !self.entero => Donde::Mas,
            None if !adelante && self.desde > 0.0 => Donde::Mas,
            None if !adelante => Donde::En(0.0),
            None => Donde::Ninguna,
        }
    }
}

/// Escucha el trozo de `audio` que rodea a `segundo`. `adelante` dice hacia dónde interesa más.
///
/// # Errors
/// Si no se puede leer o tarda demasiado.
pub async fn escuchar(ffmpeg: &Path, audio: &Path, segundo: f64, adelante: bool) -> Result<Frases> {
    let archivo = {
        let audio = audio.to_owned();
        tokio::task::spawn_blocking(move || crate::dentro::abrir_suelto(&audio)).await??
    };
    let atras = if adelante { DEL_OTRO } else { TROZO - DEL_OTRO };
    let desde = (segundo - atras).max(0.0);
    let mut proceso = encerrado_con(ffmpeg, archivo, None, false)?
        .args(["-loglevel", "error", "-threads", "2"])
        .args(["-ss", &format!("{desde:.3}"), "-t", &TROZO.to_string()])
        .args(["-i", "fd:"])
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
        .args(["-ac", "1", "-ar", &MUESTREO.to_string()])
        .args(["-af", "highpass=f=120,lowpass=f=3400"])
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
    let salida = proceso.stdout.take().ok_or("sin sonido")?;
    let fuerza = tokio::time::timeout(PLAZO, medir(salida))
        .await
        .map_err(|_| "tarda demasiado en leerse")??;
    let dura = fuerza.len() as f64 / MOMENTOS as f64;
    Ok(Frases {
        desde,
        hasta: desde + dura,
        entero: dura < TROZO - 1.0,
        empiezan: tras_las_pausas(&fuerza)
            .into_iter()
            .map(|t| desde + t)
            .collect(),
    })
}

/// La fuerza de cada momento, en decibelios.
async fn medir(mut salida: impl AsyncRead + Unpin) -> Result<Vec<f32>> {
    const LARGO: usize = MUESTREO / MOMENTOS * 2;
    let mut fuerza = Vec::new();
    let mut momento = [0_u8; LARGO];
    let mut hay = 0;
    while fuerza.len() < (TROZO as usize + 1) * MOMENTOS {
        let leidos = salida.read(&mut momento[hay..]).await?;
        if leidos == 0 {
            break;
        }
        hay += leidos;
        if hay < LARGO {
            continue;
        }
        hay = 0;
        let suma: f32 = momento
            .as_chunks::<2>()
            .0
            .iter()
            .map(|m| (f32::from(i16::from_le_bytes(*m)) / 32_768.0).powi(2))
            .sum();
        fuerza.push(10.0 * (suma / (LARGO / 2) as f32).max(1e-9).log10());
    }
    Ok(fuerza)
}

/// Los segundos en los que se vuelve a hablar después de una pausa.
fn tras_las_pausas(fuerza: &[f32]) -> Vec<f64> {
    if fuerza.is_empty() {
        return Vec::new();
    }
    let mut orden = fuerza.to_vec();
    orden.sort_by(f32::total_cmp);
    let parte = |n: usize| orden[(orden.len() * n / 100).min(orden.len() - 1)];
    let (callado, hablando) = (parte(5), parte(85));
    if hablando - callado < DIFERENCIA {
        return Vec::new();
    }
    let tope = callado + (hablando - callado) * 0.4;
    let largo = (PAUSA * MOMENTOS as f64) as usize;
    let mut callados = 0;
    let mut empiezan = Vec::new();
    for (i, f) in fuerza.iter().enumerate() {
        if *f < tope {
            callados += 1;
            continue;
        }
        if callados >= largo {
            empiezan.push((i as f64 / MOMENTOS as f64 - MARGEN).max(0.0));
        }
        callados = 0;
    }
    empiezan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Habla y calla, por turnos, esos segundos cada vez.
    fn voz(turnos: &[f64]) -> Vec<f32> {
        turnos
            .iter()
            .enumerate()
            .flat_map(|(i, dura)| {
                let n = (dura * MOMENTOS as f64) as usize;
                // Al hablar también hay valles, entre sílaba y sílaba.
                (0..n).map(move |k| match (i % 2, k % 9) {
                    (0, 8) => -52.0,
                    (0, _) => -20.0,
                    _ => -58.0,
                })
            })
            .collect()
    }

    #[test]
    fn una_frase_empieza_detras_de_una_pausa_y_no_de_una_coma() {
        let empiezan = tras_las_pausas(&voz(&[3.0, 0.6, 2.0, 0.2, 2.0, 0.5, 3.0]));
        assert_eq!(empiezan.len(), 2, "{empiezan:?}");
        assert!((empiezan[0] - 3.52).abs() < 0.05, "{empiezan:?}");
        assert!((empiezan[1] - 8.22).abs() < 0.05, "{empiezan:?}");
    }

    #[test]
    fn donde_no_se_calla_nadie_no_hay_frases() {
        assert!(tras_las_pausas(&vec![-20.0; 900]).is_empty());
        assert!(tras_las_pausas(&[]).is_empty());
    }

    #[test]
    fn volver_es_a_la_que_suena_y_recien_empezada_a_la_de_antes() {
        let f = Frases {
            desde: 60.0,
            hasta: 150.0,
            entero: false,
            empiezan: vec![70.0, 80.0, 90.0],
        };
        assert_eq!(f.desde(86.0, false), Donde::En(80.0));
        assert_eq!(f.desde(80.5, false), Donde::En(70.0));
        assert_eq!(f.desde(80.5, true), Donde::En(90.0));
        // Donde no se ha escuchado, no se sabe.
        assert_eq!(f.desde(70.5, false), Donde::Mas);
        assert_eq!(f.desde(95.0, true), Donde::Mas);
        assert_eq!(f.desde(200.0, true), Donde::Mas);
        let fin = Frases {
            desde: 0.0,
            entero: true,
            ..f
        };
        assert_eq!(fin.desde(95.0, true), Donde::Ninguna);
        assert_eq!(fin.desde(65.0, false), Donde::En(0.0));
    }
}

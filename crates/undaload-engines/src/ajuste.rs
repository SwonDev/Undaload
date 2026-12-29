//! Pone a su hora unos subtítulos: compara cuándo se habla en el vídeo con cuándo hay algo escrito.
//!
//! Del sonido se saca solo cuánta fuerza hay a cada momento en los tonos de la voz. Los subtítulos se deslizan por
//! encima, también algo más deprisa y más despacio (una copia de la tele va a 25 imágenes por segundo y el cine a
//! 24), y se busca dónde encajan mejor. Si no hay un sitio que destaque, no se toca nada. No sale nada del Mac.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _};

use crate::Result;
use crate::componentes::{Componente, GestorComponentes};
use crate::convertir::encerrado_con;
use crate::procesos::Testigo;

const MUESTREO: usize = 8_000;
/// Momentos por segundo.
const MOMENTOS: usize = 20;
/// Cada momento se compara con lo que suena alrededor: así una música de fondo no parece una voz.
const ALREDEDOR: usize = 10 * MOMENTOS;
/// Hasta dónde se buscan, en segundos, antes y después.
const LEJOS: f64 = 90.0;
/// Lo que se separa el mejor sitio de los demás para fiarse, en desviaciones típicas.
const DESTACA: f64 = 6.0;
/// Con menos frases no hay con qué comparar.
const MINIMO: usize = 12;
/// Menos que esto no se nota.
const NADA: f64 = 0.15;
/// Nada dura más que esto.
const MAX_SEGUNDOS: usize = 8 * 3_600;
const PLAZO: Duration = Duration::from_secs(300);
/// A cuántas imágenes por segundo pudo ir la copia de la que salieron, entre a cuántas va esta.
const RITMOS: [f64; 7] = [
    1.0,
    1.001,
    1.0 / 1.001,
    25.0 / 24.0,
    24.0 / 25.0,
    25.0 / 23.976,
    23.976 / 25.0,
];

/// Lo que hay que hacerles para que vayan a su hora.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ajuste {
    /// Por cuánto se multiplica cada hora.
    pub ritmo: f64,
    /// Lo que se retrasan después, en segundos.
    pub segundos: f64,
}

impl Ajuste {
    /// Ya iban a su hora.
    #[must_use]
    pub fn nada(self) -> bool {
        self.ritmo == 1.0 && self.segundos.abs() < NADA
    }
}

/// Busca cómo ponerlos a su hora. Sin nada, no se ha podido saber y es mejor no tocarlos.
///
/// # Errors
/// Si no está el conversor o no se puede leer el sonido.
pub async fn buscar(
    video: &Path,
    texto: &str,
    componentes: &GestorComponentes,
    prisa: bool,
) -> Result<Option<Ajuste>> {
    let frases = frases(texto);
    if frases.len() < MINIMO {
        return Ok(None);
    }
    let conversor = componentes
        .detectar(Componente::Conversor)
        .ok_or("falta el conversor")?;
    let fuerza = escuchar(&conversor.ruta, video, prisa).await?;
    Ok(tokio::task::spawn_blocking(move || encajar(&fuerza, &frases)).await?)
}

/// La fuerza de la voz en cada momento.
async fn escuchar(ffmpeg: &Path, video: &Path, prisa: bool) -> Result<Vec<f32>> {
    let suelto = video.to_owned();
    let archivo =
        tokio::task::spawn_blocking(move || crate::dentro::abrir_suelto(&suelto)).await??;
    let mut proceso = encerrado_con(ffmpeg, archivo, None, !prisa)?
        .args(["-loglevel", "error", "-threads", "2", "-i", "fd:"])
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
        .args(["-ac", "1", "-ar", &MUESTREO.to_string()])
        .args(["-af", "highpass=f=250,lowpass=f=3000"])
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
    let salida = proceso.stdout.take().ok_or("sin sonido")?;
    let fuerza = tokio::time::timeout(PLAZO, medir(salida))
        .await
        .map_err(|_| "tarda demasiado en leerse")??;
    if fuerza.is_empty() {
        return Err("no suena nada".into());
    }
    Ok(fuerza)
}

async fn medir(mut salida: impl AsyncRead + Unpin) -> Result<Vec<f32>> {
    const LARGO: usize = MUESTREO / MOMENTOS * 2;
    let mut fuerza = Vec::new();
    let mut momento = [0_u8; LARGO];
    let mut hay = 0;
    loop {
        let leidos = salida.read(&mut momento[hay..]).await?;
        if leidos == 0 {
            return Ok(fuerza);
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
        fuerza.push((suma / (LARGO / 2) as f32).sqrt());
        if fuerza.len() > MAX_SEGUNDOS * MOMENTOS {
            return Err("es demasiado largo".into());
        }
    }
}

/// La huella con la que se reconoce un vídeo.
///
/// # Errors
/// Si no se puede leer o es demasiado pequeño.
pub fn huella(video: &Path) -> Result<String> {
    let mut archivo = crate::dentro::abrir_suelto(video)?;
    Ok(undaload_sources::subtitulos::huella(&mut archivo)?)
}

/// Deja unos subtítulos junto a su vídeo, con su mismo nombre y su idioma, sin pisar ninguno.
///
/// # Errors
/// Si no se puede escribir en esa carpeta o ya hay demasiados.
pub fn guardar_al_lado(
    video: &Path,
    idioma: &str,
    extension: &str,
    texto: &str,
) -> Result<PathBuf> {
    let base = video.file_stem().ok_or("no tiene nombre")?;
    for n in 1..=20 {
        let mut nombre = base.to_owned();
        nombre.push(format!(".{idioma}"));
        if n > 1 {
            nombre.push(format!(".{n}"));
        }
        nombre.push(format!(".{extension}"));
        let ruta = video.with_file_name(nombre);
        match std::fs::File::create_new(&ruta) {
            Ok(mut archivo) => {
                if let Err(e) = archivo.write_all(texto.as_bytes()) {
                    // A medias no sirve de nada, y es de ahora mismo.
                    let _ = std::fs::remove_file(&ruta);
                    return Err(e.into());
                }
                return Ok(ruta);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err("ya hay muchos subtítulos junto a ese vídeo".into())
}

/// Dónde encajan mejor las frases, si hay un sitio que destaque.
fn encajar(fuerza: &[f32], frases: &[(f64, f64)]) -> Option<Ajuste> {
    // Lo que sube y baja respecto a lo de alrededor, acotado: un disparo no vale por diez palabras.
    let log: Vec<f64> = fuerza.iter().map(|f| f64::from(f.max(1e-4)).ln()).collect();
    let sumas = acumular(log.iter().copied());
    let cuadrados = acumular(log.iter().map(|x| x * x));
    let voz = acumular(log.iter().enumerate().map(|(i, x)| {
        let (de, a) = (i.saturating_sub(ALREDEDOR), (i + ALREDEDOR).min(log.len()));
        let n = (a - de) as f64;
        let media = (sumas[a] - sumas[de]) / n;
        let desvio = ((cuadrados[a] - cuadrados[de]) / n - media * media)
            .max(0.0)
            .sqrt();
        ((x - media) / desvio.max(0.25)).clamp(-2.0, 2.0)
    }));
    let hasta = |segundo: f64| {
        let i = (segundo * MOMENTOS as f64).round();
        voz[(i.max(0.0) as usize).min(voz.len() - 1)]
    };
    let pasos = (LEJOS * MOMENTOS as f64) as i32;
    let mut notas = Vec::with_capacity(RITMOS.len() * (2 * pasos as usize + 1));
    for ritmo in RITMOS {
        for paso in -pasos..=pasos {
            let corre = f64::from(paso) / MOMENTOS as f64;
            let nota: f64 = frases
                .iter()
                .map(|(de, a)| hasta(a * ritmo + corre) - hasta(de * ritmo + corre))
                .sum();
            notas.push((nota, ritmo, corre));
        }
    }
    let n = notas.len() as f64;
    let media = notas.iter().map(|x| x.0).sum::<f64>() / n;
    let desvio = (notas.iter().map(|x| (x.0 - media).powi(2)).sum::<f64>() / n).sqrt();
    let &(mejor, ritmo, segundos) = notas.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    // A igualdad, tal como están: cambiarles el ritmo tiene que ganarse.
    let (mejor, ritmo, segundos) = notas
        .iter()
        .filter(|x| x.1 == 1.0 && x.0 >= mejor * 0.985)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .copied()
        .unwrap_or((mejor, ritmo, segundos));
    let destaca = (mejor - media) / desvio.max(1e-9);
    (destaca >= DESTACA).then_some(Ajuste { ritmo, segundos })
}

/// Cuánto suman los que van antes de cada uno.
fn acumular(valores: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut suma = 0.0;
    std::iter::once(0.0)
        .chain(valores.map(|v| {
            suma += v;
            suma
        }))
        .collect()
}

/// Desde cuándo y hasta cuándo se ve cada frase.
fn frases(texto: &str) -> Vec<(f64, f64)> {
    let mut frases = Vec::new();
    por_horas(texto, |de, a| {
        if a > de && a - de < 30.0 {
            frases.push((de, a));
        }
        None
    });
    frases
}

/// Los mismos, con cada hora cambiada.
#[must_use]
pub fn mover(texto: &str, a: Ajuste) -> String {
    let en = |t: f64| (t * a.ritmo + a.segundos).max(0.0);
    por_horas(texto, |de, hasta| Some((en(de), en(hasta))))
}

/// Recorre las líneas que llevan la hora de una frase, en SRT, en WebVTT o en ASS, y las cambia si se dice cómo.
/// Lo demás queda como estaba.
fn por_horas(texto: &str, mut cambia: impl FnMut(f64, f64) -> Option<(f64, f64)>) -> String {
    let mut sale = String::with_capacity(texto.len());
    for linea in texto.split_inclusive('\n') {
        sale.push_str(&una(linea, &mut cambia).unwrap_or_else(|| linea.to_owned()));
    }
    sale
}

fn una(linea: &str, cambia: &mut impl FnMut(f64, f64) -> Option<(f64, f64)>) -> Option<String> {
    if let Some((de, resto)) = linea.split_once("-->") {
        // Detrás de la segunda hora, WebVTT puede decir dónde va.
        let sangria = resto.len() - resto.trim_start().len();
        let resto = &resto[sangria..];
        let fin = resto
            .find(|c: char| c.is_whitespace())
            .unwrap_or(resto.len());
        let (hasta, cola) = resto.split_at(fin);
        let coma = de.contains(',');
        let (de, hasta) = cambia(leer(de)?, leer(hasta)?)?;
        return Some(format!(
            "{} --> {}{cola}",
            escribir(de, coma, 3),
            escribir(hasta, coma, 3)
        ));
    }
    let resto = linea.strip_prefix("Dialogue:")?;
    let mut campos = resto.splitn(4, ',');
    let (capa, de, hasta, cola) = (
        campos.next()?,
        campos.next()?,
        campos.next()?,
        campos.next()?,
    );
    let (de, hasta) = cambia(leer(de)?, leer(hasta)?)?;
    Some(format!(
        "Dialogue:{capa},{},{},{cola}",
        escribir(de, false, 2),
        escribir(hasta, false, 2)
    ))
}

/// «01:02:03,450», «02:03.450» o «1:02:03.45».
fn leer(hora: &str) -> Option<f64> {
    let hora = hora.trim().replace(',', ".");
    let mut total = 0.0;
    let mut partes = 0;
    for parte in hora.split(':') {
        let n: f64 = parte.trim().parse().ok()?;
        if !(0.0..1e6).contains(&n) {
            return None;
        }
        total = total * 60.0 + n;
        partes += 1;
    }
    (2..=3).contains(&partes).then_some(total)
}

fn escribir(segundos: f64, coma: bool, cifras: u32) -> String {
    let parte = 10_u64.pow(cifras);
    let total = (segundos * parte as f64).round() as u64;
    let (s, resto) = (total / parte, total % parte);
    let punto = if coma { ',' } else { '.' };
    let ancho = cifras as usize;
    let horas = s / 3_600;
    let (minutos, s) = (s / 60 % 60, s % 60);
    if cifras == 2 {
        format!("{horas}:{minutos:02}:{s:02}{punto}{resto:0ancho$}")
    } else {
        format!("{horas:02}:{minutos:02}:{s:02}{punto}{resto:0ancho$}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\n00:00:01,000 --> 00:00:02,500\nHola --> no es una hora\n\n2\n01:00:00,040 --> 01:00:02,000\nAdiós\n";

    #[test]
    fn se_mueven_las_horas_y_nada_mas() {
        let a = Ajuste {
            ritmo: 1.0,
            segundos: 1.25,
        };
        let movido = mover(SRT, a);
        assert!(movido.contains("00:00:02,250 --> 00:00:03,750\nHola --> no es una hora\n"));
        assert!(movido.contains("01:00:01,290 --> 01:00:03,250"));
        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.000 align:start\nHola\n";
        assert!(mover(vtt, a).contains("00:00:02.250 --> 00:00:03.250 align:start\n"));
        let ass = "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hola, ¿qué?\n";
        assert!(
            mover(ass, a).contains("Dialogue: 0,0:00:02.25,0:00:03.25,Default,,0,0,0,,Hola, ¿qué?")
        );
        // Antes del principio no hay nada.
        let antes = Ajuste {
            ritmo: 1.0,
            segundos: -5.0,
        };
        assert!(mover(SRT, antes).starts_with("1\n00:00:00,000 --> 00:00:00,000"));
        assert_eq!(frases(SRT).len(), 2);
    }

    /// Frases y silencios de largos que no se repiten, con otros ruidos entre medias.
    fn escena(n: usize) -> (Vec<f32>, Vec<(f64, f64)>) {
        let mut azar = 99_u64;
        let mut uno = || {
            azar ^= azar << 13;
            azar ^= azar >> 7;
            azar ^= azar << 17;
            (azar % 10_000) as f64 / 10_000.0
        };
        let (mut t, mut frases) = (100.0, Vec::new());
        for _ in 0..n {
            let dura = 0.8 + 3.0 * uno();
            frases.push((t, t + dura));
            t += dura + 0.3 + 6.0 * uno() * uno();
        }
        let fuerza = (0..((t + 100.0) * MOMENTOS as f64) as usize)
            .map(|i| {
                let t = i as f64 / MOMENTOS as f64;
                let habla = frases.iter().any(|(de, a)| (*de..*a).contains(&t));
                let ruido = 0.02 + 0.05 * uno() * uno();
                (ruido + if habla { 0.02 + 0.12 * uno() } else { 0.0 }) as f32
            })
            .collect();
        (fuerza, frases)
    }

    #[test]
    fn encuentra_lo_que_van_corridos_y_a_que_ritmo() {
        let (fuerza, frases) = escena(300);
        let en = |ritmo: f64, segundos: f64| -> Vec<(f64, f64)> {
            let f = |t: f64| (t - segundos) / ritmo;
            frases.iter().map(|(de, a)| (f(*de), f(*a))).collect()
        };
        for (ritmo, segundos) in [(1.0, 0.0), (1.0, -7.3), (1.0, 41.5), (25.0 / 23.976, 3.0)] {
            let a = encajar(&fuerza, &en(ritmo, segundos)).expect("destaca");
            assert!((a.ritmo - ritmo).abs() < 0.002, "{a:?} y era {ritmo}");
            assert!(
                (a.segundos - segundos).abs() < 0.4,
                "{a:?} y era {segundos}"
            );
        }
        assert!(encajar(&fuerza, &frases).is_some_and(Ajuste::nada));
    }

    #[test]
    fn unos_antiguos_conservan_sus_tildes_al_cambiar_de_ritmo() {
        let latino = b"1\r\n00:00:10,000 --> 00:00:12,000\r\n\xbfQu\xe9 ma\xf1ana?\r\n";
        let (texto, _) = undaload_sources::subtitulos::comprobar(latino).expect("vale");
        let a = Ajuste {
            ritmo: 1.5,
            segundos: 0.0,
        };
        let queda = "1\n00:00:15,000 --> 00:00:18,000\n¿Qué mañana?\n";
        assert_eq!(mover(&texto, a), queda);
    }

    #[test]
    fn se_dejan_junto_al_video_sin_pisar_ninguno() {
        let carpeta = std::env::temp_dir().join(format!("undaload-ajuste-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let video = carpeta.join("Silo.S01E01.mkv");
        let uno = guardar_al_lado(&video, "es", "srt", SRT).expect("uno");
        let dos = guardar_al_lado(&video, "es", "srt", "otro").expect("dos");
        assert_eq!(uno, carpeta.join("Silo.S01E01.es.srt"));
        assert_eq!(dos, carpeta.join("Silo.S01E01.es.2.srt"));
        assert_eq!(std::fs::read_to_string(&uno).expect("lee"), SRT);
        std::fs::remove_dir_all(carpeta).expect("limpia");
    }

    /// `UNDALOAD_FFMPEG_DATOS=carpeta UNDALOAD_MUESTRAS=/tmp/m cargo test -p undaload-engines una_voz -- --ignored`
    #[tokio::test]
    #[ignore = "necesita el conversor instalado en UNDALOAD_FFMPEG_DATOS y las muestras de scripts/muestras-de-video.sh"]
    async fn una_voz_de_verdad() {
        let carpeta = |que| PathBuf::from(std::env::var_os(que).expect("carpeta"));
        let g = GestorComponentes::nuevo(carpeta("UNDALOAD_FFMPEG_DATOS")).solo_en_carpeta(true);
        let video = carpeta("UNDALOAD_MUESTRAS").join("hablado.mkv");
        let suyos = std::fs::read_to_string(video.with_extension("srt")).expect("los suyos");
        for (ritmo, segundos) in [(1.0, 0.0), (1.0, 6.4), (1.0, -11.0), (25.0 / 23.976, 2.0)] {
            // Se estropean al revés de como hay que arreglarlos.
            let malos = mover(
                &suyos,
                Ajuste {
                    ritmo: 1.0 / ritmo,
                    segundos: -segundos / ritmo,
                },
            );
            let a = buscar(&video, &malos, &g, true).await.expect("se oye");
            let arreglados = mover(&malos, a.expect("destaca"));
            for (bien, queda) in frases(&suyos).iter().zip(frases(&arreglados)) {
                assert!(
                    (bien.0 - queda.0).abs() < 0.5,
                    "{a:?}: {bien:?} y queda {queda:?}"
                );
            }
        }
    }

    #[test]
    fn los_de_otra_pelicula_no_se_tocan() {
        let (fuerza, _) = escena(300);
        let otra: Vec<(f64, f64)> = (0..250)
            .map(|i| f64::from(i) * 5.1 + 60.0 + f64::from(i * i % 17) / 5.0)
            .map(|t| (t, t + 2.0))
            .collect();
        assert_eq!(encajar(&fuerza, &otra), None);
    }
}

//! Si un archivo está entero, leyéndolo de principio a fin. No se cambia ni se recodifica nada, así que tarda lo que tarda el
//! disco en leerlo.
//!
//! Se ve lo que se ve así: que le falta el final, que tiene un hueco sin descargar o que no cuadra la suma que lleva
//! dentro. Un vídeo con un dato suelto cambiado se da por bueno: eso solo se notaría viéndolo.

use std::io::Read as _;
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::io::{AsyncBufReadExt as _, BufReader};

use crate::Result;
use crate::abridor::{self, Abridor};
use crate::componentes::GestorComponentes;
use crate::convertir::encerrado_con;
use crate::dentro;
use crate::fallos::causa;
use crate::formatos::{self, Familia};
use crate::ordenar::extension;
use crate::tecnica;

/// Un hueco así de grande no lo lleva nada comprimido: es lo que no llegó a descargarse.
const HUECO: usize = 1 << 20;
/// Los que van sin comprimir: su silencio son ceros.
const SIN_COMPRIMIR: [&str; 9] = [
    "wav", "wave", "aif", "aiff", "aifc", "caf", "w64", "pcm", "au",
];
/// Lo que se queja el conversor cuando el envase está roto. Lo demás que dice pasa también con uno sano: el principio de
/// una emisión grabada, o lo que lleva pegado detrás una canción.
const ROTO: [&str; 5] = [
    "File ended prematurely",
    "invalid as first byte of an EBML",
    "Invalid NAL unit size",
    "partial file",
    "Truncat",
];

/// Lo que se ha visto de uno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Visto {
    /// Se ha leído entero y no tiene nada roto a la vista.
    Bien,
    /// Está mal, y qué le pasa.
    Roto(String),
    /// No se puede saber.
    NoSeSabe,
}

/// Cómo se comprueba uno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Manera {
    /// Lo lee el conversor.
    Suena,
    /// Lleva la suma de cada archivo de dentro.
    Paquete,
    /// Acaba con esto.
    Final(&'static [u8]),
}

impl Manera {
    fn de(ruta: &Path) -> Option<Self> {
        let suya = extension(ruta);
        let paquete = || {
            [
                "epub", "cbz", "cbr", "cb7", "docx", "xlsx", "pptx", "odt", "ods", "odp",
            ]
            .contains(&suya.as_str())
                || formatos::es(&suya, &[Familia::Comprimido])
                    && crate::descomprimir::es_comprimido(ruta)
        };
        Some(match suya.as_str() {
            "jpg" | "jpeg" => Self::Final(b"\xff\xd9"),
            "png" => Self::Final(b"IEND"),
            "pdf" => Self::Final(b"%%EOF"),
            _ if formatos::es(&suya, &[Familia::Video, Familia::Musica]) => Self::Suena,
            _ if paquete() => Self::Paquete,
            _ => return None,
        })
    }
}

/// ¿Se puede comprobar, por su nombre?
#[must_use]
pub fn se_puede(ruta: &Path) -> bool {
    Manera::de(ruta).is_some()
}

/// Lo lee entero y dice cómo está. `avance` recibe de 0 a 1; con `parar`, se deja.
pub async fn mirar(
    ruta: &Path,
    componentes: Option<&GestorComponentes>,
    parar: &Arc<AtomicBool>,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Visto {
    let Some(manera) = Manera::de(ruta) else {
        return Visto::NoSeSabe;
    };
    let (suya, parada) = (ruta.to_owned(), Arc::clone(parar));
    if manera == Manera::Paquete {
        let leido = tokio::task::spawn_blocking(move || por_su_suma(&suya, &parada)).await;
        return leido.unwrap_or(Visto::NoSeSabe);
    }
    let leido = tokio::task::spawn_blocking(move || por_fuera(&suya, manera, &parada)).await;
    match leido {
        Ok(Visto::Bien) if manera == Manera::Suena => {}
        Ok(visto) => return visto,
        Err(_) => return Visto::NoSeSabe,
    }
    avance(0.5);
    let Some(componentes) = componentes else {
        return Visto::NoSeSabe;
    };
    // Lo que no se ha podido mirar no está roto: solo no se sabe.
    por_dentro(ruta, componentes, avance)
        .await
        .unwrap_or(Visto::NoSeSabe)
}

fn por_su_suma(ruta: &Path, parar: &AtomicBool) -> Visto {
    let siete_zip = abridor::siete_zip();
    let fin = Abridor::nuevo(ruta, siete_zip.as_deref()).and_then(|a| a.entero(parar));
    match fin.map_err(|e| abridor::para_la_persona(&e)) {
        Ok(()) => Visto::Bien,
        Err(e) if e.starts_with(abridor::FALTAN) || e.contains("está dañado") => Visto::Roto(e),
        Err(_) => Visto::NoSeSabe,
    }
}

/// Sin entender lo que lleva: que no esté vacío, que no tenga huecos y que acabe como tiene que acabar.
fn por_fuera(ruta: &Path, manera: Manera, parar: &AtomicBool) -> Visto {
    let mirar = || -> Result<Visto> {
        let mut archivo = dentro::abrir_suelto(ruta)?;
        let mide = archivo.metadata()?.len();
        if mide == 0 {
            return Ok(Visto::Roto("está vacío".to_owned()));
        }
        if let Manera::Final(marca) = manera
            && !acaba_en(&archivo, mide, marca)?
        {
            return Ok(Visto::Roto("le falta el final".to_owned()));
        }
        if SIN_COMPRIMIR.contains(&extension(ruta).as_str()) {
            return Ok(Visto::Bien);
        }
        let mut trozo = vec![0; HUECO];
        loop {
            if parar.load(Ordering::Relaxed) {
                return Ok(Visto::NoSeSabe);
            }
            match archivo.read_exact(&mut trozo) {
                Ok(()) if trozo.iter().all(|b| *b == 0) => {
                    return Ok(Visto::Roto(
                        "le falta un trozo: tiene un hueco vacío dentro".to_owned(),
                    ));
                }
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(Visto::Bien),
                // El disco no lo da entero.
                Err(e) => {
                    return Ok(Visto::Roto(tf!(
                        "el disco no deja leerlo entero: {}",
                        causa(&e)
                    )));
                }
            }
        }
    };
    mirar().unwrap_or(Visto::NoSeSabe)
}

/// ¿Lleva esa marca hacia el final? Detrás puede ir algo más: el vídeo de una foto en movimiento, o lo que añade quien lo
/// firma.
fn acaba_en(archivo: &std::fs::File, mide: u64, marca: &[u8]) -> std::io::Result<bool> {
    let mut fin = mide;
    let mut trozo = vec![0; HUECO];
    // Uno pisa al siguiente lo que mide la marca, por si cae en medio.
    while fin > 0 {
        let desde = fin.saturating_sub(HUECO as u64);
        let hay = &mut trozo[..(fin - desde) as usize];
        archivo.read_exact_at(hay, desde)?;
        if hay.windows(marca.len()).any(|v| v == marca) {
            return Ok(true);
        }
        if desde == 0 {
            break;
        }
        fin = desde + marca.len() as u64 - 1;
    }
    Ok(false)
}

/// Lo que dice el conversor al pasar por todo lo que lleva, sin descodificarlo.
async fn por_dentro(
    ruta: &Path,
    componentes: &GestorComponentes,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<Visto> {
    let ffmpeg = componentes.asegurar_conversor(&|_, _| {}).await?;
    let dura = match tecnica::mirar(ruta, componentes).await {
        Ok(t) => t.segundos,
        Err(e) if e.to_string().contains("no es un vídeo") => {
            return Ok(Visto::Roto(
                "no se puede leer lo que lleva dentro".to_owned(),
            ));
        }
        Err(e) => return Err(e),
    };
    con_el_conversor(&ffmpeg, ruta, dura, avance).await
}

async fn con_el_conversor(
    ffmpeg: &Path,
    ruta: &Path,
    dura: Option<f64>,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<Visto> {
    let suelto = ruta.to_owned();
    let archivo = tokio::task::spawn_blocking(move || dentro::abrir_suelto(&suelto)).await??;
    let mut proceso = encerrado_con(ffmpeg, archivo, None, true)?
        .args([
            "-v",
            "error",
            "-nostats",
            "-progress",
            "pipe:1",
            "-i",
            "fd:",
        ])
        .args([
            "-map", "0:V?", "-map", "0:a?", "-c", "copy", "-f", "null", "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let quejas = proceso.stderr.take().ok_or("sin quejas")?;
    let roto = tokio::spawn(async move {
        let mut lineas = BufReader::new(quejas).lines();
        let mut roto = false;
        // Se lee todo aunque ya se sepa: sin nadie que lo lea, el conversor se pararía.
        while let Ok(Some(l)) = lineas.next_line().await {
            roto |= ROTO.iter().any(|r| l.contains(r));
        }
        roto
    });
    let mut leido = 0.0_f64;
    let mut lineas = BufReader::new(proceso.stdout.take().ok_or("sin avance")?).lines();
    while let Some(linea) = lineas.next_line().await? {
        let segundos = linea.strip_prefix("out_time_us=");
        if let Some(us) = segundos.and_then(|n| n.trim().parse::<f64>().ok()) {
            leido = us / 1e6;
            if let Some(dura) = dura.filter(|d| *d > 0.0) {
                avance((0.5 + leido / dura / 2.0).clamp(0.5, 1.0) as f32);
            }
        }
    }
    let bien = proceso.wait().await?.success();
    let roto = roto.await?;
    if let Some(dura) = dura.filter(|d| leido > 0.0 && se_acaba_antes(leido, *d)) {
        return Ok(Visto::Roto(tf!(
            "se acaba antes de tiempo: en {} de {}",
            reloj(leido),
            reloj(dura)
        )));
    }
    if roto {
        return Ok(Visto::Roto("tiene trozos estropeados".to_owned()));
    }
    // Que el conversor no pueda con él no dice que esté roto: con una emisión que empieza a medias, a veces ni arranca.
    Ok(if bien && leido > 0.0 {
        Visto::Bien
    } else {
        Visto::NoSeSabe
    })
}

/// El sonido y la imagen no acaban a la vez, y lo que dice durar va redondeado: por un poco no cuenta.
fn se_acaba_antes(leido: f64, dura: f64) -> bool {
    dura - leido > (dura * 0.02).max(2.0)
}

/// «1:05:30».
fn reloj(segundos: f64) -> String {
    let s = segundos as u64;
    let (h, m, s) = (s / 3_600, s % 3_600 / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn base(que: &str) -> PathBuf {
        let b = std::env::temp_dir().join(format!("undaload-enteros-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("carpeta");
        b.canonicalize().expect("carpeta")
    }

    async fn de(ruta: &Path) -> Visto {
        mirar(ruta, None, &Arc::default(), &|_| {}).await
    }

    fn roto(v: &Visto, dice: &str) -> bool {
        matches!(v, Visto::Roto(por) if por.contains(dice))
    }

    #[tokio::test]
    async fn a_una_foto_y_a_un_pdf_se_les_nota_que_les_falta_algo() {
        let b = base("final");
        let poner = |nombre: &str, dentro: &[u8]| {
            let ruta = b.join(nombre);
            std::fs::write(&ruta, dentro).expect("archivo");
            ruta
        };
        let mut foto = b"\xff\xd8foto".repeat(1000);
        let cortada = poner("cortada.jpg", &foto);
        foto.extend(b"\xff\xd9y el v\xc3\xaddeo que lleva detr\xc3\xa1s");
        assert_eq!(de(&poner("foto.jpg", &foto)).await, Visto::Bien);
        assert!(roto(&de(&cortada).await, "final"));
        assert!(roto(&de(&poner("nada.pdf", b"")).await, "vacío"));
        let mut hueco = vec![7; HUECO];
        hueco.extend(vec![0; 2 * HUECO]);
        hueco.extend(b"%%EOF");
        assert!(roto(&de(&poner("hueco.pdf", &hueco)).await, "hueco"));
        // De lo que no se sabe comprobar no se dice nada.
        assert_eq!(de(&poner("nota.txt", b"hola")).await, Visto::NoSeSabe);
        assert!(!se_puede(Path::new("nota.txt")) && se_puede(Path::new("A.MKV")));
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn la_marca_se_encuentra_aunque_caiga_entre_dos_trozos() {
        let b = base("marca");
        let ruta = b.join("a");
        let mut dentro = vec![1; 10];
        dentro.extend(b"%%EOF");
        // Justo donde se parten.
        dentro.extend(vec![1; HUECO - 2]);
        std::fs::write(&ruta, &dentro).expect("archivo");
        let archivo = std::fs::File::open(&ruta).expect("archivo");
        assert!(acaba_en(&archivo, dentro.len() as u64, b"%%EOF").expect("se lee"));
        assert!(!acaba_en(&archivo, dentro.len() as u64, b"IEND").expect("se lee"));
        let _ = std::fs::remove_dir_all(b);
    }

    #[tokio::test]
    async fn de_un_comprimido_cuadran_las_sumas_o_no() {
        let b = base("suma");
        std::fs::write(
            b.join("dentro.bin"),
            (0..=255_u8).cycle().take(300_000).collect::<Vec<_>>(),
        )
        .expect("archivo");
        let ruta = b.join("a.zip");
        let hecho = std::process::Command::new("/usr/bin/zip")
            .args(["-q", "-0", "a.zip", "dentro.bin"])
            .current_dir(&b)
            .status()
            .expect("zip");
        assert!(hecho.success());
        assert_eq!(de(&ruta).await, Visto::Bien);
        let mut roto = std::fs::read(&ruta).expect("leer");
        roto[150_000] ^= 0xff;
        std::fs::write(&ruta, &roto).expect("romper");
        assert!(matches!(de(&ruta).await, Visto::Roto(_)));
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn por_un_poco_no_se_acaba_antes() {
        assert!(!se_acaba_antes(5_398.0, 5_400.0));
        assert!(!se_acaba_antes(9.4, 10.0));
        assert!(se_acaba_antes(3_000.0, 5_400.0));
    }

    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines un_video_cortado -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn un_video_cortado_se_nota_y_uno_sano_no() {
        let ffmpeg = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG"));
        let b = base("video");
        for nombre in ["a.mkv", "a.ts"] {
            let sano = b.join(nombre);
            let fin = std::process::Command::new(&ffmpeg)
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x240:duration=20",
                ])
                .args(["-c:v", "libx264", "-preset", "ultrafast"])
                .arg(&sano)
                .status()
                .expect("ffmpeg");
            assert!(fin.success());
            let de = async |r: &Path| con_el_conversor(&ffmpeg, r, Some(20.0), &|_| {}).await;
            assert_eq!(de(&sano).await.expect("sano"), Visto::Bien, "{nombre}");
            let entero = std::fs::read(&sano).expect("leer");
            let medio = b.join(format!("medio-{nombre}"));
            std::fs::write(&medio, &entero[..entero.len() / 2]).expect("cortar");
            assert!(
                matches!(de(&medio).await.expect("cortado"), Visto::Roto(_)),
                "{nombre}"
            );
        }
        let _ = std::fs::remove_dir_all(b);
    }
}

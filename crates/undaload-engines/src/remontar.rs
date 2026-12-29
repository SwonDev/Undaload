//! Arreglar un vídeo que no se abre: se vuelve a montar con lo que aún se pueda leer y queda en un archivo nuevo, a su
//! lado. El original no se toca.
//!
//! Primero solo cambia el envase, sin recodificar nada: basta si el índice está roto, el archivo es de otra clase que la
//! que dice su nombre o tiene trozos ilegibles. Si así no se ve, se hace la imagen de nuevo.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::Result;
use crate::componentes::{Componente, EstadoComponente, GestorComponentes};
use crate::convertir::{Entrada, Trabajo, correr, encerrado};
use crate::dentro;
use crate::fallos::{Sirve, con_arreglo};
use crate::sacar;
use crate::salud::{self, CausaFallo, ESPACIO_MINIMO_BYTES};
use crate::sin_hdr;
use crate::tecnica::{self, Luz, Tecnica};

/// Lo que se espera a que lo arreglado enseñe algo.
const QUE_SE_VEA: Duration = Duration::from_secs(60);
/// Bits por segundo de la imagen y del sonido, si hay que hacerlos de nuevo.
const DE_NUEVO: f64 = 12_000_000.0;

/// Arregla el vídeo de `ruta` y deja la copia en `donde`. Con `de_nuevo` se hace la imagen otra vez desde el principio: el
/// envase estaba bien y volver a montarlo daría lo mismo. `avance` recibe de 0 a 1. Si se suelta a medias, no queda nada.
///
/// # Errors
/// Si no queda nada que se pueda leer, no cabe o el conversor no puede con él.
pub async fn arreglar(
    ruta: &Path,
    donde: &Path,
    de_nuevo: bool,
    componentes: Option<&GestorComponentes>,
    avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<PathBuf> {
    let ffmpeg = componentes
        .ok_or("falta el conversor")?
        .asegurar_conversor(avisar)
        .await?;
    arreglar_con(&ffmpeg, ruta, donde, de_nuevo, avance).await
}

async fn arreglar_con(
    ffmpeg: &Path,
    ruta: &Path,
    donde: &Path,
    de_nuevo: bool,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<PathBuf> {
    let pesa = ruta.metadata()?.len();
    let (t, dicho) = tecnica::mirar_a_fondo(ffmpeg, abrir(ruta).await?).await?;
    if t.imagen.is_none() {
        return Err(con_arreglo(Sirve::OtraCopia, que_le_pasa(&t, &dicho)));
    }
    let trabajo = Trabajo::nuevo(donde)?;
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let nombre = tf!("{base} (arreglado).mkv");
    let hecho = trabajo.0.join("arreglado.mkv");
    let mut visto = false;
    if !de_nuevo {
        cabe(donde, pesa)?;
        let montado = correr(
            ffmpeg,
            abrir(ruta).await?,
            None,
            Entrada::Danada,
            &tal_cual(&t),
            t.segundos,
            &trabajo.0,
            &hecho,
            avance,
        )
        .await;
        visto = montado.is_ok() && se_ve(ffmpeg, &hecho).await;
    }
    if !visto {
        let _ = std::fs::remove_file(&hecho);
        cabe(
            donde,
            t.segundos.map_or(pesa, |s| (s * DE_NUEVO / 8.0) as u64),
        )?;
        let luz = t.imagen.as_ref().map(|i| i.luz);
        correr(
            ffmpeg,
            abrir(ruta).await?,
            luz.filter(|l| *l == Luz::DolbySola),
            Entrada::Danada,
            &otra_vez(&t),
            t.segundos,
            &trabajo.0,
            &hecho,
            avance,
        )
        .await?;
        if !se_ve(ffmpeg, &hecho).await {
            return Err(con_arreglo(
                Sirve::OtraCopia,
                "queda tan poco del vídeo que no llega a verse",
            ));
        }
    }
    Ok(crate::biblioteca::mover_a_libre(&hecho, donde, &nombre)?)
}

async fn abrir(ruta: &Path) -> Result<std::fs::File> {
    let suelto = ruta.to_owned();
    tokio::task::spawn_blocking(move || dentro::abrir_suelto(&suelto)).await?
}

fn cabe(donde: &Path, hace_falta: u64) -> Result<()> {
    let hace_falta = hace_falta.saturating_add(ESPACIO_MINIMO_BYTES);
    match salud::espacio_libre_bytes(donde) {
        Some(libre) if libre < hace_falta => Err(CausaFallo::DiscoLleno
            .mensaje_puntual(Some(hace_falta))
            .into()),
        _ => Ok(()),
    }
}

/// Por qué no tiene arreglo un archivo del que no sale imagen.
fn que_le_pasa(t: &Tecnica, dicho: &str) -> &'static str {
    if !t.sonidos.is_empty() {
        "solo se conserva el sonido: la imagen se ha perdido"
    } else if dicho.contains("moov atom not found") {
        "está cortado y le falta la parte que dice cómo leerlo, que en un MP4 se escribe al acabar"
    } else {
        "dentro no queda nada que se pueda leer"
    }
}

fn tal_cual(t: &Tecnica) -> Vec<String> {
    let mut a = pistas(t);
    a.extend(["-c", "copy"].map(str::to_owned));
    con_sus_letras(t, &mut a);
    a
}

fn otra_vez(t: &Tecnica) -> Vec<String> {
    let mut a = pistas(t);
    if let Some(i) = &t.imagen {
        let pasos = Some(i.luz)
            .filter(|l| *l == Luz::DolbySola)
            .and_then(|l| sin_hdr::pasos(l, None));
        a.extend(sacar::imagen_de_nuevo(i, pasos.as_deref()));
    }
    // Con la mayoría de sus fotogramas ilegibles, se queda lo que se vea.
    let resto = [
        "-c:a",
        "aac_at",
        "-b:a",
        "256k",
        "-c:s",
        "copy",
        "-max_error_rate",
        "1",
    ];
    a.extend(resto.map(str::to_owned));
    con_sus_letras(t, &mut a);
    a
}

fn pistas(t: &Tecnica) -> Vec<String> {
    let mut a = ["-map", "0:V:0", "-map", "0:a?"]
        .map(str::to_owned)
        .to_vec();
    for (i, _) in t.textos.iter().enumerate().filter(|(_, x)| caben(&x.codec)) {
        a.extend(["-map".to_owned(), format!("0:s:{i}")]);
    }
    a.extend(["-dn", "-map_chapters", "0", "-f", "matroska"].map(str::to_owned));
    a
}

/// Los subtítulos que admite un MKV, tal cual o pasados a texto suelto.
fn caben(codec: &str) -> bool {
    [
        "subrip",
        "ass",
        "ssa",
        "webvtt",
        "mov_text",
        "hdmv_pgs_subtitle",
        "dvd_subtitle",
    ]
    .contains(&codec)
}

/// Los de un MP4 no se copian: son de otra clase.
fn con_sus_letras(t: &Tecnica, a: &mut Vec<String>) {
    let suyos = t.textos.iter().filter(|x| caben(&x.codec)).enumerate();
    for (i, _) in suyos.filter(|(_, x)| x.codec == "mov_text") {
        a.extend([format!("-c:s:{i}"), "srt".to_owned()]);
    }
}

/// ¿Sale de verdad algún fotograma? Que el conversor acabe bien no lo asegura.
async fn se_ve(ffmpeg: &Path, hecho: &Path) -> bool {
    let mirar = async {
        let salida = encerrado(ffmpeg, abrir(hecho).await?, None)?
            .args(["-loglevel", "error", "-nostats", "-progress", "pipe:1"])
            .args(["-i", "fd:", "-map", "0:V:0", "-frames:v", "3"])
            .args(["-f", "null", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(salida.stdout)
    };
    let Ok(Ok(dicho)) = tokio::time::timeout(QUE_SE_VEA, mirar).await else {
        return false;
    };
    String::from_utf8_lossy(&dicho)
        .lines()
        .filter_map(|l| l.strip_prefix("frame=")?.trim().parse::<u64>().ok())
        .any(|n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tecnica::{Imagen, Sonido, Texto};

    fn video(textos: &[&str]) -> Tecnica {
        Tecnica {
            segundos: Some(90.0),
            imagen: Some(Imagen {
                codec: "h264".into(),
                ancho: 640,
                alto: 360,
                bits: 8,
                ..Imagen::default()
            }),
            textos: textos
                .iter()
                .map(|c| Texto {
                    codec: (*c).to_owned(),
                    idioma: None,
                })
                .collect(),
            ..Tecnica::default()
        }
    }

    #[test]
    fn solo_van_los_subtitulos_que_caben_y_los_de_un_mp4_se_pasan_a_texto() {
        let a = tal_cual(&video(&["mov_text", "dvb_teletext", "ass", "mov_text"])).join(" ");
        assert!(a.contains("-map 0:s:0 -map 0:s:2 -map 0:s:3"), "{a}");
        // Al salir se cuentan otra vez desde cero.
        assert!(a.ends_with("-c copy -c:s:0 srt -c:s:2 srt"), "{a}");
    }

    #[test]
    fn se_dice_que_le_pasa_al_que_no_tiene_arreglo() {
        let nada = Tecnica::default();
        assert!(que_le_pasa(&nada, "[in#0] moov atom not found").contains("cortado"));
        assert!(que_le_pasa(&nada, "Invalid data found").contains("no queda nada"));
        let suena = Tecnica {
            sonidos: vec![Sonido::default()],
            ..nada
        };
        assert!(que_le_pasa(&suena, "").contains("sonido"));
    }

    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines arregla_de_verdad -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn arregla_de_verdad_lo_que_se_puede_y_no_toca_el_original() {
        let ffmpeg = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG"));
        let base = std::env::temp_dir().join(format!("undaload-arreglar-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let hacer = |salida: &str, mas: &[&str]| {
            let fin = std::process::Command::new(&ffmpeg)
                .args(["-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("testsrc=size=320x240:duration=8:rate=10")
                .args(["-pix_fmt", "yuv420p", "-c:v", "h264_videotoolbox"])
                .args(mas)
                .arg(base.join(salida))
                .status()
                .expect("ffmpeg");
            assert!(fin.success());
            std::fs::read(base.join(salida)).expect("leer")
        };
        let mp4 = hacer("entero.mp4", &[]);
        let ts = hacer("entero.ts", &["-g", "10"]);
        let con = |nombre: &str, datos: &[u8]| {
            let ruta = base.join(nombre);
            std::fs::write(&ruta, datos).expect("escribir");
            ruta
        };
        let mut sin_principio = ts.clone();
        sin_principio[..ts.len() / 4].fill(0);
        for (nombre, datos, de_nuevo) in [
            ("otro nombre.mkv", &ts, false),
            ("sin principio.ts", &sin_principio, false),
            ("de nuevo.mp4", &mp4, true),
        ] {
            let ruta = con(nombre, datos);
            let hecho = arreglar_con(&ffmpeg, &ruta, &base, de_nuevo, &|_| {})
                .await
                .unwrap_or_else(|e| panic!("{nombre}: {e}"));
            assert!(se_ve(&ffmpeg, &hecho).await, "{nombre}");
            assert!(hecho.to_string_lossy().ends_with("(arreglado).mkv"));
            assert_eq!(&std::fs::read(&ruta).expect("leer"), datos, "{nombre}");
        }
        let cortado = con("cortado.mp4", &mp4[..mp4.len() / 2]);
        let motivo = arreglar_con(&ffmpeg, &cortado, &base, false, &|_| {}).await;
        assert!(
            motivo
                .expect_err("no se puede")
                .to_string()
                .contains("cortado")
        );
        let quedan = std::fs::read_dir(&base).expect("carpeta").flatten();
        assert!(
            quedan
                .into_iter()
                .all(|e| !e.file_name().to_string_lossy().starts_with('.')),
            "no queda nada a medias"
        );
        std::fs::remove_dir_all(&base).expect("limpiar");
    }
}

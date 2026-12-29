//! Pasa un vídeo HDR a la luz de siempre cuando hay que recodificarlo: para la tele, para el móvil, para un archivo
//! nuevo. Sin esto sale apagado y grisáceo, y un Dolby Vision de los que no llevan otra imagen debajo, verde y morado.
//!
//! La cuenta la hace el Mac, con la misma curva que el reproductor (BT.2390) y el blanco en 203 nits. El conversor
//! solo le lleva los fotogramas.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Stdio;

use tokio::process::Command;
use undaload_sistema::caja::Caja;

use crate::Result;
use crate::tecnica::Luz;

/// Lo que va delante del vídeo: que lo abra y lo adapte el aparato. Si no puede abrirlo, lo abre el conversor.
pub(crate) const CON_EL_APARATO: [&str; 6] = [
    "-init_hw_device",
    "videotoolbox=luz",
    "-filter_hw_device",
    "luz",
    "-hwaccel",
    "videotoolbox",
];

/// Los colores de un Dolby Vision puro en los de un HDR10. Se deja en la carpeta en la que trabaja el conversor.
pub(crate) const TABLA: &str = "color.cube";
/// Puntos por lado: con el doble no mejora.
const LADO: usize = 33;

/// ¿Hay algo que adaptar?
pub(crate) fn hace_falta(luz: Luz) -> bool {
    luz != Luz::Normal
}

/// Los pasos que la adaptan, dejando la imagen de `medida` (ancho y alto, como los escribe ffmpeg).
pub(crate) fn pasos(luz: Luz, medida: Option<(&str, &str)>) -> Option<String> {
    let curva = match luz {
        Luz::Normal => return None,
        Luz::Hlg => "arib-std-b67",
        Luz::Hdr10 | Luz::DolbyVision | Luz::DolbySola => "smpte2084",
    };
    let mut p = String::new();
    let mut medida = medida;
    if luz == Luz::DolbySola {
        if let Some((ancho, alto)) = medida.take() {
            let _ = write!(p, "scale={ancho}:{alto},");
        }
        // Sus tres planos no son luz y color: la tabla los lee como rojo, verde y azul.
        let _ = write!(
            p,
            "setparams=range=pc,format=yuv444p10le,extractplanes=y+u+v[plano1][plano2][plano3];\
             [plano2][plano3][plano1]mergeplanes=0x001020:gbrp10le,lut3d={TABLA}:interp=tetrahedral,\
             setparams=range=pc:colorspace=gbr,scale=out_color_matrix=bt2020:out_range=tv,"
        );
    }
    // Un MKV no siempre dice en cada fotograma lo que dice en su cabecera.
    let _ = write!(
        p,
        "format=p010le,setparams=color_primaries=bt2020:color_trc={curva}:colorspace=bt2020nc,hwupload,"
    );
    // En dos pasos: de HLG a la luz de siempre directamente, macOS lo deja a media luz.
    p.push_str("scale_vt=");
    if let Some((ancho, alto)) = medida {
        let _ = write!(p, "w={ancho}:h={alto}:");
    }
    p.push_str(
        "color_matrix=bt2020nc:color_primaries=bt2020:color_transfer=smpte2084,\
         scale_vt=color_matrix=bt709:color_primaries=bt709:color_transfer=bt709,\
         hwdownload,format=p010le,\
         setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709,format=yuv420p",
    );
    Some(p)
}

/// Deja en `carpeta` lo que necesitan los [`pasos`], y comprueba que este conversor los sabe dar.
///
/// # Errors
/// Si no sabe, o no se puede escribir en la carpeta.
pub(crate) async fn preparar(ffmpeg: &Path, luz: Luz, carpeta: &Path) -> Result<()> {
    let orden = Caja {
        programa: ffmpeg,
        lee: None,
        escribe: None,
        puerto: None,
    }
    .orden()?;
    let ayuda = Command::from(orden)
        .args(["-hide_banner", "-h", "filter=scale_vt"])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !String::from_utf8_lossy(&ayuda.stdout).contains("color_transfer") {
        return Err("el conversor instalado no puede adaptar el brillo de un vídeo HDR".into());
    }
    if luz == Luz::DolbySola {
        tokio::fs::write(carpeta.join(TABLA), tabla()).await?;
    }
    Ok(())
}

const M1: f64 = 2_610.0 / 16_384.0;
const M2: f64 = 2_523.0 / 32.0;
const C1: f64 = 3_424.0 / 4_096.0;
const C2: f64 = 2_413.0 / 128.0;
const C3: f64 = 2_392.0 / 128.0;

/// De señal PQ a luz, con 1 en 10 000 nits.
fn a_luz(senal: f64) -> f64 {
    let p = senal.clamp(0.0, 1.0).powf(1.0 / M2);
    ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

fn a_senal(luz: f64) -> f64 {
    let y = luz.clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

fn por(matriz: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    matriz.map(|f| f[0] * v[0] + f[1] * v[1] + f[2] * v[2])
}

/// De los planos de un Dolby Vision puro (IPT con PQ, de 0 a 1) a un color HDR10. Son las dos matrices que lleva
/// escritas cada fotograma de los de perfil 5, que en ese perfil son siempre las mismas.
fn de_dolby([i, p, t]: [f64; 3]) -> [f64; 3] {
    const A_CONOS: [[f64; 3]; 3] = [
        [1.0, 799.0 / 8_192.0, 1_681.0 / 8_192.0],
        [1.0, -933.0 / 8_192.0, 1_091.0 / 8_192.0],
        [1.0, 267.0 / 8_192.0, -5_545.0 / 8_192.0],
    ];
    const A_BT2020: [[f64; 3]; 3] = [
        [3.238_945, -2.325_668, 0.086_758],
        [-0.719_326, 1.878_32, -0.158_981],
        [-0.002_807, -0.071_539, 1.074_374],
    ];
    const MEDIO: f64 = 512.0 / 1_023.0;
    let conos = por(&A_CONOS, [i, p - MEDIO, t - MEDIO]).map(a_luz);
    por(&A_BT2020, conos).map(a_senal)
}

fn tabla() -> String {
    let paso = |n: usize| n as f64 / (LADO - 1) as f64;
    let mut texto = format!("LUT_3D_SIZE {LADO}\n");
    for azul in 0..LADO {
        for verde in 0..LADO {
            for rojo in 0..LADO {
                let [r, g, b] = de_dolby([paso(rojo), paso(verde), paso(azul)]);
                let _ = writeln!(texto, "{r:.5} {g:.5} {b:.5}");
            }
        }
    }
    texto
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_no_es_hdr_no_se_toca_y_lo_demas_acaba_en_la_luz_de_siempre() {
        assert!(!hace_falta(Luz::Normal) && pasos(Luz::Normal, Some(("-2", "720"))).is_none());
        for (luz, curva) in [
            (Luz::Hdr10, "smpte2084"),
            (Luz::DolbyVision, "smpte2084"),
            (Luz::Hlg, "arib-std-b67"),
        ] {
            let p = pasos(luz, Some(("-2", "'min(720,ih)'"))).expect("hay que adaptarlo");
            assert!(p.contains(&format!("color_trc={curva}:")), "{p}");
            assert!(
                p.contains("scale_vt=w=-2:h='min(720,ih)':color_matrix"),
                "{p}"
            );
            assert!(
                p.contains("color_transfer=smpte2084,scale_vt="),
                "en dos pasos: {p}"
            );
            assert!(p.ends_with("colorspace=bt709,format=yuv420p"), "{p}");
            assert!(!p.contains(TABLA), "{p}");
        }
        let puro = pasos(Luz::DolbySola, Some(("1280", "-2"))).expect("también");
        assert!(
            puro.starts_with("scale=1280:-2,"),
            "se achica antes: {puro}"
        );
        assert!(
            puro.contains("lut3d=color.cube") && !puro.contains("scale_vt=w="),
            "{puro}"
        );
    }

    #[test]
    fn un_gris_de_dolby_vision_sigue_siendo_gris_y_con_su_luz() {
        let medio = 512.0 / 1_023.0;
        for nits in [1.0, 100.0, 1_000.0] {
            let senal = a_senal(nits / 10_000.0);
            for color in de_dolby([senal, medio, medio]) {
                let sale = a_luz(color) * 10_000.0;
                assert!((sale / nits - 1.0).abs() < 0.02, "{nits}: {sale}");
            }
        }
        assert_eq!(tabla().lines().count(), LADO.pow(3) + 1);
    }

    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines el_gris_medio -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn el_gris_medio_de_un_hdr_sale_con_la_luz_que_toca() {
        let ffmpeg = std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG");
        let ffmpeg = Path::new(&ffmpeg);
        let carpeta = std::env::temp_dir().join(format!("undaload-luz-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        // 203 nits, el blanco de un documento: señal 0,58 en PQ y 0,75 en HLG. En la luz de siempre, casi blanco.
        for (luz, senal) in [
            (Luz::Hdr10, 0.580_7),
            (Luz::Hlg, 0.75),
            (Luz::DolbySola, 0.580_7),
        ] {
            preparar(ffmpeg, luz, &carpeta).await.expect("sabe");
            let (y, pasos) = (
                if luz == Luz::DolbySola {
                    senal * 1_023.0
                } else {
                    64.0 + 876.0 * senal
                },
                pasos(luz, None).expect("pasos"),
            );
            let dicho = std::process::Command::new(ffmpeg)
                .args(["-loglevel", "error"])
                .args(CON_EL_APARATO)
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:size=64x64:duration=1:rate=5",
                ])
                .args([
                    "-vf",
                    &format!("format=yuv420p10le,geq=lum={y:.0}:cb=512:cr=512,{pasos}"),
                ])
                .args(["-frames:v", "1", "-f", "rawvideo", "-"])
                .current_dir(&carpeta)
                .output()
                .expect("ffmpeg");
            assert!(dicho.status.success(), "{luz:?}: {dicho:?}");
            // De 16 a 235: 230 de 255 son 213.
            let sale = f64::from(dicho.stdout[64 * 32 + 32]);
            assert!((sale - 213.0).abs() < 5.0, "{luz:?}: {sale}");
        }
        let _ = std::fs::remove_dir_all(carpeta);
    }
}

//! La hoja CUE de un disco entero en un solo archivo: dónde empieza cada canción. Se ven y se recorren como los
//! capítulos de un audiolibro.

use std::path::{Path, PathBuf};

use undaload_reproductor::Capitulo;

/// Una hoja más grande que esto no lo es.
const MAX_HOJA: u64 = 1 << 20;
/// Los que caben en un disco, y de sobra.
const MAX_CORTES: usize = 500;

/// Los cortes de la hoja que se llama como ese audio. `dura` son sus segundos, si se saben.
pub(super) fn al_lado(ruta: &Path, dura: f64) -> Vec<Capitulo> {
    let mut detras = ruta.as_os_str().to_owned();
    detras.push(".cue");
    let hoja = [ruta.with_extension("cue"), PathBuf::from(detras)]
        .into_iter()
        .find(|r| {
            r.symlink_metadata()
                .is_ok_and(|d| d.is_file() && d.len() <= MAX_HOJA)
        });
    let texto = hoja
        .and_then(|h| std::fs::read(h).ok())
        .and_then(|b| undaload_engines::sueltos::en_letras(&b));
    texto.map_or_else(Vec::new, |t| leer(&t, ruta, dura))
}

/// Lee los de ese audio. Lo que no se entiende, o cae fuera de él, no cuenta; con menos de dos no hay nada que cortar.
fn leer(texto: &str, audio: &Path, dura: f64) -> Vec<Capitulo> {
    let partes = |linea: &str| {
        let linea = linea.trim_start_matches('\u{feff}').trim();
        let (que, resto) = linea.split_once(char::is_whitespace)?;
        Some((que.to_ascii_uppercase(), resto.trim().to_owned()))
    };
    let lineas: Vec<(String, String)> = texto.lines().filter_map(partes).collect();
    // Con uno solo es este, aunque se haya convertido o cambiado de nombre.
    let solo = lineas.iter().filter(|(que, _)| que == "FILE").count() == 1;
    let nombre = |r: &Path| {
        let sin = r.file_stem().unwrap_or_default();
        crate::formato::llano(&sin.to_string_lossy())
    };
    let suyo = nombre(audio);
    let (mut aqui, mut en_pista, mut titulo) = (false, false, None);
    let mut cortes: Vec<Capitulo> = Vec::new();
    for (que, resto) in &lineas {
        match que.as_str() {
            "FILE" => {
                // Las hay escritas en Windows, con su ruta entera.
                let dice = entre_comillas(resto);
                let dice = dice.rsplit(['\\', '/']).next().unwrap_or(dice);
                (aqui, en_pista) = (solo || nombre(Path::new(dice)) == suyo, false);
            }
            "TRACK" => (en_pista, titulo) = (true, None),
            "TITLE" if en_pista => {
                let t: String = entre_comillas(resto).chars().take(200).collect();
                titulo = Some(t).filter(|t| !t.trim().is_empty());
            }
            // El cero es el silencio de antes: se oye con la anterior.
            "INDEX" if en_pista && aqui && cortes.len() < MAX_CORTES => {
                let desde = resto.strip_prefix("01").and_then(segundo);
                if let Some(desde) = desde.filter(|d| dura <= 0.0 || *d < dura) {
                    cortes.push(Capitulo {
                        titulo: titulo.take(),
                        desde,
                    });
                }
            }
            _ => {}
        }
    }
    cortes.sort_by(|a, b| a.desde.total_cmp(&b.desde));
    cortes.dedup_by(|b, a| b.desde - a.desde < 0.01);
    if cortes.len() < 2 {
        cortes.clear();
    }
    cortes
}

/// «"Bruma.wav" WAVE» o «Bruma.wav WAVE».
fn entre_comillas(texto: &str) -> &str {
    match texto.strip_prefix('"') {
        Some(t) => t.split('"').next().unwrap_or(t),
        None => texto.strip_suffix(" WAVE").unwrap_or(texto).trim(),
    }
}

/// «mm:ss:ff», con setenta y cinco partes en cada segundo.
fn segundo(texto: &str) -> Option<f64> {
    let mut partes = texto
        .trim()
        .split(':')
        .map(|n| n.trim().parse::<u32>().ok());
    let (m, s, f) = (partes.next()??, partes.next()??, partes.next()??);
    let vale = partes.next().is_none() && m < 6_000 && s < 60 && f < 75;
    vale.then(|| f64::from(m * 60 + s) + f64::from(f) / 75.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOJA: &str = "\u{feff}REM GENRE Ambient\r\nTITLE \"Bruma\"\r\nFILE \"C:\\Discos\\Bruma.wav\" WAVE\r\n\
        TRACK 01 AUDIO\r\n    TITLE \"Uno\"\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    TITLE \"Dos\"\r\n    \
        INDEX 00 00:59:00\r\n    INDEX 01 01:01:45\r\n  TRACK 03 AUDIO\r\n    INDEX 01 09:00:00\r\n";

    #[test]
    fn cada_cancion_empieza_donde_dice_su_hoja() {
        let hay = leer(HOJA, Path::new("/m/Otro nombre.flac"), 240.0);
        let dice: Vec<_> = hay.iter().map(|c| (c.titulo.as_deref(), c.desde)).collect();
        assert_eq!(
            dice,
            [(Some("Uno"), 0.0), (Some("Dos"), 61.6)],
            "sin el silencio de antes ni la que cae fuera"
        );
        assert_eq!(leer(HOJA, Path::new("/m/Bruma.flac"), 0.0).len(), 3);
    }

    #[test]
    fn de_una_hoja_con_varios_archivos_solo_los_de_este() {
        let cara = |n: &str| {
            HOJA.replace("Bruma.wav", n)
                .replace("REM GENRE Ambient", "")
        };
        let dos = cara("Cara A.wav") + &cara("Cara B.wav");
        assert_eq!(leer(&dos, Path::new("/m/cara b.flac"), 0.0).len(), 3);
        assert!(leer(&dos, Path::new("/m/Cara C.flac"), 0.0).is_empty());
        for rota in [
            "",
            "FILE",
            "INDEX 01 00:00:00",
            "TRACK 01\nINDEX 01 99:99:99",
        ] {
            assert!(leer(rota, Path::new("/m/a.flac"), 0.0).is_empty());
        }
    }

    #[test]
    fn se_encuentra_junto_al_audio() {
        let d = std::env::temp_dir().join(format!("undaload-hoja-{}", std::process::id()));
        std::fs::create_dir_all(&d).expect("carpeta");
        let ruta = d.join("Bruma.flac");
        assert!(al_lado(&ruta, 0.0).is_empty());
        let hoja = HOJA.replace("Dos", "Señal").replace('\u{feff}', "");
        let latin: Vec<u8> = hoja.chars().map(|c| c as u8).collect();
        std::fs::write(d.join("Bruma.cue"), latin).expect("se escribe");
        let hay = al_lado(&ruta, 0.0);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(hay[1].titulo.as_deref(), Some("Señal"));
    }
}

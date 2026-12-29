//! Las cajas de un MP4: cómo encontrar una sin leer el vídeo.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// Dónde empieza y acaba lo de dentro de la primera caja de un MP4 que se llama así.
pub fn caja(de: &mut File, nombre: [u8; 4], mut desde: u64, hasta: u64) -> Option<(u64, u64)> {
    // Un vídeo lleva unas pocas; sin tope, uno hostil daría vueltas sin fin.
    for _ in 0..4_096 {
        de.seek(SeekFrom::Start(desde)).ok()?;
        let mut b = [0_u8; 8];
        de.read_exact(&mut b).ok()?;
        let (mut mide, mut cabeza) = (u64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])), 8);
        if mide == 1 {
            let mut largo = [0_u8; 8];
            de.read_exact(&mut largo).ok()?;
            (mide, cabeza) = (u64::from_be_bytes(largo), 16);
        } else if mide == 0 {
            mide = hasta.checked_sub(desde)?;
        }
        let fin = desde
            .checked_add(mide)
            .filter(|f| mide >= cabeza && *f <= hasta)?;
        if b[4..] == nombre {
            return Some((desde + cabeza, fin));
        }
        desde = fin;
    }
    None
}

/// Si un archivo puede ser Dolby Vision perfil 5, por su cabecera: la ficha de los perfiles de hasta el 7 se llama `dvcC`, y
/// va igual en un MP4 que en un MKV; en un TS se anuncia con `DOVI`. Mientras la cabecera no ha llegado, puede serlo. Lee
/// poco, pero del disco: fuera del hilo de la interfaz.
#[must_use]
pub fn puede_ser_perfil_5(ruta: &Path) -> bool {
    /// Lo del principio, donde un MKV lo cuenta todo, y lo que puede ocupar lo que cuenta un MP4, que a veces va al final.
    const PRINCIPIO: u64 = 1 << 20;
    const DE_UN_MP4: u64 = 32 << 20;
    const MKV: &[u8] = &[0x1a, 0x45, 0xdf, 0xa3];
    const PISTAS_DE_UN_MKV: &[u8] = &[0x16, 0x54, 0xae, 0x6b];
    let mirar = || {
        let mut de = File::open(ruta).ok()?;
        let mide = de.metadata().ok()?.len();
        let mut leido = Vec::new();
        (&mut de).take(PRINCIPIO).read_to_end(&mut leido).ok()?;
        let lleva = |leido: &[u8], que: &[u8]| leido.windows(4).any(|v| v == que);
        if leido.get(4..8) == Some(b"ftyp") {
            let (desde, hasta) = caja(&mut de, *b"moov", 0, mide)?;
            de.seek(SeekFrom::Start(desde)).ok()?;
            leido.clear();
            let cuanto = (hasta - desde).min(DE_UN_MP4);
            (&mut de).take(cuanto).read_to_end(&mut leido).ok()?;
        } else if leido.starts_with(MKV) && !lleva(&leido, PISTAS_DE_UN_MKV) {
            return None;
        }
        leido.iter().any(|b| *b != 0).then_some(())?;
        Some(lleva(&leido, b"dvcC") || lleva(&leido, b"DOVI"))
    };
    mirar().unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(nombre: &[u8; 4], dentro: &[u8]) -> Vec<u8> {
        let mide = u32::try_from(dentro.len() + 8).expect("cabe");
        [&mide.to_be_bytes()[..], nombre, dentro].concat()
    }

    #[test]
    fn se_encuentra_la_suya_y_uno_roto_no_vale_ni_se_cuelga() {
        let ruta = std::env::temp_dir().join(format!("undaload-cajas-{}", std::process::id()));
        let bueno = [
            con(b"ftyp", b"isom"),
            con(b"free", &[0; 9]),
            con(b"moov", b"dentro"),
        ]
        .concat();
        let en = |bytes: &[u8]| {
            std::fs::write(&ruta, bytes).expect("escribe");
            let mut de = File::open(&ruta).expect("abre");
            caja(&mut de, *b"moov", 0, bytes.len() as u64)
        };
        let (desde, hasta) = en(&bueno).expect("está");
        assert_eq!(&bueno[desde as usize..hasta as usize], b"dentro");
        for corta in 0..bueno.len() {
            assert_eq!(en(&bueno[..corta]), None, "cortado en {corta}");
        }
        assert_eq!(en(&[0; 4096]), None);
        // Dice que mide más de lo que cabe en la cuenta.
        assert_eq!(
            en(&[&[0, 0, 0, 1][..], b"free", &[0xff; 8], &[0; 32]].concat()),
            None
        );
        std::fs::remove_file(&ruta).expect("se quita");
    }

    #[test]
    fn se_sabe_si_puede_ser_perfil_5_este_donde_este_su_ficha() {
        let ruta = std::env::temp_dir().join(format!("undaload-perfil-{}", std::process::id()));
        let es = |bytes: &[u8]| {
            std::fs::write(&ruta, bytes).expect("escribe");
            puede_ser_perfil_5(&ruta)
        };
        let (inicio, datos) = (con(b"ftyp", b"isom"), con(b"mdat", &vec![0; 2 << 20]));
        let ficha = con(b"moov", &con(b"dvcC", &[1, 0, 10, 0]));
        assert!(es(&[&inicio[..], &ficha, &datos].concat()));
        assert!(es(&[&inicio[..], &datos, &ficha].concat()), "al final");
        let otra = con(b"moov", &con(b"dvvC", &[1, 0, 16, 0]));
        assert!(!es(&[&inicio[..], &otra, &datos].concat()), "el 8 no lo es");
        assert!(es(&[&inicio[..], &datos].concat()), "a medias, no se sabe");
        let cabeza = [&[0x1a, 0x45, 0xdf, 0xa3][..], &[0; 300]].concat();
        let pistas = [&cabeza[..], &[0x16, 0x54, 0xae, 0x6b, 0x80]].concat();
        assert!(es(&cabeza), "un MKV sin sus pistas, tampoco");
        assert!(!es(&pistas) && es(&[&pistas[..], b"dvcC"].concat()));
        assert!(es(&[]) && es(&[0; 4_096]), "sin nada bajado");
        assert!(!es(b"RIFF....AVI LIST"));
        std::fs::remove_file(&ruta).expect("se quita");
        assert!(puede_ser_perfil_5(&ruta));
    }
}

//! Hasta cuándo ha pedido esperar el servidor de ClamAV. Queda escrito: cerrar y abrir la app no lo olvida.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{MARGEN_RELOJ, ahora_secs};

/// `desde hasta`, en segundos Unix.
const ARCHIVO: &str = "espera";
/// Lo mismo, dicho a quien llega por Tor. No cuenta para la conexión de la persona.
const DE_TOR: &str = "espera-tor";
/// Más no se cree nadie: el reloj de este Mac o el del servidor están mal.
const MAXIMA: u64 = 7 * 24 * 60 * 60;
/// Menos es volver a llamar en el acto.
const MINIMA: u64 = 60;

/// Apunta que no se le puede volver a llamar en `cuanto`, y devuelve hasta cuándo.
pub(super) fn apuntar(carpeta: &Path, cuanto: Duration) -> u64 {
    apuntar_en(&carpeta.join(ARCHIVO), cuanto)
}

/// Apunta que por Tor no lo admite, y cuándo se puede volver a probar.
pub(super) fn apuntar_por_tor(carpeta: &Path, cuanto: Duration) {
    apuntar_en(&carpeta.join(DE_TOR), cuanto);
}

fn apuntar_en(archivo: &Path, cuanto: Duration) -> u64 {
    let desde = ahora_secs();
    let hasta = desde + cuanto.as_secs().clamp(MINIMA, MAXIMA);
    if let Err(error) = fs::write(archivo, format!("{desde} {hasta}")) {
        undaload_sistema::diario::anotar("firmas", format_args!("sin apuntar la espera: {error}"));
    }
    hasta
}

/// Hasta cuándo hay que esperar, si aún no ha pasado. Cuenta también lo que apunta `freshclam` por su cuenta.
pub(super) fn leer(carpeta: &Path) -> Option<u64> {
    [apuntada(&carpeta.join(ARCHIVO)), la_de_freshclam(carpeta)]
        .into_iter()
        .flatten()
        .filter(|hasta| aun_no(*hasta))
        .max()
}

/// Hasta cuándo no se prueba por Tor, porque no lo admite.
pub(super) fn por_tor(carpeta: &Path) -> Option<u64> {
    apuntada(&carpeta.join(DE_TOR)).filter(|hasta| aun_no(*hasta))
}

fn aun_no(hasta: u64) -> bool {
    let ahora = ahora_secs();
    hasta > ahora && hasta <= ahora + MAXIMA
}

fn apuntada(archivo: &Path) -> Option<u64> {
    let texto = fs::read_to_string(archivo).ok()?;
    let (desde, hasta) = texto.trim().split_once(' ')?;
    let (desde, hasta) = (desde.parse::<u64>().ok()?, hasta.parse::<u64>().ok()?);
    (desde <= ahora_secs() + MARGEN_RELOJ).then_some(hasta)
}

/// La que guarda en `freshclam.dat`: su nombre, la versión del formato, quién es y la hora.
fn la_de_freshclam(carpeta: &Path) -> Option<u64> {
    const DONDE: usize = 61;
    let datos = fs::read(carpeta.join("freshclam.dat")).ok()?;
    let version = datos.strip_prefix(b"FreshClamData")?.get(..4)?;
    if version != 1_u32.to_le_bytes() {
        return None;
    }
    let hora = datos.get(DONDE..DONDE + 8)?;
    Some(u64::from_le_bytes(hora.try_into().ok()?)).filter(|h| *h > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carpeta(nombre: &str) -> std::path::PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-espera-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&c);
        fs::create_dir_all(&c).expect("carpeta");
        c
    }

    #[test]
    fn se_recuerda_hasta_que_pasa_y_no_se_cree_un_reloj_loco() {
        let c = carpeta("mia");
        assert_eq!(leer(&c), None);
        let hasta = apuntar(&c, Duration::from_secs(6 * 3_600));
        assert_eq!(leer(&c), Some(hasta));
        let ahora = ahora_secs();
        for (dicho, vale) in [
            (format!("{} {}", ahora - 100, ahora - 1), false),
            (format!("{ahora} {}", ahora + 30 * 86_400), false),
            // Se apuntó con el reloj un año adelantado.
            (
                format!("{} {}", ahora + 31_536_000, ahora + 31_557_600),
                false,
            ),
            ("basura".to_owned(), false),
            (format!("{ahora} {}", ahora + 90), true),
        ] {
            fs::write(c.join(ARCHIVO), &dicho).expect("escribir");
            assert_eq!(leer(&c).is_some(), vale, "{dicho}");
        }
        fs::remove_dir_all(&c).expect("teardown");
    }

    /// Los 90 bytes son los que dejó `freshclam` 1.5.5 al recibir un 429 de verdad, con otra hora.
    #[test]
    fn tambien_vale_la_que_apunta_freshclam() {
        let c = carpeta("suya");
        let hasta = ahora_secs() + 6 * 3_600;
        let mut dat = b"FreshClamData\x01\0\0\x002274f6a1-e41c-41de-aee4-36b5f15a7163".to_vec();
        dat.resize(61, 0);
        dat.extend(hasta.to_le_bytes());
        dat.resize(90, 0);
        fs::write(c.join("freshclam.dat"), &dat).expect("dat");
        assert_eq!(leer(&c), Some(hasta));
        // Sin espera guarda un cero, y de otro formato no se sabe nada.
        dat[61..69].fill(0);
        fs::write(c.join("freshclam.dat"), &dat).expect("dat");
        assert_eq!(leer(&c), None);
        dat[61..69].copy_from_slice(&hasta.to_le_bytes());
        dat[13] = 2;
        fs::write(c.join("freshclam.dat"), &dat).expect("dat");
        assert_eq!(leer(&c), None);
        fs::remove_dir_all(&c).expect("teardown");
    }
}

//! Rehacer lo que falta o llega roto de un comprimido con los PAR2 que lo acompañen. Se trabaja con copias que
//! no ocupan: el original puede estar compartiéndose, y no cambia.

use std::path::{Path, PathBuf};
use std::time::Duration;

use undaload_taller::{Fallo, Lanzador, Limites, Remiendo};

use crate::Result;
use crate::abridor::{Marcha, PARADO};
use crate::descomprimir::{Oculta, marcar};
use crate::trozos;

/// Rehacer unos gigas son minutos.
const PLAZO: Duration = Duration::from_secs(60 * 60);

/// Los PAR2 que hay al lado de `archivo` y son suyos. Vacío si no hay.
#[must_use]
pub fn ayudas(archivo: &Path) -> Vec<PathBuf> {
    let Some(carpeta) = archivo.parent() else {
        return Vec::new();
    };
    let hay: Vec<(String, PathBuf)> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((de_quien(e.file_name().to_str()?)?, e.path())))
        .collect();
    let entero = trozos::entero(archivo).unwrap_or_else(|| archivo.to_owned());
    let suyo = trozos::llano(&entero.file_name().unwrap_or_default().to_string_lossy());
    let mut suyos: Vec<PathBuf> = hay
        .iter()
        .filter(|(base, _)| {
            suyo == *base
                || suyo
                    .strip_prefix(base.as_str())
                    .is_some_and(|r| r.starts_with('.'))
        })
        .map(|(_, r)| r.clone())
        .collect();
    // El que lleva solo el índice, delante.
    suyos.sort_by_key(|r| (r.metadata().map_or(0, |m| m.len()), r.clone()));
    suyos
}

/// De qué es un PAR2, por su nombre: «serie» si es `serie.vol03+04.par2`.
fn de_quien(nombre: &str) -> Option<String> {
    let bajo = trozos::llano(nombre);
    let base = bajo.strip_suffix(".par2")?;
    let sin_vol = base
        .rsplit_once(".vol")
        .filter(|(_, n)| n.contains('+') && n.bytes().all(|b| b.is_ascii_digit() || b == b'+'));
    let base = sin_vol.map_or(base, |(antes, _)| antes);
    (!base.is_empty()).then(|| base.to_owned())
}

/// Rehace lo que falta o está roto y lo deja, con lo demás, en una carpeta nueva al lado. Da el archivo por el
/// que se abre.
///
/// # Errors
/// Si no hay PAR2, no llegan, no cabe o se para. Entonces no queda nada.
pub fn remendar(archivo: &Path, marcha: &Marcha) -> Result<PathBuf> {
    let carpeta = archivo.parent().ok_or("no tiene carpeta")?;
    let ayudas = ayudas(archivo);
    let par2 = ayudas
        .first()
        .and_then(|r| r.file_name()?.to_str())
        .ok_or("no trae ningún PAR2 con el que arreglarlo")?
        .to_owned();
    let conjunto = trozos::de(archivo);
    let trozos: Vec<PathBuf> = conjunto
        .as_ref()
        .map_or_else(|| vec![archivo.to_owned()], |c| c.trozos.clone());
    let oculta = Oculta(carpeta.join(format!(
        ".undaload-remendar-{}",
        crate::emision::token_aleatorio()?
    )));
    let dentro = oculta.0.join("dentro");
    std::fs::create_dir_all(&dentro)?;
    let mut sitio = None;
    for r in trozos.iter().chain(&ayudas) {
        let suyo = dentro.join(r.file_name().ok_or("no tiene nombre")?);
        let abierto = crate::dentro::abrir_suelto(r)?;
        if crate::dentro::clonar(&abierto, &suyo).is_err() {
            // Este disco no sabe clonar: las copias ocupan, y se aparta su sitio antes de empezar.
            if sitio.is_none() {
                let bytes = trozos
                    .iter()
                    .chain(&ayudas)
                    .filter_map(|r| r.metadata().ok())
                    .fold(0_u64, |suma, m| suma.saturating_add(m.len()));
                let margen = crate::salud::ESPACIO_MINIMO_BYTES.min(bytes);
                let hay = crate::presupuesto::DE_LA_APP.reservar(&dentro, bytes, margen);
                sitio = Some(hay.map_err(|m| crate::abridor::para_la_persona(&m))?);
            }
            std::fs::copy(r, &suyo)?;
        }
    }
    let limites = Limites {
        plazo: PLAZO,
        ..Limites::default()
    };
    let fin = undaload_taller::remendar(&Lanzador::este()?, &dentro, &par2, limites, &|| {
        !marcha.parada()
    });
    match fin {
        Ok(Remiendo::Arreglados(_)) => {}
        Ok(Remiendo::NoHaciaFalta) => {
            return Err("según sus PAR2 está entero: si no se abre, se hizo mal".into());
        }
        Ok(Remiendo::NoLlega { hacen_falta, hay }) => {
            return Err(format!(
                "hay más roto de lo que se puede rehacer: hacen falta {hacen_falta} bloques y hay {hay}. \
                 Con más archivos .par2 de los suyos se podría"
            )
            .into());
        }
        Ok(Remiendo::NoVale) => return Err("sus PAR2 están dañados o son de otra cosa".into()),
        Err(Fallo::Cancelado) => return Err(PARADO.into()),
        Err(e) => return Err(e.to_string().into()),
    }
    for r in &ayudas {
        std::fs::remove_file(dentro.join(r.file_name().unwrap_or_default()))?;
    }
    marcar(&dentro)?;
    let base = crate::descomprimir::sin_extension(archivo).unwrap_or_else(|| "Archivo".to_owned());
    let nueva = crate::biblioteca::mover_a_libre(&dentro, carpeta, &format!("{base} reparado"))?;
    let nombre = conjunto.map_or_else(|| archivo.to_owned(), |c| c.principal);
    Ok(nueva.join(nombre.file_name().ok_or("no tiene nombre")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_de_que_es_cada_par2() {
        for (nombre, base) in [
            ("Serie.par2", Some("serie")),
            ("Serie.vol003+04.PAR2", Some("serie")),
            ("serie.part1.rar.par2", Some("serie.part1.rar")),
            ("serie.volumen.par2", Some("serie.volumen")),
            ("serie.rar", None),
            (".par2", None),
        ] {
            assert_eq!(de_quien(nombre).as_deref(), base, "{nombre}");
        }
    }

    #[test]
    fn solo_se_cogen_los_par2_suyos_y_sin_ellos_no_se_toca_nada() {
        let c = std::env::temp_dir().join(format!("undaload-remendar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(c.join("serie.vol9+9.par2")).expect("carpeta");
        for (nombre, mide) in [
            ("serie.zip", 9),
            ("serie.vol00+01.par2", 7),
            ("Serie.par2", 3),
            ("serie 2.par2", 3),
            ("otra.par2", 3),
            ("sola.zip", 9),
        ] {
            std::fs::write(c.join(nombre), vec![b'x'; mide]).expect("escribir");
        }
        // Un enlace no es suyo, se llame como se llame.
        std::os::unix::fs::symlink(c.join("otra.par2"), c.join("serie.vol1+1.par2"))
            .expect("enlace");
        assert_eq!(
            ayudas(&c.join("serie.zip")),
            [c.join("Serie.par2"), c.join("serie.vol00+01.par2")]
        );
        let sola = c.join("sola.zip");
        let habia = std::fs::read_dir(&c).expect("listar").count();
        assert!(ayudas(&sola).is_empty());
        assert!(remendar(&sola, &Marcha::default()).is_err());
        assert_eq!(std::fs::read(&sola).expect("leer"), b"xxxxxxxxx");
        assert_eq!(std::fs::read_dir(&c).expect("listar").count(), habia);
        let _ = std::fs::remove_dir_all(&c);
    }
}

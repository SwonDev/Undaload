//! Copia una descarga a medias y comprueba, trozo a trozo, que lo copiado es lo que dice ser.

use std::fs::{File, Permissions};
use std::os::unix::fs::{FileExt as _, PermissionsExt as _};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{AMedias, datos_de, leer_ficha};
use crate::Result;
use crate::compartir::{Md4, hex_minusculas};

const BUFER: usize = 1 << 20;

/// Lo que ha salido de copiar una.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Copiada {
    /// Lo que tiene bien.
    pub en_disco: u64,
    /// Trozos que no eran lo que decían: se vuelven a bajar.
    pub danados: usize,
}

/// Con qué se sabe si el otro programa lo ha tocado.
fn sello(ruta: &Path) -> Result<(u64, SystemTime)> {
    let m = ruta.symlink_metadata()?;
    Ok((m.len(), m.modified()?))
}

/// Deja `d` en `datos` y, a su lado, su `.met`. El original no se abre más que para leerlo. A `leido` se le dice lo
/// que se va comprobando.
///
/// # Errors
/// Si no se puede leer o escribir, o ha cambiado mientras se copiaba. No deja nada a medias en el original; lo que
/// haya quedado en `datos` lo quita quien llama.
pub(crate) fn copiar(d: &AMedias, datos: &Path, leido: &dyn Fn(u64)) -> Result<Copiada> {
    const HA_CAMBIADO: &str = "ha cambiado mientras se copiaba: cierra el otro programa";
    let origen = datos_de(&d.ficha);
    let antes = (sello(&origen)?, sello(&d.ficha)?);
    let mut ficha = leer_ficha(&d.ficha).map_err(|(_, motivo)| motivo)?;
    if hex_minusculas(&ficha.huella) != d.huella {
        return Err(HA_CAMBIADO.into());
    }
    crate::restos::clonar(&origen, datos)?;
    if (sello(&origen)?, sello(&d.ficha)?) != antes {
        return Err(HA_CAMBIADO.into());
    }
    std::fs::set_permissions(datos, Permissions::from_mode(0o644))?;
    let copia = File::options().read(true).write(true).open(datos)?;
    let mide = copia.metadata()?.len();
    if mide > ficha.tamano {
        copia.set_len(ficha.tamano)?;
    }
    ficha.falta(mide, ficha.tamano);
    let mut hecha = Copiada::default();
    let mut bufer = vec![0; BUFER];
    for (de, a, huella) in ficha.enteros() {
        let mut suma = Md4::nuevo();
        let mut va = de;
        while va < a {
            let cabe = ((a - va) as usize).min(BUFER);
            copia.read_exact_at(&mut bufer[..cabe], va)?;
            suma.actualizar(&bufer[..cabe]);
            va += cabe as u64;
            leido(cabe as u64);
        }
        if suma.finalizar() != huella {
            ficha.falta(de, a);
            hecha.danados += 1;
        }
    }
    hecha.en_disco = ficha.en_disco();
    // aMule repasa entera la que no tiene la fecha que dice su ficha, y ya está repasada.
    let fecha = antes.0.1.duration_since(UNIX_EPOCH).unwrap_or_default();
    ficha.fecha = u32::try_from(fecha.as_secs()).unwrap_or(u32::MAX);
    copia.set_modified(UNIX_EPOCH + Duration::from_secs(ficha.fecha.into()))?;
    copia.sync_all()?;
    let met = datos.with_extension("part.met");
    std::fs::write(&met, ficha.escribir())?;
    File::open(&met)?.sync_all()?;
    Ok(hecha)
}

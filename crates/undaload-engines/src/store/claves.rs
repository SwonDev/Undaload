//! Lo que se recuerda de un archivo de la persona sin un nombre que diga qué obra es: por dónde iba, si está visto y cómo
//! se ve. Su clave es su ruta, así que si la app lo cambia de sitio, la clave va con él.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use crate::Result;

/// Con qué empieza la clave de algo de la persona que no es de ninguna descarga.
pub const SUYO: &str = "suyo:";
/// Con qué empieza, entre lo de adultos, la clave de lo pedido a Civitai con la cuenta de la persona. Detrás va la de siempre.
pub const DE_CIVITAI: &str = "civitai:";
/// Lo mismo, cuando lo que se apunta es la obra.
const OBRA: &str = "descarga:suyo:";

/// Dónde está cada clave.
const CLAVES: [(&str, &str); 4] = [
    ("miradas", "obra"),
    ("como_se_ve", "obra"),
    ("vistos", "clave"),
    ("de_adultos", "clave"),
];

/// Lo que lleva dentro una clave de lo suyo: con qué empieza, la ruta, y si va detrás el nombre.
fn partes(clave: &str) -> Option<(&'static str, &Path, bool)> {
    let (que, resto) = [OBRA, SUYO]
        .into_iter()
        .find_map(|que| Some((que, clave.strip_prefix(que)?)))?;
    // Lo visto lleva detrás el nombre: «…/playa.mp4#playa.mp4».
    let con_nombre = resto.match_indices('#').find_map(|(i, _)| {
        let (ruta, nombre) = (Path::new(&resto[..i]), &resto[i + 1..]);
        (ruta.file_name()?.to_str()? == nombre).then_some(ruta)
    });
    Some((
        que,
        con_nombre.unwrap_or(Path::new(resto)),
        con_nombre.is_some(),
    ))
}

/// El archivo del que es una clave; nada, si no es de lo suyo.
#[must_use]
pub fn ruta_de(clave: &str) -> Option<&Path> {
    partes(clave).map(|(_, ruta, _)| ruta)
}

/// La misma clave, con el archivo en `a`.
pub(super) fn con_ruta(clave: &str, a: &Path) -> Option<String> {
    let (que, _, con_nombre) = partes(clave)?;
    let mut nueva = format!("{que}{}", a.display());
    if con_nombre {
        nueva.push('#');
        nueva.push_str(&a.file_name()?.to_string_lossy());
    }
    Some(nueva)
}

/// La clave que le toca a eso ahora que lo de `de` está en `a`. Nada, si no es suyo.
#[must_use]
pub fn clave_movida(clave: &str, de: &Path, a: &Path) -> Option<String> {
    con_ruta(clave, &ruta_movida(ruta_de(clave)?, de, a)?)
}

/// Dónde está ahora `ruta`, si era `de` o estaba dentro.
#[must_use]
pub fn ruta_movida(ruta: &Path, de: &Path, a: &Path) -> Option<PathBuf> {
    let dentro = ruta.strip_prefix(de).ok()?;
    // Unir con nada le pondría una barra detrás.
    Some(if dentro.as_os_str().is_empty() {
        a.to_owned()
    } else {
        a.join(dentro)
    })
}

/// Como [`mover`], de un archivo del que no cuelga nada: va por sus claves enteras, que con miles es otra cosa.
pub(super) fn mover_archivo(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    let (Some(nombre), Some(nuevo)) = (de.file_name(), a.file_name()) else {
        return Ok(());
    };
    let (nombre, nuevo) = (nombre.to_string_lossy(), nuevo.to_string_lossy());
    for que in [OBRA, SUYO] {
        let antes = format!("{que}{}", de.display());
        let ahora = format!("{que}{}", a.display());
        for (antes, ahora) in [
            (format!("{antes}#{nombre}"), format!("{ahora}#{nuevo}")),
            (antes, ahora),
        ] {
            for (tabla, campo) in CLAVES {
                db.prepare_cached(&format!(
                    "UPDATE OR REPLACE {tabla} SET {campo} = ?2 WHERE {campo} = ?1"
                ))?
                .execute(params![antes, ahora])?;
            }
        }
    }
    for tabla in ["miradas", "vistos"] {
        db.prepare_cached(&format!("UPDATE {tabla} SET ruta = ?2 WHERE ruta = ?1"))?
            .execute(params![de.to_string_lossy(), a.to_string_lossy()])?;
    }
    Ok(())
}

/// Lo que se recordaba de lo que estaba en `de` se recuerda de lo que está en `a`.
pub(super) fn mover(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    for (tabla, campo) in CLAVES {
        let suyas: Vec<String> = db
            .prepare_cached(&format!(
                "SELECT {campo} FROM {tabla} WHERE instr({campo}, ?1) > 0 AND instr({campo}, ?2) > 0"
            ))?
            .query_map(params![SUYO, de.to_string_lossy()], |f| f.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for clave in suyas {
            if let Some(nueva) = clave_movida(&clave, de, a) {
                db.execute(
                    &format!("UPDATE OR REPLACE {tabla} SET {campo} = ?2 WHERE {campo} = ?1"),
                    params![clave, nueva],
                )?;
            }
        }
    }
    // Dónde se abre lo que sale en «Continuar viendo» y en lo visto.
    for tabla in ["miradas", "vistos"] {
        let suyas: Vec<String> = db
            .prepare_cached(&format!(
                "SELECT DISTINCT ruta FROM {tabla} WHERE instr(ruta, ?1) = 1"
            ))?
            .query_map(params![de.to_string_lossy()], |f| f.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for ruta in suyas {
            if let Some(nueva) = ruta_movida(Path::new(&ruta), de, a) {
                db.execute(
                    &format!("UPDATE {tabla} SET ruta = ?2 WHERE ruta = ?1"),
                    params![ruta, nueva.to_string_lossy()],
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_clave_va_con_su_archivo_y_ninguna_otra_cambia() {
        let (de, a) = (Path::new("/v/Cine"), Path::new("/n/Cine"));
        for (antes, ahora) in [
            (
                "descarga:suyo:/v/Cine/playa.mp4",
                Some("descarga:suyo:/n/Cine/playa.mp4"),
            ),
            (
                "descarga:suyo:/v/Cine/a#1/b#2.mp4#b#2.mp4",
                Some("descarga:suyo:/n/Cine/a#1/b#2.mp4#b#2.mp4"),
            ),
            ("suyo:/v/Cine", Some("suyo:/n/Cine")),
            ("descarga:suyo:/v/Cine de verano/playa.mp4", None),
            ("descarga:aa", None),
            ("pelicula:metropolis", None),
        ] {
            assert_eq!(clave_movida(antes, de, a).as_deref(), ahora, "{antes}");
        }
        let (de, a) = (Path::new("/v/playa.mp4"), Path::new("/v/verano.mp4"));
        assert_eq!(
            clave_movida("descarga:suyo:/v/playa.mp4#playa.mp4", de, a).as_deref(),
            Some("descarga:suyo:/v/verano.mp4#verano.mp4")
        );
    }
}

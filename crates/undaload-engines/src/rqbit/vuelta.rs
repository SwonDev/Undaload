//! Cambiar de nombre o de carpeta lo de un torrent toca tres sitios: el disco, la sesión del motor y la
//! base. Antes de empezar se apunta cómo estaba todo, y con eso se vuelve atrás ante cualquier fallo,
//! también si la app se cierra a mitad.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Renombres;
use crate::Result;

/// Cómo estaba un torrent antes de cambiarlo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vuelta {
    /// Lo que hay en el disco y se va a mover, en orden: de dónde y a dónde.
    pub(super) traslados: Vec<(PathBuf, PathBuf)>,
    /// Su carpeta.
    pub(super) carpeta: PathBuf,
    /// Los nombres que tenía puestos dentro.
    pub(super) renombres: Renombres,
    /// Su `.torrent`, en base64: el motor borra el suyo mientras lo vuelve a dar de alta.
    pub(super) torrent: String,
    /// Su sitio en la lista de la sesión y lo que ponía. Nada si no está en ninguna o ya se repuso.
    pub(super) entrada: Option<(String, Value)>,
}

/// Lo que se apunta en la base mientras un torrent tiene algo a medias.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum AMedias {
    /// Se le estaban cambiando los nombres o la carpeta.
    Cambio(Vuelta),
    /// Tiene su ficha y al motor no le ha llegado: su `.torrent`, en base64.
    Alta { por_dar: String },
    /// Lo mismo, con el enlace que hay que darle a aMule.
    Ed2k { ed2k: String },
    /// La carpeta de descargas ya es esta, y los ajustes de la app aún no lo dicen.
    Carpeta { carpeta_nueva: PathBuf },
    /// Un archivo apartado está volviendo a su sitio.
    Vuelve(Vuelve),
}

/// Lo que se apunta antes de sacar un archivo de la cuarentena.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Vuelve {
    /// A qué carpeta va y con qué nombre. Si está cogido, llevará un número.
    pub(crate) vuelve_a: PathBuf,
    pub(crate) con_nombre: String,
    /// No constaba que la persona lo admitiera: si al final no vuelve, deja de constar.
    pub(crate) recien_admitido: bool,
}

impl AMedias {
    pub(crate) fn alta(torrent: &[u8]) -> Self {
        Self::Alta {
            por_dar: STANDARD.encode(torrent),
        }
    }
}

/// Cómo ha quedado; lo que no se indica no cambia.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quedan {
    /// Los nombres de dentro, todos.
    pub renombres: Option<Renombres>,
    /// El de su carpeta o su único archivo.
    pub nombre: Option<String>,
    /// Dónde están los datos.
    pub ruta: Option<PathBuf>,
}

/// Quien apunta los cambios donde sobrevivan a la app.
pub trait Apuntes: Send + Sync {
    /// Se va a empezar.
    ///
    /// # Errors
    /// Si no se puede apuntar; entonces no se empieza.
    fn empezar(&self, vuelta: &Vuelta) -> Result<()>;
    /// Está hecho: guarda cómo queda y olvida cómo estaba, las dos cosas o ninguna.
    ///
    /// # Errors
    /// Si no se puede guardar; entonces se deshace.
    fn terminar(&self, quedan: &Quedan) -> Result<()>;
    /// Todo está otra vez como estaba.
    ///
    /// # Errors
    /// Si no se puede borrar lo apuntado; volver a deshacerlo no hará nada.
    fn olvidar(&self) -> Result<()>;
}

/// El mismo archivo o carpeta con otra ruta. En macOS cambiar solo mayúsculas se ve como si ya existiera.
fn es_el_mismo(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// De unos cambios de nombre en orden, los que tocan algo que ya está en el disco. No mueve nada.
///
/// # Errors
/// Si alguno acabaría encima de otra cosa.
pub(super) fn comprobar(traslados: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut hechos: Vec<(PathBuf, PathBuf)> = Vec::new();
    // Dónde está ahora lo que tendría esa ruta con lo anterior ya movido. Nada si habría quedado libre.
    let ahora = |ruta: &Path, hechos: &[(PathBuf, PathBuf)]| {
        let mut ruta = ruta.to_path_buf();
        for (de, a) in hechos.iter().rev() {
            if let Ok(resto) = ruta.strip_prefix(a) {
                ruta = if resto.as_os_str().is_empty() {
                    de.clone()
                } else {
                    de.join(resto)
                };
            } else if ruta.starts_with(de) {
                return None;
            }
        }
        Some(ruta)
    };
    for (de, a) in traslados {
        let Some(origen) = ahora(de, &hechos).and_then(|r| r.symlink_metadata().ok()) else {
            continue;
        };
        if let Some(otro) = ahora(a, &hechos).and_then(|r| r.symlink_metadata().ok())
            && !es_el_mismo(&origen, &otro)
        {
            let nombre = a.file_name().unwrap_or_default().to_string_lossy();
            return Err(format!("en el disco ya hay algo que se llama «{nombre}»").into());
        }
        hechos.push((de.clone(), a.clone()));
    }
    Ok(hechos)
}

impl Vuelta {
    /// Mueve lo apuntado, en orden. No pisa.
    pub(super) fn mover(&self) -> Result<()> {
        for (de, a) in &self.traslados {
            let origen = de.symlink_metadata()?;
            if let Ok(otro) = a.symlink_metadata()
                && !es_el_mismo(&origen, &otro)
            {
                return Err("en el disco ya hay algo con ese nombre".into());
            }
            std::fs::rename(de, a).map_err(|e| crate::fallos::causa(&e))?;
        }
        Ok(())
    }

    /// Devuelve a su sitio lo que se hubiera movido. Se puede repetir. Dice si ha vuelto todo: sin su
    /// disco conectado no se sabe.
    pub(crate) fn deshacer(&self) -> bool {
        let mut todo = true;
        for (de, a) in self.traslados.iter().rev() {
            let Ok(movido) = a.symlink_metadata() else {
                let hay_disco = [de, a].iter().any(|r| r.parent().is_some_and(Path::exists));
                todo &= hay_disco;
                continue;
            };
            if let Ok(otro) = de.symlink_metadata()
                && !es_el_mismo(&movido, &otro)
            {
                // Este no llegó a moverse: lo que hay en el destino es de otro.
                continue;
            }
            let vuelve = de
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::rename(a, de));
            todo &= vuelve.is_ok();
        }
        todo
    }

    /// Pone otra vez en la lista de la sesión, aún cerrada, el torrent como estaba.
    ///
    /// # Errors
    /// Si no se puede escribir en la carpeta de la sesión.
    pub(crate) fn reponer(&self, infohash: &str, sesion: &Path) -> Result<()> {
        let Some((sitio, entrada)) = &self.entrada else {
            return Ok(());
        };
        let archivo = sesion.join(format!("{infohash}.torrent"));
        if !archivo.exists() {
            crate::guardado::guardar(&archivo, &STANDARD.decode(&self.torrent)?)?;
        }
        let ruta = sesion.join("session.json");
        // Una lista dañada no se arregla aquí: se rehace con los `.torrent` y el registro.
        let Some(mut lista) = std::fs::read(&ruta)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            return Ok(());
        };
        let Some(torrents) = lista["torrents"].as_object_mut() else {
            return Ok(());
        };
        torrents.retain(|_, t| t["info_hash"].as_str() != Some(infohash));
        let mut sitio = sitio.clone();
        let mut otro = 0_usize;
        while torrents.contains_key(&sitio) {
            sitio = otro.to_string();
            otro += 1;
        }
        torrents.insert(sitio, entrada.clone());
        crate::guardado::guardar(&ruta, lista.to_string().as_bytes())?;
        Ok(())
    }

    /// Ya está en la lista: lo que se cambie desde ahora no se pisa.
    pub(crate) fn repuesta(mut self) -> Self {
        self.entrada = None;
        self
    }
}

/// Lo que dice la lista de la sesión de un torrent, con su sitio en ella.
pub(super) fn entrada(sesion: &Path, infohash: &str) -> Option<(String, Value)> {
    let lista: Value =
        serde_json::from_slice(&std::fs::read(sesion.join("session.json")).ok()?).ok()?;
    lista["torrents"]
        .as_object()?
        .iter()
        .find(|(_, t)| t["info_hash"].as_str() == Some(infohash))
        .map(|(sitio, t)| (sitio.clone(), t.clone()))
}

#[cfg(test)]
pub(crate) struct SinApuntes;

#[cfg(test)]
impl Apuntes for SinApuntes {
    fn empezar(&self, _: &Vuelta) -> Result<()> {
        Ok(())
    }
    fn terminar(&self, _: &Quedan) -> Result<()> {
        Ok(())
    }
    fn olvidar(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_comprueba_todo_antes_y_se_deshace_desde_cualquier_punto() {
        let b = std::env::temp_dir().join(format!("undaload-vuelta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("obra/T1")).unwrap();
        std::fs::create_dir_all(b.join("ocupada")).unwrap();
        for a in ["obra/a", "obra/b", "obra/T1/c"] {
            std::fs::write(b.join(a), a).unwrap();
        }
        let par = |de: &str, a: &str| (b.join(de), b.join(a));
        // «b» pasa a llamarse como se llamaba «a»; «falta» aún no se ha bajado.
        let cambios = [
            par("obra/T1/c", "obra/T1/C"),
            par("obra/a", "obra/z"),
            par("obra/b", "obra/a"),
            par("obra/falta", "obra/b"),
            par("obra/T1", "obra/Uno"),
            par("obra", "nueva"),
        ];
        let reales = comprobar(&cambios).expect("cabe");
        assert_eq!(reales.len(), 5, "lo que no está no se mueve");
        for (de, a) in [("obra", "ocupada"), ("obra/a", "obra/b")] {
            assert!(comprobar(&[par(de, a)]).is_err());
        }
        let arbol = || {
            ["obra/a", "obra/b", "obra/T1/c"]
                .iter()
                .all(|a| std::fs::read_to_string(b.join(a)).is_ok_and(|t| t == **a))
        };
        for hasta in 0..=reales.len() {
            let vuelta = Vuelta {
                traslados: reales.clone(),
                carpeta: b.join("obra"),
                renombres: Renombres::new(),
                torrent: String::new(),
                entrada: None,
            };
            Vuelta {
                traslados: reales[..hasta].to_vec(),
                ..vuelta.clone()
            }
            .mover()
            .expect("se mueve");
            assert!(vuelta.deshacer() && arbol(), "tras {hasta}");
            assert!(vuelta.deshacer() && arbol(), "otra vez, tras {hasta}");
        }
        let fuera = Vuelta {
            traslados: vec![("/Volumes/no está/a".into(), "/Volumes/no está/b".into())],
            carpeta: PathBuf::new(),
            renombres: Renombres::new(),
            torrent: String::new(),
            entrada: None,
        };
        assert!(!fuera.deshacer(), "sin su disco no se sabe");
        let _ = std::fs::remove_dir_all(b);
    }
}

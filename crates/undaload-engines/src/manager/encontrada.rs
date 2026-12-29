//! Volver a encontrar una carpeta de la Biblioteca: su disco se llama ahora de otra manera, o se ha pasado a otro.
//! Primero se mira que lo de dentro sea lo mismo; hasta entonces no cambia nada.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use super::EngineManager;
use crate::Result;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::rqbit::Quedan;
use crate::store::{Descarga, Elemento};

/// Lo que hay de una carpeta en otra.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parecido {
    /// Donde está: la que se ha elegido o una de dentro.
    pub carpeta: PathBuf,
    /// Cuántos de sus archivos están, iguales.
    pub estan: usize,
    /// Cuántos no, o miden otra cosa.
    pub faltan: usize,
}

impl EngineManager {
    /// Mira cuánto de lo que se conoce de `vieja` está en `elegida`. Si se ha elegido el disco entero, o la
    /// carpeta en la que está, la busca dentro. Lo que ya faltaba no cuenta.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn se_parecen(&self, vieja: &Path, elegida: &Path) -> Result<Parecido> {
        let suyos: Vec<(PathBuf, Elemento)> = self
            .inner
            .store
            .elementos()?
            .into_iter()
            .filter(|e| e.tirado == 0 && !e.falta)
            .filter_map(|e| Some((e.ruta.strip_prefix(vieja).ok()?.to_owned(), e)))
            .collect();
        let nada = Parecido {
            carpeta: elegida.to_owned(),
            estan: 0,
            faltan: suyos.len(),
        };
        // De «/Volumes/Cine/Vídeos/Series»: lo elegido, y dentro «Series», «Vídeos/Series»…
        let partes: Vec<Component<'_>> = vieja.components().collect();
        let mut dentro = (0..partes.len()).map(|n| {
            let cola: PathBuf = partes[partes.len() - n..].iter().collect();
            elegida.join(cola)
        });
        let hay = dentro.find_map(|carpeta| {
            let raiz = carpeta.canonicalize().ok().filter(|_| carpeta != vieja)?;
            let estan = suyos
                .iter()
                .filter(|(dentro, e)| es_el_mismo(&carpeta.join(dentro), &raiz, e))
                .count();
            (estan > 0).then(|| Parecido {
                carpeta,
                estan,
                faltan: suyos.len() - estan,
            })
        });
        Ok(hay.unwrap_or(nada))
    }

    /// Pasa a `nueva` una carpeta añadida que estaba en `vieja`, con lo que se bajó de una web en ella. Un torrent o
    /// algo de eD2k sigue buscando su sitio de antes: dice cuántos hay.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces la Biblioteca queda como estaba.
    pub fn pasar_carpeta(&self, vieja: &Path, nueva: &Path) -> Result<usize> {
        let mut quietos = HashSet::new();
        for d in self.inner.store.listar()? {
            let ruta = d.ruta.as_deref().map(Path::new);
            let Some(dentro) = ruta.and_then(|r| r.strip_prefix(vieja).ok()) else {
                continue;
            };
            if let Err(e) = self.resituar(&d, &nueva.join(dentro)) {
                undaload_sistema::diario::anotar("biblioteca", e);
                quietos.insert(d.infohash);
            }
        }
        self.inner.store.pasar_carpeta(vieja, nueva, &quietos)?;
        Ok(quietos.len())
    }

    fn resituar(&self, d: &Descarga, ruta: &Path) -> Result<()> {
        let de_web = matches!(d.motor, EngineKind::Directa | EngineKind::Video);
        if !de_web || d.estado != EstadoDescarga::Completada {
            return Err("su motor lo busca donde estaba".into());
        }
        self.situar_en_su_motor(d, ruta)?;
        let quedan = Quedan {
            ruta: Some(ruta.to_owned()),
            ..Quedan::default()
        };
        self.inner.store.terminar_cambio(&d.infohash, &quedan)
    }
}

/// Está ahí, mide lo mismo y no es un enlace que lleve fuera de la carpeta.
fn es_el_mismo(ruta: &Path, raiz: &Path, e: &Elemento) -> bool {
    let Ok(hay) = ruta.symlink_metadata() else {
        return false;
    };
    let igual = if e.paquete {
        hay.is_dir()
    } else {
        hay.is_file() && hay.len() == e.tamano
    };
    igual && ruta.canonicalize().is_ok_and(|r| r.starts_with(raiz))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biblioteca::Hondo;
    use crate::manager::pruebas::gestor;
    use crate::store::Raiz;

    #[test]
    fn solo_es_la_misma_carpeta_si_dentro_esta_lo_mismo() {
        let base = std::env::temp_dir().join(format!("undaload-encontrada-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vieja = base.join("Cine/Vídeos");
        std::fs::create_dir_all(vieja.join("Dentro")).unwrap();
        std::fs::write(vieja.join("a.mkv"), b"1234").unwrap();
        std::fs::write(vieja.join("Dentro/b.mkv"), b"123456").unwrap();
        let app = gestor(&base.join("general"));
        let raiz = Raiz {
            ruta: vieja.clone(),
            aviso: None,
        };
        app.store().poner_raiz(&raiz, 1).unwrap();
        app.mirar_en(&vieja, Hondo::Todo).unwrap();

        // El disco se llama ahora de otra manera.
        std::fs::rename(base.join("Cine"), base.join("Películas")).unwrap();
        let nueva = base.join("Películas/Vídeos");
        let entera = Parecido {
            carpeta: nueva.clone(),
            estan: 2,
            faltan: 0,
        };
        assert_eq!(app.se_parecen(&vieja, &nueva).unwrap(), entera);
        let disco = base.join("Películas");
        assert_eq!(app.se_parecen(&vieja, &disco).unwrap(), entera, "el disco");

        // Otra carpeta cualquiera, una con lo mismo pero cambiado y una con un enlace a lo de fuera.
        let otra = base.join("otra");
        std::fs::create_dir_all(&otra).unwrap();
        assert_eq!(app.se_parecen(&vieja, &otra).unwrap().estan, 0);
        std::fs::write(otra.join("a.mkv"), b"otra cosa").unwrap();
        std::os::unix::fs::symlink(nueva.join("Dentro"), otra.join("Dentro")).unwrap();
        assert_eq!(app.se_parecen(&vieja, &otra).unwrap().estan, 0);
        std::fs::write(otra.join("a.mkv"), b"1234").unwrap();
        let a_medias = app.se_parecen(&vieja, &otra).unwrap();
        assert_eq!((a_medias.estan, a_medias.faltan), (1, 1));

        assert_eq!(app.pasar_carpeta(&vieja, &nueva).unwrap(), 0);
        app.mirar_en(&nueva, Hondo::Todo).unwrap();
        let suyos = app.store().elementos().unwrap();
        assert_eq!(suyos.len(), 2);
        assert!(suyos.iter().all(|e| e.ruta.exists() && !e.falta));
        let _ = std::fs::remove_dir_all(&base);
    }
}

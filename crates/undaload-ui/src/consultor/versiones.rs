//! La última versión de cada proyecto de GitHub, guardada un día. A quien no tiene cuenta, GitHub le deja sesenta
//! preguntas por hora, y repetir una gasta otra aunque la respuesta no haya cambiado: lo que ahorra es no preguntar.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_sources::abierto::Version;

const DIA: i64 = 24 * 60 * 60;
/// Pasado el día se vuelve a preguntar. Si GitHub no contesta, una de esta semana es mejor que ninguna.
const SEMANA: i64 = 7 * DIA;
const CABEN: usize = 1_500;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Guardada {
    cuando: i64,
    /// Nada si el proyecto no publica ninguna: también se sabe, y no hay que volver a preguntarlo.
    version: Option<Version>,
    /// Se preguntó sin guardar las búsquedas: no va al disco tampoco después.
    #[serde(skip)]
    solo_en_memoria: bool,
}

/// Lo que se sabe de la versión de un proyecto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sabida {
    pub version: Option<Version>,
    /// Es de hace menos de un día.
    pub vale: bool,
}

/// Las que ya se han preguntado.
#[derive(Debug, Default)]
pub(crate) struct Versiones {
    archivo: Option<PathBuf>,
    /// Dicen qué se ha buscado: solo van al disco si la persona guarda sus búsquedas.
    al_disco: AtomicBool,
    /// Nada hasta que hacen falta.
    hay: Mutex<Option<BTreeMap<String, Guardada>>>,
}

impl Versiones {
    pub(super) fn en(archivo: PathBuf) -> Self {
        Self {
            archivo: Some(archivo),
            ..Self::default()
        }
    }

    /// A partir de ahora se guardan en el disco, o solo mientras la app esté abierta.
    pub(crate) fn guardar_en_disco(&self, si: bool) {
        self.al_disco.store(si, Ordering::Relaxed);
    }

    fn con<T>(&self, que: impl FnOnce(&mut BTreeMap<String, Guardada>) -> T) -> T {
        let mut hay = self.hay.lock().unwrap_or_else(PoisonError::into_inner);
        let suyas = hay.get_or_insert_with(|| {
            let archivo = self.archivo.as_ref();
            archivo
                .and_then(|a| std::fs::read(a).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        });
        que(suyas)
    }

    pub(super) fn de(&self, id: &str, ahora: i64) -> Option<Sabida> {
        self.con(|hay| {
            let g = hay.get(id)?;
            let hace = ahora - g.cuando;
            (0..SEMANA).contains(&hace).then(|| Sabida {
                version: g.version.clone(),
                vale: hace < DIA,
            })
        })
    }

    pub(super) fn apuntar(&self, id: &str, version: Option<Version>, ahora: i64) {
        self.con(|hay| {
            hay.retain(|_, g| (0..SEMANA).contains(&(ahora - g.cuando)));
            if hay.len() >= CABEN {
                let vieja = hay.iter().min_by_key(|(_, g)| g.cuando);
                if let Some(vieja) = vieja.map(|(id, _)| id.clone()) {
                    hay.remove(&vieja);
                }
            }
            let al_disco = self.al_disco.load(Ordering::Relaxed);
            let nueva = Guardada {
                cuando: ahora,
                version,
                solo_en_memoria: !al_disco,
            };
            hay.insert(id.to_owned(), nueva);
            let van: BTreeMap<_, _> = hay.iter().filter(|(_, g)| !g.solo_en_memoria).collect();
            if al_disco
                && let Some(archivo) = &self.archivo
                && let Ok(bytes) = serde_json::to_vec(&van)
            {
                // Es una copia de algo público: si no se puede guardar, se vuelve a pedir.
                let _ = guardado::guardar(archivo, &bytes);
            }
        });
    }

    /// Las tira todas. Dice qué archivo hay que borrar para que tampoco estén en el disco.
    pub(crate) fn olvidar(&self) -> Option<PathBuf> {
        let mut hay = self.hay.lock().unwrap_or_else(PoisonError::into_inner);
        *hay = Some(BTreeMap::new());
        self.archivo.clone()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn version(etiqueta: &str) -> Option<Version> {
        Some(Version {
            etiqueta: etiqueta.to_owned(),
            fecha: None,
            archivos: Vec::new(),
        })
    }

    #[test]
    fn valen_un_dia_y_sirven_una_semana_si_no_contestan() {
        let v = Versiones::default();
        v.apuntar("ana/faro", version("v1"), 1_000);
        v.apuntar("eva/sin-nada", None, 1_000);
        let suya = |id, ahora| v.de(id, ahora);
        assert_eq!(
            suya("ana/faro", 1_000 + DIA - 1).map(|s| s.vale),
            Some(true)
        );
        assert_eq!(suya("ana/faro", 1_000 + DIA).map(|s| s.vale), Some(false));
        assert_eq!(suya("ana/faro", 1_000 + SEMANA), None);
        // Que no publica ninguna también se sabe.
        assert_eq!(suya("eva/sin-nada", 2_000).map(|s| s.version), Some(None));
        // Con el reloj atrasado no se da por buena.
        assert_eq!(suya("ana/faro", 0), None);
    }

    #[test]
    fn sin_guardar_las_busquedas_no_dejan_rastro_en_el_disco() {
        let archivo =
            std::env::temp_dir().join(format!("undaload-versiones-{}", std::process::id()));
        let _ = std::fs::remove_file(&archivo);
        let v = Versiones::en(archivo.clone());
        v.apuntar("ana/faro", version("v1"), 1_000);
        assert!(!archivo.exists());
        assert!(v.de("ana/faro", 1_001).is_some(), "pero se recuerda");
        v.guardar_en_disco(true);
        v.apuntar("eva/faro", version("v2"), 1_000);
        let otra_vez = Versiones::en(archivo.clone());
        let suya = otra_vez.de("eva/faro", 1_001).expect("está en el disco");
        assert_eq!(suya.version, version("v2"));
        assert_eq!(
            otra_vez.de("ana/faro", 1_001),
            None,
            "lo de antes de encenderlo sigue sin ir"
        );
        assert_eq!(otra_vez.olvidar(), Some(archivo.clone()));
        assert_eq!(otra_vez.de("eva/faro", 1_001), None);
        let _ = std::fs::remove_file(archivo);
    }
}

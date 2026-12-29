//! Las versiones del modelo y de su borrador. Como las de los motores, las dicen la app y la lista firmada, y cada una está en su
//! carpeta: cambiar de una a otra no toca la que esté en marcha. Aquí se baja y se elige; probarla es de quien la carga.
//!
//! Solo se cambia el que ha bajado la app. El que puso la persona es suyo y se queda como está.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_piezas::{Entrega, Parte, Pieza as Programa};
use undaload_sistema::SistemaMac;

use crate::eleccion::{Archivo, CATALOGO, Calidad};
use crate::instalador::{self, Fallo, Lugares, Pieza, Red, tamano};

/// En la carpeta de cada versión, qué archivos son los suyos. Sin él, no está entera.
const MARCA: &str = "revision.json";
/// Lo que está a prueba una recién cambiada, en segundos: hasta entonces se guarda la de antes.
const A_PRUEBA: u64 = 24 * 60 * 60;

#[derive(Debug, Deserialize, Serialize)]
struct Suyo {
    archivo: String,
    bytes: u64,
    sha256: String,
}

/// Una versión que se puede poner.
#[derive(Clone, Debug)]
pub struct Nueva {
    /// Cuál.
    pub version: String,
    huella: String,
    piezas: Vec<Pieza>,
}

impl Nueva {
    /// Lo que ocupa.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.piezas.iter().map(|p| p.bytes).sum()
    }
}

/// Lo que trae la app: del modelo, todos los tamaños que se recomiendan.
#[must_use]
pub fn de_fabrica(programa: Programa) -> Option<Entrega> {
    let parte = |url: String, a: &Archivo| Parte {
        url,
        bytes: a.bytes,
        sha256: a.sha256.clone(),
    };
    let (version, partes) = match programa {
        Programa::Qwen4 => {
            let suyas = || Calidad::todas().filter(|c| !c.datos().reserva);
            let mut partes: Vec<Parte> = Vec::new();
            for q in suyas().map(Calidad::datos) {
                for a in &q.trozos {
                    if !partes.iter().any(|p| p.sha256 == a.sha256) {
                        partes.push(parte(instalador::url_de(&q.repo, &q.revision, a), a));
                    }
                }
            }
            (&CATALOGO.pesos.version, partes)
        }
        Programa::Dflash2 => {
            let b = &CATALOGO.borrador;
            let url = |a| instalador::url_de(&b.repo, &b.revision, a);
            (
                &b.version,
                b.piezas.iter().map(|a| parte(url(a), a)).collect(),
            )
        }
        _ => return None,
    };
    Some(Entrega {
        version: version.clone(),
        procesador: None,
        macos: None,
        partes,
    })
}

/// El último trozo de una dirección: cómo se llama el archivo en su repositorio.
fn nombre_en(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

impl Lugares {
    /// Lo que se baja de ese programa en este Mac, y en qué carpeta va.
    fn lo_suyo(programa: Programa, calidad: Calidad) -> Option<(&'static str, Vec<Pieza>)> {
        match programa {
            Programa::Qwen4 if !calidad.datos().reserva && calidad != Calidad::PEQUENA => Some((
                &calidad.datos().carpeta,
                instalador::piezas_pesos(calidad).collect(),
            )),
            Programa::Dflash2 => Some((
                instalador::BORRADOR_CARPETA,
                instalador::piezas_borrador().collect(),
            )),
            _ => None,
        }
    }

    fn carpeta_de_la(&self, carpeta: &str, version: &str) -> Option<PathBuf> {
        Some(self.modelos.first()?.join(carpeta).join(version))
    }

    /// La carpeta de la versión que se usa, si no es la que trajo la app al instalarse.
    pub(crate) fn activa(&self, programa: Programa, carpeta: &str) -> Option<PathBuf> {
        let version = self.estante.as_ref()?.puesta(programa)?.version;
        let suya = self.carpeta_de_la(carpeta, &version)?;
        (!version.is_empty() && suya.join(MARCA).is_file()).then_some(suya)
    }

    /// Esas piezas con el tamaño y la suma que tienen en esa carpeta, si es la de una versión.
    pub(crate) fn como_en(carpeta: &Path, mut piezas: Vec<Pieza>) -> Vec<Pieza> {
        let suyos: Vec<Suyo> = std::fs::read(carpeta.join(MARCA))
            .ok()
            .and_then(|t| serde_json::from_slice(&t).ok())
            .unwrap_or_default();
        for p in &mut piezas {
            let suyo = suyos.iter().find(|s| {
                p.destino
                    .file_name()
                    .is_some_and(|n| n == s.archivo.as_str())
            });
            if let Some(s) = suyo {
                (p.bytes, p.sha256) = (s.bytes, Cow::Owned(s.sha256.clone()));
            }
        }
        piezas
    }

    /// Cuál se usa, para contárselo a la persona. Nada, si no lo ha bajado la app.
    #[must_use]
    pub fn version_puesta(&self, programa: Programa, calidad: Calidad) -> Option<String> {
        let (_, piezas) = Self::lo_suyo(programa, calidad)?;
        let suyo = piezas.first()?.destino.file_name()?.to_owned();
        let de_la_app = self
            .descargados()
            .iter()
            .any(|r| r.file_name() == Some(&suyo) && r.is_file() && !r.is_symlink());
        let apuntada = || Some(self.estante.as_ref()?.puesta(programa)?.version);
        let fabrica = || de_fabrica(programa).map(|e| e.version);
        de_la_app.then(|| apuntada().or_else(fabrica)).flatten()
    }

    /// Apunta la que se acaba de instalar, que es la que trae la app.
    pub(crate) fn apuntar_revision(&self, programa: Programa) {
        let (Some(estante), Some(fabrica)) = (&self.estante, de_fabrica(programa)) else {
            return;
        };
        if estante.puesta(programa).is_none()
            && let Err(e) = estante.apuntar(programa, &fabrica.version, &fabrica.huella())
        {
            undaload_sistema::diario::anotar("asistente", e);
        }
    }

    /// La que habría que poner. Nada, si lo que cambia no es lo que usa este Mac: el autor puede tocar otro tamaño o la ficha.
    #[must_use]
    pub fn revision_pendiente(&self, programa: Programa, calidad: Calidad) -> Option<Nueva> {
        self.version_puesta(programa, calidad)?;
        self.apuntar_revision(programa);
        let estante = self.estante.as_ref()?;
        let (nueva, _) =
            estante.pendiente(programa, SistemaMac::detectar()?, de_fabrica(programa))?;
        let (carpeta, de_ahora) = Self::lo_suyo(programa, calidad)?;
        let ahora = match self.activa(programa, carpeta) {
            Some(suya) => Self::como_en(&suya, de_ahora),
            None => de_ahora,
        };
        let mut piezas = Vec::new();
        for p in &ahora {
            let parte = nueva
                .partes
                .iter()
                .find(|n| nombre_en(&n.url) == nombre_en(&p.url))?;
            piezas.push(Pieza {
                destino: Path::new(carpeta)
                    .join(&nueva.version)
                    .join(p.destino.file_name()?),
                url: parte.url.clone(),
                espejos: Vec::new(),
                bytes: parte.bytes,
                sha256: Cow::Owned(parte.sha256.clone()),
                // La que tuviera la persona vale mientras no cambie.
                tambien: if parte.sha256 == *p.sha256 {
                    p.tambien
                } else {
                    &[]
                },
            });
        }
        let cambia = piezas.iter().zip(&ahora).any(|(n, a)| n.sha256 != a.sha256);
        cambia.then(|| Nueva {
            huella: nueva.huella(),
            version: nueva.version,
            piezas,
        })
    }

    /// Baja una versión a su carpeta sin tocar la que se usa, y dice dónde está. Lo que no cambia se clona de lo que ya hay.
    ///
    /// # Errors
    /// Si no hay sitio, falla la red o el disco, o un archivo no es el publicado.
    pub async fn armar_revision(&self, nueva: &Nueva, red: &Red) -> Result<PathBuf, Fallo> {
        if let Some(i) = instalador::impedimento(self, self.por_bajar(&nueva.piezas)) {
            return Err(Fallo::Impedimento(i));
        }
        let raiz = self.modelos.first().unwrap_or(&self.propia);
        let mut carpeta = raiz.clone();
        let a_mano = self.a_mano();
        for p in &nueva.piezas {
            let destino = raiz.join(&p.destino);
            carpeta = destino.parent().map(Path::to_path_buf).unwrap_or(carpeta);
            if tamano(&destino) != p.bytes {
                if let Some(igual) = self.gemela(p, &a_mano) {
                    instalador::copiar(&igual, &instalador::parcial(&destino)).await?;
                } else if let Some(otra) = self.otra(p, &a_mano) {
                    self.enlazar(p, &otra)?;
                    continue;
                }
            }
            match instalador::bajar_del_modelo(red, p, &destino).await {
                // Medía lo mismo y no lo era: se baja.
                Err(Fallo::Alterado(_)) => {
                    instalador::bajar_del_modelo(red, p, &destino).await?;
                }
                otro => otro?,
            }
            instalador::anotar_descarga(self, destino)?;
        }
        let suyos: Vec<Suyo> = nueva
            .piezas
            .iter()
            .filter_map(|p| {
                Some(Suyo {
                    archivo: p.destino.file_name()?.to_str()?.to_owned(),
                    bytes: p.bytes,
                    sha256: p.sha256.clone().into_owned(),
                })
            })
            .collect();
        let texto = serde_json::to_vec_pretty(&suyos).map_err(std::io::Error::from)?;
        std::fs::write(carpeta.join(MARCA), texto)?;
        Ok(carpeta)
    }

    /// Ya ha contestado: desde ahora se usa esa. La de antes se guarda un día.
    ///
    /// # Errors
    /// Si el disco no deja.
    pub fn estrenar_revision(&self, programa: Programa, nueva: &Nueva) -> std::io::Result<()> {
        match &self.estante {
            Some(e) => e.apuntar_cambio(programa, &nueva.version, &nueva.huella),
            None => Ok(()),
        }
    }

    /// No vale aquí: se quita lo bajado y no se vuelve a intentar con esa.
    pub fn descartar_revision(&self, programa: Programa, nueva: &Nueva) {
        self.quitar_y_anotar(|r| nueva.piezas.iter().any(|p| r.ends_with(&p.destino)));
        if let Some(e) = &self.estante
            && let Err(e) = e.vetar(programa, &nueva.version)
        {
            undaload_sistema::diario::anotar("asistente", e);
        }
    }

    fn quitar_y_anotar(&self, cuales: impl Fn(&Path) -> bool) {
        if let Err(e) = self.quitar_archivos(cuales) {
            undaload_sistema::diario::anotar("asistente", e);
        }
    }

    pub(crate) fn es_de_una_revision(&self, ruta: &Path) -> bool {
        let nuestra = self.modelos.first().is_some_and(|m| ruta.starts_with(m));
        nuestra && ruta.parent().is_some_and(|c| c.join(MARCA).is_file())
    }

    /// La que había antes, si sigue guardada.
    #[must_use]
    pub fn revision_anterior(&self, programa: Programa) -> Option<String> {
        self.estante.as_ref()?.puesta(programa)?.anterior
    }

    /// ¿Se acaba de cambiar?
    #[must_use]
    pub fn revision_a_prueba(&self, programa: Programa) -> bool {
        let puesta = self.estante.as_ref().and_then(|e| e.puesta(programa));
        puesta.is_some_and(|p| p.estreno)
    }

    /// Vuelve a la de antes, si sigue guardada. Quien la llame ya ha parado la que había.
    ///
    /// # Errors
    /// Si no hay ninguna o el disco no deja.
    pub fn volver_de_revision(&self, programa: Programa) -> std::io::Result<String> {
        let nada = || std::io::Error::other("no hay ninguna versión anterior guardada");
        let estante = self.estante.as_ref().ok_or_else(nada)?;
        let puesta = estante.puesta(programa).ok_or_else(nada)?;
        let anterior = puesta.anterior.ok_or_else(nada)?;
        estante.apuntar_vuelta(programa, &anterior)?;
        let mala = puesta.version;
        self.quitar_y_anotar(|r| de_la_version(r, &mala));
        Ok(anterior)
    }

    /// Pasado su día sin fallar, la nueva se queda y la de antes se borra.
    pub fn confirmar_revision(&self, programa: Programa, calidad: Calidad) {
        let Some((estante, puesta)) = self
            .estante
            .as_ref()
            .and_then(|e| Some((e, e.puesta(programa)?)))
        else {
            return;
        };
        let lleva = undaload_piezas::ahora().abs_diff(puesta.cambiada);
        let Some((carpeta, piezas)) = Self::lo_suyo(programa, calidad) else {
            return;
        };
        let Some(activa) = self.activa(programa, carpeta) else {
            return;
        };
        if !puesta.estreno || lleva < A_PRUEBA {
            return;
        }
        let nombres: Vec<_> = piezas
            .iter()
            .filter_map(|p| p.destino.file_name())
            .collect();
        self.quitar_y_anotar(|r| {
            r.file_name().is_some_and(|n| nombres.contains(&n)) && r.parent() != Some(&activa)
        });
        // Ya no hay a cuál volver.
        let queda = estante
            .confirmar(programa)
            .and_then(|()| estante.olvidar_anterior(programa));
        if let Err(e) = queda {
            undaload_sistema::diario::anotar("asistente", e);
        }
    }
}

/// Lo que se queda en la carpeta de una versión cuando ya no están sus archivos.
pub(crate) fn quitar_marca(carpeta: &Path) {
    let _ = std::fs::remove_file(carpeta.join(MARCA));
}

fn de_la_version(ruta: &Path, version: &str) -> bool {
    ruta.parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n == version)
}

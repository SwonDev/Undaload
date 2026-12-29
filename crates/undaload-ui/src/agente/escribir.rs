//! En qué carpeta se guarda algo, y guardar en un archivo un texto que ha escrito el asistente. Siempre uno nuevo, y solo
//! en una carpeta que la persona ya haya dado a la app o que elija ella en el panel del Mac.

use std::path::{Path, PathBuf};

use undaload_brain::agente::orden::QUE_ELIJA;
use undaload_engines::escrito;
use undaload_engines::fallos::Diciendo as _;
use undaload_sources::SourceKind;

use crate::formato;
use crate::state::{Resultado, State};

/// Subcarpetas de la de Undaload que se miran.
const SUBCARPETAS: usize = 2_000;

/// Dónde se va a guardar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sitio {
    /// En esta, la de verdad: sin enlaces por medio.
    En(PathBuf),
    /// En la que elija ella, en el panel del Mac. Con el nombre que ha dicho, si la app no sabe cuál es.
    QueElija(Option<String>),
}

impl Sitio {
    /// Para la tarjeta.
    pub fn dicho(&self) -> String {
        match self {
            Self::En(c) => tf!("En {}", formato::ruta_visible(c)),
            Self::QueElija(None) => t!("En la carpeta que elijas").to_owned(),
            Self::QueElija(Some(dicha)) => {
                tf!(
                    "No sé cuál es «{}»: la eliges tú",
                    super::hacer::corto(dicha)
                )
            }
        }
    }

    /// Para dejarlo fijado: vacío, si la elige ella.
    pub fn guardado(&self) -> String {
        match self {
            Self::En(c) => c.to_string_lossy().into_owned(),
            Self::QueElija(_) => String::new(),
        }
    }
}

pub(super) const SIN_CARPETA: &str = "La persona no ha elegido carpeta: no se ha guardado nada.";

pub(super) const LA_HA_ELEGIDO: &str = "La carpeta la acaba de elegir ella en el panel del Mac, y puede no ser la que dijo: di \
                                        que va a la que ha elegido, sin ponerle nombre.";

/// ¿Puede ir a otra carpeta? Si no, por qué, para el modelo.
pub(super) fn admite_carpeta(s: &State, r: &Resultado) -> Result<(), String> {
    if s.descarga_de(r).is_some() {
        return Err(
            "Uno de esos ya está en sus descargas: para llevarlo a otra carpeta es mover."
                .to_owned(),
        );
    }
    // Lo de eD2k pasa antes por este disco, y un programa lo guarda quien lo instala.
    if r.hit.source == SourceKind::Ed2k || r.proyecto.is_some() {
        return Err("Uno de esos va siempre a la carpeta de Undaload. Bájalo sin «carpeta» y díselo a la persona.".to_owned());
    }
    Ok(())
}

/// La carpeta que se ha nombrado, si es de las que la app conoce: la suya, las que tiene dentro, las que la persona ha
/// elegido alguna vez y las de sus reglas.
pub(crate) fn sitio(s: &State, nombre: Option<&str>) -> Result<Sitio, String> {
    let suya = s.entorno.carpeta_de_descargas();
    let Some(nombre) = nombre else {
        s.entorno.motores().estrenar_carpeta();
        return de_verdad(&suya);
    };
    let pedido = formato::llano(nombre);
    if pedido == QUE_ELIJA {
        return Ok(Sitio::QueElija(None));
    }
    // «Al disco Grande»: la de Undaload en ese disco, como al llevar algo allí.
    if let Some(disco) = pedido.strip_prefix("disco ") {
        return super::lotes::en_el_disco(disco).and_then(|c| en_un_disco(&c));
    }
    if ["undaload", "descargas", "downloads"].contains(&pedido.as_str()) {
        s.entorno.motores().estrenar_carpeta();
        return de_verdad(&suya);
    }
    let reglas = s.preferencias.reglas.todas.iter().map(|r| &r.carpeta);
    let dadas = s.preferencias.destinos.iter().chain(reglas).cloned();
    let mut hay: Vec<PathBuf> = std::iter::once(suya.clone())
        .chain(dadas)
        .chain(de_dentro(&suya))
        .filter(|c| {
            let como = c.file_name().unwrap_or_default().to_string_lossy();
            formato::llano(&como) == pedido
        })
        .filter_map(|c| c.canonicalize().ok())
        .filter(|c| c.is_dir())
        .collect();
    hay.sort_unstable();
    hay.dedup();
    match hay.as_slice() {
        [una] => Ok(Sitio::En(una.clone())),
        // Puede haber dicho el disco sin decir que lo es.
        [] => match super::lotes::en_el_disco(nombre) {
            Ok(c) => en_un_disco(&c),
            Err(_) => Ok(Sitio::QueElija(Some(nombre.to_owned()))),
        },
        // Con dos que se llaman igual tampoco se sabe cuál es.
        _ => Ok(Sitio::QueElija(Some(nombre.to_owned()))),
    }
}

/// La carpeta de Undaload de un disco. Si aún no está, se hace al llegar algo; un enlace en su sitio no vale.
fn en_un_disco(carpeta: &Path) -> Result<Sitio, String> {
    let disco = carpeta
        .parent()
        .and_then(|d| d.canonicalize().ok())
        .ok_or_else(|| t!("Esa carpeta no está ahora.").to_owned())?;
    let suya = disco.join(carpeta.file_name().unwrap_or_default());
    match suya.symlink_metadata() {
        Ok(m) if !m.is_dir() => Err(t!("Esa carpeta no está ahora.").to_owned()),
        _ => Ok(Sitio::En(suya)),
    }
}

fn de_verdad(carpeta: &Path) -> Result<Sitio, String> {
    carpeta
        .canonicalize()
        .map(Sitio::En)
        .diciendo("asistente", t!("Esa carpeta no está ahora."))
}

/// Las que hay dentro de la de Undaload. Un enlace no cuenta: llevaría a una que no se le ha dado.
fn de_dentro(suya: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(suya)
        .into_iter()
        .flatten()
        .take(SUBCARPETAS)
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect()
}

/// Lo escribe, y dice cómo se ha quedado para el modelo. Se llama en un hilo de fondo.
pub(super) fn guardar(carpeta: &Path, nombre: &str, texto: &str) -> Result<String, String> {
    let ruta = escrito::guardar_nuevo(carpeta, nombre, texto).map_err(|e| {
        let e = undaload_engines::fallos::en_frase(e);
        tf!("No se ha podido guardar: {e}")
    })?;
    let quedo = ruta.file_name().unwrap_or_default().to_string_lossy();
    Ok(format!(
        "Guardado en un archivo nuevo, «{quedo}». Díselo a la persona, con el sitio que le ha enseñado la app."
    ))
}

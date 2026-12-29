//! Cuándo hace falta el sí de la persona aunque lo que se pide se pueda deshacer: lo que otros van a ver, y lo que puede haber pedido un
//! texto ajeno.

use std::path::{Path, PathBuf};

use undaload_brain::acciones::Faena;
use undaload_brain::agente::orden::{ConArchivos, Orden};
use undaload_brain::agente::permiso::Porque;

use super::asas::Cosa;
use super::{archivos, suelta, tirar};
use crate::directo::{COMO_LAS_ENSENA_EL_FINDER, donde_mas_cambia, quien_lo_vera};
use crate::formato;
use crate::state::{Mensaje, Rol, State};

/// Letras de una palabra para que nombre algo.
const LETRAS: usize = 3;

/// Lo que hay que decirle antes de un sí: quién más va a verlo, y dónde más va a cambiar.
#[derive(Default)]
pub(super) struct Aviso {
    /// Quién verá lo que se lleva.
    pub lo_ven: Option<String>,
    /// En qué otro Mac cambiará también.
    pub cambia_en: Option<String>,
}

impl Aviso {
    pub(super) fn de(s: &State, orden: &Orden) -> Self {
        let Orden::Archivos { carpeta, que } = orden else {
            return Self::default();
        };
        let ruta = |r: &str| archivos::la_carpeta(r).unwrap_or_else(|_| PathBuf::from(r));
        let lo_ven = match que {
            ConArchivos::Mover(_, a) | ConArchivos::Copiar(_, a) => quien_lo_vera(s, &ruta(a)),
            _ => None,
        };
        let cambia_en = match que {
            ConArchivos::Ver(_) | ConArchivos::Repetidos | ConArchivos::Copiar(..) => None,
            _ => donde_mas_cambia(s, &ruta(carpeta)),
        };
        Self { lo_ven, cambia_en }
    }

    pub(super) fn dice(&self) -> Option<String> {
        let todo: Vec<&str> = [&self.lo_ven, &self.cambia_en]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        (!todo.is_empty()).then(|| todo.join(" "))
    }
}

/// Por qué hay que preguntar siempre. Nada, si basta con lo que decida quien lleva los permisos.
pub(super) fn ha_de_preguntar(
    s: &State,
    orden: &Orden,
    sobre: &[Cosa],
    aviso: &Aviso,
) -> Option<Porque> {
    if !suelta::hay_algo_leido(s) {
        return aviso.lo_ven.is_some().then_some(Porque::Cambia);
    }
    let pregunta = aviso.dice().is_some()
        || toca(orden) && !(lo_ha_pedido(s, orden, sobre) && suelta::es_lo_primero(s));
    pregunta.then_some(Porque::TrasLeer)
}

/// Mueve, copia, renombra o tira algo de la persona. Hacer una carpeta también, pero de esas puede hacer más de una.
fn toca(orden: &Orden) -> bool {
    match orden {
        Orden::Archivos { que, .. } => !matches!(que, ConArchivos::Ver(_) | ConArchivos::Repetidos),
        Orden::Hacer { pasos, .. } => pasos.contains(&Faena::Papelera),
        _ => false,
    }
}

/// Se apunta que en esta petición ya se ha tocado algo: a partir de ahí se pregunta.
pub(super) fn apuntar(s: &mut State, orden: &Orden) {
    let crea = matches!(
        orden,
        Orden::Archivos {
            que: ConArchivos::Crear,
            ..
        }
    );
    if toca(orden) && !crea {
        suelta::ya_ha_tocado(s);
    }
}

/// Lo último que ha escrito ella, y nada más: un trozo de hace una hora no se junta con uno de ahora, y un «vale» no nombra nada. Lo que
/// había preguntado Undine lo ha podido escribir después de leer lo ajeno.
fn lo_ultimo(s: &State) -> String {
    let suyo = |m: &&Mensaje| m.rol == Rol::Usuario && !m.elegido;
    let ultimo = s.mensajes.iter().rfind(suyo);
    formato::llano(ultimo.map_or("", |m| m.texto.as_str()))
}

/// ¿Ha escrito ella qué es y adónde va?
fn lo_ha_pedido(s: &State, orden: &Orden, sobre: &[Cosa]) -> bool {
    let (carpeta, que) = match orden {
        Orden::Archivos { carpeta, que } => (carpeta, que),
        _ => return !tirar::sin_pedirlo(s, orden, sobre),
    };
    // Lo que pide otro programa no lo ha escrito ella.
    if crate::directo::es_de_fuera(s) {
        return false;
    }
    let dicho = lo_ultimo(s);
    let archivos = |nombres: &[String]| nombres.iter().all(|n| nombra(&dicho, sin_terminacion(n)));
    match que {
        ConArchivos::Ver(_) | ConArchivos::Repetidos => true,
        ConArchivos::Crear => nombra_la_carpeta(&dicho, carpeta),
        ConArchivos::Mover(n, a) | ConArchivos::Copiar(n, a) => {
            archivos(n) && nombra_la_carpeta(&dicho, a) && se_queda_en_casa(a)
        }
        ConArchivos::Nombrar(n, nuevo) => {
            nombra(&dicho, sin_terminacion(n)) && nombra(&dicho, sin_terminacion(nuevo))
        }
        // Nombrar algo no es pedir que se tire.
        ConArchivos::Tirar(_) | ConArchivos::TirarCopias(..) => false,
    }
}

/// ¿Esa carpeta es de su casa y solo de este Mac? Un disco enchufado, la compartida, Público y las nubes también se llaman «Facturas».
fn se_queda_en_casa(a: &str) -> bool {
    #[cfg(test)]
    if a.starts_with("/Users/Shared/undaload-t254-") {
        return true;
    }
    let (Ok(ruta), Some(casa)) = (archivos::la_carpeta(a), std::env::var_os("HOME")) else {
        return false;
    };
    let (Ok(ruta), Ok(casa)) = (ruta.canonicalize(), Path::new(&casa).canonicalize()) else {
        return false;
    };
    ruta.strip_prefix(casa).is_ok_and(es_solo_de_aqui)
}

/// Dentro de su carpeta personal, ni la que ve cualquiera que use este Mac ni la de una nube.
fn es_solo_de_aqui(dentro: &Path) -> bool {
    const FUERA: [&str; 11] = [
        "public",
        "library",
        "dropbox",
        "google drive",
        "googledrive",
        "onedrive",
        "box",
        "nextcloud",
        "owncloud",
        "mega",
        "pcloud",
    ];
    let primera = dentro.components().next();
    let primera = primera.map(|c| formato::llano(&c.as_os_str().to_string_lossy()));
    // «OneDrive - Empresa» y «Dropbox (Personal)» también.
    primera.is_none_or(|p| {
        !FUERA.iter().any(|f| {
            p.strip_prefix(f)
                .is_some_and(|resto| !resto.starts_with(char::is_alphanumeric))
        })
    })
}

fn sin_terminacion(nombre: &str) -> &str {
    Path::new(nombre)
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(nombre)
}

/// ¿Están en lo que ha dicho todas las palabras de ese nombre? Si ha dicho alguna cifra, que sea una de las suyas: «nómina 3» no es la 4. Sin
/// ninguna palabra, tiene que estar entero.
fn nombra(dicho: &str, nombre: &str) -> bool {
    let nombre = formato::llano(nombre.trim());
    let mut palabras = nombre
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().any(char::is_alphabetic))
        .filter(|p| !p.is_ascii() || p.len() >= LETRAS)
        .peekable();
    if palabras.peek().is_none() {
        let dice_algo = !nombre.is_ascii() || nombre.len() >= LETRAS;
        return dice_algo && dicho.contains(&nombre);
    }
    let cifras = |texto: &str| -> Vec<String> {
        let sueltas = texto.split(|c: char| !c.is_ascii_digit());
        sueltas
            .filter(|c| !c.is_empty())
            .map(|c| c.trim_start_matches('0').to_owned())
            .collect()
    };
    let (dichas, suyas) = (cifras(dicho), cifras(&nombre));
    if !dichas.is_empty() && !suyas.is_empty() && !suyas.iter().any(|c| dichas.contains(c)) {
        return false;
    }
    palabras.all(|p| {
        !p.is_ascii() && dicho.contains(p)
            || dicho
                .split(|c: char| !c.is_alphanumeric())
                .any(|suya| suya.starts_with(p))
    })
}

/// La última carpeta de esa ruta, también como la enseña el Finder: «Descargas» es Downloads.
fn nombra_la_carpeta(dicho: &str, ruta: &str) -> bool {
    let ultima = ruta.trim().trim_end_matches('/').rsplit('/').next();
    let ultima = formato::llano(ultima.unwrap_or_default());
    nombra(dicho, &ultima)
        || COMO_LAS_ENSENA_EL_FINDER
            .iter()
            .filter(|(disco, como)| *disco == ultima || como.contains(&ultima.as_str()))
            .any(|(disco, como)| dicho.contains(disco) || como.iter().any(|c| dicho.contains(c)))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_vale_lo_que_ha_escrito_ella() {
        let dicho =
            formato::llano("Mete la factura de la luz en Facturas, y la canción en Descargas");
        for si in [
            "factura luz 2024",
            "Factura_luz",
            "canción",
            "CANCIO\u{301}N",
        ] {
            assert!(nombra(&dicho, si), "{si}");
        }
        for no in ["canario", "factura del gas", "IMG_2033", "2024", "", "a"] {
            assert!(!nombra(&dicho, no), "{no}");
        }
        for si in ["~/Documents/Facturas", "~/Downloads/", "Descargas"] {
            assert!(nombra_la_carpeta(&dicho, si), "{si}");
        }
        for no in ["~/Fotos", "~/Documents", "~", "/"] {
            assert!(!nombra_la_carpeta(&dicho, no), "{no}");
        }
        assert!(nombra(&formato::llano("把 照片 删掉"), "照片"));
        let nomina = formato::llano("pon la nómina 3 en Trabajo");
        assert!(nombra(&nomina, "Nómina 03 2024") && !nombra(&nomina, "Nómina 4 2024"));
    }

    #[test]
    fn una_nube_o_publico_no_son_solo_de_este_mac() {
        for si in ["Documents/Facturas", "Facturas", "Boxeo", "Megafonía/x"] {
            assert!(es_solo_de_aqui(Path::new(si)), "{si}");
        }
        for no in [
            "Public/Facturas",
            "Dropbox/Facturas",
            "Dropbox (Personal)/x",
            "OneDrive - Empresa/x",
            "Library/CloudStorage/x",
        ] {
            assert!(!es_solo_de_aqui(Path::new(no)), "{no}");
        }
    }
}

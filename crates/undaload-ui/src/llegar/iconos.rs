//! Los iconos de las apps que se nombran en estos cuadros: es por lo que se las reconoce.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rune::Image;
use undaload_engines::programa;

use super::Noticia;
use crate::runtime::Evento;
use crate::state::State;

#[derive(Debug, Default)]
pub struct Iconos {
    de: HashMap<PathBuf, Image>,
    /// De las que ya se ha preguntado, lo tengan o no.
    pedidos: HashSet<PathBuf>,
}

impl Iconos {
    pub fn de(&self, app: &Path) -> Option<&Image> {
        self.de.get(app)
    }
}

/// La app en la que está ese archivo: la de fuera, si hay una dentro de otra.
pub fn la_app(ruta: &Path) -> Option<&Path> {
    ruta.ancestors()
        .filter(|r| undaload_sistema::es_app(r))
        .last()
}

/// El de una sola, para el cuadro de quitarla.
pub(crate) fn pedir_el_de(s: &mut State, app: &Path) {
    pedir(s, [app.to_owned()]);
}

/// Lee los que falten, aparte.
pub(super) fn pedir(s: &mut State, apps: impl IntoIterator<Item = PathBuf>) {
    // En las pruebas y en las capturas no se lee nada de este Mac.
    if s.entorno.mac.sitios().is_none() {
        return;
    }
    let pedidos = &mut s.llegar.iconos.pedidos;
    let faltan: Vec<PathBuf> = apps
        .into_iter()
        .filter(|a| pedidos.insert(a.clone()))
        .collect();
    if faltan.is_empty() {
        return;
    }
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        let hay = faltan
            .into_iter()
            .filter_map(|a| Some((programa::icono_de(&a)?, a)))
            .map(|(png, a)| (a, png))
            .collect();
        buzon.enviar(Evento::Llegar(Noticia::Iconos(hay)));
    });
}

pub(super) fn recibir(s: &mut State, hay: Vec<(PathBuf, Vec<u8>)>) {
    for (app, png) in hay {
        let dibujo = s.caratulas.de_un_programa(png);
        s.llegar.iconos.de.insert(app, dibujo);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_un_auxiliar_sale_la_app_que_lo_trae() {
        let de = |r: &str| la_app(Path::new(r)).map(|a| a.to_string_lossy().into_owned());
        assert_eq!(
            de("/Applications/Editor.app/Contents/Library/Sync.app/Contents/MacOS/sync").as_deref(),
            Some("/Applications/Editor.app")
        );
        assert_eq!(de("/Users/Shared/.up/helper"), None);
    }
}

//! La ficha al lado de la lista: sale al elegir una, sigue a la que se elija y, si la persona la cierra, no vuelve hasta
//! que la pida. Sin ella a la vista, lo de una elegida se hace en la barra, igual que con varias.

use std::path::{Path, PathBuf};

use rune::{Tx, WakeKey};

use super::{Sitio, Toque, Vista, soltar, tocar};
use crate::musica::{self, listas};
use crate::state::State;

/// Lo que se espera a la segunda pulsación antes de mover nada. La ficha y la barra recolocan la lista: si salieran con
/// la primera, la segunda caería en otra portada o en un botón.
const DOS_PULSACIONES: f64 = 0.35;
const DESPIERTA: WakeKey = WakeKey::new(0x6669_6368);

/// Se acaba de elegir una con el ratón y aún puede venir la segunda pulsación.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Espera {
    hasta: f64,
    /// La barra ya estaba a la vista: no se va mientras tanto, que al ir de una a otra bailaría.
    con_barra: bool,
}

/// ¿Quiere la persona la ficha al lado?
fn se_quiere(s: &State) -> bool {
    !s.preferencias.biblioteca.sin_ficha
}

/// En columnas la elegida es también la que se ve: cerrar la ficha no la suelta.
fn en_columnas(s: &State) -> bool {
    let b = &s.biblioteca;
    s.preferencias.biblioteca.vista == Vista::Columnas
        && b.cabe_la_ficha.get()
        && matches!(b.sitio, Sitio::Todo | Sitio::Clase(_))
        && !musica::en_su_seccion(s)
}

/// ¿Se ve la ficha? En una ventana estrecha ocupa el sitio de la lista, y ahí solo sale si se pide.
pub fn a_la_vista(s: &State) -> bool {
    let b = &s.biblioteca;
    b.abierta.is_some() && (!b.cabe_la_ficha.get() || se_quiere(s))
}

/// ¿Hay que enseñar la barra de lo elegido?
pub fn con_barra(s: &State) -> bool {
    let b = &s.biblioteca;
    if matches!(
        b.sitio,
        Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras
    ) {
        return false;
    }
    match b.elegidas.len() {
        0 => false,
        // Estirando el marco aún no se sabe si será una.
        1 => b.marco.is_none() && !a_la_vista(s) && b.espera.is_none_or(|e| e.con_barra),
        _ => true,
    }
}

/// Se ha pulsado una con el ratón.
pub(crate) fn pulsar(s: &mut State, i: usize, toque: Toque, tx: &mut Tx) {
    let habia_barra = con_barra(s);
    tocar(s, i, toque);
    esperar(s, habia_barra, tx);
}

/// Con una sola elegida, espera a saber si viene otra pulsación.
pub(crate) fn esperar(s: &mut State, habia_barra: bool, tx: &mut Tx) {
    s.biblioteca.espera = None;
    if s.biblioteca.elegidas.len() != 1 || a_la_vista(s) {
        return;
    }
    // Quien tenga puesto en macOS un doble clic más corto no espera de más.
    let hasta = tx.clock() + DOS_PULSACIONES.min(tx.double_click_interval());
    s.biblioteca.espera = Some(Espera {
        hasta,
        con_barra: habia_barra,
    });
    tx.wake_at_key(DESPIERTA, hasta);
}

/// Pasado el rato, enseña lo de la elegida. Con un menú encima se espera a que se cierre.
pub(crate) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let toca = s.biblioteca.espera.is_some_and(|e| ahora >= e.hasta - 1e-3);
    if !toca || s.menus.hay() {
        return false;
    }
    asentar(s, tx);
    true
}

/// Ya se sabe cuál es: si es una y hay sitio, sale su ficha. Con el teclado, al momento.
pub(crate) fn asentar(s: &mut State, tx: &mut Tx) {
    s.biblioteca.espera = None;
    let quiere = se_quiere(s);
    let b = &mut s.biblioteca;
    let Some(clave) = b.elegidas.first().filter(|_| b.elegidas.len() == 1) else {
        return;
    };
    let clave = clave.clone();
    if quiere && b.cabe_la_ficha.get() {
        b.abierta = Some(clave.clone());
    }
    a_su_sitio(s, clave, tx);
}

/// La lista se acaba de estrechar o de acortar: la elegida no se queda detrás.
fn a_su_sitio(s: &State, clave: String, tx: &mut Tx) {
    if !musica::en_su_seccion(s) {
        tx.scroll_into_view_in(crate::vista::biblioteca::LISTA, clave);
        return;
    }
    let elegida = s
        .musica
        .vista
        .elegidas
        .first()
        .and_then(|r| s.musica.indice.en(r));
    let van = listas::las_que_se_listan(s);
    // En una lista puede estar dos veces: vale la que se ha tocado.
    let (_, fila) = s.musica.vista.fila;
    let puesto = elegida.and_then(|i| {
        let tocada = (van.get(fila) == Some(&i)).then_some(fila);
        tocada.or_else(|| van.iter().position(|x| *x == i))
    });
    if let Some(puesto) = puesto {
        let fila = listas::clave_de_fila(puesto, van[puesto]);
        tx.scroll_into_view_in(listas::CANCIONES, fila);
    }
}

/// Abre la ficha de lo elegido o la cierra, y lo recuerda.
pub(crate) fn alternar(s: &mut State, tx: &mut Tx) {
    if a_la_vista(s) {
        cerrar(s);
    } else {
        abrir(s, tx);
    }
}

pub(crate) fn abrir(s: &mut State, tx: &mut Tx) {
    s.biblioteca.espera = None;
    if s.biblioteca.elegidas.is_empty() {
        elegir_donde_se_esta(s);
    }
    let Some(clave) = s.biblioteca.elegidas.first().cloned() else {
        return;
    };
    if s.biblioteca.cabe_la_ficha.get() {
        recordar(s, false);
    }
    s.biblioteca.abierta = Some(clave.clone());
    a_su_sitio(s, clave, tx);
}

/// Sin nada elegido, la que tiene el teclado.
fn elegir_donde_se_esta(s: &mut State) {
    if !musica::en_su_seccion(s) {
        let actual = s.biblioteca.actual;
        return tocar(s, actual, Toque::Sola);
    }
    let van = listas::las_que_se_listan(s);
    let (lista, fila) = s.musica.vista.fila;
    let fila = if lista == listas::CANCIONES { fila } else { 0 };
    let suya = van.get(fila).or(van.first());
    let ruta = suya
        .and_then(|i| s.musica.fichas.get(*i))
        .map(|c| c.pieza.ruta.clone());
    if let Some(ruta) = ruta {
        listas::elegir(s, &ruta, &[], false, false);
        reflejar(s);
    }
}

pub(crate) fn cerrar(s: &mut State) {
    // En estrecho cerrarla es volver a la lista, no decir que no se quiere.
    if s.biblioteca.cabe_la_ficha.get() {
        recordar(s, true);
    }
    if !en_columnas(s) {
        s.biblioteca.abierta = None;
    }
}

fn recordar(s: &mut State, sin_ficha: bool) {
    if s.preferencias.biblioteca.sin_ficha != sin_ficha {
        crate::runtime::preferir(s, |p| p.biblioteca.sin_ficha = sin_ficha);
    }
}

/// Escape quita la ficha y deja lo elegido; otra vez, lo suelta. No es cerrarla: vuelve con la siguiente que se elija.
pub(crate) fn escapar(s: &mut State) -> bool {
    s.biblioteca.espera = None;
    s.biblioteca.abierta.take().is_some() || soltar(s)
}

// ---------------------------------------------------------------------------------------------------------------
// En Música

/// Las canciones elegidas, como los archivos de la Biblioteca que son: así valen la misma ficha, barra y teclas.
pub(crate) fn reflejar(s: &mut State) {
    let suyas = s.musica.vista.elegidas.iter();
    let claves = suyas
        .filter_map(|r| s.musica.ficha(r))
        .map(|c| format!("e:{}", c.pieza.id))
        .collect();
    let b = &mut s.biblioteca;
    b.elegidas = claves;
    if b.abierta.is_some() && b.elegidas.len() == 1 {
        b.abierta = b.elegidas.first().cloned();
    }
}

/// Se ha pulsado una canción. `orden` es el de la lista, para elegir hasta ella.
pub(crate) fn elegir_cancion(
    s: &mut State,
    ruta: &Path,
    orden: &[PathBuf],
    toque: Toque,
    tx: &mut Tx,
) {
    let habia_barra = con_barra(s);
    listas::elegir(s, ruta, orden, toque == Toque::Suma, toque == Toque::Hasta);
    reflejar(s);
    esperar(s, habia_barra, tx);
}

/// Las flechas han llegado a otra: con una elegida, la elegida pasa a ser esa.
pub(crate) fn seguir_a_la_flecha(s: &mut State, i: usize, tx: &mut Tx) {
    if s.musica.vista.elegidas.len() != 1 {
        return;
    }
    let ruta = s.musica.fichas.get(i).map(|c| c.pieza.ruta.clone());
    if let Some(ruta) = ruta {
        listas::elegir(s, &ruta, &[], false, false);
        reflejar(s);
        asentar(s, tx);
    }
}

/// Todas las canciones que se listan. Dice si había alguna.
pub(crate) fn elegir_todas_las_canciones(s: &mut State) -> bool {
    let van = listas::las_que_se_listan(s);
    let suyas = van.iter().filter_map(|i| s.musica.fichas.get(*i));
    s.musica.vista.elegidas = suyas.map(|c| c.pieza.ruta.clone()).collect();
    reflejar(s);
    s.biblioteca.espera = None;
    !van.is_empty()
}

/// Se va a otro disco, a otra lista o a otra pestaña: allí no hay nada elegido.
pub(crate) fn olvidar(s: &mut State) {
    soltar(s);
    s.biblioteca.abierta = None;
    s.biblioteca.espera = None;
}

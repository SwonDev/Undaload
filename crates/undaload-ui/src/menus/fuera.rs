//! El menú que no cabe en la ventana de la app sale en la suya, encima de todo, y puede pasar de sus bordes.
//!
//! No coge el teclado: las teclas siguen llegando a la ventana de siempre, que se las da al menú.

use rune::compose::StatelessCompositor;
use rune::{PopupMenuRequest, SharedWindowSpec, Tx, WindowHandle, WindowOptions};

use super::abierto::Pide;
use crate::reproduccion::Marco;
use crate::state::State;
use crate::vista::{self, menu};

/// `NSPopUpMenuWindowLevel`: donde van los menús.
const DE_LOS_MENUS: isize = 101;
/// Lo que se deja a cada lado para lo que se abra al lado del menú.
const AL_LADO: f32 = 700.0;

/// Su ventana. Se va con el menú.
pub(crate) struct Suelto {
    asa: WindowHandle,
    /// Dónde está respecto a la ventana de la app.
    corrido: [f32; 2],
}

impl std::fmt::Debug for Suelto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Suelto").finish_non_exhaustive()
    }
}

impl Drop for Suelto {
    fn drop(&mut self) {
        self.asa.close();
    }
}

/// Se ha pedido un menú en la ventana de la app.
pub(crate) fn atender(s: &mut State, pedido: PopupMenuRequest, tx: &mut Tx) {
    super::atender(s, pedido, tx);
    // Sin ventana de verdad, en las pruebas y en las capturas, se queda dentro.
    if let Some((ventana, pantalla)) = crate::sistema::marcos_de_la_ventana() {
        sacar_si_no_cabe(s, ventana, pantalla, tx);
    }
}

fn sacar_si_no_cabe(s: &mut State, ventana: Marco, pantalla: Marco, tx: &mut Tx) {
    let letra = menu::letra_de(s);
    // El menú va en los puntos de la ventana, que ampliada tiene menos que la pantalla.
    let veces = s.apariencia.puesta(tx.window_key());
    let Some(a) = &mut s.menus.abierto else {
        return;
    };
    if a.cabe_en([ventana[2] / veces, ventana[3] / veces], &letra) {
        return;
    }
    let sitio = donde(ventana, pantalla, a.ancla()[0] * veces, AL_LADO * veces);
    let corrido = [
        (sitio[0] - ventana[0]) / veces,
        (sitio[1] - ventana[1]) / veces,
    ];
    a.correr([-corrido[0], -corrido[1]]);
    a.fuera.set(true);
    let clave = format!("menu-{}", s.entorno.numero());
    let asa = tx.open_shared_window(ventana_de(&clave, sitio));
    if let Some(a) = &mut s.menus.abierto {
        a.suelto = Some(Suelto { asa, corrido });
    }
}

/// Lo que ocupa: de alto, lo que se ve de la pantalla; de ancho, sitio a los dos lados de donde se ha pulsado.
fn donde(ventana: Marco, [zx, zy, zw, zh]: Marco, x: f32, al_lado: f32) -> Marco {
    let x = ventana[0] + x;
    let izquierda = (x - al_lado).max(zx);
    let derecha = (x + al_lado).min(zx + zw);
    [izquierda, zy, (derecha - izquierda).max(1.0), zh]
}

fn ventana_de(clave: &str, [x, y, ancho, alto]: Marco) -> SharedWindowSpec<State> {
    let opciones = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(DE_LOS_MENUS)
                // La sombra la lleva cada menú: la de la ventana sería la de toda la pantalla.
                .shadow(false)
        });
    SharedWindowSpec::new(clave, t!("Menú de Undaload"), (ancho, alto), menu::suelto)
        .options(opciones)
        .logical_position((f64::from(x), f64::from(y)))
        .compositor(StatelessCompositor::new(vista::Pintor::default()))
        .on_open_failed(|s, motivo, _| {
            undaload_sistema::diario::anotar("menú", motivo);
            // Dentro se ve igual, aunque haya que bajar.
            volver_dentro(s);
        })
        .open_inactive()
}

/// Lo pinta otra vez la ventana de la app.
fn volver_dentro(s: &mut State) {
    if let Some(a) = &mut s.menus.abierto
        && let Some(suelto) = a.suelto.take()
    {
        a.correr(suelto.corrido);
        a.fuera.set(false);
    }
}

/// El punto de la ventana de la app, en la que pinta el menú.
fn en_el_menu(s: &State, [x, y]: [f32; 2]) -> [f32; 2] {
    let corrido = s
        .menus
        .abierto
        .as_ref()
        .and_then(|a| a.suelto.as_ref())
        .map_or([0.0; 2], |v| v.corrido);
    [x - corrido[0], y - corrido[1]]
}

/// El puntero va con el botón apretado: macOS se lo cuenta a la ventana en la que se apretó.
pub(super) fn arrastrar(s: &mut State, p: [f32; 2], tx: &mut Tx) {
    if es_de_esta(s, tx) {
        let p = en_el_menu(s, p);
        super::mover(s, p, tx);
    }
}

pub(super) fn soltar(s: &mut State, p: [f32; 2], tx: &mut Tx) {
    s.menus.soltado();
    if es_de_esta(s, tx) {
        let p = en_el_menu(s, p);
        super::soltar(s, p, tx);
    }
}

/// Los de otra ventana, como la de un vídeo aparte, los contesta ella: aquí no se pueden elegir al soltar.
fn es_de_esta(s: &State, tx: &Tx) -> bool {
    let a = s.menus.abierto.as_ref();
    a.is_some_and(|a| a.ventana.as_deref() == tx.window_key())
}

/// Lo elegido en su ventana lo contesta la que pidió el menú.
pub(crate) fn contestar(que: Pide) {
    if let Some(asa) = crate::sistema::asa() {
        asa.update(move |s: &mut State, tx| super::responder(s, que, tx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocupa_lo_que_se_ve_de_la_pantalla_y_no_se_sale_de_ella() {
        let pantalla = [0.0, 25.0, 1440.0, 830.0];
        assert_eq!(
            donde([600.0, 300.0, 390.0, 420.0], pantalla, 200.0, AL_LADO),
            [100.0, 25.0, 1340.0, 830.0]
        );
        // En otra pantalla, a la izquierda de esta.
        let otra = [-1920.0, 0.0, 1920.0, 1055.0];
        assert_eq!(
            donde([-1900.0, 10.0, 390.0, 420.0], otra, 10.0, AL_LADO),
            [-1920.0, 0.0, 730.0, 1055.0]
        );
    }
}

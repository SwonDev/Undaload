//! Llamar a Undaload desde cualquier app: un atajo del sistema abre la paleta sola, encima de lo que se esté
//! haciendo y sin traer la ventana. Apagado hasta que la persona elige la tecla.
//!
//! Sin el asa de la app de verdad (pruebas y capturas) no se registra ningún atajo en el Mac.

use rune::compose::StatelessCompositor;
use rune::{
    Key, KeyEvent, SharedWindowSpec, ShortcutId, TextEdit, Tx, WindowHandle, WindowOptions,
};

use super::Cuadro;
use super::buscar::Elegida;
use crate::errores::Sujeto;
use crate::runtime;
use crate::state::{Dialogo, State, Tono};

/// El que se propone: con la mano en la barra espaciadora, y sin dueño en macOS.
pub const PROPUESTO: &str = "alt+space";
/// `NSStatusWindowLevel`: encima de las apps.
const ENCIMA: isize = 25;
const RADIO: f32 = 18.0;
const ANCHO: f32 = 620.0;
/// Con lo que se abre; después mide lo que lleve.
const ALTO: f32 = 420.0;

/// La paleta que ha salido sola.
pub struct Abierta {
    clave: String,
    /// Falta en las escenas.
    asa: Option<WindowHandle>,
    pub texto: TextEdit,
    pub elegida: Elegida,
}

impl Abierta {
    pub fn clave(&self) -> &str {
        &self.clave
    }
}

impl std::fmt::Debug for Abierta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Abierta")
            .field("clave", &self.clave)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
pub struct DesdeFuera {
    registrado: Option<ShortcutId>,
    /// macOS no ha dado la tecla elegida.
    pub sin_tecla: bool,
    pub abierta: Option<Abierta>,
}

/// La app arranca: pone el que se eligió, si se eligió alguno.
pub(super) fn empezar(s: &mut State) {
    registrar(s);
}

/// Suelta el que hubiera y pone el elegido. Dice si vale.
fn registrar(s: &mut State) -> bool {
    let Some(asa) = crate::sistema::asa() else {
        return true;
    };
    if let Some(antes) = s.llegar.desde_fuera.registrado.take() {
        crate::sistema::soltar_atajo(asa.unregister_shortcut(antes));
    }
    s.llegar.desde_fuera.sin_tecla = false;
    let elegido = &s.preferencias.atajo_global;
    if elegido.is_empty() {
        return true;
    }
    let puesto = elegido.parse::<rune::Shortcut>().and_then(|tecla| {
        asa.register_shortcut(tecla, |s: &mut State, tx: &mut Tx| alternar(s, tx))
    });
    s.llegar.desde_fuera.registrado = crate::sistema::atajo(puesto);
    s.llegar.desde_fuera.sin_tecla = s.llegar.desde_fuera.registrado.is_none();
    !s.llegar.desde_fuera.sin_tecla
}

/// La persona ha elegido la tecla; vacía, lo apaga.
pub(super) fn poner(s: &mut State, nuevo: String) {
    let dicho = super::atajos::visible(&nuevo);
    let apaga = nuevo.is_empty();
    runtime::preferir(s, |p| p.atajo_global = nuevo);
    if registrar(s) {
        if !apaga {
            s.avisar(
                Tono::Bien,
                tf!("{dicho} abre las acciones de Undaload desde cualquier app"),
            );
        }
        return;
    }
    // No se queda a medias: si macOS no la da, sigue apagado.
    runtime::preferir(s, |p| p.atajo_global.clear());
    registrar(s);
    s.avisar(
        Tono::Mal(Sujeto::LaApp),
        tf!("macOS no ha dado {dicho}: la tendrá cogida otra app. Elige otra tecla"),
    );
}

/// Pone el que se propone.
pub fn poner_el_propuesto(s: &mut State) {
    match super::atajos::vale(
        &s.preferencias,
        super::atajos::DESDE_CUALQUIER_APP,
        PROPUESTO,
    ) {
        Ok(()) => {
            s.llegar.atajos.grabando = None;
            poner(s, PROPUESTO.to_owned());
        }
        Err(no) => s.llegar.atajos.no = Some(no),
    }
}

pub fn apagar(s: &mut State) {
    s.llegar.atajos.grabando = None;
    poner(s, String::new());
}

/// Abre el cuadro en el que se elige, esperando ya la tecla.
pub fn elegir(s: &mut State) {
    s.abrir(Dialogo::Llegar(Cuadro::DesdeCualquierApp));
    if matches!(s.dialogo, Some(Dialogo::Llegar(Cuadro::DesdeCualquierApp))) {
        s.llegar.atajos.no = None;
        s.llegar.atajos.movido = false;
        s.llegar.atajos.grabando = Some(super::atajos::DESDE_CUALQUIER_APP);
    }
}

/// Se ha pulsado el atajo, en la app que sea.
pub(crate) fn alternar(s: &mut State, tx: &mut Tx) {
    if s.llegar.desde_fuera.abierta.is_some() {
        cerrar(s);
        return;
    }
    // La de la ventana es la misma: dos a la vez no.
    if matches!(s.dialogo, Some(Dialogo::Ordenes { .. })) {
        s.dialogo = None;
    }
    let clave = format!("paleta-{}", s.entorno.numero());
    let asa = tx.open_shared_window(ventana(&clave, medida(s), sitio(medida(s)[0])));
    // Un panel que no activa la app se enseña sin teclado si no se pide.
    asa.open();
    s.llegar.desde_fuera.abierta = Some(Abierta {
        clave,
        asa: Some(asa),
        texto: TextEdit::new(""),
        elegida: Elegida::default(),
    });
    tx.request_poll();
}

pub(crate) fn cerrar(s: &mut State) {
    if let Some(Abierta { asa: Some(asa), .. }) = s.llegar.desde_fuera.abierta.take() {
        asa.close();
    }
}

fn medida(s: &State) -> [f32; 2] {
    let letra = s.apariencia.escala().max(1.0) * s.apariencia.suelta();
    [ANCHO, ALTO].map(|n| (n * letra).round())
}

/// En la pantalla del puntero, centrada y un poco por encima de la mitad.
fn sitio(ancho: f32) -> [f32; 2] {
    crate::bandeja::vivo::pantalla_del_raton().map_or([200.0, 160.0], |[x, y, w, h]| {
        [x + (w - ancho) / 2.0, y + h * 0.2]
    })
}

fn es_esta(s: &State, tx: &Tx) -> bool {
    let suya = s.llegar.desde_fuera.abierta.as_ref();
    suya.is_some_and(|p| tx.window_key() == Some(p.clave()))
}

fn ventana(clave: &str, [ancho, alto]: [f32; 2], [x, y]: [f32; 2]) -> SharedWindowSpec<State> {
    let opciones = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(ENCIMA)
                .shadow(true)
                .corner_radius(RADIO)
        });
    SharedWindowSpec::new(
        clave,
        t!("Acciones de Undaload"),
        (ancho, alto),
        crate::vista::paleta::ventana,
    )
    .options(opciones)
    .logical_position((f64::from(x), f64::from(y)))
    .fit_content_height()
    .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
    .on_key_capture(tecla)
    .on_focus(|s, dentro, tx| {
        // Pulsar en cualquier otro sitio la cierra, como un menú.
        if !dentro && es_esta(s, tx) {
            cerrar(s);
        }
    })
    .on_close(|s, tx| {
        if es_esta(s, tx) {
            s.llegar.desde_fuera.abierta = None;
        }
    })
    .on_open_failed(|s, motivo, tx| {
        undaload_sistema::diario::anotar("paleta desde fuera", motivo);
        if es_esta(s, tx) {
            s.llegar.desde_fuera.abierta = None;
            // Sin ella queda la de la ventana.
            crate::sistema::abrir_ventana();
            crate::vista::paleta::alternar(s);
        }
    })
}

fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !es_esta(s, tx) || ev.key != Key::Escape {
        return false;
    }
    cerrar(s);
    true
}

/// Una abierta, para las escenas y las pruebas: `--window paleta`.
pub(crate) fn de_muestra(s: &mut State, texto: &str) {
    rune::scene_window(ventana("paleta", medida(s), [40.0, 40.0]));
    s.llegar.desde_fuera.abierta = Some(Abierta {
        clave: "paleta".to_owned(),
        asa: None,
        texto: TextEdit::new(texto),
        elegida: Elegida::default(),
    });
    super::buscar::de_muestra(s, texto);
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    #[test]
    fn viene_apagado_y_se_elige_escribiendolo() {
        let mut s = State::default();
        assert!(s.preferencias.atajo_global.is_empty());
        elegir(&mut s);
        let ev = KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods {
                alt: true,
                ..Mods::default()
            },
        };
        assert!(super::super::atajos::tecla(&mut s, &ev, &mut Tx::default()));
        assert_eq!(s.preferencias.atajo_global, PROPUESTO);
        assert!(
            s.llegar.desde_fuera.registrado.is_none(),
            "una prueba no toca el Mac"
        );
        apagar(&mut s);
        assert!(s.preferencias.atajo_global.is_empty());
    }

    /// Un cuadro a medias en la ventana no se cierra porque se llame a la paleta desde otra app.
    #[test]
    fn llamarla_no_quita_lo_que_haya_en_la_ventana() {
        let mut s = State::default();
        s.abrir(Dialogo::Ayuda);
        let mut tx = Tx::default();
        alternar(&mut s, &mut tx);
        assert!(s.llegar.desde_fuera.abierta.is_some());
        assert!(matches!(s.dialogo, Some(Dialogo::Ayuda)));
        alternar(&mut s, &mut tx);
        assert!(s.llegar.desde_fuera.abierta.is_none());
        assert!(matches!(s.dialogo, Some(Dialogo::Ayuda)));
    }
}

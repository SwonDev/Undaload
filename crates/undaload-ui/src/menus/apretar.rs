//! Un menú de macOS sale al apretar el botón derecho, no al soltarlo, y sin soltar se puede ir a una línea y
//! elegirla. Rune avisa al soltar: aquí se le da ese aviso en cuanto se aprieta, en toda la app y en un solo
//! sitio, y al soltar de verdad se mira qué hay debajo.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use rune_objc::app_kit::{NSApplication, NSEvent, NSEventMask, NSEventType};
use rune_objc::foundation::NSPoint;
use rune_objc::{AnyObject, RcBlock, Retained, class, msg_send};

use crate::state::State;

thread_local! {
    /// Solo en el hilo de la interfaz, y para lo que dure la app.
    static VIGIA: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static MARCHA: Cell<Marcha> = const { Cell::new(Marcha::Suelto) };
}

/// Por dónde va el gesto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Marcha {
    #[default]
    Suelto,
    /// Se ha apretado, y se espera el aviso de soltar que ha puesto la app.
    Avisado,
    /// Ese ya ha pasado: el siguiente es el de verdad.
    Apretado,
}

/// Qué se hace con lo que llega del ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hace {
    /// Sigue su camino.
    Pasa,
    /// Sigue, y detrás va el aviso de que se ha soltado.
    PasaYAvisa,
    /// Se mira qué hay debajo, y no llega a la ventana: para ella ya se había soltado.
    Suelta,
    Arrastra,
}

/// Las cuentas del gesto, sin nada de macOS.
fn paso(marcha: Marcha, que: NSEventType, suya: bool) -> (Marcha, Hace) {
    match (que, marcha) {
        // Lo que se aprieta en otra ventana empieza de cero, y lo de esta no se mezcla con ello.
        (NSEventType::RightMouseDown, _) if !suya => (Marcha::Suelto, Hace::Pasa),
        _ if !suya => (marcha, Hace::Pasa),
        (NSEventType::RightMouseDown, _) => (Marcha::Avisado, Hace::PasaYAvisa),
        (NSEventType::RightMouseUp, Marcha::Avisado) => (Marcha::Apretado, Hace::Pasa),
        (NSEventType::RightMouseUp, Marcha::Apretado) => (Marcha::Suelto, Hace::Suelta),
        (NSEventType::RightMouseDragged, Marcha::Apretado) => (marcha, Hace::Arrastra),
        _ => (marcha, Hace::Pasa),
    }
}

/// Empieza a mirar. Solo en la app de verdad.
pub(crate) fn poner() {
    let bloque = RcBlock::new(|evento: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit da un evento vivo mientras dure la llamada.
        let suyo = unsafe { evento.as_ref() };
        if atender(suyo) {
            evento.as_ptr()
        } else {
            std::ptr::null_mut()
        }
    });
    let botones =
        NSEventMask::RightMouseDown | NSEventMask::RightMouseUp | NSEventMask::RightMouseDragged;
    // SAFETY: corre en el hilo de la interfaz, macOS copia el bloque, que no guarda nada, y lo que devuelve es el
    // evento que ha llegado o nada.
    let vigia = unsafe { NSEvent::add_local_monitor(botones, &bloque) };
    VIGIA.with(|v| *v.borrow_mut() = vigia);
}

/// Dice si el evento sigue su camino.
fn atender(e: &NSEvent) -> bool {
    // Las demás ventanas, el icono de la barra y el navegador tienen el menú de macOS, que ya sale al apretar.
    let suya = crate::sistema::es_la_ventana(e.window_number());
    let (marcha, hace) = paso(MARCHA.get(), e.event_type(), suya);
    MARCHA.set(marcha);
    match hace {
        Hace::Pasa => {}
        Hace::PasaYAvisa => {
            if let Some(donde) = en_la_ventana(e) {
                con_la_app(move |s, _| super::apretado(s, donde));
            }
            match como_si_se_soltara(e) {
                Some(aviso) => {
                    // SAFETY: es el hilo de la interfaz.
                    unsafe { NSApplication::shared_application() }.post_event(&aviso, true);
                }
                // Sin él se abre al soltar, como antes.
                None => MARCHA.set(Marcha::Suelto),
            }
        }
        Hace::Suelta => {
            if let Some(donde) = en_la_ventana(e) {
                con_la_app(move |s, tx| super::fuera::soltar(s, donde, tx));
            }
            return false;
        }
        Hace::Arrastra => {
            if let Some(donde) = en_la_ventana(e) {
                con_la_app(move |s, tx| super::fuera::arrastrar(s, donde, tx));
            }
        }
    }
    true
}

fn con_la_app(hacer: impl FnOnce(&mut State, &mut rune::Tx) + Send + 'static) {
    if let Some(asa) = crate::sistema::asa() {
        asa.update(hacer);
    }
}

/// Dónde ha sido, en puntos de su ventana contados desde arriba.
fn en_la_ventana(e: &NSEvent) -> Option<[f32; 2]> {
    let alto = e.window()?.content_view()?.bounds().size.height;
    let p = e.location_in_window();
    Some([p.x as f32, (alto - p.y) as f32])
}

/// El campo de un `CGEvent` que dice qué botón es.
const EL_BOTON: u32 = 3;
const EL_DERECHO: isize = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSetIntegerValueField(evento: *mut AnyObject, campo: u32, valor: i64);
}

/// El mismo evento, de soltar. Nada si no sale del botón derecho: el de verdad seguirá su camino.
fn como_si_se_soltara(e: &NSEvent) -> Option<Retained<NSEvent>> {
    de_soltar(
        e.location_in_window(),
        e.modifier_flags().0,
        e.timestamp(),
        e.window_number(),
    )
}

fn de_soltar(
    donde: NSPoint,
    teclas: usize,
    cuando: f64,
    ventana: isize,
) -> Option<Retained<NSEvent>> {
    // SAFETY: es el constructor de NSEvent para el ratón, con lo que trae uno que acaba de llegar; el contexto
    // puede ser nulo. Ese constructor no deja decir el botón y lo da por el izquierdo, así que se le pone a su
    // CGEvent, que vive lo que él, y se vuelve a leer. Se retiene lo que devuelve, que es suyo.
    let nuevo = unsafe {
        let hecho: *mut NSEvent = msg_send![
            class!(NSEvent),
            mouseEventWithType: NSEventType::RightMouseUp,
            location: donde,
            modifierFlags: teclas,
            timestamp: cuando,
            windowNumber: ventana,
            context: std::ptr::null_mut::<AnyObject>(),
            eventNumber: 0_isize,
            clickCount: 1_isize,
            pressure: 0.0_f32
        ];
        let hecho = Retained::retain_raw(hecho)?;
        let suyo: *mut AnyObject = msg_send![&*hecho, CGEvent];
        if suyo.is_null() {
            return None;
        }
        CGEventSetIntegerValueField(suyo, EL_BOTON, EL_DERECHO as i64);
        let nuevo: *mut NSEvent = msg_send![class!(NSEvent), eventWithCGEvent: suyo];
        Retained::retain_raw(nuevo)?
    };
    let vale = nuevo.event_type() == NSEventType::RightMouseUp
        && nuevo.button_number() == Some(EL_DERECHO)
        && nuevo.window_number() == ventana;
    vale.then_some(nuevo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_abre_al_apretar_y_se_elige_al_soltar() {
        let mut marcha = Marcha::default();
        let mut hace = |que| {
            let (nueva, h) = paso(marcha, que, true);
            marcha = nueva;
            h
        };
        assert_eq!(hace(NSEventType::RightMouseDown), Hace::PasaYAvisa);
        // El que ha puesto la app llega a la ventana, que abre el menú.
        assert_eq!(hace(NSEventType::RightMouseUp), Hace::Pasa);
        assert_eq!(hace(NSEventType::RightMouseDragged), Hace::Arrastra);
        // El de verdad, no: para ella ya se había soltado.
        assert_eq!(hace(NSEventType::RightMouseUp), Hace::Suelta);
        assert_eq!(hace(NSEventType::RightMouseUp), Hace::Pasa);
    }

    /// Rune mira el número del botón, no el tipo: con el del izquierdo el menú no salía en ningún sitio.
    #[test]
    fn el_aviso_de_soltar_es_del_boton_derecho() {
        let donde = NSPoint { x: 120.0, y: 80.0 };
        let aviso = de_soltar(donde, 0, 1.0, 0).expect("se puede hacer");
        assert_eq!(aviso.event_type(), NSEventType::RightMouseUp);
        assert_eq!(aviso.button_number(), Some(1));
        let p = aviso.location_in_window();
        assert!(
            (p.x - 120.0).abs() < 1.0 && (p.y - 80.0).abs() < 1.0,
            "{p:?}"
        );
    }

    /// Ni se manda un aviso ni se queda nadie sin su «soltar», tampoco si se cambia de ventana a medias.
    #[test]
    fn en_las_demas_ventanas_no_se_toca_nada() {
        let todos = [
            NSEventType::RightMouseDown,
            NSEventType::RightMouseDragged,
            NSEventType::RightMouseUp,
        ];
        let mut marcha = Marcha::Avisado;
        for que in todos {
            let (nueva, hace) = paso(marcha, que, false);
            assert_eq!((nueva, hace), (Marcha::Suelto, Hace::Pasa), "{que:?}");
            marcha = nueva;
        }
        assert_eq!(
            paso(marcha, NSEventType::RightMouseUp, true),
            (Marcha::Suelto, Hace::Pasa)
        );
    }
}

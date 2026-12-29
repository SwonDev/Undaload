//! Mientras el panel está abierto: cuándo se va solo. Como un menú, se cierra al pulsar en cualquier otro
//! sitio, al cambiar de app o de espacio y con Escape, aunque Undaload no sea la app activa. Perder el teclado
//! no basta para saberlo: macOS no siempre se lo ha dado.

use std::cell::RefCell;
use std::ptr::NonNull;

use rune::ShortcutId;
use rune_objc::app_kit::{NSEvent, NSEventMask, NSWorkspace};
use rune_objc::foundation::{NSNotification, NSNotificationCenter};
use rune_objc::{AnyObject, RcBlock, Retained, cf::NSString};

use crate::state::State;

/// Lo que avisa. Al soltarlo deja de mirar.
struct Vigia {
    clics: Option<Retained<AnyObject>>,
    avisos: Vec<Retained<AnyObject>>,
    escape: Option<ShortcutId>,
}

thread_local! {
    /// Solo en el hilo de la interfaz.
    static VIGIA: RefCell<Option<Vigia>> = const { RefCell::new(None) };
}

fn avisos_del_escritorio() -> Retained<NSNotificationCenter> {
    NSWorkspace::shared_workspace().notification_center()
}

fn cerrar() {
    if let Some(asa) = crate::sistema::asa() {
        asa.update(|s: &mut State, _| s.bandeja.cerrar_panel());
    }
}

/// Empieza a mirar. Escape, solo si el panel ha venido a por el teclado: arrastrando algo es de quien arrastra.
pub(super) fn poner(con_escape: bool) {
    let Some(asa) = crate::sistema::asa() else {
        return;
    };
    let pulsado = RcBlock::new(|_: NonNull<NSEvent>| {
        // En el propio icono decide él: si se cerrara aquí, al soltar el dedo se volvería a abrir.
        if !super::vivo::puntero_en_el_icono() {
            cerrar();
        }
    });
    let cambiado = RcBlock::new(|_: NonNull<NSNotification>| cerrar());
    let botones =
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
    // SAFETY: corre en el hilo de la interfaz y macOS copia los bloques, que no guardan nada. Lo que devuelven
    // se le da de vuelta al soltar el vigía.
    let (clics, avisos) = unsafe {
        let centro = avisos_del_escritorio();
        let avisos = [
            "NSWorkspaceDidActivateApplicationNotification",
            "NSWorkspaceActiveSpaceDidChangeNotification",
        ]
        .map(|n| centro.add_observer_for_name(Some(&NSString::from_str(n)), None, None, &cambiado));
        (NSEvent::add_global_monitor(botones, &pulsado), avisos)
    };
    // Sin él, el panel se cierra igual pulsando fuera.
    let escape = con_escape
        .then(|| {
            crate::sistema::atajo(t!("Escape").parse::<rune::Shortcut>().and_then(|tecla| {
                asa.register_shortcut(tecla, |s: &mut State, _| s.bandeja.escapar())
            }))
        })
        .flatten();
    let nuevo = Vigia {
        clics,
        avisos: avisos.into(),
        escape,
    };
    VIGIA.with(|v| *v.borrow_mut() = Some(nuevo));
}

/// Para probarlo en vivo sin tocar nada: lo mismo que avisa macOS al pasar a otra app.
pub(super) fn como_si_cambiara_de_app() {
    let que = NSString::from_str("NSWorkspaceDidActivateApplicationNotification");
    // SAFETY: en el hilo de la interfaz, con un nombre que vive lo que la llamada.
    unsafe { avisos_del_escritorio().post_notification_name(&que, None, None) };
}

/// Ya no hay panel.
pub(super) fn quitar() {
    VIGIA.with(|v| *v.borrow_mut() = None);
}

impl Drop for Vigia {
    fn drop(&mut self) {
        if let Some(clics) = self.clics.take() {
            // SAFETY: es el que dio macOS, sigue puesto y solo se quita una vez.
            unsafe { NSEvent::remove_monitor(&clics) };
        }
        let centro = avisos_del_escritorio();
        for aviso in &self.avisos {
            centro.remove_observer(aviso);
        }
        if let Some(escape) = self.escape.take()
            && let Some(asa) = crate::sistema::asa()
        {
            crate::sistema::soltar_atajo(asa.unregister_shortcut(escape));
        }
    }
}

//! La lista de virus se renueva sola con la app abierta, sin preguntar ni decir nada.
//!
//! Se mira si toca al despertar el Mac, al volver la red y cada unas horas, cuando a macOS le venga bien: hasta entonces no hay
//! ningún reloj en marcha. Al servidor se le pide como mucho una vez al día y, si pide esperar, se espera
//! ([`undaload_engines::firmas`]). Lo que se analizó con la vieja lo repite [`crate::runtime::vigilar`].

use std::cell::RefCell;

use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, Block, RcBlock, Retained, class, msg_send, objc_bool};
use undaload_sources::red_privada::Via;

use crate::runtime::Evento;
use crate::state::State;

const CADA: f64 = 4.0 * 60.0 * 60.0;
/// Lo que macOS puede adelantarlo o retrasarlo para juntarlo con otras cosas.
const HOLGURA: f64 = 2.0 * 60.0 * 60.0;
/// `NSQualityOfServiceBackground`.
const DE_FONDO: isize = 9;
/// `NSBackgroundActivityResultFinished`.
const HECHO: isize = 1;

thread_local! {
    /// El encargo que tiene macOS. Al soltarlo dejaría de avisar.
    static ENCARGO: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

pub(crate) fn empezar(s: &State) {
    if s.entorno.componentes().is_none() {
        return;
    }
    let buzon = s.entorno.buzon();
    let encargo = encargar(move || buzon.enviar(Evento::ListaDeVirus));
    ENCARGO.with(|e| *e.borrow_mut() = encargo);
}

/// Pide a macOS que llame a `avisar` cada [`CADA`], desde un hilo suyo y cuando el Mac esté tranquilo.
fn encargar(avisar: impl Fn() + Send + 'static) -> Option<Retained<AnyObject>> {
    let bloque = RcBlock::new(move |acabar: *mut Block<dyn Fn(isize)>| {
        avisar();
        // SAFETY: macOS pasa un bloque vivo `void (^)(NSBackgroundActivityResult)`, que hay que llamar una vez.
        if let Some(acabar) = unsafe { acabar.as_ref() } {
            acabar.call((HECHO,));
        }
    });
    let nombre = NSString::from_str("undaload.lista-de-virus");
    // SAFETY: `NSBackgroundActivityScheduler` se crea con un nombre y se le ponen sus propiedades antes de encargarle nada.
    // `init…` devuelve uno que ya es nuestro. Copia el bloque, y lo que lleva dentro puede ir a otro hilo.
    unsafe {
        let vacio: *mut AnyObject = msg_send![class!(NSBackgroundActivityScheduler), alloc];
        let encargo: *mut AnyObject = msg_send![vacio, initWithIdentifier: nombre.as_objc_ptr()];
        let encargo = Retained::from_retained(encargo)?;
        let (): () = msg_send![encargo.as_ptr(), setInterval: CADA];
        let (): () = msg_send![encargo.as_ptr(), setTolerance: HOLGURA];
        let (): () = msg_send![encargo.as_ptr(), setRepeats: objc_bool(true)];
        let (): () = msg_send![encargo.as_ptr(), setQualityOfService: DE_FONDO];
        let (): () = msg_send![encargo.as_ptr(), scheduleWithBlock: bloque.as_raw()];
        Some(encargo)
    }
}

/// Con la búsqueda privada la lista va por Tor, y si él no puede se hace lo mismo que con lo demás: lo decide el relevo.
pub(crate) fn en_privado(s: &State) {
    let infra = s.entorno.infra();
    if let (Some(componentes), Some(tor)) = (s.entorno.componentes(), infra.para_bajar_por_tor()) {
        componentes.en_privado(Some((tor, infra.relevo().clone())));
        leer_si_admite_tor(s);
    }
}

pub(crate) fn sin_privado(s: &State) {
    if let Some(componentes) = s.entorno.componentes() {
        componentes.en_privado(None);
    }
}

/// Lee si ClamAV ha dicho que no admite a quien llega por Tor. Solo hace falta para decirlo en Ajustes.
pub(crate) fn leer_si_admite_tor(s: &State) {
    let Some(componentes) = s.entorno.componentes().filter(|_| s.preferencias.privada) else {
        return;
    };
    let (componentes, buzon) = (componentes.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let dicho = tokio::task::spawn_blocking(move || componentes.lista_sin_tor()).await;
        if let Ok(dicho) = dicho {
            buzon.enviar(Evento::ListaSinTor(dicho));
        }
    });
}

/// Lo que dice su fila de Ajustes si ClamAV no admite a quien llega por Tor.
pub(crate) fn sin_tor(s: &State) -> Option<&'static str> {
    (s.preferencias.privada && s.lista_sin_tor).then(|| {
        if s.preferencias.si_tor_falla_esperar {
            t!("ClamAV no admite Tor y elegiste esperar: se prueba cada día")
        } else {
            t!("ClamAV no admite Tor: se renueva por tu conexión normal")
        }
    })
}

/// ¿Hay que dejarlo para luego? Se vuelve a mirar en cuanto cambie lo que lo frena.
fn espera(s: &State) -> bool {
    let sin_salida = match s.via {
        Via::Normal => false,
        Via::Tor => !s.tor.esta_lista(),
        Via::Avisando | Via::Esperando => true,
    };
    s.tranquilo || s.sin_red || s.preferencias.privada && sin_salida
}

/// Renueva la lista si tiene más de un día y nada lo desaconseja.
pub(crate) fn mirar(s: &State) {
    let Some(componentes) = s.entorno.componentes().cloned() else {
        return;
    };
    if espera(s) {
        return;
    }
    let (pulso, buzon) = (s.entorno.pulso.clone(), s.entorno.buzon());
    let en_privado = s.preferencias.privada;
    s.entorno.lanzar(async move {
        // Pregunta por la batería, lee el disco y espera a `freshclam`.
        let renovada = tokio::task::spawn_blocking(move || {
            let ha_llegado = componentes.motivo_sin_antivirus().is_none()
                && componentes.motivo_de_espera().is_none()
                && componentes.firmas().renovar_si_toca();
            (ha_llegado, componentes.lista_sin_tor())
        });
        let Ok((ha_llegado, sin_tor)) = renovada.await else {
            return;
        };
        if ha_llegado {
            // Hay algo que volver a mirar.
            pulso.notify_one();
        }
        if en_privado {
            buzon.enviar(Evento::ListaSinTor(sin_tor));
        }
    });
}

#[cfg(test)]
mod tests {
    use undaload_sources::EstadoTor;

    use super::*;

    #[test]
    fn espera_sin_red_en_modo_tranquilo_y_a_que_tor_este() {
        let mut s = State::default();
        assert!(!espera(&s));
        s.tranquilo = true;
        assert!(espera(&s));
        s.tranquilo = false;
        s.sin_red = true;
        assert!(espera(&s));
        s.sin_red = false;
        s.preferencias.privada = true;
        for estado in [EstadoTor::Conectando(40), EstadoTor::Volviendo] {
            s.tor = estado;
            assert!(espera(&s));
        }
        // Con él caído y ya avisado se sigue por la normal.
        s.via = Via::Normal;
        assert!(!espera(&s));
        s.via = Via::Tor;
        s.tor = EstadoTor::Lista;
        assert!(!espera(&s));
        s.via = Via::Esperando;
        assert!(espera(&s));
    }

    #[test]
    fn que_clamav_no_admite_tor_se_dice_solo_en_privado() {
        let mut s = State {
            lista_sin_tor: true,
            ..State::default()
        };
        assert_eq!(sin_tor(&s), None);
        s.preferencias.privada = true;
        assert!(sin_tor(&s).is_some_and(|d| d.contains("tu conexión normal")));
        s.preferencias.si_tor_falla_esperar = true;
        assert!(sin_tor(&s).is_some_and(|d| d.contains("elegiste esperar")));
    }

    /// Se le encarga de verdad y se le quita: no llega a sonar.
    #[test]
    fn macos_admite_el_encargo() {
        let encargo = encargar(|| {}).expect("encargo");
        // SAFETY: es un `NSBackgroundActivityScheduler` vivo.
        let (cada, holgura): (f64, f64) = unsafe {
            let dicho = (
                msg_send![encargo.as_ptr(), interval],
                msg_send![encargo.as_ptr(), tolerance],
            );
            let (): () = msg_send![encargo.as_ptr(), invalidate];
            dicho
        };
        assert_eq!((cada, holgura), (CADA, HOLGURA));
    }
}

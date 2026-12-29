//! La rueda y los dedos sobre la imagen: arriba y abajo, el volumen; a los lados, el tiempo; y abriendo o
//! cerrando dos dedos, pantalla completa.

use std::sync::OnceLock;

use rune::{GesturePhase, MagnifyEvent, Tx, WheelEvent};

use super::{Fase, alternar_pantalla, arrastrar, poner_volumen, saltar, salto, tele};
use crate::state::State;

/// Lo que hay que mover para que cambie el volumen un punto, en puntos de pantalla.
const PUNTOS_POR_CIENTO: f32 = 3.0;
/// Segundos por punto de pantalla: de lado a lado del panel táctil, un minuto y medio.
const SEGUNDOS_POR_PUNTO: f64 = 0.15;
/// Hasta aquí no se sabe todavía hacia dónde van los dedos.
const DUDA: f32 = 4.0;
/// Lo que cambia el volumen cada muesca de un ratón.
const MUESCA: f64 = 5.0;
/// Lo que hay que abrir o cerrar los dedos.
const PELLIZCO: f32 = 0.18;

/// Hacia dónde va el gesto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Eje {
    Volumen,
    Tiempo,
}

/// Por dónde va el gesto que está en marcha.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rueda {
    eje: Option<Eje>,
    suma: (f32, f32),
    /// Dónde estaba al empezar a moverlo por el tiempo.
    desde: f64,
    pellizco: f32,
}

/// ¿El contenido sigue a los dedos? Es un ajuste de macOS, y con el contrario arriba es al revés.
fn natural() -> bool {
    static NATURAL: OnceLock<bool> = OnceLock::new();
    *NATURAL.get_or_init(|| {
        use rune_objc::foundation::NSString;
        use rune_objc::{AnyObject, class, msg_send};
        let clave = NSString::from_str("com.apple.swipescrolldirection");
        // SAFETY: son métodos de NSUserDefaults que valen desde cualquier hilo, con una clave viva.
        unsafe {
            let suyos: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
            let hay: *mut AnyObject = msg_send![suyos, objectForKey: clave.as_objc_ptr()];
            hay.is_null() || msg_send![suyos, boolForKey: clave.as_objc_ptr()]
        }
    })
}

/// Atiende un movimiento. Dice si era para el vídeo.
pub fn mover(s: &mut State, ev: WheelEvent, tx: &mut Tx) -> bool {
    let _ = tx;
    let Some(v) = s.viendo.as_ref().filter(|v| v.fase == Fase::Abierto) else {
        return false;
    };
    let (ahora, dura) = (v.ahora(), v.duracion);
    v.movido.set(true);
    s.cine.tocado();
    let signo = if natural() { -1.0 } else { 1.0 };
    let (arriba, derecha) = (ev.dy * signo, -ev.dx * signo);
    if !ev.precise {
        // Una rueda de ratón: cada muesca, un paso.
        if ev.dy != 0.0 {
            subir(s, f64::from(arriba.signum()) * MUESCA);
        } else if ev.dx != 0.0 {
            let cuanto = salto(s) * f64::from(derecha.signum());
            saltar(s, cuanto);
        }
        return true;
    }
    if ev.phase == GesturePhase::Began && !ev.momentum {
        s.cine.rueda = Rueda::default();
    }
    // Con los dedos ya levantados no se sigue: nadie quiere que el volumen se vaya solo.
    if ev.momentum {
        return true;
    }
    let r = &mut s.cine.rueda;
    r.suma.0 += derecha;
    r.suma.1 += arriba;
    if r.eje.is_none() && r.suma.0.abs().max(r.suma.1.abs()) >= DUDA {
        r.eje = Some(if r.suma.0.abs() > r.suma.1.abs() {
            Eje::Tiempo
        } else {
            Eje::Volumen
        });
        r.desde = ahora;
    }
    let r = *r;
    let acaba = ev.phase == GesturePhase::Ended;
    match (r.eje, dura) {
        (Some(Eje::Volumen), _) => {
            let pasos = (r.suma.1 / PUNTOS_POR_CIENTO).trunc();
            if pasos != 0.0 {
                s.cine.rueda.suma.1 -= pasos * PUNTOS_POR_CIENTO;
                subir(s, f64::from(pasos));
            }
        }
        (Some(Eje::Tiempo), Some(dura)) => {
            let destino = r.desde + f64::from(r.suma.0) * SEGUNDOS_POR_PUNTO;
            let destino = destino.clamp(0.0, (dura - 0.5).max(0.0));
            if acaba && ev.cancelled {
                arrastrar(s, r.desde, true);
            } else {
                arrastrar(s, destino, acaba);
            }
        }
        _ => {}
    }
    if acaba {
        s.cine.rueda = Rueda::default();
    }
    true
}

/// Sube el volumen hasta el cien; de ahí para arriba solo se llega con el teclado, a propósito.
fn subir(s: &mut State, cuanto: f64) {
    let actual = f64::from(tele::sonido(s).map_or(0.0, |(v, _)| v));
    let tope = actual.max(100.0);
    let destino = (actual + cuanto).clamp(0.0, tope);
    poner_volumen(s, destino, true);
    if let Some(v) = s.viendo.as_mut().filter(|v| !v.de_audio) {
        v.decir(tf!("Volumen: {destino:.0} %"));
    }
}

/// Dos dedos que se abren ponen pantalla completa, y que se cierran, la quitan.
pub fn pellizcar(s: &mut State, ev: MagnifyEvent, tx: &mut Tx) -> bool {
    if ev.wheel || s.viendo.is_none() {
        return false;
    }
    if ev.phase == GesturePhase::Began {
        s.cine.rueda.pellizco = 0.0;
    }
    s.cine.rueda.pellizco += ev.delta;
    let cuanto = s.cine.rueda.pellizco;
    let entera = s.viendo.as_ref().is_some_and(|v| v.entera.get());
    if (cuanto > PELLIZCO && !entera) || (cuanto < -PELLIZCO && entera) {
        // Hasta el gesto siguiente no vuelve a contar.
        s.cine.rueda.pellizco = f32::NEG_INFINITY * cuanto.signum();
        alternar_pantalla(s, tx);
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_reproductor::Orden;

    use super::*;
    use crate::reproduccion::Viendo;

    fn dedos(dx: f32, dy: f32, phase: GesturePhase) -> WheelEvent {
        let mut ev = WheelEvent::default();
        (ev.dx, ev.dy, ev.phase, ev.precise) = (dx, dy, phase, true);
        ev
    }

    #[test]
    fn un_gesto_va_al_volumen_o_al_tiempo_y_no_cambia_de_idea() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(100.0, 900.0, 0.5);
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        s.preferencias.volumen = 50.0;
        let signo = if natural() { 1.0 } else { -1.0 };
        let mut tx = Tx::default();
        mover(
            &mut s,
            dedos(0.0, -30.0 * signo, GesturePhase::Began),
            &mut tx,
        );
        mover(
            &mut s,
            dedos(-60.0, -30.0 * signo, GesturePhase::Moved),
            &mut tx,
        );
        mover(&mut s, dedos(0.0, 0.0, GesturePhase::Ended), &mut tx);
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Volumen(70.0)));
        assert!(
            !ordenes
                .borrow()
                .iter()
                .any(|o| matches!(o, Orden::Ir { .. }))
        );
        mover(
            &mut s,
            dedos(40.0 * signo, 3.0, GesturePhase::Began),
            &mut tx,
        );
        mover(
            &mut s,
            dedos(60.0 * signo, 0.0, GesturePhase::Ended),
            &mut tx,
        );
        let ultima = ordenes.borrow().last().cloned();
        assert_eq!(
            ultima,
            Some(Orden::Ir {
                segundo: 115.0,
                exacto: true
            })
        );
        // Con la rueda no se pasa del cien.
        for _ in 0..40 {
            mover(
                &mut s,
                dedos(0.0, -30.0 * signo, GesturePhase::Began),
                &mut tx,
            );
        }
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Volumen(100.0)));
    }
}

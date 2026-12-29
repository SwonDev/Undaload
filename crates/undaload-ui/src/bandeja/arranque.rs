//! Si la app se abre con ventana o directamente en la barra de menús, como al iniciar sesión.
//!
//! La ventana se decide antes de que macOS diga por qué ha abierto la app. Por eso, si la sesión acaba de
//! empezar, se arranca sin ella y se abre enseguida si resulta que la ha abierto la persona.

use std::cell::Cell;
use std::process::Command;

use rune_objc::{AnyObject, class, msg_send};

use crate::preferencias::Preferencias;

/// Lo que puede tardar macOS en abrir lo del inicio de sesión, en minutos.
const RECIEN: u32 = 5;

/// Cómo empieza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Como {
    EnLaBarra,
    /// Se arrancó sin ventana, y hace falta.
    ConVentana,
}

thread_local! {
    /// Solo si se arrancó sin ventana. Se mira una vez.
    static COMO: Cell<Option<Como>> = const { Cell::new(None) };
}

/// Lo que toca hacer al empezar, la primera vez que se pregunta.
pub(super) fn como() -> Option<Como> {
    COMO.with(Cell::take)
}

/// ¿Conviene arrancar sin ventana? Solo si la persona lo quiere así y la sesión acaba de empezar.
#[must_use]
pub fn sin_ventana() -> bool {
    let ajustes = crate::runtime::carpeta_de_datos()
        .and_then(|datos| std::fs::read(datos.join("ajustes.json")).ok());
    ajustes.is_some_and(|a| la_quiere_en_la_barra(&a))
        && minutos_de_sesion().is_some_and(|m| m <= RECIEN)
        && rune::login_item::status().is_enabled()
}

/// Solo mira: si los ajustes están dañados, arreglarlos y contarlo le toca a quien los abre después.
fn la_quiere_en_la_barra(ajustes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(ajustes).is_ok_and(|a| {
        a["iniciar_en_la_barra"]
            .as_bool()
            .unwrap_or_else(|| Preferencias::default().iniciar_en_la_barra)
    })
}

/// Se ha arrancado sin ventana. Hay que llamarlo mientras macOS abre la app, que es cuando dice por qué.
pub fn al_arrancar(puesta_al_dia: bool) {
    let como = if puesta_al_dia || la_abre_la_sesion() != Some(false) {
        Como::EnLaBarra
    } else {
        Como::ConVentana
    };
    COMO.with(|c| c.set(Some(como)));
}

const fn letras(cuatro: [u8; 4]) -> u32 {
    u32::from_be_bytes(cuatro)
}

/// ¿La ha abierto macOS al iniciar sesión? Nada, si no lo dice.
fn la_abre_la_sesion() -> Option<bool> {
    // SAFETY: son lecturas de NSAppleEventManager en el hilo de la interfaz, y se comprueba lo que puede
    // ser nulo.
    unsafe {
        let gestor: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let suceso: *mut AnyObject = msg_send![gestor, currentAppleEvent];
        if suceso.is_null() {
            return None;
        }
        let cual: u32 = msg_send![suceso, eventID];
        if cual != letras(*b"oapp") {
            return Some(false);
        }
        let dato: *mut AnyObject = msg_send![suceso, paramDescriptorForKeyword: letras(*b"prdt")];
        if dato.is_null() {
            return Some(false);
        }
        let por_que: u32 = msg_send![dato, enumCodeValue];
        Some(por_que == letras(*b"lgit"))
    }
}

/// Cuántos minutos hace que se inició sesión en este Mac.
fn minutos_de_sesion() -> Option<u32> {
    let leer = |orden: &str, argumentos: &[&str]| {
        let salida = Command::new(orden)
            .env("LC_ALL", "C")
            .args(argumentos)
            .output()
            .ok()?;
        String::from_utf8(salida.stdout).ok()
    };
    minutos_entre(
        &leer("/usr/bin/who", &[])?,
        &leer("/bin/date", &["+%b %e %H:%M"])?,
    )
}

/// De la línea de la pantalla en `who` («ana console Dec 23 15:02») a la fecha de ahora.
fn minutos_entre(who: &str, ahora: &str) -> Option<u32> {
    let minuto = |mes: &str, dia: &str, hora: &str| {
        const MESES: &str = "JanFebMarAprMayJunJulAugSepOctNovDec";
        let mes = u32::try_from(MESES.find(mes)? / 3).ok()?;
        let (h, m) = hora.split_once(':')?;
        let dia: u32 = dia.parse().ok()?;
        // Meses de 31 días: solo importa si han pasado unos minutos.
        Some(((mes * 31 + dia) * 24 + h.parse::<u32>().ok()?) * 60 + m.parse::<u32>().ok()?)
    };
    let suya = who.lines().find_map(|l| {
        let mut p = l.split_whitespace().skip(1);
        (p.next()? == "console").then_some(())?;
        minuto(p.next()?, p.next()?, p.next()?)
    })?;
    let mut a = ahora.split_whitespace();
    minuto(a.next()?, a.next()?, a.next()?)?.checked_sub(suya)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_si_la_sesion_acaba_de_empezar() {
        let who = "ana              console      Dec 23 15:02 \nana              ttys001      Dec 23 15:03 \n";
        assert_eq!(minutos_entre(who, "Dec 23 15:04\n"), Some(2));
        assert_eq!(minutos_entre(who, "Dec 24 15:02"), Some(24 * 60));
        assert_eq!(minutos_entre(who, "Dec 23 15:01"), None);
        assert_eq!(
            minutos_entre("ana ttys001 Dec 23 15:03", "Dec 23 15:04"),
            None
        );
        assert_eq!(minutos_entre("", ""), None);
    }

    #[test]
    fn manda_lo_elegido_y_con_los_ajustes_danados_se_abre_la_ventana() {
        assert!(la_quiere_en_la_barra(br#"{"iniciar_en_la_barra":true}"#));
        assert!(la_quiere_en_la_barra(b"{}"), "los de antes no lo dicen");
        assert!(!la_quiere_en_la_barra(br#"{"iniciar_en_la_barra":false}"#));
        assert!(!la_quiere_en_la_barra(b"{roto"));
    }

    #[test]
    fn sin_que_macos_diga_nada_no_se_inventa() {
        assert_eq!(la_abre_la_sesion(), None);
        al_arrancar(true);
        assert_eq!(como(), Some(Como::EnLaBarra));
        assert_eq!(como(), None);
    }
}

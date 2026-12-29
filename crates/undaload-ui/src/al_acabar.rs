//! Qué hace el Mac cuando no queda nada por bajar: nada, cerrar Undaload, dormir o apagarse.
//!
//! No se guarda en ningún sitio: vale para esta vez y se olvida al hacerlo, antes de hacerlo. Dormir y apagar
//! avisan un minuto antes, y ese minuto se para con un botón o con que empiece algo nuevo.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::Tx;

use crate::avisos_del_mac::{AvisoDelMac, Destino};
use crate::errores::Sujeto;
use crate::marcha::Marcha;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Con qué nombre se da a macOS el aviso del último minuto.
pub(crate) const AVISO: &str = "por-apagar";

/// Lo elegido para cuando acabe todo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlAcabar {
    #[default]
    Nada,
    /// Cerrar Undaload.
    Salir,
    /// Dormir el Mac.
    Dormir,
    /// Apagar el Mac.
    Apagar,
}

impl AlAcabar {
    pub const TODOS: [Self; 4] = [Self::Nada, Self::Salir, Self::Dormir, Self::Apagar];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Nada => t!("Nada"),
            Self::Salir => t!("Salir"),
            Self::Dormir => t!("Dormir"),
            Self::Apagar => t!("Apagar"),
        }
    }
}

/// Lo que tiene que llevar sin quedar nada para darlo por acabado. Entre que algo termina y se empieza a
/// analizar, o entre que un motor lo acepta y lo enseña, parece que no hay nada; y los motores se miran cada
/// cinco segundos.
const SIN_NADA: Duration = Duration::from_secs(20);
/// Lo que se avisa antes de dormir o apagar.
pub const ANTES: Duration = Duration::from_secs(60);

/// Quien duerme o apaga el Mac.
pub type Poder = Arc<dyn Fn(AlAcabar) -> Result<(), String> + Send + Sync>;

/// Hasta que la app de verdad pone el suyo no se duerme ni se apaga nada.
pub fn sin_poder() -> Poder {
    Arc::new(|_| Err(t!("Aquí no se puede dormir ni apagar el Mac").to_owned()))
}

/// Elige qué hacer. Apagar necesita que macOS deje a Undaload pedirlo: se pregunta ahora, con la persona delante,
/// y no cuando ya no esté.
pub fn elegir(s: &mut State, que: AlAcabar) {
    s.bandeja.al_acabar = que;
    s.bandeja.sin_nada = None;
    s.bandeja.cuenta_atras = None;
    if matches!(s.dialogo, Some(Dialogo::PorApagar)) {
        s.dialogo = None;
    }
    if que == AlAcabar::Apagar && crate::sistema::asa().is_some() {
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            // Contestar a macOS puede llevar un rato.
            let deja = tokio::task::spawn_blocking(mac::deja_apagar).await;
            if !deja.unwrap_or(false) {
                buzon.enviar(Evento::NoDejaApagar);
            }
        });
    }
}

/// macOS no deja: se dice y se vuelve a no hacer nada, que es lo que habría pasado.
pub(crate) fn no_deja(s: &mut State) {
    if s.bandeja.al_acabar == AlAcabar::Apagar {
        elegir(s, AlAcabar::Nada);
        s.avisar(Tono::Mal(Sujeto::LaApp), t!("macOS no deja a Undaload apagar el Mac. Se cambia en Ajustes del Sistema, en Privacidad y seguridad, \
             Automatización"));
    }
}

/// Lo que queda para dormir o apagar, en segundos.
pub fn quedan(s: &State, ahora: Instant) -> Option<u64> {
    let desde = s.bandeja.cuenta_atras?;
    let lleva = ahora.saturating_duration_since(desde);
    Some(ANTES.saturating_sub(lleva).as_secs_f64().ceil() as u64)
}

/// En cada vuelta: si hace un rato que no queda nada, hace lo elegido. Dice si la app se cierra.
pub(crate) fn latir(s: &mut State, m: Marcha, ahora: Instant, tx: &mut Tx) -> bool {
    let que = s.bandeja.al_acabar;
    if que == AlAcabar::Nada || m.por_acabar() {
        s.bandeja.sin_nada = None;
        if s.bandeja.cuenta_atras.take().is_some() && matches!(s.dialogo, Some(Dialogo::PorApagar))
        {
            // Ha empezado algo nuevo: se espera también a eso.
            s.dialogo = None;
        }
        return false;
    }
    let desde = *s.bandeja.sin_nada.get_or_insert(ahora);
    let lleva = ahora.saturating_duration_since(desde);
    if lleva < SIN_NADA {
        crate::reloj::Reloj::PorApagar.en(tx, SIN_NADA - lleva);
        return false;
    }
    if que == AlAcabar::Salir {
        s.bandeja.al_acabar = AlAcabar::Nada;
        tx.quit();
        return true;
    }
    if s.escribiendo() {
        // Quien está escribiendo está delante del Mac: ni se le tapa ni se le apaga.
        s.bandeja.sin_nada = None;
        return false;
    }
    if s.bandeja.cuenta_atras.is_none() {
        s.bandeja.cuenta_atras = Some(ahora);
        s.poner(Dialogo::PorApagar);
        crate::sistema::abrir_ventana();
        avisar_del_minuto(s, que);
    }
    if quedan(s, ahora).is_some_and(|q| q > 0) {
        crate::reloj::Reloj::PorApagar.en(tx, Duration::from_secs(1));
        return false;
    }
    // Se olvida antes de hacerlo: al despertar, o al abrir otra vez, no puede volver a pasar.
    s.bandeja.al_acabar = AlAcabar::Nada;
    s.bandeja.cuenta_atras = None;
    s.bandeja.sin_nada = None;
    s.dialogo = None;
    crate::disposicion::guardar_ya(s);
    s.entorno.asentar(true);
    if let Err(motivo) = (s.poder)(que) {
        s.avisar(Tono::Mal(Sujeto::llamado(t!("Al acabar"))), motivo);
    }
    false
}

/// Dice que queda un minuto, también fuera de la ventana. Solo lo dice: la cuenta va aparte.
pub(crate) fn avisar_del_minuto(s: &mut State, que: AlAcabar) {
    let titulo = match que {
        AlAcabar::Apagar => t!("El Mac se apaga en un minuto"),
        _ => t!("El Mac se duerme en un minuto"),
    };
    s.anuncios.push(titulo.to_owned());
    crate::sistema::avisar(
        s.permiso_avisos,
        &AvisoDelMac::nuevo(
            AVISO,
            titulo,
            t!("Ya ha acabado todo. Ábreme si quieres pararlo."),
            Destino::Descargas,
        ),
    );
}

pub(crate) mod mac {
    use std::process::{Command, Stdio};

    use rune_objc::foundation::NSString;
    use rune_objc::{AnyObject, class, msg_send};

    use super::AlAcabar;

    const QUIEN_APAGA: &str = "com.apple.loginwindow";
    const DEL_SISTEMA: u32 = u32::from_be_bytes(*b"aevt");
    const APAGAR: u32 = u32::from_be_bytes(*b"shut");
    /// `kAENoReply`.
    const SIN_RESPUESTA: usize = 1;

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn AEDeterminePermissionToAutomateTarget(
            destino: *const std::ffi::c_void,
            clase: u32,
            suceso: u32,
            preguntar: u8,
        ) -> i32;
    }

    /// Duerme o apaga el Mac. Las demás apps guardan lo suyo antes, como al apagarlo desde el menú.
    pub fn hacer(que: AlAcabar) -> Result<(), String> {
        match que {
            AlAcabar::Dormir => {
                let hecho = Command::new("/usr/bin/pmset")
                    .arg("sleepnow")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                match hecho {
                    Ok(fin) if fin.success() => Ok(()),
                    _ => Err(t!("macOS no ha querido dormirse").to_owned()),
                }
            }
            AlAcabar::Apagar if pedir_apagado() => Ok(()),
            AlAcabar::Apagar => Err(t!("macOS no ha dejado apagar el Mac").to_owned()),
            AlAcabar::Nada | AlAcabar::Salir => Ok(()),
        }
    }

    /// ¿Deja macOS que Undaload pida apagar? La primera vez se lo pregunta a la persona. No apaga nada.
    pub fn deja_apagar() -> bool {
        let id = NSString::from_str(QUIEN_APAGA);
        // SAFETY: el descriptor lo da el sistema y vive hasta el final del bloque de autoliberación del hilo; se
        // comprueba que no sea nulo antes de leer su estructura.
        unsafe {
            let destino: *mut AnyObject = msg_send![
                class!(NSAppleEventDescriptor),
                descriptorWithBundleIdentifier: id.as_objc_ptr()
            ];
            if destino.is_null() {
                return false;
            }
            let datos: *const std::ffi::c_void = msg_send![destino, aeDesc];
            !datos.is_null()
                && AEDeterminePermissionToAutomateTarget(datos, DEL_SISTEMA, APAGAR, 1) == 0
        }
    }

    fn pedir_apagado() -> bool {
        let id = NSString::from_str(QUIEN_APAGA);
        // SAFETY: son objetos que da el sistema, comprobados antes de usarlos; el error no se pide.
        unsafe {
            let destino: *mut AnyObject = msg_send![
                class!(NSAppleEventDescriptor),
                descriptorWithBundleIdentifier: id.as_objc_ptr()
            ];
            if destino.is_null() {
                return false;
            }
            let suceso: *mut AnyObject = msg_send![
                class!(NSAppleEventDescriptor),
                appleEventWithEventClass: DEL_SISTEMA,
                eventID: APAGAR,
                targetDescriptor: destino,
                returnID: -1_i16,
                transactionID: 0_i32
            ];
            if suceso.is_null() {
                return false;
            }
            let nada = std::ptr::null_mut::<*mut AnyObject>();
            let respuesta: *mut AnyObject = msg_send![suceso, sendEventWithOptions: SIN_RESPUESTA, timeout: 10.0_f64, error: nada];
            !respuesta.is_null()
        }
    }
}

#[cfg(test)]
mod tests;

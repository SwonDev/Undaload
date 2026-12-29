//! «Has copiado un enlace. ¿Lo bajo?», al volver a la app. Lo copiado no se lee hasta que se dice que sí: a
//! macOS solo se le pregunta si ha cambiado y si parece un enlace, que es lo que no necesita permiso.

use std::sync::Arc;

use crate::errores::{Aviso, Lleva};
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Lo que se puede saber del portapapeles sin leerlo.
pub trait Portapapeles: Send + Sync {
    /// Sube cada vez que alguien copia algo.
    fn cuenta(&self) -> isize;
    /// Contesta si lo que hay parece un enlace.
    fn parece_enlace(&self, contesta: Box<dyn Fn(bool) + Send + Sync>);
}

/// Lo que se recuerda de una vez a otra.
#[derive(Clone, Default)]
pub struct Copiado {
    /// Sin él no se mira nada: las pruebas no tocan el portapapeles de nadie.
    pub donde: Option<Arc<dyn Portapapeles>>,
    /// Lo que había la última vez que la app estuvo delante. Hasta entonces no se avisa: lo copiado antes de
    /// abrirla no tiene por qué ser para ella.
    cuenta: Option<isize>,
    delante: bool,
}

/// Mira si se ha vuelto a la app con algo recién copiado.
pub(crate) fn latir(s: &mut State, delante: bool) {
    let antes = std::mem::replace(&mut s.copiado.delante, delante);
    let Some(donde) = s.copiado.donde.clone().filter(|_| antes != delante) else {
        return;
    };
    let ahora = donde.cuenta();
    let cambia = s.copiado.cuenta.replace(ahora).is_some_and(|c| c != ahora);
    if !delante || !cambia || !s.preferencias.avisar_de_copiado || s.dialogo.is_some() {
        return;
    }
    let (buzon, pulso) = (s.entorno.buzon(), s.entorno.pulso.clone());
    donde.parece_enlace(Box::new(move |si| {
        if si {
            buzon.enviar(Evento::Copiado);
            pulso.notify_one();
        }
    }));
}

pub(crate) fn ofrecer(s: &mut State) {
    s.poner_aviso(Aviso {
        texto: t!("Has copiado un enlace. ¿Lo descargo?").to_owned(),
        detalle: String::new(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::LoCopiado),
    });
}

pub(crate) mod mac {
    use rune_objc::foundation::{NSArray, NSString};
    use rune_objc::{AnyObject, BOOL, RcBlock, class, from_objc_bool, msg_send};

    /// El portapapeles de macOS.
    pub struct General;

    /// `NSPasteboardTypeURL`: el navegador lo pone al copiar un enlace, también uno magnet.
    const UN_ENLACE: &str = "public.url";

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSPasteboardDetectionPatternLink: *mut AnyObject;
    }

    /// ¿Está la app delante de las demás? Solo desde el hilo principal.
    pub fn delante() -> bool {
        // SAFETY: se llama desde el latido, que va en el hilo principal, lo único que pide AppKit.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let si: BOOL = msg_send![app, isActive];
            from_objc_bool(si)
        }
    }

    fn general() -> *mut AnyObject {
        // SAFETY: es un objeto compartido que vive lo que la app.
        unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
    }

    impl super::Portapapeles for General {
        fn cuenta(&self) -> isize {
            // SAFETY: solo lee un número de un objeto que vive lo que la app.
            unsafe { msg_send![general(), changeCount] }
        }

        fn parece_enlace(&self, contesta: Box<dyn Fn(bool) + Send + Sync>) {
            let tipo = NSString::from_str(UN_ENLACE);
            // SAFETY: AppKit copia el bloque mientras lo necesita, y es `Send` y `Sync` porque contesta desde otro
            // hilo. El patrón es una constante de AppKit, que está desde macOS 15.4.
            unsafe {
                let tipos = NSArray::from_ptrs(&[tipo.as_objc_ptr()]);
                let hay: *mut AnyObject =
                    msg_send![general(), availableTypeFromArray: tipos.as_objc_ptr()];
                if !hay.is_null() {
                    return contesta(true);
                }
                let suelto = NSArray::from_ptrs(&[NSPasteboardDetectionPatternLink.cast_const()]);
                let patrones: *mut AnyObject =
                    msg_send![class!(NSSet), setWithArray: suelto.as_objc_ptr()];
                let bloque = RcBlock::new(move |hallados: *mut AnyObject, _: *mut AnyObject| {
                    let cuantos: usize = if hallados.is_null() {
                        0
                    } else {
                        msg_send![hallados, count]
                    };
                    contesta(cuantos > 0);
                });
                let () = msg_send![
                    general(),
                    detectPatternsForPatterns: patrones,
                    completionHandler: &*bloque
                ];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicIsize, Ordering};

    use super::*;

    struct Mentira {
        cuenta: AtomicIsize,
        preguntas: AtomicIsize,
    }

    impl Portapapeles for Mentira {
        fn cuenta(&self) -> isize {
            self.cuenta.load(Ordering::Relaxed)
        }
        fn parece_enlace(&self, _: Box<dyn Fn(bool) + Send + Sync>) {
            self.preguntas.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn solo_se_pregunta_al_volver_con_algo_copiado_fuera() {
        let suyo = Arc::new(Mentira {
            cuenta: AtomicIsize::new(4),
            preguntas: AtomicIsize::new(0),
        });
        let mut s = State::default();
        s.copiado.donde = Some(suyo.clone());
        let preguntas = || suyo.preguntas.load(Ordering::Relaxed);
        latir(&mut s, true);
        assert_eq!(preguntas(), 0, "lo de antes de abrirla no es para ella");
        // Copiar desde la propia app no cuenta.
        suyo.cuenta.store(5, Ordering::Relaxed);
        latir(&mut s, true);
        latir(&mut s, false);
        latir(&mut s, true);
        assert_eq!(preguntas(), 0);
        latir(&mut s, false);
        suyo.cuenta.store(6, Ordering::Relaxed);
        latir(&mut s, true);
        latir(&mut s, true);
        assert_eq!(preguntas(), 1);
        s.preferencias.avisar_de_copiado = false;
        latir(&mut s, false);
        suyo.cuenta.store(7, Ordering::Relaxed);
        latir(&mut s, true);
        assert_eq!(preguntas(), 1, "apagado no se mira");
    }

    #[test]
    fn el_aviso_se_puede_aceptar_de_un_gesto() {
        let mut s = State::default();
        ofrecer(&mut s);
        assert_eq!(s.aviso.and_then(|a| a.lleva), Some(Lleva::LoCopiado));
    }
}

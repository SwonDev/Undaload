//! Soltar un enlace o un archivo en el icono de la barra de menús. Rune solo recoge archivos, y lo que se
//! arrastra desde un navegador es una dirección: se pone encima del botón una vista que no se ve ni estorba al
//! pulsar, y que recoge las dos cosas.

use std::cell::RefCell;
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::OnceLock;

use rune_objc::app_kit::{NSApplication, NSPasteboard, NSView};
use rune_objc::foundation::{NSArray, NSString};
use rune_objc::{
    AnyObject, BOOL, CGPoint, Class, Imp, NO, Retained, Sel, class, lookup_class, msg_send,
    objc_bool, register_once, sel,
};

/// Lo que se mira de lo arrastrado, por orden: una dirección dice más que el texto que la acompaña.
const ARCHIVO: &str = "public.file-url";
const DIRECCION: &str = "public.url";
const TEXTO: &str = "public.utf8-plain-text";
/// `NSDragOperationCopy`.
const COPIAR: usize = 1;

/// Lo que se ha soltado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Soltado {
    Archivos(Vec<PathBuf>),
    Enlaces(String),
}

type Recoger = Box<dyn Fn(Soltado)>;
type Entrar = Box<dyn Fn()>;

thread_local! {
    /// A quién se le da. Todo esto ocurre en el hilo de la interfaz.
    static RECOGE: RefCell<Option<Recoger>> = const { RefCell::new(None) };
    /// A quién se avisa de que hay algo cogido encima.
    static ENTRA: RefCell<Option<Entrar>> = const { RefCell::new(None) };
}

/// Lo que trae el portapapeles de un arrastre, si se puede bajar algo de ello.
fn leer(p: &NSPasteboard) -> Option<Soltado> {
    let todos = |tipo: &str| -> Vec<String> {
        let tipo = NSString::from_str(tipo);
        let articulos = p.pasteboard_items();
        articulos
            .iter()
            .flat_map(|a| (0..a.count()).filter_map(|i| a.object_at_index(i)))
            .filter_map(|a| {
                // SAFETY: es un `NSPasteboardItem`, y lo que devuelve es nulo o un texto vivo.
                let texto: *mut AnyObject =
                    unsafe { msg_send![a.as_ptr(), stringForType: tipo.as_ptr()] };
                // SAFETY: lo mismo.
                unsafe { NSString::retain_ptr(texto.cast()) }.map(|t| t.to_string())
            })
            .collect()
    };
    // Un `.torrent` se baja y de lo demás se pregunta: lo reparte quien lo recoge.
    let archivos: Vec<PathBuf> = todos(ARCHIVO).iter().filter_map(|u| ruta_de(u)).collect();
    if !archivos.is_empty() {
        return Some(Soltado::Archivos(archivos));
    }
    [DIRECCION, TEXTO]
        .into_iter()
        .map(|tipo| todos(tipo).join("\n"))
        .find(|t| {
            let enlaces = crate::enlace::Enlace::varios(t);
            enlaces
                .iter()
                .any(|e| !matches!(e, crate::enlace::Enlace::Archivo(_)))
        })
        .map(Soltado::Enlaces)
}

/// La ruta de un `file://`, también si macOS la da por su número.
fn ruta_de(direccion: &str) -> Option<PathBuf> {
    let texto = NSString::from_str(direccion);
    // SAFETY: son lecturas de NSURL con un texto vivo; lo que devuelven es nulo o un objeto vivo.
    unsafe {
        let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: texto.as_ptr()];
        if url.is_null() {
            return None;
        }
        let suya: *mut AnyObject = msg_send![url, filePathURL];
        if suya.is_null() {
            return None;
        }
        let ruta: *mut AnyObject = msg_send![suya, path];
        NSString::retain_ptr(ruta.cast()).map(|r| PathBuf::from(r.to_string()))
    }
}

unsafe fn arrastrado(info: *mut AnyObject) -> Option<Soltado> {
    // SAFETY: AppKit da un `NSDraggingInfo` vivo; su portapapeles es nulo o vive mientras dura el arrastre.
    let suyo: *mut NSPasteboard = unsafe { msg_send![info, draggingPasteboard] };
    // SAFETY: lo mismo.
    let suyo = unsafe { suyo.as_ref() }?;
    rune_objc::autoreleasepool(|| leer(suyo))
}

unsafe extern "C-unwind" fn entra(_: *mut AnyObject, _: Sel, info: *mut AnyObject) -> usize {
    // SAFETY: lo llama AppKit en el hilo principal con un arrastre en curso.
    if unsafe { arrastrado(info) }.is_some() {
        ENTRA.with(|e| {
            if let Some(entra) = &*e.borrow() {
                entra();
            }
        });
        COPIAR
    } else {
        0
    }
}

unsafe extern "C-unwind" fn suelta(_: *mut AnyObject, _: Sel, info: *mut AnyObject) -> BOOL {
    // SAFETY: lo llama AppKit en el hilo principal con un arrastre en curso.
    let Some(que) = (unsafe { arrastrado(info) }) else {
        return NO;
    };
    RECOGE.with(|r| {
        let recoge = r.borrow();
        if let Some(recoge) = &*recoge {
            recoge(que);
        }
        objc_bool(recoge.is_some())
    })
}

/// Al pulsar no está: el botón sigue siendo del botón.
unsafe extern "C-unwind" fn nadie(_: *mut AnyObject, _: Sel, _: CGPoint) -> *mut AnyObject {
    std::ptr::null_mut()
}

fn clase() -> &'static Class {
    #[cfg(target_arch = "aarch64")]
    const SI_O_NO: &CStr = c"B@:@";
    #[cfg(not(target_arch = "aarch64"))]
    const SI_O_NO: &CStr = c"c@:@";
    static CLASE: OnceLock<&'static Class> = OnceLock::new();
    register_once(&CLASE, class!(NSView), c"UndaloadSoltar", |c| {
        // SAFETY: las formas son las de `NSDraggingDestination` y `NSView`.
        unsafe {
            let entra = std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
                Imp,
            >(entra);
            let suelta = std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> BOOL,
                Imp,
            >(suelta);
            let nadie = std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, CGPoint) -> *mut AnyObject,
                Imp,
            >(nadie);
            c.add_method(sel!(draggingEntered:), entra, c"Q@:@");
            c.add_method(sel!(performDragOperation:), suelta, SI_O_NO);
            c.add_method(sel!(hitTest:), nadie, c"@@:{CGPoint=dd}");
        }
    })
}

/// El botón de nuestro icono: es el único que tiene esta app en la barra.
pub(crate) fn boton() -> Option<Retained<NSView>> {
    let buscada = lookup_class(c"NSStatusBarButton")?;
    // SAFETY: corre en el hilo de la interfaz, donde vive el icono.
    let ventanas = unsafe { NSApplication::shared_application() }.windows();
    (0..ventanas.count())
        .filter_map(|i| ventanas.object_at_index(i))
        .find_map(|v| {
            // SAFETY: es una `NSWindow`; su contenido es nulo o una vista viva.
            let contenido: *mut NSView = unsafe { msg_send![v.as_ptr(), contentView] };
            // SAFETY: lo mismo.
            hasta_el_boton(unsafe { contenido.as_ref() }?, buscada, 4)
        })
}

fn hasta_el_boton(vista: &NSView, buscada: &Class, hondo: u8) -> Option<Retained<NSView>> {
    // SAFETY: es una pregunta a un objeto vivo.
    let lo_es: BOOL = unsafe {
        msg_send![vista.as_ptr().cast::<AnyObject>(), isKindOfClass: std::ptr::from_ref(buscada)]
    };
    if rune_objc::from_objc_bool(lo_es) {
        // SAFETY: es una vista viva.
        return unsafe { Retained::retain_raw(vista.as_ptr()) };
    }
    if hondo == 0 {
        return None;
    }
    let suyas = vista.subviews();
    (0..suyas.count())
        .filter_map(|i| suyas.object_at_index(i))
        // SAFETY: lo que cuelga de una vista son vistas.
        .find_map(|v| hasta_el_boton(unsafe { &*v.as_ptr().cast::<NSView>() }, buscada, hondo - 1))
}

/// Avisa cuando algo que se puede soltar pasa por encima del icono.
pub fn al_entrar(avisa: impl Fn() + 'static) {
    ENTRA.with(|e| *e.borrow_mut() = Some(Box::new(avisa)));
}

/// Deja soltar cosas en el icono recién puesto. Al quitar el icono, su vista se va con él.
pub fn en_el_icono(recoge: impl Fn(Soltado) + 'static) {
    let Some(boton) = boton() else {
        undaload_sistema::diario::anotar("barra", "no se encuentra el botón para soltar enlaces");
        return;
    };
    RECOGE.with(|r| *r.borrow_mut() = Some(Box::new(recoge)));
    let tipos = [ARCHIVO, DIRECCION, TEXTO].map(NSString::from_str);
    // SAFETY: corre en el hilo de la interfaz; la vista la retiene el botón al añadirla.
    unsafe {
        let nueva: *mut AnyObject = msg_send![clase(), alloc];
        let nueva: *mut NSView = msg_send![nueva, initWithFrame: boton.bounds()];
        let Some(nueva) = Retained::from_retained(nueva) else {
            return;
        };
        // Crece con el botón, que cambia de ancho cuando lleva la velocidad al lado.
        const ANCHO_Y_ALTO: usize = 2 | 16;
        let (): () =
            msg_send![nueva.as_ptr().cast::<AnyObject>(), setAutoresizingMask: ANCHO_Y_ALTO];
        let tipos = NSArray::from_ptrs(&tipos.each_ref().map(|t| t.as_ptr().cast::<AnyObject>()));
        nueva.register_for_dragged_types(&tipos);
        boton.add_subview(&nueva);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(cosas: &[(&str, &str)]) -> Retained<NSPasteboard> {
        let p = NSPasteboard::with_unique_name();
        for (tipo, texto) in cosas {
            let (tipo, texto) = (NSString::from_str(tipo), NSString::from_str(texto));
            // SAFETY: es un portapapeles propio de la prueba, con dos textos vivos.
            let _: BOOL = unsafe {
                msg_send![p.as_ptr().cast::<AnyObject>(), setString: texto.as_ptr(), forType: tipo.as_ptr()]
            };
        }
        p
    }

    #[test]
    fn de_un_navegador_llega_el_enlace_y_del_finder_el_torrent() {
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            leer(&con(&[(DIRECCION, magnet), (TEXTO, "Sintel")])),
            Some(Soltado::Enlaces(magnet.into()))
        );
        assert_eq!(
            leer(&con(&[(TEXTO, &format!("mira {magnet}"))])),
            Some(Soltado::Enlaces(format!("mira {magnet}")))
        );
        assert_eq!(
            leer(&con(&[(ARCHIVO, "file:///tmp/Mi%20obra.torrent")])),
            Some(Soltado::Archivos(vec!["/tmp/Mi obra.torrent".into()]))
        );
        assert_eq!(
            leer(&con(&[(ARCHIVO, "file:///tmp/foto.jpg")])),
            Some(Soltado::Archivos(vec!["/tmp/foto.jpg".into()]))
        );
        for (tipo, no) in [(TEXTO, "nada que bajar"), (TEXTO, "/etc/cosa.torrent")] {
            assert_eq!(leer(&con(&[(tipo, no)])), None, "{no}");
        }
    }
}

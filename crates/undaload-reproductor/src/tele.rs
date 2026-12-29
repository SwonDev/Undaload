//! Enviar a la tele por AirPlay, con el reproductor del sistema.
//!
//! [`Jugador`] es un `AVPlayer`: pide el archivo por la red y, cuando se elige una tele, es ella
//! quien lo reproduce. [`Selector`] es el botón de macOS que enseña las teles que hay. Todo esto se
//! usa solo desde el hilo de la interfaz.

use std::ffi::{c_char, c_int, c_void};

use rune::NativeView;
use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune_objc::core_media::{CMTime, CMTimeFlags};
use rune_objc::foundation::{NSString, NSURL};
use rune_objc::{AnyObject, Retained, class, msg_send};

/// Milésimas: de sobra para colocarse en un segundo.
const ESCALA: i32 = 1000;
/// `AVPlayerItemStatusReadyToPlay`.
const LISTO: isize = 1;
/// `AVPlayerItemStatusFailed`.
const FALLIDO: isize = 2;
/// Lo que vale `AVMediaCharacteristicLegible`.
const LEGIBLE: &str = "AVMediaCharacteristicLegible";

unsafe extern "C" {
    fn dlopen(ruta: *const c_char, modo: c_int) -> *mut c_void;
}

/// Carga un marco del sistema la primera vez que hace falta: abrir la app no paga por ellos.
pub(crate) fn cargar(ruta: &std::ffi::CStr) -> Result<(), String> {
    const RTLD_LAZY: c_int = 1;
    // SAFETY: es una ruta del sistema terminada en cero; cargar un marco dos veces no hace nada.
    if unsafe { dlopen(ruta.as_ptr(), RTLD_LAZY) }.is_null() {
        return Err("este Mac no ofrece AirPlay".to_owned());
    }
    Ok(())
}

/// Copia un `NSString`, si lo hay.
///
/// SAFETY: `cadena` tiene que ser nulo o un `NSString` vivo.
unsafe fn texto(cadena: *mut AnyObject) -> Option<String> {
    // SAFETY: lo garantiza quien llama, y el texto vive mientras se copia.
    unsafe {
        let cadena = Retained::retain_raw(cadena)?;
        let crudo: *const c_char = msg_send![&*cadena, UTF8String];
        (!crudo.is_null()).then(|| {
            std::ffi::CStr::from_ptr(crudo)
                .to_string_lossy()
                .into_owned()
        })
    }
}

/// El reproductor del sistema, en pausa hasta que se le diga.
#[derive(Debug)]
pub struct Jugador(Retained<AnyObject>);

impl Jugador {
    /// Uno sin nada puesto, que admite enviar la imagen a otro aparato.
    ///
    /// # Errors
    /// Si el sistema no lo tiene.
    pub fn nuevo() -> Result<Self, String> {
        cargar(c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation")?;
        // SAFETY: `+new` da un objeto propio, y la propiedad existe desde macOS 10.11.
        unsafe {
            let crudo: *mut AnyObject = msg_send![class!(AVPlayer), new];
            let jugador = Retained::from_retained(crudo).ok_or("AVPlayer no arranca")?;
            let () = msg_send![&*jugador, setAllowsExternalPlayback: true];
            // Los subtítulos los decide la persona en la app, no los ajustes del sistema.
            let () = msg_send![&*jugador, setAppliesMediaSelectionCriteriaAutomatically: false];
            Ok(Self(jugador))
        }
    }

    /// Pone `url`, en pausa.
    ///
    /// # Errors
    /// Si la dirección no se entiende.
    pub fn poner(&self, url: &str) -> Result<(), String> {
        let url = NSURL::with_string(&NSString::from_str(url)).ok_or("dirección imposible")?;
        // SAFETY: `url` vive durante la llamada; AVPlayer se queda con su propia referencia.
        unsafe {
            let item: *mut AnyObject =
                msg_send![class!(AVPlayerItem), playerItemWithURL: url.as_objc_ptr()];
            let () = msg_send![&*self.0, pause];
            let () = msg_send![&*self.0, replaceCurrentItemWithPlayerItem: item];
        }
        Ok(())
    }

    /// Sigue o pausa.
    pub fn sonar(&self, si: bool) {
        // SAFETY: son métodos sin argumentos de AVPlayer.
        unsafe {
            if si {
                let () = msg_send![&*self.0, play];
            } else {
                let () = msg_send![&*self.0, pause];
            }
        }
    }

    /// Quita o devuelve el sonido.
    pub fn callar(&self, si: bool) {
        // SAFETY: es una propiedad de AVPlayer.
        let () = unsafe { msg_send![&*self.0, setMuted: si] };
    }

    /// Va a un segundo.
    pub fn ir_a(&self, segundo: f64) {
        if !segundo.is_finite() {
            return;
        }
        let tiempo = CMTime {
            value: (segundo.max(0.0) * f64::from(ESCALA)) as i64,
            timescale: ESCALA,
            flags: CMTimeFlags::Valid,
            epoch: 0,
        };
        // SAFETY: recibe un CMTime por valor.
        let () = unsafe { msg_send![&*self.0, seekToTime: tiempo] };
    }

    /// Segundo por el que va.
    #[must_use]
    pub fn tiempo(&self) -> f64 {
        // SAFETY: devuelve un CMTime por valor.
        let t: CMTime = unsafe { msg_send![&*self.0, currentTime] };
        let (valor, escala, marcas) = (t.value, t.timescale, t.flags);
        if marcas == CMTimeFlags::Valid && escala > 0 {
            valor as f64 / f64::from(escala)
        } else {
            0.0
        }
    }

    /// Pone los subtítulos que trae lo que se envía. Dice si los ha puesto, o nada mientras no se
    /// sepa: hay que volver a pedirlo.
    pub fn poner_subtitulos(&self) -> Option<bool> {
        // SAFETY: son mensajes de AVPlayer, AVPlayerItem, AVAsset y AVMediaSelectionGroup; los que
        // pueden ser nulos se comprueban y los objetos viven lo que esta función. Con el elemento
        // listo, el grupo ya está cargado y pedirlo no espera.
        unsafe {
            let item: *mut AnyObject = msg_send![&*self.0, currentItem];
            let item = Retained::retain_raw(item)?;
            let estado: isize = msg_send![&*item, status];
            if estado != LISTO {
                return None;
            }
            let legible = NSString::from_str(LEGIBLE);
            let recurso: *mut AnyObject = msg_send![&*item, asset];
            let grupo: *mut AnyObject = msg_send![
                recurso,
                mediaSelectionGroupForMediaCharacteristic: legible.as_objc_ptr()
            ];
            let Some(grupo) = Retained::retain_raw(grupo) else {
                return Some(false);
            };
            let opciones: *mut AnyObject = msg_send![&*grupo, options];
            let primera: *mut AnyObject = msg_send![opciones, firstObject];
            if primera.is_null() {
                return Some(false);
            }
            let () = msg_send![&*item, selectMediaOption: primera, inMediaSelectionGroup: grupo.as_ptr()];
            Some(true)
        }
    }

    /// ¿Se está viendo en otro aparato?
    #[must_use]
    pub fn fuera(&self) -> bool {
        // SAFETY: es una propiedad de AVPlayer.
        unsafe { msg_send![&*self.0, isExternalPlaybackActive] }
    }

    /// Está en marcha o a la espera de datos, y no en pausa.
    #[must_use]
    pub fn en_marcha(&self) -> bool {
        // SAFETY: es una propiedad de AVPlayer; cero es en pausa.
        let estado: isize = unsafe { msg_send![&*self.0, timeControlStatus] };
        estado != 0
    }

    /// Por qué no se puede ver, si ha fallado.
    #[must_use]
    pub fn fallo(&self) -> Option<String> {
        // SAFETY: son propiedades de AVPlayer, AVPlayerItem y NSError; las que pueden ser nulas se
        // comprueban, y los objetos viven lo que esta función.
        unsafe {
            let item: *mut AnyObject = msg_send![&*self.0, currentItem];
            let item = Retained::retain_raw(item)?;
            let estado: isize = msg_send![&*item, status];
            if estado != FALLIDO {
                return None;
            }
            let error: *mut AnyObject = msg_send![&*item, error];
            let Some(error) = Retained::retain_raw(error) else {
                return Some("no se puede reproducir".to_owned());
            };
            texto(msg_send![&*error, localizedDescription])
        }
    }
}

impl Drop for Jugador {
    fn drop(&mut self) {
        self.sonar(false);
        let nada: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: admite nulo, y así suelta la conexión aunque macOS retenga el objeto un momento.
        let () = unsafe { msg_send![&*self.0, replaceCurrentItemWithPlayerItem: nada] };
    }
}

/// El botón de AirPlay de macOS, dentro de un hueco de la interfaz. Es transparente: el icono se
/// pinta debajo.
pub struct Selector {
    vista: Retained<AnyObject>,
    hueco: NativeView,
}

impl std::fmt::Debug for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selector").finish_non_exhaustive()
    }
}

impl Selector {
    /// El botón que elige dónde se ve lo de `jugador`.
    ///
    /// # Errors
    /// Si el sistema no lo tiene o no hay ventana donde ponerlo.
    pub fn nuevo(jugador: &Jugador) -> Result<Self, String> {
        cargar(c"/System/Library/Frameworks/AVKit.framework/AVKit")?;
        let hueco = NativeView::new();
        let Ok(asa) = hueco.window_handle() else {
            return Err("aquí no hay ventana para AirPlay".to_owned());
        };
        let RawWindowHandle::AppKit(asa) = asa.as_raw() else {
            return Err("aquí no hay ventana para AirPlay".to_owned());
        };
        let contenedor = asa.ns_view.as_ptr().cast::<AnyObject>();
        // SAFETY: estamos en el hilo principal, que es donde Rune da el contenedor; es una NSView
        // viva mientras exista `hueco`, y los mensajes son los de AVRoutePickerView y NSView.
        let vista = unsafe {
            let cruda: *mut AnyObject = msg_send![class!(AVRoutePickerView), new];
            let vista = Retained::from_retained(cruda).ok_or("AirPlay no está disponible")?;
            let () = msg_send![&*vista, setPlayer: jugador.0.as_ptr()];
            let () = msg_send![&*vista, setRoutePickerButtonBordered: false];
            // El dibujo lo pone la app debajo: este solo recibe la pulsación.
            let nada: *mut AnyObject = msg_send![class!(NSColor), clearColor];
            for estado in 0_isize..4 {
                let () = msg_send![&*vista, setRoutePickerButtonColor: nada, forState: estado];
            }
            let () = msg_send![contenedor, addSubview: vista.as_ptr()];
            vista
        };
        Ok(Self { vista, hueco })
    }

    /// Dónde va en la interfaz.
    #[must_use]
    pub fn hueco(&self) -> &NativeView {
        &self.hueco
    }
}

impl Drop for Selector {
    fn drop(&mut self) {
        let nadie: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: seguimos en el hilo principal; `player` admite nulo.
        unsafe {
            let () = msg_send![&*self.vista, setPlayer: nadie];
            let () = msg_send![&*self.vista, removeFromSuperview];
        }
    }
}

//! El icono en la pantalla: qué dibujo lleva, cómo se mueve, dónde está y si se ve.
//!
//! Cambiar la imagen del botón cuesta casi 5 ms cada vez, porque AppKit la vuelve a teñir y a repartir. Por eso
//! la imagen solo cambia con lo que dice, y el movimiento es una máscara que anima el compositor de macOS: con
//! el icono moviéndose, la app duerme.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune_objc::app_kit::{NSBitmapImageRep, NSImage, NSScreen, NSView, NSWindow, NSWorkspace};
use rune_objc::foundation::{NSArray, NSData, NSPoint, NSProcessInfo, NSRect, NSSize, NSString};
use rune_objc::quartz_core::CAFrameRateRange;
use rune_objc::{AnyObject, RcBlock, Retained, class, msg_send, objc_bool};

use super::dibujo::{Fase, LADO, Ola};
use crate::reproduccion::Marco;

/// Sin nadie que lo vea, o sin movimiento, se mira de vez en cuando si eso ha cambiado.
const DESCANSO: f64 = 2.0;
/// Cada cuánto se pregunta por la batería.
const ENTRE_MIRADAS: Duration = Duration::from_secs(120);
/// Más de lo que puede medir el botón.
const LEJOS: f64 = 1_000.0;
/// `NSWindowOcclusionStateVisible`.
const VISIBLE: usize = 1 << 1;
/// El icono ha dejado de verse o vuelve a verse.
const TAPADO: &str = "NSWindowDidChangeOcclusionStateNotification";
/// Lo que lo tapa o lo destapa. Llegan antes de que la barra se coloque: solo dicen que hay que volver a mirar.
const PUEDE_VERSE: [&str; 3] = [
    "NSWorkspaceScreensDidWakeNotification",
    "NSWorkspaceActiveSpaceDidChangeNotification",
    "NSWorkspaceDidActivateApplicationNotification",
];

/// Lo que se está enseñando.
struct Vivo {
    boton: Retained<NSView>,
    ola: Ola,
    quieto: bool,
    /// Se está moviendo ahora mismo.
    anda: bool,
    /// Dónde estaba la ola dentro del botón al ponerle los velos: al lado puede salir la velocidad.
    hueco: [f64; 2],
    velos: Vec<Retained<AnyObject>>,
    por_segundo: f64,
    una_vez: bool,
    /// Lo que toca enseñar cuando acabe lo que se ve una sola vez.
    luego: Option<Ola>,
    /// Sin nadie que lo vea no hay: lo vuelve a poner una señal de macOS.
    reloj: Option<Retained<AnyObject>>,
    /// A qué se está atento, y en qué centro.
    senales: Vec<(Retained<AnyObject>, Retained<AnyObject>)>,
}

impl Drop for Vivo {
    fn drop(&mut self) {
        self.parar();
        for (centro, senal) in self.senales.drain(..) {
            // SAFETY: el centro y lo que devolvió al apuntarse, los dos vivos.
            unsafe {
                let (): () = msg_send![centro.as_ptr(), removeObserver: senal.as_ptr()];
            }
        }
    }
}

thread_local! {
    /// Solo en el hilo de la interfaz.
    static VIVO: RefCell<Option<Vivo>> = const { RefCell::new(None) };
    static BATERIA: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

static BATERIA_BAJA: AtomicBool = AtomicBool::new(false);
pub(super) fn como_va() -> (bool, bool) {
    VIVO.with(|v| {
        let v = v.borrow();
        v.as_ref()
            .map_or((false, false), |v| (se_pinta(&v.boton), v.anda))
    })
}

/// Un dibujo, con sus dos densidades y como plantilla.
fn imagen([llana, fina]: &[Vec<u8>; 2]) -> Option<Retained<NSImage>> {
    let puntos = NSSize {
        width: f64::from(LADO),
        height: f64::from(LADO),
    };
    let imagen = NSImage::with_size(puntos);
    for (datos, lado) in [(llana, 22), (fina, 44)] {
        let png = rune::encode_png_rgba8(lado, lado, datos).ok()?;
        let hoja = NSBitmapImageRep::with_data(&NSData::with_bytes(&png))?;
        // SAFETY: la hoja es un objeto vivo y su tamaño, dos números.
        unsafe {
            let (): () = msg_send![hoja.as_ptr().cast::<AnyObject>(), setSize: puntos];
        }
        imagen.add_representation(&hoja);
    }
    imagen.set_template(true);
    Some(imagen)
}

/// Un velo, como lo quiere una capa.
fn velo(datos: &[u8]) -> Option<Retained<AnyObject>> {
    let png = rune::encode_png_rgba8(44, 44, datos).ok()?;
    let hoja = NSBitmapImageRep::with_data(&NSData::with_bytes(&png))?;
    // SAFETY: devuelve el `CGImage` de la hoja, o nulo; al retenerlo ya no depende de ella.
    unsafe {
        let imagen: *mut AnyObject = msg_send![hoja.as_ptr().cast::<AnyObject>(), CGImage];
        Retained::retain_raw(imagen)
    }
}

/// ¿Hay que estarse quieto? Si lo pide la persona o si toca ahorrar energía.
fn pide_calma() -> bool {
    NSWorkspace::shared_workspace().accessibility_display_should_reduce_motion() || ahorra_energia()
}

/// ¿Ahorra energía el Mac, o le queda poca batería?
pub(crate) fn ahorra_energia() -> bool {
    NSProcessInfo::process_info().is_low_power_mode_enabled() || bateria_baja()
}

/// Lo mismo, preguntado ahora. Tarda: fuera del hilo de la ventana.
pub(crate) fn queda_poca_energia() -> bool {
    NSProcessInfo::process_info().is_low_power_mode_enabled()
        || !cfg!(test) && undaload_engines::componentes::leer_condiciones_entorno().bateria_baja
}

/// Lo último que se supo. Preguntarlo lanza un programa: se hace aparte y de tarde en tarde.
fn bateria_baja() -> bool {
    let toca = BATERIA.with(|b| {
        let mut antes = b.borrow_mut();
        let toca = antes.is_none_or(|a| a.elapsed() >= ENTRE_MIRADAS);
        if toca {
            *antes = Some(Instant::now());
        }
        toca
    });
    if toca && !cfg!(test) {
        std::thread::spawn(|| {
            let condiciones = undaload_engines::componentes::leer_condiciones_entorno();
            BATERIA_BAJA.store(condiciones.bateria_baja, Ordering::Relaxed);
        });
    }
    BATERIA_BAJA.load(Ordering::Relaxed)
}

/// El icono es este botón a partir de ahora.
pub(super) fn estrenar(boton: Retained<NSView>) {
    VIVO.with(|v| {
        *v.borrow_mut() = Some(Vivo {
            boton,
            // Cualquiera que no sea la primera que se ponga.
            ola: Ola {
                fase: Fase::EnPausa(u8::MAX),
                ..Ola::default()
            },
            quieto: false,
            anda: false,
            hueco: [0.0; 2],
            velos: Vec::new(),
            por_segundo: 0.0,
            una_vez: false,
            luego: None,
            reloj: None,
            senales: atender(),
        });
    });
}

/// Se apunta a las señales de que el icono se ve o se deja de ver.
fn atender() -> Vec<(Retained<AnyObject>, Retained<AnyObject>)> {
    // SAFETY: los dos centros viven lo que la app; aquí solo se piden y se retienen.
    let [app, mac] = unsafe {
        let app: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let espacio: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let mac: *mut AnyObject = msg_send![espacio, notificationCenter];
        [Retained::retain_raw(app), Retained::retain_raw(mac)]
    };
    let (Some(app), Some(mac)) = (app, mac) else {
        return Vec::new();
    };
    std::iter::once((&app, TAPADO))
        .chain(PUEDE_VERSE.map(|n| (&mac, n)))
        .filter_map(|(centro, nombre)| {
            let bloque = RcBlock::new(move |_: *mut AnyObject| {
                VIVO.with(|v| {
                    if let Ok(mut v) = v.try_borrow_mut()
                        && let Some(v) = &mut *v
                    {
                        v.volver_a_mirar(nombre == TAPADO);
                    }
                });
            });
            let que = NSString::from_str(nombre);
            // SAFETY: el centro copia el bloque y lo llama en el hilo de la interfaz, que es donde se publican.
            let senal = unsafe {
                let senal: *mut AnyObject = msg_send![
                    centro.as_ptr(),
                    addObserverForName: que.as_objc_ptr(),
                    object: std::ptr::null_mut::<AnyObject>(),
                    queue: std::ptr::null_mut::<AnyObject>(),
                    usingBlock: &*bloque
                ];
                Retained::retain_raw(senal)?
            };
            Some((centro.clone(), senal))
        })
        .collect()
}

/// Ya no hay icono.
pub(super) fn olvidar() {
    VIVO.with(|v| *v.borrow_mut() = None);
}

/// Enseña esta ola, si no es la que está.
pub(super) fn poner(ola: Ola) {
    VIVO.with(|v| {
        let mut v = v.borrow_mut();
        let Some(v) = &mut *v else { return };
        let calma = pide_calma();
        if ola.fase == Fase::Rompe {
            // Al acabar vuelve a lo que decía, aunque nada despierte a la app. Con calma no rompe.
            if !calma && !v.una_vez {
                v.luego = Some(v.ola);
                v.ola = ola;
                v.quieto = false;
                v.montar();
            }
        } else if v.una_vez {
            v.luego = Some(ola);
        } else if v.ola != ola {
            v.ola = ola;
            v.quieto = calma;
            v.montar();
        }
    });
}

impl Vivo {
    /// Pone lo que toca y, si se mueve, lo echa a andar.
    fn montar(&mut self) {
        let tira = self.ola.tira(self.quieto);
        let velos: Option<Vec<_>> = tira.velos.iter().map(|v| velo(v)).collect();
        let (Some(base), Some(velos)) = (imagen(&tira.base), velos) else {
            undaload_sistema::diario::anotar("barra", "no se ha podido hacer el dibujo del icono");
            return;
        };
        self.velos = velos;
        self.por_segundo = tira.por_segundo;
        self.una_vez = tira.una_vez;
        // SAFETY: es un `NSStatusBarButton` vivo y la imagen también lo está.
        unsafe {
            let (): () =
                msg_send![self.boton.as_ptr().cast::<AnyObject>(), setImage: base.as_ptr()];
        }
        self.mover(!self.velos.is_empty());
        let vuelta = self.velos.len() as f64 / self.por_segundo.max(1.0);
        // Quieto porque se ha pedido calma también se mira: puede dejar de pedirse.
        let tiene_vida = self.ola.fase.se_mueve();
        self.poner_en_hora(if self.una_vez {
            Some(vuelta)
        } else {
            tiene_vida.then_some(DESCANSO)
        });
    }

    /// Echa a andar los velos sobre el icono, o los quita.
    fn mover(&mut self, si: bool) {
        self.anda = si;
        // SAFETY: mensajes de `NSView` y de sus capas desde el hilo de la interfaz, con objetos vivos. La
        // capa retiene la máscara, y la máscara, lo suyo.
        unsafe {
            let boton = self.boton.as_ptr().cast::<AnyObject>();
            let capa: *mut AnyObject = msg_send![boton, layer];
            if capa.is_null() {
                self.anda = false;
                return;
            }
            let mascara = if si {
                self.hueco = hueco_de_la_ola(boton);
                self.mascara(boton)
            } else {
                std::ptr::null_mut()
            };
            let (): () = msg_send![class!(CATransaction), begin];
            let (): () = msg_send![class!(CATransaction), setDisableActions: objc_bool(true)];
            let (): () = msg_send![capa, setMask: mascara];
            let (): () = msg_send![class!(CATransaction), commit];
        }
    }

    /// Una máscara que deja ver entero todo el botón menos la ola, que enseña según el velo de cada momento.
    ///
    /// # Safety
    /// En el hilo de la interfaz, con el botón vivo.
    unsafe fn mascara(&self, boton: *mut AnyObject) -> *mut AnyObject {
        let caja = |x: f64, y: f64, ancho: f64, alto: f64| NSRect {
            origin: NSPoint { x, y },
            size: NSSize {
                width: ancho,
                height: alto,
            },
        };
        // SAFETY: mensajes de Core Animation y Foundation con objetos que viven lo que las llamadas.
        unsafe {
            let limites: NSRect = msg_send![boton, bounds];
            let [x, y] = self.hueco;
            let ola = caja(x, y, f64::from(LADO), f64::from(LADO));
            let mascara: *mut AnyObject = msg_send![class!(CALayer), layer];
            let (): () = msg_send![mascara, setFrame: limites];

            // El resto del botón, que crece con la velocidad de al lado.
            let negro: *mut AnyObject = msg_send![class!(NSColor), blackColor];
            let negro: *mut AnyObject = msg_send![negro, CGColor];
            let fin = ola.origin.x + ola.size.width;
            for lado in [
                caja(-LEJOS, -LEJOS, LEJOS + ola.origin.x, 2.0 * LEJOS),
                caja(fin, -LEJOS, LEJOS, 2.0 * LEJOS),
            ] {
                let capa: *mut AnyObject = msg_send![class!(CALayer), layer];
                let (): () = msg_send![capa, setFrame: lado];
                let (): () = msg_send![capa, setBackgroundColor: negro];
                let (): () = msg_send![mascara, addSublayer: capa];
            }

            let capa: *mut AnyObject = msg_send![class!(CALayer), layer];
            let (): () = msg_send![capa, setFrame: ola];
            let (): () = msg_send![capa, setContentsScale: 2.0_f64];
            if let Some(ultimo) = self.velos.last() {
                let (): () = msg_send![capa, setContents: ultimo.as_ptr()];
            }
            let que = NSString::from_str("contents");
            let anima: *mut AnyObject =
                msg_send![class!(CAKeyframeAnimation), animationWithKeyPath: que.as_objc_ptr()];
            let punteros: Vec<*const AnyObject> =
                self.velos.iter().map(|v| v.as_ptr().cast_const()).collect();
            let valores = NSArray::from_ptrs(&punteros);
            let (): () = msg_send![anima, setValues: valores.as_ptr()];
            let a_saltos = NSString::from_str("discrete");
            let (): () = msg_send![anima, setCalculationMode: a_saltos.as_objc_ptr()];
            let (): () = msg_send![anima, setDuration: self.velos.len() as f64 / self.por_segundo];
            // Sin esto el compositor podría repasar la barra al ritmo de la pantalla para enseñar lo mismo.
            let ritmo = self.por_segundo as f32;
            let (): () = msg_send![anima, setPreferredFrameRateRange: CAFrameRateRange {
                minimum: ritmo,
                maximum: 8.0,
                preferred: ritmo,
            }];
            let veces: f32 = if self.una_vez { 1.0 } else { f32::INFINITY };
            let (): () = msg_send![anima, setRepeatCount: veces];
            // Empieza donde diga el reloj del sistema: al cambiar de nivel, el agua sigue por donde iba.
            if !self.una_vez {
                let (): () = msg_send![anima, setBeginTime: 1.0_f64];
            }
            let nombre = NSString::from_str("agua");
            let (): () = msg_send![capa, addAnimation: anima, forKey: nombre.as_objc_ptr()];
            let (): () = msg_send![mascara, addSublayer: capa];
            mascara
        }
    }

    fn parar(&mut self) {
        if let Some(reloj) = self.reloj.take() {
            // SAFETY: es un `NSTimer` vivo; al invalidarlo, el bucle lo suelta.
            unsafe {
                let (): () = msg_send![reloj.as_ptr(), invalidate];
            }
        }
    }

    fn poner_en_hora(&mut self, cada: Option<f64>) {
        self.parar();
        let Some(cada) = cada else { return };
        let bloque = RcBlock::new(move |_: *mut AnyObject| {
            VIVO.with(|v| {
                if let Ok(mut v) = v.try_borrow_mut()
                    && let Some(v) = &mut *v
                {
                    v.latir();
                }
            })
        });
        let modo = NSString::from_str("kCFRunLoopCommonModes");
        // SAFETY: mensajes de NSTimer y NSRunLoop desde el hilo de la interfaz. El reloj copia el bloque, y
        // el que recibe es él mismo, que el bloque no mira.
        unsafe {
            let reloj: *mut AnyObject = msg_send![
                class!(NSTimer),
                timerWithTimeInterval: cada,
                repeats: objc_bool(true),
                block: bloque.as_raw()
            ];
            let Some(reloj) = Retained::retain_raw(reloj) else {
                return;
            };
            // Que macOS lo junte con otros despertares.
            let (): () = msg_send![reloj.as_ptr(), setTolerance: cada * 0.3];
            let bucle: *mut AnyObject = msg_send![class!(NSRunLoop), mainRunLoop];
            let (): () = msg_send![bucle, addTimer: reloj.as_ptr(), forMode: modo.as_objc_ptr()];
            self.reloj = Some(reloj);
        }
    }

    /// Puede haber cambiado si se ve. Con `ya` se sabe ahora mismo; si no, al volver a sonar el reloj.
    fn volver_a_mirar(&mut self, ya: bool) {
        // Lo que se ve una vez ya lleva su reloj, y lo que no se mueve no lo necesita.
        if self.una_vez || !self.ola.fase.se_mueve() {
            return;
        }
        if self.reloj.is_none() {
            self.poner_en_hora(Some(DESCANSO));
        }
        if ya {
            self.latir();
        }
    }

    /// De vez en cuando, o al acabar lo que se ve una vez: ¿hay que seguir moviéndose?
    fn latir(&mut self) {
        let calma = pide_calma();
        if self.una_vez {
            self.ola = self.luego.take().unwrap_or_default();
            self.quieto = calma;
            self.montar();
        } else if calma != self.quieto {
            self.quieto = calma;
            self.montar();
        } else if !se_pinta(&self.boton) {
            // Sin nadie que lo vea no trabaja el compositor ni se despierta la app: avisa macOS cuando vuelva.
            if self.anda {
                self.mover(false);
            }
            self.parar();
        } else if !calma {
            // SAFETY: el botón está vivo y esto corre en el hilo de la interfaz.
            let hueco = unsafe { hueco_de_la_ola(self.boton.as_ptr().cast()) };
            if !self.anda || hueco != self.hueco {
                self.mover(true);
            }
        }
    }
}

/// Dónde dibuja el botón su imagen, centrada en el sitio que le deja.
///
/// # Safety
/// En el hilo de la interfaz, con el botón vivo.
unsafe fn hueco_de_la_ola(boton: *mut AnyObject) -> [f64; 2] {
    // SAFETY: son lecturas de `NSButton` y de su celda.
    unsafe {
        let limites: NSRect = msg_send![boton, bounds];
        let celda: *mut AnyObject = msg_send![boton, cell];
        let r: NSRect = msg_send![celda, imageRectForBounds: limites];
        let lado = f64::from(LADO);
        [
            r.origin.x + (r.size.width - lado) / 2.0,
            r.origin.y + (r.size.height - lado) / 2.0,
        ]
    }
}

/// Lo de al lado del icono ha cambiado de ancho: en cuanto se coloque, los velos van detrás.
pub(super) fn recolocar() {
    VIVO.with(|v| {
        if let Some(v) = &*v.borrow()
            && !v.una_vez
            && let Some(reloj) = &v.reloj
        {
            // SAFETY: un `NSTimer` vivo y una fecha que vive lo que la llamada.
            unsafe {
                let pronto: *mut AnyObject =
                    msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05_f64];
                let (): () = msg_send![reloj.as_ptr(), setFireDate: pronto];
            }
        }
    });
}

/// ¿Llega a la pantalla? Con otra app a pantalla completa, la pantalla apagada o la barra llena, no.
fn se_pinta(boton: &NSView) -> bool {
    boton.window().is_some_and(|v| {
        // SAFETY: es una lectura de una `NSWindow` viva.
        let estado: usize = unsafe { msg_send![v.as_ptr().cast::<AnyObject>(), occlusionState] };
        estado & VISIBLE != 0
    })
}

/// Las pantallas: su marco, su sitio útil y, si tiene muesca, hasta dónde llega la barra por la izquierda y
/// desde dónde por la derecha. En puntos del escritorio, desde arriba a la izquierda.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pantalla {
    pub marco: Marco,
    pub zona: Marco,
    pub muesca: Option<[f32; 2]>,
}

fn del_reves(r: NSRect, alto: f64) -> Marco {
    [
        r.origin.x as f32,
        (alto - r.origin.y - r.size.height) as f32,
        r.size.width as f32,
        r.size.height as f32,
    ]
}

/// Lo alto que es la pantalla desde la que macOS mide.
fn alto_de_referencia(pantallas: &NSArray) -> Option<f64> {
    let primera = pantallas.object_at_index(0)?;
    // SAFETY: la lista es de `NSScreen`.
    let marco: NSRect = unsafe { msg_send![primera.as_ptr(), frame] };
    Some(marco.size.height)
}

fn pantallas() -> Vec<Pantalla> {
    // SAFETY: corre en el hilo de la interfaz; son lecturas de `NSScreen`.
    unsafe {
        let lista = NSScreen::screens();
        let Some(alto) = alto_de_referencia(&lista) else {
            return Vec::new();
        };
        (0..lista.count())
            .filter_map(|i| lista.object_at_index(i))
            .map(|p| {
                let marco: NSRect = msg_send![p.as_ptr(), frame];
                let zona: NSRect = msg_send![p.as_ptr(), visibleFrame];
                let izquierda: NSRect = msg_send![p.as_ptr(), auxiliaryTopLeftArea];
                let derecha: NSRect = msg_send![p.as_ptr(), auxiliaryTopRightArea];
                let muesca = (izquierda.size.width > 0.0 && derecha.size.width > 0.0).then_some([
                    (izquierda.origin.x + izquierda.size.width) as f32,
                    derecha.origin.x as f32,
                ]);
                Pantalla {
                    marco: del_reves(marco, alto),
                    zona: del_reves(zona, alto),
                    muesca,
                }
            })
            .collect()
    }
}

fn marco_del_boton(boton: &NSView) -> Option<Marco> {
    let ventana: Retained<NSWindow> = boton.window()?;
    let suyo = ventana.convert_rect_to_screen(boton.convert_rect_to_view(boton.bounds(), None));
    // SAFETY: corre en el hilo de la interfaz.
    let pantallas = unsafe { NSScreen::screens() };
    let alto = alto_de_referencia(&pantallas)?;
    Some(del_reves(suyo, alto))
}

/// Dónde está el icono y en qué pantalla. Con varias, macOS lo repite en cada barra y solo cuenta la de una:
/// si se ha pulsado en otra, vale el puntero.
pub(super) fn donde() -> Option<(Marco, Pantalla)> {
    let boton = VIVO.with(|v| v.borrow().as_ref().map(|v| v.boton.clone()))?;
    let pantallas = pantallas();
    let suyo = marco_del_boton(&boton);
    super::anclar(suyo, raton()?, &pantallas)
}

/// ¿Está el puntero encima del icono?
pub(super) fn puntero_en_el_icono() -> bool {
    let boton = VIVO.with(|v| v.borrow().as_ref().map(|v| v.boton.clone()));
    boton.is_some_and(|b| {
        let suyo = marco_del_boton(&b);
        suyo.zip(raton()).is_some_and(|(m, r)| super::dentro(r, m))
    })
}

/// El sitio útil de la pantalla en la que está el puntero.
pub(crate) fn pantalla_del_raton() -> Option<Marco> {
    let raton = if crate::sistema::asa().is_some() {
        raton()?
    } else {
        // Sin la app de verdad no hay pantalla a la que preguntar.
        return None;
    };
    let pantallas = pantallas();
    let suya = pantallas.iter().find(|p| super::dentro(raton, p.marco));
    suya.or(pantallas.first()).map(|p| p.zona)
}

/// Dónde está el puntero, en puntos del escritorio y desde arriba a la izquierda.
fn raton() -> Option<[f32; 2]> {
    // SAFETY: son lecturas de `NSEvent` y `NSScreen` en el hilo de la interfaz.
    unsafe {
        let p: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        let alto = alto_de_referencia(&NSScreen::screens())?;
        Some([p.x as f32, (alto - p.y) as f32])
    }
}

/// ¿Se ve de verdad en la barra? No, si no cabe, lo tapa la muesca o macOS no lo deja estar.
pub(super) fn a_la_vista() -> bool {
    let Some(boton) = VIVO.with(|v| v.borrow().as_ref().map(|v| v.boton.clone())) else {
        return false;
    };
    marco_del_boton(&boton).is_some_and(|m| super::cabe(m, &pantallas())) && se_pinta(&boton)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un icono que no está en ninguna barra, con algo que moverse.
    fn sin_sitio() {
        // SAFETY: una vista suelta, sin ventana: no se enseña nada.
        let boton = unsafe {
            let vista: *mut AnyObject = msg_send![class!(NSView), new];
            Retained::retain_raw(vista.cast::<NSView>()).expect("vista")
        };
        estrenar(boton);
        VIVO.with(|v| {
            let mut v = v.borrow_mut();
            let v = v.as_mut().expect("icono");
            v.ola.fase = Fase::Bajando(3);
            v.quieto = pide_calma();
            assert!(v.ola.fase.se_mueve());
            v.poner_en_hora(Some(DESCANSO));
        });
    }

    fn con_reloj() -> bool {
        VIVO.with(|v| v.borrow().as_ref().is_some_and(|v| v.reloj.is_some()))
    }

    fn publicar(nombre: &str) {
        let que = NSString::from_str(nombre);
        // SAFETY: se publica solo dentro de este proceso, y nadie más lo atiende en las pruebas.
        unsafe {
            let centro: *mut AnyObject = if nombre == TAPADO {
                msg_send![class!(NSNotificationCenter), defaultCenter]
            } else {
                let espacio: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
                msg_send![espacio, notificationCenter]
            };
            let (): () = msg_send![
                centro,
                postNotificationName: que.as_objc_ptr(),
                object: std::ptr::null_mut::<AnyObject>()
            ];
        }
    }

    /// El reloj de la ola seguía despertando a la app cada dos segundos con el icono tapado.
    #[test]
    fn sin_nadie_que_vea_el_icono_no_despierta_y_vuelve_con_la_senal() {
        sin_sitio();
        assert!(con_reloj());
        publicar(TAPADO);
        assert!(!con_reloj(), "tapado, no hay reloj");
        for senal in PUEDE_VERSE {
            publicar(senal);
            assert!(con_reloj(), "{senal}: hay que volver a mirar");
            VIVO.with(|v| v.borrow_mut().as_mut().expect("icono").latir());
            assert!(!con_reloj(), "{senal}: sigue sin verse");
        }
        // Lo que no se mueve no lo pone, y sin icono nadie atiende.
        VIVO.with(|v| v.borrow_mut().as_mut().expect("icono").ola = Ola::default());
        publicar(PUEDE_VERSE[0]);
        assert!(!con_reloj());
        olvidar();
        publicar(TAPADO);
        assert!(!con_reloj());
    }
}

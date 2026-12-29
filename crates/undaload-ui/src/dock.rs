//! El icono del Dock: mientras algo baja, el agua sube por él con el avance del conjunto; de lo que ha
//! terminado y nadie ha visto, cuántas son, en una marca pequeña. Sin nada que decir queda como siempre.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rune::Tx;

use rune_objc::app_kit::{NSApplication, NSImage};
use rune_objc::foundation::{NSData, NSPoint, NSRect, NSSize, NSString};
use rune_objc::{AnyObject, RcBlock, Retained, class, msg_send};
use undaload_engines::{EstadoDescarga, Transferencia};

use crate::icono::Icono;
use crate::state::State;

/// Puntos que mide el icono.
const LADO: f64 = 128.0;
/// La pieza dentro del icono: dónde empieza y lo que mide.
const PIEZA: (f64, f64) = (12.5, 103.0);
/// Lo que sube y baja la superficie, el grosor de su espuma y lo oscuro que queda lo que falta.
const VAIVEN: f64 = 3.0;
const ESPUMA: f64 = 3.0;
const SECO: f64 = 0.62;
/// La marca de lo que falta por ver, abajo a la derecha y sin tapar la cresta: dónde acaba, lo que mide de
/// alto, su anillo y el cuerpo de la cifra. En un Dock de 48 puntos la cifra se lee a ocho y medio.
const ESQUINA: NSPoint = NSPoint { x: 120.0, y: 7.5 };
const MARCA: f64 = 33.0;
const ANILLO: f64 = 2.6;
const CIFRA: f64 = 24.0;
/// Noche, aguamarina y espuma: las tintas del icono de puntos.
const NOCHE: [f64; 3] = [0.024, 0.078, 0.118];
const AGUAMARINA: [f64; 3] = [0.310, 0.878, 0.812];
const CLARO: [f64; 3] = [0.902, 0.980, 0.965];
/// La más alta que se escribe entera.
const TOPE: usize = 99;

/// Lo que se está enseñando.
#[derive(Debug, Default)]
pub struct Dock {
    /// Lo que baja y lo que ha terminado desde que el Dock estaba vacío: bytes hechos y totales. Lo
    /// terminado sigue contando; si no, al acabar una el agua bajaría.
    tanda: HashMap<String, (u64, u64)>,
    /// Lo que toca enseñar, y lo último que se ha pintado de verdad: nada, si no se sabe.
    puesto: Puesto,
    pintado: Cell<Option<Puesto>>,
    /// Desde cuándo está el icono, y cuántas veces se ha repasado lo pintado desde entonces.
    repaso: Cell<Option<(Instant, usize)>>,
}

/// Cuándo se repasa lo pintado. Al arrancar, y al volver al Dock, macOS recibe el icono un momento después y
/// borra lo que se le hubiera pintado encima, sin decirlo.
const REPASOS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(12),
];

/// Lo que dice el icono.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Puesto {
    /// Hasta dónde llega el agua, en tanto por ciento, si algo baja.
    avance: Option<u8>,
    /// Cuántas han terminado sin que nadie las haya visto.
    sin_ver: usize,
}

impl Dock {
    /// El avance que se está enseñando.
    pub fn avance_puesto(&self) -> Option<u8> {
        self.puesto.avance
    }

    /// ¿Hay que pintar ya? Lo que llega antes que la ventana, o sin icono en el Dock, se pinta en cuanto se puede.
    fn toca(&self, se_puede: bool) -> bool {
        if !se_puede {
            self.pintado.set(None);
            self.repaso.set(None);
        } else if self.repaso.get().is_none() {
            self.repaso.set(Some((Instant::now(), 0)));
        }
        se_puede && self.pintado.replace(Some(self.puesto)) != Some(self.puesto)
    }

    /// Lo que falta para el repaso siguiente; cero, si es ahora. Nada si no queda ninguno o no hay nada pintado.
    fn por_repasar(&self, ahora: Instant) -> Option<Duration> {
        let (desde, van) = self.repaso.get()?;
        let cuando = REPASOS.get(van)?;
        if self.puesto == Puesto::default() || self.pintado.get().is_none() {
            return None;
        }
        Some((desde + *cuando).saturating_duration_since(ahora))
    }

    #[cfg(test)]
    pub(crate) fn sin_ver_puesto(&self) -> usize {
        self.puesto.sin_ver
    }

    /// Apunta cómo va cada descarga y devuelve el avance del conjunto, en tanto por ciento. Nada
    /// si no se sabe lo que ocupa ninguna.
    fn avance(&mut self, filas: &[Transferencia]) -> Option<u8> {
        for f in filas {
            let Some(total) = f.tamano.filter(|t| *t > 0) else {
                continue;
            };
            match f.estado {
                EstadoDescarga::Descargando if !f.comprobando => {
                    let hecho = (f.progreso.clamp(0.0, 100.0) / 100.0 * total as f64) as u64;
                    self.tanda.insert(f.infohash.clone(), (hecho, total));
                }
                _ if f.terminada() => {
                    if let Some(suya) = self.tanda.get_mut(&f.infohash) {
                        *suya = (total, total);
                    }
                }
                EstadoDescarga::Descargando => {}
                // Parada, en cola o con error: no es parte de lo que está en marcha.
                _ => {
                    self.tanda.remove(&f.infohash);
                }
            }
        }
        // Lo que se ha quitado de la lista tampoco. Se mira en cada fotograma: con miles, no se puede buscar cada una
        // entre todas.
        let estan: HashSet<&str> = filas.iter().map(|f| f.infohash.as_str()).collect();
        self.tanda.retain(|id, _| estan.contains(id.as_str()));
        let (hecho, total) = self
            .tanda
            .values()
            .fold((0_u64, 0_u64), |(h, t), (a, b)| (h + a, t + b));
        // El cien solo cuando está todo: lo dice quitándose.
        (total > 0).then(|| ((hecho as f64 / total as f64 * 100.0) as u8).min(99))
    }
}

/// Pone al día el icono con lo que baja y lo que falta por ver.
pub fn poner_al_dia(s: &mut State) {
    let avance = if s.lista_fallo.is_some() {
        // Se quedaría clavado en lo último que se supo.
        None
    } else if s.activas() == 0 {
        s.dock.tanda.clear();
        None
    } else {
        s.dock.avance(&s.transferencias)
    };
    s.dock.puesto = Puesto {
        avance,
        sin_ver: crate::sin_ver::cuantas(s),
    };
    if s.dock
        .toca(crate::bandeja::hay_dock() && crate::sistema::con_ventana())
    {
        pintar(s.dock.puesto);
    }
}

/// Vuelve a pintar lo puesto cuando toca, por si macOS lo ha borrado.
pub(crate) fn repasar(s: &State, tx: &mut Tx) {
    let ahora = Instant::now();
    let Some(falta) = s.dock.por_repasar(ahora) else {
        return;
    };
    if !falta.is_zero() {
        tx.wake_after(falta);
        return;
    }
    pintar(s.dock.puesto);
    if let Some((desde, _)) = s.dock.repaso.get() {
        // Los que ya habían pasado cuentan como hechos con este.
        let van = REPASOS.iter().filter(|r| desde + **r <= ahora).count();
        s.dock.repaso.set(Some((desde, van)));
    }
    if let Some(falta) = s.dock.por_repasar(ahora) {
        tx.wake_after(falta);
    }
}

/// El icono acaba de volver al Dock: se repasa desde el principio.
pub(crate) fn ha_vuelto(s: &State) {
    s.dock.repaso.set(Some((Instant::now(), 0)));
}

/// Pone el icono elegido ya, también con su agua y su marca si las lleva.
pub(crate) fn cambiar(s: &State) {
    let icono = Icono::de(s);
    if crate::sistema::con_ventana() {
        let imagen = icono.imagen(crate::sistema::empaquetada()).and_then(leer);
        let imagen = imagen
            .as_ref()
            .map_or(std::ptr::null_mut(), |i| i.as_objc_ptr());
        // SAFETY: con ventana, esto corre en el hilo de la interfaz; con nulo vuelve el del paquete.
        unsafe {
            let app = NSApplication::shared_application();
            let () = msg_send![app.as_objc_ptr(), setApplicationIconImage: imagen];
        }
        pintar(s.dock.puesto);
        s.dock.pintado.set(Some(s.dock.puesto));
    }
    // Rune lo apunta para lo que venga después.
    crate::icono::al_arrancar(icono);
}

/// Una imagen con todos sus tamaños.
pub(crate) fn leer(datos: &[u8]) -> Option<Retained<NSImage>> {
    NSImage::with_data(&NSData::with_bytes(datos))
}

/// Cambia el dibujo del icono, o lo deja como es.
fn pintar(puesto: Puesto) {
    // SAFETY: con ventana, esto corre en el hilo de la interfaz y la app ya existe. Los mensajes
    // son los de NSDockTile y NSImageView, y `contentView` admite nulo.
    unsafe {
        let app = NSApplication::shared_application();
        let icono: *mut AnyObject = msg_send![app.as_objc_ptr(), applicationIconImage];
        let dock = app.dock_tile();
        let vista = (puesto != Puesto::default())
            .then(|| Retained::retain_raw(icono.cast::<NSImage>()))
            .flatten()
            .and_then(|icono| {
                let dibujo = dibujar(icono, puesto);
                let vista: *mut AnyObject =
                    msg_send![class!(NSImageView), imageViewWithImage: dibujo.as_objc_ptr()];
                Retained::retain_raw(vista)
            });
        let vista = vista.as_ref().map_or(std::ptr::null_mut(), |v| v.as_ptr());
        let () = msg_send![dock.as_objc_ptr(), setContentView: vista];
        dock.display();
    }
}

/// `NSCompositingOperationSourceOver` y `NSCompositingOperationSourceAtop`.
const ENCIMA: usize = 2;
const SOBRE_LO_PINTADO: usize = 5;
/// Olas que cruzan el icono.
const OLAS: usize = 2;

fn caja(x: f64, y: f64, ancho: f64, alto: f64) -> NSRect {
    NSRect {
        origin: NSPoint { x, y },
        size: NSSize {
            width: ancho,
            height: alto,
        },
    }
}

/// El icono de la app con lo que tenga que decir.
fn dibujar(icono: Retained<NSImage>, puesto: Puesto) -> Retained<NSImage> {
    let pintar = RcBlock::new(move |_: NSRect| -> rune_objc::BOOL {
        icono.draw_in_rect(caja(0.0, 0.0, LADO, LADO));
        if let Some(avance) = puesto.avance {
            mojar(avance);
        }
        if puesto.sin_ver > 0 {
            marcar(puesto.sin_ver);
        }
        rune_objc::objc_bool(true)
    });
    let lado = NSSize {
        width: LADO,
        height: LADO,
    };
    // SAFETY: es un método de clase de NSImage, que copia el bloque; devuelve siempre una imagen.
    unsafe {
        let imagen: *mut NSImage = msg_send![
            class!(NSImage),
            imageWithSize: lado,
            flipped: rune_objc::objc_bool(false),
            drawingHandler: pintar.as_ptr()
        ];
        Retained::retain_raw(imagen)
    }
    .expect("NSImage da una imagen")
}

/// Una de las tintas de arriba.
fn tinta([r, g, b]: [f64; 3]) -> *mut AnyObject {
    // SAFETY: es un método de clase de NSColor; el color vive lo que el bloque que dibuja.
    unsafe { msg_send![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0_f64] }
}

/// Cuántas quedan por ver: noche, un anillo de aguamarina y la cifra. Dentro de un contexto de dibujo.
fn marcar(cuantas: usize) {
    let cifra = NSString::from_str(&if cuantas > TOPE {
        format!("{TOPE}+")
    } else {
        cuantas.to_string()
    });
    // SAFETY: AppKit ha puesto el contexto; los mensajes son los de NSGraphicsContext, NSFont,
    // NSDictionary, NSString y NSBezierPath, y sus objetos viven lo que el bloque que dibuja.
    unsafe {
        let contexto: *mut AnyObject = msg_send![class!(NSGraphicsContext), currentContext];
        let () = msg_send![contexto, setCompositingOperation: ENCIMA];
        // `NSFontWeightBold`.
        let letra: *mut AnyObject = msg_send![
            class!(NSFont),
            monospacedDigitSystemFontOfSize: CIFRA,
            weight: 0.4_f64
        ];
        let como: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
        for (clave, valor) in [("NSFont", letra), ("NSColor", tinta(CLARO))] {
            let clave = NSString::from_str(clave);
            let () = msg_send![como, setObject: valor, forKey: clave.as_objc_ptr()];
        }
        let mide: NSSize = msg_send![cifra.as_objc_ptr(), sizeWithAttributes: como];
        let (alto, baja): (f64, f64) = (msg_send![letra, capHeight], msg_send![letra, descender]);
        // Con una sola cifra es un círculo; con más se alarga hacia dentro.
        let ancho = MARCA.max(mide.width + 0.56 * MARCA);
        let (x, y) = (ESQUINA.x - ancho, ESQUINA.y);
        let forma = |dentro: f64| -> *mut AnyObject {
            let radio = MARCA / 2.0 - dentro;
            msg_send![
                class!(NSBezierPath),
                bezierPathWithRoundedRect: caja(
                    x + dentro,
                    y + dentro,
                    ancho - 2.0 * dentro,
                    MARCA - 2.0 * dentro
                ),
                xRadius: radio,
                yRadius: radio
            ]
        };
        let () = msg_send![tinta(NOCHE), setFill];
        let () = msg_send![forma(0.0), fill];
        let anillo = forma(ANILLO / 2.0);
        let () = msg_send![tinta(AGUAMARINA), setStroke];
        let () = msg_send![anillo, setLineWidth: ANILLO];
        let () = msg_send![anillo, stroke];
        let donde = NSPoint {
            x: x + (ancho - mide.width) / 2.0,
            y: y + (MARCA - alto) / 2.0 + baja,
        };
        let () = msg_send![cifra.as_objc_ptr(), drawAtPoint: donde, withAttributes: como];
    }
}

/// Agua hasta `avance`: lo que falta queda en sombra. Dentro de un contexto de dibujo.
fn mojar(avance: u8) {
    let (desde, mide) = PIEZA;
    // Ni pegada al fondo ni rozando el borde: se tiene que ver que ha empezado y que falta algo.
    let y = desde + mide * (0.09 + 0.83 * f64::from(avance) / 100.0);
    // SAFETY: AppKit ha puesto el contexto; los mensajes son los de
    // NSGraphicsContext, NSColor y NSBezierPath, y sus objetos viven lo que el bloque.
    unsafe {
        let contexto: *mut AnyObject = msg_send![class!(NSGraphicsContext), currentContext];
        // Solo sobre lo que ya hay pintado: la forma la pone el icono.
        let () = msg_send![contexto, setCompositingOperation: SOBRE_LO_PINTADO];
        let punto = |x: f64, y: f64| NSPoint { x, y };
        let ola: *mut AnyObject = msg_send![class!(NSBezierPath), bezierPath];
        let () = msg_send![ola, moveToPoint: punto(0.0, y)];
        let paso = LADO / (2 * OLAS) as f64;
        for i in 0..2 * OLAS {
            let x = paso * i as f64;
            let alto = if i % 2 == 0 {
                y + 2.6 * VAIVEN
            } else {
                y - 2.6 * VAIVEN
            };
            let () = msg_send![
                ola,
                curveToPoint: punto(x + paso, y),
                controlPoint1: punto(x + paso * 0.364, alto),
                controlPoint2: punto(x + paso * 0.636, alto)
            ];
        }
        let seco: *mut AnyObject = msg_send![ola, copy];
        let seco = Retained::retain_raw(seco).inspect(|s| {
            let () = msg_send![s.as_ptr(), release];
        });
        if let Some(seco) = &seco {
            let () = msg_send![seco.as_ptr(), lineToPoint: punto(LADO, LADO)];
            let () = msg_send![seco.as_ptr(), lineToPoint: punto(0.0, LADO)];
            let () = msg_send![seco.as_ptr(), closePath];
            let negro: *mut AnyObject =
                msg_send![class!(NSColor), colorWithWhite: 0.02_f64, alpha: SECO];
            let () = msg_send![negro, setFill];
            let () = msg_send![seco.as_ptr(), fill];
        }
        let blanco: *mut AnyObject =
            msg_send![class!(NSColor), colorWithWhite: 1.0_f64, alpha: 0.95_f64];
        let () = msg_send![blanco, setStroke];
        let () = msg_send![ola, setLineWidth: ESPUMA];
        let () = msg_send![ola, stroke];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::EngineKind;

    fn fila(id: &str, estado: EstadoDescarga, progreso: f64, tamano: Option<u64>) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: id.into(),
            progreso,
            estado,
            tamano,
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    #[test]
    fn el_avance_es_del_conjunto_y_no_va_hacia_atras_al_acabar_una() {
        use EstadoDescarga::{Completada, Descargando, Pausada};
        let mut dock = Dock::default();
        let grande = |p| fila("a", Descargando, p, Some(900));
        assert_eq!(dock.avance(&[fila("z", Descargando, 0.0, None)]), None);
        let pequena = fila("b", Descargando, 50.0, Some(100));
        // Una terminada de antes no cuenta.
        let vieja = fila("c", Completada, 100.0, Some(9_000));
        assert_eq!(
            dock.avance(&[grande(10.0), pequena, vieja.clone()]),
            Some(14)
        );
        let acabada = fila("b", Completada, 100.0, Some(100));
        assert_eq!(
            dock.avance(&[grande(10.0), acabada.clone(), vieja]),
            Some(19)
        );
        assert_eq!(dock.avance(&[grande(100.0), acabada.clone()]), Some(99));
        // Parada o quitada, deja de contar.
        assert_eq!(
            dock.avance(&[grande(10.0), fila("b", Pausada, 5.0, Some(100))]),
            Some(10)
        );
        assert_eq!(dock.avance(&[acabada]), None);
    }

    #[test]
    fn sin_nada_en_marcha_se_empieza_de_cero() {
        let mut s = State {
            transferencias: vec![fila("a", EstadoDescarga::Descargando, 40.0, Some(10))],
            ..State::default()
        };
        poner_al_dia(&mut s);
        assert_eq!(s.dock.puesto.avance, Some(40));
        s.transferencias[0].estado = EstadoDescarga::Completada;
        poner_al_dia(&mut s);
        assert_eq!(s.dock.puesto, Puesto::default());
        assert!(s.dock.tanda.is_empty());
    }

    /// Al abrir la app, lo guardado sin ver se sabe antes de que haya ventana.
    #[test]
    fn lo_que_no_se_ha_podido_pintar_se_pinta_en_cuanto_se_puede() {
        let mut dock = Dock::default();
        dock.puesto.sin_ver = 2;
        assert!(!dock.toca(false) && !dock.toca(false));
        assert!(dock.toca(true));
        assert!(!dock.toca(true), "una vez");
        dock.puesto.sin_ver = 0;
        assert!(dock.toca(true), "se quita");
        // El icono se va del Dock y vuelve, sin que haya cambiado nada.
        assert!(!dock.toca(false));
        assert!(dock.toca(true));
    }

    /// macOS borra lo pintado al recibir el icono, un momento después de arrancar.
    #[test]
    fn lo_pintado_se_repasa_unas_veces_y_ya() {
        let mut dock = Dock::default();
        dock.puesto.sin_ver = 1;
        assert!(dock.por_repasar(Instant::now()).is_none(), "sin icono, no");
        assert!(dock.toca(true));
        let (desde, _) = dock.repaso.get().expect("desde que hay icono");
        assert_eq!(dock.por_repasar(desde), Some(REPASOS[0]));
        assert_eq!(dock.por_repasar(desde + REPASOS[0]), Some(Duration::ZERO));
        dock.repaso.set(Some((desde, REPASOS.len())));
        assert!(dock.por_repasar(desde + REPASOS[2]).is_none(), "ya");
        // Sin nada que decir no se pinta: queda el icono tal como es.
        dock.repaso.set(Some((desde, 0)));
        dock.puesto.sin_ver = 0;
        assert!(dock.por_repasar(desde + REPASOS[2]).is_none());
    }

    /// El dibujo de verdad, sin Dock: bajo el agua el icono es el de siempre y por encima queda en sombra.
    #[test]
    fn el_agua_sube_por_todos_los_iconos() {
        for icono in Icono::TODOS {
            let datos = icono.imagen(false).expect("lleva imagen");
            let con = |avance| {
                let puesto = Puesto {
                    avance: Some(avance),
                    sin_ver: 0,
                };
                luz(&dibujar(leer(datos).expect("icono"), puesto))
            };
            let (poca, mucha) = (con(20), con(90));
            // De abajo arriba: mojado en las dos, solo en la segunda y fuera de la pieza.
            assert!(
                (poca[0] - mucha[0]).abs() < 0.02,
                "{icono:?} {poca:?} {mucha:?}"
            );
            assert!(poca[1] < mucha[1] * 0.6, "{icono:?} {poca:?} {mucha:?}");
            assert_eq!(
                [poca[2], mucha[2]],
                [0.0; 2],
                "{icono:?}: se sale de la pieza"
            );
        }
    }

    /// Un icono, dibujado en `lado` píxeles.
    fn en_png(imagen: &NSImage, lado: usize) -> Vec<u8> {
        // SAFETY: son mensajes de NSBitmapImageRep, NSGraphicsContext y NSImage, con objetos vivos.
        unsafe {
            let mapa: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
            let color = NSString::from_str("NSCalibratedRGBColorSpace");
            let nada = std::ptr::null_mut::<std::ffi::c_void>();
            let mapa: *mut AnyObject = msg_send![
                mapa,
                initWithBitmapDataPlanes: nada,
                pixelsWide: lado as isize,
                pixelsHigh: lado as isize,
                bitsPerSample: 8_isize,
                samplesPerPixel: 4_isize,
                hasAlpha: rune_objc::objc_bool(true),
                isPlanar: rune_objc::objc_bool(false),
                colorSpaceName: color.as_objc_ptr(),
                bytesPerRow: 0_isize,
                bitsPerPixel: 0_isize
            ];
            let contexto: *mut AnyObject =
                msg_send![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: mapa];
            let () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
            let () = msg_send![class!(NSGraphicsContext), setCurrentContext: contexto];
            // Como hace el Dock: cuanto más pequeño, con más cuidado.
            let () = msg_send![contexto, setImageInterpolation: 3_usize];
            imagen.draw_in_rect(caja(0.0, 0.0, lado as f64, lado as f64));
            let () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
            let sin_mas: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let datos: *mut NSData =
                msg_send![mapa, representationUsingType: 4_usize, properties: sin_mas];
            let () = msg_send![mapa, release];
            Retained::retain_raw(datos).expect("png").to_vec()
        }
    }

    /// La marca está donde se dice, no toca la cresta y cada cifra es distinta.
    #[test]
    fn la_marca_dice_cuantas_y_deja_ver_la_ola() {
        for icono in Icono::TODOS {
            let datos = icono.imagen(false).expect("lleva imagen");
            let con = |sin_ver| {
                let puesto = Puesto {
                    avance: None,
                    sin_ver,
                };
                let png = en_png(&dibujar(leer(datos).expect("icono"), puesto), 128);
                rune::image::png_rgba8(&png).expect("png").into_raw()
            };
            let limpio = con(0);
            let hojas = [1, 3, 12, 99, 100, 500].map(con);
            for (i, a) in hojas.iter().enumerate() {
                for (j, b) in hojas.iter().enumerate().skip(i + 1) {
                    assert_eq!(a == b, [i, j] == [4, 5], "{icono:?}: {i} y {j}");
                }
                // Todo lo que cambia está en la esquina de abajo a la derecha.
                for (n, (x, y)) in a.chunks(4).zip(limpio.chunks(4)).enumerate() {
                    let en = (n % 128, n / 128);
                    assert!(x == y || en.0 > 50 && en.1 > 84, "{icono:?}: {en:?}");
                }
            }
        }
    }

    /// Los iconos con su marca, para mirarlos: `UNDALOAD_DOCK=carpeta`. Si dentro hay algún
    /// `icono-*.png`, como los que pinta macOS con las capas, se usan esos.
    #[test]
    #[ignore = "escribe los dibujos donde diga UNDALOAD_DOCK"]
    fn dibujos_del_dock() {
        let carpeta = std::path::PathBuf::from(std::env::var("UNDALOAD_DOCK").expect("carpeta"));
        for icono in Icono::TODOS {
            let suyo = std::fs::read(carpeta.join(format!("icono-{}.png", icono.id())));
            let datos = suyo.unwrap_or_else(|_| icono.imagen(false).expect("imagen").to_vec());
            for (nombre, avance, sin_ver) in [
                ("0", None, 0),
                ("1", None, 1),
                ("3", None, 3),
                ("12", None, 12),
                ("250", None, 250),
                ("agua-3", Some(55), 3),
            ] {
                let puesto = Puesto { avance, sin_ver };
                let dibujo = dibujar(leer(&datos).expect("icono"), puesto);
                for lado in [48, 96, 128, 256] {
                    let ruta = carpeta.join(format!("{}-{nombre}-{lado}.png", icono.id()));
                    std::fs::write(ruta, en_png(&dibujo, lado)).expect("escribir");
                }
            }
        }
    }

    /// Lo claro que es el icono, de media, en tres franjas: abajo, en medio y junto al borde de arriba.
    fn luz(imagen: &NSImage) -> [f64; 3] {
        // SAFETY: son mensajes de NSImage, NSBitmapImageRep y NSColor; `tiff` vive aquí.
        unsafe {
            let tiff: *mut AnyObject = msg_send![imagen.as_objc_ptr(), TIFFRepresentation];
            let mapa: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff];
            let lado: isize = msg_send![mapa, pixelsWide];
            let escala = lado as f64 / LADO;
            // En el mapa, la fila cero es la de arriba.
            [LADO - 20.0, LADO * 0.5, 1.0].map(|y| {
                let puntos = 30..98;
                let cuantos = puntos.len() as f64;
                let suma: f64 = puntos
                    .map(|x| {
                        let color: *mut AnyObject = msg_send![
                            mapa,
                            colorAtX: (f64::from(x) * escala) as isize,
                            y: (y * escala) as isize
                        ];
                        let verde: f64 = msg_send![color, greenComponent];
                        let alfa: f64 = msg_send![color, alphaComponent];
                        verde * alfa
                    })
                    .sum();
                suma / cuantos
            })
        }
    }
}

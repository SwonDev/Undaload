//! Los vídeos HDR con sus blancos de verdad.
//!
//! La interfaz se mezcla en sRGB y no pasa de su blanco. Por eso un vídeo HDR no se pinta en ella: va en una
//! capa propia de macOS, debajo, y la interfaz le deja un hueco. La app sigue siendo la que es y solo la
//! imagen usa el margen de la pantalla. mpv entrega cada fotograma en luz lineal y [`proyector`] lo recoge
//! en el margen que haya en ese momento, que cambia con el brillo, la pantalla y la batería.
//!
//! Sin un vídeo HDR no existe nada de esto.

pub(crate) mod curva;
mod proyector;

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::{NativeSurface, NativeView};
use rune_objc::app_kit::{NSApplication, NSScreen, NSView, NSWindowOcclusionState};
use rune_objc::block::RcBlock;
use rune_objc::foundation::{
    NSNotification, NSNotificationCenter, NSOperationQueue, NSProcessInfo, NSString, NSThread,
};
use rune_objc::{AnyObject, BOOL, Retained, class, from_objc_bool, msg_send, sel};

use proyector::Proyector;
pub(crate) use proyector::{Fotograma, Nucleo};

use crate::mensajes::{Orden, Suceso};
use crate::reproductor::Reproductor;

/// `'RGhA'`: media precisión por canal. En las superficies así va luz lineal con los colores de BT.2020, y 1
/// es el blanco de la interfaz.
pub(crate) const AMPLIA: u32 = u32::from_be_bytes(*b"RGhA");

/// Menos margen que este no se distingue de no tener ninguno.
const MARGEN_UTIL: f32 = 1.05;

pub(crate) type Contar = Arc<dyn Fn(Suceso) + Send + Sync>;

/// Lo que comparten la app y el hilo que recibe los fotogramas.
#[derive(Default)]
pub(crate) struct Compartido {
    /// Lo que se ve está en la capa, y no en la superficie de siempre.
    pub en_la_capa: Arc<AtomicBool>,
    pub nucleo: Mutex<Option<Arc<Nucleo>>>,
    /// El mismo fotograma que está en la capa, para el vidrio que va encima: desde la interfaz no se ve la capa.
    pub detras: NativeSurface,
    /// macOS deja poner HDR en alguna de las pantallas. Preguntarlo tarda, así que se recuerda.
    apta: AtomicBool,
}

impl Compartido {
    pub fn nucleo(&self) -> Option<Arc<Nucleo>> {
        self.nucleo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn cambiar_nucleo(&self, nucleo: Option<Arc<Nucleo>>) {
        *self.nucleo.lock().unwrap_or_else(PoisonError::into_inner) = nucleo;
    }
}

/// Lo que hay donde se está viendo.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sitio {
    /// Veces el blanco de la interfaz que da la pantalla ahora mismo. Sube poco a poco cuando algo lo pide.
    margen: f32,
    /// La ventana se ve.
    visible: bool,
    /// Aquí merece la pena la capa.
    amplio: bool,
}

/// Mira la pantalla en la que está `contenedor`. Sin ventana todavía, la mejor que haya.
fn mirar(contenedor: Option<&NSView>, apta: bool) -> Sitio {
    let ventana = contenedor.and_then(NSView::window);
    let potencial = |p: &NSScreen| {
        p.maximum_potential_edr_color_component_value()
            .unwrap_or(1.0) as f32
    };
    let (margen, puede) = match ventana.as_ref().and_then(|v| v.screen()) {
        Some(p) => (p.maximum_edr_color_component_value() as f32, potencial(&p)),
        None => (1.0, la_mejor(potencial)),
    };
    Sitio {
        margen,
        visible: ventana
            .is_none_or(|v| v.occlusion_state().0 & NSWindowOcclusionState::Visible.0 != 0),
        amplio: puede > MARGEN_UTIL && apta && !hay_que_ceder(),
    }
}

fn la_mejor(potencial: impl Fn(&NSScreen) -> f32) -> f32 {
    // SAFETY: estamos en el hilo principal; es una lista de `NSScreen`, que se retiene al leerla.
    unsafe {
        let todas = NSScreen::screens();
        let cuantas: usize = msg_send![todas.as_ptr().cast::<AnyObject>(), count];
        (0..cuantas)
            .filter_map(|i| {
                let p: *mut NSScreen =
                    msg_send![todas.as_ptr().cast::<AnyObject>(), objectAtIndex: i];
                Retained::retain_raw(p)
            })
            .map(|p| potencial(&p))
            .fold(1.0, f32::max)
    }
}

/// ¿Toca ahorrar? En el modo de bajo consumo siempre, y con batería, si macOS lo pide. Enchufado no se le hace
/// caso: también lo pide al pasar a otra app, y el vídeo flotante cambiaría de luz cada vez.
fn hay_que_ceder() -> bool {
    NSProcessInfo::process_info().is_low_power_mode_enabled() || con_bateria() && lo_pide_macos()
}

fn con_bateria() -> bool {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSGetTimeRemainingEstimate() -> f64;
    }
    /// `kIOPSTimeRemainingUnlimited`: está enchufado.
    const ENCHUFADO: f64 = -2.0;
    // SAFETY: no recibe nada.
    unsafe { IOPSGetTimeRemainingEstimate() != ENCHUFADO }
}

fn lo_pide_macos() -> bool {
    // SAFETY: estamos en el hilo principal, y antes de macOS 26 no existe la pregunta y no se hace.
    unsafe {
        let app = NSApplication::shared_application();
        let app = app.as_ptr().cast::<AnyObject>();
        let sabe: BOOL = msg_send![
            app,
            respondsToSelector: sel!(applicationShouldSuppressHighDynamicRangeContent)
        ];
        if !from_objc_bool(sabe) {
            return false;
        }
        let si: BOOL = msg_send![app, applicationShouldSuppressHighDynamicRangeContent];
        from_objc_bool(si)
    }
}

/// Lo que dicen los Ajustes del Sistema de ver HDR: se puede quitar con batería. Tarda unos milisegundos, y la
/// primera vez unos cuarenta.
fn preguntar_si_es_apta(compartido: &Arc<Compartido>, contar: &Contar) {
    let (compartido, contar) = (compartido.clone(), contar.clone());
    std::thread::spawn(move || {
        if crate::tele::cargar(c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation")
            .is_err()
        {
            return;
        }
        // SAFETY: es un método de clase de AVFoundation, recién cargado, y vale desde cualquier hilo.
        let si: BOOL = unsafe { msg_send![class!(AVPlayer), eligibleForHDRPlayback] };
        let si = from_objc_bool(si);
        if compartido.apta.swap(si, Ordering::AcqRel) != si {
            contar(Suceso::Pantalla);
        }
    });
}

/// Llega con cada paso del margen: al subir el brillo o cuando aparece la capa, unas cien veces por segundo.
const PASOS: &str = "NSApplicationDidChangeScreenParametersNotification";
const APTA: &str = "AVPlayerEligibleForHDRPlaybackDidChangeNotification";
/// Lo que puede cambiar dónde o cómo se ve.
const AVISOS: [&str; 7] = [
    PASOS,
    "NSWindowDidChangeScreenNotification",
    "NSWindowDidChangeOcclusionStateNotification",
    "NSProcessInfoPowerStateDidChangeNotification",
    "NSApplicationShouldBeginSuppressingHighDynamicRangeContentNotification",
    "NSApplicationShouldEndSuppressingHighDynamicRangeContentNotification",
    APTA,
];

/// ¿Hay que volver a cuadrarlo todo? Con los pasos del margen, solo si cambia lo que toca hacer; los demás son
/// contados, y en pausa no hay otro latido que lo arregle.
fn hay_que_cuadrar(aviso: &str, antes: Option<bool>, ahora: bool) -> bool {
    aviso != PASOS || antes != Some(ahora)
}

/// Quien está atento a esos avisos. Al soltarlo deja de estarlo.
struct Vigia(Vec<Retained<AnyObject>>);

impl Vigia {
    fn nuevo(contenedor: &Retained<NSView>, compartido: &Arc<Compartido>, contar: &Contar) -> Self {
        let (centro, cola) = (
            NSNotificationCenter::default_center(),
            NSOperationQueue::main_queue(),
        );
        // Lo último que tocaba hacer, lo dijera el aviso que lo dijera.
        let amplio = std::rc::Rc::new(std::cell::Cell::new(None));
        let apuntar = |nombre: &'static str| {
            let (contenedor, compartido, contar) =
                (contenedor.clone(), compartido.clone(), contar.clone());
            let amplio = amplio.clone();
            let aviso = RcBlock::new(move |_: NonNull<NSNotification>| {
                if nombre == APTA {
                    preguntar_si_es_apta(&compartido, &contar);
                    return;
                }
                let sitio = mirar(Some(&contenedor), compartido.apta.load(Ordering::Acquire));
                if let Some(nucleo) = compartido.nucleo() {
                    nucleo.pantalla(sitio.margen, sitio.visible);
                }
                if hay_que_cuadrar(nombre, amplio.replace(Some(sitio.amplio)), sitio.amplio) {
                    contar(Suceso::Pantalla);
                }
            });
            // SAFETY: se atiende en la cola principal, así que lo que se lleva el bloque solo se toca y se
            // suelta en el hilo principal; el aviso se retira al soltar el `Vigia`.
            unsafe {
                centro.add_observer_for_name(
                    Some(&NSString::from_str(nombre)),
                    None,
                    Some(&cola),
                    &aviso,
                )
            }
        };
        Self(AVISOS.map(apuntar).into())
    }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        let centro = NSNotificationCenter::default_center();
        for quien in &self.0 {
            centro.remove_observer(quien);
        }
    }
}

/// La capa y su hilo.
struct Pantalla {
    vista: Retained<NSView>,
    proyector: Proyector,
}

impl Drop for Pantalla {
    fn drop(&mut self) {
        self.vista.remove_from_superview();
    }
}

/// La luz de lo que se está viendo, si es HDR. Va aparte del [`Reproductor`] porque es de AppKit y no sale del
/// hilo principal. Sin un vídeo HDR está vacía.
#[derive(Default)]
pub struct LuzDelVideo {
    luz: Option<Luz>,
    /// Nits a los que llega.
    pico: Option<f32>,
}

impl std::fmt::Debug for LuzDelVideo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuzDelVideo")
            .field("pico", &self.pico)
            .finish_non_exhaustive()
    }
}

impl LuzDelVideo {
    /// Cuando lo que se ve ya está en su capa: el hueco de ella, que va debajo de la interfaz, y lo mismo en una
    /// superficie para el vidrio que vaya encima.
    #[must_use]
    pub fn capa(&self) -> Option<(&NativeView, &NativeSurface)> {
        let luz = self.luz.as_ref()?;
        let esta = luz.compartido.en_la_capa.load(Ordering::Acquire);
        esta.then_some((&luz.hueco, &luz.compartido.detras))
    }

    /// Lo que se ve es HDR y llega a esos nits, o no lo es: lo cuenta [`Suceso::Brillo`].
    pub fn brilla(&mut self, r: &Reproductor, pico: Option<f32>) {
        self.solo_de(r);
        self.pico = pico;
        if let (Some(luz), Some(pico)) = (&mut self.luz, pico) {
            luz.pico(pico);
        }
        self.cuadrar(r);
    }

    /// La de otro proceso no vale para este.
    fn solo_de(&mut self, r: &Reproductor) {
        let otro = |l: &Luz| !Arc::ptr_eq(&l.compartido, r.compartido());
        if self.luz.as_ref().is_some_and(otro) {
            *self = Self::default();
        }
    }

    /// Pone la luz como toca en la pantalla en la que se está viendo. Solo desde el hilo de la interfaz; sin un
    /// vídeo HDR no hace nada.
    pub fn cuadrar(&mut self, r: &Reproductor) {
        self.solo_de(r);
        let Some(pico) = self.pico else {
            // La capa se queda hasta que se vea lo nuevo.
            if self.luz.is_some() && self.capa().is_none() {
                self.luz = None;
                // Si luego viene otro HDR, que no se adelante a su capa.
                r.ordenar(Orden::Amplia(false));
            }
            return;
        };
        if self.luz.is_none() {
            // Donde no puede ser, se ve como siempre.
            self.luz = Luz::nueva(r.compartido().clone(), r.contar().clone(), pico).ok();
        }
        let Some(luz) = &mut self.luz else { return };
        if let Some(peticion) = luz.cuadrar() {
            luz.sobra_lo_de_antes = peticion == Peticion::Amplia;
            r.ordenar(Orden::Amplia(peticion == Peticion::Amplia));
        }
        // Lo que se dejó de ver al pasar a la capa ya no hace falta. Solo entonces: después, lo que haya ahí es
        // lo que se va a ver al volver.
        if luz.sobra_lo_de_antes && luz.compartido.en_la_capa.load(Ordering::Acquire) {
            luz.sobra_lo_de_antes = false;
            r.superficie().clear();
        }
    }
}

/// Lo que hay que pedirle a mpv.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Peticion {
    /// Los fotogramas, en luz lineal y sin recoger.
    Amplia,
    /// Como siempre.
    DeSiempre,
}

/// La capa, quien la vigila y lo que se ha pedido.
struct Luz {
    // Se sueltan en este orden: primero quien avisa y después lo que toca.
    _vigia: Vigia,
    pantalla: Option<Pantalla>,
    contenedor: Retained<NSView>,
    hueco: NativeView,
    compartido: Arc<Compartido>,
    contar: Contar,
    pico: f32,
    pedida: Peticion,
    /// Al entrar en la capa hay que soltar el último fotograma de antes.
    sobra_lo_de_antes: bool,
    /// En este Mac no ha podido ser: no se vuelve a intentar.
    descartada: bool,
}

impl Luz {
    /// Se prepara para un vídeo que llega a `pico` nits. Aún no pide ni pinta nada: eso lo decide [`Self::cuadrar`].
    fn nueva(compartido: Arc<Compartido>, contar: Contar, pico: f32) -> Result<Self, String> {
        let no = || "aquí no hay ventana para la luz del vídeo".to_owned();
        if !NSThread::is_main_thread() {
            return Err(no());
        }
        let hueco = NativeView::new();
        let contenedor = {
            let asa = hueco.window_handle().map_err(|_| no())?;
            let RawWindowHandle::AppKit(asa) = asa.as_raw() else {
                return Err(no());
            };
            // SAFETY: estamos en el hilo principal y es la `NSView` del hueco, que está viva.
            unsafe { Retained::retain_raw(asa.ns_view.as_ptr().cast::<NSView>()) }.ok_or_else(no)?
        };
        // Mientras no conteste se da por buena: si no, el vídeo empezaría sin su luz.
        compartido.apta.store(true, Ordering::Release);
        preguntar_si_es_apta(&compartido, &contar);
        Ok(Self {
            _vigia: Vigia::nuevo(&contenedor, &compartido, &contar),
            pantalla: None,
            contenedor,
            hueco,
            compartido,
            contar,
            pico,
            pedida: Peticion::DeSiempre,
            sobra_lo_de_antes: false,
            descartada: false,
        })
    }

    fn pico(&mut self, pico: f32) {
        self.pico = pico;
        if let Some(p) = &self.pantalla {
            p.proyector.nucleo().pico(pico);
        }
    }

    /// Pone cada cosa como toca donde se está viendo. Devuelve lo que haya que pedirle a mpv.
    fn cuadrar(&mut self) -> Option<Peticion> {
        let sitio = mirar(
            Some(&self.contenedor),
            self.compartido.apta.load(Ordering::Acquire),
        );
        if self
            .pantalla
            .as_ref()
            .is_some_and(|p| p.proyector.nucleo().esta_roto())
        {
            self.descartada = true;
        }
        let amplio = sitio.amplio && !self.descartada;
        if self.pantalla.is_none() {
            if !amplio {
                return None;
            }
            match self.poner_pantalla(sitio.margen) {
                Ok(p) => self.pantalla = Some(p),
                Err(motivo) => {
                    self.descartada = true;
                    (self.contar)(Suceso::SinHacer(format!("luz del vídeo: {motivo}")));
                    return None;
                }
            }
        }
        let nucleo = self.pantalla.as_ref()?.proyector.nucleo();
        nucleo.pantalla(sitio.margen, sitio.visible);
        nucleo.ceder(!amplio);
        let toca = match (amplio, self.pedida) {
            (true, _) => Peticion::Amplia,
            // Primero se baja la luz y luego se cambia de camino: así no hay salto.
            (false, Peticion::Amplia) if !nucleo.ha_cedido() && !nucleo.esta_roto() => {
                Peticion::Amplia
            }
            (false, _) => Peticion::DeSiempre,
        };
        // La capa se quita cuando ya se ve lo otro.
        if toca == Peticion::DeSiempre
            && self.pedida == Peticion::DeSiempre
            && !self.compartido.en_la_capa.load(Ordering::Acquire)
        {
            self.compartido.cambiar_nucleo(None);
            self.compartido.detras.clear();
            self.pantalla = None;
        }
        (std::mem::replace(&mut self.pedida, toca) != toca).then_some(toca)
    }

    fn poner_pantalla(&self, margen: f32) -> Result<Pantalla, String> {
        let capa = proyector::capa()?;
        let proyector = Proyector::arrancar(
            capa.clone(),
            (margen, self.pico),
            self.compartido.en_la_capa.clone(),
            self.contar.clone(),
        )
        .map_err(|e| e.to_string())?;
        // SAFETY: estamos en el hilo principal: lo comprueba [`Self::nueva`], y de él no se sale.
        let vista = unsafe { NSView::with_frame(self.contenedor.bounds()) };
        // La capa antes que el permiso: así es la vista la que se queda con la nuestra.
        vista.set_layer(Some(&capa));
        vista.set_wants_layer(true);
        self.contenedor.add_subview(&vista);
        self.compartido
            .cambiar_nucleo(Some(proyector.nucleo().clone()));
        Ok(Pantalla { vista, proyector })
    }
}

impl Drop for Luz {
    fn drop(&mut self) {
        self.compartido.cambiar_nucleo(None);
        self.compartido.en_la_capa.store(false, Ordering::Release);
        self.compartido.detras.clear();
    }
}

/// Cómo van los colores en una superficie de luz amplia.
pub(crate) fn color() -> rune::ColorInfo {
    use rune::native_surface::Transfer;
    rune::ColorInfo {
        transfer: Transfer::Linear,
        gamut: rune::ColorGamut::Bt2020,
        ..rune::ColorInfo::default()
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use rune::native_surface::macos::PixelBuffer;
    use rune::{ColorGamut, ColorInfo};
    use rune_objc::io_surface::IOSurfaceLockOptions;

    use super::*;

    /// Una superficie como las de mpv, de dos filas iguales con esos puntos.
    pub(crate) fn superficie_con(puntos: &[[f32; 3]]) -> Fotograma {
        let s = crate::lienzo::superficie(puntos.len() as i32, 2, crate::lienzo::Formato::Amplio)
            .expect("memoria gráfica");
        let fila: Vec<u8> = puntos
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 1.0])
            .flat_map(|v| crate::cuadro::a_medio(v).to_ne_bytes())
            .collect();
        // SAFETY: bloqueada para escribir, cada fila cabe en lo que ocupa.
        unsafe {
            s.lock(IOSurfaceLockOptions(0), std::ptr::null_mut());
            for y in 0..2 {
                let donde = s.base_address().cast::<u8>().add(y * s.bytes_per_row());
                std::ptr::copy_nonoverlapping(fila.as_ptr(), donde, fila.len());
            }
            s.unlock(IOSurfaceLockOptions(0), std::ptr::null_mut());
        }
        let turno = PixelBuffer::from_io_surface(&s, color()).expect("se puede leer");
        Fotograma::nuevo(s, turno)
    }

    #[test]
    fn fuera_del_hilo_principal_no_hay_capa_y_se_ve_como_siempre() {
        assert!(Luz::nueva(Arc::default(), Arc::new(|_| {}), 1000.0).is_err());
    }

    #[test]
    fn cada_vez_que_macos_pide_ceder_se_atiende_y_los_pasos_del_margen_no_molestan() {
        let [empieza, acaba] = [AVISOS[4], AVISOS[5]];
        let mut antes = None;
        let mut llega =
            |aviso: &str, amplio: bool| hay_que_cuadrar(aviso, antes.replace(amplio), amplio);
        for vuelta in 0..3 {
            assert!(llega(empieza, false), "vuelta {vuelta}");
            assert!(!llega(PASOS, false));
            assert!(llega(acaba, true), "vuelta {vuelta}");
            assert!(!llega(PASOS, true));
        }
        assert!(llega(PASOS, false), "a otra pantalla, sin margen");
    }

    #[test]
    fn los_colores_de_la_superficie_son_los_de_un_video_hdr() {
        assert_eq!(
            (color().gamut, color().transfer),
            (ColorGamut::Bt2020, rune::native_surface::Transfer::Linear)
        );
        assert_ne!(color(), ColorInfo::default());
    }
}

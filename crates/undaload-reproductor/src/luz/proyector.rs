//! El hilo que lleva cada fotograma HDR a su capa. Copia de la superficie de mpv a la de la pantalla con la
//! tarjeta gráfica, recogiendo la luz en el margen que haya. Sin fotogramas nuevos ni cambios, duerme.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rune::native_surface::macos::PixelBuffer;
use rune_objc::cf::CfRef;
use rune_objc::core_graphics::{CGColorSpace, CGSize};
use rune_objc::foundation::NSString;
use rune_objc::io_surface::IOSurface;
use rune_objc::metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandQueue, MTLDevice, MTLLoadAction, MTLPipelineOption,
    MTLPixelFormat, MTLPrimitiveType, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
    create_system_default_device,
};
use rune_objc::quartz_core::CAMetalLayer;
use rune_objc::{Retained, autoreleasepool};

use super::curva::{BLANCO, creible};
use crate::mensajes::Suceso;

/// Lo que tarda en ceder el margen, o en recuperarlo: que no se note el paso.
const CEDE_EN: f32 = 0.5;
const PASO: Duration = Duration::from_millis(16);
/// Por debajo de esto, un cambio de margen no se ve.
const NO_SE_NOTA: f32 = 0.004;

/// Un fotograma de mpv en luz lineal. Mientras se tenga, mpv no vuelve a pintar en él.
pub(crate) struct Fotograma {
    superficie: CfRef<IOSurface>,
    /// Al soltarse avisa a mpv de que puede volver a usarla.
    _turno: PixelBuffer,
}

impl Fotograma {
    pub fn nuevo(superficie: CfRef<IOSurface>, turno: PixelBuffer) -> Self {
        Self {
            superficie,
            _turno: turno,
        }
    }

    #[cfg(test)]
    pub fn superficie(self) -> CfRef<IOSurface> {
        self.superficie
    }
}

// SAFETY: una `IOSurface` se puede retener, leer y soltar desde cualquier hilo.
unsafe impl Send for Fotograma {}

/// Lo que la app y el lector le dejan dicho al hilo.
struct Encargo {
    cuadro: Option<Fotograma>,
    /// Ya se ve en la superficie de siempre: lo que quede por presentar no cuenta.
    retirado: bool,
    /// Veces el blanco de la interfaz que da ahora la pantalla.
    pantalla: f32,
    /// Lo mismo, de lo más brillante del vídeo.
    pico: f32,
    /// Hay que quedarse en la luz de siempre.
    cede: bool,
    /// La ventana se ve.
    visible: bool,
    fin: bool,
    cambia: bool,
}

/// Lo que comparten el hilo que proyecta y los demás.
pub(crate) struct Nucleo {
    encargo: Mutex<Encargo>,
    aviso: Condvar,
    /// Ya no usa nada del margen de la pantalla.
    cedido: AtomicBool,
    /// La tarjeta gráfica no ha podido: hay que volver a la luz de siempre.
    roto: AtomicBool,
}

impl Nucleo {
    fn nuevo(pantalla: f32, pico: f32) -> Self {
        Self {
            encargo: Mutex::new(Encargo {
                cuadro: None,
                retirado: false,
                pantalla: pantalla.max(1.0),
                pico: creible(pico) / BLANCO,
                cede: false,
                visible: true,
                fin: false,
                cambia: false,
            }),
            aviso: Condvar::new(),
            cedido: AtomicBool::new(false),
            roto: AtomicBool::new(false),
        }
    }

    fn encargo(&self) -> MutexGuard<'_, Encargo> {
        self.encargo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cambiar(&self, cambio: impl FnOnce(&mut Encargo)) {
        {
            let mut e = self.encargo();
            cambio(&mut e);
            e.cambia = true;
        }
        self.aviso.notify_one();
    }

    /// Lo siguiente que hay que enseñar. Si lo anterior aún no se había enseñado, se salta.
    pub fn poner(&self, cuadro: Fotograma) {
        // El que se quita se suelta fuera del candado: al soltarlo se avisa a mpv.
        let mut quitado = None;
        self.cambiar(|e| {
            quitado = e.cuadro.replace(cuadro);
            e.retirado = false;
        });
    }

    /// Se vuelve a ver en la superficie de siempre. Devuelve si estaba en la capa. Va con el mismo candado que
    /// [`Self::presentado`]: un fotograma a medio presentar no la da otra vez por buena.
    pub fn retirar(&self, en_la_capa: &AtomicBool) -> bool {
        let mut e = self.encargo();
        e.retirado = true;
        let quitado = e.cuadro.take();
        let estaba = en_la_capa.swap(false, Ordering::AcqRel);
        drop(e);
        drop(quitado);
        estaba
    }

    /// Se acaba de presentar uno. Devuelve si es el primero que se ve en la capa.
    fn presentado(&self, en_la_capa: &AtomicBool) -> bool {
        let e = self.encargo();
        !e.retirado && !en_la_capa.swap(true, Ordering::AcqRel)
    }

    pub fn pico(&self, nits: f32) {
        self.cambiar(|e| e.pico = creible(nits) / BLANCO);
    }

    /// Lo que da la pantalla y si se ve la ventana.
    pub fn pantalla(&self, margen: f32, visible: bool) {
        let margen = if margen.is_finite() {
            margen.max(1.0)
        } else {
            1.0
        };
        let igual = {
            let e = self.encargo();
            (e.pantalla - margen).abs() < f32::EPSILON && e.visible == visible
        };
        if !igual {
            self.cambiar(|e| (e.pantalla, e.visible) = (margen, visible));
        }
    }

    /// Baja a la luz de siempre, o la recupera, poco a poco.
    pub fn ceder(&self, si: bool) {
        if self.encargo().cede != si {
            self.cambiar(|e| e.cede = si);
        }
    }

    pub fn ha_cedido(&self) -> bool {
        self.cedido.load(Ordering::Acquire)
    }

    pub fn esta_roto(&self) -> bool {
        self.roto.load(Ordering::Acquire)
    }

    fn acabar(&self) {
        self.cambiar(|e| e.fin = true);
    }
}

/// La capa, para el hilo que la pinta.
struct Capa(Retained<CAMetalLayer>);

// SAFETY: `CAMetalLayer` admite pedir y presentar sus dibujos desde otro hilo; aquí solo lo hace uno, y la
// app solo la coloca.
unsafe impl Send for Capa {}

/// Un hilo proyectando en una capa. Al soltarlo, acaba.
pub(super) struct Proyector(Arc<Nucleo>);

impl Drop for Proyector {
    fn drop(&mut self) {
        self.0.acabar();
    }
}

impl Proyector {
    /// Empieza a proyectar en `capa`. `en_la_capa` se enciende con el primer fotograma, y cada cambio de estado
    /// se cuenta.
    pub fn arrancar(
        capa: Retained<CAMetalLayer>,
        (pantalla, pico): (f32, f32),
        en_la_capa: Arc<AtomicBool>,
        contar: Arc<dyn Fn(Suceso) + Send + Sync>,
    ) -> std::io::Result<Self> {
        let nucleo = Arc::new(Nucleo::nuevo(pantalla, pico));
        let (suyo, capa) = (nucleo.clone(), Capa(capa));
        std::thread::Builder::new()
            .name("luz del vídeo".to_owned())
            .spawn(move || {
                let capa = capa;
                if let Err(motivo) = proyectar(&suyo, &capa.0, &en_la_capa, &*contar) {
                    suyo.roto.store(true, Ordering::Release);
                    contar(Suceso::SinHacer(format!("luz del vídeo: {motivo}")));
                    contar(Suceso::Pantalla);
                }
            })?;
        Ok(Self(nucleo))
    }

    pub fn nucleo(&self) -> &Arc<Nucleo> {
        &self.0
    }
}

/// Qué parte del margen se usa `dt` segundos después, camino de `meta`.
fn acercar(parte: f32, meta: f32, dt: f32) -> f32 {
    let paso = dt / CEDE_EN;
    if parte < meta {
        (parte + paso).min(meta)
    } else {
        (parte - paso).max(meta)
    }
}

fn proyectar(
    nucleo: &Nucleo,
    capa: &CAMetalLayer,
    en_la_capa: &AtomicBool,
    contar: &(dyn Fn(Suceso) + Send + Sync),
) -> Result<(), String> {
    let dispositivo = capa.device().ok_or("sin tarjeta gráfica")?;
    let maquina = autoreleasepool(|| Maquina::nueva(dispositivo))?;
    let mut vigente: Option<Fotograma> = None;
    let mut parte = 1.0_f32;
    // Con qué se pintó lo que se está viendo.
    let mut pintado: Option<(f32, f32)> = None;
    let mut antes = Instant::now();
    loop {
        let (nuevo, pantalla, pico, meta, visible) = {
            let mut e = nucleo.encargo();
            loop {
                if e.fin {
                    return Ok(());
                }
                if e.cambia {
                    break;
                }
                let meta = if e.cede { 0.0 } else { 1.0 };
                if parte == meta {
                    e = nucleo.aviso.wait(e).unwrap_or_else(PoisonError::into_inner);
                    antes = Instant::now();
                } else {
                    (e, _) = nucleo
                        .aviso
                        .wait_timeout(e, PASO)
                        .unwrap_or_else(PoisonError::into_inner);
                    break;
                }
            }
            e.cambia = false;
            (
                e.cuadro.take(),
                e.pantalla,
                e.pico,
                if e.cede { 0.0 } else { 1.0 },
                e.visible,
            )
        };
        parte = acercar(parte, meta, antes.elapsed().as_secs_f32().min(0.05));
        antes = Instant::now();
        if nucleo.cedido.swap(parte == 0.0, Ordering::AcqRel) != (parte == 0.0) {
            contar(Suceso::Pantalla);
        }
        if let Some(cuadro) = nuevo {
            vigente = Some(cuadro);
            pintado = None;
        }
        let Some(cuadro) = vigente.as_ref().filter(|_| visible) else {
            continue;
        };
        let margen = pantalla.powf(parte);
        if pintado.is_some_and(|(m, p)| (m - margen).abs() < NO_SE_NOTA && p == pico) {
            continue;
        }
        let presentado = autoreleasepool(|| {
            let (ancho, alto) = (cuadro.superficie.width(), cuadro.superficie.height());
            capa.set_drawable_size(CGSize {
                width: ancho as f64,
                height: alto as f64,
            });
            // Sin sitio en un segundo: la pantalla está dormida. Ya vendrá otro.
            let Some(dibujo) = capa.next_drawable() else {
                return Ok(false);
            };
            let orden = maquina.pintar(cuadro, &dibujo.texture(), pico, margen)?;
            // SAFETY: `pintar` ha cerrado su pincel y no la ha entregado, y `dibujo` lo acaba de dar la capa.
            unsafe {
                orden.present_drawable(&dibujo);
                orden.commit();
                // Hasta que no termine de leerla, mpv no puede volver a pintar en esa superficie.
                orden.wait_until_completed();
            }
            Ok::<_, String>(true)
        })?;
        if presentado {
            pintado = Some((margen, pico));
            if nucleo.presentado(en_la_capa) {
                contar(Suceso::EnSuLuz(true));
            }
        }
    }
}

/// Lo de la tarjeta gráfica.
pub(super) struct Maquina {
    dispositivo: Retained<MTLDevice>,
    cola: Retained<MTLCommandQueue>,
    revelado: Retained<MTLRenderPipelineState>,
}

const FORMATO: MTLPixelFormat = MTLPixelFormat::RGBA16Float;

/// Lo que recibe el sombreador, en el orden en que lo declara.
#[repr(C)]
struct Luz {
    pico: f32,
    margen: f32,
}

impl Maquina {
    pub fn nueva(dispositivo: Retained<MTLDevice>) -> Result<Self, String> {
        let no = |que: &str| format!("la tarjeta gráfica no da {que}");
        let fuente = NSString::from_str(include_str!("luz.metal"));
        let biblioteca = dispositivo
            .new_library_with_source(&fuente, None)
            .map_err(|_| no("el sombreador"))?;
        let funcion = |nombre: &str| {
            biblioteca
                .new_function_with_name(&NSString::from_str(nombre))
                .ok_or_else(|| no(nombre))
        };
        let plano = MTLRenderPipelineDescriptor::new();
        let (vertices, puntos) = (funcion("entera")?, funcion("revelar")?);
        plano.set_vertex_function(Some(&vertices));
        plano.set_fragment_function(Some(&puntos));
        // SAFETY: el primero existe siempre.
        unsafe { plano.color_attachments().object_at_indexed_subscript(0) }
            .set_pixel_format(FORMATO);
        let revelado = dispositivo
            .new_render_pipeline_state(&plano, MTLPipelineOption::None, None)
            .map_err(|_| no("la tubería"))?;
        let cola = dispositivo.new_command_queue().ok_or_else(|| no("cola"))?;
        Ok(Self {
            dispositivo,
            cola,
            revelado,
        })
    }

    /// Deja preparado el dibujo de `cuadro` en `destino`, que mide lo mismo.
    pub fn pintar(
        &self,
        cuadro: &Fotograma,
        destino: &MTLTexture,
        pico: f32,
        margen: f32,
    ) -> Result<Retained<MTLCommandBuffer>, String> {
        let s = &*cuadro.superficie;
        let plano = MTLTextureDescriptor::new();
        plano.set_pixel_format(FORMATO);
        plano.set_usage(MTLTextureUsage::ShaderRead);
        // SAFETY: son las medidas de una superficie viva de este formato, que comprobó quien la recibió; nadie
        // escribe en ella hasta que se suelta `cuadro`.
        let origen = unsafe {
            plano.set_width(s.width());
            plano.set_height(s.height());
            self.dispositivo.new_texture_with_iosurface(&plano, s, 0)
        }
        .ok_or("no se puede leer el fotograma")?;
        let pasada = MTLRenderPassDescriptor::new();
        // SAFETY: el primero existe siempre.
        let color = unsafe { pasada.color_attachments().object_at_indexed_subscript(0) };
        color.set_texture(Some(destino));
        color.set_load_action(MTLLoadAction::Clear);
        color.set_clear_color(MTLClearColor::new(0.0, 0.0, 0.0, 1.0));
        color.set_store_action(MTLStoreAction::Store);
        let orden = self.cola.command_buffer().ok_or("sin turno")?;
        // SAFETY: la orden es nueva, sin otro pincel, y la pasada pinta en una textura de este mismo formato.
        let pincel =
            unsafe { orden.render_command_encoder(&pasada) }.ok_or("sin turno para pintar")?;
        pincel.set_render_pipeline_state(&self.revelado);
        let luz = Luz { pico, margen };
        // SAFETY: la textura y los datos son los que declara el sombreador, y tres vértices los saca él solo.
        unsafe {
            pincel.set_fragment_texture(Some(&origen), 0);
            pincel.set_fragment_bytes((&raw const luz).cast(), size_of::<Luz>(), 0);
            pincel.draw_primitives(MTLPrimitiveType::Triangle, 0, 3, 1, 0);
            pincel.end_encoding();
        }
        Ok(orden)
    }
}

/// Una capa para luz de más. Sin metadatos a propósito: con ellos macOS recogería la luz otra vez, y a su modo.
pub(super) fn capa() -> Result<Retained<CAMetalLayer>, String> {
    let dispositivo = create_system_default_device().ok_or("sin tarjeta gráfica")?;
    let colores = CGColorSpace::extended_linear_srgb().ok_or("sin colores de luz amplia")?;
    let capa = CAMetalLayer::new();
    capa.set_device(Some(&dispositivo));
    capa.set_pixel_format(FORMATO);
    capa.set_colorspace(Some(&colores));
    capa.set_wants_extended_dynamic_range_content(true);
    capa.set_edr_metadata(None);
    capa.set_opaque(true);
    // Dos bastan: uno se ve y en el otro se pinta. A pantalla completa cada uno ocupa casi 50 MB.
    capa.set_maximum_drawable_count(2);
    // SAFETY: es una constante de Core Animation, que vale siempre.
    unsafe { capa.set_contents_gravity(rune_objc::quartz_core::kCAGravityResizeAspect) };
    Ok(capa)
}

#[cfg(test)]
mod tests {
    use rune_objc::metal::{MTLOrigin, MTLRegion, MTLSize, MTLStorageMode};

    use super::super::curva::{a_la_interfaz, recoger};
    use super::super::pruebas::superficie_con;
    use super::*;

    /// Lo que deja la tarjeta gráfica en la textura de la capa.
    fn pintado(puntos: &[[f32; 3]], pico: f32, margen: f32) -> Vec<[f32; 3]> {
        let dispositivo = create_system_default_device().expect("tarjeta gráfica");
        let maquina = Maquina::nueva(dispositivo.clone()).expect("sombreador");
        let cuadro = superficie_con(puntos);
        let plano = MTLTextureDescriptor::new();
        plano.set_pixel_format(FORMATO);
        plano.set_storage_mode(MTLStorageMode::Shared);
        plano.set_usage(MTLTextureUsage::RenderTarget);
        // SAFETY: mide lo que la superficie.
        let destino = unsafe {
            plano.set_width(puntos.len());
            plano.set_height(2);
            dispositivo.new_texture_with_descriptor(&plano)
        }
        .expect("textura");
        let orden = maquina
            .pintar(&cuadro, &destino, pico, margen)
            .expect("pinta");
        // SAFETY: `pintar` ha cerrado su pincel y no la ha entregado.
        unsafe {
            orden.commit();
            orden.wait_until_completed();
        }
        let mut medios = vec![0_u16; puntos.len() * 4];
        // SAFETY: caben la primera fila entera, de ocho bytes por punto.
        unsafe {
            destino.get_bytes(
                medios.as_mut_ptr().cast(),
                puntos.len() * 8,
                0,
                MTLRegion::new(MTLOrigin::new(0, 0, 0), MTLSize::new(puntos.len(), 1, 1)),
                0,
                0,
            );
        }
        medios
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2]].map(crate::cuadro::de_medio))
            .collect()
    }

    #[test]
    fn en_la_capa_hay_luz_por_encima_del_blanco_y_es_la_que_toca() {
        let pico = 1000.0 / BLANCO;
        let puntos = [
            [0.0; 3],
            [0.2; 3],
            [1.0; 3],
            [2.0; 3],
            [pico; 3],
            [3.0, 0.4, 0.1],
        ];
        for margen in [1.0, 1.5, 2.0, 4.0, 16.0] {
            let sale = pintado(&puntos, pico, margen);
            for (entra, sale) in puntos.iter().zip(&sale) {
                let mayor = entra.iter().copied().fold(0.0, f32::max);
                let parte = if mayor > 0.0 {
                    recoger(mayor, pico, margen) / mayor
                } else {
                    0.0
                };
                for (a, b) in a_la_interfaz(entra.map(|c| c * parte)).iter().zip(sale) {
                    assert!((a - b).abs() < 0.012, "{margen}: {entra:?} da {sale:?}");
                }
            }
            println!(
                "margen {margen}: 203 nits -> {:.3}, 1000 nits -> {:.3}",
                sale[2][0], sale[4][0]
            );
        }
        let amplio = pintado(&puntos, pico, 16.0);
        assert!((amplio[4][0] - 4.926).abs() < 0.02, "{:?}", amplio[4]);
        assert!(
            (amplio[2][0] - 1.0).abs() < 0.004,
            "el blanco es el de la interfaz"
        );
    }

    #[test]
    fn la_capa_pide_margen_y_macos_no_le_toca_la_luz() {
        let capa = capa().expect("capa");
        assert!(capa.wants_extended_dynamic_range_content());
        assert!(capa.edr_metadata().is_none());
        assert_eq!(capa.pixel_format(), FORMATO);
        assert!(capa.colorspace().is_some());
    }

    #[test]
    fn lo_que_llega_tarde_a_la_capa_no_la_da_por_buena() {
        let (nucleo, en_la_capa) = (Nucleo::nuevo(1.0, 1000.0), AtomicBool::new(false));
        assert!(nucleo.presentado(&en_la_capa) && !nucleo.presentado(&en_la_capa));
        assert!(nucleo.retirar(&en_la_capa));
        assert!(!nucleo.presentado(&en_la_capa), "ya se ve lo de siempre");
        assert!(!en_la_capa.load(Ordering::Acquire));
        nucleo.poner(superficie_con(&[[1.0; 3]; 8]));
        assert!(nucleo.presentado(&en_la_capa), "y con otro HDR vuelve");
    }

    #[test]
    fn ceder_no_da_un_salto() {
        let mut parte = 1.0;
        let mut margenes = vec![4.0_f32];
        while parte > 0.0 {
            parte = acercar(parte, 0.0, 0.016);
            margenes.push(4.0_f32.powf(parte));
        }
        assert!(margenes.len() > 25, "{}", margenes.len());
        assert!(
            margenes
                .windows(2)
                .all(|p| p[1] < p[0] && p[0] / p[1] < 1.05)
        );
        assert_eq!(margenes.last(), Some(&1.0));
        assert_eq!(acercar(0.99, 1.0, 1.0), 1.0);
    }

    /// Con una capa de verdad, sin ventana: enseña lo que le llega, cede poco a poco y suelta lo que tiene.
    #[test]
    fn el_hilo_ensena_cede_y_acaba() {
        let (contar, oido) = std::sync::mpsc::channel();
        let contar = Mutex::new(contar);
        let contar = Arc::new(move |s| {
            let _ = contar.lock().expect("candado").send(s);
        });
        let en_la_capa = Arc::<AtomicBool>::default();
        let capa = capa().expect("capa");
        let p = Proyector::arrancar(capa.clone(), (4.0, 1000.0), en_la_capa.clone(), contar)
            .expect("hilo");
        let espera = || oido.recv_timeout(Duration::from_secs(10)).expect("suceso");
        let suelto = Arc::<AtomicBool>::default();
        let (primero, visto) = (superficie_con(&[[2.0; 3]; 8]), suelto.clone());
        let turno = primero
            ._turno
            .on_release(move || visto.store(true, Ordering::Release));
        p.nucleo()
            .poner(Fotograma::nuevo(primero.superficie, turno));
        assert_eq!(espera(), Suceso::EnSuLuz(true));
        assert!(en_la_capa.load(Ordering::Acquire));
        assert_eq!(capa.drawable_size().width, 8.0);
        assert!(!suelto.load(Ordering::Acquire), "sigue siendo suyo");
        let antes = Instant::now();
        p.nucleo().ceder(true);
        assert_eq!(espera(), Suceso::Pantalla);
        assert!(p.nucleo().ha_cedido() && antes.elapsed() > Duration::from_millis(300));
        p.nucleo().ceder(false);
        assert_eq!(espera(), Suceso::Pantalla);
        assert!(!p.nucleo().ha_cedido());
        drop(p);
        let limite = Instant::now() + Duration::from_secs(5);
        while !suelto.load(Ordering::Acquire) {
            assert!(Instant::now() < limite, "no devuelve la superficie");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

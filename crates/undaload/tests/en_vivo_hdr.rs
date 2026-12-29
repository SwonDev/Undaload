//! Un vídeo HDR con sus blancos, en vivo y con números: lo que entrega mpv, lo que se lee del archivo, cuándo
//! entra y sale la capa, y que lo de encima no cambie.
//!
//! Va sin el armazón de pruebas: la capa es de AppKit y solo existe en el hilo principal. No abre ventanas.
//!
//! ```sh
//! scripts/muestras-de-video.sh /tmp/muestras
//! UNDALOAD_PRUEBA_DATOS=/tmp/x UNDALOAD_MUESTRAS=/tmp/muestras \
//!   cargo test -p undaload --test en_vivo_hdr -- --ignored
//! ```

use undaload_encierro as _;

#[path = "comun/emision.rs"]
mod emision;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use emision::emitir;
use rune::{Env, Runtime};
use rune_objc::cf::CFRunLoop;
use rune_objc::io_surface::{IOSurface, IOSurfaceLockOptions};
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_reproductor::{Cuadro, Lanzador, LuzDelVideo, Orden, Repeticion, Reproductor, Suceso};
use undaload_ui::reproduccion;
use undaload_ui::runtime::Entorno;
use undaload_ui::state::State;

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("en vivo: instala mpv y necesita las muestras; pide --ignored");
        return;
    }
    let carpeta = |que: &str| PathBuf::from(std::env::var_os(que).expect(que));
    let (datos, muestras) = (
        carpeta("UNDALOAD_PRUEBA_DATOS"),
        carpeta("UNDALOAD_MUESTRAS"),
    );
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let gestor = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
    asincrono
        .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
        .expect("instala mpv");
    let banco = Banco {
        lanzador: Lanzador {
            programa: std::env::current_exe().expect("este"),
            biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
            mudo: true,
            // Así cuenta cada fotograma, y se puede leer.
            muestra: true,
        },
        muestras,
        asincrono,
    };
    // Nits de cada barra, en veces el blanco de la interfaz.
    let en_blancos = |nits: [f64; 8]| nits.map(|n| n / 203.0);
    let hlg = [0.0, 0.0474, 0.1294, 0.2494, 1.0, 1.867, 3.539, 4.926];
    for (archivo, pico, barras) in [
        (
            "hdr-pq.mkv",
            1000.0,
            en_blancos([0.1, 10.0, 100.0, 203.0, 400.0, 600.0, 800.0, 1000.0]),
        ),
        (
            "hdr-pq-4000.mkv",
            4000.0,
            en_blancos([0.1, 10.0, 100.0, 203.0, 1000.0, 2000.0, 3000.0, 4000.0]),
        ),
        ("hdr-hlg.mkv", 1000.0, hlg),
    ] {
        banco.las_barras_valen_lo_que_tienen_que_valer(archivo, pico, &barras);
        println!("test {archivo} ... ok");
    }
    if banco.muestras.join("dv84.mov").exists() {
        banco.dolby_vision_tambien();
        println!("test dv84.mov ... ok");
    } else {
        println!("sin dv84.mov: Dolby Vision se queda sin mirar");
    }
    banco.cede_cuando_macos_lo_quita_y_vuelve();
    println!("test cede_cuando_macos_lo_quita_y_vuelve ... ok");
    banco.lo_que_no_es_hdr_ni_se_entera();
    println!("test lo_que_no_es_hdr_ni_se_entera ... ok");
    banco.en_la_app_entra_y_sale_sin_perder_la_imagen(&datos);
    println!("test en_la_app_entra_y_sale_sin_perder_la_imagen ... ok");
}

struct Banco {
    lanzador: Lanzador,
    muestras: PathBuf,
    asincrono: tokio::runtime::Runtime,
}

/// Lo que se está viendo, y lo último que se ha oído de él.
struct Visto {
    r: Reproductor,
    luz: LuzDelVideo,
    oido: Receiver<Suceso>,
    brillo: Option<f32>,
    cuadro: u32,
    copia: u32,
    _emision: undaload_engines::emision::Emision,
}

impl Visto {
    /// Atiende a macOS y al reproductor hasta que se cumpla `que`.
    fn hasta(&mut self, nombre: &str, que: impl Fn(&Self) -> bool) {
        let limite = Instant::now() + Duration::from_secs(30);
        let habia = self.hay_imagen();
        while !que(self) {
            assert!(
                !habia || self.hay_imagen(),
                "«{nombre}» deja un hueco negro"
            );
            assert!(Instant::now() < limite, "no llega «{nombre}»");
            CFRunLoop::run_default_mode(0.005, false);
            while let Ok(s) = self.oido.try_recv() {
                match s {
                    Suceso::Fallo(m) | Suceso::SinHacer(m) => panic!("esperando «{nombre}»: {m}"),
                    Suceso::Brillo(b) => {
                        self.brillo = b;
                        self.luz.brilla(&self.r, b);
                    }
                    Suceso::EnSuLuz(_) | Suceso::Pantalla => self.luz.cuadrar(&self.r),
                    Suceso::Cuadro(n) => self.cuadro = n,
                    Suceso::Captura(n) => self.copia = n,
                    _ => {}
                }
            }
        }
    }

    fn hay_imagen(&self) -> bool {
        self.luz.capa().is_some() || self.r.superficie().latest().is_some()
    }

    /// Rojo, verde y azul en el centro de cada barra, tal como los deja mpv, y el mayor de todos.
    fn barras(&self) -> ([[f64; 3]; 8], f64) {
        let s = IOSurface::lookup(self.cuadro).expect("sigue ahí");
        assert_eq!(s.pixel_format(), u32::from_be_bytes(*b"RGhA"));
        let (ancho, alto, paso) = (s.width(), s.height(), s.bytes_per_row());
        // SAFETY: bloqueada para leer, mide `paso` por `alto` bytes.
        let bytes = unsafe {
            s.lock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut());
            let todo =
                std::slice::from_raw_parts(s.base_address().cast::<u8>(), paso * alto).to_vec();
            s.unlock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut());
            todo
        };
        let valor = |x: usize, y: usize, canal: usize| {
            let i = y * paso + x * 8 + canal * 2;
            de_medio(u16::from_ne_bytes([bytes[i], bytes[i + 1]]))
        };
        let mayor = (0..alto)
            .step_by(3)
            .flat_map(|y| (0..ancho).step_by(3).map(move |x| (x, y)))
            .flat_map(|(x, y)| (0..3).map(move |c| (x, y, c)))
            .map(|(x, y, c)| valor(x, y, c))
            .fold(0.0, f64::max);
        let barra =
            |n: usize| std::array::from_fn(|c| valor(ancho * (2 * n + 1) / 16, alto / 2, c));
        (std::array::from_fn(barra), mayor)
    }
}

/// Lo que se le pregunta a macOS para saber si toca ceder.
#[derive(Clone, Copy)]
enum Pregunta {
    PuedeVerHdr,
    Ahorra,
}

/// Cambia en este proceso lo que contesta macOS, para que se pueda ver HDR o no, y avisa como hace él.
fn que_macos_diga(que: Pregunta, si: bool) {
    use rune_objc::foundation::{NSNotificationCenter, NSProcessInfo, NSString};
    use rune_objc::runtime::{BOOL, Sel};
    use rune_objc::{AnyObject, class, sel};
    use std::ffi::{c_char, c_void};
    unsafe extern "C" {
        fn object_getClass(de: *const c_void) -> *mut c_void;
        fn class_replaceMethod(
            clase: *mut c_void,
            que: Sel,
            como: unsafe extern "C" fn(*const AnyObject, Sel) -> BOOL,
            tipos: *const c_char,
        ) -> *mut c_void;
    }
    unsafe extern "C" fn no(_: *const AnyObject, _: Sel) -> BOOL {
        rune_objc::objc_bool(false)
    }
    unsafe extern "C" fn si_puede(_: *const AnyObject, _: Sel) -> BOOL {
        rune_objc::objc_bool(true)
    }
    // SAFETY: son métodos sin argumentos que devuelven un `BOOL`, igual que los que se ponen; estamos en
    // el hilo principal, y el aviso no lleva nada.
    unsafe {
        let (clase, metodo, contesta, aviso) = match que {
            Pregunta::PuedeVerHdr => (
                object_getClass(std::ptr::from_ref(class!(AVPlayer)).cast()),
                sel!(eligibleForHDRPlayback),
                si,
                "AVPlayerEligibleForHDRPlaybackDidChangeNotification",
            ),
            Pregunta::Ahorra => (
                object_getClass(NSProcessInfo::process_info().as_ptr().cast()),
                sel!(isLowPowerModeEnabled),
                !si,
                "NSProcessInfoPowerStateDidChangeNotification",
            ),
        };
        class_replaceMethod(
            clase,
            metodo,
            if contesta { si_puede } else { no },
            c"B@:".as_ptr(),
        );
        NSNotificationCenter::default_center().post_notification_name(
            &NSString::from_str(aviso),
            None,
            None,
        );
    }
}

/// Un número de media precisión.
fn de_medio(m: u16) -> f64 {
    let (exponente, resto) = (i32::from(m >> 10 & 0x1f), f64::from(m & 0x3ff));
    let signo = if m & 0x8000 == 0 { 1.0 } else { -1.0 };
    signo
        * if exponente == 0 {
            resto * 2.0_f64.powi(-24)
        } else {
            (1.0 + resto / 1024.0) * 2.0_f64.powi(exponente - 15)
        }
}

impl Banco {
    fn abrir(&self, archivo: &str) -> Visto {
        let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
        let emision = self
            .asincrono
            .block_on(emitir(&manager, &self.muestras.join(archivo)));
        let (contar, oido) = channel();
        let r = Reproductor::arrancar(
            &self.lanzador,
            emision.puerto(),
            move |s| {
                let _ = contar.send(s);
            },
            None,
        )
        .expect("arranca");
        r.ordenar(Orden::Tamano {
            ancho: 1280,
            alto: 720,
        });
        r.ordenar(Orden::Abrir {
            url: emision.url().to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: true,
            lista: false,
            de_audio: false,
        });
        Visto {
            r,
            luz: LuzDelVideo::default(),
            oido,
            brillo: None,
            cuadro: 0,
            copia: 0,
            _emision: emision,
        }
    }

    fn las_barras_valen_lo_que_tienen_que_valer(&self, archivo: &str, pico: f32, barras: &[f64]) {
        let mut v = self.abrir(archivo);
        v.hasta("la capa", |v| v.luz.capa().is_some());
        assert_eq!(v.brillo, Some(pico), "lo que dice el archivo");
        let (leidas, mayor) = v.barras();
        println!("{archivo}: pico {pico} nits, máximo en la superficie {mayor:.3}");
        for (toca, leida) in barras.iter().zip(leidas) {
            println!("  {toca:8.4} -> {leida:.4?}");
            for canal in leida {
                // Diez bits de señal: un escalón es cerca de un 2 %.
                assert!(
                    (canal - toca).abs() < 0.025 * toca + 0.001,
                    "{toca}: {leida:?}"
                );
            }
        }
        assert!(mayor > 4.8);
        // Guardado como imagen, no se quema: cada barra se sigue distinguiendo de la anterior.
        let foto = v.r.cuadro().and_then(|c| c.entero()).expect("se lee");
        let luces: Vec<u8> = (0..8)
            .map(|n| foto.rgb[(360 * 1280 + 80 + n * 160) * 3])
            .collect();
        println!("  en una foto: {luces:?}");
        // En ocho bits, las de más de diez veces el blanco pueden caer en el mismo escalón.
        assert!(
            luces[..6].windows(2).all(|l| l[1] > l[0]) && luces.is_sorted(),
            "{luces:?}"
        );
        // Y lo mismo al copiar lo que se ve.
        v.r.ordenar(Orden::Capturar);
        v.hasta("la copia", |v| v.copia != 0);
        let copia = Cuadro::de_captura(v.copia).and_then(|c| c.entero());
        assert_eq!(copia, Some(foto));
        // De vuelta a la luz de siempre, en pausa: sigue habiendo imagen y la capa se va.
        v.r.ordenar(Orden::Amplia(false));
        v.hasta("lo de siempre", |v| {
            v.luz.capa().is_none() && v.r.superficie().latest().is_some()
        });
        let foto = v.r.cuadro().and_then(|c| c.entero()).expect("se lee");
        let vuelta: Vec<u8> = (0..8)
            .map(|n| foto.rgb[(360 * 1280 + 80 + n * 160) * 3])
            .collect();
        println!("  en la luz de siempre: {vuelta:?}");
        for (a, b) in luces.iter().zip(&vuelta) {
            assert!(
                a.abs_diff(*b) <= 6,
                "el paso no es un salto: {luces:?} {vuelta:?}"
            );
        }
    }

    fn dolby_vision_tambien(&self) {
        let mut v = self.abrir("dv84.mov");
        v.hasta("la capa", |v| v.luz.capa().is_some());
        let (_, mayor) = v.barras();
        println!(
            "dv84.mov: pico {:?} nits, máximo en la superficie {mayor:.3}",
            v.brillo
        );
        assert!(v.brillo.is_some_and(|b| (950.0..1050.0).contains(&b)));
        assert!(mayor > 1.5);
    }

    /// Como al quitar el HDR con batería en Ajustes del Sistema: macOS dice que no y avisa.
    fn cede_cuando_macos_lo_quita_y_vuelve(&self) {
        let mut v = self.abrir("hdr-pq.mkv");
        v.r.ordenar(Orden::Repetir(Repeticion::Entero));
        v.hasta("la capa", |v| v.luz.capa().is_some());
        for vuelta in 0..12 {
            // La mitad, por el permiso de ver HDR; la otra, por el modo de bajo consumo.
            let pregunta = if vuelta < 6 {
                Pregunta::PuedeVerHdr
            } else {
                Pregunta::Ahorra
            };
            // En pausa no llega otro fotograma que lo arregle.
            v.r.ordenar(Orden::Pausa(vuelta % 2 == 1));
            let desde = Instant::now();
            que_macos_diga(pregunta, false);
            v.hasta("que ceda", |v| v.luz.capa().is_none());
            let tarda = desde.elapsed();
            println!("vuelta {vuelta}: cede en {tarda:.0?}");
            assert!(tarda > Duration::from_millis(450), "de golpe se nota");
            que_macos_diga(pregunta, true);
            v.hasta("que vuelva", |v| v.luz.capa().is_some());
        }
    }

    fn lo_que_no_es_hdr_ni_se_entera(&self) {
        let mut v = self.abrir("base.mp4");
        v.hasta("imagen", |v| v.cuadro != 0);
        let s = IOSurface::lookup(v.cuadro).expect("sigue ahí");
        assert_eq!(s.pixel_format(), u32::from_be_bytes(*b"BGRA"));
        assert_eq!(v.brillo, None);
        assert!(v.luz.capa().is_none() && v.r.superficie().latest().is_some());
    }

    fn en_la_app_entra_y_sale_sin_perder_la_imagen(&self, datos: &std::path::Path) {
        let carpeta = datos.join("hdr");
        let _ = std::fs::remove_dir_all(&carpeta);
        let _ = std::fs::remove_file(datos.join("undaload.db"));
        let entorno = Entorno::en(datos, &carpeta).expect("entorno");
        let motores = entorno.motores();
        let ruta = self.muestras.join("hdr-pq.mkv");
        let id = ruta.display().to_string();
        let detalle = self.asincrono.block_on(async {
            drop(emitir(&motores, &ruta).await);
            motores.detalle(&id).await.expect("detalle")
        });
        let indice = detalle.archivos[0].indice;
        let mut app =
            undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), Env::new(true, 2.0));
        app.update(move |s, _| {
            s.entorno = entorno;
            s.descarga_abierta = Some(id);
            s.detalle = Some(Ok(detalle));
            s.preferencias.volumen = 0.0;
            reproduccion::ver(s, indice);
        });
        let en_la_capa = |s: &State| s.viendo.as_ref().is_some_and(|v| v.luz.capa().is_some());
        latir_hasta(&mut app, "la capa", en_la_capa);
        // El hueco está puesto donde la imagen, y es el único.
        latir_hasta(&mut app, "algo más", |_| true);
        app.frame(1.0 / 60.0);
        let huecos: Vec<_> = app.native_views().iter().map(|d| d.rect).collect();
        assert_eq!(huecos, [[0.0, 0.0, 2240.0, 1480.0]]);
        // A la ventana pequeña y de vuelta: es la misma capa, y no se pierde.
        app.update(reproduccion::sacar);
        latir_hasta(&mut app, "sigue la capa fuera", en_la_capa);
        app.update(|s, _| reproduccion::volver(s));
        latir_hasta(&mut app, "y dentro", en_la_capa);
        app.update(|s, _| reproduccion::cerrar(s));
        app.frame(1.0 / 60.0);
        assert!(app.native_views().is_empty(), "al cerrar no queda nada");
    }
}

fn latir_hasta(app: &mut Runtime<State>, nombre: &str, que: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(30);
    loop {
        CFRunLoop::run_default_mode(0.005, false);
        app.update(|_, tx| tx.request_poll());
        app.frame(1.0 / 60.0);
        if que(&app.state) {
            return;
        }
        assert!(Instant::now() < limite, "no llega «{nombre}»");
        std::thread::sleep(Duration::from_millis(10));
    }
}

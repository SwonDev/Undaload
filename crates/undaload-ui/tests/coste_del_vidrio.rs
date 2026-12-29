//! Cuánto cuesta un fotograma con el mar en movimiento y piezas flotando encima. No falla por
//! tiempos: enseña la tabla para comparar antes y después.
//!
//! ```sh
//! cargo test --release -p undaload-ui --test coste_del_vidrio -- --ignored --nocapture
//! ```

use undaload_encierro as _;

use std::time::Instant;

use rune::tooling::HeadlessStepperConfig;
use undaload_ui::state::State;

/// Una pantalla y cómo llegar a ella desde la escena.
type Pantalla = (&'static str, &'static str, fn(&mut State));

const PANTALLAS: [Pantalla; 6] = [
    ("portada", "inicio", |_| {}),
    ("portada y diálogo", "inicio", |s| {
        undaload_ui::runtime::abrir_anadir(s);
    }),
    ("descargas", "descargas", |_| {}),
    ("descargas y diálogo", "anadir", |_| {}),
    ("explorar", "explorar", |_| {}),
    ("explorar, sin fotos", "explorar-chat", |_| {}),
];
const FOTOGRAMAS: usize = 360;

fn resumen(mut v: Vec<f64>) -> String {
    if v.is_empty() {
        return "sin medida".to_owned();
    }
    v.sort_by(f64::total_cmp);
    let en = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
    format!("{:5.2} · {:5.2}", en(0.5), en(0.95))
}

#[test]
#[ignore = "mide, no comprueba"]
fn coste_por_fotograma() {
    println!("2240 × 1480 px, mediana · p95 en ms");
    println!("{:<22} {:>15} {:>15}", "", "CPU", "hasta el píxel");
    for (nombre, escena, preparar) in PANTALLAS {
        let ajustes = HeadlessStepperConfig::default()
            .size(1120.0, 740.0)
            .scale(2.0)
            .fps(120.0)
            .scene(escena);
        let mut visor = undaload_ui::app_aislada()
            .headless_stepper(ajustes)
            .expect("visor");
        visor.step_frames(30).expect("arranque");
        visor.update(|s, _| preparar(s));
        visor.step_frames(120).expect("asentar");
        let tiempos = visor.step_frames(FOTOGRAMAS).expect("medir");
        let cpu = tiempos
            .iter()
            .map(|t| t.update_ms + t.layout_ms + t.paint_ms + t.encode_ms)
            .collect();
        // La marca de GPU de Rune no abarca las pasadas de un compositor propio: se mide lo que
        // tarda el fotograma entero en estar pintado y leído, que es igual para todos.
        let entero = (0..FOTOGRAMAS / 3)
            .map(|_| {
                let empieza = Instant::now();
                visor.step_and_read_rgba().expect("fotograma");
                empieza.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        println!("{nombre:<22} {:>15} {:>15}", resumen(cpu), resumen(entero));
    }
}

/// Lo que se ve de la app un rato largo, por si hay algo que siga trabajando sin que se mueva.
const DE_FONDO: [&str; 10] = [
    "inicio",
    "resultados",
    "carga-resultados",
    "biblioteca-llena",
    "descargas",
    "undine-quieta",
    "asistente-vacio",
    "undine-trabaja",
    "musica",
    "explorar",
];

/// Instrucciones y tiempo de procesador de todo el proceso, y tiempo del hilo que llama.
fn gastado() -> [f64; 3] {
    // SAFETY: las dos llamadas solo escriben en estructuras propias, a cero y del tipo que piden.
    unsafe {
        let mut uso: libc::rusage_info_v4 = std::mem::zeroed();
        let leido =
            libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut uso).cast());
        assert_eq!(leido, 0, "proc_pid_rusage");
        let mut hilo: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut hilo);
        let mut todo: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &raw mut todo);
        let ms = |t: libc::timespec| t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6;
        [uso.ri_instructions as f64 / 1e6, ms(todo), ms(hilo)]
    }
}

/// El gasto en instrucciones no depende de lo ocupado que esté el Mac, así que sirve para comparar.
#[test]
#[ignore = "mide, no comprueba"]
fn instrucciones_por_fotograma() {
    println!("3024 × 1732 px, 30 por segundo; por fotograma");
    println!(
        "{:<18} {:>9} {:>9} {:>9} {:>8} {:>7} {:>7} {:>7}",
        "", "Minstr", "ms todo", "ms hilo", "pasadas", "piezas", "pintar", "enviar"
    );
    for escena in DE_FONDO {
        let ajustes = HeadlessStepperConfig::default()
            .size(1512.0, 866.0)
            .scale(2.0)
            .fps(30.0)
            .scene(escena);
        let mut visor = undaload_ui::app_aislada()
            .headless_stepper(ajustes)
            .expect("visor");
        let ultimo = visor.step_frames(150).expect("asentar").pop();
        let mut tandas: Vec<[f64; 3]> = (0..5)
            .map(|_| {
                let antes = gastado();
                visor.step_frames(60).expect("medir");
                let luego = gastado();
                std::array::from_fn(|i| (luego[i] - antes[i]) / 60.0)
            })
            .collect();
        tandas.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let [instrucciones, todo, hilo] = tandas[2];
        let Some(u) = ultimo else { continue };
        println!(
            "{escena:<18} {instrucciones:>9.2} {todo:>9.2} {hilo:>9.2} {:>8} {:>7} {:>7.2} {:>7.2}",
            u.extra_passes, u.instance_count, u.paint_ms, u.encode_ms
        );
    }
}

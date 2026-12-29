//! Lo que gasta la app en cada estado en que se queda un rato largo: fotogramas por segundo, instrucciones de cada uno
//! y memoria. Las instrucciones no dependen de lo ocupado que esté el Mac, así que sirven para comparar.
//!
//! ```sh
//! cargo test --release -p undaload-ui --lib consumo -- --ignored --nocapture --test-threads 1
//! ```

use rune::Env;
use rune::tooling::HeadlessStepperConfig;

use super::uso::Uso;
use super::*;
use crate::biblioteca::gestos;

type Caso = (&'static str, fn(&mut State), bool);

/// Qué se ve, y si además baja algo, que cuenta cómo va cada segundo.
const CASOS: [Caso; 8] = [
    ("Buscar", |s| escena(s, "inicio"), false),
    ("Buscar, bajando", |s| escena(s, "inicio"), true),
    ("Descargas", |s| escena(s, "descargas"), false),
    ("Descargas, bajando", |s| escena(s, "descargas"), true),
    ("Undine quieta", |s| escena(s, "undine-quieta"), false),
    ("Undine trabaja", |s| escena(s, "undine-trabaja"), false),
    ("Biblioteca 10.000", muchas, false),
    ("Biblioteca, bajando", muchas, true),
];

fn escena(s: &mut State, cual: &str) {
    let (_, preparar) = crate::escenas::ESCENAS
        .iter()
        .find(|(nombre, _)| *nombre == cual)
        .expect("escena");
    preparar(s);
}

fn muchas(s: &mut State) {
    s.pantalla = Pantalla::Biblioteca;
    s.biblioteca.cargada = true;
    s.biblioteca.general = Some(gestos::BASE.into());
    s.biblioteca.poner_fichas(gestos::indice(10_000));
    crate::biblioteca::poner_al_dia_ya(s);
}

/// Cómo está la ventana: con otra delante, o con una de cristal que la tapa entera.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Estado {
    SinFoco,
    TrasCristal,
}

fn poner(s: &mut State, estado: Estado) {
    s.oceano.en_foco.set(false);
    s.oceano.tras_cristal.set(estado == Estado::TrasCristal);
}

/// Fotogramas por segundo que pide, en una pantalla de 60, pasados cinco segundos.
fn fotogramas((_, preparar, baja): Caso, estado: Estado) -> f64 {
    const CUENTA: f64 = 20.0;
    let mut rt = crate::app_aislada().headless_runtime((1512.0, 866.0), Env::new(true, 2.0));
    preparar(&mut rt.state);
    let (mut t, mut van, mut segundo) = (0.0, 0, 0_u32);
    while t < 5.0 + CUENTA {
        poner(&mut rt.state, estado);
        let mut espera = if rt.animating() || rt.live_pending() {
            0.0
        } else {
            rt.next_wake().map_or(1.0, |e| e.as_secs_f64())
        };
        if baja {
            espera = espera.min(f64::from(segundo + 1) - t);
        }
        let paso = (espera * 60.0 - 1e-6).ceil().max(1.0) / 60.0;
        t += paso;
        if baja && t >= f64::from(segundo + 1) {
            segundo += 1;
            aplicar(&mut rt.state, gestos::noticia(u64::from(segundo)));
        }
        rt.frame(paso);
        van += usize::from(t >= 5.0);
    }
    van as f64 / CUENTA
}

/// Por fotograma dibujado de verdad, a ese ritmo.
fn por_fotograma((_, preparar, baja): Caso, estado: Estado, ritmo: f64) -> [f64; 2] {
    let ajustes = HeadlessStepperConfig::default()
        .size(1512.0, 866.0)
        .scale(2.0)
        .fps(ritmo);
    let mut visor = crate::app_aislada()
        .headless_stepper(ajustes)
        .expect("visor");
    visor.update(|s, _| {
        preparar(s);
        poner(s, estado);
    });
    // Que compile lo suyo antes de contar.
    visor.step_frames(150).expect("asentar");
    let mut vuelta = 0;
    let mut segundo = |visor: &mut rune::tooling::HeadlessStepper<State>| {
        vuelta += 1;
        visor.update(|s, _| {
            poner(s, estado);
            if baja {
                aplicar(s, gestos::noticia(vuelta));
            }
        });
        visor.step_frames(ritmo as usize).expect("medir");
    };
    segundo(&mut visor);
    let mut tandas: Vec<[f64; 2]> = (0..9)
        .map(|_| {
            let antes = Uso::ahora();
            segundo(&mut visor);
            let luego = Uso::ahora();
            [(luego.minstr - antes.minstr) / ritmo, luego.memoria]
        })
        .collect();
    tandas.sort_by(|a, b| a[0].total_cmp(&b[0]));
    tandas[4]
}

#[test]
#[ignore = "mide, no comprueba"]
fn por_estado() {
    println!("CONSUMO: 3024 × 1732 px");
    println!(
        "CONSUMO: {:<20} {:<12} {:>7} {:>13} {:>9} {:>6}",
        "", "", "fps", "Minstr/fotog.", "Minstr/s", "MB"
    );
    // Uno solo, para mirarlo con `sample`: UNDALOAD_CASO=«Biblioteca 10.000».
    let solo = std::env::var("UNDALOAD_CASO").ok();
    let casos = CASOS
        .into_iter()
        .filter(|(nombre, ..)| solo.as_deref().is_none_or(|s| s == *nombre));
    for caso in casos {
        for estado in [Estado::SinFoco, Estado::TrasCristal] {
            let ritmo = fotogramas(caso, estado);
            let [cada, memoria] = por_fotograma(caso, estado, ritmo.round().max(1.0));
            println!(
                "CONSUMO: {:<20} {:<12} {ritmo:>7.1} {cada:>13.2} {:>9.0} {memoria:>6.0}",
                caso.0,
                format!("{estado:?}"),
                cada * ritmo,
            );
        }
    }
}

/// Lo que cuesta preguntar a los motores mientras algo baja, que se hace cada segundo, según lo que haya en la lista.
#[test]
#[ignore = "mide, no comprueba"]
fn preguntar_a_los_motores() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    for cuantas in [20, 500, 3_000] {
        let base = std::env::temp_dir().join(format!("undaload-consumo-{}", std::process::id()));
        std::fs::create_dir_all(base.join("bajadas")).expect("base");
        let store = Store::abrir(&base.join("undaload.db")).expect("base de datos");
        for i in 0..cuantas {
            // La mitad, carpetas: de ellas hay que saber qué traen.
            let suya = base.join(format!("bajadas/{i}"));
            let ruta = if i % 2 == 0 {
                std::fs::create_dir_all(&suya).expect("carpeta");
                std::fs::write(suya.join("Película.mkv"), b"x").expect("archivo");
                suya
            } else {
                let archivo = suya.with_extension("mkv");
                std::fs::write(&archivo, b"x").expect("archivo");
                archivo
            };
            let d = Descarga {
                infohash: format!("{i:040x}"),
                nombre: format!("Suelta {i}"),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(1_000),
                ruta: Some(ruta.display().to_string()),
            };
            store.alta(&d).expect("alta");
        }
        let motores = EngineManager::nueva(store);
        let mut partes = [0.0; 4];
        let mut mirados = crate::continuar::Mirados::default();
        const VUELTAS: usize = 20;
        for vuelta in 0..=VUELTAS {
            let a = Uso::ahora().minstr;
            let panorama = runtime.block_on(motores.panorama()).expect("panorama");
            let b = Uso::ahora().minstr;
            let registro = motores.store().listar().expect("lista");
            let propias = motores.store().compartidos_propios().expect("propias");
            let c = Uso::ahora().minstr;
            let leido = Ok((panorama, registro));
            let _ = huella_instantanea(&leido, &HashMap::new(), &propias);
            let d = Uso::ahora().minstr;
            // Con algo bajando cambia cada segundo, así que esto también va en cada vuelta.
            let Ok((_, registro)) = leido else {
                unreachable!("se acaba de leer");
            };
            let _ = crate::continuar::que_traen(&motores, &registro, &mut mirados);
            let e = Uso::ahora().minstr;
            // La primera abre y prepara.
            if vuelta > 0 {
                for (parte, suyo) in partes.iter_mut().zip([b - a, c - b, d - c, e - d]) {
                    *parte += suyo / VUELTAS as f64;
                }
            }
        }
        let [panorama, lista, huella, traen] = partes;
        println!(
            "CONSUMO: {cuantas:>5} en la lista: preguntar {panorama:.2} + leer la base {lista:.2} + comparar {huella:.2} + qué traen {traen:.2} = {:.2} Minstr",
            partes.iter().sum::<f64>()
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Lo que deja en memoria mirar una imagen con Vision, y si macOS lo devuelve al cabo de un rato.
#[test]
#[ignore = "mide, no comprueba"]
fn memoria_de_mirar_una_imagen() {
    const LADO: usize = 512;
    let puntos = |semilla: usize| -> Vec<u8> {
        (0..LADO * LADO)
            .flat_map(|i| {
                let (x, y) = (i % LADO, i / LADO);
                let dentro = (x.abs_diff(256).pow(2) + y.abs_diff(256).pow(2)) < 150 * 150;
                let v = if dentro {
                    220
                } else {
                    (x + y * semilla) as u8 / 4
                };
                [v, v / 2 + 40, 255 - v, 255]
            })
            .collect()
    };
    let di = |que: &str| println!("CONSUMO: {que}: {:.0} MB", Uso::ahora().memoria);
    di("antes de mirar nada");
    for vez in 1..=5 {
        let _ = undaload_estampas::mirar(LADO, LADO, &puntos(vez));
        if vez == 1 {
            di("tras la primera carátula");
        }
    }
    di("tras cinco");
    for vez in 1..=5 {
        let _ = undaload_estampas::que_se_ve(LADO, LADO, &puntos(vez));
    }
    di("y tras cinco fotos");
    std::thread::sleep(Duration::from_secs(40));
    di("40 segundos después");
}

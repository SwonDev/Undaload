//! Continuar viendo, en vivo: con un archivo de cada motor se ve un rato, se cierra la app, se vuelve a
//! abrir y la tarjeta lleva al mismo segundo, con su fotograma y como se veía.
//!
//! Va sin el armazón de pruebas, porque el proceso que decodifica es este mismo programa:
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test en_vivo_continuar -- --ignored
//! ```

use undaload_encierro as _;

mod comun;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use comun::{Datos, MKV};
use rune::App;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use undaload_engines::compartir::{OpcionesCompartir, hash_ed2k};
use undaload_engines::componentes::{Componente, EstadoComponente, GestorComponentes};
use undaload_engines::store::Descarga;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_ui::continuar::{self, Como, Que};
use undaload_ui::reproduccion::{self, Fase, previa};
use undaload_ui::runtime::{self, Entorno};
use undaload_ui::state::State;

type Ventana = HeadlessStepper<State>;

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("en vivo: instala mpv y baja un tráiler de Blender; pide --ignored");
        return;
    }
    let datos = Datos::preparar();
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    asincrono
        .block_on(
            GestorComponentes::nuevo(&datos.0)
                .solo_en_carpeta(true)
                .reparar(Componente::Reproductor, &|_, _| {}),
        )
        .expect("instala mpv");
    for motor in [
        EngineKind::Rqbit,
        EngineKind::Amule,
        EngineKind::Directa,
        EngineKind::Video,
    ] {
        se_sigue_donde_se_dejo(&datos, &asincrono, motor);
        println!("test se_sigue_donde_se_dejo con {motor:?} ... ok");
    }
}

fn limpiar(datos: &Path) {
    for carpeta in ["bajadas", "sesion", "caratulas", "conversaciones"] {
        let _ = std::fs::remove_dir_all(datos.join(carpeta));
    }
    for archivo in [
        "undaload.db",
        "undaload.db-wal",
        "undaload.db-shm",
        "ajustes.json",
        "ajustes.anterior.json",
    ] {
        let _ = std::fs::remove_file(datos.join(archivo));
    }
}

/// Abre la app sobre lo que haya en el disco, como si se acabara de arrancar.
fn arrancar(datos: &Path) -> Ventana {
    let entorno = Entorno::en(datos, &datos.join("bajadas")).expect("entorno");
    let mut app = App::new(undaload_ui::app_spec_aislada())
        .on_key_capture(reproduccion::tecla)
        .headless_stepper(HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            scale: 2.0,
            dark: true,
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.preferencias.volumen = 0.0;
        // Aquí se prueba el fotograma, no la red.
        s.preferencias.caratulas = false;
        // Sin ajustes y con descargas, la siguiente vez no saldría nada hasta elegir por qué red.
        s.entorno.guardar_ya(&s.preferencias).expect("ajustes");
        s.componentes
            .insert(Componente::Reproductor, EstadoComponente::Listo);
        continuar::empezar_en_vivo(s);
    });
    app
}

fn vuelta(app: &mut Ventana) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(15));
}

fn hasta(app: &mut Ventana, segundos: u64, nombre: &str, que: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while !que(app.state()) {
        if let Some(Fase::Fallo(motivo)) = app.state().viendo.as_ref().map(|v| &v.fase) {
            panic!("esperando «{nombre}»: {motivo}");
        }
        assert!(
            Instant::now() < limite,
            "no llega «{nombre}»: {:?} en {:?} {:?}",
            app.state().continuar.tarjetas,
            app.state().pantalla,
            app.state().viendo.as_ref().map(|v| (&v.fase, v.ahora()))
        );
        vuelta(app);
    }
}

/// Pregunta a los motores como lo hace la tarea de fondo.
fn listar(app: &mut Ventana, asincrono: &tokio::runtime::Runtime) {
    let motores = app.state().entorno.motores();
    let panorama = asincrono.block_on(motores.panorama()).expect("panorama");
    let registro = motores.store().listar().expect("registro");
    let (clases, dentro, trae) =
        continuar::que_traen(&motores, &registro, &mut continuar::Mirados::default());
    app.update(move |s, _| {
        runtime::aplicar(s, runtime::Evento::Motores(Ok((panorama, registro))));
        runtime::aplicar(s, runtime::Evento::ParaVer(clases, dentro, trae));
    });
}

/// Deja un vídeo terminado, como lo dejaría ese motor.
fn poner(app: &Ventana, asincrono: &tokio::runtime::Runtime, datos: &Datos, motor: EngineKind) {
    let motores = app.state().entorno.motores();
    let ruta: PathBuf = datos.0.join("bajadas/Sintel (2010) 720p.mkv");
    std::fs::copy(datos.0.join(MKV), &ruta).expect("copia");
    if motor == EngineKind::Rqbit {
        asincrono
            .block_on(motores.compartir(
                &ruta,
                OpcionesCompartir {
                    trackers: Vec::new(),
                    en_ed2k: false,
                    ..Default::default()
                },
            ))
            .expect("un torrent de verdad");
        return;
    }
    // De eD2k solo se abre lo que tiene la huella que se pidió.
    let infohash = if motor == EngineKind::Amule {
        hash_ed2k(&ruta).expect("huella")
    } else {
        "0123456789abcdef0123456789abcdef".to_owned()
    };
    motores
        .store()
        .alta(&Descarga {
            infohash,
            nombre: "Sintel (2010) 720p.mkv".into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(ruta.display().to_string()),
        })
        .expect("registra");
}

/// Señala la barra de verdad: sale el fotograma y lo que se ve no se para.
fn la_vista_previa_sale(app: &mut Ventana, ritmo: f64) {
    let ahora = |app: &Ventana| app.state().viendo.as_ref().expect("abierto").ahora();
    let (antes, desde) = (ahora(app), Instant::now());
    app.update(|s, tx| previa::senalar(s, Some(20.0), 100.0, tx));
    hasta(app, 15, "la vista previa", |s| {
        s.viendo
            .as_ref()
            .is_some_and(|v| v.previa.imagen().is_some())
    });
    println!("la vista previa sale a los {:?}", desde.elapsed());
    while desde.elapsed() < Duration::from_secs(2) {
        vuelta(app);
    }
    let (visto, pasado) = (ahora(app) - antes, desde.elapsed().as_secs_f64() * ritmo);
    assert!(visto > pasado * 0.8, "se ha parado: {visto} de {pasado}");
    app.update(|s, tx| previa::senalar(s, None, 0.0, tx));
    vuelta(app);
    let v = app.state().viendo.as_ref().expect("abierto");
    assert!(v.previa.imagen().is_none(), "se va con el puntero");
}

fn se_sigue_donde_se_dejo(datos: &Datos, asincrono: &tokio::runtime::Runtime, motor: EngineKind) {
    limpiar(&datos.0);
    let mut app = arrancar(&datos.0);
    poner(&app, asincrono, datos, motor);
    // Mirar la huella de uno de eD2k lleva un momento.
    let sin_ruta =
        |s: &State| motor != EngineKind::Rqbit && s.filas().iter().all(|f| f.ruta.is_none());
    for _ in 0..50 {
        listar(&mut app, asincrono);
        vuelta(&mut app);
        if !sin_ruta(app.state()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(app.state().continuar.tarjetas.is_empty(), "nada visto aún");

    // Se ve un rato, deprisa, y se cierra.
    let id = app.state().filas()[0].id.clone();
    app.update(move |s, _| reproduccion::ver_descarga(s, &id, false));
    let viendo = |s: &State, desde: f64| s.viendo.as_ref().is_some_and(|v| v.ahora() > desde);
    hasta(&mut app, 30, "que empiece", |s| viendo(s, 0.5));
    la_vista_previa_sale(&mut app, 1.0);
    app.update(|s, _| {
        reproduccion::poner_velocidad(s, 1.5);
        // Lejos de los fundidos en negro del tráiler: de esos no se guarda fotograma.
        reproduccion::ir_a(s, 36.0, true);
    });
    hasta(&mut app, 20, "que llegue", |s| viendo(s, 36.5));
    let dejado = app.state().viendo.as_ref().expect("abierto").ahora();
    app.update(|s, tx| {
        if motor == EngineKind::Video {
            // Uno se cierra con la app, sin dejar antes de verlo.
            reproduccion::al_salir(s, tx);
        } else {
            reproduccion::cerrar(s);
        }
    });
    hasta(&mut app, 10, "la tarjeta", |s| {
        s.viendo.is_some() || !s.continuar.tarjetas.is_empty()
    });
    std::thread::sleep(Duration::from_millis(500));
    app.update(|s, _| {
        let vieja = std::mem::take(s);
        vieja.entorno.cierre()();
    });
    drop(app);
    let imagenes = std::fs::read_dir(datos.0.join("caratulas"))
        .expect("carpeta")
        .count();
    assert_eq!(imagenes, 1, "su fotograma");

    // Otra vez, desde lo que hay en el disco.
    let mut app = arrancar(&datos.0);
    let lista = |s: &State| {
        let suya = s.continuar.tarjetas.first();
        suya.is_some_and(|t| t.como == Como::Lista && s.caratulas.de(&t.imagen).is_some())
    };
    // Un torrent se comprueba al arrancar: la tarea de fondo pregunta varias veces, y aquí también.
    let limite = Instant::now() + Duration::from_secs(30);
    while !lista(app.state()) && Instant::now() < limite {
        listar(&mut app, asincrono);
        (0..20).for_each(|_| vuelta(&mut app));
    }
    hasta(&mut app, 1, "la tarjeta tras reabrir", lista);
    let t = app.state().continuar.tarjetas[0].clone();
    assert_eq!(t.titulo, "Sintel (2010)");
    let Que::AMedias { segundo, duracion } = t.que else {
        panic!("{t:?}");
    };
    assert!(
        (segundo - dejado).abs() < 2.0,
        "{segundo} y se dejó en {dejado}"
    );
    assert!(duracion.is_some_and(|d| (50.0..56.0).contains(&d)));
    let captura = app.read_rgba_buffer().expect("se lee");
    let nombre = format!(
        "continuar-{motor:?}-{}x{}.rgba",
        captura.width, captura.height
    );
    std::fs::write(datos.0.join(nombre), &captura.bytes).expect("se guarda");

    app.update(move |s, _| continuar::abrir(s, &t.obra));
    hasta(&mut app, 30, "que se abra ahí", |s| {
        s.viendo.as_ref().is_some_and(|v| v.fase == Fase::Abierto)
    });
    let v = app.state().viendo.as_ref().expect("abierto");
    assert!(
        (v.ahora() - dejado).abs() < 2.0,
        "{} y era {dejado}",
        v.ahora()
    );
    assert!(v.ofrece.is_none() && !v.pausa, "sigue sin preguntar");
    assert!((reproduccion::velocidad(app.state()) - 1.5).abs() < 0.01);
    la_vista_previa_sale(&mut app, 1.5);
    app.update(|s, _| reproduccion::cerrar(s));

    // Se borra desde fuera: la tarjeta lo dice.
    std::fs::remove_file(datos.0.join("bajadas/Sintel (2010) 720p.mkv")).expect("borrar");
    hasta(&mut app, 20, "que diga que no está", |s| {
        s.continuar
            .tarjetas
            .first()
            .is_some_and(|t| matches!(t.como, Como::Falta(_)))
    });
    app.update(|s, _| {
        let vieja = std::mem::take(s);
        vieja.entorno.cierre()();
    });
}

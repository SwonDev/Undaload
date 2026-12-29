//! La app de verdad, sin ventana, con la página del móvil encendida: para entrar con un navegador y probarla a
//! mano o con un guion. Solo se ve en este Mac, y sus datos son de usar y tirar.
//!
//! ```sh
//! cargo test -p undaload --test en_vivo_casa -- --sirve <carpeta con lo que habrá en la Biblioteca>
//! ```
//!
//! Escribe cómo se entra. En la carpeta deja `codigo` para pedir otro código, `llevar` para invitar a llevarse
//! `llevar.txt`, `dejar` para invitar a dejar algo, `si` para aceptar lo que manda otro aparato y `fin` para acabar.

use undaload_encierro as _;

use std::path::Path;
use std::time::{Duration, Instant};

use rune::App;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use undaload_ui::casa::{self, Cuadro, Respuesta};
use undaload_ui::runtime::{self, Entorno};
use undaload_ui::state::{Dialogo, State};

type Ventana = HeadlessStepper<State>;

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    let argumentos: Vec<String> = std::env::args().collect();
    match (argumentos.get(1).map(String::as_str), argumentos.get(2)) {
        (Some("--sirve"), Some(base)) => servir(Path::new(base)),
        _ => println!("en vivo: se maneja desde un navegador; pide --sirve <carpeta>"),
    }
}

fn vuelta(app: &mut Ventana) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(25));
}

fn hasta(app: &mut Ventana, que: &str, vale: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(30);
    while !vale(app.state()) {
        assert!(
            Instant::now() < limite,
            "no llega «{que}»: {:?} {:?}",
            app.state().dialogo,
            app.state().casa.web
        );
        vuelta(app);
    }
}

fn servir(base: &Path) {
    let base = base.canonicalize().expect("la carpeta");
    let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas"))
        .expect("entorno")
        .con_llavero_en_memoria();
    let mut app = App::new(undaload_ui::app_spec_aislada())
        .headless_stepper(HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            scale: 1.0,
            dark: true,
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.entorno.guardar_ya(&s.preferencias).expect("ajustes");
        runtime::conectar(s, std::sync::Arc::new(|| ()));
        undaload_ui::biblioteca::obrero::empezar(s);
        runtime::vigilar(&s.entorno, s.asistente.clone());
        s.casa.recuerdo.nombre = "Mac Studio".to_owned();
        casa::encender(s, true);
        casa::encender_movil(s, true);
    });
    hasta(&mut app, "el código", |s| {
        matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Movil(_))))
    });
    contar(&app);
    let orden = |que: &str| std::fs::remove_file(base.join(que)).is_ok();
    while !orden("fin") {
        vuelta(&mut app);
        if orden("codigo") {
            app.update(|s, _| casa::emparejar_movil(s));
            contar(&app);
        }
        let suyo = base.join("llevar.txt");
        for (que, rutas) in [("llevar", vec![suyo]), ("dejar", Vec::new())] {
            if orden(que) {
                app.update(move |s, _| casa::invitar(s, rutas));
                contar(&app);
            }
        }
        // Alguien pide mandar algo: que sí.
        if orden("si") {
            app.update(|s, _| {
                if let Some(id) = s.casa.gente.peticiones.first().map(|p| p.id) {
                    casa::responder(s, id, Respuesta::Si);
                }
            });
        }
        // Lo que se manda desde el móvil se ve aquí.
        if orden("foto") {
            println!("{:?}", app.state().casa.gente.traslados);
            println!("{:?}", app.state().verificaciones);
        }
    }
}

fn contar(app: &Ventana) {
    match &app.state().dialogo {
        Some(Dialogo::Casa(Cuadro::Movil(e))) => {
            println!(
                "ENTRAR {} {}",
                e.url,
                e.cifras.as_deref().unwrap_or_default()
            );
        }
        Some(Dialogo::Casa(Cuadro::Invitado { enlace, .. })) => println!("INVITADO {}", enlace.url),
        otro => println!("no hay código: {otro:?}"),
    }
}

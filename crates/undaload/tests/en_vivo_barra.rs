//! Lo que gasta el icono de la barra de menús, con el icono de verdad y sin ventana, motores ni red. Se ve en
//! la barra de este Mac mientras dura, cerca de un minuto; por eso hay que pedirlo:
//!
//! ```sh
//! cargo test --release -p undaload --test en_vivo_barra -- --ignored
//! ```
//!
//! Con `--ventana` abre además la ventana, sin traerla delante, la cierra, enseña el panel y la vuelve a abrir.
//! `--compositor` mide lo que le cuesta a WindowServer, que es quien mueve el icono.
//! `--panel` enseña solo el panel. Dicen en qué punto están para que se mida desde fuera (`footprint`, `lsappinfo`): duran menos de un minuto.

use undaload_encierro as _;

use std::io::Write as _;
use std::time::{Duration, Instant};

use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_ui::state::State;

/// Lo que se mide cada estado, y lo que se deja antes para que se asiente.
const MEDIDA: Duration = Duration::from_secs(12);
const ASIENTO: Duration = Duration::from_secs(3);
/// En tanto por ciento de un núcleo.
const TOPE: f64 = 0.5;

/// Segundos de procesador que lleva gastados este proceso.
fn procesador() -> f64 {
    procesador_de(&std::process::id().to_string())
}

fn procesador_de(proceso: &str) -> f64 {
    let salida = std::process::Command::new("/bin/ps")
        .args(["-o", "time=", "-p", proceso])
        .output()
        .expect("ps");
    // «1:02.34»
    String::from_utf8_lossy(&salida.stdout)
        .trim()
        .split(':')
        .fold(0.0, |suma, parte| {
            suma * 60.0 + parte.parse::<f64>().expect("tiempo")
        })
}

fn una(estado: EstadoDescarga) -> Vec<Transferencia> {
    vec![Transferencia {
        infohash: "a1".into(),
        nombre: "Sintel".into(),
        progreso: if estado == EstadoDescarga::Completada {
            100.0
        } else {
            47.0
        },
        estado,
        tamano: Some(1 << 30),
        motor: EngineKind::Rqbit,
        velocidad: (estado == EstadoDescarga::Descargando).then_some(4 << 20),
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }]
}

/// Con `UNDALOAD_RETRATO=/carpeta`, dos fotos seguidas del sitio del icono y de nada más, para ver que se mueve.
fn retratar(asa: &rune::AppHandle<State>, nombre: &str) {
    let Some(carpeta) = std::env::var_os("UNDALOAD_RETRATO") else {
        return;
    };
    let (dice, oye) = std::sync::mpsc::channel();
    asa.update(move |_, _| {
        let _ = dice.send(undaload_ui::bandeja::donde_en_vivo());
    });
    let Some([x, y, w, h]) = oye.recv().expect("contesta") else {
        return;
    };
    for i in 0..2 {
        let foto = std::path::Path::new(&carpeta).join(format!("{nombre}-{i}.png"));
        let _ = std::process::Command::new("/usr/sbin/screencapture")
            .args(["-x", "-R", &format!("{x},{y},{w},{h}")])
            .arg(foto)
            .status();
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn decir(que: &str) {
    println!("AHORA {que}");
    let _ = std::io::stdout().flush();
}

fn con_ventana() {
    let app = undaload_ui::app_aislada_con_ventana()
        .open_inactive()
        .on_ready(|_| decir("pintada"));
    let asa = app.handle();
    undaload_ui::sistema::recordar_asa(asa.clone());
    std::thread::spawn(move || {
        asa.update(|s: &mut State, tx| {
            let escena = undaload_ui::escenas::ESCENAS
                .iter()
                .find(|(n, _)| *n == "descargas");
            (escena.expect("escena").1)(s);
            tx.request_poll();
        });
        let espera = |segundos| std::thread::sleep(Duration::from_secs_f64(segundos));
        // Al cerrarla se destruye: tiene que volver donde estaba.
        let sitio = |cuando: &str| {
            let (dice, oye) = std::sync::mpsc::channel();
            asa.update(move |_, _| {
                let _ = dice.send(undaload_ui::sistema::marcos_de_la_ventana());
            });
            let marco = oye.recv().expect("contesta").map(|(suyo, _)| suyo);
            decir(&format!("sitio {cuando} {marco:?}"));
        };
        let retrato = |que: &str| {
            let (dice, oye) = std::sync::mpsc::channel();
            asa.update(move |s, _| {
                let _ = dice.send(undaload_ui::bandeja::panel_en_vivo(s));
            });
            match oye.recv().expect("contesta") {
                Some([x, y, w, h]) => decir(&format!("retrato {que} {x},{y},{w},{h}")),
                None => decir(&format!("sin {que}")),
            }
        };
        espera(6.0);
        decir("abierta");
        sitio("antes");
        espera(1.5);
        asa.close();
        espera(2.5);
        retrato("senal");
        espera(27.5);
        decir("cerrada");
        espera(1.0);
        asa.update(undaload_ui::bandeja::abrir_en_vivo);
        espera(2.0);
        retrato("panel");
        decir("con el panel");
        espera(1.0);
        asa.update(|s: &mut State, _| s.bandeja.cerrar_panel());
        espera(4.0);
        decir("con el panel cerrado");
        espera(1.0);
        decir("se vuelve a abrir");
        asa.show();
        espera(3.0);
        decir("abierta otra vez");
        sitio("despues");
        espera(1.0);
        std::process::exit(0);
    });
    app.run();
}

/// Lo que le cuesta el icono a WindowServer, que es quien lo mueve: se alterna quieto y en movimiento, porque
/// también pinta lo de las demás apps.
fn con_compositor() {
    let app = undaload_ui::app_aislada()
        .windowless()
        .keep_running()
        .accessory();
    let asa = app.handle();
    undaload_ui::sistema::recordar_asa(asa.clone());
    undaload_ui::bandeja::arranque::al_arrancar(true);
    let salida = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", "WindowServer"])
        .output()
        .expect("pgrep");
    let suyo = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    std::thread::spawn(move || {
        asa.update(|s: &mut State, tx| {
            s.preferencias.barra_explicada = true;
            tx.request_poll();
        });
        std::thread::sleep(ASIENTO);
        let mut sumas = [0.0; 2];
        const VUELTAS: usize = 6;
        for _ in 0..VUELTAS {
            for (cual, suma) in sumas.iter_mut().enumerate() {
                asa.update(move |s: &mut State, tx| {
                    // Parada y bajando enseñan lo mismo: solo cambia que se mueva.
                    s.transferencias = una(if cual == 0 {
                        EstadoDescarga::Pausada
                    } else {
                        EstadoDescarga::Descargando
                    });
                    tx.request_poll();
                });
                std::thread::sleep(Duration::from_millis(700));
                let (antes, desde) = (procesador_de(&suyo), Instant::now());
                std::thread::sleep(Duration::from_millis(3_600));
                let gasto = (procesador_de(&suyo) - antes) / desde.elapsed().as_secs_f64() * 100.0;
                *suma += gasto / VUELTAS as f64;
                print!("{gasto:.1} ");
            }
        }
        println!();
        let [quieto, moviendose] = sumas;
        println!("WindowServer: quieto {quieto:.2} %, moviéndose {moviendose:.2} %");
        std::process::exit(0);
    });
    app.run();
}

/// El panel solo, hasta que su agua descansa.
fn con_panel() {
    let app = undaload_ui::app_aislada_con_ventana()
        .windowless()
        .accessory();
    let asa = app.handle();
    undaload_ui::sistema::recordar_asa(asa.clone());
    undaload_ui::bandeja::arranque::al_arrancar(true);
    std::thread::spawn(move || {
        asa.update(|s: &mut State, tx| {
            s.preferencias.barra_explicada = true;
            let escena = undaload_ui::escenas::ESCENAS
                .iter()
                .find(|(n, _)| *n == "descargas");
            (escena.expect("escena").1)(s);
            tx.request_poll();
        });
        let espera = |segundos| std::thread::sleep(Duration::from_secs(segundos));
        // Si la persona pulsa en otro sitio, el panel se va, y lo que se mida después no vale.
        let abierto = || {
            let (dice, oye) = std::sync::mpsc::channel();
            asa.update(move |s, _| {
                let _ = dice.send(undaload_ui::bandeja::panel_en_vivo(s).is_some());
            });
            oye.recv().expect("contesta")
        };
        espera(4);
        decir("sin ventana");
        espera(1);
        asa.update(undaload_ui::bandeja::abrir_en_vivo);
        espera(4);
        decir(&format!("con el panel, abierto: {}", abierto()));
        espera(26);
        decir(&format!("con el agua quieta, abierto: {}", abierto()));
        espera(6);
        decir(&format!("seis segundos después, abierto: {}", abierto()));
        asa.update(|_, _| undaload_ui::bandeja::cambiar_de_app_en_vivo());
        espera(2);
        decir(&format!("al pasar a otra app, abierto: {}", abierto()));
        std::process::exit(0);
    });
    app.run();
}

fn main() {
    let pide = |que: &str| std::env::args().any(|a| a == que);
    if pide("--ventana") {
        return con_ventana();
    }
    if pide("--compositor") {
        return con_compositor();
    }
    if pide("--panel") {
        return con_panel();
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("pone un icono en la barra de menús: pide --ignored");
        return;
    }
    let app = undaload_ui::app_aislada()
        .windowless()
        .keep_running()
        .accessory();
    let asa = app.handle();
    undaload_ui::sistema::recordar_asa(asa.clone());
    undaload_ui::bandeja::arranque::al_arrancar(true);
    std::thread::spawn(move || {
        asa.update(|s: &mut State, tx| {
            s.preferencias.barra_explicada = true;
            tx.request_poll();
        });
        std::thread::sleep(ASIENTO);
        let mut gastos = Vec::new();
        for (nombre, filas, cambia) in [
            ("en calma", Vec::new(), false),
            ("bajando", una(EstadoDescarga::Descargando), false),
            // Como de verdad: cada segundo, otra velocidad.
            ("bajando con cifras", una(EstadoDescarga::Descargando), true),
            ("compartiendo", una(EstadoDescarga::Completada), false),
        ] {
            asa.update(move |s: &mut State, tx| {
                s.transferencias = filas;
                tx.request_poll();
            });
            std::thread::sleep(ASIENTO);
            retratar(&asa, nombre);
            let (antes, desde) = (procesador(), Instant::now());
            for i in 0..MEDIDA.as_secs() {
                if cambia {
                    asa.update(move |s: &mut State, tx| {
                        s.transferencias[0].velocidad = Some((3 << 20) + i * 370_000);
                        tx.request_poll();
                    });
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            let gasto = (procesador() - antes) / desde.elapsed().as_secs_f64() * 100.0;
            println!("{nombre}: {gasto:.2} % de un núcleo");
            gastos.push(gasto);
        }
        let (dice, oye) = std::sync::mpsc::channel();
        asa.update(move |_, _| {
            let _ = dice.send(undaload_ui::bandeja::en_vivo());
        });
        let (se_ve, se_mueve) = oye.recv().expect("contesta");
        println!("el icono se ve: {se_ve}; se mueve: {se_mueve}");
        let bien = se_ve && se_mueve && gastos.iter().all(|g| *g < TOPE);
        println!(
            "test el_icono_casi_no_gasta ... {}",
            if bien { "ok" } else { "MAL" }
        );
        std::process::exit(i32::from(!bien));
    });
    app.run();
}

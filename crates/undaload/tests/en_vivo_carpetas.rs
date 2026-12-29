//! Una carpeta de una copia de la app a otra, por la red Tor de verdad: dos procesos en este Mac, con datos
//! aparte y archivos inventados. La que recibe se mata a la mitad y se vuelve a abrir.
//!
//! ```sh
//! UNDALOAD_CON_TOR=1 cargo test --release -p undaload --test en_vivo_carpetas -- --ignored
//! ```

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use rune::App;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use undaload_engines::store::carpetas::{Con, id_de_descarga};
use undaload_ui::carpetas::taller::{Llegada, Marcha};
use undaload_ui::carpetas::{self, Cuadro};
use undaload_ui::runtime::Entorno;
use undaload_ui::state::{Dialogo, State};

type Ventana = HeadlessStepper<State>;

const GRANDE: usize = 24 << 20;
const PEQUENOS: usize = 300;

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    let argumentos: Vec<String> = std::env::args().collect();
    match (argumentos.get(1).map(String::as_str), argumentos.get(2)) {
        (Some("--da"), Some(base)) => return dar(Path::new(base)),
        (Some("--recibe"), Some(base)) => return recibir(Path::new(base)),
        _ => {}
    }
    if !argumentos
        .iter()
        .any(|a| a == "--ignored" || a == "--include-ignored")
    {
        println!("en vivo: pasa una carpeta por la red Tor; pide --ignored");
        return;
    }
    let base = std::env::temp_dir().join(format!("undaload-dos-copias-{}", std::process::id()));
    let _limpiar = Limpiar(base.clone());
    preparar(&base);
    let (_da, antes) = (Copia::nueva("--da", &base), Instant::now());
    esperar(&base.join("enlace.txt"), 60);
    esperar(&base.join("se-llega"), 300);
    println!(
        "[da] se puede entrar a los {:.1} s",
        antes.elapsed().as_secs_f32()
    );

    let (primera, antes) = (Copia::nueva("--recibe", &base), Instant::now());
    esperar(&base.join("un-tercio"), 420);
    // Un corte de los de verdad: sin avisar.
    drop(primera);
    println!(
        "[recibe] matada a los {:.1} s",
        antes.elapsed().as_secs_f32()
    );
    let otra_vez = Instant::now();
    let _segunda = Copia::nueva("--recibe", &base);
    esperar(&base.join("entera"), 420);
    println!(
        "[recibe] abierta otra vez, acaba a los {:.1} s",
        otra_vez.elapsed().as_secs_f32()
    );
    comparar(&base);

    std::fs::write(base.join("retira"), b"").expect("orden");
    esperar(&base.join("ya-no-vale"), 240);
    println!("[recibe] retirada: ya no entra");
    std::fs::write(base.join("manda"), b"").expect("orden");
    esperar(&base.join("entregada"), 420);
    let (suyo, llegado) = (
        base.join("recado.bin"),
        base.join("recibe/bajadas/recado/recado.bin"),
    );
    assert!(std::fs::read(suyo).expect("suyo") == std::fs::read(llegado).expect("llegado"));
    println!("[da] el archivo suelto consta entregado, y su enlace ya no vale");
    std::fs::write(base.join("quita"), b"").expect("orden");
    esperar(&base.join("quitada"), 60);
    println!("test una_carpeta_de_una_copia_a_otra ... ok");
}

struct Limpiar(PathBuf);

impl Drop for Limpiar {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Otro proceso, que no sobrevive a este.
struct Copia(Child);

impl Copia {
    fn nueva(papel: &str, base: &Path) -> Self {
        let yo = std::env::current_exe().expect("este programa");
        Self(
            Command::new(yo)
                .args([papel.as_ref(), base.as_os_str()])
                .env("UNDALOAD_CON_TOR", "1")
                .spawn()
                .expect("otra copia"),
        )
    }
}

impl Drop for Copia {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn esperar(senal: &Path, segundos: u64) {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while !senal.exists() {
        assert!(Instant::now() < limite, "no llega {}", senal.display());
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn azar(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_u32 ^ n as u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn preparar(base: &Path) {
    let suya = base.join("Viaje");
    std::fs::create_dir_all(suya.join("notas")).expect("carpeta");
    std::fs::write(suya.join("grande.bin"), azar(GRANDE)).expect("grande");
    for n in 0..PEQUENOS {
        std::fs::write(suya.join(format!("notas/{n}.txt")), azar(200 + n * 11)).expect("pequeño");
    }
    std::fs::write(base.join("recado.bin"), azar(3 << 20)).expect("recado");
    std::fs::write(suya.join(".env"), "CLAVE=1").expect("oculto");
    std::fs::write(suya.join("id_rsa"), "clave").expect("clave");
    std::os::unix::fs::symlink("/etc/hosts", suya.join("atajo")).expect("enlace");
}

fn comparar(base: &Path) {
    let (suya, llegada) = (base.join("Viaje"), base.join("recibe/bajadas/Viaje"));
    let iguales = |r: &str| {
        let (a, b) = (std::fs::read(suya.join(r)), std::fs::read(llegada.join(r)));
        assert!(a.expect("original") == b.expect("copia"), "{r} no es igual");
    };
    iguales("grande.bin");
    for n in 0..PEQUENOS {
        iguales(&format!("notas/{n}.txt"));
    }
    for no in [".env", "id_rsa", "atajo", "_env"] {
        assert!(
            llegada.join(no).symlink_metadata().is_err(),
            "ha salido {no}"
        );
    }
    println!(
        "[recibe] {} archivos iguales, y nada de lo que no sale",
        PEQUENOS + 1
    );
}

fn abrir(datos: &Path) -> Ventana {
    let entorno = Entorno::en(datos, &datos.join("bajadas"))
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
        carpetas::empezar(s);
    });
    app
}

fn vuelta(app: &mut Ventana) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(30));
}

fn hasta(app: &mut Ventana, segundos: u64, que: &str, vale: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while !vale(app.state()) {
        assert!(
            Instant::now() < limite,
            "no llega «{que}»: {:?} {:?}",
            app.state().dialogo,
            app.state()
                .carpetas
                .foto
                .suyas
                .iter()
                .map(|c| &c.marcha)
                .collect::<Vec<_>>()
        );
        vuelta(app);
    }
}

fn dar(base: &Path) {
    let mut app = abrir(&base.join("da"));
    let suya = base.join("Viaje");
    app.update(move |s, _| carpetas::proponer(s, suya));
    hasta(&mut app, 30, "lo que saldrá", |s| {
        matches!(&s.dialogo, Some(Dialogo::Carpetas(Cuadro::Elegir { .. })))
    });
    let Some(Dialogo::Carpetas(Cuadro::Elegir {
        examen, elegido, ..
    })) = &app.state().dialogo
    else {
        unreachable!();
    };
    assert_eq!(elegido.con, Con::Invitados, "privado de fábrica");
    assert_eq!(examen.mirada.0.salen.len(), PEQUENOS + 1);
    app.update(|s, _| carpetas::compartir(s));
    hasta(&mut app, 30, "la invitación", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Carpetas(Cuadro::Invitacion { .. }))
        )
    });
    let Some(Dialogo::Carpetas(Cuadro::Invitacion {
        enlace,
        invitacion,
        carpeta,
        ..
    })) = app.state().dialogo.clone()
    else {
        unreachable!();
    };
    std::fs::write(base.join("enlace.nuevo"), enlace).expect("enlace");
    std::fs::rename(base.join("enlace.nuevo"), base.join("enlace.txt")).expect("enlace");
    app.update(|s, _| s.dialogo = None);
    hasta(&mut app, 300, "en marcha", |s| {
        s.carpetas
            .foto
            .suyas
            .iter()
            .any(|c| c.marcha == Marcha::EnMarcha)
    });
    std::fs::write(base.join("se-llega"), b"").expect("señal");
    while !base.join("retira").exists() {
        vuelta(&mut app);
    }
    hasta(&mut app, 20, "que conste lo que se ha llevado", |s| {
        s.carpetas.foto.suyas[0].invitaciones[0].0.enteros == PEQUENOS
            || s.carpetas.foto.suyas[0].invitaciones[0].0.enteros == PEQUENOS + 1
    });
    let i = &app.state().carpetas.foto.suyas[0].invitaciones[0].0;
    println!(
        "[da] consta: {} archivos, {:.1} MB",
        i.enteros,
        i.bytes as f64 / 1e6
    );
    app.update(move |s, _| {
        s.dialogo = Some(Dialogo::Carpetas(Cuadro::Retirar {
            carpeta,
            invitacion,
            nombre: String::new(),
        }));
        carpetas::retirar(s);
    });
    while !base.join("manda").exists() {
        vuelta(&mut app);
    }
    mandar_uno(&mut app, base);
    while !base.join("quita").exists() {
        vuelta(&mut app);
    }
    app.update(move |s, _| {
        s.dialogo = Some(Dialogo::Carpetas(Cuadro::Quitar {
            id: carpeta,
            nombre: String::new(),
        }));
        carpetas::quitar(s);
    });
    // Y el archivo suelto, que ya se entregó.
    let sueltos: Vec<i64> = {
        let suyas = &app.state().carpetas.foto.suyas;
        let sueltos = suyas.iter().filter(|c| c.ficha.solo.is_some());
        sueltos.map(|c| c.ficha.id).collect()
    };
    for id in sueltos {
        app.update(move |s, _| {
            s.dialogo = Some(Dialogo::Carpetas(Cuadro::Quitar {
                id,
                nombre: String::new(),
            }));
            carpetas::quitar(s);
        });
    }
    let servicios = base.join("da/carpetas/tor/estado/hss");
    let limite = Instant::now() + Duration::from_secs(30);
    while std::fs::read_dir(&servicios).is_ok_and(|d| d.count() > 0) {
        assert!(
            Instant::now() < limite,
            "queda algo del servicio en el disco"
        );
        vuelta(&mut app);
    }
    assert!(base.join("Viaje/grande.bin").exists());
    std::fs::write(base.join("quitada"), b"").expect("señal");
}

/// Un archivo para una persona: se lo lleva una vez y el enlace se acaba solo.
fn mandar_uno(app: &mut Ventana, base: &Path) {
    let recado = base.join("recado.bin");
    app.update(move |s, _| {
        carpetas::proponer_mandar(s, recado);
        carpetas::mandar(s);
    });
    hasta(app, 30, "el enlace del archivo", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Carpetas(Cuadro::Invitacion { .. }))
        )
    });
    let Some(Dialogo::Carpetas(Cuadro::Invitacion { enlace, .. })) = app.state().dialogo.clone()
    else {
        unreachable!();
    };
    std::fs::write(base.join("enlace2.nuevo"), enlace).expect("enlace");
    std::fs::rename(base.join("enlace2.nuevo"), base.join("enlace2.txt")).expect("enlace");
    app.update(|s, _| s.dialogo = None);
    hasta(app, 400, "que conste entregado", |s| {
        let suelto = s
            .carpetas
            .foto
            .suyas
            .iter()
            .find(|c| c.ficha.solo.is_some());
        suelto.is_some_and(|c| {
            let i = &c.invitaciones[0].0;
            i.entregada.is_some() && c.marcha == Marcha::SinInvitados
        })
    });
    std::fs::write(base.join("entregada"), b"").expect("señal");
}

fn recibir(base: &Path) {
    let mut app = abrir(&base.join("recibe"));
    let enlace = std::fs::read_to_string(base.join("enlace.txt")).expect("enlace");
    let antes = Instant::now();
    app.update(move |s, _| {
        carpetas::abrir_invitacion(s, &enlace);
        carpetas::entrar(s);
    });
    let de_otro = |s: &State| s.carpetas.foto.recibidas.first().cloned();
    hasta(&mut app, 300, "ver qué hay", |s| {
        de_otro(s).is_some_and(|c| matches!(c.llegada, Llegada::Lista))
    });
    let c = de_otro(app.state()).expect("una");
    println!(
        "[recibe] ve {} archivos a los {:.1} s",
        c.escaparate.expect("lo que hay").0.archivos.len(),
        antes.elapsed().as_secs_f32()
    );
    let (id, antes) = (c.ficha.id, Instant::now());
    app.update(move |s, _| carpetas::bajar(s, id));
    let mut llevaba = None;
    let limite = Instant::now() + Duration::from_secs(400);
    loop {
        vuelta(&mut app);
        assert!(
            Instant::now() < limite,
            "no acaba: {:?}",
            de_otro(app.state())
        );
        let Some(c) = de_otro(app.state()) else {
            continue;
        };
        if c.total > 0 && llevaba.is_none() {
            llevaba = Some(c.bytes);
            println!(
                "[recibe] empieza con {:.1} MB ya en el disco",
                c.bytes as f64 / 1e6
            );
        }
        if c.bytes > c.total / 3 && c.total > 0 && !base.join("un-tercio").exists() {
            // Lo escrito se asegura cada dos segundos.
            for _ in 0..80 {
                vuelta(&mut app);
            }
            std::fs::write(base.join("un-tercio"), b"").expect("señal");
        }
        if c.llegada == Llegada::Hecha(0) {
            let mb = (c.total - llevaba.unwrap_or(0)) as f64 / 1e6;
            let s = antes.elapsed().as_secs_f64();
            println!("[recibe] {mb:.1} MB en {s:.1} s: {:.2} MB/s", mb / s);
            break;
        }
    }
    let consta = app
        .state()
        .entorno
        .motores()
        .store()
        .obtener(&id_de_descarga(id));
    assert!(
        consta.expect("base").is_some_and(|d| d.terminada()),
        "sale entre lo descargado"
    );
    let marca = Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(base.join("recibe/bajadas/Viaje/grande.bin"))
        .output()
        .expect("xattr");
    assert!(marca.status.success(), "sin la marca de cuarentena");
    std::fs::write(base.join("entera"), b"").expect("señal");
    while !base.join("retira").exists() {
        vuelta(&mut app);
    }
    std::thread::sleep(Duration::from_secs(3));
    app.update(move |s, _| carpetas::volver_a_mirar(s, id));
    hasta(&mut app, 200, "que ya no valga", |s| {
        de_otro(s).is_some_and(|c| c.llegada == Llegada::YaNoVale)
    });
    std::fs::write(base.join("ya-no-vale"), b"").expect("señal");
    while !base.join("enlace2.txt").exists() {
        vuelta(&mut app);
    }
    let enlace = std::fs::read_to_string(base.join("enlace2.txt")).expect("enlace");
    app.update(move |s, _| {
        carpetas::abrir_invitacion(s, &enlace);
        carpetas::entrar(s);
    });
    let suelto = |s: &State| {
        let mut todas = s.carpetas.foto.recibidas.iter();
        todas.find(|c| c.ficha.id != id).cloned()
    };
    hasta(&mut app, 300, "ver el archivo", |s| {
        suelto(s).is_some_and(|c| matches!(c.llegada, Llegada::Lista))
    });
    let suyo = suelto(app.state()).expect("uno").ficha.id;
    app.update(move |s, _| carpetas::bajar(s, suyo));
    hasta(&mut app, 300, "tener el archivo", |s| {
        suelto(s).is_some_and(|c| c.llegada == Llegada::Hecha(0))
    });
    println!("[recibe] tiene el archivo suelto");
    loop {
        vuelta(&mut app);
    }
}

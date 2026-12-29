//! La web de una cuenta con el WebKit de verdad, sin enseñar ninguna ventana. Se lanza a sí misma, como hace la
//! app: por eso no lleva el arnés de siempre.

use undaload_encierro as _;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::Stdio;
use std::time::{Duration, Instant};

use undaload_cuenta::{Pedido, Respuesta};

fn main() {
    if let Some(codigo) = undaload_cuenta::atender() {
        std::process::exit(codigo);
    }
    // Con un filtro que no es de esta prueba, no hay nada que hacer.
    if std::env::args()
        .nth(1)
        .is_some_and(|a| !a.starts_with('-') && !"entra_en_una_web".contains(&a))
    {
        return;
    }
    entra_en_una_web();
    sin_nadie_al_otro_lado_se_cierra();
    println!("test entra_en_una_web ... ok");
}

/// Una web que entra redirigiendo y deja dos galletas; otra ruta no deja ninguna.
fn servir() -> String {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let direccion = escucha.local_addr().expect("dirección");
    std::thread::spawn(move || {
        for conexion in escucha.incoming().flatten() {
            let mut conexion = conexion;
            let mut primera = String::new();
            let _ = BufReader::new(&conexion).read_line(&mut primera);
            let respuesta = if primera.contains("/entrar") {
                "HTTP/1.1 302 Found\r\nLocation: /dentro\r\nSet-Cookie: sid=abc; Path=/; HttpOnly\r\nSet-Cookie: idioma=es; Path=/; Max-Age=3600\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            } else {
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhola\n"
            };
            let _ = conexion.write_all(respuesta.as_bytes());
        }
    });
    format!("http://{direccion}")
}

fn preguntar(url: String) -> Respuesta {
    let mut proceso = undaload_cuenta::orden()
        .expect("orden")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("arranca");
    let mut entrada = proceso.stdin.take().expect("entrada");
    let pedido = Pedido {
        url,
        a_ciegas: true,
    };
    writeln!(entrada, "{}", serde_json::to_string(&pedido).expect("json")).expect("pedir");
    let (dice, recibe) = std::sync::mpsc::channel();
    let mut salida = proceso.stdout.take().expect("salida");
    std::thread::spawn(move || {
        let mut todo = String::new();
        let _ = salida.read_to_string(&mut todo);
        let _ = dice.send(todo);
    });
    let dicho = recibe.recv_timeout(Duration::from_secs(40));
    let _ = proceso.kill();
    let _ = proceso.wait();
    serde_json::from_str(&dicho.expect("contesta")).expect("se entiende")
}

fn entra_en_una_web() {
    let web = servir();
    let Respuesta::Dentro(sesion) = preguntar(format!("{web}/entrar")) else {
        panic!("tenía que quedar una sesión");
    };
    assert_eq!(sesion.sitio, "127.0.0.1");
    let mut nombres: Vec<(&str, bool)> = sesion
        .galletas
        .iter()
        .map(|g| (g.nombre.as_str(), g.solo_http))
        .collect();
    nombres.sort_unstable();
    assert_eq!(nombres, [("idioma", false), ("sid", true)]);
    // Nada queda de una vez para otra.
    let otra = preguntar(format!("{web}/nada"));
    assert!(matches!(otra, Respuesta::SinSesion), "{otra:?}");
}

/// Si la app se cierra, la ventana no se queda abierta.
fn sin_nadie_al_otro_lado_se_cierra() {
    let mut proceso = undaload_cuenta::orden()
        .expect("orden")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("arranca");
    let mut entrada = proceso.stdin.take().expect("entrada");
    let pedido = r#"{"url":"http://127.0.0.1:9/","a_ciegas":true}"#;
    writeln!(entrada, "{pedido}").expect("pedir");
    drop(entrada);
    let hasta = Instant::now() + Duration::from_secs(20);
    while proceso.try_wait().expect("estado").is_none() {
        assert!(Instant::now() < hasta, "sigue abierta");
        std::thread::sleep(Duration::from_millis(50));
    }
}

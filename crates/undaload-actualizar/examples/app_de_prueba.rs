//! Una app sin ventana que solo sabe ponerse al día. Las pruebas hacen con ella varias versiones, algunas
//! rotas a propósito: su versión y su conducta las dice su paquete.

#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use undaload_actualizar::{
    Actualizador, Ajustes, Cerrojo, Datos, HttpRequest, HttpResponse, Libre, Origen, Reabrir,
    Sitio, Transport, TransportError, atender, ensayo_pedido, la_quieren_ver, leer_claves,
    no_esperar_mas, preparar, se_esta_poniendo,
};
use undaload_sistema::procesos::{acabar_con, descendientes};
use undaload_sistema::unico::{Toma, tomar};

fn main() {
    let datos = std::env::var_os("UNDALOAD_PRUEBA_DATOS").map(PathBuf::from);
    // Con qué órdenes se la lanza, para que se note si alguien lo hace por su cuenta.
    if let (Some(datos), Some(orden)) = (&datos, std::env::args().nth(1)) {
        let apuntes = std::fs::File::options()
            .create(true)
            .append(true)
            .open(datos.join("ordenes.txt"));
        let _ = apuntes.and_then(|mut f| writeln!(f, "{orden}"));
    }
    // Como si otro programa la parase nada más nacer.
    while datos
        .as_deref()
        .is_some_and(|d| d.join("no-atiendas").exists())
    {
        let _ = std::fs::write(datos.as_deref().expect("datos").join("parada"), "");
        std::thread::sleep(Duration::from_millis(2));
    }
    atender(datos.as_deref(), Reabrir::Directo);
    if std::env::args().nth(1).as_deref() == Some("--stage-warm") {
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--otra-cuenta") {
        // La tiene abierta otra persona, hasta que se quite el archivo.
        let datos = datos.expect("datos");
        while datos.join("otra-cuenta").exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        return;
    }
    let exe = std::env::current_exe()
        .and_then(|e| e.canonicalize())
        .expect("ejecutable");
    let contenido = exe.ancestors().nth(2).expect("paquete");
    let conducta = std::fs::read_to_string(contenido.join("Resources/conducta")).expect("conducta");
    let conducta = conducta.as_str();
    // Cada versión trae las claves en las que confía, como la de verdad.
    let claves = std::fs::read_to_string(contenido.join("Resources/claves"));
    if let Some(datos) = ensayo_pedido() {
        if conducta == "tarda-en-ensayar" {
            std::thread::sleep(Duration::from_secs(4));
        }
        let vale = conducta != "no-pasa-el-ensayo" && datos.join("undaload.db").exists();
        std::process::exit(i32::from(!vale));
    }
    if conducta == "no-empieza" {
        std::process::exit(1);
    }
    // macOS no la abre la primera vez: se ha traído delante a otra, que se estaba cerrando.
    if let Some(datos) = &datos
        && std::fs::remove_file(datos.join(format!("no-llega-{conducta}"))).is_ok()
    {
        return;
    }
    let claves = claves.unwrap_or_else(|_| entorno("CLAVE"));
    let casa = PathBuf::from(entorno("DATOS"));
    let version = version(contenido);
    let mut sitio = Sitio::de_este_proceso(
        &version,
        Datos {
            carpeta: casa.clone(),
            base: "undaload.db".to_owned(),
            con_estado: vec!["sesion".to_owned()],
        },
    );
    sitio.reabrir = Reabrir::Directo;
    // Las pruebas no pueden abrirla con otra cuenta del Mac: dicen que esta es otra.
    if let Some(cuenta) = std::env::var("UNDALOAD_PRUEBA_CUENTA")
        .ok()
        .and_then(|c| c.parse().ok())
    {
        sitio.cuenta = cuenta;
    }
    sitio.paciencia = Duration::from_secs(12);
    // La de verdad lo dice en una ventana, y al acabar da paso a la que haya puesta.
    let mira = casa.join("mira-si-se-pone");
    if mira.exists() && se_esta_poniendo(&sitio) {
        // Cuánto aguanta antes de dejar de esperar, si se le dice.
        let aguanta = std::fs::read_to_string(&mira).ok();
        let aguanta = aguanta
            .and_then(|a| a.parse().ok())
            .map_or(Duration::MAX, Duration::from_secs);
        let desde = std::time::Instant::now();
        la_quieren_ver(&sitio);
        apuntar(&casa, &format!("{version} ve que se está poniendo otra"));
        while se_esta_poniendo(&sitio) {
            if desde.elapsed() >= aguanta && no_esperar_mas(&sitio) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        apuntar(&casa, &format!("{version} da paso"));
        // Como `abrir_al_terminar`, sin pasar por macOS: la abre cuando este ya no está.
        let _ = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                r#"while /bin/kill -0 "$1" 2>/dev/null; do /bin/sleep 0.1; done; exec "$2""#,
                "sh",
            ])
            .arg(std::process::id().to_string())
            .arg(&exe)
            .spawn();
        return;
    }
    let cerrojo = match tomar(&casa, sitio.app.as_deref()).expect("carpeta de datos") {
        Toma::Mia(cerrojo) => cerrojo,
        // La de verdad la trae delante; aquí se apunta cuál sería.
        Toma::DeOtra(otra) => {
            return apuntar(&casa, &format!("{version} ve abierta {:?}", otra.app));
        }
    };
    // Con una base grande, copiar los datos antes de estrenarse lleva un buen rato.
    while casa.join("no-prepares").exists() {
        std::thread::sleep(Duration::from_millis(2));
    }
    let Some(comienzo) = preparar(&sitio, &cerrojo) else {
        return;
    };
    apuntar(
        &casa,
        &format!(
            "abre {version} vuelta={} novedades={} sin_ventana={}",
            comienzo.vuelta.map_or("no".to_owned(), |v| v.de),
            comienzo.novedades,
            comienzo.sin_ventana
        ),
    );
    if conducta == "muere-antes" {
        std::fs::write(casa.join("undaload.db"), "a medio cambiar").expect("base");
        std::process::exit(1);
    }
    // Entera o nada: la prueba puede estar leyéndola.
    let nueva = casa.join("undaload.nueva");
    std::fs::write(&nueva, format!("de la {version}"))
        .and_then(|()| std::fs::rename(&nueva, casa.join("undaload.db")))
        .expect("base");
    rune_core::handoff::signal_ready();
    // Entre que coge los datos y se encarga de las versiones, la de verdad abre la base y la ventana.
    while casa.join("no-empieces").exists() {
        std::thread::sleep(Duration::from_millis(2));
    }
    servir(sitio, &casa, conducta, &cerrojo, &claves);
    drop(cerrojo);
    // Ya no usa los datos, pero tarda en irse.
    while casa.join("no-acabes").exists() {
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn servir(sitio: Sitio, casa: &Path, conducta: &str, cerrojo: &Cerrojo, claves: &str) {
    let origen = Origen {
        manifiesto: format!("{}/undaload.json", entorno("SERVIDOR")),
        paquetes: format!("{}/paquetes/", entorno("SERVIDOR")),
        claves: leer_claves(claves).expect("clave"),
        aplicacion: "es.undaload.prueba-actualizar".to_owned(),
    };
    let base = casa.join("undaload.db");
    let (lleno, negado) = (casa.join("sin-sitio"), casa.join("no-cierres"));
    let (parada, copiando) = (casa.join("no-copies"), casa.join("copiando"));
    let reintento = std::env::var("UNDALOAD_PRUEBA_REINTENTO").ok();
    let (aviso, despertar) = channel();
    let mut a = Actualizador::empezar(
        sitio,
        Ajustes {
            origen: Some(origen),
            activo: true,
            al_abrir: Duration::from_millis(100),
            cada: Duration::from_secs(3600),
            reintento: Duration::from_secs(reintento.and_then(|r| r.parse().ok()).unwrap_or(3600)),
            datos_abiertos: true,
            copiar_datos: Arc::new(move |a| {
                if lleno.exists() {
                    // Lo que dice macOS cuando no cabe.
                    return Err(std::io::Error::from_raw_os_error(28));
                }
                // Con una base grande esto lleva segundos.
                while parada.exists() {
                    std::fs::write(&copiando, "")?;
                    std::thread::sleep(Duration::from_millis(2));
                }
                std::fs::copy(&base, a.join("undaload.db")).map(drop)
            }),
        },
        Arc::new(Local),
        Arc::new(move |responder| responder(!negado.exists())),
        Arc::new(move || {
            let _ = aviso.send(());
        }),
    );
    let desde = std::time::Instant::now();
    let mut sola = false;
    loop {
        let _ = despertar.recv_timeout(Duration::from_millis(50));
        if conducta == "muere-despues" && desde.elapsed() > Duration::from_secs(3) {
            std::process::exit(1);
        }
        let cuelga = match conducta {
            "se-cuelga" => true,
            // Ya ha dado alguna vuelta, y aún no se la ha visto.
            "se-cuelga-pronto" => desde.elapsed() > Duration::from_millis(700),
            // Se la ha visto, y aún no se ha dado por buena.
            "se-cuelga-tarde" => desde.elapsed() > Duration::from_secs(4),
            _ => false,
        };
        if cuelga {
            std::thread::sleep(Duration::from_secs(120));
            return;
        }
        // Si la prueba se corta a medias, nadie más la cierra.
        if !casa.exists() || desde.elapsed() > Duration::from_secs(300) {
            return;
        }
        let pedido = std::fs::read_to_string(casa.join("pedido")).unwrap_or_default();
        let _ = std::fs::remove_file(casa.join("pedido"));
        // Desde «nadie mira» lleva cerrada un buen rato.
        sola |= pedido == "nadie-mira";
        if a.atender(Libre {
            a_medias: casa.join("a-medias").exists(),
            // Como quien ha hecho una búsqueda y no la ha cerrado.
            a_la_vista: casa.join("a-la-vista").exists(),
            sin_tocar: Duration::from_secs(if sola { 3600 } else { 0 }),
            sin_ventana: sola,
        }) {
            apuntar(casa, &format!("estado {:?}", a.estado()));
        }
        match pedido.as_str() {
            "instalar" => a.instalar(false),
            "buscar" => a.buscar(),
            "buscar-e-instalar" => {
                a.buscar();
                a.instalar(false);
            }
            _ => {}
        }
        if pedido == "cerrar" || a.toca_cerrar() {
            // Quien la abra ahora espera a que acabe.
            cerrojo.cerrando();
            cerrarse(a.cerrar(), casa);
            return;
        }
    }
}

/// Se cierra como la de verdad (`undaload-ui/src/salir.rs`): con el mismo que acaba con todo lo que ha lanzado la app.
fn cerrarse(lo_que_queda: impl FnOnce() + Send + 'static, casa: &Path) {
    let yo = std::process::id();
    let suyos = descendientes(yo);
    let entrega = std::thread::spawn(lo_que_queda);
    let _ = entrega.join();
    acabar_con(yo, suyos, Duration::from_millis(250));
    if casa.join("mata-a-quien-la-pone").exists() {
        // Como si otro programa, o el propio Mac, acabara con él antes de tiempo.
        let apuntado = std::fs::read_to_string(casa.join("actualizaciones/arranque.json"));
        let quien = apuntado.ok().and_then(|r| {
            let (_, resto) = r.split_once("\"quien\": ")?;
            Some(
                resto
                    .split(|c: char| !c.is_ascii_digit())
                    .next()?
                    .to_owned(),
            )
        });
        let quien = quien.filter(|q| q != "0").expect("nadie la pone");
        let _ = std::process::Command::new("/bin/kill")
            .args(["-KILL", &quien])
            .status();
        let _ = std::fs::remove_file(casa.join("mata-a-quien-la-pone"));
        apuntar(casa, "nadie la pone");
    }
}

fn entorno(que: &str) -> String {
    std::env::var(format!("UNDALOAD_PRUEBA_{que}")).expect("entorno de la prueba")
}

fn version(contenido: &Path) -> String {
    let plist = std::fs::read_to_string(contenido.join("Info.plist")).expect("Info.plist");
    let (_, resto) = plist
        .split_once("<key>CFBundleShortVersionString</key>")
        .expect("versión");
    let (_, resto) = resto.split_once("<string>").expect("versión");
    resto.split_once('<').expect("versión").0.to_owned()
}

fn apuntar(casa: &Path, que: &str) {
    let mut f = std::fs::File::options()
        .create(true)
        .append(true)
        .open(casa.join("diario.txt"))
        .expect("diario");
    writeln!(f, "{que}").expect("diario");
}

/// HTTP contra el servidor de la prueba.
struct Local;

impl Transport for Local {
    /// Sigue los saltos, como la salida de la app.
    fn get(&self, pedido: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let mut pedido = pedido.clone();
        for _ in 0..=5 {
            let respuesta = Self::una(&pedido)?;
            match respuesta.header("location") {
                Some(a) if respuesta.status == 302 => pedido.url = a.to_owned(),
                _ => return Ok(respuesta),
            }
        }
        Err(TransportError::Network("demasiados saltos".to_owned()))
    }
}

impl Local {
    fn una(pedido: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let red = |e: std::io::Error| TransportError::Network(e.to_string());
        let resto = pedido
            .url
            .strip_prefix("http://")
            .ok_or_else(|| TransportError::Policy("solo local".to_owned()))?;
        let (servidor, ruta) = resto.split_once('/').unwrap_or((resto, ""));
        let mut conexion = TcpStream::connect(servidor).map_err(red)?;
        write!(
            conexion,
            "GET /{ruta} HTTP/1.1\r\nHost: {servidor}\r\nConnection: close\r\n"
        )
        .map_err(red)?;
        for (nombre, valor) in &pedido.headers {
            write!(conexion, "{nombre}: {valor}\r\n").map_err(red)?;
        }
        write!(conexion, "\r\n").map_err(red)?;
        let mut cabecera = Vec::new();
        let mut byte = [0];
        while !cabecera.ends_with(b"\r\n\r\n") {
            conexion.read_exact(&mut byte).map_err(red)?;
            cabecera.push(byte[0]);
        }
        let cabecera = String::from_utf8_lossy(&cabecera).into_owned();
        let mut lineas = cabecera.lines();
        let estado = lineas
            .next()
            .and_then(|l| l.split(' ').nth(1)?.parse().ok());
        Ok(HttpResponse {
            status: estado.unwrap_or(500),
            headers: lineas
                .filter_map(|l| l.split_once(": "))
                .map(|(n, v)| (n.to_owned(), v.to_owned()))
                .collect(),
            body: Box::new(conexion),
        })
    }
}

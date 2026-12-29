//! Todo lo que habla con alguien de fuera sale por `Salida` (o por `InfraRed`, que la usa): así va por la VPN
//! elegida, no sale si se cae y los nombres se preguntan por dentro. Recorre el código y falla si aparece otra
//! forma de abrir una conexión. Lo que sea correcto se apunta abajo con su motivo.

use undaload_encierro as _;

use std::path::{Path, PathBuf};

/// Formas de salir a la red o de preguntar un nombre.
const PUERTAS: [&str; 23] = [
    "reqwest::Client::",
    "reqwest::get(",
    "reqwest::blocking",
    "Client::default(",
    "ClientBuilder::default(",
    "Client::builder(",
    "Client::new(",
    "ClientBuilder::new(",
    "ReqwestTransport::new(",
    "TorClient::",
    "class!(WKWebView)",
    "client::conn::",
    "lookup_host(",
    "to_socket_addrs(",
    "TcpStream::connect",
    "TcpSocket::",
    "UdpSocket::bind(",
    "Socket::new(",
    "\"curl\"",
    "/curl\"",
    "\"wget\"",
    "/nc\"",
    "/ssh\"",
];

const AQUI: &str = "solo habla con un servidor de este Mac";
const DEL_ASISTENTE: &str = "un servidor de este Mac o de casa; con una VPN elegida, uno de Internet va por el cliente que le da la `Salida`";
const EN_CASA: &str = "va a la red de casa, que no pasa por la VPN";
const PUERTO: &str = "solo mira si un puerto de este Mac está libre";

/// Archivo, trozo de línea, cuántas veces y por qué puede estar ahí.
const EXCEPCIONES: &[(&str, &str, usize, &str)] = &[
    (
        "undaload-ui/src/recorridos.rs",
        "UdpSocket::bind(\"0.0.0.0:0\")",
        1,
        "es de pruebas: comprueba que la caja no deja llegar a otros equipos",
    ),
    (
        "undaload-ui/src/medida/modelo_malo.rs",
        "TcpStream::connect((\"127.0.0.1\", self.puerto))",
        1,
        "es de pruebas: despierta al modelo de mentira, en este Mac, para que acabe",
    ),
    (
        "undaload-ui/src/medida/sin_titulo.rs",
        "let pide = reqwest::Client::new()",
        1,
        "es de pruebas: le pregunta lo mismo al modelo solo, en el servidor que se le da a la medida, para compararlo con la app",
    ),
    (
        "undaload-brain/src/opinar.rs",
        "\"curl\",",
        1,
        "una de las órdenes que no puede dictar un `.nfo`",
    ),
    (
        "undaload-casa/src/pagina/llaves.rs",
        "\"okhttp\", \"java\", \"curl\"",
        1,
        "nombres con los que se presentan otros programas: solo se comparan",
    ),
    (
        "undaload-navegador/src/main.rs",
        "TcpStream::connect((Ipv4Addr::LOCALHOST, puerto))",
        1,
        "el recadero del navegador habla con la app de este Mac",
    ),
    (
        "undaload-taller/src/previa/imprimir.rs",
        "class!(WKWebView)",
        1,
        "imprime en nuestra caja, que no deja salir a la red, sin guiones y solo con lo de su carpeta",
    ),
    (
        "undaload-engines/src/video/lejos.rs",
        "Ok(Client::builder()",
        1,
        "todo va al túnel de este Mac, el de `yt-dlp`, que sale por la `Salida` y comprueba a dónde va cada conexión",
    ),
    // La propia salida y lo que tiene debajo.
    (
        "undaload-engines/src/salida.rs",
        "",
        6,
        "es la salida: atada a la interfaz elegida; `a_este_mac` solo sirve para un servidor de este Mac",
    ),
    (
        "undaload-sources/src/net/client.rs",
        "",
        5,
        "el transporte: con una interfaz se ata a ella y pregunta los nombres por dentro. El de un servidor de casa, que no sale \
         de ella, se pregunta a este Mac",
    ),
    (
        "undaload-sources/src/net/doh.rs",
        "ClientBuilder::new(",
        1,
        "pregunta los nombres atado a la interfaz",
    ),
    (
        "undaload-sources/src/net/por_donde.rs",
        "",
        3,
        "una conexión suelta atada a la interfaz: el intermediario y Tor",
    ),
    (
        "undaload-sources/src/net/proxy.rs",
        "lookup_host((servidor, self.proxy.puerto))",
        1,
        "el nombre del propio proxy, sin una VPN elegida: lo demás se pregunta por dentro de él",
    ),
    (
        "undaload-sources/src/red_privada.rs",
        "client::conn::",
        1,
        "es la búsqueda privada: habla por la conexión que le ha abierto Tor",
    ),
    (
        "undaload-sources/src/red_privada/arti.rs",
        "TorClient::",
        1,
        "es la búsqueda privada: arranca Tor, que entra por `tor_atado`",
    ),
    (
        "undaload-ui/src/atado.rs",
        "ReqwestTransport::new(",
        1,
        "lo de InfraRed: atado a la Salida y se suelta si cambia",
    ),
    (
        "undaload-brain/src/instalador.rs",
        "reqwest::Client::builder()",
        1,
        "lo termina la Salida que pone la app: `Red`",
    ),
    (
        "undaload-brain/src/motores.rs",
        "reqwest::Client::builder()",
        1,
        AQUI,
    ),
    (
        "undaload-publicar/src/piezas.rs",
        "",
        2,
        "no va en la app: es la herramienta de quien prepara la lista",
    ),
    (
        "undaload-brain/src/instalador.rs",
        "std::future::pending()",
        1,
        "solo existe en las pruebas",
    ),
    (
        "undaload-compartir/src/cebolla.rs",
        "TorClient::",
        1,
        "las carpetas en privado: Tor, que entra por `tor_atado`",
    ),
    // Motores que se atan ellos a la interfaz elegida.
    (
        "undaload-engines/src/directa/mod.rs",
        "ReqwestTransport::new(",
        1,
        "`con_interfaz` se la pone, y corta lo que iba por la de antes",
    ),
    (
        "undaload-engines/src/directa/red.rs",
        "lookup_host(",
        1,
        "dónde está el servidor de casa que ha dicho la persona: si ya no es de su red, no se le pide nada",
    ),
    (
        "undaload-engines/src/directa/red.rs",
        "ClientBuilder::new(",
        1,
        "un cliente por descarga, atado a la interfaz de `con_interfaz`",
    ),
    (
        "undaload-engines/src/webseeds.rs",
        "",
        2,
        "las semillas web de un torrent, atadas a la interfaz de su sesión",
    ),
    (
        "undaload-engines/src/rqbit/sesion.rs",
        "UdpSocket::bind(",
        1,
        "solo mira qué dirección tiene este Mac: no manda nada",
    ),
    (
        "undaload-engines/src/firmas.rs",
        "ReqwestTransport::new(",
        1,
        "los nombres del intermediario de freshclam, por la interfaz elegida",
    ),
    (
        "undaload-engines/src/tunel.rs",
        "pedido.servidor.as_str()",
        1,
        "el servidor de mentira de las pruebas; lo demás va por `conectar_por`",
    ),
    (
        "undaload-engines/src/i2p.rs",
        "ReqwestTransport::new(",
        2,
        "los nombres del intermediario del router de I2P, por la interfaz elegida; en su muestra, el paso está cerrado",
    ),
    (
        "undaload-engines/src/i2p.rs",
        "TcpStream::connect((\"127.0.0.1\", puerto))",
        1,
        AQUI,
    ),
    (
        "undaload-engines/src/i2p.rs",
        "UdpSocket::bind((\"127.0.0.1\", puerto))",
        1,
        PUERTO,
    ),
    // Lo que con una VPN elegida no se hace.
    (
        "undaload-engines/src/video/estado.rs",
        "ReqwestTransport::new(",
        1,
        "con una VPN elegida el paso de los vídeos está cerrado",
    ),
    (
        "undaload-engines/src/ed2k/preguntar.rs",
        "UdpSocket::bind(",
        1,
        "eD2k: con una VPN elegida ni arranca ni pregunta, y al elegirla se corta",
    ),
    (
        "undaload-engines/src/ed2k/servidores.rs",
        "ReqwestTransport::new(",
        1,
        "eD2k: con una VPN elegida ni arranca ni pregunta, y al elegirla se corta",
    ),
    (
        "undaload-cuenta/src/ventana.rs",
        "class!(WKWebView)",
        1,
        "la web donde entra la persona: con una VPN elegida no se abre, y al elegirla se cierra",
    ),
    (
        "undaload-navega/src/motor/delegado.rs",
        "class!(WKWebView)",
        1,
        "el navegador: sus almacenes salen por el intermediario de `camino.rs` o no se abre ninguna página",
    ),
    (
        "undaload-engines/src/por_tor.rs",
        "reqwest::Client::builder()",
        1,
        "lo que se baja del navegador con Tor puesto: solo sabe salir por el paso de este Mac que lleva a él",
    ),
    (
        "undaload-engines/src/camino.rs",
        "reqwest::Client::builder()",
        1,
        "las listas del filtro, por el propio intermediario del navegador",
    ),
    (
        "undaload-engines/src/camino.rs",
        "TcpStream::connect(suya)",
        1,
        "solo existe en las pruebas: las webs de mentira están en este Mac",
    ),
    (
        "undaload-ojos/src/red.rs",
        "reqwest::Client::builder()",
        1,
        "lo que pide una página que lee el asistente: siempre por el intermediario del navegador, solo cifrado y sin seguir saltos",
    ),
    // Lo de casa.
    (
        "undaload-ui/src/consultor.rs",
        "ReqwestTransport::new(",
        2,
        "el indexador, los canales y las webs que la persona tiene en su casa. El otro solo está en los recorridos",
    ),
    ("undaload-engines/src/tele/", "", 5, EN_CASA),
    ("undaload-casa/src/cliente.rs", "http1", 1, EN_CASA),
    (
        "undaload-engines/src/servidores/cliente.rs",
        "",
        2,
        "el Jellyfin o el Emby de casa: solo a una dirección de casa ya comprobada, y sin seguir saltos",
    ),
    (
        "undaload-engines/src/servidores/de_mentira.rs",
        "TcpStream::connect(self.direccion)",
        1,
        "solo existe en las pruebas: es el propio servidor de mentira, en este Mac",
    ),
    (
        "undaload-engines/src/puertos.rs",
        "UdpSocket::bind(",
        3,
        "una mira por dónde se saldría a Internet, sin enviar nada; otra le pregunta su dirección al router de casa; y otra \
         solo comprueba que un puerto está libre en este Mac, y lo suelta",
    ),
    (
        "undaload-engines/src/directa/sftp.rs",
        "Path::new(\"/usr/bin/",
        2,
        "macOS no le deja salir: su caja solo le da los enchufes de su carpeta, y la conexión la abre `conectar` por la red elegida. \
         Lo comprueba `ssh_no_puede_salir_a_la_red_por_su_cuenta`",
    ),
    // Este Mac.
    (
        "undaload-ui/src/compras/entrar.rs",
        "TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, puerto))",
        1,
        "lleva la vuelta de itch.io a la espera que ha abierto la propia app: solo a su puerto, y solo mientras se espera",
    ),
    ("undaload-casa/src/pagina/trozos.rs", "", 2, AQUI),
    (
        "undaload-brain/src/client.rs",
        "reqwest::Client::",
        1,
        DEL_ASISTENTE,
    ),
    (
        "undaload-brain/src/manager.rs",
        "reqwest::Client::",
        1,
        AQUI,
    ),
    (
        "undaload-brain/src/servidor.rs",
        "reqwest::Client::",
        1,
        AQUI,
    ),
    (
        "undaload-brain/src/significado.rs",
        "reqwest::Client::",
        3,
        AQUI,
    ),
    ("undaload-ui/src/modelo.rs", "ManagerClient::new(", 1, AQUI),
    (
        "undaload-engines/src/amule.rs",
        "reqwest::Client::",
        2,
        AQUI,
    ),
    (
        "undaload-engines/src/amuled.rs",
        "let http = reqwest::Client::builder()",
        1,
        AQUI,
    ),
    (
        "undaload-engines/src/manager/reparacion.rs",
        "(\"127.0.0.1\", puerto)",
        1,
        AQUI,
    ),
    (
        "undaload-engines/src/amuled.rs",
        "UdpSocket::bind(",
        3,
        PUERTO,
    ),
];

fn archivos(carpeta: &Path, hallados: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            archivos(&ruta, hallados);
        } else if ruta.extension().is_some_and(|e| e == "rs") {
            hallados.push(ruta);
        }
    }
}

fn es_de_pruebas(nombre: &str) -> bool {
    nombre.split('/').any(|p| {
        [
            "tests",
            "pruebas",
            "tests.rs",
            "pruebas.rs",
            "banco.rs",
            "ataques.rs",
            // `#[cfg(test)] mod recorridos`: hacen de navegador de otro aparato.
            "recorridos",
        ]
        .contains(&p)
    })
}

/// Las líneas con una puerta, sin comentarios ni el módulo de pruebas del final, y sin las que acaban en la
/// `Salida`: su cliente se le da a `abrir` o a `aplicar`.
fn puertas(codigo: &str) -> Vec<(usize, &str)> {
    let lineas: Vec<&str> = codigo.lines().collect();
    let fin = lineas
        .windows(2)
        .position(|l| l[0] == "#[cfg(test)]" && l[1].contains("mod ") && l[1].ends_with('{'))
        .unwrap_or(lineas.len());
    let por_la_salida = |n: usize| {
        let antes = lineas[n.saturating_sub(2)..n]
            .iter()
            .any(|l| l.contains("salida.abrir("));
        // Lo que se construye se termina antes de que acabe la función.
        let despues = lineas[n..fin]
            .iter()
            .take(14)
            .take_while(|l| **l != "}")
            .any(|l| l.contains("salida.aplicar("));
        antes || despues
    };
    (0..fin)
        .filter(|n| {
            let l = lineas[*n].trim();
            !l.starts_with("//") && PUERTAS.iter().any(|p| es_puerta(l, p)) && !por_la_salida(*n)
        })
        .map(|n| (n + 1, lineas[n].trim()))
        .collect()
}

/// `SourceClient::new(` no abre nada: pide lo que abre a un transporte. Los demás «…Client» sí cuentan.
fn es_puerta(linea: &str, puerta: &str) -> bool {
    linea
        .match_indices(puerta)
        .any(|(i, _)| !linea[..i].ends_with("Source"))
}

#[test]
fn nada_sale_a_la_red_por_otro_camino() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let mut todos = Vec::new();
    for paquete in std::fs::read_dir(crates).expect("crates").flatten() {
        archivos(&paquete.path().join("src"), &mut todos);
    }
    assert!(todos.len() > 50, "se recorre el código: {}", todos.len());
    let mut usadas = vec![0_usize; EXCEPCIONES.len()];
    let mut fallos = Vec::new();
    for ruta in todos {
        let nombre = ruta
            .strip_prefix(crates)
            .expect("dentro")
            .to_string_lossy()
            .into_owned();
        if es_de_pruebas(&nombre) {
            continue;
        }
        let codigo = std::fs::read_to_string(&ruta).expect("leer");
        for (n, linea) in puertas(&codigo) {
            let cual = EXCEPCIONES.iter().position(|(archivo, trozo, ..)| {
                nombre.starts_with(archivo) && linea.contains(trozo)
            });
            match cual {
                Some(i) => usadas[i] += 1,
                None => fallos.push(format!("{nombre}:{n}: {linea}")),
            }
        }
    }
    for ((archivo, trozo, cuantas, _), usada) in EXCEPCIONES.iter().zip(&usadas) {
        if cuantas != usada {
            fallos.push(format!(
                "{archivo} «{trozo}»: apuntadas {cuantas}, hay {usada}"
            ));
        }
    }
    assert!(
        fallos.is_empty(),
        "estas conexiones no salen por `Salida` ni por `InfraRed`:\n{}",
        fallos.join("\n")
    );
}

/// cua-driver lee y pulsa en otras apps: ni al comprobarlo ni al usarlo se le deja hablar con nadie.
#[test]
fn lo_que_maneja_otras_apps_va_encerrado_y_sin_red() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    for archivo in [
        "undaload-engines/src/componentes/manos.rs",
        "undaload-ui/src/agente/cua.rs",
    ] {
        let codigo = std::fs::read_to_string(crates.join(archivo)).expect("leer");
        assert!(codigo.contains("Caja {"), "{archivo}: sin caja");
        assert!(codigo.contains("puerto: None"), "{archivo}: con un puerto");
        assert!(!codigo.contains("internet:"), "{archivo}: con Internet");
        for apagado in [
            "\"DO_NOT_TRACK\", \"1\"",
            "\"CUA_DRIVER_RS_TELEMETRY_ENABLED\", \"0\"",
            "\"CUA_DRIVER_RS_UPDATE_CHECK\", \"0\"",
        ] {
            assert!(codigo.contains(apagado), "{archivo}: falta {apagado}");
        }
    }
}

/// El router de I2P solo llega a su intermediario, que es quien sale por la VPN o el proxy.
#[test]
fn el_router_de_i2p_va_encerrado_y_solo_sale_por_su_intermediario() {
    let suyo = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/i2p.rs");
    let codigo = std::fs::read_to_string(suyo).expect("leer");
    assert_eq!(codigo.matches("Caja {").count(), 1, "una caja, la suya");
    assert!(codigo.contains("puerto: Some(tunel.puerto())"));
    assert!(!codigo.contains("internet:"), "con Internet");
}

#[test]
fn la_vigilancia_ve_un_cliente_suelto_y_deja_pasar_el_de_la_salida() {
    let suelto = "fn f() {\n    let c = reqwest::Client::builder()\n        .build();\n}\n";
    assert_eq!(puertas(suelto).len(), 1);
    let suyo = "fn f() {\n    let (c, _) = salida.abrir(\n        reqwest::Client::builder(),\n    )?;\n}\n";
    assert!(puertas(suyo).is_empty());
    let otra_funcion = format!("{suelto}fn g() {{\n    salida.aplicar(c);\n}}\n");
    assert_eq!(
        puertas(&otra_funcion).len(),
        1,
        "lo de otra función no vale"
    );
    for suelta in [
        "let m = otra::Client::new();",
        "let r = reqwest::get(url).await?;",
        "let r = reqwest::blocking::get(url)?;",
        "let c = Client::default();",
    ] {
        assert_eq!(puertas(suelta).len(), 1, "{suelta}");
    }
}

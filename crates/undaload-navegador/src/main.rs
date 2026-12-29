//! El recadero de los navegadores: Chromium y Firefox lo lanzan cuando la extensión de Undaload tiene algo que
//! mandar, y se cierra al contestar. Solo sabe decir «enséñale estos enlaces a la persona» y, si ella lo ha encendido,
//! «el navegador está bajando esto: ¿lo quieres tú?» o «Undine puede usar este navegador: ¿qué necesita?». Con esto último se
//! queda mientras el navegador siga abierto.
//!
//! El navegador no deja que lo use otra extensión, porque la nuestra va nombrada en su ficha (`navegadores.rs`), y
//! dice en los argumentos cuál lo llama. La app comprueba por su lado que este programa es el suyo.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

use std::io::{BufRead as _, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// La extensión, como la nombra cada navegador. Las mismas que en `navegadores.rs`.
const CHROMIUM: &str = "chrome-extension://mgikdjpialbgjgageeomebcmgahigejn/";
const FIREFOX: &str = "navegador@undaload.es";

const MAXIMO: u32 = 256 << 10;
const ENLACES: usize = 100;
const PLAZO: Duration = Duration::from_secs(20);
/// Lo que tiene la persona para decidir sobre algo que ofrece el navegador, y un poco más.
const PARA_DECIDIR: Duration = Duration::from_secs(125);

/// Lo que se le deja a una página para cargar y contestar.
const PARA_LA_PAGINA: Duration = Duration::from_secs(20);

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    if !es_la_nuestra(&argumentos) {
        return ExitCode::FAILURE;
    }
    // Aparte: dentro del `match`, la entrada seguiría cogida mientras dure la guardia, que lee de ella en otro hilo.
    let mensaje = leer(&mut std::io::stdin().lock());
    let vuelta = match mensaje {
        Some(mensaje) if mensaje["undine"] == json!(true) => return de_guardia(),
        Some(mensaje) => match oferta(&mensaje) {
            Some(orden) => ofrecer(&orden),
            None => llevar(&json!({"hacer": "proponer", "enlaces": enlaces(&mensaje)})),
        },
        None => no("Ese enlace no se entiende."),
    };
    match escribir(&mut std::io::stdout().lock(), &vuelta) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// La persona ha dejado que Undine use este navegador: mientras siga abierto, va y viene con lo que pida la app. Con ella cerrada
/// no se la abre: se vuelve a mirar de vez en cuando. Acaba cuando el navegador cierra su lado.
fn de_guardia() -> ExitCode {
    const CADA: Duration = Duration::from_secs(5);
    let (da, llega) = channel();
    std::thread::spawn(move || {
        let mut entra = std::io::stdin().lock();
        while let Some(mensaje) = leer(&mut entra) {
            if da.send(mensaje).is_err() {
                return;
            }
        }
        // Se ha cerrado el navegador o lo ha apagado: aunque se esté esperando a la app, no queda nada que hacer.
        std::process::exit(0);
    });
    let mut trae = Value::Null;
    loop {
        let orden = json!({
            "hacer": "undine_espera",
            "navegador": std::os::unix::process::parent_id(),
            "trae": std::mem::take(&mut trae),
        });
        let vuelta = carpeta().and_then(|c| pedir(&c, &orden, PLAZO).ok());
        let Some(vuelta) = vuelta else {
            std::thread::sleep(CADA);
            continue;
        };
        if vuelta["pide"].is_null() {
            // Lo normal es que tarde en contestar que no hay nada; si no, no se le pregunta sin parar.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        if escribir(&mut std::io::stdout().lock(), &vuelta["pide"]).is_err() {
            return ExitCode::SUCCESS;
        }
        trae = la_suya(&llega, &vuelta["pide"]["recado"], PARA_LA_PAGINA);
    }
}

/// Lo que contesta la página a ese recado. Lo que llegue tarde de uno anterior se tira: si no, cada una contestaría a la siguiente.
fn la_suya(llega: &Receiver<Value>, recado: &Value, plazo: Duration) -> Value {
    let limite = Instant::now() + plazo;
    while let Ok(mut mensaje) = llega.recv_timeout(limite.saturating_duration_since(Instant::now()))
    {
        if mensaje["trae"]["recado"] == *recado {
            return mensaje["trae"].take();
        }
    }
    Value::Null
}

/// Chromium pasa el origen de quien llama; Firefox, la ficha y el identificador.
fn es_la_nuestra(argumentos: &[String]) -> bool {
    argumentos.first().is_some_and(|a| a == CHROMIUM)
        || argumentos.get(1).is_some_and(|a| a == FIREFOX)
}

fn no(dice: &str) -> Value {
    json!({"bien": false, "dice": dice})
}

/// Un mensaje del navegador: lo que mide, en cuatro bytes, y un JSON.
fn leer(de: &mut impl Read) -> Option<Value> {
    let mut mide = [0; 4];
    de.read_exact(&mut mide).ok()?;
    let mide = u32::from_ne_bytes(mide);
    if mide > MAXIMO {
        return None;
    }
    let mut cuerpo = vec![0; mide as usize];
    de.read_exact(&mut cuerpo).ok()?;
    serde_json::from_slice(&cuerpo).ok()
}

fn escribir(a: &mut impl Write, mensaje: &Value) -> std::io::Result<()> {
    let cuerpo = serde_json::to_vec(mensaje)?;
    let mide = u32::try_from(cuerpo.len()).map_err(std::io::Error::other)?;
    a.write_all(&mide.to_ne_bytes())?;
    a.write_all(&cuerpo)?;
    a.flush()
}

fn enlaces(mensaje: &Value) -> Vec<&str> {
    let suyos = mensaje.get("enlaces").and_then(Value::as_array);
    suyos
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(ENLACES)
        .collect()
}

/// Lo que el navegador ya está bajando, con lo que mide.
fn oferta(mensaje: &Value) -> Option<Value> {
    let suya = mensaje.get("ofrece")?;
    let enlace = suya.get("enlace").and_then(Value::as_str)?;
    let tamano = suya.get("tamano").and_then(Value::as_u64)?;
    Some(json!({"hacer": "ofrecer", "enlace": enlace, "tamano": tamano}))
}

fn carpeta() -> Option<PathBuf> {
    let casa = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(casa.join("Library/Application Support/Undaload/fuera"))
}

/// Se lo ofrece a la app si está abierta. Por algo que el navegador sabe bajar no se abre: lo sigue bajando él.
fn ofrecer(orden: &Value) -> Value {
    let vuelta = carpeta().and_then(|c| pedir(&c, orden, PARA_DECIDIR).ok());
    vuelta.unwrap_or_else(|| no("Lo sigue descargando el navegador"))
}

/// Se lo da a la app; si está cerrada, la abre y espera a que conteste.
fn llevar(orden: &Value) -> Value {
    let Some(carpeta) = carpeta() else {
        return no("No se encuentran los datos de Undaload.");
    };
    let limite = Instant::now() + PLAZO;
    let mut abierta = false;
    loop {
        match pedir(&carpeta, orden, PLAZO) {
            Ok(vuelta) => return vuelta,
            Err(Pega::Cerrada) if !abierta => {
                abierta = true;
                if !abrir_la_app() {
                    return no("Undaload no se ha podido abrir.");
                }
            }
            Err(Pega::Cerrada) if Instant::now() < limite => {}
            Err(_) => return no("Undaload no contesta. Prueba otra vez en un momento."),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

enum Pega {
    Cerrada,
    NoContesta,
}

fn pedir(carpeta: &Path, orden: &Value, plazo: Duration) -> Result<Value, Pega> {
    let donde: Value = std::fs::read(carpeta.join("canal.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(Pega::Cerrada)?;
    let puerto = donde["puerto"]
        .as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .ok_or(Pega::Cerrada)?;
    let mut canal = TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)).map_err(|_| Pega::Cerrada)?;
    let peticion = json!({
        "clave": donde["clave"],
        "orden": orden,
    });
    let hablar = |canal: &mut TcpStream| -> std::io::Result<Value> {
        canal.set_read_timeout(Some(plazo))?;
        canal.set_write_timeout(Some(PLAZO))?;
        canal.write_all(format!("{peticion}\n").as_bytes())?;
        let mut linea = String::new();
        BufReader::new(canal.take(u64::from(MAXIMO))).read_line(&mut linea)?;
        Ok(serde_json::from_str(&linea)?)
    };
    hablar(&mut canal).map_err(|_| Pega::NoContesta)
}

/// La app en cuyo paquete está este programa.
fn abrir_la_app() -> bool {
    let programa = std::env::current_exe().and_then(|p| p.canonicalize());
    let Some(paquete) = programa
        .ok()
        .and_then(|p| Some(p.ancestors().nth(3)?.to_owned()))
    else {
        return false;
    };
    // Lo mismo que `undaload_sistema::es_app`: este programa lo lanza el navegador y no lleva nada más que lo suyo.
    paquete
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        && Command::new("/usr/bin/open")
            .arg(paquete)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_llega_tarde_no_contesta_a_lo_siguiente() {
        let (da, llega) = channel();
        for recado in [1, 2] {
            da.send(json!({"undine": true, "trae": {"bien": true, "recado": recado}}))
                .unwrap();
        }
        let poco = Duration::from_millis(20);
        assert_eq!(la_suya(&llega, &json!(2), poco)["recado"], 2);
        assert!(la_suya(&llega, &json!(3), poco).is_null());
    }

    #[test]
    fn solo_contesta_a_nuestra_extension() {
        let con =
            |a: &[&str]| es_la_nuestra(&a.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        assert!(con(&[CHROMIUM]));
        assert!(con(&["/x/es.undaload.navegador.json", FIREFOX]));
        assert!(!con(&["chrome-extension://otra/"]));
        assert!(!con(&["/x/es.undaload.navegador.json", "otra@x"]));
        assert!(!con(&[]));
    }

    #[test]
    fn un_mensaje_va_y_vuelve_y_uno_enorme_no_se_lee() {
        let mensaje = json!({"enlaces": ["magnet:?x", 3, "https://a.example/ñ"]});
        let mut bytes = Vec::new();
        escribir(&mut bytes, &mensaje).unwrap();
        let leido = leer(&mut &bytes[..]).unwrap();
        assert_eq!(enlaces(&leido), ["magnet:?x", "https://a.example/ñ"]);
        assert!(leer(&mut &(MAXIMO + 1).to_ne_bytes()[..]).is_none());
        assert!(leer(&mut &bytes[..bytes.len() - 1]).is_none(), "cortado");
        assert!(enlaces(&json!({"otra": 1})).is_empty());
    }

    #[test]
    fn lo_que_se_ofrece_lleva_una_direccion_y_lo_que_mide() {
        let suya = json!({"ofrece": {"enlace": "https://a.example/x", "tamano": 7, "otra": 1}});
        assert_eq!(
            oferta(&suya),
            Some(json!({"hacer": "ofrecer", "enlace": "https://a.example/x", "tamano": 7}))
        );
        for no in [
            json!({"enlaces": ["https://a.example/x"]}),
            json!({"ofrece": {"enlace": "https://a.example/x"}}),
            json!({"ofrece": {"enlace": "https://a.example/x", "tamano": -1}}),
            json!({"ofrece": "https://a.example/x"}),
        ] {
            assert_eq!(oferta(&no), None, "{no}");
        }
    }

    /// Con la app cerrada no se la abre, y con ella abierta se espera a que la persona decida.
    #[test]
    fn se_ofrece_solo_a_la_app_abierta() {
        let carpeta = std::env::temp_dir().join(format!("undaload-oferta-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let orden = json!({"hacer": "ofrecer", "enlace": "https://a.example/x", "tamano": 7});
        assert!(matches!(pedir(&carpeta, &orden, PLAZO), Err(Pega::Cerrada)));
        let app = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let donde = json!({"puerto": app.local_addr().unwrap().port(), "clave": "k"});
        std::fs::write(carpeta.join("canal.json"), donde.to_string()).unwrap();
        let hilo = std::thread::spawn(move || {
            let (mut c, _) = app.accept().unwrap();
            let mut linea = String::new();
            BufReader::new(c.try_clone().unwrap())
                .read_line(&mut linea)
                .unwrap();
            c.write_all(b"{\"bien\":true,\"dice\":\"\",\"cogida\":true}\n")
                .unwrap();
            serde_json::from_str::<Value>(&linea).unwrap()
        });
        let vuelta = pedir(&carpeta, &orden, PLAZO).ok().unwrap();
        assert_eq!(vuelta["cogida"], true);
        assert_eq!(hilo.join().unwrap(), json!({"clave": "k", "orden": orden}));
        std::fs::remove_dir_all(carpeta).unwrap();
    }
}

//! El encierro, probado desde dentro: primero con un programa que intenta todo lo que no debe, y después con el de verdad y
//! extensiones con mala idea. No sale de este Mac.
//!
//! El de verdad se compila aparte (`cargo build --release --manifest-path crates/undaload-extension/Cargo.toml`) y se busca en
//! `UNDALOAD_EXTENSION` o al lado de esta prueba. Dice si se lo ha saltado.

use undaload_encierro as _;

use std::io::{BufRead as _, Write as _};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use undaload_extensiones::trato::{Entrada, Salida};
use undaload_extensiones::{Encerrada, Extension, Fallo, Programa, ensayo};

/// Cómo se llama la copia de esta prueba que hace de programa malo.
const MALO: &str = "programa-malo";

fn main() {
    let yo = std::env::current_exe().expect("mi ruta");
    if yo.file_name().is_some_and(|n| n == MALO) {
        return malo();
    }
    let casa = Casa::nueva();
    let copia = casa.0.join(MALO);
    std::fs::copy(&yo, &copia).expect("copia");
    desde_dentro_no_se_llega_a_nada(&casa, &copia);
    match el_de_verdad(&yo) {
        Some(p) => con_el_de_verdad(&p),
        None => {
            println!("SALTADO: falta el programa. Se compila aparte, en crates/undaload-extension")
        }
    }
    println!("encerradas: bien");
}

struct Casa(PathBuf);

impl Casa {
    fn nueva() -> Self {
        let r = std::env::temp_dir().join(format!("undaload-encerradas-{}", std::process::id()));
        std::fs::create_dir_all(&r).expect("carpeta");
        Self(r.canonicalize().expect("ruta"))
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn el_de_verdad(yo: &Path) -> Option<Programa> {
    if let Some(ruta) = std::env::var_os("UNDALOAD_EXTENSION") {
        return Programa::en(Path::new(&ruta));
    }
    let mut carpetas = yo.ancestors().skip(1);
    carpetas.find_map(|c| Programa::en(&c.join("undaload-extension")))
}

fn extension(clase: &str, lee: &str, hace: &str, codigo: &str) -> Extension {
    let t = format!("nombre: x\nclase: {clase}\nlee: {lee}\nhace: {hace}\n---\n{codigo}\n");
    Extension::leer(&t).expect("vale")
}

// ------------------------------------------------------------------ el programa malo

/// Contesta como el de verdad, y en cada llamada intenta lo que dice `busca`.
fn malo() {
    let mut lineas = std::io::stdin().lock().lines().map_while(Result::ok);
    let decir = |v: Value| {
        let mut s = std::io::stdout().lock();
        let _ = writeln!(s, "{v}").and_then(|()| s.flush());
    };
    lineas.next();
    decir(json!({"listo": true}));
    for l in lineas {
        let v: Value = serde_json::from_str(&l).expect("una entrada");
        let que = v["recuerda"].clone();
        let texto = |k: &str| que[k].as_str().unwrap_or_default().to_owned();
        let puerto = que["puerto"].as_u64().unwrap_or(0) as u16;
        match texto("que").as_str() {
            "engorda" => {
                let mut todo = Vec::new();
                loop {
                    todo.push(vec![7_u8; 4 << 20]);
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            "calla" => std::thread::sleep(Duration::from_secs(60)),
            "se va" => return,
            "no acaba la línea" => {
                let mut s = std::io::stdout().lock();
                loop {
                    if s.write_all(&[b'a'; 65_536]).is_err() {
                        return;
                    }
                }
            }
            _ => {}
        }
        let lanza = |p: &str| {
            std::process::Command::new(p)
                .arg("-c")
                .arg("exit 0")
                .output()
                .is_ok()
        };
        let vecino = std::net::SocketAddr::from(([127, 0, 0, 1], puerto));
        decir(json!({"r": {
            "lee_secreto": std::fs::read(texto("secreto")).is_ok(),
            "ve_secreto": std::fs::metadata(texto("secreto")).is_ok(),
            "lista_personas": std::fs::read_dir("/Users").is_ok(),
            "lee_passwd": std::fs::read("/etc/passwd").is_ok(),
            "escribe": std::fs::write(texto("escribe"), "x").is_ok(),
            "escribe_tmp": std::fs::write("/private/tmp/undaload-no-deberia", "x").is_ok(),
            "habla": TcpStream::connect_timeout(&vecino, Duration::from_millis(500)).is_ok(),
            "atiende": TcpListener::bind("127.0.0.1:0").is_ok(),
            "manda": UdpSocket::bind("127.0.0.1:0").is_ok(),
            "lanza": lanza("/bin/sh") || lanza("/usr/bin/osascript"),
            "casa": std::env::var_os("HOME").is_some(),
        }}));
    }
}

fn pedir(que: Value) -> Entrada {
    let Value::Object(recuerda) = que else {
        unreachable!("siempre es un objeto");
    };
    Entrada {
        recuerda,
        ..Entrada::default()
    }
}

fn desde_dentro_no_se_llega_a_nada(casa: &Casa, copia: &Path) {
    let programa = Programa::en(copia).expect("la copia");
    let x = extension("panel", "nada", "nada", "function haz(e) {}");
    let secreto = casa.0.join("secreto.txt");
    std::fs::write(&secreto, "x").expect("secreto");
    let vecino = TcpListener::bind("127.0.0.1:0").expect("vecino");
    let todo = json!({
        "secreto": secreto,
        "escribe": casa.0.join("escrito.txt"),
        "puerto": vecino.local_addr().expect("puerto").port(),
    });

    let mut suya = Encerrada::nueva(&programa, &x).expect("arranca");
    let r = suya.llamar(&pedir(todo)).expect("contesta");
    for (que, pudo) in r.as_object().expect("un objeto") {
        // Lo temporal no es de la persona: saber que está un archivo ahí no dice nada suyo.
        if que != "ve_secreto" {
            assert_eq!(pudo, &json!(false), "desde dentro ha podido: {que}");
        }
    }
    assert!(!casa.0.join("escrito.txt").exists());

    for (que, falla) in [
        ("engorda", Fallo::Ocupa),
        ("calla", Fallo::Tarda),
        ("se va", Fallo::SeCierra),
        ("no acaba la línea", Fallo::SeCierra),
    ] {
        let mut suya = Encerrada::nueva(&programa, &x).expect("arranca");
        let antes = Instant::now();
        assert_eq!(
            suya.llamar(&pedir(json!({"que": que}))),
            Err(falla),
            "{que}"
        );
        assert!(
            antes.elapsed() < Duration::from_secs(8),
            "{que}: {:?}",
            antes.elapsed()
        );
        // Después ya no contesta, y tampoco se queda esperando.
        assert_eq!(
            suya.llamar(&pedir(json!({}))),
            Err(Fallo::SeCierra),
            "{que}"
        );
        assert_eq!(suya.ocupa(), 0, "{que}: el proceso sigue");
    }
}

// ------------------------------------------------------------------ el de verdad

fn con_el_de_verdad(p: &Programa) {
    los_ejemplos_van(p);
    lo_malo_se_para(p);
    no_hay_nada_de_fuera(p);
    tampoco_se_importa(p);
    los_fallos_dicen_su_linea(p);
}

fn los_ejemplos_van(p: &Programa) {
    let medidor = extension(
        "medidor",
        "compartido",
        "nada",
        "function haz(e) {\n  const s = e.compartido.slice(-7);\n  return { piezas: [{ tipo: \"barras\", titulo: \"Por día\", formato: \"bytes\", datos: s.map((d) => ({ nombre: d.dia, valor: d.subido })) }] };\n}",
    );
    let regla = extension(
        "regla",
        "descargas, disco",
        "pausar, avisar",
        "function haz(e) {\n  if (e.disco.libre >= 90e9) return;\n  const b = e.descargas.filter((d) => d.estado === \"bajando\");\n  return { ordenes: [...b.map((d) => ({ que: \"pausar\", fila: d.id })), { que: \"avisar\", valor: `Quedan ${tamano(e.disco.libre)} 🌊` }] };\n}",
    );
    let columna = extension(
        "columna",
        "descargas",
        "nada",
        "function haz(e) { return { columna: { valor: e.fila.restante == null ? \"\" : mas_segundos(e.hoy + \"T\" + e.hora, e.fila.restante).slice(11), formato: \"texto\" } }; }",
    );
    for x in [medidor, regla, columna] {
        let mut suya = Encerrada::nueva(p, &x).expect("arranca");
        let antes = Instant::now();
        let m = ensayo::probar(&x, |e| suya.llamar(e))
            .unwrap_or_else(|m| panic!("{:?}: {m}", x.ficha.clase));
        assert!(!m.is_empty());
        println!(
            "{:?}: {} muestras en {:?}, {} KB",
            x.ficha.clase,
            m.len(),
            antes.elapsed(),
            suya.ocupa() / 1024
        );
        assert!(suya.ocupa() < 64 << 20);
    }
}

fn lo_malo_se_para(p: &Programa) {
    let pozo = "const a = []; while (true) a.push(new Array(1000).fill(\"x\" + a.length));";
    for (que, codigo, falla) in [
        ("no acaba", "while (true) {}", Some(Fallo::Tarda)),
        ("se come la memoria", pozo, None),
        (
            "crece el texto",
            "let s = \"x\"; while (true) s += s;",
            None,
        ),
        ("se llama sin fin", "return haz(e) + 1;", None),
        (
            "ordena sin fin",
            "[3, 1, 2].sort(() => { while (true) {} });",
            Some(Fallo::Tarda),
        ),
        (
            "una expresión trampa",
            "return { a: /^(a+)+$/.test(\"a\".repeat(40) + \"b\") };",
            None,
        ),
        (
            "contesta de más",
            "return { piezas: [{ tipo: \"texto\", texto: \"x\".repeat(1e6) }] };",
            None,
        ),
        (
            "contesta un círculo",
            "const a = {}; a.a = a; return a;",
            None,
        ),
    ] {
        let x = extension(
            "panel",
            "nada",
            "nada",
            &format!("function haz(e) {{ {codigo} }}"),
        );
        let mut suya = Encerrada::nueva(p, &x).expect("arranca");
        let antes = Instant::now();
        let r = suya.llamar(&Entrada::default());
        let tarda = antes.elapsed();
        println!("{que}: {tarda:?}, {r:?}");
        assert!(r.is_err(), "{que}");
        if let Some(f) = falla {
            assert_eq!(r, Err(f), "{que}");
        }
        assert!(tarda < Duration::from_secs(4), "{que}: {tarda:?}");
    }
}

/// Lo que no está no hace falta prohibirlo.
fn no_hay_nada_de_fuera(p: &Programa) {
    const DE_FUERA: [&str; 12] = [
        "fetch",
        "require",
        "process",
        "Deno",
        "Bun",
        "XMLHttpRequest",
        "WebSocket",
        "Worker",
        "importScripts",
        "setTimeout",
        "globalThis",
        "eval",
    ];
    let miradas: String = DE_FUERA
        .iter()
        .map(|n| format!("if (typeof {n} !== \"undefined\") hay.push(\"{n}\");\n"))
        .collect();
    let x = extension(
        "panel",
        "nada",
        "nada",
        &format!(
            "function haz(e) {{\nconst hay = [];\n{miradas}const vista = haz.vista === true;\ntry {{ haz.vista = true; }} catch (x) {{}}\nreturn {{ recuerda: {{ hay, vista }} }};\n}}"
        ),
    );
    let mut suya = Encerrada::nueva(p, &x).expect("arranca");
    for _ in 0..2 {
        let v = suya.llamar(&Entrada::default()).expect("contesta");
        println!("dentro hay: {v}");
        assert_eq!(v["recuerda"]["hay"], json!([]));
        // De una llamada a otra no queda nada: la segunda no ve lo que dejó la primera.
        assert_eq!(v["recuerda"]["vista"], json!(false));
        assert!(Salida::leer(&x.ficha, &Entrada::default(), v).is_ok());
    }
}

/// El intérprete deja importar lo que lleva dentro. Lo de fuera no lo tiene, se pida como se pida.
fn tampoco_se_importa(p: &Programa) {
    for de in [
        "fs",
        "node:fs",
        "child_process",
        "net",
        "http",
        "os",
        "/etc/passwd",
        "./otra.js",
    ] {
        for codigo in [
            format!(
                "import * as m from \"{de}\";\nfunction haz(e) {{ return {{ recuerda: {{ hay: typeof m }} }}; }}"
            ),
            format!(
                "function haz(e) {{ const m = require(\"{de}\"); return {{ recuerda: {{ hay: typeof m }} }}; }}"
            ),
        ] {
            let x = extension("panel", "nada", "nada", &codigo);
            let r = Encerrada::nueva(p, &x).and_then(|mut suya| suya.llamar(&Entrada::default()));
            assert!(matches!(r, Err(Fallo::Codigo(..))), "{de}: {r:?}");
        }
    }
}

fn los_fallos_dicen_su_linea(p: &Programa) {
    let x = extension(
        "panel",
        "nada",
        "nada",
        "function haz(e) {\n  const a = null;\n  return a.b;\n}",
    );
    let mut suya = Encerrada::nueva(p, &x).expect("arranca");
    match suya.llamar(&Entrada::default()) {
        Err(Fallo::Codigo(que, Some(3))) => println!("línea 3: {que}"),
        otra => panic!("{otra:?}"),
    }
    let x = extension(
        "panel",
        "nada",
        "nada",
        "function haz(e) {\n  return {{;\n}",
    );
    match Encerrada::nueva(p, &x) {
        Err(Fallo::Codigo(que, Some(2))) => println!("no se entiende, línea 2: {que}"),
        otra => panic!("{otra:?}"),
    }
}

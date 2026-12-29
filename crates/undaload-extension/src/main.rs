//! Una extensión, en su propio proceso. Lo lanza la app dentro de una jaula sin archivos, sin red y sin otros programas
//! (`undaload-extensiones`), y le habla por dos tuberías: una línea de ida y otra de vuelta.
//!
//! La primera línea es el código. Cada una de las demás, lo que recibe `haz`; se contesta con lo que devuelve o con el
//! fallo. Cada llamada es un intérprete nuevo: de una a otra no queda nada.

#![forbid(unsafe_code)]

use std::io::{BufRead as _, Read as _, Write as _};

use psychoscript::{Clock, Data, Diagnostic, HostValue, Limits, Runtime};
use serde_json::{Value, json};

/// Milisegundos de procesador por llamada.
const PLAZO_MS: u64 = 250;
/// Lo que puede tener en la memoria.
const MEMORIA: u64 = 32 << 20;
/// Lo que puede medir lo que devuelve.
const RESPUESTA: usize = 64 * 1024;
/// Lo que puede medir una línea que llega.
const LINEA: u64 = 16 << 20;

/// Lo que ya está escrito cuando empieza el código de la persona, en una línea para no moverle las suyas.
const TRATO: &str = include_str!("trato.js");

fn main() {
    let mut entrada = std::io::stdin().lock();
    let Some(codigo) = linea(&mut entrada).and_then(|l| serde_json::from_str::<String>(&l).ok())
    else {
        return;
    };
    let programa = programa(&codigo);
    match Runtime::make().compile(&programa) {
        Ok(_) => contestar(&json!({"listo": true})),
        Err(d) => return contestar(&fallo(&d)),
    }
    while let Some(l) = linea(&mut entrada) {
        contestar(&correr(&programa, l));
    }
}

fn linea(de: &mut impl std::io::BufRead) -> Option<String> {
    let mut l = String::new();
    let leidos = de.take(LINEA).read_line(&mut l).ok()?;
    (leidos > 0 && l.ends_with('\n')).then_some(l)
}

fn contestar(v: &Value) {
    let mut salida = std::io::stdout().lock();
    // Si la app ya no está, no hay a quién decírselo: la próxima lectura acaba.
    let _ = writeln!(salida, "{v}").and_then(|()| salida.flush());
}

fn programa(codigo: &str) -> String {
    let trato = TRATO.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    // El código empieza en la línea 1 de lo suyo: ver `fallo`.
    format!("const e = JSON.parse(__e); {trato}\n{codigo}\n;return JSON.stringify(haz(e) ?? {{}});")
}

fn correr(programa: &str, e: String) -> Value {
    let salida = Runtime::make()
        .globals(move |_| [("__e", HostValue::from(e.as_str()))])
        .limits(Limits {
            timeout_ms: Some(PLAZO_MS),
            clock: Clock::ThreadCpu,
            max_heap_bytes: Some(MEMORIA),
            max_result_bytes: Some(RESPUESTA),
            max_output_bytes: Some(4 * 1024),
            ..Limits::default()
        })
        // En este hilo: así el tiempo de procesador es el suyo.
        .offload(false)
        .execute(programa);
    match salida.result {
        // Un texto con emojis puede venir en UTF-16: `as_str` no lo daría.
        Ok(Data::String(t)) => match serde_json::from_str::<Value>(&t.to_string_lossy()) {
            Ok(r) => json!({"r": r}),
            Err(_) => sin_forma(),
        },
        Ok(_) => sin_forma(),
        Err(d) => fallo(&d),
    }
}

fn sin_forma() -> Value {
    json!({"error": {"clase": "forma", "texto": "haz no devuelve un objeto"}})
}

/// El fallo, con la línea contada desde el principio de su código.
fn fallo(d: &Diagnostic) -> Value {
    let clase = d.kind.to_string();
    let dicho = d.message_lossy();
    let primera = dicho.lines().next().unwrap_or_default();
    let linea = d
        .location
        .map(|(l, _)| l.saturating_sub(1))
        .filter(|l| *l > 0);
    json!({"error": {"clase": clase, "texto": primera, "linea": linea}})
}

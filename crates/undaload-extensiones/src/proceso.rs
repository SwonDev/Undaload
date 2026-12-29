//! El proceso de una extensión. No puede leer un archivo, ni salir a ninguna red, ni lanzar otro programa, ni saber cómo
//! se llama este Mac: solo lee por una tubería y escribe por otra. Si tarda o engorda, se mata; la app sigue.

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use undaload_idioma::{t, tf};

use crate::ficha::Extension;
use crate::trato::Entrada;

/// Se parte de no dejar nada, como con lo que lee páginas (`undaload-ojos`). `(literal "/")` es solo la lista de lo que
/// hay en la raíz, que hace falta para arrancar.
const REGLAS: &str = "(version 1)(deny default)\
    (allow process-exec* (literal (param \"PROGRAMA\")))\
    (allow sysctl-read)(deny sysctl-read (sysctl-name \"kern.hostname\"))\
    (allow file-read-metadata)(deny file-read-metadata (subpath \"/Users\") (subpath \"/Volumes\") (subpath \"/Applications\"))\
    (allow file-read-metadata (literal (param \"PROGRAMA\")) (path-ancestors (param \"PROGRAMA\")))\
    (allow file-read-data (literal (param \"PROGRAMA\")) (literal \"/\") (subpath \"/usr/lib\")\
     (literal \"/dev/null\") (literal \"/dev/random\") (literal \"/dev/urandom\"))\
    (allow file-write-data (literal \"/dev/null\"))";

/// Lo que se espera a que arranque: con el Mac muy cargado, el sistema tarda.
const ARRANCAR: Duration = Duration::from_secs(10);
/// Lo que se espera a una respuesta. El intérprete se para solo mucho antes, a los 250 ms de procesador; menos dentro de
/// una expresión regular, que no mira el reloj: para eso está este tope.
const CONTESTAR: Duration = Duration::from_secs(2);
/// Cada cuánto se mira lo que ocupa mientras se espera. Lo corriente es que conteste antes de la primera; al ordenar tres
/// millones de números, el intérprete tarda 0,2 s en ver que se pasa y para entonces va por 300 MB.
const MIRAR: Duration = Duration::from_millis(10);
/// Lo que puede ocupar el proceso entero.
const MEMORIA: u64 = 96 << 20;
/// Lo que puede medir una línea que llega de él.
const LINEA: u64 = 512 * 1024;

/// Dónde está el programa que las ejecuta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programa(PathBuf);

impl Programa {
    /// El que va dentro de la app, al lado de su ejecutable.
    #[must_use]
    pub fn de_la_app() -> Option<Self> {
        let aqui = std::env::current_exe().ok()?;
        Self::en(&aqui.with_file_name("undaload-extension"))
    }

    /// Uno concreto, si está.
    #[must_use]
    pub fn en(ruta: &Path) -> Option<Self> {
        // Las reglas comparan rutas sin enlaces simbólicos.
        let ruta = ruta.canonicalize().ok()?;
        ruta.is_file().then_some(Self(ruta))
    }

    fn orden(&self) -> Command {
        let mut suyo = OsString::from("PROGRAMA=");
        suyo.push(&self.0);
        let mut orden = Command::new("/usr/bin/sandbox-exec");
        orden
            .arg("-D")
            .arg(suyo)
            .args(["-p", REGLAS])
            .arg(&self.0)
            .env_clear()
            .env("TZ", "UTC")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0);
        orden
    }
}

/// Por qué no ha contestado bien.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// El programa no arranca: no es culpa de la extensión.
    NoArranca,
    /// Su código no se entiende o falla, y en qué línea.
    Codigo(String, Option<u64>),
    /// Se pasa de tiempo.
    Tarda,
    /// Se pasa de memoria.
    Ocupa,
    /// Se ha cerrado a medias.
    SeCierra,
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            Self::NoArranca => t!("Ahora no se pueden ejecutar extensiones").to_owned(),
            Self::Codigo(que, Some(linea)) => tf!("{que} (línea {linea})"),
            Self::Codigo(que, None) => que.clone(),
            Self::Tarda => t!("tarda demasiado: no acaba nunca o da demasiadas vueltas").to_owned(),
            Self::Ocupa => t!("gasta demasiada memoria").to_owned(),
            Self::SeCierra => t!("se cierra sin contestar").to_owned(),
        })
    }
}

impl std::error::Error for Fallo {}

/// Una extensión en marcha. Al soltarla se acaba con su proceso.
#[derive(Debug)]
pub struct Encerrada {
    hijo: Child,
    entrada: Option<ChildStdin>,
    llega: Receiver<String>,
    /// La última vez que se le habló: quien la tenga la suelta si lleva un rato sin uso.
    pub ultima: Instant,
}

impl Encerrada {
    /// La arranca y le da su código.
    ///
    /// # Errors
    /// Si no arranca o su código no se entiende.
    pub fn nueva(programa: &Programa, x: &Extension) -> Result<Self, Fallo> {
        let mut hijo = programa.orden().spawn().map_err(|_| Fallo::NoArranca)?;
        let (entrada, salida) = (hijo.stdin.take(), hijo.stdout.take());
        let (manda, llega) = sync_channel(1);
        if let Some(salida) = salida {
            // Leer se queda parado: va en su hilo, que acaba al cerrarse la tubería.
            std::thread::spawn(move || {
                let mut salida = BufReader::new(salida);
                loop {
                    let mut l = String::new();
                    let leidos = salida.by_ref().take(LINEA).read_line(&mut l);
                    if !matches!(leidos, Ok(1..)) || !l.ends_with('\n') || manda.send(l).is_err() {
                        return;
                    }
                }
            });
        }
        let mut suya = Self {
            hijo,
            entrada,
            llega,
            ultima: Instant::now(),
        };
        let r = suya.decir(&json!(x.codigo), ARRANCAR);
        match r {
            Ok(v) if v.get("listo").is_some() => Ok(suya),
            Ok(_) | Err(Fallo::SeCierra | Fallo::Tarda) => Err(Fallo::NoArranca),
            Err(e) => Err(e),
        }
    }

    /// Una llamada a `haz`.
    ///
    /// # Errors
    /// Lo que le haya pasado. Tras [`Fallo::Tarda`], [`Fallo::Ocupa`] o [`Fallo::SeCierra`] ya no vale: hay que arrancar otra.
    pub fn llamar(&mut self, e: &Entrada) -> Result<Value, Fallo> {
        let e = serde_json::to_value(e).map_err(|_| Fallo::SeCierra)?;
        let mut v = self.decir(&e, CONTESTAR)?;
        Ok(v.get_mut("r").map(Value::take).unwrap_or_default())
    }

    fn decir(&mut self, que: &Value, espera: Duration) -> Result<Value, Fallo> {
        self.ultima = Instant::now();
        let hecho = self.pedir(que, espera);
        if matches!(hecho, Err(Fallo::Tarda | Fallo::Ocupa | Fallo::SeCierra)) {
            self.matar();
        }
        hecho
    }

    fn pedir(&mut self, que: &Value, espera: Duration) -> Result<Value, Fallo> {
        let entrada = self.entrada.as_mut().ok_or(Fallo::SeCierra)?;
        // Cabe en la tubería o el programa la está leyendo: no escribe hasta haberla leído entera.
        writeln!(entrada, "{que}")
            .and_then(|()| entrada.flush())
            .map_err(|_| Fallo::SeCierra)?;
        let hasta = Instant::now() + espera;
        let l = loop {
            match self.llega.recv_timeout(MIRAR) {
                Ok(l) => break l,
                Err(RecvTimeoutError::Disconnected) => return Err(Fallo::SeCierra),
                Err(RecvTimeoutError::Timeout) if self.ocupa() > MEMORIA => {
                    return Err(Fallo::Ocupa);
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() >= hasta => {
                    return Err(Fallo::Tarda);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        let v: Value = serde_json::from_str(&l).map_err(|_| Fallo::SeCierra)?;
        match v.get("error") {
            None => Ok(v),
            Some(e) => Err(de_dentro(e)),
        }
    }

    /// Los bytes que ocupa ahora.
    #[must_use]
    pub fn ocupa(&self) -> u64 {
        let Ok(pid) = i32::try_from(self.hijo.id()) else {
            return 0;
        };
        // SAFETY: es una tabla de números, y todo ceros es un valor suyo.
        let mut uso: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: con esa versión escribe una `rusage_info_v4`, que es lo que hay ahí.
        let mal =
            unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut uso).cast()) };
        if mal == 0 { uso.ri_phys_footprint } else { 0 }
    }

    fn matar(&mut self) {
        self.entrada = None;
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
    }
}

impl Drop for Encerrada {
    fn drop(&mut self) {
        self.matar();
    }
}

/// Lo que cuenta el programa, con palabras de la app cuando es un tope. Lo demás es el fallo de JavaScript, que sirve a
/// quien la escribe.
fn de_dentro(e: &Value) -> Fallo {
    let dicho = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default();
    let clase = dicho("clase");
    if clase.contains("Timeout")
        || clase.contains("SliceExceeded")
        || clase.contains("StepExceeded")
    {
        return Fallo::Tarda;
    }
    if clase.contains("LimitExceeded") {
        return Fallo::Ocupa;
    }
    let texto = crate::ficha::a_la_vista(dicho("texto"), 300);
    Fallo::Codigo(texto, e.get("linea").and_then(Value::as_u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_extension_no_usa_los_permisos_de_la_app() {
        let intenta = undaload_encierro::intenta::Intenta::nuevo();
        let programa = Programa::en(intenta.programa()).expect("está");
        let sale = programa.orden().arg(intenta.a_quien()).output();
        let sale = sale.expect("arranca");
        let dice = String::from_utf8_lossy(&sale.stdout);
        assert_eq!(undaload_encierro::intenta::lo_que_puede(&dice), [""; 0]);
    }
}

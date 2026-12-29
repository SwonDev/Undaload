//! Mirar imágenes con Vision, de macOS, en un proceso suyo y encerrado como el [lector](crate::lector).
//!
//! Vision carga sus modelos la primera vez y ya no los suelta: dentro de la app eran cien megas mientras miraba y
//! cincuenta para siempre. Aquí se van con el proceso, que se cierra solo a los diez segundos de no tener nada que
//! mirar. Arrancarlo cuesta medio segundo y cada imagen, unas centésimas, así que no se cierra entre una y otra.
//!
//! Solo la app lo usa ([`en_otro_proceso`]). Sin él, o si no se puede, se mira aquí mismo: sale igual.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_estampas::{Mirada, Zona};
use undaload_sistema::caja::{Caja, Permisos};

/// Argumento con el que se arranca.
pub(crate) const ARGUMENTO: &str = "--mira-imagenes";
/// Lado mayor que se le da.
const LADO: usize = 8_192;
/// Lo más que ocupa lo que dice de una imagen, sin contar la figura.
const MAX_DICHO: usize = 1 << 20;
/// La primera vez macOS prepara los modelos.
const PLAZO: Duration = Duration::from_secs(180);
/// Sin nada que mirar en este rato, se cierra.
const OCIOSO: Duration = Duration::from_secs(10);
/// Si no arranca o se cae tantas veces seguidas, no se insiste.
const INTENTOS: u8 = 3;

/// Qué se quiere saber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Que {
    Mirar = 0,
    Reconocer = 1,
}

/// Lo que contesta. Detrás va la figura, un byte por punto.
#[derive(Default, Serialize, Deserialize)]
struct Dicho {
    caras: Vec<Zona>,
    letras: Vec<Zona>,
    llama: Vec<Zona>,
    figura: Option<(usize, usize)>,
    cosas: Vec<String>,
}

struct Ayudante {
    proceso: Child,
    entrada: ChildStdin,
    contesta: Receiver<(Dicho, Vec<u8>)>,
    ultima: Instant,
}

impl Drop for Ayudante {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}

static AYUDANTE: Mutex<Option<Ayudante>> = Mutex::new(None);
/// Las veces que puede fallar todavía. A cero se mira en este proceso.
static QUEDAN: AtomicU8 = AtomicU8::new(0);

/// Desde ahora se mira en otro proceso, que es este mismo programa. Lo dice la app al arrancar: las pruebas y las
/// capturas son otros programas.
pub fn en_otro_proceso() {
    QUEDAN.store(INTENTOS, Ordering::Relaxed);
}

/// Lo que se ve en una imagen RGBA. Espera a que acabe: fuera del hilo de la interfaz.
#[must_use]
pub fn mirar(ancho: usize, alto: usize, rgba: &[u8]) -> Mirada {
    let Some((dicho, figura)) = pedir(Que::Mirar, ancho, alto, rgba) else {
        return undaload_estampas::mirar(ancho, alto, rgba);
    };
    Mirada {
        caras: dicho.caras,
        letras: dicho.letras,
        llama: dicho.llama,
        figura: dicho.figura.map(|(w, h)| (w, h, figura)),
    }
}

/// Qué cosas se reconocen en una imagen RGBA, como [`undaload_estampas::que_se_ve`]. Espera a que acabe.
#[must_use]
pub fn que_se_ve(ancho: usize, alto: usize, rgba: &[u8]) -> Vec<String> {
    pedir(Que::Reconocer, ancho, alto, rgba).map_or_else(
        || undaload_estampas::que_se_ve(ancho, alto, rgba),
        |(dicho, _)| dicho.cosas,
    )
}

/// Se lo pregunta al otro proceso. Nada si no lo hay o ha fallado: entonces se mira aquí.
fn pedir(que: Que, ancho: usize, alto: usize, rgba: &[u8]) -> Option<(Dicho, Vec<u8>)> {
    let cabe = (1..=LADO).contains(&ancho) && (1..=LADO).contains(&alto);
    if !cabe || rgba.len() != ancho * alto * 4 || QUEDAN.load(Ordering::Relaxed) == 0 {
        return None;
    }
    // Vision mira de una en una de todas formas.
    let mut ayudante = AYUDANTE.lock().unwrap_or_else(PoisonError::into_inner);
    // Mientras se esperaba el turno ha podido fallar el último intento.
    if QUEDAN.load(Ordering::Relaxed) == 0 {
        return None;
    }
    if ayudante.is_none() {
        *ayudante = std::env::current_exe().ok().and_then(|p| arrancar(&p));
    }
    let contesta = ayudante
        .as_mut()
        .and_then(|a| preguntar(a, que, ancho, alto, rgba));
    if contesta.is_some() {
        QUEDAN.store(INTENTOS, Ordering::Relaxed);
    } else {
        *ayudante = None;
        QUEDAN.fetch_sub(1, Ordering::Relaxed);
    }
    contesta
}

fn preguntar(
    a: &mut Ayudante,
    que: Que,
    ancho: usize,
    alto: usize,
    rgba: &[u8],
) -> Option<(Dicho, Vec<u8>)> {
    a.entrada.write_all(&[que as u8]).ok()?;
    for lado in [ancho, alto] {
        let lado = u32::try_from(lado).ok()?;
        a.entrada.write_all(&lado.to_le_bytes()).ok()?;
    }
    a.entrada.write_all(rgba).ok()?;
    a.entrada.flush().ok()?;
    let contesta = a.contesta.recv_timeout(PLAZO).ok()?;
    a.ultima = Instant::now();
    Some(contesta)
}

fn arrancar(programa: &Path) -> Option<Ayudante> {
    let caches = crate::lector::caches(programa);
    let escribe: Vec<&Path> = caches.iter().map(PathBuf::as_path).collect();
    let caja = Caja {
        programa,
        // macOS mira qué hay al lado del programa para saber de qué app es.
        lee: programa.parent(),
        escribe: None,
        puerto: None,
    };
    let permisos = Permisos {
        escribe: &escribe,
        ..Permisos::default()
    };
    let mut proceso = caja
        .orden_con(&permisos)
        .ok()?
        .arg(ARGUMENTO)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (Some(entrada), Some(mut salida)) = (proceso.stdin.take(), proceso.stdout.take()) else {
        let _ = proceso.kill();
        let _ = proceso.wait();
        return None;
    };
    let (contar, contesta) = channel();
    let lee = std::thread::Builder::new()
        .name("ojos".into())
        .spawn(move || {
            while let Some(dicho) = leer_dicho(&mut salida) {
                if contar.send(dicho).is_err() {
                    break;
                }
            }
        });
    let ayudante = Ayudante {
        proceso,
        entrada,
        contesta,
        ultima: Instant::now(),
    };
    let cierra = std::thread::Builder::new()
        .name("ojos ociosos".into())
        .spawn(cerrar_si_no_se_usa);
    (lee.is_ok() && cierra.is_ok()).then_some(ayudante)
}

/// Uno por proceso arrancado: acaba cuando lo cierra, o si ya no está.
fn cerrar_si_no_se_usa() {
    let mut espera = OCIOSO;
    loop {
        std::thread::sleep(espera);
        let mut ayudante = AYUDANTE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(a) = ayudante.as_ref() else { return };
        let lleva = a.ultima.elapsed();
        if lleva >= OCIOSO {
            *ayudante = None;
            return;
        }
        espera = OCIOSO - lleva;
    }
}

fn leer_dicho(de: &mut impl Read) -> Option<(Dicho, Vec<u8>)> {
    let mide = leer_numero(de)?;
    if mide > MAX_DICHO {
        return None;
    }
    let mut dicho = vec![0; mide];
    de.read_exact(&mut dicho).ok()?;
    let dicho: Dicho = serde_json::from_slice(&dicho).ok()?;
    let (w, h) = dicho.figura.unwrap_or_default();
    if w > LADO || h > LADO {
        return None;
    }
    let mut figura = vec![0; w * h];
    de.read_exact(&mut figura).ok()?;
    Some((dicho, figura))
}

fn leer_numero(de: &mut impl Read) -> Option<usize> {
    let mut b = [0; 4];
    de.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b) as usize)
}

/// Si a este proceso le toca mirar, mira hasta que le cierren la entrada y devuelve con qué código salir.
pub(crate) fn atender() -> Option<i32> {
    if std::env::args_os().nth(1)? != ARGUMENTO {
        return None;
    }
    let (mut entrada, mut salida) = (std::io::stdin().lock(), std::io::stdout().lock());
    while contestar(&mut entrada, &mut salida).is_some() {}
    Some(0)
}

/// Mira una y contesta. Nada cuando no hay más.
fn contestar(entrada: &mut impl Read, salida: &mut impl Write) -> Option<()> {
    let mut que = [0];
    entrada.read_exact(&mut que).ok()?;
    let (ancho, alto) = (leer_numero(entrada)?, leer_numero(entrada)?);
    if !(1..=LADO).contains(&ancho) || !(1..=LADO).contains(&alto) {
        return None;
    }
    let mut rgba = vec![0; ancho * alto * 4];
    entrada.read_exact(&mut rgba).ok()?;
    let mut figura = Vec::new();
    let dicho = if que == [Que::Reconocer as u8] {
        Dicho {
            cosas: undaload_estampas::que_se_ve(ancho, alto, &rgba),
            ..Dicho::default()
        }
    } else {
        let m = undaload_estampas::mirar(ancho, alto, &rgba);
        // Si no cuadra o no cabe, como si no la hubiera.
        let suya = m
            .figura
            .filter(|(w, h, puntos)| *w <= LADO && *h <= LADO && puntos.len() == w * h);
        let medida = suya.as_ref().map(|(w, h, _)| (*w, *h));
        figura = suya.map(|(_, _, puntos)| puntos).unwrap_or_default();
        Dicho {
            caras: m.caras,
            letras: m.letras,
            llama: m.llama,
            figura: medida,
            ..Dicho::default()
        }
    };
    let dicho = serde_json::to_vec(&dicho).ok()?;
    let mide = u32::try_from(dicho.len()).ok()?;
    salida.write_all(&mide.to_le_bytes()).ok()?;
    salida.write_all(&dicho).ok()?;
    salida.write_all(&figura).ok()?;
    salida.flush().ok()
}

/// ¿Está en marcha el otro proceso? Para las pruebas.
#[doc(hidden)]
#[must_use]
pub fn hay_otro_proceso() -> bool {
    let ayudante = AYUDANTE.lock().unwrap_or_else(PoisonError::into_inner);
    ayudante.is_some()
}

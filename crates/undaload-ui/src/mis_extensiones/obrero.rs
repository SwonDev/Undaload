//! El hilo que habla con las extensiones. Lanzarlas y esperarlas puede tardar, y la ventana no se para por ninguna.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use undaload_extensiones::ensayo::{self, Muestra};
use undaload_extensiones::trato::{Entrada, Salida};
use undaload_extensiones::{Encerrada, Extension, Fallo, Programa};

use super::Noticia;
use crate::runtime::{Buzon, Evento};

/// Procesos a la vez.
const A_LA_VEZ: usize = 4;
/// Lo que se deja en marcha una que no se usa.
const SIN_USO: Duration = Duration::from_secs(30);

pub(super) enum Pide {
    /// Una llamada: cuál, su código, de qué fila es y lo que recibe.
    Llama(String, Arc<Extension>, String, Box<Entrada>),
    /// Que se cierre: se ha apagado, quitado o cambiado.
    Fuera(String),
}

/// Lo pone en marcha. Sin nada que hacer está parado, y sin ningún proceso abierto no se despierta.
pub(super) fn empezar(buzon: Buzon) -> Sender<Pide> {
    let (manda, llega) = channel();
    std::thread::spawn(move || trabajar(&llega, &buzon));
    manda
}

fn trabajar(llega: &Receiver<Pide>, buzon: &Buzon) {
    let mut vivas: HashMap<String, Encerrada> = HashMap::new();
    loop {
        let pide = if vivas.is_empty() {
            llega.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            llega.recv_timeout(SIN_USO)
        };
        match pide {
            Ok(Pide::Llama(id, x, fila, e)) => {
                let hecho = llamar(&mut vivas, &id, &x, &e);
                let noticia = Noticia::Dice(id, fila, hecho);
                buzon.enviar(Evento::Extension(Box::new(noticia)));
            }
            Ok(Pide::Fuera(id)) => {
                vivas.remove(&id);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        vivas.retain(|_, v| v.ultima.elapsed() < SIN_USO);
    }
}

fn llamar(
    vivas: &mut HashMap<String, Encerrada>,
    id: &str,
    x: &Extension,
    e: &Entrada,
) -> Result<Salida, (String, bool)> {
    if !vivas.contains_key(id) {
        if vivas.len() >= A_LA_VEZ {
            let vieja = vivas.iter().min_by_key(|(_, v)| v.ultima);
            if let Some(vieja) = vieja.map(|(id, _)| id.clone()) {
                vivas.remove(&vieja);
            }
        }
        let nueva = encerrar(x).map_err(de_quien_es)?;
        vivas.insert(id.to_owned(), nueva);
    }
    let Some(viva) = vivas.get_mut(id) else {
        return Err((Fallo::NoArranca.to_string(), false));
    };
    match viva.llamar(e) {
        Ok(v) => Salida::leer(&x.ficha, e, v).map_err(|m| (m, true)),
        Err(f) => {
            if matches!(f, Fallo::Tarda | Fallo::Ocupa | Fallo::SeCierra) {
                vivas.remove(id);
            }
            Err((f.to_string(), true))
        }
    }
}

pub(super) fn encerrar(x: &Extension) -> Result<Encerrada, Fallo> {
    let programa = programa().ok_or(Fallo::NoArranca)?;
    Encerrada::nueva(&programa, x)
}

/// Un fallo, y si es culpa de ella.
pub(super) fn de_quien_es(f: Fallo) -> (String, bool) {
    let suyo = f != Fallo::NoArranca;
    (f.to_string(), suyo)
}

/// El de la app. En las pruebas, el que se haya compilado aparte.
fn programa() -> Option<Programa> {
    #[cfg(any(test, debug_assertions))]
    if let Some(ruta) = std::env::var_os("UNDALOAD_EXTENSION") {
        return Programa::en(std::path::Path::new(&ruta));
    }
    Programa::de_la_app()
}

/// La prueba entera, con datos de mentira.
pub(super) fn ensayar(x: &Extension) -> Result<Vec<Muestra>, String> {
    let mut viva = encerrar(x).map_err(|f| f.to_string())?;
    ensayo::probar(x, |e| viva.llamar(e))
}

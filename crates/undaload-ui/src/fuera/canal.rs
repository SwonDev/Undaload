//! El canal por el que hablan con la app sus piezas de fuera: en 127.0.0.1, con un puerto y una clave nuevos en
//! cada arranque, apuntados en una carpeta que solo lee la persona. Una línea de JSON de ida y otra de vuelta.
//!
//! Una web puede llamar a un puerto de este Mac, pero no leer la clave: a quien no la da no se le contesta
//! nada, ni que aquí hay alguien.

use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, oneshot};

use super::quien::Pieza;
use super::{Orden, Respuesta};
use crate::runtime::{Buzon, Evento};

/// Lo que cabe en una petición: cien enlaces largos.
const MAXIMO: u64 = 256 << 10;
/// Lo que se espera a que digan qué quieren, y a que la app conteste: menos que ellas.
const PLAZO_PEDIR: Duration = Duration::from_secs(5);
const PLAZO_CONTESTAR: Duration = Duration::from_secs(18);
const A_LA_VEZ: usize = 8;

/// Algo que han pedido desde fuera, con el sitio donde contestar.
#[derive(Debug)]
pub struct Pedido {
    pub orden: Orden,
    pub vuelta: oneshot::Sender<Respuesta>,
}

#[derive(Serialize)]
struct Direccion<'a> {
    puerto: u16,
    clave: &'a str,
}

/// Dice qué pieza habla desde el puerto `suyo` con el `nuestro`.
pub type Portero = fn(suyo: u16, nuestro: u16) -> Result<Pieza, &'static str>;

/// El canal abierto. Al soltarlo se cierra y se borra dónde estaba.
#[derive(Debug)]
pub struct Canal {
    donde: PathBuf,
    tarea: tokio::task::JoinHandle<()>,
}

impl Drop for Canal {
    fn drop(&mut self) {
        self.tarea.abort();
        let _ = std::fs::remove_file(&self.donde);
    }
}

/// Crea la carpeta que leen las piezas, solo para la persona.
pub(super) fn carpeta(ruta: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(ruta)
}

/// Abre el canal y apunta en `carpeta` cómo encontrarlo.
///
/// # Errors
/// Si no hay puerto o no se puede escribir.
pub(super) fn abrir(
    hilos: &tokio::runtime::Handle,
    carpeta: &Path,
    buzon: Buzon,
    portero: Portero,
) -> std::io::Result<Canal> {
    let _dentro = hilos.enter();
    let escucha = std::net::TcpListener::bind("127.0.0.1:0")?;
    escucha.set_nonblocking(true)?;
    let escucha = TcpListener::from_std(escucha)?;
    let puerto = escucha.local_addr()?.port();
    let clave = clave_nueva()?;
    let donde = carpeta.join("canal.json");
    // Lo de un arranque que acabó mal: de no quitarlo, conservaría sus permisos.
    let _ = std::fs::remove_file(&donde);
    let aparte = carpeta.join(format!("canal.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&aparte);
    let mut archivo = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&aparte)?;
    archivo.write_all(&serde_json::to_vec(&Direccion {
        puerto,
        clave: &clave,
    })?)?;
    std::fs::rename(&aparte, &donde)?;
    let clave: Arc<str> = clave.into();
    let sitio = Arc::new(Semaphore::new(A_LA_VEZ));
    let tarea = hilos.spawn(async move {
        loop {
            let Ok(turno) = sitio.clone().acquire_owned().await else {
                return;
            };
            let Ok((conexion, quien)) = escucha.accept().await else {
                // Sin descriptores libres, volver a intentarlo ya no serviría de nada.
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let (clave, buzon) = (clave.clone(), buzon.clone());
            tokio::spawn(async move {
                let _turno = turno;
                atender(conexion, quien.port(), puerto, &clave, &buzon, portero).await;
            });
        }
    });
    Ok(Canal { donde, tarea })
}

async fn atender(
    mut conexion: TcpStream,
    suyo: u16,
    nuestro: u16,
    clave: &str,
    buzon: &Buzon,
    portero: Portero,
) {
    let (lee, mut escribe) = conexion.split();
    let mut linea = Vec::new();
    let mut lector = BufReader::new(lee.take(MAXIMO));
    let leida = tokio::time::timeout(PLAZO_PEDIR, lector.read_until(b'\n', &mut linea)).await;
    if !matches!(leida, Ok(Ok(n)) if n > 0) || linea.last() != Some(&b'\n') {
        return;
    }
    // La clave se mira aparte: a quien la trae se le puede decir que no se entiende lo que pide.
    let Ok(crudo) = serde_json::from_slice::<serde_json::Value>(&linea) else {
        return;
    };
    let suya = crudo.get("clave").and_then(serde_json::Value::as_str);
    if !suya.is_some_and(|s| iguales(s.as_bytes(), clave.as_bytes())) {
        return;
    }
    let pieza = tokio::task::spawn_blocking(move || portero(suyo, nuestro)).await;
    let orden = crudo.get("orden").map(Orden::deserialize);
    let respuesta = match pieza {
        Ok(Ok(pieza)) => match orden {
            Some(Ok(orden)) if orden.la_puede_dar(pieza) => preguntar(buzon, orden).await,
            _ => Respuesta::no(t!("Undaload no entiende lo que se le pide")),
        },
        otro => {
            let motivo = otro.map_or(t!("no se ha podido mirar"), |p| p.err().unwrap_or_default());
            undaload_sistema::diario::anotar("canal", motivo);
            return;
        }
    };
    if let Ok(mut vuelta) = serde_json::to_vec(&respuesta) {
        vuelta.push(b'\n');
        let _ = tokio::time::timeout(PLAZO_PEDIR, escribe.write_all(&vuelta)).await;
    }
}

async fn preguntar(buzon: &Buzon, orden: Orden) -> Respuesta {
    let plazo = match orden {
        Orden::Ofrecer { .. } => super::oferta::PLAZO,
        _ => PLAZO_CONTESTAR,
    };
    let (vuelta, espera) = oneshot::channel();
    buzon.enviar(Evento::Fuera(Pedido { orden, vuelta }));
    match tokio::time::timeout(plazo, espera).await {
        Ok(Ok(respuesta)) => respuesta,
        _ => Respuesta::no(t!(
            "Undaload aún está arrancando: prueba otra vez en un momento"
        )),
    }
}

/// Tarda lo mismo se parezcan o no.
fn iguales(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn clave_nueva() -> std::io::Result<String> {
    use std::fmt::Write as _;
    let mut azar = [0_u8; 32];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut azar)?;
    Ok(azar.iter().fold(String::new(), |mut t, b| {
        let _ = write!(t, "{b:02x}");
        t
    }))
}

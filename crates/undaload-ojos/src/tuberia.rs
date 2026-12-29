//! Hablar con Blood: mensajes de JSON acabados en cero, por dos tuberías. Es el protocolo de las herramientas de Chrome.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, ChildStdout};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::jaula;

/// Lo más que mide un mensaje suyo. Con más, no es de fiar.
const MAX_MENSAJE: usize = 16 * 1024 * 1024;
/// Lo más que puede ocupar con los procesos de sus páginas. Con las sesenta páginas de prueba no pasó de 540.
const MAX_MEMORIA: u64 = 900 * 1024 * 1024;
const ENTRE_MIRADAS: Duration = Duration::from_millis(250);

/// Algo que cuenta sin que se le pregunte.
#[derive(Debug)]
pub(crate) struct Suceso {
    pub que: String,
    pub sesion: String,
    pub datos: Value,
}

/// No contesta, o ha dicho que no.
#[derive(Debug)]
pub(crate) struct Mudo;

type Esperan = Mutex<HashMap<u64, oneshot::Sender<Result<Value, Mudo>>>>;

struct Hilo {
    esperan: Esperan,
    sucesos: Mutex<Option<mpsc::UnboundedSender<Suceso>>>,
    vive: AtomicBool,
}

impl Hilo {
    fn cortar(&self) {
        self.vive.store(false, Ordering::Release);
        self.esperan
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.sucesos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    fn repartir(&self, mensaje: &[u8]) -> Option<()> {
        let mut m: Value = serde_json::from_slice(mensaje).ok()?;
        if let Some(id) = m["id"].as_u64() {
            let espera = self
                .esperan
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            let dicho = match m.get_mut("result") {
                Some(r) => Ok(r.take()),
                None => Err(Mudo),
            };
            // Quien preguntaba puede haberse ido.
            let _ = espera.map(|e| e.send(dicho));
            return Some(());
        }
        let suceso = Suceso {
            que: m["method"].as_str()?.to_owned(),
            sesion: m["sessionId"].as_str().unwrap_or_default().to_owned(),
            datos: m["params"].take(),
        };
        let sucesos = self.sucesos.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = sucesos.as_ref().map(|s| s.send(suceso));
        Some(())
    }
}

/// Uno en marcha. Al soltarlo mueren él y los procesos de sus páginas.
pub(crate) struct Blood {
    hilo: Arc<Hilo>,
    manda: mpsc::UnboundedSender<Vec<u8>>,
    siguiente: AtomicU64,
    grupo: i32,
    tareas: [AbortHandle; 3],
    _proceso: Child,
}

impl Drop for Blood {
    fn drop(&mut self) {
        jaula::matar(self.grupo);
        self.tareas.iter().for_each(AbortHandle::abort);
    }
}

impl Blood {
    pub fn arrancar(programa: &Path, letras: Option<&Path>, idioma: &str) -> io::Result<Self> {
        let mut orden = tokio::process::Command::from(jaula::orden(programa, letras, idioma)?);
        let mut proceso = orden.kill_on_drop(true).spawn()?;
        let grupo = proceso
            .id()
            .and_then(|p| i32::try_from(p).ok())
            .ok_or(io::ErrorKind::NotFound)?;
        let (Some(mut escribe), Some(lee)) = (proceso.stdin.take(), proceso.stdout.take()) else {
            jaula::matar(grupo);
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let hilo = Arc::new(Hilo {
            esperan: Mutex::default(),
            sucesos: Mutex::default(),
            vive: AtomicBool::new(true),
        });
        let (manda, mut mandan) = mpsc::unbounded_channel::<Vec<u8>>();
        let escritor = tokio::spawn(async move {
            while let Some(m) = mandan.recv().await {
                if escribe.write_all(&m).await.is_err() {
                    return;
                }
            }
        });
        let suyo = hilo.clone();
        let lector = tokio::spawn(async move {
            escuchar(lee, &suyo).await;
            suyo.cortar();
            jaula::matar(grupo);
        });
        let suyo = hilo.clone();
        let vigia = tokio::spawn(async move {
            while suyo.vive.load(Ordering::Acquire) {
                if jaula::ocupa(grupo) > MAX_MEMORIA {
                    suyo.cortar();
                    jaula::matar(grupo);
                }
                tokio::time::sleep(ENTRE_MIRADAS).await;
            }
        });
        Ok(Self {
            hilo,
            manda,
            siguiente: AtomicU64::new(1),
            grupo,
            tareas: [
                escritor.abort_handle(),
                lector.abort_handle(),
                vigia.abort_handle(),
            ],
            _proceso: proceso,
        })
    }

    pub fn vive(&self) -> bool {
        self.hilo.vive.load(Ordering::Acquire)
    }

    /// Desde ahora lo que cuente llega aquí. Lo de quien escuchaba antes se acaba.
    pub fn escuchar(&self) -> mpsc::UnboundedReceiver<Suceso> {
        let (manda, llega) = mpsc::unbounded_channel();
        let mut sucesos = self
            .hilo
            .sucesos
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *sucesos = self.vive().then_some(manda);
        llega
    }

    /// Le manda algo sin esperar a que conteste.
    pub fn mandar(&self, que: &str, sesion: &str, con: &Value) -> u64 {
        let id = self.siguiente.fetch_add(1, Ordering::Relaxed);
        let mut m = json!({"id": id, "method": que, "params": con});
        if !sesion.is_empty() {
            m["sessionId"] = json!(sesion);
        }
        let mut bytes = m.to_string().into_bytes();
        bytes.push(0);
        // Si ya no hay nadie, lo dice `vive`.
        let _ = self.manda.send(bytes);
        id
    }

    /// Se lo manda y espera la respuesta.
    pub async fn pedir(&self, que: &str, sesion: &str, con: &Value) -> Result<Value, Mudo> {
        let (contesta, espera) = oneshot::channel();
        {
            // Con el candado echado no puede llegar la respuesta antes de apuntar quién la espera.
            let mut esperan = self
                .hilo
                .esperan
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !self.vive() {
                return Err(Mudo);
            }
            esperan.insert(self.mandar(que, sesion, con), contesta);
        }
        espera.await.map_err(|_| Mudo)?
    }
}

/// Lee hasta que se calla, o hasta que manda algo que no cabe.
async fn escuchar(mut lee: ChildStdout, hilo: &Hilo) {
    let mut junto: Vec<u8> = Vec::new();
    let mut trozo = vec![0_u8; 64 * 1024];
    loop {
        let Ok(n @ 1..) = lee.read(&mut trozo).await else {
            return;
        };
        let mut nuevo = &trozo[..n];
        while let Some(fin) = nuevo.iter().position(|b| *b == 0) {
            junto.extend_from_slice(&nuevo[..fin]);
            if hilo.repartir(&junto).is_none() {
                return;
            }
            junto.clear();
            nuevo = &nuevo[fin + 1..];
        }
        junto.extend_from_slice(nuevo);
        if junto.len() > MAX_MENSAJE {
            return;
        }
    }
}

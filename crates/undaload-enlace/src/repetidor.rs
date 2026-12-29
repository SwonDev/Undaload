//! Oír y escribir en una sala por varios repetidores a la vez. Con que uno funcione, los dos se encuentran.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::{broadcast, mpsc, watch};
use tokio_tungstenite::client_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::llave::{De, Llave};
use crate::nostr::{self, Dicho, Firma, TOPE};
use crate::{Camino, Hilo};

const PLAZO: Duration = Duration::from_secs(6);
/// Se le habla de vez en cuando: el router olvida una conexión callada.
const LATIDO: Duration = Duration::from_secs(45);
/// Lo que se espera a tenerlos todos antes de conformarse con los que haya.
const PACIENCIA: Duration = Duration::from_secs(3);
const OTRA_VEZ: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];
/// Los últimos que se recuerdan, para no hacer caso dos veces al mismo: llega por cada repetidor.
const RECUERDA: usize = 64;

pub(crate) struct Sala {
    puestos: Vec<Puesto>,
    dice: broadcast::Sender<String>,
    llave: Arc<Llave>,
}

struct Puesto {
    servidor: String,
    /// Ha demostrado que pasa los mensajes.
    va: watch::Receiver<bool>,
    corte: CancellationToken,
}

fn ahora() -> u64 {
    let hoy = SystemTime::now().duration_since(UNIX_EPOCH);
    hoy.unwrap_or_default().as_secs()
}

/// Lo que comparten los que oyen una sala.
struct Oido {
    llave: Arc<Llave>,
    pide: mpsc::Sender<String>,
    vistos: Mutex<VecDeque<String>>,
}

impl Oido {
    /// Lo que se ha oído, si lo cerró quien tiene el enlace y no se había oído ya.
    async fn oir(&self, cerrado: String) {
        let Some(abierto) = self.llave.abrir(De::Navegador, &cerrado) else {
            return;
        };
        {
            let mut vistos = self.vistos.lock().unwrap_or_else(PoisonError::into_inner);
            if vistos.contains(&cerrado) {
                return;
            }
            if vistos.len() >= RECUERDA {
                vistos.pop_front();
            }
            vistos.push_back(cerrado);
        }
        // Si no da abasto, el navegador volverá a llamar.
        let _ = self.pide.try_send(abierto);
    }
}

impl Sala {
    /// Empieza a oír por todos esos repetidores. Lo que llega abierto sale por `pide`.
    pub fn abrir(
        camino: &Arc<dyn Camino>,
        repetidores: &[String],
        llave: &Arc<Llave>,
        pide: mpsc::Sender<String>,
        corte: &CancellationToken,
    ) -> Self {
        let dice = broadcast::Sender::new(16);
        let oido = Arc::new(Oido {
            llave: llave.clone(),
            pide,
            vistos: Mutex::default(),
        });
        let puestos = repetidores.iter().map(|servidor| {
            let (funciona, va) = watch::channel(false);
            let corte = corte.child_token();
            let puesto = Escucha {
                camino: camino.clone(),
                servidor: servidor.clone(),
                sala: llave.sala(De::Navegador),
                oido: oido.clone(),
                dice: dice.clone(),
                funciona,
            };
            let hasta = corte.clone();
            tokio::spawn(async move {
                tokio::select! {
                    () = hasta.cancelled() => {}
                    () = puesto.siempre() => {}
                }
            });
            Puesto {
                servidor: servidor.clone(),
                va,
                corte,
            }
        });
        Self {
            puestos: puestos.collect(),
            dice,
            llave: llave.clone(),
        }
    }

    /// Espera a que funcionen `cuantos` y suelta los demás. Nada si no queda ninguno por probar.
    pub async fn lista(mut self, cuantos: usize) -> Option<Self> {
        let desde = Instant::now();
        loop {
            let van = self.puestos.iter().filter(|p| *p.va.borrow()).count();
            if van >= cuantos || van > 0 && desde.elapsed() >= PACIENCIA {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let mut quedan = 0;
        self.puestos.retain(|p| {
            let sigue = quedan < cuantos && *p.va.borrow();
            quedan += usize::from(sigue);
            if !sigue {
                p.corte.cancel();
            }
            sigue
        });
        Some(self)
    }

    pub fn buenos(&self) -> Vec<String> {
        self.puestos.iter().map(|p| p.servidor.clone()).collect()
    }

    /// Lo dice por todos.
    pub fn decir(&self, texto: &str) {
        if let Some(cerrado) = self.llave.cerrar(De::Mac, texto) {
            let _ = self.dice.send(cerrado);
        }
    }
}

/// Uno de los repetidores.
struct Escucha {
    camino: Arc<dyn Camino>,
    servidor: String,
    sala: String,
    oido: Arc<Oido>,
    dice: broadcast::Sender<String>,
    funciona: watch::Sender<bool>,
}

impl Escucha {
    async fn siempre(self) {
        let mut veces = 0;
        loop {
            let desde = Instant::now();
            // Por qué se ha ido da igual: se vuelve a llamar.
            let _ = self.una_vez().await;
            self.funciona.send_replace(false);
            if desde.elapsed() > Duration::from_secs(120) {
                veces = 0;
            }
            tokio::time::sleep(OTRA_VEZ[veces.min(OTRA_VEZ.len() - 1)]).await;
            veces += 1;
        }
    }

    async fn una_vez(&self) -> Option<()> {
        let hilo: Box<dyn Hilo> = tokio::time::timeout(PLAZO, self.camino.cifrada(&self.servidor))
            .await
            .ok()?
            .ok()?;
        let como = WebSocketConfig::default()
            .max_message_size(Some(TOPE))
            .max_frame_size(Some(TOPE));
        let saludo =
            client_async_with_config(format!("wss://{}/", self.servidor), hilo, Some(como));
        let (mut ws, _) = tokio::time::timeout(PLAZO, saludo).await.ok()?.ok()?;
        let mut dicen = self.dice.subscribe();
        let firma = Firma::nueva();
        // Una sala de prueba y al azar: si lo que se escribe en ella vuelve, este repetidor sirve.
        let prueba: String = rand::random::<u128>().to_string();
        let ensayo = firma.mensaje(&prueba, "ensayo", ahora())?;
        let oir_prueba = nostr::oir(&prueba).replacen("\"u\"", "\"p\"", 1);
        ws.send(Message::text(nostr::oir(&self.sala))).await.ok()?;
        ws.send(Message::text(oir_prueba)).await.ok()?;
        let sala_del_mac = self.oido.llave.sala(De::Mac);
        let mut oidas = 0;
        let mut late = tokio::time::interval(LATIDO);
        late.tick().await;
        let limite = tokio::time::sleep(PLAZO);
        tokio::pin!(limite);
        loop {
            tokio::select! {
                () = &mut limite, if !*self.funciona.borrow() => return None,
                _ = late.tick() => ws.send(Message::Ping(Vec::new().into())).await.ok()?,
                dicho = dicen.recv() => match dicho {
                    Ok(cerrado) => {
                        let m = firma.mensaje(&sala_del_mac, &cerrado, ahora())?;
                        ws.send(Message::text(m)).await.ok()?;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                },
                llega = ws.next() => {
                    // Los que se mandan solos para seguir vivos se contestan solos.
                    let Message::Text(texto) = llega?.ok()? else { continue };
                    if nostr::leer(&texto, &prueba) == Dicho::Mensaje("ensayo".to_owned()) {
                        self.funciona.send_replace(true);
                        ws.send(Message::text(r#"["CLOSE","p"]"#)).await.ok()?;
                        continue;
                    }
                    match nostr::leer(&texto, &self.sala) {
                        Dicho::Mensaje(cerrado) => self.oido.oir(cerrado).await,
                        Dicho::SeOye => {
                            oidas += 1;
                            // Con las dos salas abiertas ya se puede ver si lo pasa.
                            if oidas == 2 {
                                ws.send(Message::text(ensayo.clone())).await.ok()?;
                            }
                        }
                        Dicho::No => return None,
                        Dicho::Otro => {}
                    }
                }
            }
        }
    }
}

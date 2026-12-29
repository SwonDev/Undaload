//! Lo que se dicen este Mac y el navegador, y darle el archivo.
//!
//! Por los repetidores van dos mensajes, cerrados con la llave del enlace: el navegador propone una conexión y el Mac la
//! acepta. Como dentro va la huella del cifrado de cada uno, quien está en medio no puede ponerse en el lugar de nadie.
//! Lo demás, también el nombre, va ya por la conexión directa.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::punta::{Punta, Suceso};
use crate::repetidor::Sala;
use crate::{Camino, Cosa, DURA, Marcha};

/// Lo que va en cada mensaje del canal. Todos los navegadores admiten más, y ninguno menos.
const TROZO: usize = 16 * 1024;
/// De cuánto en cuánto se comprueba. Se sigue siempre desde uno de estos puntos.
pub(crate) const BLOQUE: u64 = 1 << 20;
/// Lo que puede ir por delante de lo que el navegador ya ha guardado: si su disco es lento, no se le llena la memoria.
const ADELANTO: u64 = 8 * BLOQUE;
/// Lo que se espera a que se conecte uno que ha llamado.
const PLAZO_UNION: Duration = Duration::from_secs(25);
/// Lo que se sigue contestando que ya no vale. Así quien llega tarde lo sabe, y no cree que el Mac está apagado.
const SE_DICE: Duration = Duration::from_secs(20 * 60);
/// Lo que se guarda el sitio a quien se ha cortado. Después puede volver desde otra pestaña, o seguir otro.
const SE_GUARDA: Duration = Duration::from_secs(15);
/// Lo que se espera a que diga algo uno que está conectado y no baja nada.
const CALLADO: Duration = Duration::from_secs(20 * 60);

/// Lo que propone el navegador, por los repetidores.
#[derive(Debug, Deserialize)]
struct Llamada {
    /// Para saber a cuál se contesta.
    id: String,
    /// Quién es: un número al azar que solo sabe él. El primero que baja algo se queda con el enlace.
    quien: String,
    sdp: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Contesta<'a> {
    Sdp { id: &'a str, sdp: &'a str },
    No { id: &'a str, no: No },
}

/// Por qué no se le da.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum No {
    /// Es de otro que llegó antes.
    DeOtro,
    /// Se acabó: lo tiene alguien, ha caducado o se ha quitado.
    YaNoVale,
    /// Aquí no se ha podido preparar la conexión.
    Ahora,
}

/// Lo que dice el navegador por la conexión.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Pide {
    /// Que se lo den, desde ese punto.
    Trae(u64),
    /// Hasta ahí lo tiene en su disco.
    Van(u64),
    /// Lo tiene entero y lo ha comprobado.
    Listo,
}

/// Lo que se le dice.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Dice {
    Es {
        nombre: String,
        tamano: u64,
        /// Segundos que le quedan al enlace.
        quedan: u64,
    },
    /// Ha ido todo. La suma es la de las sumas de cada bloque, una detrás de otra.
    Fin(String),
    /// Deja de darse, y por qué.
    Adios(Adios),
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Adios {
    Quitado,
    Caducado,
    YaNoEsta,
}

pub(crate) struct Reparto {
    pub cosa: Arc<dyn Cosa>,
    pub camino: Arc<dyn Camino>,
    pub sala: Sala,
    pub dice: watch::Sender<Marcha>,
    /// Lo ha quitado la persona.
    pub corte: CancellationToken,
    /// Mientras se oye por los repetidores.
    pub oyen: CancellationToken,
}

/// En qué queda una conexión.
enum Queda {
    Entregado,
    /// Se ha ido. Puede volver.
    SeHaIdo,
    /// Llama otra vez, o llama otro.
    Llama(Llamada),
    Se(Adios),
}

impl Reparto {
    /// Atiende a quien llame hasta que lo tenga entero, caduque o se quite.
    pub async fn atender(self, mut piden: mpsc::Receiver<String>) {
        let hasta = Instant::now() + DURA;
        let mut dueno: Option<String> = None;
        let mut visto = Instant::now();
        let mut siguiente: Option<Llamada> = None;
        let fin = loop {
            let llamada = match siguiente.take() {
                Some(llamada) => llamada,
                None => tokio::select! {
                    () = self.corte.cancelled() => break Marcha::Quitado,
                    () = tokio::time::sleep_until(hasta) => break Marcha::Caducado,
                    llega = piden.recv() => match llega.and_then(|l| leer(&l)) {
                        Some(llamada) => llamada,
                        None => continue,
                    },
                },
            };
            if visto.elapsed() > SE_GUARDA {
                dueno = None;
            }
            if dueno.as_ref().is_some_and(|d| *d != llamada.quien) {
                self.contestar(&Contesta::No {
                    id: &llamada.id,
                    no: No::DeOtro,
                });
                continue;
            }
            let queda = self.una(&llamada, &mut dueno, &mut piden, hasta).await;
            visto = Instant::now();
            match queda {
                Queda::Entregado => break Marcha::Entregado,
                Queda::Se(Adios::Quitado) => break Marcha::Quitado,
                Queda::Se(Adios::Caducado) => break Marcha::Caducado,
                Queda::Se(Adios::YaNoEsta) => break Marcha::YaNoEsta,
                Queda::SeHaIdo => {
                    self.dice.send_modify(|m| {
                        *m = match *m {
                            Marcha::Bajando { van, total } => Marcha::Cortado { van, total },
                            Marcha::Mirando => Marcha::Esperando,
                            ref otra => otra.clone(),
                        };
                    });
                }
                Queda::Llama(otra) => siguiente = Some(otra),
            }
        };
        self.dice.send_replace(fin);
        let tarde = async {
            while let Some(llega) = piden.recv().await {
                if let Some(otra) = leer(&llega) {
                    self.contestar(&Contesta::No {
                        id: &otra.id,
                        no: No::YaNoVale,
                    });
                }
            }
        };
        let _ = tokio::time::timeout(SE_DICE, tarde).await;
        self.oyen.cancel();
    }

    fn contestar(&self, que: &Contesta<'_>) {
        if let Ok(texto) = serde_json::to_string(que) {
            self.sala.decir(&texto);
        }
    }

    async fn una(
        &self,
        llamada: &Llamada,
        dueno: &mut Option<String>,
        piden: &mut mpsc::Receiver<String>,
        hasta: Instant,
    ) -> Queda {
        let (mut punta, sdp) = match Punta::contestar(&*self.camino, &llamada.sdp).await {
            Ok(hecha) => hecha,
            Err(e) => {
                undaload_sistema::diario::anotar("enlace", e);
                self.contestar(&Contesta::No {
                    id: &llamada.id,
                    no: No::Ahora,
                });
                return Queda::SeHaIdo;
            }
        };
        self.contestar(&Contesta::Sdp {
            id: &llamada.id,
            sdp: &sdp,
        });
        let mut va = Va::nueva(self.cosa.tamano());
        let mut limite = Instant::now() + PLAZO_UNION;
        loop {
            // Se manda lo que quepa antes de esperar a nada.
            match self.llenar(&mut punta, &mut va).await {
                Ok(()) => {}
                Err(Tropiezo::Red) => return Queda::SeHaIdo,
                Err(Tropiezo::Cosa) => return self.adios(punta, Adios::YaNoEsta).await,
            }
            let nunca = CancellationToken::new();
            let suceso = tokio::select! {
                () = self.corte.cancelled() => return self.adios(punta, Adios::Quitado).await,
                () = tokio::time::sleep_until(hasta) => return self.adios(punta, Adios::Caducado).await,
                () = tokio::time::sleep_until(limite) => return Queda::SeHaIdo,
                Some(otra) = piden.recv() => {
                    let Some(otra) = leer(&otra) else { continue };
                    // Repite la llamada porque aún no le ha llegado la respuesta.
                    if otra.id == llamada.id {
                        self.contestar(&Contesta::Sdp { id: &llamada.id, sdp: &sdp });
                        continue;
                    }
                    // Quien la tiene ha vuelto a abrir la página: la de antes ya no la mira nadie.
                    if dueno.as_ref().is_none_or(|d| *d == otra.quien) {
                        return Queda::Llama(otra);
                    }
                    self.contestar(&Contesta::No { id: &otra.id, no: No::DeOtro });
                    continue;
                }
                suceso = punta.seguir(&nunca) => match suceso {
                    Ok(suceso) => suceso,
                    Err(_) => return Queda::SeHaIdo,
                },
            };
            if punta.unida {
                limite = Instant::now() + CALLADO;
            }
            match suceso {
                Suceso::Fuera => return Queda::SeHaIdo,
                Suceso::Cabe => {}
                Suceso::Abierta => {
                    let quedan = hasta.saturating_duration_since(Instant::now()).as_secs();
                    let es = Dice::Es {
                        nombre: self.cosa.nombre(),
                        tamano: va.total,
                        quedan,
                    };
                    if decir(&mut punta, &es).is_err() {
                        return Queda::SeHaIdo;
                    }
                    self.dice.send_if_modified(|m| {
                        let nuevo = *m == Marcha::Esperando;
                        if nuevo {
                            *m = Marcha::Mirando;
                        }
                        nuevo
                    });
                }
                Suceso::Dice(texto) => match serde_json::from_str(&texto) {
                    Ok(Pide::Trae(desde)) => {
                        dueno.get_or_insert_with(|| llamada.quien.clone());
                        if !va.empezar(desde) {
                            return Queda::SeHaIdo;
                        }
                        self.contar(&va);
                    }
                    Ok(Pide::Van(van)) => {
                        va.guardado = van.min(va.mandado).max(va.guardado);
                        self.contar(&va);
                    }
                    Ok(Pide::Listo) if va.dicho_fin => {
                        punta.despedir().await;
                        return Queda::Entregado;
                    }
                    // De otra versión de la página: no estorba.
                    Ok(Pide::Listo) | Err(_) => {}
                },
            }
        }
    }

    fn contar(&self, va: &Va) {
        let ahora = Marcha::Bajando {
            van: va.guardado,
            total: va.total,
        };
        self.dice.send_if_modified(|m| {
            let cambia = *m != ahora;
            *m = ahora;
            cambia
        });
    }

    async fn adios(&self, mut punta: Punta, por: Adios) -> Queda {
        if punta.unida {
            let _ = decir(&mut punta, &Dice::Adios(por));
        }
        punta.despedir().await;
        Queda::Se(por)
    }

    /// Manda todo lo que quepa ahora.
    async fn llenar(&self, punta: &mut Punta, va: &mut Va) -> Result<(), Tropiezo> {
        if !va.dando {
            return Ok(());
        }
        while va.mandado < va.total && va.mandado - va.guardado < ADELANTO {
            if va.pendiente.is_empty() {
                let largo = (va.total - va.mandado).min(BLOQUE);
                let (cosa, desde) = (self.cosa.clone(), va.mandado);
                let largo = usize::try_from(largo).unwrap_or(0);
                let leido = tokio::task::spawn_blocking(move || cosa.leer(desde, largo)).await;
                va.pendiente = match leido {
                    Ok(Ok(leido)) if leido.len() == largo => leido,
                    _ => return Err(Tropiezo::Cosa),
                };
                va.sumas.update(Sha256::digest(&va.pendiente));
                va.puesto = 0;
            }
            let fin = va.pendiente.len().min(va.puesto + TROZO);
            let cabe = punta.mandar(true, &va.pendiente[va.puesto..fin]);
            if !cabe.map_err(|_| Tropiezo::Red)? {
                return Ok(());
            }
            va.mandado += (fin - va.puesto) as u64;
            va.puesto = fin;
            if fin == va.pendiente.len() {
                va.pendiente.clear();
                // Que salga antes de leer más.
                return Ok(());
            }
        }
        if va.mandado == va.total && !va.dicho_fin {
            let suma = va.sumas.clone().finalize();
            let suma = suma.iter().map(|b| format!("{b:02x}")).collect();
            va.dicho_fin = decir(punta, &Dice::Fin(suma)).map_err(|_| Tropiezo::Red)?;
        }
        Ok(())
    }
}

enum Tropiezo {
    /// La conexión.
    Red,
    /// Lo que se manda ya no es lo que era.
    Cosa,
}

fn decir(punta: &mut Punta, que: &Dice) -> std::io::Result<bool> {
    punta.mandar(false, &serde_json::to_vec(que)?)
}

fn leer(texto: &str) -> Option<Llamada> {
    let suya: Llamada = serde_json::from_str(texto).ok()?;
    let vale =
        |t: &str| (8..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric());
    (vale(&suya.id) && vale(&suya.quien) && suya.sdp.len() < 32 * 1024).then_some(suya)
}

/// Por dónde va.
struct Va {
    total: u64,
    mandado: u64,
    /// Lo que el navegador dice tener en su disco.
    guardado: u64,
    /// Ha pedido que se le dé.
    dando: bool,
    dicho_fin: bool,
    /// Lo leído que aún no ha salido, y por dónde va.
    pendiente: Vec<u8>,
    puesto: usize,
    sumas: Sha256,
}

impl Va {
    fn nueva(total: u64) -> Self {
        Self {
            total,
            mandado: 0,
            guardado: 0,
            dando: false,
            dicho_fin: false,
            pendiente: Vec::new(),
            puesto: 0,
            sumas: Sha256::new(),
        }
    }

    /// La suma del final cuenta solo lo que se manda en esta conexión: lo de antes ya lo comprobó el navegador.
    fn empezar(&mut self, desde: u64) -> bool {
        let vale = desde <= self.total && (desde.is_multiple_of(BLOQUE) || desde == self.total);
        if vale {
            *self = Self {
                mandado: desde,
                guardado: desde,
                dando: true,
                ..Self::nueva(self.total)
            };
        }
        vale
    }
}

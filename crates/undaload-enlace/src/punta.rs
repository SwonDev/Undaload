//! La conexión directa con el navegador: WebRTC, con un solo canal de datos.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use str0m::change::SdpOffer;
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::{Camino, stun};

/// Lo que cabe esperando a que la red lo lleve.
const EN_COLA: usize = 1 << 20;
/// Paquetes que han llegado y aún no se han mirado.
const LLEGADOS: usize = 1_024;
const UN_PAQUETE: usize = 2_000;

/// Una llamada contestada: falta que se conecte.
pub(crate) struct Punta {
    rtc: Rtc,
    enchufes: HashMap<SocketAddr, Arc<UdpSocket>>,
    llegan: mpsc::Receiver<(SocketAddr, SocketAddr, Vec<u8>)>,
    canal: Option<ChannelId>,
    hasta: Instant,
    /// Se está conectado, aunque ahora no pase nada.
    pub unida: bool,
    /// Escuchan hasta que se suelta la punta.
    _oyen: Vec<AbortOnDropHandle<()>>,
}

/// Lo que ha pasado.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Suceso {
    /// El navegador dice algo.
    Dice(String),
    /// El canal está abierto.
    Abierta,
    /// Puede que quepa más.
    Cabe,
    /// Se ha ido.
    Fuera,
}

impl Punta {
    /// Contesta a lo que propone el navegador. Da también la respuesta, que hay que hacerle llegar.
    pub async fn contestar(camino: &dyn Camino, propuesta: &str) -> io::Result<(Self, String)> {
        let mal = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
        let propuesta = SdpOffer::from_sdp_string(propuesta).map_err(|e| mal(&e))?;
        let (enchufes, servidores) = tokio::join!(camino.enchufes(), camino.stun());
        let enchufes = enchufes?;
        let desde_fuera = enchufes.iter().map(|e| stun::desde_fuera(e, &servidores));
        let desde_fuera = futures_util::future::join_all(desde_fuera).await;
        let mut rtc = Rtc::builder()
            .set_sctp_max_buffered_amount(EN_COLA)
            .build(Instant::now());
        let (manda, llegan) = mpsc::channel(LLEGADOS);
        let (mut puestos, mut oyen) = (HashMap::new(), Vec::new());
        for (enchufe, fuera) in enchufes.into_iter().zip(desde_fuera) {
            let mio = enchufe.local_addr()?;
            rtc.add_local_candidate(Candidate::host(mio, "udp").map_err(|e| mal(&e))?);
            if let Some(fuera) = fuera.filter(|f| *f != mio)
                && let Ok(c) = Candidate::server_reflexive(fuera, mio, "udp")
            {
                rtc.add_local_candidate(c);
            }
            let enchufe = Arc::new(enchufe);
            puestos.insert(mio, enchufe.clone());
            let manda = manda.clone();
            oyen.push(AbortOnDropHandle::new(tokio::spawn(async move {
                let mut b = [0; UN_PAQUETE];
                // Un error suelto es que el otro lado no estaba: el enchufe sigue valiendo.
                loop {
                    match enchufe.recv_from(&mut b).await {
                        Ok((n, de)) => {
                            if manda.send((mio, de, b[..n].to_vec())).await.is_err() {
                                return;
                            }
                        }
                        Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
                    }
                }
            })));
        }
        let respuesta = rtc
            .sdp_api()
            .accept_offer(propuesta)
            .map_err(|e| mal(&e))?
            .to_sdp_string();
        // Sin decirle la hora no empieza a llamar, y se quedaría esperando al navegador: con un router en cada lado, lo de
        // uno no entra hasta que ha salido algo del otro.
        rtc.handle_input(Input::Timeout(Instant::now()))
            .map_err(io::Error::other)?;
        let suya = Self {
            rtc,
            enchufes: puestos,
            llegan,
            canal: None,
            hasta: Instant::now(),
            unida: false,
            _oyen: oyen,
        };
        Ok((suya, respuesta))
    }

    /// Saca todo lo que haya que mandar. Dice lo que ha pasado, si es algo que haya que saber.
    async fn vaciar(&mut self) -> io::Result<Option<Suceso>> {
        loop {
            if !self.rtc.is_alive() {
                return Ok(Some(Suceso::Fuera));
            }
            match self.rtc.poll_output().map_err(io::Error::other)? {
                Output::Timeout(hasta) => {
                    self.hasta = hasta;
                    return Ok(None);
                }
                Output::Transmit(t) => {
                    if let Some(e) = self.enchufes.get(&t.source) {
                        // Se pierde como cualquier paquete: el protocolo lo repite.
                        let _ = e.send_to(&t.contents, t.destination).await;
                    }
                }
                Output::Event(que) => {
                    if let Some(suceso) = self.suceso(que) {
                        return Ok(Some(suceso));
                    }
                }
            }
        }
    }

    fn suceso(&mut self, que: Event) -> Option<Suceso> {
        match que {
            Event::ChannelOpen(id, _) if self.canal.is_none() => {
                self.canal = Some(id);
                let mut canal = self.rtc.channel(id)?;
                canal.set_buffered_amount_low_threshold(EN_COLA / 2);
                self.unida = true;
                Some(Suceso::Abierta)
            }
            Event::ChannelData(d) if Some(d.id) == self.canal && !d.binary => {
                Some(Suceso::Dice(String::from_utf8(d.data).ok()?))
            }
            Event::ChannelBufferedAmountLow(_) => Some(Suceso::Cabe),
            Event::ChannelClose(id) if Some(id) == self.canal => Some(Suceso::Fuera),
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) | Event::Closed => {
                Some(Suceso::Fuera)
            }
            _ => None,
        }
    }

    /// Espera a lo siguiente que pase. Se puede dejar a medias sin perder nada.
    pub async fn seguir(&mut self, corte: &CancellationToken) -> io::Result<Suceso> {
        loop {
            if let Some(suceso) = self.vaciar().await? {
                return Ok(suceso);
            }
            let hasta = tokio::time::Instant::from_std(self.hasta);
            tokio::select! {
                () = corte.cancelled() => return Ok(Suceso::Fuera),
                () = tokio::time::sleep_until(hasta) => {
                    let ahora = Input::Timeout(Instant::now());
                    self.rtc.handle_input(ahora).map_err(io::Error::other)?;
                }
                Some((mio, de, datos)) = self.llegan.recv() => {
                    // Lo que no es de esta conversación lo manda cualquiera: se tira.
                    let Ok(contents) = datos.as_slice().try_into() else { continue };
                    let llega = Receive { proto: Protocol::Udp, source: de, destination: mio, contents };
                    let llega = Input::Receive(Instant::now(), llega);
                    if self.rtc.accepts(&llega) {
                        self.rtc.handle_input(llega).map_err(io::Error::other)?;
                    }
                }
            }
        }
    }

    /// Lo manda si cabe ahora.
    pub fn mandar(&mut self, binario: bool, datos: &[u8]) -> io::Result<bool> {
        let canal = self.canal.and_then(|c| self.rtc.channel(c));
        let mut canal = canal.ok_or(io::ErrorKind::NotConnected)?;
        canal.write(binario, datos).map_err(io::Error::other)
    }

    /// Se despide: el navegador lo sabe al momento, y no cuando se canse de esperar.
    pub async fn despedir(mut self) {
        // Lo último que se dijo tiene que llegar.
        let fin = tokio::time::Instant::now() + std::time::Duration::from_millis(600);
        let nunca = CancellationToken::new();
        while let Ok(Ok(suceso)) = tokio::time::timeout_at(fin, self.seguir(&nunca)).await {
            if suceso == Suceso::Fuera {
                break;
            }
        }
        self.rtc.disconnect();
        let _ = self.vaciar().await;
    }
}

//! Un repetidor de Nostr de mentira en este Mac, y lo que se manda en las pruebas.
#![allow(dead_code, reason = "cada archivo de pruebas usa lo suyo")]

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt as _, StreamExt as _};
use k256::schnorr::{Signature, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;
use undaload_enlace::{Camino, Cosa, Hilo};

/// Pasa los mensajes como uno de verdad: comprueba quién los firma, y no guarda nada.
pub struct Repetidor {
    pub donde: String,
    /// Todo lo que ha visto pasar.
    pub visto: Arc<Mutex<Vec<String>>>,
    pub apagado: Arc<AtomicBool>,
    pub pasa: broadcast::Sender<Value>,
}

fn bytes(t: &str) -> Option<Vec<u8>> {
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok())
        .collect()
}

fn bien_firmado(m: &Value) -> Option<bool> {
    let id = json!([
        0,
        m["pubkey"],
        m["created_at"],
        m["kind"],
        m["tags"],
        m["content"]
    ]);
    let id = Sha256::digest(id.to_string().as_bytes());
    let quien = VerifyingKey::from_slice(&bytes(m["pubkey"].as_str()?)?).ok()?;
    let sello = Signature::try_from(bytes(m["sig"].as_str()?)?.as_slice()).ok()?;
    Some(bytes(m["id"].as_str()?)? == id.as_slice() && quien.verify_raw(&id, &sello).is_ok())
}

pub async fn atender<S>(hilo: S, pasa: broadcast::Sender<Value>, visto: Arc<Mutex<Vec<String>>>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let Ok(mut ws) = tokio_tungstenite::accept_async(hilo).await else {
        return;
    };
    let mut llegan = pasa.subscribe();
    let mut oye: Vec<(String, String)> = Vec::new();
    loop {
        tokio::select! {
            m = llegan.recv() => {
                let Ok(m) = m else { return };
                let sala = m["tags"][0][1].as_str().unwrap_or_default();
                for (cual, suya) in &oye {
                    if suya == sala && ws.send(Message::text(json!(["EVENT", cual, m]).to_string())).await.is_err() {
                        return;
                    }
                }
            }
            t = ws.next() => {
                let Some(Ok(t)) = t else { return };
                let Message::Text(t) = t else { continue };
                visto.lock().unwrap().push(t.to_string());
                let v: Value = serde_json::from_str(&t).unwrap();
                let dice = match v[0].as_str() {
                    Some("REQ") => {
                        let cual = v[1].as_str().unwrap().to_owned();
                        oye.push((cual.clone(), v[2]["#x"][0].as_str().unwrap().to_owned()));
                        json!(["EOSE", cual])
                    }
                    Some("EVENT") => {
                        let bien = bien_firmado(&v[1]) == Some(true);
                        if bien {
                            let _ = pasa.send(v[1].clone());
                        }
                        json!(["OK", v[1]["id"], bien, ""])
                    }
                    _ => continue,
                };
                if ws.send(Message::text(dice.to_string())).await.is_err() {
                    return;
                }
            }
        }
    }
}

impl Repetidor {
    pub async fn nuevo() -> Self {
        let oyente = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let suyo = Self {
            donde: oyente.local_addr().unwrap().to_string(),
            visto: Arc::default(),
            apagado: Arc::default(),
            pasa: broadcast::Sender::new(64),
        };
        let (pasa, visto, apagado) = (suyo.pasa.clone(), suyo.visto.clone(), suyo.apagado.clone());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = oyente.accept().await {
                if !apagado.load(Ordering::Relaxed) {
                    tokio::spawn(atender(tcp, pasa.clone(), visto.clone()));
                }
            }
        });
        suyo
    }
}

/// Este mismo Mac, sin cifrar lo de los repetidores: aquí se prueba lo que va dentro.
pub struct EsteMac;

impl Camino for EsteMac {
    fn cifrada<'a>(
        &'a self,
        servidor: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = io::Result<Box<dyn Hilo>>> + Send + 'a>> {
        Box::pin(async move { Ok(Box::new(TcpStream::connect(servidor).await?) as Box<dyn Hilo>) })
    }

    fn enchufes(
        &self,
    ) -> std::pin::Pin<Box<dyn Future<Output = io::Result<Vec<UdpSocket>>> + Send + '_>> {
        // Nunca otra dirección: el cortafuegos preguntaría por el programa de prueba.
        Box::pin(async { Ok(vec![UdpSocket::bind("127.0.0.1:0").await?]) })
    }

    fn stun(&self) -> std::pin::Pin<Box<dyn Future<Output = Vec<SocketAddr>> + Send + '_>> {
        Box::pin(async { Vec::new() })
    }
}

/// Un archivo inventado: se sabe cada byte sin guardarlo.
pub struct Inventado {
    pub mide: u64,
    /// Desde aquí ya no es el que era.
    pub cambia_en: Option<u64>,
}

pub fn byte(i: u64) -> u8 {
    (i.wrapping_mul(2_654_435_761) >> 13) as u8
}

impl Cosa for Inventado {
    fn nombre(&self) -> String {
        "Vacaciones, año 1.mp4".to_owned()
    }

    fn tamano(&self) -> u64 {
        self.mide
    }

    fn leer(&self, desde: u64, largo: usize) -> io::Result<Vec<u8>> {
        if self.cambia_en.is_some_and(|c| desde >= c) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((desde..desde + largo as u64).map(byte).collect())
    }
}

//! Da un archivo inventado con un enlace, para abrirlo con navegadores de verdad. No sale de este Mac.
//!
//! `enlace_de_prueba MEGAS PÁGINA [CAMBIA_EN]`: pone un repetidor en 127.0.0.1 y enseña el enlace y cómo va. Lo que se escriba en su
//! entrada es una orden: `quitar`.

use std::sync::Arc;

#[path = "../tests/comun/mod.rs"]
mod comun;

use comun::{EsteMac, Inventado, atender};
use tokio::io::AsyncBufReadExt as _;
use tokio::sync::broadcast;

#[tokio::main]
async fn main() {
    let datos: Vec<String> = std::env::args().collect();
    let mide = (datos[1].parse::<f64>().expect("megas") * 1e6) as u64;
    let cambia_en = datos
        .get(3)
        .and_then(|c| Some((c.parse::<f64>().ok()? * 1e6) as u64));
    let oyente = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let donde = oyente.local_addr().expect("dirección").to_string();
    let pasa = broadcast::Sender::new(64);
    tokio::spawn(async move {
        while let Ok((tcp, _)) = oyente.accept().await {
            tokio::spawn(atender(tcp, pasa.clone(), Arc::default()));
        }
    });
    let cosa = Arc::new(Inventado { mide, cambia_en });
    let enlace = undaload_enlace::crear(cosa, Arc::new(EsteMac), &[donde], &datos[2]).await;
    let mut enlace = enlace.expect("enlace");
    println!("enlace {}", enlace.direccion);
    let mut lineas = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            cambia = enlace.marcha.changed() => {
                let marcha = enlace.marcha.borrow_and_update().clone();
                println!("{marcha:?}");
                if cambia.is_err() {
                    return;
                }
            }
            Ok(Some(l)) = lineas.next_line() => if l == "quitar" { enlace.quitar(); }
        }
    }
}

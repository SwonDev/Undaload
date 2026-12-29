//! Pregunta en la red de casa qué servidores hay. Los dos contestan a la misma pregunta en el mismo puerto, cada uno
//! por su nombre. Solo se hace mientras la persona está añadiendo uno.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use serde::Deserialize;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::{Cliente, Hallado, vale_de_id};
use crate::tele::Red;

const PUERTO: u16 = 7359;
const PREGUNTAS: [&[u8]; 2] = [b"who is JellyfinServer?", b"who is EmbyServer?"];
/// Una wifi floja se pierde la primera.
const RONDAS: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_millis(600),
    Duration::from_millis(1_500),
];
const MAX_HALLADOS: usize = 16;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Respuesta {
    address: Option<String>,
    id: String,
}

/// Los que contesten en ese tiempo, ordenados por su nombre. `por` es por donde sale la app: ver [`Cliente::mirar`].
pub async fn buscar(plazo: Duration, por: Option<&str>) -> Vec<Hallado> {
    let mut preguntas = JoinSet::new();
    for red in crate::tele::redes().await {
        if let Some(destino) = a_todos(&red) {
            let por = por.map(str::to_owned);
            preguntas.spawn(async move {
                preguntar(&red, (destino, PUERTO).into(), plazo, por.as_deref()).await
            });
        }
    }
    let mut hallados = BTreeMap::new();
    while let Some(suyos) = preguntas.join_next().await {
        for h in suyos.unwrap_or_default() {
            hallados.entry(h.id.clone()).or_insert(h);
        }
    }
    let mut lista: Vec<Hallado> = hallados.into_values().collect();
    lista.sort_by(|a, b| (&a.nombre, &a.direccion).cmp(&(&b.nombre, &b.direccion)));
    lista
}

/// La dirección que oyen todos los de esa red. En un cable entre dos no hay otros; en este mismo Mac, él.
fn a_todos(red: &Red) -> Option<Ipv4Addr> {
    if red.ip().is_loopback() {
        return Some(Ipv4Addr::LOCALHOST);
    }
    (!red.de_dos()).then(|| Ipv4Addr::from_bits(red.ip().to_bits() | !red.mascara))
}

pub(super) async fn preguntar(
    red: &Red,
    a: SocketAddr,
    plazo: Duration,
    por: Option<&str>,
) -> Vec<Hallado> {
    let acaba = Instant::now() + plazo;
    let Ok(voz) = red.pregonero(1) else {
        return Vec::new();
    };
    if !a.ip().is_loopback() && voz.set_broadcast(true).is_err() {
        return Vec::new();
    }
    let preguntar = async {
        let empieza = Instant::now();
        for ronda in RONDAS {
            tokio::time::sleep_until(empieza + ronda).await;
            for pregunta in PREGUNTAS {
                let _ = voz.send_to(pregunta, a).await;
            }
        }
        std::future::pending::<()>().await;
    };
    let mut quienes = BTreeMap::new();
    let oir = async {
        let mut buf = [0_u8; 4_096];
        while quienes.len() < MAX_HALLADOS {
            let Ok((n, de)) = voz.recv_from(&mut buf).await else {
                // Un «no hay nadie en ese puerto» llega como un fallo de la lectura.
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let Ok(r) = serde_json::from_slice::<Respuesta>(&buf[..n]) else {
                continue;
            };
            if vale_de_id(&r.id) {
                quienes.entry(r.id).or_insert((r.address, de.ip()));
            }
        }
    };
    tokio::select! {
        () = preguntar => {}
        () = oir => {}
        () = tokio::time::sleep_until(acaba) => {}
    }
    // Se comprueba lo que dice cada uno, y por la dirección desde la que contesta: la que anuncia puede ser la de
    // dentro de su contenedor, o la de fuera de casa.
    let mut miradas = JoinSet::new();
    for (id, (anunciada, desde)) in quienes {
        let por = por.map(str::to_owned);
        miradas.spawn(async move {
            for direccion in direcciones(anunciada.as_deref(), desde) {
                if let Ok(h) = Cliente::mirar(&direccion, por.as_deref()).await
                    && h.id == id
                {
                    return Some(h);
                }
            }
            None
        });
    }
    miradas.join_all().await.into_iter().flatten().collect()
}

/// Por dónde se puede llegar a él: la que anuncia, si es suya; y la suya con el puerto que anuncia.
fn direcciones(anunciada: Option<&str>, desde: IpAddr) -> Vec<String> {
    let anunciada = anunciada.and_then(|a| reqwest::Url::parse(a).ok());
    let puerto = anunciada
        .as_ref()
        .filter(|u| u.scheme() == "http")
        .and_then(reqwest::Url::port_or_known_default);
    let suya = |puerto: u16| format!("http://{}", SocketAddr::new(desde, puerto));
    let mut lista = Vec::new();
    if let Some(u) = &anunciada
        && u.host_str().and_then(|h| h.parse::<IpAddr>().ok()) == Some(desde)
    {
        lista.push(u.to_string());
    }
    lista.extend(puerto.map(suya));
    lista.push(suya(8096));
    lista.dedup();
    lista
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_pregunta_a_los_de_la_red_y_no_a_nadie_mas() {
        let casa = Red::de_muestra("en0", Ipv4Addr::new(192, 168, 1, 40), 24);
        assert_eq!(a_todos(&casa), Some(Ipv4Addr::new(192, 168, 1, 255)));
        let cable = Red::de_muestra("en5", Ipv4Addr::new(10, 9, 0, 1), 30);
        assert_eq!(a_todos(&cable), None);
        assert_eq!(a_todos(&Red::propia()), Some(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn se_llega_a_el_por_donde_contesta() {
        let desde = "192.168.1.20".parse().expect("ip");
        assert_eq!(
            direcciones(Some("http://172.17.0.2:9000"), desde),
            ["http://192.168.1.20:9000", "http://192.168.1.20:8096"],
            "la de dentro de un contenedor no sirve"
        );
        assert_eq!(
            direcciones(Some("https://cine.ejemplo.org"), desde),
            ["http://192.168.1.20:8096"]
        );
        assert_eq!(direcciones(None, desde), ["http://192.168.1.20:8096"]);
    }
}

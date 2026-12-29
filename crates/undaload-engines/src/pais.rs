//! País de una dirección IP, consultado en la base DB-IP Lite que va dentro de la app.
//!
//! No resuelve nombres ni abre conexiones: una dirección privada o sin registro no tiene país.

use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

use maxminddb::{Reader, geoip2};

const BASE: &[u8] = include_bytes!("../datos/dbip-country-lite-2026-12.mmdb");

static LECTOR: OnceLock<Option<Reader<&'static [u8]>>> = OnceLock::new();

fn lector() -> Option<&'static Reader<&'static [u8]>> {
    LECTOR
        .get_or_init(|| Reader::from_source(BASE).ok())
        .as_ref()
}

/// Nombre en español y código ISO del país de una dirección pública.
#[must_use]
pub fn de_ip(ip: IpAddr) -> Option<String> {
    let lector = lector()?;
    let registro = lector.lookup(ip).ok()?.decode::<geoip2::Country>().ok()??;
    let pais = registro.country;
    let nombre = pais.names.spanish.or(pais.names.english)?;
    Some(match pais.iso_code {
        Some(codigo) => format!("{codigo} · {nombre}"),
        None => nombre.to_owned(),
    })
}

/// Nombre del país de un par que informa una dirección IP con puerto.
#[must_use]
pub fn de_direccion(direccion: &str) -> Option<String> {
    direccion
        .parse::<SocketAddr>()
        .map(|socket| socket.ip())
        .or_else(|_| direccion.parse::<IpAddr>())
        .ok()
        .and_then(de_ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busca_en_la_base_local_y_no_asigna_pais_a_loopback() {
        let publico: IpAddr = "8.8.8.8".parse().expect("IP de muestra");
        let pais = de_ip(publico).expect("país de la base local");
        assert!(pais.starts_with("US · "), "{pais}");
        assert!(de_direccion("8.8.8.8:6881").is_some());

        let loopback: IpAddr = "127.0.0.1".parse().expect("loopback");
        assert_eq!(de_ip(loopback), None);
    }
}

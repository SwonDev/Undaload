//! Preguntar qué dirección se ve desde fuera (RFC 8489): un paquete de ida y otro de vuelta.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;

const MAGIA: u32 = 0x2112_A442;
/// Lo que se espera a cada intento: se pierde alguno, y el otro está mirando la pantalla.
const INTENTOS: [Duration; 3] = [
    Duration::from_millis(400),
    Duration::from_millis(600),
    Duration::from_millis(1_000),
];

fn pregunta(numero: &[u8; 12]) -> Vec<u8> {
    let mut p = vec![0, 1, 0, 0];
    p.extend(MAGIA.to_be_bytes());
    p.extend(numero);
    p
}

/// La dirección que dice una respuesta a esa pregunta.
fn respuesta(datos: &[u8], numero: &[u8; 12]) -> Option<SocketAddr> {
    let dos = |i: usize| Some(u16::from_be_bytes(datos.get(i..i + 2)?.try_into().ok()?));
    if dos(0)? != 0x0101 || datos.get(4..8)? != MAGIA.to_be_bytes() || datos.get(8..20)? != numero {
        return None;
    }
    let fin = 20 + usize::from(dos(2)?);
    let mut va = 20;
    while va + 4 <= fin.min(datos.len()) {
        let (que, mide) = (dos(va)?, usize::from(dos(va + 2)?));
        let valor = datos.get(va + 4..va + 4 + mide)?;
        if que == 0x0020 {
            let puerto = u16::from_be_bytes(valor.get(2..4)?.try_into().ok()?) ^ 0x2112;
            let mascara = [MAGIA.to_be_bytes().as_slice(), numero].concat();
            let limpio: Vec<u8> = valor
                .get(4..)?
                .iter()
                .zip(&mascara)
                .map(|(a, b)| a ^ b)
                .collect();
            let ip = match *valor.get(1)? {
                1 => IpAddr::from(Ipv4Addr::from(<[u8; 4]>::try_from(limpio).ok()?)),
                2 => IpAddr::from(Ipv6Addr::from(<[u8; 16]>::try_from(limpio).ok()?)),
                _ => return None,
            };
            return Some(SocketAddr::new(ip, puerto));
        }
        va += 4 + mide.next_multiple_of(4);
    }
    None
}

/// Cómo se ve ese enchufe desde fuera, si alguno de esos servidores lo dice.
pub(crate) async fn desde_fuera(
    enchufe: &UdpSocket,
    servidores: &[SocketAddr],
) -> Option<SocketAddr> {
    let mio = enchufe.local_addr().ok()?;
    let servidor = *servidores.iter().find(|s| s.is_ipv4() == mio.is_ipv4())?;
    let numero: [u8; 12] = rand::random();
    for plazo in INTENTOS {
        enchufe.send_to(&pregunta(&numero), servidor).await.ok()?;
        let oir = async {
            let mut b = [0; 1_024];
            loop {
                let (n, de) = enchufe.recv_from(&mut b).await.ok()?;
                if de == servidor
                    && let Some(yo) = respuesta(&b[..n], &numero)
                {
                    return Some(yo);
                }
            }
        };
        if let Ok(Some(yo)) = tokio::time::timeout(plazo, oir).await {
            return Some(yo);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La de RFC 5769, 2.2: 192.0.2.1, puerto 32853.
    #[test]
    fn lee_la_del_documento() {
        let numero = [
            0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
        ];
        let mut r = vec![1, 1, 0, 12, 0x21, 0x12, 0xa4, 0x42];
        r.extend(numero);
        r.extend([0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        assert_eq!(
            respuesta(&r, &numero),
            Some(([192, 0, 2, 1], 32_853).into())
        );
        assert_eq!(respuesta(&r, &[0; 12]), None, "no es de esta pregunta");
        for corte in 0..r.len() {
            assert_eq!(respuesta(&r[..corte], &numero), None);
        }
    }
}

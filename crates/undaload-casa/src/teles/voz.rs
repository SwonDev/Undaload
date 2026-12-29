//! Decir a las teles de casa que este Mac está, y contestar a las que preguntan (SSDP).
//!
//! Va por el grupo del estándar y no cruza ningún router. Se contesta solo a quien es de la misma red, y a la dirección
//! desde la que pregunta.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::sobre::{APARATO, CONEXION, CONTENIDO};
use crate::Red;

/// Donde escuchan las teles.
pub(super) const GRUPO: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
/// Lo que vale un aviso, en segundos.
const VALE: u64 = 1_800;
/// Se repite antes de que caduque, por si uno se pierde.
const CADA: Duration = Duration::from_secs(600);
/// Un aviso suelto se pierde con facilidad.
const VECES: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(800),
    Duration::from_secs(3),
];
/// Una pregunta de verdad no llega a la cuarta parte.
const TOPE: usize = 2 * 1024;
/// Respuestas esperando su momento. Con más, alguien está molestando.
const A_LA_VEZ: usize = 32;
const QUIEN: &str = "macOS UPnP/1.0 Undaload/1";

/// Lo que se anuncia de este Mac en una red.
#[derive(Clone, Debug)]
pub(super) struct Anuncio {
    /// El número con el que se le reconoce.
    pub udn: String,
    /// Dónde está su descripción.
    pub donde: String,
}

impl Anuncio {
    /// Lo que es, y con qué nombre se dice cada cosa.
    fn suyos(&self) -> [(String, String); 5] {
        let udn = format!("uuid:{}", self.udn);
        let con = |que: &str| (que.to_owned(), format!("{udn}::{que}"));
        [
            con("upnp:rootdevice"),
            (udn.clone(), udn.clone()),
            con(APARATO),
            con(CONTENIDO),
            con(CONEXION),
        ]
    }

    fn aviso(&self, grupo: SocketAddrV4, se_va: bool) -> Vec<String> {
        let suyos = self.suyos();
        let uno = |(que, usn): (String, String)| {
            if se_va {
                return format!(
                    "NOTIFY * HTTP/1.1\r\nHOST: {grupo}\r\nNT: {que}\r\nNTS: ssdp:byebye\r\nUSN: {usn}\r\n\r\n"
                );
            }
            format!(
                "NOTIFY * HTTP/1.1\r\nHOST: {grupo}\r\nCACHE-CONTROL: max-age={VALE}\r\n\
                 LOCATION: {}\r\nNT: {que}\r\nNTS: ssdp:alive\r\nSERVER: {QUIEN}\r\nUSN: {usn}\r\n\r\n",
                self.donde
            )
        };
        suyos.into_iter().map(uno).collect()
    }

    /// Lo que se contesta a quien busca eso.
    fn respuestas(&self, busca: &str) -> Vec<String> {
        let suyos = self.suyos().into_iter();
        suyos
            .filter(|(que, _)| busca == "ssdp:all" || busca == que)
            .map(|(que, usn)| {
                format!(
                    "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age={VALE}\r\nEXT:\r\nLOCATION: {}\r\n\
                     SERVER: {QUIEN}\r\nST: {que}\r\nUSN: {usn}\r\nCONTENT-LENGTH: 0\r\n\r\n",
                    self.donde
                )
            })
            .collect()
    }
}

/// Qué busca y cuánto deja para contestar, si es una pregunta.
fn pregunta(texto: &str) -> Option<(String, u64)> {
    let mut lineas = texto.split("\r\n");
    if !lineas.next()?.starts_with("M-SEARCH * HTTP/1.") {
        return None;
    }
    let (mut busca, mut plazo, mut es) = (None, 1, false);
    for (clave, valor) in lineas.filter_map(|l| l.split_once(':')) {
        let valor = valor.trim();
        match clave.trim().to_ascii_uppercase().as_str() {
            "ST" => busca = Some(valor.to_owned()),
            "MX" => plazo = valor.parse().unwrap_or(1),
            "MAN" => es = valor.trim_matches('"') == "ssdp:discover",
            _ => {}
        }
    }
    Some((busca.filter(|_| es)?, plazo.clamp(1, 3)))
}

/// Se anuncia y contesta hasta que se corte; entonces se despide.
pub(super) async fn hablar(
    red: Red,
    grupo: SocketAddrV4,
    anuncio: Anuncio,
    corte: CancellationToken,
) -> std::io::Result<()> {
    let oye = red.oir_grupo(*grupo.ip(), grupo.port())?;
    let habla = Arc::new(red.pregonero(1)?);
    let avisar = async {
        loop {
            for espera in VECES {
                tokio::time::sleep(espera).await;
                decir(&habla, grupo, &anuncio.aviso(grupo, false)).await;
            }
            tokio::time::sleep(CADA).await;
        }
    };
    tokio::select! {
        () = corte.cancelled() => {}
        _ = avisar => {}
        () = contestar(&red, &oye, &habla, &anuncio) => {}
    }
    decir(&habla, grupo, &anuncio.aviso(grupo, true)).await;
    Ok(())
}

/// Si la red se ha ido, se volverá a decir cuando vuelva.
async fn decir(habla: &UdpSocket, a: SocketAddrV4, dichos: &[String]) {
    for dicho in dichos {
        let _ = habla.send_to(dicho.as_bytes(), a).await;
    }
}

async fn contestar(red: &Red, oye: &UdpSocket, habla: &Arc<UdpSocket>, anuncio: &Anuncio) {
    let turnos = Arc::new(Semaphore::new(A_LA_VEZ));
    let mut hueco = [0; TOPE];
    loop {
        let (n, desde) = match oye.recv_from(&mut hueco).await {
            Ok(llega) => llega,
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let (IpAddr::V4(ip), puerto) = (desde.ip(), desde.port()) else {
            continue;
        };
        let dicho = std::str::from_utf8(&hueco[..n]).ok().and_then(pregunta);
        let Some((busca, plazo)) = dicho.filter(|_| red.contiene(ip) && puerto > 0) else {
            continue;
        };
        let respuestas = anuncio.respuestas(&busca);
        let Ok(turno) = turnos.clone().try_acquire_owned() else {
            continue;
        };
        if respuestas.is_empty() {
            continue;
        }
        let habla = habla.clone();
        tokio::spawn(async move {
            let _turno = turno;
            // Repartidas en lo que deja: si contestan todos a la vez, a la tele se le pierden.
            let espera = rand::random_range(0..plazo * 500);
            tokio::time::sleep(Duration::from_millis(espera)).await;
            for dicho in respuestas {
                let a = SocketAddr::from((ip, puerto));
                let _ = habla.send_to(dicho.as_bytes(), a).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anuncio() -> Anuncio {
        Anuncio {
            udn: "1-2".to_owned(),
            donde: "http://127.0.0.1:9/aparato.xml".to_owned(),
        }
    }

    #[test]
    fn se_contesta_a_lo_que_se_es_y_a_nada_mas() {
        let busca = |st: &str| {
            format!(
                "M-SEARCH * HTTP/1.1\r\nHost: 239.255.255.250:1900\r\nMan: \"ssdp:discover\"\r\nmx: 99\r\nST:{st}\r\n\r\n"
            )
        };
        assert_eq!(
            pregunta(&busca(APARATO)),
            Some((APARATO.to_owned(), 3)),
            "no se espera lo que diga"
        );
        for malo in [
            "",
            "NOTIFY * HTTP/1.1\r\nNT: a\r\n\r\n",
            "M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n",
        ] {
            assert_eq!(pregunta(malo), None, "{malo}");
        }
        assert_eq!(anuncio().respuestas("ssdp:all").len(), 5);
        assert!(
            anuncio()
                .respuestas("urn:schemas-upnp-org:device:MediaRenderer:1")
                .is_empty()
        );
        let suya = anuncio().respuestas(APARATO).remove(0);
        assert!(suya.contains("LOCATION: http://127.0.0.1:9/aparato.xml\r\n"));
        assert!(
            suya.contains(&format!("USN: uuid:1-2::{APARATO}\r\n")) && suya.ends_with("\r\n\r\n")
        );
    }

    /// Con un grupo inventado y sin salir de este Mac.
    #[tokio::test]
    async fn una_tele_que_pregunta_se_entera_de_donde_esta() {
        let red = Red::propia();
        let puerto = 20_000 + u16::try_from(std::process::id() % 20_000).expect("cabe");
        let grupo = SocketAddrV4::new(Ipv4Addr::new(239, 255, 77, 1), puerto);
        let corte = CancellationToken::new();
        let habla = tokio::spawn(hablar(red.clone(), grupo, anuncio(), corte.clone()));
        let tele = red.pregonero(1).expect("tele");
        let busca = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {grupo}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {CONTENIDO}\r\n\r\n"
        );
        let mut hueco = [0; TOPE];
        let mut oido = None;
        for _ in 0..10 {
            tele.send_to(busca.as_bytes(), grupo).await.expect("manda");
            let llega = tele.recv_from(&mut hueco);
            if let Ok(Ok((n, _))) = tokio::time::timeout(Duration::from_secs(1), llega).await {
                oido = Some(String::from_utf8_lossy(&hueco[..n]).into_owned());
                break;
            }
        }
        let oido = oido.expect("contesta");
        assert!(
            oido.contains("LOCATION: http://127.0.0.1:9/aparato.xml"),
            "{oido}"
        );
        corte.cancel();
        habla.await.expect("acaba").expect("sin fallo");
    }
}

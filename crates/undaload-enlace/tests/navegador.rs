//! De punta a punta con un navegador de mentira: el mismo protocolo que `pagina/pagina.js`, por este mismo Mac.

use undaload_encierro as _;

mod comun;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use comun::{EsteMac, Inventado, Repetidor, byte};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use str0m::change::SdpAnswer;
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio_tungstenite::tungstenite::Message;
use undaload_enlace::llave::De;
use undaload_enlace::nostr::{self, Dicho, Firma};
use undaload_enlace::{Enlace, Fallo, Llave, Marcha, crear};

const PAGINA: &str = "https://ejemplo.org/enviar/";
const MEGA: u64 = 1 << 20;

struct Navegador {
    rtc: Rtc,
    enchufe: UdpSocket,
    aqui: SocketAddr,
    canal: Option<ChannelId>,
    /// Lo suyo no llega al Mac hasta que el Mac le ha mandado algo: es lo que hace el router de cada casa.
    tras_su_router: bool,
}

enum Llega {
    Texto(Value),
    Datos(Vec<u8>),
    Fuera,
}

/// Llama con ese enlace. El error es lo que contesta el Mac si dice que no.
async fn llamar(enlace: &Enlace, repetidor: &Repetidor, quien: &str) -> Result<Navegador, Value> {
    let secreto = enlace.direccion.split_once('#').unwrap().1;
    let llave = Llave::leer(secreto.split('.').nth(1).unwrap()).unwrap();
    let enchufe = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let aqui = enchufe.local_addr().unwrap();
    let mut rtc = Rtc::builder().build(Instant::now());
    rtc.add_local_candidate(Candidate::host(aqui, "udp").unwrap());
    let mut api = rtc.sdp_api();
    let canal = api.add_channel("undaload".to_owned());
    let (propuesta, pendiente) = api.apply().unwrap();
    let hilo = tokio::net::TcpStream::connect(&repetidor.donde)
        .await
        .unwrap();
    let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://{}/", repetidor.donde), hilo)
        .await
        .unwrap();
    let sala = llave.sala(De::Mac);
    ws.send(Message::text(nostr::oir(&sala))).await.unwrap();
    let id = format!("{:032x}", rand::random::<u128>());
    let pide = json!({"id": id, "quien": quien, "sdp": propuesta.to_sdp_string()}).to_string();
    let cerrado = llave.cerrar(De::Navegador, &pide).unwrap();
    let hoy = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mensaje = Firma::nueva().mensaje(&llave.sala(De::Navegador), &cerrado, hoy);
    ws.send(Message::text(mensaje.unwrap())).await.unwrap();
    let respuesta = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let Message::Text(t) = ws.next().await.unwrap().unwrap() else {
                continue;
            };
            if let Dicho::Mensaje(cerrado) = nostr::leer(&t, &sala) {
                let abierto = llave.abrir(De::Mac, &cerrado).expect("es del Mac");
                let v: Value = serde_json::from_str(&abierto).unwrap();
                if v["no"]["id"] == id.as_str() {
                    return Err(v["no"]["no"].clone());
                }
                if v["sdp"]["id"] == id.as_str() {
                    return Ok(v["sdp"]["sdp"].as_str().unwrap().to_owned());
                }
            }
        }
    });
    let respuesta = respuesta.await.expect("contesta")?;
    let respuesta = SdpAnswer::from_sdp_string(&respuesta).unwrap();
    rtc.sdp_api().accept_answer(pendiente, respuesta).unwrap();
    let _ = canal;
    Ok(Navegador {
        rtc,
        enchufe,
        aqui,
        canal: None,
        tras_su_router: false,
    })
}

impl Navegador {
    async fn llega(&mut self) -> Llega {
        let fin = Instant::now() + Duration::from_secs(20);
        let mut b = vec![0; 2_000];
        loop {
            assert!(Instant::now() < fin, "no llega nada");
            let hasta = loop {
                if !self.rtc.is_alive() {
                    return Llega::Fuera;
                }
                match self.rtc.poll_output().unwrap() {
                    Output::Timeout(t) => break t,
                    Output::Transmit(_) if self.tras_su_router => {}
                    Output::Transmit(t) => {
                        let _ = self.enchufe.send_to(&t.contents, t.destination).await;
                    }
                    Output::Event(Event::ChannelOpen(id, _)) => self.canal = Some(id),
                    Output::Event(Event::ChannelData(d)) if d.binary => {
                        return Llega::Datos(d.data);
                    }
                    Output::Event(Event::ChannelData(d)) => {
                        return Llega::Texto(serde_json::from_slice(&d.data).unwrap());
                    }
                    Output::Event(Event::ChannelClose(_) | Event::Closed) => return Llega::Fuera,
                    Output::Event(_) => {}
                }
            };
            let espera = hasta.saturating_duration_since(Instant::now());
            let espera = tokio::time::timeout(espera, self.enchufe.recv_from(&mut b)).await;
            let llega = match &espera {
                Ok(Ok((n, de))) => {
                    self.tras_su_router = false;
                    let Ok(contents) = b[..*n].try_into() else {
                        continue;
                    };
                    let suyo = Receive {
                        proto: Protocol::Udp,
                        source: *de,
                        destination: self.aqui,
                        contents,
                    };
                    Input::Receive(Instant::now(), suyo)
                }
                _ => Input::Timeout(Instant::now()),
            };
            self.rtc.handle_input(llega).unwrap();
        }
    }

    async fn texto(&mut self) -> Value {
        loop {
            match self.llega().await {
                Llega::Texto(v) => return v,
                Llega::Datos(_) => {}
                Llega::Fuera => panic!("se ha ido"),
            }
        }
    }

    fn dice(&mut self, que: &Value) {
        let canal = self.canal.unwrap();
        let mut canal = self.rtc.channel(canal).unwrap();
        assert!(canal.write(false, que.to_string().as_bytes()).unwrap());
    }

    /// Baja desde ahí hasta tener `hasta`, y comprueba cada byte. Con todo, también la suma del final.
    async fn baja(&mut self, desde: u64, hasta: u64, total: u64) {
        self.dice(&json!({"trae": desde}));
        let (mut va, mut bloque, mut sumas) = (desde, Vec::new(), Sha256::new());
        while va < hasta {
            let Llega::Datos(d) = self.llega().await else {
                panic!("se corta en {va}")
            };
            for (i, b) in d.iter().enumerate() {
                assert_eq!(*b, byte(va + i as u64), "en {}", va + i as u64);
            }
            va += d.len() as u64;
            bloque.extend(d);
            if bloque.len() as u64 == MEGA || va == total {
                sumas.update(Sha256::digest(&bloque));
                bloque.clear();
                self.dice(&json!({"van": va}));
            }
        }
        if hasta == total {
            let fin = self.texto().await;
            let suma: String = sumas
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(fin["fin"], suma.as_str());
            self.dice(&json!("listo"));
            // Que salga lo dicho.
            let _ = tokio::time::timeout(Duration::from_secs(1), self.llega()).await;
        }
    }
}

async fn dar(mide: u64, cambia_en: Option<u64>) -> (Enlace, Repetidor) {
    let repetidor = Repetidor::nuevo().await;
    let cosa = Arc::new(Inventado { mide, cambia_en });
    // El segundo no existe: con uno basta.
    let todos = [repetidor.donde.clone(), "127.0.0.1:1".to_owned()];
    let enlace = crear(cosa, Arc::new(EsteMac), &todos, PAGINA)
        .await
        .unwrap();
    (enlace, repetidor)
}

async fn queda(enlace: &mut Enlace, que: impl Fn(&Marcha) -> bool) -> Marcha {
    let espera = enlace.marcha.wait_for(|m| que(m));
    let espera = tokio::time::timeout(Duration::from_secs(20), espera).await;
    espera.expect("no pasa a tiempo").unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn se_ve_que_es_se_baja_entero_y_el_enlace_se_acaba() {
    let (mut enlace, repetidor) = dar(3 * MEGA + 77, None).await;
    assert!(enlace.direccion.starts_with(&format!("{PAGINA}#1.")));
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    let es = n.texto().await;
    assert_eq!(es["es"]["nombre"], "Vacaciones, año 1.mp4");
    assert_eq!(es["es"]["tamano"], 3 * MEGA + 77);
    n.baja(0, 3 * MEGA + 77, 3 * MEGA + 77).await;
    assert_eq!(queda(&mut enlace, Marcha::acabada).await, Marcha::Entregado);
    let tarde = llamar(&enlace, &repetidor, "bbbbbbbbbbbb").await;
    assert_eq!(tarde.err(), Some(json!("ya_no_vale")));
    // Ni el nombre, ni el secreto, ni una dirección: el repetidor solo ha visto mensajes cerrados.
    let visto = repetidor.visto.lock().unwrap().join("\n");
    let secreto = enlace
        .direccion
        .split('.')
        .nth(2)
        .unwrap_or_default()
        .to_owned();
    for no in [
        "Vacaciones",
        "candidate",
        "127.0.0.1",
        "undaload",
        "Undaload",
        PAGINA,
        &secreto,
    ] {
        assert!(no.is_empty() || !visto.contains(no), "{no}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn si_se_corta_sigue_por_donde_iba() {
    let total = 6 * MEGA + 5;
    let (mut enlace, repetidor) = dar(total, None).await;
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.baja(0, 2 * MEGA, total).await;
    // Se va sin despedirse, y vuelve a llamar.
    drop(n);
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.baja(2 * MEGA, total, total).await;
    assert_eq!(queda(&mut enlace, Marcha::acabada).await, Marcha::Entregado);
}

#[tokio::test(flavor = "multi_thread")]
async fn es_del_primero_que_lo_baja() {
    let (enlace, repetidor) = dar(5 * MEGA, None).await;
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.baja(0, MEGA, 5 * MEGA).await;
    let otro = llamar(&enlace, &repetidor, "bbbbbbbbbbbb").await;
    assert_eq!(otro.err(), Some(json!("de_otro")));
}

#[tokio::test(flavor = "multi_thread")]
async fn quitarlo_lo_corta_aunque_se_este_bajando() {
    let (mut enlace, repetidor) = dar(500 * MEGA, None).await;
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.baja(0, MEGA, 500 * MEGA).await;
    enlace.quitar();
    assert_eq!(n.texto().await["adios"], "quitado");
    assert_eq!(queda(&mut enlace, Marcha::acabada).await, Marcha::Quitado);
}

#[tokio::test(flavor = "multi_thread")]
async fn si_el_archivo_cambia_a_mitad_se_dice_y_no_se_da_por_bueno() {
    let (mut enlace, repetidor) = dar(9 * MEGA, Some(3 * MEGA)).await;
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.dice(&json!({"trae": 0}));
    assert_eq!(n.texto().await["adios"], "ya_no_esta");
    assert_eq!(queda(&mut enlace, Marcha::acabada).await, Marcha::YaNoEsta);
}

#[tokio::test(flavor = "multi_thread")]
async fn si_el_navegador_no_guarda_no_se_le_manda_sin_parar() {
    let (enlace, repetidor) = dar(100 * MEGA, None).await;
    let mut n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa")
        .await
        .ok()
        .unwrap();
    n.texto().await;
    n.dice(&json!({"trae": 0}));
    let mut llegado = 0;
    // No contesta que ha guardado nada.
    while let Ok(Llega::Datos(d)) = tokio::time::timeout(Duration::from_secs(2), n.llega()).await {
        llegado += d.len() as u64;
    }
    assert_eq!(llegado, 8 * MEGA);
}

#[tokio::test(flavor = "multi_thread")]
async fn el_mac_tambien_llama_y_asi_se_encuentran_con_un_router_en_medio() {
    let (mut enlace, repetidor) = dar(MEGA, None).await;
    let n = llamar(&enlace, &repetidor, "aaaaaaaaaaaa").await;
    let mut n = n.ok().unwrap();
    n.tras_su_router = true;
    n.texto().await;
    n.baja(0, MEGA, MEGA).await;
    assert_eq!(queda(&mut enlace, Marcha::acabada).await, Marcha::Entregado);
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_repetidores_no_hay_enlace() {
    let cosa = Arc::new(Inventado {
        mide: 1,
        cambia_en: None,
    });
    let nadie = ["127.0.0.1:1".to_owned()];
    let fin = crear(cosa, Arc::new(EsteMac), &nadie, PAGINA).await;
    assert_eq!(fin.err(), Some(Fallo::SinRepetidores));
}

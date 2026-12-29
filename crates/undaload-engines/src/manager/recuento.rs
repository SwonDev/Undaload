//! Cuánta gente comparte un torrent ahora mismo, preguntado a los rastreadores sin entrar en él. Lo que pone una web puede
//! ser de hace meses.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use librqbit::{Id20, Scraped};

use super::EngineManager;
use crate::rqbit::RqbitEngine;

/// A cuántos rastreadores públicos se pregunta, y a cuántos en total con los que traiga cada uno.
const PUBLICOS: usize = 8;
const EN_TOTAL: usize = 32;
/// A cuántos a la vez.
const A_LA_VEZ: usize = 8;
/// Lo que se espera a cada uno. Los que van bien contestan en menos de uno.
const PLAZO: Duration = Duration::from_secs(8);
/// Cuando han contestado estos, a los demás se les da un poco más antes de enseñar lo que ya se sabe.
const UNOS_POCOS: usize = 3;
const UN_POCO_MAS: Duration = Duration::from_millis(700);
/// Al que no contesta no se le pregunta en este rato.
const CALLADO: Duration = Duration::from_secs(10 * 60);
/// Lo que vale una respuesta: por lo mismo no se vuelve a preguntar en este rato, tampoco desde otra búsqueda.
const VALE: i64 = 15 * 60;
/// Su operador pide que no se le pregunte a menudo sin estar en el torrent. A los demás les basta con el ritmo de aquí.
const NO_QUIEREN: [&str; 1] = ["demonii"];
/// Lo que se busca en la DHT a alguien antes de decir que no hay nadie, y de cuántos a la vez.
const EN_LA_DHT: Duration = Duration::from_secs(8);
const DE_LA_DHT: usize = 12;
/// Con menos no se puede decir que no lo comparta nadie.
const BASTANTES: usize = 2;

/// Un torrent por el que se pregunta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PorContar {
    pub infohash: String,
    /// Los que trae su enlace.
    pub rastreadores: Vec<String>,
}

/// Cuántos lo tienen entero y cuántos lo están bajando, según el rastreador que más conoce. Cada uno ve a los suyos y
/// muchos son los mismos: no se suman. Es orientativo: quien se va sin despedirse sigue constando un rato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recuento {
    pub semillas: u32,
    pub otros: u32,
    /// Cuándo se preguntó, en segundos desde 1970.
    pub cuando: i64,
}

fn ahora() -> i64 {
    let desde = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    desde.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Lo que han dicho de un torrent.
#[derive(Clone, Copy, Debug, Default)]
struct Dicho {
    contestan: usize,
    recuento: Recuento,
}

impl Dicho {
    fn sumar(&mut self, dice: Scraped) {
        self.contestan += 1;
        self.recuento.semillas = self.recuento.semillas.max(dice.seeders);
        self.recuento.otros = self.recuento.otros.max(dice.leechers);
        self.recuento.cuando = ahora();
    }
}

/// ¿Se le puede preguntar por torrents de cualquiera?
fn vale(url: &str) -> bool {
    crate::rastreadores::es_valido(url) && !undaload_sources::secreto::en_un_rastreador(url)
}

#[cfg(not(test))]
const A_QUIEN: fn(&str) -> bool = vale;
/// Los de las pruebas están en este Mac, que la app rechaza.
#[cfg(test)]
const A_QUIEN: fn(&str) -> bool = |url| vale(url) || url.contains("://127.0.0.1:");

/// A quién se pregunta por qué. Por uno que lleva una clave, o que va solo por I2P, no se pregunta a nadie: es de un sitio
/// privado, y contarlo fuera sería decir que se tiene.
fn repartir(
    cuales: &[PorContar],
    publicos: &[String],
    callados: &HashSet<String>,
    vale: fn(&str) -> bool,
) -> Vec<(String, Vec<Id20>)> {
    let mut reparto: Vec<(String, Vec<Id20>)> = publicos
        .iter()
        .filter(|u| !callados.contains(*u) && !NO_QUIEREN.iter().any(|n| u.contains(n)))
        .take(PUBLICOS)
        .map(|u| (u.clone(), Vec::new()))
        .collect();
    let de_todos = reparto.len();
    for uno in cuales {
        let suyos = &uno.rastreadores;
        let Ok(huella) = uno.infohash.parse::<Id20>() else {
            continue;
        };
        if suyos.iter().any(|u| !vale(u)) || crate::rastreadores::solo_i2p(suyos) {
            continue;
        }
        for (_, huellas) in &mut reparto[..de_todos] {
            huellas.push(huella);
        }
        for url in suyos.iter().filter(|u| !callados.contains(*u)) {
            match reparto.iter().position(|(u, _)| u == url) {
                Some(i) if i < de_todos => {}
                Some(i) => reparto[i].1.push(huella),
                None if reparto.len() < EN_TOTAL => reparto.push((url.clone(), vec![huella])),
                None => {}
            }
        }
    }
    reparto.retain(|(_, huellas)| !huellas.is_empty());
    reparto
}

/// Los que ya se sabe que tienen a alguien.
fn con_alguien(dicho: &HashMap<Id20, Dicho>) -> HashMap<String, Recuento> {
    dicho
        .iter()
        .filter(|(_, d)| d.recuento.semillas > 0)
        .map(|(h, d)| (h.as_string(), d.recuento))
        .collect()
}

/// Los da una sola vez, y solo si hay alguno.
fn decir(
    ya: &mut Option<impl FnOnce(&HashMap<String, Recuento>)>,
    hay: &HashMap<String, Recuento>,
) {
    if let Some(ya) = ya.take_if(|_| !hay.is_empty()) {
        ya(hay);
    }
}

/// ¿Aparece alguien en la DHT con ese torrent?
async fn en_la_dht(motor: &RqbitEngine, huella: Id20) -> bool {
    let Some(dht) = motor.session().get_dht().cloned() else {
        return false;
    };
    let mut gente = dht.get_peers(huella, None);
    matches!(
        tokio::time::timeout(EN_LA_DHT, gente.next()).await,
        Ok(Some(_))
    )
}

impl EngineManager {
    /// Pregunta cuánta gente comparte cada uno. El que falta en la respuesta no se ha podido comprobar. Va por donde vayan
    /// los torrents: por la VPN o el proxy elegidos, o por ningún sitio.
    ///
    /// `ya` recibe enseguida los que tienen a alguien: de los que no consta nadie se tarda más en estar seguro.
    ///
    /// Con la búsqueda privada puesta no se pregunta a nadie, tampoco lo que ya esperaba: los rastreadores y la DHT verían
    /// la dirección de la persona y lo que mira.
    pub async fn contar_gente(
        &self,
        cuales: &[PorContar],
        ya: impl FnOnce(&HashMap<String, Recuento>),
    ) -> HashMap<String, Recuento> {
        let preguntar = self.preguntar_por_la_gente(cuales, ya);
        self.inner
            .cierre
            .mientras(preguntar)
            .await
            .unwrap_or_default()
    }

    async fn preguntar_por_la_gente(
        &self,
        cuales: &[PorContar],
        ya: impl FnOnce(&HashMap<String, Recuento>),
    ) -> HashMap<String, Recuento> {
        let Ok(motor) = self.rqbit().await else {
            return HashMap::new();
        };
        let (mut sabidos, cuales) = self.ya_sabidos(cuales);
        if cuales.is_empty() {
            return sabidos;
        }
        let corte = motor.session().cancellation_token().clone();
        // Si a mitad se elige otra red, no se pregunta nada más por la de antes.
        let nuevos = corte
            .run_until_cancelled(self.contar_con(&motor, &cuales, ya))
            .await
            .unwrap_or_default();
        self.recordar(&nuevos);
        sabidos.extend(nuevos);
        sabidos
    }

    /// Los que se preguntaron hace poco, y los que quedan por preguntar.
    fn ya_sabidos(&self, cuales: &[PorContar]) -> (HashMap<String, Recuento>, Vec<PorContar>) {
        let mut contados = self
            .inner
            .contados
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ahora = ahora();
        contados.retain(|_, r| (0..VALE).contains(&(ahora - r.cuando)));
        let (ya, faltan): (Vec<_>, Vec<_>) = cuales
            .iter()
            .cloned()
            .partition(|c| contados.contains_key(&c.infohash));
        let ya = ya
            .into_iter()
            .map(|c| (c.infohash.clone(), contados[&c.infohash]))
            .collect();
        (ya, faltan)
    }

    fn recordar(&self, nuevos: &HashMap<String, Recuento>) {
        let contados = self.inner.contados.lock();
        let mut contados = contados.unwrap_or_else(PoisonError::into_inner);
        contados.extend(nuevos.iter().map(|(h, r)| (h.clone(), *r)));
    }

    async fn contar_con(
        &self,
        motor: &RqbitEngine,
        cuales: &[PorContar],
        ya: impl FnOnce(&HashMap<String, Recuento>),
    ) -> HashMap<String, Recuento> {
        let callados = self.callados();
        let reparto = repartir(cuales, &self.publicos_para_preguntar(), &callados, A_QUIEN);
        let puerta = Arc::new(tokio::sync::Semaphore::new(A_LA_VEZ));
        let mut preguntas = tokio::task::JoinSet::new();
        for (url, huellas) in reparto {
            let (motor, puerta) = (motor.clone(), puerta.clone());
            preguntas.spawn(async move {
                let _sitio = puerta.acquire_owned().await;
                let dice = match reqwest::Url::parse(&url) {
                    Ok(a_quien) => {
                        let pregunta = motor.session().scrape(&a_quien, &huellas);
                        tokio::time::timeout(PLAZO, pregunta)
                            .await
                            .ok()
                            .and_then(std::result::Result::ok)
                    }
                    Err(_) => None,
                };
                (url, dice)
            });
        }
        let mut dicho: HashMap<Id20, Dicho> = HashMap::new();
        let (mut contestan, mut ya) = (0, Some(ya));
        let mut basta = std::pin::pin!(tokio::time::sleep(PLAZO));
        loop {
            tokio::select! {
                respuesta = preguntas.join_next() => match respuesta {
                    None => break,
                    Some(Ok((_, Some(dice)))) => {
                        for (huella, uno) in dice {
                            dicho.entry(huella).or_default().sumar(uno);
                        }
                        contestan += 1;
                        if contestan == UNOS_POCOS {
                            basta.as_mut().reset(tokio::time::Instant::now() + UN_POCO_MAS);
                        }
                    }
                    Some(Ok((url, None))) => self.apuntar_callado(url),
                    Some(Err(_)) => {}
                },
                // Un rastreador lento no tiene esperando a la lista: lo que sepa se suma después.
                () = &mut basta, if ya.is_some() => {
                    decir(&mut ya, &con_alguien(&dicho));
                    basta.as_mut().reset(tokio::time::Instant::now() + PLAZO);
                }
            }
        }
        let mut contados = con_alguien(&dicho);
        decir(&mut ya, &contados);
        // Antes del primer torrent no hay DHT en la que mirarlo.
        if self.red_por_estrenar() {
            return contados;
        }
        let nadie = dicho.into_iter().filter(|(_, d)| d.recuento.semillas == 0);
        // «No lo comparte nadie» es mucho decir: puede haber gente que no conste en ningún rastreador.
        let mut dudosos = tokio::task::JoinSet::new();
        let puerta = Arc::new(tokio::sync::Semaphore::new(DE_LA_DHT));
        for (huella, d) in nadie.filter(|(_, d)| d.contestan >= BASTANTES) {
            let (motor, puerta) = (motor.clone(), puerta.clone());
            dudosos.spawn(async move {
                let _sitio = puerta.acquire_owned().await;
                (huella, d.recuento, en_la_dht(&motor, huella).await)
            });
        }
        while let Some(respuesta) = dudosos.join_next().await {
            if let Ok((huella, recuento, false)) = respuesta {
                contados.insert(huella.as_string(), recuento);
            }
        }
        contados
    }

    fn callados(&self) -> HashSet<String> {
        let mut todos = self
            .inner
            .callados
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        todos.retain(|_, cuando| cuando.elapsed() < CALLADO);
        todos.keys().cloned().collect()
    }

    fn apuntar_callado(&self, url: String) {
        self.inner
            .callados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(url, Instant::now());
    }

    /// Con otra red, los que no contestaban pueden contestar.
    pub(super) fn olvidar_callados(&self) {
        self.inner
            .callados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uno(huella: char, rastreadores: &[&str]) -> PorContar {
        PorContar {
            infohash: huella.to_string().repeat(40),
            rastreadores: rastreadores.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn a_los_publicos_por_todos_y_a_los_suyos_solo_por_el() {
        let publicos: Vec<String> = (0..12)
            .map(|i| format!("udp://p{i}.ejemplo.org:1/announce"))
            .collect();
        let callados = HashSet::from([publicos[0].clone()]);
        let suyo = "https://suyo.ejemplo.org/announce";
        let cuales = [
            uno('a', &[]),
            uno('b', &[suyo, &publicos[1]]),
            // Con su clave: ni a los públicos ni a nadie.
            uno(
                'c',
                &["https://privado.ejemplo.org/0123456789abcdef0123/announce"],
            ),
            uno('d', &["http://solo.i2p/announce"]),
            PorContar {
                infohash: "no es una huella".into(),
                rastreadores: vec![],
            },
        ];
        let reparto = repartir(&cuales, &publicos, &callados, vale);
        assert_eq!(reparto.len(), PUBLICOS + 1);
        assert!(
            reparto.iter().all(|(u, _)| *u != publicos[0]),
            "no contesta"
        );
        let (a, b): (Id20, Id20) = (
            "a".repeat(40).parse().unwrap(),
            "b".repeat(40).parse().unwrap(),
        );
        for (url, huellas) in &reparto {
            let esperado = if url == suyo { vec![b] } else { vec![a, b] };
            assert_eq!(*huellas, esperado, "{url}");
        }
        assert!(repartir(&cuales[2..], &publicos, &callados, vale).is_empty());
    }

    #[test]
    fn de_varios_vale_el_que_mas_conoce() {
        let mut d = Dicho::default();
        for (seeders, leechers) in [(3, 9), (18, 0), (0, 0)] {
            d.sumar(Scraped { seeders, leechers });
        }
        assert_eq!(d.contestan, 3);
        let Recuento {
            semillas, otros, ..
        } = d.recuento;
        assert_eq!((semillas, otros), (18, 9));
    }

    /// Un rastreador de este Mac: cuántos dice que hay de cada huella, y a quién manda a quien le pregunta.
    #[derive(Default)]
    struct Sabe {
        semillas: u32,
        gente: Vec<std::net::SocketAddr>,
        /// Las que le han preguntado, por su camino.
        preguntas: Vec<String>,
    }

    async fn rastreador(sabe: Arc<std::sync::Mutex<Sabe>>, huella: &str) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!(
            "http://{}/announce",
            escucha.local_addr().expect("dirección")
        );
        let huella: Id20 = huella.parse().expect("huella");
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                let mut pedido = vec![0; 4096];
                let n = c.read(&mut pedido).await.unwrap_or(0);
                let pedido = String::from_utf8_lossy(&pedido[..n]).into_owned();
                let camino = pedido.split(['?', ' ']).nth(1).unwrap_or_default();
                let mut cuerpo = Vec::new();
                {
                    let mut sabe = sabe.lock().unwrap();
                    sabe.preguntas.push(camino.to_owned());
                    let semillas = sabe.semillas;
                    if camino == "/scrape" {
                        cuerpo.extend(b"d5:filesd20:");
                        cuerpo.extend(huella.0);
                        let dice = format!("d8:completei{semillas}e10:incompletei1eeee");
                        cuerpo.extend(dice.bytes());
                    } else {
                        let cuantos = sabe.gente.len() * 6;
                        let dice = format!(
                            "d8:completei{semillas}e10:incompletei1e8:intervali1800e5:peers{cuantos}:"
                        );
                        cuerpo.extend(dice.bytes());
                        for uno in &sabe.gente {
                            let std::net::IpAddr::V4(ip) = uno.ip() else {
                                unreachable!("es de este Mac");
                            };
                            cuerpo.extend(ip.octets());
                            cuerpo.extend(uno.port().to_be_bytes());
                        }
                        cuerpo.push(b'e');
                    }
                }
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    cuerpo.len()
                );
                let _ = c.write_all(cabecera.as_bytes()).await;
                let _ = c.write_all(&cuerpo).await;
            }
        });
        url
    }

    /// Un puerto en el que no escucha nadie.
    fn muerto() -> String {
        let suyo = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        format!("http://{}/announce", suyo.local_addr().expect("dirección"))
    }

    async fn gestor_en(base: &std::path::Path) -> EngineManager {
        gestor_con_dht(base, None).await
    }

    async fn gestor_con_dht(
        base: &std::path::Path,
        dht: Option<librqbit::DhtSessionConfig>,
    ) -> EngineManager {
        crate::banco::EN_MARCHA.store(true, std::sync::atomic::Ordering::Relaxed);
        let opciones = librqbit::SessionOptions {
            disable_trackers: false,
            udp_on_loopback: true,
            dht,
            ..crate::manager::pruebas::opciones_local_aislada()
        };
        let motor = RqbitEngine::nueva_con_opciones(base.join("bajadas"), opciones)
            .await
            .expect("motor");
        let store = crate::store::Store::abrir(&base.join("undaload.db")).expect("store");
        let gestor = EngineManager::nueva(store)
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        *gestor.inner.rqbit_cache.write().await = Some(motor);
        gestor
    }

    fn base(que: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("undaload-t360-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        base
    }

    /// El de la web no vale: se enseña el de ahora, y de lo que no se puede saber no se dice nada.
    #[tokio::test(flavor = "multi_thread")]
    async fn se_pregunta_cuantos_hay_sin_entrar_en_el_torrent() {
        let base = base("cuenta");
        let gestor = gestor_en(&base).await;
        let (con, sin, nada) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        let sabe = |semillas| {
            Arc::new(std::sync::Mutex::new(Sabe {
                semillas,
                ..Sabe::default()
            }))
        };
        let (uno, dos, cero, otro_cero) = (sabe(3), sabe(18), sabe(0), sabe(0));
        let caido = muerto();
        let cuales = [
            PorContar {
                infohash: con.clone(),
                rastreadores: vec![
                    rastreador(uno.clone(), &con).await,
                    rastreador(dos.clone(), &con).await,
                    caido.clone(),
                ],
            },
            PorContar {
                infohash: sin.clone(),
                rastreadores: vec![
                    rastreador(cero, &sin).await,
                    rastreador(otro_cero, &sin).await,
                ],
            },
            PorContar {
                infohash: nada,
                rastreadores: vec![caido.clone()],
            },
        ];
        let contados = gestor.contar_gente(&cuales, |_| {}).await;
        let semillas = |h: &String| contados.get(h).map(|c| c.semillas);
        assert_eq!((semillas(&con), semillas(&sin)), (Some(18), Some(0)));
        assert_eq!(contados.len(), 2, "del tercero no se sabe: {contados:?}");
        // Otra vez lo mismo no se vuelve a preguntar: vale lo de hace un momento, con su hora.
        let otra_vez = gestor.contar_gente(&cuales, |_| {}).await;
        assert_eq!(otra_vez, contados);
        assert!((ahora() - contados[&con].cuando) < 60);
        assert_eq!(uno.lock().unwrap().preguntas, ["/scrape"], "sin apuntarse");
        // Al que no contesta no se le vuelve a preguntar hasta que cambie la red.
        assert!(gestor.callados().contains(&caido));
        gestor.olvidar_callados();
        assert!(gestor.callados().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un rastreador que oye la pregunta y no contesta nunca. Dice cuántas le han llegado.
    async fn mudo() -> (String, tokio::sync::watch::Receiver<usize>) {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!("http://{}/announce", escucha.local_addr().expect("suya"));
        let (cuenta, oidas) = tokio::sync::watch::channel(0);
        tokio::spawn(async move {
            let mut abiertas = Vec::new();
            while let Ok((c, _)) = escucha.accept().await {
                abiertas.push(c);
                cuenta.send_replace(abiertas.len());
            }
        });
        (url, oidas)
    }

    /// Al encender la búsqueda privada a media lista: lo que se preguntaba se deja, y lo que esperaba no llega a salir.
    #[tokio::test(flavor = "multi_thread")]
    async fn en_privado_no_se_pregunta_a_nadie_ni_lo_que_ya_esperaba() {
        let base = base("privado");
        let gestor = gestor_en(&base).await;
        let huella = "a".repeat(40);
        let sabe = Arc::new(std::sync::Mutex::new(Sabe {
            semillas: 3,
            ..Sabe::default()
        }));
        let por = |url: String| {
            [PorContar {
                infohash: huella.clone(),
                rastreadores: vec![url],
            }]
        };
        let (callado, mut oidas) = mudo().await;
        let en_marcha = tokio::spawn({
            let (gestor, cuales) = (gestor.clone(), por(callado));
            async move { gestor.contar_gente(&cuales, |_| {}).await }
        });
        oidas.wait_for(|n| *n == 1).await.expect("le llega");
        gestor.cierre().cerrar(true);
        let dejado = tokio::time::timeout(Duration::from_secs(2), en_marcha).await;
        assert!(
            dejado
                .expect("se deja en el acto")
                .expect("acaba")
                .is_empty()
        );

        let cuales = por(rastreador(sabe.clone(), &huella).await);
        assert!(gestor.contar_gente(&cuales, |_| {}).await.is_empty());
        assert!(sabe.lock().unwrap().preguntas.is_empty(), "no se entera");

        gestor.cierre().cerrar(false);
        assert_eq!(gestor.contar_gente(&cuales, |_| {}).await.len(), 1);
        assert_eq!(sabe.lock().unwrap().preguntas, ["/scrape"], "como siempre");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Una DHT entera en este Mac: cada uno contesta despacio con los siguientes, y nadie comparte nada. Dice a quién
    /// preguntar primero y por cuántas veces se ha preguntado por cada torrent.
    async fn red_dht(cerca: Id20) -> (String, Arc<std::sync::Mutex<Vec<Id20>>>) {
        const NODOS: usize = 40;
        fn trozo(m: &[u8], tras: &[u8]) -> Option<Vec<u8>> {
            let i = m.windows(tras.len()).position(|w| w == tras)? + tras.len();
            let dos = m[i..].iter().position(|b| *b == b':')? + i;
            let largo: usize = std::str::from_utf8(&m[i..dos]).ok()?.parse().ok()?;
            m.get(dos + 1..dos + 1 + largo).map(<[u8]>::to_vec)
        }
        let preguntas = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut canales = Vec::new();
        for _ in 0..NODOS {
            let suyo = tokio::net::UdpSocket::bind("127.0.0.1:0").await;
            canales.push(suyo.expect("canal"));
        }
        // Cada uno está algo más cerca que el anterior: siempre queda a quién preguntar.
        let quien = |i: usize| {
            let mut id = cerca.0;
            id[1] ^= u8::try_from(NODOS - i).expect("son pocos");
            id
        };
        let puertos: Vec<u16> = canales
            .iter()
            .map(|c| c.local_addr().expect("suya").port())
            .collect();
        for (i, canal) in canales.into_iter().enumerate() {
            let mut nodos = Vec::new();
            for j in (i + 1..NODOS).take(2) {
                nodos.extend(quien(j));
                nodos.extend([127, 0, 0, 1]);
                nodos.extend(puertos[j].to_be_bytes());
            }
            let (id, preguntas) = (quien(i), preguntas.clone());
            tokio::spawn(async move {
                let mut m = [0; 2048];
                while let Ok((n, a)) = canal.recv_from(&mut m).await {
                    let m = &m[..n];
                    let Some(t) = trozo(m, b"1:t") else { continue };
                    if let Some(h) = trozo(m, b"9:info_hash") {
                        let h = <[u8; 20]>::try_from(h).expect("veinte");
                        preguntas.lock().unwrap().push(Id20::new(h));
                        tokio::time::sleep(Duration::from_millis(60)).await;
                    }
                    let mut dice = b"d1:rd2:id20:".to_vec();
                    dice.extend(id);
                    dice.extend(format!("5:nodes{}:", nodos.len()).bytes());
                    dice.extend(&nodos);
                    dice.extend(format!("5:token1:xe1:t{}:", t.len()).bytes());
                    dice.extend(t);
                    dice.extend(b"1:y1:re");
                    let _ = canal.send_to(&dice, a).await;
                }
            });
        }
        (format!("127.0.0.1:{}", puertos[0]), preguntas)
    }

    /// De lo que nadie comparte se pregunta también en la DHT. Al encender la búsqueda privada, el motor deja de preguntar en
    /// ella por ese torrent, y con ella puesta no empieza.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_encender_la_privada_se_para_la_dht() {
        let base = base("dht");
        let huellas = ["a1".repeat(20), "a2".repeat(20), "a3".repeat(20)];
        let ids = huellas.clone().map(|h| h.parse::<Id20>().expect("huella"));
        let (primero, preguntas) = red_dht(ids[0]).await;
        let dht = librqbit::DhtSessionConfig {
            persistence: None,
            bootstrap_addrs: Some(vec![primero]),
            ..librqbit::DhtSessionConfig::default()
        };
        let gestor = gestor_con_dht(&base, Some(dht)).await;
        let cuantas = |id: Id20| {
            let todas = preguntas.lock().unwrap();
            todas.iter().filter(|p| **p == id).count()
        };
        let mut pedidos = Vec::new();
        for h in &huellas {
            let nadie = || Arc::new(std::sync::Mutex::new(Sabe::default()));
            pedidos.push([PorContar {
                infohash: h.clone(),
                rastreadores: vec![rastreador(nadie(), h).await, rastreador(nadie(), h).await],
            }]);
        }
        // Con ella apagada pregunta a unos cuantos: si no, lo de después no diría nada.
        let contado = gestor.contar_gente(&pedidos[0], |_| {}).await;
        assert_eq!(contado.len(), 1, "no lo comparte nadie, y se sabe");
        let enteras = cuantas(ids[0]);
        assert!(enteras > 5, "no se ha preguntado en la DHT: {enteras}");

        let en_marcha = tokio::spawn({
            let (gestor, suyo) = (gestor.clone(), pedidos[1].clone());
            async move { gestor.contar_gente(&suyo, |_| {}).await }
        });
        tokio::time::timeout(Duration::from_secs(5), async {
            while cuantas(ids[1]) < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("empieza a preguntar");
        gestor.cierre().cerrar(true);
        assert!(en_marcha.await.expect("acaba").is_empty());
        // Lo que ya iba por el cable.
        tokio::time::sleep(Duration::from_millis(30)).await;
        let al_encender = cuantas(ids[1]);
        assert!(al_encender < enteras, "no quedaba nada que parar");
        assert!(gestor.contar_gente(&pedidos[2], |_| {}).await.is_empty());
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(cuantas(ids[1]), al_encender, "ha seguido preguntando");
        assert_eq!(cuantas(ids[2]), 0, "con ella puesta no empieza");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Al principio no la comparte nadie, y con un rastreador muerto. Se cuenta qué pasa, no se rinde, y entra cuando
    /// aparece alguien.
    #[tokio::test(flavor = "multi_thread")]
    async fn un_magnet_sin_nadie_se_sigue_buscando_y_entra_cuando_aparece_alguien() {
        let base = base("aparece");
        let (emisor, hash, _) = crate::manager::pruebas::quien_comparte(&base).await;
        let sabe = Arc::new(std::sync::Mutex::new(Sabe::default()));
        let vivo = rastreador(sabe.clone(), &hash).await;
        let mut magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Obra");
        for url in [&vivo, &muerto()] {
            let url = undaload_sources::magnet::encode_component(url);
            magnet.push_str(&format!("&tr={url}"));
        }
        let gestor = gestor_en(&base).await;
        let busca = Arc::new(crate::busca::Busqueda::default());
        let alta = tokio::spawn({
            let (gestor, busca, magnet) = (gestor.clone(), busca.clone(), magnet.clone());
            async move { busca.en(gestor.agregar(&magnet, None)).await }
        });
        let hasta = async |que: &str, vale: &dyn Fn() -> bool| {
            let limite = Instant::now() + Duration::from_secs(20);
            while !vale() {
                assert!(Instant::now() < limite, "{que}: {:?}", busca.cuenta());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        hasta("contesta uno de dos", &|| busca.cuenta().contestan == 1).await;
        let cuenta = busca.cuenta();
        assert_eq!((cuenta.rastreadores, cuenta.hay_alguien()), (2, false));
        assert!(gestor.buscando() && !alta.is_finished());
        assert_eq!(
            crate::salud::sin_nadie(&cuenta),
            "Todavía nadie lo comparte; sigue buscando sola."
        );

        // Alguien, pero ya no está donde dice el rastreador.
        {
            let mut sabe = sabe.lock().unwrap();
            let ido = muerto();
            let ido = ido
                .trim_start_matches("http://")
                .trim_end_matches("/announce");
            (sabe.semillas, sabe.gente) = (1, vec![ido.parse().expect("dirección")]);
        }
        gestor.red_nueva().await;
        hasta("hay alguien y no contesta", &|| {
            busca.cuenta().no_contesta == 1
        })
        .await;
        assert_eq!((busca.cuenta().conocen, busca.cuenta().semillas), (1, 1));
        assert!(crate::salud::sin_nadie(&busca.cuenta()).contains("aún no contesta"));
        assert!(!alta.is_finished(), "no se rinde");

        // Y ahora de verdad.
        let suyo = emisor.session().listen_addr().expect("puerto");
        sabe.lock().unwrap().gente.push(suyo);
        gestor.red_nueva().await;
        let id = tokio::time::timeout(Duration::from_secs(30), alta)
            .await
            .expect("a tiempo")
            .expect("tarea")
            .expect("alta");
        assert_eq!(id, hash);
        assert!(!gestor.buscando(), "ya no se busca");
        assert!(gestor.inner.store.obtener(&hash).expect("leer").is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Cancelada, deja de preguntar.
    #[tokio::test(flavor = "multi_thread")]
    async fn cancelada_no_se_busca_mas() {
        let base = base("cancela");
        let gestor = gestor_en(&base).await;
        let busca = Arc::new(crate::busca::Busqueda::default());
        let magnet = format!("magnet:?xt=urn:btih:{}&dn=Nada", "d".repeat(40));
        let alta = tokio::spawn({
            let (gestor, busca) = (gestor.clone(), busca.clone());
            async move { busca.en(gestor.agregar(&magnet, None)).await }
        });
        while !gestor.buscando() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        alta.abort();
        let _ = alta.await;
        assert!(!gestor.buscando() && !busca.buscando());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Torrents libres que siempre tienen gente: Sintel, Big Buck Bunny, Tears of Steel y Cosmos Laundromat, de Blender.
    const LIBRES: [&str; 4] = [
        "08ada5a7a6183aae1e09d831df6748d566095a10",
        "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c",
        "209c8226b299b308beaf2b9cd3fb49212dbd13ec",
        "c9e15763f722f23e98a29decdfae341b98d53056",
    ];

    /// Con la DHT y los rastreadores de verdad, sin escuchar fuera de este Mac ni buscar en la red de casa.
    async fn gestor_en_vivo(base: &std::path::Path) -> EngineManager {
        let opciones = librqbit::SessionOptions {
            dht: Some(librqbit::DhtSessionConfig {
                persistence: None,
                ..librqbit::DhtSessionConfig::default()
            }),
            disable_trackers: false,
            magnets_ask_dht: true,
            udp_on_loopback: false,
            ..crate::manager::pruebas::opciones_local_aislada()
        };
        let motor = RqbitEngine::nueva_con_opciones(base.join("bajadas"), opciones)
            .await
            .expect("motor");
        let store = crate::store::Store::abrir(&base.join("undaload.db")).expect("store");
        let gestor = EngineManager::nueva(store)
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"))
            .con_rastreadores_publicos(true);
        *gestor.inner.rqbit_cache.write().await = Some(motor);
        gestor
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa la red"]
    async fn en_vivo_el_numero_es_el_de_ahora() {
        let base = base("vivo-cuenta");
        let gestor = gestor_en_vivo(&base).await;
        let nadie: Vec<String> = (1..=4)
            .map(|i| format!("{:040x}", 0xfeed_beef_0000_u64 + i))
            .collect();
        let cuales: Vec<PorContar> = LIBRES
            .iter()
            .map(|h| (*h).to_owned())
            .chain(nadie.clone())
            .map(|infohash| PorContar {
                infohash,
                rastreadores: vec![],
            })
            .collect();
        let empieza = Instant::now();
        let contados = gestor
            .contar_gente(&cuales, |ya| {
                println!("{:.1?} constan {}", empieza.elapsed(), ya.len());
            })
            .await;
        println!("{:.1?} {contados:#?}", empieza.elapsed());
        for h in LIBRES {
            assert!(contados[h].semillas > 0, "{h}");
        }
        for h in &nadie {
            assert!(contados.get(h).is_none_or(|c| c.semillas == 0), "{h}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un enlace que llega sin ningún rastreador.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa la red"]
    async fn en_vivo_un_magnet_pelado_se_sabe_que_trae() {
        let base = base("vivo-pelado");
        let gestor = gestor_en_vivo(&base).await;
        let mut todas = tokio::task::JoinSet::new();
        for h in LIBRES {
            let gestor = gestor.clone();
            todas.spawn(async move {
                let busca = Arc::new(crate::busca::Busqueda::default());
                let empieza = Instant::now();
                let magnet = format!("magnet:?xt=urn:btih:{h}");
                let trae = busca.en(gestor.mirar_magnet(&magnet));
                let trae = tokio::time::timeout(Duration::from_secs(120), trae).await;
                let nombre = trae.map(|t| t.map(|t| t.nombre));
                println!(
                    "{h} {:.1?} {nombre:?} {:?}",
                    empieza.elapsed(),
                    busca.cuenta()
                );
                assert!(matches!(nombre, Ok(Ok(_))));
            });
        }
        while let Some(una) = todas.join_next().await {
            una.expect("se sabe");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo que gasta una que no comparte nadie, con los rastreadores y la DHT de verdad: preguntando y esperando.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa la red y mide, no comprueba"]
    async fn en_vivo_lo_que_gasta_buscar_a_nadie() {
        use crate::rqbit::mil::uso;
        let base = base("vivo-gasto");
        let gestor = gestor_en_vivo(&base).await;
        let rato = async |que: &str| {
            let antes = uso();
            tokio::time::sleep(Duration::from_secs(20)).await;
            let ahora = uso();
            let cada = |i: usize| (ahora[i] - antes[i]) / 20.0;
            println!(
                "GASTO: {que}: {:.2} % de un núcleo, {:.1} Minstr/s, {:.1} despertares/s, {:.0} MB",
                cada(1) * 100.0,
                cada(2),
                cada(3),
                ahora[0]
            );
        };
        // Que la DHT acabe de arrancar.
        tokio::time::sleep(Duration::from_secs(30)).await;
        rato("sin buscar nada").await;
        let busca = Arc::new(crate::busca::Busqueda::default());
        let magnet = format!("magnet:?xt=urn:btih:{}&dn=Nada", "9b".repeat(20));
        let alta = tokio::spawn({
            let (gestor, busca) = (gestor.clone(), busca.clone());
            async move { busca.en(gestor.agregar(&magnet, None)).await }
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
        rato("preguntando").await;
        while busca.cuenta().vuelve_en.is_none() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        rato("esperando a que le toque").await;
        println!("GASTO: {:?}", busca.cuenta());
        alta.abort();
        let _ = std::fs::remove_dir_all(&base);
    }
}

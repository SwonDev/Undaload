//! Buscar en todos los servidores a la vez. aMule los recorre de uno en uno, uno cada tres cuartos de
//! segundo, y a cada uno le pregunta una vez; aquí contestan todos en menos de un segundo, y al que da
//! justo su tope se le vuelve a preguntar por clases de archivo, que es donde queda lo demás.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddrV4;
use std::time::Duration;

use futures_util::future::join_all;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::protocolo::{self, BUSQUEDAS, POR_MENSAJE, Pregunta, Tipo};

/// Lo que se espera la primera contestación de cada forma de preguntar.
const ESPERA: Duration = Duration::from_millis(900);
/// Sin llegar nada durante esto, el servidor ha terminado.
const SILENCIO: Duration = Duration::from_millis(350);
/// Entre dos preguntas al mismo servidor: son de gente que los paga de su bolsillo.
const PAUSA: Duration = Duration::from_millis(500);
/// Lo más que puede durar la lectura de una contestación.
const LECTURA: Duration = Duration::from_secs(4);
/// Lo más que se acepta de un servidor en una búsqueda.
const MAX_FILAS: usize = 3000;
/// El UDP de un servidor está cuatro puertos por encima del suyo.
pub(super) const HASTA_EL_UDP: u16 = 4;

/// Un archivo que ha dado un servidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallazgo {
    /// Quién lo dice.
    pub servidor: SocketAddrV4,
    /// Hash MD4 en minúsculas.
    pub hash: String,
    /// Nombre.
    pub nombre: String,
    /// Bytes.
    pub tamano: u64,
    /// Gente que lo tiene.
    pub fuentes: u64,
    /// De ellos, enteros.
    pub completas: u64,
    /// De 1 (falso) a 5; 0, sin nota.
    pub nota: u8,
}

/// Cómo ha ido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resumen {
    /// Servidores a los que se ha preguntado.
    pub preguntados: usize,
    /// Los que han contestado con algo.
    pub contestan: usize,
}

/// Pregunta a todos los `servidores` y entrega lo que llega. A los que dan su tope se les pregunta
/// otra vez por cada clase de `tipos`. Al soltar el futuro se deja de preguntar.
pub async fn preguntar(
    servidores: &[SocketAddrV4],
    pregunta: &Pregunta,
    tipos: &[Tipo],
    mut llega: impl FnMut(Vec<Hallazgo>),
) -> Resumen {
    let (envia, mut recibe) = unbounded_channel();
    let mut tareas = JoinSet::new();
    for servidor in servidores.iter().copied() {
        let (pregunta, tipos, envia) = (pregunta.clone(), tipos.to_vec(), envia.clone());
        tareas.spawn(async move { a_uno(servidor, &pregunta, &tipos, &envia).await });
    }
    drop(envia);
    let mut dan = HashSet::new();
    while let Some(hallazgos) = recibe.recv().await {
        if let Some(h) = hallazgos.first() {
            dan.insert(h.servidor);
        }
        llega(hallazgos);
    }
    Resumen {
        preguntados: servidores.len(),
        contestan: dan.len(),
    }
}

/// Pregunta a los servidores cuánta gente tiene cada archivo. Un canal por servidor para toda la búsqueda:
/// cada uno nuevo es otra conexión que el router de casa tiene que recordar unos minutos, y tiene sitio
/// para unas pocas miles.
pub struct Contador(Vec<(SocketAddrV4, UdpSocket)>);

impl Contador {
    /// Abre los canales.
    pub async fn abrir(servidores: &[SocketAddrV4]) -> Self {
        let mut canales = Vec::new();
        for servidor in servidores {
            if let Some(canal) = canal(*servidor).await {
                canales.push((*servidor, canal));
            }
        }
        Self(canales)
    }

    /// Cuánta gente dice cada servidor que tiene cada archivo. Contestan también cuando no lo tiene nadie,
    /// así que se distingue el cero del no saber. Como mucho [`POR_MENSAJE`] archivos.
    pub async fn contar(&self, archivos: &[(String, u64)]) -> Vec<(SocketAddrV4, String, u64)> {
        let archivos = &archivos[..archivos.len().min(POR_MENSAJE)];
        let Some(mensaje) = protocolo::pedir_gente(archivos) else {
            return Vec::new();
        };
        let pedidos: HashSet<&str> = archivos.iter().map(|(h, _)| h.as_str()).collect();
        let uno = async |(servidor, canal): &(SocketAddrV4, UdpSocket)| {
            let mut dicen: HashMap<String, u64> = HashMap::new();
            if canal.send(&mensaje).await.is_err() {
                return Vec::new();
            }
            let mut bufer = vec![0_u8; 65_536];
            let fin = Instant::now() + LECTURA;
            let mut hasta = Instant::now() + ESPERA;
            while dicen.len() < pedidos.len()
                && let Ok(Ok(n)) = tokio::time::timeout_at(hasta, canal.recv(&mut bufer)).await
            {
                for (hash, gente) in protocolo::leer_gente(&bufer[..n]) {
                    // Lo de una pregunta anterior que llega tarde no cuenta para esta.
                    if pedidos.contains(hash.as_str()) {
                        let suya = dicen.entry(hash).or_default();
                        *suya = (*suya).max(gente);
                    }
                }
                hasta = (Instant::now() + SILENCIO).min(fin);
            }
            dicen
                .into_iter()
                .map(|(h, n)| (*servidor, h, n))
                .collect::<Vec<_>>()
        };
        join_all(self.0.iter().map(uno)).await.concat()
    }
}

/// Un canal que solo oye a ese servidor: lo demás lo tira macOS sin llegar aquí.
pub(super) async fn canal(servidor: SocketAddrV4) -> Option<UdpSocket> {
    let puerto = servidor.port().checked_add(HASTA_EL_UDP)?;
    let canal = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    canal.connect((*servidor.ip(), puerto)).await.ok()?;
    Some(canal)
}

async fn a_uno(
    servidor: SocketAddrV4,
    pregunta: &Pregunta,
    tipos: &[Tipo],
    envia: &UnboundedSender<Vec<Hallazgo>>,
) {
    let Some(canal) = canal(servidor).await else {
        return;
    };
    let mut todos = HashSet::new();
    let mut manera = None;
    for orden in BUSQUEDAS {
        let mensaje = pregunta.mensaje(orden, None);
        let dados = una(&canal, servidor, &mensaje, &mut todos, envia).await;
        if !dados.is_empty() {
            manera = protocolo::a_tope(&dados).then_some(orden);
            break;
        }
    }
    let Some(orden) = manera else { return };
    for tipo in tipos {
        tokio::time::sleep(PAUSA).await;
        if todos.len() >= MAX_FILAS {
            return;
        }
        let mensaje = pregunta.mensaje(orden, Some(*tipo));
        una(&canal, servidor, &mensaje, &mut todos, envia).await;
    }
}

/// Manda una pregunta y lee hasta que el servidor calla. Devuelve los hashes de esta contestación.
async fn una(
    canal: &UdpSocket,
    servidor: SocketAddrV4,
    mensaje: &[u8],
    todos: &mut HashSet<String>,
    envia: &UnboundedSender<Vec<Hallazgo>>,
) -> HashSet<String> {
    let mut dados = HashSet::new();
    if canal.send(mensaje).await.is_err() {
        return dados;
    }
    let fin = Instant::now() + LECTURA;
    let mut hasta = Instant::now() + ESPERA;
    let mut bufer = vec![0_u8; 65_536];
    while let Ok(Ok(n)) = tokio::time::timeout_at(hasta, canal.recv(&mut bufer)).await {
        let mut nuevos = Vec::new();
        for f in protocolo::leer_resultados(&bufer[..n]) {
            dados.insert(f.hash.clone());
            if todos.len() < MAX_FILAS && todos.insert(f.hash.clone()) {
                nuevos.push(Hallazgo {
                    servidor,
                    hash: f.hash,
                    nombre: f.nombre,
                    tamano: f.tamano,
                    fuentes: f.fuentes,
                    completas: f.completas,
                    nota: f.nota,
                });
            }
        }
        if !nuevos.is_empty() && envia.send(nuevos).is_err() {
            break;
        }
        hasta = (Instant::now() + SILENCIO).min(fin);
    }
    dados
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ed2k::protocolo::tests::fila;

    /// Un servidor de mentira: contesta a cada orden lo que diga `responde`.
    async fn servidor(
        responde: impl Fn(&[u8]) -> Vec<Vec<u8>> + Send + 'static,
    ) -> (SocketAddrV4, tokio::task::JoinHandle<()>) {
        let canal = UdpSocket::bind("127.0.0.1:0").await.expect("canal");
        let puerto = canal.local_addr().expect("puerto").port();
        let tarea = tokio::spawn(async move {
            let mut bufer = [0_u8; 2048];
            while let Ok((n, quien)) = canal.recv_from(&mut bufer).await {
                for m in responde(&bufer[..n]) {
                    let _ = canal.send_to(&m, quien).await;
                }
            }
        });
        (
            SocketAddrV4::new([127, 0, 0, 1].into(), puerto - HASTA_EL_UDP),
            tarea,
        )
    }

    async fn todo(servidores: &[SocketAddrV4], tipos: &[Tipo]) -> (Vec<Hallazgo>, Resumen) {
        let mut hay = Vec::new();
        let p = Pregunta::leer("sintel").expect("pregunta");
        let resumen = preguntar(servidores, &p, tipos, |h| hay.extend(h)).await;
        (hay, resumen)
    }

    #[tokio::test]
    async fn al_que_da_su_tope_se_le_pregunta_por_clases() {
        let (a, _a) = servidor(|m| {
            let tipo = m.windows(5).any(|v| v == b"Video");
            let desde = if tipo { 10 } else { 0 };
            (desde..desde + 10)
                .map(|i| fila(i, "Sintel.mkv", 9, 1))
                .collect()
        })
        .await;
        let (b, _b) = servidor(|m| {
            assert!(!m.windows(5).any(|v| v == b"Video"), "no llegó a su tope");
            vec![fila(200, "Sintel otro.mkv", 9, 1)]
        })
        .await;
        let (hay, resumen) = todo(&[a, b], &[Tipo::Video]).await;
        assert_eq!(hay.len(), 21);
        assert_eq!((resumen.preguntados, resumen.contestan), (2, 2));
        assert_eq!(hay.iter().filter(|h| h.servidor == b).count(), 1);
    }

    #[tokio::test]
    async fn se_suma_lo_que_dice_cada_servidor_y_solo_de_lo_preguntado() {
        let dice = |n: u8| {
            move |_: &[u8]| {
                let de = |h: u8, n: u8| {
                    [
                        &[0xE3, 0x9B][..],
                        &[h; 16],
                        &[n],
                        &vec![1; usize::from(n) * 6],
                    ]
                    .concat()
                };
                vec![de(0xAA, n), de(0xCC, 9)]
            }
        };
        let (a, _a) = servidor(dice(3)).await;
        let (b, _b) = servidor(dice(0)).await;
        let contador = Contador::abrir(&[a, b]).await;
        let mut hay = contador.contar(&[("aa".repeat(16), 5)]).await;
        hay.sort_by_key(|(_, _, n)| *n);
        assert_eq!(hay, [(b, "aa".repeat(16), 0), (a, "aa".repeat(16), 3)]);
    }

    #[tokio::test]
    async fn al_que_no_entiende_una_forma_se_le_pregunta_con_otra() {
        let (a, _a) = servidor(|m| {
            (m[1] == 0x92)
                .then(|| fila(1, "Sintel.mkv", 9, 3))
                .into_iter()
                .collect()
        })
        .await;
        let (mudo, _m) = servidor(|_| vec![vec![0xE3], b"basura".to_vec()]).await;
        let (hay, resumen) = todo(&[a, mudo], &[]).await;
        assert_eq!((hay.len(), resumen.contestan), (1, 1));
        assert_eq!(hay[0].fuentes, 3);
    }
}

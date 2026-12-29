//! Encontrar las teles de casa preguntando a la vez a todos los aparatos, sin recorrer direcciones.
//!
//! Se pregunta solo mientras alguien está mirando la lista: al soltar la [`Busqueda`] se acaba.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep_until};

use super::casa::Red;
use super::{Clase, Medio, Tele, dlna, limpio, mdns};

const DE_GOOGLE: &str = "_googlecast._tcp.local";
const DE_APPLE: &str = "_airplay._tcp.local";
/// Lo que se le pide a cada aparato: que conteste solo si sabe reproducir.
const REPRODUCTORES: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";

/// Cuándo se pregunta. Una tele dormida o un wifi flojo se pierden la primera.
const RONDAS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(700),
    Duration::from_millis(2_500),
    Duration::from_millis(5_000),
];
/// Y después, mientras se siga mirando.
const DESPUES: Duration = Duration::from_secs(12);
/// Mientras macOS pregunta si se deja usar la red local, falla igual que si se hubiera dicho que no: antes de
/// contarlo hay que dar tiempo a contestar.
const POR_SI_PREGUNTA: Duration = Duration::from_secs(6);
/// Pasado esto sin nada, se dice que no aparece ninguna.
const ASENTADA: Duration = Duration::from_secs(8);
/// Sin contestar en este tiempo, ya no está.
const CADUCA: Duration = Duration::from_secs(45);
/// Más aparatos que en ninguna casa.
const MAX_TELES: usize = 64;
/// Descripciones que se piden a la vez.
const A_LA_VEZ: usize = 8;
const MAX_RESPUESTA: usize = 9_000;

/// A quién se pregunta y por qué redes.
#[derive(Clone, Debug)]
pub struct Destinos {
    /// Donde escuchan los aparatos de Google y los de Apple.
    pub mdns: SocketAddrV4,
    /// Donde escuchan los demás.
    pub ssdp: SocketAddrV4,
    /// Redes por las que se pregunta.
    pub redes: Vec<Red>,
}

impl Destinos {
    /// Los de las redes de casa. Al desarrollar no hay ninguno: no se pregunta a los aparatos de nadie.
    ///
    /// # Errors
    /// Si este Mac no está en una red de casa.
    pub async fn de_casa() -> Result<Self, Traba> {
        if crate::rqbit::solo_en_este_mac() {
            return Err(Traba::SinRed);
        }
        let redes = super::redes().await;
        if redes.is_empty() {
            return Err(Traba::SinRed);
        }
        Ok(Self {
            mdns: SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353),
            ssdp: SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900),
            redes,
        })
    }
}

/// Por qué no se puede buscar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Traba {
    /// Este Mac no está en ninguna red de casa.
    SinRed,
    /// macOS no deja usar la red local.
    SinPermiso,
}

/// Lo que se ha encontrado hasta ahora.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hallazgo {
    /// Las que se pueden elegir, por nombre.
    pub teles: Vec<Tele>,
    /// Cómo se llaman las de Apple, que se eligen en la lista de macOS.
    pub de_apple: Vec<String>,
    /// Ya ha dado tiempo a que contesten.
    pub asentada: bool,
    /// Por qué no se puede buscar.
    pub traba: Option<Traba>,
}

/// Una búsqueda en marcha. Al soltarla se deja de preguntar.
#[derive(Debug)]
pub struct Busqueda(JoinHandle<()>);

impl Drop for Busqueda {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Lo que llega de un aparato.
enum Llega {
    Google(mdns::Anuncio, Ipv4Addr, Red),
    Apple(mdns::Anuncio),
    /// Dónde está la descripción de uno de los demás.
    Otra(String, Ipv4Addr, Red),
    /// Lo que decía esa descripción.
    Descrita(String, Option<Box<Tele>>),
    /// No se ha podido preguntar por esa red.
    NoDeja(String, Option<Traba>),
    /// Por esa red ya se puede.
    Deja(String),
}

/// Busca en las redes de casa, o donde digan `destinos`, y avisa cada vez que cambia lo encontrado.
/// Hay que hacerlo dentro de un runtime de Tokio.
pub fn buscar(
    destinos: Option<Destinos>,
    avisar: impl Fn(Hallazgo) + Send + Sync + 'static,
) -> Busqueda {
    Busqueda(tokio::spawn(async move {
        let destinos = match destinos {
            Some(d) => Ok(d),
            None => Destinos::de_casa().await,
        };
        match destinos {
            Ok(d) => recoger(d, avisar).await,
            Err(traba) => avisar(Hallazgo {
                asentada: true,
                traba: Some(traba),
                ..Hallazgo::default()
            }),
        }
    }))
}

/// Las redes por las que no se puede preguntar ahora mismo, y por qué.
#[derive(Default)]
struct Trabas(HashMap<String, Option<Traba>>);

impl Trabas {
    /// Por qué no se puede buscar, si no se puede por ninguna y ya no es que macOS esté preguntando.
    fn cual(&self, redes: usize, pasado: Duration) -> Option<Traba> {
        if self.0.len() < redes || pasado < POR_SI_PREGUNTA {
            return None;
        }
        self.0.values().flatten().next().copied()
    }
}

/// Lo encontrado, y cuándo contestó cada uno por última vez.
#[derive(Default)]
struct Lista {
    teles: HashMap<String, (Tele, Instant)>,
    de_apple: HashMap<String, Instant>,
    /// De qué descripción salió cada una, para no pedirla dos veces.
    descritas: HashMap<String, Option<String>>,
}

impl Lista {
    fn apuntar(&mut self, tele: Tele) {
        if self.teles.len() < MAX_TELES || self.teles.contains_key(&tele.id) {
            self.teles.insert(tele.id.clone(), (tele, Instant::now()));
        }
    }

    fn caducar(&mut self) {
        self.teles.retain(|_, (_, visto)| visto.elapsed() < CADUCA);
        self.de_apple.retain(|_, visto| visto.elapsed() < CADUCA);
        let quedan: HashSet<&String> = self.teles.keys().collect();
        // La que vuelva a encenderse se vuelve a mirar.
        self.descritas
            .retain(|_, id| id.as_ref().is_none_or(|id| quedan.contains(id)));
    }

    fn hallazgo(&self, asentada: bool, traba: Option<Traba>) -> Hallazgo {
        let mut teles: Vec<Tele> = Vec::new();
        for (tele, _) in self.teles.values() {
            // Una tele que habla los dos idiomas es una: vale el de Google, que cuenta más cosas.
            let repetida = matches!(tele.medio, Medio::Dlna(_))
                && self
                    .teles
                    .values()
                    .any(|(t, _)| t.ip == tele.ip && matches!(t.medio, Medio::Cast { .. }));
            if !repetida {
                teles.push(tele.clone());
            }
        }
        teles.sort_by(|a, b| {
            let clave = |t: &Tele| {
                (
                    t.clase == Clase::Altavoz,
                    t.nombre.to_lowercase(),
                    t.id.clone(),
                )
            };
            clave(a).cmp(&clave(b))
        });
        let mut de_apple: Vec<String> = self.de_apple.keys().cloned().collect();
        de_apple.sort();
        Hallazgo {
            // Sin haber encontrado nada es una traba; si algo contesta, no lo es.
            traba: traba.filter(|_| teles.is_empty() && de_apple.is_empty()),
            teles,
            de_apple,
            asentada,
        }
    }
}

async fn recoger(destinos: Destinos, avisar: impl Fn(Hallazgo)) {
    let (envia, mut llega) = mpsc::channel(256);
    let mut oyentes = JoinSet::new();
    let redes = destinos.redes.len();
    for red in destinos.redes {
        oyentes.spawn(preguntar(red, destinos.mdns, destinos.ssdp, envia.clone()));
    }
    let turnos = Arc::new(tokio::sync::Semaphore::new(A_LA_VEZ));
    let mut descripciones = JoinSet::new();
    let mut lista = Lista::default();
    let mut trabas = Trabas::default();
    let mut dicho = Hallazgo::default();
    let empezada = Instant::now();
    let mut mirar = empezada + POR_SI_PREGUNTA;
    avisar(dicho.clone());
    loop {
        tokio::select! {
            llegado = llega.recv() => match llegado {
                None => return,
                Some(Llega::Google(anuncio, ip, red)) => {
                    if let Some(tele) = de_google(&anuncio, ip, red) {
                        lista.apuntar(tele);
                    }
                }
                Some(Llega::Apple(anuncio)) => {
                    let es_tele = anuncio.dato("model").is_none_or(|m| {
                        !["Mac", "iMac", "AudioAccessory", "iPhone", "iPad"].iter().any(|x| m.starts_with(x))
                    });
                    let nombre = limpio(&anuncio.nombre);
                    if es_tele && !nombre.is_empty() && lista.de_apple.len() < MAX_TELES {
                        lista.de_apple.insert(nombre, Instant::now());
                    }
                }
                Some(Llega::Otra(donde, ip, red)) => {
                    match lista.descritas.get(&donde) {
                        Some(Some(id)) => {
                            if let Some((_, visto)) = lista.teles.get_mut(id) {
                                *visto = Instant::now();
                            }
                        }
                        Some(None) => {}
                        None if lista.descritas.len() < MAX_TELES * 2 => {
                            lista.descritas.insert(donde.clone(), None);
                            let (envia, turnos) = (envia.clone(), turnos.clone());
                            descripciones.spawn(async move {
                                let _turno = turnos.acquire_owned().await;
                                let tele = dlna::describir(&red, &donde, ip).await;
                                let _ = envia.send(Llega::Descrita(donde, tele.map(Box::new))).await;
                            });
                        }
                        None => {}
                    }
                }
                Some(Llega::Descrita(donde, tele)) => {
                    // La que no contestó bien se vuelve a mirar en la ronda siguiente.
                    match tele {
                        Some(tele) => {
                            lista.descritas.insert(donde, Some(tele.id.clone()));
                            lista.apuntar(*tele);
                        }
                        None => { lista.descritas.remove(&donde); }
                    }
                }
                Some(Llega::NoDeja(red, traba)) => { trabas.0.insert(red, traba); }
                Some(Llega::Deja(red)) => { trabas.0.remove(&red); }
            },
            () = sleep_until(mirar) => {
                let ahora = Instant::now();
                mirar = if ahora < empezada + ASENTADA { empezada + ASENTADA } else { ahora + DESPUES };
                lista.caducar();
            }
        }
        while descripciones.try_join_next().is_some() {}
        let traba = trabas.cual(redes, empezada.elapsed());
        let asentada = empezada.elapsed() >= ASENTADA || traba.is_some();
        let hay = lista.hallazgo(asentada, traba);
        if hay != dicho {
            dicho = hay;
            avisar(dicho.clone());
        }
    }
}

/// Pregunta por una red y pasa lo que contesten.
async fn preguntar(
    red: Red,
    a_mdns: SocketAddrV4,
    a_ssdp: SocketAddrV4,
    envia: mpsc::Sender<Llega>,
) {
    // El primero ya no sale de la red de casa por sí mismo, y hay aparatos que exigen el máximo.
    let (Ok(uno), Ok(otro)) = (red.pregonero(255), red.pregonero(2)) else {
        let _ = envia.send(Llega::NoDeja(red.interfaz, None)).await;
        return;
    };
    let busca = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {a_ssdp}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {REPRODUCTORES}\r\n\r\n"
    );
    let preguntas = [mdns::pregunta(DE_GOOGLE), mdns::pregunta(DE_APPLE)];
    let empieza = Instant::now();
    let mut ronda = 0;
    let mut toca = empieza;
    let mut dicho = false;
    let (mut a, mut b) = (vec![0; MAX_RESPUESTA], vec![0; MAX_RESPUESTA]);
    loop {
        tokio::select! {
            () = sleep_until(toca) => {
                let mut fallos = Vec::new();
                for p in &preguntas {
                    fallos.extend(uno.send_to(p, SocketAddr::from(a_mdns)).await.err());
                }
                fallos.extend(otro.send_to(busca.as_bytes(), SocketAddr::from(a_ssdp)).await.err());
                let no_deja = fallos.len() == preguntas.len() + 1;
                if no_deja {
                    let traba = Llega::NoDeja(red.interfaz.clone(), que_pasa(&fallos));
                    let _ = envia.send(traba).await;
                } else if dicho {
                    let _ = envia.send(Llega::Deja(red.interfaz.clone())).await;
                }
                dicho = no_deja;
                ronda += 1;
                let despues = if no_deja { RONDAS[2] } else { DESPUES };
                toca = RONDAS.get(ronda).map_or_else(|| Instant::now() + despues, |r| empieza + *r);
            }
            r = recibir(&uno, &mut a) => if let Some((datos, ip)) = de_casa(r, &red) {
                for anuncio in mdns::leer(datos, DE_GOOGLE) {
                    let _ = envia.send(Llega::Google(anuncio, ip, red.clone())).await;
                }
                for anuncio in mdns::leer(datos, DE_APPLE) {
                    let _ = envia.send(Llega::Apple(anuncio)).await;
                }
            },
            r = recibir(&otro, &mut b) => if let Some((datos, ip)) = de_casa(r, &red)
                && let Some(donde) = donde_esta(datos)
            {
                let _ = envia.send(Llega::Otra(donde, ip, red.clone())).await;
            },
        }
    }
}

async fn recibir<'a>(por: &UdpSocket, en: &'a mut [u8]) -> Option<(&'a [u8], SocketAddr)> {
    match por.recv_from(en).await {
        Ok((n, de)) => Some((&en[..n], de)),
        Err(_) => {
            // Sin red falla al momento, una y otra vez.
            tokio::time::sleep(Duration::from_millis(200)).await;
            None
        }
    }
}

/// Lo que llega de fuera de esta red no cuenta.
fn de_casa<'a>(r: Option<(&'a [u8], SocketAddr)>, red: &Red) -> Option<(&'a [u8], Ipv4Addr)> {
    let (datos, SocketAddr::V4(de)) = r? else {
        return None;
    };
    red.contiene(*de.ip()).then_some((datos, *de.ip()))
}

/// Sin el permiso de «Red local», macOS contesta que no hay camino hasta ningún aparato.
fn que_pasa(fallos: &[std::io::Error]) -> Option<Traba> {
    let no_deja = |e: &std::io::Error| {
        matches!(
            e.kind(),
            ErrorKind::HostUnreachable | ErrorKind::PermissionDenied
        )
    };
    let sin_red = |e: &std::io::Error| {
        matches!(
            e.kind(),
            ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown | ErrorKind::AddrNotAvailable
        )
    };
    if fallos.iter().any(no_deja) {
        Some(Traba::SinPermiso)
    } else {
        fallos.iter().any(sin_red).then_some(Traba::SinRed)
    }
}

/// La dirección de la descripción, en una respuesta SSDP.
fn donde_esta(datos: &[u8]) -> Option<String> {
    let texto = std::str::from_utf8(datos).ok()?;
    let mut lineas = texto.split("\r\n");
    if !lineas.next()?.contains(" 200 ") {
        return None;
    }
    lineas.find_map(|l| {
        let (clave, valor) = l.split_once(':')?;
        clave
            .trim()
            .eq_ignore_ascii_case("location")
            .then(|| valor.trim().to_owned())
    })
}

fn de_google(anuncio: &mdns::Anuncio, ip: Ipv4Addr, red: Red) -> Option<Tele> {
    // Si dice estar en otra dirección es que contesta por otro: no se va adonde diga.
    if !anuncio.direcciones.is_empty() && !anuncio.direcciones.contains(&ip) {
        return None;
    }
    let puerto = anuncio.puerto.filter(|p| *p != 0)?;
    let nombre = limpio(anuncio.dato("fn").unwrap_or(&anuncio.nombre));
    let id = limpio(anuncio.dato("id").unwrap_or(&anuncio.nombre));
    // El primer bit dice si tiene pantalla.
    let con_pantalla = anuncio
        .dato("ca")
        .and_then(|c| c.parse::<u32>().ok())
        .is_none_or(|c| c & 1 == 1);
    (!nombre.is_empty() && !id.is_empty()).then(|| Tele {
        id: format!("g:{id}"),
        nombre,
        modelo: limpio(anuncio.dato("md").unwrap_or_default()),
        clase: if con_pantalla {
            Clase::Tele
        } else {
            Clase::Altavoz
        },
        ip,
        red,
        medio: Medio::Cast { puerto },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_una_respuesta_solo_interesa_donde_esta() {
        let r = b"HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLocation: http://192.168.1.7:1234/d.xml\r\n\r\n";
        assert_eq!(
            donde_esta(r).as_deref(),
            Some("http://192.168.1.7:1234/d.xml")
        );
        assert_eq!(
            donde_esta(b"NOTIFY * HTTP/1.1\r\nLOCATION: http://a\r\n\r\n"),
            None
        );
        assert_eq!(donde_esta(b"\xff\xfe"), None);
    }

    #[test]
    fn sin_permiso_no_es_lo_mismo_que_sin_red() {
        let e = |k: ErrorKind| [std::io::Error::from(k)];
        assert_eq!(
            que_pasa(&e(ErrorKind::HostUnreachable)),
            Some(Traba::SinPermiso)
        );
        assert_eq!(
            que_pasa(&e(ErrorKind::NetworkUnreachable)),
            Some(Traba::SinRed)
        );
        assert_eq!(que_pasa(&e(ErrorKind::Other)), None);
    }

    #[test]
    fn mientras_macos_pregunta_no_se_dice_que_no_deja() {
        let mut t = Trabas::default();
        let (pronto, tarde) = (Duration::from_secs(2), Duration::from_secs(7));
        t.0.insert("en0".into(), Some(Traba::SinPermiso));
        assert_eq!(t.cual(1, pronto), None, "puede estar preguntando");
        assert_eq!(t.cual(1, tarde), Some(Traba::SinPermiso));
        assert_eq!(t.cual(2, tarde), None, "por la otra red sí se puede");
        // Se ha dicho que sí.
        t.0.remove("en0");
        assert_eq!(t.cual(1, tarde), None);
    }

    #[tokio::test]
    async fn al_desarrollar_no_se_pregunta_a_los_aparatos_de_nadie() {
        assert_eq!(Destinos::de_casa().await.err(), Some(Traba::SinRed));
    }
}

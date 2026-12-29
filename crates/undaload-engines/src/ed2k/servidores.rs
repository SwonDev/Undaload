//! Qué servidores eD2k hay hoy y cuál conviene.
//!
//! Hay listas públicas con servidores que se hacen pasar por otros para ver qué busca la gente. Por
//! eso solo entra el que está en la lista de eMule Security, que los criba, o en otras dos a la vez;
//! y además tiene que contestar. El que da resultados para una palabra que no existe, fuera. Lo que la
//! persona añade se queda y lo que quita no vuelve.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;
use undaload_sources::net::{HttpTransport, Request, ReqwestTransport, ip_es_local};

use super::preguntar::canal;
use super::protocolo::{self, Estado, Lector, Pregunta, Valor, etiqueta};
use crate::Result;
use crate::fallos::OFalla as _;

/// Una lista pública y si basta con ella.
struct Lista {
    url: &'static str,
    basta: bool,
}

/// Las que están vivas y se renuevan. Peerates (casi todo muerto desde 2021) y server-met.de (parada
/// en 2025) no cuentan.
const LISTAS: [Lista; 4] = [
    Lista {
        url: "https://upd.emule-security.org/server.met",
        basta: true,
    },
    Lista {
        url: "https://shortypower.org/server.met",
        basta: false,
    },
    Lista {
        url: "https://emuling.gitlab.io/server.met",
        basta: false,
    },
    Lista {
        url: "https://www.gruk.org/server.met.gz",
        basta: false,
    },
];

const MAXIMO_LISTA: u64 = 1024 * 1024;
const MAX_SERVIDORES: usize = 400;
const PLAZO_LISTA: Duration = Duration::from_secs(8);
/// Lo que se espera a que un servidor diga cómo está, y las veces que se le pide.
const ESPERA_ESTADO: Duration = Duration::from_millis(1200);
const INTENTOS_ESTADO: usize = 2;
/// Con menos servidores callados que estos no se culpa a la red.
const MUDOS_PARA_CREERLO: usize = 3;
/// Cada cuánto se vuelven a bajar las listas.
const RENOVAR: Duration = Duration::from_secs(12 * 3600);

const PREFERENCIA: u8 = 0x0E;
const NOMBRE: u8 = 0x01;
const PRIMERO: u32 = 1;
const ULTIMO: u32 = 2;

/// Un servidor de una lista, con sus datos tal como venían.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    /// Su dirección.
    pub direccion: SocketAddrV4,
    /// Cómo se llama, si lo dice.
    pub nombre: String,
    etiquetas: u32,
    crudo: Vec<u8>,
}

impl Entrada {
    fn sola(direccion: SocketAddrV4) -> Self {
        Self {
            direccion,
            nombre: String::new(),
            etiquetas: 0,
            crudo: Vec::new(),
        }
    }
}

/// Lee un `server.met`, comprimido o no. Con algo que no se entiende, no vale ninguno.
fn leer_met(datos: &[u8]) -> Option<Vec<Entrada>> {
    let mut suelto = Vec::new();
    let datos = if datos.starts_with(&[0x1F, 0x8B]) {
        use std::io::Read as _;
        flate2::read::GzDecoder::new(datos)
            .take(MAXIMO_LISTA)
            .read_to_end(&mut suelto)
            .ok()?;
        &suelto
    } else {
        datos
    };
    let mut l = Lector::nuevo(datos);
    if !matches!(l.u8()?, 0x0E | 0xE0) {
        return None;
    }
    let cuantos = usize::try_from(l.u32()?).ok()?;
    if cuantos > MAX_SERVIDORES {
        return None;
    }
    let mut lista = Vec::new();
    for _ in 0..cuantos {
        let ip: [u8; 4] = l.trozo(4)?.try_into().ok()?;
        let puerto = l.u16()?;
        let mut e = Entrada::sola(SocketAddrV4::new(ip.into(), puerto));
        for _ in 0..l.u32()? {
            let mut fin = l.clone();
            let (clave, valor) = etiqueta(&mut fin)?;
            let trozo = l.trozo(fin.por - l.por)?;
            if clave == Some(PREFERENCIA) {
                continue;
            }
            if let (Some(NOMBRE), Valor::Texto(t)) = (clave, valor) {
                e.nombre = t.chars().filter(|c| !c.is_control()).take(80).collect();
            }
            e.crudo.extend(trozo);
            e.etiquetas += 1;
        }
        lista.push(e);
    }
    Some(lista)
}

/// Escribe el `server.met` que lee aMule, que se conecta por orden de preferencia y, a igualdad, por el
/// de la lista: el primero va delante de todos y los que no han contestado, detrás.
fn escribir_met(lista: &[(Entrada, bool)]) -> Vec<u8> {
    let mut salida = vec![0xE0];
    salida.extend(u32::try_from(lista.len()).unwrap_or(0).to_le_bytes());
    for (i, (e, contesta)) in lista.iter().enumerate() {
        salida.extend(e.direccion.ip().octets());
        salida.extend(e.direccion.port().to_le_bytes());
        let preferencia = match (i, contesta) {
            (_, false) => Some(ULTIMO),
            (0, true) => Some(PRIMERO),
            _ => None,
        };
        let cuantas = e.etiquetas + u32::from(preferencia.is_some());
        salida.extend(cuantas.to_le_bytes());
        salida.extend(&e.crudo);
        if let Some(p) = preferencia {
            salida.extend([0x03, 0x01, 0x00, PREFERENCIA]);
            salida.extend(p.to_le_bytes());
        }
    }
    salida
}

/// Deja los que avala una lista que basta o dos de las otras. Dos veces en la misma no son dos.
fn contrastar(listas: &[(bool, Vec<Entrada>)]) -> Vec<Entrada> {
    let mut votos: HashMap<SocketAddrV4, (Entrada, usize)> = HashMap::new();
    for (basta, lista) in listas {
        let mut vistos = HashSet::new();
        for e in lista.iter().filter(|e| vistos.insert(e.direccion)) {
            let peso = if *basta { 2 } else { 1 };
            votos
                .entry(e.direccion)
                .and_modify(|(_, v)| *v += peso)
                .or_insert_with(|| (e.clone(), peso));
        }
    }
    let mut salen: Vec<Entrada> = votos
        .into_values()
        .filter(|(_, v)| *v >= 2)
        .map(|(e, _)| e)
        .collect();
    salen.sort_by_key(|e| e.direccion);
    salen
}

/// Lo que ha pasado al preguntarle a un servidor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sondeo {
    Contesta(Estado, usize),
    Calla,
    /// Da resultados para una palabra que no existe.
    Inventa,
}

/// Lo que se sabe de cada servidor, de mejor a peor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sondeado {
    /// Cuál es.
    pub entrada: Entrada,
    /// Cómo está; nada si no ha contestado.
    pub estado: Option<Estado>,
    puntos: i32,
}

/// Pregunta a todos a la vez cómo están y los ordena. Los que se inventan resultados no salen.
async fn sondear(lista: Vec<Entrada>) -> Vec<Sondeado> {
    let azar = std::collections::hash_map::RandomState::new();
    let azar = std::hash::BuildHasher::hash_one(&azar, SystemTime::now());
    let mut tareas = JoinSet::new();
    for entrada in lista {
        tareas.spawn(async move {
            let sondeo = a_uno(entrada.direccion, azar).await;
            (entrada, sondeo)
        });
    }
    let mut salen: Vec<Sondeado> = tareas
        .join_all()
        .await
        .into_iter()
        .filter_map(|(entrada, sondeo)| match sondeo {
            Sondeo::Contesta(estado, de_golpe) => Some(Sondeado {
                entrada,
                estado: Some(estado),
                puntos: puntos(&estado, de_golpe),
            }),
            Sondeo::Calla => Some(Sondeado {
                entrada,
                estado: None,
                puntos: i32::MIN,
            }),
            Sondeo::Inventa => None,
        })
        .collect();
    salen.sort_by_key(|s| (std::cmp::Reverse(s.puntos), s.entrada.direccion));
    salen
}

async fn a_uno(direccion: SocketAddrV4, azar: u64) -> Sondeo {
    let Some(canal) = canal(direccion).await else {
        return Sondeo::Calla;
    };
    // Con esta mitad fija dicen también sus límites; la otra es la que nadie más sabe.
    let reto = 0x55AA_0000 | (azar as u32 & 0xFFFF);
    let mut bufer = vec![0_u8; 65_536];
    let mut estado = None;
    for _ in 0..INTENTOS_ESTADO {
        let salida = tokio::time::Instant::now();
        if canal.send(&protocolo::pedir_estado(reto)).await.is_err() {
            return Sondeo::Calla;
        }
        while let Ok(Ok(n)) =
            tokio::time::timeout_at(salida + ESPERA_ESTADO, canal.recv(&mut bufer)).await
        {
            if let Some(leido) = protocolo::leer_estado(&bufer[..n], reto) {
                let ms = u32::try_from(salida.elapsed().as_millis()).unwrap_or(u32::MAX);
                estado = Some(Estado { ms, ..leido });
                break;
            }
        }
        if estado.is_some() {
            break;
        }
    }
    let Some(estado) = estado else {
        return Sondeo::Calla;
    };
    if cuantos(&canal, &palabra_inventada(azar), &mut bufer).await > 0 {
        return Sondeo::Inventa;
    }
    let de_golpe = cuantos(&canal, "video", &mut bufer).await;
    Sondeo::Contesta(estado, de_golpe)
}

/// Cuántos archivos distintos da por `palabra`, de una sola vez.
async fn cuantos(canal: &tokio::net::UdpSocket, palabra: &str, bufer: &mut [u8]) -> usize {
    let Some(pregunta) = Pregunta::leer(palabra) else {
        return 0;
    };
    if canal.send(&pregunta.mensaje(0x92, None)).await.is_err() {
        return 0;
    }
    let mut dados = HashSet::new();
    let mut espera = Duration::from_millis(500);
    while let Ok(Ok(n)) = tokio::time::timeout(espera, canal.recv(bufer)).await {
        dados.extend(
            protocolo::leer_resultados(&bufer[..n])
                .into_iter()
                .map(|f| f.hash),
        );
        if dados.len() >= 300 {
            break;
        }
        espera = Duration::from_millis(150);
    }
    dados.len()
}

fn palabra_inventada(azar: u64) -> String {
    let mut resto = azar;
    let letras: String = (0..13)
        .map(|_| {
            let letra = b"bcdfghjklmnpqrstvwxz"[(resto % 20) as usize];
            resto /= 20;
            char::from(letra)
        })
        .collect();
    format!("q{letras}")
}

/// Cuánto conviene estar conectado a un servidor.
///
/// Por UDP se pregunta a todos, así que lo que decide es lo que solo da al conectado: hasta 300
/// archivos por búsqueda, menos los que ya da por UDP. Medido el 22-dic-2026 sobre lo que dan todos
/// los demás: eNode, que da 100 por UDP, añade unos 110; los que dan 10, unos 235. Cuentan también la
/// gente (con ID baja solo se llega a la de este servidor) y los archivos, y no conviene uno que esté
/// lleno, que echa a gente, ni uno que apunte pocos archivos de cada persona.
fn puntos(e: &Estado, de_golpe: usize) -> i32 {
    let peso = |n: u32, veces: f64| (f64::from(n.max(1)).log10() * veces) as i32;
    let solo_conectado = i32::try_from(300_usize.saturating_sub(de_golpe)).unwrap_or(0);
    let lleno = e.maximo > 0 && f64::from(e.usuarios) >= f64::from(e.maximo) * 0.95;
    peso(e.usuarios, 20.0) + peso(e.archivos, 10.0) + solo_conectado / 6
        - i32::from(lleno) * 40
        - i32::from((1..10_000).contains(&e.limite)) * 15
        - i32::try_from(e.ms / 25).unwrap_or(40).min(40)
}

/// Lo que la persona ha dicho de los servidores, y los de la última vez.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Libreta {
    /// Los que añadió ella.
    suyos: Vec<SocketAddrV4>,
    /// Los que quitó.
    quitados: Vec<SocketAddrV4>,
    /// Segundos desde 1970 de la última vez que se contrastaron las listas.
    contrastada: u64,
}

fn ruta_libreta(config: &Path) -> PathBuf {
    config.join("servidores.json")
}

impl Libreta {
    /// La guardada; nada si nunca se ha hecho o no se puede leer.
    fn abrir(config: &Path) -> Option<Self> {
        crate::guardado::leer(&ruta_libreta(config), |b| serde_json::from_slice(b).ok())
    }

    fn guardar(&self, config: &Path) -> Result<()> {
        crate::guardado::guardar(&ruta_libreta(config), &serde_json::to_vec_pretty(self)?)
    }

    fn caducada(&self) -> bool {
        // Un reloj que va hacia atrás no la deja vieja para siempre.
        ahora().abs_diff(self.contrastada) >= RENOVAR.as_secs()
    }
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// La persona añade un servidor.
///
/// # Errors
/// Si no se puede guardar.
pub fn anadir(config: &Path, direccion: SocketAddrV4) -> Result<()> {
    let mut l = Libreta::abrir(config).unwrap_or_default();
    l.quitados.retain(|d| *d != direccion);
    if !l.suyos.contains(&direccion) {
        l.suyos.push(direccion);
    }
    l.guardar(config)
}

/// La persona quita un servidor: no vuelve aunque esté en las listas.
///
/// # Errors
/// Si no se puede guardar.
pub fn quitar(config: &Path, direccion: SocketAddrV4) -> Result<()> {
    let mut l = Libreta::abrir(config).unwrap_or_default();
    l.suyos.retain(|d| *d != direccion);
    if !l.quitados.contains(&direccion) {
        l.quitados.push(direccion);
    }
    l.guardar(config)
}

/// ¿Es un servidor de Internet, y no algo de casa?
#[must_use]
pub fn es_de_internet(direccion: SocketAddrV4) -> bool {
    !ip_es_local(IpAddr::V4(*direccion.ip())) && direccion.port() > 0
}

/// Baja las listas y las contrasta. Con la buena caída valen las demás, que se confirman entre sí.
async fn de_las_listas() -> Vec<Entrada> {
    let mut tareas = JoinSet::new();
    for lista in LISTAS {
        tareas.spawn(async move { bajar(lista.url).await.ok().map(|l| (lista.basta, l)) });
    }
    let listas: Vec<_> = tareas.join_all().await.into_iter().flatten().collect();
    contrastar(&listas)
}

/// Lo mismo por la red que se diga, sin esperar a las demás si contesta la que basta.
pub(super) async fn por_otra_red(
    red: &Arc<dyn HttpTransport>,
    plazo: Duration,
    config: Option<&Path>,
) -> Vec<SocketAddrV4> {
    let mut tareas = JoinSet::new();
    for lista in LISTAS {
        let red = red.clone();
        tareas.spawn(async move {
            let pedido =
                Request::get(lista.url, vec![]).with_max_response_bytes(MAXIMO_LISTA as usize);
            let r = tokio::time::timeout(plazo, red.get_no_redirect(pedido))
                .await
                .ok()?
                .ok()?;
            let leida = (r.status == 200).then(|| leer_met(&r.body)).flatten()?;
            Some((lista.basta, leida))
        });
    }
    let mut listas = Vec::new();
    while let Some(fin) = tareas.join_next().await {
        listas.extend(fin.ok().flatten());
        if listas.iter().any(|(basta, _)| *basta) {
            break;
        }
    }
    let quitados = config.and_then(Libreta::abrir).unwrap_or_default().quitados;
    let hay = contrastar(&listas).into_iter().map(|e| e.direccion);
    hay.filter(|d| es_de_internet(*d) && !quitados.contains(d))
        .collect()
}

async fn bajar(url: &str) -> Result<Vec<Entrada>> {
    let pedido = Request::get(url, vec![]).with_max_response_bytes(MAXIMO_LISTA as usize);
    let red = ReqwestTransport::new(PLAZO_LISTA, None).solo_publico();
    let respuesta = red
        .get_no_redirect(pedido)
        .await
        .o_falla("no se pudo descargar la lista de servidores")?;
    if respuesta.status != 200 {
        return Err(format!("la lista de servidores contesta {}", respuesta.status).into());
    }
    leer_met(&respuesta.body).ok_or_else(|| "la lista de servidores no se entiende".into())
}

/// Los servidores, de mejor a peor, y si para saberlo se ha llegado a la web.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PuestaAlDia {
    pub(crate) servidores: Vec<Sondeado>,
    /// Se han podido bajar las listas, que van por el puerto de las páginas web.
    pub(crate) hay_web: bool,
}

impl PuestaAlDia {
    /// La web contesta y de los servidores repartidos por el mundo no contesta ninguno: no están todos
    /// caídos, algo en esta red no los deja pasar. Si la lista de bloqueo deja muy pocos a los que
    /// preguntar, no se puede saber.
    pub(crate) fn hay_un_filtro(&self) -> bool {
        self.hay_web
            && self.servidores.len() >= MUDOS_PARA_CREERLO
            && self.servidores.iter().all(|s| s.estado.is_none())
    }
}

fn leer_guardados(met: &Path) -> Vec<Entrada> {
    std::fs::metadata(met)
        .ok()
        .filter(|m| m.len() <= MAXIMO_LISTA)
        .and_then(|_| std::fs::read(met).ok())
        .and_then(|datos| leer_met(&datos))
        .unwrap_or_default()
}

/// Los de la última vez, de mejor a peor y sin preguntarles cómo están: los que ya no contesten callarán.
pub(crate) fn guardados(config: &Path) -> Vec<SocketAddrV4> {
    let quitados = Libreta::abrir(config).unwrap_or_default().quitados;
    leer_guardados(&config.join("server.met"))
        .into_iter()
        .map(|e| e.direccion)
        .filter(|d| es_de_internet(*d) && !quitados.contains(d))
        .collect()
}

/// Pone al día el `server.met` de `config` y devuelve los servidores de mejor a peor. Si `renovar` o las
/// listas ya son viejas, se bajan; si no, se comprueban los que hay. Sin red queda como estaba.
///
/// `vetada` dice si la lista de bloqueo de la persona aparta una dirección.
///
/// # Errors
/// Si no se puede escribir en `config`.
pub(crate) async fn poner_al_dia(
    config: &Path,
    renovar: bool,
    vetada: impl Fn(Ipv4Addr) -> bool,
) -> Result<PuestaAlDia> {
    let met = config.join("server.met");
    let guardados = leer_guardados(&met);
    let abierta = Libreta::abrir(config);
    let primera = abierta.is_none();
    let mut libreta = abierta.unwrap_or_default();
    let mut lista = guardados.clone();
    let mut hay_web = false;
    if renovar || libreta.caducada() || guardados.is_empty() {
        let nuevos = de_las_listas().await;
        hay_web = !nuevos.is_empty();
        if !nuevos.is_empty() {
            let en_listas: HashSet<_> = nuevos.iter().map(|e| e.direccion).collect();
            if primera {
                // Antes no se apuntaba quién había puesto cada uno, y aMule no añade ninguno por su
                // cuenta: lo que no esté en las listas puede ser de la persona.
                let suyos = guardados.iter().map(|e| e.direccion);
                libreta.suyos = suyos.filter(|d| !en_listas.contains(d)).collect();
            }
            lista = nuevos;
            lista.extend(
                guardados
                    .into_iter()
                    .filter(|e| libreta.suyos.contains(&e.direccion)),
            );
            libreta.contrastada = ahora();
        }
    }
    for suyo in &libreta.suyos {
        if !lista.iter().any(|e| e.direccion == *suyo) {
            lista.push(Entrada::sola(*suyo));
        }
    }
    let mut vistos = HashSet::new();
    lista.retain(|e| {
        es_de_internet(e.direccion)
            && !libreta.quitados.contains(&e.direccion)
            && !vetada(*e.direccion.ip())
            && vistos.insert(e.direccion)
    });
    let sondeados = sondear(lista).await;
    // Sin red no contesta nadie: que eso no desordene lo que se sabía.
    if sondeados.iter().any(|s| s.estado.is_some()) {
        let orden: Vec<_> = sondeados
            .iter()
            .map(|s| (s.entrada.clone(), s.estado.is_some()))
            .collect();
        crate::guardado::guardar(&met, &escribir_met(&orden))?;
        libreta.guardar(config)?;
    }
    Ok(PuestaAlDia {
        servidores: sondeados,
        hay_web,
    })
}

/// Servidores que contestan, en ese orden.
#[cfg(test)]
pub(crate) fn de_prueba(direcciones: &[&str]) -> Vec<Sondeado> {
    direcciones
        .iter()
        .map(|d| Sondeado {
            entrada: Entrada::sola(d.parse().expect("dirección")),
            estado: Some(Estado::default()),
            puntos: 0,
        })
        .collect()
}

/// Un `server.met` con esos.
#[cfg(test)]
pub(crate) fn met_de_prueba(direcciones: &[&str]) -> Vec<u8> {
    let entrada = |d: &&str| (Entrada::sola(d.parse().expect("dirección")), true);
    escribir_met(&direcciones.iter().map(entrada).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(texto: &str) -> SocketAddrV4 {
        texto.parse().expect("dirección")
    }

    fn entrada(texto: &str) -> Entrada {
        let mut e = Entrada::sola(dir(texto));
        e.nombre = "Uno".to_owned();
        e.etiquetas = 1;
        e.crudo = [&[0x02, 1, 0, NOMBRE, 3, 0][..], b"Uno"].concat();
        e
    }

    /// [`bajar`] no sigue a donde la manden: si alguna no contesta cifrada, no se pide de otra manera.
    #[test]
    fn todas_las_listas_se_piden_cifradas() {
        assert!(LISTAS.iter().all(|l| l.url.starts_with("https://")));
    }

    #[test]
    fn los_de_la_ultima_vez_salen_en_su_orden_sin_los_quitados() {
        let config =
            std::env::temp_dir().join(format!("undaload-guardados-{}", std::process::id()));
        std::fs::create_dir_all(&config).expect("carpeta");
        assert!(guardados(&config).is_empty());
        let [mejor, quitado, de_casa, callado] = [
            "1.1.1.1:4661",
            "8.8.8.8:4661",
            "192.168.0.7:4661",
            "9.9.9.9:4661",
        ]
        .map(|d| d.parse::<SocketAddrV4>().expect("dirección"));
        let lista = [mejor, quitado, de_casa, callado].map(|d| (Entrada::sola(d), d != callado));
        std::fs::write(config.join("server.met"), escribir_met(&lista)).expect("lista");
        quitar(&config, quitado).expect("quitar");
        assert_eq!(guardados(&config), [mejor, callado]);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn el_met_se_lee_se_ordena_y_se_vuelve_a_leer() {
        let (a, b, c) = (
            entrada("203.0.113.5:4232"),
            entrada("203.0.113.6:4661"),
            entrada("203.0.113.7:4661"),
        );
        let met = escribir_met(&[(a.clone(), true), (b.clone(), true), (c.clone(), false)]);
        assert_eq!(
            leer_met(&met),
            Some(vec![a, b, c]),
            "la preferencia no se copia"
        );
        let antigua = [&[0x0E], &met[1..]].concat();
        assert_eq!(
            leer_met(&antigua),
            leer_met(&met),
            "la cabecera de los eMule viejos, que es la de shortypower"
        );
        let cuantas = |valor: u32| {
            let marca = [&[0x03, 1, 0, PREFERENCIA][..], &valor.to_le_bytes()].concat();
            met.windows(8).filter(|v| **v == marca).count()
        };
        assert_eq!((cuantas(PRIMERO), cuantas(ULTIMO)), (1, 1));
        let mut comprimido = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut comprimido, &met).expect("comprimir");
        assert_eq!(
            leer_met(&comprimido.finish().expect("fin")).map(|l| l.len()),
            Some(3)
        );
        for corte in 0..met.len() {
            assert_eq!(leer_met(&met[..corte]), None);
        }
        assert_eq!(leer_met(b"<!DOCTYPE html>"), None);
        assert_eq!(leer_met(&[0xE0, 0xFF, 0xFF, 0xFF, 0xFF]), None);
    }

    #[test]
    fn solo_entra_quien_avalan_la_buena_o_dos_de_las_otras() {
        let (bueno, dos, uno) = ("203.0.113.1:1", "203.0.113.2:2", "203.0.113.3:3");
        let lista = |d: &[&str]| d.iter().map(|d| entrada(d)).collect::<Vec<_>>();
        let salen = contrastar(&[
            (true, lista(&[bueno])),
            (false, lista(&[dos, uno, uno])),
            (false, lista(&[dos])),
        ]);
        let salen: Vec<_> = salen.iter().map(|e| e.direccion).collect();
        assert_eq!(salen, [dir(bueno), dir(dos)]);
    }

    #[test]
    fn conviene_el_que_mas_anade_y_no_uno_lleno() {
        let e = |usuarios, archivos, maximo, limite| Estado {
            usuarios,
            archivos,
            maximo,
            limite,
            ms: 145,
        };
        // Los de verdad, el 22-dic-2026.
        let enode = puntos(&e(27_754, 42_693_798, 300_000, 70_000), 100);
        let rust = puntos(&e(14_675, 5_120_480, 75_000, 1_000_000), 10);
        let sunrise = puntos(&e(53_648, 25_529_172, 55_000, 20_000), 30);
        let mazinga = puntos(&e(887, 322_809, 50_000, 6_000), 10);
        assert!(rust > enode, "{rust} {enode}");
        assert!(enode > sunrise, "está al 97 %: {enode} {sunrise}");
        assert!(sunrise > mazinga);
        let lejos = Estado {
            ms: 1100,
            ..e(14_675, 5_120_480, 75_000, 1_000_000)
        };
        assert!(puntos(&lejos, 10) < rust);
    }

    #[test]
    fn lo_que_dice_la_persona_se_recuerda() {
        let config = std::env::temp_dir().join(format!("undaload-libreta-{}", std::process::id()));
        let uno = dir("203.0.113.9:4661");
        assert_eq!(Libreta::abrir(&config), None);
        anadir(&config, uno).expect("añadir");
        anadir(&config, uno).expect("dos veces");
        assert_eq!(Libreta::abrir(&config).expect("libreta").suyos, [uno]);
        quitar(&config, uno).expect("quitar");
        let l = Libreta::abrir(&config).expect("libreta");
        assert_eq!((l.suyos.len(), l.quitados), (0, vec![uno]));
        assert!(l.contrastada == 0 && Libreta::abrir(&config).expect("libreta").caducada());
        // Una estropeada se aparta: dentro están los que puso y los que quitó la persona.
        std::fs::write(ruta_libreta(&config), "{roto").expect("dañar");
        anadir(&config, uno).expect("añadir");
        let apartada = crate::guardado::apartados(|r| r == ruta_libreta(&config));
        let esta = apartada[0].esta.as_ref().expect("apartada");
        assert_eq!(std::fs::read_to_string(esta).expect("leer"), "{roto");
        std::fs::remove_dir_all(&config).expect("limpiar");
    }

    #[test]
    fn un_filtro_es_que_haya_web_y_no_conteste_nadie() {
        let mudos = || {
            let mut lista = de_prueba(&["203.0.113.1:1", "203.0.113.2:2", "203.0.113.3:3"]);
            for s in &mut lista {
                s.estado = None;
            }
            lista
        };
        let con = |servidores, hay_web| {
            PuestaAlDia {
                servidores,
                hay_web,
            }
            .hay_un_filtro()
        };
        assert!(con(mudos(), true));
        assert!(!con(mudos(), false), "sin web es que no hay Internet");
        let mut uno = mudos();
        uno[1].estado = Some(Estado::default());
        assert!(!con(uno, true), "con uno que conteste, pasa");
        assert!(
            !con(Vec::new(), true),
            "la lista de bloqueo los aparta todos"
        );
        assert!(!con(mudos().split_off(1), true), "dos pueden estar caídos");
    }

    #[test]
    fn no_se_habla_con_nada_de_casa() {
        for malo in [
            "192.168.1.1:4661",
            "127.0.0.1:4661",
            "100.64.0.1:1",
            "203.0.113.1:0",
        ] {
            assert!(!es_de_internet(dir(malo)), "{malo}");
        }
        assert!(es_de_internet(dir("8.8.8.8:4661")));
    }

    #[tokio::test]
    async fn el_que_se_inventa_resultados_se_aparta() {
        use crate::ed2k::preguntar::HASTA_EL_UDP;
        let servidor = async |inventa: bool| {
            let canal = tokio::net::UdpSocket::bind("127.0.0.1:0")
                .await
                .expect("canal");
            let puerto = canal.local_addr().expect("puerto").port();
            tokio::spawn(async move {
                let mut b = [0_u8; 256];
                while let Ok((n, quien)) = canal.recv_from(&mut b).await {
                    let existe = b[..n].ends_with(b"video");
                    let m = if b[1] == protocolo::PEDIR_ESTADO {
                        let mut m = vec![0xE3, 0x97];
                        m.extend(&b[2..6]);
                        m.extend(500_u32.to_le_bytes());
                        m.extend(9000_u32.to_le_bytes());
                        m
                    } else if existe || inventa {
                        protocolo::tests::fila(1, "algo.avi", 5, 1)
                    } else {
                        continue;
                    };
                    let _ = canal.send_to(&m, quien).await;
                }
            });
            Entrada::sola(SocketAddrV4::new(
                Ipv4Addr::LOCALHOST,
                puerto - HASTA_EL_UDP,
            ))
        };
        let (bueno, malo) = (servidor(false).await, servidor(true).await);
        let callado = Entrada::sola(dir("127.0.0.1:9"));
        let salen = sondear(vec![callado.clone(), malo, bueno.clone()]).await;
        assert_eq!(salen.len(), 2);
        assert_eq!(salen[0].entrada, bueno);
        assert_eq!(salen[0].estado.expect("contesta").usuarios, 500);
        assert_eq!((&salen[1].entrada, salen[1].estado), (&callado, None));
    }
}

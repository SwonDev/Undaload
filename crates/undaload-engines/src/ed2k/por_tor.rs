//! Buscar en los servidores eD2k por Tor, para la búsqueda privada.
//!
//! Por Tor no va UDP, que es como pregunta [`super::preguntar()`]: hay que entrar en cada servidor, preguntar y salir. Se
//! entra sin nada que comparta ni que enlace con nadie: una identidad inventada para cada servidor y cada búsqueda, que
//! no es la de aMule. No se publica, no se piden fuentes y no se deja entrar a nadie.
//!
//! Cada servidor va por su propio camino de Tor. Si Tor no está, aquí no sale nada: qué se hace entonces lo decide quien
//! llama.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read as _};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::{JoinHandle, JoinSet};
use undaload_sources::net::HttpTransport;

use super::protocolo::{self, COMPRIMIDO, EDONKEY, Lector, Pregunta};
use super::{Hallazgo, Resumen, servidores};
use crate::camino::Flujo;
use crate::por_tor::Tor;

const ENTRAR: u8 = 0x01;
const RECHAZA: u8 = 0x05;
const BUSCAR: u8 = 0x16;
const DAME_MAS: u8 = 0x21;
const RESULTADOS: u8 = 0x33;
const ENTRASTE: u8 = 0x40;

/// Lo que se espera a que se abra la conexión. Medido el 28-12-2026: unos 6 s con Tor recién arrancado.
const ABRIR: Duration = Duration::from_secs(30);
/// Lo que se espera a que deje entrar: antes prueba si se llega a quien entra, y hay quien tarda 10 s en rendirse.
const ESPERA_ENTRAR: Duration = Duration::from_secs(25);
/// Lo que se espera cada contestación. Casi todos tardan menos de 1 s; el más lento, 9.
const ESPERA_CONTESTAR: Duration = Duration::from_secs(12);
/// Entre dos preguntas al mismo servidor: con cinco en cinco segundos, echa a quien las hace.
const PAUSA: Duration = Duration::from_secs(2);
/// Páginas que se le piden a un servidor. Cada una trae hasta 300 archivos.
const PAGINAS: usize = 3;
/// Servidores a los que se pregunta, de mejor a peor. Cada uno es un camino de Tor.
const SERVIDORES: usize = 24;
/// Lo más que puede ocupar un mensaje, y lo que hay dentro si viene comprimido.
const MENSAJE: u32 = 1024 * 1024;
const SUELTO: u64 = 4 * 1024 * 1024;
/// Mensajes que se leen esperando uno: los hay que saludan con treinta.
const SALUDOS: usize = 200;
/// El puerto que se dice tener, el de todos. No escucha nadie: se entra como quien no puede recibir.
const PUERTO: u16 = 4662;
const PLAZO_LISTA: Duration = Duration::from_secs(25);

fn roto(que: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, que)
}

/// Un mensaje. La memoria se va pidiendo según llega, no por lo que diga su tamaño.
async fn leer(flujo: &mut Box<dyn Flujo>) -> io::Result<(u8, Vec<u8>)> {
    let clase = flujo.read_u8().await?;
    let largo = flujo.read_u32_le().await?;
    if ![EDONKEY, COMPRIMIDO].contains(&clase) || !(1..=MENSAJE).contains(&largo) {
        return Err(roto("no es un mensaje de eD2k"));
    }
    let orden = flujo.read_u8().await?;
    let faltan = u64::from(largo - 1);
    let mut cuerpo = Vec::new();
    flujo.take(faltan).read_to_end(&mut cuerpo).await?;
    if cuerpo.len() as u64 != faltan {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if clase == COMPRIMIDO {
        let mut suelto = Vec::new();
        flate2::read::ZlibDecoder::new(&cuerpo[..])
            .take(SUELTO + 1)
            .read_to_end(&mut suelto)?;
        if suelto.len() as u64 > SUELTO {
            return Err(roto("ocupa demasiado"));
        }
        cuerpo = suelto;
    }
    Ok((orden, cuerpo))
}

/// Lee hasta que llegue `orden`, y se salta lo demás: saludos, anuncios y cuánta gente hay.
async fn hasta(flujo: &mut Box<dyn Flujo>, orden: u8) -> io::Result<Vec<u8>> {
    for _ in 0..SALUDOS {
        match leer(flujo).await? {
            (esta, cuerpo) if esta == orden => return Ok(cuerpo),
            (RECHAZA, _) => return Err(io::ErrorKind::ConnectionRefused.into()),
            _ => {}
        }
    }
    Err(roto("no contesta a lo que se le pide"))
}

async fn mandar(flujo: &mut Box<dyn Flujo>, orden: u8, cuerpo: &[u8]) -> io::Result<()> {
    let largo = u32::try_from(cuerpo.len() + 1).map_err(|_| roto("no cabe"))?;
    let mensaje = [&[EDONKEY][..], &largo.to_le_bytes(), &[orden], cuerpo].concat();
    flujo.write_all(&mensaje).await?;
    // Lo que va por Tor no sale hasta que se pide.
    flujo.flush().await
}

async fn pedir(flujo: &mut Box<dyn Flujo>, orden: u8, cuerpo: &[u8]) -> io::Result<Vec<u8>> {
    mandar(flujo, orden, cuerpo).await?;
    tokio::time::timeout(ESPERA_CONTESTAR, hasta(flujo, RESULTADOS)).await?
}

/// Lo que se dice al entrar: nadie, sin nada que compartir, y que se entienden los nombres con tildes, los archivos
/// grandes y lo comprimido.
fn presentacion() -> io::Result<Vec<u8>> {
    const NOMBRE: u8 = 0x01;
    const NUMEROS: [(u8, u32); 3] = [(0x11, 0x3C), (0x20, 0x0119), (0xFB, 0xC800)];
    let mut identidad = [0_u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut identidad)?;
    // Así las hacen todos: con otra cosa ahí sería fácil de distinguir.
    (identidad[5], identidad[14]) = (14, 111);
    let mut cuerpo = identidad.to_vec();
    cuerpo.extend(0_u32.to_le_bytes());
    cuerpo.extend(PUERTO.to_le_bytes());
    cuerpo.extend(4_u32.to_le_bytes());
    cuerpo.extend([0x02, 1, 0, NOMBRE]);
    protocolo::poner_texto(&mut cuerpo, "eMule");
    for (clave, valor) in NUMEROS {
        cuerpo.extend([0x03, 1, 0, clave]);
        cuerpo.extend(valor.to_le_bytes());
    }
    Ok(cuerpo)
}

async fn entrar(tor: &Tor, etiqueta: &str, servidor: SocketAddrV4) -> io::Result<Box<dyn Flujo>> {
    let ip = servidor.ip().to_string();
    let abrir = tor.abrir_como(etiqueta, &ip, servidor.port());
    let mut flujo = tokio::time::timeout(ABRIR, abrir).await??;
    mandar(&mut flujo, ENTRAR, &presentacion()?).await?;
    let dice = tokio::time::timeout(ESPERA_ENTRAR, hasta(&mut flujo, ENTRASTE)).await??;
    // Quien no da número no ha dejado entrar.
    match Lector::nuevo(&dice).u32() {
        Some(1..) => Ok(flujo),
        _ => Err(io::ErrorKind::ConnectionRefused.into()),
    }
}

async fn entrar_como_sea(tor: Tor, servidor: SocketAddrV4) -> Option<Box<dyn Flujo>> {
    let suya = format!("ed2k-{servidor}");
    match entrar(&tor, &suya, servidor).await {
        Ok(flujo) => Some(flujo),
        // Una vez más y por otro camino: hay quien corta según por dónde se le llega.
        Err(_) => entrar(&tor, &format!("{suya}-otra"), servidor).await.ok(),
    }
}

/// Una entrada en marcha o ya hecha. Al soltarla se cuelga.
struct Entrada {
    tarea: JoinHandle<Option<Box<dyn Flujo>>>,
}

impl Drop for Entrada {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

/// Donde se espera, ya dentro de cada servidor, a saber qué se busca: entrar es lo que tarda. Cada entrada vale para una
/// búsqueda, y la que no se usa se deja al rato.
#[derive(Default)]
pub(crate) struct Antesala {
    entradas: Mutex<HashMap<SocketAddrV4, Entrada>>,
    preparando: AtomicBool,
}

/// Lo que se espera dentro sin preguntar nada.
const VALE: Duration = Duration::from_secs(90);

impl Antesala {
    fn entradas(&self) -> MutexGuard<'_, HashMap<SocketAddrV4, Entrada>> {
        self.entradas.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// ¿Hay que prepararla? No, si ya se está en ello o hay gente dentro. Quien reciba un sí llama a [`Self::llenar`].
    pub(crate) fn toca(&self) -> bool {
        self.entradas().is_empty() && !self.preparando.swap(true, Ordering::AcqRel)
    }

    /// Entra en todos y se queda hasta que se pregunte o pase el rato. Sin servidores, solo dice que ya no se prepara.
    pub(crate) async fn llenar(&self, tor: &Tor, servidores: &[SocketAddrV4]) {
        for servidor in servidores.iter().copied().take(SERVIDORES) {
            let tarea = tokio::spawn(entrar_como_sea(tor.clone(), servidor));
            self.entradas().insert(servidor, Entrada { tarea });
        }
        self.preparando.store(false, Ordering::Release);
        if servidores.is_empty() {
            return;
        }
        let quienes = |a: &Self| -> HashMap<SocketAddrV4, tokio::task::Id> {
            let dentro = a.entradas();
            dentro.iter().map(|(s, e)| (*s, e.tarea.id())).collect()
        };
        let estas = quienes(self);
        tokio::time::sleep(VALE).await;
        // Las de otra tanda, preparadas después, tienen su propio rato.
        self.entradas()
            .retain(|s, e| estas.get(s) != Some(&e.tarea.id()));
    }

    pub(crate) fn vaciar(&self) {
        self.entradas().clear();
    }

    fn tomar(&self, servidor: SocketAddrV4) -> Option<Entrada> {
        self.entradas().remove(&servidor)
    }
}

/// Entra, si no se estaba ya dentro, pregunta y sale. Dice si ha contestado, aunque no tenga nada.
async fn a_uno(
    tor: Tor,
    esperaba: Option<Entrada>,
    servidor: SocketAddrV4,
    pregunta: &Pregunta,
    envia: &UnboundedSender<Vec<Hallazgo>>,
) -> bool {
    let dentro = match esperaba {
        Some(mut entrada) => (&mut entrada.tarea).await.ok().flatten(),
        None => entrar_como_sea(tor.clone(), servidor).await,
    };
    let Some(flujo) = dentro else { return false };
    if conversar(flujo, servidor, pregunta, envia).await {
        return true;
    }
    // Puede haberse cansado de esperar, y los hay que a veces dejan entrar y no contestan: medido, uno de cada nueve. Repetir
    // la pregunta no sirve; entrar por otro camino, sí. Una vez.
    match entrar(&tor, &format!("ed2k-{servidor}-otra"), servidor).await {
        Ok(flujo) => conversar(flujo, servidor, pregunta, envia).await,
        Err(_) => false,
    }
}

/// Pregunta a quien ya ha dejado entrar. Dice si ha contestado a lo primero.
async fn conversar(
    mut flujo: Box<dyn Flujo>,
    servidor: SocketAddrV4,
    pregunta: &Pregunta,
    envia: &UnboundedSender<Vec<Hallazgo>>,
) -> bool {
    let mut vistos = HashSet::new();
    let mut pide = (BUSCAR, pregunta.cuerpo(None));
    for pagina in 0..PAGINAS {
        if pagina > 0 {
            tokio::time::sleep(PAUSA).await;
        }
        let leida = pedir(&mut flujo, pide.0, &pide.1).await.ok();
        let Some((filas, quedan)) = leida.as_deref().and_then(protocolo::leer_lista) else {
            return pagina > 0;
        };
        let nuevos: Vec<Hallazgo> = filas
            .into_iter()
            .filter(|f| vistos.insert(f.hash.clone()))
            .map(|f| Hallazgo {
                servidor,
                hash: f.hash,
                nombre: f.nombre,
                tamano: f.tamano,
                fuentes: f.fuentes,
                completas: f.completas,
                nota: f.nota,
            })
            .collect();
        // Si repite la página, no tiene más aunque lo diga.
        let sigue = quedan && !nuevos.is_empty();
        if !nuevos.is_empty() && envia.send(nuevos).is_err() {
            break;
        }
        if !sigue {
            break;
        }
        pide = (DAME_MAS, Vec::new());
    }
    true
}

/// Pregunta a todos a la vez y entrega lo que llega. En el resumen, `contestan` cuenta también a los que dicen que no
/// tienen nada. Al soltar el futuro se cuelga a todos.
pub(crate) async fn preguntar(
    tor: &Tor,
    antesala: &Antesala,
    servidores: &[SocketAddrV4],
    pregunta: &Pregunta,
    mut llega: impl FnMut(Vec<Hallazgo>),
) -> Resumen {
    let servidores = &servidores[..servidores.len().min(SERVIDORES)];
    let (envia, mut recibe) = unbounded_channel();
    let mut tareas = JoinSet::new();
    for servidor in servidores.iter().copied() {
        let (tor, pregunta, envia) = (tor.clone(), pregunta.clone(), envia.clone());
        let esperaba = antesala.tomar(servidor);
        tareas.spawn(async move { a_uno(tor, esperaba, servidor, &pregunta, &envia).await });
    }
    drop(envia);
    while let Some(hallazgos) = recibe.recv().await {
        llega(hallazgos);
    }
    let contestan = tareas.join_all().await;
    Resumen {
        preguntados: servidores.len(),
        contestan: contestan.into_iter().filter(|c| *c).count(),
    }
}

/// Los servidores de hoy, contrastados igual que siempre pero con las listas pedidas por `red`. No se les pregunta cómo
/// están, que iría por UDP, ni se guardan: lo guardado es de aMule.
pub(crate) async fn servidores_de_hoy(
    red: &Arc<dyn HttpTransport>,
    config: Option<&Path>,
    vetada: impl Fn(Ipv4Addr) -> bool,
) -> Vec<SocketAddrV4> {
    let mut lista = servidores::por_otra_red(red, PLAZO_LISTA, config).await;
    lista.retain(|d| !vetada(*d.ip()));
    lista
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::camino::PorTor;
    use crate::ed2k::protocolo::tests::fila;
    use crate::salida::Salida;
    use tokio::sync::watch;
    use undaload_sources::red_privada::{EstadoTor, Via};

    /// Un archivo como va en la lista de un servidor: lo mismo que por UDP, sin su cabecera.
    fn archivo(hash: u8, nombre: &str) -> Vec<u8> {
        fila(hash, nombre, 9, 3)[2..].to_vec()
    }

    pub(crate) fn lista(archivos: &[(u8, &str)], quedan: bool) -> Vec<u8> {
        let mut m = u32::try_from(archivos.len())
            .expect("cabe")
            .to_le_bytes()
            .to_vec();
        m.extend(archivos.iter().flat_map(|(h, n)| archivo(*h, n)));
        m.push(u8::from(quedan));
        m
    }

    fn mensaje(orden: u8, cuerpo: &[u8]) -> Vec<u8> {
        let largo = u32::try_from(cuerpo.len() + 1).expect("cabe");
        [&[EDONKEY][..], &largo.to_le_bytes(), &[orden], cuerpo].concat()
    }

    fn comprimido(orden: u8, cuerpo: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut z, cuerpo).expect("comprime");
        let mut m = mensaje(orden, &z.finish().expect("acaba"));
        m[0] = COMPRIMIDO;
        m
    }

    type Oido = Arc<Mutex<Vec<(u8, Vec<u8>)>>>;

    /// Tor y, al otro lado, un servidor eD2k. Todo en memoria: a la red no se llega.
    pub(crate) struct DeMentira {
        pub tor: Tor,
        pub estado: watch::Sender<EstadoTor>,
        pub via: watch::Sender<Via>,
        pedidos: Arc<Mutex<Vec<String>>>,
    }

    impl DeMentira {
        pub(crate) fn pedidos(&self) -> Vec<String> {
            self.pedidos.lock().expect("cerrojo").clone()
        }
    }

    /// Contesta a cada orden lo que diga `responde`, que recibe también cuántas lleva oídas, de `trozo` en `trozo`
    /// bytes. Apunta lo que oye.
    pub(crate) fn servidor(
        trozo: usize,
        responde: impl Fn(u8, usize) -> Vec<u8> + Send + Sync + 'static,
    ) -> (DeMentira, Oido) {
        let (estado, via) = (
            watch::Sender::new(EstadoTor::Lista),
            watch::Sender::new(Via::Tor),
        );
        let (pedidos, oido): (Arc<Mutex<Vec<String>>>, Oido) = Default::default();
        let (suyos, suyo, responde) = (pedidos.clone(), oido.clone(), Arc::new(responde));
        let conectar: PorTor = Arc::new(move |quien, servidor, puerto, _| {
            let pide = format!("{quien} {servidor}:{puerto}");
            suyos.lock().expect("cerrojo").push(pide);
            let (cliente, otro) = tokio::io::duplex(64 * 1024);
            tokio::spawn(atender(otro, trozo, suyo.clone(), responde.clone()));
            Box::pin(async move { Ok(Box::new(cliente) as Box<dyn Flujo>) })
        });
        let salida = Salida::cerrada();
        let tor = Tor::nuevo(conectar, estado.subscribe(), via.subscribe(), salida);
        let mentira = DeMentira {
            tor,
            estado,
            via,
            pedidos,
        };
        (mentira, oido)
    }

    async fn atender(
        otro: tokio::io::DuplexStream,
        trozo: usize,
        oido: Oido,
        responde: Arc<impl Fn(u8, usize) -> Vec<u8>>,
    ) {
        let mut c: Box<dyn Flujo> = Box::new(otro);
        while let Ok((orden, cuerpo)) = leer(&mut c).await {
            let van = {
                let mut oido = oido.lock().expect("cerrojo");
                oido.push((orden, cuerpo));
                oido.len()
            };
            for parte in responde(orden, van).chunks(trozo) {
                if c.write_all(parte).await.is_err() {
                    return;
                }
                tokio::task::yield_now().await;
            }
        }
    }

    pub(crate) fn entrada() -> Vec<u8> {
        let saludo = mensaje(0x38, b"\x04\0Hola");
        [saludo, mensaje(ENTRASTE, &[7, 0, 0, 0, 1, 0, 0, 0])].concat()
    }

    /// El que contesta siempre lo mismo.
    pub(crate) fn siempre(cuerpo: Vec<u8>) -> impl Fn(u8, usize) -> Vec<u8> + Send + Sync {
        move |orden, _| match orden {
            ENTRAR => entrada(),
            _ => mensaje(RESULTADOS, &cuerpo),
        }
    }

    async fn todo(tor: &DeMentira, servidores: &[&str]) -> (Vec<Hallazgo>, Resumen) {
        con_antesala(tor, &Antesala::default(), servidores).await
    }

    async fn con_antesala(
        tor: &DeMentira,
        antesala: &Antesala,
        servidores: &[&str],
    ) -> (Vec<Hallazgo>, Resumen) {
        let servidores: Vec<_> = servidores
            .iter()
            .map(|s| s.parse().expect("dirección"))
            .collect();
        let mut hay = Vec::new();
        let p = Pregunta::leer("sintel").expect("pregunta");
        let resumen = preguntar(&tor.tor, antesala, &servidores, &p, |h| hay.extend(h)).await;
        (hay, resumen)
    }

    const UNO: &str = "203.0.113.5:4661";

    #[tokio::test]
    async fn cada_servidor_va_por_su_camino_y_ve_a_alguien_distinto() {
        let (tor, oido) = servidor(usize::MAX, siempre(lista(&[(1, "Sintel.mkv")], false)));
        let (hay, resumen) = todo(&tor, &[UNO, "203.0.113.6:4232"]).await;
        assert_eq!((hay.len(), resumen.contestan), (2, 2));
        assert_eq!((hay[0].nombre.as_str(), hay[0].tamano), ("Sintel.mkv", 9));
        todo(&tor, &[UNO]).await;
        let mut pedidos = tor.pedidos();
        pedidos.sort();
        assert_eq!(
            pedidos,
            [
                format!("ed2k-{UNO} {UNO}"),
                format!("ed2k-{UNO} {UNO}"),
                "ed2k-203.0.113.6:4232 203.0.113.6:4232".to_owned(),
            ]
        );
        let oido = oido.lock().expect("cerrojo").clone();
        let quien: HashSet<_> = oido
            .iter()
            .filter(|(o, _)| *o == ENTRAR)
            .map(|(_, c)| c[..16].to_vec())
            .collect();
        assert_eq!(quien.len(), 3, "una identidad para cada vez");
        // Entrar y buscar: ni ofrecer archivos (0x15) ni pedir fuentes (0x19).
        assert!(oido.iter().all(|(o, _)| [ENTRAR, BUSCAR].contains(o)));
        for (_, c) in oido.iter().filter(|(o, _)| *o == ENTRAR) {
            assert!(
                !String::from_utf8_lossy(c)
                    .to_lowercase()
                    .contains("undaload")
            );
        }
        let busca = oido.iter().find(|(o, _)| *o == BUSCAR).expect("busca");
        assert_eq!(busca.1, b"\x01\x06\0sintel");
    }

    #[tokio::test]
    async fn se_lee_lo_que_llega_a_trozos_y_lo_comprimido() {
        let varios = lista(&[(1, "Sintel.mkv"), (2, "Sintel 4K.mkv")], false);
        let (tor, _) = servidor(1, siempre(varios.clone()));
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 2);
        let (tor, _) = servidor(7, move |orden, _| match orden {
            ENTRAR => entrada(),
            _ => comprimido(RESULTADOS, &varios),
        });
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn se_piden_mas_paginas_y_quien_las_repite_no_da_vueltas() {
        // Cada vez uno nuevo y siempre «quedan más»: se para en el tope.
        let (tor, oido) = servidor(usize::MAX, |orden, van| match orden {
            ENTRAR => entrada(),
            _ => mensaje(RESULTADOS, &lista(&[(van as u8, "Sintel.mkv")], true)),
        });
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), PAGINAS);
        let mas = |o: &Oido| {
            let o = o.lock().expect("cerrojo");
            o.iter().filter(|(o, _)| *o == DAME_MAS).count()
        };
        assert_eq!(mas(&oido), PAGINAS - 1);
        let (tor, oido) = servidor(usize::MAX, siempre(lista(&[(1, "Sintel.mkv")], true)));
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 1);
        assert_eq!(mas(&oido), 1);
    }

    #[tokio::test]
    async fn uno_que_no_tiene_nada_ha_contestado() {
        let (tor, _) = servidor(usize::MAX, siempre(lista(&[], false)));
        let (hay, resumen) = todo(&tor, &[UNO]).await;
        assert_eq!((hay.len(), resumen.contestan), (0, 1));
    }

    #[tokio::test]
    async fn al_que_corta_al_entrar_se_le_prueba_por_otro_camino_una_vez() {
        let (tor, _) = servidor(usize::MAX, |_, van| match van {
            1 => mensaje(RECHAZA, &[]),
            2 => entrada(),
            _ => mensaje(RESULTADOS, &lista(&[(1, "Sintel.mkv")], false)),
        });
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 1);
        assert_eq!(
            tor.pedidos(),
            [
                format!("ed2k-{UNO} {UNO}"),
                format!("ed2k-{UNO}-otra {UNO}")
            ]
        );
        let (tor, _) = servidor(usize::MAX, |_, _| mensaje(RECHAZA, &[]));
        assert_eq!(todo(&tor, &[UNO]).await.1.contestan, 0);
        assert_eq!(tor.pedidos().len(), 2, "y no más");
        // Un número cero es que no ha dejado entrar.
        let (tor, _) = servidor(usize::MAX, |_, _| mensaje(ENTRASTE, &[0; 4]));
        assert_eq!(todo(&tor, &[UNO]).await.1.contestan, 0);
    }

    #[tokio::test]
    async fn lo_roto_y_lo_enorme_no_pasan() {
        let bomba = comprimido(RESULTADOS, &vec![0; SUELTO as usize + 10]);
        let mentira =
            |clase: u8, largo: u32| [&[clase][..], &largo.to_le_bytes(), &[0x33]].concat();
        for malo in [
            bomba,
            mentira(EDONKEY, 0),
            mentira(EDONKEY, MENSAJE + 1),
            mentira(EDONKEY, u32::MAX),
            mentira(0x47, 5),
            {
                let mut m = mensaje(RESULTADOS, b"esto no es zlib");
                m[0] = COMPRIMIDO;
                m
            },
            mensaje(RESULTADOS, &[1, 0]),
        ] {
            let (tor, _) = servidor(usize::MAX, move |orden, _| match orden {
                ENTRAR => entrada(),
                _ => malo.clone(),
            });
            let (hay, resumen) = todo(&tor, &[UNO]).await;
            assert_eq!((hay.len(), resumen.contestan), (0, 0));
        }
        // Dice que trae cuatro mil millones y trae uno: vale ese.
        let mut miente = lista(&[(1, "Sintel.mkv")], false);
        miente[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        miente.pop();
        let (tor, _) = servidor(usize::MAX, siempre(miente));
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn el_que_no_calla_y_el_que_no_contesta_se_dejan() {
        let (tor, _) = servidor(usize::MAX, |_, _| {
            mensaje(0x38, b"\0\0").repeat(SALUDOS + 1)
        });
        assert_eq!(todo(&tor, &[UNO]).await.1.contestan, 0);
        let (tor, _) = servidor(usize::MAX, |_, _| Vec::new());
        assert_eq!(todo(&tor, &[UNO]).await.1.contestan, 0);
    }

    /// Con Tor apagado, conectándose, avisando o ya por la normal, de aquí no sale nada por ningún sitio.
    #[tokio::test]
    async fn sin_tor_no_se_abre_ninguna_conexion() {
        let (tor, oido) = servidor(usize::MAX, siempre(lista(&[(1, "Sintel.mkv")], false)));
        let casos = [
            (EstadoTor::Apagada, Via::Tor),
            (EstadoTor::Conectando(3), Via::Tor),
            (EstadoTor::Lista, Via::Avisando),
            (EstadoTor::Lista, Via::Esperando),
            (EstadoTor::Lista, Via::Normal),
        ];
        for (estado, via) in casos {
            tor.estado.send_replace(estado);
            tor.via.send_replace(via);
            assert_eq!(
                todo(&tor, &[UNO]).await,
                (
                    vec![],
                    Resumen {
                        preguntados: 1,
                        contestan: 0
                    }
                )
            );
        }
        assert!(tor.pedidos().is_empty() && oido.lock().expect("cerrojo").is_empty());
    }

    /// Mientras se escribe se va entrando; al buscar solo falta preguntar, y cada entrada vale para una búsqueda.
    #[tokio::test(start_paused = true)]
    async fn se_entra_antes_de_buscar_y_solo_sirve_una_vez() {
        let (tor, oido) = servidor(usize::MAX, siempre(lista(&[(1, "Sintel.mkv")], false)));
        let ordenes = || {
            let oido = oido.lock().expect("cerrojo");
            oido.iter().map(|(o, _)| *o).collect::<Vec<_>>()
        };
        let antesala = Arc::new(Antesala::default());
        assert!(antesala.toca() && !antesala.toca(), "de una en una");
        let llena = |a: &Arc<Antesala>| {
            let (a, tor) = (a.clone(), tor.tor.clone());
            tokio::spawn(async move { a.llenar(&tor, &[UNO.parse().expect("dirección")]).await })
        };
        llena(&antesala);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(ordenes(), [ENTRAR], "dentro, y sin decir qué se busca");
        assert!(!antesala.toca(), "ya hay quien espera");
        assert_eq!(con_antesala(&tor, &antesala, &[UNO]).await.0.len(), 1);
        assert_eq!(ordenes(), [ENTRAR, BUSCAR]);
        assert_eq!(con_antesala(&tor, &antesala, &[UNO]).await.0.len(), 1);
        assert_eq!(ordenes(), [ENTRAR, BUSCAR, ENTRAR, BUSCAR]);
        // Si al final no se busca, se cuelga. Lo primero no se lleva por delante a lo que se preparó después.
        assert!(antesala.toca());
        llena(&antesala);
        tokio::time::sleep(VALE - Duration::from_secs(1)).await;
        assert!(!antesala.toca());
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(antesala.toca());
    }

    #[tokio::test(start_paused = true)]
    async fn si_se_canso_de_esperar_se_entra_otra_vez() {
        // A la primera pregunta cuelga.
        let (tor, _) = servidor(usize::MAX, |orden, van| match (orden, van) {
            (ENTRAR, _) => entrada(),
            (_, 2) => vec![0],
            _ => mensaje(RESULTADOS, &lista(&[(1, "Sintel.mkv")], false)),
        });
        let antesala = Arc::new(Antesala::default());
        let (a, t) = (antesala.clone(), tor.tor.clone());
        tokio::spawn(async move { a.llenar(&t, &[UNO.parse().expect("dirección")]).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(con_antesala(&tor, &antesala, &[UNO]).await.0.len(), 1);
        assert_eq!(tor.pedidos().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn al_que_deja_la_pregunta_sin_contestar_se_le_entra_otra_vez() {
        let (tor, oido) = servidor(usize::MAX, |orden, van| match (orden, van) {
            (ENTRAR, _) => entrada(),
            (_, 2) => Vec::new(),
            _ => mensaje(RESULTADOS, &lista(&[(1, "Sintel.mkv")], false)),
        });
        assert_eq!(todo(&tor, &[UNO]).await.0.len(), 1);
        let oido: Vec<u8> = oido.lock().expect("cerrojo").iter().map(|o| o.0).collect();
        assert_eq!(oido, [ENTRAR, BUSCAR, ENTRAR, BUSCAR]);
    }
}

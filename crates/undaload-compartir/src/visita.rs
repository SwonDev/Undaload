//! Quien recibe. Todo lo que llega se mide y se limpia: la otra parte puede no ser quien dice, o tener un
//! Undaload cambiado para hacer daño.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{CString, OsStr};
use std::fmt;
use std::fs::File;
use std::future::Future;
use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use undaload_sources::texto::no_ocupa;
use undaload_sources::veto::{Donde, NO, vetado};

use crate::catalogo::{MAX_ARCHIVOS, MAX_LETRAS, POR_CARPETA};
use crate::filtro::comparable;
use crate::invitacion::{Ficha, Quien};
use crate::protocolo::{
    self, Codigo, Hola, MAX_PAGINA, Peticion, SALUDO, TROZO, abrir_pagina, leer_respuesta, pedir,
};
use crate::ritmo::Ritmo;

/// Un flujo hasta quien da la carpeta.
pub trait Flujo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<F: AsyncRead + AsyncWrite + Unpin + Send> Flujo for F {}

type Futuro<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Por dónde se llega. `carril` distingue los que van a la vez: por Tor, cada uno por su circuito.
/// `intento` cambia al volver a abrirlo, para que no repita el mismo camino.
pub trait Camino: Send + Sync {
    fn abrir(&self, carril: usize, intento: u32) -> Futuro<'_, io::Result<Box<dyn Flujo>>>;
}

/// Por qué no se ha podido.
#[derive(Debug)]
#[non_exhaustive]
pub enum Fallo {
    /// La invitación no vale, se ha retirado o ha caducado.
    NoEntra,
    /// Quien la comparte la tiene en pausa o hay demasiada gente.
    AhoraNo,
    /// Lo que se da ha cambiado mientras se miraba.
    Cambiado,
    /// No se llega.
    Red(io::Error),
    /// Ha llegado algo que no es lo pedido.
    Raro(io::Error),
    /// No se puede guardar.
    Disco(io::Error),
    /// Se ha parado desde aquí.
    Parado,
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoEntra => "la invitación ya no vale: la han retirado o ha caducado",
            Self::AhoraNo => "quien la comparte la tiene en pausa",
            Self::Cambiado => "la carpeta ha cambiado mientras se miraba",
            Self::Red(_) => "no se llega a quien la comparte",
            Self::Raro(_) => "lo que ha llegado no es de fiar",
            Self::Disco(_) => "no se puede guardar en el disco",
            Self::Parado => "se ha parado",
        })
    }
}

impl std::error::Error for Fallo {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Red(e) | Self::Raro(e) | Self::Disco(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Fallo {
    fn from(e: io::Error) -> Self {
        // Los datos que no se entienden no son un corte: repetirlo daría lo mismo.
        match e.kind() {
            io::ErrorKind::InvalidData => Self::Raro(e),
            io::ErrorKind::PermissionDenied => Self::NoEntra,
            _ => Self::Red(e),
        }
    }
}

fn del_codigo(codigo: Codigo) -> Result<(), Fallo> {
    match codigo {
        Codigo::Bien => Ok(()),
        Codigo::NoEntra => Err(Fallo::NoEntra),
        Codigo::Cambiado => Err(Fallo::Cambiado),
        Codigo::AhoraNo => Err(Fallo::AhoraNo),
        Codigo::Mal => Err(Fallo::Raro(io::Error::other("no ha entendido la petición"))),
    }
}

/// Un archivo de la carpeta de otra persona, con el nombre ya limpio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ajeno {
    pub id: u32,
    /// Dónde irá, desde la carpeta y con `/`. No sube, no empieza por `/` y no se repite.
    pub ruta: String,
    pub tamano: u64,
    pub sello: u64,
}

/// Lo que hay en la carpeta de otra persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Escaparate {
    pub hola: Hola,
    pub archivos: Vec<Ajeno>,
    /// Los que no se han admitido por su nombre.
    pub rechazados: usize,
}

/// Más de esto no cabe en ningún Mac: es mentira.
const TAMANO_MAXIMO: u64 = 1 << 44;
const RUTA_MAXIMA: usize = 1_000;
const HONDO_MAXIMO: usize = 48;

/// Deja una ruta de otra persona en una que se puede crear aquí. `None` si intenta salirse o no se entiende.
#[must_use]
pub fn ruta_limpia(ruta: &str) -> Option<String> {
    if ruta.is_empty() || ruta.len() > RUTA_MAXIMA || ruta.contains('\0') {
        return None;
    }
    let partes: Vec<&str> = ruta.split('/').collect();
    if partes.len() > HONDO_MAXIMO {
        return None;
    }
    let mut limpias = Vec::with_capacity(partes.len());
    for parte in partes {
        if parte.is_empty() || parte == "." || parte == ".." || parte.len() > 255 {
            return None;
        }
        let limpia = nombre_limpio(parte);
        if limpia.is_empty() || limpia == "." || limpia == ".." {
            return None;
        }
        limpias.push(limpia);
    }
    Some(limpias.join("/"))
}

/// Sin letras que cambien el orden en que se lee («fdp.exe» como «exe.pdf»), sin controles y sin esconderse.
fn nombre_limpio(nombre: &str) -> String {
    let limpio: String = nombre
        .chars()
        .map(|c| match c {
            '\\' | ':' => '_',
            c if c.is_control() || no_ocupa(c) => '_',
            c => c,
        })
        .collect();
    let limpio = limpio.trim_end_matches([' ', '.']).trim_start();
    match limpio.strip_prefix('.') {
        Some(resto) => format!("_{resto}"),
        None => limpio.to_owned(),
    }
}

/// Junta las fichas que van llegando sin fiarse de ninguna.
#[derive(Default)]
struct Aduana {
    archivos: Vec<Ajeno>,
    numeros: HashSet<u32>,
    /// En minúsculas: en casi todos los Mac «A» y «a» son lo mismo.
    nombres: HashSet<String>,
    carpetas: HashSet<String>,
    /// De cada nombre repetido, el número que toca probar.
    repetidos: HashMap<String, u32>,
    /// Lo que ocupan las rutas y las carpetas que se guardan.
    letras: usize,
    rechazados: usize,
    bytes: u64,
}

impl Aduana {
    fn pasar(&mut self, (id, ruta, tamano, sello): protocolo::Ficha) -> Result<(), Fallo> {
        let mentira = |que: &'static str| Fallo::Raro(io::Error::other(que));
        if self.numeros.len() >= MAX_ARCHIVOS {
            return Err(mentira("dice que hay demasiados archivos"));
        }
        if !self.numeros.insert(id) {
            return Err(mentira("repite un archivo"));
        }
        self.bytes = self
            .bytes
            .checked_add(tamano)
            .filter(|b| tamano <= TAMANO_MAXIMO && *b <= TAMANO_MAXIMO)
            .ok_or_else(|| mentira("dice que ocupa más de lo posible"))?;
        // Ni se cuenta entre lo que no se ha podido aceptar.
        if vetado(&ruta, Donde::Corriente) {
            return Ok(());
        }
        let Some(ruta) = ruta_limpia(&ruta) else {
            self.rechazados += 1;
            return Ok(());
        };
        let bajo = comparable(&ruta);
        let encima: Vec<&str> = bajo
            .char_indices()
            .filter(|(_, c)| *c == '/')
            .map(|(i, _)| &bajo[..i])
            .collect();
        // Un archivo no puede ser también la carpeta de otro.
        if encima.iter().any(|c| self.nombres.contains(*c)) || self.carpetas.contains(&bajo) {
            self.rechazados += 1;
            return Ok(());
        }
        let nuevas: Vec<String> = encima
            .into_iter()
            .filter(|c| !self.carpetas.contains(*c))
            .map(str::to_owned)
            .collect();
        self.letras += ruta.len() + nuevas.iter().map(|c| c.len() + POR_CARPETA).sum::<usize>();
        if self.letras > MAX_LETRAS {
            return Err(mentira("sus nombres ocupan demasiado"));
        }
        let (tronco, extension) = match ruta
            .rsplit_once('/')
            .map_or(ruta.as_str(), |(_, n)| n)
            .rfind('.')
        {
            Some(i) if i > 0 => {
                let corte = ruta.len()
                    - ruta
                        .rsplit_once('/')
                        .map_or(ruta.as_str(), |(_, n)| n)
                        .len()
                    + i;
                (ruta[..corte].to_owned(), ruta[corte..].to_owned())
            }
            _ => (ruta.clone(), String::new()),
        };
        let mut suya = ruta;
        let mut n = self.repetidos.get(&bajo).copied().unwrap_or(2);
        let era = n;
        while self.nombres.contains(&comparable(&suya))
            || self.carpetas.contains(&comparable(&suya))
        {
            suya = format!("{tronco} ({n}){extension}");
            n += 1;
        }
        if n > era {
            self.repetidos.insert(bajo, n);
        }
        self.nombres.insert(comparable(&suya));
        self.carpetas.extend(nuevas);
        self.archivos.push(Ajeno {
            id,
            ruta: suya,
            tamano,
            sello,
        });
        Ok(())
    }
}

/// La carpeta de otra persona, con la invitación en la mano.
#[derive(Clone)]
pub struct Visita {
    camino: Arc<dyn Camino>,
    ficha: Ficha,
    quien: Quien,
}

impl fmt::Debug for Visita {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Visita(…)")
    }
}

/// Lo que se espera a abrir un flujo. Encontrar un servicio cebolla y llegar a él lleva su tiempo.
const PLAZO_ABRIR: Duration = Duration::from_secs(60);
/// Lo que se espera una respuesta corta.
const PLAZO_CORTO: Duration = Duration::from_secs(60);
/// Lo que se espera una página del catálogo.
const PLAZO_PAGINA: Duration = Duration::from_secs(180);

async fn a_tiempo<T>(plazo: Duration, que: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    tokio::time::timeout(plazo, que)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

impl Visita {
    #[must_use]
    pub fn nueva(camino: Arc<dyn Camino>, ficha: Ficha, quien: Quien) -> Self {
        Self {
            camino,
            ficha,
            quien,
        }
    }

    /// Dice que ya está todo guardado: una invitación de un solo uso se acaba, y nadie más entra con ella.
    ///
    /// # Errors
    /// Si no se llega. No pasa nada: quien la dio la cierra sola al rato.
    pub async fn hecho(&self) -> Result<(), Fallo> {
        let mut flujo = self.entrar(0, 0).await?;
        preguntar(&mut flujo, &Peticion::Hecho, 0).await.map(|_| ())
    }

    async fn entrar(&self, carril: usize, intento: u32) -> Result<Box<dyn Flujo>, Fallo> {
        let mut flujo = a_tiempo(PLAZO_ABRIR, self.camino.abrir(carril, intento)).await?;
        let mut saludo = SALUDO.to_vec();
        saludo.extend(self.ficha.0);
        saludo.extend(self.quien.0);
        let codigo = a_tiempo(PLAZO_CORTO, async {
            flujo.write_all(&saludo).await?;
            flujo.flush().await?;
            protocolo::leer_entrada(&mut flujo).await
        })
        .await?;
        del_codigo(codigo)?;
        Ok(flujo)
    }

    /// Entra y mira qué hay. No baja nada.
    ///
    /// # Errors
    /// Si no se llega, la invitación no vale o lo que cuentan no puede ser.
    pub async fn mirar(&self) -> Result<Escaparate, Fallo> {
        /// Un circuito puede salir malo: se prueba por otro antes de decir que no se llega.
        const CAMINOS: u32 = 4;
        let mut intento = 0;
        loop {
            match self.mirar_por(intento).await {
                Err(Fallo::Red(e)) if intento + 1 == CAMINOS => return Err(Fallo::Red(e)),
                Err(Fallo::Red(_)) => intento += 1,
                fin => return fin,
            }
        }
    }

    async fn mirar_por(&self, intento: u32) -> Result<Escaparate, Fallo> {
        /// Si la carpeta cambia mientras se mira, se empieza otra vez.
        const VECES: usize = 4;
        let mut flujo = self.entrar(0, intento).await?;
        for _ in 0..VECES {
            match mirar_en(&mut flujo).await {
                Err(Fallo::Cambiado) => {}
                fin => return fin,
            }
        }
        Err(Fallo::Cambiado)
    }
}

async fn preguntar(
    flujo: &mut Box<dyn Flujo>,
    que: &Peticion,
    maximo: usize,
) -> Result<Vec<u8>, Fallo> {
    let (codigo, datos) = a_tiempo(PLAZO_PAGINA, async {
        pedir(flujo, que).await?;
        flujo.flush().await?;
        leer_respuesta(flujo, maximo).await
    })
    .await?;
    del_codigo(codigo)?;
    Ok(datos)
}

async fn mirar_en(flujo: &mut Box<dyn Flujo>) -> Result<Escaparate, Fallo> {
    let no_vale = |e: serde_json::Error| Fallo::Raro(e.into());
    let datos = preguntar(flujo, &Peticion::Hola, 8 << 10).await?;
    let mut hola: Hola = serde_json::from_slice(&datos).map_err(no_vale)?;
    if vetado(&hola.nombre, Donde::Corriente) {
        return Err(Fallo::Raro(io::Error::other(NO)));
    }
    hola.nombre = ruta_limpia(&hola.nombre.replace('/', "_"))
        .map(|n| n.chars().take(80).collect::<String>().trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Carpeta compartida".to_owned());
    let mut aduana = Aduana::default();
    let (mut desde, mut version) = (0, 0);
    loop {
        let datos = preguntar(flujo, &Peticion::Catalogo { desde, version }, MAX_PAGINA).await?;
        let pagina = abrir_pagina(&datos)?;
        version = pagina.version;
        for ficha in pagina.piezas {
            aduana.pasar(ficha)?;
        }
        match pagina.sigue {
            None => break,
            // Siempre hacia delante: si no, no acabaría nunca.
            Some(sigue) if sigue > desde && !aduana.numeros.is_empty() => desde = sigue,
            Some(_) => {
                return Err(Fallo::Raro(io::Error::other("el catálogo da vueltas")));
            }
        }
    }
    Ok(Escaparate {
        hola: Hola {
            cuantos: aduana.archivos.len() as u64,
            bytes: aduana.archivos.iter().map(|a| a.tamano).sum(),
            ..hola
        },
        archivos: aduana.archivos,
        rechazados: aduana.rechazados,
    })
}

/// Cómo va una bajada. Se lee desde cualquier hilo.
#[derive(Debug, Default)]
pub struct Avance {
    pub bytes: AtomicU64,
    pub total: AtomicU64,
    pub enteros: AtomicU64,
    pub cuantos: AtomicU64,
    /// Conexiones que ahora mismo están abiertas.
    pub carriles: AtomicU32,
    /// Quien comparte la tiene en pausa.
    pub en_pausa_alli: AtomicBool,
}

/// Cómo ha acabado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fin {
    /// Dónde ha quedado cada archivo que ha llegado entero.
    pub llegados: Vec<PathBuf>,
    /// Los que han cambiado o ya no están: hay que volver a mirar la carpeta.
    pub cambiados: Vec<String>,
}

/// Lo que se hace con cada archivo en cuanto está entero y antes de darle su nombre. Si falla, no se le da.
/// Bloquea.
pub type AlLlegar = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// Lo que hace falta para bajar.
pub struct Encargo {
    pub archivos: Vec<Ajeno>,
    /// Dónde se guardan. Se crea si no está.
    pub destino: PathBuf,
    /// Dónde se apunta por dónde se va, para seguir otro día.
    pub apuntes: PathBuf,
    /// Conexiones a la vez.
    pub carriles: usize,
    pub ritmo: Arc<Ritmo>,
    pub corte: CancellationToken,
    pub avance: Arc<Avance>,
    pub al_llegar: AlLlegar,
}

/// El final de lo que está a medias.
pub const A_MEDIAS: &str = "undaload-parte";

fn cogido<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Un trozo por bajar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Trozo {
    archivo: usize,
    n: u32,
}

struct Obra {
    archivo: Ajeno,
    faltan: u32,
    hechos: Vec<bool>,
    abierto: Option<Arc<File>>,
    cambiado: bool,
    acabado: Option<PathBuf>,
}

fn trozos_de(tamano: u64) -> u32 {
    u32::try_from(tamano.div_ceil(u64::from(TROZO)).max(1)).unwrap_or(u32::MAX)
}

impl Obra {
    fn hueco(&self, n: u32) -> (u64, u32) {
        let desde = u64::from(n) * u64::from(TROZO);
        let largo = (self.archivo.tamano - desde).min(u64::from(TROZO));
        (desde, largo as u32)
    }
}

/// El turno de una libreta: mientras lo tenga alguien, nadie más la toca.
type Turno = Arc<tokio::sync::OwnedMutexGuard<()>>;

/// Espera a que acabe del todo quien estuviera con esa libreta. Parar una bajada no para lo que ya está haciendo con el
/// disco, y dos a la vez dejaban la portada de una con los hechos de la otra.
async fn turno_de(apuntes: &Path) -> Turno {
    type Libretas = HashMap<PathBuf, std::sync::Weak<tokio::sync::Mutex<()>>>;
    static LIBRETAS: Mutex<Option<Libretas>> = Mutex::new(None);
    let suyo = {
        let mut todas = cogido(&LIBRETAS);
        let todas = todas.get_or_insert_default();
        todas.retain(|_, l| l.strong_count() > 0);
        let suyo = todas.get(apuntes).and_then(std::sync::Weak::upgrade);
        suyo.unwrap_or_else(|| {
            let nuevo = Arc::default();
            todas.insert(apuntes.to_path_buf(), Arc::downgrade(&nuevo));
            nuevo
        })
    };
    Arc::new(suyo.lock_owned().await)
}

/// Lo que comparten los carriles.
struct Taller {
    /// Se suelta con lo último que se haga en el disco.
    turno: Turno,
    obras: Mutex<Vec<Obra>>,
    cola: Mutex<VecDeque<Trozo>>,
    /// Lo que está pedido y no ha llegado, y a cuántos se les ha pedido.
    en_vuelo: Mutex<HashMap<Trozo, u8>>,
    destino: PathBuf,
    apuntes: Mutex<Apuntes>,
    avance: Arc<Avance>,
    al_llegar: AlLlegar,
    /// Bytes por segundo del carril que mejor va.
    mejor: AtomicU64,
    fin: CancellationToken,
    fallo: Mutex<Option<Fallo>>,
}

/// La libreta: qué se baja y qué trozos están ya en el disco.
struct Apuntes {
    hechos: File,
    /// Lo escrito que aún no consta: primero se asegura en el disco y después se apunta.
    pendientes: Vec<Trozo>,
}

#[derive(Serialize, Deserialize)]
struct Portada {
    destino: PathBuf,
    archivos: Vec<Ajeno>,
}

impl Visita {
    /// Baja los archivos, o sigue por donde iba. Los que se quedan a medias llevan [`A_MEDIAS`] detrás.
    ///
    /// # Errors
    /// Si la invitación deja de valer, no se puede guardar o se corta desde aquí. Un corte de red no es un
    /// error: se vuelve a intentar hasta que se diga que no.
    pub async fn bajar(&self, encargo: Encargo) -> Result<Fin, Fallo> {
        let Encargo {
            archivos,
            destino,
            apuntes,
            carriles,
            ritmo,
            corte,
            avance,
            al_llegar,
        } = encargo;
        let preparar =
            Taller::en_su_turno(archivos, destino, apuntes, Arc::clone(&avance), al_llegar);
        let preparado = tokio::select! {
            () = corte.cancelled() => return Err(Fallo::Parado),
            preparado = preparar => preparado,
        };
        let taller = Arc::new(preparado.map_err(Fallo::Disco)?);
        let mut tareas = tokio::task::JoinSet::new();
        for carril in 0..carriles.max(1) {
            let (yo, taller, ritmo) = (self.clone(), Arc::clone(&taller), Arc::clone(&ritmo));
            tareas.spawn(async move { yo.carril(carril, &taller, &ritmo).await });
        }
        let mut reloj = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                () = corte.cancelled() => {
                    taller.acabar(Some(Fallo::Parado));
                    break;
                }
                () = taller.fin.cancelled() => break,
                _ = reloj.tick() => taller.asegurar().await,
                hecho = tareas.join_next() => if hecho.is_none() { break },
            }
        }
        tareas.shutdown().await;
        avance.carriles.store(0, Ordering::Relaxed);
        taller.asegurar().await;
        if let Some(fallo) = cogido(&taller.fallo).take() {
            return Err(fallo);
        }
        let mut fin = Fin::default();
        for obra in cogido(&taller.obras).iter() {
            match &obra.acabado {
                Some(ruta) => fin.llegados.push(ruta.clone()),
                None => fin.cambiados.push(obra.archivo.ruta.clone()),
            }
        }
        Ok(fin)
    }

    /// Una conexión que va cogiendo trozos hasta que no quedan.
    async fn carril(&self, carril: usize, taller: &Taller, ritmo: &Ritmo) {
        // El primero va solo un momento: si la invitación no vale, no hace falta abrir seis circuitos.
        tokio::time::sleep(Duration::from_millis(400 * carril as u64)).await;
        let mut intento = 0;
        while !taller.fin.is_cancelled() {
            let mut mios = VecDeque::new();
            let antes = taller.avance.bytes.load(Ordering::Relaxed);
            let fin = self
                .recorrer(carril, intento, taller, ritmo, &mut mios)
                .await;
            taller.devolver(mios);
            let fallo = match fin {
                Ok(Sigue::NoQuedan) => return,
                Ok(Sigue::PorOtroCamino) => {
                    intento += 1;
                    continue;
                }
                Err(fallo) => fallo,
            };
            let espera = match fallo {
                Fallo::NoEntra | Fallo::Raro(_) | Fallo::Disco(_) | Fallo::Parado => {
                    taller.acabar(Some(fallo));
                    return;
                }
                Fallo::AhoraNo => {
                    // Con otro carril dentro, lo que pasa es que no caben más.
                    if taller.avance.carriles.load(Ordering::Relaxed) == 0 {
                        taller.avance.en_pausa_alli.store(true, Ordering::Relaxed);
                    }
                    Duration::from_secs(20)
                }
                Fallo::Cambiado | Fallo::Red(_) => {
                    // Mientras algo avance se reintenta pronto.
                    let avanza = taller.avance.bytes.load(Ordering::Relaxed) > antes;
                    let veces = if avanza { 0 } else { intento.min(5) };
                    Duration::from_secs(1 << veces)
                }
            };
            intento += 1;
            tokio::time::sleep(espera).await;
        }
    }

    async fn recorrer(
        &self,
        carril: usize,
        intento: u32,
        taller: &Taller,
        ritmo: &Ritmo,
        mios: &mut VecDeque<Trozo>,
    ) -> Result<Sigue, Fallo> {
        /// Se pide por adelantado para no esperar ida y vuelta por cada archivo pequeño.
        const PEDIDOS: usize = 48;
        const ADELANTO: u64 = 2 * TROZO as u64;
        /// Lo que se deja a un camino para demostrar que vale.
        const PRUEBA: Duration = Duration::from_secs(20);
        let mut flujo = self.entrar(carril, intento).await?;
        let _abierto = Abierto::nuevo(&taller.avance.carriles);
        let (desde, mut llevo) = (Instant::now(), 0u64);
        let mut pedidos: VecDeque<(Trozo, u32)> = VecDeque::new();
        loop {
            let mut adelanto: u64 = pedidos.iter().map(|(_, l)| u64::from(*l)).sum();
            let mut nuevos = false;
            while pedidos.len() < PEDIDOS && (adelanto < ADELANTO || pedidos.is_empty()) {
                let Some((trozo, peticion, largo)) = taller.siguiente(pedidos.is_empty(), mios)
                else {
                    break;
                };
                mios.push_back(trozo);
                pedir(&mut flujo, &peticion).await?;
                pedidos.push_back((trozo, largo));
                adelanto += u64::from(largo);
                nuevos = true;
            }
            if nuevos {
                flujo.flush().await?;
            }
            let Some((trozo, largo)) = pedidos.pop_front() else {
                if taller.queda_algo() {
                    // Lo tienen otros: por si alguno se cae.
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Ok(Sigue::NoQuedan);
            };
            let (codigo, datos) = leer_respuesta(&mut flujo, largo as usize).await?;
            match codigo {
                Codigo::Bien if datos.len() == largo as usize => {
                    ritmo.pasar(datos.len()).await;
                    llevo += datos.len() as u64;
                    taller.avance.en_pausa_alli.store(false, Ordering::Relaxed);
                    taller.guardar(trozo, datos).await.map_err(Fallo::Disco)?;
                    mios.pop_front();
                }
                Codigo::Bien => {
                    return Err(Fallo::Raro(io::Error::other(
                        "ha llegado menos de lo pedido",
                    )));
                }
                Codigo::Cambiado => {
                    taller.ha_cambiado(trozo.archivo);
                    mios.pop_front();
                }
                otro => del_codigo(otro)?,
            }
            let pasado = desde.elapsed();
            if pasado > PRUEBA {
                let suyo = (llevo as f64 / pasado.as_secs_f64()) as u64;
                let mejor = taller.mejor.fetch_max(suyo, Ordering::Relaxed).max(suyo);
                // Un circuito cinco veces peor que otro no mejora: se busca uno nuevo.
                if suyo < mejor / 5 {
                    return Ok(Sigue::PorOtroCamino);
                }
            }
        }
    }
}

enum Sigue {
    NoQuedan,
    PorOtroCamino,
}

struct Abierto<'a>(&'a AtomicU32);

impl<'a> Abierto<'a> {
    fn nuevo(cuantos: &'a AtomicU32) -> Self {
        cuantos.fetch_add(1, Ordering::Relaxed);
        Self(cuantos)
    }
}

impl Drop for Abierto<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Taller {
    async fn en_su_turno(
        archivos: Vec<Ajeno>,
        destino: PathBuf,
        apuntes: PathBuf,
        avance: Arc<Avance>,
        al_llegar: AlLlegar,
    ) -> io::Result<Self> {
        let turno = turno_de(&apuntes).await;
        tokio::task::spawn_blocking(move || {
            Self::preparar(turno, archivos, destino, &apuntes, avance, al_llegar)
        })
        .await
        .map_err(io::Error::other)?
    }

    fn preparar(
        turno: Turno,
        archivos: Vec<Ajeno>,
        destino: PathBuf,
        apuntes: &Path,
        avance: Arc<Avance>,
        al_llegar: AlLlegar,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(&destino)?;
        std::fs::create_dir_all(apuntes)?;
        let destino = std::fs::canonicalize(destino)?;
        let mut hechos = leer_apuntes(apuntes, &archivos);
        let mut obras = Vec::with_capacity(archivos.len());
        let (mut cola, mut bytes, mut enteros) = (VecDeque::new(), 0, 0);
        let mut apuntados = Vec::new();
        for (i, archivo) in archivos.iter().enumerate() {
            // La ruta ya viene limpia, pero de aquí sale lo que se escribe.
            if ruta_limpia(&archivo.ruta).as_deref() != Some(&archivo.ruta)
                || vetado(&archivo.ruta, Donde::Corriente)
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let cuantos = trozos_de(archivo.tamano);
            let mut obra = Obra {
                hechos: vec![false; cuantos as usize],
                faltan: cuantos,
                abierto: None,
                cambiado: false,
                acabado: None,
                archivo: archivo.clone(),
            };
            let final_de = destino.join(&archivo.ruta);
            let a_medias = con_parte(&final_de);
            let mide = |r: &Path| {
                std::fs::symlink_metadata(r)
                    .ok()
                    .filter(std::fs::Metadata::is_file)
                    .map(|m| m.len())
            };
            if let Some(suyos) = hechos.remove(&i) {
                let entero = suyos.len() == cuantos as usize;
                if entero && mide(&final_de) == Some(archivo.tamano) {
                    obra.acabado = Some(final_de);
                } else if mide(&a_medias) == Some(archivo.tamano) {
                    // Si estaban todos y no llegó a cambiarle el nombre, se repite uno y se acaba.
                    for n in suyos.iter().skip(usize::from(entero)) {
                        obra.hechos[*n as usize] = true;
                    }
                }
            }
            for n in 0..cuantos {
                let trozo = Trozo { archivo: i, n };
                if obra.acabado.is_some() || obra.hechos[n as usize] {
                    obra.hechos[n as usize] = true;
                    obra.faltan -= 1;
                    bytes += u64::from(obra.hueco(n).1);
                    apuntados.push(trozo);
                } else {
                    cola.push_back(trozo);
                }
            }
            enteros += u64::from(obra.acabado.is_some());
            obras.push(obra);
        }
        let libre = sitio_libre(&destino)?;
        let total: u64 = archivos.iter().map(|a| a.tamano).sum();
        // Con un margen: un disco lleno del todo deja el Mac sin aire.
        if total - bytes > libre.saturating_sub(512 << 20) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        avance.bytes.store(bytes, Ordering::Relaxed);
        avance.total.store(total, Ordering::Relaxed);
        avance.enteros.store(enteros, Ordering::Relaxed);
        avance
            .cuantos
            .store(archivos.len() as u64, Ordering::Relaxed);
        let fin = CancellationToken::new();
        if cola.is_empty() {
            fin.cancel();
        }
        Ok(Self {
            turno,
            apuntes: Mutex::new(Apuntes {
                hechos: estrenar_apuntes(apuntes, &destino, archivos, &apuntados)?,
                pendientes: Vec::new(),
            }),
            obras: Mutex::new(obras),
            cola: Mutex::new(cola),
            en_vuelo: Mutex::default(),
            destino,
            avance,
            al_llegar,
            mejor: AtomicU64::new(0),
            fin,
            fallo: Mutex::new(None),
        })
    }

    /// El siguiente que pedir. Si no quedan y este carril está `libre`, uno de los que otro no acaba de
    /// traer: el último trozo no se queda esperando al circuito más lento.
    fn siguiente(&self, libre: bool, mios: &VecDeque<Trozo>) -> Option<(Trozo, Peticion, u32)> {
        let mut en_vuelo = cogido(&self.en_vuelo);
        let trozo = loop {
            if let Some(trozo) = cogido(&self.cola).pop_front() {
                let obras = cogido(&self.obras);
                let obra = &obras[trozo.archivo];
                if obra.cambiado || obra.hechos[trozo.n as usize] {
                    continue;
                }
                break trozo;
            }
            if !libre {
                return None;
            }
            let (trozo, _) = en_vuelo
                .iter()
                .filter(|(t, n)| **n < 2 && !mios.contains(t))
                .min_by_key(|(t, _)| (t.archivo, t.n))?;
            break *trozo;
        };
        *en_vuelo.entry(trozo).or_default() += 1;
        let obras = cogido(&self.obras);
        let obra = &obras[trozo.archivo];
        let (desde, largo) = obra.hueco(trozo.n);
        let peticion = Peticion::Trozo {
            id: obra.archivo.id,
            sello: obra.archivo.sello,
            desde,
            largo,
        };
        Some((trozo, peticion, largo))
    }

    fn queda_algo(&self) -> bool {
        !cogido(&self.cola).is_empty() || !cogido(&self.en_vuelo).is_empty()
    }

    /// Lo que un carril no ha traído vuelve al principio de la cola.
    fn devolver(&self, mios: VecDeque<Trozo>) {
        let mut en_vuelo = cogido(&self.en_vuelo);
        for trozo in mios.into_iter().rev() {
            let Some(cuantos) = en_vuelo.get_mut(&trozo) else {
                continue;
            };
            *cuantos -= 1;
            if *cuantos == 0 {
                en_vuelo.remove(&trozo);
                cogido(&self.cola).push_front(trozo);
            }
        }
    }

    async fn guardar(&self, trozo: Trozo, datos: Vec<u8>) -> io::Result<()> {
        let abierto = {
            let mut obras = cogido(&self.obras);
            let obra = &mut obras[trozo.archivo];
            if obra.hechos[trozo.n as usize] || obra.cambiado {
                None
            } else {
                if obra.abierto.is_none() {
                    let ruta = self.destino.join(&obra.archivo.ruta);
                    obra.abierto = Some(Arc::new(self.crear(&ruta, obra.archivo.tamano)?));
                }
                let desde = obra.hueco(trozo.n).0;
                obra.abierto.clone().map(|a| (a, desde))
            }
        };
        let largo = datos.len() as u64;
        if let Some((abierto, desde)) = abierto {
            let turno = Arc::clone(&self.turno);
            tokio::task::spawn_blocking(move || {
                let _turno = turno;
                abierto.write_all_at(&datos, desde)
            })
            .await
            .map_err(io::Error::other)??;
        }
        cogido(&self.en_vuelo).remove(&trozo);
        let acabado = {
            let mut obras = cogido(&self.obras);
            let obra = &mut obras[trozo.archivo];
            if obra.hechos[trozo.n as usize] || obra.cambiado {
                return Ok(());
            }
            obra.hechos[trozo.n as usize] = true;
            obra.faltan -= 1;
            obra.faltan == 0
        };
        self.avance.bytes.fetch_add(largo, Ordering::Relaxed);
        cogido(&self.apuntes).pendientes.push(trozo);
        if acabado {
            self.rematar(trozo.archivo).await?;
        }
        self.mirar_si_acaba();
        Ok(())
    }

    /// Crea el archivo a medias, y sus carpetas, sin pasar por ningún enlace.
    fn crear(&self, final_de: &Path, tamano: u64) -> io::Result<File> {
        let relativa = final_de
            .strip_prefix(&self.destino)
            .map_err(io::Error::other)?;
        let carpeta = abrir_carpeta(&self.destino, relativa.parent())?;
        let nombre = con_parte(relativa.file_name().unwrap_or_default().as_ref());
        let como = libc::O_RDWR | libc::O_CREAT | libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK;
        let archivo = File::from(abrir_en(&carpeta, nombre.as_os_str(), como)?);
        if !archivo.metadata()?.is_file() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        archivo.set_len(tamano)?;
        Ok(archivo)
    }

    /// Un archivo ya está entero: se asegura y toma su nombre, sin pisar nada.
    async fn rematar(&self, i: usize) -> io::Result<()> {
        let (abierto, ruta) = {
            let mut obras = cogido(&self.obras);
            let obra = &mut obras[i];
            (obra.abierto.take(), self.destino.join(&obra.archivo.ruta))
        };
        let (al_llegar, turno) = (Arc::clone(&self.al_llegar), Arc::clone(&self.turno));
        let puesto = tokio::task::spawn_blocking(move || -> io::Result<PathBuf> {
            let _turno = turno;
            if let Some(abierto) = abierto {
                abierto.sync_data()?;
                std::fs::set_permissions(
                    con_parte(&ruta),
                    std::os::unix::fs::PermissionsExt::from_mode(0o644),
                )?;
            }
            al_llegar(&con_parte(&ruta))?;
            mover_sin_pisar(&con_parte(&ruta), &ruta)
        })
        .await
        .map_err(io::Error::other)??;
        cogido(&self.obras)[i].acabado = Some(puesto);
        self.avance.enteros.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn ha_cambiado(&self, i: usize) {
        {
            let mut obras = cogido(&self.obras);
            let obra = &mut obras[i];
            if obra.cambiado || obra.acabado.is_some() {
                return;
            }
            obra.cambiado = true;
            if obra.abierto.take().is_some() {
                // Medio archivo de una versión que ya no existe no le sirve a nadie.
                let _ = std::fs::remove_file(con_parte(&self.destino.join(&obra.archivo.ruta)));
            }
        }
        cogido(&self.cola).retain(|t| t.archivo != i);
        cogido(&self.en_vuelo).retain(|t, _| t.archivo != i);
        self.mirar_si_acaba();
    }

    fn mirar_si_acaba(&self) {
        let acabado = cogido(&self.obras)
            .iter()
            .all(|o| o.cambiado || o.acabado.is_some());
        if acabado {
            self.acabar(None);
        }
    }

    fn acabar(&self, fallo: Option<Fallo>) {
        let mut puesto = cogido(&self.fallo);
        if puesto.is_none() && !self.fin.is_cancelled() {
            *puesto = fallo;
        }
        self.fin.cancel();
    }

    /// Lleva al disco lo escrito y después lo apunta: tras un apagón se repite, no se da por bueno.
    async fn asegurar(&self) {
        let (pendientes, mut libreta) = {
            let mut a = cogido(&self.apuntes);
            let Ok(libreta) = a.hechos.try_clone() else {
                return;
            };
            (std::mem::take(&mut a.pendientes), libreta)
        };
        if pendientes.is_empty() {
            return;
        }
        let abiertos: Vec<Arc<File>> = {
            let obras = cogido(&self.obras);
            let suyos: HashSet<usize> = pendientes.iter().map(|t| t.archivo).collect();
            suyos
                .into_iter()
                .filter_map(|i| obras[i].abierto.clone())
                .collect()
        };
        let turno = Arc::clone(&self.turno);
        let _ = tokio::task::spawn_blocking(move || -> io::Result<()> {
            use std::io::Write as _;
            let _turno = turno;
            for abierto in abiertos {
                abierto.sync_data()?;
            }
            let lineas: Vec<u8> = pendientes.iter().flat_map(|t| en_bytes(*t)).collect();
            libreta.write_all(&lineas)
        })
        .await;
    }
}

fn en_bytes(t: Trozo) -> [u8; 8] {
    let (a, n) = ((t.archivo as u32).to_le_bytes(), t.n.to_le_bytes());
    [a[0], a[1], a[2], a[3], n[0], n[1], n[2], n[3]]
}

fn con_parte(ruta: &Path) -> PathBuf {
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(".");
    nombre.push(A_MEDIAS);
    nombre.into()
}

/// Abre `dentro` de `destino`, y crea lo que falte de una en una: si alguna es un enlace, ni se entra ni se
/// crea nada al otro lado.
fn abrir_carpeta(destino: &Path, dentro: Option<&Path>) -> io::Result<OwnedFd> {
    let como = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY;
    let mut carpeta = OwnedFd::from(
        File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
            .open(destino)?,
    );
    for tramo in dentro.into_iter().flatten() {
        let en_c = CString::new(tramo.as_bytes()).map_err(io::Error::other)?;
        // SAFETY: el descriptor está abierto y el nombre acaba en nulo; los dos viven durante la llamada.
        if unsafe { libc::mkdirat(carpeta.as_raw_fd(), en_c.as_ptr(), 0o755) } != 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        carpeta = abrir_en(&carpeta, tramo, como)?;
    }
    Ok(carpeta)
}

fn abrir_en(carpeta: &OwnedFd, nombre: &OsStr, como: libc::c_int) -> io::Result<OwnedFd> {
    let nombre = CString::new(nombre.as_bytes()).map_err(io::Error::other)?;
    // SAFETY: el descriptor está abierto y el nombre acaba en nulo; los dos viven durante la llamada.
    let fd = unsafe {
        libc::openat(
            carpeta.as_raw_fd(),
            nombre.as_ptr(),
            como | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` acaba de devolverlo y no lo tiene nadie más.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Los trozos que constan como bajados, por el puesto que tiene ahora cada archivo. Que estén donde se guarda ahora lo mira
/// quien los usa: la persona ha podido llevarse la carpeta a otro sitio.
fn leer_apuntes(carpeta: &Path, archivos: &[Ajeno]) -> HashMap<usize, HashSet<u32>> {
    let leer = || -> io::Result<HashMap<usize, HashSet<u32>>> {
        let portada: Portada =
            serde_json::from_slice(&std::fs::read(carpeta.join("portada.json"))?)?;
        let ahora: HashMap<(&str, u64, u64), usize> = archivos
            .iter()
            .enumerate()
            .map(|(i, a)| ((a.ruta.as_str(), a.tamano, a.sello), i))
            .collect();
        let mut hechos: HashMap<usize, HashSet<u32>> = HashMap::new();
        // Una línea a medias al final no cuenta.
        for [a, b, c, d, e, f, g, h] in std::fs::read(carpeta.join("hechos"))?.as_chunks().0 {
            let antes = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            let n = u32::from_le_bytes([*e, *f, *g, *h]);
            let Some(a) = portada.archivos.get(antes) else {
                continue;
            };
            // Lo que ha cambiado se empieza de nuevo.
            if let Some(i) = ahora.get(&(a.ruta.as_str(), a.tamano, a.sello))
                && n < trozos_de(a.tamano)
            {
                hechos.entry(*i).or_default().insert(n);
            }
        }
        Ok(hechos)
    };
    leer().unwrap_or_default()
}

fn estrenar_apuntes(
    carpeta: &Path,
    destino: &Path,
    archivos: Vec<Ajeno>,
    hechos: &[Trozo],
) -> io::Result<File> {
    // Los hechos primero, a un lado: con la portada nueva y los hechos viejos se daría por bueno lo que no es.
    let _ = std::fs::remove_file(carpeta.join("hechos"));
    let portada = serde_json::to_vec(&Portada {
        destino: destino.to_path_buf(),
        archivos,
    })?;
    let nueva = carpeta.join("portada.nueva");
    std::fs::write(&nueva, portada)?;
    std::fs::rename(nueva, carpeta.join("portada.json"))?;
    let lineas: Vec<u8> = hechos.iter().flat_map(|t| en_bytes(*t)).collect();
    std::fs::write(carpeta.join("hechos"), lineas)?;
    File::options().append(true).open(carpeta.join("hechos"))
}

/// Le pone su nombre sin pisar lo que haya: si está ocupado, «nombre (2)».
fn mover_sin_pisar(de: &Path, a: &Path) -> io::Result<PathBuf> {
    let en_c = |r: &Path| CString::new(r.as_os_str().as_bytes()).map_err(io::Error::other);
    let origen = en_c(de)?;
    for n in 1..1_000 {
        let destino = if n == 1 {
            a.to_path_buf()
        } else {
            let tronco = a.file_stem().unwrap_or_default().to_string_lossy();
            let extension = a
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            a.with_file_name(format!("{tronco} ({n}){extension}"))
        };
        let en = en_c(&destino)?;
        // SAFETY: las dos rutas acaban en nulo y viven durante la llamada.
        if unsafe { libc::renamex_np(origen.as_ptr(), en.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(destino);
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EEXIST) => {}
            Some(libc::ENOTSUP | libc::EINVAL) => match ocupar_y_mover(de, &destino) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                fin => return fin.map(|()| destino),
            },
            _ => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// En los discos que no saben mover sin pisar, como los exFAT: se ocupa antes el nombre, y si lo tiene otro, falla.
fn ocupar_y_mover(de: &Path, a: &Path) -> io::Result<()> {
    File::create_new(a)?;
    std::fs::rename(de, a).inspect_err(|_| {
        // Lo que se apartó está vacío: con algo dentro, es de otro.
        if a.symlink_metadata().is_ok_and(|m| m.len() == 0) {
            let _ = std::fs::remove_file(a);
        }
    })
}

fn sitio_libre(carpeta: &Path) -> io::Result<u64> {
    let ruta = CString::new(carpeta.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: `statfs` es de enteros y admite estar a cero; la ruta acaba en nulo.
    let datos = unsafe {
        let mut datos: libc::statfs = std::mem::zeroed();
        if libc::statfs(ruta.as_ptr(), &raw mut datos) != 0 {
            return Err(io::Error::last_os_error());
        }
        datos
    };
    Ok(datos.f_bavail.saturating_mul(u64::from(datos.f_bsize)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que la aduana tiene guardado, sin contar lo que ocupa cada tabla.
    fn guardado(a: &Aduana) -> usize {
        a.archivos.iter().map(|x| x.ruta.len()).sum::<usize>()
            + a.nombres.iter().map(String::len).sum::<usize>()
            + a.carpetas.iter().map(String::len).sum::<usize>()
    }

    #[test]
    fn un_catalogo_de_carpetas_hondas_no_llena_la_memoria() {
        let mut a = Aduana::default();
        // Cada archivo estrena sus 47 carpetas: mil bytes que se vuelven veinticuatro mil.
        let mut entran = 0;
        let fin = (1..=6_000_u32).try_for_each(|n| {
            let ruta = (0..47).fold(format!("{n:020}"), |r, i| format!("{r}/{i:020}"));
            assert!(ruta.len() <= RUTA_MAXIMA + 7);
            let ruta = ruta[..RUTA_MAXIMA - 1].to_owned();
            a.pasar((n, ruta, 1, 0)).inspect(|()| entran += 1)
        });
        assert!(matches!(fin, Err(Fallo::Raro(_))), "{entran}");
        assert!(guardado(&a) <= 2 * MAX_LETRAS, "{}", guardado(&a));
    }

    fn ajeno(id: u32, ruta: &str) -> Ajeno {
        Ajeno {
            id,
            ruta: ruta.to_owned(),
            tamano: 4,
            sello: 1,
        }
    }

    fn preparar(
        t: &crate::pruebas::Taller,
        archivos: &[Ajeno],
    ) -> impl Future<Output = io::Result<Taller>> + use<> {
        let nada: AlLlegar = Arc::new(|_| Ok(()));
        Taller::en_su_turno(
            archivos.to_vec(),
            t.ruta("destino"),
            t.ruta("apuntes"),
            Arc::default(),
            nada,
        )
    }

    fn portada(t: &crate::pruebas::Taller) -> Vec<Ajeno> {
        let dicha = std::fs::read(t.ruta("apuntes/portada.json")).expect("portada");
        serde_json::from_slice::<Portada>(&dicha)
            .expect("portada")
            .archivos
    }

    /// La segunda escribía la portada y tiraba los hechos con la primera aún trabajando.
    #[tokio::test]
    async fn con_la_misma_libreta_la_segunda_espera_a_la_primera() {
        let t = crate::pruebas::Taller::nuevo("libreta");
        let (una, otra) = ([ajeno(1, "a.txt")], [ajeno(2, "b.txt"), ajeno(1, "a.txt")]);
        let primera = preparar(&t, &una).await.expect("primera");
        let mut segunda = std::pin::pin!(preparar(&t, &otra));
        let pronto = tokio::time::timeout(Duration::from_millis(300), &mut segunda).await;
        assert!(pronto.is_err(), "no ha esperado");
        assert_eq!(portada(&t), una, "la primera sigue con la suya");
        drop(primera);
        let segunda = segunda.await.expect("segunda");
        assert_eq!(portada(&t), otra);
        // Con otra libreta no hay que esperar a nadie.
        let u = crate::pruebas::Taller::nuevo("otra-libreta");
        let libre = tokio::time::timeout(Duration::from_secs(20), preparar(&u, &una)).await;
        assert!(libre.expect("no espera").is_ok());
        drop(segunda);
    }

    /// Al volver a pedirla con otros archivos se para la anterior, que puede estar a mitad de preparar la libreta: parar no
    /// corta lo que ya hace en el disco.
    #[tokio::test(flavor = "multi_thread")]
    async fn parar_una_y_empezar_otra_no_mezcla_sus_libretas() {
        let t = crate::pruebas::Taller::nuevo("mezcla");
        let muchos: Vec<Ajeno> = (0..400).map(|n| ajeno(n, &format!("{n}.txt"))).collect();
        let otra = [ajeno(9_000, "b.txt")];
        for vez in 0..40 {
            let mut parada = Box::pin(preparar(&t, &muchos));
            let _ = tokio::time::timeout(Duration::from_micros(vez * 60), &mut parada).await;
            drop(parada);
            let buena = preparar(&t, &otra).await.expect("buena");
            tokio::time::sleep(Duration::from_millis(3)).await;
            assert_eq!(portada(&t), otra, "vez {vez}");
            // Y lo que apunta va al archivo que se leerá, no a uno que ya han tirado.
            cogido(&buena.apuntes)
                .pendientes
                .push(Trozo { archivo: 0, n: 0 });
            buena.asegurar().await;
            let hechos = std::fs::read(t.ruta("apuntes/hechos")).expect("hechos");
            assert_eq!(hechos, en_bytes(Trozo { archivo: 0, n: 0 }), "vez {vez}");
        }
    }

    #[test]
    fn una_carpeta_grande_de_verdad_cabe() {
        let mut a = Aduana::default();
        for n in 1..=MAX_ARCHIVOS as u32 {
            let ruta = format!(
                "Fotos de la familia/Años anteriores/Viaje número {}/Originales sin retocar/IMG_{n:08}.jpeg",
                n / 20
            );
            a.pasar((n, ruta, 1, 0)).unwrap();
        }
        assert_eq!((a.archivos.len(), a.rechazados), (MAX_ARCHIVOS, 0));
    }

    #[test]
    fn repetir_un_nombre_miles_de_veces_no_cuelga() {
        let mut a = Aduana::default();
        let antes = Instant::now();
        for n in 1..=30_000 {
            a.pasar((n, "foto.jpg".to_owned(), 1, 0)).unwrap();
        }
        assert!(
            antes.elapsed() < Duration::from_secs(15),
            "{:?}",
            antes.elapsed()
        );
        assert_eq!(a.archivos[2].ruta, "foto (3).jpg");
        assert_eq!(a.archivos[29_999].ruta, "foto (30000).jpg");
    }

    /// Mirar primero y mover después pisaba lo que apareciera entre medias.
    #[test]
    fn en_un_disco_que_no_sabe_tampoco_se_pisa_nada() {
        let c = std::env::temp_dir().join(format!("undaload-ocupar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        let (de, a) = (c.join("a.parte"), c.join("a"));
        std::fs::write(&de, b"nuevo").expect("escribir");
        std::fs::write(&a, b"de la persona").expect("escribir");
        let fin = ocupar_y_mover(&de, &a).map_err(|e| e.kind());
        assert_eq!(fin, Err(io::ErrorKind::AlreadyExists));
        assert_eq!(std::fs::read(&a).expect("leer"), b"de la persona");
        std::fs::remove_file(&a).expect("quitar");
        ocupar_y_mover(&de, &a).expect("libre");
        assert_eq!(std::fs::read(&a).expect("leer"), b"nuevo");
        // Si no se puede mover, el nombre se suelta.
        let libre = c.join("b");
        assert!(ocupar_y_mover(&de, &libre).is_err() && !libre.exists());
        let _ = std::fs::remove_dir_all(&c);
    }
}

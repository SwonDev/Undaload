//! I2P con el router de Undaload: nadie tiene que instalar ni encender otro programa.
//!
//! Solo anda mientras hay una sesión de torrents con I2P encendido, y vive y muere con ella. Va encerrado: no ve nada de
//! la persona, escucha en un solo puerto de este Mac y se conecta a otro, el del intermediario ([`crate::tunel`]), que
//! es por donde sale. Así va por la VPN o el proxy de los torrents, y al caerse o cambiarlos se corta con ellos.
//!
//! No se publica en la red ni lleva el tráfico de otros.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
use tokio_util::sync::CancellationToken;
use undaload_sistema::caja::{Caja, Permisos};
use undaload_sources::net::ReqwestTransport;

use crate::Result;
use crate::componentes::{GestorComponentes, i2pd};
use crate::directa::PoliticaRed;
use crate::procesos::Testigo;
use crate::tunel::{self, Paso, Tunel};

/// En el que atiende el router que tenga ya la persona.
const PUERTO_DE_SIEMPRE: u16 = 7656;
/// Lo que se espera antes de volver a arrancarlo si se cae. Cada vez, el doble.
const PRIMERA_ESPERA: Duration = Duration::from_secs(2);
const ULTIMA_ESPERA: Duration = Duration::from_secs(300);
/// Si ha durado esto, la caída no tiene que ver con la anterior.
const HA_IDO_BIEN: Duration = Duration::from_secs(300);
/// Lo que tarda en atender, con el Mac muy cargado.
const ATIENDE: Duration = Duration::from_secs(60);
const PLAZO_NOMBRES: Duration = Duration::from_secs(15);

/// Cómo está I2P, para contarlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoI2p {
    /// Se está descargando o comprobando el router.
    Preparando,
    /// Está en marcha y buscando por dónde entrar.
    Entrando,
    /// Los torrents de I2P ya pueden hablar con otros.
    Dentro,
    /// No ha podido arrancar. Se vuelve a intentar solo.
    Fallo,
}

/// El router, mientras lo necesite una sesión. Al soltarlo se cierra.
#[derive(Debug)]
pub(crate) struct Router {
    puerto: u16,
    estado: Arc<Mutex<EstadoI2p>>,
    corte: CancellationToken,
}

impl Drop for Router {
    fn drop(&mut self) {
        self.corte.cancel();
    }
}

/// Lo que necesita para andar.
struct Encargo {
    gestor: GestorComponentes,
    /// Donde apunta lo que sabe de la red.
    carpeta: PathBuf,
    puerto: u16,
    por: Option<String>,
    politica: PoliticaRed,
    /// Solo uno a la vez usa la carpeta: el de la sesión nueva espera a que acabe el de la anterior.
    turno: Arc<tokio::sync::Mutex<()>>,
}

impl Router {
    /// Lo pone en marcha detrás, y lo descarga antes si falta. Sale por `por`, y se corta con `corte`. Quien vaya a usarlo
    /// puede llamar desde ya a su puerto: contestará cuando esté.
    pub(crate) fn abrir(
        gestor: GestorComponentes,
        por: Option<String>,
        politica: PoliticaRed,
        corte: &CancellationToken,
        turno: Arc<tokio::sync::Mutex<()>>,
    ) -> Result<Self> {
        let puerto = puerto_libre()?;
        let corte = corte.child_token();
        let estado = Arc::new(Mutex::new(EstadoI2p::Preparando));
        let encargo = Encargo {
            carpeta: carpeta_de(&gestor),
            gestor,
            puerto,
            por,
            politica,
            turno,
        };
        let (suyo, hasta) = (estado.clone(), corte.clone());
        tokio::spawn(async move { encargo.llevar(&suyo, &hasta).await });
        Ok(Self {
            puerto,
            estado,
            corte,
        })
    }

    /// Dónde atiende a los torrents.
    pub(crate) const fn puerto(&self) -> u16 {
        self.puerto
    }

    pub(crate) fn estado(&self) -> EstadoI2p {
        *self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Encargo {
    async fn llevar(&self, estado: &Mutex<EstadoI2p>, corte: &CancellationToken) {
        let decir = |e| *estado.lock().unwrap_or_else(PoisonError::into_inner) = e;
        let mut espera = PRIMERA_ESPERA;
        loop {
            let empieza = Instant::now();
            let anda = async {
                let _turno = self.turno.lock().await;
                self.una_vez(&decir, corte).await
            };
            let fin = tokio::select! {
                biased;
                () = corte.cancelled() => return,
                fin = anda => fin,
            };
            if let Err(e) = fin {
                undaload_sistema::diario::anotar("i2p", e);
            }
            decir(EstadoI2p::Fallo);
            if empieza.elapsed() > HA_IDO_BIEN {
                espera = PRIMERA_ESPERA;
            }
            tokio::select! {
                biased;
                () = corte.cancelled() => return,
                () = tokio::time::sleep(espera) => {}
            }
            espera = (espera * 2).min(ULTIMA_ESPERA);
        }
    }

    /// Lo arranca y espera a que se cierre, que solo lo hace si algo va mal.
    async fn una_vez(&self, decir: &impl Fn(EstadoI2p), corte: &CancellationToken) -> Result<()> {
        decir(EstadoI2p::Preparando);
        let programa = self.gestor.asegurar_i2pd().await?;
        let nombres = ReqwestTransport::new(PLAZO_NOMBRES, None).with_interface(self.por.clone());
        // Cada vez uno nuevo, que se cierra con él: nadie más puede salir por aquí.
        let suyo = corte.child_token();
        let _al_acabar = suyo.clone().drop_guard();
        let paso = Arc::new(Paso::nuevo(true));
        let tunel = tunel::abrir_hasta(
            suyo,
            Arc::new(nombres),
            self.politica,
            paso,
            self.por.clone(),
        )
        .await?;
        let mut proceso = lanzar(&programa, &self.carpeta, self.puerto, &tunel)?;
        let _testigo = match proceso.id() {
            Some(pid) => Some(Testigo::de(pid, false)?),
            None => None,
        };
        tokio::select! {
            fin = proceso.wait() => return Err(cerrado(fin?)),
            atiende = esperar_a_que_atienda(self.puerto) => atiende?,
        }
        decir(EstadoI2p::Entrando);
        Err(cerrado(proceso.wait().await?))
    }
}

fn cerrado(fin: std::process::ExitStatus) -> Box<dyn std::error::Error + Send + Sync> {
    tf!("el router de I2P se ha cerrado solo ({fin})").into()
}

/// Donde el router apunta a quién conoce, para entrar antes la próxima vez.
pub(crate) fn carpeta_de(gestor: &GestorComponentes) -> PathBuf {
    gestor.carpeta().join("i2p")
}

/// Uno libre para TCP y para UDP: el router atiende en los dos con el mismo número.
fn puerto_libre() -> std::io::Result<u16> {
    let mut ultimo = Err(std::io::ErrorKind::AddrInUse.into());
    for _ in 0..16 {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0")?;
        let puerto = tcp.local_addr()?.port();
        ultimo = std::net::UdpSocket::bind(("127.0.0.1", puerto)).map(|_| puerto);
        if ultimo.is_ok() {
            break;
        }
    }
    ultimo
}

/// Lo que se le manda. Va en un archivo que solo lee la persona, porque lleva la clave del intermediario.
fn ajustes(puerto: u16, salida: &str) -> String {
    format!(
        "ipv4 = true\nipv6 = false\nnat = false\nlog = none\n\
         # Ni lleva lo de otros ni ayuda a que se encuentren.\n\
         notransit = true\nfloodfill = false\nbandwidth = L\nshare = 0\n\
         [ntcp2]\nenabled = true\npublished = false\nproxy = {salida}\n\
         [ssu2]\nenabled = false\npublished = false\n\
         [reseed]\nverify = true\nproxy = {salida}\n\
         [sam]\nenabled = true\naddress = 127.0.0.1\nport = {puerto}\nportudp = {puerto}\n\
         [http]\nenabled = false\n[httpproxy]\nenabled = false\n[socksproxy]\nenabled = false\n\
         [i2cp]\nenabled = false\n[i2pcontrol]\nenabled = false\n[upnp]\nenabled = false\n\
         [addressbook]\nenabled = false\n"
    )
}

fn lanzar(
    programa: &Path,
    carpeta: &Path,
    puerto: u16,
    tunel: &Tunel,
) -> Result<tokio::process::Child> {
    std::fs::create_dir_all(carpeta)?;
    let carpeta = carpeta.canonicalize()?;
    let suyos = carpeta.join("i2pd.conf");
    tunel.apuntar(&suyos, |salida| ajustes(puerto, salida))?;
    let suya = programa.parent().unwrap_or(programa);
    let mut orden = Caja {
        programa,
        lee: Some(suya),
        escribe: Some(&carpeta),
        puerto: Some(tunel.puerto()),
    }
    .orden_con(&Permisos {
        atiende: Some(puerto),
        lanza: &crate::componentes::interpretes(),
        ..Permisos::default()
    })?;
    let opcion = |nombre: &str, valor: &Path| {
        let mut o = std::ffi::OsString::from(nombre);
        o.push(valor);
        o
    };
    orden
        .arg(opcion("--conf=", &suyos))
        .arg(opcion("--datadir=", &carpeta))
        .arg(opcion(
            "--certsdir=",
            &suya.canonicalize()?.join(i2pd::CERTIFICADOS),
        ))
        .env("HOME", &carpeta)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(tokio::process::Command::from(orden)
        .kill_on_drop(true)
        .spawn()?)
}

/// ¿Contesta en ese puerto un router de I2P?
async fn atiende(puerto: u16) -> bool {
    let pregunta = async {
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", puerto)).await?;
        c.write_all(b"HELLO VERSION\n").await?;
        let mut dice = String::new();
        let mut c = tokio::io::BufReader::new(tokio::io::AsyncReadExt::take(c, 256));
        c.read_line(&mut dice).await?;
        std::io::Result::Ok(dice.starts_with("HELLO REPLY RESULT=OK"))
    };
    let plazo = Duration::from_secs(2);
    matches!(tokio::time::timeout(plazo, pregunta).await, Ok(Ok(true)))
}

async fn esperar_a_que_atienda(puerto: u16) -> Result<()> {
    let limite = Instant::now() + ATIENDE;
    while !atiende(puerto).await {
        if Instant::now() > limite {
            return Err(t!("el router de I2P no contesta").into());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}

/// El de la persona, si ya tiene uno en marcha. Con una VPN o un proxy no vale: saldría por su cuenta.
pub(crate) async fn el_de_la_persona(por: Option<&str>) -> Option<u16> {
    (por.is_none() && atiende(PUERTO_DE_SIEMPRE).await).then_some(PUERTO_DE_SIEMPRE)
}

/// Lo arranca y le pregunta, sin dejarle salir a ningún sitio.
pub(crate) async fn muestra(programa: &Path, mesa: &Path) -> Result<()> {
    let corte = CancellationToken::new();
    let _al_acabar = corte.clone().drop_guard();
    let tunel = tunel::abrir_hasta(
        corte,
        Arc::new(ReqwestTransport::new(PLAZO_NOMBRES, None)),
        PoliticaRed::PRODUCCION,
        Arc::new(Paso::nuevo(false)),
        None,
    )
    .await?;
    let puerto = puerto_libre()?;
    let mut proceso = lanzar(programa, mesa, puerto, &tunel)?;
    let fin = tokio::select! {
        fin = proceso.wait() => Err(cerrado(fin?)),
        fin = esperar_a_que_atienda(puerto) => fin,
    };
    let _ = proceso.kill().await;
    fin
}

#[cfg(test)]
#[path = "i2p/pruebas.rs"]
pub(crate) mod pruebas;

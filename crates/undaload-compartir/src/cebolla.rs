//! El paso por Tor: un servicio cebolla v3 para dar y el camino hasta uno para recibir, dentro de la app.
//!
//! - Ningún puerto en este Mac: los flujos llegan ya abiertos. Otro programa no puede colarse por `localhost`.
//! - Las claves viven solo en memoria. En `carpeta` quedan los guardias y los puntos de encuentro, bajo un
//!   apodo al azar; al olvidar una carpeta se borra también eso.
//! - El servicio va con autorización de cliente: sin invitación no se descifra ni dónde está. No basta para
//!   retirar una (Tor lo avisa: quien ya sabía llegar sigue llegando), y por eso [`Anfitrion`] la comprueba
//!   en cada petición.
//! - Es otro cliente que el de las búsquedas: lo que se haga con uno no se puede unir con lo del otro.
//!
//! `BitTorrent` no pasa por aquí, y no debe: ver [`crate`] y el porqué que da el Proyecto Tor.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use arti_client::config::TorClientConfigBuilder;
use arti_client::{BootstrapBehavior, IsolationToken, StreamPrefs, TorClient};
use futures::StreamExt as _;
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;
use tor_hscrypto::pk::{HsClientDescEncKey, HsClientDescEncSecretKey, HsId, HsIdKey, HsIdKeypair};
use tor_hsservice::RunningOnionService;
use tor_hsservice::config::{OnionServiceConfig, OnionServiceConfigBuilder};
use tor_keymgr::KeystoreSelector;
use tor_llcrypto::pk::{curve25519, ed25519};
use tor_proto::stream::IncomingStreamRequest;
use undaload_sources::tor_atado::{self, Donde, Motor};

use crate::anfitrion::Anfitrion;
use crate::invitacion::{Invitacion, Invitado, Secreto, clave_de_tor};
use crate::visita::{Camino, Flujo};

type Cliente = Arc<TorClient<Motor>>;

/// El puerto de dentro de Tor. No es de este Mac.
const PUERTO: u16 = 80;

/// Encuentros que se atienden a la vez.
const ENCUENTROS: usize = 64;

/// Cómo va la entrada en la red Tor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Paso {
    #[default]
    Apagado,
    /// Entrando, de 0 a 100.
    Entrando(u8),
    Dentro,
    /// No se ha podido.
    Fallo(String),
}

/// La red Tor de lo que se comparte.
#[derive(Clone)]
pub struct Cebolla {
    yo: Arc<Dentro>,
}

struct Dentro {
    carpeta: PathBuf,
    /// Por qué interfaz se entra en Tor: con una VPN elegida, por ella o no se entra.
    donde: Donde,
    cliente: tokio::sync::Mutex<Option<Cliente>>,
    /// Los servicios cuya clave ya tiene el cliente de ahora: no deja ponerla dos veces.
    con_clave: Mutex<HashSet<String>>,
    paso: watch::Sender<Paso>,
}

impl std::fmt::Debug for Cebolla {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cebolla({:?})", *self.yo.paso.borrow())
    }
}

fn error(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(e)
}

impl Cebolla {
    /// No toca la red ni el disco hasta que hace falta.
    #[must_use]
    pub fn nueva(carpeta: impl Into<PathBuf>, donde: Donde) -> Self {
        Self {
            yo: Arc::new(Dentro {
                carpeta: carpeta.into(),
                donde,
                cliente: tokio::sync::Mutex::default(),
                con_clave: Mutex::default(),
                paso: watch::Sender::default(),
            }),
        }
    }

    /// Cómo va, y avisa al cambiar.
    #[must_use]
    pub fn paso(&self) -> watch::Receiver<Paso> {
        self.yo.paso.subscribe()
    }

    fn con_clave(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.yo
            .con_clave
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Entra en la red, o da el que ya está dentro. Quien llame a la vez espera al mismo.
    async fn cliente(&self) -> io::Result<Cliente> {
        let mut puesto = self.yo.cliente.lock().await;
        if let Some(cliente) = &*puesto {
            return Ok(Arc::clone(cliente));
        }
        self.yo.paso.send_replace(Paso::Entrando(0));
        match self.entrar().await {
            Ok(cliente) => {
                *puesto = Some(Arc::clone(&cliente));
                self.yo.paso.send_replace(Paso::Dentro);
                Ok(cliente)
            }
            Err(e) => {
                self.yo.paso.send_replace(Paso::Fallo(e.to_string()));
                Err(e)
            }
        }
    }

    async fn entrar(&self) -> io::Result<Cliente> {
        // La app junta dos proveedores criptográficos y rustls no elige solo. Si ya hay uno, se respeta.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (estado, cache) = (
            self.yo.carpeta.join("estado"),
            self.yo.carpeta.join("cache"),
        );
        for carpeta in [&self.yo.carpeta, &estado, &cache] {
            solo_mia(carpeta)?;
        }
        let ajustes: TorClientConfigBuilder = serde_json::from_value(serde_json::json!({
            "storage": {
                "state_dir": estado,
                "cache_dir": cache,
                "keystore": {"primary": {"kind": "ephemeral"}},
            },
            "address_filter": {"allow_onion_addrs": true},
            "vanguards": {"mode": "lite"},
        }))?;
        let cliente = TorClient::with_runtime(tor_atado::motor(self.yo.donde.clone())?)
            .config(ajustes.build().map_err(error)?)
            .bootstrap_behavior(BootstrapBehavior::Manual)
            .create_unbootstrapped()
            .map_err(error)?;
        let mut sucesos = cliente.bootstrap_events();
        let paso = self.yo.paso.clone();
        let cuenta = async move {
            while let Some(s) = sucesos.next().await {
                let tanto = (s.as_frac().clamp(0.0, 1.0) * 100.0) as u8;
                paso.send_replace(Paso::Entrando(tanto));
            }
            std::future::pending::<()>().await;
        };
        tokio::select! {
            fin = cliente.bootstrap() => fin.map_err(error)?,
            () = cuenta => {}
        }
        Ok(cliente)
    }

    /// Sale de la red si nadie la usa ya: lo que siga abierto con ella conserva la suya hasta soltarse.
    pub async fn apagar(&self) {
        *self.yo.cliente.lock().await = None;
        self.con_clave().clear();
        self.yo.paso.send_replace(Paso::Apagado);
    }

    /// Ofrece una carpeta. Vive lo que viva lo que devuelve.
    ///
    /// # Errors
    /// Si no se entra en la red o no hay ninguna invitación: sin ellas no se abre a nadie.
    pub async fn ofrecer(
        &self,
        apodo: &str,
        clave: &Secreto,
        invitados: &[Invitado],
        anfitrion: Anfitrion,
    ) -> io::Result<Ofrecida> {
        let ajustes = ajustes_del_servicio(apodo, invitados)?;
        self.lanzar(apodo, clave, ajustes, move |flujo| {
            let anfitrion = anfitrion.clone();
            async move { anfitrion.atender(flujo).await }
        })
        .await
    }

    /// Pone en Tor algo que cuida él mismo quién entra, como la página del móvil: a un navegador no se le puede pedir la
    /// clave con la que se encuentra una carpeta. La dirección no se adivina ni sale en ninguna lista.
    ///
    /// # Errors
    /// Si no se entra en la red.
    pub async fn publicar<A, F>(
        &self,
        apodo: &str,
        clave: &Secreto,
        atender: A,
    ) -> io::Result<Ofrecida>
    where
        A: Fn(Box<dyn Flujo>) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = ()> + Send + 'static,
    {
        self.lanzar(apodo, clave, ajustes_sin_llave(apodo)?, atender)
            .await
    }

    async fn lanzar<A, F>(
        &self,
        apodo: &str,
        clave: &Secreto,
        ajustes: OnionServiceConfig,
        atender: A,
    ) -> io::Result<Ofrecida>
    where
        A: Fn(Box<dyn Flujo>) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = ()> + Send + 'static,
    {
        /// Uno que se acaba de soltar tarda un momento en dejar su sitio a otro.
        const INTENTOS: u32 = 20;
        let cliente = self.cliente().await?;
        let mut intento = 0;
        let (servicio, mut encuentros) = loop {
            let con_clave = self.con_clave().contains(apodo);
            let fin = if con_clave {
                cliente
                    .launch_onion_service(ajustes.clone())
                    .map(|s| s.map(|(s, e)| (s, e.boxed())))
            } else {
                cliente
                    .launch_onion_service_with_hsid(ajustes.clone(), clave_del_servicio(clave))
                    .map(|s| s.map(|(s, e)| (s, e.boxed())))
            };
            // La clave se queda puesta aunque el servicio no arranque.
            self.con_clave().insert(apodo.to_owned());
            intento += 1;
            match fin {
                Ok(Some(puesto)) => break puesto,
                Ok(None) => return Err(io::Error::other("el servicio está apagado")),
                Err(e) if intento == INTENTOS => return Err(error(e)),
                Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
            }
        };
        let corte = CancellationToken::new();
        let (parar, sitios) = (corte.clone(), Arc::new(Semaphore::new(ENCUENTROS)));
        tokio::spawn(async move {
            loop {
                let encuentro = tokio::select! {
                    () = parar.cancelled() => return,
                    e = encuentros.next() => match e { Some(e) => e, None => return },
                };
                // Sin sitio no se construye el circuito: cuesta, y es con lo que se ahoga a un servicio.
                let Ok(sitio) = Arc::clone(&sitios).try_acquire_owned() else {
                    tokio::spawn(async move { encuentro.reject().await });
                    continue;
                };
                let (atender, parar) = (atender.clone(), parar.clone());
                tokio::spawn(async move {
                    let _sitio = sitio;
                    tokio::select! {
                        () = parar.cancelled() => {}
                        () = atender_encuentro(encuentro, atender) => {}
                    }
                });
            }
        });
        Ok(Ofrecida {
            servicio: Mutex::new(Some(servicio)),
            corte,
            apodo: apodo.to_owned(),
            _cliente: cliente,
        })
    }

    /// El camino hasta la carpeta de una invitación.
    ///
    /// # Errors
    /// Si no se entra en la red.
    pub async fn camino(&self, invitacion: &Invitacion) -> io::Result<Arc<dyn Camino>> {
        let servicio = ed25519::PublicKey::from_bytes(&invitacion.servicio)
            .map(|k| HsIdKey::from(k).id())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "la dirección no vale"))?;
        let cliente = self.cliente().await?;
        // Si ya estaba puesta, es la de otra invitación a la misma carpeta: vale la última.
        let _ = cliente.remove_service_discovery_key(KeystoreSelector::Primary, servicio);
        let clave = curve25519::StaticSecret::from(invitacion.clave_de_tor().0);
        cliente
            .insert_service_discovery_key(
                KeystoreSelector::Primary,
                servicio,
                HsClientDescEncSecretKey::from(clave),
            )
            .map_err(error)?;
        Ok(Arc::new(PorTor {
            cliente,
            direccion: direccion(&servicio),
            circuitos: Mutex::default(),
        }))
    }

    /// Borra lo que quede en el disco de una carpeta que ya no se comparte. Con el servicio soltado.
    ///
    /// # Errors
    /// Si no se puede borrar.
    pub fn olvidar(&self, apodo: &str) -> io::Result<()> {
        // El apodo lo hace la app, pero de aquí sale lo que se borra.
        if !apodo_valido(apodo) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let servicios = self.yo.carpeta.join("estado").join("hss");
        for (que, es_carpeta) in [(apodo.to_owned(), true), (format!("{apodo}.lock"), false)] {
            let ruta = servicios.join(que);
            let fin = if es_carpeta {
                std::fs::remove_dir_all(ruta)
            } else {
                std::fs::remove_file(ruta)
            };
            match fin {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

fn solo_mia(carpeta: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(carpeta)?;
    std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(0o700))
}

/// Un apodo para el servicio. Queda en el disco: no dice de qué carpeta es.
#[must_use]
pub fn apodo_al_azar() -> String {
    let azar = Secreto::al_azar().0;
    azar[..10].iter().fold("c".to_owned(), |mut a, b| {
        use std::fmt::Write as _;
        let _ = write!(a, "{b:02x}");
        a
    })
}

fn apodo_valido(apodo: &str) -> bool {
    apodo.len() == 21 && apodo.bytes().all(|b| b.is_ascii_hexdigit())
}

fn clave_del_servicio(clave: &Secreto) -> HsIdKeypair {
    let par = ed25519::Keypair::from_bytes(&clave.0);
    HsIdKeypair::from(ed25519::ExpandedKeypair::from(&par))
}

/// La clave pública de un servicio: lo que va en sus invitaciones.
#[must_use]
pub fn publica(clave: &Secreto) -> [u8; 32] {
    ed25519::Keypair::from_bytes(&clave.0)
        .verifying_key()
        .to_bytes()
}

fn direccion(servicio: &HsId) -> String {
    use safelog::DisplayRedacted as _;
    servicio.display_unredacted().to_string()
}

/// Dónde se abre lo que se pone con [`Cebolla::publicar`]: «….onion».
///
/// # Errors
/// Si la clave no vale.
pub fn donde(clave: &Secreto) -> io::Result<String> {
    let publica = ed25519::PublicKey::from_bytes(&publica(clave))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "la dirección no vale"))?;
    Ok(direccion(&HsIdKey::from(publica).id()))
}

/// Los de algo que se encuentra solo con la dirección.
fn ajustes_sin_llave(apodo: &str) -> io::Result<OnionServiceConfig> {
    if !apodo_valido(apodo) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let ajustes: OnionServiceConfigBuilder = serde_json::from_value(serde_json::json!({
        "nickname": apodo,
        "num_intro_points": 3,
        "rate_limit_at_intro": {"rate": 20, "burst": 60},
        // Los que abre a la vez un navegador, con sitio para lo que se está viendo.
        "max_concurrent_streams_per_circuit": 16,
    }))?;
    ajustes.build().map_err(error)
}

fn ajustes_del_servicio(apodo: &str, invitados: &[Invitado]) -> io::Result<OnionServiceConfig> {
    if !apodo_valido(apodo) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let claves: serde_json::Map<String, serde_json::Value> = invitados
        .iter()
        .filter(|i| i.vigente())
        .map(|i| {
            let secreta = curve25519::StaticSecret::from(clave_de_tor(&i.semilla).0);
            let publica = HsClientDescEncKey::from(curve25519::PublicKey::from(&secreta));
            (format!("i{}", i.id), publica.to_string().into())
        })
        .collect();
    if claves.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "no hay ninguna invitación",
        ));
    }
    let ajustes: OnionServiceConfigBuilder = serde_json::from_value(serde_json::json!({
        "nickname": apodo,
        "num_intro_points": 3,
        // Los puntos de encuentro frenan a quien llame sin parar antes de que llegue aquí.
        "rate_limit_at_intro": {"rate": 20, "burst": 60},
        "max_concurrent_streams_per_circuit": 8,
        "restricted_discovery": {"enabled": true, "static_keys": claves},
    }))?;
    ajustes.build().map_err(error)
}

async fn atender_encuentro<A, F>(encuentro: tor_hsservice::RendRequest, atender: A)
where
    A: Fn(Box<dyn Flujo>) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let Ok(mut flujos) = encuentro.accept().await else {
        return;
    };
    let mut abiertos = tokio::task::JoinSet::new();
    loop {
        let pedido = tokio::select! {
            p = flujos.next() => match p { Some(p) => p, None => break },
            Some(_) = abiertos.join_next() => continue,
        };
        let suyo = matches!(
            pedido.request(),
            IncomingStreamRequest::Begin(b) if b.port().get() == PUERTO
        );
        if !suyo {
            // Otro puerto es alguien buscando qué más hay.
            let _ = pedido.shutdown_circuit();
            break;
        }
        let atender = atender.clone();
        abiertos.spawn(async move {
            let conectado = tor_cell::relaycell::msg::Connected::new_empty();
            if let Ok(flujo) = pedido.accept(conectado).await {
                atender(Box::new(flujo)).await;
            }
        });
    }
}

/// Una carpeta que se está ofreciendo. Al soltarla deja de estar.
pub struct Ofrecida {
    servicio: Mutex<Option<Arc<RunningOnionService>>>,
    corte: CancellationToken,
    apodo: String,
    /// Mientras se ofrezca, su red no se apaga.
    _cliente: Cliente,
}

impl std::fmt::Debug for Ofrecida {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ofrecida({})", self.se_llega())
    }
}

impl Ofrecida {
    fn servicio(&self) -> Option<Arc<RunningOnionService>> {
        self.servicio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// ¿Se puede llegar ya? Publicar dónde está tarda de unos segundos a un par de minutos.
    #[must_use]
    pub fn se_llega(&self) -> bool {
        self.servicio()
            .is_some_and(|s| s.status().state().is_fully_reachable())
    }

    /// Espera a que se pueda llegar, o a que pase `plazo`.
    pub async fn hasta_que_se_llegue(&self, plazo: Duration) -> bool {
        let Some(servicio) = self.servicio() else {
            return false;
        };
        let mut cambios = servicio.status_events();
        drop(servicio);
        let _ = tokio::time::timeout(plazo, async {
            while !self.se_llega() && cambios.next().await.is_some() {}
        })
        .await;
        self.se_llega()
    }

    /// Cambia quién puede encontrarla. Sin nadie, se cierra.
    ///
    /// # Errors
    /// Si Tor no lo acepta: entonces siguen los de antes, y es [`Anfitrion`] quien no los deja pasar.
    pub fn invitados(&self, invitados: &[Invitado]) -> io::Result<()> {
        match ajustes_del_servicio(&self.apodo, invitados) {
            Ok(ajustes) => match self.servicio() {
                Some(s) => s
                    .reconfigure(ajustes, tor_config::Reconfigure::AllOrNothing)
                    .map_err(error),
                None => Err(io::ErrorKind::NotConnected.into()),
            },
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                self.cerrar();
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Deja de ofrecerla y corta a quien esté dentro.
    pub fn cerrar(&self) {
        self.corte.cancel();
        self.servicio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

impl Drop for Ofrecida {
    fn drop(&mut self) {
        self.cerrar();
    }
}

struct PorTor {
    cliente: Cliente,
    direccion: String,
    /// El circuito de cada carril y de qué intento es.
    circuitos: Mutex<std::collections::HashMap<usize, (u32, IsolationToken)>>,
}

impl PorTor {
    fn circuito(&self, carril: usize, intento: u32) -> IsolationToken {
        let mut circuitos = self
            .circuitos
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let suyo = circuitos
            .entry(carril)
            .or_insert_with(|| (intento, IsolationToken::new()));
        if suyo.0 != intento {
            *suyo = (intento, IsolationToken::new());
        }
        suyo.1
    }
}

impl Camino for PorTor {
    fn abrir(
        &self,
        carril: usize,
        intento: u32,
    ) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn Flujo>>> + Send + '_>> {
        Box::pin(async move {
            let mut como = StreamPrefs::new();
            como.set_isolation(self.circuito(carril, intento));
            let flujo = self
                .cliente
                .connect_with_prefs((self.direccion.as_str(), PUERTO), &como)
                .await
                .map_err(|e| {
                    use arti_client::{ErrorKind, HasKind as _};
                    // Sin la clave no se sabe ni dónde está: es que la invitación ya no vale.
                    let clase = match e.kind() {
                        ErrorKind::OnionServiceMissingClientAuth
                        | ErrorKind::OnionServiceWrongClientAuth => io::ErrorKind::PermissionDenied,
                        _ => io::ErrorKind::NotConnected,
                    };
                    io::Error::new(clase, e)
                })?;
            Ok(Box::new(flujo) as Box<dyn Flujo>)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La dirección sale de la clave y de nada más: es la que tiene guardada el móvil.
    #[test]
    fn la_direccion_es_siempre_la_misma_para_una_clave() {
        let (una, otra) = (Secreto([7; 32]), Secreto([8; 32]));
        let suya = donde(&una).expect("vale");
        assert!(suya.ends_with(".onion") && suya.len() == 62, "{suya}");
        assert_eq!(suya, donde(&Secreto([7; 32])).expect("vale"));
        assert_ne!(suya, donde(&otra).expect("vale"));
        assert!(ajustes_sin_llave(&apodo_al_azar()).is_ok());
        assert!(ajustes_sin_llave("../fuera").is_err());
    }
}

//! Quien mantiene Tor encendido. Lo arranca, se entera de que se ha caído y lo vuelve a arrancar, sin que nadie tenga que
//! apagar y encender.
//!
//! Con Tor listo no trabaja: espera a que falle una consulta o a que cambie la red. Si no puede entrar lo intenta unas
//! cuantas veces, cada vez más despacio, y después se queda quieto hasta que haya otra red, despierte el Mac o alguien
//! pregunte algo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;

use super::{EstadoTor, RedPrivada, RedPrivadaInner, abrir};
use crate::tor_atado::Donde;

/// Lo que va y viene por una conexión.
pub trait Flujo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Flujo for T {}

/// Una conexión abierta por Tor.
pub type Conexion = Box<dyn Flujo>;

/// Las consultas seguidas que tienen que fallar por Tor, sin que vaya bien ninguna, para darlo por caído.
const SEGUIDAS: u32 = 3;
/// Lo que se espera sin que el arranque avance.
const SIN_AVANZAR: Duration = Duration::from_secs(40);
/// Lo que se deja entre un arranque que ha fallado y el siguiente. Después, a esperar a que cambie algo.
const ESPERAS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(12),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// Los fallos que se arreglan sin decir por qué.
const CALLADOS: u32 = 2;

/// De quién es la culpa de un fallo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum De {
    /// Del servidor al que se iba: Tor ha llegado hasta él.
    ElServidor,
    /// No ha contestado nadie por ese camino: puede ser el servidor, y puede ser Tor.
    Duda,
    /// No se entra en Tor, o se ha caído.
    Tor,
    /// Lo que guardó Tor está dañado, en esa carpeta de las suyas.
    LoGuardado(&'static str),
    /// Volver a intentarlo enseguida no lo arregla: el disco, los permisos o la hora.
    EsteMac,
}

#[derive(Clone, Debug)]
pub(super) struct Mal {
    pub de: De,
    /// Para acabar la frase «Tor no está: …».
    pub dicho: &'static str,
    /// Lo que ha dicho su biblioteca. Va al diario.
    pub detalle: String,
}

impl Mal {
    pub fn nuevo(de: De, dicho: &'static str, detalle: &dyn std::fmt::Display) -> Self {
        Self {
            de,
            dicho,
            detalle: detalle.to_string(),
        }
    }

    pub fn sin_tor(dicho: &'static str, detalle: &dyn std::fmt::Display) -> Self {
        Self::nuevo(De::Tor, dicho, detalle)
    }
}

/// Cómo va un arranque.
#[derive(Clone, Copy, Debug)]
pub(super) struct Avance {
    /// De cien.
    pub va: u8,
    /// Por qué no sigue, si se sabe.
    pub parado: Option<&'static str>,
}

/// Quien sabe arrancar Tor. En las pruebas, uno de mentira.
#[async_trait]
pub(super) trait Motor: Send + Sync {
    /// Arranca con lo guardado en `carpeta` y entrando por `donde`.
    async fn arrancar(
        &self,
        carpeta: &Path,
        donde: Donde,
        avance: &(dyn Fn(Avance) + Send + Sync),
    ) -> Result<Arc<dyn Cliente>, Mal>;
}

/// Tor listo.
#[async_trait]
pub(super) trait Cliente: Send + Sync {
    async fn abrir(
        &self,
        aislada: arti_client::IsolationToken,
        servidor: &str,
        puerto: u16,
    ) -> Result<Conexion, Mal>;
}

/// Prueba a llegar a una que siempre está, por tres caminos por si el que está mal es uno, y le vale el primero que llegue.
/// Tener lo guardado al día no quiere decir que se pueda salir: eso solo se sabe saliendo.
pub(super) async fn llega_a_alguna_parte(cliente: &dyn Cliente) -> bool {
    use futures::StreamExt as _;
    /// La página del propio Tor: a ella se llega por Tor, y no se le pide nada.
    const SEGURA: (&str, u16) = ("www.torproject.org", 443);
    const PLAZO: Duration = Duration::from_secs(7);
    let una = async |espera| {
        tokio::time::sleep(Duration::from_secs(espera)).await;
        let abre = cliente.abrir(arti_client::IsolationToken::new(), SEGURA.0, SEGURA.1);
        match tokio::time::timeout(PLAZO, abre).await {
            Ok(Ok(_)) => true,
            Ok(Err(mal)) => mal.de == De::ElServidor,
            Err(_) => false,
        }
    };
    let varias: futures::stream::FuturesUnordered<_> = [0, 1, 2].map(una).into_iter().collect();
    let llega = varias.any(std::future::ready);
    std::pin::pin!(llega).await
}

/// Lo que se le dice desde fuera.
#[derive(Default)]
struct Avisos {
    /// Hay que volver a entrar ya.
    sacudida: Notify,
    /// Alguien pregunta algo: si se estaba esperando a volver a intentarlo, se intenta ya.
    pregunta: Notify,
    /// Han fallado seguidas las bastantes.
    caida: Notify,
    seguidas: AtomicU32,
    ultimo: Mutex<Option<Mal>>,
}

/// Al soltarlo, deja de mantenerlo.
pub(super) struct Vigia {
    avisos: Arc<Avisos>,
    tarea: tokio::task::AbortHandle,
}

impl Drop for Vigia {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

impl Vigia {
    pub fn empezar(red: &RedPrivada) -> Self {
        let avisos = Arc::new(Avisos::default());
        let suya = Turno {
            red: Arc::downgrade(&red.inner),
            avisos: avisos.clone(),
        };
        Self {
            avisos,
            tarea: tokio::spawn(suya.mantener()).abort_handle(),
        }
    }

    pub fn sacudir(&self) {
        self.avisos.sacudida.notify_one();
    }

    pub fn preguntan(&self) {
        self.avisos.pregunta.notify_one();
    }

    pub fn ha_ido_bien(&self) {
        self.avisos.seguidas.store(0, Ordering::Relaxed);
    }

    /// Ya se ha comprobado: no hay que esperar a que fallen más.
    pub fn se_ha_caido(&self, mal: Mal) {
        *abrir(&self.avisos.ultimo) = Some(mal);
        self.avisos.seguidas.store(SEGUIDAS, Ordering::Relaxed);
        self.avisos.caida.notify_one();
    }

    pub fn ha_fallado(&self, mal: Mal) {
        *abrir(&self.avisos.ultimo) = Some(mal);
        if self.avisos.seguidas.fetch_add(1, Ordering::Relaxed) + 1 == SEGUIDAS {
            self.avisos.caida.notify_one();
        }
    }
}

struct Turno {
    red: Weak<RedPrivadaInner>,
    avisos: Arc<Avisos>,
}

impl Turno {
    async fn mantener(self) {
        let mut fallos = 0_u32;
        let mut primera = true;
        loop {
            let Some((motor, carpeta, donde)) = self.con_que() else {
                return;
            };
            let arranque = async {
                let cliente = self.arrancar(&*motor, &carpeta, donde, primera).await?;
                // Al volver, con lo guardado le basta para decir que está listo aunque no haya por dónde salir.
                if !primera && !llega_a_alguna_parte(&*cliente).await {
                    return Err(Mal::sin_tor(
                        t!("no contesta a tiempo"),
                        &"ningún camino contesta",
                    ));
                }
                Ok(cliente)
            };
            let fin = tokio::select! {
                fin = arranque => fin,
                // En otra red, lo que se había empezado ya no vale.
                () = self.avisos.sacudida.notified() => {
                    fallos = 0;
                    self.contar(EstadoTor::Volviendo, None);
                    continue;
                }
            };
            primera = false;
            match fin {
                Ok(cliente) => {
                    fallos = 0;
                    self.avisos.seguidas.store(0, Ordering::Relaxed);
                    if !self.contar(EstadoTor::Lista, Some(cliente)) {
                        return;
                    }
                    tokio::select! {
                        () = self.avisos.caida.notified() => self.anotar("se ha caído"),
                        () = self.avisos.sacudida.notified() => {}
                    }
                    self.contar(EstadoTor::Volviendo, None);
                }
                Err(mal) => {
                    fallos += 1;
                    undaload_sistema::diario::anotar(
                        "tor",
                        format!("{}: {}", mal.dicho, mal.detalle),
                    );
                    if let De::LoGuardado(cual) = mal.de
                        && fallos <= CALLADOS
                        && apartar(&carpeta, cual)
                    {
                        self.contar(EstadoTor::Volviendo, None);
                        continue;
                    }
                    let callado = fallos <= CALLADOS && mal.de == De::Tor;
                    self.contar(
                        if callado {
                            EstadoTor::Volviendo
                        } else {
                            EstadoTor::Fallo(mal.dicho.to_owned())
                        },
                        None,
                    );
                    let espera = ESPERAS.get(fallos as usize - 1).copied();
                    let un_rato = async {
                        match espera {
                            Some(espera) => tokio::time::sleep(espera).await,
                            // Ya no se insiste solo: hasta que cambie algo.
                            None => std::future::pending().await,
                        }
                    };
                    tokio::select! {
                        () = un_rato => {}
                        () = self.avisos.pregunta.notified() => {}
                        () = self.avisos.sacudida.notified() => fallos = 0,
                    }
                    self.contar(EstadoTor::Volviendo, None);
                }
            }
        }
    }

    fn con_que(&self) -> Option<(Arc<dyn Motor>, PathBuf, Donde)> {
        let red = self.red.upgrade()?;
        let donde = abrir(&red.donde).clone();
        Some((red.motor.clone(), red.carpeta.clone(), donde))
    }

    fn anotar(&self, que: &str) {
        let ultimo = abrir(&self.avisos.ultimo).take();
        let por = ultimo.map_or_else(String::new, |m| format!(": {}", m.detalle));
        undaload_sistema::diario::anotar("tor", format!("{que}{por}"));
    }

    /// Pone el estado, y con qué se sale, si sigue siendo el suyo. Dice si lo es: apagado o vuelto a encender, ya no.
    fn contar(&self, estado: EstadoTor, cliente: Option<Arc<dyn Cliente>>) -> bool {
        let Some(red) = self.red.upgrade() else {
            return false;
        };
        let vigia = abrir(&red.vigia);
        let soy_yo = vigia
            .as_ref()
            .is_some_and(|v| Arc::ptr_eq(&v.avisos, &self.avisos));
        if !soy_yo {
            return false;
        }
        let sale = cliente.is_none();
        let antes = std::mem::replace(&mut *abrir(&red.cliente), cliente);
        if sale && antes.is_some() {
            red.caidas.fetch_add(1, Ordering::Release);
        }
        let ha_cambiado = *red.estado.borrow() != estado;
        if ha_cambiado {
            red.estado.send_replace(estado.clone());
        }
        let oyentes = abrir(&red.oyentes).clone();
        drop(vigia);
        if ha_cambiado {
            for oyente in oyentes {
                oyente(estado.clone());
            }
        }
        true
    }

    /// Un arranque. Se deja si pasa un rato sin avanzar, que sin red puede no acabar nunca.
    async fn arrancar(
        &self,
        motor: &dyn Motor,
        carpeta: &Path,
        donde: Donde,
        primera: bool,
    ) -> Result<Arc<dyn Cliente>, Mal> {
        let (avanza, lleva) = (Notify::new(), AtomicU32::new(0));
        let parado: Mutex<Option<&'static str>> = Mutex::new(None);
        let avance = |como: Avance| {
            *abrir(&parado) = como.parado;
            let va = u32::from(como.va);
            if lleva.fetch_max(va, Ordering::Relaxed) < va {
                avanza.notify_one();
                // Al volver se dice que está volviendo, y no por dónde va.
                if primera {
                    self.contar(EstadoTor::Conectando(como.va), None);
                }
            }
        };
        let mut arranque = std::pin::pin!(motor.arrancar(carpeta, donde, &avance));
        loop {
            tokio::select! {
                fin = &mut arranque => return fin,
                quieto = tokio::time::timeout(SIN_AVANZAR, avanza.notified()) => {
                    if quieto.is_err() {
                        let dicho = abrir(&parado).unwrap_or(t!("no ha podido conectar"));
                        let llega = lleva.load(Ordering::Relaxed);
                        undaload_sistema::diario::anotar("tor", format!("parado en {llega} %"));
                        return Err(Mal::sin_tor(dicho, &"no avanza"));
                    }
                }
            }
        }
    }
}

/// Deja a un lado lo guardado que no se entiende, para empezar limpio. Se queda lo último apartado, por si hay que mirarlo.
fn apartar(carpeta: &Path, cual: &str) -> bool {
    let (suya, a_un_lado) = (carpeta.join(cual), carpeta.join(format!("{cual}-apartado")));
    let _ = std::fs::remove_dir_all(&a_un_lado);
    std::fs::rename(&suya, &a_un_lado)
        .inspect_err(|e| {
            undaload_sistema::diario::anotar("tor", format!("no se aparta {cual}: {e}"))
        })
        .is_ok()
}

#[cfg(test)]
pub(super) mod pruebas;

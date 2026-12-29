//! Tor de verdad, con la biblioteca del Proyecto Tor.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use arti_client::status::BlockageKind;
use arti_client::{ErrorKind as K, HasKind as _};
use async_trait::async_trait;
use futures::StreamExt as _;

use super::vigia::{Avance, Cliente, Conexion, De, Mal, Motor};
use crate::tor_atado::{self, Donde};

fn sin_arrancar() -> &'static str {
    t!("no ha podido arrancar")
}

fn sin_entrar() -> &'static str {
    t!("no ha podido conectar")
}

fn sin_permisos() -> &'static str {
    t!("no puede poner permisos en su carpeta")
}

fn mala_hora() -> &'static str {
    t!("la hora de este Mac no es la buena")
}

/// Donde guarda por dónde entra, y lo que sabe de la red.
const ESTADO: &str = "estado";
const CACHE: &str = "cache";

pub(super) struct DeVerdad;

struct Listo(Arc<arti_client::TorClient<tor_atado::Motor>>);

/// De quién es la culpa, según la biblioteca. Lo que no se conoce, del servidor: así no se da a Tor por caído.
fn mal(e: &arti_client::Error) -> Mal {
    let (de, dicho) = match e.kind() {
        K::PersistentStateCorrupted | K::KeystoreCorrupted => {
            (De::LoGuardado(ESTADO), sin_arrancar())
        }
        K::CacheCorrupted => (De::LoGuardado(CACHE), sin_arrancar()),
        K::PersistentStateAccessFailed
        | K::CacheAccessFailed
        | K::KeystoreAccessFailed
        | K::LocalResourceExhausted => (
            De::EsteMac,
            t!("no puede guardar lo suyo: mira si queda sitio en el disco"),
        ),
        K::FsPermissions => (De::EsteMac, sin_permisos()),
        K::ClockSkew => (De::EsteMac, mala_hora()),
        K::TorAccessFailed
        | K::LocalNetworkError
        | K::BootstrapRequired
        | K::DirectoryExpired
        | K::CircuitCollapse
        | K::TorNetworkTimeout
        | K::TorDirectoryError
        | K::TorDirectoryUnusable
        | K::ReactorShuttingDown
        | K::ArtiShuttingDown
        | K::NoPath
        | K::CircuitRefused
        | K::LocalResourceAlreadyInUse
        | K::TransientFailure => (De::Tor, sin_entrar()),
        // Lo dice quien lleva la salida, y otra puede poder.
        K::ExitTimeout
        | K::RemoteNetworkTimeout
        | K::RemoteNetworkFailed
        | K::RemoteStreamReset
        | K::RemoteStreamError => (De::Duda, sin_entrar()),
        _ => (De::ElServidor, sin_entrar()),
    };
    Mal::nuevo(de, dicho, e)
}

/// Al arrancar no hay servidor: lo que no se conoce es de Tor.
fn mal_al_arrancar(e: &arti_client::Error) -> Mal {
    let mut mal = mal(e);
    if e.kind() == K::InvalidConfig {
        // Su configuración ya se ha dado por buena: lo que dice así es que no sabe abrir la base de datos de la caché.
        mal.de = De::LoGuardado(CACHE);
        mal.dicho = sin_arrancar();
    } else if matches!(mal.de, De::ElServidor | De::Duda) {
        mal.de = De::Tor;
    }
    mal
}

fn del_disco(dicho: &'static str) -> impl Fn(std::io::Error) -> Mal {
    move |e| Mal::nuevo(De::EsteMac, dicho, &e)
}

#[async_trait]
impl Motor for DeVerdad {
    async fn arrancar(
        &self,
        carpeta: &Path,
        donde: Donde,
        avance: &(dyn Fn(Avance) + Send + Sync),
    ) -> Result<Arc<dyn Cliente>, Mal> {
        // La app junta dos proveedores criptográficos (los traen otras dependencias) y rustls no
        // elige solo: hay que decírselo. Si ya había uno fijado, se respeta.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

        // Asegura que la carpeta persistente exista con permisos restrictivos en Unix.
        let (estado, cache) = (carpeta.join(ESTADO), carpeta.join(CACHE));
        for dir in [carpeta, &estado, &cache] {
            std::fs::create_dir_all(dir).map_err(del_disco(t!(
                "no puede escribir en su carpeta: mira si queda sitio en el disco"
            )))?;
            #[cfg(unix)]
            cerrar_a_los_demas(dir).map_err(del_disco(sin_permisos()))?;
        }

        let config = arti_client::config::TorClientConfigBuilder::from_directories(&estado, &cache)
            .build()
            .map_err(|e| Mal::nuevo(De::EsteMac, sin_arrancar(), &e))?;
        let motor = tor_atado::motor(donde).map_err(del_disco(sin_arrancar()))?;
        let cliente = arti_client::TorClient::with_runtime(motor)
            .config(config)
            .bootstrap_behavior(arti_client::BootstrapBehavior::Manual)
            .create_unbootstrapped()
            .map_err(|e| mal_al_arrancar(&e))?;

        let mut eventos = cliente.bootstrap_events();
        let mut entrar = std::pin::pin!(cliente.bootstrap());
        loop {
            tokio::select! {
                fin = &mut entrar => {
                    fin.map_err(|e| mal_al_arrancar(&e))?;
                    break;
                }
                Some(como) = eventos.next() => avance(Avance {
                    va: (como.as_frac().clamp(0.0, 1.0) * 100.0).round() as u8,
                    parado: como.blocked().and_then(|b| match b.kind() {
                        BlockageKind::Offline => Some(t!("no hay conexión")),
                        BlockageKind::Filtering | BlockageKind::CantReachTor => {
                            Some(t!("esta conexión no deja entrar en Tor"))
                        }
                        BlockageKind::ClockSkewed => Some(mala_hora()),
                        _ => None,
                    }),
                }),
            }
        }
        Ok(Arc::new(Listo(cliente.clone())))
    }
}

#[async_trait]
impl Cliente for Listo {
    async fn abrir(
        &self,
        aislada: arti_client::IsolationToken,
        servidor: &str,
        puerto: u16,
    ) -> Result<Conexion, Mal> {
        /// Al elegir otra red se cortan todos los circuitos, y Arti puede dar uno que ya no vale.
        const INTENTOS: u32 = 4;
        let mut como = arti_client::StreamPrefs::new();
        como.set_isolation(aislada);
        if servidor.ends_with(".onion") {
            como.connect_to_onion_services(arti_client::config::BoolOrAuto::Explicit(true));
        }
        let mut intento = 1;
        loop {
            match self.0.connect_with_prefs((servidor, puerto), &como).await {
                Ok(conexion) => return Ok(Box::new(conexion)),
                // Por él no se ha llegado a pedir nada: se abre otro.
                Err(e) if e.kind() == K::CircuitCollapse && intento < INTENTOS => {
                    intento += 1;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                Err(e) => return Err(mal(&e)),
            }
        }
    }
}

/// Deja `dir` solo para quien usa la app, y lo comprueba: hay discos que dicen que sí y no guardan permisos. Dentro está
/// por dónde entra a Tor.
#[cfg(unix)]
pub(super) fn cerrar_a_los_demas(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    if std::fs::metadata(dir)?.permissions().mode() & 0o077 != 0 {
        return Err(std::io::Error::other("la pueden abrir otros usuarios"));
    }
    Ok(())
}

/// Con el Tor de verdad y sin red: entra por una interfaz que no existe, y no sale nada del Mac.
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sin_red() -> Donde {
        tokio::sync::watch::channel(Some("utun-que-no-existe".to_owned())).1
    }

    fn carpeta(que: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!("undaload-tor-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        c
    }

    /// Se queda intentando entrar, que es lo que hace sin red si lo guardado le vale.
    async fn sigue_en_ello(carpeta: &Path) -> bool {
        let arranque = DeVerdad.arrancar(carpeta, sin_red(), &|_| {});
        tokio::time::timeout(Duration::from_secs(2), arranque)
            .await
            .is_err()
    }

    async fn danar_y_volver(cual: &'static str, archivo: &str) {
        let c = carpeta(&archivo.replace('/', "-"));
        assert!(sigue_en_ello(&c).await, "limpio");
        let suyo = c.join(cual).join(archivo);
        assert!(suyo.exists(), "se llama de otra manera: {archivo}");
        std::fs::write(&suyo, "{{{ dañado").expect("dañado");
        let red = super::super::RedPrivada::nueva(&c).por(sin_red());
        let suya = red.clone();
        tokio::spawn(async move { suya.encender(|_| {}).await });
        let apartado = c.join(format!("{cual}-apartado")).join(archivo);
        let limpio = async {
            while !(apartado.exists() && suyo.exists()) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(20), limpio).await;
        assert!(apartado.exists() && suyo.exists(), "{archivo}");
        red.apagar();
        assert!(sigue_en_ello(&c).await, "lo nuevo vale: {archivo}");
        let _ = std::fs::remove_dir_all(&c);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_guardado_danado_se_aparta_y_arranca_limpio() {
        tokio::join!(
            danar_y_volver(ESTADO, "state/guards.json"),
            danar_y_volver(CACHE, "dir.sqlite3"),
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn si_no_hay_por_donde_ir_es_cosa_de_tor() {
        let c = carpeta("sin-ir");
        let (a, b) = (c.join(ESTADO), c.join(CACHE));
        for d in [&c, &a, &b] {
            std::fs::create_dir_all(d).expect("carpeta");
            cerrar_a_los_demas(d).expect("permisos");
        }
        let config = arti_client::config::TorClientConfigBuilder::from_directories(&a, &b)
            .build()
            .expect("vale");
        let listo = Listo(
            arti_client::TorClient::with_runtime(tor_atado::motor(sin_red()).expect("motor"))
                .config(config)
                .bootstrap_behavior(arti_client::BootstrapBehavior::Manual)
                .create_unbootstrapped()
                .expect("se crea"),
        );
        let aislada = arti_client::IsolationToken::new();
        let fin = listo.abrir(aislada, "ejemplo.invalid", 443).await;
        assert_eq!(fin.err().map(|m| m.de), Some(De::Tor));
        assert!(sigue_en_ello(&c).await, "dos a la vez en la misma carpeta");
        let _ = std::fs::remove_dir_all(&c);
    }
}

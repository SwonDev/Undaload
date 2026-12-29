//! Si el operador corta una web, o es la web la que falla. No se adivina: hacen falta las dos cosas, que por la conexión
//! normal falle como falla un corte y que por Tor sí se llegue.
//!
//! Falla como un corte si el nombre no existe para el operador o lo manda a su aviso, si la conexión se cierra de golpe al
//! decir a qué web se va, o si contesta otro con un certificado que no es de ella. Que no conteste nadie, que rechace la
//! conexión o que dé un error suyo no lo es: eso lo hace también una web caída.
//!
//! De aquí no sale ninguna galleta ni ninguna clave: se saluda y se cuelga.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustls_platform_verifier::Verifier;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{CertificateError, ClientConfig, Error};
use undaload_sources::net::{Nombrada, ip_es_local};

use crate::camino::PorTor;
use crate::salida::Salida;

/// Lo que se espera a cada paso. Ya ha fallado una vez: esto es solo para saber por qué.
const PLAZO: Duration = Duration::from_secs(8);
/// Por Tor se tarda más.
const PLAZO_TOR: Duration = Duration::from_secs(30);
/// Un cierre de golpe puede ser de un momento: se mira dos veces, con este rato en medio.
const OTRA_VEZ: Duration = Duration::from_millis(700);
const CIFRADO: u16 = 443;

/// En qué se nota que puede estar cortada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indicio {
    /// Para el operador, ese nombre no existe.
    SinNombre,
    /// El operador lo manda a su aviso, o a ningún sitio.
    AUnAviso,
    /// Se cierra de golpe al decir a qué web se va.
    DeGolpe,
    /// Contesta otro, con un certificado que no es de ella.
    ContestaOtro,
}

/// Con qué se mira.
#[derive(Clone)]
pub struct Sonda {
    nombrar: fn(&str) -> Nombrada,
    tls: Arc<ClientConfig>,
    /// Lo que dice sin mirar nada, para probar la app sin salir a Internet.
    ensayo: Option<(Option<Indicio>, bool)>,
    /// Las webs de mentira de las pruebas están en este Mac.
    #[cfg(test)]
    de_prueba: Option<SocketAddr>,
}

impl std::fmt::Debug for Sonda {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sonda")
    }
}

impl Sonda {
    /// La de verdad: el DNS de este Mac y los certificados de los que se fía macOS.
    ///
    /// # Errors
    /// Si no se puede preparar el cifrado.
    pub fn nueva() -> crate::Result<Self> {
        let cripto = Arc::new(aws_lc_rs::default_provider());
        let macos = Arc::new(Verifier::new(cripto.clone())?);
        let tls = ClientConfig::builder_with_provider(cripto)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(macos)
            .with_no_client_auth();
        Ok(Self::con(undaload_sources::net::preguntar_nombre, tls))
    }

    /// Una que no sale a Internet: dice siempre `indicio`, y si por Tor se llega.
    ///
    /// # Errors
    /// Como [`Self::nueva`].
    #[doc(hidden)]
    pub fn de_ensayo(indicio: Option<Indicio>, por_tor: bool) -> crate::Result<Self> {
        Ok(Self {
            ensayo: Some((indicio, por_tor)),
            ..Self::nueva()?
        })
    }

    fn con(nombrar: fn(&str) -> Nombrada, mut tls: ClientConfig) -> Self {
        // Lo que ofrece un navegador: sin esto, alguna web cierra.
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Self {
            nombrar,
            tls: Arc::new(tls),
            ensayo: None,
            #[cfg(test)]
            de_prueba: None,
        }
    }

    /// ¿Falla `host` por la conexión normal como falla un corte? Con una VPN o un proxy elegidos no se mira: por ahí no
    /// manda el operador.
    pub async fn mirar(&self, salida: &Salida, host: &str) -> Option<Indicio> {
        if let Some((indicio, _)) = self.ensayo {
            return indicio;
        }
        if salida.interfaz().is_some() || lo_ha_puesto_la_persona(host) {
            return None;
        }
        let (nombrar, suyo) = (self.nombrar, host.to_owned());
        let pregunta = tokio::task::spawn_blocking(move || nombrar(&suyo));
        let dicho = tokio::time::timeout(PLAZO, pregunta).await.ok()?.ok()?;
        let ips = match dicho {
            Nombrada::NoExiste => return Some(Indicio::SinNombre),
            Nombrada::AUnAviso => return Some(Indicio::AUnAviso),
            Nombrada::NoSeSabe => return None,
            Nombrada::En(ips) => ips,
        };
        let a = SocketAddr::from((ips.into_iter().find(|ip| !ip_es_local(*ip))?, CIFRADO));
        #[cfg(test)]
        let a = self.de_prueba.unwrap_or(a);
        let primero = self.saludar_en(a, host).await?;
        if primero != Indicio::DeGolpe {
            return Some(primero);
        }
        tokio::time::sleep(OTRA_VEZ).await;
        self.saludar_en(a, host).await
    }

    async fn saludar_en(&self, a: SocketAddr, host: &str) -> Option<Indicio> {
        // Que no se pueda ni conectar es de una web caída.
        let conexion = undaload_sources::net::conectar_por(a, None);
        let conexion = tokio::time::timeout(PLAZO, conexion).await.ok()?.ok()?;
        let saludo = self.saludar(conexion, host);
        let fin = tokio::time::timeout(PLAZO, saludo).await.ok()?;
        fin.err().as_ref().and_then(que_indica)
    }

    async fn saludar(
        &self,
        conexion: impl AsyncRead + AsyncWrite + Unpin,
        host: &str,
    ) -> io::Result<()> {
        let nombre = ServerName::try_from(host.to_owned())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let tls = TlsConnector::from(self.tls.clone());
        tls.connect(nombre, conexion).await.map(drop)
    }

    /// ¿Se llega por Tor, y es ella? Es lo que dice que era un corte.
    pub async fn llega_por(&self, tor: &PorTor, host: &str) -> bool {
        if let Some((_, llega)) = self.ensayo {
            return llega;
        }
        let entera = async {
            let quien = format!("corte-{host}");
            let conexion = tor(quien, host.to_owned(), CIFRADO, PLAZO_TOR).await?;
            self.saludar(conexion, host).await
        };
        matches!(tokio::time::timeout(PLAZO_TOR, entera).await, Ok(Ok(())))
    }
}

/// Lo que cuenta un saludo que no ha salido. Un certificado caducado o anulado es cosa de la web.
fn que_indica(e: &io::Error) -> Option<Indicio> {
    use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    if matches!(
        e.kind(),
        ConnectionReset | ConnectionAborted | BrokenPipe | UnexpectedEof
    ) {
        return Some(Indicio::DeGolpe);
    }
    match e.get_ref()?.downcast_ref::<Error>()? {
        Error::InvalidCertificate(
            CertificateError::Expired
            | CertificateError::ExpiredContext { .. }
            | CertificateError::Revoked
            | CertificateError::NotValidYet
            | CertificateError::NotValidYetContext { .. },
        ) => None,
        Error::InvalidCertificate(_) => Some(Indicio::ContestaOtro),
        _ => None,
    }
}

/// La persona puede tener cerrada una web en `/etc/hosts`. Eso no lo ha hecho el operador, y no se le lleva la contraria.
fn lo_ha_puesto_la_persona(host: &str) -> bool {
    std::fs::read_to_string("/etc/hosts").is_ok_and(|hay| consta(&hay, host))
}

fn consta(hosts: &str, host: &str) -> bool {
    hosts
        .lines()
        .filter_map(|l| l.split('#').next())
        .flat_map(|l| l.split_whitespace().skip(1))
        .any(|nombre| nombre.eq_ignore_ascii_case(host))
}

/// Las webs que ya se han mirado. Solo en memoria: por dónde se pasa no se apunta en el disco.
#[derive(Clone, Debug, Default)]
pub struct Sabidas(Arc<Mutex<HashMap<String, (bool, Instant)>>>);

impl Sabidas {
    /// Un corte dura, y aun así se vuelve a probar por la normal.
    const CORTADA: Duration = Duration::from_secs(6 * 3600);
    /// Que no lo era puede cambiar enseguida.
    const NO_ERA: Duration = Duration::from_secs(10 * 60);

    /// Lo que se sabe de `host`: si está cortada o si se miró y no lo estaba. Nada si no se ha mirado o ya no vale.
    #[must_use]
    pub fn de(&self, host: &str) -> Option<bool> {
        let sabidas = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (cortada, cuando) = *sabidas.get(host)?;
        let vale = if cortada { Self::CORTADA } else { Self::NO_ERA };
        (cuando.elapsed() < vale).then_some(cortada)
    }

    pub fn apuntar(&self, host: &str, cortada: bool) {
        let mut sabidas = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sabidas.retain(|_, (_, cuando)| cuando.elapsed() < Self::CORTADA);
        sabidas.insert(host.to_owned(), (cortada, Instant::now()));
    }

    pub fn olvidar(&self) {
        let mut sabidas = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sabidas.clear();
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::pki_types::CertificateDer;
    use tokio_rustls::rustls::{RootCertStore, ServerConfig};

    use super::*;

    const WEB: &str = "web.example";
    const PUBLICA: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::new(203, 0, 113, 7));

    /// Cómo se porta quien contesta.
    #[derive(Clone)]
    enum Contesta {
        /// Es ella.
        Bien(Arc<ServerConfig>),
        /// Cierra de golpe en cuanto oye a qué web se va.
        DeGolpe,
        /// Lo mismo, solo la primera vez.
        UnaVez(Arc<ServerConfig>),
        /// Coge la llamada y no dice nada.
        Callada,
    }

    async fn servidor(como: Contesta) -> SocketAddr {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let a = escucha.local_addr().expect("dirección");
        tokio::spawn(async move {
            let mut llamadas = 0;
            while let Ok((mut c, _)) = escucha.accept().await {
                llamadas += 1;
                let como = como.clone();
                tokio::spawn(async move {
                    match como {
                        Contesta::Bien(config) => {
                            let _ = TlsAcceptor::from(config).accept(c).await;
                        }
                        Contesta::UnaVez(config) if llamadas > 1 => {
                            let _ = TlsAcceptor::from(config).accept(c).await;
                        }
                        Contesta::DeGolpe | Contesta::UnaVez(_) => {
                            let _ = c.read(&mut [0; 64]).await;
                            // Sin leer lo que queda, macOS manda un corte y no una despedida.
                            drop(c);
                        }
                        Contesta::Callada => {
                            let _ = c.read(&mut [0; 4096]).await;
                            tokio::time::sleep(Duration::from_secs(60)).await;
                            let _ = c.shutdown().await;
                        }
                    }
                });
            }
        });
        a
    }

    fn certificado(nombre: &str) -> (Arc<ServerConfig>, CertificateDer<'static>) {
        let carpeta = crate::directa::pruebas::dir_temporal("corte");
        let (config, suyo) = crate::pruebas::tls::certificado(&carpeta, &format!("DNS:{nombre}"));
        std::fs::remove_dir_all(&carpeta).expect("recoger");
        (Arc::new(config), suyo)
    }

    /// Una que se fía de ese certificado y de ninguno más.
    fn sonda(nombrar: fn(&str) -> Nombrada, de: &CertificateDer<'static>, a: SocketAddr) -> Sonda {
        let mut raices = RootCertStore::empty();
        raices.add(de.clone()).expect("raíz");
        let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versiones")
            .with_root_certificates(raices)
            .with_no_client_auth();
        Sonda {
            de_prueba: Some(a),
            ..Sonda::con(nombrar, tls)
        }
    }

    fn esta(_: &str) -> Nombrada {
        Nombrada::En(vec![PUBLICA])
    }

    fn hacia(a: SocketAddr) -> PorTor {
        Arc::new(move |_, _, _, _| {
            Box::pin(async move {
                let c: Box<dyn crate::camino::Flujo> =
                    Box::new(tokio::net::TcpStream::connect(a).await?);
                Ok(c)
            })
        })
    }

    #[tokio::test]
    async fn cada_manera_de_cortar_se_nota() {
        type Caso = (fn(&str) -> Nombrada, SocketAddr, Indicio);
        let (_, suyo) = certificado(WEB);
        let (otro, _) = certificado("aviso.example");
        let nadie = servidor(Contesta::DeGolpe).await;
        let del_operador = servidor(Contesta::Bien(otro)).await;
        let casos: [Caso; 4] = [
            (|_| Nombrada::NoExiste, nadie, Indicio::SinNombre),
            (|_| Nombrada::AUnAviso, nadie, Indicio::AUnAviso),
            (esta, nadie, Indicio::DeGolpe),
            (esta, del_operador, Indicio::ContestaOtro),
        ];
        for (nombrar, a, indicio) in casos {
            let s = sonda(nombrar, &suyo, a);
            assert_eq!(s.mirar(&Salida::default(), WEB).await, Some(indicio));
        }
    }

    /// Una web caída, una que va bien y un corte de un momento no lo son. Con una VPN elegida no se mira.
    #[tokio::test]
    async fn una_web_caida_no_es_un_corte() {
        let (ella, suyo) = certificado(WEB);
        let cerrado = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let nadie = cerrado.local_addr().expect("dirección");
        drop(cerrado);
        let bien = servidor(Contesta::Bien(ella.clone())).await;
        let una_vez = servidor(Contesta::UnaVez(ella)).await;
        for a in [nadie, bien, una_vez] {
            let s = sonda(esta, &suyo, a);
            assert_eq!(s.mirar(&Salida::default(), WEB).await, None);
        }
        let s = sonda(|_| Nombrada::NoSeSabe, &suyo, bien);
        assert_eq!(s.mirar(&Salida::default(), WEB).await, None);
        let s = sonda(|_| Nombrada::NoExiste, &suyo, bien);
        assert_eq!(s.mirar(&Salida::cerrada(), WEB).await, None);
    }

    /// La que coge la llamada y se calla está mal, pero no cortada.
    #[tokio::test]
    async fn la_que_no_dice_nada_tampoco() {
        let (_, suyo) = certificado(WEB);
        let callada = servidor(Contesta::Callada).await;
        let s = sonda(esta, &suyo, callada);
        assert_eq!(s.mirar(&Salida::default(), WEB).await, None);
    }

    /// Por Tor tiene que contestar ella: si contesta otro o no contesta nadie, no se dice que la corten.
    #[tokio::test]
    async fn solo_es_un_corte_si_por_tor_contesta_ella() {
        let (ella, suyo) = certificado(WEB);
        let (otro, _) = certificado("otra.example");
        let bien = servidor(Contesta::Bien(ella)).await;
        let s = sonda(esta, &suyo, bien);
        assert!(s.llega_por(&hacia(bien), WEB).await);
        for a in [
            servidor(Contesta::Bien(otro)).await,
            servidor(Contesta::DeGolpe).await,
        ] {
            assert!(!s.llega_por(&hacia(a), WEB).await);
        }
        let caido: PorTor =
            Arc::new(|_, _, _, _| Box::pin(async { Err(io::ErrorKind::HostUnreachable.into()) }));
        assert!(!s.llega_por(&caido, WEB).await);
    }

    #[test]
    fn lo_que_cierra_la_persona_en_su_mac_no_es_del_operador() {
        let hosts = "127.0.0.1 localhost\n0.0.0.0 juego.example WWW.juego.example # para no jugar\n#0.0.0.0 web.example\n";
        for (host, si) in [
            ("juego.example", true),
            ("www.juego.example", true),
            ("web.example", false),
            ("jugar", false),
        ] {
            assert_eq!(consta(hosts, host), si, "{host}");
        }
    }

    #[test]
    fn lo_sabido_se_recuerda_y_se_olvida() {
        let s = Sabidas::default();
        assert_eq!(s.de(WEB), None);
        s.apuntar(WEB, true);
        s.apuntar("otra.example", false);
        assert_eq!((s.de(WEB), s.de("otra.example")), (Some(true), Some(false)));
        s.olvidar();
        assert_eq!(s.de(WEB), None);
    }
}

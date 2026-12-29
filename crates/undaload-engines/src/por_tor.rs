//! Lo que se baja desde el navegador con la búsqueda privada puesta va por Tor.
//!
//! No es cosa de cada petición: va en el asa con la que trabajan las directas y los vídeos (`por_tor`), y la heredan sus
//! trozos, sus saltos y sus reintentos. La descarga lo lleva apuntado, así que también lo hereda lo que se reanude otro
//! día. Con esa asa no hay interfaz, ni nombres que preguntar, ni cuentas: solo el paso de [`crate::tunel`] que lleva
//! aquí, y a él se le dice el nombre tal cual.
//!
//! Si Tor no puede, no sale nada hasta que se haya avisado y [`Via`] diga que se sigue por la conexión normal. Al volver,
//! regresa a él lo que se pueda cortar sin perder lo bajado.

use std::io;
use std::time::Duration;

use tokio::sync::watch;
use undaload_sources::net::{HttpTransport as _, Request, Response, TransportError};
use undaload_sources::red_privada::{EstadoTor, Via};

use crate::camino::{Flujo, PorTor};
use crate::salida::Salida;

/// En lugar del nombre de una interfaz. Ninguna puede llamarse así, que macOS no admite tantas letras: a quien no sepa
/// lo que es, no le sale nada.
pub(crate) const TOR: &str = "undaload-por-tor";
/// Lo que se espera a que se abra una conexión: por Tor se tarda más.
pub(crate) const PLAZO: Duration = Duration::from_secs(60);
const PLAZO_NORMAL: Duration = Duration::from_secs(20);
/// Conexiones a la vez para una descarga. Van todas por el mismo camino de Tor: con más no va más deprisa, y le pesa a
/// la red.
pub(crate) const PARTES: usize = 2;
/// Lo que se dice de una web que no cifra.
pub const NO_CIFRA: &str =
    "esa web no cifra lo que manda, y por Tor lo leería quien lleva la salida: no se descarga";
/// Con quién va por Tor: el mismo camino que las páginas, para que la web no vea llegar a otro.
const QUIEN: &str = "navegador-tor";

/// Cómo se presenta: igual que el navegador, que es de donde viene.
pub const COMO: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                        Version/27.2 Safari/605.1.15";

/// Con qué se sale, y cómo está.
#[derive(Clone)]
pub struct Tor {
    conectar: PorTor,
    estado: watch::Receiver<EstadoTor>,
    via: watch::Receiver<Via>,
    /// La conexión normal, para cuando Tor no pueda y ya se haya avisado.
    salida: Salida,
    /// Por el camino de quién va.
    quien: std::sync::Arc<str>,
}

/// Por dónde puede ir ahora lo que nació por Tor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ahora {
    PorTor,
    /// Tor no puede y ya se ha avisado.
    Normal,
    /// Por ningún sitio, y por qué.
    No(&'static str),
}

impl Tor {
    #[must_use]
    pub fn nuevo(
        conectar: PorTor,
        estado: watch::Receiver<EstadoTor>,
        via: watch::Receiver<Via>,
        salida: Salida,
    ) -> Self {
        Self {
            conectar,
            estado,
            via,
            salida,
            quien: QUIEN.into(),
        }
    }

    /// Para algo que no es del navegador: con otro nombre va por otro camino, y nadie ve que es el mismo.
    #[must_use]
    pub(crate) fn como(mut self, quien: &str) -> Self {
        self.quien = quien.into();
        self
    }

    #[must_use]
    pub fn ahora(&self) -> Ahora {
        let estado = self.estado.borrow().clone();
        // Lo primero: apagada la búsqueda privada, lo que se decidiera antes ya no vale.
        if estado == EstadoTor::Apagada {
            return Ahora::No("va por Tor, y la búsqueda privada está apagada");
        }
        match *self.via.borrow() {
            Via::Normal => Ahora::Normal,
            Via::Avisando | Via::Esperando => Ahora::No("va por Tor, y Tor no responde"),
            Via::Tor if estado.esta_lista() => Ahora::PorTor,
            Via::Tor => Ahora::No("va por Tor, que se está conectando"),
        }
    }

    /// Espera a que se pueda ir por algún sitio. Dice si se puede.
    pub async fn espera(&self, plazo: Duration) -> bool {
        let mut suyo = self.clone();
        let va = async {
            while matches!(suyo.ahora(), Ahora::No(_)) {
                if suyo.cambia().await.is_none() {
                    return false;
                }
            }
            true
        };
        tokio::time::timeout(plazo, va).await.unwrap_or(false)
    }

    /// Acaba cuando puede haber cambiado. Nada, si ya no va a cambiar.
    pub(crate) async fn cambia(&mut self) -> Option<()> {
        tokio::select! {
            fin = self.estado.changed() => fin.ok(),
            fin = self.via.changed() => fin.ok(),
        }
    }

    pub(crate) async fn abrir(&self, servidor: &str, puerto: u16) -> io::Result<Box<dyn Flujo>> {
        match self.ahora() {
            Ahora::Normal => self.por_la_normal(servidor, puerto).await,
            Ahora::No(_)
                if *self.via.borrow() != Via::Tor
                    || *self.estado.borrow() == EstadoTor::Apagada =>
            {
                Err(io::ErrorKind::NetworkUnreachable.into())
            }
            // Conectándose también: quien abre espera a que esté.
            _ => {
                let mut via = self.via.clone();
                tokio::select! {
                    biased;
                    _ = via.wait_for(|v| *v != Via::Tor) => Err(io::ErrorKind::NetworkUnreachable.into()),
                    fin = (self.conectar)(self.quien.to_string(), servidor.to_owned(), puerto, PLAZO) => fin,
                }
            }
        }
    }

    /// Abre una conexión por Tor con el camino de `etiqueta`, aparte del de las páginas, para algo que no se baja del
    /// navegador. Por la conexión normal no va nunca, tampoco cuando ya se ha avisado de que Tor no puede.
    ///
    /// # Errors
    /// Si Tor no está, o ese servidor no contesta.
    pub async fn abrir_como(
        &self,
        etiqueta: &str,
        servidor: &str,
        puerto: u16,
    ) -> io::Result<Box<dyn Flujo>> {
        if self.ahora() != Ahora::PorTor {
            return Err(io::ErrorKind::NetworkUnreachable.into());
        }
        let mut via = self.via.clone();
        tokio::select! {
            biased;
            _ = via.wait_for(|v| *v != Via::Tor) => Err(io::ErrorKind::NetworkUnreachable.into()),
            fin = (self.conectar)(etiqueta.to_owned(), servidor.to_owned(), puerto, PLAZO) => fin,
        }
    }

    async fn por_la_normal(&self, servidor: &str, puerto: u16) -> io::Result<Box<dyn Flujo>> {
        // Fuera de Tor no existe, y preguntarlo diría qué se quería visitar.
        if es_onion(servidor) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let abrir = async {
            let a = self
                .salida
                .transporte(PLAZO_NORMAL)
                .resolver_y_verificar_publico(servidor, puerto)
                .await
                .map_err(|_| io::ErrorKind::NotFound)?
                .ok_or(io::ErrorKind::PermissionDenied)?;
            let interfaz = self.salida.interfaz();
            undaload_sources::net::conectar_por(a, interfaz.as_deref()).await
        };
        let conexion = tokio::time::timeout(PLAZO_NORMAL, abrir)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        Ok(Box::new(conexion))
    }
}

/// Por qué no puede ir ahora, dicho para quien la ve esperar. Nada si puede.
pub(crate) fn falta(tor: Option<&Tor>) -> Option<String> {
    let dicho = match tor.map(Tor::ahora) {
        Some(Ahora::PorTor | Ahora::Normal) => return None,
        Some(Ahora::No(dicho)) => dicho,
        None => "va por Tor, y la búsqueda privada está apagada",
    };
    Some(crate::directa::espera_a_su_proxy(dicho))
}

/// Un servicio de Tor va cifrado por dentro, de punta a punta, aunque su dirección empiece por `http`.
pub(crate) fn es_onion(servidor: &str) -> bool {
    servidor
        .trim_end_matches('.')
        .to_ascii_lowercase()
        .ends_with(".onion")
}

/// Un cliente para algo de Internet que va por Tor, y solo cifrado: el servidor de modelos que haya puesto la persona. Con
/// la misma regla que lo demás si Tor no puede.
pub struct Cliente {
    tor: Tor,
    tunel: tokio::sync::OnceCell<crate::tunel::Tunel>,
}

impl Cliente {
    #[must_use]
    pub fn nuevo(tor: Tor) -> Self {
        Self {
            tor,
            tunel: tokio::sync::OnceCell::new(),
        }
    }

    /// # Errors
    /// Si no se puede abrir el paso.
    pub async fn dar(&self) -> crate::Result<reqwest::Client> {
        let paso = std::sync::Arc::new(crate::tunel::Paso::nuevo(true));
        let abre = || crate::tunel::abrir_por_tor(self.tor.clone(), paso);
        let tunel = self.tunel.get_or_try_init(abre).await?;
        Ok(por_el_paso(tunel)?
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()?)
    }
}

/// Un cliente que no sabe salir más que por ese paso. Los nombres se los dice a él, y no los pregunta.
pub(crate) fn por_el_paso(tunel: &crate::tunel::Tunel) -> reqwest::Result<reqwest::ClientBuilder> {
    let paso = reqwest::Proxy::all(format!("http://127.0.0.1:{}", tunel.puerto()))?
        .basic_auth(crate::tunel::USUARIO, tunel.clave());
    Ok(reqwest::Client::builder()
        .connect_timeout(PLAZO)
        .proxy(paso))
}

/// Lo más que se lee de una respuesta suelta, si quien pide no dice otra cosa.
const TOPE: usize = 8 * 1024 * 1024;

/// Pide algo suelto por ese paso, sin seguir saltos.
pub(crate) async fn pedir(
    tunel: &crate::tunel::Tunel,
    pedido: &Request,
) -> Result<Response, TransportError> {
    let otro = |e: reqwest::Error| TransportError::Other(crate::fallos::causa(&e));
    let cliente = por_el_paso(tunel)
        .map_err(otro)?
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(COMO)
        .build()
        .map_err(otro)?;
    let mut pide = cliente.get(&pedido.url);
    for (nombre, valor) in &pedido.headers {
        pide = pide.header(nombre, valor);
    }
    let mut llega = pide.send().await.map_err(otro)?;
    let status = llega.status().as_u16();
    let headers = llega.headers().iter();
    let headers = headers
        .filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned())))
        .collect();
    let limit = pedido.max_response_bytes.unwrap_or(TOPE);
    let mut body = Vec::new();
    while let Some(trozo) = llega.chunk().await.map_err(otro)? {
        if body.len() + trozo.len() > limit {
            return Err(TransportError::ResponseTooLarge {
                url: pedido.url.clone(),
                limit,
            });
        }
        body.extend_from_slice(&trozo);
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::directa::Directas;
    use crate::directa::pruebas::{dir_temporal, leer_peticion_http};
    use crate::engine::EstadoDescarga;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};

    /// Tor de mentira: lleva a un servidor de este Mac todo lo que acabe en «.onion», y apunta lo que se le pide.
    pub(crate) struct DeMentira {
        pub tor: Tor,
        pub estado: watch::Sender<EstadoTor>,
        pub via: watch::Sender<Via>,
        pub pedidos: Arc<Mutex<Vec<String>>>,
    }

    pub(crate) fn de_mentira(puerto: u16) -> DeMentira {
        let (estado, via) = (
            watch::Sender::new(EstadoTor::Lista),
            watch::Sender::new(Via::Tor),
        );
        let pedidos: Arc<Mutex<Vec<String>>> = Arc::default();
        let suyos = pedidos.clone();
        let conectar: PorTor = Arc::new(move |quien, servidor, p, _| {
            suyos
                .lock()
                .expect("cerrojo")
                .push(format!("{quien} {servidor}:{p}"));
            Box::pin(async move {
                let c = TcpStream::connect(("127.0.0.1", puerto)).await?;
                Ok(Box::new(c) as Box<dyn Flujo>)
            })
        });
        // Por la normal no sale nada en una prueba: a quien lo intente se le nota en que falla.
        let tor = Tor::nuevo(
            conectar,
            estado.subscribe(),
            via.subscribe(),
            Salida::cerrada(),
        );
        DeMentira {
            tor,
            estado,
            via,
            pedidos,
        }
    }

    impl DeMentira {
        pub(crate) fn pedidos(&self) -> Vec<String> {
            self.pedidos.lock().expect("cerrojo").clone()
        }
    }

    /// Un archivo que se deja bajar por trozos, detrás de un salto. Apunta las cabeceras de cada petición.
    async fn servidor(datos: Vec<u8>, despacio: bool) -> (u16, Arc<Mutex<Vec<String>>>) {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        let vistas: Arc<Mutex<Vec<String>>> = Arc::default();
        let (suyas, datos) = (vistas.clone(), Arc::new(datos));
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                let (vistas, datos) = (suyas.clone(), datos.clone());
                tokio::spawn(async move {
                    let pide = leer_peticion_http(&mut c).await;
                    vistas.lock().expect("cerrojo").push(pide.clone());
                    if pide.starts_with("GET /salta") {
                        let salto = "HTTP/1.1 302 Found\r\nLocation: http://otro.onion/faro.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = c.write_all(salto.as_bytes()).await;
                        return;
                    }
                    let total = datos.len();
                    let rango = pide.to_ascii_lowercase();
                    let rango = rango.split("range: bytes=").nth(1).and_then(|r| {
                        let (a, b) = r.lines().next()?.split_once('-')?;
                        let fin = b.trim().parse().unwrap_or(total - 1);
                        Some((a.parse::<usize>().ok()?, fin.min(total - 1)))
                    });
                    let (a, b) = rango.unwrap_or((0, total - 1));
                    let estado = if rango.is_some() {
                        format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}")
                    } else {
                        "200 OK".to_owned()
                    };
                    let cabecera = format!(
                        "HTTP/1.1 {estado}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nETag: \"faro\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b - a + 1
                    );
                    let _ = c.write_all(cabecera.as_bytes()).await;
                    for trozo in datos[a..=b].chunks(64 * 1024) {
                        if c.write_all(trozo).await.is_err() {
                            return;
                        }
                        if despacio {
                            tokio::time::sleep(Duration::from_millis(40)).await;
                        }
                    }
                });
            }
        });
        (puerto, vistas)
    }

    fn datos(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    async fn hasta(
        d: &Directas,
        id: &str,
        que: &str,
        ya: impl Fn(&crate::engine::Transferencia) -> bool,
    ) {
        for _ in 0..400 {
            if d.transferencias().iter().any(|t| t.infohash == id && ya(t)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!(
            "no llega: {que}. {:?} {:?}",
            d.transferencias(),
            d.fallo(id)
        );
    }

    fn directas(estado: &Path, tor: &DeMentira) -> Directas {
        let d = Directas::nueva_para_pruebas(estado);
        d.con_tor(tor.tor.clone());
        d
    }

    /// El salto, los trozos y el nombre van por Tor, sin preguntar ninguno: el encierro de las pruebas cortaría la pregunta.
    #[tokio::test(flavor = "multi_thread")]
    async fn una_descarga_del_navegador_va_entera_por_tor() {
        let (estado, destino) = (dir_temporal("tor-entera"), dir_temporal("tor-entera-d"));
        let suyo = datos(9 * 1024 * 1024);
        let (puerto, vistas) = servidor(suyo.clone(), false).await;
        let tor = de_mentira(puerto);
        let d = directas(&estado, &tor);
        // Una VPN elegida que no existe es cosa de las demás: por ella no saldría nada.
        d.con_interfaz(Some("utun-que-no-existe".to_owned()));
        let id = d
            .por_tor(true)
            .agregar("http://faro.onion/salta", Some("faro.bin"), destino.clone())
            .expect("alta");
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(destino.join("faro.bin")).expect("está"), suyo);
        let pedidos = tor.pedidos();
        assert!(pedidos.contains(&"navegador-tor faro.onion:80".to_owned()));
        assert!(pedidos.contains(&"navegador-tor otro.onion:80".to_owned()));
        let vistas = vistas.lock().expect("cerrojo").clone();
        let trozos = vistas
            .iter()
            .filter(|p| p.to_ascii_lowercase().contains("range:"));
        assert!(trozos.count() <= PARTES + 1, "pocas a la vez");
        for v in &vistas {
            let v = v.to_ascii_lowercase();
            assert!(
                v.contains("safari") && !v.contains("undaload"),
                "se presenta como el navegador: {v}"
            );
            assert!(
                !v.contains("proxy-authorization"),
                "la clave del paso no sale: {v}"
            );
        }
        // La otra no la heredan: quien reparte se ha despertado con un asa que sí era de Tor.
        assert!(!d.nacio_por_tor("otra") && d.nacio_por_tor(&id));
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// Apagada la búsqueda privada, la que nació por Tor espera y lo dice, también al volver a abrir la app. Al encenderla
    /// sigue sola por donde iba.
    #[tokio::test(flavor = "multi_thread")]
    async fn sin_tor_espera_y_lo_recuerda_otro_dia() {
        let (estado, destino) = (dir_temporal("tor-espera"), dir_temporal("tor-espera-d"));
        let suyo = datos(3 * 1024 * 1024);
        let (puerto, _) = servidor(suyo.clone(), true).await;
        let tor = de_mentira(puerto);
        let d = directas(&estado, &tor);
        let id = d
            .por_tor(true)
            .agregar(
                "http://faro.onion/faro.bin",
                Some("faro.bin"),
                destino.clone(),
            )
            .expect("alta");
        hasta(&d, &id, "empieza", |t| {
            t.tamano.is_some() && t.progreso > 5.0
        })
        .await;
        tor.estado.send_replace(EstadoTor::Apagada);
        d.tor_va(tor.tor.ahora(), false);
        hasta(&d, &id, "se para", |t| t.estado == EstadoDescarga::Error).await;
        let dice = d.fallo(&id).expect("lo dice");
        assert!(
            dice.contains("va por Tor, y la búsqueda privada está apagada"),
            "{dice}"
        );
        assert!(crate::salud::espera_a_la_red(&dice), "sigue sola: {dice}");
        d.cerrar().await;
        drop(d);
        let pedidos = tor.pedidos().len();
        let d = directas(&estado, &tor);
        assert!(d.nacio_por_tor(&id), "lo lleva apuntado");
        assert_eq!(d.las_que_van_por_tor(), std::slice::from_ref(&id));
        d.retomar(&id).expect("se retoma a mano");
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(tor.pedidos().len(), pedidos, "ni a mano sale nada");
        tor.estado.send_replace(EstadoTor::Lista);
        d.tor_va(tor.tor.ahora(), false);
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(destino.join("faro.bin")).expect("está"), suyo);
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// Mientras se avisa no sale nada por ningún sitio, y una «.onion» no sale nunca por la normal.
    #[tokio::test]
    async fn mientras_se_avisa_no_se_abre_ninguna_conexion() {
        let (puerto, _) = servidor(datos(10), false).await;
        let t = de_mentira(puerto);
        for via in [Via::Avisando, Via::Esperando] {
            t.via.send_replace(via);
            assert!(matches!(t.tor.ahora(), Ahora::No(_)));
            assert!(t.tor.abrir("faro.example", 443).await.is_err());
        }
        t.via.send_replace(Via::Normal);
        assert_eq!(t.tor.ahora(), Ahora::Normal);
        let onion = t.tor.abrir("faro.onion", 80).await;
        assert_eq!(onion.err().map(|e| e.kind()), Some(io::ErrorKind::NotFound));
        // Va por la conexión de la persona, que en la prueba está cerrada.
        assert!(t.tor.abrir("faro.example", 443).await.is_err());
        assert!(t.pedidos().is_empty(), "por Tor tampoco: {:?}", t.pedidos());
        // Con su etiqueta y solo por Tor, aunque los demás ya sigan por la normal.
        assert!(
            t.tor
                .abrir_como("ed2k-uno", "faro.onion", 80)
                .await
                .is_err()
        );
        assert!(t.pedidos().is_empty());
        t.via.send_replace(Via::Tor);
        assert!(
            t.tor
                .abrir_como("ed2k-uno", "faro.onion", 4661)
                .await
                .is_ok()
        );
        assert_eq!(t.pedidos(), ["ed2k-uno faro.onion:4661"]);
        // Apagada, lo que se decidiera antes no vale.
        t.estado.send_replace(EstadoTor::Apagada);
        assert!(matches!(t.tor.ahora(), Ahora::No(_)));
    }

    /// Por el paso solo va lo cifrado, y a la red de casa no se llega.
    #[tokio::test]
    async fn el_paso_no_deja_pasar_lo_que_no_cifra_ni_lo_de_casa() {
        let (puerto, _) = servidor(datos(10), false).await;
        let t = de_mentira(puerto);
        let paso = Arc::new(crate::tunel::Paso::nuevo(true));
        let tunel = crate::tunel::abrir_por_tor(t.tor.clone(), paso)
            .await
            .expect("abre");
        let pide = async |peticion: &str, luego: &str| {
            let mut c = TcpStream::connect(tunel.donde()).await.expect("conecta");
            c.write_all(tunel.con_clave(peticion).as_bytes())
                .await
                .expect("pide");
            let _ = c.write_all(luego.as_bytes()).await;
            let mut leido = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut leido)).await;
            String::from_utf8_lossy(&leido).into_owned()
        };
        for no in [
            "CONNECT 192.168.1.1:443 HTTP/1.1\r\n\r\n",
            "CONNECT localhost:443 HTTP/1.1\r\n\r\n",
            "GET http://faro.example/a HTTP/1.1\r\nHost: faro.example\r\n\r\n",
        ] {
            assert!(pide(no, "").await.starts_with("HTTP/1.1 403"), "{no}");
        }
        assert!(t.pedidos().is_empty());
        let claro = pide(
            "CONNECT faro.example:443 HTTP/1.1\r\n\r\n",
            "GET / HTTP/1.1\r\n\r\n",
        );
        let claro = claro.await;
        assert!(
            claro.starts_with("HTTP/1.1 200") && !claro.contains("octet-stream"),
            "{claro}"
        );
        let de_tor = pide(
            "GET http://faro.onion/a HTTP/1.1\r\nHost: faro.onion\r\n\r\n",
            "",
        );
        assert!(de_tor.await.contains("octet-stream"));
    }

    #[tokio::test]
    async fn sin_cifrar_no_se_baja_aunque_se_haya_aceptado() {
        let estado = dir_temporal("tor-claro");
        let t = de_mentira(1);
        let d = directas(&estado, &t).en_claro(true).por_tor(true);
        for url in ["http://faro.example/a.zip", "ftp://faro.example/a.zip"] {
            let no = d.agregar(url, None, estado.clone()).expect_err(url);
            assert!(no.to_string().contains("por Tor lo leería"), "{no}");
            assert!(d.mirar_archivo(url).await.is_err());
        }
        assert!(t.pedidos().is_empty());
        let _ = std::fs::remove_dir_all(estado);
    }

    /// Con el asa de siempre todo queda como estaba: ni se abre el paso ni se le pregunta a nadie por Tor.
    #[tokio::test(flavor = "multi_thread")]
    async fn sin_la_busqueda_privada_no_se_toca_nada_de_tor() {
        let (estado, destino) = (dir_temporal("sin-tor"), dir_temporal("sin-tor-d"));
        let (puerto, vistas) = servidor(datos(200_000), false).await;
        let t = de_mentira(puerto);
        t.estado.send_replace(EstadoTor::Apagada);
        let d = directas(&estado, &t);
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{puerto}/faro.bin"),
                None,
                destino.clone(),
            )
            .expect("alta");
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert!(t.pedidos().is_empty() && !d.paso_de_tor_abierto());
        assert!(d.las_que_van_por_tor().is_empty());
        let guardado = std::fs::read_to_string(estado.join("directas.json")).expect("lista");
        assert!(!guardado.contains("por_tor"), "{guardado}");
        assert!(
            vistas.lock().expect("cerrojo")[0]
                .to_ascii_lowercase()
                .contains("undaload")
        );
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// Con la búsqueda privada puesta, lo que se pide con el asa de siempre también nace por Tor: nadie tiene que acordarse.
    /// Lo de casa no, y lo que la persona manda por su conexión tampoco.
    #[tokio::test(flavor = "multi_thread")]
    async fn en_privado_todo_lo_que_se_pide_nace_por_tor() {
        use crate::manager::EngineManager;
        let (estado, destino) = (dir_temporal("privado"), dir_temporal("privado-d"));
        let suyo = datos(300_000);
        let (puerto, _) = servidor(suyo.clone(), false).await;
        let t = de_mentira(puerto);
        let motores = EngineManager::nueva(crate::store::Store::en_memoria().expect("base"))
            .con_ejecutor(tokio::runtime::Handle::current())
            .con_directas(&estado);
        motores.con_tor(t.tor.clone());
        let pide = |m: &EngineManager, n: &str| {
            m.agregar_directa(
                &format!("http://faro.onion/{n}"),
                Some(n),
                Some(destino.clone()),
            )
        };
        assert!(!motores.va_por_tor() && pide(&motores, "antes.bin").is_err());
        assert!(t.pedidos().is_empty());
        motores.cierre().cerrar(true);
        let id = pide(&motores, "faro.bin").expect("alta");
        assert!(motores.nacio_por_tor(&id));
        let d = motores.directas_instancia().expect("directas");
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(destino.join("faro.bin")).expect("está"), suyo);
        assert!(
            t.pedidos()
                .contains(&"navegador-tor faro.onion:80".to_owned())
        );
        // La persona lo quiere por su conexión: con esa asa no se va por Tor.
        assert!(!motores.por_la_normal(true).va_por_tor());
        // Apagada, lo nuevo va como siempre y lo que nació por Tor sigue siéndolo.
        motores.cierre().cerrar(false);
        assert!(!motores.va_por_tor() && motores.nacio_por_tor(&id));
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// A una que nació por la conexión de siempre se le pega otro enlace en privado: se comprueba y sigue por Tor.
    #[tokio::test(flavor = "multi_thread")]
    async fn el_enlace_que_se_pega_en_privado_va_por_tor() {
        let (estado, destino) = (dir_temporal("otro"), dir_temporal("otro-d"));
        let suyo = datos(300_000);
        let (puerto, _) = servidor(suyo.clone(), false).await;
        let t = de_mentira(puerto);
        let d = directas(&estado, &t);
        let vieja = format!("http://127.0.0.1:{puerto}/faro.bin");
        let id = d
            .que_no_empiece(true)
            .agregar(&vieja, None, destino.clone())
            .expect("alta");
        assert!(!d.nacio_por_tor(&id) && t.pedidos().is_empty());
        let fin = d
            .por_tor(true)
            .cambiar_enlace(&id, "http://faro.onion/faro.bin")
            .await;
        assert_eq!(fin.expect("contesta"), crate::directa::Relevo::Sigue);
        assert!(d.nacio_por_tor(&id));
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert!(!t.pedidos().is_empty());
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// A lo que está en casa no se llega por Tor: va directo aunque esté puesta.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lo_de_casa_se_va_directo() {
        let (estado, destino) = (dir_temporal("casa-tor"), dir_temporal("casa-tor-d"));
        let (puerto, _) = servidor(datos(100_000), false).await;
        let t = de_mentira(puerto);
        let d = directas(&estado, &t);
        let url = format!("http://127.0.0.1:{puerto}/faro.bin");
        assert!(d.por_tor(true).mirar_archivo(&url).await.is_ok());
        let id = d.por_tor(true).agregar(&url, None, destino.clone());
        let id = id.expect("alta");
        hasta(&d, &id, "acaba", |t| t.estado == EstadoDescarga::Completada).await;
        assert!(!d.nacio_por_tor(&id) && t.pedidos().is_empty());
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    /// «Descargarla por mi conexión»: deja Tor en el acto y sigue. Con Tor sin poder, ya no lo espera.
    #[tokio::test(flavor = "multi_thread")]
    async fn se_puede_pasar_a_la_conexion_de_la_persona() {
        let (estado, destino) = (dir_temporal("pasa"), dir_temporal("pasa-d"));
        let (puerto, _) = servidor(datos(6 * 1024 * 1024), true).await;
        let t = de_mentira(puerto);
        let d = directas(&estado, &t);
        let id = d
            .por_tor(true)
            .agregar("http://faro.onion/faro.bin", None, destino.clone())
            .expect("alta");
        hasta(&d, &id, "empieza", |t| t.progreso > 0.0).await;
        d.pasar_a_la_normal(&id).expect("se guarda");
        assert!(!d.nacio_por_tor(&id) && d.las_que_van_por_tor().is_empty());
        let antes = t.pedidos().len();
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(t.pedidos().len(), antes, "por Tor no pide nada más");
        let guardado = std::fs::read_to_string(estado.join("directas.json")).expect("lista");
        assert!(
            !guardado.contains("\"por_tor\""),
            "y lo recuerda: {guardado}"
        );
        for c in [estado, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }
}

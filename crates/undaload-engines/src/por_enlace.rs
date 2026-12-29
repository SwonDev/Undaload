//! Mandar algo a quien no tiene Undaload, con un enlace que se abre en su navegador. Lo que se dicen y cómo se
//! encuentran está en `undaload-enlace`; aquí, qué sale de este Mac y por dónde.
//!
//! Sale lo mismo que al compartir una carpeta: con el mismo filtro, sin el lugar de las fotos y sin nada que nombre a la
//! persona. Un archivo va con su nombre; varios o una carpeta, en un ZIP que se hace al vuelo, sin dejar copia.
//!
//! Va por la VPN elegida, y si se elige otra se corta. Con un proxy no se puede: por él no pasa una conexión directa.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::ClientConfig;
use tokio_rustls::rustls::pki_types::ServerName;
use undaload_compartir::catalogo::{self, Catalogo, Memoria, Opciones, Pieza};
use undaload_compartir::filtro::Persona;
use undaload_compartir::lector::Lector;
pub use undaload_compartir::paquete;
use undaload_compartir::paquete::Paquete;
use undaload_compartir::raiz::Raiz;
use undaload_enlace::{Camino, Cosa, Hilo};
pub use undaload_enlace::{Enlace, Marcha};
use undaload_idioma::{t, tf};

use crate::salida::Salida;

/// La página que abre el otro. No sabe nada: lo que hace falta va detrás de la almohadilla.
pub const PAGINA: &str = "https://swondev.github.io/Undaload/enviar/";
/// Por dónde se encuentran si la lista firmada no dice otros. Ven dos direcciones y la hora; nunca qué se manda.
/// Cada uno es de alguien distinto, y se ha visto que pasan un mensaje sin guardarlo ni pedir cuenta (29-12-2026).
pub const REPETIDORES: [&str; 4] = [
    "nos.lol",
    "relay.primal.net",
    "relay.nostr.net",
    "nostr.data.haus",
];
const STUN: &str = "stun.cloudflare.com";
const PLAZO: Duration = Duration::from_secs(5);
/// Lo más que se junta en un ZIP.
const MAX_ARCHIVOS: usize = 20_000;

/// Un archivo de los que salen.
struct Suelto {
    lector: Arc<Lector>,
    pieza: Arc<Pieza>,
}

/// Lo que se manda.
struct LoQueSale {
    nombre: String,
    sueltos: Vec<Suelto>,
    /// Nada, si es un solo archivo.
    paquete: Option<Paquete>,
    /// La suma de cada uno, que va dentro del ZIP. Se saca al pasar por ella.
    sumas: Mutex<Vec<Option<u32>>>,
}

impl LoQueSale {
    fn leer_uno(&self, i: usize, desde: u64, largo: usize) -> io::Result<Vec<u8>> {
        let s = self.sueltos.get(i).ok_or(io::ErrorKind::NotFound)?;
        s.lector.leer(&s.pieza, desde, largo)
    }

    fn suma(&self, i: usize) -> io::Result<u32> {
        const TROZO: u64 = 1 << 20;
        let sabida = |s: &Self| {
            let sumas = s.sumas.lock().unwrap_or_else(PoisonError::into_inner);
            sumas.get(i).copied().flatten()
        };
        if let Some(suma) = sabida(self) {
            return Ok(suma);
        }
        let mide = self.sueltos.get(i).map_or(0, |s| s.pieza.huella.tamano);
        let (mut suma, mut va) = (crc32fast::Hasher::new(), 0);
        while va < mide {
            let largo = usize::try_from((mide - va).min(TROZO)).unwrap_or(0);
            suma.update(&self.leer_uno(i, va, largo)?);
            va += largo as u64;
        }
        let suma = suma.finalize();
        let mut sumas = self.sumas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(suya) = sumas.get_mut(i) {
            *suya = Some(suma);
        }
        Ok(suma)
    }

    /// Lo que hay en ese punto del ZIP, hasta donde llegue el trozo que le toca.
    fn del_paquete(&self, p: &Paquete, en: u64, largo: usize) -> io::Result<Vec<u8>> {
        let desde = |trozo: Vec<u8>, empieza: u64| -> Vec<u8> {
            let salta = usize::try_from(en - empieza).unwrap_or(usize::MAX);
            trozo.into_iter().skip(salta).take(largo).collect()
        };
        if en >= p.indice {
            let sumas: Vec<u32> = (0..p.entradas.len())
                .map(|i| self.suma(i))
                .collect::<io::Result<_>>()?;
            return Ok(desde(p.final_con(|i| sumas[i]), p.indice));
        }
        let i = p.entradas.partition_point(|e| e.fin() <= en);
        let e = p.entradas.get(i).ok_or(io::ErrorKind::UnexpectedEof)?;
        if en < e.datos() {
            Ok(desde(e.cabecera(), e.desde))
        } else if en < e.detras() {
            let cabe = usize::try_from(e.detras() - en).unwrap_or(usize::MAX);
            self.leer_uno(i, en - e.datos(), largo.min(cabe))
        } else {
            Ok(desde(e.remate(self.suma(i)?), e.detras()))
        }
    }
}

impl Cosa for LoQueSale {
    fn nombre(&self) -> String {
        self.nombre.clone()
    }

    fn tamano(&self) -> u64 {
        match &self.paquete {
            Some(p) => p.mide,
            None => self.sueltos.first().map_or(0, |s| s.pieza.huella.tamano),
        }
    }

    fn leer(&self, desde: u64, largo: usize) -> io::Result<Vec<u8>> {
        let Some(p) = &self.paquete else {
            return self.leer_uno(0, desde, largo);
        };
        let mut todo = Vec::with_capacity(largo);
        while todo.len() < largo {
            let trozo = self.del_paquete(p, desde + todo.len() as u64, largo - todo.len())?;
            if trozo.is_empty() {
                break;
            }
            todo.extend(trozo);
        }
        Ok(todo)
    }
}

/// Mira lo elegido y lo deja listo para salir. Bloquea.
fn preparar(rutas: &[PathBuf], persona: &Persona) -> Result<LoQueSale, String> {
    let opciones = Opciones {
        sin_lugar: true,
        persona: persona.clone(),
    };
    let (mut sueltos, mut nombres) = (Vec::new(), Vec::new());
    let mut no_sale = None;
    for ruta in rutas {
        let nada = || t!("Eso ya no está o no se puede leer").to_owned();
        let es_carpeta = ruta.is_dir();
        let (padre, nombre) = ruta.parent().zip(ruta.file_name()).ok_or_else(nada)?;
        let nombre = nombre.to_str().ok_or_else(nada)?;
        let raiz = Raiz::nueva(if es_carpeta { ruta } else { padre }).map_err(|_| nada())?;
        let mut memoria = Memoria::default();
        let mirada = if es_carpeta {
            catalogo::mirar(&raiz, &mut memoria, &|| true)
        } else {
            catalogo::mirar_uno(&raiz, nombre, &mut memoria)
        };
        let mirada = mirada.map_err(|_| nada())?;
        if mirada.salen.is_empty() {
            let por = mirada.apartados.por_motivo().next();
            no_sale = por.map(|(m, ..)| m.frase());
        }
        let mut catalogo = Catalogo::nuevo(rand_sal());
        catalogo.poner(&mirada, &opciones, None);
        let lector = Arc::new(Lector::nuevo(raiz));
        let dentro = persona
            .sin_ella(nombre)
            .unwrap_or_else(|| nombre.to_owned());
        for pieza in catalogo.piezas().values() {
            nombres.push(if es_carpeta {
                format!("{dentro}/{}", pieza.fuera)
            } else {
                pieza.fuera.clone()
            });
            sueltos.push(Suelto {
                lector: lector.clone(),
                pieza: pieza.clone(),
            });
        }
    }
    match sueltos.len() {
        0 => {
            return Err(no_sale.map_or_else(
                || t!("No hay ningún archivo que mandar").to_owned(),
                |m| tf!("Eso no sale nunca: {m}"),
            ));
        }
        n if n > MAX_ARCHIVOS => {
            return Err(t!("Son más de 20 000 archivos: comprímelos antes").to_owned());
        }
        _ => {}
    }
    let uno = rutas.len() == 1 && !rutas[0].is_dir();
    if uno {
        return Ok(LoQueSale {
            nombre: nombres.swap_remove(0),
            sueltos,
            paquete: None,
            sumas: Mutex::default(),
        });
    }
    sin_repetir(&mut nombres);
    let nombre = match rutas {
        [una] => una.file_name().and_then(|n| n.to_str()),
        _ => None,
    };
    let nombre = nombre.map(|n| persona.sin_ella(n).unwrap_or_else(|| n.to_owned()));
    let miden = sueltos.iter().map(|s| s.pieza.huella.tamano);
    Ok(LoQueSale {
        nombre: format!("{}.zip", nombre.as_deref().unwrap_or(t!("Archivos"))),
        paquete: Some(Paquete::nuevo(nombres.into_iter().zip(miden))),
        sumas: Mutex::new(vec![None; sueltos.len()]),
        sueltos,
    })
}

/// Dos elegidos de sitios distintos pueden llamarse igual, y en un ZIP uno taparía al otro.
fn sin_repetir(nombres: &mut [String]) {
    let mut vistos = std::collections::HashSet::new();
    for nombre in nombres {
        let mut n = 2;
        let suyo = nombre.clone();
        while !vistos.insert(nombre.to_lowercase()) {
            let ruta = Path::new(&suyo);
            let base = ruta.with_extension("");
            let extension = ruta
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()));
            *nombre = format!("{} ({n}){}", base.display(), extension.unwrap_or_default());
            n += 1;
        }
    }
}

/// Lo que hace distintos los sellos de cada envío: aquí no se guarda ninguno.
fn rand_sal() -> [u8; 16] {
    use sha2::{Digest as _, Sha256};
    let hoy = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let suma = Sha256::digest(hoy.unwrap_or_default().as_nanos().to_le_bytes());
    let mut sal = [0; 16];
    sal.copy_from_slice(&suma[..16]);
    sal
}

/// Por donde sale la app.
struct PorLaSalida(Salida);

impl Camino for PorLaSalida {
    fn cifrada<'a>(
        &'a self,
        servidor: &'a str,
    ) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn Hilo>>> + Send + 'a>> {
        Box::pin(async move {
            let (nombre, puerto) = match servidor.rsplit_once(':') {
                Some((n, p)) => (n, p.parse().map_err(io::Error::other)?),
                None => (servidor, 443),
            };
            let tcp = self.0.conectar(nombre, puerto).await?;
            let _ = tcp.set_nodelay(true);
            let suyo = ServerName::try_from(nombre.to_owned()).map_err(io::Error::other)?;
            let tls = TlsConnector::from(Arc::new(de_fiar()?));
            Ok(Box::new(tls.connect(suyo, tcp).await?) as Box<dyn Hilo>)
        })
    }

    fn enchufes(&self) -> Pin<Box<dyn Future<Output = io::Result<Vec<UdpSocket>>> + Send + '_>> {
        Box::pin(async { self.0.enchufes() })
    }

    fn stun(&self) -> Pin<Box<dyn Future<Output = Vec<SocketAddr>> + Send + '_>> {
        Box::pin(async {
            if crate::rqbit::solo_en_este_mac() {
                return Vec::new();
            }
            let ips = tokio::time::timeout(PLAZO, self.0.direcciones(STUN)).await;
            let ips: Vec<IpAddr> = ips.ok().and_then(Result::ok).unwrap_or_default();
            ips.into_iter()
                .map(|ip| SocketAddr::new(ip, 3478))
                .collect()
        })
    }
}

/// Lo que da por bueno macOS, como en un navegador.
fn de_fiar() -> io::Result<ClientConfig> {
    use rustls_platform_verifier::BuilderVerifierExt as _;
    let con = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(con)
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_platform_verifier()
        .map_err(io::Error::other)?;
    Ok(config.with_no_client_auth())
}

/// Un enlace vivo y qué lleva.
#[derive(Debug)]
pub struct Dado {
    pub enlace: Enlace,
    pub nombre: String,
    pub bytes: u64,
}

/// Prepara un enlace para lo elegido. `repetidores`, los de la lista firmada; sin ninguno, los que lleva la app.
///
/// # Errors
/// Por qué no se puede, dicho para la persona. Entonces no ha salido nada.
pub async fn dar(
    rutas: Vec<PathBuf>,
    persona: Persona,
    salida: &Salida,
    repetidores: Vec<String>,
) -> Result<Dado, String> {
    if salida.va_por_proxy() {
        return Err(
            t!("Con un proxy no se puede: la conexión con el otro navegador es directa").to_owned(),
        );
    }
    let cambio = salida.cambio();
    let cosa = tokio::task::spawn_blocking(move || preparar(&rutas, &persona)).await;
    let cosa = Arc::new(cosa.map_err(|e| crate::fallos::causa(&e))??);
    let (nombre, bytes) = (cosa.nombre(), cosa.tamano());
    let repetidores = if repetidores.is_empty() {
        REPETIDORES.map(str::to_owned).to_vec()
    } else {
        repetidores
    };
    let camino = Arc::new(PorLaSalida(salida.clone()));
    let enlace = undaload_enlace::crear(cosa, camino, &repetidores, PAGINA).await;
    let enlace = enlace.map_err(|e| {
        match e {
            undaload_enlace::Fallo::SinRepetidores => {
                t!("No contesta ninguno de los servidores que ponen en contacto a este Mac con el otro navegador. Prueba en un rato")
            }
            undaload_enlace::Fallo::NoSeLee => t!("Eso ya no está o no se puede leer"),
        }
        .to_owned()
    })?;
    // Con otra red elegida, lo que quede abierto iría por la de antes.
    let quitar = enlace.para_quitar();
    let acaba = enlace.marcha.clone();
    tokio::spawn(async move {
        let mut acaba = acaba;
        tokio::select! {
            () = cambio.llega() => quitar.cancel(),
            _ = acaba.wait_for(Marcha::acabada) => {}
        }
    });
    Ok(Dado {
        enlace,
        nombre,
        bytes,
    })
}

#[cfg(test)]
mod pruebas {
    use std::io::Read as _;

    use super::*;

    struct Taller(PathBuf);

    impl Taller {
        fn nuevo(nombre: &str) -> Self {
            let raiz = std::env::temp_dir().join(format!("enlace-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&raiz);
            std::fs::create_dir_all(&raiz).unwrap();
            Self(raiz.canonicalize().unwrap())
        }

        fn poner(&self, dentro: &str, que: &[u8]) -> PathBuf {
            let ruta = self.0.join(dentro);
            std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
            std::fs::write(&ruta, que).unwrap();
            ruta
        }
    }

    impl Drop for Taller {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Lo lee como lo pide el otro lado: a trozos, y empezando por donde le parezca.
    fn entero(c: &LoQueSale, desde: u64, trozo: usize) -> Vec<u8> {
        let (mut todo, total) = (Vec::new(), c.tamano());
        while desde + (todo.len() as u64) < total {
            let va = desde + todo.len() as u64;
            let largo = trozo.min(usize::try_from(total - va).unwrap());
            let leido = c.leer(va, largo).unwrap();
            assert_eq!(leido.len(), largo, "en {va}");
            todo.extend(leido);
        }
        todo
    }

    #[test]
    fn un_archivo_sale_con_su_nombre_y_tal_cual() {
        let t = Taller::nuevo("uno");
        let ruta = t.poner("Informe año.pdf", b"%PDF-1.4 contenido");
        let c = preparar(&[ruta], &Persona::default()).unwrap();
        assert_eq!((c.nombre().as_str(), c.tamano()), ("Informe año.pdf", 18));
        assert_eq!(entero(&c, 0, 5), b"%PDF-1.4 contenido");
    }

    #[test]
    fn varios_van_en_un_zip_que_se_puede_seguir_desde_cualquier_punto() {
        let t = Taller::nuevo("varios");
        let grande: Vec<u8> = (0..300_000_u32).map(|n| (n % 251) as u8).collect();
        let rutas = [
            t.poner("a/nota.txt", b"una"),
            t.poner("b/nota.txt", b"otra"),
            t.poner("Fotos/verano/playa.bin", &grande),
        ];
        let elegidas = [rutas[0].clone(), rutas[1].clone(), t.0.join("Fotos")];
        let c = preparar(&elegidas, &Persona::default()).unwrap();
        let zip = entero(&c, 0, 70_001);
        assert_eq!(zip.len() as u64, c.tamano());
        for desde in [1, 33, 40_000, zip.len() - 5] {
            assert_eq!(
                entero(&c, desde as u64, 4_096),
                zip[desde..],
                "desde {desde}"
            );
        }
        let mut leido = zip::ZipArchive::new(io::Cursor::new(zip)).unwrap();
        let mut nombres: Vec<_> = leido
            .file_names()
            .map(|n| n.unwrap().into_owned())
            .collect();
        nombres.sort();
        assert_eq!(
            nombres,
            ["Fotos/verano/playa.bin", "nota (2).txt", "nota.txt"]
        );
        let mut dentro = Vec::new();
        let mut playa = leido.by_name("Fotos/verano/playa.bin").unwrap();
        playa.read_to_end(&mut dentro).unwrap();
        assert_eq!(dentro, grande);
    }

    #[test]
    fn si_cambia_despues_de_elegirlo_no_sale() {
        let t = Taller::nuevo("cambia");
        let ruta = t.poner("carta.txt", b"la de antes");
        let c = preparar(std::slice::from_ref(&ruta), &Persona::default()).unwrap();
        std::fs::write(&ruta, b"otra cosa!!").unwrap();
        assert!(c.leer(0, 11).is_err());
        std::fs::remove_file(&ruta).unwrap();
        assert!(preparar(&[ruta], &Persona::default()).is_err());
    }

    #[test]
    fn lo_que_no_sale_nunca_tampoco_sale_por_aqui() {
        let t = Taller::nuevo("no-sale");
        let llave = t.poner("id_ed25519", b"-----BEGIN OPENSSH PRIVATE KEY-----");
        assert!(preparar(&[llave], &Persona::default()).is_err());
    }
}

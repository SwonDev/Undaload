//! Bajar un archivo de un servidor FTP: lo justo para que el enlace funcione al pegarlo. No cifra nada, así que
//! solo entra con el mismo permiso que las webs sin cifrar. Con `ftps://` va cifrado todo o no va (RFC 4217): ni la clave ni
//! un archivo salen antes de que lo esté.
//!
//! De la dirección que dé el servidor para los datos solo se usa el puerto: la conexión va siempre al equipo
//! que se ha comprobado, y por la misma red que lo demás.

use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::task::{Context, Poll};

use reqwest::Url;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, BufReader, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;

use super::acceso::puerto_de;
use super::relevo::NO_SIGUE;
use super::ritmo::Ritmo;
use super::*;
use crate::servidores::certificado::{self, NoVale, Pega};

/// Lo que se le deja escribir en una respuesta: más no es de un servidor que se porte bien.
const MAX_RENGLON: u64 = 4 * 1024;
const MAX_RENGLONES: usize = 200;
const TROZO: usize = 64 * 1024;

/// Más no es una carpeta en la que buscar.
const MAX_LISTA: u64 = 8 * 1024 * 1024;
pub(super) const MAX_COSAS: usize = 20_000;
const NO_CIFRA_LO_QUE_MANDA: &str =
    "ese servidor no cifra lo que manda, y con ftps:// tiene que hacerlo";
const PIDE_USUARIO: &str = "Ese servidor pide usuario y contraseña. Van en el enlace: ftp://usuario:contraseña@servidor/archivo";

/// Algo de una carpeta de un servidor FTP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnFtp {
    pub nombre: String,
    pub carpeta: bool,
    pub tamano: Option<u64>,
}

/// Por qué no se ha podido ver una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinLista {
    PideUsuario,
    Otro(String),
}

pub(super) fn sin_lista(e: ErrorIntento) -> SinLista {
    match e {
        ErrorIntento::NoRecuperable(m) if m == PIDE_USUARIO || m == sftp::PIDE_USUARIO => {
            SinLista::PideUsuario
        }
        otro => SinLista::Otro(otro.into_motivo()),
    }
}

/// Dónde se guarda lo que se baja de un servidor de archivos, y desde qué byte.
pub(super) struct Sitio {
    pub(super) ruta_final: PathBuf,
    pub(super) ruta_parcial: PathBuf,
    pub(super) desde: u64,
    pub(super) total: Option<u64>,
    fecha: Option<String>,
}

/// Un nombre que pueda ir en una dirección y no lleve a otra carpeta.
pub(super) fn nombre_sano(nombre: &str) -> Option<String> {
    let malo = nombre.is_empty()
        || matches!(nombre, "." | "..")
        || nombre.contains('/')
        || nombre.chars().any(char::is_control);
    (!malo).then(|| nombre.to_owned())
}

/// «type=file;size=1234;modify=20240102030405; faros.epub» (RFC 3659).
fn de_mlsd(renglon: &str) -> Option<EnFtp> {
    let (datos, nombre) = renglon.split_once(' ')?;
    let dato = |cual: &str| {
        datos.split(';').find_map(|d| {
            let (clave, valor) = d.split_once('=')?;
            clave.eq_ignore_ascii_case(cual).then_some(valor)
        })
    };
    let tipo = dato("type")?.to_ascii_lowercase();
    // «cdir» y «pdir» son ella misma y la de arriba.
    matches!(&*tipo, "file" | "dir").then_some(())?;
    Some(EnFtp {
        nombre: nombre_sano(nombre)?,
        carpeta: tipo == "dir",
        tamano: dato("size").and_then(|t| t.parse().ok()),
    })
}

/// La de `ls -l`, que es la de casi todos, o la de Windows.
fn de_list(renglon: &str) -> Option<EnFtp> {
    /// Lo que va detrás de saltarse esas palabras.
    fn detras(texto: &str, palabras: usize) -> Option<&str> {
        let mut resto = texto.trim_start();
        for _ in 0..palabras {
            resto = resto[resto.find(char::is_whitespace)?..].trim_start();
        }
        Some(resto)
    }
    let palabras: Vec<&str> = renglon.split_whitespace().collect();
    let primera = palabras.first()?;
    if primera.starts_with(|c: char| c.is_ascii_digit()) {
        // «01-02-24  10:00AM  <DIR>  Música».
        let carpeta = *palabras.get(2)? == "<DIR>";
        return Some(EnFtp {
            nombre: nombre_sano(detras(renglon, 3)?)?,
            carpeta,
            tamano: palabras.get(2).and_then(|t| t.parse().ok()),
        });
    }
    // Un enlace puede llevar a cualquier parte: no se sigue.
    let carpeta = match primera.as_bytes().first()? {
        b'd' => true,
        b'-' => false,
        _ => return None,
    };
    Some(EnFtp {
        nombre: nombre_sano(detras(renglon, 8)?)?,
        carpeta,
        tamano: palabras
            .get(4)
            .and_then(|t| t.parse().ok())
            .filter(|_| !carpeta),
    })
}

/// ¿Es de un servidor FTP?
pub(super) fn es_ftp(url: &str) -> bool {
    ["ftp://", "ftps://"].iter().any(|p| {
        url.get(..p.len())
            .is_some_and(|u| u.eq_ignore_ascii_case(p))
    })
}

/// Con quién se ha hablado ya por `ftps://` en la red de la persona.
pub(super) const CONOCIDOS: &str = "ftps-conocidos";
/// El puerto en el que se cifra desde el primer momento, sin pedirlo.
const CIFRA_DE_ENTRADA: u16 = 990;

/// Lo que se saca de la dirección.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Destino {
    pub(super) servidor: String,
    pub(super) puerto: u16,
    pub(super) usuario: String,
    pub(super) clave: String,
    pub(super) ruta: String,
    /// Va por `ftps://`.
    cifra: bool,
    /// No se ha dicho con qué usuario.
    pub(super) de_cualquiera: bool,
}

impl Destino {
    pub(super) fn leer(url: &str) -> std::result::Result<Self, String> {
        let suyo = Self::de(url)?;
        if suyo.ruta.ends_with('/') {
            return Err("Ese enlace es de una carpeta: hace falta el de un archivo".to_owned());
        }
        Ok(suyo)
    }

    pub(super) fn de(url: &str) -> std::result::Result<Self, String> {
        let u = Url::parse(url).map_err(|e| crate::fallos::causa(&e))?;
        let limpio = |texto: &str| {
            let texto = decodificar_porcentaje(texto);
            // Un salto de línea en el nombre sería otra orden para el servidor.
            if texto.chars().any(char::is_control) {
                Err("la dirección lleva caracteres que no valen".to_owned())
            } else {
                Ok(texto)
            }
        };
        let ruta = limpio(u.path())?;
        // «%2e%2e%2f» no se ve hasta aquí: el servidor lo leería como subir de carpeta.
        if ruta.split(['/', '\\']).any(|t| t == "..") {
            return Err("la dirección lleva caracteres que no valen".to_owned());
        }
        let (usuario, clave) = match u.username() {
            "" => ("anonymous".to_owned(), "undaload@".to_owned()),
            suyo => (limpio(suyo)?, limpio(u.password().unwrap_or_default())?),
        };
        Ok(Self {
            servidor: u
                .host_str()
                .ok_or("a la dirección le falta el servidor")?
                .to_owned(),
            puerto: puerto_de(&u).unwrap_or(21),
            cifra: u.scheme() == "ftps",
            de_cualquiera: u.username().is_empty(),
            usuario,
            clave,
            ruta,
        })
    }

    pub(super) fn nombre(&self) -> Option<String> {
        self.ruta.rsplit('/').next().map(sanear_nombre)
    }
}

/// No va a querer aunque se espere. En la web un 502 es un servidor caído; en FTP, una orden que no admite, y con las
/// palabras de la web se tomaba por falta de conexión: por eso no dice «error 502».
fn no_quiere(codigo: u16) -> ErrorIntento {
    ErrorIntento::FalloEspejo(format!(
        "ese servidor no ha aceptado la descarga (ha contestado {codigo})"
    ))
}

pub(super) fn pasajero(motivo: impl Into<String>) -> ErrorIntento {
    ErrorIntento::Transitorio {
        motivo: motivo.into(),
        espera_sugerida: None,
    }
}

/// Abre una conexión con esa dirección, por esa red si se ha elegido una.
pub(super) async fn conectar(a: SocketAddr, por: Option<&str>) -> std::io::Result<TcpStream> {
    let abrir = undaload_sources::net::conectar_por(a, por);
    tokio::time::timeout(TIMEOUT_CONEXION, abrir).await?
}

/// Una conexión, vaya cifrada o no.
trait Hilo: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Hilo for T {}

/// Con qué se cifra lo de un servidor.
#[derive(Clone)]
struct Cifra {
    conector: TlsConnector,
    nombre: ServerName<'static>,
}

impl Cifra {
    async fn poner(&self, hilo: Box<dyn Hilo>) -> std::result::Result<Box<dyn Hilo>, ErrorIntento> {
        let saludo = self.conector.connect(self.nombre.clone(), hilo);
        let suyo = tokio::time::timeout(TIMEOUT_CONEXION, saludo)
            .await
            .map_err(|_| pasajero("el servidor no contesta"))?
            .map_err(|e| {
                let dicho = e.to_string().to_ascii_lowercase();
                match certificado_que_no_vale(&dicho) {
                    Some(motivo) => ErrorIntento::NoRecuperable(crate::salud::del_certificado_de(
                        motivo,
                        &self.nombre.to_str(),
                    )),
                    None => pasajero(format!("error de conexión: {}", crate::fallos::causa(&e))),
                }
            })?;
        Ok(Box::new(suyo))
    }
}

/// Muchos servidores cuelgan al acabar sin despedirse, y leído al pie de la letra sería un corte. Si está entero lo dice lo que
/// mide y lo que contesta por la otra conexión, que va igual de cifrada.
struct SinDespedida(Box<dyn Hilo>);

impl AsyncRead for SinDespedida {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        en: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match Pin::new(&mut self.0).poll_read(cx, en) {
            Poll::Ready(Err(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                Poll::Ready(Ok(()))
            }
            otro => otro,
        }
    }
}

/// Una sesión abierta.
struct Sesion {
    control: BufReader<Box<dyn Hilo>>,
    donde: SocketAddr,
    interfaz: Option<String>,
    cifra: Option<Cifra>,
}

impl Sesion {
    /// Lo que contesta: su código y su último renglón.
    async fn respuesta(&mut self) -> std::result::Result<(u16, String), ErrorIntento> {
        let mut codigo = None;
        for _ in 0..MAX_RENGLONES {
            let mut renglon = Vec::new();
            let mut corto = (&mut self.control).take(MAX_RENGLON);
            let leer = corto.read_until(b'\n', &mut renglon);
            tokio::time::timeout(TIMEOUT_LECTURA, leer)
                .await
                .map_err(|_| pasajero("el servidor no contesta"))?
                .map_err(|e| {
                    pasajero(format!("error de conexión: {}", crate::fallos::causa(&e)))
                })?;
            if !renglon.ends_with(b"\n") {
                return Err(pasajero("el servidor ha cortado la conexión"));
            }
            let texto = String::from_utf8_lossy(&renglon).trim_end().to_owned();
            let suyo = texto.get(..3).and_then(|c| c.parse::<u16>().ok());
            // «220-Hola» sigue hasta que llegue «220 ».
            let ultimo = suyo.is_some() && texto.as_bytes().get(3).is_none_or(|b| *b == b' ');
            codigo = codigo.or(suyo);
            if ultimo && suyo == codigo {
                return Ok((suyo.unwrap_or_default(), texto));
            }
        }
        Err(ErrorIntento::FalloEspejo(
            "el servidor no habla FTP".to_owned(),
        ))
    }

    async fn orden(&mut self, orden: &str) -> std::result::Result<(u16, String), ErrorIntento> {
        let hilo = self.control.get_mut();
        let escribir = async {
            hilo.write_all(format!("{orden}\r\n").as_bytes()).await?;
            // Cifrado, lo escrito puede quedarse esperando.
            hilo.flush().await
        };
        escribir
            .await
            .map_err(|e| pasajero(format!("error de conexión: {}", crate::fallos::causa(&e))))?;
        self.respuesta().await
    }

    async fn abrir(
        donde: SocketAddr,
        interfaz: Option<String>,
        d: &Destino,
        cifra: Option<Cifra>,
    ) -> std::result::Result<Self, ErrorIntento> {
        let control = conectar(donde, interfaz.as_deref())
            .await
            .map_err(|e| pasajero(format!("error de conexión: {}", crate::fallos::causa(&e))))?;
        let mut control: Box<dyn Hilo> = Box::new(control);
        if let Some(cifra) = cifra.as_ref().filter(|_| d.puerto == CIFRA_DE_ENTRADA) {
            control = cifra.poner(control).await?;
        }
        let mut s = Self {
            control: BufReader::new(control),
            donde,
            interfaz,
            cifra,
        };
        let (codigo, _) = s.respuesta().await?;
        if codigo >= 500 {
            return Err(no_quiere(codigo));
        }
        if codigo != 220 {
            return Err(pasajero(format!(
                "el servidor ha contestado con un error {codigo}"
            )));
        }
        if d.puerto != CIFRA_DE_ENTRADA {
            s = s.cifrar().await?;
        }
        let mut codigo = s.orden(&format!("USER {}", d.usuario)).await?.0;
        if codigo == 331 {
            codigo = s.orden(&format!("PASS {}", d.clave)).await?.0;
        }
        match codigo {
            200..300 => {}
            530 | 332 => {
                return Err(ErrorIntento::NoRecuperable(PIDE_USUARIO.to_owned()));
            }
            500.. => return Err(no_quiere(codigo)),
            _ => {
                return Err(pasajero(format!(
                    "el servidor ha contestado con un error {codigo}"
                )));
            }
        }
        if s.cifra.is_some() {
            // Lo que se baja, también cifrado.
            let vale = s.orden("PBSZ 0").await?.0 == 200 && s.orden("PROT P").await?.0 == 200;
            if !vale {
                return Err(ErrorIntento::FalloEspejo(NO_CIFRA_LO_QUE_MANDA.to_owned()));
            }
        }
        // En modo texto cambiaría los saltos de línea del archivo.
        s.orden("TYPE I").await?;
        Ok(s)
    }

    /// Pide cifrar lo que queda, antes de decir quién se es. Si no se puede, no se sigue.
    async fn cifrar(mut self) -> std::result::Result<Self, ErrorIntento> {
        let Some(cifra) = self.cifra.clone() else {
            return Ok(self);
        };
        let codigo = self.orden("AUTH TLS").await?.0;
        // Lo que haya llegado sin cifrar detrás del sí lo ha metido otro.
        if codigo != 234 || !self.control.buffer().is_empty() {
            return Err(ErrorIntento::FalloEspejo(NO_CIFRA_LO_QUE_MANDA.to_owned()));
        }
        let hilo = cifra.poner(self.control.into_inner()).await?;
        Ok(Self {
            control: BufReader::new(hilo),
            ..self
        })
    }

    /// Los datos que ya están en camino. El servidor no empieza a cifrarlos hasta que se le ha pedido algo.
    async fn llegan(
        &mut self,
        datos: TcpStream,
    ) -> std::result::Result<SinDespedida, ErrorIntento> {
        let datos: Box<dyn Hilo> = Box::new(datos);
        Ok(SinDespedida(match &self.cifra {
            Some(cifra) => cifra.poner(datos).await?,
            None => datos,
        }))
    }

    /// Lo que mide y cuándo cambió, si lo dice.
    async fn como_es(
        &mut self,
        d: &Destino,
    ) -> std::result::Result<(Option<u64>, Option<String>), ErrorIntento> {
        let dato =
            |(codigo, texto): (u16, String)| (codigo == 213).then(|| texto[3..].trim().to_owned());
        let mide = dato(self.orden(&format!("SIZE {}", d.ruta)).await?);
        let fecha = dato(self.orden(&format!("MDTM {}", d.ruta)).await?);
        Ok((mide.and_then(|m| m.parse().ok()), fecha))
    }

    /// La conexión por la que llegan los datos.
    async fn datos(&mut self) -> std::result::Result<TcpStream, ErrorIntento> {
        let (codigo, texto) = self.orden("EPSV").await?;
        let puerto = if codigo == 229 {
            puerto_de_epsv(&texto)
        } else {
            let (codigo, texto) = self.orden("PASV").await?;
            (codigo == 227).then(|| puerto_de_pasv(&texto)).flatten()
        };
        let puerto = puerto.ok_or_else(|| {
            ErrorIntento::FalloEspejo("el servidor no dice por dónde manda el archivo".to_owned())
        })?;
        conectar(
            SocketAddr::new(self.donde.ip(), puerto),
            self.interfaz.as_deref(),
        )
        .await
        .map_err(|e| pasajero(format!("error de conexión: {}", crate::fallos::causa(&e))))
    }
}

/// «229 Entering Extended Passive Mode (|||6446|)».
fn puerto_de_epsv(texto: &str) -> Option<u16> {
    let dentro = texto.split_once('(')?.1.split_once(')')?.0;
    dentro.split('|').nth(3)?.parse().ok().filter(|p| *p > 0)
}

/// «227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)». Las cuatro primeras son una dirección, y no se miran.
fn puerto_de_pasv(texto: &str) -> Option<u16> {
    let desde = texto[3..].find(|c: char| c.is_ascii_digit())? + 3;
    let cifras: Vec<u16> = texto[desde..]
        .split(|c: char| !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .take(6)
        .map(|t| t.parse::<u8>().map(u16::from))
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    let [_, _, _, _, alto, bajo] = cifras[..] else {
        return None;
    };
    Some(alto * 256 + bajo).filter(|p| *p > 0)
}

impl Directas {
    async fn sesion_ftp(&self, url: &str) -> std::result::Result<(Sesion, Destino), ErrorIntento> {
        let d = Destino::leer(url).map_err(ErrorIntento::NoRecuperable)?;
        self.sesion_en(url, d).await
    }

    async fn sesion_en(
        &self,
        url: &str,
        mut d: Destino,
    ) -> std::result::Result<(Sesion, Destino), ErrorIntento> {
        let (donde, interfaz) = self.a_donde(url, &mut d).await?;
        // Si una no contesta, la siguiente.
        let mut fallo = pasajero("no se encuentra el servidor");
        for direccion in donde {
            match self.abrir_en(url, direccion, interfaz.clone(), &d).await {
                Ok(sesion) => return Ok((sesion, d)),
                Err(e @ ErrorIntento::Transitorio { .. }) => fallo = e,
                Err(e) => return Err(e),
            }
        }
        Err(fallo)
    }

    /// Abre una sesión con esa dirección. En la red de la persona casi ningún servidor tiene un certificado por el que
    /// responda alguien: la primera vez se apunta cuál es, y desde ahí tiene que ser ese. Fuera, el que dé por bueno macOS.
    async fn abrir_en(
        &self,
        url: &str,
        direccion: SocketAddr,
        interfaz: Option<String>,
        d: &Destino,
    ) -> std::result::Result<Sesion, ErrorIntento> {
        if !d.cifra {
            return Sesion::abrir(direccion, interfaz, d, None).await;
        }
        let de_casa = self.inner.accesos.en_casa(url);
        let conocidos = self.inner.ruta_estado.with_file_name(CONOCIDOS);
        let cual = conocidos::nombre(&d.servidor, d.puerto);
        let nombre =
            ServerName::try_from(d.servidor.trim_matches(['[', ']']).to_owned()).map_err(|_| {
                ErrorIntento::NoRecuperable("la dirección lleva caracteres que no valen".to_owned())
            })?;
        let mut fiado = conocidos::huella(&conocidos, &cual).filter(|_| de_casa);
        loop {
            let (mut config, visto) = certificado::cifrado(cual.clone(), fiado.as_deref())
                .map_err(|e| pasajero(crate::fallos::causa(&e)))?;
            // Lo que se ofrece ahí es para la web.
            config.alpn_protocols.clear();
            let cifra = Cifra {
                conector: TlsConnector::from(Arc::new(config)),
                nombre: nombre.clone(),
            };
            let abierta = Sesion::abrir(direccion, interfaz.clone(), d, Some(cifra)).await;
            match visto.el_que_no_vale() {
                Some(NoVale::Preguntar(c)) if c.pega == Pega::HaCambiado => {
                    return Err(ErrorIntento::NoRecuperable(
                        conocidos::HA_CAMBIADO.to_owned(),
                    ));
                }
                Some(NoVale::Preguntar(c)) if de_casa && fiado.is_none() => {
                    conocidos::apuntar(&conocidos, &cual, &c.huella)
                        .map_err(|e| pasajero(crate::fallos::frase(e.as_ref())))?;
                    fiado = Some(c.huella);
                }
                _ => return abierta,
            }
        }
    }

    /// A qué equipos se puede ir y por qué red, y con qué usuario.
    pub(super) async fn a_donde(
        &self,
        url: &str,
        d: &mut Destino,
    ) -> std::result::Result<(Vec<SocketAddr>, Option<String>), ErrorIntento> {
        validar_url_inicial(url, self.politica_para(url))
            .map_err(|e| ErrorIntento::FalloEspejo(crate::fallos::frase(e.as_ref())))?;
        // Las que la persona puso para ese servidor, si la dirección no las lleva.
        if let Some(suya) = Url::parse(url)
            .ok()
            .filter(|u| u.username().is_empty())
            .and_then(|u| self.inner.accesos.para(&u))
        {
            (d.usuario, d.clave) = suya.por_separado();
            d.de_cualquiera = false;
        }
        let mut donde = self.resolver_y_verificar_ip(&d.servidor, d.puerto).await?;
        if donde.is_empty() {
            // Solo el de este Mac, en las pruebas.
            donde.push(SocketAddr::from((Ipv4Addr::LOCALHOST, d.puerto)));
        }
        Ok((donde, self.por_donde_va(self.inner.accesos.en_casa(url))))
    }

    /// La persona ha quitado ese servidor: si vuelve a ponerlo, se mira otra vez cómo es.
    pub(crate) fn olvidar_a(&self, origen: &str) {
        let Ok(u) = Url::parse(origen) else { return };
        let (Some(servidor), Some(puerto)) = (u.host_str(), puerto_de(&u)) else {
            return;
        };
        let cual = conocidos::nombre(servidor, puerto);
        for lista in [CONOCIDOS, sftp::CONOCIDOS] {
            let lista = self.inner.ruta_estado.with_file_name(lista);
            let _ = conocidos::olvidar(&lista, &cual).ha_fallado("directa");
        }
    }

    /// Lo que hay en una carpeta de un servidor FTP. `url` acaba en «/».
    ///
    /// # Errors
    /// Si pide usuario y contraseña, o lo que pase, dicho para la persona.
    pub async fn listar_ftp(&self, url: &str) -> std::result::Result<Vec<EnFtp>, SinLista> {
        let mirar = async {
            let d = Destino::de(url).map_err(ErrorIntento::NoRecuperable)?;
            let (mut s, d) = self.sesion_en(url, d).await?;
            let mut nuevo = true;
            let mut datos = s.datos().await?;
            let mut codigo = s.orden(&format!("MLSD {}", d.ruta)).await?.0;
            if codigo >= 500 {
                // Los de antes de 2007 solo saben la lista para leer.
                nuevo = false;
                datos = s.datos().await?;
                codigo = s.orden(&format!("LIST {}", d.ruta)).await?.0;
            }
            if !(100..200).contains(&codigo) {
                return Err(ErrorIntento::Perdido(
                    "Esa carpeta no está en el servidor o no deja verla".to_owned(),
                ));
            }
            let mut todo = Vec::new();
            let mut corto = s.llegan(datos).await?.take(MAX_LISTA);
            tokio::time::timeout(TIMEOUT_LECTURA, corto.read_to_end(&mut todo))
                .await
                .map_err(|_| pasajero("el servidor no contesta"))?
                .map_err(|e| {
                    pasajero(format!("error de conexión: {}", crate::fallos::causa(&e)))
                })?;
            let texto = String::from_utf8_lossy(&todo);
            let una = if nuevo { de_mlsd } else { de_list };
            Ok(texto.lines().filter_map(una).take(MAX_COSAS).collect())
        };
        self.lista_por_esta_red(mirar).await
    }

    /// Lo que haya en una carpeta de un servidor, salvo que mientras se elija otra red: por la de antes no se sigue.
    pub(super) async fn lista_por_esta_red(
        &self,
        mirar: impl Future<Output = std::result::Result<Vec<EnFtp>, ErrorIntento>>,
    ) -> std::result::Result<Vec<EnFtp>, SinLista> {
        let hay = self.por_esta_red(async { Ok(mirar.await) }).await;
        hay.map_err(|e| SinLista::Otro(crate::fallos::frase(e.as_ref())))?
            .map_err(sin_lista)
    }

    /// Qué archivo hay en una dirección de FTP, sin bajarlo.
    pub(super) async fn sondear_ftp(&self, url: &str) -> Result<Sondeo> {
        let mirar = async {
            let (mut s, d) = self.sesion_ftp(url).await?;
            let (tamano, fecha) = s.como_es(&d).await?;
            if tamano.is_none() && fecha.is_none() {
                return Err(ErrorIntento::Perdido(
                    "Ese archivo no está en el servidor".to_owned(),
                ));
            }
            Ok(Sondeo::Archivo(Archivo {
                nombre: d.nombre(),
                tamano,
            }))
        };
        mirar
            .await
            .map_err(|e: ErrorIntento| e.into_motivo().into())
    }

    /// Baja un archivo entero, o lo que le falte si sigue siendo el mismo.
    pub(super) async fn bajar_por_ftp(
        &self,
        ctx: IntentoArchivo<'_>,
    ) -> std::result::Result<(), ErrorIntento> {
        let (mut s, d) = self.sesion_ftp(ctx.url_archivo).await?;
        let (total, fecha) = s.como_es(&d).await?;
        let (id, carpeta) = (ctx.id, ctx.carpeta);
        let mut sitio = self.preparar_sitio(ctx, d.nombre(), total, fecha).await?;
        let datos = s.datos().await?;
        if sitio.desde > 0 && s.orden(&format!("REST {}", sitio.desde)).await?.0 != 350 {
            sitio.desde = 0;
        }
        let (codigo, _) = s.orden(&format!("RETR {}", d.ruta)).await?;
        match codigo {
            100..200 => {}
            550 | 553 => {
                return Err(ErrorIntento::Perdido(
                    "Ese archivo no está en el servidor o no deja descargarlo".to_owned(),
                ));
            }
            400..500 => {
                return Err(pasajero(format!(
                    "el servidor ha contestado con un error {codigo}"
                )));
            }
            _ => return Err(no_quiere(codigo)),
        }
        let mut datos = s.llegan(datos).await?;
        let hecho = self.recibir(id, carpeta, &sitio, &mut datos).await?;
        drop(datos);
        // «226» es que lo ha mandado entero. Sin tamaño anunciado, es lo único que lo dice.
        let fin = s.respuesta().await.map_or(0, |(codigo, _)| codigo);
        if total.map_or(!matches!(fin, 200..300), |t| hecho < t) {
            return Err(pasajero(format!(
                "la descarga se ha cortado antes de acabar ({hecho} bytes)"
            )));
        }
        self.finalizar_descarga(id, carpeta, sitio.ruta_final, sitio.ruta_parcial, hecho)
            .await
    }

    /// Reserva el nombre, mira si cabe y desde dónde se sigue.
    pub(super) async fn preparar_sitio(
        &self,
        ctx: IntentoArchivo<'_>,
        nombre: Option<String>,
        total: Option<u64>,
        fecha: Option<String>,
    ) -> std::result::Result<Sitio, ErrorIntento> {
        let IntentoArchivo {
            nombre_solicitado,
            carpeta,
            ruta_final_prev,
            lm_prev,
            tamano_prev,
            relevado,
            ..
        } = ctx;
        if total.is_some_and(|t| t > MAX_TAMANO_BYTES) {
            return Err(ErrorIntento::NoRecuperable(demasiado_grande()));
        }
        lo_admite(carpeta, total)?;
        let ruta_final = match ruta_final_prev {
            Some(ruta) if !ruta.exists() => ruta,
            _ => {
                let base = nombre_solicitado
                    .map(sanear_nombre)
                    .or(nombre)
                    .unwrap_or_else(|| "descarga".to_owned());
                reservar_ruta(carpeta, &base).map_err(|e| error_io_directa(&e, carpeta))?
            }
        };
        let ruta_parcial = ruta_parcial_de(&ruta_final);
        let hay = tokio::fs::metadata(&ruta_parcial)
            .await
            .map_or(0, |m| m.len());
        // Sin saber que es el mismo, empezar por la mitad mezclaría dos.
        let el_mismo = fecha.is_some() && fecha == lm_prev && total == tamano_prev;
        let desde = if el_mismo && total.is_none_or(|t| hay <= t) {
            hay
        } else {
            0
        };
        if relevado && hay > 0 && desde == 0 {
            return Err(ErrorIntento::Perdido(NO_SIGUE.to_owned()));
        }
        if let (Some(total), Some(libre)) = (total, espacio_libre_bytes(carpeta))
            && total - desde > libre
        {
            return Err(ErrorIntento::EnEspera {
                causa: CausaFallo::DiscoLleno,
                motivo: CausaFallo::DiscoLleno.mensaje_usuario(Some(carpeta)),
            });
        }
        Ok(Sitio {
            ruta_final,
            ruta_parcial,
            desde,
            total,
            fecha,
        })
    }

    /// Escribe lo que va llegando. Dice cuánto hay al acabar.
    pub(super) async fn recibir(
        &self,
        id: &str,
        carpeta: &Path,
        sitio: &Sitio,
        datos: &mut (impl tokio::io::AsyncRead + Unpin),
    ) -> std::result::Result<u64, ErrorIntento> {
        let Sitio {
            ruta_final,
            ruta_parcial,
            desde,
            total,
            fecha,
        } = sitio;
        let (desde, total) = (*desde, *total);
        if let Some(e) = bloquear(&self.inner.estado)
            .entradas
            .iter_mut()
            .find(|e| e.id == id)
        {
            e.nombre = ruta_final
                .file_name()
                .map_or_else(|| e.nombre.clone(), |n| n.to_string_lossy().into_owned());
            e.ruta_final = Some(ruta_final.clone());
            e.tamano = total;
            e.descargado = desde;
            e.last_modified.clone_from(fecha);
            e.etag = None;
            e.partes.clear();
        }
        self.apuntar_pronto();

        let mut archivo = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(desde > 0)
            .truncate(desde == 0)
            .open(ruta_parcial)
            .await
            .map_err(|e| error_io_directa(&e, carpeta))?;
        let mut avisado = Instant::now();
        let mut ritmo = Ritmo::desde(avisado);
        let mut hecho = desde;
        let mut trozo = vec![0_u8; TROZO];
        loop {
            let n = tokio::time::timeout(TIMEOUT_LECTURA, datos.read(&mut trozo))
                .await
                .map_err(|_| pasajero("la conexión dejó de responder"))?
                .map_err(|e| {
                    pasajero(format!(
                        "error leyendo la descarga: {}",
                        crate::fallos::causa(&e)
                    ))
                })?;
            if !self.sigue_activa(id) {
                let _ = archivo.flush().await;
                return Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
            }
            if n == 0 {
                break;
            }
            hecho += n as u64;
            if hecho > total.unwrap_or(MAX_TAMANO_BYTES) {
                drop(archivo);
                let _ = tokio::fs::remove_file(ruta_parcial).await;
                return Err(pasajero("el servidor mandó más de lo que había anunciado"));
            }
            archivo
                .write_all(&trozo[..n])
                .await
                .map_err(|e| error_io_directa(&e, carpeta))?;
            self.aplicar_limite_velocidad(id, n as u64).await;
            if avisado.elapsed() >= Duration::from_millis(200) {
                avisado = Instant::now();
                let velocidad = ritmo.anotar(hecho - desde, avisado);
                let mut st = bloquear(&self.inner.estado);
                if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
                    e.descargado = hecho;
                    e.velocidad = Some(velocidad);
                    e.restante = total.and_then(|t| (t - hecho).checked_div(velocidad));
                }
            }
        }
        archivo
            .flush()
            .await
            .map_err(|e| error_io_directa(&e, carpeta))?;
        archivo
            .sync_all()
            .await
            .map_err(|e| error_io_directa(&e, carpeta))?;
        Ok(hecho)
    }
}

#[cfg(test)]
mod tests;

//! Dar archivos a un navegador: por trozos para verlos, enteros para llevárselos, y varios en un ZIP.
//!
//! Cada cosa va con su sello, que cambia si cambia el archivo. Es lo que mira un navegador para seguir una bajada por
//! donde iba o empezarla otra vez; sin él, el iPhone empieza siempre. Si algo cambia mientras sale, se corta: nadie se
//! queda con medio archivo de antes y medio de ahora.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt as _, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderName, HeaderValue, IF_MATCH, IF_NONE_MATCH, IF_RANGE,
    RANGE,
};
use hyper::{Method, Request, Response, StatusCode};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use undaload_engines::compartir::codificar_url;
use undaload_engines::emision::{parsear_rango, tipo_mime};

use super::Servible;
use super::bajadas::{Bajadas, Cual};
use crate::Huella;
use crate::escucha::{Cuerpo, Respuesta, estado, lleno, no};
use crate::nombres::Sitios;
use crate::vecindad::cogido;
use undaload_engines::por_enlace::paquete::Paquete;

const TROZO: usize = 256 * 1024;
/// Archivos que se ofrecen de una vez a un invitado.
const MAX_OFRECIDOS: usize = 5_000;
/// Los que se ven en su lista; todos van en el ZIP.
const MAX_A_LA_VISTA: usize = 300;
/// Bajadas cortadas que se recuerdan hasta que las cuente la página.
const MAX_CORTES: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Como {
    Verlo,
    Llevarselo,
}

/// Con qué se sabe que un archivo es el mismo y sigue como estaba.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Firma {
    cual: u64,
    mide: u64,
    cambiado: (i64, i64),
}

impl Firma {
    fn de(m: &std::fs::Metadata) -> Self {
        Self {
            cual: m.ino(),
            mide: m.len(),
            cambiado: (m.mtime(), m.mtime_nsec()),
        }
    }

    fn apuntar(&self, en: &mut Sha256) {
        en.update(self.cual.to_le_bytes());
        en.update(self.mide.to_le_bytes());
        en.update(self.cambiado.0.to_le_bytes());
        en.update(self.cambiado.1.to_le_bytes());
    }

    fn sello(&self) -> String {
        let mut suma = Sha256::new();
        self.apuntar(&mut suma);
        escribir_sello(suma)
    }
}

/// Resumido: de él no se saca cuándo se cambió ni su número en el disco.
fn escribir_sello(suma: Sha256) -> String {
    use std::fmt::Write as _;
    let mut dicho = "\"".to_owned();
    for b in &suma.finalize()[..16] {
        let _ = write!(dicho, "{b:02x}");
    }
    dicho.push('"');
    dicho
}

/// Hasta dónde se ha sumado un archivo para el ZIP. Se avanza al mandarlo, así que al seguir una bajada cortada no hay
/// que volver a leer lo que ya se llevó.
#[derive(Default)]
struct Suma {
    de: Firma,
    hasta: u64,
    va: crc32fast::Hasher,
}

impl std::fmt::Debug for Suma {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Suma({} de {})", self.hasta, self.de.mide)
    }
}

impl Suma {
    /// Añade de `datos`, que están en `desde`, lo que siga a lo ya sumado.
    fn sigue(&mut self, desde: u64, datos: &[u8]) {
        let nuevos = self.hasta.checked_sub(desde);
        let nuevos = nuevos.and_then(|n| datos.get(usize::try_from(n).ok()?..));
        if let Some(nuevos) = nuevos {
            self.va.update(nuevos);
            self.hasta += nuevos.len() as u64;
        }
    }
}

/// Lo que se ofrece a un invitado. Él solo ve números y nombres.
#[derive(Debug, Default)]
pub(super) struct Ofrece {
    pub archivos: Vec<Ofrecido>,
    /// Lo que se ha cortado porque un archivo ya no era el mismo, y a quién se le estaba dando.
    cortes: watch::Sender<Vec<(Huella, String)>>,
    /// Lo que se está llevando cada uno.
    pub bajadas: Bajadas,
}

#[derive(Debug)]
pub(super) struct Ofrecido {
    ruta: PathBuf,
    nombre: String,
    /// Cómo va en el ZIP, donde no puede haber dos iguales.
    en_zip: String,
    mide: u64,
    suma: Mutex<Suma>,
}

#[derive(Serialize)]
pub(super) struct ALaVista<'a> {
    nombre: &'a str,
    mide: u64,
}

impl Ofrecido {
    fn corto(&self) -> &str {
        self.nombre.rsplit('/').next().unwrap_or(&self.nombre)
    }

    /// Apunta lo que se acaba de leer de él, si sigue a lo que ya estaba sumado.
    fn sumar(&self, firma: &Firma, desde: u64, datos: &[u8]) {
        let mut suma = cogido(&self.suma);
        if suma.de != *firma {
            *suma = Suma {
                de: *firma,
                ..Suma::default()
            };
        }
        suma.sigue(desde, datos);
    }

    /// Hasta dónde está sumado, y cuánto da.
    fn sumado(&self, firma: &Firma) -> (u64, u32) {
        let suma = cogido(&self.suma);
        if suma.de == *firma {
            (suma.hasta, suma.va.clone().finalize())
        } else {
            (0, 0)
        }
    }
}

impl Ofrece {
    pub fn a_la_vista(&self) -> Vec<ALaVista<'_>> {
        let todos = self.archivos.iter().take(MAX_A_LA_VISTA);
        todos
            .map(|a| ALaVista {
                nombre: &a.nombre,
                mide: a.mide,
            })
            .collect()
    }

    pub fn total(&self) -> (usize, u64) {
        (
            self.archivos.len(),
            self.archivos.iter().map(|a| a.mide).sum(),
        )
    }

    fn cortado(&self, quien: Huella, nombre: &str) {
        self.cortes.send_modify(|c| {
            if c.len() >= MAX_CORTES {
                c.remove(0);
            }
            c.push((quien, nombre.to_owned()));
        });
    }

    /// Espera a que a ese navegador se le corte algo, y dice qué archivo fue. Se cuenta una vez.
    pub async fn que_se_corto(&self, quien: Huella, espera: Duration) -> Option<String> {
        let mut mira = self.cortes.subscribe();
        let suyo = mira.wait_for(|c| c.iter().any(|(de, _)| *de == quien));
        tokio::time::timeout(espera, suyo).await.ok()?.ok()?;
        let mut dicho = None;
        self.cortes.send_if_modified(|c| {
            if let Some(i) = c.iter().position(|(de, _)| *de == quien) {
                dicho = Some(c.remove(i).1);
            }
            // Quitar uno no es nada que contar a los que esperan.
            false
        });
        dicho
    }
}

/// Lo que hay en lo elegido, con el mismo cuidado que al mandarlo a otro aparato.
pub(super) fn ofrecer(rutas: &[PathBuf]) -> Ofrece {
    let salen = crate::envio::recoger(rutas).unwrap_or_default();
    let mut sitios = Sitios::default();
    let archivos = salen.into_iter().take(MAX_OFRECIDOS).map(|s| Ofrecido {
        en_zip: sitios.dar_siempre(&s.nombre).to_string_lossy().into_owned(),
        ruta: s.ruta,
        nombre: s.nombre,
        mide: s.mide,
        suma: Mutex::default(),
    });
    Ofrece {
        archivos: archivos.collect(),
        cortes: watch::Sender::default(),
        bajadas: Bajadas::default(),
    }
}

/// Un archivo de la Biblioteca.
pub(crate) async fn archivo(
    peticion: &Request<Incoming>,
    que: &Servible,
    como: Como,
    corte: CancellationToken,
) -> Respuesta {
    dar(peticion, &que.ruta, &que.nombre, como, corte, None).await
}

/// Un invitado, con el enlace vigente o cuando ya solo puede terminar lo que tenía a medias.
#[derive(Clone)]
pub(super) struct Invitado {
    pub ofrece: Arc<Ofrece>,
    pub quien: Huella,
    pub caducado: bool,
}

impl Invitado {
    /// Lo que se le dice si pide algo que ya no puede.
    fn ya_no() -> Respuesta {
        no(
            StatusCode::GONE,
            "Este enlace ha caducado: pide otro a quien te lo dio",
        )
    }

    /// Con el enlace caducado, solo se sigue por donde se iba.
    fn puede(&self, cual: Cual, sello: &str, t: Tramo) -> bool {
        let de = (self.quien, cual);
        !self.caducado
            || self
                .ofrece
                .bajadas
                .es_seguir(de, sello, t.inicio, Instant::now())
    }

    /// Apunta lo que le va saliendo.
    fn apuntando(&self, cuerpo: Cuerpo, cual: Cual, sello: &str, total: u64, t: Tramo) -> Cuerpo {
        // Un byte es lo que pide la página para mirar si está. No es empezar a bajarlo.
        if t.fin - t.inicio <= 1 && total > 1 {
            return cuerpo;
        }
        let (ofrece, de, sello) = (
            Arc::clone(&self.ofrece),
            (self.quien, cual),
            sello.to_owned(),
        );
        let mut va = t.inicio;
        let apunta = move |hasta| {
            let parte = (t.inicio, hasta);
            let de_que = (sello.as_str(), total);
            ofrece.bajadas.apuntar(de, de_que, parte, Instant::now());
        };
        apunta(va);
        let cuerpo = cuerpo.map_frame(move |trozo| {
            if let Some(datos) = trozo.data_ref() {
                va += datos.len() as u64;
                apunta(va);
            }
            trozo
        });
        cuerpo.boxed()
    }
}

pub(super) async fn de_lo_ofrecido(
    peticion: &Request<Incoming>,
    para: Invitado,
    cual: &str,
    corte: CancellationToken,
) -> Respuesta {
    if cual == "todo.zip" {
        return todo(peticion, para, corte).await;
    }
    let ofrece = Arc::clone(&para.ofrece);
    let i = cual.parse().ok();
    let Some(i) = i.filter(|i: &usize| *i < ofrece.archivos.len()) else {
        return estado(StatusCode::NOT_FOUND);
    };
    let uno = &ofrece.archivos[i];
    let para = Some((para, i));
    dar(
        peticion,
        &uno.ruta,
        uno.corto(),
        Como::Llevarselo,
        corte,
        para,
    )
    .await
}

pub(crate) fn imagen((datos, tipo): (Vec<u8>, &'static str)) -> Respuesta {
    let mut r = Response::new(lleno(datos));
    let h = r.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(tipo));
    // En el móvil, y solo un rato: es lo único que se repite al subir y bajar por la lista.
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    r
}

/// Algo que ya va en GZIP y el navegador abre solo.
pub(super) fn comprimido(datos: Vec<u8>) -> Respuesta {
    let mut r = Response::new(lleno(datos));
    let h = r.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    h.insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    r
}

/// Desde dónde y hasta dónde se da. Sin seguir: `fin` ya no va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tramo {
    inicio: u64,
    fin: u64,
    parcial: bool,
}

/// Lo que se ha pedido de algo que tiene ese sello y mide eso. El error ya es la respuesta.
fn tramo(peticion: &Request<Incoming>, sello: &str, total: u64) -> Result<Tramo, Respuesta> {
    let dice = |cual: HeaderName| peticion.headers().get(cual).and_then(|v| v.to_str().ok());
    let alguno = |lista: &str| {
        let mut sellos = lista.split(',').map(str::trim);
        sellos.any(|s| s == "*" || s.trim_start_matches("W/") == sello)
    };
    if dice(IF_MATCH).is_some_and(|l| !alguno(l)) {
        return Err(estado(StatusCode::PRECONDITION_FAILED));
    }
    if dice(IF_NONE_MATCH).is_some_and(alguno) {
        let mut r = estado(StatusCode::NOT_MODIFIED);
        poner(&mut r, ETAG, sello);
        return Err(r);
    }
    let entero = Tramo {
        inicio: 0,
        fin: total,
        parcial: false,
    };
    // Lo que ya tiene es de otro archivo, o del mismo antes de cambiar: no se junta con esto.
    let es_de_este = dice(IF_RANGE).is_none_or(|s| s == sello);
    let rango = dice(RANGE).filter(|r| {
        // Lo que no se entiende o pide varios trozos a la vez se contesta entero, que siempre vale.
        r.starts_with("bytes=") && !r.contains(',')
    });
    let Some(rango) = rango.filter(|_| es_de_este && peticion.method() == Method::GET) else {
        return Ok(entero);
    };
    match parsear_rango(rango, total) {
        Some((inicio, fin)) => Ok(Tramo {
            inicio,
            fin,
            parcial: true,
        }),
        None => {
            let mut r = estado(StatusCode::RANGE_NOT_SATISFIABLE);
            poner(&mut r, CONTENT_RANGE, &format!("bytes */{total}"));
            Err(r)
        }
    }
}

/// La respuesta con ese cuerpo y todo lo que hay que decir de él.
fn respuesta(cuerpo: Cuerpo, t: Tramo, sello: &str, total: u64) -> Respuesta {
    let mut r = Response::new(cuerpo);
    if t.parcial {
        *r.status_mut() = StatusCode::PARTIAL_CONTENT;
        let trozo = format!("bytes {}-{}/{total}", t.inicio, t.fin.saturating_sub(1));
        poner(&mut r, CONTENT_RANGE, &trozo);
    }
    poner(&mut r, CONTENT_LENGTH, &(t.fin - t.inicio).to_string());
    poner(&mut r, ETAG, sello);
    r.headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    r
}

/// Abre lo que hay en su sitio, si es un archivo. Si lo han cambiado por un enlace, no se sigue.
fn abrir(ruta: &Path) -> std::io::Result<(std::fs::File, Firma)> {
    let archivo = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(ruta)?;
    firmar(archivo)
}

/// Abre algo de lo que se ofrece con un enlace: tampoco se sigue un enlace en ninguna de sus carpetas.
fn abrir_ofrecido(ruta: &Path) -> std::io::Result<(std::fs::File, Firma)> {
    firmar(crate::envio::abrir_lo_elegido(ruta)?)
}

fn firmar(archivo: std::fs::File) -> std::io::Result<(std::fs::File, Firma)> {
    let m = archivo.metadata()?;
    if !m.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let firma = Firma::de(&m);
    Ok((archivo, firma))
}

/// Lee lo que siga, y falla si el archivo ya no es como era. Se mira después de leer: lo leído es de antes.
fn leer(archivo: &mut std::fs::File, firma: &Firma, trozo: &mut [u8]) -> std::io::Result<usize> {
    let n = archivo.read(trozo)?;
    if n == 0 || Firma::de(&archivo.metadata()?) != *firma {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(n)
}

async fn dar(
    peticion: &Request<Incoming>,
    ruta: &Path,
    nombre: &str,
    como: Como,
    corte: CancellationToken,
    para: Option<(Invitado, usize)>,
) -> Respuesta {
    let suyo = para.clone();
    let avisa = move || {
        if let Some((i, cual)) = &suyo {
            i.ofrece.cortado(i.quien, i.ofrece.archivos[*cual].corto());
        }
    };
    let suya = ruta.to_owned();
    let como_se_abre = if para.is_some() {
        abrir_ofrecido
    } else {
        abrir
    };
    let abierto = tokio::task::spawn_blocking(move || como_se_abre(&suya)).await;
    let Ok(Ok((mut archivo, firma))) = abierto else {
        avisa();
        return no(StatusCode::NOT_FOUND, "Ya no está en su sitio");
    };
    let sello = firma.sello();
    let t = match tramo(peticion, &sello, firma.mide) {
        Ok(t) => t,
        Err(r) => return r,
    };
    if para
        .as_ref()
        .is_some_and(|(i, cual)| !i.puede(Cual::Uno(*cual), &sello, t))
    {
        return Invitado::ya_no();
    }
    let cuerpo = if peticion.method() == Method::HEAD {
        lleno(Bytes::new())
    } else {
        if archivo.seek(SeekFrom::Start(t.inicio)).is_err() {
            return estado(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let cuerpo = por_trozos(archivo, firma, t.fin - t.inicio, corte, avisa);
        match &para {
            Some((i, cual)) => i.apuntando(cuerpo, Cual::Uno(*cual), &sello, firma.mide, t),
            None => cuerpo,
        }
    };
    let mut r = respuesta(cuerpo, t, &sello, firma.mide);
    let tipo = tipo_mime(nombre);
    // Solo se abre dentro lo que se ve o se oye. Un HTML o un SVG de fuera se ejecutaría como si fuera de esta
    // página.
    let se_ve = como == Como::Verlo && (tipo.starts_with("video/") || tipo.starts_with("audio/"));
    if se_ve {
        r.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(tipo));
    } else {
        como_descarga(&mut r, nombre);
    }
    r
}

fn como_descarga(r: &mut Respuesta, nombre: &str) {
    r.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    let nombre = undaload_engines::directa::sanear_nombre(nombre);
    let como = format!("attachment; filename*=UTF-8''{}", codificar_url(&nombre));
    poner(r, CONTENT_DISPOSITION, &como);
}

fn poner(r: &mut Respuesta, clave: HeaderName, valor: &str) {
    if let Ok(valor) = HeaderValue::from_str(valor) {
        r.headers_mut().insert(clave, valor);
    }
}

fn por_trozos(
    archivo: std::fs::File,
    firma: Firma,
    mide: u64,
    corte: CancellationToken,
    avisa: impl Fn() + Send + Sync + 'static,
) -> Cuerpo {
    let trozos = futures_util::stream::try_unfold(
        (archivo, mide, corte, avisa),
        move |(mut archivo, quedan, corte, avisa)| async move {
            if quedan == 0 {
                return Ok(None);
            }
            // A quien se acaba de quitar no se le da ni un trozo más.
            if corte.is_cancelled() {
                return Err(std::io::ErrorKind::ConnectionAborted.into());
            }
            let leido = tokio::task::spawn_blocking(move || {
                let mut trozo = vec![0; TROZO.min(usize::try_from(quedan).unwrap_or(TROZO))];
                let n = leer(&mut archivo, &firma, &mut trozo)?;
                trozo.truncate(n);
                Ok::<_, std::io::Error>((archivo, trozo))
            });
            let (archivo, trozo) = match leido.await {
                Ok(Ok(leido)) => leido,
                Ok(Err(e)) => {
                    avisa();
                    return Err(e);
                }
                Err(e) => return Err(e.into()),
            };
            let quedan = quedan - trozo.len() as u64;
            Ok(Some((
                Frame::data(Bytes::from(trozo)),
                (archivo, quedan, corte, avisa),
            )))
        },
    );
    StreamBody::new(trozos).boxed()
}

/// Por qué se deja un ZIP a medias.
enum Parado {
    /// El navegador se ha ido o se le ha quitado el permiso.
    SeFue,
    /// Este archivo ya no es el que era.
    Cambio(usize),
}

/// Lleva al navegador el tramo pedido desde un hilo aparte: de lo demás no manda nada.
struct Salida {
    va: mpsc::Sender<Result<Frame<Bytes>, std::io::Error>>,
    corte: CancellationToken,
    t: Tramo,
    junta: Vec<u8>,
}

impl Salida {
    /// ¿Se ha pedido algo de lo que va de aquí a allí?
    fn quiere(&self, desde: u64, hasta: u64) -> bool {
        desde < self.t.fin && hasta > self.t.inicio
    }

    fn sigue(&self) -> Result<(), Parado> {
        if self.corte.is_cancelled() || self.va.is_closed() {
            return Err(Parado::SeFue);
        }
        Ok(())
    }

    /// `datos` van en `desde`; sale solo lo que caiga dentro.
    fn poner(&mut self, desde: u64, datos: &[u8]) -> Result<(), Parado> {
        let hasta = desde + datos.len() as u64;
        if self.quiere(desde, hasta) {
            let a = self.t.inicio.max(desde) - desde;
            let b = self.t.fin.min(hasta) - desde;
            // Los dos caben: no pasan de lo que mide `datos`.
            self.junta.extend_from_slice(&datos[a as usize..b as usize]);
        }
        if self.junta.len() >= TROZO {
            self.soltar()?;
        }
        Ok(())
    }

    fn soltar(&mut self) -> Result<(), Parado> {
        self.sigue()?;
        let junta = std::mem::take(&mut self.junta);
        if junta.is_empty() {
            return Ok(());
        }
        let va = self.va.blocking_send(Ok(Frame::data(junta.into())));
        va.map_err(|_| Parado::SeFue)
    }
}

/// Todo lo ofrecido en un ZIP sin comprimir, que se hace mientras sale: ni espera ni ocupa disco.
async fn todo(peticion: &Request<Incoming>, para: Invitado, corte: CancellationToken) -> Respuesta {
    let (ofrece, quien) = (&para.ofrece, para.quien);
    let suyo = Arc::clone(ofrece);
    // Cómo está cada uno ahora, que es lo que se va a dar.
    let mirar = tokio::task::spawn_blocking(move || {
        let mirada = suyo.archivos.iter().enumerate().map(|(i, a)| {
            let m = a.ruta.symlink_metadata().ok().filter(|m| m.is_file());
            m.map(|m| Firma::de(&m)).ok_or(i)
        });
        mirada.collect::<Result<Vec<Firma>, usize>>()
    });
    let firmas = match mirar.await {
        Ok(Ok(firmas)) => firmas,
        Ok(Err(falta)) => {
            ofrece.cortado(quien, ofrece.archivos[falta].corto());
            return no(StatusCode::NOT_FOUND, "Ya no está en su sitio");
        }
        Err(_) => return estado(StatusCode::INTERNAL_SERVER_ERROR),
    };
    let dentro = ofrece.archivos.iter().zip(&firmas);
    let paquete = Paquete::nuevo(dentro.map(|(a, f)| (a.en_zip.clone(), f.mide)));
    let mut suma = Sha256::new();
    for (a, f) in ofrece.archivos.iter().zip(&firmas) {
        suma.update(a.en_zip.as_bytes());
        suma.update([0]);
        f.apuntar(&mut suma);
    }
    let sello = escribir_sello(suma);
    let total = paquete.mide;
    let t = match tramo(peticion, &sello, total) {
        Ok(t) => t,
        Err(r) => return r,
    };
    if !para.puede(Cual::Todos, &sello, t) {
        return Invitado::ya_no();
    }
    let carpeta = ofrece.archivos.first();
    let carpeta = carpeta.and_then(|a| Some(a.nombre.split_once('/')?.0));
    let nombre = format!("{}.zip", carpeta.unwrap_or("Undaload"));
    let cuerpo = if peticion.method() == Method::HEAD {
        lleno(Bytes::new())
    } else {
        let (va, mut viene) = mpsc::channel(4);
        let suyo = Arc::clone(ofrece);
        tokio::task::spawn_blocking(move || {
            let fallo = va.clone();
            let salida = Salida {
                va,
                corte,
                t,
                junta: Vec::new(),
            };
            if let Err(e) = en_zip(&paquete, &suyo.archivos, &firmas, salida) {
                if let Parado::Cambio(i) = e {
                    suyo.cortado(quien, suyo.archivos[i].corto());
                }
                // Un ZIP cortado no se abre: que el navegador sepa que no ha llegado entero.
                let _ = fallo.blocking_send(Err(std::io::ErrorKind::ConnectionAborted.into()));
            }
        });
        let trozos = futures_util::stream::poll_fn(move |cx| viene.poll_recv(cx));
        let cuerpo = StreamBody::new(trozos).boxed();
        para.apuntando(cuerpo, Cual::Todos, &sello, total, t)
    };
    let mut r = respuesta(cuerpo, t, &sello, total);
    como_descarga(&mut r, &nombre);
    r
}

fn en_zip(
    paquete: &Paquete,
    archivos: &[Ofrecido],
    firmas: &[Firma],
    mut salida: Salida,
) -> Result<(), Parado> {
    let mut trozo = vec![0; TROZO];
    for (i, e) in paquete.entradas.iter().enumerate() {
        if !salida.quiere(e.desde, e.fin()) {
            continue;
        }
        salida.poner(e.desde, &e.cabecera())?;
        if salida.quiere(e.datos(), e.detras()) {
            let cambio = |_| Parado::Cambio(i);
            let (mut archivo, firma) = abrir_ofrecido(&archivos[i].ruta).map_err(cambio)?;
            if firma != firmas[i] {
                return Err(Parado::Cambio(i));
            }
            let mut en = salida.t.inicio.saturating_sub(e.datos());
            let hasta = e.mide.min(salida.t.fin - e.datos());
            archivo.seek(SeekFrom::Start(en)).map_err(cambio)?;
            while en < hasta {
                let toca = trozo
                    .len()
                    .min(usize::try_from(hasta - en).unwrap_or(TROZO));
                let n = leer(&mut archivo, &firma, &mut trozo[..toca]).map_err(cambio)?;
                archivos[i].sumar(&firma, en, &trozo[..n]);
                salida.poner(e.datos() + en, &trozo[..n])?;
                en += n as u64;
            }
        }
        if salida.quiere(e.detras(), e.fin()) {
            let suma = suma_entera(i, &archivos[i], &firmas[i], &salida, &mut trozo)?;
            salida.poner(e.detras(), &e.remate(suma))?;
        }
    }
    if salida.quiere(paquete.indice, paquete.mide) {
        let mut sumas = Vec::with_capacity(archivos.len());
        for (i, a) in archivos.iter().enumerate() {
            sumas.push(suma_entera(i, a, &firmas[i], &salida, &mut trozo)?);
        }
        salida.poner(paquete.indice, &paquete.final_con(|i| sumas[i]))?;
    }
    salida.soltar()
}

/// La suma de un archivo. Lo normal es que ya esté hecha al mandarlo; si no, se lee del disco lo que falte.
fn suma_entera(
    i: usize,
    archivo: &Ofrecido,
    firma: &Firma,
    salida: &Salida,
    trozo: &mut [u8],
) -> Result<u32, Parado> {
    let mut abierto = None;
    loop {
        let (hasta, suma) = archivo.sumado(firma);
        if hasta >= firma.mide {
            return Ok(suma);
        }
        salida.sigue()?;
        let cambio = |_| Parado::Cambio(i);
        let suyo = match &mut abierto {
            Some(suyo) => suyo,
            nada => nada.insert(abrir_ofrecido(&archivo.ruta).map_err(cambio)?.0),
        };
        suyo.seek(SeekFrom::Start(hasta)).map_err(cambio)?;
        let n = leer(suyo, firma, trozo).map_err(cambio)?;
        archivo.sumar(firma, hasta, &trozo[..n]);
    }
}

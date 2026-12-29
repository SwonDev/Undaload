//! Que las teles de casa entren a la Biblioteca: carpetas, vídeos, música y fotos, desde su propio mando.
//!
//! Es un servidor de contenidos del estándar que llevan casi todas (DLNA, que es UPnP AV). Está apagado de fábrica. El
//! estándar no tiene claves: a cambio, solo se enciende en las redes en las que la persona lo pidió, solo se contesta a
//! quien es de esa red, solo se da lo que vería un móvil emparejado y nadie puede cambiar ni borrar nada.

mod catalogo;
mod sobre;
mod voz;

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::{CONTENT_TYPE, HOST, HeaderName, HeaderValue, USER_AGENT};
use hyper::{Method, Request, Response, StatusCode};
use sha2::{Digest as _, Sha256};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use catalogo::{Catalogo, Criterio, Hoja, RAIZ};
pub use catalogo::{Estanteria, Pieza, Que};
use sobre::{Aqui, CONEXION, CONTENIDO, Pedido};

use crate::escucha::{Respuesta, estado, leer_entero, lleno};
use crate::pagina::{Mando, servir};
use crate::portero::Portero;
use crate::vecindad::{VUELTAS, cogido};
use crate::{Fallo, Huella, Red};

/// El puerto que se intenta primero. Si lo tiene otro programa vale cualquiera: a las teles se les dice cuál.
const PUERTO: u16 = 53_390;
/// Una petición de verdad no llega a dos kilobytes.
const TOPE: usize = 64 * 1024;
/// Lo que vale lo último que contó la app: una tele pide muchas hojas seguidas.
const VALE: Duration = Duration::from_secs(20);
/// Por lo que se puede buscar.
const SE_BUSCA: &str = "dc:title,upnp:artist,upnp:album,upnp:class";

/// Cómo está.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Estado {
    #[default]
    Apagada,
    /// Las teles la ven.
    Encendida,
    /// Este Mac no está en ninguna red de casa.
    SinRed,
    /// Está en una en la que no se ha encendido.
    OtraRed,
    Fallo(String),
}

/// Lo que se cuenta de ella.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foto {
    pub estado: Estado,
    /// Las redes en las que se enciende sola, por lo que las distingue.
    pub redes: Vec<String>,
    /// Con qué nombre sale en la tele.
    pub nombre: String,
}

/// Lo que hace falta.
pub struct Opciones {
    /// Quien sabe qué hay en la Biblioteca y qué se puede dar.
    pub mando: Arc<dyn Mando>,
    /// Cómo se llama este Mac.
    pub nombre: String,
    /// La de este Mac: de ella sale el número con el que lo reconocen las teles.
    pub huella: Huella,
}

/// El servidor para las teles. Clonarlo es barato: es el mismo.
#[derive(Clone)]
pub struct Teles(Arc<Yo>);

struct Yo {
    mando: Arc<dyn Mando>,
    nombre: Mutex<String>,
    udn: String,
    /// Va en las direcciones de los vídeos y de sus portadas. Son números seguidos: sin ella, una web abierta en casa
    /// sabría cuántos hay y cuánto duran con solo probarlos.
    clave: String,
    portero: Arc<Portero>,
    marcha: Mutex<Marcha>,
    /// La última vez que se pidió encender o apagar: lo que llegue de una anterior ya no vale.
    vez: AtomicU64,
    foto: watch::Sender<Foto>,
    catalogo: tokio::sync::Mutex<Option<(Instant, Arc<Catalogo>)>>,
    grupo: SocketAddrV4,
}

#[derive(Default)]
struct Marcha {
    corte: CancellationToken,
    escuchan: Vec<(Ipv4Addr, u16)>,
}

/// Un número con la forma que pide el estándar y que no dice de qué sale.
fn numero_de(huella: Huella) -> String {
    let h = derivado("teles", huella);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// Siempre el mismo en este Mac, que las teles guardan las direcciones de lo que dejan a medias, y no dice de qué sale.
fn derivado(para: &str, huella: Huella) -> String {
    let suma = Sha256::digest(format!("undaload {para}\0{huella}"));
    suma[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn en_la_tele(nombre: &str) -> String {
    format!("Undaload ({nombre})")
}

impl Teles {
    /// Preparado, sin que ninguna lo vea todavía.
    #[must_use]
    pub fn nueva(o: Opciones) -> Self {
        Self::en_el_grupo(o, voz::GRUPO)
    }

    fn en_el_grupo(o: Opciones, grupo: SocketAddrV4) -> Self {
        let foto = Foto {
            nombre: en_la_tele(&o.nombre),
            ..Foto::default()
        };
        Self(Arc::new(Yo {
            mando: o.mando,
            nombre: Mutex::new(o.nombre),
            udn: numero_de(o.huella),
            clave: derivado("vídeos", o.huella),
            portero: Arc::default(),
            marcha: Mutex::default(),
            vez: AtomicU64::new(0),
            foto: watch::Sender::new(foto),
            catalogo: tokio::sync::Mutex::default(),
            grupo,
        }))
    }

    /// Para enterarse de los cambios.
    #[must_use]
    pub fn mirar(&self) -> watch::Receiver<Foto> {
        self.0.foto.subscribe()
    }

    /// Lo enciende en las redes que ya se eligieron y, con `aqui`, también en las de ahora. Al cambiar de red se llama
    /// otra vez: en una que no sea de esas no se enciende.
    ///
    /// Hay que llamarla dentro del motor de tareas.
    pub fn encender(&self, mut redes: Vec<String>, aqui: bool) {
        let vez = self.0.vez.fetch_add(1, Ordering::AcqRel) + 1;
        let suya = self.clone();
        tokio::spawn(async move {
            let mut falta_esta = aqui;
            for espera in VUELTAS {
                tokio::time::sleep(espera).await;
                let hay = undaload_engines::tele::redes().await;
                if suya.0.vez.load(Ordering::Acquire) != vez {
                    return;
                }
                if falta_esta {
                    // Una sin router no se puede reconocer otro día, y en un cable a otro Mac no hay teles.
                    for cual in hay.iter().filter(|r| !r.de_dos()).filter_map(Red::cual) {
                        falta_esta = false;
                        if !redes.iter().any(|r| r == cual) {
                            redes.push(cual.to_owned());
                        }
                    }
                }
                suya.encender_en(&hay, &redes);
            }
        });
    }

    /// Lo mismo con las redes ya sabidas: de `hay`, las que estén en `redes`.
    fn encender_en(&self, hay: &[Red], redes: &[String]) {
        let suyas: Vec<&Red> = hay
            .iter()
            .filter(|r| r.cual().is_some_and(|c| redes.iter().any(|x| x == c)))
            .collect();
        let igual = {
            let m = cogido(&self.0.marcha);
            !suyas.is_empty()
                && m.escuchan.len() == suyas.len()
                && suyas
                    .iter()
                    .all(|r| m.escuchan.iter().any(|(ip, _)| *ip == r.ip()))
        };
        if igual {
            return self.contar(Estado::Encendida, redes);
        }
        let corte = CancellationToken::new();
        std::mem::take(&mut *cogido(&self.0.marcha)).corte.cancel();
        let (mut escuchan, mut fallo) = (Vec::new(), None);
        for red in &suyas {
            match self.escuchar_en(red, &corte) {
                Ok(puerto) => escuchan.push((red.ip(), puerto)),
                Err(e) => fallo = Some(Fallo::from(e).to_string()),
            }
        }
        let estado = match (escuchan.is_empty(), fallo) {
            (false, _) => Estado::Encendida,
            (true, Some(motivo)) => Estado::Fallo(motivo),
            (true, None) if hay.is_empty() => Estado::SinRed,
            (true, None) => Estado::OtraRed,
        };
        *cogido(&self.0.marcha) = Marcha { corte, escuchan };
        self.contar(estado, redes);
    }

    fn contar(&self, estado: Estado, redes: &[String]) {
        let nueva = Foto {
            estado,
            redes: redes.to_vec(),
            nombre: en_la_tele(&cogido(&self.0.nombre)),
        };
        self.0.foto.send_if_modified(|antes| {
            let cambia = *antes != nueva;
            *antes = nueva;
            cambia
        });
    }

    fn escuchar_en(&self, red: &Red, corte: &CancellationToken) -> std::io::Result<u16> {
        let oyente = red.escuchar(PUERTO).or_else(|_| red.escuchar(0))?;
        let puerto = oyente.local_addr()?.port();
        let aqui = format!("{}:{puerto}", red.ip());
        let anuncio = voz::Anuncio {
            udn: self.0.udn.clone(),
            donde: format!("http://{aqui}/aparato.xml"),
        };
        let (yo, suyo) = (self.0.clone(), corte.clone());
        tokio::spawn(crate::escucha::atender(
            oyente,
            red.clone(),
            // Ninguna tele sabe hacerlo cifrado.
            None,
            self.0.portero.clone(),
            corte.clone(),
            move |peticion, _| {
                let (yo, aqui, corte) = (yo.clone(), aqui.clone(), suyo.clone());
                async move { yo.atender(peticion, &aqui, corte).await }
            },
        ));
        let (red, grupo, corte) = (red.clone(), self.0.grupo, corte.clone());
        tokio::spawn(async move {
            // Sin poder anunciarse, la tele que ya la conocía sigue entrando.
            if let Err(e) = voz::hablar(red, grupo, anuncio, corte).await {
                undaload_sistema::diario::anotar("teles", e);
            }
        });
        Ok(puerto)
    }

    /// Deja de verse, se despide y corta lo que se estuviera dando.
    pub fn apagar(&self) {
        self.0.vez.fetch_add(1, Ordering::AcqRel);
        std::mem::take(&mut *cogido(&self.0.marcha)).corte.cancel();
        let redes = self.0.foto.borrow().redes.clone();
        self.contar(Estado::Apagada, &redes);
    }

    /// Cambia cómo sale en la tele. Lo ven la próxima vez que pregunten.
    pub fn llamarse(&self, nombre: &str) {
        nombre.clone_into(&mut cogido(&self.0.nombre));
        let foto = self.0.foto.borrow().clone();
        self.contar(foto.estado, &foto.redes);
    }
}

fn xml(texto: String) -> Respuesta {
    let mut r = Response::new(lleno(texto));
    let tipo = HeaderValue::from_static("text/xml; charset=\"utf-8\"");
    r.headers_mut().insert(CONTENT_TYPE, tipo);
    r.headers_mut()
        .insert(HeaderName::from_static("ext"), HeaderValue::from_static(""));
    r
}

fn no(numero: u32, motivo: &str) -> Respuesta {
    let mut r = xml(sobre::negativa(numero, motivo));
    *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
    r
}

/// El número de «12.mkv».
fn numero(cual: &str) -> Option<i64> {
    cual.split('.').next()?.parse().ok()
}

impl Yo {
    async fn atender(
        self: Arc<Self>,
        peticion: Request<Incoming>,
        aqui: &str,
        corte: CancellationToken,
    ) -> Respuesta {
        let dice = |cual: HeaderName| {
            let valor = peticion.headers().get(cual)?;
            valor.to_str().ok()
        };
        // Con otro nombre es una web que apunta aquí desde un navegador de casa.
        let de_otra_web = dice(HeaderName::from_static("sec-fetch-site"))
            .is_some_and(|de| de == "cross-site" || de == "same-site");
        if de_otra_web || dice(HOST).is_some_and(|h| h != aqui) {
            return estado(StatusCode::FORBIDDEN);
        }
        let agente = dice(USER_AGENT).unwrap_or_default().to_ascii_lowercase();
        let de_samsung = agente.contains("sec_hhp") || agente.contains("samsung");
        let aqui = Aqui {
            base: format!("http://{aqui}/{}", self.clave),
            de_samsung,
        };
        let lee = matches!(*peticion.method(), Method::GET | Method::HEAD);
        let manda = *peticion.method() == Method::POST;
        let camino = peticion.uri().path().to_owned();
        let trozos: Vec<&str> = camino.trim_matches('/').split('/').collect();
        match trozos[..] {
            ["aparato.xml"] if lee => xml(sobre::aparato(
                &en_la_tele(&cogido(&self.nombre)),
                &self.udn,
            )),
            ["contenido.xml"] if lee => xml(sobre::del_contenido()),
            ["conexion.xml"] if lee => xml(sobre::de_la_conexion()),
            ["icono.png"] if lee => {
                let mut r = Response::new(lleno(Bytes::from_static(crate::pagina::ICONO)));
                r.headers_mut()
                    .insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
                r
            }
            [clave, "ver", cual] if lee && clave == self.clave => {
                self.dar(&peticion, cual, de_samsung, corte).await
            }
            [clave, "portada", cual] if lee && clave == self.clave => {
                let suya = match numero(cual) {
                    Some(id) => self.mando.caratula(id).await,
                    None => None,
                };
                suya.map_or_else(|| estado(StatusCode::NOT_FOUND), servir::imagen)
            }
            ["contenido" | "conexion"] if manda => {
                let del_contenido = trozos == ["contenido"];
                let dicho = match leer_entero(peticion.into_body(), TOPE).await {
                    Ok(dicho) => dicho,
                    Err(r) => return r,
                };
                let Some(p) = Pedido::leer(&String::from_utf8_lossy(&dicho)) else {
                    return no(402, "Invalid Args");
                };
                if del_contenido {
                    self.contenido(&aqui, &p).await
                } else {
                    conexion(&p)
                }
            }
            // Los avisos de cambios no hacen falta: la tele vuelve a preguntar al entrar.
            ["avisos", _] => estado(StatusCode::NOT_IMPLEMENTED),
            _ => estado(StatusCode::NOT_FOUND),
        }
    }

    /// Lo que hay, recién contado o de hace un momento.
    async fn catalogo(&self) -> Arc<Catalogo> {
        let mut suyo = self.catalogo.lock().await;
        if let Some((cuando, c)) = suyo.as_ref()
            && cuando.elapsed() < VALE
        {
            return c.clone();
        }
        let hecho = match self.mando.estanteria().await {
            Some(mut e) => tokio::task::spawn_blocking(move || {
                e.piezas.retain(|p| sobre::tipo_de(&p.extension).is_some());
                Catalogo::de(e)
            })
            .await
            .ok(),
            None => None,
        };
        if let Some(hecho) = hecho {
            let hecho = Arc::new(hecho);
            *suyo = Some((Instant::now(), hecho.clone()));
            return hecho;
        }
        // La app no contesta: vale lo que se sabía.
        suyo.as_ref().map(|(_, c)| c.clone()).unwrap_or_default()
    }

    async fn contenido(&self, aqui: &Aqui, p: &Pedido) -> Respuesta {
        let accion = p.accion.as_str();
        let uno =
            |dato: &str, dicho: &str| xml(sobre::respuesta(CONTENIDO, accion, &[(dato, dicho)]));
        match accion {
            "GetSearchCapabilities" => return uno("SearchCaps", SE_BUSCA),
            "GetSortCapabilities" => return uno("SortCaps", ""),
            "X_GetFeatureList" => return uno("FeatureList", &sobre::rasgos_de_samsung()),
            "GetSystemUpdateID" | "Browse" | "Search" => {}
            _ => return no(401, "Invalid Action"),
        }
        let c = self.catalogo().await;
        // Cambia cuando cambia algo, y cabe en el número que admiten todas.
        let version = (c.huella % 0x7fff_ffff) as u32;
        let (desde, cuantas) = p.tramo();
        let hoja = match accion {
            "Browse" => {
                let cual = p.dato("ObjectID").or(p.dato("ContainerID"));
                let cual = cual.unwrap_or(RAIZ);
                if p.dato("BrowseFlag") == Some("BrowseMetadata") {
                    c.una(cual).map(|una| Hoja {
                        cosas: vec![una],
                        total: 1,
                    })
                } else {
                    c.dentro(cual, desde, cuantas)
                }
            }
            "Search" => {
                let que = Criterio::leer(p.dato("SearchCriteria").unwrap_or("*"));
                Some(c.buscar(&que, desde, cuantas))
            }
            _ => return uno("Id", &version.to_string()),
        };
        hoja.map_or_else(
            || no(701, "No such object"),
            |h| xml(sobre::hoja(aqui, accion, &h, version)),
        )
    }

    /// Un archivo, por trozos. La app vuelve a mirar si se puede dar: pudo cambiar desde que la tele lo vio.
    async fn dar(
        &self,
        peticion: &Request<Incoming>,
        cual: &str,
        de_samsung: bool,
        corte: CancellationToken,
    ) -> Respuesta {
        let suyo = match numero(cual) {
            Some(id) => self.mando.archivo(id).await,
            None => None,
        };
        let suyo = suyo.and_then(|que| {
            let extension = que.ruta.extension()?.to_str()?.to_ascii_lowercase();
            let tipo = sobre::tipo_de(&extension)?;
            Some((que, tipo))
        });
        let Some((que, tipo)) = suyo else {
            return estado(StatusCode::NOT_FOUND);
        };
        let mut r = servir::archivo(peticion, &que, servir::Como::Verlo, corte).await;
        if !r.status().is_success() {
            return r;
        }
        let tipo = match tipo {
            "video/x-matroska" if de_samsung => "video/x-mkv",
            otro => otro,
        };
        let como = if tipo.starts_with("image/") {
            "Interactive"
        } else {
            "Streaming"
        };
        let h = r.headers_mut();
        h.remove(hyper::header::CONTENT_DISPOSITION);
        h.insert(CONTENT_TYPE, HeaderValue::from_static(tipo));
        h.insert(
            HeaderName::from_static("contentfeatures.dlna.org"),
            HeaderValue::from_static(sobre::RASGOS),
        );
        h.insert(
            HeaderName::from_static("transfermode.dlna.org"),
            HeaderValue::from_static(como),
        );
        r
    }
}

fn conexion(p: &Pedido) -> Respuesta {
    let accion = p.accion.as_str();
    let dice = |datos: &[(&str, &str)]| xml(sobre::respuesta(CONEXION, accion, datos));
    match accion {
        "GetProtocolInfo" => dice(&[("Source", &sobre::lo_que_da()), ("Sink", "")]),
        "GetCurrentConnectionIDs" => dice(&[("ConnectionIDs", "0")]),
        "GetCurrentConnectionInfo" => dice(&sobre::SU_CONEXION),
        _ => no(401, "Invalid Action"),
    }
}

#[cfg(test)]
mod pruebas;

//! Una lectura: se abre la dirección en una página limpia, se le da lo que pida si se puede, y cuando se queda quieta se
//! saca lo que se vería.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;
use undaload_navega::criba::{Criba, Peticion};
use undaload_navega::direccion;
use undaload_navega::pagina::GUION;
use undaload_navega::puerta::{self, Puerta};
use url::Url;

use crate::red::{Recadero, SinTraer, Trae, Traido};
use crate::trafico::{self, NO_HACEN_FALTA, de_texto, es_documento, es_pagina, sitio};
use crate::tuberia::{Blood, Mudo, Suceso};
use crate::{Consulta, Documento, Leida, SinLeer, Vista};

/// Lo que puede pedir una página, y lo que puede ocupar entre todo.
const MAX_PETICIONES: usize = 400;
/// Las que se traen a la vez.
const A_LA_VEZ: usize = 16;
const MAX_BYTES: usize = 48 * 1024 * 1024;
/// Veces que puede mandar a otra dirección de su misma web.
const MAX_SALTOS: usize = 20;
/// De lo que consulta por su cuenta, lo que se guarda para [`Que::Entera`], y lo más que mide cada cosa.
const MAX_CONSULTAS: usize = 20;
const MAX_CONSULTA: usize = 1024 * 1024;
/// Sin nada a medias durante esto, está quieta.
const QUIETA: Duration = Duration::from_millis(250);
/// Hay páginas que no paran nunca. Desde que carga, y desde que llega si no acaba de cargar.
const SIN_PARAR: Duration = Duration::from_secs(2);
const SIN_CARGAR: Duration = Duration::from_secs(8);
/// Con menos letras puede que aún se esté pintando: se vuelve a mirar unas veces.
const POCAS: usize = 40;
const MIRADAS: usize = 8;
const ENTRE_MIRADAS: Duration = Duration::from_millis(500);
/// El guion deja de leer a los tres segundos. Si con eso no ha pasado de aquí, la página aún se estaba colocando: la
/// segunda vez ya lo está.
const A_MEDIAS: usize = 30_000;
/// Lo que se añade para traer un documento, en veces lo que se deja a una página.
const MAS_UN_DOCUMENTO: u32 = 4;
/// Lo que se espera a que cierre la página.
const CERRAR: Duration = Duration::from_secs(2);

/// Qué se quiere de una página.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Que {
    /// Lo que se vería.
    Texto,
    /// También cómo está hecha.
    Entera,
}

/// Una dirección que se puede leer, ya cifrada.
pub(crate) fn vale(escrita: &str) -> Result<Url, SinLeer> {
    let u = Url::parse(escrita).map_err(|_| SinLeer::NoPuede("no es una dirección"))?;
    let u = direccion::cifrada(u);
    let sin_cuenta = u.username().is_empty() && u.password().is_none();
    if u.scheme() == "https" && sin_cuenta && !direccion::es_de_este_mac(&u) {
        Ok(u)
    } else {
        Err(SinLeer::NoPuede("no es una web cifrada de fuera"))
    }
}

/// Lee esa dirección. Dice también si el proceso queda para otra.
pub(crate) async fn leer(
    blood: &Blood,
    red: &dyn Trae,
    criba: &Criba,
    pedida: &Url,
    idioma: &str,
    plazo: Duration,
    que: Que,
) -> (Result<Vista, SinLeer>, bool) {
    let Some(recadero) = red.empezar() else {
        return (Err(SinLeer::NoPuede("no hay por dónde salir")), true);
    };
    let atascado = SinLeer::NoPuede("no acaba");
    let mut contexto = String::new();
    let suyo = recadero.clone();
    let acaba = async {
        tokio::time::sleep(plazo).await;
        if suyo.trae_un_documento() {
            tokio::time::sleep(plazo * MAS_UN_DOCUMENTO).await;
        }
    };
    let lee = async {
        // Con lo suyo aparte: ni galletas ni nada guardado de otra lectura.
        let suyo = blood
            .pedir(
                "Target.createBrowserContext",
                "",
                &json!({"disposeOnDetach": true}),
            )
            .await?;
        contexto = de_texto(&suyo["browserContextId"]);
        let mut p = Pagina::abrir(blood, &contexto, recadero, criba, pedida).await?;
        p.que = que;
        p.idiomas = format!("{idioma},en;q=0.5");
        Ok::<_, Mudo>(p.hasta_el_final(pedida).await)
    };
    let leido = tokio::select! {
        leido = lee => leido.unwrap_or(Err(SinLeer::NoPuede("no contesta"))),
        () = acaba => return (Err(atascado), false),
    };
    let cierra = json!({"browserContextId": contexto});
    let cerrada = blood.pedir("Target.disposeBrowserContext", "", &cierra);
    let sano = matches!(tokio::time::timeout(CERRAR, cerrada).await, Ok(Ok(_)));
    (leido, sano)
}

/// Qué se hace con algo que pide.
#[derive(Debug, PartialEq, Eq)]
enum Se {
    Trae,
    /// Se le dice que vaya a la misma, cifrada.
    Cifra,
    /// Se queda sin ello, y sigue.
    Niega,
    /// Hasta aquí.
    Acaba(SinLeer),
}

/// De qué es lo que ha llegado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum De {
    LaPagina,
    /// Algo que ha pedido un guion, sin mandar nada.
    UnaConsulta,
    Otra,
}

/// Lo que ha llegado: de qué petición, desde dónde y de qué es.
type Llega = (String, Url, De, Result<Traido, SinTraer>);
/// Lo que se lee, cuando se está leyendo.
type Mirando<'a> = Pin<Box<dyn Future<Output = Result<Value, Mudo>> + Send + 'a>>;

struct Pagina<'a> {
    blood: &'a Blood,
    criba: &'a Criba,
    recadero: Arc<dyn Recadero>,
    sucesos: tokio::sync::mpsc::UnboundedReceiver<Suceso>,
    sesion: String,
    /// El de la página. Los demás son de lo que lleva dentro.
    marco: String,
    trayendo: JoinSet<Llega>,
    turno: Arc<Semaphore>,
    idiomas: String,
    que: Que,
    consultas: Vec<Consulta>,
    pedidas: usize,
    bytes: usize,
    saltos: usize,
    /// De dónde ha llegado la que hay.
    servida: Option<Url>,
    /// Ya con ella puesta, un guion quería irse a esta otra web.
    queria_ir: Option<String>,
    /// Desde cuándo está la que hay, desde cuándo ha cargado y cuándo se movió por última vez.
    desde: Instant,
    cargada: Option<Instant>,
    movida: Instant,
}

impl<'a> Pagina<'a> {
    async fn abrir(
        blood: &'a Blood,
        contexto: &str,
        recadero: Arc<dyn Recadero>,
        criba: &'a Criba,
        pedida: &Url,
    ) -> Result<Self, Mudo> {
        let sucesos = blood.escuchar();
        let nueva = json!({"url": "about:blank", "browserContextId": contexto});
        let suya = blood.pedir("Target.createTarget", "", &nueva).await?;
        let junta = json!({"targetId": suya["targetId"], "flatten": true});
        let junta = blood.pedir("Target.attachToTarget", "", &junta).await?;
        let sesion = de_texto(&junta["sessionId"]);
        blood
            .pedir(
                "Fetch.enable",
                &sesion,
                &json!({"patterns": [{"urlPattern": "*"}]}),
            )
            .await?;
        blood.pedir("Page.enable", &sesion, &json!({})).await?;
        let arbol = blood
            .pedir("Page.getFrameTree", &sesion, &json!({}))
            .await?;
        let ahora = Instant::now();
        blood.mandar("Page.navigate", &sesion, &json!({"url": pedida.as_str()}));
        Ok(Self {
            blood,
            criba,
            recadero,
            sucesos,
            marco: de_texto(&arbol["frameTree"]["frame"]["id"]),
            sesion,
            trayendo: JoinSet::new(),
            turno: Arc::new(Semaphore::new(A_LA_VEZ)),
            idiomas: String::new(),
            que: Que::Texto,
            consultas: Vec::new(),
            pedidas: 0,
            bytes: 0,
            saltos: 0,
            servida: None,
            queria_ir: None,
            desde: ahora,
            cargada: None,
            movida: ahora,
        })
    }

    async fn hasta_el_final(&mut self, pedida: &Url) -> Result<Vista, SinLeer> {
        let mut mirando: Option<Mirando<'a>> = None;
        let mut miradas = 0;
        let mut no_antes_de = Instant::now();
        loop {
            // A la vez que se lee hay que seguir contestando: la página puede estar parada esperando algo.
            tokio::select! {
                suceso = self.sucesos.recv() => {
                    let suceso = suceso.ok_or(SinLeer::NoPuede("se ha roto o pesa demasiado"))?;
                    if suceso.sesion == self.sesion {
                        self.atender(&suceso, pedida)?;
                    }
                }
                Some(llega) = self.trayendo.join_next() => {
                    if let Ok(llega) = llega {
                        self.dar(llega)?;
                    }
                }
                dicho = async { mirando.as_mut().expect("se mira antes").await }, if mirando.is_some() => {
                    mirando = None;
                    miradas += 1;
                    // Al cambiar de página a mitad, la pregunta se pierde: se mira la nueva.
                    if let Some(leida) = dicho.ok().and_then(|d| self.entender(&d, miradas)) {
                        return leida;
                    }
                    if miradas >= MIRADAS {
                        return Err(SinLeer::NoPuede("no se deja leer"));
                    }
                    no_antes_de = Instant::now() + ENTRE_MIRADAS;
                }
                () = tokio::time::sleep(Duration::from_millis(50)), if mirando.is_none() => {}
            }
            if mirando.is_none() && Instant::now() >= no_antes_de && self.quieta() {
                mirando = Some(Box::pin(mirar(
                    self.blood,
                    self.sesion.clone(),
                    self.marco.clone(),
                    self.que,
                )));
            }
        }
    }

    fn quieta(&self) -> bool {
        if self.servida.is_none() {
            return false;
        }
        match self.cargada {
            Some(cuando) => {
                self.trayendo.is_empty() && self.movida.elapsed() >= QUIETA
                    || cuando.elapsed() >= SIN_PARAR
            }
            None => self.desde.elapsed() >= SIN_CARGAR,
        }
    }

    fn atender(&mut self, suceso: &Suceso, pedida: &Url) -> Result<(), SinLeer> {
        match suceso.que.as_str() {
            "Fetch.requestPaused" => return self.pide(&suceso.datos, pedida),
            "Page.loadEventFired" => {
                self.cargada = Some(Instant::now());
                self.movida = Instant::now();
            }
            // Mientras nadie conteste, sus guiones no siguen.
            "Page.javascriptDialogOpening" => {
                let no = json!({"accept": false});
                self.blood
                    .mandar("Page.handleJavaScriptDialog", &self.sesion, &no);
            }
            _ => {}
        }
        Ok(())
    }

    fn pide(&mut self, datos: &Value, pedida: &Url) -> Result<(), SinLeer> {
        self.movida = Instant::now();
        let id = de_texto(&datos["requestId"]);
        let suyo = &datos["request"];
        let Ok(url) = Url::parse(suyo["url"].as_str().unwrap_or_default()) else {
            self.negar(&id);
            return Ok(());
        };
        let clase = datos["resourceType"].as_str().unwrap_or_default();
        let metodo = suyo["method"].as_str().unwrap_or_default();
        let principal = clase == "Document" && datos["frameId"] == json!(self.marco);
        match self.que_se_hace(&url, clase, metodo, principal, pedida) {
            Se::Niega => self.negar(&id),
            Se::Acaba(fin) => return Err(fin),
            Se::Cifra => {
                self.saltos += 1;
                trafico::cifrar(self.blood, &self.sesion, &id, url);
            }
            Se::Trae => {
                // A medias no se manda.
                let Some(pide) = trafico::pide(suyo, &self.idiomas, principal) else {
                    self.negar(&id);
                    return Ok(());
                };
                self.pedidas += 1;
                self.saltos += usize::from(principal);
                let de = match clase {
                    _ if principal => De::LaPagina,
                    "XHR" | "Fetch" if metodo == "GET" => De::UnaConsulta,
                    _ => De::Otra,
                };
                let (recadero, turno) = (self.recadero.clone(), self.turno.clone());
                self.trayendo.spawn(async move {
                    // No se cierra nunca: solo puede tocar esperar.
                    let _suyo = turno.acquire().await;
                    let traido = recadero.traer(pide).await;
                    (id, url, de, traido)
                });
            }
        }
        Ok(())
    }

    fn que_se_hace(
        &mut self,
        url: &Url,
        clase: &str,
        metodo: &str,
        principal: bool,
        pedida: &Url,
    ) -> Se {
        let suya = sitio(url);
        let de_la_web = suya == sitio(pedida);
        if principal && trafico::vetada(url.as_str(), "") {
            return Se::Acaba(SinLeer::NoPuede("no se abre"));
        }
        if principal && self.servida.is_none() && !de_la_web {
            return Se::Acaba(match suya.as_str() {
                "" => SinLeer::NoPuede("lleva a algo que no es una web"),
                _ if direccion::es_de_este_mac(url) => SinLeer::NoPuede("lleva a la red de casa"),
                _ => SinLeer::OtraWeb(suya),
            });
        }
        if self.saltos > MAX_SALTOS {
            return if principal {
                Se::Acaba(SinLeer::NoPuede("da vueltas"))
            } else {
                Se::Niega
            };
        }
        let de_fuera = matches!(url.scheme(), "http" | "https") && !direccion::es_de_este_mac(url);
        let cabe = self.pedidas < MAX_PETICIONES && self.bytes < MAX_BYTES;
        if !de_fuera || !cabe || NO_HACEN_FALTA.contains(&clase) {
            return Se::Niega;
        }
        if clase == "Document" {
            // Mandar un formulario es cosa de la persona, y lo de otra web metido dentro no se lee.
            if metodo != "GET" || !de_la_web {
                if principal && !de_la_web {
                    self.queria_ir = Some(suya);
                }
                return Se::Niega;
            }
        } else if !["GET", "HEAD", "OPTIONS", "POST"].contains(&metodo) {
            return Se::Niega;
        }
        if url.scheme() == "http" {
            return Se::Cifra;
        }
        let peticion = Peticion {
            url,
            clase,
            en: self.servida.as_ref().unwrap_or(pedida),
        };
        if !principal && self.criba.corta(&peticion) {
            return Se::Niega;
        }
        Se::Trae
    }

    fn dar(&mut self, (id, url, de, traido): Llega) -> Result<(), SinLeer> {
        self.movida = Instant::now();
        let Ok(traido) = traido else {
            if de == De::LaPagina && self.servida.is_none() {
                return Err(SinLeer::NoPuede("no contesta la web"));
            }
            trafico::negar(self.blood, &self.sesion, &id, "ConnectionFailed");
            return Ok(());
        };
        if de == De::LaPagina && !(300..400).contains(&traido.estado) {
            let traido = se_lee(&url, traido)?;
            self.servida = Some(url);
            self.desde = Instant::now();
            self.cargada = None;
            self.consultas.clear();
            self.pasar(&id, &traido);
            return Ok(());
        }
        if de == De::UnaConsulta && self.que == Que::Entera {
            self.apuntar_consulta(&url, &traido);
        }
        self.pasar(&id, &traido);
        Ok(())
    }

    fn pasar(&mut self, id: &str, traido: &Traido) {
        self.bytes += traido.cuerpo.len();
        trafico::dar(self.blood, &self.sesion, id, traido);
    }

    /// Lo que consulta un guion suele ser la misma búsqueda, pero escrita para programas.
    fn apuntar_consulta(&mut self, url: &Url, traido: &Traido) {
        let clase = traido.dice("content-type").unwrap_or_default();
        let de_datos = ["json", "xml", "rss"].iter().any(|c| clase.contains(c));
        if traido.estado == 200
            && de_datos
            && traido.cuerpo.len() <= MAX_CONSULTA
            && self.consultas.len() < MAX_CONSULTAS
        {
            self.consultas.push(Consulta {
                direccion: url.to_string(),
                clase: clase.to_owned(),
                cuerpo: traido.cuerpo.clone(),
            });
        }
    }

    fn negar(&self, id: &str) {
        trafico::negar(self.blood, &self.sesion, id, "BlockedByClient");
    }

    /// Lo leído, o nada si conviene volver a mirar.
    fn entender(&mut self, dicho: &Value, miradas: usize) -> Option<Result<Vista, SinLeer>> {
        let texto = dicho["texto"].as_str()?.trim();
        let letras = texto.chars().take(POCAS).count();
        let entera = self.que == Que::Entera;
        let titulo = de_texto(&dicho["titulo"]);
        if trafico::vetada("", &titulo) {
            return Some(Err(SinLeer::NoPuede("no se abre")));
        }
        let puerta = puerta::puerta(&titulo, texto, dicho["clave"] == json!(true));
        let pide_entrar = puerta == Some(Puerta::Entrar);
        if let Some(puerta) = puerta.filter(|_| !(entera && pide_entrar)) {
            let aqui = self.servida.as_ref()?.to_string();
            return Some(Err(SinLeer::Puerta(puerta, aqui)));
        }
        if puerta::cerrada(&titulo, texto) {
            return Some(Err(SinLeer::NoPuede("no deja pasar")));
        }
        let cortada = dicho["cortado"] == json!(true) && miradas < 2;
        if cortada && texto.chars().count() < A_MEDIAS {
            return None;
        }
        // Un buscador puede no tener más que su casilla.
        if letras < POCAS && !(entera && miradas > 1) {
            let fin = match &self.queria_ir {
                Some(otra) => SinLeer::OtraWeb(otra.clone()),
                None if miradas >= MIRADAS => SinLeer::NoPuede("no se ve nada"),
                None => return None,
            };
            return Some(Err(fin));
        }
        let servida = self.servida.as_ref()?;
        Some(Ok(Vista {
            leida: Leida {
                sitio: sitio(servida),
                titulo,
                texto: texto.to_owned(),
            },
            direccion: servida.to_string(),
            html: de_texto(&dicho["html"]),
            consultas: std::mem::take(&mut self.consultas),
            pide_entrar,
        }))
    }
}

/// Lo que dice el servidor, y no la página, de si hace falta la persona.
pub(crate) fn puerta_de(traido: &Traido) -> Option<Puerta> {
    // Con esta cabecera Cloudflare dice que lo que manda no es la página, sino una comprobación contra programas.
    if traido.dice("cf-mitigated").is_some() {
        return Some(Puerta::Comprobar);
    }
    (traido.estado == 401).then_some(Puerta::Entrar)
}

/// La página, si lo es y nos la dan.
fn se_lee(url: &Url, traido: Traido) -> Result<Traido, SinLeer> {
    if let Some(puerta) = puerta_de(&traido) {
        return Err(SinLeer::Puerta(puerta, url.to_string()));
    }
    if matches!(traido.estado, 403 | 429 | 503) {
        return Err(SinLeer::NoPuede("no quiere programas"));
    }
    if traido.estado != 200 && traido.estado != 203 {
        return Err(SinLeer::NoPuede("no da la página"));
    }
    if es_pagina(&traido) {
        return Ok(traido);
    }
    if traido.cuerpo.is_empty() || !es_documento(url, &traido) {
        return Err(SinLeer::NoPuede("es un archivo"));
    }
    Err(SinLeer::Documento(Documento::de(url, &traido)))
}

/// Lo que se vería, y si hay un campo de clave a la vista. Se mira desde un mundo aparte: la página no puede cambiar el
/// guion ni saber que está.
async fn mirar(blood: &Blood, sesion: String, marco: String, que: Que) -> Result<Value, Mudo> {
    /// Lo más que se da de cómo está hecha: como lo que admite quien aprende a buscar en una web.
    const MAX_HTML: usize = 4 * 1024 * 1024;
    const PREGUNTA: &str = "({...undaload.texto(), clave: [...document.querySelectorAll('input[type=password]')]\
        .some((e) => e.checkVisibility({opacityProperty: true, visibilityProperty: true}) \
        && e.getBoundingClientRect().width > 4)";
    let mas = match que {
        Que::Texto => String::new(),
        Que::Entera => {
            format!(", html: document.documentElement.outerHTML.slice(0, {MAX_HTML})")
        }
    };
    let mundo = json!({"frameId": marco, "worldName": "undaload"});
    let mundo = blood
        .pedir("Page.createIsolatedWorld", &sesion, &mundo)
        .await?;
    let mundo = &mundo["executionContextId"];
    let guion = json!({"expression": GUION, "contextId": mundo});
    blood.pedir("Runtime.evaluate", &sesion, &guion).await?;
    let pregunta = json!({"expression": format!("{PREGUNTA}{mas}}})"), "contextId": mundo, "returnByValue": true});
    let mut dicho = blood.pedir("Runtime.evaluate", &sesion, &pregunta).await?;
    Ok(dicho["result"]["value"].take())
}

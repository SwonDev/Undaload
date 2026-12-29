//! Manejar una web sin enseñarla: la página se queda abierta y se mira, se toca y se escribe en ella.
//!
//! Lleva su propio proceso, que no comparte nada con las lecturas. Sigue sin red: cada petición llega parada, y desde que se
//! escribe algo que es de la persona no sale ninguna que no se explique. Lo que decide si algo sale está en [`Estado`]; lo que
//! se pregunta, fuera.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use undaload_navega::criba::{Criba, Peticion};
use undaload_navega::direccion;
use undaload_navega::pagina::{self, Cerca, Cosas, Elemento, GUION, Hecho, Mirada};
use undaload_navega::puerta::Puerta;
use url::Url;

use crate::red::{Pide, Recadero, SinTraer, Trae, Traido};
use crate::salida::{Escrito, Salida};
use crate::trafico::{self, NO_HACEN_FALTA, de_texto, es_documento, es_pagina, sitio};
use crate::tuberia::{Blood, Mudo, Suceso};
use crate::{Con, Documento, Leida, SinLeer, lectura};

const FOCO: &str = include_str!("foco.js");

const MAX_PESTANAS: usize = 5;
/// De cada página que se abre.
const MAX_PETICIONES: usize = 400;
const MAX_BYTES: usize = 48 * 1024 * 1024;
/// De toda la sesión.
const MAX_GUARDADO: usize = 64 * 1024 * 1024;
const MAX_PARADAS: usize = 32;
const MAX_BAJADAS: usize = 16;
const MAX_MARCOS: usize = 12;
const A_LA_VEZ: usize = 16;
/// Lo que pide la página en este rato después de un toque es por él.
const POR_EL_TOQUE: Duration = Duration::from_secs(4);
/// Peticiones de las que se sabe quién las hace y aún no se han parado. Al llegar aquí se olvidan, y cuentan como del toque.
const MAX_SIN_PARAR: usize = 4_000;
/// Sin nada a medias durante esto, está quieta. Lo que se espera a que lo esté, y a que llegue otra página.
const QUIETA: Duration = Duration::from_millis(300);
const ASENTARSE: Duration = Duration::from_secs(4);
const LLEGAR: Duration = Duration::from_secs(20);
/// Una página que no deja correr nuestro guion en esto está atascada.
const CONTESTAR: Duration = Duration::from_secs(15);

/// Por qué no se ha hecho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falla {
    /// No contesta, o se ha cerrado.
    NoContesta,
    /// Ya no está, ha cambiado, está tapado o no admite eso. No se ha hecho nada.
    NoSeDeja,
    /// Se ha escrito y la página lo ha quitado.
    NoQueda,
    /// Ha salido y se ha cortado: puede haber llegado.
    NoSeSabe,
    /// Es de lo que Undaload no busca ni abre en ningún sitio.
    NoSeAbre,
}

impl From<Mudo> for Falla {
    fn from(_: Mudo) -> Self {
        Self::NoContesta
    }
}

/// De quién es lo que se escribe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum De {
    /// Palabras que ha pedido buscar.
    Buscar,
    /// De la persona. Desde ahí se mira todo lo que quiera salir.
    Suyo,
}

/// Una tecla de las que no escriben ni mandan nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tecla {
    Escape,
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
}

impl Tecla {
    fn dicha(self) -> &'static str {
        match self {
            Self::Escape => "Escape",
            Self::Arriba => "ArrowUp",
            Self::Abajo => "ArrowDown",
            Self::Izquierda => "ArrowLeft",
            Self::Derecha => "ArrowRight",
        }
    }
}

/// Hacia dónde se corre una página o una lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hacia {
    Abajo,
    Arriba,
    Final,
}

/// Un archivo que ha dado la web al tocar algo. Se baja por el camino de siempre; aquí solo se dice cuál es.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bajada {
    pub direccion: String,
    /// Si es de los que se leen, aquí está entero.
    pub documento: Option<Documento>,
}

/// Lo que hay ahora delante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ahora {
    pub mirada: Mirada,
    /// La dirección que ha dado la página, para seguir en ella en otro navegador.
    pub direccion: String,
}

/// Qué se hace con una petición.
#[derive(Debug, PartialEq, Eq)]
enum Se {
    Trae,
    Cifra,
    /// Se queda sin ello, y sigue.
    Niega,
    /// Ya se pidió: se contesta con lo de entonces y no sale nada.
    Guardado,
    /// Es un archivo, y se ha pedido como tal.
    Baja,
    /// No sale hasta que lo diga la persona.
    Para,
}

/// Qué se ha tocado. Tras un enlace o una búsqueda, la página que llega es otra cosa; tras otro botón puede ser la que acabe lo que
/// ha empezado, como un «Me gusta» que vota desde la siguiente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tras {
    Enlace,
    Buscador,
    #[default]
    Otro,
}

/// Quién pide algo, contando desde el último toque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quien {
    /// Alguno de los documentos que ya estaban, uno que ha hecho la propia página, un trabajador o no se sabe.
    Alguien,
    /// La página que ha llegado de la red después, por su cuenta.
    LaQueLlega,
    /// Un marco de esa página.
    UnMarcoSuyo,
}

/// Lo que se sabe de una petición, además de lo que lleva.
struct Como<'a> {
    clase: &'a str,
    principal: bool,
    /// La página que la pide.
    en: Option<&'a Url>,
    del_toque: bool,
    quien: Quien,
    /// Con qué la conoce Blood: es la misma cuando un servidor manda a otra dirección.
    red: &'a str,
}

struct Pestana {
    sesion: String,
    marco: String,
    servida: Option<Url>,
    /// Cuántas páginas se han abierto en ella: lo que se vio en otra ya no vale.
    vuelta: u64,
    /// El documento que hay, con el nombre que le da Blood. Vacío si no ha venido de la red: ese lo ha hecho otra página.
    documento: String,
    llegando: bool,
    trayendo: usize,
    pedidas: usize,
    bytes: usize,
    movida: Instant,
    /// Lo que ha dicho el servidor, que la página no enseña.
    puerta: Option<Puerta>,
    /// En qué marco está cada mando que no es de la propia página.
    en_marco: HashMap<u32, String>,
}

/// Una petición que espera un sí.
struct Parada {
    sesion: String,
    id: String,
    /// Con esto se sabe si la página se ha dado por vencida.
    red: String,
    pide: Pide,
    salida: Salida,
}

#[derive(Default)]
struct Estado {
    /// El documento que hay en cada marco de cada pestaña, y los que había al tocar.
    documentos: HashMap<String, String>,
    vivos: HashSet<String>,
    tras: Tras,
    /// De qué documento es cada petición que aún no se ha parado.
    de_quien: HashMap<String, String>,
    /// Un aviso de los que no salen llevaba algo suyo. Puede que con eso la página dé las gracias.
    tirado: bool,
    pestanas: Vec<Pestana>,
    actual: usize,
    /// La web en la que se está: ir a otra se pregunta.
    permitidas: HashSet<String>,
    paradas: Vec<Parada>,
    siguiente: u64,
    /// La que se ha enseñado: es la misma hasta que se conteste.
    ensenada: Option<u64>,
    escrito: Escrito,
    guardado: HashMap<String, Traido>,
    mide_lo_guardado: usize,
    /// Los enlaces que ya estaban antes de escribir.
    vistos: HashSet<String>,
    /// Los magnet y ed2k que ya estaban antes de escribir nada.
    imanes: HashSet<String>,
    /// Las páginas que ha dado una web después de su sí, tal como venían.
    declarado: String,
    /// Las webs que han recibido ya lo escrito, y cuánto había entonces.
    con_si: HashMap<String, usize>,
    /// Lo que ella ha dejado salir. Si la web contesta que siga en otra dirección, es el mismo envío.
    dejadas: HashSet<String>,
    /// Lo que la página manda por su cuenta sin que nadie toque nada: así consultan muchas.
    suele: HashSet<String>,
    /// Lo que se ha buscado.
    buscado: Vec<String>,
    toque: Option<Instant>,
    enlace: Option<String>,
    /// Se está probando una tecla: si quiere mandar algo, se apunta y no sale.
    probando: Option<bool>,
    bajadas: Vec<Bajada>,
    /// Se ha querido ir a algo que no se abre: aquí se acaba.
    vetada: bool,
}

impl Estado {
    fn quien(&self, suyo: &str, de_la_pagina: &str, principal: bool, del_toque: bool) -> Quien {
        let ha_llegado = del_toque
            && !principal
            && self.tras != Tras::Otro
            && !de_la_pagina.is_empty()
            && !self.vivos.contains(de_la_pagina);
        match ha_llegado {
            true if suyo == de_la_pagina => Quien::LaQueLlega,
            // Los que había se han ido con la otra: este es de la que ha llegado.
            true if !suyo.is_empty() && !self.vivos.contains(suyo) => Quien::UnMarcoSuyo,
            _ => Quien::Alguien,
        }
    }

    fn del_toque(&self) -> bool {
        self.toque.is_some_and(|t| t.elapsed() < POR_EL_TOQUE)
    }

    /// No hay nada suyo escrito que no tenga ya una web.
    fn limpio(&self) -> bool {
        !self.escrito.hay() || self.con_si.values().any(|n| *n == self.escrito.cuantos())
    }

    fn pestana(&mut self, sesion: &str) -> Option<&mut Pestana> {
        self.pestanas.iter_mut().find(|p| p.sesion == sesion)
    }

    fn la_de_ahora(&self) -> Option<&Pestana> {
        self.pestanas.get(self.actual)
    }

    fn que_se_hace(&mut self, pide: &Pide, como: &Como<'_>, criba: &Criba) -> Se {
        let url = &pide.url;
        let fuera = matches!(url.scheme(), "http" | "https") && !direccion::es_de_este_mac(url);
        // Lo pide nuestro guion antes de probar una tecla, para ver que se para.
        let de_prueba = url.host_str() == Some("undaload.invalid");
        if !fuera || de_prueba || NO_HACEN_FALTA.contains(&como.clase) {
            // Un aviso de los que no salen, o una foto que lo lleva en su dirección.
            self.tirado |= como.del_toque && !self.escrito.lleva(pide).is_empty();
            return Se::Niega;
        }
        let peticion = Peticion {
            url,
            clase: como.clase,
            en: como.en.unwrap_or(url),
        };
        if !como.principal && criba.corta(&peticion) {
            return Se::Niega;
        }
        if url.scheme() == "http" {
            return Se::Cifra;
        }
        let solo_pide = ["GET", "HEAD", "OPTIONS"].contains(&pide.metodo.as_str());
        if let Some(quiso) = self.probando.as_mut().filter(|_| !solo_pide) {
            *quiso = true;
            return Se::Niega;
        }
        if como.principal && trafico::vetada(url.as_str(), "") {
            self.vetada = true;
            return Se::Niega;
        }
        let otra = como.principal && !self.permitidas.contains(&sitio(url));
        if otra {
            return Se::Para;
        }
        let sale = if self.escrito.hay() {
            // Lo que contesta la web a un envío es nuevo cada vez: de memoria parecería que ha llegado.
            let de_un_si = self.dejadas.contains(como.red);
            if solo_pide && !de_un_si && self.guardado.contains_key(url.as_str()) {
                return Se::Guardado;
            }
            solo_pide && (self.es_el_enlace(url, como) || self.ya_lo_tiene(pide, como))
        } else {
            // Un dibujo sin nombre puede apuntarla con solo pedir una dirección.
            solo_pide && !(self.lo_pide_un_toque(url, como) && compromete(url))
                || self.es_consulta(pide, como)
        };
        match sale {
            // Lo que se pide para guardarlo no llega a la página.
            true if como.clase == "Other" && como.del_toque && solo_pide => Se::Baja,
            true => Se::Trae,
            // Lo que haga sola la que llega no para la tarea, si se entiende entero y no lleva nada suyo. Un marco suyo no manda nada.
            false if como.quien == Quien::UnMarcoSuyo && self.escrito.lleva(pide).is_empty() => {
                self.tirado |= self.escrito.hay() && !self.no_lleva_nada_suyo(pide);
                Se::Niega
            }
            false if como.quien == Quien::LaQueLlega && self.no_lleva_nada_suyo(pide) => Se::Niega,
            false if como.del_toque => Se::Para,
            // Si lo manda la página sola, sigue sin ello.
            false => Se::Niega,
        }
    }

    /// El enlace que se acaba de tocar, si ya estaba antes de escribir. Una vez.
    fn es_el_enlace(&mut self, url: &Url, como: &Como<'_>) -> bool {
        let suyo = como.principal
            && self.enlace.as_deref() == Some(url.as_str())
            && self.vistos.contains(url.as_str());
        if suyo {
            self.enlace = None;
        }
        suyo
    }

    /// Lo pide una página que ya es de después de su sí, y no se ha escrito nada más: a la misma web, o algo que venía puesto en
    /// lo que ella mandó. Un sí es para un envío: lo que salga de otro toque y lleve algo, aunque solo pida, no va con él.
    fn ya_lo_tiene(&self, pide: &Pide, como: &Como<'_>) -> bool {
        let otro_envio = como.del_toque
            && !self.dejadas.contains(como.red)
            && (como.principal && pide.url.query().is_some()
                || !self.escrito.lleva(pide).is_empty());
        if otro_envio {
            return false;
        }
        let ahora = self.escrito.cuantos();
        self.con_si.get(&sitio(&pide.url)) == Some(&ahora)
            || !como.principal
                && self.limpio()
                && self.declarado.contains(&format!("\"{}\"", pide.url))
    }

    /// Sin nada suyo escrito, algo que manda datos solo para consultar: es lo que ya hacía la página sola, o lleva lo que se ha
    /// buscado. Un formulario no lo es nunca.
    fn es_consulta(&mut self, pide: &Pide, como: &Como<'_>) -> bool {
        if como.principal || pide.metodo != "POST" {
            return false;
        }
        let mut a = pide.url.clone();
        a.set_query(None);
        if !como.del_toque {
            self.suele.insert(a.into());
            return true;
        }
        // No cuenta como lo que suele hacer: si luego lo pide un toque, se para.
        if como.quien == Quien::LaQueLlega {
            return true;
        }
        let cuerpo = String::from_utf8_lossy(pide.cuerpo.as_deref().unwrap_or_default());
        let cuerpo = cuerpo.to_lowercase();
        let busca = || self.buscado.iter().any(|b| cuerpo.contains(b));
        !cuerpo.contains("mutation") && (self.suele.contains(a.as_str()) || busca())
    }

    /// Lo pide lo que se ha tocado: un guion, o irse a otra página por algo que no es su enlace.
    fn lo_pide_un_toque(&self, url: &Url, como: &Como<'_>) -> bool {
        let se_va = como.principal
            && self.tras == Tras::Otro
            && self.enlace.as_deref() != Some(url.as_str());
        let guion = !como.principal
            && como.quien == Quien::Alguien
            && ["Fetch", "XHR", "Script", "Other"].contains(&como.clase);
        como.del_toque && como.en.is_some() && (se_va || guion)
    }

    fn no_lleva_nada_suyo(&self, pide: &Pide) -> bool {
        self.escrito.lleva(pide).is_empty() && self.escrito.leer(pide).1
    }

    fn guardar(&mut self, url: &Url, traido: &Traido) {
        if self.mide_lo_guardado + traido.cuerpo.len() <= MAX_GUARDADO {
            self.mide_lo_guardado += traido.cuerpo.len();
            self.guardado.insert(url.to_string(), traido.clone());
        }
    }

    /// Lo que se aprende de lo que manda un servidor.
    fn conocer(&mut self, traido: &Traido) {
        for (n, v) in &traido.cabeceras {
            if n.eq_ignore_ascii_case("set-cookie") {
                self.escrito.de_un_servidor(v);
            }
        }
        let clase = traido.dice("content-type").unwrap_or("text/html");
        if ["html", "json", "javascript"]
            .iter()
            .any(|c| clase.contains(c))
        {
            let texto = String::from_utf8_lossy(&traido.cuerpo);
            self.escrito.conocer(&texto);
            if self.escrito.hay() && self.limpio() && clase.contains("html") {
                self.declarado
                    .push_str(&texto.replace("&amp;", "&").replace('\'', "\""));
            }
        }
    }

    fn bajada(&mut self, url: &Url, documento: Option<Documento>) {
        if self.bajadas.len() < MAX_BAJADAS {
            self.bajadas.push(Bajada {
                direccion: url.to_string(),
                documento,
            });
        }
    }

    fn parar(&mut self, sesion: &str, datos: &Value, pide: Pide, del_toque: bool) -> bool {
        if self.paradas.len() >= MAX_PARADAS {
            return false;
        }
        let (datos_suyos, entera) = self.escrito.leer(&pide);
        self.siguiente += 1;
        self.paradas.push(Parada {
            sesion: sesion.to_owned(),
            id: de_texto(&datos["requestId"]),
            red: de_texto(&datos["networkId"]),
            salida: Salida {
                numero: self.siguiente,
                metodo: pide.metodo.clone(),
                sitio: direccion::de_origen(&pide.url.origin().ascii_serialization())
                    .unwrap_or_default(),
                direccion: pide.url.to_string(),
                datos: datos_suyos,
                entera,
                del_toque,
            },
            pide,
        });
        true
    }
}

/// Una web abierta en segundo plano. Al soltarla se cierra todo, y de lo escrito no queda nada.
pub struct Mesa {
    d: Arc<Dentro>,
    bucle: AbortHandle,
}

impl std::fmt::Debug for Mesa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mesa")
    }
}

impl Drop for Mesa {
    fn drop(&mut self) {
        self.bucle.abort();
    }
}

struct Dentro {
    blood: Blood,
    contexto: String,
    red: Arc<dyn Recadero>,
    criba: Criba,
    idiomas: String,
    estado: Mutex<Estado>,
    /// Lo que la persona ha dejado salir.
    salen: mpsc::UnboundedSender<(Parada, oneshot::Sender<Result<(), Falla>>)>,
}

/// Algo que ha llegado: para quién, de qué, y a quién se le dice.
struct Llega {
    sesion: String,
    id: String,
    url: Url,
    solo_pide: bool,
    principal: bool,
    del_toque: bool,
    traido: Result<Traido, SinTraer>,
    avisa: Option<oneshot::Sender<Result<(), Falla>>>,
}

type Salen = mpsc::UnboundedReceiver<(Parada, oneshot::Sender<Result<(), Falla>>)>;

impl Mesa {
    /// Abre esa dirección. Si lleva a otra web no se va: queda en [`Self::parado`].
    ///
    /// # Errors
    /// Si no arranca o la web no contesta.
    pub async fn abrir(
        con: &Con,
        criba: Criba,
        red: &dyn Trae,
        donde: &str,
    ) -> Result<Self, SinLeer> {
        let donde = lectura::vale(donde)?;
        let red = red
            .empezar()
            .ok_or(SinLeer::NoPuede("no hay por dónde salir"))?;
        let no = |_: Mudo| SinLeer::NoPuede("no contesta");
        let blood = Blood::arrancar(&con.programa, con.letras.as_deref(), &con.idioma)
            .map_err(|_| SinLeer::NoPuede("no arranca"))?;
        let sucesos = blood.escuchar();
        let suyo = json!({"disposeOnDetach": true});
        let suyo = blood
            .pedir("Target.createBrowserContext", "", &suyo)
            .await
            .map_err(no)?;
        let contexto = de_texto(&suyo["browserContextId"]);
        let (salen, saldran) = mpsc::unbounded_channel();
        let d = Arc::new(Dentro {
            blood,
            contexto: contexto.clone(),
            red,
            criba,
            idiomas: format!("{},en;q=0.5", con.idioma),
            estado: Mutex::default(),
            salen,
        });
        d.estado().permitidas.insert(sitio(&donde));
        let bucle = tokio::spawn(atender(d.clone(), sucesos, saldran)).abort_handle();
        let mesa = Self { d, bucle };
        let d = &mesa.d;
        // Las pestañas nuevas llegan paradas: así no pide nada ninguna sin que se vea.
        let engancha = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
        d.blood
            .pedir("Target.setAutoAttach", "", &engancha)
            .await
            .map_err(no)?;
        let nueva = json!({"url": "about:blank", "browserContextId": contexto});
        d.blood
            .pedir("Target.createTarget", "", &nueva)
            .await
            .map_err(no)?;
        let sesion = d
            .esperar_a(LLEGAR, |e| e.la_de_ahora().map(|p| p.sesion.clone()))
            .await;
        let sesion = sesion.ok_or(SinLeer::NoPuede("no abre ninguna página"))?;
        d.blood
            .mandar("Page.navigate", &sesion, &json!({"url": donde.as_str()}));
        let llega = |e: &Estado| {
            let hay = e
                .la_de_ahora()
                .is_some_and(|p| p.servida.is_some() || p.puerta.is_some());
            (hay || e.vetada || !e.paradas.is_empty() || !e.bajadas.is_empty()).then_some(())
        };
        if d.esperar_a(LLEGAR, llega).await.is_none() {
            return Err(SinLeer::NoPuede("no contesta la web"));
        }
        d.asentarse().await;
        if d.estado().vetada {
            return Err(SinLeer::NoPuede("no se abre"));
        }
        Ok(mesa)
    }

    /// Lo que se puede usar ahora, también dentro de los marcos de otras webs que estén a la vista.
    ///
    /// # Errors
    /// Si no contesta.
    pub async fn mirar(&self) -> Result<Ahora, Falla> {
        let vuelta = self.d.vuelta();
        match self.mirar_una_vez().await {
            Err(Falla::NoContesta) if self.d.cambiada(vuelta) => self.mirar_una_vez().await,
            dicho => dicho,
        }
    }

    /// Si la página se va mientras se mira, no contesta: hay que mirar la que llega.
    async fn mirar_una_vez(&self) -> Result<Ahora, Falla> {
        self.d.asentarse().await;
        let (sesion, marco, vuelta, direccion, puerta) = {
            let estado = self.d.estado();
            if estado.vetada {
                return Err(Falla::NoSeAbre);
            }
            let p = estado.la_de_ahora().ok_or(Falla::NoContesta)?;
            let donde = p.servida.as_ref().map(Url::to_string).unwrap_or_default();
            (p.sesion.clone(), p.marco.clone(), p.vuelta, donde, p.puerta)
        };
        if direccion.is_empty() {
            let mirada = Mirada {
                puerta,
                ..Mirada::default()
            };
            return Ok(Ahora { mirada, direccion });
        }
        let titulo = self.d.en(&sesion, &marco, "document.title").await?;
        if trafico::vetada("", titulo.as_str().unwrap_or_default()) {
            self.d.estado().vetada = true;
            return Err(Falla::NoSeAbre);
        }
        let mira = format!("undaload.elementos({vuelta})");
        let dicho = self.d.en(&sesion, &marco, &mira).await?;
        let (mut mirada, _) = pagina::mirada_de(dicho).ok_or(Falla::NoContesta)?;
        self.d
            .mirar_los_marcos(&sesion, &marco, vuelta, &mut mirada)
            .await;
        mirada.puerta = mirada.puerta.or(puerta);
        let mut estado = self.d.estado();
        if !estado.escrito.hay() {
            let lleva = mirada.mandos.iter().map(|m| &m.crudo.lleva);
            let imanes: Vec<String> = lleva.filter(|l| es_iman(l)).cloned().collect();
            estado.imanes.extend(imanes);
        }
        if estado.limpio() {
            let enlaces = mirada
                .mandos
                .iter()
                .map(|m| sin_ancla(m.crudo.lleva.clone()));
            estado.vistos.extend(enlaces.filter(|l| !l.is_empty()));
        }
        Ok(Ahora { mirada, direccion })
    }

    /// Lo que se lee, y lo de los marcos de otras webs que se vean, cada uno con su sitio.
    ///
    /// # Errors
    /// Si no contesta.
    pub async fn leer(&self) -> Result<Vec<Leida>, Falla> {
        let vuelta = self.d.vuelta();
        match self.leer_una_vez().await {
            Err(Falla::NoContesta) if self.d.cambiada(vuelta) => self.leer_una_vez().await,
            dicho => dicho,
        }
    }

    async fn leer_una_vez(&self) -> Result<Vec<Leida>, Falla> {
        self.d.asentarse().await;
        if self.d.estado().vetada {
            return Err(Falla::NoSeAbre);
        }
        let (sesion, marco) = self.d.donde()?;
        let mut leidas = Vec::new();
        if let Some(l) = self.d.leer_en(&sesion, &marco).await? {
            leidas.push(l);
        }
        for m in self.d.marcos_a_la_vista(&sesion, &marco).await {
            if let Ok(Some(l)) = self.d.leer_en(&sesion, &m).await {
                leidas.push(l);
            }
        }
        Ok(leidas)
    }

    /// Lo que se puede bajar de la página, y si lleva un vídeo.
    ///
    /// # Errors
    /// Si no contesta.
    pub async fn cosas(&self) -> Result<Cosas, Falla> {
        let (sesion, marco) = self.d.donde()?;
        let dicho = self.d.en(&sesion, &marco, "undaload.cosas()").await?;
        let mut hay: Cosas = serde_json::from_value(dicho).map_err(|_| Falla::NoContesta)?;
        // Lo abre el reproductor y no Blood: con algo suyo escrito, la página puede haberlo puesto en la dirección.
        if self.d.estado().escrito.hay() {
            hay.cosas.clear();
        }
        let titulo = &hay.titulo;
        hay.cosas
            .retain(|c| !trafico::vetada(&c.url, &format!("{} {titulo}", c.nombre)));
        Ok(hay)
    }

    /// Lo pulsa, si sigue como se enseñó.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn pulsar(&self, sobre: &Elemento) -> Result<(), Falla> {
        let lleva = &sobre.crudo.lleva;
        if es_iman(lleva) {
            let mut estado = self.d.estado();
            // No lo abre Blood, así que no se para: uno puesto después de escribir puede llevar lo escrito dentro.
            if estado.escrito.hay()
                && !estado.imanes.contains(lleva)
                && !estado.declarado.contains(&format!("\"{lleva}\""))
            {
                return Err(Falla::NoSeDeja);
            }
            estado.bajadas.push(Bajada {
                direccion: lleva.clone(),
                documento: None,
            });
            return Ok(());
        }
        self.d.tocando(Some(lleva.clone()), self.tras(sobre));
        self.hacer(sobre, |n, era| format!("undaload.pulsar({n}, {era})"))
            .await
    }

    /// Va a donde lleva un enlace, sin pulsarlo: lo que la web tenga programado en él no corre.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn ir(&self, sobre: &Elemento) -> Result<(), Falla> {
        self.d
            .tocando(Some(sobre.crudo.lleva.clone()), Tras::Enlace);
        self.hacer(sobre, |n, era| format!("undaload.ir({n}, {era})"))
            .await
    }

    /// Lo escribe, o lo elige en una lista.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn rellenar(&self, sobre: &Elemento, texto: &str, de: De) -> Result<(), Falla> {
        if trafico::vetada("", texto) {
            return Err(Falla::NoSeAbre);
        }
        match de {
            De::Buscar => {
                let mut estado = self.d.estado();
                estado.buscado.push(texto.trim().to_lowercase());
                // Si luego sale con algo suyo, se sabe de dónde viene.
                estado.escrito.conocer(&format!("\"{texto}\""));
            }
            De::Suyo => {
                self.conocer_la_pagina().await?;
                // Una fecha queda como la quiere su campo, y así es como sale.
                let (sesion, marco) = self.d.el_suyo(sobre)?;
                let guion = format!("undaload.pondra({}, {})", sobre.asa.n, json!(texto));
                let pone = self.d.en(&sesion, &marco, &guion).await?;
                // Antes de escribir: la página puede mandarlo con la primera letra.
                let escrito = &mut self.d.estado().escrito;
                escrito.apuntar(texto);
                if let Some(pone) = pone.as_str().filter(|p| *p != texto) {
                    escrito.apuntar(pone);
                }
            }
        }
        // De lo elegido en una lista suele depender la siguiente: se pregunta si quiere pedirla.
        if de == De::Buscar || sobre.mando() == pagina::Mando::Lista {
            let tras = if de == De::Buscar {
                Tras::Buscador
            } else {
                Tras::Otro
            };
            self.d.tocando(None, tras);
        }
        let texto = json!(texto);
        self.hacer(sobre, |n, era| {
            format!("undaload.rellenar({n}, {era}, {texto})")
        })
        .await
    }

    /// Pone en un campo de archivo ese, con sus bytes: la página no ve ninguna ruta de este Mac, y Blood tampoco.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn subir(&self, sobre: &Elemento, nombre: &str, que: &[u8]) -> Result<(), Falla> {
        self.conocer_la_pagina().await?;
        self.d.estado().escrito.apuntar_archivo(nombre, que);
        self.d.tocando(None, Tras::Otro);
        let (sesion, marco) = self.d.el_suyo(sobre)?;
        let suyo = json!({"nombre": nombre, "bytes": STANDARD.encode(que)});
        let (n, era) = (sobre.asa.n, json!(sobre.crudo));
        let guion = format!("undaload.subir({n}, {era}, {suyo})");
        let dicho = self.d.en(&sesion, &marco, &guion).await?;
        self.d.asentarse().await;
        quedo(&dicho)
    }

    /// Le da a una tecla estando en ese mando. Contesta si la página quería mandar algo con ella; no se le deja.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn tecla(&self, sobre: &Elemento, cual: Tecla) -> Result<bool, Falla> {
        self.d.estado().probando = Some(false);
        let cual = cual.dicha();
        let fin = self
            .hacer(sobre, |n, era| {
                format!("undaload.probar({n}, {era}, \"{cual}\")")
            })
            .await;
        let quiso = self.d.estado().probando.take().unwrap_or(true);
        fin.map(|()| quiso)
    }

    /// Le da a Intro en un buscador en el que sigue escrito eso. Lo que salga se para como al pulsar un botón.
    ///
    /// # Errors
    /// Por qué no. Con algo de la persona escrito, tampoco.
    pub async fn intro(&self, sobre: &Elemento, escrito: &str) -> Result<(), Falla> {
        if self.d.estado().escrito.hay() {
            return Err(Falla::NoSeDeja);
        }
        self.d.tocando(None, Tras::Buscador);
        let escrito = json!(escrito);
        self.hacer(sobre, |n, era| {
            format!("undaload.intro({n}, {era}, {escrito})")
        })
        .await
    }

    /// Lo que tiene alrededor, con él ya a la vista. Se pide justo antes de pulsarlo.
    ///
    /// # Errors
    /// Si ya no está, ha cambiado o está tapado.
    pub async fn de_cerca(&self, sobre: &Elemento) -> Result<Cerca, Falla> {
        let (sesion, marco) = self.d.el_suyo(sobre)?;
        let (n, era) = (sobre.asa.n, json!(sobre.crudo));
        let guion = format!("undaload.deCerca({n}, {era})");
        let dicho = self.d.en(&sesion, &marco, &guion).await?;
        serde_json::from_value(dicho).map_err(|_| Falla::NoSeDeja)
    }

    /// ¿Hay algo suyo escrito en esta tarea? Lo buscado no cuenta.
    #[must_use]
    pub fn hay_algo_suyo(&self) -> bool {
        self.d.estado().escrito.hay()
    }

    /// ¿Se ha tirado algo suyo que la página quería mandar al tocarla? No ha llegado a nadie, diga lo que diga ella.
    #[must_use]
    pub fn ha_tirado_algo_suyo(&self) -> bool {
        self.d.estado().tirado
    }

    /// Qué es lo que se pulsa: un enlace a otra página, el botón de lo que se acaba de buscar, u otra cosa.
    fn tras(&self, sobre: &Elemento) -> Tras {
        let estado = self.d.estado();
        let aqui = estado.la_de_ahora().and_then(|p| p.servida.clone());
        let aqui = aqui.map(|u| sin_ancla(u.into()));
        let lleva = sin_ancla(sobre.crudo.lleva.clone());
        let compromete = Url::parse(&lleva).is_ok_and(|u| compromete(&u));
        // Uno que lleva a votar o a apuntarla se puede abrir, pero la que llega no hace nada por su cuenta.
        if lleva.starts_with("http") && Some(lleva) != aqui && !compromete {
            Tras::Enlace
        } else if sobre.crudo.envia == "trae" && !estado.buscado.is_empty() && !estado.escrito.hay()
        {
            Tras::Buscador
        } else {
            Tras::Otro
        }
    }

    /// Corre la página, o la lista en la que está ese mando. Contesta si quedaba algo.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn mover(&self, sobre: Option<&Elemento>, hacia: Hacia) -> Result<bool, Falla> {
        let hacia = match hacia {
            Hacia::Abajo => "abajo",
            Hacia::Arriba => "arriba",
            Hacia::Final => "final",
        };
        let (sesion, marco) = match sobre {
            Some(e) => self.d.el_suyo(e)?,
            None => self.d.donde()?,
        };
        let n = sobre.map_or(-1, |e| i64::from(e.asa.n));
        let guion = format!("undaload.mover({n}, \"{hacia}\")");
        let dicho = self.d.en(&sesion, &marco, &guion).await?;
        match quedo(&dicho) {
            Ok(()) => Ok(true),
            Err(Falla::NoQueda) => Ok(false),
            Err(otra) => Err(otra),
        }
    }

    /// Pasa por encima, con el ratón de verdad: hay menús que solo se abren así.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn pasar_por(&self, sobre: &Elemento) -> Result<(), Falla> {
        let (sesion, en) = self.donde_esta(sobre).await?;
        self.d.tocando(None, Tras::Otro);
        self.raton(&sesion, "mouseMoved", en, false).await?;
        self.d.asentarse().await;
        Ok(())
    }

    /// Lo arrastra hasta el otro.
    ///
    /// # Errors
    /// Por qué no.
    pub async fn arrastrar(&self, de: &Elemento, a: &Elemento) -> Result<(), Falla> {
        const PASOS: u32 = 8;
        // Al señalar el segundo se puede correr la página: el primero se busca después.
        self.donde_esta(a).await?;
        let (sesion, [x, y]) = self.donde_esta(de).await?;
        let (_, [hx, hy]) = self.donde_esta(a).await?;
        let (_, otra_vez) = self.donde_esta(de).await?;
        if otra_vez != [x, y] {
            return Err(Falla::NoSeDeja);
        }
        self.d.tocando(None, Tras::Otro);
        self.raton(&sesion, "mouseMoved", [x, y], false).await?;
        self.raton(&sesion, "mousePressed", [x, y], true).await?;
        for i in 1..=PASOS {
            let va = f64::from(i) / f64::from(PASOS);
            let en = [x + (hx - x) * va, y + (hy - y) * va];
            self.raton(&sesion, "mouseMoved", en, true).await?;
        }
        self.raton(&sesion, "mouseReleased", [hx, hy], false)
            .await?;
        self.d.asentarse().await;
        Ok(())
    }

    /// Vuelve a la página de antes.
    ///
    /// # Errors
    /// Si no la hay.
    pub async fn volver(&self) -> Result<(), Falla> {
        let (sesion, _) = self.d.donde()?;
        let hay = self
            .d
            .pedir("Page.getNavigationHistory", &sesion, &json!({}))
            .await?;
        let antes = hay["currentIndex"].as_u64().and_then(|i| i.checked_sub(1));
        let antes = antes.and_then(|i| hay["entries"].get(usize::try_from(i).ok()?));
        let suya = antes.filter(|e| e["url"].as_str().is_some_and(|u| u.starts_with("http")));
        let Some(suya) = suya else {
            // En una pestaña que se abrió sola, la de antes es la otra.
            return self.d.cerrar_la_de_ahora();
        };
        self.d
            .tocando(suya["url"].as_str().map(str::to_owned), Tras::Enlace);
        let a = json!({"entryId": suya["id"]});
        self.d
            .pedir("Page.navigateToHistoryEntry", &sesion, &a)
            .await?;
        self.d.asentarse().await;
        Ok(())
    }

    /// Vuelve a cargar la que hay. Lo que estuviera parado se tira.
    ///
    /// # Errors
    /// Si no contesta.
    pub async fn recargar(&self) -> Result<(), Falla> {
        let (sesion, _) = self.d.donde()?;
        self.d.tirar(|_| true);
        {
            let mut estado = self.d.estado();
            estado.toque = None;
            let servida = estado.la_de_ahora().and_then(|p| p.servida.as_ref());
            estado.enlace = servida.map(Url::to_string);
            // Lo que se vea hasta que llegue es lo de antes.
            let actual = estado.actual;
            if let Some(p) = estado.pestanas.get_mut(actual) {
                p.llegando = true;
            }
        }
        self.d.pedir("Page.reload", &sesion, &json!({})).await?;
        self.d.asentarse().await;
        Ok(())
    }

    /// Lo que está parado, si hay algo: lo más antiguo, y delante lo que venga de un toque. Es lo mismo hasta que se conteste.
    #[must_use]
    pub fn parado(&self) -> Option<Salida> {
        let mut estado = self.d.estado();
        let ya = estado.ensenada;
        let suya = estado.paradas.iter().find(|p| Some(p.salida.numero) == ya);
        let suya = suya
            .or_else(|| estado.paradas.iter().find(|p| p.salida.del_toque))
            .or_else(|| estado.paradas.first())
            .map(|p| p.salida.clone());
        estado.ensenada = suya.as_ref().map(|s| s.numero);
        suya
    }

    /// Deja salir eso, una sola vez y sin repetirlo, o lo tira. Bien es que la web ha contestado.
    ///
    /// # Errors
    /// [`Falla::NoSeDeja`] si ya no está o no ha llegado a salir; [`Falla::NoSeSabe`] si se ha cortado después.
    pub async fn dejar_salir(&self, numero: u64, si: bool) -> Result<(), Falla> {
        let parada = {
            let mut estado = self.d.estado();
            estado.ensenada = None;
            let i = estado
                .paradas
                .iter()
                .position(|p| p.salida.numero == numero);
            let parada = estado.paradas.remove(i.ok_or(Falla::NoSeDeja)?);
            if si {
                let cuantos = estado.escrito.cuantos();
                estado.con_si.insert(sitio(&parada.pide.url), cuantos);
                estado.dejadas.insert(parada.red.clone());
                if parada.pide.principal {
                    estado.permitidas.insert(sitio(&parada.pide.url));
                }
                estado.toque = Some(Instant::now());
            }
            parada
        };
        if !si {
            trafico::negar(&self.d.blood, &parada.sesion, &parada.id, "BlockedByClient");
            return Ok(());
        }
        let (avisa, oye) = oneshot::channel();
        let _ = self.d.salen.send((parada, avisa));
        let fin = oye.await.unwrap_or(Err(Falla::NoSeSabe));
        self.d.asentarse().await;
        fin
    }

    /// Los archivos que ha dado la web desde la última vez que se preguntó.
    #[must_use]
    pub fn bajadas(&self) -> Vec<Bajada> {
        std::mem::take(&mut self.d.estado().bajadas)
    }

    /// Una foto de lo que se vería en la ventana, en PNG.
    ///
    /// # Errors
    /// Si no contesta.
    pub async fn foto(&self) -> Result<Vec<u8>, Falla> {
        let (sesion, _) = self.d.donde()?;
        let como = json!({"format": "png"});
        let dicho = self
            .d
            .pedir("Page.captureScreenshot", &sesion, &como)
            .await?;
        STANDARD
            .decode(dicho["data"].as_str().unwrap_or_default())
            .map_err(|_| Falla::NoContesta)
    }

    async fn conocer_la_pagina(&self) -> Result<(), Falla> {
        /// Cómo está hecha, y lo que tiene puesto en cada campo.
        const TODO: &str = "document.documentElement.outerHTML + [...document.querySelectorAll('input,select,textarea')]\
             .map((e) => `\\n\"${e.value}\"`).join('')";
        if self.d.estado().limpio() {
            let (sesion, marco) = self.d.donde()?;
            let html = self.d.en(&sesion, &marco, TODO).await?;
            self.d
                .estado()
                .escrito
                .conocer(html.as_str().unwrap_or_default());
        }
        Ok(())
    }

    async fn hacer(
        &self,
        sobre: &Elemento,
        guion: impl FnOnce(u32, &Value) -> String,
    ) -> Result<(), Falla> {
        let (sesion, marco) = self.d.el_suyo(sobre)?;
        let guion = guion(sobre.asa.n, &json!(sobre.crudo));
        let dicho = self.d.en(&sesion, &marco, &guion).await;
        self.d.asentarse().await;
        match dicho {
            Ok(dicho) => quedo(&dicho),
            // Se ha ido de la página al hacerlo, y con ella la respuesta.
            Err(Falla::NoContesta) if self.d.blood.vive() && self.d.cambiada(sobre.asa.vuelta) => {
                Ok(())
            }
            Err(otra) => Err(otra),
        }
    }

    /// El centro de un mando en la ventana, con su marco sumado, si sigue siendo el mismo y nada lo tapa.
    async fn donde_esta(&self, sobre: &Elemento) -> Result<(String, [f64; 2]), Falla> {
        let (sesion, marco) = self.d.el_suyo(sobre)?;
        let guion = format!("undaload.senalar({})", sobre.asa.n);
        let suyo = self.d.en(&sesion, &marco, &guion).await?;
        let suyo: Option<[f64; 4]> = serde_json::from_value(suyo).ok();
        let [mut x, mut y, ancho, alto] = suyo.ok_or(Falla::NoSeDeja)?;
        let (_, principal) = self.d.donde()?;
        if marco != principal {
            let sitios = self.d.sitios_de(&sesion, &principal, &[marco]).await;
            let [mx, my, ..] = sitios.first().copied().flatten().ok_or(Falla::NoSeDeja)?;
            (x, y) = (x + mx, y + my);
        }
        Ok((sesion, [x + ancho / 2.0, y + alto / 2.0]))
    }

    async fn raton(
        &self,
        sesion: &str,
        que: &str,
        [x, y]: [f64; 2],
        apretado: bool,
    ) -> Result<(), Falla> {
        let boton = if que == "mouseMoved" && !apretado {
            "none"
        } else {
            "left"
        };
        let suyo = json!({
            "type": que, "x": x, "y": y, "button": boton, "buttons": u8::from(apretado),
            "clickCount": u8::from(que != "mouseMoved"),
        });
        self.d
            .pedir("Input.dispatchMouseEvent", sesion, &suyo)
            .await?;
        Ok(())
    }
}

/// Lo de detrás de la almohadilla no se pide.
fn sin_ancla(mut enlace: String) -> String {
    enlace.truncate(enlace.find('#').unwrap_or(enlace.len()));
    enlace
}

/// Lo que dice el guion de cómo ha quedado.
fn quedo(dicho: &Value) -> Result<(), Falla> {
    match serde_json::from_value(dicho.clone()) {
        Ok(Hecho::Hecho) => Ok(()),
        Ok(Hecho::NoHaQuedado) => Err(Falla::NoQueda),
        Ok(_) => Err(Falla::NoSeDeja),
        Err(_) => Err(Falla::NoContesta),
    }
}

impl Dentro {
    fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn pedir(&self, que: &str, sesion: &str, con: &Value) -> Result<Value, Falla> {
        let suyo = self.blood.pedir(que, sesion, con);
        Ok(tokio::time::timeout(CONTESTAR, suyo)
            .await
            .map_err(|_| Falla::NoContesta)??)
    }

    /// Lo que sigue es por algo que hemos hecho nosotros. `lleva`, si es un enlace.
    fn tocando(&self, lleva: Option<String>, tras: Tras) {
        let mut estado = self.estado();
        estado.toque = Some(Instant::now());
        estado.enlace = lleva.map(sin_ancla);
        let actual = estado.actual;
        if let Some(p) = estado.pestanas.get_mut(actual) {
            p.movida = Instant::now();
        }
        estado.vivos = estado.documentos.values().cloned().collect();
        estado.tras = tras;
    }

    fn donde(&self) -> Result<(String, String), Falla> {
        let estado = self.estado();
        let p = estado.la_de_ahora().ok_or(Falla::NoContesta)?;
        Ok((p.sesion.clone(), p.marco.clone()))
    }

    fn vuelta(&self) -> u64 {
        self.estado().la_de_ahora().map_or(0, |p| p.vuelta)
    }

    fn cambiada(&self, vuelta: u64) -> bool {
        self.estado()
            .la_de_ahora()
            .is_none_or(|p| p.vuelta != vuelta)
    }

    /// La sesión y el marco de un mando, si la página en la que se vio sigue puesta.
    fn el_suyo(&self, sobre: &Elemento) -> Result<(String, String), Falla> {
        let estado = self.estado();
        let p = estado.la_de_ahora().ok_or(Falla::NoContesta)?;
        if p.vuelta != sobre.asa.vuelta {
            return Err(Falla::NoSeDeja);
        }
        if sobre.marco.is_empty() {
            return Ok((p.sesion.clone(), p.marco.clone()));
        }
        let suyo = p.en_marco.get(&sobre.asa.n).ok_or(Falla::NoSeDeja)?;
        Ok((p.sesion.clone(), suyo.clone()))
    }

    /// Corre algo en nuestro mundo de ese marco: la página no lo ve ni puede cambiarlo.
    async fn en(&self, sesion: &str, marco: &str, guion: &str) -> Result<Value, Falla> {
        let mundo = json!({"frameId": marco, "worldName": "undaload"});
        let mundo = self
            .pedir("Page.createIsolatedWorld", sesion, &mundo)
            .await?;
        let mundo = &mundo["executionContextId"];
        // Es el mismo mientras dure el documento, y poner el guion otra vez no hace nada.
        self.pedir(
            "Runtime.evaluate",
            sesion,
            &json!({"expression": GUION, "contextId": mundo}),
        )
        .await?;
        let con = json!({
            "expression": guion, "contextId": mundo, "returnByValue": true, "awaitPromise": true,
            "userGesture": true,
        });
        let mut dicho = self.pedir("Runtime.evaluate", sesion, &con).await?;
        if dicho.get("exceptionDetails").is_some() {
            return Err(Falla::NoContesta);
        }
        Ok(dicho["result"]["value"].take())
    }

    async fn leer_en(&self, sesion: &str, marco: &str) -> Result<Option<Leida>, Falla> {
        let dicho = self.en(sesion, marco, "undaload.texto()").await?;
        // Lo que la web ha aislado no es de ningún sitio.
        let origen = dicho["origen"].as_str().unwrap_or_default();
        Ok(direccion::de_origen(origen).map(|sitio| Leida {
            sitio,
            titulo: de_texto(&dicho["titulo"]),
            texto: de_texto(&dicho["texto"]),
        }))
    }

    /// Los marcos a los que no se llega desde la página: los de otra web y los que ella ha aislado.
    async fn marcos(&self, sesion: &str, principal: &str) -> Vec<String> {
        let Ok(arbol) = self.pedir("Page.getFrameTree", sesion, &json!({})).await else {
            return Vec::new();
        };
        let raiz = &arbol["frameTree"];
        let suyo = &raiz["frame"]["securityOrigin"];
        let hijos = raiz["childFrames"].as_array().into_iter().flatten();
        hijos
            .map(|h| &h["frame"])
            .filter(|f| f["securityOrigin"] != *suyo && f["id"] != json!(principal))
            .map(|f| de_texto(&f["id"]))
            .take(MAX_MARCOS)
            .collect()
    }

    /// Dónde se ve cada uno. Nada del que no se ve: la persona tampoco lo tendría delante.
    async fn sitios_de(
        &self,
        sesion: &str,
        principal: &str,
        marcos: &[String],
    ) -> Vec<Option<[f64; 4]>> {
        /// La seña la inventa el marco en nuestro mundo, donde la página no la ve.
        const SENA: &str = "(globalThis.sena ??= crypto.randomUUID().toUpperCase(), undaload.presentarse(sena), sena)";
        // Quien las oye es el de la página, y tiene que estar puesto antes.
        if self.en(sesion, principal, "1").await.is_err() {
            return Vec::new();
        }
        let mut senas = Vec::with_capacity(marcos.len());
        for m in marcos {
            let sena = self.en(sesion, m, SENA).await;
            senas.push(sena.as_ref().map(de_texto).unwrap_or_default());
        }
        let dicho = self
            .en(
                sesion,
                principal,
                &format!("undaload.marcos({})", json!(senas)),
            )
            .await;
        dicho
            .ok()
            .and_then(|d| serde_json::from_value(d).ok())
            .unwrap_or_default()
    }

    async fn marcos_a_la_vista(&self, sesion: &str, principal: &str) -> Vec<String> {
        let marcos = self.marcos(sesion, principal).await;
        if marcos.is_empty() {
            return marcos;
        }
        let sitios = self.sitios_de(sesion, principal, &marcos).await;
        let ven = marcos.into_iter().zip(sitios);
        ven.filter_map(|(m, donde)| donde.map(|_| m)).collect()
    }

    /// Añade lo que hay en los marcos a los que no se llega desde la página, diciendo de quién es cada cosa.
    async fn mirar_los_marcos(
        &self,
        sesion: &str,
        principal: &str,
        vuelta: u64,
        mirada: &mut Mirada,
    ) {
        let mira = format!("undaload.elementos({vuelta})");
        let mut en_marco = HashMap::new();
        for (i, marco) in (1..).zip(self.marcos_a_la_vista(sesion, principal).await) {
            let Ok(dicho) = self.en(sesion, &marco, &mira).await else {
                continue;
            };
            let Some((suya, aislado)) = pagina::mirada_de(dicho) else {
                continue;
            };
            let de = match aislado {
                None => suya.sitio,
                Some(de) if de.is_empty() => pagina::aislar(i, &mirada.sitio),
                Some(de) => pagina::aislar(i, &de),
            };
            for mut e in suya.mandos {
                en_marco.insert(e.asa.n, marco.clone());
                e.marco.clone_from(&de);
                mirada.mandos.push(e);
            }
        }
        if let Some(p) = self.estado().pestana(sesion) {
            p.en_marco = en_marco;
        }
    }

    /// Espera a que se cumpla eso, hasta ese plazo.
    async fn esperar_a<T>(&self, plazo: Duration, ya: impl Fn(&Estado) -> Option<T>) -> Option<T> {
        let hasta = Instant::now() + plazo;
        loop {
            let hay = ya(&self.estado());
            if hay.is_some() || Instant::now() >= hasta || !self.blood.vive() {
                return hay;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Hasta que la página deja de moverse, o hay algo parado que contestar.
    async fn asentarse(&self) {
        let quieta = |e: &Estado| {
            let p = e.la_de_ahora()?;
            let nada = p.trayendo == 0 && !p.llegando && p.movida.elapsed() >= QUIETA;
            (nada || e.paradas.iter().any(|p| p.salida.del_toque)).then_some(())
        };
        if self.esperar_a(ASENTARSE, quieta).await.is_none() {
            // Que no acabe de llegar lo demás no quita que ya esté. Si lo que falta es la página, se le espera.
            let puesta = |e: &Estado| (!e.la_de_ahora()?.llegando).then_some(());
            self.esperar_a(LLEGAR, puesta).await;
        }
        // La que se abrió para algo que era un archivo, o a lo que se ha dicho que no, se queda en blanco.
        let vacia = |e: &Estado| {
            let sin_nada = |p: &Pestana| p.servida.is_none() && !p.llegando && p.trayendo == 0;
            e.actual > 0 && e.paradas.is_empty() && e.la_de_ahora().is_some_and(sin_nada)
        };
        while vacia(&self.estado()) && self.cerrar_la_de_ahora().is_ok() {}
    }

    fn cerrar_la_de_ahora(&self) -> Result<(), Falla> {
        let mut estado = self.estado();
        if estado.actual == 0 {
            return Err(Falla::NoSeDeja);
        }
        let i = estado.actual;
        let suya = estado.pestanas.remove(i);
        estado.actual = i - 1;
        estado.paradas.retain(|p| p.sesion != suya.sesion);
        self.blood
            .mandar("Target.closeTarget", "", &json!({"targetId": suya.marco}));
        Ok(())
    }

    /// Tira lo que esté parado y cumpla eso.
    fn tirar(&self, cual: impl Fn(&Parada) -> bool) {
        let mut estado = self.estado();
        let (fuera, quedan) = std::mem::take(&mut estado.paradas)
            .into_iter()
            .partition(|p| cual(p));
        estado.paradas = quedan;
        let fuera: Vec<Parada> = fuera;
        for p in fuera {
            trafico::negar(&self.blood, &p.sesion, &p.id, "BlockedByClient");
        }
    }

    // ------------------------------------------------------------------ lo que cuenta Blood

    fn suceso(&self, s: &Suceso) -> Option<Sale> {
        match s.que.as_str() {
            "Fetch.requestPaused" => return self.pide(&s.sesion, &s.datos),
            "Target.attachedToTarget" => self.nueva(&s.datos),
            // Dice de qué documento es cada petición, antes de que se pare.
            "Network.requestWillBeSent" => {
                let mut estado = self.estado();
                if estado.de_quien.len() >= MAX_SIN_PARAR {
                    estado.de_quien.clear();
                }
                let (red, de) = (&s.datos["requestId"], &s.datos["loaderId"]);
                estado.de_quien.insert(de_texto(red), de_texto(de));
            }
            "Page.frameNavigated" => {
                let suyo = &s.datos["frame"];
                let mut estado = self.estado();
                let (marco, documento) = (de_texto(&suyo["id"]), de_texto(&suyo["loaderId"]));
                estado.documentos.insert(marco, documento);
                let p = estado.pestana(&s.sesion)?;
                p.movida = Instant::now();
                if suyo["id"] == json!(p.marco) {
                    p.vuelta += 1;
                    // La que vuelve de la memoria es una de antes, con lo que tuviera a medias.
                    let de_la_red = s.datos["type"] != json!("BackForwardCacheRestore")
                        && suyo["url"].as_str().is_some_and(|u| u.starts_with("http"));
                    p.documento = if de_la_red {
                        de_texto(&suyo["loaderId"])
                    } else {
                        String::new()
                    };
                    p.llegando = false;
                    p.en_marco.clear();
                    // Lo que pedía la de antes ya no lo espera nadie.
                    estado.paradas.retain(|x| x.sesion != s.sesion);
                }
            }
            "Network.loadingFailed" => {
                let suya = de_texto(&s.datos["requestId"]);
                let mut estado = self.estado();
                estado
                    .paradas
                    .retain(|p| p.sesion != s.sesion || p.red != suya);
                if s.datos["type"] == json!("Document")
                    && let Some(p) = estado.pestana(&s.sesion)
                {
                    p.llegando = false;
                }
            }
            // Mientras nadie conteste, sus guiones no siguen. Al irse de una página se le deja; a lo demás, que no.
            "Page.javascriptDialogOpening" => {
                let si = s.datos["type"] == json!("beforeunload");
                self.blood.mandar(
                    "Page.handleJavaScriptDialog",
                    &s.sesion,
                    &json!({"accept": si}),
                );
            }
            _ => {}
        }
        None
    }

    /// Una pestaña nueva, que está parada hasta que se le diga. Solo se queda la que abre un toque nuestro.
    fn nueva(&self, datos: &Value) {
        let (sesion, suya) = (de_texto(&datos["sessionId"]), &datos["targetInfo"]);
        let sigue = || {
            self.blood
                .mandar("Runtime.runIfWaitingForDebugger", &sesion, &json!({}));
        };
        if suya["type"] != json!("page") {
            return sigue();
        }
        let mut estado = self.estado();
        let nuestra = suya["browserContextId"] == json!(self.contexto);
        let la_primera = estado.pestanas.is_empty();
        let cabe = estado.pestanas.len() < MAX_PESTANAS && estado.del_toque();
        if !nuestra || !(la_primera || cabe) {
            self.blood.mandar(
                "Target.closeTarget",
                "",
                &json!({"targetId": suya["targetId"]}),
            );
            return;
        }
        for (que, con) in [
            ("Fetch.enable", json!({"patterns": [{"urlPattern": "*"}]})),
            ("Page.enable", json!({})),
            ("Network.enable", json!({})),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": FOCO}),
            ),
        ] {
            self.blood.mandar(que, &sesion, &con);
        }
        sigue();
        estado.pestanas.push(Pestana {
            sesion,
            marco: de_texto(&suya["targetId"]),
            servida: None,
            vuelta: 0,
            documento: String::new(),
            // La primera está en blanco hasta que se le diga adónde va.
            llegando: !la_primera,
            trayendo: 0,
            pedidas: 0,
            bytes: 0,
            movida: Instant::now(),
            puerta: None,
            en_marco: HashMap::new(),
        });
        estado.actual = estado.pestanas.len() - 1;
    }

    fn pide(&self, sesion: &str, datos: &Value) -> Option<Sale> {
        let id = de_texto(&datos["requestId"]);
        let clase = datos["resourceType"].as_str().unwrap_or_default();
        let mut estado = self.estado();
        let del_toque = estado.del_toque();
        let p = estado.pestana(sesion)?;
        p.movida = Instant::now();
        let principal = clase == "Document" && datos["frameId"] == json!(p.marco);
        if principal {
            p.pedidas = 0;
            p.bytes = 0;
        }
        let en = p.servida.clone();
        // La primera página de una pestaña es la que se ha pedido abrir.
        let del_toque = del_toque || principal && en.is_none();
        let documento = p.documento.clone();
        let cabe = p.pedidas < MAX_PETICIONES && p.bytes < MAX_BYTES;
        p.pedidas += 1;
        let pide = trafico::pide(&datos["request"], &self.idiomas, principal).filter(|_| cabe);
        let Some(pide) = pide else {
            trafico::negar(&self.blood, sesion, &id, "BlockedByClient");
            return None;
        };
        let red = datos["networkId"].as_str().unwrap_or_default();
        let suyo = estado.de_quien.remove(red).unwrap_or_default();
        let como = Como {
            quien: estado.quien(&suyo, &documento, principal, del_toque),
            red,
            clase,
            principal,
            en: en.as_ref(),
            del_toque,
        };
        let se = estado.que_se_hace(&pide, &como, &self.criba);
        match se {
            Se::Niega => trafico::negar(&self.blood, sesion, &id, "BlockedByClient"),
            Se::Cifra => trafico::cifrar(&self.blood, sesion, &id, pide.url),
            Se::Guardado => {
                if let Some(traido) = estado.guardado.get(pide.url.as_str()).cloned() {
                    let de = DeQue {
                        url: &pide.url,
                        principal,
                        del_toque,
                    };
                    self.poner(&mut estado, sesion, &id, &de, &traido);
                }
            }
            Se::Baja => {
                estado.bajada(&pide.url, None);
                trafico::nada(&self.blood, sesion, &id);
            }
            Se::Para => {
                if !estado.parar(sesion, datos, pide, del_toque) {
                    trafico::negar(&self.blood, sesion, &id, "BlockedByClient");
                }
            }
            Se::Trae => {
                let p = estado.pestana(sesion)?;
                p.trayendo += 1;
                p.llegando |= principal;
                return Some(Sale {
                    sesion: sesion.to_owned(),
                    id,
                    pide,
                    del_toque,
                    avisa: None,
                });
            }
        }
        None
    }

    fn llega(&self, llega: Llega) {
        let mut estado = self.estado();
        let Llega {
            sesion,
            id,
            url,
            solo_pide,
            principal,
            del_toque,
            traido,
            avisa,
        } = llega;
        if let Some(p) = estado.pestana(&sesion) {
            p.trayendo = p.trayendo.saturating_sub(1);
            p.movida = Instant::now();
        }
        let fin = match traido {
            Ok(traido) => {
                estado.conocer(&traido);
                // Lo que ella deja salir no se guarda: si se repite, es otro envío, y se pregunta.
                if avisa.is_none()
                    && solo_pide
                    && traido.estado == 200
                    && (!principal || es_pagina(&traido))
                {
                    estado.guardar(&url, &traido);
                }
                let de = DeQue {
                    url: &url,
                    principal,
                    del_toque,
                };
                self.poner(&mut estado, &sesion, &id, &de, &traido);
                Ok(())
            }
            Err(por) => {
                if principal && let Some(p) = estado.pestana(&sesion) {
                    p.llegando = false;
                }
                trafico::negar(&self.blood, &sesion, &id, "ConnectionFailed");
                Err(match por {
                    SinTraer::NoSalio => Falla::NoSeDeja,
                    SinTraer::NoSeSabe => Falla::NoSeSabe,
                })
            }
        };
        if let Some(avisa) = avisa {
            // Quien lo pidió puede haberse ido.
            let _ = avisa.send(fin);
        }
    }

    /// Se lo da a la página. Un archivo no es una página: se apunta, y ella se queda donde estaba.
    fn poner(&self, estado: &mut Estado, sesion: &str, id: &str, de: &DeQue<'_>, traido: &Traido) {
        let url = de.url;
        if de.principal && !(300..400).contains(&traido.estado) {
            let archivo = !es_pagina(traido);
            // Uno que manda la página sola no se le ofrece a nadie.
            if archivo && de.del_toque {
                let documento = es_documento(url, traido) && !traido.cuerpo.is_empty();
                estado.bajada(url, documento.then(|| Documento::de(url, traido)));
            }
            if let Some(p) = estado.pestana(sesion) {
                if archivo {
                    p.llegando = false;
                } else {
                    p.llegando = true;
                    p.servida = Some(url.clone());
                    p.puerta = lectura::puerta_de(traido);
                }
            }
            if archivo {
                return trafico::nada(&self.blood, sesion, id);
            }
        }
        if let Some(p) = estado.pestana(sesion) {
            p.bytes += traido.cuerpo.len();
        }
        trafico::dar(&self.blood, sesion, id, traido);
    }
}

/// ¿Dice esa dirección que pedirla compromete, borra o vota? Por palabras enteras, también pegadas («addToCart»): «/booking» sí, y
/// «/libros-de-la-orden», no.
fn compromete(url: &Url) -> bool {
    const PALABRAS: &[&str] = &[
        "subscribe",
        "unsubscribe",
        "subscription",
        "suscribir",
        "suscripcion",
        "newsletter",
        "signup",
        "join",
        "register",
        "registro",
        "enroll",
        "checkout",
        "cart",
        "carrito",
        "cesta",
        "basket",
        "purchase",
        "buy",
        "comprar",
        "compra",
        "pay",
        "pagar",
        "pago",
        "order",
        "pedido",
        "booking",
        "reservar",
        "reserva",
        "donate",
        "donar",
        "vote",
        "upvote",
        "downvote",
        "votar",
        "voto",
        "like",
        "follow",
        "seguir",
        "delete",
        "remove",
        "borrar",
        "eliminar",
        "confirm",
        "confirmar",
        "accept",
        "aceptar",
    ];
    /// Como nombre de un dato dicen otra cosa: «?order=fecha» ordena.
    const DE_UN_DATO: &[&str] = &["order", "like", "follow", "join"];
    const QUE_HACE: &[&str] = &[
        "action", "accion", "do", "cmd", "op", "task", "event", "method",
    ];
    let palabras = |t: &str| -> Vec<String> {
        let mut sueltas = String::with_capacity(t.len() + 8);
        let mut antes = ' ';
        for c in t.chars() {
            if c.is_uppercase() && antes.is_lowercase() {
                sueltas.push(' ');
            }
            sueltas.push(if c.is_alphanumeric() { c } else { ' ' });
            antes = c;
        }
        sueltas.split_whitespace().map(str::to_lowercase).collect()
    };
    let dice = |t: &str| palabras(t).iter().any(|p| PALABRAS.contains(&p.as_str()));
    dice(url.path())
        || url.query_pairs().any(|(nombre, valor)| {
            let del_nombre =
                |p: &String| PALABRAS.contains(&p.as_str()) && !DE_UN_DATO.contains(&p.as_str());
            palabras(&nombre).iter().any(del_nombre)
                || QUE_HACE.contains(&nombre.to_lowercase().as_str()) && dice(&valor)
        })
}

fn es_iman(lleva: &str) -> bool {
    lleva.starts_with("magnet:") || lleva.starts_with("ed2k:")
}

/// De qué es lo que se le da a una página.
struct DeQue<'a> {
    url: &'a Url,
    principal: bool,
    del_toque: bool,
}

/// Algo que se va a traer.
struct Sale {
    sesion: String,
    id: String,
    pide: Pide,
    del_toque: bool,
    avisa: Option<oneshot::Sender<Result<(), Falla>>>,
}

async fn atender(d: Arc<Dentro>, mut sucesos: mpsc::UnboundedReceiver<Suceso>, mut salen: Salen) {
    let turno = Arc::new(Semaphore::new(A_LA_VEZ));
    let mut trayendo: JoinSet<Llega> = JoinSet::new();
    loop {
        let sale = tokio::select! {
            suceso = sucesos.recv() => match suceso {
                Some(s) => d.suceso(&s),
                None => return,
            },
            Some(llega) = trayendo.join_next() => {
                if let Ok(llega) = llega {
                    d.llega(llega);
                }
                None
            }
            Some((parada, avisa)) = salen.recv() => {
                if let Some(p) = d.estado().pestana(&parada.sesion) {
                    p.trayendo += 1;
                    p.llegando |= parada.pide.principal;
                }
                Some(Sale {
                    sesion: parada.sesion,
                    id: parada.id,
                    pide: parada.pide,
                    del_toque: true,
                    avisa: Some(avisa),
                })
            }
        };
        let Some(Sale {
            sesion,
            id,
            pide,
            del_toque,
            avisa,
        }) = sale
        else {
            continue;
        };
        let (red, turno) = (d.red.clone(), turno.clone());
        trayendo.spawn(async move {
            // No se cierra nunca: solo puede tocar esperar.
            let _suyo = turno.acquire().await;
            let (url, principal) = (pide.url.clone(), pide.principal);
            let solo_pide = pide.metodo == "GET";
            let traido = red.traer(pide).await;
            Llega {
                sesion,
                id,
                url,
                solo_pide,
                principal,
                del_toque,
                traido,
                avisa,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_direccion_dice_si_compromete() {
        let dice = |de: &str| {
            compromete(
                &format!("https://web.example{de}")
                    .parse()
                    .expect("dirección"),
            )
        };
        for si in [
            "/newsletter/subscribe",
            "/cart/add/3",
            "/api/addToCart",
            "/?add-to-cart=3",
            "/ajax?action=subscribe",
            "/ajax?do=addToBasket",
            "/fotos/3/like",
            "/posts/9/upvote",
        ] {
            assert!(dice(si), "{si}");
        }
        for no in [
            "/",
            "/libros-de-la-orden",
            "/buscar?q=order+of+the+phoenix",
            "/lista?order=fecha",
            "/cartas/3",
            "/bebidas",
            "/likes-y-dislikes",
        ] {
            assert!(!dice(no), "{no}");
        }
    }
}

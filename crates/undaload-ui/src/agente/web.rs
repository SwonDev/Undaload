//! El asistente en la página que la persona tiene delante, varios pasos seguidos. Qué se puede tocar lo decide
//! `undaload_brain::agente::web`; aquí se le habla al navegador, se pregunta en el sitio y se deja a la vista lo que se
//! ha tocado. Si la persona toca la página, sigue ella.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;
use undaload_brain::agente::permiso::Alcance;
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::web::{
    self, Bajado, Clase, Clave, Envia, Fallo, Fin, Hace, Hacia, Iba, Leido, Mando, Navegante,
    Pregunta, Probado, Tecla, Toque, Vista, Zona,
};
use undaload_brain::agente::{Hecho, Respuesta};
use undaload_compartir::filtro::Persona;
use undaload_navega::dicho::{self, Contestado, Pedido};
use undaload_navega::pagina::{self, Asa, Elemento, Mirada};

use super::hacer::{LA_PERSONA_SIGUE, Responde, SIN_NAVEGADOR, Tarjeta, dentro};
use super::ojos::DocumentoAbierto;
use super::{DePaso, manos};
use crate::icons;
use crate::navegador::puente::{self, SinPagina};
use crate::reproduccion::Publicacion;
use crate::runtime::{Buzon, Evento};
use crate::state::State;

/// Cada cuánto se mira si la página ha dejado de cambiar, y cuántas veces como mucho.
const ENTRE_MIRADAS: Duration = Duration::from_millis(250);
const MIRADAS: usize = 24;
/// Lo que se espera a la página, y a la persona antes de darlo por un no.
const CONTESTAR: Duration = Duration::from_secs(20);
/// Lo que se espera a que llegue una web que se acaba de abrir, contando con que arranque el navegador.
pub(super) const ABRIR: Duration = Duration::from_secs(40);
/// Lo que se espera cada vez a algo que tarda en salir.
const UN_MOMENTO: Duration = Duration::from_millis(700);
pub(super) const PACIENCIA: Duration = Duration::from_secs(600);

/// Lo que se le dice al modelo de algo hecho sin enseñar la página.
const HECHO_APARTE: &str = "Dado por hecho, sin abrir la página.";

/// Lo que pide quien lleva la página.
#[expect(
    clippy::large_enum_variant,
    reason = "van de una en una y no se guardan"
)]
#[derive(Debug)]
pub enum Noticia {
    /// Que el navegador haga o mire esto.
    Pedir(
        Pedido,
        oneshot::Sender<Result<oneshot::Receiver<Contestado>, SinPagina>>,
    ),
    /// Que diga la persona si se hace, señalándolo en la página.
    Pregunta(Pregunta, Option<Asa>, oneshot::Sender<Respuesta>),
    /// Lo mismo de una que no tiene delante, con una foto de cómo está.
    PreguntaConFoto(Pregunta, Option<Vec<u8>>, oneshot::Sender<Respuesta>),
    /// Que entre en la web que se ve, en ese origen, con la clave guardada para él.
    Entrar(String, crate::claves::Entra),
    /// Que pase ella lo que no deja seguir, y si lo ha pasado.
    QuePase(web::Puerta, oneshot::Sender<bool>),
    /// La web ha dado estos enlaces para bajar: se le enseñan a la persona en «Añadir».
    Bajar(Vec<String>),
    /// Que ponga en el reproductor este vídeo, con su título, y si lo ha puesto.
    Ver(String, String, oneshot::Sender<bool>),
    /// Ha salido un envío con su sí.
    YaMandado,
    /// Se ha hecho esto.
    Hecho(String),
    /// Se ha preguntado y no ha contestado nadie.
    NadieContesta,
    /// En segundo plano no se puede seguir: se le pone delante y se sigue ahí.
    ALaVista(Quedaba),
    /// Ha terminado. Si no la tenía delante, con lo que ha quedado en la página, contado para ella.
    Fin(Fin, Option<Contado>),
}

/// Lo que se llevaba en segundo plano y hay que seguir a la vista.
#[derive(Debug)]
pub struct Quedaba {
    /// La dirección en la que iba.
    pub donde: String,
    /// La última web para la que ya dijo que sí. En otra se le vuelve a preguntar.
    pub permitida: Option<String>,
    pub encargo: String,
    pub archivo: Option<PathBuf>,
}

/// Lo que dice una página, para contestarle a la persona.
#[derive(Debug)]
pub struct Contado {
    /// De qué web es.
    pub de: String,
    pub dicho: String,
}

/// ¿Hay una página a la que ir?
///
/// # Errors
/// Por qué no, para el modelo.
pub(super) fn se_puede(s: &State) -> Result<(), String> {
    if !puente::abierto(s) {
        return Err(SIN_NAVEGADOR.to_owned());
    }
    if s.agente.manos.ocupadas() {
        return Err(t!("Todavía hay algo a medias en otra app. Espera un poco.").to_owned());
    }
    Ok(())
}

/// El navegador, visto desde quien lleva la página.
struct EnLaPagina {
    vez: u64,
    buzon: Buzon,
    /// Los de la última mirada: al tocar uno se manda entero, y el navegador comprueba que sigue igual.
    vistos: Mutex<Vec<Elemento>>,
    /// La pestaña en la que se empezó. En otra no sigue.
    pestana: Mutex<Option<u64>>,
    /// Se acaba de pulsar algo, y eso puede haber abierto otra pestaña: es donde sigue.
    ha_pulsado: AtomicBool,
    /// El archivo que ha elegido la persona para subirlo.
    archivo: Option<PathBuf>,
    /// Lo que se le ha pedido: de un documento abierto se lee lo que tenga que ver.
    encargo: String,
    documento: DocumentoAbierto,
    /// Los orígenes de las webs para las que hay una clave guardada. La clave no está aquí.
    con_clave: Vec<String>,
    /// El origen de la última mirada, si es de una web de la que se tiene la clave.
    origen: Mutex<Option<String>>,
    /// Cómo se llama la persona en este Mac. Solo se compara aquí.
    ella: Persona,
    /// Lo que lleva bajado el navegador, y los enlaces que llevaba pedidos al empezar, y cuándo fue.
    bajadas: Arc<puente::Bajadas>,
    al_empezar: (usize, Instant),
}

impl EnLaPagina {
    fn contar(&self, noticia: Noticia) {
        self.buzon.enviar(Evento::DeLaWeb(self.vez, noticia));
    }

    async fn pedir(&self, que: Pedido) -> Result<Contestado, Fallo> {
        let (responde, oye) = oneshot::channel();
        self.contar(Noticia::Pedir(que, responde));
        Self::lo_que_llegue(oye, CONTESTAR).await
    }

    async fn lo_que_llegue(
        oye: oneshot::Receiver<Result<oneshot::Receiver<Contestado>, SinPagina>>,
        plazo: Duration,
    ) -> Result<Contestado, Fallo> {
        let llega = match oye.await {
            Ok(Ok(llega)) => llega,
            Ok(Err(SinPagina::Cerrado)) => return Err(Fallo::NoContesta),
            Ok(Err(SinPagina::Parado)) | Err(_) => return Err(Fallo::Parado),
        };
        match tokio::time::timeout(plazo, llega).await {
            Ok(Ok(dicho)) => Ok(dicho),
            // Sin respuesta es que la persona ha seguido ella, o ha cerrado.
            Ok(Err(_)) => Err(Fallo::Parado),
            Err(_) => Err(Fallo::NoContesta),
        }
    }

    /// La abre, y espera a que llegue.
    async fn ir(&self, donde: String) -> Result<(), Fallo> {
        let (responde, oye) = oneshot::channel();
        self.contar(Noticia::Pedir(Pedido::Abrir(donde), responde));
        match Self::lo_que_llegue(oye, ABRIR).await? {
            Contestado::Hecho(_) => Ok(()),
            _ => Err(Fallo::NoContesta),
        }
    }

    async fn pestana(&self, que: dicho::EnPestana) -> Result<(), Fallo> {
        match self.pedir(Pedido::Pestana(que)).await? {
            Contestado::Hecho(pagina::Hecho::Hecho) => Ok(()),
            Contestado::Hecho(_) | Contestado::No(_) => Err(Fallo::NoSeDeja),
            _ => Err(Fallo::NoContesta),
        }
    }

    async fn elementos(&self) -> Result<Mirada, Fallo> {
        match self.pedir(Pedido::Elementos).await? {
            Contestado::Elementos(m) => self.en_la_suya(m.pestana).map(|()| m),
            _ => Err(Fallo::NoContesta),
        }
    }

    /// El permiso era para la página que había delante. Si la persona se ha ido a otra pestaña, sigue ella.
    fn en_la_suya(&self, pestana: u64) -> Result<(), Fallo> {
        let mut suya = self.pestana.lock().unwrap_or_else(PoisonError::into_inner);
        if suya.is_some_and(|s| s != pestana) && self.ha_pulsado.swap(false, Ordering::AcqRel) {
            *suya = Some(pestana);
        }
        if *suya.get_or_insert(pestana) == pestana {
            Ok(())
        } else {
            Err(Fallo::Parado)
        }
    }

    fn el_visto(&self, m: &Mando) -> Option<Elemento> {
        let vistos = self.vistos.lock().unwrap_or_else(PoisonError::into_inner);
        let suyo = |e: &&Elemento| (e.asa.vuelta, e.asa.n) == m.senal;
        vistos.iter().find(suyo).cloned()
    }
}

/// Si la página pide una clave, de quién es. Se compara el origen entero que dice el navegador: lo que ponga la página no
/// cuenta.
fn clave(ahora: &Mirada, guardadas: &[String]) -> Clave {
    let la_pide = ahora
        .mandos
        .iter()
        .any(|e| e.marco.is_empty() && e.crudo.tipo == "password");
    if guardadas.contains(&ahora.origen) {
        Clave::Suya { la_pide }
    } else if la_pide && !guardadas.is_empty() {
        Clave::DeOtras
    } else {
        Clave::Ninguna
    }
}

pub(super) fn asoma(a: pagina::Asoma) -> web::Asoma {
    web::Asoma {
        rotulo: a.rotulo,
        huella: a.huella,
        sigue: a.sigue,
        video: a.video,
        apartados: a.apartados,
    }
}

pub(super) fn puerta(cual: undaload_navega::puerta::Puerta) -> web::Puerta {
    match cual {
        undaload_navega::puerta::Puerta::Entrar => web::Puerta::Entrar,
        undaload_navega::puerta::Puerta::Comprobar => web::Puerta::Comprobar,
    }
}

/// Lo que dice el navegador de un mando, pasado a lo que entienden las reglas.
pub(super) fn mando(e: &Elemento) -> Mando {
    let clase = match e.mando() {
        pagina::Mando::Enlace => Clase::Enlace,
        pagina::Mando::Boton => Clase::Boton,
        pagina::Mando::Casilla => Clase::Casilla,
        pagina::Mando::Campo => Clase::Campo,
        pagina::Mando::Lista => Clase::Lista,
    };
    // Lo pone la app, preguntando antes: el panel de macOS no llega a abrirse.
    let de_archivo = e.crudo.tipo == "file";
    let clase = if de_archivo { Clase::Archivo } else { clase };
    Mando {
        senal: (e.asa.vuelta, e.asa.n),
        clase,
        nombre: e.crudo.nombre.clone(),
        de_la_persona: !de_archivo && e.de_la_persona().is_some(),
        solo_lleva: e.solo_lleva(),
        adonde: adonde(e),
        sale: !e.crudo.lleva.is_empty() && !e.crudo.dentro,
        junto: e.crudo.junto.clone(),
        marco: de_quien(&e.marco),
        ident: format!("{} {}", e.crudo.ident, e.crudo.fila),
        hace: hace(e),
    }
}

/// Lo que se sabe de lo que hará, mirando de qué formulario es y cómo se llama.
fn hace(e: &Elemento) -> Hace {
    let c = &e.crudo;
    let ident = format!("{} {}", c.nombre, c.ident).to_lowercase();
    let busca = ["search", "busca", "buscar", "query", "搜索"];
    Hace {
        envia: match c.envia.as_str() {
            "" => Envia::Nada,
            "trae" => Envia::Trae,
            // Lo que no se conozca cuenta como que manda.
            _ => Envia::Manda,
        },
        envia_a: c.adonde.clone(),
        suena: e.suena_a_hacer(),
        se_queda: matches!(e.mando(), pagina::Mando::Casilla)
            || ["switch", "menuitemcheckbox", "menuitemradio", "option"]
                .contains(&c.papel.as_str()),
        buscador: c.tipo == "search"
            || c.papel == "searchbox"
            || busca.iter().any(|b| ident.contains(b)),
        estado: c.estado.clone(),
        zona: match c.zona.as_str() {
            "capa" => Zona::Capa,
            "cabecera" | "menu" => Zona::Menu,
            "pie" => Zona::Pie,
            _ => Zona::Contenido,
        },
    }
}

/// Los enlaces que han llegado ya a «Añadir», y qué hora es: lo que baje después es de este encargo.
fn cuantas(b: &puente::Bajadas) -> (usize, Instant) {
    (b.pedidas.load(Ordering::Acquire), Instant::now())
}

/// Qué ha bajado desde que llevaba eso.
fn bajado(ahora: &puente::Bajadas, (pedidas, desde): (usize, Instant)) -> Bajado {
    if !ahora.han_acabado_desde(desde).is_empty() {
        Bajado::Acabado
    } else if ahora.baja_una_desde(desde) {
        Bajado::Bajando
    } else if ahora.falta_su_si_desde(desde) {
        Bajado::PorGuardar
    } else if ahora.pedidas.load(Ordering::Acquire) > pedidas {
        Bajado::EnAnadir
    } else if ahora.dijo_que_no_desde(desde) {
        Bajado::Negado
    } else {
        Bajado::Nada
    }
}

/// Lo que se ha hecho, para que quede a la vista.
pub(super) fn en_una_frase(sobre: &Mando, toque: &Toque) -> String {
    let nombre = if sobre.nombre.trim().is_empty() {
        t!("algo sin nombre").to_owned()
    } else {
        tf!("«{}»", super::hacer::corto(&sobre.nombre))
    };
    match toque {
        Toque::Pulsar => tf!("Pulsado {nombre}"),
        Toque::Escribir(que) | Toque::Buscar(que) => {
            tf!("Escrito «{}» en {nombre}", super::hacer::corto(que))
        }
        Toque::Subir(archivo) => tf!("Subido «{}»", super::hacer::corto(archivo)),
    }
}

/// Le pregunta a la persona. Sin respuesta, es que no.
pub(super) async fn que_diga(
    buzon: &Buzon,
    vez: u64,
    pregunta: impl FnOnce(oneshot::Sender<Respuesta>) -> Noticia,
) -> bool {
    let (responde, oye) = oneshot::channel();
    buzon.enviar(Evento::DeLaWeb(vez, pregunta(responde)));
    let dicho = tokio::time::timeout(PACIENCIA, oye).await;
    if dicho.is_err() {
        buzon.enviar(Evento::DeLaWeb(vez, Noticia::NadieContesta));
    }
    matches!(dicho, Ok(Ok(Respuesta::Si(_))))
}

/// Lo que ha pasado al probar algo con la página incomunicada.
fn probado(dicho: Contestado) -> Result<Probado, Fallo> {
    match dicho {
        Contestado::Probado(p) => match p.hecho {
            pagina::Hecho::Hecho => Ok(Probado {
                hecho: true,
                quiso: p.quiso,
            }),
            // No se ha podido probar sin riesgo: se pregunta.
            pagina::Hecho::Apagado => Ok(Probado {
                hecho: false,
                quiso: true,
            }),
            _ => Err(Fallo::NoSeDeja),
        },
        _ => Err(Fallo::NoContesta),
    }
}

/// De qué web es un marco. De lo que la web ha aislado no se dice que sea suyo.
fn de_quien(marco: &str) -> String {
    match pagina::aislado(marco) {
        None => marco.to_owned(),
        Some((n, de)) => tf!("un trozo aislado de {de} ({n})"),
    }
}

/// Adónde lleva un enlace: la ruta, con sus parámetros, si es de este sitio; si no, a qué web.
fn adonde(e: &Elemento) -> String {
    let resto = e.crudo.lleva.split_once("://").map(|(_, r)| r);
    match resto {
        Some(r) if e.crudo.dentro => r.find('/').map_or("/", |i| &r[i..]).to_owned(),
        Some(_) => undaload_navega::direccion::sitio(&e.crudo.lleva).unwrap_or_default(),
        None => String::new(),
    }
}

impl Navegante for EnLaPagina {
    async fn mirar(&self) -> Result<Vista, Fallo> {
        let mut antes: Option<Mirada> = None;
        let mut huella = String::new();
        for _ in 0..MIRADAS {
            let mut ahora = self.elementos().await?;
            // Con un reloj no estaría quieta nunca.
            huella = std::mem::take(&mut ahora.asoma.huella);
            // Una página vacía es que aún está llegando, y mientras carga la que se ve puede ser la de antes.
            let quieta =
                antes.as_ref() == Some(&ahora) && !ahora.cargando && !ahora.mandos.is_empty();
            antes = Some(ahora);
            if quieta {
                break;
            }
            tokio::time::sleep(ENTRE_MIRADAS).await;
        }
        // Lo que fuera a abrir lo que se pulsó ya está abierto: desde aquí, otra pestaña es cosa de la persona.
        self.ha_pulsado.store(false, Ordering::Release);
        let ahora = antes.ok_or(Fallo::NoContesta)?;
        let clave = clave(&ahora, &self.con_clave);
        *self.origen.lock().unwrap_or_else(PoisonError::into_inner) =
            matches!(clave, Clave::Suya { .. }).then(|| ahora.origen.clone());
        let vista = Vista {
            mandos: ahora.mandos.iter().map(mando).collect(),
            sitio: ahora.sitio,
            clave,
            puerta: ahora.puerta.map(puerta),
            asoma: asoma(pagina::Asoma {
                huella,
                ..ahora.asoma
            }),
            tapados: ahora.tapados as usize,
            tapan: ahora
                .mandos
                .iter()
                .map(|e| (e.asa.vuelta, e.asa.n))
                .filter(|(_, n)| ahora.tapan.contains(n))
                .collect(),
        };
        *self.vistos.lock().unwrap_or_else(PoisonError::into_inner) = ahora.mandos;
        Ok(vista)
    }

    async fn esperar(&self) {
        tokio::time::sleep(UN_MOMENTO).await;
    }

    async fn leer(&self) -> Result<Leido, Fallo> {
        match self.pedir(Pedido::Leer).await? {
            Contestado::Texto(t) => self.en_la_suya(t.pestana).map(|()| Leido {
                texto: format!("{}\n\n{}", t.titulo, t.texto),
                sitio: t.sitio,
                marcos: Vec::new(),
            }),
            documento @ Contestado::Documento { .. } => {
                let leido = self.documento.leer(documento, &self.encargo).await;
                leido.map_err(|_| Fallo::NoContesta)
            }
            _ => Err(Fallo::NoContesta),
        }
    }

    async fn tocar(&self, sobre: &Mando, toque: &Toque) -> Result<(), Fallo> {
        let suyo = self.el_visto(sobre).ok_or(Fallo::NoSeDeja)?;
        let que = match toque {
            Toque::Pulsar if sobre.solo_lleva => Pedido::Ir(suyo),
            Toque::Pulsar => Pedido::Pulsar(suyo),
            Toque::Escribir(texto) | Toque::Buscar(texto) => Pedido::Rellenar(suyo, texto.clone()),
            Toque::Subir(_) => Pedido::Subir(suyo, self.archivo.clone().ok_or(Fallo::NoSeDeja)?),
        };
        self.ha_pulsado
            .store(*toque == Toque::Pulsar, Ordering::Release);
        match self.pedir(que).await? {
            Contestado::Hecho(pagina::Hecho::Hecho) => Ok(()),
            Contestado::Hecho(pagina::Hecho::NoHaQuedado) => Err(Fallo::NoQueda),
            Contestado::Hecho(_) => Err(Fallo::NoSeDeja),
            _ => Err(Fallo::NoContesta),
        }
    }

    async fn entrar(&self) -> Result<(), Fallo> {
        let origen = self
            .origen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let origen = origen.ok_or(Fallo::NoSeDeja)?;
        let (responde, oye) = oneshot::channel();
        self.ha_pulsado.store(true, Ordering::Release);
        self.contar(Noticia::Entrar(origen, responde));
        match Self::lo_que_llegue(oye, CONTESTAR).await? {
            Contestado::Hecho(pagina::Hecho::Hecho) => Ok(()),
            _ => Err(Fallo::NoSeDeja),
        }
    }

    async fn preguntar(&self, que: &Pregunta, sobre: Option<&Mando>) -> bool {
        let asa = sobre.and_then(|m| self.el_visto(m)).map(|e| e.asa);
        let pregunta = |responde| Noticia::Pregunta(que.clone(), asa, responde);
        que_diga(&self.buzon, self.vez, pregunta).await
    }

    fn hecho(&self, sobre: &Mando, toque: &Toque) {
        self.contar(Noticia::Hecho(en_una_frase(sobre, toque)));
    }

    fn bajado(&self) -> Option<Bajado> {
        Some(bajado(&self.bajadas, self.al_empezar))
    }

    fn es_su_nombre(&self, que: &str) -> bool {
        self.ella.sin_ella(que).is_some()
    }

    async fn probar(&self, sobre: &Mando) -> Result<Probado, Fallo> {
        let suyo = self.el_visto(sobre).ok_or(Fallo::NoSeDeja)?;
        probado(self.pedir(Pedido::Probar(suyo)).await?)
    }

    async fn tecla(&self, sobre: &Mando, cual: Tecla) -> Result<Probado, Fallo> {
        let suyo = self.el_visto(sobre).ok_or(Fallo::NoSeDeja)?;
        let cual = match cual {
            Tecla::Escape => dicho::Tecla::Escape,
            Tecla::Arriba => dicho::Tecla::Arriba,
            Tecla::Abajo => dicho::Tecla::Abajo,
            Tecla::Izquierda => dicho::Tecla::Izquierda,
            Tecla::Derecha => dicho::Tecla::Derecha,
        };
        probado(self.pedir(Pedido::Tecla(suyo, cual)).await?)
    }

    async fn mover(&self, sobre: Option<&Mando>, hacia: Hacia) -> Result<bool, Fallo> {
        let suyo = sobre
            .map(|m| self.el_visto(m).ok_or(Fallo::NoSeDeja))
            .transpose()?;
        let hacia = match hacia {
            Hacia::Abajo => dicho::Hacia::PaginaAbajo,
            Hacia::Arriba => dicho::Hacia::PaginaArriba,
            Hacia::Final => dicho::Hacia::Final,
        };
        match self.pedir(Pedido::Mover(suyo, hacia)).await? {
            Contestado::Hecho(pagina::Hecho::Hecho) => Ok(true),
            Contestado::Hecho(pagina::Hecho::NoHaQuedado) => Ok(false),
            Contestado::Hecho(_) => Err(Fallo::NoSeDeja),
            _ => Err(Fallo::NoContesta),
        }
    }

    async fn que_pase_ella(&self, cual: web::Puerta) -> Result<bool, Fallo> {
        let (responde, oye) = oneshot::channel();
        // Al entrar, muchas webs siguen en otra pestaña.
        self.ha_pulsado.store(true, Ordering::Release);
        self.contar(Noticia::QuePase(cual, responde));
        match tokio::time::timeout(PACIENCIA, oye).await {
            Ok(Ok(pasa)) => Ok(pasa),
            Ok(Err(_)) => Err(Fallo::Parado),
            Err(_) => Ok(false),
        }
    }

    async fn volver(&self) -> Result<(), Fallo> {
        self.pestana(dicho::EnPestana::Atras).await
    }

    async fn recargar(&self) -> Result<(), Fallo> {
        self.pestana(dicho::EnPestana::Recargar).await
    }
}

/// Lleva la página que tiene delante, para el paso que tiene en marcha el asistente.
pub(super) fn llevar(s: &mut State, encargo: String, archivo: Option<PathBuf>, responde: Responde) {
    lanzar(s, encargo, archivo, None, responde);
}

/// Pone delante la web en la que iba y sigue ahí. Lo que ya dijo que sí no se vuelve a preguntar.
pub(super) fn a_la_vista(s: &mut State, q: Quedaba, responde: Responde) {
    if !puente::abierto(s) {
        puente::abrir(s, None);
    }
    if !puente::abierto(s) {
        // Por qué no se abre ya está dicho en su aviso.
        let fin = if ya_mandado(s) {
            Fin::NoSeSabe
        } else {
            Fin::ALaVista
        };
        let _ = responde.send(Err(fin.para_el_modelo().to_owned()));
        return;
    }
    lanzar(
        s,
        q.encargo,
        q.archivo,
        Some((q.donde, q.permitida)),
        responde,
    );
}

fn lanzar(
    s: &mut State,
    encargo: String,
    archivo: Option<PathBuf>,
    desde: Option<(String, Option<String>)>,
    responde: Responde,
) {
    let (Some(cerebro), Some(paso)) = (super::cerebro(s), manos::el_paso_de_ahora(s)) else {
        let _ = responde.send(Err(t!("Undine no está disponible.").to_owned()));
        return;
    };
    let con_clave = crate::claves::origenes(s);
    let mandado = ya_mandado(s);
    let (entorno, buzon) = (&s.entorno, s.entorno.buzon());
    let bajadas = s.navegador.bajadas.clone();
    let documento = DocumentoAbierto::de(s);
    s.agente.manos.ocupar(paso, responde, |vez| {
        entorno.lanzar_cortable(async move {
            let pagina = EnLaPagina {
                vez,
                buzon: buzon.clone(),
                vistos: Mutex::default(),
                pestana: Mutex::default(),
                ha_pulsado: AtomicBool::new(false),
                archivo,
                encargo: encargo.clone(),
                documento,
                con_clave,
                origen: Mutex::default(),
                ella: Persona::de_este_mac(),
                al_empezar: cuantas(&bajadas),
                bajadas,
            };
            let nombre = pagina.archivo.as_deref().and_then(Path::file_name);
            let nombre =
                nombre.map(|n| undaload_brain::acciones::para_ensenar(&n.to_string_lossy()));
            let nombre = nombre.as_deref();
            let (va, permitida) = desde.unzip();
            let llega = match va {
                Some(donde) => pagina.ir(donde).await,
                None => Ok(()),
            };
            let fin = match (llega, permitida.flatten()) {
                (Err(no), _) => match Fin::from(no) {
                    Fin::NoSePudo if mandado => Fin::NoSeSabe,
                    fin => fin,
                },
                (Ok(()), Some(suya)) => {
                    let iba = Iba {
                        permitida: &suya,
                        mandado,
                    };
                    web::llevar_desde(&cerebro, &pagina, &encargo, nombre, iba).await
                }
                (Ok(()), None) => web::llevar(&cerebro, &pagina, &encargo, nombre).await,
            };
            // Desde aquí se avisa cuando acabe. Se vuelve a mirar cómo va: puede haber cambiado mientras tanto.
            let fin = if matches!(fin, Fin::Bajando | Fin::PorGuardar) {
                pagina.bajadas.avisar_de_las_de(pagina.al_empezar.1);
                match pagina.bajado() {
                    Some(Bajado::Acabado) => Fin::Hecho,
                    Some(Bajado::Bajando) => Fin::Bajando,
                    Some(Bajado::PorGuardar) => Fin::PorGuardar,
                    Some(Bajado::Negado) => Fin::Negado,
                    _ if mandado => Fin::NoSeSabe,
                    _ => Fin::NoSePudo,
                }
            } else {
                fin
            };
            // Qué ha bajado, con su nombre: así ve si es lo que quería.
            if fin == Fin::Hecho {
                for nombre in pagina.bajadas.han_acabado_desde(pagina.al_empezar.1) {
                    let dicho = tf!("Descargado: «{}»", dentro(&nombre));
                    buzon.enviar(Evento::DeLaWeb(vez, Noticia::Hecho(dicho)));
                }
            }
            buzon.enviar(Evento::DeLaWeb(vez, Noticia::Fin(fin, None)));
        })
    });
    if let Some(p) = super::trabajo(s, paso.0).and_then(|t| t.pasos.get_mut(paso.1)) {
        p.manejando = Some(t!("Toca la página y sigues tú"));
    }
}

/// ¿Ha salido ya un envío en el paso de ahora?
fn ya_mandado(s: &State) -> bool {
    manos::el_paso_de_ahora(s).is_some_and(|(id, n)| {
        let suyo = s.agente.trabajos.iter().find(|t| t.id == id);
        suyo.and_then(|t| t.pasos.get(n))
            .is_some_and(|p| p.ya_mandado)
    })
}

/// Para la persona. Puede hacer falta otro envío, así que solo se le recuerda.
fn recuerda_el_envio() -> &'static str {
    t!("Ya se ha enviado algo de este encargo. Mira que no sea lo mismo.")
}

/// Lo que se pregunta. Lo que ponga la web va entre comillas: lo ha escrito ella.
fn tarjeta(que: &Pregunta) -> Tarjeta {
    let nombre = |n: &str| {
        if n.trim().is_empty() {
            t!("algo sin nombre").to_owned()
        } else {
            tf!("«{}»", dentro(n))
        }
    };
    let (dice, donde, pasa, verbo) = match que {
        Pregunta::Empezar {
            sitio,
            encargo,
            archivo,
        } => (
            tf!("Llevar la página de {sitio}"),
            match archivo {
                None => tf!("Para esto: «{}».", dentro(encargo)),
                Some(a) => tf!(
                    "Para esto: «{}». Con el archivo «{}».",
                    dentro(encargo),
                    dentro(a)
                ),
            },
            t!(
                "Escribo ahí solo eso, y te pregunto antes de pulsar algo que pueda mandar o cambiar algo. Contraseñas, pagos y envíos los haces tú."
            ),
            t!("Seguir"),
        ),
        Pregunta::Pulsar {
            sitio,
            nombre: n,
            junto,
            adonde,
            sale,
        } => {
            let (junto, adonde) = (dentro(junto), dentro(adonde));
            let mut donde = tf!("En {sitio}, marcado en la página");
            if !junto.is_empty() {
                let _ = write!(donde, "{}", tf!(", junto a «{junto}»"));
            }
            if *sale && adonde.is_empty() {
                donde.push_str(t!(". No lleva a otra página de esta web"));
            } else if *sale {
                let _ = write!(donde, "{}", tf!(". Lleva a otra web: {adonde}"));
            } else if !adonde.is_empty() {
                let _ = write!(donde, "{}", tf!(". Lleva a «{adonde}»"));
            }
            (
                tf!("Pulsar {}", nombre(n)),
                donde,
                t!("Puede comprar, enviar o borrar: mira la página."),
                t!("Pulsar"),
            )
        }
        Pregunta::Escribir {
            sitio,
            nombre: n,
            que,
        } => {
            let que = dentro(que);
            (
                tf!("Escribir «{que}» en {}", nombre(n)),
                tf!("En {sitio}, marcado en la página"),
                t!("No estaba en lo que me pediste. La web puede leerlo en cuanto se escribe."),
                t!("Escribirlo"),
            )
        }
        Pregunta::Mandar {
            sitio,
            otra,
            manda,
            boton,
            datos,
        } => {
            let mut donde = if *otra {
                tf!("Va a {sitio}, que no es la web en la que estaba")
            } else {
                tf!("Va a {sitio}")
            };
            if !boton.is_empty() {
                let _ = write!(donde, "{}", tf!(", al pulsar {}", nombre(boton)));
            }
            for (campo, valor) in datos {
                let _ = write!(donde, "\n• {}: {}", dentro(campo), dentro(valor));
            }
            (
                if *manda {
                    tf!("Mandar esto a {sitio}")
                } else {
                    tf!("Pedir esto a {sitio}")
                },
                donde,
                t!("Es todo lo que saldría, también lo que la página no enseña. Sale una vez."),
                if *manda {
                    t!("Mandarlo")
                } else {
                    t!("Pedirlo")
                },
            )
        }
        Pregunta::Subir {
            sitio,
            nombre: n,
            archivo,
        } => (
            tf!("Subir «{}» a {sitio}", dentro(archivo)),
            tf!("En {}, marcado en la página", nombre(n)),
            t!("La web se queda con una copia."),
            t!("Subirlo"),
        ),
        Pregunta::Trozo(sitio) => (
            tf!("Usar {sitio}"),
            t!("Está dentro de esta página, marcado, y puede haberlo escrito otra gente")
                .to_owned(),
            t!("Ahí también escribiría lo que me has pedido."),
            t!("Usarlo"),
        ),
        Pregunta::Entrar(sitio) => (
            tf!("Entrar en {sitio}"),
            t!("Con la clave que guardaste para esta web").to_owned(),
            t!("La pongo en su formulario y no la leo."),
            t!("Entrar"),
        ),
        Pregunta::OtroSitio(sitio) => (
            tf!("Seguir en {sitio}"),
            t!("La página ha pasado a otra web").to_owned(),
            t!("Ahí también escribiría lo que me has pedido."),
            t!("Seguir"),
        ),
    };
    Tarjeta {
        icono: &icons::MUNDO,
        que: dice,
        donde,
        pasa: pasa.to_owned(),
        verbo,
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    }
}

/// La que hace Blood, si es de un tamaño razonable: la ha escrito un proceso que ejecuta guiones de otros.
fn foto_de(png: &[u8]) -> Option<super::Foto> {
    const LADO: u32 = 4_096;
    let lado = |i: usize| Some(u32::from_be_bytes(png.get(i..i + 4)?.try_into().ok()?));
    if ![lado(16)?, lado(20)?]
        .iter()
        .all(|l| (1..=LADO).contains(l))
    {
        return None;
    }
    let foto = rune::image::png_rgba8(png).ok()?;
    let (ancho, alto) = foto.dimensions();
    Some(super::Foto {
        pixeles: rune::image::Pixels::from_rgba(ancho, alto, foto.into_raw()),
        forma: ancho as f32 / alto as f32,
        grande: false,
    })
}

/// Lo que se le dice a la persona de cómo ha acabado.
fn para_la_persona(fin: Fin) -> &'static str {
    match fin {
        Fin::Hecho | Fin::Viendo => "",
        Fin::NoSePudo => t!("No he encontrado cómo hacerlo en esa página"),
        Fin::Persona => t!("Lo que falta lo haces tú en la página"),
        Fin::PorGuardar => t!("Falta que digas si lo guardo"),
        Fin::Bajando => t!("Se está descargando; te aviso cuando acabe"),
        Fin::EnAnadir => t!("Está en «Añadir»: di que sí y se descarga"),
        Fin::NoSeSabe => t!("Se ha mandado, pero se cortó y no sé si ha llegado. Compruébalo"),
        Fin::ALaVista => t!("Para seguir hace falta que lo veas tú"),
        Fin::NoEsLaSuya => {
            t!(
                "Pide una clave, y su dirección no es la de ninguna web de las que guardaste. No la he puesto"
            )
        }
        Fin::Negado => t!("Dijiste que no"),
        Fin::Parado => t!("Sigues tú"),
    }
}

/// Atiende a quien lleva la página.
pub(crate) fn recibir(s: &mut State, vez: u64, noticia: Noticia) {
    // De una que ya se paró no cuenta nada: al soltar lo que pide, recibe un no.
    let Some((trabajo, paso, responde)) = s.agente.manos.de_la_vez(vez) else {
        return;
    };
    match noticia {
        Noticia::Pedir(que, contesta) => {
            let _ = contesta.send(puente::pedir(s, que));
        }
        Noticia::Pregunta(que, asa, contesta) => {
            // Empezar en la web que ella tiene delante ya lo ha encargado, y entrar con la clave que guardó para ella,
            // también. Lo que se pulse dentro sí se pregunta: puede
            // pagar, mandar o publicar, y eso no lo dice cómo se llame un botón.
            if matches!(que, Pregunta::Empezar { .. } | Pregunta::Entrar(_))
                && crate::calidad::servidor_fuera_del_mac(s).is_none()
                && super::encargarse::sin_mirar(s, trabajo)
            {
                let _ = contesta.send(Respuesta::Si(Alcance::EstaVez));
                return;
            }
            // Se ve en la página qué es lo que se va a tocar, antes de decir que sí.
            if let Some(asa) = asa {
                let _ = puente::pedir(s, Pedido::Senalar(asa));
            }
            let mut tarjeta = tarjeta(&que);
            if matches!(que, Pregunta::Pulsar { .. } | Pregunta::Mandar { .. }) && ya_mandado(s) {
                tarjeta.pasa = format!("{} {}", recuerda_el_envio(), tarjeta.pasa);
            }
            if matches!(
                que,
                Pregunta::Empezar { .. } | Pregunta::OtroSitio(_) | Pregunta::Trozo(_)
            ) && let Some(servidor) = crate::calidad::servidor_fuera_del_mac(s)
            {
                tarjeta.pasa.push(' ');
                tarjeta.pasa += &super::hacer::aviso_de_texto_leido(t!("de la página"), &servidor);
            }
            super::preguntar_de_ventana(s, trabajo, tarjeta, contesta);
        }
        Noticia::PreguntaConFoto(que, foto, contesta) => {
            recibir(s, vez, Noticia::Pregunta(que, None, contesta));
            if let Some(foto) = foto.as_deref().and_then(foto_de) {
                super::con_foto(s, trabajo, foto);
            }
        }
        Noticia::Entrar(origen, contesta) => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.en_la_web
                    .push(t!("Puesta la clave que guardaste").to_owned());
            }
            crate::claves::para_la_web(s, &origen, contesta);
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::QuePase(cual, contesta) => {
            let para = match cual {
                web::Puerta::Entrar => undaload_navega::puerta::Puerta::Entrar,
                web::Puerta::Comprobar => undaload_navega::puerta::Puerta::Comprobar,
            };
            let dice = match (cual, ya_mandado(s)) {
                (web::Puerta::Entrar, false) => t!("Entra tú y sigo yo"),
                (web::Puerta::Entrar, true) => {
                    t!("Entra tú y sigo yo. Ya se ha enviado algo: no lo repitas")
                }
                (web::Puerta::Comprobar, false) => t!("Pasa tú la comprobación y sigo yo"),
                (web::Puerta::Comprobar, true) => {
                    t!("Pasa tú la comprobación y sigo yo. Ya se ha enviado algo: no lo repitas")
                }
            };
            let antes = super::trabajo(s, trabajo)
                .and_then(|t| t.pasos.get_mut(paso))
                .and_then(|p| p.manejando.replace(dice));
            super::tocar_mensaje(s, trabajo, |_| {});
            let que = puente::Paso { url: None, para };
            puente::que_pase_ella(s, que, move |s, pasa| {
                // Si mientras tanto se paró, esa ya no es la suya.
                if s.agente.manos.de_la_vez(vez).is_some() {
                    if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso))
                    {
                        p.manejando = antes;
                    }
                    super::tocar_mensaje(s, trabajo, |_| {});
                }
                let _ = contesta.send(pasa);
            });
        }
        Noticia::YaMandado => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.ya_mandado = true;
            }
        }
        Noticia::Hecho(que) => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.en_la_web.push(que);
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::Bajar(enlaces) => {
            puente::bajar(s, enlaces);
        }
        Noticia::Ver(url, titulo, contesta) => {
            // Con la búsqueda privada no se ve nada de una web: lo dice el reproductor.
            let se_puede = !s.preferencias.privada;
            let adulta = undaload_engines::video::web_de_adultos(&url);
            crate::reproduccion::ver_en_linea(s, Publicacion::de_un_archivo(url, titulo, adulta));
            let _ = contesta.send(se_puede);
        }
        Noticia::NadieContesta => {
            let falta = (*manos::NO_ESTABAS).to_owned();
            s.agente.manos.dejar_para_ella(falta);
        }
        Noticia::ALaVista(quedaba) => {
            let responde = responde.take();
            s.agente.manos.soltar();
            super::quitar_la_de_ventana(s, trabajo);
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.manejando = None;
            }
            if let Some(responde) = responde {
                a_la_vista(s, quedaba, responde);
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::Fin(fin, contado) => {
            let responde = responde.take();
            let para_ella = s.agente.manos.para_ella().filter(|_| fin == Fin::Negado);
            s.agente.manos.soltar();
            super::quitar_la_de_ventana(s, trabajo);
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.nota = para_ella
                    .clone()
                    .unwrap_or_else(|| para_la_persona(fin).to_owned());
                if fin == Fin::Persona && p.ya_mandado {
                    p.nota = format!("{}. {}", p.nota, recuerda_el_envio());
                }
                p.manejando = None;
                if fin == Fin::Negado {
                    p.marcha = if para_ella.is_some() {
                        DePaso::Falta
                    } else {
                        DePaso::Negado
                    };
                }
            }
            let dicho = match fin {
                Fin::Hecho if contado.is_some() => {
                    let buzon = s.entorno.buzon();
                    let suyo = contado
                        .map(|c| super::hacer::a_la_pantalla(&buzon, Some(trabajo), c.de, c.dicho));
                    let suyo = suyo.map(|h| h.texto).unwrap_or_default();
                    Ok(Hecho::queda(Recibo::NoSeSabe(format!(
                        "{HECHO_APARTE} {suyo}"
                    ))))
                }
                // Lo da por hecho quien lleva la página: que la web lo haya aceptado no se ha visto.
                Fin::Hecho => Ok(Hecho::queda(Recibo::NoSeSabe(
                    fin.para_el_modelo().to_owned(),
                ))),
                Fin::PorGuardar => Ok(Hecho::queda(Recibo::FaltaElla(
                    fin.para_el_modelo().to_owned(),
                ))),
                Fin::Viendo | Fin::Bajando => Ok(Hecho::queda(Recibo::Empezado(
                    fin.para_el_modelo().to_owned(),
                ))),
                Fin::Negado if para_ella.is_some() => Err(manos::LO_DECIDE_ELLA.to_owned()),
                Fin::Negado => Ok(Hecho::negado(fin.para_el_modelo())),
                Fin::Parado => Err(LA_PERSONA_SIGUE.to_owned()),
                _ => Err(fin.para_el_modelo().to_owned()),
            };
            if let Some(responde) = responde {
                let _ = responde.send(dicho);
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
    }
}

/// Una pregunta sobre una web que no existe, para enseñar cómo se ve.
pub(crate) fn pregunta_de_muestra(s: &mut State, que: &Pregunta) {
    let Some(id) = s.agente.trabajos.last().map(|t| t.id) else {
        return;
    };
    super::preguntar_de_ventana(s, id, tarjeta(que), oneshot::channel().0);
}

/// Lo mismo, con la foto de una página.
pub(crate) fn foto_de_muestra(s: &mut State, png: &[u8], grande: bool) {
    let id = s.agente.trabajos.last().map(|t| t.id);
    if let Some((id, foto)) = id.zip(foto_de(png)) {
        super::con_foto(s, id, super::Foto { grande, ..foto });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una que ya venía bajando y acaba a mitad de un encargo no es la que se había pedido.
    #[test]
    fn lo_que_ya_bajaba_no_es_lo_que_se_ha_pedido() {
        let van = puente::Bajadas::default();
        let de_antes = Instant::now().checked_sub(Duration::from_secs(60));
        let al_empezar = cuantas(&van);
        assert_eq!(bajado(&van, al_empezar), Bajado::Nada);
        van.acaba(de_antes.expect("hace un minuto"), "otra.zip");
        assert_eq!(bajado(&van, al_empezar), Bajado::Nada);
        van.pedidas.fetch_add(1, Ordering::Release);
        assert_eq!(bajado(&van, al_empezar), Bajado::EnAnadir);
        van.pregunta("mapa.pdf".to_owned());
        assert_eq!(bajado(&van, al_empezar), Bajado::PorGuardar);
        van.acaba(Instant::now(), "mapa.pdf");
        assert_eq!(bajado(&van, al_empezar), Bajado::Acabado);
    }

    #[test]
    fn se_dice_adonde_lleva_un_enlace() {
        let enlace = |lleva: &str, dentro| Elemento {
            asa: Asa { vuelta: 1, n: 0 },
            marco: String::new(),
            crudo: pagina::Crudo {
                etiqueta: "a".into(),
                lleva: lleva.into(),
                dentro,
                ..pagina::Crudo::default()
            },
        };
        for (lleva, dentro, es) in [
            (
                "https://a.example/reservas/24?si=1",
                true,
                "/reservas/24?si=1",
            ),
            ("https://a.example", true, "/"),
            ("https://www.malo.example/a.example", false, "malo.example"),
            ("", false, ""),
        ] {
            assert_eq!(adonde(&enlace(lleva, dentro)), es, "{lleva}");
        }
    }

    /// La tarjeta sale de lo que va en la petición: adónde va de verdad, y también lo que la página no enseña.
    #[test]
    fn lo_que_va_a_salir_se_cuenta_entero() {
        let que = Pregunta::Mandar {
            sitio: "otra.example".into(),
            otra: true,
            manda: true,
            boton: "Buscar".into(),
            datos: vec![
                ("nombre".into(), "Ana Ruiz".into()),
                ("oculto".into(), "Ana Ruiz".into()),
            ],
        };
        let t = tarjeta(&que);
        assert_eq!(
            (t.que.as_str(), t.verbo),
            ("Mandar esto a otra.example", "Mandarlo")
        );
        assert_eq!(
            t.donde,
            "Va a otra.example, que no es la web en la que estaba, al pulsar «Buscar»\n• nombre: Ana Ruiz\n• oculto: Ana Ruiz"
        );
    }

    #[test]
    fn de_un_mando_se_sabe_que_hace_su_formulario() {
        let con = |envia: &str, tipo: &str, papel: &str, nombre: &str| {
            hace(&Elemento {
                asa: Asa { vuelta: 1, n: 0 },
                marco: String::new(),
                crudo: pagina::Crudo {
                    etiqueta: "button".into(),
                    envia: envia.into(),
                    tipo: tipo.into(),
                    papel: papel.into(),
                    nombre: nombre.into(),
                    ..pagina::Crudo::default()
                },
            })
        };
        assert_eq!(con("trae", "submit", "", "Ir").envia, Envia::Trae);
        assert_eq!(con("manda", "submit", "", "Ir").envia, Envia::Manda);
        assert_eq!(con("otra cosa", "submit", "", "Ir").envia, Envia::Manda);
        assert!(con("", "button", "switch", "Avisos").se_queda);
        assert!(con("", "search", "", "").buscador && !con("", "text", "", "Nombre").buscador);
        assert!(con("", "button", "", "Borrar").suena && !con("", "button", "", "Mapas").suena);
    }

    #[test]
    fn de_un_trozo_se_dice_que_esta_dentro_y_de_lo_aislado_que_no_es_de_la_web() {
        let trozo = tarjeta(&Pregunta::Trozo(de_quien("pagos.example")));
        assert_eq!(trozo.que, "Usar pagos.example");
        assert!(trozo.donde.contains("dentro de esta página"));
        assert!(!trozo.donde.contains("ha pasado"));
        let aislados = ["aislado:1:web.example", "aislado:2:web.example"].map(de_quien);
        assert_ne!(aislados[0], aislados[1]);
        for a in aislados {
            assert!(a.contains("aislado de web.example"), "{a}");
        }
    }
}

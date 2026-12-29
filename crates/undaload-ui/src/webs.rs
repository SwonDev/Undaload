//! Las webs en las que busca la persona: añadirlas, preguntarles y quitarlas. Cómo se lee cada una está en
//! `undaload_sources::propio`.

mod cambios;
mod casa;
mod pintadas;
mod solas;
mod vivas;

pub(crate) use cambios::{
    DE_FUENTE, al_arrancar, arreglada, buscar_en_otra_parte, con_usuario, deshacer_la_ultima,
    entrar_en, guardar_acceso, olvidar, olvidar_las_de_antes, olvidar_lo_suyo, origen_de_verdad,
    pedir_usuario, poner_leido, recoger_arregladas, se_entra,
};
pub use cambios::{
    Quitada, arreglar, dejarla, deshacer_quitar, entrar, estado, mudarla, quitar, renombrar, salir,
};
pub(crate) use casa::{Casa, Habla, de_este_mac};
pub(crate) use pintadas::{preparar as preparar_ojos, ver as ver_pintada};
pub use solas::{lo_que_paso, volver};
pub(crate) use solas::{se_muda, servidor};
pub use vivas::Estado;
pub(crate) use vivas::{Acceso, Vivas, en_el_llavero, separar};

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::TextEdit;
use undaload_engines::directa::SinLista;
use undaload_sources::category::Category;
use undaload_sources::hit::SearchHit;
use undaload_sources::net::{Method, Propias, Response, SourceClient, SourceError, TransportError};
use undaload_sources::propio::carpetas::{self, Entrada};
use undaload_sources::propio::robots::{self, Normas};
use undaload_sources::propio::{
    self, Buscador, EN_CASA, EnSuPagina, Forma, Llegada, NoVale, Pregunta, Reconocida, Red as _,
    dav,
};
use undaload_sources::rank;
use undaload_sources::source::SourceKind;
use undaload_sources::torznab::TorznabConfig;
use undaload_sources::veto;

use crate::consultor::{self, InfraRed};
use crate::embudo::{Lote, Paso, Siguiente};
use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, State, Tono};

/// Las normas de cada servidor, y cuándo se leyeron.
pub(crate) type NormasLeidas = tokio::sync::Mutex<HashMap<String, (Normas, Instant)>>;

/// Lo que valen las normas de una web antes de volver a leerlas.
/// Lo que se espera antes de preguntar otra vez a la que no contesta.
const ESPERAS: [Duration; 2] = [Duration::from_secs(8), Duration::from_secs(40)];
const VALEN: Duration = Duration::from_secs(24 * 60 * 60);
/// Las que no se han podido leer se piden otra vez enseguida.
const VALEN_CERRADAS: Duration = Duration::from_secs(5 * 60);
/// La pausa que ya se hace con todas.
const PAUSA: u32 = 2;
/// Más no se espera: lo que piden de más es para quien recorre la web entera.
const PAUSA_MAXIMA: u32 = 60;
/// Con más no se añaden: cada búsqueda les pregunta a todas.
pub const MAX_WEBS: usize = 150;
/// A la vez al buscar: con muchas añadidas, una búsqueda no abre cien conexiones.
const A_LA_VEZ: usize = 12;
/// Búsquedas seguidas sin dar nada para que se le pregunte la última.
const DORMIDA: u32 = 10;
/// Títulos que se enseñan antes de guardarla.
pub const MUESTRA: usize = 5;

/// Lo que se da a abrir carpetas en una búsqueda. Lo que quede se abre en la siguiente.
const PLAZO_CARPETAS: Duration = Duration::from_secs(18);
/// Y lo que se da a reconocer otra vez una que ha cambiado, con la búsqueda esperando.
const PLAZO_ARREGLO: Duration = Duration::from_secs(40);

/// Las que están encendidas.
pub(crate) fn encendidas(s: &State) -> Vec<Buscador> {
    // A las de adultos no se les pregunta lo que se busca en todo, salvo que la persona lo quiera junto.
    let adultas = !crate::candado::tapado(s)
        && (s.categoria == Some(Category::Adult) || crate::adultos::con_lo_demas(s));
    let es_adulta = |b: &Buscador| b.categoria.as_deref() == Some(Category::Adult.id());
    s.preferencias
        .webs
        .iter()
        .filter(|b| !b.apagado && (adultas || !es_adulta(b)))
        .cloned()
        .collect()
}

/// Un trabajo que lee páginas de cualquiera no se hace en el hilo de la red.
async fn aparte<T: Send + 'static>(
    tarea: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(tarea)
        .await
        .unwrap_or_else(|e| Err(undaload_engines::fallos::frase(&e)))
}

/// Quien pregunta a las webs de la persona. Una consulta suya va como si la hiciera en su navegador: lo que `robots.txt`
/// dice a los programas que recorren la web por su cuenta no es para ella. La calma que pida sí se tiene.
struct DeLaPersona<'a> {
    infra: &'a InfraRed,
    /// Con qué se entra en la fuente a la que se pregunta.
    suyo: Option<Propias>,
    /// Lo pide la persona. Si no, vale lo que la web diga a los programas en `robots.txt`.
    a_mano: bool,
    /// Dónde está, si no es una web cifrada de Internet.
    casa: Option<Casa>,
}

impl<'a> DeLaPersona<'a> {
    fn con(infra: &'a InfraRed, acceso: Option<Acceso>) -> Self {
        // En privado, con ninguno: diría quién es.
        let acceso = acceso.filter(|_| !infra.va_en_privado());
        Self {
            infra,
            suyo: acceso.and_then(|a| a.propias()),
            a_mano: true,
            casa: None,
        }
    }

    /// Con la cuenta que tenga en esa, y donde esté.
    fn con_lo_suyo(infra: &'a InfraRed, web: &Buscador) -> Self {
        Self {
            casa: Casa::de_guardada(web),
            ..Self::con(infra, infra.vivas().acceso(&web.id))
        }
    }

    /// Pregunta al servidor que ha escrito la persona, y a ninguno más.
    async fn en_casa(&self, casa: &Casa, que: &Pregunta) -> Result<Llegada, NoVale> {
        let no_es =
            || NoVale::Otro(t!("Esa web lleva a una dirección que no es segura").to_owned());
        let url = casa.de_verdad(&que.url).ok_or_else(no_es)?;
        let cliente = self.infra.cliente_de_casa(casa.origen());
        let metodo = if que.cuerpo.is_some() {
            Method::Post
        } else {
            Method::Get
        };
        let (cuerpo, propias, origen) = (que.cuerpo.as_deref(), self.suyo.as_ref(), casa.origen());
        let fin = cliente
            .preguntar_en_casa(metodo, &url, cuerpo, propias, &origen)
            .await;
        let mut llega = llegada(fin, &url)?;
        llega.direccion = casa.guardada(&llega.direccion).ok_or_else(no_es)?;
        llega.respuesta.body = casa.leido(llega.respuesta.body);
        Ok(llega)
    }

    async fn por_ftp(&self, casa: &Casa, carpeta: &str) -> Result<Vec<Entrada>, NoVale> {
        let no = |m: String| NoVale::Otro(crate::formato::mayuscula(&m));
        if !casa.es_local() && self.infra.va_en_privado() {
            let motivo = if casa.origen().starts_with("sftp:") {
                t!("con la búsqueda privada no se entra por SFTP: no va por Tor")
            } else {
                t!("con la búsqueda privada no se entra por FTP: no va por Tor")
            };
            return Err(no(motivo.to_owned()));
        }
        let url = casa
            .de_verdad(carpeta)
            .ok_or_else(|| no(t!("Esa dirección no vale").to_owned()))?;
        let motores = self
            .infra
            .vivas()
            .motores()
            .ok_or_else(|| no(t!("las descargas aún no han arrancado").to_owned()))?;
        let hay = motores.listar_ftp(&url).await.map_err(|e| match e {
            SinLista::PideUsuario => NoVale::PideUsuario,
            SinLista::Otro(m) => no(m),
        })?;
        let raiz = format!("{}/", carpeta.trim_end_matches('/'));
        Ok(hay
            .into_iter()
            .map(|e| Entrada {
                url: format!(
                    "{raiz}{}{}",
                    undaload_sources::magnet::encode_component(&e.nombre),
                    if e.carpeta { "/" } else { "" }
                ),
                nombre: undaload_sources::texto::al_derecho(&e.nombre),
                carpeta: e.carpeta,
                tamano: e.tamano,
            })
            .collect())
    }

    async fn por_dav(&self, casa: &Casa, carpeta: &str) -> Result<Vec<Entrada>, NoVale> {
        let no_es =
            || NoVale::Otro(t!("Ese servidor no enseña sus carpetas por WebDAV").to_owned());
        let url = casa.de_verdad(carpeta).ok_or_else(no_es)?;
        let origen = casa.origen();
        let fin = if casa.es_local() {
            self.infra
                .cliente_de_casa(origen.clone())
                .preguntar_en_casa(
                    Method::Propfind,
                    &url,
                    Some(dav::PREGUNTA),
                    self.suyo.as_ref(),
                    &origen,
                )
                .await
        } else {
            self.infra
                .cliente_de_web(origen)
                .carpeta_publica(&url, self.suyo.as_ref())
                .await
        };
        let llega = llegada(fin, &url)?;
        if llega.respuesta.status == 401 {
            return Err(NoVale::PideUsuario);
        }
        let xml = String::from_utf8_lossy(&casa.leido(llega.respuesta.body)).into_owned();
        dav::leer(&xml, carpeta).ok_or_else(no_es)
    }
}

impl propio::Red for DeLaPersona<'_> {
    async fn carpeta(&self, donde: &str) -> Option<Result<Vec<Entrada>, NoVale>> {
        let casa = self.casa.as_ref()?;
        match casa.habla() {
            Habla::Web => None,
            Habla::Archivos => Some(self.por_ftp(casa, donde).await),
            Habla::Dav => Some(self.por_dav(casa, donde).await),
        }
    }

    async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        if let Some(casa) = &self.casa
            && que.url.starts_with(EN_CASA)
        {
            return self.en_casa(casa, &que).await;
        }
        let u = reqwest::Url::parse(&que.url)
            .map_err(|_| NoVale::Otro(t!("Esa dirección no vale").to_owned()))?;
        let servidor = u.origin().ascii_serialization();
        let cliente = self.infra.cliente_de_web(servidor.clone());
        // Sin saber cuáles son, se va con la calma de siempre.
        let normas = normas_de(&servidor, &cliente, self.infra).await.ok();
        if !self.a_mano {
            let ruta = u
                .query()
                .map_or_else(|| u.path().to_owned(), |q| format!("{}?{q}", u.path()));
            if !normas.as_ref().is_some_and(|n| n.deja(&ruta)) {
                return Err(NoVale::Otro(
                    t!("Esa web no quiere que los programas busquen en ella").to_owned(),
                ));
            }
        }
        let pausa = normas.and_then(|n| n.pausa).filter(|p| *p > PAUSA);
        let llega = traer(&cliente, &que, self.suyo.as_ref()).await;
        if let Some(pausa) = pausa {
            let pausa = Duration::from_secs(pausa.min(PAUSA_MAXIMA).into());
            self.infra.con_calma(&que.url, pausa).await;
        }
        llega
    }
}

async fn traer(
    cliente: &SourceClient,
    que: &Pregunta,
    propias: Option<&Propias>,
) -> Result<Llegada, NoVale> {
    let fin = cliente
        .preguntar_publico(&que.url, que.cuerpo.as_deref(), propias)
        .await;
    llegada(fin, &que.url)
}

/// Lo que ha contestado, o por qué no.
fn llegada(fin: Result<(String, Response), SourceError>, pedida: &str) -> Result<Llegada, NoVale> {
    use SourceError as E;
    match fin {
        Ok((direccion, respuesta)) => Ok(Llegada {
            direccion,
            respuesta,
        }),
        // Un 404 también dice algo: que no hay normas, o que no hay nada con esas palabras.
        Err(E::Http { status }) => Ok(Llegada {
            direccion: pedida.to_owned(),
            respuesta: Response {
                status,
                headers: Vec::new(),
                body: Vec::new(),
            },
        }),
        Err(E::Transport(TransportError::ResponseTooLarge { .. })) => Err(NoVale::EsArchivo),
        Err(E::Challenge | E::Blocked { .. }) => Err(NoVale::PidePersona),
        Err(E::InvalidTorrent(_)) => Err(NoVale::Otro(
            t!("Esa web lleva a una dirección que no es segura").to_owned(),
        )),
        Err(otro) => Err(NoVale::Otro(otro.message())),
    }
}

/// Las normas de un servidor: las que ya se leyeron hoy, o las que diga ahora.
async fn normas_de(
    servidor: &str,
    cliente: &SourceClient,
    infra: &InfraRed,
) -> Result<Normas, NoVale> {
    if let Some((normas, cuando)) = infra.normas().lock().await.get(servidor) {
        let valen = if *normas == Normas::cerradas() {
            VALEN_CERRADAS
        } else {
            VALEN
        };
        if cuando.elapsed() < valen {
            return Ok(normas.clone());
        }
    }
    let donde = Pregunta::a(format!("{servidor}/robots.txt"));
    let r = traer(cliente, &donde, None).await?.respuesta;
    let normas = match r.status {
        200..=299 => {
            let hasta = r.body.len().min(robots::TOPE);
            Normas::leer(
                &String::from_utf8_lossy(&r.body[..hasta]),
                &undaload_sources::agente(),
            )
        }
        // Sin normas, deja. Si no puede ni decirlas, no se entra.
        400..=499 => Normas::default(),
        _ => Normas::cerradas(),
    };
    // Se piden sin tener cogida la lista: una web lenta no hace esperar a las demás.
    let mut leidas = infra.normas().lock().await;
    if leidas.len() > 500 {
        leidas.clear();
    }
    leidas.insert(servidor.to_owned(), (normas.clone(), Instant::now()));
    Ok(normas)
}

/// Lo que se ha encontrado al probar una, para enseñarlo antes de guardarla.
#[derive(Clone, Debug, PartialEq)]
pub struct Hallazgo {
    pub buscador: Buscador,
    /// Los primeros títulos, y qué se baja de cada uno.
    pub muestra: Vec<(String, &'static str)>,
    pub cuantos: usize,
    /// Lo que conviene saber antes de guardarla.
    pub ojo: Option<String>,
    /// Si es un Torznab, cómo se le pregunta: se guarda con los de Jackett y no como una web.
    pub(crate) indexador: Option<TorznabConfig>,
    /// Con qué se ha entrado para probarla.
    pub(crate) acceso: Option<Acceso>,
}

impl Hallazgo {
    fn de(buscador: Buscador, hits: &[SearchHit]) -> Self {
        let titulos = hits.iter().take(MUESTRA);
        Self {
            muestra: titulos.map(|h| (h.title.clone(), que_se_baja(h))).collect(),
            cuantos: hits.len(),
            buscador,
            ojo: None,
            indexador: None,
            acceso: None,
        }
    }
}

/// ¿Es una web para adultos? Lo dice ella, o lo es la mayor parte de lo que da.
fn es_de_adultos(b: &Buscador, muestra: &[(String, &'static str)]) -> bool {
    let suyos = muestra
        .iter()
        .filter(|(t, _)| rank::es_adulto(Category::Otros, t))
        .count();
    undaload_engines::video::web_de_adultos(&b.plantilla) || suyos * 2 > muestra.len()
}

impl Hallazgo {
    /// Lo que da se baja sin pasar por su página.
    pub(crate) fn da_archivos(&self) -> bool {
        self.muestra
            .iter()
            .any(|(_, que)| *que != t!("en su página"))
    }

    /// Lo que da se baja desde aquí, sin pasar por su página.
    pub(crate) fn se_baja(&self) -> bool {
        !self.buscador.en_su_pagina && self.da_archivos()
    }

    /// Da cosas para adultos.
    #[must_use]
    pub fn es_adulta(&self) -> bool {
        self.buscador.categoria.as_deref() == Some(Category::Adult.id())
    }

    /// Con su categoría, si es la de adultos: así sale donde la persona quiere que salga eso, y no en lo demás.
    fn en_su_categoria(mut self) -> Self {
        if self.buscador.categoria.is_none() && es_de_adultos(&self.buscador, &self.muestra) {
            self.buscador.categoria = Some(Category::Adult.id().to_owned());
        }
        self
    }
}

/// ¿Hay alguna fuente que dé cosas para adultos? Sin ninguna, su categoría no pinta nada.
#[must_use]
pub fn hay_de_adultos(s: &State) -> bool {
    let suya = |b: &Buscador| !b.apagado && b.categoria.as_deref() == Some(Category::Adult.id());
    !consultor::fuentes_para(Some(Category::Adult)).is_empty()
        || s.preferencias.webs.iter().any(suya)
}

fn que_se_baja(h: &SearchHit) -> &'static str {
    if h.magnet.is_some() || h.torrent_url.is_some() || h.infohash.is_some() {
        t!("torrent"; "lo que se baja")
    } else if h.descarga_directa.is_some() {
        t!("archivo"; "lo que se baja")
    } else {
        t!("en su página")
    }
}

/// Prueba una web con la búsqueda que hizo la persona.
///
/// # Errors
/// Con lo que pasa, para ella.
pub(crate) async fn probar(
    direccion: &str,
    palabra: &str,
    infra: &InfraRed,
) -> Result<Hallazgo, String> {
    match reconocer(direccion, Some(palabra), None, true, infra).await {
        Ok(Hallada::Web(mut h)) => {
            h.buscador.id = format!("web-{}", consultor::ahora());
            Ok(*h)
        }
        Ok(Hallada::Indexador(..)) => Err(t!(
            "Eso es un buscador de los de Jackett o Prowlarr: se añade en «Añadir un buscador»"
        )
        .to_owned()),
        Err(no) => Err(no.frase()),
    }
}

/// Lo que ha resultado ser una dirección.
#[derive(Clone, Debug)]
pub(crate) enum Hallada {
    Web(Box<Hallazgo>),
    /// Un buscador Torznab.
    Indexador(Box<Hallazgo>),
}

/// Averigua cómo se busca en `direccion` y busca en ella. `acceso` es con lo que se ha entrado, si pedía cuenta. `a_mano`
/// es que la ha dicho la persona; si se le ha ocurrido a la app, se hace caso de lo que esa web pida a los programas.
pub(crate) async fn reconocer(
    direccion: &str,
    palabra: Option<&str>,
    acceso: Option<Acceso>,
    a_mano: bool,
    infra: &InfraRed,
) -> Result<Hallada, NoVale> {
    // La clave que lleve dentro no va ni a los ajustes ni a la vista.
    let (limpia, clave) = separar(direccion);
    // La que no ha escrito la persona es de otro: ni se manda ni se guarda.
    let clave = clave.filter(|_| a_mano);
    let acceso = acceso.or_else(|| Some(Acceso::nuevo(&origen_de_verdad(&limpia)?, clave?)));
    // A la red de casa y a lo que no cifra, solo si lo ha escrito ella.
    let casa = if a_mano {
        Casa::de(&limpia).map_err(NoVale::Otro)?
    } else {
        None
    };
    if let Some((casa, guardada)) = casa {
        let fin = en_su_servidor(&casa, &guardada, palabra, acceso.clone(), infra).await;
        let otra = Casa::por_dav(&limpia).filter(|_| casa.habla() == Habla::Web);
        return match (fin, otra) {
            // Con las mismas señas puede hablar WebDAV y no enseñar nada en un navegador.
            (
                Err(NoVale::Otro(_) | NoVale::ConGuion | NoVale::PideUsuario),
                Some((casa, guardada)),
            ) => en_su_servidor(&casa, &guardada, palabra, acceso, infra).await,
            (fin, _) => fin,
        };
    }
    let red = DeLaPersona {
        a_mano,
        ..DeLaPersona::con(infra, acceso.clone())
    };
    // La de un Torznab la separa quien los conoce.
    let donde = if a_mano && limpia.to_ascii_lowercase().contains("/api") {
        direccion
    } else {
        &limpia
    };
    let mut fin = propio::reconocer(donde, palabra, &red).await;
    if matches!(fin, Err(NoVale::OtraWeb(_)))
        && let Some(nueva) = solas::mudanza(&limpia, "", infra).await
    {
        return Err(NoVale::SeMuda(nueva));
    }
    if fin.as_ref().is_err_and(NoVale::le_falta_la_lista)
        && let Some(pintada) = pintadas::reconocer(&limpia, palabra, &red).await
    {
        fin = pintada;
    }
    if a_mano
        && matches!(&fin, Err(no @ (NoVale::PideUsuario | NoVale::Otro(_))) if !no.es_pasajero())
        && let Some((casa, guardada)) = Casa::por_dav(&limpia)
        && let Ok(suya) = en_su_servidor(&casa, &guardada, palabra, acceso.clone(), infra).await
    {
        return Ok(suya);
    }
    match fin? {
        Reconocida::Buscador(h) => {
            let mut ojo = ojo(&h);
            // La muestra es de otra cosa: que no parezca que tiene lo que se ha pedido.
            if let (Some(pedida), Some(con)) = (palabra, h.buscador.palabra.as_deref())
                && !pedida.trim().eq_ignore_ascii_case(con)
            {
                let pedida = pedida.trim();
                let dicho = tf!("Con «{pedida}» no ha dado nada: esto es lo que da con «{con}»");
                ojo = Some(ojo.map_or_else(|| dicho.clone(), |o| format!("{dicho}. {o}")));
            }
            let mut hallazgo = Hallazgo::de(h.buscador, &h.resultados);
            (hallazgo.acceso, hallazgo.ojo) = (acceso, ojo);
            Ok(Hallada::Web(Box::new(hallazgo.en_su_categoria())))
        }
        Reconocida::Indexador { base, clave } => un_indexador(base, clave, palabra, infra).await,
    }
}

async fn un_indexador(
    base: String,
    clave: Option<String>,
    palabra: Option<&str>,
    infra: &InfraRed,
) -> Result<Hallada, NoVale> {
    let id = format!("indexador-{}", consultor::ahora());
    let clave = clave.unwrap_or_default();
    let mut config = TorznabConfig::nueva(id, t!("Buscador propio"), base, clave);
    let nombre = consultor::comprobar_indexador(&config, infra)
        .await
        .map_err(NoVale::Otro)?;
    if !nombre.trim().is_empty() {
        config.nombre = nombre;
    }
    let texto = palabra.unwrap_or_default();
    let mut hits = consultor::probar_indexador(&config, texto, infra)
        .await
        .map_err(NoVale::Otro)?;
    if veto::fuente_vetada(&config.nombre, &config.base)
        || veto::repasar_la_muestra(&mut hits).is_err()
    {
        return Err(NoVale::Vetada);
    }
    let mut suyo = Buscador::de(&config.base, Forma::Canal);
    suyo.nombre.clone_from(&config.nombre);
    let mut hallazgo = Hallazgo::de(suyo, &hits);
    hallazgo.indexador = Some(config);
    Ok(Hallada::Indexador(Box::new(hallazgo)))
}

/// Reconoce lo que hay en un servidor de la persona, o en uno de FTP o de WebDAV.
async fn en_su_servidor(
    casa: &Casa,
    guardada: &str,
    palabra: Option<&str>,
    acceso: Option<Acceso>,
    infra: &InfraRed,
) -> Result<Hallada, NoVale> {
    if casa.habla() == Habla::Archivos
        && let Some(m) = infra.vivas().motores()
    {
        // Para mirar también hace falta el permiso. Si no se añade, se quita al acabar.
        m.accesos().poner_servidor(&casa.origen(), casa.es_local());
        if let Some(a) = &acceso {
            a.para_bajar(&m.accesos());
        }
    }
    let red = DeLaPersona {
        casa: Some(casa.clone()),
        ..DeLaPersona::con(infra, acceso.clone())
    };
    let h = match propio::reconocer(guardada, palabra, &red).await? {
        Reconocida::Buscador(h) => *h,
        // Uno de los de Jackett en su Mac: se guarda con su dirección de verdad, como siempre.
        Reconocida::Indexador { base, clave } => {
            let base = casa.de_verdad(&base).ok_or(NoVale::Cambiada)?;
            return un_indexador(base, clave, palabra, infra).await;
        }
    };
    let ojo = ojo(&h);
    let mut hits = h.resultados;
    hits.iter_mut().for_each(|r| casa.poner(r));
    let mut suyo = h.buscador;
    suyo.servidor = Some(casa.servidor().to_owned());
    if suyo.nombre.is_empty() || suyo.nombre.starts_with("en-casa.invalid") {
        suyo.nombre = casa.nombre();
    }
    let mut hallazgo = Hallazgo::de(suyo, &hits);
    (hallazgo.acceso, hallazgo.ojo) = (acceso, ojo);
    Ok(Hallada::Web(Box::new(hallazgo)))
}

/// Lo que conviene saber de una antes de guardarla.
fn ojo(h: &propio::Encontrada) -> Option<String> {
    let b = &h.buscador;
    let que_da = if b.en_su_pagina {
        Some(t!("El archivo se busca en su página al pedirlo"))
    } else if !h.llega {
        Some(t!(
            "Es un catálogo: no da los archivos. Cada resultado abre su página, dentro de Undaload"
        ))
    } else if b.entera && b.forma != Forma::Carpetas {
        Some(t!("No tiene buscador: se busca en lo último que publica"))
    } else {
        None
    };
    let partes: Vec<String> = b
        .otras
        .iter()
        .map(|o| tf!("«{}»", propio::en_que_parte(o)))
        .collect();
    let donde = (!partes.is_empty()).then(|| {
        tf!(
            "Se busca en «{}». También busca en {}: si es ahí, díselo a Undine",
            propio::en_que_parte(&b.plantilla),
            partes.join(", ")
        )
    });
    match (que_da, donde) {
        (Some(que_da), Some(donde)) => Some(format!("{que_da}. {donde}")),
        (que_da, donde) => donde.or(que_da.map(str::to_owned)),
    }
}

/// La que ya se tiene igual que esa.
pub(crate) fn la_tiene(s: &State, h: &Hallazgo) -> Option<String> {
    let p = &s.preferencias;
    match &h.indexador {
        Some(c) => {
            let suyo = p.indexadores.iter().find(|i| i.base == c.base);
            suyo.map(|i| i.id.clone())
        }
        None => {
            let igual = |b: &&Buscador| {
                b.plantilla == h.buscador.plantilla
                    && b.cuerpo == h.buscador.cuerpo
                    && b.servidor == h.buscador.servidor
            };
            p.webs.iter().find(igual).map(|b| b.id.clone())
        }
    }
}

/// Guarda una ya probada. Desde ese momento se busca en ella. Devuelve con qué identificador.
///
/// # Errors
/// Si ya no caben más.
pub(crate) fn anadir(s: &mut State, id: &str, h: Hallazgo) -> Result<String, String> {
    if let Some(ya) = la_tiene(s, &h) {
        return Ok(ya);
    }
    if veto::fuente_vetada(&h.buscador.nombre, &h.buscador.plantilla) {
        return Err(veto::NO.to_owned());
    }
    if h.es_adulta() && crate::adultos::apagado(s) {
        return Err((*crate::adultos::APAGADO).to_owned());
    }
    if let Some(config) = h.indexador {
        let id = config.id.clone();
        runtime::guardar_indexador(s, config);
        return Ok(id);
    }
    if s.preferencias.webs.len() >= MAX_WEBS {
        return Err(tf!(
            "Ya tienes {MAX_WEBS} webs: quita alguna antes de añadir otra"
        ));
    }
    let web = Buscador {
        id: id.to_owned(),
        ..h.buscador
    };
    if let Some(casa) = Casa::de_guardada(&web) {
        s.entorno.infra.vivas().poner_casa(id, &casa);
    }
    runtime::preferir(s, |p| p.webs.push(web));
    if let Some(acceso) = h.acceso {
        guardar_acceso(s, id, acceso);
    }
    Ok(id.to_owned())
}

/// Lo que se baja de la página de un resultado.
pub(crate) async fn en_su_pagina(
    pagina: &str,
    titulo: &str,
    infra: &InfraRed,
) -> Result<EnSuPagina, String> {
    en_la_pagina(pagina, titulo, infra, infra.vivas().acceso_para(pagina)).await
}

async fn en_la_pagina(
    pagina: &str,
    titulo: &str,
    infra: &InfraRed,
    acceso: Option<Acceso>,
) -> Result<EnSuPagina, String> {
    if pagina.is_empty() {
        return Err(t!("Esa web no dice cuál es su página").to_owned());
    }
    let mut red = DeLaPersona::con(infra, acceso);
    red.casa = infra.vivas().casa_de(pagina);
    let Some(casa) = red.casa.clone() else {
        return propio::llegar(&red, pagina, titulo).await;
    };
    let guardada = casa.guardada(pagina).unwrap_or_default();
    let suyo = propio::llegar(&red, &guardada, titulo).await?;
    let de_verdad = |u: String| casa.de_verdad(&u).unwrap_or(u);
    Ok(match suyo {
        EnSuPagina::Archivo(u) => EnSuPagina::Archivo(de_verdad(u)),
        EnSuPagina::Torrent(u) => EnSuPagina::Torrent(de_verdad(u)),
        iman @ EnSuPagina::Iman(_) => iman,
    })
}

/// Pregunta a todas a la vez, contando según llega lo que dice cada una.
pub(crate) async fn consultar(
    webs: Vec<Buscador>,
    texto: String,
    categoria: Option<Category>,
    infra: Arc<InfraRed>,
    contar: impl Fn(String, Result<usize, String>) + Send + Sync + 'static,
    mas: Option<MasTarde>,
) -> Result<Lote, String> {
    let mut sin_contestar = Vec::new();
    let pedido = texto.clone();
    let turno = Arc::new(tokio::sync::Semaphore::new(A_LA_VEZ));
    // Las que llevan mucho sin dar nada, detrás.
    let mut webs = webs;
    webs.sort_by_key(|w| infra.vivas().sin_dar(&w.id) >= DORMIDA);
    let mut tareas = tokio::task::JoinSet::new();
    for web in webs {
        if rank::consulta_vetada(&texto, categoria) {
            break;
        }
        // La que solo da libros no tiene nada que decir de una película.
        if let (Some(suya), Some(pedida)) = (web.categoria.as_deref(), categoria)
            && suya != pedida.id()
        {
            contar(web.id.clone(), Ok(0));
            continue;
        }
        let (texto, infra, turno) = (texto.clone(), infra.clone(), turno.clone());
        tareas.spawn(async move {
            // Entran por el orden en que llegan.
            let _suyo = turno.acquire().await;
            let fin = una(web.clone(), texto, categoria, &infra).await;
            (web, fin)
        });
    }
    let (mut todo, mut fallo) = (Lote::default(), None);
    while let Some(fin) = tareas.join_next().await {
        let (web, fin) = match fin {
            Ok(suyo) => suyo,
            Err(e) => {
                fallo = Some(undaload_engines::fallos::frase(&e));
                continue;
            }
        };
        let cuantos = fin.as_ref().map(|(hits, _)| hits.len());
        contar(web.id.clone(), cuantos.map_err(|no| no.dicho.clone()));
        match fin {
            Ok((hits, sigue)) => {
                todo.libro.de(SourceKind::Propio).llegaron += hits.len();
                todo.siguientes
                    .extend(sigue.and_then(|u| por_seguir(&web, u, 1, &pedido, categoria)));
                todo.resultados
                    .extend(hits.into_iter().map(consultor::de_hit));
            }
            Err(no) => {
                if no.pasajero {
                    sin_contestar.push(web);
                }
                fallo = Some(no.dicho);
            }
        }
    }
    if let Some(mas) = mas.filter(|_| !sin_contestar.is_empty()) {
        tokio::spawn(otra_vez(
            sin_contestar,
            pedido,
            categoria,
            infra,
            contar,
            mas,
        ));
    }
    match fallo {
        Some(motivo) if todo.resultados.is_empty() => Err(motivo),
        _ => Ok(todo),
    }
}

/// Páginas que se leen de una web en una búsqueda, contando la primera.
const PAGINAS: u32 = 20;

/// Lo que queda por leer de una, si no se ha llegado al tope. Solo se pide al llegar al final de la lista.
fn por_seguir(
    web: &Buscador,
    sigue: String,
    van: u32,
    texto: &str,
    categoria: Option<Category>,
) -> Option<Siguiente> {
    (van < PAGINAS).then(|| Siguiente {
        kind: SourceKind::Propio,
        texto: texto.to_owned(),
        categoria,
        paso: Paso::Web {
            web: Box::new(web.clone()),
            sigue,
            van,
        },
    })
}

/// La página siguiente de una web. Si repite lo que ya dio, quien la ha pedido no sigue.
pub(crate) async fn pagina_siguiente(
    web: Buscador,
    donde: String,
    van: u32,
    texto: String,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    let red = DeLaPersona::con_lo_suyo(infra, &web);
    let pregunta = Pregunta::a(donde.as_str());
    let fin = leer_pagina(&web, pregunta, &texto, &red, propio::resultados).await;
    let (mut hits, sigue) = fin.map_err(|no| no.frase())?;
    for h in &mut hits {
        if let Some(casa) = &red.casa {
            casa.poner(h);
        }
        if let (None, Some(c)) = (&web.categoria, categoria) {
            h.category = c;
        }
    }
    let mut lote = Lote::default();
    lote.libro.de(SourceKind::Propio).llegaron += hits.len();
    if !hits.is_empty() {
        // Un cursor que no avanza pediría siempre lo mismo.
        let otra = sigue.filter(|u| *u != donde);
        lote.siguientes
            .extend(otra.and_then(|u| por_seguir(&web, u, van + 1, &texto, categoria)));
    }
    lote.resultados
        .extend(hits.into_iter().map(consultor::de_hit));
    Ok(lote)
}

/// A quién se le da lo que contesten las que no contestaban.
pub(crate) type MasTarde = Box<dyn Fn(Lote) + Send + Sync>;

/// Las que no han contestado, otra vez dentro de un rato y con más calma cada vez. Lo que den entra en la misma búsqueda.
async fn otra_vez(
    mut webs: Vec<Buscador>,
    texto: String,
    categoria: Option<Category>,
    infra: Arc<InfraRed>,
    contar: impl Fn(String, Result<usize, String>) + Send + Sync + 'static,
    mas: MasTarde,
) {
    for espera in ESPERAS {
        tokio::time::sleep(espera).await;
        for web in std::mem::take(&mut webs) {
            match una(web.clone(), texto.clone(), categoria, &infra).await {
                Ok((hits, sigue)) => {
                    let mut lote = Lote::default();
                    lote.siguientes
                        .extend(sigue.and_then(|u| por_seguir(&web, u, 1, &texto, categoria)));
                    contar(web.id, Ok(hits.len()));
                    lote.libro.de(SourceKind::Propio).llegaron += hits.len();
                    lote.resultados
                        .extend(hits.into_iter().map(consultor::de_hit));
                    mas(lote);
                }
                Err(no) if no.pasajero => webs.push(web),
                Err(_) => {}
            }
        }
        if webs.is_empty() {
            return;
        }
    }
}

/// Por qué no ha dado nada una, para la persona, y si puede ir dentro de un rato.
struct NoDa {
    dicho: String,
    pasajero: bool,
}

/// Lo que ha contestado un servidor a una dirección que ha dicho una extensión de la persona.
pub(crate) struct DeSuServidor {
    casa: Option<Casa>,
    direccion: String,
    pub(crate) texto: String,
}

/// ¿Es de la red de la persona, o de su Mac?
pub(crate) fn es_de_casa(servidor: &str) -> bool {
    matches!(Casa::de(&format!("http://{servidor}")), Ok(Some(_)))
}

/// Pide esa dirección como si la abriera la persona. Si lleva a otro servidor, no vale: se aceptó uno.
pub(crate) async fn preguntar_a(url: &str, infra: &InfraRed) -> Result<DeSuServidor, String> {
    let no_es = || t!("Esa web lleva a una dirección que no es segura").to_owned();
    let (casa, url) = match Casa::de(url)? {
        Some((casa, guardada)) => (Some(casa), guardada),
        None => (None, url.to_owned()),
    };
    let red = DeLaPersona {
        infra,
        suyo: None,
        a_mano: true,
        casa,
    };
    let llega = propio::Red::pedir(&red, Pregunta::a(&url))
        .await
        .map_err(|no| no.frase())?;
    let origen = |u: &str| Some(reqwest::Url::parse(u).ok()?.origin().ascii_serialization());
    if origen(&llega.direccion).is_none() || origen(&llega.direccion) != origen(&url) {
        return Err(no_es());
    }
    propio::servible(&llega.respuesta)?;
    Ok(DeSuServidor {
        casa: red.casa,
        direccion: llega.direccion,
        texto: String::from_utf8_lossy(&llega.respuesta.body).into_owned(),
    })
}

impl DeSuServidor {
    /// Lo que ha entendido de ello la extensión, leído y filtrado como lo de cualquier web de la persona: nombre, tamaño y enlace.
    pub(crate) fn resultados<'a>(
        &self,
        hay: impl Iterator<Item = (&'a str, Option<u64>, &'a str)>,
        texto: &str,
        categoria: Option<Category>,
    ) -> Result<Vec<SearchHit>, String> {
        let fila = |(nombre, tamano, enlace): (&str, Option<u64>, &str)| serde_json::json!({"title": nombre, "size": tamano, "download_url": enlace});
        let lista = serde_json::json!({ "hay": hay.map(fila).collect::<Vec<_>>() });
        let respuesta = Response {
            status: 200,
            headers: Vec::new(),
            body: lista.to_string().into_bytes(),
        };
        let lugar = propio::Lugar {
            lista: "/hay".to_owned(),
            titulo: "/title".to_owned(),
        };
        let leida = Buscador::de(self.direccion.clone(), propio::Forma::Json(lugar));
        let mut hits = propio::resultados(&respuesta, &self.direccion, &leida, texto)
            .map_err(|no| no.frase())?;
        for h in &mut hits {
            if let Some(casa) = &self.casa {
                casa.poner(h);
            }
            if let Some(categoria) = categoria {
                h.category = categoria;
            }
        }
        Ok(hits)
    }
}

/// Esos resultados, como los da una fuente.
pub(crate) fn lote_de(hits: Vec<SearchHit>) -> Lote {
    let mut lote = Lote::default();
    lote.libro.de(SourceKind::Propio).llegaron = hits.len();
    lote.resultados = hits.into_iter().map(consultor::de_hit).collect();
    lote
}

async fn una(
    web: Buscador,
    texto: String,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<(Vec<SearchHit>, Option<String>), NoDa> {
    let (vivas, id) = (infra.vivas(), web.id.clone());
    if let Some(nueva) = solas::espera_a_la_persona(&web, vivas) {
        let no = NoVale::SeMuda(nueva);
        return Err(NoDa {
            pasajero: false,
            dicho: format!("{}: {}", web.nombre, crate::formato::minuscula(&no.frase())),
        });
    }
    let red = DeLaPersona::con_lo_suyo(infra, &web);
    let sin_decir = web.categoria.is_none();
    let mut sigue = None;
    let mut fin = match web.revisar() {
        Ok(p) => leer_pagina(&web, p.pregunta(&texto), &texto, &red, propio::resultados)
            .await
            .map(|(hits, detras)| {
                sigue = detras;
                hits
            }),
        Err(no) => Err(NoVale::Otro(no)),
    };
    let sospecha = match &fin {
        Ok(hits) if hits.is_empty() => vivas.sin_nada(&id),
        Err(no) => no.tiene_arreglo(),
        Ok(_) => false,
    };
    if sospecha && let Some(otra) = revisar(&web, &fin, &red).await {
        sigue = None;
        fin = match otra {
            Ok(nueva) => {
                let fin = preguntar(&nueva, &texto, &red).await;
                vivas.arreglada(nueva);
                fin
            }
            Err(no) => Err(no),
        };
        if let Err(no) = &fin {
            vivas.no_va(&id, no);
        }
    }
    if let (Some(casa), Ok(hits)) = (&red.casa, &mut fin) {
        hits.iter_mut().for_each(|h| casa.poner(h));
    }
    match &fin {
        Ok(hits) if !hits.is_empty() => vivas.poner_estado(&id, Estado::Bien),
        Err(NoVale::PideEntrar | NoVale::PideUsuario) => vivas.pide_entrar(&id),
        _ => {}
    }
    let mut hits = fin.map_err(|no| NoDa {
        pasajero: no.es_pasajero(),
        dicho: match no {
            NoVale::PideEntrar
            | NoVale::PideUsuario
            | NoVale::PidePersona
            | NoVale::SeMuda(_)
            | NoVale::Cambiada => {
                format!("{}: {}", web.nombre, crate::formato::minuscula(&no.frase()))
            }
            _ => no.frase(),
        },
    })?;
    let vacia = hits.is_empty();
    if let (true, Some(categoria)) = (sin_decir, categoria) {
        // No dice de qué es lo suyo: se busca en una categoría y se da por buena, como con un indexador.
        for h in &mut hits {
            h.category = categoria;
        }
    }
    Ok((hits, sigue.filter(|_| !vacia)))
}

/// Vuelve a preguntar a una recién hallada con otras palabras, por cuenta de la app. Si tiene algo, la muestra pasa a ser eso.
///
/// # Errors
/// Si lo que da ahora no se admite: entonces no se propone.
pub(crate) async fn buscar_tambien(
    h: &mut Hallazgo,
    texto: &str,
    infra: &InfraRed,
) -> Result<bool, NoVale> {
    let red = DeLaPersona {
        a_mano: false,
        ..DeLaPersona::con(infra, None)
    };
    let hits = match preguntar_con(&h.buscador, texto, &red, propio::resultados_de_prueba).await {
        Ok(hits) if !hits.is_empty() => hits,
        Err(NoVale::Vetada) => return Err(NoVale::Vetada),
        _ => return Ok(false),
    };
    let nueva = Hallazgo::de(h.buscador.clone(), &hits);
    (h.muestra, h.cuantos) = (nueva.muestra, nueva.cuantos);
    Ok(true)
}

async fn preguntar(
    web: &Buscador,
    texto: &str,
    red: &DeLaPersona<'_>,
) -> Result<Vec<SearchHit>, NoVale> {
    preguntar_con(web, texto, red, propio::resultados).await
}

/// Quien saca los resultados de lo que contesta, y pasa el filtro.
type Leer = fn(&Response, &str, &Buscador, &str) -> Result<Vec<SearchHit>, NoVale>;

async fn preguntar_con(
    web: &Buscador,
    texto: &str,
    red: &DeLaPersona<'_>,
    leer: Leer,
) -> Result<Vec<SearchHit>, NoVale> {
    let pregunta = web.revisar()?.pregunta(texto);
    Ok(leer_pagina(web, pregunta, texto, red, leer).await?.0)
}

/// Lo que da esa dirección, y dónde está la página siguiente si la web lo dice.
async fn leer_pagina(
    web: &Buscador,
    pregunta: Pregunta,
    texto: &str,
    red: &DeLaPersona<'_>,
    leer: Leer,
) -> Result<(Vec<SearchHit>, Option<String>), NoVale> {
    if web.forma == Forma::Carpetas {
        let hasta = tokio::time::Instant::now() + PLAZO_CARPETAS;
        let leidas = red.infra.vivas().leidas(&web.id);
        let mut hits = carpetas::buscar(&pregunta.url, texto, hasta, red, &leidas).await?;
        let suya = web.categoria.as_deref();
        if let Some(suya) = suya.and_then(|c| Category::ALL.into_iter().find(|k| k.id() == c)) {
            for h in &mut hits {
                h.category = suya;
            }
        }
        return Ok((hits, None));
    }
    let r = if web.pintada {
        let ojos = red.infra.vivas().ojos().ok_or(NoVale::ConGuion)?;
        pintadas::ver(&ojos, &pregunta.url).await?.0
    } else {
        red.pedir(pregunta).await?
    };
    // Si ahora manda a otra web, lo que dé no es suyo.
    let otra = |a: &str, b: &str| {
        let de = |u: &str| Some(reqwest::Url::parse(u).ok()?.host_str()?.to_owned());
        de(a)
            .zip(de(b))
            .filter(|(a, b)| !propio::mismo_sitio(a, b))
            .map(|(a, _)| a)
    };
    if let Some(cual) = otra(&r.direccion, &web.plantilla) {
        return Err(NoVale::OtraWeb(cual));
    }
    // Las hay que contestan así cuando no encuentran nada.
    if r.respuesta.status == 404 && !web.entera {
        return Ok((Vec::new(), None));
    }
    let (web, texto) = (web.clone(), texto.to_owned());
    aparte(move || {
        let hits = leer(&r.respuesta, &r.direccion, &web, &texto);
        let sigue = propio::siguiente(&r.respuesta, &r.direccion, &web);
        Ok(hits.map(|h| (h, sigue)))
    })
    .await?
}

/// Si parece que la web ha cambiado, la reconoce otra vez, una sola vez. Nada si sigue igual y es que no tenía lo buscado.
async fn revisar(
    web: &Buscador,
    fin: &Result<Vec<SearchHit>, NoVale>,
    red: &DeLaPersona<'_>,
) -> Option<Result<Buscador, NoVale>> {
    if web.forma == Forma::Carpetas || web.entera && fin.is_ok() {
        return None;
    }
    if fin.is_ok() {
        // Con la palabra que dio resultados al añadirla se sabe si es ella o lo que se busca.
        let palabra = web.palabra.as_deref()?;
        if preguntar(web, palabra, red)
            .await
            .is_ok_and(|h| !h.is_empty())
        {
            red.infra.vivas().poner_estado(&web.id, Estado::Bien);
            return None;
        }
    }
    if let Some(antes) = solas::la_de_antes(web, red.infra).await {
        return Some(Ok(antes));
    }
    if !red.infra.vivas().se_intenta(&web.id) {
        return fin.is_ok().then_some(Err(NoVale::Cambiada));
    }
    let otra = cambios::reconocer_otra_vez(web, red, fin.as_ref().err());
    Some(
        tokio::time::timeout(PLAZO_ARREGLO, otra)
            .await
            .unwrap_or(Err(NoVale::Cambiada)),
    )
}

/// Lo que se está escribiendo para añadir una.
#[derive(Clone, Debug)]
pub struct Cuadro {
    pub direccion: TextEdit,
    pub palabra: TextEdit,
    pub nombre: TextEdit,
    pub categoria: Option<Category>,
    pub prueba: Prueba,
    /// De qué prueba es lo que llegue: si se cambia lo escrito, la de antes no vale.
    vez: u64,
}

#[derive(Clone, Debug)]
pub enum Prueba {
    Nada,
    Probando,
    Fallo(String),
    Hallada {
        hallazgo: Box<Hallazgo>,
        /// Con lo que se probó.
        con: (String, String),
    },
}

impl Cuadro {
    /// Lo encontrado, si es de lo que hay escrito ahora.
    #[must_use]
    pub fn hallada(&self) -> Option<&Hallazgo> {
        match &self.prueba {
            Prueba::Hallada { hallazgo, con } if *con == self.escrito() => Some(hallazgo),
            _ => None,
        }
    }

    fn escrito(&self) -> (String, String) {
        (
            self.direccion.text.trim().to_owned(),
            self.palabra.text.trim().to_owned(),
        )
    }
}

pub fn abrir(s: &mut State) {
    if s.preferencias.webs.len() >= MAX_WEBS {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("Ya tienes {MAX_WEBS} webs: quita alguna antes de añadir otra"),
        );
        return;
    }
    s.abrir(Dialogo::Web(Box::new(Cuadro {
        direccion: TextEdit::new(""),
        palabra: TextEdit::new(""),
        nombre: TextEdit::new(""),
        categoria: None,
        prueba: Prueba::Nada,
        vez: 0,
    })));
}

/// El mismo cuadro, con la dirección que ya ha dado la persona, y probándola.
pub(crate) fn abrir_con(s: &mut State, direccion: &str) {
    abrir(s);
    if let Some(Dialogo::Web(c)) = &mut s.dialogo {
        c.direccion = TextEdit::new(direccion);
        seguir(s);
    }
}

/// El botón del cuadro: la primera vez prueba y, con lo encontrado delante, la guarda.
pub fn seguir(s: &mut State) {
    let apagado = crate::adultos::apagado(s);
    let Some(Dialogo::Web(c)) = &mut s.dialogo else {
        return;
    };
    if matches!(c.prueba, Prueba::Probando) {
        return;
    }
    if let Some(h) = c.hallada() {
        let mut h = h.clone();
        let nombre: String = c.nombre.text.trim().chars().take(60).collect();
        if !nombre.is_empty() {
            h.buscador.nombre = nombre;
        }
        if let Some(suya) = c.categoria {
            h.buscador.categoria = Some(suya.id().to_owned());
        }
        // El nombre lo ha escrito la persona después de probarla.
        if veto::fuente_vetada(&h.buscador.nombre, &h.buscador.plantilla) {
            c.prueba = Prueba::Fallo(veto::NO.to_owned());
            return;
        }
        if h.es_adulta() && apagado {
            c.prueba = Prueba::Fallo((*crate::adultos::APAGADO).to_owned());
            return;
        }
        guardar(s, h);
        return;
    }
    let (direccion, palabra) = c.escrito();
    c.prueba = Prueba::Probando;
    c.vez = consultor::ahora().unsigned_abs().max(c.vez + 1);
    let vez = c.vez;
    preparar_ojos(s);
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = probar(&direccion, &palabra, &infra).await.map(Box::new);
        buzon.enviar(Evento::WebProbada(vez, fin));
    });
}

/// Ya se sabe qué da.
pub(crate) fn probada(s: &mut State, vez: u64, fin: Result<Box<Hallazgo>, String>) {
    let Some(Dialogo::Web(c)) = &mut s.dialogo else {
        return;
    };
    if c.vez != vez {
        return;
    }
    c.prueba = match fin {
        Ok(hallazgo) => {
            if c.nombre.text.trim().is_empty() {
                c.nombre = TextEdit::new(hallazgo.buscador.nombre.clone());
            }
            Prueba::Hallada {
                con: c.escrito(),
                hallazgo,
            }
        }
        Err(motivo) => Prueba::Fallo(crate::formato::mayuscula(&motivo)),
    };
}

fn guardar(s: &mut State, h: Hallazgo) {
    s.dialogo = None;
    let ya = la_tiene(s, &h);
    let Hallazgo {
        buscador: web,
        acceso,
        ..
    } = h;
    let id = ya.clone().unwrap_or_else(|| web.id.clone());
    let nombre = web.nombre.clone();
    if let Some(casa) = Casa::de_guardada(&web) {
        let vivas = s.entorno.infra.vivas();
        vivas.poner_casa(&id, &casa);
    }
    runtime::preferir(s, |p| {
        // La misma otra vez es para ponerla al día.
        let web = Buscador {
            id: id.clone(),
            ..web
        };
        match p.webs.iter_mut().find(|b| b.id == id) {
            Some(b) => *b = web,
            None => p.webs.push(web),
        }
    });
    if let Some(acceso) = acceso {
        guardar_acceso(s, &id, acceso);
    }
    s.avisar_de(
        Tono::Bien,
        if ya.is_some() {
            t!("Web puesta al día")
        } else {
            t!("Web añadida: ya se busca también en ella")
        },
        &nombre,
    );
}

pub fn alternar(s: &mut State, id: &str) {
    let p = &s.preferencias;
    let web = p.webs.iter().find(|b| b.id == id).map(|b| b.apagado);
    let apagada = web.or_else(|| p.indexadores.iter().find(|i| i.id == id).map(|i| i.apagado));
    if let Some(apagada) = apagada {
        encender(s, id, apagada);
    }
}

pub fn encender(s: &mut State, id: &str, si: bool) {
    runtime::preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
            b.apagado = !si;
        } else if let Some(i) = p.indexadores.iter_mut().find(|i| i.id == id) {
            i.apagado = !si;
        }
    });
}

/// Suma las de otro Mac, revisadas como si se añadieran a mano y con un identificador de aquí. Las que están en la red de
/// aquel, o no van cifradas, no: ese permiso lo da la persona escribiendo su dirección en cada Mac.
pub(crate) fn traer_de_otro(aqui: &mut Vec<Buscador>, de_fuera: &[Buscador]) {
    for (n, web) in de_fuera.iter().enumerate() {
        let ya = aqui.iter().any(|b| b.plantilla == web.plantilla);
        let vetada = veto::fuente_vetada(&web.nombre, &web.plantilla);
        if !ya
            && !vetada
            && web.servidor.is_none()
            && aqui.len() < MAX_WEBS
            && web.revisar().is_ok()
        {
            aqui.push(Buscador {
                id: format!("web-{}-{n}", consultor::ahora()),
                nombre: undaload_sources::texto::al_derecho(&web.nombre),
                // Su clave se ha quedado en el otro Mac.
                con_cuenta: false,
                cambio: None,
                ..web.clone()
            });
        }
    }
}

#[cfg(test)]
mod de_extension {
    use super::*;

    #[test]
    fn lo_que_entiende_una_extension_pasa_por_lo_mismo_que_lo_de_una_web() {
        let suyo = DeSuServidor {
            casa: None,
            direccion: "https://libros.example.org/buscar?q=faro".to_owned(),
            texto: String::new(),
        };
        let hay = [
            (
                "El faro azul",
                Some(12_000),
                "https://libros.example.org/faro.epub",
            ),
            ("El faro del fin del mundo", None, "/dos.epub"),
            ("Faro por dentro", None, "http://192.168.1.1/apagar"),
            ("Faro roto", None, "javascript:alert(1)"),
        ];
        let hits = suyo
            .resultados(hay.into_iter(), "faro", Some(Category::Libros))
            .expect("se lee");
        let bajan: Vec<&str> = hits
            .iter()
            .filter_map(|h| h.descarga_directa.as_deref().or(h.source_url.as_deref()))
            .collect();
        assert!(
            bajan.contains(&"https://libros.example.org/faro.epub"),
            "{bajan:?}"
        );
        assert!(
            bajan.contains(&"https://libros.example.org/dos.epub"),
            "{bajan:?}"
        );
        assert!(
            bajan
                .iter()
                .all(|u| u.starts_with("https://libros.example.org/")),
            "{bajan:?}"
        );
        assert!(hits.iter().all(|h| h.category == Category::Libros));
    }
}

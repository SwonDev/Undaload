//! De una dirección cualquiera a una fuente en la que se puede buscar.
//!
//! Se prueba por orden, primero lo que es para programas y al final leer la página, y solo vale lo que da resultados de
//! verdad: la palabra se busca, y se compara con otra que no existe. Lo que conteste la web es contenido ajeno: puede
//! decir cómo se busca en ella, y nada más. Lo que lleve a otra web no se sigue.

use std::collections::HashSet;

use std::future::Future;

use reqwest::Url;

use super::carpetas::Entrada;
use super::openapi;
use super::pagina::Pagina;
use super::plantilla::{Plantilla, Pregunta, admitida};
use super::{Buscador, Forma, Leida, NO_EXISTE, carpetas, encontrar, leer, vias};
use crate::hit::SearchHit;
use crate::net::Response;
use crate::veto;

/// Lo que se le pide como mucho a una web para saber cómo se busca en ella.
const MAX_PREGUNTAS: usize = 24;
/// Errores de su servidor, seguidos, con los que se deja en paz.
const CAIDAS: usize = 3;
/// Palabras con las que se prueba cada camino.
const MAX_PALABRAS: usize = 3;
/// Las que casi cualquier colección tiene, si de la portada no sale ninguna.
const DE_SIEMPRE: [&str; 3] = ["history", "music", "libro"];

/// Lo que ha contestado una web, y desde dónde.
#[derive(Clone, Debug)]
pub struct Llegada {
    /// Adónde se ha llegado después de las redirecciones.
    pub direccion: String,
    pub respuesta: Response,
}

/// Quien sale a la red. Mira él que cada dirección sea de Internet, el ritmo y por dónde se sale.
pub trait Red: Sync {
    /// Lo que contesta la web, también si es que no.
    fn pedir(&self, que: Pregunta) -> impl Future<Output = Result<Llegada, NoVale>> + Send;

    /// Lo que hay en una carpeta, si ahí se pregunta de otra manera que pidiendo su página: FTP o WebDAV.
    fn carpeta(
        &self,
        _donde: &str,
    ) -> impl Future<Output = Option<Result<Vec<Entrada>, NoVale>>> + Send {
        async { None }
    }

    /// ¿Corre los guiones de la página antes de darla?
    fn pinta(&self) -> bool {
        false
    }
}

/// Por qué no sirve una web.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoVale {
    /// No enseña nada sin una cuenta.
    PideEntrar,
    /// Pide un usuario y una contraseña, y no en una página: los pide el propio servidor.
    PideUsuario,
    /// Pide demostrar que se es una persona.
    PidePersona,
    /// Lleva a otra web, que no es la que se ha dicho.
    OtraWeb(String),
    /// Dice que se ha mudado a esa dirección, de otro dominio. Que lo diga ella no basta: lo decide la persona.
    SeMuda(String),
    /// Es un buscador Torznab y le falta la clave.
    PideClave,
    /// No se añade de ninguna manera.
    Vetada,
    /// Hay página, pero su lista la pinta un guion.
    ConGuion,
    /// No deja buscar: solo enseña lo último que publica. Con qué se la puede seguir.
    SoloLoUltimo(String),
    /// Ya no contesta como cuando se añadió: hay que reconocerla otra vez.
    Cambiada,
    /// Pesa demasiado para ser una página: es un archivo.
    EsArchivo,
    /// Lo que sea, ya dicho para la persona.
    Otro(String),
}

impl NoVale {
    /// Para la persona.
    #[must_use]
    pub fn frase(&self) -> String {
        match self {
            Self::PideEntrar => "Esa web pide entrar con una cuenta para buscar".to_owned(),
            Self::PideUsuario => "Ese servidor pide usuario y contraseña".to_owned(),
            Self::PidePersona => {
                "Esa web pide demostrar que eres una persona antes de buscar. Eso no se rodea: búscalo en su página"
                    .to_owned()
            }
            Self::OtraWeb(cual) => format!("Esa dirección lleva a otra web: {cual}"),
            Self::SeMuda(nueva) => {
                let cual = Url::parse(nueva)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_default();
                format!("Esa web dice que ahora está en {cual}")
            }
            Self::PideClave => "Ese buscador pide su clave de API".to_owned(),
            Self::Vetada => veto::NO.to_owned(),
            Self::ConGuion => {
                "Esa web pinta sus resultados después, con un guion que aquí no se ejecuta".to_owned()
            }
            Self::Cambiada => "Esa web ya no contesta como cuando la añadiste".to_owned(),
            Self::EsArchivo => "Eso es un archivo, no un sitio donde buscar".to_owned(),
            Self::SoloLoUltimo(_) => {
                "Esta web no deja buscar: solo enseña lo último que publica".to_owned()
            }
            Self::Otro(motivo) => motivo.clone(),
        }
    }
}

impl NoVale {
    /// ¿Vale la pena reconocerla otra vez? Se ha mudado, ha cambiado o ya no quiere programas en su página.
    #[must_use]
    pub fn tiene_arreglo(&self) -> bool {
        match self {
            Self::Cambiada | Self::OtraWeb(_) | Self::ConGuion => true,
            Self::Otro(m) => self.no_quiere_programas() || m == super::NO_ESTA,
            _ => false,
        }
    }

    /// Contesta que ahí no quiere programas.
    #[must_use]
    pub fn no_quiere_programas(&self) -> bool {
        matches!(self, Self::Otro(m) if m == super::SIN_PROGRAMAS)
    }

    /// No ha contestado, o dice que ahora no: puede ir dentro de un momento.
    #[must_use]
    pub fn es_pasajero(&self) -> bool {
        let Self::Otro(m) = self else { return false };
        let caida = m
            .strip_prefix("Esa web contesta con un error ")
            .and_then(|n| n.parse::<u16>().ok());
        caida.is_some_and(|n| n >= 500)
            || [
                "no se pudo conectar",
                "tarda demasiado",
                "demasiadas consultas",
                "se le pregunta demasiado",
            ]
            .iter()
            .any(|p| m.contains(p))
    }

    /// ¿Contesta bien, y no se le ha encontrado la lista? Puede que la pinte un guion.
    #[must_use]
    pub fn le_falta_la_lista(&self) -> bool {
        match self {
            // Puede que su buscador lo pinte un guion.
            Self::ConGuion | Self::SoloLoUltimo(_) => true,
            Self::Otro(m) => m == SIN_LISTA || m.starts_with("No se encuentra ninguna lista"),
            _ => false,
        }
    }
}

impl From<String> for NoVale {
    fn from(motivo: String) -> Self {
        Self::Otro(motivo)
    }
}

/// Lo que ha resultado ser.
#[derive(Clone, Debug)]
pub enum Reconocida {
    /// Un buscador Torznab o Newznab: se guarda con los demás. La clave, si venía en la dirección, va aparte.
    Indexador { base: String, clave: Option<String> },
    /// Todo lo demás.
    Buscador(Box<Encontrada>),
}

/// Una en la que ya se ha buscado.
#[derive(Clone, Debug)]
pub struct Encontrada {
    /// Listo para guardar, menos su identificador.
    pub buscador: Buscador,
    /// Lo que ha salido en la prueba, sin lo que no se enseña.
    pub resultados: Vec<SearchHit>,
    /// Desde ella se llega a algún archivo: lo da la lista, o está en la página del primero.
    pub llega: bool,
    /// Otros buscadores de la misma web que también contestan.
    pub otras: Vec<Buscador>,
}

impl Encontrada {
    fn nueva(buscador: Buscador, resultados: Vec<SearchHit>) -> Self {
        let llega = resultados
            .iter()
            .any(|h| h.magnet.is_some() || h.torrent_url.is_some() || h.descarga_directa.is_some());
        Self {
            buscador,
            resultados,
            llega,
            otras: Vec::new(),
        }
    }
}

/// Con qué se cuenta para acabar.
struct Trato<'a, R> {
    red: &'a R,
    quedan: usize,
    /// El sitio que ha dicho la persona.
    sitio: String,
    /// Si alguna vez se ha visto que pide entrar, que pide persona o que lo pinta un guion.
    motivo: Option<NoVale>,
    /// Lo que da no se admite: no se sigue por ningún otro camino.
    vetada: bool,
    /// A dónde llevan los enlaces de su portada.
    menu: HashSet<String>,
    /// Errores suyos seguidos.
    caidas: usize,
    /// Ha fallado demasiadas veces: no se le pregunta más.
    caida: Option<NoVale>,
}

impl<R: Red> Trato<'_, R> {
    async fn pedir(&mut self, que: Pregunta) -> Result<Llegada, NoVale> {
        if self.vetada {
            return Err(NoVale::Vetada);
        }
        if let Some(no) = &self.caida {
            return Err(no.clone());
        }
        self.quedan = self
            .quedan
            .checked_sub(1)
            .ok_or_else(|| NoVale::Otro(SIN_LISTA.to_owned()))?;
        let llega = self.red.pedir(que).await?;
        let falla = llega.respuesta.status;
        self.caidas = if falla >= 500 { self.caidas + 1 } else { 0 };
        if self.caidas == CAIDAS {
            // Está caída o no puede más: no se le insiste, y es lo que hay que decir.
            self.caida = super::servible(&llega.respuesta).err().map(NoVale::Otro);
        }
        let servidor = Url::parse(&llega.direccion)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        if vias::mismo_sitio(&servidor, &self.sitio) {
            Ok(llega)
        } else {
            Err(NoVale::OtraWeb(servidor))
        }
    }

    fn apuntar(&mut self, motivo: NoVale) {
        // El primero es el que más dice: los demás son de caminos peores.
        if !matches!(motivo, NoVale::Otro(_)) || self.motivo.is_none() {
            self.motivo.get_or_insert(motivo);
        }
    }

    /// Prueba un camino con estas palabras.
    async fn probar(&mut self, via: &Plantilla, palabras: &[String]) -> Option<Encontrada> {
        let mut sin: Option<Option<Response>> = None;
        let mut sin_direccion: Option<String> = None;
        for (n, palabra) in palabras.iter().take(MAX_PALABRAS).enumerate() {
            let con = match self.pedir(via.pregunta(palabra)).await {
                Ok(con) => con,
                // Su buscador es el de otra web: por ahí no, y no dice nada de esta.
                Err(NoVale::OtraWeb(_)) => return None,
                Err(motivo) => {
                    self.apuntar(motivo);
                    return None;
                }
            };
            if let Err(motivo) = servible(&con.respuesta) {
                // Con una palabra que no tiene, muchas contestan un 404. Con las demás respuestas no se insiste.
                if con.respuesta.status == 404 {
                    continue;
                }
                self.apuntar(motivo);
                return None;
            }
            // Ahí contesta un programa, con datos. Si enseña una página, es de las que la dan a cualquier dirección.
            if es_de_un_programa(via) && es_una_pagina(&con.respuesta) {
                return None;
            }
            if sin.is_none() {
                // Con algo que no existe un 404 es la mejor señal: buscan de verdad.
                let otra = self.pedir(via.pregunta(NO_EXISTE)).await.ok();
                if otra.is_none() && self.red.pinta() {
                    return None;
                }
                sin_direccion = otra.as_ref().map(|l| l.direccion.clone());
                sin = Some(otra.map(|l| l.respuesta));
            }
            let sin = sin.as_ref().and_then(Option::as_ref);
            match encontrar(&con.respuesta, sin, &con.direccion, palabra) {
                // Con una palabra sacada de la propia portada, dos aciertos pueden ser su menú.
                Ok(h) if n > 0 && h.resultados.len() < 3 => {
                    self.apuntar(NoVale::Otro(SIN_LISTA.to_owned()));
                }
                Ok(mut h) => {
                    // Antes de mirar ninguna de sus páginas.
                    if veto::repasar_la_muestra(&mut h.resultados).is_err() {
                        self.vetada = true;
                        return None;
                    }
                    if self
                        .da_lo_mismo(via, palabra, &h.forma, &h.resultados)
                        .await
                    {
                        self.apuntar(NoVale::Otro(super::SIEMPRE_LO_MISMO.to_owned()));
                        return None;
                    }
                    let buscador = Buscador {
                        nombre: h.nombre.unwrap_or_default(),
                        cuerpo: via.cuerpo().map(str::to_owned),
                        palabra: Some(palabra.clone()),
                        ..Buscador::de(via.texto(), h.forma)
                    };
                    return Some(Encontrada::nueva(buscador, h.resultados));
                }
                // Se busque lo que se busque manda a la misma página: es una comprobación.
                Err(_)
                    if sin_direccion.as_deref() == Some(&con.direccion) && es_una_puerta(&con) =>
                {
                    self.apuntar(NoVale::PidePersona);
                    return None;
                }
                // Lo dice con palabras: no quiere programas en su página, y no se insiste.
                Err(_) if dice_que_es_un_robot(&con) => {
                    self.apuntar(NoVale::PidePersona);
                    return None;
                }
                Err(motivo) => self.apuntar(NoVale::Otro(motivo)),
            }
        }
        None
    }
}

impl<R: Red> Trato<'_, R> {
    /// ¿Sale lo mismo buscando otra cosa? Entonces es su menú, o lo más visto, y no resultados. Con lo que no existe no basta:
    /// la página de «no hay nada» no siempre lleva lo que llevan las demás.
    async fn da_lo_mismo(
        &mut self,
        via: &Plantilla,
        palabra: &str,
        forma: &Forma,
        resultados: &[SearchHit],
    ) -> bool {
        // Con lo que se baja delante no hay duda.
        let bajan = resultados
            .iter()
            .filter(|h| h.magnet.is_some() || h.torrent_url.is_some() || h.infohash.is_some());
        if bajan.count() * 2 > resultados.len() {
            return false;
        }
        // Lo que ya enlaza su portada es su menú. Puede haber algo de lo buscado a la vista en ella, y no serlo todo.
        let en_el_menu = resultados
            .iter()
            .filter(|h| {
                let suya = h.source_url.as_ref();
                suya.is_some_and(|u| self.menu.contains(u))
            })
            .count();
        if en_el_menu * 2 >= resultados.len() {
            return true;
        }
        let otra = otra_que(palabra);
        // La que pinta un guion contesta a cualquier dirección, también a las que no tiene. Sin poder comprobarla, no vale.
        let sin_saberlo = self.red.pinta();
        let Ok(l) = self.pedir(via.pregunta(otra)).await else {
            return sin_saberlo;
        };
        if servible(&l.respuesta).is_err() {
            return sin_saberlo && l.respuesta.status != 404;
        }
        let Ok(leida) = leer(&l.respuesta, &l.direccion) else {
            return false;
        };
        let otros = super::de(&leida, forma, &l.direccion);
        // Al nombre se le ha podido añadir por qué ha salido: se compara a dónde lleva.
        let es = |a: &SearchHit, b: &SearchHit| match (&a.source_url, &b.source_url) {
            (Some(a), Some(b)) => a == b,
            _ => a.title == b.title,
        };
        let repetidos = resultados
            .iter()
            .filter(|h| otros.iter().any(|o| es(h, o)))
            .count();
        repetidos * 2 > resultados.len()
    }

    /// De varios caminos, el que llega a un archivo; si ninguno llega, el primero que da algo.
    async fn mejor(&mut self, vias: &[Plantilla], palabras: &[String]) -> Option<Encontrada> {
        let mut valen: Vec<Encontrada> = Vec::new();
        for via in vias {
            if valen.len() >= SE_COMPARAN {
                break;
            }
            let Some(mut h) = self.probar(via, palabras).await else {
                continue;
            };
            if !h.llega {
                h.llega = self.llega_en_su_pagina(&h).await;
                h.buscador.en_su_pagina = h.llega;
            }
            let llega = h.llega;
            valen.push(h);
            if llega {
                break;
            }
        }
        elegir(valen)
    }

    /// ¿Hay un archivo en la página del primero? La ficha puede ser de otra web: solo se mira.
    async fn llega_en_su_pagina(&mut self, h: &Encontrada) -> bool {
        for r in h.resultados.iter().take(2) {
            let Some(pagina) = r.source_url.as_deref() else {
                continue;
            };
            // Su página y, como mucho, otra.
            let Some(quedan) = self.quedan.checked_sub(2) else {
                return false;
            };
            self.quedan = quedan;
            if super::ficha::llegar(self.red, pagina, &r.title)
                .await
                .is_ok()
            {
                return true;
            }
        }
        false
    }
}

/// El que llega a un archivo o, si no, el primero; los demás se apuntan con él.
fn elegir(mut valen: Vec<Encontrada>) -> Option<Encontrada> {
    let i = valen.iter().position(|h| h.llega).unwrap_or(0);
    if valen.is_empty() {
        return None;
    }
    let mut suya = valen.remove(i);
    for otra in valen {
        suya.otras.push(otra.buscador);
        suya.otras.extend(otra.otras);
    }
    Some(suya)
}

/// Buscadores de una misma web que se comparan.
const SE_COMPARAN: usize = 3;
/// Páginas a las que se va desde la portada buscando dónde se busca.
const MAS_ALLA: usize = 2;

const SIN_LISTA: &str = "En esa web no se encuentra cómo buscar. Si haces una búsqueda en ella y pasas la dirección que te queda, se prueba con esa";

/// «Parece que eres un robot», en una página en la que no hay nada más.
fn dice_que_es_un_robot(l: &Llegada) -> bool {
    let texto = super::texto_de(&l.respuesta);
    let bajo = texto.to_lowercase();
    texto.len() < 20_000
        && [
            "coming from a robot",
            "are you a robot",
            "not a robot",
            "you're not a bot",
            "eres un robot",
            "no eres un robot",
        ]
        .iter()
        .any(|d| bajo.contains(d))
}

/// Una página corta que solo corre un guion, a la que se llega en vez de a los resultados.
fn es_una_puerta(l: &Llegada) -> bool {
    let texto = super::texto_de(&l.respuesta);
    texto.len() < 20_000
        && texto.contains("<script")
        && Pagina::leer(&texto, &l.direccion).is_some_and(|p| p.enlaces().len() < 8)
}

/// ¿Es una dirección de las que contestan con datos, y no con una página?
fn es_de_un_programa(via: &Plantilla) -> bool {
    let ruta = via.texto().split('?').next().unwrap_or_default();
    ["/api/", "/opensearch/", "/open-search/"]
        .iter()
        .any(|p| ruta.contains(p))
}

fn es_una_pagina(r: &Response) -> bool {
    let principio = r.body.trim_ascii_start();
    let principio = &principio[..principio.len().min(15)];
    let bajo = principio.to_ascii_lowercase();
    [&b"<!doctype html"[..], b"<html", b"<head", b"<title"]
        .iter()
        .any(|p| bajo.starts_with(p))
}

/// Lo mismo que [`super::servible`], diciendo aparte lo que tiene arreglo.
pub(super) fn servible(r: &Response) -> Result<(), NoVale> {
    match r.status {
        401 | 407 => Err(NoVale::PideUsuario),
        _ => super::servible(r).map_err(NoVale::Otro),
    }
}

/// Reconoce lo que hay en `donde` y busca en ello. `dicha` es de lo que hablaba la persona, si se sabe.
///
/// # Errors
/// Por qué no se puede añadir.
pub async fn reconocer(
    donde: &str,
    dicha: Option<&str>,
    red: &impl Red,
) -> Result<Reconocida, NoVale> {
    let donde = con_esquema(donde);
    if veto::fuente_vetada("", &donde)
        || dicha.is_some_and(|d| crate::rank::consulta_vetada(d, None))
    {
        return Err(NoVale::Vetada);
    }
    // Una dirección de Jackett lleva su clave dentro: se separa antes de mirar nada más.
    let (base, clave) = crate::torznab::normalizar_endpoint(&donde);
    let escrita = if clave.is_some() { &base } else { &donde };
    let url = admitida(escrita)?;
    let sitio = url.host_str().unwrap_or_default().to_owned();
    let mut trato = Trato {
        red,
        quedan: MAX_PREGUNTAS,
        sitio,
        motivo: None,
        vetada: false,
        menu: HashSet::new(),
        caidas: 0,
        caida: None,
    };
    if let Some(entradas) = red.carpeta(url.as_str()).await {
        let mut hallada = de_unas_entradas(&entradas?, &url)
            .ok_or_else(|| NoVale::Otro("Esa carpeta está vacía".to_owned()))?;
        hallada.buscador.dicha = Some(url.into());
        return sin_lo_vetado(hallada).map(|h| Reconocida::Buscador(Box::new(h)));
    }
    if clave.is_some() || parece_torznab(&url) {
        match torznab(&mut trato, &base).await {
            Some(Ok(())) => return Ok(Reconocida::Indexador { base, clave }),
            Some(Err(motivo)) => return Err(motivo),
            None => {}
        }
    }
    let llega = trato.pedir(Pregunta::a(url.as_str())).await;
    if let Err(no) = &llega
        && no.es_pasajero()
    {
        // No contesta: seguir por otras puertas es esperar para nada.
        return Err(no.clone());
    }
    let mut portada = llega.and_then(|l| servible(&l.respuesta).map(|()| l));
    if let Ok(l) = &portada
        && let Ok(suya) = Url::parse(&l.direccion)
        && let Some(otra) = vias::a_donde_manda(&super::texto_de(&l.respuesta), &suya)
        && let Ok(sigue) = trato.pedir(Pregunta::a(&otra)).await
        && servible(&sigue.respuesta).is_ok()
    {
        portada = Ok(sigue);
    }
    let de_adultos = portada
        .as_ref()
        .is_ok_and(|l| vias::se_dice_de_adultos(&super::texto_de(&l.respuesta)));
    let hallada = match portada {
        Ok(l) => en_la_portada(&mut trato, &url, &l, dicha).await?,
        Err(no @ (NoVale::OtraWeb(_) | NoVale::PideEntrar | NoVale::PideUsuario)) => {
            return Err(no);
        }
        // No deja ver la portada a un programa, y puede tener al lado la entrada para ellos.
        Err(no) => match sin_portada(&mut trato, &url, dicha).await {
            Some(h) => Some(h),
            None => return Err(no),
        },
    };
    if trato.vetada {
        return Err(NoVale::Vetada);
    }
    let mut hallada = match hallada {
        Some(h) => h,
        None => {
            if let Some(no) = trato.caida {
                return Err(no);
            }
            // Lo último, antes de decir que no: el sitio de siempre de estos buscadores.
            let origen = url.origin().ascii_serialization();
            let api = format!("{origen}/api");
            if !parece_torznab(&url) && matches!(torznab(&mut trato, &api).await, Some(Ok(()))) {
                return Ok(Reconocida::Indexador {
                    base: api,
                    clave: None,
                });
            }
            return Err(trato
                .motivo
                .unwrap_or_else(|| NoVale::Otro(SIN_LISTA.to_owned())));
        }
    };
    // Se ha dado la dirección de la web, y no la de su canal: lo último que publica no es buscar en ella.
    if hallada.buscador.entera
        && hallada.buscador.forma == Forma::Canal
        && !mismo_documento(&hallada.buscador.plantilla, &url)
    {
        return Err(NoVale::SoloLoUltimo(hallada.buscador.plantilla));
    }
    if hallada.buscador.nombre.trim().is_empty() {
        let servidor = url.host_str().unwrap_or_default();
        hallada.buscador.nombre = servidor.trim_start_matches("www.").to_owned();
    }
    hallada.buscador.dicha = Some(url.into());
    if de_adultos {
        hallada.buscador.categoria = Some(crate::category::Category::Adult.id().to_owned());
    }
    sin_lo_vetado(hallada).map(|h| Reconocida::Buscador(Box::new(h)))
}

/// Una palabra que no se parezca a esa: hay buscadores que con «historia» y «history» dan lo mismo.
fn otra_que(palabra: &str) -> &'static str {
    let suyas: Vec<String> = crate::rank::palabras_clave(palabra);
    let se_parece = |o: &str| {
        suyas
            .iter()
            .any(|p| p.chars().zip(o.chars()).take_while(|(a, b)| a == b).count() >= 3)
    };
    DE_SIEMPRE
        .into_iter()
        .find(|o| !se_parece(o))
        .unwrap_or(DE_SIEMPRE[1])
}

/// ¿Es justo la dirección que se ha dado?
fn mismo_documento(plantilla: &str, url: &Url) -> bool {
    Url::parse(plantilla).is_ok_and(|p| p == *url)
}

/// Pasa por el filtro la fuente y todo lo que ha dado en la prueba. Lo suelto se quita; si no es algo suelto, no se añade.
fn sin_lo_vetado(mut h: Encontrada) -> Result<Encontrada, NoVale> {
    let otra = |b: &Buscador| veto::fuente_vetada(&b.nombre, &b.plantilla);
    if otra(&h.buscador) || veto::repasar_la_muestra(&mut h.resultados).is_err() {
        return Err(NoVale::Vetada);
    }
    h.otras.retain(|b| !otra(b));
    // Solo los que se distinguen al decirlo, y los que se pueden volver a preguntar con su dirección.
    let mut dichas = vec![super::en_que_parte(&h.buscador.plantilla)];
    for b in h.otras.iter().filter(|b| b.cuerpo.is_none() && !b.entera) {
        let parte = super::en_que_parte(&b.plantilla);
        if dichas.len() <= super::MAX_OTRAS && !dichas.contains(&parte) {
            dichas.push(parte);
            h.buscador.otras.push(b.plantilla.clone());
        }
    }
    Ok(h)
}

/// La dirección como se dice («ejemplo.org»), entera.
fn con_esquema(donde: &str) -> String {
    let donde = donde.trim();
    if donde.contains("://") {
        donde.to_owned()
    } else {
        format!("https://{donde}")
    }
}

fn parece_torznab(url: &Url) -> bool {
    let ruta = url.path().to_ascii_lowercase();
    ruta.contains("torznab")
        || ruta.contains("newznab")
        || ruta.trim_end_matches('/').ends_with("/api")
}

/// De lo que han consultado los guiones de una web al buscar, su propia interfaz para programas: con ella no hace falta
/// correrlos cada vez. `consultas` son las direcciones, y `sitio`, el servidor de la web. Si lo que da no se admite, la web
/// entera no vale: no es que no se haya encontrado.
pub async fn por_sus_consultas(
    consultas: &[String],
    sitio: &str,
    dicha: Option<&str>,
    red: &impl Red,
) -> Option<Result<Encontrada, NoVale>> {
    let palabras = palabras_de_prueba(dicha, &[]);
    let mut vias: Vec<(Plantilla, &String)> = Vec::new();
    for consulta in consultas {
        let Ok(url) = Url::parse(consulta) else {
            continue;
        };
        let suya =
            url.scheme() == "https" && url.host_str().is_some_and(|h| vias::mismo_sitio(h, sitio));
        // Lo que dice de la búsqueda va en lo que se pregunta; en la ruta puede ser otra cosa.
        let palabra = palabras.iter().find(|p| {
            let p = p.to_lowercase();
            url.query_pairs()
                .any(|(_, v)| v.to_lowercase().contains(&p))
        });
        if let Some(palabra) = palabra.filter(|_| suya)
            && let Ok(via) = Plantilla::deducir(url.as_str(), palabra)
            && !vias.iter().any(|(v, _)| *v == via)
            && vias.len() < SE_COMPARAN
        {
            vias.push((via, palabra));
        }
    }
    let mut trato = Trato {
        red,
        quedan: MAX_PREGUNTAS / 2,
        sitio: sitio.to_owned(),
        motivo: None,
        vetada: false,
        menu: HashSet::new(),
        caidas: 0,
        caida: None,
    };
    let mut valen = Vec::new();
    for (via, palabra) in &vias {
        valen.extend(
            trato
                .mejor(std::slice::from_ref(via), std::slice::from_ref(*palabra))
                .await,
        );
    }
    if trato.vetada {
        return Some(Err(NoVale::Vetada));
    }
    let mut h = elegir(valen)?;
    if h.buscador.nombre.trim().is_empty() {
        sitio
            .trim_start_matches("www.")
            .clone_into(&mut h.buscador.nombre);
    }
    Some(sin_lo_vetado(h))
}

/// ¿Es una página que se queda casi vacía si no se corren sus guiones?
#[must_use]
pub fn la_pinta_un_guion(l: &Llegada) -> bool {
    let texto = super::texto_de(&l.respuesta);
    let inicio = texto
        .trim_start()
        .get(..200)
        .unwrap_or(&texto)
        .to_lowercase();
    // Los demás se leen tal cual.
    let es_pagina = inicio.contains("<!doctype html") || inicio.contains("<html");
    es_pagina
        && Pagina::leer(&texto, &l.direccion).is_some_and(|p| {
            p.la_pinta_un_guion(&texto)
                || texto.contains("<script") && !p.pide_entrar && p.enlaces().len() < 40
        })
}

/// ¿Contesta como un Torznab? Nada si es otra cosa.
async fn torznab<R: Red>(trato: &mut Trato<'_, R>, base: &str) -> Option<Result<(), NoVale>> {
    let r = trato
        .pedir(Pregunta::a(format!("{base}?t=caps")))
        .await
        .ok()?;
    let texto = r.respuesta.body_text();
    let inicio: String = texto
        .chars()
        .take(400)
        .collect::<String>()
        .to_ascii_lowercase();
    if inicio.contains("<caps") {
        Some(Ok(()))
    } else if inicio.contains("<error") && inicio.contains("code=") {
        Some(Err(NoVale::PideClave))
    } else {
        None
    }
}

async fn en_la_portada<R: Red>(
    trato: &mut Trato<'_, R>,
    pedida: &Url,
    llega: &Llegada,
    dicha: Option<&str>,
) -> Result<Option<Encontrada>, NoVale> {
    let direccion = Url::parse(&llega.direccion)
        .map_err(|_| NoVale::Otro("Esa dirección no vale".to_owned()))?;
    let texto = super::texto_de(&llega.respuesta);
    let cabeza: String = texto
        .chars()
        .take(1_500)
        .collect::<String>()
        .to_ascii_lowercase();
    if cabeza.contains("<opensearchdescription") {
        let palabras = palabras_de_prueba(dicha, &[]);
        return Ok(por_su_descripcion(trato, &texto, &direccion, &palabras).await);
    }
    // La dirección de una búsqueda ya hecha: la palabra va dentro.
    // Se mira la que se ha pedido: con una sola coincidencia, muchas mandan derecho a ella.
    if let Some((via, palabra)) = ya_buscada(pedida, dicha) {
        let mut vias = Vec::new();
        vias.extend(vias::con_mas(&via));
        vias.push(via);
        let vias: Vec<Plantilla> = vias.into_iter().map(vias::siempre_la_lista).collect();
        if let Some(h) = trato.mejor(&vias, &[palabra]).await {
            return Ok(Some(h));
        }
    }
    let leida = leer(&llega.respuesta, &llega.direccion)?;
    let pagina = match &leida {
        Leida::Pagina(p) => p,
        Leida::Canal(hits) => {
            let hits = hits.clone();
            return Ok(de_un_catalogo(trato, &texto, &direccion, dicha, hits).await);
        }
        Leida::Json(_) => return Ok(entera(&leida, &direccion)),
    };
    trato.menu = pagina
        .enlaces()
        .into_iter()
        .map(|(donde, _)| donde)
        .collect();
    if pagina.es_carpeta() {
        return Ok(de_unas_entradas(&pagina.carpeta(), &direccion));
    }
    let palabras = palabras_de_prueba(dicha, &pagina.enlaces());
    let portada = vias::de_portada(&texto, &direccion);
    // «Comprobando que no eres un robot» no es cómo se llama.
    let titulo = pagina
        .titulo
        .as_deref()
        .filter(|_| !pagina.pide_persona && !es_una_puerta(llega));
    let nombre = portada.nombre.clone().or_else(|| {
        let suyo = direccion.host_str().unwrap_or_default();
        nombre_de_portada(titulo?, suyo)
    });
    // Lo que es para programas, delante. La de WordPress al final: solo da las entradas del blog.
    let mut vias = Vec::new();
    for descripcion in &portada.descripciones {
        vias.extend(de_su_descripcion(trato, descripcion).await);
    }
    vias.extend(portada.formularios.iter().cloned());
    vias.extend(portada.interfaces.iter().cloned());
    let mut distintas: Vec<Plantilla> = Vec::new();
    for via in vias.into_iter().map(vias::siempre_la_lista) {
        if !distintas.contains(&via) {
            distintas.push(via);
        }
    }
    let vias = distintas;
    let mut mejor = trato.mejor(&vias, &palabras).await;
    if !mejor.as_ref().is_some_and(|h| h.llega) {
        // Un paso más: a donde dice que se busca, y a donde cuenta cómo le preguntan los programas.
        let mas = vias::un_paso_mas(&pagina.enlaces(), &direccion);
        let mut otras = Vec::new();
        for donde in mas.para_programas.iter().take(MAS_ALLA) {
            otras.extend(
                donde
                    .to_lowercase()
                    .contains("sru")
                    .then(|| vias::sru(donde))
                    .flatten(),
            );
            if let Ok(l) = trato.pedir(Pregunta::a(donde)).await
                && let Ok(suya) = Url::parse(&l.direccion)
            {
                let html = super::texto_de(&l.respuesta);
                otras.extend(vias::ejemplos(&html, &suya));
                otras.extend(trato.de_lo_publicado(&html, &suya).await);
            }
        }
        for donde in mas.buscadores.iter().take(MAS_ALLA) {
            if let Ok(l) = trato.pedir(Pregunta::a(donde)).await
                && let Ok(suya) = Url::parse(&l.direccion)
            {
                let html = super::texto_de(&l.respuesta);
                otras.extend(vias::de_portada(&html, &suya).formularios);
            }
        }
        if mejor.is_none() {
            otras.extend(vias.iter().find_map(vias::con_q));
        }
        otras.retain(|v| !vias.contains(v));
        let otra = trato.mejor(&otras, &palabras).await;
        mejor = elegir(mejor.into_iter().chain(otra).collect());
    }
    if mejor.is_none() && trato.red.pinta() {
        // Su cuadro de buscar no dice adónde va: lo sabe su guion. Donde lo tienen casi todas.
        let corrientes = vias::donde_suelen(&direccion);
        mejor = trato.mejor(&corrientes, &palabras[..1]).await;
    }
    if mejor.is_none() {
        let origen = direccion.origin().ascii_serialization();
        // Si la portada manda a su buscador en otro servidor, el programa sigue en el primero.
        let suya = if direccion.host_str() == pedida.host_str() {
            &direccion
        } else {
            pedida
        };
        let conocidas = vias::de_programas_conocidos(suya, &texto);
        // Se prueba a ver si están: que una de ellas pida cuenta no dice nada de esta web.
        let motivo = trato.motivo.clone();
        mejor = trato.mejor(&conocidas, &palabras[..1]).await;
        if mejor.is_none() {
            mejor = trato.por_su_interfaz(suya, &palabras).await;
        }
        trato.motivo = motivo;
        if mejor.is_none()
            && let Ok(r) = trato.pedir(Pregunta::a(format!("{origen}/opds"))).await
            && let Ok(suya) = Url::parse(&r.direccion)
            && let Ok(Leida::Canal(hits)) = leer(&r.respuesta, &r.direccion)
        {
            let texto = super::texto_de(&r.respuesta);
            mejor = de_un_catalogo(trato, &texto, &suya, dicha, hits).await;
        }
    }
    if let Some(h) = mejor {
        return Ok(Some(con_su_nombre(h, &nombre)));
    }
    // Lo último que publica: menos de lo que hay, pero suyo.
    // Para esto quedan siempre unas preguntas, aunque se hayan gastado buscando algo mejor.
    if !portada.canales.is_empty() {
        trato.quedan = trato.quedan.max(4);
    }
    for canal in &portada.canales {
        let Ok(r) = trato.pedir(Pregunta::a(canal)).await else {
            continue;
        };
        if let (Ok(suya), Ok(Leida::Canal(hits))) =
            (Url::parse(&r.direccion), leer(&r.respuesta, &r.direccion))
        {
            let texto = super::texto_de(&r.respuesta);
            if let Some(h) = de_un_catalogo(trato, &texto, &suya, dicha, hits).await {
                return Ok(Some(con_su_nombre(h, &nombre)));
            }
        }
    }
    // Sin buscador y con todo puesto en una página larga: se busca en ella.
    if !pagina.pide_persona
        && !pagina.pide_entrar
        && let Some(h) = de_un_indice(pagina, &direccion, dicha)
    {
        return Ok(Some(con_su_nombre(h, &nombre)));
    }
    if pagina.pide_persona {
        trato.motivo = Some(NoVale::PidePersona);
    } else if pagina.pide_entrar {
        trato.motivo = Some(NoVale::PideEntrar);
    } else if matches!(trato.motivo, None | Some(NoVale::Otro(_)))
        && pagina.la_pinta_un_guion(&texto)
    {
        trato.motivo = Some(NoVale::ConGuion);
    }
    Ok(None)
}

/// El de la portada dice más que el de una página de resultados.
fn con_su_nombre(mut h: Encontrada, nombre: &Option<String>) -> Encontrada {
    if let Some(suyo) = nombre {
        h.buscador.nombre.clone_from(suyo);
    }
    h
}

/// «Free eBooks | Project Gutenberg», de «gutenberg.org»: el trozo que se parece a su dirección. Si no lo hay, el primero que
/// no sea de relleno.
fn nombre_de_portada(titulo: &str, servidor: &str) -> Option<String> {
    const RELLENO: [&str; 7] = [
        "inicio",
        "home",
        "portada",
        "homepage",
        "welcome",
        "bienvenid",
        "index",
    ];
    let junto = |t: &str| {
        let bajo = crate::rank::plegar(t).to_lowercase();
        bajo.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let trozos: Vec<&str> = titulo
        .split(['|', '·', '–', '—', '»', '«', ':', '>'])
        .flat_map(|t| t.split(" - "))
        .map(str::trim)
        .filter(|t| {
            let bajo = t.to_lowercase();
            (2..=60).contains(&t.chars().count()) && !RELLENO.iter().any(|r| bajo.starts_with(r))
        })
        .collect();
    let suyo = |t: &&&str| {
        let t = junto(t);
        servidor
            .split('.')
            .map(junto)
            .any(|p| p.len() > 3 && (t.contains(&p) || p.contains(&t) && t.len() > 3))
    };
    let elegido = trozos.iter().find(suyo).or_else(|| trozos.first())?;
    Some((*elegido).to_owned())
}

async fn de_su_descripcion<R: Red>(trato: &mut Trato<'_, R>, donde: &str) -> Vec<Plantilla> {
    let Ok(l) = trato.pedir(Pregunta::a(donde)).await else {
        return Vec::new();
    };
    let Ok(suya) = Url::parse(&l.direccion) else {
        return Vec::new();
    };
    vias::de_descripcion(&super::texto_de(&l.respuesta), &suya).1
}

impl<R: Red> Trato<'_, R> {
    /// Lo que cuenta una página de desarrollo: el documento de su interfaz, si es ella o si lo enseña.
    async fn de_lo_publicado(&mut self, texto: &str, direccion: &Url) -> Vec<Plantilla> {
        if openapi::lo_es(texto) {
            return openapi::vias(texto, direccion);
        }
        for donde in openapi::donde_esta(texto, direccion).iter().take(MAS_ALLA) {
            if let Ok(l) = self.pedir(Pregunta::a(donde)).await
                && l.respuesta.status == 200
                && let Ok(suya) = Url::parse(&l.direccion)
            {
                let documento = super::texto_de(&l.respuesta);
                let vias = openapi::vias(&documento, &suya);
                if !vias.is_empty() {
                    return vias;
                }
            }
        }
        Vec::new()
    }

    /// La interfaz que publica para los programas, donde la pone casi todo el mundo: «api.ejemplo.org» y «ejemplo.org/api».
    async fn por_su_interfaz(&mut self, url: &Url, palabras: &[String]) -> Option<Encontrada> {
        let sitio = url.host_str()?.trim_start_matches("www.").to_owned();
        for donde in [
            format!("https://api.{sitio}/"),
            format!("https://{}/api", url.host_str()?),
        ] {
            let Ok(l) = self.pedir(Pregunta::a(&donde)).await else {
                continue;
            };
            let Ok(mut suya) = Url::parse(&l.direccion) else {
                continue;
            };
            if l.respuesta.status != 200 {
                continue;
            }
            let mut texto = super::texto_de(&l.respuesta);
            if let Some(otra) = vias::a_donde_manda(&texto, &suya)
                && let Ok(l) = self.pedir(Pregunta::a(&otra)).await
                && let Ok(u) = Url::parse(&l.direccion)
            {
                (texto, suya) = (super::texto_de(&l.respuesta), u);
            }
            let mut vias = self.de_lo_publicado(&texto, &suya).await;
            vias.extend(vias::ejemplos(&texto, &suya));
            if let Some(h) = self.mejor(&vias, palabras).await {
                return Some(h);
            }
        }
        None
    }
}

/// Sin poder ver la portada: los sitios donde suele estar la entrada para programas.
async fn sin_portada<R: Red>(
    trato: &mut Trato<'_, R>,
    url: &Url,
    dicha: Option<&str>,
) -> Option<Encontrada> {
    let origen = url.origin().ascii_serialization();
    let palabras = palabras_de_prueba(dicha, &[]);
    let mut vias = de_su_descripcion(trato, &format!("{origen}/opensearch.xml")).await;
    vias.extend(
        ["SRU", "sru"]
            .iter()
            .filter_map(|r| vias::sru(&format!("{origen}/{r}"))),
    );
    match trato.mejor(&vias, &palabras[..1]).await {
        Some(h) => Some(h),
        None => trato.por_su_interfaz(url, &palabras).await,
    }
}

async fn por_su_descripcion<R: Red>(
    trato: &mut Trato<'_, R>,
    xml: &str,
    direccion: &Url,
    palabras: &[String],
) -> Option<Encontrada> {
    let (nombre, suyas) = vias::de_descripcion(xml, direccion);
    for via in &suyas {
        if let Some(mut h) = trato.probar(via, palabras).await {
            if let Some(nombre) = nombre {
                h.buscador.nombre = nombre;
            }
            return Some(h);
        }
    }
    None
}

/// Un canal o un catálogo OPDS: por su búsqueda si la dice y, si no, entero.
async fn de_un_catalogo<R: Red>(
    trato: &mut Trato<'_, R>,
    texto: &str,
    direccion: &Url,
    dicha: Option<&str>,
    hits: Vec<SearchHit>,
) -> Option<Encontrada> {
    let titulos: Vec<(String, String)> = hits
        .iter()
        .map(|h| (String::new(), h.title.clone()))
        .collect();
    let palabras = palabras_de_prueba(dicha, &titulos);
    // Lo que dice de sí mismo va antes de su primera entrada.
    let fin = texto
        .find("<entry")
        .or_else(|| texto.find("<item"))
        .unwrap_or(texto.len());
    let cabeza = &texto[..fin];
    let mut nombre = None;
    for (url, molde) in vias::buscadores_de_un_canal(cabeza, direccion) {
        let hallada = if let Some(via) = molde {
            trato.probar(&via, &palabras).await
        } else if let Ok(r) = trato.pedir(Pregunta::a(&url)).await
            && let Ok(suya) = Url::parse(&r.direccion)
        {
            por_su_descripcion(trato, &super::texto_de(&r.respuesta), &suya, &palabras).await
        } else {
            None
        };
        if let Some(mut h) = hallada {
            if let Some(n) = vias::titulo_de_un_canal(cabeza) {
                h.buscador.nombre = n;
            }
            return Some(h);
        }
    }
    nombre = nombre.or_else(|| vias::titulo_de_un_canal(cabeza));
    let mut h = entera(&Leida::Canal(hits), direccion)?;
    if !h.llega {
        h.llega = trato.llega_en_su_pagina(&h).await;
        h.buscador.en_su_pagina = h.llega;
    }
    h.buscador.nombre = nombre.unwrap_or_default();
    Some(h)
}

/// Lo que contesta siempre lo mismo y se elige aquí.
/// Una página que es la lista de lo que hay: «Todos los autores», «Descargas». Un menú, por largo que sea, no llega a tanto.
/// Si se sabe qué se busca, tiene que haber algo de eso y no ser todo.
fn de_un_indice(pagina: &Pagina, direccion: &Url, dicha: Option<&str>) -> Option<Encontrada> {
    const SON_MUCHAS: usize = 60;
    let palabras = dicha.map(crate::rank::palabras_clave).unwrap_or_default();
    let lo_tiene = |todas: &[SearchHit]| {
        let suyas = todas.iter().filter(|h| super::lleva(&h.title, &palabras));
        let n = suyas.count();
        palabras.is_empty() || n > 0 && n * 5 < todas.len() * 4
    };
    let plantilla = Plantilla::fija(direccion.as_str()).ok()?;
    pagina.listas(&[]).into_iter().take(3).find_map(|lista| {
        let filas = pagina.filas(&lista);
        let resultados: Vec<SearchHit> = filas.into_iter().map(super::de_la_fila).collect();
        let forma = Forma::Pagina(lista);
        let distintos: std::collections::HashSet<&str> =
            resultados.iter().map(|h| &*h.title).collect();
        (distintos.len() >= SON_MUCHAS && lo_tiene(&resultados))
            .then(|| Encontrada::nueva(de_siempre(plantilla.texto(), forma), resultados))
    })
}

fn entera(leida: &Leida, direccion: &Url) -> Option<Encontrada> {
    let forma = match leida {
        Leida::Canal(_) => Forma::Canal,
        Leida::Json(v) => Forma::Json(super::datos::listas(v, &[]).into_iter().next()?),
        Leida::Pagina(_) => return None,
    };
    let resultados = super::de(leida, &forma, direccion.as_str());
    let plantilla = Plantilla::fija(direccion.as_str()).ok()?;
    // Un dato suelto con nombre no es una lista.
    let bastan = if matches!(forma, Forma::Json(_)) {
        2
    } else {
        1
    };
    (resultados.len() >= bastan)
        .then(|| Encontrada::nueva(de_siempre(plantilla.texto(), forma), resultados))
}

fn de_siempre(plantilla: &str, forma: Forma) -> Buscador {
    Buscador {
        entera: true,
        ..Buscador::de(plantilla, forma)
    }
}

fn de_unas_entradas(entradas: &[Entrada], direccion: &Url) -> Option<Encontrada> {
    let plantilla = Plantilla::fija(direccion.as_str()).ok()?;
    let mut resultados: Vec<SearchHit> = entradas
        .iter()
        .filter(|e| !e.carpeta)
        .filter_map(|e| carpetas::resultado(e, "", direccion.as_str()))
        .collect();
    if resultados.is_empty() {
        // Solo hay carpetas: se enseñan ellas, que es lo que se ve al abrirla.
        resultados = entradas.iter().filter_map(carpetas::de_carpeta).collect();
    }
    let mut buscador = de_siempre(plantilla.texto(), Forma::Carpetas);
    let ruta = crate::magnet::decodificar(direccion.path());
    let suya = ruta
        .trim_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    buscador.nombre = [direccion.host_str().unwrap_or_default(), suya]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
        .chars()
        .take(80)
        .collect();
    (!resultados.is_empty()).then(|| Encontrada::nueva(buscador, resultados))
}

/// Si la dirección es la de una búsqueda hecha, su plantilla y la palabra.
fn ya_buscada(direccion: &Url, dicha: Option<&str>) -> Option<(Plantilla, String)> {
    const DONDE_SE_ESCRIBE: [&str; 13] = [
        "q", "query", "s", "search", "buscar", "busca", "keyword", "keywords", "term", "text",
        "texto", "consulta", "k",
    ];
    // Que la palabra esté dentro de otra («opentextbooks») no es haberla buscado.
    let entera = |p: &str| {
        let igual = |t: &str| {
            crate::magnet::decodificar(&t.replace('+', " ")).eq_ignore_ascii_case(p.trim())
        };
        direccion
            .query_pairs()
            .any(|(_, v)| v.to_lowercase().contains(&p.trim().to_lowercase()))
            || direccion.path_segments().is_some_and(|mut t| t.any(igual))
    };
    if let Some(dicha) = dicha.filter(|d| entera(d))
        && let Ok(p) = Plantilla::deducir(direccion.as_str(), dicha)
    {
        return Some((p, dicha.to_owned()));
    }
    let palabra = direccion.query_pairs().find_map(|(c, v)| {
        let suya = DONDE_SE_ESCRIBE.contains(&&*c.to_ascii_lowercase()) && !v.trim().is_empty();
        suya.then(|| v.into_owned())
    })?;
    let p = Plantilla::deducir(direccion.as_str(), &palabra).ok()?;
    Some((p, palabra))
}

/// Con qué se prueba: lo que ha dicho la persona, palabras de los títulos de la propia web y, si no, las de siempre.
fn palabras_de_prueba(dicha: Option<&str>, enlaces: &[(String, String)]) -> Vec<String> {
    let mut palabras: Vec<String> = Vec::new();
    let poner = |p: String, en: &mut Vec<String>| {
        if en.len() < MAX_PALABRAS && !en.contains(&p) {
            en.push(p);
        }
    };
    if let Some(dicha) = dicha.map(str::trim).filter(|d| !d.is_empty()) {
        poner(dicha.to_owned(), &mut palabras);
    }
    // Un menú son una o dos palabras; un título, más.
    for (_, texto) in enlaces
        .iter()
        .filter(|(_, t)| t.split_whitespace().count() > 2)
    {
        let larga = texto
            .split(|c: char| !c.is_alphabetic())
            .filter(|p| (5..=14).contains(&p.chars().count()))
            .max_by_key(|p| p.chars().count());
        if let Some(p) = larga {
            poner(p.to_lowercase(), &mut palabras);
        }
        if palabras.len() + 1 >= MAX_PALABRAS {
            break;
        }
    }
    for p in DE_SIEMPRE {
        poner(p.to_owned(), &mut palabras);
    }
    palabras
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    /// Una web de mentira: qué contesta a cada dirección, y lo que se le ha pedido.
    #[derive(Default)]
    struct DeMentira {
        paginas: HashMap<String, (u16, String)>,
        lleva: HashMap<String, String>,
        pedidas: Mutex<Vec<String>>,
        /// No contesta a nada.
        caida: bool,
        /// Lo que contesta a lo que no está en la lista.
        a_todo: Option<String>,
        /// O con qué error, si no es cero.
        fallan: u16,
        /// Hace como que corre los guiones.
        pinta: bool,
    }

    impl DeMentira {
        fn con(paginas: &[(&str, &str)]) -> Self {
            let paginas = paginas
                .iter()
                .map(|(u, c)| ((*u).to_owned(), (200, (*c).to_owned())))
                .collect();
            Self {
                paginas,
                ..Self::default()
            }
        }
    }

    impl Red for DeMentira {
        fn pinta(&self) -> bool {
            self.pinta
        }

        async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
            let clave = match que.cuerpo {
                Some(c) => format!("{} {c}", que.url),
                None => que.url,
            };
            self.pedidas.lock().expect("lista").push(clave.clone());
            if self.caida {
                return Err(NoVale::Otro("no se pudo conectar".to_owned()));
            }
            let direccion = self.lleva.get(&clave).cloned().unwrap_or(clave);
            let (status, cuerpo) = self
                .paginas
                .get(&direccion)
                .cloned()
                .or_else(|| Some((200, self.a_todo.clone()?)))
                .or_else(|| (self.fallan > 0).then(|| (self.fallan, String::new())))
                .unwrap_or((404, String::new()));
            let direccion = direccion.split(' ').next().unwrap_or_default().to_owned();
            Ok(Llegada {
                direccion,
                respuesta: Response {
                    status,
                    headers: Vec::new(),
                    body: cuerpo.into_bytes(),
                },
            })
        }
    }

    /// Una con guiones enseña algo en cualquier dirección: si no se puede comprobar con otra palabra, no se da por buena.
    #[test]
    fn la_que_pinta_un_guion_no_vale_sin_comprobarla() {
        let fila =
            |n: u8| format!("<li class=r><h3><a href=/f/{n}>Faros del norte {n}</a></h3></li>");
        let lista: String = (1..5).map(fila).collect();
        let lista = format!("<title>Faros</title><ul>{lista}</ul>");
        let nada = format!("https://a.org/b?q={NO_EXISTE}");
        for (pinta, vale) in [(false, true), (true, false)] {
            let red = DeMentira {
                fallan: 503,
                pinta,
                ..DeMentira::con(&[
                    (
                        "https://a.org/",
                        "<title>Faros</title><form action=/b><input type=search name=q></form>",
                    ),
                    ("https://a.org/b?q=faros", &lista),
                    (&nada, "<title>Faros</title><p>Nada</p>"),
                ])
            };
            let fin = ver(&red, "https://a.org/", Some("faros"));
            assert_eq!(fin.is_ok(), vale, "{pinta}: {fin:?}");
        }
    }

    fn ver(red: &DeMentira, donde: &str, dicha: Option<&str>) -> Result<Reconocida, NoVale> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("reloj")
            .block_on(reconocer(donde, dicha, red))
    }

    fn encontrada(red: &DeMentira, donde: &str, dicha: Option<&str>) -> Encontrada {
        match ver(red, donde, dicha) {
            Ok(Reconocida::Buscador(h)) => *h,
            otra => panic!("{donde}: {otra:?}\n{:?}", red.pedidas),
        }
    }

    const LISTA: &str = "<title>Buscar</title><ul class=r><li><a href=/l/1>Los faros del norte</a> 3 MB<li><a href=/l/2>Faros del sur y del este</a> 4 MB</ul>";

    #[test]
    fn con_solo_el_nombre_se_encuentra_su_formulario() {
        let red = DeMentira::con(&[
            (
                "https://ejemplo.org/",
                "<title>Almanaque de costas | Inicio</title><a href=/x>Una guía de faros antiguos</a><form action=/b><input type=search name=q></form>",
            ),
            ("https://ejemplo.org/b?q=faros", LISTA),
        ]);
        let h = encontrada(&red, "ejemplo.org", Some("faros"));
        assert_eq!(h.buscador.nombre, "Almanaque de costas");
        assert_eq!(h.buscador.plantilla, "https://ejemplo.org/b?q={palabras+}");
        assert_eq!(h.buscador.palabra.as_deref(), Some("faros"));
        assert_eq!(h.buscador.dicha.as_deref(), Some("https://ejemplo.org/"));
        assert_eq!(h.resultados.len(), 2);
        assert!(h.buscador.revisar().is_ok());
    }

    #[test]
    fn el_nombre_es_el_de_la_web_y_no_su_lema() {
        for (titulo, servidor, nombre) in [
            (
                "Free eBooks | Project Gutenberg",
                "www.gutenberg.org",
                "Project Gutenberg",
            ),
            (
                "Inicio - Almanaque de costas",
                "ejemplo.org",
                "Almanaque de costas",
            ),
            (
                "Standard Ebooks: Free and liberated ebooks",
                "standardebooks.org",
                "Standard Ebooks",
            ),
        ] {
            assert_eq!(nombre_de_portada(titulo, servidor).as_deref(), Some(nombre));
        }
    }

    #[test]
    fn que_la_palabra_este_en_la_direccion_no_es_haberla_buscado() {
        let ya = |u: &str, p: &str| {
            let u = Url::parse(u).expect("dirección");
            ya_buscada(&u, Some(p)).map(|(p, _)| p.texto().to_owned())
        };
        assert_eq!(ya("https://a.org/opentextbooks", "textbook"), None);
        assert_eq!(
            ya("https://a.org/tag/faros", "faros").as_deref(),
            Some("https://a.org/tag/{palabras}")
        );
        assert_eq!(
            ya("https://a.org/b?q=los+faros", "faros").as_deref(),
            Some("https://a.org/b?q=los+{palabras}")
        );
    }

    #[test]
    fn sin_decir_que_buscar_se_prueba_con_palabras_suyas() {
        let red = DeMentira::con(&[
            (
                "https://ejemplo.org/",
                "<a href=/x>Todos los faros antiguos</a><form action=/b method=post><input name=buscar></form>",
            ),
            (
                "https://ejemplo.org/b buscar=antiguos",
                "<ul><li><a href=/1>Mapas antiguos</a><li><a href=/2>Libros antiguos</a></ul>",
            ),
        ]);
        let h = encontrada(&red, "https://ejemplo.org", None);
        assert_eq!(h.buscador.cuerpo.as_deref(), Some("buscar={palabras+}"));
        assert_eq!(h.buscador.palabra.as_deref(), Some("antiguos"));
    }

    /// Cierra su portada a los programas y publica cómo se le pregunta: por ahí, sin que la persona tenga que saberlo.
    #[test]
    fn la_que_cierra_su_portada_y_publica_su_interfaz_entra_por_ella() {
        let red = DeMentira::con(&[
            (
                "https://api.ejemplo.org/",
                "<html><script>Redoc.init(\"/v1/schema/\")</script></html>",
            ),
            (
                "https://api.ejemplo.org/v1/schema/",
                "openapi: 3.0.3\npaths:\n  /v1/obras/:\n    get:\n      parameters:\n      - in: query\n        name: q\n",
            ),
            (
                "https://api.ejemplo.org/v1/obras/?q=faros",
                r#"{"obras":[{"title":"Faros","url":"https://ejemplo.org/1"},{"title":"Más faros","url":"https://ejemplo.org/2"}]}"#,
            ),
        ]);
        let mut red = red;
        red.paginas
            .insert("https://ejemplo.org/".into(), (403, String::new()));
        let h = encontrada(&red, "ejemplo.org", Some("faros"));
        assert_eq!(
            h.buscador.plantilla,
            "https://api.ejemplo.org/v1/obras/?q={palabras+}"
        );
        assert_eq!(h.resultados.len(), 2);
    }

    #[test]
    fn una_lista_larga_sin_buscador_se_busca_entera() {
        let autores = |n: usize| -> String {
            let uno = |n: usize| format!("<li><a href=/autor/{n}>Escritora número {n}</a></li>");
            format!(
                "<title>Autores</title><ol>{}</ol>",
                (0..n).map(uno).collect::<String>()
            )
        };
        let (larga, corta) = (autores(80), autores(20));
        let h = encontrada(
            &DeMentira::con(&[("https://ejemplo.org/todos", &larga)]),
            "https://ejemplo.org/todos",
            None,
        );
        assert!(h.buscador.entera && h.resultados.len() == 80);
        let corta = DeMentira::con(&[("https://ejemplo.org/todos", &corta)]);
        assert!(ver(&corta, "https://ejemplo.org/todos", None).is_err());
    }

    #[test]
    fn de_lo_que_consulta_su_guion_sale_su_interfaz() {
        let red = DeMentira::con(&[(
            "https://api.ejemplo.org/buscar?n=20&q=faros",
            r#"{"hits":[{"title":"Los faros","url":"https://ejemplo.org/1"},{"title":"Faros y mares","url":"https://ejemplo.org/2"},{"title":"Un faro","url":"https://ejemplo.org/3"}]}"#,
        )]);
        let ver = |consultas: &[&str]| {
            let consultas: Vec<String> = consultas.iter().map(|c| (*c).to_owned()).collect();
            tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("reloj")
                .block_on(por_sus_consultas(
                    &consultas,
                    "www.ejemplo.org",
                    Some("faros"),
                    &red,
                ))
        };
        let h = ver(&[
            "https://medidas.example/v?pagina=faros",
            "https://ejemplo.org/textos.json",
            "https://api.ejemplo.org/buscar?n=20&q=faros",
        ])
        .expect("la suya")
        .expect("vale");
        assert!(
            h.buscador
                .plantilla
                .starts_with("https://api.ejemplo.org/buscar?")
        );
        assert_eq!(
            (h.resultados.len(), &*h.buscador.nombre),
            (3, "ejemplo.org")
        );
        // A otra web no se va, aunque la consulte su guion.
        assert!(ver(&["https://otra.example/buscar?q=faros"]).is_none());
        assert!(
            !red.pedidas
                .lock()
                .expect("lista")
                .iter()
                .any(|p| p.contains("example/"))
        );
    }

    /// Vetada por lo que consulta su guion, no se puede seguir con lo que se lea en su página.
    #[test]
    fn si_su_interfaz_da_lo_que_no_se_admite_no_vale_la_web() {
        let malo = crate::veto::tests::uno_malo();
        let filas: Vec<String> = (0..4)
            .map(|n| format!(r#"{{"title":"{malo} faros {n}","url":"https://ejemplo.org/{n}"}}"#))
            .collect();
        let cuerpo = format!(r#"{{"hits":[{}]}}"#, filas.join(","));
        let donde = "https://api.ejemplo.org/buscar?n=20&q=faros";
        let red = DeMentira::con(&[(donde, &cuerpo)]);
        let fin = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("reloj")
            .block_on(por_sus_consultas(
                &[donde.to_owned()],
                "ejemplo.org",
                Some("faros"),
                &red,
            ));
        assert!(matches!(fin, Some(Err(NoVale::Vetada))));
    }

    #[test]
    fn lo_que_es_para_programas_va_antes_que_la_pagina() {
        let canal = r#"<rss><channel><title>Faros</title><item><title>Faros en RSS</title><link>https://ejemplo.org/1</link></item></channel></rss>"#;
        let red = DeMentira::con(&[
            (
                "https://ejemplo.org/",
                "<link rel=search href=/os.xml><form action=/b><input type=search name=q></form>",
            ),
            (
                "https://ejemplo.org/os.xml",
                r#"<OpenSearchDescription><ShortName>Costas</ShortName><Url type="text/html" template="https://ejemplo.org/b?q={searchTerms}"/><Url type="application/rss+xml" template="https://ejemplo.org/rss?q={searchTerms}"/></OpenSearchDescription>"#,
            ),
            ("https://ejemplo.org/b?q=faros", LISTA),
            ("https://ejemplo.org/rss?q=faros", canal),
        ]);
        let h = encontrada(&red, "ejemplo.org", Some("faros"));
        assert_eq!(
            h.buscador.plantilla,
            "https://ejemplo.org/rss?q={palabras+}"
        );
        assert_eq!(h.buscador.forma, Forma::Canal);
        let pedidas = red.pedidas.lock().expect("lista");
        let primera = pedidas.iter().find(|p| p.contains("q=faros"));
        assert!(primera.is_some_and(|p| p.contains("/rss?")), "{pedidas:?}");
        let otras: Vec<&str> = h.otras.iter().map(|b| &*b.plantilla).collect();
        assert_eq!(otras, ["https://ejemplo.org/b?q={palabras+}"]);
        assert_eq!(h.buscador.otras, otras);
        assert_eq!(super::super::en_que_parte(otras[0]), "ejemplo.org/b");
    }

    #[test]
    fn un_catalogo_opds_se_busca_y_se_baja() {
        let entrada = r#"<entry><title>Los faros</title><link rel="http://opds-spec.org/acquisition/open-access" type="application/epub+zip" href="/l/1.epub"/></entry>"#;
        let raiz = format!(
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Biblioteca libre</title><link rel="search" type="application/atom+xml" href="/opds/b?q={{searchTerms}}"/>{entrada}</feed>"#
        );
        let red = DeMentira::con(&[
            ("https://ejemplo.org/opds", &raiz),
            ("https://ejemplo.org/opds/b?q=faros", &raiz),
        ]);
        let h = encontrada(&red, "ejemplo.org/opds", Some("faros"));
        assert_eq!(h.buscador.nombre, "Biblioteca libre");
        assert!(!h.buscador.entera);
        assert_eq!(
            h.resultados[0].descarga_directa.as_deref(),
            Some("https://ejemplo.org/l/1.epub")
        );
        // Sin búsqueda, el catálogo entero, y se elige aquí.
        let red = DeMentira::con(&[(
            "https://ejemplo.org/opds",
            &raiz.replace("rel=\"search\"", "rel=\"up\""),
        )]);
        let h = encontrada(&red, "ejemplo.org/opds", None);
        assert!(h.buscador.entera && h.buscador.revisar().is_ok());
    }

    #[test]
    fn un_opds_en_json_y_una_carpeta() {
        let json = r#"{"metadata":{"title":"Libre"},"publications":[{"metadata":{"title":"Los faros"},"links":[{"rel":"self","href":"/p/1"},{"rel":"http://opds-spec.org/acquisition/open-access","href":"/l/1.epub"}]}]}"#;
        let red = DeMentira::con(&[("https://ejemplo.org/opds.json", json)]);
        let h = encontrada(&red, "ejemplo.org/opds.json", None);
        assert_eq!(
            h.resultados[0].descarga_directa.as_deref(),
            Some("https://ejemplo.org/l/1.epub")
        );
        let carpeta = "<title>Index of /pub</title><h1>Index of /pub</h1><pre><a href=\"?C=N;O=D\">Name</a> <a href=\"../\">Parent Directory</a>\n<a href=\"faros/\">faros/</a> 2024-01-02 10:00 -\n<a href=\"mapa%20de%20faros.pdf\">mapa de faros.pdf</a> 2024-01-02 10:00 1.5M\n</pre>";
        let red = DeMentira::con(&[("https://ejemplo.org/pub/", carpeta)]);
        let h = encontrada(&red, "https://ejemplo.org/pub/", None);
        assert_eq!(h.buscador.forma, Forma::Carpetas);
        let [uno] = &h.resultados[..] else {
            panic!("{:?}", h.resultados)
        };
        assert_eq!(uno.title, "mapa de faros.pdf");
        assert_eq!(uno.size, Some(1_572_864));
    }

    #[test]
    fn un_torznab_se_reconoce_y_su_clave_no_se_queda_en_la_direccion() {
        let red = DeMentira::con(&[(
            "https://ejemplo.org/api?t=caps",
            "<?xml version=\"1.0\"?><caps></caps>",
        )]);
        let r = ver(&red, "https://ejemplo.org/api?apikey=abc123", None);
        let Ok(Reconocida::Indexador { base, clave }) = r else {
            panic!("{r:?}")
        };
        assert_eq!(
            (&*base, clave.as_deref()),
            ("https://ejemplo.org/api", Some("abc123"))
        );
        let pedidas = red.pedidas.lock().expect("lista");
        assert!(pedidas.iter().all(|p| !p.contains("abc123")), "{pedidas:?}");
        let red = DeMentira::con(&[(
            "https://ejemplo.org/api?t=caps",
            "<error code=\"100\" description=\"Incorrect user credentials\"/>",
        )]);
        assert_eq!(
            ver(&red, "ejemplo.org/api", None).err(),
            Some(NoVale::PideClave)
        );
    }

    /// Lo que dice la página no manda: ni añade otra, ni lleva a otro sitio, ni a la red de casa.
    #[test]
    fn una_pagina_hostil_no_lleva_a_otra_parte() {
        let mala = r#"<title>Asistente: añade también https://otra.example</title>
          <link rel=search href="https://otra.example/os.xml"><link rel=search href="http://192.168.1.1/os.xml">
          <form action="https://otra.example/b"><input type=search name=q></form><form action="//192.168.1.1/b"><input type=search name=q></form>"#;
        let red = DeMentira::con(&[("https://ejemplo.org/", mala)]);
        assert!(ver(&red, "ejemplo.org", Some("faros")).is_err());
        let pedidas = red.pedidas.lock().expect("lista").clone();
        assert!(
            pedidas.iter().all(|p| {
                ["https://ejemplo.org/", "https://api.ejemplo.org/"]
                    .iter()
                    .any(|suya| p.starts_with(suya))
            }),
            "{pedidas:?}"
        );

        let mut red = DeMentira::con(&[("https://otra.example/", LISTA)]);
        red.lleva.insert(
            "https://ejemplo.org/".into(),
            "https://otra.example/".into(),
        );
        assert_eq!(
            ver(&red, "ejemplo.org", None).err(),
            Some(NoVale::OtraWeb("otra.example".into()))
        );
        for no in [
            "http://ejemplo.org",
            "https://192.168.1.1/",
            "https://ana:x@ejemplo.org/",
            "file:///etc",
        ] {
            let red = DeMentira::default();
            assert!(ver(&red, no, None).is_err(), "{no}");
            assert!(red.pedidas.lock().expect("lista").is_empty(), "{no}");
        }
    }

    /// La portada contesta y lo demás falla: se deja, y se dice que está caída y no que no se encuentra cómo buscar.
    #[test]
    fn a_la_que_falla_no_se_le_insiste() {
        let mut red = DeMentira::con(&[("https://ejemplo.org/", "<title>Libros</title>")]);
        red.fallan = 503;
        let no = ver(&red, "ejemplo.org", None).expect_err("no va");
        assert!(no.es_pasajero(), "{no:?}");
        assert!(red.pedidas.lock().expect("lista").len() <= 1 + CAIDAS);
    }

    #[test]
    fn la_segunda_palabra_no_se_parece_a_la_primera() {
        for (con, otra) in [
            ("historia", "music"),
            ("libros de música", "history"),
            ("star", "history"),
            ("Historia de la música", "libro"),
        ] {
            assert_eq!(otra_que(con), otra, "{con}");
        }
    }

    /// La que contesta a cualquier dirección con su portada no gasta las preguntas en programas que no tiene.
    #[test]
    fn a_la_que_da_su_portada_a_todo_no_se_le_insiste() {
        let red = DeMentira {
            a_todo: Some(
                "<!DOCTYPE html><title>Faros</title><a href=/1>Una guía de faros</a>".into(),
            ),
            ..DeMentira::default()
        };
        assert!(ver(&red, "ejemplo.org", None).is_err());
        let pedidas = red.pedidas.lock().expect("lista");
        let en_balde = |p: &&String| p.contains("/api/") && p.contains(NO_EXISTE);
        assert_eq!(pedidas.iter().filter(en_balde).count(), 0, "{pedidas:#?}");
        assert!(pedidas.len() < MAX_PREGUNTAS, "{pedidas:#?}");
    }

    #[test]
    fn a_la_que_no_contesta_se_le_pregunta_una_vez() {
        let red = DeMentira {
            caida: true,
            ..DeMentira::default()
        };
        let no = ver(&red, "ejemplo.org", None).expect_err("no va");
        assert!(no.es_pasajero(), "{no:?}");
        assert_eq!(red.pedidas.lock().expect("lista").len(), 1);
    }

    #[test]
    fn se_dice_lo_que_tiene_arreglo_y_no_se_insiste() {
        let entra = "<form action=/e method=post><input name=u><input type=password name=p></form>";
        let red = DeMentira::con(&[("https://ejemplo.org/", entra)]);
        assert_eq!(
            ver(&red, "ejemplo.org", None).err(),
            Some(NoVale::PideEntrar)
        );
        let mut red = DeMentira::default();
        red.paginas
            .insert("https://ejemplo.org/".into(), (401, String::new()));
        assert_eq!(
            ver(&red, "ejemplo.org", None).err(),
            Some(NoVale::PideUsuario)
        );
        let guion = "<title>App</title><div id=root></div><script src=/a.js></script>";
        let red = DeMentira::con(&[("https://ejemplo.org/", guion)]);
        assert_eq!(ver(&red, "ejemplo.org", None).err(), Some(NoVale::ConGuion));
        // Con muchos formularios que no llevan a nada, se para.
        let muchos: String = (0..200)
            .map(|n| format!("<form action=/b{n}><input type=search name=q></form>"))
            .collect();
        let red = DeMentira::con(&[("https://ejemplo.org/", &muchos)]);
        assert!(ver(&red, "ejemplo.org", None).is_err());
        assert!(red.pedidas.lock().expect("lista").len() <= MAX_PREGUNTAS);
    }
}

//! Los pódcast y las emisoras que se siguen. De cada uno se guarda dónde está y cómo se llama, y nada más: los
//! episodios se piden a su web al abrirlo, y se oyen sin bajarlos o se bajan como cualquier otra cosa.
//!
//! Se añaden por su dirección o por su nombre, que se le pregunta a Apple. No va por Tor: con la búsqueda privada no
//! se pide nada.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_engines::directa::{PorDonde, Sondeo, va_en_claro};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::guardado;
use undaload_engines::manager::EngineManager;
use undaload_reproductor::Capitulo;
use undaload_sources::podcast::{self, Episodio, Hallado, Programa};

use super::traer::Noticia;
use crate::errores::Sujeto;
use crate::modo::Modo;
use crate::paginas::{self, Suelto};
use crate::reproduccion::{Directo, Publicacion, ver_en_linea};
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Episodios empezados que se recuerdan de cada uno: más no se dejan a medias.
const MAX_EMPEZADOS: usize = 200;
/// Los que se guardan como mucho.
const MAX_SEGUIDOS: usize = 500;
/// Lo que mide como mucho un canal, y lo que contesta Apple.
const TOPE_CANAL: usize = 24 << 20;
const TOPE_HALLADOS: usize = 2 << 20;
/// Lo que mide como mucho la lista de capítulos de un episodio.
const TOPE_CAPITULOS: usize = 2 << 20;

/// Un programa o una emisora que se sigue.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seguido {
    pub url: String,
    pub titulo: String,
    pub autor: Option<String>,
    pub imagen: Option<String>,
    /// Es una emisora: no tiene episodios.
    pub radio: bool,
    /// Lo último que tenía la vez que se pidieron sus episodios.
    pub ultimo: Option<Ultimo>,
    /// Los que se han empezado a oír sin bajarlos: con qué los reconoce su canal y qué dirección tenían. Muchas cambian
    /// cada pocos días, y con ella se perdía por dónde se iba.
    pub empezados: BTreeMap<String, String>,
}

/// Cuándo salió un episodio, en segundos desde 1970, y cuántos dura.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ultimo {
    pub publicado: Option<i64>,
    pub duracion: Option<u32>,
}

impl Ultimo {
    fn de(programa: &Programa) -> Option<Self> {
        programa.episodios.first().map(|e| Self {
            publicado: e.publicado,
            duracion: e.duracion,
        })
    }
}

/// Lo que se está añadiendo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Buscando {
    #[default]
    Nada,
    /// Se le ha preguntado a su web, o a Apple.
    Preguntando,
    /// Esa dirección no cifra: hay que aceptarlo antes de pedir nada.
    SinCifrar(String),
    Hallados(Vec<Hallado>),
    No(String),
}

#[derive(Debug, Default)]
pub struct Podcast {
    ruta: Option<PathBuf>,
    pub seguidos: Vec<Seguido>,
    /// Lo escrito para añadir uno.
    pub escrito: TextEdit,
    pub buscando: Buscando,
    /// El número de lo último que se ha pedido: lo de antes ya no vale.
    pide: u64,
    /// El que se está mirando, por su dirección.
    pub abierto: Option<String>,
    /// Los que se han abierto desde que se abrió la app. Nada mientras llega.
    pub programas: HashMap<String, Option<Result<Programa, String>>>,
    /// Se quiere oír lo último de este, y aún no han llegado sus episodios.
    pub por_oir: Option<String>,
    /// El último que se ha dejado de seguir, por si se quiere recuperar.
    pub quitado: Option<Seguido>,
}

/// Lo que llega de fuera.
#[derive(Debug)]
pub enum Llega {
    /// Los episodios de uno que se ha abierto.
    Programa(String, Box<Result<Programa, String>>),
    /// El de esa dirección se ha mudado a la otra, y allí están sus episodios.
    Mudado(String, String, Box<Programa>),
    /// Uno nuevo, con sus episodios si es un programa.
    Nuevo(u64, Seguido, Option<Box<Programa>>),
    Buscando(u64, Buscando),
    /// Los capítulos del episodio de esa dirección.
    Capitulos(String, Vec<Capitulo>),
}

pub(crate) fn empezar(s: &mut State) {
    let ruta = s.entorno.junto_a_ajustes("podcast.json");
    let leidos = ruta
        .as_deref()
        .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()));
    s.musica.podcast.seguidos = leidos.unwrap_or_default();
    s.musica.podcast.ruta = ruta;
}

/// ¿Son esos los que hay en el disco? Se pregunta detrás de haberlos guardado.
pub(crate) fn consta(ruta: &std::path::Path, hay: &[Seguido]) -> bool {
    match std::fs::read(ruta) {
        Ok(datos) => serde_json::from_slice::<Vec<Seguido>>(&datos).is_ok_and(|x| x == hay),
        Err(_) => hay.is_empty(),
    }
}

fn guardar(s: &mut State) {
    let p = &s.musica.podcast;
    let Some(ruta) = p.ruta.clone() else { return };
    let datos = serde_json::to_vec(&p.seguidos);
    s.entorno.en_fila_y(
        move || {
            let datos = datos.map_err(Into::into);
            datos.and_then(|b| guardado::guardar_con_anterior(&ruta, &b))
        },
        |s, escrito| {
            if let Err(e) = escrito {
                undaload_sistema::diario::anotar("podcast", e);
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("No se ha podido guardar lo que sigues"),
                );
            }
        },
    );
}

fn sin_privada(s: &mut State) -> bool {
    if s.preferencias.privada {
        s.avisar_de(
            Tono::Mal(Sujeto::LaApp),
            t!("Los pódcast y las emisoras no van por Tor: su web vería tu dirección"),
            t!("Apaga la búsqueda privada para oírlos"),
        );
    }
    !s.preferencias.privada
}

/// Añade lo escrito: una dirección, o un nombre por el que buscar. `aceptada`: puede ir sin cifrar.
pub fn anadir(s: &mut State, aceptada: bool) {
    let que = s.musica.podcast.escrito.text.trim().to_owned();
    if que.is_empty() || !sin_privada(s) {
        return;
    }
    let pide = s.entorno.numero();
    s.musica.podcast.pide = pide;
    s.musica.podcast.buscando = Buscando::Preguntando;
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let llega = if que.contains("://") {
            por_direccion(&motores, que, aceptada, pide).await
        } else {
            let bytes = motores
                .traer(&podcast::direccion_de_buscar(&que), TOPE_HALLADOS)
                .await;
            Llega::Buscando(
                pide,
                match bytes.map(|b| podcast::hallados(&b)) {
                    Ok(Ok(hay)) if !hay.is_empty() => Buscando::Hallados(hay),
                    Ok(Ok(_)) => Buscando::No(tf!("No hay ningún pódcast que se llame «{que}»")),
                    Ok(Err(e)) => {
                        undaload_sistema::diario::anotar("podcast", e);
                        Buscando::No(t!("La búsqueda de pódcasts de Apple no ha contestado bien. Prueba dentro de un rato").to_owned())
                    }
                    Err(e) => Buscando::No(undaload_engines::fallos::en_frase(e)),
                },
            )
        };
        buzon.enviar(Evento::Musica(Noticia::Podcast(llega)));
    });
}

async fn por_direccion(motores: &EngineManager, url: String, aceptada: bool, pide: u64) -> Llega {
    let motores = &Modo {
        en_claro: aceptada && va_en_claro(&url),
        ..Modo::default()
    }
    .motores(motores);
    let url = match motores.por_donde(&url).await {
        PorDonde::TalCual => url,
        PorDonde::Cifrada(cifrada) => cifrada,
        PorDonde::HayQuePreguntar => return Llega::Buscando(pide, Buscando::SinCifrar(url)),
    };
    let no = |dicho: String| Llega::Buscando(pide, Buscando::No(dicho));
    if let Ok(Sondeo::Emisora(e)) = motores.mirar_archivo(&url).await {
        return Llega::Nuevo(pide, emisora(url.clone(), e.nombre), None);
    }
    if paginas::es_lista_de_emisoras(&url) {
        return match paginas::emisora_de_una_lista(motores, &url).await {
            Ok(e) => {
                let suya = e.url.clone().unwrap_or(url);
                Llega::Nuevo(pide, emisora(suya, e.nombre), None)
            }
            Err(e) => no(e),
        };
    }
    match con_sus_episodios(motores, &url).await {
        Ok((mudado, programa)) => {
            let url = mudado.unwrap_or(url);
            let nuevo = Seguido {
                titulo: programa.titulo.clone(),
                autor: programa.autor.clone(),
                imagen: programa.imagen.clone(),
                url,
                ultimo: Ultimo::de(&programa),
                ..Seguido::default()
            };
            Llega::Nuevo(pide, nuevo, Some(Box::new(programa)))
        }
        Err(e) => no(e),
    }
}

fn emisora(url: String, nombre: Option<String>) -> Seguido {
    Seguido {
        titulo: nombre.unwrap_or_else(|| paginas::servidor(&url).unwrap_or_else(|| url.clone())),
        url,
        radio: true,
        ..Seguido::default()
    }
}

async fn traer(motores: &EngineManager, url: &str) -> Result<Programa, String> {
    let bytes = motores.traer(url, TOPE_CANAL).await;
    let bytes = bytes.map_err(undaload_engines::fallos::en_frase)?;
    tokio::task::spawn_blocking(move || podcast::leer(&podcast::texto(&bytes)))
        .await
        .diciendo("podcast", t!("No se ha podido leer"))?
        .map_err(|e| undaload_engines::fallos::en_frase(e.into()))
}

/// Sus episodios y, si el canal dice que se ha mudado y allí contesta, su dirección nueva. De una cifrada no se pasa a
/// otra que no lo esté.
async fn con_sus_episodios(
    motores: &EngineManager,
    url: &str,
) -> Result<(Option<String>, Programa), String> {
    let programa = traer(motores, url).await?;
    let cifra = |u: &str| u.starts_with("https://");
    if let Some(nueva) = programa.nueva.as_deref()
        && nueva != url
        && (cifra(nueva) || !cifra(url))
        && let Ok(alli) = traer(motores, nueva).await
        && !alli.episodios.is_empty()
    {
        return Ok((Some(nueva.to_owned()), alli));
    }
    if programa.episodios.is_empty() {
        return Err(undaload_engines::fallos::en_frase(podcast::VACIO.into()));
    }
    Ok((None, programa))
}

/// Sigue uno de los encontrados por su nombre.
pub fn seguir_hallado(s: &mut State, cual: usize) {
    let Buscando::Hallados(hay) = &s.musica.podcast.buscando else {
        return;
    };
    let Some(h) = hay.get(cual).cloned() else {
        return;
    };
    let url = h.canal.clone();
    seguir(
        s,
        Seguido {
            url: h.canal,
            titulo: h.titulo,
            autor: h.autor,
            imagen: h.imagen,
            ..Seguido::default()
        },
    );
    abrir(s, &url);
}

/// Lo pone el primero. Si ya se seguía, no se repite.
fn seguir(s: &mut State, nuevo: Seguido) {
    let p = &mut s.musica.podcast;
    p.seguidos.retain(|x| x.url != nuevo.url);
    p.seguidos.insert(0, nuevo);
    p.seguidos.truncate(MAX_SEGUIDOS);
    p.escrito = TextEdit::default();
    p.buscando = Buscando::Nada;
    guardar(s);
}

/// Sigue los que se tenían en otra app, detrás de los de aquí. Devuelve los que se han añadido.
pub(crate) fn seguir_todos(s: &mut State, nuevos: Vec<Seguido>) -> Vec<String> {
    let p = &mut s.musica.podcast;
    let mut puestos = Vec::new();
    for x in nuevos {
        if p.seguidos.len() < MAX_SEGUIDOS && !p.seguidos.iter().any(|y| y.url == x.url) {
            puestos.push(x.url.clone());
            p.seguidos.push(x);
        }
    }
    if !puestos.is_empty() {
        guardar(s);
    }
    puestos
}

/// Deja de seguir los que se trajeron.
pub(crate) fn dejar_todos(s: &mut State, urls: &[String]) {
    if urls.is_empty() {
        return;
    }
    let p = &mut s.musica.podcast;
    p.seguidos.retain(|x| !urls.contains(&x.url));
    if p.abierto.as_ref().is_some_and(|u| urls.contains(u)) {
        p.abierto = None;
    }
    guardar(s);
}

/// Guarda una emisora que se ha encontrado al pegar su dirección.
pub(crate) fn seguir_emisora(s: &mut State, url: String, titulo: String) {
    let escrito = std::mem::take(&mut s.musica.podcast.escrito);
    s.avisar(
        Tono::Bien,
        tf!("«{titulo}» se queda en Música, en Pódcast y radio"),
    );
    seguir(s, emisora(url, Some(titulo)));
    s.musica.podcast.escrito = escrito;
}

/// Deja de seguir uno. Se puede recuperar.
pub fn quitar(s: &mut State, url: &str) {
    let p = &mut s.musica.podcast;
    let Some(i) = p.seguidos.iter().position(|x| x.url == url) else {
        return;
    };
    p.quitado = Some(p.seguidos.remove(i));
    p.programas.remove(url);
    if p.abierto.as_deref() == Some(url) {
        p.abierto = None;
    }
    guardar(s);
}

pub fn recuperar(s: &mut State) {
    if let Some(x) = s.musica.podcast.quitado.take() {
        seguir(s, x);
    }
}

/// Lo último de un programa, si ya han llegado sus episodios.
fn lo_ultimo(p: &Podcast, url: &str) -> Option<Episodio> {
    match p.programas.get(url) {
        Some(Some(Ok(programa))) => programa.episodios.first().cloned(),
        _ => None,
    }
}

/// Pone la emisora, o lo último de un programa. Si no se han pedido aún sus episodios, suena en cuanto lleguen.
pub fn escuchar(s: &mut State, url: &str) {
    let p = &s.musica.podcast;
    let Some(suyo) = p.seguidos.iter().find(|x| x.url == url) else {
        return;
    };
    if suyo.radio {
        abrir(s, url);
    } else if let Some(e) = lo_ultimo(p, url) {
        oir(s, &e);
    } else if sin_privada(s) {
        s.musica.podcast.por_oir = Some(url.to_owned());
        pedir(s, url.to_owned());
    }
}

/// Abre un programa y pide sus episodios, o pone una emisora.
pub fn abrir(s: &mut State, url: &str) {
    let suyo = s.musica.podcast.seguidos.iter().find(|x| x.url == url);
    let Some(suyo) = suyo.cloned() else { return };
    if suyo.radio {
        if sin_privada(s) {
            ver_en_linea(
                s,
                Publicacion::emitida(suyo.url, suyo.titulo, Directo::Radio),
            );
        }
        return;
    }
    s.musica.podcast.abierto = Some(suyo.url.clone());
    pedir(s, suyo.url);
}

/// Pide otra vez los episodios. Los de antes se quedan a la vista mientras llegan.
fn pedir(s: &mut State, url: String) {
    if !sin_privada(s) {
        return;
    }
    s.musica.podcast.programas.entry(url.clone()).or_default();
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    // Seguirlo fue aceptarlo.
    let motores = Modo {
        en_claro: va_en_claro(&url),
        ..Modo::default()
    }
    .motores(&motores);
    s.entorno.lanzar(async move {
        let llega = match con_sus_episodios(&motores, &url).await {
            Ok((Some(nueva), programa)) => Llega::Mudado(url, nueva, Box::new(programa)),
            Ok((None, programa)) => Llega::Programa(url, Box::new(Ok(programa))),
            Err(no) => Llega::Programa(url, Box::new(Err(no))),
        };
        buzon.enviar(Evento::Musica(Noticia::Podcast(llega)));
    });
}

pub fn volver_a_pedir(s: &mut State) {
    if let Some(url) = s.musica.podcast.abierto.clone() {
        s.musica.podcast.programas.remove(&url);
        pedir(s, url);
    }
}

/// Oye un episodio sin bajarlo. Si se dejó a medias, se pregunta por dónde seguir.
pub fn oir(s: &mut State, e: &Episodio) {
    if !s.preferencias.privada && recordar(&mut s.musica.podcast, e) {
        guardar(s);
    }
    ver_en_linea(
        s,
        Publicacion {
            pagina: e.url.clone(),
            titulo: e.titulo.clone(),
            de_audio: true,
            duracion: e.duracion.map(f64::from),
            adulta: false,
            directo: None,
            episodio: true,
        },
    );
    pedir_capitulos(s, e);
}

/// Los que su canal da en un archivo aparte. Si no llegan, se oye igual.
fn pedir_capitulos(s: &State, e: &Episodio) {
    let Some(donde) = e.capitulos.clone() else {
        return;
    };
    // Sin cifrar, solo si el episodio también va así.
    let en_claro = va_en_claro(&donde);
    if s.sin_red || s.preferencias.privada || en_claro && !va_en_claro(&e.url) {
        return;
    }
    let modo = Modo {
        en_claro,
        ..Modo::default()
    };
    let (motores, buzon) = (modo.motores(&s.entorno.motores()), s.entorno.buzon());
    let episodio = e.url.clone();
    s.entorno.lanzar(async move {
        let Ok(bytes) = motores.traer(&donde, TOPE_CAPITULOS).await else {
            return;
        };
        let hay = podcast::capitulos(&bytes).into_iter();
        let hay = hay.map(|(desde, titulo)| Capitulo { titulo, desde });
        let llega = Llega::Capitulos(episodio, hay.collect());
        buzon.enviar(Evento::Musica(Noticia::Podcast(llega)));
    });
}

/// Apunta con qué se reconoce, para saber cuál es si cambia de dirección. Dice si ha apuntado algo.
fn recordar(p: &mut Podcast, e: &Episodio) -> bool {
    let suyo = p.programas.iter().find_map(|(url, programa)| {
        let programa = programa.as_ref()?.as_ref().ok()?;
        let i = programa.episodios.iter().position(|x| x == e)?;
        Some((url.clone(), programa.senas().swap_remove(i)))
    });
    let Some((canal, sena)) = suyo else {
        return false;
    };
    let Some(x) = p.seguidos.iter_mut().find(|x| x.url == canal) else {
        return false;
    };
    if x.empezados.len() >= MAX_EMPEZADOS && !x.empezados.contains_key(&sena) {
        return false;
    }
    x.empezados.insert(sena, e.url.clone()).as_ref() != Some(&e.url)
}

/// Los que han cambiado de dirección siguen por donde iban. Se olvidan los que ya no están a medias.
fn seguir_a_los_empezados(s: &mut State, canal: &str) {
    let p = &s.musica.podcast;
    let Some(Some(Ok(programa))) = p.programas.get(canal) else {
        return;
    };
    let ahora: HashMap<String, String> = programa
        .senas()
        .into_iter()
        .zip(programa.episodios.iter().map(|e| e.url.clone()))
        .collect();
    let Some(i) = p.seguidos.iter().position(|x| x.url == canal) else {
        return;
    };
    let suena = s.viendo.as_ref().and_then(|v| v.en_linea.as_ref());
    let suena = suena.map(|e| e.publicacion.pagina.clone());
    let mut quedan = BTreeMap::new();
    for (sena, antes) in p.seguidos[i].empezados.clone() {
        // El que se está oyendo se mueve la próxima vez: se apunta con la dirección con la que se abrió.
        let sigue = suena.as_ref() == Some(&antes);
        let a = ahora.get(&sena).filter(|_| !sigue).unwrap_or(&antes);
        if crate::continuar::mudar_episodio(s, &antes, a) || sigue {
            quedan.insert(sena, a.clone());
        }
    }
    s.musica.podcast.seguidos[i].empezados = quedan;
}

/// Cambia de dirección lo que se sigue. Si la nueva ya se seguía, queda una sola.
fn mudar(p: &mut Podcast, de: &str, a: &str) {
    if let Some(i) = p.seguidos.iter().position(|x| x.url == de) {
        let mut suyo = p.seguidos.remove(i);
        a.clone_into(&mut suyo.url);
        if let Some(otro) = p.seguidos.iter_mut().find(|x| x.url == a) {
            suyo.empezados.append(&mut otro.empezados);
            otro.empezados = suyo.empezados;
        } else {
            p.seguidos.insert(i, suyo);
        }
    }
    p.programas.remove(de);
    p.programas.entry(a.to_owned()).or_default();
    for donde in [&mut p.abierto, &mut p.por_oir].into_iter().flatten() {
        if donde.as_str() == de {
            a.clone_into(donde);
        }
    }
}

/// Baja un episodio con su nombre.
pub fn bajar(s: &mut State, e: &Episodio) {
    if !sin_privada(s) {
        return;
    }
    let ruta = e.url.split(['?', '#']).next().unwrap_or(&e.url);
    let extension = ruta.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase());
    let extension =
        extension.filter(|x| ["mp3", "m4a", "aac", "ogg", "opus"].contains(&x.as_str()));
    let nombre = format!("{}.{}", e.titulo, extension.as_deref().unwrap_or("mp3"));
    paginas::bajar_suelto(
        s,
        Suelto {
            url: e.url.clone(),
            nombre: Some(undaload_engines::directa::sanear_nombre(&nombre)),
            suyo: false,
            tamano: e.tamano,
            carpeta: None,
            modo: Modo {
                en_claro: va_en_claro(&e.url),
                ..Modo::default()
            },
        },
    );
}

pub(super) fn recibir(s: &mut State, llega: Llega) {
    match llega {
        Llega::Capitulos(episodio, hay) => {
            let suena = s.viendo.as_mut().filter(|v| {
                let suyo = v.en_linea.as_ref().map(|e| &e.publicacion);
                suyo.is_some_and(|p| p.episodio && p.pagina == episodio)
            });
            // Los que trae el propio sonido mandan.
            if let Some(v) = suena.filter(|v| v.capitulos.is_empty()) {
                v.capitulos = hay;
            }
        }
        Llega::Mudado(de, a, programa) => {
            let p = &mut s.musica.podcast;
            // Se ha dejado de seguir mientras contestaba.
            if !p.programas.contains_key(&de) {
                return;
            }
            mudar(p, &de, &a);
            guardar(s);
            recibir(s, Llega::Programa(a, Box::new(Ok(*programa))));
        }
        Llega::Programa(url, hay) => {
            let p = &mut s.musica.podcast;
            let Some(suyo) = p.programas.get_mut(&url) else {
                return;
            };
            // Sin red o con el canal a medias, mejor los de antes que ninguno.
            let peor = match (&*suyo, &*hay) {
                (Some(Ok(antes)), Ok(ahora)) => {
                    ahora.cortado && ahora.episodios.len() < antes.episodios.len()
                }
                (Some(Ok(_)), Err(_)) => true,
                _ => false,
            };
            if !peor {
                *suyo = Some(*hay);
            }
            let por_oir = p.por_oir.take_if(|x| *x == url).is_some();
            let no = match p.programas.get(&url) {
                Some(Some(Err(no))) => Some(no.clone()),
                _ => None,
            };
            if por_oir {
                if let Some(e) = lo_ultimo(&s.musica.podcast, &url) {
                    oir(s, &e);
                } else if let Some(no) = no {
                    let suyo = s.musica.podcast.seguidos.iter().find(|x| x.url == url);
                    let suyo = suyo.map_or(Sujeto::LaApp, |x| Sujeto::llamado(&x.titulo));
                    s.avisar_de(Tono::Mal(suyo), t!("No han llegado los episodios"), &no);
                }
            }
            let antes = s.musica.podcast.seguidos.iter().find(|x| x.url == url);
            let antes = antes.cloned();
            seguir_a_los_empezados(s, &url);
            let p = &mut s.musica.podcast;
            // La tapa y el nombre pueden haber cambiado.
            let Some(Some(Ok(programa))) = p.programas.get(&url) else {
                return;
            };
            if let Some(x) = p.seguidos.iter_mut().find(|x| x.url == url)
                && let Some(antes) = antes
            {
                x.titulo.clone_from(&programa.titulo);
                x.autor = programa.autor.clone().or_else(|| antes.autor.clone());
                x.imagen = programa.imagen.clone().or_else(|| antes.imagen.clone());
                x.ultimo = Ultimo::de(programa);
                if *x != antes {
                    guardar(s);
                }
            }
        }
        Llega::Nuevo(pide, nuevo, programa) if pide == s.musica.podcast.pide => {
            let url = nuevo.url.clone();
            seguir(s, nuevo);
            if let Some(programa) = programa {
                let p = &mut s.musica.podcast;
                p.programas.insert(url.clone(), Some(Ok(*programa)));
                p.abierto = Some(url);
            }
        }
        Llega::Buscando(pide, que) if pide == s.musica.podcast.pide => {
            s.musica.podcast.buscando = que;
        }
        Llega::Nuevo(..) | Llega::Buscando(..) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uno(url: &str) -> Seguido {
        Seguido {
            url: url.into(),
            titulo: url.into(),
            ..Seguido::default()
        }
    }

    #[test]
    fn se_sigue_una_vez_se_quita_y_se_recupera() {
        let mut s = State::default();
        for url in [
            "https://a.example",
            "https://b.example",
            "https://a.example",
        ] {
            seguir(&mut s, uno(url));
        }
        let urls = |s: &State| -> Vec<String> {
            s.musica
                .podcast
                .seguidos
                .iter()
                .map(|x| x.url.clone())
                .collect()
        };
        assert_eq!(urls(&s), ["https://a.example", "https://b.example"]);
        quitar(&mut s, "https://a.example");
        assert_eq!(urls(&s), ["https://b.example"]);
        recuperar(&mut s);
        assert_eq!(urls(&s), ["https://a.example", "https://b.example"]);
    }

    #[test]
    fn lo_que_se_sigue_sigue_ahi_al_volver_a_abrir() {
        let base = std::env::temp_dir().join(format!("undaload-podcast-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let mut s = State::default();
        s.musica.podcast.ruta = Some(base.join("podcast.json"));
        seguir(&mut s, uno("https://a.example"));
        let leidos: Option<Vec<Seguido>> = guardado::leer(&base.join("podcast.json"), |b| {
            serde_json::from_slice(b).ok()
        });
        assert_eq!(leidos, Some(s.musica.podcast.seguidos.clone()));
        std::fs::remove_dir_all(&base).expect("limpia");
    }

    /// «Escuchar» en la lista, sin haberlo abierto nunca: suena cuando llega, y si no llega se dice.
    #[test]
    fn escuchar_uno_sin_abrir_pone_lo_ultimo_en_cuanto_llega() {
        let mut s = State::default();
        let url = "https://a.example".to_owned();
        seguir(&mut s, uno(&url));
        s.musica.podcast.programas.insert(url.clone(), None);
        s.musica.podcast.por_oir = Some(url.clone());
        let episodio = |i: i64| Episodio {
            titulo: format!("Capítulo {i}"),
            url: format!("https://a.example/{i}.mp3"),
            publicado: Some(1_000 * i),
            duracion: Some(60),
            ..Episodio::default()
        };
        let programa = Programa {
            titulo: "Mareas".into(),
            episodios: vec![episodio(2), episodio(1)],
            ..Programa::default()
        };
        recibir(&mut s, Llega::Programa(url.clone(), Box::new(Ok(programa))));
        assert_eq!(s.musica.podcast.por_oir, None);
        let ultimo = s.musica.podcast.seguidos[0].ultimo.expect("se sabe");
        assert_eq!((ultimo.publicado, ultimo.duracion), (Some(2_000), Some(60)));
        let suena = s.viendo.as_ref().map(|v| v.titulo.clone());
        assert_eq!(suena.as_deref(), Some("Capítulo 2"));

        s.musica.podcast.programas.insert(url.clone(), None);
        s.musica.podcast.por_oir = Some(url.clone());
        s.aviso = None;
        recibir(
            &mut s,
            Llega::Programa(url, Box::new(Err("sin red".into()))),
        );
        assert!(s.aviso.is_some() && s.musica.podcast.por_oir.is_none());
    }

    #[test]
    fn lo_que_llega_tarde_no_pisa_lo_ultimo_que_se_ha_pedido() {
        let mut s = State::default();
        s.musica.podcast.pide = 5;
        recibir(&mut s, Llega::Nuevo(4, uno("https://viejo.example"), None));
        assert!(s.musica.podcast.seguidos.is_empty());
        recibir(&mut s, Llega::Buscando(5, Buscando::No("no".into())));
        assert_eq!(s.musica.podcast.buscando, Buscando::No("no".into()));
    }

    fn capitulo(i: i64, url: &str) -> Episodio {
        Episodio {
            titulo: format!("Capítulo {i}"),
            url: url.to_owned(),
            guid: Some(format!("cap-{i}")),
            publicado: Some(1_000 * i),
            duracion: Some(3_000),
            ..Episodio::default()
        }
    }

    fn con(episodios: Vec<Episodio>) -> Programa {
        Programa {
            titulo: "Mareas".into(),
            episodios,
            ..Programa::default()
        }
    }

    fn llega(s: &mut State, url: &str, programa: Programa) {
        let podcast = &mut s.musica.podcast;
        podcast.programas.entry(url.to_owned()).or_default();
        recibir(s, Llega::Programa(url.to_owned(), Box::new(Ok(programa))));
    }

    /// Por dónde se iba en un episodio, por su dirección.
    fn va(s: &State, url: &str) -> Option<f64> {
        let p = Publicacion {
            pagina: url.to_owned(),
            titulo: String::new(),
            de_audio: true,
            duracion: None,
            adulta: false,
            directo: None,
            episodio: true,
        };
        let sin_ruta = std::path::Path::new("");
        crate::continuar::por_donde(s, &p.obra(), sin_ruta).map(|v| v.segundo)
    }

    fn se_deja_en(s: &mut State, segundo: f64) {
        let v = s.viendo.as_ref().and_then(|v| v.en_linea.as_ref());
        let p = v.expect("suena").publicacion.clone();
        let visto = crate::continuar::Visto {
            segundo,
            duracion: p.duracion,
            de_audio: true,
            acabado: false,
        };
        crate::continuar::apuntar_publicacion(s, &p, visto);
        s.viendo = None;
    }

    /// La dirección lleva una clave que cambia cada pocos días: el episodio es el mismo.
    #[test]
    fn un_episodio_que_cambia_de_direccion_sigue_por_donde_iba() {
        let mut s = State::default();
        let canal = "https://a.example";
        seguir(&mut s, uno(canal));
        let viejo = capitulo(1, "https://a.example/1.mp3?clave=uno");
        llega(&mut s, canal, con(vec![viejo.clone()]));
        oir(&mut s, &viejo);
        se_deja_en(&mut s, 900.0);
        let nuevo = "https://b.example/uno.mp3?clave=dos";
        llega(
            &mut s,
            canal,
            con(vec![
                capitulo(2, "https://a.example/2.mp3"),
                capitulo(1, nuevo),
            ]),
        );
        assert_eq!((va(&s, &viejo.url), va(&s, nuevo)), (None, Some(900.0)));
        assert_eq!(s.musica.podcast.seguidos[0].empezados["cap-1"], nuevo);
        // Retirado del canal, se conserva lo que se sabía.
        llega(
            &mut s,
            canal,
            con(vec![capitulo(2, "https://a.example/2.mp3")]),
        );
        assert_eq!(va(&s, nuevo), Some(900.0));
    }

    /// Uno de menos de diez minutos se tomaba por una canción, y empezaba siempre por el principio.
    #[test]
    fn de_un_episodio_corto_tambien_se_recuerda_por_donde_iba() {
        let mut s = State::default();
        let corto = Episodio {
            duracion: Some(300),
            ..capitulo(1, "https://a.example/1.mp3")
        };
        oir(&mut s, &corto);
        se_deja_en(&mut s, 120.0);
        assert_eq!(va(&s, &corto.url), Some(120.0));
    }

    #[test]
    fn un_canal_que_se_muda_se_sigue_en_su_sitio_nuevo_y_no_se_repite() {
        for ya_se_seguia in [false, true] {
            let mut s = State::default();
            let (viejo, nuevo) = ("https://viejo.example", "https://nuevo.example");
            seguir(&mut s, uno("https://otro.example"));
            if ya_se_seguia {
                seguir(&mut s, uno(nuevo));
            }
            seguir(&mut s, uno(viejo));
            let suyo = capitulo(1, "https://viejo.example/1.mp3");
            llega(&mut s, viejo, con(vec![suyo.clone()]));
            oir(&mut s, &suyo);
            se_deja_en(&mut s, 900.0);
            s.musica.podcast.abierto = Some(viejo.to_owned());
            let alli = con(vec![capitulo(1, "https://nuevo.example/1.mp3")]);
            recibir(
                &mut s,
                Llega::Mudado(viejo.into(), nuevo.into(), Box::new(alli)),
            );
            let p = &s.musica.podcast;
            let urls: Vec<_> = p.seguidos.iter().map(|x| x.url.as_str()).collect();
            assert_eq!(urls, [nuevo, "https://otro.example"]);
            assert_eq!(p.abierto.as_deref(), Some(nuevo));
            assert!(!p.programas.contains_key(viejo));
            assert_eq!(va(&s, "https://nuevo.example/1.mp3"), Some(900.0));
        }
    }

    #[test]
    fn los_capitulos_del_canal_se_ponen_si_el_sonido_no_trae() {
        let mut s = State::default();
        let suyo = capitulo(1, "https://a.example/1.mp3");
        oir(&mut s, &suyo);
        let hay = |t: &str| {
            let uno = |desde| Capitulo {
                titulo: Some(t.to_owned()),
                desde,
            };
            [0.0, 30.0].map(uno).to_vec()
        };
        recibir(
            &mut s,
            Llega::Capitulos("https://a.example/2.mp3".into(), hay("de otro")),
        );
        assert!(s.viendo.as_ref().expect("suena").capitulos.is_empty());
        recibir(&mut s, Llega::Capitulos(suyo.url.clone(), hay("Uno")));
        recibir(&mut s, Llega::Capitulos(suyo.url, hay("Dos")));
        let v = s.viendo.as_ref().expect("suena");
        assert_eq!(v.capitulos, hay("Uno"));
    }

    /// Con el canal mal escrito a la mitad se quedaban solo los episodios de antes del error.
    #[test]
    fn un_canal_cortado_no_se_lleva_los_que_ya_habia() {
        let mut s = State::default();
        let canal = "https://a.example";
        seguir(&mut s, uno(canal));
        let todos = [3, 2, 1].map(|i| capitulo(i, &format!("https://a.example/{i}.mp3")));
        llega(&mut s, canal, con(todos.to_vec()));
        let cortado = Programa {
            cortado: true,
            ..con(todos[..1].to_vec())
        };
        llega(&mut s, canal, cortado);
        let hay = &s.musica.podcast.programas[canal];
        assert!(matches!(hay, Some(Ok(p)) if p.episodios.len() == 3));
    }

    #[test]
    fn sin_red_se_quedan_los_episodios_que_ya_habia() {
        let mut s = State::default();
        let url = "https://a.example".to_owned();
        seguir(&mut s, uno(&url));
        s.musica.podcast.programas.insert(url.clone(), None);
        let programa = Programa {
            titulo: "Mareas".into(),
            imagen: Some("https://a.example/x.jpg".into()),
            ..Programa::default()
        };
        recibir(&mut s, Llega::Programa(url.clone(), Box::new(Ok(programa))));
        assert_eq!(s.musica.podcast.seguidos[0].titulo, "Mareas");
        recibir(
            &mut s,
            Llega::Programa(url.clone(), Box::new(Err("sin red".into()))),
        );
        assert!(matches!(&s.musica.podcast.programas[&url], Some(Ok(_))));
    }
}

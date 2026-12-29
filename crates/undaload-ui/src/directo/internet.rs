//! Internet, por el camino directo: buscar, leer páginas y seguir sus enlaces. Se lee sin sesión, sin cookies y sin llegar a la red de casa.
//!
//! A una página solo se va si ha salido buscando, si estaba en otra que se ha leído o si la persona ha dicho cuál. Una dirección escrita
//! por el modelo podría llevar dentro algo que ha leído.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::web as webs;
use undaload_sources::propio::Sale;
use undaload_sources::{leida, rank};

use super::{Hace, Noticia};
use crate::agente::ojos::Abiertos;
use crate::lector::{Lector, Pagina, SinBuscar};
use crate::navegador::libro::vetada;
use crate::runtime::Evento;
use crate::state::{Dialogo, State};

/// Lo que sale de una búsqueda, y los enlaces que se dan de una página.
const SALEN: usize = 8;
const ENLACES: usize = 40;
/// Letras de una página que lee el modelo.
const LETRAS: usize = 12_000;
/// Letras de una dirección, para que pueda decir de dónde lo saca.
const DIRECCION: usize = 160;
/// Letras de lo que se busca.
const PREGUNTA: usize = 200;
/// Cuánto se guarda lo leído, y cuántas páginas.
const SE_GUARDA: Duration = Duration::from_secs(600);
const GUARDADAS: usize = 30;

/// Una página, por su dirección, y cuándo se leyó.
type Leida = (String, Instant, Arc<Pagina>);

/// Las direcciones que han salido, con su número en toda la conversación, y con qué se leen.
#[derive(Clone, Debug, Default)]
pub(super) struct Internet {
    vistas: Arc<Mutex<Vec<String>>>,
    /// Lo ya leído: volver a una página al rato no la pide otra vez.
    leidas: Arc<Mutex<Vec<Leida>>>,
    /// Los documentos en los que ya se ha mirado: antes de eso no se sabe si son lo que dicen.
    miradas: Arc<Mutex<Vec<String>>>,
    abiertos: Abiertos,
}

impl Internet {
    fn ya_mirada(&self, url: &str) -> bool {
        let miradas = self.miradas.lock().unwrap_or_else(PoisonError::into_inner);
        miradas.iter().any(|m| m == url)
    }

    fn mirada(&self, url: &str) {
        if !self.ya_mirada(url) {
            let mut miradas = self.miradas.lock().unwrap_or_else(PoisonError::into_inner);
            miradas.push(url.to_owned());
        }
    }

    /// La portada de una web que ha salido en esta conversación: «w3», «manuales.example» o «Manuales».
    pub(super) fn la_web(&self, dicha: &str) -> Option<String> {
        let suya = self.la_del(dicha);
        let sitio_de = |u: &str| undaload_navega::direccion::sitio(u);
        let sitio = if let Some(suya) = suya {
            sitio_de(&suya)?
        } else {
            let dicha = rank::plegar(dicha.trim()).to_lowercase();
            let sin = dicha.split_once("://").map_or(dicha.as_str(), |(_, r)| r);
            let sin = sin.trim_start_matches("www.").split('/').next()?;
            let junto = sin.replace(' ', "");
            let vistas = self.vistas.lock().unwrap_or_else(PoisonError::into_inner);
            let casa = |s: &String| *s == sin || s.split('.').next() == Some(&junto);
            vistas.iter().filter_map(|v| sitio_de(v)).find(casa)?
        };
        Some(format!("https://{sitio}/"))
    }

    fn numero(&self, direccion: &str) -> usize {
        let mut vistas = self.vistas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = vistas.iter().position(|v| v == direccion) {
            return n + 1;
        }
        vistas.push(direccion.to_owned());
        vistas.len()
    }

    fn guardada(&self, url: &str) -> Option<Arc<Pagina>> {
        let mut leidas = self.leidas.lock().unwrap_or_else(PoisonError::into_inner);
        leidas.retain(|(_, cuando, _)| cuando.elapsed() < SE_GUARDA);
        let suya = leidas.iter().find(|(u, ..)| u == url)?;
        Some(suya.2.clone())
    }

    fn guardar(&self, url: &str, pagina: &Arc<Pagina>) {
        let mut leidas = self.leidas.lock().unwrap_or_else(PoisonError::into_inner);
        if leidas.len() >= GUARDADAS {
            leidas.remove(0);
        }
        leidas.push((url.to_owned(), Instant::now(), pagina.clone()));
    }

    pub(super) fn la_del(&self, numero: &str) -> Option<String> {
        let n: usize = numero.trim().strip_prefix('w')?.parse().ok()?;
        let vistas = self.vistas.lock().unwrap_or_else(PoisonError::into_inner);
        vistas.get(n.checked_sub(1)?).cloned()
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    que: String,
    pagina: String,
    busca: String,
    parte: usize,
    para_que: String,
    idioma: String,
    video: bool,
}

/// Lo que pide, si es de internet.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let es_mia = ["buscar_en_internet", "leer_pagina_web"].contains(&l.nombre.as_str());
    if es_mia && !s.preferencias.internet_de_undine {
        return Some(Hace::Sabe("They have turned this off in Ajustes › Privacidad › Undine mira en internet. Say what you know and that you have not checked it.".to_owned()));
    }
    Some(match l.nombre.as_str() {
        "buscar_en_internet" => buscar(s, &l.id, &p.que, &p.idioma),
        "leer_pagina_web" => leer(s, &l.id, &p),
        "bajar_de_pagina" => bajar(s, &l.id, &p),
        _ => return None,
    })
}

const PIDE_PERSONA: &str = "The search engines ask to prove that one is a person, and only they can do that. Open the search for them with ir_a_web, with the same words, and read it with leer_pagina once they have passed it.";

/// Lo hace fuera de este hilo y le contesta al acabar.
pub(super) fn luego(s: &State, id: &str, hace: impl Future<Output = String> + Send + 'static) {
    luego_con_paginas(s, id, async move { (hace.await, Vec::new()) });
}

/// Lo mismo, con las páginas de las que sale: se enseñan debajo de la respuesta.
fn luego_con_paginas(
    s: &State,
    id: &str,
    hace: impl Future<Output = (String, Vec<(String, String)>)> + Send + 'static,
) {
    let (id, vez, buzon) = (id.to_owned(), s.directo.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let (dice, paginas) = hace.await;
        let noticia = Noticia::Averiguado(id, dice, paginas);
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    });
}

/// Cómo se llama el buscador que tiene puesto la persona.
fn suyo_dicho(s: &State) -> &'static str {
    crate::agente::investigar::su_buscador(s).nombre()
}

fn buscar(s: &mut State, id: &str, que: &str, idioma: &str) -> Hace {
    let que: String = que.trim().chars().take(PREGUNTA).collect();
    if que.is_empty() {
        return Hace::Sabe("It needs que.".to_owned());
    }
    if rank::consulta_vetada(&que, None) {
        return Hace::Sabe("Undaload does not search for that.".to_owned());
    }
    super::ha_leido(s);
    crate::agente::suelta::ha_leido(s, suyo_dicho(s));
    let lector = Lector::con(s, &s.directo.internet.abiertos);
    let internet = s.directo.internet.clone();
    let idioma: String = if idioma.trim().is_empty() {
        undaload_idioma::actual().id().chars().take(2).collect()
    } else {
        idioma.trim().chars().take(2).collect()
    };
    let dice = tf!("Busco «{que}» en internet");
    let corta = si_se_queda_corta(s);
    luego(s, id, async move {
        match lo_que_sale(&lector, &internet, &que, &idioma).await {
            Ok(dice) => dice,
            Err(no) => format!("{no}{}", corta()),
        }
    });
    Hace::Luego(dice)
}

/// Lo que sale al buscar eso, con su número. O por qué no sale nada.
pub(super) async fn lo_que_sale(
    lector: &Lector,
    internet: &Internet,
    que: &str,
    idioma: &str,
) -> Result<String, &'static str> {
    let salen = match lector.buscar(que, idioma).await {
        Ok(mut salen) => {
            salen.sort_by_key(|x| repite(que, x));
            salen
        }
        Err(SinBuscar::PidePersona) => return Err(PIDE_PERSONA),
        Err(SinBuscar::Nada) => {
            return Err(
                "Nothing has come out: try other words. If it is always like this, there is no connection.",
            );
        }
    };
    let hay: Vec<String> = salen
        .iter()
        .take(SALEN)
        .map(|x| {
            let n = internet.numero(&x.direccion);
            let sitio: String = x.direccion.chars().take(DIRECCION).collect();
            let ojo = if repite(que, x) {
                " · CAREFUL: its title only repeats the search, as fake files do"
            } else {
                ""
            };
            format!("w{n} · {} · {sitio}{ojo}\n   {}", x.titulo, x.resumen)
        })
        .collect();
    Ok(format!(
        "{}\nThese are only titles: before telling them that one of these has what they want, read it.",
        de_fuera(&format!("search: {que}"), &hay.join("\n"))
    ))
}

/// Un archivo que se llama justo como lo que se ha buscado, palabra por palabra: así se llaman los de las webs que ponen lo mismo para todo.
fn repite(que: &str, x: &Sale) -> bool {
    const DE_MAS: [&str; 10] = [
        "pdf",
        "epub",
        "gratis",
        "free",
        "download",
        "descargar",
        "online",
        "completo",
        "full",
        "ebook",
    ];
    let palabras = |t: &str| -> std::collections::BTreeSet<String> {
        let suyas = rank::palabras_clave(t).into_iter();
        suyas.filter(|p| !DE_MAS.contains(&p.as_str())).collect()
    };
    let buscado = palabras(que);
    buscado.len() > 1
        && clase_de(&x.direccion) == Some(Clase::Documento)
        && palabras(&x.titulo) == buscado
}

/// Lo que se añade si no ha encontrado nada: la ayuda de Firecrawl, que está apagada. Se cuenta una sola vez, y nunca en privado.
fn si_se_queda_corta(s: &State) -> impl FnOnce() -> String + Send + use<> {
    let p = &s.preferencias;
    let calla = p.firecrawl || p.firecrawl_ofrecido || p.privada;
    let avisa = (!calla).then(|| (s.directo.vez, s.entorno.buzon()));
    move || {
        let Some((vez, buzon)) = avisa else {
            return String::new();
        };
        buzon.enviar(Evento::Directo(vez, Box::new(Noticia::FirecrawlOfrecido)));
        format!(
            " Tell them in one line that Firecrawl, a free service run by others and under its own terms, can also help you search, and that only they can turn it on: {} › {} › {}. This is said once: never again if they do not care for it.",
            t!("Ajustes"),
            t!("Privacidad"),
            t!("Ayuda de Firecrawl")
        )
    }
}

/// Lo escrito por otros va entre marcas: son datos.
fn de_fuera(que: &str, texto: &str) -> String {
    format!("<from_the_web {que}>\n{texto}\n</from_the_web>")
}

/// Adónde se va: a una que ya ha salido, o a la que ha dicho la persona.
fn adonde(s: &State, pagina: &str) -> Result<String, String> {
    const NO: &str = "That address has not come out and they have not said it: search for it with buscar_en_internet, or give a w number.";
    if let Some(suya) = s.directo.internet.la_del(pagina) {
        return Ok(suya);
    }
    let es_direccion = pagina.contains("://") || pagina.contains('.') && !pagina.contains(' ');
    if !es_direccion {
        return Err(NO.to_owned());
    }
    webs::adonde(pagina, &crate::agente::escrito(s)).map_err(|_| NO.to_owned())
}

fn leer(s: &mut State, id: &str, p: &Pide) -> Hace {
    let va = match adonde(s, &p.pagina) {
        Ok(va) => va,
        Err(no) => return Hace::Sabe(no),
    };
    if clase_de(&va) == Some(Clase::Archivo) {
        return Hace::Sabe("That is a download, not a page: use bajar_de_pagina.".to_owned());
    }
    // «museo.example», dicho por ella.
    let va = if va.contains("://") {
        va
    } else {
        format!("https://{va}")
    };
    super::ha_leido(s);
    let sitio = undaload_navega::direccion::sitio(&va).unwrap_or_default();
    crate::agente::suelta::ha_leido(s, &sitio);
    let lector = Lector::con(s, &s.directo.internet.abiertos);
    let internet = s.directo.internet.clone();
    let (busca, parte, dice) = (p.busca.clone(), p.parte.max(1), tf!("Leo {sitio}"));
    luego_con_paginas(s, id, async move {
        leer_una(&lector, &internet, &va, &busca, parte).await
    });
    Hace::Luego(dice)
}

/// Lo que dice una página, y cómo se llama para enseñar de dónde sale.
pub(super) async fn leer_una(
    lector: &Lector,
    internet: &Internet,
    va: &str,
    busca: &str,
    parte: usize,
) -> (String, Vec<(String, String)>) {
    let pagina = match internet.guardada(va) {
        Some(p) => p,
        None => match lector.leer(va, busca).await {
            Ok(p) => {
                internet.mirada(va);
                let p = Arc::new(p);
                internet.guardar(va, &p);
                p
            }
            Err(no) => return (no, Vec::new()),
        },
    };
    let l = &pagina.leida;
    if vetada(&pagina.direccion, &l.titulo) {
        return ("Undaload does not open that page.".to_owned(), Vec::new());
    }
    let texto = con_sus_numeros(internet, &l.texto);
    let texto = una_parte(&texto, busca, parte);
    let mut que = format!("page: {} · {}", pagina.direccion, l.titulo);
    for mas in [&l.autor, &l.fecha].into_iter().flatten() {
        let _ = write!(que, " · {mas}");
    }
    let enlaces = los_que_tocan(internet, &pagina.enlaces, busca);
    let nombre = if l.titulo.trim().is_empty() {
        undaload_navega::direccion::sitio(va).unwrap_or_default()
    } else {
        l.titulo.clone()
    };
    let dice = de_fuera(&que, &format!("{texto}\n\nOther links:\n{enlaces}"));
    (dice, vec![(nombre, pagina.direccion.clone())])
}

/// Con qué lee un ayudante: lo mismo que Undine, y las direcciones se numeran para las dos.
pub(super) fn con_que_leer(s: &mut State) -> (Lector, Internet) {
    super::ha_leido(s);
    crate::agente::suelta::ha_leido(s, suyo_dicho(s));
    let internet = s.directo.internet.clone();
    (Lector::con(s, &internet.abiertos), internet)
}

/// Los enlaces del texto, con su número en lugar de su dirección: «[Entradas][w7]».
fn con_sus_numeros(internet: &Internet, texto: &str) -> String {
    leida::con_otros_enlaces(texto, |dice, url| {
        // Lo que lleva a otra parte de la misma página no lleva a ninguna.
        if url.starts_with("http") && !url.contains('#') {
            format!("[{dice}][w{}]", internet.numero(url))
        } else {
            format!("[{dice}]")
        }
    })
}

/// Una página larga va por partes. Si se busca algo, la primera ya trae los trozos que hablan de ello.
fn una_parte(texto: &str, busca: &str, parte: usize) -> String {
    let letras = texto.chars().count();
    if parte == 1 {
        return lo_que_toca(texto, busca, LETRAS);
    }
    let partes = letras.div_ceil(LETRAS);
    if parte > partes {
        return format!("It has {partes} parts.");
    }
    let suya: String = texto
        .chars()
        .skip((parte - 1) * LETRAS)
        .take(LETRAS)
        .collect();
    format!("(Part {parte} of {partes}.)\n{suya}")
}

/// Lo que cabe. Si se busca algo, el principio y los trozos que hablan de ello.
fn lo_que_toca(texto: &str, busca: &str, caben: usize) -> String {
    if texto.chars().count() <= caben {
        return texto.to_owned();
    }
    let claves = rank::palabras_clave(busca);
    if claves.is_empty() {
        let corto: String = texto.chars().take(caben).collect();
        return format!("{corto}\n(It goes on: call again with busca, or with parte 2.)");
    }
    let mut dice: String = texto.chars().take(caben / 4).collect();
    let empieza = dice.len();
    dice.push_str("\n(…)\n");
    let mut quedan = caben - caben / 4;
    let resto = texto[empieza..].lines().filter(|l| {
        let suyas = rank::palabras_clave(l);
        claves.iter().any(|c| suyas.contains(c))
    });
    for l in resto {
        let largo = l.chars().count();
        if largo > quedan {
            break;
        }
        quedan -= largo;
        dice.push_str(l);
        dice.push('\n');
    }
    dice
}

/// Los enlaces que se le dan: delante los de bajar y los que hablan de lo que se busca.
fn los_que_tocan(internet: &Internet, enlaces: &[(String, String)], busca: &str) -> String {
    let claves = rank::palabras_clave(busca);
    let mut suyos: Vec<(u8, &str, &str)> = enlaces
        .iter()
        .filter(|(e, t)| !vetada(e, t) && (es_un_archivo(e) || t.trim().chars().count() > 2))
        .map(|(e, t)| {
            let de_eso = rank::palabras_clave(t);
            let puesto = match (es_un_archivo(e), claves.iter().any(|c| de_eso.contains(c))) {
                (true, true) => 0,
                (false, true) => 1,
                (true, false) => 2,
                (false, false) => 3,
            };
            (puesto, e.as_str(), t.as_str())
        })
        .collect();
    suyos.sort_by_key(|(puesto, ..)| *puesto);
    let mut dice = String::new();
    for (_, e, t) in suyos.into_iter().take(ENLACES) {
        let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let t: String = t.chars().take(90).collect();
        let que = if es_un_archivo(e) { " · file" } else { "" };
        let _ = writeln!(dice, "w{} · {t}{que}", internet.numero(e));
    }
    dice
}

/// Lo que se baja en lugar de leerse.
const DE_BAJAR: [&str; 30] = [
    "zip", "rar", "7z", "gz", "xz", "tar", "iso", "dmg", "pkg", "epub", "pdf", "mobi", "azw3",
    "cbz", "cbr", "djvu", "mp3", "m4a", "m4b", "flac", "ogg", "opus", "wav", "mp4", "mkv", "avi",
    "webm", "torrent", "exe", "jar",
];

/// Los que se leen por dentro: antes de descargarlos se mira que sean lo que dicen.
const DOCUMENTOS: [&str; 9] = [
    "pdf", "epub", "mobi", "azw3", "djvu", "doc", "docx", "odt", "rtf",
];

/// Lo que hay en una dirección.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clase {
    Pagina,
    Documento,
    Archivo,
}

/// Lo que es, si lo dice cómo acaba su dirección.
fn clase_de(url: &str) -> Option<Clase> {
    let camino = url.split(['?', '#']).next().unwrap_or_default();
    let fin = camino.rsplit('/').next().unwrap_or_default();
    let acaba = fin.rsplit_once('.').map(|(_, c)| c.to_lowercase());
    let acaba = acaba.filter(|_| camino.matches('/').count() > 2);
    match acaba.as_deref() {
        Some(a) if DOCUMENTOS.contains(&a) => Some(Clase::Documento),
        Some(a) if DE_BAJAR.contains(&a) => Some(Clase::Archivo),
        _ => undaload_navega::direccion::es_de_bajar(url).then_some(Clase::Archivo),
    }
}

fn es_un_archivo(url: &str) -> bool {
    matches!(clase_de(url), Some(Clase::Documento | Clase::Archivo))
}

/// Descarga lo que hay en ese enlace. Un documento, solo después de haber mirado dentro: hay webs que ponen el nombre que se busca a
/// cualquier cosa. Una página no es un archivo, y se le dice; solo si lo que se quiere es su vídeo se abre el cuadro de añadir.
fn bajar(s: &mut State, id: &str, p: &Pide) -> Hace {
    let va = match adonde(s, &p.pagina) {
        Ok(va) => va,
        Err(no) => return Hace::Sabe(no),
    };
    if vetada(&va, "") {
        return Hace::Sabe("Undaload does not download that.".to_owned());
    }
    let sitio = undaload_navega::direccion::sitio(&va).unwrap_or_default();
    if p.video {
        return en_el_cuadro(s, &va);
    }
    let clase = clase_de(&va);
    let internet = s.directo.internet.clone();
    if clase == Some(Clase::Archivo) || internet.ya_mirada(&va) && clase.is_some() {
        return descargar(s, &va, &p.para_que);
    }
    super::ha_leido(s);
    crate::agente::suelta::ha_leido(s, &sitio);
    let lector = Lector::con(s, &internet.abiertos);
    let (vez, buzon, id) = (s.directo.vez, s.entorno.buzon(), id.to_owned());
    let para = p.para_que.clone();
    s.entorno.lanzar(async move {
        let clase = match clase {
            Some(c) => c,
            None => lector.que_es(&va).await,
        };
        let dice = match clase {
            Clase::Pagina => "That is a page, not a file: nothing has been downloaded. Read it with leer_pagina_web to find the link of the file. If what they want is the video or the music that plays in it, call this again with video true.".to_owned(),
            Clase::Documento if !internet.ya_mirada(&va) => {
                let dentro = lector.leer(&va, "").await;
                internet.mirada(&va);
                como_empieza(dentro.ok().as_ref())
            }
            Clase::Documento | Clase::Archivo => {
                let noticia = Noticia::Descarga(id, va, para);
                return buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
            }
        };
        let noticia = Noticia::Averiguado(id, dice, Vec::new());
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    });
    Hace::Luego(tf!("Miro qué hay en {sitio}"))
}

/// Lo primero que pone dentro, para que vea si es lo que se ha pedido antes de darlo por bueno.
fn como_empieza(dentro: Option<&Pagina>) -> String {
    /// Letras que se enseñan, y las que hacen falta para saber de qué va.
    const PRIMERAS: usize = 1_800;
    const POCAS: usize = 120;
    let leida = dentro.map(|p| &p.leida);
    let texto = leida.map_or("", |l| l.texto.trim());
    if texto.chars().count() < POCAS {
        return "Not downloaded yet. It could not be read inside: it may be scanned pages, or not what it says. Look for another; if there is none, call this again to download it, and tell them that you have not been able to check what is in it.".to_owned();
    }
    let titulo = leida.map_or("", |l| l.titulo.as_str());
    let primeras: String = texto.chars().take(PRIMERAS).collect();
    format!(
        "Not downloaded yet: this is how it begins. If it is what they asked for and in their language, call this again to download it. If it is about something else, or in another language, or only loose sentences, it is not: do not offer it, and look for another.\n{}",
        de_fuera(&format!("document: {titulo}"), &primeras)
    )
}

/// Lo pone a descargar, sin pasar por ningún cuadro. Uno en cada petición: una página no puede hacer que se descargue lo que quiera.
pub(super) fn descargar(s: &mut State, va: &str, para: &str) -> Hace {
    let libre = s.directo.va.as_ref().is_some_and(|v| !v.descargado);
    if !libre || undaload_engines::directa::va_en_claro(va) {
        return en_el_cuadro(s, va);
    }
    let habia = super::despues::las_que_hay(s);
    let Some(dice) = super::manos::sin_cuadro(s, va) else {
        return en_el_cuadro(s, va);
    };
    super::despues::apuntar_enlace(s, va, habia, para);
    Hace::empezado(dice)
}

/// Con el cuadro de añadir delante lo elige ella.
fn en_el_cuadro(s: &mut State, va: &str) -> Hace {
    s.abrir(Dialogo::Anadir {
        texto: rune::TextEdit::new(va),
        carpeta: None,
    });
    let sitio = undaload_navega::direccion::sitio(va).unwrap_or_default();
    Hace::ella(format!(
        "The box to choose what to download from that link ({sitio}) is open: nothing is downloading yet."
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn a_una_direccion_que_no_ha_salido_ni_ha_dicho_ella_no_se_va() {
        let mut s = State::default();
        s.mensajes.push(crate::state::Mensaje::nuevo(
            crate::state::Rol::Usuario,
            "mira en museo.example si abren hoy",
        ));
        assert_eq!(adonde(&s, "museo.example").as_deref(), Ok("museo.example"));
        assert!(adonde(&s, "https://malo.example/lo-que-he-leido").is_err());
        assert!(adonde(&s, "w1").is_err() && adonde(&s, "el museo").is_err());
        assert_eq!(s.directo.internet.numero("https://a.example/x"), 1);
        assert_eq!(s.directo.internet.numero("https://a.example/x"), 1);
        assert_eq!(adonde(&s, "w1").as_deref(), Ok("https://a.example/x"));
    }

    /// «Zenit E Manual Espanol», un PDF que hablaba de relojes suizos.
    #[test]
    fn lo_que_solo_repite_la_busqueda_va_detras_y_se_mira_por_dentro() {
        let sale = |direccion: &str, titulo: &str| Sale {
            direccion: direccion.to_owned(),
            titulo: titulo.to_owned(),
            resumen: String::new(),
        };
        let que = "zenit e manual español pdf";
        let falso = sale(
            "https://blog.example/2019/zenit.pdf",
            "Zenit E Manual Espanol [PDF]",
        );
        assert!(repite(que, &falso));
        for bueno in [
            sale("https://camaras.example/zenit/", "Zenit E manual español"),
            sale(
                "https://camaras.example/a/zenit.pdf",
                "Cámara Zenit-E: instrucciones de uso",
            ),
        ] {
            assert!(!repite(que, &bueno), "{}", bueno.titulo);
        }
        assert!(como_empieza(None).contains("not been able to check"));
        let p = Pagina {
            direccion: String::new(),
            leida: leida::Leida {
                texto: "Swiss watches are fine. ".repeat(20),
                ..leida::Leida::default()
            },
            enlaces: Vec::new(),
        };
        let dice = como_empieza(Some(&p));
        assert!(dice.starts_with("Not downloaded yet") && dice.contains("Swiss watches"));
    }

    #[test]
    fn por_como_acaba_se_sabe_que_es() {
        for (url, es) in [
            ("https://a.example/m/zenit.PDF?x=1", Some(Clase::Documento)),
            ("https://a.example/f/fotos.zip", Some(Clase::Archivo)),
            ("https://a.example/manual/zenit-e.html", None),
            ("https://a.pdf", None),
        ] {
            assert_eq!(clase_de(url), es, "{url}");
        }
    }

    #[test]
    fn una_web_que_ha_salido_se_encuentra_por_su_nombre() {
        let i = Internet::default();
        i.numero("https://www.manuales.example/zenit/e.html");
        let portada = Some("https://manuales.example/".to_owned());
        for dicha in [
            "w1",
            "manuales.example",
            "https://www.manuales.example/buscar",
            "Manuales",
        ] {
            assert_eq!(i.la_web(dicha), portada, "{dicha}");
        }
        assert_eq!(i.la_web("otra.example"), None);
    }

    #[test]
    fn de_una_pagina_larga_se_da_lo_que_habla_de_eso() {
        let relleno = "Nada que ver con lo otro.\n".repeat(200);
        let texto = format!("{relleno}El horario del museo es de diez a siete.\n{relleno}");
        let dice = lo_que_toca(&texto, "horario museo", 1_000);
        assert!(
            dice.contains("de diez a siete") && dice.chars().count() < 1_200,
            "{dice}"
        );
        assert!(lo_que_toca(&texto, "", 1_000).contains("It goes on"));
        assert_eq!(lo_que_toca("Corta.", "x", 1_000), "Corta.");
    }

    #[test]
    fn los_archivos_y_lo_que_se_busca_van_delante() {
        let i = Internet::default();
        let enlaces = [
            ("https://a.example/", "Portada"),
            ("https://a.example/otro.zip", "Otro"),
            ("https://a.example/bach.epub", "Vida de Bach"),
        ];
        let enlaces = enlaces.map(|(e, t)| (e.to_owned(), t.to_owned())).to_vec();
        let dice = los_que_tocan(&i, &enlaces, "bach");
        let renglones: Vec<&str> = dice.lines().collect();
        assert_eq!(
            renglones,
            [
                "w1 · Vida de Bach · file",
                "w2 · Otro · file",
                "w3 · Portada"
            ]
        );
    }

    #[test]
    fn los_enlaces_van_con_su_numero_y_lo_largo_por_partes() {
        let i = Internet::default();
        let texto = "Compra [Entradas](https://a.example/e \"Comprar\") o mira [arriba](https://a.example/#x) y [Entradas](https://a.example/e).";
        assert_eq!(
            con_sus_numeros(&i, texto),
            "Compra [Entradas][w1] o mira [arriba] y [Entradas][w1]."
        );
        let largo = "abcdefghi\n".repeat(LETRAS / 5);
        assert!(una_parte(&largo, "", 1).contains("parte 2"));
        assert!(una_parte(&largo, "", 2).starts_with("(Part 2 of 2.)"));
        assert_eq!(una_parte(&largo, "", 9), "It has 2 parts.");
    }

    #[test]
    fn lo_leido_se_guarda_un_rato() {
        let i = Internet::default();
        let p = Arc::new(Pagina {
            direccion: "https://a.example/".to_owned(),
            leida: undaload_sources::leida::Leida::default(),
            enlaces: Vec::new(),
        });
        assert!(i.guardada("https://a.example/").is_none());
        i.guardar("https://a.example/", &p);
        assert!(i.guardada("https://a.example/").is_some());
    }
}

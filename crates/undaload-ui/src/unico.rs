//! Un solo camino: el modelo entiende lo que se le dice y pide lo que haga falta; la app lo hace, lo comprueba y lo cuenta. Lo que la
//! app ya sabe con certeza —parar, seguir, borrar, deshacer, dónde está— se contesta antes de llegar aquí, en [`crate::turno`].
//!
//! Cada vuelta es corta: el modelo pide unas búsquedas, salen sus tarjetas según llegan, y con las filas delante contesta o descarga.
//! Lo que se descarga y lo que se lee lo decide el contrato, y no él.

use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use undaload_brain::agente::cerebro::{Cerebro as _, Con, Contesta, Dicho, Llamada};
use undaload_brain::agente::orden::{Asa, De};
use undaload_brain::agente::undine::{self, Vista};
use undaload_brain::assistant::{Category as Clase, con_ese_titulo};
use undaload_brain::client::ChatError;
use undaload_brain::consejo::Idea;
use undaload_brain::descargar as dice;
use undaload_brain::piezas_de_frase::no_encarga_nada;
use undaload_sources::category::Category;
use undaload_sources::fichas::detalle;
use undaload_sources::idioma::Idioma;
use undaload_sources::publicacion::nombre_llano;

use crate::dictamen::{Dictamen, Que};
use crate::runtime::{self, Evento};
use crate::state::{Mensaje, Resultado, Rol, State};
use crate::{agente, consejo, encontrar, formato, hallado, salida, seguidas};

/// Vueltas de una misma petición. Con más, se ha perdido.
const VUELTAS: usize = 6;
/// Lo que se espera a una búsqueda antes de contarle al modelo lo que haya llegado. Las tarjetas siguen saliendo.
const ESPERA: Duration = Duration::from_secs(4);
/// Si es para descargarla, se espera más: antes de elegir hay que saber cuál es la buena.
const ESPERA_AL_DESCARGAR: Duration = Duration::from_secs(12);
/// Lo mismo, si ya hay alguna que se llama así y no es la que piensa el modelo.
pub(crate) const ESPERA_A_LA_BUENA: Duration = Duration::from_secs(14);
/// Y si no ha llegado nada, hasta cuándo.
const ESPERA_SIN_NADA: Duration = Duration::from_secs(40);
/// Callado este rato, se dice que tarda.
const CALLADO: Duration = Duration::from_secs(8);
/// Ya ha buscado y enseñado: lo que se le espera a que diga algo más.
const SIN_CONTESTAR: Duration = Duration::from_secs(38);
/// Mientras se le espera, cada cuánto se mira a cuántos atiende.
const CADA_CUANTO_SE_MIRA: Duration = Duration::from_secs(6);
/// Si corta o dice que está lleno, cuándo se repite la primera vez y las demás, y hasta cuándo.
const AL_CORTAR: Duration = Duration::from_secs(2);
const SI_SIGUE_IGUAL: Duration = Duration::from_secs(8);
const INSISTE: Duration = Duration::from_secs(900);
/// Lo que se espera a saber de qué obra se trata.
const ESPERA_AVERIGUAR: Duration = Duration::from_secs(5);
/// Lo que se le dice de lo que propone y ella ya está viendo.
const SE_VEN: &str = "What is already on screen or in their Downloads has not been searched again. If they want others, search for different ones.";
/// Filas de cada obra que lee el modelo.
const FILAS: usize = 8;
/// Lo que se recuerda de lo hablado.
const MEMORIA: usize = 12;

/// La petición que se atiende.
#[derive(Debug)]
struct EnMarcha {
    vez: u64,
    /// El mensaje de la persona.
    pregunta: usize,
    /// Lo que pidió justo antes y se quedó sin empezar: se atiende todo junto.
    de_antes: Vec<usize>,
    hilo: AbortHandle,
    /// Lo que ha salido en toda la conversación, con el nombre con que se pidió: «r3» es la tercera, y lo sigue siendo después.
    filas: Vec<(Resultado, Pedida)>,
    /// Cuántas de esas son de antes de esta petición.
    de_antes_filas: usize,
    /// Los puestos en `filas` de lo que tenía delante al preguntar.
    veia: Vec<usize>,
    /// Lo que se lleva hablado con el modelo, tal cual.
    van: Vec<Dicho>,
    /// La búsqueda que se espera, y a quién se le cuenta.
    espera: Option<Espera>,
    /// Lo ha pedido para descargarlo.
    quiere_descargar: bool,
    /// Lo que se va viendo de Buscar mientras llega el modelo.
    provisional: Option<u64>,
    /// Se le ha devuelto una vez lo que decía de algo que no ha pasado.
    corregida: bool,
    /// Las que se le han devuelto porque parecían otra obra.
    dudadas: Vec<String>,
    /// Las veces que ha querido descargar algo que no cuadra.
    negadas: usize,
    /// Cómo se llama lo que no se ha descargado, y por qué.
    no_van: Vec<(String, Que)>,
    /// Ya se le ha dado la lista de lo que hay de ese tema.
    con_el_tema: bool,
    /// Entre lo que acaba de proponer había algo que ella ya tiene delante.
    ya_se_ven: bool,
    /// Los puestos en `filas` de las que ya se ha mirado por dentro en qué idioma están.
    miradas: Vec<usize>,
    /// Ha puesto algo a descargar.
    descarga: bool,
    /// La app ha hecho algo y lo ha dicho ella misma: descargar, quitar, enseñar lo que hay o preguntar.
    recibo: bool,
    /// Y con eso está contestado: lo que añada el modelo sobra.
    lo_ha_dicho_la_app: bool,
    /// Le ha preguntado si la quiere aunque no conste el idioma: la palabra es suya.
    preguntado: bool,
    /// Lo que ya se le ha contado de cada búsqueda.
    contadas: Vec<(String, String)>,
    /// Las filas que son varias copias de lo mismo, como en la tarjeta.
    grupos: Vec<Grupo>,
    /// Lo que se ha puesto en esta petición, por su obra y su parte: de cada cosa, una copia.
    puestas: Vec<String>,
    /// Cuántas de esas son de la petición anterior.
    de_antes_puestas: usize,
    desde: Instant,
    /// Cuándo ha dicho o se le ha contado algo por última vez.
    ultima: Instant,
    /// Ha pedido buscar algo.
    ha_buscado: bool,
    /// Lo que ya se sabe que va a buscar en esta vuelta, mientras acaba de pedirlo.
    anunciadas: Vec<String>,
}

#[derive(Debug)]
struct Espera {
    busqueda: u64,
    pedida: Pedida,
    desde: Instant,
    responde: oneshot::Sender<String>,
}

impl EnMarcha {
    /// Lo que tenía delante al preguntar.
    fn delante(&self) -> impl Iterator<Item = &(Resultado, Pedida)> {
        self.veia.iter().filter_map(|n| self.filas.get(*n))
    }

    /// Eso, y lo que ha salido desde entonces.
    fn a_la_vista(&self) -> Vec<(Resultado, Pedida)> {
        let mut todas: Vec<_> = self.delante().cloned().collect();
        todas.extend(self.filas.iter().skip(self.de_antes_filas).cloned());
        todas
    }
}

/// La conversación con el modelo, tal como ha sido: lo que ha pedido y lo que se le ha contestado. Con un resumen no sabía cuál era «la
/// siguiente» ni por qué había salido lo que se veía.
#[derive(Debug, Default)]
struct Hilo {
    dichos: Vec<Dicho>,
    filas: Vec<(Resultado, Pedida)>,
    grupos: Vec<Grupo>,
    /// Hasta qué mensaje de la conversación cuenta.
    hasta: usize,
}

/// Lo que se lleva en marcha.
#[derive(Debug, Default)]
pub struct Unico {
    hilo: Hilo,
    en_marcha: Option<EnMarcha>,
    /// Lo que quedó sin empezar porque ha escrito otra cosa: se atiende con ella.
    quedaban: Vec<usize>,
    /// Los que quedaban los ha vuelto a pedir ella: valen aunque después se haya hablado de otra cosa.
    retoma: bool,
    /// La petición que se ha llevado a las otras herramientas, por si solo era buscar o descargar.
    de_mas: Option<usize>,
    ofrecidos: Option<Ofrecidos>,
    /// Y la que ya ha vuelto de ellas: no se va y viene dos veces.
    vuelto: Option<usize>,
    /// Las descargas que ha leído el modelo, cada una en su puesto: «d2» es la misma en toda la conversación.
    pub(crate) suyas: Vec<String>,
    /// De la que se va a buscar, por qué más hay que preguntar.
    amplia: Option<Amplia>,
    vez: u64,
}

/// Lo que hay que preguntar además de su título: cómo se llama el libro en su idioma, y si está entre lo que se publica para el Mac.
#[derive(Clone, Debug)]
pub(crate) struct Amplia {
    pub titulo: String,
    pub es_un_libro: bool,
    pub es_del_mac: bool,
}

use tarjeta::Grupo;

pub(crate) mod campos;
pub(crate) mod suyas;
pub(crate) mod tarjeta;
pub(crate) use campos::{
    Cuantas, cuantas_pide, cumple, dictaminar, puede_llegar_otra, solo_falla_el_idioma, vale,
};

/// Una búsqueda, tal como la pide el modelo.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pedida {
    pub(crate) titulo: String,
    /// Cómo se publicó en el idioma de la persona, si se le ha ocurrido al modelo. A veces lo traduce él y no existe: por eso va aparte.
    pub(crate) traducido: Option<String>,
    pub(crate) tipo: String,
    pub(crate) autor: Option<String>,
    #[serde(alias = "año")]
    pub(crate) ano: Option<u16>,
    pub(crate) temporada: Option<u32>,
    pub(crate) idioma: Option<String>,
    pub(crate) formato: Option<String>,
    pub(crate) calidad: Option<String>,
    /// De qué va, si no ha dado un título: con eso se mira qué hay cuando no existe lo que se le ocurre al modelo.
    pub(crate) tema: Option<String>,
    /// Lo mismo, dicho de varias maneras y en más de un idioma.
    #[serde(skip)]
    pub(crate) temas: Vec<String>,
    /// Lo más que puede durar, si le importa a ella: solo entonces se pregunta a las fichas.
    #[serde(rename = "minutos")]
    pub(crate) como_mucho: Option<u32>,
    /// Lo que dura lo que ha salido con ella, si consta.
    #[serde(skip)]
    pub(crate) minutos: Option<u32>,
    /// Ha salido buscándola, y no es ella: solo se le parece.
    #[serde(skip)]
    pub(crate) parecida: bool,
    /// Lo quiere para oírlo, y no para leerlo.
    #[serde(skip)]
    pub(crate) para_oir: bool,
    /// Ha dicho que en latino.
    #[serde(skip)]
    pub(crate) latino: bool,
    /// El título es el que tiene en el idioma de ella, y no el original: «Duna».
    #[serde(skip)]
    pub(crate) en_su_idioma: bool,
    /// Para qué ordenador lo quiere, si no es para este.
    #[serde(skip)]
    pub(crate) sistema: Option<undaload_sources::programa::Sistema>,
    /// Se enseña lo que hay, sin preguntar cuál de dos es ni quitar las que son de otra manera: de eso habla el modelo.
    #[serde(skip)]
    pub(crate) abierta: bool,
    /// Lo que dice de ella su ficha pública.
    #[serde(skip)]
    pub(crate) ficha: Option<std::sync::Arc<undaload_sources::fichas::detalle::Detalle>>,
    /// Por qué no lleva ficha, para que no se dé por sabido lo que falta.
    #[serde(skip)]
    pub(crate) sin_ficha: Option<&'static str>,
    /// Tiene que constar que es un documental.
    #[serde(skip)]
    pub(crate) documental: bool,
    /// Lo quiere para otro ordenador, y no para este Mac.
    #[serde(skip)]
    pub(crate) otro_ordenador: bool,
    /// Lo que ha pedido ella con sus palabras, y no lo ha pensado el modelo.
    #[serde(skip)]
    pub(crate) firmes: Vec<campos::Campo>,
}

/// Por qué tarda el modelo.
#[derive(Clone, Debug, PartialEq)]
pub enum Esperando {
    /// Ya no se espera nada.
    Nada,
    /// Lleva a la vez estas otras.
    Turno(usize),
    /// Dice que no le cabe nadie más. Se sigue intentando.
    Lleno,
    /// No se le puede hablar. Se sigue intentando.
    Caido,
}

/// Qué quiere descargar.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pide {
    ids: Vec<String>,
    capitulos: Vec<u32>,
}

/// Lo que va pasando.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "pasa una cada vez por el buzón: no se guarda en listas"
)]
pub enum Noticia {
    /// Ya se sabe que va a buscar esta, aunque siga escribiendo.
    Buscara(Pedida),
    /// Quiere buscar esto, todo a la vez, y lo que ha escrito antes de pedirlo: «It.».
    Busca(Vec<Pedida>, String, oneshot::Sender<String>),
    /// No sabe cuál es: pregunta en la Wikipedia por esta descripción.
    Averigua(String, oneshot::Sender<String>),
    /// Quiere descargar estas filas, o solo estos episodios de ellas.
    Baja(Pide, oneshot::Sender<String>),
    /// Lo que se acaba de poner a descargar no era lo que quería: hay que quitarlo.
    Quita(oneshot::Sender<String>),
    /// Lo que dicen de su idioma los archivos de esa fila, que su título callaba. Y quién quería descargar qué.
    Idioma(usize, Option<Idioma>, Pide, oneshot::Sender<String>),
    /// Quiere parar, seguir, borrar o abrir esas descargas.
    ConDescargas(String, Vec<String>, oneshot::Sender<String>),
    /// Pregunta qué hay en Descargas.
    Descargas(oneshot::Sender<String>),
    /// Va a decir esto y ha acabado: qué le falta, si no es lo que ha pasado.
    Dice(String, oneshot::Sender<String>),
    /// Lo hablado con él hasta ahora.
    Van(Vec<Dicho>),
    /// Qué se espera del modelo.
    Espera(Esperando),
    /// Necesita las herramientas de siempre.
    Mas,
    /// Ya está: lo que dice, o por qué no ha podido.
    Fin(Result<String, ChatError>),
}

/// ¿Se va por aquí? El camino de antes se queda para comparar: `UNDALOAD_CAMINO=viejo`. Las pruebas de antes van por el suyo.
#[must_use]
pub fn elegido() -> bool {
    match std::env::var("UNDALOAD_CAMINO").as_deref() {
        Ok("viejo") => false,
        Ok("nuevo" | "directo") => true,
        _ => !cfg!(test),
    }
}

/// Cuánto lleva esperando al modelo.
#[must_use]
pub fn lleva(s: &State) -> Option<Duration> {
    let suya = s.unico.en_marcha.as_ref()?;
    Some(suya.ultima.elapsed())
}

/// ¿Está con algo?
#[must_use]
pub(crate) fn en_marcha(s: &State) -> bool {
    s.unico.en_marcha.is_some()
}

/// Se pone con ese mensaje.
pub(crate) fn empezar(s: &mut State, i: usize) {
    // «No, mejor Marea Alta»: la de antes ya no la quiere.
    if corrige(&s.mensajes[i].texto) {
        detener(s);
    }
    let mut de_antes = sin_empezar(s);
    let retoma = std::mem::take(&mut s.unico.retoma);
    if de_antes.is_empty() {
        de_antes = std::mem::take(&mut s.unico.quedaban);
        // Si entre medias se ha hablado de otra cosa, ya no se espera.
        if !retoma
            && de_antes
                .last()
                .is_none_or(|n| !sin_respuesta_entre(s, *n, i))
        {
            de_antes.clear();
        }
    }
    parar(s);
    seguidas::dejar(s);
    let Some(cerebro) = agente::cerebro(s) else {
        s.pensando = false;
        s.mensajes
            .push(Mensaje::nuevo(Rol::Fallo, t!("Undine no está disponible.")));
        return;
    };
    crate::vista::undine::ceder(s);
    s.preguntado = runtime::preparar_pregunta(s, i).preguntado;
    s.pensando = true;
    s.unico.vez += 1;
    let vez = s.unico.vez;
    let hasta = de_antes.first().copied().unwrap_or(i);
    let (mut dichos, mut filas) = lo_que_va(s, hasta);
    let (veia, nuevas) = lo_que_tiene_delante(s, hasta, &mut filas);
    if !nuevas.is_empty() {
        dichos.push(Dicho::App(format!(
            "On screen now, from what they asked before, oldest first:\n{}",
            nuevas.join("\n")
        )));
    }
    if suyas::habla_de_ellas(&s.mensajes[i].texto)
        && let Some(lista) = suyas::lista(s)
    {
        dichos.push(Dicho::App(format!(
            "In Downloads now. What they say may be about one of these: answer or act on it, without searching for it again.\n{lista}"
        )));
    }
    if s.unico.vuelto == Some(i) {
        dichos.push(Dicho::App(undine::ES_BUSCAR.to_owned()));
    }
    dichos.push(Dicho::Persona(todo_lo_dicho(s, &de_antes, i)));
    let buzon = s.entorno.buzon();
    let cuenta = move |n: Noticia| buzon.enviar(Evento::Unico(vez, Box::new(n)));
    let hilo = s.entorno.lanzar_cortable(async move {
        let fin = seguir(&cerebro, dichos, &cuenta).await;
        if let Some(fin) = fin {
            cuenta(Noticia::Fin(fin));
        }
    });
    let todas = [&de_antes[..], &[i]].concat();
    let quiere_descargar = todas.iter().any(|n| lo_encarga(s, *n));
    let puestas = lo_ya_puesto(s, i, &filas);
    s.unico.en_marcha = Some(EnMarcha {
        de_antes_puestas: puestas.len(),
        vez,
        pregunta: i,
        de_antes,
        hilo,
        van: Vec::new(),
        de_antes_filas: filas.len(),
        veia,
        filas,
        espera: None,
        quiere_descargar,
        provisional: None,
        corregida: false,
        dudadas: Vec::new(),
        negadas: 0,
        no_van: Vec::new(),
        con_el_tema: false,
        ya_se_ven: false,
        miradas: Vec::new(),
        descarga: false,
        recibo: false,
        preguntado: false,
        lo_ha_dicho_la_app: false,
        contadas: Vec::new(),
        grupos: s.unico.hilo.grupos.clone(),
        puestas,
        desde: Instant::now(),
        ultima: Instant::now(),
        ha_buscado: false,
        anunciadas: Vec::new(),
    });
}

/// Deja lo que haya en marcha. Lo que ya se enseña se queda. Dice si había algo.
pub(crate) fn parar(s: &mut State) -> bool {
    let Some(suya) = s.unico.en_marcha.take() else {
        return false;
    };
    suya.hilo.abort();
    s.pensando = false;
    true
}

/// Lo para, y nada de lo que estuviera en camino puede empezar ya: ni lo que iba a pedir el modelo ni lo que se iba a descargar al
/// saberse cuál es. Lo que se busca se sigue enseñando. Dice si había algo.
pub(crate) fn detener(s: &mut State) -> bool {
    if let Some(b) = &mut s.busqueda {
        (b.se_descarga, b.la_queria) = (false, false);
    }
    seguidas::quitar_el_aviso(s);
    seguidas::dejar(s);
    parar(s)
}

/// «No, mejor esta», «en vez de esa»: lo que pide ahora va en lugar de lo de antes.
fn corrige(dicho: &str) -> bool {
    let llano = formato::llano(dicho);
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    matches!(
        palabras.first(),
        Some(&("no" | "mejor" | "instead" | "actually"))
    ) || palabras
        .windows(2)
        .any(|p| p == ["en", "vez"] || p == ["en", "lugar"])
        || palabras.contains(&"instead")
        || ["算了", "不要", "换成", "还是"]
            .iter()
            .any(|p| dicho.contains(p))
}

/// Lo deja porque ha escrito otra cosa. Lo que aún no había empezado se atiende con ella.
pub(crate) fn ceder(s: &mut State) {
    let quedaban = sin_empezar(s);
    if parar(s) {
        seguidas::quitar_el_aviso(s);
        s.unico.quedaban = quedaban;
    }
}

/// Lo que había pedido y sigue sin hacer, porque el modelo se estaba cargando, pensando o esperando turno: decir otra cosa no lo borra. Lo que
/// ya se ha buscado está hecho, salvo que quisiera descargarlo y aún no se haya puesto.
fn sin_empezar(s: &State) -> Vec<usize> {
    let suya = s.unico.en_marcha.as_ref();
    let falta = |e: &&EnMarcha| {
        let nada = !e.ha_buscado && e.anunciadas.is_empty();
        let la_elige_la_app = s.busqueda.as_ref().is_some_and(|b| b.se_descarga);
        nada || e.quiere_descargar && !e.descarga && !la_elige_la_app
    };
    suya.filter(falta)
        .map(|e| [&e.de_antes[..], &[e.pregunta]].concat())
        .unwrap_or_default()
}

/// ¿Entre esos dos mensajes no se ha contestado nada? Que no pudiera, o que tarda, no es contestar.
fn sin_respuesta_entre(s: &State, desde: usize, hasta: usize) -> bool {
    let entre = s.mensajes.get(desde + 1..hasta).unwrap_or_default();
    entre.iter().all(|m| m.rol != Rol::Asistente || m.tarda)
}

/// Ese se va a volver a pedir: con él van los que pidió antes y también se quedaron sin contestar.
pub(crate) fn retomar(s: &mut State, i: usize) {
    let mut suyas: Vec<usize> = (0..i)
        .rev()
        .take_while(|n| s.mensajes[*n].rol != Rol::Asistente || s.mensajes[*n].tarda)
        .filter(|n| s.mensajes[*n].rol == Rol::Usuario)
        .collect();
    suyas.reverse();
    (s.unico.quedaban, s.unico.retoma) = (suyas, true);
}

/// Ya se ha vuelto a pedir: si lo ha resuelto la app sola, no queda apuntado para lo siguiente que escriba.
pub(crate) fn retomado(s: &mut State) {
    if std::mem::take(&mut s.unico.retoma) {
        s.unico.quedaban.clear();
    }
}

fn todo_lo_dicho(s: &State, de_antes: &[usize], i: usize) -> String {
    let suyos = de_antes.iter().chain([&i]);
    let suyos: Vec<&str> = suyos
        .filter_map(|n| Some(s.mensajes.get(*n)?.texto.as_str()))
        .collect();
    suyos.join("\n")
}

/// Con qué palabras lo ha pedido: si hay varias peticiones juntas, la que lo nombra.
fn con_que_lo_pidio(s: &State, p: &Pedida) -> String {
    let Some(suya) = &s.unico.en_marcha else {
        return encontrar::lo_ultimo_dicho(s);
    };
    let texto = |n: &usize| s.mensajes.get(*n).map(|m| m.texto.as_str());
    let nombra = |t: &&str| se_parecen(t, &p.titulo);
    let de_antes = suya.de_antes.iter().filter_map(texto).find(nombra);
    let ultimo = texto(&suya.pregunta).unwrap_or_default();
    de_antes
        .filter(|_| !nombra(&ultimo))
        .unwrap_or(ultimo)
        .to_owned()
}

/// Para medir sin ella: `UNDALOAD_SIN=es_otra_obra,contradice`. Se quita con la tabla.
fn fuera(cual: &str) -> bool {
    cfg!(test) && std::env::var("UNDALOAD_SIN").is_ok_and(|sin| sin.split(',').any(|x| x == cual))
}

/// ACTUA: para medir cuáles hacen falta. Se quita con la tabla.
fn actua(cual: &str, que: &str) {
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
        eprintln!("ACTUA {cual}: {que}");
    }
}

/// ¿Comparten alguna palabra que diga algo?
fn se_parecen(un: &str, otro: &str) -> bool {
    let palabras = undaload_sources::rank::palabras_clave;
    let (suyas, de_uno) = (palabras(otro), palabras(un));
    // «It», «Up»: de un título así no queda ninguna palabra que diga algo, y es el título.
    if suyas.is_empty() || de_uno.is_empty() {
        let (a, b) = (nombre_llano(un), nombre_llano(otro));
        let (corto, largo) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        return !corto.is_empty() && largo.windows(corto.len()).any(|v| v == corto);
    }
    de_uno.iter().any(|x| suyas.contains(x))
}

/// Las vueltas. Nada si se ha pasado a las herramientas de siempre.
async fn seguir(
    cerebro: &agente::Mente,
    mut dichos: Vec<Dicho>,
    cuenta: &(impl Fn(Noticia) + Send + Sync),
) -> Option<Result<String, ChatError>> {
    // Cada llamada, con su número en toda la conversación.
    let ya = dichos.iter().map(|d| match d {
        Dicho::Asistente { llamadas, .. } => llamadas.len(),
        _ => 0,
    });
    let (de_antes, mut avisado) = (ya.sum::<usize>(), false);
    let mut llamadas = de_antes;
    cuenta(Noticia::Van(dichos.clone()));
    for _ in 0..VUELTAS {
        let pide = |l: &Llamada| {
            let pedida = serde_json::from_str::<Pedida>(&l.argumentos).ok();
            if let Some(p) = pedida.filter(|p| l.nombre == "buscar" && !p.titulo.trim().is_empty())
            {
                cuenta(Noticia::Buscara(p));
            }
        };
        if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
            let largo: usize = dichos.iter().map(Dicho::largo).sum();
            eprintln!("MANDA {} mensajes, {largo} bytes", dichos.len());
        }
        let contesta = match con_paciencia(cerebro, &dichos, &pide, cuenta).await {
            Ok(c) => c,
            Err(e) => return Some(Err(e)),
        };
        if contesta.llamadas.is_empty() {
            let en_blanco =
                contesta.texto.trim().is_empty() && (contesta.a_medias || llamadas == de_antes);
            if en_blanco && !avisado {
                avisado = true;
                dichos.push(Dicho::App(undine::YA.to_owned()));
                continue;
            }
            let falta = pregunta(cuenta, |r| Noticia::Dice(contesta.texto.clone(), r)).await;
            if falta.is_empty() {
                return Some(Ok(contesta.texto));
            }
            dichos.push(Dicho::Asistente {
                texto: contesta.texto,
                llamadas: Vec::new(),
            });
            dichos.push(Dicho::App(falta));
            continue;
        }
        let mut suyas = contesta.llamadas;
        for l in &mut suyas {
            llamadas += 1;
            l.id = format!("c{llamadas}");
        }
        let escrito = contesta.texto.clone();
        dichos.push(Dicho::Asistente {
            texto: contesta.texto,
            llamadas: suyas.clone(),
        });
        if suyas.iter().any(|l| l.nombre == "mas_herramientas") {
            cuenta(Noticia::Mas);
            return None;
        }
        // Las búsquedas de una misma respuesta van juntas: salen todas a la vez.
        let (buscan, demas): (Vec<Llamada>, Vec<Llamada>) =
            suyas.into_iter().partition(|l| l.nombre == "buscar");
        if let Some((primera, otras)) = buscan.split_first() {
            let pedidas = buscan
                .iter()
                .filter_map(|l| serde_json::from_str::<Pedida>(&l.argumentos).ok());
            let pedidas: Vec<Pedida> = pedidas
                .filter(|p| !p.titulo.trim().is_empty() || solo_dice_el_tema(p))
                .collect();
            let sale = pregunta(cuenta, |r| Noticia::Busca(pedidas, escrito, r)).await;
            dichos.push(vuelta(primera, sale));
            dichos.extend(
                otras
                    .iter()
                    .map(|l| vuelta(l, "Answered with the first one.".to_owned())),
            );
        }
        for l in demas {
            let sale = match l.nombre.as_str() {
                "bajar" => match serde_json::from_str::<Pide>(&l.argumentos) {
                    Ok(pide) => pregunta(cuenta, |r| Noticia::Baja(pide, r)).await,
                    Err(_) => "Say the ids of the rows: r1, r2…".to_owned(),
                },
                "averiguar" => {
                    #[derive(Deserialize)]
                    struct Que {
                        que: String,
                    }
                    match serde_json::from_str::<Que>(&l.argumentos) {
                        Ok(Que { que }) => pregunta(cuenta, |r| Noticia::Averigua(que, r)).await,
                        Err(_) => undine::averiguado(&[]),
                    }
                }
                "con_descargas" => {
                    #[derive(Deserialize)]
                    struct Con {
                        accion: String,
                        ids: Vec<String>,
                    }
                    match serde_json::from_str::<Con>(&l.argumentos) {
                        Ok(Con { accion, ids }) => {
                            pregunta(cuenta, |r| Noticia::ConDescargas(accion, ids, r)).await
                        }
                        Err(_) => "Say accion and the ids: d1, d2…".to_owned(),
                    }
                }
                "mis_descargas" => pregunta(cuenta, Noticia::Descargas).await,
                "quitar" => pregunta(cuenta, Noticia::Quita).await,
                _ => "There is no such tool.".to_owned(),
            };
            dichos.push(vuelta(&l, sale));
        }
        cuenta(Noticia::Van(dichos.clone()));
    }
    Some(Ok(String::new()))
}

/// Lo que se le dice antes de nada.
#[cfg(not(test))]
fn ordenes(_: &[Dicho]) -> std::borrow::Cow<'static, str> {
    undine::SISTEMA.into()
}

/// Al medir, con una marca distinta en cada pasada y cada conversación: si no, el servidor repite la respuesta que ya tenía guardada y dos
/// pasadas no son dos medidas.
#[cfg(test)]
fn ordenes(dichos: &[Dicho]) -> std::borrow::Cow<'static, str> {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let Ok(pasada) = std::env::var("UNDALOAD_PASADA") else {
        return undine::SISTEMA.into();
    };
    let mut marca = DefaultHasher::new();
    pasada.hash(&mut marca);
    if let Some(Dicho::Persona(t)) = dichos.iter().find(|d| matches!(d, Dicho::Persona(_))) {
        t.lines().next().hash(&mut marca);
    }
    format!(
        "Session {}.\n\n{}",
        marca.finish() % 100_000,
        undine::SISTEMA
    )
    .into()
}

/// Pregunta al modelo. Que tarde no es que se haya caído: mientras no corte, se le espera. Si corta o dice que está lleno se repite, y si
/// sigue así se dice y se insiste: al volver sigue con lo que le quedaba.
async fn con_paciencia(
    cerebro: &agente::Mente,
    dichos: &[Dicho],
    pide: &(dyn Fn(&Llamada) + Send + Sync),
    cuenta: &(impl Fn(Noticia) + Send + Sync),
) -> Result<Contesta, ChatError> {
    let empieza = Instant::now();
    let ordenes = ordenes(dichos);
    let mut veces = 0;
    loop {
        let error = {
            let pensada = cerebro.contestar_pidiendo(&ordenes, dichos, Con::Undine, pide);
            tokio::pin!(pensada);
            loop {
                tokio::select! {
                    contesta = &mut pensada => match contesta {
                        Ok(c) => {
                            if veces > 0 {
                                cuenta(Noticia::Espera(Esperando::Nada));
                            }
                            return Ok(c);
                        }
                        Err(e) => break e,
                    },
                    // Mientras se espera, cuántos hay delante, si el servidor lo dice.
                    () = tokio::time::sleep(CADA_CUANTO_SE_MIRA) => {
                        if empieza.elapsed() > CALLADO
                            && let Some(n) = cerebro.cuantas_atiende().await.filter(|n| *n > 1)
                        {
                            cuenta(Noticia::Espera(Esperando::Turno(n - 1)));
                        }
                    }
                }
            }
        };
        veces += 1;
        if !error.puede_pasarse() || empieza.elapsed() > INSISTE {
            return Err(error);
        }
        // Un corte suelto no se cuenta: se repite. Al segundo ya se dice.
        if veces > 1 {
            cuenta(Noticia::Espera(if error.esta_lleno() {
                Esperando::Lleno
            } else {
                Esperando::Caido
            }));
        }
        tokio::time::sleep(if veces == 1 {
            AL_CORTAR
        } else {
            SI_SIGUE_IGUAL
        })
        .await;
    }
}

fn vuelta(l: &Llamada, texto: String) -> Dicho {
    Dicho::Vuelta {
        id: l.id.clone(),
        texto,
    }
}

async fn pregunta(
    cuenta: &(impl Fn(Noticia) + Send + Sync),
    que: impl FnOnce(oneshot::Sender<String>) -> Noticia,
) -> String {
    let (responde, oye) = oneshot::channel();
    cuenta(que(responde));
    oye.await.unwrap_or_else(|_| "Stopped.".to_owned())
}

/// Lo último que se ha dicho, sin nada que haya escrito otro: de lo que enseña la app se cuenta qué buscaba y no cómo se titula.
fn lo_hablado(s: &State, desde: usize, i: usize) -> Vec<Dicho> {
    let desde = i.saturating_sub(MEMORIA).max(desde);
    // De lo hablado antes basta con el principio: lo largo se lee entero cada vez, y con cola se nota el doble.
    const DE_ANTES: usize = 600;
    let corto = |t: &str| t.chars().take(DE_ANTES).collect::<String>();
    let suyos = s.mensajes[desde..i].iter();
    suyos
        .filter(|m| !m.tarda)
        .filter_map(|m| match m.rol {
            Rol::Usuario => Some(Dicho::Persona(corto(&m.texto))),
            Rol::Asistente => Some(Dicho::Asistente {
                texto: corto(&lo_que_se_recuerda(s, m)),
                llamadas: Vec::new(),
            }),
            _ => None,
        })
        .collect()
}

/// La conversación hasta ese mensaje: la que consta, y lo que se ha hablado después sin él. Si no consta, contada.
fn lo_que_va(s: &State, hasta: usize) -> (Vec<Dicho>, Vec<(Resultado, Pedida)>) {
    let hilo = &s.unico.hilo;
    if hilo.dichos.is_empty() || hilo.hasta > hasta {
        return (lo_hablado(s, 0, hasta), Vec::new());
    }
    let mut dichos = hilo.dichos.clone();
    dichos.extend(lo_hablado(s, hilo.hasta, hasta));
    (las_ultimas(dichos), hilo.filas.clone())
}

/// Las últimas peticiones, enteras: a medias no se entiende qué contestó cada herramienta.
fn las_ultimas(dichos: Vec<Dicho>) -> Vec<Dicho> {
    const PETICIONES: usize = 8;
    const LETRAS: usize = 16_000;
    let empiezan = dichos.iter().enumerate();
    let empiezan: Vec<usize> = empiezan
        .filter(|(_, d)| matches!(d, Dicho::Persona(_)))
        .map(|(n, _)| n)
        .collect();
    let largo = |desde: usize| dichos[desde..].iter().map(Dicho::largo).sum::<usize>();
    let desde = empiezan
        .iter()
        .copied()
        .skip(empiezan.len().saturating_sub(PETICIONES))
        .find(|n| largo(*n) <= LETRAS);
    match desde.or(empiezan.last().copied()) {
        Some(n) => dichos[n..].to_vec(),
        None => dichos,
    }
}

/// Los puestos de lo que tiene delante, y lo que de eso el modelo aún no ha leído: lo que ha enseñado la app sola, o lo de otra sesión.
fn lo_que_tiene_delante(
    s: &State,
    hasta: usize,
    filas: &mut Vec<(Resultado, Pedida)>,
) -> (Vec<usize>, Vec<String>) {
    let (mut veia, mut nuevas) = (Vec::new(), Vec::new());
    for lista in lo_que_se_ve(s, hasta) {
        let mut suyas: Vec<Vista> = Vec::new();
        let titulo = lista[0].1.titulo.clone();
        for (r, p) in lista {
            let clave = r.clave();
            let grupo = s.unico.hilo.grupos.iter().rfind(|g| g.tiene(&clave));
            let es_ella = |x: &Resultado| {
                let suya = x.clave();
                suya == clave || grupo.is_some_and(|g| g.tiene(&suya))
            };
            let n = filas.iter().rposition(|(x, _)| es_ella(x));
            let n = n.unwrap_or_else(|| {
                suyas.push(vista(filas.len() + 1, &p, &r));
                filas.push((r, p));
                filas.len() - 1
            });
            veia.push(n);
        }
        if !suyas.is_empty() {
            nuevas.push(undine::filas(&titulo, &suyas, 0, 0));
        }
    }
    (veia, nuevas)
}

/// Ha acabado: la conversación sigue desde aquí, con lo que ha leído ella y no lo que él escribió.
fn apuntar_el_hilo(s: &mut State, suya: EnMarcha) {
    let hasta = s.mensajes.len();
    if suya.van.is_empty() {
        return;
    }
    let ultimo = s.mensajes.last().filter(|m| m.rol == Rol::Asistente);
    let texto = ultimo.map_or_else(|| "(Done.)".to_owned(), |m| lo_que_se_recuerda(s, m));
    let mut dichos = suya.van;
    dichos.push(Dicho::Asistente {
        texto,
        llamadas: Vec::new(),
    });
    s.unico.hilo = Hilo {
        dichos,
        filas: suya.filas,
        grupos: suya.grupos,
        hasta,
    };
}

/// Es otra conversación.
pub(crate) fn olvidar(s: &mut State) {
    s.unico.hilo = Hilo::default();
    s.unico.quedaban.clear();
    (s.unico.de_mas, s.unico.vuelto) = (None, None);
    s.unico.suyas.clear();
}

/// Se había ido a las otras herramientas y lo que quiere es buscar o descargar: eso se hace aquí, sea un juego o un disco. Dice si ha
/// vuelto; de cada petición, una vez.
pub(crate) fn volver(s: &mut State, tarea: u64) -> bool {
    let Some(i) = s.unico.de_mas else {
        return false;
    };
    // Solo si no ha hecho nada y nadie ha dicho nada después.
    let es_lo_ultimo = i + 2 == s.mensajes.len() && s.mensajes[i + 1].agente == Some(tarea);
    if !es_lo_ultimo || !agente::soltar_sin_hacer(s, tarea) {
        return false;
    }
    s.unico.de_mas = None;
    s.unico.vuelto = Some(i);
    s.mensajes.truncate(i + 1);
    empezar(s, i);
    true
}

/// ¿Venía de buscar? «Para Mac», detrás de un juego que no ha salido, es otra búsqueda.
pub(crate) fn venia_de_buscar(s: &State) -> bool {
    let Some(i) = s.unico.de_mas else {
        return false;
    };
    let suyos = s.mensajes[..i]
        .iter()
        .rev()
        .take_while(|m| m.rol != Rol::Usuario);
    let mut suyos = suyos.into_iter();
    suyos.any(|m| m.consejo.is_some() || m.busqueda.is_some())
}

/// Lo que se va a preguntar de más en la búsqueda que empieza.
pub(crate) fn tomar_lo_de_mas(s: &mut State) -> Option<Amplia> {
    s.unico.amplia.take()
}

/// Ya se sabe cómo se llama ese libro en el idioma en que lo quiere: el que puso el modelo podía ser una traducción suya.
pub(crate) fn se_llama(s: &mut State, busqueda: u64, nombre: &str) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == busqueda) else {
        return;
    };
    let Some(campos) = &mut b.campos else { return };
    let suya = Pedida {
        titulo: nombre.to_owned(),
        en_su_idioma: true,
        ..(**campos).clone()
    };
    *campos = std::sync::Arc::new(suya.clone());
    nombre.clone_into(&mut b.dicho);
    if !b.nombres.iter().any(|n| n == nombre) {
        b.nombres.push(nombre.to_owned());
    }
    let espera = s.unico.en_marcha.as_mut().and_then(|e| e.espera.as_mut());
    if let Some(e) = espera.filter(|e| e.busqueda == busqueda) {
        e.pedida = suya;
    }
}

/// ¿Es todo eso lo que se pidió en la búsqueda que enseña ese mensaje, y lo dice? Si algo no consta, se mira antes de descargarlo.
pub(crate) fn son_lo_pedido(s: &State, m: &Mensaje, suyas: &[Resultado]) -> bool {
    let b = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda);
    let campos = b.and_then(|b| b.campos.as_deref());
    campos.is_none_or(|p| suyas.iter().all(|r| cumple(r, p)))
}

/// «Los dos», «both», «las tres»: cuántas dice que quiere. «Los cuatro fantásticos» y «The Four Seasons» son un nombre.
pub(crate) fn cuantas_dice(dicho: &str) -> Option<usize> {
    /// Lo que va detrás cuando es una cuenta: cuáles, de qué son o cómo las quiere.
    const DETRAS: &str = "primeros primeras primero ultimos ultimas otros otras mejores buenos buenas nuevos nuevas grandes pequenos \
        pequenas de del que y e o a al en por para con sin mas ya porfa porfavor gracias juntos juntas pelis peliculas series libros \
        comics discos albumes canciones juegos programas apps copias versiones episodios capitulos partes archivos resultados cosas \
        titulos novelas anteriores siguientes first last other others best new newest biggest smallest of that and or in to for \
        from with more please thanks now together movies films books albums songs games programs copies versions episodes parts \
        files results things titles novels ones";
    let llano = nombre_llano(dicho);
    let n = |p: &str| match p {
        "dos" | "two" => Some(2),
        "tres" | "three" => Some(3),
        "cuatro" | "four" => Some(4),
        "cinco" | "five" => Some(5),
        _ => None,
    };
    let senala = |p: &str| {
        [
            "los", "las", "esos", "esas", "estos", "estas", "the", "those", "these", "all",
        ]
        .contains(&p)
    };
    // «Las dos primeras», «los otros dos».
    let detras = |frase: Vec<String>| {
        frase.iter().enumerate().find_map(|(i, p)| {
            let cuantas = n(p)?;
            let cuenta = |sigue: &String| DETRAS.split_whitespace().any(|d| d == sigue);
            if !frase.get(i + 1).is_none_or(cuenta) {
                return None;
            }
            let antes = frase[i.saturating_sub(2)..i].iter();
            antes.into_iter().any(|a| senala(a)).then_some(cuantas)
        })
    };
    let detras = dicho
        .split([',', '.', ';', ':', '!', '?', '\n'])
        .find_map(|f| detras(nombre_llano(f)));
    let a_la_vez = || {
        let dice = ["ambos", "ambas", "both"]
            .iter()
            .any(|a| llano.iter().any(|p| p == a));
        (dice
            || ["两个", "两部", "两本", "俩", "都要"]
                .iter()
                .any(|a| dicho.contains(a)))
        .then_some(2)
    };
    detras.or_else(a_la_vez)
}

/// Lo último que se le ha enseñado: «la de 720p», «esa, pero en español», «los dos» son de ahí. Cada lista aparte, la más vieja delante.
fn lo_que_se_ve(s: &State, hasta: usize) -> Vec<Vec<(Resultado, Pedida)>> {
    const LISTAS: usize = 3;
    let desde = hasta.saturating_sub(MEMORIA);
    // La tarjeta de lo que se acaba de poner a descargar no es otra lista.
    let de_una_lista =
        |m: &&Mensaje| m.consejo.is_some() || m.busqueda.is_some() || m.consulta.is_some();
    let suyos = s.mensajes[desde..hasta].iter().rev();
    let mut listas: Vec<Vec<(Resultado, Pedida)>> = suyos
        .filter(|m| hallado::tiene_algo(m))
        .filter(de_una_lista)
        .map(|m| filas_de(s, m))
        .filter(|l| !l.is_empty())
        .take(LISTAS)
        .collect();
    listas.reverse();
    listas
}

fn filas_de(s: &State, m: &Mensaje) -> Vec<(Resultado, Pedida)> {
    let con = |titulo: &str| Pedida {
        titulo: titulo.to_owned(),
        ..Pedida::default()
    };
    if let Some(c) = &m.consejo {
        let halladas = c.halladas.iter().take(FILAS);
        return halladas
            .map(|h| (h.resultado.clone(), con(&h.idea.titulo)))
            .collect();
    }
    let de_ahora = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda);
    let titulo = m
        .consulta
        .clone()
        .or_else(|| de_ahora.map(|b| b.texto.clone()));
    let Some(titulo) = titulo else {
        return Vec::new();
    };
    // Solo lo que se ve. Lo demás que llegó de esa búsqueda no lo tiene ella delante, y puede ser cualquier cosa.
    let de_la_obra = match (&m.entera, m.veredicto.is_some() || !m.resultados.is_empty()) {
        (Some(o), false) => o.a_la_vista(&s.enteras.de(o.busqueda)),
        _ => Vec::new(),
    };
    // Con lo que se pidió: «bájala», detrás de «en castellano», sigue siendo en castellano.
    let campos = de_ahora.and_then(|b| b.campos.as_deref()).cloned();
    let pedida = campos.unwrap_or_else(|| con(&titulo));
    let casi = hallado::la_que_mas_se_acerca(m).cloned();
    let demas = m.resultados.iter().cloned().chain(de_la_obra);
    let demas: Vec<Resultado> = demas.collect();
    // En la tarjeta de «It» sale también «It All Came True». Eso ella lo ve y lo puede pulsar; «descárgala» no es eso.
    let es_ella = |r: &Resultado| {
        de_ahora.is_none_or(|b| b.campos.is_none()) || hallado::es_lo_buscado(s, r) == Some(true)
    };
    let alguna = casi.is_some() || demas.iter().any(es_ella);
    let demas = demas.into_iter().filter(|r| !alguna || es_ella(r));
    let suyas = casi.into_iter().chain(demas).take(FILAS);
    suyas
        .map(|r| {
            let parecida = !alguna;
            (
                r,
                Pedida {
                    parecida,
                    ..pedida.clone()
                },
            )
        })
        .collect()
}

fn lo_que_se_recuerda(s: &State, m: &Mensaje) -> String {
    let de_ahora = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda);
    let consulta = m
        .consulta
        .clone()
        .or_else(|| de_ahora.map(|b| b.texto.clone()));
    let descarga = matches!(m.para_bajar, Some(hallado::ParaBajar::Bajadas(_)));
    if let Some(c) = &m.consejo {
        let suyos: Vec<&str> = c.halladas.iter().map(|h| h.idea.titulo.as_str()).collect();
        return format!("(You showed them: {}.)", suyos.join(", "));
    }
    match consulta {
        Some(q) if descarga => format!("(You searched for {q}: it is downloading.)"),
        Some(q) if m.parecidas => format!("(You searched for {q}: not found.)"),
        Some(q) => format!("(You searched for {q} and showed them the results.)"),
        None if descarga => "Downloading.".to_owned(),
        None if m.eco == hallado::eco() => "(Done.)".to_owned(),
        None => m.texto.clone(),
    }
}

/// Atiende a lo que pide.
pub(crate) fn recibir(s: &mut State, vez: u64, noticia: Noticia) {
    let Some(suya) = s.unico.en_marcha.as_mut().filter(|e| e.vez == vez) else {
        return;
    };
    // Que siga esperando no es que haya dicho algo: el tiempo que se ve no vuelve a cero.
    if !matches!(noticia, Noticia::Espera(_) | Noticia::Van(_)) {
        suya.ultima = Instant::now();
    }
    let pregunta = suya.pregunta;
    match noticia {
        Noticia::Buscara(p) => anuncia(s, &p),
        Noticia::Busca(pedidas, dice, responde) => busca(s, pedidas, &dice, responde),
        Noticia::Averigua(que, responde) => averigua(s, que, responde),
        Noticia::Baja(pide, responde) => baja_o_mira(s, pide, responde),
        Noticia::Idioma(n, suyo, pide, responde) => {
            if let Some((r, _)) = suya.filas.get_mut(n)
                && let Some(suyo) = suyo
            {
                r.hit.idioma = suyo;
            }
            suya.miradas.push(n);
            baja_o_mira(s, pide, responde);
        }
        Noticia::Quita(responde) => {
            let _ = responde.send(quita(s, pregunta));
        }
        Noticia::ConDescargas(accion, ids, responde) => {
            let dice = suyas::hacer(s, pregunta, &accion, &ids);
            s.pensando = true;
            if dice.starts_with("Done")
                && let Some(suya) = &mut s.unico.en_marcha
            {
                (suya.recibo, suya.lo_ha_dicho_la_app) = (true, true);
            }
            let _ = responde.send(dice);
        }
        Noticia::Descargas(responde) => {
            let _ = responde.send(descargas(s));
        }
        Noticia::Van(van) => suya.van = van,
        Noticia::Dice(texto, responde) => {
            let _ = responde.send(lo_que_dice_y_no_ha_pasado(s, &texto));
        }
        Noticia::Espera(que) => esperando(s, &que),
        Noticia::Mas => {
            s.unico.en_marcha = None;
            s.unico.de_mas = (s.unico.vuelto != Some(pregunta)).then_some(pregunta);
            agente::empezar_con(s, pregunta);
        }
        Noticia::Fin(fin) => acaba(s, pregunta, fin),
    }
}

/// «Busca Metrópolis» se entiende sin modelo: mientras llega se ve lo que sale en Buscar, dicho como tal. No elige ni descarga nada, y en
/// cuanto el modelo pide lo suyo deja su sitio.
fn mientras_llega(s: &mut State, pregunta: usize) -> bool {
    let Some(suya) = &s.unico.en_marcha else {
        return false;
    };
    if suya.provisional.is_some() || !suya.de_antes.is_empty() || !suya.veia.is_empty() {
        return false;
    }
    let dicho = s.mensajes[pregunta].texto.clone();
    let nombra = dice::lo_que_nombra(&dicho);
    let [(plan, _)] = &nombra.cosas[..] else {
        return false;
    };
    let claro = nombra.todas
        && dice::pide_algo_con_nombre(&dicho)
        && !dice::como_se_llaman(&dicho).is_empty();
    if !claro {
        return false;
    }
    seguidas::quitar_el_aviso(s);
    runtime::buscar_lo_pedido(s, plan.clone());
    s.pensando = true;
    let id = s.busqueda.as_mut().map(|b| {
        (b.se_descarga, b.la_queria) = (false, false);
        b.no_consta_que_sea = true;
        b.id
    });
    if let Some(m) = s.mensajes.last_mut() {
        t!("Mientras llega mi modelo, esto es lo que va saliendo en Buscar.")
            .clone_into(&mut m.texto);
        m.tarda = true;
    }
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.provisional = id;
    }
    true
}

/// El modelo ya ha pedido lo suyo: lo provisional deja su sitio, si no se ha tocado.
fn quitar_lo_provisional(s: &mut State) {
    let Some(id) = s
        .unico
        .en_marcha
        .as_mut()
        .and_then(|e| e.provisional.take())
    else {
        return;
    };
    let suyo = |m: &Mensaje| m.busqueda == Some(id) && m.para_bajar.is_none();
    if s.mensajes.last().is_some_and(suyo) {
        let hasta = s.mensajes.len() - 1;
        s.mensajes.truncate(hasta);
    }
}

/// Dice qué se espera, en el aviso de que tarda. Con lo que se ha pedido se sigue.
fn esperando(s: &mut State, que: &Esperando) {
    let dicho = match que {
        Esperando::Nada => {
            seguidas::quitar_el_aviso(s);
            return;
        }
        Esperando::Turno(1) => t!(
            "Mi modelo está ahora con otra petición. Espero mi turno, y nada de lo que me pidas se pierde."
        )
        .to_owned(),
        Esperando::Turno(n) => tf!(
            "Mi modelo está ahora con otras {n} peticiones. Espero mi turno, y nada de lo que me pidas se pierde."
        ),
        Esperando::Lleno => t!(
            "Mi modelo está lleno ahora mismo. Lo sigo intentando, y en cuanto pueda hago lo que me has pedido. Mientras, puedes buscar tú en Buscar."
        )
        .to_owned(),
        Esperando::Caido => t!(
            "Ahora no puedo hablar con mi modelo. Lo sigo intentando, y en cuanto vuelva hago lo que me has pedido. Mientras, puedes buscar tú en Buscar."
        )
        .to_owned(),
    };
    seguidas::poner_el_aviso(s, dicho);
}

/// Se lee qué va a buscar en cuanto se sabe, sin esperar a que acabe de escribir.
fn anuncia(s: &mut State, p: &Pedida) {
    let titulo = sin_temporada(&p.titulo).map_or_else(|| p.titulo.trim().to_owned(), |(t, _)| t);
    let Some(suya) = &mut s.unico.en_marcha else {
        return;
    };
    if suya.anunciadas.contains(&titulo) {
        return;
    }
    let primera = suya.anunciadas.is_empty();
    suya.anunciadas.push(titulo);
    let nombres: Vec<String> = suya.anunciadas.iter().map(|t| tf!("«{t}»")).collect();
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let texto = tf!("Busco {}.", formato::enumerar(&nombres));
    if primera {
        seguidas::quitar_el_aviso(s);
        quitar_lo_provisional(s);
        quitar_lo_vacio(s);
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
    } else if let Some(m) = s.mensajes.last_mut() {
        m.texto = texto;
    }
}

/// «En flac no, en mp3»: lo que dice que no quiere no es lo que pide.
fn sin_lo_que_no_quiere(dicho: &str) -> String {
    let trozos = dicho.split([',', ';']);
    let quedan: Vec<&str> = trozos
        .filter(|t| {
            let llano = formato::llano(t);
            let llano = llano.trim();
            !llano.ends_with(" no") && !llano.starts_with("no en ") && !llano.starts_with("not in ")
        })
        .collect();
    if quedan.is_empty() {
        dicho.to_owned()
    } else {
        quedan.join(",")
    }
}

/// ¿Es claramente otra obra que la que ha nombrado ella? El título lo pone el modelo, y con lo que escribe la persona no se busca ni se
/// elige nada: esto solo sirve para preguntarle a él si está seguro. Que no coincidan las palabras no basta: «La Niebla» es The Mist, y
/// hay motes, erratas y títulos en chino. Tiene que constar que la que ha nombrado es otra, porque está entre las que han salido o
/// porque se sabe cómo se llama esta en todas partes y no es así. En la duda, vale lo que dice el modelo.
fn es_otra_obra(s: &State, r: &Resultado, p: &Pedida) -> bool {
    if fuera("es_otra_obra") {
        return false;
    }
    let Some(suya) = &s.unico.en_marcha else {
        return false;
    };
    let dicho = con_que_lo_pidio(s, p);
    let hay_delante = !suya.veia.is_empty();
    let empieza = dicho.split_whitespace().next().unwrap_or_default();
    // Con algo delante, «vale», «los dos» o «el segundo» hablan de eso: solo es un título si está escrito como tal.
    let como_un_titulo = |n: &String| {
        !hay_delante
            || n.split_whitespace()
                .any(|p| p != empieza && p.starts_with(char::is_uppercase))
    };
    let mut nombradas = dice::como_se_llaman(&dicho);
    nombradas.retain(como_un_titulo);
    if nombradas.is_empty() {
        return false;
    }
    let es_una = |t: &str| nombradas.iter().any(|n| casi_se_parecen(n, t));
    let suyos = [Some(p.titulo.as_str()), p.traducido()];
    if suyos.into_iter().flatten().any(es_una) || es_una(&obra_de(r, p)) {
        return false;
    }
    let b = la_de_ahora(s);
    if b.is_some_and(|b| b.nombres.iter().any(|n| es_una(n))) {
        return false;
    }
    let sale_la_suya = suya.a_la_vista().iter().any(|(otro, q)| {
        otro.clave() != r.clave() && (es_una(&q.titulo) || es_una(&obra_de(otro, q)))
    });
    let se_sabe_como_se_llama = b.is_some_and(|b| b.ficha.is_some() && !b.nombres.is_empty());
    sale_la_suya || se_sabe_como_se_llama
}

/// «No era ese, era Kind of Blue», detrás de «bájame el disco…»: lo que quería descargar es este.
fn corrige_la_pedida(s: &State, p: &Pedida) -> bool {
    if fuera("corrige_la_pedida") {
        return false;
    }
    let Some(suya) = &s.unico.en_marcha else {
        return false;
    };
    let dicho = &s.mensajes[suya.pregunta].texto;
    let mut antes = s.mensajes[..suya.pregunta].iter().rev();
    let lo_nombra = || {
        let suyos = [Some(p.titulo.as_str()), p.traducido()];
        suyos
            .into_iter()
            .flatten()
            .any(|n| lo_dice_entero(n, dicho))
    };
    dice::rechaza_lo_hecho(dicho)
        && !no_encarga_nada(dicho)
        && lo_nombra()
        && antes
            .find(|m| m.rol == Rol::Usuario)
            .is_some_and(|m| pide_tenerla(&m.texto))
}

/// ¿Están en lo que ha escrito todas las palabras del título? «Marea Alta» no es Marea Baja, aunque compartan una.
fn lo_dice_entero(titulo: &str, dicho: &str) -> bool {
    let suyas = undaload_sources::rank::palabras_clave(titulo);
    if suyas.is_empty() {
        return se_parecen(titulo, dicho);
    }
    suyas.iter().all(|p| casi_se_parecen(p, dicho))
}

/// Lo mismo que [`se_parecen`], y con alguna errata: «nosfertu» es Nosferatu.
fn casi_se_parecen(un: &str, otro: &str) -> bool {
    fn letras_que_cambian(a: &[char], b: &[char]) -> usize {
        let mut fila: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut diagonal = std::mem::replace(&mut fila[0], i + 1);
            for (j, y) in b.iter().enumerate() {
                let cambia = diagonal + usize::from(x != y);
                diagonal = fila[j + 1];
                fila[j + 1] = cambia.min(diagonal + 1).min(fila[j] + 1);
            }
        }
        fila[b.len()]
    }
    let palabras = |t: &str| -> Vec<Vec<char>> {
        let suyas = undaload_sources::rank::palabras_clave(t);
        suyas.iter().map(|p| p.chars().collect()).collect()
    };
    let otras = palabras(otro);
    se_parecen(un, otro)
        || palabras(un).iter().any(|a| {
            otras
                .iter()
                .any(|b| a.len() >= 4 && letras_que_cambian(a, b) <= a.len() / 4)
        })
}

/// Cómo se llama lo que es, para el modelo: en un disco o un libro, lo que ha reconocido la app en su nombre, que buscando a un artista
/// salen varios. Sin signos y corto: lo ha escrito otro.
fn obra_de(r: &Resultado, p: &Pedida) -> String {
    const PALABRAS: usize = 8;
    // «gimp.org/GIMP»: lo que publica quien lo hace dice cómo se llama.
    let suyo = r.proyecto.as_ref().map(|x| nombre_llano(&x.nombre));
    let nombre =
        suyo.unwrap_or_else(|| undaload_sources::publicacion::leer(&r.hit.title, false).nombre);
    let de_mas = nombre.len() > PALABRAS || nombre.iter().any(|w| w.chars().count() > 24);
    if nombre.is_empty() || de_mas {
        return p.titulo.clone();
    }
    let firmado = matches!(r.hit.category, Category::Music | Category::Libros);
    // Si no consta que sea lo que pidió, se le dice cómo se llama de verdad: con el nombre puesto por él no puede ver que es otra cosa.
    let es_la_suya = if firmado {
        let es_suyo = |a: &str| consejo::lo_firma(r, a);
        se_parecen(&p.titulo, &nombre.join(" ")) && p.autor.as_deref().is_some_and(es_suyo)
    } else {
        se_llama_asi(r, p)
    };
    if es_la_suya || de_un_programa(r, &nombre, p) {
        p.titulo.clone()
    } else {
        nombre.join(" ")
    }
}

/// «gimp 3 0 4 setup» es GIMP: detrás de su nombre solo va qué versión es y para qué.
fn de_un_programa(r: &Resultado, nombre: &[String], p: &Pedida) -> bool {
    const LO_DEMAS: [&str; 22] = [
        "setup",
        "installer",
        "install",
        "for",
        "mac",
        "macos",
        "osx",
        "windows",
        "win",
        "win32",
        "win64",
        "linux",
        "x64",
        "x86",
        "arm64",
        "intel",
        "universal",
        "portable",
        "dmg",
        "exe",
        "pkg",
        "zip",
    ];
    if !matches!(r.hit.category, Category::Programas | Category::Games) {
        return false;
    }
    let suyo = nombre_llano(&p.titulo);
    let de_version =
        |w: &String| w.chars().any(|c| c.is_ascii_digit()) || LO_DEMAS.contains(&w.as_str());
    !suyo.is_empty()
        && nombre
            .strip_prefix(&suyo[..])
            .is_some_and(|q| q.iter().all(de_version))
}

/// ¿Se llama como él dice, entero? «Heart Of The Beast» no es «It», aunque lleve un «iT» entre las etiquetas.
pub(crate) fn se_llama_asi(r: &Resultado, p: &Pedida) -> bool {
    use undaload_sources::entera::{Nombres, Relacion};
    let suyos = std::iter::once(p.titulo.as_str()).chain(p.traducido());
    let leida = &crate::entera::leido(r).lectura;
    // «It: Welcome to Derry» empieza igual, y se llama de otra manera.
    Nombres::nuevos(suyos).relacion(&leida.nombre, &leida.trozos) == Relacion::Es
}

/// Cómo se recuerda lo que ya se ha contado de una búsqueda.
fn cual_es(p: &Pedida) -> String {
    let temporada = p.temporada.map_or(String::new(), |n| format!(" s{n}"));
    let como = [&p.idioma, &p.formato, &p.calidad]
        .into_iter()
        .flatten()
        .map(|c| format!(" {}", formato::llano(c)));
    let como: String = como.collect();
    // «Barco Roto», de película a juego: es otra búsqueda.
    let tipo = formato::llano(&p.tipo);
    format!(
        "{} {tipo}{temporada}{como}",
        formato::llano(p.titulo.trim())
    )
}

/// Qué obra puede ser lo que describe. Va por donde las fichas: con la búsqueda privada, por Tor, y si la persona no quiere que se
/// consulten datos públicos, no sale nada.
fn averigua(s: &State, que: String, responde: oneshot::Sender<String>) {
    const LARGO: usize = 160;
    let red = s
        .preferencias
        .datos_publicos
        .then(|| s.entorno.infra().transporte_de_obras())
        .flatten();
    s.entorno.lanzar(async move {
        let que: String = que.chars().take(LARGO).collect();
        let titulos = match red {
            Some(red) if !que.trim().is_empty() => {
                let suyos = detalle::que_obra(red.as_ref(), &que);
                let a_tiempo = tokio::time::timeout(ESPERA_AVERIGUAR, suyos).await;
                a_tiempo.ok().and_then(Result::ok).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let _ = responde.send(undine::averiguado(&titulos));
    });
}

impl Pedida {
    pub(crate) fn clase(&self) -> Clase {
        clase_de(&self.tipo)
    }

    pub(crate) fn idioma(&self) -> Option<String> {
        self.idioma.clone()
    }

    fn traducido(&self) -> Option<&str> {
        let suyo = self.traducido.as_deref()?.trim();
        (!suyo.is_empty() && formato::llano(suyo) != formato::llano(&self.titulo)).then_some(suyo)
    }
}

/// Las temporadas de una misma serie son una búsqueda: la app ya las enseña juntas.
fn juntar(pedidas: Vec<Pedida>) -> Vec<Pedida> {
    let mut juntas: Vec<Pedida> = Vec::new();
    for mut p in pedidas {
        // Sin comillas: las pone la app.
        p.titulo = p
            .titulo
            .replace(['«', '»', '“', '”', '"'], " ")
            .trim()
            .to_owned();
        if let Some((nombre, temporada)) = sin_temporada(&p.titulo) {
            p.titulo = nombre;
            p.temporada = p.temporada.or(Some(temporada));
        }
        match juntas.iter_mut().find(|j| {
            let otro_autor = j.autor.is_some() && p.autor.is_some() && j.autor != p.autor;
            formato::llano(&j.titulo) == formato::llano(&p.titulo) && !otro_autor
        }) {
            // El libro y la película a la vez: se mira en todo, y salen los dos.
            Some(j) if clase_de(&j.tipo) != clase_de(&p.tipo) => {
                j.tipo = "otro".to_owned();
                j.autor = None;
            }
            // Si pide varias, las quiere todas.
            Some(j) if j.temporada != p.temporada => j.temporada = None,
            Some(_) => {}
            None => juntas.push(p),
        }
    }
    juntas
}

fn sin_temporada(titulo: &str) -> Option<(String, u32)> {
    let palabras: Vec<&str> = titulo.split_whitespace().collect();
    let [antes @ .., como, n] = &palabras[..] else {
        return None;
    };
    let es = ["temporada", "season", "t"].contains(&formato::llano(como).as_str());
    let n: u32 = n.parse().ok()?;
    (es && !antes.is_empty()).then(|| (antes.join(" "), n))
}

pub(crate) fn clase_de(tipo: &str) -> Clase {
    match formato::llano(tipo).as_str() {
        "pelicula" | "movie" => Clase::Movies,
        "serie" | "tv" => Clase::Tv,
        "anime" => Clase::Anime,
        "musica" | "disco" | "music" => Clase::Music,
        "libro" | "book" | "comic" => Clase::Books,
        "programa" | "app" => Clase::Software,
        "juego" | "game" => Clase::Games,
        _ => Clase::Other,
    }
}

fn busca(s: &mut State, pedidas: Vec<Pedida>, dice: &str, responde: oneshot::Sender<String>) {
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
        eprintln!("MODELO BUSCA: {pedidas:?}");
    }
    // Lo que se iba leyendo deja su sitio a la búsqueda.
    let anunciado = s
        .unico
        .en_marcha
        .as_mut()
        .map(|e| std::mem::take(&mut e.anunciadas));
    if anunciado.is_some_and(|a| !a.is_empty()) {
        quitar_lo_vacio(s);
    }
    // «Algo de barcos de vela»: sin ningún título, se mira qué hay de eso y que elija.
    if let Some(p) = pedidas
        .first()
        .filter(|_| pedidas.iter().all(solo_dice_el_tema))
    {
        let mut p = p.clone();
        p.completar(&encontrar::lo_ultimo_dicho(s));
        return dar_el_tema(
            s,
            maneras_del_tema(&p),
            (p.clase(), p.para_oir, p.idioma),
            String::new(),
            responde,
        );
    }
    // Sin título no ha pedido nada: no cuenta como haber buscado.
    if pedidas.is_empty() {
        let _ = responde.send("Say which title.".to_owned());
        return;
    }
    seguidas::quitar_el_aviso(s);
    quitar_lo_provisional(s);
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.ha_buscado = true;
    }
    let mut pedidas = juntar(pedidas);
    for p in &mut pedidas {
        // Lo que ha dicho ella con todas las letras va en su campo, se lo haya puesto él o no.
        let dicho = con_que_lo_pidio(s, p);
        p.completar(&dicho);
        if let Some((r, de)) = la_de_antes(s, p) {
            p.heredar(&de, &r);
        }
    }
    // Lo que ya se le ha contado no se busca otra vez.
    let ya = |p: &Pedida| {
        let contadas = &s.unico.en_marcha.as_ref()?.contadas;
        let suya = contadas.iter().find(|(cual, _)| *cual == cual_es(p))?;
        Some(suya.1.clone())
    };
    let sabidas: Vec<String> = pedidas.iter().filter_map(ya).collect();
    let pedidas: Vec<Pedida> = pedidas.into_iter().filter(|p| ya(p).is_none()).collect();
    if pedidas.is_empty() && !sabidas.is_empty() {
        let _ = responde.send(format!("Already searched. {}", sabidas.join("\n\n")));
        return;
    }
    // «¿Cuánto dura?», y busca otra vez la misma, tal cual: ya la tiene delante, y él también.
    if let [una] = &pedidas[..]
        && la_esta_viendo(s, una)
        && let Some(dice) = como_se_ve(s, una)
    {
        let _ = responde.send(dice);
        return;
    }
    // Varias que propone él, y de esas las que ya tiene ella delante: no son otras.
    let varias = pedidas.len() > 1;
    let (ya_se_ven, pedidas): (Vec<Pedida>, Vec<Pedida>) = pedidas
        .into_iter()
        .partition(|p| varias && la_esta_viendo(s, p));
    if pedidas.is_empty() {
        let _ = responde.send(SE_VEN.to_owned());
        return;
    }
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.ya_se_ven = !ya_se_ven.is_empty();
    }
    let titulos: Vec<&str> = pedidas.iter().map(|p| p.titulo.as_str()).collect();
    let filas = s.unico.en_marcha.as_ref().map(|e| e.filas.as_slice());
    let dice = con_su_nombre(dice, filas.unwrap_or_default()).0;
    let cabeza = sin_lo_que_se_ve(&lo_que_se_lee(s, &lo_primero(&dice), &titulos, false));
    // «Ya la he quitado», antes de buscar otra, y no ha quitado nada.
    let sin_recibo = s.unico.en_marcha.as_ref().is_some_and(|e| !e.recibo);
    let miente = |f: &str| sin_recibo && undaload_brain::salida::da_algo_por_hecho(f);
    let cabeza = sin_la_parte(&cabeza, miente);
    // Mejor nada que una frase en un idioma que no es el suyo: lo que busca ya lo dice la app.
    let ajena =
        |p: &Pedida| undaload_brain::lengua::no_es_la_suya(&cabeza, &con_que_lo_pidio(s, p));
    let cabeza = if pedidas.first().is_some_and(ajena) {
        String::new()
    } else {
        cabeza
    };
    // Si pregunta cómo se llama, se le dice, lo escriba el modelo o no.
    let cabeza = match &pedidas[..] {
        [una]
            if cabeza.is_empty()
                && undaload_brain::turno::pregunta_el_nombre(&con_que_lo_pidio(s, una)) =>
        {
            tf!("«{}».", una.traducido().unwrap_or(una.titulo.trim()))
        }
        _ => cabeza,
    };
    quitar_lo_vacio(s);
    match &pedidas[..] {
        // Con una lista de esta petición delante, la que piensa después va en ella.
        [una] if !consejo::hay_lista(s) => {
            busca_una(s, una.clone(), responde);
            if let Some(b) = &mut s.busqueda {
                b.cabeza = cabeza;
            }
        }
        _ => busca_varias(s, pedidas, cabeza, responde),
    }
}

fn solo_dice_el_tema(p: &Pedida) -> bool {
    let tema = nombre_llano(p.tema.as_deref().unwrap_or_default());
    let titulo = nombre_llano(&p.titulo);
    // «instrumental study», de «instrumental study music»: no es ningún título.
    !tema.is_empty() && titulo.iter().all(|w| tema.contains(w))
}

/// El tema, dicho de todas las maneras en que lo ha dicho.
fn maneras_del_tema(p: &Pedida) -> Vec<String> {
    if p.temas.is_empty() {
        p.tema.iter().cloned().collect()
    } else {
        p.temas.clone()
    }
}

/// Le da lo que hay de ese tema, por sus títulos, para que elija y lo busque. De cada petición, una vez.
fn dar_el_tema(
    s: &mut State,
    tema: Vec<String>,
    (clase, para_oir, idioma): (Clase, bool, Option<String>),
    mut dice: String,
    responde: oneshot::Sender<String>,
) {
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.ultima = Instant::now();
        if std::mem::replace(&mut suya.con_el_tema, true) {
            dice.push_str("\n\nYou already have the list of what there is about it. If nothing in it is what they want, tell them so.");
            let _ = responde.send(dice);
            return;
        }
    }
    s.pensando = true;
    let infra = s.entorno.infra.clone();
    let peticion = encontrar::lo_ultimo_dicho(s);
    let adultos = consejo::tambien_de_adultos(s, &peticion);
    s.entorno.lanzar(async move {
        let hay = consejo::lo_que_hay_de(&tema, clase, para_oir, idioma, adultos, &infra).await;
        if hay.is_empty() {
            dice.push_str("\n\nThere is nothing about it either. Tell them so.");
        } else {
            dice.push_str(&format!(
                "\n\nThis is what there is about it, and it is not on screen yet. Read what each one is and take only the ones that really are what they asked for, up to five: one is enough. Leave out anything of another sort. Search for them by their title and author, all at once. If none is, tell them that this is all.\nThey said: {peticion}\n"
            ));
            dice.push_str(&hay);
        }
        let _ = responde.send(dice);
    });
}

/// Lo que ya se le ha enseñado de esa, para que conteste con ello.
fn como_se_ve(s: &State, p: &Pedida) -> Option<String> {
    let suya = s.unico.en_marcha.as_ref()?;
    let nombre = |t: &str| formato::llano(t.trim());
    let suyos = [Some(p.titulo.as_str()), p.traducido()].map(|t| t.map(nombre));
    let vistas: Vec<Vista> = suya
        .veia
        .iter()
        .filter_map(|n| Some((*n, suya.filas.get(*n)?)))
        .filter(|(_, (_, q))| suyos.contains(&Some(nombre(&q.titulo))))
        .map(|(n, (r, q))| vista(n + 1, q, r))
        .collect();
    (!vistas.is_empty()).then(|| {
        format!(
            "It is already on screen, so it has not been searched again. Answer with this and with what you know, or act on it.\n{}",
            undine::filas(&p.titulo, &vistas, 0, 0)
        )
    })
}

/// ¿Está ya en pantalla, y ni la ha nombrado ella ni se pide de otra manera? «En español» o «en MP3» sí es otra búsqueda.
fn la_esta_viendo(s: &State, p: &Pedida) -> bool {
    let Some(suya) = &s.unico.en_marcha else {
        return false;
    };
    let de_otra_manera = p.temporada.is_some()
        || [&p.idioma, &p.formato, &p.calidad]
            .into_iter()
            .any(Option::is_some);
    let otro_ano = |q: &Pedida| p.ano.is_some() && p.ano != q.ano;
    let nombre = |t: &str| formato::llano(t.trim());
    let suyos = [Some(p.titulo.as_str()), p.traducido()].map(|t| t.map(nombre));
    !de_otra_manera
        && !lo_dice_entero(&p.titulo, &con_que_lo_pidio(s, p))
        && (suyas::ya_la_tiene(s, &p.titulo)
            || suya
                .delante()
                .any(|(_, q)| suyos.contains(&Some(nombre(&q.titulo))) && !otro_ano(q)))
}

/// La misma obra, si ya se ha hablado de ella en esta conversación: se busca por la última fila que se pidió con ese nombre.
fn la_de_antes(s: &State, p: &Pedida) -> Option<(Resultado, Pedida)> {
    let suya = s.unico.en_marcha.as_ref()?;
    let nombre = |t: &str| formato::llano(t.trim());
    let suyos = [Some(p.titulo.as_str()), p.traducido.as_deref()];
    let suyos: Vec<String> = suyos.into_iter().flatten().map(nombre).collect();
    let es_ella = |q: &Pedida| {
        let otros = [Some(q.titulo.as_str()), q.traducido.as_deref()];
        otros
            .into_iter()
            .flatten()
            .any(|t| suyos.contains(&nombre(t)))
    };
    suya.filas.iter().rfind(|(_, q)| es_ella(q)).cloned()
}

/// Lo que ya se buscó para esta petición y no dio nada deja su sitio a lo que se busca ahora: tres «no encuentro» seguidos no dicen más
/// que uno.
fn quitar_lo_vacio(s: &mut State) {
    let Some(pregunta) = s.unico.en_marcha.as_ref().map(|e| e.pregunta) else {
        return;
    };
    // La lista de lo que ha pensado se queda: lo que piense después va en ella.
    let de_lista = |m: &Mensaje| m.consejo.is_some();
    let vacia = |m: &Mensaje| {
        !hallado::tiene_algo(m) && m.para_bajar.is_none() && !m.parecidas && !de_lista(m)
    };
    while s.mensajes.len() > pregunta + 1 && s.mensajes.last().is_some_and(vacia) {
        let hasta = s.mensajes.len() - 1;
        s.mensajes.truncate(hasta);
    }
}

fn como_se_llama_el_idioma(codigo: &str) -> &str {
    match codigo.get(..2).unwrap_or(codigo) {
        "es" => "español",
        "en" => "inglés",
        "fr" => "francés",
        "it" => "italiano",
        "de" => "alemán",
        "pt" => "portugués",
        "ja" => "japonés",
        "zh" => "chino",
        "ko" => "coreano",
        "ru" => "ruso",
        "ca" => "catalán",
        "gl" => "gallego",
        "eu" => "euskera",
        _ => codigo,
    }
}

/// Una sola: la búsqueda de siempre, con su obra entera y sus temporadas. Cuál es se decide con los campos.
fn busca_una(s: &mut State, mut p: Pedida, responde: oneshot::Sender<String>) {
    let quiere = s
        .unico
        .en_marcha
        .as_ref()
        .is_some_and(|e| e.quiere_descargar);
    let Some(id) = lanza_una(s, &mut p, quiere) else {
        let _ = responde.send("The search could not start.".to_owned());
        return;
    };
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.espera = Some(Espera {
            busqueda: id,
            pedida: p,
            desde: Instant::now(),
            responde,
        });
    }
}

/// La lanza en la búsqueda de siempre, con su tarjeta. Da cuál es.
pub(crate) fn lanza_una(s: &mut State, p: &mut Pedida, quiere: bool) -> Option<u64> {
    // Un libro se lee en su idioma; una película se comparte con su nombre original. El otro también es suyo.
    let otro_nombre = p.traducido().map(str::to_owned);
    let otro_nombre = match otro_nombre {
        Some(suyo) if clase_de(&p.tipo) == Clase::Books => {
            // «Duna», para quien lo pide en italiano, no dice nada. A quien habla en inglés, el modelo se lo da en el idioma que ha pedido.
            let suyo_es = match undaload_idioma::actual() {
                undaload_idioma::Idioma::Chino => "zh",
                undaload_idioma::Idioma::Ingles => "en",
                _ => "es",
            };
            let suyo_o_pedido = |i: &str| i.starts_with(suyo_es) || suyo_es == "en";
            p.en_su_idioma = p.idioma.as_deref().is_none_or(suyo_o_pedido);
            Some(std::mem::replace(&mut p.titulo, suyo))
        }
        otro => otro,
    };
    let mut plan = con_ese_titulo(p.titulo.trim());
    // Lo que ha dicho ella que es, se busca ahí. Si solo lo piensa el modelo, se pregunta en todas partes: se puede equivocar.
    plan.category = if p.firme(campos::Campo::Tipo) {
        clase_de(&p.tipo)
    } else {
        Clase::Other
    };
    plan.language.clone_from(&p.idioma);
    // «Nocturnos» lo tiene cualquiera: de un disco se pregunta también por quien lo hace.
    if clase_de(&p.tipo) == Clase::Music
        && let Some(autor) = p.autor.as_deref().map(str::trim)
        && !formato::llano(&plan.query).contains(&formato::llano(autor))
    {
        plan.query = format!("{autor} {}", plan.query);
    }
    // «It», a secas, trae de las fuentes cualquier cosa que lo lleve: con su año, la suya.
    let sin_peso = undaload_sources::rank::es_todo_relleno(&nombre_llano(&p.titulo));
    if let Some(ano) = p
        .ano
        .filter(|_| sin_peso && clase_de(&p.tipo) == Clase::Movies)
    {
        plan.query = format!("{} {ano}", plan.query);
    }
    if let Some(n) = p.temporada {
        plan.query = format!("{} S{n:02}", plan.query);
    }
    // Cuál se descarga lo dice el modelo cuando ve lo que hay: aquí solo se espera un poco más a las fuentes.
    let clase = clase_de(&p.tipo);
    s.unico.amplia = Some(Amplia {
        titulo: otro_nombre
            .clone()
            .unwrap_or_else(|| p.titulo.trim().to_owned()),
        es_un_libro: clase == Clase::Books,
        es_del_mac: matches!(clase, Clase::Software | Clase::Games | Clase::Other),
    });
    runtime::lanzar_lo_pedido(s, plan, p.dicho(), quiere, false);
    s.unico.amplia = None;
    s.pensando = true;
    if let Some(b) = &mut s.busqueda {
        b.dicho = p.titulo.trim().to_owned();
        b.campos = Some(std::sync::Arc::new(p.clone()));
        // Si sale cuando ya se había dicho que no estaba, se descarga: es lo que pidió.
        b.la_queria = quiere;
        b.nombres.extend(otro_nombre);
    }
    s.busqueda.as_ref().map(|b| b.id)
}

/// Varias: cada una con las fuentes de su clase, y su tarjeta en cuanto se sepa.
fn busca_varias(
    s: &mut State,
    pedidas: Vec<Pedida>,
    cabeza: String,
    responde: oneshot::Sender<String>,
) {
    let que_no_pase_de = pedidas.iter().filter_map(|p| p.como_mucho).max();
    let ideas: Vec<(Idea, Pedida)> = pedidas
        .iter()
        .map(|p| {
            let idea = Idea {
                titulo: p.traducido().unwrap_or(p.titulo.trim()).to_owned(),
                original: p.traducido().map(|_| p.titulo.trim().to_owned()),
                año: p.ano,
                de: p.autor.clone(),
                porque: String::new(),
            };
            (idea, p.clone())
        })
        .collect();
    let dicho = encontrar::lo_ultimo_dicho(s);
    let vez = s.unico.vez;
    let buzon = s.entorno.buzon();
    consejo::ensenar_estas(s, ideas, &dicho, cabeza, que_no_pase_de, move |halladas| {
        buzon.enviar(Evento::UnicoHalladas(vez, pedidas, halladas, responde));
    });
    s.pensando = true;
}

/// Ya se sabe cuáles de esas hay.
pub(crate) fn halladas(
    s: &mut State,
    vez: u64,
    pedidas: &[Pedida],
    suyas: Vec<consejo::Sale>,
    responde: oneshot::Sender<String>,
) {
    let Some(suya) = s.unico.en_marcha.as_mut().filter(|e| e.vez == vez) else {
        return;
    };
    suya.ultima = Instant::now();
    let mut dice = Vec::new();
    let hay: Vec<bool> = suyas
        .iter()
        .map(|x| {
            use consejo::Sale::{Cual, Nada, NoConsta, SinConfirmar};
            !matches!(x, Nada | NoConsta(_) | SinConfirmar(_) | Cual(_))
        })
        .collect();
    for (p, sale) in pedidas.iter().zip(suyas) {
        let suyo = match sale {
            consejo::Sale::Larga(m) => {
                format!("\"{}\" lasts {m} min: too long, not shown.", p.titulo)
            }
            consejo::Sale::Nada
            | consejo::Sale::NoConsta(_)
            | consejo::Sale::Cual(_)
            | consejo::Sale::SinConfirmar(_) => undine::filas(&p.titulo, &[], 0, 0),
            consejo::Sale::Esta(r, ficha) => {
                let minutos = ficha.and_then(|d| d.minutos);
                let p = Pedida {
                    minutos,
                    ..p.clone()
                };
                suya.filas.push(((*r).clone(), p.clone()));
                let mut v = vista(suya.filas.len(), &p, &r);
                v.avisos.extend(campos::cotejar(&r, &p).avisos(&p));
                undine::filas(&p.titulo, &[v], 0, 0)
            }
        };
        suya.contadas.push((cual_es(p), suyo.clone()));
        dice.push(suyo);
    }
    let alguna = hay.iter().any(|h| *h);
    // Lo que se le ocurrió y no está no le importa a ella. Pero él lo tiene que saber: hablaba de 7-Zip con solo VLC delante.
    let faltan: Vec<String> = pedidas
        .iter()
        .zip(&hay)
        .filter(|(_, h)| !**h)
        .map(|(p, _)| format!("\"{}\"", p.titulo))
        .collect();
    let dice: Vec<String> = dice
        .into_iter()
        .zip(hay)
        .filter(|(_, h)| *h || !alguna)
        .map(|(d, _)| d)
        .collect();
    let mut dice = dice.join("\n\n");
    if alguna && !faltan.is_empty() {
        dice.push_str(&format!(
            "\n\nNot found, so not on screen; do not mention them: {}. If they asked for several different things and one of those is now missing, try other names for it.",
            faltan.join(", ")
        ));
    }
    if suya.ya_se_ven {
        dice.push_str("\n\n");
        dice.push_str(SE_VEN);
    }
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
        eprintln!("LEE la lista: {dice}");
    }
    if alguna {
        dice.push_str(undine::SE_VE);
        let _ = responde.send(dice);
        return;
    }
    // Ninguno de los que se le han ocurrido existe: se mira qué hay de eso antes de rendirse.
    let clase = pedidas.first().map_or(Clase::Other, Pedida::clase);
    let para_oir = pedidas.iter().any(|p| p.para_oir);
    let idioma = pedidas.iter().find_map(|p| p.idioma.clone());
    let tema = pedidas.iter().find(|p| p.tema.is_some());
    match tema.map(maneras_del_tema) {
        Some(tema) => dar_el_tema(s, tema, (clase, para_oir, idioma), dice, responde),
        None => {
            dice.push_str("\n\nIf they gave no title, call buscar with only tema, what they want in a few English words, and tipo: the app says what there is about it.");
            let _ = responde.send(dice);
        }
    }
}

/// Mira si ya se puede contar lo que ha dado la búsqueda que se espera. Dice si lo ha contado.
pub(crate) fn latir(s: &mut State) -> bool {
    let callado = s
        .unico
        .en_marcha
        .as_ref()
        .filter(|e| !e.ha_buscado && e.anunciadas.is_empty() && e.desde.elapsed() > CALLADO)
        .map(|e| (e.pregunta, e.desde));
    if let Some((pregunta, desde)) = callado {
        // Con lo que se entiende sin él se va viendo lo que hay en Buscar; lo demás lo decide cuando llega.
        let antes = mientras_llega(s, pregunta);
        return seguidas::avisar_de_que_tarda(s, pregunta, desde) || antes;
    }
    // Ya buscó, y desde que se le contó lo que hay no dice nada más: vale lo que se enseña.
    let mirando = consejo::mirando(s);
    let se_ha_quedado = |e: &EnMarcha| {
        e.ha_buscado
            && !(e.quiere_descargar && !e.descarga)
            && e.espera.is_none()
            && e.ultima.elapsed() > SIN_CONTESTAR
    };
    if let Some(e) = &s.unico.en_marcha
        && !mirando
        && se_ha_quedado(e)
    {
        let pregunta = e.pregunta;
        e.hilo.abort();
        acaba(s, pregunta, Ok(String::new()));
        return true;
    }
    let Some(espera) = s.unico.en_marcha.as_ref().and_then(|e| e.espera.as_ref()) else {
        return false;
    };
    let (id, lleva, pedida) = (
        espera.busqueda,
        espera.desde.elapsed(),
        espera.pedida.clone(),
    );
    let suya = s.busqueda.as_ref().filter(|b| b.id == id);
    let decidida = suya.is_none_or(|b| b.dictamen.is_some() && !b.rondas.en_marcha());
    let faltan = suya.map_or(0, |b| b.pendientes());
    let quiere = s
        .unico
        .en_marcha
        .as_ref()
        .is_some_and(|e| e.quiere_descargar);
    let espera = if quiere { ESPERA_AL_DESCARGAR } else { ESPERA };
    let mut es: Vec<Resultado> = s
        .resultados
        .iter()
        .filter(|r| r.descargable() && hallado::es_lo_buscado(s, r) == Some(true))
        .cloned()
        .collect();
    // Delante, las que da por buenas quien decide la tarjeta. Las demás son de su saga o de quien la hizo.
    es.sort_by_key(|r| !encontrar::es_la_que_se_busca(s, r));
    // «Claro de luna - Beethoven»: en un disco o un libro lo que sobra es quien lo firma, y puede no saberse, o haberse equivocado él.
    let firmado = matches!(clase_de(&pedida.tipo), Clase::Music | Clase::Books);
    let consta = |r: &Resultado| {
        let autor = pedida.autor.as_deref();
        autor.is_none_or(|a| consejo::lo_firma(r, a))
    };
    if firmado && !es.iter().any(consta) {
        let clase = crate::consultor::categoria_de(clase_de(&pedida.tipo));
        let nada = es.is_empty();
        for r in hallado::con_ese_nombre(s, pedida.titulo.trim(), clase, FILAS) {
            if !es.iter().any(|x| x.clave() == r.clave()) {
                es.push(r);
            }
        }
        if nada && decidida {
            // Lo que lee él lo tiene que ver ella.
            hallado::ensenar_las_que_se_llaman_igual(s, id, pedida.titulo.trim(), &es);
        }
    }
    let mencionan = s.resultados.len().saturating_sub(es.len());
    let filas: Vec<(Resultado, Vec<String>, bool)> = campos::ordenar(&es, &pedida)
        .into_iter()
        .take(FILAS)
        .map(|(r, x)| (r.clone(), x.avisos(&pedida), x.choca(&pedida).is_none()))
        .collect();
    let alguna_vale = filas.iter().any(|(_, _, vale)| *vale);
    // Ninguna dice en qué idioma está. Buscar con otros títulos no lo arregla: lo mira la app, o se lo pregunta a ella.
    let calla_el_idioma =
        pedida.idioma.is_some() && alguna_vale && !es.iter().any(|r| campos::cumple(r, &pedida));
    let no_ha_salido = campos::lo_que_no_ha_salido(&es.iter().collect::<Vec<_>>(), &pedida);
    let falta_otra = puede_llegar_otra(&es.iter().collect::<Vec<_>>(), &pedida);
    if falta_otra && faltan > 0 && lleva < ESPERA_A_LA_BUENA {
        return false;
    }
    let basta = decidida || alguna_vale && lleva > espera || lleva > ESPERA_SIN_NADA;
    if !basta {
        return false;
    }
    let minutos = s
        .entera
        .as_ref()
        .filter(|o| o.busqueda == id)
        .and_then(|o| o.orden.minutos);
    let pedida = Pedida { minutos, ..pedida };
    // Lo mismo que se ve: las filas de la tarjeta, en su orden. Lo que ha salido y no está en ella va aparte.
    let mut se_ven = tarjeta::lo_que_se_ve(s, id, &pedida, FILAS);
    // La tarjeta enseña también lo que solo se le parece: «It Comes at Night» no es «It», y «El Faro de Uno y Otro» no es «Faro Uno».
    // Eso ella lo puede pulsar; el modelo no lo puede elegir.
    se_ven.retain(|g| es.iter().any(|r| g.tiene(&r.clave())));
    let por_obra = se_ven.iter().any(|g| g.nombre.is_some() || g.de.is_some());
    // Si hay alguna que vale, las que no estorban.
    let ademas: Vec<_> = filas
        .into_iter()
        .filter(|(_, _, vale)| *vale || !alguna_vale)
        .filter(|(r, ..)| !por_obra && !se_ven.iter().any(|g| g.tiene(&r.clave())))
        .take(FILAS.saturating_sub(se_ven.len()))
        .collect();
    let en_que_idiomas = (!por_obra).then(|| tarjeta::sus_idiomas(&es)).flatten();
    let Some(suya) = s.unico.en_marcha.as_mut() else {
        return false;
    };
    let Some(espera) = suya.espera.take() else {
        return false;
    };
    let mut en_la_tarjeta: Vec<Vista> = Vec::new();
    let mut vale_alguna = ademas.iter().any(|(_, _, vale)| *vale);
    for g in se_ven {
        // Un paquete de dos temporadas sale en las dos: en la fila de la otra no es la que ha pedido.
        let otra_temporada = match (&g.de, pedida.temporada) {
            (Some((_, suya)), Some(pide)) => *suya != pide,
            _ => false,
        };
        let cumple = g.la_que_cumple(&pedida).filter(|_| !otra_temporada);
        vale_alguna |= cumple.is_some();
        let r = cumple.unwrap_or_else(|| g.copias[0].clone());
        suya.filas.push((r.clone(), pedida.clone()));
        let mut v = vista(suya.filas.len(), &pedida, &r);
        // La que ha pedido se llama como la ha pedido; las demás, como en la tarjeta.
        if let Some(nombre) = g.nombre.as_ref().filter(|_| !se_llama_asi(&r, &pedida)) {
            v.obra = suyas::corto(nombre);
        }
        if g.de.is_some() {
            (v.obra, v.parte) = (pedida.titulo.clone(), None);
        }
        v.tambien.clone_from(&g.dice);
        v.avisos
            .extend(campos::cotejar(&r, &pedida).avisos(&pedida));
        if otra_temporada && !v.avisos.iter().any(|a| a.contains("season")) {
            v.avisos.push("NOT the season asked for".to_owned());
        }
        en_la_tarjeta.push(v);
        suya.grupos.push(g);
    }
    let aparte: Vec<Vista> = ademas
        .into_iter()
        .map(|(r, avisos, _)| {
            suya.filas.push((r.clone(), pedida.clone()));
            let mut v = vista(suya.filas.len(), &pedida, &r);
            v.avisos.extend(avisos);
            v
        })
        .collect();
    suya.ultima = Instant::now();
    let hay_algo = !en_la_tarjeta.is_empty() || !aparte.is_empty();
    let mut dice = if en_la_tarjeta.is_empty() {
        undine::filas(&pedida.titulo, &aparte, mencionan, faltan)
    } else {
        undine::tarjeta(&pedida.titulo, &en_la_tarjeta, &aparte, faltan)
    };
    if let Some(suyos) = en_que_idiomas.filter(|_| hay_algo) {
        dice.push_str(&format!("\nOf the {} copies found, {suyos}.", es.len()));
    }
    if !vale_alguna && hay_algo {
        dice.push_str("\nNone of these is what they asked for: do not download them.");
    }
    if let Some(falta) = no_ha_salido {
        dice.push('\n');
        dice.push_str(&falta);
    }
    if calla_el_idioma {
        dice.push_str("\nNone says it is in that language, and it may be. If they ask to download it, call bajar with the best one that is the work: the app looks inside it, or asks them. Do not search with other titles.");
    }
    suya.contadas.push((cual_es(&pedida), dice.clone()));
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
        let d = s.busqueda.as_ref().and_then(|b| b.dictamen.as_ref());
        let d = d.map(|d| format!("{d:?}").chars().take(30).collect::<String>());
        eprintln!("LEE ({d:?}, lleva {lleva:?}): {dice}");
    }
    let _ = espera.responde.send(dice);
    true
}

pub(crate) fn vista(n: usize, p: &Pedida, r: &Resultado) -> Vista {
    let cifras = |t: &str| {
        t.chars()
            .all(|c| c.is_ascii_digit() || " TE·-–x".contains(c))
    };
    let paginas = r.hit.procedencia.paginas.filter(|n| *n > 1);
    let paginas = paginas.map(|n| format!("{n} pages"));
    Vista {
        asa: Asa {
            de: De::Resultado,
            n: n as u32,
        },
        obra: obra_de(r, p),
        // Solo si consta en lo que se ha encontrado: el modelo puede habérselo inventado, y se lo daría por bueno.
        autor: p
            .autor
            .clone()
            .filter(|a| consejo::lo_firma(r, a))
            .or_else(|| r.hit.procedencia.autor.as_deref().map(suyas::corto)),
        ano: r
            .ficha
            .año
            .and_then(|a| u16::try_from(a).ok())
            .or(r.hit.procedencia.ano),
        clase: match r.hit.category {
            Category::Movies => "película",
            Category::Tv => "serie",
            Category::Anime => "anime",
            Category::Music => "música",
            Category::Libros => "libro",
            Category::Programas
                if p.clase() == Clase::Games
                    && r.proyecto
                        .as_ref()
                        .is_some_and(|x| consejo::es_un_juego(&x.descripcion)) =>
            {
                "juego"
            }
            Category::Programas => "programa",
            Category::Games => "juego",
            _ => "otra cosa",
        },
        // Solo cifras: lo demás lo ha podido escribir cualquiera.
        parte: r.ficha.capitulo.clone().filter(|c| cifras(c)),
        idioma: match r.hit.idioma {
            // Lo declara la fuente: «zh», «fr».
            Idioma::Otro => {
                let suya = r.hit.procedencia.lengua;
                suya.map(|l| como_se_llama_el_idioma(l).to_owned())
            }
            Idioma::NoDice => campos::su_edicion_es_espanola(&r.hit.title)
                .then(|| "español, por su edición".to_owned()),
            Idioma::Castellano => Some("castellano".to_owned()),
            Idioma::Latino => Some("español latino".to_owned()),
            Idioma::Vose => Some("subtitulada en español".to_owned()),
            Idioma::Multi => Some("varios idiomas".to_owned()),
            Idioma::Ingles => Some("inglés".to_owned()),
        },
        minutos: p.minutos.or(r.hit.procedencia.segundos.map(|s| s.div_ceil(60))),
        calidad: r.ficha.calidad.map(|c| c.palabras().to_owned()),
        tamano: r.hit.size,
        gente: r.hit.seeders,
        tambien: paginas
            .into_iter()
            .chain(match (p.minutos, p.como_mucho) {
            (Some(m), Some(tope)) if m > tope => vec![format!(
                "longer than {tope} min: it is the shortest there is, tell them so"
            )],
            (None, Some(tope)) if p.clase() == Clase::Movies => vec![format!(
                "how long it is is not known: if you know it lasts more than {tope} min, tell them so"
            )],
            _ => Vec::new(),
        })
            .collect(),
        // «Para Mac», detrás de unos juegos que ya lo son: tiene que saberlo.
        avisos: (crate::dictamen::es_para(None, r) == Some(Some(true)))
            .then(|| "for this Mac".to_owned())
            .into_iter()
            .collect(),
    }
}

/// La búsqueda de esta petición, si es la que se ve ahora.
fn la_de_ahora(s: &State) -> Option<&crate::state::Busqueda> {
    let desde = s.unico.en_marcha.as_ref()?.pregunta + 1;
    let suyos = s.mensajes.get(desde..)?;
    let es_de_ahora = |id: u64| suyos.iter().any(|m| m.busqueda == Some(id));
    s.busqueda.as_ref().filter(|b| es_de_ahora(b.id))
}

/// Las descarga, si son lo que ha pedido la persona. Se mira cada campo de lo que pide, y lo que se dice de ello lo escribe la app.
fn baja(s: &mut State, pide: &Pide) -> AlDescargar {
    match descarga_las_que_valen(s, pide) {
        Ok(dice) => AlDescargar::Dice(dice),
        Err(sin_idioma) => {
            let (n, r, p) = *sin_idioma;
            sin_que_conste_el_idioma(s, n, r, &p)
        }
    }
}

/// Lo que se ha hecho con ellas o, si la única que vale no dice en qué idioma está, esa.
fn descarga_las_que_valen(
    s: &mut State,
    pide: &Pide,
) -> Result<String, Box<(usize, Resultado, Pedida)>> {
    let Some(suya) = &s.unico.en_marcha else {
        return Ok(String::new());
    };
    let elegidas: Vec<(usize, Resultado, Pedida)> = pide
        .ids
        .iter()
        .filter_map(|id| {
            let n = Asa::leer(id).filter(|a| a.de == De::Resultado)?.n as usize;
            let (r, p) = suya.filas.get(n.checked_sub(1)?)?;
            // Lo que pide ahora vale también para la que se buscó antes: «bájala en español».
            let mut p = p.clone();
            let dicho = con_que_lo_pidio(s, &p);
            // De lo que solo se parece, la que haya nombrado.
            p.parecida &= !lo_dice_entero(&obra_de(r, &p), &dicho);
            p.completar(&dicho);
            // Y lo último que se pidió de ella: «en mp3», y luego «bájalo».
            if let Some((_, ultima)) = la_de_antes(s, &p) {
                p.seguir_pidiendo(&ultima);
            }
            // De esa fila hay varias copias: la que cumple lo que se pide ahora.
            let suya = suya.grupos.iter().rfind(|g| g.tiene(&r.clave()));
            let copia = suya.and_then(|g| g.la_que_cumple(&p));
            Some((n, copia.unwrap_or_else(|| r.clone()), p))
        })
        .collect();
    if elegidas.is_empty() {
        return Ok("There are no such rows. Use the r numbers from buscar.".to_owned());
    }
    let lo_ha_pedido =
        suya.quiere_descargar || elegidas.iter().any(|(_, _, p)| corrige_la_pedida(s, p));
    if lo_ha_pedido && !suya.quiere_descargar {
        actua("corrige_la_pedida", &s.mensajes[suya.pregunta].texto);
    }
    if !lo_ha_pedido {
        return Ok(ofrece(s, &elegidas, &pide.capitulos));
    }
    if !pide.capitulos.is_empty() {
        return Ok(descarga_capitulos(s, &elegidas, &pide.capitulos));
    }
    let dudosa = |d: &Dictamen| matches!(d, Dictamen::Duda { .. });
    if la_de_ahora(s)
        .and_then(|b| b.dictamen.as_ref())
        .is_some_and(dudosa)
    {
        return Ok("There is more than one with that name: they choose.".to_owned());
    }
    let mut no_valen: Vec<String> = Vec::new();
    let mut valen_estas: Vec<(Resultado, Pedida, campos::Cotejo)> = Vec::new();
    let mut sin_idioma: Option<(usize, Resultado, Pedida)> = None;
    let mut en_otro: Option<(usize, Resultado, Pedida)> = None;
    let mut dudadas = suya.dudadas.clone();
    let mut no_van: Vec<(String, Que)> = Vec::new();
    for (n, r, p) in elegidas {
        let x = campos::cotejar(&r, &p);
        if !r.descargable() {
            no_valen.push(format!("r{n}: that copy cannot be downloaded"));
        } else if let Some(c) = x.impide(&p) {
            no_valen.push(format!("r{n}: {}", campos::por_que_no(c, &r, &p)));
            no_van.extend(campos::que(c).map(|q| (hallado::nombre_de(s, &r), q)));
            if solo_falla_el_idioma(&r, &p) {
                en_otro.get_or_insert((n, r, p));
            }
        } else if es_otra_obra(s, &r, &p) && !dudadas.contains(&r.clave()) {
            // Solo se le pregunta una vez: si la vuelve a pedir sabiéndolo, es esa.
            actua("es_otra_obra", &r.hit.title);
            no_valen.push(format!(
                "r{n}: they named another work. If you still want that one, ask for the same row again"
            ));
            dudadas.push(r.clave());
        } else if x.calla(campos::Campo::Idioma) || x.casi() {
            sin_idioma.get_or_insert((n, r, p));
        } else {
            valen_estas.push((r, p, x));
        }
    }
    if let Some(suya) = &mut s.unico.en_marcha {
        no_van.retain(|x| !suya.no_van.contains(x));
        suya.no_van.extend(no_van);
    }
    if valen_estas.is_empty()
        && let Some((n, r, p)) = sin_idioma
    {
        return Err(Box::new((n, r, p)));
    }
    // Es la que quiere, y en ese idioma no ha salido: se dice en cuál está, y decide ella.
    if valen_estas.is_empty()
        && let Some((n, r, p)) = en_otro
        && let Some(dice) = ofrece_en_otro_idioma(s, n, r, &p)
    {
        return Ok(dice);
    }
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() && !no_valen.is_empty() {
        eprintln!("FRENA: {no_valen:?}");
    }
    // «Descárgame las temporadas»: la primera que elige él no las trae todas, y la app sabe cuáles faltan.
    if let Some((r, p, _)) = valen_estas.first()
        && p.temporada.is_none()
        && dice::pide_todo(&con_que_lo_pidio(s, p))
    {
        let todas = hallado::para_tener_la_serie(s, r);
        let p = p.clone();
        for otra in todas {
            let x = campos::cotejar(&otra, &p);
            let esta = valen_estas
                .iter()
                .any(|(r, _, _)| r.clave() == otra.clave());
            if !esta && x.impide(&p).is_none() && !x.casi() && !x.calla(campos::Campo::Idioma) {
                valen_estas.push((otra, p.clone(), x));
            }
        }
    }
    // Una petición de una cosa descarga una: las demás, solo si las ha pedido.
    let dicho = s
        .unico
        .en_marcha
        .as_ref()
        .map(|e| todo_lo_dicho(s, &e.de_antes, e.pregunta))
        .unwrap_or_default();
    let elegidas = valen_estas.len();
    let pedidas: Vec<Pedida> = valen_estas.iter().map(|(_, p, _)| p.clone()).collect();
    let valen_estas = campos::las_que_pide(&dicho, valen_estas.into_iter().zip(&pedidas).collect());
    let sobraban = valen_estas.len() < elegidas;
    let mut valen_estas = if cuantas_pide(&dicho) == Cuantas::Una {
        let filas = s.unico.en_marcha.as_ref().map(|e| e.filas.clone());
        let filas = filas.unwrap_or_default();
        let grupos = s.unico.en_marcha.as_ref().map(|e| e.grupos.clone());
        let grupos = grupos.unwrap_or_default();
        valen_estas
            .into_iter()
            .map(|(r, p, x)| la_normal_de_esas(r, p, x, &filas, &grupos, &dicho))
            .collect()
    } else {
        valen_estas
    };
    // Una temporada puede venir en varias copias: con una sola no la tendría entera.
    let grupos = s.unico.en_marcha.as_ref().map(|e| e.grupos.clone());
    let mut enteras: Vec<(Resultado, Pedida, campos::Cotejo)> = Vec::new();
    for (r, p, _) in &valen_estas {
        let suya = grupos.iter().flatten().rfind(|g| g.tiene(&r.clave()));
        let las_demas = suya.filter(|g| g.enteras.iter().any(|x| x.clave() == r.clave()));
        for otra in las_demas.iter().flat_map(|g| &g.enteras) {
            let x = campos::cotejar(otra, p);
            let ya = |v: &[(Resultado, Pedida, campos::Cotejo)]| {
                v.iter().any(|(o, ..)| o.clave() == otra.clave())
            };
            if x.impide(p).is_none() && !ya(&valen_estas) && !ya(&enteras) {
                enteras.push((otra.clone(), p.clone(), x));
            }
        }
    }
    valen_estas.extend(enteras);
    // De cada cosa, una copia: la primera que valga.
    let mut puestas = s
        .unico
        .en_marcha
        .as_ref()
        .map(|e| e.puestas.clone())
        .unwrap_or_default();
    let mut valen: Vec<(Resultado, Option<String>)> = Vec::new();
    let mut ya_estaba = false;
    for (r, p, x) in &valen_estas {
        let (obra, esta) = de_cual_es(r, p);
        if puestas.contains(&obra) || puestas.contains(&esta) {
            ya_estaba = true;
            continue;
        }
        puestas.push(esta);
        valen.push((r.clone(), campos::lo_que_no_consta(x)));
    }
    if valen.is_empty() && ya_estaba {
        return Ok("That one is already downloading. If they want the next one, it is a different work: search for it by its title.".to_owned());
    }
    if valen.is_empty() {
        if let Some(suya) = &mut s.unico.en_marcha {
            suya.negadas += 1;
            suya.dudadas = dudadas;
        }
        return Ok(format!(
            "Not downloaded. {}. Choose the row that is, search again, or tell them.",
            no_valen.join("; ")
        ));
    }
    let nuevas: Vec<Resultado> = valen
        .iter()
        .map(|(r, _)| r)
        .filter(|r| s.descarga_de(r).is_none() && !s.altas.contains_key(&r.clave()))
        .cloned()
        .collect();
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.recibo = true;
    }
    if pregunta_por_el_tamano(s, &nuevas) {
        s.pensando = true;
        if let Some(suya) = &mut s.unico.en_marcha {
            (suya.preguntado, suya.lo_ha_dicho_la_app) = (true, true);
        }
        return Ok("Not downloaded yet: it takes more than half of the free space, and the app has just told them and asked. Write nothing.".to_owned());
    }
    if !nuevas.is_empty() {
        hallado::descargar_aparte(s, &nuevas);
        s.pensando = true;
        // No cabe, o su fuente no la da: ya lo ha dicho la app.
        let empieza = s.mensajes.last().is_some_and(|m| m.para_bajar.is_some());
        if !empieza {
            return Ok(
                "It has not started, and the app has just told them why. Write nothing.".to_owned(),
            );
        }
        // Lo que había pedido y no consta se dice en la misma frase.
        let calla = valen.iter().find_map(|(_, calla)| calla.clone());
        if let Some(calla) = calla
            && let Some(m) = s.mensajes.last_mut()
        {
            m.texto = format!("{} {calla}", m.texto);
            m.sabido = Some(calla);
        }
    }
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.descarga = true;
        suya.puestas = puestas;
    }
    let mas = if sobraban {
        " Only that one: they did not ask for several."
    } else {
        ""
    };
    Ok(format!(
        "Downloading. The app has already told them what, with its language and quality: do not repeat it.{mas}"
    ))
}

/// En qué idioma está, con su código, si lo dice la fuente.
fn su_idioma(r: &Resultado) -> Option<String> {
    match r.hit.idioma {
        Idioma::Ingles => Some("en".to_owned()),
        Idioma::Castellano => Some("es".to_owned()),
        Idioma::Otro => r.hit.procedencia.lengua.map(str::to_owned),
        _ => None,
    }
}

/// Pide un idioma y solo la hay en otro. Si ya se ha buscado en el suyo, se le pregunta, una vez. Nada, si aún hay que buscarla o no consta en
/// cuál está.
fn ofrece_en_otro_idioma(s: &mut State, n: usize, r: Resultado, p: &Pedida) -> Option<String> {
    let esta = su_idioma(&r)?;
    let pide = p.idioma.clone()?;
    let suya = s.unico.en_marcha.as_mut()?;
    if suya.preguntado {
        return Some("They have already been asked: wait for their answer.".to_owned());
    }
    let misma = |q: &Pedida| formato::llano(&q.titulo) == formato::llano(&p.titulo);
    let hay_una = suya
        .filas
        .iter()
        .find(|(o, q)| misma(q) && o.descargable() && cumple(o, p));
    if hay_una.is_some() {
        return None;
    }
    let mut buscadas = suya.filas.iter().filter(|(_, q)| misma(q));
    if !buscadas.any(|(_, q)| q.idioma.as_deref() == Some(pide.as_str())) {
        return Some(format!(
            "Not downloaded. r{n} is in another language. Search for the same work again with idioma={pide}."
        ));
    }
    (suya.preguntado, suya.recibo) = (true, true);
    let texto = tf!(
        "«{}» está {}: {} no ha salido. ¿La descargo?",
        crate::obra::de_tarjeta(s, &r),
        crate::consultor::en_que_idioma(&esta),
        crate::consultor::en_que_idioma(&pide)
    );
    s.mensajes.push(Mensaje {
        resultados: vec![r],
        para_bajar: Some(hallado::ParaBajar::Ofrece),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    Some("Not downloaded: it is in another language, and the app has just asked them whether they want it. Write nothing.".to_owned())
}

/// De un programa del que han salido varias versiones, la normal de este Mac en lugar de la que se había elegido.
fn la_normal_de_esas(
    r: Resultado,
    p: Pedida,
    x: campos::Cotejo,
    filas: &[(Resultado, Pedida)],
    grupos: &[Grupo],
    dicho: &str,
) -> (Resultado, Pedida, campos::Cotejo) {
    if !crate::aqui::es_programa(&r) || r.proyecto.is_some() {
        return (r, p, x);
    }
    let titulo = formato::llano(p.titulo.trim());
    let suyas = filas
        .iter()
        .filter(|(_, q)| formato::llano(q.titulo.trim()) == titulo)
        .flat_map(|(o, _)| {
            let clave = o.clave();
            let copias = grupos.iter().filter(move |g| g.tiene(&clave));
            std::iter::once(o).chain(copias.flat_map(|g| &g.sirven))
        });
    let mut suyas: Vec<&Resultado> = suyas.filter(|o| o.descargable() && vale(o, &p)).collect();
    suyas.push(&r);
    match campos::la_normal(&suyas, dicho).cloned() {
        Some(otra) if otra.clave() != r.clave() => {
            let x = campos::cotejar(&otra, &p);
            (otra, p, x)
        }
        _ => (r, p, x),
    }
}

/// Si se lleva más de la mitad de lo que queda libre, se dice antes y se pregunta. Dice si ha preguntado.
pub(crate) fn pregunta_por_el_tamano(s: &mut State, suyas: &[Resultado]) -> bool {
    let ocupan: u64 = suyas.iter().filter_map(|r| r.hit.size).sum();
    let libre = crate::sitio::libre(s, None);
    if suyas.is_empty() || libre.is_none_or(|l| ocupan <= l / 2) {
        return false;
    }
    let nombres: Vec<String> = suyas
        .iter()
        .take(3)
        .map(|r| tf!("«{}»", hallado::nombre_de(s, r)))
        .collect();
    let nombres = formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>());
    let ocupan = formato::tamano(ocupan);
    let libre = formato::tamano(libre.unwrap_or_default());
    let texto = if suyas.len() == 1 {
        tf!("{nombres} ocupa {ocupan}, y quedan {libre} libres. ¿La descargo?")
    } else {
        tf!("{nombres} ocupan {ocupan}, y quedan {libre} libres. ¿Las descargo?")
    };
    s.pensando = false;
    s.mensajes.push(Mensaje {
        resultados: suyas.to_vec(),
        para_bajar: Some(hallado::ParaBajar::Ofrece),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    true
}

/// La obra, y la obra con su parte: de cada cosa se descarga una copia.
fn de_cual_es(r: &Resultado, p: &Pedida) -> (String, String) {
    // De un disco, la de 5.1 y la del vinilo son dos copias del mismo.
    let suyo = format!(" {} ", nombre_llano(&p.titulo).join(" "));
    let es_el_disco = r.hit.category == Category::Music
        && format!(" {} ", nombre_llano(&r.hit.title).join(" ")).contains(&suyo);
    let obra = if es_el_disco {
        formato::llano(&p.titulo)
    } else {
        formato::llano(&obra_de(r, p))
    };
    let parte = r.ficha.capitulo.as_deref().unwrap_or_default();
    let esta = format!("{obra} {parte}").trim().to_owned();
    (obra, esta)
}

/// Lo que ya se ha puesto: «y la siguiente también» no es otra copia de la de antes.
fn lo_ya_puesto(s: &State, pregunta: usize, filas: &[(Resultado, Pedida)]) -> Vec<String> {
    if !es_lo_que_faltaba(&s.mensajes[pregunta].texto) {
        return Vec::new();
    }
    let ultimas = s.mensajes[..pregunta].iter().rev();
    let claves = ultimas.into_iter().find_map(|m| match &m.para_bajar {
        Some(hallado::ParaBajar::Bajadas(claves)) => Some(claves),
        _ => None,
    });
    let suya = |c: &String| {
        let (r, p) = filas.iter().find(|(r, _)| r.clave() == *c)?;
        Some(de_cual_es(r, p).1)
    };
    claves.into_iter().flatten().filter_map(suya).collect()
}

/// Ha elegido y no ha dicho que se descargue: «vale, los dos primeros capítulos». Se enseña y se le pregunta, una vez. Si acaba de pedir
/// que se busque algo, no ha elegido nada.
fn ofrece(s: &mut State, elegidas: &[(usize, Resultado, Pedida)], capitulos: &[u32]) -> String {
    const NO: &str = "They have not asked to download it.";
    let Some(suya) = &s.unico.en_marcha else {
        return NO.to_owned();
    };
    let dicho = &s.mensajes[suya.pregunta].texto;
    let elige = !suya.ha_buscado
        && !suya.preguntado
        && !suya.veia.is_empty()
        && !dicho.contains(['?', '¿', '？'])
        && !no_encarga_nada(dicho)
        && !dice::rechaza_lo_hecho(dicho);
    let valen: Vec<Resultado> = elegidas
        .iter()
        .filter(|(_, r, p)| r.descargable() && vale(r, p))
        .map(|(_, r, _)| r.clone())
        .collect();
    if !elige || valen.is_empty() {
        return NO.to_owned();
    }
    let texto = if capitulos.is_empty() {
        let nombres: Vec<String> = valen
            .iter()
            .map(|r| tf!("«{}»", hallado::nombre_de(s, r)))
            .collect();
        let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
        tf!("{}. ¿Lo descargo?", formato::enumerar(&nombres))
    } else {
        let Some((obra, temporada)) = de_que_temporada(s, &valen[0]) else {
            return NO.to_owned();
        };
        s.unico.ofrecidos = Some(Ofrecidos {
            mensaje: s.mensajes.len(),
            obra: obra.clone(),
            temporada,
            capitulos: capitulos.to_vec(),
        });
        como_se_dicen(&obra, temporada, capitulos, true)
    };
    let resultados = if capitulos.is_empty() {
        valen
    } else {
        Vec::new()
    };
    // Con los episodios no hay una tarjeta que pulsar: se contesta con un botón.
    let opciones = match capitulos.len() {
        0 => Vec::new(),
        1 => vec![t!("Descárgalo").to_owned()],
        _ => vec![t!("Descárgalos").to_owned()],
    };
    s.mensajes.push(Mensaje {
        resultados,
        opciones,
        para_bajar: capitulos.is_empty().then_some(hallado::ParaBajar::Ofrece),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    if let Some(suya) = &mut s.unico.en_marcha {
        (suya.recibo, suya.preguntado) = (true, true);
    }
    "Not downloaded: they chose it and have not said to download it, so the app has just asked them. Write nothing.".to_owned()
}

/// Los episodios por los que se le ha preguntado, hasta que contesta.
#[derive(Clone, Debug)]
struct Ofrecidos {
    mensaje: usize,
    obra: std::sync::Arc<crate::entera::ObraEntera>,
    temporada: u32,
    capitulos: Vec<u32>,
}

/// «Sí», detrás de «¿Descargo los episodios 1 y 2…?». Dice si era eso.
pub(crate) fn acepta_los_capitulos(s: &mut State, i: usize) -> bool {
    let Some(o) = s.unico.ofrecidos.take().filter(|o| o.mensaje + 1 == i) else {
        return false;
    };
    let dicho = &s.mensajes[i].texto;
    if !undaload_brain::acciones::es_si(dicho) && !pide_tenerla(dicho) {
        return false;
    }
    s.pensando = false;
    pon_capitulos(s, &o.obra, o.temporada, &o.capitulos);
    true
}

fn como_se_dicen(
    obra: &crate::entera::ObraEntera,
    temporada: u32,
    capitulos: &[u32],
    pregunta: bool,
) -> String {
    let cuales = crate::entera::tramos(capitulos.iter().copied());
    let titulo = &obra.orden.titulo;
    match (capitulos.len() == 1, pregunta) {
        (true, true) => {
            tf!("El episodio {cuales} de la temporada {temporada} de «{titulo}». ¿Lo descargo?")
        }
        (true, false) => {
            tf!("Descargo el episodio {cuales} de la temporada {temporada} de «{titulo}».")
        }
        (false, true) => {
            tf!("Los episodios {cuales} de la temporada {temporada} de «{titulo}». ¿Los descargo?")
        }
        (false, false) => {
            tf!("Descargo los episodios {cuales} de la temporada {temporada} de «{titulo}».")
        }
    }
}

fn de_que_temporada(
    s: &State,
    r: &Resultado,
) -> Option<(std::sync::Arc<crate::entera::ObraEntera>, u32)> {
    let clave = r.clave();
    let grupos = &s.unico.en_marcha.as_ref()?.grupos;
    grupos.iter().rfind(|g| g.tiene(&clave))?.de.clone()
}

/// Los pone y lo dice.
pub(crate) fn pon_capitulos(
    s: &mut State,
    obra: &std::sync::Arc<crate::entera::ObraEntera>,
    temporada: u32,
    capitulos: &[u32],
) {
    // Si su paquete ya estaba, deshacer se llevaría lo que ya tenía de él.
    let vista = s.enteras.de(obra.busqueda);
    let suya = obra.temporadas().find(|t| t.numero == temporada);
    let sueltos = suya.and_then(|t| Some(t.por_episodio(obra.lengua_de(t, &vista)?)));
    let sueltos = sueltos.unwrap_or_default();
    let copias = capitulos
        .iter()
        .filter_map(|n| obra.copias.get(sueltos.get(n)?.0));
    let mut nuevas: Vec<String> = copias
        .filter(|r| s.descarga_de(r).is_none())
        .map(Resultado::clave)
        .collect();
    nuevas.dedup();
    for n in capitulos {
        crate::entera::bajar_episodio(s, obra, temporada, *n);
    }
    let texto = como_se_dicen(obra, temporada, capitulos, false);
    s.mensajes.push(Mensaje {
        para_bajar: Some(hallado::ParaBajar::Bajadas(nuevas)),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
}

/// Solo esos episodios de la temporada que ha elegido el modelo.
fn descarga_capitulos(
    s: &mut State,
    elegidas: &[(usize, Resultado, Pedida)],
    capitulos: &[u32],
) -> String {
    let (n, r, p) = &elegidas[0];
    if let Some(c) = campos::cotejar(r, p).impide(p) {
        return format!("Not downloaded. r{n}: {}.", campos::por_que_no(c, r, p));
    }
    let Some((obra, temporada)) = de_que_temporada(s, r) else {
        return format!("r{n} is not a season: download it whole, without capitulos.");
    };
    let vista = s.enteras.de(obra.busqueda);
    let suya = obra.temporadas().find(|t| t.numero == temporada);
    let hay = suya.and_then(|t| Some(t.por_episodio(obra.lengua_de(t, &vista)?)));
    let hay = hay.unwrap_or_default();
    let (valen, faltan): (Vec<u32>, Vec<u32>) = capitulos.iter().partition(|n| hay.contains_key(n));
    if valen.is_empty() {
        return format!("None of those episodes of season {temporada} has come out.");
    }
    pon_capitulos(s, &obra, temporada, &valen);
    if !faltan.is_empty() {
        let cuales = crate::entera::tramos(faltan);
        if let Some(m) = s.mensajes.last_mut() {
            m.texto = format!(
                "{} {}",
                m.texto,
                tf!("De los que pides, no ha salido el {cuales}.")
            );
        }
    }
    s.pensando = true;
    if let Some(suya) = &mut s.unico.en_marcha {
        (suya.recibo, suya.descarga, suya.lo_ha_dicho_la_app) = (true, true, true);
    }
    "Downloading those episodes, and the app has told them. Write nothing.".to_owned()
}

/// En qué queda pedir que se descargue algo.
enum AlDescargar {
    Dice(String),
    /// Hay que mirar antes en qué idioma está esa fila.
    Mira(usize, String),
}

/// Las descarga. Si para saber si es la que pide hay que mirar dentro, se mira antes de contestar.
fn baja_o_mira(s: &mut State, pide: Pide, responde: oneshot::Sender<String>) {
    /// Lo que se espera a que alguien diga qué trae.
    const ESPERA: Duration = Duration::from_secs(12);
    let (n, enlace) = match baja(s, &pide) {
        AlDescargar::Dice(dice) => {
            let _ = responde.send(dice);
            return;
        }
        AlDescargar::Mira(n, enlace) => (n, enlace),
    };
    let (vez, buzon, motores) = (s.unico.vez, s.entorno.buzon(), s.entorno.motores());
    s.entorno.lanzar_cortable(async move {
        let trae = tokio::time::timeout(ESPERA, motores.nombres_de_lo_que_trae(&enlace)).await;
        let nombres = trae.ok().and_then(Result::ok).unwrap_or_default();
        let suyo = idioma_de_los_archivos(&nombres);
        buzon.enviar(Evento::Unico(
            vez,
            Box::new(Noticia::Idioma(n, suyo, pide, responde)),
        ));
    });
}

/// En qué idioma están, según cómo se llaman. Los subtítulos sueltos no dicen cómo se oye.
fn idioma_de_los_archivos(nombres: &[String]) -> Option<Idioma> {
    use undaload_sources::idioma::{Lengua, Voces};
    let de_subtitulos = |n: &&String| {
        let n = n.to_lowercase();
        ![".srt", ".ass", ".sub", ".idx", ".txt", ".nfo", ".jpg"]
            .iter()
            .any(|e| n.ends_with(e))
    };
    nombres.iter().filter(de_subtitulos).find_map(|n| {
        match Voces::leer(n, Idioma::NoDice).lengua() {
            Lengua::Castellano | Lengua::CastellanoYLatino | Lengua::Espanol => {
                Some(Idioma::Castellano)
            }
            Lengua::Latino => Some(Idioma::Latino),
            Lengua::Subtitulada => Some(Idioma::Vose),
            _ => None,
        }
    })
}

/// Pide un idioma y esa copia no dice en cuál está. Si hay otra que lo diga, es esa; si aún no se ha buscado en ese idioma, se busca; y si
/// aun así no consta, se le pregunta a ella, una vez.
fn sin_que_conste_el_idioma(s: &mut State, n: usize, r: Resultado, p: &Pedida) -> AlDescargar {
    let Some(suya) = &mut s.unico.en_marcha else {
        return AlDescargar::Dice(String::new());
    };
    if suya.preguntado {
        return AlDescargar::Dice(
            "They have already been asked: wait for their answer.".to_owned(),
        );
    }
    let idioma = p.idioma.clone().unwrap_or_default();
    let misma = |q: &Pedida| formato::llano(&q.titulo) == formato::llano(&p.titulo);
    let lo_dice = suya.filas.iter().position(|(otra, q)| {
        misma(q) && otra.descargable() && {
            let x = campos::cotejar(otra, p);
            x.impide(p).is_none() && !x.casi() && !x.calla(campos::Campo::Idioma)
        }
    });
    if let Some(m) = lo_dice {
        return AlDescargar::Dice(format!(
            "Not downloaded. r{n} does not say its language, and r{} does: download that one.",
            m + 1
        ));
    }
    let buscada = suya
        .filas
        .iter()
        .any(|(_, q)| misma(q) && q.idioma.as_deref() == Some(idioma.as_str()));
    if !buscada {
        return AlDescargar::Dice(format!(
            "Not downloaded. r{n} does not say its language. Search for the same work again with idioma={idioma}."
        ));
    }
    // Antes de preguntar, lo que se pueda averiguar: cómo se llaman los archivos que trae.
    if idioma.starts_with("es")
        && !suya.miradas.contains(&(n - 1))
        && !campos::cotejar(&r, p).casi()
        && let Some(enlace) = r.hit.magnet.clone()
    {
        return AlDescargar::Mira(n - 1, enlace);
    }
    // Solo la hay en el español de América: se dice, y decide ella. Mejor esa que una que no dice en cuál está.
    let latina = |r: &Resultado| r.descargable() && campos::cotejar(r, p).casi();
    let latina = std::iter::once(&r)
        .chain(suya.filas.iter().filter(|(_, q)| misma(q)).map(|(o, _)| o))
        .find(|o| latina(o))
        .cloned();
    if let Some(r) = latina {
        (suya.preguntado, suya.recibo) = (true, true);
        let texto = tf!(
            "«{}» solo está en español latino: en castellano no ha salido. ¿La descargo?",
            crate::obra::de_tarjeta(s, &r)
        );
        s.mensajes.push(Mensaje {
            resultados: vec![r],
            para_bajar: Some(hallado::ParaBajar::Ofrece),
            ..Mensaje::nuevo(Rol::Asistente, texto)
        });
        return AlDescargar::Dice("Not downloaded: it is only in Latin American Spanish, and the app has just asked them whether they want it. Write nothing.".to_owned());
    }
    (suya.preguntado, suya.recibo) = (true, true);
    let texto = tf!(
        "De «{}» ninguna copia dice que esté {}. ¿La quieres igualmente?",
        hallado::nombre_de(s, &r),
        crate::consultor::en_que_idioma(&idioma)
    );
    s.mensajes.push(Mensaje {
        resultados: vec![r],
        para_bajar: Some(hallado::ParaBajar::Ofrece),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    AlDescargar::Dice("Not downloaded: no copy says its language, and the app has just asked them whether they want this one. Write nothing.".to_owned())
}

/// «Y las otras dos», «and the second one»: corto, sin preguntar nada y sin decir qué se hace, que es lo mismo que antes.
fn es_lo_que_faltaba(dicho: &str) -> bool {
    let llano = formato::llano(dicho);
    // «Y otra de una marea muy alta»: otra más, con cómo es.
    let otra = ["y otra ", "y otro ", "and another "]
        .iter()
        .any(|p| llano.starts_with(p));
    let largo = if otra { 14 } else { 6 };
    let sigue = ["y ", "and "].iter().any(|p| llano.starts_with(p))
        || ["还有", "和", "以及"].iter().any(|p| dicho.starts_with(p));
    let pregunta = dicho.contains(['?', '¿', '？']);
    let mira = [
        "busca", "ensena", "muestra", "search", "find", "show", "搜索",
    ]
    .iter()
    .any(|p| llano.contains(p));
    sigue && !pregunta && !mira && llano.split_whitespace().count() <= largo
}

/// ¿Encarga ella que se descargue, con ese mensaje? También «y las otras dos», detrás de «descárgame la primera». Es el permiso: no sale de
/// ningún otro sitio.
fn lo_encarga(s: &State, i: usize) -> bool {
    let pide = |d: &str| pide_tenerla(d) && !no_encarga_nada(d);
    let dicho = &s.mensajes[i].texto;
    let anterior = s.mensajes[..i].iter().rfind(|m| m.rol == Rol::Usuario);
    pide(dicho) || es_lo_que_faltaba(dicho) && anterior.is_some_and(|m| pide(&m.texto))
}

/// Pide tenerla, y no solo verla en una lista.
fn pide_tenerla(dicho: &str) -> bool {
    let lo_pide = dice::pide_descargar(dicho) && !dice::dice_que_no_se_descargue(dicho);
    lo_pide || dice::manda_descargar(dicho)
}

/// Quita lo último que se ha puesto a descargar en esta conversación, si ella dice que no era eso. Se puede deshacer.
fn quita(s: &mut State, pregunta: usize) -> String {
    let dicho = &s.mensajes[pregunta].texto;
    if !dice::rechaza_lo_hecho(dicho) {
        return "They have not said it is the wrong one.".to_owned();
    }
    let de_ahora = pregunta.saturating_sub(MEMORIA)..pregunta;
    let puesta = de_ahora.rev().find(|n| {
        matches!(
            s.mensajes[*n].para_bajar,
            Some(hallado::ParaBajar::Bajadas(_))
        )
    });
    let Some(n) = puesta else {
        return "Nothing you downloaded here can be removed.".to_owned();
    };
    hallado::quitar_por_equivocada(s, n);
    s.pensando = true;
    if let Some(suya) = &mut s.unico.en_marcha {
        suya.recibo = true;
    }
    "Removed, and the app has told them. Now find the right one.".to_owned()
}

/// Lo que hay en Descargas lo enseña la app. El modelo lee la lista por si con ella tiene que hacer algo más.
fn descargas(s: &mut State) -> String {
    let filas = crate::candado::filas(s);
    if filas.is_empty() {
        return "There is nothing in Downloads.".to_owned();
    }
    crate::turno::ensenar_lo_que_hay(s, filas);
    s.pensando = true;
    if let Some(suya) = &mut s.unico.en_marcha {
        (suya.recibo, suya.lo_ha_dicho_la_app) = (true, true);
    }
    let lista = suyas::lista(s).unwrap_or_default();
    format!("The app has just shown them this: do not repeat it.\n{lista}")
}

/// Decir y hacer son lo mismo. Si dice que ha hecho algo y no hay ningún recibo, o le han pedido descargar y no se descarga nada, se le
/// devuelve: una vez.
fn lo_que_dice_y_no_ha_pasado(s: &mut State, texto: &str) -> String {
    let Some(suya) = &mut s.unico.en_marcha else {
        return String::new();
    };
    if suya.recibo || suya.corregida {
        return String::new();
    }
    let lo_da_por_hecho = undaload_brain::salida::da_algo_por_hecho(texto);
    let hay = suya.filas.len() > suya.de_antes_filas || !suya.veia.is_empty();
    let falta = if lo_da_por_hecho {
        "Nothing has been downloaded, removed or changed in this turn. Call the tool that does it, or tell them how it really is."
    } else if suya.quiere_descargar && hay {
        "They asked to download and nothing is downloading. If one of the rows is what they asked for, call bajar with it, also when a row is the work and only does not say its language: the app looks inside it or asks them. If none is the work, tell them so."
    } else {
        return String::new();
    };
    suya.corregida = true;
    falta.to_owned()
}

/// Ha terminado: lo que dice se lee si consta, y si no, vale lo que ya se enseña.
fn acaba(s: &mut State, pregunta: usize, fin: Result<String, ChatError>) {
    let Some(suya) = s.unico.en_marcha.take() else {
        return;
    };
    s.pensando = false;
    seguidas::quitar_el_aviso(s);
    let texto = match fin {
        Ok(texto) => texto,
        Err(e) => {
            let que = tf!("{} Mientras, puedes buscar tú en Buscar.", e.message());
            s.mensajes.push(Mensaje::nuevo(Rol::Fallo, que));
            return;
        }
    };
    let (texto, senaladas) = con_su_nombre(&texto, &suya.filas);
    let leido: Vec<String> = suya.filas.iter().map(|(_, p)| p.titulo.clone()).collect();
    let leido: Vec<&str> = leido.iter().map(String::as_str).collect();
    if std::env::var_os("UNDALOAD_VER_MODELO").is_some() {
        eprintln!("MODELO DICE: {texto}");
    }
    let hay_mas = s.mensajes[pregunta + 1..]
        .iter()
        .any(|m| m.busqueda.is_some() || m.consejo.is_some());
    let ensena = hay_mas || s.mensajes[pregunta + 1..].iter().any(hallado::tiene_algo);
    // Con las tarjetas delante basta con lo que las acompaña: ni una lista de lo mismo, ni preguntar si la descarga.
    let texto = if ensena { lo_primero(&texto) } else { texto };
    // De lo que se ha hecho ya habla la app, con su recibo. Que lo diga él sobra; y sin recibo, es mentira.
    let vale = lo_que_se_lee(s, &texto, &leido, false);
    let hay_tarjetas = s.mensajes[pregunta + 1..].iter().any(hallado::tiene_algo);
    // Si ha preguntado algo, lo que contesta se lee entero.
    let pregunta_algo = undaload_brain::turno::solo_pregunta(&s.mensajes[pregunta].texto)
        && !undaload_brain::turno::pregunta_el_nombre(&s.mensajes[pregunta].texto);
    let vale = if hay_tarjetas && !pregunta_algo {
        let queda = sin_lo_que_se_ve(&vale);
        if queda != vale.trim() {
            actua("sin_lo_que_se_ve", &format!("{vale} -> {queda}"));
        }
        queda
    } else {
        vale
    };
    // Con las tarjetas delante, mejor nada que una frase en un idioma que no es el suyo.
    let ajena = hay_tarjetas
        && !fuera("otro_idioma")
        && undaload_brain::lengua::no_es_la_suya(&vale, &s.mensajes[pregunta].texto);
    if ajena {
        actua("otro_idioma", &vale);
    }
    let vale = if ajena { String::new() } else { vale };
    // Tal cual, ya se lee arriba: «It. Es esta.», y otra vez «It.».
    let ya_se_lee = || {
        let mut suyos = s.mensajes[pregunta + 1..].iter();
        suyos.any(|m| m.texto.contains(vale.trim()))
    };
    let sobra = !hay_tarjetas && !pregunta_algo && habla_de_tarjetas(&vale)
        || ya_se_lee()
        || suya.preguntado
        || suya.lo_ha_dicho_la_app;
    if sobra && !vale.trim().is_empty() {
        actua("habla_de_tarjetas", &vale);
    }
    // «Descarga los dos», y solo se ha descargado uno: cuál no, y por qué, lo dice la app.
    let falta = lo_que_no_se_descarga(s, &suya);
    let vale = match falta {
        Some(falta) => falta,
        None if sobra => String::new(),
        None => vale,
    };
    let vale = vale.trim();
    if !vale.is_empty() {
        // «La segunda temporada», «la primera»: si contesta hablando, la que ha elegido va debajo, con su botón.
        let elegida = if ensena {
            Vec::new()
        } else if !senaladas.is_empty() {
            senaladas
        } else {
            let cual = la_que_elige(&s.mensajes[pregunta].texto, vale, &suya);
            if let Some(r) = cual.first() {
                actua("la_que_elige", &r.hit.title);
            }
            cual
        };
        // La ha elegido y no ha dicho que se descargue: se le pregunta.
        let ofrece = crate::turno::solo_la_elige(&s.mensajes[pregunta].texto)
            && elegida.iter().any(Resultado::descargable)
            && !vale.contains(['?', '？']);
        let texto = if ofrece {
            tf!("{} ¿La descargo?", vale)
        } else {
            vale.to_owned()
        };
        s.mensajes.push(Mensaje {
            resultados: elegida,
            para_bajar: ofrece.then_some(hallado::ParaBajar::Ofrece),
            ..Mensaje::nuevo(Rol::Asistente, texto)
        });
    } else if !ensena && !suya.recibo {
        // «Descárgala», con varias delante y sin que se sepa cuál: se pregunta.
        let cual = (!suya.veia.is_empty() || suya.negadas > 0)
            && pide_tenerla(&s.mensajes[pregunta].texto);
        let texto = if cual {
            t!("¿Cuál de las que ves? Dímelo por su nombre o por su puesto y la descargo.")
        } else {
            salida::sin_nada_que_decir()
        };
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
    }
    apuntar_el_hilo(s, suya);
}

/// Pidió varias y se han puesto menos: qué ha pasado con las demás.
fn lo_que_no_se_descarga(s: &State, suya: &EnMarcha) -> Option<String> {
    let cuantas = cuantas_dice(&s.mensajes[suya.pregunta].texto)?;
    if !suya.descarga
        || suya.lo_ha_dicho_la_app
        || suya.puestas.len() - suya.de_antes_puestas >= cuantas
    {
        return None;
    }
    let no_van: Vec<String> = suya
        .no_van
        .iter()
        .map(|(nombre, por)| tf!("«{}» no la descargo: {}.", nombre, por.choca()))
        .collect();
    Some(if no_van.is_empty() {
        t!("Solo descargo esa: lo demás no ha salido.").to_owned()
    } else {
        no_van.join(" ")
    })
}

/// «Es la r8, de 2,4 GB»: ese número solo lo conoce el modelo. Se lee su título, y se sabe de cuál habla.
fn con_su_nombre(texto: &str, filas: &[(Resultado, Pedida)]) -> (String, Vec<Resultado>) {
    const ARTICULOS: [&str; 6] = [" la", " el", " the", "La", "El", "The"];
    let (mut dice, mut suyas) = (String::new(), Vec::new());
    let mut anterior = ' ';
    let mut resto = texto;
    while let Some(c) = resto.chars().next() {
        let cifras = resto
            .strip_prefix('r')
            .map_or(0, |t| t.chars().take_while(char::is_ascii_digit).count());
        let detras = resto.get(1 + cifras..).and_then(|t| t.chars().next());
        let suelta =
            !anterior.is_ascii_alphanumeric() && detras.is_none_or(|d| !d.is_ascii_alphanumeric());
        let fila = (cifras > 0 && suelta)
            .then(|| resto[1..=cifras].parse::<usize>().ok())
            .flatten()
            .and_then(|n| filas.get(n.checked_sub(1)?));
        if let Some((r, p)) = fila {
            let sin_espacio = dice.trim_end().len();
            if let Some(a) = ARTICULOS
                .iter()
                .find(|a| dice[..sin_espacio].ends_with(**a))
            {
                dice.truncate(sin_espacio - a.trim_start().len());
            }
            dice.push_str(&tf!("«{}»", obra_de(r, p)));
            if !suyas.iter().any(|x: &Resultado| x.clave() == r.clave()) {
                suyas.push(r.clone());
            }
            resto = &resto[1 + cifras..];
            anterior = '0';
            continue;
        }
        dice.push(c);
        anterior = c;
        resto = &resto[c.len_utf8()..];
    }
    (dice, suyas)
}

/// De lo que ya veía al preguntar, la que señala: la que nombra el modelo al contestar, o la que ha pedido ella por lo que la distingue o por
/// su puesto. «La segunda temporada», «la serie», «la de 1990».
fn la_que_elige(dicho: &str, contesta: &str, suya: &EnMarcha) -> Vec<Resultado> {
    if fuera("la_que_elige") {
        return Vec::new();
    }
    let mut vistas: Vec<&(Resultado, Pedida)> = suya.delante().collect();
    let llano = format!(" {} ", nombre_llano(contesta).join(" "));
    let la_nombra = |(_, p): &&(Resultado, Pedida)| {
        let titulo = nombre_llano(&p.titulo).join(" ");
        !titulo.is_empty() && llano.contains(&format!(" {titulo} "))
    };
    // Si de varias nombra una, es de esa de la que se habla desde ahora.
    let nombradas: Vec<_> = vistas.iter().copied().filter(la_nombra).collect();
    let nombra_una = !nombradas.is_empty() && nombradas.len() < vistas.len();
    if nombra_una {
        vistas = nombradas;
    }
    let vistas: Vec<&Resultado> = vistas.into_iter().map(|(r, _)| r).collect();
    let mut pide = Pedida::default();
    pide.completar(dicho);
    // «Pa mac», con dos que lo son: no ha elegido ninguna.
    pide.sistema = None;
    let cual = campos::la_que_cumple(&vistas, &pide);
    // «La antigua», y él contesta «la de 1990»: si solo una es de ese año, es esa.
    let por_su_ano = || {
        let dice = nombre_llano(contesta);
        let suyas = vistas.iter().filter(|r| {
            let ano = r.ficha.año.map(|a| a.to_string());
            ano.is_some_and(|a| dice.contains(&a))
        });
        let suyas: Vec<&&Resultado> = suyas.collect();
        match suyas[..] {
            [una] => Some(*una),
            _ => None,
        }
    };
    let por_puesto = || {
        let n = undaload_brain::piezas_de_frase::puesto(dicho)?;
        vistas.get(n).copied()
    };
    let cual = match cual {
        Some(r) => Some(r),
        // Pide algo de ella y ninguna lo cumple: ni la primera ni ninguna.
        None if pide != Pedida::default() => None,
        None if nombra_una => vistas.first().copied(),
        None => por_su_ano().or_else(por_puesto),
    };
    cual.cloned().into_iter().collect()
}

/// De lo que ha escrito, lo que consta y sin nombres de dentro.
fn lo_que_se_lee(s: &State, texto: &str, leido: &[&str], descarga: bool) -> String {
    let vale = salida::lo_que_vale(s, texto, leido, descarga);
    undaload_brain::salida::sin_nombres_de_dentro(&vale)
        .trim()
        .to_owned()
}

/// El primer párrafo, sin listas.
fn lo_primero(texto: &str) -> String {
    let lista = |l: &str| l.starts_with(['-', '*', '•', '#', '|']) && !l.starts_with("**");
    let mut dice: Vec<&str> = Vec::new();
    for l in texto.trim().lines().map(str::trim) {
        if l.is_empty() || lista(l) {
            break;
        }
        dice.push(l);
    }
    dice.join(" ").trim_end_matches(':').to_owned()
}

/// «Está lista, con su botón»: sin ninguna tarjeta delante, no es verdad.
fn habla_de_tarjetas(texto: &str) -> bool {
    if fuera("habla_de_tarjetas") {
        return false;
    }
    let llano = formato::llano(texto);
    [
        "boton",
        "tarjeta",
        "lista para descargar",
        "button",
        "card",
        "ready to download",
    ]
    .iter()
    .any(|p| llano.contains(p))
        || ["按钮", "卡片"].iter().any(|p| texto.contains(p))
}

/// Con las tarjetas delante, ni que están, ni que se han encontrado, ni que se pueden descargar: ya se ve.
fn sin_lo_que_se_ve(texto: &str) -> String {
    if fuera("sin_lo_que_se_ve") {
        return texto.to_owned();
    }
    let ya_se_ve = |frase: &str| {
        let llano = formato::llano(frase);
        habla_de_tarjetas(frase)
            || [
                "busco ",
                "voy a buscar",
                "i'll search",
                "searching for",
                "aqui tienes",
                "aqui estan",
                "ya tienes",
                "ya te ",
                "te he buscado",
                "he encontrado",
                "encontre",
                "primera disponible",
                "opcion disponible",
                "opciones disponibles",
                "here is",
                "here are",
                "i found",
                "i've found",
                "you now have",
                "available option",
            ]
            .iter()
            .any(|p| llano.contains(p))
            || ["找到了", "为你找到", "正在搜索", "我来搜索"]
                .iter()
                .any(|p| frase.contains(p))
    };
    let quedan = sin_la_parte(texto, ya_se_ve);
    // Si de lo que decía solo queda un saludo, tampoco hace falta; un título, sí.
    let algo_mas = quedan.split_whitespace().count() > 5
        || quedan.len() == texto.len()
        || quedan.contains(['«', '“', '《']);
    if algo_mas {
        quedan.trim().to_owned()
    } else {
        String::new()
    }
}

/// Quita de lo que dice lo que no vale. De una frase que empieza bien se queda el principio: «Es «It», aunque en las tarjetas…».
fn sin_la_parte(texto: &str, mala: impl Fn(&str) -> bool) -> String {
    let mut queda = String::new();
    for frase in texto.split_inclusive(['.', '!', '?', '。', '！', '？', ';']) {
        if !mala(frase) {
            queda.push_str(frase);
            continue;
        }
        let trozos = frase.split_inclusive([',', '，']);
        let bien: String = trozos.take_while(|t| !mala(t)).collect();
        let bien = bien.trim_end_matches([',', '，', ' ']);
        if !bien.trim().is_empty() && bien.len() < frase.len() {
            queda.push_str(bien);
            queda.push('.');
        }
    }
    queda
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::SourceKind;

    use super::*;

    fn pedida(json: &str) -> Pedida {
        serde_json::from_str(json).expect("una búsqueda")
    }

    /// Lo que se dejaba de leer entero por acabar hablando de las tarjetas: el nombre que se preguntaba iba delante.
    #[test]
    fn de_una_frase_que_empieza_bien_se_queda_el_principio() {
        for (dice, queda) in [
            (
                "«It», de Stephen King, aunque en las tarjetas solo aparecen las películas.",
                "«It», de Stephen King.",
            ),
            ("Aquí tienes las tarjetas, elige una.", ""),
            ("Ya las tienes en tarjetas.", ""),
        ] {
            assert_eq!(sin_lo_que_se_ve(dice), queda);
        }
    }
    /// «Es la r8, de 2,4 GB»: el número es cosa del modelo.
    #[test]
    fn los_numeros_de_las_filas_se_leen_por_su_titulo() {
        let fila = |t: &str| {
            let r = crate::escenas::resultado(t, SourceKind::DE_MUESTRA, Category::Movies, 2, 9);
            let p = Pedida {
                titulo: t.to_owned(),
                ..Pedida::default()
            };
            (r, p)
        };
        let filas = [fila("Marea Baja"), fila("La Niebla")];
        let lee = |t: &str| con_su_nombre(t, &filas);
        let (dice, suyas) = lee("Es la r2, de 2,4 GB.");
        assert_eq!(dice, "Es «La Niebla», de 2,4 GB.");
        assert_eq!(suyas.len(), 1);
        assert_eq!(
            lee("Solo r1 está en castellano.").0,
            "Solo «Marea Baja» está en castellano."
        );
        for igual in [
            "Va en mp3 y dura r9 minutos.",
            "El Dr2 y la r2d2.",
            "《雾》是这个。",
        ] {
            assert_eq!(lee(igual).0, igual);
        }
    }
    /// Lo que pasó: a «bájala en español» elegía «Heart Of The Beast», porque se le enseñaba con el nombre de «It».
    #[test]
    fn cada_fila_lleva_su_nombre_y_no_el_que_buscaba_el_modelo() {
        let de = |t: &str, c| crate::escenas::resultado(t, SourceKind::DE_MUESTRA, c, 2, 9);
        let it = pedida(r#"{"titulo":"It","traducido":"Eso","tipo":"pelicula"}"#);
        let otra = de(
            "Heart.Of.The.Beast.2026.2160p.iT.WEB-DL.DV.HDR10+.MULTi.LAT.FRE",
            Category::Movies,
        );
        assert_eq!(obra_de(&otra, &it), "heart of the beast");
        assert!(!se_llama_asi(&otra, &it));
        let suya = de("It.2017.1080p.BRRip.6CH.MkvCage", Category::Movies);
        assert_eq!(obra_de(&suya, &it), "It");
        let monk = pedida(r#"{"titulo":"Time Out","tipo":"musica","autor":"Thelonious Monk"}"#);
        let disco = de(
            "The Dave Brubeck Quartet - Time Out (1959) [FLAC]",
            Category::Music,
        );
        assert!(
            obra_de(&disco, &monk).contains("brubeck"),
            "{}",
            obra_de(&disco, &monk)
        );
    }
}

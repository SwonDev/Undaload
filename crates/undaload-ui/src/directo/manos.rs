//! Las herramientas del camino directo. Cada una hace lo que se le pide con lo que ya tiene la app, devuelve lo mismo que ve la persona y
//! lleva dentro lo que no se deja hacer.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use undaload_brain::acciones::{Accion, EnDescarga};
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::orden::{Asa, De};
use undaload_brain::agente::undine::Vista;
use undaload_brain::turno::Acto;
use undaload_sources::category::Category;
use undaload_sources::fichas::consta::Consta;
use undaload_sources::fichas::detalle::{Candidata, Detalle};
use undaload_sources::fichas::fila::{self, DeLaLista, Sabido};
use undaload_sources::publicacion::nombre_llano;

use super::averiguar::{self, nombradas};
use super::codigos;
use super::despues::Puesta;
use super::{Hace, Noticia, contesta, ha_consultado, ha_leido_ahora, quitar_lo_vacio, se_ha_hecho};
use crate::agente::suelta;
use crate::descarga;
use crate::dictamen::Dictamen;
use crate::entera::ObraEntera;
use crate::hallado::{self, ParaBajar};
use crate::runtime::Evento;
use crate::state::{Dialogo, EstadoPropuesta, Mensaje, Propuesta, Resultado, Rol, State};
use crate::unico::campos::{self, Campo};
use crate::unico::tarjeta::{self, Grupo};
use crate::unico::{self, Pedida, suyas};
use crate::{consejo, por_su_ficha, turno};

/// Lo que se espera a las fuentes con algo ya delante, y sin nada.
const CON_ALGO: Duration = Duration::from_secs(7);
const SIN_NADA: Duration = Duration::from_secs(32);
/// Lo que se espera a que el motor diga que ha parado, seguido o borrado.
const EL_MOTOR: Duration = Duration::from_secs(8);
/// Y a saber si una descarga empieza o falla nada más pedirla.
const EMPIEZA: Duration = Duration::from_secs(4);
/// Lo que se espera a que empiece la que va en lugar de otra: hasta entonces la otra no se toca.
const EMPIEZA_LA_NUEVA: Duration = Duration::from_secs(30);
/// Lo que se espera a su ficha cuando ya han contestado las fuentes.
const LA_FICHA: Duration = Duration::from_secs(9);
const LO_DE_CERCA: Duration = Duration::from_secs(9);
/// Y a sus fichas.
const LO_DE_SUS_FICHAS: Duration = Duration::from_secs(8);
/// Filas de una búsqueda, copias y episodios de una fila.
pub(super) const FILAS: usize = 8;
const COPIAS: usize = 12;
const EPISODIOS: usize = 40;

/// Algo que ha salido, con su número en toda la conversación: «r3» es la tercera.
#[derive(Clone, Debug)]
pub(super) struct Fila {
    /// Cómo se llama la obra, si es la que se pidió: el título de una copia lleva de todo.
    nombre: Option<String>,
    /// Lo que se descarga de ella: varias, si una temporada viene en trozos.
    copias: Vec<Resultado>,
    /// Con lo que la enseña la tarjeta.
    grupo: Option<Grupo>,
    /// Si es un episodio, de qué temporada y cuál: puede ir dentro de un paquete, y solo se baja él.
    episodio: Option<(Arc<ObraEntera>, u32, u32)>,
    pedida: Pedida,
}

/// Una llamada que espera a que pase algo en la app.
#[derive(Debug)]
pub(super) enum Espera {
    /// Que acabe la búsqueda de delante.
    Turno(Box<Pedida>),
    Busqueda(u64, Box<Pedida>),
    /// Que el motor haga lo que se le ha mandado con esas, y el mensaje que lo cuenta.
    Motor(Acto, usize, Vec<(String, String)>),
    /// Que empiece lo que se ha puesto a descargar: la fila y su clave. Y lo que no se ha puesto, con su porqué.
    Alta(Vec<(String, String)>, String),
    /// Lo mismo, y al empezar se quita esa otra, que es la que cambia: su número y cuál es.
    Cambio((String, String), (String, String)),
}

/// Lo que se lee mientras la hace: una línea que va cambiando.
pub(super) fn que_mira(l: &Llamada) -> String {
    let pide = serde_json::from_str::<serde_json::Value>(&l.argumentos).unwrap_or_default();
    let dice = |cual: &str| {
        let suyo = match &pide[cual] {
            serde_json::Value::Array(v) => v.first().and_then(|t| t.as_str()),
            otro => otro.as_str(),
        };
        suyas::corto(suyo.unwrap_or_default())
    };
    let titulo = dice("titulo");
    match l.nombre.as_str() {
        "buscar" if !titulo.is_empty() => tf!("Busco «{titulo}»"),
        "buscar" => tf!("Miro qué hay de {}", dice("tema")),
        "averiguar" => tf!("Compruebo «{}»", dice("que")),
        _ => String::new(),
    }
}

/// Hace lo que pide esa llamada.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Hace {
    // Lo que tarda ya se ve en su tarjeta o en su recibo.
    hacerlo(s, l).map_or_else(|| Hace::Luego(String::new()), Hace::Sabe)
}

/// Nada, si lo que hay que contarle llega después.
fn hacerlo(s: &mut State, l: &Llamada) -> Option<String> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Pide {
        id: String,
        ids: Vec<String>,
        varias: bool,
        otra_vez: bool,
        idioma: String,
        por_que: String,
        para_que: String,
        en_lugar_de: String,
        accion: String,
        que: String,
        dato: String,
        enlace: String,
        para: String,
        pasos: Vec<Paso>,
    }
    let Ok(p) = serde_json::from_str::<Pide>(&l.argumentos) else {
        return Some("The arguments are not valid JSON.".to_owned());
    };
    match l.nombre.as_str() {
        "plan" => Some(plan(s, &p.pasos)),
        "ver_mas" => ver_mas(s, &l.id, &p.id),
        "ensenar" => Some(ensenar(s, &p.ids)),
        "bajar" if !p.enlace.trim().is_empty() => Some(abrir_enlace(s, &p.enlace, &p.para)),
        "bajar" => {
            let como = ComoBajar {
                varias: p.varias,
                otra_vez: p.otra_vez,
                idioma: p.idioma.trim(),
                en_lugar_de: p.en_lugar_de.trim(),
                para_que: p.para_que.trim(),
            };
            bajar(s, &l.id, &p.ids, &como)
        }
        "descargas" => Some(lo_que_hay_en_descargas(s)),
        "con_descargas" => con_descargas(s, &l.id, &p.accion, &p.ids, &p.por_que),
        "averiguar" => {
            averiguar::averiguar(s, l.id.clone(), &p.que, &p.dato);
            None
        }
        otra => Some(format!(
            "There is not any tool called {otra}. Do not guess names: the tools you have are all in your list, and the rest come with abrir_grupo."
        )),
    }
}

/// Un paso de una tarea larga, con sus palabras.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Paso {
    que: String,
    hecho: bool,
}

/// Los pasos quedan a la vista, en un solo mensaje que se va poniendo al día.
fn plan(s: &mut State, pasos: &[Paso]) -> String {
    let lineas = pasos.iter().map(|p| {
        let marca = if p.hecho { "✓" } else { "○" };
        format!("{marca} {}", p.que)
    });
    let texto = lineas.collect::<Vec<_>>().join("\n");
    let suyo = s.directo.plan.filter(|i| *i < s.mensajes.len());
    let i = suyo.unwrap_or_else(|| {
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, ""));
        s.mensajes.len() - 1
    });
    s.mensajes[i].texto = texto;
    s.directo.plan = Some(i);
    "On their screen.".to_owned()
}

pub(super) const NADA_EN_DESCARGAS: &str = "In Downloads now: nothing.";

/// Lo que hay en Descargas. Se le dice siempre, aunque no haya nada: «para el disco ese» no es para descargar el que se ve.
pub(super) fn lo_que_hay_en_descargas(s: &mut State) -> String {
    let Some(lista) = suyas::lista(s) else {
        return NADA_EN_DESCARGAS.to_owned();
    };
    let suya = |linea: &str| {
        let n = linea.strip_prefix('d')?.split(" · ").next()?.parse().ok()?;
        Some(codigos::renglon(linea, &codigos::de_descarga(n), None))
    };
    let lista = lista
        .lines()
        .map(|l| suya(l).unwrap_or_else(|| l.to_owned()));
    let lista: Vec<String> = lista.collect();
    format!("In Downloads now:\n{}", lista.join("\n"))
}

/// Una sola va a todas las fuentes, en la búsqueda de siempre y con su tarjeta. Solo cabe una a la vez: las demás esperan.
pub(super) fn busca_una(s: &mut State, llamada: String, mut p: Pedida) {
    let busca = |(_, e, _): &(String, Espera, Instant)| matches!(e, Espera::Busqueda(..));
    if let Some(n) = s.directo.espera.iter().position(busca) {
        let otra = s.directo.espera[n].0.clone();
        let va = s.directo.va.as_ref();
        if va.is_some_and(|v| v.pide.iter().any(|(id, _)| *id == otra)) {
            let turno = Espera::Turno(Box::new(p));
            return s.directo.espera.push((llamada, turno, Instant::now()));
        }
        // La de una petición de antes deja su sitio a la de ahora.
        s.directo.espera.remove(n);
        contesta(s, &otra, "Left for another search.".to_owned());
    }
    let pregunta = s.directo.va.as_ref().map_or(0, |v| v.pregunta);
    quitar_lo_vacio(s, pregunta);
    let Some(id) = unico::lanza_una(s, &mut p, false) else {
        return contesta(s, &llamada, "That cannot be searched for.".to_owned());
    };
    pedir_la_ficha(s, id, &p);
    let espera = Espera::Busqueda(id, Box::new(p));
    s.directo.espera.push((llamada, espera, Instant::now()));
}

/// Lo que consta de esa, a la vez que se busca.
fn pedir_la_ficha(s: &mut State, busqueda: u64, p: &Pedida) {
    s.directo.ficha = None;
    let clase = crate::consultor::categoria_de(p.clase());
    let red = s
        .preferencias
        .datos_publicos
        .then(|| s.entorno.infra().transporte_de_obras())
        .flatten();
    let (Some(clase), Some(red)) = (clase, red) else {
        return;
    };
    s.directo.ficha = Some((busqueda, None));
    let (idea, buzon) = (p.idea(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let consta = consejo::lo_que_consta(Some(red.as_ref()), &idea, clase).await;
        let noticia = Noticia::Ficha(busqueda, Box::new(consta));
        buzon.enviar(Evento::Directo(0, Box::new(noticia)));
    });
}

/// Varias a la vez van a las fuentes rápidas de su clase, y salen juntas en una lista.
pub(super) fn busca_varias(s: &mut State, pedidas: Vec<(String, Pedida)>) {
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    let ideas = pedidas.iter().map(|(_, p)| (p.idea(), p.clone()));
    let ideas: Vec<_> = ideas.collect();
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    // Sin tope también se pregunta cuánto duran: con uno que no quita ninguna.
    let tope = pedidas.iter().filter_map(|(_, p)| p.como_mucho).max();
    let fin = move |suyas| {
        let noticia = Noticia::Halladas(pedidas, suyas);
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    };
    consejo::ensenar_estas(
        s,
        ideas,
        &dicho,
        String::new(),
        tope.or(Some(u32::MAX)),
        fin,
    );
    s.pensando = true;
}

/// Lo que ha salido de cada una de esas. De las que faltan se mira una vez qué hay cerca.
pub(super) fn halladas(s: &mut State, pedidas: Vec<(String, Pedida)>, suyas: Vec<consejo::Sale>) {
    let mut miradas: Vec<(Option<String>, Option<String>, String)> = Vec::new();
    for ((id, p), sale) in pedidas.into_iter().zip(suyas) {
        let falta = match sale {
            consejo::Sale::Esta(r, ficha) => {
                let p = con_su_ficha(s, p, ficha.map(|d| *d));
                let puesto = su_puesto(s, &r);
                let v = apuntar(s, vec![*r], None, &p);
                contesta(s, &id, format!("\"{}\":\n{}", p.titulo, linea(&v, puesto)));
                continue;
            }
            consejo::Sale::Larga(m) => format!(
                "\"{}\" lasts {m} min: longer than they want, so it is not on their screen.",
                p.titulo
            ),
            consejo::Sale::SinConfirmar(que) => format!(
                "\"{}\" is not on their screen: it is not on record {que}.",
                p.titulo
            ),
            consejo::Sale::Cual(v) if v.is_empty() => format!(
                "\"{}\" is not on their screen: the records have not answered in time, so it is not known which work it is. Do not search for it again now: go on with the others, or choose another.",
                p.titulo
            ),
            consejo::Sale::Cual(v) => format!(
                "\"{}\" is not on their screen: it is not known which one you mean, as several may be called that. Search again with ano. There is: {}.",
                p.titulo,
                nombradas(&v)
            ),
            consejo::Sale::NoConsta(parecidas) => no_consta(&p.titulo, &parecidas),
            consejo::Sale::Nada => format!(
                "\"{}\" has not come out. If you thought of it yourself, let it go and do not mention it. If they named it, search for it alone: more places are asked.",
                p.titulo
            ),
        };
        let cual = (p.tema.clone(), p.autor.clone(), p.tipo.clone());
        // De ese tema ya se está mirando qué hay, o ya se ha mirado.
        let ya = p.tema.as_ref().is_some_and(|t| s.directo.temas.contains(t));
        if ya || miradas.contains(&cual) {
            contesta(s, &id, falta);
        } else {
            miradas.push(cual);
            mirar_cerca(s, id, p, falta);
        }
    }
}

/// Las que no nombran ninguna obra: qué hay de ese género o de esa materia. Si pide varias veces lo mismo, una.
pub(super) fn de_un_tema(s: &mut State, pedidas: Vec<(String, Pedida)>) {
    let mut miradas: Vec<Option<String>> = Vec::new();
    for (id, p) in pedidas {
        if p.tema.is_none() && p.autor.is_none() {
            contesta(s, &id, "It needs a titulo or a tema.".to_owned());
        } else if miradas.contains(&p.tema) {
            contesta(s, &id, "Answered with the first one.".to_owned());
        } else {
            miradas.push(p.tema.clone());
            s.directo.temas.extend(p.temas.iter().cloned());
            mirar_cerca(s, id, p, "This is what there is of that.".to_owned());
        }
    }
}

/// Con lo que dice su ficha, que es de donde sale todo lo que se diga de ella.
fn con_su_ficha(s: &mut State, p: Pedida, ficha: Option<Detalle>) -> Pedida {
    let Some(d) = ficha else { return p };
    for f in &d.fuentes {
        ha_consultado(s, d.titulo(), &f.url);
    }
    let suyo = Some(d.titulo().to_owned()).filter(|n| !n.is_empty());
    Pedida {
        minutos: d.minutos,
        traducido: suyo.or(p.traducido),
        ficha: Some(Arc::new(d)),
        ..p
    }
}

/// Que se le haya ocurrido no quiere decir que exista; que no conste tampoco lo descarta.
fn no_consta(titulo: &str, parecidas: &[Candidata]) -> String {
    let falta = format!(
        "Nothing called \"{titulo}\" is on record as film or series, and it is not on their screen: do not say that it exists."
    );
    if parecidas.is_empty() {
        return falta;
    }
    format!(
        "{falta} With a similar name there are: {}.",
        nombradas(parecidas)
    )
}

/// Busca lo que sí hay cerca de una que no ha salido, y se lo cuenta detrás de eso.
fn mirar_cerca(s: &mut State, llamada: String, p: Pedida, falta: String) {
    let (vez, buzon, infra) = (s.directo.vez, s.entorno.buzon(), s.entorno.infra.clone());
    let adultos = consejo::tambien_de_adultos(s, &crate::encontrar::lo_ultimo_dicho(s));
    let red = s
        .preferencias
        .datos_publicos
        .then(|| infra.transporte_de_obras())
        .flatten();
    s.entorno.lanzar(async move {
        let cerca = consejo::lo_de_cerca(&p, adultos, &infra);
        let cerca = tokio::time::timeout(LO_DE_CERCA, cerca).await;
        let (filas, nombres) = cerca.unwrap_or_default();
        let filas = con_lo_que_se_sabe(red, filas, p.como_mucho).await;
        // Hay películas que solo lo dicen en su ficha: ni su nombre ni su fuente avisan.
        let (de_adultos, suyas): (Vec<_>, Vec<_>) = filas.into_iter().partition(
            |(_, sabe)| matches!(sabe, Sabido::Es(d) if !adultos && por_su_ficha::lo_dice(d)),
        );
        for (r, _) in de_adultos {
            buzon.enviar(Evento::EsDeAdultos(r.clave()));
        }
        let noticia = Noticia::Cerca(llamada, Box::new(p), falta, suyas, nombres);
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    });
}

/// Cada una con su ficha. Las que se sabe que duran más de lo que quiere no se cuentan. De
/// lo que es para adultos no se pregunta a nadie.
async fn con_lo_que_se_sabe(
    red: Option<Arc<dyn undaload_sources::net::HttpTransport>>,
    filas: Vec<Resultado>,
    como_mucho: Option<u32>,
) -> Vec<(Resultado, Sabido)> {
    let suya = |r: &Resultado| {
        let titulo = Pedida::de(r).titulo;
        let adulta = r.hit.procedencia.adulta || undaload_sources::rank::pide_adultos(&titulo);
        let cosa = tarjeta::que_cosa(r)?;
        let ano = r.ficha.año.and_then(|a| u16::try_from(a).ok());
        (!adulta && !titulo.is_empty()).then(|| DeLaLista {
            titulo,
            autor: r.hit.procedencia.autor.clone(),
            año: ano.or(r.hit.procedencia.ano),
            cosa,
        })
    };
    let obras: Vec<Option<DeLaLista>> = filas.iter().map(suya).collect();
    let preguntan: Vec<DeLaLista> = obras.iter().flatten().cloned().collect();
    let saben = match red {
        Some(red) if !preguntan.is_empty() => {
            fila::de_varias(red.as_ref(), &preguntan, LO_DE_SUS_FICHAS).await
        }
        _ => Vec::new(),
    };
    let mut saben = saben.into_iter();
    let filas = filas.into_iter().zip(obras).map(|(r, obra)| {
        let sabe = obra.and_then(|_| saben.next());
        (r, sabe.unwrap_or(Sabido::SinMirar))
    });
    let cabe = |(_, sabe): &(Resultado, Sabido)| match (sabe, como_mucho) {
        (Sabido::Es(d), Some(tope)) => d.minutos.is_none_or(|m| m <= tope),
        _ => true,
    };
    filas.filter(cabe).collect()
}

pub(super) fn cerca(
    s: &mut State,
    p: &Pedida,
    falta: String,
    filas: Vec<(Resultado, Sabido)>,
    nombres: &str,
) -> String {
    let ya = |s: &State, r: &Resultado| {
        s.directo
            .filas
            .iter()
            .any(|f| f.copias.iter().any(|c| c.clave() == r.clave()))
    };
    let mut suyas = Vec::new();
    for (r, sabe) in filas {
        if crate::candado::deja_ver_el_resultado(s, &r) && !ya(s, &r) {
            // Son otras obras: de la pedida solo queda de qué clase y en qué idioma.
            let suya = Pedida {
                titulo: Pedida::de(&r).titulo,
                traducido: None,
                autor: None,
                ano: None,
                minutos: None,
                sin_ficha: por_que_no(&sabe),
                ficha: match sabe {
                    Sabido::Es(d) => {
                        for f in &d.fuentes {
                            ha_consultado(s, d.titulo(), &f.url);
                        }
                        Some(d)
                    }
                    _ => None,
                },
                ..p.clone()
            };
            let v = apuntar(s, vec![r], None, &suya);
            suyas.push(linea(&v, None));
        }
    }
    match (suyas.is_empty(), nombres.is_empty()) {
        (false, _) => format!(
            "{falta}\nThis does exist. It is not on their screen yet: choose the ones that really fit and call ensenar with them.\n{}",
            suyas.join("\n")
        ),
        (true, false) => format!(
            "{falta}\nNearby, this does exist. Search for the ones that fit by their name.\n{nombres}"
        ),
        (true, true) if p.titulo.trim().is_empty() => {
            "Nothing at all has come out for that subject here. Do not try other words for it: search for three or four real titles, all at once, each with its ano.".to_owned()
        }
        (true, true) => falta,
    }
}

fn por_que_no(sabe: &Sabido) -> Option<&'static str> {
    match sabe {
        Sabido::Es(_) => None,
        Sabido::Varias(_) => Some("there are several with that name and it is not known which"),
        Sabido::NoConsta => Some("none with that name"),
        Sabido::SinMirar => Some("not checked"),
    }
}

/// Lo que lee el modelo de esa fila, con su código y el puesto que tiene en la pantalla.
fn linea(v: &Vista, puesto: Option<usize>) -> String {
    codigos::renglon(&v.fila(), &codigos::de_fila(v.asa.n as usize), puesto)
}

/// Qué puesto tiene en la lista que se está enseñando.
fn su_puesto(s: &State, r: &Resultado) -> Option<usize> {
    let clave = r.clave();
    let lista = s.mensajes.iter().rev().find_map(|m| m.consejo.as_ref())?;
    let suya = lista
        .halladas
        .iter()
        .position(|h| h.resultado.clave() == clave);
    suya.map(|n| n + 1)
}

/// Le da su número y su renglón.
fn apuntar(s: &mut State, copias: Vec<Resultado>, grupo: Option<Grupo>, p: &Pedida) -> Vista {
    let mut v = tarjeta::renglon(s.directo.filas.len() + 1, &copias[0], grupo.as_ref(), p);
    v.avisos.extend(quitada(s, &copias[..1]));
    let r = &copias[0];
    if r.hit.category == Category::Movies
        && r.ficha.año.is_none()
        && r.hit.procedencia.ano.is_none()
    {
        v.avisos
            .push("the file does not say its year: tell them so".to_owned());
    }
    let suyo = &bien_escrito(p.traducido.as_ref().unwrap_or(&p.titulo), &copias[0]);
    // De un programa ya consta cómo lo llama quien lo hace.
    let es_ella = v.obra == p.titulo && copias[0].proyecto.is_none();
    let ano = v.ano.filter(|_| copias[0].hit.category == Category::Movies);
    s.directo.filas.push(Fila {
        nombre: es_ella.then(|| ano.map_or_else(|| suyo.clone(), |a| format!("{suyo} ({a})"))),
        copias,
        grupo,
        episodio: None,
        pedida: p.clone(),
    });
    v
}

/// El modelo escribe a veces «coco»: con las mayúsculas de la copia, si es el mismo nombre, o al menos con la primera.
fn bien_escrito(nombre: &str, r: &Resultado) -> String {
    if nombre.contains(char::is_uppercase) {
        return nombre.to_owned();
    }
    let suyo = &r.ficha.titulo;
    if suyo.contains(char::is_uppercase) && nombre_llano(suyo) == nombre_llano(nombre) {
        return suyo.clone();
    }
    crate::formato::mayuscula(nombre)
}

/// Una que ya se veía, sin haberla buscado en esta conversación con él.
pub(super) fn de_antes(s: &mut State, r: Resultado) -> String {
    let p = Pedida::de(&r);
    let v = apuntar(s, vec![r], None, &p);
    if let Some(f) = s.directo.filas.last_mut() {
        f.nombre = None;
    }
    linea(&v, None)
}

/// Cómo se llama la obra de esa copia, si ha salido hablando.
pub(crate) fn como_se_llama(s: &State, r: &Resultado) -> Option<String> {
    let suya = |f: &&Fila| f.nombre.is_some() && f.copias.iter().any(|c| c.clave() == r.clave());
    s.directo.filas.iter().rfind(suya)?.nombre.clone()
}

/// Con «Up» no se enseña «Up in Smoke»: de una lista suelta solo queda lo que es esa obra.
fn quitar_las_que_no_son(s: &mut State, id: u64, p: &Pedida) {
    if p.titulo.trim().is_empty() {
        return;
    }
    let de_tipo = p.dice_de_que_tipo();
    let cual = crate::es_esa::Cual::de(p, p.ficha.as_deref(), true);
    let la_dice = consejo::lo_ha_escrito(s, &[p.titulo.as_str()]);
    // Sin ficha y sin que se haya dicho el año no hay con qué distinguir dos que se llaman igual: se enseñan las que hay, cada una con su
    // año, y no se dice que no ha salido nada.
    let se_sabe_cual = p.ano.is_some() || p.ficha.is_some();
    let es = |r: &Resultado| cual.es(r) || (la_dice || !se_sabe_cual) && cual.puede_ser(r);
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    // Pidiendo algo por su nombre es eso, y no otra cosa de adultos que se llame igual. Si no hay más que eso, y lo quiere ver, sale.
    let tambien = consejo::tambien_de_adultos(s, &dicho);
    let adultos = consejo::esa_es_de_adultos(s, &dicho, p.ficha.as_deref());
    let nombrado = std::iter::once(&p.titulo)
        .chain(&p.traducido)
        .chain(&p.autor);
    let nombrado: Vec<&str> = nombrado.map(String::as_str).collect();
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return;
    };
    let vale = |r: &Resultado| match r.hit.category {
        // De lo que nadie ha clasificado, al menos que empiece por su nombre.
        Category::Otros => p.abierta || crate::es_esa::empieza_por_su_nombre(r, p),
        clase => !de_tipo || !campos::es_de_ver(clase) || unico::se_llama_asi(r, p) && es(r),
    };
    let corriente = |r: &Resultado| !crate::adultos::sin_haberlo_pedido(r, &nombrado);
    let m = &s.mensajes[i];
    let hay = &m.resultados;
    let solo_eso = !hay.is_empty() && !hay.iter().any(|r| vale(r) && corriente(r));
    let adultos = adultos || tambien && (p.abierta || solo_eso);
    let suya = |r: &Resultado| vale(r) && (adultos || corriente(r));
    // De una obra entera, cada fila lleva ya su nombre y su año.
    let suelta = m.veredicto.is_some() || m.entera.is_none();
    if !suelta || m.resultados.iter().all(suya) {
        return;
    }
    s.mensajes[i].resultados.retain(suya);
    if let Some(v) = &mut s.mensajes[i].veredicto {
        v.dictamen.quedarse_con(suya);
    }
    s.mensajes.tocar(i);
}

/// La ficha de esa obra, si ya ha salido en esta charla. Con el año que se pide, si se pide.
fn la_que_ya_se_sabe(s: &State, p: &Pedida) -> Option<Detalle> {
    use undaload_sources::publicacion::nombre_llano;
    let suyo = nombre_llano(&p.titulo);
    let mut fichas = s.directo.filas.iter().rev();
    let suya = fichas.find_map(|f| {
        let d = f.pedida.ficha.as_ref()?;
        let se_llama = nombre_llano(&f.pedida.titulo) == suyo || nombre_llano(d.titulo()) == suyo;
        let del_ano = p.ano.is_none_or(|a| d.año == Some(a));
        (se_llama && del_ano && f.pedida.tipo == p.tipo).then_some(d)
    })?;
    Some((**suya).clone())
}

/// Las filas que ve ella en la tarjeta de esa búsqueda. Nada, si no hay ninguna que sea lo pedido.
fn lo_que_ha_salido(s: &mut State, id: u64, p: &Pedida) -> Result<String, String> {
    let suya = s.directo.ficha.take().filter(|(de, _)| *de == id);
    let (ficha, falta) = match suya.and_then(|(_, c)| c.flatten()) {
        Some(Consta::Es(d)) => (Some(*d), None),
        Some(Consta::NoConsta(v)) => (None, Some(no_consta(&p.titulo, &v))),
        Some(Consta::Varias(v)) => {
            let hay = format!("There are several with that name: {}.", nombradas(&v));
            (None, Some(hay))
        }
        None => (None, None),
    };
    // «¿Cuánto dura?», hablando de It: su ficha ya se había leído, y al buscarla otra vez salía «hay varias con ese nombre».
    let (ficha, falta) = match (ficha, la_que_ya_se_sabe(s, p)) {
        (None, Some(ya)) if !p.titulo.trim().is_empty() => (Some(ya), None),
        otra => (otra.0, falta),
    };
    let mut con_ella = con_su_ficha(s, p.clone(), ficha);
    if falta.is_some() {
        con_ella.sin_ficha = Some("it is not known which one it is");
    }
    let p = &con_ella;
    // Lo que lee él es lo que ve ella, aunque a la búsqueda le quede: la siguiente se lo llevaría.
    let sigue = |b: &crate::state::Busqueda| b.id == id && b.dictamen.is_none();
    if s.busqueda.as_ref().is_some_and(sigue) {
        crate::encontrar::componer(s, id);
    }
    let minutos = s.entera.as_ref().filter(|o| o.busqueda == id);
    let p = &Pedida {
        minutos: p.minutos.or(minutos.and_then(|o| o.orden.minutos)),
        ..p.clone()
    };
    let (mut vistas, mut alguna) = (Vec::new(), false);
    // La ficha es de la que se ha pedido, y con su nombre salen otras.
    let otra = Pedida {
        ficha: None,
        minutos: None,
        sin_ficha: Some("not checked, it may be another one"),
        ..p.clone()
    };
    quitar_las_que_no_son(s, id, p);
    let antes = s.directo.filas.len();
    for g in tarjeta::lo_que_se_ve(s, id, p, FILAS) {
        alguna |= g.la_que_cumple(p).is_some();
        let copias = g.lo_que_se_baja(p);
        let es_ella = g.de.is_some() || tarjeta::es_la_de_su_ficha(&copias[0], p);
        vistas.push(apuntar(s, copias, Some(g), if es_ella { p } else { &otra }));
    }
    que_se_vea_lo_que_ha_leido(s, id, antes);
    let faltan = s.busqueda.as_ref().filter(|b| b.id == id);
    let faltan = faltan.map_or(0, |b| b.pendientes());
    let mut dice = if vistas.is_empty() {
        format!("Nothing found is \"{}\".", p.titulo)
    } else {
        format!("\"{}\", on their screen in this order:", p.titulo)
    };
    for (i, v) in vistas.iter().enumerate() {
        dice.push('\n');
        dice.push_str(&linea(v, Some(i + 1)));
    }
    if faltan > 0 {
        dice.push_str(&format!("\n{faltan} sources have not answered yet."));
    }
    if let Some(falta) = falta {
        dice.push('\n');
        dice.push_str(&falta);
    }
    if !p.dice_de_que_tipo() {
        dice.push_str(&de_cada_tipo(s, id));
    }
    if alguna { Ok(dice) } else { Err(dice) }
}

/// De las filas que acaba de leer, desde la `desde`, su tarjeta enseña las mismas copias: el botón y el modelo hablan de una.
fn que_se_vea_lo_que_ha_leido(s: &mut State, id: u64, desde: usize) {
    let leidas = s.directo.filas.get(desde..).unwrap_or_default();
    let Some(primera) = leidas.first() else {
        return;
    };
    // Si no es lo que pide, puede venir otra mejor.
    let vale = primera
        .grupo
        .as_ref()
        .is_some_and(|g| g.la_que_cumple(&primera.pedida).is_some());
    let leida = vale.then(|| (id, primera.copias[0].clave()));
    let otras: Vec<(Resultado, Vec<String>)> = leidas
        .iter()
        .filter_map(|f| {
            let (g, r) = (f.grupo.as_ref()?, &f.copias[0]);
            let otra = g.de.is_none() && g.enteras.is_empty() && g.copias[0].clave() != r.clave();
            otra.then(|| (r.clone(), g.copias.iter().map(Resultado::clave).collect()))
        })
        .collect();
    s.directo.leida = leida;
    let suyo = s.mensajes.iter().rposition(|m| m.busqueda == Some(id));
    for (r, suyas) in otras {
        s.enteras.se_ha_puesto(id, r.clave(), &suyas);
        let Some(i) = suyo else { continue };
        let resultados = &mut s.mensajes[i].resultados;
        if let Some(puesta) = resultados.iter_mut().find(|c| suyas.contains(&c.clave())) {
            *puesta = r;
        }
        s.mensajes.tocar(i);
    }
}

/// Lo que decide la búsqueda al acabar no cambia de copia lo que ya se le ha contado a ella: la que se ha leído sigue delante, si
/// es de las que se enseñan.
pub(crate) fn como_se_ha_leido(s: &State, id: u64, dictamen: &mut Dictamen) {
    let leida = s.directo.leida.as_ref().filter(|(de, _)| *de == id);
    let suya = leida.and_then(|(_, clave)| {
        let vistas = dictamen.a_la_vista();
        vistas.into_iter().find(|r| r.clave() == *clave)
    });
    if let Some(r) = suya {
        dictamen.elegir(&r);
    }
}

/// Cuántas hay de cada tipo con ese nombre: «Nocturnos» es un disco para cualquiera, y también una película.
fn de_cada_tipo(s: &State, id: u64) -> String {
    if s.busqueda.as_ref().is_none_or(|b| b.id != id) {
        return String::new();
    }
    let mut hay: Vec<(&str, usize)> = Vec::new();
    for r in s.resultados.iter().filter(|r| r.descargable()) {
        let tipo = campos::como_se_escribe(r.hit.category);
        match hay.iter_mut().find(|(t, _)| *t == tipo) {
            Some((_, n)) => *n += 1,
            None => hay.push((tipo, 1)),
        }
    }
    if hay.len() < 2 {
        return String::new();
    }
    hay.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let hay: Vec<String> = hay.iter().map(|(t, n)| format!("{t} {n}")).collect();
    format!(
        "\nWith that name there is, by kind: {}. If these are not the kind they mean, search again with its tipo.",
        hay.join(", ")
    )
}

/// La copia que enseña esa fila.
pub(super) fn la_de(s: &State, id: &str) -> Option<Resultado> {
    fila_de(s, id)?.copias.first().cloned()
}

fn fila_de<'a>(s: &'a State, id: &str) -> Option<&'a Fila> {
    let suya = codigos::leer(id, s.directo.filas.len(), codigos::de_fila);
    let numero = || Some(Asa::leer(id).filter(|a| a.de == De::Resultado)?.n as usize);
    let n = suya.or_else(numero)?;
    s.directo.filas.get(n.checked_sub(1)?)
}

/// Las copias y los episodios de una fila. Si solo se había preguntado a las fuentes rápidas, se busca entera.
/// Las demás copias de esa, para que las lea él. A la pantalla no sale nada: ahí sigue la que se eligió.
fn mirar_copias(s: &mut State, llamada: &str, id: &str, f: Fila) {
    let r = &f.copias[0];
    let ano = r.ficha.año.and_then(|a| u16::try_from(a).ok());
    let mut p = f.pedida;
    p.ano = p.ano.or(ano).or(r.hit.procedencia.ano);
    let adultos = consejo::tambien_de_adultos(s, &crate::encontrar::lo_ultimo_dicho(s));
    let (vez, buzon, infra) = (s.directo.vez, s.entorno.buzon(), s.entorno.infra.clone());
    let la_dice = consejo::lo_ha_escrito(s, &[p.titulo.as_str()]);
    let (llamada, id) = (llamada.to_owned(), id.to_owned());
    s.entorno.lanzar(async move {
        let copias = consejo::copias_de(&p, adultos, la_dice, &infra).await;
        let noticia = Noticia::Copias(llamada, id, Box::new(p), copias);
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    });
}

/// Lo que lee de esas copias.
pub(super) fn copias(s: &mut State, id: &str, p: &Pedida, copias: Vec<Resultado>) -> String {
    if copias.is_empty() {
        return format!("That is the only copy of {id}.");
    }
    let mut dice = vec![format!("{id}, copy by copy:")];
    for r in copias.into_iter().take(COPIAS) {
        if crate::candado::deja_ver_el_resultado(s, &r) {
            let v = apuntar(s, vec![r], None, p);
            dice.push(linea(&v, None));
        }
    }
    dice.join("\n")
}

fn ver_mas(s: &mut State, llamada: &str, id: &str) -> Option<String> {
    let Some(f) = fila_de(s, id).cloned() else {
        return Some(format!("There is not any row {id}."));
    };
    if f.grupo.is_none() {
        mirar_copias(s, llamada, id, f);
        return None;
    }
    let g = f.grupo?;
    let mut dice = vec![format!("{id}, copy by copy:")];
    for r in g.copias.iter().take(COPIAS) {
        let v = apuntar(s, vec![r.clone()], None, &f.pedida);
        dice.push(linea(&v, None));
    }
    for (temporada, episodio, r) in g.episodios(s).into_iter().take(EPISODIOS) {
        let mut v = apuntar(s, vec![r], None, &f.pedida);
        v.parte = Some(format!("season {temporada}, episode {episodio}"));
        // Lo que ocupa y lo que trae es de su paquete, y no de él.
        (v.tamano, v.tambien) = (None, Vec::new());
        dice.push(linea(&v, None));
        if let (Some(suya), Some((obra, _))) = (s.directo.filas.last_mut(), &g.de) {
            suya.episodio = Some((obra.clone(), temporada, episodio));
        }
    }
    Some(dice.join("\n"))
}

/// Le da número a un episodio que no ha pedido nadie, por si lo quiere.
pub(super) fn apuntar_episodio(
    s: &mut State,
    r: Resultado,
    p: &Pedida,
    cual: (Arc<ObraEntera>, u32, u32),
) -> String {
    let asa = apuntar(s, vec![r], None, p).asa;
    if let Some(suya) = s.directo.filas.last_mut() {
        suya.episodio = Some(cual);
    }
    asa.to_string()
}

/// Lo que se acaba de poner, para cuando llegue.
fn esperar_a_que_llegue(s: &mut State, ids: &[String]) {
    for id in ids {
        let Some(f) = fila_de(s, id) else { continue };
        let entera = f.grupo.as_ref().and_then(|g| g.de.as_ref());
        let de = match &f.episodio {
            Some((obra, t, e)) => Some((obra.clone(), *t, Some(*e))),
            None => entera.map(|(obra, t)| (obra.clone(), *t, None)),
        };
        let nueva = Puesta {
            id: id.clone(),
            copia: f.copias[0].clone(),
            pedida: f.pedida.clone(),
            de,
        };
        // De varios episodios del mismo paquete, el último.
        let clave = nueva.copia.clave();
        s.directo.puestas.retain(|p| p.copia.clave() != clave);
        s.directo.puestas.push(nueva);
    }
}

/// Pone en pantalla filas que solo había leído él.
/// De ese mensaje, lo que se puede descargar sin abrir nada: la de su tarjeta o, si es una lista, todas.
fn con_su_boton(m: &Mensaje) -> Vec<&Resultado> {
    match m.veredicto.as_deref().map(|v| &v.dictamen) {
        Some(Dictamen::Es { cual, .. } | Dictamen::Quiza { cual, .. }) => vec![&**cual],
        _ => m.resultados.iter().collect(),
    }
}

fn ensenar(s: &mut State, ids: &[String]) -> String {
    let pregunta = s.directo.va.as_ref().map_or(0, |v| v.pregunta);
    // Ni la misma obra dos veces, ni otra vez lo que ya se está viendo.
    let obra = |r: &Resultado| nombre_llano(&crate::obra::de_resultado(r));
    let vistos = s.mensajes.iter().skip(pregunta + 1);
    let mut vistas: Vec<Vec<String>> = vistos.flat_map(|m| &m.resultados).map(obra).collect();
    // Las otras copias están plegadas. Si propone una de esas, el botón que se ve tiene que ser el suyo.
    let delante = s.mensajes.iter().skip(pregunta + 1).flat_map(con_su_boton);
    let delante: Vec<String> = delante.map(Resultado::clave).collect();
    let (mut suyas, mut puestas, mut ya) = (Vec::new(), Vec::new(), 0);
    for id in ids {
        let Some(f) = fila_de(s, id) else { continue };
        let nombre = obra(&f.copias[0]);
        let plegada = ids.len() == 1 && !delante.contains(&f.copias[0].clave());
        if vistas.contains(&nombre) && !plegada {
            ya += 1;
            continue;
        }
        vistas.push(nombre);
        suyas.push(f.copias[0].clone());
        puestas.push(format!("{}. [{id}]", suyas.len()));
    }
    if suyas.is_empty() && ya > 0 {
        return "They are on their screen already.".to_owned();
    }
    if suyas.is_empty() {
        return "There are no such rows.".to_owned();
    }
    quitar_lo_vacio(s, pregunta);
    s.mensajes.push(Mensaje {
        resultados: suyas,
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    let repetidas = if ya > 0 {
        " The others were there already, or are the same work."
    } else {
        ""
    };
    format!(
        "On their screen now, in this order: {}.{repetidas}",
        puestas.join(" ")
    )
}

/// Abre el cuadro de siempre con un enlace que ha pegado ella. De los que ha leído él en otro sitio, ninguno.
/// Lo pone a bajar sin abrir ningún cuadro: lo ha pedido, y con el recibo basta. Nada, si hay algo que solo puede decidir ella: que esa web
/// no cifre lo que manda, o por dónde sale con la búsqueda privada.
pub(super) fn sin_cuadro(s: &mut State, enlace: &str) -> Option<String> {
    if s.preferencias.privada {
        return None;
    }
    let puesto = crate::casa::movil::anadir_enlace(s, enlace).ok()?;
    let dicho = puesto["dicho"].as_str().unwrap_or_default().to_owned();
    s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, dicho.clone()));
    if let Some(va) = &mut s.directo.va {
        va.descargado = true;
    }
    se_ha_hecho(s, "that link: put to download".to_owned());
    Some(format!("The app has told them: \"{dicho}\"."))
}

fn abrir_enlace(s: &mut State, enlace: &str, para: &str) -> String {
    let enlace = enlace.trim();
    let pegado = s
        .directo
        .enlaces
        .iter()
        .rfind(|e| crate::enlace::sin_claves_mega(e) == enlace);
    let Some(pegado) = pegado.cloned() else {
        return "Only a link the person has pasted here can be opened.".to_owned();
    };
    // Otro enlace para una que ya está: se mira si es el mismo archivo, y lo acepta ella.
    if let Some(suya) = suyas::cual_es(s, para).and_then(|id| s.fila_por_id(&id)) {
        s.mensajes.push(Mensaje {
            propuesta: Some(Propuesta {
                accion: Accion::Descarga(0, EnDescarga::OtroEnlace),
                sobre: Some((suya.id.clone(), suya.titulo())),
                enlace: Some(pegado),
                estado: EstadoPropuesta::Pendiente,
            }),
            ..Mensaje::nuevo(Rol::Asistente, "")
        });
        return "Waiting for their answer: the app is asking them whether to go on with that download from this link.".to_owned();
    }
    // En el móvil no hay cuadro que abrir: se pone, como siempre.
    let pregunta = s.directo.va.as_ref().map_or(0, |v| v.pregunta);
    if s.mensajes[pregunta].desde_movil {
        return match crate::casa::movil::anadir_enlace(s, &pegado) {
            Ok(v) => format!("Done: \"{}\"", v["dicho"].as_str().unwrap_or_default()),
            Err(motivo) => format!("Not downloaded: \"{motivo}\""),
        };
    }
    if let Some(dice) = sin_cuadro(s, &pegado) {
        return dice;
    }
    s.abrir(Dialogo::Anadir {
        texto: rune::TextEdit::new(&pegado),
        carpeta: None,
    });
    let privada = if s.preferencias.privada {
        " It opens through their normal connection, not through Tor: tell them."
    } else {
        ""
    };
    format!(
        "The app has opened a box with what there is in that link: they choose there how to download it. Nothing is downloading yet.{privada}"
    )
}

/// Descarga esas filas. Lo que la app no deja: más de una sin que la pidan, lo de otro tipo, lo de otro ordenador y un archivo del que no
/// hay que fiarse. Si ocupa mucho, lo ofrece y espera su sí.
/// Lo que se ve es lo que se descarga: si se elige otra copia de la misma tarjeta, pasa a enseñar esa.
fn que_la_ensene_su_tarjeta(s: &mut State, r: &Resultado) {
    let clave = r.clave();
    for i in 0..s.mensajes.len() {
        let suya = |c: &Resultado| c.clave() == clave;
        let m = &s.mensajes[i];
        let de_la_obra = m.entera.as_ref().filter(|o| o.copias.iter().any(suya));
        let de_la_obra = de_la_obra.map(|o| (o.busqueda, o.las_de_su_fila(&clave)));
        if let Some((busqueda, suyas)) = &de_la_obra {
            s.enteras.se_ha_puesto(*busqueda, clave.clone(), suyas);
            s.mensajes.tocar(i);
        }
        let puesto = s.mensajes[i].resultados.iter().position(suya);
        if puesto.is_none() && de_la_obra.is_none() {
            continue;
        }
        let m = &mut s.mensajes[i];
        // La ficha grande enseña la primera: no basta con cambiar lo que se ha decidido.
        if let Some(v) = m.veredicto.as_mut()
            && matches!(v.dictamen, Dictamen::Es { .. } | Dictamen::Quiza { .. })
        {
            v.dictamen.elegir(r);
            if let Some(n) = puesto {
                m.resultados.remove(n);
            }
            m.resultados.insert(0, r.clone());
            s.mensajes.tocar(i);
        }
    }
}

/// De ver, y no dice en qué idioma está.
fn calla_su_idioma(r: &Resultado) -> bool {
    use undaload_sources::idioma::Lengua;
    campos::es_de_ver(r.hit.category) && hallado::su_lengua(r) == Lengua::NoDice
}

/// Otra copia de la misma que sí dice estar en el idioma de ella: para quien no ha pedido otro, es la suya.
fn otra_en_su_idioma(s: &State, f: &Fila) -> Option<String> {
    if !calla_su_idioma(&f.copias[0]) || f.pedida.idioma.is_some() {
        return None;
    }
    let suya = |r: &&Resultado| campos::en_el_de_la_app(r) == Some(true) && r.descargable();
    let en_su_fila = f.grupo.as_ref().and_then(|g| g.copias.iter().find(suya));
    let otra = en_su_fila.or_else(|| en_otra_fila(s, f))?.clave();
    let puesta = |f: &Fila| f.copias.first().is_some_and(|r| r.clave() == otra);
    let n = s.directo.filas.iter().position(puesta);
    Some(n.map_or_else(
        || "call ver_mas to get it".to_owned(),
        |n| format!("[{}]", codigos::de_fila(n + 1)),
    ))
}

/// La misma, en otro renglón de lo que acaba de salir y en el idioma de ella: es la que enseña la ficha. Si ya la veía cuando ha
/// escrito, la que ha elegido es la otra, y vale.
fn en_otra_fila<'a>(s: &'a State, f: &Fila) -> Option<&'a Resultado> {
    let (r, p) = (&f.copias[0], &f.pedida);
    let clave = r.clave();
    let pregunta = s.directo.va.as_ref()?.pregunta;
    let antes = s.mensajes.iter().take(pregunta);
    if antes
        .flat_map(|m| &m.resultados)
        .any(|c| c.clave() == clave)
    {
        return None;
    }
    let del_mismo_ano = |c: &Resultado| match (c.ficha.año, r.ficha.año) {
        (Some(a), Some(b)) => a.abs_diff(b) <= 1,
        _ => true,
    };
    let filas = s.directo.filas.iter().filter(|o| {
        let q = &o.pedida;
        o.episodio.is_none()
            && (&q.titulo, &q.tipo, q.temporada) == (&p.titulo, &p.tipo, p.temporada)
    });
    filas.map(|o| &o.copias[0]).find(|c| {
        campos::en_el_de_la_app(c) == Some(true)
            && c.descargable()
            && c.aviso.is_none()
            && c.hit.category == r.hit.category
            && del_mismo_ano(c)
            && campos::cumple(c, p)
    })
}

/// La quiere en un idioma y esa copia no dice que lo esté: cuáles sí lo dicen, o que no hay ninguna. «Bájala en español» bajaba la primera.
fn no_dice_ese_idioma(s: &State, f: &Fila, idioma: &str) -> Option<String> {
    if idioma.is_empty() {
        return None;
    }
    let en_ese = Pedida {
        idioma: Some(idioma.to_owned()),
        ..f.pedida.clone()
    };
    let lo_dice = |r: &Resultado| {
        let x = campos::cotejar(r, &en_ese);
        !x.no_cumple(Campo::Idioma) && !x.calla(Campo::Idioma)
    };
    if lo_dice(&f.copias[0]) {
        return None;
    }
    let vista = |g: &Fila| {
        let r = &g.copias[0];
        r.descargable()
            && r.aviso.is_none()
            && r.hit.category == f.copias[0].hit.category
            && unico::se_llama_asi(r, &f.pedida)
            && lo_dice(r)
    };
    let suyas = s.directo.filas.iter().enumerate().filter(|(_, g)| vista(g));
    let suyas: Vec<String> = suyas
        .map(|(n, _)| format!("[{}]", codigos::de_fila(n + 1)))
        .collect();
    let guardadas = f.grupo.iter().flat_map(|g| &g.copias);
    let hay_mas = guardadas.filter(|r| r.descargable()).any(lo_dice);
    Some(match (&suyas[..], hay_mas) {
        ([], false) => format!(
            "it does not say that it is in {idioma}, and neither does any other copy seen so far. Search again with idioma; if none comes out, tell them and ask whether they want this one"
        ),
        ([], true) => format!(
            "it does not say that it is in {idioma}, and there are copies that do: call ver_mas with it"
        ),
        (suyas, _) => format!(
            "it does not say that it is in {idioma}. These do: {}",
            suyas.join(", ")
        ),
    })
}

fn no_dice_su_idioma(s: &State, id: &str) -> &'static str {
    let calla = fila_de(s, id).is_some_and(|f| calla_su_idioma(&f.copias[0]));
    if calla {
        " This copy does not say its language: tell them so now."
    } else {
        ""
    }
}

#[derive(Clone, Copy)]
struct ComoBajar<'a> {
    varias: bool,
    /// Ha pedido otra vez una que mandó quitar.
    otra_vez: bool,
    /// En el que ha dicho que la quiere, si lo ha dicho.
    idioma: &'a str,
    en_lugar_de: &'a str,
    /// Lo que quiere hacer en cuanto llegue, si lo ha dicho.
    para_que: &'a str,
}

/// De lo que ha salido, la última que sí es lo que se pide y se puede descargar.
fn la_que_si_vale(s: &State, p: &Pedida) -> Option<String> {
    let vale = |f: &Fila| {
        let r = &f.copias[0];
        let x = campos::cotejar(r, p);
        r.descargable()
            && r.aviso.is_none()
            && unico::se_llama_asi(r, p)
            && ![Campo::Tipo, Campo::Sistema, Campo::Idioma]
                .into_iter()
                .any(|c| x.no_cumple(c))
    };
    let n = s.directo.filas.iter().rposition(vale)?;
    Some(format!("[{}]", codigos::de_fila(n + 1)))
}

/// Una que ha mandado quitar en esta charla.
#[derive(Clone, Debug)]
pub(super) struct Quitada {
    copias: Vec<String>,
    por: String,
}

/// ¿Mandó quitar alguna de esas? Lo que se le dice al modelo.
pub(super) fn quitada(s: &State, copias: &[Resultado]) -> Option<String> {
    let es = |q: &&Quitada| copias.iter().any(|c| q.copias.contains(&c.clave()));
    let q = s.directo.quitadas.iter().rfind(es)?;
    Some(if q.por.is_empty() {
        "they had this one taken away before".to_owned()
    } else {
        format!("they had this one taken away before, because: {}", q.por)
    })
}

/// Con la descarga aún puesta: después ya no se sabe de qué copia era.
fn recordar_lo_quitado(s: &mut State, suyos: &[String], por: &str) {
    let suya = |c: &Resultado| {
        let fila = s.descarga_de(c);
        suyos.contains(&c.clave()) || fila.is_some_and(|f| suyos.contains(&f.id))
    };
    let dichas = s.directo.filas.iter().flat_map(|f| &f.copias);
    let vistas = s.mensajes.iter().flat_map(|m| &m.resultados);
    let copias = dichas.chain(vistas).filter(|c| suya(c));
    let mut copias: Vec<String> = copias.map(Resultado::clave).collect();
    copias.sort();
    copias.dedup();
    if !copias.is_empty() {
        let por = suyas::corto(por);
        s.directo.quitadas.push(Quitada { copias, por });
    }
}

fn bajar(s: &mut State, llamada: &str, ids: &[String], como: &ComoBajar) -> Option<String> {
    let ComoBajar {
        varias,
        otra_vez,
        idioma,
        en_lugar_de,
        para_que,
    } = *como;
    let vieja = suyas::cual_es(s, en_lugar_de);
    if !en_lugar_de.is_empty() && vieja.is_none() {
        return Some(format!(
            "There is not any download {en_lugar_de}: call descargas for its code. Nothing has changed."
        ));
    }
    let (mut suyas, mut no) = (Vec::<(String, Vec<Resultado>)>::new(), Vec::new());
    let mut episodios: Vec<(Arc<ObraEntera>, u32, Vec<u32>)> = Vec::new();
    let mut van: Vec<String> = Vec::new();
    for id in ids {
        let Some(f) = fila_de(s, id) else {
            no.push(format!("there is not any row {id}"));
            continue;
        };
        let (r, p) = (&f.copias[0], &f.pedida);
        let otro = [Campo::Tipo, Campo::Sistema];
        let otro = otro
            .into_iter()
            .find(|c| campos::cotejar(r, p).no_cumple(*c));
        if let Some(c) = otro {
            let vale = la_que_si_vale(s, p).map(|otra| format!(". This one is: {otra}"));
            no.push(format!(
                "{id}: {}{}",
                campos::por_que_no(c, r, p),
                vale.unwrap_or_default()
            ));
        } else if vieja.is_some() && !unico::cumple(r, p) {
            // La que ya tiene no se cambia por otra que no conste que es lo que ha pedido.
            no.push(format!(
                "{id} is not, or does not say it is, all they asked for; {en_lugar_de} stays"
            ));
        } else if !p.otro_ordenador && campos::para_este_mac(r) == Some(false) {
            no.push(format!("{id} is not for this Mac. Choose one that is; if they want it for another computer, search with ordenador"));
        } else if f.copias.iter().any(|r| r.aviso.is_some()) {
            no.push(format!(
                "{id}: that file is not to be trusted, choose another copy"
            ));
        } else if !f.copias.iter().all(Resultado::descargable) {
            no.push(format!("{id}: its source does not let it be downloaded"));
        } else if let Some((obra, t, e)) = &f.episodio {
            van.push(id.clone());
            // Los de una temporada son una cosa.
            let suya =
                |x: &&mut (Arc<ObraEntera>, u32, Vec<u32>)| x.1 == *t && Arc::ptr_eq(&x.0, obra);
            match episodios.iter_mut().find(suya) {
                Some((.., cuales)) => cuales.push(*e),
                None => episodios.push((obra.clone(), *t, vec![*e])),
            }
        } else if let Some(falta) = no_dice_ese_idioma(s, f, idioma) {
            no.push(format!("{id}: {falta}"));
        } else if let Some(otra) = otra_en_su_idioma(s, f) {
            no.push(format!("{id}: it does not say its language, and there is another copy that says it is in theirs: {otra}"));
        } else if s.descarga_de(r).is_some() || s.altas.contains_key(&r.clave()) {
            // «Ya está» no es «ya está descargada»: que diga cómo va.
            let va = s.descarga_de(r).map(|f| suyas::como_va(s, &f));
            let va = va.unwrap_or_else(|| "it has not started yet".to_owned());
            no.push(format!(
                "{id} is in Downloads already, and it is not the same as downloaded: {va}"
            ));
        } else if let Some(q) = quitada(s, &f.copias).filter(|_| !otra_vez) {
            no.push(format!("{id}: {q}. Choose another copy; only if they have asked for this same one again, call bajar with otra_vez"));
        } else {
            van.push(id.clone());
            suyas.push((id.clone(), f.copias.clone()));
        }
    }
    let cuantas = suyas.len() + episodios.len();
    let va = s.directo.va.as_ref()?;
    let (ya, pregunta) = (va.descargado, va.pregunta);
    if !varias && (cuantas > 1 || ya && cuantas > 0) {
        return Some("Not downloaded: one thing for each request. If they asked for several, say so with varias; if not, choose one.".to_owned());
    }
    let no = no
        .into_iter()
        .map(|n| format!("\nNot downloaded: {n}."))
        .collect::<String>();
    if suyas.is_empty() && episodios.is_empty() {
        let queda = match &vieja {
            Some(_) => format!("\n{en_lugar_de} stays as it was."),
            None => String::new(),
        };
        return Some(format!("{no}{queda}").trim_start().to_owned());
    }
    let todas: Vec<Resultado> = suyas.iter().flat_map(|(_, c)| c.clone()).collect();
    for r in &todas {
        que_la_ensene_su_tarjeta(s, r);
    }
    if ocupa_mucho(s, pregunta, &todas) {
        s.pensando = true;
        return Some(format!(
            "Waiting for their answer: nothing is downloading. The app has just asked them. If they say yes, ask for the same again.{no}"
        ));
    }
    for (obra, temporada, cuales) in &episodios {
        unico::pon_capitulos(s, obra, *temporada, cuales);
        let suyos = crate::entera::tramos(cuales.iter().copied());
        se_ha_hecho(
            s,
            format!("season {temporada}, episodes {suyos}: downloading"),
        );
    }
    let mut empieza = !episodios.is_empty();
    if !todas.is_empty() {
        hallado::descargar_aparte(s, &todas);
        let recibo = s.mensajes.last().and_then(|m| m.para_bajar.as_ref());
        empieza |= matches!(recibo, Some(ParaBajar::Bajadas(_)));
    }
    s.pensando = true;
    if empieza {
        esperar_a_que_llegue(s, &van);
        super::despues::apuntar(s, &van, para_que);
    }
    if !empieza {
        return Some(format!(
            "It has not started, and the app has told them why.{no}"
        ));
    }
    if let (Some(vieja), [(id, c)]) = (&vieja, &suyas[..]) {
        let espera = Espera::Cambio(
            (id.clone(), c[0].clave()),
            (en_lugar_de.to_owned(), vieja.clone()),
        );
        s.directo.va.as_mut()?.descargado = true;
        s.directo
            .espera
            .push((llamada.to_owned(), espera, Instant::now()));
        return None;
    }
    let claves = suyas
        .into_iter()
        .map(|(id, c)| (id, c[0].clave()))
        .collect();
    let va = s.directo.va.as_mut()?;
    va.descargado = true;
    s.directo
        .espera
        .push((llamada.to_owned(), Espera::Alta(claves, no), Instant::now()));
    None
}

/// Se lleva más de la mitad de lo que queda libre, y se lo pregunta. Si ya se le ofreció justo eso, volver a pedirlo es su sí.
fn ocupa_mucho(s: &mut State, pregunta: usize, suyas: &[Resultado]) -> bool {
    let mut antes = s.mensajes[..pregunta].iter();
    let ofrecido = antes.rfind(|m| m.para_bajar.is_some());
    let justo_eso = ofrecido.is_some_and(|m| {
        m.para_bajar == Some(ParaBajar::Ofrece)
            && m.resultados.len() == suyas.len()
            && suyas
                .iter()
                .all(|r| m.resultados.iter().any(|x| x.clave() == r.clave()))
    });
    !justo_eso && unico::pregunta_por_el_tamano(s, suyas)
}

/// La nueva ya ha empezado: se quita la otra. Si no ha empezado, la otra se queda.
fn cambiar(s: &mut State, nueva: &(String, String), vieja: &(String, String)) -> String {
    let ((id, clave), (numero, suya)) = (nueva, vieja);
    // Mientras se prepara no está en la lista, y puede que no llegue nunca.
    if s.altas.contains_key(clave) || !s.bajados.contains_key(clave) {
        return format!(
            "{id} has not started, so {numero} stays as it was. They can see why; another copy may work."
        );
    }
    se_ha_hecho(s, format!("{id}: downloading"));
    let pregunta = s
        .directo
        .va
        .as_ref()
        .map_or(s.mensajes.len(), |v| v.pregunta);
    if turno::hacer_lo_elegido(s, pregunta, Acto::Borrar, std::slice::from_ref(suya), false) {
        let recibo = s.mensajes.last();
        if recibo.is_some_and(|m| matches!(m.para_bajar, Some(ParaBajar::PideBorrar(_)))) {
            // No podría volver: se queda hasta que diga que sí.
            return format!(
                "{id}: downloading. {numero} is still there: the app has just asked them, because it cannot be recovered once deleted."
            );
        }
        se_ha_hecho(s, format!("{numero}: removed"));
    }
    format!("{id}: downloading. {numero} has been taken away. The app has told them both things.")
}

/// Lo que hay de lo que se acaba de poner. Nada, si aún no se sabe y queda por esperar. Sin citar cómo se llama: lo ha escrito cualquiera.
fn como_empieza(s: &State, suyas: &[(String, String)], lleva: Duration) -> Option<String> {
    let mut dice = vec!["The app has told them what is downloading.".to_owned()];
    for (id, clave) in suyas {
        dice.push(match s.altas.get(clave) {
            Some(a) if a.fallo.is_some() => format!("{id}: it could not be downloaded, and they can see why. Another copy or another row may work."),
            Some(_) if lleva < EMPIEZA => return None,
            // Pedida no es empezada: «ya se puede ir viendo», con cero megas.
            Some(_) => format!("{id}: asked for, and it has not started yet: nothing of it is here. It cannot be watched, read or played, and it may still fail.{}", no_dice_su_idioma(s, id)),
            None => format!("{id}: downloading.{}", no_dice_su_idioma(s, id)),
        });
        if let Some(va) = lo_que_lleva(s, clave) {
            dice.push(format!("{id} now: {va}"));
        }
    }
    Some(dice.join("\n"))
}

/// Por dónde va de verdad, y si ya se puede abrir. Nada, si aún no está en Descargas.
fn lo_que_lleva(s: &State, clave: &str) -> Option<String> {
    let fila = s.bajados.get(clave).and_then(|id| s.fila_por_id(id))?;
    let va = suyas::como_va(s, &fila);
    Some(if fila.terminada() {
        format!("{va}.")
    } else {
        format!("{va}. It is not complete: do not say that it can be watched, read or played yet.")
    })
}

/// Para, sigue, borra o abre. Lo que se cuenta es lo que ha dicho el motor.
fn con_descargas(
    s: &mut State,
    llamada: &str,
    accion: &str,
    ids: &[String],
    por_que: &str,
) -> Option<String> {
    let Some(acto) = turno::orden::leer(accion) else {
        return Some("accion is parar, seguir, borrar or abrir.".to_owned());
    };
    let va = s.directo.va.as_ref()?;
    // Lo que se lee de fuera puede pedir que se borre algo: en esa misma petición se pregunta. En cuanto ella escribe, manda ella.
    let (pregunta, borradas) = (va.pregunta, va.borradas);
    if acto == Acto::Borrar && s.mensajes[pregunta].desde_movil {
        return Some("Nothing is deleted from the phone: it is done on the Mac.".to_owned());
    }
    let cuales = ids
        .iter()
        .filter_map(|id| Some((id.clone(), suyas::cual_es(s, id)?)));
    let cuales: Vec<(String, String)> = cuales.collect();
    let suyos: Vec<String> = cuales.iter().map(|(_, suyo)| suyo.clone()).collect();
    let programa = suyos.iter().any(|clave| {
        s.fila_por_id(clave).is_some_and(|f| {
            let opciones = descarga::opciones(s, &f);
            descarga::como_se_usa(s, &f, &opciones) == Some(descarga::Que::AbrirApp)
        })
    });
    let (nombre, paso) = match acto {
        Acto::Parar => ("pausar", None),
        Acto::Seguir => ("seguir", None),
        Acto::Borrar => ("hacer", Some("papelera")),
        // Abrir un programa es dejarle hacer lo suyo: desde un móvil, o con algo ajeno leído, no es lo mismo que poner una película.
        _ if programa && (s.mensajes[pregunta].desde_movil || suelta::hay_algo_leido(s)) => {
            ("hacer", Some("abrir"))
        }
        _ => ("hacer", Some("ver")),
    };
    let directo = suelta::va_sin_preguntar(s, pregunta, nombre, paso);
    // Si hay que preguntarlo, se hace con los permisos de siempre y su tarjeta. Borrar tiene la suya, con su «Deshacer».
    if !directo && acto != Acto::Borrar && !cuales.is_empty() {
        let [(_, clave)] = &cuales[..] else {
            return Some(
                "NOT DONE: this one has to be asked, and it is asked one by one. Call it again for each of them."
                    .to_owned(),
            );
        };
        let Some(n) = s.unico.suyas.iter().position(|x| x == clave) else {
            return Some("There is no such download: call descargas for its code.".to_owned());
        };
        let mut pide = serde_json::json!({"id": format!("d{}", n + 1)});
        if let Some(paso) = paso {
            pide["pasos"] = serde_json::json!([paso]);
        }
        let l = Llamada {
            id: llamada.to_owned(),
            nombre: nombre.to_owned(),
            argumentos: pide.to_string(),
        };
        suelta::pedir(s, pregunta, l, None);
        return None;
    }
    if acto == Acto::Borrar {
        recordar_lo_quitado(s, &suyos, por_que);
    }
    // De una en una también son varias.
    let desconfia = !directo || borradas || ha_leido_ahora(s);
    let hecho = turno::hacer_lo_elegido(s, pregunta, acto, &suyos, desconfia);
    s.pensando = true;
    if !hecho {
        return Some("There is no such download: call descargas for its code.".to_owned());
    }
    let recibo = s.mensajes.len() - 1;
    let va = s.directo.va.as_mut()?;
    va.borradas |= acto == Acto::Borrar;
    s.directo.espera.push((
        llamada.to_owned(),
        Espera::Motor(acto, recibo, cuales),
        Instant::now(),
    ));
    None
}

/// Cómo están ahora esas, o que la app se lo ha preguntado y aún no ha pasado nada.
fn lo_del_motor(s: &State, acto: Acto, recibo: usize, cuales: &[(String, String)]) -> String {
    let m = s.mensajes.get(recibo).and_then(|m| m.para_bajar.as_ref());
    if matches!(m, Some(ParaBajar::PideBorrar(_))) {
        return "Waiting for their answer: nothing has been deleted. The app has just asked them. If they say yes, ask for the same again.".to_owned();
    }
    let como = |(id, suyo): &(String, String)| {
        let fila = s.fila_por_id(suyo);
        if acto == Acto::Parar && fila.as_ref().is_some_and(|f| f.terminada()) {
            return format!("{id}: nothing has been paused, it was already complete.");
        }
        let va = fila.map(|f| suyas::como_va(s, &f));
        if va.is_none() && s.altas.get(suyo).is_some_and(|a| a.fallo.is_none()) {
            let queda = if acto == Acto::Parar {
                "it will stay paused as soon as it is ready"
            } else {
                "it will start by itself"
            };
            return format!("{id}: still being prepared, {queda}.");
        }
        format!(
            "{id}: {}.",
            va.unwrap_or_else(|| "not in Downloads any more".to_owned())
        )
    };
    let suyas: Vec<String> = cuales.iter().map(como).collect();
    format!(
        "The app has told them what it has done. Now:\n{}",
        suyas.join("\n")
    )
}

/// Mira si ya se puede contar lo que se esperaba. Dice si había algo.
pub(super) fn mirar_lo_que_se_espera(s: &mut State) -> bool {
    let mut cambia = false;
    for (llamada, espera, desde) in std::mem::take(&mut s.directo.espera) {
        let lleva = desde.elapsed();
        let lista = match &espera {
            Espera::Motor(_, recibo, _) => !turno::orden::falta(s, *recibo) || lleva > EL_MOTOR,
            Espera::Alta(suyas, _) => como_empieza(s, suyas, lleva).is_some(),
            Espera::Cambio((_, clave), _) => {
                s.altas.get(clave).is_none_or(|a| a.fallo.is_some()) || lleva > EMPIEZA_LA_NUEVA
            }
            Espera::Busqueda(id, p) => ya_basta(s, *id, p, lleva),
            Espera::Turno(_) => true,
        };
        if !lista {
            s.directo.espera.push((llamada, espera, desde));
            continue;
        }
        cambia = true;
        match espera {
            Espera::Motor(acto, recibo, cuales) => {
                let dice = lo_del_motor(s, acto, recibo, &cuales);
                if !dice.starts_with("Waiting") {
                    for linea in dice.lines().skip(1) {
                        se_ha_hecho(s, linea.trim_end_matches('.').to_owned());
                    }
                }
                contesta(s, &llamada, dice);
            }
            Espera::Cambio(nueva, vieja) => {
                let dice = cambiar(s, &nueva, &vieja);
                contesta(s, &llamada, dice);
            }
            Espera::Alta(suyas, no) => {
                let dice = como_empieza(s, &suyas, lleva).unwrap_or_default();
                for linea in dice.lines().filter(|l| l.ends_with(": downloading.")) {
                    se_ha_hecho(s, linea.trim_end_matches('.').to_owned());
                }
                contesta(s, &llamada, format!("{dice}{no}"));
            }
            Espera::Busqueda(id, p) => match lo_que_ha_salido(s, id, &p) {
                Ok(dice) => contesta(s, &llamada, dice),
                Err(falta) => mirar_cerca(s, llamada, *p, falta),
            },
            Espera::Turno(p) => busca_una(s, llamada, *p),
        }
    }
    cambia
}

fn ya_basta(s: &State, id: u64, p: &Pedida, lleva: Duration) -> bool {
    let Some(b) = s.busqueda.as_ref().filter(|b| b.id == id) else {
        return true;
    };
    // Sin su ficha hablaría de memoria: se le da un momento.
    let falta_la_ficha = matches!(s.directo.ficha, Some((de, None)) if de == id);
    if falta_la_ficha && lleva < LA_FICHA {
        return false;
    }
    // Lo ha recibido y aún lo está colocando: preguntado ahora, no habría nada.
    if !s.lista_al_dia() && lleva < SIN_NADA {
        return false;
    }
    if b.dictamen.is_some() && !b.rondas.en_marcha() || lleva > SIN_NADA {
        return true;
    }
    let cumple = |g: &Grupo| g.la_que_cumple(p).is_some();
    lleva > CON_ALGO && tarjeta::lo_que_se_ve(s, id, p, FILAS).iter().any(cumple)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// «El fantasma de la ópera, la de 1925»: la ficha ofrecía una copia y se descargaba otra. Los títulos son los que salieron.
    fn con_su_ficha_a_la_vista() -> (State, Resultado, Resultado) {
        use undaload_sources::SourceKind;
        let de = |titulo: &str, fuente, gente| {
            crate::escenas::resultado(titulo, fuente, Category::Movies, 2, gente)
        };
        let suya = de(
            "El Fantasma De La Opera (1925) Castellano",
            SourceKind::InternetArchive,
            0,
        );
        let muda = de(
            "The Phantom of the Opera (1925) 1080p bluray",
            SourceKind::DE_MUESTRA,
            18,
        );
        let mut s = State::default();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "ponme esa"));
        s.mensajes.push(Mensaje {
            busqueda: Some(7),
            resultados: vec![suya.clone(), muda.clone()],
            veredicto: Some(Box::new(crate::encontrar::Veredicto {
                dictamen: Dictamen::Es {
                    cual: Box::new(suya.clone()),
                    otras: vec![muda.clone()],
                    por: Vec::new(),
                },
                mirado: String::new(),
                desplegado: false,
                otras: false,
            })),
            ..Mensaje::nuevo(Rol::Asistente, "")
        });
        (s, suya, muda)
    }

    #[test]
    fn la_ficha_grande_pasa_a_ensenar_la_que_se_baja() {
        let (mut s, suya, muda) = con_su_ficha_a_la_vista();
        que_la_ensene_su_tarjeta(&mut s, &muda);
        let m = &s.mensajes[1];
        let claves: Vec<String> = m.resultados.iter().map(Resultado::clave).collect();
        assert_eq!(claves, [muda.clave(), suya.clave()]);
        let v = m.veredicto.as_deref().expect("sigue").dictamen.a_la_vista();
        assert_eq!(v[0].clave(), muda.clave());
    }

    #[test]
    fn lo_que_decide_la_busqueda_al_acabar_no_cambia_la_copia_de_la_que_ya_se_ha_hablado() {
        let (mut s, suya, muda) = con_su_ficha_a_la_vista();
        let es = |cual: &Resultado, otra: &Resultado| Dictamen::Es {
            cual: Box::new(cual.clone()),
            otras: vec![otra.clone()],
            por: Vec::new(),
        };
        s.directo.leida = Some((7, muda.clave()));
        let mut d = es(&suya, &muda);
        como_se_ha_leido(&s, 7, &mut d);
        assert_eq!(d.a_la_vista()[0].clave(), muda.clave());
        // De otra búsqueda no ha leído nada, y lo que ya no sale no vuelve.
        let mut d = es(&suya, &muda);
        como_se_ha_leido(&s, 8, &mut d);
        assert_eq!(d.a_la_vista()[0].clave(), suya.clave());
        let mut d = es(&suya, &suya);
        como_se_ha_leido(&s, 7, &mut d);
        assert_eq!(d.a_la_vista()[0].clave(), suya.clave());
    }

    /// Entre dos renglones de la misma, la que dice estar en su idioma. Si ya las tenía delante cuando ha escrito, vale la que elija.
    #[test]
    fn la_que_calla_su_idioma_no_se_baja_habiendo_otra_en_el_de_ella() {
        let (mut s, suya, muda) = con_su_ficha_a_la_vista();
        let p = Pedida {
            titulo: "The Phantom of the Opera".to_owned(),
            traducido: Some("El fantasma de la ópera".to_owned()),
            tipo: "pelicula".to_owned(),
            ano: Some(1925),
            ..Pedida::default()
        };
        for r in [&suya, &muda] {
            s.directo.filas.push(Fila {
                nombre: None,
                copias: vec![r.clone()],
                grupo: None,
                episodio: None,
                pedida: p.clone(),
            });
        }
        let ficha = s.mensajes[1].clone();
        s.mensajes.truncate(1);
        crate::directo::finge_que_contesta(&mut s, true);
        let otra = otra_en_su_idioma(&s, &s.directo.filas[1]);
        assert_eq!(otra, Some(format!("[{}]", codigos::de_fila(1))));
        assert!(otra_en_su_idioma(&s, &s.directo.filas[0]).is_none());
        s.mensajes.push(ficha);
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "la de 1080p, la otra"));
        crate::directo::finge_que_contesta(&mut s, true);
        assert!(otra_en_su_idioma(&s, &s.directo.filas[1]).is_none());
    }

    /// Buscando «Los tres mosqueteros» proponía la de 2004, y el botón era de otra copia que no dice de qué año es.
    #[test]
    fn la_que_propone_es_la_del_boton() {
        let (mut s, suya, muda) = con_su_ficha_a_la_vista();
        for r in [&suya, &muda] {
            s.directo.filas.push(Fila {
                nombre: None,
                copias: vec![r.clone()],
                grupo: None,
                episodio: None,
                pedida: Pedida::default(),
            });
        }
        crate::directo::finge_que_contesta(&mut s, true);
        if let Some(va) = &mut s.directo.va {
            va.pregunta = 0;
        }
        let habia = s.mensajes.len();
        ensenar(&mut s, &[codigos::de_fila(1)]);
        assert_eq!(s.mensajes.len(), habia, "ya es la de la tarjeta");
        ensenar(&mut s, &[codigos::de_fila(2)]);
        assert_eq!(s.mensajes.len(), habia + 1);
        let ultima = s.mensajes.last().expect("la suya");
        assert_eq!(ultima.resultados[0].clave(), muda.clave());
    }
}

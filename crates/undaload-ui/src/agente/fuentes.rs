//! Lo que hace el asistente con los sitios donde se busca. Quien reconoce, prueba y guarda es [`crate::webs`], igual que
//! desde Fuentes.
//!
//! Al modelo le llega cuál es cada una, de qué tipo, cuántos resultados ha dado y por qué no, dicho por la app. Ni su nombre
//! ni nada de lo que contesta: lo ha escrito otro, y la persona ya lo ve en su tarjeta.

use std::collections::HashMap;

use rune::Tx;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use undaload_brain::acciones::{casan, se_nombra};
use undaload_brain::agente::Hecho;
use undaload_brain::agente::orden::{CualAnade, DeFuentes, PROPUESTAS, QueBusca};
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::web::adonde;
use undaload_sources::SourceKind;
use undaload_sources::propio::libres;
use undaload_sources::propio::{Buscador, Forma, NoVale, de_serie};
use undaload_sources::rank;
use undaload_sources::veto;

use super::asas::{Asas, Cosa};
use super::hacer::{Casillas, Sigue, Tarjeta, consta, dentro};
use super::investigar::{self, Halladas};
use crate::consultor;
use crate::fuente_nueva::{self as nueva, Paso, Propuesta};
use crate::fuentes_de_serie;
use crate::runtime::Evento;
use crate::state::{Rol, State};
use crate::webs::{self, Estado};

/// Con esa web no basta la portada: lo que falta lo sabe ella.
const PREGUNTALE: &str = "contesta, y no se ha encontrado cómo buscar en ella. No lo des por perdido: pregúntale qué busca ahí y, \
     cuando lo diga, vuelve a añadirla; o que haga una búsqueda en esa web y te pegue la dirección que le quede";

/// No se fuerza: se abre su web, o se busca en otro sitio que lo tenga.
const SOLO_EN_SU_WEB: &str = "no deja que un programa busque en ella y no publica otra entrada, o lleva a otra web; la persona ve cuál. Tiene \
     un botón para abrirla dentro de Undaload y buscar ella. Díselo, y si ya sabes qué busca, usa proponer: puede estar en otro sitio libre";

/// Quien espera a que se diga cómo ha ido.
pub type RespondeFuentes = oneshot::Sender<Result<Hecho, String>>;

/// Los que esperan en la conversación.
#[derive(Debug, Default)]
pub struct Esperan {
    /// Por el número de las tarjetas que se están probando.
    pruebas: HashMap<u64, RespondeFuentes>,
    /// Por la fuente que se está arreglando. Si se le ha pedido buscar en otra parte, con qué preguntaba.
    arreglos: HashMap<String, (RespondeFuentes, Option<String>)>,
}

/// De qué tipo es, para el modelo.
fn tipo(web: &Buscador) -> &'static str {
    match (&web.forma, web.entera) {
        (Forma::Canal, true) => "canal o catálogo, sin búsqueda propia",
        (Forma::Canal, false) => "catálogo con búsqueda",
        (Forma::Json(_), _) => "interfaz para programas",
        (Forma::Pagina(_), _) => "web con buscador",
        (Forma::Carpetas, _) => "carpetas de un servidor",
    }
}

fn va(estado: &Estado) -> Value {
    match estado {
        Estado::Bien => json!(true),
        Estado::PideEntrar => json!("pide que la persona entre con su cuenta"),
        Estado::Caducada => json!("la sesión ha caducado: hay que entrar otra vez"),
        Estado::Arreglandose => json!("se está arreglando"),
        Estado::SeMuda(_) => json!(SE_MUDA),
        Estado::Rota(_) => json!("ha dejado de dar resultados y no se ha podido arreglar"),
    }
}

/// La dirección no se le da: la ha dicho una web, no la persona.
const SE_MUDA: &str = "dice que se ha mudado a otra dirección: eso lo decide la persona, con el botón que tiene a la vista";

/// Las que tiene, y cómo van.
fn las_que_hay(s: &State, asas: &mut Asas, escrito: &str) -> String {
    let mut una = |id: &str, nombre: &str, url: &str, tipo: &str, apagada: bool| {
        let mut fila = json!({
            "id": asas.de(Cosa::Fuente(id.to_owned(), nombre.to_owned())).to_string(),
            "tipo": tipo,
            "va": va(&webs::estado(s, id)),
        });
        if apagada {
            fila["apagada"] = json!(true);
        }
        // Solo palabras que ha escrito ella: con eso sabe de cuál habla.
        let suyas = casan(escrito, &format!("{nombre} {url}"));
        if !suyas.is_empty() {
            fila["coincide_con"] = json!(suyas);
        }
        fila
    };
    let p = &s.preferencias;
    let mut filas: Vec<Value> = p
        .webs
        .iter()
        .map(|b| una(&b.id, &b.nombre, &b.plantilla, tipo(b), b.apagado))
        .collect();
    filas.extend(
        p.indexadores
            .iter()
            .map(|i| una(&i.id, &i.nombre, &i.base, "buscador Torznab", i.apagado)),
    );
    let suyas = filas.len();
    // De las que trae la app, que son más de cien, las que ha nombrado y las que tiene apagadas.
    for kind in consultor::FUENTES {
        let apagada = fuentes_de_serie::apagada(s, kind);
        let nombre = kind.nombre();
        if !apagada && casan(escrito, nombre).is_empty() {
            continue;
        }
        let id = format!("{DE_SERIE}{}", kind.id());
        filas.push(una(&id, nombre, "", "de las que trae Undaload", apagada));
    }
    let mut dicho = json!({"fuentes": filas, "suyas": suyas,
        "nota": "«fuentes» son las suyas. Además busca en las que trae Undaload, que se ven en Fuentes: aquí solo salen las que ha nombrado y las apagadas. Se apagan y se encienden; no se quitan ni se cambian."});
    // Por el camino directo lo cuenta el modelo: con los nombres delante, a «¿de dónde sacas los libros?» se le contesta.
    if s.va_directo {
        use undaload_sources::Category as C;
        let nombres = |c: C| -> Vec<&str> {
            let suyas = consultor::fuentes_para(Some(c)).into_iter();
            suyas.map(|k| k.label()).collect()
        };
        dicho["las_de_undaload"] = json!({
            "peliculas": nombres(C::Movies), "series": nombres(C::Tv), "musica": nombres(C::Music),
            "libros": nombres(C::Libros), "juegos": nombres(C::Games), "programas": nombres(C::Programas),
        });
    }
    dicho.to_string()
}

fn cual(sobre: &[Cosa]) -> Result<(&str, &str), String> {
    match sobre.first() {
        Some(Cosa::Fuente(id, nombre)) => Ok((id, nombre)),
        _ => Err("Falta «id»: míralas antes con «ver».".to_owned()),
    }
}

/// Delante del identificador de una de las que trae la app: el de una web de la persona no lleva dos puntos.
const DE_SERIE: &str = "de-serie:";

fn de_las_de_la_app(sobre: &[Cosa]) -> Result<Option<SourceKind>, String> {
    let (id, _) = cual(sobre)?;
    Ok(id.strip_prefix(DE_SERIE).and_then(fuentes_de_serie::de_id))
}

/// Una de las que tiene, y no una propuesta.
fn suya<'a>(s: &State, sobre: &'a [Cosa]) -> Result<&'a str, String> {
    let (id, _) = cual(sobre)?;
    let p = &s.preferencias;
    if p.webs.iter().any(|b| b.id == id) || p.indexadores.iter().any(|i| i.id == id) {
        Ok(id)
    } else {
        Err("Esa no está entre sus fuentes. Míralas con «ver».".to_owned())
    }
}

/// Qué tocaría, sin salir a la red.
pub(super) fn medir(
    s: &State,
    que: &DeFuentes,
    sobre: &[Cosa],
    tarjeta: &mut Tarjeta,
) -> Result<(), String> {
    match que {
        DeFuentes::Ver => {}
        DeFuentes::AFondo(temas) => {
            if rank::consulta_vetada(temas, None) {
                return Err(veto::NO.to_owned());
            }
            tarjeta.pasa = tf!(
                "El buscador de tu navegador y las webs que salgan reciben «{}». Se prueban aparte, sin tus cuentas.",
                dentro(temas)
            );
            tarjeta.verbo = t!("Buscar");
        }
        DeFuentes::Proponer(que) => {
            let ingles = que.en_ingles.as_deref().unwrap_or_default();
            if rank::consulta_vetada(&que.texto, None) || rank::consulta_vetada(ingles, None) {
                return Err(veto::NO.to_owned());
            }
            tarjeta.pasa = tf!(
                "El buscador de tu navegador y las webs que salgan reciben «{}». Se prueban aparte, sin tus cuentas.",
                dentro(&que.texto)
            );
            tarjeta.verbo = t!("Buscar");
        }
        DeFuentes::Anadir(CualAnade::Dichas(cuales)) => {
            let limpias: Vec<String> = cuales
                .iter()
                .map(|c| {
                    let suya = la_que_es(s, c, &super::escrito(s)).unwrap_or_else(|_| c.clone());
                    tf!("«{}»", dentro(&webs::separar(&suya).0))
                })
                .collect();
            tarjeta.donde = limpias.join(", ");
            tarjeta.pasa =
                t!("Se hace una búsqueda para ver qué da y, si va, se añade. Se puede deshacer.")
                    .to_owned();
            tarjeta.verbo = t!("Añadir");
        }
        DeFuentes::Anadir(CualAnade::Propuestas(_)) => {
            let mut lineas = Vec::new();
            for cosa in sobre {
                let (_, propuesta) = la_propuesta(s, cosa)?;
                let Some(h) = propuesta.probada() else {
                    return Err(
                        "Esa todavía no se ha podido probar: no se añade. Díselo a la persona."
                            .to_owned(),
                    );
                };
                let da = match h.cuantos {
                    1 => t!("Ha dado 1 resultado").to_owned(),
                    n => tf!("Ha dado {n} resultados"),
                };
                let quien = dentro(&propuesta.nombre);
                lineas.push(format!("{quien} · {} · {da}", propuesta.sitio));
            }
            tarjeta.casillas = Some(Casillas::nuevas(lineas));
            tarjeta.pasa = t!("Se buscará también ahí desde ahora. Se puede deshacer.").to_owned();
            tarjeta.verbo = t!("Añadir");
        }
        DeFuentes::Probar { texto, .. } => {
            suya(s, sobre)?;
            if rank::consulta_vetada(texto, None) {
                return Err(veto::NO.to_owned());
            }
            tarjeta.pasa = tf!("Recibe este texto: «{}».", dentro(texto));
            tarjeta.verbo = t!("Buscar");
        }
        DeFuentes::Entrar(_) => {
            // También en una propuesta: puede no enseñar nada hasta que se entra.
            if suya(s, sobre).is_err() {
                la_propuesta(s, &sobre[0])?;
            }
            tarjeta.verbo = t!("Abrirla");
        }
        DeFuentes::Arreglar { .. } | DeFuentes::Encender { .. } => {
            suya(s, sobre)?;
        }
        DeFuentes::Renombrar { nombre, .. } => {
            suya(s, sobre)?;
            tarjeta.donde = tf!("Se llamará «{}».", dentro(nombre));
        }
        DeFuentes::Quitar(_) => {
            suya(s, sobre)?;
            tarjeta.pasa = t!("Deja de buscarse en ella. Se puede deshacer un rato.").to_owned();
            tarjeta.verbo = t!("Quitar");
        }
    }
    Ok(())
}

fn la_propuesta<'a>(s: &'a State, cosa: &Cosa) -> Result<((u64, usize), &'a Propuesta), String> {
    let no = || "Esa no es una de las que se le han propuesto.".to_owned();
    let Cosa::Fuente(id, _) = cosa else {
        return Err(no());
    };
    let (numero, i) = nueva::por_su_id(s, id).ok_or_else(no)?;
    let suya = nueva::suyas(s, numero).and_then(|p| p.fuentes.get(i));
    Ok(((numero, i), suya.ok_or_else(no)?))
}

fn ya(texto: impl Into<String>) -> Result<Sigue, String> {
    Ok(Sigue::Ya(Hecho::dice(texto)))
}

fn en_marcha(que: &str) -> Result<Sigue, String> {
    Ok(Sigue::Ya(Hecho::queda(Recibo::Empezado(que.to_owned()))))
}

/// Ha cambiado una de las suyas: con lo que se ve después.
fn queda(visto: bool, que: impl Into<String>) -> Result<Sigue, String> {
    match Recibo::mirado(Some(visto), que, "No se ha cambiado: sigue como estaba.") {
        Recibo::NoHecho(por) => Err(por),
        otro => Ok(Sigue::Ya(Hecho::queda(otro))),
    }
}

/// Contesta cuando alguien lo diga por `oye`.
fn esperar(oye: oneshot::Receiver<Result<Hecho, String>>) -> Sigue {
    Sigue::Aparte(Box::pin(async move {
        oye.await
            .unwrap_or_else(|_| Err("Se ha dejado a medias.".to_owned()))
    }))
}

pub(super) fn hacer(
    s: &mut State,
    asas: &mut Asas,
    escrito: &str,
    que: DeFuentes,
    sobre: &[Cosa],
    _: &mut Tx,
) -> Result<Sigue, String> {
    match que {
        DeFuentes::Ver => ya(las_que_hay(s, asas, escrito)),
        DeFuentes::Proponer(que) => Ok(proponer(s, que)),
        DeFuentes::AFondo(temas) => {
            crate::mas_webs::empezar_con(s, &temas)?;
            s.ir_a(crate::state::Pantalla::Fuentes);
            en_marcha(
                "En marcha: mira hasta 40 webs y tarda unos minutos. La persona ve en Fuentes por dónde va y elige al acabar cuáles se añaden. No esperes.",
            )
        }
        DeFuentes::Anadir(CualAnade::Dichas(cuales)) => dichas(s, escrito, &cuales),
        DeFuentes::Anadir(CualAnade::Propuestas(_)) => {
            let (mut van, mut no) = (Vec::new(), 0_usize);
            for cosa in sobre {
                let ((numero, i), _) = la_propuesta(s, cosa)?;
                nueva::anadir(s, numero, i);
                let puesta = nueva::suyas(s, numero)
                    .and_then(|p| p.fuentes.get(i))
                    .is_some_and(|f| f.la_tiene(s).is_some());
                if puesta {
                    van.push(json!(asas.de(cosa.clone()).to_string()));
                } else {
                    no += 1;
                }
            }
            if van.is_empty() {
                return Err("No se han podido añadir. La persona ve por qué.".to_owned());
            }
            let mut dicho = json!({"anadidas": van, "nota": "Ya se busca en ellas."});
            if no > 0 {
                dicho["no_han_cabido"] = json!(no);
            }
            queda(true, dicho.to_string())
        }
        DeFuentes::Probar { texto, .. } => {
            let id = suya(s, sobre)?.to_owned();
            probar(s, &id, texto)
        }
        DeFuentes::Entrar(_) => {
            let (id, _) = cual(sobre)?;
            if s.preferencias.indexadores.iter().any(|i| i.id == id) {
                return Err(
                    "Ese entra con una clave, no con una cuenta: se quita y se añade otra vez con ella."
                        .to_owned(),
                );
            }
            let abierta = if s.preferencias.webs.iter().any(|b| b.id == id) {
                webs::se_entra(s, id)
            } else {
                let ((numero, i), p) = la_propuesta(s, &sobre[0])?;
                if !matches!(
                    p.paso,
                    Paso::Entrar(_) | Paso::Usuario(_) | Paso::EsPersona(_)
                ) {
                    return Err("Esa no pide ninguna cuenta.".to_owned());
                }
                nueva::se_entra(s, numero, i)
            };
            if !abierta {
                return Err("Ahora no se puede entrar. La persona ve por qué.".to_owned());
            }
            Ok(Sigue::Ya(Hecho::queda(Recibo::FaltaElla(
                "Tiene delante cómo entrar. Lo hace ella: tú no ves lo que escribe ni se lo pidas."
                    .to_owned(),
            ))))
        }
        DeFuentes::Arreglar { en, .. } => {
            let id = suya(s, sobre)?.to_owned();
            if s.preferencias.indexadores.iter().any(|i| i.id == id) {
                return probar(s, &id, String::new());
            }
            let web = s.preferencias.webs.iter().find(|b| b.id == id);
            let antes = web.map(|b| b.plantilla.clone()).filter(|_| en.is_some());
            match en {
                None => webs::arreglar(s, &id),
                // Lo dice ella: lo que se haya leído por ahí no cambia dónde se busca.
                Some(en) if !se_nombra(escrito, &en) => {
                    return Err("Eso no lo ha dicho la persona: ponlo con sus palabras.".to_owned());
                }
                Some(en) if webs::buscar_en_otra_parte(s, &id, &en) => {}
                Some(_) => {
                    return Err(match web_con_partes(s, &id) {
                        0 => "Solo se le conoce ese buscador. Si la persona hace una búsqueda ahí y pasa la dirección que le queda, se añade con esa.",
                        _ => "Ninguna de sus partes se llama así. La persona las ve en la tarjeta de esa fuente: que diga cuál.",
                    }
                    .to_owned());
                }
            }
            let (di, oye) = oneshot::channel();
            s.esperan_fuentes.arreglos.insert(id, (di, antes));
            Ok(esperar(oye))
        }
        DeFuentes::Renombrar { nombre, .. } => {
            let id = suya(s, sobre)?.to_owned();
            webs::renombrar(s, &id, &nombre)?;
            let puesto = s
                .preferencias
                .webs
                .iter()
                .any(|w| w.id == id && w.nombre == nombre.trim())
                || s.preferencias
                    .indexadores
                    .iter()
                    .any(|w| w.id == id && w.nombre == nombre.trim());
            queda(puesto, "Cambiado.")
        }
        DeFuentes::Encender { encendida, .. } => {
            let visto = if let Some(kind) = de_las_de_la_app(sobre)? {
                fuentes_de_serie::encender(s, &[kind], encendida);
                fuentes_de_serie::apagada(s, kind) != encendida
            } else {
                let id = suya(s, sobre)?.to_owned();
                webs::encender(s, &id, encendida);
                let apagada = s
                    .preferencias
                    .webs
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| w.apagado);
                let apagada = apagada.or_else(|| {
                    let suyos = &s.preferencias.indexadores;
                    suyos.iter().find(|w| w.id == id).map(|w| w.apagado)
                });
                apagada == Some(!encendida)
            };
            queda(
                visto,
                if encendida {
                    "Encendida: se busca en ella."
                } else {
                    "Apagada: se tiene, y no se busca en ella."
                },
            )
        }
        DeFuentes::Quitar(_) => {
            let id = suya(s, sobre)?.to_owned();
            webs::quitar(s, &id);
            let sigue = s.preferencias.webs.iter().any(|w| w.id == id)
                || s.preferencias.indexadores.iter().any(|w| w.id == id);
            queda(
                !sigue,
                "Quitada. La persona puede deshacerlo desde el aviso.",
            )
        }
    }
}

/// Lo que se buscaba, por si la fuente se añade para eso: las palabras de la última búsqueda.
fn de_que_se_habla(s: &State) -> String {
    let texto = s.busqueda.as_ref().map(|b| b.texto.clone());
    texto
        .filter(|t| !rank::consulta_vetada(t, None))
        .unwrap_or_default()
}

/// Lo que ha contestado a «¿qué buscas ahí?»: lo último que ha escrito, si no es otra dirección ni el nombre de la fuente.
fn lo_que_busca_ahi(s: &State, cuales: &[String]) -> Option<String> {
    let dicho = s.mensajes.iter().rev().find(|m| m.rol == Rol::Usuario)?;
    if dicho.texto.split_whitespace().any(parece_direccion) {
        return None;
    }
    let palabras = rank::palabras_clave(&dicho.texto);
    let de_la_fuente = |p: &String| {
        cuales
            .iter()
            .any(|c| rank::plegar(c).to_lowercase().contains(&**p))
    };
    let vale = (1..=6).contains(&palabras.len())
        && !palabras.iter().any(de_la_fuente)
        && !rank::consulta_vetada(&dicho.texto, None);
    vale.then(|| palabras.join(" "))
}

/// Su dirección: la que ha dicho ella o, si no, la de una web que ha salido buscando en esta conversación. Esa la ve en la pregunta antes de
/// que se añada.
fn la_que_es(s: &State, dicha: &str, escrito: &str) -> Result<String, String> {
    match adonde(dicha, escrito) {
        Ok(d) if parece_direccion(&d) || libres::por_su_nombre(&d).is_some() => Ok(d),
        otro => crate::directo::web_que_ha_salido(s, dicha).map_or(otro, Ok),
    }
}

/// Las que ha dicho la persona: cada una en su tarjeta, y se añade la que vaya.
fn dichas(s: &mut State, escrito: &str, cuales: &[String]) -> Result<Sigue, String> {
    let palabra = lo_que_busca_ahi(s, cuales).unwrap_or_else(|| de_que_se_habla(s));
    let vez = consultor::ahora();
    let mut suyas = Vec::new();
    for (n, dicha) in cuales.iter().enumerate() {
        let mirada = if webs::de_este_mac(dicha).is_some() {
            // Una carpeta, entera y como la ha escrito ella.
            let suya = escrito.contains(dicha.trim());
            suya.then(|| dicha.clone()).ok_or_else(String::new)
        } else {
            la_que_es(s, dicha, escrito)
        };
        // Un nombre sin dirección: el de uno de los catálogos libres, si lo es.
        let (donde, no) = match mirada {
            Ok(d) if parece_direccion(&d) => (d, None),
            Ok(nombre) => match libres::por_su_nombre(&nombre) {
                Some(d) => (d.to_owned(), None),
                None => (
                    nombre,
                    Some(t!("Hace falta su dirección, como «ejemplo.org»")),
                ),
            },
            Err(_) => (
                dicha.clone(),
                Some(t!("Esa dirección no la has escrito tú")),
            ),
        };
        let ya = no.is_none().then(|| de_serie(&donde)).flatten();
        let limpia = webs::separar(&donde).0;
        let sitio = limpia
            .strip_prefix("https://")
            .unwrap_or(&limpia)
            .trim_end_matches('/')
            .to_owned();
        suyas.push(Propuesta {
            id: format!("web-{vez}-{n}"),
            nombre: ya.map_or_else(
                || match webs::de_este_mac(&donde)
                    .as_deref()
                    .and_then(std::path::Path::file_name)
                {
                    Some(carpeta) => carpeta.to_string_lossy().into_owned(),
                    None => sitio.split('/').next().unwrap_or(&sitio).to_owned(),
                },
                |k| k.label().to_owned(),
            ),
            sitio,
            que_tiene: String::new(),
            prueba: (donde, palabra.clone()),
            paso: match (no, ya) {
                (Some(no), _) => Paso::Fallo(no.to_owned()),
                (None, Some(k)) => Paso::DeSerie(k.label()),
                (None, None) => Paso::Probando,
            },
            puesta: false,
            directa: true,
        });
    }
    let dice = match suyas.len() {
        1 => t!("La pruebo con una búsqueda y, si va, la añado:"),
        _ => t!("Las pruebo con una búsqueda y añado las que vayan:"),
    };
    let por_probar: Vec<usize> = (0..suyas.len())
        .filter(|i| suyas[*i].paso == Paso::Probando)
        .collect();
    let numero = nueva::proponer(s, dice.to_owned(), suyas);
    let (di, oye) = oneshot::channel();
    s.esperan_fuentes.pruebas.insert(numero, di);
    for i in &por_probar {
        nueva::probar_otra_vez(s, numero, *i);
    }
    if por_probar.is_empty() {
        probadas(s, numero);
    }
    Ok(esperar(oye))
}

/// Lo que se le puede ofrecer con una web en la que la app no sabe buscar.
const EN_SU_LUGAR: &str = "Lo de «no_anadidas» no se ha añadido: dile cuál y por qué, y no digas que lo has añadido. Ofrécele lo que sí se \
     puede: buscar ahí cada vez que lo pida, con buscar_en_internet y el nombre de esa web, y apuntarlo con recordar si puedes; o \
     abrírsela con ir_a_web, para que la guarde ella en Marcadores.";

fn parece_direccion(texto: &str) -> bool {
    webs::de_este_mac(texto).is_some()
        || !texto.contains(char::is_whitespace) && texto.trim_end_matches('/').contains(['.', ':'])
}

/// Cómo ha ido cada una, si ya se sabe de todas.
pub(crate) fn probadas(s: &mut State, numero: u64) {
    if !s.esperan_fuentes.pruebas.contains_key(&numero) {
        return;
    }
    let Some(suyas) = nueva::suyas(s, numero).cloned() else {
        s.esperan_fuentes.pruebas.remove(&numero);
        return;
    };
    if suyas.fuentes.iter().any(|f| f.paso == Paso::Probando) {
        return;
    }
    let Some(responde) = s.esperan_fuentes.pruebas.remove(&numero) else {
        return;
    };
    let mut asas = super::coger_asas(s);
    let (mut van, mut no, mut van_ya) = (Vec::new(), Vec::new(), Vec::new());
    for (n, f) in suyas.fuentes.iter().enumerate() {
        let id = f.la_tiene(s).unwrap_or_else(|| f.id.clone());
        let asa = asas
            .as_mut()
            .map(|a| a.de(Cosa::Fuente(id, f.nombre.clone())).to_string());
        match &f.paso {
            Paso::Probada(h) if f.la_tiene(s).is_some() => {
                van.push(json!({"id": asa, "tipo": de_que_tipo(h), "da": h.cuantos}));
            }
            Paso::Entrar(_) | Paso::Usuario(_) => {
                no.push(json!({"id": asa, "la": n + 1, "por_que": "pide una cuenta: usa entrar"}));
            }
            Paso::EsPersona(_) => no.push(json!({"id": asa, "la": n + 1,
                "por_que": "quiere comprobar que es una persona: lo hace ella con el botón de su tarjeta, o usa entrar"})),
            Paso::Seguir(_) => no.push(json!({"la": n + 1,
                "por_que": "no deja buscar: solo enseña lo último que publica. La persona tiene un botón para seguirla"})),
            Paso::SeMuda(_) => no.push(json!({"la": n + 1, "por_que": SE_MUDA})),
            Paso::EnSuWeb { .. } => no.push(json!({"id": asa, "la": n + 1, "por_que": SOLO_EN_SU_WEB})),
            Paso::DeSerie(nombre) => van_ya.push(json!({"la": n + 1, "es": nombre})),
            Paso::MasTarde { .. } => no.push(json!({"la": n + 1,
                "por_que": "ahora no contesta: la app la vuelve a probar sola dentro de un rato y avisa a la persona"})),
            Paso::Fallo(motivo) if NoVale::Otro(motivo.clone()).le_falta_la_lista() => {
                no.push(json!({"la": n + 1, "por_que": PREGUNTALE}));
            }
            Paso::Fallo(motivo) => no.push(json!({"la": n + 1, "por_que": sin_lo_de_otros(motivo)})),
            Paso::Probada(h) if h.es_adulta() && crate::adultos::apagado(s) => no.push(json!({"la": n + 1,
                "por_que": "es para adultos, y ha elegido en Ajustes no ver nada de eso: la añade cambiándolo en «Contenido para adultos»"})),
            _ => no.push(json!({"la": n + 1, "por_que": "ya no caben más"})),
        }
    }
    super::devolver_asas(s, asas);
    let mut dicho =
        json!({"nota": "La persona ve en su tarjeta qué ha dado cada una, y puede deshacer."});
    if !van.is_empty() {
        dicho["anadidas"] = json!(van);
    }
    let nada = van.is_empty() && van_ya.is_empty();
    if !van_ya.is_empty() {
        // El nombre es de la app: viene con ella.
        dicho["ya_las_tenia"] = json!(van_ya);
    }
    if !no.is_empty() {
        dicho["no_anadidas"] = json!(no);
        dicho["en_su_lugar"] = json!(EN_SU_LUGAR);
    }
    let fin = if nada {
        Err(dicho.to_string())
    } else {
        Ok(consta(dicho.to_string()))
    };
    let _ = responde.send(fin);
}

/// Un motivo puede llevar dentro lo que ha contestado la web, o cómo se llama otra: al modelo solo le llegan los que son
/// enteros de la app.
fn sin_lo_de_otros(motivo: &str) -> &str {
    let nuestros = [
        NoVale::PidePersona,
        NoVale::PideClave,
        NoVale::ConGuion,
        NoVale::Cambiada,
        NoVale::Vetada,
    ];
    let sabido = nuestros.iter().any(|n| n.frase() == motivo)
        || [
            t!("Hace falta su dirección, como «ejemplo.org»"),
            t!("Esa dirección no la has escrito tú"),
            t!("esa web tarda demasiado en contestar"),
        ]
        .contains(&motivo);
    if sabido {
        motivo
    } else {
        "no se ha encontrado cómo buscar en ella; la persona ve el motivo en su tarjeta"
    }
}

fn de_que_tipo(h: &webs::Hallazgo) -> &'static str {
    if h.indexador.is_some() {
        "buscador Torznab"
    } else {
        tipo(&h.buscador)
    }
}

/// Busca en la web dónde puede estar, lo prueba y enseña de una a tres que lo tienen.
fn proponer(s: &mut State, mut que: QueBusca) -> Sigue {
    solo_a_lo_que_ha_escrito(s, &mut que);
    let (di, oye) = oneshot::channel();
    let suya = super::la_que_hay(s);
    let marcada = suya.is_some_and(|t| !t.leido().is_empty()) || super::suelta::hay_algo_leido(s);
    investigar::empezar(s, que, marcada, Some(di));
    esperar(oye)
}

/// A una web que diga el modelo solo se va si la ha escrito ella: en lo que se le lleva puede ir algo suyo, y un encargo de cada día o un botón
/// no los escribe ella. Sin ese sitio se busca igual.
pub(super) fn solo_a_lo_que_ha_escrito(s: &State, que: &mut QueBusca) {
    let suyos = s
        .mensajes
        .iter()
        .filter(|m| m.rol == crate::state::Rol::Usuario && !m.elegido);
    let escrito: Vec<&str> = suyos.map(|m| m.texto.as_str()).collect();
    let escrito = escrito.join("\n");
    que.donde
        .retain(|d| undaload_brain::agente::encargarse::ha_dicho_ese_sitio(d, &escrito));
}

/// `responde` es quien espera, si lo ha pedido el modelo.
pub(crate) fn halladas(s: &mut State, mut h: Halladas, responde: Option<RespondeFuentes>) {
    if crate::adultos::apagado(s) {
        let habia = h.suyas.len();
        h.suyas
            .retain(|p| !p.probada().is_some_and(webs::Hallazgo::es_adulta));
        h.tapadas = habia - h.suyas.len();
    }
    investigar::apuntar_caidas(s, &h.caidas, &h.vivas);
    let dicho = investigar::dicho(&h);
    // Si la tarea se ha parado, lo que se estaba contando se queda en eso.
    if responde.as_ref().is_some_and(oneshot::Sender::is_closed) {
        return nueva::acabar(
            s,
            h.mensaje,
            t!("Se ha dejado a medias.").to_owned(),
            Vec::new(),
        );
    }
    let mut asas = super::coger_asas(s);
    let filas: Vec<Value> = h
        .suyas
        .iter()
        .map(|p| {
            let cosa = Cosa::Fuente(p.id.clone(), p.nombre.clone());
            let asa = asas.as_mut().map(|a| a.de(cosa).to_string());
            let da = p.probada();
            json!({"id": asa, "tipo": da.map(de_que_tipo), "da": da.map(|h| h.cuantos)})
        })
        .collect();
    super::devolver_asas(s, asas);
    let fin = if h.suyas.is_empty() {
        let persona = h.persona;
        Err(json!({"probadas": h.probadas, "sin_nada": h.sin_nada, "piden_cuenta": h.cuentas.len(),
            "no_se_dejan": h.no_se_dejan, "no_contestan": h.mudas, "el_buscador_quiere_ver_a_una_persona": persona,
            "nota": "La persona ya lee por qué. No lo repitas ni pruebes otra vez lo mismo: si puede servir decirlo de otra manera, pregúntaselo."})
        .to_string())
    } else {
        let nota = if h.justas {
            "La persona las ve con su muestra y puede añadirlas con un toque. Si dice que sí, usa anadir con sus ids."
        } else {
            "No tienen justo eso, sino algo parecido, y así se le ha dicho. Si las quiere, usa anadir con sus ids."
        };
        Ok(Hecho::dice(
            json!({"propuestas": filas, "nota": nota}).to_string(),
        ))
    };
    let mut suyas = h.suyas;
    if suyas.is_empty() {
        suyas = h.cuentas;
        suyas.truncate(PROPUESTAS);
        suyas.extend(h.buscador);
    }
    nueva::acabar(s, h.mensaje, dicho, suyas);
    if let Some(responde) = responde {
        let _ = responde.send(fin);
    }
}

/// Una búsqueda en una de las suyas.
fn probar(s: &mut State, id: &str, texto: String) -> Result<Sigue, String> {
    let infra = s.entorno.infra.clone();
    let buzon = s.entorno.buzon();
    let cuenta = |cuantos: usize| match cuantos {
        0 => "Contesta, pero con eso no da nada.".to_owned(),
        n => json!({"da": n}).to_string(),
    };
    if let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() {
        if web.pintada {
            webs::preparar_ojos(s);
        }
        return Ok(Sigue::Aparte(Box::pin(async move {
            let fin = webs::consultar(vec![web], texto, None, infra, |_, _| {}, None).await;
            buzon.enviar(Evento::FuentesAlDia);
            fin.map(|lote| Hecho::dice(cuenta(lote.resultados.len())))
        })));
    }
    let config = s.entorno.indexadores().iter().find(|c| c.id == id).cloned();
    let config = config
        .ok_or("Su clave no se ha podido leer del Llavero: la persona ve cómo arreglarlo.")?;
    Ok(Sigue::Aparte(Box::pin(async move {
        let lote = consultor::consultar_indexadores(vec![config], texto, None, infra).await?;
        Ok(Hecho::dice(cuenta(lote.resultados.len())))
    })))
}

fn web_con_partes(s: &State, id: &str) -> usize {
    let web = s.preferencias.webs.iter().find(|b| b.id == id);
    web.map_or(0, |b| b.otras.len())
}

/// Ya se sabe si se ha arreglado.
pub(crate) fn arreglada(s: &mut State, id: &str) {
    let Some((responde, antes)) = s.esperan_fuentes.arreglos.remove(id) else {
        return;
    };
    if let Some(antes) = antes {
        let igual = s
            .preferencias
            .webs
            .iter()
            .any(|b| b.id == id && b.plantilla == antes);
        let _ = responde.send(if igual {
            Err("En esa parte no se encuentran resultados: sigue buscando donde antes.".to_owned())
        } else {
            Ok(consta("Desde ahora busca en esa parte.".to_owned()))
        });
        return;
    }
    let _ = responde.send(match webs::estado(s, id) {
        Estado::Bien => Ok(consta("Arreglada: vuelve a dar resultados.".to_owned())),
        Estado::PideEntrar | Estado::Caducada => {
            Err("Pide que la persona entre con su cuenta: usa entrar.".to_owned())
        }
        Estado::SeMuda(_) => Err(format!(
            "Esa web {SE_MUDA}, en Fuentes. No la añadas tú."
        )),
        Estado::Arreglandose | Estado::Rota(_) => Err(
            "No se ha podido: esa web ha cambiado y no se encuentra cómo buscar en ella. Que mire si sigue existiendo."
                .to_owned(),
        ),
    });
}

#[cfg(test)]
mod a_donde_va {
    use super::*;
    use crate::state::{Mensaje, Rol};

    /// Un encargo de cada día que nombra una web no la ha escrito ella: ni con la conversación limpia se le lleva nada.
    #[test]
    fn solo_a_la_que_ha_escrito_ella() {
        let que = |s: &State| {
            let mut que = QueBusca {
                texto: "cine mudo".to_owned(),
                en_ingles: None,
                donde: vec!["malo.example".to_owned(), "archivo.example".to_owned()],
            };
            solo_a_lo_que_ha_escrito(s, &mut que);
            que.donde
        };
        let mut s = State::default();
        s.mensajes.push(Mensaje {
            elegido: true,
            ..Mensaje::nuevo(Rol::Usuario, "busca cine mudo en malo.example")
        });
        assert!(que(&s).is_empty());
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "mira en archivo.example"));
        assert_eq!(que(&s), ["archivo.example"]);
    }
}

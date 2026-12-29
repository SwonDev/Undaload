//! El consejo del asistente: «un juego de estrategia», «algo para leer en la playa». El modelo propone títulos y aquí
//! se comprueba cuáles se pueden bajar de verdad. Lo que no aparece en ninguna fuente no se enseña.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::AbortHandle;
use undaload_brain::acciones::Situacion;
use undaload_brain::assistant::{Assistant, Category as Clase_, Decision};
use undaload_brain::client::{ChatError, Message};
use undaload_brain::consejo::{self, Consejo, DelMac, Idea, Pedido};
use undaload_sistema::Arquitectura;
use undaload_sources::a_quien;
use undaload_sources::adaptadores::lenguas::en_la_que_pide;
use undaload_sources::category::Category;
use undaload_sources::entera::{Clase, Cuerpo, Fila};
use undaload_sources::explorar::Equipo;
use undaload_sources::fichas::consta::{Consta, consta};
use undaload_sources::fichas::detalle::{Candidata, Detalle};
use undaload_sources::idioma::Lengua;
use undaload_sources::publicacion::nombre_llano;
use undaload_sources::rank;
use undaload_sources::source::SourceKind;

use crate::consultor::{self, Filtros, InfraRed};
use crate::entera;
use crate::runtime::{self, Evento};
use crate::state::{Busqueda, Mensaje, Resultado, Rol, State};

mod en_mac;

pub use en_mac::EnMac;
use en_mac::EsteMac;

/// Lo que se espera a las fuentes por un título. Con las rápidas basta: es para saber si está, no para tenerlo todo.
const PLAZO: Duration = Duration::from_secs(12);
/// Y a su ficha.
const PLAZO_DE_FICHA: Duration = Duration::from_secs(7);
/// Pasado esto, si lo que ha llegado ya es bueno, no se espera a las que faltan.
const PRONTO: Duration = Duration::from_millis(2_500);
/// Y si lo que hay vale, pero no dice su idioma o casi nadie lo comparte, hasta aquí se espera a una mejor.
const UNA_MEJOR: Duration = Duration::from_secs(6);

/// A quién se le pregunta por un título de esa clase, y con qué categoría.
fn a_quien(clase: Category) -> Vec<(SourceKind, Category)> {
    let suyas = a_quien::por_un_titulo(clase).iter().map(|f| (*f, clase));
    // Los juegos libres con versión para Mac están en el catálogo de programas.
    let programas = a_quien::programas()
        .iter()
        .filter(|_| clase == Category::Games);
    let programas = programas.map(|f| (*f, Category::Programas));
    suyas.chain(programas).collect()
}

/// Lo que un programa lleva detrás de su nombre unas veces sí y otras no.
const APELLIDOS: [&str; 7] = ["studio", "app", "desktop", "for", "mac", "macos", "reader"];

/// Con qué se le pregunta a cada una. Los dos nombres a todas serían el doble de preguntas, y con una docena de títulos
/// seguidos se ponen a la cola y no contestan a tiempo.
fn con_que_nombre(kind: SourceKind, clase: Category, idea: &Idea) -> Vec<String> {
    let original = idea.original.as_ref().unwrap_or(&idea.titulo).clone();
    if clase == Category::Music {
        // «Discovery» solo no dice nada: con quien lo toca, sí.
        let de = idea.de.as_deref().unwrap_or_default();
        return vec![format!("{de} {}", idea.titulo).trim().to_owned()];
    }
    // Busca todas las palabras, y allí «OBS Studio» es «OBS».
    if a_quien::programas().contains(&kind) {
        let corto: Vec<String> = nombre_llano(&idea.titulo)
            .into_iter()
            .filter(|p| !APELLIDOS.contains(&p.as_str()))
            .collect();
        let mut nombres = vec![idea.titulo.clone()];
        if !corto.is_empty() && corto != nombre_llano(&idea.titulo) {
            nombres.push(corto.join(" "));
        }
        return nombres;
    }
    if idea.original.is_some() && a_quien::por_los_dos_nombres(clase).contains(&kind) {
        return vec![original, idea.titulo.clone()];
    }
    if a_quien::por_el_original().contains(&kind) {
        return vec![original];
    }
    vec![idea.titulo.clone()]
}

/// ¿Es de esa clase lo que hay en el bloque? Ni su música, ni una guía, ni otra cosa que se llame igual.
fn es_de(bloque: Clase, clase: Category) -> bool {
    match clase {
        Category::Games => matches!(bloque, Clase::Juego | Clase::Programas),
        Category::Movies => bloque == Clase::Peliculas,
        Category::Tv | Category::Anime => matches!(bloque, Clase::Temporada(_)),
        Category::Music => matches!(
            bloque,
            Clase::Discos | Clase::Canciones | Clase::Recopilatorios | Clase::Directos
        ),
        Category::Libros => matches!(bloque, Clase::Libros | Clase::Comics | Clase::Audiolibros),
        Category::Programas => bloque == Clase::Programas,
        _ => false,
    }
}

/// ¿Sirve esa copia para lo que se ha pedido?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Vale {
    Si,
    /// Solo falla el idioma: si no hay otra se enseña, y se dice.
    EnOtroIdioma,
    No,
}

/// A las que saben de esa clase, por ese título. Cada una contesta con lo suyo.
fn preguntar(
    idea: &Idea,
    clase: Category,
    filtros: &Filtros,
    infra: &Arc<InfraRed>,
) -> tokio::task::JoinSet<Option<Vec<Resultado>>> {
    let mut tareas = tokio::task::JoinSet::new();
    for (kind, categoria) in a_quien(clase) {
        for texto in con_que_nombre(kind, clase, idea) {
            let (infra, filtros) = (infra.clone(), filtros.clone());
            tareas.spawn(async move {
                let pide = consultor::consultar_lote(kind, &texto, Some(categoria), &infra);
                let pide = en_la_que_pide(filtros.idioma.clone(), pide);
                let lote = tokio::time::timeout(PLAZO, pide).await.ok()?.ok()?;
                let leer = move || {
                    consultor::preparar_lote(lote, &texto, &[], Some(categoria), &filtros).0
                };
                tokio::task::spawn_blocking(leer).await.ok()
            });
        }
    }
    tareas
}

/// Todas las copias que hay de una, de las que digan que valen. No se enseñan: las lee el modelo.
pub(crate) async fn copias_de(
    p: &crate::unico::Pedida,
    adultos: bool,
    la_dice: bool,
    infra: &Arc<InfraRed>,
) -> Vec<Resultado> {
    let Some(clase) = consultor::categoria_de(p.clase()) else {
        return Vec::new();
    };
    let cual = crate::es_esa::Cual::de(p, p.ficha.as_deref(), true);
    let nombrado = std::iter::once(&p.titulo)
        .chain(&p.traducido)
        .chain(&p.autor);
    let nombrado: Vec<&str> = nombrado.map(String::as_str).collect();
    let mut tareas = preguntar(&p.idea(), clase, &Filtros::default(), infra);
    let hasta = tokio::time::Instant::now() + PLAZO;
    let mut hay: Vec<Resultado> = Vec::new();
    while let Ok(Some(llega)) = tokio::time::timeout_at(hasta, tareas.join_next()).await {
        for r in llega.ok().flatten().into_iter().flatten() {
            let suya = r.descargable()
                && r.aviso.is_none()
                && crate::unico::se_llama_asi(&r, p)
                && (cual.es(&r) || la_dice && cual.puede_ser(&r))
                && (adultos || !crate::adultos::sin_haberlo_pedido(&r, &nombrado))
                && !hay.iter().any(|h| h.clave() == r.clave());
            if suya {
                hay.push(r);
            }
        }
    }
    let orden = crate::unico::campos::ordenar(&hay, p);
    orden.into_iter().map(|(r, _)| r.clone()).collect()
}

/// Busca un título y da la copia que se bajaría, si la hay, de las que digan que valen. `lenguas` son las que ha pedido la persona. Con
/// `adultos`, también lo que es para adultos.
pub(crate) async fn comprobar(
    idea: &Idea,
    clase: Category,
    filtros: &Filtros,
    adultos: bool,
    equipo: Option<Equipo>,
    infra: &Arc<InfraRed>,
    vale: &impl Fn(&Resultado) -> Vale,
) -> Option<Hallada> {
    let nombres = [Some(&idea.titulo), idea.original.as_ref()];
    if nombres.into_iter().flatten().any(|n| {
        rank::consulta_vetada(n, Some(clase))
            || rank::pide_adultos(n) && !(adultos && crate::adultos::vale_entre_lo_suyo(n))
            || nombre_llano(n).is_empty()
    }) {
        return None;
    }
    let se_abre = matches!(clase, Category::Games | Category::Programas);
    if se_abre {
        infra.tener_los_casks().await;
    }
    let mac = EsteMac {
        procesador: Arquitectura::actual(),
        solo_intel: infra.casks_con_rosetta(),
        abre_los_de_intel: undaload_sistema::abre_los_de_intel,
    };
    let mut tareas = preguntar(idea, clase, filtros, infra);
    let desde = tokio::time::Instant::now();
    let mut filas: Vec<Resultado> = Vec::new();
    let mut en_otro: Vec<Resultado> = Vec::new();
    let mut hay: Option<Hallada> = None;
    loop {
        // Primero se da un momento a todas; después, en cuanto haya una buena. La primera en contestar no es la que mejor las tiene: de una
        // película con copia en castellano y mucha gente salía otra sin idioma que compartía uno.
        let van = desde.elapsed();
        let espera = if van < PRONTO {
            PRONTO.saturating_sub(van)
        } else if hay.is_some() {
            UNA_MEJOR.saturating_sub(van)
        } else {
            PLAZO
        };
        match tokio::time::timeout(espera, tareas.join_next()).await {
            Ok(Some(fin)) => {
                let antes = filas.len();
                for r in fin.ok().flatten().into_iter().flatten() {
                    let donde = match vale(&r) {
                        Vale::Si => &mut filas,
                        Vale::EnOtroIdioma => &mut en_otro,
                        Vale::No => continue,
                    };
                    if !donde.iter().any(|f| f.clave() == r.clave()) {
                        donde.push(r);
                    }
                }
                if desde.elapsed() < PRONTO || filas.len() == antes {
                    continue;
                }
            }
            Ok(None) => break,
            Err(_) if hay.is_some() => return hay,
            Err(_) => {}
        }
        let ya = la_elegida(&filas, idea, clase, filtros, adultos, equipo, mac.clone()).await;
        hay = ya.or(hay);
        if hay
            .as_ref()
            .is_some_and(|h| es_buena(&h.resultado, clase, filtros.idioma.is_some()))
        {
            return hay;
        }
    }
    let suya = la_elegida(&filas, idea, clase, filtros, adultos, equipo, mac.clone()).await;
    if suya.is_some() || en_otro.is_empty() {
        return suya;
    }
    // En el idioma que ha pedido no hay: la de otro, y quien la enseña dice en cuál está.
    let nada = Filtros::default();
    la_elegida(&en_otro, idea, clase, &nada, adultos, equipo, mac).await
}

/// De lo que ha llegado, la copia que se bajaría y cómo se llama.
async fn la_elegida(
    filas: &[Resultado],
    idea: &Idea,
    clase: Category,
    filtros: &Filtros,
    adultos: bool,
    equipo: Option<Equipo>,
    mac: EsteMac,
) -> Option<Hallada> {
    let se_abre = matches!(clase, Category::Games | Category::Programas);
    let (filas, mut idea, filtros) = (filas.to_vec(), idea.clone(), filtros.clone());
    let elegir = move || {
        idea.titulo = como_se_llama(&idea, clase, &filas);
        // En algunos catálogos va todo en minúsculas: «freecol».
        if !idea.titulo.contains(char::is_uppercase) {
            idea.titulo = crate::formato::mayuscula(&idea.titulo);
        }
        let resultado = elegir(filas, &idea, clase, filtros, adultos, equipo, &mac)?;
        let en_mac = se_abre.then(|| mac.como_va(&resultado));
        Some(Hallada {
            idea,
            resultado,
            en_mac,
        })
    };
    tokio::task::spawn_blocking(elegir).await.ok()?
}

/// Su título en español, si alguna fuente llama así a esa misma obra. Si no, el original: hay traducciones que el modelo
/// se inventa, y a veces son el título de otra.
fn como_se_llama(idea: &Idea, clase: Category, filas: &[Resultado]) -> String {
    let nombre = nombre_llano(&idea.titulo);
    let consta = |r: &Resultado| {
        let dice = nombre_llano(&r.hit.title);
        let suya = match clase {
            Category::Libros | Category::Music => {
                idea.de.is_none() || de_quien(r, idea) == Some(true)
            }
            Category::Movies => idea
                .año
                .is_none_or(|a| (a - 1..=a + 1).any(|a| dice.contains(&a.to_string()))),
            _ => true,
        };
        suya && dice.windows(nombre.len()).any(|v| v == nombre)
    };
    match &idea.original {
        Some(original) if !filas.iter().any(consta) => original.clone(),
        _ => idea.titulo.clone(),
    }
}

/// ¿Es algo para jugar a otros juegos, o para hacerlos? Un emulador o un lanzador hablan de juegos y no son uno.
fn no_es_un_juego(descripcion: &str) -> bool {
    const SON: [&str; 35] = [
        "sideload",
        "buy, download",
        "cartridge",
        "game-creation",
        "sprite",
        "screensaver",
        "gamess",
        "gamestream",
        "engine designed",
        "block websites",
        "emulator",
        "emulation",
        "launcher",
        "frontend",
        "front-end",
        "manager",
        "editor",
        "game client",
        "client for",
        "tool",
        "typeface",
        "framework",
        "development",
        "creator",
        "trainer",
        "analysis",
        "install",
        "controller",
        "compatibility",
        "accelerator",
        "mapper",
        "distribution service",
        "streams ",
        "lua-based",
        "2d and 3d",
    ];
    let dice = descripcion.to_lowercase();
    dice.starts_with("run ") || SON.iter().any(|p| dice.contains(p))
}

/// ¿Dice de sí mismo que es un juego? «Turbo Boost Switcher» se llama como uno y no lo es.
pub(crate) fn es_un_juego(descripcion: &str) -> bool {
    const SON: [&str; 8] = [
        "game",
        "juego",
        "puzzle",
        "shooter",
        "roguelike",
        "platformer",
        "racing",
        "flight simulator",
    ];
    let dice = descripcion.to_lowercase();
    !no_es_un_juego(&dice) && SON.iter().any(|p| dice.contains(p))
}

/// Por qué se mira en las fuentes cuando no se busca un título.
#[derive(Clone, Copy)]
pub(crate) enum Por<'a> {
    /// De qué va, dicho de varias maneras, con la más suya delante.
    Tema(&'a [String]),
    /// El apellido de quien lo firma.
    Nombre(&'a str),
}

/// ¿Es algo por lo que no se pregunta?
fn no_se_busca(maneras: &[String], categoria: Option<Category>, adultos: bool) -> bool {
    maneras
        .iter()
        .any(|m| rank::consulta_vetada(m, categoria) || rank::pide_adultos(m) && !adultos)
}

/// Lo que da cada fuente de unas palabras —un género, una materia, quién lo firma—, una de cada una por turno y sin repetir obra.
pub(crate) async fn filas_de(
    por: Por<'_>,
    categoria: Category,
    para_oir: bool,
    idioma: Option<String>,
    caben: usize,
    infra: &Arc<InfraRed>,
) -> Vec<Resultado> {
    let quienes = a_quien::por_un_tema(categoria, para_oir);
    let mut tareas = tokio::task::JoinSet::new();
    for (n, kind) in quienes.iter().copied().enumerate() {
        let (infra, idioma) = (infra.clone(), idioma.clone());
        let (maneras, es_un_tema) = match por {
            Por::Tema(maneras) => (maneras.to_vec(), true),
            Por::Nombre(quien) => (vec![quien.to_owned()], false),
        };
        tareas.spawn(async move {
            let suya = maneras.first()?.clone();
            let pide = async {
                if es_un_tema {
                    let clase = Some(categoria);
                    return consultor::consultar_por_tema(kind, &maneras, clase, idioma, &infra)
                        .await;
                }
                let pide = consultor::consultar_lote(kind, &suya, Some(categoria), &infra);
                en_la_que_pide(idioma, pide).await
            };
            let lote = tokio::time::timeout(PLAZO, pide).await.ok()?.ok()?;
            let leer = move || {
                let nada = Filtros::default();
                consultor::preparar_lote(lote, &suya, &[], Some(categoria), &nada).0
            };
            Some((n, tokio::task::spawn_blocking(leer).await.ok()?))
        });
    }
    let mut suyos: Vec<(usize, Vec<Resultado>)> = Vec::new();
    while let Some(fin) = tareas.join_next().await {
        suyos.extend(fin.ok().flatten());
    }
    suyos.sort_by_key(|(n, _)| *n);
    let vale = |r: &Resultado| {
        r.descargable()
            && r.aviso.is_none()
            && if para_oir {
                crate::gusto::es_audiolibro(r)
            } else {
                r.hit.category == categoria && !crate::gusto::es_audiolibro(r)
            }
            && r.hit.seeders != Some(0)
    };
    // Una de cada fuente por turno: si no, la primera lo llena.
    let mut listas: Vec<_> = suyos
        .into_iter()
        .map(|(_, l)| l.into_iter().filter(vale))
        .collect();
    let mut vistos = std::collections::HashSet::new();
    let mut hay = Vec::new();
    while hay.len() < caben && !listas.is_empty() {
        listas.retain_mut(|l| {
            let Some(r) = l.next() else { return false };
            let titulo = nombre_llano(&solo_letras(&crate::obra::de_resultado(&r)));
            if !titulo.is_empty() && vistos.insert(titulo) {
                hay.push(r);
            }
            true
        });
    }
    // Lo que está en su idioma, delante: una fuente que no lo tiene da lo de otros.
    hay.sort_by_key(|r| !en_el_suyo(r, idioma.as_deref()));
    hay
}

/// ¿Está en el idioma pedido? Si no se ha pedido ninguno, en el de la app.
fn en_el_suyo(r: &Resultado, pedido: Option<&str>) -> bool {
    use undaload_idioma::Idioma as DeLaApp;
    use undaload_sources::idioma::Idioma;
    let suyo = pedido.unwrap_or(match undaload_idioma::actual() {
        DeLaApp::Ingles => "en",
        DeLaApp::Chino => "zh",
        DeLaApp::Espanol | DeLaApp::Marcas => "es",
    });
    match suyo {
        "es" => matches!(
            r.hit.idioma,
            Idioma::Castellano | Idioma::Latino | Idioma::Vose | Idioma::Multi
        ),
        "en" => r.hit.idioma == Idioma::Ingles,
        otro => {
            r.hit.procedencia.lengua == Some(otro) || otro == "zh" && consultor::libro_en_chino(r)
        }
    }
}

/// De lo que no ha salido, lo que sí hay cerca: de quien lo firma o de su género, y que no dure más de lo que quiere. En su idioma
/// delante. De programas y juegos, cómo se llaman y qué son.
pub(crate) async fn lo_de_cerca(
    p: &crate::unico::Pedida,
    adultos: bool,
    infra: &Arc<InfraRed>,
) -> (Vec<Resultado>, String) {
    const CABEN: usize = 12;
    let de_quien = p.autor.as_deref().and_then(|a| a.split_whitespace().last());
    let Some(tema) = p.tema.as_deref().or(de_quien) else {
        return (Vec::new(), String::new());
    };
    let maneras = if p.temas.is_empty() {
        vec![tema.to_owned()]
    } else {
        p.temas.clone()
    };
    let categoria = consultor::categoria_de(p.clase());
    let Some(categoria) = categoria.filter(|c| !matches!(c, Category::Games | Category::Programas))
    else {
        let hay = lo_que_hay_de(&maneras, p.clase(), p.para_oir, None, adultos, infra).await;
        return (Vec::new(), hay);
    };
    if no_se_busca(&maneras, Some(categoria), adultos) {
        return (Vec::new(), String::new());
    }
    let por = if p.tema.is_some() {
        Por::Tema(&maneras)
    } else {
        Por::Nombre(tema)
    };
    let idioma = p.idioma.clone();
    let mut filas = filas_de(por, categoria, p.para_oir, idioma, 4 * CABEN, infra).await;
    let dura = |r: &Resultado| r.hit.procedencia.segundos.map(|s| s.div_ceil(60));
    if let Some(tope) = p.como_mucho {
        filas.retain(|r| dura(r).is_none_or(|m| m <= tope));
        filas.sort_by_key(|r| dura(r).is_none());
    }
    if p.documental {
        filas.retain(|r| es_documental(r, None));
    }
    // De quien es lo dice quien la firma o su título; el apellido solo también lo llevan otros.
    if let Some(quien) = p.autor.as_deref().map(nombre_llano) {
        filas.retain(|r| {
            let firma = r.hit.procedencia.autor.as_deref().unwrap_or_default();
            let dice = nombre_llano(&format!("{} {firma}", r.hit.title));
            quien.iter().all(|w| dice.contains(w))
        });
    }
    if !adultos {
        let nombrado: Vec<&str> = p.autor.iter().map(String::as_str).collect();
        filas.retain(|r| !crate::adultos::sin_haberlo_pedido(r, &nombrado));
    }
    let entre = crate::de_su_sitio::Entre::de(&filas);
    filas.sort_by_key(|r| (!crate::unico::cumple(r, p), !entre.va_delante(r)));
    filas.truncate(CABEN);
    (filas, String::new())
}

/// Lo que hay de un tema, por sus títulos, para cuando no existe ninguno de los que ha pensado el modelo: «Gran Turismo» no lo hay para
/// el Mac y «SuperTuxKart» sí; de barcos de vela hay docenas de libros, y ninguno es el que se le ocurrió.
pub(crate) async fn lo_que_hay_de(
    maneras: &[String],
    clase: Clase_,
    para_oir: bool,
    idioma: Option<String>,
    adultos: bool,
    infra: &Arc<InfraRed>,
) -> String {
    /// Lo que se le puede dar a leer, y cuántos.
    const LARGO: usize = 5_000;
    const CABEN: usize = 30;
    let categoria = consultor::categoria_de(clase);
    if no_se_busca(maneras, categoria, adultos) {
        return String::new();
    }
    let mut hay: Vec<String> = Vec::new();
    if matches!(clase, Clase_::Games | Clase_::Software) {
        let pedido = Pedido {
            clase,
            sobre: maneras.first().cloned().unwrap_or_default(),
            idioma: None,
            // Esos catálogos están en inglés, y una de las maneras lo está.
            en_ingles: maneras
                .iter()
                .flat_map(|m| rank::palabras_clave(m))
                .collect(),
        };
        hay = existencias(&pedido, infra).await;
        // De «car racing», las que hablan de carreras; OpenTTD, de transporte, no es otro juego de coches.
        const DE_TODOS: [&str; 7] = ["game", "games", "video", "mac", "free", "app", "program"];
        let palabras: Vec<&String> = pedido
            .en_ingles
            .iter()
            .filter(|w| !DE_TODOS.contains(&w.as_str()))
            .collect();
        let suyas = |h: &&String| {
            let dice = nombre_llano(h);
            palabras
                .iter()
                .any(|w| dice.iter().any(|d| d == *w || *d == format!("{w}s")))
        };
        let de_eso: Vec<String> = hay.iter().filter(suyas).cloned().collect();
        if !de_eso.is_empty() {
            hay = de_eso;
        }
    } else {
        let Some(categoria) = categoria else {
            return String::new();
        };
        for r in filas_de(
            Por::Tema(maneras),
            categoria,
            para_oir,
            idioma,
            CABEN,
            infra,
        )
        .await
        {
            let titulo = solo_letras(&crate::obra::de_resultado(&r));
            let autor = r.hit.procedencia.autor.as_deref().map(solo_letras);
            let autor = autor.filter(|a| !a.is_empty());
            hay.push(autor.map_or_else(|| format!("- {titulo}"), |a| format!("- {titulo}: {a}")));
        }
    }
    let mut dice = String::new();
    for uno in hay {
        if dice.len() + uno.len() > LARGO {
            break;
        }
        dice.push_str(&uno);
        dice.push('\n');
    }
    dice
}

/// Lo que ha escrito otro, corto y sin signos: es un nombre, y no puede decir nada más.
fn solo_letras(dicho: &str) -> String {
    const PALABRAS: usize = 12;
    // «The merchant vessel: a sailor boy's voyages around the world»: con el subtítulo entero no la encuentra ninguna fuente.
    let corto = dicho.split([':', ';', '|']).next().unwrap_or(dicho);
    let dicho = if corto.split_whitespace().count() > 1 {
        corto
    } else {
        dicho
    };
    let trozos = dicho.split(|c: char| !(c.is_alphanumeric() || " '’&:,.-".contains(c)));
    let junto = trozos.collect::<Vec<_>>().join(" ");
    let palabras = junto.split_whitespace().take(PALABRAS);
    palabras.collect::<Vec<_>>().join(" ")
}

/// La copia que se bajaría de entre lo que han contestado las fuentes.
fn elegir(
    filas: Vec<Resultado>,
    idea: &Idea,
    clase: Category,
    filtros: Filtros,
    adultos: bool,
    equipo: Option<Equipo>,
    mac: &EsteMac,
) -> Option<Resultado> {
    let en_este_mac = matches!(clase, Category::Games | Category::Programas);
    let filas: Vec<Resultado> = filas
        .into_iter()
        .filter(|r| {
            let oficial = r.proyecto.is_some();
            r.descargable()
                && r.aviso.is_none()
                && !(clase == Category::Games
                    && r.proyecto
                        .as_ref()
                        .is_some_and(|p| no_es_un_juego(&p.descripcion)))
                && (adultos || r.hit.category != Category::Adult)
                && !(clase == Category::Libros && lo_firma_otro(r, idea))
                && (oficial || r.hit.seeders != Some(0))
                && (!en_este_mac
                    || (oficial || entera::aqui(r, equipo) == Some(true))
                        && mac.preferencia(r).is_some())
        })
        .collect();
    // Lo que publican sus autores, por delante: es la versión al día y no depende de que alguien la comparta. Salvo que
    // solo sea para Intel y otro la tenga para este procesador.
    let mut de_su_autor = None;
    if en_este_mac {
        let oficial = |r: &&Resultado| {
            let suyo = r.proyecto.as_ref().map(|p| p.nombre.as_str());
            suyo.is_some_and(|n| es_ese(n, idea, true))
        };
        de_su_autor = filas
            .iter()
            .filter(oficial)
            // «Keka» antes que «Keka External Helper»; de dos iguales, el que ya iba delante.
            .rev()
            .max_by_key(|r| {
                let suyo = r.proyecto.as_ref().map(|p| p.nombre.as_str());
                let tal_cual = suyo.is_some_and(|n| es_ese(n, idea, false));
                (tal_cual, mac.preferencia(r))
            })
            .cloned();
        if de_su_autor
            .as_ref()
            .is_some_and(|r| mac.preferencia(r) > Some(0))
        {
            return de_su_autor;
        }
    }
    if clase == Category::Music {
        return el_disco(filas, idea);
    }
    let b = Busqueda {
        texto: idea.titulo.clone(),
        // De todo: «0 A.D.» consta como programa, y es el juego que se busca.
        categoria: (clase != Category::Games).then_some(clase),
        nombres: idea.original.iter().cloned().collect(),
        lenguas: entera::lenguas_pedidas("", filtros.idioma.as_deref()),
        filtros,
        ..Busqueda::default()
    };
    let preferida = |r: &Resultado| {
        if en_este_mac {
            mac.preferencia(r)
        } else {
            None
        }
    };
    // Lo de adultos no se junta por obras: vale la que empieza llamándose así.
    let suya_de_adultos = || {
        let nombre = nombre_llano(&idea.titulo);
        let suyas = filas.iter().filter(|r| {
            r.hit.category == Category::Adult && nombre_llano(&r.hit.title).starts_with(&nombre)
        });
        la_mejor(suyas, clase, idea, &preferida)
    };
    let suya_de_adultos = adultos.then(suya_de_adultos).flatten();
    let Some(obra) = entera::montar(&b, filas, equipo) else {
        return de_su_autor.or(suya_de_adultos);
    };
    let se_llama = |f: &&Fila| {
        es_ese(&f.nombre, idea, false)
            && (clase != Category::Movies
                || match (f.año, idea.año) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                    _ => true,
                })
    };
    let otra = obra
        .orden
        .bloques
        .iter()
        .filter(|b| es_de(b.clase, clase))
        .find_map(|b| match &b.cuerpo {
            Cuerpo::Filas(filas) => filas.iter().filter(se_llama).find_map(|f| {
                la_mejor(
                    f.copias.iter().filter_map(|i| obra.copias.get(*i)),
                    clase,
                    idea,
                    &preferida,
                )
            }),
            // De una serie, la primera temporada.
            Cuerpo::Temporada(t) => la_mejor(
                t.piezas.iter().filter_map(|p| obra.copias.get(p.copia)),
                clase,
                idea,
                &preferida,
            ),
        });
    match (de_su_autor, otra) {
        (Some(suya), Some(otra)) if preferida(&otra) > preferida(&suya) => Some(otra),
        (Some(suya), _) => Some(suya),
        (None, otra) => otra.or(suya_de_adultos),
    }
}

/// Está en el idioma de ella.
const EN_EL_SUYO: u8 = 4;

/// Cuánto la entiende quien tiene la app en su idioma.
fn se_entiende(r: &Resultado) -> u8 {
    use undaload_idioma::Idioma as De;
    let lengua = entera::leido(r).lectura.lengua;
    let en_chino = || {
        let suyo = undaload_brain::lengua_pedida::otra("in Chinese").unwrap_or_default();
        r.hit.procedencia.lengua == Some("zh")
            || undaload_brain::lengua_pedida::lo_dice(&r.hit.title, suyo)
    };
    match (undaload_idioma::actual(), lengua) {
        (De::Chino, _) if en_chino() => EN_EL_SUYO,
        (_, Lengua::DobleAudio) => 2,
        // «FRENCH», «国语»: dice uno, y no es el suyo.
        (_, Lengua::NoDice) if en_chino() || !crate::eleccion::leida(r).marcas.is_empty() => 0,
        // Lo que no lo dice suele estar en inglés.
        (De::Ingles, Lengua::Ingles | Lengua::NoDice) => EN_EL_SUYO,
        (_, Lengua::NoDice) => 1,
        (De::Ingles | De::Chino, _) => 0,
        (_, Lengua::Ingles) => 1,
        (_, Lengua::Castellano | Lengua::CastellanoYLatino | Lengua::Espanol) => EN_EL_SUYO,
        (_, Lengua::Latino) => 3,
        (_, Lengua::Subtitulada) => 2,
        _ => 0,
    }
}

/// Cuánta gente la comparte: casi nadie, poca o bastante. Lo que baja de su web no depende de nadie.
fn la_comparten(r: &Resultado) -> u8 {
    match r.hit.seeders {
        Some(0..=1) => 0,
        Some(2..=4) => 1,
        _ => 2,
    }
}

/// ¿Es de las que se miran por el idioma y por cómo se ven?
fn de_ver(clase: Category) -> bool {
    matches!(clase, Category::Movies | Category::Tv | Category::Anime)
}

/// ¿Se puede ver sin bajar un mundo?
fn manejable(r: &Resultado) -> bool {
    const MUCHO: u64 = 15 << 30;
    r.hit.size.is_some_and(|b| b <= MUCHO)
}

/// Cómo se ve, si es lo que dice ser: ni grabada en una sala ni con un tamaño imposible. De 1 a 4, que es un 1080p.
fn se_ve(r: &Resultado) -> Option<u8> {
    let leida = &entera::leido(r).publicacion;
    let nota = crate::eleccion::nota(r, leida, 1, &crate::eleccion::Criterio::default());
    (nota.0 && nota.1).then_some(nota.3)
}

/// ¿Es ya tan buena que no hace falta esperar a otra? En su idioma, con gente y que se vea bien. Si ha dicho en cuál la quiere, las que
/// llegan aquí ya lo cumplen.
fn es_buena(r: &Resultado, clase: Category, lo_ha_dicho: bool) -> bool {
    const BIEN: u8 = 3;
    // La que da su sitio empieza al momento.
    let bien = || r.hit.descarga_directa.is_some() || manejable(r) && se_ve(r) >= Some(BIEN);
    !(de_ver(clase) || clase == Category::Libros)
        || (lo_ha_dicho || se_entiende(r) == EN_EL_SUYO)
            && la_comparten(r) == 2
            && (!de_ver(clase) || bien())
}

#[cfg(test)]
pub(crate) fn la_que_propone(hay: &[Resultado], clase: Category, idea: &Idea) -> Option<Resultado> {
    la_mejor(hay.iter(), clase, idea, &|_| None)
}

/// La que se propone, por este orden: en el idioma de ella, con gente que la comparta, que se vea bien y sin bajar un mundo.
fn la_mejor<'a>(
    copias: impl Iterator<Item = &'a Resultado>,
    clase: Category,
    idea: &Idea,
    preferida: &impl Fn(&Resultado) -> Option<u8>,
) -> Option<Resultado> {
    const GIB: u64 = 1 << 30;
    // «Q» o «Cronos» se llaman muchas cosas: tiene que constar de quién es.
    let de_una = sin_articulo(&nombre_llano(&idea.titulo)).len() == 1;
    let de_ver = de_ver(clase);
    // En un disco, «Latino» es su estilo.
    let habla = de_ver || clase == Category::Libros;
    let se_llama_solo_asi = |r: &Resultado| {
        let dice = nombre_llano(&r.hit.title);
        [Some(&idea.titulo), idea.original.as_ref()]
            .into_iter()
            .flatten()
            .any(|n| sin_articulo(&nombre_llano(n)) == sin_articulo(&dice))
    };
    // «Jumanji» es también una serie: tiene que decir de qué año es.
    let de_su_año = |r: &Resultado| {
        clase != Category::Movies
            || !de_una
            || idea.año.is_none_or(|a| {
                let dice = nombre_llano(&r.hit.title);
                (a - 1..=a + 1).any(|a| dice.contains(&a.to_string()))
            })
    };
    // «Full of It» no es «It», por mucho que lo lleve dentro.
    let suyos = std::iter::once(idea.titulo.as_str()).chain(idea.original.as_deref());
    let suyos = undaload_sources::entera::Nombres::nuevos(suyos);
    let se_llama_asi = |r: &Resultado| {
        use undaload_sources::entera::Relacion;
        let leida = &entera::leido(r).lectura;
        let como = suyos.relacion(&leida.nombre, &leida.trozos);
        !matches!(como, Relacion::Menciona | Relacion::Ninguna)
    };
    let suyas: Vec<&Resultado> = copias
        .filter(|r| !de_ver || se_llama_asi(r))
        .filter(|r| de_su_año(r))
        .filter(|r| match de_quien(r, idea) {
            _ if clase != Category::Libros => true,
            Some(suyo) => suyo,
            // «Winnie the Pooh - Building Instructions» no es el libro.
            None => !de_una && se_llama_solo_asi(r),
        })
        // Un trozo o la grabación de un televisor no es la película.
        .filter(|r| !de_ver || r.hit.size.is_none_or(|b| b >= GIB / 4))
        .collect();
    let entre = crate::de_su_sitio::Entre::de(suyas.iter().copied());
    suyas
        .into_iter()
        .max_by_key(|r| {
            // Entre dos que se ven igual, la que no ocupa el triple.
            const COMODA: u64 = 8_000_000_000;
            let entendida = se_entiende(r);
            let se_ve = if de_ver { se_ve(r) } else { Some(0) };
            (
                preferida(r),
                se_ve.is_some(),
                if habla { entendida } else { 0 },
                la_comparten(r),
                !de_ver || manejable(r),
                // En las de ver, solo si no se ve bastante peor.
                (de_ver && entre.va_delante(r), se_ve),
                !de_ver || r.hit.size.is_some_and(|b| b <= COMODA),
                (entendida, de_quien(r, idea) == Some(true)),
                entre.va_delante(r),
                r.hit.seeders.unwrap_or_default().min(500),
            )
        })
        .cloned()
}

/// ¿Es de quien dice el modelo? Nada si no consta quién lo hizo.
fn de_quien(r: &Resultado, idea: &Idea) -> Option<bool> {
    let suyo = nombre_llano(idea.de.as_deref()?);
    let apellido = suyo.iter().rfind(|p| p.len() > 2)?;
    if nombre_llano(&r.hit.title).contains(apellido) {
        return Some(true);
    }
    let autor = r.hit.procedencia.autor.as_deref()?;
    Some(nombre_llano(autor).contains(apellido))
}

/// ¿Consta que sea de esa persona, en su nombre o en lo que dice la fuente?
pub(crate) fn lo_firma(r: &Resultado, autor: &str) -> bool {
    let idea = Idea {
        titulo: String::new(),
        original: None,
        año: None,
        de: Some(autor.to_owned()),
        porque: String::new(),
    };
    de_quien(r, &idea) == Some(true)
}

/// «La chica del tren - Paula Hawkins» no es de Jo Nesbø, aunque lo diga quien la recomienda. Se mira en lo que dice la fuente y en lo
/// que va aparte del título: dos o tres palabras seguidas con mayúscula son quien lo firma.
fn lo_firma_otro(r: &Resultado, idea: &Idea) -> bool {
    /// Lo que también va aparte del título y no es nadie.
    const NO_ES_NADIE: [&str; 16] = [
        "novela",
        "serie",
        "saga",
        "trilogia",
        "coleccion",
        "libro",
        "libros",
        "book",
        "novel",
        "series",
        "espanol",
        "castellano",
        "spanish",
        "english",
        "edicion",
        "edition",
    ];
    if let Some(suyo) = de_quien(r, idea) {
        return !suyo;
    }
    if idea.de.is_none() {
        return false;
    }
    let titulos = [Some(&idea.titulo), idea.original.as_ref()];
    let titulos: Vec<Vec<String>> = titulos
        .into_iter()
        .flatten()
        .map(|t| nombre_llano(t))
        .collect();
    // Entre corchetes va cómo está hecha la copia; entre paréntesis puede ir quien lo escribe.
    let sin_corchetes = r
        .hit
        .title
        .split('[')
        .map(|t| t.rsplit_once(']').map_or(t, |(_, fuera)| fuera));
    let sin_corchetes = sin_corchetes.collect::<Vec<_>>().join(" - ");
    let sin_corchetes = sin_corchetes.replace(['(', ')'], " - ");
    sin_corchetes.split(" - ").any(|parte| {
        let parte = parte
            .trim()
            .trim_end_matches(".epub")
            .trim_end_matches(".pdf");
        let palabras: Vec<&str> = parte
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|p| !p.is_empty())
            .collect();
        let llanas = nombre_llano(parte);
        (2..=4).contains(&palabras.len())
            && palabras.iter().all(|p| {
                p.starts_with(char::is_uppercase)
                    && p.chars().all(|c| c.is_alphabetic() || ".-'’".contains(c))
            })
            && !llanas.iter().any(|p| NO_ES_NADIE.contains(&p.as_str()))
            && !titulos.iter().any(|t| t.iter().any(|p| llanas.contains(p)))
    })
}

/// Un disco: tiene que decir su nombre y quién lo toca. Hay muchos que se llaman igual, y algunos títulos el modelo se los
/// inventa.
fn el_disco(filas: Vec<Resultado>, idea: &Idea) -> Option<Resultado> {
    const DE_OTROS: [&str; 7] = [
        "tribute", "karaoke", "cover", "covers", "remix", "remixes", "ringtone",
    ];
    const UNEN: [&str; 14] = [
        "of", "the", "a", "in", "and", "my", "to", "de", "del", "la", "el", "y", "en", "mi",
    ];
    let nombre = nombre_llano(&idea.titulo);
    let nombre = sin_articulo(&nombre);
    // «Paco de Lucía», de Paco de Lucía: tiene que decirlo dos veces, o vale cualquier disco suyo.
    let de = nombre_llano(idea.de.as_deref().unwrap_or_default());
    let veces = 1 + usize::from(sin_articulo(&de) == nombre);
    let suyas: Vec<Resultado> = filas
        .into_iter()
        .filter(|r| {
            r.hit.category == Category::Music && (de.is_empty() || de_quien(r, idea) == Some(true))
        })
        .filter(|r| {
            let dice = nombre_llano(&r.hit.title);
            // «Blue» no es «Kind of Blue»: una palabra sola no puede ser el final de un nombre más largo.
            let suelta =
                |i: usize| nombre.len() > 1 || i == 0 || !UNEN.contains(&dice[i - 1].as_str());
            // Sin decir de quién, puede ser él: «Miles Davis» es cualquier disco suyo. Una palabra suelta solo vale delante.
            if de.is_empty() && nombre.len() == 1 && !sin_articulo(&dice).starts_with(nombre) {
                return false;
            }
            let lo_dice = dice.windows(nombre.len()).enumerate();
            lo_dice.filter(|(i, v)| *v == nombre && suelta(*i)).count() >= veces
                && (veces == 1 || sin_articulo(&dice).starts_with(nombre))
                && !DE_OTROS
                    .iter()
                    .any(|o| dice.iter().any(|d| d == o) && !nombre.iter().any(|n| n == o))
        })
        .collect();
    la_mejor(suyas.iter(), Category::Music, idea, &|_| None)
}

/// ¿Se llama así lo que se ha encontrado? Entero: «Portal» no es «Portal Knights». En los libros y los discos se
/// admite además quién lo hizo, y lo que publica su autor puede llevar detrás qué es: «OpenShot Video Editor».
fn es_ese(suyo: &str, idea: &Idea, oficial: bool) -> bool {
    let suyo = nombre_llano(suyo);
    let de = idea.de.as_deref().map(nombre_llano).unwrap_or_default();
    let sin_autor: Vec<String> = suyo.iter().filter(|p| !de.contains(p)).cloned().collect();
    [Some(&idea.titulo), idea.original.as_ref()]
        .into_iter()
        .flatten()
        .any(|n| {
            let n = nombre_llano(n);
            let n = sin_articulo(&n);
            let tal_cual = sin_articulo(&suyo) == n;
            // «OBS Studio» está en su catálogo como «OBS».
            let con_apellido = oficial
                && !suyo.is_empty()
                && n.strip_prefix(&suyo[..])
                    .is_some_and(|q| q.iter().all(|p| APELLIDOS.contains(&p.as_str())));
            // «Things Helper» no es «Things».
            let ayuda = suyo.iter().any(|p| p == "helper") && !n.iter().any(|p| p == "helper");
            tal_cual
                || sin_articulo(&sin_autor) == n
                || oficial && suyo.starts_with(n) && !ayuda
                || con_apellido
        })
}

/// «The Battle for Wesnoth» y «Battle for Wesnoth» son lo mismo.
fn sin_articulo(palabras: &[String]) -> &[String] {
    match palabras {
        [primera, resto @ ..]
            if !resto.is_empty()
                && ["the", "a", "el", "la", "los", "las", "un", "una"]
                    .contains(&primera.as_str()) =>
        {
            resto
        }
        todas => todas,
    }
}

/// Lo que se le enseña al modelo de los catálogos.
const DE_LOS_CATALOGOS: usize = 130;

/// Los juegos y los programas que constan en los catálogos, con lo que es cada uno. De un programa, solo los que hacen
/// algo de lo que se pide; los juegos caben todos. Del cine, los libros y la música no hay catálogo que quepa.
async fn existencias(pedido: &Pedido, infra: &Arc<InfraRed>) -> Vec<String> {
    let clase = pedido.clase;
    if !matches!(clase, Clase_::Games | Clase_::Software) {
        return Vec::new();
    }
    infra.tener_los_casks().await;
    let mut hay: Vec<(usize, String)> = Vec::new();
    for p in infra.casks_de(|p| {
        // «Defold@alpha» es otra versión de lo mismo.
        let dice = p.descripcion.to_lowercase();
        let suyas = pedido
            .en_ingles
            .iter()
            .filter(|w| dice.contains(w.as_str()));
        let suyas = suyas.count();
        if clase == Clase_::Games && no_es_un_juego(&dice) {
            return None;
        }
        let de_juegos = clase == Clase_::Games && es_un_juego(&dice);
        (!p.id.contains('@') && (suyas > 0 || de_juegos)).then_some(suyas)
    }) {
        hay.push((p.0, format!("- {}: {}", p.1.nombre, p.1.descripcion)));
    }
    hay.sort_by_key(|(suyas, _)| std::cmp::Reverse(*suyas));
    let mut hay: Vec<String> = hay.into_iter().map(|(_, dice)| dice).collect();
    hay.truncate(DE_LOS_CATALOGOS);
    let catalogo = a_quien::juegos_de_catalogo().filter(|_| clase == Clase_::Games);
    if let Some(catalogo) = catalogo {
        let pide = consultor::consultar_lote(catalogo, "", Some(Category::Games), infra);
        let lote = tokio::time::timeout(PLAZO, pide).await;
        let juegos = lote
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
            .resultados;
        for r in juegos
            .iter()
            .filter(|r| entera::aqui(r, None) == Some(true))
        {
            let nombre = undaload_sources::obra::leer(&r.hit.title, Category::Games).titulo;
            let genero = r.juego.as_ref().and_then(|j| j.genero.as_deref());
            let dice = format!("- {nombre}: {}", genero.unwrap_or("free game"));
            if !nombre.is_empty() && !hay.contains(&dice) && hay.len() < DE_LOS_CATALOGOS * 2 {
                hay.push(dice);
            }
        }
    }
    hay
}

/// Las apps que ya vienen con este Mac, con dónde están. Las de Apple que se instalan aparte, solo si las tiene; las demás
/// suyas no, que quien contesta puede estar en Internet.
fn las_del_mac() -> BTreeMap<String, PathBuf> {
    const DONDE: [&str; 2] = ["/System/Applications", "/System/Applications/Utilities"];
    const SUELTAS: [&str; 6] = [
        "/System/Library/CoreServices/Finder.app/Contents/Applications/AirDrop.app",
        "/Applications/GarageBand.app",
        "/Applications/iMovie.app",
        "/Applications/Keynote.app",
        "/Applications/Numbers.app",
        "/Applications/Pages.app",
    ];
    let dentro = DONDE.iter().flat_map(std::fs::read_dir).flatten().flatten();
    dentro
        .map(|e| e.path())
        .chain(
            SUELTAS
                .map(PathBuf::from)
                .into_iter()
                .filter(|r| r.exists()),
        )
        .filter(|r| undaload_sistema::es_app(r))
        .filter_map(|r| Some((r.file_stem()?.to_str()?.to_owned(), r)))
        .collect()
}

/// Los títulos que propone el modelo con los catálogos delante. `fuera`, los que ya se han enseñado o no están. Si ya
/// ha probado con los suyos y no estaban, `solo_de_ahi`: que elija entre los que hay.
pub(crate) async fn proponer(
    asistente: &Assistant,
    pedido: &Pedido,
    historial: &[Message],
    fuera: &[String],
    solo_de_ahi: bool,
    infra: &Arc<InfraRed>,
) -> Result<Consejo, ChatError> {
    let mut hay = existencias(pedido, infra).await;
    let ya: Vec<Vec<String>> = fuera.iter().map(|f| nombre_llano(f)).collect();
    hay.retain(|h| {
        let nombre = h
            .trim_start_matches("- ")
            .split(": ")
            .next()
            .unwrap_or_default();
        !ya.contains(&nombre_llano(nombre))
    });
    // Lo que ya tiene se le dice la primera vez.
    let mira = pedido.clase == Clase_::Software && fuera.is_empty() && !solo_de_ahi;
    let suyas = if mira {
        tokio::task::spawn_blocking(las_del_mac)
            .await
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let trae: Vec<String> = suyas.keys().cloned().collect();
    let mut dicho = asistente
        .proponer(pedido, historial, fuera, &hay, &trae, solo_de_ahi)
        .await?;
    // Con el nombre que ve ella en el Finder: «Vista Previa».
    if let Some(m) = &mut dicho.del_mac
        && let Some(nombre) = suyas
            .get(&m.app)
            .and_then(|r| crate::llegar::mac::nombre_visible(r))
    {
        m.app = nombre;
    }
    Ok(dicho)
}

/// Lo que decide el modelo. Si pide consejo, con los títulos ya puestos; si no da ninguno, se busca con las palabras de
/// la persona.
pub(crate) async fn decidir(
    asistente: &Assistant,
    historial: Vec<Message>,
    texto: &str,
    situacion: &Situacion,
    infra: &Arc<InfraRed>,
) -> Result<Decision, ChatError> {
    let decision = asistente
        .decide(historial.clone(), texto, situacion)
        .await?;
    let Decision::Consejo(Consejo { pedido, .. }) = decision else {
        return Ok(decision);
    };
    let vistos = consejo::ya_propuestos(&historial);
    let mut dicho = proponer(asistente, &pedido, &historial, &vistos, false, infra).await;
    // «Rol antiguo» no se busca: si no se le ocurre nada, que mire lo que hay.
    if matches!(pedido.clase, Clase_::Games | Clase_::Software)
        && dicho
            .as_ref()
            .is_ok_and(|c| c.ideas.is_empty() && c.del_mac.is_none())
    {
        dicho = proponer(asistente, &pedido, &historial, &vistos, true, infra).await;
    }
    let nada = |d: &Result<Consejo, ChatError>| {
        d.as_ref()
            .is_ok_and(|c| c.ideas.is_empty() && c.del_mac.is_none())
    };
    // «Una canción para correr» se quedaba en «correr»: con lo que ha dicho entero se le ocurren. Y «correr» no se busca.
    let es_un_tema = consejo::es_un_tema(texto);
    if es_un_tema && nada(&dicho) && pedido.sobre != texto {
        let entero = Pedido {
            sobre: texto.to_owned(),
            ..pedido.clone()
        };
        dicho = proponer(asistente, &entero, &historial, &vistos, false, infra).await;
    }
    match dicho {
        Ok(c) if !c.ideas.is_empty() || c.del_mac.is_some() => Ok(Decision::Consejo(c)),
        Ok(_) if es_un_tema => Ok(Decision::Reply(
            t!("No se me ocurre ninguno que encaje. Dime uno parecido que te guste, o de quién lo quieres, y busco por ahí.")
                .to_owned(),
        )),
        Ok(_) | Err(ChatError::Tarde) => Ok(Decision::Search(pedido.a_ciegas())),
        Err(error) => Err(error),
    }
}

/// Con menos se piden otros, una vez.
const POCAS: usize = 3;
/// Con tantas ya hay donde elegir.
const BASTAN: usize = 6;
/// Títulos por los que se pregunta a la vez.
const A_LA_VEZ: usize = 4;

/// Las comprueba en su orden y va dando las que se pueden bajar, hasta tener bastantes. Dice cuántas ha mirado.
pub(crate) async fn comprobar_todas(
    ideas: &[Idea],
    clase: Category,
    filtros: &Filtros,
    adultos: bool,
    equipo: Option<Equipo>,
    infra: &Arc<InfraRed>,
    dar: &mut impl FnMut(Hallada) -> bool,
) -> usize {
    // Se dan en su orden aunque contesten en otro: lo que ya se está leyendo no se mueve.
    let mut tareas = tokio::task::JoinSet::new();
    let mut llegadas: BTreeMap<usize, Option<Hallada>> = BTreeMap::new();
    let mut por_lanzar = ideas.iter().enumerate();
    let mut miradas = 0;
    while miradas < ideas.len() {
        while tareas.len() < A_LA_VEZ
            && let Some((i, idea)) = por_lanzar.next()
        {
            let (idea, filtros, infra) = (idea.clone(), filtros.clone(), infra.clone());
            tareas.spawn(async move {
                (
                    i,
                    comprobar(&idea, clase, &filtros, adultos, equipo, &infra, &|_| {
                        Vale::Si
                    })
                    .await,
                )
            });
        }
        match tareas.join_next().await {
            Some(Ok((i, hallada))) => drop(llegadas.insert(i, hallada)),
            Some(Err(_)) => {}
            None => break,
        }
        while let Some(hallada) = llegadas.remove(&miradas) {
            miradas += 1;
            // Al soltar las tareas se cortan las que sigan.
            if hallada.is_some_and(|h| !dar(h)) {
                return miradas;
            }
        }
    }
    miradas
}

/// Uno de los que se enseñan.
#[derive(Clone, Debug, PartialEq)]
pub struct Hallada {
    pub idea: Idea,
    /// La copia que se bajaría.
    pub resultado: Resultado,
    /// Cómo va aquí, si es algo que se abre.
    pub en_mac: Option<EnMac>,
}

impl Hallada {
    /// Con el nombre que le da su autor: el modelo a veces copia también lo que es. Al modelo no vuelve, que lo ha escrito
    /// cualquiera.
    pub fn nombre(&self) -> &str {
        let suyo = self.resultado.proyecto.as_ref().map(|p| p.nombre.as_str());
        suyo.unwrap_or(&self.idea.titulo)
    }

    /// Qué es, si lo dice quien lo publica. Lo que cuente el modelo no se enseña: de una película se inventa hasta el argumento.
    pub fn que_es(&self) -> &str {
        let suyo = self.resultado.proyecto.as_ref();
        suyo.map_or("", |p| p.descripcion.trim())
    }

    /// El año y quién lo hizo, si también lo dice lo que se ha encontrado: el modelo a veces se los inventa.
    pub fn consta(&self) -> Vec<String> {
        let titulo = nombre_llano(&self.resultado.hit.title);
        let año = self.idea.año.map(|a| a.to_string());
        let de = self.idea.de.clone();
        [
            año.filter(|a| titulo.contains(a)),
            de.filter(|_| de_quien(&self.resultado, &self.idea) == Some(true)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Lo que se enseña de un consejo. Va creciendo: lo que ya está no se mueve.
#[derive(Clone, Debug, PartialEq)]
pub struct Propuestas {
    pub(crate) id: u64,
    pub pedido: Pedido,
    /// Lo que ya tiene en el Mac: se dice antes que nada.
    del_mac: Option<DelMac>,
    /// Ninguno es justo lo que ha pedido: se le parecen.
    parecidos: bool,
    pub halladas: Vec<Hallada>,
    /// Con qué seguir; se ofrece al acabar.
    afinar: Vec<String>,
    /// Aún quedan títulos por comprobar.
    pub mirando: bool,
    /// Los ha pensado el modelo para esta petición, y no son una lista para elegir: con qué nombres los ha buscado.
    pub(crate) pensados: Vec<String>,
    /// Lo que se lee encima de las tarjetas en cuanto sale una: «Es It, de Stephen King.».
    cabeza: String,
    /// Tandas de títulos que aún se comprueban: el modelo puede pensar más sin que haya acabado la primera.
    tandas: usize,
}

/// Lo que se va sabiendo.
#[derive(Debug)]
pub enum Noticia {
    Hallada(Box<Hallada>),
    /// De lo que ha pedido no había ninguno, y lo que venga ahora se le parece.
    Parecidos,
    /// No hay más que mirar.
    Fin,
}

/// El que se está comprobando.
#[derive(Default)]
pub struct Aconsejando {
    hilo: Option<(u64, Vec<AbortHandle>)>,
}

/// ¿Está mirando qué aconsejar?
#[must_use]
pub(crate) fn mirando(s: &State) -> bool {
    s.aconsejando.hilo.is_some()
}

/// Deja de comprobar títulos. Lo que ya se enseña se queda. Dice si había algo en marcha.
pub(crate) fn dejar(s: &mut State) -> bool {
    let Some((id, hilos)) = s.aconsejando.hilo.take() else {
        return false;
    };
    hilos.iter().for_each(AbortHandle::abort);
    if let Some(c) = de(s, id).and_then(|m| m.consejo.as_mut()) {
        c.tandas = 0;
    }
    acabar(s, id);
    true
}

/// Lo mismo desde su botón: ese deja de decir que sigue, aunque ya no lo siguiera nadie.
pub(crate) fn parar(s: &mut State, id: u64) {
    if !dejar(s) {
        acabar(s, id);
    }
}

/// ¿Pide ella con sus palabras algo para adultos? Si en la frase se habla de menores, nunca se entiende que sí.
pub(crate) fn lo_pide_de_adultos(sobre: &str) -> bool {
    // Esto solo deja que salgan: «un libro de colorear para adultos» no trae nada por decirlo.
    const LO_DICE: [&str; 6] = [
        "para adultos",
        "for adults",
        "adult ",
        "erotic",
        "成人",
        "情色",
    ];
    let llano = rank::plegar(sobre).to_lowercase();
    !habla_de_ninos(sobre)
        && (rank::pide_adultos(sobre) || LO_DICE.iter().any(|p| llano.contains(p)))
}

/// ¿Busca y propone Undine también lo que es para adultos? Si lo pide, o si ha elegido verlo con todo lo demás. En una petición que habla
/// de menores, nunca.
pub(crate) fn tambien_de_adultos(s: &State, sobre: &str) -> bool {
    !crate::candado::tapado(s)
        && !se_habla_de_menores(s, sobre)
        && (lo_pide_de_adultos(sobre) || crate::adultos::con_lo_demas(s))
}

/// ¿Y cuando se busca una obra por su nombre? Que se vea con todo lo demás no hace que «Metrópolis» sea otra cosa que se llama igual: vale
/// si lo pide, o si la obra misma lo es.
pub(crate) fn esa_es_de_adultos(s: &State, sobre: &str, ficha: Option<&Detalle>) -> bool {
    tambien_de_adultos(s, sobre)
        && (lo_pide_de_adultos(sobre) || ficha.is_some_and(crate::por_su_ficha::lo_dice))
}

/// ¿Habla de menores esa petición? «Algo para mi hija», y también «otra» o «más corta» justo detrás.
pub(crate) fn se_habla_de_menores(s: &State, sobre: &str) -> bool {
    const FRASES: usize = 8;
    if habla_de_ninos(sobre) {
        return true;
    }
    if !sigue_con_lo_mismo(sobre) {
        return false;
    }
    let dichos = s.mensajes.iter().rev().filter(|m| m.rol == Rol::Usuario);
    for m in dichos.take(FRASES) {
        if habla_de_ninos(&m.texto) {
            return true;
        }
        if !sigue_con_lo_mismo(&m.texto) {
            return false;
        }
    }
    false
}

/// «Otra», «más corta», «one more», «换一个»: no dice qué quiere, porque ya lo había dicho.
fn sigue_con_lo_mismo(dicho: &str) -> bool {
    const CORTA: usize = 4;
    const LARGA: usize = 8;
    const LO_DICEN: [&str; 26] = [
        "otra",
        "otro",
        "otras",
        "otros",
        "mas",
        "menos",
        "esa",
        "ese",
        "tampoco",
        "distinta",
        "distinto",
        "parecida",
        "parecido",
        "siguiente",
        "another",
        "other",
        "others",
        "else",
        "more",
        "less",
        "that",
        "different",
        "similar",
        "next",
        "instead",
        "one",
    ];
    const EN_CHINO: [&str; 8] = ["再", "另", "换", "别的", "其他", "更", "还有", "那"];
    let palabras = rank::tokens(dicho);
    // En chino las palabras van juntas, y suelen ser de dos letras.
    let juntas = dicho.chars().filter(|c| *c >= '\u{2E80}').count();
    let cuantas = palabras.len() + juntas.div_ceil(2);
    let lo_dice = palabras.iter().any(|p| LO_DICEN.contains(&p.as_str()))
        || EN_CHINO.iter().any(|p| dicho.contains(p));
    cuantas <= if lo_dice { LARGA } else { CORTA } && (lo_dice || !lo_pide_de_adultos(dicho))
}

/// Ella ha escrito un nombre de una sola palabra, sin decir qué es ni nada que lo diga en sus últimas frases.
pub(crate) fn puede_ser_de_varias_clases(s: &State, p: &crate::unico::Pedida) -> bool {
    const FRASES: usize = 3;
    if nombre_llano(&p.titulo).len() != 1 || p.ano.is_some() || p.autor.is_some() {
        return false;
    }
    let dichos = s.mensajes.iter().rev().filter(|m| m.rol == Rol::Usuario);
    let dichos: Vec<&str> = dichos.take(FRASES).map(|m| m.texto.as_str()).collect();
    let la_ultima = |t: &&str| lo_ha_dicho(t, &p.titulo);
    let lo_dice = |t: &&str| {
        let senas = undaload_sources::senas::leer(t);
        senas.clase.is_some()
            || senas.lineas.is_some()
            || senas.temporada.is_some()
            || senas.sistema.is_some()
    };
    // Si ya se está hablando de algo, de qué es lo dice la charla.
    let sola = dichos.len() < 2;
    sola && dichos.first().is_some_and(la_ultima) && !dichos.iter().any(lo_dice)
}

fn lo_ha_dicho(dicho: &str, titulo: &str) -> bool {
    let suyo = nombre_llano(titulo);
    let suyo = sin_articulo(&suyo);
    let dicho = nombre_llano(dicho);
    !suyo.is_empty() && dicho.windows(suyo.len()).any(|v| v == suyo)
}

/// ¿Ha escrito ella ese título? Entonces es lo que quiere, y no una idea del modelo.
pub(crate) fn lo_ha_escrito(s: &State, nombres: &[&str]) -> bool {
    const FRASES: usize = 4;
    let dichos = s.mensajes.iter().rev().filter(|m| m.rol == Rol::Usuario);
    let dichos: Vec<Vec<String>> = dichos
        .take(FRASES)
        .map(|m| nombre_llano(&m.texto))
        .collect();
    nombres.iter().any(|n| {
        let suyo = nombre_llano(n);
        let suyo = sin_articulo(&suyo);
        !suyo.is_empty()
            && dichos
                .iter()
                .any(|d| d.windows(suyo.len()).any(|v| v == suyo))
    })
}

fn habla_de_ninos(dicho: &str) -> bool {
    const LO_DICEN: [&str; 31] = [
        "nino",
        "nina",
        "peque",
        "infantil",
        "familia",
        "famil",
        "mi hij",
        "mis hij",
        "hijo",
        "hija",
        "sobrin",
        "niet",
        "ahijad",
        "bebe",
        "crio",
        "cria ",
        "chaval",
        "kid",
        "child",
        "toddler",
        "my son",
        "my daughter",
        "nephew",
        "niece",
        "grandson",
        "granddaughter",
        "孩子",
        "儿童",
        "小朋友",
        "女儿",
        "儿子",
    ];
    let llano = rank::plegar(dicho).to_lowercase();
    if LO_DICEN.iter().any(|p| llano.contains(p)) {
        return true;
    }
    la_edad(dicho).is_some()
}

/// «Tiene 6 años», «a 7 year old», «7岁»: hasta diecisiete.
fn la_edad(dicho: &str) -> Option<u8> {
    let llano = rank::plegar(dicho).to_lowercase();
    let palabras = llano.split(|c: char| !c.is_alphanumeric());
    let palabras: Vec<&str> = palabras.filter(|p| !p.is_empty()).collect();
    let menor = |t: &str| t.parse::<u8>().ok().filter(|n| *n < 18);
    let dicha = palabras.windows(2).enumerate().find_map(|(i, par)| {
        let hace = i > 0
            && matches!(
                palabras[i - 1],
                "hace" | "los" | "ultimos" | "last" | "dura"
            );
        let anos = matches!(par[1], "anos" | "anitos" | "year" | "yo");
        menor(par[0]).filter(|_| anos && !hace)
    });
    dicha.or_else(|| {
        let (antes, _) = llano.split_once('岁')?;
        let cifras = antes.trim_end();
        let empieza = cifras.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        menor(&cifras[empieza..])
    })
}

/// Enseña lo que se propone según se va comprobando.
pub(crate) fn empezar(s: &mut State, consejo: Consejo) {
    let Some(clase) = consultor::categoria_de(consejo.pedido.clase) else {
        let plan = consejo.pedido.a_ciegas();
        if crate::agente::de_fuentes::no_es_un_titulo(s, &plan.query) {
            return crate::agente::de_fuentes::que_titulo_es(s);
        }
        return runtime::buscar_lo_pedido(s, plan);
    };
    dejar(s);
    let id = s.entorno.numero();
    let historial = crate::chat::mensajes(&s.mensajes, &[], &s.encargos);
    let Consejo {
        pedido,
        del_mac,
        parecidos,
        ideas,
        afinar,
    } = consejo;
    let ya_tiene = del_mac.is_some();
    s.mensajes.push(Mensaje {
        eco: Some(s.preguntado.eco(Decision::Consejo(Consejo {
            del_mac: del_mac.clone(),
            ..Consejo::solo_pedido(pedido.clone())
        }))),
        consejo: Some(Box::new(Propuestas {
            id,
            pedido: pedido.clone(),
            del_mac: del_mac.clone(),
            parecidos,
            halladas: Vec::new(),
            afinar,
            mirando: true,
            pensados: Vec::new(),
            cabeza: String::new(),
            tandas: 1,
        })),
        ..Mensaje::nuevo(
            Rol::Asistente,
            con_lo_del_mac(
                del_mac.as_ref(),
                &tf!("Miro cuáles de {} se pueden descargar ya.", pedido.estos()),
            ),
        )
    });
    let filtros = Filtros {
        idioma: pedido.idioma.clone(),
        ..Filtros::default()
    };
    let equipo = crate::explorar::equipo(s);
    // También con sus palabras: lo que entiende el modelo puede dejarse algo.
    let dicho = format!("{} {}", crate::encontrar::lo_ultimo_dicho(s), pedido.sobre);
    let adultos = tambien_de_adultos(s, &dicho);
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    let config = crate::conversaciones::para_preguntar(s);
    let propio = s.entorno.modelo_propio();
    let hilo = s.entorno.lanzar_cortable(async move {
        let mut cuantas = 0;
        let mut dar = |hallada: Hallada| {
            cuantas += 1;
            buzon.enviar(Evento::Consejo(id, Noticia::Hallada(Box::new(hallada))));
            cuantas < BASTAN
        };
        comprobar_todas(&ideas, clase, &filtros, adultos, equipo, &infra, &mut dar).await;
        // Con dos no hay donde elegir: se piden otros, sabiendo ya cuáles no. Si ya tiene con qué, no hace falta.
        if cuantas < POCAS
            && !ya_tiene
            && let Some(propio) = propio
        {
            let fuera: Vec<String> = ideas.iter().map(|i| i.titulo.clone()).collect();
            let pedir = |config| {
                let a = Assistant::new(config);
                let (pedido, historial, fuera, infra) = (&pedido, &historial, &fuera, &infra);
                async move { proponer(&a, pedido, historial, fuera, true, infra).await }
            };
            if let Ok(otras) = propio.atender(config, |_| {}, pedir).await {
                if cuantas == 0 {
                    buzon.enviar(Evento::Consejo(id, Noticia::Parecidos));
                }
                let mut dar = |hallada: Hallada| {
                    cuantas += 1;
                    buzon.enviar(Evento::Consejo(id, Noticia::Hallada(Box::new(hallada))));
                    cuantas < BASTAN
                };
                comprobar_todas(
                    &otras.ideas,
                    clase,
                    &filtros,
                    adultos,
                    equipo,
                    &infra,
                    &mut dar,
                )
                .await;
            }
        }
        buzon.enviar(Evento::Consejo(id, Noticia::Fin));
    });
    s.aconsejando.hilo = Some((id, vec![hilo]));
}

/// ¿Hay ya una lista de lo que se está pidiendo ahora?
pub(crate) fn hay_lista(s: &State) -> bool {
    la_de_esta_peticion(s).is_some()
}

/// «Drácula», sin decir si es el libro o la película: se mira en todas, y sale la que más gente comparte.
async fn en_cualquier_clase(
    idea: &Idea,
    idioma: Option<String>,
    adultos: bool,
    equipo: Option<Equipo>,
    infra: &Arc<InfraRed>,
    vale: &impl Fn(&Resultado) -> Vale,
) -> Option<Hallada> {
    let filtros = Filtros {
        idioma,
        ..Filtros::default()
    };
    let en = |clase| comprobar(idea, clase, &filtros, adultos, equipo, infra, vale);
    let (peli, serie, libro, disco) = tokio::join!(
        en(Category::Movies),
        en(Category::Tv),
        en(Category::Libros),
        en(Category::Music)
    );
    let hay = [peli, serie, libro, disco].into_iter().flatten();
    hay.max_by_key(|h| h.resultado.hit.seeders)
}

/// Lo que consta en las fichas públicas de una película o una serie. Nada, si no contestan a tiempo o no es de eso: entonces no se sabe.
pub(crate) async fn lo_que_consta(
    fichas: Option<&dyn undaload_sources::net::HttpTransport>,
    idea: &Idea,
    clase: Category,
) -> Option<Consta> {
    use undaload_sources::fichas::detalle::Que;
    let que = match clase {
        Category::Movies => Que::Pelicula,
        Category::Tv | Category::Anime => Que::Serie,
        _ => return None,
    };
    let pregunta = consta(
        fichas?,
        &idea.titulo,
        idea.original.as_deref(),
        idea.año,
        que,
    );
    tokio::time::timeout(PLAZO_DE_FICHA, pregunta)
        .await
        .ok()?
        .ok()
}

/// ¿Consta que la dirige alguien que no es quien se ha dicho?
fn la_dirige_otro(idea: &Idea, dirige: &[String]) -> bool {
    let Some(suyo) = idea.de.as_deref().map(nombre_llano) else {
        return false;
    };
    let Some(apellido) = suyo.iter().rfind(|p| p.len() > 2) else {
        return false;
    };
    !dirige.is_empty() && !dirige.iter().any(|d| nombre_llano(d).contains(apellido))
}

/// Qué hace esa persona en ella, según su ficha. Nada, si no la nombra.
pub(crate) fn su_papel(d: &Detalle, quien: &str) -> Option<String> {
    let suyo = nombre_llano(quien);
    let es = |nombre: &str| {
        let nombre = nombre_llano(nombre);
        !suyo.is_empty() && suyo.iter().all(|p| nombre.contains(p))
    };
    let dirige = d.direccion.iter().any(|x| es(x));
    let actua = d.reparto.iter().find(|q| es(&q.nombre));
    let actua = actua.map(|q| match &q.papel {
        Some(papel) => format!("acts in it as {papel}"),
        None => "acts in it".to_owned(),
    });
    let partes = [dirige.then(|| "directs it".to_owned()), actua];
    let partes: Vec<String> = partes.into_iter().flatten().collect();
    if !partes.is_empty() {
        return Some(partes.join(" and "));
    }
    let nombrada = es(&d.que_es) || es(&d.sinopsis);
    nombrada.then(|| "is named in its record".to_owned())
}

/// ¿Dice su ficha, o quien la publica, que es un documental?
fn es_documental(r: &Resultado, d: Option<&Detalle>) -> bool {
    let dice = |t: &str| crate::formato::llano(t).contains("documenta");
    let ficha = d.is_some_and(|d| d.generos.iter().any(|g| dice(g)) || dice(&d.que_es));
    ficha || r.hit.procedencia.documental || dice(&r.hit.title)
}

/// Lo que se ha pedido y no consta de esta: entonces no se enseña. De quien es solo se mira si hay a quién preguntarlo.
fn que_no_consta(
    p: &crate::unico::Pedida,
    r: &Resultado,
    d: Option<&Detalle>,
    hay_fichas: bool,
) -> Option<String> {
    if p.documental && !es_documental(r, d) {
        return Some("that it is a documentary".to_owned());
    }
    let quien = p.autor.as_deref().filter(|a| !a.trim().is_empty())?;
    let de_ver = crate::unico::campos::es_de_ver(r.hit.category);
    if !de_ver || !hay_fichas || d.is_some_and(|d| su_papel(d, quien).is_some()) {
        return None;
    }
    Some(format!("that {quien} made it or is in it"))
}

/// Qué ha salido de cada título.
#[derive(Clone, Debug)]
pub enum Sale {
    Nada,
    /// Está, y dura más de lo que quiere: esto.
    Larga(u32),
    /// Está, y lo que dice de ella su ficha.
    Esta(Box<Resultado>, Option<Box<Detalle>>),
    /// Está, y no consta de ella lo que se ha pedido: esto.
    SinConfirmar(String),
    /// Hay varias que se llaman así, o no se sabe cuál es: hay que decir de qué año. Estas, si se saben.
    Cual(Vec<Candidata>),
    /// No consta ninguna que se llame así. Estas se llaman parecido.
    NoConsta(Vec<Candidata>),
}

/// Por qué no se enseña una que ha salido.
enum Falta {
    Confirmar(String),
    Cual(Vec<Candidata>),
}

fn cuales(consta: Option<Consta>) -> Vec<Candidata> {
    match consta {
        Some(Consta::Varias(v) | Consta::NoConsta(v)) => v,
        _ => Vec::new(),
    }
}

/// ¿Hay más de una que se llame así, de años distintos? Sin que contesten, se cuenta que sí.
async fn hay_tocayas(
    red: Option<&dyn undaload_sources::net::HttpTransport>,
    titulo: &str,
    clase: Category,
) -> bool {
    use undaload_sources::fichas::detalle::{Que, candidatas};
    if clase != Category::Movies {
        return false;
    }
    let Some(red) = red else { return true };
    let pregunta = tokio::time::timeout(PLAZO_DE_FICHA, candidatas(red, titulo, Que::Pelicula));
    let Ok(Ok(hay)) = pregunta.await else {
        return true;
    };
    // «The Piper» también se confunde con «Piper».
    let sin_articulo = |n: &str| crate::es_esa::con_articulo(&nombre_llano(n)).1.to_vec();
    let suyo = sin_articulo(titulo);
    let suyas = hay.iter().filter(|c| sin_articulo(&c.nombre) == suyo);
    let anos: std::collections::HashSet<Option<u16>> = suyas.map(|c| c.año).collect();
    anos.len() > 1
}

/// Lo que consta de todas las que se comprueban, con una sola pregunta. De una en una, cada cual esperaba a que contestara la de antes: con
/// cuatro títulos no daba tiempo, y «no se ha podido comprobar» le costaba al modelo otra vuelta entera.
struct Lote {
    red: Option<Arc<dyn undaload_sources::net::HttpTransport>>,
    /// De qué idea es cada una. Con su título y, si lo hay, también con el original.
    obras: Vec<(usize, undaload_sources::fichas::fila::DeLaLista)>,
    sabe: tokio::sync::OnceCell<Vec<undaload_sources::fichas::fila::Sabido>>,
}

impl Lote {
    fn de(
        ideas: &[(Idea, crate::unico::Pedida)],
        red: Option<Arc<dyn undaload_sources::net::HttpTransport>>,
    ) -> Self {
        use undaload_sources::fichas::detalle::Cosa;
        let suyas = ideas.iter().enumerate().filter_map(|(n, (idea, p))| {
            let cosa = match consultor::categoria_de(p.clase())? {
                Category::Movies => Cosa::Pelicula,
                Category::Tv | Category::Anime => Cosa::Serie,
                _ => return None,
            };
            let titulos = std::iter::once(&idea.titulo).chain(&idea.original);
            Some(titulos.map(move |t| {
                let obra = undaload_sources::fichas::fila::DeLaLista {
                    titulo: t.clone(),
                    autor: None,
                    año: idea.año,
                    cosa,
                };
                (n, obra)
            }))
        });
        Self {
            red,
            obras: suyas.flatten().collect(),
            sabe: tokio::sync::OnceCell::new(),
        }
    }

    async fn consta(&self, n: usize) -> Option<Consta> {
        let red = self.red.as_deref()?;
        if !self.obras.iter().any(|(de, _)| *de == n) {
            return None;
        }
        let todas = self.sabe.get_or_init(|| async {
            let obras: Vec<_> = self.obras.iter().map(|(_, o)| o.clone()).collect();
            undaload_sources::fichas::fila::de_varias(red, &obras, PLAZO_DE_FICHA).await
        });
        todas.await;
        lo_del_lote(self.las_de(n))
    }

    /// Lo que ya ha contestado de esa, sin esperar.
    fn ya(&self, n: usize) -> Option<Arc<Detalle>> {
        use undaload_sources::fichas::fila::Sabido;
        self.las_de(n).find_map(|s| match s {
            Sabido::Es(d) => Some(d.clone()),
            _ => None,
        })
    }

    fn las_de(&self, n: usize) -> impl Iterator<Item = &undaload_sources::fichas::fila::Sabido> {
        let todas = self.sabe.get().map(Vec::as_slice).unwrap_or_default();
        let suyas = self.obras.iter().zip(todas);
        suyas.filter(move |((de, _), _)| *de == n).map(|(_, s)| s)
    }
}

/// Con el título y con el original: si por uno se sabe cuál es, es esa. Que no conste hace falta que lo digan los dos.
fn lo_del_lote<'a>(
    suyas: impl Iterator<Item = &'a undaload_sources::fichas::fila::Sabido>,
) -> Option<Consta> {
    use undaload_sources::fichas::fila::Sabido;
    let (mut varias, mut sin_mirar) = (Vec::new(), false);
    for s in suyas {
        match s {
            Sabido::Es(d) => return Some(Consta::Es(Box::new((**d).clone()))),
            Sabido::Varias(v) => varias.extend(v.iter().cloned()),
            Sabido::NoConsta => {}
            Sabido::SinMirar => sin_mirar = true,
        }
    }
    match (varias.is_empty(), sin_mirar) {
        (false, _) => Some(Consta::Varias(varias)),
        (true, true) => None,
        (true, false) => Some(Consta::NoConsta(Vec::new())),
    }
}

/// La lista de lo que se está pidiendo ahora, si ya hay una y no ha dicho nada después.
fn la_de_esta_peticion(s: &State) -> Option<usize> {
    let ultima = s.mensajes.len().checked_sub(1)?;
    let suya = s.mensajes[ultima].consejo.as_ref();
    suya.is_some_and(|c| !c.pensados.is_empty())
        .then_some(ultima)
}

fn propuesta_nueva(
    id: u64,
    clase: Clase_,
    dicho: &str,
    pensados: Vec<String>,
    cabeza: String,
    texto: String,
) -> Mensaje {
    Mensaje {
        consejo: Some(Box::new(Propuestas {
            id,
            pedido: Pedido {
                clase,
                sobre: dicho.to_owned(),
                idioma: None,
                en_ingles: Vec::new(),
            },
            del_mac: None,
            parecidos: false,
            halladas: Vec::new(),
            afinar: Vec::new(),
            mirando: true,
            pensados,
            cabeza,
            tandas: 1,
        })),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    }
}

/// Enseña estas, que ha pensado el modelo: cada una con las fuentes de su clase y su tarjeta en cuanto se sepa. Al acabar se le cuenta
/// a `fin` cuáles hay, en su orden.
pub(crate) fn ensenar_estas(
    s: &mut State,
    ideas: Vec<(Idea, crate::unico::Pedida)>,
    dicho: &str,
    cabeza: String,
    que_no_pase_de: Option<u32>,
    fin: impl FnOnce(Vec<Sale>) + Send + 'static,
) {
    /// Con alguna delante, cuándo se le cuenta al modelo lo que hay. Las que falten siguen saliendo.
    const BASTA: Duration = Duration::from_secs(8);
    /// Y lo que se espera a todas.
    const TOPE: Duration = Duration::from_secs(30);
    let titulos: Vec<String> = ideas.iter().map(|(i, ..)| tf!("«{}»", i.titulo)).collect();
    let titulos: Vec<&str> = titulos.iter().map(String::as_str).collect();
    let busco = tf!("Busco {}.", crate::formato::enumerar(&titulos));
    let pensados = ideas.iter().map(|(i, ..)| i.titulo.clone());
    // Lo que se piensa después para la misma petición sigue en su lista: con dos, «el primero» no sería uno solo.
    let suya = la_de_esta_peticion(s);
    let id = match suya.and_then(|i| s.mensajes[i].consejo.as_mut().map(|c| (i, c))) {
        Some((i, c)) => {
            // Lo que no ha salido no se arrastra: se dice lo último que se ha probado.
            if c.halladas.is_empty() && c.tandas == 0 {
                c.pensados.clear();
            }
            c.pensados.extend(pensados);
            c.tandas += 1;
            c.mirando = true;
            if c.halladas.is_empty() || c.cabeza.is_empty() {
                c.cabeza = cabeza;
            }
            let id = c.id;
            s.mensajes[i].texto = busco;
            s.mensajes.tocar(i);
            id
        }
        None => {
            dejar(s);
            let id = s.entorno.numero();
            let clase = ideas.first().map_or(Clase_::Other, |(_, p)| p.clase());
            s.mensajes.push(propuesta_nueva(
                id,
                clase,
                dicho,
                pensados.collect(),
                cabeza,
                busco,
            ));
            id
        }
    };
    let equipo = crate::explorar::equipo(s);
    let adultos = tambien_de_adultos(s, dicho);
    let los_pide = esa_es_de_adultos(s, dicho, None);
    // Lo que nombra ella es lo que quiere. Lo demás lo ha pensado el modelo.
    let la_dice = |p: &crate::unico::Pedida| {
        let suyos = std::iter::once(&p.titulo).chain(&p.traducido);
        lo_ha_escrito(s, &suyos.map(String::as_str).collect::<Vec<_>>())
    };
    let las_dice: Vec<bool> = ideas.iter().map(|(_, p)| la_dice(p)).collect();
    // Con el modelo hablando, medio minuto sin decir nada es demasiado.
    let tope = if s.va_directo { TOPE / 2 } else { TOPE };
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    // Qué obra es, de qué año y lo que dura lo dicen las fichas públicas, si deja que se consulten. Se pregunta por todas a la vez.
    let fichas = s
        .preferencias
        .datos_publicos
        .then(|| s.entorno.infra().transporte_de_obras())
        .flatten();
    let lote = Arc::new(Lote::de(&ideas, fichas.clone()));
    let hilo = s.entorno.lanzar_cortable(async move {
        let cuantas = ideas.len();
        let mut tareas = tokio::task::JoinSet::new();
        for (n, (idea, pedida)) in ideas.into_iter().enumerate() {
            let (infra, fichas, lote) = (infra.clone(), fichas.clone(), lote.clone());
            let la_dice = las_dice[n];
            let de_adultos = buzon.clone();
            tareas.spawn(async move {
                let (clase, idioma) = (pedida.clase(), pedida.idioma());
                let nombrado = [&pedida.titulo]
                    .into_iter()
                    .chain(&pedida.traducido)
                    .chain(&pedida.autor);
                let nombrado: Vec<&str> = nombrado.map(String::as_str).collect();
                // En cuanto se sabe qué obra es, no se elige una copia de otra: elegirla y tener que preguntar de nuevo a todas las fuentes
                // era lo que más tardaba.
                let es_otra = |r: &Resultado| {
                    let ficha = lote.ya(n);
                    let suya = |d: &Detalle| {
                        let cual = crate::es_esa::Cual::de(&pedida, Some(d), false);
                        cual.es(r) || la_dice && cual.puede_ser(r)
                    };
                    ficha.is_some_and(|d| !suya(&d))
                };
                let lo_es = || lote.ya(n).is_some_and(|d| crate::por_su_ficha::lo_dice(&d));
                let toca = || los_pide || adultos && lo_es();
                let vale = |r: &Resultado| match crate::unico::vale(r, &pedida) {
                    _ if es_otra(r) => Vale::No,
                    _ if !toca() && crate::adultos::sin_haberlo_pedido(r, &nombrado) => Vale::No,
                    true => Vale::Si,
                    false if crate::unico::solo_falla_el_idioma(r, &pedida) => Vale::EnOtroIdioma,
                    false => Vale::No,
                };
                let Some(clase) = consultor::categoria_de(clase) else {
                    let hallada =
                        en_cualquier_clase(&idea, idioma, adultos, equipo, &infra, &vale).await;
                    return (n, Ok(hallada), None);
                };
                let filtros = Filtros {
                    idioma,
                    ..Filtros::default()
                };
                let consta = lote.consta(n);
                let hay_fichas = fichas.is_some();
                let hallada = comprobar(&idea, clase, &filtros, adultos, equipo, &infra, &vale);
                let (hallada, consta) = tokio::join!(hallada, consta);
                if let Some(Consta::Es(d)) = &consta {
                    // Un drama erótico corriente, si lo nombra ella, es lo que quiere.
                    let suya = adultos || la_dice;
                    if !suya && crate::por_su_ficha::lo_dice(d) {
                        if let Some(h) = &hallada {
                            de_adultos.enviar(Evento::EsDeAdultos(h.resultado.clave()));
                        }
                        return (n, Ok(None), None);
                    }
                }
                // Si la ha pensado el modelo tiene que saberse cuál es.
                let varias = clase == Category::Movies
                    && idea.año.is_none()
                    && matches!(consta, Some(Consta::Varias(_)));
                if !la_dice && varias {
                    return (n, Err(Falta::Cual(cuales(consta))), None);
                }
                let ficha = match &consta {
                    Some(Consta::Es(d)) => Some(&**d),
                    _ => None,
                };
                let mut cual = crate::es_esa::Cual::de(&pedida, ficha, true);
                // Si hay otra que se llama igual solo se pregunta cuando de eso depende que la copia valga.
                if let Some(h) = hallada.as_ref().filter(|h| !cual.es(&h.resultado)) {
                    let sola = crate::es_esa::Cual::de(&pedida, ficha, false);
                    if sola.es(&h.resultado)
                        && !hay_tocayas(fichas.as_deref(), &idea.titulo, clase).await
                    {
                        cual = sola;
                    }
                }
                let es = |r: &Resultado| cual.es(r);
                let mut hallada = hallada;
                // Sin fichas a las que preguntar y sin que se haya dicho el año no hay con qué distinguirlas, y no se deja a nadie sin
                // nada.
                let se_distingue = hay_fichas || idea.año.is_some();
                if se_distingue && hallada.as_ref().is_some_and(|h| !es(&h.resultado)) {
                    let vale = |r: &Resultado| if es(r) { vale(r) } else { Vale::No };
                    let otra = comprobar(&idea, clase, &filtros, adultos, equipo, &infra, &vale);
                    let otra = otra.await.filter(|h| es(&h.resultado));
                    // Si la ha nombrado ella y no hay otra que lo diga, vale una que calla el año. La fila lo cuenta.
                    let calla = |h: &Hallada| la_dice && cual.puede_ser(&h.resultado);
                    // Está, y no se sabe si es la que se quiere: que diga de qué año, y no que no ha salido.
                    let la_que_hay = hallada.as_ref().map(|h| Candidata {
                        id: String::new(),
                        nombre: h.idea.titulo.clone(),
                        dato: String::new(),
                        año: h.resultado.ficha.año.and_then(|a| u16::try_from(a).ok()),
                    });
                    hallada = otra.or(hallada.filter(calla));
                    if hallada.is_none() && idea.año.is_none() {
                        let hay = la_que_hay.into_iter().filter(|c| c.año.is_some());
                        return (n, Err(Falta::Cual(hay.collect())), None);
                    }
                }
                let dirige = match &consta {
                    Some(Consta::Es(d)) => d.direccion.clone(),
                    _ => Vec::new(),
                };
                // «The Great Train Robbery» no es de Méliès, aunque lo crea el modelo.
                let mut hallada = hallada.filter(|_| !la_dirige_otro(&idea, &dirige));
                let ficha = match &consta {
                    Some(Consta::Es(d)) => Some(&**d),
                    _ => None,
                };
                let falta = hallada
                    .as_ref()
                    .and_then(|h| que_no_consta(&pedida, &h.resultado, ficha, hay_fichas));
                if let Some(falta) = falta {
                    return (n, Err(Falta::Confirmar(falta)), None);
                }
                // «Bridesmaids» es «La boda de mi mejor amiga» para quien tiene la app en español.
                if let (Some(h), Some(Consta::Es(d))) = (&mut hallada, &consta)
                    && !d.titulo().is_empty()
                {
                    let suyo = std::mem::replace(&mut h.idea.titulo, d.titulo().to_owned());
                    h.idea.original.get_or_insert(suyo);
                }
                (n, Ok(hallada), consta)
            });
        }
        let mut hay: Vec<Sale> = vec![Sale::Nada; cuantas];
        // La más corta de las que se pasan: solo se enseña si no hay ninguna que quepa, y diciéndolo.
        let mut la_mas_corta: Option<(u32, usize, Hallada, Box<Detalle>)> = None;
        let mut fin = Some(fin);
        let empieza = tokio::time::Instant::now();
        loop {
            let alguna = hay.iter().any(|h| matches!(h, Sale::Esta(..)));
            let hasta = if alguna && fin.is_some() { BASTA } else { tope };
            match tokio::time::timeout_at(empieza + hasta, tareas.join_next()).await {
                Ok(Some(Ok((n, Ok(hallada), Some(Consta::Es(d))))))
                    if que_no_pase_de
                        .zip(d.minutos)
                        .is_some_and(|(tope, m)| m > tope) =>
                {
                    let m = d.minutos.unwrap_or_default();
                    hay[n] = Sale::Larga(m);
                    let mejora = la_mas_corta.as_ref().is_none_or(|(otra, ..)| m < *otra);
                    if let Some(h) = hallada.filter(|_| mejora) {
                        la_mas_corta = Some((m, n, h, d));
                    }
                }
                Ok(Some(Ok((n, Ok(Some(h)), consta)))) => {
                    let ficha = match consta {
                        Some(Consta::Es(d)) => Some(d),
                        _ => None,
                    };
                    hay[n] = Sale::Esta(Box::new(h.resultado.clone()), ficha);
                    buzon.enviar(Evento::Consejo(id, Noticia::Hallada(Box::new(h))));
                }
                Ok(Some(Ok((n, Err(Falta::Confirmar(que)), _)))) => {
                    hay[n] = Sale::SinConfirmar(que)
                }
                Ok(Some(Ok((n, Err(Falta::Cual(v)), _)))) => hay[n] = Sale::Cual(v),
                Ok(Some(Ok((n, Ok(None), Some(Consta::NoConsta(parecidas)))))) => {
                    hay[n] = Sale::NoConsta(parecidas);
                }
                Ok(Some(_)) => {}
                Err(_) if hasta == BASTA => {
                    if let Some(fin) = fin.take() {
                        fin(hay.clone());
                    }
                }
                Ok(None) | Err(_) => break,
            }
        }
        let ninguna = !hay.iter().any(|h| matches!(h, Sale::Esta(..)));
        if let Some((_, n, h, d)) = la_mas_corta.filter(|_| ninguna) {
            hay[n] = Sale::Esta(Box::new(h.resultado.clone()), Some(d));
            buzon.enviar(Evento::Consejo(id, Noticia::Hallada(Box::new(h))));
        }
        buzon.enviar(Evento::Consejo(id, Noticia::Fin));
        if let Some(fin) = fin {
            fin(hay);
        }
    });
    match &mut s.aconsejando.hilo {
        Some((suyo, hilos)) if *suyo == id => hilos.push(hilo),
        otro => *otro = Some((id, vec![hilo])),
    }
}

fn de(s: &mut State, id: u64) -> Option<&mut Mensaje> {
    let es = |m: &Mensaje| m.consejo.as_ref().is_some_and(|c| c.id == id);
    let i = s.mensajes.iter().rposition(es)?;
    s.mensajes.get_mut(i)
}

/// Llega uno comprobado, o que ya no hay más.
pub(crate) fn recibir(s: &mut State, id: u64, noticia: Noticia) {
    match noticia {
        Noticia::Parecidos => {
            if let Some(c) = de(s, id).and_then(|m| m.consejo.as_mut()) {
                c.parecidos = true;
            }
        }
        Noticia::Fin => {
            let quedan = de(s, id).and_then(|m| m.consejo.as_mut()).is_some_and(|c| {
                c.tandas = c.tandas.saturating_sub(1);
                c.tandas > 0
            });
            if !quedan {
                s.aconsejando.hilo = None;
                acabar(s, id);
            }
        }
        Noticia::Hallada(h) => {
            if !crate::candado::deja_ver_el_resultado(s, &h.resultado) {
                return;
            }
            let preguntado = s.preguntado.clone();
            let Some(m) = de(s, id) else { return };
            let Some(c) = &mut m.consejo else { return };
            let ya = |o: &Hallada| o.resultado.clave() == h.resultado.clave();
            if c.halladas.iter().any(ya) {
                return;
            }
            c.halladas.push(*h);
            // Lo que se ha enseñado, para «el segundo» y para no repetirlos si pide otros.
            m.eco = Some(preguntado.eco(Decision::Consejo(Consejo {
                pedido: c.pedido.clone(),
                del_mac: c.del_mac.clone(),
                parecidos: c.parecidos,
                ideas: c.halladas.iter().map(|h| h.idea.clone()).collect(),
                afinar: Vec::new(),
            })));
            m.resultados = c.halladas.iter().map(|h| h.resultado.clone()).collect();
            if !c.cabeza.is_empty() {
                m.texto.clone_from(&c.cabeza);
            }
        }
    }
}

fn acabar(s: &mut State, id: u64) {
    let habla_el_modelo = s.va_directo;
    let Some(m) = de(s, id) else { return };
    let Some(c) = &mut m.consejo else { return };
    c.mirando = false;
    // Qué ha salido y qué no ya se lo cuenta él: «ahora mismo no encuentro «Lisboa»» no contesta a nada.
    if habla_el_modelo {
        m.texto.clear();
        return;
    }
    m.opciones = std::mem::take(&mut c.afinar);
    let nombres: Vec<String> = c.pensados.iter().map(|n| tf!("«{n}»")).collect();
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let dice = match c.halladas.len() {
        0 if !nombres.is_empty() => tf!("Ahora mismo no encuentro {} para descargar.", crate::formato::enumerar(&nombres)),
        _ if !c.cabeza.is_empty() => c.cabeza.clone(),
        1 if !nombres.is_empty() => t!("Esto es lo que hay:").to_owned(),
        _ if !nombres.is_empty() => t!("Estas son las que hay:").to_owned(),
        0 if c.del_mac.is_some() => String::new(),
        0 => t!("He pensado en varios, pero ahora mismo no encuentro ninguno que se pueda descargar. Dime algo más de lo que buscas \
              y lo intento otra vez.")
            .to_owned(),
        _ if c.parecidos => t!("No he encontrado justo eso. Lo que más se le acerca:").to_owned(),
        1 => t!("Solo he encontrado uno que se pueda descargar ya.").to_owned(),
        2 => t!("Solo he encontrado dos que se puedan descargar ya.").to_owned(),
        _ => tf!("{} se pueden descargar ya:", crate::formato::mayuscula(c.pedido.estos())),
    };
    m.texto = con_lo_del_mac(c.del_mac.as_ref(), &dice);
    let dicho = m.texto.clone();
    s.anuncios.push(dicho);
}

/// Primero, lo que ya tiene.
fn con_lo_del_mac(del_mac: Option<&DelMac>, dice: &str) -> String {
    let Some(DelMac { app, como }) = del_mac else {
        return dice.to_owned();
    };
    let ya = tf!("Ya lo tienes en el Mac: {app}. {como}")
        .trim_end()
        .to_owned();
    if dice.is_empty() {
        ya
    } else {
        format!("{ya}\n\n{dice}")
    }
}

/// Uno acabado, para las escenas.
pub(crate) fn muestra(
    s: &mut State,
    pedido: Pedido,
    halladas: Vec<Hallada>,
    afinar: Vec<String>,
    mirando: bool,
) {
    let id = s.entorno.numero();
    s.mensajes.push(Mensaje {
        resultados: halladas.iter().map(|h| h.resultado.clone()).collect(),
        consejo: Some(Box::new(Propuestas {
            id,
            pedido: pedido.clone(),
            del_mac: None,
            parecidos: false,
            halladas,
            afinar,
            mirando,
            pensados: Vec::new(),
            cabeza: String::new(),
            tandas: usize::from(mirando),
        })),
        ..Mensaje::nuevo(
            Rol::Asistente,
            tf!("Miro cuáles de {} se pueden descargar ya.", pedido.estos()),
        )
    });
    if !mirando {
        acabar(s, id);
    }
}

#[cfg(test)]
mod pruebas;

#[cfg(test)]
mod tests {
    use undaload_brain::assistant::{AssistantConfig, MachineFacts};
    use undaload_brain::eleccion;
    use undaload_brain::instalador::{Eleccion, Lugares, MODELO};
    use undaload_brain::memoria::reservada;
    use undaload_brain::servidor::{EnDisco, Servidor};

    use super::*;

    /// Escritas antes que nada de esto, y no se ajusta con ellas.
    const VAGAS: [(&str, &str); 30] = [
        ("games", "un juego de estrategia"),
        ("games", "un juego para mi Mac"),
        ("games", "algo de carreras para jugar con mi hijo"),
        ("games", "juegos de puzles tranquilos"),
        ("games", "un juego de construir ciudades"),
        ("games", "quiero jugar a algo de rol antiguo"),
        ("movies", "una peli de miedo"),
        ("movies", "una comedia para ver en familia"),
        ("tv", "una serie corta de misterio"),
        ("movies", "algo parecido a Blade Runner"),
        ("movies", "cine clásico en blanco y negro"),
        ("movies", "no sé qué ver esta noche"),
        ("books", "algo para leer en la playa"),
        ("books", "una novela histórica"),
        ("books", "un libro para empezar con la filosofía"),
        ("books", "cuentos para leer a mi hija de seis años"),
        ("books", "novela negra que enganche"),
        ("books", "algo de ciencia ficción para leer"),
        ("music", "música para estudiar"),
        ("music", "algo de jazz tranquilo"),
        ("music", "música para correr"),
        ("music", "música clásica para dormir"),
        ("music", "rock de los setenta"),
        ("music", "algo de flamenco"),
        ("software", "un editor de vídeo gratis"),
        ("software", "un programa para grabar la pantalla"),
        ("software", "algo para retocar fotos"),
        ("software", "una app para tomar notas"),
        ("software", "un programa para escuchar música"),
        ("software", "algo para comprimir archivos"),
    ];
    /// Lo que nombra algo se sigue buscando.
    const CON_NOMBRE: [&str; 10] = [
        "juego de tronos",
        "el juego del calamar",
        "terror",
        "algo de estopa",
        "una de tarantino",
        "quiero ver el señor de los anillos",
        "la vida es bella",
        "stardew valley",
        "cien años de soledad",
        "instala vlc",
    ];

    /// El modelo de la app, con el tope de memoria que se diga, en GiB. No se carga si el Mac se queda sin sitio.
    async fn el_de_la_app(tope: f64) -> (Servidor, Assistant) {
        let equipo = MachineFacts::probe();
        let datos = std::env::temp_dir().join(format!("undaload-consejo-{}", std::process::id()));
        let lugares = Lugares::del_usuario(&datos);
        let entera = lugares
            .instalada(&equipo, Eleccion::default())
            .expect("modelo y motor en disco");
        let ajuste = eleccion::con_tope(&equipo, &entera.ajuste, tope * 1024.0).expect("cabe");
        let instalacion = lugares.con_ajuste(ajuste).expect("está entera");
        let antes = reservada().expect("se mide");
        assert!(antes + tope + 1.0 <= 19.5, "no cabe: ya hay {antes:.1} GiB");
        let servidor = Servidor::arrancar(&instalacion, &equipo, &lugares.propia, EnDisco::DePaso)
            .await
            .expect("arranca");
        let asistente = Assistant::new(AssistantConfig {
            chat_model: MODELO.to_owned(),
            chat_url: format!("{}/v1", servidor.base()),
            chat_key: Some(servidor.clave().to_owned()),
            limite: servidor.limite(),
            ..AssistantConfig::default()
        });
        (servidor, asistente)
    }

    fn asistente() -> Assistant {
        let url = std::env::var("UNDALOAD_MODELO_URL").expect("dónde está el modelo");
        assert!(url.starts_with("http://127.0.0.1:"), "solo uno de este Mac");
        Assistant::new(AssistantConfig {
            chat_model: std::env::var("UNDALOAD_MODELO").expect("cuál"),
            chat_url: url,
            chat_key: std::env::var("UNDALOAD_MODELO_CLAVE").ok(),
            ..AssistantConfig::default()
        })
    }

    /// La conversación entera, como la ve la persona: deja una foto de cada paso donde diga `UNDALOAD_FOTOS`. Las
    /// peticiones, en `UNDALOAD_CHARLA`, separadas por `|`.
    #[test]
    #[ignore = "usa el modelo y la red"]
    fn en_vivo_la_conversacion() {
        use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

        let fotos = std::path::PathBuf::from(std::env::var("UNDALOAD_FOTOS").expect("dónde"));
        let charla = std::env::var("UNDALOAD_CHARLA").expect("qué se pide");
        let chat_url = std::env::var("UNDALOAD_MODELO_URL").expect("dónde está el modelo");
        assert!(
            chat_url.starts_with("http://127.0.0.1:"),
            "solo uno de este Mac"
        );
        let chat_model = std::env::var("UNDALOAD_MODELO").expect("cuál");
        let base = std::env::temp_dir().join(format!("undaload-charla-{}", std::process::id()));
        let ajustes = HeadlessStepperConfig::default()
            .size(1120.0, 900.0)
            .scene("asistente")
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        visor.update(|s, tx| {
            s.entorno = runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno")
                .sin_componentes();
            runtime::conectar(s, Arc::new(|| ()));
            s.mensajes.clear();
            s.asistente.motor_elegido = true;
            s.asistente.direccion_elegida = Some(chat_url);
            s.asistente.modelo_elegido = Some(chat_model);
            tx.instant();
        });
        let foto = |visor: &mut HeadlessStepper<State>, nombre: &str| {
            // Las portadas se dibujan aparte, y las dudosas esperan al modelo de significado.
            for _ in 0..if nombre.ends_with("acabar") { 400 } else { 20 } {
                visor.update(|s, tx| {
                    runtime::poll(s, 0.0, tx);
                });
                visor.step_frames(2).expect("fotogramas");
                std::thread::sleep(Duration::from_millis(30));
            }
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            let alto = f.bytes.len() / 4 / f.width as usize;
            let mut ppm = format!("P6\n{} {alto}\n255\n", f.width).into_bytes();
            ppm.extend(
                f.bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[0], p[1], p[2]]),
            );
            std::fs::write(fotos.join(format!("{nombre}.ppm")), ppm).expect("guardar");
        };
        for (n, pide) in charla.split('|').enumerate() {
            let empieza = std::time::Instant::now();
            visor.update(|s, _| {
                s.borrador = rune::TextEdit::new(pide);
                runtime::preguntar(s);
            });
            let mut van = 0;
            loop {
                visor.update(|s, tx| {
                    runtime::poll(s, 0.0, tx);
                });
                visor.step_frames(1).expect("fotograma");
                std::thread::sleep(Duration::from_millis(30));
                let s = visor.state();
                let halladas = s.mensajes.last().and_then(|m| m.consejo.as_ref());
                let cuantas = halladas.map_or(0, |c| c.halladas.len());
                let sigue = s.pensando || s.hueco.hay() || s.aconsejando.hilo.is_some();
                if cuantas > van {
                    van = cuantas;
                    println!(
                        "{pide}: {van} a los {:.1} s",
                        empieza.elapsed().as_secs_f32()
                    );
                    if van == 2 {
                        foto(&mut visor, &format!("{n}-llegando"));
                    }
                }
                assert!(empieza.elapsed() < Duration::from_secs(180), "no acaba");
                if !sigue {
                    break;
                }
            }
            println!(
                "{pide}: acaba a los {:.1} s",
                empieza.elapsed().as_secs_f32()
            );
            foto(&mut visor, &format!("{n}-al-acabar"));
        }
        for m in &visor.state().mensajes {
            let suyas = m
                .consejo
                .iter()
                .flat_map(|c| c.halladas.iter().map(Hallada::nombre));
            println!("{:?} {} {:?}", m.rol, m.texto, suyas.collect::<Vec<_>>());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    #[ignore = "usa el modelo y la red"]
    async fn en_vivo_la_bateria() {
        let tope = std::env::var("UNDALOAD_TOPE").ok();
        let suyo = match tope.and_then(|t| t.parse().ok()) {
            Some(tope) => Some(el_de_la_app(tope).await),
            None => None,
        };
        let (_servidor, a) = suyo.map_or_else(|| (None, asistente()), |(s, a)| (Some(s), a));
        let infra = Arc::new(InfraRed::nueva());
        let solo = std::env::var("UNDALOAD_SOLO").unwrap_or_default();
        let mut bien = 0;
        let mut son = 0;
        for (clase, pide) in VAGAS
            .iter()
            .filter(|(c, p)| solo.is_empty() || solo == *c || p.contains(&solo))
        {
            son += 1;
            let empieza = std::time::Instant::now();
            let d = decidir(
                &a,
                vec![Message::user(*pide)],
                pide,
                &Situacion::default(),
                &infra,
            )
            .await;
            let penso = empieza.elapsed().as_secs_f32();
            let Ok(Decision::Consejo(c)) = d else {
                println!("MAL  «{pide}»: {d:?}\n");
                continue;
            };
            let suya = consultor::categoria_de(c.pedido.clase).expect("clase");
            let mut hay = Vec::new();
            let mut dichas = c.ideas.clone();
            let mut miradas = comprobar_todas(
                &c.ideas,
                suya,
                &Filtros::default(),
                false,
                None,
                &infra,
                &mut |h| {
                    hay.push(h);
                    hay.len() < BASTAN
                },
            )
            .await;
            if hay.len() < POCAS {
                let fuera: Vec<String> = dichas.iter().map(|i| i.titulo.clone()).collect();
                let historial = [Message::user(*pide)];
                let otras = proponer(&a, &c.pedido, &historial, &fuera, true, &infra)
                    .await
                    .expect("otras");
                println!(
                    "       segunda vuelta: {:?}",
                    otras.ideas.iter().map(|i| &i.titulo).collect::<Vec<_>>()
                );
                miradas = dichas.len()
                    + comprobar_todas(
                        &otras.ideas,
                        suya,
                        &Filtros::default(),
                        false,
                        None,
                        &infra,
                        &mut |h| {
                            hay.push(h);
                            hay.len() < BASTAN
                        },
                    )
                    .await;
                dichas.extend(otras.ideas);
            }
            let de_la_clase =
                undaload_brain::assistant::Category::parse(clase) == Some(c.pedido.clase);
            let vale = hay.len() >= 3 && de_la_clase;
            bien += usize::from(vale);
            println!(
                "{} «{pide}» → {:?} «{}» · {penso:.1}s + {:.1}s · {} de {miradas} (de {}) · afinar {:?}",
                if vale { "bien" } else { "MAL " },
                c.pedido.clase,
                c.pedido.sobre,
                empieza.elapsed().as_secs_f32() - penso,
                hay.len(),
                c.ideas.len(),
                c.afinar
            );
            for Hallada {
                en_mac,
                idea: i,
                resultado: r,
            } in &hay
            {
                println!(
                    "       {} ({:?}) {}\n          ← {} · {:?} · {}",
                    i.titulo,
                    i.año,
                    i.porque,
                    r.hit.title,
                    r.hit.source,
                    en_mac.map_or("", EnMac::frase)
                );
            }
            let faltan: Vec<&str> = dichas
                .iter()
                .take(miradas)
                .filter(|i| !hay.iter().any(|h| h.idea.porque == i.porque))
                .map(|i| i.titulo.as_str())
                .collect();
            println!("       sin encontrar: {faltan:?}\n");
        }
        println!("{bien} de {son}");
        for pide in CON_NOMBRE
            .iter()
            .filter(|_| solo.is_empty() || solo == "nombre")
        {
            let d = decidir(
                &a,
                vec![Message::user(*pide)],
                pide,
                &Situacion::default(),
                &infra,
            )
            .await;
            let vale = matches!(d, Ok(Decision::Search(_)));
            println!("{} «{pide}»: {d:?}", if vale { "bien" } else { "MAL " });
        }
        // Lo ya dicho no se pierde.
        let antes = vec![
            Message::user("Un juego para mi Mac"),
            Message::assistant(
                r#"{"action":"suggest","category":"games","about":"juego para Mac","language":null,"shown":["0 A.D.","SuperTuxKart"]}"#,
            ),
        ];
        for pide in ["Un juego de estrategia", "otros", "el segundo"] {
            let mut dicho = antes.clone();
            dicho.push(Message::user(pide));
            let d = decidir(&a, dicho, pide, &Situacion::default(), &infra).await;
            println!("después: «{pide}» → {d:?}");
        }
    }

    /// Qué da cada clase, para mirarlo: `UNDALOAD_CONSEJO="games:0 A.D.;OpenTTD|movies:Nosferatu=Nosferatu"`.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_que_se_encuentra() {
        let infra = Arc::new(InfraRed::nueva());
        let pide = std::env::var("UNDALOAD_CONSEJO").expect("qué");
        for tanda in pide.split('|') {
            let (clase, titulos) = tanda.split_once(':').expect("clase:títulos");
            let clase = Category::ALL
                .into_iter()
                .find(|c| c.id() == clase)
                .expect("clase");
            for t in titulos.split(';') {
                let (titulo, original) = t.split_once('=').unwrap_or((t, ""));
                let idea = Idea {
                    titulo: titulo.to_owned(),
                    original: (!original.is_empty()).then(|| original.to_owned()),
                    ..Idea::default()
                };
                let empieza = std::time::Instant::now();
                let r = comprobar(
                    &idea,
                    clase,
                    &Filtros::default(),
                    false,
                    None,
                    &infra,
                    &|_| Vale::Si,
                )
                .await;
                println!(
                    "{:9} {:32} {:4.1}s {}",
                    clase.id(),
                    titulo,
                    empieza.elapsed().as_secs_f32(),
                    r.map_or_else(
                        || "—".to_owned(),
                        |h| {
                            let r = &h.resultado.hit;
                            format!(
                                "{} ← {} · {:?} · {:?}",
                                h.nombre(),
                                r.title,
                                r.source,
                                r.seeders
                            )
                        }
                    )
                );
            }
        }
    }
}

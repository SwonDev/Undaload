//! La segunda vuelta: si falta una temporada o el idioma que se ha pedido, se vuelve a preguntar solo por ese
//! hueco, unas pocas veces y sin repetir ninguna pregunta.

use undaload_sources::entera::{Cuerpo, Familia};
use undaload_sources::idioma::Lengua;
use undaload_sources::rank;

use super::{ObraEntera, serie_que_se_sigue, tramos};
use crate::consultor;
use crate::runtime::Evento;
use crate::state::{Busqueda, State};

/// Preguntas que se hacen como mucho sin que nadie las pida, y las mismas si se piden.
const TOPE: usize = 4;

/// Lo que se ha vuelto a preguntar en una búsqueda.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vuelta {
    /// Ya se ha mirado qué falta sin que nadie lo pidiera.
    pub mirada: bool,
    /// Preguntas hechas: ninguna se repite.
    pub hechas: Vec<String>,
    /// Las que aún no han contestado.
    pub esperando: usize,
    /// Por qué se ha vuelto a preguntar: «la temporada 3 en castellano».
    pub por: Vec<String>,
}

/// Lo que falta: qué preguntar y cómo se cuenta.
fn huecos(obra: &ObraEntera, b: &Busqueda) -> (Vec<String>, Vec<String>) {
    if consultor::a_quien_volver(b.categoria).is_empty() {
        return Default::default();
    }

    let en_que = en_que_idioma(&obra.pedidas);
    let titulo = serie_que_se_sigue(obra).unwrap_or_else(|| obra.orden.titulo.clone());
    // El nombre en español y el que usan las fuentes suelen ser distintos.
    let nombres: Vec<String> = [titulo, obra.orden.titulo.clone()]
        .into_iter()
        .filter(|n| !rank::palabras_clave(n).is_empty())
        .collect();
    let Some(suyo) = nombres.first() else {
        return Default::default();
    };
    let en_espanol = nombres.last().unwrap_or(suyo);
    let (mut preguntas, mut por) = (Vec::new(), Vec::new());
    let (mut sin_nada, mut sin_idioma) = (Vec::new(), Vec::new());
    for bloque in &obra.orden.bloques {
        let Cuerpo::Temporada(t) = &bloque.cuerpo else {
            continue;
        };
        // Lo que no consta que se haya emitido no es un hueco.
        if t.numero == 0 || t.emitidos.as_ref().is_none_or(Vec::is_empty) {
            continue;
        }
        if t.lenguas().is_empty() {
            sin_nada.push(t.numero);
        } else if !obra.pedidas.is_empty() && !obra.pedidas.iter().any(|l| t.hay(*l).is_some()) {
            sin_idioma.push(t.numero);
        }
    }
    for n in &sin_nada {
        preguntas.push(format!("{suyo} S{n:02}"));
        preguntas.push(format!("{en_espanol} temporada {n}"));
    }
    if !sin_nada.is_empty() {
        por.push(las_temporadas(&sin_nada));
    }
    let de_otra_cosa = obra.orden.familia != Familia::Serie
        && !obra.pedidas.is_empty()
        && obra.sirve()
        && !obra.lenguas().iter().any(|l| obra.pedidas.contains(l));
    if let Some((palabra, dicho)) = en_que
        && (!sin_idioma.is_empty() || de_otra_cosa)
    {
        let mut suyas = vec![format!("{en_espanol} {palabra}")];
        if palabra == "castellano" {
            suyas.push(format!("{en_espanol} español"));
        }
        if !sin_idioma.is_empty() {
            suyas.push(format!("{suyo} temporada"));
            por.push(format!("{} {dicho}", las_temporadas(&sin_idioma)));
        } else {
            por.push(tf!("lo que haya {dicho}"));
        }
        // Lo que se ha pedido va antes que completar temporadas.
        suyas.append(&mut preguntas);
        preguntas = suyas;
    }
    let mut vistas: Vec<String> = b.vuelta.hechas.clone();
    vistas.push(b.texto.to_lowercase());
    preguntas.retain(|p| {
        let p = p.to_lowercase();
        let nueva = !vistas.contains(&p);
        vistas.push(p);
        nueva
    });
    preguntas.truncate(TOPE);
    if preguntas.is_empty() {
        por.clear();
    }
    (preguntas, por)
}

fn las_temporadas(cuales: &[u32]) -> String {
    let n = tramos(cuales.iter().copied());
    if cuales.len() == 1 {
        tf!("la temporada {n}")
    } else {
        tf!("las temporadas {n}")
    }
}

/// La palabra con la que se publica en ese idioma y cómo se dice.
fn en_que_idioma(pedidas: &[Lengua]) -> Option<(&'static str, &'static str)> {
    if pedidas.contains(&Lengua::Castellano) && pedidas.contains(&Lengua::Latino) {
        Some(("castellano", t!("en español")))
    } else if pedidas.contains(&Lengua::Castellano) {
        Some(("castellano", t!("en castellano")))
    } else if pedidas.contains(&Lengua::Latino) {
        Some(("latino", t!("en latino")))
    } else if pedidas.contains(&Lengua::Subtitulada) {
        Some(("vose", t!("con subtítulos en español")))
    } else {
        None
    }
}

/// Han contestado todas: si falta algo que se sabe que existe, se pregunta por ello una vez.
pub(crate) fn al_acabar(s: &mut State) {
    let Some(b) = s
        .busqueda
        .as_mut()
        .filter(|b| !b.vuelta.mirada && !b.fichando)
    else {
        return;
    };
    b.vuelta.mirada = true;
    s.asegurar_resultados();
    if let Some(obra) = s.entera.clone() {
        preguntar(s, &obra);
    }
}

/// ¿Queda algo por lo que volver a preguntar?
pub(crate) fn puede_volver(s: &State, obra: &ObraEntera) -> bool {
    s.busqueda
        .as_ref()
        .filter(|b| b.id == obra.busqueda && b.pendientes() == 0 && b.vuelta.esperando == 0)
        .is_some_and(|b| !huecos(obra, b).0.is_empty())
}

/// La persona pide que se busque lo que falta.
pub(crate) fn pedir(s: &mut State, obra: &ObraEntera) {
    if puede_volver(s, obra) {
        preguntar(s, obra);
    }
}

fn preguntar(s: &mut State, obra: &ObraEntera) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == obra.busqueda) else {
        return;
    };
    let (preguntas, por) = huecos(obra, b);
    if preguntas.is_empty() {
        return;
    }
    b.vuelta.esperando += preguntas.len();
    b.vuelta
        .hechas
        .extend(preguntas.iter().map(|p| p.to_lowercase()));
    for motivo in por {
        if !b.vuelta.por.contains(&motivo) {
            b.vuelta.por.push(motivo);
        }
    }
    let (id, texto, nombres) = (b.id, b.texto.clone(), b.nombres.clone());
    let (categoria, filtros) = (b.categoria, b.filtros.clone());
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        for pregunta in preguntas {
            for lote in consultor::volver_a_preguntar(&pregunta, categoria, &infra).await {
                let (mas, llegada) =
                    consultor::preparar_lote(lote, &texto, &nombres, categoria, &filtros);
                buzon.enviar(Evento::Llegada {
                    busqueda: id,
                    llegada,
                });
                buzon.enviar(Evento::Parcial { busqueda: id, mas });
            }
            buzon.enviar(Evento::DeVuelta(id));
        }
    });
}

/// Una de las preguntas ha terminado.
pub(crate) fn recibir(s: &mut State, id: u64) {
    if let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) {
        b.vuelta.esperando = b.vuelta.esperando.saturating_sub(1);
        s.marcar_reordenar();
    }
}

/// Lo que se ha hecho para encontrarla, en una línea.
pub(crate) fn lo_hecho(b: &Busqueda) -> String {
    const NOMBRES: usize = 2;
    let fuentes = b.contestadas();
    // Si han contestado todas y no faltaba nada, no hay nada que contar.
    if fuentes == 0 || (fuentes == b.preguntadas() && b.vuelta.por.is_empty()) {
        return String::new();
    }
    let mut nombres = vec![b.texto.as_str()];
    for n in &b.nombres {
        let igual = |a: &str| rank::palabras_clave(a) == rank::palabras_clave(n);
        let suyo = !b.de_sus_obras.contains(n);
        if suyo && nombres.len() < NOMBRES && !nombres.iter().any(|a| igual(a)) {
            nombres.push(n);
        }
    }
    let nombres: Vec<String> = nombres.iter().map(|n| tf!("«{n}»")).collect();
    let fuentes = if fuentes == 1 {
        t!("Ha contestado 1 fuente").to_owned()
    } else {
        tf!("Han contestado {fuentes} fuentes")
    };
    // Si han contestado todas, no hay nada que contar: solo importa cuando falta alguna.
    let mut dicho = if b.fallidas() + b.pendientes() > 0 {
        tf!("{fuentes} a {}.", nombres.join(t!(" y ")))
    } else {
        String::new()
    };
    if !b.vuelta.por.is_empty() {
        let que = b.vuelta.por.join(t!(" y "));
        let sigue = if b.vuelta.esperando > 0 {
            t!("estoy volviendo a preguntar")
        } else {
            t!("he vuelto a preguntar")
        };
        let falta = if que.contains("las temporadas") || b.vuelta.por.len() > 1 {
            t!("Faltaban")
        } else {
            t!("Faltaba")
        };
        dicho.push_str(&format!(" {falta} {que}: {sigue}."));
    }
    dicho.trim_start().to_owned()
}

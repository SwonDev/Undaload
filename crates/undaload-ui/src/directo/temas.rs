//! Los temas, hablando: verlos, hacer uno, cambiarlo, ponérselo, quitarlo y volver al de antes. Aquí no se pregunta nada: se ve al
//! momento y el aviso lleva «Deshacer».

use serde::Deserialize;
use serde_json::{Map, Value};
use undaload_brain::agente::cerebro::Llamada;

use super::Hace;
use crate::apariencia::Cual;
use crate::mis_temas::{self, id_de};
use crate::state::State;
use crate::temas::Identidad;
use crate::temas::deriva::{Siete, con_caracter, se_distinguen};
use crate::temas::suyo::{Mandos, No, TemaSuyo, escrito};

/// Con menos, de un vistazo son el mismo.
const IGUALES: f32 = 0.025;

/// Hace lo que pide esa llamada. Nada, si no es de este grupo.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let hace: fn(&mut State, Map<String, Value>) -> Result<String, String> = match l.nombre.as_str()
    {
        "ver_temas" => |s, _| Ok(ver(s)),
        "crear_tema" => crear,
        "cambiar_tema" => cambiar,
        "con_tema" => con_uno,
        _ => return None,
    };
    let argumentos = if l.argumentos.trim().is_empty() {
        "{}"
    } else {
        &l.argumentos
    };
    let Ok(pide) = serde_json::from_str(argumentos) else {
        return Some(Hace::falta("the arguments are not valid JSON."));
    };
    let antes = huella(s);
    let dice = hace(s, pide);
    Some(match dice {
        Ok(dice) if l.nombre == "ver_temas" => Hace::Sabe(dice),
        Ok(dice) => Hace::mirado(
            Some(huella(s) != antes),
            dice,
            "The themes are still as they were.",
        ),
        Err(motivo) => Hace::no(motivo),
    })
}

/// Los que tiene y el que lleva: si no cambia, no se ha hecho nada.
fn huella(s: &State) -> (Cual, Vec<Cual>) {
    let suyos = s.mis_temas.todos.iter().cloned().map(Cual::Suyo);
    (s.apariencia.cual().clone(), suyos.collect())
}

/// Uno, por su identificador.
fn de_id(s: &State, id: &str) -> Result<Cual, String> {
    s.mis_temas
        .de_id(id.trim())
        .ok_or_else(|| format!("There is no theme {id}: ver_temas gives the ids."))
}

fn todos(s: &State) -> Vec<Cual> {
    let suyos = s.mis_temas.todos.iter().cloned().map(Cual::Suyo);
    Identidad::TODAS
        .into_iter()
        .map(Cual::DeSerie)
        .chain(suyos)
        .collect()
}

fn ver(s: &State) -> String {
    let puesto = s.apariencia.cual();
    let mut dice = vec!["id «name», background and accent in dark and in light:".to_owned()];
    dice.extend(todos(s).iter().map(|c| {
        let [oscuro, claro] = [true, false].map(|oscuro| {
            let p = c.paleta(oscuro);
            format!("{} {}", escrito(p.fondos[1]), escrito(p.acento))
        });
        let de = match c {
            Cual::DeSerie(_) => " (built-in)",
            Cual::Suyo(_) => " (theirs)",
        };
        let lleva = if c == puesto { ", wearing it now" } else { "" };
        format!(
            "{} «{}»{de}, {oscuro}, {claro}{lleva}",
            id_de(c),
            c.nombre()
        )
    }));
    dice.push(format!(
        "The one they are wearing, whole:\n{}",
        entero(puesto).escribir()
    ));
    dice.join("\n")
}

/// Ese, con sus siete colores y sus mandos a la vista. De uno de serie, una copia.
fn entero(cual: &Cual) -> TemaSuyo {
    match cual {
        Cual::Suyo(t) => (**t).clone(),
        Cual::DeSerie(i) => {
            let siete = [false, true].map(|oscuro| Siete::de(&i.paleta(oscuro)));
            TemaSuyo::nuevo("", i.nombre(), siete, Mandos::DE_SERIE).expect("tiene nombre")
        }
    }
}

fn leer(id: &str, v: &Value) -> Result<TemaSuyo, String> {
    TemaSuyo::leer(id, &v.to_string()).map_err(|no| match no {
        No::NoSeEntiende(que) => format!("The theme is not complete: {que}."),
        No::Color(cual) => format!("«{cual}» is not a colour: write them as #0a7072."),
        No::SinNombre => "It needs a name.".to_owned(),
        No::DeOtraVersion => "It is for a newer version of the app.".to_owned(),
    })
}

fn crear(s: &mut State, mut pide: Map<String, Value>) -> Result<String, String> {
    pide.insert("undaload".to_owned(), "tema 1".into());
    let t = leer("", &Value::Object(pide))?;
    let [mut claro, oscuro] = t.siete;
    claro.pagina = con_caracter(&claro);
    let t = TemaSuyo::nuevo("", &t.nombre, [claro, oscuro], t.mandos).map_err(|e| e.to_string())?;
    let suyas = |c: &Cual| [false, true].map(|oscuro| c.paleta(oscuro));
    let nuevas = [false, true].map(|oscuro| t.paleta(oscuro));
    let casi = todos(s)
        .into_iter()
        .find(|c| se_distinguen(&nuevas, &suyas(c)) < IGUALES);
    if let Some(c) = casi {
        return Err(format!(
            "It looks almost the same as «{}», which they already have. Change the background and the waves, or use con_tema to put that one on.",
            c.nombre()
        ));
    }
    ponerle_el_nuevo(s, t)
}

fn ponerle_el_nuevo(s: &mut State, t: TemaSuyo) -> Result<String, String> {
    let antes = s.apariencia.cual().nombre().to_owned();
    let t = mis_temas::anadir(s, t)?;
    let id = id_de(&Cual::Suyo(t.clone()));
    Ok(format!(
        "They are wearing it now: «{}», {id}. Before, «{antes}». The app has told them, with a button to undo it.",
        t.nombre
    ))
}

fn cambiar(s: &mut State, mut pide: Map<String, Value>) -> Result<String, String> {
    let cual = match pide.remove("id").as_ref().and_then(Value::as_str) {
        Some(id) if !id.trim().is_empty() => de_id(s, id)?,
        _ => s.apariencia.cual().clone(),
    };
    let era = entero(&cual);
    let mut v = serde_json::from_str(&era.escribir()).map_err(|e| e.to_string())?;
    encima(&mut v, Value::Object(pide));
    let nuevo = leer(&era.id, &v)?;
    if nuevo == era {
        return Err("Nothing in it changes with that.".to_owned());
    }
    if let Cual::DeSerie(i) = cual {
        let dice = ponerle_el_nuevo(s, nuevo)?;
        return Ok(format!(
            "«{}» is built-in and stays as it was: this is a copy of their own. {dice}",
            i.nombre()
        ));
    }
    let puesto = s.apariencia.cual() == &cual;
    let id = id_de(&cual);
    let nombre = mis_temas::cambiar_hablando(s, nuevo)?;
    let se_ve = if puesto {
        "They see it already"
    } else {
        "They are not wearing it: con_tema puts it on"
    };
    Ok(format!(
        "Changed: «{nombre}», {id}. {se_ve}. The app has told them, with a button to undo it."
    ))
}

/// Pone lo que viene encima de lo que hay, también por dentro. Lo que venga vacío no quita nada.
fn encima(hay: &mut Value, viene: Value) {
    match (hay, viene) {
        (_, Value::Null) => {}
        (Value::Object(hay), Value::Object(viene)) => {
            for (k, v) in viene {
                encima(hay.entry(k).or_insert(Value::Null), v);
            }
        }
        (hay, viene) => *hay = viene,
    }
}

fn con_uno(s: &mut State, pide: Map<String, Value>) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Que {
        Poner,
        Quitar,
        Deshacer,
    }
    #[derive(Deserialize)]
    struct Pide {
        accion: Que,
        #[serde(default)]
        id: String,
    }
    let p: Pide = serde_json::from_value(Value::Object(pide)).map_err(|e| format!("{e}."))?;
    if matches!(p.accion, Que::Deshacer) {
        if !mis_temas::se_puede_volver(s) {
            return Err("There is nothing to undo with themes.".to_owned());
        }
        mis_temas::volver(s);
        s.cerrar_aviso();
        return Ok(format!(
            "Undone. They are wearing «{}».",
            s.apariencia.cual().nombre()
        ));
    }
    let cual = de_id(s, &p.id)?;
    let nombre = cual.nombre().to_owned();
    match (p.accion, &cual) {
        (Que::Quitar, Cual::DeSerie(_)) => {
            Err(format!("«{nombre}» is built-in: it cannot be taken away."))
        }
        (Que::Quitar, Cual::Suyo(t)) => {
            mis_temas::quitar(s, &t.id);
            Ok(format!(
                "Taken away: «{nombre}». The app has told them, with a button to undo it. They are wearing «{}».",
                s.apariencia.cual().nombre()
            ))
        }
        _ if s.apariencia.cual() == &cual => Err(format!("They are already wearing «{nombre}».")),
        _ => {
            mis_temas::poner_hablando(s, cual);
            Ok(format!(
                "They are wearing «{nombre}» now. The app has told them, with a button to undo it."
            ))
        }
    }
}

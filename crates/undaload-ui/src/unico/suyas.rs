//! Lo que hay en Descargas, para quien entiende de cuál se habla: qué es cada una, cómo va y cuál se nombró la última. La app no adivina
//! cuál es «el disco ese»: da la lista, y hace lo que se le diga con lo que se elija de ella, si la persona lo ha mandado.

use undaload_brain::agente::orden::{Asa, De};
use undaload_brain::turno::{self as dice, Acto};
use undaload_sources::publicacion::nombre_llano;

use crate::descarga::{self, Situacion};
use crate::state::{Fila, State, Verificacion};
use crate::turno;

/// Las que se le dan a leer.
const CABEN: usize = 15;

/// ¿Habla de algo que ya tiene o se está descargando? Entonces lo primero que ve es qué hay.
pub(crate) fn habla_de_ellas(dicho: &str) -> bool {
    let actos = [Acto::Parar, Acto::Seguir, Acto::Borrar, Acto::Abrir];
    dice::leer(dicho).is_some() || actos.iter().any(|a| dice::manda(dicho, *a))
}

/// La lista. El número de cada una es suyo en toda la conversación. Nada, si no hay ninguna.
pub(crate) fn lista(s: &mut State) -> Option<String> {
    let nombradas = turno::de_las_que_se_habla(s);
    let mut filas = crate::candado::filas(s);
    // Delante la que se ha nombrado y lo que falta por llegar.
    filas.sort_by_key(|f| (!nombradas.contains(&f.id), f.terminada()));
    filas.truncate(CABEN);
    let mut renglones: Vec<String> = Vec::new();
    for f in &filas {
        let n = el_numero_de(s, &f.id);
        let ultima = nombradas
            .contains(&f.id)
            .then_some("the last one mentioned");
        let partes = [
            Some(format!("d{n}")),
            Some(citado(&crate::candado::titulo(s, f))),
            Some(turno::que_es(s, f).to_owned()),
            Some(como_va(s, f)),
            donde_esta(f),
            se_puede_ver(s, f),
            ultima.map(str::to_owned),
        ];
        renglones.push(partes.into_iter().flatten().collect::<Vec<_>>().join(" · "));
    }
    let altas = s.altas.iter();
    let altas = altas.filter(|(c, a)| crate::candado::deja_ver_el_alta(s, c, a));
    let altas: Vec<(String, String)> = altas.map(|(c, a)| (c.clone(), como_empieza(a))).collect();
    for (clave, como) in altas {
        let n = el_numero_de(s, &clave);
        let nombre = citado(&turno::como_se_llama_la_que_se_prepara(s, &clave));
        renglones.push(format!("d{n} · {nombre} · {como}"));
    }
    (!renglones.is_empty()).then(|| renglones.join("\n"))
}

/// La que tiene ese número.
pub(crate) fn cual_es(s: &State, id: &str) -> Option<String> {
    use crate::directo::codigos;
    let suyo = codigos::leer(id, s.unico.suyas.len(), codigos::de_descarga);
    let numero = || Some(Asa::leer(id).filter(|a| a.de == De::Descarga)?.n as usize);
    let n = suyo.or_else(numero)?;
    s.unico.suyas.get(n.checked_sub(1)?).cloned()
}

pub(crate) fn el_numero_de(s: &mut State, id: &str) -> usize {
    let suyas = &mut s.unico.suyas;
    let n = suyas.iter().position(|x| x == id);
    n.unwrap_or_else(|| {
        suyas.push(id.to_owned());
        suyas.len() - 1
    }) + 1
}

/// El mismo, entre comillas: es un nombre que ha escrito cualquiera, y no parte de lo que se le dice.
fn citado(titulo: &str) -> String {
    format!("\"{}\"", corto(titulo))
}

/// Su nombre, sin nada más que lo que lo nombra: lo ha podido escribir cualquiera.
pub(crate) fn corto(titulo: &str) -> String {
    const PALABRAS: usize = 10;
    let sin_signos = titulo.split(|c: char| !(c.is_alphanumeric() || " '’&:.-".contains(c)));
    let sin_signos = sin_signos.collect::<Vec<_>>().join(" ");
    let palabras = sin_signos.split_whitespace().take(PALABRAS);
    palabras.collect::<Vec<_>>().join(" ")
}

/// Una que aún no ha entrado en la lista: también es una descarga suya, aunque no arranque.
fn como_empieza(a: &crate::state::Alta) -> String {
    match (&a.fallo, &a.otra) {
        (None, _) => "starting: looking for who shares it".to_owned(),
        (Some(_), Some(otra)) if a.sigue => format!(
            "not downloading: nobody is sharing it now. The app keeps looking. Another copy has {} people",
            otra.hit.seeders.unwrap_or(1)
        ),
        (Some(_), _) if a.sigue => "not downloading: nobody is sharing it now. The app keeps looking by itself; another copy may be faster".to_owned(),
        // Lo dice la app, pero puede citar lo que ha contestado un servidor.
        (Some(por), _) => format!("not downloading, it failed: {}", citado(por)),
    }
}

fn donde_esta(f: &Fila) -> Option<String> {
    let carpeta = std::path::Path::new(f.ruta.as_deref()?).parent()?;
    Some(format!(
        "saved in \"{}\"",
        crate::formato::en_que_carpeta(carpeta).replace('"', "'")
    ))
}

/// Un vídeo o una canción se pueden ir viendo antes de acabar.
fn se_puede_ver(s: &State, f: &Fila) -> Option<String> {
    let opciones = descarga::opciones(s, f);
    let ver = descarga::ofrece(&opciones, descarga::Que::Ver)?;
    Some(
        if ver.no.is_none() && descarga::acceso(s, f) != descarga::Acceso::No {
            "can be watched now".to_owned()
        } else {
            "cannot be watched yet".to_owned()
        },
    )
}

pub(crate) fn como_va(s: &State, f: &Fila) -> String {
    match descarga::situacion(s, f) {
        Situacion::Terminada
            if matches!(s.verificaciones.get(&f.id), Some(Verificacion::Analizando)) =>
        {
            "downloaded, being checked for malware now".to_owned()
        }
        Situacion::Terminada => "downloaded".to_owned(),
        Situacion::Bajando => match f.restante.filter(|r| *r > 0) {
            Some(r) => format!(
                "downloading, {:.0} %, {} min left",
                f.progreso,
                r.div_ceil(60)
            ),
            None => format!("downloading, {:.0} %", f.progreso),
        },
        Situacion::EnPausa => format!("paused at {:.0} %", f.progreso),
        Situacion::EnCola(_) => "waiting its turn".to_owned(),
        _ if f.terminada() => "downloaded".to_owned(),
        _ => {
            let por = descarga::en_pocas_palabras(s, f);
            let por = por.first().copied().unwrap_or_default();
            format!("not downloading: {por}")
        }
    }
}

/// Lo hace con esas, si ella lo ha mandado. Lo que ha pasado lo cuenta la app.
pub(crate) fn hacer(s: &mut State, pregunta: usize, accion: &str, ids: &[String]) -> String {
    let acto = match accion {
        "parar" => Acto::Parar,
        "seguir" => Acto::Seguir,
        "borrar" => Acto::Borrar,
        "abrir" => Acto::Abrir,
        _ => return "accion is parar, seguir, borrar or abrir.".to_owned(),
    };
    let dicho = &s.mensajes[pregunta].texto;
    if !dice::manda(dicho, acto) {
        return "They have not asked for that. Do nothing with it.".to_owned();
    }
    if acto == Acto::Borrar && s.mensajes[pregunta].desde_movil {
        return "From the phone nothing can be deleted: tell them to do it on the Mac.".to_owned();
    }
    let elegidas: Vec<String> = ids
        .iter()
        .filter_map(|id| {
            let n = Asa::leer(id).filter(|a| a.de == De::Descarga)?.n as usize;
            s.unico.suyas.get(n.checked_sub(1)?).cloned()
        })
        .collect();
    if elegidas.is_empty() || !turno::hacer_con(s, acto, &elegidas) {
        return "There are no such downloads. Use the d numbers of the list: call mis_descargas."
            .to_owned();
    }
    "Done, and the app has told them. Write nothing.".to_owned()
}

/// ¿Está ya en Descargas algo que se llama así? Proponerlo otra vez no es proponer nada.
pub(crate) fn ya_la_tiene(s: &State, titulo: &str) -> bool {
    let suyo = nombre_llano(titulo);
    let lleva = |f: &Fila| {
        let dice = nombre_llano(&f.titulo());
        dice.windows(suyo.len().max(1)).any(|v| v == suyo)
    };
    !suyo.is_empty() && crate::candado::filas(s).iter().any(lleva)
}

//! Undine mientras llega su modelo. Son muchos gigas y tarda un rato: desde el primer minuto se le puede escribir, lo que la app entiende sola
//! se hace ya, y lo demás se apunta, se dice cuánto falta de verdad y se contesta al llegar, aunque entretanto se haya cerrado la app.

use undaload_sources::publicacion::nombre_llano;

use crate::formato;
use crate::modelo::Modelo;
use crate::runtime;
use crate::state::{Mensaje, Pantalla, Rol, State};

/// Lo que se guarda para después. Con más, lo primero ya no importa.
const CABEN: usize = 12;

/// Su modelo está de camino: aún no puede pensar, y va a poder.
pub(crate) fn viene(s: &State) -> bool {
    // También si iba con el de otro programa y se ha cerrado: baja el nuestro.
    let sin_quien_piense = !s.asistente.motor_elegido || crate::ya_hay::callado(s).is_some();
    s.va_directo
        && sin_quien_piense
        && s.preferencias.instalar_asistente
        && matches!(
            s.modelo,
            Modelo::Falta(_)
                | Modelo::FaltaLigera(_)
                | Modelo::Bajando(_)
                | Modelo::Comprobando
                | Modelo::Fallo(_)
        )
}

/// Cómo va, para ponerlo dentro de una frase. Solo lo que se sabe: sin velocidad no hay minutos.
pub(crate) fn como_va(s: &State) -> String {
    let frena = || s.entorno.componentes().and_then(|c| c.motivo_de_espera());
    match &s.modelo {
        Modelo::Comprobando => t!("ya está aquí y lo estoy probando").to_owned(),
        _ if s.sin_red => t!("espera a que haya Internet").to_owned(),
        Modelo::Bajando(d) => match d.restante() {
            Some(quedan) => tf!("le quedan unos {}", formato::duracion(quedan)),
            // Parada a mitad, si se sabe por qué se dice.
            None => frena().unwrap_or_else(|| {
                tf!(
                    "lleva {} de {}",
                    formato::tamano(d.hechos),
                    formato::tamano(d.total)
                )
            }),
        },
        Modelo::Fallo(_) => t!("se ha parado la descarga").to_owned(),
        Modelo::Falta(ocupa) | Modelo::FaltaLigera(ocupa)
            if s.disco.is_some_and(|(libre, _)| libre < *ocupa) =>
        {
            t!("no cabe en el disco y hay que hacerle sitio").to_owned()
        }
        _ => frena().unwrap_or_else(|| t!("acaba de empezar a descargarse").to_owned()),
    }
}

/// Un saludo o unas gracias a secas: contestarlos un rato después sería peor que no decir nada.
fn de_cortesia(s: &State, texto: &str) -> Option<String> {
    const HOLA: [&str; 13] = [
        "hola",
        "hola undine",
        "hola que tal",
        "buenas",
        "buenos dias",
        "buenas tardes",
        "buenas noches",
        "hi",
        "hello",
        "hey",
        "good morning",
        "你好",
        "您好",
    ];
    const GRACIAS: [&str; 6] = [
        "gracias",
        "muchas gracias",
        "vale gracias",
        "thanks",
        "thank you",
        "谢谢",
    ];
    let dicho = nombre_llano(texto).join(" ");
    if GRACIAS.contains(&dicho.as_str()) {
        return Some(t!("A ti.").to_owned());
    }
    let va = como_va(s);
    HOLA.contains(&dicho.as_str()).then(|| {
        tf!(
            "¡Hola! Soy Undine. Mi modelo está de camino ({va}). Hasta que llegue puedo buscar lo que me digas por su nombre, descargarlo y contarte cómo van tus descargas."
        )
    })
}

/// Atiende ese mensaje, que ya está en la conversación.
pub(crate) fn atender(s: &mut State, i: usize) {
    let Some(texto) = s.mensajes.get(i).map(|m| m.texto.clone()) else {
        return;
    };
    if let Some(dice) = de_cortesia(s, &texto) {
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dice));
        return;
    }
    if crate::hueco::sin_pensar(s, i) {
        return;
    }
    let primera = s.por_contestar.is_empty();
    s.por_contestar.push(texto);
    let sobran = s.por_contestar.len().saturating_sub(CABEN);
    s.por_contestar.drain(..sobran);
    guardar(s);
    let va = como_va(s);
    let dice = if primera {
        tf!(
            "Eso te lo contesto en cuanto llegue mi modelo ({va}). Mientras, dime un título y te lo busco, o pregúntame cómo van tus descargas."
        )
    } else {
        tf!("Apuntado. Te contesto a todo junto en cuanto llegue ({va}).")
    };
    s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dice));
}

/// En privado no se escribe en el disco lo que ha dicho.
fn guardar(s: &mut State) {
    if !s.preferencias.privada {
        let suyas = s.por_contestar.clone();
        runtime::preferir(s, |p| p.por_contestar = suyas);
    }
}

/// Se ha borrado la conversación: lo que esperaba respuesta, también.
pub(crate) fn olvidar(s: &mut State) {
    s.por_contestar.clear();
    if !s.preferencias.por_contestar.is_empty() {
        runtime::preferir(s, |p| p.por_contestar.clear());
    }
}

/// Cada poco: si ya puede pensar y había algo esperando, lo contesta. Dice si ha empezado.
pub(crate) fn mirar(s: &mut State) -> bool {
    if s.por_contestar.is_empty() && s.preferencias.por_contestar.is_empty() {
        return false;
    }
    let esta = if s.asistente.motor_elegido {
        crate::ya_hay::callado(s).is_none()
    } else {
        matches!(
            s.modelo,
            Modelo::Listo | Modelo::EnReposo | Modelo::Arrancando
        )
    };
    // La búsqueda es una sola: si contestara ahora, le cambiaría la lista que está mirando. Espera a que salga de ahí.
    let mira_su_lista = s.pantalla == Pantalla::Buscar && s.busqueda.is_some();
    if !esta || mira_su_lista || s.pensando || crate::directo::trabaja(s) {
        return false;
    }
    let mut suyas = std::mem::take(&mut s.por_contestar);
    // Se cerró la app entretanto.
    if suyas.is_empty() {
        suyas.clone_from(&s.preferencias.por_contestar);
    }
    olvidar(s);
    let Some(ultima) = suyas.last().cloned() else {
        return false;
    };
    let suyo = |m: &Mensaje| m.rol == Rol::Usuario && m.texto == ultima;
    let i = s.mensajes.iter().rposition(suyo).unwrap_or_else(|| {
        runtime::dice_la_persona(s, ultima.clone());
        s.mensajes.len() - 1
    });
    let lista: Vec<String> = suyas.iter().map(|t| format!("- {t}")).collect();
    let dice = format!(
        "Your model was still being downloaded when they wrote this, and it has just arrived. Nobody has answered it yet:\n{}\nAnswer all of it now, together and in few words. If the app or they have already done some of it, leave it.",
        lista.join("\n")
    );
    crate::directo::empezar_sabiendo(s, i, dice);
    true
}

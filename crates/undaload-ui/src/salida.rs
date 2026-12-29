//! Por aquí sale todo lo que escribe el modelo, conteste por el paso rápido o al acabar una tarea. Lo que cita tiene que constar en
//! las tarjetas, en las descargas, en la Biblioteca o en lo que ha escrito la persona.

use undaload_brain::acciones::{Accion, Faena, Peticion};
use undaload_brain::agente::encargarse::puede_proponerse;
use undaload_brain::assistant::Decision;
use undaload_brain::{descargar, salida};
use undaload_sources::SourceKind;

use crate::formato;
use crate::state::{Rol, State};

/// ¿Consta ese nombre? `leido` es lo que han contestado las herramientas de la tarea, si la hay.
fn consta(s: &State, cita: &str, leido: &[&str]) -> bool {
    let llana = formato::llano(cita);
    let llana = llana.trim_matches(|c: char| !c.is_alphanumeric());
    if llana.is_empty() || undaload_idioma::es_de_la_app(cita) {
        return true;
    }
    let palabras: Vec<&str> = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    // Un título se cita con el año, sin el número de temporada o traducido a medias: vale si están todas sus palabras.
    let lo_lleva = |t: &str| {
        let t = formato::llano(t);
        t.contains(llana) || {
            let suyas: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).collect();
            palabras.iter().all(|p| suyas.contains(p))
        }
    };
    let dicho = s.mensajes.iter().any(|m| {
        lo_lleva(&m.texto)
            || m.opciones.iter().any(|o| lo_lleva(o))
            || m.resultados
                .iter()
                .chain(m.entera.iter().flat_map(|o| &o.copias))
                .any(|r| lo_lleva(&r.hit.title))
            || m.entera
                .iter()
                .any(|o| lo_lleva(&o.orden.titulo) || o.orden.nombres.iter().any(|n| lo_lleva(n)))
    });
    dicho
        || leido.iter().any(|t| lo_lleva(t))
        || s.busqueda
            .iter()
            .any(|b| lo_lleva(&b.texto) || b.nombres.iter().any(|n| lo_lleva(n)))
        || s.resultados.iter().any(|r| lo_lleva(&r.hit.title))
        || s.filas()
            .iter()
            .any(|f| lo_lleva(&f.titulo()) || lo_lleva(&f.nombre))
        || s.biblioteca.fichas.iter().any(|f| lo_lleva(&f.l.titulo))
        || SourceKind::ALL.iter().any(|k| lo_lleva(k.label()))
}

/// Lo que se enseña de lo que ha escrito el modelo. Vacío si no queda nada que conste.
pub(crate) fn lo_que_vale(s: &State, texto: &str, leido: &[&str], ha_hecho: bool) -> String {
    salida::lo_que_vale(texto, |c| consta(s, c, leido), ha_hecho)
}

/// Lo que contesta el paso rápido, antes de hacerlo o de enseñarlo. Nada si en su lugar busca la app.
pub(crate) fn del_paso_rapido(s: &mut State, i: usize, decision: Decision) -> Option<Decision> {
    let dicho = s
        .mensajes
        .get(i)
        .map(|m| m.texto.clone())
        .unwrap_or_default();
    let nombres = descargar::como_se_llaman(&dicho);
    let ya_buscado = crate::seguidas::adelantada(s);
    let solo_pregunta = undaload_brain::turno::solo_pregunta(&dicho)
        || undaload_brain::piezas_de_frase::no_encarga_nada(&dicho);
    let otra_cosa = |q: &str| {
        let suyo = formato::llano(&dicho);
        let palabras = undaload_sources::rank::palabras_clave(q);
        !nombres.is_empty()
            && !palabras.is_empty()
            && !palabras.iter().any(|p| suyo.contains(p.as_str()))
    };
    match decision {
        // Lo que la app ya ha buscado con sus palabras no se busca otra vez.
        Decision::Search(p) if ya_buscado && p.then.is_empty() && !p.install => None,
        Decision::Reply(_) | Decision::Pregunta { .. } if ya_buscado => None,
        // Se pide en la página que tiene delante: ahí se busca, y no en las fuentes.
        Decision::Search(_) if descargar::es_de_la_pagina(&dicho) => Some(Decision::Tarea),
        // Busca algo que no ha nombrado: se busca lo suyo.
        Decision::Search(p) if otra_cosa(&p.query) && crate::seguidas::en_su_lugar(s, i) => None,
        Decision::Reply(_)
            if descargar::pide_algo_con_nombre(&dicho) && crate::seguidas::en_su_lugar(s, i) =>
        {
            None
        }
        Decision::Reply(texto) => {
            let vale = lo_que_vale(s, &texto, &[], false);
            let vale = salida::sin_nombres_de_dentro(&vale);
            // Prometía hacerlo: lo que consta lo dice la app. Si se lo inventaba, no se sabe de cuál hablaba.
            let promete = salida::dice_que_lo_ha_hecho(&texto);
            if vale.is_empty() && promete && crate::turno::lo_que_consta_de_eso(s, i) {
                return None;
            }
            Some(Decision::Reply(if vale.is_empty() {
                sin_nada_que_decir().to_owned()
            } else {
                vale
            }))
        }
        Decision::Pregunta { texto, opciones } => {
            let de_mas = crate::agente::pregunta_de_mas(&texto, &opciones)
                || lo_que_vale(s, &texto, &[], false).is_empty();
            if !de_mas {
                return Some(Decision::Pregunta { texto, opciones });
            }
            // Puede contestar a algo que se le pidió antes.
            let antes = s.mensajes[..i]
                .iter()
                .rfind(|m| m.rol == Rol::Usuario)
                .map(|m| m.texto.clone());
            let antes = antes.filter(|_| crate::con_un_si::es_si(&dicho));
            if crate::seguidas::buscar_lo_nombrado(s, i, &antes.unwrap_or(dicho)) {
                return None;
            }
            Some(Decision::Reply(
                t!("No me ha quedado claro qué quieres. Dímelo de otra forma.").to_owned(),
            ))
        }
        // Tirar e instalar no se proponen si no los pide un verbo suyo, se haya entendido la frase o no.
        Decision::Mac(Peticion::Plan(pasos), _)
            if !pasos.iter().all(|p| puede_proponerse(&p.que, &dicho)) =>
        {
            Some(Decision::Tarea)
        }
        Decision::Mac(Peticion::Resultado(_, que), _)
            if !que.iter().all(|q| puede_proponerse(q, &dicho)) =>
        {
            Some(Decision::Tarea)
        }
        Decision::Search(mut p)
            if (p.install || p.then.contains(&Faena::Instalar))
                && !puede_proponerse(&Faena::Instalar, &dicho) =>
        {
            p.install = false;
            p.then.retain(|q| *q != Faena::Instalar);
            Some(Decision::Search(p))
        }
        // A una pregunta no se le contesta proponiendo borrar ni cambiar nada: se mira con calma, que ahí tampoco se toca.
        Decision::Act(accion, _) if solo_pregunta && accion != Accion::ExplicarPuertos => {
            Some(Decision::Tarea)
        }
        Decision::Mac(Peticion::Plan(_) | Peticion::Resultado(..) | Peticion::Recordar(_), _)
            if solo_pregunta =>
        {
            Some(Decision::Tarea)
        }
        otra => Some(otra),
    }
}

/// Lo que se dice cuando no queda nada.
pub(crate) fn sin_nada_que_decir() -> &'static str {
    t!("Eso no me consta, y prefiero no inventármelo. Dime un título y lo busco.")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::state::Mensaje;

    #[test]
    fn consta_lo_que_se_ve_lo_que_se_tiene_y_lo_que_se_ha_escrito() {
        let mut s = State::default();
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "¿qué tal está Marea Baja?"));
        for si in ["Marea Baja", "marea baja", "Ajustes", "Internet Archive"] {
            assert!(consta(&s, si, &[]), "{si}");
        }
        assert!(!consta(&s, "La Rana Cuántica", &[]));
        assert!(
            consta(&s, "La Rana Cuántica", &["r1 · La Rana Cuántica · 2010"]),
            "lo ha leído en algún sitio"
        );
        assert_eq!(
            lo_que_vale(&s, "Te recomiendo «La Rana Cuántica».", &[], false),
            ""
        );
    }

    /// No hace falta haber entendido la frase: lo falso no sale, y lo que se nombra se busca.
    #[test]
    fn lo_que_no_se_reconoce_acaba_en_algo_util() {
        let con = |dicho: &str| {
            let mut s = State::default();
            s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            s
        };
        let inventa = || Decision::Reply("Te recomiendo «La Rana Cuántica».".to_owned());
        let mut s = con("me apetecería echarle un ojo a algo");
        assert_eq!(
            del_paso_rapido(&mut s, 0, inventa()),
            Some(Decision::Reply(sin_nada_que_decir().to_owned()))
        );
        for decision in [
            inventa(),
            Decision::Reply("Hecho: ya lo he descargado.".to_owned()),
            Decision::Pregunta {
                texto: "¿Te parece bien que siga?".to_owned(),
                opciones: Vec::new(),
            },
            Decision::Search(undaload_brain::assistant::con_ese_titulo("La Niebla")),
        ] {
            let mut s = con("Descárgame La Sombra del Molino");
            assert_eq!(del_paso_rapido(&mut s, 0, decision), None);
            assert_eq!(
                s.busqueda.as_ref().map(|b| b.texto.as_str()),
                Some("La Sombra del Molino")
            );
        }
    }

    #[test]
    fn a_una_pregunta_no_se_le_ofrece_cambiar_nada() {
        use undaload_brain::acciones::Paso;
        let plan = || {
            Decision::Mac(
                Peticion::Plan(vec![Paso {
                    descarga: 0,
                    que: Faena::Papelera,
                }]),
                "¿La tiro?".to_owned(),
            )
        };
        let mut s = State::default();
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "¿por qué carpeta anda eso?"));
        assert_eq!(del_paso_rapido(&mut s, 0, plan()), Some(Decision::Tarea));
        let mut s = State::default();
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "¿puedes tirar lo que sobra?"));
        assert_eq!(del_paso_rapido(&mut s, 0, plan()), Some(plan()));
        // La haya entendido o no: sin un verbo que lo pida, no se propone.
        for dicho in [
            "mira si hay algo de Estopa",
            "pásame lo de ayer",
            "看看有没有新的",
        ] {
            let mut s = State::default();
            s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            assert_ne!(del_paso_rapido(&mut s, 0, plan()), Some(plan()), "{dicho}");
        }
    }
}

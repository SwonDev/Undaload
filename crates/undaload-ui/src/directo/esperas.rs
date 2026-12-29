//! Lo que se deja pedido para después: los episodios que faltan, una película que aún no ha salido y algo para ver esta noche.

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;

use super::{Hace, manos};
use crate::state::State;
use crate::{faltan, noche, proximos, quiero};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    serie: String,
    titulo: String,
    ano: u16,
    id: String,
    hora: Option<u8>,
}

/// Lo que pide, si es de lo que se deja para después.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    Some(match l.nombre.as_str() {
        "traer_lo_que_falta" => lo_que_falta(s, p.serie.trim()),
        "esperar_pelicula" => pelicula(s, p.titulo.trim(), p.ano),
        "para_esta_noche" => esta_noche(s, &p.id, p.hora),
        _ => return None,
    })
}

fn lo_que_falta(s: &mut State, serie: &str) -> Hace {
    let Some(suya) = proximos::la_que_se_llama(s, serie) else {
        return Hace::no(
            "They do not follow a series with that name. Look at them with series, or follow it first with seguir_serie.",
        );
    };
    let Some(faltan) = suya.faltan.clone() else {
        return Hace::no("Nothing is missing from that series, as far as the app knows.");
    };
    if s.sin_red {
        return Hace::no("there is no connection.");
    }
    faltan::traer(s, &suya.nombre);
    let cuantos = faltan.episodios.len();
    Hace::empezado(format!(
        "{cuantos} episodes are being looked for: season {}, episodes {:?}. None is downloading yet; the app will tell them which ones it has found.",
        faltan.temporada, faltan.episodios
    ))
}

fn pelicula(s: &mut State, titulo: &str, ano: u16) -> Hace {
    if titulo.is_empty() || ano < 1888 {
        return Hace::falta("It needs titulo and ano: check the year with averiguar.");
    }
    if undaload_sources::rank::consulta_vetada(titulo, None) {
        return Hace::no("Undaload does not search for that.");
    }
    match quiero::esperar_esa(s, titulo, ano) {
        Ok(()) => {
            let puesta = s
                .preferencias
                .personas
                .iter()
                .any(|p| quiero::es_una(&p.id) && p.nombre == titulo);
            Hace::mirado(
                Some(puesta),
                "The film is being waited for: it is looked for every few hours, and it will download by itself when there is a good copy. Nothing is downloading now. It can be seen, and taken away, in Siguiendo.",
                "It has not been written down.",
            )
        }
        Err(por) => Hace::no(por),
    }
}

fn esta_noche(s: &mut State, id: &str, hora: Option<u8>) -> Hace {
    let Some(r) = manos::la_de(s, id) else {
        return Hace::falta("There is no such row: search for it first, and use its code.");
    };
    if !noche::se_ofrece(&r) {
        return Hace::no("that is only for something to watch or listen to.");
    }
    if let Some(hora) = hora.filter(|h| *h < 24) {
        noche::cambiar_hora(s, hora);
    }
    let habia = s.dialogo.is_some();
    noche::pedir(s, &r, noche::Senalada::Obra);
    if !habia && s.dialogo.is_some() {
        return Hace::ella(
            "With their connection it does not arrive in time, and they choose on screen which one.",
        );
    }
    if noche::a_la_vista(s).is_empty() {
        return Hace::no(
            "there is no copy of it that can be downloaded now. The app has told them.",
        );
    }
    Hace::empezado(format!(
        "It is set for tonight at {}:00. It is not ready yet: the app tells them when it can be watched.",
        s.preferencias.noche.hora
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pide(s: &mut State, nombre: &str, argumentos: &str) -> String {
        let l = Llamada {
            id: "c1".to_owned(),
            nombre: nombre.to_owned(),
            argumentos: argumentos.to_owned(),
        };
        match hacer(s, &l) {
            Some(Hace::Sabe(dice)) => dice,
            Some(Hace::Queda(recibo)) => recibo.para_el_modelo(),
            otra => panic!("{nombre}: {otra:?}"),
        }
    }

    #[test]
    fn una_pelicula_se_espera_una_vez_y_en_privado_no() {
        let mut s = State::default();
        let esa = r#"{"titulo":"Marea Alta","ano":2027}"#;
        assert!(pide(&mut s, "esperar_pelicula", esa).starts_with("DONE"));
        assert_eq!(s.preferencias.personas.len(), 1);
        assert!(s.preferencias.personas[0].bajar);
        assert!(pide(&mut s, "esperar_pelicula", esa).contains("already"));
        assert!(pide(&mut s, "esperar_pelicula", r#"{"titulo":"Marea Alta"}"#).contains("ano"));
        s.preferencias.privada = true;
        let otra = r#"{"titulo":"La Niebla","ano":2027}"#;
        assert!(pide(&mut s, "esperar_pelicula", otra).starts_with("NOT DONE"));
    }

    #[test]
    fn de_lo_que_no_hay_no_se_dice_que_esta_hecho() {
        let mut s = State::default();
        for (nombre, argumentos) in [
            ("traer_lo_que_falta", r#"{"serie":"Ninguna"}"#),
            ("para_esta_noche", r#"{"id":"kz"}"#),
        ] {
            let dice = pide(&mut s, nombre, argumentos);
            assert!(!dice.starts_with("DONE"), "{nombre}: {dice}");
        }
    }
}

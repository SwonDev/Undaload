//! Varias cosas de una vez, y el modelo que no contesta.

use super::*;

fn con(dicho: &str) -> State {
    let mut s = State::default();
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
    s
}

fn se_busca(s: &State) -> Vec<String> {
    let suya = s.busqueda.iter().map(|b| b.texto.clone());
    let quedan = s.seguidas.quedan.iter().map(|(p, _)| p.query.clone());
    suya.chain(quedan).collect()
}

#[test]
fn varias_con_su_verbo_van_una_detras_de_otra() {
    let mut s = con("Busca Dune y luego descárgame Nosferatu");
    assert!(atender(&mut s, 0));
    assert_eq!(se_busca(&s), ["Dune", "Nosferatu"]);
    assert!(!s.busqueda.as_ref().is_some_and(|b| b.se_descarga));
    // La segunda no empieza hasta que se decide la primera.
    assert!(!latir(&mut s));
    s.busqueda.as_mut().expect("la primera").dictamen = Some(Dictamen::NoEsta { casi: None });
    assert!(latir(&mut s));
    let b = s.busqueda.as_ref().expect("la segunda");
    assert!(
        b.texto == "Nosferatu" && b.se_descarga,
        "cada una con su verbo"
    );
    assert!(!quedan(&s));
}

#[test]
fn si_puede_ser_una_sola_se_mira_antes_y_no_se_parte_a_lo_loco() {
    let mut s = con("Busca Rick y Morty");
    assert!(atender(&mut s, 0));
    assert_eq!(
        s.busqueda.as_ref().map(|b| b.texto.as_str()),
        Some("Rick y Morty")
    );
    let van = s.mensajes.len();
    // Nadie conoce nada que se llame así: eran dos.
    s.busqueda.as_mut().expect("entera").esperada = true;
    assert!(latir(&mut s));
    assert_eq!(se_busca(&s), ["Rick", "Morty"]);
    assert_eq!(s.mensajes.len(), van, "lo de la primera va en su sitio");
}

/// Un rato sin nada: se busca ya lo que ha nombrado, y el modelo sigue con lo demás.
#[test]
fn si_el_modelo_tarda_se_busca_lo_nombrado_y_no_se_pierde_lo_demas() {
    let hace = |s: &mut State, d: Duration| {
        s.seguidas.desde = Instant::now().checked_sub(d).map(|d| (0, d))
    };
    let mut s = con("Busca Dune y dime cuál me falta");
    assert!(!atender(&mut s, 0), "eso lo entiende el modelo");
    otra_cosa(&mut s, 0);
    s.pensando = true;
    assert!(!latir(&mut s), "aún es pronto");
    hace(&mut s, SIN_NADA);
    assert!(latir(&mut s));
    assert_eq!(se_busca(&s), ["Dune"]);
    assert!(s.pensando && adelantada(&s), "sigue con lo demás");
    // Si al final no puede, se dice que lo demás está sin hacer.
    let mut s = con("Busca Dune y dime cuál me falta");
    assert!(en_su_lugar(&mut s, 0));
    assert!(
        s.mensajes[1].texto.contains("sin hacer"),
        "{}",
        s.mensajes[1].texto
    );
    // Lo que no nombra nada no se busca: se dice que tarda, y se quita al contestar.
    let mut s = con("hola, ¿qué puedes hacer?");
    otra_cosa(&mut s, 0);
    s.pensando = true;
    hace(&mut s, SIN_NADA);
    assert!(!latir(&mut s) && s.busqueda.is_none());
    hace(&mut s, TARDA);
    assert!(latir(&mut s) && s.mensajes.len() == 2);
    s.pensando = false;
    assert!(latir(&mut s) && s.mensajes.len() == 1);
    // Si le piden otra cosa antes de contestar, no se queda prometiendo que sigue.
    s.pensando = true;
    otra_cosa(&mut s, 0);
    hace(&mut s, TARDA);
    assert!(latir(&mut s) && s.mensajes[1].texto.contains("Sigo con ello"));
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "¿y qué tal Dune?"));
    otra_cosa(&mut s, 2);
    assert!(
        s.mensajes[1].texto.contains("lo dejé sin hacer"),
        "{}",
        s.mensajes[1].texto
    );
}

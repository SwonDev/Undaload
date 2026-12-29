//! Volver a mirar lo guardado de itch.io: qué se le cuenta al modelo cuando acaba, y qué cuando no se ha podido.

use std::path::Path;

use undaload_brain::agente::orden::Repaso;
use undaload_sources::compras::Para;

use super::*;
use crate::compras::Mal;
use crate::compras::guardar::Salud;
use crate::compras::pruebas::{archivo, con_archivos, con_dos, copia};

/// Con «El faro» guardado: la copia es de esa versión y está así.
fn guardado(version: u64, salud: Salud) -> State {
    let mut s = con_dos();
    con_archivos(&mut s);
    let a = archivo(10, "faro-mac.zip", &[Para::Mac], version);
    let mut c = copia(1, a, Path::new("/copias/faro-mac.zip"));
    c.salud = salud;
    s.compras.registro.copias.push(c);
    s
}

fn repasa(s: &State, que: Repaso) -> Result<String, String> {
    listas::repasadas(s, &mut asas::Asas::default(), "mira lo del faro", que)
}

#[test]
fn se_dice_de_cual_hay_version_nueva_y_que_no_se_ha_bajado() {
    let dicho = repasa(&guardado(6, Salud::Bien), Repaso::Versiones).expect("contesta");
    assert!(dicho.contains("\"versiones_nuevas\":1"), "{dicho}");
    assert!(dicho.contains("\"casa_con\":[\"faro\"]"), "{dicho}");
    assert!(dicho.contains("No se ha bajado nada"), "{dicho}");
    assert!(!dicho.contains("El faro"), "el nombre no sale: {dicho}");
    let dicho = repasa(&guardado(7, Salud::Bien), Repaso::Versiones).expect("contesta");
    assert!(dicho.contains("es lo último"), "{dicho}");
}

#[test]
fn si_itch_no_contesta_no_se_dice_que_esta_al_dia() {
    let mut s = guardado(7, Salud::Bien);
    let mal = Mal::Red("sin red".to_owned());
    s.compras.sin_saber.insert(1, mal);
    assert!(repasa(&s, Repaso::Versiones).is_err());
    let mut s = guardado(7, Salud::Bien);
    s.preferencias.cuentas.clear();
    assert!(repasa(&s, Repaso::Versiones).is_err(), "se cerró la sesión");
}

/// Pasaba: sin nadie por quien preguntar, salía «se ha preguntado ahora: lo que tiene guardado es lo último».
#[test]
fn de_lo_que_ya_no_sale_en_su_lista_no_se_dice_que_esta_al_dia() {
    let mut s = guardado(7, Salud::Bien);
    s.compras.registro.lista.retain(|c| c.juego != 1);
    let no = repasa(&s, Repaso::Versiones).expect_err("no se ha preguntado por nada");
    assert!(no.contains("No se ha podido saber"), "{no}");
    // Con otra por la que sí se ha preguntado, se dice de cuántas no se sabe.
    let mut otra = copia(
        2,
        archivo(20, "algo.zip", &[], 1),
        Path::new("/copias/algo.zip"),
    );
    s.compras.registro.copias.push(otra.clone());
    let dicho = repasa(&s, Repaso::Versiones).expect("de una se sabe");
    assert!(dicho.contains("De 1 no se sabe"), "{dicho}");
    assert!(!dicho.contains("es lo último"), "{dicho}");
    // Si se cortó antes de llegar a ella, tampoco.
    s.compras.preguntando.insert(2);
    assert!(repasa(&s, Repaso::Versiones).is_err());
    // Y una copia estropeada cuenta aunque no se sepa ya cómo se llama.
    s.compras.registro.copias[0].salud = Salud::Cambiada;
    let dicho = repasa(&s, Repaso::Copias).expect("contesta");
    assert!(!dicho.contains("siguen como llegaron"), "{dicho}");
    assert!(dicho.contains("De 1 que ya no salen"), "{dicho}");
    otra.salud = Salud::Falta;
    s.compras.registro.copias[1] = otra;
    let dicho = repasa(&s, Repaso::Copias).expect("contesta");
    assert!(
        dicho.contains("ya no está") && dicho.contains("De 1 que ya no salen"),
        "{dicho}"
    );
}

#[test]
fn de_las_copias_se_dice_que_les_pasa() {
    let dicho = repasa(&guardado(7, Salud::Bien), Repaso::Copias).expect("contesta");
    assert!(dicho.contains("siguen como llegaron"), "{dicho}");
    for (salud, dice) in [
        (Salud::Cambiada, "ha cambiado"),
        (Salud::Falta, "ya no está"),
        (Salud::SinDisco, "no está conectado"),
        (Salud::ConDudas, "no la da por buena"),
    ] {
        let dicho = repasa(&guardado(7, salud), Repaso::Copias).expect("contesta");
        assert!(dicho.contains(dice), "{salud:?}: {dicho}");
        assert!(dicho.contains("guardar_compras"), "{salud:?}: {dicho}");
    }
}

#[test]
fn sin_nada_guardado_o_con_la_busqueda_privada_se_dice_y_no_se_pregunta() {
    let orden = |con: &str| Orden::leer("compras", con).expect("se entiende");
    let versiones = orden(r#"{"repasa":"versiones_nuevas"}"#);
    assert_eq!(versiones, Orden::RepasarCompras(Repaso::Versiones));
    assert_eq!(
        orden(r#"{"repasa":"copias"}"#),
        Orden::RepasarCompras(Repaso::Copias)
    );
    let mut s = con_dos();
    assert!(hacer::repasar_compras(&mut s, Repaso::Copias).is_err());
    let mut s = guardado(6, Salud::Bien);
    s.preferencias.privada = true;
    assert!(hacer::repasar_compras(&mut s, Repaso::Versiones).is_err());
    assert!(s.compras.mirando.is_none());
}

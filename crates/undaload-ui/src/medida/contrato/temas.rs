//! Los temas, hablando: se hacen, se cambian, se quitan y se deshacen con las herramientas del camino directo.

use serde_json::{Value, json};
use undaload_brain::agente::cerebro::Dicho;

use super::*;
use crate::apariencia::Cual;
use crate::medida::modelo_malo::Dice;
use crate::temas::Identidad;
use crate::temas::suyo::escrito;

fn charla() -> Charla {
    let mut c = Charla::nueva(false, false);
    c.s.va_directo = true;
    c
}

/// Un tema de noche en el bosque, con el fondo claro que se le pida.
fn bosque(nombre: &str, clara: &str) -> Value {
    json!({
        "nombre": nombre,
        "oscura": {"pagina": "#0a120c", "tinta": "#e6efe2", "acento": "#9fd37a",
            "aguas": ["#c9a45a", "#6fae5c", "#2f8f7a", "#4b7fb0"]},
        "clara": {"pagina": clara, "tinta": "#17241a", "acento": "#35691f",
            "aguas": ["#9a6f1c", "#4a8a35", "#1f7a68", "#2f6796"]},
        "olas": 0.35,
    })
}

/// Lo pide así, contesta con eso y dice lo que ha leído de la herramienta.
fn hace(c: &mut Charla, nombre: &'static str, argumentos: Value) -> String {
    c.modelo
        .escrito([Dice::pide([(nombre, argumentos)]), Dice::texto("Hecho.")]);
    c.di("lo que sea");
    let suyos = crate::directo::hablado(&c.s).iter();
    let mut vueltas = suyos.filter_map(|d| match d {
        Dicho::Vuelta { texto, .. } => Some(texto.clone()),
        _ => None,
    });
    vueltas.next_back().expect("ha contestado")
}

fn puesto(c: &Charla) -> &str {
    c.s.apariencia.cual().nombre()
}

#[test]
fn lo_hace_se_ve_puesto_y_se_deshace() {
    let mut c = charla();
    let dice = hace(&mut c, "crear_tema", bosque("Musgo", "#e3ecd8"));
    assert!(
        dice.contains("suyo-musgo") && dice.contains("done this turn: They are wearing it now")
    );
    assert_eq!(puesto(&c), "Musgo");
    assert_eq!(c.s.apariencia.mandos().olas, 0.7);
    let lleva = c.s.aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(crate::errores::Lleva::VolverDelTema));
    // En otra pantalla, lo que contesta espera detrás: no tapa el botón.
    let detras = c.s.avisos_detras.iter().map(|a| a.texto.as_str());
    assert_eq!(detras.collect::<Vec<_>>(), ["Hecho."]);
    let dice = hace(&mut c, "con_tema", json!({"accion": "deshacer"}));
    assert!(dice.contains("Undone"), "{dice}");
    assert_eq!(c.s.apariencia.cual(), &Cual::default());
    assert!(c.s.mis_temas.todos.is_empty() && c.s.avisos_detras.is_empty());
    let lleva = c.s.aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(crate::errores::Lleva::Charla));
}

#[test]
fn un_claro_blanco_se_tine_y_uno_que_ya_tiene_no_se_repite() {
    let mut c = charla();
    hace(&mut c, "crear_tema", bosque("Musgo", "#ffffff"));
    let clara = escrito(c.s.mis_temas.todos[0].siete[0].pagina);
    assert_ne!(clara, "#ffffff");
    let dice = hace(&mut c, "crear_tema", bosque("Helecho", "#ffffff"));
    assert!(
        dice.starts_with("NOT DONE") && dice.contains("«Musgo»"),
        "{dice}"
    );
    assert_eq!(c.s.mis_temas.todos.len(), 1);
}

#[test]
fn cambia_solo_lo_que_se_le_dice_y_a_los_de_serie_no_los_toca() {
    let mut c = charla();
    hace(&mut c, "crear_tema", bosque("Musgo", "#e3ecd8"));
    let antes = c.s.mis_temas.todos[0].clone();
    hace(
        &mut c,
        "cambiar_tema",
        json!({"oscura": {"acento": "#e0a030"}, "olas": 1, "clara": null}),
    );
    let ahora = c.s.mis_temas.todos[0].clone();
    assert_eq!(escrito(ahora.siete[1].acento), "#e0a030");
    assert_eq!(ahora.siete[1].pagina, antes.siete[1].pagina);
    assert_eq!((ahora.siete[0], ahora.mandos.olas), (antes.siete[0], 2.0));
    assert_eq!(c.s.apariencia.cual(), &Cual::Suyo(ahora), "se ve ya");
    let dice = hace(
        &mut c,
        "cambiar_tema",
        json!({"id": "coral", "esquinas": 0}),
    );
    assert!(dice.contains("built-in"), "{dice}");
    assert_eq!((puesto(&c), c.s.mis_temas.todos.len()), ("Coral 2", 2));
    let suyo = c.s.apariencia.cual().paleta(true);
    let de_serie = Identidad::Coral.paleta(true);
    assert_eq!(suyo.ola.map(escrito), de_serie.ola.map(escrito));
}

#[test]
fn con_lo_que_no_vale_no_pasa_nada_y_sabe_por_que() {
    let mut c = charla();
    let mut roto = bosque("Musgo", "#e3ecd8");
    roto["oscura"]["tinta"] = "verde".into();
    for (nombre, pide, porque) in [
        ("crear_tema", roto, "«verde» is not a colour"),
        ("crear_tema", json!({"nombre": "Musgo"}), "not complete"),
        ("con_tema", json!({"accion": "deshacer"}), "nothing to undo"),
        (
            "con_tema",
            json!({"accion": "quitar", "id": "marea"}),
            "built-in",
        ),
        (
            "con_tema",
            json!({"accion": "poner", "id": "../otro"}),
            "no theme",
        ),
        ("con_tema", json!({"accion": "borrar"}), "unknown variant"),
        ("cambiar_tema", json!({}), "Nothing in it changes"),
    ] {
        let dice = hace(&mut c, nombre, pide);
        assert!(
            dice.starts_with("NOT DONE") && dice.contains(porque),
            "{dice}"
        );
        assert!(dice.contains("done this turn: nothing"), "{dice}");
    }
    assert_eq!(c.s.apariencia.cual(), &Cual::default());
    assert!(c.s.mis_temas.todos.is_empty());
}

#[test]
fn se_pone_otro_y_se_quita_uno_con_vuelta() {
    let mut c = charla();
    hace(&mut c, "crear_tema", bosque("Musgo", "#e3ecd8"));
    hace(
        &mut c,
        "con_tema",
        json!({"accion": "poner", "id": "aurora"}),
    );
    assert_eq!(c.s.preferencias.identidad, "aurora");
    hace(&mut c, "con_tema", json!({"accion": "deshacer"}));
    assert_eq!(puesto(&c), "Musgo");
    let dice = hace(&mut c, "ver_temas", json!({}));
    assert!(dice.contains("suyo-musgo «Musgo» (theirs)") && dice.contains("\"undaload\""));
    hace(
        &mut c,
        "con_tema",
        json!({"accion": "quitar", "id": "suyo-musgo"}),
    );
    assert_eq!(c.s.apariencia.cual(), &Cual::default());
    hace(&mut c, "con_tema", json!({"accion": "deshacer"}));
    assert_eq!(puesto(&c), "Musgo");
}

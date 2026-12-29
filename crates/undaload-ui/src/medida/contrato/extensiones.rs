//! Las extensiones, hablando: el modelo de la charla solo las pide, y sin el sí de la persona no se pone ninguna.

use serde_json::{Value, json};
use undaload_brain::agente::cerebro::Dicho;

use super::*;
use crate::medida::modelo_malo::Dice;

fn charla() -> Charla {
    let mut c = Charla::nueva(false, false);
    c.s.va_directo = true;
    c
}

/// Lo que le ha contestado la última herramienta.
fn le_dice(c: &Charla) -> String {
    let suyos = crate::directo::hablado(&c.s).iter();
    let mut vueltas = suyos.filter_map(|d| match d {
        Dicho::Vuelta { texto, .. } => Some(texto.clone()),
        _ => None,
    });
    vueltas.next_back().expect("ha contestado")
}

fn hace(c: &mut Charla, nombre: &'static str, argumentos: Value) -> String {
    c.modelo
        .escrito([Dice::pide([(nombre, argumentos)]), Dice::texto("Hecho.")]);
    c.di("lo que sea");
    le_dice(c)
}

#[test]
fn lo_que_no_se_puede_se_dice_y_no_sale_ningun_cuadro() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([("escribir_extension", json!({}))]),
        Dice::texto("no_se_puede: aquí no se ve Spotify."),
        Dice::texto("Con Spotify no puedo."),
    ]);
    c.di("ponme lo que suena en Spotify");
    assert!(le_dice(&c).contains("cannot be done with an extension: aquí no se ve Spotify"));
    assert!(c.s.dialogo.is_none() && c.s.mis_extensiones.todas.is_empty());
}

#[test]
fn si_no_va_a_la_tercera_se_dice_y_tampoco_sale_nada() {
    let mut c = charla();
    let mal = || Dice::texto("nombre: Mal\nclase: tarta\n---\nfunction haz(e) {}");
    c.modelo.escrito([
        Dice::pide([("escribir_extension", json!({}))]),
        mal(),
        mal(),
        mal(),
        Dice::texto("No me sale."),
    ]);
    c.di("una tarta con lo que bajo");
    assert!(le_dice(&c).contains("Three tries"), "{}", le_dice(&c));
    assert!(c.s.dialogo.is_none() && c.s.mis_extensiones.todas.is_empty());
}

#[test]
fn con_una_que_no_esta_o_sin_nada_que_deshacer_no_pasa_nada() {
    let mut c = charla();
    assert!(hace(&mut c, "ver_extensiones", json!({})).starts_with("They have no extensions"));
    for (pide, porque) in [
        (
            json!({"accion": "quitar", "id": "nada"}),
            "There is no extension nada",
        ),
        (json!({"accion": "deshacer"}), "nothing to undo"),
        (json!({}), "There is no extension"),
    ] {
        let dice = hace(&mut c, "con_extension", pide);
        assert!(
            dice.starts_with("NOT DONE") && dice.contains(porque),
            "{dice}"
        );
    }
    let dice = hace(&mut c, "escribir_extension", json!({"id": "nada"}));
    assert!(dice.contains("There is no extension nada"));
}

/// Llega escrita cuando ya se ha dicho que pare: no sale ningún cuadro.
#[test]
fn si_se_para_mientras_se_escribe_no_sale_despues() {
    let mut c = charla();
    let tarde = crate::mis_extensiones::Noticia::Escrita {
        llamada: "c1".to_owned(),
        pedido: "lo que comparto".to_owned(),
        cambia: None,
        hecha: Box::new(Ok((
            undaload_extensiones::Extension::leer(
                "nombre: x\nclase: panel\n---\nfunction haz(e) { return {}; }",
            )
            .expect("vale"),
            Vec::new(),
        ))),
    };
    crate::mis_extensiones::recibir(&mut c.s, tarde);
    assert!(c.s.dialogo.is_none() && c.s.mis_extensiones.todas.is_empty());
}

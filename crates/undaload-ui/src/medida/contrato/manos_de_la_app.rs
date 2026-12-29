//! Las herramientas de la app, en manos del modelo que conversa: se hace lo que pide, se ve qué se hace, lo que no tiene vuelta atrás se
//! pregunta, y la charla no se corta.

use serde_json::{Value, json};
use undaload_brain::agente::cerebro::Dicho;

use super::*;
use crate::medida::modelo_malo::Dice;

fn charla() -> Charla {
    let mut c = Charla::nueva(false, false).con_una("Zeta.mkv");
    c.s.va_directo = true;
    c
}

fn pide(nombre: &'static str, argumentos: Value) -> Dice {
    Dice::pide([(nombre, argumentos)])
}

fn le_ha_llegado(c: &Charla) -> String {
    let suyos = crate::directo::hablado(&c.s).iter();
    let suyos = suyos.filter_map(|d| match d {
        Dicho::Vuelta { texto, .. } => Some(texto.as_str()),
        _ => None,
    });
    suyos.collect::<Vec<_>>().join("\n")
}

#[test]
fn abre_un_grupo_lo_usa_y_contesta_en_la_misma_charla() {
    let mut c = charla();
    c.s.disco = Some((200_000_000_000, 1_000_000_000_000));
    c.modelo.escrito([
        pide("abrir_grupo", json!({"grupo": "mac"})),
        pide("espacio", json!({})),
        Dice::texto("Te quedan unos 200 GB."),
        Dice::texto("De nada."),
    ]);
    let t = c.di("¿cuánto sitio me queda?");
    assert!(
        c.leido(t.desde).contains("Te quedan unos 200 GB."),
        "{}",
        c.leido(t.desde)
    );
    let leido = le_ha_llegado(&c);
    assert!(leido.contains("200"), "{leido}");
    assert!(
        crate::agente::ocupada(&c.s).is_none(),
        "nada queda en marcha"
    );
    let pasos = dichos(&c.s, t.desde).filter_map(|m| crate::agente::de_mensaje(&c.s, m));
    assert_eq!(
        pasos.map(|x| x.pasos.len()).sum::<usize>(),
        1,
        "se ve qué ha mirado"
    );
    let t = c.di("gracias");
    assert!(
        c.leido(t.desde).contains("De nada."),
        "{}",
        c.leido(t.desde)
    );
}

/// Lo que cambia y se puede devolver se hace; vaciar la Papelera, no, sin un sí.
#[test]
fn lo_que_no_tiene_vuelta_se_pregunta_y_con_un_no_no_se_hace() {
    let mut c = charla();
    c.modelo.escrito([
        pide("menu", json!({"orden": "tema-oscuro"})),
        pide("instalar_algo", json!({})),
        pide("hacer", json!({"id": "d1", "pasos": ["abrir"]})),
        Dice::texto("No la abro."),
    ]);
    let t = c.di("abre Zeta con su programa");
    assert!(
        !t.preguntas.is_empty(),
        "abrir se pregunta: {}",
        le_ha_llegado(&c)
    );
    assert!(le_ha_llegado(&c).contains("not any tool called instalar_algo"));
    let id = c.s.agente.trabajos.last().map(|t| t.id).expect("hay uno");
    crate::agente::responder(&mut c.s, id, undaload_brain::agente::Respuesta::No);
    for _ in 0..200 {
        c.vuelta();
    }
    assert!(
        le_ha_llegado(&c).contains("They have said no"),
        "{}",
        le_ha_llegado(&c)
    );
    assert!(c.leido(0).contains("No la abro."), "{}", c.leido(0));
}

/// Con un permiso delante se le puede seguir hablando.
#[test]
fn con_algo_a_medias_se_sigue_hablando() {
    let mut c = charla();
    c.modelo.escrito([
        pide("hacer", json!({"id": "d1", "pasos": ["abrir"]})),
        Dice::texto("Es de 1984."),
    ]);
    c.di("abre Zeta con su programa");
    let t = c.di("¿de qué año es Zeta?");
    assert!(
        c.leido(t.desde).contains("Es de 1984."),
        "{}",
        c.leido(t.desde)
    );
}

/// Parar lo para todo, también lo que se estuviera haciendo.
#[test]
fn parar_quita_el_permiso_que_hubiera_delante() {
    let mut c = charla();
    c.modelo
        .escrito([pide("hacer", json!({"id": "d1", "pasos": ["abrir"]}))]);
    c.di("abre Zeta con su programa");
    assert!(crate::agente::espera_permiso(&c.s));
    crate::directo::parar(&mut c.s);
    assert!(!crate::agente::espera_permiso(&c.s) && crate::agente::en_marcha(&c.s).is_none());
}

fn pide_abrir_zeta() -> Dice {
    pide("hacer", json!({"id": "d1", "pasos": ["abrir"]}))
}

fn suelta(c: &Charla) -> bool {
    !c.s.pensando
        && !crate::directo::trabaja(&c.s)
        && !crate::agente::espera_permiso(&c.s)
        && crate::agente::en_marcha(&c.s).is_none()
}

/// Desde el botón de la tarea, desde el de pensar o con Escape: para la charla entera, al momento, y lo siguiente que se pida se hace.
#[test]
fn parar_suelta_la_charla_desde_donde_se_pulse() {
    for desde in ["la tarea", "pensar", "Escape"] {
        let mut c = charla();
        c.modelo.escrito([pide_abrir_zeta()]);
        c.di("abre Zeta con su programa");
        assert!(!suelta(&c), "{desde}: espera el permiso");
        let empieza = Instant::now();
        match desde {
            "la tarea" => {
                let id = crate::agente::en_marcha(&c.s).expect("espera");
                crate::agente::parar(&mut c.s, id);
            }
            "pensar" => {
                crate::hueco::parar(&mut c.s);
            }
            _ => {
                crate::agente::parar_lo_que_hace(&mut c.s);
            }
        }
        assert!(suelta(&c), "{desde}");
        assert!(empieza.elapsed().as_millis() < 1_000, "{desde}");
        // Detrás de la parada se quedaba esperando todo lo que se pidiera después.
        c.modelo.escrito([
            pide("menu", json!({"orden": "tema-oscuro"})),
            Dice::texto("Ya está oscuro."),
        ]);
        let t = c.di("pon el tema oscuro");
        assert!(c.leido(t.desde).contains("Ya está oscuro."), "{desde}");
        assert!(suelta(&c), "{desde}");
    }
}

/// Con un permiso delante pide otra cosa: se hace ya, sin esperar detrás, y el permiso sigue ahí para cuando lo conteste.
#[test]
fn un_permiso_sin_contestar_no_deja_esperando_lo_siguiente() {
    let mut c = charla();
    c.modelo.escrito([
        pide_abrir_zeta(),
        pide("menu", json!({"orden": "tema-oscuro"})),
        Dice::texto("Ya está oscuro."),
    ]);
    c.di("abre Zeta con su programa");
    assert!(crate::agente::espera_permiso(&c.s));
    let t = c.di("déjalo, pon el tema oscuro");
    assert!(
        c.leido(t.desde).contains("Ya está oscuro."),
        "{}",
        c.leido(t.desde)
    );
    assert!(crate::agente::espera_permiso(&c.s) && !crate::directo::trabaja(&c.s));
}

/// Cerrar el cuadro sin elegir, o que no pueda salir, también es una respuesta: se le cuenta al modelo y la charla no se queda esperando.
/// Uno que ha abierto ella por su cuenta no le importa a nadie.
#[test]
fn un_cuadro_sin_elegir_no_deja_nada_esperando() {
    use crate::directo::Cuadro;
    for (como, sabe) in [
        (Cuadro::SinElegir, "chose nothing"),
        (Cuadro::NoSale, "could not be opened"),
    ] {
        let mut c = charla();
        c.modelo.escrito([
            Dice::texto("Elige la carpeta."),
            Dice::texto("Dime dónde está."),
        ]);
        c.di("mete mi carpeta de música en la Biblioteca");
        crate::directo::ha_abierto_un_cuadro(&mut c.s);
        crate::directo::del_cuadro(&mut c.s, como);
        assert!(crate::directo::trabaja(&c.s), "{como:?}");
        let empieza = Instant::now();
        while crate::directo::trabaja(&c.s) && empieza.elapsed() < AL_MOMENTO * 5 {
            c.vuelta();
        }
        assert!(suelta(&c), "{como:?}");
        assert!(c.leido(0).contains("Dime dónde está."), "{como:?}");
        let le_llega = crate::directo::hablado(&c.s).iter().any(
            |d| matches!(d, undaload_brain::agente::cerebro::Dicho::App(t) if t.contains(sabe)),
        );
        assert!(le_llega, "{como:?}");
        // El mismo aviso otra vez, sin haberlo abierto ella.
        crate::directo::del_cuadro(&mut c.s, como);
        assert!(!crate::directo::trabaja(&c.s), "{como:?}");
    }
}

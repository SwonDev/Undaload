//! Undine espera a algo y la persona hace otra cosa: nunca se queda «Pensando» sin remedio, y lo siguiente que se le pida se atiende.

use serde_json::json;

use super::*;
use crate::directo::{self, Cuadro};
use crate::medida::modelo_malo::Dice;

/// A qué espera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum A {
    UnPermiso,
    UnCuadro,
    UnaDescarga,
    UnaWeb,
    ElModelo,
}

/// Qué hace la persona entretanto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hace {
    EscribeOtraCosa,
    DiceQueSi,
    DiceQueNo,
    Para,
    EmpiezaOtraCharla,
}

fn esperando(a: A) -> Charla {
    let mut c = Charla::nueva(false, false).con_una("Zeta.mkv");
    c.s.va_directo = true;
    match a {
        A::UnPermiso => {
            let abre = json!({"id": "d1", "pasos": ["abrir"]});
            c.modelo.escrito([Dice::pide([("hacer", abre)])]);
            c.di("abre Zeta con su programa");
            assert!(crate::agente::espera_permiso(&c.s));
        }
        A::UnCuadro => {
            c.modelo.escrito([Dice::texto("Elige la carpeta.")]);
            c.di("mete mi carpeta de música en la Biblioteca");
            directo::ha_abierto_un_cuadro(&mut c.s);
        }
        A::UnaDescarga => {
            let marea = json!({"titulo": "Marea Baja", "tipo": "pelicula"});
            let baja = json!({"ids": ["r1"], "para_que": "verla ahora"});
            c.modelo.escrito([
                Dice::pide([("buscar", marea)]),
                Dice::pide([("bajar", baja)]),
                Dice::texto("Te digo cuando esté."),
            ]);
            c.di("bájame Marea Baja, que la quiero ver ahora");
        }
        A::UnaWeb | A::ElModelo => {
            c.modelo.escrito([Dice::texto("Hola.")]);
            c.di("hola");
            let que = (a == A::UnaWeb).then_some("leer_pagina_web");
            directo::finge_que_espera(&mut c.s, que);
        }
    }
    c
}

fn hace(c: &mut Charla, que: Hace) {
    match que {
        Hace::EscribeOtraCosa => c.escribe("¿qué tal estás?"),
        Hace::DiceQueSi => c.escribe("vale"),
        Hace::DiceQueNo => c.escribe("no"),
        Hace::Para => {
            crate::agente::parar_lo_que_hace(&mut c.s);
        }
        Hace::EmpiezaOtraCharla => crate::conversaciones::empezar_otra(&mut c.s),
    }
}

fn suelta(s: &State) -> bool {
    !s.pensando && !directo::trabaja(s)
}

fn hasta_que_se_suelte(c: &mut Charla) -> bool {
    let empieza = Instant::now();
    while !suelta(&c.s) && empieza.elapsed() < AL_MOMENTO * 8 {
        c.vuelta();
    }
    suelta(&c.s)
}

/// Las veinticinco. Con una de ellas se quedaba en «Pensando» para siempre, y ni «Parar» ni el botón del permiso la sacaban.
#[test]
fn nada_de_lo_que_haga_mientras_espera_la_deja_colgada() {
    let esperas = [
        A::UnPermiso,
        A::UnCuadro,
        A::UnaDescarga,
        A::UnaWeb,
        A::ElModelo,
    ];
    let cosas = [
        Hace::EscribeOtraCosa,
        Hace::DiceQueSi,
        Hace::DiceQueNo,
        Hace::Para,
        Hace::EmpiezaOtraCharla,
    ];
    let mut mal = Vec::new();
    for a in esperas {
        for que in cosas {
            let mut c = esperando(a);
            c.modelo
                .escrito([Dice::texto("Dime."), Dice::texto("Aquí sigo.")]);
            hace(&mut c, que);
            let al_momento = que != Hace::Para || suelta(&c.s);
            if !al_momento || !hasta_que_se_suelte(&mut c) {
                mal.push(format!("{a:?} · {que:?}: no se suelta"));
                continue;
            }
            let hay_permiso = crate::agente::espera_permiso(&c.s);
            let toca = a == A::UnPermiso && que == Hace::EscribeOtraCosa;
            if hay_permiso != toca {
                mal.push(format!("{a:?} · {que:?}: permiso delante, {hay_permiso}"));
            }
            // Y después se le puede seguir hablando.
            c.modelo.escrito([Dice::texto("Son las cinco.")]);
            let desde = c.s.mensajes.len();
            c.escribe("¿qué hora es?");
            if !hasta_que_se_suelte(&mut c) || !c.leido(desde).contains("Son las cinco.") {
                mal.push(format!(
                    "{a:?} · {que:?}: ya no contesta. {}",
                    c.leido(desde)
                ));
            }
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Escribe otra cosa, se le contesta, y luego acepta: se hace, y lo sabe quien lo pidió.
#[test]
fn el_permiso_sigue_ahi_y_aceptarlo_despues_sirve() {
    for acepta in [true, false] {
        let mut c = esperando(A::UnPermiso);
        c.modelo.escrito([Dice::texto("Bien, gracias.")]);
        let desde = c.s.mensajes.len();
        c.escribe("¿qué tal estás?");
        assert!(hasta_que_se_suelte(&mut c));
        assert!(c.leido(desde).contains("Bien, gracias."));
        let id = c.s.agente.trabajos.iter().find(|t| t.permiso.is_some());
        let id = id.map(|t| t.id).expect("sigue delante");
        c.modelo.escrito([Dice::texto("Enterada.")]);
        let respuesta = if acepta {
            undaload_brain::agente::Respuesta::Si(undaload_brain::agente::permiso::Alcance::EstaVez)
        } else {
            undaload_brain::agente::Respuesta::No
        };
        crate::agente::responder(&mut c.s, id, respuesta);
        let empieza = Instant::now();
        while !c.leido(desde).contains("Enterada.") && empieza.elapsed() < AL_MOMENTO * 8 {
            c.vuelta();
        }
        assert!(c.leido(desde).contains("Enterada."), "{}", c.leido(desde));
        assert!(suelta(&c.s) && !crate::agente::espera_permiso(&c.s));
    }
}

/// «¿Qué cabe en mi disco?»: pedía lo que queda libre y mirar las carpetas, y lo que ya se sabía esperaba detrás del permiso.
#[test]
fn lo_que_ya_se_sabe_no_espera_al_permiso() {
    let mut c = Charla::nueva(false, false).con_una("Zeta.mkv");
    c.s.va_directo = true;
    c.modelo.escrito([
        Dice::pide([
            ("descargas", json!({})),
            ("hacer", json!({"id": "d1", "pasos": ["abrir"]})),
        ]),
        Dice::texto("Tienes una descarga."),
    ]);
    let desde = c.s.mensajes.len();
    c.escribe("enséñame las descargas y abre Zeta");
    assert!(hasta_que_se_suelte(&mut c));
    let leido = c.leido(desde);
    assert!(leido.contains("Tienes una descarga."), "{leido}");
    assert!(
        crate::agente::espera_permiso(&c.s),
        "el permiso sigue delante"
    );
}

/// Tres copias repetidas: quitó dos, la tercera pedía permiso, y lo contó dos veces en el mismo mensaje, la segunda como si hubiera acabado.
#[test]
fn con_un_permiso_pendiente_lo_cuenta_una_vez() {
    let uno = "He quitado dos copias. Para la foto de Lisboa, contesta en la pantalla.";
    let mut c = Charla::nueva(false, false).con_una("Zeta.mkv");
    c.s.va_directo = true;
    c.modelo.escrito([
        Dice::pide([
            ("descargas", json!({})),
            ("hacer", json!({"id": "d1", "pasos": ["abrir"]})),
        ]),
        Dice::pide([("siente", json!({"que": "ilusión", "fuerza": "normal"}))]).diciendo(uno),
        Dice::texto("Ya está: la foto espera tu respuesta."),
    ]);
    let desde = c.s.mensajes.len();
    c.escribe("enséñame las descargas y abre Zeta");
    assert!(hasta_que_se_suelte(&mut c));
    let leido = c.leido(desde);
    assert!(crate::agente::espera_permiso(&c.s), "{leido}");
    assert_eq!(leido.matches(uno).count(), 1, "{leido}");
    assert!(!leido.contains("Ya está"), "{leido}");
}

/// «Vale» después de haber hablado de otra cosa puede ser para lo otro: no acepta el permiso, que sigue delante, y lo lee el modelo.
#[test]
fn un_vale_tras_hablar_de_otra_cosa_no_acepta_el_permiso() {
    for escribe in ["vale", "sí", "no"] {
        let mut c = esperando(A::UnPermiso);
        c.modelo.escrito([Dice::texto("¿Te busco una de risa?")]);
        c.escribe("¿qué tal estás?");
        assert!(hasta_que_se_suelte(&mut c));
        c.modelo.escrito([Dice::texto("Entendido.")]);
        let desde = c.s.mensajes.len();
        c.escribe(escribe);
        assert!(hasta_que_se_suelte(&mut c), "{escribe}");
        assert!(crate::agente::espera_permiso(&c.s), "{escribe}");
        assert!(c.leido(desde).contains("Entendido."), "{escribe}");
    }
}

/// Dos cuadros seguidos sin elegir en ninguno: cada uno se cuenta una vez.
#[test]
fn cada_cuadro_se_cuenta_una_vez() {
    let mut c = esperando(A::UnCuadro);
    c.modelo
        .escrito([Dice::texto("Vale."), Dice::texto("De más.")]);
    directo::del_cuadro(&mut c.s, Cuadro::SinElegir);
    directo::del_cuadro(&mut c.s, Cuadro::SinElegir);
    assert!(hasta_que_se_suelte(&mut c));
    assert!(!c.leido(0).contains("De más."), "{}", c.leido(0));
}

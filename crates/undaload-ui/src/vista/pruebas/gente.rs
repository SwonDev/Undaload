//! Cuánta gente lo comparte: lo que se dice mientras se busca a alguien, y el número de la lista.

use undaload_engines::busca::Cuenta;
use undaload_engines::manager::Recuento;

use super::*;
use crate::recuento::Cuenta as DeDonde;
use crate::runtime::{self, Evento};
use crate::state::{Busca, Resultado};

/// En la fila, qué pasa y cuándo se vuelve a mirar, sin jerga; a cuántos se ha preguntado, al señalarla.
#[test]
fn en_descargas_se_cuenta_que_pasa_con_la_que_no_aparece() {
    for (ancho, dichos) in [
        (
            1120.0,
            [
                "Buscando quién lo comparte",
                "Todavía nadie lo comparte",
                "Sigue mirando sola · otra vez en 3 min",
                "Hay 5 personas, pero aún no contestan",
                "Buscar otra",
                "Descargar otra",
            ],
        ),
        (
            390.0,
            [
                "Buscando quién lo comparte",
                "Todavía nadie lo comparte",
                "Otra vez en 3 min",
                "Hay 5, pero no contestan",
                "Buscar otra",
                "Descargar otra",
            ],
        ),
    ] {
        let rt = escena("descargas-buscando-gente", ancho);
        let todo = textos(&rt);
        for dicho in dichos {
            assert!(
                todo.iter().any(|t| t == dicho),
                "{ancho}: «{dicho}» en {todo:?}"
            );
        }
        assert!(!se_lee(&rt, "rastreador"), "{ancho}: {todo:?}");
        assert!(!se_lee(&rt, "sigue buscando"), "{ancho}: se dice dos veces");
    }
    let s = escena("descargas-buscando-gente", 1120.0).state;
    let detalle = |clave: &str| crate::altas::con_detalle(&s.altas[clave]).expect("se busca");
    assert_eq!(
        detalle("b").replace('\u{a0}', " "),
        "Contestan 15 de 17 rastreadores, y no conocen a nadie · lleva 4 min"
    );
    assert!(detalle("d").starts_with("Hay 5 personas, y ninguna contesta · lleva 2"));
}

/// El nombre, qué pasa y cuándo se vuelve a mirar: un renglón cada uno, también en estrecho.
#[test]
fn en_estrecho_la_que_no_aparece_no_pasa_de_tres_renglones() {
    let rt = escena("descargas-buscando-gente", 390.0);
    for clave in ["a", "b", "c", "d"] {
        let fila = format!("alta-{clave}/");
        let dichos: Vec<(String, f32)> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains(&fila))
            .filter_map(|e| Some((e.text?, e.rect[3])))
            .filter(|(t, _)| !t.is_empty())
            .collect();
        assert!(!dichos.is_empty(), "{clave}");
        for (texto, alto) in dichos {
            assert!(alto < 26.0, "{clave}: «{texto}» mide {alto}");
        }
    }
}

/// La persona decide: al pulsar entra la otra en su lugar, y hasta entonces no cambia nada.
#[test]
fn la_otra_copia_solo_entra_si_se_pide() {
    let mut rt = escena("descargas-buscando-gente", 1120.0);
    let otra = rt.state.altas["c"].otra.clone().expect("hay otra");
    assert!(!rt.state.altas.contains_key(&otra.clave()));
    rt.click("bajar-otra-copia");
    assert!(!rt.state.altas.contains_key("c"), "esta se deja");
    assert!(rt.state.altas.contains_key(&otra.clave()));
}

/// Al minuto se dice una vez y se guarda para la próxima; con la app reabierta ya no se avisa.
#[test]
fn que_no_hay_nadie_se_dice_una_vez_y_se_sigue() {
    for (lleva, avisa) in [(60, true), (3 * 3600, false)] {
        let mut s = State::default();
        let cuenta = Cuenta {
            rastreadores: 4,
            contestan: 4,
            lleva,
            ..Cuenta::default()
        };
        let alta = Alta {
            titulo: "Sintel (2010)".into(),
            busca: Busca(std::sync::Arc::new(
                undaload_engines::busca::Busqueda::de_muestra(cuenta),
            )),
            ..Alta::default()
        };
        s.altas.insert("x".into(), alta);
        assert_eq!(s.activas(), 1);
        runtime::aplicar(&mut s, Evento::SinNadie("x".into()));
        assert_eq!(s.aviso.is_some(), avisa, "{lleva}");
        if let Some(aviso) = &s.aviso {
            assert!(aviso.texto.contains("nadie lo comparte"));
            assert_eq!(aviso.detalle, "Sintel (2010)");
        }
        let suya = &s.altas["x"];
        assert!(suya.sigue && suya.fallo.is_some());
        assert_eq!(s.activas(), 0, "no tiene despierto al Mac");
        // Y si aparece alguien, entra como cualquiera.
        let resultado = Ok("aa".to_owned());
        runtime::aplicar(
            &mut s,
            Evento::Alta {
                clave: "x".into(),
                resultado,
            },
        );
        assert!(s.altas.is_empty() && s.bajados.contains_key("x"));
    }
}

/// El «18» de la web no puede salir junto a un «nadie lo comparte».
#[test]
fn las_dos_pantallas_dicen_lo_mismo() {
    let mut rt = escena("resultados", 1120.0);
    let r = rt.state.resultados[0].clone();
    assert!(r.hit.seeders.is_some_and(|n| n > 0));
    let cuenta = Cuenta {
        rastreadores: 9,
        contestan: 8,
        lleva: 60,
        ..Cuenta::default()
    };
    let alta = Alta {
        busca: Busca(std::sync::Arc::new(
            undaload_engines::busca::Busqueda::de_muestra(cuenta),
        )),
        ..Alta::default()
    };
    rt.state.altas.insert(r.clave(), alta);
    runtime::aplicar(&mut rt.state, Evento::SinNadie(r.clave()));
    asentar(&mut rt);
    let ahora = rt.state.resultados.iter().find(|o| o.clave() == r.clave());
    let ahora = ahora.expect("sigue en la lista");
    assert_eq!(ahora.hit.seeders, Some(0));
    let decia = r.hit.seeders;
    assert!(matches!(ahora.gente, DeDonde::Comprobada { decia: d, .. } if d == decia));
}

/// Con la lista ya a la vista cambian las cifras y ninguna fila de sitio.
#[test]
fn al_comprobar_no_se_mueve_lo_que_se_esta_mirando() {
    let mut rt = escena("resultados", 1120.0);
    assert!(rt.state.sujetar_lista(), "el puntero pasa por ella");
    let orden = |rt: &Runtime<State>| -> Vec<String> {
        rt.state.resultados.iter().map(Resultado::clave).collect()
    };
    let antes = orden(&rt);
    let ultimo = rt.state.resultados.last().expect("hay").clone();
    let huella = ultimo.hit.infohash.as_ref().expect("huella").to_hex();
    let ahora = Recuento {
        semillas: 90_000,
        otros: 1,
        cuando: 1_798_372_800,
    };
    crate::recuento::poner(
        &mut rt.state,
        &Default::default(),
        &[(huella, ahora)].into(),
    );
    asentar(&mut rt);
    assert_eq!(orden(&rt), antes);
    let suyo = rt
        .state
        .resultados
        .iter()
        .find(|r| r.clave() == ultimo.clave());
    assert_eq!(suyo.and_then(|r| r.hit.seeders), Some(90_000));
}

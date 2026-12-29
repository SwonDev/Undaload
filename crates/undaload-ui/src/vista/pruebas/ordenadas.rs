//! La lista de Descargas, ordenada y en columnas.

use super::*;
use crate::lista::Orden;

/// Las filas que se ven, de arriba abajo.
fn filas(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let mut hay: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let id = e.key.as_deref()?.strip_prefix("descarga-")?.to_owned();
            Some((id, e.rect))
        })
        .collect();
    hay.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    hay
}

#[test]
fn una_cabecera_ordena_y_otra_vez_le_da_la_vuelta() {
    let mut rt = escena("descargas-columnas", 1120.0);
    let orden = |rt: &Runtime<State>| {
        let g = rt.state.preferencias.lista_descargas;
        (g.orden, g.al_reves)
    };
    assert_eq!(orden(&rt), (Orden::Estado, false));
    assert!(se_lee(&rt, "Terminadas"), "por estado van en sus grupos");
    let cuantas = filas(&rt).len();
    rt.click("columna-de-descargas-Tamano");
    asentar(&mut rt);
    assert_eq!(orden(&rt), (Orden::Tamano, false));
    let de_mas = filas(&rt);
    assert_eq!(de_mas.len(), cuantas);
    rt.click("columna-de-descargas-Tamano");
    asentar(&mut rt);
    assert_eq!(orden(&rt), (Orden::Tamano, true));
    assert_ne!(filas(&rt)[0].0, de_mas[0].0);
    rt.click("columna-de-descargas-Estado");
    asentar(&mut rt);
    assert_eq!(orden(&rt), (Orden::Estado, false));
}

/// Todas miden lo mismo, con ficha y sin ella: abrirla no puede mover la que se ha pulsado.
#[test]
fn en_columnas_cada_una_es_un_renglon() {
    let sola = filas(&escena("descargas-columnas", 1120.0));
    let con_ficha = filas(&escena("descargas-columnas-ficha", 1120.0));
    let alto = sola[0].1[3];
    assert!(alto < 60.0, "{alto}");
    for (id, [_, _, _, h]) in sola.iter().chain(&con_ficha) {
        assert!((h - alto).abs() < 1.0, "{id}: {h} y {alto}");
    }
}

/// En estrecho no caben: se ve la lista de siempre, y no se ofrecen.
#[test]
fn en_estrecho_no_hay_columnas() {
    let rt = escena("descargas-columnas", 390.0);
    assert!(con_clave(&rt, "cabeceras-descargas").is_none());
    assert!(!rt.state.lista.caben_columnas.get());
    let rt = escena("descargas-columnas", 1120.0);
    assert!(con_clave(&rt, "cabeceras-descargas").is_some());
    assert!(rt.state.lista.caben_columnas.get());
}

/// Con pocas y como siempre no hay nada que elegir: ni un botón más. Si van de otra manera, se dice.
#[test]
fn el_boton_de_ordenar_sale_cuando_hace_falta() {
    for ancho in [1120.0, 390.0] {
        let hay = |rt: &Runtime<State>| con_clave(rt, "orden-descargas").map(|e| e.rect);
        let rt = escena("descargas", ancho);
        assert!(hay(&rt).is_none(), "{ancho}");
        let mut rt = escena("descargas-por-tamano", ancho);
        let [x, _, w, _] = hay(&rt).expect("dice cómo está ordenada");
        assert!(x + w <= ancho, "cabe a {ancho}");
        rt.click("orden-descargas");
        asentar(&mut rt);
        assert!(se_lee(&rt, "Al revés") && se_lee(&rt, "Velocidad"));
        assert_eq!(se_lee(&rt, "En columnas"), ancho > 1000.0);
    }
}

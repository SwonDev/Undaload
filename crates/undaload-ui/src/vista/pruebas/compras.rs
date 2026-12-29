//! Lo comprado en itch.io, a lo ancho y en estrecho.

use super::*;
use crate::apariencia::Letra;
use crate::compras::{Cuadro, Salud};

fn caja_de(rt: &Runtime<State>, clave: &str) -> [f32; 4] {
    let suyo = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(clave) && a_la_vista(e));
    suyo.unwrap_or_else(|| panic!("no se ve «{clave}»")).rect
}

/// En estrecho la fila de filtros se quedaba sin alto y no salía.
#[test]
fn los_filtros_se_ven_a_todos_los_anchos() {
    for ancho in [1120.0, 780.0, 390.0] {
        let rt = escena("compras", ancho);
        let [_, _, _, alto] = caja_de(&rt, "compras-todo");
        assert!(alto >= 20.0, "a {ancho}: {alto}");
    }
}

/// Lo que dice cada casilla cabe en el cuadro: si no llega, pasa a otra línea.
#[test]
fn las_casillas_del_cuadro_no_se_salen() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("compras-guardar", ancho);
        let [x, _, mide, _] = caja_de(&rt, "guardar-total");
        for clave in ["guardar-extras", "guardar-solas"] {
            let [x1, _, suyo, _] = caja_de(&rt, clave);
            assert!(x1 + suyo <= x + mide + 1.0, "{clave} a {ancho}");
        }
    }
}

/// De una carpeta larga importa el final, que es donde va a quedar lo guardado, y era lo que se perdía.
#[test]
fn de_la_carpeta_donde_se_guarda_se_ve_el_final() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("compras-guardar-sin-disco", ancho);
        let Some(Dialogo::Compras(Cuadro::Guardar { carpeta, .. })) = &mut rt.state.dialogo else {
            panic!("no está su cuadro");
        };
        *carpeta =
            Some(format!("/Volumes/{}/Undaload/itch.io", "Copias de casa/".repeat(12)).into());
        asentar(&mut rt);
        let donde = rt.element_details("guardar-donde").expect("la carpeta");
        // Lo que se dibuja, y no el texto entero.
        let donde = donde.displayed_text().expect("su texto");
        assert!(
            donde.starts_with("/Volumes/") && donde.contains('…'),
            "a {ancho}: {donde}"
        );
        assert!(donde.ends_with("/itch.io"), "a {ancho}: {donde}");
    }
}

/// Con la letra grande y en estrecho, «12» se leía «1.» y «Comprobar copias» se salía de la ventana.
#[test]
fn con_la_letra_grande_la_cuenta_va_entera_y_nada_se_sale() {
    let con_letra = |ancho: f32| {
        let mut rt = escena("compras", ancho);
        rt.state.apariencia.letra = Letra::MuyGrande;
        asentar(&mut rt);
        rt
    };
    let entera = caja_de(&con_letra(1120.0), "cuantas-compras")[2];
    let mut rt = con_letra(390.0);
    let [x, y, mide, alto] = caja_de(&rt, "cuantas-compras");
    assert!((mide - entera).abs() < 1.0, "{mide} de {entera}");
    let [mas, _, ancho, _] = caja_de(&rt, "compras-mas");
    assert!(x + mide <= mas && mas + ancho <= 390.0);
    let [x, suyo, mide, _] = caja_de(&rt, "guardar-compras");
    assert!(suyo >= y + alto, "va debajo del título");
    assert!(mide > 300.0 && x + mide <= 390.0, "a lo ancho: {mide}");
    assert!(!se_lee(&rt, "Comprobar copias"));
    rt.click("compras-mas");
    rt.frame(0.03);
    let menu = format!("{:?}", rt.popup_menu().expect("su menú"));
    for dicho in ["Buscar versiones nuevas", "Comprobar copias"] {
        assert!(menu.contains(dicho), "{menu}");
    }
}

/// Lo guardado se abre desde el botón de la ficha, también si hay otra versión, y nada se ofrece dos veces.
#[test]
fn lo_guardado_se_juega_y_la_nueva_se_ofrece_una_vez() {
    for ancho in [1120.0, 390.0] {
        for nombre in ["compras-ficha", "compras-ficha-nueva"] {
            let rt = escena(nombre, ancho);
            caja_de(&rt, "compra-principal");
            assert!(se_lee(&rt, "Jugar"), "{nombre} a {ancho}");
            assert!(!se_lee(&rt, "Guardar la versión nueva"));
        }
    }
    // Sin nada que se pueda usar, la nueva es lo principal y no se repite en su fila.
    let hay = |rt: &Runtime<State>, clave: &str| {
        let todos = rt.elements();
        todos.iter().any(|e| e.key.as_deref() == Some(clave))
    };
    let mut rt = escena("compras-ficha-nueva", 1120.0);
    assert!(hay(&rt, "compra-guardar-40"));
    rt.state.compras.registro.copias[1].salud = Salud::Falta;
    asentar(&mut rt);
    assert!(se_lee(&rt, "Guardar la versión nueva"));
    assert!(!hay(&rt, "compra-guardar-40"));
}

/// Lo que se dice encima de una portada no se sale de ella, en ningún idioma.
#[test]
fn la_chapa_cabe_en_su_portada() {
    for idioma in undaload_idioma::Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            for salud in [
                Salud::NoMide,
                Salud::ConDudas,
                Salud::Cambiada,
                Salud::Falta,
                Salud::SinDisco,
            ] {
                let mut rt = escena("compras", 390.0);
                rt.state.compras.registro.copias[0].salud = salud;
                asentar(&mut rt);
                let [x, _, ancho, _] = caja_de(&rt, "compra-1");
                let [suya, _, mide, _] = caja_de(&rt, "compra-chapa");
                assert!(suya >= x && suya + mide <= x + ancho - 8.0, "{salud:?}");
            }
        });
    }
}

/// La ficha empieza a la altura de la cabecera, como en la Biblioteca, y a lo de su lado no le falta sitio.
#[test]
fn la_ficha_empieza_arriba_y_la_lista_cabe_a_su_lado() {
    let rt = escena("compras-ficha", 1120.0);
    let [x, y, ..] = caja_de(&rt, "columna-detalle");
    assert!((y - caja_de(&rt, "cabecera-compras")[1]).abs() < 1.0);
    // «Comprobar copias» se lee sin abrir ningún menú, también con la ficha.
    for clave in ["cuantas-compras", "compras-comprobar", "guardar-compras"] {
        let [suya, _, mide, _] = caja_de(&rt, clave);
        assert!(suya + mide <= x, "{clave} se mete en la ficha");
    }
}

/// Mientras llega la lista se ven sus tarjetas vacías, donde irán las de verdad.
#[test]
fn al_llegar_la_lista_no_salta_nada() {
    for ancho in [1120.0, 390.0] {
        let hueco = caja_de(&escena("compras-cargando", ancho), "hueco-0-0");
        let mut rt = escena("compras", ancho);
        // La primera vez no hay copias, ni lo que se hace con ellas.
        rt.state.compras.registro.copias.clear();
        asentar(&mut rt);
        let llega = caja_de(&rt, "compra-1");
        for (a, b) in hueco.iter().zip(llega) {
            assert!((a - b).abs() < 1.0, "a {ancho}: {hueco:?} y {llega:?}");
        }
    }
}

/// Hasta cuándo se regala estaba en la tercera tarjeta, debajo de lo que no consta.
#[test]
fn hasta_cuando_se_regala_un_juego_se_lee_junto_a_su_boton() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("juego-regalo", ancho);
        let [_, boton, _, alto] = caja_de(&rt, "abrir-web");
        let [_, hasta, _, _] = caja_de(&rt, "hasta-cuando");
        // Acaba unas horas después: según cuándo se pase la prueba, es hoy o mañana.
        assert!(se_lee(&rt, "Hasta hoy a las ") || se_lee(&rt, "Hasta mañana a las "));
        assert!((0.0..24.0).contains(&(hasta - boton - alto)), "a {ancho}");
    }
}

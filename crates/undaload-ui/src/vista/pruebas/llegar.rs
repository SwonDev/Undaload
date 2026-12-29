//! Llegar a todo desde el Mac, en la pantalla: la paleta, los atajos a medida y qué se abre con doble clic.

use std::cell::{Cell, RefCell};

use rune::{AppSpec, Cx, El, Mods, el};

use super::*;
use crate::state::Dialogo;
use crate::vista::Lienzo;
use crate::vista::ajustes::tests as de_ajustes;

thread_local! {
    static FALTAN: RefCell<(Vec<String>, Vec<&'static str>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    static MIRADO: Cell<bool> = const { Cell::new(false) };
}

/// «Cámbialo en Ajustes, en «X»»: X tiene que estar en Ajustes con ese nombre.
#[test]
fn donde_se_dice_que_esta_en_ajustes_esta() {
    fn mirar(s: &State, cx: &mut Cx<State>) -> El {
        let l = Lienzo::suelto(s, cx, crate::apariencia::LO_JUSTO);
        FALTAN.with(|f| f.borrow_mut().0 = de_ajustes::los_que_mandan_a_nada(s, &l));
        MIRADO.set(true);
        el()
    }
    let mut rt = App::new(AppSpec::new(
        "ajustes",
        (900.0, 700.0),
        State::default,
        mirar,
    ))
    .headless_runtime((900.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(MIRADO.get());
    FALTAN.with(|f| {
        let perdidos = &f.borrow().0;
        assert!(perdidos.is_empty(), "no están en Ajustes: {perdidos:#?}");
    });
}

/// Un ajuste nuevo que no esté en la tabla no se encontraría desde la paleta.
#[test]
fn a_todos_los_ajustes_se_llega_por_su_nombre() {
    fn mirar(s: &State, cx: &mut Cx<State>) -> El {
        let l = Lienzo::suelto(s, cx, crate::apariencia::LO_JUSTO);
        FALTAN.with(|f| {
            *f.borrow_mut() = (
                de_ajustes::se_llega_a_todos(s, &l),
                de_ajustes::los_que_ya_no_estan(s, &l),
            );
        });
        el()
    }
    let mut rt = App::new(AppSpec::new(
        "ajustes",
        (900.0, 700.0),
        State::default,
        mirar,
    ))
    .headless_runtime((900.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    FALTAN.with(|f| {
        let (faltan, sobran) = &*f.borrow();
        assert!(
            faltan.is_empty(),
            "no están en `POR_SU_NOMBRE`: {faltan:#?}"
        );
        assert!(
            sobran.is_empty(),
            "ya no hay ajustes que se llamen así: {sobran:#?}"
        );
    });
}

fn comando(letra: char, shift: bool) -> KeyEvent {
    KeyEvent {
        key: Key::Command(letra),
        mods: Mods {
            cmd: true,
            shift,
            ..Mods::default()
        },
    }
}

/// Se pulsa un atajo en la ayuda, se escribe otro, y es ese el que se lee.
#[test]
fn en_la_ayuda_se_pulsa_uno_y_se_escribe_otro() {
    for ancho in [1120.0, 390.0] {
        let mut rt = App::new(crate::app_spec_aislada())
            .on_key_capture(crate::llegar::atajos::tecla)
            .headless_runtime((ancho, ALTO), Env::new(true, 1.0));
        rt.state.abrir(Dialogo::Ayuda);
        asentar(&mut rt);
        traer_a_la_vista(&mut rt, "atajo-anadir");
        rt.click("atajo-anadir");
        asentar(&mut rt);
        assert!(se_lee(&rt, "Pulsa las teclas"), "a {ancho}");
        rt.key(comando('3', false));
        asentar(&mut rt);
        assert!(se_lee(&rt, "⌘3 ya es «Descargas»"), "a {ancho}");
        // Lo escrito empieza donde su título, y el resalte sobresale.
        let x_de = |dicho: &str| {
            let todos = rt.elements();
            let e = todos.iter().find(|e| e.text.as_deref() == Some(dicho));
            e.expect("sale").rect[0]
        };
        let desvio = x_de("Añadir una descarga") - x_de("Pulsa un atajo y escribe otro.");
        assert!(desvio.abs() < 0.5, "a {ancho}: {desvio}");
        // Lo escrito no toca el borde del resalte.
        let caja = donde(&rt, "atajo-anadir");
        for dicho in ["Añadir una descarga", "Pulsa las teclas"] {
            let todos = rt.elements();
            let e = todos.iter().find(|e| {
                e.text.as_deref() == Some(dicho)
                    && e.rect[1] >= caja[1] - 1.0
                    && e.rect[1] < caja[1] + caja[3]
            });
            let [x, _, w, _] = e.expect("está en su fila").rect;
            assert!(
                x >= caja[0] + 6.0 && x + w <= caja[0] + caja[2] - 6.0,
                "«{dicho}» a {ancho} se pega al borde"
            );
        }
        rt.key(comando('y', true));
        asentar(&mut rt);
        // Cada tecla va en su cajita; juntas las dice la fila, que es lo que lee VoiceOver.
        assert!(
            hay_control(&rt, "Añadir una descarga: ⇧⌘Y"),
            "a {ancho}: {:?}",
            textos(&rt)
        );
        assert!(
            ["⇧", "⌘", "Y"]
                .iter()
                .all(|t| textos(&rt).iter().any(|x| x == t)),
            "a {ancho}"
        );
        assert_eq!(rt.state.preferencias.atajos["anadir"], "shift+cmd+y");
        assert!(matches!(rt.state.dialogo, Some(Dialogo::Ayuda)));
        rt.click("de-serie-anadir");
        assert!(rt.state.preferencias.atajos.is_empty());
    }
}

/// Mientras se espera la tecla, con el tabulador se llega a «Ponerlo aquí», e Intro es suyo y no del atajo.
#[test]
fn lo_que_choca_se_arregla_sin_raton() {
    let mut rt = App::new(crate::app_spec_aislada())
        .on_key_capture(crate::llegar::atajos::tecla)
        .headless_runtime((1120.0, ALTO), Env::new(true, 1.0));
    rt.state.abrir(Dialogo::Ayuda);
    asentar(&mut rt);
    traer_a_la_vista(&mut rt, "atajo-anadir");
    rt.click("atajo-anadir");
    asentar(&mut rt);
    rt.key(comando('3', false));
    asentar(&mut rt);
    rt.key(KeyEvent::from(Key::Tab));
    asentar(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("quitarselo"));
    assert!(se_lee(&rt, "Pulsa las teclas"));
    rt.key(KeyEvent::from(Key::Enter));
    asentar(&mut rt);
    let puestos = &rt.state.preferencias.atajos;
    assert_eq!(puestos["anadir"], "cmd+3");
    assert_eq!(puestos.values().filter(|a| a.is_empty()).count(), 1);
}

/// «Desde cualquier app» se abre esperando la tecla, sin tener que ir a su sitio.
#[test]
fn el_cuadro_de_la_tecla_del_sistema_se_abre_escuchando() {
    let mut rt = App::new(crate::app_spec_aislada())
        .on_key_capture(crate::llegar::atajos::tecla)
        .headless_runtime((1120.0, ALTO), Env::new(true, 1.0));
    crate::llegar::desde_fuera::elegir(&mut rt.state);
    asentar(&mut rt);
    rt.key(comando('n', false));
    asentar(&mut rt);
    assert!(rt.state.llegar.atajos.no.is_some(), "⌘N ya es de otra cosa");
    assert!(matches!(rt.state.dialogo, Some(Dialogo::Llegar(_))));
}

/// La ayuda acaba en filas que no se pulsan: se baja hasta ellas con el teclado.
#[test]
fn la_ayuda_se_desplaza_con_el_teclado() {
    let mut rt =
        App::new(crate::app_spec_aislada()).headless_runtime((1120.0, ALTO), Env::new(true, 1.0));
    rt.state.abrir(Dialogo::Ayuda);
    asentar(&mut rt);
    for _ in 0..3 {
        if rt.presented_focus_key() != Some("ayuda") {
            rt.key(KeyEvent::from(Key::Tab));
            asentar(&mut rt);
        }
    }
    assert_eq!(rt.presented_focus_key(), Some("ayuda"));
    let alto = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("cambiar-atajos"));
        suyo.map(|e| e.rect[1])
    };
    let antes = alto(&rt).expect("está");
    rt.key(KeyEvent::from(Key::PageDown));
    asentar(&mut rt);
    assert!(alto(&rt).is_none_or(|ahora| ahora < antes - 50.0));
}

/// Lo tuyo va arriba, lo del resto del Mac detrás de su rótulo, y todo cabe en estrecho.
#[test]
fn la_paleta_dice_de_donde_es_cada_cosa() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("paleta-encuentra", ancho);
        for dicho in [
            "Metropolis (1927)",
            "Metrónomo",
            "En el resto del Mac",
            "Buscar «metr»",
        ] {
            assert!(se_lee(&rt, dicho), "«{dicho}» a {ancho}");
        }
    }
    assert!(se_lee(
        &escena("paleta-espacio", 1120.0),
        "Espacio lo enseña"
    ));
}

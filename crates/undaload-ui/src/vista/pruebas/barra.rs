//! El panel de la barra de menús, montado como ventana, y el cuadro de ⌘Q.

use rune::{A11yAuditOptions, KeyEvent};

use super::*;
use crate::bandeja::Quitar;
use crate::bandeja::panel::{Cual, MEDIDA, SENAL, medida, tecla};

const ESCENAS_DEL_PANEL: [&str; 5] = [
    "barra-vacia",
    "barra",
    "barra-treinta",
    "barra-quitar",
    "barra-aviso",
];

fn panel_en(nombre: &str, oscuro: bool, [ancho, alto]: [f32; 2]) -> Runtime<State> {
    let mut spec = crate::app_spec_aislada();
    spec.view = crate::vista::bandeja::panel_de_la_barra;
    let mut rt = App::new(spec)
        .window_key("barra")
        .on_key_capture(tecla)
        .headless_runtime((ancho, alto), Env::new(oscuro, 1.0));
    let (_, preparar) = ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("la escena existe");
    preparar(&mut rt.state);
    asentar(&mut rt);
    rt
}

fn panel(nombre: &str) -> Runtime<State> {
    panel_en(nombre, true, [MEDIDA[0], 700.0])
}

fn pulsar(rt: &mut Runtime<State>, clave: &str) {
    rt.click(clave);
    asentar(rt);
}

#[test]
fn todo_cabe_y_tiene_nombre() {
    let mut fallos = Vec::new();
    for oscuro in [true, false] {
        for nombre in ESCENAS_DEL_PANEL {
            let rt = panel_en(nombre, oscuro, [MEDIDA[0], 700.0]);
            for e in rt
                .elements()
                .iter()
                .filter(|e| es_control(e) && a_la_vista(e))
            {
                if e.rect[0] < -1.0 || e.rect[0] + e.rect[2] > MEDIDA[0] + 1.0 {
                    fallos.push(format!("{nombre}: {} se sale", e.path));
                }
            }
            let opciones = A11yAuditOptions::new().min_target_size(16.0);
            fallos.extend(
                rt.a11y_audit_with(&opciones)
                    .iter()
                    .map(|i| format!("{nombre} oscuro={oscuro}: {i:?}")),
            );
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// Con cualquier letra y densidad, nada se sale de lo ancho ni se pisa en el pie.
#[test]
fn cabe_tambien_con_el_texto_al_maximo() {
    use crate::apariencia::{Densidad, Letra};
    let mut fallos = Vec::new();
    for letra in Letra::TODAS {
        for densidad in Densidad::TODAS {
            for nombre in ESCENAS_DEL_PANEL {
                let [ancho, _] = {
                    let mut s = State::default();
                    s.apariencia.letra = letra;
                    medida(&s, Cual::Gestor)
                };
                let mut rt = panel_en(nombre, true, [ancho, 900.0]);
                rt.state.apariencia.letra = letra;
                rt.state.apariencia.densidad = densidad;
                asentar(&mut rt);
                let todos = rt.elements();
                for e in todos.iter().filter(|e| es_control(e) && a_la_vista(e)) {
                    if e.rect[0] < -1.0 || e.rect[0] + e.rect[2] > ancho + 1.0 {
                        fallos.push(format!(
                            "{nombre} {letra:?} {densidad:?}: {} se sale",
                            e.path
                        ));
                    }
                }
                let lados = |clave: &str| {
                    let e = todos.iter().find(|e| e.key.as_deref() == Some(clave));
                    let [x, _, w, _] = e.expect("el pie está").rect;
                    [x, x + w]
                };
                let pie = ["abrir-undaload", "ajustes-barra", "salir-del-todo-barra"].map(lados);
                if pie[0][1] > pie[1][0] || pie[1][1] > pie[2][0] {
                    fallos.push(format!("{nombre} {letra:?} {densidad:?}: el pie se pisa"));
                }
            }
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// Con treinta, la lista se desplaza y lo de abajo sigue a la vista.
#[test]
fn con_treinta_no_crece_mas_que_con_unas_pocas() {
    let pie = |nombre: &str| {
        let rt = panel(nombre);
        let e = rt.elements();
        let e = e
            .iter()
            .find(|e| e.key.as_deref() == Some("salir-del-todo-barra"))
            .expect("el pie está");
        e.rect[1] + e.rect[3]
    };
    assert!(pie("barra-treinta") < 620.0);
    assert!(pie("barra-vacia") < 300.0);
}

#[test]
fn quitar_se_pregunta_alli_mismo() {
    let mut rt = panel("barra");
    pulsar(&mut rt, "quitar-barra-boton-a2");
    assert_eq!(
        rt.state.bandeja.por_quitar,
        Some(Quitar::Una("a2".to_owned()))
    );
    assert!(rt.state.dialogo.is_none(), "la ventana no se entera");
    pulsar(&mut rt, "no-quitar");
    assert_eq!(rt.state.bandeja.por_quitar, None);

    pulsar(&mut rt, "quitar-barra-boton-a2");
    pulsar(&mut rt, "si-quitar");
    assert_eq!(rt.state.bandeja.por_quitar, None);

    pulsar(&mut rt, "quitar-todas-barra");
    assert_eq!(rt.state.bandeja.por_quitar, Some(Quitar::Todas));
}

/// Lo que pasa con lo descargado al quitarla, y por qué no empieza una, se leían a medias; y de una en pausa, «10…».
#[test]
fn en_el_panel_nada_de_lo_que_se_lee_se_corta_salvo_los_nombres() {
    for nombre in ESCENAS_DEL_PANEL {
        let rt = panel(nombre);
        let nombres: Vec<String> = rt
            .state
            .filas()
            .into_iter()
            .map(|f| f.titulo())
            .chain(rt.state.altas.values().map(crate::state::Alta::nombre))
            .collect();
        let cortados: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| a_la_vista(e) && e.text_cut)
            .filter_map(|e| e.text)
            .filter(|t| !nombres.iter().any(|n| t.contains(n.as_str())))
            .collect();
        assert!(cortados.is_empty(), "{nombre}: {cortados:?}");
    }
}

/// Un magnet que nadie comparte se quedaría ahí para siempre, y no dejaría salir al acabar.
#[test]
fn lo_que_aun_se_esta_anadiendo_tambien_se_puede_dejar() {
    let mut rt = panel("barra");
    let clave = rt.state.altas.keys().next().expect("una").clone();
    pulsar(&mut rt, &format!("cancelar-barra-{clave}"));
    assert!(!rt.state.altas.contains_key(&clave));

    let mut rt = panel("barra");
    pulsar(&mut rt, "quitar-todas-barra");
    pulsar(&mut rt, "si-quitar");
    assert!(rt.state.altas.is_empty());
}

#[test]
fn escape_deja_la_pregunta_y_despues_cierra() {
    let mut rt = panel("barra-quitar");
    let escape = || KeyEvent::from(Key::Escape);
    rt.key(escape());
    asentar(&mut rt);
    assert!(rt.state.bandeja.por_quitar.is_none() && rt.state.bandeja.panel.is_some());
    rt.key(escape());
    asentar(&mut rt);
    assert!(rt.state.bandeja.panel.is_none());
}

#[test]
fn con_el_tabulador_se_llega_a_todo() {
    let mut rt = panel("barra");
    let mut vistos = std::collections::HashSet::new();
    for _ in 0..40 {
        rt.key(KeyEvent::from(Key::Tab));
        asentar(&mut rt);
        vistos.extend(rt.presented_focus_key().map(str::to_owned));
    }
    for clave in [
        "tranquilo-barra",
        "marcha-barra-a1",
        "quitar-barra-boton-a1",
        "pausar-todas-barra",
        "pausa-musica",
        // El campo del enlace.
        "input",
        "abrir-undaload",
        "ajustes-barra",
        "salir-del-todo-barra",
    ] {
        assert!(
            vistos.contains(clave),
            "no se llega a «{clave}»: {vistos:?}"
        );
    }
}

#[test]
fn lo_que_se_pega_se_baja_sin_abrir_nada_y_lo_que_no_vale_se_dice() {
    const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
    let mut s = State::default();
    let mut tx = rune::Tx::default();
    crate::bandeja::panel::anadir(&mut s, "nada que bajar", &mut tx);
    assert!(s.aviso.as_ref().is_some_and(|a| a.tono.malo()));
    assert!(s.altas.is_empty());

    s.bandeja.enlace = rune::TextEdit::new(MAGNET);
    crate::bandeja::panel::anadir_escrito(&mut s, &mut tx);
    assert_eq!(
        s.altas.len(),
        1,
        "ya se ha decidido: no se vuelve a preguntar"
    );
    assert!(s.dialogo.is_none() && s.bandeja.enlace.text.is_empty());

    // Con algo a medio escribir en la ventana, se suma allí y no lo pisa.
    let mut s = State {
        dialogo: Some(Dialogo::Anadir {
            texto: rune::TextEdit::new("lo que he escrito"),
            carpeta: None,
        }),
        ..State::default()
    };
    crate::bandeja::panel::anadir(&mut s, MAGNET, &mut tx);
    assert!(s.altas.is_empty());
    assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. })
        if texto.text.contains("lo que he escrito") && texto.text.contains(MAGNET)));
}

#[test]
fn la_senal_se_lee_entera() {
    for (nombre, alto) in [("barra-senal", SENAL[1]), ("barra-senal-oculta", 140.0)] {
        let rt = panel_en(nombre, true, [SENAL[0], alto]);
        for e in rt.elements().iter().filter(|e| a_la_vista(e)) {
            assert!(
                e.rect[0] >= -1.0 && e.rect[0] + e.rect[2] <= SENAL[0] + 1.0,
                "{nombre}: {} se sale",
                e.path
            );
        }
        assert!(se_lee(&rt, "marcha") || se_lee(&rt, "arriba"), "{nombre}");
    }
}

#[test]
fn el_cuadro_de_salir_ofrece_las_tres_salidas() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("salir", ancho);
        assert!(se_lee(&rt, "¿Las dejo acabar?"));
        for clave in ["salir-del-todo", "al-acabar-salir", "seguir-en-la-barra"] {
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(clave)),
                "falta {clave} a {ancho}"
            );
        }
        rt.click("al-acabar-salir");
        asentar(&mut rt);
        assert!(
            rt.state.bandeja.al_acabar == crate::al_acabar::AlAcabar::Salir
                && rt.state.dialogo.is_none()
        );
    }
}

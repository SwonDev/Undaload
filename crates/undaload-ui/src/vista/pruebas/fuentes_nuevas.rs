//! Las fuentes que propone el asistente: se añaden, se deshacen y siempre se puede llegar a su botón.

use super::*;
use crate::fuente_nueva::{Paso, recibir};

fn numero(rt: &Runtime<State>) -> u64 {
    let suyas = rt.state.mensajes.last().and_then(|m| m.fuentes.as_ref());
    suyas.expect("propone fuentes").id
}

/// Los rellenos de esos botones: solo uno puede ir lleno.
fn llenos(rt: &Runtime<State>, id: u64) -> usize {
    let claves = ["0-anadir", "1-anadir", "2-entrar"].map(|c| format!("fuente-{id}-{c}"));
    let elementos = rt.elements();
    let suyos = elementos
        .iter()
        .filter(|e| e.key.as_ref().is_some_and(|k| claves.contains(k)));
    let mut rellenos: Vec<_> = suyos.map(|e| format!("{:?}", e.fill)).collect();
    let todos = rellenos.len();
    rellenos.sort();
    let repetido = rellenos
        .iter()
        .map(|r| rellenos.iter().filter(|o| *o == r).count())
        .max();
    todos - repetido.unwrap_or_default()
}

/// La conversación se abre por el final: baja desde el principio hasta que el botón quede a la vista.
fn subir_hasta(rt: &mut Runtime<State>, clave: &str) {
    for paso in 0..40_u8 {
        rt.update(|_, tx| {
            tx.release_stick_bottom("charla");
            tx.scroll_to_instant("charla", 0.0, f32::from(paso) * 60.0);
        });
        // Con el reloj parado no se suelta del final.
        for _ in 0..4 {
            rt.frame(0.05);
        }
        let y = donde(rt, clave)[1];
        if (120.0..=480.0).contains(&y) {
            return;
        }
    }
    panic!("no se llega a «{clave}»");
}

/// Con el puntero, donde se ve: `click` vuelve a colocar la conversación al final antes de pulsar.
fn pulsar(rt: &mut Runtime<State>, clave: &str) {
    subir_hasta(rt, clave);
    let [x, y, w, h] = donde(rt, clave);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn una_fuente_se_anade_y_se_deshace_en_su_tarjeta() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-fuentes", ancho);
        let id = numero(&rt);
        let (anadir, deshacer) = (
            format!("fuente-{id}-0-anadir"),
            format!("fuente-{id}-0-deshacer"),
        );
        assert_eq!(llenos(&rt, id), 1, "{ancho}");
        pulsar(&mut rt, &anadir);
        asentar(&mut rt);
        assert_eq!(rt.state.preferencias.webs.len(), 1);
        assert!(se_lee(&rt, t!("Añadida: ya se busca en ella")), "{ancho}");
        // El siguiente botón lleno pasa a la que falta.
        assert_eq!(llenos(&rt, id), 1, "{ancho}");
        pulsar(&mut rt, &deshacer);
        asentar(&mut rt);
        assert!(rt.state.preferencias.webs.is_empty());
        pulsar(&mut rt, &anadir);
        asentar(&mut rt);
        // Quitada en Fuentes, aquí se puede volver a añadir.
        let suya = rt.state.preferencias.webs[0].id.clone();
        rt.update(|s, _| crate::webs::quitar(s, &suya));
        asentar(&mut rt);
        pulsar(&mut rt, &anadir);
        asentar(&mut rt);
        assert_eq!(rt.state.preferencias.webs.len(), 1, "{ancho}");
    }
}

/// La que ya estaba se dice, y no se ofrece quitarla como si se acabara de poner.
#[test]
fn la_que_ya_se_tiene_no_se_ofrece() {
    let rt = escena("asistente-fuentes-puestas", 1120.0);
    let id = numero(&rt);
    let claves: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    let hay = |c: &str| claves.contains(&format!("fuente-{id}-{c}"));
    assert!(hay("0-deshacer") && !hay("0-anadir"));
    assert!(!hay("1-deshacer") && !hay("1-anadir"));
    assert!(hay("2-entrar"));
}

/// Lo que llega de una prueba no cambia la que ya se ha añadido, y sí la que espera.
#[test]
fn lo_que_llega_tarde_no_cambia_lo_anadido() {
    let mut rt = escena("asistente-fuentes-probando", 1120.0);
    let id = numero(&rt);
    rt.click(&format!("fuente-{id}-0-anadir"));
    let caida = || Paso::Fallo("no contesta".to_owned());
    rt.update(|s, _| {
        recibir(s, id, 0, caida());
        recibir(s, id, 1, caida());
        recibir(s, id, 9, caida());
        recibir(s, id + 1, 2, caida());
    });
    let suyas = rt.state.mensajes.last().and_then(|m| m.fuentes.as_ref());
    let pasos = &suyas.expect("siguen").fuentes;
    assert!(pasos[0].probada().is_some());
    assert!(matches!(pasos[1].paso, Paso::Fallo(_)));
    assert!(matches!(pasos[2].paso, Paso::Probando));
}

/// La que no contesta se vuelve a probar sola. Si se prueba a mano antes, la espera que quedaba ya no vale.
#[test]
fn la_que_no_contesta_queda_para_luego_y_su_espera_es_solo_una() {
    use crate::fuente_nueva::{otra_vez, recibir_luego};
    let mut rt = escena("asistente-fuentes-probando", 1120.0);
    let id = numero(&rt);
    let luego = |van| Paso::MasTarde {
        motivo: "esa web tarda demasiado en contestar".to_owned(),
        van,
        espera: 0,
    };
    let paso = |rt: &Runtime<State>| {
        let suyas = crate::fuente_nueva::suyas(&rt.state, id).expect("siguen");
        suyas.fuentes[1].paso.clone()
    };
    let espera = |rt: &Runtime<State>| match paso(rt) {
        Paso::MasTarde { espera, .. } => espera,
        otro => panic!("{otro:?}"),
    };
    rt.update(|s, _| recibir(s, id, 1, luego(0)));
    asentar(&mut rt);
    let primera = espera(&rt);
    assert!(donde(&rt, &format!("fuente-{id}-1-otra-vez"))[2] > 0.0);
    rt.update(|s, _| recibir(s, id, 1, luego(0)));
    let segunda = espera(&rt);
    rt.update(|s, _| otra_vez(s, id, 1, primera));
    assert_eq!(espera(&rt), segunda, "la de antes no cuenta");
    // Sigue igual y queda otra vez: no se dice nada. Al acabar, sí.
    rt.state.pantalla = crate::state::Pantalla::Buscar;
    rt.state.aviso = None;
    rt.update(|s, _| recibir_luego(s, id, 1, luego(1)));
    assert!(rt.state.aviso.is_none());
    rt.update(|s, _| recibir_luego(s, id, 1, Paso::Fallo("no se pudo conectar".to_owned())));
    assert!(rt.state.aviso.is_some());
    assert!(matches!(paso(&rt), Paso::Fallo(_)));
}

/// Con el nombre, el sitio y los títulos más largos nada se sale, y el botón queda entero.
#[test]
fn con_lo_mas_largo_su_boton_sigue_entero() {
    for ancho in [1120.0, 390.0] {
        for (nombre, que) in [
            ("asistente-fuente-larga", "anadir"),
            ("asistente-fuente-falla", "otra-vez"),
        ] {
            let rt = escena(nombre, ancho);
            let id = numero(&rt);
            let [x, _, w, _] = donde(&rt, &format!("fuente-{id}-0"));
            let [bx, _, bw, bh] = donde(&rt, &format!("fuente-{id}-0-{que}"));
            assert!(x >= 0.0 && x + w <= ancho, "{nombre} a {ancho}");
            assert!(bx >= x && bx + bw <= x + w, "{nombre} a {ancho}");
            assert!(bw > 60.0 && bh >= 24.0, "{nombre} a {ancho}: {bw} por {bh}");
        }
    }
}

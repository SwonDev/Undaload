use super::super::muestras::{self, EscenaImagen};
use super::*;
use rune::{Env, Mods, Runtime};

fn banco(escena: EscenaImagen) -> Runtime<State> {
    banco_de(escena, (1120.0, 740.0))
}

fn banco_de(escena: EscenaImagen, ventana: (f32, f32)) -> Runtime<State> {
    let mut rt = crate::app_aislada().headless_runtime(ventana, Env::default());
    rt.update(move |s, _| {
        s.foco = None;
        muestras::imagen(s, escena);
    });
    vueltas(&mut rt, 4);
    rt
}

fn vueltas(rt: &mut Runtime<State>, cuantas: usize) {
    for _ in 0..cuantas {
        rt.update(|_, tx| tx.request_poll());
        rt.frame(1.0 / 60.0);
    }
}

fn imagen(rt: &mut Runtime<State>) -> &mut Imagen {
    super::super::abierto_como::<Imagen>(&mut rt.state).expect("abierta")
}

fn tecla(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    vueltas(rt, 60);
}

fn letra(rt: &mut Runtime<State>, l: &str) {
    tecla(rt, Key::Text(l.to_owned()));
}

#[test]
fn las_flechas_pasan_y_el_escenario_sabe_cual_es() {
    let mut rt = banco(EscenaImagen::Entera);
    tecla(&mut rt, Key::Right);
    assert_eq!(imagen(&mut rt).va, 4);
    let pase = &rt.state.visor.abierto.as_ref().expect("abierta").pase;
    assert!(pase.puesto == 4 && pase.titulo.contains("05"), "{pase:?}");
    tecla(&mut rt, Key::End);
    tecla(&mut rt, Key::Right);
    assert_eq!(imagen(&mut rt).va, 23);
    assert!(imagen(&mut rt).letrero.is_some());
}

#[test]
fn al_cien_por_cien_un_punto_suyo_es_un_pixel() {
    let mut rt = banco(EscenaImagen::Entera);
    letra(&mut rt, "1");
    let v = imagen(&mut rt);
    assert!((v.mesa.tamano().expect("tamaño") - 1.0).abs() < 1e-3);
    letra(&mut rt, "0");
    assert!(!imagen(&mut rt).mesa.de_cerca());
}

#[test]
fn girar_y_dar_la_vuelta_se_guardan_como_se_ven() {
    let mut rt = banco(EscenaImagen::Entera);
    letra(&mut rt, "r");
    let v = imagen(&mut rt);
    v.recorte = Some([0.0, 0.0, 0.25, 0.5]);
    // Tumbada, lo de arriba a la izquierda es lo que estaba abajo a la izquierda.
    let g = v.encargo(Formato::Png, 1.0, None);
    assert_eq!(
        (g.zona, g.giro, g.espejo),
        ([0.0, 0.75, 0.5, 0.25], 1, false)
    );
    v.recorte = None;
    v.voltear();
    let g = v.encargo(Formato::Png, 1.0, None);
    // Girar a la derecha y dar la vuelta es dar la vuelta y girar a la izquierda.
    assert_eq!((g.giro, g.espejo), (3, true));
    // Al pasar a otra, lo suyo no se hereda.
    tecla(&mut rt, Key::Right);
    let v = imagen(&mut rt);
    assert!(v.giro == 0 && !v.espejo);
}

#[test]
fn las_asas_no_sacan_el_recorte_de_la_foto() {
    let r = [0.2, 0.2, 0.5, 0.5];
    assert_eq!(Asa::Dentro.mover(r, 9.0, -9.0), [0.5, 0.0, 0.5, 0.5]);
    let [x, y, w, h] = Asa::Borde(-1, 1).mover(r, -9.0, 9.0);
    assert!(x == 0.0 && (w - 0.7).abs() < 1e-6 && y == 0.2 && (h - 0.8).abs() < 1e-6);
    // Un borde no pasa al otro lado del contrario.
    let [x, _, w, _] = Asa::Borde(-1, 0).mover(r, 9.0, 0.0);
    assert!((w - RECORTE_MINIMO).abs() < 1e-6 && x < 0.7);
}

/// Quien dicta puede apagar las teclas de una letra; las flechas y ⌘ siguen valiendo.
#[test]
fn con_las_letras_apagadas_solo_valen_las_demas() {
    let mut rt = banco(EscenaImagen::Entera);
    rt.state.preferencias.letras_sueltas = false;
    let va = imagen(&mut rt).va;
    letra(&mut rt, "r");
    assert_eq!(imagen(&mut rt).giro, 0);
    tecla(&mut rt, Key::Right);
    assert_ne!(imagen(&mut rt).va, va);
}

/// Lo que se hace arrastrando se hace también pulsando dónde.
#[test]
fn se_recorta_y_se_compara_sin_arrastrar() {
    let mut rt = banco(EscenaImagen::Comparar);
    let ancho = imagen(&mut rt).mesa.ventana()[0];
    // El puntero llega antes de pulsar, como en la vida.
    rt.pointer_move(ancho * 0.2, 300.0);
    rt.pointer_down(ancho * 0.2, 300.0);
    rt.pointer_up(ancho * 0.2, 300.0);
    vueltas(&mut rt, 2);
    let raya = imagen(&mut rt).comparar.map(|c| c.raya).expect("compara");
    assert!((raya - 0.2).abs() < 0.01, "{raya}");

    let mut rt = banco(EscenaImagen::Entera);
    let v = imagen(&mut rt);
    v.recorte = Some([0.0, 0.0, 1.0, 1.0]);
    v.recortar_hasta([0.1, 0.2]);
    v.recortar_hasta([0.8, 0.9]);
    let [x, y, w, h] = v.recorte.expect("recorta");
    let cerca = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(cerca(x, 0.1) && cerca(y, 0.2), "{x} {y}");
    assert!(cerca(x + w, 0.8) && cerca(y + h, 0.9), "{w} {h}");
}

#[test]
fn el_pase_avanza_solo_y_da_la_vuelta() {
    let mut rt = banco(EscenaImagen::Entera);
    rt.update(|s, tx| {
        super::super::con::<Imagen>(s, tx, |v, s, pase, tx| {
            v.ir(s, pase, 22, None);
            v.alternar_pase(tx);
        });
    });
    // Sin nada que enseñar no se pasa: las de las escenas solo están en medio.
    vueltas(&mut rt, 300);
    assert_eq!(imagen(&mut rt).va, 22);
    rt.update(|s, tx| {
        super::super::con::<Imagen>(s, tx, |v, s, pase, _| {
            let otra = super::super::lamina::Cuadro::inventado(2, 2, vec![90; 16]);
            v.ir(s, pase, 3, None);
            v.mesa.poner_imagen(3, 0, otra);
        });
    });
    vueltas(&mut rt, 300);
    assert_eq!(imagen(&mut rt).va, 4);
    assert!(imagen(&mut rt).escapar() && imagen(&mut rt).pase.is_none());
}

#[test]
fn comparando_se_ven_las_dos_y_se_mueve_la_raya() {
    let mut rt = banco(EscenaImagen::Comparar);
    let v = imagen(&mut rt);
    assert_eq!(v.comparar.map(|c| c.con), Some(4));
    v.mover_raya(0.2);
    v.mover_raya(9.0);
    assert_eq!(v.comparar.map(|c| c.raya), Some(1.0));
    assert!(v.escapar() && v.comparar.is_none());
}

#[test]
fn en_estrecho_lo_que_no_cabe_esta_en_el_menu() {
    let mut rt = banco_de(EscenaImagen::Entera, (390.0, 780.0));
    let hay = |rt: &Runtime<State>, clave: &str| rt.find(clave).is_some();
    assert!(!hay(&rt, "espejo-imagen"));
    rt.click("mas-de-imagen");
    rt.frame(0.02);
    let suyo = crate::menus::elegibles(rt.popup_menu().expect("menú"));
    for nombre in ["Ver al 100 %", "Comparar con otra", "Pase de diapositivas"] {
        assert!(suyo.iter().any(|t| t == nombre), "{nombre}: {suyo:?}");
    }
    rt.resolve_popup(Some("espejo")).expect("está en el menú");
    vueltas(&mut rt, 3);
    assert!(imagen(&mut rt).espejo);
}

#[test]
fn si_falta_un_pelo_para_llenar_la_ventana_se_llena_salvo_al_recortar() {
    assert_eq!(llena_o_cabe([0.350, 0.347], true), 0.350);
    assert_eq!(llena_o_cabe([0.350, 0.347], false), 0.347);
    assert_eq!(llena_o_cabe([0.350, 0.300], true), 0.300);
}

/// De una que ni se podía medir se quedaba todo en negro: el aviso estaba, en una hoja de dos puntos por tres.
#[test]
fn de_la_que_no_se_puede_medir_se_lee_por_que() {
    let mut rt = banco(EscenaImagen::Entera);
    let v = imagen(&mut rt);
    let va = v.va;
    v.mesa.hojas[va].medida = None;
    v.mesa.falla(va, "tarda demasiado".to_owned());
    v.recolocar = true;
    vueltas(&mut rt, 60);
    let dice = |e: &rune::ElementInfo| {
        e.text
            .as_deref()
            .is_some_and(|t| t.contains("tarda demasiado"))
    };
    let aviso = rt.elements().into_iter().find(dice).expect("lo dice");
    let [x, y, ancho, alto] = aviso.rect;
    assert!(ancho > 150.0 && alto > 10.0, "{:?}", aviso.rect);
    assert!(x > 0.0 && y > 0.0 && x + ancho < 1120.0 && y + alto < 740.0);
}

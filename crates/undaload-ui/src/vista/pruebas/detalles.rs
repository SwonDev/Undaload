//! Los detalles que no se ven hasta que faltan: lo que hace cada gesto natural del Mac.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::biblioteca::Sitio;

fn pulsar_tecla(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    asentar(rt);
}

fn pasar(rt: &mut Runtime<State>, segundos: f32) {
    for _ in 0..(segundos / 0.05) as usize {
        rt.frame(0.05);
    }
}

/// El centro de lo que lleva esa clave.
fn centro(rt: &Runtime<State>, clave: &str) -> (f32, f32) {
    let elementos = rt.elements();
    let suyo = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some(clave) && a_la_vista(e))
        .unwrap_or_else(|| panic!("no está «{clave}»"));
    let [x, y, w, h] = suyo.rect;
    (x + w * 0.5, y + h * 0.5)
}

/// Una fila se entiende de una vez y se maneja sin entrar en ella; y su nombre no baila con cada punto.
#[test]
fn una_descarga_se_cuenta_entera_a_quien_no_la_ve() {
    let rt = escena("descargas", 1120.0);
    let arbol = rt.accessibility_tree();
    let (_, fila) = arbol
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == rune::rune_a11y::Role::ListItem
                && n.label().is_some_and(|x| x.starts_with("Metropolis"))
        })
        .expect("está en la lista");
    assert_eq!(
        fila.label(),
        Some("Metropolis (1927): descargando, más del 60 %")
    );
    let detalle = fila.description().expect("lleva el detalle");
    assert!(
        detalle.contains("quedan") && !detalle.contains(" · "),
        "{detalle}"
    );
    let acciones: Vec<String> = fila
        .custom_actions()
        .iter()
        .map(|a| a.description.to_string())
        .collect();
    for una in ["Pausar", "Mostrar en el Finder", "Quitar"] {
        assert!(
            acciones.iter().any(|a| a.starts_with(una)),
            "{una}: {acciones:?}"
        );
    }
    let titulo = arbol.nodes.iter().any(|(_, n)| {
        n.role() == rune::rune_a11y::Role::Heading && n.label() == Some("En marcha, 3")
    });
    assert!(titulo, "la cuenta va con su título");
}

/// Al quitar una con el teclado se sigue desde la de al lado, y no desde el principio.
#[test]
fn al_quitar_una_descarga_el_teclado_pasa_a_la_siguiente() {
    let mut rt = escena("descargas", 1120.0);
    rt.update(|_, tx| tx.focus_in("renglon-a1", "abrir-ficha", true));
    asentar(&mut rt);
    // Con ⌘⌫, como en la app: el foco lo pasa el reloj, y sin que corra el tiempo no da la vuelta.
    rt.key(rune::KeyEvent {
        key: rune::Key::Backspace,
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    });
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused).expect("hay foco");
    assert!(foco.path.contains("renglon-a2"), "{}", foco.path);
}

/// Recogido, el lateral se asoma en el borde sin mover el panel, deja elegir sección y se va al apartarse o con
/// Escape. Cruzar el borde de paso no lo saca.
#[test]
fn recogido_el_lateral_se_asoma_en_el_borde() {
    let mut rt = escena("descargas", 1120.0);
    let panel = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("panel-vivo"));
        suyo.expect("panel").rect
    };
    rt.pointer_move(500.0, 400.0);
    // Abierto, el borde no hace nada.
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.5);
    assert!(!rt.state.asomado);
    rt.state.lateral.set_open(false);
    rt.pointer_move(500.0, 400.0);
    asentar(&mut rt);
    let antes = panel(&rt);
    rt.pointer_move(3.0, 400.0);
    rt.frame(0.03);
    rt.pointer_move(300.0, 400.0);
    pasar(&mut rt, 0.4);
    assert!(!rt.state.asomado, "de paso");
    // Encima de las casillas de las filas, tampoco.
    rt.pointer_move(16.0, 400.0);
    pasar(&mut rt, 0.5);
    assert!(!rt.state.asomado, "sobre una fila");
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.6);
    assert!(rt.state.asomado);
    assert!(!rt.state.lateral.is_open());
    assert_eq!(panel(&rt), antes, "el panel no se mueve");
    let (x, y) = centro(&rt, "seccion-Fuentes");
    assert!(x > 0.0 && x < 200.0, "se ve entero: {x}");
    rt.pointer_move(x, y);
    pasar(&mut rt, 0.5);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, crate::state::Pantalla::Fuentes);
    rt.pointer_move(700.0, 400.0);
    pasar(&mut rt, 0.8);
    assert!(!rt.state.asomado, "se va al apartarse");
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.6);
    assert!(rt.state.asomado);
    pulsar_tecla(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.asomado, "y con Escape");
    // Asomado, la marca lo deja puesto.
    rt.pointer_move(700.0, 400.0);
    asentar(&mut rt);
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.6);
    rt.click("recoger-lateral");
    asentar(&mut rt);
    assert!(rt.state.lateral.is_open() && !rt.state.asomado);
}

/// La misma escena en la app con sus ganchos, que son los que pintan los menús: sin ellos los pinta macOS.
fn escena_con_menus(nombre: &str, ancho: f32) -> Runtime<State> {
    let preparar = ESCENAS.iter().find(|(n, _)| *n == nombre).expect(nombre).1;
    let mut rt = crate::app_aislada().headless_runtime((ancho, ALTO), Env::new(true, 1.0));
    preparar(&mut rt.state);
    asentar(&mut rt);
    rt
}

/// Con el menú de algo suyo abierto, el lateral asomado espera, aunque el puntero salga hacia el menú.
#[test]
fn el_lateral_asomado_espera_a_que_se_cierre_su_menu() {
    let mut rt = escena_con_menus("descargas", 1120.0);
    rt.state.lateral.set_open(false);
    rt.pointer_move(500.0, 400.0);
    asentar(&mut rt);
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.6);
    assert!(rt.state.asomado);
    let (x, y) = centro(&rt, "seccion-Fuentes");
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.03);
    assert!(rt.state.menus.hay(), "sale su menú");
    rt.pointer_move(700.0, 300.0);
    pasar(&mut rt, 2.0);
    assert!(rt.state.asomado && rt.state.menus.hay(), "espera");
    rt.resolve_popup(None).expect("se cierra");
    pasar(&mut rt, 1.0);
    assert!(!rt.state.asomado, "y se va al cerrarlo");
}

/// Un aviso no se va mientras se elige en su menú, y copiarlo no hace nada más.
#[test]
fn el_aviso_espera_a_que_se_elija_en_su_menu() {
    let mut rt = escena_con_menus("descargas", 1120.0);
    rt.state.avisos_detras.clear();
    rt.state.aviso = None;
    rt.state.avisar_de(
        crate::state::Tono::Mal(crate::errores::Sujeto::LaApp),
        "No se pudo guardar",
        "El disco está lleno",
    );
    asentar(&mut rt);
    let (x, y) = centro(&rt, "aviso-abajo");
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.03);
    assert!(rt.state.menus.hay());
    rt.pointer_move(700.0, 100.0);
    pasar(&mut rt, 12.0);
    assert!(rt.state.aviso.is_some(), "espera");
    rt.resolve_popup(Some("copiar")).expect("está");
    rt.frame(0.03);
    let copiado = rt.take_copy_request().expect("se copia");
    assert_eq!(
        copiado.content().text(),
        "No se pudo guardar\nEl disco está lleno"
    );
}

/// Escape cierra la ficha de la Biblioteca aunque el teclado no esté en la lista.
#[test]
fn escape_cierra_la_ficha_de_la_biblioteca() {
    let mut rt = escena("biblioteca-ficha", 1120.0);
    assert!(rt.state.biblioteca.abierta.is_some());
    pulsar_tecla(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.biblioteca.abierta.is_none());
}

/// Lo que queda de disco lleva a hacer sitio, y la carpeta de una ficha, al Finder.
#[test]
fn los_datos_llevan_a_lo_suyo() {
    let mut rt = escena("descargas", 1120.0);
    rt.click("disco");
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, crate::state::Pantalla::Biblioteca);
    assert_eq!(rt.state.biblioteca.sitio, Sitio::Espacio);
    let rt = escena("biblioteca-ficha", 1120.0);
    assert!(boton_con(&rt, "Mostrar en el Finder"));
}

/// Vaciar las recientes ofrece volver, en el aviso y con ⌘Z desde cualquier sección. En un campo, ⌘Z es suyo.
#[test]
fn las_recientes_vuelven() {
    let mut rt = escena("descargas", 1120.0);
    let antes = rt.state.preferencias.recientes.clone();
    assert!(antes.len() > 1);
    rt.click("vaciar-recientes");
    asentar(&mut rt);
    assert!(rt.state.preferencias.recientes.is_empty());
    rt.click("aviso-deshacer");
    asentar(&mut rt);
    assert_eq!(rt.state.preferencias.recientes, antes);
    crate::runtime::olvidar_reciente(&mut rt.state, &antes[0].clone());
    asentar(&mut rt);
    assert_eq!(rt.state.preferencias.recientes, antes[1..]);
    rt.update(|_, tx| tx.focus("consulta", false));
    asentar(&mut rt);
    pulsar_tecla(&mut rt, Key::Command('z'), Mods::CMD);
    assert_eq!(rt.state.preferencias.recientes, antes[1..]);
    rt.update(|_, tx| tx.focus("vaciar-recientes", false));
    asentar(&mut rt);
    pulsar_tecla(&mut rt, Key::Command('z'), Mods::CMD);
    assert_eq!(rt.state.preferencias.recientes, antes);
}

/// ⌘Z fuera de la Biblioteca no deshace a ciegas algo suyo de hace rato.
#[test]
fn fuera_de_la_biblioteca_no_se_deshace_lo_que_no_se_ve() {
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    let id = rt.state.biblioteca.entradas[1].ids[0];
    let favoritos = rt.state.biblioteca.cuentas.favoritos;
    crate::biblioteca::acciones::favorito(&mut rt.state, &[id], true);
    let con_uno_mas = rt.state.biblioteca.cuentas.favoritos;
    assert_ne!(favoritos, con_uno_mas);
    rt.state.aviso = None;
    rt.click("seccion-Fuentes");
    asentar(&mut rt);
    pulsar_tecla(&mut rt, Key::Command('z'), Mods::CMD);
    assert_eq!(rt.state.biblioteca.cuentas.favoritos, con_uno_mas);
}

/// Desde el buscador de arriba, ↓ baja al primero.
#[test]
fn del_buscador_se_baja_a_lo_encontrado() {
    let mut rt = escena("resultados", 1120.0);
    rt.update(|_, tx| tx.focus("consulta", false));
    asentar(&mut rt);
    pulsar_tecla(&mut rt, Key::Down, Mods::default());
    let primera = rt.state.clave_de_linea(rt.state.lineas[0]);
    assert_eq!(rt.state.fila_activa.as_deref(), Some(&*primera));
    pulsar_tecla(&mut rt, Key::Enter, Mods::default());
    let abierto = rt.state.abierto.as_ref().map(|r| r.clave());
    assert!(abierto.is_some(), "y con Intro se abre");
}

/// Con el puntero encima, el aviso espera; Escape lo quita.
#[test]
fn el_aviso_espera_al_puntero_y_escape_lo_quita() {
    let mut rt = escena("descargas", 1120.0);
    rt.state
        .avisar_con_vuelta("3 archivos en la Papelera", String::new());
    asentar(&mut rt);
    let (x, y) = centro(&rt, "aviso-abajo");
    rt.pointer_move(x, y);
    asentar(&mut rt);
    assert!(rt.state.aviso_sujeto);
    rt.pointer_move(x, y - 300.0);
    asentar(&mut rt);
    assert!(!rt.state.aviso_sujeto);
    // Con el cursor en un campo, el primer Escape es del campo.
    rt.update(|_, tx| tx.focus("vaciar-recientes", false));
    asentar(&mut rt);
    pulsar_tecla(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.aviso.is_none());
}

/// Lo que queda de un vídeo se pulsa para ver lo que dura, y se recuerda.
#[test]
fn el_tiempo_que_queda_pasa_a_lo_que_dura() {
    let mut rt = escena("reproductor", 1120.0);
    let dice = |rt: &Runtime<State>| {
        let v = rt.state.viendo.as_ref().expect("un vídeo");
        v.reloj[1].get().to_string()
    };
    assert!(dice(&rt).starts_with('−'), "{}", dice(&rt));
    rt.click("lo-que-queda");
    asentar(&mut rt);
    assert_eq!(dice(&rt), "2:29:14");
    assert!(rt.state.preferencias.dice_lo_que_dura);
    rt.click("lo-que-queda");
    asentar(&mut rt);
    assert!(dice(&rt).starts_with('−'));
}

/// Los ocho apartados de Ajustes caben a partir de 1120; donde no, una punta dice que hay más y los trae.
#[test]
fn todos_los_apartados_de_ajustes_se_ven_o_se_dice_que_hay_mas() {
    let entera = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let ficha = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("ir-a-Avanzado"))
            .expect("está");
        ficha.visible[2] > ficha.rect[2] - 1.0
    };
    for ancho in [1120.0, 1512.0, 2560.0] {
        let rt = escena("ajustes", ancho);
        assert!(entera(&rt), "a {ancho} caben");
        assert!(!rt.state.selectores.indice_sigue, "a {ancho} no hay más");
    }
    for ancho in [390.0, 800.0] {
        let mut rt = escena("ajustes", ancho);
        assert!(!entera(&rt), "a {ancho} no caben");
        rt.click("mas-apartados");
        for _ in 0..40 {
            rt.frame(0.05);
        }
        assert!(entera(&rt), "a {ancho} los trae");
        assert!(!rt.state.selectores.indice_sigue, "a {ancho} ya no hay más");
    }
}

/// Un libro cuyo archivo no dice cuál es se llama por su título, y en su ficha sigue el nombre del archivo.
#[test]
fn un_libro_de_una_web_se_llama_por_su_titulo() {
    let mut rt = escena("descargas", 1120.0);
    let t = &mut rt.state.transferencias[0];
    t.nombre = "pg2000-images-3.epub".to_owned();
    let id = t.infohash.clone();
    let dice = |rt: &Runtime<State>| rt.state.fila_por_id(&id).expect("está").titulo();
    let del_archivo = dice(&rt);
    assert!(del_archivo.starts_with("pg"), "{del_archivo}");
    let suyo = id.clone();
    crate::runtime::preferir(&mut rt.state, |p| {
        p.titulos.insert(suyo, "Don Quijote".to_owned());
    });
    asentar(&mut rt);
    assert_eq!(dice(&rt), "Don Quijote");
    assert_eq!(
        rt.state.titulo_de(&id, "pg2000-images-3.epub"),
        "Don Quijote"
    );
    let filas = rt.state.filas();
    let fila = filas.iter().find(|f| f.id == id).expect("en la lista");
    assert_eq!(
        (fila.titulo().as_str(), fila.nombre.as_str()),
        ("Don Quijote", "pg2000-images-3.epub")
    );
    // Si la persona le ha puesto otro, ese.
    rt.state.puestos.insert(id.clone());
    assert!(dice(&rt).starts_with("pg2000"));
}

/// Con los controles a la vista los subtítulos se ponen encima, y al irse vuelven. Una vez cada cosa, y no en cada
/// fotograma.
#[test]
fn los_subtitulos_se_apartan_de_los_controles() {
    use undaload_reproductor::Orden;
    let mut rt = escena("reproductor", 1120.0);
    let ordenes = rt.state.viendo.as_mut().expect("un vídeo").de_prueba();
    let partes = || -> Vec<f32> {
        let dichas = ordenes.borrow();
        let suyas = dichas.iter().filter_map(|o| match o {
            Orden::ApartarSubtitulos { parte, .. } => Some(*parte),
            _ => None,
        });
        suyas.collect()
    };
    rt.state.viendo.as_mut().expect("sigue").pausa = false;
    rt.update(|_, tx| tx.request_poll());
    pasar(&mut rt, 4.0);
    assert!(!rt.state.viendo.as_ref().expect("sigue").controles);
    assert_eq!(partes(), [0.0], "sin controles, en su sitio");
    rt.pointer_move(500.0, 300.0);
    pasar(&mut rt, 0.5);
    let dichas = partes();
    assert_eq!(dichas.len(), 2, "{dichas:?}");
    let sube = dichas[1];
    let caja = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("controles"))
        .expect("controles")
        .rect;
    assert!(ALTO * (1.0 - sube) <= caja[1], "acaban por encima");
    assert!(ALTO * (1.0 - sube) > caja[1] - 16.0, "y no más arriba");
    pasar(&mut rt, 4.0);
    assert_eq!(partes(), [0.0, sube, 0.0], "y vuelven");
}

/// Un cuadro delante esconde lo asomado: Escape es del cuadro, y al cerrarlo el lateral no vuelve solo.
#[test]
fn lo_asomado_no_se_queda_con_el_escape_de_un_cuadro() {
    let mut rt = escena("descargas", 1120.0);
    rt.state.lateral.set_open(false);
    rt.pointer_move(500.0, 400.0);
    asentar(&mut rt);
    rt.pointer_move(3.0, 400.0);
    pasar(&mut rt, 0.5);
    assert!(rt.state.asomado);
    rt.update(|s, _| s.abrir(crate::state::Dialogo::Estreno));
    pulsar_tecla(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.dialogo.is_none(), "el primer Escape es suyo");
    rt.pointer_move(500.0, 400.0);
    pasar(&mut rt, 0.8);
    assert!(!rt.state.asomado && rt.state.asomo_puesto.is_none());
}

/// Desde otra sección no se deshace a ciegas lo que se hizo en la Biblioteca.
#[test]
fn deshacer_lo_ultimo_no_toca_lo_que_no_se_ve() {
    use crate::biblioteca::acciones;
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    let id = rt.state.biblioteca.fichas[0].e.id;
    let favorito = |rt: &Runtime<State>| rt.state.biblioteca.ficha(id).unwrap().e.favorito;
    let era = favorito(&rt);
    let orden = |rt: &mut Runtime<State>| {
        let suya = crate::ordenes::ORDENES;
        let suya = suya.iter().find(|o| o.id == "deshacer-biblioteca");
        rt.update(|s, tx| (suya.expect("la orden").hacer)(s, tx));
    };
    rt.update(|s, _| {
        acciones::favorito(s, &[id], !era);
        s.ir_a(crate::state::Pantalla::Fuentes);
        s.aviso = None;
    });
    orden(&mut rt);
    assert_eq!(favorito(&rt), !era);
    let dicho = rt.state.aviso.as_ref().expect("lo dice");
    assert!(dicho.texto.contains("Biblioteca"), "{}", dicho.texto);
    rt.update(|s, _| s.ir_a(crate::state::Pantalla::Biblioteca));
    orden(&mut rt);
    assert_eq!(favorito(&rt), era);
}

/// Lo encontrado, de tres fuentes.
fn de_tres_fuentes() -> Runtime<State> {
    use undaload_sources::SourceKind;
    let mut rt = escena("resultados", 1512.0);
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    for (r, fuente) in b.brutos.iter_mut().zip(
        [
            SourceKind::OTRA_DE_MUESTRA,
            SourceKind::DE_MUESTRA,
            SourceKind::InternetArchive,
        ]
        .iter()
        .cycle(),
    ) {
        r.hit.source = *fuente;
    }
    rt.state.soltar_orden();
    asentar(&mut rt);
    rt
}

/// Pulsar la fuente de un resultado deja solo lo suyo y, otra vez, lo de todas, en el mismo orden.
#[test]
fn la_fuente_de_un_resultado_deja_solo_lo_suyo() {
    let mut rt = de_tres_fuentes();
    let claves = |s: &State| -> Vec<String> { s.resultados.iter().map(|r| r.clave()).collect() };
    let todas = claves(&rt.state);
    let hay = |rt: &Runtime<State>, clave: &str| {
        let elementos = rt.elements();
        elementos
            .iter()
            .any(|e| e.key.as_deref() == Some(clave) && a_la_vista(e))
    };
    assert!(!hay(&rt, "filtro-fuente"));
    let solo = |s: &State| s.criba().and_then(|c| c.unica_fuente());
    rt.click("solo-de-la-fuente");
    asentar(&mut rt);
    let fuente = solo(&rt.state).expect("solo una");
    let quedan = claves(&rt.state);
    assert!(!quedan.is_empty() && quedan.len() < todas.len());
    assert!(rt.state.resultados.iter().all(|r| r.esta_en(fuente)));
    let en_orden: Vec<&String> = todas.iter().filter(|c| quedan.contains(c)).collect();
    assert_eq!(quedan.iter().collect::<Vec<_>>(), en_orden);
    rt.click("solo-de-la-fuente");
    asentar(&mut rt);
    assert_eq!((solo(&rt.state), claves(&rt.state)), (None, todas.clone()));
    // Desde la ficha también, que es donde está en una ventana estrecha; y se quita arriba.
    rt.state.abierto = rt.state.resultados.first().cloned();
    asentar(&mut rt);
    rt.click("solo-de-esta-fuente");
    asentar(&mut rt);
    assert!(solo(&rt.state).is_some());
    rt.click("filtro-fuente");
    asentar(&mut rt);
    assert_eq!(claves(&rt.state), todas);
}

/// Si al filtrar aún no estaba fija la lista, lo de esa fuente no se queda delante al quitarlo.
#[test]
fn ver_una_fuente_no_cambia_el_orden_de_las_demas() {
    let mut rt = de_tres_fuentes();
    let claves = |s: &State| -> Vec<String> { s.resultados.iter().map(|r| r.clave()).collect() };
    let ultima = rt.state.resultados.last().expect("hay").hit.source;
    rt.state.soltar_orden();
    let todas = claves(&rt.state);
    if let Some(b) = &mut rt.state.busqueda {
        (b.asentada, b.afinando) = (true, false);
        b.fijas.clear();
    }
    rt.state.solo_de_fuente(ultima);
    assert!(claves(&rt.state).len() < todas.len());
    rt.state.solo_de_fuente(ultima);
    assert_eq!(claves(&rt.state), todas);
}

/// Pasar el puntero por la lista la fija. Con un filtro puesto fijaba solo lo que se veía, que al quitarlo se quedaba
/// delante.
#[test]
fn pasar_el_puntero_con_un_filtro_no_deja_delante_lo_suyo() {
    let mut rt = de_tres_fuentes();
    let claves = |s: &State| -> Vec<String> { s.resultados.iter().map(|r| r.clave()).collect() };
    let ultima = rt.state.resultados.last().expect("hay").hit.source;
    if let Some(b) = &mut rt.state.busqueda {
        (b.asentada, b.sujeta) = (false, false);
    }
    rt.state.soltar_orden();
    let todas = claves(&rt.state);
    rt.state.solo_de_fuente(ultima);
    assert!(claves(&rt.state).len() < todas.len());
    assert!(rt.state.sujetar_lista(), "aún no estaba fija");
    rt.state.solo_de_fuente(ultima);
    assert_eq!(claves(&rt.state), todas);
}

/// La luna y la campana, solas al lado de «Descargar», no decían lo que hacían.
#[test]
fn en_la_ficha_se_lee_lo_que_hace_cada_boton() {
    for ancho in [1120.0, 390.0] {
        for (nombre, dichos) in [
            (
                "detalle-musica",
                &[
                    "Esta noche",
                    "Seguir a Nina Simone",
                    "Te aviso cuando saque algo nuevo",
                ][..],
            ),
            (
                "detalle-serie",
                &[
                    "Esta noche",
                    "Seguir «Severance»",
                    "Te aviso cuando salgan episodios nuevos",
                ],
            ),
            (
                "detalle-serie-seguida",
                &[
                    "Dejar de seguir «Silo»",
                    "Avisarme",
                    "Descargarla sola",
                    "Sin avisos",
                    "Calidad y carpeta…",
                ],
            ),
        ] {
            let con_web = |s: &mut State| {
                crate::cobertura::con_una_web(s, Some(undaload_sources::Category::Tv))
            };
            let rt = escena_con(nombre, ancho, con_web);
            for dicho in dichos {
                let elementos = rt.elements();
                let suyo = elementos.iter().find(|e| {
                    e.text
                        .as_deref()
                        .is_some_and(|t| t.replace('\u{a0}', " ") == *dicho)
                });
                let suyo = suyo.unwrap_or_else(|| panic!("{nombre} a {ancho}: falta «{dicho}»"));
                assert!(!suyo.text_cut, "{nombre} a {ancho}: «{dicho}» se corta");
            }
        }
    }
}

/// Quien solo pudo entrar porque otro lo presentó lo dice entero, y los demás no dicen nada.
#[test]
fn en_la_ficha_se_ve_a_quien_te_han_presentado() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("detalle-pais", ancho);
        let dicen: Vec<bool> = rt
            .elements()
            .into_iter()
            .filter(|e| e.text.as_deref() == Some("Te lo ha presentado otra persona"))
            .map(|e| e.text_cut)
            .collect();
        assert_eq!(dicen, [false], "a {ancho}");
    }
}

/// A ciegas, del dibujo de bajar de un programa no se sabía si además lo instala.
#[test]
fn la_fila_de_un_programa_dice_con_letras_lo_que_hace() {
    let dichos = |rt: &Runtime<State>| -> Vec<(Option<String>, Option<String>)> {
        let todos = rt.elements().into_iter();
        todos
            .filter(|e| e.role == "button" && e.path.contains("/accion/"))
            .map(|e| (e.key, e.label))
            .collect()
    };
    let hay = |rt: &Runtime<State>, nombre: &str, letras: bool| {
        dichos(rt).iter().any(|(clave, dice)| {
            dice.as_deref().is_some_and(|d| d.starts_with(nombre))
                && (clave.as_deref() == Some("lo-que-toca")) == letras
        })
    };
    for ancho in [1512.0, 1120.0] {
        let rt = escena("programas-de-homebrew", ancho);
        for (nombre, letras) in [
            ("Descargar e instalar iina.io/IINA", true),
            ("Abrir videolan.org/VLC", true),
            // El que no se sabe si se instala, con el dibujo de las demás filas.
            ("Descargar obsproject/obs-studio", false),
        ] {
            assert!(
                hay(&rt, nombre, letras),
                "a {ancho}, {nombre}: {:?}",
                dichos(&rt)
            );
        }
        for dicho in ["Instalar", "Abrir"] {
            assert!(se_lee(&rt, dicho), "a {ancho}, falta «{dicho}»");
        }
        // De los de GitHub aún no se sabe qué publican: no se dice lo que no consta.
        for dicho in ["No se instala solo", "Solo código"] {
            assert!(!se_lee(&rt, dicho), "a {ancho}: «{dicho}»");
        }
        // Con letras o con dibujo, el sitio es el mismo: de él cuelgan las columnas.
        let todos = rt.elements();
        let sitios = todos.iter().filter(|e| e.key.as_deref() == Some("accion"));
        let sitios: Vec<_> = sitios.map(|e| (e.rect[0], e.rect[2])).collect();
        assert!(
            sitios.len() > 2 && sitios.iter().all(|x| *x == sitios[0]),
            "{sitios:?}"
        );
        assert!((sitios[0].1 - 32.0).abs() < 0.5, "{sitios:?}");
        // Y no pisan la columna de al lado.
        let fecha = todos.iter().filter(|e| e.key.as_deref() == Some("fecha"));
        let fin = fecha.map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
        let letras = todos
            .iter()
            .filter(|e| e.key.as_deref() == Some("lo-que-toca"));
        for e in letras {
            assert!(
                e.rect[0] >= fin && e.rect[0] + e.rect[2] <= sitios[0].0 + 32.5,
                "{:?}",
                e.rect
            );
        }
        // Lo que ocupa se sabe por su ficha, y no lo dice su catálogo.
        assert!(se_lee(&rt, "86 MB"), "a {ancho}: {:?}", textos(&rt));
    }
    // En estrecho también: el dibujo de bajar no decía si además lo instala.
    let rt = escena("programas-de-homebrew", 390.0);
    assert!(
        hay(&rt, "Descargar e instalar iina.io/IINA", true)
            && hay(&rt, "Abrir videolan.org/VLC", true),
        "{:?}",
        dichos(&rt)
    );
}

/// La columna mezclaba lo que hace el botón con lo que hay que saber, de cinco maneras, y era la pantalla que peor se entendía.
/// Una palabra por botón; el aviso, en su fila, entero y en los tres idiomas; y lo que no sirve aquí, al final.
#[test]
fn el_boton_de_un_programa_es_una_palabra_y_el_aviso_va_en_su_fila() {
    use undaload_idioma::Idioma;
    for (idioma, palabras, avisos) in [
        (
            Idioma::Espanol,
            ["Instalar", "Abrir"],
            [
                "No se instala solo",
                "Es para Intel",
                "Solo código",
                "Se baja en su web",
            ],
        ),
        (
            Idioma::Ingles,
            ["Install", "Open"],
            [
                "Doesn't install by itself",
                "It's for Intel",
                "Code only",
                "Get it from its website",
            ],
        ),
        (
            Idioma::Chino,
            ["安装", "打开"],
            ["不能自动安装", "Intel 版", "仅代码", "在它的网站下载"],
        ),
    ] {
        undaload_idioma::con(idioma, || {
            for ancho in [1512.0, 1120.0, 390.0] {
                let rt = escena_en(idioma, "programas-que-hacen", ancho);
                let todos = rt.elements();
                let botones: Vec<_> = todos
                    .iter()
                    .filter(|e| e.key.as_deref() == Some("lo-que-toca"))
                    .collect();
                let dentro: Vec<_> = todos
                    .iter()
                    .filter(|e| e.path.contains("/lo-que-toca/") && e.text.is_some())
                    .collect();
                // El apóstrofo puede ser el de imprenta.
                let dice = |e: &str, dicho: &str| e.replace('’', "'") == dicho;
                for dicho in palabras {
                    assert!(
                        dentro
                            .iter()
                            .any(|e| e.text.as_deref().is_some_and(|t| dice(t, dicho))),
                        "{idioma:?} a {ancho}, falta «{dicho}»"
                    );
                }
                for e in &dentro {
                    let lee = e.text.as_deref().unwrap_or_default();
                    assert!(palabras.iter().any(|p| dice(lee, p)), "{idioma:?}: «{lee}»");
                }
                // El aviso abre la segunda línea: si algo se corta, es lo de detrás.
                let lineas: Vec<String> = todos
                    .iter()
                    .filter(|e| e.path.contains("/abrir-ficha/"))
                    .filter_map(|e| {
                        Some(e.text.as_deref()?.replace('\u{a0}', " ").replace('’', "'"))
                    })
                    .collect();
                for aviso in avisos {
                    assert!(
                        lineas
                            .iter()
                            .any(|t| t.starts_with(&aviso.replace('’', "'"))),
                        "{idioma:?} a {ancho}, falta «{aviso}»: {lineas:?}"
                    );
                }
                let ultimo = rt.state.resultados.last();
                assert!(
                    ultimo.is_some_and(|r| r.hit.title.ends_with("Quilla")),
                    "el que no es para Mac va al final"
                );
                for e in dentro {
                    assert!(!e.text_cut, "{idioma:?} a {ancho}: {:?} cortado", e.text);
                }
                // Todos acaban en la misma raya, y ninguno pisa lo de al lado.
                let nombres = todos
                    .iter()
                    .filter(|e| e.key.as_deref() == Some("abrir-ficha"));
                let fin = nombres.map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
                for e in &botones {
                    let [x, _, w, h] = e.rect;
                    assert!(x >= fin - 0.5, "{idioma:?} a {ancho}: {:?}", e.rect);
                    assert!(w <= 74.5 && h <= 32.5, "{idioma:?} a {ancho}: {:?}", e.rect);
                    let derecha = botones[0].rect[0] + botones[0].rect[2];
                    assert!((x + w - derecha).abs() < 0.6, "{idioma:?} a {ancho}");
                }
            }
        });
    }
}

/// En estrecho, con el botón en letras, de lo que hace un programa quedaba «·…» o nada.
#[test]
fn en_estrecho_se_lee_que_hace_cada_programa() {
    let rt = escena("programas-que-hacen", 390.0);
    let todos = textos(&rt);
    for dicho in [
        // Homebrew lo describe todo en inglés: en español se dice de quién es.
        "Homebrew · 86 MB · iina.io",
        // Lo que hay que saber va delante, y de dónde es le deja el sitio.
        "Se baja en su web · escota.example",
        "Solo código · Graba la pantalla en Linux",
        "Es para Intel · Graba la pantalla",
        "No se instala solo · 41,9 MB",
        "GitHub · 41,9 MB · Un grabador",
    ] {
        assert!(
            todos
                .iter()
                .any(|t| t.replace('\u{a0}', " ").starts_with(dicho)),
            "falta «{dicho}»: {todos:?}"
        );
    }
}

/// Con varias copias queda aún menos sitio: un dato que no cabe no se deja a medias.
#[test]
fn en_estrecho_no_se_corta_un_dato_de_un_programa_con_copias() {
    let rt = escena("resultados-programa", 390.0);
    let todos = rt.elements();
    let cortados: Vec<_> = todos
        .iter()
        .filter(|e| e.path.contains("/abrir-ficha/") && e.text_cut)
        .filter_map(|e| e.text.as_deref())
        .filter(|t| t.contains("eD2k") || t.contains("MB"))
        .collect();
    assert!(cortados.is_empty(), "{cortados:?}");
}

/// De lo que no se puede comprobar, ni la fila ni la ficha ofrecen descargarlo.
#[test]
fn lo_que_no_se_puede_comprobar_lleva_a_su_web() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("programas-que-hacen", ancho);
        let suyo = rt.elements().into_iter().find(|e| {
            e.role == "button"
                && e.path.contains("/accion/")
                && e.label.as_deref().is_some_and(|l| l.ends_with("Escota"))
        });
        let dice = suyo.and_then(|e| e.label);
        assert_eq!(
            dice.as_deref(),
            Some("Abrir la web de escota.example/Escota")
        );
        let r = rt
            .state
            .resultados
            .iter()
            .find(|r| r.hit.title.ends_with("Escota"));
        let r = r.expect("está").clone();
        rt.state.abrir_ficha(&r);
        asentar(&mut rt);
        assert!(se_lee(&rt, "Abrir su web"), "{ancho}: {:?}", textos(&rt));
        assert!(
            se_lee(&rt, "Ahora mismo no publica un instalador"),
            "{ancho}"
        );
    }
}

/// De quien solo publica para Mac con Intel, «Descargar» daba un error que mandaba a su ficha.
#[test]
fn lo_que_solo_es_para_intel_se_descarga_desde_su_fila() {
    let mut rt = escena("programas-que-hacen", 1120.0);
    let suyo = rt.elements().into_iter().find(|e| {
        e.role == "button"
            && e.path.contains("/accion/")
            && e.label.as_deref().is_some_and(|l| l.ends_with("Boya"))
    });
    pulsar_con_el_raton(&mut rt, suyo.expect("el de Boya").rect);
    let pedidas: Vec<_> = rt.state.altas.keys().cloned().collect();
    assert!(
        pedidas
            .iter()
            .any(|c| c.ends_with("Boya-1.0-macos-x86_64.dmg")),
        "{pedidas:?}"
    );
}

/// Lo que publican los primeros llega con la lista delante: cambia la palabra de su botón y nada más.
#[test]
fn al_saberse_que_se_instala_cambia_el_boton_y_no_se_mueve_nada() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("programas-de-homebrew", ancho);
        let obs = |rt: &Runtime<State>| {
            let suyo = rt.elements().into_iter().find(|e| {
                e.role == "button"
                    && e.path.contains("/accion/")
                    && (e.label.as_deref()).is_some_and(|l| l.ends_with("obsproject/obs-studio"))
            });
            suyo.unwrap_or_else(|| panic!("a {ancho}, sin su botón"))
        };
        let resto = |rt: &Runtime<State>| -> Vec<_> {
            let todos = rt.elements().into_iter();
            todos
                .filter(|e| !e.path.contains("/accion/"))
                // Las portadas se componen en otro hilo y pueden llegar entre medias. Mientras las recorre su ola llevan
                // un punto transparente, que es lo que pide los fotogramas y no ocupa sitio.
                .filter(|e| !e.path.ends_with("/portada-propia/puntos/#0"))
                .map(|e| (e.path, e.text, e.rect))
                .collect()
        };
        assert!(
            obs(&rt)
                .label
                .is_some_and(|l| l.starts_with("Descargar obsproject"))
        );
        let antes = resto(&rt);
        let clave = rt
            .state
            .resultados
            .iter()
            .find(|r| {
                r.proyecto
                    .as_ref()
                    .is_some_and(|p| p.nombre == "obs-studio")
            })
            .expect("está")
            .clave();
        let version = undaload_sources::abierto::Version {
            etiqueta: "33.0.3".into(),
            fecha: None,
            archivos: vec![undaload_sources::abierto::Adjunto {
                nombre: "OBS-Studio-33.0.3-macOS-Apple.dmg".into(),
                url: "https://github.com/obsproject/obs-studio/releases/download/33.0.3/a.dmg"
                    .into(),
                tamano: Some(199 << 20),
                sha256: None,
                git: None,
            }],
        };
        rt.update(|s, _| crate::programas::de_paso::recibir(s, Some((clave, Some(version)))));
        asentar(&mut rt);
        assert!(
            obs(&rt)
                .label
                .is_some_and(|l| l.starts_with("Descargar e instalar")),
            "a {ancho}"
        );
        assert_eq!(resto(&rt), antes, "a {ancho}: se mueve algo");
    }
}

/// Con el programa ya puesto, su ficha decía «Instalar».
#[test]
fn de_un_programa_puesto_se_ofrece_abrirlo_y_actualizarlo_si_hay_otro() {
    for ancho in [1120.0, 390.0] {
        let al_dia = escena("programa-homebrew-puesto", ancho);
        assert!(se_lee(&al_dia, "Abrir") && se_lee(&al_dia, "Ya está en Aplicaciones"));
        assert!(!se_lee(&al_dia, "Actualizar") && !se_lee(&al_dia, "Descargar e instalar"));
        let otra = escena("programa-homebrew-otra", ancho);
        for dicho in ["Actualizar", "Abrir", "En Aplicaciones tienes la 3.0.21"] {
            assert!(se_lee(&otra, dicho), "a {ancho}, falta «{dicho}»");
        }
        assert!(se_lee(&otra, "12 o posterior"), "a {ancho}");
    }
}

/// De un modelo con veinte archivos se bajaba siempre el mismo, cupiera o no y sin lo que necesita al lado.
#[test]
fn de_un_modelo_se_dice_cual_conviene_a_este_mac_y_con_que_va() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("modelo-con-varios-tamanos", ancho);
        for dicho in [
            "Faro-8B-Q6_K.gguf · 2 archivos",
            "La que conviene en tu Mac. Más fiel al original, ocupa más",
        ] {
            assert!(
                se_lee(&rt, dicho),
                "a {ancho}, «{dicho}»: {:?}",
                textos(&rt)
            );
        }
        // Delante, lo que se baja; y del antiguo se avisa en su renglón.
        let lista = rt.elements().into_iter();
        let nombres: Vec<_> = lista
            .filter_map(|e| Some(e.key?.strip_prefix("adjunto-")?.to_owned()))
            .collect();
        assert_eq!(nombres[..2], ["Faro-8B-Q6_K.gguf", "mmproj-F16.gguf"]);
        let avisa = |e: &rune::ElementInfo| {
            e.path.contains("adjunto-") && e.label.as_deref().is_some_and(|l| l.contains("antiguo"))
        };
        let avisados: Vec<_> = rt.elements().into_iter().filter(avisa).collect();
        assert_eq!(avisados.len(), 1);
        assert!(avisados[0].path.contains("voces.pt"));
        // Con menos memoria conviene otro, y si no cabe ninguno se dice.
        for (gib, dicho) in [
            (8.0, "Faro-8B-Q2_K.gguf · 2 archivos"),
            (4.0, "Pide más memoria de la que tiene tu Mac"),
        ] {
            if let Some(equipo) = &mut rt.state.equipo {
                equipo.ram_gib = gib;
            }
            asentar(&mut rt);
            assert!(
                se_lee(&rt, dicho),
                "con {gib}, «{dicho}»: {:?}",
                textos(&rt)
            );
        }
    }
}

#[test]
fn un_modelo_en_partes_o_en_pareja_se_baja_entero_desde_su_ficha() {
    for ancho in [1120.0, 390.0] {
        let en_partes = escena("modelo-en-partes", ancho);
        for dicho in ["Completo · 5 archivos", "La que conviene en tu Mac"] {
            assert!(
                se_lee(&en_partes, dicho),
                "a {ancho}, «{dicho}»: {:?}",
                textos(&en_partes)
            );
        }
        // Antes pedía elegirlos uno a uno, y sus ajustes no salían.
        assert!(!se_lee(&en_partes, "elige cuál"), "a {ancho}");
        assert!(!se_lee(&en_partes, "config.json"), "a {ancho}");
        let pareja = escena("modelo-en-pareja", ancho);
        for dicho in [
            "faro_video_14B_high_noise-Q4_K_M.gguf · 2 archivos",
            "Van en pareja",
        ] {
            assert!(
                se_lee(&pareja, dicho),
                "a {ancho}, «{dicho}»: {:?}",
                textos(&pareja)
            );
        }
        assert!(!se_lee(&pareja, "Pide más memoria"), "a {ancho}");
        // Con el nombre tan largo, lo que ocupa quedaba detrás de unos puntos suspensivos; y la fila de la lista decía lo de
        // uno solo de los archivos.
        for (rt, ocupa) in [(&en_partes, "8,2"), (&pareja, "19,4")] {
            let cifras: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    let dicho = e.text.as_deref().unwrap_or_default();
                    dicho.contains(ocupa) && dicho.ends_with("GB")
                })
                .collect();
            let cuantas = if ancho > 1000.0 { 2 } else { 1 };
            assert!(
                cifras.len() >= cuantas,
                "a {ancho}, {ocupa}: {:?}",
                textos(rt)
            );
            assert!(cifras.iter().all(|e| !e.text_cut), "a {ancho}, {ocupa}");
        }
    }
}

/// Al no cortar el motivo de la recomendada se dejó de leer qué es el programa.
#[test]
fn de_la_recomendada_se_lee_tambien_que_es() {
    for ancho in [1512.0, 1120.0] {
        let rt = escena("programas", ancho);
        assert!(
            se_lee(&rt, "Recomendada: de su autor · Software libre para grabar"),
            "a {ancho}: {:?}",
            textos(&rt)
        );
    }
}

/// Para elegir una copia hacen falta su calidad y su idioma. En la 64, a 1120, de la que se descarga no se decía ninguna de
/// las dos, y cabían.
#[test]
fn de_una_copia_se_dice_todo_lo_que_cabe() {
    let rt = escena("resultados-nombres", 1120.0);
    for suyo in [
        "La que se descarga · Excelente · 4K",
        "Muy buena · 1080p · Castellano",
    ] {
        assert!(se_lee(&rt, suyo), "{suyo}: {:?}", textos(&rt));
    }
    // Y sin pasarse: ninguna se corta.
    let cortadas = rt.elements().into_iter().filter(|e| e.text_cut);
    let suyas: Vec<_> = cortadas
        .filter_map(|e| e.text)
        .filter(|t| t.contains(" · 1080p") || t.starts_with("La que se descarga"))
        .collect();
    assert!(suyas.is_empty(), "{suyas:?}");
}

/// Los críticos a ciegas: no se sabía que se instala desde ahí, y el motivo de la recomendada acababa en «G…».
#[test]
fn de_un_programa_se_dice_como_se_instala_y_su_motivo_no_se_corta() {
    for ancho in [1512.0, 1230.0, 1120.0] {
        let rt = escena("resultados-programa-ficha", ancho);
        let todos = rt.elements();
        let clave = |k: &str| todos.iter().any(|e| e.key.as_deref() == Some(k));
        assert!(clave("como-se-instala"), "a {ancho}");
        let motivo = todos
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Recomendada"))
            })
            .unwrap_or_else(|| panic!("sin recomendada a {ancho}"));
        let fila = motivo.path.rsplit_once('/').expect("su renglón").0;
        let renglon = todos.iter().find(|e| e.path == fila).expect("renglón").rect;
        for e in todos
            .iter()
            .filter(|e| e.path.starts_with(&format!("{fila}/")))
        {
            let en_la_primera = e.rect[1] < renglon[1] + 1.0;
            let cabe = e.rect[0] + e.rect[2] <= renglon[0] + renglon[2] + 1.0;
            assert!(!en_la_primera || cabe, "a {ancho}: {:?}", e.text);
        }
    }
    // Lo de Windows no se instala así.
    let rt = escena("resultados-programa-de-windows", 1120.0);
    let todos = rt.elements();
    assert!(
        !todos
            .iter()
            .any(|e| e.key.as_deref() == Some("como-se-instala"))
    );
}

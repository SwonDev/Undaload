use super::*;
use rune::{App, Env, Mods, PhysicalInput, Runtime};

fn escena(nombre: &str) -> Runtime<State> {
    let app = App::new(crate::app_spec_aislada());
    let mut rt = app.headless_runtime((1120.0, 900.0), Env::new(true, 1.0));
    let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == nombre);
    escena.expect("escena").1(&mut rt.state);
    asentar(&mut rt);
    rt
}

fn asentar(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        rt.frame(0.0);
        rt.settle_all();
    }
}

/// Dónde está el centro de la fila de una descarga.
fn centro(rt: &Runtime<State>, id: &str) -> (f32, f32) {
    let clave = format!("descarga-{id}");
    let elementos = rt.elements();
    let suya = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some(&clave))
        .unwrap_or_else(|| panic!("no está {id}"));
    let [x, y, w, h] = suya.rect;
    (x + w * 0.4, y + h * 0.5)
}

fn pulsar(rt: &mut Runtime<State>, id: &str, mods: Mods) {
    let (x, y) = centro(rt, id);
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    asentar(rt);
}

fn cuales(rt: &Runtime<State>) -> Vec<String> {
    let mut ids: Vec<String> = rt.state.elegidas.ids.iter().cloned().collect();
    ids.sort();
    ids
}

/// Pulsar sigue abriendo la ficha; con ⌘ y ⇧ se elige, y la que estaba abierta cuenta.
#[test]
fn se_elige_como_en_el_finder_y_pulsar_sigue_abriendo_la_ficha() {
    let mut rt = escena("cola-larga");
    pulsar(&mut rt, "a2", Mods::default());
    assert_eq!(rt.state.descarga_abierta.as_deref(), Some("a2"));
    assert!(!rt.state.elegidas.hay());
    pulsar(&mut rt, "a5", Mods::CMD);
    assert_eq!(cuales(&rt), ["a2", "a5"]);
    pulsar(&mut rt, "a5", Mods::CMD);
    assert_eq!(cuales(&rt), ["a2"]);
    // En pantalla van a2, a1, a5, a3, a7: del ancla a la pulsada.
    pulsar(&mut rt, "a5", Mods::CMD);
    pulsar(&mut rt, "a7", Mods::SHIFT);
    assert_eq!(cuales(&rt), ["a3", "a5", "a7"]);
    pulsar(&mut rt, "a1", Mods::default());
    assert!(!rt.state.elegidas.hay(), "pulsar otra sin nada las suelta");
    assert_eq!(rt.state.descarga_abierta.as_deref(), Some("a1"));
}

/// Pausar unas cuantas para solo esas, y la barra dice cuántas son.
#[test]
fn la_barra_pausa_solo_lo_elegido() {
    let mut rt = escena("elegidas");
    let dicho = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("3 elegidas"))
    };
    assert!(dicho(&rt));
    rt.click(Obra::Pausar.clave());
    asentar(&mut rt);
    let estado = |id: &str| {
        let filas = rt.state.filas();
        let f = filas.iter().find(|f| f.id == id).expect("está");
        f.estado
    };
    use undaload_engines::EstadoDescarga::{Descargando, EnCola, Pausada};
    assert_eq!(["a1", "a3", "a4"].map(estado), [Pausada; 3]);
    assert_eq!(
        ["a2", "a5", "a7"].map(estado),
        [Descargando, EnCola, EnCola]
    );
    assert_eq!(rt.state.cola, ["a5", "a7", "a8", "a6"]);
}

#[test]
fn se_arrastra_a_otro_puesto_y_las_elegidas_van_juntas() {
    let mut rt = escena("cola-larga");
    let llevar = |rt: &mut Runtime<State>, de: &str, a: &str, abajo: bool| {
        let (x, y) = centro(rt, de);
        let (_, hasta) = centro(rt, a);
        let hasta = hasta + if abajo { 14.0 } else { -14.0 };
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for paso in 1..=8 {
            rt.pointer_move(x, y + (hasta - y) * paso as f32 / 8.0);
            rt.frame(0.016);
        }
        assert!(rt.state.elegidas.hueco.is_some(), "se dice dónde cae");
        rt.pointer_up(x, hasta);
        asentar(rt);
    };
    llevar(&mut rt, "a8", "a3", false);
    assert_eq!(rt.state.cola, ["a5", "a8", "a3", "a7", "a4", "a6"]);
    assert!(rt.state.elegidas.hueco.is_none());
    llevar(&mut rt, "a5", "a7", true);
    assert_eq!(rt.state.cola, ["a8", "a3", "a7", "a5", "a4", "a6"]);
    // Se ven en ese orden, detrás de las que bajan.
    let vistas: Vec<String> = crate::vista::descargas::en_orden(&rt.state)
        .into_iter()
        .flat_map(|v| v.ids)
        .collect();
    assert_eq!(vistas, ["a2", "a1", "a8", "a3", "a7", "a5", "a4", "a6"]);
    pulsar(&mut rt, "a4", Mods::CMD);
    // Con la barra puesta la lista acaba antes: la última está más abajo.
    rt.update(|_, tx| tx.scroll_into_view_in("lista-descargas", "descarga-a6"));
    asentar(&mut rt);
    pulsar(&mut rt, "a6", Mods::CMD);
    assert_eq!(cuales(&rt), ["a4", "a6"]);
    llevar(&mut rt, "a6", "a8", false);
    assert_eq!(rt.state.cola, ["a4", "a6", "a8", "a3", "a7", "a5"]);
}

/// Una pieza de la fila de una descarga: su título o uno de sus botones.
fn pieza(rt: &Runtime<State>, id: &str, cual: impl Fn(&rune::ElementInfo) -> bool) -> [f32; 2] {
    let dentro = format!("descarga-{id}/");
    let elementos = rt.elements();
    let suya = elementos
        .iter()
        .find(|e| e.path.contains(&dentro) && cual(e))
        .unwrap_or_else(|| panic!("no está en {id}"));
    let [x, y, w, h] = suya.visible;
    [x + w * 0.5, y + h * 0.5]
}

fn es_titulo(e: &rune::ElementInfo) -> bool {
    e.key.as_deref() == Some("abrir-ficha")
}

/// Lleva el puntero apretado de un sitio a la mitad de abajo de una fila. Dice si por el camino se ha visto dónde caería.
fn arrastrar(rt: &mut Runtime<State>, [x, y]: [f32; 2], hasta: &str) -> bool {
    let (_, abajo) = centro(rt, hasta);
    let abajo = abajo + 14.0;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for paso in 1..=8 {
        rt.pointer_move(x, y + (abajo - y) * paso as f32 / 8.0);
        rt.frame(0.016);
    }
    let se_dice = rt.state.elegidas.hueco.is_some();
    rt.pointer_up(x, abajo);
    asentar(rt);
    se_dice
}

/// Quien arrastra coge por el nombre: el título lleva la fila igual que el resto, y con ella las demás elegidas.
#[test]
fn por_el_titulo_tambien_se_arrastra() {
    let mut rt = escena("cola-larga");
    let titulo = pieza(&rt, "a8", es_titulo);
    assert!(arrastrar(&mut rt, titulo, "a5"), "se dice dónde cae");
    assert_eq!(rt.state.cola, ["a5", "a8", "a3", "a7", "a4", "a6"]);
    assert!(rt.state.elegidas.hueco.is_none());
    assert_eq!(rt.state.descarga_abierta, None, "soltar no es pulsar");
    pulsar(&mut rt, "a3", Mods::CMD);
    pulsar(&mut rt, "a7", Mods::CMD);
    let titulo = pieza(&rt, "a7", es_titulo);
    assert!(arrastrar(&mut rt, titulo, "a5"));
    assert_eq!(rt.state.cola, ["a5", "a3", "a7", "a8", "a4", "a6"]);
    assert_eq!(cuales(&rt), ["a3", "a7"]);
}

/// Mientras se lleva, la fila se apaga donde está; el anillo sale donde se suelta, y en su sitio nuevo pasa por encima
/// de las que se apartan.
#[test]
fn la_que_se_lleva_se_apaga_y_el_anillo_sale_donde_cae() {
    let mut rt = escena("cola-larga");
    let luz = |rt: &Runtime<State>, id: &str| {
        let clave = format!("descarga-{id}");
        let elementos = rt.elements();
        let suya = elementos.iter().find(|e| e.key.as_deref() == Some(&clave));
        suya.expect("la fila").opacity
    };
    let ([x, y], (_, abajo)) = (pieza(&rt, "a8", es_titulo), centro(&rt, "a5"));
    let abajo = abajo + 14.0;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 20.0);
    rt.pointer_move(x, abajo);
    for _ in 0..40 {
        rt.frame(0.016);
    }
    assert!(luz(&rt, "a8") < 0.5, "{}", luz(&rt, "a8"));
    assert!(luz(&rt, "a7") > 0.9);
    rt.pointer_up(x, abajo);
    rt.frame(0.016);
    assert_eq!(rt.state.brillos.origen(), Some([x, abajo]));
    assert!(rt.state.mudanzas.borrow()["a8"].1.en_curso());
    assert!(!rt.state.mudanzas.borrow()["a7"].1.en_curso());
    asentar(&mut rt);
    assert!(luz(&rt, "a8") > 0.9, "suelta, vuelve a verse entera");
}

/// Al pasar de una mitad a otra de una fila, y de una fila a otra, la raya salta: nunca hay dos ni cruza el nombre.
#[test]
fn la_raya_que_dice_donde_cae_es_una_y_salta() {
    let mut rt = escena("cola-larga");
    let ([x, y], (_, hasta)) = (pieza(&rt, "a8", es_titulo), centro(&rt, "a5"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    let mut vistas = 0;
    for paso in 1..=60 {
        rt.pointer_move(x, y + (hasta - y) * paso as f32 / 60.0);
        rt.frame(0.016);
        let elementos = rt.elements();
        let rayas: Vec<_> = elementos
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("hueco")))
            .collect();
        assert!(rayas.len() <= 1, "paso {paso}: {} rayas", rayas.len());
        let Some(raya) = rayas.first() else { continue };
        vistas += 1;
        let medio = raya.rect[1] + raya.rect[3] * 0.5;
        for fila in elementos.iter().filter(|e| es_titulo(e)) {
            let [_, arriba, _, alto] = fila.rect;
            assert!(
                medio < arriba || medio > arriba + alto,
                "paso {paso}: cruza un nombre"
            );
        }
    }
    assert!(vistas > 40, "{vistas}");
    rt.pointer_up(x, hasta);
}

/// Pulsar el título de una que espera abre su ficha y deja ahí el teclado, y con ⌘ la elige.
#[test]
fn pulsar_el_titulo_de_una_que_espera_abre_su_ficha() {
    let mut rt = escena("cola-larga");
    let antes = rt.state.cola.clone();
    let toque = |rt: &mut Runtime<State>, mods: Mods| {
        let [x, y] = pieza(rt, "a3", es_titulo);
        rt.physical_input(PhysicalInput::Modifiers(mods));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        // La mano tiembla un poco: no llega a ser un arrastre.
        rt.pointer_move(x + 1.0, y + 1.0);
        rt.pointer_up(x + 1.0, y + 1.0);
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
        asentar(rt);
    };
    toque(&mut rt, Mods::default());
    assert_eq!(rt.state.descarga_abierta.as_deref(), Some("a3"));
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused).expect("foco");
    assert!(es_titulo(foco) && foco.path.contains("descarga-a3/"));
    toque(&mut rt, Mods::CMD);
    assert_eq!(cuales(&rt), ["a3"]);
    assert_eq!(rt.state.cola, antes);
}

/// Un botón de la fila no la lleva a ningún sitio.
#[test]
fn desde_un_boton_no_se_arrastra_la_fila() {
    let mut rt = escena("cola-larga");
    let antes = rt.state.cola.clone();
    let botones: Vec<[f32; 2]> = {
        let elementos = rt.elements();
        let suyos = elementos
            .iter()
            .filter(|e| e.path.contains("descarga-a8/") && e.role == "button" && !es_titulo(e));
        suyos
            .map(|e| [e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5])
            .collect()
    };
    assert!(botones.len() >= 4, "{}", botones.len());
    for boton in botones {
        assert!(!arrastrar(&mut rt, boton, "a5"));
        assert_eq!(rt.state.cola, antes);
        assert!(rt.state.dialogo.is_none());
    }
}

/// Al elegir sale la barra y la lista acaba antes: la última, que es la que se acaba de pulsar, no se queda detrás.
#[test]
fn la_que_se_elige_abajo_del_todo_sigue_a_la_vista() {
    let mut rt = escena("cola-larga");
    pulsar(&mut rt, "a6", Mods::CMD);
    assert_eq!(cuales(&rt), ["a6"]);
    let elementos = rt.elements();
    let con = |clave: &str| {
        let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
        suyo.unwrap_or_else(|| panic!("no está {clave}"))
    };
    let (fila, barra) = (con("descarga-a6"), con("barra-de-elegidas"));
    let alto = fila.visible[3];
    assert!((alto - fila.rect[3]).abs() < 0.5, "se ve entera: {alto}");
    assert!(
        fila.rect[1] + fila.rect[3] <= barra.rect[1],
        "la tapa la barra"
    );
}

/// Con el teclado: las flechas recorren, ⇧ estira, ⌥ cambia de puesto, ⌘A elige y Escape suelta.
#[test]
fn todo_se_hace_tambien_con_el_teclado() {
    let mut rt = escena("cola-larga");
    let tecla = |rt: &mut Runtime<State>, key: Key, mods: Mods| {
        rt.key(KeyEvent { key, mods });
        asentar(rt);
    };
    let delante = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let con_foco = elementos.iter().find(|e| e.focused).expect("foco");
        let camino = con_foco.path.clone();
        ["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"]
            .into_iter()
            .find(|id| camino.contains(&format!("descarga-{id}/")))
            .expect("en una fila")
    };
    rt.update(|_, tx| tx.focus_when_shown_in("renglon-a2", "abrir-ficha", true));
    asentar(&mut rt);
    tecla(&mut rt, Key::Down, Mods::default());
    tecla(&mut rt, Key::Down, Mods::default());
    assert_eq!(delante(&rt), "a5");
    tecla(&mut rt, Key::Down, Mods::SHIFT);
    assert_eq!(
        (delante(&rt), cuales(&rt)),
        ("a3", vec!["a3".into(), "a5".into()])
    );
    tecla(&mut rt, Key::Up, Mods::ALT);
    assert_eq!(rt.state.cola[..3], ["a3", "a5", "a7"]);
    assert_eq!(delante(&rt), "a3", "el foco va con ella");
    tecla(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(cuales(&rt).len(), 8);
    tecla(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.elegidas.hay());
    // Sin nada bajado no hay qué devolver: se pregunta.
    rt.update(|s, _| {
        let suya = s.transferencias.iter_mut().find(|t| t.infohash == "a3");
        suya.expect("en la lista").progreso = 0.0;
    });
    tecla(&mut rt, Key::Backspace, Mods::CMD);
    assert!(matches!(&rt.state.dialogo, Some(Dialogo::Quitar { id, .. }) if id == "a3"));
}

/// Lo que solo es de unas se dice antes de quitar.
#[test]
fn quitar_varias_dice_lo_que_no_pasa_igual_con_todas() {
    let rt = escena("quitar-varias");
    let Some(Dialogo::QuitarVarias {
        ids,
        propias,
        se_borran,
        bytes,
        ..
    }) = &rt.state.dialogo
    else {
        panic!("no pregunta");
    };
    assert_eq!((ids.len(), *propias, *se_borran), (8, 1, 1));
    let elegidas = elegidas(&rt.state);
    let todas: u64 = elegidas.iter().filter_map(|f| f.tamano).sum();
    assert_eq!(*bytes, todas, "el cuadro y la barra dicen lo mismo");
}

/// Las que esperan se arrastran, pero el asa no mueve sus botones ni les quita sitio.
#[test]
fn la_equis_cae_en_la_misma_columna_espere_o_no() {
    let rt = escena("cola-larga");
    let elementos = rt.elements();
    let equis: Vec<f32> = elementos
        .iter()
        // Las búsquedas recientes del lateral también se quitan.
        .filter(|e| e.path.contains("/descarga-"))
        .filter(|e| e.label.as_deref().is_some_and(|n| n.starts_with("Quitar ")))
        .map(|e| e.rect[0])
        .collect();
    assert!(equis.len() > 4, "{equis:?}");
    assert!(
        equis.iter().all(|x| (x - equis[0]).abs() < 0.5),
        "{equis:?}"
    );
}

/// En una lista larga se busca, y elegir todo elige lo que se ve.
#[test]
fn en_mil_se_busca_y_se_elige_lo_que_se_ve() {
    let mut rt = escena("mil-descargas-buscar");
    let vistas = crate::vista::descargas::en_orden(&rt.state).len();
    assert!(vistas > 0 && vistas < 30, "{vistas}");
    elegir_todas(&mut rt.state);
    assert_eq!(rt.state.elegidas.cuantas(), vistas);
    // Con pocas no hace falta el campo.
    let rt = escena("cola-larga");
    let campo = crate::vista::descargas::FILTRO;
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(campo))
    );
}

/// Con lo elegido se ofrece lo que vale para alguna y, lo que lleva archivos, solo si vale para todas.
#[test]
fn se_ofrece_lo_que_admiten() {
    let mut rt = escena("mil-descargas");
    let s = &mut rt.state;
    let de = |s: &State, estado| {
        let f = s.filas().into_iter().find(|f| f.estado == estado);
        f.expect("hay").id
    };
    use undaload_engines::EstadoDescarga::{Completada, Descargando, Pausada};
    let (baja, parada, lista) = (de(s, Descargando), de(s, Pausada), de(s, Completada));
    tocar(s, &baja, Toque::Suma);
    tocar(s, &parada, Toque::Suma);
    assert_eq!(
        opciones(s, &elegidas(s)),
        [
            Obra::Seguir,
            Obra::Pausar,
            Obra::Limitar,
            Obra::Finder,
            Obra::Quitar
        ]
    );
    // Vale para las dos, y pregunta una sola vez.
    hacer(s, Obra::Limitar, &mut rune::Tx::default());
    assert!(matches!(
        &s.dialogo,
        Some(Dialogo::Velocidad { cual: crate::velocidad::Cual::DeVarias(ids), .. }) if !ids.is_empty()
    ));
    s.dialogo = None;
    tocar(s, &lista, Toque::Sola);
    let hay = opciones(s, &elegidas(s));
    assert!(!hay.contains(&Obra::Limitar), "ya está entera: {hay:?}");
    assert!(hay.contains(&Obra::Enviar), "{hay:?}");
    tocar(s, &baja, Toque::Suma);
    let hay = opciones(s, &elegidas(s));
    assert!(!hay.contains(&Obra::Enviar), "{hay:?}");
}

/// Dos pulsaciones abren lo terminado y la ficha se queda como la dejó la primera; ⌘O hace lo mismo.
#[test]
fn dos_pulsaciones_abren_la_descarga() {
    let mut rt = escena("descargas-terminadas");
    for con_ficha in [false, true] {
        let id = rt
            .state
            .filas()
            .into_iter()
            .find(|f| {
                let hay = descarga::opciones(&rt.state, f);
                f.terminada() && descarga::ofrece(&hay, Que::Ver).is_some()
            })
            .expect("una que se pueda ver")
            .id;
        let abre = |s: &State| s.viendo.is_some() || s.por_abrir.is_some() || s.aviso.is_some();
        rt.state.aviso = None;
        let (x, y) = centro(&rt, &id);
        rt.pointer_move(x, y);
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.05);
        }
        let queda = (!con_ficha).then_some(&*id);
        assert_eq!(rt.state.descarga_abierta.as_deref(), queda);
        assert!(abre(&rt.state), "se ve, o dice por qué no");
        rt.state.por_abrir = None;
        rt.state.viendo = None;
        asentar(&mut rt);
    }
}

/// ⌘⌫ no pregunta por lo que «Deshacer» devuelve entero, y el teclado pasa a la siguiente. Lo demás se pregunta.
#[test]
fn suprimir_no_pregunta_por_lo_que_vuelve() {
    let mut rt = escena("descargas-terminadas");
    let renglones = crate::vista::descargas::en_orden(&rt.state);
    let vale = |s: &State, ids: &[String]| {
        let filas = s.filas();
        let mut suyas = filas.iter().filter(|f| ids.contains(&f.id));
        suyas.all(|f| vuelve(s, f))
    };
    let i = (0..renglones.len() - 1)
        .find(|i| vale(&rt.state, &renglones[*i].ids))
        .expect("una terminada");
    let clave = renglones[i].clave.clone();
    rt.update(move |_, tx| tx.focus_when_shown_in(clave, "abrir-ficha", true));
    asentar(&mut rt);
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::CMD,
    });
    rt.frame(0.02);
    assert!(rt.state.dialogo.is_none());
    asentar(&mut rt);
    let elementos = rt.elements();
    let con_foco = elementos.iter().find(|e| e.focused).expect("foco");
    let siguiente = format!("{}/", renglones[i + 1].clave);
    assert!(con_foco.path.contains(&siguiente), "{}", con_foco.path);
    drop(elementos);

    // Si entre lo elegido hay algo que no volvería, se pregunta por todo.
    let mut rt = escena("quitar-varias");
    rt.state.dialogo = None;
    rt.update(|s, tx| {
        let id = elegidas(s)[0].id.clone();
        quitar_lo_que_toca(s, &id, tx);
    });
    assert!(matches!(
        &rt.state.dialogo,
        Some(Dialogo::QuitarVarias { .. })
    ));
}

#[test]
fn lo_tirado_se_dice_por_su_nombre_y_se_puede_deshacer() {
    use crate::biblioteca::{Noticia, acciones::Vuelta, recibir};
    let mut s = State::default();
    let noticia = |apuntes| Noticia::Tiradas(vec!["a".into()], apuntes, Some("«Silo»".into()));
    recibir(&mut s, noticia(vec![7]));
    assert_eq!(s.aviso.as_ref().unwrap().texto, "«Silo» en la Papelera");
    let titulo = s.biblioteca.vueltas.last().map(Vuelta::titulo);
    assert_eq!(titulo.as_deref(), Some("Mover «Silo» a la Papelera"));
    recibir(&mut s, noticia(Vec::new()));
    let dicho = s.aviso.as_ref().unwrap();
    assert_eq!(
        dicho.texto,
        *runtime::SIN_ARCHIVO,
        "no había nada que tirar"
    );
}

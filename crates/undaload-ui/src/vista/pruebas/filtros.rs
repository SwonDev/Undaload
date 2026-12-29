//! Filtrar por lo que dice cada cabecera: con el ratón, con el teclado, en ancho y en estrecho.

use super::*;
use crate::criba::{Columna, Por};
use undaload_sources::SourceKind;

fn hay(rt: &Runtime<State>, clave: &str) -> bool {
    let elementos = rt.elements();
    let suyo = |e: &ElementInfo| e.key.as_deref() == Some(clave) && a_la_vista(e);
    elementos.iter().any(suyo)
}

fn pulsar(rt: &mut Runtime<State>, clave: &str) {
    rt.click(clave);
    asentar(rt);
}

/// La punta de una cabecera abre su hoja; lo que se marca se ve al momento, y la ficha de arriba lo quita.
#[test]
fn la_punta_de_la_cabecera_filtra_y_la_ficha_lo_quita() {
    let mut rt = escena("filtrar-por-fuente", 1440.0);
    rt.state.quitar_criba();
    rt.state.filtrando = None;
    asentar(&mut rt);
    let todos = rt.state.resultados.len();
    assert!(!hay(&rt, "panel-filtros") && !hay(&rt, "fichas-de-filtros"));
    pulsar(&mut rt, "filtrar-fuente");
    assert!(hay(&rt, "panel-filtros"));
    pulsar(&mut rt, "elegir-internetarchive");
    let suyos = rt.state.resultados.len();
    assert!(suyos > 0 && suyos < todos);
    assert!(hay(&rt, "panel-filtros"), "se pueden marcar varias");
    assert!(
        rt.state
            .resultados
            .iter()
            .all(|r| r.esta_en(SourceKind::InternetArchive))
    );
    pulsar(&mut rt, "cerrar-filtros");
    assert!(!hay(&rt, "panel-filtros"));
    pulsar(&mut rt, "filtro-fuente");
    assert_eq!(rt.state.resultados.len(), todos);
    assert!(!hay(&rt, "fichas-de-filtros"));
}

/// Cada columna ordena en los dos sentidos: con dos pulsaciones o desde su hoja.
#[test]
fn cada_columna_ordena_en_los_dos_sentidos() {
    use crate::state::Orden;
    let mut rt = escena("resultados-filtrados", 1440.0);
    for columna in Columna::TODAS {
        let nombre = crate::vista::filtros::nombre_de_columna(&rt.state, columna);
        let clave = format!("columna-{nombre}");
        pulsar(&mut rt, &clave);
        assert_eq!(rt.state.orden, columna.orden());
        pulsar(&mut rt, &clave);
        assert_eq!(rt.state.orden, columna.orden().al_reves());
        pulsar(&mut rt, columna.ancla());
        pulsar(&mut rt, &format!("orden-{}", columna.orden().id()));
        assert_eq!(rt.state.orden, columna.orden());
        pulsar(&mut rt, "cerrar-filtros");
    }
    for orden in Orden::TODOS {
        assert_eq!(orden.al_reves().al_reves(), orden);
        assert_eq!(orden.derecho(), orden.al_reves().derecho());
    }
}

/// Si un filtro no deja nada se dice cuál, y ahí mismo se quita. La cabecera sigue en su sitio.
#[test]
fn si_un_filtro_lo_esconde_todo_se_dice_cual_y_se_quita() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("filtros-sin-nada", ancho);
        assert!(rt.state.resultados.is_empty());
        assert!(hay(&rt, "filtro-tamano"), "a {ancho}");
        assert!(hay(&rt, "filtrar-todo"), "a {ancho}");
        let dichos = textos(&rt);
        assert!(
            dichos.iter().any(|t| t.starts_with("Nada con «Hasta")),
            "{dichos:?}"
        );
        // El agua queda por debajo del botón: el nivel es el de sus crestas más altas.
        let boton = donde(&rt, "quitar-el-que-estorba");
        let agua = crate::vista::buscar::mar(&rt.state).nivel() * 0.85;
        assert!(
            boton[1] + boton[3] <= ALTO - agua,
            "a {ancho}: {boton:?} y {agua}"
        );
        pulsar(&mut rt, "quitar-el-que-estorba");
        assert_eq!(rt.state.resultados.len(), rt.state.facetas.total);
    }
}

/// Sin columnas los órdenes se leen en fila, y elegir otra vez el que manda le da la vuelta. Metidos en un menú no se veía
/// por qué se podía ordenar.
#[test]
fn sin_columnas_los_ordenes_van_en_fila_y_en_los_dos_sentidos() {
    use crate::state::Orden;
    for (nombre, ancho) in [("resultados", 390.0), ("detalle", 1120.0)] {
        let mut rt = escena(nombre, ancho);
        assert!(!hay(&rt, "columna-Tamaño"), "{nombre} a {ancho}");
        assert!(!hay(&rt, "columna-orden"), "{nombre} a {ancho}: en un menú");
        for dicho in ["Ordenar", "Recomendados", "Fuente", "Tamaño", "Fecha"] {
            let elementos = rt.elements();
            let suyo = elementos
                .iter()
                .find(|e| e.path.contains("/columnas/") && e.text.as_deref() == Some(dicho));
            let suyo = suyo.unwrap_or_else(|| panic!("{nombre} a {ancho}: falta «{dicho}»"));
            assert!(!suyo.text_cut, "{nombre} a {ancho}: «{dicho}» se corta");
        }
        for esperado in [Orden::Tamano, Orden::TamanoMenor] {
            // La fila se desliza de lado.
            rt.update(|_, tx| tx.scroll_into_view("orden-Tamaño"));
            asentar(&mut rt);
            rt.click("orden-Tamaño");
            asentar(&mut rt);
            assert_eq!(rt.state.orden, esperado, "{nombre} a {ancho}");
        }
    }
}

/// Con la ficha al lado, la calidad, el tamaño y que la hay en castellano se leen enteros: por tres puntos, lo último se
/// quedaba fuera. Y a 390, la calidad, el tamaño y si baja rápido.
#[test]
fn en_las_filas_estrechas_no_falta_ningun_dato_de_los_que_deciden() {
    for (nombre, ancho, dichos) in [
        (
            "detalle",
            1120.0,
            ["1080p", " · 6,9 GB", " · 1 en castellano"],
        ),
        (
            "resultados",
            390.0,
            ["1080p", " · 6,9 GB", " · baja rápido"],
        ),
    ] {
        let rt = escena(nombre, ancho);
        let elementos = rt.elements();
        let caja = elementos
            .iter()
            .find(|e| e.path.contains("metropolis") && e.path.ends_with("/abrir-ficha/datos"))
            .expect("su renglón");
        let [x, y, w, _] = caja.rect;
        for dicho in dichos {
            let suyo = elementos.iter().find(|e| {
                e.path.starts_with(&format!("{}/", caja.path))
                    && e.text
                        .as_deref()
                        .is_some_and(|t| t.replace('\u{a0}', " ") == dicho)
            });
            let suyo = suyo.unwrap_or_else(|| panic!("{nombre} a {ancho}: falta «{dicho}»"));
            // Lo que no cabe pasa a un renglón que no se ve.
            assert!(
                (suyo.rect[1] - y).abs() < 2.0 && suyo.rect[0] + suyo.rect[2] <= x + w + 0.5,
                "{nombre} a {ancho}: «{dicho}» no entra, {:?} en {:?}",
                suyo.rect,
                caja.rect
            );
        }
    }
}

/// La punta se pulsa en más sitio del que ocupa. La hoja sigue acabando donde acaba su dibujo, y no más allá.
#[test]
fn la_hoja_de_una_columna_cuelga_de_su_punta() {
    for (nombre, columna) in [
        ("filtrar-por-calidad", "filtrar-calidad"),
        ("filtrar-por-fuente", "filtrar-fuente"),
        ("filtrar-por-tamano", "filtrar-tamano"),
    ] {
        let rt = escena(nombre, 1512.0);
        let [x, y, w, h] = donde(&rt, columna);
        let [px, py, pw, _] = donde(&rt, "panel-filtros");
        // Lo que se pulsa mide 24 puntos y la punta, 16: sobran cuatro por cada lado.
        assert!(
            (px + pw - (x + w - 4.0)).abs() < 1.0,
            "{nombre}: acaba en {}",
            px + pw
        );
        assert!(
            (py - (y + h + 6.0)).abs() < 1.0,
            "{nombre}: empieza en {py}"
        );
    }
}

/// En estrecho, para ganar un renglón, la cuenta se cortaba, los filtros puestos no se veían y las dos maneras de verlo
/// eran dos dibujos.
#[test]
fn en_estrecho_se_leen_la_cuenta_los_filtros_y_como_se_ve() {
    for nombre in [
        "obra-serie",
        "filtrar-por-fuente",
        "filtrar-por-tamano",
        "filtrar-por-todo",
    ] {
        let rt = escena(nombre, 390.0);
        let elementos = rt.elements();
        let cuenta = elementos
            .iter()
            .find(|e| e.path.contains("/resumen/") && e.text.is_some())
            .expect("hay cuenta");
        assert!(!cuenta.text_cut, "{nombre}: {:?}", cuenta.text);
        assert!(
            se_lee(&rt, "Por obra") && se_lee(&rt, "En lista"),
            "{nombre}"
        );
        if nombre != "obra-serie" {
            assert!(
                hay(&rt, "filtro-fuente") && hay(&rt, "filtro-tamano"),
                "{nombre}"
            );
            assert!(hay(&rt, "quitar-filtros"), "{nombre}");
        }
    }
}

/// Si al estrechar la ventana su columna deja de caber, la hoja sigue a la vista, entera y sin tapar el lateral.
#[test]
fn la_hoja_de_una_columna_que_no_cabe_pasa_al_boton() {
    for ancho in [1440.0, 1120.0, 390.0] {
        let rt = escena("filtrar-por-fuente", ancho);
        let panel = donde(&rt, "panel-filtros");
        assert!(
            a_la_vista(&con_clave(&rt, "panel-filtros").expect("está")),
            "a {ancho}"
        );
        let campo = donde(&rt, "buscar-fuente");
        let dentro = campo[0] >= panel[0] && campo[0] + campo[2] <= panel[0] + panel[2];
        assert!(dentro, "a {ancho}: {campo:?} en {panel:?}");
        // El lateral no se tapa.
        let suya = donde(&rt, "resumen");
        assert!(ancho < 720.0 || panel[0] >= suya[0], "a {ancho}: {panel:?}");
    }
}

/// Con un filtro, su ficha ya lo quita; «Quitar filtros» es para cuando hay varios. Las cifras caen al mismo borde.
#[test]
fn quitar_filtros_solo_sale_con_varios_y_las_cifras_van_al_borde() {
    let rt = escena("filtros-sin-nada", 1120.0);
    assert!(hay(&rt, "filtro-tamano") && !hay(&rt, "quitar-filtros"));
    // Estando sola mide lo que dice, y no el ancho de la lista.
    let sola = donde(&rt, "filtro-tamano")[2];
    assert!(sola < 200.0, "{sola}");
    assert!(hay(
        &escena("resultados-filtrados", 1120.0),
        "quitar-filtros"
    ));
    let rt = escena("filtrar-por-todo", 1120.0);
    let elementos = rt.elements();
    let panel = donde(&rt, "panel-filtros");
    let finales: Vec<f32> = elementos
        .iter()
        .filter(|e| e.path.contains("cuerpo-filtros"))
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| panel[0] + panel[2] - e.rect[0] - e.rect[2])
        .collect();
    assert!(finales.len() > 10, "{finales:?}");
    assert!(
        finales.iter().all(|f| (f - finales[0]).abs() < 1.0),
        "{finales:?}"
    );
}

/// Lo mismo sale en el apartado de cada fuente que lo da. Con su ficha abierta se marcaban todas, y es solo la que se ha
/// pulsado. Y pulsarla sin pasar antes el puntero por la lista también la fija.
#[test]
fn por_fuentes_se_marca_solo_la_fila_que_se_ha_abierto() {
    let marcadas = |rt: &Runtime<State>| -> Vec<String> {
        rt.elements()
            .iter()
            .filter(|e| e.role == "listitem" && e.fill != rune::Color::TRANSPARENT)
            .filter_map(|e| e.key.clone())
            .filter(|clave| clave.starts_with("obra-"))
            .collect()
    };
    let mut rt = escena("resultados-por-fuente", 1512.0);
    let suyas: Vec<String> = rt
        .state
        .grupos
        .iter()
        .filter(|g| g.clave.contains("2 dlc"))
        .map(crate::agrupar::clave_de_obra)
        .collect();
    assert_eq!(suyas.len(), 2, "{suyas:?}");
    assert_eq!(marcadas(&rt), Vec::<String>::new());
    if let Some(b) = &mut rt.state.busqueda {
        (b.asentada, b.sujeta) = (false, false);
    }
    rt.state.soltar_orden();
    asentar(&mut rt);
    assert!(
        rt.state
            .busqueda
            .as_ref()
            .is_some_and(|b| b.fijas.is_empty())
    );
    for suya in &suyas {
        let nombre = rt.elements().into_iter().find(|e| {
            e.key.as_deref() == Some("abrir-ficha") && e.path.contains(&format!("/{suya}/"))
        });
        let nombre = nombre.and_then(|e| e.label).expect("su nombre");
        let pulsar = rune::rune_a11y::Action::Click;
        let pulsada = rt.accessibility_action_by_role("button", &nombre, pulsar, None);
        assert!(matches!(pulsada, Ok(true)), "{nombre}: {pulsada:?}");
        asentar(&mut rt);
        assert_eq!(marcadas(&rt), std::slice::from_ref(suya));
        assert!(
            rt.state
                .busqueda
                .as_ref()
                .is_some_and(|b| !b.fijas.is_empty())
        );
    }
    // Abierta desde otro sitio, la de la fuente que dice la ficha.
    let r = rt.state.abierto.clone().expect("abierta");
    rt.state.abrir_ficha(&r);
    asentar(&mut rt);
    let de_su_fuente = |c: &String| c.contains(r.hit.source.id());
    assert_eq!(marcadas(&rt).len(), 1);
    assert!(marcadas(&rt).iter().all(de_su_fuente));
}

/// Todo lo de la hoja se alcanza con el teclado y dice lo que es.
#[test]
fn la_hoja_se_maneja_con_el_teclado_y_se_oye() {
    for nombre in [
        "filtrar-por-fuente",
        "filtrar-por-calidad",
        "filtrar-por-tamano",
        "filtrar-por-todo",
    ] {
        let rt = escena(nombre, 1120.0);
        let elementos = rt.elements();
        let casillas: Vec<&ElementInfo> = elementos
            .iter()
            .filter(|e| e.path.contains("panel-filtros"))
            .filter(|e| ["checkbox", "radio"].contains(&e.role))
            .collect();
        assert!(!casillas.is_empty(), "{nombre}");
        for c in casillas {
            assert!(c.focusable, "{nombre}: {:?}", c.key);
            assert!(
                c.label.as_deref().is_some_and(|l| !l.is_empty()),
                "{:?}",
                c.key
            );
        }
    }
}

/// Lo elegido es de esa búsqueda: con la siguiente se empieza de cero.
#[test]
fn la_siguiente_busqueda_no_hereda_los_filtros() {
    let mut rt = escena("resultados-filtrados", 1120.0);
    assert!(rt.state.criba().is_some_and(|c| c.lleva(Por::Fuente)));
    crate::runtime::repetir(&mut rt.state);
    assert!(rt.state.criba().is_some_and(|c| !c.puesta()));
}

/// La fila de un programa sin estrellas tiene más sitio que las demás: lo que cabe en él se lee.
#[test]
fn de_quien_es_un_programa_sin_estrellas_se_lee_con_la_ficha_al_lado() {
    let rt = escena("programa-homebrew", 1120.0);
    // Homebrew lo describe todo en inglés: en español no se enseña, y queda de quién es.
    let de_vlc = "Homebrew · videolan.org";
    assert!(se_lee(&rt, de_vlc), "{:?}", textos(&rt));
}

/// «Todo · Código abierto · De otras personas» es una sola tira, como las demás. Al hacerla de botones sueltos quedó más pequeña y
/// subió cuatro puntos todo lo de debajo.
#[test]
fn de_donde_sale_un_programa_se_elige_en_una_tira() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("programa-homebrew", ancho);
        let rt = if con_clave(&rt, "origenes").is_some() {
            rt
        } else {
            // En estrecho la ficha tapa la lista.
            escena("programas", ancho)
        };
        let origenes = con_clave(&rt, "origenes").expect("su tira").rect;
        let todos = rt.elements();
        let tramos = todos
            .iter()
            .filter(|e| e.path.contains("/origenes/"))
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("segment")));
        assert_eq!(tramos.count(), 3, "a {ancho}");
        // Los 28 de la tira y los 10 que la separan de lo que sigue.
        assert!((origenes[3] - 38.0).abs() < 0.5, "a {ancho}: {origenes:?}");
    }
}

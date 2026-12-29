//! La ficha entera: cómo se llega, por dónde se vuelve y qué se pasa de un resultado a otro sin cerrarla. Y que al llegar lo
//! que cuenta cada fuente nada de lo que se está mirando cambia de sitio.

use rune::Tx;

use super::*;

/// La primera obra de la lista y dónde está su fila.
fn primera_fila(rt: &Runtime<State>) -> String {
    let s = &rt.state;
    let linea = s
        .lineas
        .iter()
        .find(|l| matches!(l, crate::agrupar::Linea::Obra(_)))
        .expect("una obra");
    s.clave_de_linea(*linea)
}

fn pulsar_la_fila(rt: &mut Runtime<State>, fila: &str) {
    let [x, y, ancho, alto] = donde(rt, fila);
    pulsar_en(rt, x + ancho * 0.3, y + alto * 0.5);
}

fn entera(rt: &Runtime<State>) -> bool {
    con_clave(rt, "para-mirar").is_some() && con_clave(rt, "para-decidir").is_some()
}

fn al_lado(rt: &Runtime<State>) -> bool {
    con_clave(rt, "columna-detalle").is_some()
}

#[test]
fn del_lado_a_entera_y_al_volver_esta_donde_estaba() {
    let mut rt = escena("resultados", 1512.0);
    let fila = primera_fila(&rt);
    let antes = donde(&rt, &fila);
    pulsar_la_fila(&mut rt, &fila);
    asentar(&mut rt);
    assert!(al_lado(&rt) && !entera(&rt), "un clic la abre al lado");
    rt.click("ficha-entera");
    asentar(&mut rt);
    assert!(entera(&rt) && !al_lado(&rt));
    rt.click("cerrar-detalle");
    asentar(&mut rt);
    assert!(al_lado(&rt) && !entera(&rt), "vuelve a su lado");
    assert_eq!(rt.state.fila_activa.as_deref(), Some(fila.as_str()));
    assert!(
        (donde(&rt, &fila)[1] - antes[1]).abs() < 1.0,
        "la fila no se ha movido"
    );
}

#[test]
fn se_pasa_de_un_resultado_a_otro_sin_cerrarla_y_la_fila_va_con_ella() {
    let mut rt = escena("resultados", 1512.0);
    let fila = primera_fila(&rt);
    pulsar_la_fila(&mut rt, &fila);
    asentar(&mut rt);
    rt.click("ficha-entera");
    asentar(&mut rt);
    let una = rt.state.abierto.as_ref().expect("ficha").clave();
    rt.click("ficha-siguiente");
    asentar(&mut rt);
    let otra = rt.state.abierto.as_ref().expect("ficha").clave();
    assert!(entera(&rt) && una != otra);
    assert_ne!(rt.state.fila_activa.as_deref(), Some(fila.as_str()));
    rt.click("ficha-anterior");
    asentar(&mut rt);
    assert_eq!(rt.state.abierto.as_ref().expect("ficha").clave(), una);
    assert_eq!(rt.state.fila_activa.as_deref(), Some(fila.as_str()));
}

#[test]
fn atras_vuelve_de_la_entera_a_la_lista_si_no_estaba_a_su_lado() {
    let mut rt = escena("resultados", 1512.0);
    let r = rt.state.resultados[0].clone();
    rt.state.abrir_ficha(&r);
    rt.state.poner_entera(false);
    asentar(&mut rt);
    assert!(entera(&rt));
    let mut tx = Tx::default();
    assert!(crate::donde::pedir_atras(&mut rt.state, &mut tx));
    asentar(&mut rt);
    assert!(rt.state.abierto.is_none() && !entera(&rt) && !al_lado(&rt));
}

/// En estrecho ya ocupaba la pantalla: no hay nada que agrandar.
#[test]
fn donde_no_cabe_al_lado_no_se_ofrece() {
    let mut rt = escena("resultados", 390.0);
    let r = rt.state.resultados[0].clone();
    rt.state.abrir_ficha(&r);
    asentar(&mut rt);
    assert!(con_clave(&rt, "ficha-entera").is_none());
    assert!(con_clave(&rt, "ficha-siguiente").is_some());
    rt.click("cerrar-detalle");
    asentar(&mut rt);
    assert!(rt.state.abierto.is_none());
}

/// Lo que llega tarde no empuja lo que ya se veía.
#[test]
fn al_llegar_lo_de_su_fuente_nada_de_lo_de_arriba_se_mueve() {
    for ancho in [390.0, 1120.0, 1512.0] {
        for (antes, despues, piezas) in [
            (
                "resultado-github-llega",
                "resultado-github",
                ["un-vistazo", "cifras"].as_slice(),
            ),
            (
                "resultado-github-llega",
                "resultado-github-sin-capturas",
                &["cifras"],
            ),
            (
                "resultado-gutenberg-llega",
                "resultado-gutenberg",
                &["como-empieza", "cifras", "de-que-va"],
            ),
            ("resultado-civitai-llega", "resultado-civitai", &["cifras"]),
        ] {
            let (a, b) = (escena(antes, ancho), escena(despues, ancho));
            for pieza in piezas {
                if con_clave(&a, pieza).is_none() {
                    // Sin capturas se queda su dibujo, que no es una galería.
                    continue;
                }
                let (x, y) = (donde(&a, pieza), donde(&b, pieza));
                assert!(
                    (x[1] - y[1]).abs() < 1.0 && (x[3] - y[3]).abs() < 1.0,
                    "{ancho} {despues} «{pieza}»: {x:?} y {y:?}"
                );
            }
        }
    }
}

#[test]
fn las_palabras_que_activan_un_modelo_se_copian_de_una_en_una() {
    let rt = escena("resultado-civitai-entera", 1512.0);
    let claves: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.clone())
        .collect();
    assert!(claves.iter().filter(|k| k.starts_with("palabra-")).count() >= 4);
    assert!(claves.iter().any(|k| k == "versiones-del-modelo"));
}

/// Una vez para toda la ficha, y solo si algo está en otro idioma.
#[test]
fn traducir_sale_una_vez_y_solo_si_hace_falta() {
    let cuantos = |nombre: &str| {
        let rt = escena(nombre, 1512.0);
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some("traducir-la-ficha"))
            .count()
    };
    assert_eq!(cuantos("resultado-civitai-en-ingles"), 1);
    assert_eq!(cuantos("resultado-gutenberg-entera"), 1);
    assert_eq!(cuantos("resultado-civitai"), 0);
}

/// El idioma de un libro lo dice su catálogo: no sale del título, ni se dice dos veces. Y lo que escribe la app, en el idioma de
/// la persona.
#[test]
fn el_idioma_de_un_libro_no_se_achaca_a_su_titulo() {
    use undaload_idioma::Idioma as De;
    let dice = |de: De, nombre: &str| {
        undaload_idioma::con(de, || {
            let todos = escena(nombre, 1512.0).elements();
            todos
                .iter()
                .filter_map(|e| e.text.as_ref().map(ToString::to_string))
                .collect::<Vec<String>>()
        })
    };
    let cuantos = |textos: &[String], que: &str| textos.iter().filter(|t| *t == que).count();
    for (de, segun, idioma, ajena) in [
        (De::Espanol, "Según su título", "Idioma", "Project"),
        (De::Ingles, "From its title", "Language", "Proyecto"),
        (De::Chino, "据标题", "语言", "Proyecto"),
    ] {
        for nombre in ["resultado-gutenberg-entera", "resultado-audiolibro-entera"] {
            let textos = dice(de, nombre);
            assert_eq!(cuantos(&textos, segun), 0, "{nombre}: {segun}");
            assert_eq!(cuantos(&textos, idioma), 1, "{nombre}: {idioma}");
            let mal = format!("{ajena} Gutenberg");
            assert!(!textos.iter().any(|t| t.contains(&mal)), "{nombre}: {mal}");
        }
    }
    for (de, cifra) in [(De::Espanol, "4,5"), (De::Ingles, "4.5")] {
        let textos = dice(de, "resultado-civitai-entera");
        assert_eq!(cuantos(&textos, cifra), 1, "{cifra}");
    }
}

/// Ir a lo de un autor y volver deja la ficha abierta donde estaba.
#[test]
fn de_lo_de_un_autor_se_vuelve_a_la_misma_ficha() {
    let mut rt = escena("resultado-civitai-entera", 1512.0);
    let clave = rt.state.abierto.as_ref().expect("ficha").clave();
    rt.click("de-su-autor");
    asentar(&mut rt);
    assert!(rt.state.busqueda.is_none());
    assert!(rt.state.explorar.filtros.autor.is_some());
    let mut tx = Tx::default();
    assert!(crate::donde::pedir_atras(&mut rt.state, &mut tx));
    asentar(&mut rt);
    assert_eq!(
        rt.state
            .abierto
            .as_ref()
            .map(crate::state::Resultado::clave),
        Some(clave)
    );
    assert!(rt.state.ficha_entera());
}

/// En reposo, una ficha entera con doscientos ejemplos solo monta los que se ven.
#[test]
fn doscientos_ejemplos_no_montan_doscientas_imagenes() {
    let mut rt = escena("resultado-civitai-entera", 1512.0);
    let a = rt.state.explorar.ficha.as_mut().expect("modelo");
    if let crate::explorar::Contenido::Esta(f) = &mut a.contenido {
        let una = f.versiones[0].muestras[0].clone();
        f.versiones[0].muestras = vec![una; 200];
    }
    asentar(&mut rt);
    let montadas = rt
        .elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("en-fila-")))
        .count();
    assert!((2..40).contains(&montadas), "{montadas}");
}

/// Sin red no va a llegar nada: ni un hueco en blanco ni un botón apagado para siempre.
#[test]
fn si_no_va_a_llegar_nada_no_se_guarda_sitio() {
    let sin_nada = |s: &mut State| {
        s.sin_red = true;
        s.detalle_vistazo.clear();
    };
    let rt = escena_con("resultado-gutenberg", 1120.0, sin_nada);
    for pieza in ["como-empieza", "de-que-va"] {
        assert!(con_clave(&rt, pieza).is_none(), "{pieza}");
    }
    assert!(se_lee(&rt, "Descargar"));
    // Con ella, su sitio está desde el primer momento.
    let rt = escena("resultado-gutenberg-llega", 1120.0);
    for pieza in ["como-empieza", "de-que-va"] {
        assert!(con_clave(&rt, pieza).is_some(), "{pieza}");
    }
}

/// La búsqueda de Gutenberg no dice con qué permiso se publica un libro, y su ficha sí.
#[test]
fn la_licencia_que_dice_su_ficha_es_la_que_se_lee() {
    let rt = escena("resultado-gutenberg", 1512.0);
    assert!(
        se_lee(&rt, "Dominio público en Estados Unidos"),
        "{:?}",
        textos(&rt)
    );
    assert!(!se_lee(&rt, "Sin licencia declarada"));
}

/// Una imagen que no tiene la forma de su hueco sigue por los lados con sus colores; la que lo llena no los necesita.
#[test]
fn los_lados_de_una_imagen_no_se_quedan_vacios() {
    for nombre in [
        "resultado-civitai",
        "resultado-github",
        "resultado-github-entera",
    ] {
        for ancho in [390.0, 1512.0] {
            assert!(
                con_clave(&escena(nombre, ancho), "lados").is_some(),
                "{nombre} a {ancho}"
            );
        }
    }
    assert!(con_clave(&escena("resultado-github-sin-capturas", 1512.0), "lados").is_none());
}

/// «Cabe en tu…» no dice nada: de las cifras se lee todo, al lado, entera y con la letra grande.
#[test]
fn las_cifras_de_una_ficha_se_leen_enteras() {
    for nombre in [
        "resultado-civitai",
        "resultado-civitai-entera",
        "resultado-huggingface",
        "resultado-huggingface-entera",
        "resultado-github",
        "resultado-gutenberg",
        "resultado-gutenberg-entera",
        "resultado-audiolibro",
    ] {
        for (ancho, letra) in [(1512.0, 1.0), (1120.0, 1.0), (390.0, 1.0), (1512.0, 1.6)] {
            let mut rt = escena(nombre, ancho);
            rt.set_system_text_scale(letra);
            asentar(&mut rt);
            let suyas: Vec<ElementInfo> = rt
                .elements()
                .into_iter()
                .filter(|e| e.path.contains("/cifras") && e.text.is_some())
                .collect();
            assert!(!suyas.is_empty(), "{nombre} a {ancho}, letra {letra}");
            for c in suyas {
                assert!(
                    !c.text_cut,
                    "{nombre} a {ancho}, letra {letra}: {:?}",
                    c.text
                );
            }
        }
    }
    assert!(se_lee(
        &escena("resultado-huggingface", 1512.0),
        "Cabe en tu Mac"
    ));
}

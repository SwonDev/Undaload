//! Pulsar algo de lo que se habla lo enseña, desde donde sea, y al cerrarlo se vuelve a donde se estaba.

use super::*;
use crate::vista::lo_que_se_ve;
use crate::vista::pruebas::mano::en_todas;

/// Las filas y los nombres que llevan a una ficha de Buscar.
fn lleva_a_su_ficha(clave: &str) -> bool {
    if clave.starts_with("propuesta-accion-") {
        return false;
    }
    ["visto-", "propuesta-", "a-bajar-"]
        .iter()
        .any(|p| clave.starts_with(p))
        || clave == "abrir-novedad"
        || clave.ends_with("-ver")
            && ["elegida-", "consejo-"]
                .iter()
                .any(|p| clave.starts_with(p))
}

/// Al llegar los juegos, lo de debajo saltaba más de media ventana: el hueco medía menos que la tarjeta.
#[test]
fn el_hueco_de_un_juego_mide_lo_que_su_tarjeta() {
    let alto = |nombre: &str, ancho: f32, empieza: &str| {
        let rt = escena(nombre, ancho);
        let todos = rt.elements();
        let suyo = todos
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(empieza)));
        suyo.unwrap_or_else(|| panic!("no sale en «{nombre}»")).rect[3]
    };
    for ancho in [1512.0, 1120.0, 390.0] {
        let hueco = alto("juegos-cargando", ancho, "por-llegar-0");
        let tarjeta = alto("juegos", ancho, "juego-");
        assert!(
            (hueco - tarjeta).abs() <= 1.0,
            "a {ancho}: {hueco} y {tarjeta}"
        );
    }
}

/// En una conversación de otro día ya no hay búsqueda detrás: en ancho se acababa en la portada, sin ficha.
#[test]
fn lo_que_se_pulsa_en_la_conversacion_abre_su_ficha() {
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        // Casi ninguna escena enseña filas de estas: se mira una vez y no en los tres anchos.
        let alguna = |rt: &Runtime<State>| {
            let claves = rt.elements().into_iter().filter_map(|e| e.key.clone());
            claves.into_iter().any(|k| lleva_a_su_ficha(&k))
        };
        if !alguna(&escena(nombre, 1120.0)) {
            return fallos;
        }
        for ancho in [1440.0, 1120.0, 390.0] {
            for olvidada in [false, true] {
                let abrir = || {
                    let mut rt = escena(nombre, ancho);
                    if olvidada {
                        rt.state.busqueda = None;
                        rt.state.resultados.clear();
                        rt.state.reagrupar();
                        asentar(&mut rt);
                    }
                    rt
                };
                let rt = abrir();
                // En la Biblioteca «visto-3» es la casilla de un episodio.
                let toca = matches!(rt.state.pantalla, Pantalla::Asistente | Pantalla::Descargas);
                if !toca || rt.state.dialogo.is_some() || crate::vista::tapada(&rt.state) {
                    continue;
                }
                let claves: Vec<String> = rt
                    .elements()
                    .into_iter()
                    .filter(a_la_vista)
                    // Las que asoman a medias no se pueden pulsar sin desplazar.
                    .filter(|e| e.visible[2] > e.rect[2] - 1.0 && e.visible[3] > e.rect[3] - 1.0)
                    .filter_map(|e| e.key.clone())
                    .filter(|k| lleva_a_su_ficha(k))
                    .take(4)
                    .collect();
                // El título y el resto de la fila son dos sitios donde pulsar, y tienen que hacer lo mismo.
                let sitios = claves
                    .iter()
                    .flat_map(|c| [(c, "en el título", 90.0), (c, "en medio", f32::NAN)]);
                for (clave, sitio, x) in sitios {
                    let mut rt = abrir();
                    let de = rt.state.pantalla;
                    let Some(suya) = con_clave(&rt, clave) else {
                        fallos.push(format!(
                            "{nombre} a {ancho}, olvidada {olvidada}: «{clave}» se veía y ya no está"
                        ));
                        continue;
                    };
                    let [izquierda, arriba, ancha, alta] = suya.rect;
                    let x = if x.is_nan() { ancha * 0.5 } else { x };
                    pulsar_en(&mut rt, izquierda + x, arriba + alta * 0.5);
                    asentar(&mut rt);
                    let caso =
                        format!("{nombre} a {ancho:.0}, olvidada={olvidada}, «{clave}» {sitio}");
                    if con_clave(&rt, "detalle").is_none() {
                        fallos.push(format!("{caso}: no se ve su ficha"));
                        continue;
                    }
                    let al_lado = con_clave(&rt, "columna-detalle").is_some();
                    if ancho >= 980.0 && (rt.state.pantalla != de || !al_lado) {
                        fallos.push(format!("{caso}: con sitio, no se abre al lado"));
                        continue;
                    }
                    rt.click("cerrar-detalle");
                    asentar(&mut rt);
                    if rt.state.pantalla != de || rt.state.abierto.is_some() {
                        fallos.push(format!("{caso}: al cerrarla no se vuelve"));
                    }
                }
            }
        }
        fallos
    });
}

/// La ficha abierta desde otra sección no se queda esperando en Buscar.
#[test]
fn al_irse_de_una_ficha_suelta_buscar_vuelve_a_su_portada() {
    let mut rt = escena("asistente-es-esta", 1120.0);
    let r = rt.state.mensajes.last().expect("mensaje").resultados[0].clone();
    rt.state.busqueda = None;
    // Una sección que no la enseña.
    rt.state.ir_a(Pantalla::Fuentes);
    asentar(&mut rt);
    rt.state.abrir_ficha(&r);
    asentar(&mut rt);
    assert!(con_clave(&rt, "detalle").is_some() && rt.state.ficha_sola());
    rt.state.ir_a(Pantalla::Descargas);
    asentar(&mut rt);
    rt.state.ir_a(Pantalla::Buscar);
    asentar(&mut rt);
    assert!(rt.state.abierto.is_none() && con_clave(&rt, "detalle").is_none());
}

/// Las de la conversación y las novedades, donde caben al lado.
const AL_LADO: [(&str, &str, &str); 3] = [
    ("asistente-es-esta", "elegida-1-ver", "charla"),
    ("asistente-es-esta-otras", "propuesta-", "charla"),
    ("descargas-series", "novedad-", "lista-descargas"),
];

/// La primera a la vista cuya clave empieza así.
fn la_primera(rt: &Runtime<State>, empieza: &str) -> String {
    let suya = rt
        .elements()
        .into_iter()
        .filter(a_la_vista)
        .filter_map(|e| e.key.clone())
        .find(|k| k.starts_with(empieza));
    suya.unwrap_or_else(|| panic!("no hay ninguna «{empieza}»"))
}

/// Pulsa en medio de ella y espera a que se abra.
fn pulsar_la_fila(rt: &mut Runtime<State>, clave: &str) {
    let [x, y, ancha, alta] = donde(rt, clave);
    pulsar_en(rt, x + ancha * 0.5, y + alta * 0.5);
    asentar(rt);
}

/// ¿Está el teclado en esa fila, o en algo de ella?
fn tiene_el_teclado(rt: &Runtime<State>, clave: &str) -> bool {
    let [_, y, _, alta] = donde(rt, clave);
    let suyo = rt.elements().into_iter().find(|e| e.focused);
    suyo.is_some_and(|e| {
        let medio = e.rect[1] + e.rect[3] * 0.5;
        e.path.contains("panel-vivo/") && (y..=y + alta).contains(&medio)
    })
}

/// Se lee sin perder la lista ni la conversación, y al cerrarla el teclado sigue en la fila de la que se vino.
#[test]
fn la_ficha_al_lado_se_cierra_con_escape_y_el_teclado_vuelve_a_su_fila() {
    for (nombre, fila, lista) in AL_LADO {
        for ancho in [1120.0, 1440.0] {
            let caso = format!("{nombre} a {ancho:.0}");
            let mut rt = escena(nombre, ancho);
            let clave = la_primera(&rt, fila);
            let de = rt.state.pantalla;
            pulsar_la_fila(&mut rt, &clave);
            assert!(con_clave(&rt, "detalle").is_some(), "{caso}: no se abre");
            assert_eq!(rt.state.pantalla, de, "{caso}: se sale de donde estaba");
            assert!(con_clave(&rt, lista).is_some(), "{caso}: tapa lo demás");
            // Lo que se ha pulsado sigue a la vista, y entero dentro de lo que deja la ficha.
            let [x, _, ancha, _] = donde(&rt, &clave);
            let ficha = donde(&rt, "columna-detalle");
            assert!(
                x + ancha <= ficha[0] + 13.0,
                "{caso}: se mete bajo la ficha"
            );
            rt.key(rune::KeyEvent::from(rune::Key::Escape));
            asentar(&mut rt);
            assert!(con_clave(&rt, "detalle").is_none(), "{caso}: no se cierra");
            assert_eq!(rt.state.pantalla, de, "{caso}");
            assert!(
                tiene_el_teclado(&rt, &clave),
                "{caso}: el teclado no vuelve"
            );
        }
    }
}

/// Lo que hace el asistente se para con Escape, pero lo que se tiene delante es la ficha: primero se cierra ella.
#[test]
fn con_la_ficha_delante_escape_no_para_al_asistente() {
    let mut rt = escena("asistente-ficha-al-lado", 1120.0);
    rt.click("borrador");
    asentar(&mut rt);
    rt.key(rune::KeyEvent::from(rune::Key::Escape));
    asentar(&mut rt);
    assert!(rt.state.ficha().is_none() && con_clave(&rt, "detalle").is_none());
    assert_eq!(rt.state.pantalla, Pantalla::Asistente);
}

/// Lo que piensa se para con el botón o con Escape. El botón sale al rato, y al salir no mueve nada.
#[test]
fn parar_lo_que_piensa_sale_sin_mover_nada_y_no_toca_lo_escrito() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-pensando", ancho);
        rt.update(|s, _| {
            s.borrador = rune::TextEdit::new("lo que escribía mientras tanto");
            crate::hueco::muestra_pensando(s, false);
        });
        asentar(&mut rt);
        assert!(con_clave(&rt, "parar-al-asistente").is_none(), "{ancho}");
        let sitios = |rt: &Runtime<State>| {
            ["caja-redactor", "borrador", "pensando"].map(|clave| donde(rt, clave))
        };
        let antes = sitios(&rt);
        rt.update(|s, _| crate::hueco::muestra_pensando(s, true));
        asentar(&mut rt);
        assert_eq!(sitios(&rt), antes, "{ancho}: se mueve");

        rt.click("parar-al-asistente");
        asentar(&mut rt);
        assert!(!rt.state.pensando && se_lee(&rt, "Parado"), "{ancho}");
        assert!(con_clave(&rt, "volver-a-preguntar-0").is_some(), "{ancho}");
        assert_eq!(rt.state.borrador.text, "lo que escribía mientras tanto");

        // Con el teclado en el cuadro. Con un menú delante, Escape es suyo.
        rt.update(|s, _| crate::hueco::muestra_pensando(s, true));
        asentar(&mut rt);
        rt.click("borrador");
        asentar(&mut rt);
        rt.update(|s, _| {
            crate::menus::de_muestra(s, crate::menus::Sobre::Elegidas, [200.0, 200.0], &[]);
        });
        asentar(&mut rt);
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        asentar(&mut rt);
        assert!(rt.state.pensando, "{ancho}: la tecla es del menú");
        rt.update(|s, _| s.menus = crate::menus::Menus::default());
        asentar(&mut rt);
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        asentar(&mut rt);
        assert!(!rt.state.pensando, "{ancho}");
        assert_eq!(rt.state.borrador.text, "lo que escribía mientras tanto");
    }
}

/// Cada sección tiene la suya: ni la de la conversación sale en Buscar, ni al revés, y al volver sigue abierta.
#[test]
fn la_ficha_de_la_conversacion_no_sale_en_otra_seccion() {
    let mut rt = escena("asistente-ficha-al-lado", 1120.0);
    assert!(con_clave(&rt, "detalle").is_some());
    for otra in [Pantalla::Buscar, Pantalla::Descargas] {
        rt.state.ir_a(otra);
        asentar(&mut rt);
        assert!(con_clave(&rt, "detalle").is_none(), "{otra:?}");
        rt.state.ir_a(Pantalla::Asistente);
        asentar(&mut rt);
        assert!(con_clave(&rt, "detalle").is_some(), "de vuelta de {otra:?}");
    }
    // Es de esa conversación: con otra delante no pinta nada.
    crate::runtime::empezar_de_nuevo(&mut rt.state);
    asentar(&mut rt);
    assert!(rt.state.abierto.is_none() && con_clave(&rt, "detalle").is_none());
}

/// Al estrechar la ventana la ficha se queda con el panel, y se vuelve a la conversación.
#[test]
fn si_deja_de_caber_la_ficha_ocupa_el_panel_y_se_vuelve_a_la_conversacion() {
    for ancho in [900.0, 390.0] {
        let mut rt = escena("asistente-ficha-al-lado", ancho);
        assert!(con_clave(&rt, "detalle").is_some() && con_clave(&rt, "charla").is_none());
        assert_eq!(rt.state.pantalla, Pantalla::Asistente);
        rt.click("cerrar-detalle");
        asentar(&mut rt);
        assert!(con_clave(&rt, "detalle").is_none() && con_clave(&rt, "charla").is_some());
    }
}

/// El agua de la conversación no pasa por detrás de los datos de la ficha.
#[test]
fn el_agua_acaba_donde_empieza_la_ficha() {
    for ancho in [1120.0, 1440.0] {
        let rt = escena("asistente-ficha-al-lado", ancho);
        let [x, _, ancha, _] = donde(&rt, "agua");
        let ficha = donde(&rt, "columna-detalle");
        assert!(ancha > 100.0, "sigue habiendo agua: {ancha}");
        assert!(x + ancha <= ficha[0] + 1.0, "{} y {}", x + ancha, ficha[0]);
    }
}

/// Una novedad mirada se queda hasta salir de Descargas: si se fuera al pulsarla, la lista daría un salto.
#[test]
fn la_novedad_que_se_mira_se_queda_hasta_salir_de_descargas() {
    let mut rt = escena("descargas-series", 1120.0);
    let clave = la_primera(&rt, "novedad-");
    let antes = donde(&rt, &clave);
    pulsar_la_fila(&mut rt, &clave);
    let despues = donde(&rt, &clave);
    assert!((antes[1] - despues[1]).abs() < 1.0, "{antes:?} {despues:?}");
    assert_eq!(rt.state.novedades.len(), 2);
    // Con la ficha de una descarga, la del resultado se va.
    let id = rt.state.transferencias[0].infohash.clone();
    crate::runtime::mirar(&mut rt.state, Some(id));
    assert!(rt.state.abierto.is_none());
    rt.state.ir_a(Pantalla::Buscar);
    assert_eq!(rt.state.novedades.len(), 1);
}

/// La primera tarjeta de esas que se ve entera por arriba, y dónde está.
fn la_que_se_ve(rt: &Runtime<State>, empieza: &str) -> (String, [f32; 4]) {
    let elementos = rt.elements();
    let suya = elementos.iter().find(|e| {
        let cual = e.key.as_deref().and_then(|k| k.strip_prefix(empieza));
        cual.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            && (112.0..480.0).contains(&e.rect[1])
    });
    let suya = suya.unwrap_or_else(|| panic!("no se ve ninguna «{empieza}»"));
    (suya.key.clone().unwrap_or_default(), suya.rect)
}

/// La portada es lo que más llama: lleva al mismo sitio que su título.
#[test]
fn las_portadas_del_asistente_tambien_se_pulsan() {
    for ancho in [1120.0, 390.0] {
        for (nombre, empieza) in [
            ("asistente-es-esta", "elegida-"),
            ("asistente-consejo", "consejo-1-"),
        ] {
            let mut rt = escena(nombre, ancho);
            let (clave, [x, y, ..]) = la_que_se_ve(&rt, empieza);
            pulsar_en(&mut rt, x + 40.0, y + 60.0);
            asentar(&mut rt);
            assert!(
                con_clave(&rt, "detalle").is_some(),
                "{nombre} a {ancho}: {clave}, pulsada en {y}"
            );
        }
    }
}

/// Al abrirse la ficha la conversación se estrecha y sus tarjetas crecen. Con la charla al final, la pulsada se iba por
/// debajo de la cabecera y se perdía su nombre.
#[test]
fn la_tarjeta_que_se_pulsa_por_su_portada_no_se_pierde_de_vista() {
    let mut rt = escena("asistente-consejo", 1120.0);
    let correr = |rt: &mut Runtime<State>| {
        for _ in 0..30 {
            rt.frame(0.05);
        }
    };
    correr(&mut rt);
    rt.update(|_, tx| tx.scroll_to_bottom("charla"));
    correr(&mut rt);
    let (clave, [x, y, ..]) = la_que_se_ve(&rt, "consejo-1-");
    pulsar_en(&mut rt, x + 40.0, y + 60.0);
    // Sin `asentar`: lleva también la charla a su final, y en la app nadie lo hace.
    correr(&mut rt);
    assert!(con_clave(&rt, "detalle").is_some(), "abre su ficha");
    let [_, nombre, ..] = donde(&rt, &format!("{clave}-ver"));
    assert!(
        (100.0..560.0).contains(&nombre),
        "{clave}: estaba en {y} y su nombre queda en {nombre}"
    );
}

/// Desde el menú de la fila es lo mismo que pulsarla.
#[test]
fn ver_su_ficha_en_el_menu_tambien_la_ensena() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-es-esta", ancho);
        let r = rt.state.mensajes.last().expect("mensaje").resultados[0].clone();
        let sobre = crate::menus::Sobre::Resultado(Box::new(r), None);
        rt.update(move |s, tx| crate::menus::hacer(s, &sobre, "ficha", tx));
        asentar(&mut rt);
        assert_eq!(rt.state.pantalla, Pantalla::Asistente);
        assert!(con_clave(&rt, "detalle").is_some(), "a {ancho}");
    }
}

/// Toda ficha se cierra con Escape y, si ocupa el panel, también con ⌘[: se vuelve a su lista. La que se agrandó desde el lado
/// de la lista vuelve primero a ese lado, y otro Escape la cierra.
#[test]
fn de_toda_ficha_se_sale_con_escape_y_con_atras() {
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let abierta = con_clave(&rt, "cerrar-detalle").is_some();
            // Con una lista desplegada, lo que se cierra es ella.
            let desplegada = rt.state.selectores.abierto.is_some();
            let tapada = rt.state.dialogo.is_some() || crate::vista::tapada(&rt.state);
            if !abierta || desplegada || tapada {
                continue;
            }
            let sola = rt.state.donde.con_la_ficha_sola();
            for atras in [false, true] {
                if atras && !sola {
                    continue;
                }
                let mut rt = escena(nombre, ancho);
                let como = if atras { "⌘[" } else { "Escape" };
                if con_clave(&rt, "columna-detalle").is_none()
                    && rt.state.entera_desde == Some(true)
                    && rt.state.cabe_al_lado.get()
                {
                    if atras {
                        rt.update(|s, tx| {
                            crate::donde::pedir_atras(s, tx);
                        });
                    } else {
                        rt.key(KeyEvent::from(Key::Escape));
                    }
                    asentar(&mut rt);
                    if rt.state.ficha_entera() || con_clave(&rt, "columna-detalle").is_none() {
                        fallos.push(format!(
                            "{nombre} a {ancho:.0}: {como} no la devuelve a su lado"
                        ));
                        continue;
                    }
                    // Al lado de su lista, ⌘[ ya es ir a donde se estaba antes.
                    if atras {
                        continue;
                    }
                }
                let antes = lo_que_se_ve(&rt);
                if atras {
                    rt.update(|s, tx| {
                        crate::donde::pedir_atras(s, tx);
                    });
                } else {
                    rt.key(KeyEvent::from(Key::Escape));
                }
                asentar(&mut rt);
                if con_clave(&rt, "cerrar-detalle").is_some() || lo_que_se_ve(&rt) == antes {
                    fallos.push(format!("{nombre} a {ancho:.0}: {como} no la cierra"));
                }
            }
        }
        fallos
    });
}

/// Con algo delante, ir a otra sección lo aparta: si no, cambia por debajo y no se ve.
#[test]
fn ir_a_otra_seccion_quita_lo_que_la_tapa() {
    for nombre in ["visor-comic", "libro-letra", "visor-imagen", "lectura-pdf"] {
        let mut rt = escena(nombre, 1120.0);
        assert!(crate::vista::tapada(&rt.state), "{nombre}");
        rt.state.ir_a(Pantalla::Ajustes);
        assert!(!crate::vista::tapada(&rt.state), "{nombre}");
    }
    let mut rt = escena("reproductor", 1120.0);
    rt.update(crate::ordenes::ir_al_buscador);
    asentar(&mut rt);
    assert!(!crate::vista::tapada(&rt.state) && rt.state.pantalla == Pantalla::Buscar);
}

/// La respuesta se ve aunque se estuviera mirando la lista de las guardadas, y lo que se escribía sigue ahí.
#[test]
fn lo_que_se_pregunta_desde_otro_sitio_se_ve() {
    let mut rt = escena("asistente-es-esta", 1120.0);
    rt.state.conversaciones.a_la_vista = true;
    rt.state.borrador = rune::TextEdit::new("Y otro de cartas");
    rt.state.pantalla = Pantalla::Descargas;
    rt.update(|s, _| crate::runtime::preguntar_esto(s, "nosferatu"));
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Asistente);
    assert!(!rt.state.conversaciones.a_la_vista);
    assert_eq!(rt.state.borrador.text, "Y otro de cartas");
}

/// Pulsar una serie con algo nuevo lleva a ello, aunque ya se esté en Descargas y quede más abajo.
#[test]
fn una_serie_con_algo_nuevo_lleva_a_su_novedad() {
    for lejos in [false, true] {
        let mut rt = escena("descargas-series", 1120.0);
        if lejos {
            rt.state.ir_a(Pantalla::Fuentes);
            asentar(&mut rt);
        }
        rt.update(|s, _| crate::novedades::ensenar(s, "Silo"));
        asentar(&mut rt);
        asentar(&mut rt);
        let cual = rt
            .state
            .novedades
            .iter()
            .find(|r| r.hit.title.starts_with("Silo"));
        let clave = format!("novedad-{}", cual.expect("hay una de Silo").clave());
        let suya = con_clave(&rt, &clave).expect("está puesta");
        assert!(
            suya.visible[3] > suya.rect[3] - 1.0,
            "lejos {lejos}: no se ve entera: {:?} de {:?}",
            suya.visible,
            suya.rect
        );
        assert!(tiene_el_teclado(&rt, &clave), "lejos {lejos}: no se señala");
    }
}

/// De la lista de conversaciones se sale con Escape y pulsando la sección.
#[test]
fn de_la_lista_de_conversaciones_se_sale() {
    for con_escape in [true, false] {
        let mut rt = escena("conversaciones", 1120.0);
        assert!(rt.state.conversaciones.a_la_vista);
        if con_escape {
            rt.key(KeyEvent::from(Key::Escape));
        } else {
            rt.click("seccion-Asistente");
        }
        asentar(&mut rt);
        assert!(
            !rt.state.conversaciones.a_la_vista,
            "con Escape: {con_escape}"
        );
    }
}

/// Lo que se añade se ve, aunque se estuviera mirando solo lo terminado o buscando otra cosa.
#[test]
fn lo_que_se_anade_se_ve_con_cualquier_grupo_elegido() {
    use crate::state::Grupo;
    type Poner = fn(&mut State);
    let puestos: [(&str, Poner); 4] = [
        ("terminadas", |s| s.grupo = Some(Grupo::Terminadas)),
        ("las que faltan", |s| s.solo_faltan = true),
        ("con error", |s| s.solo_con_error = true),
        ("escrito", |s| {
            s.filtro_descargas = rune::TextEdit::new("nada de nada")
        }),
    ];
    for (cual, poner) in puestos {
        let mut rt = escena("descargas", 1120.0);
        poner(&mut rt.state);
        rt.state.altas.clear();
        let alta = crate::state::Alta {
            titulo: "Recién añadida".into(),
            ..Default::default()
        };
        rt.state.altas.insert("recien".into(), alta);
        crate::runtime::celebrar_alta(&mut rt.state);
        asentar(&mut rt);
        assert!(se_lee(&rt, "Recién añadida"), "{cual}: no se ve");
    }
}

/// ⌘[ deja Buscar como lo deja el lateral: con su categoría y con lo que se estuviera escribiendo.
#[test]
fn volver_a_buscar_con_atras_es_como_volver_por_el_lateral() {
    for nombre in ["explorar", "juegos", "inicio"] {
        let ida = |vuelta: fn(&mut Runtime<State>)| {
            let mut rt = escena(nombre, 1120.0);
            rt.state.consulta = rune::TextEdit::new("nosferatu de murnau");
            asentar(&mut rt);
            rt.click("seccion-Descargas");
            asentar(&mut rt);
            vuelta(&mut rt);
            asentar(&mut rt);
            let s = &rt.state;
            (s.pantalla, s.categoria, s.consulta.text.clone())
        };
        let por_el_lateral = ida(|rt| rt.click("seccion-Buscar"));
        let con_atras = ida(|rt| {
            rt.update(|s, tx| {
                crate::donde::pedir_atras(s, tx);
            });
        });
        assert_eq!(con_atras, por_el_lateral, "{nombre}");
        assert_eq!(con_atras.2, "nosferatu de murnau", "{nombre}");
    }
}

/// Con algo escrito en «Buscar un ajuste», ir a un apartado lo enseña.
#[test]
fn a_un_apartado_se_llega_con_el_buscador_de_ajustes_escrito() {
    use crate::vista::ajustes::Apartado;
    for cual in Apartado::TODOS {
        let mut rt = escena("ajustes", 1120.0);
        rt.state.selectores.filtro = rune::TextEdit::new("límite de subida");
        asentar(&mut rt);
        rt.state.ir_a(Pantalla::Descargas);
        rt.update(move |s, _| crate::vista::ajustes::abrir_por(s, cual));
        asentar(&mut rt);
        asentar(&mut rt);
        let suyo = con_clave(&rt, &cual.clave()).expect("está puesto");
        assert!(suyo.visible[3] > 1.0, "{cual:?} no se ve");
    }
}

/// Lo que ocupa el panel es un sitio, y ⌘[ no se lo salta.
#[test]
fn atras_pasa_por_todo_lo_que_ocupa_el_panel() {
    use crate::musica::listas::{Abierta, Pestana, abrir, mirar};
    type Paso = fn(&mut State);
    // Desde qué escena, qué se hace y qué hay que ver al volver, paso a paso.
    let disco: Paso = |s| {
        let clave = s.musica.indice.albumes[0].clave.clone();
        abrir(s, Abierta::Album(clave));
    };
    let casos: [(&str, &[Paso]); 4] = [
        ("musica", &[disco, |s| s.ir_a(Pantalla::Fuentes)]),
        ("musica", &[|s| mirar(s, Pestana::Artistas), disco]),
        (
            "inicio",
            &[
                |s| s.categoria = Some(undaload_sources::Category::Games),
                |s| s.ir_a(Pantalla::Descargas),
            ],
        ),
        ("conversaciones", &[|s| s.ir_a(Pantalla::Ajustes)]),
    ];
    for (nombre, pasos) in casos {
        let mut rt = escena(nombre, 1120.0);
        let mut sitios = vec![rt.state.donde.lugar()];
        for paso in pasos {
            paso(&mut rt.state);
            asentar(&mut rt);
            sitios.push(rt.state.donde.lugar());
        }
        while sitios.pop().is_some() {
            let Some(antes) = sitios.last() else { break };
            rt.update(|s, tx| {
                crate::donde::pedir_atras(s, tx);
            });
            asentar(&mut rt);
            assert_eq!(rt.state.donde.lugar(), *antes, "{nombre}");
        }
    }
}

/// Pulsar en el lateral el apartado en el que se está lo deja como al entrar.
#[test]
fn pulsar_el_apartado_en_el_que_se_esta_lleva_a_su_principio() {
    use crate::biblioteca::{Clase, Filtro, Sitio};
    let mut rt = escena("musica", 1120.0);
    let clave = rt.state.musica.indice.albumes[0].clave.clone();
    crate::musica::listas::abrir(&mut rt.state, crate::musica::listas::Abierta::Album(clave));
    asentar(&mut rt);
    let musica = Sitio::Clase(Clase::Musica);
    rt.update(move |s, tx| crate::donde::pulsar_apartado(s, musica, true, tx));
    assert!(rt.state.musica.vista.abierta.is_none());

    let mut rt = escena("biblioteca-rejilla", 1120.0);
    let sitio = rt.state.biblioteca.sitio.clone();
    rt.state.biblioteca.filtro = Filtro::Empezado;
    rt.update(move |s, tx| crate::donde::pulsar_apartado(s, sitio, true, tx));
    assert_eq!(rt.state.biblioteca.filtro, Filtro::Todo);
}

/// En «Por obra» las portadas se pulsan como la fila que tienen al lado.
#[test]
fn las_portadas_por_obra_tambien_se_pulsan() {
    let mut rt = escena("obra-corto-bajando", 1120.0);
    let portadas: Vec<[f32; 4]> = rt
        .elements()
        .iter()
        .filter(|e| a_la_vista(e) && e.key.as_deref() == Some("portada-propia"))
        .filter(|e| e.path.contains("/por-obra/"))
        .map(|e| e.rect)
        .collect();
    assert!(!portadas.is_empty(), "no hay portadas que pulsar");
    for [x, y, ancho, alto] in portadas {
        let antes = lo_que_se_ve(&rt);
        pulsar_en(&mut rt, x + ancho * 0.5, y + alto * 0.5);
        asentar(&mut rt);
        assert_ne!(
            lo_que_se_ve(&rt),
            antes,
            "la de {x:.0}, {y:.0} no hace nada"
        );
        pulsar_en(&mut rt, x + ancho * 0.5, y + alto * 0.5);
        asentar(&mut rt);
    }
}

/// Con pocas descargas no hay campo para buscar, y al pedirlo sale.
#[test]
fn buscar_en_descargas_saca_el_campo_aunque_sean_pocas() {
    let mut rt = escena("descargas", 1120.0);
    assert!(con_clave(&rt, crate::vista::descargas::FILTRO).is_none());
    let orden = crate::ordenes::ORDENES
        .iter()
        .find(|o| o.id == "buscar-en-descargas");
    rt.update(orden.expect("está").hacer);
    asentar(&mut rt);
    assert!(con_clave(&rt, crate::vista::descargas::FILTRO).is_some());
}

/// Lo que se saca de la ventana o suena abajo es para seguir con ello mientras se hace otra cosa.
#[test]
fn nada_se_cierra_ni_se_para_al_recorrer_las_secciones() {
    use crate::musica::Sitio;
    type Mirar = fn(&State) -> bool;
    let secciones = [
        Pantalla::Biblioteca,
        Pantalla::Ajustes,
        Pantalla::Buscar,
        Pantalla::Asistente,
        Pantalla::Descargas,
        Pantalla::Compartir,
        Pantalla::Fuentes,
    ];
    let casos: [(&str, Mirar); 4] = [
        ("flotante", |s| s.flotante.is_some() && s.viendo.is_some()),
        ("musica-barra", |s| {
            s.musica.sitio == Sitio::Barra && s.musica.hay()
        }),
        ("musica-podcast-abierto", |s| !crate::vista::tapada(s)),
        ("tele-puesta", |s| {
            s.viendo.as_ref().is_some_and(|v| v.en_la_tele())
        }),
    ];
    for (nombre, sigue) in casos {
        let mut rt = escena(nombre, 1120.0);
        let numero = crate::reproduccion::numero(&rt.state);
        for pantalla in secciones {
            rt.state.ir_a(pantalla);
            asentar(&mut rt);
            assert!(sigue(&rt.state), "{nombre}, en {pantalla:?}");
            assert_eq!(
                crate::reproduccion::numero(&rt.state),
                numero,
                "{nombre}: es otra cosa en {pantalla:?}"
            );
            assert!(!crate::vista::tapada(&rt.state), "{nombre}: lo tapa");
        }
    }
    // La música en su ventana pequeña, y un vídeo en la suya.
    let mut rt = escena("musica-barra", 1120.0);
    rt.state.musica.sitio = Sitio::Ventanita;
    rt.state.musica.ventanita = Some(Default::default());
    rt.state
        .cine
        .otras
        .push(crate::reproduccion::otras::Otra::default());
    for pantalla in secciones {
        rt.state.ir_a(pantalla);
        assert_eq!(rt.state.musica.sitio, Sitio::Ventanita, "{pantalla:?}");
        assert_eq!(rt.state.cine.otras.len(), 1, "{pantalla:?}");
    }
    // En la ventana de la app sí tapa lo que se quiere ver.
    let mut rt = escena("reproductor", 1120.0);
    rt.state.ir_a(Pantalla::Ajustes);
    assert!(rt.state.viendo.is_none());
}

/// Lo que se ve en la tele deja una barra con la que pararlo y volver a sus mandos.
#[test]
fn lo_que_se_ve_en_la_tele_deja_su_barra() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("tele-puesta", ancho);
        rt.state.ir_a(Pantalla::Descargas);
        asentar(&mut rt);
        let antes = rt.state.viendo.as_ref().map(|v| v.pausa);
        rt.click("pausa-tele");
        asentar(&mut rt);
        assert_ne!(rt.state.viendo.as_ref().map(|v| v.pausa), antes, "{ancho}");
        rt.click("abrir-tele");
        asentar(&mut rt);
        assert!(
            crate::vista::tapada(&rt.state),
            "{ancho}: vuelve a sus mandos"
        );
        rt.state.ir_a(Pantalla::Buscar);
        asentar(&mut rt);
        rt.click("cerrar-tele");
        asentar(&mut rt);
        assert!(rt.state.viendo.is_none() && con_clave(&rt, "barra-tele").is_none());
    }
}

/// Una canción que ya no está lo dice y deja paso; no se queda en 0:00 como si sonara.
#[test]
fn una_cancion_que_no_se_puede_abrir_no_se_queda_como_sonando() {
    let mut rt = escena("musica-canciones", 1120.0);
    let numero = crate::reproduccion::numero(&rt.state).expect("suena algo");
    let motivo = "No se encuentra el archivo o la carpeta".to_owned();
    crate::reproduccion::recibir_material(&mut rt.state, numero, Err(motivo));
    let aviso = rt.state.aviso.as_ref().expect("lo dice");
    assert!(aviso.texto.contains("no se puede oír"), "{}", aviso.texto);
    assert_ne!(
        crate::reproduccion::numero(&rt.state),
        Some(numero),
        "sigue la que falla"
    );
}

/// La portada es lo que más llama: lleva al mismo sitio que su título.
#[test]
fn la_portada_de_la_elegida_tambien_se_pulsa() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-es-esta", ancho);
        let [x, y, ..] = donde(&rt, "elegida-1");
        pulsar_en(&mut rt, x + 30.0, y + 30.0);
        asentar(&mut rt);
        assert!(con_clave(&rt, "detalle").is_some(), "{ancho}");
    }
}

/// Se saca a su ventana para seguir viéndolo mientras se mira otra cosa.
#[test]
fn el_video_flotante_sigue_al_cambiar_de_seccion() {
    let mut rt = escena("flotante", 1120.0);
    assert!(rt.state.flotante.is_some() && rt.state.viendo.is_some());
    for pantalla in [Pantalla::Biblioteca, Pantalla::Ajustes, Pantalla::Buscar] {
        rt.state.ir_a(pantalla);
        asentar(&mut rt);
        assert!(
            rt.state.flotante.is_some() && rt.state.viendo.is_some(),
            "{pantalla:?}"
        );
    }
    // En la ventana de la app sí tapa lo que se quiere ver.
    let mut rt = escena("reproductor", 1120.0);
    rt.state.ir_a(Pantalla::Ajustes);
    assert!(rt.state.viendo.is_none());
}

/// Se ve de cuál es la ficha de al lado, al abrirla no se mueve lo que se había pulsado y el único botón lleno es el suyo.
#[test]
fn la_que_tiene_la_ficha_al_lado_se_marca_sin_moverse() {
    let tinte = |rt: &Runtime<State>, clave: &str| {
        let suyo = con_clave(rt, clave).unwrap_or_else(|| panic!("no está «{clave}»"));
        suyo.effective_fill
    };
    let hay_marca = |rt: &Runtime<State>| con_clave(rt, "marca-de-la-ficha").is_some();
    for ancho in [1120.0, 1440.0] {
        // La ficha es la de otra: ya se marca su fila.
        assert!(!hay_marca(&escena("asistente-ficha-al-lado", ancho)));
        let mut rt = escena("asistente-es-esta", ancho);
        assert!(!hay_marca(&rt), "a {ancho}");
        let (antes, lleno) = (donde(&rt, "elegida-1"), tinte(&rt, "descargar-primera-1"));
        rt.click("elegida-1-ver");
        asentar(&mut rt);
        assert!(hay_marca(&rt), "a {ancho}");
        let despues = donde(&rt, "elegida-1");
        assert!((antes[1] - despues[1]).abs() < 1.0, "{antes:?} {despues:?}");
        assert_ne!(tinte(&rt, "descargar-primera-1"), lleno, "a {ancho}");
        let mut rt = escena("asistente-consejo", ancho);
        // El lleno es el de la primera, y se pulsa la última, que es la que está a la vista.
        let lleno = tinte(&rt, "consejo-1-0-bajar");
        rt.click("consejo-1-5-ver");
        asentar(&mut rt);
        assert_ne!(tinte(&rt, "consejo-1-0-bajar"), lleno, "a {ancho}");
    }
}

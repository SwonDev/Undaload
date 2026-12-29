//! Lo que se abre encima de un vídeo o de un libro se usa entero con el teclado, y al cerrarlo se sigue donde se estaba.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::errores::{PorLeer, Sujeto};
use crate::reproduccion::Lista;

/// La app con todas sus teclas, como en la de verdad.
fn con_teclas(nombre: &str, ancho: f32) -> Runtime<State> {
    let preparar = ESCENAS.iter().find(|(n, _)| *n == nombre).expect(nombre).1;
    let mut rt = crate::app_aislada().headless_runtime((ancho, ALTO), Env::new(true, 1.0));
    preparar(&mut rt.state);
    seguir(&mut rt);
    rt
}

fn seguir(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.frame(0.05);
    }
}

fn pulsar(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    seguir(rt);
}

fn letra(rt: &mut Runtime<State>, una: &str) {
    pulsar(rt, Key::Text(una.into()));
}

/// La ruta de lo que tiene el foco.
fn foco(rt: &Runtime<State>) -> String {
    let elementos = rt.elements();
    let suyo = elementos.iter().find(|e| e.focused);
    suyo.map(|e| e.path.clone()).unwrap_or_default()
}

/// Con el tabulador hasta eso, como quien no lleva ratón.
fn ir_a(rt: &mut Runtime<State>, clave: &str) {
    let mut vistos = Vec::new();
    for _ in 0..80 {
        if foco(rt).split('/').any(|parte| parte == clave) {
            return;
        }
        pulsar(rt, Key::Tab);
        vistos.push(foco(rt));
    }
    panic!("no se llega a «{clave}»: {vistos:#?}");
}

/// Con la flecha hasta eso, dentro de una lista.
#[track_caller]
fn bajar_a(rt: &mut Runtime<State>, clave: &str) {
    let mut vistos = Vec::new();
    for _ in 0..30 {
        if foco(rt).split('/').any(|parte| parte == clave) {
            return;
        }
        pulsar(rt, Key::Down);
        vistos.push(foco(rt));
    }
    panic!("no se baja a «{clave}»: {vistos:#?}");
}

#[track_caller]
fn dentro_de(rt: &Runtime<State>, clave: &str) {
    let ruta = foco(rt);
    assert!(
        ruta.split('/').any(|parte| parte == clave),
        "el foco está en «{ruta}», y no en «{clave}»"
    );
}

fn lista(rt: &Runtime<State>) -> Option<Lista> {
    rt.state.viendo.as_ref().expect("viendo").lista
}

/// Las opciones de un ajuste, una detrás de otra con la flecha: la pantalla cambia de forma al ampliar, y el foco sigue en la que
/// se acaba de elegir.
#[test]
fn ampliando_con_las_flechas_se_llega_al_doble() {
    for ancho in [1120.0, 390.0] {
        let mut rt = con_teclas("ajustes", ancho);
        rt.update(|_, tx| tx.focus_in("ajuste-Ampliar todo", "segment0", true));
        seguir(&mut rt);
        for (i, cuanta) in crate::apariencia::AMPLIACIONES.into_iter().enumerate() {
            let ruta = foco(&rt);
            assert!(
                ruta.contains("ajuste-Ampliar todo") && ruta.ends_with(&format!("segment{i}")),
                "{ancho}: con {cuanta} % el foco está en «{ruta}»"
            );
            assert_eq!(rt.state.apariencia.ampliacion, cuanta, "{ancho}");
            pulsar(&mut rt, Key::Right);
        }
    }
}

/// Las clases de las columnas, sin ninguna elegida: se pasa por todas, y al elegir una con Intro el foco va al botón que la dice.
#[test]
fn a_todas_las_clases_de_las_columnas_se_llega() {
    let mut rt = con_teclas("biblioteca-aparte-columnas", 1120.0);
    let clases = |rt: &Runtime<State>| -> Vec<String> {
        let de_clase = |e: &ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("clase-"));
        let todas = rt.elements().into_iter().filter(de_clase);
        todas.filter_map(|e| e.key).collect()
    };
    let todas = clases(&rt);
    assert!(todas.len() > 5, "{todas:?}");
    let primera = todas[0].clone();
    rt.update(move |_, tx| tx.focus_in("clases", primera, true));
    seguir(&mut rt);
    for clave in &todas {
        dentro_de(&rt, clave);
        assert_eq!(rt.state.biblioteca.camino.clase, None, "solo se pasa");
        pulsar(&mut rt, Key::Down);
    }
    pulsar(&mut rt, Key::Enter);
    assert!(rt.state.biblioteca.camino.clase.is_some());
    dentro_de(&rt, "clase-de-columnas");
}

/// Una fila de la Biblioteca se llama igual quepan o no todas sus columnas.
#[test]
fn una_fila_se_llama_igual_a_cualquier_ancho() {
    let nombres = |ancho: f32| -> Vec<String> {
        let rt = con_teclas("biblioteca-lista", ancho);
        let filas = rt.elements().into_iter().filter(|e| e.role == "option");
        filas.take(5).filter_map(|e| e.label).collect()
    };
    let ancha = nombres(1512.0);
    assert_eq!(ancha.len(), 5);
    assert_eq!(nombres(860.0), ancha);
}

/// Lo último del lateral queda debajo cuando se sigue a muchos: se llega con el tabulador, con la rueda y con un lector de
/// pantalla, y lo que recibe el foco se ve entero.
#[test]
fn al_final_del_lateral_se_llega_de_las_tres_maneras() {
    const SUYO: &str = "Opciones de Cortos de Vimeo";
    let suyos = |rt: &Runtime<State>| -> Vec<ElementInfo> {
        let en_el = |e: &ElementInfo| e.path.split('/').any(|p| p == "lateral-vivo");
        let todos = rt.elements().into_iter();
        todos.filter(|e| e.focusable && en_el(e)).collect()
    };
    let ultimo = |rt: &Runtime<State>| {
        let suyos = suyos(rt).into_iter();
        let bajo = suyos.max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        bajo.expect("algo hay")
    };
    let se_ve = |rt: &Runtime<State>, e: &ElementInfo| {
        let elementos = rt.elements();
        let caja = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("lateral-vivo"));
        let [_, y, _, h] = caja.expect("lateral").rect;
        e.rect[1] >= y - 0.5 && e.rect[1] + e.rect[3] <= y + h + 0.5
    };
    let nuevo = || {
        let rt = con_teclas("seguidos", 1120.0);
        let e = ultimo(&rt);
        assert!(!se_ve(&rt, &e), "si se ve ya, no se prueba nada");
        rt
    };

    let mut rt = nuevo();
    let ruta = ultimo(&rt).path;
    let mut pasos = 0;
    while !suyos(&rt).iter().any(|e| e.focused && e.path == ruta) {
        pulsar(&mut rt, Key::Tab);
        if let Some(e) = suyos(&rt).iter().find(|e| e.focused) {
            assert!(se_ve(&rt, e), "con el foco y sin verse: {}", e.path);
        }
        pasos += 1;
        assert!(pasos < 120, "no se llega con el tabulador");
    }

    let mut rt = nuevo();
    rt.wheel(60.0, 400.0, -4_000.0);
    seguir(&mut rt);
    assert!(se_ve(&rt, &ultimo(&rt)), "con la rueda");

    let mut rt = nuevo();
    let suyo = |rt: &Runtime<State>| {
        let suyos = suyos(rt).into_iter();
        let mut suyos = suyos.filter(|e| e.label.as_deref() == Some(SUYO));
        suyos.next().expect("está")
    };
    assert!(!se_ve(&rt, &suyo(&rt)));
    let llevar = rune::rune_a11y::Action::ScrollIntoView;
    let hecho = rt.accessibility_action_by_role("button", SUYO, llevar, None);
    assert!(hecho.expect("hay uno solo"));
    seguir(&mut rt);
    assert!(se_ve(&rt, &suyo(&rt)), "con el lector");
}

#[test]
fn las_listas_del_reproductor_se_usan_con_flechas() {
    for (clave, cual) in [
        ("pistas-subtitulos", Lista::Subtitulos),
        ("pistas-audio", Lista::Audio),
        ("velocidad", Lista::Velocidad),
    ] {
        let mut rt = con_teclas("reproductor", 1120.0);
        let boton = format!("{clave}-trigger");
        let menu = format!("{clave}-menu");
        ir_a(&mut rt, &boton);
        pulsar(&mut rt, Key::Enter);
        assert_eq!(lista(&rt), Some(cual));
        dentro_de(&rt, &menu);
        let primera = foco(&rt);
        pulsar(&mut rt, Key::Down);
        dentro_de(&rt, &menu);
        assert_ne!(foco(&rt), primera, "{clave}: la flecha baja");
        pulsar(&mut rt, Key::Escape);
        assert_eq!(lista(&rt), None, "{clave}: Escape la cierra");
        assert!(rt.state.viendo.is_some(), "{clave}: y solo la lista");
        dentro_de(&rt, &boton);
    }
}

#[test]
fn intro_pone_los_subtitulos_en_los_que_se_esta() {
    let mut rt = con_teclas("reproductor", 1120.0);
    let dicho = |rt: &Runtime<State>| {
        let v = rt.state.viendo.as_ref().expect("viendo");
        v.letrero().map(str::to_owned)
    };
    ir_a(&mut rt, "pistas-subtitulos-trigger");
    pulsar(&mut rt, Key::Enter);
    pulsar(&mut rt, Key::End);
    pulsar(&mut rt, Key::Home);
    dentro_de(&rt, "ningunos");
    pulsar(&mut rt, Key::Enter);
    assert_eq!(dicho(&rt).as_deref(), Some("Sin subtítulos"));
    assert_eq!(lista(&rt), None);
    dentro_de(&rt, "pistas-subtitulos-trigger");
}

/// Los de menos y más de dentro de la lista también son suyos, y no la cierran.
#[test]
fn lo_que_se_afina_en_la_lista_tambien_se_alcanza() {
    let mut rt = con_teclas("reproductor", 1120.0);
    let retraso = |rt: &Runtime<State>| rt.state.viendo.as_ref().expect("viendo").retraso;
    ir_a(&mut rt, "pistas-subtitulos-trigger");
    pulsar(&mut rt, Key::Enter);
    let antes = retraso(&rt);
    bajar_a(&mut rt, "Salen-mas");
    pulsar(&mut rt, Key::Enter);
    assert!(retraso(&rt) > antes);
    assert_eq!(lista(&rt), Some(Lista::Subtitulos));
    let tamano = crate::reproduccion::tamano(&rt.state);
    bajar_a(&mut rt, "Tamaño-mas");
    pulsar(&mut rt, Key::Enter);
    assert!(crate::reproduccion::tamano(&rt.state) > tamano);
    pulsar(&mut rt, Key::Escape);
    assert_eq!(lista(&rt), None);
    dentro_de(&rt, "pistas-subtitulos-trigger");
}

/// Lo que se abre desde la lista se lleva el teclado, y al cerrarlo se vuelve al botón de los subtítulos.
#[test]
fn lo_que_abre_la_lista_se_lleva_el_teclado_y_lo_devuelve() {
    let mut lineas = vec![("como-se-leen", "panel-subtitulos")];
    if crate::reproduccion::traer::hay_sitios() {
        lineas.push(("buscar-subtitulos", "traer-subtitulos"));
    }
    for (linea, panel) in lineas {
        let mut rt = con_teclas("reproductor", 1120.0);
        ir_a(&mut rt, "pistas-subtitulos-trigger");
        pulsar(&mut rt, Key::Enter);
        bajar_a(&mut rt, linea);
        pulsar(&mut rt, Key::Enter);
        dentro_de(&rt, panel);
        pulsar(&mut rt, Key::Escape);
        assert!(rt.find(panel).is_none(), "Escape cierra «{panel}»");
        dentro_de(&rt, "pistas-subtitulos-trigger");
    }
}

#[test]
fn los_ajustes_del_comic_y_de_un_pdf_se_usan_con_el_teclado() {
    let mut rt = con_teclas("visor-comic", 1120.0);
    let antes = foco(&rt);
    letra(&mut rt, "l");
    dentro_de(&rt, "ajustes-comic");
    pulsar(&mut rt, Key::Escape);
    assert_eq!(foco(&rt), antes);
    ir_a(&mut rt, "ajuste-de-pagina-trigger");
    pulsar(&mut rt, Key::Enter);
    dentro_de(&rt, "ajuste-de-pagina-menu");
    pulsar(&mut rt, Key::Escape);
    dentro_de(&rt, "ajuste-de-pagina-trigger");
    let mut rt = con_teclas("lectura-pdf", 1120.0);
    let antes = foco(&rt);
    letra(&mut rt, "t");
    dentro_de(&rt, "panel-indice-papel");
    pulsar(&mut rt, Key::Escape);
    assert_eq!(foco(&rt), antes);
}

#[test]
fn la_velocidad_de_la_musica_se_elige_con_el_teclado() {
    let mut rt = con_teclas("musica-entera", 1120.0);
    ir_a(&mut rt, "velocidad-musica-trigger");
    pulsar(&mut rt, Key::Enter);
    dentro_de(&rt, "velocidad-musica-menu");
    pulsar(&mut rt, Key::End);
    pulsar(&mut rt, Key::Enter);
    let mayor = crate::reproduccion::VELOCIDADES[crate::reproduccion::VELOCIDADES.len() - 1];
    assert!((crate::reproduccion::velocidad(&rt.state) - mayor).abs() < 0.01);
    dentro_de(&rt, "velocidad-musica-trigger");
}

#[test]
fn la_letra_del_libro_se_cambia_sin_raton() {
    for ancho in [1120.0, 390.0] {
        let mut rt = con_teclas("libro", ancho);
        let antes = foco(&rt);
        letra(&mut rt, "a");
        dentro_de(&rt, "panel-letra");
        let papel = |rt: &Runtime<State>| rt.state.preferencias.lectura.papel.nombre();
        // Se entra por el que está puesto.
        dentro_de(&rt, &format!("papel-{}", papel(&rt)));
        let puesto = papel(&rt);
        pulsar(&mut rt, Key::Right);
        dentro_de(&rt, "panel-letra");
        assert_ne!(papel(&rt), puesto, "a {ancho}: la flecha elige el papel");
        let cuerpo = rt.state.preferencias.lectura.cuerpo;
        ir_a(&mut rt, "letra-mas");
        dentro_de(&rt, "panel-letra");
        pulsar(&mut rt, Key::Enter);
        assert!(rt.state.preferencias.lectura.cuerpo > cuerpo);
        ir_a(&mut rt, "justificar");
        dentro_de(&rt, "panel-letra");
        let justificado = rt.state.preferencias.lectura.justificado;
        letra(&mut rt, " ");
        assert_ne!(rt.state.preferencias.lectura.justificado, justificado);
        pulsar(&mut rt, Key::Escape);
        assert!(
            rt.find("panel-letra").is_none(),
            "a {ancho}: Escape lo cierra"
        );
        assert!(rt.state.visor.abierto.is_some(), "y se sigue leyendo");
        assert_eq!(foco(&rt), antes, "a {ancho}");
        // Desde su botón se vuelve a su botón.
        ir_a(&mut rt, "abre-letra");
        pulsar(&mut rt, Key::Enter);
        dentro_de(&rt, "panel-letra");
        pulsar(&mut rt, Key::Escape);
        dentro_de(&rt, "abre-letra");
    }
}

/// De un panel a otro no se pierde de dónde se venía.
#[test]
fn de_un_panel_a_otro_se_vuelve_al_principio() {
    let mut rt = con_teclas("libro", 1120.0);
    let antes = foco(&rt);
    letra(&mut rt, "a");
    letra(&mut rt, "t");
    dentro_de(&rt, "panel-indice");
    pulsar(&mut rt, Key::Escape);
    assert_eq!(foco(&rt), antes);
}

/// Cada lado, sin ratón: en uno se escribe nada más salir el cuadro y en el otro se confirma con Intro.
#[test]
fn emparejarse_se_hace_entero_con_el_teclado() {
    for escena in ["casa-numero", "casa-escribir", "casa-numero-confirmar"] {
        let mut rt = con_teclas(escena, 1120.0);
        pulsar(&mut rt, Key::Escape);
        assert!(rt.state.dialogo.is_none(), "{escena}");
        assert!(rt.state.aviso.is_none(), "dejarlo no es nada malo");
    }
    let mut rt = con_teclas("casa-escribir", 1120.0);
    ir_a(&mut rt, "numero-de-casa");
    for una in ["4", "8", "2", "x", "9"] {
        letra(&mut rt, una);
    }
    let Some(Dialogo::Casa(crate::casa::Cuadro::Numero(e))) = &rt.state.dialogo else {
        panic!("sigue delante");
    };
    assert_eq!(e.texto.text, "482 9");
    assert_eq!(e.texto.range(), (5, 5), "el cursor sigue al final");
    assert!(rt.state.consulta.text.is_empty(), "no se escribe en Buscar");
    let mut rt = con_teclas("casa-numero-confirmar", 1120.0);
    ir_a(&mut rt, "confirmar-pareja");
}

/// Un icono dice lo que es enseguida: con el puntero encima y al llegar con el teclado.
#[test]
fn las_ayudas_de_los_iconos_salen_pronto() {
    let mut rt = con_teclas("libro", 1120.0);
    let dicha = |rt: &Runtime<State>| rt.help_tooltip().map(|(que, _)| que.to_owned());
    let (x, y) = rt.find("abre-voz").expect("su botón");
    rt.pointer_move(x, y);
    for _ in 0..9 {
        rt.frame(0.05);
    }
    assert_eq!(dicha(&rt).as_deref(), Some("Leer en voz alta (V)"));
    rt.pointer_move(400.0, 400.0);
    seguir(&mut rt);
    assert_eq!(dicha(&rt), None);
    ir_a(&mut rt, "abre-letra");
    assert_eq!(dicha(&rt).as_deref(), Some("Letra y página (A)"));
}

#[test]
fn la_barra_de_musica_dice_por_donde_va() {
    for ancho in [1120.0, 390.0] {
        let rt = con_teclas("musica-disco", ancho);
        let elementos = rt.elements();
        let clave = |cual: &str| elementos.iter().find(|e| e.key.as_deref() == Some(cual));
        let tiempo = clave("tiempo-barra").expect("el tiempo");
        let dicho = tiempo.text.clone().unwrap_or_default();
        assert!(dicho.contains(':'), "a {ancho}: «{dicho}»");
        let suyo = clave("que-suena").expect("lo que suena").rect;
        assert!(
            tiempo.rect[0] + tiempo.rect[2] <= suyo[0] + suyo[2] + 0.5,
            "a {ancho}: cabe"
        );
    }
}

/// Lo que cuenta la ayuda sale de las tablas con las que se hace.
#[test]
fn la_ayuda_dice_las_teclas_de_leer_y_de_la_musica() {
    let mut rt = App::new(crate::app_spec_aislada())
        .headless_runtime((1120.0, 40_000.0), Env::new(true, 1.0));
    rt.state.abrir(Dialogo::Ayuda);
    asentar(&mut rt);
    let hay: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    for (_, lineas) in crate::visor::ayuda_de_leer() {
        for (que, teclas) in lineas {
            let clave = format!("atajo-{que}-{teclas}");
            assert!(hay.contains(&clave), "falta «{que}»");
        }
    }
}

/// Se abre esperando una tecla y con el foco en «Cerrar»: Intro no puede ser el atajo, así que cierra.
#[test]
fn intro_cierra_el_cuadro_que_espera_un_atajo() {
    let mut rt = con_teclas("desde-fuera", 1120.0);
    assert!(rt.state.dialogo.is_some());
    pulsar(&mut rt, Key::Enter);
    assert!(rt.state.dialogo.is_none());
    assert!(rt.state.preferencias.atajo_global.is_empty());
}

/// A las flechas que se ven sobre las imágenes de una ficha se llega con el tabulador, y las del teclado también valen.
#[test]
fn las_imagenes_de_una_ficha_se_pasan_sin_raton() {
    let mut rt = con_teclas("vistazo-cargado", 1120.0);
    let cual = |rt: &Runtime<State>| {
        let hay = rt.elements();
        let suya = hay.iter().filter_map(|e| e.key.as_deref());
        suya.filter_map(|k| k.strip_prefix("un-vistazo-imagen-"))
            .map(str::to_owned)
            .next()
    };
    assert_eq!(cual(&rt).as_deref(), Some("0"));
    ir_a(&mut rt, "un-vistazo-siguiente");
    pulsar(&mut rt, Key::Enter);
    assert_eq!(cual(&rt).as_deref(), Some("1"));
    pulsar(&mut rt, Key::Left);
    assert_eq!(cual(&rt).as_deref(), Some("0"));
}

/// Al elegir idioma cambia toda la pantalla, y el foco sigue en el que se ha elegido para poder ir al siguiente.
#[test]
fn se_pasa_por_los_idiomas_con_las_flechas() {
    let mut rt = con_teclas("ajustes", 1120.0);
    rt.focus_by_role("radio", "Del Mac: el idioma de macOS");
    for (id, cual) in [("es", 1), ("en", 2), ("zh-Hans", 3)] {
        pulsar(&mut rt, Key::Right);
        assert_eq!(rt.state.preferencias.idioma, id);
        dentro_de(&rt, "ajuste-Idioma");
        dentro_de(&rt, &format!("segment{cual}"));
    }
}

/// En estrecho, con la letra grande las opciones van sueltas: al pasar de una forma a otra, el foco sigue en la elegida.
#[test]
fn se_pasa_por_los_tamanos_de_la_letra_con_las_flechas() {
    let mut rt = con_teclas("ajustes", 390.0);
    rt.focus_by_role("radio", "Del Mac: el tamaño de macOS");
    for (id, cual) in [("mayor", 2), ("muy-grande", 3), ("menor", 0), ("mac", 1)] {
        pulsar(&mut rt, Key::Right);
        assert_eq!(rt.state.preferencias.letra, id);
        dentro_de(&rt, "ajuste-Tamaño del texto");
        dentro_de(&rt, &format!("segment{cual}"));
    }
}

fn buscar(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    seguir(rt);
}

/// ⌘F va al campo de donde se está. Sin él, o repetido sin haber escrito nada, a Buscar, sin nada delante.
#[test]
fn en_cada_sitio_buscar_va_a_su_campo_y_repetido_a_buscar() {
    const CASOS: [(&str, Option<&str>, &[f32]); 21] = [
        ("inicio", None, &[1120.0, 390.0]),
        ("asistente", None, &[1120.0, 390.0]),
        (
            "conversaciones",
            Some("filtro-conversaciones"),
            &[1120.0, 390.0],
        ),
        ("descargas", None, &[1120.0, 390.0]),
        ("biblioteca-rejilla", Some("buscar-biblioteca"), &[1120.0]),
        ("biblioteca-rejilla", None, &[390.0]),
        ("compras", Some("buscar-compras"), &[1120.0]),
        ("musica", Some("filtro-musica"), &[1120.0, 390.0]),
        ("musica-podcast", Some("podcast-nuevo"), &[1120.0, 390.0]),
        ("carpetas-lista", None, &[1120.0, 390.0]),
        ("fuentes", None, &[1120.0, 390.0]),
        ("ajustes", Some("filtro-de-ajustes"), &[1120.0, 390.0]),
        ("libro", Some("busca-en-libro"), &[1120.0, 390.0]),
        ("lectura-pdf", Some("busca-en-papel"), &[1120.0, 390.0]),
        ("lectura-tabla", Some("busca-aqui"), &[1120.0, 390.0]),
        ("lectura-json", Some("busca-aqui"), &[1120.0, 390.0]),
        ("visor-comprimido", Some("busca-aqui"), &[1120.0, 390.0]),
        ("visor-comic", None, &[1120.0, 390.0]),
        ("visor-imagen", None, &[1120.0, 390.0]),
        ("reproductor", None, &[1120.0, 390.0]),
        ("musica-entera", None, &[1120.0, 390.0]),
    ];
    let (mut mal, mut vistas) = (Vec::new(), Vec::new());
    for (escena, campo, anchos) in CASOS {
        for ancho in anchos {
            let mut rt = con_teclas(escena, *ancho);
            vistas.push(rt.state.pantalla);
            let en = |rt: &Runtime<State>, clave: &str| foco(rt).split('/').any(|p| p == clave);
            if let Some(campo) = campo {
                buscar(&mut rt);
                if !en(&rt, campo) {
                    mal.push(format!("{escena} a {ancho}: va a «{}»", foco(&rt)));
                    continue;
                }
            }
            buscar(&mut rt);
            let s = &rt.state;
            if !en(&rt, "consulta") || s.pantalla != Pantalla::Buscar || crate::vista::tapada(s) {
                mal.push(format!(
                    "{escena} a {ancho}: no llega a Buscar, «{}»",
                    foco(&rt)
                ));
            }
        }
    }
    assert!(mal.is_empty(), "{mal:#?}");
    for una in Pantalla::TODAS {
        assert!(vistas.contains(&una), "falta {una:?}");
    }
}

/// Con algo escrito se vuelve al campo, y con un cuadro delante no se va a ningún sitio.
#[test]
fn buscar_no_deja_atras_lo_escrito_ni_un_cuadro() {
    let mut rt = con_teclas("ajustes", 1120.0);
    buscar(&mut rt);
    letra(&mut rt, "v");
    buscar(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
    assert!(foco(&rt).contains("filtro-de-ajustes"), "{}", foco(&rt));

    let mut rt = con_teclas("licencias", 1120.0);
    for _ in 0..2 {
        buscar(&mut rt);
        assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
        assert!(foco(&rt).contains("filtro-licencias"), "{}", foco(&rt));
    }
}

fn con_orden(rt: &mut Runtime<State>, letra: char) {
    let mut ev = KeyEvent::from(Key::Command(letra));
    ev.mods.cmd = true;
    rt.key(ev);
    seguir(rt);
}

/// ⌘I es la ficha en el Finder, en Música y en la Biblioteca; en Descargas no hacía nada.
#[test]
fn en_descargas_la_ficha_se_abre_y_se_cierra_como_en_todas_partes() {
    let mut rt = con_teclas("descargas", 1120.0);
    ir_a(&mut rt, "abrir-ficha");
    let fila = foco(&rt);
    assert_eq!(rt.state.descarga_abierta, None);
    con_orden(&mut rt, 'i');
    assert!(rt.state.descarga_abierta.is_some());
    assert_eq!(foco(&rt), fila, "el teclado sigue en su fila");
    con_orden(&mut rt, 'i');
    assert_eq!(rt.state.descarga_abierta, None);
}

/// «<» y «>» son la velocidad en casi todas partes; las de aquí, la coma y el punto, siguen igual.
#[test]
fn la_velocidad_tambien_se_cambia_con_las_teclas_de_otros() {
    let mut rt = con_teclas("reproductor", 1120.0);
    let velocidad = |rt: &Runtime<State>| crate::reproduccion::velocidad(&rt.state);
    let antes = velocidad(&rt);
    letra(&mut rt, ">");
    assert!(velocidad(&rt) > antes);
    letra(&mut rt, "<");
    assert_eq!(velocidad(&rt), antes);
    let datos = |rt: &Runtime<State>| {
        rt.state
            .viendo
            .as_ref()
            .is_some_and(|v| v.medidas.is_some())
    };
    let puestos = datos(&rt);
    con_orden(&mut rt, 'i');
    assert_ne!(datos(&rt), puestos);
}

/// Al ampliar la música su barra deja de estar, y al volver con Escape el teclado empezaba por el principio de la app.
#[test]
fn de_la_musica_entera_se_vuelve_a_su_barra() {
    let mut rt = con_teclas("musica-canciones", 1120.0);
    assert!(
        rt.try_focus_by_role("button", "Clair de lune Claude Debussy. Ampliar")
            .is_ok()
    );
    seguir(&mut rt);
    let barra = foco(&rt);
    assert!(barra.contains("abrir-musica"), "{barra}");
    pulsar(&mut rt, Key::Enter);
    let entera = |rt: &Runtime<State>| rt.state.musica.sitio == crate::musica::Sitio::Entera;
    assert!(entera(&rt), "se ve entera");
    pulsar(&mut rt, Key::Escape);
    for _ in 0..10 {
        rt.frame(0.1);
    }
    assert!(!entera(&rt), "vuelve a su barra");
    assert_eq!(foco(&rt), barra);
}

/// Mientras se guarda la clave nueva, su botón es una frase; al acabar, el teclado sigue en él.
#[test]
fn al_cambiar_la_clave_de_qbittorrent_el_teclado_no_se_pierde() {
    let mut rt = con_teclas("ajustes-api-qb", 1120.0);
    let suyo = "Cambiar la clave de acceso de qBittorrent";
    assert!(rt.try_focus_by_role("button", suyo).is_ok());
    seguir(&mut rt);
    let boton = foco(&rt);
    rt.update(|s, _| s.casa.api_cambiando_clave = true);
    seguir(&mut rt);
    assert_eq!(foco(&rt), boton, "guardando");
    rt.update(|s, _| s.casa.api_cambiando_clave = false);
    seguir(&mut rt);
    assert_eq!(foco(&rt), boton);
}

/// Lo que se alcanzaba al final de un cuadro se quedaba debajo de lo que se apaga, y no se leía dónde se estaba.
#[test]
fn lo_que_se_alcanza_no_se_queda_donde_se_apaga() {
    let mut rt = con_teclas("ayuda", 1120.0);
    ir_a(&mut rt, "atajo-ver-ajustes");
    for _ in 0..40 {
        rt.frame(0.05);
    }
    let elementos = rt.elements();
    let abajo = |clave: &str| {
        let suyo = elementos.iter().find(|e| e.path.ends_with(clave));
        let [_, y, _, alto] = suyo.expect(clave).rect;
        y + alto
    };
    let queda = abajo("/ayuda") - abajo("/atajo-ver-ajustes");
    assert!(queda >= 20.0, "quedan {queda} puntos");
}

/// Lo que tarda en irse lo que se quita, y en decidirse a dónde va el teclado.
fn dejar_que_se_vaya(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.1);
    }
}

/// Lo que se pulsaba desaparecía, y el tabulador empezaba otra vez por el principio de la app.
#[test]
fn lo_que_desaparece_al_pulsarlo_deja_el_teclado_en_su_sitio() {
    let mut rt = con_teclas("descargas", 1120.0);
    ir_a(&mut rt, "vaciar-recientes");
    let lateral = |ruta: &str| ruta.split('/').take(3).collect::<Vec<_>>().join("/");
    let de = lateral(&foco(&rt));
    pulsar(&mut rt, Key::Enter);
    dejar_que_se_vaya(&mut rt);
    assert!(rt.find("vaciar-recientes").is_none(), "ya no hay ninguna");
    assert_eq!(lateral(&foco(&rt)), de, "sigue en el lateral");

    // Una obra nueva de alguien que se sigue: queda la otra.
    let mut rt = con_teclas("seguidos", 1120.0);
    ir_a(&mut rt, "estreno-1");
    ir_a(&mut rt, "hacer");
    dentro_de(&rt, "estreno-1");
    pulsar(&mut rt, Key::Enter);
    dejar_que_se_vaya(&mut rt);
    assert!(rt.find("estreno-1").is_none(), "se está descargando");
    dentro_de(&rt, "estreno-2");
}

/// El botón que abre un cuadro puede no estar ya cuando se cierra.
#[test]
fn al_cerrar_un_cuadro_sin_el_boton_que_lo_abrio_el_teclado_queda_al_lado() {
    let mut rt = con_teclas("asistente-puertos", 1120.0);
    for i in 0..rt.state.mensajes.len() {
        rt.state.mensajes[i].guia = false;
    }
    rt.update(|_, tx| tx.request_poll());
    seguir(&mut rt);
    ir_a(&mut rt, "atender-aviso");
    pulsar(&mut rt, Key::Enter);
    assert!(rt.state.dialogo.is_some());
    pulsar(&mut rt, Key::Escape);
    dejar_que_se_vaya(&mut rt);
    assert!(rt.state.dialogo.is_none() && rt.find("atender-aviso").is_none());
    dentro_de(&rt, "panel-vivo");

    let mut rt = con_teclas("descargas", 1120.0);
    rt.update(|s, _| {
        s.aviso = None;
        s.por_leer.push_back(PorLeer {
            texto: "El disco está lleno".into(),
            detalle: String::new(),
            de: Sujeto::LaApp,
            cuando: 0,
            veces: 1,
            lleva: None,
            antes: Vec::new(),
            estaba: false,
            iba_mal: false,
            resuelto: false,
            ahora: None,
            hecho: None,
            acciones: Vec::new(),
            todas: Vec::new(),
        });
    });
    seguir(&mut rt);
    ir_a(&mut rt, "errores");
    let lateral = |ruta: &str| ruta.split('/').take(3).collect::<Vec<_>>().join("/");
    let de = lateral(&foco(&rt));
    pulsar(&mut rt, Key::Enter);
    assert!(rt.state.dialogo.is_some());
    pulsar(&mut rt, Key::Escape);
    dejar_que_se_vaya(&mut rt);
    assert!(rt.find("errores").is_none(), "ya se han leído");
    assert_eq!(lateral(&foco(&rt)), de, "sigue en el lateral");
}

/// En otra sección, lo que haya quedado en el sitio del botón no tiene nada que ver: se empieza por el principio de lo suyo.
#[test]
fn al_ir_a_otra_seccion_el_teclado_entra_en_ella() {
    let mut rt = con_teclas("seguidos", 1120.0);
    ir_a(&mut rt, "estreno-2");
    ir_a(&mut rt, "hacer");
    dentro_de(&rt, "estreno-2");
    pulsar(&mut rt, Key::Enter);
    dejar_que_se_vaya(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Buscar);
    assert!(!foco(&rt).is_empty(), "en algún sitio");
}

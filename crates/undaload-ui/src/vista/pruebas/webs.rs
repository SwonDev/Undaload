//! Los vídeos de una web, desde el cuadro de añadir.

use super::*;
use undaload_engines::video::{Calidad, Lista, Subtitulos};

fn pagina(rt: &Runtime<State>) -> &Pagina {
    rt.state.pagina.as_ref().expect("hay página")
}

fn elegidos(rt: &Runtime<State>) -> usize {
    let p = pagina(rt);
    let Some(Ok(QueHay::Lista(lista))) = &p.que else {
        panic!("no es una lista");
    };
    p.eleccion.elegidos(lista).len()
}

fn pulsar(rt: &mut Runtime<State>, papel: &str, nombre: &str) {
    rt.click_by_role(papel, nombre);
    seguir(rt);
}

#[test]
fn cada_calidad_dice_lo_que_pesa_y_se_elige_con_el_teclado() {
    let mut rt = escena("video", 1120.0);
    assert!(se_lee(&rt, "1080p a 60 · 292 MB"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "Con subtítulos en español (automáticos)"));
    assert!(se_lee(&rt, "6 capítulos"));
    pulsar(&mut rt, "combobox", "Calidad");
    // En AV1 si este Mac lo decodifica por hardware, y si no, en VP9.
    let en_4k = ["4K a 60 · 712 MB", "4K a 60 · 1,5 GB"];
    assert!(en_4k.iter().any(|c| se_lee(&rt, c)), "{:?}", textos(&rt));
    for calidad in ["480p · 42,4 MB", "240p · 20,1 MB"] {
        assert!(se_lee(&rt, calidad), "{calidad}: {:?}", textos(&rt));
    }
    assert!(!se_lee(&rt, "Solo audio, "), "tiene su botón al lado");
    rt.key(KeyEvent::from(Key::Escape));
    seguir(&mut rt);
    assert!(rt.state.dialogo.is_some(), "solo se cierra la lista");
    // Sin ratón: se abre desde el desplegable y se baja una.
    rt.update(|_, tx| tx.focus("pagina-calidad-trigger", true));
    for tecla in [Key::Enter, Key::Down, Key::Enter] {
        rt.key(KeyEvent::from(tecla));
        seguir(&mut rt);
    }
    assert_eq!(pagina(&rt).calidad, Calidad::Hasta(720));
    assert!(se_lee(&rt, "720p a 60 · 170 MB"));
}

/// Abierta, la lista tapaba el nombre y la carpeta, y se cortaba en 240p.
#[test]
fn la_lista_de_calidades_no_tapa_lo_que_se_rellena() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let rt = escena("video-calidades", ancho);
        let [x, y, w, h] = donde(&rt, "pagina-calidad-content");
        for clave in ["nombre-descarga", "cambiar-destino"] {
            let [sx, sy, sw, sh] = donde(&rt, clave);
            let aparte = x + w <= sx || sx + sw <= x || y + h <= sy || sy + sh <= y;
            assert!(aparte, "{ancho}: tapa «{clave}»");
        }
        assert!(x >= 0.0 && y >= 0.0 && x + w <= ancho, "{ancho}: se sale");
        // Pegada a su botón: al lado del cuadro se iba encima del lateral.
        let [bx, by, bw, _] = donde(&rt, "pagina-calidad-trigger");
        let hueco = by - (y + h);
        assert!(
            (0.0..=16.0).contains(&hueco),
            "{ancho}: a {hueco} del botón"
        );
        assert!(
            x >= bx - 20.0 && x < bx + bw,
            "{ancho}: la lista empieza en {x} y su botón en {bx}"
        );
        assert!(se_lee(&rt, "240p · 20,1 MB"), "{ancho}: no caben todas");
    }
}

/// Que se puede bajar solo el sonido se ve sin abrir la lista, y no aparta lo demás.
#[test]
fn el_audio_se_ofrece_sin_abrir_la_lista_de_calidades() {
    let rt = escena("video-opciones", 1120.0);
    let alto = |clave: &str| {
        let [_, y, _, h] = donde(&rt, clave);
        y + h / 2.0
    };
    let calidad = alto("pagina-calidad-trigger");
    assert!((alto("solo-audio") - calidad).abs() < 1.0);
    assert!(
        (alto("mas-opciones") - calidad).abs() < 1.0,
        "en un renglón"
    );
    assert!(calidad < alto("nombre-descarga"), "donde siempre");
    let directo = escena("video-directo", 1120.0);
    assert!(con_clave(&directo, "solo-audio").is_none());
    let mut rt = escena("video", 1120.0);
    pulsar(&mut rt, "button", "Solo audio");
    assert_eq!(pagina(&rt).calidad, Calidad::SoloAudio);
    assert!(
        se_lee(&rt, "Solo audio, original · 10,3 MB"),
        "{:?}",
        textos(&rt)
    );
    assert!(con_clave(&rt, "solo-audio").is_none(), "ya está elegido");
    // El MP3 se elige en la lista, que ya no repite ningún botón.
    pulsar(&mut rt, "combobox", "Calidad");
    pulsar(&mut rt, "option", "Solo audio, en MP3 · unos 15,2 MB");
    assert!(pagina(&rt).calidad.es_audio());
    assert_ne!(pagina(&rt).calidad, Calidad::SoloAudio);
    pulsar(&mut rt, "combobox", "Calidad");
    assert!(se_lee(&rt, "1080p a 60 · 292 MB"), "y se puede volver");
}

#[test]
fn lo_que_casi_nadie_toca_esta_plegado_y_cambia_lo_que_pesa() {
    let mut rt = escena("video", 1120.0);
    assert!(!hay_control(&rt, "Subtítulos"));
    pulsar(&mut rt, "button", "Más opciones");
    assert!(hay_control(&rt, "Subtítulos") && hay_control(&rt, "Se oye en"));
    pulsar(&mut rt, "checkbox", "Que ocupe menos: 146 MB");
    assert!(se_lee(&rt, "1080p a 60 · 146 MB"), "{:?}", textos(&rt));
    pulsar(&mut rt, "combobox", "Subtítulos");
    pulsar(&mut rt, "option", "Ninguno");
    assert_eq!(pagina(&rt).opciones.subtitulos, Subtitulos::Ninguno);
    assert!(!se_lee(&rt, "Con subtítulos"));
    pulsar(&mut rt, "combobox", "Se oye en");
    pulsar(&mut rt, "option", "Español");
    assert_eq!(pagina(&rt).opciones.sonido.as_deref(), Some("es"));
}

#[test]
fn de_una_lista_se_quita_lo_que_no_se_quiere() {
    let mut rt = escena("video-lista", 1120.0);
    // Dieciocho: dos privados y uno que la escena trae quitado.
    assert_eq!(elegidos(&rt), 15);
    assert!(boton_con(&rt, "Descargar los 15"));
    assert!(se_lee(&rt, "Vídeos › Cortos abiertos de Blender"));
    pulsar(&mut rt, "checkbox", "Sintel, 14:48");
    assert_eq!(elegidos(&rt), 14);
    pulsar(&mut rt, "checkbox", "Todos");
    assert_eq!(elegidos(&rt), 16);
    pulsar(&mut rt, "checkbox", "Todos");
    assert_eq!(elegidos(&rt), 0);
    let descargar = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("anadir"))
        .expect("botón");
    assert!(descargar.disabled, "sin nada elegido no hay qué bajar");
}

#[test]
fn una_carpeta_compartida_muestra_nombres_tamanos_y_deja_elegir_archivos() {
    let mut rt = escena("carpeta-pixeldrain", 1120.0);
    assert!(
        se_lee(&rt, "Recursos de dibujo abiertos"),
        "{:?}",
        textos(&rt)
    );
    assert!(se_lee(&rt, "3 archivos"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "guía de color.pdf"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "18,9 MB"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "muestras.png"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "5,2 MB"), "{:?}", textos(&rt));
    assert!(boton_con(&rt, "Descargar 3 archivos"));
    pulsar(&mut rt, "checkbox", "guía de color.pdf, 18,9 MB");
    assert_eq!(elegidos(&rt), 2);
    assert!(boton_con(&rt, "Descargar 2 archivos"));
}

#[test]
fn un_enlace_que_requiere_su_web_explica_el_motivo_y_ofrece_abrirlo() {
    let rt = escena("enlace-requiere-web", 1120.0);
    assert!(
        se_lee(&rt, "MediaFire pide abrir su página"),
        "{:?}",
        textos(&rt)
    );
    assert!(boton_con(&rt, "Abrir su página"));
    assert!(boton_con(&rt, "Volver a intentarlo"));
    assert!(!se_lee(&rt, "Se guarda en"), "aún no hay nada que guardar");
}

#[test]
fn una_lista_a_medio_llegar_se_puede_pedir_ya() {
    let mut s = State::default();
    let url = "https://v.example/lista";
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(url),
        carpeta: None,
    });
    s.pagina = Some(Pagina::nueva(url.into(), None));
    let tanda = |titulos: &[&str]| Lista {
        titulo: "Curso".into(),
        elementos: titulos
            .iter()
            .map(|t| undaload_engines::video::ElementoLista {
                url: format!("https://v.example/{t}"),
                titulo: (*t).to_owned(),
                ..Default::default()
            })
            .collect(),
        ..Lista::default()
    };
    crate::paginas::recibir_tanda(&mut s, url, tanda(&["a"]));
    crate::paginas::recibir_tanda(&mut s, url, tanda(&["b", "c"]));
    // De otra dirección que ya no interesa no entra nada.
    crate::paginas::recibir_tanda(&mut s, "https://otra.example", tanda(&["x"]));
    crate::paginas::bajar(&mut s, None, false);
    let p = s.pagina.as_ref().expect("sigue abierta");
    assert!(p.al_acabar && p.llegando && s.dialogo.is_some());
    assert_eq!(
        super::super::pagina::boton_de_lista(p, &tanda(&["a"])),
        "Se descargará al acabar de leerla"
    );
    // Al acabar de llegar se baja sin volver a pedirlo.
    crate::paginas::recibir(&mut s, url, Ok(QueHay::Lista(tanda(&["a", "b", "c"]))));
    assert!(s.dialogo.is_none() && s.pagina.is_none());
    assert!(s.altas.contains_key(url));
}

#[test]
fn con_mil_videos_solo_se_pintan_los_que_se_ven_y_se_busca_entre_ellos() {
    let mut rt = escena("video-canal", 1120.0);
    assert!(se_lee(&rt, "Van llegando: 1.217"));
    let casillas = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("de-lista-")))
            .count()
    };
    assert!(casillas(&rt) < 40, "{}", casillas(&rt));
    pulsar(&mut rt, "combobox", "Qué parte del canal");
    pulsar(&mut rt, "option", "Shorts");
    let shorts = elegidos(&rt);
    assert!(shorts > 100 && shorts < 300, "{shorts}");
    if let Some(p) = &mut rt.state.pagina {
        p.eleccion.filtro = rune::TextEdit::new("sintel");
    }
    seguir(&mut rt);
    let nombre = textos(&rt)
        .into_iter()
        .find(|t| t.ends_with("que se ven"))
        .expect("dice cuántos se ven");
    pulsar(&mut rt, "checkbox", &nombre);
    assert!(elegidos(&rt) < shorts);
}

/// Los desplegables de Ajustes tampoco hacían caso de las flechas hasta pulsar el tabulador.
#[test]
fn los_desplegables_se_recorren_con_las_flechas() {
    let mut rt = escena("ajustes", 1120.0);
    let antes = rt.state.preferencias.bajada_kib;
    rt.update(|_, tx| tx.focus("ajuste-bajada-trigger", true));
    for tecla in [Key::Enter, Key::Down, Key::Enter] {
        rt.key(KeyEvent::from(tecla));
        seguir(&mut rt);
    }
    assert!(rt.state.selectores.abierto.is_none());
    assert_ne!(rt.state.preferencias.bajada_kib, antes);
}

#[test]
fn un_trozo_se_pide_escribiendo_dos_minutos() {
    let mut rt = escena("video-opciones", 1120.0);
    pulsar(&mut rt, "checkbox", "Solo un trozo");
    let foco = rt.elements().into_iter().find(|e| e.focused);
    assert_eq!(
        foco.and_then(|e| e.label).as_deref(),
        Some("Desde qué minuto"),
        "se puede escribir sin ir a buscar el campo"
    );
    let escribir = |rt: &mut Runtime<State>, desde: &str, hasta: &str| {
        let campos = rt.state.pagina.as_mut().and_then(|p| p.trozo.as_mut());
        let campos = campos.expect("campos");
        campos.desde = rune::TextEdit::new(desde);
        campos.hasta = rune::TextEdit::new(hasta);
        seguir(rt);
    };
    escribir(&mut rt, "1:05", "2:30");
    assert!(boton_con(&rt, "Descargar el trozo"));
    assert!(se_lee(&rt, "(1.05-2.30)"), "{:?}", textos(&rt));
    // Una octava parte del vídeo: pesa esa parte, y es una cuenta.
    assert!(se_lee(&rt, "1080p a 60 · unos 39"), "{:?}", textos(&rt));
    escribir(&mut rt, "3:00", "2:30");
    assert!(se_lee(&rt, "El final tiene que ir después del principio"));
    let boton = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("anadir"));
    assert!(boton.expect("botón").disabled);
}

#[test]
fn un_directo_se_graba_desde_ahora_o_desde_el_principio() {
    let mut rt = escena("video-directo", 1120.0);
    assert!(
        se_lee(&rt, "En directo desde hace 2 h 01 min"),
        "{:?}",
        textos(&rt)
    );
    assert!(se_lee(&rt, "720p · 1,3 GB por hora"), "{:?}", textos(&rt));
    assert!(boton_con(&rt, "Grabar"));
    assert!(!hay_control(&rt, "Más opciones"));
    pulsar(&mut rt, "combobox", "Desde cuándo se graba");
    pulsar(&mut rt, "option", "Desde el principio");
    assert!(pagina(&rt).desde_el_principio);
}

#[test]
fn lo_que_se_sigue_dice_en_su_menu_si_se_baja_solo() {
    let mut rt = escena("seguidos", 1120.0);
    let marcado = |rt: &mut Runtime<State>, nombre: &str| {
        pulsar(rt, "button", nombre);
        let menu = rt.popup_menu().expect("menú");
        let texto = format!("{menu:?}");
        assert!(texto.contains("Descargar solo lo nuevo"), "{texto}");
        texto.contains("checked: true")
    };
    // Con la Papelera fija abajo, en una ventana así de baja este renglón queda debajo: se llega bajando el lateral.
    rt.wheel(60.0, 400.0, -100.0);
    seguir(&mut rt);
    assert!(marcado(&mut rt, "Opciones de Cortos de Vimeo"));
    rt.key(KeyEvent::from(Key::Escape));
    // De un disco hay que elegir la copia: solo se puede dejar.
    assert!(hay_control(&rt, "Dejar de seguir a Kevin MacLeod"));
    assert!(!hay_control(&rt, "Opciones de Kevin MacLeod"));
}

#[test]
fn una_busqueda_se_puede_seguir_una_sola_vez() {
    let mut rt = escena("resultados", 1120.0);
    let suya = crate::seguir_webs::por_seguir(&rt.state).expect("se puede");
    crate::seguir_webs::seguir_busqueda(&mut rt.state);
    let seguidas = &rt.state.preferencias.personas;
    assert!(seguidas.iter().any(|p| p.id == suya.id() && !p.bajar));
    assert_eq!(crate::seguir_webs::por_seguir(&rt.state), None);
}

/// Con la búsqueda acabada y sin nada también se puede pedir que avise, con lo mismo que sale debajo de los resultados.
#[test]
fn sin_nada_encontrado_se_puede_pedir_que_avise() {
    let avisa = "Avísame si sale algo nuevo de «el faro del norte»";
    let mut rt = escena("sin-resultados-categoria", 1120.0);
    assert!(hay_control(&rt, avisa));
    pulsar(&mut rt, "button", avisa);
    let seguidas = &rt.state.preferencias.personas;
    assert!(seguidas.iter().any(|p| p.nombre == "el faro del norte"));
    assert!(!hay_control(&rt, avisa), "ya se sigue");
    // De una película con su año se espera la copia buena.
    let rt = escena("sin-resultados", 1120.0);
    let espera = "Descárgala sola cuando haya una buena copia de «zxqv»";
    assert!(hay_control(&rt, espera));
}

/// Sin nada encontrado hay un paso que dar, y se da: queda escrito en la barra y se busca.
#[test]
fn sin_nada_encontrado_se_ofrece_un_paso_y_lleva_a_algo() {
    for (nombre, clave, busca) in [
        (
            "sin-resultados-frase",
            "siguiente-paso",
            "el faro del norte",
        ),
        (
            "sin-resultados-de-mas",
            "siguiente-paso",
            "el faro del norte",
        ),
        (
            "sin-resultados-hola",
            "siguiente-paso",
            "Don Quijote de la Mancha",
        ),
        (
            "sin-resultados-categoria",
            "Fortunata y Jacinta",
            "Fortunata y Jacinta",
        ),
    ] {
        for ancho in [1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            rt.click(clave);
            let b = rt.state.busqueda.as_ref().expect("busca");
            assert_eq!(b.texto, busca, "{nombre} a {ancho}");
            assert_eq!(rt.state.consulta.text, busca, "{nombre} a {ancho}");
        }
    }
}

/// Lo nuevo de un canal que se baja solo no se queda además ofreciéndose.
#[test]
fn lo_nuevo_de_un_canal_se_baja_o_se_ofrece_segun_se_quiera() {
    use crate::personas::{Estreno, Persona, Ronda, Salida, recibir};
    let url = "https://v.example/nuevo";
    for bajar in [false, true] {
        let mut s = State::default();
        s.preferencias.personas = vec![Persona {
            id: "lc:https://v.example/c".into(),
            nombre: "Canal".into(),
            bajar,
            ..Persona::default()
        }];
        let ronda = Ronda {
            estrenos: vec![Estreno {
                persona: "lc:https://v.example/c".into(),
                de: "Canal".into(),
                obra: url.into(),
                titulo: "Nuevo".into(),
                clase: undaload_sources::autoria::Clase::Canal,
                salida: Salida::Pagina(url.into()),
            }],
            ..Ronda::default()
        };
        recibir(&mut s, ronda);
        assert_eq!(s.altas.contains_key(url), bajar);
        assert_eq!(s.estrenos.len(), usize::from(!bajar));
    }
}

#[test]
fn si_la_pagina_pide_una_cuenta_se_explica_y_se_vuelve() {
    let mut rt = escena("video-con-cuenta", 1120.0);
    pulsar(&mut rt, "button", "Entrar con tu cuenta");
    assert!(matches!(rt.state.dialogo, Some(Dialogo::CuentaWeb { .. })));
    for dicho in ["no lee ni guarda tu contraseña", "protección de copia"] {
        assert!(se_lee(&rt, dicho), "{dicho}: {:?}", textos(&rt));
    }
    // Sin abrir nada, se vuelve a lo que se estaba añadiendo.
    rt.key(KeyEvent::from(Key::Escape));
    seguir(&mut rt);
    assert!(matches!(rt.state.dialogo, Some(Dialogo::Anadir { .. })));

    let rt = escena("video-entrando", 1120.0);
    assert!(se_lee(&rt, "«Ya he entrado»"));
}

#[test]
fn la_cuenta_de_una_web_se_ve_y_se_quita_en_ajustes() {
    let mut rt = escena("cuentas", 1120.0);
    // Para pulsar sin desplazarla.
    rt.set_viewport((1120.0, 4800.0), 1.0);
    seguir(&mut rt);
    pulsar(&mut rt, "button", "Quitar la cuenta de vimeo.com");
    assert!(rt.state.preferencias.cuentas_web.is_empty());
}

#[test]
fn de_una_galeria_se_eligen_imagenes_y_van_a_su_carpeta() {
    let mut rt = escena("video-galeria", 1120.0);
    assert!(se_lee(&rt, "42 imágenes"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "Imágenes › Featured pictures of lighthouses"));
    assert!(boton_con(&rt, "Descargar las 42"));
    // Ni calidades ni seguirla: no son vídeos.
    assert!(!hay_control(&rt, "Calidad"));
    assert!(!hay_control(&rt, "Descargar también lo que vaya saliendo"));
    pulsar(&mut rt, "checkbox", "Faro de Chipiona al anochecer");
    assert_eq!(elegidos(&rt), 41);

    let rt = escena("video-falta-galeria", 1120.0);
    assert!(se_lee(&rt, "hace falta gallery-dl") && boton_con(&rt, "Instalar y ver qué hay"));
}

/// En el cuadro de añadir, la imagen del vídeo lo pone sin descargarlo. Tenga o no la suya, y también con el teclado. Con la
/// búsqueda privada dice por qué no, y el cuadro sigue ahí.
#[test]
fn desde_el_cuadro_de_anadir_se_ve_sin_descargar() {
    for (con_imagen, privada) in [(true, false), (false, false), (true, true)] {
        let mut rt = escena("video", 1120.0);
        rt.update(|s, _| {
            s.preferencias.privada = privada;
            if let Some(Ok(crate::paginas::QueHay::Video(f))) =
                s.pagina.as_mut().and_then(|p| p.que.as_mut())
                && !con_imagen
            {
                f.miniatura = None;
            }
        });
        asentar(&mut rt);
        let suya = con_clave(&rt, "miniatura").expect("su imagen, o su dibujo");
        assert_eq!(suya.role, "button");
        let dicho = suya.label.unwrap_or_default();
        assert!(
            dicho.starts_with("Ver sin descargar Big Buck Bunny"),
            "{dicho}"
        );
        assert!(suya.focusable, "no se llega con el teclado");
        rt.click("miniatura");
        asentar(&mut rt);
        let s = &rt.state;
        assert_eq!(s.viendo.is_some(), !privada);
        assert_eq!(
            s.dialogo.is_some(),
            privada,
            "con la privada, el cuadro sigue"
        );
        assert_eq!(s.aviso.is_some(), privada, "dice por qué");
    }
}

/// Lo que solo se arregla en su web lleva allí, y no ofrece repetir lo que daría lo mismo.
#[test]
fn si_la_web_pide_algo_suyo_el_boton_lleno_es_ir_a_ella() {
    let rt = escena("reproductor-web-fallo", 1120.0);
    assert!(rt.find("web-del-fallo").is_some() && rt.find("reintentar-video").is_none());
    // Lo que aún está llegando se puede volver a intentar; si ya está entero, se arregla.
    let mut rt = escena("reproductor-fallo", 1120.0);
    rt.update(|s, _| s.viendo.as_mut().expect("sigue").archivos[0].bajado /= 2);
    asentar(&mut rt);
    assert!(rt.find("web-del-fallo").is_none() && rt.find("reintentar-video").is_some());
}

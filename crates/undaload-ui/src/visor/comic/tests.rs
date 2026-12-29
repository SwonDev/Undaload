use super::super::gustos::Modo;
use super::super::muestras::{self, Escena};
use super::*;
use rune::{Env, GesturePhase, Key, MagnifyEvent, Runtime, WheelEvent};

const VENTANA: (f32, f32) = (1120.0, 740.0);

/// El lector con unas páginas inventadas, ya colocadas.
fn banco(escena: Escena) -> Runtime<State> {
    let mut rt = crate::app_aislada().headless_runtime(VENTANA, Env::default());
    rt.update(move |s, _| {
        s.foco = None;
        muestras::comic(s, escena);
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

fn comic(rt: &mut Runtime<State>) -> &mut Comic {
    super::super::abierto_como::<Comic>(&mut rt.state).expect("abierto")
}

fn rueda(rt: &mut Runtime<State>, dx: f32, fase: GesturePhase) {
    let mut ev = WheelEvent::new(dx, 0.0).at(560.0, 370.0).phase(fase);
    ev.precise = true;
    rt.wheel_event(ev);
}

#[test]
fn un_golpe_de_dedos_pasa_de_pagina_y_uno_corto_la_devuelve() {
    let mut rt = banco(Escena::Doble);
    assert_eq!(comic(&mut rt).a_la_vista(), [13, 14]);
    rueda(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..12 {
        rueda(&mut rt, -30.0, GesturePhase::Moved);
        vueltas(&mut rt, 1);
    }
    rueda(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 60);
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);

    rueda(&mut rt, 0.0, GesturePhase::Began);
    rueda(&mut rt, 3.0, GesturePhase::Moved);
    rueda(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 60);
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);
}

#[test]
fn un_pellizco_acerca_y_escape_vuelve_antes_de_cerrar() {
    let mut rt = banco(Escena::Doble);
    let antes = comic(&mut rt).mesa.tamano().expect("tamaño");
    for fase in [GesturePhase::Began, GesturePhase::Moved] {
        rt.magnify_event(MagnifyEvent::new(0.8).at(300.0, 300.0).phase(fase));
    }
    vueltas(&mut rt, 2);
    assert!(comic(&mut rt).mesa.tamano().expect("tamaño") > antes * 1.7);
    assert!(comic(&mut rt).escapar());
    vueltas(&mut rt, 90);
    assert!((comic(&mut rt).mesa.tamano().expect("tamaño") - antes).abs() < 1e-3);
    assert!(!comic(&mut rt).escapar());
}

#[test]
fn se_pulsa_a_los_lados_para_pasar_y_en_medio_para_los_controles() {
    let mut rt = banco(Escena::Doble);
    let pulsar = |rt: &mut Runtime<State>, x: f32| {
        rt.pointer_move(x, 300.0);
        rt.pointer_down(x, 300.0);
        rt.pointer_up(x, 300.0);
        vueltas(rt, 60);
    };
    pulsar(&mut rt, 1000.0);
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);
    pulsar(&mut rt, 60.0);
    assert_eq!(comic(&mut rt).a_la_vista(), [13, 14]);
    let controles = rt.state.visor.abierto.as_ref().expect("abierto").controles;
    pulsar(&mut rt, 560.0);
    assert_eq!(comic(&mut rt).a_la_vista(), [13, 14]);
    let ahora = rt.state.visor.abierto.as_ref().expect("abierto").controles;
    assert_ne!(controles, ahora);

    // En un manga, la izquierda es adelante.
    let mut rt = banco(Escena::Manga);
    pulsar(&mut rt, 60.0);
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);
}

#[test]
fn con_reducir_movimiento_nada_viaja() {
    let mut rt = banco(Escena::Vineta);
    rt.set_system_reduced_motion(true);
    vueltas(&mut rt, 2);
    let tecla = |rt: &mut Runtime<State>, key| {
        rt.key(KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    };
    tecla(&mut rt, Key::Right);
    assert_eq!(comic(&mut rt).vineta, 2);
    vueltas(&mut rt, 1);
    assert!(comic(&mut rt).mesa.parada());

    // Tampoco al acercarse con la rueda ni al salir de cerca.
    let mut rt = banco(Escena::Doble);
    rt.set_system_reduced_motion(true);
    vueltas(&mut rt, 2);
    let mut ev = WheelEvent::new(0.0, 60.0)
        .at(300.0, 300.0)
        .phase(GesturePhase::Moved);
    ev.mods.cmd = true;
    rt.wheel_event(ev);
    vueltas(&mut rt, 1);
    assert!(comic(&mut rt).mesa.de_cerca() && comic(&mut rt).mesa.parada());
    tecla(&mut rt, Key::Escape);
    vueltas(&mut rt, 1);
    assert!(!comic(&mut rt).mesa.de_cerca() && comic(&mut rt).mesa.parada());
}

#[test]
fn los_ajustes_se_quedan_con_la_serie() {
    let mut rt = banco(Escena::Doble);
    rt.update(|s, tx| {
        super::super::con::<Comic>(s, tx, |c, s, _, tx| {
            c.poner_modo(s, tx, Modo::Una);
            c.cambiar(s, |g| g.luz.noche = true);
            c.girar(s);
        });
    });
    vueltas(&mut rt, 3);
    let serie = comic(&mut rt).serie.clone();
    assert_eq!(serie, "cuadernos de marea");
    let g = rt.state.visor.gustos.as_ref().expect("gustos").de(&serie);
    assert!(g.modo == Modo::Una && g.luz.noche && g.giro == 1);
    // Girada, una página vertical queda tumbada y ocupa el ancho.
    let [w, h] = comic(&mut rt).mesa.ahora().mide;
    assert!(w > h, "{w} {h}");
}

#[test]
fn se_escribe_un_numero_y_se_va_a_esa_pagina() {
    let mut rt = banco(Escena::Doble);
    rt.click("numero-de-pagina");
    vueltas(&mut rt, 3);
    for cifra in ["3", "1"] {
        rt.key(KeyEvent::from(Key::Text(cifra.into())));
    }
    vueltas(&mut rt, 1);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: rune::Mods::default(),
    });
    vueltas(&mut rt, 3);
    let c = comic(&mut rt);
    assert!(c.ir_a.is_none());
    assert!(c.a_la_vista().contains(&30), "{:?}", c.a_la_vista());
}

#[test]
fn la_marca_dice_por_donde_se_iba() {
    let mut rt = banco(Escena::Vineta);
    let marca = comic(&mut rt).marca().expect("marca");
    assert_eq!(
        (marca.parte, marca.de, marca.donde.as_str()),
        (13, 48, "v1")
    );
    assert_eq!(por_donde_iba(Some(&marca)), (13, 1, 0.0));
    let tira = Marca {
        parte: 4,
        de: 9,
        donde: "y0.250".to_owned(),
    };
    assert_eq!(por_donde_iba(Some(&tira)), (4, 0, 0.25));
    // Algo que no se entiende no lleva a ningún sitio raro.
    let rara = Marca {
        donde: "y9 vñ".to_owned(),
        ..tira
    };
    assert_eq!(por_donde_iba(Some(&rara)), (4, 0, 0.0));
}

#[test]
fn las_paginas_van_en_orden_y_lo_demas_no_cuenta() {
    let e = |numero, nombre: &str| Entrada {
        numero,
        nombre: nombre.to_owned(),
        tamano: 1,
    };
    let hay = [
        e(0, "__MACOSX/a/1.jpg"),
        e(1, "a/10.jpg"),
        e(2, "a/2.jpg"),
        e(3, "a/.oculta.png"),
        e(4, "a/comicinfo.xml"),
        e(5, "a/leeme.txt"),
        e(6, "a/1.JXL"),
    ];
    let numeros: Vec<u32> = en_orden(&hay).into_iter().map(|(n, _)| n).collect();
    assert_eq!(numeros, [6, 2, 1]);
    assert_eq!(la_ficha(&hay), Some(4));
}

#[test]
fn un_documento_se_lee_como_un_comic_y_el_siguiente_tambien() {
    let base = std::env::temp_dir().join(format!("undaload-pdf-comic-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let hermanos: Vec<_> = ["Faros 1.pdf", "Faros 2.pdf"].map(|n| base.join(n)).into();
    for ruta in &hermanos {
        std::fs::write(ruta, "%PDF-1.4").unwrap();
    }
    let mut rt = banco(Escena::Doble);
    rt.update(move |s, tx| {
        let a = s.visor.abierto.as_mut().expect("abierto");
        a.pase.especie = super::super::Especie::Documento;
        a.pase.hermanos = hermanos;
        a.pase.puesto = 0;
        super::super::leer_como_comic(s, tx);
        assert!(super::super::abierto_como::<Comic>(s).is_some());
        assert!(super::super::pasar(s, 1));
    });
    assert!(comic(&mut rt).siguiente.is_none());
    let a = rt.state.visor.abierto.as_ref().expect("abierto");
    assert_eq!(a.pase.puesto, 1);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn de_noche_el_papel_es_oscuro_y_los_colores_siguen_siendo_los_suyos() {
    let noche = Luz {
        noche: true,
        ..Luz::default()
    };
    let m = color(&noche).expect("filtro").color;
    let [r, g, b, _] = m.apply_srgb([1.0, 1.0, 1.0, 1.0]);
    assert!(r.max(g).max(b) < 0.2, "papel {r} {g} {b}");
    let [r, g, b, _] = m.apply_srgb([0.0, 0.0, 0.0, 1.0]);
    assert!(r.min(g).min(b) > 0.8, "tinta {r} {g} {b}");
    let [r, g, b, _] = m.apply_srgb([0.7, 0.2, 0.2, 1.0]);
    assert!(r > g && r > b, "rojo {r} {g} {b}");
    assert!(color(&Luz::default()).is_none());
}

#[test]
fn con_el_foco_en_un_control_la_tecla_es_suya_y_si_no_la_quiere_pasa_la_pagina() {
    let mut rt = banco(Escena::Doble);
    let tecla = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent::from(key));
        vueltas(rt, 3);
    };
    // Recién abierto, el espacio pasa la página y no pulsa «Volver».
    tecla(&mut rt, Key::Text(" ".into()));
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);
    rt.try_focus_by_role("radio", "Doble").expect("modos");
    vueltas(&mut rt, 1);
    tecla(&mut rt, Key::Right);
    assert!(comic(&mut rt).gustos.modo == Modo::Tira);
    tecla(&mut rt, Key::Left);
    assert!(comic(&mut rt).gustos.modo == Modo::Doble);
    assert_eq!(comic(&mut rt).a_la_vista(), [15, 16]);
    rt.try_focus_by_role("button", "Ficha del cómic (I)")
        .expect("ficha");
    vueltas(&mut rt, 1);
    tecla(&mut rt, Key::Right);
    assert_eq!(comic(&mut rt).a_la_vista(), [17, 18]);
    tecla(&mut rt, Key::Text(" ".into()));
    assert!(comic(&mut rt).panel == Some(Panel::Ficha));
    assert_eq!(comic(&mut rt).a_la_vista(), [17, 18]);
}

#[test]
fn las_miniaturas_se_apartan_y_dejan_la_vineta_entera_a_la_vista() {
    let mut rt = banco(Escena::Vineta);
    assert!(comic(&mut rt).panel == Some(Panel::Miniaturas));
    for _ in 0..40 {
        rt.update(|_, tx| tx.request_poll());
        rt.frame(0.1);
    }
    let a = rt.state.visor.abierto.as_ref().expect("abierto");
    assert!(!a.controles && !a.fijos.get());
    let c = comic(&mut rt);
    let [x, y, w, h] = c.enfocada().expect("viñeta");
    let [vx, vy, vw, vh] = c.mesa.visible();
    assert!(x >= vx && y >= vy && x + w <= vx + vw && y + h <= vy + vh);
}

#[test]
fn de_la_ultima_vineta_a_la_primera_de_la_pagina_siguiente_no_se_corta() {
    let mut rt = banco(Escena::Vineta);
    let mira = |rt: &mut Runtime<State>| {
        let c = comic(rt);
        (c.pagina, c.vineta, c.mesa.desde_donde())
    };
    let tecla = |rt: &mut Runtime<State>| {
        rt.key(KeyEvent::from(Key::Right));
        rt.frame(1.0 / 60.0);
    };
    assert!(comic(&mut rt).mesa.parada());
    assert!(
        rt.find("fila-derecha").is_none(),
        "quieta, solo hay una página"
    );
    let hay = comic(&mut rt).vinetas(13).len();
    while comic(&mut rt).vineta + 1 < hay {
        tecla(&mut rt);
        vueltas(&mut rt, 90);
    }
    tecla(&mut rt);
    let (pagina, vineta, _) = mira(&mut rt);
    assert_eq!((pagina, vineta), (14, 0));
    assert!(!comic(&mut rt).mesa.parada(), "la cámara va de camino");
    vueltas(&mut rt, 3);
    assert!(rt.find("fila-izquierda").is_some(), "se ve la que se deja");
    vueltas(&mut rt, 120);
    assert!(comic(&mut rt).mesa.parada());
    assert!(rt.find("fila-izquierda").is_none());
}

#[test]
fn la_lupa_se_pone_con_su_tecla_y_escape_la_quita_antes_de_cerrar() {
    let mut rt = banco(Escena::Doble);
    rt.key(KeyEvent::from(Key::Text("z".into())));
    vueltas(&mut rt, 2);
    assert!(rt.find("lupa").is_some());
    assert!(comic(&mut rt).escapar());
    vueltas(&mut rt, 2);
    assert!(rt.find("lupa").is_none() && !comic(&mut rt).mesa.con_lupa());
}

#[test]
fn lo_que_pone_en_los_bocadillos_lo_lee_voiceover() {
    let mut rt = banco(Escena::Doble);
    let renglon = |texto: &str, y: f32| Leido {
        texto: texto.to_owned(),
        caja: [0.1, y, 0.3, 0.02],
        palabras: Vec::new(),
    };
    comic(&mut rt).leido.insert(
        13,
        vec![renglon("SE HA IDO", 0.10), renglon("LA LUZ.", 0.125)],
    );
    rt.update(|_, tx| tx.request_poll());
    vueltas(&mut rt, 2);
    let arbol = rt.accessibility_tree();
    let suyos: Vec<_> = arbol
        .nodes
        .iter()
        .filter(|(_, n)| n.value().or_else(|| n.label()) == Some("SE HA IDO LA LUZ."))
        .collect();
    assert_eq!(suyos.len(), 1);
    assert!(!suyos[0].1.is_disabled(), "no se da por atenuado");
}

#[test]
fn se_leen_las_paginas_de_un_libro_en_su_orden() {
    let entrada = |numero, nombre: &str| Entrada {
        numero,
        nombre: nombre.to_owned(),
        tamano: 0,
    };
    let hay = [
        entrada(0, "OPS/a.jpg"),
        entrada(1, "OPS/B.jpg"),
        entrada(2, "x.css"),
    ];
    let orden = [
        "OPS/b.jpg".to_owned(),
        "OPS/a.jpg".to_owned(),
        "no.jpg".to_owned(),
    ];
    let numeros: Vec<u32> = segun(&hay, &orden).into_iter().map(|p| p.0).collect();
    assert_eq!(numeros, [1, 0]);
}

/// Al cerrarlo por su última página Undine sabe que se ha leído. A medias, no, y tampoco si ya estaba leído al abrirlo.
#[test]
fn acabar_un_comic_se_le_cuenta_a_undine() {
    use crate::vista::undine::Cosa;
    let lee = |estaba: fn(usize) -> usize, hasta: fn(usize) -> usize| {
        let mut rt = banco(Escena::Doble);
        let cuantas = comic(&mut rt).cuantas();
        assert!(cuantas > 10);
        rt.update(|s, _| {
            let a = s.visor.abierto.as_mut().expect("abierto");
            a.pase.marca = Some(Marca {
                parte: estaba(cuantas) as u32,
                de: cuantas as u32,
                donde: String::new(),
            });
        });
        comic(&mut rt).pagina = hasta(cuantas);
        rt.update(|s, _| super::super::cerrar(s));
        rt.state.undine.hecho(Cosa::Leido)
    };
    assert_eq!(lee(|_| 3, |n| n - 1), 1, "hasta el final");
    assert_eq!(lee(|_| 3, |_| 7), 0, "a medias");
    assert_eq!(lee(|n| n - 1, |n| n - 1), 0, "ya estaba leído");
}

#[test]
fn con_clave_se_puede_escribir_y_las_teclas_no_pasan_paginas() {
    let mut rt = banco(Escena::Clave);
    assert!(rt.find("clave-de-lectura").is_some() && rt.find("dar-clave").is_some());
    let c = comic(&mut rt);
    assert!(c.escribe() && c.listo() && !c.de_noche());
    // Sin escribir nada, el botón no se calla.
    rt.click("dar-clave");
    vueltas(&mut rt, 2);
    let va = comic(&mut rt).con_clave.as_ref().map(|(_, va)| *va);
    assert_eq!(va, Some(Clave::Vacia));
    rt.update(|s, _| {
        super::super::llegar::<Comic>(s, |c, s, _| {
            c.recibir_suyo(s, Suceso::Abierto(Err("Este cómic está dañado".into())));
        });
    });
    let c = comic(&mut rt);
    assert!(c.fallo.is_some() && !c.escribe());
}

/// La cápsula del título empujaba a la otra, y a 390 se salía el botón de pantalla completa.
#[test]
fn en_estrecho_los_botones_de_arriba_caben_enteros() {
    let mut rt = crate::app_aislada().headless_runtime((390.0, 780.0), Env::default());
    rt.update(|s, _| {
        s.foco = None;
        muestras::comic(s, Escena::Doble);
    });
    vueltas(&mut rt, 4);
    let arriba: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "button" && e.path.contains("cabecera-visor"))
        .collect();
    assert_eq!(arriba.len(), 4, "volver, marcar, ficha y pantalla completa");
    for e in arriba {
        let [x, _, ancho, _] = e.rect;
        assert!(x >= 0.0 && x + ancho <= 390.0, "{}: {:?}", e.path, e.rect);
    }
}

/// Uno al que le falta el final no se enseña a medias como si estuviera entero, ni como un comprimido.
#[test]
fn a_un_comic_cortado_se_le_dice_y_por_dentro_solo_si_se_pide() {
    let ruta = std::env::temp_dir().join(format!("undaload-cortado-{}.cbz", std::process::id()));
    std::fs::write(&ruta, b"PK\x03\x04 y nada de lo que va detr\xc3\xa1s").expect("escribir");
    let taller = taller::Taller::nuevo(
        taller::Lanzador {
            programa: "/usr/bin/false".into(),
        },
        taller::Limites::default(),
    );
    // Sin nadie que lo lea no hay ninguna página: se dice que está cortado, y no otra cosa.
    let suceso = abrir(&taller, &ruta, None);
    let _ = std::fs::remove_file(&ruta);
    assert!(matches!(suceso, Suceso::Cortado));

    let mut rt = banco(Escena::Clave);
    rt.update(|s, _| {
        let numero = s.visor.numero;
        super::super::recibir(s, numero, Box::new(Suceso::Cortado));
    });
    vueltas(&mut rt, 3);
    assert!(super::super::abierto_como::<Comic>(&mut rt.state).is_none());
    assert!(rt.find("ficha-por-dentro").is_some());
    // No vino de ninguna descarga: no hay a quién pedírsela.
    assert!(rt.find("ficha-otra-vez").is_none());
}

/// Con páginas que se pueden leer, se leen, y arriba se dice cuántas son.
#[test]
fn un_comic_cortado_con_paginas_se_lee_y_lo_dice() {
    let rt = banco(Escena::Cortado);
    assert!(rt.find("comic-incompleto").is_some());
    let dicen = rt.elements().into_iter().filter_map(|e| e.text);
    assert!(dicen.into_iter().any(|t| t.contains("se ven 48 páginas")));
    assert!(
        rt.find("comic-otra-vez").is_none(),
        "no vino de una descarga"
    );
    let mut rt = banco(Escena::Doble);
    assert!(rt.find("comic-incompleto").is_none());
    assert!(!comic(&mut rt).cortado);
}

use rune::rune_a11y::Role;
use rune::{Env, Key, Runtime};
use rune_speech::{FakeSpeech, Speech, SpeechVoice};

use super::super::muestras;
use super::*;
use crate::visor::abierto_como;
use crate::visor::hojear::Fase;

/// Un PDF de doce páginas iguales.
fn banco() -> Runtime<State> {
    let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
    rt.update(|s, _| {
        s.foco = None;
        muestras::pdf(s, "");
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

fn papel(rt: &mut Runtime<State>) -> &mut Papel {
    abierto_como::<Papel>(&mut rt.state).expect("abierto")
}

fn dedos(rt: &mut Runtime<State>, dx: f32, dy: f32, fase: GesturePhase) {
    let mut ev = WheelEvent::new(dx, dy).at(560.0, 370.0).phase(fase);
    ev.precise = true;
    rt.wheel_event(ev);
    vueltas(rt, 1);
}

#[test]
fn una_pagina_escaneada_se_busca_cuando_macos_la_ha_leido() {
    let mut rt = banco();
    let p = papel(&mut rt);
    p.panel = Some(Panel::Buscar);
    p.textos.insert(4, Arc::default());
    assert_eq!((p.leidas(), p.la_que_toca_leer()), ((11, 12), Some(4)));
    p.buscado = "faro".to_owned();
    let leido = taller::Leido {
        texto: "El faro de la ría".to_owned(),
        caja: [0.1, 0.2, 0.5, 0.03],
        palabras: Vec::new(),
    };
    rt.update(move |s, tx| {
        crate::visor::con::<Papel>(s, tx, |p, s, pase, _| {
            p.recibir(s, pase, Box::new(Escaneada(4, vec![leido])));
        });
    });
    let p = papel(&mut rt);
    assert_eq!((p.leidas(), p.la_que_toca_leer()), ((12, 12), None));
    assert!(
        p.hallazgos.iter().any(|h| h.pagina == 4),
        "{:?}",
        p.hallazgos
    );
    let cajas = renglones(p.texto(4).expect("leída"), &(3..7));
    assert!(
        cajas.len() == 1 && cajas[0][0] > 0.15,
        "la palabra, y no el renglón: {cajas:?}"
    );
}

#[test]
fn una_en_blanco_no_se_lee_dos_veces() {
    let mut rt = banco();
    let p = papel(&mut rt);
    p.panel = Some(Panel::Buscar);
    p.textos.insert(0, Arc::default());
    rt.update(|s, tx| {
        crate::visor::con::<Papel>(s, tx, |p, s, pase, _| {
            p.recibir(s, pase, Box::new(Escaneada(0, Vec::new())));
        });
    });
    let p = papel(&mut rt);
    assert_eq!((p.leidas(), p.la_que_toca_leer()), ((12, 12), None));
}

#[test]
fn entera_pasa_hojas_de_lado_y_se_desplaza_de_arriba_abajo() {
    let mut rt = banco();
    dedos(&mut rt, 0.0, 0.0, GesturePhase::Began);
    for _ in 0..8 {
        dedos(&mut rt, -20.0, 0.0, GesturePhase::Moved);
    }
    assert_eq!(papel(&mut rt).hojeo.lejos(), -160.0);
    assert!(rt.find("fondo-que-pasa").is_some());
    // Devuelta a mitad.
    for _ in 0..7 {
        dedos(&mut rt, 20.0, 0.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 90);
    assert_eq!(
        (papel(&mut rt).va, papel(&mut rt).hojeo.fase()),
        (0, Fase::Quieta)
    );
    assert!(rt.find("fondo-que-pasa").is_none());

    dedos(&mut rt, 0.0, 0.0, GesturePhase::Began);
    for _ in 0..10 {
        dedos(&mut rt, -30.0, 0.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 120);
    assert_eq!(papel(&mut rt).va, 1);

    // De arriba abajo sigue siendo un desplazamiento.
    let antes = papel(&mut rt).bajado();
    dedos(&mut rt, 0.0, 0.0, GesturePhase::Began);
    for _ in 0..4 {
        dedos(&mut rt, 0.0, -30.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 10);
    assert!(papel(&mut rt).bajado() > antes);
    assert_eq!(papel(&mut rt).hojeo.fase(), Fase::Quieta);
}

#[test]
fn se_lee_en_voz_alta_y_la_pagina_va_con_la_voz() {
    let mut rt = banco();
    let falso = FakeSpeech::new();
    falso.set_voices(vec![
        SpeechVoice::new("es", "es", "es-ES").local_service(true),
    ]);
    papel(&mut rt).voz = Voz::de_mentira(Speech::fake(&falso));
    rt.key(KeyEvent::from(Key::Text("v".into())));
    vueltas(&mut rt, 2);
    assert!(papel(&mut rt).voz.leyendo());
    assert_eq!(falso.spoken()[0].text, "Las mareas de la ría");
    assert!(rt.find("mandos-voz").is_some(), "se puede parar");
    falso.emit_started();
    assert!(falso.emit_word(4..10));
    vueltas(&mut rt, 2);
    assert_eq!(papel(&mut rt).palabra_que_suena(0).len(), 1);
    // Hasta el último párrafo, y a la página siguiente.
    let suyos = papel(&mut rt).trozos(0).expect("párrafos").len();
    for _ in 0..suyos {
        falso.finish_active();
        vueltas(&mut rt, 2);
        falso.emit_started();
        falso.emit_word(0..2);
        vueltas(&mut rt, 2);
    }
    assert_eq!(papel(&mut rt).va, 1);
    rt.key(KeyEvent::from(Key::Text("v".into())));
    vueltas(&mut rt, 2);
    assert!(!papel(&mut rt).voz.leyendo());
}

#[test]
fn voiceover_recorre_la_pagina_por_parrafos() {
    let mut rt = banco();
    rt.set_system_screen_reader(true);
    vueltas(&mut rt, 4);
    let arbol = rt.accessibility_tree();
    let dichos = |papel: Role| -> Vec<&str> {
        arbol
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == papel)
            .filter_map(|(_, n)| n.value().or_else(|| n.label()))
            .collect()
    };
    assert!(dichos(Role::Heading).contains(&"Las mareas de la ría"));
    let parrafos = dichos(Role::Label);
    assert!(
        parrafos
            .iter()
            .any(|p| p.starts_with("La marea sube dos veces al día") && p.ends_with("del muelle.")),
        "{parrafos:?}"
    );
    // La página ya no repite todo su texto en su nombre.
    assert!(dichos(Role::Document).contains(&"Página 1"));
}

/// Un trozo se elige sin arrastrar: dos clics en la primera palabra y, con ⇧, otro donde acaba.
#[test]
fn con_mayusculas_y_un_clic_se_alarga_lo_seleccionado() {
    let una = || Seleccion {
        pagina: 1,
        ancla: 12,
        tramo: 10..15,
        donde: [0.0, 0.0],
        desde: 0.0,
        acabada: true,
    };
    let hasta = |clics: &[usize]| {
        let mut x = una();
        clics.iter().for_each(|i| x.alargar(*i));
        x.tramo
    };
    // La palabra entera sigue dentro, se vaya hacia donde se vaya.
    assert_eq!(hasta(&[30]), 10..31);
    assert_eq!(hasta(&[3]), 3..15);
    // Y se puede corregir: el principio no se mueve.
    assert_eq!(hasta(&[30, 20]), 10..21);
    assert_eq!(hasta(&[30, 40]), 10..41);
}

/// Lo que se está escribiendo en una marca se guarda con Escape y al cerrar. Al quitar otra, también.
#[test]
fn una_nota_a_medio_escribir_no_se_pierde() {
    type Salida = fn(&mut State, &mut Tx);
    let salidas: [(&str, Salida); 3] = [
        ("Escape", crate::visor::escapar),
        ("cerrar", |s, _| crate::visor::cerrar(s)),
        ("quitar otra", |s, tx| {
            crate::visor::con::<Papel>(s, tx, |p, s, _, _| p.quitar(s, 0));
        }),
    ];
    let marca = |pagina| Anotado {
        pagina,
        de: 0,
        a: 4,
        cajas: Vec::new(),
        como: Como::Resaltar,
        color: Rotulador::Sol,
        dice: "Las ".into(),
        nota: String::new(),
    };
    for (como, salir) in salidas {
        let mut rt = banco();
        let p = papel(&mut rt);
        p.notas.marcas = vec![marca(0), marca(1)];
        let clave = p.clave.clone();
        rt.update(move |s, tx| {
            crate::visor::con::<Papel>(s, tx, |p, s, _, tx| p.escribir_nota(s, tx, 1));
            s.visor.escribe = TextEdit::new("Esto lo pensé en el tren");
            salir(s, tx);
        });
        rt.state.entorno.fin_de_la_fila().recv().expect("escrito");
        let datos = rt.state.entorno.motores().store().apuntes(&clave);
        let datos = datos.expect("base").unwrap_or_default();
        let guardadas: Notas = serde_json::from_str(&datos).expect("json");
        let suya = guardadas.marcas.iter().find(|m| m.pagina == 1);
        assert_eq!(
            suya.map(|m| &*m.nota),
            Some("Esto lo pensé en el tren"),
            "{como}"
        );
    }
}

/// Le ponen una portada y le retocan una frase: cada marca va con su texto, y la que ya no está no se pierde.
#[test]
fn en_un_pdf_cambiado_las_marcas_van_con_su_texto() {
    let pagina = |texto: &str| PaginaPdf {
        texto: texto.to_owned(),
        letras: (0..texto.chars().count())
            .map(|i| [i as f32 / 100.0, 0.5, 0.01, 0.02])
            .collect(),
        ..PaginaPdf::default()
    };
    let marca = |pagina, de, dice: &str| Anotado {
        pagina,
        de,
        a: de + dice.chars().count(),
        cajas: vec![[0.0; 4]],
        como: Como::Resaltar,
        color: Rotulador::Sol,
        dice: dice.to_owned(),
        nota: format!("sobre {dice}"),
    };
    let mut notas = Notas {
        marcas: vec![
            marca(0, 0, "marea"),
            marca(1, 3, "ría"),
            marca(1, 20, "faro de antes"),
        ],
        mudado: true,
        ..Notas::default()
    };
    let ahora = [
        pagina("Portada"),
        pagina("marea y marea"),
        pagina("Hoy, la ría sube"),
    ];
    notas.reponer(3, |p| ahora.get(p as usize).cloned());
    let estan: Vec<(u32, usize, &str)> = notas
        .marcas
        .iter()
        .map(|m| (m.pagina, m.de, &*m.nota))
        .collect();
    assert_eq!(
        estan,
        [
            (1, 0, "sobre marea"),
            (1, 20, "sobre faro de antes"),
            (2, 8, "sobre ría"),
        ]
    );
    let caja = notas.marcas[2].cajas[0];
    assert!((caja[0] - 0.08).abs() < 1e-4, "{caja:?}");
    let escrito = serde_json::to_string(&notas).expect("json");
    assert!(!escrito.contains("mudado"), "solo se mira una vez");
}

/// Lo cambian mientras se lee: lo que se guarde a partir de ahí va con el archivo como es ahora.
#[test]
fn si_lo_cambian_mientras_se_lee_se_sigue_guardando_con_el() {
    let mut rt = banco();
    papel(&mut rt).clave = "pdf:1:1".to_owned();
    let s = &mut rt.state;
    s.visor.abierto.as_mut().expect("abierto").pase.clave = "pdf:1:1".to_owned();
    let ruta = std::path::PathBuf::from("/x/mareas.pdf");
    crate::continuar::aparecen(
        s,
        &[undaload_engines::store::Aparecido {
            de: ruta.clone(),
            a: ruta,
            antes: "pdf:1:1".to_owned(),
            ahora: "pdf:2:2".to_owned(),
        }],
    );
    assert_eq!(papel(&mut rt).clave, "pdf:2:2");
    crate::visor::cerrar(&mut rt.state);
    assert!(rt.state.visor.marcas.contains_key("pdf:2:2"));
}

/// Entrar en privado, abrir, salir y cerrar: no queda por dónde se iba. Al volver a abrirlo, sí.
#[test]
fn lo_abierto_en_privado_no_se_apunta_ni_al_salir_ni_al_cerrar() {
    for vuelto_a_abrir in [false, true] {
        let mut rt = banco();
        papel(&mut rt).clave = "pdf:1:1".to_owned();
        let s = &mut rt.state;
        s.visor.abierto.as_mut().expect("abierto").pase.clave = "pdf:1:1".to_owned();
        s.preferencias.privada = true;
        crate::visor::al_apagar_privada(s);
        s.preferencias.privada = false;
        if vuelto_a_abrir {
            // Es lo que hace el visor al ponerlo.
            s.visor.en_privado.remove("pdf:1:1");
        }
        crate::visor::cerrar(s);
        assert_eq!(s.visor.marcas.contains_key("pdf:1:1"), vuelto_a_abrir);
    }
}

/// La barra salía encima del puntero, y al seleccionar hacia abajo tapaba los renglones de arriba.
#[test]
fn la_barra_no_tapa_lo_que_se_acaba_de_seleccionar() {
    for (de, a) in [(190.0, 218.0), (218.0, 190.0), (190.0, 190.0)] {
        let mut rt = banco();
        rt.pointer_move(430.0, de);
        rt.pointer_down(430.0, de);
        rt.pointer_move(560.0, a);
        rt.pointer_up(560.0, a);
        vueltas(&mut rt, 3);
        assert!(papel(&mut rt).seleccion.is_some(), "{de} a {a}");
        let piezas = rt.elements();
        let barra = piezas
            .iter()
            .find(|e| e.key.as_deref() == Some("barra-papel-seleccion"));
        let [_, y, _, alto] = barra.expect("sale la barra").rect;
        let (arriba, abajo) = (f32::min(de, a) - 6.0, f32::max(de, a) + 6.0);
        assert!(y + alto <= arriba || y >= abajo, "{de} a {a}: {y} {alto}");
    }
}

/// «iv» lleva a la que lo pone, y un número a la que lo lleva impreso antes que a la de ese puesto. Sin números impresos, todo
/// sigue como estaba.
#[test]
fn se_escribe_el_numero_impreso_y_se_va_a_esa_pagina() {
    let mut rt = banco();
    let p = papel(&mut rt);
    assert_eq!(
        (p.por_donde_va(false), p.numero(3)),
        ("1 de 12".into(), "4".into())
    );
    let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
    rt.update(|s, _| muestras::pdf(s, "numeros"));
    vueltas(&mut rt, 4);
    let p = papel(&mut rt);
    assert_eq!(p.por_donde_va(false), "Página iv, 4 de 12");
    assert_eq!(p.por_donde_va(true), "iv, 4 de 12");
    for (escrito, pagina) in [
        ("II", Some(1)),
        ("6", Some(9)),
        (" 12 ", Some(11)),
        ("13", None),
        ("", None),
    ] {
        assert_eq!(p.la_escrita(escrito), pagina, "{escrito}");
    }
    rt.click("numero-de-papel");
    vueltas(&mut rt, 3);
    for letra in ["i", "i"] {
        rt.key(KeyEvent::from(Key::Text(letra.into())));
    }
    vueltas(&mut rt, 1);
    rt.key(KeyEvent::from(Key::Enter));
    vueltas(&mut rt, 3);
    let p = papel(&mut rt);
    assert!(p.ir_a.is_none());
    assert_eq!((p.va, p.vuelta.as_slice()), (1, &[3][..]));
}

/// Lo que se escribe en un campo se guarda al dejarlo, con el tabulador, con Intro o cerrando el PDF; una casilla cambia al
/// pulsarla.
#[test]
fn un_formulario_se_rellena_en_su_pagina() {
    let abrir = || {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            muestras::pdf(s, "formulario");
        });
        vueltas(&mut rt, 4);
        rt
    };
    let vale = |rt: &mut Runtime<State>, campo: &str| papel(rt).notas.rellenos.get(campo).cloned();
    let mut rt = abrir();
    // Con el tabulador se guarda y se pasa al siguiente, que llega elegido entero: lo que se escribe va en su lugar.
    rt.click("campo-0-0");
    vueltas(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Text("Eva".into())));
    vueltas(&mut rt, 1);
    rt.key(KeyEvent::from(Key::Tab));
    vueltas(&mut rt, 3);
    assert_eq!(vale(&mut rt, "Nombre y apellidos").as_deref(), Some("Eva"));
    rt.key(KeyEvent::from(Key::Text("Mayor, 3".into())));
    vueltas(&mut rt, 1);
    rt.key(KeyEvent::from(Key::Tab));
    vueltas(&mut rt, 2);
    assert_eq!(vale(&mut rt, "Dirección").as_deref(), Some("Mayor, 3"));
    assert!(rt.find("campo-0-1-escrito").is_none());
    rt.click("campo-0-2");
    vueltas(&mut rt, 2);
    assert_eq!(vale(&mut rt, "Vive en el puerto").as_deref(), Some(""));
    rt.click("campo-0-2");
    vueltas(&mut rt, 2);
    assert_eq!(vale(&mut rt, "Vive en el puerto").as_deref(), Some("Sí"));

    // Con el ratón se sigue por donde acababa.
    rt.click("campo-0-0");
    vueltas(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Text(" Ría".into())));
    vueltas(&mut rt, 1);
    rt.key(KeyEvent::from(Key::Enter));
    vueltas(&mut rt, 2);
    assert_eq!(
        vale(&mut rt, "Nombre y apellidos").as_deref(),
        Some("Eva Ría")
    );
    assert!(
        papel(&mut rt).vez >= 4,
        "cada cambio pide la página otra vez"
    );

    // Escape cierra el campo y guarda lo que hubiera, sin cerrar el PDF.
    let mut rt = abrir();
    rt.click("campo-0-1");
    vueltas(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Text(" bis".into())));
    vueltas(&mut rt, 1);
    rt.update(crate::visor::escapar);
    vueltas(&mut rt, 2);
    assert_eq!(
        vale(&mut rt, "Dirección").as_deref(),
        Some("Ribeira, 3 bis")
    );
}

#[test]
fn una_copia_no_va_encima_del_original() {
    let base = std::env::temp_dir().join(format!("undaload-original-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("carpeta");
    let (a, b) = (base.join("a.pdf"), base.join("b.pdf"));
    std::fs::write(&a, "x").expect("escribir");
    std::os::unix::fs::symlink(&a, &b).expect("enlace");
    let son = [
        es_el_mismo(&a, &a),
        es_el_mismo(&a, &b),
        es_el_mismo(&a, &base.join("c.pdf")),
    ];
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(son, [true, true, false]);
}

/// Una copia cambiada pierde la firma: se dice antes de sacarla.
#[test]
fn de_uno_firmado_se_dice_que_la_copia_ya_no_lo_ira() {
    let mut rt = banco();
    let firmada = |rt: &mut Runtime<State>| {
        let v = abierto_como::<Papel>(&mut rt.state).expect("abierto");
        v.notas.rellenos.insert("a".into(), "b".into());
        let v = crate::visor::de_abierto::<Papel>(&rt.state).expect("abierto");
        let hay = v.lineas(&rt.state);
        let suya = hay.iter().find(|l| l.id == "guardar").expect("se guarda");
        suya.nombre.contains("firmada")
    };
    assert!(!firmada(&mut rt));
    papel(&mut rt).datos.as_mut().expect("datos").firmado = true;
    assert!(firmada(&mut rt));
}

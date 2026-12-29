use rune::rune_a11y::Role;
use rune::{Env, Key, Runtime};
use undaload_engines::taller::lectura::{Celda, Parrafo};

use super::super::muestras::{self, Libro as Que};
use super::*;
use crate::visor::abierto_como;
use crate::visor::hojear::Fase;

/// El lector con «Don Quijote», ya compuesto.
fn banco(que: Que) -> Runtime<State> {
    let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
    rt.update(move |s, _| {
        s.foco = None;
        muestras::libro(s, que);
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

fn lector(rt: &mut Runtime<State>) -> &mut Lector {
    abierto_como::<Lector>(&mut rt.state).expect("abierto")
}

/// Capítulo y primera columna de lo que se lee.
fn donde(rt: &mut Runtime<State>) -> (u32, usize) {
    let l = lector(rt);
    let c = l.capitulo().expect("compuesto").clone();
    (l.sitio.capitulo, l.primera(&c))
}

fn dedos(rt: &mut Runtime<State>, dx: f32, fase: GesturePhase) {
    let mut ev = WheelEvent::new(dx, 0.0).at(560.0, 370.0).phase(fase);
    ev.precise = true;
    rt.wheel_event(ev);
    vueltas(rt, 1);
}

fn ir(rt: &mut Runtime<State>, sitio: Sitio) {
    rt.update(move |s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| _ = l.ir(s, sitio));
    });
    vueltas(rt, 2);
}

fn capitulo(capitulo: u32) -> Sitio {
    Sitio {
        capitulo,
        ..Sitio::default()
    }
}

/// Esa página está montada, entera o sus dos mitades por separado.
fn se_ve(rt: &Runtime<State>, (capitulo, columna): (u32, usize)) -> bool {
    ["", "-a", "-b"].iter().any(|parte| {
        rt.find(&format!("pagina-{capitulo}-{columna}{parte}"))
            .is_some()
    })
}

#[test]
fn la_pagina_va_con_los_dedos_y_se_puede_devolver_a_mitad() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    let aqui = donde(&mut rt);
    assert!(!se_ve(&rt, (3, 2)), "quieta, solo está la que se lee");
    dedos(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..8 {
        dedos(&mut rt, -40.0, GesturePhase::Moved);
    }
    assert_eq!(lector(&mut rt).hojeo.lejos(), -320.0);
    assert!(se_ve(&rt, (3, 2)), "asoma la siguiente");
    // Con el dedo parado, se queda donde está.
    vueltas(&mut rt, 30);
    assert_eq!(lector(&mut rt).hojeo.lejos(), -320.0);
    for _ in 0..8 {
        dedos(&mut rt, 38.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 90);
    assert_eq!(donde(&mut rt), aqui, "se ha devuelto");
    assert_eq!(lector(&mut rt).hojeo.fase(), Fase::Quieta);

    dedos(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..10 {
        dedos(&mut rt, -40.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, GesturePhase::Ended);
    assert_eq!(donde(&mut rt), (3, 2));
    assert_eq!(
        lector(&mut rt).hojeo.fase(),
        Fase::Anterior,
        "sigue pasando desde donde se soltó"
    );
    vueltas(&mut rt, 120);
    assert_eq!(lector(&mut rt).hojeo.fase(), Fase::Quieta);
    assert!(!se_ve(&rt, aqui));
}

#[test]
fn la_vecina_puede_ser_de_otro_capitulo_y_lleva_lo_suyo() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(8));
    let anterior = lector(&mut rt).vecina(false).expect("la del capítulo VII");
    assert_eq!(anterior.0, 7);
    dedos(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..6 {
        dedos(&mut rt, 40.0, GesturePhase::Moved);
    }
    assert!(se_ve(&rt, anterior));
    // Sus párrafos llevan el número de su capítulo, y no el del que se lee.
    let c = lector(&mut rt).compuesto(7).expect("compuesto").clone();
    let bloque = c.entre(&c.trozo(anterior.1)).start;
    assert!(rt.find(&clave_de(7, bloque, anterior.1)).is_some());
    dedos(&mut rt, 60.0, GesturePhase::Moved);
    dedos(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 120);
    assert_eq!(donde(&mut rt), anterior);
}

#[test]
fn con_el_teclado_no_se_anima_y_con_reducir_movimiento_tampoco() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    rt.key(KeyEvent::from(Key::Right));
    vueltas(&mut rt, 1);
    assert_eq!(donde(&mut rt), (3, 2));
    assert_eq!(lector(&mut rt).hojeo.fase(), Fase::Quieta);
    rt.set_system_reduced_motion(true);
    vueltas(&mut rt, 2);
    rt.click("orilla-izquierda");
    vueltas(&mut rt, 1);
    assert_eq!(donde(&mut rt), (3, 0));
    assert_eq!(lector(&mut rt).hojeo.fase(), Fase::Quieta);
}

#[test]
fn un_margen_pasa_con_un_clic_y_arrastrado_lleva_la_hoja() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    rt.click("orilla-derecha");
    vueltas(&mut rt, 2);
    assert_eq!(donde(&mut rt), (3, 2));
    assert_eq!(
        lector(&mut rt).hojeo.fase(),
        Fase::Anterior,
        "se la ve pasar"
    );
    vueltas(&mut rt, 120);
    // Cogida por el margen, llevada un poco y devuelta.
    rt.pointer_move(1100.0, 400.0);
    rt.pointer_down(1100.0, 400.0);
    for x in [1000.0, 900.0, 800.0, 900.0, 1000.0, 1080.0] {
        rt.pointer_move(x, 400.0);
        vueltas(&mut rt, 2);
    }
    vueltas(&mut rt, 20);
    rt.pointer_up(1080.0, 400.0);
    vueltas(&mut rt, 90);
    assert_eq!(donde(&mut rt), (3, 2), "ni pasa ni cuenta como un clic");
}

#[test]
fn se_abre_por_el_libro_y_tambien_si_solo_se_vio_la_licencia() {
    let comienzo = Sitio {
        capitulo: 2,
        bloque: 1,
        byte: 0,
    };
    let abrir = |donde: Option<&str>| {
        let s = State::default();
        let pase = Pase {
            descarga: None,
            especie: crate::visor::Especie::Libro,
            titulo: String::new(),
            hermanos: vec!["/tmp/x.epub".into()],
            puesto: 0,
            clave: String::new(),
            marca: donde.map(|donde| Marca {
                parte: 0,
                de: 1000,
                donde: donde.to_owned(),
            }),
            cierra: false,
        };
        let libro = Libro {
            comienzo,
            ..muestras::quijote()
        };
        Lector::nuevo(
            &s,
            &pase,
            libro,
            None,
            "x.epub".to_owned(),
            Apuntes::default(),
        )
        .sitio
    };
    assert_eq!(abrir(None), comienzo);
    assert_eq!(abrir(Some("0/0/0")), comienzo);
    assert_eq!(abrir(Some("5/3/0")).capitulo, 5, "por donde se iba");
}

#[test]
fn voiceover_lee_la_pagina_por_parrafos_con_sus_titulos_y_una_sola_vez() {
    let mut rt = banco(Que::Pagina);
    let arbol = rt.accessibility_tree();
    let dicho = |papel: Role| -> Vec<String> {
        arbol
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == papel)
            .filter_map(|(_, n)| n.value().or_else(|| n.label()).map(str::to_owned))
            .collect()
    };
    let titulos = dicho(Role::Heading);
    assert!(titulos.iter().any(|t| t == "Capítulo VIII"), "{titulos:?}");
    let parrafos = dicho(Role::Label);
    let con = |que: &str| parrafos.iter().filter(|p| p.contains(que)).count();
    assert_eq!(
        con("descubrieron treinta o cuarenta molinos"),
        1,
        "{parrafos:?}"
    );
    assert_eq!(
        con("amigo Sancho Panza"),
        1,
        "sin el guion de fin de renglón"
    );
    assert!(!parrafos.iter().any(|p| p.contains(['\u{ad}', '\u{2003}'])));

    // Un párrafo que sigue en la otra columna se dice una vez: cada parte, en la suya.
    let partido = (1..8).find_map(|capitulo| {
        ir(&mut rt, self::capitulo(capitulo));
        let c = lector(&mut rt).capitulo().expect("compuesto").clone();
        (0..c.columnas() - 1).step_by(2).find_map(|i| {
            let sigue = c.entre(&c.trozo(i + 1)).start;
            (c.entre(&c.trozo(i)).end > sigue).then(|| (c.sitio(capitulo, i), sigue))
        })
    });
    let (sitio, partido) = partido.expect("hay un párrafo partido en la muestra");
    ir(&mut rt, sitio);
    let l = lector(&mut rt);
    let entero = l.libro.capitulos[sitio.capitulo as usize].bloques[partido]
        .texto()
        .expect("es texto")
        .to_owned();
    let arbol = rt.accessibility_tree();
    let oido: String = arbol
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .filter_map(|(_, n)| n.value())
        .collect::<Vec<_>>()
        .join(" ");
    let fin: String = entero
        .chars()
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let principio: String = entero.chars().take(12).collect();
    for trozo in [principio, fin] {
        assert!(oido.contains(&trozo), "falta «{trozo}» en «{oido}»");
    }
    // Entre las dos partes suman el párrafo, y no dos.
    let suyos: usize = arbol
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .filter_map(|(_, n)| n.value())
        .filter(|v| entero.contains(v.trim()))
        .filter(|v| v.len() > 24)
        .map(|v| v.trim().len())
        .sum();
    assert!(suyos <= entero.len() + 2, "{suyos} de {}", entero.len());
}

#[test]
fn al_pasar_pagina_voiceover_sigue_por_su_primer_parrafo() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    lector(&mut rt).por_oir = true;
    rt.update(|_, tx| tx.request_poll());
    rt.frame(1.0 / 60.0);
    let arbol = rt.accessibility_tree();
    let suyo = arbol.nodes.iter().find(|(id, _)| *id == arbol.focus);
    let dicho = suyo.and_then(|(_, n)| n.value().or_else(|| n.label()));
    assert_eq!(dicho, Some("Capítulo III"));
}

#[test]
fn el_libro_abre_hoja_aunque_la_licencia_vaya_en_su_mismo_archivo() {
    let con = |corte| Pliegos { n: 2, corte };
    // Tres columnas de licencia y ocho de libro: 0-1, 2, 3-4, 5-6, 7-8, 9-10.
    let p = con(3);
    let hojas: Vec<_> = (0..11).map(|c| p.primera(c)).collect();
    assert_eq!(hojas, [0, 0, 2, 3, 3, 5, 5, 7, 7, 9, 9]);
    assert_eq!((p.fin(0), p.fin(2), p.fin(3)), (2, 3, 5));
    assert_eq!((p.hojas_hasta(3), p.hojas_hasta(11)), (2, 6));
    let p = con(0);
    assert_eq!((p.primera(5), p.fin(4), p.hojas_hasta(5)), (4, 6, 3));

    let mut rt = banco(Que::Pagina);
    let comienzo = Sitio {
        capitulo: 3,
        bloque: 5,
        byte: 0,
    };
    {
        let l = lector(&mut rt);
        let mut libro = (*l.libro).clone();
        libro.comienzo = comienzo;
        if let Bloque::Parrafo(p) = &mut libro.capitulos[3].bloques[5] {
            p.salto = true;
        }
        l.libro = Arc::new(libro);
        l.compuestos.clear();
        l.pedidos.clear();
        l.contando = false;
    }
    ir(&mut rt, comienzo);
    let l = lector(&mut rt);
    let c = l.capitulo().expect("compuesto").clone();
    let va = l.primera(&c);
    assert_eq!(va, c.columna(comienzo), "abre la hoja");
    let paginas = l.paginas().expect("contadas");
    // La de antes es la licencia, y desde ella se vuelve aquí.
    rt.key(KeyEvent::from(Key::Left));
    vueltas(&mut rt, 2);
    assert_eq!(donde(&mut rt).1, 0);
    assert_eq!(
        lector(&mut rt).paginas().expect("contadas").0 + 1,
        paginas.0
    );
    rt.key(KeyEvent::from(Key::Right));
    vueltas(&mut rt, 2);
    assert_eq!(donde(&mut rt), (3, va));
}

#[test]
fn un_golpe_rapido_pasa_aunque_llegue_todo_en_un_fotograma() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    let mut t = 10.0;
    let mut dedos = |rt: &mut Runtime<State>, dx: f32, fase| {
        let mut ev = WheelEvent::new(dx, 0.0).at(560.0, 370.0).phase(fase);
        (ev.precise, ev.time) = (true, Some(t));
        t += 0.008;
        rt.wheel_event(ev);
    };
    dedos(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..8 {
        dedos(&mut rt, -14.0, GesturePhase::Moved);
    }
    dedos(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 90);
    assert_eq!(donde(&mut rt), (3, 2));
}

#[test]
fn mientras_pasa_no_hay_nada_que_pulsar_ni_que_oir() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    let enlaces = |rt: &Runtime<State>| {
        let arbol = rt.accessibility_tree();
        let hay = arbol.nodes.iter().filter(|(_, n)| n.role() == Role::Link);
        hay.count()
    };
    assert!(enlaces(&rt) > 0, "la llamada a la nota");
    for pasar in [Pasar::Desliza, Pasar::Curva] {
        lector(&mut rt).gusto.pasar = pasar;
        dedos(&mut rt, 0.0, GesturePhase::Began);
        dedos(&mut rt, -200.0, GesturePhase::Moved);
        vueltas(&mut rt, 1);
        assert_eq!(enlaces(&rt), 0, "{pasar:?}");
        dedos(&mut rt, 200.0, GesturePhase::Moved);
        vueltas(&mut rt, 20);
        dedos(&mut rt, 0.0, GesturePhase::Ended);
        vueltas(&mut rt, 90);
        assert!(enlaces(&rt) > 0, "posada, vuelve a ser suya");
    }
}

#[test]
fn de_arriba_abajo_pasa_una_y_al_levantar_los_dedos_no_la_devuelve() {
    let mut rt = banco(Que::Pagina);
    ir(&mut rt, capitulo(3));
    let primera = lector(&mut rt).paginas().expect("contadas").0;
    let alto = |rt: &mut Runtime<State>, dy: f32, fase| {
        let mut ev = WheelEvent::new(0.0, dy).at(560.0, 370.0).phase(fase);
        ev.precise = true;
        rt.wheel_event(ev);
        vueltas(rt, 1);
    };
    // Corto, normal y con ganas: siempre una.
    for (vez, movimientos) in [(1, 7), (2, 8), (3, 20)] {
        alto(&mut rt, 0.0, GesturePhase::Began);
        for _ in 0..movimientos {
            alto(&mut rt, -10.0, GesturePhase::Moved);
        }
        alto(&mut rt, 0.0, GesturePhase::Ended);
        vueltas(&mut rt, 90);
        let l = lector(&mut rt);
        let va = l.paginas().expect("contadas").0;
        assert_eq!(va, primera + vez, "{movimientos} movimientos");
    }
    // Y hacia arriba, la de antes.
    alto(&mut rt, 0.0, GesturePhase::Began);
    for _ in 0..8 {
        alto(&mut rt, 10.0, GesturePhase::Moved);
    }
    alto(&mut rt, 0.0, GesturePhase::Ended);
    vueltas(&mut rt, 90);
    assert_eq!(lector(&mut rt).paginas().expect("contadas").0, primera + 2);
}

/// Al pasar de la última página se dice que se ha acabado y qué viene; hacia atrás, o con Escape, se vuelve a ella.
#[test]
fn pasada_la_ultima_pagina_se_ve_el_final() {
    let mut rt = banco(Que::Pagina);
    let ultimo = lector(&mut rt).libro.capitulos.len() as u32 - 1;
    ir(
        &mut rt,
        Sitio {
            capitulo: ultimo,
            bloque: u32::MAX,
            byte: 0,
        },
    );
    vueltas(&mut rt, 3);
    let al_final = donde(&mut rt);
    assert!(lector(&mut rt).al_final() && rt.find("fin-del-libro").is_none());
    for volver in ["atras", "escape"] {
        rt.key(Key::Right.into());
        vueltas(&mut rt, 2);
        assert!(rt.find("fin-del-libro").is_some(), "{volver}");
        // Otra vez adelante no hace nada: nunca salta solo.
        rt.key(Key::Right.into());
        vueltas(&mut rt, 2);
        assert!(rt.find("fin-del-libro").is_some());
        rt.key(
            if volver == "atras" {
                Key::Left
            } else {
                Key::Escape
            }
            .into(),
        );
        vueltas(&mut rt, 2);
        assert!(rt.find("fin-del-libro").is_none(), "{volver}");
        assert_eq!(donde(&mut rt), al_final);
    }
}

/// Quitar lo que se trajo de otra app con su libro abierto: el lector también lo suelta, y no lo vuelve a guardar.
#[test]
fn lo_traido_que_se_quita_no_vuelve_con_el_libro_abierto() {
    let mut rt = banco(Que::Pagina);
    let (antes, clave) = {
        let l = lector(&mut rt);
        assert!(l.apuntes.subrayados.len() >= 2, "la muestra trae dos");
        l.apuntes.subrayados[0].vino = Some(7);
        l.escribiendo = Some(Escribiendo::Nota(1));
        (l.apuntes.subrayados.clone(), l.clave.clone())
    };
    rt.update(|s, _| {
        crate::visor::documento::traidos::soltar_en_el_abierto(s, &HashSet::from([7]));
    });
    let l = lector(&mut rt);
    assert_eq!(l.apuntes.subrayados, antes[1..]);
    assert!(l.escribiendo.is_none());
    // Lo que se guarda al subrayar otra cosa sale de aquí.
    rt.state.entorno.fin_de_la_fila().recv().expect("escrito");
    let datos = rt.state.entorno.motores().store().apuntes(&clave);
    let datos = datos.expect("base").expect("guardado");
    assert!(!datos.contains("\"vino\""), "{datos}");
}

/// Solo se tira lo que se quita a propósito: con Escape, abriendo un panel o cerrando el libro, la nota se guarda.
#[test]
fn una_nota_a_medio_escribir_no_se_pierde() {
    type Salida = fn(&mut State, &mut Tx);
    let salidas: [(&str, Salida); 4] = [
        ("Escape", crate::visor::escapar),
        ("un panel", |s, tx| {
            crate::visor::con::<Lector>(s, tx, |l, s, _, tx| l.abrir(s, tx, Panel::Indice));
        }),
        ("otra nota", |s, tx| {
            crate::visor::con::<Lector>(s, tx, |l, s, _, tx| l.escribir_nota(s, tx, 1));
        }),
        ("cerrar", |s, _| crate::visor::cerrar(s)),
    ];
    for (como, salir) in salidas {
        let mut rt = banco(Que::Pagina);
        let clave = lector(&mut rt).clave.clone();
        rt.update(move |s, tx| {
            crate::visor::con::<Lector>(s, tx, |l, s, _, tx| l.escribir_nota(s, tx, 0));
            s.visor.escribe = TextEdit::new("Esto lo pensé en el tren");
            salir(s, tx);
        });
        assert_eq!(rt.state.visor.abierto.is_some(), como != "cerrar", "{como}");
        rt.state.entorno.fin_de_la_fila().recv().expect("escrito");
        let datos = rt.state.entorno.motores().store().apuntes(&clave);
        let datos = datos.expect("base").unwrap_or_default();
        assert!(
            datos.contains("Esto lo pensé en el tren"),
            "{como}: {datos}"
        );
    }
}

/// Los apuntes que dejó otra versión no se ven, y subrayar algo encima los borraba.
#[test]
fn los_apuntes_que_no_se_entienden_se_apartan() {
    let store = Store::en_memoria().expect("base");
    let raros = r#"{"subrayados":"de otra manera"}"#;
    store
        .guardar_apuntes("epub:1:1", Some(raros), 1)
        .expect("base");
    for (cuando, datos) in [(5, "{}"), (6, r#"{"traidos":true}"#)] {
        guardar_en::<Apuntes>(&store, "epub:1:1", Some(datos), cuando).expect("guarda");
        assert_eq!(
            store.apuntes("epub:1:1").expect("base").as_deref(),
            Some(datos)
        );
    }
    let todos = store.todos_los_apuntes().expect("base");
    let raros = ("epub:1:1#sin-leer-5".to_owned(), raros.to_owned());
    assert!(todos.len() == 2 && todos.contains(&raros), "{todos:?}");

    let mut s = State::default();
    assert!(entendidos::<Apuntes>(&mut s, "").vacio() && s.aviso.is_none());
    assert!(entendidos::<Apuntes>(&mut s, &raros.1).vacio() && s.aviso.is_some());
}

/// Cambia el libro por un texto largo de un solo capítulo. Da la forma de ahora y el capítulo entero.
fn con_uno_largo(rt: &mut Runtime<State>) -> (Forma, Compuesto) {
    let frase = "El faro alumbra la costa cada doce segundos, y quien lo cuida apunta la hora.";
    let parrafos = (0..5_000).map(|i| {
        Bloque::Parrafo(undaload_engines::taller::lectura::Parrafo {
            texto: format!("{i}. {frase}"),
            ..Default::default()
        })
    });
    let l = lector(rt);
    let mut libro = (*l.libro).clone();
    libro.capitulos.truncate(1);
    libro.capitulos[0].bloques = parrafos.collect();
    (libro.comienzo, libro.indice) = (Sitio::default(), Vec::new());
    l.letras = libro.letras();
    l.libro = Arc::new(libro);
    l.apuntes = Apuntes::default();
    assert!(l.es_largo(0));
    let forma = l.forma.expect("medido");
    let c = &l.libro.capitulos[0];
    (forma, componer(c, &[], &forma, &|| true).expect("entero"))
}

/// Lo deja en ese sitio y sin componer. Desde aquí, lo que se compone aparte se trae a mano, con [`llega`].
fn sin_nada_compuesto(rt: &mut Runtime<State>, sitio: Sitio) {
    let l = lector(rt);
    (l.sitio, l.cuenta, l.contando) = (sitio, None, false);
    l.compuestos.clear();
    l.en_el_acto = false;
    l.pedidos = HashSet::from([0]);
    l.trozo = Some(sitio);
    l.por_llevar = true;
}

fn llega(rt: &mut Runtime<State>, c: Compuesto) {
    rt.update(move |s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| l.llega_compuesto(s, 0, c));
    });
    vueltas(rt, 3);
}

/// Sin páginas, lo de antes de donde se está llega encima y lo de después, debajo: la línea que se lee no se mueve.
#[test]
fn en_seguido_no_se_mueve_la_linea_al_llegar_el_resto() {
    let mut rt = banco(Que::Pagina);
    rt.update(|s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| {
            l.cambiar(s, |g| g.reparto = Reparto::Seguido);
        });
    });
    vueltas(&mut rt, 3);
    let (forma, entero) = con_uno_largo(&mut rt);
    let capitulo = lector(&mut rt).libro.capitulos[0].clone();
    // Dónde se ve cada párrafo de los que caben en la ventana.
    let se_ven = |rt: &Runtime<State>| -> Vec<(String, f32)> {
        let hay = rt.elements().into_iter().filter(|e| {
            let clave = e.key.as_deref().unwrap_or_default();
            clave.starts_with("bloque-") && e.rect[1] > 100.0 && e.rect[1] < 600.0
        });
        hay.map(|e| (e.key.map(|k| k.to_string()).unwrap_or_default(), e.rect[1]))
            .collect()
    };
    for bloque in [0, 2_000, 4_990] {
        let aqui = Sitio {
            bloque,
            ..Sitio::default()
        };
        sin_nada_compuesto(&mut rt, aqui);
        let trozo =
            super::super::pagina::componer_alrededor(&capitulo, &[], &forma, aqui, &|| true);
        llega(&mut rt, trozo.expect("trozo"));
        // Se baja, o se sube si ya no hay más, sin acabar justo en una línea.
        let baja = if bloque > 4_000 { 211.0 } else { -211.0 };
        for _ in 0..3 {
            let mut ev = WheelEvent::new(0.0, baja).at(560.0, 370.0);
            ev.precise = true;
            rt.wheel_event(ev);
            vueltas(&mut rt, 2);
        }
        let antes = se_ven(&rt);
        assert!(antes.len() > 4, "{bloque}: {antes:?}");
        assert!(antes.iter().all(|(k, _)| k != "bloque-0"), "se ha movido");
        let sitio = lector(&mut rt).sitio;
        assert!(!lector(&mut rt).capitulo().is_some_and(|c| c.entero()));
        llega(&mut rt, entero.clone());
        assert!(lector(&mut rt).capitulo().is_some_and(|c| c.entero()));
        let ahora = se_ven(&rt);
        for (clave, y) in &antes {
            let suyo = ahora.iter().find(|(k, _)| k == clave).map(|(_, y)| *y);
            assert!(
                suyo.is_some_and(|suyo| (suyo - y).abs() < 1.0),
                "{bloque}, {clave}: de {y} a {suyo:?}"
            );
        }
        assert_eq!(lector(&mut rt).sitio, sitio, "{bloque}");
    }
}

/// Un texto de muchos megas tardaba segundos en enseñar la primera página.
#[test]
fn de_uno_muy_largo_se_lee_un_trozo_mientras_llega_el_resto() {
    let mut rt = banco(Que::Pagina);
    let (forma, entero) = con_uno_largo(&mut rt);
    // Se quedó en la página 41, que abre hoja.
    let aqui = entero.sitio(0, 40);
    sin_nada_compuesto(&mut rt, aqui);
    let capitulo = lector(&mut rt).libro.capitulos[0].clone();
    let trozo = |en| super::super::pagina::componer_alrededor(&capitulo, &[], &forma, en, &|| true);
    llega(&mut rt, trozo(aqui).expect("trozo"));
    let se_lee = |rt: &mut Runtime<State>| {
        let l = lector(rt);
        let c = l.capitulo().expect("compuesto").clone();
        let va = l.primera(&c);
        (c.sitio(0, va), c.sitio(0, va + 1), l.avance())
    };
    let antes = se_lee(&mut rt);
    assert_eq!(antes.0, aqui);
    assert!(lector(&mut rt).repartiendo() && lector(&mut rt).paginas().is_none());
    assert!(!lector(&mut rt).al_final());
    // Atrás y adelante, dentro de lo que hay.
    rt.key(KeyEvent::from(Key::Right));
    vueltas(&mut rt, 1);
    assert_eq!(se_lee(&mut rt).0, entero.sitio(0, 42));
    rt.key(KeyEvent::from(Key::Left));
    vueltas(&mut rt, 1);
    assert_eq!(se_lee(&mut rt), antes);
    // El trozo de otro sitio que llegue tarde no vale.
    llega(&mut rt, trozo(entero.sitio(0, 200)).expect("trozo"));
    assert_eq!(se_lee(&mut rt), antes);
    // Llega el resto: ni la página, ni lo que se lleva leído, se mueven.
    llega(&mut rt, entero.clone());
    assert_eq!(se_lee(&mut rt), antes);
    assert!(lector(&mut rt).capitulo().is_some_and(|c| c.entero()));
    // Y un trozo rezagado no lo cambia.
    llega(&mut rt, trozo(aqui).expect("trozo"));
    assert!(lector(&mut rt).capitulo().is_some_and(|c| c.entero()));
}

/// Uno de verdad, con los hilos de verdad:
/// `UNDALOAD_TEXTO=ruta cargo test -p undaload-ui --lib uno_largo_de_verdad -- --ignored --nocapture`
#[test]
#[ignore = "pide un texto largo: UNDALOAD_TEXTO=ruta"]
fn uno_largo_de_verdad() {
    use undaload_engines::taller::lectura::{Lectura, leer};
    let ruta = std::env::var_os("UNDALOAD_TEXTO").expect("UNDALOAD_TEXTO");
    let mut archivo = std::fs::File::open(ruta).expect("se abre");
    let Ok(Lectura::Libro(libro)) = leer(&mut archivo, "largo.txt") else {
        panic!("no es un texto seguido");
    };
    let libro = Arc::new(*libro);
    let mut entero: Option<Arc<Compuesto>> = None;
    for parte in [0.0_f32, 0.37, 0.81] {
        for con_la_barra in [false, true] {
            let mut rt = banco(Que::Pagina);
            let sitio = {
                let l = lector(&mut rt);
                l.letras = libro.letras();
                l.libro = Arc::clone(&libro);
                l.apuntes = Apuntes::default();
                l.compuestos.clear();
                l.pedidos.clear();
                (l.cuenta, l.contando, l.trozo) = (None, false, None);
                l.en_el_acto = false;
                l.vigente.fetch_add(1, Ordering::Relaxed);
                l.sitio = l.en_la_parte(parte);
                // Donde se dejó es el principio de una hoja; a donde lleva la barra, no.
                if let Some(c) = entero.as_ref().filter(|_| !con_la_barra) {
                    l.sitio = c.sitio(l.sitio.capitulo, c.columna(l.sitio) / 2 * 2);
                }
                l.sitio
            };
            let empieza = std::time::Instant::now();
            rt.update(|s, tx| {
                crate::visor::con::<Lector>(s, tx, |l, s, _, _| l.pedir(s));
            });
            let hasta = |rt: &mut Runtime<State>, listo: &dyn Fn(&Lector) -> bool| {
                while !listo(lector(rt)) {
                    assert!(empieza.elapsed().as_secs() < 300, "no llega");
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    vueltas(rt, 1);
                }
                empieza.elapsed()
            };
            let se_lee = |l: &Lector| {
                let c = l.capitulo().expect("compuesto");
                let va = l.primera(c);
                (
                    c.sitio(l.sitio.capitulo, va),
                    c.sitio(l.sitio.capitulo, va + 1),
                    l.avance(),
                )
            };
            let primera = hasta(&mut rt, &|l| l.capitulo().is_some());
            let antes = se_lee(lector(&mut rt));
            assert!(!lector(&mut rt).capitulo().is_some_and(|c| c.entero()));
            // La barra puede caer a mitad de un renglón: se ve entero.
            assert!(antes.0.bloque == sitio.bloque && antes.0.byte <= sitio.byte);
            let todo = hasta(&mut rt, &|l| l.capitulo().is_some_and(|c| c.entero()));
            assert_eq!(se_lee(lector(&mut rt)), antes, "{parte} {con_la_barra}");
            let contadas = hasta(&mut rt, &|l| l.paginas().is_some());
            assert_eq!(se_lee(lector(&mut rt)), antes, "{parte} {con_la_barra}");
            println!(
                "{parte} con la barra: {con_la_barra} · primera {primera:.0?} · todo {todo:.1?} · contadas {contadas:.1?} · {:?}",
                lector(&mut rt).paginas()
            );
            entero = entero.or_else(|| lector(&mut rt).capitulo().cloned());
        }
    }
}

/// El lector con un solo capítulo: esos bloques, ya compuestos.
fn con_bloques(bloques: Vec<Bloque>, letra: f32) -> Runtime<State> {
    let mut rt = banco(Que::Pagina);
    rt.set_system_text_scale(letra);
    let cuantos = bloques.len();
    rt.update(move |s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| {
            let mut libro = (*l.libro).clone();
            libro.capitulos.truncate(1);
            libro.capitulos[0].bloques = bloques;
            (libro.comienzo, libro.indice) = (Sitio::default(), Vec::new());
            l.letras = libro.letras();
            l.libro = Arc::new(libro);
            // Iba por un capítulo que ya no está.
            l.sitio = Sitio::default();
            l.apuntes = Apuntes::default();
            l.compuestos.clear();
            l.pedidos.clear();
            (l.cuenta, l.contando) = (None, false);
            l.cambiar(s, |g| g.cuerpo *= letra);
        });
    });
    ir(&mut rt, Sitio::default());
    // Se compone en otro hilo, y de él puede llegar todavía el capítulo de antes: ese no vale.
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let es_este = |c: &Compuesto| {
        let hay_tabla = |p: &Pieza| matches!(p.dibujo, Dibujo::Rejilla(_));
        c.entero() && c.piezas.len() == cuantos && c.piezas.iter().any(hay_tabla)
    };
    while !lector(&mut rt).capitulo().is_some_and(|c| es_este(c)) {
        assert!(std::time::Instant::now() < limite, "no se compone");
        if lector(&mut rt).capitulo().is_some_and(|c| c.entero()) {
            lector(&mut rt).compuestos.clear();
            ir(&mut rt, Sitio::default());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        vueltas(&mut rt, 1);
    }
    vueltas(&mut rt, 2);
    rt
}

fn fila_de_prueba(i: usize, texto: String) -> Vec<Celda> {
    let una = |texto: String| Celda {
        texto,
        ancho: 1,
        ..Celda::default()
    };
    vec![una(format!("fila {i}")), una(texto)]
}

/// Las filas que hay montadas y las que caen dentro de la ventana.
fn filas(rt: &Runtime<State>) -> (usize, Vec<usize>) {
    let hay: Vec<(usize, f32)> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let n = e.text.as_deref()?.strip_prefix("fila ")?.parse().ok()?;
            Some((n, e.rect[1]))
        })
        .collect();
    let se_ven = hay.iter().filter(|(_, y)| (60.0..700.0).contains(y));
    (hay.len(), se_ven.map(|(n, _)| *n).collect())
}

/// Pasa una hoja con esa tecla y espera a que se vaya la de antes: se funden durante un cuarto de segundo. Con tiempo de
/// sobra, y sin descartar nada, para que se note si alguna se queda.
fn pasar_hoja(rt: &mut Runtime<State>, tecla: Key) {
    rt.key(KeyEvent::from(tecla));
    vueltas(rt, 30);
}

/// Una tabla de miles de filas se montaba entera en cada fotograma, y pasar página iba a tirones.
#[test]
fn de_una_tabla_larga_solo_se_montan_las_filas_que_se_ven() {
    let tabla = (0..3_000).map(|i| fila_de_prueba(i, "Una casilla con algo de texto".into()));
    let mut rt = con_bloques(vec![Bloque::Tabla(tabla.collect())], 1.0);
    let (montadas, se_ven) = filas(&rt);
    assert!(montadas < 120, "{montadas} montadas");
    assert_eq!(se_ven.first(), Some(&0), "{se_ven:?}");
    assert!(se_ven.len() > 20, "caben muchas: {se_ven:?}");
    assert!(
        se_ven.windows(2).all(|w| w[0] + 1 == w[1]),
        "seguidas: {se_ven:?}"
    );
    // Las que no se montan dejan su hueco, también las de detrás: la tabla mide lo mismo que entera.
    let mide = |rt: &mut Runtime<State>| {
        let alto = rt
            .elements()
            .into_iter()
            .filter(|e| e.role == "table")
            .map(|e| e.rect[3])
            .fold(0.0, f32::max);
        let entera = lector(rt).capitulo().expect("compuesto").piezas[0].alto;
        (alto - entera).abs()
    };
    assert!(mide(&mut rt) < 1.0, "{}", mide(&mut rt));
    let ultima = *se_ven.last().expect("filas");
    pasar_hoja(&mut rt, Key::Right);
    assert_eq!(
        filas(&rt).1.first(),
        Some(&(ultima + 1)),
        "sigue donde se quedó"
    );
    // Lo que se apunta es la fila, y no el principio de la tabla: al volver a abrirlo se está en la misma página.
    let aqui = lector(&mut rt).sitio;
    ir(&mut rt, Sitio::default());
    assert_eq!(filas(&rt).1.first(), Some(&0));
    ir(&mut rt, aqui);
    assert_eq!(filas(&rt).1.first(), Some(&(ultima + 1)), "{aqui:?}");
    pasar_hoja(&mut rt, Key::Left);
    assert_eq!(filas(&rt).1.first(), Some(&0), "y se puede volver");
    // Con la barra de abajo, a la mitad es a la mitad.
    rt.update(|s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| l.ir_a_parte(s, 0.5));
    });
    vueltas(&mut rt, 2);
    let media = filas(&rt).1;
    assert!(
        media.iter().any(|n| (1_450..1_550).contains(n)),
        "{media:?}"
    );
    ir(&mut rt, Sitio::default());

    rt.update(|s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| {
            l.cambiar(s, |g| g.reparto = Reparto::Seguido);
        });
    });
    vueltas(&mut rt, 3);
    let mut antes = 0;
    for _ in 0..30 {
        let mut ev = WheelEvent::new(0.0, -330.0).at(560.0, 370.0);
        ev.precise = true;
        rt.wheel_event(ev);
        vueltas(&mut rt, 2);
        let (montadas, se_ven) = filas(&rt);
        assert!(montadas < 300, "{montadas} montadas");
        assert!(se_ven.len() > 8, "se ve la tabla: {se_ven:?}");
        assert!(
            se_ven.windows(2).all(|w| w[0] + 1 == w[1]),
            "seguidas: {se_ven:?}"
        );
        assert!(se_ven[0] > antes, "baja");
        assert!(mide(&mut rt) < 1.0, "{}", mide(&mut rt));
        antes = se_ven[0];
    }
}

/// Por páginas, de una tabla más larga que una no se salía: siempre se volvía a su principio. Ahora se ve entera, sin
/// saltarse una fila ni repetirla, hacia delante y hacia atrás.
#[test]
fn por_una_tabla_de_varias_paginas_se_pasa_hacia_delante_y_hacia_atras() {
    const FILAS: usize = 160;
    let parrafo = |texto: &str| {
        Bloque::Parrafo(Parrafo {
            texto: texto.into(),
            ..Parrafo::default()
        })
    };
    for letra in [1.0, 1.6] {
        // De un renglón y de varios, y alguna sin nada más que su número.
        let tabla = (0..FILAS).map(|i| fila_de_prueba(i, "palabra ".repeat(i % 7 * 4)));
        let mut rt = con_bloques(
            vec![
                parrafo("Antes de la tabla"),
                Bloque::Tabla(tabla.collect()),
                parrafo("Después de la tabla"),
            ],
            letra,
        );
        let mut ida = vec![filas(&rt).1];
        while !lector(&mut rt).al_final() {
            assert!(ida.len() < FILAS, "{letra}: no avanza: {ida:?}");
            pasar_hoja(&mut rt, Key::Right);
            ida.push(filas(&rt).1);
        }
        assert!(ida.len() > 3, "{letra}: ocupa varias: {ida:?}");
        let todas: Vec<usize> = ida.iter().flatten().copied().collect();
        assert_eq!(todas, (0..FILAS).collect::<Vec<_>>(), "{letra}: {ida:?}");
        let mut vuelta = vec![filas(&rt).1];
        for _ in 1..ida.len() {
            pasar_hoja(&mut rt, Key::Left);
            vuelta.push(filas(&rt).1);
        }
        vuelta.reverse();
        assert_eq!(vuelta, ida, "{letra}: al volver, las mismas páginas");
    }
}

/// Un libro japonés va de arriba abajo sin pedirlo, la página siguiente está a la izquierda, y se puede tumbar sin perder
/// por dónde se iba.
#[test]
fn el_japones_va_de_arriba_abajo_y_de_derecha_a_izquierda() {
    let mut rt = banco(Que::Vertical);
    {
        let l = lector(&mut rt);
        assert!(l.vertical() && l.al_reves() && !l.seguido());
        let f = *l.forma().expect("medida");
        assert!(f.de_pie && f.en_la_hoja() == (f.alto, f.ancho));
    }
    let clave = |rt: &Runtime<State>, bloque: usize| {
        let empieza = format!("t-8-{bloque}-");
        let hay = rt.elements().into_iter();
        let suyo = hay
            .into_iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&empieza)));
        suyo.map(|e| e.rect)
    };
    let (dos, tres) = (clave(&rt, 2).expect("se ve"), clave(&rt, 3).expect("se ve"));
    assert!(
        tres[0] < dos[0],
        "el párrafo que sigue, a la izquierda: {tres:?} {dos:?}"
    );
    let antes = lector(&mut rt).sitio;
    rt.key(rune::KeyEvent {
        key: Key::Left,
        mods: rune::Mods::default(),
    });
    vueltas(&mut rt, 60);
    let ahora = lector(&mut rt).sitio;
    assert!(
        ahora > antes,
        "la flecha izquierda sigue leyendo: {antes:?} {ahora:?}"
    );
    rt.update(|s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| {
            l.cambiar(s, |g| g.vertical = Some(false))
        });
    });
    vueltas(&mut rt, 4);
    let l = lector(&mut rt);
    assert!(!l.vertical() && !l.al_reves());
    assert_eq!(l.sitio.capitulo, ahora.capitulo);
}

/// A los demás libros no les cambia nada, aunque se haya elegido de pie.
#[test]
fn solo_el_japones_se_pone_de_pie() {
    let mut rt = banco(Que::Pagina);
    rt.update(|s, tx| {
        crate::visor::con::<Lector>(s, tx, |l, s, _, _| {
            l.cambiar(s, |g| g.vertical = Some(true))
        });
    });
    vueltas(&mut rt, 2);
    let l = lector(&mut rt);
    assert!(!l.vertical() && !l.al_reves());
    assert!(!l.forma().expect("medida").de_pie);
}

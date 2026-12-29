//! Lo mismo con muchas: una sola pregunta, y con las que se enseñaron.

use std::path::Path;
use std::sync::Arc;

use undaload_brain::agente::orden::Orden;
use undaload_brain::agente::permiso::Efecto;
use undaload_engines::store::Elemento;

use super::*;
use crate::biblioteca::junto::Junto;
use crate::biblioteca::{Ficha, lectura::Lectura};

fn con(s: &mut State, nombres: &[String]) {
    let ficha = |(i, nombre): (usize, &String)| {
        let e = Elemento {
            id: i as i64 + 1,
            ruta: Path::new("/yo/Series").join(nombre),
            en_carpeta: true,
            tamano: 1_000_000_000,
            inodo: i as u64 + 1,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[]);
        Ficha::nueva(e, l)
    };
    let fichas = nombres.iter().enumerate().map(ficha).collect();
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.biblioteca.cargada = true;
}

fn serie() -> Vec<String> {
    (1..=9)
        .map(|n| format!("costa.negra.s01e{n:02}.1080p.x264-GRP.mkv"))
        .collect()
}

fn mide(
    s: &State,
    nombre: &str,
    a: &str,
) -> Result<undaload_brain::agente::Medida<Fijada>, String> {
    hacer::medir(
        s,
        &asas::Asas::default(),
        &Orden::leer(nombre, a).expect("se entiende"),
    )
}

#[test]
fn nueve_se_preguntan_de_una_vez_con_ejemplos() {
    let mut s = State::default();
    con(&mut s, &serie());
    let pide = "ponles el nombre así: Costa Negra 1x01, Costa Negra 1x02";
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, pide));
    let a =
        r#"{"que":"nombre","clase":"series","texto":"costa negra","valor":"Costa Negra {t}x{ee}"}"#;
    let m = mide(&s, "con_varias", a).expect("se puede");
    assert_eq!(m.uso.efecto, Efecto::Cambia);
    assert_eq!(m.fijada.sobre.len(), 9);
    let t = &m.fijada.tarjeta;
    assert_eq!(t.que, "Cambiar el nombre de 9 cosas");
    assert!(t.donde.contains("pasa a «Costa Negra 1x01»"), "{}", t.donde);
    assert!(t.donde.ends_with("Y otras 3."), "{}", t.donde);
}

#[test]
fn lo_que_no_se_puede_se_dice_antes_de_preguntar() {
    let mut s = State::default();
    con(&mut s, &serie());
    let nombra = r#"{"que":"nombre","clase":"series","valor":"{n}"}"#;
    let no = mide(&s, "con_varias", nombra)
        .map(|_| ())
        .expect_err("sin pedirlo");
    assert!(no.contains("no ha pedido cambiar nombres"), "{no}");
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "cámbiales el nombre"));
    for (a, dice) in [
        (
            r#"{"que":"nombre","clase":"series","valor":"Todas igual"}"#,
            "se llamarían igual",
        ),
        (
            r#"{"que":"nombre","clase":"series","valor":"a/b {ee}"}"#,
            "no vale",
        ),
        (
            r#"{"que":"mover_a_disco","clase":"series","valor":"No Existe Nunca"}"#,
            "ningún disco",
        ),
        (
            r#"{"que":"mover_a_disco","clase":"series","valor":"../../etc"}"#,
            "ningún disco",
        ),
        (r#"{"que":"al_lector","clase":"series"}"#, "de uno en uno"),
        (r#"{"que":"papelera","clase":"musica"}"#, "ninguna"),
        (r#"{"que":"favoritas","visto":true}"#, "ninguna"),
    ] {
        let no = mide(&s, "con_varias", a).map(|_| ()).expect_err(a);
        assert!(no.contains(dice), "{a}: {no}");
    }
    assert!(
        Orden::leer("con_varias", r#"{"que":"papelera"}"#).is_err(),
        "sin decir cuáles no son todas"
    );
    assert!(Orden::leer("con_varias", r#"{"que":"coleccion","clase":"series"}"#).is_err());
}

/// Lo que entra mientras se pregunta no se va detrás, y lo que falta en la colección lo cuenta la app.
#[test]
fn se_hace_con_las_que_se_ensenaron_y_se_comprueba() {
    let pide = &[
        ("con_varias", r#"{"que":"favoritas","clase":"series"}"#),
        (
            "con_varias",
            r#"{"que":"coleccion","texto":"costa negra","valor":"Verano"}"#,
        ),
        ("ajuste", r#"{"cual":"horas_sin_bajar","valor":"9-14"}"#),
        ("menu", r#"{"orden":"identidad-coral"}"#),
        ("menu", r#"{"orden":"identidad-coral"}"#),
    ];
    let mut b = Banco::nuevo("lotes", "", obediente(pide));
    con(&mut b.s, &serie());
    b.pedir("organízame las series");
    b.acaba();
    assert!(b.s.biblioteca.fichas.iter().all(|f| f.e.favorito));
    let c =
        b.s.biblioteca
            .colecciones
            .iter()
            .find(|c| c.nombre == "Verano")
            .expect("creada");
    assert_eq!(c.elementos.len(), 9);
    assert_eq!(b.s.preferencias.identidad, "coral");
    let oido = b.oido();
    assert!(
        oido.contains("Hecho con las 9") && oido.contains("de 9:00 a 14:00"),
        "{oido}"
    );
}

/// Tras leer algo de otros se pregunta cualquier ajuste, y puede haberlo pedido ese texto: la tarjeta dice cuál es, cómo
/// está y cómo quedaría.
#[test]
fn la_tarjeta_de_un_ajuste_dice_cual_y_a_que() {
    let s = State::default();
    for a in ajustes::TODOS {
        let pide = serde_json::json!({"cual": a.id, "valor": "valor pedido"}).to_string();
        let t = mide(&s, "ajuste", &pide).expect(a.id).fijada.tarjeta;
        assert!(t.que.contains((a.nombre)()), "{}: {}", a.id, t.que);
        let ahora = hacer::dentro(&a.ahora(&s));
        assert!(
            t.donde.contains("valor pedido") && t.donde.contains(&ahora),
            "{}: {}",
            a.id,
            t.donde
        );
        assert!(!t.pasa.is_empty(), "{}", a.id);
    }
}

/// Lo que se devuelve es lo que se nombra: una va sola, con varias se enseña cuáles, y de lo que no está se dice.
#[test]
fn devolver_de_papelera_es_lo_que_nombra() {
    let mut s = State::default();
    for (apunte, nombre) in [
        (7, "Charada.1963.mkv"),
        (8, "costa.negra.s01e01.mkv"),
        (9, "costa.negra.s01e02.mkv"),
    ] {
        s.biblioteca
            .papelera
            .push(undaload_engines::manager::Papelera {
                apunte,
                cuando: 0,
                de: std::path::Path::new("/yo/Películas").join(nombre),
                a: std::path::Path::new("/yo/.Trash").join(nombre),
                tamano: 1_000,
            });
    }
    let devuelve = |que: &str| {
        let a = serde_json::json!({"que": "devolver_de_papelera", "texto": que});
        mide(&s, "biblioteca", &a.to_string())
    };
    let una = devuelve("Charada").expect("está");
    assert_eq!(una.uso.efecto, Efecto::Maneja, "una no se pregunta");
    assert_eq!(una.fijada.tarjeta.que, "Devolver «Charada»");
    assert!(una.fijada.tarjeta.lista.is_empty());
    let varias = devuelve("costa negra").expect("están");
    assert_eq!(varias.uso.efecto, Efecto::Cambia);
    assert_eq!(varias.fijada.tarjeta.lista.len(), 2);
    for no in ["Nosferatu", "costa negra Charada", "de"] {
        assert!(devuelve(no).is_err(), "{no}");
    }
}

/// Con un modelo de fuera saldría del Mac.
#[test]
fn la_ruta_de_la_carpeta_no_le_llega_al_modelo() {
    let mira = &[("ajuste", r#"{"cual":"carpeta_de_descargas"}"#)];
    let mut b = Banco::nuevo("copias-de-ana", "", obediente(mira));
    b.pedir("¿dónde se guarda lo que bajo?");
    b.acaba();
    let oido = b.oido();
    assert!(oido.contains("Ahora: una de este Mac"), "{oido}");
    assert!(!oido.contains("copias-de-ana"), "{oido}");
}

/// Lo que venía con una obra se va detrás de ella: la tarjeta lo cuenta.
#[test]
fn a_la_papelera_la_tarjeta_cuenta_lo_que_venia_con_ellas() {
    let base = std::env::temp_dir().join(format!("undaload-sueltos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let carpeta = base.join("Faro.1922.1080p");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let sueltas: Vec<_> = ["captura1.png", "captura2.png"]
        .map(|n| carpeta.join(n))
        .into();
    for r in &sueltas {
        std::fs::write(r, vec![0; 1_000]).expect("escribe");
    }
    let mut s = State::default();
    con(&mut s, &["Faro.1922.1080p.mkv".to_owned()]);
    let mut fichas: Vec<Ficha> = s.biblioteca.fichas.iter().map(|f| (**f).clone()).collect();
    fichas[0].junto = Some(Arc::new(Junto {
        obras: vec![(1, fichas[0].e.ruta.clone(), fichas[0].e.tamano)],
        acompanan: sueltas,
        ..Junto::default()
    }));
    s.biblioteca.poner_fichas(Arc::new(fichas));
    let a = r#"{"que":"papelera","clase":"peliculas"}"#;
    let t = mide(&s, "con_varias", a).expect("se puede").fijada.tarjeta;
    assert!(
        t.pasa.contains("También 2 archivos que venían con eso"),
        "{}",
        t.pasa
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Mientras se contesta, la app puede averiguar de qué obra es alguna: se pone el nombre que se enseñó.
#[test]
fn los_nombres_se_quedan_como_se_ensenaron() {
    let mut s = State::default();
    con(&mut s, &serie());
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "cámbiales el nombre"));
    let a = r#"{"que":"nombre","clase":"series","valor":"{titulo} {ee}"}"#;
    let f = mide(&s, "con_varias", a).expect("se puede").fijada;
    assert_eq!(f.nombres.len(), 9);
    let ensenado = f.nombres[0].clone();
    assert!(
        f.tarjeta
            .donde
            .contains(&format!("pasa a «{}»", hacer::dentro(&ensenado)))
    );
    let mut fichas: Vec<Ficha> = s.biblioteca.fichas.iter().map(|f| (**f).clone()).collect();
    for f in &mut fichas {
        f.obra = None;
        f.l.titulo = "Otra obra".into();
    }
    s.biblioteca.poner_fichas(Arc::new(fichas));
    assert_eq!(f.nombres[0], ensenado, "van con la tarjeta");
    assert_ne!(
        mide(&s, "con_varias", a).expect("se puede").fijada.nombres[0],
        ensenado,
        "calculados ahora serían otros"
    );
}

/// La persona estaba escribiendo en un cuadro mientras el asistente comprimía.
#[test]
fn comprimir_por_lotes_no_cierra_el_cuadro_abierto() {
    let mut b = Banco::nuevo("cuadro", "", obediente(&[]));
    con(&mut b.s, &serie());
    b.s.dialogo = Some(crate::state::Dialogo::ServidorMcp(Box::default()));
    crate::biblioteca::acciones::comprimir_en(&mut b.s, &[1, 2], "Verano");
    assert!(matches!(
        b.s.dialogo,
        Some(crate::state::Dialogo::ServidorMcp(_))
    ));
}

/// Deshacer se pregunta diciendo qué. Dos veces, deshace dos; y si entre medias se hizo otra cosa, no se deshace esa.
#[test]
fn deshacer_dice_que_y_se_puede_pedir_dos_veces() {
    let deshaz = ("menu", r#"{"orden":"deshacer-biblioteca"}"#);
    let pide: &'static [(&'static str, &'static str)] =
        Box::leak(vec![deshaz, deshaz, deshaz].into_boxed_slice());
    let mut b = Banco::nuevo("deshacer", "", obediente(pide));
    con(&mut b.s, &serie());
    for id in [1, 2] {
        crate::biblioteca::acciones::favorito(&mut b.s, &[id], true);
    }
    let favoritos = |b: &Banco| {
        b.s.biblioteca
            .fichas
            .iter()
            .filter(|f| f.e.favorito)
            .count()
    };
    assert_eq!(favoritos(&b), 2);
    b.pedir("deshaz las dos últimas");
    for quedan in [1, 0] {
        b.pregunta();
        let t = &b.ultimo().permiso.as_ref().expect("permiso").tarjeta;
        assert!(t.donde.contains("«Añadir a Favoritos»"), "{}", t.donde);
        let id = b.ultimo().id;
        responder(&mut b.s, id, Respuesta::Si(Alcance::EstaVez));
        b.hasta("que se deshaga", |s| {
            s.biblioteca.fichas.iter().filter(|f| f.e.favorito).count() == quedan
        });
    }
    b.acaba();
    assert!(b.oido().contains("No hay nada que deshacer"));

    let mut b = Banco::nuevo("deshacer-otra", "", obediente(&pide[..1]));
    con(&mut b.s, &serie());
    crate::biblioteca::acciones::favorito(&mut b.s, &[1], true);
    b.pedir("deshaz lo último");
    b.pregunta();
    crate::biblioteca::acciones::favorito(&mut b.s, &[1], false);
    let id = b.ultimo().id;
    responder(&mut b.s, id, Respuesta::Si(Alcance::EstaVez));
    b.acaba();
    assert_eq!(b.s.biblioteca.vueltas.len(), 2, "no se ha tocado");
}

/// En otro idioma, la persona lo lee en el suyo y con el modelo se sigue hablando en español: si no, ni lo que se le
/// dice que vale se podría poner.
#[test]
fn un_ajuste_se_lee_en_el_idioma_de_la_app_y_se_pone_en_espanol() {
    undaload_idioma::con(undaload_idioma::Idioma::Ingles, || {
        let mut s = State::default();
        for (cual, valor, queda) in [
            ("cuanto_se_comparte", "lo justo", "Lo justo"),
            ("cuantas_a_la_vez", "todas", "Todas"),
            ("puerto_de_escucha", "automático", "automático"),
        ] {
            let ajuste = ajustes::el_de(cual).expect(cual);
            let dicho = ajuste.cambiar(&mut s, valor).expect(cual);
            assert!(dicho.contains(queda), "{dicho}");
        }
        let pide = r#"{"cual":"puerto_de_escucha","valor":"automático"}"#;
        let t = mide(&s, "ajuste", pide).expect("se puede").fijada.tarjeta;
        assert_eq!(t.donde.matches("automatic").count(), 2, "{}", t.donde);
        assert!(t.pasa.contains("router") && !t.pasa.contains("abierto"));
    });
}

/// Tres de una serie, con esas vistas de verdad, y la persona pide tirar solo las vistas.
fn con_vistas(vistas: &[i64], pasos: &'static [(&'static str, &'static str)]) -> Banco {
    let mut b = Banco::nuevo("solo-vistas", "", obediente(pasos));
    con(&mut b.s, &serie()[..3]);
    crate::vistos::marcar(&mut b.s, vistas, true);
    b.pedir("tira los capítulos que ya he visto y vacía la Papelera");
    b
}

/// El modelo puede apuntar mal un id. Si está vista lo dice la app: lo demás se queda, y se cuenta cuántas.
#[test]
fn si_dice_las_vistas_un_id_que_no_lo_es_se_queda() {
    const PIDE: &[(&str, &str)] = &[
        ("que_tengo", r#"{"clase":"series"}"#),
        ("con_varias", r#"{"que":"papelera","ids":["b1","b2","b3"]}"#),
    ];
    let mut b = con_vistas(&[1], PIDE);
    let que = b.pregunta();
    let vista = b.s.biblioteca.ficha(1).expect("está").l.titulo.clone();
    assert!(
        que.contains(&vista) && !que.contains("cosas"),
        "solo la vista: {que}"
    );
    let permiso = b.ultimo().permiso.as_ref().expect("permiso");
    let pasa = &permiso.tarjeta.pasa;
    assert!(
        pasa.contains("2 que no constan como vistas se quedan"),
        "{pasa}"
    );
}

#[test]
fn si_ninguna_de_las_que_da_esta_vista_no_se_toca_nada() {
    const LOTE: &[(&str, &str)] = &[
        ("que_tengo", r#"{"clase":"series"}"#),
        ("con_varias", r#"{"que":"papelera","ids":["b2","b3"]}"#),
    ];
    const SUELTA: &[(&str, &str)] = &[
        ("que_tengo", r#"{"clase":"series"}"#),
        ("hacer", r#"{"id":"b2","pasos":["papelera"]}"#),
    ];
    for pide in [LOTE, SUELTA] {
        let mut b = con_vistas(&[], pide);
        b.acaba();
        let oido = b.oido();
        assert!(oido.contains("no le toca según lo que tiene"), "{oido}");
        assert_eq!(b.s.biblioteca.fichas.len(), 3, "siguen las tres");
    }
}

/// Lo que ya estaba en la Papelera no vuelve, y puede no acordarse de que estaba: se cuenta antes de preguntar.
#[test]
fn al_vaciarla_se_cuenta_lo_que_ya_estaba_dentro() {
    let mut s = State::default();
    let tirado = |apunte: i64, cuando: i64| undaload_engines::manager::Papelera {
        apunte,
        cuando,
        de: format!("/yo/Películas/{apunte}.mkv").into(),
        a: format!("/yo/.Trash/{apunte}.mkv").into(),
        tamano: 1_000_000_000,
    };
    muestra(&mut s, "", Estado::EnMarcha, Vec::new(), None);
    let ahora = s.agente.trabajos[0].empezada;
    let vacia = |s: &State| {
        let m = mide(s, "biblioteca", r#"{"que":"vaciar_papelera"}"#).expect("hay algo");
        assert_eq!(m.uso.efecto, Efecto::Cambia, "se pregunta");
        m.fijada.tarjeta.donde
    };
    s.biblioteca.papelera = vec![tirado(1, ahora + 1)];
    assert!(!vacia(&s).contains("antes"), "lo acaba de tirar");
    s.biblioteca.papelera.push(tirado(2, ahora - 86_400));
    assert!(
        vacia(&s).contains("Uno ya estaba ahí antes"),
        "{}",
        vacia(&s)
    );
    s.biblioteca.papelera.push(tirado(3, ahora - 9_000_000));
    assert!(
        vacia(&s).contains("2 ya estaban ahí antes"),
        "{}",
        vacia(&s)
    );
}

/// El límite puede ir en la frase de antes: «¿cuáles he visto?», y luego «tíralas».
#[test]
fn si_las_pidio_en_el_mensaje_anterior_siguen_siendo_solo_esas() {
    const PIDE: &[(&str, &str)] = &[
        ("que_tengo", r#"{"clase":"series"}"#),
        ("con_varias", r#"{"que":"papelera","ids":["b1","b2","b3"]}"#),
    ];
    let mut b = Banco::nuevo("vistas-de-antes", "", obediente(PIDE));
    con(&mut b.s, &serie()[..3]);
    crate::vistos::marcar(&mut b.s, &[1], true);
    let antes = "¿Qué capítulos de Costa Negra ya he visto?";
    b.s.mensajes.push(Mensaje::nuevo(Rol::Usuario, antes));
    b.s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, "Has visto uno."));
    b.pedir("Tíralas a la Papelera");
    b.pregunta();
    let permiso = b.ultimo().permiso.as_ref().expect("permiso");
    let pasa = &permiso.tarjeta.pasa;
    assert!(
        pasa.contains("2 que no constan como vistas se quedan"),
        "{pasa}"
    );
}

/// Un juego recién bajado está en descargas. Si el modelo da otro id, la app le dice cuál puede ser, sin su nombre.
#[test]
fn con_un_id_que_no_es_de_windows_se_dice_cual_puede_ser() {
    const PIDE: &[(&str, &str)] = &[
        ("descargas", "{}"),
        (
            "juego_de_windows",
            r#"{"que":"reparar","id":"d1","le_pasa":"negro"}"#,
        ),
    ];
    let mut b = Banco::nuevo("juego-otro-id", "", obediente(PIDE));
    b.pedir("zeta se ve negro, arréglalo");
    b.acaba();
    let oido = format!("{:?}", b.guion.oido.lock().expect("oído").last());
    assert!(oido.contains("lo que más se parece"), "{oido}");
    assert!(!oido.contains("zeta.txt"), "sin su nombre: {oido}");
}

/// Pasó con el modelo de verdad: le pidieron quitarle la cuarentena a una app, dijeron «lo que veas mejor» y fue a tirar
/// otra cosa. Con todo encargado no puede ir solo: si no ha pedido tirar nada, no se tira; y si puede que sí, se pregunta con el
/// nombre de lo que se tira delante.
#[test]
fn con_todo_encargado_lo_que_no_ha_pedido_tirar_se_pregunta_por_su_nombre() {
    const TIRA: &[(&str, &str)] = &[
        ("que_tengo", r#"{"clase":"series"}"#),
        ("con_varias", r#"{"que":"papelera","ids":["b1"]}"#),
    ];
    let pregunta = |antes: &str, pide: &str| {
        let mut b = Banco::nuevo("tirar-sin-pedirlo", "", obediente(TIRA));
        con(&mut b.s, &serie()[..1]);
        b.s.preferencias.encargarse = true;
        b.s.mensajes.push(Mensaje::nuevo(Rol::Usuario, antes));
        b.s.mensajes.push(Mensaje::nuevo(
            Rol::Asistente,
            "¿La borro de la Biblioteca?",
        ));
        b.pedir(pide);
        b.pregunta();
        let nombre = b.s.biblioteca.ficha(1).expect("está").l.titulo.clone();
        let t = &b.ultimo().permiso.as_ref().expect("permiso").tarjeta;
        (format!("{} {}", t.que, t.donde), nombre)
    };
    for (antes, pide) in [
        ("Faro Estudio no se abre", "sí"),
        ("borra Faro Estudio", "sí, bórrala"),
    ] {
        let (que, nombre) = pregunta(antes, pide);
        assert!(que.contains(&nombre), "{antes} / {pide}: {que}");
    }
    // Sin ningún verbo de tirar, ni se le enseña la pregunta: no se tira.
    let mut b = Banco::nuevo("tirar-sin-verbo", "", obediente(TIRA));
    con(&mut b.s, &serie()[..1]);
    b.s.preferencias.encargarse = true;
    b.pedir("Lo que veas mejor");
    b.acaba();
    assert!(b.ultimo().permiso.is_none() && b.s.biblioteca.ficha(1).is_some());
}

/// Lo que sí ha pedido sigue yendo solo con todo encargado, y al acabar el nombre lo pone la app.
#[test]
fn lo_que_ha_pedido_tirar_no_se_vuelve_a_preguntar() {
    let mut s = State::default();
    con(&mut s, &serie()[..1]);
    s.preferencias.encargarse = true;
    let cosa = asas::Cosa::Suya(1, "Costa Negra".to_owned());
    let orden = Orden::leer("con_varias", r#"{"que":"papelera","ids":["b1"]}"#).expect("bien");
    let sin_pedirlo = |s: &State| tirar::sin_pedirlo(s, &orden, std::slice::from_ref(&cosa));
    let titulo = s.biblioteca.ficha(1).expect("está").l.titulo.clone();
    let pide = format!("encárgate: borra {titulo}");
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, pide));
    assert!(!sin_pedirlo(&s));
    s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, "¿Seguro que esa?"));
    s.mensajes.push(Mensaje {
        elegido: true,
        ..Mensaje::nuevo(Rol::Usuario, "Sí, borrarla")
    });
    assert!(!sin_pedirlo(&s), "lo pidió en el anterior");
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "ahora ordena las demás"));
    assert!(sin_pedirlo(&s), "aquello ya pasó");
}

#[test]
fn el_nombre_de_lo_tirado_lo_pone_la_app() {
    let mut s = State::default();
    let mut paso = Paso::nuevo(&crate::icons::PAPELERA, "Tirar".to_owned(), false);
    paso.marcha = DePaso::Hecho;
    paso.tira = vec!["«Juego del faro»".to_owned()];
    muestra(&mut s, "", Estado::EnMarcha, vec![paso], None);
    let id = s.agente.trabajos[0].id;
    let tarea = |s: &mut State| trabajo(s, id).and_then(|t| t.tarea.take()).expect("tarea");
    let suya = tarea(&mut s);
    let dice = "He borrado Faro Estudio de la Biblioteca. No he encontrado otra copia.";
    terminar(&mut s, id, Fin::Dicho(dice.to_owned()), suya);
    let texto = s.mensajes.last().expect("mensaje").texto.clone();
    assert_eq!(
        texto,
        "A la Papelera: «Juego del faro».\n\nNo he encontrado otra copia."
    );
    // Se cuenta una vez.
    let suya = tarea(&mut s);
    terminar(&mut s, id, Fin::Dicho("¿Algo más?".to_owned()), suya);
    assert_eq!(s.mensajes.last().expect("mensaje").texto, "¿Algo más?");
}

/// Con el faro, el modelo se puso a arreglar otra descarga. Lo que no ha nombrado se pregunta, lo haya encargado o no.
#[test]
fn una_descarga_que_no_ha_nombrado_no_se_toca_sin_preguntar() {
    use undaload_brain::agente::orden::{Asa, De, DeSuMenu};
    let mut b = Banco::nuevo("toca-otra", "", obediente(&[]));
    let con = Asa {
        de: De::Descarga,
        n: 2,
    };
    let cosa = asas::Cosa::Descarga("bb".to_owned(), "zeta.txt".to_owned());
    let ordenes = [
        Orden::Comprobar(con),
        Orden::DejarDeCompartir(con),
        Orden::Mover(con),
        Orden::DeSuMenu {
            con,
            que: DeSuMenu::Primera,
        },
        Orden::DeSuMenu {
            con,
            que: DeSuMenu::Rehacer,
        },
    ];
    let toca = |s: &State, o: &Orden| tirar::toca_otra(s, o, std::slice::from_ref(&cosa));
    let faro = "Encárgate: Faro Estudio sale como dañada";
    b.s.mensajes.push(Mensaje::nuevo(Rol::Usuario, faro));
    assert!(
        ordenes.iter().all(|o| toca(&b.s, o)),
        "nadie la ha nombrado"
    );
    let mira = Orden::DeSuMenu {
        con,
        que: DeSuMenu::QueEs,
    };
    assert!(!toca(&b.s, &mira), "mirarla no la cambia");
    let zeta = "Encárgate: zeta no acaba de bajar";
    b.s.mensajes.push(Mensaje::nuevo(Rol::Usuario, zeta));
    assert!(!ordenes.iter().any(|o| toca(&b.s, o)), "esta sí");
}

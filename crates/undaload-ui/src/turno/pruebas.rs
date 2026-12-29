//! El contrato, fila a fila: de qué se habla, qué cambia cada mensaje y cuándo se pregunta. Sin modelo: todo esto lo resuelve la
//! app.

use undaload_engines::Transferencia;

use super::*;
use crate::escenas::resultado;
use crate::state::Resultado;
use undaload_sources::{Category, SourceKind};

fn va(id: &str, nombre: &str, progreso: f64, estado: EstadoDescarga) -> Transferencia {
    Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso,
        estado,
        tamano: Some(4_000_000_000),
        motor: undaload_engines::EngineKind::Rqbit,
        velocidad: None,
        restante: (progreso < 100.0).then_some(180),
        ruta: Some(format!("/tmp/undaload/Series/{nombre}").into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

/// Se ha pedido Faro Norte, y va por ahí.
fn con_faro(progreso: f64) -> (State, Resultado) {
    let r = resultado(
        "Faro Norte S01 1080p",
        SourceKind::OTRA_DE_MUESTRA,
        Category::Tv,
        4,
        50,
    );
    let estado = if progreso < 100.0 {
        EstadoDescarga::Descargando
    } else {
        EstadoDescarga::Completada
    };
    let mut s = State {
        transferencias: vec![
            va("aa", "Faro Norte S01 1080p", progreso, estado),
            va("bb", "Marea Baja 1931", 100.0, EstadoDescarga::Completada),
        ],
        ..State::default()
    };
    s.bajados.insert(r.clave(), "aa".into());
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "pero descargamelas"));
    s.mensajes.push(Mensaje {
        resultados: vec![r.clone()],
        para_bajar: Some(ParaBajar::Bajadas(vec![r.clave()])),
        sabido: Some(String::new()),
        ..Mensaje::nuevo(Rol::Asistente, "Descargo «Faro Norte · T1».")
    });
    (s, r)
}

/// Lo escribe, y la app contesta sin esperar a nadie.
fn di(s: &mut State, texto: &str) -> String {
    let antes = s.mensajes.len();
    assert!(al_momento(s, texto), "«{texto}» lo resuelve la app");
    assert_eq!(s.mensajes.len(), antes + 2, "una respuesta a cada mensaje");
    assert!(!s.pensando && s.agente.trabajos.is_empty(), "sin modelo");
    s.mensajes.last().expect("contesta").texto.clone()
}

/// La conversación que tuvo el director con la descarga en marcha, con esas palabras.
#[test]
fn la_del_director_entera() {
    let (mut s, _) = con_faro(17.0);
    let busqueda = s.busqueda.is_some();
    let dice = di(&mut s, "donde la has metido y cuanto le queda");
    assert!(
        dice.contains("Series") && dice.contains("17 %") && dice.contains("3 min"),
        "{dice}"
    );
    assert_eq!(s.busqueda.is_some(), busqueda, "no busca");
    let dice = di(&mut s, "paralo un momento");
    assert!(dice.contains("parada"), "{dice}");
    assert!(!dice.contains("Marea Baja"), "solo esa: {dice}");
    s.transferencias[0].estado = EstadoDescarga::Pausada;
    let dice = di(&mut s, "venga sigue");
    assert!(dice.contains("sigue"), "{dice}");
}

/// Quien pregunta no cambia nada, y a dos preguntas se le contestan las dos.
#[test]
fn preguntar_no_cambia_nada() {
    for (pregunta, dicen) in [
        ("¿dónde está?", &["Series"][..]),
        ("cuanto ocupa y donde la has metido", &["4 GB", "Series"]),
        ("¿ha terminado ya?", &["entera"]),
        ("¿es seguro?", &["analiz"]),
        ("where is it and how big is it?", &["Series", "4 GB"]),
        ("它在哪里？有多大？", &["Series", "4 GB"]),
        ("¿dónde está Marea Baja?", &["Marea Baja"]),
    ] {
        let (mut s, _) = con_faro(100.0);
        let antes = format!("{:?}", s.transferencias);
        let dice = di(&mut s, pregunta);
        for d in dicen {
            assert!(dice.contains(d), "{pregunta}: {dice}");
        }
        assert_eq!(format!("{:?}", s.transferencias), antes, "{pregunta}");
        assert!(s.altas.is_empty() && s.encargos.is_empty(), "{pregunta}");
        assert!(
            matches!(
                s.mensajes.last().and_then(|m| m.para_bajar.clone()),
                Some(ParaBajar::Suyas(_))
            ),
            "con sus botones: {pregunta}"
        );
    }
}

/// Borrar una no se pregunta y se puede deshacer; varias, una vez, con cuántas son y cuánto ocupan.
#[test]
fn borrar_una_se_hace_y_borrar_varias_se_pregunta_una_vez() {
    for dicho in ["vale pues borralo", "delete it", "删掉它"] {
        let (mut s, _) = con_faro(100.0);
        let dice = di(&mut s, dicho);
        assert!(
            dice.contains("Faro Norte") && dice.contains("Papelera"),
            "{dice}"
        );
        assert_eq!(
            s.mensajes.last().unwrap().para_bajar,
            Some(ParaBajar::Borradas(AMedias::default(), true))
        );
        assert!(
            !dice.contains('?'),
            "ni pregunta ni ofrece nada más: {dice}"
        );
    }
    let (mut s, _) = con_faro(100.0);
    let dice = di(&mut s, "bórralo todo");
    assert!(
        dice.contains("Son 2") && dice.contains("8 GB") && dice.ends_with('?'),
        "{dice}"
    );
    let dice = di(&mut s, "sí");
    assert!(dice.contains("Papelera") && !dice.contains('?'), "{dice}");
    // Contestada, ya no está en pie.
    let i = s.mensajes.len() - 3;
    assert_eq!(s.mensajes[i].para_bajar, None);
    let (mut s, _) = con_faro(100.0);
    di(&mut s, "bórralo todo");
    let dice = di(&mut s, "no");
    assert!(dice.contains("no toco nada"), "{dice}");
}

/// Lo que se dice sale de cómo está, y cambia cuando cambia.
#[test]
fn lo_dicho_cambia_con_lo_que_pasa() {
    let (mut s, r) = con_faro(40.0);
    hallado::al_dia(&mut s);
    assert!(s.mensajes[1].texto.starts_with("Descargo «"));
    (s.transferencias[0].progreso, s.transferencias[0].estado) =
        (100.0, EstadoDescarga::Completada);
    assert!(hallado::al_dia(&mut s));
    assert!(
        s.mensajes[1].texto.starts_with("Ya tienes «"),
        "{}",
        s.mensajes[1].texto
    );
    assert!(!hallado::al_dia(&mut s), "sin cambios no se toca");
    s.transferencias[0].estado = EstadoDescarga::Error;
    s.transferencias[0].progreso = 40.0;
    hallado::al_dia(&mut s);
    assert!(
        s.mensajes[1].texto.contains("No se ha podido"),
        "{}",
        s.mensajes[1].texto
    );
    s.transferencias.clear();
    s.bajados.remove(&r.clave());
    // Que se haya quitado lo cuenta quien lo quita: lo que ya se dijo se queda como estaba.
    let antes = s.mensajes[1].texto.clone();
    assert!(!hallado::al_dia(&mut s));
    assert_eq!(s.mensajes[1].texto, antes);
}

/// Lo que no va de aquí sigue su camino, y no se queda un mensaje a medias.
#[test]
fn lo_demas_no_se_toca() {
    let (mut s, _) = con_faro(17.0);
    let antes = s.mensajes.len();
    for otra in [
        "Nosferatu",
        "¿qué tiempo hace?",
        "no la borres",
        "descárgame Dune",
        "gracias",
    ] {
        assert!(!al_momento(&mut s, otra), "{otra}");
        assert_eq!(s.mensajes.len(), antes, "{otra}");
    }
    // Sin nada de lo que hablar, tampoco.
    let mut s = State::default();
    assert!(!al_momento(&mut s, "¿dónde está?") && s.mensajes.is_empty());
}

/// Borrar una a medias tampoco se pregunta, y «Deshacer» la vuelve a poner a descargar.
#[test]
fn una_a_medias_se_quita_y_se_vuelve_a_poner() {
    let (mut s, r) = con_faro(40.0);
    let dice = di(&mut s, "bórrala");
    assert!(dice.contains("He quitado") && !dice.contains('?'), "{dice}");
    let i = s.mensajes.len() - 1;
    assert_eq!(
        s.mensajes[i].para_bajar,
        Some(ParaBajar::Borradas(
            AMedias {
                resultados: vec![r.clone()],
                ..AMedias::default()
            },
            false
        ))
    );
    s.transferencias.remove(0);
    s.bajados.remove(&r.clave());
    hallado::deshacer(&mut s, i);
    assert!(s.altas.contains_key(&r.clave()), "vuelve a bajar");
}

/// Vaciar la Papelera se pregunta una vez, con cuánto ocupa. Un sí vale mientras lo que hay sea lo que se preguntó.
#[test]
fn vaciar_la_papelera_se_pregunta_una_vez_y_con_lo_que_hay() {
    let tirado = |apunte| undaload_engines::manager::Papelera {
        apunte,
        cuando: 0,
        de: "/tmp/undaload/x.mkv".into(),
        a: "/tmp/undaload/.Papelera/x.mkv".into(),
        tamano: 2_000_000_000,
    };
    let mut s = State::default();
    let dice = di(&mut s, "vacía la papelera");
    assert!(dice.contains("está vacía"), "{dice}");
    s.biblioteca.papelera = vec![tirado(1)];
    let dice = di(&mut s, "empty the trash");
    assert!(
        dice.contains("hay 1") && dice.contains("No se puede deshacer"),
        "{dice}"
    );
    // Entre medias se ha tirado otra: el sí era para la primera.
    s.biblioteca.papelera.push(tirado(2));
    let dice = di(&mut s, "sí");
    assert!(dice.contains("hay 2") && dice.contains('?'), "{dice}");
    let dice = di(&mut s, "sí");
    assert!(dice.contains("Vaciando"), "{dice}");
    // «Sí, pero la otra» no es un sí.
    let dice = di(&mut s, "清空废纸篓");
    assert!(dice.contains('?'));
    assert!(!al_momento(&mut s, "sí, pero la otra"));
}

/// Un «vale» de más no busca nada ni repite lo hecho.
#[test]
fn un_vale_a_lo_que_ya_esta_hecho_no_hace_nada() {
    for vale in ["vale", "yes", "好的"] {
        let (mut s, _) = con_faro(17.0);
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, vale));
        let i = s.mensajes.len() - 1;
        assert!(atender(&mut s, i), "{vale}");
        assert!(s.busqueda.is_none() && s.altas.is_empty() && s.agente.trabajos.is_empty());
        assert!(!s.mensajes[i + 1].texto.contains('?'));
    }
}

/// Pregunta por lo que se le ha enseñado y aún no ha descargado: se le dice, y no se busca ni se descarga.
#[test]
fn de_lo_que_solo_se_ha_ensenado_se_dice_que_no_esta() {
    for dicho in [
        "where is it and how big?",
        "¿dónde está y cuánto ocupa?",
        "它在哪里？有多大？",
    ] {
        let r = resultado(
            "Cala Honda 2010 1080p",
            SourceKind::OTRA_DE_MUESTRA,
            Category::Movies,
            4,
            50,
        );
        let mut s = State::default();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "cala honda"));
        s.mensajes.push(Mensaje {
            resultados: vec![r],
            ..Mensaje::nuevo(Rol::Asistente, "Es esta.")
        });
        let dice = di(&mut s, dicho);
        assert!(
            dice.contains("aún no está descargado") && dice.contains("GB"),
            "{dice}"
        );
        assert!(s.altas.is_empty() && s.busqueda.is_none());
    }
}

/// Lo que lleva a medias una de eD2k lo borra aMule, y «Deshacer» no lo trae: se dice antes, aunque se haya nombrado.
#[test]
fn lo_que_no_va_a_poder_volver_se_pregunta_antes() {
    let (mut s, _) = con_faro(40.0);
    let mut filas = s.filas();
    let suya = filas.iter().position(|f| f.id == "aa").expect("está");
    filas[suya].motor = undaload_engines::EngineKind::Amule;
    let nunca = |s: &mut State, f: &[Fila]| borrar(s, f, Vec::new(), Pregunta::Nunca);
    nunca(&mut s, &[filas[suya].clone()]);
    let dice = |s: &State| s.mensajes.last().expect("contesta").texto.clone();
    assert!(
        dice(&s).contains("no se puede recuperar") && dice(&s).ends_with('?'),
        "{}",
        dice(&s)
    );
    let pide = |s: &State| s.mensajes.last().expect("contesta").para_bajar.clone();
    assert_eq!(pide(&s), Some(ParaBajar::PideBorrar(vec!["aa".into()])));
    assert!(!s.yendose.se_va("aa"), "todavía no se ha tocado");
    // Con otras que sí van a la Papelera, se dice cuál es la que no.
    nunca(&mut s, &filas);
    assert!(dice(&s).contains("está a medias en eD2k") && dice(&s).contains("a la Papelera?"));
}

/// Con el sí se dice de cada una lo que le pasa, y no «Las 2 están en la Papelera» de una que se ha borrado.
#[test]
fn al_decir_que_si_se_cuenta_cada_una() {
    for un_camino in [false, true] {
        let (mut s, _) = con_faro(40.0);
        s.un_camino = un_camino;
        let filas = s.filas();
        assert!(borrar(&mut s, &filas, Vec::new(), Pregunta::Siempre));
        let j = s.mensajes.len() - 1;
        aceptar(&mut s, j);
        let dice = s.mensajes.last().expect("contesta").texto.clone();
        let (entera, sin_llegar) = if un_camino {
            ("Mando «Marea Baja", "Quito «Faro Norte")
        } else {
            ("está en la Papelera.", "He quitado «Faro Norte")
        };
        assert!(dice.contains(entera) && dice.contains(sin_llegar), "{dice}");
        assert_eq!(
            s.en_camino.is_empty(),
            !un_camino,
            "se cuenta cuando consta"
        );
        assert!(filas.iter().all(|f| s.yendose.se_va(&f.id)));
    }
}

/// Quitada al 0 % no ocupa lo que iba a medir.
#[test]
fn a_medias_ocupa_lo_que_lleva() {
    let (s, _) = con_faro(40.0);
    let mut f = s.filas().into_iter().find(|f| f.id == "aa").expect("está");
    f.tamano = Some(1_000);
    assert_eq!(f.ocupa(), Some(400));
    f.progreso = 0.0;
    assert_eq!(f.ocupa(), Some(0));
    // Revisando el disco, el progreso no dice lo que hay.
    f.comprobando = true;
    assert_eq!(f.ocupa(), Some(1_000));
}

/// Nombradas, se borran sin preguntar y con un solo «Deshacer»; y «Faro 1» no se lleva a «Faro 10».
#[test]
fn las_que_se_nombran_se_borran_sin_preguntar() {
    let (mut s, _) = con_faro(100.0);
    let nombres: Vec<String> = s.filas().iter().map(crate::state::Fila::titulo).collect();
    let dice = di(&mut s, &format!("borra {} y {}", nombres[0], nombres[1]));
    assert!(dice.contains("están en la Papelera"), "{dice}");
    let deshacer = |s: &State| {
        let suyos = s
            .mensajes
            .iter()
            .filter(|m| matches!(m.para_bajar, Some(ParaBajar::Borradas(..))));
        suyos.count()
    };
    assert_eq!(deshacer(&s), 1);
    let palabras = |t: &str| vec![t.to_owned()];
    let (s, _) = con_faro(100.0);
    let mut filas = s.filas();
    (filas[0].nombre, filas[1].nombre) = ("Zeta1.txt".into(), "Zeta10.txt".into());
    assert_eq!(las_llamadas(&filas, &palabras("zeta1")).len(), 1);
    assert_eq!(las_llamadas(&filas, &palabras("zeta")).len(), 2);
}

/// Preguntar o comentar lo que se ve no toca nada, tampoco con «Encargarse».
#[test]
fn preguntar_por_la_primera_no_la_descarga() {
    for dicho in [
        "¿la primera está en español?",
        "qué buena pinta tiene la primera",
        "¿se puede descargar en 720p?",
    ] {
        let (mut s, r) = con_faro(100.0);
        s.preferencias.encargarse = true;
        s.mensajes.push(Mensaje {
            resultados: vec![r],
            ..Mensaje::nuevo(Rol::Asistente, "Es esta.")
        });
        let dice = di(&mut s, dicho);
        assert!(
            dice.contains("Faro Norte") && s.altas.is_empty(),
            "{dicho}: {dice}"
        );
    }
}

/// Dar las gracias no pide nada, y sin nada en Descargas no hay nada que buscar.
#[test]
fn lo_que_no_pide_nada_lo_contesta_la_app() {
    for (dicho, dice) in [
        ("gracias", "De nada."),
        ("¿dónde está?", "Aún no hay nada en Descargas."),
        ("páralo", "Aún no hay nada en Descargas."),
    ] {
        let mut s = State::default();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
        assert!(atender(&mut s, 0), "{dicho}");
        assert_eq!(s.mensajes.last().expect("contesta").texto, dice);
    }
}

/// Lo que vio el director: la descarga aún se prepara, y no era la buena. Los cinco mensajes siguientes no lo empeoran.
#[test]
fn con_un_mal_comienzo_lo_siguiente_no_lo_empeora() {
    let r = resultado(
        "The Pioneer Woman S30E08 One Pan Crowd Pleasers 1080p WEB h264",
        SourceKind::TERCERA_DE_MUESTRA,
        Category::Tv,
        1,
        0,
    );
    let mut s = State::default();
    s.altas.insert(r.clave(), crate::state::Alta::default());
    s.mensajes.push(Mensaje::nuevo(
        Rol::Usuario,
        "busca pioneer one y descargamela",
    ));
    s.mensajes.push(Mensaje {
        resultados: vec![r.clone()],
        para_bajar: Some(ParaBajar::Bajadas(vec![r.clave()])),
        sabido: Some(String::new()),
        ..Mensaje::nuevo(
            Rol::Asistente,
            "Descargo «The Pioneer Woman · T30 · E8 · 1080p».",
        )
    });
    let clave = r.clave();
    let dichas =
        |s: &State| -> Vec<String> { s.mensajes.iter().map(|m| m.texto.clone()).collect() };
    let mut antes = dichas(&s);
    let mut dice = |s: &mut State, texto: &str| {
        let suyo = di(s, texto);
        hallado::al_dia(s);
        // Lo ya dicho no se cambia por una orden nueva: se añade.
        let ahora = dichas(s);
        assert_eq!(
            ahora[..antes.len()],
            antes[..],
            "«{texto}» reescribe lo de antes"
        );
        antes = ahora;
        suyo
    };
    let donde = dice(&mut s, "donde la has metido y cuanto le queda");
    assert!(
        donde.contains("se está preparando") && !donde.contains("Descargo"),
        "{donde}"
    );
    for para in ["paralo un momento", "先暂停一下", "pause it"] {
        dice(&mut s, para);
        assert!(s.altas.contains_key(&clave), "«{para}» la quita");
        assert!(
            crate::agente::se_para_al_llegar(&s, &clave),
            "«{para}» no la para"
        );
    }
    dice(&mut s, "venga sigue");
    assert!(s.altas.contains_key(&clave) && !crate::agente::se_para_al_llegar(&s, &clave));
    let pregunta = dice(&mut s, "merece la pena bajar la de 1080?");
    assert!(
        pregunta.contains("1080p") && s.busqueda.is_none(),
        "{pregunta}"
    );
    dice(&mut s, "bórrala anda, q no la voy a ver");
    assert!(s.altas.is_empty(), "ahora sí se quita");
    // Y con ella quitada, lo que se diga no busca nada ni inventa.
    let sigue = dice(&mut s, "venga sigue");
    assert!(
        sigue.contains("no está en Descargas") && s.busqueda.is_none(),
        "{sigue}"
    );
    // Se arrepiente: vuelve esa misma, y no se busca otra.
    dice(&mut s, "bueno no, bájala otra vez");
    assert!(s.altas.contains_key(&clave) && s.busqueda.is_none());
}

/// Que solo haya una descarga no la convierte en «esa»: se hablaba de otra, que no salió.
#[test]
fn de_lo_que_no_ha_salido_no_se_toca_otra() {
    for (borra, para, donde) in [
        (
            "bórrala anda, q no la voy a ver",
            "paralo un momento",
            "donde la has metido y cuanto le queda",
        ),
        (
            "delete it, I'm not going to watch it",
            "pause it for a moment",
            "where did you put it and how long is left",
        ),
        ("删了吧，我不看了", "先暂停一下", "你把它放哪儿了，还要多久"),
    ] {
        let (mut s, _) = con_faro(100.0);
        let antes = crate::candado::filas(&s).len();
        s.mensajes.push(Mensaje::nuevo(
            Rol::Usuario,
            "busca pioneer one y descargamela",
        ));
        s.mensajes.push(Mensaje {
            consulta: Some("pioneer one".to_owned()),
            parecidas: true,
            ..Mensaje::nuevo(Rol::Asistente, "No he encontrado «pioneer one».")
        });
        for dicho in [donde, para, borra] {
            let dice = di(&mut s, dicho);
            assert!(
                dice.contains("«pioneer one» no está en Descargas"),
                "{dicho}: {dice}"
            );
            assert_eq!(crate::candado::filas(&s).len(), antes, "{dicho}");
            assert!(
                s.biblioteca.papelera.is_empty() && s.busqueda.is_none(),
                "{dicho}"
            );
        }
    }
}

/// Arrepentirse, justo después de parar o de seguir, la borra. Y con ella ya borrada, pedirlo otra vez no la devuelve.
#[test]
fn arrepentirse_la_borra_y_repetirlo_no_la_devuelve() {
    for antes in ["paralo un momento", "sigue"] {
        for dicho in [
            "bueno no, borrala",
            "bah, bórrala",
            "déjalo, quítala",
            "mejor bórrala",
            "mejor quitala",
            "al final no la quiero, quítala",
            "actually no, delete it",
            "我不想要了，删掉吧",
        ] {
            let (mut s, _) = con_faro(16.0);
            di(&mut s, "¿cómo va?");
            di(&mut s, antes);
            let filas = crate::candado::filas(&s).len();
            let dice = di(&mut s, dicho);
            assert!(dice.contains("Faro Norte"), "{antes} · {dicho}: {dice}");
            let quitada = matches!(
                s.mensajes.last().expect("contesta").para_bajar,
                Some(ParaBajar::Borradas(..))
            );
            assert!(quitada && filas > 0, "{antes} · {dicho}: {dice}");
        }
    }
    let mut s = State::default();
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "borra Big Buck Bunny"));
    s.mensajes.push(Mensaje {
        para_bajar: Some(ParaBajar::Borradas(AMedias::default(), true)),
        ..Mensaje::nuevo(Rol::Asistente, "«Big Buck Bunny» está en la Papelera.")
    });
    for dicho in ["mejor quitala", "quítala", "bórrala"] {
        let dice = di(&mut s, dicho);
        assert!(dice.starts_with("En la Papelera"), "{dicho}: {dice}");
        assert!(
            matches!(s.mensajes[1].para_bajar, Some(ParaBajar::Borradas(_, true))),
            "{dicho}"
        );
    }
}

/// Depender de algo no es mandarlo ahora.
#[test]
fn si_la_borras_avisame_no_borra_nada() {
    for dicho in [
        "si la borras, avísame",
        "cuando acabe, bórrala",
        "if it fails, delete it",
    ] {
        let (mut s, _) = con_faro(16.0);
        di(&mut s, "¿cómo va?");
        let hechos = s.mensajes.len();
        al_momento(&mut s, dicho);
        let borra = s
            .mensajes
            .iter()
            .skip(hechos)
            .any(|m| matches!(m.para_bajar, Some(ParaBajar::Borradas(..))));
        assert!(!borra, "{dicho}");
    }
}

/// Se arrepiente de borrarla con sus palabras: vuelve esa, sin buscar nada.
#[test]
fn decir_que_era_broma_la_devuelve() {
    for dicho in [
        "q era broma, vuelvela a poner",
        "no, déjala",
        "me he equivocado",
        "me arrepiento, vuelve a bajarla",
        "just kidding, put it back",
        "我开玩笑的",
    ] {
        let (mut s, r) = con_faro(16.0);
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "bueno no, borrala"));
        s.mensajes.push(Mensaje {
            para_bajar: Some(ParaBajar::Borradas(
                AMedias {
                    resultados: vec![r.clone()],
                    ..AMedias::default()
                },
                false,
            )),
            ..Mensaje::nuevo(Rol::Asistente, "He quitado «Faro Norte».")
        });
        s.transferencias.clear();
        let dice = di(&mut s, dicho);
        assert!(
            s.altas.contains_key(&r.clave()) && s.busqueda.is_none(),
            "{dicho}: {dice}"
        );
    }
}

/// Lo que va llegando mientras se busca la que ha pedido aún no es la suya: «ábremelo» no habla de lo primero que se ve.
#[test]
fn mientras_se_busca_la_suya_no_se_habla_de_lo_primero_que_llega() {
    let otro = resultado(
        "Furst, Peter - Don Quijote en el exilio.epub",
        SourceKind::DE_MUESTRA,
        Category::Libros,
        1,
        9,
    );
    let mut s = State {
        busqueda: Some(crate::state::Busqueda {
            id: 7,
            texto: "el quijote".to_owned(),
            se_descarga: true,
            ..Default::default()
        }),
        ..State::default()
    };
    s.mensajes.push(Mensaje::nuevo(
        Rol::Usuario,
        "ahora bajame el quijote en epub",
    ));
    s.mensajes.push(Mensaje {
        busqueda: Some(7),
        resultados: vec![otro],
        ..Mensaje::nuevo(Rol::Asistente, "Busco «el quijote».")
    });
    let dice = di(&mut s, "abremelo");
    assert!(
        dice.contains("el quijote") && !dice.contains("Furst"),
        "{dice}"
    );
}

/// Dar las gracias con una tarea en marcha se contesta, y la tarea sigue.
#[test]
fn gracias_se_contesta_y_no_para_nada() {
    for dicho in [
        "gracias guapa",
        "mil gracias, eres la mejor",
        "thanks a lot!",
        "太谢谢你了",
    ] {
        let mut s = State {
            pensando: true,
            ..State::default()
        };
        assert!(al_momento(&mut s, dicho), "{dicho}");
        assert_eq!(s.mensajes.last().expect("contesta").texto, "De nada.");
        assert!(s.pensando, "{dicho}: sigue con lo que estaba");
    }
    for dicho in ["gracias, ahora bájame Dune", "gracias, ¿cuánto queda?"] {
        assert!(!crate::con_un_si::es_gracias(dicho), "{dicho}");
    }
}

/// La buena llega cuando ya se había dicho que no estaba: se dice en un mensaje nuevo y se descarga, que es lo que se pidió. Si
/// entretanto ha dicho que ya no la quiere, solo se enseña.
#[test]
fn si_sale_mas_tarde_se_dice_y_se_descarga() {
    for la_queria in [true, false] {
        let dicho = "busca pioneer one y descargamela";
        let buena = resultado(
            "Pioneer One S01 720p WEB x264",
            SourceKind::OTRA_DE_MUESTRA,
            Category::Tv,
            3,
            25,
        );
        let plan = undaload_brain::assistant::con_ese_titulo("pioneer one");
        let mut s = State {
            busqueda: Some(crate::state::Busqueda {
                id: 7,
                texto: "pioneer one".to_owned(),
                dicho: dicho.to_owned(),
                pedido: Some(std::sync::Arc::new(crate::encontrar::pedido(&plan, dicho))),
                dictamen: Some(crate::dictamen::Dictamen::NoEsta { casi: None }),
                la_queria,
                ..Default::default()
            }),
            ..State::default()
        };
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
        s.mensajes.push(Mensaje {
            busqueda: Some(7),
            parecidas: true,
            ..Mensaje::nuevo(Rol::Asistente, "No he encontrado «pioneer one».")
        });
        assert!(!hallado::sale_tarde(&mut s), "aún no ha llegado");
        s.resultados = vec![buena.clone()];
        assert!(hallado::sale_tarde(&mut s));
        assert_eq!(s.mensajes[1].texto, "No he encontrado «pioneer one».");
        let nuevo = s.mensajes.last().expect("lo dice");
        assert!(nuevo.texto.contains("Pioneer One"), "{}", nuevo.texto);
        assert_eq!(
            s.altas.contains_key(&buena.clave()),
            la_queria,
            "{}",
            nuevo.texto
        );
        assert!(!hallado::sale_tarde(&mut s), "se dice una vez");
    }
}

/// Sin haber hablado de ninguna, «quítala» no es la única que hay: se pregunta cuál, y no se toca nada.
#[test]
fn sin_haber_hablado_de_ninguna_no_se_toca_la_unica_que_hay() {
    for dicho in [
        "I don't want it after all, remove it",
        "bórrala",
        "páralo",
        "sigue",
        "删了吧",
    ] {
        let (mut s, _) = con_faro(16.0);
        s.mensajes = Vec::new().into();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "asdf"));
        s.mensajes.push(Mensaje::nuevo(
            Rol::Asistente,
            "I'm not sure what you want.",
        ));
        let antes = crate::candado::filas(&s);
        let dice = di(&mut s, dicho);
        assert!(
            dice.contains("Faro Norte") && dice.starts_with("No sé de cuál"),
            "{dicho}: {dice}"
        );
        let ahora = crate::candado::filas(&s);
        assert_eq!(ahora.len(), antes.len(), "{dicho}");
        assert!(s.biblioteca.papelera.is_empty(), "{dicho}");
    }
}

/// Preguntar si la ha quitado no la quita otra vez ni la ofrece: se dice que ya no está.
#[test]
fn preguntar_si_la_ha_quitado_dice_que_ya_no_esta() {
    for dicho in ["¿me la has quitado?", "did you delete it?", "你删了吗？"] {
        let (mut s, _) = con_faro(16.0);
        di(&mut s, "bórrala");
        let dice = di(&mut s, dicho);
        assert!(dice.contains("ya no está en Descargas"), "{dicho}: {dice}");
    }
}

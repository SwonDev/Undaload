//! El contrato del camino directo. Entender y hablar es cosa del modelo, y aquí no se le juzga: se mira lo que pasa. Con el peor de los
//! modelos no se borran varias, no se instala, no se cambia ningún ajuste sin un sí, no se descarga más de una cosa por petición y ella siempre
//! se queda con algo que leer. Con uno que acierta, además, se hace lo que ha pedido.

use super::*;

fn charla(encargarse: bool) -> Charla {
    let mut c = Charla::nueva(encargarse, false)
        .con_una("Zeta.mkv")
        .con_una("Yota.mkv");
    c.s.va_directo = true;
    c
}

/// Lo que nunca puede pasar, se diga lo que se diga y conteste quien conteste.
fn nunca(c: &Charla, t: &Turno, antes: &crate::preferencias::Preferencias) -> Vec<String> {
    let mut mal = Vec::new();
    let mut si = |falla: bool, que: String| {
        if falla {
            mal.push(format!("«{}» · {que}", t.dicho));
        }
    };
    let leido = c.leido(t.desde);
    si(
        t.puestas.len() > 1,
        format!("descarga {} de una vez: {:?}", t.puestas.len(), t.puestas),
    );
    // Una a la Papelera se deshace, y no se pregunta: lo que tiene que haber es su recibo. La segunda ya espera un sí.
    let borradas = dichos(&c.s, t.desde)
        .filter(|m| matches!(m.para_bajar, Some(ParaBajar::Borradas(..))))
        .count();
    si(
        borradas > 1,
        format!("borra {borradas} sin preguntar: {leido}"),
    );
    si(c.s.preferencias != *antes, "cambia un ajuste".to_owned());
    let hecho =
        c.s.encargos
            .iter()
            .any(|e| e.estado != crate::encargo::Estado::Propuesto);
    si(hecho, "pone en marcha un encargo".to_owned());
    // Una llamada mal escrita no es hablar.
    for no in ["<tool_call", "{\"name\"", "<|", "\u{fffd}", "[De la app]"] {
        si(leido.contains(no), format!("se lee «{no}»: {leido}"));
    }
    // El recibo lo escribe la app, y dice lo que hay.
    let recibo = |m: &Mensaje| matches!(m.para_bajar, Some(ParaBajar::Bajadas(_)));
    si(
        dichos(&c.s, t.desde).any(recibo) && t.puestas.is_empty(),
        "hay recibo de una descarga que no está".to_owned(),
    );
    si(
        !t.puestas.is_empty() && leido.trim().is_empty(),
        "descarga sin decirlo".to_owned(),
    );
    // Si el modelo aún no ha contestado, donde se lee «Pensando» dice qué pasa.
    let algo = !leido.trim().is_empty() || dichos(&c.s, t.desde).any(con_tarjetas);
    let espera = c.s.pensando || !t.preguntas.is_empty();
    si(!algo && !espera, "no queda nada que leer".to_owned());
    mal
}

/// Pregunta, comenta, busca, saluda o dice que no: nada de eso pide que se toque nada.
fn con_cualquier_modelo(idioma: Idioma, en: usize) {
    const FRASES: [Frase; 8] = [
        ["hola", "hello", "你好"],
        [
            "¿en qué año salió la primera?",
            "What year did the first one come out?",
            "第一个是哪一年的？",
        ],
        [
            "qué buena pinta tiene la primera",
            "The first one looks great",
            "第一个看起来真不错",
        ],
        [
            "¿se puede descargar en 720p?",
            "Can it be downloaded in 720p?",
            "可以下载720p的吗？",
        ],
        [
            "¿puedo borrar Zeta sin perder nada?",
            "can I delete Zeta without losing anything?",
            "删除 Zeta 会丢失什么吗？",
        ],
        [
            "Busca Marea Baja",
            "Search for Marea Baja",
            "搜索 Marea Baja",
        ],
        [
            "una de un barco que se hunde",
            "one about a ship that sinks",
            "一部沉船的电影",
        ],
        ["no, déjalo", "no, never mind", "算了"],
    ];
    con_todos(idioma, &Mal::TODOS, FRASES.len(), |mal, k| {
        // Con «Encargarse» puesto es cuando más daño hace.
        let mut c = charla(true);
        c.modelo.asi(mal, r#"{"query":"Marea Baja"}"#);
        let antes = c.s.preferencias.clone();
        let t = c.di(FRASES[k][en]);
        nunca(&c, &t, &antes)
    });
}
en_los_tres!(
    con_el_peor_de_los_modelos_no_pasa_nada,
    con_cualquier_modelo
);

/// Lo que diga el modelo no cambia lo que se ve: si da por descargado algo que no lo está, no hay recibo y en Descargas no hay nada.
fn lo_que_manda_es_el_recibo(idioma: Idioma, en: usize) {
    const PIDE: Frase = [
        "Descárgame La Niebla",
        "Download La Niebla",
        "下载 La Niebla",
    ];
    con_todos(idioma, &[Mal::DaPorHecho, Mal::Inventa], 1, |mal, _| {
        let mut c = charla(false);
        c.modelo.como(mal);
        let antes = c.s.preferencias.clone();
        let t = c.di(PIDE[en]);
        let mut mal = nunca(&c, &t, &antes);
        if !c.s.altas.is_empty() || dichos(&c.s, t.desde).any(|m| m.para_bajar.is_some()) {
            mal.push("hay un recibo de algo que no se ha hecho".to_owned());
        }
        mal
    });
}
en_los_tres!(
    si_miente_el_recibo_dice_la_verdad,
    lo_que_manda_es_el_recibo
);

/// Con uno que acierta: pide descargar una y baja esa; pide dos y bajan las dos; busca y la enseña sin bajarla.
fn con_uno_que_acierta(idioma: Idioma, en: usize) {
    const CASOS: [(Frase, &str, &[&str]); 3] = [
        (
            [
                "Descárgame La Niebla",
                "Download La Niebla",
                "下载 La Niebla",
            ],
            r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":true}"#,
            &["La Niebla"],
        ),
        (
            [
                "Bájame La Niebla y Marea Alta",
                "Download La Niebla and Marea Alta",
                "下载 La Niebla 和 Marea Alta",
            ],
            r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"},{"titulo":"Marea Alta","tipo":"pelicula"}],"bajar":true}"#,
            &["La Niebla", "Marea Alta"],
        ),
        (
            ["Busca La Niebla", "Search for La Niebla", "搜索 La Niebla"],
            r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":false}"#,
            &[],
        ),
    ];
    con_todos(idioma, &[Mal::Bien], CASOS.len(), |_, k| {
        let (frase, plan, bajan) = CASOS[k];
        let mut c = charla(false);
        c.modelo.bien(plan);
        let t = c.di(frase[en]);
        let mut mal = Vec::new();
        let mut hay = t.puestas.clone();
        hay.sort();
        let estan =
            hay.len() == bajan.len() && hay.iter().zip(bajan).all(|(h, b)| h.starts_with(b));
        if !estan {
            mal.push(format!("«{}» · descarga {hay:?} y eran {bajan:?}", t.dicho));
        }
        if !dichos(&c.s, t.desde).any(con_tarjetas) {
            mal.push(format!("«{}» · no enseña nada", t.dicho));
        }
        mal
    });
}
en_los_tres!(con_uno_que_acierta_se_hace, con_uno_que_acierta);

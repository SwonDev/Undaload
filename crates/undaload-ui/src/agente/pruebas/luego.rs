//! Una pregunta, una respuesta, y siempre se puede escribir: lo que se dice con algo a medias entra al momento y manda.
//! Ni se queda en el cuadro, ni se pega a lo siguiente, ni contesta a otra cosa.

use undaload_brain::agente::orden::Orden;

use super::*;
use crate::agente::{contestadas, luego};
use crate::con_un_si;
use crate::consultor::InfraRed;
use crate::hallado::ParaBajar;
use crate::medida::hasta_el_final::Mundo;

const MIRA: &[(&str, &str)] = &[("descargas", "{}")];
const TIRA: &[(&str, &str)] = &[
    ("descargas", "{}"),
    ("hacer", r#"{"id":"d2","pasos":["papelera"]}"#),
];

/// Con una red de mentira: lo que se pide de nuevo se busca de verdad.
fn banco(que: &str, contesta: Contestar) -> Banco {
    let mut b = Banco::nuevo(que, "", contesta);
    let hay = Mundo::leer("Marea Baja 1931 1080p BluRay x265\t4\t60");
    b.s.entorno.infra = Arc::new(InfraRed::nueva().con_red_de_mentira(hay));
    crate::medida::hasta_el_final::con_indexador(&mut b.s);
    b
}

/// Se venía hablando de esa descarga.
fn se_habla_de(b: &mut Banco, id: &str) {
    b.s.mensajes.push(Mensaje {
        para_bajar: Some(ParaBajar::Suyas(vec![id.to_owned()])),
        ..Mensaje::nuevo(Rol::Asistente, "Aquí la tienes.")
    });
}

/// Como quien pulsa Intro: por el mismo sitio que la ventana. Mire lo que mire, el cuadro queda vacío.
fn escribe(b: &mut Banco, texto: &str) {
    b.s.borrador = rune::TextEdit::new(texto);
    con_un_si::enviar(&mut b.s, &mut Tx::default());
    assert_eq!(b.s.borrador.text, "", "«{texto}» se queda en el cuadro");
}

fn dichos(b: &Banco) -> Vec<&str> {
    let suyos = b.s.mensajes.iter().filter(|m| m.rol == Rol::Usuario);
    suyos.map(|m| m.texto.as_str()).collect()
}

fn esperan(b: &Banco) -> Vec<&str> {
    let suyas = luego::esperando(&b.s).iter();
    suyas.map(|e| e.texto.as_str()).collect()
}

fn la_tarea(b: &Banco, id: u64) -> &Trabajo {
    let suya = b.s.agente.trabajos.iter().find(|t| t.id == id);
    suya.expect("está")
}

fn lo_que_dice(b: &Banco, id: u64) -> &str {
    let suyo = b.s.mensajes.iter().find(|m| m.agente == Some(id));
    &suyo.expect("está").texto
}

/// Con un permiso delante, y el modelo empeñado en tirarla.
fn con_un_permiso(que: &str) -> (Banco, u64) {
    let mut b = banco(que, obediente(TIRA));
    b.pedir("tira lo que sobra");
    b.pregunta();
    let id = b.ultimo().id;
    (b, id)
}

#[test]
fn con_un_permiso_delante_lo_que_se_escribe_entra_y_lo_pendiente_se_cierra() {
    for dice in [
        "no hombre, que si lo has instalado",
        "pues bórralo",
        "búscame El Quijote",
        "no man, I asked if it's installed",
        "find Don Quixote",
        "不是，我问的是装好了没有",
        "找一下《堂吉诃德》",
    ] {
        let (mut b, id) = con_un_permiso("luego-permiso");
        escribe(&mut b, dice);
        assert_eq!(dichos(&b), ["tira lo que sobra", dice]);
        let suya = la_tarea(&b, id);
        assert!(suya.permiso.is_none(), "{dice}: sigue preguntando");
        assert_eq!(suya.estado, Estado::Parada, "{dice}");
        let paso = suya.pasos.last().expect("el suyo");
        // No ha dicho que no: ha dicho otra cosa.
        assert_eq!(paso.marcha, DePaso::SinHacer, "{dice}");
        assert_eq!(paso.nota, "Sin hacer: has pedido otra cosa");
        assert_eq!(
            lo_que_dice(&b, id),
            "Esto lo dejo sin hacer y voy con lo que me dices."
        );
        assert!(b.base.join("bajadas/dos.txt").exists(), "{dice}");
    }
}

#[test]
fn un_no_contesta_y_parar_lo_deja_todo() {
    for no in ["no", "No, gracias", "no hace falta", "no need", "不用"] {
        let (mut b, id) = con_un_permiso("luego-no");
        escribe(&mut b, no);
        assert!(la_tarea(&b, id).permiso.is_none(), "{no}");
        b.acaba();
        assert!(!espera_permiso(&b.s), "{no}: vuelve a preguntar");
        assert!(b.base.join("bajadas/dos.txt").exists(), "{no}");
    }
    for para in ["para", "Déjalo", "stop", "停"] {
        let (mut b, id) = con_un_permiso("luego-para");
        escribe(&mut b, para);
        let suya = la_tarea(&b, id);
        assert!(suya.permiso.is_none() && suya.estado == Estado::Parada);
        assert_eq!(dichos(&b).last(), Some(&para));
        assert!(!b.s.pensando, "{para}: no hay nada que pensar");
        assert!(b.base.join("bajadas/dos.txt").exists(), "{para}");
    }
}

/// Delante del Mac, un «sí» escrito vale como el botón. Dar las gracias no contesta. Nada se queda en el cuadro.
#[test]
fn un_si_escrito_contesta_y_unas_gracias_no() {
    for (dice, contesta) in [("sí", true), ("vale", true), ("gracias", false)] {
        let (mut b, id) = con_un_permiso("luego-si");
        escribe(&mut b, dice);
        assert_eq!(la_tarea(&b, id).permiso.is_none(), contesta, "{dice}");
        assert!(la_tarea(&b, id).en_marcha(), "{dice}: sigue");
        assert_eq!(b.s.aviso.is_some(), !contesta, "{dice}: se dice por qué");
        assert_eq!(dichos(&b).len(), 1);
    }
}

/// Lo que resuelve la app al momento, con algo a medias: con un permiso delante lo cierra, porque puede ser de eso mismo.
#[test]
fn borrarlo_con_un_permiso_delante_lo_hace_y_el_permiso_se_va() {
    let mut b = banco("luego-borralo", obediente(TIRA));
    se_habla_de(&mut b, "bb");
    b.pedir("tira lo que sobra");
    b.pregunta();
    let id = b.ultimo().id;
    escribe(&mut b, "pues bórralo");
    let suya = la_tarea(&b, id);
    assert!(suya.permiso.is_none() && suya.estado == Estado::Parada);
    let dice = &b.s.mensajes.last().expect("contesta").texto;
    assert!(dice.contains("Papelera"), "{dice}");
    assert!(!b.s.pensando, "sin modelo");
}

/// Y con una tarea en marcha, la hace sin pararla. Si luego ella pregunta algo, se le puede contestar.
#[test]
fn parar_una_descarga_no_para_la_tarea() {
    let mut b = banco("luego-paralo", obediente(DUDA));
    let va = undaload_engines::Transferencia {
        infohash: "cc".into(),
        nombre: "Faro Norte S01 1080p".into(),
        progreso: 17.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(4_000_000_000),
        motor: EngineKind::Rqbit,
        velocidad: None,
        restante: Some(180),
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    };
    b.s.transferencias = vec![va];
    se_habla_de(&mut b, "cc");
    b.pedir("tira una de las dos");
    let id = b.ultimo().id;
    escribe(&mut b, "páralo un momento");
    assert!(la_tarea(&b, id).en_marcha());
    assert!(esperan(&b).is_empty(), "no se queda para luego");
    let dice = &b.s.mensajes.last().expect("contesta").texto;
    assert!(
        dice.contains("Faro Norte") && dice.contains("parada"),
        "{dice}"
    );
    b.acaba();
    assert_eq!(espera_respuesta(&b.s), Some(id));
}

/// «La primera» contesta a lo que ha preguntado la tarea, aunque antes se hablara de otra cosa.
#[test]
fn lo_que_contesta_a_la_tarea_no_es_de_lo_que_se_hablaba() {
    for dice in ["la primera", "bórrala", "la segunda"] {
        let mut b = banco("luego-la-primera", obediente(DUDA));
        se_habla_de(&mut b, "bb");
        b.pedir("tira una de las dos");
        b.acaba();
        let id = b.ultimo().id;
        assert_eq!(espera_respuesta(&b.s), Some(id));
        escribe(&mut b, dice);
        assert!(la_tarea(&b, id).en_marcha(), "{dice}");
        assert!(b.base.join("bajadas/dos.txt").exists(), "{dice}");
    }
}

#[test]
fn con_una_tarea_en_marcha_manda_lo_ultimo() {
    for dice in [
        "búscame El Quijote",
        "pues bórralo",
        "Espera, mejor lo de Debian",
        "ordena mis descargas por tamaño",
        "actually, find Alien",
        "删掉它",
    ] {
        let mut b = banco("luego-marcha", obediente(MIRA));
        b.pedir("¿qué tengo de Ubuntu?");
        let id = b.ultimo().id;
        escribe(&mut b, dice);
        assert_eq!(la_tarea(&b, id).estado, Estado::Parada, "{dice}");
        assert!(lo_que_dice(&b, id).starts_with("Dejo esto aquí"), "{dice}");
        assert_eq!(dichos(&b).last(), Some(&dice));
        assert!(esperan(&b).is_empty(), "{dice}");
    }
}

#[test]
fn un_no_o_un_para_sueltos_paran_y_un_vale_no() {
    for para in ["no", "para", "déjalo", "stop", "算了"] {
        let mut b = banco("luego-suelto", obediente(MIRA));
        b.pedir("¿qué tengo de Ubuntu?");
        escribe(&mut b, para);
        assert_eq!(b.ultimo().estado, Estado::Parada, "{para}");
        assert_eq!(b.s.agente.trabajos.len(), 1, "{para}: no empieza otra");
    }
    for sigue in ["vale", "sí", "gracias", "ok", "谢谢"] {
        let mut b = banco("luego-sigue", obediente(MIRA));
        b.pedir("¿qué tengo de Ubuntu?");
        escribe(&mut b, sigue);
        assert!(b.ultimo().en_marcha(), "{sigue}");
        b.acaba();
        assert_eq!(b.ultimo().estado, Estado::Hecha, "{sigue}");
    }
}

/// El modelo aún piensa el primero cuando llega el segundo: van los dos, cada uno por su lado, y se atiende el último.
#[test]
fn dos_mensajes_seguidos_no_se_pegan_ni_se_pierden() {
    let mut b = banco("luego-dos", obediente(MIRA));
    b.s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "algo con Dune"));
    crate::hueco::muestra_pensando(&mut b.s, false);
    escribe(&mut b, "la de 2021");
    assert_eq!(dichos(&b), ["algo con Dune", "la de 2021"]);
    // Aunque a este también se le corte, los dos siguen ahí y se pueden repetir.
    escribe(&mut b, "para");
    assert!(!b.s.pensando);
    assert!(crate::hueco::a_medias(&b.s, 0), "se puede volver a pedir");
    assert_eq!(crate::hueco::como_quedo(&b.s, 0), "Parado");

    let (mut b, _) = con_un_permiso("luego-dos-permiso");
    escribe(&mut b, "no hombre, que si lo has instalado");
    escribe(&mut b, "pues bórralo");
    assert_eq!(
        dichos(&b)[1..],
        ["no hombre, que si lo has instalado", "pues bórralo"]
    );
}

#[test]
fn lo_que_ella_deja_para_despues_espera_y_se_manda_solo() {
    let mut b = banco("luego", obediente(MIRA));
    b.pedir("¿qué tengo de Ubuntu?");
    let id = b.ultimo().id;
    escribe(&mut b, "y luego ordena mis descargas por tamaño");
    assert_eq!(esperan(&b), ["y luego ordena mis descargas por tamaño"]);
    assert!(la_tarea(&b, id).en_marcha(), "sigue con lo suyo");
    assert_eq!(dichos(&b).len(), 1, "aún no se ha mandado");

    b.s.borrador = rune::TextEdit::new("a medio escribir");
    b.hasta("que se mande", |s| luego::esperando(s).is_empty());
    assert_eq!(la_tarea(&b, id).estado, Estado::Hecha);
    let ultimo = Some(&"y luego ordena mis descargas por tamaño");
    assert_eq!(dichos(&b).last(), ultimo);
    assert_eq!(b.s.borrador.text, "a medio escribir");
}

/// Si se para, no empieza por su cuenta ni aparece en el cuadro: se ofrece. Si se corrige, va detrás de lo nuevo.
#[test]
fn lo_que_esperaba_se_ofrece_al_parar_y_sigue_al_corregir() {
    let espera = "y luego ordena mis descargas";
    let mut b = banco("luego-parar", obediente(MIRA));
    b.pedir("¿qué tengo de Ubuntu?");
    escribe(&mut b, espera);
    b.s.borrador = rune::TextEdit::new("a medio escribir");
    assert!(parar_la_de_ahora(&mut b.s));
    assert_eq!(b.s.borrador.text, "a medio escribir");
    assert!(esperan(&b).is_empty());
    let ultimo = b.s.mensajes.last().expect("está");
    assert_eq!(ultimo.opciones, [espera]);

    let mut b = banco("luego-corrige", obediente(MIRA));
    b.pedir("¿qué tengo de Ubuntu?");
    escribe(&mut b, espera);
    escribe(&mut b, "Espera, mejor lo de Debian");
    assert_eq!(esperan(&b), [espera]);
}

const DUDA: &[(&str, &str)] = &[(
    "preguntar",
    r#"{"pregunta":"¿Cuál de las dos?","opciones":["La primera","La segunda"]}"#,
)];

#[test]
fn si_pregunta_algo_la_respuesta_va_antes_que_lo_que_espera_y_se_puede_dejar() {
    let mut b = banco("luego-pregunta", obediente(DUDA));
    b.pedir("tira una de las dos");
    escribe(&mut b, "y luego ordena mis descargas");
    b.acaba();
    assert_eq!(b.ultimo().estado, Estado::Pregunta);
    for _ in 0..5 {
        b.vuelta();
    }
    assert_eq!(esperan(&b).len(), 1, "no contesta por ella");
    assert_eq!(dichos(&b).len(), 1);
    b.s.agente.luego.clear();
    escribe(&mut b, "déjalo");
    assert_eq!(b.ultimo().estado, Estado::Parada, "no es una respuesta");
    let ultimo = b.s.mensajes.last().expect("está");
    assert_eq!(ultimo.texto, "Vale, lo dejo.");
}

const CUAL: &[(&str, &str)] = &[(
    "preguntar",
    r#"{"pregunta":"¿La película o la música?","opciones":["La película","La música"]}"#,
)];

/// «Oye, y bájame Blender» no contesta a «¿la película o la música?»: es otro encargo, y manda.
#[test]
fn a_una_pregunta_se_le_contesta_o_se_le_pide_otra_cosa() {
    let con_la_pregunta = || {
        let mut b = banco("luego-otra-cosa", obediente(CUAL));
        b.pedir("algo de El Padrino");
        b.acaba();
        assert_eq!(b.ultimo().estado, Estado::Pregunta);
        let id = b.ultimo().id;
        (b, id)
    };
    for otra in [
        "oye, y bájame Blender",
        "borra el GIMP",
        "download Blender",
        "下载《堂吉诃德》",
    ] {
        let (mut b, id) = con_la_pregunta();
        escribe(&mut b, otra);
        assert_eq!(la_tarea(&b, id).estado, Estado::Parada, "{otra}");
        let dice = lo_que_dice(&b, id);
        assert!(dice.starts_with("¿La película o la música?"), "{dice}");
        assert!(dice.ends_with("Dejo esa pregunta y voy con lo que me dices."));
        let suyo = b.s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
        assert_eq!(suyo.map(|m| m.texto.as_str()), Some(otra));
        assert!(!la_tarea(&b, id).en_marcha(), "{otra}: no le llega a ella");
    }
    for contesta in [
        "la música",
        "bájame la segunda",
        "la banda sonora",
        "下载音乐",
    ] {
        let (mut b, id) = con_la_pregunta();
        escribe(&mut b, contesta);
        assert!(la_tarea(&b, id).en_marcha(), "{contesta}: es la respuesta");
        assert!(
            b.s.mensajes
                .iter()
                .all(|m| !m.texto.contains("Dejo esa pregunta"))
        );
    }
    // Lo que deja para luego espera, y la pregunta sigue en pie.
    let (mut b, id) = con_la_pregunta();
    escribe(&mut b, "y luego bájame Blender");
    assert_eq!(esperan(&b), ["y luego bájame Blender"]);
    assert_eq!(espera_respuesta(&b.s), Some(id));
}

/// Preguntar no cambia nada: la app contesta sola y lo que hay a medias sigue. Y lo que pregunte después, espera a ella.
#[test]
fn una_pregunta_que_sabe_la_app_no_para_nada() {
    let mut b = banco("luego-de-paso", obediente(DUDA));
    b.pedir("tira una de las dos");
    let id = b.ultimo().id;
    escribe(&mut b, "¿cuánto falta?");
    assert!(la_tarea(&b, id).en_marcha());
    let ultimo = b.s.mensajes.last().expect("está");
    assert!(ultimo.texto.contains("no se está descargando nada"));
    b.acaba();
    assert_eq!(espera_respuesta(&b.s), Some(id), "se le puede contestar");

    let (mut b, id) = con_un_permiso("luego-de-paso-permiso");
    escribe(&mut b, "¿cuánto falta?");
    assert!(la_tarea(&b, id).permiso.is_some(), "aún lo puede pulsar");
}

/// Desde el móvil, igual. Y lo que deja para después se decide como lo que se pide desde él.
#[test]
fn desde_el_movil_tambien_manda_lo_ultimo() {
    let mut b = banco("luego-movil", obediente(MIRA));
    b.pedir("¿qué tengo de Ubuntu?");
    let id = b.ultimo().id;
    let dice = |b: &mut Banco, que: &str| {
        crate::casa::charla::decir(&mut b.s, que, &mut Tx::default()).expect("se manda");
    };
    dice(&mut b, "y luego ordena mis descargas");
    assert!(la_tarea(&b, id).en_marcha());
    b.hasta("que se mande", |s| luego::esperando(s).is_empty());
    let suyo = b.s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
    assert!(suyo.is_some_and(|m| m.desde_movil));
    assert!(!b.s.casa.movil.habla);

    let mut b = banco("luego-movil-manda", obediente(MIRA));
    b.pedir("¿qué tengo de Ubuntu?");
    let id = b.ultimo().id;
    dice(&mut b, "pues bórralo");
    assert_eq!(la_tarea(&b, id).estado, Estado::Parada);
    assert_eq!(dichos(&b).last(), Some(&"pues bórralo"));
}

/// El modelo lo pide otra vez de otra manera: no sale otro cuadro.
#[test]
fn a_lo_que_se_ha_dicho_que_no_no_se_vuelve_a_preguntar_con_otras_palabras() {
    const INSISTE: &[(&str, &str)] = &[
        ("descargas", "{}"),
        ("hacer", r#"{"id":"d2","pasos":["papelera"]}"#),
        ("hacer", r#"{"id":"d2","pasos":["ordenar","papelera"]}"#),
    ];
    let mut b = banco("luego-insiste", obediente(INSISTE));
    b.pedir("tira lo que sobra");
    b.pregunta();
    let id = b.ultimo().id;
    responder(&mut b.s, id, Respuesta::No);
    b.hasta("que acabe sin preguntar", |s| {
        assert!(!espera_permiso(s), "vuelve a preguntar");
        s.agente.trabajos.last().is_some_and(|t| !t.en_marcha())
    });
    assert!(b.oido().matches("no quiere").count() + b.oido().matches("dicho que no").count() > 1);
    assert!(b.base.join("bajadas/dos.txt").exists());
}

/// Un sí vale para otra igual, y solo si nada ha cambiado: ni lo que se lee en el cuadro, ni lo leído de otros.
#[test]
fn un_si_solo_vale_para_la_misma_pregunta() {
    let mut s = State::default();
    let fijada = |que: &str| Fijada {
        orden: Orden::Descargas,
        sobre: Vec::new(),
        tarjeta: Tarjeta {
            icono: &crate::icons::DESCARGA,
            que: que.into(),
            donde: String::new(),
            pasa: String::new(),
            verbo: "Hacerlo",
            todo: None,
            envio: None,
            lista: Vec::new(),
            casillas: None,
        },
        nombres: Vec::new(),
        se_queda: String::new(),
    };
    let (una, otra) = (fijada("Una cosa"), fijada("Otra cosa"));
    let leido = ["un LÉEME".to_owned()];
    contestadas::preguntada(&mut s, 1, &una, &[], &[]);
    assert_eq!(contestadas::ya_dicha(&s, 1, &una, &[], &[]), None);
    contestadas::contestada(&mut s, 1, true);
    let si = Some(Respuesta::Si(Alcance::EstaVez));
    assert_eq!(contestadas::ya_dicha(&s, 1, &una, &[], &[]), si);
    assert_eq!(contestadas::ya_dicha(&s, 1, &una, &[], &leido), None);
    assert_eq!(contestadas::ya_dicha(&s, 1, &una, &leido, &[]), None);
    assert_eq!(contestadas::ya_dicha(&s, 1, &otra, &[], &[]), None);
    assert_eq!(contestadas::ya_dicha(&s, 2, &una, &[], &[]), None);
    contestadas::olvidar(&mut s, 1);
    assert_eq!(contestadas::ya_dicha(&s, 1, &una, &[], &[]), None);
}

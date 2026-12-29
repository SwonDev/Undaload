//! Lo que se encuentra se puede pulsar y, si se pide, se descarga: lo pone la app, diga lo que diga quien lleva la tarea.

use super::*;
use crate::consultor::InfraRed;
use crate::hallado::{self, ParaBajar};
use crate::medida::hasta_el_final::Mundo;
use crate::state::Resultado;

/// Una serie como la que pidió la persona: la primera suelta, la primera y la segunda juntas, y la tercera hasta el doce.
const SERIE: &str = "Faro Norte S01 1080p x265 Castellano\t9\t140
Faro Norte S01-S02 1080p x265\t18\t210
Faro Norte S03E01-E12 1080p WEB-DL x265\t11\t320
Faro Norte S03E03 1080p WEB-DL\t1\t80
Marea Baja 1931 1080p BluRay x265\t4\t60
Marea Baja 1931 720p x264\t1\t20
La Niebla 1955 1080p BluRay x265\t5\t70
大都会 Metropolis 1927 1080p 中文字幕\t4\t22
Cala Honda 2010 1080p BluRay x265\t2\t90
Cala Honda - Banda Sonora (2010) [FLAC]\t0.3\t4
Pioneer One S01 720p WEB\t2.9\t9
The Pioneer Woman S30E08 One Pan Crowd Pleasers 1080p WEB h264\t0.8\t300";

fn banco(que: &str, encargarse: bool, contesta: Contestar) -> Banco {
    let mut b = Banco::nuevo(que, "", contesta);
    b.s.entorno.infra = Arc::new(InfraRed::nueva().con_red_de_mentira(Mundo::leer(SERIE)));
    crate::medida::hasta_el_final::con_indexador(&mut b.s);
    b.s.preferencias.encargarse = encargarse;
    b
}

fn di(b: &mut Banco, texto: &str) {
    b.s.borrador = rune::TextEdit::new(texto);
    runtime::preguntar(&mut b.s);
}

fn ultimo(s: &State) -> &Mensaje {
    s.mensajes.last().expect("contesta")
}

fn titulos(suyos: &[Resultado]) -> Vec<&str> {
    let mut t: Vec<&str> = suyos.iter().map(|r| r.hit.title.as_str()).collect();
    t.sort_unstable();
    t
}

/// Lo que se ha puesto a descargar, aunque aquí no haya motor que siga con ello.
fn puestas(s: &State) -> Vec<&str> {
    let mut t: Vec<&str> = s.altas.values().map(|a| a.titulo.as_str()).collect();
    t.sort_unstable();
    t
}

fn decidida(s: &State) -> bool {
    s.busqueda
        .as_ref()
        .is_some_and(|b| b.dictamen.is_some() && !b.se_descarga)
}

/// Lo que pasó: buscó tres veces, lo contó de memoria y no puso nada que pulsar.
#[test]
fn una_tarea_que_busca_ensena_las_tarjetas_y_cuenta_lo_que_consta() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"Faro Norte","clase":"series"}"#),
        _ => dice(
            "Temporada 1: #r1. Temporada 2: no aparece en los resultados. Listas para descargar.",
        ),
    });
    let mut b = banco("tarjetas", false, contesta);
    b.pedir("Ordéname las temporadas de Faro Norte");
    b.acaba();
    let m = ultimo(&b.s);
    assert!(
        m.texto.contains("las 3 temporadas de «Faro Norte»") && !m.texto.contains("no aparece"),
        "{}",
        m.texto
    );
    assert!(m.texto.contains("1 a 12"), "{}", m.texto);
    let obra = m.entera.as_ref().expect("lleva sus tarjetas");
    assert_eq!(obra.temporadas().count(), 3);
    let boton = hallado::del_boton(&b.s, m);
    assert_eq!(
        titulos(&boton),
        [
            "Faro Norte S01-S02 1080p x265",
            "Faro Norte S03E01-E12 1080p WEB-DL x265"
        ],
        "la primera suelta sobra: viene con la segunda"
    );
    assert_eq!(
        hallado::rotulo(&b.s, m, &boton),
        "Descargar las 3 temporadas"
    );
    assert!(puestas(&b.s).is_empty(), "no ha pedido descargar");
}

#[test]
fn descargame_con_encargarse_descarga_sin_preguntar_y_se_deshace() {
    let mut b = banco(
        "encargarse",
        true,
        Box::new(|_, _, _| dice("No hago falta.")),
    );
    di(&mut b, "Descárgame las temporadas de la serie Faro Norte");
    b.hasta("que decida", decidida);
    let m = ultimo(&b.s);
    assert!(m.texto.starts_with("Descargo «"), "{}", m.texto);
    let Some(ParaBajar::Bajadas(claves)) = &m.para_bajar else {
        panic!("{:?}", m.para_bajar);
    };
    assert_eq!(claves.len(), 2);
    assert_eq!(puestas(&b.s).len(), 2);
    assert!(b.s.agente.trabajos.is_empty(), "sin modelo");
    let i = b.s.mensajes.len() - 1;
    hallado::deshacer(&mut b.s, i);
    assert!(puestas(&b.s).is_empty() && ultimo(&b.s).para_bajar.is_none());
}

/// Pedir descargar ya es decir que sí, con «Encargarse» o sin él.
#[test]
fn descargar_no_pregunta_nunca() {
    for dicho in [
        "Descárgame las temporadas de la serie Faro Norte",
        "Download all the seasons of Faro Norte",
        "下载 Faro Norte 的所有季",
    ] {
        let mut b = banco(
            "sin-preguntar",
            false,
            Box::new(|_, _, _| dice("No hago falta.")),
        );
        di(&mut b, dicho);
        b.hasta("que decida", decidida);
        assert!(
            matches!(ultimo(&b.s).para_bajar, Some(ParaBajar::Bajadas(_))),
            "{dicho}"
        );
        assert!(!ultimo(&b.s).texto.contains('?'), "{}", ultimo(&b.s).texto);
        assert!(b.s.agente.trabajos.is_empty());
    }
}

/// «Pero me las muestras para poder descargarlas», «la primera»: con lo que ya se encontró, y al momento.
#[test]
fn lo_ya_encontrado_se_ensena_y_se_descarga_sin_volver_a_buscar() {
    let mut b = banco("ensena", false, Box::new(|_, _, _| dice("No hago falta.")));
    di(
        &mut b,
        "Búscame las temporadas de la serie faro norte todas ordenadas, listas para descargar",
    );
    b.hasta("que decida", decidida);
    assert_eq!(ultimo(&b.s).para_bajar, None, "solo ha pedido verlas");
    let busqueda = b.s.busqueda.as_ref().map(|b| b.id);
    di(
        &mut b,
        "Pero me las muestras pra poder descargar los capítulos por favor",
    );
    let con_tarjetas: Vec<usize> = (0..b.s.mensajes.len())
        .filter(|i| b.s.mensajes[*i].entera.is_some())
        .collect();
    assert_eq!(
        con_tarjetas,
        [b.s.mensajes.len() - 1],
        "van en un solo sitio"
    );
    di(&mut b, "la temporada 3");
    assert_eq!(puestas(&b.s).len(), 1);
    di(&mut b, "la temporada 7");
    assert!(ultimo(&b.s).texto.contains("no ha salido"));
    di(&mut b, "descárgalas todas");
    assert_eq!(puestas(&b.s).len(), 2, "{:?}", puestas(&b.s));
    assert_eq!(b.s.busqueda.as_ref().map(|b| b.id), busqueda);
    assert!(b.s.agente.trabajos.is_empty() && !b.s.pensando);
}

/// Varias cosas a la vez: se descargan todas sin preguntar, aunque quien la lleva solo pida una, y lo cuenta la app.
#[test]
fn varias_cosas_se_descargan_todas() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"Marea Baja","clase":"peliculas"}"#),
        1 => pide("bajar", r#"{"ids":["r1"]}"#),
        2 => pide("buscar", r#"{"texto":"La Niebla","clase":"peliculas"}"#),
        3 => pide("buscar", r#"{"texto":"Viento Sur","clase":"peliculas"}"#),
        _ => dice("Las tres están descargándose."),
    });
    let mut b = banco("varias", false, contesta);
    b.pedir("Descárgame Marea Baja, La Niebla y Viento Sur");
    b.hasta("que acabe sin preguntar", |s| {
        assert!(!espera_permiso(s));
        s.agente.trabajos.last().is_some_and(|t| !t.en_marcha())
    });
    let m = ultimo(&b.s);
    let Some(ParaBajar::Bajadas(claves)) = &m.para_bajar else {
        panic!("{:?}: {}", m.para_bajar, m.texto);
    };
    assert_eq!(claves.len(), 2, "{}", m.texto);
    assert_eq!(m.resultados.len(), 2, "{:?}", titulos(&m.resultados));
    assert!(
        m.texto.contains("No he encontrado «Viento Sur»"),
        "{}",
        m.texto
    );
    assert!(!m.texto.contains("tres"), "{}", m.texto);
}

/// Lo que no va de lo encontrado sigue su camino.
#[test]
fn sin_nada_encontrado_no_se_mete_en_medio() {
    let mut s = State::default();
    for dicho in ["la primera", "descárgalas", "sí", "muéstramelas"] {
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
        let i = s.mensajes.len() - 1;
        assert!(!hallado::atender(&mut s, i), "{dicho}");
    }
}

/// Lo que pasó: la frase empezaba por «pero», se tomaba por un límite, y con «Encargarse» puesto preguntaba hasta para buscar.
#[test]
fn buscar_no_pide_permiso() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"Faro Norte","clase":"series"}"#),
        1 => pide("buscar", r#"{"texto":"Marea Baja","clase":"peliculas"}"#),
        _ => dice("Listo."),
    });
    let mut b = banco("sin-permiso", true, contesta);
    b.pedir("Pero no me gusta nada esperar, enséñame Faro Norte y Marea Baja");
    b.hasta("que acabe sin preguntar", |s| {
        assert!(!espera_permiso(s));
        s.agente.trabajos.last().is_some_and(|t| !t.en_marcha())
    });
    assert_eq!(ultimo(&b.s).resultados.len(), 3);
}

/// Hacía cuatro búsquedas seguidas, una por temporada, y mientras no enseñaba nada.
#[test]
fn varias_temporadas_son_una_sola_busqueda_y_se_ven_segun_llegan() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide(
            "buscar",
            r#"{"texto":"Faro Norte","temporada":2,"clase":"series"}"#,
        ),
        1 => pide(
            "buscar",
            r#"{"texto":"Faro Norte","temporada":1,"clase":"series"}"#,
        ),
        2 => pide(
            "buscar",
            r#"{"texto":"Faro Norte temporada 3","clase":"series"}"#,
        ),
        3 => {
            std::thread::sleep(Duration::from_millis(400));
            dice("Listas.")
        }
        _ => dice("Listas."),
    });
    let mut b = banco("una-sola", false, contesta);
    b.pedir("Ordéname las temporadas de Faro Norte, luego la segunda y luego la tercera");
    b.hasta("que se vean antes de acabar", |s| {
        let m = ultimo(s);
        assert!(s.agente.trabajos.last().is_some_and(Trabajo::en_marcha));
        m.entera.is_some()
    });
    let primera = b.s.busqueda.as_ref().map(|b| b.id);
    b.acaba();
    assert_eq!(
        b.s.busqueda.as_ref().map(|b| b.id),
        primera,
        "no busca otra vez"
    );
    let obra = ultimo(&b.s).entera.as_ref().expect("siguen ahí");
    assert_eq!(obra.temporadas().count(), 3);
}

/// Solo pregunta dónde está, y quien lleva la tarea quiere descargar otra.
#[test]
fn a_una_pregunta_no_se_le_contesta_descargando() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"Marea Baja","clase":"peliculas"}"#),
        1 => pide("bajar", r#"{"ids":["r1"]}"#),
        _ => dice("La estoy descargando."),
    });
    let mut b = banco("pregunta", true, contesta);
    b.pedir("¿dónde está?");
    b.acaba();
    assert!(puestas(&b.s).is_empty() && b.s.encargos.is_empty());
    assert!(b.oido().contains("no lo ha pedido"));
}

/// Está en la lista, y decía «no he encontrado» sin enseñarla: un título solo en chino no se parte en palabras.
#[test]
fn un_titulo_en_chino_que_ha_salido_se_ensena() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"大都会","clase":"peliculas"}"#),
        _ => dice("没有找到。"),
    });
    let mut b = banco("chino", true, contesta);
    b.pedir("下载电影大都会");
    b.acaba();
    let m = ultimo(&b.s);
    assert_eq!(m.resultados.len(), 1, "{}", m.texto);
}

/// «Bájame sintel anda» preguntaba si la película o la música, con la película compartida por veinte veces más gente.
#[test]
fn si_una_gana_de_calle_se_descarga_esa_y_se_dice() {
    let mut b = banco(
        "de-calle",
        false,
        Box::new(|_, _, _| dice("No hago falta.")),
    );
    b.s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "bajame cala honda anda"));
    let plan = undaload_brain::assistant::con_ese_titulo("Cala Honda");
    runtime::aplicar(
        &mut b.s,
        runtime::Evento::Asistente(Ok(Decision::Search(plan))),
    );
    b.hasta("que decida", decidida);
    let m = ultimo(&b.s);
    assert_eq!(puestas(&b.s), ["Cala Honda (2010)"], "{}", m.texto);
    assert!(
        m.texto.starts_with("Descargo «Cala Honda (2010)"),
        "{}",
        m.texto
    );
}

/// «He bajado GIMP y al llegar se instalará solo»: se quedaba escrito, y no se instaló.
#[test]
fn lo_que_promete_quien_lleva_la_tarea_no_se_queda_escrito() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"Marea Baja","clase":"peliculas"}"#),
        1 => pide("bajar", r#"{"ids":["r1"],"despues":["convertir_tele"]}"#),
        _ => dice("La he bajado y al llegar se convertirá sola."),
    });
    let mut b = banco("promete", true, contesta);
    b.pedir("Descárgame Marea Baja y conviértela para la tele");
    b.acaba();
    let texto = |s: &State| ultimo(s).texto.clone();
    assert!(
        texto(&b.s).starts_with("Voy con «"),
        "{}: {}",
        texto(&b.s),
        b.oido()
    );
    let suyo = b.s.encargos.last().map(|e| e.id).expect("hay encargo");
    crate::encargo::parar(&mut b.s, suyo);
    b.vuelta();
    assert!(texto(&b.s).contains("sin hacer"), "{}", texto(&b.s));
}

/// Lleva las dos palabras y no es ella: ni se le ofrece a quien elige, ni se descarga aunque insista.
#[test]
fn llevar_las_palabras_no_es_ser_la_obra() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"pioneer one","clase":"series"}"#),
        1 => pide("bajar", r#"{"ids":["r2"]}"#),
        2 => pide("bajar", r#"{"ids":["r1"]}"#),
        _ => dice("Listo."),
    });
    let mut b = banco("parecerse", true, contesta);
    b.pedir("venga ahora busca pioneer one y descargamela");
    b.acaba();
    let puestas = puestas(&b.s);
    assert!(
        !puestas.is_empty() && puestas.iter().all(|t| t.starts_with("Pioneer One")),
        "{puestas:?}"
    );
    let oido = b.oido();
    assert!(
        oido.contains("la obra pedida") && !oido.contains("solo la menciona"),
        "{oido}"
    );
}

/// Preguntar por lo que se tiene delante no lanza otra búsqueda, la entienda la app o no.
#[test]
fn una_pregunta_no_busca_lo_que_nadie_ha_nombrado() {
    let contesta: Contestar = Box::new(|n, _, _| match n {
        0 => pide("buscar", r#"{"texto":"La Niebla","clase":"peliculas"}"#),
        _ => dice("No lo sé."),
    });
    let mut b = banco("no-busca", true, contesta);
    di(&mut b, "busca Marea Baja");
    b.hasta("que decida", decidida);
    let antes = b.s.busqueda.as_ref().map(|b| b.id);
    b.pedir("¿tú la verías hoy o la dejo para otro día?");
    b.acaba();
    assert_eq!(
        b.s.busqueda.as_ref().map(|b| b.id),
        antes,
        "no busca otra vez"
    );
}

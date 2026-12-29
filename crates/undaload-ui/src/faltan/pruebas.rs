use undaload_sources::{Category, SourceKind};

use super::*;
use crate::eleccion::Criterio;
use crate::escenas;
use crate::seguidos;

#[test]
fn se_dice_cuales_sin_hacer_una_lista() {
    assert_eq!(cuales(&[3]), "el 3");
    assert_eq!(cuales(&[3, 5]), "el 3 y el 5");
    assert_eq!(cuales(&[3, 5, 6, 9]), "el 3, el 5 y 2 más");
}

/// Con la escena de lo que se sigue: a «Caminandes» le faltan capítulos de una temporada empezada.
fn con_lo_que_falta() -> (State, u32, Vec<u32>) {
    let preparar = escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "siguiendo")
        .expect("está")
        .1;
    let mut s = State::default();
    preparar(&mut s);
    let suya = proximos::la_que_se_llama(&s, "Caminandes").expect("se sigue");
    let faltan = suya.faltan.expect("le faltan");
    (s, faltan.temporada, faltan.episodios)
}

fn copia(temporada: u32, episodio: u32) -> Resultado {
    escenas::resultado(
        &format!("Caminandes S{temporada:02}E{episodio:02} 1080p WEB-DL Castellano"),
        SourceKind::DE_MUESTRA_CON_SERIES,
        Category::Tv,
        1,
        40,
    )
}

#[test]
fn baja_los_que_hay_y_dice_que_pasa_con_los_demas() {
    let (mut s, temporada, faltan) = con_lo_que_falta();
    let [primero, resto @ ..] = &faltan[..] else {
        panic!("faltan varios")
    };
    assert!(!resto.is_empty());
    s.faltan.poner_buscando("Caminandes");
    let sin = resto.iter().map(|e| (*e, Motivo::SinIdioma("español")));
    recibir(
        &mut s,
        Buscados {
            serie: "Caminandes".into(),
            temporada,
            elegidos: vec![(vec![*primero], copia(temporada, *primero))],
            sin: sin.collect(),
        },
    );
    assert!(!s.faltan.se_busca("Caminandes"));
    assert!(s.altas.contains_key(&copia(temporada, *primero).clave()));
    let quedan = proximos::la_que_se_llama(&s, "Caminandes").and_then(|x| x.faltan);
    assert_eq!(
        quedan.map(|f| f.episodios).as_deref(),
        Some(resto),
        "ese ya viene"
    );
    let dicho = s
        .aviso
        .as_ref()
        .map(|a| a.texto.clone())
        .unwrap_or_default();
    assert!(
        dicho.starts_with("Se está descargando el que faltaba"),
        "{dicho}"
    );
    assert!(dicho.contains("no en español"), "{dicho}");
}

#[test]
fn si_mientras_se_buscaba_ya_se_pidio_no_se_baja_dos_veces() {
    let (mut s, temporada, faltan) = con_lo_que_falta();
    let hallados = |s: &mut State| {
        recibir(
            s,
            Buscados {
                serie: "Caminandes".into(),
                temporada,
                elegidos: vec![(vec![faltan[0]], copia(temporada, faltan[0]))],
                sin: Vec::new(),
            },
        );
    };
    hallados(&mut s);
    let altas = s.altas.len();
    s.aviso = None;
    hallados(&mut s);
    assert_eq!((s.altas.len(), s.aviso.is_none()), (altas, true));
}

#[test]
fn el_porque_se_apunta_con_su_episodio_y_sin_el_enlace() {
    let s = State::default();
    let (buena, mala) = (copia(2, 3), {
        let mut r = copia(2, 3);
        r.hit.title = "Caminandes S02E03 720p WEB-DL Castellano".into();
        r.hit.infohash = None;
        r.hit.magnet = Some("magnet:?xt=urn:btih:secreto".into());
        r
    });
    let copias = [buena.clone(), mala];
    seguidos::abrir(&s.entorno.seguidos).apuntar_no_elegidas(
        "caminandes s02e03",
        &copias,
        Some(&buena),
        &Criterio::default(),
        0,
    );
    let hay = por_que_no(&s, &["Caminandes"]);
    let suyas = &hay[&(2, 3)];
    assert_eq!(suyas.len(), 1);
    assert_eq!(suyas[0].porque.frase(), "Se ve peor: 720p");
    assert!(
        !serde_json::to_string(suyas)
            .expect("json")
            .contains("secreto")
    );
    assert_eq!(las_demas_de(&s, &buena), *suyas);
    // Las de otra serie que empieza igual no son suyas.
    assert!(por_que_no(&s, &["Caminandes Origins"]).is_empty());
}

use undaload_sources::SourceKind;

use super::*;
use crate::eleccion::Criterio;
use crate::state::Busqueda;

const AHORA: i64 = 1_800_000_000;

fn copia(titulo: &str) -> Resultado {
    crate::escenas::resultado(titulo, SourceKind::OTRA_DE_MUESTRA, Category::Movies, 6, 90)
}

fn con(titulos: &[&str], año: Option<u16>, criterio: &Criterio, desde: i64) -> Hallada {
    let copias = titulos.iter().map(|t| copia(t)).collect();
    let nombres = ["Mareas del norte".to_owned(), "Northern Tides".to_owned()];
    decidir(copias, &nombres, año, criterio, desde, AHORA)
}

fn motivo(h: Hallada) -> Motivo {
    match h {
        Hallada::AunNo(m) => m,
        Hallada::Esta(r) => panic!("no toca aún: {}", r.hit.title),
    }
}

fn titulo(h: Hallada) -> String {
    match h {
        Hallada::Esta(r) => r.hit.title,
        Hallada::AunNo(m) => panic!("{m:?}"),
    }
}

#[test]
fn se_espera_a_una_copia_buena_de_esa_pelicula() {
    let c = Criterio::default();
    let hace_mucho = AHORA - 90 * 86_400;
    let de = |t: &[&str]| con(t, Some(2027), &c, hace_mucho);
    // Otra que se llama parecido, otra del mismo nombre y de hace años, y una serie.
    let ajenas = [
        "Mareas del norte 2 (2027) 1080p WEB-DL",
        "Mareas del norte (1954) 1080p BluRay",
        "Mareas del norte S01E01 1080p WEB-DL",
        "Mareas del norte 1080p WEB-DL",
    ];
    assert_eq!(motivo(de(&ajenas)), Motivo::SinEstrenar);
    let malas = [
        "Mareas del norte (2027) 1080p HDCAM",
        "Northern Tides 2027 TELESYNC x264",
        "Northern Tides 2027 DVDSCR",
    ];
    assert_eq!(motivo(de(&malas)), Motivo::SoloMalas);
    let mut todas = malas.to_vec();
    todas.push("Northern Tides 2027 1080p WEB-DL x265");
    assert_eq!(titulo(de(&todas)), "Northern Tides 2027 1080p WEB-DL x265");
}

/// Recién salida y sin el idioma que se quiere, se da un rato a que salga otra; si no sale, con un idioma dicho no se
/// baja una que no se entiende.
#[test]
fn se_da_un_rato_a_que_salga_en_su_idioma() {
    let ingles = ["Northern Tides 2027 1080p WEB-DL English"];
    let c = Criterio {
        idioma: Some("es".into()),
        ..Criterio::default()
    };
    let recien = con(&ingles, Some(2027), &c, AHORA - 60);
    assert_eq!(motivo(recien), Motivo::Esperando);
    let luego = con(&ingles, Some(2027), &c, AHORA - 86_400);
    assert_eq!(motivo(luego), Motivo::SinIdioma("español"));
    let suya = ["Mareas del norte (2027) 1080p WEB-DL Castellano"];
    assert_eq!(titulo(con(&suya, Some(2027), &c, AHORA)), suya[0]);
}

fn buscando(texto: &str, hay: &[&str]) -> State {
    State {
        busqueda: Some(Busqueda {
            texto: texto.into(),
            brutos: hay.iter().map(|t| copia(t)).collect(),
            ..Busqueda::default()
        }),
        ..State::default()
    }
}

#[test]
fn se_ofrece_solo_si_hace_falta_esperarla() {
    let mia = Some(("mareas del norte".to_owned(), 2027));
    let llana = |s: &State| propuesta(s).map(|(t, a)| (t.to_lowercase(), a));
    let de_cine = ["Mareas del norte (2027) HDCAM"];
    assert_eq!(llana(&buscando("mareas del norte 2027", &de_cine)), mia);
    assert_eq!(llana(&buscando("mareas del norte 2027", &[])), mia);
    let buena = ["Mareas del norte (2027) 1080p WEB-DL"];
    assert_eq!(llana(&buscando("mareas del norte 2027", &buena)), None);
    assert_eq!(llana(&buscando("mareas del norte", &[])), None, "sin año");
    let mut s = buscando("mareas del norte 2027", &[]);
    s.preferencias.privada = true;
    assert_eq!(llana(&s), None, "en privado no se apunta");
}

#[test]
fn se_apunta_una_vez_y_al_llegar_deja_de_esperarse() {
    let mut s = buscando("mareas del norte 2027", &[]);
    esperarla(&mut s);
    let id = s.preferencias.personas[0].id.clone();
    assert!(s.preferencias.personas[0].bajar && s.preferencias.personas[0].vale());
    assert_eq!(propuesta(&s), None, "ya se espera");
    assert!(matches!(
        Seguido::leer(&id),
        Some(Seguido::Pelicula {
            año: Some(2027),
            ..
        })
    ));
    // A quien se sigue de verdad no lo quita.
    s.preferencias.personas.push(Persona {
        id: "mb:x".into(),
        nombre: "X".into(),
        ..Persona::default()
    });
    llego(&mut s, "mb:x");
    assert_eq!(s.preferencias.personas.len(), 2);
    llego(&mut s, &id);
    assert_eq!(s.preferencias.personas.len(), 1);
}

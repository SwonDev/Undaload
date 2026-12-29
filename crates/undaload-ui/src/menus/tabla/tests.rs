use std::collections::HashMap;

use super::*;
use crate::llegar::atajos;
use crate::ordenes::ORDENES;

fn linea(id: &str) -> Linea {
    Linea::nueva(id, id)
}

fn puestas(hoja: &Hoja) -> Vec<Vec<String>> {
    let grupo = |g: &Vec<Linea>| g.iter().map(|l| l.nombre.clone()).collect();
    hoja.grupos.iter().map(grupo).collect()
}

fn reparte(ids: &[&str]) -> Vec<Vec<String>> {
    let lineas = ids.iter().map(|id| linea(id)).collect();
    puestas(&repartir(&Preferencias::default(), Ambito::Otro, lineas))
}

#[test]
fn ninguna_orden_esta_dos_veces() {
    for (i, v) in VERBOS.iter().enumerate() {
        let otra = VERBOS[i + 1..].iter().find(|o| o.id == v.id);
        assert!(otra.is_none(), "«{}» está dos veces", v.id);
    }
}

#[test]
fn en_un_mismo_sitio_ninguna_tecla_hace_dos_cosas() {
    for donde in [Ambito::Biblioteca, Ambito::Descargas, Ambito::Lateral] {
        let mut puestas: HashMap<&str, &str> = HashMap::new();
        for v in VERBOS.iter().filter(|v| v.teclas_en.contains(&donde)) {
            assert!(
                atajos::leida(&atajos::visible(v.tecla)).is_some(),
                "{}",
                v.id
            );
            if let Some(otra) = puestas.insert(v.tecla, v.id) {
                panic!("{donde:?}: «{}» y «{otra}» llevan {}", v.id, v.tecla);
            }
        }
    }
}

#[test]
fn las_de_la_barra_de_menus_existen() {
    for v in VERBOS {
        if let Some(id) = v.id.strip_prefix("orden:") {
            assert!(ORDENES.iter().any(|o| o.id == id), "no hay orden «{id}»");
        }
    }
}

#[test]
fn quitar_va_al_final_y_aparte_aunque_este_solo() {
    assert_eq!(
        reparte(&["papelera", "nombre", "ver", "mover", "tele"]),
        [
            vec!["ver", "tele"],
            vec!["nombre", "mover"],
            vec!["papelera"]
        ]
    );
}

#[test]
fn una_parte_de_una_sola_orden_se_junta_con_la_de_al_lado() {
    assert_eq!(
        reparte(&[
            "ver", "finder", "nombre", "mover", "enviar", "ficha", "quitar"
        ]),
        [
            vec!["ver", "finder"],
            vec!["nombre", "mover"],
            vec!["enviar", "ficha"],
            vec!["quitar"]
        ]
    );
}

#[test]
fn con_las_seis_partes_llenas_compartir_se_abre_aparte() {
    let hay = reparte(&[
        "ver",
        "visto",
        "tele",
        "mirar",
        "abrir",
        "finder",
        "nombre",
        "mover",
        "ordenar-por",
        "filtrar",
        "enviar",
        "publicar",
        "compartir",
        "que-es",
        "dentro",
        "analizar",
        "quitar",
    ]);
    assert_eq!(hay.len(), PARTES, "{hay:?}");
    assert_eq!(hay[3], ["Compartir", "que-es", "dentro", "analizar"]);
}

#[test]
fn lo_que_va_junto_se_pliega_si_son_varias() {
    let hoja = repartir(
        &Preferencias::default(),
        Ambito::Otro,
        ["marcha", "primera", "ultima", "duplicar", "nombre"]
            .map(linea)
            .into(),
    );
    assert_eq!(
        puestas(&hoja),
        [vec!["marcha", "En la cola"], vec!["nombre", "duplicar"]]
    );
    assert!(hoja.buscar("primera").is_some() && hoja.buscar("duplicar").is_some());
}

#[test]
fn lo_que_no_se_puede_se_dice_una_vez_por_motivo() {
    let no = |id: &str, por: &str| {
        let mut l = linea(id);
        l.no = Some(por.to_owned());
        l
    };
    let hoja = repartir(
        &Preferencias::default(),
        Ambito::Otro,
        vec![
            no("enviar", "falta analizarla"),
            no("abrir", "falta analizarla"),
            no("ver", "falta analizarla"),
            no("mover", "su disco no está"),
            linea("quitar"),
        ],
    );
    let apagadas: Vec<&str> = hoja
        .lineas()
        .filter(|l| !l.se_puede())
        .map(|l| l.id.as_str())
        .collect();
    assert_eq!(apagadas, ["ver", "mover"]);
    assert!(hoja.buscar("quitar").is_some());
}

#[test]
fn la_tecla_es_la_de_ese_sitio_y_la_que_haya_puesto_la_persona() {
    let mut p = Preferencias::default();
    let tecla = |p: &Preferencias, donde| {
        let hoja = repartir(p, donde, vec![linea("favorito")]);
        hoja.buscar("favorito").expect("está").tecla.clone()
    };
    assert_eq!(tecla(&p, Ambito::Biblioteca), "⌘L");
    assert_eq!(tecla(&p, Ambito::Descargas), "", "ahí no hace nada");
    p.atajos.insert("favorito".into(), "cmd+shift+l".into());
    assert_eq!(tecla(&p, Ambito::Biblioteca), "⇧⌘L");
}

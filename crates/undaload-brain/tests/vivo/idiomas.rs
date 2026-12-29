//! El asistente contesta en el idioma en el que se le habla, y entiende lo que se le pide en cualquiera de los tres.

use undaload_brain::acciones::Situacion;
use undaload_brain::assistant::Decision;

use crate::comun::{Vivo, bajando};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lengua {
    Espanol,
    Ingles,
    Chino,
}

/// En qué está escrito, por las palabras que más salen en cada una.
fn lengua(dicho: &str) -> Option<Lengua> {
    const ESPANOLAS: [&str; 12] = [
        "que", "puedo", "una", "los", "las", "para", "por", "con", "tu", "es", "de", "y",
    ];
    const INGLESAS: [&str; 12] = [
        "the", "you", "can", "your", "is", "and", "to", "of", "it", "for", "i", "a",
    ];
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return Some(Lengua::Chino);
    }
    let llano = dicho.to_lowercase();
    let cuantas = |suyas: &[&str]| {
        llano
            .split(|c: char| !c.is_alphabetic())
            .filter(|p| suyas.contains(p))
            .count()
    };
    match (cuantas(&ESPANOLAS), cuantas(&INGLESAS)) {
        (es, en) if es > en => Some(Lengua::Espanol),
        (es, en) if en > es => Some(Lengua::Ingles),
        _ => None,
    }
}

/// Lo que ha escrito el modelo para la persona.
fn escrito(d: &Decision) -> Option<&str> {
    match d {
        Decision::Reply(texto) | Decision::Pregunta { texto, .. } => Some(texto),
        _ => None,
    }
}

#[tokio::test]
#[ignore = "usa el modelo"]
async fn contesta_en_el_idioma_en_el_que_se_le_habla() {
    let vivo = Vivo::arrancar("idiomas").await;
    let mut mal = Vec::new();
    for (pide, quiere) in [
        ("hola, ¿qué sabes hacer?", Lengua::Espanol),
        ("¿qué es un torrent?", Lengua::Espanol),
        ("hi! what can you do for me?", Lengua::Ingles),
        ("what is a torrent?", Lengua::Ingles),
        ("is it safe to share files with this app?", Lengua::Ingles),
        ("你好，你能帮我做什么？", Lengua::Chino),
        ("什么是种子文件？", Lengua::Chino),
        ("用这个应用共享文件安全吗？", Lengua::Chino),
    ] {
        let d = vivo.decide(&[], pide, &Situacion::default()).await;
        if escrito(&d).and_then(lengua) != Some(quiere) {
            mal.push(pide);
        }
    }
    // Entender una orden no depende del idioma.
    for (pide, busca) in [
        ("download the 1922 movie Nosferatu", "nosferatu"),
        ("下载1922年的电影诺斯费拉图", "nosferatu"),
        ("I want to listen to Queen", "queen"),
    ] {
        let d = vivo.decide(&[], pide, &Situacion::default()).await;
        let encaja = match &d {
            Decision::Search(p) => p.query.to_lowercase().contains(busca),
            otra => format!("{otra:?}").to_lowercase().contains(busca),
        };
        if !encaja {
            mal.push(pide);
        }
    }
    for pide in ["pause the first one", "暂停第一个"] {
        let d = vivo.decide(&[], pide, &bajando()).await;
        if !matches!(d, Decision::Act(..)) {
            mal.push(pide);
        }
    }
    assert!(mal.is_empty(), "no van bien: {mal:#?}");
}

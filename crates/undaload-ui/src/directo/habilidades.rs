//! Las habilidades, por el camino directo: las de la app y las que la persona ha puesto en su carpeta, `habilidades`, junto a sus ajustes.

use std::path::Path;

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::habilidades::{self, Habilidad};
use undaload_brain::agente::saber;

use super::Hace;
use crate::state::{Rol, State};

/// Las suyas que se miran, y lo que puede ocupar cada una.
const CABEN: usize = 60;
const OCUPA: u64 = 64_000;

/// Lo que la app sabe de sí misma. Nada, si no es eso lo que pide.
pub(super) fn ayuda(s: &State, l: &Llamada) -> Option<Hace> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Pide {
        que: String,
    }
    if l.nombre != "ayuda_de_undaload" {
        return None;
    }
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let dicho = s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
    let dicho = dicho.map_or("", |m| m.texto.as_str());
    let hay = saber::consultar(&p.que, dicho);
    let ajustes = format!(
        "Its own settings, all of them, each with its id. The tool ajuste, in the group ajustes, says how one is and what it can be, and changes it; they are in Ajustes with that same name:\n{}",
        crate::agente::ajustes::como_se_llaman()
    );
    if hay.is_empty() {
        return Some(Hace::Sabe(format!(
            "There is no help page about that. Look first if it is one of these settings.\n{ajustes}\nIf it is none of them, do not say that Undaload does it, nor that it cannot: say you do not know, or look with its tools."
        )));
    }
    Some(Hace::Sabe(format!(
        "What Undaload does. If a tool is named here, use it instead of telling them where to click, and never say its name to them. «Ella» is the person:\n- {}\n{ajustes}",
        hay.join("\n- ")
    )))
}

/// Le da la que pide. Nada, si no es eso lo que pide.
pub(super) fn hacer(s: &State, l: &Llamada) -> Option<Hace> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Pide {
        cual: String,
    }
    if l.nombre != "habilidad" {
        return None;
    }
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let suyas = s.entorno.junto_a_ajustes("habilidades");
    let suyas = suyas.map(|c| las_de(&c)).unwrap_or_default();
    let cual = p.cual.trim().to_lowercase();
    let mut todas = suyas.iter().chain(DE_SERIE.iter());
    let dice = match todas.find(|h| h.nombre.to_lowercase() == cual) {
        Some(h) => h.como.clone(),
        None if suyas.is_empty() => format!(
            "That one does not exist. These are all:\n{}",
            habilidades::lista(&DE_SERIE)
        ),
        None => format!("The ones they have added:\n{}", habilidades::lista(&suyas)),
    };
    Some(Hace::Sabe(dice))
}

static DE_SERIE: std::sync::LazyLock<Vec<Habilidad>> =
    std::sync::LazyLock::new(habilidades::de_serie);

/// Las que ha puesto la persona: `nombre/SKILL.md` o un `.md` suelto.
fn las_de(carpeta: &Path) -> Vec<Habilidad> {
    let Ok(dentro) = std::fs::read_dir(carpeta) else {
        return Vec::new();
    };
    let leer = |ruta: &Path| {
        let m = ruta.metadata().ok()?;
        let cabe = m.is_file() && m.len() <= OCUPA;
        cabe.then(|| std::fs::read_to_string(ruta).ok()).flatten()
    };
    let mut suyas: Vec<Habilidad> = dentro
        .flatten()
        .take(CABEN)
        .filter_map(|e| {
            let ruta = e.path();
            let ruta = if ruta.is_dir() {
                ruta.join("SKILL.md")
            } else {
                ruta
            };
            let es = ruta.extension().is_some_and(|x| x == "md");
            habilidades::leer(&leer(&ruta).filter(|_| es)?)
        })
        .collect();
    suyas.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    suyas
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Preguntó si se podía bajar solo de noche, y la ayuda no lo sabía: hay un ajuste para eso, y se llama de otra manera.
    #[test]
    fn quien_pregunta_por_la_app_sabe_que_ajustes_hay() {
        for que in ["programar descargas de noche", "asdf qwer"] {
            let l = Llamada {
                id: "c1".to_owned(),
                nombre: "ayuda_de_undaload".to_owned(),
                argumentos: serde_json::json!({ "que": que }).to_string(),
            };
            let Some(Hace::Sabe(dice)) = ayuda(&State::default(), &l) else {
                panic!("{que}: no contesta");
            };
            assert!(
                dice.contains("horas_de_bajar: Cuándo se descarga"),
                "{dice}"
            );
        }
    }

    #[test]
    fn las_de_la_persona_se_leen_de_su_carpeta() {
        let c = std::env::temp_dir().join(format!("undaload-habilidades-{}", std::process::id()));
        std::fs::create_dir_all(c.join("cena")).expect("carpeta");
        let buena = "---\nname: cena\ndescription: para cenar\n---\n1. Mira la nevera.";
        std::fs::write(c.join("cena/SKILL.md"), buena).expect("se escribe");
        std::fs::write(c.join("otra.md"), "sin cabecera").expect("se escribe");
        std::fs::write(c.join("nota.txt"), buena).expect("se escribe");
        let suyas = las_de(&c);
        std::fs::remove_dir_all(&c).expect("se borra");
        assert_eq!(suyas.len(), 1);
        assert_eq!(suyas[0].como, "1. Mira la nevera.");
        assert!(las_de(&c).is_empty());
    }
}

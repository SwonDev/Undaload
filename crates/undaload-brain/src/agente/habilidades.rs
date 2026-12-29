//! Habilidades: cómo se hace una tarea concreta, en pocas líneas. Al modelo solo se le dice cuáles hay y cuándo sirven; las instrucciones se
//! le dan cuando las pide, y así no pesan en las demás charlas. Las hay de la app y las que ponga la persona en su carpeta.

use std::fmt::Write as _;

use serde_json::{Value, json};

/// Letras de una que ponga la persona.
const LETRAS: usize = 12_000;

/// Una habilidad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Habilidad {
    pub nombre: String,
    /// Cuándo sirve.
    pub cuando: String,
    pub como: String,
}

const DE_SERIE: [&str; 8] = [
    include_str!("habilidades/encontrar-lo-raro.md"),
    include_str!("habilidades/preparar-un-viaje.md"),
    include_str!("habilidades/hacer-sitio.md"),
    include_str!("habilidades/ordenar-la-biblioteca.md"),
    include_str!("habilidades/ver-en-su-idioma.md"),
    include_str!("habilidades/abrir-lo-que-no-se-abre.md"),
    include_str!("habilidades/pasar-algo-a-otro.md"),
    include_str!("habilidades/usar-otra-app.md"),
];

/// Las de la app.
#[must_use]
pub fn de_serie() -> Vec<Habilidad> {
    DE_SERIE.iter().filter_map(|t| leer(t)).collect()
}

/// La lee como cualquier `SKILL.md`: su nombre y cuándo sirve, entre rayas, y debajo cómo se hace.
#[must_use]
pub fn leer(texto: &str) -> Option<Habilidad> {
    let resto = texto.trim_start_matches('\u{feff}').strip_prefix("---")?;
    let (cabecera, como) = resto.split_once("\n---")?;
    let de = |campo: &str| {
        let suyo = cabecera.lines().find_map(|l| l.strip_prefix(campo));
        let suyo = suyo?.trim().trim_matches(['"', '\'']);
        (!suyo.is_empty()).then(|| suyo.to_owned())
    };
    let nombre = de("name:")?;
    let vale = nombre
        .chars()
        .all(|c| c.is_alphanumeric() || "-_ ".contains(c));
    let como = como.trim();
    (vale && !como.is_empty()).then(|| Habilidad {
        nombre,
        cuando: de("description:").unwrap_or_default(),
        como: como.chars().take(LETRAS).collect(),
    })
}

/// Cuáles hay, una por renglón.
#[must_use]
pub fn lista(suyas: &[Habilidad]) -> String {
    let mut dice = String::new();
    for h in suyas {
        let cuando: String = h.cuando.chars().take(200).collect();
        let _ = writeln!(dice, "- {}: {cuando}", h.nombre);
    }
    dice.trim_end().to_owned()
}

/// Con lo que las pide el modelo.
#[must_use]
pub fn herramienta() -> Value {
    json!({"type": "function", "function": {
        "name": "habilidad",
        "description": format!(
            "How to do a certain task well. Ask for the one that fits before starting, and follow it with their words in mind.\n{}",
            lista(&de_serie())
        ),
        "parameters": {"type": "object", "required": ["cual"], "properties": {
            "cual": {"type": "string", "description": "its name; «mine» lists the ones they have added"}
        }}
    }})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_de_la_app_se_leen_todas_y_dicen_cuando() {
        let suyas = de_serie();
        assert_eq!(suyas.len(), DE_SERIE.len());
        for h in &suyas {
            assert!(!h.cuando.is_empty() && h.como.lines().count() > 2, "{h:?}");
            assert!(h.como.len() < 1_500, "«{}» es larga", h.nombre);
        }
    }

    /// Nombran grupos y herramientas que existen: si a uno se le cambia el nombre, se nota aquí.
    #[test]
    fn lo_que_mandan_usar_existe() {
        let grupos: Vec<&str> = super::super::grupos::TODOS
            .iter()
            .map(|g| g.nombre)
            .collect();
        for h in de_serie() {
            for detras in h.como.split("the group ").skip(1) {
                let cual = detras
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next();
                assert!(
                    cual.is_some_and(|c| grupos.contains(&c)),
                    "«{}»: {cual:?}",
                    h.nombre
                );
            }
        }
    }

    #[test]
    fn una_mal_escrita_no_se_lee() {
        for mala in [
            "sin cabecera",
            "---\nname: x\n---\n",
            "---\ndescription: y\n---\ntexto",
            "---\nname: ../../x\ndescription: y\n---\ntexto",
        ] {
            assert!(leer(mala).is_none(), "{mala}");
        }
        let suya =
            leer("---\nname: mi-receta\ndescription: \"para cenar\"\n---\n\n1. Mira la nevera.\n");
        assert_eq!(suya.map(|h| h.cuando).as_deref(), Some("para cenar"));
    }
}

//! Las herramientas que no van siempre delante, por grupos. Cada uno se anuncia con una línea; al abrirlo, las suyas quedan a mano el
//! resto de la charla. Con todas delante cada respuesta tardaría lo que se tarda en leerlas.

use serde_json::{Value, json};

mod ajustes;
mod biblioteca;
mod carpetas;
mod compartir;
pub mod encargos;
mod extensiones;
mod fuentes;
mod gestion;
mod juegos;
mod mac;
mod navegador;
mod otras_apps;
mod reproductor_y_casa;
mod series;
mod servidores;
mod temas;

/// Un grupo de herramientas.
pub struct Grupo {
    /// Con qué lo abre el modelo.
    pub nombre: &'static str,
    /// Qué se puede hacer con él, en una línea.
    pub linea: &'static str,
    /// Las suyas.
    pub herramientas: fn() -> Vec<Value>,
}

/// Todos. El puesto de cada uno es su bit en [`Grupos`].
pub const TODOS: &[Grupo] = &[
    Grupo {
        nombre: "navegador",
        linea: navegador::LINEA,
        herramientas: navegador::herramientas,
    },
    Grupo {
        nombre: "biblioteca",
        linea: biblioteca::LINEA,
        herramientas: biblioteca::herramientas,
    },
    Grupo {
        nombre: "mac",
        linea: mac::LINEA,
        herramientas: mac::herramientas,
    },
    Grupo {
        nombre: "otras_apps",
        linea: otras_apps::LINEA,
        herramientas: otras_apps::herramientas,
    },
    Grupo {
        nombre: "reproductor_y_casa",
        linea: reproductor_y_casa::LINEA,
        herramientas: reproductor_y_casa::herramientas,
    },
    Grupo {
        nombre: "series",
        linea: series::LINEA,
        herramientas: series::herramientas,
    },
    Grupo {
        nombre: "fuentes",
        linea: fuentes::LINEA,
        herramientas: fuentes::herramientas,
    },
    Grupo {
        nombre: "juegos",
        linea: juegos::LINEA,
        herramientas: juegos::herramientas,
    },
    Grupo {
        nombre: "ajustes",
        linea: ajustes::LINEA,
        herramientas: ajustes::herramientas,
    },
    Grupo {
        nombre: "gestion",
        linea: gestion::LINEA,
        herramientas: gestion::herramientas,
    },
    Grupo {
        nombre: "servidores",
        linea: servidores::LINEA,
        herramientas: servidores::herramientas,
    },
    Grupo {
        nombre: "encargos",
        linea: encargos::LINEA,
        herramientas: encargos::herramientas,
    },
    Grupo {
        nombre: "compartir",
        linea: compartir::LINEA,
        herramientas: compartir::herramientas,
    },
    Grupo {
        nombre: "temas",
        linea: temas::LINEA,
        herramientas: temas::herramientas,
    },
    Grupo {
        nombre: "extensiones",
        linea: extensiones::LINEA,
        herramientas: extensiones::herramientas,
    },
    Grupo {
        nombre: "carpetas",
        linea: carpetas::LINEA,
        herramientas: carpetas::herramientas,
    },
];

/// ¿Es una de las suyas?
#[must_use]
pub fn es_de_alguno(nombre: &str) -> bool {
    TODOS
        .iter()
        .flat_map(|g| (g.herramientas)())
        .any(|h| h["function"]["name"] == nombre)
}

/// Los que hay abiertos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grupos {
    abiertos: u32,
    /// Puede apuntar lo que le cuentan, para otros días.
    recuerda: bool,
    /// Las suyas se las lee en la charla y no se declaran: así lo que ya ha leído el servidor no cambia. Declaradas, cada grupo le hacía leer
    /// todo otra vez, unos siete segundos en un MacBook.
    en_texto: bool,
}

impl Grupos {
    /// Todos a la vez, para medir si compensa.
    #[must_use]
    pub fn todos() -> Self {
        Self {
            abiertos: (1 << TODOS.len()) - 1,
            recuerda: false,
            en_texto: false,
        }
    }

    /// Con las de la memoria, o sin ellas: en privado no se apunta nada.
    #[must_use]
    pub fn y_recuerda(self, si: bool) -> Self {
        Self {
            recuerda: si,
            ..self
        }
    }

    /// ¿Puede recordar?
    #[must_use]
    pub fn recuerda(self) -> bool {
        self.recuerda
    }

    /// Desde el primero que se abre, se leen en la charla. Con uno ya abierto sigue como empezó.
    pub fn leidos_en_la_charla(&mut self, si: bool) {
        if self.abiertos == 0 {
            self.en_texto = si;
        }
    }

    /// Las de ese grupo, para leerlas en la charla. Nada, si se declaran como las demás.
    #[must_use]
    pub fn en_texto(self, nombre: &str) -> Option<String> {
        let suyo = TODOS.iter().find(|g| g.nombre == nombre.trim())?;
        let suyas = (suyo.herramientas)();
        let suyas = suyas.iter().map(|h| h["function"].to_string());
        self.en_texto.then(|| suyas.collect::<Vec<_>>().join("\n"))
    }

    /// Abre ese. Dice si existe.
    pub fn abrir(&mut self, nombre: &str) -> bool {
        let suyo = TODOS.iter().position(|g| g.nombre == nombre.trim());
        if let Some(n) = suyo {
            self.abiertos |= 1 << n;
        }
        suyo.is_some()
    }

    fn tiene(self, n: usize) -> bool {
        self.abiertos & (1 << n) != 0
    }

    /// Las de los abiertos y, si queda alguno cerrado, con qué abrirlo.
    #[must_use]
    pub fn herramientas(self) -> Vec<Value> {
        let (abiertos, cerrados): (Vec<_>, Vec<_>) = TODOS
            .iter()
            .enumerate()
            .partition(|(n, _)| !self.en_texto && self.tiene(*n));
        let mut suyas: Vec<Value> = abiertos
            .into_iter()
            .flat_map(|(_, g)| (g.herramientas)())
            .collect();
        if !cerrados.is_empty() {
            let nombres: Vec<&str> = cerrados.iter().map(|(_, g)| g.nombre).collect();
            let lineas: Vec<String> = cerrados
                .iter()
                .map(|(_, g)| format!("{}: {}", g.nombre, g.linea))
                .collect();
            let dice = format!(
                "Get more tools, for the rest of the conversation. {}",
                lineas.join(". ")
            );
            suyas.push(json!({"type": "function", "function": {
                "name": "abrir_grupo", "description": dice,
                "parameters": {"type": "object", "required": ["grupo"],
                    "properties": {"grupo": {"type": "string", "enum": nombres}}}}}));
        }
        suyas
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Lo que se declara no cambia al abrir uno: si cambiara, el servidor lo leería todo otra vez.
    #[test]
    fn leidas_en_la_charla_no_cambian_lo_declarado() {
        let mut g = Grupos::default();
        g.leidos_en_la_charla(true);
        let antes = g.herramientas();
        assert!(g.abrir("biblioteca"));
        assert_eq!(g.herramientas(), antes);
        let suyas = g.en_texto("biblioteca").expect("las lee");
        assert!(suyas.contains("quitar_repetidas") && suyas.lines().count() > 3);
        // Con uno abierto ya no se cambia de manera: lo que leyó se quedaría sin declarar.
        g.leidos_en_la_charla(false);
        assert!(g.en_texto("mac").is_some());

        let mut declara = Grupos::default();
        assert!(declara.abrir("biblioteca") && declara.en_texto("biblioteca").is_none());
        assert_ne!(declara.herramientas(), antes);
    }

    fn nombres(g: Grupos) -> Vec<String> {
        let suyas = g.herramientas();
        let nombre = |h: &Value| h["function"]["name"].as_str().map(str::to_owned);
        suyas.iter().filter_map(nombre).collect()
    }

    #[test]
    fn se_abre_uno_y_quedan_las_suyas() {
        let mut g = Grupos::default();
        assert_eq!(nombres(g), ["abrir_grupo"]);
        assert!(!g.abrir("nada"));
        assert!(g.abrir("mac"));
        assert!(nombres(g).contains(&"espacio".to_owned()));
        assert!(!nombres(Grupos::todos()).contains(&"abrir_grupo".to_owned()));
    }

    /// Las que se nombran en cada grupo existen: si a una se le cambia el nombre, se nota aquí.
    #[test]
    fn estan_todas_las_que_se_nombran() {
        let cuantas = TODOS.iter().map(|g| (g.nombre, (g.herramientas)().len()));
        assert_eq!(
            cuantas.collect::<Vec<_>>(),
            [
                ("navegador", 4),
                ("biblioteca", 11),
                ("mac", 7),
                ("otras_apps", 3),
                ("reproductor_y_casa", 1),
                ("series", 5),
                ("fuentes", 1),
                ("juegos", 3),
                ("ajustes", 7),
                ("gestion", 13),
                ("servidores", 2),
                ("encargos", 1),
                ("compartir", 5),
                ("temas", 4),
                ("extensiones", 3),
                ("carpetas", 1)
            ]
        );
    }

    #[test]
    fn ninguna_se_llama_como_otra() {
        let mut todas = nombres(Grupos::todos());
        let suyas = super::super::directo::herramientas(Grupos::default());
        let suyas = suyas.as_array().cloned().unwrap_or_default();
        let suyas = suyas.iter().filter_map(|h| h["function"]["name"].as_str());
        todas.extend(suyas.map(str::to_owned));
        let distintas: HashSet<&String> = todas.iter().collect();
        assert_eq!(distintas.len(), todas.len(), "{todas:?}");
    }
}

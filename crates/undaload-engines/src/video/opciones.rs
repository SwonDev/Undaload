//! Lo que se puede pedir de un vídeo además de su calidad.

use super::*;

/// Qué subtítulos se guardan dentro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Subtitulos {
    /// Los del idioma de la persona, sin que tenga que pedirlos.
    #[default]
    Suyos,
    /// Ninguno.
    Ninguno,
    /// Estos, por su código.
    Estos(Vec<String>),
}

/// Lo que se ha elegido para un vídeo. De fábrica no hay que tocar nada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opciones {
    /// Subtítulos que lleva dentro.
    pub subtitulos: Subtitulos,
    /// Idioma en el que se oye; sin él, el original.
    pub sonido: Option<String>,
    /// El que menos ocupa, aunque lo abran menos aparatos.
    pub ligero: bool,
    /// Solo este tramo.
    pub trozo: Option<Trozo>,
    /// Cada capítulo en su archivo, en una carpeta con el nombre del vídeo.
    pub partir: bool,
    /// Grabar una emisión.
    pub directo: Option<Directo>,
}

impl Opciones {
    /// Lo que hace que dos descargas del mismo vídeo sean archivos distintos. Vacío si no se ha elegido nada:
    /// el identificador es entonces el de siempre.
    pub(super) fn huella(&self) -> String {
        let mut partes = Vec::new();
        if let Some(sonido) = &self.sonido {
            partes.push(format!("sonido={sonido}"));
        }
        if self.ligero {
            partes.push("ligero".to_owned());
        }
        if let Some(trozo) = &self.trozo {
            partes.push(trozo.argumentos().concat());
        }
        if self.partir {
            partes.push("partido".to_owned());
        }
        if let Some(directo) = &self.directo {
            partes.push(format!("grabado={}", directo.cuando));
        }
        partes.join("\n")
    }

    /// Para guardarlas.
    #[must_use]
    pub fn a_json(&self) -> Value {
        json!({
            "subtitulos": match &self.subtitulos {
                Subtitulos::Suyos => Value::Null,
                Subtitulos::Ninguno => json!([]),
                Subtitulos::Estos(cuales) => json!(cuales),
            },
            "sonido": self.sonido,
            "ligero": self.ligero,
            "trozo": self.trozo.map(|t| json!([t.desde, t.hasta])),
            "partir": self.partir,
            "directo": self.directo.map(|d| json!({
                "desde_el_principio": d.desde_el_principio,
                "cuando": d.cuando,
            })),
        })
    }

    /// Lo que falte o no se entienda queda como de fábrica.
    #[must_use]
    pub fn desde_json(v: &Value) -> Self {
        let codigo = |v: &Value| texto(v).filter(|c| codigo_valido(c));
        Self {
            subtitulos: match v["subtitulos"].as_array() {
                None => Subtitulos::Suyos,
                Some(cuales) => {
                    let cuales: Vec<String> = cuales.iter().filter_map(codigo).collect();
                    if cuales.is_empty() {
                        Subtitulos::Ninguno
                    } else {
                        Subtitulos::Estos(cuales)
                    }
                }
            },
            sonido: codigo(&v["sonido"]),
            ligero: v["ligero"].as_bool().unwrap_or(false),
            trozo: Trozo::desde_json(&v["trozo"]),
            partir: v["partir"].as_bool().unwrap_or(false),
            directo: v["directo"].is_object().then(|| Directo {
                desde_el_principio: v["directo"]["desde_el_principio"]
                    .as_bool()
                    .unwrap_or(false),
                cuando: v["directo"]["cuando"].as_i64().unwrap_or(0),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_recuerdan_y_sin_elegir_nada_el_identificador_es_el_de_siempre() {
        let url = "https://v.example/1";
        let normal = Opciones::default();
        assert_eq!(Opciones::desde_json(&Value::Null), normal);
        assert_eq!(
            id_con(url, Calidad::P1080, &normal),
            id_para(url, Calidad::P1080)
        );
        for elegidas in [
            normal,
            Opciones {
                subtitulos: Subtitulos::Ninguno,
                ..Opciones::default()
            },
            Opciones {
                subtitulos: Subtitulos::Estos(vec!["en".into(), "es-419".into()]),
                sonido: Some("fr".into()),
                ligero: true,
                trozo: Some(Trozo {
                    desde: 5,
                    hasta: None,
                }),
                partir: true,
                directo: Some(Directo {
                    desde_el_principio: true,
                    cuando: 7,
                }),
            },
        ] {
            assert_eq!(Opciones::desde_json(&elegidas.a_json()), elegidas);
        }
        let doblado = Opciones {
            sonido: Some("fr".into()),
            ..Opciones::default()
        };
        assert_ne!(
            id_con(url, Calidad::P1080, &doblado),
            id_para(url, Calidad::P1080)
        );
        // Los subtítulos no hacen otro vídeo.
        let sin = Opciones {
            subtitulos: Subtitulos::Ninguno,
            ..Opciones::default()
        };
        assert_eq!(
            id_con(url, Calidad::P1080, &sin),
            id_para(url, Calidad::P1080)
        );
    }
}

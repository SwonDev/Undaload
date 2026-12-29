//! Lo que un vídeo lleva dentro además de la imagen y el sonido: subtítulos, capítulos, carátula y datos.
//! Nada de esto puede costar el vídeo: lo que falla se deja fuera, se vuelve a lanzar y se dice.

use super::*;

/// De dónde salen unos subtítulos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origen {
    /// Los ha puesto quien publica el vídeo.
    Autor,
    /// Los ha sacado un programa de lo que se oye.
    Automaticos,
    /// Son los automáticos, traducidos también por un programa.
    Traducidos,
}

/// Unos subtítulos del vídeo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtitulo {
    /// Código de su idioma, como lo da la página.
    pub codigo: String,
    /// De dónde salen.
    pub origen: Origen,
}

/// Lo que se decide al leer la página, justo antes de bajar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    /// Formatos elegidos, como los pide `yt-dlp`.
    pub(super) formatos: Option<String>,
    /// En qué se guarda.
    pub(super) envase: Envase,
    pub(super) subtitulos: Vec<Subtitulo>,
    /// Los que la página no ha querido dar.
    pub(super) faltan: Vec<Subtitulo>,
    /// Con carátula, capítulos y datos.
    pub(super) adornos: bool,
    /// Se quitan los tramos patrocinados.
    pub(super) sin_patrocinios: bool,
    /// Había que quitarlos y no se pudo saber cuáles son.
    pub(super) patrocinios_fallidos: bool,
    /// Lo que se espera que ocupe, si se sabe.
    pub(super) peso: Option<u64>,
    /// Dónde empieza y acaba cada capítulo, si se va a partir.
    pub(super) capitulos: Vec<Trozo>,
}

/// Lo que ha quedado dentro de un vídeo, para contarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dentro {
    /// Subtítulos que lleva.
    pub subtitulos: Vec<Subtitulo>,
    /// Los que se pidieron y la página no dio.
    pub faltan: Vec<Subtitulo>,
    /// No se pudieron poner la carátula, los capítulos y los datos.
    pub sin_adornos: bool,
    /// No se pudieron quitar los patrocinios.
    pub con_patrocinios: bool,
}

/// Qué parte de lo de dentro ha hecho fallar a `yt-dlp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Culpa {
    /// Los subtítulos de este código.
    Subtitulo(String),
    /// Quién dice qué tramos están patrocinados.
    Patrocinios,
    /// Algo del último paso.
    Remate,
}

impl Culpa {
    pub(super) fn de(linea: &str) -> Option<Self> {
        if let Some((_, resto)) = linea.split_once("Unable to download video subtitles for ") {
            let codigo = resto.split(['\'', '"']).nth(1)?;
            return Some(Self::Subtitulo(codigo.to_owned()));
        }
        if !linea.contains("Postprocessing:") {
            return None;
        }
        Some(if linea.contains("SponsorBlock") {
            Self::Patrocinios
        } else {
            Self::Remate
        })
    }
}

impl Plan {
    pub(super) fn nuevo(
        ficha: &Ficha,
        calidad: Calidad,
        opciones: &Opciones,
        sin_patrocinios: bool,
    ) -> Self {
        let version = ficha.formatos.version(calidad, opciones);
        let grabar = opciones.directo.is_some();
        Self {
            peso: version.as_ref().and_then(|v| v.peso).map(|p| p.bytes),
            envase: version.as_ref().map(|v| v.envase).unwrap_or_default(),
            formatos: version.map(|v| v.formatos).filter(|f| !f.is_empty()),
            // Lo que se está emitiendo no tiene marcado nada todavía, y un trozo es lo que se ha pedido.
            sin_patrocinios: sin_patrocinios && !grabar && opciones.trozo.is_none(),
            patrocinios_fallidos: false,
            subtitulos: if calidad.es_audio() || grabar {
                Vec::new()
            } else {
                ficha.elegir_subtitulos(&opciones.subtitulos)
            },
            faltan: Vec::new(),
            adornos: true,
            capitulos: if opciones.partir {
                ficha.capitulos.clone()
            } else {
                Vec::new()
            },
        }
    }

    /// Deja fuera lo que ha fallado. Falso si no hay nada que quitar: el fallo es del vídeo.
    pub(super) fn quitar(&mut self, culpa: &Culpa) -> bool {
        match culpa {
            Culpa::Subtitulo(codigo) => {
                let Some(i) = self.subtitulos.iter().position(|s| s.codigo == *codigo) else {
                    return false;
                };
                self.faltan.push(self.subtitulos.remove(i));
                true
            }
            Culpa::Patrocinios => {
                self.patrocinios_fallidos |= self.sin_patrocinios;
                std::mem::take(&mut self.sin_patrocinios)
            }
            // Se ha bajado otro que no es el elegido, y no cabe ahí o no lleva esa etiqueta.
            Culpa::Remate if self.envase != Envase::ElQueQuepa => {
                self.envase = Envase::ElQueQuepa;
                true
            }
            Culpa::Remate if self.adornos => {
                self.adornos = false;
                true
            }
            Culpa::Remate => {
                let quedaban = !self.subtitulos.is_empty();
                self.faltan.append(&mut self.subtitulos);
                quedaban
            }
        }
    }

    /// Los de un `trozo` no los mete `yt-dlp`, que los dejaría a destiempo.
    pub(super) fn argumentos(&self, calidad: Calidad, trozo: bool) -> Vec<String> {
        let mut args: Vec<String> = Vec::new();
        let mut poner = |mas: &[&str]| args.extend(mas.iter().map(|a| (*a).to_owned()));
        if self.adornos {
            // Con los datos van los capítulos.
            poner(&["--embed-metadata", "--embed-thumbnail"]);
            poner(&["--convert-thumbnails", "jpg"]);
        }
        if !self.subtitulos.is_empty() && !calidad.es_audio() {
            let codigos: Vec<&str> = self.subtitulos.iter().map(|s| s.codigo.as_str()).collect();
            poner(&["--write-subs", "--write-auto-subs"]);
            if !trozo {
                poner(&["--embed-subs"]);
            }
            // Los automáticos de YouTube repiten cada línea en VTT y en SRT no.
            poner(&["--sub-format", "srt/vtt/ttml/best"]);
            poner(&["--sub-langs", &codigos.join(",")]);
        }
        if self.sin_patrocinios {
            // Lo que se paga y lo que se pide a quien mira. Lo demás es del vídeo.
            args.extend(
                ["--sponsorblock-remove", "sponsor,selfpromo,interaction"].map(str::to_owned),
            );
        }
        args
    }

    pub(super) fn a_json(&self) -> Value {
        let lista = |l: &[Subtitulo]| l.iter().map(Subtitulo::a_json).collect::<Vec<_>>();
        json!({
            "formatos": self.formatos,
            "envase": match self.envase {
                Envase::ElQueQuepa => None,
                Envase::Mp4 => Some("mp4"),
                Envase::Mp4Hevc => Some("mp4-hevc"),
            },
            "subtitulos": lista(&self.subtitulos),
            "faltan": lista(&self.faltan),
            "adornos": self.adornos,
            "sin_patrocinios": self.sin_patrocinios,
            "patrocinios_fallidos": self.patrocinios_fallidos,
            "peso": self.peso,
            "capitulos": self.capitulos.iter().map(|t| json!([t.desde, t.hasta])).collect::<Vec<_>>(),
        })
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        let lista = |v: &Value| {
            let todos = v.as_array().into_iter().flatten();
            todos.filter_map(Subtitulo::desde_json).collect()
        };
        v.is_object().then(|| Self {
            formatos: texto(&v["formatos"]),
            envase: match v["envase"].as_str() {
                Some("mp4") => Envase::Mp4,
                Some("mp4-hevc") => Envase::Mp4Hevc,
                _ => Envase::ElQueQuepa,
            },
            subtitulos: lista(&v["subtitulos"]),
            faltan: lista(&v["faltan"]),
            adornos: v["adornos"].as_bool().unwrap_or(true),
            sin_patrocinios: v["sin_patrocinios"].as_bool().unwrap_or(false),
            patrocinios_fallidos: v["patrocinios_fallidos"].as_bool().unwrap_or(false),
            peso: v["peso"].as_u64(),
            capitulos: v["capitulos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Trozo::desde_json)
                .collect(),
        })
    }

    pub(super) fn dentro(&self) -> Dentro {
        Dentro {
            subtitulos: self.subtitulos.clone(),
            faltan: self.faltan.clone(),
            sin_adornos: !self.adornos,
            con_patrocinios: self.patrocinios_fallidos,
        }
    }
}

impl Subtitulo {
    fn a_json(&self) -> Value {
        json!({"codigo": self.codigo, "origen": match self.origen {
            Origen::Autor => "autor",
            Origen::Automaticos => "automaticos",
            Origen::Traducidos => "traducidos",
        }})
    }

    fn desde_json(v: &Value) -> Option<Self> {
        Some(Self {
            codigo: texto(&v["codigo"]).filter(|c| codigo_valido(c))?,
            origen: match v["origen"].as_str()? {
                "autor" => Origen::Autor,
                "automaticos" => Origen::Automaticos,
                _ => Origen::Traducidos,
            },
        })
    }
}

/// La primera parte de un código: «es-419» es español.
pub(super) fn raiz(codigo: &str) -> &str {
    codigo.split(['-', '_']).next().unwrap_or(codigo)
}

fn mismo_idioma(uno: &str, otro: &str) -> bool {
    raiz(uno).eq_ignore_ascii_case(raiz(otro))
}

/// Los subtítulos que ofrece una página: los de su autor, los automáticos y los traducidos, por ese orden.
pub(super) fn leer_subtitulos(datos: &Value) -> Vec<Subtitulo> {
    let de_texto = |pistas: &Value| {
        pistas.as_array().is_some_and(|p| {
            p.iter().any(|p| {
                p["ext"].as_str().is_some_and(|e| {
                    ["srt", "vtt", "ttml", "ass", "ssa", "srv1", "srv3"].contains(&e)
                })
            })
        })
    };
    let traducidos = |pistas: &Value| {
        pistas.as_array().is_some_and(|p| {
            p.iter()
                .any(|p| p["url"].as_str().is_some_and(|u| u.contains("tlang=")))
        })
    };
    let mut todos: Vec<Subtitulo> = Vec::new();
    for (campo, automaticos) in [("subtitles", false), ("automatic_captions", true)] {
        for (codigo, pistas) in datos[campo].as_object().into_iter().flatten() {
            if !codigo_valido(codigo) || !de_texto(pistas) {
                continue;
            }
            // `yt-dlp` baja los del autor si hay de los dos con el mismo código.
            if todos.iter().any(|s| s.codigo == *codigo) {
                continue;
            }
            todos.push(Subtitulo {
                codigo: codigo.clone(),
                origen: match (automaticos, traducidos(pistas)) {
                    (false, _) => Origen::Autor,
                    (true, false) => Origen::Automaticos,
                    (true, true) => Origen::Traducidos,
                },
            });
        }
    }
    // YouTube repite los automáticos con otro código.
    let repetido = |s: &Subtitulo| {
        s.codigo
            .strip_suffix("-orig")
            .is_some_and(|c| todos.iter().any(|o| o.codigo == c))
    };
    let mut todos: Vec<Subtitulo> = todos.iter().filter(|s| !repetido(s)).cloned().collect();
    todos.sort_by_key(|s| match s.origen {
        Origen::Autor => 0,
        Origen::Automaticos => 1,
        Origen::Traducidos => 2,
    });
    todos
}

impl Ficha {
    /// Los mejores que haya en ese idioma.
    fn subtitulo_en(&self, idioma: &str, solo_autor: bool) -> Option<&Subtitulo> {
        let suyos = || {
            self.subtitulos.iter().filter(|s| {
                mismo_idioma(&s.codigo, idioma) && (!solo_autor || s.origen == Origen::Autor)
            })
        };
        // Están por orden de bondad; entre iguales, los de su región.
        let origen = suyos().next()?.origen;
        let iguales = || suyos().filter(|s| s.origen == origen);
        iguales()
            .find(|s| s.codigo.eq_ignore_ascii_case(idioma))
            .or_else(|| iguales().next())
    }

    /// Los que se meten dentro. Sin pedir nada, los del primer idioma de la persona y, si esos no son del
    /// autor, también los que él haya puesto en otro idioma suyo o en el del vídeo.
    #[must_use]
    pub fn elegir_subtitulos(&self, cuales: &Subtitulos) -> Vec<Subtitulo> {
        match cuales {
            Subtitulos::Ninguno => Vec::new(),
            Subtitulos::Estos(codigos) => self
                .subtitulos
                .iter()
                .filter(|s| codigos.contains(&s.codigo))
                .cloned()
                .collect(),
            Subtitulos::Suyos => {
                let mut idiomas = self.idiomas.iter();
                let primero = idiomas.next().and_then(|i| self.subtitulo_en(i, false));
                let mut elegidos: Vec<&Subtitulo> = primero.into_iter().collect();
                if primero.is_none_or(|s| s.origen != Origen::Autor) {
                    elegidos.extend(
                        idiomas
                            .chain(&self.idioma)
                            .find_map(|i| self.subtitulo_en(i, true)),
                    );
                }
                elegidos.into_iter().cloned().collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ficha(datos: &Value, idiomas: &[&str]) -> Ficha {
        Ficha {
            subtitulos: leer_subtitulos(datos),
            idioma: texto(&datos["language"]),
            idiomas: idiomas.iter().map(|i| (*i).to_owned()).collect(),
            ..Ficha::default()
        }
    }

    fn elegidos(ficha: &Ficha) -> Vec<(String, Origen)> {
        ficha
            .elegir_subtitulos(&Subtitulos::Suyos)
            .into_iter()
            .map(|s| (s.codigo, s.origen))
            .collect()
    }

    fn youtube() -> Value {
        json!({
            "language": "en",
            "subtitles": {
                "en": [{"ext": "vtt", "url": "https://y.example/en"}],
                "live_chat": [{"ext": "json", "url": "https://y.example/chat"}],
                "../x": [{"ext": "vtt"}],
            },
            "automatic_captions": {
                "en-orig": [{"ext": "srt", "url": "https://y.example/?lang=en"}],
                "en": [{"ext": "srt", "url": "https://y.example/?lang=en"}],
                "es": [{"ext": "srt", "url": "https://y.example/?lang=en&tlang=es"}],
            },
        })
    }

    #[test]
    fn se_eligen_solos_los_de_la_persona_y_se_sabe_de_quien_son() {
        let f = ficha(&youtube(), &["es-ES"]);
        assert_eq!(
            elegidos(&f),
            [
                ("es".to_owned(), Origen::Traducidos),
                ("en".to_owned(), Origen::Autor)
            ]
        );
        // Con los del autor en su idioma basta.
        assert_eq!(
            elegidos(&ficha(&youtube(), &["en-GB", "es"])),
            [("en".to_owned(), Origen::Autor)]
        );
        assert!(f.elegir_subtitulos(&Subtitulos::Ninguno).is_empty());
        let codigos: Vec<_> = f.subtitulos.iter().map(|s| s.codigo.as_str()).collect();
        assert_eq!(codigos, ["en", "es"], "ni el chat ni un código raro");
    }

    #[test]
    fn se_prefiere_la_variante_de_su_region() {
        let datos = json!({"subtitles": {
            "es-419": [{"ext": "vtt"}], "es-ES": [{"ext": "vtt"}], "fr": [{"ext": "vtt"}],
        }});
        assert_eq!(
            elegidos(&ficha(&datos, &["es-ES"])),
            [("es-ES".to_owned(), Origen::Autor)]
        );
        assert_eq!(
            elegidos(&ficha(&datos, &["es"])),
            [("es-419".to_owned(), Origen::Autor)]
        );
    }

    /// Lo que contesta YouTube al pedir una traducción cuando no quiere darla.
    #[test]
    fn lo_que_falla_se_quita_de_uno_en_uno_y_se_recuerda() {
        let f = ficha(&youtube(), &["es"]);
        let mut plan = Plan::nuevo(&f, Calidad::P1080, &Opciones::default(), true);
        let sin_saber = Culpa::de(
            "ERROR: Postprocessing: Unable to communicate with SponsorBlock API: timed out",
        );
        assert!(plan.quitar(&sin_saber.expect("de los patrocinios")) && plan.adornos);
        let culpa = Culpa::de(
            "ERROR: Unable to download video subtitles for 'es': HTTP Error 429: Too Many Requests",
        )
        .expect("es de los subtítulos");
        assert!(plan.quitar(&culpa) && !plan.quitar(&culpa));
        assert_eq!(plan.subtitulos[0].codigo, "en");
        let remate = Culpa::de("ERROR: Postprocessing: Conversion failed!").expect("del remate");
        assert!(plan.quitar(&remate) && plan.quitar(&remate) && !plan.quitar(&remate));
        let vuelta = Plan::desde_json(&plan.a_json()).expect("se lee");
        assert_eq!(vuelta, plan);
        let dentro = vuelta.dentro();
        assert!(dentro.sin_adornos && dentro.con_patrocinios && dentro.subtitulos.is_empty());
        assert_eq!(dentro.faltan.len(), 2);
        assert_eq!(Culpa::de("ERROR: [v] 1: Private video"), None);
        assert!(plan.argumentos(Calidad::P1080, false).is_empty());
    }
}

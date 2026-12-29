//! Cómo se cuenta lo que el asistente propone, y cómo se le recuerda después al modelo.
//!
//! Las frases las escribe la app: el modelo decía «Comprobando que los datos están bien» de algo que
//! solo estaba proponiendo. Lo que espera un sí se pregunta, y así no puede darse por hecho.

use crate::acciones::{Accion, Aparato, EnDescarga, Faena, Panel, ParaQue, Paso, Peticion};
use crate::assistant::{Category, Decision, SearchPlan};

/// Límite de velocidad, como se dice.
fn velocidad(bajada: Option<u32>, subida: Option<u32>) -> Option<String> {
    let de =
        |que: &str, n: Option<u32>| n.map(|n| format!("{} de {que}", crate::limites::velocidad(n)));
    let partes: Vec<String> = [de("bajada", bajada), de("subida", subida)]
        .into_iter()
        .flatten()
        .collect();
    (!partes.is_empty()).then(|| partes.join(" y "))
}

impl Accion {
    /// Lo que se le dice a la persona, con las descargas como `#n`.
    pub fn frase(&self) -> String {
        match self {
            Self::AbrirPuertos => {
                "¿Compruebo los puertos y los abro en el router? Así te llegan más conexiones."
                    .to_owned()
            }
            // Estas tres solo enseñan algo, y se enseña a la vez que se dice.
            Self::ExplicarPuertos => {
                "Aquí tienes cómo están los puertos y cómo abrirlos.".to_owned()
            }
            Self::AbrirEnlace => {
                "Aquí tienes lo que trae ese enlace. No se descarga nada hasta que elijas."
                    .to_owned()
            }
            Self::TraerTorrents => {
                "Aquí puedes elegir qué torrents te traes de otros programas.".to_owned()
            }
            Self::Compartir => {
                "Elige qué quieres compartir. Hasta entonces no se comparte nada.".to_owned()
            }
            Self::Pausar(Some(n)) => format!("¿Pauso #{}?", n + 1),
            Self::Pausar(None) => "¿Pauso todas las descargas?".to_owned(),
            Self::Seguir(Some(n)) => format!("¿Sigo con #{}?", n + 1),
            Self::Seguir(None) => "¿Sigo con todas las descargas?".to_owned(),
            Self::Limitar { bajada, subida } => match velocidad(*bajada, *subida) {
                Some(tope) => format!("¿Pongo un límite de {tope} para todo?"),
                None => "¿Quito los límites de velocidad?".to_owned(),
            },
            Self::SeguirSerie(serie) => {
                format!("¿Te aviso cuando salgan episodios nuevos de «{serie}»?")
            }
            Self::Descarga(n, que) => {
                let n = n + 1;
                match que {
                    EnDescarga::DejarDeCompartir => {
                        format!("¿Dejo de compartir #{n}? No se borra nada.")
                    }
                    EnDescarga::Limitar { bajada, subida } => match velocidad(*bajada, *subida) {
                        Some(tope) => format!("¿Pongo un límite de {tope} a #{n}?"),
                        None => format!("¿Quito los límites de velocidad de #{n}?"),
                    },
                    EnDescarga::Comprobar => {
                        format!("¿Compruebo si los datos de #{n} están bien?")
                    }
                    EnDescarga::Mover => format!("¿Muevo #{n}? Tú eliges a qué carpeta o disco."),
                    EnDescarga::Ver => format!("Aquí tienes #{n}."),
                    EnDescarga::EnviarATele => format!("¿Pongo #{n} en la tele?"),
                    EnDescarga::OtroEnlace => {
                        format!(
                            "¿Sigo con #{n} desde el enlace nuevo? Antes miro si es el mismo archivo."
                        )
                    }
                }
            }
        }
    }
}

impl Faena {
    /// Preguntada sobre la descarga `n`.
    fn frase(&self, n: usize) -> String {
        match self {
            Self::Ver => format!("¿Abro #{n} para verlo?"),
            Self::EnviarATele => format!("¿Pongo #{n} en la tele?"),
            Self::Instalar => format!("¿Instalo #{n} en Aplicaciones?"),
            Self::Abrir => format!("¿Abro #{n}?"),
            Self::Descomprimir => format!("¿Descomprimo #{n}?"),
            Self::Montar => format!("¿Abro la imagen de disco #{n} para ver lo que trae?"),
            Self::Ordenar => format!("¿Ordeno los archivos de #{n}?"),
            Self::Convertir(Some(Aparato::Tele)) => {
                format!("¿Hago una copia de #{n} para la tele?")
            }
            Self::Convertir(Some(Aparato::Movil)) => {
                format!("¿Hago una copia de #{n} para el móvil?")
            }
            Self::Convertir(Some(Aparato::Mac)) => {
                format!("¿Hago una copia de #{n} para el Mac?")
            }
            Self::Convertir(None) => format!("¿Convierto #{n}?"),
            Self::Renombrar(nombre) => format!("¿Cambio el nombre de #{n} a «{nombre}»?"),
            Self::Papelera => format!("¿Mando #{n} a la Papelera?"),
        }
    }

    /// Con las palabras de una acción suelta.
    fn como_json(&self) -> (&'static str, String) {
        match self {
            Self::Ver => ("play", String::new()),
            Self::EnviarATele => ("cast", String::new()),
            Self::Instalar => ("install", String::new()),
            Self::Abrir => ("open", String::new()),
            Self::Descomprimir => ("extract", String::new()),
            Self::Montar => ("mount", String::new()),
            Self::Ordenar => ("organize", String::new()),
            Self::Papelera => ("trash", String::new()),
            Self::Convertir(aparato) => (
                "convert",
                format!(r#", "device": {}"#, aparato_en(*aparato)),
            ),
            Self::Renombrar(nombre) => ("rename", format!(r#", "name": {}"#, texto(nombre))),
        }
    }

    /// Con las palabras de lo que se hace después de bajar algo.
    fn luego(&self) -> &'static str {
        match self {
            Self::Convertir(Some(Aparato::Movil)) => "convert_phone",
            Self::Convertir(Some(Aparato::Mac)) => "convert_mac",
            Self::Convertir(_) => "convert_tv",
            otra => otra.como_json().0,
        }
    }
}

impl Peticion {
    /// Lo que se le dice a la persona, con las descargas como `#n`.
    pub fn frase(&self) -> String {
        match self {
            Self::Plan(pasos) => match &pasos[..] {
                [Paso { descarga, que }] => que.frase(descarga + 1),
                _ if pasos.iter().all(|p| p.que.vale_un_si()) => {
                    format!("Son {} pasos. Con un sí los hago seguidos.", pasos.len())
                }
                _ => format!(
                    "Son {} pasos. Pulsa el botón y los hago seguidos.",
                    pasos.len()
                ),
            },
            Self::LiberarSitio => {
                "Marca lo que quieras mandar a la Papelera. Hasta entonces no se borra nada."
                    .to_owned()
            }
            Self::Ajustes(_) => "Lo que haya que cambiar en Ajustes lo decides tú.".to_owned(),
            Self::Recordar(_) => "Lo recuerdo para la próxima vez.".to_owned(),
            Self::VerCostumbres => "Esto es lo que recuerdo de ti.".to_owned(),
            Self::Modelos {
                para, que_quepan, ..
            } => format!(
                "Te enseño modelos {}{}. No se descarga nada hasta que elijas.",
                para.frase(),
                if *que_quepan {
                    ", solo los que caben en este Mac"
                } else {
                    ""
                }
            ),
            Self::ExplicarAnalisis(n) => format!("Esto dice el análisis de #{}.", n + 1),
            Self::Resultado(..) => "¿Descargo este?".to_owned(),
            Self::Biblioteca(que) => que.frase(),
        }
    }
}

fn texto(dicho: &str) -> String {
    serde_json::Value::from(dicho).to_string()
}

fn o_nada<T: ToString>(valor: Option<T>) -> String {
    valor.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn aparato_en(aparato: Option<Aparato>) -> &'static str {
    match aparato {
        Some(Aparato::Tele) => r#""tv""#,
        Some(Aparato::Movil) => r#""phone""#,
        Some(Aparato::Mac) => r#""mac""#,
        None => "null",
    }
}

fn lista(luego: &[Faena]) -> String {
    let palabras: Vec<String> = luego.iter().map(|q| texto(q.luego())).collect();
    format!("[{}]", palabras.join(", "))
}

impl Category {
    /// La palabra con la que la escribe el modelo.
    pub(crate) fn como_json(self) -> &'static str {
        match self {
            Self::Games => "games",
            Self::Movies => "movies",
            Self::Tv => "tv",
            Self::Music => "music",
            Self::Anime => "anime",
            Self::Adult => "adult",
            Self::AiModels => "ai-models",
            Self::Books => "books",
            Self::Software => "software",
            Self::Other => "other",
        }
    }
}

fn busqueda(p: &SearchPlan) -> String {
    let calidad = p.quality.as_ref().map(|q| {
        let partes: Vec<String> = q
            .resolution
            .map(|n| format!("{n}p"))
            .into_iter()
            .chain(q.source.clone())
            .chain(q.codec.clone())
            .collect();
        texto(&partes.join(" "))
    });
    format!(
        r#"{{"query": {}, "category": "{}", "language": {}, "quality": {}, "max_size_gb": {}, "open_source": {}, "install": {}, "then": {}}}"#,
        texto(&p.query),
        p.category.como_json(),
        o_nada(p.language.as_deref().map(texto)),
        o_nada(calidad),
        o_nada(p.max_size_gb),
        p.open_source,
        p.install,
        lista(&p.then),
    )
}

impl Decision {
    /// Lo que queda de una acción cuya descarga ha salido de la lista.
    pub(crate) const YA_NO: &str = "Era sobre una descarga que ya no está en la lista.";
    /// Lo que se pone en lugar de su número.
    pub(crate) const UNA_QUE_NO_ESTA: &str = "una descarga";

    /// Cómo se le recuerda al modelo lo que decidió: con las mismas palabras que se le piden. Con la
    /// frase que leyó la persona, a «y ahora la segunda» contestaba «Pauso también #2» sin pausar nada.
    ///
    /// `ahora` da el número que tiene hoy la descarga que ocupaba esa posición.
    pub fn para_modelo(&self, ahora: impl Fn(usize) -> Option<usize>) -> String {
        let escrita = match self {
            Self::Reply(dicho) | Self::Pregunta { texto: dicho, .. } => {
                Some(renumerar(dicho, &ahora))
            }
            Self::Tarea => Some(r#"{"action": "task"}"#.to_owned()),
            Self::Consejo(c) => Some(c.para_modelo()),
            Self::SinEntender => Some(Self::NO_ENTENDIDO.to_owned()),
            Self::Queja => Some(r#"{"action": "complaint"}"#.to_owned()),
            Self::Search(p) => Some(busqueda(p)),
            Self::Act(accion, _) => de_accion(accion, &ahora),
            Self::Mac(peticion, _) => de_peticion(peticion, &ahora),
            Self::YaEsta { que, cuales, .. } => match &cuales[..] {
                [una] => de_peticion(
                    &Peticion::Plan(
                        que.iter()
                            .map(|q| Paso {
                                descarga: *una,
                                que: q.clone(),
                            })
                            .collect(),
                    ),
                    &ahora,
                ),
                varias => {
                    let numeros: Vec<String> = varias
                        .iter()
                        .filter_map(|n| ahora(*n))
                        .map(|n| format!("#{n}"))
                        .collect();
                    (!numeros.is_empty())
                        .then(|| format!("Hay varias que encajan: {}. ¿Cuál?", numeros.join(", ")))
                }
            },
        };
        escrita.unwrap_or_else(|| Self::YA_NO.to_owned())
    }
}

/// Pone a cada `#n` el número que tiene hoy esa descarga.
fn renumerar(dicho: &str, ahora: &impl Fn(usize) -> Option<usize>) -> String {
    let mut trozos = dicho.split('#');
    let mut salida = trozos.next().unwrap_or_default().to_owned();
    for trozo in trozos {
        let fin = trozo
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(trozo.len());
        if fin == 0 {
            salida.push('#');
            salida.push_str(trozo);
            continue;
        }
        let numero = trozo[..fin]
            .parse::<usize>()
            .ok()
            .and_then(|n| ahora(n.checked_sub(1)?));
        match numero {
            Some(n) => salida.push_str(&format!("#{n}")),
            None => salida.push_str(Decision::UNA_QUE_NO_ESTA),
        }
        salida.push_str(&trozo[fin..]);
    }
    salida
}

fn de_accion(accion: &Accion, ahora: &impl Fn(usize) -> Option<usize>) -> Option<String> {
    let suelta = |nombre: &str| Some(format!(r#"{{"action": "{nombre}"}}"#));
    let de_una = |nombre: &str, n: usize, resto: String| {
        Some(format!(
            r#"{{"action": "{nombre}", "item": {}{resto}}}"#,
            ahora(n)?
        ))
    };
    let de_todas_o_una = |nombre: &str, n: Option<usize>, resto: String| match n {
        Some(n) => de_una(nombre, n, resto),
        None => Some(format!(r#"{{"action": "{nombre}", "item": null{resto}}}"#)),
    };
    let limites = |bajada: Option<u32>, subida: Option<u32>| {
        format!(
            r#", "down_kib": {}, "up_kib": {}"#,
            o_nada(bajada),
            o_nada(subida)
        )
    };
    match accion {
        Accion::AbrirPuertos => suelta("open_ports"),
        Accion::ExplicarPuertos => suelta("explain_ports"),
        Accion::Compartir => suelta("share"),
        Accion::AbrirEnlace => suelta("open_link"),
        Accion::TraerTorrents => suelta("import"),
        Accion::Pausar(n) => de_todas_o_una("pause", *n, String::new()),
        Accion::Seguir(n) => de_todas_o_una("resume", *n, String::new()),
        Accion::Limitar { bajada, subida } => {
            de_todas_o_una("limit", None, limites(*bajada, *subida))
        }
        Accion::SeguirSerie(serie) => Some(format!(
            r#"{{"action": "follow", "series": {}}}"#,
            texto(serie)
        )),
        Accion::Descarga(n, que) => {
            let (nombre, resto) = match que {
                EnDescarga::DejarDeCompartir => ("stop_sharing", String::new()),
                EnDescarga::Limitar { bajada, subida } => ("limit", limites(*bajada, *subida)),
                EnDescarga::Comprobar => ("check", String::new()),
                EnDescarga::Mover => ("move", String::new()),
                EnDescarga::Ver => ("play", String::new()),
                EnDescarga::EnviarATele => ("cast", String::new()),
                EnDescarga::OtroEnlace => ("new_link", String::new()),
            };
            de_una(nombre, *n, resto)
        }
    }
}

fn de_peticion(peticion: &Peticion, ahora: &impl Fn(usize) -> Option<usize>) -> Option<String> {
    Some(match peticion {
        Peticion::Plan(pasos) => {
            let escritos: Option<Vec<(&str, String)>> = pasos
                .iter()
                .map(|p| {
                    let (nombre, resto) = p.que.como_json();
                    Some((nombre, format!(r#""item": {}{resto}"#, ahora(p.descarga)?)))
                })
                .collect();
            match &escritos?[..] {
                [(nombre, resto)] => format!(r#"{{"action": "{nombre}", {resto}}}"#),
                varios => {
                    let pasos: Vec<String> = varios
                        .iter()
                        .map(|(nombre, resto)| format!(r#"{{"do": "{nombre}", {resto}}}"#))
                        .collect();
                    format!(r#"{{"action": "plan", "steps": [{}]}}"#, pasos.join(", "))
                }
            }
        }
        Peticion::LiberarSitio => r#"{"action": "free_space"}"#.to_owned(),
        Peticion::Ajustes(panel) => format!(
            r#"{{"action": "settings", "panel": "{}"}}"#,
            Panel::TODOS.iter().find(|(_, p)| p == panel)?.0
        ),
        Peticion::Recordar(c) => format!(
            r#"{{"action": "remember", "language": {}, "quality": {}, "device": {}}}"#,
            o_nada(c.idioma.as_deref().map(texto)),
            o_nada(c.calidad.map(|n| texto(&format!("{n}p")))),
            aparato_en(c.aparato),
        ),
        Peticion::VerCostumbres => r#"{"action": "preferences"}"#.to_owned(),
        Peticion::Biblioteca(que) => que.como_json(),
        Peticion::Modelos {
            para,
            que_quepan,
            palabras,
        } => format!(
            r#"{{"action": "models", "for": "{}", "fits": {que_quepan}, "words": {}}}"#,
            ParaQue::TODOS.iter().find(|(_, p)| p == para)?.0,
            o_nada(palabras.as_deref().map(texto)),
        ),
        Peticion::ExplicarAnalisis(n) => {
            format!(r#"{{"action": "explain_scan", "item": {}}}"#, ahora(*n)?)
        }
        Peticion::Resultado(n, luego) => {
            format!(
                r#"{{"action": "pick", "result": {}, "then": {}}}"#,
                n + 1,
                lista(luego)
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acciones::Costumbres;
    use crate::assistant::{parse_decision, parse_quality, plan};
    use crate::biblioteca::{Apartado, EnBiblioteca};

    fn todas() -> Vec<Decision> {
        let limite = |bajada, subida| EnDescarga::Limitar { bajada, subida };
        let acciones = [
            Accion::AbrirPuertos,
            Accion::ExplicarPuertos,
            Accion::Compartir,
            Accion::AbrirEnlace,
            Accion::TraerTorrents,
            Accion::Pausar(Some(1)),
            Accion::Pausar(None),
            Accion::Seguir(Some(1)),
            Accion::Seguir(None),
            Accion::Limitar {
                bajada: Some(5),
                subida: None,
            },
            Accion::SeguirSerie("Silo \"3\"".to_owned()),
            Accion::Descarga(1, EnDescarga::DejarDeCompartir),
            Accion::Descarga(1, limite(None, Some(9))),
            Accion::Descarga(1, limite(None, None)),
            Accion::Descarga(1, EnDescarga::Comprobar),
            Accion::Descarga(1, EnDescarga::Mover),
            Accion::Descarga(1, EnDescarga::Ver),
            Accion::Descarga(1, EnDescarga::EnviarATele),
            Accion::Descarga(1, EnDescarga::OtroEnlace),
        ];
        let paso = |que| Paso { descarga: 1, que };
        let peticiones = [
            Peticion::Plan(vec![paso(Faena::Renombrar("Mi \"corto\"".to_owned()))]),
            Peticion::Plan(vec![paso(Faena::Montar)]),
            Peticion::Plan(vec![
                paso(Faena::Descomprimir),
                paso(Faena::Ordenar),
                paso(Faena::Convertir(Some(Aparato::Movil))),
                paso(Faena::Convertir(None)),
                paso(Faena::Instalar),
                paso(Faena::EnviarATele),
            ]),
            Peticion::Plan(vec![paso(Faena::Abrir), paso(Faena::Papelera)]),
            Peticion::LiberarSitio,
            Peticion::Ajustes(Panel::Wifi),
            Peticion::Recordar(Costumbres {
                idioma: Some("es".to_owned()),
                calidad: Some(1080),
                aparato: Some(Aparato::Tele),
            }),
            Peticion::VerCostumbres,
            Peticion::ExplicarAnalisis(1),
            Peticion::Resultado(1, vec![Faena::Ver]),
            Peticion::Biblioteca(EnBiblioteca::Ver(Apartado::Comics)),
            Peticion::Biblioteca(EnBiblioteca::Ordenar(Apartado::Series)),
            Peticion::Biblioteca(EnBiblioteca::Espacio),
            Peticion::Biblioteca(EnBiblioteca::Repetidos),
            Peticion::Modelos {
                para: ParaQue::Transcribir,
                que_quepan: true,
                palabras: Some("whisper \"v3\"".to_owned()),
            },
        ];
        let mut busqueda = plan("nosferatu");
        busqueda.category = Category::Movies;
        busqueda.language = Some("es".to_owned());
        busqueda.quality = parse_quality("1080p bluray x265");
        busqueda.max_size_gb = Some(2.5);
        busqueda.then = vec![Faena::Convertir(Some(Aparato::Tele)), Faena::EnviarATele];
        acciones
            .into_iter()
            .map(|a| {
                let frase = a.frase();
                Decision::Act(a, frase)
            })
            .chain(peticiones.into_iter().map(|p| {
                let frase = p.frase();
                Decision::Mac(p, frase)
            }))
            .chain([Decision::Search(busqueda)])
            .collect()
    }

    #[test]
    fn lo_que_se_le_recuerda_al_modelo_es_lo_mismo_que_decidio() {
        let contadas = crate::acciones::Contadas {
            descargas: 2,
            resultados: 2,
        };
        for decision in todas() {
            let json = decision.para_modelo(|n| Some(n + 1));
            assert_eq!(
                parse_decision(&json, "x", contadas).as_ref(),
                Some(&decision),
                "{json}"
            );
        }
    }

    #[test]
    fn nada_que_espere_un_si_se_da_por_hecho() {
        for decision in todas() {
            let (Decision::Act(_, dicho) | Decision::Mac(_, dicho)) = &decision else {
                continue;
            };
            let enseña = matches!(
                &decision,
                Decision::Act(
                    Accion::ExplicarPuertos
                        | Accion::AbrirEnlace
                        | Accion::TraerTorrents
                        | Accion::Descarga(_, EnDescarga::Ver),
                    _
                ) | Decision::Mac(
                    Peticion::Ajustes(_)
                        | Peticion::Recordar(_)
                        | Peticion::VerCostumbres
                        | Peticion::Modelos { .. }
                        | Peticion::ExplicarAnalisis(_)
                        | Peticion::Biblioteca(
                            EnBiblioteca::Ver(_) | EnBiblioteca::Espacio | EnBiblioteca::Repetidos
                        ),
                    _
                )
            );
            let espera = dicho.starts_with('¿')
                || dicho.starts_with("Elige")
                || dicho.starts_with("Marca")
                || dicho.contains("Con un sí")
                || dicho.contains("Pulsa el botón");
            assert!(enseña || espera, "{decision:?}");
        }
    }

    #[test]
    fn de_una_que_ya_no_esta_no_se_le_da_el_numero_de_otra() {
        let pausa = Decision::Act(Accion::Pausar(Some(1)), String::new());
        assert!(!pausa.para_modelo(|_| None).contains("pause"));
        let dicho = Decision::Reply("#2 va al 40 %; #x no".to_owned());
        assert_eq!(dicho.para_modelo(|_| Some(1)), "#1 va al 40 %; #x no");
        assert_eq!(
            dicho.para_modelo(|_| None),
            "una descarga va al 40 %; #x no"
        );
    }
}

//! «Sí», escrito: acepta lo que el asistente acaba de proponer, como si se pulsara su botón.
//!
//! Solo vale para una propuesta que esté a la vista y sola. Borrar, instalar y abrir programas se pulsan siempre: una
//! palabra suelta puede ser la respuesta a otra cosa. Dónde se ofrece el «sí» y dónde se acepta lo decide lo mismo:
//! [`undaload_brain::acciones::Faena::vale_un_si`].

use rune::Tx;
pub(crate) use undaload_brain::acciones::es_si;

use crate::encargo::{self, Encargo};
use crate::errores::Sujeto;
use crate::runtime;
use crate::state::{EstadoPropuesta, Mensaje, Rol, State};

textos! { pub(crate) const CON_EL_BOTON: &str = t!("Eso tienes que pulsarlo tú: con un «sí» escrito no borro, no instalo ni \
abro programas."); }
textos! { const EN_EL_MAC: &str = t!("Eso se acepta en el Mac: desde el móvil no borro, no instalo, no leo archivos ni \
manejo otras apps."); }
textos! { const CUAL: &str = t!("Hay más de una propuesta. Pulsa la que quieras."); }

/// Lo escrito en el cuadro del asistente.
pub fn enviar(s: &mut State, tx: &mut Tx) {
    // Se sigue escribiendo: el cursor vuelve al campo, se mande con Intro o con el botón.
    s.foco = Some("borrador");
    if !atender(s, tx) {
        runtime::preguntar(s);
    }
    // Para que cuente desde ya lo que lleva pensando.
    tx.request_poll();
}

/// Lo escrito en llano y sin signos: «¡Sí, claro!» es «si claro».
fn pelado(texto: &str) -> String {
    crate::formato::llano(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// ¿Pide ella eso, con sus palabras y sin un «no»? `como` son maneras de empezar una palabra; con «=» delante, la palabra entera.
pub(crate) fn lo_pide(texto: &str, como: &[&str]) -> bool {
    let llano = pelado(texto);
    let palabras: Vec<&str> = llano.split(' ').collect();
    let niega = ["no", "don", "never", "nunca", "tampoco"];
    if palabras.iter().any(|p| niega.contains(p)) || ["不", "别"].iter().any(|n| llano.contains(n))
    {
        return false;
    }
    como.iter().any(|c| match c.strip_prefix('=') {
        Some(entera) => palabras.contains(&entera),
        // En chino las palabras van pegadas.
        None if !c.is_ascii() => llano.contains(c),
        None => palabras.iter().any(|p| p.starts_with(c)),
    })
}

/// ¿Dice que no, y nada más?
pub(crate) fn es_no(texto: &str) -> bool {
    [
        "no",
        "no gracias",
        "no no",
        "que no",
        "no quiero",
        "no hace falta",
        "no need",
        "no lo hagas",
        "mejor no",
        "nope",
        "no thanks",
        "no thank you",
        "don t",
        "no don t",
        "don t do it",
        "no don t do it",
        "不",
        "不要",
        "不用",
        "不用了",
        "不行",
        "不可以",
        "不同意",
        "不做",
        "别",
        "算了",
    ]
    .contains(&pelado(texto).as_str())
}

/// ¿Da las gracias o dice que le vale, y nada más?
pub(crate) fn es_gracias(texto: &str) -> bool {
    // «Gracias guapa», «mil gracias, eres la mejor», «thanks a lot»: corta, y sin pedir nada detrás.
    let dicho = pelado(texto);
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    let da = palabras
        .iter()
        .any(|p| ["gracias", "thanks", "thank"].contains(p))
        || dicho.contains("谢谢");
    let pide = undaload_brain::turno::leer(texto).is_some()
        || undaload_brain::descargar::pide_descargar(texto)
        || undaload_brain::descargar::pide_buscar(texto)
        || texto.contains(['?', '¿', '？']);
    if da && !pide && palabras.len() <= 7 && palabras.first() != Some(&"no") {
        return true;
    }
    [
        "gracias",
        "muchas gracias",
        "vale gracias",
        "ok gracias",
        "genial",
        "perfecto",
        "genial gracias",
        "perfecto gracias",
        "thanks",
        "thank you",
        "ok thanks",
        "great",
        "great thanks",
        "perfect",
        "谢谢",
        "谢谢你",
        "好的 谢谢",
        "太好了",
    ]
    .contains(&pelado(texto).as_str())
}

/// ¿Pide que se pare lo que se está haciendo, y nada más?
pub(crate) fn es_parar(texto: &str) -> bool {
    [
        "para",
        "para ya",
        "para todo",
        "paralo",
        "parar",
        "alto",
        "cancela",
        "cancelalo",
        "cancelar",
        "detente",
        "stop",
        "stop it",
        "stop now",
        "stop everything",
        "espera",
        "para un momento",
        "dejalo",
        "dejalo ya",
        "olvidalo",
        "wait",
        "hold on",
        "leave it",
        "never mind",
        "forget it",
        "pause",
        "cancel",
        "cancel it",
        "停",
        "停下",
        "停下来",
        "停止",
        "别做了",
        "取消",
        "等等",
        "等一下",
        "先等等",
        "算了",
        "暂停",
    ]
    .contains(&pelado(texto).as_str())
}

/// Algo que espera respuesta.
enum Espera {
    Propuesta(usize),
    Encargo(u64),
}

/// Dónde empieza lo que aún no se ha contestado: tras lo último que escribió la persona.
fn sin_contestar(s: &State) -> usize {
    let ultimo = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario);
    ultimo.map_or(0, |i| i + 1)
}

/// Lo que se ha propuesto desde lo último que escribió la persona.
fn a_la_vista(s: &State) -> Vec<Espera> {
    let propuesto = |id: u64| {
        let suyo = s.encargos.iter().find(|e| e.id == id);
        suyo.is_some_and(|e| e.estado == encargo::Estado::Propuesto)
    };
    s.mensajes
        .iter()
        .enumerate()
        .skip(sin_contestar(s))
        .filter_map(|(i, m)| {
            let pendiente = m
                .propuesta
                .as_ref()
                .is_some_and(|p| p.estado == EstadoPropuesta::Pendiente);
            match m.encargo.filter(|id| propuesto(*id)) {
                Some(id) => Some(Espera::Encargo(id)),
                None => pendiente.then_some(Espera::Propuesta(i)),
            }
        })
        .collect()
}

/// Un no a lo que hay propuesto lo descarta, como su botón. A un encargo a medias que pregunta, lo para. Solo cuenta lo
/// que se está leyendo: uno de antes puede seguir a lo suyo. Dice si había algo a lo que decir que no.
fn negar(s: &mut State, texto: String, tx: &mut Tx) -> bool {
    // Si el asistente ha preguntado algo, el no es para él.
    if crate::agente::espera_respuesta(s).is_some() {
        return false;
    }
    let pregunta = |id: &u64| s.encargos.iter().any(|e| e.id == *id && e.pregunta());
    let a_medias = s.mensajes.iter().skip(sin_contestar(s));
    let a_medias: Vec<u64> = a_medias
        .filter_map(|m| m.encargo)
        .filter(pregunta)
        .collect();
    let propuesto = a_la_vista(s);
    if a_medias.is_empty() && propuesto.is_empty() {
        return false;
    }
    for id in a_medias {
        encargo::parar(s, id);
    }
    for una in propuesto {
        match una {
            Espera::Encargo(id) => encargo::descartar(s, id),
            Espera::Propuesta(i) => runtime::responder(s, i, false, tx),
        }
    }
    s.borrador = rune::TextEdit::new("");
    runtime::dice_la_persona(s, texto);
    s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, t!("Vale, lo dejo.")));
    true
}

/// Si es un sí a lo que hay propuesto, lo hace o dice por qué hay que pulsarlo; si es un no, lo descarta. Sin nada
/// propuesto es una respuesta más, y la entiende el modelo.
pub(crate) fn atender(s: &mut State, tx: &mut Tx) -> bool {
    let texto = s.borrador.text.trim().to_owned();
    // Esperando un permiso también está pensando: ahí un sí es para él.
    if s.pensando && !crate::agente::suelta::pregunta_ahora(s) {
        return false;
    }
    // Al no de un permiso contesta `runtime::preguntar`, que es por donde pasa también lo que llega del móvil.
    if es_no(&texto) && !crate::agente::suelta::pregunta_ahora(s) {
        return negar(s, texto, tx);
    }
    if !es_si(&texto) {
        return false;
    }
    let de_lejos = s.casa.movil.habla;
    let hay_que_ir = if de_lejos { *EN_EL_MAC } else { *CON_EL_BOTON };
    // A mitad de una tarea la respuesta no es un mensaje más: contesta a la tarjeta que se está leyendo.
    if crate::agente::suelta::pregunta_ahora(s) {
        // Valga o no, no se queda en el cuadro: se pegaría a lo siguiente.
        s.borrador = rune::TextEdit::new("");
        if !crate::agente::un_si_escrito(s) {
            s.avisar(crate::state::Tono::Mal(Sujeto::LaApp), hay_que_ir);
        }
        return true;
    }
    let vale = |s: &State, id: u64| {
        let suyo = s.encargos.iter().find(|e| e.id == id);
        // Desde un móvil no se tiene delante lo que se pregunta.
        suyo.is_some_and(|e| {
            if de_lejos {
                e.vale_un_si()
            } else {
                e.vale_un_si_aqui(s)
            }
        })
    };
    let se_puede = |s: &State, i: usize| {
        let suya = s.mensajes.get(i).and_then(|m| m.propuesta.as_ref());
        suya.is_some_and(|p| crate::casa::charla::se_hace_de_lejos(&p.accion))
    };
    // A mitad de un encargo solo se pregunta por lo que hay que pulsar.
    let a_medias = s.encargos.iter().any(Encargo::pregunta);
    let contesta = match &a_la_vista(s)[..] {
        _ if a_medias => Some(hay_que_ir),
        [] => return false,
        [Espera::Encargo(id)] if !vale(s, *id) => Some(hay_que_ir),
        [Espera::Encargo(id)] => {
            encargo::aceptar(s, *id);
            Some(t!("Voy con ello."))
        }
        [Espera::Propuesta(i)] if de_lejos && !se_puede(s, *i) => Some(hay_que_ir),
        [Espera::Propuesta(i)] => {
            let i = *i;
            runtime::responder(s, i, true, tx);
            let como = s.mensajes[i].propuesta.as_ref().map(|p| p.estado);
            // Si no se ha podido, el motivo ya se ha dicho.
            (como == Some(EstadoPropuesta::Aceptada)).then_some(t!("Voy con ello."))
        }
        _ => Some(*CUAL),
    };
    s.borrador = rune::TextEdit::new("");
    runtime::dice_la_persona(s, texto);
    if let Some(contesta) = contesta {
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, contesta));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Propuesta;
    use undaload_brain::acciones::{Accion, Faena};
    use undaload_engines::store::Descarga;
    use undaload_engines::{EngineKind, EstadoDescarga};

    const TODAS: [Faena; 10] = [
        Faena::Ver,
        Faena::EnviarATele,
        Faena::Instalar,
        Faena::Abrir,
        Faena::Descomprimir,
        Faena::Montar,
        Faena::Ordenar,
        Faena::Convertir(None),
        Faena::Renombrar(String::new()),
        Faena::Papelera,
    ];

    fn con_descarga() -> State {
        State {
            registro: vec![Descarga {
                infohash: "aa".into(),
                nombre: "Faena.zip".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(10),
                ruta: Some("/nada/Faena.zip".into()),
            }],
            ..State::default()
        }
    }

    fn proponer(s: &mut State, faenas: &[Faena]) -> Option<u64> {
        let sobre = ("aa".to_owned(), "Faena".to_owned());
        let pedidos: Vec<_> = faenas.iter().map(|f| (sobre.clone(), f.clone())).collect();
        let id = encargo::proponer(s, &pedidos).ok()?;
        s.mensajes.push(Mensaje {
            encargo: Some(id),
            ..Mensaje::nuevo(Rol::Asistente, "¿Lo hago?")
        });
        Some(id)
    }

    fn pausar(s: &mut State) {
        s.mensajes.push(Mensaje {
            propuesta: Some(Propuesta {
                accion: Accion::Limitar {
                    bajada: Some(512),
                    subida: None,
                },
                sobre: None,
                enlace: None,
                estado: EstadoPropuesta::Pendiente,
            }),
            ..Mensaje::nuevo(Rol::Asistente, "¿Pongo un límite?")
        });
    }

    fn escribir(s: &mut State, texto: &str) -> bool {
        s.borrador = rune::TextEdit::new(texto);
        atender(s, &mut Tx::default())
    }

    fn estado(s: &State, id: u64) -> encargo::Estado {
        let suyo = s.encargos.iter().find(|e| e.id == id);
        suyo.expect("encargo").estado
    }

    #[test]
    fn solo_un_si_suelto_es_un_si() {
        for si in [
            "sí",
            "Si",
            "¡Sí!",
            "Sí, por favor.",
            "vale",
            "Adelante",
            "Yes!",
            "Yes, please.",
            "好",
            "好的。",
        ] {
            assert!(es_si(si), "{si}");
        }
        for no in [
            "",
            "no",
            "sí, pero la otra",
            "si puedes, mañana",
            "¿sí o no?",
            "yes, but the other one",
            "不",
            "好的，但是要另一个",
        ] {
            assert!(!es_si(no), "{no}");
        }
    }

    /// Los avisos dicen «no» y «para» en el idioma de la app: lo que se pide escribir tiene que valer.
    #[test]
    fn se_niega_y_se_para_en_los_tres_idiomas() {
        for no in ["no", "No.", "No, thanks", "不", "不。"] {
            assert!(es_no(no), "{no}");
        }
        for otra in ["", "sí", "no lo sé", "not now, tomorrow", "不知道"] {
            assert!(!es_no(otra), "{otra}");
        }
        for para in ["para", "¡Para!", "Stop.", "cancel", "停", "停！"] {
            assert!(es_parar(para), "{para}");
        }
        for otra in ["", "para mañana", "stop motion", "停电"] {
            assert!(!es_parar(otra), "{otra}");
        }
    }

    /// El idioma de la app no cuenta: con ella en chino, un «no» o un «stop» también tienen que valer.
    #[test]
    fn un_no_escrito_descarta_lo_propuesto_en_cualquier_idioma() {
        use undaload_idioma::Idioma;
        for idioma in Idioma::TODOS {
            for no in ["no", "No, thanks.", "Don't!", "不", "不要。"] {
                undaload_idioma::con(idioma, || {
                    let mut s = con_descarga();
                    let id = proponer(&mut s, &[Faena::Papelera]).expect("encargo");
                    assert!(escribir(&mut s, no), "{no}");
                    assert_eq!(estado(&s, id), encargo::Estado::Descartado, "{no}");
                    // Un sí de después ya no tiene a qué contestar.
                    assert!(!escribir(&mut s, "sí"), "{no}");

                    let mut s = State::default();
                    pausar(&mut s);
                    pausar(&mut s);
                    assert!(escribir(&mut s, no), "{no}");
                    let quedan = s.mensajes.iter().filter_map(|m| m.propuesta.as_ref());
                    let quedan: Vec<_> = quedan.map(|p| p.estado).collect();
                    assert_eq!(quedan, [EstadoPropuesta::Descartada; 2], "{no}");
                    assert_eq!(s.preferencias.bajada_kib, 0, "{no}");
                });
            }
            undaload_idioma::con(idioma, || {
                for si in ["sí", "yes", "好"] {
                    let mut s = State::default();
                    pausar(&mut s);
                    assert!(escribir(&mut s, si), "{si}");
                    assert_eq!(s.preferencias.bajada_kib, 512, "{si}");
                }
            });
        }
        // Sin nada propuesto, lo entiende el modelo.
        assert!(!escribir(&mut State::default(), "no"));
    }

    #[test]
    fn un_no_solo_para_el_encargo_que_se_esta_leyendo() {
        use crate::agente::Estado as DeTarea;
        let a_medias = || {
            let mut s = con_descarga();
            let id = proponer(&mut s, &[Faena::Convertir(None)]).expect("encargo");
            encargo::aceptar(&mut s, id);
            s.encargos[0].pasos[0].marcha = encargo::Marcha::Pregunta;
            assert!(s.encargos[0].pregunta());
            (s, id)
        };
        // El que pregunta es el último mensaje.
        let (mut s, id) = a_medias();
        assert!(escribir(&mut s, "no"));
        assert_eq!(estado(&s, id), encargo::Estado::Parado);

        // Después se ha hablado de otra cosa.
        let (mut s, id) = a_medias();
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "¿Qué hora es?"));
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "Las cinco. ¿Algo más?"));
        assert!(!escribir(&mut s, "no"));
        assert_eq!(estado(&s, id), encargo::Estado::EnMarcha);

        // El asistente pregunta otra cosa: la respuesta es suya, y se queda escrita para él.
        let (mut s, id) = a_medias();
        crate::agente::muestra(&mut s, "¿En español?", DeTarea::Pregunta, Vec::new(), None);
        assert!(!escribir(&mut s, "no"));
        assert_eq!(estado(&s, id), encargo::Estado::EnMarcha);
        assert_eq!(s.borrador.text, "no");
    }

    /// Lo que no se puede deshacer con un clic no lo decide una palabra.
    /// A lo que se acaba de preguntar, un sí claro escrito aquí vale como su botón; desde un móvil, lo de siempre.
    #[test]
    fn un_si_escrito_vale_como_el_boton_salvo_con_lo_que_el_analisis_ha_parado() {
        use crate::state::Verificacion;
        use undaload_engines::verificacion::Resumen;
        let peligrosa = |f: &Faena| matches!(f, Faena::Instalar | Faena::Abrir | Faena::Papelera);
        let limpia = Verificacion::Hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        });
        for faena in TODAS {
            let mut s = con_descarga();
            s.verificaciones.insert("aa".into(), limpia.clone());
            let Some(id) = proponer(&mut s, std::slice::from_ref(&faena)) else {
                continue;
            };
            assert!(escribir(&mut s, "sí"), "{faena:?}");
            assert_eq!(estado(&s, id), encargo::Estado::EnMarcha, "{faena:?}");

            // Desde el móvil no se tiene delante.
            let mut s = con_descarga();
            s.verificaciones.insert("aa".into(), limpia.clone());
            s.casa.movil.habla = true;
            let id = proponer(&mut s, std::slice::from_ref(&faena)).expect("encargo");
            assert!(escribir(&mut s, "sí"));
            let queda = if peligrosa(&faena) {
                encargo::Estado::Propuesto
            } else {
                encargo::Estado::EnMarcha
            };
            assert_eq!(estado(&s, id), queda, "{faena:?}");
        }
        // Sin analizar, o con el análisis en contra, se pulsa.
        for faena in [Faena::Instalar, Faena::Abrir] {
            for analisis in [None, Some(Verificacion::Fallo("no".into()))] {
                let mut s = con_descarga();
                s.verificaciones
                    .extend(analisis.map(|v| ("aa".to_owned(), v)));
                let Some(id) = proponer(&mut s, std::slice::from_ref(&faena)) else {
                    continue;
                };
                assert!(escribir(&mut s, "sí"), "{faena:?}");
                assert_eq!(estado(&s, id), encargo::Estado::Propuesto, "{faena:?}");
                let dicho = &s.mensajes.last().expect("contesta").texto;
                assert_eq!(dicho, *CON_EL_BOTON, "{faena:?}");
            }
        }
        // Con algo más no es un sí: es un encargo nuevo.
        let mut s = con_descarga();
        let id = proponer(&mut s, &[Faena::Papelera]).expect("encargo");
        assert!(!escribir(&mut s, "sí, pero la otra"));
        assert_eq!(estado(&s, id), encargo::Estado::Propuesto);
    }

    #[test]
    fn el_si_vale_para_la_propuesta_que_se_esta_leyendo_y_ninguna_mas() {
        // Sin nada propuesto, lo entiende el modelo.
        let mut s = State::default();
        assert!(!escribir(&mut s, "sí"));
        assert!(s.mensajes.is_empty());

        pausar(&mut s);
        assert!(escribir(&mut s, "sí"));
        assert_eq!(s.preferencias.bajada_kib, 512);
        let aceptada = |s: &State, i: usize| s.mensajes[i].propuesta.as_ref().map(|p| p.estado);
        assert_eq!(aceptada(&s, 0), Some(EstadoPropuesta::Aceptada));

        // Una de antes de lo último que se escribió ya no es la que se lee.
        let mut s = State::default();
        pausar(&mut s);
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "¿Y mañana?"));
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "Mañana también."));
        assert!(!escribir(&mut s, "sí"));
        assert_eq!(aceptada(&s, 0), Some(EstadoPropuesta::Pendiente));

        // Con dos, no se adivina.
        let mut s = State::default();
        pausar(&mut s);
        pausar(&mut s);
        assert!(escribir(&mut s, "sí"));
        assert_eq!(s.preferencias.bajada_kib, 0);
        assert_eq!(s.mensajes.last().expect("contesta").texto, *CUAL);
    }

    /// Donde se ofrece el «sí», se acepta. Tirar, instalar y abrir dicen «pulsa el botón», y escribirlo también vale.
    #[test]
    fn lo_que_se_ofrece_es_lo_que_se_acepta() {
        use undaload_brain::acciones::{Paso, Peticion};
        for una in TODAS {
            for otra in TODAS {
                let pasos = [una.clone(), otra.clone()].map(|que| Paso { descarga: 0, que });
                let frase = Peticion::Plan(pasos.to_vec()).frase();
                let mut s = con_descarga();
                let Some(id) = proponer(&mut s, &[una.clone(), otra.clone()]) else {
                    continue;
                };
                escribir(&mut s, "sí");
                let peligrosa =
                    |f: &Faena| matches!(f, Faena::Instalar | Faena::Abrir | Faena::Papelera);
                let hecho = estado(&s, id) == encargo::Estado::EnMarcha;
                if frase.contains("Con un sí") {
                    assert!(hecho, "{una:?} y {otra:?}: {frase}");
                } else {
                    assert!(
                        peligrosa(&una) || peligrosa(&otra),
                        "{una:?} y {otra:?}: {frase}"
                    );
                }
            }
        }
    }
}

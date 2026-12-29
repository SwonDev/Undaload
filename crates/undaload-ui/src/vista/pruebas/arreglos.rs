//! Lo que deja de ir se ve, se entiende y trae al lado cómo arreglarlo.

use std::time::Duration;

use rune::Runtime;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::explicacion::{Hallazgo, Suerte};
use undaload_engines::salud::{Arreglo, Averia};
use undaload_engines::verificacion::Resumen;
use undaload_sources::SourceKind;

use super::{asentar, boton_con, con_clave, donde, escena, se_lee, textos};
use crate::chequeo::Chequeo;
use crate::state::{Pantalla, Respuesta, State, Verificacion};

#[test]
fn cada_averia_lleva_su_boton() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("resistencia-ajustes", ancho);
        for i in 0..rt.state.averias.len() {
            let clave = format!("arreglar-{i}");
            let hay = rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(clave.as_str()));
            assert!(hay, "a la avería {i} le falta su botón con {ancho}");
        }
        assert!(boton_con(&rt, "Elegir otra carpeta") && boton_con(&rt, "Ver la carpeta"));
        // La última es la del antivirus.
        let ultima = rt.state.averias.len() - 1;
        let clave = format!("arreglar-{ultima}");
        super::traer_a_la_vista(&mut rt, &clave);
        rt.click(&clave);
        // Aquí no hay motores que mirar: puede haber acabado ya, y entonces dice cómo ha quedado.
        let acabado = rt
            .state
            .aviso
            .as_ref()
            .is_some_and(|a| a.texto == "Ya va todo bien");
        assert!(rt.state.arreglando || acabado || se_lee(&rt, "Ya va todo bien"));
    }
}

#[test]
fn al_acabar_de_arreglar_se_dice_como_ha_quedado() {
    use crate::runtime::{Evento, aplicar};
    let averia = Averia {
        que: "No va el antivirus: no hay conexión".into(),
        arreglada: false,
        accion: Some(Arreglo::RepararComponente(Componente::Antivirus)),
    };
    let mut rt = escena("resistencia-ajustes", 1120.0);
    rt.state.arreglando = true;
    // Lo que se miró antes de empezar no tapa lo que se está haciendo.
    aplicar(&mut rt.state, Evento::Averias(vec![]));
    assert!(!rt.state.averias.is_empty());
    asentar(&mut rt);
    assert!(se_lee(&rt, "Arreglando"));
    aplicar(&mut rt.state, Evento::Arreglado(vec![averia.clone()]));
    assert!(!rt.state.arreglando);
    assert_eq!(rt.state.averias, [averia]);
    asentar(&mut rt);
    assert!(se_lee(&rt, "No se ha podido arreglar todo"));
    aplicar(&mut rt.state, Evento::Arreglado(vec![]));
    asentar(&mut rt);
    assert!(se_lee(&rt, "Ya va todo bien") && rt.state.averias.is_empty());
}

/// Mientras falte el permiso, el botón es el que lo resuelve, y no promete una descarga que no va a empezar.
#[test]
fn sin_permiso_del_autor_el_boton_no_promete_descargar() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("modelo-condiciones", ancho);
        assert!(se_lee(&rt, "Pedir permiso en Hugging Face"), "a {ancho}");
        assert!(
            se_lee(&rt, "Su autor tiene que aceptarte. Pesa"),
            "a {ancho}"
        );
        assert!(!se_lee(&rt, "Descargar ·"), "a {ancho}");
    }
}

#[test]
fn una_fuente_rota_no_pasa_por_una_sin_resultados() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("fuentes-rotas", ancho);
        assert!(se_lee(&rt, "Rota: lo que contesta ya no se entiende"));
        assert!(se_lee(&rt, "Rota: no da nada desde el "));
        // Contestan, pero no lo que se les pide: no se cuentan entre las que van.
        let b = rt.state.busqueda.as_ref().expect("búsqueda");
        let (van, todas) = (b.contestadas() - 2, b.preguntadas());
        assert!(textos(&rt).contains(&van.to_string()), "{van}");
        assert!(se_lee(&rt, &format!("de {todas} han respondido")));
        // Si vuelve a dar algo, lo que cuenta es eso.
        let b = rt.state.busqueda.as_mut().expect("búsqueda");
        for (_, r) in &mut b.fuentes {
            if *r == Respuesta::Lista(0) {
                *r = Respuesta::Lista(7);
            }
        }
        rt.state.chequeo = Chequeo::default();
        asentar(&mut rt);
        assert!(!se_lee(&rt, "Rota:") && textos(&rt).contains(&(van + 2).to_string()));
    }
}

#[test]
fn una_fuente_bloqueada_en_la_conexion_lo_dice_y_no_promete_volver() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("fuentes-rotas", ancho);
        rt.state.chequeo = Chequeo::default();
        let b = rt.state.busqueda.as_mut().expect("búsqueda");
        for (_, r) in &mut b.fuentes {
            *r = Respuesta::Lista(7);
        }
        b.fuentes[0].1 = Respuesta::Fallo(crate::consultor::BLOQUEADA_AQUI.to_owned());
        asentar(&mut rt);
        assert!(se_lee(&rt, "Bloqueada en tu conexión"));
        assert!(!se_lee(&rt, "se reintenta sola") && !se_lee(&rt, "vuelve a probar"));
    }
}

#[test]
fn si_una_web_no_deja_ver_algo_se_puede_ir_a_ella() {
    let hay = |cual: &str, ancho| {
        let rt = escena(cual, ancho);
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("web-del-fallo"))
            .map(|e| e.rect)
    };
    for ancho in [1120.0, 390.0] {
        let [x, _, w, _] = hay("reproductor-web-fallo", ancho).expect("el botón de su web");
        assert!(x >= 0.0 && x + w <= ancho, "cabe a {ancho}: {x} {w}");
        // Un archivo dañado no tiene web a la que ir.
        assert!(hay("reproductor-fallo", ancho).is_none());
    }
}

/// Con las búsquedas de verdad: lo que contestan las fuentes acaba en lo que se recuerda de ellas.
#[test]
fn las_busquedas_dicen_que_fuentes_estan_rotas() {
    use crate::runtime::{Evento, aplicar};
    let mut rt = escena("sin-resultados", 1120.0);
    for vez in 0..2 {
        crate::runtime::lanzar(&mut rt.state, "gutenberg", Default::default());
        let b = rt.state.busqueda.as_ref().expect("búsqueda");
        let (id, suyas) = (b.id, b.fuentes.clone());
        assert_eq!(
            rt.state.chequeo.rota(SourceKind::Kiwix),
            None,
            "vuelta {vez}"
        );
        for (kind, _) in suyas {
            let respuesta = if kind == SourceKind::Kiwix {
                Err(crate::consultor::NO_SE_ENTIENDE.to_owned())
            } else {
                Ok(Vec::new())
            };
            aplicar(
                &mut rt.state,
                Evento::Fuente {
                    busqueda: id,
                    kind,
                    respuesta,
                },
            );
        }
    }
    assert!(rt.state.chequeo.rota(SourceKind::Kiwix).is_some());
    // En privado no se apunta nada.
    rt.state.chequeo = Chequeo::default();
    rt.state.preferencias.privada = true;
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    b.chequeada = false;
    crate::chequeo::al_contestar(&mut rt.state);
    assert!(!rt.state.busqueda.as_ref().expect("búsqueda").chequeada);
}

#[test]
fn al_volver_el_antivirus_se_repite_una_vez_lo_que_se_quedo_sin_mirar() {
    use crate::runtime::{Evento, aplicar};
    let sin_mirar = |motivo: &str| {
        Verificacion::Hecha(Resumen {
            analizados: 1,
            parcial: true,
            motivo_parcial: Some(motivo.to_owned()),
            ..Resumen::default()
        })
    };
    let mut rt = escena("descargas-vacias", 1120.0);
    let s = &mut rt.state;
    s.componentes.clear();
    s.verificaciones
        .insert("a".into(), sin_mirar("El antivirus no está instalado"));
    s.verificaciones
        .insert("b".into(), sin_mirar("Está dañado o incompleto"));
    aplicar(
        s,
        Evento::Componente(Componente::Antivirus, EstadoComponente::Listo),
    );
    assert_ne!(
        s.verificaciones["a"],
        Verificacion::Analizando,
        "faltan las firmas"
    );
    aplicar(
        s,
        Evento::Componente(Componente::Firmas, EstadoComponente::Listo),
    );
    assert_eq!(s.verificaciones["a"], Verificacion::Analizando);
    assert_ne!(s.verificaciones["b"], Verificacion::Analizando);
    // Si tampoco sale, no se entra en bucle.
    s.verificaciones
        .insert("a".into(), sin_mirar("El antivirus no está instalado"));
    aplicar(
        s,
        Evento::Componente(Componente::Firmas, EstadoComponente::Listo),
    );
    assert_ne!(s.verificaciones["a"], Verificacion::Analizando);
}

#[test]
fn antes_de_abrir_algo_dudoso_se_dice_por_que_lo_es() {
    let mut rt = escena("sin-garantias", 1120.0);
    let Some(crate::state::Dialogo::SinGarantias { id, .. }) = &rt.state.dialogo else {
        panic!("la escena abre ese diálogo");
    };
    let id = id.clone();
    rt.state.verificaciones.insert(
        id,
        Verificacion::Hecha(Resumen {
            analizados: 1,
            dudosos: vec!["abrir.terminal".into()],
            hallazgos: vec![Hallazgo {
                archivo: "abrir.terminal".into(),
                suerte: Suerte::Dudoso,
                por_que: vec!["Al abrirlo ejecuta órdenes en tu Mac".into()],
            }],
            ..Resumen::default()
        }),
    );
    asentar(&mut rt);
    assert!(se_lee(&rt, "Al abrirlo ejecuta órdenes en tu Mac"));
}

#[test]
fn un_componente_que_falla_se_puede_reintentar_desde_su_fila() {
    let mut rt = escena("ajustes", 1120.0);
    rt.state.componentes.insert(
        Componente::Reproductor,
        EstadoComponente::Fallo {
            motivo: "no hay conexión".into(),
            reintento_en: Duration::from_secs(60),
        },
    );
    asentar(&mut rt);
    let boton = |e: &rune::ElementInfo| e.key.as_deref() == Some("reintentar-Reproductor");
    assert!(rt.elements().iter().any(boton));
}

/// Con su columna, la fuente no se repite en la segunda línea; sin ella, sí consta.
#[test]
fn la_forja_de_un_proyecto_se_dice_una_vez() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("programas", ancho);
        let con_columna = con_clave(&rt, "columna-Fuente").is_some();
        assert_eq!(con_columna, ancho > 720.0, "a {ancho}");
        let en_la_linea = textos(&rt).iter().any(|t| t.contains("GitHub · "));
        assert_eq!(en_la_linea, !con_columna, "a {ancho}: {:?}", textos(&rt));
    }
}

/// Que se busca en español lo dice su ficha, y un cero mientras faltan fuentes no se dice.
#[test]
fn la_cuenta_no_repite_el_idioma_ni_dice_cero_antes_de_tiempo() {
    let rt = escena("resultados-en-espanol", 1120.0);
    assert!(con_clave(&rt, "solo-en-espanol").is_some());
    assert!(!se_lee(&rt, "· en español"), "{:?}", textos(&rt));
    for ancho in [1120.0, 390.0] {
        let rt = escena("obra-esperando", ancho);
        assert!(rt.state.resultados.is_empty());
        assert!(!se_lee(&rt, "0 resultados"), "{:?}", textos(&rt));
        assert!(con_clave(&rt, "cancelar-busqueda").is_some(), "a {ancho}");
    }
}

/// La elegida lleva su botón al lado de sus datos; las otras, plegadas, y lo que se echa en falta se dice una vez.
#[test]
fn lo_que_elige_el_asistente_es_una_sola_pieza() {
    for ancho in [1120.0, 390.0] {
        let filas = |rt: &rune::Runtime<crate::state::State>| {
            let suya = |e: &rune::ElementInfo| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("propuesta-1-"))
            };
            rt.elements().iter().filter(|e| suya(e)).count()
        };
        let mut rt = escena("asistente-es-esta", ancho);
        let [_, y, _, alto] = super::donde(&rt, "elegida-1");
        let [_, boton, _, _] = super::donde(&rt, "descargar-primera-1");
        assert!(
            (y..y + alto).contains(&boton),
            "{ancho}: el botón va con ella"
        );
        assert_eq!(filas(&rt), 0, "{ancho}: las otras no se enseñan solas");
        rt.click("otras-1");
        asentar(&mut rt);
        assert_eq!(filas(&rt), 2, "{ancho}");
        rt.click("otras-1");
        asentar(&mut rt);
        assert_eq!(filas(&rt), 0, "{ancho}");
        let rt = escena("asistente-quiza", ancho);
        let falta = "de qué año es";
        let veces = super::textos(&rt)
            .iter()
            .filter(|t| t.contains(falta))
            .count();
        assert_eq!(veces, 1, "{ancho}");
        // En el móvil no se ve la tarjeta: allí va en la frase.
        assert!(crate::encontrar::dicho_entero(&rt.state.mensajes[1]).contains(falta));
    }
}

/// Dentro de «⋯» había que saber que estaba ahí, y escrita en cada fila la palabra pesaba más que los nombres: va con su
/// dibujo, a la vista y a una pulsación.
#[test]
fn cada_conversacion_se_renombra_desde_su_fila() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("conversaciones", ancho);
        assert!(!textos(&rt).iter().any(|t| t == "Renombrar"), "{ancho}");
        let suyos = rt.elements();
        let hay = suyos
            .iter()
            .filter(|e| e.key.as_deref() == Some("renombrar"));
        assert_eq!(hay.count(), rt.state.conversaciones.lista.len(), "{ancho}");
        let [x, y, w, h] = super::donde(&rt, "renombrar");
        super::pulsar_en(&mut rt, x + w / 2.0, y + h / 2.0);
        asentar(&mut rt);
        assert!(con_clave(&rt, "nombre-conversacion").is_some(), "{ancho}");
    }
}

/// Seguidas y con su fecha, la de ayer se encontraba echando cuentas.
#[test]
fn las_conversaciones_van_por_dias() {
    let tramos = [
        t!("Hoy"),
        t!("Ayer"),
        t!("Los últimos 7 días"),
        t!("Los últimos 30 días"),
        t!("Más antiguas"),
    ];
    let hay = |rt: &Runtime<State>| -> Vec<String> {
        let textos = textos(rt).into_iter();
        textos.filter(|t| tramos.contains(&t.as_str())).collect()
    };
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("conversaciones", ancho);
        // Sin rótulo para el tramo en que no hay ninguna.
        assert_eq!(hay(&rt), [tramos[0], tramos[1], tramos[3], tramos[4]]);
        rt.update(|s, _| s.conversaciones.filtro = rune::TextEdit::new("mudas"));
        asentar(&mut rt);
        assert_eq!(hay(&rt), [tramos[3]], "{ancho}: buscando, solo el suyo");
    }
}

/// Con los rótulos de los días, la lista baja más y la última se leía encima de la ola.
#[test]
fn la_lista_de_conversaciones_no_se_lee_entre_la_ola() {
    use crate::vista::marea::Mar;
    for ancho in [1120.0, 390.0] {
        let rt = escena("conversaciones", ancho);
        assert_eq!(crate::vista::mar(&rt.state), Some(Mar::Remanso), "{ancho}");
        // Sin ninguna, la ola la preside como siempre.
        let rt = escena("conversaciones-vacia", ancho);
        assert_ne!(crate::vista::mar(&rt.state), Some(Mar::Remanso), "{ancho}");
    }
}

/// Al decir siempre «descargar», «bajar» y «bajada» dejaron de encontrar nada en Ajustes. Y «servidores», las herramientas
/// del asistente, que hablan de un servidor.
#[test]
fn en_ajustes_se_encuentra_con_las_palabras_de_cada_uno() {
    use undaload_idioma::Idioma;
    for idioma in [Idioma::Espanol, Idioma::Ingles, Idioma::Chino] {
        undaload_idioma::con(idioma, || {
            for escrito in ["bajar", "bajada", "descargar", "download", "下载"] {
                let mut rt = escena("ajustes", 1120.0);
                rt.state.selectores.filtro = rune::TextEdit::new(escrito);
                asentar(&mut rt);
                assert!(
                    !rt.state.selectores.nada_hallado.get(),
                    "{idioma:?}: {escrito}"
                );
            }
        });
    }
    for ancho in [1120.0, 390.0] {
        let rt = escena("asistente-servidores", ancho);
        assert!(con_clave(&rt, "mcp-a").is_some(), "{ancho}");
    }
}

/// En estrecho, los botones de una propuesta bajaban de línea a la izquierda, y en la tarjeta de instalar el «no» se quedaba
/// en un renglón y el «sí» en otro.
#[test]
fn el_no_y_el_si_van_juntos_y_a_la_derecha() {
    for ancho in [1120.0, 390.0] {
        for (nombre, tarjeta, no, si) in [
            (
                "asistente-propone",
                "propuesta-accion-",
                "descartar-",
                "aceptar-",
            ),
            (
                "asistente-paquete",
                "encargo-",
                "encargo-parar-",
                "encargo-guiar-",
            ),
            (
                "asistente-paquete-permiso",
                "encargo-",
                "encargo-parar-",
                "encargo-permiso-",
            ),
            (
                "asistente-paquete-negado",
                "encargo-",
                "encargo-parar-",
                "encargo-permiso-",
            ),
        ] {
            let rt = escena(nombre, ancho);
            let con = |principio: &str| {
                let hay = rt.elements();
                let suyo = hay.iter().rfind(|e| {
                    let clave = e.key.as_deref().unwrap_or("");
                    clave
                        .strip_prefix(principio)
                        .is_some_and(|n| n.parse::<u64>().is_ok())
                });
                suyo.unwrap_or_else(|| panic!("{nombre}: no está «{principio}»"))
                    .rect
            };
            let (caja, no, si) = (con(tarjeta), con(no), con(si));
            assert!(
                (no[1] - si[1]).abs() < 1.0,
                "{nombre} a {ancho}: en el mismo renglón"
            );
            let sobra = caja[0] + caja[2] - (si[0] + si[2]);
            assert!(
                (0.0..=20.0).contains(&sobra),
                "{nombre} a {ancho}: sobran {sobra}"
            );
        }
    }
}

/// Lo que ha llegado entero y no se lee no cambia por abrirlo otra vez: lo primero es arreglarlo y, si no tiene arreglo,
/// buscar otra copia. Si aún está llegando, reintentar.
#[test]
fn un_archivo_danado_se_arregla_o_se_busca_otro() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("reproductor-fallo", ancho);
        assert!(
            con_clave(&rt, "arreglar-video").is_some() && con_clave(&rt, "otra-copia").is_some()
        );
        assert!(con_clave(&rt, "reintentar-video").is_none());
        rt.update(|s, _| s.viendo.as_mut().expect("sigue").archivos[0].bajado /= 2);
        asentar(&mut rt);
        assert!(con_clave(&rt, "otra-copia").is_none());
        assert!(con_clave(&rt, "arreglar-video").is_none());
        assert!(con_clave(&rt, "reintentar-video").is_some());

        let mut rt = escena("reproductor-arreglando", ancho);
        assert!(se_lee(&rt, "Arreglándolo · 42 %") && con_clave(&rt, "otra-copia").is_none());
        rt.click("dejar-de-arreglar");
        asentar(&mut rt);
        assert!(
            con_clave(&rt, "arreglar-video").is_some(),
            "se puede volver a pedir"
        );

        let rt = escena("reproductor-sin-arreglo", ancho);
        assert!(se_lee(&rt, "está cortado") && con_clave(&rt, "otra-copia").is_some());
        for sobra in ["arreglar-video", "reintentar-video"] {
            assert!(con_clave(&rt, sobra).is_none(), "daría lo mismo: {sobra}");
        }
    }
    let mut rt = escena("reproductor-fallo", 1120.0);
    rt.click("otra-copia");
    asentar(&mut rt);
    assert!(rt.state.viendo.is_none() && rt.state.pantalla == Pantalla::Buscar);
}

/// En inglés, a 390, la frase llegaba hasta debajo del botón.
#[test]
fn lo_de_encargarse_de_todo_no_pisa_su_boton() {
    use undaload_idioma::Idioma;
    for idioma in [Idioma::Espanol, Idioma::Ingles, Idioma::Chino] {
        undaload_idioma::con(idioma, || {
            let rt = escena("asistente-encargado", 390.0);
            let [boton, ..] = super::donde(&rt, "quitar-encargado");
            let [x, _, ancho, _] = super::donde(&rt, "me-encargo");
            assert!(x + ancho <= boton, "{idioma:?}: {} y {boton}", x + ancho);
        });
    }
}

/// Era de una sola línea: de un mensaje largo solo se veía el final, y no se podía repasar antes de mandarlo.
#[test]
fn lo_que_se_le_escribe_al_asistente_se_ve_entero() {
    use rune::{Key, KeyEvent, Mods};
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente", ancho);
        let alto = |rt: &Runtime<State>| super::donde(rt, "caja-redactor")[3];
        let vacio = alto(&rt);
        let escribir = |rt: &mut Runtime<State>, texto: &str| {
            let texto = texto.to_owned();
            rt.update(move |s, _| s.borrador = rune::TextEdit::new(&texto));
            asentar(rt);
        };
        escribir(&mut rt, "Un juego");
        assert!(
            (alto(&rt) - vacio).abs() < 0.5,
            "{ancho}: una línea mide igual"
        );
        // Lo que manda en su altura es el botón, y el texto va en su mitad.
        let (campo, boton, fila) = (
            super::donde(&rt, "borrador"),
            super::donde(&rt, "enviar"),
            super::donde(&rt, "lo-que-se-escribe"),
        );
        assert!((fila[3] - boton[3]).abs() < 0.5, "{ancho}: {fila:?}");
        let medio = |[_, y, _, alto]: [f32; 4]| y + alto / 2.0;
        assert!((medio(campo) - medio(boton)).abs() < 0.5, "{ancho}");
        escribir(&mut rt, &"una frase que no cabe en un renglón ".repeat(6));
        let largo = alto(&rt);
        assert!(largo > vacio + 15.0, "{ancho}: {largo} y {vacio}");
        // El botón se queda abajo, junto a la última línea.
        let (caja, enviar) = (
            super::donde(&rt, "caja-redactor"),
            super::donde(&rt, "enviar"),
        );
        assert!(
            caja[1] + caja[3] - (enviar[1] + enviar[3]) < 16.0,
            "{ancho}"
        );
        escribir(&mut rt, &"una frase que no cabe en un renglón ".repeat(80));
        assert!(
            alto(&rt) < vacio + 130.0,
            "{ancho}: no se come la conversación"
        );
        // Mayúsculas e Intro, otra línea; Intro, se manda.
        escribir(&mut rt, "Hola");
        rt.click("borrador");
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        asentar(&mut rt);
        assert_eq!(rt.state.borrador.text.matches('\n').count(), 1, "{ancho}");
        rt.key(KeyEvent::from(Key::Enter));
        asentar(&mut rt);
        assert!(
            rt.state.borrador.text.is_empty(),
            "{ancho}: no se ha mandado"
        );
    }
}

/// Con varias propuestas se quedaba abierta por el final: ni lo que se pidió ni el título de la primera se veían.
#[test]
fn con_varias_propuestas_se_ve_lo_que_se_pidio_y_la_primera() {
    use crate::runtime::poll;
    for (ancho, alto) in [(1512.0, 945.0), (1120.0, 740.0), (390.0, 780.0)] {
        // Abierta ya contestada, y llegando las propuestas mientras se mira.
        for a_la_vista in [false, true] {
            let hecha = |s: &mut State| {
                let escena = crate::escenas::ESCENAS
                    .iter()
                    .find(|(n, _)| *n == "asistente-consejo");
                escena.expect("está").1(s);
            };
            let mut rt = rune::App::new(crate::app_spec_aislada())
                .headless_runtime((ancho, alto), rune::Env::new(true, 1.0));
            hecha(&mut rt.state);
            // Como la app: primero se pinta y luego se mira qué hay que enseñar.
            rt.frame(0.0);
            if a_la_vista {
                let contestada = rt.state.mensajes[1].clone();
                rt.state.mensajes[1].consejo = None;
                rt.state.mensajes[1].opciones.clear();
                asentar(&mut rt);
                rt.update(move |s, _| {
                    s.mensajes[1] = contestada;
                    s.mensajes.tocar(1);
                });
            }
            rt.update(|s, tx| {
                poll(s, 0.0, tx);
            });
            // Sin `asentar`: lleva también la charla a su final, y en la app nadie lo hace.
            for _ in 0..30 {
                rt.frame(0.05);
            }
            let pedido = format!("mensaje-{}-0", rt.state.mensajes.vuelta());
            let caja = super::donde(&rt, "charla");
            let (pedido, primera) = (super::donde(&rt, &pedido), super::donde(&rt, "consejo-1-0"));
            let que = format!("{ancho}, a la vista {a_la_vista}");
            assert!(
                pedido[1] >= caja[1] - 0.5,
                "{que}: lo pedido, en {}",
                pedido[1]
            );
            let titulo = primera[1] + 32.0;
            assert!(titulo < caja[1] + caja[3], "{que}: el título, en {titulo}");
        }
    }
}

/// Con la conversación al final, lo último se lee y se pulsa entero: ni se desvanece ni lo tapa lo que dice Undine, que
/// con la letra grande sube mucho.
#[test]
fn al_final_de_la_conversacion_se_lee_y_se_pulsa_lo_ultimo() {
    for (ancho, alto) in [
        (1512.0, 1300.0),
        (1512.0, 945.0),
        (1120.0, 740.0),
        (390.0, 780.0),
    ] {
        for letra in [1.0, 1.6] {
            let mut rt = rune::App::new(crate::app_spec_aislada())
                .headless_runtime((ancho, alto), rune::Env::new(true, 1.0));
            let escena = crate::escenas::ESCENAS
                .iter()
                .find(|(n, _)| *n == "asistente-consejo");
            escena.expect("está").1(&mut rt.state);
            rt.state
                .undine
                .fijar_ocurrencia("El maquinista de la General - edición restaurada");
            rt.set_system_text_scale(letra);
            asentar(&mut rt);
            rt.update(|_, tx| tx.scroll_to_bottom("charla"));
            for _ in 0..30 {
                rt.frame(0.05);
            }
            let que = format!("{ancho} × {alto}, con la letra a {letra}");
            let hay = rt.elements();
            let con = |clave: &str| hay.iter().find(|e| e.key.as_deref() == Some(clave));
            let charla = con("charla").expect("la conversación").rect;
            // Lo que se desvanece es una veinteava parte.
            let nitido = charla[1] + charla[3] * 0.95;
            let dice = con("undine-dice").map(|e| e.rect);
            let ultimas: Vec<_> = hay
                .iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("opcion-")))
                .collect();
            assert!(!ultimas.is_empty(), "{que}");
            for e in ultimas {
                let [x, y, w, h] = e.rect;
                assert!(y + h <= nitido, "{que}: acaba en {} de {nitido}", y + h);
                if let Some([dx, dy, dw, dh]) = dice {
                    let pisa = x < dx + dw && dx < x + w && y < dy + dh && dy < y + h;
                    assert!(!pisa, "{que}: {:?} y lo que dice, {dice:?}", e.rect);
                }
            }
        }
    }
}

/// Con algo por leer debajo, Undine se mete en el agua y se ve entera la propuesta que tapaba. Vuelve al llegar al final,
/// no con cada toque de rueda, y lo que se lee no se mueve. Trabajando no se va, y con sitio al lado tampoco.
#[test]
fn undine_se_aparta_mientras_queda_algo_por_leer() {
    /// Desde cero con cada ventana, que también late con el suyo: si va por delante, lo que se acaba de mover parece viejo.
    struct Reloj(f64);
    impl Reloj {
        fn pasa(&mut self, rt: &mut Runtime<State>, segundos: f64) {
            for _ in 0..(segundos / 0.05).round() as usize {
                self.0 += 0.05;
                let t = self.0;
                rt.update(|s, tx| {
                    crate::vista::undine::latir(s, t, true, false, tx);
                });
                rt.frame(0.05);
            }
        }
    }
    let abrir = |ancho: f32, alto: f32| {
        let mut rt = rune::App::new(crate::app_spec_aislada())
            .headless_runtime((ancho, alto), rune::Env::new(true, 1.0));
        let escena = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "asistente-consejo");
        escena.expect("está").1(&mut rt.state);
        rt.frame(0.0);
        rt.update(|_, tx| {
            tx.release_stick_bottom("charla");
            tx.scroll_to_instant("charla", 0.0, 0.0);
        });
        rt
    };
    let abajo = |[_, y, _, h]: [f32; 4]| y + h;
    let mut rt = abrir(1120.0, 740.0);
    let mut reloj = Reloj(0.0);
    reloj.pasa(&mut rt, 3.0);
    assert!(rt.state.undine.sumergida());
    let charla = super::donde(&rt, "charla");
    let nitido = charla[1] + charla[3] * 0.95;
    let boton = super::donde(&rt, "consejo-1-2-bajar");
    assert!(abajo(boton) < nitido, "{boton:?} y {charla:?}");
    let caja = super::donde(&rt, "caja-redactor");
    assert!(abajo(charla) <= caja[1] + 0.5, "{charla:?} y {caja:?}");
    // Bajando a toques no asoma; al pararse en el final, sale, y lo último no se mueve.
    for _ in 0..8 {
        rt.wheel(600.0, 300.0, -40.0);
        reloj.pasa(&mut rt, 0.1);
        assert!(rt.state.undine.sumergida(), "a mitad de la rueda");
    }
    rt.update(|_, tx| tx.scroll_to_instant("charla", 0.0, 99_999.0));
    reloj.pasa(&mut rt, 0.15);
    assert!(rt.state.undine.sumergida(), "espera a que se pare");
    let ultima = super::donde(&rt, "opcion-1-2");
    reloj.pasa(&mut rt, 3.0);
    assert!(!rt.state.undine.sumergida(), "en el final, vuelve");
    let luego = super::donde(&rt, "opcion-1-2");
    assert!((ultima[1] - luego[1]).abs() < 1.0, "{ultima:?} {luego:?}");
    assert!(abajo(luego) <= super::donde(&rt, "undine-se-asoma")[1]);
    // Trabajando se queda, aunque quede algo debajo.
    let mut rt = abrir(1120.0, 740.0);
    rt.update(|s, _| s.pensando = true);
    Reloj(0.0).pasa(&mut rt, 3.0);
    assert!(!rt.state.undine.sumergida(), "trabajando");
    // Con sitio a su lado no tapa nada.
    let mut rt = abrir(1512.0, 945.0);
    Reloj(0.0).pasa(&mut rt, 3.0);
    assert!(!rt.state.undine.sumergida(), "a lo ancho");
    assert!(con_clave(&rt, "undine-al-lado").is_some());
}

/// Al contestar sale del agua hasta la cintura y más grande, sin tapar lo que se lee. Al callarse vuelve a su tamaño, y lo
/// que se estaba leyendo no se mueve.
#[test]
fn undine_se_levanta_para_hablar_y_no_tapa_nada() {
    for (ancho, alto) in [(1120.0, 740.0), (390.0, 844.0), (1512.0, 945.0)] {
        for nombre in ["undine-contesta", "undine-contesta-largo"] {
            let que = format!("{nombre} a {ancho}");
            let mut rt = rune::App::new(crate::app_spec_aislada())
                .headless_runtime((ancho, alto), rune::Env::new(true, 1.0));
            let escena = crate::escenas::ESCENAS.iter().find(|(n, _)| *n == nombre);
            escena.expect("está").1(&mut rt.state);
            rt.frame(0.0);
            // Sin compilar no se mueve, y aquí nadie lo compila.
            rt.set_shader_status(&crate::vista::undine::UNDINE, rune::ShaderStatus::Ready);
            let mut ahora = 0.0;
            let mut pasa = |rt: &mut Runtime<State>, segundos: f64| {
                for _ in 0..(segundos * 60.0) as usize {
                    ahora += 1.0 / 60.0;
                    let t = ahora;
                    rt.update(|s, tx| {
                        crate::vista::undine::texto_al_dia(s, t, true, false);
                        crate::vista::undine::latir(s, t, true, false, tx);
                    });
                    rt.frame(1.0 / 60.0);
                }
            };
            pasa(&mut rt, 1.5);
            let ella = super::donde(&rt, "undine");
            let minima = if ancho > 1500.0 { 125.0 } else { 150.0 };
            assert!(ella[3] >= minima, "{que}: {ella:?}");
            let caja = super::donde(&rt, "caja-redactor");
            let charla = super::donde(&rt, "charla");
            if ancho < 1500.0 {
                // El cuadro de escribir le tapa como mucho el agua, y la conversación acaba encima de ella.
                assert!(
                    caja[1] >= ella[1] + ella[3] * 0.86,
                    "{que}: {ella:?} y {caja:?}"
                );
                assert!(
                    charla[1] + charla[3] <= ella[1] + 1.0,
                    "{que}: {ella:?} y {charla:?}"
                );
            } else {
                assert!(
                    ella[0] + ella[2] <= super::donde(&rt, "mensaje-0-3")[0],
                    "{que}"
                );
            }
            // La que pregunta espera la respuesta en pie; con la otra se ve volver.
            pasa(&mut rt, 22.0);
            let luego = super::donde(&rt, "undine");
            assert!(luego[3] < ella[3], "{que}: vuelve a su sitio, {luego:?}");
            if ancho < 1500.0 {
                assert_eq!(
                    super::donde(&rt, "charla")[3],
                    charla[3],
                    "{que}: se mueve lo leído"
                );
            }
        }
    }
}

/// El sitio que dejaba Undine pasaba a la conversación de una vez: un renglón entero salía de golpe.
#[test]
fn lo_que_tapaba_undine_va_saliendo_segun_se_aparta() {
    let mut rt = rune::App::new(crate::app_spec_aislada())
        .headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
    let escena = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "asistente-consejo");
    escena.expect("está").1(&mut rt.state);
    rt.frame(0.0);
    let mut ahora = 0.0;
    let mut pasa = |rt: &mut Runtime<State>, veces: usize| {
        let mut altos = Vec::new();
        for _ in 0..veces {
            ahora += 1.0 / 60.0;
            let t = ahora;
            rt.update(|s, tx| {
                crate::vista::undine::latir(s, t, true, false, tx);
            });
            rt.frame(1.0 / 60.0);
            altos.push(super::donde(rt, "charla")[3]);
        }
        altos
    };
    rt.update(|_, tx| tx.scroll_to_instant("charla", 0.0, 99_999.0));
    let fuera = pasa(&mut rt, 120);
    assert!(!rt.state.undine.sumergida());
    for (adonde, dentro) in [(0.0, true), (99_999.0, false)] {
        let antes = super::donde(&rt, "charla")[3];
        rt.update(|_, tx| {
            tx.release_stick_bottom("charla");
            tx.scroll_to_instant("charla", 0.0, adonde);
        });
        let altos = pasa(&mut rt, 120);
        assert_eq!(rt.state.undine.sumergida(), dentro);
        let cambia = (altos[119] - antes).abs();
        assert!((60.0..70.0).contains(&cambia), "{antes} a {}", altos[119]);
        let desde = std::iter::once(&antes).chain(&altos);
        let salto = desde.zip(&altos).map(|(a, b)| (b - a).abs());
        let salto = salto.fold(0.0, f32::max);
        assert!(salto < 16.0, "dentro {dentro}: de golpe, {salto}");
    }
    assert_eq!(super::donde(&rt, "charla")[3], fuera[119]);
}

/// La lista abierta de lo que se acepta no lleva pegado lo que se dice debajo.
#[test]
fn lo_de_debajo_de_la_lista_entera_no_va_pegado() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("asistente-encargado-lista", ancho);
        let hay = rt.elements();
        let lista = hay
            .iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("lista-entera-"))
            })
            .expect("está abierta");
        let debajo = hay
            .iter()
            .find(|e| {
                let suyo = e.text.as_deref();
                suyo.is_some_and(|t| t.starts_with("macOS te pedirá permiso"))
            })
            .expect("lo dice");
        let aire = debajo.rect[1] - (lista.rect[1] + lista.rect[3]);
        assert!(aire >= 8.0, "{ancho}: {aire}");
    }
}

/// En privado, a 390, la cabecera decía «Asist…».
#[test]
fn en_privado_el_nombre_del_sitio_cabe_entero() {
    let mut rt = escena("asistente-privado", 390.0);
    let [x, _, ancho, _] = super::donde(&rt, "ver-conversaciones");
    assert!(ancho <= 48.0, "solo su dibujo: {ancho}");
    let suyo = rt.elements().into_iter().find(|e| e.role == "heading");
    let [de, _, mide, _] = suyo.expect("tiene título").rect;
    assert!(de + mide < x && mide > 72.0, "«Asistente» entero: {mide}");
    // Sin empezar no hay título con el que no quepa: sigue escrito.
    rt.update(|s, _| s.mensajes.truncate(0));
    asentar(&mut rt);
    assert!(super::donde(&rt, "ver-conversaciones")[2] > 48.0);
    rt.click("ver-conversaciones");
    assert!(rt.state.conversaciones.a_la_vista);
}

/// Con el lateral en su mínimo o la letra grande no cabe: se dice entera al señalarla y a VoiceOver, sin mover el pie.
#[test]
fn si_la_busqueda_privada_no_cabe_en_el_lateral_se_dice_entera_al_senalarla() {
    let entera = "Reconectando en privado";
    for (ancho, letra) in [(196.0, 1.0), (232.0, 1.6), (300.0, 1.0)] {
        let mut rt = escena("ajustes-privada-volviendo", 1512.0);
        rt.state.lateral.set_width(ancho);
        rt.set_system_text_scale(letra);
        asentar(&mut rt);
        let linea = con_clave(&rt, "privada").expect("está");
        let debajo = donde(&rt, "conexion");
        assert_eq!(
            linea.label.as_deref(),
            Some(entera),
            "a {ancho} por {letra}"
        );
        let escrito = rt
            .elements()
            .into_iter()
            .find(|e| e.text.is_some() && e.path.contains("/privada/"))
            .expect("se lee");
        let [x, y, w, h] = escrito.rect;
        rt.pointer_move(x + w * 0.5, y + h * 0.5);
        for _ in 0..40 {
            rt.frame(0.05);
        }
        let ayuda = rt.help_tooltip().map(|(que, _)| que.to_owned());
        let cabe = ancho > 232.0;
        assert_eq!(escrito.text_cut, !cabe, "a {ancho} por {letra}");
        assert_eq!(ayuda.as_deref(), (!cabe).then_some(entera));
        assert_eq!(donde(&rt, "conexion"), debajo, "nada se mueve");
    }
}

/// «Volver a probar» no decía nada hasta que Tor contaba algo, y las líneas del lateral no se notaban con Privacidad delante.
#[test]
fn con_tor_caido_se_contesta_en_cuanto_se_pulsa() {
    use undaload_sources::EstadoTor;
    let en_la_fila = "interruptor-Búsqueda privada";
    for (escena_, foco) in [
        ("ajustes-privada-sin-tor", "volver-a-probar-tor"),
        ("ajustes-privada-volviendo", en_la_fila),
    ] {
        let mut rt = escena(escena_, 1120.0);
        rt.click("privada");
        asentar(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(foco), "{escena_}");
    }
    let mut rt = escena("ajustes-privada-sin-tor", 1120.0);
    assert!(se_lee(&rt, "Tor no está"));
    rt.click("volver-a-probar-tor");
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Tor no está"));
    assert!(matches!(
        rt.state.tor,
        EstadoTor::Volviendo | EstadoTor::Conectando(_)
    ));
    assert_eq!(rt.presented_focus_key(), Some(en_la_fila));
    let mut rt = escena("si-tor-falla-ajustes", 1120.0);
    assert!(se_lee(&rt, "vas por tu conexión normal"));
    rt.click("ajustes-esperar-a-tor");
    asentar(&mut rt);
    assert!(se_lee(&rt, "Tor no responde y se le espera") && !se_lee(&rt, "vas por tu"));
    assert_eq!(rt.presented_focus_key(), Some("volver-a-probar-tor"));
}

/// «Volviendo a conectar en privado» se cortaba en el lateral, también con toda la ventana.
#[test]
fn en_el_lateral_se_lee_entero_como_va_la_busqueda_privada() {
    use undaload_sources::EstadoTor;
    for tor in [
        EstadoTor::Lista,
        EstadoTor::Conectando(100),
        EstadoTor::Volviendo,
        EstadoTor::Fallo("no hay conexión".to_owned()),
    ] {
        let mut rt = escena("ajustes-privada-volviendo", 1512.0);
        rt.update(|s, _| s.tor = tor.clone());
        asentar(&mut rt);
        let [x, y, ancho, alto] = donde(&rt, "privada");
        let cortados: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.text_cut && e.rect[0] >= x && e.rect[0] < x + ancho)
            .filter(|e| e.rect[1] >= y && e.rect[1] < y + alto)
            .filter_map(|e| e.text)
            .collect();
        assert!(cortados.is_empty(), "{tor:?}: {cortados:?}");
    }
}

#[test]
fn lo_del_router_no_se_dice_dos_veces() {
    let mut rt = escena("asistente-puertos", 1120.0);
    assert!(boton_con(&rt, "Ver cómo abrirlos") && !boton_con(&rt, "Ver cómo arreglarlo"));
    // Si no se ha hablado de ello, avisa.
    for i in 0..rt.state.mensajes.len() {
        rt.state.mensajes[i].guia = false;
    }
    assert!(crate::avisos::actual(&rt.state).is_some());
}

/// Un fallo no deja un hueco negro ni promete lo que ya no va a pasar.
#[test]
fn un_fallo_del_reproductor_lleva_el_mar_y_no_promete_nada() {
    for cual in ["reproductor-fallo", "reproductor-web-fallo"] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(cual, ancho);
            assert!(crate::vista::mar(&rt.state).is_some(), "{cual} a {ancho}");
            assert!(!se_lee(&rt, "Se analizará") && !se_lee(&rt, "Se ve sin"));
        }
    }
}

/// La hora de lo que señala el puntero no se monta en el borde de los controles.
#[test]
fn la_hora_de_la_vista_previa_flota_encima_de_los_controles() {
    for cual in ["reproductor-previa", "reproductor-previa-tiempo"] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(cual, ancho);
            let [_, y, _, alto] = donde(&rt, "previa-hora");
            let [_, panel, ..] = donde(&rt, "controles");
            assert!(
                y + alto <= panel,
                "{cual} a {ancho}: {} y {panel}",
                y + alto
            );
        }
    }
}

/// Unos enlaces arrastrados hasta la ventana quedan en el cuadro de añadir, como al pegarlos. Otro texto, nada.
#[test]
fn unos_enlaces_soltados_en_la_ventana_se_anaden() {
    let mut rt = escena("descargas", 1120.0);
    let donde = Some((500.0, 400.0));
    let mut soltar = |texto: &str| {
        rt.drag_text(donde);
        asentar(&mut rt);
        rt.drop_text(texto, donde);
        asentar(&mut rt);
        match &rt.state.dialogo {
            Some(crate::state::Dialogo::Anadir { texto, .. }) => Some(texto.text.clone()),
            _ => None,
        }
    };
    assert_eq!(soltar("una frase cualquiera"), None);
    let dos = "https://a.example/uno.zip\nhttps://a.example/dos.zip";
    assert_eq!(soltar(dos).as_deref(), Some(dos));
}

/// Debajo de una hoja corta hay agua, y se mueve.
#[test]
fn una_hoja_corta_no_deja_media_ventana_vacia() {
    for cual in ["paquete-sin-app", "lectura-desconocido"] {
        let rt = escena(cual, 1120.0);
        assert!(crate::vista::con_agua_al_pie(&rt.state), "{cual}: no cabe");
        assert!(crate::vista::mar(&rt.state).is_some(), "{cual}: quieta");
    }
}

#[test]
fn lo_tecnico_no_aparta_el_boton_de_la_portada() {
    let rt = escena("cine-tecnica", 1120.0);
    let alto = |clave: &str| rt.find(clave).unwrap_or_else(|| panic!("{clave}")).1;
    assert!(alto("ficha-principal") < alto("tecnica"));
}

/// Donde solo cabe una página no se ofrecen dos, ni se dan por elegidas.
#[test]
fn en_estrecho_el_libro_no_ofrece_dos_paginas() {
    let ofrece = |ancho| {
        let dichos = textos(&escena("libro-letra", ancho));
        ["Dos", "Una"].map(|que| dichos.iter().any(|t| t == que))
    };
    assert_eq!(ofrece(1120.0), [true, true]);
    assert_eq!(ofrece(390.0), [false, true]);
}

#[test]
fn en_estrecho_la_pagina_se_lee_entera() {
    let rt = escena("visor-comic", 390.0);
    assert!(se_lee(&rt, "14–15 de 48") && !se_lee(&rt, "Páginas 14"));
    assert!(!se_lee(&escena("visor-imagen", 390.0), "3200 × "));
    assert!(se_lee(&escena("visor-imagen", 1120.0), "3200 × "));
}

/// Con la luz y el color no se recorta: las asas no están encima de lo que se mira.
#[test]
fn cambiando_la_luz_no_hay_asas_de_recorte() {
    let asas = |cual: &str| {
        let rt = escena(cual, 1120.0);
        let hay = rt.elements().into_iter();
        hay.filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("asa-")))
            .count()
    };
    assert_eq!(asas("visor-imagen-color"), 0);
    assert_eq!(asas("visor-imagen-recortar"), 9);
}

/// Una fuente que pide esperar contesta sola en un rato: no se cuenta como caída, y las que fallan de verdad sí.
#[test]
fn la_que_pide_esperar_no_alarma_en_los_resultados() {
    let mut rt = escena("resultados", 1120.0);
    let poner = |rt: &mut Runtime<State>, motivo: &str| {
        let b = rt.state.busqueda.as_mut().expect("busca");
        for (_, r) in &mut b.fuentes {
            if matches!(r, Respuesta::Fallo(_)) {
                *r = Respuesta::Fallo(motivo.to_owned());
            }
        }
        asentar(rt);
    };
    poner(&mut rt, crate::consultor::CAIDA);
    assert!(se_lee(&rt, "no respondió"), "{:?}", textos(&rt));
    poner(&mut rt, "Ahora mismo no da abasto; vuelve en 45 s");
    assert!(!se_lee(&rt, "no respondió"), "{:?}", textos(&rt));
}

/// Con una o dos se dice cuáles; con más, cuántas.
#[test]
fn de_una_fuente_se_lee_lo_que_hay_si_cabe_y_si_no_solo_su_nombre() {
    let rt = escena("fuentes", 1120.0);
    let elementos = rt.elements();
    let en_medio = |r: [f32; 4]| r[1] + r[3] / 2.0;
    // Lo que no cabe pasa al renglón de debajo, que está tapado.
    let se_ve = |fuente: &str, detalle: &str| {
        let fila = donde(&rt, &format!("fuente-{fuente}{detalle}"));
        let suyo = elementos
            .iter()
            .find(|e| e.text.as_deref() == Some(detalle))
            .expect("está escrito");
        (en_medio(suyo.rect) - en_medio(fila)).abs() < 2.0
    };
    assert!(se_ve("MAME", " · juegos autorizados"));
    assert!(!se_ve("Homebrew Hub", " · juegos GB, GBC, GBA y NES"));
}

#[test]
fn las_que_faltan_por_contestar_se_dicen_por_su_nombre() {
    let mut rt = escena("resultados", 1120.0);
    let esperar = |rt: &mut Runtime<State>, cuantas: usize| -> Vec<&'static str> {
        let b = rt.state.busqueda.as_mut().expect("busca");
        for (_, r) in &mut b.fuentes {
            *r = Respuesta::Lista(1);
        }
        let suyas = b.fuentes.iter_mut().take(cuantas).map(|(k, r)| {
            *r = Respuesta::Esperando;
            k.nombre()
        });
        let suyas = suyas.collect();
        asentar(rt);
        suyas
    };
    let una = esperar(&mut rt, 1);
    let falta = format!("falta {}", una[0]);
    assert!(se_lee(&rt, &falta), "{falta}: {:?}", textos(&rt));
    let dos = esperar(&mut rt, 2);
    assert!(se_lee(&rt, &format!("faltan {}", dos[0])));
    esperar(&mut rt, 3);
    assert!(se_lee(&rt, "faltan 3 por responder"), "{:?}", textos(&rt));
}

/// Las casillas de la copia quedaban al final de la lista, tapadas, y no se sabía que había algo que elegir.
#[test]
fn lo_que_se_elige_al_guardar_una_copia_asoma_sin_bajar() {
    for ancho in [1120.0, 390.0] {
        let piezas = escena("guardar-copia", ancho).elements();
        for casilla in ["con-conversaciones", "con-privados", "con-adultos"] {
            let suya = piezas.iter().find(|e| e.key.as_deref() == Some(casilla));
            let asoma = suya.map_or(0.0, |e| e.visible[3]);
            assert!(asoma >= 20.0, "{ancho} {casilla}: {asoma}");
        }
    }
}

#[test]
fn las_copias_de_antes_se_encuentran_en_ajustes() {
    for ancho in [1120.0, 390.0] {
        let piezas = escena("ajustes-copias-de-antes", ancho).elements();
        let verlas = piezas
            .iter()
            .find(|e| e.key.as_deref() == Some("copias-de-antes"));
        assert!(verlas.is_some_and(|e| e.visible[3] >= 20.0), "{ancho}");
    }
}

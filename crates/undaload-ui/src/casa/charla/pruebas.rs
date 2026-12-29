//! Lo que un móvil puede leer y pedir de la conversación, y lo que no.

use undaload_brain::acciones::Faena;
use undaload_engines::store::{Descarga, Elemento};
use undaload_engines::{EngineKind, EstadoDescarga};

use super::*;
use crate::runtime::Entorno;
use crate::state::Propuesta;

fn escena(cual: &str) -> State {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    let suya = crate::escenas::ESCENAS.iter().find(|e| e.0 == cual);
    (suya.expect("la escena").1)(&mut s);
    s
}

fn con_descarga() -> State {
    State {
        entorno: Entorno::aislado(),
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

fn mensajes(s: &mut State) -> Vec<Value> {
    let v: Value = serde_json::from_str(&contar(s)).expect("JSON");
    v["mensajes"].as_array().expect("mensajes").clone()
}

fn dice(s: &mut State, texto: &str) -> Contesta {
    decir(s, texto, &mut Tx::default())
}

/// La clave del último botón con ese rótulo.
fn clave(s: &mut State, rotulo: &str) -> Option<String> {
    fn en(v: &Value, rotulo: &str) -> Option<String> {
        match v {
            Value::Array(todos) => todos.iter().rev().find_map(|v| en(v, rotulo)),
            Value::Object(o) if o.get("rotulo").is_some_and(|r| r == rotulo) => {
                o.get("clave")?.as_str().map(str::to_owned)
            }
            Value::Object(o) => o.values().find_map(|v| en(v, rotulo)),
            _ => None,
        }
    }
    let v: Value = serde_json::from_str(&contar(s)).expect("JSON");
    en(&v, rotulo)
}

fn pulsa(s: &mut State, clave: &str) -> Contesta {
    pulsar(s, clave, &mut Tx::default())
}

fn propone(s: &mut State, accion: Accion) {
    s.mensajes.push(Mensaje {
        propuesta: Some(Propuesta {
            accion,
            sobre: Some(("aa".into(), "Faena".into())),
            enlace: None,
            estado: EstadoPropuesta::Pendiente,
        }),
        ..Mensaje::nuevo(Rol::Asistente, "¿Lo hago?")
    });
}

fn estado(s: &State) -> EstadoPropuesta {
    let mut suyas = s.mensajes.iter().filter_map(|m| m.propuesta.as_ref());
    suyas.next_back().expect("propuesta").estado
}

const LIMITE: Accion = Accion::Limitar {
    bajada: Some(512),
    subida: None,
};

#[test]
fn se_acepta_pulsando_y_la_clave_vieja_ya_no_vale() {
    let mut s = con_descarga();
    propone(&mut s, LIMITE);
    let si = clave(&mut s, "Poner el límite").expect("se puede");
    pulsa(&mut s, &si).expect("se hace");
    assert_eq!(
        (estado(&s), s.preferencias.bajada_kib),
        (EstadoPropuesta::Aceptada, 512)
    );
    // Contestada, o con otra en su sitio, ya no es lo que se estaba leyendo.
    assert_eq!(pulsa(&mut s, &si), Err((*HA_CAMBIADO).to_owned()));
    propone(&mut s, LIMITE);
    let suya = clave(&mut s, "Poner el límite").expect("se puede");
    let ultimo = s.mensajes.len() - 1;
    if let Some(p) = &mut s.mensajes.get_mut(ultimo).expect("está").propuesta {
        p.accion = Accion::Limitar {
            bajada: Some(1),
            subida: None,
        };
    }
    assert_eq!(pulsa(&mut s, &suya), Err((*HA_CAMBIADO).to_owned()));
    assert_eq!(s.preferencias.bajada_kib, 512);
    for mala in ["", "0", "0000000000000000", "../../etc"] {
        assert!(pulsa(&mut s, mala).is_err(), "{mala}");
    }
}

/// Ni con su botón, que no existe, ni con un «sí» escrito.
#[test]
fn lo_delicado_se_contesta_en_el_mac() {
    let sobre = ("aa".to_owned(), "Faena".to_owned());
    for faenas in [
        vec![Faena::Papelera],
        vec![Faena::Instalar],
        vec![Faena::Abrir],
        vec![Faena::Descomprimir, Faena::Papelera],
    ] {
        let mut s = con_descarga();
        let pedidos: Vec<_> = faenas.iter().map(|f| (sobre.clone(), f.clone())).collect();
        let Ok(id) = encargo::proponer(&mut s, &pedidos) else {
            continue;
        };
        s.mensajes.push(Mensaje {
            encargo: Some(id),
            ..Mensaje::nuevo(Rol::Asistente, "¿Lo hago?")
        });
        let ultimo = mensajes(&mut s).pop().expect("hay");
        assert_eq!(ultimo["partes"][0]["mac"], *EN_EL_MAC, "{faenas:?}");
        let botones = ultimo["partes"][0]["botones"].as_array().expect("botones");
        assert_eq!(botones.len(), 1, "solo se puede decir que no: {faenas:?}");
        dice(&mut s, "sí").expect("lo dice");
        let e = s.encargos.iter().find(|e| e.id == id).expect("sigue");
        assert_eq!(e.estado, encargo::Estado::Propuesto, "{faenas:?}");
        let dicho = &s.mensajes.last().expect("contesta").texto;
        assert!(dicho.contains("en el Mac"), "{dicho}");
        // Decir que no, sí.
        s.mensajes.push(Mensaje {
            encargo: Some(id),
            ..Mensaje::nuevo(Rol::Asistente, "¿Lo hago?")
        });
        let no = clave(&mut s, "No").expect("no");
        pulsa(&mut s, &no).expect("se deja");
        let e = s.encargos.iter().find(|e| e.id == id);
        assert!(e.is_none_or(|e| e.estado == encargo::Estado::Descartado));
    }
}

#[test]
fn lo_que_abre_un_cuadro_toca_el_router_o_saca_algo_no_se_acepta_de_lejos() {
    for accion in [
        Accion::AbrirPuertos,
        Accion::ExplicarPuertos,
        Accion::Compartir,
        Accion::AbrirEnlace,
        Accion::TraerTorrents,
        Accion::Descarga(0, EnDescarga::Mover),
        Accion::Descarga(0, EnDescarga::OtroEnlace),
    ] {
        let mut s = con_descarga();
        propone(&mut s, accion.clone());
        assert!(
            clave(&mut s, asistente::verbo(&accion)).is_none(),
            "{accion:?}"
        );
        dice(&mut s, "sí").expect("lo dice");
        assert_eq!(estado(&s), EstadoPropuesta::Pendiente, "{accion:?}");
        assert!(s.dialogo.is_none(), "{accion:?}");
    }
}

#[test]
fn en_privado_no_se_lee_ni_se_pide_nada() {
    let mut s = con_descarga();
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "algo que no se cuenta"));
    propone(&mut s, LIMITE);
    let si = clave(&mut s, "Poner el límite").expect("se puede");
    s.preferencias.privada = true;
    let todo = contar(&mut s).to_string();
    assert!(
        !todo.contains("no se cuenta") && !todo.contains("Limitar"),
        "{todo}"
    );
    assert_eq!(dice(&mut s, "hola"), Err((*EN_PRIVADO).to_owned()));
    assert_eq!(pulsa(&mut s, &si), Err((*EN_PRIVADO).to_owned()));
    assert!(!pregunta(&s));
    assert_eq!(s.mensajes.len(), 2);
}

#[test]
fn lo_escondido_y_lo_de_adultos_no_se_nombra_ni_se_pulsa() {
    let mut s = con_descarga();
    let ficha = |id, nombre: &str, cambia: fn(&mut Elemento)| {
        let mut e = Elemento {
            id,
            ruta: format!("/nada/{nombre}").into(),
            ..Elemento::default()
        };
        cambia(&mut e);
        let l = crate::biblioteca::lectura::Lectura::de(&e.ruta, false, &[]);
        Ficha::nueva(e, l)
    };
    s.biblioteca.poner_fichas(Arc::new(vec![
        ficha(1, "La Tarde de Mayores.mp4", |e| e.adulto = Some(true)),
        ficha(2, "Regalo Sorpresa (2020).mp4", |e| e.privado = true),
        ficha(3, "Metropolis (1927).mp4", |_| {}),
    ]));
    for (rol, texto, se_lee) in [
        (Rol::Usuario, "pon metrópolis", true),
        (Rol::Asistente, "Pongo «Metropolis».", true),
        (Rol::Asistente, "Pongo «LA TARDE DE MAYORES».", false),
        (Rol::Usuario, "¿dónde está regalo sorpresa?", false),
        (Rol::Asistente, "Un regalo no es ninguna sorpresa.", true),
        (Rol::Usuario, "vídeos porno", false),
        (Rol::Asistente, "Esto he encontrado.", false),
        (Rol::Usuario, "gracias", true),
        (Rol::Asistente, "A ti.", true),
    ] {
        s.mensajes.push(Mensaje::nuevo(rol, texto));
        let ultimo = mensajes(&mut s).pop().expect("hay");
        assert_eq!(ultimo["texto"] == texto, se_lee, "{texto}: {ultimo}");
        assert_eq!(ultimo["tapado"].is_null(), se_lee, "{texto}");
    }
    // De algo que no se ve tampoco se ofrece el botón.
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "limita la tarde de mayores"));
    propone(&mut s, LIMITE);
    s.mensajes.last_mut().expect("está").texto = "¿Limito «La tarde de mayores»?".into();
    assert!(clave(&mut s, "Poner el límite").is_none());
    assert_eq!(
        dice(&mut s, "busca porno"),
        Err("Eso solo se puede pedir en el Mac".to_owned())
    );
}

/// «¿Dónde salía aquello?» contesta con el título de un archivo: si es de una carpeta que solo se ve aquí, en el móvil
/// tampoco se lee, ni al abrir la conversación otro día. Hablar de una película que se llame igual sí se puede.
#[test]
fn en_que_archivo_de_una_carpeta_solo_de_aqui_sale_algo_no_se_lee_en_el_movil() {
    let mut s = con_descarga();
    let ruta = std::path::PathBuf::from("/nada/Mis cosas/Metropolis (1927).mp4");
    let e = Elemento {
        id: 3,
        ruta: ruta.clone(),
        ..Elemento::default()
    };
    let l = crate::biblioteca::lectura::Lectura::de(&ruta, false, &[]);
    let f = Ficha::nueva(e, l);
    let titulo = crate::fuera::titulo_de(&f);
    s.biblioteca.poner_fichas(Arc::new(vec![f]));
    for texto in [
        format!("Sale en «{titulo}» (1:12)."),
        format!("Pongo «{titulo}»."),
        format!("Sale en «{titulo} y más» (1:12)."),
    ] {
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
    }
    let tapados = |s: &mut State| -> Vec<bool> {
        let suyos = mensajes(s);
        suyos.iter().map(|m| !m["tapado"].is_null()).collect()
    };
    assert_eq!(tapados(&mut s), [false; 3]);
    let carpeta = "/nada/Mis cosas".into();
    s.preferencias.biblioteca.solo_aqui.insert(carpeta);
    assert_eq!(tapados(&mut s), [true, false, false]);
}

/// Una conversación se queda en el idioma en que se tuvo. Al cambiarlo, lo que nombra esas carpetas sigue tapado.
#[test]
fn lo_de_una_carpeta_solo_de_aqui_sigue_tapado_al_cambiar_de_idioma() {
    use undaload_idioma::Idioma;
    let mut s = con_descarga();
    let ruta = std::path::PathBuf::from("/nada/Mis cosas/Metropolis (1927).mp4");
    let e = Elemento {
        id: 3,
        ruta: ruta.clone(),
        tamano: 9_000_000_000,
        ..Elemento::default()
    };
    let l = crate::biblioteca::lectura::Lectura::de(&ruta, false, &[]);
    let f = Ficha::nueva(e, l);
    let titulo = crate::fuera::titulo_de(&f).to_string();
    s.biblioteca.poner_fichas(Arc::new(vec![f]));
    s.biblioteca.cargada = true;
    let espacio = undaload_brain::biblioteca::EnBiblioteca::Espacio;
    for idioma in Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            let sale = tf!("Sale en «{}» ({}).", titulo, "1:12");
            let mas = tf!("Sale en «{}» ({}) y en {} más.", titulo, "1:12", 3);
            let ocupa = crate::biblioteca::pedir::hacer(&mut s, espacio);
            for dicho in [sale, mas, ocupa] {
                assert!(dicho.contains("etropolis"), "{dicho}");
                s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dicho));
            }
        });
    }
    let carpeta = "/nada/Mis cosas".into();
    s.preferencias.biblioteca.solo_aqui.insert(carpeta);
    for idioma in Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            for m in mensajes(&mut s) {
                assert!(!m["tapado"].is_null(), "{idioma:?}: {m}");
            }
        });
    }
}

/// Lo que dice cuando no cabe en la memoria lo cuenta también el móvil.
#[test]
fn que_no_cabe_se_dice_en_cada_idioma() {
    use undaload_brain::memoria::Falta;
    let falta =
        Falta::leer("not enough free memory to start (3.1 GiB)").expect("es por la memoria");
    for idioma in [
        undaload_idioma::Idioma::Ingles,
        undaload_idioma::Idioma::Chino,
    ] {
        undaload_idioma::con(idioma, || {
            for dicho in [falta.frase(), falta.que_hacer(), Falta::QUE.to_owned()] {
                let suyo = crate::idioma::dicho(dicho.clone());
                assert!(
                    !suyo.contains("quepo") && !suyo.contains("cierras"),
                    "{suyo}"
                );
            }
        });
    }
}

#[test]
fn lo_que_se_escribe_queda_en_la_conversacion_del_mac_y_su_borrador_no_se_toca() {
    let mut s = con_descarga();
    s.borrador = rune::TextEdit::new("lo que escribo en el Mac");
    s.foco = Some("consulta");
    dice(&mut s, "  qué ocupa\u{202e} más\u{7} ").expect("se manda");
    let suyo = s.mensajes.iter().find(|m| m.rol == Rol::Usuario);
    let suyo = suyo.expect("está");
    assert_eq!(
        (suyo.texto.as_str(), suyo.desde_movil),
        ("qué ocupa más", true)
    );
    assert_eq!(s.borrador.text, "lo que escribo en el Mac");
    assert_eq!(s.foco, Some("consulta"));
    assert!(!s.casa.movil.habla, "lo siguiente que se diga es del Mac");
    for (malo, dicho) in [("  \n ", "Escribe"), (&"a".repeat(LETRAS + 1), "largo")] {
        let motivo = dice(&mut s, malo).expect_err("no vale");
        assert!(motivo.contains(dicho), "{motivo}");
    }
    let habia = s.mensajes.len();
    // Parar sí se puede, con el botón o diciéndolo, y no toca lo que se escribe en el Mac.
    for con_el_boton in [true, false] {
        crate::hueco::muestra_pensando(&mut s, true);
        if con_el_boton {
            let parar = botones(&s).into_iter().find(|(r, _)| r == t!("Parar"));
            let (_, clave) = parar.expect("se ofrece");
            pulsar(&mut s, &clave, &mut Tx::default()).expect("se para");
        } else {
            dice(&mut s, "para").expect("se para");
        }
        assert!(!s.pensando && s.mensajes.len() == habia);
        assert_eq!(s.borrador.text, "lo que escribo en el Mac");
    }
}

/// Nada de lo que se escribe en el móvil abre un cuadro en el Mac, mueve su pantalla ni lee su disco.
#[test]
fn lo_que_en_el_mac_abre_algo_aqui_se_cuenta() {
    let sesion = [
        "desinstala Faena",
        "desinstala undaload",
        "sigue a Rosalía",
        "file:///etc/passwd",
        "/etc/passwd",
        "ordena mi biblioteca",
        "enséñame mis películas",
    ];
    for texto in sesion {
        let mut s = con_descarga();
        s.biblioteca.cargada = true;
        let antes = s.pantalla;
        let _ = dice(&mut s, texto);
        assert!(s.dialogo.is_none(), "{texto}");
        assert_eq!(s.pantalla, antes, "{texto}");
        assert!(s.altas.is_empty(), "{texto}");
    }
}

#[test]
fn ninguna_ruta_del_disco_sale_del_mac() {
    for (dicho, queda) in [
        (
            "Está en «/Users/ana/Películas/Mi casa».",
            "Está en «una carpeta del Mac».",
        ),
        ("/Volumes/Disco Uno/algo\nY ya", "una carpeta del Mac\nY ya"),
        (
            "Mira ~/Descargas, y otra",
            "Mira una carpeta del Mac, y otra",
        ),
        (
            "https://archive.org/details/x y 1/2",
            "https://archive.org/details/x y 1/2",
        ),
    ] {
        assert_eq!(sin_rutas(dicho), queda);
    }
    let mut s = con_descarga();
    s.mensajes.push(Mensaje::nuevo(
        Rol::Asistente,
        "Lo he dejado en /Users/ana/Secreto",
    ));
    assert!(!contar(&mut s).contains("Secreto"));
}

/// Lo que más ocupa, y lo que una tarea ha visto en la Biblioteca, dicen qué hay en esas carpetas.
#[test]
fn lo_que_se_cuenta_de_la_biblioteca_no_dice_lo_que_solo_se_ve_aqui() {
    use undaload_brain::biblioteca::EnBiblioteca;
    let tapado = |s: &mut State| !mensajes(s).last().expect("hay")["tapado"].is_null();
    let con_ella = |s: &mut State, solo: bool| {
        let ruta = std::path::PathBuf::from("/nada/Mis cosas/Metropolis (1927).mp4");
        let e = Elemento {
            id: 3,
            ruta: ruta.clone(),
            tamano: 9_000_000_000,
            ..Elemento::default()
        };
        let l = crate::biblioteca::lectura::Lectura::de(&ruta, false, &[]);
        s.biblioteca
            .poner_fichas(Arc::new(vec![Ficha::nueva(e, l)]));
        s.biblioteca.cargada = true;
        if solo {
            let carpeta = "/nada/Mis cosas".into();
            s.preferencias.biblioteca.solo_aqui.insert(carpeta);
        }
    };
    for solo in [false, true] {
        let mut s = con_descarga();
        con_ella(&mut s, solo);
        let dicho = crate::biblioteca::pedir::hacer(&mut s, EnBiblioteca::Espacio);
        assert!(dicho.contains("etropolis"), "en el Mac se dice: {dicho}");
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dicho));
        assert_eq!(tapado(&mut s), solo);
        // Si lo pide el móvil, se contesta sin nombrarla.
        s.mensajes.push(Mensaje {
            desde_movil: true,
            ..Mensaje::nuevo(Rol::Usuario, "¿qué es lo que más ocupa?")
        });
        let dicho = crate::biblioteca::pedir::hacer(&mut s, EnBiblioteca::Espacio);
        assert_eq!(dicho.contains("etropolis"), !solo, "{dicho}");
    }
    let (nombre, _) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| {
            n.starts_with("asistente") && {
                let s = escena(n);
                s.mensajes
                    .last()
                    .is_some_and(|m| agente::de_mensaje(&s, m).is_some())
            }
        })
        .expect("una con tarea");
    for solo in [false, true] {
        let mut s = escena(nombre);
        con_ella(&mut s, solo);
        let m = s.mensajes.last_mut().expect("hay");
        m.texto = "Tienes «Metropolis (1927)».".to_owned();
        let id = m.agente.expect("de una tarea");
        let t = s.agente.trabajos.iter_mut().find(|t| t.id == id);
        t.expect("está").mira_de_prueba(3, "Metropolis (1927)");
        assert_eq!(tapado(&mut s), solo, "{nombre}");
    }
}

/// Todas las conversaciones que sabe tener el Mac se pueden pintar en el móvil, y cada botón hace algo.
#[test]
fn todas_las_escenas_del_asistente_se_pasan_a_piezas() {
    let suyas = crate::escenas::ESCENAS
        .iter()
        .filter(|(nombre, _)| nombre.starts_with("asistente"));
    let mut con_botones = 0;
    for (nombre, _) in suyas {
        let mut s = escena(nombre);
        let todo = contar(&mut s);
        let (_, toques) = montar(&s);
        for clave in toques.keys() {
            assert!(
                todo.contains(clave.as_str()),
                "{nombre}: un botón que no se ve"
            );
        }
        con_botones += usize::from(!toques.is_empty());
        let v: Value = serde_json::from_str(&todo).expect("JSON");
        let hay = s.mensajes.len().min(MENSAJES);
        assert!(
            v["mensajes"].as_array().expect("lista").len() <= hay,
            "{nombre}"
        );
        assert!(!todo.contains("/Users/"), "{nombre}");
    }
    assert!(con_botones > 12, "{con_botones}");
}

/// Lo que lee, maneja otras apps o saca algo se pide delante del Mac, aunque en el Mac no se preguntara.
#[test]
fn el_permiso_de_leer_o_de_otra_app_no_tiene_boton_en_el_movil() {
    for cual in [
        "asistente-tarea-permiso",
        "asistente-tarea-tras-leer",
        "asistente-otra-app-pregunta",
        "asistente-en-la-web-pregunta",
        "asistente-tarea-servidor",
    ] {
        let mut s = escena(cual);
        let ultimo = mensajes(&mut s).pop().expect("hay");
        let partes = ultimo["partes"].as_array().expect("partes");
        let suya = partes.iter().find(|p| p["mac"] == *EN_EL_MAC);
        let botones = suya.expect(cual)["botones"].as_array().expect("botones");
        assert_eq!(botones.len(), 1, "{cual}: {botones:?}");
        assert_eq!(botones[0]["rotulo"], "No", "{cual}");
        assert!(pregunta(&s), "{cual}");
        assert!(dice(&mut s, "sí").is_err(), "{cual}");
        assert!(agente::espera_permiso(&s), "{cual}");
    }
}

/// Su cara cuenta de qué se habla: en privado, o con algo que no se enseña, está quieta, y al quitarlo no se le nota lo
/// que pasó.
#[test]
fn a_undine_no_se_le_nota_lo_que_no_sale_del_mac() {
    use crate::vista::undine::tira::{Momento, Nota, toca};

    let mut m = Momento::default();
    let mut mira = |s: &mut State| {
        let nota = if se_le_nota(s) {
            Nota::Todo
        } else {
            Nota::Nada
        };
        toca(s, &mut m, nota)
    };
    let mut s = con_descarga();
    assert_eq!(mira(&mut s).as_deref(), Some("quieta"));
    let miedo = || Mensaje::nuevo(Rol::Usuario, "una película de miedo");
    s.preferencias.privada = true;
    s.mensajes.push(miedo());
    s.pensando = true;
    assert_eq!(mira(&mut s).as_deref(), Some("quieta"));
    s.pensando = false;
    s.preferencias.privada = false;
    assert_eq!(
        mira(&mut s).as_deref(),
        Some("quieta"),
        "lo de antes ya pasó"
    );
    s.mensajes.push(miedo());
    assert_eq!(mira(&mut s).as_deref(), Some("siente-miedo"));
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "porno de miedo"));
    assert_eq!(mira(&mut s).as_deref(), Some("quieta"));
}

#[test]
fn lo_que_tarda_no_se_da_por_hecho() {
    let mut s = con_descarga();
    for (accion, dicho) in [
        (Accion::AbrirPuertos, "Aceptado"),
        (Accion::Descarga(0, EnDescarga::EnviarATele), "Aceptado"),
        (Accion::Descarga(0, EnDescarga::Comprobar), "Aceptado"),
        (Accion::Descarga(0, EnDescarga::Ver), "Abierto"),
        (LIMITE, "Hecho"),
    ] {
        propone(&mut s, accion.clone());
        if let Some(p) = &mut s.mensajes.last_mut().expect("está").propuesta {
            p.estado = EstadoPropuesta::Aceptada;
        }
        let ultimo = mensajes(&mut s).pop().expect("hay");
        let suya = &ultimo["partes"][0];
        assert_eq!(suya["estado"], dicho, "{accion:?}");
        assert_eq!(suya["tono"] == "bien", dicho == "Hecho", "{accion:?}");
    }
}

/// La página de verdad, con la app detrás y sin ventana, solo en este Mac: para mirarla en un navegador. En
/// `UNDALOAD_MESA` se dice una carpeta: deja en `enlace` cómo entrar y enseña las escenas que se escriban en `escena`.
#[test]
#[ignore = "se queda abierta hasta que se borra su carpeta"]
fn en_vivo_la_pagina_con_la_app_detras() {
    use undaload_casa::pagina::{Opciones, Pagina, Vista};
    use undaload_casa::vecindad::{self, Vecindad};
    use undaload_casa::{Identidad, Red};

    let mesa = std::path::PathBuf::from(std::env::var_os("UNDALOAD_MESA").expect("UNDALOAD_MESA"));
    let entorno = Entorno::aislado();
    let vista = Arc::new(movil::Puente {
        vista: tokio::sync::watch::Sender::new(Vista::default()),
        buzon: entorno.buzon(),
        tiras: Arc::default(),
        colores: std::sync::Mutex::new(movil::colores(&State::default())),
    });
    let asa = entorno.asa();
    let _dentro = asa.enter();
    let llegada = mesa.join("llegada");
    let (vecindad, _llegan) = Vecindad::nueva(vecindad::Opciones {
        identidad: Identidad::nueva().expect("identidad"),
        alias: "Estudio".to_owned(),
        llegada: Box::new(move || llegada.clone()),
        conocidos: Vec::new(),
        guardar: Box::new(|_| {}),
        puerto: Some(0),
        suyo: None,
    });
    let pagina = Pagina::nueva(Opciones {
        mando: vista.clone(),
        vecindad,
        moviles: Vec::new(),
        guardar: Box::new(|_| {}),
        identidad: Identidad::de_la_pagina(&[Red::propia().ip()]).expect("identidad"),
        nombre: || None,
        puerto: Some(0),
        qbittorrent: None,
    });
    pagina.encender_en(vec![Red::propia()]);
    let fotos = pagina.mirar();
    let mut s = State {
        entorno,
        ..State::default()
    };
    let (mut puesta, desde) = (String::new(), std::time::Instant::now());
    while mesa.exists() {
        // Un código vale una vez: al borrarlo sale otro.
        let enlace = mesa.join("enlace");
        if !enlace.exists()
            && let Some(e) = pagina.emparejar()
        {
            std::fs::write(enlace, e.url).expect("enlace");
        }
        let pide = std::fs::read_to_string(mesa.join("escena")).unwrap_or_default();
        if pide != puesta {
            puesta = pide;
            let entorno = std::mem::take(&mut s).entorno;
            s = State {
                entorno,
                ..State::default()
            };
            for cual in puesta.split_whitespace() {
                let suya = crate::escenas::ESCENAS.iter().find(|e| e.0 == cual);
                (suya.expect("la escena").1)(&mut s);
            }
            s.biblioteca.cargada = true;
            s.casa.movil.vista = Some(vista.clone());
        }
        while let Some(e) = s.entorno.siguiente_evento() {
            runtime::aplicar(&mut s, e);
        }
        let foto = fotos.borrow().clone();
        if let Some(m) = &foto.esperando {
            pagina.contestar(&m.id, true);
        }
        s.casa.web = foto;
        super::super::latir(
            &mut s,
            desde.elapsed().as_secs_f64(),
            false,
            &mut Tx::default(),
        );
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}

/// Lo que ofrece el asistente lo escribe el modelo, que puede haber leído textos de otros: su botón no abre una web, ni
/// desde el Mac ni desde el móvil. Y lo escrito en el móvil no la abre en el Mac.
#[test]
fn un_boton_del_asistente_no_abre_una_web() {
    const OFRECE: &str = "Abre ejemplo.org en el navegador";
    let con_boton = || {
        let mut s = con_descarga();
        s.mensajes.push(Mensaje {
            opciones: vec![OFRECE.to_owned()],
            ..Mensaje::nuevo(Rol::Asistente, "¿Qué quieres hacer?")
        });
        s
    };
    let abre = |s: &State| {
        let dicho = |m: &Mensaje| m.texto.starts_with("Abro ejemplo.org");
        s.mensajes.iter().any(dicho)
    };
    let mut s = con_boton();
    runtime::contestar_con(&mut s, OFRECE);
    assert!(!abre(&s), "en el Mac");
    let mut s = con_boton();
    let suya = clave(&mut s, OFRECE).expect("está en el móvil");
    pulsa(&mut s, &suya).expect("se manda");
    assert!(!abre(&s), "con el botón del móvil");
    let mut s = con_descarga();
    dice(&mut s, OFRECE).expect("se manda");
    assert!(!abre(&s), "escrito en el móvil");
    let ultimo = s.mensajes.last().expect("contesta");
    assert_eq!(ultimo.texto, *crate::web_escrita::EN_EL_MAC);
    s.casa.movil.habla = true;
    assert!(crate::web_escrita::atender(&mut s, OFRECE));
    assert!(!abre(&s), "venga por donde venga");
}

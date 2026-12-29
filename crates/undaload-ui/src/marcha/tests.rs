//! La matriz de cierres: qué hay en marcha × cómo se cierra × qué se ha elegido, sin huecos.

use std::time::{Duration, Instant};

use rune::{CloseResponse, QuitReason, QuitResponse, Tx};
use undaload_engines::{EngineKind, Transferencia};

use super::*;
use crate::disposicion;
use crate::state::{Alta, Dialogo};

const MOTORES: [EngineKind; 4] = [
    EngineKind::Rqbit,
    EngineKind::Amule,
    EngineKind::Directa,
    EngineKind::Video,
];

fn una(id: &str, motor: EngineKind, estado: EstadoDescarga, comprobando: bool) -> Transferencia {
    Transferencia {
        infohash: id.into(),
        nombre: id.into(),
        progreso: if estado == EstadoDescarga::Completada {
            100.0
        } else {
            40.0
        },
        estado,
        tamano: Some(1 << 30),
        motor,
        velocidad: None,
        restante: None,
        ruta: Some(format!("/tmp/{id}").into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando,
    }
}

fn con(filas: Vec<Transferencia>) -> State {
    State {
        transferencias: filas,
        ..State::default()
    }
}

/// Lo que se ve o se oye en esa escena, sin sus descargas.
fn escena(nombre: &str) -> State {
    let mut s = State::default();
    let (_, preparar) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("la escena existe");
    preparar(&mut s);
    s.transferencias.clear();
    s.registro.clear();
    s.verificaciones.clear();
    s.altas.clear();
    s
}

/// Cada cosa que puede estar pasando: cómo se llama, el estado, si se cortaría y si tiene final.
fn estados() -> Vec<(String, State, bool, bool)> {
    use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
    let mut todos = vec![("nada".to_owned(), State::default(), false, false)];
    for motor in MOTORES {
        let compartida = matches!(motor, EngineKind::Rqbit | EngineKind::Amule);
        for (estado, comprobando, hay, acaba) in [
            (Descargando, false, true, true),
            (Descargando, true, true, true),
            (EnCola, false, true, true),
            (Pausada, false, false, false),
            (Error, false, false, false),
            (Completada, false, compartida, false),
        ] {
            todos.push((
                format!("{motor:?} {estado:?} comprobando={comprobando}"),
                con(vec![una("x", motor, estado, comprobando)]),
                hay,
                acaba,
            ));
        }
    }
    let mut sin_red = con(vec![una("x", EngineKind::Rqbit, Error, false)]);
    sin_red.motivos.insert(
        "x".into(),
        "No hay conexión; seguirá sola en cuanto vuelva".into(),
    );
    todos.push(("espera a la red".into(), sin_red, true, true));

    let mut s = State::default();
    s.altas.insert("m".into(), Alta::default());
    todos.push(("añadiéndose".into(), s, true, true));
    let mut s = State::default();
    let fallida = Alta {
        fallo: Some("no".into()),
        ..Alta::default()
    };
    s.altas.insert("m".into(), fallida);
    todos.push(("un alta fallida".into(), s, false, false));

    let mut s = con(vec![una("x", EngineKind::Directa, Completada, false)]);
    s.verificaciones
        .insert("x".into(), Verificacion::Analizando);
    todos.push(("analizando".into(), s, true, true));

    let pensando = State {
        pensando: true,
        ..State::default()
    };
    todos.push(("el asistente".into(), pensando, true, true));

    for (como, nombre, hay) in [
        ("un vídeo en la ventana", "reproductor", false),
        ("en la tele", "tele-puesta", true),
        ("un vídeo flotante", "flotante", true),
        ("música", "musica-barra", true),
        ("música en pausa", "musica-barra-ayer", false),
    ] {
        todos.push((como.into(), escena(nombre), hay, false));
    }
    todos
}

#[test]
fn se_sabe_que_hay_en_marcha() {
    for (como, s, hay, acaba) in estados() {
        let m = Marcha::de(&s);
        assert_eq!((m.hay(), m.por_acabar()), (hay, acaba), "{como}: {m:?}");
        assert!(m.pregunta().ends_with('?'), "{como}");
        if hay {
            assert!(!m.pregunta().starts_with("Ya ha"), "{como}");
        }
    }
}

#[test]
fn cerrar_la_ventana_nunca_corta_nada() {
    for elegido in SinNada::TODOS {
        for (como, mut s, hay, _) in estados() {
            s.preferencias.al_cerrar = elegido;
            let mut tx = Tx::default();
            let fin = disposicion::pedir_cierre(&mut s, &mut tx);
            let sale = !hay && elegido == SinNada::Salir;
            let debe = if sale {
                CloseResponse::Defer
            } else {
                CloseResponse::Close
            };
            assert_eq!(fin, debe, "{como} con {elegido:?}");
            assert!(s.dialogo.is_none(), "{como}: no se estorba con un cuadro");
        }
    }
}

#[test]
fn salir_solo_pregunta_a_la_persona_y_solo_con_algo_en_marcha() {
    for elegido in ConAlgo::TODOS {
        for motivo in [
            QuitReason::User,
            QuitReason::Update,
            QuitReason::SessionEnd,
            QuitReason::Unknown,
        ] {
            for (como, mut s, hay, _) in estados() {
                s.preferencias.al_salir = elegido;
                let caso = format!("{como}, {motivo:?}, {elegido:?}");
                let fin = disposicion::pedir_salida(&mut s, motivo, &mut Tx::default());
                let espera = hay && motivo == QuitReason::User && elegido != ConAlgo::Salir;
                let debe = if espera {
                    QuitResponse::Defer
                } else {
                    QuitResponse::Quit
                };
                assert_eq!(fin, debe, "{caso}");
                let pregunta = matches!(s.dialogo, Some(Dialogo::Salir));
                assert_eq!(pregunta, espera && elegido == ConAlgo::Preguntar, "{caso}");
                if pregunta {
                    // Pedirlo otra vez es contestar que sí: nunca deja a nadie encerrado.
                    let otra = disposicion::pedir_salida(&mut s, motivo, &mut Tx::default());
                    assert_eq!(otra, QuitResponse::Quit, "{caso}");
                }
            }
        }
    }
}

/// Hay utilidades que piden salir a las apps que se quedan sin ventanas: con ella recién cerrada ni se sale ni se
/// vuelve a abrir, que es lo que se acaba de pedir.
#[test]
fn a_quien_cierra_apps_sin_ventanas_no_se_le_hace_caso() {
    for motivo in [QuitReason::User, QuitReason::SessionEnd] {
        for (como, mut s, ..) in estados() {
            s.dialogo = Some(Dialogo::Salir);
            disposicion::al_cerrar(&mut s, &mut Tx::default());
            assert!(
                s.dialogo.is_none(),
                "{como}: cerrarla contesta a la pregunta"
            );
            for _ in 0..2 {
                let fin = disposicion::pedir_salida(&mut s, motivo, &mut Tx::default());
                let debe = if motivo == QuitReason::User {
                    QuitResponse::Defer
                } else {
                    QuitResponse::Quit
                };
                assert_eq!(fin, debe, "{como}, {motivo:?}");
                assert!(s.dialogo.is_none(), "{como}: no se le pone delante");
            }
        }
    }
}

#[test]
fn con_un_cuadro_a_medio_escribir_la_pregunta_espera_y_la_segunda_vez_sale() {
    let mut s = State {
        pensando: true,
        ..State::default()
    };
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new("algo"),
        carpeta: None,
    });
    let pedir = |s: &mut State| disposicion::pedir_salida(s, QuitReason::User, &mut Tx::default());
    assert_eq!(pedir(&mut s), QuitResponse::Defer);
    assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
    assert_eq!(pedir(&mut s), QuitResponse::Quit);
}

/// Un reloj que se adelanta a mano: lo que se decide a cada segundo que pasa.
struct Espera {
    ahora: Instant,
}

impl Espera {
    fn sale(&mut self, s: &mut State, segundos: u64) -> bool {
        self.ahora += Duration::from_secs(segundos);
        crate::al_acabar::latir(s, Marcha::de(s), self.ahora, &mut Tx::default())
    }
}

#[test]
fn al_acabar_se_sale_y_compartir_no_lo_retrasa() {
    let mut s = con(vec![
        una("a", EngineKind::Rqbit, EstadoDescarga::Descargando, false),
        una("b", EngineKind::Rqbit, EstadoDescarga::Completada, false),
    ]);
    let mut reloj = Espera {
        ahora: Instant::now(),
    };
    disposicion::salir_al_acabar(&mut s, &mut Tx::default());
    assert!(!reloj.sale(&mut s, 3_600));
    s.transferencias[0].estado = EstadoDescarga::Completada;
    s.transferencias[0].progreso = 100.0;
    // Entre que termina y se empieza a analizar parece que no queda nada.
    assert!(!reloj.sale(&mut s, 0) && !reloj.sale(&mut s, 6));
    s.verificaciones
        .insert("a".into(), Verificacion::Analizando);
    assert!(!reloj.sale(&mut s, 60));
    s.verificaciones.clear();
    // Se empieza a contar otra vez.
    assert!(!reloj.sale(&mut s, 1) && !reloj.sale(&mut s, 19));
    assert!(reloj.sale(&mut s, 1));
    crate::al_acabar::elegir(&mut s, crate::al_acabar::AlAcabar::Nada);
    assert!(!reloj.sale(&mut s, 60), "sin pedirlo, se queda");
}

/// Con los sucesos de verdad: su motor la acepta y aún no la enseña.
#[test]
fn una_recien_aceptada_cuenta_aunque_no_este_en_la_lista() {
    use crate::runtime::{self, Evento, Orden};
    let mut s = State::default();
    s.altas.insert("m".into(), Alta::default());
    runtime::aplicar(
        &mut s,
        Evento::Alta {
            clave: "m".into(),
            resultado: Ok("x".into()),
        },
    );
    assert!(s.altas.is_empty() && s.transferencias.is_empty());
    assert_eq!(Marcha::de(&s).bajan, 1);
    s.preferencias.al_cerrar = SinNada::Salir;
    assert_eq!(
        disposicion::pedir_cierre(&mut s, &mut Tx::default()),
        CloseResponse::Close
    );

    // Ya en la lista, esperando su turno, no cuenta dos veces.
    let en_cola = una("x", EngineKind::Directa, EstadoDescarga::EnCola, false);
    let panorama = undaload_engines::manager::Panorama {
        filas: vec![en_cola],
        ..Default::default()
    };
    runtime::aplicar(&mut s, Evento::Motores(Ok((panorama, Vec::new()))));
    assert_eq!(Marcha::de(&s).bajan, 1);
    // Y quitada entonces, no se queda contando para siempre.
    runtime::ordenar(&mut s, Orden::Quitar, "x");
    s.transferencias.clear();
    assert!(!Marcha::de(&s).hay());
}

#[test]
fn lo_que_no_se_puede_cortar_cuenta() {
    let s = State::default();
    let a_medias = s.entorno.a_medias();
    let m = Marcha::de(&s);
    assert!(m.trabaja && m.por_acabar());
    assert_eq!(m.pregunta(), "Hay un trabajo a medias. ¿Lo dejo acabar?");
    drop(a_medias);
    assert!(!Marcha::de(&s).hay());
}

#[test]
fn al_cerrar_la_ventana_sigue_lo_que_no_la_necesita() {
    for (como, mut s, _, _) in estados() {
        let antes = Marcha::de(&s);
        disposicion::al_cerrar(&mut s, &mut Tx::default());
        assert_eq!(Marcha::de(&s), antes, "{como}");
    }
}

#[test]
fn las_preguntas_cuentan_lo_que_hay() {
    let m = |bajan, se_comparten| Marcha {
        bajan,
        se_comparten,
        ..Marcha::default()
    };
    assert_eq!(m(3, 8).pregunta(), "Quedan 3 descargas. ¿Las dejo acabar?");
    assert_eq!(m(1, 0).pregunta(), "Queda 1 descarga. ¿La dejo acabar?");
    assert_eq!(m(0, 2).pregunta(), "Compartes 2 descargas. ¿Sigo?");
    assert_eq!(m(0, 0).pregunta(), "Ya ha acabado todo. ¿Salgo?");
}

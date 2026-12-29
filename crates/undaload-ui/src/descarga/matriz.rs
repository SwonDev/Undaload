//! Todas las combinaciones de motor, estado, progreso, motor en marcha, análisis, ruta y dueño. Lo que tiene
//! que cumplirse siempre, no solo en el caso que falló.

use super::*;
use crate::state::Dialogo;
use undaload_engines::verificacion::Resumen;

pub(super) const ID: &str = "caso";
const MALO: &str = "trampa.exe";
const MOTORES: [EngineKind; 4] = [
    EngineKind::Rqbit,
    EngineKind::Amule,
    EngineKind::Directa,
    EngineKind::Video,
];

fn analisis() -> Vec<Option<Verificacion>> {
    let hecha = |r: Resumen| Some(Verificacion::Hecha(r));
    let uno = |que: &str| vec![que.to_owned()];
    vec![
        None,
        Some(Verificacion::Analizando),
        Some(Verificacion::Fallo("sin antivirus".into())),
        hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        }),
        hecha(Resumen {
            dudosos: uno("raro.bin"),
            ..Resumen::default()
        }),
        hecha(Resumen {
            grandes: uno("enorme.iso"),
            parcial: true,
            ..Resumen::default()
        }),
        hecha(Resumen {
            recuperados: uno(MALO),
            ..Resumen::default()
        }),
        hecha(Resumen {
            aislados: uno(MALO),
            ..Resumen::default()
        }),
        hecha(Resumen {
            sin_aislar: uno(MALO),
            parcial: true,
            ..Resumen::default()
        }),
    ]
}

/// Pasa por todas. `mira` recibe el estado con una sola descarga, y ella.
pub(crate) fn todas(mut mira: impl FnMut(&State, &Fila)) {
    use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
    let rutas = [
        (Some("/tmp/undaload-matriz/Obra.mkv"), None),
        (Some("/tmp/undaload-matriz/Obra"), None),
        (Some("/tmp/undaload-matriz/Obra.mkv"), Some(EnDisco::Falta)),
        (
            Some("/Volumes/Cine/Obra.mkv"),
            Some(EnDisco::SinDisco(t!("Cine").into())),
        ),
        (None, None),
    ];
    let mut s = State::default();
    let mut cuantas = 0;
    for motor in MOTORES {
        for analisis in analisis() {
            s.verificaciones = analisis.map(|v| (ID.to_owned(), v)).into_iter().collect();
            for (ruta, falta) in &rutas {
                s.en_disco = falta
                    .clone()
                    .map(|f| (ID.to_owned(), f))
                    .into_iter()
                    .collect();
                for propia in [false, true] {
                    // La persona comparte lo suyo por torrent.
                    if propia && motor != EngineKind::Rqbit {
                        continue;
                    }
                    s.propias = propia.then(|| ID.to_owned()).into_iter().collect();
                    for estado in [Descargando, EnCola, Pausada, Completada, Error] {
                        for progreso in [0.0, 34.0, 100.0] {
                            for (viva, comprobando) in [(true, false), (true, true), (false, false)]
                            {
                                let f = Fila {
                                    id: ID.into(),
                                    nombre: "Obra.mkv".into(),
                                    con_su_nombre: false,
                                    proyecto: None,
                                    dice: None,
                                    progreso,
                                    estado,
                                    tamano: Some(4_000_000_000),
                                    velocidad: None,
                                    subida: None,
                                    subido: None,
                                    pares: None,
                                    restante: None,
                                    comprobando,
                                    motor,
                                    ruta: ruta.map(str::to_owned),
                                    viva,
                                    espera_turno: false,
                                };
                                mira(&s, &f);
                                cuantas += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(cuantas > 9_000, "{cuantas}");
}

const HUECOS: [Hueco; 3] = [Hueco::Breve, Hueco::Renglon, Hueco::Columna];

pub(super) fn cuenta(s: &State, f: &Fila) -> String {
    format!(
        "{:?} {:?} {} viva={} comprobando={} {:?} {:?} {:?} propia={}",
        f.motor,
        f.estado,
        f.progreso,
        f.viva,
        f.comprobando,
        s.verificaciones.get(ID),
        s.en_disco.get(ID),
        f.ruta,
        s.propias.contains(ID),
    )
}

/// 1. Siempre se dice algo, y si a una terminada le falta una opción de las suyas, por qué.
#[test]
fn siempre_se_dice_algo_y_lo_que_falta_tiene_motivo() {
    todas(|s, f| {
        for hueco in HUECOS {
            let frases = frases(s, f, hueco);
            let dice = frases.iter().any(|x| !x.texto.trim().is_empty());
            assert!(dice, "{}", cuenta(s, f));
            // Lo que ocupa no es decir qué le pasa.
            assert_ne!(
                frases.last().map(|x| x.texto.as_str()),
                Some("4 GB"),
                "{}",
                cuenta(s, f)
            );
        }
        let suyas = opciones(s, f);
        let mut claves: Vec<_> = suyas.iter().map(|o| o.que.clave()).collect();
        claves.dedup();
        assert_eq!(claves.len(), suyas.len(), "repetida: {suyas:?}");
        assert!(ofrece(&suyas, Que::Quitar).is_some(), "{}", cuenta(s, f));
        if f.terminada() && situacion(s, f) != Situacion::ConMalware {
            for que in [Que::Finder, Que::Mirar, Que::Enviar] {
                let hay = suyas.iter().any(|o| o.que == que);
                assert!(hay || f.ruta.is_none(), "{que:?}: {}", cuenta(s, f));
            }
        }
        for o in &suyas {
            assert!(!o.nombre.is_empty() && o.no.as_ref().is_none_or(|n| !n.is_empty()));
        }
    });
}

/// 2. Con malware, en ningún estado se llega a él, y se dice cuál es.
#[test]
fn con_malware_no_hay_acceso_en_ningun_estado() {
    todas(|s, f| {
        if !reproduccion::con_malware(s, ID) {
            return;
        }
        assert_eq!(acceso(s, f), Acceso::No, "{}", cuenta(s, f));
        assert!(!se_puede_ver(s, f) && !se_puede_seguir(s, f) && marcha(s, f).is_none());
        assert!(a_mano(s, f).is_none());
        let solo = opciones(s, f);
        assert!(solo.iter().all(|o| o.que == Que::Quitar), "{solo:?}");
        for hueco in HUECOS {
            let frases = frases(s, f, hueco);
            assert!(frases.iter().any(|x| x.texto.contains(MALO)), "{frases:?}");
        }
    });
}

/// 3. Terminada es terminada, se comparta o no.
#[test]
fn terminada_y_parada_solo_se_distinguen_en_compartir() {
    todas(|s, f| {
        if f.motor != EngineKind::Rqbit || f.estado != EstadoDescarga::Completada || f.comprobando {
            return;
        }
        let otra = Fila {
            estado: EstadoDescarga::Pausada,
            progreso: 100.0,
            ..f.clone()
        };
        let sin = |f: &Fila| {
            let mut o = opciones(s, f);
            o.retain(|o| o.que != Que::Compartir);
            o
        };
        assert_eq!(sin(f), sin(&otra), "{}", cuenta(s, f));
        assert_eq!(acceso(s, f), acceso(s, &otra), "{}", cuenta(s, f));
    });
}

/// 4. Lo que preguntan el reproductor, el asistente, los atajos y arrastrar cuadra con lo que se ofrece.
#[test]
fn todos_preguntan_lo_mismo() {
    todas(|s, f| {
        let suyas = opciones(s, f);
        let hay = |que| ofrece(&suyas, que).is_some();
        let caso = || cuenta(s, f);
        assert_eq!(hay(Que::Marcha), marcha(s, f).is_some(), "{}", caso());
        assert_eq!(hay(Que::Mirar), a_mano(s, f).is_some(), "{}", caso());
        // Lo que no se ve ni se oye tiene su visor, y una carpeta no.
        let especie = crate::visor::especie_de(s, f);
        let se_lee = f.terminada() && crate::visor::tiene_visor(especie);
        let suena = reproduccion::que_ver(s, f).is_some();
        assert!(!suena || hay(Que::Ver), "{}", caso());
        assert!(!hay(Que::Ver) || suena || se_lee, "{}", caso());
        if hay(Que::Mirar) {
            assert_eq!(acceso_para_trabajar(s, f), Acceso::Libre, "{}", caso());
        }
        // Mientras se revisa el disco no se sabe qué hay.
        if f.comprobando && !f.terminada() {
            assert!(!hay(Que::Ver) && !hay(Que::Mirar), "{}", caso());
        }
        let (_, tinte, breve) = en_breve(s, f);
        let bien = tinte == Tinte::Bien;
        assert!(!breve.is_empty());
        assert!(!bien || acceso(s, f) == Acceso::Libre, "{}", caso());
    });
}

/// 6. Lo propio no se analiza, no se trabaja con ello ni se ofrece tirarlo.
#[test]
fn lo_propio_se_deja_como_esta() {
    todas(|s, f| {
        if !s.propias.contains(ID) || reproduccion::con_malware(s, ID) {
            return;
        }
        let suyas = opciones(s, f);
        for no in [
            Que::Nombre,
            Que::Mover,
            Que::Ordenar,
            Que::Convertir,
            Que::Descomprimir,
            Que::Montar,
            Que::Analizar,
            Que::OtraVez,
            Que::Senalar,
        ] {
            assert!(
                !suyas.iter().any(|o| o.que == no),
                "{no:?} {}",
                cuenta(s, f)
            );
        }
        let pregunta = crate::entregar::quitar(s, f);
        assert!(matches!(pregunta, Dialogo::Quitar { propia: true, .. }));
        let frases = frases(s, f, Hueco::Renglon);
        assert!(!frases.iter().any(|x| x.texto.contains("malware")));
    });
}

/// 7. Ninguna frase promete que seguirá sola si no hay nada que la vaya a seguir.
#[test]
fn nada_promete_seguir_solo_sin_que_sea_verdad() {
    todas(|s, f| {
        for frase in frases(s, f, Hueco::Renglon) {
            let promete = ["sola", "seguirá", "seguirán"]
                .iter()
                .any(|p| frase.texto.split([' ', ',', '.']).any(|t| t == *p));
            let verdad = match situacion(s, f) {
                Situacion::EnCola(_) => true,
                Situacion::Parada(motivo) => salud::sigue_sola(&motivo),
                _ => false,
            };
            assert!(!promete || verdad, "«{}» {}", frase.texto, cuenta(s, f));
        }
    });
}

/// 5. Toda opción ofrecida, al pulsarla, hace algo que se ve: cambia algo, pregunta o avisa.
#[test]
fn ninguna_opcion_ofrecida_se_queda_en_nada() {
    let base = std::env::temp_dir().join(format!("undaload-matriz-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("base");
    let archivo = base.join("Obra.zip");
    std::fs::write(&archivo, "PK").expect("archivo");
    let mut probadas = std::collections::HashSet::new();
    let mut casos = Vec::new();
    todas(|s, f| {
        for o in opciones(s, f).into_iter().filter(|o| o.no.is_none()) {
            // Una vez por motor y estado: lo demás no cambia a dónde va.
            if probadas.insert((o.que, f.motor, f.estado, f.viva)) {
                let v = s.verificaciones.get(ID).cloned();
                let falta = s.en_disco.get(ID).cloned();
                casos.push((o.que, f.clone(), v, falta, s.propias.contains(ID)));
            }
        }
    });
    assert!(casos.len() > 60, "{}", casos.len());
    for (que, f, analisis, falta, propia) in casos {
        // Abren un cuadro de macOS, y sin ventana no se sabe si se ha pedido.
        if matches!(que, Que::Mover | Que::Senalar | Que::Enviar) {
            continue;
        }
        let mut s = State {
            pantalla: crate::state::Pantalla::Descargas,
            ..State::default()
        };
        s.transferencias = vec![undaload_engines::Transferencia {
            infohash: ID.into(),
            nombre: f.nombre.clone(),
            progreso: f.progreso,
            estado: f.estado,
            tamano: f.tamano,
            motor: f.motor,
            velocidad: None,
            restante: None,
            ruta: f.ruta.as_ref().map(|_| archivo.clone()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: f.comprobando,
        }];
        s.verificaciones = analisis.map(|v| (ID.to_owned(), v)).into_iter().collect();
        s.en_disco = falta.map(|f| (ID.to_owned(), f)).into_iter().collect();
        s.propias = propia.then(|| ID.to_owned()).into_iter().collect();
        let suya = s.fila_por_id(ID).expect("fila");
        if ofrece(&opciones(&s, &suya), que).is_none() {
            // Es de otra clase de archivo, o de una que ya no está en su motor.
            continue;
        }
        let antes = s.transferencias[0].estado;
        let mut rt = rune::App::new(crate::app_spec_aislada())
            .headless_runtime((900.0, 600.0), rune::Env::new(true, 1.0));
        rt.state = s;
        rt.update(move |s, tx| crate::entregar::hacer(s, ID, que, tx));
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            // Lo que se le pide a macOS: el Finder, la Vista rápida, otra app o la hoja de enviar.
            let al_sistema = !rt.take_path_requests().is_empty()
                || !rt.take_quick_look_requests().is_empty()
                || !rt.take_open_with_requests().is_empty();
            let s = &rt.state;
            let algo = al_sistema
                || s.dialogo.is_some()
                || s.aviso.as_ref().is_some_and(|a| !a.texto.is_empty())
                || !s.cambiando.is_empty()
                || s.viendo.is_some()
                || !s.encargos.is_empty()
                || !s.entregas.is_empty()
                || s.preferencias.ed2k && que == Que::Encender
                || que == Que::Primera
                || que == Que::EnOtra && !s.cine.otras.is_empty()
                || que == Que::Analizar
                    && s.verificaciones.get(ID) == Some(&Verificacion::Analizando)
                || s.transferencias.first().is_none_or(|t| t.estado != antes);
            if algo {
                break;
            }
            assert!(
                std::time::Instant::now() < limite,
                "{que:?} no hace nada: {f:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            rt.update(|_, tx| tx.request_poll());
            rt.frame(0.02);
        }
        // Si ha ido mal, se dice de cuál.
        if let Some(aviso) = rt.state.aviso.as_ref().filter(|a| a.tono.malo()) {
            assert!(
                !aviso.detalle.is_empty() || matches!(que, Que::HacerSitio | Que::Encender),
                "{que:?}: {aviso:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// B10: a la que espera un hueco en su motor, «Continuar» no la adelantaba. Se puede detener.
#[test]
fn la_que_espera_en_su_motor_ofrece_pausar() {
    let mut vistas = 0;
    todas(|s, f| {
        if situacion(s, f) == Situacion::EnCola(Turno::DeSuMotor) {
            vistas += 1;
            let (texto, orden) = marcha(s, f).expect("se puede parar");
            assert_eq!(
                (texto, orden),
                ("Pausar", Orden::Pausar),
                "{}",
                cuenta(s, f)
            );
        }
    });
    assert!(vistas > 0);
}

/// Un torrent suelto en una carpeta con cosas de otros: lo que se envía, se arrastra o se mira son sus
/// archivos.
#[test]
fn de_uno_suelto_se_dan_sus_archivos_y_no_la_carpeta() {
    let mut s = State::default();
    let suyos: Vec<PathBuf> = vec![
        "/tmp/Descargas/uno.mkv".into(),
        "/tmp/Descargas/dos.mkv".into(),
    ];
    s.verificaciones.insert(
        ID.into(),
        Verificacion::Hecha(Resumen {
            analizados: 2,
            ..Resumen::default()
        }),
    );
    s.sueltos.insert(ID.into(), suyos.clone());
    s.registro.push(undaload_engines::store::Descarga {
        infohash: ID.into(),
        nombre: "La serie".into(),
        motor: EngineKind::Rqbit,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(2),
        ruta: Some("/tmp/Descargas".into()),
    });
    let f = s.fila_por_id(ID).expect("fila");
    assert_eq!(a_mano(&s, &f), Some(suyos));
    s.sueltos.clear();
    assert_eq!(a_mano(&s, &f), Some(vec!["/tmp/Descargas".into()]));
}

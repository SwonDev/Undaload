//! Que lo que dice la app sea verdad en todos los casos. Solo con lo que ya había antes de arreglarlo, para
//! poder pasarlas también sobre la versión de antes y verlas fallar.

use undaload_sources::Category;

use super::*;
use crate::escenas::resultado;
use crate::runtime::{self, Evento};
use crate::state::Tono;

/// Una ventana en la que cabe Ajustes entero: se pulsa sin desplazarla.
fn alta_como_todo(rt: &mut Runtime<State>) {
    rt.set_viewport((1120.0, 9000.0), 1.0);
    asentar(rt);
}

/// A14: con la mayoría de las fuentes caídas no se dice que no lo hay.
#[test]
fn si_fallan_casi_todas_se_dice_cuantas_y_no_que_no_hay_nada() {
    let mut rt = escena("sin-resultados", 1120.0);
    let caen = |rt: &mut Runtime<State>, cuantas: usize| {
        let b = rt.state.busqueda.as_mut().expect("búsqueda");
        for (i, (_, r)) in b.fuentes.iter_mut().enumerate() {
            *r = if i < cuantas {
                Respuesta::Fallo("No se pudo conectar".into())
            } else {
                Respuesta::Lista(0)
            };
        }
        asentar(rt);
        b_total(rt)
    };
    fn b_total(rt: &Runtime<State>) -> usize {
        rt.state.busqueda.as_ref().map_or(0, |b| b.fuentes.len())
    }
    let total = b_total(&rt);
    caen(&mut rt, total - 1);
    let dicho = format!("Han fallado {} de {total} fuentes", total - 1);
    assert!(se_lee(&rt, &dicho), "{:?}", textos(&rt));
    assert!(hay_control(&rt, "Volver a intentarlo"));
    // Con dos caídas de muchas, probablemente no lo hay, pero se cuentan.
    caen(&mut rt, 2);
    assert!(se_lee(
        &rt,
        &format!("2 de {total} fuentes no han respondido")
    ));
}

/// A21: Ajustes no da por listo lo que no arranca, y dice por qué.
#[test]
fn ajustes_no_dice_que_los_torrents_estan_listos_si_no_arrancan() {
    let motivo = "la VPN elegida (utun9) no está conectada";
    let mut rt = descargas(|s| {
        s.pantalla = Pantalla::Ajustes;
        s.motores = vec![EngineKind::Rqbit];
        s.fallos_motor = vec![(EngineKind::Rqbit, motivo.to_owned())];
    });
    let fila = |rt: &Runtime<State>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| e.path.contains("ajuste-Torrents"))
            .filter_map(|e| e.text)
            .collect()
    };
    let dice = fila(&rt).join(" ");
    assert!(dice.contains("VPN elegida (utun9)"), "{dice}");
    assert!(!dice.contains("Listo"), "{dice}");
    rt.state.fallos_motor.clear();
    asentar(&mut rt);
    assert!(fila(&rt).join(" ").contains("Listo"));
}

/// B12: la lista dice por qué no va un motor, y no solo que no va.
#[test]
fn si_un_motor_no_va_la_lista_dice_por_que() {
    let rt = descargas(|s| {
        s.transferencias = vec![torrent("a", Some(0), 5.0)];
        s.fallos_motor = vec![(
            EngineKind::Rqbit,
            "la VPN elegida (utun9) no está conectada".into(),
        )];
    });
    assert!(
        se_lee(&rt, "la VPN elegida (utun9) no está conectada"),
        "{:?}",
        textos(&rt)
    );
}

/// Con torrents bajando, la VPN se cae: ni arriba ni en ninguna fila queda la velocidad de antes, y cada una dice por qué
/// está parada. Lo que contesta el motor es lo suyo de verdad, no uno de muestra.
#[test]
fn con_la_vpn_caida_ningun_torrent_dice_que_baja() {
    let base = std::env::temp_dir().join(format!("undaload-ui-vpn-caida-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let entorno =
        runtime::Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let ids = ["a", "b"].map(|l| l.repeat(40));
    let store = entorno.motores().store().clone();
    let mut rt = descargas(|s| {
        s.entorno = entorno;
        s.preferencias.ed2k = false;
        for (id, velocidad) in ids.iter().zip([8_600_000, 1_200_000]) {
            let mut t = torrent(id, Some(velocidad), 40.0);
            t.subida = Some(300_000);
            store
                .alta(&undaload_engines::store::Descarga {
                    infohash: t.infohash.clone(),
                    nombre: t.nombre.clone(),
                    motor: t.motor,
                    estado: t.estado,
                    progreso: t.progreso,
                    tamano: t.tamano,
                    ruta: None,
                })
                .expect("alta");
            s.transferencias.push(t);
        }
        s.registro = store.listar().expect("registro");
        s.muestrear();
    });
    let con_velocidad = |rt: &Runtime<State>| -> Vec<String> {
        let dichos = textos(rt).into_iter();
        dichos
            .filter(|t| t.contains("8,6") || t.contains("1,2 MB") || t.contains("9,8"))
            .collect()
    };
    assert!(con_velocidad(&rt).len() >= 3, "{:?}", textos(&rt));

    let motores = rt.state.entorno.motores();
    motores.despertar();
    crate::la_vpn::con_una_de_muestra(&mut rt.state, false);
    motores.fijar_red(Some(rt.state.preferencias.interfaz.clone()), None);
    let panorama = rt
        .state
        .entorno
        .asa()
        .block_on(motores.panorama())
        .expect("panorama");
    runtime::aplicar(
        &mut rt.state,
        Evento::Motores(Ok((panorama, store.listar().expect("registro")))),
    );
    asentar(&mut rt);
    assert_eq!(con_velocidad(&rt), Vec::<String>::new());
    assert_eq!(rt.state.velocidad(), 0);
    assert!(rt.state.velocidades.is_empty() || rt.state.velocidades.back() == Some(&0.0));
    assert!(
        se_lee(&rt, "Tu VPN está desconectada: los torrents esperan"),
        "{:?}",
        textos(&rt)
    );
    let paradas = textos(&rt)
        .into_iter()
        .filter(|t| t.contains("La VPN elegida («Proton VPN») no está conectada"))
        .count();
    assert!(paradas >= 2, "una por torrent: {:?}", textos(&rt));
    let _ = std::fs::remove_dir_all(&base);
}

/// B4: toda frase que manda a Ajustes a por otra carpeta tiene allí su botón.
#[test]
fn la_carpeta_de_descargas_se_puede_cambiar_en_ajustes() {
    let base = std::env::temp_dir().join(format!("undaload-ui-carpeta-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let entorno =
        runtime::Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let rt = descargas(|s| {
        s.entorno = entorno;
        s.pantalla = Pantalla::Ajustes;
    });
    assert!(hay_control(&rt, "Cambiar la carpeta de descargas"));
    drop(rt);
    let _ = std::fs::remove_dir_all(&base);
}

/// C7: encendido pero sin arrancar se puede apagar.
#[test]
fn ed2k_encendido_que_no_arranca_se_ve_encendido_y_se_puede_apagar() {
    let mut rt = descargas(|s| {
        s.pantalla = Pantalla::Ajustes;
        s.preferencias.ed2k = true;
        s.amule = None;
        s.motores = vec![EngineKind::Rqbit];
    });
    alta_como_todo(&mut rt);
    rt.click("interruptor-Usar eD2k y Kad");
    assert!(!rt.state.preferencias.ed2k, "al pulsarlo se apaga");
}

/// C3: de una web no se busca a nadie que lo comparta.
#[test]
fn lo_que_viene_de_una_web_no_busca_a_quien_lo_comparta() {
    let mut rt = escena("resultados", 1120.0);
    let mut r = resultado("Don Quijote", SourceKind::Gutenberg, Category::Libros, 1, 0);
    r.hit.infohash = None;
    r.hit.descarga_directa = Some("https://ejemplo.org/quijote.epub".into());
    let alta = Alta {
        titulo: "Don Quijote".into(),
        de_la_web: true,
        ..Alta::default()
    };
    rt.state.altas.insert(r.clave(), alta);
    rt.state.abierto = Some(r);
    asentar(&mut rt);
    assert!(!se_lee(&rt, "quien lo comparte"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "Preguntando al servidor"));
}

/// C1: el aviso dice lo que ha pasado de verdad con lo que se ha pedido.
#[test]
fn al_anadir_se_dice_si_ya_se_tenia_o_si_espera_turno() {
    use undaload_engines::store::Descarga;
    let ficha = |estado| Descarga {
        infohash: "aa".into(),
        nombre: "Sintel".into(),
        motor: EngineKind::Rqbit,
        estado,
        progreso: 0.0,
        tamano: None,
        ruta: None,
    };
    for (estado, antes, dicho) in [
        (EstadoDescarga::Descargando, false, "Descarga en marcha"),
        (EstadoDescarga::EnCola, false, "En cola"),
        (EstadoDescarga::Completada, true, "Ya la tenías"),
    ] {
        let mut s = State::default();
        s.entorno
            .motores()
            .store()
            .alta(&ficha(estado))
            .expect("ficha");
        let mut alta = Alta {
            titulo: "Sintel".into(),
            ..Alta::default()
        };
        if antes {
            alta.previas.insert("aa".into());
        }
        s.altas.insert("x".into(), alta);
        s.pantalla = Pantalla::Buscar;
        let resultado = Ok("aa".to_owned());
        runtime::aplicar(
            &mut s,
            Evento::Alta {
                clave: "x".into(),
                resultado,
            },
        );
        let aviso = s.aviso.expect("se dice");
        assert!(
            aviso.texto.starts_with(dicho),
            "{estado:?}: {}",
            aviso.texto
        );
        assert_eq!(aviso.tono, Tono::Bien);
    }
}

/// C9: lo que acaba antes de que dé tiempo a verlo bajar también se cuenta.
#[test]
fn lo_que_acaba_de_golpe_tambien_se_anuncia() {
    let mut s = State::default();
    s.altas.insert(
        "x".into(),
        Alta {
            titulo: "Quijote".into(),
            ..Alta::default()
        },
    );
    let resultado = Ok("aa".to_owned());
    runtime::aplicar(
        &mut s,
        Evento::Alta {
            clave: "x".into(),
            resultado,
        },
    );
    s.anuncios.clear();
    let mut t = torrent("aa", Some(0), 100.0);
    t.estado = EstadoDescarga::Completada;
    let panorama = undaload_engines::manager::Panorama {
        motores: vec![EngineKind::Rqbit],
        filas: vec![t],
        ..Default::default()
    };
    runtime::aplicar(&mut s, Evento::Motores(Ok((panorama.clone(), Vec::new()))));
    let terminada = |s: &State| {
        s.anuncios
            .iter()
            .filter(|a| a.contains("terminada"))
            .count()
    };
    assert_eq!(terminada(&s), 1, "{:?}", s.anuncios);
    // Una vez.
    runtime::aplicar(&mut s, Evento::Motores(Ok((panorama, Vec::new()))));
    assert_eq!(terminada(&s), 1);
}

/// Luna C1: un adjunto sin tamaño lo dice.
#[test]
fn un_archivo_de_la_version_sin_tamano_lo_dice() {
    let mut rt = escena("programa", 1120.0);
    let clave = rt.state.abierto.as_ref().expect("proyecto").clave();
    if let Some(Some(Ok(Some(v)))) = rt.state.versiones.get_mut(&clave) {
        for a in &mut v.archivos {
            a.tamano = None;
        }
    }
    asentar(&mut rt);
    assert!(se_lee(&rt, "Tamaño no publicado"), "{:?}", textos(&rt));
}

/// A17: la causa que se nombra es la que de verdad manda.
#[test]
fn de_los_frenos_se_nombra_el_mas_bajo() {
    let mut s = State::default();
    s.preferencias.bajada_kib = 5120;
    s.preferencias.horario = crate::preferencias::Horas::Dia;
    s.por_horario = true;
    let causa = crate::conexion::de(&s).causa;
    assert!(causa.contains("horario"), "{causa}");
    s.preferencias.bajada_kib = 512;
    let causa = crate::conexion::de(&s).causa;
    assert!(causa.contains("512 KB/s"), "{causa}");
}

/// Mientras se pone al día, o con los datos de otra, no hay nada conectado: el lateral no puede decir «Conectado».
#[test]
fn sin_los_datos_abiertos_no_se_dice_conectado() {
    use crate::percances::{Toca, ajenos, sin_datos};
    use crate::poniendose::{Que, percance};
    let casos: [fn(&mut State); 4] = [
        |s| s.percances.push(percance(Que::SePone)),
        |s| s.percances.push(percance(Que::Tarda)),
        |s| s.percances.push(ajenos("De otra.", Toca::Salir)),
        |s| sin_datos(s, "el disco está lleno"),
    ];
    for (i, poner) in casos.into_iter().enumerate() {
        let mut rt = descargas(|_| {});
        let lo_dice = |rt: &Runtime<State>| {
            let todo = rt.elements();
            todo.iter().any(|e| e.key.as_deref() == Some("conexion"))
        };
        assert!(lo_dice(&rt));
        rt.update(|s, _| {
            poner(s);
            crate::percances::ensenar(s);
        });
        asentar(&mut rt);
        assert!(se_lee(&rt, "Modo tranquilo"), "{i}: el lateral se ve");
        assert!(!lo_dice(&rt), "{i}: {:?}", textos(&rt));
    }
}

/// A15: la frase que decía que se aplicaría al volver a abrir ya no sale, y el motor lo sabe al momento.
#[test]
fn al_elegir_una_vpn_en_ajustes_el_motor_ya_la_usa() {
    let base = std::env::temp_dir().join(format!("undaload-ui-vpn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let entorno =
        runtime::Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let mut rt = descargas(|s| {
        s.entorno = entorno;
        s.preferencias.ed2k = false;
        s.pantalla = Pantalla::Ajustes;
        s.selectores.avanzado = Some(true);
        s.selectores.tuneles = vec!["utun99".into()];
    });
    alta_como_todo(&mut rt);
    rt.state.selectores.pedido = Some(crate::vista::ajustes::Apartado::Conexion);
    seguir(&mut rt);
    rt.click_by_role("combobox", "Descargar solo por");
    seguir(&mut rt);
    rt.click_by_role("option", "utun99");
    assert_eq!(rt.state.preferencias.interfaz, "utun99");
    let video = rt.state.entorno.motores().agregar_video(
        "https://www.youtube.com/watch?v=x",
        None,
        Default::default(),
        &Default::default(),
        None,
        None,
    );
    let motivo = video.expect_err("no puede salir por otra").to_string();
    assert!(motivo.contains("VPN"), "{motivo}");
    drop(rt);
    let _ = std::fs::remove_dir_all(&base);
}

/// C5: «Ya no se comparte» se dice cuando es verdad, y no al pedirlo.
#[test]
fn que_ya_no_se_comparte_se_dice_cuando_es_verdad() {
    use undaload_brain::acciones::EnDescarga;
    let mut s = State::default();
    let mut t = torrent("aa", Some(0), 100.0);
    t.estado = EstadoDescarga::Completada;
    s.transferencias = vec![t];
    let dejar = EnDescarga::DejarDeCompartir;
    crate::torrents::pedir(&mut s, &mut rune::Tx::default(), 0, "aa", &dejar);
    assert!(s.aviso.is_none(), "aún no se sabe: {:?}", s.aviso);
    // Aquí no hay motor que la tenga: acaba mal, y eso es lo que se dice.
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while s.aviso.is_none() {
        assert!(std::time::Instant::now() < limite, "no contesta");
        std::thread::sleep(std::time::Duration::from_millis(10));
        runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
    }
    assert!(s.aviso.expect("aviso").tono.malo());
}

/// C4: si no se instala, se dice la carpeta en la que está de verdad.
#[test]
fn lo_que_no_se_instala_dice_donde_esta_de_verdad() {
    let mut rt = escena("instalar", 1120.0);
    let mut bajadas = rt.state.transferencias.iter_mut();
    let suya = bajadas.find(|t| t.infohash == "a5");
    suya.expect("la bajada").ruta = Some("/Volumes/Discos/Raíz/OBS.dmg".into());
    if let Some(Dialogo::Instalar { paso, .. }) = &mut rt.state.dialogo {
        *paso = crate::programas::Instalacion::Fallo("La firma no vale".into());
    }
    asentar(&mut rt);
    assert!(se_lee(&rt, "No se ha instalado"), "{:?}", textos(&rt));
    assert!(!se_lee(&rt, "carpeta de Programas"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "/Volumes/Discos/Raíz"), "{:?}", textos(&rt));
}

/// El que espera su turno para compartirse no dice que ya no se comparte.
#[test]
fn el_que_espera_su_turno_para_compartirse_lo_dice() {
    for ancho in [390.0, 1120.0] {
        let rt = escena("espera-para-compartirse", ancho);
        assert!(
            !rt.state.esperan_turno.is_empty(),
            "hay un torrent terminado"
        );
        assert!(
            se_lee(&rt, "spera su turno para compartirse"),
            "{ancho}: {:?}",
            textos(&rt)
        );
    }
}

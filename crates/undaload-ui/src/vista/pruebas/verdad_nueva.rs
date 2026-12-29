//! Las de [`super::verdad`] que necesitan algo que antes no existía.

use std::path::PathBuf;

use undaload_engines::verificacion::Resumen;
use undaload_sources::Category;

use super::*;
use crate::paginas::Faltan;
use crate::programas::Instalacion;
use crate::runtime::{self, Evento};
use crate::state::{SinPreguntar, Verificacion};

fn fila_de(rt: &Runtime<State>, clave: &str) -> String {
    let dicho: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains(clave))
        .filter_map(|e| e.text)
        .collect();
    dicho.join(" ")
}

/// A13: cada buscador de la persona cuenta lo suyo, y el que falla lo dice.
#[test]
fn cada_buscador_ensena_su_respuesta_y_no_la_del_otro() {
    let mut rt = escena("sin-resultados", 1120.0);
    let propio = |id: &str, nombre: &str| crate::preferencias::Indexador {
        id: id.into(),
        nombre: nombre.into(),
        base: "http://127.0.0.1:9".into(),
        apagado: false,
    };
    rt.state.preferencias.indexadores = vec![propio("a", "Uno"), propio("b", "Otro")];
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    let id = b.id;
    b.fuentes.push((SourceKind::Torznab, Respuesta::Lista(12)));
    b.buscadores = ["a", "b"]
        .map(|i| (i.to_owned(), Respuesta::Esperando))
        .to_vec();
    let (antes, fallaban) = (b.preguntadas(), b.fallidas());
    for (buscador, fin) in [
        ("a", Ok(12)),
        ("b", Err("Otro: clave incorrecta".to_owned())),
    ] {
        let buscador = buscador.to_owned();
        let evento = Evento::DeBuscador {
            busqueda: id,
            buscador,
            fin,
        };
        runtime::aplicar(&mut rt.state, evento);
    }
    rt.state.pantalla = Pantalla::Fuentes;
    asentar(&mut rt);
    let (uno, otro) = (fila_de(&rt, "fuente-Uno"), fila_de(&rt, "fuente-Otro"));
    assert!(uno.contains("12 resultados"), "{uno}");
    assert!(
        otro.contains("clave incorrecta") && !otro.contains("12"),
        "{otro}"
    );
    let b = rt.state.busqueda.as_ref().expect("búsqueda");
    assert_eq!((b.preguntadas(), b.fallidas()), (antes, fallaban + 1));
}

/// A13: por qué no se ha preguntado a una fuente, y no siempre «No trata esta categoría».
#[test]
fn cada_fuente_sin_preguntar_dice_su_motivo() {
    use crate::programas::Origen;
    type Caso = (fn(&mut State), SinPreguntar, &'static str);
    let casos: [Caso; 5] = [
        (|_| {}, SinPreguntar::Arrancando, "Aún no estaba lista"),
        (
            |s| s.fallo_ed2k = Some("El puerto está ocupado".into()),
            SinPreguntar::NoArranca,
            "No arranca",
        ),
        (
            |s| s.preferencias.interfaz = "utun9".into(),
            SinPreguntar::PorLaVpn,
            "no puede ir solo por la VPN",
        ),
        (
            |s| s.preferencias.proxy.encendido = true,
            SinPreguntar::PorLaVpn,
            "o el proxy",
        ),
        (
            |s| {
                s.categoria = Some(Category::Programas);
                s.origen = Origen::Abierto;
            },
            SinPreguntar::Origen,
            "No es del origen que has elegido",
        ),
    ];
    for (preparar, motivo, dicho) in casos {
        let mut rt = descargas(|s| {
            s.preferencias.ed2k = true;
            s.motores = vec![EngineKind::Rqbit];
            preparar(s);
        });
        crate::runtime::lanzar(&mut rt.state, "gutenberg", Default::default());
        let b = rt.state.busqueda.as_ref().expect("búsqueda");
        assert!(
            b.sin_preguntar.contains(&(SourceKind::Ed2k, motivo)),
            "{motivo:?}: {:?}",
            b.sin_preguntar
        );
        rt.state.pantalla = Pantalla::Fuentes;
        asentar(&mut rt);
        let fila = fila_de(&rt, &format!("fuente-{}", SourceKind::Ed2k.label()));
        assert!(fila.contains(dicho), "{motivo:?}: {fila}");
    }
}

/// Kad no se queda fuera sin decirlo: con resultados y sin ellos, una línea y su botón.
#[test]
fn en_privado_se_dice_que_kad_va_aparte_y_se_puede_pedir() {
    use crate::state::KadAparte;
    for nombre in ["kad-aparte", "kad-aparte-sin-nada"] {
        let mut rt = escena(nombre, 1120.0);
        asentar(&mut rt);
        assert!(
            se_lee(&rt, "Kad no puede ir por Tor"),
            "{nombre}: {:?}",
            textos(&rt)
        );
        rt.click("kad-aparte-boton");
        asentar(&mut rt);
        let kad = |rt: &Runtime<State>| rt.state.busqueda.as_ref().expect("búsqueda").kad;
        assert_ne!(kad(&rt), KadAparte::Falta, "{nombre}: se ha pedido");
    }
    let mut rt = escena("kad-aparte-hecho", 1120.0);
    asentar(&mut rt);
    for siempre in [true, false] {
        rt.click("kad-aparte-boton");
        asentar(&mut rt);
        assert_eq!(rt.state.preferencias.kad_en_privado, siempre);
    }
    rt.state.busqueda.as_mut().expect("búsqueda").kad = KadAparte::NoToca;
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Kad"), "fuera de la privada, nada");
}

/// Lo de eD2k se busca por Tor y no se baja por él: se lee antes de pulsar.
#[test]
fn en_privado_la_ficha_de_uno_de_ed2k_dice_que_no_va_por_tor() {
    for privada in [true, false] {
        let mut rt = escena("detalle", 1120.0);
        rt.state.preferencias.privada = privada;
        let r = rt.state.abierto.as_mut().expect("ficha");
        r.hit.source = SourceKind::Ed2k;
        asentar(&mut rt);
        assert_eq!(se_lee(&rt, "Esto no puede ir por Tor"), privada);
    }
}

/// A13: tras el último intento ya no se promete otro.
#[test]
fn una_fuente_rendida_no_promete_reintentarse() {
    let mut rt = escena("sin-resultados", 1120.0);
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    let (id, kind) = (b.id, b.fuentes[0].0);
    b.fuentes[0].1 = Respuesta::Fallo(crate::consultor::CAIDA.into());
    rt.state.pantalla = Pantalla::Fuentes;
    asentar(&mut rt);
    let clave = format!("fuente-{}", kind.label());
    assert!(fila_de(&rt, &clave).contains("se reintenta sola"));
    runtime::aplicar(&mut rt.state, Evento::Rendida(id, kind));
    asentar(&mut rt);
    let fila = fila_de(&rt, &clave);
    assert!(
        fila.contains("no responde") && !fila.contains("reintenta"),
        "{fila}"
    );
}

/// A14: si eD2k no estaba listo, se dice en vez de dar por hecho que tampoco lo tiene.
#[test]
fn sin_nada_se_dice_que_a_ed2k_no_se_le_pregunto() {
    let mut rt = escena("sin-resultados", 1120.0);
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    b.sin_preguntar
        .push((SourceKind::Ed2k, SinPreguntar::Arrancando));
    asentar(&mut rt);
    assert!(se_lee(&rt, "eD2k aún no estaba listo"), "{:?}", textos(&rt));
}

/// Con eD2k aún por arrancar se le pregunta igual, y mientras no acabe la búsqueda dice que sigue.
#[test]
fn con_ed2k_por_arrancar_la_busqueda_no_se_da_por_acabada() {
    let mut rt = descargas(|s| {
        let base = undaload_engines::store::Store::en_memoria().expect("base");
        let motores =
            undaload_engines::manager::EngineManager::nueva(base).esperando_a_tener_algo();
        assert!(motores.aplazar_ed2k());
        s.entorno.motores = std::sync::Arc::new(motores);
        s.preferencias.ed2k = true;
    });
    runtime::lanzar(&mut rt.state, "gutenberg", Default::default());
    assert!(!rt.state.entorno.motores.en_espera());
    let b = rt.state.busqueda.as_ref().expect("búsqueda");
    assert!(b.ed2k_pendiente(), "{:?}", b.sin_preguntar);
}

fn bajado(evento: impl FnOnce(&mut State)) -> State {
    let registro = vec![undaload_engines::store::Descarga {
        infohash: "aa".into(),
        nombre: "App".into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: None,
        ruta: Some("/tmp/App.zip".into()),
    }];
    let mut s = State {
        registro,
        ..State::default()
    };
    evento(&mut s);
    s
}

fn pedir_instalar(s: &mut State) {
    let evento = Evento::ProyectoBajado {
        clave: "p".into(),
        del_proyecto: "p".into(),
        id: "aa".into(),
        instalar: true,
    };
    runtime::aplicar(s, evento);
}

/// B5: con el programa ya bajado y limpio, «Instalar» instala; y si aún baja, se recuerda al reabrir.
#[test]
fn instalar_lo_que_ya_estaba_bajado_empieza_en_el_acto() {
    let limpia = || Verificacion::Hecha(Resumen::default());
    let s = bajado(|s| {
        s.verificaciones.insert("aa".into(), limpia());
        pedir_instalar(s);
    });
    assert!(
        matches!(s.dialogo, Some(Dialogo::Instalar { .. })),
        "se abre"
    );
    assert!(s.por_instalar.is_empty());
    // Lo que no es de fiar no se abre, y se dice.
    let s = bajado(|s| {
        s.verificaciones
            .insert("aa".into(), Verificacion::Fallo("no se lee".into()));
        pedir_instalar(s);
    });
    assert!(s.dialogo.is_none() && s.aviso.expect("aviso").texto.contains("No se instala"));
    // Aún sin analizar: queda apuntado también en el disco, y sigue solo cuando acaba.
    let mut s = bajado(pedir_instalar);
    assert!(s.dialogo.is_none());
    assert!(s.preferencias.por_instalar.contains("aa"));
    runtime::aplicar(&mut s, Evento::Verificacion("aa".into(), limpia()));
    assert!(matches!(s.dialogo, Some(Dialogo::Instalar { .. })));
    assert!(s.preferencias.por_instalar.is_empty());
}

/// Con las tres cosas —es el archivo publicado, sale limpio y Apple lo ha revisado— no se pregunta otra vez. Si falta una,
/// se pregunta y se dice cuál.
#[test]
fn instalar_solo_vuelve_a_preguntar_si_falta_algo_y_dice_que() {
    use undaload_engines::instalar::{Firma, Preparada};
    use undaload_engines::recibo::Recibo;
    let (buena, otra) = ("a".repeat(64), "b".repeat(64));
    let apple = || Firma::Notarizada("Ana Faro".into());
    let limpia = || Verificacion::Hecha(Resumen::default());
    // Publica esa huella, el paquete tiene la otra, y queda así.
    let queda = |publica: Option<&str>, firma: Firma, antes: Option<&str>, limpio: bool| {
        let mut s = bajado(|s| {
            let bien = if limpio {
                limpia()
            } else {
                Verificacion::Fallo("no se lee".into())
            };
            s.verificaciones.insert("aa".into(), bien);
            let recibo = Recibo {
                huella_publicada: publica.map(str::to_owned),
                ..Recibo::default()
            };
            let guardado = s.entorno.motores().store().guardar_recibo("aa", &recibo);
            guardado.expect("recibo");
            s.dialogo = Some(Dialogo::Instalar {
                id: "aa".into(),
                nombre: "Faro.dmg".into(),
                paso: Instalacion::Mirando,
            });
        });
        let p = Preparada::de_muestra("Faro", "2.0", firma, antes).de_un_paquete(&buena);
        crate::programas::recibir_paso(&mut s, "aa", Instalacion::Lista(Box::new(p)));
        s
    };
    let pregunta = |s: &State| match &s.dialogo {
        Some(Dialogo::Instalar { paso, .. }) => match paso {
            Instalacion::Lista(p) => crate::programas::duda(s, "aa", p),
            Instalacion::Copiando => None,
            otro => panic!("{otro:?}"),
        },
        otro => panic!("{otro:?}"),
    };
    let bien = queda(Some(&buena), apple(), None, true);
    assert_eq!(pregunta(&bien), None);
    let firma = crate::programas::visto::quien_la_firma(&bien, "aa").expect("se dice quién");
    assert!(firma.contains("Ana Faro"), "{firma}");
    let actualiza = queda(Some(&buena), apple(), Some("1.0"), true);
    assert_eq!(pregunta(&actualiza), None, "la misma firma la actualiza");

    use crate::programas::Duda;
    let casos = [
        (Some(&*otra), apple(), true, Duda::OtraHuella),
        (Some(&*otra), Firma::Anonima, true, Duda::OtraHuella),
        (None, apple(), true, Duda::SinHuella),
        (
            Some("d41d8cd98f00b204e9800998ecf8427e"),
            apple(),
            true,
            Duda::SinHuella,
        ),
        (
            Some(&*buena),
            Firma::Identificada("Ana Faro".into()),
            true,
            Duda::Firma,
        ),
        (Some(&*buena), Firma::Anonima, true, Duda::Firma),
        (Some(&*buena), apple(), false, Duda::Analisis),
    ];
    for (publica, firma, limpio, falta) in casos {
        let s = queda(publica, firma, None, limpio);
        assert_eq!(pregunta(&s), Some(falta));
    }
    for d in [Duda::SinHuella, Duda::OtraHuella, Duda::Analisis] {
        assert!(d.dicho().is_some(), "{d:?} se dice");
    }
    // Si ha cerrado el cuadro mientras se miraba, no se instala a sus espaldas.
    let mut s = queda(None, apple(), None, true);
    s.dialogo = None;
    let p = Preparada::de_muestra("Faro", "2.0", apple(), None).de_un_paquete(&buena);
    crate::programas::recibir_paso(&mut s, "aa", Instalacion::Lista(Box::new(p)));
    assert!(s.dialogo.is_none() && crate::programas::visto::quien_la_firma(&s, "aa").is_none());
}

/// B22: solo se descomprime lo que acaba de terminar, no lo que se repasa al abrir.
#[test]
fn al_repasar_lo_antiguo_no_se_descomprime_otra_vez() {
    for (ya_mirada, abre) in [(true, false), (false, true)] {
        let base = std::env::temp_dir().join(format!(
            "undaload-ui-zip-{ya_mirada}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("dentro")).expect("carpeta");
        std::fs::write(base.join("dentro/a.txt"), "hola").expect("archivo");
        let zip = base.join("Cosas.zip");
        let hecho = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k"])
            .args([&base.join("dentro"), &zip])
            .status()
            .expect("ditto");
        assert!(hecho.success());
        let mut s = bajado(|s| {
            s.registro[0].ruta = Some(zip.display().to_string());
            s.preferencias.descomprimir = true;
        });
        if ya_mirada {
            let hecho = undaload_engines::store::EstadoAnalisis {
                infohash: "aa".into(),
                terminado: true,
                esperados: 1,
                mirados: 1,
                errores: Vec::new(),
            };
            s.entorno
                .motores()
                .store()
                .guardar_analisis(&hecho)
                .expect("análisis");
        }
        runtime::aplicar(
            &mut s,
            Evento::Verificacion("aa".into(), Verificacion::Analizando),
        );
        let limpia = Verificacion::Hecha(Resumen::default());
        runtime::aplicar(&mut s, Evento::Verificacion("aa".into(), limpia));
        let limite = std::time::Instant::now() + std::time::Duration::from_millis(1_500);
        while !base.join("Cosas").exists() && std::time::Instant::now() < limite {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(base.join("Cosas").exists(), abre, "ya mirada: {ya_mirada}");
        drop(s);
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// B18: la misma pregunta venga por donde venga, en cuanto se sabe cuánto ocupa.
#[test]
fn lo_que_no_cabe_se_pregunta_venga_por_donde_venga() {
    const GB: u64 = 1_000_000_000;
    let base = std::env::temp_dir().join(format!("undaload-ui-cabe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let torrente = |nombre: &str| {
        // 40 GB en piezas de 1 GiB: solo el índice, sin los datos.
        let piezas = 38;
        let mut datos = format!(
            "d4:infod6:lengthi{}e4:name{}:{nombre}12:piece lengthi{}e6:pieces{}:",
            40 * GB,
            nombre.len(),
            1_u64 << 30,
            piezas * 20
        )
        .into_bytes();
        datos.extend(vec![7; piezas * 20]);
        datos.extend(b"ee");
        let ruta = base.join(format!("{nombre}.torrent"));
        std::fs::write(&ruta, datos).expect("torrent");
        ruta
    };
    let (uno, dos) = (torrente("uno"), torrente("dos"));
    let pegar = |s: &mut State, texto: String| {
        s.dialogo = Some(Dialogo::Anadir {
            texto: rune::TextEdit::new(&texto),
            carpeta: None,
        });
        runtime::anadir(s);
    };
    type Entrada<'a> = (&'a str, Box<dyn Fn(&mut State) + 'a>);
    let entradas: Vec<Entrada> = vec![
        (
            "un .torrent",
            Box::new(|s| pegar(s, uno.display().to_string())),
        ),
        (
            "varios",
            Box::new(|s| pegar(s, format!("{}\n{}", uno.display(), dos.display()))),
        ),
        (
            "un archivo de una web",
            Box::new(|s| {
                let url = "https://ejemplo.org/disco.iso".to_owned();
                let archivo = QueHay::Archivo {
                    nombre: Some("disco.iso".into()),
                    tamano: Some(40 * GB),
                    sha256: None,
                    google_sin_analizar: false,
                };
                s.pagina = Some(Pagina::nueva(url, Some(Ok(archivo))));
                crate::paginas::bajar(s, None, false);
            }),
        ),
        (
            "un programa",
            Box::new(|s| {
                let mut rt = escena("programa", 1120.0);
                let r = rt.state.abierto.take().expect("proyecto");
                let mut versiones = std::mem::take(&mut rt.state.versiones);
                if let Some(Some(Ok(Some(v)))) = versiones.get_mut(&r.clave()) {
                    for a in &mut v.archivos {
                        a.tamano = Some(40 * GB);
                    }
                }
                s.versiones = versiones;
                crate::programas::bajar(s, &r, crate::programas::Que::ParaMac, false);
            }),
        ),
    ];
    for (cual, anadir) in entradas {
        let mut s = State {
            disco: Some((10 * GB, 500 * GB)),
            ..State::default()
        };
        anadir(&mut s);
        assert!(
            matches!(&s.dialogo, Some(Dialogo::NoCabe { tamano, .. }) if *tamano >= 40 * GB),
            "{cual}: {:?}",
            s.dialogo
        );
        assert!(s.altas.is_empty(), "{cual}: no se ha empezado nada");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// B20: de una lista se dice cuántos han entrado y cuáles no, y no lo tapa el fin del alta.
#[test]
fn de_una_lista_se_dice_cuales_no_han_entrado() {
    let mut s = State::default();
    s.altas.insert("lista".into(), Alta::default());
    let falta = |t: &str| {
        (
            format!("ftp://{t}"),
            t.to_owned(),
            "solo se admite https".to_owned(),
        )
    };
    let faltan = Faltan {
        de: 3,
        cuales: vec![falta("Dos")],
    };
    runtime::aplicar(&mut s, Evento::Faltan("lista".into(), faltan));
    let fin = Evento::Alta {
        clave: "lista".into(),
        resultado: Ok("video:1".into()),
    };
    runtime::aplicar(&mut s, fin);
    let aviso = s.aviso.as_ref().expect("aviso");
    assert_eq!(
        (aviso.texto.as_str(), aviso.tono.malo()),
        ("Se han añadido 2 de 3", true)
    );
    assert!(aviso.detalle.contains("Dos"), "{}", aviso.detalle);
    let suya = &s.altas["ftp://Dos"];
    assert_eq!(suya.fallo.as_deref(), Some("solo se admite https"));
}

/// B16: lo que no entra de la carpeta vigilada se dice, y sigue a la vista después del aviso.
#[test]
fn lo_que_no_entra_de_la_carpeta_vigilada_se_dice_y_queda_a_la_vista() {
    let mut rt = descargas(|s| {
        s.pantalla = Pantalla::Ajustes;
        s.preferencias.vigilar = true;
    });
    let roto = PathBuf::from("/tmp/roto.torrent");
    let motivo = "El archivo no es válido".to_owned();
    runtime::aplicar(&mut rt.state, Evento::NoRecogido(roto.clone(), motivo));
    let aviso = rt.state.aviso.take().expect("aviso");
    assert!(aviso.texto.contains("el archivo no es válido") && aviso.detalle.contains("roto"));
    runtime::aplicar(&mut rt.state, Evento::SinRecoger(vec![roto]));
    asentar(&mut rt);
    assert!(
        se_lee(&rt, "«roto.torrent» no se ha podido añadir"),
        "{:?}",
        textos(&rt)
    );
}

/// B21: donde el vídeo va en su propia ventana no se ofrece la tele.
#[test]
fn sin_reproductor_de_dentro_no_se_ofrece_la_tele() {
    let base = std::env::temp_dir().join(format!("undaload-ui-tele-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let entorno =
        runtime::Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let mut s = State {
        entorno,
        ..State::default()
    };
    assert!(
        crate::reproduccion::hay_tele(&s),
        "aún sin instalar se da por hecho"
    );
    let listo = undaload_engines::componentes::EstadoComponente::Listo;
    s.componentes.insert(
        undaload_engines::componentes::Componente::Reproductor,
        listo,
    );
    assert!(!crate::reproduccion::hay_tele(&s));
    drop(s);
    let _ = std::fs::remove_dir_all(&base);
}

/// C8: uniendo un vídeo no entra ni un byte, y dormido no acabaría.
#[test]
fn no_se_duerme_con_algo_en_marcha_aunque_no_entre_nada() {
    let mut s = State::default();
    let mut t = torrent("a", Some(0), 60.0);
    t.motor = EngineKind::Video;
    s.transferencias = vec![t];
    assert!(runtime::algo_en_marcha(&s));
    // Lo que nadie comparte puede tardar días.
    s.motivos
        .insert("a".into(), "Todavía nadie lo comparte".into());
    assert!(!runtime::algo_en_marcha(&s));
    s.motivos.clear();
    s.transferencias[0].estado = EstadoDescarga::Pausada;
    assert!(!runtime::algo_en_marcha(&s));
}

/// Con el Mac dormido, a quien se está llevando algo se le corta sin saber por qué.
#[test]
fn no_se_duerme_mientras_se_manda_o_se_recibe() {
    use crate::carpetas::taller::Llegada;
    use undaload_casa::vecindad::Marcha;
    let vale = |nombre: &str, cambia: fn(&mut State)| {
        let mut rt = escena(nombre, 1120.0);
        rt.state.transferencias.clear();
        cambia(&mut rt.state);
        runtime::algo_de_mano_en_mano(&rt.state)
    };
    let marcha = |s: &mut State, como: Marcha| s.casa.gente.traslados[0].marcha = como;
    assert!(vale("casa-mandando", |_| {}));
    assert!(!vale("casa-esperando", |_| {}), "puede no contestar nunca");
    assert!(!vale("casa-con-gente", |_| {}));
    let mut rt = escena("casa-mandando", 1120.0);
    marcha(&mut rt.state, Marcha::Hecho);
    assert!(!runtime::algo_de_mano_en_mano(&rt.state));

    let sin_moviles = |s: &mut State| s.casa.web.dentro.clear();
    assert!(vale("casa-se-lo-llevan", sin_moviles));
    assert!(!vale("casa-se-lo-llevan", |s| {
        s.casa.web.dentro.clear();
        s.casa.web.llevan = vec![100];
    }));
    assert!(vale("casa-rezagados", sin_moviles));
    assert!(
        vale("casa-moviles", |_| {}),
        "un móvil con la página abierta"
    );
    assert!(!vale("casa-moviles", sin_moviles));
    // Lo de otro cuenta con él al otro lado: esperando a que vuelva se pasarían días.
    assert!(vale("carpetas-de-otro-bajando", |s| {
        for c in &mut s.carpetas.foto.recibidas {
            (c.llegada, c.llega) = (Llegada::Bajando, true);
        }
    }));
    assert!(!vale("carpetas-de-otro-bajando", |s| {
        s.carpetas.foto.suyas.clear();
        s.carpetas
            .foto
            .recibidas
            .iter_mut()
            .for_each(|c| c.llega = false);
    }));
}

/// C11: dos archivos de la misma versión, dos altas.
#[test]
fn dos_archivos_de_la_misma_version_se_piden_a_la_vez() {
    let mut rt = escena("programa", 1120.0);
    let r = rt.state.abierto.clone().expect("proyecto");
    let archivos = match rt.state.versiones.get(&r.clave()) {
        Some(Some(Ok(Some(v)))) => v.archivos.clone(),
        otra => panic!("{otra:?}"),
    };
    assert!(archivos.len() >= 2);
    rt.state.altas.clear();
    for a in archivos.iter().take(2) {
        let que = crate::programas::Que::Archivo(a.clone());
        crate::programas::bajar(&mut rt.state, &r, que, false);
    }
    assert_eq!(rt.state.altas.len(), 2);
}

/// B4: al cambiar de carpeta con cosas dentro se pregunta, y la elección se guarda.
#[test]
fn al_cambiar_de_carpeta_se_pregunta_que_se_hace_con_lo_de_antes() {
    let base = std::env::temp_dir().join(format!("undaload-ui-mudar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (datos, vieja, nueva) = (base.join("datos"), base.join("vieja"), base.join("nueva"));
    let abrir = || State {
        entorno: runtime::Entorno::en(&datos, &vieja).expect("entorno"),
        ..State::default()
    };
    let mut s = abrir();
    s.preferencias.ed2k = false;
    let libro = vieja.join("a.epub");
    std::fs::write(&libro, "hola").expect("libro");
    let ficha = undaload_engines::store::Descarga {
        infohash: "aa".into(),
        nombre: "a.epub".into(),
        motor: EngineKind::Amule,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(4),
        ruta: Some(libro.display().to_string()),
    };
    s.entorno.motores().store().alta(&ficha).expect("ficha");
    runtime::proponer_carpeta(&mut s, nueva.clone());
    assert!(
        matches!(&s.dialogo, Some(Dialogo::Mudar { cuantas: 1, .. })),
        "{:?}",
        s.dialogo
    );
    assert_eq!(
        s.entorno.carpeta_de_descargas(),
        vieja,
        "aún no se ha dicho que sí"
    );
    runtime::cambiar_carpeta(&mut s, nueva.clone(), false);
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.entorno.motores().carpeta_general().as_deref() != Some(&*nueva) {
        assert!(std::time::Instant::now() < limite, "no cambia");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(libro.exists(), "lo de antes no se toca");
    assert!(
        s.preferencias.destinos.contains(&vieja),
        "y se puede seguir analizando"
    );
    drop(s);
    // La app se ha cerrado antes de guardarlo en sus ajustes, y aun así vale la elegida para todos.
    let s = abrir();
    assert_eq!(s.entorno.carpeta_de_descargas(), nueva);
    let motores = s.entorno.motores();
    assert_eq!(motores.carpeta_general().as_deref(), Some(&*nueva));
    let pendiente = motores.store().carpeta_por_asentar();
    assert_eq!(pendiente.expect("leer"), None, "ya consta en los ajustes");
    drop((s, motores));
    // Y si hoy no está su disco, se abre igual.
    let ajustes = datos.join("ajustes.json");
    let mut p = crate::preferencias::Preferencias::leer(&ajustes);
    assert_eq!(p.carpeta, nueva);
    p.carpeta = "/Volumes/no-esta-puesto/Undaload".into();
    p.guardar(&ajustes).expect("ajustes");
    drop(abrir());
    let _ = std::fs::remove_dir_all(&base);
}

/// Los botones de un cuadro caben también en estrecho: uno cortado no se puede pulsar.
#[test]
fn ningun_boton_de_un_cuadro_se_sale_en_estrecho() {
    let mut fallos = Vec::new();
    for (nombre, _) in crate::escenas::elegidas() {
        let rt = escena(nombre, 390.0);
        let elementos = rt.elements();
        let cuadro = elementos
            .iter()
            .position(|e| e.key.as_deref() == Some("dialogo"));
        let Some(i) = cuadro else { continue };
        let [x, _, w, _] = elementos[i].rect;
        let dentro = |e: &ElementInfo| {
            std::iter::successors(e.parent, |p| elementos[*p].parent).any(|p| p == i)
        };
        fallos.extend(
            elementos
                .iter()
                .filter(|e| es_control(e) && a_la_vista(e) && dentro(e))
                .filter(|e| e.rect[0] < x - 1.0 || e.rect[0] + e.rect[2] > x + w + 1.0)
                .map(|e| format!("{nombre}: {:?} {:?}", e.accessible_name, e.rect)),
        );
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// La persona elige en cuáles de las que trae la app se busca: a la apagada no se le pregunta, y se dice.
#[test]
fn a_una_fuente_apagada_no_se_le_pregunta() {
    let mut rt = escena("fuentes-apagadas", 1120.0);
    asentar(&mut rt);
    assert!(se_lee(&rt, "Todas apagadas"), "{:?}", textos(&rt));
    // Otra, con su interruptor; y toda una familia, con el suyo.
    let apagadas = |rt: &Runtime<State>| rt.state.preferencias.fuentes_apagadas.len();
    assert_eq!(apagadas(&rt), 3);
    traer_a_la_vista(&mut rt, "encender-librivox");
    rt.click("encender-librivox");
    asentar(&mut rt);
    assert_eq!(apagadas(&rt), 4);
    traer_a_la_vista(&mut rt, "encender-familia-Android");
    rt.click("encender-familia-Android");
    asentar(&mut rt);
    assert_eq!(apagadas(&rt), 2, "vuelven las dos de Android");

    rt.state.categoria = Some(Category::Libros);
    crate::runtime::lanzar(&mut rt.state, "gutenberg", Default::default());
    let b = rt.state.busqueda.as_ref().expect("búsqueda");
    for kind in [SourceKind::Gutenberg, SourceKind::LibriVox] {
        assert!(b.sin_preguntar.contains(&(kind, SinPreguntar::Apagada)));
        assert!(b.fuentes.iter().all(|(k, _)| *k != kind), "{kind:?}");
    }
    assert!(
        b.fuentes
            .iter()
            .any(|(k, _)| *k == SourceKind::InternetArchive)
    );
    assert!(
        b.lo_que_falta().contains("2 fuentes que tienes apagadas"),
        "{}",
        b.lo_que_falta()
    );
}

use super::*;
use crate::compartir::OpcionesCompartir;
use crate::manager::pruebas::gestor;
use crate::store::{Descarga, Store};

fn base(que: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("undaload-fondo-{que}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    base.canonicalize().expect("sin enlaces")
}

fn abrir(base: &Path) -> EngineManager {
    EngineManager::nueva(Store::abrir(&base.join("u.db")).expect("base"))
        .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"))
}

fn de(rastreadores: &[&str], privado: bool) -> OpcionesCompartir {
    OpcionesCompartir {
        nombre: None,
        trackers: rastreadores.iter().map(|r| (*r).to_owned()).collect(),
        privado,
        en_ed2k: false,
        ..OpcionesCompartir::default()
    }
}

async fn uno(m: &EngineManager, base: &Path, opciones: OpcionesCompartir) -> String {
    let suyo = base.join("mio.bin");
    std::fs::write(&suyo, vec![3_u8; 300_000]).expect("archivo");
    m.compartir(&suyo, opciones)
        .await
        .expect("compartir")
        .infohash
}

#[tokio::test]
async fn el_orden_y_lo_que_se_quita_se_recuerdan_al_reabrir() {
    let base = base("orden");
    let m = abrir(&base);
    let (uno_, otro) = (
        "udp://uno.example:80/announce",
        "udp://otro.example:80/announce",
    );
    let id = uno(&m, &base, de(&[uno_, otro], false)).await;
    m.bajar_en_orden(&id, true).await.expect("en orden");
    m.quitar_rastreador(&id, "otro.example")
        .await
        .expect("quitar");
    assert!(m.quitar_rastreador(&id, "otro.example").await.is_err());
    m.cerrar().await;
    drop(m);

    let m = abrir(&base);
    let motor = m.rqbit().await.expect("motor");
    let sesion = motor.session();
    let id_suyo = crate::rqbit::hash_o_id(&id).expect("huella");
    assert!(sesion.get(id_suyo).expect("está").piece_order().sequential);
    let (quedan, _) = motor.rastreadores_de(&id).expect("rastreadores");
    assert_eq!(quedan, [uno_]);
    // Volver a añadirlo no devuelve el quitado, y suma el que no tenía.
    let suma = [
        otro.to_owned(),
        "https://tercero.example/announce".to_owned(),
    ];
    assert_eq!(m.sumar_los_suyos(&motor, &id, &suma).await, 1);
    // Si lo pone la persona, vuelve.
    assert_eq!(m.anadir_rastreadores(&id, otro).await.expect("poner"), 1);
    assert!(
        m.store()
            .ajustes_torrent(&id)
            .expect("ajustes")
            .quitados
            .is_empty()
    );
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(base);
}

#[tokio::test]
async fn el_torrent_que_se_guarda_dice_si_lleva_una_clave() {
    let base = base("suelto");
    let m = abrir(&base);
    let id = uno(&m, &base, de(&["udp://uno.example:80/announce"], false)).await;
    let suelto = m.torrent_suelto(&id).await.expect("suelto");
    assert_eq!(
        (suelto.nombre.as_str(), suelto.con_clave),
        ("mio.bin.torrent", false)
    );
    let leido = librqbit::torrent_from_bytes(&suelto.bytes).expect("vale");
    assert_eq!(leido.info_hash.as_string(), id);

    let privado = "https://sitio.example/0123456789abcdef0123/announce";
    let id = uno(&m, &base, de(&[privado], true)).await;
    assert!(m.torrent_suelto(&id).await.expect("suelto").con_clave);
    let no = m.quitar_rastreador(&id, "sitio.example").await;
    assert!(no.is_err_and(|e| e.to_string().contains("privado")));
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(base);
}

/// Sin ninguno se buscaría por la red normal, con la dirección a la vista.
#[tokio::test]
async fn a_lo_que_va_solo_por_i2p_no_se_le_quita_el_ultimo_rastreador() {
    let base = base("ultimo-i2p");
    let m = abrir(&base);
    let suyos = ["http://uno.i2p/announce", "http://dos.i2p/announce"];
    let id = uno(&m, &base, de(&suyos, false)).await;
    m.quitar_rastreador(&id, "uno.i2p")
        .await
        .expect("queda otro");
    let no = m.quitar_rastreador(&id, "dos.i2p").await;
    assert!(no.is_err_and(|e| e.to_string().contains("I2P")));
    let motor = m.rqbit().await.expect("motor");
    let (quedan, _) = motor.rastreadores_de(&id).expect("rastreadores");
    assert_eq!(quedan, [suyos[1]]);
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(base);
}

/// Solo cuenta lo justo, y volver a pedir algo de ella le da otra hora.
#[test]
fn compartiendo_lo_justo_lo_que_nadie_pide_se_para() {
    let m = EngineManager::nueva(Store::en_memoria().expect("base"));
    let mut fila = Transferencia {
        infohash: "a".repeat(40),
        subido: Some(10),
        ..crate::manager::pruebas::fila_amule("", EstadoDescarga::Completada)
    };
    let hoy = Instant::now();
    let luego = |horas: f64| hoy + SIN_PEDIDOS.mul_f64(horas);
    assert!(!m.nadie_la_pide(&fila, hoy) && !m.nadie_la_pide(&fila, luego(3.0)));
    m.fijar_reparto(Reparto::LoJusto);
    assert!(!m.nadie_la_pide(&fila, hoy) && !m.nadie_la_pide(&fila, luego(0.9)));
    fila.subido = Some(20);
    assert!(!m.nadie_la_pide(&fila, luego(1.1)));
    assert!(m.nadie_la_pide(&fila, luego(2.2)));
}

#[tokio::test]
async fn lo_propio_se_supersiembra_solo_si_se_pide_compartir_todo_lo_posible() {
    let base = base("super");
    let m = abrir(&base);
    let id = uno(&m, &base, de(&[], false)).await;
    let motor = m.rqbit().await.expect("motor");
    let limite = Instant::now() + Duration::from_secs(20);
    while motor.listar()[0].estado != EstadoDescarga::Completada {
        assert!(Instant::now() < limite, "no acaba de comprobarse");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let suyo = crate::rqbit::hash_o_id(&id).expect("huella");
    let esta = || motor.session().get(suyo).expect("está").super_seeding();
    for (reparto, super_) in [
        (Reparto::Normal, false),
        (Reparto::TodoLoPosible, true),
        (Reparto::LoJusto, false),
    ] {
        m.fijar_reparto(reparto);
        m.repasar_supersiembra(&motor.listar());
        assert_eq!(esta(), super_, "{reparto:?}");
    }
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(base);
}

#[tokio::test]
async fn con_quien_no_se_habla_se_reconoce_de_cualquier_forma() {
    let base = base("vetado");
    let m = gestor(&base);
    let ip = m.no_hablar_con("203.0.113.9:6881").expect("vetar");
    assert_eq!(ip.to_string(), "203.0.113.9");
    m.no_hablar_con("[2001:db8::1]:6881")
        .expect("también por IPv6");
    assert!(m.no_hablar_con("alguien").is_err());
    m.volver_a_hablar_con(ip);
    assert_eq!(candado(&m.inner.a_fondo.vetados).len(), 1);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn no_se_comparte_entera_la_carpeta_de_la_persona() {
    let casa = PathBuf::from(std::env::var_os("HOME").expect("casa"));
    for no in [
        PathBuf::from("/"),
        casa.clone(),
        casa.join("Library"),
        casa.join("Library/Mail"),
    ] {
        assert!(no_se_comparte(&no).is_some(), "{}", no.display());
    }
    let base = base("carpeta");
    assert_eq!(no_se_comparte(&base), None);
    assert!(no_se_comparte(&base.join("no está")).is_some());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn las_carpetas_de_la_persona_no_se_apuntan_entre_las_que_amule_puede_escribir() {
    let base = base("mias");
    let suya = base.join("Mis discos");
    amuled::guardar_carpetas_mias(&base, std::slice::from_ref(&suya)).expect("guardar");
    assert_eq!(amuled::carpetas_mias(&base), [suya]);
    assert!(amuled::guardar_carpetas_mias(&base, &[PathBuf::from("a\nb")]).is_err());
    let _ = std::fs::remove_dir_all(base);
}

/// La nota y la prioridad van a aMule como las espera, y de otra red se dice que no.
#[tokio::test]
async fn a_lo_que_no_es_de_ed2k_no_se_le_pone_nota() {
    let m = EngineManager::nueva(Store::en_memoria().expect("base"));
    let id = "b".repeat(40);
    m.store()
        .alta(&Descarga {
            infohash: id.clone(),
            nombre: "x".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: None,
        })
        .expect("alta");
    assert!(m.opinar(&id, 5, "bien").await.is_err());
    assert!(m.priorizar_en_ed2k(&id, Prioridad::Alta).await.is_err());
}

/// Su `ETag` y lo que trae.
type Version = (&'static str, Vec<u8>);

/// Una web con un archivo que se puede cambiar, y que dice cuál es con su `ETag`.
fn web_que_cambia() -> (String, std::sync::Arc<Mutex<Version>>) {
    use std::io::Write as _;
    let da = std::sync::Arc::new(Mutex::new(("uno", b"primera".to_vec())));
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/libro.pdf", escucha.local_addr().expect("puerto"));
    let suyo = da.clone();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            if crate::manager::pruebas::leer_peticion(&mut flujo).is_none() {
                continue;
            }
            let (marca, datos) = candado(&suyo).clone();
            let _ = write!(
                flujo,
                "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nETag: \"{marca}\"\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                datos.len()
            );
            let _ = flujo.write_all(&datos);
        }
    });
    (url, da)
}

#[tokio::test]
async fn si_en_su_web_hay_otra_se_baja_y_la_de_antes_se_queda() {
    let base = base("version");
    let m = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_directas_de_prueba(&base.join("directas"));
    let (url, da) = web_que_cambia();
    let id = m
        .agregar_directa(&url, Some("libro.pdf"), Some(base.clone()))
        .expect("alta");
    let suyo = base.join("libro.pdf");
    let hasta = |que: &'static [u8]| {
        let suyo = suyo.clone();
        async move {
            let limite = Instant::now() + Duration::from_secs(60);
            while std::fs::read(&suyo).ok().as_deref() != Some(que) {
                assert!(Instant::now() < limite, "no llega");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    };
    hasta(b"primera").await;
    m.panorama().await.expect("se apunta");
    // El archivo ya está entero un instante antes de darse por terminada.
    let limite = Instant::now() + Duration::from_secs(60);
    let igual = loop {
        match m.bajar_la_nueva(&id).await {
            Err(e) if e.to_string().contains("aún no ha terminado") && Instant::now() < limite => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            dicho => break dicho,
        }
    };
    assert_eq!(igual.expect("igual"), None);
    // Mide lo mismo: lo dice la marca.
    *candado(&da) = ("dos", b"segunda".to_vec());
    let antes = m.bajar_la_nueva(&id).await.expect("nueva").expect("cambia");
    assert_eq!(antes, base.join("libro (versión anterior).pdf"));
    hasta(b"segunda").await;
    assert_eq!(std::fs::read(antes).expect("sigue"), b"primera");
    let _ = std::fs::remove_dir_all(base);
}

/// Lo que se cambia en Ajustes vale en el acto y lo que había sigue: nadie tiene que volver a abrir la app.
#[tokio::test]
async fn cambiar_de_puerto_o_de_conexiones_vale_sin_volver_a_abrir() {
    let base = base("red-elegida");
    let m = abrir(&base);
    let id = uno(&m, &base, de(&[], false)).await;
    let antes = m.puerto_escucha().expect("escucha");
    let libre = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("libre");
    let otro = libre.local_addr().expect("puerto").port();
    drop(libre);
    let mut nueva = RedElegida {
        puerto: otro,
        conexiones_por_torrent: Some(40),
        ..RedElegida::default()
    };
    assert!(m.cambiar_red(nueva).await.expect("cambia"), "es otro");
    assert_ne!(antes, otro);
    assert_eq!(m.puerto_escucha(), Some(otro));
    let motor = m.rqbit().await.expect("motor");
    let huella = crate::rqbit::hash_o_id(&id).expect("huella");
    assert!(motor.session().get(huella).is_some(), "sigue el suyo");
    // En automático se queda con el que tiene, y repetir lo mismo no para nada.
    nueva.puerto = 0;
    assert!(!m.cambiar_red(nueva).await.expect("igual"));
    assert_eq!(m.puerto_escucha(), Some(otro));
    m.cerrar().await;
    std::fs::remove_dir_all(base).expect("limpio");
}

/// El puerto de siempre estaba ocupado al abrir: en cuanto se suelta, se vuelve a él.
#[tokio::test]
async fn el_puerto_que_ocupaba_otra_app_se_recupera_sin_volver_a_abrir() {
    let base = base("puerto-ocupado");
    let ocupado = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("otra app");
    let suyo = ocupado.local_addr().expect("puerto").port();
    let m = abrir(&base).con_opciones_red(crate::rqbit::OpcionesRed {
        puerto: suyo,
        ..crate::rqbit::OpcionesRed::default()
    });
    uno(&m, &base, de(&[], false)).await;
    assert_ne!(m.puerto_escucha().expect("escucha en otro"), suyo);
    assert!(!m.recuperar_puerto().await.expect("sigue ocupado"));
    drop(ocupado);
    assert!(m.recuperar_puerto().await.expect("vuelve"));
    assert_eq!(m.puerto_escucha(), Some(suyo));
    assert!(!m.recuperar_puerto().await.expect("ya está"));
    m.cerrar().await;
    std::fs::remove_dir_all(base).expect("limpio");
}

/// Un ajuste con el que no arrancan no deja los torrents parados: siguen con lo que había, y se puede volver a intentar.
#[tokio::test]
async fn si_con_lo_nuevo_no_arrancan_siguen_con_lo_que_iba() {
    let base = base("red-que-falla");
    let m = abrir(&base);
    let id = uno(&m, &base, de(&[], false)).await;
    let otro = {
        let libre = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("libre");
        libre.local_addr().expect("puerto").port()
    };
    let buena = RedElegida {
        puerto: otro,
        conexiones_por_torrent: Some(40),
        ..RedElegida::default()
    };
    assert!(m.cambiar_red(buena).await.expect("cambia"));
    let mala = RedElegida {
        puerto: crate::rqbit::PUERTO_QUE_NO_ARRANCA,
        conexiones_por_torrent: Some(90),
        ..RedElegida::default()
    };
    // Repetirlo lo intenta otra vez: no dice que ya está puesto.
    for _ in 0..2 {
        assert!(m.cambiar_red(mala).await.is_err());
        assert_eq!(m.red_elegida(), buena);
        assert_eq!(m.puerto_escucha(), Some(otro), "en marcha, sin pedirlo");
        let motor = m.rqbit().await.expect("motor");
        let huella = crate::rqbit::hash_o_id(&id).expect("huella");
        assert!(motor.session().get(huella).is_some(), "sigue el suyo");
    }
    m.cerrar().await;
    std::fs::remove_dir_all(base).expect("limpio");
}

/// El router de I2P nace y muere con la sesión, sale por donde salen los torrents, y al apagarlo se borra.
#[tokio::test(flavor = "multi_thread")]
async fn i2p_se_corta_con_la_red_de_los_torrents_y_al_apagarlo_se_va() {
    use crate::i2p::EstadoI2p;
    use undaload_sources::net::proxy;
    let base = base("i2p");
    let alli = crate::pruebas::proxy::DeMentira::abrir(0, |_| None).await;
    let por = crate::pruebas::proxy::por(alli.puerto);
    let gestor = crate::componentes::GestorComponentes::nuevo(base.join("datos"))
        .solo_en_carpeta(true)
        .con_artefacto(
            crate::componentes::Componente::I2p,
            crate::componentes::pruebas::artefacto_local(crate::i2p::pruebas::paquete(&base, 9)),
        );
    let programa = gestor.carpeta_i2pd().join("i2pd");
    let m = abrir(&base)
        .con_componentes(gestor)
        .con_opciones_red(crate::rqbit::OpcionesRed {
            interfaz: Some(por.clone()),
            ..crate::rqbit::OpcionesRed::default()
        });
    m.rqbit().await.expect("sesión");
    assert_eq!(m.estado_i2p(), None);
    assert!(!programa.exists(), "sin encenderlo no se descarga nada");

    let con = RedElegida {
        i2p: true,
        ..m.red_elegida()
    };
    m.cambiar_red(con).await.expect("se enciende");
    let espera = async |que: &str, se_cumple: &dyn Fn() -> bool| {
        let limite = Instant::now() + Duration::from_secs(120);
        while !se_cumple() {
            assert!(Instant::now() < limite, "{que}: {:?}", m.estado_i2p());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let pide = || {
        alli.pedidos()
            .iter()
            .filter(|p| *p == "9.9.9.9:4444")
            .count()
    };
    espera("sale por el proxy", &|| pide() > 0).await;
    espera("anda", &|| m.estado_i2p() == Some(EstadoI2p::Entrando)).await;

    // La VPN o el proxy ya no valen: lo primero es cortar, antes de saber por dónde se va a seguir.
    m.fijar_red(Some(crate::rqbit::RED_POR_ELEGIR.to_owned()), None);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let antes = pide();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(pide(), antes, "sigue saliendo");
    assert!(m.aplicar_red().await.is_err(), "sin red no hay sesión");
    assert_eq!(m.estado_i2p(), None);

    m.elegir_red(Some(por.clone())).await.expect("vuelve");
    espera("vuelve con ella", &|| pide() > antes).await;
    m.cambiar_red(RedElegida { i2p: false, ..con })
        .await
        .expect("se apaga");
    assert_eq!(m.estado_i2p(), None);
    assert!(!programa.exists() && !base.join("datos/i2p").exists());
    m.cerrar().await;
    proxy::quitar(&por);
    std::fs::remove_dir_all(base).expect("limpio");
}

use std::path::PathBuf;

use super::*;
use crate::emule::pruebas::{carpeta, clients_met, cryptkey, foto, known_met, perfil};
use crate::store::Store;

/// Un gestor con su `amuled` sin instalar, y que no puede arrancarlo: va con una VPN.
fn gestor(base: &Path) -> (EngineManager, PathBuf) {
    let amule = base.join("Undaload/amule");
    std::fs::create_dir_all(base.join("Descargas")).expect("carpeta");
    let m = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_directas(&base.join("Descargas"))
        .con_amule_propio(&amule)
        .con_opciones_red(crate::rqbit::OpcionesRed {
            interfaz: Some("utun99".into()),
            ..crate::rqbit::OpcionesRed::default()
        });
    (m, amule)
}

#[tokio::test]
async fn se_trae_entero_y_si_no_arranca_queda_puesto() {
    let base = carpeta("traer");
    let suyo = perfil(&base.join("otro"), &cryptkey(9));
    let (m, amule) = gestor(&base);
    let (config, temporal) = (amule.join("config"), amule.join("temp"));
    std::fs::create_dir_all(&config).expect("config");
    std::fs::create_dir_all(&temporal).expect("temp");
    // Lo de la app: una suya a medias con el primer número, y quien era.
    std::fs::write(temporal.join("001.part.met"), b"suya").expect("suya");
    std::fs::write(config.join(PREFERENCIAS), [0x14; 17]).expect("número");
    std::fs::write(config.join(CLAVE), cryptkey(1)).expect("clave");
    std::fs::write(config.join(CONOCIDOS), known_met(&[1, 5])).expect("conocidos");
    std::fs::write(config.join(CLIENTES), clients_met(&[(9, 1, 1, 1, 1)])).expect("clientes");
    let antes = foto(&base.join("otro"));

    let p = emule::examinar(&suyo).expect("perfil");
    let (cuenta, dicho) = std::sync::mpsc::channel();
    let hecho = m
        .traer_de_emule(&p, move |van, de| _ = cuenta.send((van, de)))
        .await
        .expect("traer");
    assert_eq!((hecho.anadidas, hecho.danados), (2, 1));
    assert!(hecho.identidad && hecho.sin_arrancar.is_some());
    assert_eq!((hecho.personas, hecho.carpetas), (1, 2));
    assert_eq!(hecho.fallidas.len(), 1, "la dañada: {:?}", hecho.fallidas);
    assert!(dicho.try_iter().all(|(van, de)| van <= de));
    assert_eq!(foto(&base.join("otro")), antes, "lo suyo no se toca");

    // La de la app conserva su número.
    assert_eq!(
        std::fs::read(temporal.join("001.part.met")).expect("suya"),
        b"suya"
    );
    for n in ["002.part", "002.part.met", "003.part", "003.part.met"] {
        assert!(temporal.join(n).is_file(), "{n}");
    }
    assert!(!temporal.join(DE_PASO).exists());
    let leer = |c: &Path, n: &str| std::fs::read(c.join(n)).expect("leer");
    assert_eq!(leer(&config, PREFERENCIAS), leer(&suyo, PREFERENCIAS));
    assert_eq!(leer(&config, CLAVE), leer(&suyo, CLAVE));
    // Lo de antes queda guardado, y solo para la persona.
    let guardado = std::fs::read_dir(config.join(ANTES))
        .expect("copias")
        .flatten()
        .next()
        .expect("una")
        .path();
    assert_eq!(leer(&guardado, CLAVE), cryptkey(1));
    use std::os::unix::fs::PermissionsExt as _;
    for ruta in [config.join(CLAVE), guardado.clone()] {
        let modo = ruta.metadata().expect("datos").permissions().mode();
        assert_eq!(modo & 0o077, 0, "{}", ruta.display());
    }
    let mias = amuled::carpetas_mias(&config);
    assert_eq!(mias.len(), 2, "la de terminadas, aunque esté con sus datos");
    let ficha = m
        .store()
        .obtener(&p.descargas[0].huella)
        .expect("base")
        .expect("ficha");
    assert_eq!(
        (ficha.nombre.as_str(), ficha.estado),
        ("La ría (1920).avi", EstadoDescarga::Pausada)
    );

    // Otra vez no trae nada dos veces.
    let otra = m.traer_de_emule(&p, |_, _| {}).await.expect("traer");
    assert_eq!((otra.anadidas, otra.ya_estaban), (0, 2));
    assert!(!temporal.join("004.part.met").exists());

    // Y si algo no sale, se vuelve a ser quien se era.
    devolver_lo_de_antes(&guardado, &config).expect("volver");
    assert_eq!(leer(&config, CLAVE), cryptkey(1));
    assert_eq!(leer(&config, CONOCIDOS), known_met(&[1, 5]));
    assert!(!config.join(emule::MARCA).exists());
    std::fs::remove_dir_all(base).expect("borrar");
}

#[tokio::test]
async fn sin_su_clave_se_trae_lo_demas_y_se_sigue_siendo_quien_se_era() {
    let base = carpeta("sin-clave");
    let suyo = perfil(&base.join("otro"), b"");
    let (m, amule) = gestor(&base);
    let config = amule.join("config");
    std::fs::create_dir_all(&config).expect("config");
    std::fs::write(config.join(PREFERENCIAS), [0x14; 17]).expect("número");
    let p = emule::examinar(&suyo).expect("perfil");
    let hecho = m.traer_de_emule(&p, |_, _| {}).await.expect("traer");
    assert!(!hecho.identidad && hecho.anadidas == 2 && hecho.personas == 0);
    assert_eq!(
        std::fs::read(config.join(PREFERENCIAS)).expect("número"),
        [0x14; 17]
    );
    assert!(!config.join(CLIENTES).exists(), "esas cuentas son de otro");
    std::fs::remove_dir_all(base).expect("borrar");
}

#[tokio::test]
async fn si_no_se_puede_cambiar_el_perfil_queda_como_estaba() {
    let base = carpeta("a-mitad");
    let suyo = perfil(&base.join("otro"), &cryptkey(9));
    let (m, amule) = gestor(&base);
    let config = amule.join("config");
    // La clave es de lo último que se escribe: con esto ahí, lo demás ya está cambiado cuando falla.
    std::fs::create_dir_all(config.join("cryptkey.tmp")).expect("estorbo");
    let mio = [
        (PREFERENCIAS, vec![0x14; 17]),
        (CLAVE, cryptkey(1)),
        (CONOCIDOS, known_met(&[1, 5])),
        (CLIENTES, clients_met(&[(9, 1, 1, 1, 1)])),
        (amuled::MIAS, b"/mia\n".to_vec()),
    ];
    for (nombre, b) in &mio {
        std::fs::write(config.join(nombre), b).expect("mío");
    }
    let p = emule::examinar(&suyo).expect("perfil");
    assert!(m.traer_de_emule(&p, |_, _| {}).await.is_err());
    std::fs::remove_dir(config.join("cryptkey.tmp")).expect("estorbo");
    for (nombre, b) in &mio {
        assert_eq!(
            &std::fs::read(config.join(nombre)).expect("leer"),
            b,
            "{nombre}"
        );
    }
    assert!(!config.join(emule::MARCA).exists());
    let puestas = std::fs::read_dir(amule.join("temp")).expect("temp").count();
    assert_eq!(puestas, 0, "no se ha puesto ninguna");
    assert!(
        m.store()
            .obtener(&p.descargas[0].huella)
            .expect("base")
            .is_none()
    );
    std::fs::remove_dir_all(base).expect("borrar");
}

#[tokio::test]
async fn una_incoming_que_es_un_enlace_no_se_comparte() {
    let base = carpeta("incoming");
    let casa = PathBuf::from(std::env::var_os("HOME").expect("casa"));
    let suyo = perfil(&base.join("otro"), &cryptkey(9));
    let de_verdad = de_terminadas(&suyo);
    assert_eq!(de_verdad, Some(suyo.join("Incoming")));
    std::fs::remove_dir(suyo.join("Incoming")).expect("quitar");
    std::os::unix::fs::symlink(&casa, suyo.join("Incoming")).expect("enlace");
    let (m, amule) = gestor(&base);
    let p = emule::examinar(&suyo).expect("perfil");
    let hecho = m.traer_de_emule(&p, |_, _| {}).await.expect("traer");
    assert_eq!(hecho.sin_compartir.len(), 1, "{:?}", hecho.sin_compartir);
    let mias = amuled::carpetas_mias(&amule.join("config"));
    assert_eq!(mias, [base.join("otro/Compartido")]);
    std::fs::remove_dir_all(base).expect("borrar");
}

/// Un aMule que contesta siempre lo mismo a cada cosa: cómo, y qué lista tiene.
fn que_contesta(estado: &'static str, lista: String) -> u16 {
    let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            let Some(pedido) = crate::manager::pruebas::leer_peticion(&mut flujo) else {
                continue;
            };
            let cuerpo = if pedido.starts_with("GET /api/v1/downloads") {
                lista.as_str()
            } else {
                "{}"
            };
            let dicho = format!(
                "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
            let _ = std::io::Write::write_all(&mut flujo, dicho.as_bytes());
        }
    });
    puerto
}

#[tokio::test]
async fn solo_se_retira_la_que_amule_dice_que_no_tiene() {
    let base = carpeta("confirmar");
    let (esta, falta) = ("a".repeat(32), "b".repeat(32));
    let lista = serde_json::json!({ "downloads": [
        { "hash": esta, "name": "Faros.pdf", "size_bytes": 10, "status": "paused" },
    ]});
    for (estado, quedan, sin_confirmar) in [
        ("200 OK", 1, 0),
        // Un tropiezo de aMule no quiere decir que no las tenga.
        ("500 Internal Server Error", 2, 2),
    ] {
        let (m, amule) = gestor(&base);
        let puerto = que_contesta(estado, lista.to_string());
        let m = crate::manager::pruebas::con_ed2k_en(m, puerto).await;
        std::fs::create_dir_all(amule.join("temp")).expect("temp");
        let puestas: Vec<Lista> = [&esta, &falta]
            .into_iter()
            .enumerate()
            .map(|(i, huella)| {
                let datos = amule.join(format!("temp/00{i}.part"));
                std::fs::write(&datos, b"datos").expect("datos");
                std::fs::write(con(&datos, ".met"), b"ficha").expect("ficha");
                let d = emule::AMedias::nueva("Faros.pdf", 10, 5);
                let mut ficha = ficha_de(
                    &d,
                    Copiada {
                        en_disco: 5,
                        danados: 0,
                    },
                    None,
                );
                ficha.infohash.clone_from(huella);
                m.store().alta(&ficha).expect("alta");
                Lista { ficha, datos }
            })
            .collect();
        let mut hecho = DeEmule {
            anadidas: 2,
            ..DeEmule::default()
        };
        m.confirmar(&puestas, &mut hecho).await;
        assert_eq!(
            (hecho.anadidas, hecho.sin_confirmar),
            (quedan, sin_confirmar)
        );
        assert_eq!(hecho.fallidas.len(), 2 - quedan);
        assert!(puestas[0].datos.is_file());
        assert_eq!(puestas[1].datos.is_file(), quedan == 2, "{estado}");
        let ficha = m.store().obtener(&falta).expect("base");
        assert_eq!(ficha.is_some(), quedan == 2);

        // Con las carpetas, lo mismo: la que no admite deja de estar apuntada, y se dice.
        let config = amule.join("config");
        std::fs::create_dir_all(&config).expect("config");
        let suya = base.join("Descargas");
        amuled::guardar_carpetas_mias(&config, std::slice::from_ref(&suya)).expect("apuntar");
        m.compartir_traidas(&config, vec![suya], &mut hecho).await;
        let mias = amuled::carpetas_mias(&config).len();
        assert_eq!(
            (hecho.carpetas, hecho.sin_compartir.len(), mias),
            if quedan == 1 { (1, 0, 1) } else { (0, 1, 0) }
        );
    }
    std::fs::remove_dir_all(base).expect("borrar");
}

/// Con el `amuled` de verdad, que es quien tiene que entenderlo. No sale de este Mac: ni se conecta, ni macOS le
/// deja hablar con nadie de fuera.
///
/// `UNDALOAD_AMULE_APP=/ruta/aMule.app cargo test -p undaload-engines -- --ignored el_amuled_de_verdad`
#[tokio::test]
#[ignore = "necesita aMule 3.2"]
async fn el_amuled_de_verdad_carga_lo_que_se_trae() {
    let app = PathBuf::from(std::env::var_os("UNDALOAD_AMULE_APP").expect("UNDALOAD_AMULE_APP"));
    let base = carpeta("de-verdad");
    let suya = base.join("quien-era");
    // Una identidad que haya hecho él: la clave tiene que ser de las buenas.
    std::fs::create_dir_all(base.join("Descargas")).expect("carpeta");
    let mut otro = amuled::sin_red(&app, &suya, &base.join("Descargas"))
        .await
        .expect("arranca");
    otro.detener().await;
    let clave = std::fs::read(suya.join("config").join(CLAVE)).expect("clave");
    let suyo = perfil(&base.join("otro"), &clave);
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("hora")
        .as_secs() as u32;
    std::fs::write(
        suyo.join(CLIENTES),
        clients_met(&[(1, 10, 5 << 32, ahora, 1), (2, 3, 4, ahora, 2)]),
    )
    .expect("clientes");
    let p = emule::examinar(&suyo).expect("perfil");
    assert!(p.identidad, "la clave de aMule se reconoce");

    let (m, amule) = gestor(&base);
    let hecho = m.traer_de_emule(&p, |_, _| {}).await.expect("traer");
    assert_eq!((hecho.anadidas, hecho.danados), (2, 1));
    let mut propio = amuled::sin_red(&app, &amule, &base.join("Descargas"))
        .await
        .expect("arranca con lo traído");
    let cliente = propio.cliente().expect("cliente");
    let mut filas = Vec::new();
    for _ in 0..60 {
        filas = cliente.listar().await.unwrap_or_default();
        if filas.len() == 2 && filas.iter().all(|f| f.progreso > 0.0) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    filas.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    println!("{filas:#?}");
    assert_eq!(filas.len(), 2);
    assert_eq!(filas[0].nombre, "Faros.pdf");
    assert!((filas[0].progreso - 66.67).abs() < 0.1);
    assert_eq!(filas[1].nombre, "La ría (1920).avi");
    assert_eq!(filas[1].estado, EstadoDescarga::Pausada);
    let bueno = (19_500_000 - 9_728_000) as f64 * 100.0 / 19_956_000.0;
    assert!(
        (filas[1].progreso - bueno).abs() < 0.1,
        "el trozo malo falta"
    );
    // Lo que se hace al traer con él en marcha: preguntarle si las tiene y decirle qué comparte.
    *m.inner.amule_cliente.lock().await = Some(cliente);
    let puestas: Vec<Lista> = p
        .descargas
        .iter()
        .map(|d| Lista {
            ficha: m.store().obtener(&d.huella).expect("base").expect("ficha"),
            datos: amule.join("temp/no-se-toca.part"),
        })
        .collect();
    let mut hecho = DeEmule {
        anadidas: 2,
        ..DeEmule::default()
    };
    m.confirmar(&puestas, &mut hecho).await;
    assert_eq!((hecho.anadidas, hecho.sin_confirmar), (2, 0));
    let config = amule.join("config");
    let carpetas = amuled::carpetas_mias(&config);
    m.compartir_traidas(&config, carpetas, &mut hecho).await;
    println!("{:?}", hecho.sin_compartir);
    propio.detener().await;

    // Sigue siendo quien era, y no ha tirado los créditos ni los conocidos.
    let config = amule.join("config");
    assert_eq!(std::fs::read(config.join(CLAVE)).expect("clave"), clave);
    let numero = std::fs::read(config.join(PREFERENCIAS)).expect("número");
    // aMule marca dos bytes de cualquiera como suyos.
    let igual = numero.iter().zip([&[0x14][..], &[7; 16]].concat());
    assert!(igual.filter(|(a, b)| **a == *b).count() >= 15, "{numero:?}");
    let personas = std::fs::read(config.join(CLIENTES)).expect("clientes");
    assert_eq!(personas[1..5], 2_u32.to_le_bytes());
    let registro = std::fs::read_to_string(config.join("logfile")).unwrap_or_default();
    println!("{registro}");
    std::fs::remove_dir_all(base).expect("borrar");
}

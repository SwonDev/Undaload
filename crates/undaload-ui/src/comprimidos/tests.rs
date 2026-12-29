use super::*;
use undaload_engines::EstadoDescarga;

fn fila(id: &str, nombre: &str, progreso: f64) -> Fila {
    Fila::guardada(
        &undaload_engines::store::Descarga {
            infohash: id.into(),
            nombre: nombre.into(),
            motor: EngineKind::Directa,
            estado: if progreso < 100.0 {
                EstadoDescarga::Descargando
            } else {
                EstadoDescarga::Completada
            },
            progreso,
            tamano: Some(100),
            ruta: None,
        },
        nombre.to_owned(),
        false,
    )
}

#[test]
fn los_trozos_son_una_sola_cosa_y_no_se_pierde_ninguna_fila() {
    let filas = [
        fila("a", "Serie.part2.rar", 100.0),
        fila("b", "foto.jpg", 100.0),
        fila("c", "serie.part1.rar", 100.0),
        fila("d", "Serie.part4.rar", 10.0),
        fila("e", "suelto.part1.rar", 100.0),
    ];
    let juntas = juntar(&filas);
    assert_eq!(juntas.len(), 1, "{juntas:?}");
    assert_eq!(
        (&juntas[0].filas[..], juntas[0].cabeza),
        (&[2, 0, 3][..], 2)
    );
    assert_eq!(
        resumen(&filas, &juntas[0]),
        "2 de 4 trozos · falta «serie.part3.rar»"
    );
    // Plegados, lo que se pide es para todos; a la vista, para cada uno.
    let mut s = State::default();
    crate::escenas::comprimidos_de_prueba(&mut s);
    assert_eq!(con_ella(&s, "b3").len(), 4);
    assert_eq!(con_ella(&s, "c1"), ["c1"]);
    // Y al quitarlo se dice que se van todos.
    let filas = s.filas();
    let una = filas.iter().find(|f| f.id == "b3").expect("está");
    assert!(matches!(
        crate::entregar::quitar(&s, una),
        Dialogo::Quitar { nombre, trozos: 4, .. }
            if nombre == "Tierras altas (curso completo).rar, con sus 4 trozos"
    ));
    s.comprimidos
        .desplegados
        .insert("Tierras altas (curso completo).rar".into());
    assert_eq!(con_ella(&s, "b3"), ["b3"]);
    // Dos veces el mismo: el segundo se sigue viendo, por su cuenta.
    let filas = [
        fila("a", "x.part1.rar", 100.0),
        fila("b", "x.part2.rar", 100.0),
        fila("c", "x.part2.rar", 100.0),
    ];
    assert_eq!(juntar(&filas)[0].filas, [0, 1]);
}

#[test]
fn cada_atasco_se_entiende_y_tiene_salida() {
    for (motivo, esperado) in [
        ("Lleva dentro algo con contraseña: x", Some(Tropiezo::Clave)),
        (
            "Falta un trozo: «a.part2.rar». Hasta tenerlos todos no se puede abrir ni mirar",
            Some(Tropiezo::Falta("Falta un trozo: «a.part2.rar»".into())),
        ),
        ("está dañado (3)", Some(Tropiezo::Danado)),
        ("no cabe en el disco", None),
    ] {
        assert_eq!(Tropiezo::de(motivo), esperado, "{motivo}");
    }
    let mut s = State::default();
    crate::escenas::comprimidos_de_prueba(&mut s);
    let filas = s.filas();
    let ofrece = |id: &str| -> Vec<Que> {
        let f = filas.iter().find(|f| f.id == id).expect("está");
        let hay = crate::descarga::opciones(&s, f);
        hay.iter()
            .filter(|o| o.no.is_none())
            .map(|o| o.que)
            .collect()
    };
    assert!(ofrece("c1").contains(&Que::Clave));
    assert!(ofrece("f1").contains(&Que::Trozo));
    assert!(ofrece("d1").contains(&Que::Salvar) && ofrece("d1").contains(&Que::Rehacer));
    // Mientras se trabaja con ella no hay nada que arreglar.
    assert!(!ofrece("m1").contains(&Que::Clave));
}

#[test]
fn al_llegar_el_que_faltaba_se_miran_los_que_lo_esperaban_y_no_se_da_vueltas() {
    let mirando = |s: &State, id: &str| s.verificaciones.get(id) == Some(&Verificacion::Analizando);
    let mut s = State::default();
    crate::escenas::comprimidos_de_prueba(&mut s);
    // El primero sigue sin el que falta: nada cambia para el tercero.
    al_analizar(&mut s, "f1", false, true);
    assert!(!mirando(&s, "f3"));
    // Ya están todos, y este ha salido bien.
    let bien = s.verificaciones["m1"].clone();
    s.verificaciones.insert("f1".into(), bien);
    al_analizar(&mut s, "f1", true, false);
    assert!(mirando(&s, "f3"));
    // Dañados los dos, ninguno manda repetir al otro.
    let mal = s.verificaciones["d1"].clone();
    for id in ["f1", "f3"] {
        s.verificaciones.insert(id.into(), mal.clone());
    }
    al_analizar(&mut s, "f1", false, false);
    assert!(!mirando(&s, "f3"));
}

#[test]
fn la_contrasena_de_la_pagina_se_lee_sin_etiquetas() {
    let pagina = "<html><p><b>Contraseña:</b>&nbsp;ladino99</p><p>Tamaño: 3 GB</p>";
    let hay = claves::en_el_texto(&sin_etiquetas(pagina));
    assert_eq!(
        hay.iter().map(Clave::en_claro).collect::<Vec<_>>(),
        ["ladino99"]
    );
}

#[test]
fn el_pedido_dice_que_hay_que_cambiar_antes_de_empezar() {
    let mut p = Pedido {
        ids: vec![1],
        cuales: "x".into(),
        nombre: TextEdit::new("x"),
        clase: Clase::Zip,
        clave: TextEdit::new(""),
        trozo: 4,
        fallo: None,
    };
    let receta = p.receta().expect("vale");
    assert_eq!((receta.clave, receta.trozo), (None, Some(4_000_000_000)));
    p.clave = TextEdit::new("ñandú");
    assert!(p.receta().is_err_and(|no| no.contains("7z")));
    p.clase = Clase::SieteZ;
    assert!(p.receta().is_ok());
}

/// Lo de dentro no sabe de qué descarga salió: si no se apuntara, lo pedido en privado saldría en Spotlight.
#[test]
fn lo_que_se_saca_de_algo_privado_sigue_siendolo() {
    let base = std::env::temp_dir().join(format!("undaload-reserva-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("dentro.txt"), "hola").unwrap();
    let zip = base.join("Secreta.zip");
    let hecho = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k"])
        .args([&base.join("dentro.txt"), &zip])
        .status();
    assert!(hecho.unwrap().success());
    let mut s = State {
        registro: vec![undaload_engines::store::Descarga {
            infohash: "aa".into(),
            nombre: "Secreta.zip".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(100),
            ruta: Some(zip.to_string_lossy().into_owned()),
        }],
        ..State::default()
    };
    s.entorno.motores().store().marcar_privada("aa").unwrap();
    descomprimir(&mut s, "aa", Saca::Pedido);
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !s.comprimidos.en_marcha.is_empty() && std::time::Instant::now() < limite {
        crate::runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let privadas = s.entorno.motores().store().privadas().unwrap();
    let sacado = |p: &String| p.starts_with(&*base.to_string_lossy()) && !p.ends_with(".zip");
    assert!(privadas.iter().any(sacado), "{privadas:?}");
    std::fs::remove_dir_all(base).unwrap();
}

/// Pedir que se descomprima algo nunca se queda sin contestar: ni si ya se está, ni si el archivo no está.
#[test]
fn pedir_que_se_descomprima_siempre_contesta() {
    let mut s = State {
        registro: vec![undaload_engines::store::Descarga {
            infohash: "aa".into(),
            nombre: "Ida.zip".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(100),
            ruta: Some("/no/hay/Ida.zip".into()),
        }],
        ..State::default()
    };
    let texto = |s: &State| s.aviso.as_ref().map(|a| a.texto.clone());
    poner(&mut s, "aa", Faena::Sacar);
    descomprimir(&mut s, "aa", Saca::Pedido);
    assert_eq!(texto(&s).as_deref(), Some("Descomprimiendo"));
    acabar(&mut s, "aa", "Ida", Faena::Sacar, Ok(Hecho::default()));
    for (como, contesta) in [(Saca::AlTerminar, false), (Saca::Pedido, true)] {
        s.aviso = None;
        descomprimir(&mut s, "aa", como);
        let limite = std::time::Instant::now() + Duration::from_secs(30);
        while !s.comprimidos.en_marcha.is_empty() && std::time::Instant::now() < limite {
            crate::runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(10));
        }
        let dicho = texto(&s);
        let no_esta = "No se descomprime: ya no está donde estaba";
        assert_eq!(dicho.as_deref(), contesta.then_some(no_esta), "{como:?}");
    }
}

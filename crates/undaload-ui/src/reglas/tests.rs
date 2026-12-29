use super::*;
use crate::biblioteca::Ficha;
use std::sync::Arc;
use undaload_engines::store::Elemento;
use undaload_engines::{EstadoDescarga, Transferencia};

fn regla(cuando: Cuando, carpeta: &str) -> Regla {
    Regla {
        cuando,
        carpeta: carpeta.into(),
        idioma: None,
        limite: crate::reglas::Limite::default(),
    }
}

fn varias() -> Vec<Regla> {
    let todas = [
        regla(Cuando::Clase(Clase::Series), "/tmp/Series"),
        regla(Cuando::MasDe(GRANDE), "/tmp/Grande"),
        Regla {
            idioma: Some("es".to_owned()),
            ..regla(Cuando::Serie("Silo".to_owned()), "/tmp/Silo")
        },
    ];
    todas
        .iter()
        .fold(Vec::new(), |puestas, r| con_esta(&puestas, r, None))
}

#[test]
fn cada_regla_se_lee_como_una_frase() {
    let frases: Vec<String> = varias().iter().map(Regla::frase).collect();
    assert_eq!(
        frases,
        [
            "Lo de «Silo», a «Silo» y en castellano",
            "Lo de más de 20 GB, a «Grande»",
            "Las series, a «Series»",
        ]
    );
    let en = |carpeta: &str| regla(Cuando::Clase(Clase::Comics), carpeta).frase();
    assert_eq!(en("/Volumes/Cine"), "Los cómics, al disco «Cine»");
    assert_eq!(
        en("/Volumes/Cine/Cómics"),
        "Los cómics, a «Cómics», en el disco «Cine»"
    );
}

/// Lo más que se quiere de una serie es suyo, se lee en su frase y no lo cambia un archivo de otro Mac.
#[test]
fn una_serie_puede_tener_su_maximo() {
    let con = |lineas, bytes| Regla {
        limite: Limite { lineas, bytes },
        ..regla(Cuando::Serie("Silo".to_owned()), "/tmp/Silo")
    };
    let suya = con(Some(1080), Some(2_000_000_000));
    assert_eq!(
        suya.frase(),
        "Lo de «Silo», a «Silo», con episodios de hasta 1080p y 2 GB"
    );
    assert!(suya.vale() && !con(Some(1081), None).vale() && !con(None, Some(3)).vale());
    let siempre = Criterio::default();
    let todas = [suya.clone()];
    assert_eq!(criterio_de(&todas, "silo", &siempre).limite, suya.limite);
    assert_eq!(criterio_de(&todas, "Caminandes", &siempre), siempre);
    // Lo guardado antes no lo decía.
    let mut antes = serde_json::to_value(&suya).unwrap();
    antes.as_object_mut().unwrap().remove("limite");
    let leida: Regla = serde_json::from_value(antes).unwrap();
    assert_eq!(leida.limite, Limite::default());
}

/// Diez nombres con sus excepciones: la serie manda sobre el tamaño, y el tamaño sobre el tipo.
#[test]
fn a_cada_nombre_le_toca_la_mas_concreta() {
    let todas = varias();
    let casos = [
        ("Silo.S02E05.1080p.WEB", Some(2_u64), Some("/tmp/Silo")),
        ("SILO S01E01 2160p", Some(30), Some("/tmp/Silo")),
        ("Silo Stories S01E01", Some(1), Some("/tmp/Series")),
        ("Caminandes.S01E01.1080p", None, Some("/tmp/Series")),
        ("Caminandes.S01.2160p.S01E01", Some(25), Some("/tmp/Grande")),
        (
            "Metropolis.1927.2160p.BluRay",
            Some(40),
            Some("/tmp/Grande"),
        ),
        ("Metropolis.1927.1080p.BluRay", Some(4), None),
        ("Don Quijote.epub", Some(0), None),
        ("Silo.Marlowe.epub", Some(0), None),
        ("algo.zip", None, None),
    ];
    for (nombre, gb, a) in casos {
        let c = Cosa::de_nombre(nombre, gb.map(|gb| gb * 1_000_000_000));
        let suya = cual(&todas, &c).map(|r| r.carpeta.to_string_lossy().into_owned());
        assert_eq!(suya.as_deref(), a, "{nombre}: {c:?}");
    }
    let siempre = Criterio::default();
    let idioma = |serie: &str| criterio_de(&todas, serie, &siempre).idioma;
    assert_eq!(idioma("silo").as_deref(), Some("es"));
    assert_eq!(idioma("Caminandes"), None);
}

#[test]
fn lo_elegido_a_mano_manda_y_un_disco_que_falta_no_se_calla() {
    let todas = varias();
    let c = Cosa::de_nombre("Silo.S02E05", None);
    let a_mano = decidir(&todas, &c, Some("/tmp/otra".into())).expect("vale");
    assert_eq!(
        (a_mano.carpeta, a_mano.regla),
        (Some("/tmp/otra".into()), None)
    );
    let sola = decidir(&todas, &c, None).expect("vale");
    assert_eq!(sola.carpeta, Some("/tmp/Silo".into()));
    assert!(
        sola.regla.is_some() && !sola.espera,
        "nada manda sobre la serie"
    );
    // De otra serie, sin saber lo que ocupa, aún podría tocarle la del tamaño.
    let otra = decidir(&todas, &Cosa::de_nombre("Caminandes.S01E01", None), None).expect("vale");
    assert!(otra.espera && otra.carpeta == Some("/tmp/Series".into()));

    let fuera = [regla(
        Cuando::Clase(Clase::Series),
        "/Volumes/Undaload no existe/Series",
    )];
    let motivo = decidir(&fuera, &c, None).expect_err("no está");
    assert!(
        motivo.contains("Undaload no existe") && motivo.contains("Conéctalo"),
        "{motivo}"
    );
}

fn ficha(id: i64, ruta: &str, gb: u64, descarga: &str) -> Ficha {
    let e = Elemento {
        id,
        ruta: ruta.into(),
        tamano: gb * 1_000_000_000,
        descarga: Some(descarga.to_owned()),
        bajado: true,
        ..Elemento::default()
    };
    let l = Lectura::de(&e.ruta, false, &[]);
    Ficha::nueva(e, l)
}

#[test]
fn se_prueba_contra_lo_que_ya_se_ha_bajado_antes_de_guardarla() {
    let mut s = State::default();
    s.preferencias.reglas.todas = varias();
    s.biblioteca.poner_fichas(Arc::new(vec![
        ficha(1, "/tmp/Cómics/Saga #01.cbz", 0, "a"),
        ficha(2, "/tmp/Descargas/Saga #02.cbz", 0, "b"),
        // Dos de la misma descarga se mueven juntos: cuentan una vez.
        ficha(3, "/tmp/Descargas/Tanda/Saga #03.cbz", 0, "c"),
        ficha(4, "/tmp/Descargas/Tanda/Saga #04.cbz", 0, "c"),
        ficha(5, "/tmp/Descargas/Atlas #01.cbz", 30, "d"),
        ficha(6, "/tmp/Descargas/Niebla.epub", 0, "e"),
    ]));
    let nueva = regla(Cuando::Clase(Clase::Comics), "/tmp/Cómics");
    let prueba = probar(&s, &nueva, None);
    assert_eq!(
        (prueba.en_su_sitio, prueba.irian.len(), prueba.de_otra),
        (1, 2, 1)
    );

    abrir(&mut s, nueva.clone(), None);
    guardar(&mut s);
    assert!(s.dialogo.is_none());
    assert_eq!(s.preferencias.reglas.todas.len(), 4);
    assert!(
        s.preferencias.destinos.contains(&nueva.carpeta),
        "lo que se guarde ahí se tiene que poder analizar"
    );
    quitar(&mut s, &nueva);
    assert_eq!(s.preferencias.reglas.todas.len(), 3);
    reponer(&mut s);
    assert!(s.preferencias.reglas.todas.contains(&nueva));
}

#[test]
fn se_pregunta_una_vez_y_sin_insistir() {
    let mut s = State::default();
    let c = Cosa::de_nombre("Saga #01.cbz", None);
    ofrecer(&mut s, &c, Path::new("/tmp/Cómics"), "Saga #01");
    s.avisar(Tono::Bien, "otra cosa");
    assert!(!latir(&mut s), "espera a que no haya nada que leer");
    s.cerrar_aviso();
    assert!(latir(&mut s));
    let aviso = s.aviso.clone().expect("pregunta");
    assert_eq!(aviso.texto, "¿Siempre así?");
    assert_eq!(aviso.detalle, "Los cómics, a «Cómics»");
    s.cerrar_aviso();
    assert!(!latir(&mut s) && s.aviso.is_none(), "cerrada, no vuelve");
    ofrecer(&mut s, &c, Path::new("/tmp/Otros cómics"), "Saga #01");
    assert!(s.regla_por_ofrecer.is_none() && !latir(&mut s));
    // De lo que no se sabe qué es no se saca ninguna costumbre.
    ofrecer(&mut s, &Cosa::default(), Path::new("/tmp/x"), "algo");
    assert!(s.regla_por_ofrecer.is_none());
}

/// Si no se puede llevar mientras baja, se dice una vez y se espera a que llegue: no se repite a cada vuelta.
#[test]
fn la_que_falla_no_se_repite_a_cada_vuelta() {
    let mut s = State::default();
    s.preferencias.reglas.todas = varias();
    s.preferencias.reglas.esperan = vec!["x2".into()];
    s.transferencias = vec![Transferencia {
        infohash: "x2".into(),
        nombre: "algo".into(),
        progreso: 3.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(30_000_000_000),
        motor: EngineKind::Rqbit,
        velocidad: None,
        restante: None,
        ruta: Some("/tmp/Descargas/algo".into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }];
    al_listar(&mut s);
    assert!(s.preferencias.reglas.esperan.is_empty(), "se intenta");
    aplicada(&mut s, "x2".into(), Err("no se puede escribir".into()));
    assert!(s.aviso.take().is_some_and(|a| a.tono.malo()));
    for _ in 0..2 {
        al_listar(&mut s);
        assert_eq!(s.preferencias.reglas.esperan, ["x2"], "no se repite");
    }
    assert!(!s.preferencias.reglas.aplicadas.contains_key("x2"));
}

/// Lo que se lleva al llegar consta cuando ya está allí. Si no se ha podido, no se dice que sí.
#[test]
fn solo_consta_lo_que_se_ha_llevado() {
    let en_marcha = || Some(("a".into(), "Los cómics, a «Cómics»".into()));
    let mut s = State {
        regla_en_marcha: en_marcha(),
        ..State::default()
    };
    movida(&mut s, false);
    // Lo que se mueva después a mano no es cosa de la regla.
    movida(&mut s, true);
    assert!(s.preferencias.reglas.aplicadas.is_empty());
    s.regla_en_marcha = en_marcha();
    movida(&mut s, true);
    assert_eq!(
        s.preferencias.reglas.aplicadas["a"],
        "Los cómics, a «Cómics»"
    );
}

/// De una web vale también lo que baja de otro servidor suyo, y no lo de otra que acaba igual.
#[test]
fn lo_de_una_web_va_a_su_carpeta() {
    let r = regla(Cuando::Web("archive.org".into()), "/tmp/Archivo");
    assert_eq!(r.frase(), "Lo de la web archive.org, a «Archivo»");
    let de = |url: &str| {
        let c = Cosa::de_nombre("night_of_the_living_dead.mp4", None).de_la_web(url);
        r.cuando.vale(&c)
    };
    assert!(de("https://www.archive.org/details/x") && de("https://ia600.us.archive.org/1/x.mp4"));
    assert!(!de("https://otroarchive.org/x") && !de("magnet:?xt=urn:btih:aa"));
    for (escrita, queda) in [
        ("https://www.Archive.org/details/x", Some("archive.org")),
        ("  archive.org ", Some("archive.org")),
        ("archive", None),
        ("", None),
    ] {
        assert_eq!(servidor_de(escrita).as_deref(), queda, "{escrita}");
    }
}

/// Todas las palabras, en cualquier orden y enteras: «fac» no es «factura».
#[test]
fn lo_que_lleva_unas_palabras_va_a_su_carpeta() {
    let r = regla(Cuando::Nombre("factura luz".into()), "/tmp/Casa");
    assert_eq!(
        r.frase(),
        "Lo que lleve «factura luz» en el nombre, a «Casa»"
    );
    let vale = |nombre: &str| r.cuando.vale(&Cosa::de_nombre(nombre, None));
    assert!(
        vale("2026-11_LUZ_Factura.pdf") && !vale("factura_agua.pdf") && !vale("lucifactura.pdf")
    );
    assert!(!Cuando::Nombre(" . ".into()).vale(&Cosa::de_nombre("x . y", None)));
    // La serie manda antes; el tamaño y el tipo, después.
    let mut puestas = varias();
    puestas = con_esta(&puestas, &r, None);
    puestas = con_esta(
        &puestas,
        &regla(Cuando::Web("ejemplo.org".into()), "/tmp/E"),
        None,
    );
    let orden: Vec<u8> = puestas.iter().map(|r| r.cuando.puesto().0).collect();
    assert_eq!(orden, [0, 1, 2, 3, 4]);
}

/// Si se vuelve a la versión de antes, sus reglas siguen ahí y lo que no conoce no estropea sus ajustes.
#[test]
fn las_nuevas_se_guardan_aparte() {
    let todas = con_esta(
        &varias(),
        &regla(Cuando::Web("ejemplo.org".into()), "/tmp/E"),
        None,
    );
    let r = Reglas {
        todas,
        ..Reglas::default()
    };
    let guardado = serde_json::to_value(&r).expect("en JSON");
    let de_siempre = guardado["todas"].as_array().expect("las de siempre");
    assert_eq!(de_siempre.len(), 3);
    assert!(de_siempre.iter().all(|r| r["cuando"].get("web").is_none()));
    assert_eq!(
        serde_json::from_value::<Reglas>(guardado).expect("se lee"),
        r
    );
    // Sin ninguna nueva, el archivo es como era.
    let antes = serde_json::to_value(Reglas::default()).expect("en JSON");
    assert!(antes.get("por_web_o_nombre").is_none());
}

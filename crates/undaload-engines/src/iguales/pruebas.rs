use super::*;

fn version(de: &[(&str, u64)]) -> Version {
    Version(de.iter().map(|(a, n)| ((*a).to_owned(), *n)).collect())
}

fn archivo(letra: char) -> Cosa {
    Cosa::Archivo {
        tamano: 1,
        suma: letra.to_string().repeat(64),
        ejecuta: false,
    }
}

fn entrada(cosa: Cosa, de: &[(&str, u64)], fecha: i64) -> Entrada {
    Entrada {
        ruta: "a.txt".into(),
        cosa,
        version: version(de),
        fecha,
        marcado: false,
        quien: String::new(),
        antes: None,
    }
}

#[test]
fn lo_que_el_otro_ya_conocia_se_cambia_y_lo_de_a_la_vez_no() {
    let vieja = entrada(archivo('a'), &[("a", 1)], 10);
    let nueva = entrada(archivo('b'), &[("a", 1), ("b", 1)], 5);
    assert_eq!(
        decidir(Some(&vieja), &nueva),
        Paso::Poner,
        "aunque su reloj vaya atrasado"
    );
    assert_eq!(decidir(Some(&nueva), &vieja), Paso::Nada);
    assert_eq!(decidir(None, &nueva), Paso::Poner);
    // Los dos a la vez: uno aparta el suyo y el otro no hace nada. Nunca los dos, ni ninguno.
    let otra = entrada(archivo('c'), &[("a", 2)], 20);
    assert_eq!(decidir(Some(&nueva), &otra), Paso::Apartar);
    assert_eq!(decidir(Some(&otra), &nueva), Paso::Nada);
    // También con la misma fecha.
    let igual_de_vieja = Entrada { fecha: 5, ..otra };
    let pasos = [
        decidir(Some(&nueva), &igual_de_vieja),
        decidir(Some(&igual_de_vieja), &nueva),
    ];
    assert!(
        pasos.contains(&Paso::Apartar) && pasos.contains(&Paso::Nada),
        "{pasos:?}"
    );
}

#[test]
fn cambiarlo_manda_sobre_quitarlo() {
    let quitada = entrada(Cosa::Nada, &[("a", 2)], 0);
    let cambiada = entrada(archivo('b'), &[("a", 1), ("b", 1)], 0);
    assert_eq!(decidir(Some(&quitada), &cambiada), Paso::Poner);
    assert_eq!(decidir(Some(&cambiada), &quitada), Paso::Nada);
    // Pero quitar lo que ya se conocía, se quita.
    let sabiendo = entrada(Cosa::Nada, &[("a", 2), ("b", 1)], 0);
    assert_eq!(decidir(Some(&cambiada), &sabiendo), Paso::Poner);
}

#[test]
fn lo_mismo_en_los_dos_no_hace_nada_en_el_disco() {
    let mia = entrada(archivo('a'), &[("a", 1)], 1);
    let suya = entrada(archivo('a'), &[("b", 1)], 9);
    assert_eq!(decidir(Some(&mia), &suya), Paso::Apuntar);
    let junta = Entrada {
        version: mia.version.con(&suya.version),
        ..mia.clone()
    };
    assert_eq!(decidir(Some(&junta), &suya), Paso::Nada);
    assert_eq!(decidir(Some(&junta), &junta), Paso::Nada);
}

#[test]
fn quien_escribio_encima_de_lo_que_hay_aqui_no_deja_una_copia_de_sobra() {
    let mia = entrada(archivo('a'), &[("a", 1), ("b", 1)], 1);
    let mut suya = entrada(archivo('c'), &[("a", 2)], 2);
    assert_eq!(decidir(Some(&mia), &suya), Paso::Apartar);
    suya.antes = Some("a".repeat(64));
    assert_eq!(decidir(Some(&mia), &suya), Paso::Poner);
    assert_eq!(decidir(Some(&suya), &mia), Paso::Nada);
    // Cada uno puso lo que tenía el otro: si los dos cedieran, se lo cambiarían sin parar.
    let mut mia = mia;
    mia.antes = Some("c".repeat(64));
    let pasos = [decidir(Some(&mia), &suya), decidir(Some(&suya), &mia)];
    assert_eq!(pasos, [Paso::Apartar, Paso::Nada]);
}

#[test]
fn una_carpeta_no_se_aparta_nunca() {
    let carpeta = entrada(Cosa::Carpeta, &[("a", 1)], 0);
    let suelto = entrada(archivo('a'), &[("b", 1)], 99);
    assert_eq!(decidir(Some(&carpeta), &suelto), Paso::Nada);
    assert_eq!(decidir(Some(&suelto), &carpeta), Paso::Apartar);
}

/// El Mac restaurado no repite un número que ya dio.
#[test]
fn la_cuenta_no_vuelve_atras_con_una_copia_vieja() {
    let antes = version(&[("a", 1)]).cambiada_en("a", 1_000);
    let despues = version(&[("a", 1)]).cambiada_en("a", 2_000);
    assert_eq!(despues.frente_a(&antes), Some(Ordering::Greater));
    // Con el reloj atrasado, al menos sube uno.
    assert_eq!(
        antes.cambiada_en("a", 0).frente_a(&antes),
        Some(Ordering::Greater)
    );
}

#[test]
fn lo_que_viene_de_otro_no_puede_salir_de_la_carpeta() {
    let vale = |ruta: &str| {
        let e = entrada(archivo('a'), &[("a", 1)], 0);
        Entrada {
            ruta: ruta.into(),
            ..e
        }
        .vale()
    };
    assert!(vale("Informes/2026/año.txt") && vale(".oculto") && vale("a/b.c/d"));
    for mala in [
        "",
        "/",
        "/etc/passwd",
        "..",
        "../x",
        "a/../b",
        "a//b",
        "a/",
        "./a",
        "a\0b",
        "a\nb",
        "an\u{303}o.txt",
        ".DS_Store",
        "x/._a",
        ".undaload-iguales/x",
        "peli.mkv.part",
    ] {
        assert!(!vale(mala), "{mala:?}");
    }
    assert!(!vale(&"a/".repeat(80)) && !vale(&"a".repeat(300)));
    let sin_suma = entrada(
        Cosa::Archivo {
            tamano: 1,
            suma: "zz".into(),
            ejecuta: false,
        },
        &[("a", 1)],
        0,
    );
    assert!(!sin_suma.vale() && !entrada(archivo('a'), &[], 0).vale());
}

#[test]
fn un_enlace_solo_lleva_a_algo_de_la_misma_carpeta() {
    assert!(enlace_vale("App.app/Contents/A", "../B/c") && enlace_vale("a", "b"));
    for (ruta, a) in [
        ("a", "/etc/passwd"),
        ("a", "../b"),
        ("a/b", "../../c"),
        ("a/b", "c/../../../d"),
        ("a", ""),
    ] {
        assert!(!enlace_vale(ruta, a), "{ruta} → {a}");
    }
}

#[test]
fn vaciar_la_carpeta_se_pregunta_y_quitar_unos_pocos_no() {
    assert!(son_muchos(340, 400) && son_muchos(21, 21));
    assert!(!son_muchos(20, 20) && !son_muchos(100, 5_000));
}

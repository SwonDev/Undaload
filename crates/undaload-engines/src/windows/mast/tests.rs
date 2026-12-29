use super::*;
use crate::windows::Grafico;
use crate::windows::arreglos::Ajuste;

#[test]
fn lo_que_dice_check_se_entiende() {
    let sin_visual = "absent      msvcp140.dll ?_Xbad@std@@  in OpenApoc.exe\n\
        absent      d3dx9_43.dll D3DXCreate  in OpenApoc.exe\n2 imports: 0 conformant\nbridges: none\n\
        blocked: what it needs at load is absent\n";
    let d = dictamen(2, sin_visual).expect("se entiende");
    assert_eq!(d.pide, [Componente::VisualCpp, Componente::DirectX]);
    assert_eq!(d.veredicto, Veredicto::Puede, "eso se pone");

    let rg = "absent      ntdll.dll NtCreateNamedPipeFile  in rg.exe\nblocked: what it needs at load is absent\n";
    assert_eq!(
        dictamen(2, rg).expect("se entiende").veredicto,
        Veredicto::Falta(vec!["ntdll.dll".into()])
    );
    let tarde = "absent      raro.dll x  (loaded late)  in a.exe\n";
    assert_eq!(
        dictamen(1, tarde).expect("se entiende").veredicto,
        Veredicto::Puede
    );
    assert!(dictamen(126, "").is_err());
}

#[test]
fn quien_firma_se_dice_tal_cual() {
    let de = |t: &str| {
        firmante(&format!(
            "kind       program with windows\nsigner     {t}\ncontainer  x\n"
        ))
    };
    assert_eq!(de("none"), Firmante::Nadie);
    assert_eq!(de("the signature isn't good"), Firmante::Mala);
    assert_eq!(
        de("OpenTTD Distribution Ltd"),
        Firmante::De("OpenTTD Distribution Ltd".into())
    );
    assert_eq!(firmante(""), Firmante::NoSeSabe);
}

#[test]
fn se_lee_si_pinta_se_cae_o_le_falta_algo() {
    let de = |t: &str| {
        let mut s = Senales::default();
        leer_salida(t, &mut s);
        s
    };
    let fps = |n: &str, pide: &str| {
        format!(
            "mast: 77: {n} frames a second shown, ms between 16.7; {pide} asked for, 16.6; waited 0.0\n"
        )
    };
    assert!(de(&fps("60.5", "60.0")).pinta);
    assert_eq!(de(&fps("60.5", "60.0")).fotogramas, Some(60.5));
    assert!(de(&fps("0.0", "0.5")).pinta, "uno por turnos");
    assert!(!de(&fps("0.0", "0.0")).pinta);
    assert!(!de("60.5 frames a second shown").pinta, "no lo dice Mast");
    assert!(
        de("mast: the program stopped with exception 0xc0000005 at 0x1, which is a.exe + 0x1\n")
            .caida
    );
    assert!(de("mast: native code used memory that isn't there: address 0x0\n").caida);
    let vc = de(
        "mast: boost.dll needs MSVCP140.dll, which is neither part of Mast nor beside the program\n\
        mast: juego.exe needs boost.dll, which is neither part of Mast nor beside the program\n",
    );
    assert_eq!(
        (vc.falta.as_deref(), vc.pide),
        (Some("MSVCP140.dll"), Some(Componente::VisualCpp))
    );
    let raro = de("mast: rg.exe needs NtCreateNamedPipeFile of ntdll.dll, which isn't there\n");
    assert_eq!(
        (raro.falta.as_deref(), raro.pide),
        (Some("ntdll.dll"), None)
    );
    let net = de(
        "You must install or update .NET to run this application.\nFramework: 'Microsoft.NETCore.App', version '9.0.0' (x64)\n",
    );
    assert_eq!(net.pide, Some(Componente::Net(9)));
}

#[test]
fn las_opciones_son_solo_de_ese_juego() {
    let como = Como {
        grafico: Some(Grafico::Dxvk),
        reglas: Reglas::Apagadas,
        ..Como::default()
    };
    let dicho = opciones(Path::new("/yo/juegos/uno/contenedores"), &como).expect("vale");
    assert_eq!(
        dicho,
        "choices 1\napps off\ngame /yo/juegos/uno/contenedores\nrules off\nbridges DXVK\n"
    );
    let con = Como {
        ajustes: [Ajuste::SinRetina, Ajuste::Metal3].into(),
        ..Como::default()
    };
    let dicho = opciones(Path::new("/yo/b"), &con).expect("vale");
    assert_eq!(
        dicho,
        "choices 1\napps off\ngame /yo/b\nset MULLION_D3D12_METAL4=0\nretina no\n"
    );
    assert!(opciones(Path::new("/yo/a\nset X=1"), &Como::default()).is_err());
}

#[test]
fn de_sus_reglas_solo_se_mira_si_puede_ser() {
    let r = leer_reglas(
        "games 1\n# nota\ngame ELDEN RING\nsteam 1245620\ninstead start_protected_game.exe Game/eldenring.exe\noffline yes\n\n\
         game Baldur's Gate 3\ninstead LariLauncher.exe bin/bg3_dx11.exe\nbridges DXVK,MetalVulkan\n\n\
         game Fall Guys\nanticheat yes\n",
    );
    assert_eq!(r.len(), 3);
    assert_eq!(
        r[0].programas,
        ["eldenring.exe"],
        "con el otro vienen muchos"
    );
    assert_eq!(r[0].juego.as_deref(), Some("Game/eldenring.exe"));
    assert!(r[0].sin_conexion && !r[1].sin_conexion && r[2].proteccion);
    assert!(r[0].es_de(&["eldenring.exe".into()], "") && r[2].es_de(&[], "fall guys"));
    assert!(!r[2].es_de(&["fallguys.exe".into()], "Fall"));
}

#[test]
fn vaciar_no_sigue_enlaces_ni_quita_la_carpeta() {
    let b = std::env::temp_dir().join(format!("undaload-vaciar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    for r in ["grafica/com.apple.metal/a", "partidas/1.sav"] {
        let r = b.join(r);
        std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
        std::fs::write(r, "x").expect("escribir");
    }
    std::os::unix::fs::symlink(b.join("partidas"), b.join("grafica/enlace")).expect("enlace");
    vaciar(&b.join("grafica")).expect("vaciar");
    assert_eq!(
        std::fs::read_dir(b.join("grafica")).expect("sigue").count(),
        0
    );
    assert!(b.join("partidas/1.sav").is_file());
    let _ = std::fs::remove_dir_all(b);
}

/// macOS borra lo que lleva tres días sin tocarse: a lo de un juego abierto se le pone la hora de ahora, y a lo demás no.
#[test]
fn lo_de_un_juego_abierto_no_envejece() {
    use std::os::unix::net::UnixListener;
    use std::time::SystemTime;
    let c = undaload_encierro::carpeta_corta().join("mantener");
    let _ = std::fs::remove_dir_all(&c);
    // SAFETY: solo pregunta por el grupo de este proceso.
    let yo = unsafe { libc::getpgrp() }.to_string();
    for (n, de) in [
        ("undaload-w-si", yo.as_str()),
        ("undaload-w-no", "2147483646"),
    ] {
        std::fs::create_dir_all(c.join(n).join("dentro")).unwrap();
        std::fs::write(c.join(n).join(DE_QUIEN), de).unwrap();
    }
    let enchufe = c.join("undaload-w-si/dentro/s");
    let _oye = UnixListener::bind(&enchufe).unwrap();
    let hace_dias = SystemTime::now() - Duration::from_secs(5 * 86_400);
    let hora = |r: &Path| r.symlink_metadata().unwrap().modified().unwrap();
    let de_nadie = c.join("undaload-w-no").join(DE_QUIEN);
    for ruta in [&enchufe, &de_nadie] {
        assert!(
            std::process::Command::new("/usr/bin/touch")
                .args(["-h", "-t", "202001010000"])
                .arg(ruta)
                .status()
                .unwrap()
                .success()
        );
        assert!(hora(ruta) < hace_dias);
    }
    mantener(&c);
    assert!(hora(&enchufe) > hace_dias && hora(&de_nadie) < hace_dias);
    std::fs::remove_dir_all(&c).unwrap();
}

/// Las viejas se quitan, menos la de un juego que lleve días abierto. Lo que no es de la app no se toca.
#[test]
fn se_barre_lo_que_ya_no_usa_nadie() {
    let c = std::env::temp_dir().join(format!("undaload-barrer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    let nueva = |n: &str, de: Option<&str>| {
        std::fs::create_dir_all(c.join(n)).unwrap();
        if let Some(de) = de {
            std::fs::write(c.join(n).join(DE_QUIEN), de).unwrap();
        }
    };
    // SAFETY: solo pregunta por el grupo de este proceso.
    let yo = unsafe { libc::getpgrp() }.to_string();
    nueva("undaload-w-abierto", Some(&yo));
    nueva("undaload-w-de-antes", None);
    nueva("undaload-w-cerrado", Some("2147483646"));
    nueva("undaload-w-raro", Some("0"));
    nueva("de-otro", None);
    std::fs::write(c.join("undaload-w-archivo"), "x").unwrap();
    std::fs::write(c.join("de-otro/suyo"), "x").unwrap();
    std::os::unix::fs::symlink(c.join("de-otro"), c.join("undaload-w-enlace")).unwrap();
    barrer(&c, Duration::from_secs(3_600));
    assert_eq!(std::fs::read_dir(&c).unwrap().count(), 7, "son recientes");
    std::thread::sleep(Duration::from_millis(20));
    barrer(&c, Duration::ZERO);
    let mut quedan: Vec<_> = std::fs::read_dir(&c)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    quedan.sort();
    assert_eq!(
        quedan,
        [
            "de-otro",
            "undaload-w-abierto",
            "undaload-w-archivo",
            "undaload-w-enlace",
            "undaload-w-raro"
        ]
    );
    assert!(c.join("de-otro/suyo").exists());
    std::fs::remove_dir_all(&c).unwrap();
}

/// Al vaciar los sombreadores se quita lo de dentro, y un enlace no lleva a borrar lo de otro sitio.
#[test]
fn vaciar_no_sale_de_su_carpeta() {
    let c = std::env::temp_dir().join(format!("undaload-vaciar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(c.join("grafica/juego")).unwrap();
    std::fs::create_dir_all(c.join("fuera")).unwrap();
    std::fs::write(c.join("fuera/partida"), "x").unwrap();
    std::fs::write(c.join("grafica/juego/a"), "x").unwrap();
    std::os::unix::fs::symlink(c.join("fuera"), c.join("grafica/enlace")).unwrap();
    std::os::unix::fs::symlink(c.join("fuera"), c.join("grafica/juego/otro")).unwrap();
    vaciar(&c.join("grafica")).unwrap();
    assert_eq!(std::fs::read_dir(c.join("grafica")).unwrap().count(), 0);
    assert!(c.join("fuera/partida").exists());
    std::fs::remove_dir_all(&c).unwrap();
}

/// Se vacía lo suyo y se deja su carpeta. Un enlace se quita sin seguirlo: lo que hay al otro lado no es de los juegos.
#[test]
fn al_vaciar_los_sombreadores_no_se_sale_de_su_carpeta() {
    let c = std::env::temp_dir().join(format!("undaload-sombreadores-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    let (suya, fuera) = (c.join("suya"), c.join("fuera"));
    std::fs::create_dir_all(suya.join("a/b")).expect("carpeta");
    std::fs::create_dir_all(&fuera).expect("carpeta");
    std::fs::write(suya.join("a/b/uno"), b"1").expect("escribir");
    std::fs::write(suya.join("dos"), b"2").expect("escribir");
    std::fs::write(fuera.join("de la persona"), b"3").expect("escribir");
    std::os::unix::fs::symlink(&fuera, suya.join("enlace")).expect("enlace");
    vaciar(&suya).expect("vaciar");
    assert_eq!(std::fs::read_dir(&suya).expect("sigue").count(), 0);
    assert!(fuera.join("de la persona").is_file());
    let _ = std::fs::remove_dir_all(&c);
}

#[test]
fn de_su_publicacion_solo_vale_el_de_este_mac() {
    assert!(es_su_archivo("Mast-1.0.1-arm64.dmg"));
    for no in [
        "Mast-1.0.1-x86_64.dmg",
        "Mast-1.0.1-arm64.dmg.sha256",
        "Otro-arm64.dmg",
        "",
    ] {
        assert!(!es_su_archivo(no), "{no}");
    }
}

/// Un programa de Windows preparado para romper a quien lo mira se queda sin nada: ni lo de la persona, ni lanzar otros, ni salir.
#[test]
fn al_mirar_un_programa_solo_se_ve_lo_suyo() {
    let base = std::env::temp_dir().join(format!("undaload-mirar-{}", std::process::id()));
    let (juego, motor) = (base.join("juego"), base.join("motor"));
    for carpeta in [&juego, &motor] {
        std::fs::create_dir_all(carpeta).expect("carpeta");
        std::fs::write(carpeta.join("a"), "a").expect("a");
    }
    std::fs::write(base.join("personal"), "secreto").expect("personal");
    let programa = juego.join("juego.exe");
    std::fs::write(&programa, "MZ").expect("programa");
    let va = |orden: &str, argumentos: &[&Path]| {
        let mut suya = para_mirar(Path::new(orden), &motor, &programa).expect("caja");
        let sale = suya.args(argumentos).output().expect("arranca");
        sale.status.success()
    };
    for suyo in [&programa, &juego.join("a"), &motor.join("a")] {
        assert!(va("/bin/cat", &[suyo]), "{}", suyo.display());
    }
    assert!(!va("/bin/cat", &[&base.join("personal")]));
    assert!(!va("/bin/cp", &[&programa, &juego.join("b")]));
    assert!(!va("/usr/bin/env", &[Path::new("/usr/bin/true")]));
    std::fs::remove_dir_all(base).expect("limpio");
}

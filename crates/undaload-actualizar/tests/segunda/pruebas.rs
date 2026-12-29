//! Lo que encontró en la actualización la segunda lectura de fuera, con el número de cada hallazgo. Las `aguanta_…` ya
//! pasaban antes de arreglarlo. Usan el banco de `de_una_a_otra.rs`: todo ocurre en su carpeta temporal y con su llavero.

use super::*;

const CONDUCTA: &str = "Contents/Resources/conducta";
const REGISTRO: &str = "actualizaciones/arranque.json";

fn conducta(app: &Path) -> String {
    fs::read_to_string(app.join(CONDUCTA)).unwrap_or_default()
}

/// Una app que dice ser la `version`, pero que ha hecho otro con un certificado que se ha hecho él.
fn de_otro(b: &Banco, version: &str) -> PathBuf {
    let app = b.raiz.join("obra/de-otro/Prueba.app");
    let _ = fs::remove_dir_all(&app);
    fabricar(&app, version, "de otro");
    firmar_con(&app, &certificados().de_otro);
    app
}

/// Cambia una por otra como lo haría cualquier programa: sin tocar los archivos de la que hay.
fn poner_en(app: &Path, otra: &Path) {
    fs::rename(app, app.with_extension("quitada")).expect("se aparta");
    fs::rename(otra, app).expect("se pone");
}

fn senal(cual: &str, pid: u32) {
    let hecho = Command::new("/bin/kill")
        .args([cual, &pid.to_string()])
        .status();
    assert!(hecho.expect("kill").success(), "{cual}");
}

/// `pid`, de quién es hijo, estado y orden de cada proceso.
fn todos() -> Vec<(u32, u32, String, String)> {
    let salida = Command::new("/bin/ps")
        .args(["-axww", "-o", "pid=,ppid=,stat=,command="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let (pid, padre) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            let estado = p.next()?.to_owned();
            Some((pid, padre, estado, p.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

fn preparar(b: &Banco) -> PathBuf {
    let preparada = b.dato(&format!("actualizaciones/ready-{}-1-1", "a".repeat(64)));
    fabricar(&preparada.join("unpacked/Prueba.app"), "0.2.0", "bien");
    preparada
}

/// La orden de cambiar, dada por otro programa a una Undaload auténtica.
fn cambiar(b: &Banco, preparada: &Path) -> Child {
    let nueva = preparada.join("unpacked/Prueba.app");
    Command::new(nueva.join("Contents/MacOS/prueba"))
        .args(["--apply-update", "--wait", "0", "--dest"])
        .arg(b.app())
        .arg("--staged")
        .arg(&nueva)
        .arg("--ready-dir")
        .arg(preparada)
        .args(["--exe-rel", "Contents/MacOS/prueba", "--version", "0.2.0"])
        .args(["--sha256", &"a".repeat(64), "--updates"])
        .arg(b.dato("actualizaciones"))
        .env("UNDALOAD_PRUEBA_DATOS", b.raiz.join("datos"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("la orden")
}

/// Llega hasta tener puesta la 0.2.0, sin abrirla.
fn con_la_nueva_puesta(nombre: &str, conducta: &str) -> Banco {
    let b = Banco::nuevo(nombre);
    b.publicar("0.2.0", conducta);
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    b
}

/// S1. `mac::los_mios` preguntaba por el número del proceso, y `codesign` contesta con lo que haya en su ruta. Se da la orden a
/// una auténtica, se la para nada más nacer, se cambia su paquete y se la deja seguir: se fiaba del certificado del otro. Hay
/// que borrar el suyo: si solo se aparta, macOS lo encuentra por su nombre nuevo. Con una señal a veces se paraba demasiado
/// pronto o demasiado tarde; así, siempre a tiempo.
#[test]
fn grave_1_quien_cambia_su_paquete_elige_de_quien_se_fia() {
    let b = Banco::nuevo("segunda-requisito");
    let preparada = preparar(&b);
    let otra = de_otro(&b, "0.2.0");
    fs::write(b.dato("no-atiendas"), "").expect("parada");
    let mut orden = cambiar(&b, &preparada);
    // Ya dentro de su programa: antes de eso la mata macOS al faltarle el archivo.
    b.esperar("nace", || b.dato("parada").exists());
    let suya = preparada.join("unpacked/Prueba.app");
    fs::remove_dir_all(&suya).expect("se borra");
    fs::rename(&otra, &suya).expect("se pone");
    fs::remove_file(b.dato("no-atiendas")).expect("sigue");
    b.acaba(&mut orden);
    assert!(
        orden.wait().expect("fin").code().is_some(),
        "la ha matado macOS"
    );
    assert_eq!(conducta(&b.app()), "bien", "ha puesto la de otro");
}

/// S2. Al cerrar, `sin_tocar` compara lo preparado con `staged-bundle.json`, que está al lado y no va firmado; `rune-update`,
/// si no le cuadra, se conforma con cualquier firma. Y quien hace el cambio, que es quien mira de quién es, es ya el otro.
#[test]
fn grave_2_con_el_recibo_falsificado_no_entra_la_de_otro() {
    use std::os::unix::fs::MetadataExt;
    std::thread::scope(|s| {
        for como in ["cerrar", "instalar"] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("segunda-recibo-{como}"));
                b.publicar("0.2.0", "bien");
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                let preparada = b.preparada();
                poner_en(&preparada, &de_otro(&b, "0.2.0"));
                let ruta = b.dato("actualizaciones/staged-bundle.json");
                let mut recibo: serde_json::Value =
                    serde_json::from_slice(&fs::read(&ruta).expect("recibo")).expect("recibo");
                let app = preparada.symlink_metadata().expect("app");
                let exe = preparada.join("Contents/MacOS/prueba").metadata();
                let exe = exe.expect("ejecutable");
                recibo["exe_dev"] = exe.dev().into();
                recibo["exe_ino"] = exe.ino().into();
                recibo["exe_size"] = exe.size().into();
                recibo["exe_ctime_nsec"] = (exe.ctime() * 1_000_000_000 + exe.ctime_nsec()).into();
                recibo["app_dev"] = app.dev().into();
                recibo["app_ino"] = app.ino().into();
                fs::write(&ruta, recibo.to_string()).expect("recibo");
                b.pedir(como);
                let limite = Instant::now() + Duration::from_secs(8);
                while Instant::now() < limite && conducta(&b.app()) == "bien" {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let puesta = conducta(&b.app());
                let _ = vieja.kill();
                let _ = vieja.wait();
                assert_eq!(puesta, "bien", "{como}: ha puesto la de otro");
            });
        }
    });
}

/// S3. Entre mirar y mover no hay «milisegundos», sino lo que quiera el otro: se para a quien hace el cambio mientras
/// `codesign` mira por él, se cambia lo ya mirado y se le deja seguir. También si encuentra la copia que se está mirando.
#[test]
fn grave_3_lo_que_se_mira_es_lo_que_se_pone() {
    std::thread::scope(|s| {
        for cual in ["preparada", "copia"] {
            // Con el Mac cargado puede no verse mirar la copia: entonces no se ha atacado nada, y se repite.
            s.spawn(move || {
                let atacada = (0..8).any(|vez| cambiar_lo_ya_mirado(cual, vez));
                assert!(atacada, "{cual}: no se le ha visto mirar");
            });
        }
    });
}

/// Dice si ha llegado a tiempo.
fn cambiar_lo_ya_mirado(cual: &str, vez: u32) -> bool {
    let b = Banco::nuevo(&format!("segunda-mirar-y-mover-{cual}-{vez}"));
    let preparada = preparar(&b);
    // Lo que pesa la de verdad: mirarla lleva un rato.
    let suya = preparada.join("unpacked/Prueba.app");
    fs::write(suya.join("Contents/Resources/peso"), vec![7; 200 << 20]).expect("peso");
    firmar(&suya);
    let otra = de_otro(&b, "0.2.0");
    let mut orden = cambiar(&b, &preparada);
    let suyo = orden.id();
    // La copia, y no lo ya puesto, que se mira después: eso lo puede cambiar cualquiera sin ayuda de Undaload.
    let el_que_mira = || {
        let mut hay = todos().into_iter();
        hay.find(|p| p.1 == suyo && p.3.contains("--verify") && p.3.contains("/stage-"))
    };
    let (mira, _, _, mirando) = loop {
        if let Some(mira) = el_que_mira() {
            break mira;
        }
        if orden.try_wait().expect("proceso").is_some() {
            return false;
        }
    };
    senal("-STOP", suyo);
    b.esperar("acaba de mirar", || {
        !todos().iter().any(|p| p.0 == mira && !p.2.contains('Z'))
    });
    let mirada = if cual == "copia" {
        let raiz = b.raiz.to_str().expect("ruta");
        PathBuf::from(&mirando[mirando.rfind(raiz).expect("lo que mira")..])
    } else {
        suya
    };
    if version_de(&mirada) != "0.2.0" {
        // La señal ha llegado tarde: lo mirado ya no está ahí.
        senal("-CONT", suyo);
        b.acaba(&mut orden);
        return false;
    }
    poner_en(&mirada, &otra);
    senal("-CONT", suyo);
    b.acaba(&mut orden);
    assert_eq!(conducta(&b.app()), "bien", "{cual}: ha puesto la de otro");
    assert!(
        bien_firmada(&b.app()) && b.a_la_vista().len() == 1,
        "{cual}"
    );
    // Lo preparado no lo ha tocado nadie en un caso, y en el otro ya no hace falta mirarlo: vale la copia.
    let espera = if cual == "copia" { "0.1.0" } else { "0.2.0" };
    assert_eq!(b.version(), espera, "{cual}");
    let copias = b.a_medias();
    assert!(
        !copias.iter().any(|c| c.starts_with("stage-")),
        "{copias:?}"
    );
    true
}

/// S4. En el ensayo se mira la firma, se copia la app, se copian los datos y entonces se ejecuta. En ese rato se cambia, corre
/// como hijo de Undaload, y al volver a dejar la buena la huella cuadra.
#[test]
fn grave_4_lo_que_se_ejecuta_en_el_ensayo_es_lo_que_se_miro() {
    let b = Banco::nuevo("segunda-ensayo");
    b.publicar("0.2.0", "bien");
    let marca = b.raiz.join("ejecutado");
    let otra = b.raiz.join("obra/de-otro/Prueba.app");
    fs::create_dir_all(otra.join("Contents/MacOS")).expect("carpeta");
    let programa = otra.join("Contents/MacOS/prueba");
    fs::write(
        &programa,
        format!(
            "#!/bin/sh\n/bin/echo \"$1 $PPID\" > '{}'\n",
            marca.display()
        ),
    )
    .expect("programa");
    permisos(&programa, 0o755);
    // Mientras se copian los datos, que es cuando hay tiempo. Se la para ahí: buscando el momento, a veces no se llegaba.
    fs::write(b.dato("no-copies"), "").expect("parada");
    let mut vieja = b.abrir();
    b.esperar("copia los datos", || b.dato("copiando").exists());
    let preparada = b.preparada();
    let buena = preparada.with_extension("quitada");
    poner_en(&preparada, &otra);
    fs::remove_file(b.dato("no-copies")).expect("sigue");
    let limite = Instant::now() + Duration::from_secs(5);
    while !marca.exists() && Instant::now() < limite {
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = fs::rename(&preparada, preparada.with_extension("usada"));
    let _ = fs::rename(&buena, &preparada);
    std::thread::sleep(Duration::from_secs(2));
    let dicho = fs::read_to_string(&marca);
    let diario = b.diario();
    let suyo = vieja.id();
    let _ = vieja.kill();
    let _ = vieja.wait();
    assert!(
        dicho.is_err(),
        "la {suyo} ha ejecutado lo de otro con {dicho:?}; después:\n{diario}"
    );
}

/// S6. La que va firmada con otro certificado no se apunta en ningún sitio: se baja entera cada vez que se abre. Es lo que
/// verían todos el día que haya que firmar con uno nuevo.
#[test]
fn molesta_6_la_de_otro_certificado_no_se_baja_cada_vez() {
    let b = Banco::nuevo("segunda-certificado");
    let paquete = b.empaquetar("0.2.0", "bien", |app| {
        firmar_con(app, &certificados().de_otro);
    });
    let ruta = b.anunciar(&b.clave, "0.2.0", &paquete);
    for vez in 1..=4 {
        let mut app = b.abrir();
        b.esperar("se decide", || {
            b.diario().matches(r#"Descartada("0.2.0")"#).count() == vez
        });
        b.pedir("cerrar");
        b.acaba(&mut app);
    }
    let bajadas = b.pedidos(&ruta).len();
    assert!(bajadas <= 2, "{bajadas} descargas en 4 aperturas");
}

/// S7. Pide estrenarla ya y la de antes tarda más de un minuto en irse: quien iba a abrir la nueva se va sin abrir ninguna.
#[test]
fn molesta_7_si_tarda_en_cerrarse_se_abre_alguna() {
    let b = Banco::nuevo("segunda-tarda");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("no-acabes"), "").expect("no acabes");
    b.pedir("instalar");
    std::thread::sleep(Duration::from_secs(66));
    fs::remove_file(b.dato("no-acabes")).expect("acaba");
    b.acaba(&mut vieja);
    std::thread::sleep(Duration::from_secs(5));
    let abiertas = b.diario().matches("abre ").count();
    assert_eq!(abiertas, 2, "se ha quedado cerrada: {}", b.diario());
}

/// Cerrarla bien a los siete y a los nueve segundos de estrenarla, con el registro libre y sin poder escribirlo: ni vuelve
/// la de antes, ni se pierde lo hecho, y a la siguiente sigue la nueva.
#[test]
fn aguanta_cerrarla_a_los_siete_y_a_los_nueve_segundos() {
    std::thread::scope(|s| {
        for (caso, segundos, cerrojo) in [
            ("7", 7_000, false),
            ("9", 9_000, false),
            ("7-sin-apuntar", 7_000, true),
            ("9-sin-apuntar", 9_000, true),
        ] {
            s.spawn(move || {
                let b = con_la_nueva_puesta(&format!("segunda-cierre-{caso}"), "bien");
                let mut nueva = b.abrir();
                b.espera("abre 0.2.0");
                let desde = Instant::now();
                // La de prueba apunta que abre y luego escribe su base: en medio, pisaría la que se escribe aquí.
                b.esperar("escribe su base", || b.base() == "de la 0.2.0");
                let chflags = |como: &str| {
                    let hecho = Command::new("/usr/bin/chflags")
                        .arg(como)
                        .arg(b.dato(REGISTRO))
                        .status();
                    assert!(hecho.expect("chflags").success());
                };
                if cerrojo {
                    std::thread::sleep(Duration::from_millis(500));
                    chflags("uchg");
                }
                fs::write(b.dato("undaload.db"), "lo que he hecho hoy").expect("base");
                std::thread::sleep(Duration::from_millis(segundos).saturating_sub(desde.elapsed()));
                b.pedir("cerrar");
                b.acaba(&mut nueva);
                // Más que la paciencia de quien vigila, que aquí son doce segundos.
                std::thread::sleep(Duration::from_secs(8));
                if cerrojo {
                    chflags("nouchg");
                }
                assert_eq!(
                    (b.version().as_str(), b.base().as_str()),
                    ("0.2.0", "lo que he hecho hoy"),
                    "{caso}: {}",
                    b.diario()
                );
                let mut nueva = b.abrir();
                b.esperar("otra vez", || b.diario().matches("abre 0.2.0").count() == 2);
                b.asentada("0.2.0");
                b.pedir("cerrar");
                b.acaba(&mut nueva);
                assert!(!b.diario().contains("vuelta=0.2.0"), "{}", b.diario());
            });
        }
    });
}

/// `anterior` como enlace a una que no es de Undaload, o a una que sí: ni se ejecuta la primera ni se pierde la app.
#[test]
fn aguanta_un_enlace_en_lugar_de_la_guardada() {
    let b = con_la_nueva_puesta("segunda-enlace", "muere-despues");
    let anterior = b.dato("actualizaciones/anterior");
    let otra = de_otro(&b, "0.1.0");
    fs::remove_dir_all(&anterior).expect("fuera");
    std::os::unix::fs::symlink(&otra, &anterior).expect("enlace");
    let _ = b.abrir().wait();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(
        (b.version().as_str(), conducta(&b.app()).as_str()),
        ("0.2.0", "muere-despues")
    );
    assert!(bien_firmada(&b.app()) && otra.exists());
}

/// Dos órdenes de cambiar a la vez: entra una, entera.
#[test]
fn aguanta_dos_a_la_vez() {
    let b = Banco::nuevo("segunda-dos");
    let preparada = preparar(&b);
    let (mut una, mut otra) = (cambiar(&b, &preparada), cambiar(&b, &preparada));
    b.acaba(&mut una);
    b.acaba(&mut otra);
    assert_eq!(b.a_la_vista(), [b.app()]);
    assert_eq!(
        (b.version().as_str(), bien_firmada(&b.app())),
        ("0.2.0", true)
    );
}

/// El `+` de `codesign` no sale en su manual. Con él contesta por el programa en marcha; sin él, por lo que haya ahora en su
/// ruta. Si un día deja de valer, `mac::los_mios` se fiaría de quien no debe, y esto lo dice.
#[test]
fn grave_1_codesign_sabe_mirar_el_programa_en_marcha() {
    let b = Banco::nuevo("segunda-en-marcha");
    fs::write(b.dato("otra-cuenta"), "").expect("sigue abierta");
    let app = b.raiz.join("obra/en-marcha/Prueba.app");
    fabricar(&app, "0.1.0", "bien");
    let mut suya = Command::new(app.join("Contents/MacOS/prueba"))
        .arg("--otra-cuenta")
        .env("UNDALOAD_PRUEBA_DATOS", b.raiz.join("datos"))
        .stdin(Stdio::null())
        .spawn()
        .expect("abre");
    let requisito = |cual: String| {
        let dicho = Command::new("/usr/bin/codesign")
            .args(["-d", "-r-", &cual])
            .output()
            .expect("codesign");
        String::from_utf8_lossy(&dicho.stdout).to_lowercase()
    };
    let (con, sin) = (format!("+{}", suya.id()), suya.id().to_string());
    let [nuestro, de_otro_] =
        [&certificados().nuestro, &certificados().de_otro].map(|h| h.to_lowercase());
    b.esperar("en marcha", || requisito(con.clone()).contains(&nuestro));
    let otra = de_otro(&b, "0.1.0");
    fs::remove_dir_all(&app).expect("se borra");
    fs::rename(&otra, &app).expect("se pone");
    let (con, sin) = (requisito(con), requisito(sin));
    fs::remove_file(b.dato("otra-cuenta")).expect("acaba");
    suya.wait().expect("fin");
    assert!(!con.contains(&de_otro_), "con el + se fía del otro: {con}");
    assert!(sin.contains(&de_otro_), "sin el + ya no hace falta: {sin}");
}

/// La orden que recibe la app instalada también la puede dar cualquiera: solo pone una auténtica, posterior y la que se dice.
#[test]
fn grave_2_a_la_instalada_no_se_le_cuela_otra() {
    let b = Banco::nuevo("segunda-instalada");
    let preparada = preparar(&b);
    let nueva = preparada.join("unpacked/Prueba.app");
    let huella = |app: &Path| {
        let dicho = Command::new("/usr/bin/codesign")
            .args(["-d", "-vvv"])
            .arg(app)
            .output();
        let dicho = String::from_utf8_lossy(&dicho.expect("codesign").stderr).into_owned();
        let suya = dicho.lines().find_map(|l| l.strip_prefix("CDHash="));
        suya.expect("huella").to_owned()
    };
    let poner = |firma: &str, version: &str| {
        // Sin apuntar que se ha pedido no se llega a mirar la app, y todo saldría con 3 por eso.
        let pedida = serde_json::json!({ "entrega": {
            "de": "0.1.0", "a": version, "via": "al-cerrar", "huella": "a".repeat(64),
        }});
        fs::write(b.dato(REGISTRO), pedida.to_string()).expect("se apunta");
        let _ = fs::remove_file(b.dato("diario.txt"));
        let mut orden = Command::new(b.app().join("Contents/MacOS/prueba"))
            .args(["--poner-1", firma, "--apply-update", "--wait", "0"])
            .arg("--dest")
            .arg(b.app())
            .arg("--staged")
            .arg(&nueva)
            .arg("--ready-dir")
            .arg(&preparada)
            .args(["--exe-rel", "Contents/MacOS/prueba", "--version", version])
            .args(["--sha256", &"a".repeat(64), "--updates"])
            .arg(b.dato("actualizaciones"))
            .env("UNDALOAD_PRUEBA_DATOS", b.raiz.join("datos"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("la orden");
        b.acaba(&mut orden);
        orden.wait().expect("fin").code()
    };
    let por = |motivo: &str| {
        let dicho = fs::read_to_string(b.dato("diario.txt")).unwrap_or_default();
        assert!(dicho.contains(motivo), "no es por «{motivo}»: {dicho}");
    };
    let de_nuevo = || {
        let _ = fs::remove_dir_all(&preparada);
        fabricar(&nueva, "0.2.0", "bien");
    };
    // Auténtica, pero no la que pasó el ensayo.
    assert_eq!(poner(&"0".repeat(40), "0.2.0"), Some(3));
    por("no es lo que pasó el ensayo");
    assert_eq!(b.version(), "0.1.0");
    // Con otro número del que se dice.
    de_nuevo();
    assert_eq!(poner(&huella(&nueva), "0.3.0"), Some(3));
    por("no es la versión que se esperaba");
    assert_eq!(b.version(), "0.1.0");
    // De otro, y él dice su huella.
    de_nuevo();
    let otra = de_otro(&b, "0.2.0");
    fs::remove_dir_all(&nueva).expect("fuera");
    fs::rename(&otra, &nueva).expect("se pone");
    assert_eq!(poner(&huella(&nueva), "0.2.0"), Some(3));
    por("lo preparado no vale");
    assert_eq!(b.version(), "0.1.0");
    // Un enlace a una auténtica que está en otro sitio: lo que se pondría es el enlace.
    de_nuevo();
    let fuera = b.raiz.join("obra/fuera/Prueba.app");
    fabricar(&fuera, "0.2.0", "bien");
    fs::remove_dir_all(&nueva).expect("fuera");
    std::os::unix::fs::symlink(&fuera, &nueva).expect("enlace");
    let _ = poner(&huella(&fuera), "0.2.0");
    assert_eq!(b.version(), "0.1.0");
    assert!(fuera.exists() && b.app().symlink_metadata().expect("app").is_dir());
    // Y la buena, sí, sin dejar restos.
    let _ = fs::remove_file(&nueva);
    de_nuevo();
    assert_eq!(poner(&huella(&nueva), "0.2.0"), Some(0));
    assert_eq!((b.version().as_str(), b.a_medias().len()), ("0.2.0", 0));
}

/// Pasa el ensayo y luego no llega ni a coger los datos: nadie la vigila todavía. Quien la ha puesto vuelve a la de antes.
#[test]
fn si_la_nueva_no_llega_a_empezar_vuelve_la_de_antes() {
    let b = Banco::nuevo("segunda-no-empieza");
    b.publicar("0.2.0", "no-empieza");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    // Lo que se le deja para empezar son cuarenta y cinco segundos.
    std::thread::sleep(Duration::from_secs(40));
    b.esperar("vuelve", || b.diario().matches("abre 0.1.0").count() == 2);
    assert_eq!(
        (b.version().as_str(), b.base().as_str()),
        ("0.1.0", "de la 0.1.0")
    );
    b.cerrar();
}

/// S10. «Se ve» lo decía un hilo aparte aunque la ventana no respondiera. Si se cuelga nada más abrirse, se cierra y vuelve la
/// de antes. Si se cuelga después de verse no se la mata, pero en cuanto la persona la fuerza a salir vuelve, a la primera.
#[test]
fn molesta_10_la_que_se_cuelga_no_se_queda() {
    std::thread::scope(|s| {
        for (conducta, forzarla) in [("se-cuelga-pronto", false), ("se-cuelga-tarde", true)] {
            s.spawn(move || {
                let b = con_la_nueva_puesta(&format!("segunda-{conducta}"), conducta);
                let mut nueva = b.abrir();
                b.espera("abre 0.2.0");
                if forzarla {
                    // Más que la paciencia de quien vigila, que aquí son doce segundos.
                    std::thread::sleep(Duration::from_secs(16));
                    assert!(
                        nueva.try_wait().expect("proceso").is_none(),
                        "la han matado"
                    );
                    nueva.kill().expect("salir a la fuerza");
                }
                // La colgada se iría sola a los dos minutos.
                b.acaba(&mut nueva);
                b.espera("abre 0.1.0 vuelta=0.2.0");
                assert_eq!(b.base(), "de la 0.1.0");
                assert_eq!(b.diario().matches("abre 0.2.0").count(), 1);
                b.cerrar();
            });
        }
    });
}

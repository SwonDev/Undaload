//! Lo que encontró en la actualización quien la leyó de fuera, con el número de cada hallazgo. Usan el banco de
//! `de_una_a_otra.rs`.

use super::*;

const CONDUCTA: &str = "Contents/Resources/conducta";

fn conducta(app: &Path) -> String {
    fs::read_to_string(app.join(CONDUCTA)).unwrap_or_default()
}

/// Una app bien firmada que no es de Undaload, con la misma ficha: sin certificado la puede hacer cualquiera.
fn de_otro(app: &Path, version: &str, firma: &str) {
    let _ = fs::remove_dir_all(app);
    fabricar(app, version, "de otro");
    firmar_con(app, firma);
}

fn espera_a(segundos: &str) -> Child {
    Command::new("/bin/sleep")
        .arg(segundos)
        .spawn()
        .expect("sleep")
}

/// La orden de cambiar, dada por otro programa. `espera` es el proceso al que dice que hay que esperar.
fn cambiar(b: &Banco, preparada: &Path, espera: u32) -> Child {
    let nueva = preparada.join("unpacked/Prueba.app");
    Command::new(nueva.join("Contents/MacOS/prueba"))
        .args(["--apply-update", "--wait", &espera.to_string(), "--dest"])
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

fn preparar(b: &Banco) -> PathBuf {
    let preparada = b.dato(&format!("actualizaciones/ready-{}-1-1", "a".repeat(64)));
    fabricar(&preparada.join("unpacked/Prueba.app"), "0.2.0", "bien");
    preparada
}

/// Hallazgo 1. Undaload lanzaba lo que hubiera en `actualizaciones/anterior` sin mirar su firma: solo leía su número. Bastaba
/// con dejar ahí un programa y borrar `confirmada` del registro. No hacía falta que hubiera una versión nueva.
#[test]
fn lo_que_otro_deje_como_anterior_no_se_ejecuta() {
    let b = Banco::nuevo("t379-anterior");
    let (anterior, marca) = (b.dato("actualizaciones/anterior"), b.raiz.join("ejecutado"));
    fabricar(&anterior, "0.0.9", "bien");
    let programa = anterior.join("Contents/MacOS/prueba");
    fs::write(
        &programa,
        format!("#!/bin/sh\n/bin/echo \"$1\" > '{}'\n", marca.display()),
    )
    .expect("programa");
    assert!(!bien_firmada(&anterior), "ni siquiera está firmada");
    fs::write(
        b.dato("actualizaciones/arranque.json"),
        r#"{"novedades":"0.1.0"}"#,
    )
    .expect("registro");
    let mut app = b.abrir();
    b.espera("abre 0.1.0");
    std::thread::sleep(Duration::from_secs(1));
    b.pedir("cerrar");
    b.acaba(&mut app);
    let dicho = fs::read_to_string(&marca);
    assert!(dicho.is_err(), "Undaload lo ha ejecutado con {dicho:?}");
}

/// Hallazgo 2. La huella con la que se reconoce lo ensayado se tomaba al acabar el ensayo, y no de lo que se comprobó.
#[test]
fn lo_que_se_cambia_durante_el_ensayo_no_se_instala() {
    let b = Banco::nuevo("t379-ensayo");
    b.publicar("0.2.0", "tarda-en-ensayar");
    let mut vieja = b.abrir();
    b.espera(r#"Ensayando("0.2.0")"#);
    std::thread::sleep(Duration::from_secs(1));
    let preparada = b.preparada();
    fs::write(preparada.join(CONDUCTA), "de otro").expect("cambiada");
    firmar_con(&preparada, SIN_CERTIFICADO);
    b.esperar("acaba el ensayo", || {
        ["Lista(", "Descartada(", "Fallo("]
            .iter()
            .any(|e| b.diario().contains(e))
    });
    assert!(!b.diario().contains("Lista("), "{}", b.diario());
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("nadie la cambia", || b.quien_cambia().is_none());
    assert_ne!(
        conducta(&b.app()),
        "de otro",
        "se ha instalado: {}",
        b.diario()
    );
}

/// Hallazgo 3a. Quien da la orden elige a qué proceso se espera, y mientras cambia lo preparado. Después solo se miraba que
/// estuviera bien firmado, no por quién ni qué versión era.
#[test]
fn lo_que_se_cambia_mientras_espera_no_se_instala() {
    let de_otro_certificado = certificados().de_otro.as_str();
    std::thread::scope(|s| {
        for (caso, version, firma) in [
            ("vieja", "0.0.1", SIN_CERTIFICADO),
            // Auténtica y de Undaload, pero anterior a la instalada.
            ("vieja-nuestra", "0.0.1", certificados().nuestro.as_str()),
            ("nueva", "0.3.0", SIN_CERTIFICADO),
            ("de-otro", "0.3.0", de_otro_certificado),
        ] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("t379-espera-{caso}"));
                let preparada = preparar(&b);
                let mut espera = espera_a("3");
                let mut orden = cambiar(&b, &preparada, espera.id());
                std::thread::sleep(Duration::from_secs(1));
                de_otro(&preparada.join("unpacked/Prueba.app"), version, firma);
                espera.wait().expect("sleep");
                b.acaba(&mut orden);
                assert_eq!(
                    (b.version().as_str(), conducta(&b.app()).as_str()),
                    ("0.1.0", "bien"),
                    "{caso}"
                );
            });
        }
    });
}

/// Hallazgo 3b. Si el proceso tardaba más de un minuto en irse no se miraba nada: ni la firma ni de quién son los datos.
#[test]
fn si_tarda_mas_de_un_minuto_se_mira_lo_mismo() {
    let b = Banco::nuevo("t379-minuto");
    let preparada = preparar(&b);
    fs::write(
        preparada.join("unpacked/Prueba.app").join(CONDUCTA),
        "de otro",
    )
    .expect("tocada");
    // Sin esperar, se nota.
    let otra = Banco::nuevo("t379-minuto-control");
    let suya = preparar(&otra);
    fs::write(suya.join("unpacked/Prueba.app").join(CONDUCTA), "de otro").expect("tocada");
    let mut control = cambiar(&otra, &suya, 0);
    otra.acaba(&mut control);
    assert_eq!(otra.version(), "0.1.0", "el control");
    let mut espera = espera_a("65");
    let mut orden = cambiar(&b, &preparada, espera.id());
    espera.wait().expect("sleep");
    b.acaba(&mut orden);
    assert!(
        bien_firmada(&b.app()),
        "se ha instalado sin mirar: es la {}",
        b.version()
    );
    assert_eq!(b.version(), "0.1.0");
}

/// Hallazgo 3c. Ni la orden ni quien la cumple miraban la marca: la publicada ocupaba el sitio de la de este Mac, y al revés.
#[test]
fn con_una_orden_tampoco_entra_la_de_la_otra_copia() {
    let b = Banco::nuevo("t379-marca");
    let preparada = preparar(&b);
    let app = preparada.join("unpacked/Prueba.app");
    let ficha = app.join("Contents/Info.plist");
    let mia = fs::read_to_string(&ficha).expect("ficha");
    let suya = if undaload_actualizar::MARCA.is_some() {
        mia.replace("<key>UndaloadCopia</key><string>propia</string>", "")
    } else {
        mia.replace(
            "</dict>",
            "<key>UndaloadCopia</key><string>propia</string></dict>",
        )
    };
    assert_ne!(mia, suya);
    fs::write(&ficha, suya).expect("ficha");
    firmar(&app);
    let mut orden = cambiar(&b, &preparada, 0);
    b.acaba(&mut orden);
    assert_eq!(b.version(), "0.1.0", "ha entrado la de la otra copia");
}

/// Hallazgo 4. Con la 0.2.0 dada por buena hace tiempo, otro programa la cambiaba por una anterior.
#[test]
fn una_version_asentada_no_vuelve_atras_por_una_orden() {
    let b = Banco::nuevo("t379-atras");
    fabricar(&b.app(), "0.2.0", "bien");
    fs::write(
        b.dato("actualizaciones/arranque.json"),
        r#"{"confirmada":"0.2.0","novedades":"0.2.0"}"#,
    )
    .expect("registro");
    let anterior = b.dato("actualizaciones/anterior");
    fabricar(&anterior, "0.1.0", "bien");
    let ejecutable = anterior.join("Contents/MacOS/prueba");
    let orden = format!(
        r#"{{"carpeta":{:?},"anterior":{anterior:?},"ejecutable":{ejecutable:?},"app":{:?},"proceso":1,"version":"0.2.0","huella":"","via":"al-cerrar","reponer":true,"reabrir":"directo","paciencia":{{"secs":1,"nanos":0}}}}"#,
        b.dato("actualizaciones"),
        b.app(),
    );
    let mut hijo = Command::new(&ejecutable)
        .args(["--vigilar-arranque-1", &orden])
        .env("UNDALOAD_PRUEBA_DATOS", b.raiz.join("datos"))
        .stderr(Stdio::null())
        .spawn()
        .expect("la orden");
    b.acaba(&mut hijo);
    assert_eq!(b.version(), "0.2.0");
}

fn cerrojo_de_archivo(archivo: &Path, como: &str) {
    let hecho = Command::new("/usr/bin/chflags")
        .arg(como)
        .arg(archivo)
        .status();
    assert!(hecho.expect("chflags").success());
}

/// Hallazgo 5. La nueva va bien, pero a los ocho segundos no puede apuntarlo (el disco se ha llenado). No lo volvía a
/// intentar, y al cumplirse el plazo la de antes la mataba, ocupaba su sitio y pisaba los datos.
#[test]
fn a_la_que_va_bien_no_se_la_mata_por_no_poder_apuntarlo() {
    let b = Banco::nuevo("t379-sin-apuntar");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let mut nueva = b.abrir();
    b.espera("abre 0.2.0");
    let registro = b.dato("actualizaciones/arranque.json");
    // Ni un segundo sin poder escribir: solo cuando toca apuntar que va bien.
    std::thread::sleep(Duration::from_secs(4));
    cerrojo_de_archivo(&registro, "uchg");
    std::thread::sleep(Duration::from_secs(6));
    cerrojo_de_archivo(&registro, "nouchg");
    // Lo que hace la persona mientras tanto.
    fs::write(b.dato("undaload.db"), "lo que he hecho hoy").expect("base");
    std::thread::sleep(Duration::from_secs(6));
    let sigue = nueva.try_wait().expect("proceso").is_none();
    assert_eq!(
        (sigue, b.version().as_str(), b.base().as_str()),
        (true, "0.2.0", "lo que he hecho hoy"),
        "{}",
        b.diario()
    );
    b.cerrar();
}

/// Lo mismo, y la persona la cierra como siempre a los doce segundos: se tomaba por una caída y se abría sola la de antes.
#[test]
fn cerrarla_bien_no_es_una_caida_aunque_no_se_pudiera_apuntar() {
    let b = Banco::nuevo("t379-sin-apuntar-cierre");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let mut nueva = b.abrir();
    b.espera("abre 0.2.0");
    let registro = b.dato("actualizaciones/arranque.json");
    std::thread::sleep(Duration::from_secs(5));
    cerrojo_de_archivo(&registro, "uchg");
    std::thread::sleep(Duration::from_secs(4));
    cerrojo_de_archivo(&registro, "nouchg");
    b.pedir("cerrar");
    b.acaba(&mut nueva);
    std::thread::sleep(Duration::from_secs(4));
    let abiertas = b.diario().matches("abre 0.1.0 vuelta=0.2.0").count();
    assert_eq!(
        (b.version().as_str(), abiertas),
        ("0.2.0", 0),
        "{}",
        b.diario()
    );
}

/// Hallazgo 6. Con `versiones.json` estropeado no se volvía a mirar nunca, ni pidiéndolo.
#[test]
fn con_su_memoria_estropeada_se_sigue_poniendo_al_dia() {
    let b = Banco::nuevo("t379-memoria");
    fs::write(b.dato("actualizaciones/versiones.json"), "{a medias").expect("memoria");
    b.publicar("0.2.0", "bien");
    for _ in 0..2 {
        let mut app = b.abrir();
        b.esperar("mira", || {
            ["Lista(", "Fallo("].iter().any(|e| b.diario().contains(e))
        });
        b.pedir("buscar");
        std::thread::sleep(Duration::from_secs(2));
        b.pedir("cerrar");
        b.acaba(&mut app);
    }
    assert!(
        !b.pedidos(MANIFIESTO).is_empty(),
        "ni pregunta: {}",
        b.diario()
    );
}

/// Hallazgo 7. La misma versión publicada otra vez, con otro paquete, no entra: los guiones de publicar no dejan repetir
/// número. Lo que no puede pasar es que se diga que no la firma Undaload, que es falso.
#[test]
fn la_misma_version_con_otro_paquete_no_entra_y_se_dice_la_verdad() {
    let b = Banco::nuevo("t379-arreglada");
    b.publicar("0.2.0", "no-pasa-el-ensayo");
    let mut app = b.abrir();
    b.espera(r#"Descartada("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut app);
    b.publicar("0.2.0", "bien");
    let preguntas = b.pedidos(MANIFIESTO).len();
    let mut app = b.abrir();
    b.esperar("mira otra vez", || {
        b.pedidos(MANIFIESTO).len() > preguntas
            && b.diario().matches(r#"Descartada("0.2.0")"#).count() == 2
    });
    // La siguiente sí.
    b.publicar("0.2.1", "bien");
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.1")"#);
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert!(!b.diario().contains("NoEsDeFiar"), "{}", b.diario());
    b.esperar("el cambio", || b.version() == "0.2.1");
}

/// Hallazgo 8. Si macOS no deja cambiar la app (aquí, un permiso que se pone justo al cerrar), cada vez que se abría se bajaba
/// entera, se ensayaba, volvía a fallar y se avisaba a la persona. Ahora, a la segunda se deja para otro día y se dice.
#[test]
fn si_nunca_se_puede_cambiar_no_se_baja_cada_vez() {
    let b = Banco::nuevo("t379-siempre");
    let ruta = b.publicar("0.2.0", "bien");
    let permiso = |como: &[&str]| {
        let hecho = Command::new("/bin/chmod").args(como).arg(b.app()).status();
        assert!(hecho.expect("chmod").success());
    };
    for vez in 1..=5 {
        let mut app = b.abrir();
        b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == vez);
        let bajadas = b.pedidos(&ruta).len();
        // Si un día deja de insistir, aquí no llega a estar lista: vale igual.
        let limite = Instant::now() + Duration::from_secs(6);
        let listas = || b.diario().matches(r#"Lista("0.2.0")"#).count();
        let habia = listas();
        while listas() == habia && Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(50));
        }
        permiso(&["+a", "everyone deny delete"]);
        b.pedir("cerrar");
        b.acaba(&mut app);
        b.esperar("nadie la cambia", || b.quien_cambia().is_none());
        permiso(&["-N"]);
        assert_eq!(
            b.version(),
            "0.1.0",
            "sí se podía ({bajadas}): la prueba no vale"
        );
    }
    let bajadas = b.pedidos(&ruta).len();
    let avisos = b.diario().matches("vuelta=0.2.0").count();
    assert!(
        bajadas <= 3,
        "{bajadas} descargas y {avisos} avisos en 5 aperturas"
    );
    assert!(
        b.diario().contains(r#"NoSeDeja("0.2.0")"#),
        "{}",
        b.diario()
    );
    // Pedirlo a mano es otra oportunidad.
    let habia = b.diario().matches(r#"Lista("0.2.0")"#).count();
    let mut app = b.abrir();
    b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 6);
    b.pedir("buscar");
    b.esperar("otra vez lista", || {
        b.diario().matches(r#"Lista("0.2.0")"#).count() > habia
    });
    b.pedir("cerrar");
    b.acaba(&mut app);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

use std::io::{BufRead as _, BufReader, ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream, ToSocketAddrs as _, UdpSocket};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::*;

const DENTRO: &str = "UNDALOAD_ENCIERRO_DENTRO";
/// Si el encierro no funcionara, esto lo pararía macOS: con otro error, que se nota.
const CAJA: &str = r#"(version 1)
(allow default)
(deny network-outbound)
(allow network-outbound (remote ip "localhost:*"))
"#;

/// Lo hace el otro proceso de [`quien_lo_intenta_no_puede_y_se_sabe_quien_es`].
#[test]
fn uno_que_lo_intenta() {
    if std::env::var_os(DENTRO).is_none() {
        return;
    }
    // Con este Mac se habla como siempre.
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let mut yo = TcpStream::connect(("localhost", puerto)).expect("con este Mac, sí");
    let (mut otro, _) = escucha.accept().expect("llega");
    otro.write_all(b"hola").expect("envía");
    let mut dicho = [0; 4];
    yo.read_exact(&mut dicho).expect("recibe");

    // Desde el hilo de un hilo, como lo hace todo lo asíncrono.
    let lejos = || {
        TcpStream::connect("203.0.113.7:443")
            .expect_err("fuera, no")
            .kind()
    };
    let hilo = std::thread::spawn(move || std::thread::spawn(lejos).join());
    let fin = hilo.join().expect("hilo").expect("hilo");
    assert_eq!(fin, ErrorKind::NetworkUnreachable);
    assert!(TcpStream::connect("[2001:db8::7]:443").is_err());
    assert!("nombre.example:80".to_socket_addrs().is_err());
    let suelto = UdpSocket::bind("0.0.0.0:0").expect("udp");
    let fin = suelto
        .send_to(b"x", "203.0.113.8:9")
        .expect_err("ni un paquete");
    assert_eq!(fin.kind(), ErrorKind::NetworkUnreachable);
    // Con alguien de casa, ni conectar: aunque no salga nada, macOS preguntaría por la red local.
    assert!(suelto.connect("10.255.254.253:9").is_err());
}

/// Lo mismo, de los paquetes que ya saben adónde van. Conectar no manda nada; aquí no se llega a enviar.
#[test]
fn uno_ya_conectado() {
    if std::env::var_os(DENTRO).is_none() {
        return;
    }
    let suelto = UdpSocket::bind("0.0.0.0:0").expect("udp");
    suelto.connect("203.0.113.9:9").expect("no sale nada");
    assert!(!deja_enviar(suelto.as_raw_fd()));
    let con_este = UdpSocket::bind("127.0.0.1:0").expect("udp");
    con_este.connect("127.0.0.1:9").expect("este Mac");
    assert!(deja_enviar(con_este.as_raw_fd()));
}

#[test]
fn se_sabe_que_puertos_estan_abiertos() {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección");
    let (yo, otro) = (
        TcpStream::connect(puerto).expect("se conecta"),
        escucha.accept().expect("llega").0,
    );
    let suelto = UdpSocket::bind("127.0.0.1:0").expect("udp");
    let con_este = UdpSocket::bind("127.0.0.1:0").expect("udp");
    let de_todos = suelto.local_addr().expect("dirección");
    con_este.connect(de_todos).expect("conectado");
    // Las demás pruebas también abren los suyos.
    let abiertos = puertos::abiertos();
    assert!(abiertos.contains(&puerto) && abiertos.contains(&de_todos));
    let de_uno = con_este.local_addr().expect("dirección");
    assert!(!abiertos.contains(&de_uno), "solo oye a uno");
    drop((escucha, yo, otro, suelto));
}

/// Va en otro proceso: a las demás pruebas también se las llama.
#[test]
fn uno_al_que_no_se_puede_llamar() {
    if std::env::var_os(DENTRO).is_none() {
        return;
    }
    let (cerrado, abierto) = (
        TcpListener::bind("127.0.0.1:0").expect("puerto"),
        TcpListener::bind("127.0.0.1:0").expect("puerto"),
    );
    let donde = |de: &TcpListener| de.local_addr().expect("dirección");
    cerrar_entrada(donde(&abierto).port());
    cerrado.set_nonblocking(true).expect("sin esperar");
    let mut yo = TcpStream::connect(donde(&cerrado)).expect("macOS lo coge");
    let nadie = cerrado.accept().expect_err("no se entera");
    assert_eq!(nadie.kind(), ErrorKind::WouldBlock);
    assert_eq!(yo.read(&mut [0; 1]).expect("se le cuelga"), 0);
    let _yo = TcpStream::connect(donde(&abierto)).expect("se conecta");
    assert!(abierto.accept().is_ok(), "a este, sí");
}

#[test]
fn se_puede_cerrar_la_entrada() {
    let fin = Command::new(std::env::current_exe().expect("esta prueba"))
        .args(["--exact", "tests::uno_al_que_no_se_puede_llamar"])
        .env(DENTRO, "1")
        .output()
        .expect("se lanza");
    let dicho = String::from_utf8_lossy(&fin.stdout);
    assert!(
        fin.status.success() && dicho.contains("1 passed"),
        "{dicho}"
    );
}

/// Los que ha intentado una de las de arriba, en su propio proceso.
fn intentos(prueba: &str, programa: &mut Command) -> Vec<String> {
    let fin = programa
        .args(["--exact", prueba])
        .env(DENTRO, "1")
        .env_remove("UNDALOAD_SOLO_LOCAL")
        .output()
        .expect("se lanza");
    let (dicho, quejas) = (
        String::from_utf8_lossy(&fin.stdout),
        String::from_utf8_lossy(&fin.stderr),
    );
    assert!(dicho.contains("1 passed"), "{dicho}\n{quejas}");
    assert_eq!(fin.status.code(), Some(101), "aunque pase, acaba en error");
    let (_, lista) = quejas
        .split_once("HAN INTENTADO SALIR")
        .expect("la lista del final");
    let suyos: Vec<String> = lista
        .lines()
        .filter_map(|l| l.strip_prefix("  - "))
        .map(str::to_owned)
        .collect();
    let de = format!("la prueba «{prueba}» intenta hablar con ");
    suyos
        .into_iter()
        .map(|i| {
            i.strip_prefix(&de)
                .unwrap_or_else(|| panic!("de quién es: {i}"))
                .to_owned()
        })
        .collect()
}

#[test]
fn quien_lo_intenta_no_puede_y_se_sabe_quien_es() {
    let yo = std::env::current_exe().expect("esta prueba");
    let mut en_su_caja = Command::new("/usr/bin/sandbox-exec");
    en_su_caja.args(["-p", CAJA]).arg(&yo);
    let mut hallados = intentos("tests::uno_que_lo_intenta", &mut en_su_caja);
    hallados.sort();
    assert_eq!(
        hallados,
        [
            "10.255.254.253:9",
            "203.0.113.7:443",
            "203.0.113.8:9",
            "[2001:db8::7]:443",
            "quien lleva los nombres, para preguntar por «nombre.example»",
        ]
    );
    let hallados = intentos("tests::uno_ya_conectado", &mut Command::new(&yo));
    assert_eq!(hallados, ["203.0.113.9:9"]);
}

/// Lo hace el otro proceso de [`nadie_escribe_en_las_aplicaciones_de_verdad`].
#[test]
fn uno_que_escribe_en_aplicaciones() {
    if std::env::var_os(DENTRO).is_none() {
        return;
    }
    let nueva = Path::new("/Applications/.undaload-esto-no-existe");
    let casa = std::env::temp_dir().join("Applications");
    std::fs::create_dir(&casa).expect("una de mentira, sí");
    let dentro = casa.join("Prueba.app");
    std::fs::create_dir(&dentro).expect("y dentro de ella");
    for fin in [
        std::fs::create_dir(nueva),
        std::fs::create_dir_all(nueva.join("Contents")),
        std::fs::rename(&dentro, nueva),
        std::os::unix::fs::symlink(&dentro, nueva),
    ] {
        assert_eq!(
            fin.expect_err("no se deja").kind(),
            ErrorKind::PermissionDenied
        );
    }
    assert!(dentro.exists() && nueva.symlink_metadata().is_err());
}

/// Una de muestra dejaba carpetas vacías en `/Applications` en cada pasada. Por si esto fallara, va además en una caja en la
/// que macOS no deja tocarla.
#[test]
fn nadie_escribe_en_las_aplicaciones_de_verdad() {
    let caja = r#"(version 1)(allow default)(deny file-write* (subpath "/Applications"))"#;
    let fin = Command::new("/usr/bin/sandbox-exec")
        .args(["-p", caja])
        .arg(std::env::current_exe().expect("esta prueba"))
        .args(["--exact", "tests::uno_que_escribe_en_aplicaciones"])
        .env(DENTRO, "1")
        .output()
        .expect("se lanza");
    let (dicho, quejas) = (
        String::from_utf8_lossy(&fin.stdout),
        String::from_utf8_lossy(&fin.stderr),
    );
    assert!(dicho.contains("1 passed"), "{dicho}\n{quejas}");
    assert_eq!(fin.status.code(), Some(101), "aunque pase, acaba en error");
    let (_, lista) = quejas
        .split_once("HAN INTENTADO ESCRIBIR EN APLICACIONES")
        .expect("la lista del final");
    let de = "la prueba «tests::uno_que_escribe_en_aplicaciones» intenta poner /Applications/.undaload-esto-no-existe";
    assert_eq!(lista.matches(de).count(), 4, "{lista}");
}

/// Se lanzan con `--include-ignored`, que es como se piden las que salen, y con eso el encierro no los paraba.
#[test]
fn un_recorrido_no_sale_se_pida_como_se_pida() {
    let mut suyo = Command::new(std::env::current_exe().expect("esta prueba"));
    suyo.arg("--include-ignored").env(RECORRIDO, "/x");
    let hallados = intentos("tests::uno_ya_conectado", &mut suyo);
    assert_eq!(hallados, ["203.0.113.9:9"]);
}

#[test]
fn solo_salen_las_que_lo_dicen_en_su_nombre_o_se_piden_aparte() {
    let con = |todo: &'static str| todo.split(' ').map(str::to_owned);
    for (de, argumentos, sale) in [
        (None, "/x/deps/undaload_ui-1a2b", false),
        (
            Some("webs::en_vivo_se_busca"),
            "/x/deps/undaload_ui-1a2b",
            true,
        ),
        (
            Some("webs::se_busca"),
            "/x/deps/undaload_ui-1a2b webs --nocapture",
            false,
        ),
        (
            Some("webs::se_busca"),
            "/x/deps/undaload_ui-1a2b webs --ignored",
            true,
        ),
        (None, "/x/deps/en_vivo_teles-1a2b", true),
        (None, "/x/deps/fichas_en_vivo-1a2b", true),
        // Una carpeta que se llame así no abre nada.
        (None, "/x/en_vivo/deps/cierre-1a2b", false),
    ] {
        assert_eq!(es_en_vivo(de, con(argumentos)), sale, "{de:?} {argumentos}");
    }
}

#[test]
fn una_direccion_en_cifras_no_se_pregunta_a_nadie() {
    for suyo in [
        "127.0.0.1",
        "::1",
        "fe80::1%lo0",
        "2130706433",
        "localhost",
        "a.localhost.",
        "",
    ] {
        assert!(se_sabe_aqui(suyo), "{suyo}");
    }
    for ajeno in [
        "example.org",
        "nas.local",
        "nas",
        "localhost.example",
        "1.example",
    ] {
        assert!(!se_sabe_aqui(ajeno), "{ajeno}");
    }
}

const RESTOS: &str = "UNDALOAD_ENCIERRO_RESTOS";

/// Lo hace el otro proceso de [`lo_que_deja_una_prueba_se_recoge_acabe_como_acabe`]: deja de todo en su temporal.
#[test]
fn una_que_lo_deja_todo_tirado() {
    let Some(como) = std::env::var_os(RESTOS) else {
        return;
    };
    let suya = std::env::temp_dir();
    let cerrada = suya.join("con llave");
    std::fs::create_dir(&cerrada).expect("carpeta");
    std::fs::write(cerrada.join("a"), "a").expect("archivo");
    std::fs::write(carpeta_corta().join("b"), "b").expect("archivo");
    let sin_nada = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(&cerrada, sin_nada).expect("cerrarla");
    if como == "con un disco" {
        let imagen = suya.join("disco.dmg");
        for orden in [
            &[
                "create",
                "-quiet",
                "-size",
                "2m",
                "-fs",
                "HFS+",
                "-volname",
                "Undaload de paso",
            ][..],
            &["attach", "-quiet", "-nobrowse"],
        ] {
            let hecho = Command::new("/usr/bin/hdiutil")
                .args(orden)
                .arg(&imagen)
                .status();
            assert!(hecho.expect("hdiutil").success(), "{orden:?}");
        }
        // Como cuando la prueba quita su carpeta y se olvida del disco.
        std::fs::remove_file(&imagen).expect("quitar la imagen");
    }
    println!("\nESTÁ EN {}", suya.display());
    match como.to_str() {
        Some("falla") => panic!("a propósito"),
        Some("se cae") => std::process::abort(),
        Some("bien") => {}
        _ => std::thread::sleep(Duration::from_secs(120)),
    }
}

/// Un número de proceso que ya no tiene nadie.
fn de_uno_muerto() -> u32 {
    let mut acabado = Command::new("/usr/bin/true").spawn().expect("true");
    acabado.wait().expect("acaba");
    acabado.id()
}

/// Que falle, se caiga o la maten no puede dejar nada: así se juntaron 9.042 carpetas y 18 discos.
#[test]
fn lo_que_deja_una_prueba_se_recoge_acabe_como_acabe() {
    // Con la temporal de otra se quedaría con ella: la recogería esta prueba, y no la suya.
    let en = std::env::temp_dir().join("otra temporal");
    let huerfana = en.join(format!("undaload-p{}-0123456789abcdef", de_uno_muerto()));
    std::fs::create_dir_all(huerfana.join("vieja")).expect("carpeta");
    // De hace más de una hora: las de ahora las recoge el suyo.
    let puesta = Command::new("/usr/bin/touch")
        .args(["-t", "202601010000"])
        .arg(&huerfana)
        .status();
    assert!(puesta.expect("touch").success());
    let mut dejadas = vec![huerfana];
    for como in ["bien", "falla", "se cae", "la matan", "con un disco"] {
        let mut otra = Command::new(std::env::current_exe().expect("esta prueba"))
            .args([
                "--exact",
                "tests::una_que_lo_deja_todo_tirado",
                "--nocapture",
            ])
            .env(RESTOS, como)
            .env("TMPDIR", &en)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("se lanza");
        let dicho = BufReader::new(otra.stdout.take().expect("salida")).lines();
        let suya = dicho
            .map_while(Result::ok)
            .find_map(|l| l.strip_prefix("ESTÁ EN ").map(PathBuf::from))
            .expect("dice dónde");
        let nombre = suya
            .file_name()
            .expect("nombre")
            .to_string_lossy()
            .into_owned();
        assert!(
            nombre.starts_with(&format!("undaload-p{}-", otra.id())),
            "{nombre}"
        );
        if ["la matan", "con un disco"].contains(&como) {
            otra.kill().expect("matarla");
        }
        otra.wait().expect("acaba");
        dejadas.extend([Path::new("/private/tmp").join(nombre), suya]);
    }
    let limite = Instant::now() + Duration::from_secs(60);
    let queda = |r: &PathBuf| r.symlink_metadata().is_ok();
    while dejadas.iter().any(queda) {
        let quedan: Vec<_> = dejadas.iter().filter(|r| queda(r)).collect();
        assert!(Instant::now() < limite, "sigue ahí: {quedan:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // La carpeta se borra antes de que macOS acabe de soltar la imagen: con el Mac cargado, tarda.
    let limite = Instant::now() + Duration::from_secs(60);
    loop {
        let info = Command::new("/usr/bin/hdiutil").arg("info").output();
        let info = info.expect("hdiutil");
        let dicho = String::from_utf8_lossy(&info.stdout);
        let montada = |r: &&PathBuf| {
            let nombre = r.file_name().expect("nombre").to_string_lossy();
            dicho.contains(&format!("/{nombre}/"))
        };
        let montadas: Vec<_> = dejadas.iter().filter(montada).collect();
        if info.status.success() && montadas.is_empty() {
            break;
        }
        assert!(
            Instant::now() < limite,
            "montado, con hdiutil {}: {montadas:?}",
            info.status
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Si no se puede avisar a quien recoge, no puede quedar una carpeta que nadie recogerá.
#[test]
fn sin_descriptores_no_se_deja_la_carpeta() {
    let en = std::env::temp_dir().join("sin descriptores");
    std::fs::create_dir_all(&en).expect("carpeta");
    let quedan = |limite: &str| {
        // La entrada, la salida y los errores son tres; para el aviso hacen falta dos más.
        let hecho = Command::new("/bin/sh")
            .args([
                "-c",
                &format!("{limite} exec \"$0\" --exact tests::no_hay_ninguna_que_se_llame_asi"),
            ])
            .arg(std::env::current_exe().expect("esta prueba"))
            .env("TMPDIR", &en)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        hecho.expect("se lanza");
        std::fs::read_dir(&en).expect("carpeta").count()
    };
    assert_eq!(quedan("ulimit -n 4;"), 0);
}

/// Un barrido de mil capturas dejó el Mac sin procesos: cada una recogía las de todas, y con un programa por carpeta. Las de
/// hace poco no se miran, y las de otros cuestan lo mismo sean cinco o cien.
#[test]
fn recoger_no_cuesta_mas_por_haber_muchas_de_otros() {
    let base = std::env::temp_dir()
        .canonicalize()
        .expect("temporal")
        .join("muchas");
    let muerto = de_uno_muerto();
    let (vieja, reciente) = (
        base.join(format!("undaload-p{muerto}-0123456789abcdef")),
        base.join(format!("undaload-p{muerto}-fedcba9876543210")),
    );
    for c in [&vieja, &reciente] {
        std::fs::create_dir_all(c.join("dentro")).expect("carpeta");
    }
    for i in 0..100 {
        std::fs::create_dir(base.join(format!("undaload-p{muerto}-{i:016x}"))).expect("carpeta");
    }
    let hecho = Command::new("/usr/bin/touch")
        .args(["-t", "202601010000"])
        .arg(&vieja)
        .status();
    assert!(hecho.expect("touch").success());
    let fin = Command::new("/bin/sh")
        .args(["-x", "-c", recoger::RECOGE])
        .env("EN", &base)
        .env("SUYA", format!("undaload-p{muerto}-00000000deadbeef"))
        .env("CUAL", "")
        .stdin(Stdio::null())
        .output()
        .expect("sh");
    assert!(!vieja.exists(), "la que dejaron a medias se recoge");
    assert!(reciente.is_dir(), "la de hace poco la recoge el suyo");
    let pasos = String::from_utf8_lossy(&fin.stderr);
    let programas = pasos.lines().filter(|l| l.contains(" /usr/bin/find "));
    let cuantos = programas.count();
    assert!(cuantos < 20, "{cuantos} búsquedas");
}

/// Pase lo que pase con la carpeta, con su nombre o con la temporal, de fuera no se toca nada.
#[test]
fn quien_recoge_no_toca_nada_de_fuera() {
    let base = std::env::temp_dir()
        .canonicalize()
        .expect("temporal")
        .join("trampas");
    let (en, fuera) = (base.join("en"), base.join("fuera"));
    std::fs::create_dir_all(&en).expect("carpeta");
    std::fs::create_dir_all(fuera.join("dentro")).expect("carpeta");
    let mio = fuera.join("mio");
    std::fs::write(&mio, "mio").expect("archivo");
    std::fs::write(fuera.join("dentro/otro"), "otro").expect("archivo");
    std::fs::set_permissions(&mio, std::fs::Permissions::from_mode(0o444)).expect("permiso");
    let numero = |r: &Path| {
        let m = r.symlink_metadata().expect("está");
        format!("{}:{}", m.dev(), m.ino())
    };
    let recoge = |en: &Path, suya: &str, cual: &str| {
        let fin = Command::new("/bin/sh")
            .args(["-c", recoger::RECOGE])
            .env("EN", en)
            .env("SUYA", suya)
            .env("CUAL", cual)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        fin.expect("sh");
        assert_eq!(std::fs::read(&mio).expect("sigue"), b"mio", "{suya}");
        let permiso = mio.metadata().expect("sigue").permissions().mode();
        assert_eq!(permiso & 0o777, 0o444, "{suya}");
        assert!(fuera.join("dentro/otro").is_file(), "{suya}");
    };
    let suya = format!("undaload-p{}-0123456789abcdef", de_uno_muerto());
    let aqui = en.join(&suya);

    // Con enlaces hacia fuera, y con el mismo archivo por otro nombre, se borra ella y nada más.
    std::fs::create_dir_all(aqui.join("cerrada")).expect("carpeta");
    symlink(&fuera, aqui.join("cerrada/enlace")).expect("enlace");
    symlink("/", aqui.join("raíz")).expect("enlace");
    std::fs::hard_link(&mio, aqui.join("cerrada/el mismo")).expect("enlace");
    let nadie = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(aqui.join("cerrada"), nadie).expect("cerrarla");
    recoge(&en, &suya, &numero(&aqui));
    assert!(!aqui.exists(), "la suya, sí");

    // Cambiada por un enlace, o por otra que se llama igual.
    symlink(&fuera, &aqui).expect("enlace");
    recoge(&en, &suya, "");
    assert!(aqui.is_symlink(), "un enlace no es ella");
    std::fs::remove_file(&aqui).expect("quitar");
    let viva = format!("undaload-p{}-0123456789abcdef", std::process::id());
    std::fs::create_dir(en.join(&viva)).expect("carpeta");
    std::fs::write(en.join(&viva).join("ajeno"), "a").expect("archivo");
    recoge(&en, &viva, &numero(&fuera));
    // Ni al barrer, si ese número de proceso lo tiene alguien.
    recoge(&en, &suya, "");
    assert!(en.join(&viva).join("ajeno").is_file());

    // La temporal, por un enlace, a medias o sin decir.
    std::fs::create_dir(fuera.join(&suya)).expect("carpeta");
    let lado = base.join("lado");
    symlink(&fuera, &lado).expect("enlace");
    for otra in [&*lado, Path::new(""), Path::new("."), Path::new("fuera")] {
        recoge(otra, &suya, "");
        assert!(fuera.join(&suya).is_dir(), "{otra:?}");
    }
    std::fs::remove_dir(fuera.join(&suya)).expect("quitar");
    for nombre in [
        "",
        ".",
        "..",
        "/",
        "*",
        "dentro",
        "../fuera",
        "undaload-p1",
        "undaload-p1-0123456789abcdef/../../fuera",
        "undaload-p1-0123456789abcdef0",
        "undaload-p1-0123456789abcdef\nx",
    ] {
        recoge(&fuera, nombre, "");
        recoge(&en, nombre, "");
    }
}

/// Lo que se instala no lo lleva: fuera de las pruebas solo lo nombra el visor sin ventana.
#[test]
fn fuera_de_las_pruebas_solo_lo_lleva_el_visor() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let lee = |r: &Path| std::fs::read_to_string(r).expect("se lee");
    let mut vistos = 0;
    for suyo in std::fs::read_dir(crates).expect("crates").flatten() {
        let (nombre, suyo) = (suyo.file_name(), suyo.path());
        let nombre = nombre.to_string_lossy();
        if !suyo.join("Cargo.toml").is_file() || nombre == env!("CARGO_PKG_NAME") {
            continue;
        }
        let manifiesto = lee(&suyo.join("Cargo.toml"));
        let de_quien = manifiesto
            .split("\n[")
            .filter(|parte| parte.lines().any(|l| l.starts_with(env!("CARGO_PKG_NAME"))))
            .map(|parte| {
                parte
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim_matches(['[', ']'])
            });
        for parte in de_quien {
            let visor = nombre == "undaload" && parte == "dependencies";
            assert!(visor || parte == "dev-dependencies", "{nombre}: [{parte}]");
            vistos += 1;
        }
        for r in archivos(&suyo.join("src")) {
            let texto = lee(&r);
            let lineas: Vec<&str> = texto.lines().collect();
            for (i, _) in lineas
                .iter()
                .enumerate()
                .filter(|(_, l)| **l == "use undaload_encierro as _;")
            {
                let en_pruebas = i > 0 && lineas[i - 1] == "#[cfg(test)]";
                let visor = r.ends_with("undaload/src/bin/undaload-headless.rs");
                assert!(en_pruebas || visor, "{}: {}", r.display(), i + 1);
            }
        }
    }
    assert!(vistos > 20, "se recorren: {vistos}");
}

fn archivos(carpeta: &Path) -> Vec<PathBuf> {
    let dentro = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    dentro
        .map(|e| e.path())
        .flat_map(|r| if r.is_dir() { archivos(&r) } else { vec![r] })
        .filter(|r| r.extension().is_some_and(|e| e == "rs"))
        .collect()
}

/// Qué es una app lo dice `undaload_sistema::es_app`. Comparado a mano, seis sitios se dejaron «Faro.APP».
#[test]
fn si_algo_es_una_app_se_pregunta_en_un_solo_sitio() {
    /// La función, y el programa que no puede llevarla.
    const LA_DICEN: [&str; 2] = [
        "undaload-sistema/src/lib.rs",
        "undaload-navegador/src/main.rs",
    ];
    let a_mano = [
        "== \"app\"",
        "!= \"app\"",
        "== Some(\"app\")",
        "!= Some(\"app\")",
        "eq_ignore_ascii_case(\"app\")",
        "extension_es(ruta, \"app\")",
        "ends_with(\".app\")",
        "strip_suffix(\".app\")",
        "trim_end_matches(\".app\")",
    ];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let (mut mal, mut vistos) = (Vec::new(), 0);
    for r in archivos(crates) {
        if LA_DICEN.iter().any(|d| r.ends_with(d)) || r.ends_with(file!()) {
            continue;
        }
        vistos += 1;
        let texto = std::fs::read_to_string(&r).expect("se lee");
        for (i, l) in texto.lines().enumerate() {
            // `que` es lo que busca quien llama: «app», «dmg» o «pkg». Y `cual`, de quién es la clave: de la app o de las piezas.
            let otra_cosa = ["que == \"app\"", "*cual == \"app\""];
            if a_mano.iter().any(|m| l.contains(m)) && !otra_cosa.iter().any(|o| l.contains(o)) {
                mal.push(format!("{}:{}: {}", r.display(), i + 1, l.trim()));
            }
        }
    }
    assert!(vistos > 500, "se recorren: {vistos}");
    assert!(mal.is_empty(), "usa `undaload_sistema::es_app`: {mal:#?}");
}

/// Un ejecutable de pruebas nuevo que se lo deje saldría como si nada.
#[test]
fn todos_los_ejecutables_de_pruebas_lo_llevan() {
    /// Solo reescribe el código que se compila.
    const SIN_RED: [&str; 1] = ["undaload-idioma-macros"];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let lee = |r: &Path| std::fs::read_to_string(r).expect("se lee");
    let lo_nombra = |r: &Path| lee(r).lines().any(|l| l == "use undaload_encierro as _;");
    let (mut faltan, mut vistos) = (Vec::new(), 0);
    for suyo in std::fs::read_dir(crates).expect("crates").flatten() {
        let (nombre, suyo) = (suyo.file_name(), suyo.path());
        let nombre = nombre.to_string_lossy();
        if nombre == env!("CARGO_PKG_NAME") || SIN_RED.contains(&&*nombre) {
            continue;
        }
        let sueltas = std::fs::read_dir(suyo.join("tests"))
            .into_iter()
            .flatten()
            .flatten();
        let mut raices: Vec<PathBuf> = sueltas
            .map(|e| e.path())
            .filter(|r| r.extension().is_some_and(|e| e == "rs"))
            .collect();
        // Cada programa de `src/bin` se prueba con su propio ejecutable: lo lleva él, no `main.rs`.
        let programas = suyo.join("src/bin");
        let con_pruebas = |r: &PathBuf| lee(r).contains("#[cfg(test)]");
        let (de_programas, del_crate): (Vec<_>, Vec<_>) = archivos(&suyo.join("src"))
            .into_iter()
            .filter(con_pruebas)
            .partition(|r| r.starts_with(&programas));
        if !del_crate.is_empty() {
            let raiz = ["src/lib.rs", "src/main.rs"].map(|r| suyo.join(r));
            raices.extend(raiz.into_iter().find(|r| r.exists()));
        }
        raices.extend(de_programas);
        vistos += raices.len();
        faltan.extend(raices.into_iter().filter(|r| !lo_nombra(r)));
    }
    assert!(vistos > 50, "se recorren: {vistos}");
    assert!(
        faltan.is_empty(),
        "les falta `use undaload_encierro as _;`: {faltan:#?}"
    );
}

/// En su propio proceso: mientras dura, ninguna otra prueba podría hablar con nadie.
#[test]
fn se_puede_cortar_la_red_solo_a_este_proceso() {
    const DENTRO: &str = "UNDALOAD_PRUEBA_DE_CORTE";
    if std::env::var_os(DENTRO).is_none() {
        let yo = std::env::current_exe().expect("yo");
        let fin = std::process::Command::new(yo)
            .args([
                "--exact",
                "tests::se_puede_cortar_la_red_solo_a_este_proceso",
            ])
            .env(DENTRO, "1")
            .output()
            .expect("lanzar");
        assert!(
            fin.status.success(),
            "{}",
            String::from_utf8_lossy(&fin.stderr)
        );
        return;
    }
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let quien = escucha.local_addr().expect("dirección");
    let llega = || std::net::TcpStream::connect(quien).is_ok();
    assert!(llega());
    crate::cortar(true);
    assert!(!llega());
    let paquete = std::net::UdpSocket::bind("127.0.0.1:0").expect("puerto");
    assert!(paquete.send_to(b"x", quien).is_err());
    crate::cortar(false);
    assert!(llega() && paquete.send_to(b"x", quien).is_ok());
}

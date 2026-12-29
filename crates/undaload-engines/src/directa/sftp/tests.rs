use super::*;
use crate::directa::pruebas::dir_temporal;

/// El servidor de SFTP que trae macOS, sin `ssh` delante: habla por la entrada y la salida.
async fn de_este_mac() -> (Sftp, Child) {
    let mut suyo = Command::new("/usr/libexec/sftp-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("sftp-server");
    let (entra, sale) = (suyo.stdin.take(), suyo.stdout.take());
    let mut s = Sftp::sobre(entra.expect("entra"), sale.expect("sale"));
    s.saludar().await.expect("habla SFTP");
    (s, suyo)
}

fn datos(largo: usize) -> Vec<u8> {
    (0..largo).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn ensena_archivos_y_carpetas_y_no_sigue_enlaces() {
    let carpeta = dir_temporal("sftp-lista");
    std::fs::create_dir_all(carpeta.join("Música")).expect("carpeta");
    std::fs::write(carpeta.join("un archivo.bin"), datos(12)).expect("archivo");
    std::os::unix::fs::symlink("/etc", carpeta.join("lejos")).expect("enlace");
    let (mut s, _suyo) = de_este_mac().await;
    let mut hay = s
        .listar(&carpeta.to_string_lossy())
        .await
        .expect("la enseña");
    hay.sort_by_key(|e| !e.carpeta);
    let nombres: Vec<(&str, bool, Option<u64>)> = hay
        .iter()
        .map(|e| (e.nombre.as_str(), e.carpeta, e.tamano))
        .collect();
    assert_eq!(nombres[1], ("un archivo.bin", false, Some(12)));
    assert!(nombres[0].1 && nombres.len() == 2, "{nombres:?}");
    let falta = carpeta.join("no-esta");
    let no = s
        .listar(&falta.to_string_lossy())
        .await
        .expect_err("no está");
    assert!(matches!(no, ErrorIntento::Perdido(_)), "{no:?}");
    let _ = std::fs::remove_dir_all(carpeta);
}

/// Entero, desde la mitad, vacío, y sin saber lo que mide.
#[tokio::test]
async fn trae_un_archivo_por_orden_y_desde_donde_se_diga() {
    let carpeta = dir_temporal("sftp-trae");
    for (mide, desde, dice) in [
        (3_000_001, 0, true),
        (3_000_001, 1_234_567, true),
        (0, 0, true),
        (100_000, 0, false),
    ] {
        let (archivo, cuerpo) = (carpeta.join("uno.bin"), datos(mide));
        std::fs::write(&archivo, &cuerpo).expect("archivo");
        let ruta = archivo.to_string_lossy().into_owned();
        let (mut s, _suyo) = de_este_mac().await;
        let a = s.como_es(&ruta).await.expect("está");
        assert_eq!((a.tamano, a.es_carpeta()), (Some(mide as u64), Some(false)));
        let mut pide = con_cadena(ruta.as_bytes());
        pide.extend(1_u32.to_be_bytes());
        pide.extend(0_u32.to_be_bytes());
        let asa = con_cadena(&s.asa(ABRIR, &pide, "").await.expect("se abre"));
        let (mut llega, sale) = tokio::io::duplex(64 * 1024);
        let trae = tokio::spawn(s.volcar(asa, desde, a.tamano.filter(|_| dice), sale));
        let mut todo = Vec::new();
        llega.read_to_end(&mut todo).await.expect("llega");
        assert!(todo == cuerpo[desde as usize..], "{mide} desde {desde}");
        trae.await.expect("acaba").expect("sin cortes");
    }
    let _ = std::fs::remove_dir_all(carpeta);
}

#[test]
fn lo_que_dice_ssh_se_cuenta_para_la_persona() {
    let motivo = |d: &str| que_ha_dicho(d).map(ErrorIntento::into_motivo);
    assert_eq!(
        motivo("ana@servidor: Permission denied (publickey,password).").as_deref(),
        Some(PIDE_USUARIO)
    );
    assert_eq!(
        motivo("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @").as_deref(),
        Some(conocidos::HA_CAMBIADO)
    );
    assert_eq!(motivo("Connection reset by peer"), None);
}

/// Ni la configuración, ni las claves, ni los equipos conocidos de la persona. Lo dice el mismo `ssh`, al que con `-G` solo se le
/// pregunta cómo quedaría: no conecta, y una opción nueva suya que mirase ahí también saldría.
#[test]
fn ssh_no_mira_lo_que_tiene_la_persona() {
    let queda = |palabras: Vec<String>| {
        let mut ssh = std::process::Command::new("/usr/bin/ssh");
        let dice = ssh.arg("-G").args(palabras).env_clear().output();
        let dice = dice.expect("ssh");
        assert!(dice.status.success(), "{dice:?}");
        String::from_utf8(dice.stdout).expect("texto")
    };
    let d = Destino::de("sftp://ana:secreta@nas.local/a/").expect("vale");
    let suyas = palabras(&d, Path::new("/datos de la app/lista"), Path::new("/x/r"));
    assert!(!suyas.iter().any(|p| p.contains("secreta")), "{suyas:?}");
    let suyo = queda(suyas);
    assert!(!suyo.contains("/.ssh/"), "{suyo}");
    for como in [
        "identityfile none",
        "certificatefile none",
        "identityagent none",
        "pubkeyauthentication false",
        "globalknownhostsfile /dev/null",
        "hostkeyalias nas.local:22",
    ] {
        assert!(suyo.lines().any(|l| l == como), "falta «{como}»: {suyo}");
    }
    // Sin decírselo sí miraría: si un día deja de contarlo así, esta prueba ya no sirve.
    let sin = ["-F", "/dev/null", "servidor"].map(str::to_owned);
    assert!(queda(sin.into()).contains("/.ssh/"));
}

/// Por mucho que se le pida: a un servidor no llega, y por el enchufe de su carpeta sí habla.
#[tokio::test]
async fn ssh_no_puede_salir_a_la_red_por_su_cuenta() {
    const RATO: Duration = Duration::from_secs(20);
    // Corta: la ruta de un enchufe no pasa de 103 letras.
    let sitio = undaload_encierro::carpeta_corta().join("ssh");
    std::fs::create_dir(&sitio).expect("sitio");
    let (red, lista) = (sitio.join("r"), sitio.join("lista"));
    let suyo = UnixListener::bind(&red).expect("enchufe");
    let pide = sitio.join("p");
    std::fs::write(&pide, "").expect("pide");
    std::fs::write(&lista, "").expect("lista");
    let fuera = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let puerto = fuera.local_addr().expect("puerto").port().to_string();
    let d = Destino::de("sftp://ana:secreta@nas.local/a/").expect("vale");

    // La misma orden, dicha para que conecte ella.
    let mut sola = vec!["-p".to_owned(), puerto];
    sola.extend(palabras(&d, &lista, &red).into_iter().map(|p| {
        if p == "servidor" {
            "127.0.0.1".to_owned()
        } else if p.starts_with("ProxyCommand=") {
            "ProxyCommand=none".to_owned()
        } else {
            p
        }
    }));
    let mut orden = en_su_caja(&sitio, &lista, &pide).expect("caja");
    let fin = orden.args(sola).stdin(Stdio::null()).output();
    let fin = tokio::time::timeout(RATO, fin).await.expect("acaba");
    let dice = String::from_utf8_lossy(&fin.expect("ssh").stderr).into_owned();
    assert!(dice.contains("Operation not permitted"), "{dice}");
    let llega = tokio::time::timeout(Duration::from_millis(200), fuera.accept()).await;
    assert!(llega.is_err(), "ha llegado al servidor");

    let mut orden = en_su_caja(&sitio, &lista, &pide).expect("caja");
    let _ssh = orden
        .args(palabras(&d, &lista, &red))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("ssh");
    let (mut llega, _) = tokio::time::timeout(RATO, suyo.accept())
        .await
        .expect("a tiempo")
        .expect("por su enchufe");
    llega
        .write_all(b"SSH-2.0-prueba\r\n")
        .await
        .expect("saludo");
    let mut dice = [0_u8; 8];
    let lee = tokio::time::timeout(RATO, llega.read_exact(&mut dice)).await;
    lee.expect("a tiempo").expect("contesta");
    assert_eq!(&dice, b"SSH-2.0-");
}

/// Un servidor que lo rompiera no se lleva nada: ni lo de la persona, ni escribir, ni lanzar otra cosa.
#[tokio::test]
async fn ssh_no_ve_lo_de_la_persona_ni_lanza_nada() {
    let sitio = CarpetaTemporal::crear(TEMPORAL_DE_RATO).expect("sitio");
    let fuera = dir_temporal("sftp-caja");
    let (lista, pide) = (fuera.join("lista"), sitio.ruta().join("p"));
    std::fs::write(&pide, "a\n").expect("pide");
    std::fs::write(fuera.join("personal"), "secreto\n").expect("personal");
    std::fs::write(&lista, "").expect("lista");
    // `ssh` lanza lo que se le diga con `sh`: lo que puede él lo puede el guion, y se ve en lo que sale.
    let prueba = async |que: String| {
        let mut orden = en_su_caja(sitio.ruta(), &lista, &pide).expect("caja");
        let guion = format!("ProxyCommand=/bin/sh -c \"{que} && echo SI >&2\"");
        let fin = orden
            .args(["-F", "/dev/null", "-o", &guion, "servidor"])
            .stdin(Stdio::null())
            .output();
        let fin = tokio::time::timeout(Duration::from_secs(20), fin).await;
        let dice = fin.expect("acaba").expect("ssh").stderr;
        String::from_utf8_lossy(&dice).lines().any(|l| l == "SI")
    };
    let en = |que: &Path| format!("'{}'", que.display());
    assert!(prueba(format!("read x < {}", en(&pide))).await);
    assert!(prueba(format!("echo x >> {}", en(&lista))).await);
    assert!(!prueba(format!("read x < {}", en(&fuera.join("personal")))).await);
    assert!(!prueba(format!("echo x > {}", en(&fuera.join("otro")))).await);
    assert!(!prueba("/usr/bin/true".to_owned()).await);
    let _ = std::fs::remove_dir_all(fuera);
}

/// De lo que escriba `ssh` solo se recuerda el servidor con el que se habla, y la primera vez.
#[test]
fn un_servidor_no_cambia_lo_que_se_sabe_de_los_demas() {
    let carpeta = dir_temporal("sftp-recordar");
    let (escrita, lista) = (carpeta.join("suya"), carpeta.join("app"));
    std::fs::write(&lista, "banco:22 ssh-ed25519 AAbueno\n").expect("lista");
    std::fs::write(
        &escrita,
        "banco:22 ssh-ed25519 AAmalo\nmalo:22 ssh-ed25519 AAsuya\n",
    )
    .expect("escrita");
    recordar(&escrita, &lista, "malo:22").expect("se apunta");
    recordar(&escrita, &lista, "banco:22").expect("ya se sabía");
    let sabe = |cual: &str| conocidos::huella(&lista, cual);
    assert_eq!(sabe("banco:22").as_deref(), Some("ssh-ed25519 AAbueno"));
    assert_eq!(sabe("malo:22").as_deref(), Some("ssh-ed25519 AAsuya"));
    // Sin saber con quién se habla no se sigue: no se notaría si un día es otro.
    assert!(recordar(&escrita, &lista, "otro:22").is_err());
    let _ = std::fs::remove_dir_all(carpeta);
}

/// Con una VPN elegida que no está, o con la búsqueda privada, ni se llama al servidor.
#[tokio::test]
async fn sin_la_red_elegida_o_en_privado_no_se_conecta() {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let puerto = escucha.local_addr().expect("puerto").port();
    let estado = dir_temporal("sftp-red");
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    d.accesos()
        .poner_servidor(&format!("sftp://127.0.0.1:{puerto}"), false);
    let url = format!("sftp://ana:secreta@127.0.0.1:{puerto}/");
    let en_privado = d.por_tor(true).listar_sftp(&url).await;
    let Err(SinLista::Otro(dice)) = en_privado else {
        panic!("{en_privado:?}");
    };
    assert!(dice.contains("no se entra por Tor"), "{dice}");
    d.con_interfaz(Some("undaload_noexiste_99".to_owned()));
    let sin_vpn = d.listar_sftp(&url).await;
    let Err(SinLista::Otro(dice)) = sin_vpn else {
        panic!("{sin_vpn:?}");
    };
    assert!(dice.contains("error de conexión"), "{dice}");
    let llega = tokio::time::timeout(Duration::from_millis(200), escucha.accept()).await;
    assert!(llega.is_err(), "se le ha llamado");
    let _ = std::fs::remove_dir_all(estado);
}

/// Un servidor que contesta a lo que nadie ha pedido, dos veces a lo mismo o más de lo pedido: se corta, y no se guarda.
#[tokio::test]
async fn lo_que_no_se_ha_pedido_no_se_guarda() {
    let paquete = |a_cual: u32, largo: usize| {
        let mut cuerpo = a_cual.to_be_bytes().to_vec();
        cadena(&mut cuerpo, &datos(largo));
        let mut todo = (cuerpo.len() as u32 + 1).to_be_bytes().to_vec();
        todo.push(DATOS);
        todo.extend(cuerpo);
        todo
    };
    // Se piden dos trozos, el 1 y el 2: se espera el 1.
    let total = Some(u64::from(TROZO) * 2);
    for (cuales, vale) in [
        (vec![paquete(77, 10)], false),
        (vec![paquete(2, 10), paquete(2, 10)], false),
        (vec![paquete(1, TROZO as usize + 1)], false),
        (
            vec![paquete(2, TROZO as usize), paquete(1, TROZO as usize)],
            true,
        ),
    ] {
        let manda = std::io::Cursor::new(cuales.concat());
        let s = Sftp::sobre(tokio::io::sink(), manda);
        let (mut llega, sale) = tokio::io::duplex(ENTREMEDIAS);
        let fin = s.volcar(con_cadena(b"a"), 0, total, sale).await;
        let mut ha_llegado = Vec::new();
        llega.read_to_end(&mut ha_llegado).await.expect("se lee");
        if vale {
            assert!(fin.is_ok(), "{fin:?}");
            assert_eq!(ha_llegado.len(), TROZO as usize * 2);
        } else {
            assert!(matches!(fin, Err(ErrorIntento::FalloEspejo(_))), "{fin:?}");
            assert!(ha_llegado.is_empty());
        }
    }
}

/// Lo que manda otro no puede pedir memoria de más ni leerse fuera.
#[tokio::test]
async fn un_paquete_que_no_cuadra_no_se_cree() {
    assert_eq!(Dentro(&[0, 0, 0, 9, 1]).cadena(), None);
    assert_eq!(
        Dentro(&[0x80, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]).atributos(),
        None
    );
    let mut s = Sftp::sobre(tokio::io::sink(), &[0xff_u8, 0xff, 0xff, 0xff, 2][..]);
    assert!(matches!(
        s.saludar().await,
        Err(ErrorIntento::FalloEspejo(_))
    ));
}

/// Sin decir quién se es no se enciende nada, y por Tor tampoco.
#[tokio::test]
async fn sin_usuario_se_pide() {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let puerto = escucha.local_addr().expect("puerto").port();
    let estado = dir_temporal("sftp-usuario");
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let origen = format!("sftp://127.0.0.1:{puerto}");
    d.accesos().poner_servidor(&origen, true);
    let url = format!("{origen}/");
    assert_eq!(d.listar_sftp(&url).await, Err(SinLista::PideUsuario));
    assert_eq!(Destino::de("sftp://nas.local/a/").expect("vale").puerto, 22);
}

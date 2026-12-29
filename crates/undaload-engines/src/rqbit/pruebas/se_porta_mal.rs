//! Torrents, pares y rastreadores que se portan mal, todos de mentira y en este Mac.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const PIEZA: usize = 16_384;

fn texto(t: &str) -> Vec<u8> {
    [format!("{}:", t.len()).as_bytes(), t.as_bytes()].concat()
}

fn sha1(datos: &[u8]) -> [u8; 20] {
    use sha1::{Digest, Sha1};
    Sha1::digest(datos).into()
}

/// Un archivo de un torrent: su ruta, lo que lleva y sus atributos (`p` de relleno, `l` de enlace).
struct Dentro<'a>(&'a [&'a str], &'a [u8], &'a str);

/// El `info` de un torrent v1 de varios archivos.
fn info_de(archivos: &[Dentro<'_>]) -> Vec<u8> {
    let mut info = b"d5:filesl".to_vec();
    let mut todo = Vec::new();
    for Dentro(ruta, datos, atributos) in archivos {
        info.push(b'd');
        if !atributos.is_empty() {
            info.extend(texto("attr").into_iter().chain(texto(atributos)));
        }
        info.extend(format!("6:lengthi{}e4:pathl", datos.len()).bytes());
        info.extend(ruta.iter().flat_map(|p| texto(p)));
        info.push(b'e');
        if *atributos == "l" {
            info.extend(b"12:symlink pathl2:..2:..5:fuerae");
        }
        info.push(b'e');
        todo.extend_from_slice(datos);
    }
    let piezas: Vec<u8> = todo.chunks(PIEZA).flat_map(sha1).collect();
    info.extend(
        format!(
            "e4:name4:Obra12:piece lengthi{PIEZA}e6:pieces{}:",
            piezas.len()
        )
        .bytes(),
    );
    info.extend(piezas);
    info.push(b'e');
    info
}

fn torrent_de(info: &[u8]) -> Vec<u8> {
    [b"d4:info", info, b"e"].concat()
}

async fn motor_en(carpeta: &Path) -> RqbitEngine {
    RqbitEngine::nueva_con_opciones(carpeta, opciones_local_aislada())
        .await
        .expect("motor")
}

/// 60 a 64 y 78: cada archivo queda en el suyo aunque el disco los confunda, y el que no cabe se recorta. Los vacíos,
/// los que son todo ceros y los que se llaman igual en otra carpeta, como vienen.
#[tokio::test(flavor = "multi_thread")]
async fn cada_archivo_queda_en_el_suyo_aunque_el_disco_los_confunda() {
    let base = carpeta_prueba("se-pisan");
    let _ = std::fs::remove_dir_all(&base);
    let largo = format!("{}.txt", "ñ".repeat(300));
    let cortado = format!("{}.txt", "ñ".repeat(236));
    let archivos = [
        (vec!["Libro.txt"], datos_de("uno", 20_000), "", "Libro.txt"),
        (
            vec!["libro.txt"],
            datos_de("dos", 30_000),
            "",
            "libro (2).txt",
        ),
        (
            vec!["caf\u{e9}.txt"],
            datos_de("nfc", 9_000),
            "",
            "caf\u{e9}.txt",
        ),
        (
            vec!["cafe\u{301}.txt"],
            datos_de("nfd", 7_000),
            "",
            "cafe\u{301} (2).txt",
        ),
        (
            vec![largo.as_str()],
            datos_de("largo", 500),
            "",
            cortado.as_str(),
        ),
        (
            vec!["a", "lectura.bin"],
            datos_de("a", 5_000),
            "",
            "a/lectura.bin",
        ),
        (
            vec!["b", "lectura.bin"],
            datos_de("b", 6_000),
            "",
            "b/lectura.bin",
        ),
        (vec!["nada.txt"], Vec::new(), "", "nada.txt"),
        (vec!["ceros.bin"], vec![0; 40_000], "", "ceros.bin"),
        (vec!["enlace"], Vec::new(), "l", "enlace"),
    ];
    let dentro: Vec<_> = archivos
        .iter()
        .map(|(ruta, datos, atributos, _)| Dentro(ruta, datos, atributos))
        .collect();
    let torrent = torrent_de(&info_de(&dentro));
    let origen = base.join("origen/Obra");
    for (_, datos, _, queda) in &archivos {
        let ruta = origen.join(queda);
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(ruta, datos).expect("origen");
    }
    let emisor = motor_en(&base).await;
    emisor
        .agregar_bytes_en(torrent.clone(), Some(&origen), true, None)
        .await
        .expect("compartir");
    esperar("que lo dé por entero", || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let quien = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
    let motor = motor_en(&base.join("bajadas")).await;
    motor
        .agregar_bytes_en(torrent, None, false, Some(vec![quien]))
        .await
        .expect("alta");
    esperar("bajarlo", || {
        let t = &motor.listar()[0];
        assert_ne!(t.estado, EstadoDescarga::Error, "se ha parado");
        t.estado == EstadoDescarga::Completada
    })
    .await;
    motor.session().stop().await;
    emisor.session().stop().await;
    for (_, datos, _, queda) in &archivos {
        let ruta = base.join("bajadas/Obra").join(queda);
        assert!(std::fs::read(&ruta).expect(queda) == *datos, "{queda}");
        let que_es = std::fs::symlink_metadata(&ruta).expect("está");
        assert!(que_es.is_file(), "{queda} es un enlace");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// 49, 51, 52 y 55 a 57: nada sale de la carpeta ni se reserva lo que un torrent dice que pesa.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_un_torrent_dice_de_mas_no_se_cree() {
    let base = carpeta_prueba("hostiles");
    let _ = std::fs::remove_dir_all(&base);
    let motor = motor_en(&base.join("bajadas")).await;
    let ruta = |partes: &[&str]| {
        torrent_de(&info_de(&[
            Dentro(&["bien.txt"], b"hola", ""),
            Dentro(partes, b"mal", ""),
        ]))
    };
    let raiz = [7; 32];
    let v2 = |archivos: &str, largo: u64, pieza: u64, v1: &str| {
        let mut info =
            format!("d9:file treed1:ad0:d6:lengthi{largo}e11:pieces root32:").into_bytes();
        info.extend_from_slice(&raiz);
        info.extend(
            format!("eee{archivos}12:meta versioni2e4:name4:Obra12:piece lengthi{pieza}e{v1}")
                .bytes(),
        );
        if !v1.is_empty() {
            info.extend_from_slice(&[3; 20]);
        }
        info.push(b'e');
        torrent_de(&info)
    };
    let malos = [
        ("55", ruta(&["..", "salida.txt"])),
        ("56", ruta(&["/tmp/externo.bin"])),
        ("57", ruta(&["\\\\servidor\\share\\x"])),
        ("57", ruta(&["C:\\temp\\x"])),
        (
            "49",
            v2(
                "5:filesld6:lengthi4e4:pathl1:beee",
                4,
                16_384,
                "6:pieces20:",
            ),
        ),
        (
            "49",
            v2(
                "5:filesld6:lengthi5e4:pathl1:aeee",
                4,
                16_384,
                "6:pieces20:",
            ),
        ),
        ("51", v2("", 1 << 60, 16_384, "")),
    ];
    for (caso, torrent) in malos {
        let alta = motor.agregar_bytes_en(torrent, None, false, None);
        let alta = tokio::time::timeout(Duration::from_secs(5), alta).await;
        // Sin decidir en ese rato: le faltan las huellas y se las pide a quien lo comparta.
        assert!(!matches!(alta, Ok(Ok(_))), "caso {caso}: se ha aceptado");
        assert!(motor.listar().is_empty(), "caso {caso}");
    }
    // Una pieza de 2 GiB en un archivo de cuatro bytes: se admite, y no se reserva lo que dice.
    let mut pieza_enorme =
        b"d6:lengthi4e4:name4:Obra12:piece lengthi2147483648e6:pieces20:".to_vec();
    pieza_enorme.extend(sha1(b"hola"));
    pieza_enorme.push(b'e');
    let alta = motor.agregar_bytes_en(torrent_de(&pieza_enorme), None, false, None);
    let alta = tokio::time::timeout(Duration::from_secs(5), alta).await;
    alta.expect("no se queda pensando").expect("caso 52");
    let fuera: Vec<_> = std::fs::read_dir(&base)
        .expect("base")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n != "bajadas")
        .collect();
    assert_eq!(fuera, Vec::<String>::new(), "ha salido de su carpeta");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que hace uno que dice tener los metadatos.
#[derive(Clone, Copy, PartialEq)]
enum Par {
    Callado,
    DaLaMitad,
    OtroNumero,
    Anidado,
    Bueno,
}

/// Contesta a un saludo y a lo que se le pida de `info` como diga `par`.
async fn contestar(mut quien: TcpStream, info: Vec<u8>, par: Par) -> std::io::Result<()> {
    let mut saludo = [0; 68];
    quien.read_exact(&mut saludo).await?;
    // El bit de las extensiones, y su misma huella.
    let mut mio = b"\x13BitTorrent protocol\0\0\0\0\0\x10\0\0".to_vec();
    mio.extend_from_slice(&saludo[28..48]);
    mio.extend_from_slice(b"-XX0001-abcdefghijkl");
    quien.write_all(&mio).await?;
    let mandar = |tipo: u8, datos: Vec<u8>| {
        let mut m = u32::try_from(datos.len() + 2)
            .expect("cabe")
            .to_be_bytes()
            .to_vec();
        m.extend([20, tipo]);
        m.extend(datos);
        m
    };
    if par == Par::Anidado {
        let hondo = [vec![b'l'; 15_000], vec![b'e'; 15_000]].concat();
        quien.write_all(&mandar(0, hondo)).await?;
    }
    let hola = format!("d1:md11:ut_metadatai7ee13:metadata_sizei{}ee", info.len());
    quien.write_all(&mandar(0, hola.into_bytes())).await?;
    let mut suyo = 0;
    loop {
        let largo = quien.read_u32().await? as usize;
        let mut mensaje = vec![0; largo];
        quien.read_exact(&mut mensaje).await?;
        let como_texto = String::from_utf8_lossy(&mensaje).into_owned();
        let numero = |tras: &str| {
            let (_, resto) = como_texto.split_once(tras)?;
            resto.split('e').next()?.parse::<usize>().ok()
        };
        match mensaje.get(..2) {
            // Con qué número quiere él sus mensajes.
            Some([20, 0]) => {
                suyo = u8::try_from(numero("11:ut_metadatai").unwrap_or(0)).unwrap_or(0)
            }
            Some([20, 7]) => {
                let pieza = numero("5:piecei").unwrap_or(0);
                let da = match par {
                    Par::Callado => continue,
                    Par::DaLaMitad if pieza > 0 => return Ok(()),
                    Par::OtroNumero => 9,
                    _ => pieza,
                };
                let trozo = info.chunks(PIEZA).nth(pieza).unwrap_or_default();
                let mut datos =
                    format!("d8:msg_typei1e5:piecei{da}e10:total_sizei{}ee", info.len())
                        .into_bytes();
                datos.extend_from_slice(trozo);
                quien.write_all(&mandar(suyo, datos)).await?;
            }
            _ => {}
        }
    }
}

/// 68 a 71: con cuatro que no dan los metadatos como es debido y uno que sí, se leen. Y sin el bueno, se puede dejar.
#[tokio::test(flavor = "multi_thread")]
async fn los_metadatos_se_leen_aunque_otros_no_los_den_bien() {
    let base = carpeta_prueba("metadatos");
    let _ = std::fs::remove_dir_all(&base);
    let motor = motor_en(&base).await;
    // De dos trozos.
    let nombres: Vec<String> = (0..600)
        .map(|i| format!("archivo-numero-{i:04}.txt"))
        .collect();
    let rutas: Vec<[&str; 1]> = nombres.iter().map(|n| [n.as_str()]).collect();
    let dentro: Vec<_> = rutas.iter().map(|r| Dentro(r, b"x", "")).collect();
    let info = info_de(&dentro);
    assert!(
        info.len() > PIEZA && info.len() < 2 * PIEZA,
        "{}",
        info.len()
    );
    let huella: String = sha1(&info).iter().map(|b| format!("{b:02x}")).collect();
    let malos = [Par::Callado, Par::DaLaMitad, Par::OtroNumero, Par::Anidado];
    for (pares, llegan) in [
        ([&malos[..], &[Par::Bueno]].concat(), true),
        (malos.to_vec(), false),
    ] {
        let mut magnet = format!("magnet:?xt=urn:btih:{huella}");
        for par in pares {
            let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
            magnet.push_str(&format!(
                "&x.pe={}",
                escucha.local_addr().expect("dirección")
            ));
            let info = info.clone();
            tokio::spawn(async move {
                while let Ok((quien, _)) = escucha.accept().await {
                    let info = info.clone();
                    // Que cuelgue él también vale.
                    tokio::spawn(async move { contestar(quien, info, par).await.is_ok() });
                }
            });
        }
        let pedir = motor.metadatos(&magnet);
        let plazo = if llegan { 20 } else { 3 };
        let leidos = tokio::time::timeout(Duration::from_secs(plazo), pedir).await;
        assert_eq!(matches!(leidos, Ok(Ok(_))), llegan);
    }
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// 72 a 74: lo que un rastreador contesta mal no da pares ni tira nada, y uno que avisa de algo ha contestado.
#[tokio::test(flavor = "multi_thread")]
async fn un_rastreador_que_contesta_mal_consta_como_fallo() {
    let base = carpeta_prueba("rastreadores-malos");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(base.join("dato.bin"), datos_de("rastreador", 40_000)).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&base.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let motor = RqbitEngine::nueva_con_opciones(
        &base,
        SessionOptions {
            disable_trackers: false,
            ..opciones_local_aislada()
        },
    )
    .await
    .expect("motor");
    let id = motor
        .agregar_bytes_en(torrent, Some(&base), true, None)
        .await
        .expect("alta");
    let mut casos = Vec::new();
    for (caso, contesta, bien) in [
        (
            "72",
            &b"d8:intervali900e5:peers0:15:warning message5:Avisoe"[..],
            true,
        ),
        ("73", b"d8:intervali900e5:peers12:abc", false),
        // Uno entero y un byte de más: vale el entero.
        ("74", b"d8:intervali900e5:peers7:\x7f\0\0\x01\0\x01xe", true),
    ] {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let direccion = escucha.local_addr().expect("dirección");
        tokio::spawn(async move {
            while let Ok((mut s, _)) = escucha.accept().await {
                let _ = s.read(&mut [0; 4096]).await;
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    contesta.len()
                );
                let _ = s.write_all(&[cabecera.as_bytes(), contesta].concat()).await;
            }
        });
        let suyo = [format!("http://{direccion}/{caso}")];
        motor.anadir_rastreadores(&id, &suyo).await.expect("añade");
        casos.push((caso, format!("{direccion}"), bien));
    }
    let torrent = motor.torrent(&id).expect("torrent");
    esperar("que contesten los tres", || {
        let estados = torrent.tracker_statuses();
        let ya = |url: &str| {
            estados
                .iter()
                .any(|s| s.url.contains(url) && s.last_attempt.is_some())
        };
        casos.iter().all(|(_, donde, _)| ya(donde))
    })
    .await;
    for (caso, donde, bien) in casos {
        let estados = torrent.tracker_statuses();
        let suyo = estados
            .iter()
            .find(|s| s.url.contains(&donde))
            .expect("consta");
        assert_eq!(suyo.error.is_none(), bien, "caso {caso}: {suyo:?}");
        assert_eq!(suyo.warning.is_some(), caso == "72", "{caso}: {suyo:?}");
    }
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

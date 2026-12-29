mod presentaciones;
mod se_porta_mal;

use super::*;

const INFOHASH: &str = "54c80142425f6eee670d93b6b0fcccfc45fd4809";
/// SHA1 de la pieza única del .torrent de prueba (archivo «peso» de 4 bytes).
const PIECE_SHA: [u8; 20] = [
    0xb0, 0xc7, 0xef, 0xa6, 0xf3, 0xeb, 0x8e, 0xd5, 0x3c, 0xe2, 0xda, 0xf7, 0x16, 0x79, 0xea, 0xb9,
    0x58, 0x60, 0x99, 0x80,
];

pub(super) fn carpeta_prueba(nombre: &str) -> std::path::PathBuf {
    let carpeta = std::env::temp_dir().join(format!("undaload-engines-rqbit-{nombre}"));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    carpeta
}

fn opciones_headless() -> SessionOptions {
    SessionOptions {
        listen: None,
        dht: None,
        // LSD viene activado por defecto; sin desactivarlo la sesión headless conservaría
        // un stream de descubrimiento local pendiente que nada alimenta en pruebas.
        disable_local_service_discovery: true,
        ..SessionOptions::default()
    }
}

/// .torrent mínimo: un archivo «archivo» de 4 bytes con una pieza de 16 KiB.
fn torrent_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"d4:infod4:name7:archivo12:piece lengthi16384e6:pieces20:");
    bytes.extend_from_slice(&PIECE_SHA);
    bytes.extend_from_slice(b"6:lengthi4eee");
    bytes
}

/// Los añadidos a la vez recibían el mismo número: el segundo no se añadía y se contestaba con la huella del otro.
#[tokio::test(flavor = "multi_thread")]
async fn los_torrents_que_se_anaden_a_la_vez_estan_todos() {
    let base = carpeta_prueba("a-la-vez");
    // El número lo da la sesión que se guarda, que es la de la app.
    let motor = RqbitEngine::persistente(&base.join("bajado"), &base.join("sesion"))
        .await
        .expect("motor");
    let altas = (0..40).map(|i| {
        let nombre = format!("obra-{i:02}");
        let mut bytes = torrent_bytes();
        let donde = bytes.windows(7).position(|v| v == b"archivo");
        let donde = donde.expect("su nombre");
        bytes.splice(donde..donde + 7, nombre.bytes());
        let motor = &motor;
        async move { motor.agregar_bytes_en(bytes, None, true, None).await }
    });
    let dichas: std::collections::HashSet<String> = futures_util::future::join_all(altas)
        .await
        .into_iter()
        .map(|alta| alta.expect("alta"))
        .collect();
    assert_eq!(dichas.len(), 40, "cada uno, con su huella");
    assert_eq!(motor.listar().len(), 40);
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn agregar_archivo_y_ciclo_de_vida() {
    let carpeta = carpeta_prueba("ciclo");
    let motor = RqbitEngine::nueva_con_opciones(&carpeta, opciones_headless())
        .await
        .expect("motor");
    // Un .torrent llega con metainfo directa (no hay magnet que resolver), así que la
    // sesión headless lo da de alta sin DHT, trackers ni LSD y sin red.
    let ruta = carpeta.join("archivo.torrent");
    std::fs::write(&ruta, torrent_bytes()).expect("escribir torrent");
    let hash = motor.agregar_archivo(&ruta).await.expect("agregar_archivo");
    assert_eq!(hash, INFOHASH);
    // El torrent está en la sesión: estado exacto (Initializing o Live según el check
    // asíncrono) ambos mapean a Descargando; progreso 0 (sin piezas descargadas).
    let lista = motor.listar();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].infohash, INFOHASH);
    assert_eq!(lista[0].nombre, "archivo");
    assert_eq!(lista[0].progreso, 0.0);
    assert_eq!(lista[0].estado, EstadoDescarga::Descargando);
    assert_eq!(lista[0].tamano, Some(4));

    // Pausa determinista: pause() fija g.paused=true en Initializing y en Live.
    motor.pausar(INFOHASH).await.expect("pausar");
    let id = hash_o_id(INFOHASH).expect("id");
    let handle = motor.session().get(id).expect("handle");
    assert!(handle.is_paused());
    assert_eq!(motor.listar()[0].estado, EstadoDescarga::Pausada);

    // Retomar: start() resetea g.paused de inmediato (g.paused = start_paused).
    motor.retomar(INFOHASH).await.expect("retomar");
    let handle = motor.session().get(id).expect("handle");
    assert!(!handle.is_paused());

    // Quitar: delete(id, false) conserva archivos.
    motor.quitar(INFOHASH).await.expect("quitar");
    assert!(motor.listar().is_empty());

    // Doble quitar: falla con una frase de la app, no con la de librqbit.
    let err = motor.quitar(INFOHASH).await.expect_err("quitar doble");
    assert_eq!(err.to_string(), "No se pudo quitar el torrent");

    std::fs::remove_dir_all(&carpeta).expect("teardown");
}

fn opciones_local_aislada() -> SessionOptions {
    SessionOptions {
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpOnly,
            listen_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            enable_upnp_port_forwarding: false,
            ipv4_only: true,
            ..ListenerOptions::default()
        }),
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        ..SessionOptions::default()
    }
}

fn sha256_archivo(ruta: &Path) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(ruta).expect("leer archivo");
    Sha256::digest(bytes).to_vec()
}

#[tokio::test]
async fn compartir_y_descargar_archivo_y_carpeta_por_par_directo() {
    let base = carpeta_prueba("par-directo");
    let _ = std::fs::remove_dir_all(&base);
    let origen = base.join("origen");
    let sesion_emisor = base.join("sesion-emisor");
    let destino = base.join("destino");
    std::fs::create_dir_all(&origen).expect("origen");
    std::fs::create_dir_all(&sesion_emisor).expect("sesion");
    std::fs::create_dir_all(&destino).expect("destino");

    // Archivo suelto con acento.
    let archivo_suelto = origen.join("película áéí.bin");
    let datos_suelto: Vec<u8> = (0..40_000).map(|i| (i % 251) as u8).collect();
    std::fs::write(&archivo_suelto, &datos_suelto).expect("escribir archivo");
    let hash_suelto_antes = sha256_archivo(&archivo_suelto);

    // Carpeta con acentos, subcarpetas y .DS_Store.
    let carpeta_comp = origen.join("álbum ñ");
    std::fs::create_dir_all(carpeta_comp.join("pista ó")).expect("subcarpeta");
    let f1 = carpeta_comp.join("portada.bin");
    let f2 = carpeta_comp.join("pista ó").join("canción.bin");
    let datos_f1: Vec<u8> = (0..25_000).map(|i| (i % 199) as u8).collect();
    let datos_f2: Vec<u8> = (0..35_000).map(|i| (i % 223) as u8).collect();
    std::fs::write(&f1, &datos_f1).expect("f1");
    std::fs::write(&f2, &datos_f2).expect("f2");
    std::fs::write(carpeta_comp.join(".DS_Store"), b"basura").expect("ds");
    let hash_f1_antes = sha256_archivo(&f1);
    let hash_f2_antes = sha256_archivo(&f2);

    let emisor = RqbitEngine::nueva_con_opciones(&base.join("emisor"), opciones_local_aislada())
        .await
        .expect("emisor");
    let receptor = RqbitEngine::nueva_con_opciones(&destino, opciones_local_aislada())
        .await
        .expect("receptor");
    let addr_emisor = emisor.session().listen_addr().expect("puerto emisor");

    let opciones = OpcionesCompartir {
        nombre: None,
        trackers: vec![],
        privado: false,
        en_ed2k: true,
        ..OpcionesCompartir::default()
    };

    // 1) Archivo suelto.
    let comp_archivo = emisor
        .compartir(&archivo_suelto, &sesion_emisor, opciones.clone())
        .await
        .expect("compartir archivo");
    assert!(comp_archivo.torrent.exists());
    let h_emisor_a = emisor
        .session()
        .get(hash_o_id(&comp_archivo.infohash).expect("id"))
        .expect("handle emisor archivo");
    h_emisor_a
        .wait_until_completed()
        .await
        .expect("emisor completo");

    let bytes_a = std::fs::read(&comp_archivo.torrent).expect("leer .torrent archivo");
    let hash_rec_a = receptor
        .agregar_bytes_en(bytes_a, None, false, Some(vec![addr_emisor]))
        .await
        .expect("agregar archivo receptor");
    assert_eq!(hash_rec_a, comp_archivo.infohash);
    let h_rec_a = receptor
        .session()
        .get(hash_o_id(&hash_rec_a).expect("id"))
        .expect("handle receptor archivo");
    tokio::time::timeout(Duration::from_secs(20), h_rec_a.wait_until_completed())
        .await
        .expect("timeout archivo")
        .expect("completo archivo");
    assert_eq!(
        sha256_archivo(&destino.join("película áéí.bin")),
        hash_suelto_antes
    );
    // Original intacto en ruta y hash.
    assert!(archivo_suelto.exists());
    assert_eq!(sha256_archivo(&archivo_suelto), hash_suelto_antes);

    // 2) Carpeta con acentos y subcarpetas.
    let comp_carpeta = emisor
        .compartir(&carpeta_comp, &sesion_emisor, opciones)
        .await
        .expect("compartir carpeta");
    let h_emisor_c = emisor
        .session()
        .get(hash_o_id(&comp_carpeta.infohash).expect("id"))
        .expect("handle emisor carpeta");
    h_emisor_c
        .wait_until_completed()
        .await
        .expect("emisor carpeta completa");

    let bytes_c = std::fs::read(&comp_carpeta.torrent).expect("leer .torrent carpeta");
    let hash_rec_c = receptor
        .agregar_bytes_en(bytes_c, None, false, Some(vec![addr_emisor]))
        .await
        .expect("agregar carpeta receptor");
    let h_rec_c = receptor
        .session()
        .get(hash_o_id(&hash_rec_c).expect("id"))
        .expect("handle receptor carpeta");
    tokio::time::timeout(Duration::from_secs(20), h_rec_c.wait_until_completed())
        .await
        .expect("timeout carpeta")
        .expect("completo carpeta");
    assert_eq!(
        sha256_archivo(&destino.join("álbum ñ").join("portada.bin")),
        hash_f1_antes
    );
    assert_eq!(
        sha256_archivo(&destino.join("álbum ñ").join("pista ó").join("canción.bin")),
        hash_f2_antes
    );
    assert!(!destino.join("álbum ñ").join(".DS_Store").exists());
    // Originales intactos.
    assert_eq!(sha256_archivo(&f1), hash_f1_antes);
    assert_eq!(sha256_archivo(&f2), hash_f2_antes);

    // Detalle: archivos, magnet y ratio.
    let det = receptor.detalle(&hash_rec_c).expect("detalle");
    assert_eq!(det.archivos.len(), 2);
    assert!(det.magnet.contains(&hash_rec_c));

    // Stream HTTP con token y soporte Range.
    let emision = crate::emision::Emisor::default()
        .emitir(receptor.fuente(&hash_rec_a, 0).expect("fuente"), || {})
        .await
        .expect("stream");
    let url_stream = emision.url().to_owned();
    assert!(url_stream.starts_with("http://127.0.0.1:"));
    let cliente = reqwest::Client::new();
    let resp_206 = cliente
        .get(&url_stream)
        .header("Range", "bytes=10-19")
        .send()
        .await
        .expect("get range");
    assert_eq!(resp_206.status().as_u16(), 206);
    let cuerpo = resp_206.bytes().await.expect("bytes");
    assert_eq!(cuerpo.as_ref(), &datos_suelto[10..20]);

    // Token incorrecto devuelve 404.
    let url_mala = format!(
        "http://{}/token-invalido/pelicula.bin",
        url_stream
            .trim_start_matches("http://")
            .split('/')
            .next()
            .expect("host")
    );
    let resp_404 = cliente.get(&url_mala).send().await.expect("get 404");
    assert_eq!(resp_404.status().as_u16(), 404);

    // Selección de archivos: vacío da error exacto.
    let err = receptor
        .elegir_archivos(&hash_rec_c, &[])
        .await
        .expect_err("vacío");
    assert!(err.to_string().contains("elige al menos un archivo"));
    receptor
        .elegir_archivos(&hash_rec_c, &[1])
        .await
        .expect("elegir 1");
    let det2 = receptor.detalle(&hash_rec_c).expect("detalle 2");
    assert!(!det2.archivos[0].elegido);
    assert!(det2.archivos[1].elegido);

    // Límite de velocidad en caliente.
    let lim = NonZeroU32::new(64 * 1024).expect("lim");
    receptor.limites(Some(lim), Some(lim));
    assert_eq!(receptor.session().ratelimits.get_download_bps(), Some(lim));
    assert_eq!(receptor.session().ratelimits.get_upload_bps(), Some(lim));
    receptor.limites(None, None);
    assert_eq!(receptor.session().ratelimits.get_download_bps(), None);
    assert_eq!(receptor.session().ratelimits.get_upload_bps(), None);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn rechaza_torrent_mayor_de_16_mib() {
    let base = carpeta_prueba("torrent-grande");
    let ruta = base.join("grande.torrent");
    std::fs::File::create(&ruta)
        .and_then(|archivo| archivo.set_len(MAX_TAMANO_TORRENT + 1))
        .expect("crear archivo grande");

    let err = leer_torrent_seguro(&ruta)
        .await
        .expect_err("supera el límite");
    // En MB, como todos los tamaños que lee la persona: «MiB» no se lo dice nadie.
    assert!(err.to_string().contains("16 MB"));

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn no_sobrescribe_archivo_ajeno_existente() {
    let base = carpeta_prueba("no-overwrite");
    let _ = std::fs::remove_dir_all(&base);
    let destino = base.join("descargas");
    std::fs::create_dir_all(&destino).expect("destino");

    // Archivo previo de la persona con el mismo nombre que el torrent de prueba ("archivo").
    let ajeno = destino.join("archivo");
    std::fs::write(&ajeno, b"NO TOCAR").expect("ajeno");

    let motor = RqbitEngine::nueva_con_opciones(&destino, opciones_headless())
        .await
        .expect("motor");
    let ruta_torrent = base.join("prueba.torrent");
    std::fs::write(&ruta_torrent, torrent_bytes()).expect("escribir torrent");

    let hash = motor
        .agregar_archivo_en(&ruta_torrent, None, false)
        .await
        .expect("agregar sin pisar");
    assert_eq!(hash, INFOHASH);
    // El archivo previo de la persona permanece intacto.
    assert_eq!(std::fs::read(&ajeno).expect("leer ajeno"), b"NO TOCAR");
    // La descarga se aisló en una subcarpeta distinta.
    let lista = motor.listar();
    let ruta_descarga = lista[0].ruta.as_ref().expect("ruta");
    assert_ne!(ruta_descarga, &ajeno);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn interfaz_inexistente_no_arranca() {
    let base = carpeta_prueba("interfaz-falsa");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");

    let err = RqbitEngine::nueva_con_red(
        &base,
        OpcionesRed {
            puerto: 0,
            upnp: false,
            interfaz: Some("interfaz_inexistente_undaload99".to_string()),
            ..OpcionesRed::default()
        },
    )
    .await
    .err()
    .expect("debe fallar");
    assert!(
        err.to_string().contains("interfaz_inexistente_undaload99"),
        "error inesperado: {err}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn con_vpn_ningun_nombre_llega_al_dns_del_sistema() {
    // Una interfaz que no existe obliga a usar las direcciones conocidas.
    let nodos = nodos_de_arranque("undaload_noexiste_99").await;
    assert_eq!(nodos.len(), NODOS_DHT.len());
    for nodo in nodos {
        assert!(nodo.parse::<SocketAddr>().is_ok(), "{nodo} es un nombre");
    }
}

/// Con «rastreadores privados» no hay DHT y a quien saluda sin cifrar no se le contesta. Sin ello, sí.
#[tokio::test]
async fn con_rastreadores_privados_ni_dht_ni_saludos_sin_cifrar() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for solo_rastreadores in [false, true] {
        let base = carpeta_prueba(&format!("privados-{solo_rastreadores}"));
        let red = OpcionesRed {
            interfaz: Some("lo0".to_owned()),
            pares_de_este_mac: true,
            solo_rastreadores,
            ..OpcionesRed::default()
        };
        let motor = RqbitEngine::nueva_con_red(&base, red)
            .await
            .expect("sesión en lo0");
        assert_eq!(motor.session().get_dht().is_none(), solo_rastreadores);
        let infohash = motor
            .agregar_bytes_en(torrent_bytes(), None, true, None)
            .await
            .expect("alta");
        motor
            .esperar_comprobacion(&infohash)
            .await
            .expect("comprobado");

        let escucha = motor.session().listen_addr().expect("escucha");
        let mut par = tokio::net::TcpStream::connect(escucha)
            .await
            .expect("conecta");
        let mut saludo = b"\x13BitTorrent protocol\0\0\0\0\0\0\0\0".to_vec();
        saludo.extend(
            (0..40)
                .step_by(2)
                .map(|i| u8::from_str_radix(&infohash[i..i + 2], 16).expect("hexadecimal")),
        );
        saludo.extend_from_slice(b"-XX0001-abcdefghijkl");
        par.write_all(&saludo).await.expect("saluda");
        let mut vuelta = [0; 20];
        let contesta = tokio::time::timeout(Duration::from_secs(10), par.read_exact(&mut vuelta))
            .await
            .expect("contesta o cuelga");
        assert_eq!(contesta.is_ok(), !solo_rastreadores, "{contesta:?}");
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[tokio::test]
async fn atada_a_una_interfaz_escucha_y_busca_gente_solo_en_ella() {
    let base = carpeta_prueba("interfaz-local");
    let mut motor = RqbitEngine::nueva_con_red(
        &base,
        OpcionesRed {
            interfaz: Some("lo0".to_owned()),
            ..OpcionesRed::default()
        },
    )
    .await
    .expect("sesión en lo0");
    let escucha = motor.session().listen_addr().expect("escucha");
    assert_eq!(escucha.ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert!(motor.session().get_dht().is_some());

    // Sin rastreadores, un magnet que los nombra se sigue buscando por DHT.
    let magnet = format!("magnet:?xt=urn:btih:{INFOHASH}&tr=udp%3A%2F%2Ftracker.example%3A1337");
    let busqueda =
        tokio::time::timeout(Duration::from_secs(1), motor.agregar_magnet(&magnet)).await;
    assert!(busqueda.is_err(), "se rinde sin buscar: {busqueda:?}");

    assert!(!motor.interfaz_renovada());
    let atada = motor.adaptador.as_mut().expect("atada a lo0");
    atada.ipv4 = Some(Ipv4Addr::new(10, 8, 0, 2));
    assert!(motor.interfaz_renovada(), "ha vuelto con otra dirección");
    let atada = motor.adaptador.as_mut().expect("atada a lo0");
    atada.sistema = "undaload_noexiste_99".to_owned();
    assert!(!motor.interfaz_renovada(), "todavía no ha vuelto");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Red real: con la interfaz fijada se encuentra gente sin rastreadores.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_encuentra_gente_por_dht_con_interfaz() {
    let base = carpeta_prueba("vpn-dht");
    std::fs::create_dir_all(&base).expect("base");
    let motor = RqbitEngine::nueva_con_red(
        &base,
        OpcionesRed {
            interfaz: Some("en0".to_owned()),
            ..OpcionesRed::default()
        },
    )
    .await
    .expect("sesión en en0");
    let magnet = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337";
    let alta = tokio::time::timeout(
        Duration::from_secs(90),
        motor.agregar_magnet_con_pausa(magnet, None, false, true),
    )
    .await;
    assert!(matches!(alta, Ok(Ok(_))), "{alta:?}");
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn escucha_real_y_respaldo_si_puerto_ocupado() {
    let base = carpeta_prueba("puerto-ocupado");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");

    let ocupado = std::net::TcpListener::bind((anfitrion(), 0)).expect("bind ocupado");
    let puerto_ocupado = ocupado.local_addr().expect("addr").port();

    let motor = RqbitEngine::nueva_con_red(
        &base,
        OpcionesRed {
            puerto: puerto_ocupado,
            upnp: false,
            interfaz: None,
            ..OpcionesRed::default()
        },
    )
    .await
    .expect("arranca en puerto alternativo");
    let real = motor.puerto_escucha().expect("puerto real");
    assert_ne!(real, 0);
    assert_ne!(real, puerto_ocupado);

    drop(ocupado);
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn priorizar_archivo_limita_marca_detalle_y_restaura() {
    let base = carpeta_prueba("priorizar-archivo");
    let _ = std::fs::remove_dir_all(&base);
    let origen = base.join("origen");
    let carpeta = origen.join("pack");
    let sesion_emisor = base.join("sesion");
    let destino = base.join("destino");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    std::fs::create_dir_all(&sesion_emisor).expect("sesion");
    std::fs::create_dir_all(&destino).expect("destino");

    let datos_a: Vec<u8> = (0..24_000).map(|i| (i % 251) as u8).collect();
    let datos_b: Vec<u8> = (0..20_000).map(|i| (i % 199) as u8).collect();
    std::fs::write(carpeta.join("a.bin"), &datos_a).expect("a");
    std::fs::write(carpeta.join("b.bin"), &datos_b).expect("b");

    let emisor = RqbitEngine::nueva_con_opciones(&base.join("emisor"), opciones_local_aislada())
        .await
        .expect("emisor");
    let receptor = RqbitEngine::nueva_con_opciones(&destino, opciones_local_aislada())
        .await
        .expect("receptor");
    let addr_emisor = emisor.session().listen_addr().expect("puerto emisor");

    let comp = emisor
        .compartir(
            &carpeta,
            &sesion_emisor,
            OpcionesCompartir {
                nombre: None,
                trackers: vec![],
                privado: false,
                en_ed2k: true,
                ..OpcionesCompartir::default()
            },
        )
        .await
        .expect("compartir");
    emisor
        .session()
        .get(hash_o_id(&comp.infohash).expect("id"))
        .expect("handle")
        .wait_until_completed()
        .await
        .expect("emisor listo");

    let bytes = std::fs::read(&comp.torrent).expect("leer torrent");
    // Añadimos pausado para comprobar la limitación de only_files antes de bajar nada.
    let hash = receptor
        .agregar_bytes_con_pausa(bytes, None, false, Some(vec![addr_emisor]), true)
        .await
        .expect("agregar receptor");

    let previa = receptor.seleccion_actual(&hash).expect("sel");
    let handle = receptor
        .session()
        .get(hash_o_id(&hash).expect("id"))
        .expect("handle");
    // Esperamos a que librqbit termine de inicializar (también probamos que si se llama
    // antes, no falla y se aplica al terminar de inicializar).
    assert!(
        receptor
            .aplicar_prioridad_archivo(&hash, &[1], previa.clone())
            .await
            .expect("aplicar")
    );
    let lim_init = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < lim_init {
        let _ = receptor.restaurar_prioridad_si_completa(&hash).await;
        if handle.only_files() == Some(vec![1]) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(handle.only_files(), Some(vec![1]));

    let det = receptor.detalle(&hash).expect("detalle");
    assert!(!det.archivos[0].prioritario);
    assert!(det.archivos[1].prioritario);
    // La selección lógica del usuario se mantiene visible.
    assert!(det.archivos[0].elegido);
    assert!(det.archivos[1].elegido);

    // Quitar prioridad restaura la selección anterior.
    receptor
        .quitar_prioridad_archivo(&hash, previa.clone())
        .await
        .expect("quitar prioridad");
    let det_sin = receptor.detalle(&hash).expect("detalle sin prio");
    assert!(!det_sin.archivos[0].prioritario);
    assert!(!det_sin.archivos[1].prioritario);
    assert_eq!(
        handle.only_files().map(|mut v| {
            v.sort_unstable();
            v
        }),
        Some(vec![0, 1])
    );

    // Priorizar archivo 1, reanudar y comprobar restauración automática al completarse.
    assert!(
        receptor
            .aplicar_prioridad_archivo(&hash, &[1], Some(vec![0, 1]))
            .await
            .expect("re-aplicar")
    );
    receptor.retomar(&hash).await.expect("retomar");

    let limite = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut restaurado = false;
    while tokio::time::Instant::now() < limite {
        if receptor
            .restaurar_prioridad_si_completa(&hash)
            .await
            .expect("revisar")
        {
            restaurado = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        restaurado,
        "no se restauró la selección tras completar el archivo"
    );
    assert_eq!(
        handle.only_files().map(|mut v| {
            v.sort_unstable();
            v
        }),
        Some(vec![0, 1])
    );
    let det_final = receptor.detalle(&hash).expect("detalle final");
    assert!(!det_final.archivos[0].prioritario);
    assert!(!det_final.archivos[1].prioritario);

    tokio::time::timeout(Duration::from_secs(20), handle.wait_until_completed())
        .await
        .expect("timeout final")
        .expect("completo final");
    assert_eq!(
        std::fs::read(destino.join("pack/a.bin")).expect("leer a"),
        datos_a
    );
    assert_eq!(
        std::fs::read(destino.join("pack/b.bin")).expect("leer b"),
        datos_b
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// Contenido repetible: el mismo con el que se crearon los torrents de `tests/fixtures`.
fn datos_de(semilla: &str, largo: usize) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    (0..)
        .flat_map(|i| Sha256::digest(format!("{semilla}-{i}")))
        .take(largo)
        .collect()
}

async fn esperar(que: &str, listo: impl FnMut() -> bool) {
    esperar_hasta(que, 20, listo).await;
}

async fn esperar_hasta(que: &str, segundos: u32, mut listo: impl FnMut() -> bool) {
    for _ in 0..segundos * 20 {
        if listo() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no llegó a tiempo: {que}");
}

fn progreso(motor: &RqbitEngine, infohash: &str) -> (u64, u64) {
    let torrent = motor
        .session()
        .get(hash_o_id(infohash).expect("infohash"))
        .expect("en la sesión");
    let datos = torrent.stats();
    (datos.progress_bytes, datos.total_bytes)
}

/// `tests/fixtures/sesion-9.1.0` la escribió librqbit 9.1.0 antes de cambiar de variante.
#[tokio::test]
async fn una_sesion_de_librqbit_9_1_0_se_abre_como_estaba() {
    let base = carpeta_prueba("sesion-9-1-0");
    let _ = std::fs::remove_dir_all(&base);
    let (sesion, datos) = (base.join("sesion"), base.join("datos"));
    std::fs::create_dir_all(&sesion).expect("carpeta");
    let origen = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sesion-9.1.0");
    for archivo in std::fs::read_dir(&origen).expect("sesión guardada") {
        let archivo = archivo.expect("archivo");
        std::fs::copy(archivo.path(), sesion.join(archivo.file_name())).expect("copiar");
    }
    let lista = std::fs::read_to_string(sesion.join("session.json")).expect("lista");
    std::fs::write(
        sesion.join("session.json"),
        lista.replace("@DATOS@", &datos.to_string_lossy()),
    )
    .expect("lista");
    let guardar = |ruta: &str, mut contenido: Vec<u8>, bajado: usize| {
        contenido[bajado..].fill(0);
        let ruta = datos.join(ruta);
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(ruta, contenido).expect("datos");
    };
    guardar(
        "completo/completo.bin",
        datos_de("completo", 100_000),
        100_000,
    );
    guardar("medias/medias.bin", datos_de("medias", 200_000), 98_304);
    guardar("pausado/pausado.bin", datos_de("pausado", 80_000), 32_768);
    guardar("web/web.bin", datos_de("web", 60_000), 16_384);
    guardar("multi/sub/uno.txt", datos_de("m1", 30_000), 30_000);
    guardar("nombres/cancion.txt", datos_de("u1", 20_000), 20_000);
    guardar("nombres/ano.txt", datos_de("u2", 20_000), 20_000);

    // La segunda vuelta abre lo que ha guardado esta versión.
    for vuelta in 1..=2 {
        let motor = RqbitEngine::persistente(&datos, &sesion)
            .await
            .expect("abrir");
        esperar("comprobar los archivos", || {
            motor.session().with_torrents(|torrents| {
                torrents
                    .map(|(_, t)| t.stats())
                    .all(|s| !matches!(s.state, TorrentStatsState::Initializing { .. }))
            })
        })
        .await;
        let filas = motor.listar();
        let fila = |nombre: &str| {
            filas
                .iter()
                .find(|f| f.nombre == nombre)
                .unwrap_or_else(|| panic!("falta {nombre} en la vuelta {vuelta}"))
        };
        assert_eq!(filas.len(), 6);
        assert_eq!(fila("completo.bin").estado, EstadoDescarga::Completada);
        assert_eq!(fila("pausado.bin").estado, EstadoDescarga::Pausada);
        assert_eq!(
            progreso(&motor, &fila("medias.bin").infohash),
            (98_304, 200_000)
        );
        assert_eq!(
            progreso(&motor, &fila("pausado.bin").infohash),
            (32_768, 80_000)
        );
        assert_eq!(
            motor
                .seleccion_actual(&fila("multi").infohash)
                .expect("selección"),
            Some(vec![0, 2])
        );
        // Trae nombres en `*.utf-8`, que 9.1.0 no miraba: leídos ahora se bajaría otra vez.
        assert_eq!(fila("clasico").estado, EstadoDescarga::Completada);
        assert!(!datos.join("nombres/canción.txt").exists());
        motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn la_lista_de_bloqueo_se_carga_del_disco() {
    let base = carpeta_prueba("lista-de-bloqueo");
    let lista = base.join("lista.p2p");
    std::fs::write(&lista, "prueba:203.0.113.0-203.0.113.255\n").expect("lista");
    let motor = RqbitEngine::nueva_con_red_y_bloqueo(
        &base,
        OpcionesRed::default(),
        Some(format!("file://{}", lista.display())),
    )
    .await
    .expect("motor");
    let vetada = |ip: [u8; 4]| motor.session().is_blocked(ip.into());
    assert!(vetada([203, 0, 113, 7]) && !vetada([198, 51, 100, 7]));
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn un_torrent_v2_no_puede_salirse_de_su_carpeta() {
    let base = carpeta_prueba("v2-hostil");
    let motor = RqbitEngine::nueva_con_opciones(&base, opciones_headless())
        .await
        .expect("motor");
    for nombre in ["..", "../fuera", "/tmp/fuera"] {
        let mut torrent = format!(
            "d4:infod9:file treed{}:{nombre}d0:d6:lengthi4e11:pieces root32:",
            nombre.len()
        )
        .into_bytes();
        torrent.extend_from_slice(&[7; 32]);
        torrent.extend_from_slice(b"eee12:meta versioni2e4:name4:nada12:piece lengthi16384eee");
        let alta = motor.agregar_bytes_en(torrent, None, false, None).await;
        assert!(alta.is_err(), "{nombre} se ha aceptado");
    }
    assert!(motor.listar().is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn al_recuperar_un_torrent_nuestro_se_respetan_los_nombres_del_disco() {
    let base = carpeta_prueba("nombres-en-disco");
    let _ = std::fs::remove_dir_all(&base);
    let torrent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sesion-9.1.0/ded729a2d64ebdebcaaeeea6f74828ea003019b7.torrent");
    let bytes = std::fs::read(torrent).expect("torrent");
    let motor = RqbitEngine::nueva_con_opciones(&base, opciones_headless())
        .await
        .expect("motor");
    let antigua = base.join("clasico");
    std::fs::create_dir_all(&antigua).expect("carpeta");
    std::fs::write(antigua.join("cancion.txt"), datos_de("u1", 20_000)).expect("datos");
    std::fs::write(antigua.join("ano.txt"), datos_de("u2", 20_000)).expect("datos");
    let hash = motor
        .agregar_bytes_en(bytes.clone(), Some(&antigua), true, None)
        .await
        .expect("alta");
    esperar("dar por buenos los archivos", || {
        motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    motor.quitar(&hash).await.expect("quitar");
    std::fs::remove_dir_all(&antigua).expect("borrar");

    // Uno nuevo lleva los nombres con tildes.
    motor
        .agregar_bytes_en(bytes, Some(&base), false, None)
        .await
        .expect("alta");
    assert!(base.join("clásico/canción.txt").exists());
    let _ = std::fs::remove_dir_all(&base);
}

/// Hecho en Linux, un torrent puede traer dos nombres que para el disco del Mac son el mismo archivo: se escribían uno
/// encima del otro y salía por bueno uno roto.
#[tokio::test]
async fn dos_nombres_que_son_uno_para_el_disco_van_a_dos_archivos() {
    let base = carpeta_prueba("nombres-iguales");
    let _ = std::fs::remove_dir_all(&base);
    let motor = RqbitEngine::nueva_con_opciones(&base, opciones_headless())
        .await
        .expect("motor");
    let (largo, corto) = ("漢".repeat(300) + ".txt", "漢".repeat(236) + ".txt");
    let (otro_largo, otro_corto) = ("漢".repeat(301) + ".txt", "漢".repeat(236) + " (2).txt");
    let trae = [
        ("Léeme.txt", "Léeme.txt"),
        ("LÉEME.txt", "LÉEME (2).txt"),
        // Con la tilde aparte, como los escribe macOS.
        ("Le\u{301}eme.txt", "Le\u{301}eme (3).txt"),
        ("extra", "extra"),
        ("Extra/uno.txt", "Extra (2)/uno.txt"),
        ("extra/dos.txt", "extra (2)/dos.txt"),
        ("Otro/uno.txt", "Otro/uno.txt"),
        // Más largos de lo que admite el disco: se acortan sin perder la extensión, y siguen siendo dos.
        (&*largo, &*corto),
        (&*otro_largo, &*otro_corto),
    ];
    let datos = |i: usize| datos_de(&format!("n{i}"), 20_000 + i);
    let archivos: Vec<(&str, Vec<u8>)> = trae
        .iter()
        .enumerate()
        .map(|(i, (nombre, _))| (*nombre, datos(i)))
        .collect();
    let bytes = crate::importar::ejemplo::torrent("Obra", &archivos, false);
    let obra = base.join("Obra");
    for (i, (_, queda)) in trae.iter().enumerate() {
        let ruta = obra.join(queda);
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
        std::fs::write(ruta, datos(i)).expect("datos");
    }
    // Lo mismo todas las veces: si cambiara, no encontraría lo que ya tiene.
    for _ in 0..2 {
        let hash = motor
            .agregar_bytes_en(bytes.clone(), Some(&obra), true, None)
            .await
            .expect("alta");
        esperar("dar por buenos todos", || {
            motor.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        let quedan = motor.archivos_de(&hash).expect("archivos");
        let quedan: Vec<PathBuf> = quedan.into_iter().map(|(_, r)| r).collect();
        assert_eq!(quedan, trae.map(|(_, queda)| PathBuf::from(queda)));
        motor.quitar(&hash).await.expect("quitar");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn las_semillas_web_de_antes_se_suman_sin_repetirse() {
    let base = carpeta_prueba("semillas-de-antes");
    let motor = RqbitEngine::nueva_con_opciones(&base, opciones_headless())
        .await
        .expect("motor");
    let mut bytes = torrent_bytes();
    bytes.pop();
    bytes.extend_from_slice(b"8:url-list28:http://archive.org/download/e");
    let hash = motor
        .agregar_bytes_en(bytes, None, true, None)
        .await
        .expect("alta");
    let guardadas = [
        "https://archive.org/download/".to_owned(),
        "https://cdn.example.org/archivo".to_owned(),
    ];
    for _ in 0..2 {
        motor
            .sumar_semillas_web(&hash, &guardadas)
            .await
            .expect("sumar");
        let id = hash_o_id(&hash).expect("id");
        let semillas = motor.session().get(id).expect("torrent").web_seeds();
        let semillas: Vec<&str> = semillas.iter().map(|u| u.as_str()).collect();
        assert_eq!(
            semillas,
            ["http://archive.org/download/", guardadas[1].as_str()]
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Comparte `archivo` en este Mac exigiendo cifrado; devuelve su sesión y un magnet que lleva a
/// ella.
async fn compartir_cifrado(
    archivo: &Path,
    formato: librqbit::TorrentFormat,
) -> (RqbitEngine, librqbit::CreateTorrentResult, String) {
    let torrent = librqbit::create_torrent(
        archivo,
        librqbit::CreateTorrentOptions {
            piece_length: Some(16_384),
            format: formato,
            ..librqbit::CreateTorrentOptions::default()
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("crear");
    let carpeta = archivo.parent().expect("carpeta");
    let motor = RqbitEngine::nueva_con_opciones(
        carpeta,
        SessionOptions {
            encryption: EncryptionMode::Require,
            ..opciones_local_aislada()
        },
    )
    .await
    .expect("quien comparte");
    let bytes = torrent.as_bytes().expect("bytes").to_vec();
    let hash = motor
        .agregar_bytes_en(bytes, Some(carpeta), true, None)
        .await
        .expect("alta");
    esperar("tenerlo entero", || {
        motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    assert_eq!(hash, torrent.info_hash().as_string());
    let magnet = format!(
        "magnet:?xt=urn:btmh:1220{}&x.pe=127.0.0.1:{}",
        torrent.info_hash_v2().expect("hash v2").as_string(),
        motor.puerto_escucha().expect("puerto")
    );
    (motor, torrent, magnet)
}

#[tokio::test]
async fn un_magnet_v2_baja_cifrado_y_vuelve_a_abrirse_sin_red() {
    for formato in [librqbit::TorrentFormat::V2, librqbit::TorrentFormat::Hybrid] {
        let base = carpeta_prueba(&format!("magnet-{formato:?}"));
        let _ = std::fs::remove_dir_all(&base);
        let origen = base.join("origen/película.bin");
        std::fs::create_dir_all(origen.parent().expect("carpeta")).expect("carpeta");
        let contenido = datos_de("v2", 300_001);
        std::fs::write(&origen, &contenido).expect("origen");
        let (emisor, torrent, magnet) = compartir_cifrado(&origen, formato).await;

        let (descargas, sesion) = (base.join("descargas"), base.join("sesion"));
        let motor = RqbitEngine::persistente(&descargas, &sesion)
            .await
            .expect("motor");
        let hash = motor.agregar_magnet(&magnet).await.expect("magnet");
        // El híbrido queda con su infohash v1, el que tendrá al volver a abrir la sesión.
        assert_eq!(hash, torrent.info_hash().as_string());
        esperar("bajar", || {
            motor.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        assert_eq!(
            std::fs::read(descargas.join("película.bin")).expect("bajado"),
            contenido
        );
        assert_eq!(motor.agregar_magnet(&magnet).await.expect("repetido"), hash);
        assert_eq!(motor.listar().len(), 1);
        let detalle = motor.detalle(&hash).expect("detalle");
        let v2 = torrent.info_hash_v2().expect("v2").as_string();
        assert!(detalle.magnet.contains(&format!("xt=urn:btmh:1220{v2}")));
        assert_eq!(
            detalle.magnet.contains("urn:btih:"),
            formato == librqbit::TorrentFormat::Hybrid
        );
        motor.session().stop().await;
        emisor.session().stop().await;
        drop((motor, emisor));

        let abierta = tokio::time::timeout(
            Duration::from_secs(10),
            RqbitEngine::persistente(&descargas, &sesion),
        )
        .await
        .expect("sin nadie que lo comparta no se queda esperando")
        .expect("abrir");
        esperar("comprobar", || {
            abierta.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        assert_eq!(abierta.listar()[0].infohash, hash);
        abierta.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Quien crea un torrent elige sus rastreadores: con ellos no puede hacer que se llame al router ni
/// a otro equipo de casa.
#[tokio::test]
async fn los_rastreadores_no_llegan_a_la_red_de_casa() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    async fn http(donde: &str, respuesta: String) -> (u16, Arc<AtomicUsize>) {
        let escucha = tokio::net::TcpListener::bind(donde).await.expect("http");
        let puerto = escucha.local_addr().expect("puerto").port();
        let veces = Arc::new(AtomicUsize::new(0));
        let suyas = veces.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = escucha.accept().await {
                suyas.fetch_add(1, Ordering::SeqCst);
                let _ = s.read(&mut [0; 4096]).await;
                let _ = s.write_all(respuesta.as_bytes()).await;
            }
        });
        (puerto, veces)
    }
    let base = carpeta_prueba("rastreadores-casa");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(base.join("dato.bin"), vec![3; 40_000]).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&base.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let vacia = "HTTP/1.1 200 OK\r\nContent-Length: 27\r\n\r\nd8:intervali900e5:peers0:e";
    let (destino, llega) = http("[::1]:0", vacia.to_owned()).await;
    let (puerta, pasa) = http(
        "127.0.0.1:0",
        format!(
            "HTTP/1.1 302 X\r\nLocation: http://[::1]:{destino}/admin\r\nContent-Length: 0\r\n\r\n"
        ),
    )
    .await;
    let udp = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("udp");
    let puerto_udp = udp.local_addr().expect("puerto").port();
    let lista = [
        format!("http://127.0.0.1:{puerta}/announce"),
        format!("http://localhost:{puerta}/announce"),
        format!("http://[::1]:{destino}/announce"),
        format!("udp://127.0.0.1:{puerto_udp}/announce"),
        format!("udp://localhost:{puerto_udp}/announce"),
    ];

    // Qué se rechaza y cuántas veces llega a la puerta, a su destino y por UDP.
    let probar = async |nombre: &str,
                        interfaz: Option<&str>,
                        rechazadas: Option<fn(std::net::IpAddr) -> bool>,
                        lista: &[String]| {
        let con_ellos = crate::bencode::con_rastreadores(&torrent, lista).expect("rastreadores");
        pasa.store(0, Ordering::SeqCst);
        llega.store(0, Ordering::SeqCst);
        let motor = RqbitEngine::nueva_con_opciones(
            base.join(nombre),
            SessionOptions {
                disable_trackers: false,
                refused_tracker_ip: rechazadas,
                bind_device_name: interfaz.map(str::to_owned),
                ..opciones_local_aislada()
            },
        )
        .await
        .expect("motor");
        motor
            .agregar_bytes_en(con_ellos, None, false, None)
            .await
            .expect("alta");
        let por_udp = tokio::time::timeout(Duration::from_secs(2), udp.recv_from(&mut [0; 64]))
            .await
            .is_ok();
        motor.session().stop().await;
        while udp.try_recv(&mut [0; 64]).is_ok() {}
        (
            pasa.load(Ordering::SeqCst) > 0,
            llega.load(Ordering::SeqCst) > 0,
            por_udp,
        )
    };
    // También atada a una interfaz, que va por otro camino.
    for interfaz in [None, Some("lo0")] {
        let solo_la_puerta = &lista[..1];
        assert_eq!(
            probar("redirige", interfaz, None, solo_la_puerta).await,
            (true, true, false),
            "se siguen las redirecciones: {interfaz:?}"
        );
        assert_eq!(
            probar(
                "redirige-v6",
                interfaz,
                Some(|ip| ip.is_ipv6()),
                solo_la_puerta
            )
            .await,
            (true, false, false),
            "{interfaz:?}"
        );
        assert_eq!(
            probar("sin", interfaz, None, &lista).await,
            (true, true, true),
            "sin filtro llegan: {interfaz:?}"
        );
        // Una dirección admitida que redirige a otra que no lo es.
        assert_eq!(
            probar("v6", interfaz, Some(|ip| ip.is_ipv6()), &lista).await,
            (true, false, true),
            "{interfaz:?}"
        );
        assert_eq!(
            probar(
                "casa",
                interfaz,
                Some(undaload_sources::net::ip_es_local),
                &lista
            )
            .await,
            (false, false, false),
            "{interfaz:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Un rastreador con un certificado que no vale es cualquiera que esté en medio: no se le cuenta qué se baja.
#[tokio::test]
async fn a_un_rastreador_con_un_certificado_de_mentira_no_se_le_cuenta_nada() {
    use std::sync::atomic::Ordering;
    let base = carpeta_prueba("rastreador-tls");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(base.join("dato.bin"), vec![3; 40_000]).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&base.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let (puerto, llamadas, pedidos) = crate::pruebas::tls::de_mentira(&base).await;
    let suyo = [format!("https://127.0.0.1:{puerto}/announce")];
    let con_el = crate::bencode::con_rastreadores(&torrent, &suyo).expect("rastreador");
    let motor = RqbitEngine::nueva_con_opciones(
        base.join("motor"),
        SessionOptions {
            disable_trackers: false,
            ..opciones_local_aislada()
        },
    )
    .await
    .expect("motor");
    motor
        .agregar_bytes_en(con_el, None, false, None)
        .await
        .expect("alta");
    for _ in 0..100 {
        if llamadas.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(llamadas.load(Ordering::SeqCst) > 0, "ha llegado a llamar");
    assert_eq!(pedidos.load(Ordering::SeqCst), 0, "y no le ha dicho nada");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// El reproductor deja lecturas abiertas, y cada una ocupa un sitio de los que hacen falta para
/// guardar lo que baja.
#[tokio::test]
async fn verlo_mientras_baja_no_para_la_descarga() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for formato in [
        librqbit::TorrentFormat::V1,
        librqbit::TorrentFormat::V2,
        librqbit::TorrentFormat::Hybrid,
    ] {
        let base = carpeta_prueba(&format!("ver-{formato:?}"));
        let _ = std::fs::remove_dir_all(&base);
        let origen = base.join("origen/Obra");
        std::fs::create_dir_all(&origen).expect("carpeta");
        let video: Vec<u8> = datos_de("video", 9_000_001);
        std::fs::write(origen.join("a.srt"), datos_de("texto", 5_000)).expect("a");
        std::fs::write(origen.join("b.mkv"), &video).expect("b");
        let bytes = crate::importar::ejemplo::torrent_de(&origen, formato).await;
        let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
            .await
            .expect("emisor");
        let hash = emisor
            .agregar_bytes_en(bytes.clone(), Some(&origen), true, None)
            .await
            .expect("alta");
        esperar("tenerlo entero", || {
            emisor.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        // Despacio, para que las lecturas se adelanten a lo bajado.
        let lento = |bps| LimitesTorrent {
            bajada: None,
            subida: NonZeroU32::new(bps),
        };
        emisor.limitar(&hash, lento(1_000_000)).expect("frenar");

        let motor = RqbitEngine::persistente(base.join("bajadas"), base.join("sesion"))
            .await
            .expect("motor");
        let quien = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
        motor
            .agregar_bytes_en(bytes, None, false, Some(vec![quien]))
            .await
            .expect("alta");
        let indice = motor
            .detalle(&hash)
            .expect("detalle")
            .archivos
            .iter()
            .find(|a| a.ruta.ends_with("b.mkv"))
            .expect("vídeo")
            .indice;
        let fuente = motor.fuente(&hash, indice).expect("fuente");
        let emision = crate::emision::Emisor::default()
            .emitir(fuente, || {})
            .await
            .expect("emitir");
        let camino = emision
            .url()
            .split_once(&emision.puerto().to_string())
            .expect("puerto")
            .1;
        // Diez que piden y no leen: más de los que abre la app a la vez.
        let mut abiertas = Vec::new();
        for i in 0..10 {
            let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", emision.puerto()))
                .await
                .expect("conectar");
            let desde = i * 800_000;
            let peticion = format!("GET {camino} HTTP/1.1\r\nRange: bytes={desde}-\r\n\r\n");
            socket.write_all(peticion.as_bytes()).await.expect("pedir");
            socket.read_exact(&mut [0; 64]).await.expect("empieza");
            abiertas.push(socket);
        }
        emisor.limitar(&hash, lento(0)).expect("soltar");
        let respuesta = reqwest::Client::new()
            .get(emision.url())
            .header("Range", "bytes=8990000-")
            .send()
            .await
            .expect("final");
        assert_eq!(
            respuesta.headers()["content-range"],
            "bytes 8990000-9000000/9000001"
        );
        let final_del_video = respuesta.bytes().await.expect("cuerpo");
        assert_eq!(final_del_video, video[8_990_000..], "{formato:?}");
        esperar("bajar con todo abierto", || {
            motor.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        drop(abiertas);
        assert_eq!(
            std::fs::read(base.join("bajadas/Obra/b.mkv")).expect("bajado"),
            video
        );
        motor.session().stop().await;
        emisor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Los archivos de esa carpeta que tiene abiertos este proceso.
fn cogidos(carpeta: &Path) -> usize {
    use std::os::unix::ffi::OsStrExt as _;
    (0..4_096)
        .filter(|&fd| {
            let mut ruta = [0_u8; libc::PATH_MAX as usize];
            // SAFETY: `F_GETPATH` escribe como mucho `PATH_MAX` bytes, que son los que hay, y falla si `fd` no está abierto.
            let bien = unsafe { libc::fcntl(fd, libc::F_GETPATH, ruta.as_mut_ptr()) } == 0;
            let ruta = ruta.split(|b| *b == 0).next().unwrap_or_default();
            bien && Path::new(std::ffi::OsStr::from_bytes(ruta)).starts_with(carpeta)
        })
        .count()
}

/// macOS no deja expulsar un disco con un archivo abierto, y el motor los dejaba así también en pausa.
#[tokio::test]
async fn lo_que_nadie_usa_no_retiene_su_disco() {
    let o = Obra::nueva("cogido", librqbit::TorrentFormat::V1).await;
    let suya = o.base.join("bajadas").canonicalize().expect("carpeta");
    let cerrar = |ahora| {
        librqbit::storage::filesystem::close_idle_files(|r| de_esa(r, &o.base, &suya), ahora);
    };
    assert_eq!(cogidos(&suya), 5, "recién comprobados siguen abiertos");
    // Los que se acaban de usar se perdonan una vez.
    cerrar(false);
    cerrar(false);
    assert_eq!(cogidos(&suya), 0, "nadie los usa");
    // Se abren otra vez al hacer falta, y al pausar se cierran sin esperar.
    o.motor.pausar(&o.hash).await.expect("pausar");
    o.motor.retomar(&o.hash).await.expect("retomar");
    o.completa().await;
    let handle = o.motor.torrent(&o.hash).expect("torrent");
    let mut leido = Vec::new();
    let mut lector = handle.stream(o.indice(2)).await.expect("abrir");
    lector.read_to_end(&mut leido).await.expect("leer");
    assert!(leido == o.datos[2], "lo mismo que había");
    drop(lector);
    assert!(cogidos(&suya) > 0, "se ha vuelto a abrir");
    cerrar(true);
    assert_eq!(cogidos(&suya), 0);
    o.motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&o.base);
}

fn de_esa(ruta: &Path, base: &Path, suya: &Path) -> bool {
    ruta.starts_with(base) || ruta.starts_with(suya)
}

/// Se movieron en el Finder y la persona dice dónde están. Ni se bajan otra vez ni se escribe donde no es.
#[tokio::test]
async fn se_sigue_desde_la_carpeta_a_la_que_se_movieron() {
    for formato in [librqbit::TorrentFormat::V1, librqbit::TorrentFormat::V2] {
        let mut o = Obra::nueva("senalar", formato).await;
        let vieja = o.motor.carpeta_de(&o.hash).expect("carpeta");
        let otra = o.base.join("otra");
        std::fs::create_dir_all(&otra).expect("otra");
        let no = o
            .motor
            .usar_carpeta(&o.hash, &otra, true, false, &SinApuntes)
            .await;
        assert!(no.expect_err("vacía").to_string().contains("no están"));

        std::fs::rename(&vieja, otra.join("Obra")).expect("mover");
        // Uno que mide lo mismo y es otra cosa.
        let suyo = otra.join("Obra").join(&o.nombres[3]);
        let bueno = std::fs::read(&suyo).expect("leer");
        std::fs::write(&suyo, vec![7; bueno.len()]).expect("cambiar");
        let no = o
            .motor
            .usar_carpeta(&o.hash, &otra, true, false, &SinApuntes)
            .await;
        assert!(no.is_err(), "{formato:?}");
        assert_eq!(
            std::fs::read(&suyo).expect("leer"),
            vec![7; bueno.len()],
            "no se ha escrito nada"
        );
        assert_eq!(o.motor.carpeta_de(&o.hash), Some(vieja.clone()));
        assert!(o.motor.torrent(&o.hash).expect("sigue").is_paused());

        std::fs::write(&suyo, &bueno).expect("reponer");
        // Falta uno: se dice cuántos.
        let aparte = o.base.join("aparte");
        std::fs::rename(&suyo, &aparte).expect("apartar");
        let no = o
            .motor
            .usar_carpeta(&o.hash, &otra, true, false, &SinApuntes)
            .await;
        assert!(no.expect_err("falta").to_string().contains("faltan 1 de"));
        std::fs::rename(&aparte, &suyo).expect("devolver");

        // Vale la que la contiene, y ella misma.
        let queda = o
            .motor
            .usar_carpeta(&o.hash, &otra, true, false, &SinApuntes)
            .await;
        let queda = queda.expect("están todos");
        assert_eq!(queda, otra.canonicalize().expect("ruta").join("Obra"));
        o.motor.retomar(&o.hash).await.expect("seguir");
        o.completa().await;
        // También al volver a abrir.
        o.reabrir().await;
        assert_eq!(o.motor.carpeta_de(&o.hash), Some(queda));
        o.motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&o.base);
    }
}

/// Al volver a abrir, sin nadie a quien preguntar, se sigue con quien se estaba.
#[tokio::test]
async fn se_vuelve_a_llamar_a_quien_lo_daba() {
    let base = carpeta_prueba("misma-gente");
    let _ = std::fs::remove_dir_all(&base);
    let origen = base.join("origen/Obra");
    std::fs::create_dir_all(&origen).expect("carpeta");
    std::fs::write(origen.join("b.mkv"), datos_de("video", 9_000_000)).expect("b");
    let bytes = crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
    let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
        .await
        .expect("emisor");
    let hash = emisor
        .agregar_bytes_en(bytes.clone(), Some(&origen), true, None)
        .await
        .expect("alta");
    esperar("tenerlo entero", || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let lento = |bps| LimitesTorrent {
        bajada: None,
        subida: NonZeroU32::new(bps),
    };
    emisor.limitar(&hash, lento(1_000_000)).expect("frenar");
    let quien = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
    let abrir = || RqbitEngine::persistente(base.join("bajadas"), base.join("sesion"));
    let motor = abrir().await.expect("motor");
    motor
        .agregar_bytes_en(bytes, None, false, Some(vec![quien]))
        .await
        .expect("alta");
    esperar("que lo dé", || {
        motor.listar()[0].progreso > 5.0 && motor.a_quien_llamar(&hash) == [quien]
    })
    .await;
    // Quien ha llamado él no dejó dónde llamarle.
    assert!(emisor.a_quien_llamar(&hash).is_empty());
    motor.cerrar().await;
    drop(motor);

    emisor.limitar(&hash, lento(0)).expect("soltar");
    let motor = abrir().await.expect("otra vez");
    esperar("que se le pueda llamar", || motor.llamar_a(&hash, &[quien])).await;
    esperar("acabar", || {
        motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    motor.session().stop().await;
    emisor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// La ficha enseñaba lo que había dado cada persona como si fuera a lo que iba.
#[tokio::test]
async fn de_cada_persona_se_dice_a_cuanto_va_y_no_lo_que_lleva() {
    const TOPE: u32 = 1_000_000;
    let base = carpeta_prueba("ritmo-de-cada-uno");
    let _ = std::fs::remove_dir_all(&base);
    let origen = base.join("origen/Obra");
    std::fs::create_dir_all(&origen).expect("carpeta");
    std::fs::write(origen.join("b.mkv"), datos_de("video", 24_000_000)).expect("b");
    let bytes = crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
    let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
        .await
        .expect("emisor");
    let hash = emisor
        .agregar_bytes_en(bytes.clone(), Some(&origen), true, None)
        .await
        .expect("alta");
    esperar("tenerlo entero", || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let lento = LimitesTorrent {
        bajada: None,
        subida: NonZeroU32::new(TOPE),
    };
    emisor.limitar(&hash, lento).expect("frenar");
    let motor = RqbitEngine::persistente(base.join("bajadas"), base.join("sesion"))
        .await
        .expect("motor");
    let quien = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
    motor
        .agregar_bytes_en(bytes, None, false, Some(vec![quien]))
        .await
        .expect("alta");
    let suyo = |motor: &RqbitEngine| {
        let pares = motor.detalle(&hash).expect("detalle").pares;
        pares.into_iter().max_by_key(|p| p.bajado.max(p.subido))
    };
    // Con cinco megas ya no se confunde el total con la velocidad.
    esperar_hasta("que haya dado cinco megas", 30, || {
        suyo(&motor).is_some_and(|p| p.bajado > Some(5_000_000))
    })
    .await;
    // El mismo rato por los dos lados: quien lo da también lo ve.
    suyo(&emisor);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let (da, recibe) = (suyo(&motor).expect("par"), suyo(&emisor).expect("par"));
    for (va, lleva) in [(da.bajada, da.bajado), (recibe.subida, recibe.subido)] {
        let (va, lleva) = (va.expect("ya se sabe"), lleva.expect("se cuenta"));
        assert!(
            va > 0 && va < u64::from(TOPE) * 5 / 2 && lleva > 5_000_000,
            "va a {va} y lleva {lleva}"
        );
    }
    motor.session().stop().await;
    emisor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Un torrent de cinco archivos en su carpeta: en v1, la primera pieza lleva tres y el grande
/// comparte las de sus dos extremos.
struct Obra {
    base: PathBuf,
    motor: RqbitEngine,
    bytes: Vec<u8>,
    hash: String,
    nombres: Vec<String>,
    datos: Vec<Vec<u8>>,
}

impl Obra {
    const PIEZA: usize = 16_384;

    async fn nueva(caso: &str, formato: librqbit::TorrentFormat) -> Self {
        let base = carpeta_prueba(&format!("un-archivo-{caso}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let carpeta = base.join("origen/Obra");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let miden = [5_000, 6_000, 400_000, 150_000, 40_000];
        let mut datos = Vec::new();
        for (i, mide) in miden.into_iter().enumerate() {
            // Con el número del proceso: así se reconoce en la Papelera lo que mandó esta prueba.
            let nombre = format!("{i}-undaload-prueba-{caso}-{}.bin", std::process::id());
            datos.push(datos_de(&nombre, mide));
            std::fs::write(carpeta.join(nombre), &datos[i]).expect("archivo");
        }
        let torrent = librqbit::create_torrent(
            &carpeta,
            librqbit::CreateTorrentOptions {
                piece_length: Some(Self::PIEZA as u32),
                format: formato,
                ..librqbit::CreateTorrentOptions::default()
            },
            &librqbit::spawn_utils::BlockingSpawner::new(1),
        )
        .await
        .expect("crear");
        let bytes = torrent.as_bytes().expect("bytes").to_vec();
        let mut obra = Self {
            motor: Self::abrir(&base).await,
            hash: torrent.info_hash().as_string(),
            bytes,
            nombres: Vec::new(),
            datos,
            base,
        };
        let destino = obra.base.join("bajadas");
        std::fs::create_dir_all(&destino).expect("bajadas");
        std::fs::rename(&carpeta, destino.join("Obra")).expect("como bajado");
        obra.motor
            .agregar_bytes_eligiendo(
                obra.bytes.clone(),
                Some(&destino.join("Obra")),
                true,
                None,
                false,
                None,
            )
            .await
            .expect("alta");
        obra.completa().await;
        let archivos = obra.motor.detalle(&obra.hash).expect("detalle").archivos;
        obra.nombres = archivos
            .iter()
            .map(|a| a.ruta.to_string_lossy().into_owned())
            .collect();
        obra
    }

    async fn abrir(base: &Path) -> RqbitEngine {
        RqbitEngine::persistente(base.join("bajadas"), base.join("sesion"))
            .await
            .expect("motor")
    }

    async fn completa(&self) {
        esperar("comprobar", || {
            self.motor.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
    }

    async fn reabrir(&mut self) {
        self.motor.session().stop().await;
        self.motor = Self::abrir(&self.base).await;
        self.completa().await;
    }

    /// Índice en el torrent del archivo que se creó en ese orden.
    fn indice(&self, orden: usize) -> usize {
        let archivos = self.motor.detalle(&self.hash).expect("detalle").archivos;
        let suyo = |a: &&Archivo| a.ruta.to_string_lossy().starts_with(&format!("{orden}-"));
        archivos.iter().find(suyo).expect("está").indice
    }

    fn ruta(&self, orden: usize) -> PathBuf {
        let carpeta = self.motor.torrent(&self.hash).expect("torrent");
        carpeta.output_folder().join(&self.nombres[orden])
    }

    async fn quitar(&self, orden: usize) {
        let quitado = self.indice(orden);
        let archivos = self.motor.detalle(&self.hash).expect("detalle").archivos;
        let quedan: Vec<usize> = archivos
            .iter()
            .filter(|a| a.elegido && a.indice != quitado)
            .map(|a| a.indice)
            .collect();
        self.motor
            .elegir_archivos(&self.hash, &quedan)
            .await
            .expect("elegir");
        self.motor
            .quitar_archivo(&self.hash, quitado)
            .await
            .expect("quitar");
        self.a_la_basura(orden);
    }

    /// Comprueba que el original está en la Papelera entero y lo borra: es de esta prueba.
    fn a_la_basura(&self, orden: usize) {
        let ruta = crate::salud::basura::papelera().join(&self.nombres[orden]);
        assert!(
            std::fs::read(&ruta).expect("en la Papelera") == self.datos[orden],
            "el original llega entero"
        );
        std::fs::remove_file(ruta).expect("limpiar");
    }

    /// Otro motor, que no tiene nada, baja `ordenes` solo de este y recibe lo mismo.
    async fn se_comparte(&self, ordenes: &[usize], cuando: &str) {
        let destino = self.base.join("otro");
        let _ = std::fs::remove_dir_all(&destino);
        std::fs::create_dir_all(&destino).expect("destino");
        let otro = RqbitEngine::nueva_con_opciones(&destino, opciones_local_aislada())
            .await
            .expect("otro");
        let puerto = self.motor.puerto_escucha().expect("puerto");
        let alta = AddTorrentOptions {
            only_files: Some(ordenes.iter().map(|o| self.indice(*o)).collect()),
            initial_peers: Some(vec![SocketAddr::from(([127, 0, 0, 1], puerto))]),
            output_folder: Some(destino.to_string_lossy().into_owned()),
            overwrite: true,
            ..AddTorrentOptions::default()
        };
        otro.session()
            .add_torrent(AddTorrent::from_bytes(self.bytes.clone()), Some(alta))
            .await
            .expect("alta en el otro");
        esperar(&format!("{cuando}: que lo baje otro"), || {
            otro.listar()[0].estado == EstadoDescarga::Completada
        })
        .await;
        for o in ordenes {
            let recibido = std::fs::read(destino.join(&self.nombres[*o])).expect("recibido");
            assert!(
                recibido == self.datos[*o],
                "{cuando}: el archivo {o} llega igual"
            );
        }
        otro.session().stop().await;
    }

    fn solo_queda_el_resto(&self, orden: usize, cuando: &str) {
        use std::os::unix::fs::MetadataExt;
        let m = self.ruta(orden).symlink_metadata().expect("resto");
        assert!(crate::restos::es_resto(&m), "{cuando}: oculto y con huecos");
        assert!(
            m.blocks() * 512 <= 4 * Self::PIEZA as u64,
            "{cuando}: ocupa {}",
            m.blocks() * 512
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn quitar_un_archivo_no_estropea_los_demas_ni_lo_que_se_comparte() {
    use librqbit::TorrentFormat::{Hybrid, V1, V2};
    tokio::join!(quitar_en(V1), quitar_en(V2), quitar_en(Hybrid));
}

async fn quitar_en(formato: librqbit::TorrentFormat) {
    let mut o = Obra::nueva(&format!("{formato:?}"), formato).await;
    let quedan = [0, 1, 3, 4];
    let en_v1 = formato == librqbit::TorrentFormat::V1;
    let recuperable = |o: &Obra, orden: usize| {
        let archivos = o.motor.detalle(&o.hash).expect("detalle").archivos;
        let indice = o.indice(orden);
        archivos
            .iter()
            .find(|a| a.indice == indice)
            .expect("está")
            .recuperable
    };
    // En v2 e híbridos cada archivo empieza pieza; en v1 los extremos hacen falta a otros.
    let grande = recuperable(&o, 2).expect("se puede");
    assert_eq!(grande == 400_000, !en_v1, "{formato:?}: {grande}");
    assert!(grande > 400_000 - 2 * Obra::PIEZA as u64);
    assert_eq!(recuperable(&o, 1), Some(if en_v1 { 0 } else { 6_000 }));

    // Algo de la persona con el nombre que se usaba de paso.
    let corto: String = o.nombres[2].chars().take(40).collect();
    let ajeno = o
        .ruta(2)
        .with_file_name(format!(".{corto}.{}.resto", o.indice(2)));
    std::fs::write(&ajeno, "de la persona").expect("ajeno");

    o.quitar(2).await;
    assert_eq!(
        std::fs::read(&ajeno).expect("sigue"),
        b"de la persona",
        "no se toca lo que no es suyo"
    );
    std::fs::remove_file(&ajeno).expect("ajeno");
    assert_eq!(recuperable(&o, 2), None, "ya está quitado");
    o.solo_queda_el_resto(2, "recién quitado");
    o.completa().await;
    o.se_comparte(&quedan, "recién quitado").await;

    o.reabrir().await;
    o.solo_queda_el_resto(2, "al reabrir");
    o.se_comparte(&quedan, "al reabrir").await;

    o.motor
        .comprobar_datos(&o.hash, &SinApuntes)
        .await
        .expect("comprobar");
    assert!(
        o.motor
            .esperar_comprobacion(&o.hash)
            .await
            .expect("comprobado")
    );
    o.solo_queda_el_resto(2, "comprobado");
    o.se_comparte(&quedan, "comprobado").await;

    let otra = o.base.join("otra carpeta");
    std::fs::create_dir_all(&otra).expect("otra");
    o.motor
        .mover(&o.hash, &otra, &SinApuntes, None)
        .await
        .expect("mover");
    o.completa().await;
    assert!(
        o.ruta(2)
            .starts_with(std::fs::canonicalize(&otra).expect("otra"))
    );
    o.solo_queda_el_resto(2, "movido");
    o.se_comparte(&quedan, "movido").await;

    // Un vecino también se puede quitar: lo que solo necesitaba él se va.
    o.quitar(3).await;
    o.solo_queda_el_resto(3, "el vecino");
    o.se_comparte(&[0, 1, 4], "sin el vecino").await;

    // Marcados otra vez, bajan de quien los tenga entero y se vuelven a ver.
    let entero = o.base.join("entero");
    std::fs::create_dir_all(&entero).expect("entero");
    for (nombre, datos) in o.nombres.iter().zip(&o.datos) {
        std::fs::write(entero.join(nombre), datos).expect("entero");
    }
    let dueno = RqbitEngine::nueva_con_opciones(&entero, opciones_local_aislada())
        .await
        .expect("dueño");
    let puerto = o.motor.puerto_escucha().expect("puerto");
    let alta = AddTorrentOptions {
        initial_peers: Some(vec![SocketAddr::from(([127, 0, 0, 1], puerto))]),
        output_folder: Some(entero.to_string_lossy().into_owned()),
        overwrite: true,
        ..AddTorrentOptions::default()
    };
    let todos: Vec<usize> = (0..5).map(|i| o.indice(i)).collect();
    o.motor
        .elegir_archivos(&o.hash, &todos)
        .await
        .expect("marcar");
    dueno
        .session()
        .add_torrent(AddTorrent::from_bytes(o.bytes.clone()), Some(alta))
        .await
        .expect("alta del dueño");
    esperar("bajarlos otra vez", || {
        o.motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    for (i, datos) in o.datos.iter().enumerate() {
        let ruta = o.ruta(i);
        assert!(
            std::fs::read(&ruta).expect("leer") == *datos,
            "el {i} vuelve entero"
        );
        assert!(
            !crate::restos::es_resto(&ruta.metadata().expect("m")),
            "y se ve"
        );
    }
    dueno.session().stop().await;
    o.motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&o.base);
}

/// Entre discos se copia y se comprueba: lo quitado sigue quitado y los demás se siguen sirviendo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "monta una imagen de disco con hdiutil"]
async fn en_vivo_mover_a_otro_disco_con_un_archivo_quitado() {
    let o = Obra::nueva("otro-disco", librqbit::TorrentFormat::V1).await;
    o.quitar(2).await;
    {
        let disco = crate::manager::pruebas::Disco::montar(&o.base);
        o.motor
            .mover(&o.hash, &disco.0, &SinApuntes, None)
            .await
            .expect("mover");
        o.completa().await;
        assert!(
            o.ruta(2)
                .starts_with(std::fs::canonicalize(&disco.0).expect("disco"))
        );
        o.se_comparte(&[0, 1, 3, 4], "en otro disco").await;
        let detalle = o.motor.detalle(&o.hash).expect("detalle");
        let indice = o.indice(2);
        let quitado = detalle.archivos.iter().find(|a| a.indice == indice);
        assert!(!quitado.expect("está").elegido);
        o.motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&o.base);
}

/// Lo que se añade mientras un torrent arranca se anuncia en cuanto está en marcha, sin tener que
/// pararlo a mano.
#[tokio::test(flavor = "multi_thread")]
async fn un_rastreador_anadido_al_arrancar_recibe_el_anuncio() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("rastreador");
    let puerto = escucha.local_addr().expect("puerto").port();
    let (llega, mut anuncios) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = escucha.accept().await {
            let _ = s.read(&mut [0; 4096]).await;
            let vacia = "HTTP/1.1 200 OK\r\nContent-Length: 27\r\n\r\nd8:intervali900e5:peers0:e";
            let _ = s.write_all(vacia.as_bytes()).await;
            let _ = llega.send(());
        }
    });
    let base = carpeta_prueba("rastreador-al-arrancar");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    // Grande para que comprobarlo dure lo bastante como para llegar a tiempo.
    std::fs::write(base.join("dato.bin"), vec![3; 96 << 20]).expect("dato");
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
    assert!(
        motor.torrent(&id).expect("torrent").live().is_none(),
        "todavía está comprobando"
    );
    let anadido = [format!("http://127.0.0.1:{puerto}/announce")];
    assert_eq!(
        motor
            .anadir_rastreadores(&id, &anadido)
            .await
            .expect("añade"),
        1
    );
    tokio::time::timeout(Duration::from_secs(40), anuncios.recv())
        .await
        .expect("el rastreador nuevo recibe el anuncio")
        .expect("canal");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Repite la prueba en otro proceso con lo que macOS deja abrir a una app; `true` si ya se está en él.
fn con_los_archivos_de_una_app(prueba: &str) -> bool {
    const EN_EL_OTRO: &str = "UNDALOAD_POCOS_ARCHIVOS";
    if std::env::var_os(EN_EL_OTRO).is_some() {
        return true;
    }
    let salida = std::process::Command::new("/bin/sh")
        .args(["-c", "ulimit -Sn 256 && exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().expect("esta prueba"))
        .args(["--exact", &format!("rqbit::pruebas::{prueba}")])
        .args(["--nocapture", "--include-ignored"])
        .env(EN_EL_OTRO, "1")
        .output()
        .expect("lanzar");
    let dicho = String::from_utf8_lossy(&salida.stdout) + String::from_utf8_lossy(&salida.stderr);
    assert!(
        salida.status.success() && dicho.contains("1 passed"),
        "{dicho}"
    );
    false
}

/// Un router que se corta: deja pasar `cuanto` de cada conexión, la tira y tarda un segundo en volver.
async fn enlace_con_cortes(
    hasta: SocketAddr,
    cuanto: u64,
) -> (SocketAddr, Arc<std::sync::atomic::AtomicUsize>) {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("escucha");
    let puerto = escucha.local_addr().expect("puerto");
    let cortes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cuenta = cortes.clone();
    tokio::spawn(async move {
        let mut vuelve = tokio::time::Instant::now();
        while let Ok((mut cerca, _)) = escucha.accept().await {
            if tokio::time::Instant::now() < vuelve {
                continue;
            }
            let mut lejos = tokio::net::TcpStream::connect(hasta).await.expect("lejos");
            let (mut de_cerca, mut a_cerca) = cerca.split();
            let (de_lejos, mut a_lejos) = lejos.split();
            let mut de_lejos = tokio::io::AsyncReadExt::take(de_lejos, cuanto);
            tokio::select! {
                pasado = tokio::io::copy(&mut de_lejos, &mut a_cerca) => {
                    if pasado.is_ok_and(|n| n == cuanto) {
                        cuenta.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                _ = tokio::io::copy(&mut de_cerca, &mut a_lejos) => {}
            }
            vuelve = tokio::time::Instant::now() + Duration::from_secs(1);
        }
    });
    (puerto, cortes)
}

/// Con una sola persona, esperar 10 o 20 s a volver a llamarla tras cada corte lo paraba todo.
#[tokio::test]
async fn tras_un_corte_se_vuelve_enseguida_con_quien_iba_dando() {
    let base = carpeta_prueba("cortes");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let origen = base.join("obra.bin");
    std::fs::write(&origen, datos_de("cortes", 8 << 20)).expect("origen");
    let bytes = crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
    let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
        .await
        .expect("emisor");
    emisor
        .agregar_bytes_en(bytes.clone(), Some(&base), true, None)
        .await
        .expect("compartir");
    esperar("tenerlo entero", || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let suyo = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
    let (enlace, cortes) = enlace_con_cortes(suyo, 7 << 19).await;
    let motor = RqbitEngine::nueva_con_opciones(base.join("bajadas"), opciones_local_aislada())
        .await
        .expect("motor");
    motor
        .agregar_bytes_en(bytes, None, false, Some(vec![enlace]))
        .await
        .expect("alta");
    esperar_hasta("bajarlo pese a los cortes", 15, || {
        motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    assert!(cortes.load(std::sync::atomic::Ordering::SeqCst) >= 2);
    motor.session().stop().await;
    emisor.session().stop().await;
    assert_eq!(
        sha256_archivo(&base.join("bajadas/obra.bin")),
        sha256_archivo(&origen)
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Con trozos de un mega, el corte puede llegar antes de tener entero el primero. Quien lo estaba mandando esperaba 10 s o
/// más, como quien no ha dado nada nunca.
#[tokio::test]
async fn si_el_corte_llega_antes_del_primer_trozo_tambien_se_vuelve_enseguida() {
    let base = carpeta_prueba("corte-temprano");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let origen = base.join("obra.bin");
    std::fs::write(&origen, datos_de("corte-temprano", 4 << 20)).expect("origen");
    let creado = librqbit::create_torrent(
        &origen,
        librqbit::CreateTorrentOptions {
            piece_length: Some(1 << 20),
            ..librqbit::CreateTorrentOptions::default()
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("crear");
    let bytes = creado.as_bytes().expect("bytes").to_vec();
    let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
        .await
        .expect("emisor");
    emisor
        .agregar_bytes_en(bytes.clone(), Some(&base), true, None)
        .await
        .expect("compartir");
    esperar("tenerlo entero", || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let suyo = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));

    // Corta la primera conexión con 200 KB pasados; las demás van enteras. Dice cuánto tarda en volver a llamar.
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("escucha");
    let enlace = escucha.local_addr().expect("puerto");
    let (dice, vuelta) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let mut dice = Some(dice);
        let mut corte: Option<tokio::time::Instant> = None;
        while let Ok((mut cerca, _)) = escucha.accept().await {
            if let Some(corte) = corte
                && let Some(dice) = dice.take()
            {
                let _ = dice.send(tokio::time::Instant::now().duration_since(corte));
            }
            let mut lejos = tokio::net::TcpStream::connect(suyo).await.expect("lejos");
            if corte.is_some() {
                tokio::spawn(async move {
                    let _ = tokio::io::copy_bidirectional(&mut cerca, &mut lejos).await;
                });
                continue;
            }
            let (mut de_cerca, mut a_cerca) = cerca.split();
            let (de_lejos, mut a_lejos) = lejos.split();
            let mut de_lejos = tokio::io::AsyncReadExt::take(de_lejos, 200 << 10);
            let pasado = tokio::select! {
                pasado = tokio::io::copy(&mut de_lejos, &mut a_cerca) => pasado.unwrap_or(0),
                _ = tokio::io::copy(&mut de_cerca, &mut a_lejos) => 0,
            };
            if pasado == 200 << 10 {
                corte = Some(tokio::time::Instant::now());
            }
        }
    });
    let motor = RqbitEngine::nueva_con_opciones(base.join("bajadas"), opciones_local_aislada())
        .await
        .expect("motor");
    motor
        .agregar_bytes_en(bytes, None, false, Some(vec![enlace]))
        .await
        .expect("alta");
    let tarda = tokio::time::timeout(Duration::from_secs(40), vuelta)
        .await
        .expect("vuelve a llamar")
        .expect("hubo un corte");
    assert!(tarda < Duration::from_secs(8), "ha tardado {tarda:?}");
    esperar_hasta("bajarlo", 40, || {
        motor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    motor.session().stop().await;
    emisor.session().stop().await;
    assert_eq!(
        sha256_archivo(&base.join("bajadas/obra.bin")),
        sha256_archivo(&origen)
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Baja un torrent de tantos archivos, cada uno en su sitio y con lo suyo dentro.
async fn bajar_de_muchos_archivos(cuantos: usize) {
    let base = carpeta_prueba(&format!("muchos-{cuantos}"));
    let _ = std::fs::remove_dir_all(&base);
    let origen = base.join("origen/Obra");
    let nombre = |i: usize| format!("{:03}/{i}.txt", i / 200);
    let dentro = |i: usize| format!("archivo {i} ").repeat(i % 9 + 1);
    for i in 0..cuantos {
        let ruta = origen.join(nombre(i));
        if i % 200 == 0 {
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        }
        std::fs::write(ruta, dentro(i)).expect("origen");
    }
    let bytes = crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
    let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
        .await
        .expect("emisor");
    emisor
        .agregar_bytes_en(bytes.clone(), Some(&origen), true, None)
        .await
        .expect("compartir");
    esperar_hasta("tenerlo entero", 120, || {
        emisor.listar()[0].estado == EstadoDescarga::Completada
    })
    .await;
    let motor = RqbitEngine::nueva_con_opciones(base.join("bajadas"), opciones_local_aislada())
        .await
        .expect("motor");
    let puerto = emisor.puerto_escucha().expect("puerto");
    motor
        .agregar_bytes_en(
            bytes,
            None,
            false,
            Some(vec![SocketAddr::from(([127, 0, 0, 1], puerto))]),
        )
        .await
        .expect("alta");
    esperar_hasta("bajarlo", 120, || {
        let t = &motor.listar()[0];
        assert_ne!(t.estado, EstadoDescarga::Error, "se ha parado");
        t.estado == EstadoDescarga::Completada
    })
    .await;
    motor.session().stop().await;
    emisor.session().stop().await;
    for i in 0..cuantos {
        let ruta = base.join("bajadas/Obra").join(nombre(i));
        assert_eq!(std::fs::read_to_string(ruta).expect("bajado"), dentro(i));
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn un_torrent_de_tres_mil_archivos_se_baja_con_los_que_macos_deja_abrir() {
    if con_los_archivos_de_una_app(
        "un_torrent_de_tres_mil_archivos_se_baja_con_los_que_macos_deja_abrir",
    ) {
        bajar_de_muchos_archivos(3_000).await;
    }
}

#[tokio::test]
async fn un_torrent_de_veinte_mil_archivos_tambien() {
    if con_los_archivos_de_una_app("un_torrent_de_veinte_mil_archivos_tambien") {
        bajar_de_muchos_archivos(20_000).await;
    }
}

/// El número de cada archivo es el del torrent, por muchos que traiga y aunque lleve relleno entre uno y otro.
#[tokio::test]
async fn de_una_ruta_se_sabe_que_archivo_es() {
    use librqbit::TorrentFormat;
    for (caso, formato, cuantos) in [
        ("v1", TorrentFormat::V1, 2_002),
        ("hibrido", TorrentFormat::Hybrid, 4),
    ] {
        let base = carpeta_prueba(&format!("puesto-{caso}"));
        let _ = std::fs::remove_dir_all(&base);
        let origen = base.join("origen/Obra");
        std::fs::create_dir_all(&origen).expect("carpeta");
        for i in 0..cuantos {
            std::fs::write(origen.join(format!("{i:04}.mp4")), format!("{i}")).expect("origen");
        }
        let bytes = crate::importar::ejemplo::torrent_de(&origen, formato).await;
        let motor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
            .await
            .expect("motor");
        let hash = motor
            .agregar_bytes_en(bytes, Some(&origen), true, None)
            .await
            .expect("alta");
        let archivos = motor.detalle(&hash).expect("detalle").archivos;
        assert_eq!(archivos.len(), cuantos);
        for a in &archivos {
            let ruta = motor.donde_esta(&hash, a.indice).expect("está");
            assert_eq!(motor.puesto_de(&hash, &ruta), Some(a.indice), "{ruta:?}");
        }
        let ultimo = archivos.iter().map(|a| a.indice).max().expect("hay");
        // El híbrido lleva relleno, que también cuenta.
        assert!(
            ultimo >= if caso == "v1" { 2_001 } else { cuantos },
            "{ultimo}"
        );
        for ajena in [origen.join("otro.mp4"), base.join("0001.mp4")] {
            assert_eq!(motor.puesto_de(&hash, &ajena), None);
        }
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Con una interfaz elegida todo sale por ella: anuncios, nombres, DHT y semillas web. Lo mira
/// `scripts/banco/fugas.c`, que apunta cada conexión y cada consulta de este proceso y a qué interfaz está
/// atado su socket. La interfaz es `lo0` y las direcciones, de las reservadas para ejemplos: no sale nada
/// de este Mac.
#[tokio::test]
#[ignore = "lo usa scripts/banco/fugas.sh"]
async fn con_una_interfaz_nada_sale_por_otra() {
    let apuntes = PathBuf::from(std::env::var("UNDALOAD_FUGAS").expect("UNDALOAD_FUGAS"));
    let desde = || std::fs::read_to_string(&apuntes).unwrap_or_default();
    // Primero, que de verdad se ven: un nombre preguntado a macOS y un envío sin atar.
    let _ = tokio::net::lookup_host("localhost:9").await;
    let suelto = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("udp");
    suelto.send_to(b"x", "127.0.0.1:9").await.expect("enviar");
    let control = desde();
    assert!(control.contains("SIN-ATAR dns localhost"), "{control}");
    assert!(control.contains("SIN-ATAR sendto 127.0.0.1 9"), "{control}");

    let base = carpeta_prueba("fugas");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(base.join("dato.bin"), vec![3; 40_000]).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&base.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let red = OpcionesRed {
        interfaz: Some("lo0".to_owned()),
        ..OpcionesRed::default()
    };
    let motor = RqbitEngine::nueva_con_red(base.join("bajadas"), red)
        .await
        .expect("motor");
    let lista = [
        "http://203.0.113.7/announce",
        "https://203.0.113.7/announce",
        "udp://203.0.113.7:6969/announce",
        "http://rastreador.example/announce",
        "https://rastreador.example/announce",
        "udp://rastreador.example:6969/announce",
    ]
    .map(str::to_owned);
    let publico = crate::bencode::con_rastreadores(&torrent, &lista).expect("rastreadores");
    // El mismo, privado: es otro torrent.
    let texto = b"12:piece length";
    let i = publico
        .windows(texto.len())
        .position(|v| v == texto)
        .expect("info");
    let fin = publico[i..]
        .windows(2)
        .position(|v| v == b"ee")
        .expect("fin de info")
        + i;
    let mut privado = publico.clone();
    privado.splice(fin..fin, b"7:privatei1e".iter().copied());
    assert!(crate::bencode::es_privado(&privado));
    let mut ids = Vec::new();
    for bytes in [publico, privado] {
        let id = motor.agregar_bytes_en(bytes, None, false, None).await;
        ids.push(id.expect("alta"));
    }
    let magnet = format!(
        "magnet:?xt=urn:btih:{}&tr=udp%3A%2F%2Frastreador.example%3A6969&tr=http%3A%2F%2F203.0.113.7%2Fa\
         &ws=https%3A%2F%2Fsemilla.example%2F",
        "ab".repeat(20)
    );
    let _ = tokio::time::timeout(Duration::from_secs(12), motor.metadatos(&magnet)).await;
    // Y a quien le presenten, también por ella.
    let mut falso = presentaciones::Falso::por_utp(&motor, &ids[0], true, Some("lo0")).await;
    let otro = SocketAddr::from(([203, 0, 113, 9], 51_413));
    falso.presenta(otro).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    motor.session().stop().await;
    let visto = desde()[control.len()..].to_owned();
    let sueltas: Vec<&str> = visto
        .lines()
        .filter(|l| l.starts_with("SIN-ATAR"))
        .collect();
    assert!(sueltas.is_empty(), "salen por donde quieren: {sueltas:#?}");
    // Y no porque no se haya intentado.
    for intento in [
        "connect 203.0.113.7 80",
        "connect 203.0.113.7 443",
        " 203.0.113.7 6969",
        " 1.1.1.1 53",
        "sendto 203.0.113.9 51413",
    ] {
        assert!(
            visto
                .lines()
                .any(|l| l.starts_with("lo0 ") && l.contains(intento)),
            "falta «{intento}»:\n{visto}"
        );
    }
    println!("{} salidas, todas por la interfaz", visto.lines().count());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn la_app_pide_poder_abrir_mas_archivos() {
    let deja = || {
        let salida = std::process::Command::new("/bin/sh")
            .args(["-c", "ulimit -Sn"])
            .output()
            .expect("ulimit");
        String::from_utf8_lossy(&salida.stdout).trim().to_owned()
    };
    if con_los_archivos_de_una_app("la_app_pide_poder_abrir_mas_archivos") {
        assert_eq!(deja(), "256");
        ampliar_archivos();
        // Lo hereda quien se lance después, y con eso se ve.
        let ahora = deja();
        assert!(
            ahora == "unlimited" || ahora.parse::<u64>().expect("número") >= 8_192,
            "{ahora}"
        );
    }
}

/// Con una VPN los rastreadores sí se usan, por ella. Al elegir otra red dejan de saber de este Mac por la
/// de antes, sin un último anuncio de despedida.
#[tokio::test(flavor = "multi_thread")]
async fn al_cortar_no_se_anuncia_nada_mas_a_los_rastreadores() {
    use crate::detalle::EstadoRastreador;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let base = carpeta_prueba("rastreadores-corte");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    let veces = Arc::new(AtomicUsize::new(0));
    let cuenta = veces.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = escucha.accept().await {
            cuenta.fetch_add(1, Ordering::SeqCst);
            let _ = s.read(&mut [0; 4096]).await;
            let cuerpo = "d8:intervali1e5:peers0:e";
            let _ = s
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                )
                .await;
        }
    });
    let origen = base.join("dato.bin");
    std::fs::write(&origen, vec![3; 40_000]).expect("dato");
    let torrent = crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
    let suyo = [format!("http://127.0.0.1:{puerto}/announce")];
    let torrent = crate::bencode::con_rastreadores(&torrent, &suyo).expect("rastreadores");
    let mut motor = RqbitEngine::nueva_con_opciones(
        base.join("bajada"),
        SessionOptions {
            disable_trackers: false,
            bind_device_name: Some("lo0".to_owned()),
            ..opciones_local_aislada()
        },
    )
    .await
    .expect("motor");
    // Como cuando la app abre la sesión por una VPN.
    motor.adaptador = Some(Adaptador::actual("lo0").expect("lo0"));
    let id = motor
        .agregar_bytes_en(torrent, None, false, None)
        .await
        .expect("alta");
    let limite = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let visto = motor.detalle(&id).expect("detalle").rastreadores;
        if visto.iter().any(|r| r.estado == EstadoRastreador::Responde) {
            break;
        }
        assert!(tokio::time::Instant::now() < limite, "{visto:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    motor.cortar();
    let antes = veces.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(veces.load(Ordering::SeqCst), antes);
    motor.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Como en la app: con los de este Mac tampoco se habla.
fn como_la_app() -> OpcionesRed {
    OpcionesRed {
        pares_de_este_mac: false,
        ..OpcionesRed::default()
    }
}

/// Quien haga un torrent puede dar como gente la dirección del router o de otro
/// programa de este Mac, y la app llamaba.
#[tokio::test(flavor = "multi_thread")]
async fn no_se_llama_a_lo_de_casa_aunque_alguien_lo_nombre() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let base = carpeta_prueba("pares-de-casa");
    std::fs::create_dir_all(base.join("obra")).expect("base");
    std::fs::write(base.join("obra/dato.bin"), datos_de("casa", 40_000)).expect("dato");
    let torrent = crate::importar::ejemplo::torrent_de(
        &base.join("obra/dato.bin"),
        librqbit::TorrentFormat::V1,
    )
    .await;
    let vecino = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("vecino");
    let direccion = vecino.local_addr().expect("dirección");
    let llamadas = std::sync::Arc::new(AtomicUsize::new(0));
    let cuenta = llamadas.clone();
    tokio::spawn(async move {
        while vecino.accept().await.is_ok() {
            cuenta.fetch_add(1, Ordering::SeqCst);
        }
    });
    for (red, llama) in [(como_la_app(), false), (OpcionesRed::default(), true)] {
        let nombre = format!("bajadas-{llama}");
        let motor = RqbitEngine::nueva_con_red(base.join(&nombre), red)
            .await
            .expect("motor");
        // Con el torrent, y con un magnet, que pregunta por otro camino.
        motor
            .agregar_bytes_en(
                torrent.clone(),
                Some(&base.join(nombre)),
                false,
                Some(vec![direccion]),
            )
            .await
            .expect("alta");
        let magnet = format!("magnet:?xt=urn:btih:{}&x.pe={direccion}", "ab".repeat(20));
        let pedir = motor.agregar_magnet_con_pausa(&magnet, None, false, false);
        let _ = tokio::time::timeout(Duration::from_millis(1_500), pedir).await;
        let hubo = llamadas.swap(0, Ordering::SeqCst);
        assert_eq!(hubo > 0, llama, "{hubo} llamadas");
        motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Y si llama alguien de casa a quien no se ha encontrado aquí, no se le contesta.
#[tokio::test(flavor = "multi_thread")]
async fn a_lo_de_casa_que_llama_no_se_le_contesta() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let base = carpeta_prueba("llama-casa");
    let obra = base.join("dato.bin");
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(&obra, datos_de("llama", 40_000)).expect("dato");
    let torrent = crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
    for (red, contesta) in [(como_la_app(), false), (OpcionesRed::default(), true)] {
        let motor = RqbitEngine::nueva_con_red(&base, red).await.expect("motor");
        let id = motor
            .agregar_bytes_en(torrent.clone(), Some(&base), true, None)
            .await
            .expect("alta");
        esperar("está entero", || progreso(&motor, &id).0 == 40_000).await;
        let puerto = motor.puerto_escucha().expect("puerto");
        let mut quien = tokio::net::TcpStream::connect(("127.0.0.1", puerto))
            .await
            .expect("conectar");
        let mut saludo = b"\x13BitTorrent protocol\0\0\0\0\0\0\0\0".to_vec();
        let huella: librqbit::dht::Id20 = id.parse().expect("huella");
        saludo.extend_from_slice(&huella.0);
        saludo.extend_from_slice(b"-XX0001-abcdefghijkl");
        // Puede haber colgado ya.
        let _ = quien.write_all(&saludo).await;
        let mut primero = [0];
        let leido = tokio::time::timeout(Duration::from_secs(5), quien.read(&mut primero)).await;
        let leido = matches!(leido.expect("ni contesta ni cuelga"), Ok(1));
        assert_eq!(leido, contesta);
        motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Por uTP, que se usa cuando alguien presenta a otro, la barrera es la misma.
#[tokio::test(flavor = "multi_thread")]
async fn por_utp_tampoco() {
    let base = carpeta_prueba("utp-casa");
    // Si una pasada anterior falló, lo que bajó sigue aquí y parecería bajado ahora.
    let _ = std::fs::remove_dir_all(&base);
    let suya = base.join("suya");
    std::fs::create_dir_all(&suya).expect("base");
    std::fs::write(suya.join("dato.bin"), datos_de("utp", 40_000)).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&suya.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let abrir = async |carpeta: PathBuf, rechaza: Option<librqbit::RefusedIp>| {
        let mut opciones = opciones_local_aislada();
        opciones.refused_peer_ip = rechaza;
        opciones.connect = Some(librqbit::ConnectionOptions {
            enable_tcp: false,
            ..librqbit::ConnectionOptions::default()
        });
        if let Some(escucha) = &mut opciones.listen {
            escucha.mode = librqbit::ListenerMode::UtpOnly;
        }
        RqbitEngine::nueva_con_opciones(carpeta, opciones)
            .await
            .expect("motor")
    };
    let pide = async |carpeta: &str, de: &RqbitEngine, rechaza| {
        let destino = base.join(carpeta);
        let motor = abrir(destino.clone(), rechaza).await;
        let puerto = de.puerto_escucha().expect("puerto");
        let gente = Some(vec![([127, 0, 0, 1], puerto).into()]);
        let id = motor
            .agregar_bytes_en(torrent.clone(), Some(&destino), false, gente)
            .await
            .expect("alta");
        // Mientras mira el disco, el progreso es lo mirado: llega a 40.000 sin bajar nada.
        let suyo = motor
            .session()
            .get(hash_o_id(&id).expect("infohash"))
            .expect("en la sesión");
        suyo.wait_until_initialized().await.expect("comprobado");
        (motor, id)
    };
    let rechazos = |motor: &RqbitEngine| motor.session().stats_snapshot().counters;
    let abierto = abrir(suya.clone(), None).await;
    abierto
        .agregar_bytes_en(torrent.clone(), Some(&suya), true, None)
        .await
        .expect("alta");
    let (uno, id) = pide("uno", &abierto, None).await;
    esperar("sin barrera baja", || progreso(&uno, &id).0 == 40_000).await;
    let de_casa: librqbit::RefusedIp = super::sesion::par_de_casa;
    let (dos, id) = pide("dos", &abierto, Some(de_casa)).await;
    esperar("no le llama", || rechazos(&dos).blocked_outgoing > 0).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(progreso(&dos, &id).0, 0, "ha llamado");
    // Que acaben de cerrarse antes de abrir otro sobre la misma carpeta.
    tokio::join!(
        abierto.session().stop(),
        uno.session().stop(),
        dos.session().stop()
    );
    let cerrado = abrir(suya.clone(), Some(de_casa)).await;
    cerrado
        .agregar_bytes_en(torrent.clone(), Some(&suya), true, None)
        .await
        .expect("alta");
    let (tres, id) = pide("tres", &cerrado, None).await;
    esperar("le cuelga", || rechazos(&cerrado).blocked_incoming > 0).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(progreso(&tres, &id).0, 0, "ha contestado");
    tokio::join!(cerrado.session().stop(), tres.session().stop());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn la_red_de_casa_por_ipv6_es_la_que_empieza_igual() {
    let ip = |t: &str| t.parse::<Ipv6Addr>().expect("ip");
    let mia = ip("2a0c:5a80:1:2:aaaa::1");
    assert!(super::sesion::mismo_enlace(mia, ip("2a0c:5a80:1:2::1")));
    assert!(!super::sesion::mismo_enlace(mia, ip("2a0c:5a80:1:3::1")));
    for casa in [
        "127.0.0.1",
        "192.168.1.1",
        "10.0.0.2",
        "169.254.1.1",
        "fd00::1",
        "fe80::1",
        "::1",
    ] {
        assert!(
            super::sesion::par_de_casa(casa.parse().expect("ip")),
            "{casa}"
        );
    }
    assert!(!super::sesion::par_de_casa(
        "203.0.113.9".parse().expect("ip")
    ));
}

/// Un origen que comparte `archivos` como única semilla y los que bajan de él, cada uno lo suyo (`None`, todo),
/// que también se hablan entre ellos. Devuelve lo que ha tardado cada uno, sin que nadie dé ningún pulso.
async fn de_unica_semilla(
    nombre: &str,
    archivos: usize,
    cada_uno: &[Option<usize>],
) -> (bool, Vec<Duration>) {
    let base = carpeta_prueba(nombre);
    let _ = std::fs::remove_dir_all(&base);
    let obra = base.join("origen/obra");
    std::fs::create_dir_all(&obra).expect("origen");
    let datos = |i: usize| -> Vec<u8> {
        (0..700_000_u32)
            .map(|b| (b.wrapping_mul(31) >> (i % 7)) as u8 ^ i as u8)
            .collect()
    };
    for i in 0..archivos {
        std::fs::write(obra.join(format!("{i}.bin")), datos(i)).expect("escribir");
    }
    let emisor = RqbitEngine::nueva_con_opciones(&base.join("emisor"), opciones_local_aislada())
        .await
        .expect("emisor");
    let hecho = emisor
        .compartir(&obra, &base.join("sesion"), OpcionesCompartir::default())
        .await
        .expect("compartir");
    let torrent = emisor.torrent(&hecho.infohash).expect("dado de alta");
    torrent.wait_until_completed().await.expect("completo");
    assert!(torrent.super_seeding(), "empieza como única semilla");
    let bytes = std::fs::read(&hecho.torrent).expect("leer");
    let mut pares = vec![emisor.session().listen_addr().expect("puerto")];
    let mut bajan = Vec::new();
    for (i, elegido) in cada_uno.iter().enumerate() {
        let carpeta = base.join(format!("receptor{i}"));
        let motor = RqbitEngine::nueva_con_opciones(&carpeta, opciones_local_aislada())
            .await
            .expect("receptor");
        let desde = std::time::Instant::now();
        let hash = motor
            .agregar_bytes_eligiendo(
                bytes.clone(),
                None,
                false,
                Some(pares.clone()),
                false,
                elegido.map(|e| vec![e]),
            )
            .await
            .expect("agregar");
        pares.push(motor.session().listen_addr().expect("puerto"));
        bajan.push((motor, hash, carpeta, *elegido, desde));
    }
    let mut tardan = Vec::new();
    for (motor, hash, carpeta, elegido, desde) in &bajan {
        let suyo = motor.torrent(hash).expect("dado de alta");
        tokio::time::timeout(Duration::from_secs(25), suyo.wait_until_completed())
            .await
            .unwrap_or_else(|_| panic!("no acaba el que quiere {elegido:?}"))
            .expect("completo");
        tardan.push(desde.elapsed());
        for i in 0..archivos {
            if elegido.is_none_or(|e| e == i) {
                let ruta = carpeta.join(format!("obra/{i}.bin"));
                assert!(
                    std::fs::read(ruta).expect("leer") == datos(i),
                    "archivo {i}"
                );
            }
        }
    }
    // El último aviso puede venir aún de camino.
    let limite = std::time::Instant::now() + Duration::from_secs(2);
    while torrent.super_seeding() && std::time::Instant::now() < limite {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let sigue = torrent.super_seeding();
    drop(bajan);
    let _ = std::fs::remove_dir_all(&base);
    (sigue, tardan)
}

/// A quien solo quiere un archivo no se le deja esperando por piezas de otro.
#[tokio::test(flavor = "multi_thread")]
async fn de_una_unica_semilla_acaba_tambien_quien_elige_archivos() {
    let cada_uno = [Some(0), Some(1), Some(2), Some(3)];
    de_unica_semilla("unica-cuatro", 6, &cada_uno).await;
    // Ni aunque sean los últimos en llegar, cuando ya se reparte de una en una.
    let mezcla = [None, None, None, Some(5), Some(4)];
    de_unica_semilla("unica-mezcla", 6, &mezcla).await;
}

/// El primero en llegar lo tiene todo a la vista: no hay a quién pasarle nada.
#[tokio::test(flavor = "multi_thread")]
async fn de_una_unica_semilla_el_primero_no_espera() {
    let (_, tardan) = de_unica_semilla("unica-segundo", 3, &[Some(1)]).await;
    assert!(tardan[0] < Duration::from_secs(3), "{tardan:?}");
}

/// En cuanto otro lo tiene entero, se comparte como siempre.
#[tokio::test(flavor = "multi_thread")]
async fn con_otra_copia_se_deja_de_ser_unica_semilla() {
    let (sigue, _) = de_unica_semilla("unica-copia", 2, &[None]).await;
    assert!(!sigue);
}

/// Ceder donde no hay cola pero sí pérdidas deja la conexión casi parada: solo se hace mientras el retardo
/// diga que la cola la estamos llenando nosotros.
#[test]
fn una_conexion_cede_solo_mientras_hay_cola() {
    let mut c = librqbit::courtesy::Courtesy::default();
    assert_eq!(c.look(0), None, "aún sin medir");
    // Ni estar lejos ni un paquete perdido de vez en cuando son una cola.
    for ms in [180, 176, 195, 260, 180, 240, 236, 190] {
        assert_eq!(c.look(ms), None, "{ms}");
    }
    let cambia = |c: &mut librqbit::courtesy::Courtesy, ms, a| {
        (1..=10).find(|_| c.look(ms).inspect(|v| assert_eq!(*v, a)).is_some())
    };
    assert_eq!(cambia(&mut c, 300, true), Some(3));
    // Cediendo, el sistema deja algo de cola: no es motivo para volver.
    assert_eq!(cambia(&mut c, 206, false), None);
    assert_eq!(cambia(&mut c, 180, false), Some(3));
    assert_eq!(cambia(&mut c, 180, true), None);
}

/// El enlace que se da a otra persona no lleva la clave de esta, y el de un torrent privado no se da.
#[tokio::test]
async fn el_enlace_no_lleva_la_clave_de_un_rastreador() {
    let base = carpeta_prueba("enlace-sin-clave");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    let origen = base.join("obra.bin");
    std::fs::write(&origen, datos_de("obra", 40_000)).expect("origen");
    let motor = RqbitEngine::persistente(&base.join("descargas"), &base.join("sesion"))
        .await
        .expect("motor");
    let lista = [
        "https://t.ejemplo.invalid/announce?passkey=x",
        "udp://publico.ejemplo.invalid:80/announce",
    ]
    .map(str::to_owned);
    for privado in [false, true] {
        let opciones = crate::compartir::OpcionesCompartir {
            privado,
            ..Default::default()
        };
        let de = origen.clone();
        let hacer = move || crate::compartir::construir_torrent(&de, &opciones);
        let hecho = tokio::task::spawn_blocking(hacer).await.expect("hilo");
        let hecho = hecho.expect("torrent");
        let bytes = crate::bencode::con_rastreadores(&hecho.bytes, &lista).expect("rastreadores");
        let id = motor
            .agregar_bytes_en(bytes, None, false, None)
            .await
            .expect("alta");
        let detalle = motor.detalle(&id).expect("detalle");
        assert_eq!(detalle.privado, privado);
        assert_eq!(motor.es_privado(&id), privado);
        assert_eq!(detalle.rastreadores.len(), 2, "se siguen usando los dos");
        if privado {
            assert_eq!(detalle.magnet, "");
        } else {
            assert!(!detalle.magnet.contains("passkey"), "{}", detalle.magnet);
            assert!(
                detalle.magnet.contains("publico.ejemplo.invalid"),
                "{}",
                detalle.magnet
            );
        }
    }
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

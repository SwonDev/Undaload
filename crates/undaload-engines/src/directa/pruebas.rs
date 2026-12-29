use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn drive_muestra_el_aviso_grande_con_nombre_y_tamano_saneados() {
    let html = br#"
        <div class="uc-warning-caption">Google no puede analizar este archivo</div>
        <div class="uc-name-size"><a>../muestra libre.pdf (2.5 MB)</a></div>
    "#;
    assert!(parece_aviso_de_drive(html));
    assert_eq!(
        datos_del_aviso_drive(&String::from_utf8_lossy(html)),
        (Some("muestra libre.pdf".to_owned()), Some(2_621_440))
    );
    // Como lo escribe hoy: el tamaño, fuera del enlace y sin espacio.
    assert_eq!(
        datos_del_aviso_drive(
            r#"<span class="uc-name-size"><a href="/open?id=x">disco (1) &amp; notas.iso</a> (2.5G)</span> (9G)"#
        ),
        (
            Some("disco (1) & notas.iso".to_owned()),
            Some(2_684_354_560)
        )
    );
    assert!(!parece_aviso_de_drive(b"<html><title>Login</title></html>"));
}

#[test]
fn drive_no_anuncia_tamanos_por_encima_del_tope() {
    assert_eq!(tamano_en_bytes("201 GiB"), None);
    assert_eq!(tamano_en_bytes("3 MB"), Some(3 * 1024 * 1024));
}

#[tokio::test]
async fn drive_solo_recibe_confirmacion_al_aceptar_la_descarga() {
    let estado = dir_temporal("drive-confirmacion");
    let directas = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let url = "https://drive.google.com/file/d/archivo-publico/view";
    let ficha = directas
        .resolver_enlace(url)
        .await
        .unwrap_or_else(|_| panic!("ficha"));
    assert_eq!(
        ficha.url,
        "https://drive.usercontent.google.com/download?id=archivo-publico&export=download"
    );
    let aceptada = directas
        .resolver_enlace_para_descargar(url)
        .await
        .unwrap_or_else(|_| panic!("descarga aceptada"));
    assert_eq!(
        aceptada.url,
        "https://drive.usercontent.google.com/download?id=archivo-publico&export=download&confirm=t"
    );
    let _ = std::fs::remove_dir_all(&estado);
}

#[test]
fn retomar_no_se_salta_una_espera_impuesta_por_el_sitio() {
    let estado = dir_temporal("sitio-no-se-salta");
    let destino = dir_temporal("sitio-no-se-salta-destino");
    let directas = Directas::nueva_para_pruebas(&estado);
    let id = directas
        .que_no_empiece(true)
        .agregar("https://mega.nz/file/archivo12", None, destino.clone())
        .expect("alta pausada");
    {
        let mut st = bloquear(&directas.inner.estado);
        let entrada = st
            .entradas
            .iter_mut()
            .find(|e| e.id == id)
            .expect("entrada");
        entrada.estado = EstadoDescarga::Error;
        entrada.fallo = Some("MEGA volverá a probar en 30 min".to_owned());
        entrada.espera_del_sitio = true;
        entrada.reintentar_despues = Some(30 * 60);
        entrada.proximo_reintento = Some(Instant::now() + Duration::from_secs(30 * 60));
    }
    directas.retomar(&id).expect("no hay que cambiar la lista");
    let st = bloquear(&directas.inner.estado);
    let entrada = st.entradas.iter().find(|e| e.id == id).expect("entrada");
    let sigue_esperando = |entrada: &EntradaDirecta| {
        entrada.espera_del_sitio
            && entrada
                .proximo_reintento
                .is_some_and(|hasta| hasta > Instant::now() + Duration::from_secs(29 * 60))
    };
    assert_eq!(entrada.estado, EstadoDescarga::Error);
    assert!(sigue_esperando(entrada));
    drop(st);
    // Pausarla y retomarla tampoco, y pausada no sigue sola.
    for (hacer, queda) in [
        (
            Directas::pausar as fn(&Directas, &str) -> Result<()>,
            EstadoDescarga::Pausada,
        ),
        (Directas::retomar, EstadoDescarga::Error),
    ] {
        hacer(&directas, &id).expect("se guarda");
        let st = bloquear(&directas.inner.estado);
        let entrada = st.entradas.iter().find(|e| e.id == id).expect("entrada");
        assert_eq!(entrada.estado, queda);
        assert!(sigue_esperando(entrada));
    }
    let _ = std::fs::remove_dir_all(estado);
    let _ = std::fs::remove_dir_all(destino);
}

#[test]
fn el_limite_del_sitio_conserva_la_espera_tras_reiniciar_o_cambiar_de_red() {
    let estado = dir_temporal("sitio-en-espera");
    let destino = dir_temporal("sitio-en-espera-destino");
    let directas = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let id = directas
        .agregar("https://mega.nz/file/archivo12", None, destino.clone())
        .expect("alta");
    {
        let mut st = bloquear(&directas.inner.estado);
        let entrada = st
            .entradas
            .iter_mut()
            .find(|e| e.id == id)
            .expect("entrada");
        entrada.estado = EstadoDescarga::Error;
        entrada.fallo = Some("MEGA volverá a probar en 30 min".to_owned());
        entrada.espera_del_sitio = true;
        entrada.reintentar_despues = Some(30 * 60);
        entrada.proximo_reintento = Some(Instant::now() + Duration::from_secs(30 * 60));
    }
    let lista = serializar_estado(&bloquear(&directas.inner.estado));
    directas.apuntar(&lista);
    directas.hay_red();
    let lista = std::fs::read(&directas.inner.ruta_estado).expect("lista escrita");
    let guardada: Value = serde_json::from_slice(&lista).expect("JSON de lista");
    let restaurada =
        EntradaDirecta::desde_json(&guardada["descargas"][0]).expect("entrada guardada");
    assert!(restaurada.espera_del_sitio);
    assert_eq!(restaurada.reintentar_despues, Some(30 * 60));
    assert!(
        restaurada
            .proximo_reintento
            .is_some_and(|hasta| hasta > Instant::now() + Duration::from_secs(29 * 60))
    );
    // Con la app cerrada el plazo también corre.
    let mut a_medias = guardada["descargas"][0].clone();
    a_medias["reintentar_a_las"] = json!(segundos_de_reloj() + 60);
    let restaurada = EntradaDirecta::desde_json(&a_medias).expect("entrada guardada");
    assert!(
        restaurada
            .proximo_reintento
            .is_some_and(|hasta| hasta < Instant::now() + Duration::from_secs(61))
    );
    let _ = std::fs::remove_dir_all(estado);
    let _ = std::fs::remove_dir_all(destino);
}

/// Quien ha gastado lo que se puede bajar gratis contesta 509. Se espera lo que diga: ni se insiste ni se prueba por
/// otro lado.
#[tokio::test]
async fn el_cupo_agotado_al_bajar_espera_lo_que_dice_el_servidor() {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("servidor");
    let puerto = escucha.local_addr().expect("dirección").port();
    let pedidas = Arc::new(AtomicU64::new(0));
    let cuenta = pedidas.clone();
    let servidor = tokio::spawn(async move {
        while let Ok((mut socket, _)) = escucha.accept().await {
            cuenta.fetch_add(1, Ordering::SeqCst);
            let mut bufer = [0; 2048];
            let _ = socket.read(&mut bufer).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 509 Bandwidth Limit Exceeded\r\nX-MEGA-Time-Left: 7200\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let estado = dir_temporal("cupo-509");
    let directas = Directas::nueva_para_pruebas(&estado);
    let id = directas
        .agregar(
            &format!("http://127.0.0.1:{puerto}/muestra.bin"),
            None,
            estado.join("destino"),
        )
        .expect("alta");
    esperar_estado(&directas, &id, EstadoDescarga::Error).await;
    directas.hay_red();
    directas.retomar(&id).expect("se guarda");
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        let st = bloquear(&directas.inner.estado);
        let entrada = st.entradas.iter().find(|e| e.id == id).expect("entrada");
        assert_eq!(entrada.reintentar_despues, Some(7200));
        assert!(entrada.fallo.as_deref().is_some_and(|f| f.contains("2 h")));
    }
    assert_eq!(pedidas.load(Ordering::SeqCst), 1, "no se insiste");
    servidor.abort();
    let _ = std::fs::remove_dir_all(estado);
}

pub(crate) fn dir_temporal(etiqueta: &str) -> PathBuf {
    // El reloj no basta: dos pruebas a la vez pueden pedirla en el mismo instante.
    static SIGUIENTE: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let turno = SIGUIENTE.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "undaload-directa-{etiqueta}-{}-{nanos}-{turno}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("crear dir temporal");
    dir
}

pub(super) async fn esperar_estado(
    gestor: &Directas,
    id: &str,
    esperado: EstadoDescarga,
) -> Transferencia {
    for _ in 0..100 {
        if let Some(t) = gestor
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id)
            && t.estado == esperado
        {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "no alcanzó estado {esperado:?} para {id}: {:?}",
        gestor.transferencias()
    );
}

pub(crate) async fn leer_peticion_http(sock: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    loop {
        let n = sock.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16_384 {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[test]
fn id_estable_y_dedupe_url() {
    let estado = dir_temporal("id");
    let destino = dir_temporal("id-dest");
    let d = Directas::nueva(&estado);
    let url = "https://www.gutenberg.org/ebooks/2000.epub3.images";
    let id1 = d.agregar(url, None, destino.clone()).expect("id1");
    let id2 = d.agregar(url, Some("otro.epub"), destino).expect("id2");
    assert!(id1.starts_with("directa:"));
    assert_eq!(id1, id2);
    assert_eq!(d.transferencias().len(), 1);
    let _ = std::fs::remove_dir_all(&estado);
}

#[test]
fn lo_anadido_fuera_del_motor_asincrono_acaba_arrancando() {
    let (estado, destino) = (dir_temporal("fuera"), dir_temporal("fuera-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let motor = tokio::runtime::Runtime::new().expect("motor");
    let listener = motor
        .block_on(TcpListener::bind("127.0.0.1:0"))
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    motor.spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola")
                .await;
        }
    });
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/a.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    motor.block_on(esperar_estado(&d, &id, EstadoDescarga::Completada));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn un_trozo_que_no_se_pidio_no_pasa_por_el_archivo_entero() {
    let (estado, destino) = (dir_temporal("parte"), dir_temporal("parte-dest"));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let peticion = leer_peticion_http(&mut sock).await.to_ascii_lowercase();
            let (rango, cuerpo) = if peticion.contains("range: bytes=6-") {
                ("6-15", "6789abcdef")
            } else {
                ("0-5", "012345")
            };
            let respuesta = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {rango}/16\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
            let _ = sock.write_all(respuesta.as_bytes()).await;
        }
    });
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/a.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read_to_string(t.ruta.expect("ruta")).expect("leer"),
        "0123456789abcdef"
    );
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn sin_saber_cuanto_mide_un_trozo_no_se_da_por_completo() {
    let (estado, destino) = (dir_temporal("sintotal"), dir_temporal("sintotal-dest"));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let _ = sock
                .write_all(
                    b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-5/*\r\n\
                          Content-Length: 6\r\nConnection: close\r\n\r\n012345",
                )
                .await;
        }
    });
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/a.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert!(!destino.join("a.bin").exists());
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn si_ocupan_su_nombre_mientras_baja_la_ficha_dice_donde_quedo() {
    let (estado, destino) = (dir_temporal("ocupado"), dir_temporal("ocupado-dest"));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let ocupa = destino.join("a.bin");
    let ajeno = ocupa.clone();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nho")
                .await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            std::fs::write(&ajeno, "de otro").expect("ocupar");
            let _ = sock.write_all(b"la").await;
        }
    });
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/a.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(std::fs::read(&ocupa).expect("ajeno"), b"de otro");
    assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("mío"), b"hola");
    assert_ne!(t.nombre, "a.bin");
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn si_al_reanudar_llega_otro_trozo_se_empieza_de_nuevo() {
    const TODO: &str = "0123456789abcdef";
    let (estado, destino) = (dir_temporal("trozo"), dir_temporal("trozo-dest"));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        let mut veces = 0;
        while let Ok((mut sock, _)) = listener.accept().await {
            let peticion = leer_peticion_http(&mut sock).await.to_ascii_lowercase();
            veces += 1;
            let respuesta = if veces == 1 {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{}",
                    &TODO[..6]
                )
            } else if peticion.contains("range: bytes=6-") {
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-15/16\r\n\
                         Content-Length: 16\r\nConnection: close\r\n\r\n{TODO}"
                )
            } else {
                format!("HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{TODO}")
            };
            let _ = sock.write_all(respuesta.as_bytes()).await;
        }
        veces
    });
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/a.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read_to_string(t.ruta.expect("ruta")).expect("leer"),
        TODO
    );
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[test]
fn con_huella_es_otra_descarga() {
    let huella = "a".repeat(64);
    let url = "https://example.com/app.dmg";
    let con = id_con_huella(url, Some(&huella));
    assert_ne!(con, id_para_url(url));
    assert_ne!(con, id_para_url(&format!("{url}#sha256={huella}")));
}

#[tokio::test]
async fn lo_que_no_es_lo_publicado_se_descarta() {
    for (huella_dada, estado_final) in [
        (
            "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79",
            EstadoDescarga::Completada,
        ),
        (&*"0".repeat(64), EstadoDescarga::Error),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let _ = leer_peticion_http(&mut sock).await;
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola",
                    )
                    .await;
            }
        });
        let (estado, destino) = (dir_temporal("huella"), dir_temporal("huella-dest"));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d
            .agregar_con_huella(
                &format!("http://127.0.0.1:{port}/app.dmg"),
                None,
                destino.clone(),
                Some(huella_dada),
            )
            .expect("agregar");
        esperar_estado(&d, &id, estado_final).await;
        let quedan = std::fs::read_dir(&destino).map_or(0, Iterator::count);
        assert_eq!(
            quedan,
            usize::from(estado_final == EstadoDescarga::Completada)
        );
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

/// La dirección no dice nada, y la persona le ha puesto otro nombre: lo dice el servidor al contestar.
#[tokio::test]
async fn si_el_nombre_de_verdad_no_se_admite_se_para_sin_guardar_nada() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let vetado = format!("{}{} {}yo", "po", "rn", 3 * 4);
    let cabecera = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Disposition: attachment; \
         filename=\"{vetado}.avi\"\r\nConnection: close\r\n\r\nhola"
    );
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let _ = sock.write_all(cabecera.as_bytes()).await;
        }
    });
    let (estado, destino) = (dir_temporal("vetado"), dir_temporal("vetado-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let url = format!("http://127.0.0.1:{port}/a?id=3");
    let id = d
        .agregar(&url, Some("vacaciones.avi"), destino.clone())
        .expect("todavía no se sabe");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.fallo(&id).as_deref(), Some(crate::veto::NO));
    let quedan = std::fs::read_dir(&destino).expect("carpeta").count();
    assert_eq!(quedan, 0, "ni el parcial");
    srv.abort();
    for carpeta in [estado, destino] {
        let _ = std::fs::remove_dir_all(carpeta);
    }
}

#[tokio::test]
async fn descarga_completa_cuarentena_y_sin_parcial() {
    let payload = b"contenido de prueba de descarga directa".to_vec();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let payload_srv = payload.clone();
    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.expect("accept");
        let _ = leer_peticion_http(&mut sock).await;
        let cab = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"nota%20prueba.txt\"\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
            payload_srv.len()
        );
        sock.write_all(cab.as_bytes()).await.expect("cab");
        sock.write_all(&payload_srv).await.expect("body");
    });

    let estado = dir_temporal("ok");
    let destino = dir_temporal("ok-dest");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/archivo"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let ruta = t.ruta.expect("ruta final");
    assert_eq!(
        ruta.file_name().unwrap().to_string_lossy(),
        "nota%20prueba.txt"
    );
    assert!(!ruta_parcial_de(&ruta).exists());
    assert_eq!(std::fs::read(&ruta).expect("leer"), payload);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let marca = Cuarentena::nueva(&destino).marca(&ruta).expect("marca");
        assert!(marca.is_some_and(|m| m.starts_with("0083;") && m.ends_with(";undaload")));
        let modo = std::fs::metadata(&ruta).expect("meta").permissions().mode();
        assert_eq!(modo & 0o111, 0, "descarga directa sin permiso de ejecución");
    }
    let _ = srv.await;
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn reanudacion_con_range_e_if_range_y_reinicio_con_200() {
    let completo = b"0123456789ABCDEF".to_vec();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let full = completo.clone();
    let peticion_capturada = Arc::new(Mutex::new(String::new()));
    let pc = Arc::clone(&peticion_capturada);
    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.expect("accept");
        let req = leer_peticion_http(&mut sock).await;
        *bloquear(&pc) = req;
        let resto = &full[6..];
        let cab = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 6-15/{}\r\nETag: \"abc\"\r\nConnection: close\r\n\r\n",
            resto.len(),
            full.len()
        );
        sock.write_all(cab.as_bytes()).await.expect("cab");
        sock.write_all(resto).await.expect("resto");
    });

    let estado = dir_temporal("resume");
    let destino = dir_temporal("resume-dest");
    let ruta_final = destino.join("datos.bin");
    let parcial = ruta_parcial_de(&ruta_final);
    std::fs::write(&parcial, &completo[..6]).expect("parcial");
    let url = format!("http://127.0.0.1:{port}/datos.bin");
    let id = id_para_url(&url);
    let json_prev = json!({
        "version": 1,
        "descargas": [{
            "id": id,
            "url": url,
            "nombre_solicitado": "datos.bin",
            "nombre": "datos.bin",
            "carpeta": destino.to_string_lossy(),
            "ruta_final": ruta_final.to_string_lossy(),
            "estado": "descargando",
            "tamano": completo.len(),
            "descargado": 6,
            "etag": "\"abc\""
        }]
    });
    crate::guardado::guardar(
        &estado.join(ARCHIVO_ESTADO),
        &serde_json::to_vec(&json_prev).expect("json"),
    )
    .expect("guardar");

    let d = Directas::nueva_para_pruebas(&estado);
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let req = bloquear(&peticion_capturada).to_ascii_lowercase();
    assert!(req.contains("range: bytes=6-"), "{req}");
    assert!(req.contains("if-range: \"abc\""), "{req}");
    assert_eq!(std::fs::read(&ruta_final).expect("final"), completo);
    let _ = srv.await;

    let listener2 = TcpListener::bind("127.0.0.1:0").await.expect("bind2");
    let port2 = listener2.local_addr().expect("addr2").port();
    let full2 = completo.clone();
    let srv2 = tokio::spawn(async move {
        let (mut sock, _) = listener2.accept().await.expect("accept2");
        let _ = leer_peticion_http(&mut sock).await;
        let cab = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            full2.len()
        );
        sock.write_all(cab.as_bytes()).await.expect("cab2");
        sock.write_all(&full2).await.expect("body2");
    });
    let ruta2 = destino.join("reinicio.bin");
    std::fs::write(ruta_parcial_de(&ruta2), b"BASURA").expect("parcial2");
    let url2 = format!("http://127.0.0.1:{port2}/reinicio.bin");
    let id2 = id_para_url(&url2);
    let json2 = json!({
        "version": 1,
        "descargas": [{
            "id": id2,
            "url": url2,
            "nombre_solicitado": "reinicio.bin",
            "nombre": "reinicio.bin",
            "carpeta": destino.to_string_lossy(),
            "ruta_final": ruta2.to_string_lossy(),
            "estado": "en_cola",
            "tamano": completo.len(),
            "descargado": 6
        }]
    });
    crate::guardado::guardar(
        &estado.join(ARCHIVO_ESTADO),
        &serde_json::to_vec(&json2).expect("json2"),
    )
    .expect("guardar2");
    let d2 = Directas::nueva_para_pruebas(&estado);
    esperar_estado(&d2, &id2, EstadoDescarga::Completada).await;
    assert_eq!(std::fs::read(&ruta2).expect("final2"), completo);
    let _ = srv2.await;

    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn pausar_retomar_limites_y_quitar_a_papelera() {
    let estado = dir_temporal("ctrl");
    let destino = dir_temporal("ctrl-dest");
    let d = Directas::nueva_para_pruebas(&estado);
    d.limites(NonZeroU32::new(1024));
    let url = "https://www.gutenberg.org/ebooks/2000.epub3.images";
    let id = d
        .agregar(url, Some("quijote.epub"), destino.clone())
        .expect("id");
    let archivo = destino.join("quijote.epub");
    std::fs::write(&archivo, b"epub").expect("write");
    let parcial = ruta_parcial_de(&archivo);
    std::fs::write(&parcial, b"part").expect("write parcial");
    d.pausar(&id).expect("pausar");
    {
        let mut st = bloquear(&d.inner.estado);
        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
            e.ruta_final = Some(archivo.clone());
            e.estado = EstadoDescarga::Pausada;
        }
    }
    let t = d
        .transferencias()
        .into_iter()
        .find(|t| t.infohash == id)
        .expect("t");
    assert_eq!(t.estado, EstadoDescarga::Pausada);
    let _basura = crate::salud::basura::Basura::de(&destino);
    d.quitar(&id, true).await.expect("quitar");
    assert!(d.transferencias().is_empty());
    assert!(!archivo.exists(), "debe irse a la Papelera");
    assert!(!parcial.exists(), "el .parcial debe irse a la Papelera");
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

fn a_mano() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("motor")
}

#[test]
fn quitar_una_en_marcha_sin_poder_guardarlo_falla_y_no_la_pierde() {
    let estado = dir_temporal("quitar-en-marcha");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar("https://descarga.invalid/a.bin", None, estado.join("dest"))
        .expect("agregar");
    let _cerrada = crate::guardado::SoloLectura::en(&estado);
    assert!(a_mano().block_on(d.quitar(&id, false)).is_err());
    assert_eq!(d.transferencias().len(), 1);
    let reabierta = Directas::nueva_para_pruebas(&estado);
    assert_eq!(reabierta.transferencias().len(), 1);
    drop(_cerrada);
    let _ = std::fs::remove_dir_all(&estado);
}

#[test]
fn quitar_con_archivos_sin_poder_guardarlo_lo_dice_y_se_puede_repetir() {
    let estado = dir_temporal("quitar-terminada");
    let destino = dir_temporal("quitar-terminada-dest");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar("https://descarga.invalid/b.bin", None, destino.clone())
        .expect("agregar");
    let archivo = destino.join("b.bin");
    std::fs::write(&archivo, b"datos").expect("archivo");
    let _basura = crate::salud::basura::Basura::de(&destino);
    let instantanea = {
        let mut st = bloquear(&d.inner.estado);
        st.entradas[0].ruta_final = Some(archivo.clone());
        st.entradas[0].estado = EstadoDescarga::Completada;
        serializar_estado(&st)
    };
    d.guardar(&instantanea).expect("guardar");
    let cerrada = crate::guardado::SoloLectura::en(&estado);
    let fallo = a_mano()
        .block_on(d.quitar(&id, true))
        .expect_err("no se ha guardado");
    assert!(fallo.to_string().contains("Papelera"), "{fallo}");
    assert!(!archivo.exists());
    let reabierta = Directas::nueva_para_pruebas(&estado);
    assert_eq!(
        reabierta.transferencias().len(),
        1,
        "se puede volver a quitar"
    );
    drop(cerrada);
    a_mano()
        .block_on(reabierta.quitar(&id, true))
        .expect("a la segunda");
    assert!(
        Directas::nueva_para_pruebas(&estado)
            .transferencias()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[test]
fn sin_poder_guardar_no_se_da_de_alta_y_la_pausa_se_guarda_luego() {
    let estado = dir_temporal("sin-guardar");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar("https://descarga.invalid/c.bin", None, estado.join("dest"))
        .expect("agregar");
    let cerrada = crate::guardado::SoloLectura::en(&estado);
    assert!(
        d.agregar("https://descarga.invalid/d.bin", None, estado.join("dest"))
            .is_err()
    );
    assert!(d.pausar(&id).is_err());
    let filas = d.transferencias();
    assert_eq!(filas.len(), 1);
    assert_eq!(filas[0].estado, EstadoDescarga::Pausada, "se para igual");
    drop(cerrada);
    let _ = d.transferencias();
    let reabierta = Directas::nueva_para_pruebas(&estado).transferencias();
    assert_eq!(reabierta[0].estado, EstadoDescarga::Pausada);
    let _ = std::fs::remove_dir_all(&estado);
}

/// Un servidor que dice enseguida lo que mide cada archivo y tarda en mandarlo.
async fn a_la_vez_con_archivos_de(largo: u64) -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let puerto = escucha.local_addr().expect("addr").port();
    let (activas, pico) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (a, p) = (activas.clone(), pico.clone());
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let (a, p) = (a.clone(), p.clone());
            tokio::spawn(async move {
                let _ = leer_peticion_http(&mut toma).await;
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n"
                );
                let _ = toma.write_all(cabecera.as_bytes()).await;
                p.fetch_max(a.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(30)).await;
            });
        }
    });
    let (estado, destino) = (dir_temporal("cuantas"), dir_temporal("cuantas-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    for i in 0..10 {
        let url = format!("http://127.0.0.1:{puerto}/f{i}.bin");
        d.agregar(&url, None, destino.clone()).expect("agregar");
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let pico = pico.load(Ordering::SeqCst);
    drop(d);
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
    pico
}

#[tokio::test]
async fn van_mas_a_la_vez_si_son_pequenas() {
    let (pequenas, grandes) = tokio::join!(
        a_la_vez_con_archivos_de(1 << 20),
        a_la_vez_con_archivos_de(UMBRAL_PARTES_BYTES)
    );
    assert_eq!((pequenas, grandes), (MAX_CON_PEQUENAS, MAX_CONCURRENTES));
}

#[tokio::test]
async fn maximo_tres_concurrentes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let activas = Arc::new(AtomicUsize::new(0));
    let pico = Arc::new(AtomicUsize::new(0));
    let activas_srv = Arc::clone(&activas);
    let pico_srv = Arc::clone(&pico);
    let srv = tokio::spawn(async move {
        for _ in 0..5 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let a = Arc::clone(&activas_srv);
            let p = Arc::clone(&pico_srv);
            tokio::spawn(async move {
                let _ = leer_peticion_http(&mut sock).await;
                let ahora = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(ahora, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(180)).await;
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola",
                    )
                    .await;
                a.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    let estado = dir_temporal("conc");
    let destino = dir_temporal("conc-dest");
    let d = Directas::nueva_para_pruebas(&estado);
    let mut ids = Vec::new();
    for i in 0..5 {
        ids.push(
            d.agregar(
                &format!("http://127.0.0.1:{port}/f{i}.bin"),
                Some(&format!("f{i}.bin")),
                destino.clone(),
            )
            .expect("agregar"),
        );
    }
    for id in &ids {
        esperar_estado(&d, id, EstadoDescarga::Completada).await;
    }
    assert!(
        pico.load(Ordering::SeqCst) <= MAX_CONCURRENTES,
        "pico excedió {MAX_CONCURRENTES}: {}",
        pico.load(Ordering::SeqCst)
    );
    let _ = srv.await;
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn cambia_de_espejo_cuando_falla_o_la_huella_no_coincide() {
    let bueno = b"archivo autentico del espejo".to_vec();
    let malo = b"archivo manipulado del primero".to_vec();
    let huella_buena = sha256_bytes(&bueno);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let bueno_c = bueno.clone();
    let malo_c = malo.clone();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let req = leer_peticion_http(&mut sock).await;
            let resp = if req.contains("/espejo-malo") {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    malo_c.len()
                )
                .into_bytes()
                .into_iter()
                .chain(malo_c.iter().copied())
                .collect::<Vec<u8>>()
            } else if req.contains("/espejo-caido") {
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bueno_c.len()
                )
                .into_bytes()
                .into_iter()
                .chain(bueno_c.iter().copied())
                .collect::<Vec<u8>>()
            };
            let _ = sock.write_all(&resp).await;
        }
    });
    let (estado, destino) = (dir_temporal("espejos"), dir_temporal("espejos-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar_con_espejos(
            &format!("http://127.0.0.1:{port}/espejo-caido"),
            &[
                format!("http://127.0.0.1:{port}/espejo-malo"),
                format!("http://127.0.0.1:{port}/espejo-bueno"),
            ],
            Some("ok.bin"),
            destino.clone(),
            Some(&huella_buena),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("leer"), bueno);
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn si_ningun_espejo_coincide_con_la_huella_se_descarta() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nmalo")
                .await;
        }
    });
    let (estado, destino) = (dir_temporal("espmalo"), dir_temporal("espmalo-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar_con_espejos(
            &format!("http://127.0.0.1:{port}/a"),
            &[format!("http://127.0.0.1:{port}/b")],
            Some("x.bin"),
            destino.clone(),
            Some(&"f".repeat(64)),
        )
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert!(d.fallo(&id).unwrap_or_default().contains("descartado"));
    assert_eq!(std::fs::read_dir(&destino).map_or(0, Iterator::count), 0);
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Lo que llega mal una vez se vuelve a pedir entero, sin que nadie pulse nada. Una sola vez: si sigue sin ser lo publicado,
/// no es del camino.
#[tokio::test]
async fn lo_que_no_cuadra_con_su_huella_se_repite_una_vez() {
    for (buena_desde, estado_final, veces) in [
        (1, EstadoDescarga::Completada, 2),
        (9, EstadoDescarga::Error, 2),
    ] {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/x.bin", escucha.local_addr().expect("addr"));
        let pedidas = Arc::new(AtomicUsize::new(0));
        let p = pedidas.clone();
        let servidor = tokio::spawn(async move {
            while let Ok((mut toma, _)) = escucha.accept().await {
                let _ = leer_peticion_http(&mut toma).await;
                let va = p.fetch_add(1, Ordering::SeqCst);
                let cuerpo = if va < buena_desde { "malo" } else { "hola" };
                let dice = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{cuerpo}"
                );
                let _ = toma.write_all(dice.as_bytes()).await;
            }
        });
        let (estado, destino) = (dir_temporal("repite"), dir_temporal("repite-a"));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d
            .agregar_con_huella(&url, None, destino.clone(), Some(&sha256_bytes(b"hola")))
            .expect("agregar");
        esperar_estado(&d, &id, estado_final).await;
        assert_eq!(pedidas.load(Ordering::SeqCst), veces);
        let quedan = std::fs::read(destino.join("x.bin")).ok();
        let buena = estado_final == EstadoDescarga::Completada;
        assert_eq!(quedan, buena.then(|| b"hola".to_vec()));
        servidor.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

/// Un pendrive en FAT no admite archivos de más de 4 GB: se dice antes de bajar nada, y no al llegar al tope.
#[tokio::test]
async fn lo_que_no_admite_un_disco_en_fat_se_dice_antes_de_empezar() {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}/peli.mkv", escucha.local_addr().expect("addr"));
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let _ = leer_peticion_http(&mut toma).await;
            let _ = toma
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5000000000\r\n\r\nhola")
                .await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
    let disco = crate::salud::fat::Fat::poner("fat-directa");
    let estado = dir_temporal("fat");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d.agregar(&url, None, disco.punto()).expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let motivo = d.fallo(&id).expect("motivo");
    assert!(crate::fallos::pide_otro_disco(&motivo), "{motivo}");
    assert!(!disco.punto().join("peli.mkv").exists());
    drop(d);
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
}

#[tokio::test]
async fn si_un_espejo_es_local_en_produccion_se_rechaza() {
    let (estado, destino) = (dir_temporal("esplocal"), dir_temporal("esplocal-dest"));
    let d = Directas::nueva(&estado);
    assert!(
        d.agregar_con_espejos(
            "https://example.org/a.bin",
            &["https://127.0.0.1/a.bin".to_owned()],
            None,
            destino,
            None,
        )
        .is_err()
    );
    let _ = std::fs::remove_dir_all(&estado);
}

#[test]
fn formato_anterior_sin_partes_ni_espejos_sigue_cargando() {
    let dir = dir_temporal("compat");
    let json_antiguo = json!({
        "version": 1,
        "descargas": [{
            "id": "directa:0123456789abcdef",
            "url": "https://example.org/a.bin",
            "nombre_solicitado": null,
            "nombre": "a.bin",
            "carpeta": dir.to_string_lossy(),
            "ruta_final": dir.join("a.bin").to_string_lossy(),
            "estado": "pausada",
            "tamano": 100,
            "descargado": 40,
            "etag": "\"e1\"",
            "last_modified": null,
            "fallo": null,
            "sha256": null
        }]
    });
    let ruta = dir.join(ARCHIVO_ESTADO);
    crate::guardado::guardar(&ruta, &serde_json::to_vec(&json_antiguo).expect("json"))
        .expect("guardar");
    let (entradas, _) = leer_lista(&ruta, EntradaDirecta::desde_json);
    assert_eq!(entradas.len(), 1);
    assert_eq!(entradas[0].descargado, 40);
    assert!(entradas[0].partes.is_empty());
    assert!(entradas[0].espejos.is_empty());
    assert_eq!(entradas[0].etag.as_deref(), Some("\"e1\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore]
async fn en_vivo_descarga_gutenberg_pequeno() {
    let estado = dir_temporal("vivo");
    let destino = dir_temporal("vivo-dest");
    let d = Directas::nueva(&estado);
    let id = d
        .agregar(
            "https://www.gutenberg.org/ebooks/1513.txt.utf-8",
            Some("romeo-y-julieta.txt"),
            destino.clone(),
        )
        .expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let ruta = t.ruta.expect("ruta");
    let bytes = std::fs::read(&ruta).expect("leer");
    assert!(bytes.len() > 100_000, "tamaño inesperado: {}", bytes.len());
    #[cfg(target_os = "macos")]
    {
        let marca = Cuarentena::nueva(&destino).marca(&ruta).expect("marca");
        assert!(marca.is_some());
    }
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_el_sondeo_distingue_archivo_pagina_y_lo_que_no_existe() {
    let estado = dir_temporal("sondeo-vivo");
    let d = Directas::nueva(&estado);
    let libro = d
        .mirar_archivo("https://www.gutenberg.org/ebooks/11.epub.noimages")
        .await;
    println!("libro: {libro:?}");
    assert!(matches!(libro, Ok(Sondeo::Archivo(_))));
    let ficha = d.mirar_archivo("https://www.gutenberg.org/ebooks/11").await;
    println!("página: {ficha:?}");
    assert!(matches!(ficha, Ok(Sondeo::Pagina)));
    let nada = d
        .mirar_archivo("https://www.gutenberg.org/ebooks/99999999.epub.noimages")
        .await;
    println!("inexistente: {nada:?}");
    assert!(nada.is_err());
    let sin_respuesta = d.mirar_archivo("https://no-existe.invalid/x").await;
    println!("sin respuesta: {sin_respuesta:?}");
    assert!(sin_respuesta.is_err_and(|e| e.to_string().contains("no contesta")));
    let _ = std::fs::remove_dir_all(&estado);
}

#[tokio::test]
#[ignore = "prueba en vivo: resuelve enlaces de Internet Archive, Dropbox y pCloud"]
async fn en_vivo_resuelve_enlaces_de_alojamientos() {
    let estado = dir_temporal("enlaces");
    let destino = dir_temporal("enlaces-dest");
    let d = Directas::nueva(&estado);
    let archive = "https://archive.org/details/BigBuckBunny_124/Description.txt";
    let r = d.mirar_enlace(archive).await.expect("archive.org");
    println!("{r:?}");
    let id = d.agregar(archive, None, destino.clone()).expect("agregar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(t.nombre, "Description.txt");
    assert_eq!(t.tamano, r.tamano);

    let roto = "https://www.dropbox.com/s/noexiste/x.zip?dl=0";
    let id = d.agregar(roto, None, destino.clone()).expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let fallo = d.fallo(&id).expect("motivo");
    println!("{fallo}");
    assert!(fallo.contains("página"), "{fallo}");
    assert!(!destino.join("x.zip").exists());

    let fallo = d
        .mirar_enlace("https://u.pcloud.link/publink/show?code=XZnoexiste")
        .await
        .expect_err("pCloud")
        .to_string();
    println!("{fallo}");
    assert!(fallo.contains("no existe"), "{fallo}");
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
#[ignore = "prueba en vivo: verifica espejos de Internet Archive y alojamientos nuevos"]
async fn en_vivo_espejos_y_alojamientos_nuevos() {
    let estado = dir_temporal("vivo-aloj");
    let d = Directas::nueva(&estado);

    let ia = d
        .mirar_enlace("https://archive.org/details/Sintel/Poster.jpg")
        .await
        .expect("IA Sintel");
    assert!(!ia.espejos.is_empty(), "IA debe devolver espejos: {ia:?}");

    let sf = d
        .mirar_enlace("https://sourceforge.net/projects/sevenzip/files/7-Zip/24.09/7z2409.exe")
        .await
        .expect("SourceForge");
    assert!(sf.url.ends_with("/download"));

    let cb = d
        .mirar_enlace("https://codeberg.org/forgejo/forgejo/src/branch/forgejo/README.md")
        .await
        .expect("Codeberg raw");
    assert!(cb.url.contains("/raw/branch/forgejo/README.md"));

    let fig = d
        .mirar_enlace("https://acs.figshare.com/articles/journal_contribution/x/35461350")
        .await
        .expect("Figshare");
    assert!(fig.url.contains("ndownloader.figshare.com/files/"));

    let hf = d
        .mirar_enlace("https://huggingface.co/openai-community/gpt2/blob/main/model.safetensors")
        .await
        .expect("Hugging Face");
    assert!(hf.url.contains("/resolve/main/model.safetensors"));
    assert_eq!(hf.sha256.as_deref().map(str::len), Some(64));

    let wc = d
        .mirar_enlace("https://commons.wikimedia.org/wiki/File:Example.jpg")
        .await
        .expect("Wikimedia Commons");
    assert!(wc.url.contains("upload.wikimedia.org"));

    let _ = std::fs::remove_dir_all(&estado);
}

#[tokio::test]
#[ignore = "prueba en vivo: descarga ISO libre >32 MiB en 4 partes con pausa/reanudacion y compara con 1 conexion"]
async fn en_vivo_iso_grande_partes_pausa_y_comparativa() {
    const URL_ISO: &str = "https://dl-cdn.alpinelinux.org/alpine/latest-stable/releases/aarch64/alpine-virt-3.25.1-aarch64.iso";
    const SHA_ISO: &str = "cf1d3e11b10a910f56c09f5c72209f895ad568cc1bf05518958c3d1675bd4ebd";
    const TAM_ISO: u64 = 106_985_472;

    // 1) Cuatro conexiones, pausa a mitad, reanudación tras reiniciar gestor y SHA-256.
    let (est4, dest4) = (dir_temporal("iso4"), dir_temporal("iso4-dest"));
    let d4 = Directas::nueva(&est4);
    let id4 = d4
        .agregar_con_huella(URL_ISO, Some("alpine-4p.iso"), dest4.clone(), Some(SHA_ISO))
        .expect("agregar 4p");
    let t0_4 = Instant::now();
    let mut pausado = false;
    for _ in 0..600 {
        if let Some(t) = d4.transferencias().into_iter().find(|t| t.infohash == id4) {
            if !pausado && t.progreso >= 25.0 && t.progreso < 90.0 {
                d4.pausar(&id4).expect("pausar");
                pausado = true;
                break;
            }
            if t.estado == EstadoDescarga::Completada {
                break;
            }
            if t.estado == EstadoDescarga::Error {
                panic!("fallo 4p antes de pausar: {:?}", d4.fallo(&id4));
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(pausado, "no alcanzó el 25% para pausar");
    let antes_pausa = bloquear(&d4.inner.estado)
        .entradas
        .iter()
        .find(|e| e.id == id4)
        .expect("entrada")
        .partes
        .clone();
    assert_eq!(antes_pausa.len(), MAX_PARTES, "debe haber 4 partes");
    let bytes_en_pausa: u64 = antes_pausa.iter().map(|p| p.descargado).sum();
    assert!(bytes_en_pausa > 0, "debe conservar avance al pausar");

    // Reiniciamos el gestor desde directas.json y reanudamos.
    drop(d4);
    let d4_re = Directas::nueva(&est4);
    d4_re.retomar(&id4).expect("retomar");
    let mut fin4 = None;
    for _ in 0..1200 {
        if let Some(t) = d4_re
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id4)
        {
            if t.estado == EstadoDescarga::Completada {
                fin4 = Some(t);
                break;
            }
            if t.estado == EstadoDescarga::Error {
                panic!("fallo 4p tras reanudar: {:?}", d4_re.fallo(&id4));
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let elapsed_4 = t0_4.elapsed();
    let t4 = fin4.expect("4p debe completar");
    let ruta4 = t4.ruta.expect("ruta 4p");
    assert_eq!(std::fs::metadata(&ruta4).expect("meta 4p").len(), TAM_ISO);
    assert_eq!(huella(&ruta4, "").expect("sha 4p"), SHA_ISO);

    // 2) Mismo archivo en cuatro conexiones seguidas (sin pausa) para medir velocidad real.
    let (est4s, dest4s) = (dir_temporal("iso4s"), dir_temporal("iso4s-dest"));
    let d4s = Directas::nueva(&est4s);
    let id4s = d4s
        .agregar_con_huella(
            URL_ISO,
            Some("alpine-4s.iso"),
            dest4s.clone(),
            Some(SHA_ISO),
        )
        .expect("agregar 4s");
    let t0_4s = Instant::now();
    let mut fin4s = None;
    for _ in 0..1200 {
        if let Some(t) = d4s
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id4s)
        {
            if t.estado == EstadoDescarga::Completada {
                fin4s = Some(t);
                break;
            }
            if t.estado == EstadoDescarga::Error {
                panic!("fallo 4s: {:?}", d4s.fallo(&id4s));
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let elapsed_4s = t0_4s.elapsed();
    let ruta4s = fin4s.expect("4s debe completar").ruta.expect("ruta 4s");
    assert_eq!(std::fs::metadata(&ruta4s).expect("meta 4s").len(), TAM_ISO);
    assert_eq!(huella(&ruta4s, "").expect("sha 4s"), SHA_ISO);

    // 3) Mismo archivo en una sola conexión (umbral > tamaño).
    let (est1, dest1) = (dir_temporal("iso1"), dir_temporal("iso1-dest"));
    let d1 = Directas::con_politica(&est1, PoliticaRed::PRODUCCION.con_umbral_partes(u64::MAX));
    let id1 = d1
        .agregar_con_huella(URL_ISO, Some("alpine-1p.iso"), dest1.clone(), Some(SHA_ISO))
        .expect("agregar 1p");
    let t0_1 = Instant::now();
    let mut fin1 = None;
    for _ in 0..1200 {
        if let Some(t) = d1.transferencias().into_iter().find(|t| t.infohash == id1) {
            if t.estado == EstadoDescarga::Completada {
                fin1 = Some(t);
                break;
            }
            if t.estado == EstadoDescarga::Error {
                panic!("fallo 1p: {:?}", d1.fallo(&id1));
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let elapsed_1 = t0_1.elapsed();
    let t1 = fin1.expect("1p debe completar");
    let ruta1 = t1.ruta.expect("ruta 1p");
    assert_eq!(std::fs::metadata(&ruta1).expect("meta 1p").len(), TAM_ISO);
    assert_eq!(huella(&ruta1, "").expect("sha 1p"), SHA_ISO);

    let mb = TAM_ISO as f64 / (1024.0 * 1024.0);
    println!(
        "ISO Alpine ({mb:.1} MiB, SHA-256 ok): 4 partes (pausa/reinicio en {bytes_en_pausa} B) = {:.2}s ({:.2} MiB/s) | 4 partes seguidas = {:.2}s ({:.2} MiB/s) | 1 conexión = {:.2}s ({:.2} MiB/s)",
        elapsed_4.as_secs_f64(),
        mb / elapsed_4.as_secs_f64(),
        elapsed_4s.as_secs_f64(),
        mb / elapsed_4s.as_secs_f64(),
        elapsed_1.as_secs_f64(),
        mb / elapsed_1.as_secs_f64(),
    );

    let _ = std::fs::remove_dir_all(&est4);
    let _ = std::fs::remove_dir_all(&dest4);
    let _ = std::fs::remove_dir_all(&est4s);
    let _ = std::fs::remove_dir_all(&dest4s);
    let _ = std::fs::remove_dir_all(&est1);
    let _ = std::fs::remove_dir_all(&dest1);
}

#[cfg(unix)]
#[tokio::test]
async fn carpeta_solo_lectura_espera_y_sigue_sola_al_recuperar_permisos() {
    use std::os::unix::fs::PermissionsExt;
    let payload = b"contenido-completo-tras-permisos";
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let _ = leer_peticion_http(&mut sock).await;
            let cab = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = sock.write_all(cab.as_bytes()).await;
            let _ = sock.write_all(payload).await;
        }
    });
    let (estado, destino) = (dir_temporal("ro"), dir_temporal("ro-dest"));
    std::fs::set_permissions(&destino, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/perm.bin"),
            Some("perm.bin"),
            destino.clone(),
        )
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.causa(&id), Some(CausaFallo::CarpetaSoloLectura));
    let msg = d.fallo(&id).expect("motivo");
    assert!(
        msg.contains("permiso") || msg.contains("solo lectura"),
        "{msg}"
    );

    // Al devolver permisos, sigue sola sin llamar a `retomar`.
    std::fs::set_permissions(&destino, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let fin = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read(fin.ruta.expect("ruta")).expect("leer"),
        payload
    );
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn volumen_externo_ausente_no_recrea_carpeta_en_disco_interno() {
    let estado = dir_temporal("vol-aus");
    let destino = PathBuf::from("/Volumes/UndaloadNoExisteT48/Descargas");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar("http://127.0.0.1:9/a.bin", Some("a.bin"), destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.causa(&id), Some(CausaFallo::VolumenDesconectado));
    assert!(
        d.fallo(&id)
            .unwrap_or_default()
            .contains("UndaloadNoExisteT48")
    );
    assert!(!Path::new("/Volumes/UndaloadNoExisteT48").exists());
    let _ = std::fs::remove_dir_all(&estado);
}

#[tokio::test]
async fn red_que_cae_y_vuelve_conserva_parcial_y_completa_sola() {
    use std::sync::atomic::AtomicUsize;
    let payload = b"0123456789abcdef0123456789ABCDEF";
    let cortes = Arc::new(AtomicUsize::new(0));
    let cortes_srv = Arc::clone(&cortes);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let req = leer_peticion_http(&mut sock).await.to_ascii_lowercase();
            let n = cortes_srv.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                // Entrega la mitad y corta (simula caída de wifi / reposo).
                let cab = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"r1\"\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = sock.write_all(cab.as_bytes()).await;
                let _ = sock.write_all(&payload[..16]).await;
            } else if n <= 3 {
                // Sigue caída durante los reintentos rápidos.
                drop(sock);
            } else if req.contains("range: bytes=16-") {
                // La red vuelve y retoma desde el byte 16.
                let resto = &payload[16..];
                let cab = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 16-31/{}\r\n\
                         Content-Length: {}\r\nETag: \"r1\"\r\nConnection: close\r\n\r\n",
                    payload.len(),
                    resto.len()
                );
                let _ = sock.write_all(cab.as_bytes()).await;
                let _ = sock.write_all(resto).await;
            } else {
                let cab = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"r1\"\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = sock.write_all(cab.as_bytes()).await;
                let _ = sock.write_all(payload).await;
            }
        }
    });
    let (estado, destino) = (dir_temporal("red-cae"), dir_temporal("red-cae-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(
            &format!("http://127.0.0.1:{port}/red.bin"),
            Some("red.bin"),
            destino.clone(),
        )
        .expect("agregar");
    let mut vio_espera = false;
    let mut fin = None;
    for _ in 0..300 {
        if let Some(t) = d.transferencias().into_iter().find(|t| t.infohash == id) {
            if t.estado == EstadoDescarga::Error {
                assert_eq!(d.causa(&id), Some(CausaFallo::Servidor));
                // Al volver la red se reintenta ya, sin agotar la espera.
                assert_eq!(d.reanudar_en_espera(), 0);
                d.hay_red();
                assert_ne!(d.transferencias()[0].estado, EstadoDescarga::Error);
                vio_espera = true;
            }
            if t.estado == EstadoDescarga::Completada {
                fin = Some(t);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        vio_espera,
        "debió entrar en espera automática por red caída"
    );
    let t = fin.expect("debió reanudarse sola y terminar");
    assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("leer"), payload);
    srv.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[test]
fn json_corrupto_se_respalda_al_arrancar() {
    let estado = dir_temporal("corrupto");
    let ruta = estado.join(ARCHIVO_ESTADO);
    std::fs::write(&ruta, b"{corrupto").expect("write");
    let d = Directas::nueva_para_pruebas(&estado);
    assert!(d.transferencias().is_empty());
    assert!(!ruta.exists());
    let respaldos = std::fs::read_dir(&estado)
        .expect("dir")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("corrupto"))
        .count();
    assert_eq!(respaldos, 1);
    let _ = std::fs::remove_dir_all(&estado);
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "crea y desmonta imágenes hdiutil APFS y exFAT"]
async fn discos_reales_apfs_lleno_y_exfat_solo_lectura_y_desconexion() {
    use std::process::Command;

    struct ImagenTmp {
        dir: PathBuf,
        mnt: PathBuf,
    }
    impl Drop for ImagenTmp {
        fn drop(&mut self) {
            let _ = Command::new("/usr/bin/hdiutil")
                .args(["detach", "-force"])
                .arg(&self.mnt)
                .status();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    // 1. APFS de 6 MiB lleno a mitad -> conserva .parcial y sigue sola al liberar espacio.
    let apfs = ImagenTmp {
        dir: dir_temporal("img-apfs"),
        mnt: dir_temporal("mnt-apfs"),
    };
    let dmg_apfs = apfs.dir.join("apfs.dmg");
    assert!(
        Command::new("/usr/bin/hdiutil")
            .args([
                "create",
                "-size",
                "8m",
                "-fs",
                "APFS",
                "-volname",
                "CazApfsT48",
                "-ov"
            ])
            .arg(&dmg_apfs)
            .status()
            .expect("hdiutil create apfs")
            .success()
    );
    assert!(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-mountpoint"])
            .arg(&apfs.mnt)
            .arg(&dmg_apfs)
            .status()
            .expect("hdiutil attach apfs")
            .success()
    );
    let relleno = apfs.mnt.join("relleno.bin");
    // Llena casi todo el volumen (deja ~1 MiB libre para un archivo de 2 MiB).
    let libre = espacio_libre_bytes(&apfs.mnt).expect("libre apfs");
    let ocupar = libre.saturating_sub(1024 * 1024);
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&relleno).expect("crear relleno");
        let bloque = vec![0x5a_u8; 256 * 1024];
        let mut escrito = 0u64;
        while escrito < ocupar {
            let n = (ocupar - escrito).min(bloque.len() as u64) as usize;
            if f.write_all(&bloque[..n]).is_err() {
                break;
            }
            escrito += n as u64;
        }
        let _ = f.sync_all();
    }

    let total = 2 * 1024 * 1024usize;
    let payload: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
    let payload_srv = Arc::new(payload.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let req = leer_peticion_http(&mut sock).await.to_ascii_lowercase();
            let range_hdr = req.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("range")
                    .then(|| v.trim().to_owned())
            });
            if let Some(r) = range_hdr
                && let Some(spec) = r.strip_prefix("bytes=")
                && let Some((a, _)) = spec.split_once('-')
            {
                let ini: usize = a.parse().unwrap_or(0).min(payload_srv.len());
                let resto = &payload_srv[ini..];
                let cab = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {ini}-{}/{}\r\n\
                         Content-Length: {}\r\nETag: \"apfs1\"\r\nConnection: close\r\n\r\n",
                    payload_srv.len() - 1,
                    payload_srv.len(),
                    resto.len()
                );
                let _ = sock.write_all(cab.as_bytes()).await;
                let _ = sock.write_all(resto).await;
            } else {
                let cab = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"apfs1\"\r\n\
                         Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    payload_srv.len()
                );
                let _ = sock.write_all(cab.as_bytes()).await;
                let _ = sock.write_all(&payload_srv).await;
            }
        }
    });

    let estado_apfs = dir_temporal("est-apfs");
    let d_apfs = Directas::nueva_para_pruebas(&estado_apfs);
    let id_apfs = d_apfs
        .agregar(
            &format!("http://127.0.0.1:{port}/apfs.bin"),
            Some("apfs.bin"),
            apfs.mnt.clone(),
        )
        .expect("agregar apfs");
    esperar_estado(&d_apfs, &id_apfs, EstadoDescarga::Error).await;
    assert_eq!(d_apfs.causa(&id_apfs), Some(CausaFallo::DiscoLleno));
    std::fs::remove_file(&relleno).expect("liberar espacio");
    let mut fin_apfs = None;
    for _ in 0..200 {
        if let Some(t) = d_apfs
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id_apfs)
            && t.estado == EstadoDescarga::Completada
        {
            fin_apfs = Some(t);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let fin_apfs = fin_apfs.unwrap_or_else(|| {
        panic!(
            "APFS no se reanudó sola: {:?} fallo={:?}",
            d_apfs.transferencias(),
            d_apfs.fallo(&id_apfs)
        )
    });
    assert_eq!(
        std::fs::read(fin_apfs.ruta.expect("ruta apfs")).expect("leer apfs"),
        payload
    );
    let _ = std::fs::remove_dir_all(&estado_apfs);
    drop(apfs);

    // 2. ExFAT real: detecta exfat, descarga sin preasignar, detecta solo lectura y EIO al desmontar.
    let exfat = ImagenTmp {
        dir: dir_temporal("img-exfat"),
        mnt: dir_temporal("mnt-exfat"),
    };
    let dmg_exfat = exfat.dir.join("exfat.dmg");
    assert!(
        Command::new("/usr/bin/hdiutil")
            .args([
                "create",
                "-size",
                "32m",
                "-fs",
                "MS-DOS",
                "-volname",
                "CAZEXFAT48",
                "-ov"
            ])
            .arg(&dmg_exfat)
            .status()
            .expect("create base")
            .success()
    );
    let attach_raw = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nomount"])
        .arg(&dmg_exfat)
        .output()
        .expect("attach nomount");
    let dev = String::from_utf8_lossy(&attach_raw.stdout)
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().next())
        .expect("dev")
        .to_owned();
    let list_out = Command::new("/usr/sbin/diskutil")
        .args(["list", &dev])
        .output()
        .expect("diskutil list");
    let slice = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .find(|l| l.contains("DOS_FAT"))
        .and_then(|l| l.split_whitespace().last())
        .expect("slice")
        .to_owned();
    assert!(
        Command::new("/usr/sbin/diskutil")
            .args([
                "eraseVolume",
                "ExFAT",
                "CAZEXFAT48",
                &format!("/dev/{slice}")
            ])
            .status()
            .expect("erase exfat")
            .success()
    );
    let _ = Command::new("/usr/bin/hdiutil")
        .args(["detach", &dev])
        .status();
    assert!(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-mountpoint"])
            .arg(&exfat.mnt)
            .arg(&dmg_exfat)
            .status()
            .expect("attach exfat")
            .success()
    );
    assert!(es_exfat(&exfat.mnt), "debe detectar el volumen exFAT real");
    assert!(carpeta_escribible(&exfat.mnt).is_ok());

    let estado_exfat = dir_temporal("est-exfat");
    let d_exfat = Directas::con_politica(
        &estado_exfat,
        PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024),
    );
    let id_exfat = d_exfat
        .agregar(
            &format!("http://127.0.0.1:{port}/exfat.bin"),
            Some("exfat.bin"),
            exfat.mnt.clone(),
        )
        .expect("agregar exfat");
    let fin_exfat = esperar_estado(&d_exfat, &id_exfat, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read(fin_exfat.ruta.expect("ruta exfat")).expect("leer exfat"),
        payload
    );

    // Solo lectura en exFAT real.
    let _ = Command::new("/usr/bin/hdiutil")
        .args(["detach", "-force"])
        .arg(&exfat.mnt)
        .status();
    assert!(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
            .arg(&exfat.mnt)
            .arg(&dmg_exfat)
            .status()
            .expect("attach exfat ro")
            .success()
    );
    assert_eq!(
        carpeta_escribible(&exfat.mnt),
        Err(CausaFallo::CarpetaSoloLectura)
    );
    let id_ro = d_exfat
        .agregar(
            &format!("http://127.0.0.1:{port}/exfat-ro.bin"),
            Some("exfat-ro.bin"),
            exfat.mnt.clone(),
        )
        .expect("agregar exfat ro");
    esperar_estado(&d_exfat, &id_ro, EstadoDescarga::Error).await;
    assert_eq!(d_exfat.causa(&id_ro), Some(CausaFallo::CarpetaSoloLectura));

    srv.abort();
    let _ = std::fs::remove_dir_all(&estado_exfat);
    drop(exfat);
}

#[test]
fn renombrar_sin_poder_guardarlo_deja_el_nombre_de_antes() {
    let estado = dir_temporal("renombrar-sin-guardar");
    let destino = dir_temporal("renombrar-sin-guardar-dest");
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar("https://descarga.invalid/c.bin", None, destino.clone())
        .expect("agregar");
    let archivo = destino.join("c.bin");
    std::fs::write(&archivo, b"datos").expect("archivo");
    let instantanea = {
        let mut st = bloquear(&d.inner.estado);
        st.entradas[0].ruta_final = Some(archivo.clone());
        st.entradas[0].estado = EstadoDescarga::Completada;
        serializar_estado(&st)
    };
    d.guardar(&instantanea).expect("guardar");
    let cerrada = crate::guardado::SoloLectura::en(&estado);
    d.renombrar(&id, "otro").expect_err("no se ha guardado");
    assert!(archivo.exists(), "sigue donde la lista dice");
    drop(cerrada);
    let nueva = d.renombrar(&id, "otro").expect("a la segunda");
    assert!(nueva.exists() && !archivo.exists());
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Lo cortado puede dar aún un paso, y no debe dar por fallado lo que ha venido detrás.
#[tokio::test]
async fn una_descarga_cortada_no_da_por_fallada_a_la_que_la_releva() {
    let (estado, destino) = (dir_temporal("releva"), dir_temporal("releva-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    // Sin red elegida no se lanza nada solo.
    d.con_interfaz(Some(RED_POR_ELEGIR.to_owned()));
    let id = d
        .agregar("http://127.0.0.1:9/a.bin", Some("a.bin"), destino.clone())
        .expect("agregar");
    for ya_lanzada in [false, true] {
        let seguir = Arc::new(tokio::sync::Notify::new());
        let cortada = tokio::spawn({
            let (d, id, seguir) = (d.clone(), id.clone(), seguir.clone());
            async move {
                seguir.notified().await;
                d.ejecutar_descarga(&id).await;
            }
        });
        {
            let mut st = bloquear(&d.inner.estado);
            // La que viene detrás ya consta como que baja, y a esta le sale mal.
            st.entradas[0].estado = EstadoDescarga::Descargando;
            st.entradas[0].url = "http://10.0.0.1/a.bin".to_owned();
            st.activas.insert(id.clone());
            if ya_lanzada {
                let otra = tokio::spawn(std::future::pending());
                st.tareas.insert(id.clone(), otra);
            } else {
                st.soltando.insert(id.clone(), cortada);
            }
        }
        seguir.notify_one();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let st = bloquear(&d.inner.estado);
        assert_eq!(st.entradas[0].estado, EstadoDescarga::Descargando);
        assert_eq!(st.entradas[0].fallo, None);
        assert!(st.activas.contains(&id));
        assert_eq!(st.tareas.contains_key(&id), ya_lanzada);
    }
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Un servidor con un archivo que contesta 403 a los rangos de más de `tope` bytes; con `vale` a
/// `false`, a todo. Cuenta lo que ha mandado.
struct Quisquilloso {
    url: String,
    datos: Arc<Vec<u8>>,
    mandado: Arc<AtomicU64>,
    vale: Arc<AtomicBool>,
    corta: Arc<AtomicU64>,
    tarea: JoinHandle<()>,
}

impl Quisquilloso {
    async fn abrir(largo: usize, tope: usize, etag: &'static str) -> Self {
        let datos = (0..largo).map(|i| (i * 31 % 251) as u8).collect();
        Self::con(datos, tope, etag).await
    }

    async fn con(datos: Vec<u8>, tope: usize, etag: &'static str) -> Self {
        let datos = Arc::new(datos);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let (mandado, vale) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(true)));
        // Tras mandar tantos bytes entre todas las conexiones, las corta.
        let corta = Arc::new(AtomicU64::new(u64::MAX));
        let suyo = (datos.clone(), mandado.clone(), vale.clone(), corta.clone());
        let tarea = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (datos, mandado, vale, corta) = suyo.clone();
                tokio::spawn(async move {
                    let peticion = leer_peticion_http(&mut sock).await.to_ascii_lowercase();
                    let rango = peticion
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .and_then(|r| r.split_once('-'))
                        .map(|(a, b)| {
                            let a = a.parse::<usize>().expect("inicio");
                            (a, b.trim().parse().unwrap_or(datos.len() - 1))
                        });
                    let prohibido = !vale.load(Ordering::SeqCst)
                        || rango.is_some_and(|(a, b)| b + 1 - a > tope);
                    if prohibido {
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                        return;
                    }
                    let (a, b) = rango.unwrap_or((0, datos.len() - 1));
                    let estado = if rango.is_some() {
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}",
                            datos.len()
                        )
                    } else {
                        "200 OK".to_owned()
                    };
                    let cabecera = format!(
                        "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nETag: {etag}\r\n\
                         Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        b + 1 - a
                    );
                    let _ = sock.write_all(cabecera.as_bytes()).await;
                    for trozo in datos[a..=b].chunks(16 * 1024) {
                        if mandado.load(Ordering::SeqCst) >= corta.load(Ordering::SeqCst)
                            || sock.write_all(trozo).await.is_err()
                        {
                            return;
                        }
                        mandado.fetch_add(trozo.len() as u64, Ordering::SeqCst);
                    }
                });
            }
        });
        Self {
            url: format!("http://127.0.0.1:{puerto}/grande.bin"),
            datos,
            mandado,
            vale,
            corta,
            tarea,
        }
    }
}

#[tokio::test]
async fn un_403_a_un_trozo_grande_no_es_un_enlace_caducado() {
    // aria2 #1627: el servidor no admite trozos grandes. Y el que no admite ninguno.
    for (que, tope) in [("tope", 6 << 20), ("ninguno", 0)] {
        let servidor = Quisquilloso::abrir(40 << 20, tope, "\"v1\"").await;
        let (estado, destino) = (dir_temporal(que), dir_temporal(&format!("{que}-dest")));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d
            .agregar(&servidor.url, None, destino.clone())
            .expect("alta");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == *servidor.datos, "{que}");
        servidor.tarea.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

/// Baja un trozo, lo para y lo deja a medias.
async fn a_medias(d: &Directas, servidor: &Quisquilloso, destino: &Path, bytes: u64) -> String {
    servidor.corta.store(bytes, Ordering::SeqCst);
    let id = d
        .agregar(&servidor.url, None, destino.to_path_buf())
        .expect("alta");
    for _ in 0..200 {
        if servidor.mandado.load(Ordering::SeqCst) >= bytes {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    d.pausar(&id).expect("pausar");
    servidor.corta.store(u64::MAX, Ordering::SeqCst);
    let ruta = d.transferencias()[0].ruta.clone().expect("a medias");
    assert!(std::fs::metadata(ruta).expect("a medias").len() > 0);
    id
}

#[tokio::test]
async fn si_ya_no_da_trozos_se_sigue_con_el_archivo_entero_sin_perder_lo_bajado() {
    let largo = 40 << 20;
    // Uno que se bajaba por partes y otro, pequeño, de seguido. Y otros dos de los que no se sabe la versión.
    for (que, largo, etag) in [
        ("partes", largo, "\"v1\""),
        ("seguido", largo / 4, "\"v1\""),
        ("partes-sin-version", largo, ""),
        ("seguido-sin-version", largo / 4, ""),
    ] {
        let servidor = Quisquilloso::abrir(largo, usize::MAX, etag).await;
        let (estado, destino) = (dir_temporal(que), dir_temporal(&format!("{que}-dest")));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = a_medias(&d, &servidor, &destino, largo as u64 / 2).await;
        // El mismo archivo en un servidor que ya no admite ningún trozo.
        servidor.tarea.abort();
        let otro = Quisquilloso::abrir(largo, 0, etag).await;
        {
            let mut st = bloquear(&d.inner.estado);
            st.entradas[0].url.clone_from(&otro.url);
        }
        d.retomar(&id).expect("seguir");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == *otro.datos, "{que}");
        otro.tarea.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

/// Sin `ETag`, fecha ni huella, y con el mismo tamaño, solo los bytes dicen que el archivo es otro.
#[tokio::test]
async fn si_el_archivo_ha_cambiado_sin_decirlo_no_se_mezclan_dos_versiones() {
    for (que, largo) in [("partes", 40_usize << 20), ("seguido", 10 << 20)] {
        let servidor = Quisquilloso::abrir(largo, usize::MAX, "").await;
        let nueva = (0..largo).map(|i| (i * 37 % 241) as u8).collect();
        let (estado, destino) = (dir_temporal(que), dir_temporal(&format!("{que}-dest")));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = a_medias(&d, &servidor, &destino, largo as u64 / 2).await;
        servidor.tarea.abort();
        let otro = Quisquilloso::con(nueva, usize::MAX, "").await;
        bloquear(&d.inner.estado).entradas[0]
            .url
            .clone_from(&otro.url);
        d.retomar(&id).expect("seguir");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == *otro.datos, "{que}: mezcla las dos");
        otro.tarea.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

#[tokio::test]
async fn si_es_el_mismo_basta_con_comparar_unos_tramos() {
    for (que, largo) in [("partes", 40_usize << 20), ("seguido", 10 << 20)] {
        let servidor = Quisquilloso::abrir(largo, usize::MAX, "").await;
        let (estado, destino) = (dir_temporal(que), dir_temporal(&format!("{que}-dest")));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = a_medias(&d, &servidor, &destino, largo as u64 / 2).await;
        let (antes, tenia) = (servidor.mandado.load(Ordering::SeqCst), d.bajado(&id));
        d.retomar(&id).expect("seguir");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == *servidor.datos, "{que}");
        let mandado = servidor.mandado.load(Ordering::SeqCst) - antes;
        // Lo que faltaba, los tramos y lo que iba de camino en cada conexión que se corta al repartirse el trabajo.
        let justo = largo as u64 - tenia + (8 << 20);
        assert!(mandado <= justo, "{que}: {mandado} de {justo}");
        servidor.tarea.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

#[tokio::test]
async fn un_403_a_todo_si_es_un_enlace_caducado_y_lo_bajado_se_queda() {
    let servidor = Quisquilloso::abrir(40 << 20, usize::MAX, "\"v1\"").await;
    let (estado, destino) = (dir_temporal("caduca"), dir_temporal("caduca-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let id = a_medias(&d, &servidor, &destino, 20 << 20).await;
    let antes = d.transferencias()[0].progreso;
    servidor.vale.store(false, Ordering::SeqCst);
    d.retomar(&id).expect("seguir");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert!(
        d.fallo(&id)
            .expect("motivo")
            .contains("no deja descargar con ese enlace"),
        "{:?}",
        d.fallo(&id)
    );
    assert!(d.transferencias()[0].progreso >= antes, "no se pierde nada");
    // Si vuelve a valer, sigue desde ahí.
    servidor.vale.store(true, Ordering::SeqCst);
    let mandado = servidor.mandado.load(Ordering::SeqCst);
    d.retomar(&id).expect("seguir");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(t.ruta.expect("ruta")).expect("leer") == *servidor.datos);
    let despues = servidor.mandado.load(Ordering::SeqCst) - mandado;
    assert!(despues < 30 << 20, "se ha vuelto a bajar: {despues}");
    servidor.tarea.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn al_cerrar_la_app_no_se_pierde_por_donde_iba_una_directa() {
    let servidor = Quisquilloso::abrir(60 << 20, usize::MAX, "\"v1\"").await;
    let (estado, destino) = (dir_temporal("cierre"), dir_temporal("cierre-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    // Se queda esperando a un servidor que no manda más, y en ese momento se cierra.
    servidor.corta.store(30 << 20, Ordering::SeqCst);
    let id = d
        .agregar(&servidor.url, None, destino.clone())
        .expect("alta");
    for _ in 0..200 {
        if servidor.mandado.load(Ordering::SeqCst) >= 30 << 20 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Lo mandado aún puede ir de camino, y con el Mac cargado tarda: se espera a que llegue.
    for _ in 0..500 {
        if d.transferencias()[0].progreso >= 47.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let inicio = Instant::now();
    d.cerrar().await;
    assert!(inicio.elapsed() < Duration::from_secs(3));
    drop(d);
    servidor.corta.store(u64::MAX, Ordering::SeqCst);
    let mandado = servidor.mandado.load(Ordering::SeqCst);
    let d = Directas::nueva_para_pruebas(&estado);
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(t.ruta.expect("ruta")).expect("leer") == *servidor.datos);
    let despues = servidor.mandado.load(Ordering::SeqCst) - mandado;
    // Lo que faltaba y, de cada una de las ocho conexiones, el trozo que tuviera a medias.
    assert!(
        despues < (30 + 8 + 2) << 20,
        "se ha vuelto a bajar de más: {despues}"
    );
    servidor.tarea.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Un servidor que atiende a `caben` a la vez y contesta 503 a las demás, como hace nginx. Da archivos de
/// `largo` bytes. Devuelve su puerto y cuántas ha rechazado.
async fn servidor_con_tope(
    caben: usize,
    largo: usize,
) -> (
    u16,
    Arc<std::sync::atomic::AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let puerto = escucha.local_addr().expect("addr").port();
    let (activas, rechazadas) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let r = rechazadas.clone();
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let (activas, r) = (activas.clone(), r.clone());
            tokio::spawn(async move {
                let _ = leer_peticion_http(&mut toma).await;
                let cabe = activas.fetch_add(1, Ordering::SeqCst) < caben;
                let respuesta = if cabe {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let cabecera = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n"
                    );
                    [cabecera.into_bytes(), vec![7; largo]].concat()
                } else {
                    r.fetch_add(1, Ordering::SeqCst);
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                };
                activas.fetch_sub(1, Ordering::SeqCst);
                let _ = toma.write_all(&respuesta).await;
            });
        }
    });
    (puerto, rechazadas, servidor)
}

/// Antes, con más de cuatro archivos en un servidor que admite cuatro, los demás gastaban sus reintentos y
/// se quedaban parados.
#[tokio::test(flavor = "multi_thread")]
async fn un_servidor_que_no_admite_tantas_las_da_todas_igual() {
    let (puerto, rechazadas, servidor) = servidor_con_tope(4, 1_000).await;
    let (estado, destino) = (dir_temporal("tope"), dir_temporal("tope-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    for i in 0..30 {
        let url = format!("http://127.0.0.1:{puerto}/f{i}.bin");
        d.agregar(&url, None, destino.clone()).expect("agregar");
    }
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        let filas = d.transferencias();
        assert!(
            filas.iter().all(|t| t.estado != EstadoDescarga::Error),
            "a ninguna le pasa nada: solo espera"
        );
        if filas.iter().all(|t| t.estado == EstadoDescarga::Completada) {
            break;
        }
        assert!(Instant::now() < limite, "no acaban");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let rechazadas = rechazadas.load(std::sync::atomic::Ordering::SeqCst);
    assert!(rechazadas <= 8, "se aprende lo que admite: {rechazadas}");
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Tras unas pequeñas se piden varias a la vez sin saber lo que miden. Si resultan grandes, siguen siendo
/// tres.
#[tokio::test(flavor = "multi_thread")]
async fn las_que_parecian_pequenas_y_son_grandes_esperan_su_turno() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let puerto = escucha.local_addr().expect("addr").port();
    let abiertas = Arc::new(AtomicUsize::new(0));
    let a = abiertas.clone();
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let a = a.clone();
            tokio::spawn(async move {
                let peticion = leer_peticion_http(&mut toma).await;
                if peticion.contains("/chica") {
                    let _ = toma
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola")
                        .await;
                    return;
                }
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {UMBRAL_PARTES_BYTES}\r\nConnection: close\r\n\r\n"
                );
                a.fetch_add(1, Ordering::SeqCst);
                let _ = toma.write_all(cabecera.as_bytes()).await;
                // Hasta que cuelgue.
                let _ = tokio::io::AsyncReadExt::read(&mut toma, &mut [0; 1]).await;
                a.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    let (estado, destino) = (dir_temporal("parecian"), dir_temporal("parecian-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let chica = d
        .agregar(
            &format!("http://127.0.0.1:{puerto}/chica.bin"),
            None,
            destino.clone(),
        )
        .expect("agregar");
    esperar_estado(&d, &chica, EstadoDescarga::Completada).await;
    for i in 0..8 {
        let url = format!("http://127.0.0.1:{puerto}/grande{i}.bin");
        d.agregar(&url, None, destino.clone()).expect("agregar");
    }
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    assert_eq!(abiertas.load(Ordering::SeqCst), MAX_CONCURRENTES);
    let bajando = |t: &&Transferencia| t.estado == EstadoDescarga::Descargando;
    assert_eq!(
        d.transferencias().iter().filter(bajando).count(),
        MAX_CONCURRENTES
    );
    drop(d);
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Veinte archivos del mismo servidor no son veinte conexiones: lo que cuesta abrir una se paga una vez.
#[tokio::test(flavor = "multi_thread")]
async fn las_pequenas_de_un_servidor_comparten_conexiones() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let puerto = escucha.local_addr().expect("addr").port();
    let conexiones = Arc::new(AtomicUsize::new(0));
    let c = conexiones.clone();
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            c.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                while !leer_peticion_http(&mut toma).await.is_empty() {
                    let _ = toma
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhola")
                        .await;
                }
            });
        }
    });
    let (estado, destino) = (dir_temporal("comparten"), dir_temporal("comparten-dest"));
    let d = Directas::nueva_para_pruebas(&estado);
    let ids: Vec<String> = (0..20)
        .map(|i| {
            let url = format!("http://127.0.0.1:{puerto}/f{i}.bin");
            d.agregar(&url, None, destino.clone()).expect("agregar")
        })
        .collect();
    for id in &ids {
        esperar_estado(&d, id, EstadoDescarga::Completada).await;
    }
    let abiertas = conexiones.load(Ordering::SeqCst);
    assert!(abiertas <= MAX_CON_PEQUENAS, "{abiertas} conexiones");
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Un servidor con rangos que da `datos` a trozos de 64 KiB con una pausa entre ellos, diciendo `version`.
/// Cuenta los bytes que da.
async fn servidor_con_rangos(
    datos: Arc<Vec<u8>>,
    version: &'static str,
) -> (
    String,
    Arc<std::sync::atomic::AtomicU64>,
    tokio::task::JoinHandle<()>,
) {
    use std::sync::atomic::{AtomicU64, Ordering};
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}/g.bin", escucha.local_addr().expect("addr"));
    let dados = Arc::new(AtomicU64::new(0));
    let d = dados.clone();
    let servidor = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let (datos, d) = (datos.clone(), d.clone());
            tokio::spawn(async move {
                let peticion = leer_peticion_http(&mut toma).await.to_ascii_lowercase();
                let total = datos.len();
                let rango = peticion.split("range: bytes=").nth(1).and_then(|r| {
                    let (a, b) = r.lines().next()?.split_once('-')?;
                    Some((
                        a.parse::<usize>().ok()?,
                        b.trim().parse().unwrap_or(total - 1),
                    ))
                });
                let (a, b) = rango.unwrap_or((0, total - 1));
                let estado = if rango.is_some() {
                    format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}")
                } else {
                    "200 OK".to_owned()
                };
                let cabecera = format!(
                    "HTTP/1.1 {estado}\r\nETag: \"{version}\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    b + 1 - a
                );
                let _ = toma.write_all(cabecera.as_bytes()).await;
                for trozo in datos[a..=b].chunks(64 * 1024) {
                    if toma.write_all(trozo).await.is_err() {
                        return;
                    }
                    d.fetch_add(trozo.len() as u64, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            });
        }
    });
    (url, dados, servidor)
}

/// Uno grande se baja de todos los sitios a la vez, pero solo de los que tienen lo mismo.
#[tokio::test(flavor = "multi_thread")]
async fn uno_grande_se_baja_de_todos_los_espejos_que_dan_lo_mismo() {
    use std::sync::atomic::Ordering;
    let bueno: Arc<Vec<u8>> = Arc::new((0..6_000_000_u32).map(|i| (i * 7 % 251) as u8).collect());
    let malo = Arc::new(vec![9_u8; bueno.len()]);
    let huella = sha256_bytes(&bueno);
    // Sin huella, el que dice otra versión no da ni un byte que se guarde. Con ella basta con comprobar
    // al final: si uno miente, se empieza de nuevo de uno en uno.
    for (con_huella, version_del_malo) in [(false, "otra"), (true, "v1")] {
        let (principal, de_uno, s1) = servidor_con_rangos(bueno.clone(), "v1").await;
        let (igual, de_otro, s2) = servidor_con_rangos(bueno.clone(), "v1").await;
        let (distinto, _, s3) = servidor_con_rangos(malo.clone(), version_del_malo).await;
        let (estado, destino) = (dir_temporal("espejos"), dir_temporal("espejos-dest"));
        let politica = PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1 << 20);
        let d = Directas::con_politica(&estado, politica);
        let id = d
            .agregar_con_espejos(
                &principal,
                &[igual, distinto],
                None,
                destino.clone(),
                con_huella.then_some(huella.as_str()),
            )
            .expect("agregar");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == *bueno, "con huella: {con_huella}");
        assert!(de_uno.load(Ordering::SeqCst) > 0);
        assert!(de_otro.load(Ordering::SeqCst) > 0, "también del espejo");
        for s in [s1, s2, s3] {
            s.abort();
        }
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

/// Dar de alta muchas seguidas no espera al disco por cada una, y al volver de la llamada ya consta.
#[tokio::test(flavor = "multi_thread")]
async fn un_alta_consta_al_momento_sin_esperar_a_las_demas() {
    let (estado, destino) = (
        dir_temporal("altas-juntas"),
        dir_temporal("altas-juntas-dest"),
    );
    let d = Directas::nueva_para_pruebas(&estado);
    d.con_interfaz(Some(RED_POR_ELEGIR.to_owned()));
    for i in 0..40 {
        let url = format!("https://descarga.invalid/{i}.bin");
        let id = d.agregar(&url, None, destino.clone()).expect("agregar");
        let guardado = std::fs::read_to_string(estado.join(ARCHIVO_ESTADO)).expect("leer");
        assert!(guardado.contains(&id), "{i}");
    }
    drop(d);
    let otra = Directas::nueva_para_pruebas(&estado);
    otra.con_interfaz(Some(RED_POR_ELEGIR.to_owned()));
    assert_eq!(otra.transferencias().len(), 40);
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Las que aguardan dentro empiezan por el orden en que llegaron a la cola, y no por el de alta.
#[tokio::test]
async fn dentro_empiezan_por_su_turno() {
    let (estado, destino) = (dir_temporal("turno"), dir_temporal("turno-dest"));
    // Admite y no contesta: ninguna acaba.
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let d = Directas::nueva_para_pruebas(&estado);
    d.a_la_vez(Some(1));
    let ids = ["a", "b", "c"].map(|n| {
        d.que_no_empiece(true)
            .agregar(
                &format!("http://127.0.0.1:{puerto}/{n}.bin"),
                None,
                destino.clone(),
            )
            .expect("alta")
    });
    for i in [2, 1, 0] {
        d.retomar(&ids[i]).expect("a la cola");
    }
    esperar_estado(&d, &ids[2], EstadoDescarga::Descargando).await;
    d.pausar(&ids[2]).expect("pausa");
    esperar_estado(&d, &ids[1], EstadoDescarga::Descargando).await;
    let primera = d
        .transferencias()
        .into_iter()
        .find(|t| t.infohash == ids[0]);
    assert_eq!(primera.map(|t| t.estado), Some(EstadoDescarga::EnCola));
    drop((d, escucha));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Se mueve por fuera la carpeta con algo a medias. Al abrir no se vuelve a bajar desde el principio sin decirlo, y si
/// vuelve sigue por donde iba.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_iba_a_medias_y_ya_no_esta_no_empieza_de_cero_sin_decirlo() {
    use std::sync::atomic::Ordering;
    let base = std::env::temp_dir().join(format!("undaload-directa-ida-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (bajadas, otra) = (base.join("bajadas"), base.join("otra"));
    std::fs::create_dir_all(&bajadas).expect("base");
    let datos: Arc<Vec<u8>> = Arc::new((0..3_000_000_u32).map(|i| (i * 7 % 251) as u8).collect());
    let (url, dados, servidor) = servidor_con_rangos(datos.clone(), "v1").await;
    let estado = base.join("estado");
    let gestor = Directas::nueva_para_pruebas(&estado);
    let id = gestor
        .agregar(&url, Some("g.bin"), bajadas.clone())
        .expect("alta");
    for _ in 0..500 {
        if gestor.transferencias()[0].progreso > 20.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    gestor.pausar(&id).expect("pausar");
    let antes = esperar_estado(&gestor, &id, EstadoDescarga::Pausada).await;
    assert!(antes.progreso > 20.0 && antes.progreso < 100.0);
    drop(gestor);
    // Como si se hubiera cerrado mientras bajaba.
    let lista = estado.join(ARCHIVO_ESTADO);
    let guardada = std::fs::read_to_string(&lista).expect("lista");
    let bajando = guardada.replace(
        &format!("\"{}\"", EstadoDescarga::Pausada.id()),
        &format!("\"{}\"", EstadoDescarga::Descargando.id()),
    );
    assert_ne!(guardada, bajando);
    std::fs::write(&lista, bajando).expect("lista");

    std::fs::rename(&bajadas, &otra).expect("mover");
    std::fs::create_dir_all(&bajadas).expect("la hace la app al abrir");
    let gestor = Directas::nueva_para_pruebas(&estado);
    let parada = esperar_estado(&gestor, &id, EstadoDescarga::Error).await;
    assert!((parada.progreso - antes.progreso).abs() < 1.0, "{parada:?}");
    let fallo = gestor.fallo(&id).expect("lo dice");
    assert!(fallo.contains("ya no está en su sitio"), "{fallo}");
    assert_eq!(std::fs::read_dir(&bajadas).expect("leer").count(), 0);

    std::fs::remove_dir(&bajadas).expect("vacía");
    std::fs::rename(&otra, &bajadas).expect("devolver");
    dados.store(0, Ordering::SeqCst);
    gestor.retomar(&id).expect("seguir");
    esperar_estado(&gestor, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(bajadas.join("g.bin")).expect("leer") == *datos);
    let otra_vez = dados.load(Ordering::SeqCst);
    assert!(
        otra_vez < datos.len() as u64 * 9 / 10,
        "ha bajado {otra_vez}"
    );
    servidor.abort();
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que se cuenta, a qué se espera y si hace falta otro enlace, con cada código que puede contestar un servidor. Una
/// prueba por código.
mod cada_codigo {
    use super::*;

    async fn responde(codigo: u16, dice: &str, causa: Option<CausaFallo>, perdido: bool) {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/a.iso", escucha.local_addr().expect("addr"));
        let pedidas = Arc::new(AtomicUsize::new(0));
        let p = pedidas.clone();
        let servidor = tokio::spawn(async move {
            while let Ok((mut toma, _)) = escucha.accept().await {
                let _ = leer_peticion_http(&mut toma).await;
                p.fetch_add(1, Ordering::SeqCst);
                let no = format!(
                    "HTTP/1.1 {codigo} No\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno"
                );
                let _ = toma.write_all(no.as_bytes()).await;
            }
        });
        let nombre = format!("codigo-{codigo}");
        let (estado, destino) = (dir_temporal(&nombre), dir_temporal(&format!("{nombre}-a")));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d.agregar(&url, None, destino.clone()).expect("agregar");
        let motivo = al_pararse(&d, &id).await;
        assert_eq!(motivo, dice, "{codigo}");
        assert_eq!(d.causa(&id), causa, "{codigo}: a qué espera");
        assert_eq!(d.perdido(&id), perdido, "{codigo}: hace falta otro enlace");
        assert!(!crate::salud::sin_conexion(&motivo), "sí hay red: {motivo}");
        // Solo se repite lo que se arregla esperando, y solo de eso se dice que sigue.
        let veces = pedidas.load(Ordering::SeqCst);
        assert_eq!(veces > 1, causa.is_some(), "{codigo}: {veces} veces");
        assert_eq!(crate::salud::sigue_sola(&motivo), causa.is_some());
        servidor.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    /// Con el proxy de la persona caído también sigue sola, y se sabe: ni se pide reintentar ni se da por perdida.
    #[test]
    fn la_que_espera_al_proxy_sigue_sola() {
        use undaload_sources::net::proxy::Fallo;
        for f in [
            Fallo::NoContesta,
            Fallo::NoSeEncuentra,
            Fallo::PideCuenta,
            Fallo::MalaCuenta,
            Fallo::NoLoEs,
            Fallo::DeCasaConVpn,
        ] {
            let motivo = descarga::espera_a_su_proxy(f.dicho());
            assert!(crate::salud::espera_a_la_red(&motivo), "{motivo}");
            assert!(crate::salud::sin_conexion(&motivo), "{motivo}");
        }
    }

    /// Lo que dice al pararse. Antes lo intenta varias veces, cada vez más despacio.
    async fn al_pararse(d: &Directas, id: &str) -> String {
        for _ in 0..600 {
            let parada = |t: &Transferencia| t.estado == EstadoDescarga::Error;
            if d.transferencias().iter().any(parada) {
                return d.fallo(id).expect("motivo");
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no se para: {:?}", d.transferencias());
    }

    macro_rules! codigos {
        ($($prueba:ident: $codigo:literal, $dice:literal, $causa:expr, $perdido:literal;)*) => {$(
            #[tokio::test]
            async fn $prueba() {
                responde($codigo, $dice, $causa, $perdido).await;
            }
        )*};
    }

    const ESPERA: Option<CausaFallo> = Some(CausaFallo::Servidor);

    codigos! {
        el_400: 400, "El servidor ha contestado con un error 400", None, false;
        el_401: 401, "El servidor no deja descargar con ese enlace (error 401)", None, true;
        el_402: 402, "El servidor ha contestado con un error 402", None, false;
        el_403: 403, "El servidor no deja descargar con ese enlace (error 403)", None, true;
        el_404: 404, "El archivo no está en ese enlace (error 404)", None, true;
        el_405: 405, "El servidor ha contestado con un error 405", None, false;
        el_408: 408, "El servidor falla ahora (error 408); seguirá sola en cuanto pueda.", ESPERA, false;
        el_410: 410, "El archivo no está en ese enlace (error 410)", None, true;
        el_418: 418, "El servidor ha contestado con un error 418", None, false;
        el_425: 425, "El servidor falla ahora (error 425); seguirá sola en cuanto pueda.", ESPERA, false;
        el_429: 429, "El servidor pide ir más despacio; seguirá sola dentro de un rato.", ESPERA, false;
        el_451: 451, "El servidor no puede darlo por motivos legales (error 451)", None, false;
        el_500: 500, "El servidor falla ahora (error 500); seguirá sola en cuanto pueda.", ESPERA, false;
        el_501: 501, "El servidor ha contestado con un error 501", None, false;
        el_502: 502, "El servidor falla ahora (error 502); seguirá sola en cuanto pueda.", ESPERA, false;
        el_503: 503, "El servidor falla ahora (error 503); seguirá sola en cuanto pueda.", ESPERA, false;
        el_504: 504, "El servidor falla ahora (error 504); seguirá sola en cuanto pueda.", ESPERA, false;
        el_505: 505, "El servidor ha contestado con un error 505", None, false;
        el_507: 507, "El servidor falla ahora (error 507); seguirá sola en cuanto pueda.", ESPERA, false;
        el_522: 522, "El servidor falla ahora (error 522); seguirá sola en cuanto pueda.", ESPERA, false;
    }

    /// Si el servidor dice cuánto hay que esperar, se dice a qué hora se vuelve a probar, y no se le insiste antes.
    #[tokio::test]
    async fn uno_que_pide_una_pausa_larga() {
        for (codigo, dice) in [
            (429, "El servidor pide ir más despacio; seguirá sola."),
            (503, "El servidor falla ahora (error 503); seguirá sola."),
        ] {
            let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let url = format!("http://{}/a.iso", escucha.local_addr().expect("addr"));
            let pedidas = Arc::new(AtomicUsize::new(0));
            let p = pedidas.clone();
            let servidor = tokio::spawn(async move {
                while let Ok((mut toma, _)) = escucha.accept().await {
                    let _ = leer_peticion_http(&mut toma).await;
                    p.fetch_add(1, Ordering::SeqCst);
                    let no = format!(
                        "HTTP/1.1 {codigo} No\r\nRetry-After: 900\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = toma.write_all(no.as_bytes()).await;
                }
            });
            let (estado, destino) = (dir_temporal("pausa"), dir_temporal("pausa-a"));
            let d = Directas::nueva_para_pruebas(&estado);
            let id = d.agregar(&url, None, destino.clone()).expect("agregar");
            let antes = descarga::hora_dentro_de(Duration::from_secs(900));
            let motivo = al_pararse(&d, &id).await;
            let despues = descarga::hora_dentro_de(Duration::from_secs(900));
            let vale = [antes, despues].map(|hora| format!("{dice} Próximo intento: {hora}."));
            assert!(vale.contains(&motivo), "{motivo}");
            assert_eq!(d.causa(&id), ESPERA);
            assert!(crate::salud::sigue_sola(&motivo));
            assert_eq!(pedidas.load(Ordering::SeqCst), 1);
            servidor.abort();
            let _ = std::fs::remove_dir_all(&estado);
            let _ = std::fs::remove_dir_all(&destino);
        }
    }

    /// Nadie escucha en ese puerto: el servidor no contesta, y la red está bien.
    #[tokio::test]
    async fn uno_que_rechaza_la_conexion() {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/a.iso", escucha.local_addr().expect("addr"));
        drop(escucha);
        let (estado, destino) = (dir_temporal("sin-nadie"), dir_temporal("sin-nadie-a"));
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d.agregar(&url, None, destino.clone()).expect("agregar");
        let motivo = al_pararse(&d, &id).await;
        assert_eq!(motivo, CausaFallo::Servidor.mensaje_usuario(None));
        assert_eq!(d.causa(&id), ESPERA);
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    /// A un servidor que pide calma no se le insiste cada medio minuto; a uno que se corta, sí se vuelve pronto.
    #[test]
    fn la_espera_crece_mas_con_un_servidor_que_falla() {
        let segundos = |causa, n| espera_reintento(Some(causa), n).as_secs();
        let de = |causa| [1, 2, 5, 9, 40].map(|n| segundos(causa, n));
        assert_eq!(de(CausaFallo::RedCaida), [2, 4, 30, 30, 30]);
        assert_eq!(de(CausaFallo::Servidor), [5, 10, 80, 300, 300]);
    }
}

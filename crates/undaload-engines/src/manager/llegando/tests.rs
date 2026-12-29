use super::*;
use crate::manager::pruebas::{con_ed2k_en, leer_peticion};
use crate::manager::verdad::web;
use crate::store::{Descarga, Store};
use std::io::Write as _;
use std::time::Instant;

async fn trozo(url: &str, rango: &str) -> Vec<u8> {
    let r = reqwest::Client::new()
        .get(url)
        .header("Range", format!("bytes={rango}"))
        .send()
        .await
        .expect("contesta");
    assert_eq!(r.status(), 206);
    r.bytes().await.expect("datos").to_vec()
}

/// A quien salta al final de una que va despacio se le trae antes ese sitio, sin esperar a lo de en medio.
#[tokio::test]
async fn una_de_una_web_se_ve_mientras_baja_y_se_adelanta_lo_que_se_mira() {
    let base = std::env::temp_dir().join(format!("undaload-llegando-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    let m = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_directas_de_prueba(&base.join("directas"));
    const TOTAL: u64 = 48_000_000;
    let (url, _) = web(TOTAL as usize);
    let id = m
        .en_pausa(true)
        .agregar_directa(&url, Some("obra.mp4"), Some(base.clone()))
        .expect("alta");
    let espera = m.emitir(&id, 0).await.err().map(|e| e.to_string());
    assert!(espera.is_some_and(|e| e.contains("Aún no ha llegado")));
    // Bastante grande para ir por varias conexiones; a este paso tardaría cuarenta segundos.
    let tope = std::num::NonZeroU32::new(1_200_000);
    m.fijar_limites(
        &id,
        crate::rqbit::LimitesTorrent {
            bajada: tope,
            subida: None,
        },
    )
    .await
    .expect("límite");
    m.retomar(&id).await.expect("seguir");
    let limite = Instant::now() + Duration::from_secs(10);
    let emision = loop {
        match m.emitir(&id, 0).await {
            Ok(e) => break e,
            Err(e) => assert!(Instant::now() < limite, "{e}"),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let lo_de = |desde: u64, cuanto: u64| format!("{desde}-{}", desde + cuanto - 1);
    let principio = trozo(emision.url(), &lo_de(0, 50_000)).await;
    assert_eq!(principio.len(), 50_000);
    let antes = Instant::now();
    let final_ = trozo(emision.url(), &lo_de(TOTAL - 60_000, 60_000)).await;
    assert_eq!(final_.len(), 60_000);
    let tardo = antes.elapsed();
    assert!(tardo < Duration::from_secs(8), "{tardo:?}");
    let filas = m.directas_instancia().expect("webs").transferencias();
    assert!(filas[0].progreso < 60.0, "{}", filas[0].progreso);
    // La tira cuenta lo del principio y lo del final.
    let tira = m.detalle(&id).await.expect("ficha").tira;
    assert!(
        tira[0].hay > 0.0 && tira[tira.len() - 1].hay > 0.0 && tira[tira.len() * 3 / 8].hay < 1.0
    );
    m.pausar(&id).await.expect("pausa");
    let _ = std::fs::remove_dir_all(base);
}

/// De eD2k solo se da lo comprobado, y a quien llega al final de eso se le da lo siguiente en cuanto está.
#[tokio::test]
async fn una_de_ed2k_se_ve_por_trozos_comprobados() {
    const TROZO: usize = 9_728_000;
    let base = std::env::temp_dir().join(format!("undaload-medias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    std::fs::write(base.join("001.part"), vec![7_u8; TROZO * 2]).expect("a medias");
    let hay = Arc::new(Mutex::new(0_usize));
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    let (cuantos, carpeta) = (hay.clone(), base.display().to_string());
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            let Some(_) = leer_peticion(&mut flujo) else {
                continue;
            };
            let hay = *cuantos.lock().expect("trozos");
            let estado = |n: usize| if n < hay { "complete" } else { "pending" };
            let cuerpo = serde_json::json!({ "download": {
                "hash": "a".repeat(32), "name": "obra.avi", "size_bytes": TROZO * 2,
                "directory": carpeta, "part_file_name": "001.part",
                "progress": { "parts": [{ "state": estado(0) }, { "state": estado(1) }] },
            }})
            .to_string();
            let _ = write!(
                flujo,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
        }
    });
    let m = con_ed2k_en(
        EngineManager::nueva(Store::en_memoria().expect("base")),
        puerto,
    )
    .await;
    let hash = "a".repeat(32);
    m.store()
        .alta(&Descarga {
            infohash: hash.clone(),
            nombre: "obra.avi".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 10.0,
            tamano: Some(TROZO as u64 * 2),
            ruta: None,
        })
        .expect("alta");
    let no = m.emitir(&hash, 0).await.err().map(|e| e.to_string());
    assert!(no.is_some_and(|e| e.contains("principio")));
    *hay.lock().expect("trozos") = 1;
    let emision = m.emitir(&hash, 0).await.expect("se ve");
    let url = emision.url().to_owned();
    assert_eq!(trozo(&url, "0-99").await, [7; 100]);
    let siguiente = format!("{}-{}", TROZO - 10, TROZO + 9);
    let mirando = tokio::spawn(async move { trozo(&url, &siguiente).await });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!mirando.is_finished(), "lo que falta se espera");
    *hay.lock().expect("trozos") = 2;
    assert_eq!(mirando.await.expect("llega"), [7; 20]);
    let _ = std::fs::remove_dir_all(base);
}

//! Encontrar teles y ponerles algo, con dos de mentira que viven en este Mac y se portan bien y mal.

use undaload_encierro as _;

#[path = "comun/teles.rs"]
mod teles;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use teles::{Falsa, Manera, de_google, del_estandar, destinos};
use undaload_engines::emision::Emision;
use undaload_engines::manager::EngineManager;
use undaload_engines::para_tele::{self, Encargo, Flujo, Para, ParaTele};
use undaload_engines::store::{Descarga, Store};
use undaload_engines::tele::{Clase, Destinos, Estado, Fase, Hallazgo, Mando, Tele, buscar};
use undaload_engines::{EngineKind, EstadoDescarga};

/// Busca hasta que se cumpla `que`.
async fn hallar(donde: Destinos, que: impl Fn(&Hallazgo) -> bool) -> Hallazgo {
    let (envia, mut llega) = tokio::sync::mpsc::unbounded_channel();
    let _busca = buscar(Some(donde), move |h| {
        let _ = envia.send(h);
    });
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let h = llega.recv().await.expect("sigue buscando");
            if que(&h) {
                return h;
            }
        }
    })
    .await
    .expect("aparece")
}

async fn la_de(google: Option<&Falsa>, estandar: Option<&Falsa>) -> Tele {
    let h = hallar(destinos(google, estandar).await, |h| !h.teles.is_empty()).await;
    h.teles[0].clone()
}

async fn hasta(m: &Mando, que: impl Fn(&Estado) -> bool) -> Estado {
    let limite = Instant::now() + Duration::from_secs(25);
    loop {
        let e = m.estado();
        if que(&e) {
            return e;
        }
        assert!(Instant::now() < limite, "no llega: {e:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn hasta_que(que: impl Fn() -> bool) {
    let limite = Instant::now() + Duration::from_secs(10);
    while !que() {
        assert!(Instant::now() < limite, "no llega");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Un vídeo que no hace falta convertir. No se decodifica aquí: basta con que llegue entero.
struct Video {
    carpeta: PathBuf,
    emision: Emision,
}

impl Drop for Video {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

async fn video(nombre: &str) -> Video {
    let carpeta =
        std::env::temp_dir().join(format!("undaload-teles-{nombre}-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join("Película.mp4");
    std::fs::write(&ruta, vec![9_u8; 300_000]).expect("vídeo");
    let motores = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let id = ruta.display().to_string();
    motores
        .store()
        .alta(&Descarga {
            infohash: id.clone(),
            nombre: "Película".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(id.clone()),
        })
        .expect("alta");
    let emision = motores.emitir(&id, 0).await.expect("emite");
    Video { carpeta, emision }
}

async fn preparar(v: &Video, tele: &Tele, desde: f64) -> ParaTele {
    let flujo = |numero, codec: &str| Flujo {
        numero,
        codec: codec.into(),
        perfil: Some("High".into()),
        luz: None,
    };
    let encargo = Encargo {
        imagen: Some(flujo(0, "h264")),
        sonido: Some(flujo(1, "aac")),
        sonido_primero: true,
        desde,
        duracion: Some(3_600.0),
        para: Para {
            admite: tele.que_admite().await,
            quien: tele.quien(),
            ..Para::default()
        },
        ..Encargo::default()
    };
    para_tele::preparar(&v.emision.origen(), &encargo, None, &|_, _| {})
        .await
        .expect("vale tal cual")
}

#[tokio::test(flavor = "multi_thread")]
async fn se_encuentran_las_dos_y_una_que_habla_ambos_idiomas_sale_una_vez() {
    let google = de_google("Salón", "Chromecast Ultra", Manera::default()).await;
    let otra = del_estandar("[LG] webOS TV OLED65B9", Manera::default()).await;
    let g = la_de(Some(&google), None).await;
    assert_eq!(
        (g.nombre.as_str(), g.modelo.as_str()),
        ("Salón", "Chromecast Ultra")
    );
    assert_eq!(g.clase, Clase::Tele);
    let e = la_de(None, Some(&otra)).await;
    assert_eq!(e.nombre, "LG webOS TV OLED65B9");
    // Las dos están en 127.0.0.1: para la app son el mismo aparato.
    let h = hallar(destinos(Some(&google), Some(&otra)).await, |h| h.asentada).await;
    assert_eq!(h.teles.len(), 1);
    assert_eq!(h.teles[0].id, g.id);
    assert_eq!(h.traba, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn las_que_se_portan_mal_al_presentarse_no_salen_ni_llevan_a_otro_sitio() {
    // Si alguien llama aquí, es que se ha ido adonde decía la tele y no adonde estaba.
    let trampa = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("trampa");
    let puerto = trampa.local_addr().expect("dirección").port();
    let han_llamado = Arc::new(Mutex::new(false));
    let apunta = han_llamado.clone();
    tokio::spawn(async move {
        while trampa.accept().await.is_ok() {
            *apunta.lock().expect("apunta") = true;
        }
    });
    let enorme = format!("<root>{}</root>", "<a>x</a>".repeat(200_000));
    let malas = [
        Manera {
            ubicacion: Some(format!("http://localhost:{puerto}/d.xml")),
            ..Manera::default()
        },
        Manera {
            ubicacion: Some("http://192.0.2.7/d.xml".into()),
            ..Manera::default()
        },
        Manera {
            ubicacion: Some("file:///etc/hosts".into()),
            ..Manera::default()
        },
        Manera {
            descripcion: Some(enorme),
            ..Manera::default()
        },
        Manera {
            descripcion: Some("<root><device>".into()),
            ..Manera::default()
        },
        Manera {
            a_medias: true,
            ..Manera::default()
        },
    ];
    let mut busquedas = tokio::task::JoinSet::new();
    for manera in malas {
        busquedas.spawn(async move {
            let falsa = del_estandar("Mala", manera.clone()).await;
            let h = hallar(destinos(None, Some(&falsa)).await, |h| h.asentada).await;
            (manera, h)
        });
    }
    while let Some(r) = busquedas.join_next().await {
        let (manera, h) = r.expect("busca");
        assert!(h.teles.is_empty(), "{manera:?}");
    }
    assert!(
        !*han_llamado.lock().expect("apunta"),
        "se ha ido adonde no era"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn al_cerrar_la_lista_se_deja_de_preguntar() {
    let oye = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("oído");
    let std::net::SocketAddr::V4(donde) = oye.local_addr().expect("dirección") else {
        unreachable!("es IPv4")
    };
    let mut d = destinos(None, None).await;
    d.ssdp = donde;
    let busca = buscar(Some(d), |_| {});
    let mut buf = [0; 2048];
    let (n, _) = tokio::time::timeout(Duration::from_secs(5), oye.recv_from(&mut buf))
        .await
        .expect("pregunta")
        .expect("lee");
    assert!(buf[..n].starts_with(b"M-SEARCH * HTTP/1.1\r\n"));
    drop(busca);
    tokio::time::sleep(Duration::from_millis(50)).await;
    while oye.try_recv_from(&mut buf).is_ok() {}
    let mas = tokio::time::timeout(Duration::from_secs(4), oye.recv_from(&mut buf)).await;
    assert!(mas.is_err(), "sigue preguntando con la lista cerrada");
}

#[tokio::test(flavor = "multi_thread")]
async fn en_una_de_google_se_ve_se_maneja_y_se_apaga_al_soltarla() {
    let falsa = de_google("Salón", "Chromecast", Manera::default()).await;
    let tele = la_de(Some(&falsa), None).await;
    let v = video("google").await;
    let lista = preparar(&v, &tele, 600.0).await;
    let m = Mando::de(&tele);
    let e = hasta(&m, |e| e.fase == Fase::Conectada).await;
    assert!((e.volumen.expect("lo deja mover") - 30.0).abs() < 0.5);
    m.poner(lista.puesta(7, "Película", 600.0, Some(3_600.0), true));
    let e = hasta(&m, |e| e.fase == Fase::Viendose).await;
    assert_eq!(e.numero, 7);
    assert!((600.0..605.0).contains(&e.tiempo), "{e:?}");
    falsa.mirar(|d| {
        let (_, codigo, tipo, cuanto) = d.pedidas[0].clone();
        assert_eq!((codigo, tipo.as_str(), cuanto), (200, "video/mp4", 300_000));
    });
    m.sonar(false);
    hasta(&m, |e| e.pausa).await;
    m.ir_a(1_200.0);
    hasta(&m, |e| (e.tiempo - 1_200.0).abs() < 1.0).await;
    m.sonar(true);
    hasta(&m, |e| !e.pausa && e.tiempo > 1_200.5).await;
    m.volumen(55.0);
    m.callar(true);
    hasta_que(|| falsa.mirar(|d| d.callada && d.volumen > 0.5)).await;
    // Otra cosa en la misma tele: el final de la primera no es el de la segunda.
    m.poner(lista.puesta(8, "Película", 900.0, Some(3_600.0), true));
    let e = hasta(&m, |e| e.numero == 8 && e.fase != Fase::Cargando).await;
    assert_eq!(e.fase, Fase::Viendose);
    m.despedirse(Duration::from_secs(5));
    let limite = Instant::now() + Duration::from_secs(5);
    while !falsa.mirar(|d| d.ha_hecho("CLOSE")) {
        assert!(Instant::now() < limite, "no se despide");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    falsa.mirar(|d| {
        assert!((d.volumen - 0.55).abs() < 0.01 && d.callada);
        assert!(d.ha_hecho("STOP"), "{:?}", d.ordenes);
        assert!(!d.en_marcha);
    });
    let url = lista.url().to_owned();
    drop(lista);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(reqwest::get(url).await.is_err(), "ya no se sirve nada");
}

#[tokio::test(flavor = "multi_thread")]
async fn en_una_del_estandar_se_ve_se_maneja_y_se_apaga_al_soltarla() {
    let falsa = del_estandar("LG", Manera::default()).await;
    let tele = la_de(None, Some(&falsa)).await;
    let v = video("estandar").await;
    let lista = preparar(&v, &tele, 600.0).await;
    let m = Mando::de(&tele);
    m.poner(lista.puesta(3, "Tú & yo", 600.0, Some(3_600.0), true));
    // Empieza de cero y se le lleva a su segundo.
    let e = hasta(&m, |e| e.fase == Fase::Viendose && e.tiempo >= 600.0).await;
    assert_eq!((e.numero, e.volumen), (3, Some(20.0)));
    hasta(&m, |e| (601.0..606.0).contains(&e.tiempo)).await;
    falsa.mirar(|d| {
        assert!(d.puestas[0].contains("<dc:title>Tú &amp; yo</dc:title>"));
        assert!(d.puestas[0].contains("DLNA.ORG_OP=01"));
        assert!(d.ha_hecho("Seek"));
    });
    m.sonar(false);
    hasta(&m, |e| e.pausa).await;
    m.sonar(true);
    hasta(&m, |e| !e.pausa).await;
    m.ir_a(100.0);
    hasta(&m, |e| (100.0..104.0).contains(&e.tiempo)).await;
    m.volumen(35.0);
    hasta_que(|| falsa.mirar(|d| d.volumen > 30.0)).await;
    m.despedirse(Duration::from_secs(8));
    falsa.mirar(|d| {
        assert!((d.volumen - 35.0).abs() < 0.01);
        assert_eq!(d.ordenes.last().map(String::as_str), Some("Stop"));
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn aunque_le_cueste_saltar_no_empieza_por_el_principio() {
    let maneras = [
        Manera {
            no_salta: 2,
            ..Manera::default()
        },
        Manera {
            salta_lento: 4_000,
            ..Manera::default()
        },
    ];
    for manera in maneras {
        let falsa = del_estandar("LG", manera).await;
        let tele = la_de(None, Some(&falsa)).await;
        let v = video("salto").await;
        let lista = preparar(&v, &tele, 600.0).await;
        let m = Mando::de(&tele);
        m.poner(lista.puesta(1, "Película", 600.0, Some(3_600.0), true));
        let e = hasta(&m, |e| e.fase == Fase::Viendose).await;
        assert!(e.tiempo >= 600.0, "{e:?}");
        hasta(&m, |e| (601.0..610.0).contains(&e.tiempo)).await;
        assert!(falsa.mirar(|d| d.segundo >= 600.0));
    }
}

/// Enciende una de cada, les pone lo mismo y mira en qué acaba.
async fn acaba_en(manera: Manera, que: Fase) {
    let v = video(&format!("acaba-{que:?}")).await;
    let google = de_google("Salón", "Chromecast", manera.clone()).await;
    let otra = del_estandar("LG", manera).await;
    let teles = [
        la_de(Some(&google), None).await,
        la_de(None, Some(&otra)).await,
    ];
    for tele in teles {
        let lista = preparar(&v, &tele, 0.0).await;
        let m = Mando::de(&tele);
        m.poner(lista.puesta(1, "Película", 0.0, Some(3_600.0), true));
        let e = hasta(&m, |e| e.fase == que).await;
        assert_eq!(e.numero, 1, "{}", tele.nombre);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn si_no_puede_con_el_formato_lo_dice() {
    let manera = Manera {
        rechaza: 1,
        ..Manera::default()
    };
    acaba_en(manera, Fase::NoAdmite).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn si_se_apaga_se_nota() {
    let manera = Manera {
        se_apaga: Some(1_500),
        ..Manera::default()
    };
    acaba_en(manera, Fase::Perdida).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn si_otro_pone_algo_no_se_le_quita() {
    let manera = Manera {
        la_usan: Some(1_500),
        ..Manera::default()
    };
    acaba_en(manera, Fase::Ocupada).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn si_la_paran_con_el_mando_se_sabe() {
    let manera = Manera {
        la_paran: Some(1_500),
        ..Manera::default()
    };
    acaba_en(manera, Fase::Parada).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cuando_acaba_ha_acabado() {
    let v = video("final").await;
    let manera = Manera {
        acaba: Some(3_598.0),
        ..Manera::default()
    };
    let google = de_google("Salón", "Chromecast", manera.clone()).await;
    let otra = del_estandar("LG", manera).await;
    for tele in [
        la_de(Some(&google), None).await,
        la_de(None, Some(&otra)).await,
    ] {
        let lista = preparar(&v, &tele, 3_595.0).await;
        let m = Mando::de(&tele);
        m.poner(lista.puesta(1, "Película", 3_595.0, Some(3_600.0), true));
        hasta(&m, |e| e.fase == Fase::Viendose).await;
        hasta(&m, |e| e.fase == Fase::Acabada).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quien_manda_un_mensaje_imposible_se_le_deja() {
    let manera = Manera {
        enorme: true,
        ..Manera::default()
    };
    let falsa = de_google("Salón", "Chromecast", manera).await;
    let tele = la_de(Some(&falsa), None).await;
    let m = Mando::de(&tele);
    hasta(&m, |e| e.fase == Fase::Perdida).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn otro_aparato_en_el_sitio_de_la_tele_no_recibe_nada() {
    let mut falsa = de_google("Salón", "Chromecast", Manera::default()).await;
    let tele = la_de(Some(&falsa), None).await;
    let m = Mando::de(&tele);
    hasta(&m, |e| e.fase == Fase::Conectada).await;
    m.despedirse(Duration::from_secs(5));
    // Se apaga y otro coge su dirección y su nombre, pero no puede tener su certificado.
    falsa.apagar();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let oye = loop {
        match tokio::net::TcpListener::bind(("127.0.0.1", falsa.puerto)).await {
            Ok(oye) => break oye,
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    };
    let impostora = teles::google_en(oye, "Salón", "Chromecast", Manera::default()).await;
    let m = Mando::de(&tele);
    hasta(&m, |e| e.fase == Fase::Perdida).await;
    impostora.mirar(|d| assert_eq!(d.ordenes, Vec::<String>::new()));
}

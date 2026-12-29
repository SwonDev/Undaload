//! Lo que ha hecho perder datos a otras apps: mover por fuera la carpeta de descargas, y los torrents con archivos
//! vacíos entre los demás.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::pruebas::opciones_local_aislada;
use super::verdad::web;
use super::{EnDisco, EngineManager, Panorama};
use crate::directa::Directas;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::rqbit::{LimitesTorrent, RqbitEngine};
use crate::store::{Descarga, Store};

fn casa(nombre: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("undaload-pierde-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("bajadas")).expect("base");
    base.canonicalize().expect("base")
}

fn abrir(base: &Path) -> EngineManager {
    let store = Store::abrir(&base.join("datos.sqlite")).expect("store");
    let m = EngineManager::nueva(store)
        .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
    *m.inner.directas.lock().expect("directas") =
        Some(Directas::nueva_para_pruebas(&base.join("directas")));
    m
}

/// Lo que hay dentro, con su fecha: si alguien escribe encima, se nota.
fn hay_en(carpeta: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut hay = BTreeMap::new();
    let mut por_mirar = vec![carpeta.to_path_buf()];
    while let Some(una) = por_mirar.pop() {
        for e in std::fs::read_dir(una).into_iter().flatten().flatten() {
            let ruta = e.path();
            if ruta.is_dir() {
                por_mirar.push(ruta);
                continue;
            }
            let fecha = e.metadata().and_then(|m| m.modified()).expect("fecha");
            let suya = ruta.strip_prefix(carpeta).expect("dentro").to_path_buf();
            hay.insert(suya, (std::fs::read(&ruta).expect("leer"), fecha));
        }
    }
    hay
}

fn sin_fecha(hay: &BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) -> BTreeMap<PathBuf, Vec<u8>> {
    let suyo =
        |(ruta, (bytes, _)): (&PathBuf, &(Vec<u8>, SystemTime))| (ruta.clone(), bytes.clone());
    hay.iter().map(suyo).collect()
}

async fn hasta(m: &EngineManager, que: &str, vale: impl Fn(&Panorama) -> bool) -> Panorama {
    let limite = Instant::now() + Duration::from_secs(40);
    loop {
        let p = m.panorama().await.expect("panorama");
        if vale(&p) {
            return p;
        }
        assert!(
            Instant::now() < limite,
            "{que}: {:?} {:?} {:?}",
            p.filas,
            p.en_disco,
            p.filas
                .iter()
                .map(|f| m.motivo_fallo(&f.infohash))
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

fn fila<'a>(p: &'a Panorama, id: &str) -> Option<&'a Transferencia> {
    p.filas.iter().find(|f| f.infohash == id)
}

/// Cuánto lleva bajado. Mientras se mira el disco, el motor da por progreso lo que lleva mirado, y de uno recién pedido
/// llega al final sin haber bajado nada.
fn va(p: &Panorama, id: &str) -> f64 {
    fila(p, id).map_or(0.0, |f| if f.comprobando { 0.0 } else { f.progreso })
}

/// Quien da `obra` entera, y a quién llamar.
async fn quien_da(
    base: &Path,
    obra: &Path,
    formato: librqbit::TorrentFormat,
) -> (RqbitEngine, String, Vec<u8>, SocketAddr) {
    let bytes = crate::importar::ejemplo::torrent_de(obra, formato).await;
    let suya = base.join("de-otro");
    std::fs::create_dir_all(&suya).expect("carpeta");
    let emisor = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
        .await
        .expect("emisor");
    let id = emisor
        .agregar_bytes_en(bytes.clone(), Some(obra), true, None)
        .await
        .expect("alta");
    assert!(emisor.esperar_comprobacion(&id).await.expect("entero"));
    let donde = SocketAddr::from(([127, 0, 0, 1], emisor.puerto_escucha().expect("puerto")));
    (emisor, id, bytes, donde)
}

fn frenar(emisor: &RqbitEngine, id: &str, bps: u32) {
    let limites = LimitesTorrent {
        bajada: None,
        subida: NonZeroU32::new(bps),
    };
    emisor.limitar(id, limites).expect("límite");
}

/// Lo pide a `quien` y queda en la lista.
async fn pedir(m: &EngineManager, bytes: Vec<u8>, quien: SocketAddr) -> String {
    let motor = m.rqbit().await.expect("motor");
    let id = motor
        .agregar_bytes_en(bytes, None, false, Some(vec![quien]))
        .await
        .expect("alta");
    let ficha = Descarga {
        infohash: id.clone(),
        nombre: "Obra".into(),
        motor: EngineKind::Rqbit,
        estado: EstadoDescarga::Descargando,
        progreso: 0.0,
        tamano: None,
        ruta: motor.carpeta_de(&id).map(|c| c.display().to_string()),
    };
    m.store().alta(&ficha).expect("ficha");
    id
}

fn datos(byte: u8, largo: usize) -> Vec<u8> {
    (0..largo)
        .map(|i| byte.wrapping_add((i / 7) as u8))
        .collect()
}

/// FDM quitó de su lista miles de entradas al no encontrar su carpeta. Aquí no se va ninguna, se dice qué falta, no se
/// crea nada donde estaba y, al devolverla o al decir dónde está una, siguen todas con lo que llevaban.
#[tokio::test(flavor = "multi_thread")]
async fn mover_por_fuera_la_carpeta_no_quita_ninguna_ni_las_baja_otra_vez() {
    for devolverla in [true, false] {
        let base = casa(if devolverla { "vuelve" } else { "senala" });
        let (bajadas, otra) = (base.join("bajadas"), base.join("otro sitio"));
        let m = abrir(&base);
        // Un torrent entero, otro a medias y una de una web.
        let entera = base.join("origen/Entera");
        let a_medias = base.join("origen/Obra");
        for c in [&entera, &a_medias] {
            std::fs::create_dir_all(c).expect("origen");
        }
        std::fs::write(entera.join("uno.bin"), datos(1, 200_000)).expect("uno");
        std::fs::write(a_medias.join("a.bin"), datos(2, 1_500_000)).expect("a");
        std::fs::write(a_medias.join("b.bin"), datos(3, 1_500_000)).expect("b");
        let v1 = librqbit::TorrentFormat::V1;
        let (dan, hecho, bytes, quien) = quien_da(&base, &entera, v1).await;
        pedir(&m, bytes, quien).await;
        let otro = base.join("otro");
        std::fs::create_dir_all(&otro).expect("otro");
        let (lento, mitad, bytes, quien) = quien_da(&otro, &a_medias, v1).await;
        frenar(&lento, &mitad, 300_000);
        pedir(&m, bytes, quien).await;
        let (url, _) = web(50_000);
        let directa = m
            .agregar_directa(&url, Some("web.bin"), None)
            .expect("directa");
        let p = hasta(&m, "tenerlas", |p| {
            va(p, &hecho) >= 100.0 && va(p, &directa) >= 100.0 && va(p, &mitad) > 25.0
        })
        .await;
        let llevaba = fila(&p, &mitad).expect("está").progreso;
        assert!(llevaba < 90.0, "tenía que ir a medias: {llevaba}");
        let p = hasta(&m, "que conste", |p| p.terminaron.len() >= 2).await;
        let historial = p.terminaron;
        m.cerrar().await;
        dan.session().stop().await;
        drop(m);

        std::fs::rename(&bajadas, &otra).expect("mover");
        let estaba = hay_en(&otra);
        let todas = [&hecho, &mitad, &directa];
        let falta = |p: &Panorama, id: &str| p.en_disco.get(id) == Some(&EnDisco::Falta);
        for vez in 1..3 {
            let m = abrir(&base);
            let p = hasta(&m, "echarlas en falta", |p| {
                todas.iter().all(|id| falta(p, id))
            })
            .await;
            assert_eq!(
                p.filas.len().max(m.store().listar().expect("lista").len()),
                3
            );
            for id in todas {
                assert!(m.store().obtener(id).expect("leer").is_some(), "vez {vez}");
            }
            assert_eq!(p.terminaron, historial, "vez {vez}");
            let motivo = m.motivo_fallo(&mitad).expect("dice qué le pasa");
            assert!(motivo.contains("ya no está en su sitio"), "{motivo}");
            // La reparación de cada minuto tampoco empieza de cero.
            m.reparar().await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(hay_en(&bajadas).is_empty(), "vez {vez}: ha creado archivos");
            m.cerrar().await;
        }

        let m = abrir(&base);
        hasta(&m, "echarlas en falta", |p| {
            todas.iter().all(|id| falta(p, id))
        })
        .await;
        let suya = if devolverla {
            let _ = std::fs::remove_dir_all(&bajadas);
            std::fs::rename(&otra, &bajadas).expect("devolver");
            &bajadas
        } else {
            // Basta con señalar una.
            let queda = m.usar_carpeta(&hecho, &otra).await.expect("está ahí");
            assert_eq!(queda.con_ella.len(), 2, "{queda:?}");
            &otra
        };
        let limite = Instant::now() + Duration::from_secs(40);
        loop {
            m.reparar().await;
            let p = m.panorama().await.expect("panorama");
            let sigue = fila(&p, &mitad).is_some_and(|f| {
                f.estado == EstadoDescarga::Descargando && !f.comprobando && f.progreso > 0.0
            });
            if p.en_disco.is_empty() && sigue {
                break;
            }
            assert!(
                Instant::now() < limite,
                "{:?} {:?} {:?}",
                p.filas,
                p.en_disco,
                m.motivo_fallo(&mitad)
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Al devolverla se comprueban los dos torrents, cada uno a su paso: el entero puede acabar después.
        let p = hasta(&m, "que la entera siga entera", |p| {
            va(p, &hecho) >= 100.0 && va(p, &directa) >= 100.0
        })
        .await;
        // Se comprueba por piezas: la que iba por la mitad no cuenta.
        let sigue = va(&p, &mitad);
        assert!(sigue > llevaba - 5.0, "{sigue} de {llevaba}");
        // Lo terminado es lo mismo que había, sin tocarlo.
        let ahora = hay_en(suya);
        for (ruta, visto) in estaba.iter().filter(|(r, _)| !r.starts_with("Obra")) {
            assert!(ahora.get(ruta) == Some(visto), "{}", ruta.display());
        }
        frenar(&lento, &mitad, 0);
        let motor = m.rqbit().await.expect("motor");
        assert!(motor.llamar_a(&mitad, &[quien]));
        hasta(&m, "acabar la que iba a medias", |p| {
            fila(p, &mitad).is_some_and(Transferencia::terminada)
        })
        .await;
        for (nombre, byte) in [("a.bin", 2), ("b.bin", 3)] {
            let hay = std::fs::read(suya.join("Obra").join(nombre)).expect("leer");
            assert!(hay == datos(byte, 1_500_000), "{nombre}");
        }
        m.cerrar().await;
        lento.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Transmission se saltaba los archivos vacíos al guardar por dónde iba, y al volver a abrir daba a cada uno el nombre
/// de otro: leía y escribía donde no era.
#[tokio::test(flavor = "multi_thread")]
async fn los_archivos_vacios_de_un_torrent_no_descolocan_a_los_demas() {
    const SUYOS: [(&str, usize); 8] = [
        ("0-vacío", 0),
        ("1-a.bin", 600_000),
        ("2-vacío", 0),
        ("3-vacío", 0),
        ("4-b.bin", 500_000),
        ("dentro/5-vacío", 0),
        ("dentro/6-c.bin", 700_000),
        ("dentro/7-vacío", 0),
    ];
    for (caso, formato) in [
        ("v1", librqbit::TorrentFormat::V1),
        ("v2", librqbit::TorrentFormat::V2),
    ] {
        let base = casa(&format!("vacios-{caso}"));
        let (bajadas, otra) = (base.join("bajadas"), base.join("otra"));
        let obra = base.join("origen/Obra");
        std::fs::create_dir_all(obra.join("dentro")).expect("origen");
        std::fs::create_dir_all(&otra).expect("otra");
        for (i, (nombre, largo)) in SUYOS.into_iter().enumerate() {
            std::fs::write(obra.join(nombre), datos(i as u8, largo)).expect(nombre);
        }
        let original = sin_fecha(&hay_en(&obra));
        let (emisor, id, bytes, quien) = quien_da(&base, &obra, formato).await;
        // Despacio: con el Mac cargado, una vuelta puede tardar segundos.
        frenar(&emisor, &id, 120_000);

        let m = abrir(&base);
        pedir(&m, bytes, quien).await;
        let rutas = async |m: &EngineManager| {
            let detalle = m.rqbit().await.expect("motor").detalle(&id);
            let archivos = detalle.expect("detalle").archivos.into_iter();
            archivos.map(|a| (a.indice, a.ruta)).collect::<Vec<_>>()
        };
        let p = hasta(&m, "ir a medias", |p| va(p, &id) > 25.0).await;
        let llevaba = fila(&p, &id).expect("está").progreso;
        assert!(llevaba < 95.0, "{caso}: tenía que ir a medias");
        let eran = rutas(&m).await;
        assert_eq!(eran.len(), SUYOS.len(), "{caso}: {eran:?}");
        m.cerrar().await;
        drop(m);

        // A medias, que es cuando se guarda por dónde va cada archivo.
        let m = abrir(&base);
        let p = hasta(&m, "volver a abrir", |p| va(p, &id) > 0.0).await;
        let sigue = va(&p, &id);
        assert!(sigue > llevaba - 5.0, "{caso}: {sigue} de {llevaba}");
        assert_eq!(rutas(&m).await, eran, "{caso}: al abrir a medias");
        frenar(&emisor, &id, 0);
        let motor = m.rqbit().await.expect("motor");
        let limite = Instant::now() + Duration::from_secs(20);
        while !motor.llamar_a(&id, &[quien]) {
            assert!(Instant::now() < limite, "{caso}: no arranca");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        drop(motor);
        let entera = |p: &Panorama| fila(p, &id).is_some_and(Transferencia::terminada);
        hasta(&m, "acabar", entera).await;
        // Desde aquí no hay nadie que lo dé: si volviera a bajar algo, no acabaría.
        emisor.session().stop().await;
        let hecha = hay_en(&bajadas.join("Obra"));
        assert!(sin_fecha(&hecha) == original, "{caso}: {:?}", hecha.keys());
        assert_eq!(
            hay_en(&bajadas).len(),
            SUYOS.len(),
            "{caso}: hay algo fuera"
        );
        m.cerrar().await;
        drop(m);

        let m = abrir(&base);
        hasta(&m, "volver a abrir entera", entera).await;
        assert_eq!(rutas(&m).await, eran, "{caso}: al abrir entera");
        assert!(
            hay_en(&bajadas.join("Obra")) == hecha,
            "{caso}: se ha escrito"
        );

        m.mover_datos(&id, &otra).await.expect("mudar");
        hasta(&m, "mudarla", entera).await;
        assert_eq!(rutas(&m).await, eran, "{caso}: al mudarla");
        assert!(hay_en(&bajadas).is_empty(), "{caso}: se ha quedado algo");
        let mudada = hay_en(&otra.join("Obra"));
        assert!(
            sin_fecha(&mudada) == original,
            "{caso}: {:?}",
            mudada.keys()
        );
        m.cerrar().await;
        drop(m);

        let m = abrir(&base);
        hasta(&m, "abrirla en su sitio nuevo", entera).await;
        assert_eq!(rutas(&m).await, eran, "{caso}: al abrirla mudada");
        assert!(
            hay_en(&otra.join("Obra")) == mudada,
            "{caso}: se ha escrito"
        );
        assert!(
            hay_en(&bajadas).is_empty(),
            "{caso}: ha vuelto a la de antes"
        );
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

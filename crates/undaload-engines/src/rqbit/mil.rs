//! Lo que cuestan mil torrents a los que nadie pide nada. Cada caso, en su proceso:
//!
//! ```sh
//! cargo test --release -p undaload-engines --lib -- --exact rqbit::mil::compartiendo --ignored --nocapture
//! ```

use std::path::Path;
use std::time::{Duration, Instant};

use super::pruebas::carpeta_prueba;
use super::*;

const CUANTOS: usize = 1_000;
/// Como una película de 1 GB con piezas de 1 MiB: es lo que ocupa saber la huella de cada una.
const PIEZAS: usize = 1_024;
const PIEZA: usize = 16 << 10;

/// Megas de memoria, segundos de procesador, millones de instrucciones y despertares de este proceso.
pub(crate) fn uso() -> [f64; 4] {
    // SAFETY: la llamada solo escribe en una estructura propia, a cero y del tipo que pide.
    let uso = unsafe {
        let mut uso: libc::rusage_info_v4 = std::mem::zeroed();
        let donde = (&raw mut uso).cast();
        let leido = libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, donde);
        assert_eq!(leido, 0, "proc_pid_rusage");
        uso
    };
    [
        uso.ri_phys_footprint as f64 / 1e6,
        (uso.ri_user_time + uso.ri_system_time) as f64 * 125.0 / 3.0 / 1e9,
        uso.ri_instructions as f64 / 1e6,
        uso.ri_interrupt_wkups as f64,
    ]
}

/// Un torrent con todo ya en su sitio. El contenido es el mismo en todos y solo cambia el nombre: en APFS, mil copias
/// ocupan lo que una.
fn torrent(carpeta: &Path, i: usize, huellas: &[u8], rastreadores: &[String]) -> Vec<u8> {
    let nombre = format!("Obra {i:04}.mkv");
    std::fs::copy(carpeta.join("contenido"), carpeta.join(&nombre)).expect("copia");
    let mut t = format!(
        "d4:infod6:lengthi{}e4:name{}:{nombre}12:piece lengthi{PIEZA}e6:pieces{}:",
        PIEZAS * PIEZA,
        nombre.len(),
        huellas.len()
    )
    .into_bytes();
    t.extend_from_slice(huellas);
    t.extend_from_slice(b"ee");
    if rastreadores.is_empty() {
        return t;
    }
    bencode::con_rastreadores(&t, rastreadores).expect("rastreadores")
}

/// Tres puertos en los que no escucha nadie.
fn caidos() -> Vec<String> {
    let puerto = || {
        let suyo = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        suyo.local_addr().expect("dirección").port()
    };
    (0..3)
        .map(|_| format!("http://127.0.0.1:{}/announce", puerto()))
        .collect()
}

async fn medir(caso: &str, cuantos: usize, parados: bool, rastreadores: &[String]) {
    crate::banco::EN_MARCHA.store(true, std::sync::atomic::Ordering::Relaxed);
    let carpeta = carpeta_prueba(&format!("mil-{caso}"));
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let contenido: Vec<u8> = (0..PIEZAS * PIEZA).map(|i| (i % 251) as u8).collect();
    std::fs::write(carpeta.join("contenido"), &contenido).expect("contenido");
    let huellas: Vec<u8> = contenido.chunks(PIEZA).flat_map(sha1).collect();
    drop(contenido);
    let abrir = async || {
        // Como en la app, con DHT y rastreadores, pero sin salir de este Mac.
        let red = OpcionesRed {
            interfaz: Some("lo0".to_owned()),
            ..OpcionesRed::default()
        };
        let sesion = carpeta.join(".sesion");
        RqbitEngine::persistente_con_red_y_bloqueo(&carpeta, sesion, red, None)
            .await
            .expect("motor")
    };
    let motor = abrir().await;
    for i in 0..cuantos {
        let t = torrent(&carpeta, i, &huellas, rastreadores);
        let id = motor
            .agregar_sobre_datos(t, &carpeta, None)
            .await
            .expect("alta");
        if !parados {
            motor.retomar(&id).await.expect("retomar");
        }
    }
    let quiere = if parados {
        EstadoDescarga::Pausada
    } else {
        EstadoDescarga::Completada
    };
    let esperar = async |motor: &RqbitEngine| {
        let empieza = Instant::now();
        while motor.listar().iter().filter(|t| t.estado == quiere).count() < cuantos {
            assert!(empieza.elapsed() < Duration::from_secs(300), "no acaban");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        empieza.elapsed()
    };
    esperar(&motor).await;
    let [recien, ..] = uso();
    println!("MIL: {caso}: recién añadidos {recien:.0} MB");
    motor.session().stop().await;
    drop(motor);
    // Como se queda un día cualquiera: abiertos de la vez anterior.
    let empieza = Instant::now();
    let motor = abrir().await;
    esperar(&motor).await;
    println!("MIL: {caso}: abrir {:.1?}", empieza.elapsed());
    // Lo que se les pide a todos cada segundo con la ventana a la vista.
    let ids: Vec<String> = motor.listar().into_iter().map(|t| t.infohash).collect();
    let antes = uso();
    for id in &ids {
        assert!(motor.es_privado(id) || motor.session().get(hash_o_id(id).expect("id")).is_some());
    }
    println!(
        "MIL: {caso}: preguntar por cada uno, {:.2} Minstr",
        uso()[2] - antes[2]
    );
    tokio::time::sleep(Duration::from_secs(20)).await;
    let antes = uso();
    tokio::time::sleep(Duration::from_secs(20)).await;
    let ahora = uso();
    let cada = |i: usize| (ahora[i] - antes[i]) / 20.0;
    println!(
        "MIL: {caso}: en reposo {:.0} MB, {:.2} % de un núcleo, {:.1} Minstr/s, {:.1} despertares/s",
        ahora[0],
        cada(1) * 100.0,
        cada(2),
        cada(3)
    );
    motor.session().stop().await;
    drop(motor);
    if cuantos > 0 {
        vuelta_del_gestor(caso, cuantos, &carpeta, &ids).await;
    }
    let _ = std::fs::remove_dir_all(&carpeta);
}

/// Lo que hace la app con todos cada vez que pregunta: cada segundo si algo baja.
async fn vuelta_del_gestor(caso: &str, cuantos: usize, carpeta: &Path, ids: &[String]) {
    const VUELTAS: usize = 10;
    let store = crate::store::Store::abrir(&carpeta.join("undaload.db")).expect("base");
    for (i, id) in ids.iter().enumerate() {
        let suya = crate::store::Descarga {
            infohash: id.clone(),
            nombre: format!("Obra {i:04}.mkv"),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some((PIEZAS * PIEZA) as u64),
            ruta: Some(
                carpeta
                    .join(format!("Obra {i:04}.mkv"))
                    .display()
                    .to_string(),
            ),
        };
        store.alta(&suya).expect("alta");
    }
    let gestor = crate::manager::EngineManager::nueva(store)
        .con_rqbit_persistente(carpeta, &carpeta.join(".sesion"));
    let empieza = Instant::now();
    loop {
        let p = gestor.panorama().await.expect("panorama");
        if p.filas.len() == cuantos && !p.filas.iter().any(|f| f.comprobando) {
            break;
        }
        assert!(empieza.elapsed() < Duration::from_secs(300), "no abren");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let (antes, empieza) = (uso(), Instant::now());
    for _ in 0..VUELTAS {
        gestor.panorama().await.expect("panorama");
    }
    println!(
        "MIL: {caso}: cada vuelta del gestor, {:.1} Minstr y {:.0?}",
        (uso()[2] - antes[2]) / VUELTAS as f64,
        empieza.elapsed() / VUELTAS as u32
    );
}

fn sha1(trozo: &[u8]) -> [u8; 20] {
    use sha1::Digest as _;
    sha1::Sha1::digest(trozo).into()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "mide, no comprueba"]
async fn ninguno() {
    medir("ninguno", 0, true, &[]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "mide, no comprueba"]
async fn parados() {
    medir("parados", CUANTOS, true, &[]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "mide, no comprueba"]
async fn compartiendo() {
    medir("compartiendo", CUANTOS, false, &[]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "mide, no comprueba"]
async fn con_rastreadores_caidos() {
    medir("con tres caídos", CUANTOS, false, &caidos()).await;
}

/// Comprobar entero un archivo de 2 GiB con piezas de 4 MiB, ya leído y sin leer.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "mide, no comprueba"]
async fn comprobar() {
    const PIEZA: usize = 4 << 20;
    const CUANTAS: usize = 512;
    let carpeta = carpeta_prueba("mil-comprobar");
    let pieza: Vec<u8> = (0..PIEZA).map(|i| (i % 251) as u8).collect();
    let mut archivo = std::fs::File::create(carpeta.join("grande.bin")).expect("archivo");
    for _ in 0..CUANTAS {
        std::io::Write::write_all(&mut archivo, &pieza).expect("escribir");
    }
    archivo.sync_all().expect("disco");
    let huella = sha1(&pieza);
    let mut t = format!(
        "d4:infod6:lengthi{}e4:name10:grande.bin12:piece lengthi{PIEZA}e6:pieces{}:",
        PIEZA * CUANTAS,
        CUANTAS * huella.len()
    )
    .into_bytes();
    t.extend(huella.repeat(CUANTAS));
    t.extend_from_slice(b"ee");
    for _ in 0..3 {
        let motor = RqbitEngine::nueva(&carpeta).await.expect("motor");
        let (antes, empieza) = (uso(), Instant::now());
        motor
            .agregar_sobre_datos(t.clone(), &carpeta, None)
            .await
            .expect("alta");
        while motor.listar()[0].progreso < 100.0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        println!(
            "MIL: comprobar 2 GiB: {:.0?}, {:.0} Minstr",
            empieza.elapsed(),
            uso()[2] - antes[2]
        );
        motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&carpeta);
}

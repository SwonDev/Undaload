//! Que la red y los límites que elige la persona se cumplan de verdad, con todos los motores a la vez.

use std::io::Write as _;
use std::net::TcpListener;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::EngineManager;
use super::pruebas::{leer_peticion, opciones_local_aislada};
use crate::control::Horario;
use crate::directa::Directas;
use crate::engine::{EstadoDescarga, Transferencia};
use crate::rqbit::RqbitEngine;
use crate::store::Store;

/// Una VPN que no está conectada.
const VPN: &str = "interfaz_inexistente_undaload99";

fn base_de(nombre: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("undaload-verdad-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("mia")).expect("base");
    base
}

/// Una web que da un archivo de `total` bytes tan deprisa como se le pida y cuenta lo que ha mandado.
pub(super) fn web(total: usize) -> (String, Arc<AtomicU64>) {
    // Unos 4 MiB por segundo en cada conexión.
    let (url, dado, _) = web_a(total, &Arc::new(AtomicU64::new(2)));
    (url, dado)
}

/// Como [`web`], sin pausas: lo que tarde depende solo de quien baja.
pub(super) fn web_sin_pausas(total: usize) -> String {
    web_a(total, &Arc::new(AtomicU64::new(0))).0
}

/// Una que da `deprisa` bytes de golpe y después gotea.
pub(super) fn web_que_gotea(total: usize, deprisa: usize) -> String {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            std::thread::spawn(move || {
                let pedido = leer_peticion(&mut flujo);
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n\
                     ETag: \"uno\"\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                );
                let mut va = pedido.is_some()
                    && flujo.write_all(cabecera.as_bytes()).is_ok()
                    && flujo.write_all(&vec![7_u8; deprisa]).is_ok();
                while va {
                    std::thread::sleep(Duration::from_millis(250));
                    va = flujo.write_all(&[7_u8; 256]).is_ok();
                }
            });
        }
    });
    format!("http://127.0.0.1:{puerto}/archivo.bin")
}

/// Una que no sabe dar un trozo: siempre el archivo entero, y poco a poco.
pub(super) fn web_sin_rangos(total: usize) -> String {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            std::thread::spawn(move || {
                let pedido = leer_peticion(&mut flujo);
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {total}\r\n\
                     Connection: close\r\n\r\n"
                );
                let mut va = pedido.is_some() && flujo.write_all(cabecera.as_bytes()).is_ok();
                while va {
                    std::thread::sleep(Duration::from_millis(2));
                    va = flujo.write_all(&[7_u8; 8 * 1024]).is_ok();
                }
            });
        }
    });
    format!("http://127.0.0.1:{puerto}/archivo.bin")
}

/// Como [`web`], con esos milisegundos de `pausa` entre cada 8 KiB, que se pueden cambiar a la mitad. Cuenta también las
/// conexiones abiertas.
fn web_a(total: usize, pausa: &Arc<AtomicU64>) -> (String, Arc<AtomicU64>, Arc<AtomicU64>) {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = escucha.local_addr().expect("puerto").port();
    let (dado, abiertas) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (cuenta, conexiones, pausa) = (dado.clone(), abiertas.clone(), pausa.clone());
    std::thread::spawn(move || {
        for flujo in escucha.incoming().flatten() {
            let (cuenta, pausa) = (cuenta.clone(), pausa.clone());
            let abierta = Abierta::nueva(&conexiones);
            std::thread::spawn(move || {
                let _abierta = abierta;
                let mut flujo = flujo;
                let Some(pedido) = leer_peticion(&mut flujo) else {
                    return;
                };
                let rango = pedido
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("range: bytes=")
                            .map(str::to_owned)
                    })
                    .and_then(|r| {
                        let (desde, hasta) = r.split_once('-')?;
                        let hasta = hasta.trim().parse().unwrap_or(total - 1);
                        Some((desde.trim().parse::<usize>().ok()?, hasta))
                    });
                let falta = rango.map_or(total, |(desde, hasta)| hasta + 1 - desde);
                let cabecera = match rango {
                    Some((desde, hasta)) => format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {desde}-{hasta}/{total}\r\n"
                    ),
                    None => "HTTP/1.1 200 OK\r\n".to_owned(),
                };
                let cabecera = format!(
                    "{cabecera}Content-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n\
                     ETag: \"uno\"\r\nContent-Length: {falta}\r\nConnection: close\r\n\r\n"
                );
                if flujo.write_all(cabecera.as_bytes()).is_err() {
                    return;
                }
                let trozo = [7_u8; 8 * 1024];
                let mut queda = falta;
                while queda > 0 {
                    let n = queda.min(trozo.len());
                    if flujo.write_all(&trozo[..n]).is_err() {
                        return;
                    }
                    cuenta.fetch_add(n as u64, Ordering::Relaxed);
                    queda -= n;
                    match pausa.load(Ordering::Relaxed) {
                        0 => {}
                        ms => std::thread::sleep(Duration::from_millis(ms)),
                    }
                }
            });
        }
    });
    let url = format!("http://127.0.0.1:{puerto}/obra.bin");
    (url, dado, abiertas)
}

/// Una conexión con la web mientras dura.
struct Abierta(Arc<AtomicU64>);

impl Abierta {
    fn nueva(cuantas: &Arc<AtomicU64>) -> Self {
        cuantas.fetch_add(1, Ordering::SeqCst);
        Self(cuantas.clone())
    }
}

impl Drop for Abierta {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Alguien en este Mac que comparte `megas` MiB, a un máximo de 4 por segundo.
async fn persona(base: &Path, megas: usize) -> (RqbitEngine, String) {
    let suya = base.join("de otro");
    std::fs::create_dir_all(&suya).expect("carpeta");
    let archivo = suya.join("torrent.bin");
    std::fs::write(&archivo, vec![7; megas << 20]).expect("archivo");
    let torrent = crate::importar::ejemplo::torrent_de(&archivo, librqbit::TorrentFormat::V1).await;
    let motor = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
        .await
        .expect("quien comparte");
    let hash = motor
        .agregar_bytes_en(torrent, Some(&suya), true, None)
        .await
        .expect("alta");
    motor.limites(None, NonZeroU32::new(4 << 20));
    let puerto = motor.puerto_escucha().expect("puerto");
    let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Obra&x.pe=127.0.0.1:{puerto}");
    (motor, magnet)
}

/// Lo que ha subido, que es lo que ha llegado aquí.
fn subido(otro: &RqbitEngine) -> u64 {
    otro.listar().iter().filter_map(|t| t.subido).sum()
}

/// Un gestor con torrents y directas, y las dos cosas bajando. Lo último es la pausa de la web de la directa.
async fn con_dos_motores(
    base: &Path,
    megas: usize,
) -> (
    EngineManager,
    RqbitEngine,
    Arc<AtomicU64>,
    [String; 2],
    Arc<AtomicU64>,
) {
    let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
        .con_rqbit_persistente(&base.join("mia"), &base.join("sesion"));
    *manager.inner.directas.lock().expect("directas") =
        Some(Directas::nueva_para_pruebas(&base.join("directas")));
    let pausa = Arc::new(AtomicU64::new(2));
    let (url, dado, _) = web_a(megas << 20, &pausa);
    let (otro, magnet) = persona(base, megas).await;
    let torrent = manager.agregar(&magnet, None).await.expect("torrent");
    let directa = manager
        .agregar_directa(&url, Some("obra.bin"), None)
        .expect("directa");
    let limite = Instant::now() + Duration::from_secs(20);
    while dado.load(Ordering::Relaxed) < 1 << 18 || subido(&otro) < 1 << 18 {
        assert!(Instant::now() < limite, "no arrancan");
        manager.panorama().await.expect("panorama");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    (manager, otro, dado, [torrent, directa], pausa)
}

/// Con la app a mitad de una revisión, que puede durar minutos: ni un segundo más por la red de antes.
#[tokio::test(flavor = "multi_thread")]
async fn al_elegir_una_vpn_no_sigue_nada_por_la_red_de_antes() {
    let base = base_de("vpn");
    let (manager, otro, dado, ids, pausa) = con_dos_motores(&base, 30).await;

    let revision = manager.inner.reparacion.lock().await;
    let eligiendo = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.elegir_red(Some(VPN.to_owned())).await })
    };
    tokio::time::sleep(Duration::from_millis(500)).await;
    let antes = (dado.load(Ordering::Relaxed), subido(&otro));
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    let ahora = (dado.load(Ordering::Relaxed), subido(&otro));
    assert_eq!(
        antes.0, ahora.0,
        "la descarga directa sigue por la red de antes"
    );
    assert_eq!(antes.1, ahora.1, "el torrent sigue por la red de antes");
    drop(revision);
    let motivo = eligiendo
        .await
        .expect("tarea")
        .expect_err("no está conectada");
    assert!(motivo.to_string().contains(VPN), "{motivo}");

    // Al quitarla sigue todo solo, donde iba.
    // Lo que se mira ya no necesita que vaya despacio, y con el Mac ocupado cada pausa dura mucho más de lo que dice.
    pausa.store(0, Ordering::Relaxed);
    manager.elegir_red(None).await.expect("sin VPN");
    let limite = Instant::now() + Duration::from_secs(40);
    let [torrent, directa] = &ids;
    loop {
        let filas = manager.panorama().await.expect("panorama").filas;
        let estado = |id: &str| filas.iter().find(|f| f.infohash == id).map(|f| f.estado);
        // El torrent vuelve a buscar gente; aquí no hay red en la que encontrar otra vez a la misma.
        if estado(directa) == Some(EstadoDescarga::Completada)
            && estado(torrent) == Some(EstadoDescarga::Descargando)
        {
            break;
        }
        let motivo = manager.directas_instancia().and_then(|d| d.fallo(directa));
        assert!(Instant::now() < limite, "no siguen, {motivo:?}: {filas:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(
        dado.load(Ordering::Relaxed) < 45 << 20,
        "la directa sigue donde iba y no desde el principio"
    );
    manager.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// `lo0` hace de VPN: se va a media descarga y vuelve. Mientras no está no pasa ni un byte, y después sigue donde iba.
#[tokio::test(flavor = "multi_thread")]
async fn si_la_vpn_se_va_a_media_descarga_se_para_y_al_volver_sigue_solo() {
    let base = base_de("caida");
    let (manager, otro, dado, [torrent, directa], pausa) = con_dos_motores(&base, 30).await;
    manager
        .elegir_red(Some("lo0".to_owned()))
        .await
        .expect("por ella");
    let limite = Instant::now() + Duration::from_secs(20);
    let al_elegir = dado.load(Ordering::Relaxed);
    while dado.load(Ordering::Relaxed) == al_elegir {
        assert!(Instant::now() < limite, "por la VPN no sigue");
        manager.panorama().await.expect("panorama");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Lo que hace la app en cuanto se va: en su sitio queda un nombre que no puede tener ninguna interfaz.
    assert!(manager.fijar_red(Some("«Casa»".to_owned()), None));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let antes = (dado.load(Ordering::Relaxed), subido(&otro));
    let motivo = manager.aplicar_red().await.expect_err("no está");
    assert!(
        motivo.to_string().contains("(«Casa») no está conectada"),
        "{motivo}"
    );
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    let fallos = manager.panorama().await.expect("panorama").fallos;
    assert!(
        fallos.iter().any(|(_, f)| f.contains("no está conectada")),
        "{fallos:?}"
    );
    assert_eq!(
        (dado.load(Ordering::Relaxed), subido(&otro)),
        antes,
        "sigue saliendo"
    );

    // Lo que se mira ya no necesita que vaya despacio, y con el Mac ocupado cada pausa dura mucho más de lo que dice.
    pausa.store(0, Ordering::Relaxed);
    manager.fijar_red(Some("lo0".to_owned()), None);
    manager.aplicar_red().await.expect("ha vuelto");
    let limite = Instant::now() + Duration::from_secs(40);
    loop {
        let filas = manager.panorama().await.expect("panorama").filas;
        let estado = |id: &str| filas.iter().find(|f| f.infohash == id).map(|f| f.estado);
        if estado(&directa) == Some(EstadoDescarga::Completada)
            && estado(&torrent) == Some(EstadoDescarga::Descargando)
        {
            break;
        }
        let motivo = manager.directas_instancia().and_then(|d| d.fallo(&directa));
        assert!(Instant::now() < limite, "no siguen, {motivo:?}: {filas:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(
        dado.load(Ordering::Relaxed) < 50 << 20,
        "la directa sigue donde iba y no desde el principio"
    );
    manager.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// «Límite de bajada: 1 MB/s» es lo que baja la app, no lo que baja cada motor.
#[tokio::test(flavor = "multi_thread")]
async fn el_limite_de_bajada_es_el_total_de_todos_los_motores() {
    const LIMITE: u32 = 1 << 20;
    let base = base_de("limite");
    let (manager, _otro, _, _, _) = con_dos_motores(&base, 30).await;
    manager.limites(NonZeroU32::new(LIMITE), None);
    // Lo que ha entrado ya en los motores: lo mandado puede estar aún en los búferes del sistema.
    let total = async || {
        let filas = manager.panorama().await.expect("panorama").filas;
        let bytes = |f: &Transferencia| f.progreso / 100.0 * f.tamano.unwrap_or(0) as f64;
        filas.iter().map(bytes).sum::<f64>()
    };
    let esperar = async |cuanto: Duration| {
        let antes = Instant::now();
        while antes.elapsed() < cuanto {
            manager.panorama().await.expect("panorama");
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    };
    // Lo que ya venía de camino.
    esperar(Duration::from_secs(3)).await;
    let (antes, desde) = (total().await, Instant::now());
    esperar(Duration::from_secs(5)).await;
    let ritmo = (total().await - antes) / desde.elapsed().as_secs_f64();
    println!("entre los dos: {:.2} de 1 MiB/s", ritmo / f64::from(LIMITE));
    assert!(ritmo <= f64::from(LIMITE) * 1.15, "{ritmo}");
    assert!(
        ritmo >= f64::from(LIMITE) * 0.6,
        "tampoco se queda corto: {ritmo}"
    );
    manager.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Un archivo grande llega a ocho conexiones. Al poner un límite esperan todas a la vez, y tampoco entonces
/// se pasa al cambiar el reparto.
#[tokio::test(flavor = "multi_thread")]
async fn con_ocho_conexiones_abiertas_el_limite_tambien_es_el_total() {
    let base = base_de("ocho");
    let directas = Directas::nueva_para_pruebas(&base.join("directas"));
    let (url, _, abiertas) = web_a(200 << 20, &Arc::new(AtomicU64::new(16)));
    directas
        .agregar(&url, Some("obra.bin"), base.join("mia"))
        .expect("directa");
    let limite = Instant::now() + Duration::from_secs(20);
    while abiertas.load(Ordering::SeqCst) < 8 {
        assert!(
            Instant::now() < limite,
            "{abiertas:?}: {:?}",
            directas.transferencias()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let bajado = || {
        let t = &directas.transferencias()[0];
        assert_eq!(t.estado, EstadoDescarga::Descargando, "{t:?}");
        t.progreso / 100.0 * f64::from(200 << 20)
    };
    let [poco, mucho] = [600 << 10, 1_000 << 10];
    let repartir = async |cuanto: Duration| {
        let antes = Instant::now();
        while antes.elapsed() < cuanto {
            for cuota in [poco, mucho] {
                directas.limites(NonZeroU32::new(cuota));
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    };
    // Cada una lee un trozo antes de esperar: al poner el límite se adelantan unos megas, una sola vez.
    repartir(Duration::from_secs(6)).await;
    let (antes, desde) = (bajado(), Instant::now());
    repartir(Duration::from_secs(8)).await;
    let ritmo = (bajado() - antes) / desde.elapsed().as_secs_f64();
    let medio = f64::from(poco + mucho) / 2.0;
    println!("con ocho: {:.2} de lo repartido", ritmo / medio);
    assert!((0.7..=1.15).contains(&(ritmo / medio)), "{ritmo}");
    let _ = std::fs::remove_dir_all(&base);
}

/// El horario es para ir más despacio: con un límite menor puesto, no acelera.
#[test]
fn el_horario_lento_nunca_sube_el_limite() {
    let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
    let todo_el_dia = |bajada, subida| Horario {
        desde_min: 0,
        hasta_min: 0,
        dias: 0x7f,
        bajada: NonZeroU32::new(bajada),
        subida: NonZeroU32::new(subida),
    };
    let en = |b, s| (NonZeroU32::new(b), NonZeroU32::new(s));
    manager.limites(NonZeroU32::new(512 << 10), NonZeroU32::new(1 << 20));
    manager.horario(Some(todo_el_dia(1 << 20, 128 << 10)));
    assert_eq!(manager.limites_efectivos(), en(512 << 10, 128 << 10));
    manager.limites(None, None);
    assert_eq!(manager.limites_efectivos(), en(1 << 20, 128 << 10));
}

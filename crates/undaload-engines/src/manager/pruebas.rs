//! Lo que comparten las pruebas del gestor.

use std::io::{Read, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::EngineManager;
use crate::amule::AmlueapiClient;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::store::{Descarga, Store};

pub(super) fn gestor(carpeta: &Path) -> EngineManager {
    EngineManager::nueva(Store::en_memoria().expect("store"))
        .con_rqbit_persistente(carpeta, &carpeta.join(".sesion"))
}

/// Da por arrancado un eD2k que contesta en `puerto`.
pub(super) async fn con_ed2k_en(manager: EngineManager, puerto: u16) -> EngineManager {
    let url = format!("http://{}:{puerto}", crate::rqbit::anfitrion());
    *manager.inner.amule_cliente.lock().await = Some(AmlueapiClient::nueva(&url));
    manager
}

/// Un aMule que recibe todo lo que se le pide y no contesta a nada hasta que se le suelta.
pub(super) struct Colgado {
    pub(super) puerto: u16,
    /// Cada petición que le ha llegado.
    pub(super) pedidas: tokio::sync::mpsc::UnboundedReceiver<String>,
    suelto: Arc<AtomicBool>,
}

impl Colgado {
    pub(super) fn nuevo() -> Self {
        let oyente = TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let puerto = oyente.local_addr().expect("addr").port();
        let (dice, pedidas) = tokio::sync::mpsc::unbounded_channel();
        let suelto = Arc::new(AtomicBool::new(false));
        let suyo = Arc::clone(&suelto);
        std::thread::spawn(move || {
            for mut flujo in oyente.incoming().flatten() {
                let (dice, suelto) = (dice.clone(), Arc::clone(&suyo));
                std::thread::spawn(move || {
                    let Some(pedida) = leer_peticion(&mut flujo) else {
                        return;
                    };
                    let _ = dice.send(pedida);
                    while !suelto.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    let _ = flujo.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    );
                });
            }
        });
        Self {
            puerto,
            pedidas,
            suelto,
        }
    }

    /// Mientras `que` espera a que conteste, el resto de la app puede seguir hablando con él. Lo suelta y devuelve lo que
    /// da `que`.
    pub(super) async fn no_para_a_los_demas<T>(
        mut self,
        manager: &EngineManager,
        que: impl Future<Output = T>,
    ) -> T {
        let otro = async {
            self.pedidas.recv().await.expect("le llega");
            let plazo = std::time::Duration::from_secs(5);
            let libre = tokio::time::timeout(plazo, manager.amule_cliente()).await;
            self.suelto.store(true, Ordering::SeqCst);
            libre
        };
        let (dado, libre) = tokio::join!(que, otro);
        libre.expect("nadie espera por él").expect("en marcha");
        dado
    }
}

/// Lee la petición HTTP completa (cabecera + cuerpo por Content-Length) del flujo.
pub(super) fn leer_peticion(flujo: &mut std::net::TcpStream) -> Option<String> {
    let mut buffer = Vec::new();
    let mut trozo = [0u8; 4096];
    loop {
        let leidos = flujo.read(&mut trozo).unwrap_or(0);
        if leidos == 0 {
            if buffer.is_empty() {
                return None;
            }
            break;
        }
        buffer.extend_from_slice(&trozo[..leidos]);
        let Some(fin) = buffer.windows(4).position(|v| v == b"\r\n\r\n") else {
            continue;
        };
        match content_length(&buffer[..fin]) {
            Some(long) if buffer.len() >= fin + 4 + long => break,
            // GET sin cuerpo: la cabecera completa basta.
            None => break,
            _ => continue,
        }
    }
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

pub(super) fn content_length(cabeceras: &[u8]) -> Option<usize> {
    let texto = String::from_utf8_lossy(cabeceras);
    for linea in texto.lines() {
        if let Some((nombre, valor)) = linea.split_once(':')
            && nombre.trim().eq_ignore_ascii_case("content-length")
        {
            return valor.trim().parse().ok();
        }
    }
    None
}

pub(super) fn opciones_local_aislada() -> librqbit::SessionOptions {
    let ip: std::net::IpAddr = crate::rqbit::anfitrion().parse().expect("ip loopback");
    librqbit::SessionOptions {
        listen: Some(librqbit::ListenerOptions {
            mode: librqbit::ListenerMode::TcpOnly,
            listen_addr: std::net::SocketAddr::new(ip, 0),
            enable_upnp_port_forwarding: false,
            ipv4_only: true,
            ..librqbit::ListenerOptions::default()
        }),
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        ..librqbit::SessionOptions::default()
    }
}

/// Como la app con lo que termina: con su analizador y sin salir de la carpeta.
pub(super) async fn analizar(gestor: &EngineManager, id: &str, archivo: &std::path::Path) {
    let raiz = archivo.parent().expect("carpeta");
    let gate = crate::gate::Gate::nueva(gestor.store().clone(), raiz.join("cuarentena"));
    crate::verificacion::verificar_archivos_en(&gate, id, archivo, &[archivo.to_path_buf()], raiz)
        .await
        .expect("analizar");
    let analisis = gestor.store().analisis(id).expect("leer").expect("hecho");
    assert!(analisis.mirados >= 1);
}

/// Alguien que comparte un archivo en este mismo Mac: su torrent y el magnet que lleva hasta él. Así
/// un magnet se resuelve sin Internet.
pub(crate) async fn quien_comparte(base: &Path) -> (crate::rqbit::RqbitEngine, String, String) {
    let suya = base.join("de otro");
    std::fs::create_dir_all(&suya).expect("carpeta");
    let archivo = suya.join("obra.bin");
    std::fs::write(&archivo, vec![7; 40_000]).expect("archivo");
    let torrent = crate::importar::ejemplo::torrent_de(&archivo, librqbit::TorrentFormat::V1).await;
    let motor = crate::rqbit::RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
        .await
        .expect("quien comparte");
    let hash = motor
        .agregar_bytes_en(torrent, Some(&suya), true, None)
        .await
        .expect("alta");
    let puerto = motor.puerto_escucha().expect("puerto");
    let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Obra&x.pe=127.0.0.1:{puerto}");
    (motor, hash, magnet)
}

pub(super) const HASH: &str = "08ada5a7a6183aae1e09d831df6748d566095a10";

/// Imagen de disco pequeña montada; se desmonta al soltarla.
pub(crate) struct Disco(pub(crate) PathBuf);

impl Disco {
    pub(crate) fn montar(raiz: &Path) -> Self {
        Self::con_formato(raiz, "HFS+")
    }

    pub(crate) fn con_formato(raiz: &Path, formato: &str) -> Self {
        Self::que_mide(raiz, formato, "8m")
    }

    pub(crate) fn que_mide(raiz: &Path, formato: &str, mide: &str) -> Self {
        let imagen = raiz.join("otro.dmg");
        let punto = raiz.join("otro disco");
        std::fs::create_dir_all(&punto).expect("punto");
        let hecho = |orden: &mut std::process::Command| {
            let salida = orden.output().expect("hdiutil");
            assert!(salida.status.success(), "{salida:?}");
        };
        hecho(
            std::process::Command::new("/usr/bin/hdiutil")
                .args([
                    "create", "-size", mide, "-fs", formato, "-volname", "undaload",
                ])
                .arg(&imagen),
        );
        hecho(
            std::process::Command::new("/usr/bin/hdiutil")
                .args(["attach", "-nobrowse", "-mountpoint"])
                .arg(&punto)
                .arg(&imagen),
        );
        Self(punto)
    }

    /// Lo llena hasta dejar unos `libre` bytes. Borrar el archivo que devuelve le devuelve el sitio.
    pub(crate) fn llenar(&self, libre: u64) -> PathBuf {
        use std::io::Write as _;
        let ruta = self.0.join("relleno");
        let mut relleno = std::fs::File::create(&ruta).expect("relleno");
        for bloque in [256 * 1024, 4_096, 512] {
            while relleno.write_all(&vec![1; bloque]).is_ok() {}
        }
        let ocupa = relleno.metadata().expect("medir").len();
        relleno
            .set_len(ocupa.saturating_sub(libre))
            .expect("dejar sitio");
        relleno.sync_all().expect("al disco");
        ruta
    }

    /// Borra lo que lo llenaba y espera a que haya sitio: si otro programa lo tiene abierto, como el que
    /// indexa para Spotlight, macOS no lo devuelve hasta que lo suelta.
    pub(crate) fn vaciar(&self, relleno: &Path) {
        std::fs::remove_file(relleno).expect("hacer sitio");
        let ensayo = self.0.join("ensayo");
        let hay = (0..500).any(|_| {
            let cabe = std::fs::write(&ensayo, vec![1; 512 * 1024]).is_ok();
            let _ = std::fs::remove_file(&ensayo);
            if !cabe {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            cabe
        });
        assert!(hay, "no ha vuelto el sitio");
    }
}

impl Drop for Disco {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&self.0)
            .output();
    }
}

pub(super) const UNA: &str = "0123456789abcdef0123456789abcdef";
pub(super) const OTRA: &str = "fedcba9876543210fedcba9876543210";

/// Un aMule que dice que las dos bajan, o lo que se le mande pausar, y apunta cada orden.
pub(super) struct AmuleFalso {
    ordenes: Arc<Mutex<Vec<String>>>,
    pub(super) no_pausa: Arc<AtomicBool>,
}

impl AmuleFalso {
    async fn para(manager: &EngineManager) -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("escucha");
        let puerto = escucha.local_addr().expect("puerto").port();
        let ordenes = Arc::new(Mutex::new(Vec::new()));
        let no_pausa = Arc::new(AtomicBool::new(true));
        let (apunta, falla) = (ordenes.clone(), no_pausa.clone());
        std::thread::spawn(move || {
            for mut flujo in escucha.incoming().flatten() {
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let mut codigo = "200 OK";
                if peticion.starts_with("PATCH") {
                    let cual = if peticion.contains(UNA) {
                        "una"
                    } else {
                        "otra"
                    };
                    let que = if peticion.contains("\"pause\"") {
                        if falla.load(Ordering::SeqCst) {
                            codigo = "500 Internal Server Error";
                        }
                        "pausar"
                    } else {
                        "retomar"
                    };
                    apunta
                        .lock()
                        .expect("órdenes")
                        .push(format!("{que} {cual}"));
                }
                let cuerpo = if peticion.contains("auth/login") {
                    r#"{"token":"t","role":"admin"}"#.to_owned()
                } else if peticion.starts_with("GET /api/v1/downloads") {
                    format!(
                        r#"{{"downloads":[{{"hash":"{UNA}","status":"downloading"}},{{"hash":"{OTRA}","status":"downloading"}}]}}"#
                    )
                } else {
                    "{}".to_owned()
                };
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 {codigo}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        *manager.inner.amule_cliente.lock().await = Some(AmlueapiClient::nueva_con_clave(
            &format!("http://127.0.0.1:{puerto}"),
            "clave",
        ));
        Self { ordenes, no_pausa }
    }

    pub(super) fn ordenes(&self) -> Vec<String> {
        std::mem::take(&mut self.ordenes.lock().expect("órdenes"))
    }
}

/// Qué hace [`AmuleQueApunta`] cuando le piden algo nuevo.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum AlPedirle {
    Acepta,
    Rechaza,
    /// Se lo queda, pero la respuesta no llega.
    AceptaYCalla,
    /// Contesta que sí y no se lo queda.
    AceptaYLoPierde,
}

/// Un aMule que se queda con lo que le piden, y lo dice al preguntarle.
pub(super) struct AmuleQueApunta {
    pub(super) tiene: Arc<Mutex<Vec<String>>>,
    pub(super) hace: Arc<Mutex<AlPedirle>>,
    /// Todo lo que se le ha pedido, tal cual, y las carpetas de sus categorías.
    pedido: Arc<Mutex<Vec<String>>>,
    pausadas: Arc<Mutex<Vec<String>>>,
}

impl AmuleQueApunta {
    pub(super) async fn para(manager: &EngineManager) -> Self {
        let escucha = TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("escucha");
        let puerto = escucha.local_addr().expect("puerto").port();
        let suyo = Self {
            tiene: Arc::default(),
            hace: Arc::new(Mutex::new(AlPedirle::Acepta)),
            pedido: Arc::default(),
            pausadas: Arc::default(),
        };
        let (tiene, hace) = (suyo.tiene.clone(), suyo.hace.clone());
        let (pedido, pausadas) = (suyo.pedido.clone(), suyo.pausadas.clone());
        std::thread::spawn(move || {
            let mut carpetas: Vec<serde_json::Value> = Vec::new();
            for mut flujo in escucha.incoming().flatten() {
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let mut tiene = tiene.lock().expect("lista");
                let cuerpo = if peticion.starts_with("POST /api/v1/downloads ") {
                    let hace = *hace.lock().expect("qué hace");
                    let huella = peticion.split('|').nth(4).expect("huella");
                    let cuerpo = peticion.split("\r\n\r\n").nth(1).unwrap_or_default();
                    pedido.lock().expect("pedido").push(cuerpo.to_owned());
                    if !matches!(hace, AlPedirle::Rechaza | AlPedirle::AceptaYLoPierde) {
                        tiene.push(huella.to_ascii_lowercase());
                    }
                    if hace == AlPedirle::AceptaYCalla {
                        continue;
                    }
                    let ok = hace != AlPedirle::Rechaza;
                    serde_json::json!({ "results": [{ "ok": ok }] })
                } else if peticion.contains("/api/v1/categories") {
                    if peticion.starts_with("POST") {
                        let cuerpo = peticion.split("\r\n\r\n").nth(1).unwrap_or_default();
                        let mut una: serde_json::Value = serde_json::from_str(cuerpo).expect("una");
                        una["index"] = (carpetas.len() + 1).into();
                        carpetas.push(una);
                    }
                    serde_json::json!({ "categories": carpetas })
                } else {
                    let suya = |h: &&String| peticion.contains(h.as_str());
                    if peticion.starts_with("PATCH") && peticion.contains("\"pause\"") {
                        let mut pausadas = pausadas.lock().expect("pausadas");
                        pausadas.extend(tiene.iter().filter(suya).cloned());
                    }
                    if peticion.starts_with("DELETE") {
                        tiene.retain(|h| !peticion.contains(h.as_str()));
                    }
                    let filas = tiene
                        .iter()
                        .map(|h| serde_json::json!({ "hash": h, "status": "downloading" }));
                    serde_json::json!({ "downloads": filas.collect::<Vec<_>>() })
                }
                .to_string();
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        let url = format!("http://{}:{puerto}", crate::rqbit::anfitrion());
        *manager.inner.amule_cliente.lock().await = Some(AmlueapiClient::nueva(&url));
        suyo
    }

    pub(super) fn tiene(&self) -> Vec<String> {
        self.tiene.lock().expect("lista").clone()
    }

    pub(super) fn pedido(&self) -> Vec<String> {
        std::mem::take(&mut self.pedido.lock().expect("pedido"))
    }

    pub(super) fn pausadas(&self) -> Vec<String> {
        std::mem::take(&mut self.pausadas.lock().expect("pausadas"))
    }
}

/// Un aMule que lleva `todas`, con solo `bajando` en marcha, y hace lo que se le manda.
pub(super) async fn con_ed2k_que_obedece(
    manager: EngineManager,
    todas: &[String],
    bajando: &[String],
) -> EngineManager {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("escucha");
    let puerto = escucha.local_addr().expect("puerto").port();
    let mut estados: Vec<(String, bool)> = todas
        .iter()
        .map(|id| (id.clone(), bajando.contains(id)))
        .collect();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            let Some(peticion) = leer_peticion(&mut flujo) else {
                continue;
            };
            if peticion.starts_with("PATCH") {
                let pausa = peticion.contains("\"pause\"");
                for (id, baja) in &mut estados {
                    *baja = if peticion.contains(id.as_str()) {
                        !pausa
                    } else {
                        *baja
                    };
                }
            }
            let cuerpo = if peticion.contains("auth/login") {
                r#"{"token":"t","role":"admin"}"#.to_owned()
            } else if peticion.starts_with("GET /api/v1/downloads") {
                let filas: Vec<String> = estados
                    .iter()
                    .map(|(id, baja)| {
                        let estado = if *baja { "downloading" } else { "paused" };
                        format!(r#"{{"hash":"{id}","status":"{estado}"}}"#)
                    })
                    .collect();
                format!(r#"{{"downloads":[{}]}}"#, filas.join(","))
            } else {
                "{}".to_owned()
            };
            let _ = write!(
                &mut flujo,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
        }
    });
    *manager.inner.amule_cliente.lock().await = Some(AmlueapiClient::nueva_con_clave(
        &format!("http://127.0.0.1:{puerto}"),
        "clave",
    ));
    manager
}

pub(super) fn fila_amule(id: &str, estado: EstadoDescarga) -> Transferencia {
    Transferencia {
        infohash: id.to_owned(),
        nombre: "Algo".into(),
        progreso: 10.0,
        estado,
        tamano: Some(1000),
        motor: EngineKind::Amule,
        velocidad: Some(0),
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: Some(0),
        comprobando: false,
    }
}

/// Una bajando y otra esperando turno, con hueco para una sola.
pub(super) async fn una_y_otra_esperando() -> (EngineManager, AmuleFalso) {
    let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
    for (id, estado) in [
        (UNA, EstadoDescarga::Descargando),
        (OTRA, EstadoDescarga::EnCola),
    ] {
        manager
            .store()
            .alta(&Descarga {
                infohash: id.to_owned(),
                nombre: "Algo".into(),
                motor: EngineKind::Amule,
                estado,
                progreso: 10.0,
                tamano: Some(1000),
                ruta: None,
            })
            .expect("alta");
    }
    manager.maximo_activas(Some(1));
    manager.poner_en_cola(OTRA);
    let amule = AmuleFalso::para(&manager).await;
    (manager, amule)
}

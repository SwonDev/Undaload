//! Tests de integración: superficie pública del crate (consumidor externo) más contratos HTTP de
//! amuleapi leídos de `tests/fixtures/` con un stub TCP de loopback (sin red real).

use undaload_encierro as _;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use undaload_engines::amule::AmlueapiClient;
use undaload_engines::engine::{EngineKind, EstadoDescarga};
use undaload_engines::store::{Descarga, Store, Veredicto, VeredictoMalware};

const AMULEAPI: &str = include_str!("fixtures/amuleapi_downloads.json");

/// Stub HTTP: responde los cuerpos en orden y captura las peticiones (loopback efímero).
fn stub(pendientes: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("stub: bind");
    let puerto = listener.local_addr().expect("stub: addr").port();
    let capturas = Arc::new(Mutex::new(Vec::new()));
    let capturas_worker = Arc::clone(&capturas);
    std::thread::spawn(move || {
        let mut pendientes = pendientes;
        for flujo in listener.incoming() {
            let Ok(mut flujo) = flujo else { continue };
            let mut buffer = Vec::new();
            loop {
                if buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                let mut byte = [0u8; 1];
                if flujo.read(&mut byte).unwrap_or_default() == 0 {
                    break;
                }
                buffer.extend_from_slice(&byte);
            }
            capturas_worker
                .lock()
                .expect("stub: lock")
                .push(String::from_utf8_lossy(&buffer).into_owned());
            let cuerpo = if pendientes.is_empty() {
                String::new()
            } else {
                pendientes.remove(0)
            };
            let cabeceras = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cuerpo.len()
            );
            let _ = flujo.write_all(cabeceras.as_bytes());
            let _ = flujo.write_all(cuerpo.as_bytes());
            let _ = flujo.flush();
        }
    });
    (format!("http://127.0.0.1:{puerto}"), capturas)
}

#[tokio::test]
async fn amuleapi_listar_desde_fixture() {
    let (base, _) = stub(vec![AMULEAPI.to_string()]);
    let cliente = AmlueapiClient::nueva(&base);
    let lista = cliente.listar().await.expect("listar");
    assert_eq!(lista.len(), 3);
    assert_eq!(lista[0].infohash, "8b54a3c20fae9e4b9f7e0c2c8c01b6b1");
    assert_eq!(lista[0].nombre, "ubuntu-26.04-desktop-amd64.iso");
    assert!((lista[0].progreso - 29.85).abs() < 0.001);
    assert_eq!(lista[0].estado, EstadoDescarga::Descargando);
    assert_eq!(lista[1].estado, EstadoDescarga::Completada);
    assert_eq!(lista[2].estado, EstadoDescarga::Pausada);
}

#[test]
fn store_fichero_superficie_publica() {
    let carpeta = std::env::temp_dir().join(format!(
        "undaload-engines-integracion-store-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join("descargas.sqlite");
    let infohash = "08ada5a7a6183aae1e09d831df6748d566095a10";
    {
        let store = Store::abrir(&ruta).expect("abrir");
        store
            .alta(&Descarga {
                infohash: infohash.to_string(),
                nombre: "Sintel".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano: Some(1024),
                ruta: None,
            })
            .expect("alta");
        store
            .alta_veredicto(&Veredicto {
                infohash: infohash.to_string(),
                archivo: "sintel.mkv".to_string(),
                resultado: VeredictoMalware::Limpio,
                escaner: "gate".to_string(),
            })
            .expect("alta_veredicto");
    }
    let store = Store::abrir(&ruta).expect("re-apertura");
    let descarga = store.obtener(infohash).expect("obtener").expect("fila");
    assert_eq!(descarga.nombre, "Sintel");
    assert_eq!(descarga.motor, EngineKind::Rqbit);
    assert_eq!(descarga.tamano, Some(1024));
    assert_eq!(store.veredictos(infohash).expect("veredictos").len(), 1);
    store.quitar(infohash).expect("quitar");
    assert!(store.obtener(infohash).expect("obtener").is_none());
    std::fs::remove_dir_all(&carpeta).expect("teardown");
}

#[test]
fn magnet_normaliza_a_canonico() {
    let link = "magnet:?xt=urn:btih:08ADA5A7A6183AAE1E09D831DF6748D566095A10&dn=Sintel";
    let hash = undaload_engines::engine::magnet_infohash(link);
    assert_eq!(
        hash.as_deref(),
        Some("08ada5a7a6183aae1e09d831df6748d566095a10")
    );
    assert_eq!(
        undaload_engines::engine::magnet_nombre(link).as_deref(),
        Some("Sintel")
    );
}

/// Lo que usa la app si nadie dice otra cosa. Aquí, a diferencia de en las pruebas del propio crate, los
/// valores son los suyos.
#[test]
fn la_app_no_habla_de_torrents_con_otros_programas_de_este_mac() {
    assert!(!undaload_engines::rqbit::OpcionesRed::default().pares_de_este_mac);
}

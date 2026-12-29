//! El mando de Undaload para `scripts/banco`: hace de cliente frente a los demás, con los mismos
//! motores y opciones que la app. Vive en las pruebas porque el banco usa rastreadores y servidores de
//! este Mac, que la app rechaza.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::directa::Directas;
use crate::engine::EstadoDescarga;
use crate::rqbit::{OpcionesRed, RqbitEngine};

/// Deja usar los rastreadores de este Mac.
pub(crate) static EN_MARCHA: AtomicBool = AtomicBool::new(false);

/// Los trozos que se piden por delante a cada persona, siempre los mismos. Cero, los que elija el motor.
static VENTANA: AtomicUsize = AtomicUsize::new(0);

/// La sesión con esa ventana, si el banco la ha pedido: así se mide lo que gana la que sigue a cada persona.
pub(crate) fn con_su_ventana(mut sesion: librqbit::SessionOptions) -> librqbit::SessionOptions {
    let fija = VENTANA.load(Ordering::Relaxed);
    if fija > 0 {
        let conecta = sesion.connect.get_or_insert_default();
        conecta.peer_opts.get_or_insert_default().max_request_window = Some(fija);
    }
    sesion
}

/// Cada cuánto se mira si ha acabado.
const MIRADA: Duration = Duration::from_millis(20);
/// Lo que se lee para poder empezar a ver un vídeo.
const PRINCIPIO: u64 = 4 << 20;
const FINAL: u64 = 1 << 20;

/// La autoridad con la que firma el servidor HTTPS del banco, si es él quien lo ha pedido.
pub(crate) fn autoridad() -> Option<reqwest::Certificate> {
    let ruta = std::env::var_os("UNDALOAD_BANCO_AUTORIDAD")?;
    let pem = std::fs::read(ruta).expect("autoridad");
    Some(reqwest::Certificate::from_pem(&pem).expect("certificado"))
}

fn textos(v: &Value) -> Vec<PathBuf> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(PathBuf::from))
        .collect()
}

fn esperar_salida() {
    let mut linea = String::new();
    std::io::stdin().read_line(&mut linea).expect("orden");
}

/// Lee como el reproductor, por la misma emisión: el principio, el índice del final y un salto.
async fn ver(motor: &RqbitEngine, hash: &str, inicio: Instant) {
    let fuente = loop {
        match motor.fuente(hash, 0) {
            Ok(fuente) => break fuente,
            Err(_) => tokio::time::sleep(MIRADA).await,
        }
    };
    let largo = fuente
        .mide()
        .await
        .expect("tamaño")
        .expect("se sabe cuánto mide");
    let emision = crate::emision::Emisor::default()
        .emitir(fuente, || {})
        .await
        .expect("emitir");
    let web = reqwest::Client::new();
    let leer = async |desde: u64, cuanto: u64| {
        let rango = format!("bytes={desde}-{}", desde + cuanto - 1);
        let respuesta = web.get(emision.url()).header("Range", rango).send().await;
        let datos = respuesta.expect("pedir").bytes().await.expect("leer");
        assert_eq!(datos.len() as u64, cuanto);
    };
    leer(0, PRINCIPIO.min(largo)).await;
    leer(largo.saturating_sub(FINAL), FINAL.min(largo)).await;
    println!("\nver {}", inicio.elapsed().as_millis());
    let salto = Instant::now();
    leer(largo / 2, PRINCIPIO.min(largo / 2)).await;
    println!("\nsalto {}", salto.elapsed().as_millis());
}

async fn torrents(pedido: &Value, salida: &Path) {
    let red = OpcionesRed::default();
    let motor =
        RqbitEngine::persistente_con_red_y_bloqueo(salida, salida.join(".sesion"), red, None)
            .await
            .expect("motor");
    println!("\nlisto");
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
    let inicio = Instant::now();
    let rutas = textos(&pedido["torrents"]);
    let cuantos = rutas.len();
    for ruta in rutas {
        let hash = motor.agregar_archivo(&ruta).await.expect("alta");
        if pedido["ver"] == true {
            let motor = motor.clone();
            tokio::spawn(async move { ver(&motor, &hash, inicio).await });
        }
    }
    while motor
        .listar()
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Completada)
        .count()
        < cuantos
    {
        tokio::time::sleep(MIRADA).await;
    }
    println!("\nhecho {}", inicio.elapsed().as_millis());
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

/// Comparte lo que ya está en `salida` hasta que se cierra la entrada. Dice por qué puerto.
async fn subir(pedido: &Value, salida: &Path) {
    let red = OpcionesRed::default();
    let motor =
        RqbitEngine::persistente_con_red_y_bloqueo(salida, salida.join(".sesion"), red, None)
            .await
            .expect("motor");
    if let Some(tope) = pedido["tope"].as_u64().and_then(|t| u32::try_from(t).ok()) {
        motor.limites(None, std::num::NonZeroU32::new(tope));
    }
    for ruta in textos(&pedido["torrents"]) {
        let hash = motor
            .agregar_archivo_en(&ruta, Some(salida), true)
            .await
            .expect("alta");
        let entero = motor.esperar_comprobacion(&hash).await.expect("comprobar");
        assert!(entero, "falta algo de lo que hay que compartir");
        if pedido["primera_semilla"] == true {
            let id = crate::rqbit::hash_o_id(&hash).expect("huella");
            let torrent = motor.session().get(id).expect("dado de alta");
            torrent.set_super_seeding(true);
        }
    }
    println!("\nlisto {}", motor.puerto_escucha().expect("puerto"));
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

/// Lo mismo que la app, sin buscar a nadie y sin escuchar: para la red de verdad entre este Mac y una máquina
/// virtual (`lejos.py`). Escuchando fuera de este Mac, el cortafuegos le preguntaría a la persona por cada
/// compilación.
fn opciones_lejos() -> librqbit::SessionOptions {
    librqbit::SessionOptions {
        listen: None,
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        encryption: librqbit::EncryptionMode::Prefer,
        ..Default::default()
    }
}

/// Baja de las personas dadas o, si ya está todo, se lo comparte llamándolas, hasta que se cierra la entrada.
async fn lejos(pedido: &Value, salida: &Path) {
    librqbit::courtesy::give_way(pedido["cede"] == true);
    let linea = crate::linea::Linea::default();
    if pedido["respira"] == true {
        linea.vigilar(&tokio::runtime::Handle::current());
    }
    let motor = RqbitEngine::nueva_con_opciones(salida, opciones_lejos())
        .await
        .expect("motor");
    if pedido["respira"] == true {
        linea.con_torrents(motor.session(), None);
        linea.anotar_torrents(1, 1);
    }
    let ruta = &textos(&pedido["torrents"])[0];
    let pares = textos(&pedido["pares"])
        .iter()
        .map(|p| p.to_str().expect("texto").parse().expect("dirección"))
        .collect();
    let bytes = std::fs::read(ruta).expect("torrent");
    let comparte = pedido["comparte"] == true;
    println!("\nlisto");
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
    let inicio = Instant::now();
    let destino = comparte.then_some(salida);
    let hash = motor
        .agregar_bytes_en(bytes, destino, comparte, Some(pares))
        .await
        .expect("alta");
    while !motor
        .listar()
        .iter()
        .any(|t| t.infohash == hash && t.estado == EstadoDescarga::Completada)
    {
        tokio::time::sleep(MIRADA).await;
    }
    println!("\nhecho {}", inicio.elapsed().as_millis());
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

/// Abre lo que ya había en `salida` como la app, con su base y su vuelta, y dice cuándo está todo en la
/// lista y listo para compartir. Después, lo que cuesta cada vuelta.
async fn reabrir(pedido: &Value, salida: &Path) {
    let cuantos = pedido["cuantos"].as_u64().expect("cuántos") as usize;
    let base = crate::store::Store::abrir(&salida.join(".base.db")).expect("base");
    let app = crate::manager::EngineManager::nueva(base)
        .con_rqbit_persistente(salida, &salida.join(".sesion"));
    let enteros = |t: &crate::engine::Transferencia| t.estado == EstadoDescarga::Completada;
    loop {
        let filas = app.panorama().await.expect("vuelta").filas;
        if filas.iter().filter(|t| enteros(t)).count() >= cuantos {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    println!("\nabiertos");
    let inicio = Instant::now();
    app.panorama().await.expect("vuelta");
    println!("\nvuelta {}", inicio.elapsed().as_millis());
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

async fn directas(pedido: &Value, salida: &Path) {
    let gestor = Directas::nueva_para_pruebas(&salida.join(".estado"));
    let linea = crate::linea::Linea::default();
    if pedido["respira"] == true {
        gestor.con_linea(linea.clone());
        linea.vigilar(&tokio::runtime::Handle::current());
    }
    println!("\nlisto");
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
    let inicio = Instant::now();
    // El límite de la persona, y a qué segundo lo pone.
    let tope = pedido["tope"].as_u64().and_then(|t| u32::try_from(t).ok());
    let desde = Duration::from_secs(pedido["tope_a"].as_u64().unwrap_or(0));
    let mut cedio = false;
    let direcciones = textos(&pedido["direcciones"]);
    // Con espejos, todas son del mismo archivo y la primera es la principal.
    let (principales, espejos) = if pedido["espejos"] == true {
        direcciones.split_at(1)
    } else {
        (&direcciones[..], &[][..])
    };
    let espejos: Vec<String> = espejos
        .iter()
        .map(|e| e.to_str().expect("texto").to_owned())
        .collect();
    for url in principales {
        let url = url.to_str().expect("texto");
        gestor
            .agregar_con_espejos(url, &espejos, None, salida.to_path_buf(), None)
            .expect("alta");
    }
    loop {
        if inicio.elapsed() >= desde {
            gestor.limites(tope.and_then(std::num::NonZeroU32::new));
        }
        cedio |= linea.respiro() == crate::linea::Respiro::DejaSitio;
        let lista = gestor.transferencias();
        if let Some(mala) = lista.iter().find(|t| t.estado == EstadoDescarga::Error) {
            panic!("{} no se ha podido bajar", mala.nombre);
        }
        if lista
            .iter()
            .filter(|t| t.estado == EstadoDescarga::Completada)
            .count()
            == principales.len()
        {
            break;
        }
        tokio::time::sleep(MIRADA).await;
    }
    println!("\nhecho {}", inicio.elapsed().as_millis());
    println!("\ncedio {cedio}");
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

/// Solo el paso por el que bajan los vídeos: dice su puerto, y quien mide baja por él.
async fn paso(pedido: &Value) {
    let linea = crate::linea::Linea::default();
    let paso = std::sync::Arc::new(crate::tunel::Paso::nuevo(true));
    if pedido["respira"] == true {
        paso.con_linea(linea.clone());
        linea.vigilar(&tokio::runtime::Handle::current());
    }
    let espera = Duration::from_secs(30);
    let resolutor = undaload_sources::net::ReqwestTransport::new(espera, None);
    let politica = crate::directa::PoliticaRed::PRUEBAS_LOCAL;
    let donde = crate::tunel::abrir(std::sync::Arc::new(resolutor), politica, paso, None)
        .await
        .expect("paso");
    println!("\nlisto {} {}", donde.puerto(), donde.direccion());
    tokio::task::spawn_blocking(esperar_salida)
        .await
        .expect("orden");
}

/// `UNDALOAD_BANCO` es un JSON con `clase` («torrents», «subir», «reabrir», «lejos», «directas» o «paso»), `salida` y lo
/// que se mueve.
#[test]
#[ignore = "lo usa scripts/banco"]
fn banco() {
    let pedido = std::env::var("UNDALOAD_BANCO").expect("UNDALOAD_BANCO");
    let pedido: Value = serde_json::from_str(&pedido).expect("JSON");
    let salida = PathBuf::from(pedido["salida"].as_str().expect("salida"));
    EN_MARCHA.store(true, Ordering::Relaxed);
    let ventana = pedido["ventana"].as_u64().unwrap_or(0);
    VENTANA.store(ventana as usize, Ordering::Relaxed);
    // Como la app al arrancar.
    crate::rqbit::ampliar_archivos();
    let motor = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("motor");
    motor.block_on(async {
        match pedido["clase"].as_str() {
            Some("torrents") => torrents(&pedido, &salida).await,
            Some("subir") => subir(&pedido, &salida).await,
            Some("lejos") => lejos(&pedido, &salida).await,
            Some("reabrir") => reabrir(&pedido, &salida).await,
            Some("directas") => directas(&pedido, &salida).await,
            Some("paso") => paso(&pedido).await,
            otra => panic!("clase {otra:?}"),
        }
    });
}

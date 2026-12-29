//! Lo que intentaría alguien de la misma red que no quiere bien. Una prueba por cada cosa.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_util::sync::CancellationToken;

use crate::cliente::{Linea, Sitio};
use crate::escucha::{Respuesta as Contesta, estado, json, leer_json, lleno};
use crate::mensajes::{Acuerdo, Ficha, Oferta, Presentacion, RAIZ};
use crate::pareja::{CAMINO as PAREJA, INTENTOS};
use crate::vecindad::{
    Clase, Como, Conocido, Estado, Llegado, Marcha, Opciones, Paso, Respuesta, Vecindad,
};
use crate::{Fallo, Huella, Identidad, Red, tls};

struct Victima {
    casa: Vecindad,
    llegan: UnboundedReceiver<Llegado>,
    raiz: PathBuf,
    sitio: Sitio,
}

impl Victima {
    fn nueva() -> Self {
        let raiz = std::env::temp_dir().join(format!("casa-ataque-{}", crate::escucha::al_azar()));
        std::fs::create_dir_all(raiz.join("llegada")).unwrap();
        let llegada = raiz.join("llegada");
        let (casa, llegan) = Vecindad::nueva(Opciones {
            identidad: Identidad::nueva().unwrap(),
            alias: "Víctima".to_owned(),
            llegada: Box::new(move || llegada.clone()),
            conocidos: Vec::new(),
            guardar: Box::new(|_| {}),
            puerto: Some(0),
            suyo: None,
        });
        casa.encender_en(vec![Red::propia()]);
        let Estado::Encendida(donde) = casa.mirar().borrow().estado.clone() else {
            panic!("no escucha");
        };
        let sitio = Sitio {
            red: Red::propia(),
            ip: donde[0].0,
            puerto: donde[0].1,
        };
        Self {
            casa,
            llegan,
            raiz,
            sitio,
        }
    }

    /// Dice que sí a todo lo que pidan.
    fn confiada(&self) {
        let (casa, mut foto) = (self.casa.clone(), self.casa.mirar());
        tokio::spawn(async move {
            while foto.changed().await.is_ok() {
                let piden = foto.borrow_and_update().peticiones.clone();
                piden
                    .iter()
                    .for_each(|p| casa.responder(p.id, Respuesta::Si));
            }
        });
    }

    fn piden(&self) -> usize {
        self.casa.mirar().borrow().peticiones.len()
    }
}

impl Drop for Victima {
    fn drop(&mut self) {
        self.casa.apagar();
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

struct Malo {
    yo: Identidad,
    linea: Linea,
}

impl Malo {
    async fn contra(v: &Victima) -> Self {
        let yo = Identidad::nueva().unwrap();
        let linea = Linea::abrir(&yo, &v.sitio, None).await.unwrap();
        Self { yo, linea }
    }

    fn oferta(&self, archivos: &[(&str, u64)]) -> Oferta {
        let files = archivos.iter().enumerate().map(|(i, (nombre, size))| {
            let ficha = Ficha {
                id: i.to_string(),
                file_name: (*nombre).to_owned(),
                size: *size,
                file_type: String::new(),
                sha256: None,
                preview: None,
                metadata: None,
            };
            (i.to_string(), ficha)
        });
        Oferta {
            info: Presentacion::mia("Malo", &self.yo.huella(), 1),
            files: files.collect(),
        }
    }

    async fn ofrece(&mut self, oferta: &Oferta) -> (StatusCode, Option<Acuerdo>) {
        let camino = format!("{RAIZ}/prepare-upload");
        let (r, dicho) = self.linea.decir(&camino, oferta).await.unwrap();
        (r, serde_json::from_slice(&dicho).ok())
    }

    async fn sube(&mut self, a: &Acuerdo, cual: &str, datos: &[u8]) -> StatusCode {
        let camino = subida(a, cual);
        let cuerpo = lleno(datos.to_vec());
        let r = self.linea.pedir(&camino, "", datos.len() as u64, cuerpo);
        r.await.unwrap().status()
    }
}

fn subida(a: &Acuerdo, cual: &str) -> String {
    let permiso = a.files.get(cual).map_or("", String::as_str);
    format!(
        "{RAIZ}/upload?sessionId={}&fileId={cual}&token={permiso}",
        a.session_id
    )
}

/// Bytes tal cual por una conexión cifrada: lo que un cliente bien hecho no deja mandar.
async fn a_pelo(yo: &Identidad, v: &Victima, dice: &[u8]) -> String {
    let tcp = tokio::net::TcpStream::connect((v.sitio.ip, v.sitio.puerto));
    let nombre = ServerName::try_from("localhost").unwrap();
    let conector = tls::para_llamar(yo, None).unwrap();
    let mut tls = conector.connect(nombre, tcp.await.unwrap()).await.unwrap();
    let _ = tls.write_all(dice).await;
    let _ = tls.flush().await;
    let mut dicho = Vec::new();
    let leer = tls.read_to_end(&mut dicho);
    let _ = tokio::time::timeout(Duration::from_secs(9), leer).await;
    String::from_utf8_lossy(&dicho).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn ninguna_ruta_sale_de_la_carpeta() {
    let mut v = Victima::nueva();
    v.confiada();
    let mut malo = Malo::contra(&v).await;
    let nombres = [
        "../../fuera.txt",
        "/tmp/fuera.txt",
        "..\\..\\fuera.txt",
        "a/../../fuera.txt",
        "bien/dentro.txt",
        "\u{202e}txt.fuera",
    ];
    let archivos: Vec<_> = nombres.iter().map(|n| (*n, 1)).collect();
    let (r, acuerdo) = malo.ofrece(&malo.oferta(&archivos)).await;
    assert_eq!(r, StatusCode::OK);
    let acuerdo = acuerdo.unwrap();
    for i in 0..nombres.len() {
        assert_eq!(
            malo.sube(&acuerdo, &i.to_string(), b"x").await,
            StatusCode::OK
        );
    }
    let l = v.llegan.recv().await.unwrap();
    assert!(l.ruta.starts_with(v.raiz.join("llegada")));
    let hay: Vec<_> = std::fs::read_dir(&v.raiz).unwrap().flatten().collect();
    assert_eq!(hay.len(), 1, "nada fuera: {hay:?}");
    assert!(l.ruta.join("bien/dentro.txt").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn un_enlace_en_el_sitio_de_llegada_no_se_sigue() {
    let v = Victima::nueva();
    v.confiada();
    let otra = v.raiz.join("otra");
    std::fs::create_dir(&otra).unwrap();
    std::os::unix::fs::symlink(&otra, v.raiz.join("llegada/.undaload-casa")).unwrap();
    let mut malo = Malo::contra(&v).await;
    let (r, _) = malo.ofrece(&malo.oferta(&[("a", 1)])).await;
    assert_eq!(r, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(std::fs::read_dir(otra).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_se_admite_ni_un_byte_mas_ni_uno_menos() {
    let mut v = Victima::nueva();
    v.confiada();
    let mut malo = Malo::contra(&v).await;
    let (_, acuerdo) = malo
        .ofrece(&malo.oferta(&[("a", 4), ("b", 4), ("c", 4)]))
        .await;
    let acuerdo = acuerdo.unwrap();
    // Dice otro tamaño del que ofreció.
    assert_eq!(
        malo.sube(&acuerdo, "0", b"cinco").await,
        StatusCode::BAD_REQUEST
    );
    // No dice cuánto manda, y no para.
    let mut dice = format!(
        "POST {} HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n",
        subida(&acuerdo, "1")
    )
    .into_bytes();
    for _ in 0..1_000 {
        dice.extend_from_slice(b"10\r\n0123456789abcdef\r\n");
    }
    let r = a_pelo(&malo.yo, &v, &dice).await;
    assert!(r.starts_with("HTTP/1.1 400"), "{r}");
    assert_eq!(malo.sube(&acuerdo, "2", b"bien").await, StatusCode::OK);
    let l = v.llegan.recv().await.unwrap();
    assert_eq!(l.bytes, 4);
    let hay: Vec<_> = std::fs::read_dir(&l.ruta).unwrap().flatten().collect();
    assert_eq!(hay.len(), 1, "solo el bueno: {hay:?}");
}

/// Con el mismo permiso, mientras el primero entra y después de que acabe: lo recibido no se pierde ni cambia.
#[tokio::test(flavor = "multi_thread")]
async fn pedir_otra_vez_el_mismo_archivo_no_toca_lo_recibido() {
    let mut v = Victima::nueva();
    v.confiada();
    let mut malo = Malo::contra(&v).await;
    let (_, acuerdo) = malo.ofrece(&malo.oferta(&[("a", 4), ("b", 4)])).await;
    let acuerdo = acuerdo.unwrap();
    assert_eq!(malo.sube(&acuerdo, "0", b"hola").await, StatusCode::OK);
    // Ya acabado: el permiso está gastado.
    for _ in 0..3 {
        assert_eq!(
            malo.sube(&acuerdo, "0", b"otra").await,
            StatusCode::FORBIDDEN
        );
    }
    // A medias, y su conexión sigue abierta sin decir nada.
    let dice = format!(
        "POST {} HTTP/1.1\r\nHost: x\r\nContent-Length: 4\r\n\r\nxx",
        subida(&acuerdo, "1")
    );
    let conector = tls::para_llamar(&malo.yo, None).unwrap();
    let tcp = tokio::net::TcpStream::connect((v.sitio.ip, v.sitio.puerto));
    let nombre = ServerName::try_from("localhost").unwrap();
    let mut primera = conector.connect(nombre, tcp.await.unwrap()).await.unwrap();
    primera.write_all(dice.as_bytes()).await.unwrap();
    primera.flush().await.unwrap();
    let entra = || {
        let foto = v.casa.mirar().borrow().clone();
        foto.traslados.first().is_some_and(|t| t.bytes == 6)
    };
    for _ in 0..500 {
        if entra() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(entra(), "no ha empezado a entrar");
    assert_eq!(malo.sube(&acuerdo, "1", b"bien").await, StatusCode::OK);
    let l = v.llegan.recv().await.unwrap();
    assert_eq!(std::fs::read(l.ruta.join("a")).unwrap(), b"hola");
    assert_eq!(std::fs::read(l.ruta.join("b")).unwrap(), b"bien");
    drop(primera);
}

/// La conexión se va con el archivo ya entero y sin contestar. Al volver a mandarlo se encontraba puesto, fallaba y lo
/// borraba; y si no volvía nadie, se tiraba.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_llego_entero_sin_poder_decirlo_se_queda() {
    for vuelve in [true, false] {
        let mut v = Victima::nueva();
        v.confiada();
        let mut malo = Malo::contra(&v).await;
        let (_, acuerdo) = malo.ofrece(&malo.oferta(&[("a", 4), ("b", 4)])).await;
        let acuerdo = acuerdo.unwrap();
        let sesion = v.casa.0.dentro().sesiones[&acuerdo.session_id].clone();
        sesion.dejar_entero("0", b"hola");
        if vuelve {
            assert_eq!(malo.sube(&acuerdo, "0", b"hola").await, StatusCode::OK);
        }
        assert_eq!(malo.sube(&acuerdo, "1", b"bien").await, StatusCode::OK);
        if !vuelve {
            // Se cansa de esperar a que vuelva.
            sesion.cerrar(&v.casa.0, Some(Fallo::Cortado));
        }
        let l = v.llegan.recv().await.unwrap();
        assert_eq!(
            (l.bytes, std::fs::read(l.ruta.join("a")).unwrap()),
            (8, b"hola".to_vec())
        );
        assert_eq!(std::fs::read(l.ruta.join("b")).unwrap(), b"bien");
        let foto = v.casa.mirar().borrow().clone();
        assert_eq!(foto.traslados[0].marcha, Marcha::Hecho, "vuelve: {vuelve}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_desmedido_se_rechaza_sin_preguntar_a_nadie() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    let enorme = malo.oferta(&[("a", 1 << 60)]);
    assert_eq!(
        malo.ofrece(&enorme).await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );
    let da_la_vuelta = malo.oferta(&[("a", u64::MAX), ("b", 2)]);
    assert_eq!(malo.ofrece(&da_la_vuelta).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        malo.ofrece(&malo.oferta(&[])).await.0,
        StatusCode::BAD_REQUEST
    );
    let muchos = malo.oferta(&vec![("a", 0); 20_001]);
    assert_eq!(malo.ofrece(&muchos).await.0, StatusCode::PAYLOAD_TOO_LARGE);
    // Un JSON que no acaba se corta por su tope, sin guardarlo en memoria.
    let largo = "x".repeat(25 * 1024 * 1024);
    let camino = format!("{RAIZ}/prepare-upload");
    let r = malo.linea.decir(&camino, &largo).await;
    assert!(
        matches!(
            r,
            Ok((StatusCode::PAYLOAD_TOO_LARGE, _)) | Err(Fallo::Cortado)
        ),
        "{r:?}"
    );
    assert_eq!(v.piden(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn nadie_se_hace_pasar_por_otro() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    let otra = Huella::leer(&"AB".repeat(32)).unwrap();
    let mut oferta = malo.oferta(&[("a", 1)]);
    oferta.info.fingerprint = otra.to_string();
    assert_eq!(malo.ofrece(&oferta).await.0, StatusCode::FORBIDDEN);
    // Al presentarse tampoco: no sale en la lista con la huella de otro.
    let camino = format!("{RAIZ}/register");
    let (r, _) = malo.linea.decir(&camino, &oferta.info).await.unwrap();
    assert_eq!(r, StatusCode::OK);
    let visto = v.casa.mirar().borrow().clone();
    assert!(!visto.aparatos.iter().any(|a| a.huella == otra));
    // Sin certificado no se entra.
    let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(tokio_rustls::rustls::RootCertStore::empty())
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((v.sitio.ip, v.sitio.puerto)).await;
    let conector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
    let nombre = ServerName::try_from("localhost").unwrap();
    // Con TLS 1.3 el no llega después de saludar.
    if let Ok(mut tls) = conector.connect(nombre, tcp.unwrap()).await {
        let _ = tls
            .write_all(b"GET /api/localsend/v2/info HTTP/1.1\r\n\r\n")
            .await;
        let mut dicho = Vec::new();
        let _ = tls.read_to_end(&mut dicho).await;
        assert!(dicho.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn quien_se_pone_en_su_sitio_no_recibe_ni_el_nombre_de_lo_que_se_manda() {
    let (v, impostor) = (Victima::nueva(), Victima::nueva());
    impostor.confiada();
    // Se conoce a la víctima, y luego en su dirección contesta otro.
    let llama = format!("{}:{}", v.sitio.ip, v.sitio.puerto);
    let huella = impostor.casa.llamar(&llama).await.unwrap();
    assert_eq!(huella, v.casa.huella());
    let r = Linea::abrir(&Identidad::nueva().unwrap(), &impostor.sitio, Some(huella)).await;
    assert_eq!(r.err(), Some(Fallo::NoEsEl));
    assert_eq!(impostor.piden(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_permiso_es_de_quien_lo_pidio_y_vale_una_vez() {
    let v = Victima::nueva();
    v.confiada();
    let (mut bueno, mut malo) = (Malo::contra(&v).await, Malo::contra(&v).await);
    let (_, acuerdo) = bueno.ofrece(&bueno.oferta(&[("a", 1), ("b", 1)])).await;
    let acuerdo = acuerdo.unwrap();
    assert_eq!(malo.sube(&acuerdo, "0", b"x").await, StatusCode::FORBIDDEN);
    let inventado = Acuerdo {
        session_id: acuerdo.session_id.clone(),
        files: HashMap::from([("0".to_owned(), "x".repeat(43))]),
    };
    assert_eq!(
        bueno.sube(&inventado, "0", b"x").await,
        StatusCode::FORBIDDEN
    );
    let cambiado = Acuerdo {
        session_id: acuerdo.session_id.clone(),
        files: HashMap::from([("0".to_owned(), acuerdo.files["1"].clone())]),
    };
    assert_eq!(
        bueno.sube(&cambiado, "0", b"x").await,
        StatusCode::FORBIDDEN
    );
    // Otro no puede parar lo suyo.
    let parar = format!("{RAIZ}/cancel?sessionId={}", acuerdo.session_id);
    malo.linea.decir(&parar, &()).await.unwrap();
    assert_eq!(bueno.sube(&acuerdo, "0", b"x").await, StatusCode::OK);
    assert_eq!(bueno.sube(&acuerdo, "0", b"y").await, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_llega_distinto_de_como_salio_no_se_queda() {
    let mut v = Victima::nueva();
    v.confiada();
    let mut malo = Malo::contra(&v).await;
    let mut oferta = malo.oferta(&[("a", 1), ("b", 1)]);
    oferta.files.get_mut("0").unwrap().sha256 = Some("0".repeat(64));
    let acuerdo = malo.ofrece(&oferta).await.1.unwrap();
    for _ in 0..3 {
        let r = malo.sube(&acuerdo, "0", b"x").await;
        assert_eq!(r, StatusCode::UNPROCESSABLE_ENTITY);
    }
    // Con tres intentos ya vale.
    assert_eq!(malo.sube(&acuerdo, "0", b"x").await, StatusCode::FORBIDDEN);
    assert_eq!(malo.sube(&acuerdo, "1", b"x").await, StatusCode::OK);
    let l = v.llegan.recv().await.unwrap();
    assert_eq!(l.bytes, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quien_insiste_se_le_deja_de_ensenar() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    let (casa, mut foto) = (v.casa.clone(), v.casa.mirar());
    let vistas = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
    let suyas = vistas.clone();
    tokio::spawn(async move {
        while foto.changed().await.is_ok() {
            let piden = foto.borrow_and_update().peticiones.clone();
            for p in piden {
                suyas.lock().unwrap().insert(p.id);
                casa.responder(p.id, Respuesta::No);
            }
        }
    });
    for _ in 0..8 {
        let r = malo.ofrece(&malo.oferta(&[("a", 1)])).await.0;
        assert_eq!(r, StatusCode::FORBIDDEN);
    }
    assert_eq!(vistas.lock().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn muchas_conexiones_o_muy_lentas_no_dejan_fuera_a_los_demas() {
    let v = Victima::nueva();
    let yo = Identidad::nueva().unwrap();
    let mut abiertas = Vec::new();
    for _ in 0..40 {
        let tcp = tokio::net::TcpStream::connect((v.sitio.ip, v.sitio.puerto)).await;
        abiertas.push(tcp.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Las de más se cierran sin contestar.
    let mut cerradas = 0;
    for tcp in &mut abiertas {
        let mut hueco = [0; 1];
        let lee = tokio::time::timeout(Duration::from_millis(5), tcp.read(&mut hueco)).await;
        cerradas += usize::from(matches!(lee, Ok(Ok(0) | Err(_))));
    }
    assert_eq!(cerradas, 16);
    abiertas.clear();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Media petición y a esperar: se corta sola.
    let antes = std::time::Instant::now();
    let r = a_pelo(&yo, &v, b"POST /api HTTP/1.1\r\nHo").await;
    assert!(antes.elapsed() < Duration::from_secs(8), "{r}");
    // Y se sigue atendiendo.
    assert!(Linea::abrir(&yo, &v.sitio, None).await.is_ok());
}

/// Uno que escucha con su propio certificado y contesta lo que le parezca.
struct Impostor {
    yo: Arc<Identidad>,
    donde: String,
    corte: CancellationToken,
}

impl Impostor {
    /// A lo de emparejarse contesta `hace`, que recibe lo que le dicen.
    fn nuevo<F>(hace: impl Fn(serde_json::Value) -> F + Clone + Send + 'static) -> Self
    where
        F: Future<Output = Contesta> + Send + 'static,
    {
        Self::con(Arc::new(Identidad::nueva().unwrap()), hace)
    }

    fn con<F>(
        yo: Arc<Identidad>,
        hace: impl Fn(serde_json::Value) -> F + Clone + Send + 'static,
    ) -> Self
    where
        F: Future<Output = Contesta> + Send + 'static,
    {
        let red = Red::propia();
        let oyente = red.escuchar(0).unwrap();
        let sitio = oyente.local_addr().unwrap();
        let corte = CancellationToken::new();
        let suya = Presentacion::mia("Ana", &yo.huella(), sitio.port());
        let servicio = move |peticion: Request<Incoming>, _| {
            let (hace, suya) = (hace.clone(), suya.clone());
            async move {
                if peticion.uri().path() != PAREJA {
                    return json(&suya);
                }
                match leer_json(peticion.into_body(), 1 << 16).await {
                    Ok(dice) => hace(dice).await,
                    Err(r) => r,
                }
            }
        };
        tokio::spawn(crate::escucha::atender(
            oyente,
            red,
            Some(tls::para_aparatos(&yo).unwrap()),
            Arc::default(),
            corte.clone(),
            servicio,
        ));
        Self {
            yo,
            donde: sitio.to_string(),
            corte,
        }
    }

    /// Se pone delante de otro y le reenvía todo tal cual. Solo cambia de quién es, que es lo único que no puede
    /// falsificar.
    fn en_medio(de: &Victima) -> Self {
        let yo = Arc::new(Identidad::nueva().unwrap());
        let (suyo, sitio) = (yo.clone(), de.sitio.clone());
        Self::con(yo, move |mut dice| {
            let (suyo, sitio) = (suyo.clone(), sitio.clone());
            async move {
                if dice["paso"] == "llama" {
                    dice["quien"]["fingerprint"] = suyo.huella().to_string().into();
                }
                let mut linea = Linea::abrir(&suyo, &sitio, None).await.unwrap();
                match linea.decir(PAREJA, &dice).await {
                    Ok((r, dicho)) => {
                        let mut suya = estado(r);
                        *suya.body_mut() = lleno(dicho);
                        suya
                    }
                    Err(_) => estado(StatusCode::BAD_GATEWAY),
                }
            }
        })
    }
}

impl Drop for Impostor {
    fn drop(&mut self) {
        self.corte.cancel();
    }
}

type Fin = tokio::task::JoinHandle<Result<(), Fallo>>;

/// Pulsa «Emparejar» con el que hay en esa dirección.
async fn empareja(v: &Victima, donde: &str) -> Fin {
    let quien = v.casa.llamar(donde).await.unwrap();
    let casa = v.casa.clone();
    tokio::spawn(async move { casa.emparejar(&quien).await })
}

fn donde(v: &Victima) -> String {
    format!("{}:{}", v.sitio.ip, v.sitio.puerto)
}

async fn hasta(v: &Victima, vale: impl Fn(&Paso) -> bool) -> Paso {
    let mut foto = v.casa.mirar();
    let esta = foto.wait_for(|f| f.pareja.as_ref().is_some_and(|p| vale(&p.paso)));
    let esta = tokio::time::timeout(Duration::from_secs(20), esta).await;
    let foto = esta.expect("no llega").unwrap();
    foto.pareja.as_ref().unwrap().paso.clone()
}

/// En qué ha quedado para quien escribía.
async fn como_acaba(v: &Victima) -> Como {
    let mut foto = v.casa.mirar();
    let acaba = foto.wait_for(|f| f.acabada.is_some());
    let acaba = tokio::time::timeout(Duration::from_secs(20), acaba).await;
    let foto = acaba.expect("no acaba").unwrap();
    foto.acabada.as_ref().unwrap().como
}

/// El número que tiene a la vista cuando quedan esos intentos.
async fn el_que_ensena(v: &Victima, intentos: u8) -> String {
    let paso = hasta(
        v,
        |p| matches!(p, Paso::Ensena { quedan, .. } if *quedan == intentos),
    );
    match paso.await {
        Paso::Ensena { numero, .. } => numero.cifras().to_owned(),
        otro => panic!("{otro:?}"),
    }
}

fn se_fia(v: &Victima) -> bool {
    !v.casa.0.dentro().conocidos.is_empty()
}

/// Uno cualquiera que no es ese.
fn otro_que(numero: &str) -> String {
    format!("{:06}", (numero.parse::<u32>().unwrap() + 1) % 1_000_000)
}

/// Uno se pone en medio de verdad: escucha para el que llama, llama al que contesta y lo reenvía todo. La persona hace
/// lo que tiene que hacer y escribe el número bueno, las tres veces.
#[tokio::test(flavor = "multi_thread")]
async fn quien_se_pone_en_medio_y_lo_reenvia_todo_no_consigue_nada() {
    let (luis, ana) = (Victima::nueva(), Victima::nueva());
    let medio = Impostor::en_medio(&ana);
    let fin = empareja(&luis, &medio.donde).await;
    for quedan in (1..=INTENTOS).rev() {
        let numero = el_que_ensena(&luis, quedan).await;
        hasta(&ana, |p| *p == Paso::Escribe { quedan }).await;
        assert!(ana.casa.escribir_numero(&numero));
    }
    assert_eq!(fin.await.unwrap(), Err(Fallo::Agotado));
    assert_eq!(como_acaba(&ana).await, Como::Agotada);
    assert!(!se_fia(&luis) && !se_fia(&ana));
}

/// Lo mismo sin nadie en medio: es él quien lo impide, y no otra cosa. La persona tarda en confirmar más de lo que
/// aguanta abierta una conexión callada.
#[tokio::test(flavor = "multi_thread")]
async fn sin_nadie_en_medio_se_emparejan_aunque_se_tarde_en_confirmar() {
    let (luis, ana) = (Victima::nueva(), Victima::nueva());
    let fin = empareja(&luis, &donde(&ana)).await;
    let numero = el_que_ensena(&luis, INTENTOS).await;
    hasta(&ana, |p| matches!(p, Paso::Escribe { .. })).await;
    assert!(ana.casa.escribir_numero(&numero));
    hasta(&luis, |p| *p == Paso::Confirma).await;
    hasta(&ana, |p| *p == Paso::Falta).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!se_fia(&luis) && !se_fia(&ana), "falta confirmarlo");
    luis.casa.confirmar_pareja();
    assert_eq!(fin.await.unwrap(), Ok(()));
    assert!(se_fia(&luis) && se_fia(&ana));
}

/// Uno que contesta por su cuenta, sin saber el número: dice que sí, se inventa la prueba o devuelve lo que le mandan.
#[tokio::test(flavor = "multi_thread")]
async fn quien_contesta_sin_saber_el_numero_no_llega_a_que_se_confirme() {
    let luis = Victima::nueva();
    let mut vistos = Vec::new();
    for manera in 0..3 {
        // No contesta hasta que aquí se haya visto el número.
        let (visto, espera) = tokio::sync::watch::channel(false);
        let malo = Impostor::nuevo(move |dice| {
            let mut espera = espera.clone();
            async move {
                if dice["paso"] == "escribe" {
                    let _ = espera.wait_for(|si| *si).await;
                }
                match (dice["paso"].as_str(), manera) {
                    (Some("llama"), _) => json(&serde_json::json!({"version": 3})),
                    (Some("escribe"), 0) => json(&serde_json::json!({
                        "si": true, "mensaje": dice["mensaje"], "prueba": dice["mensaje"]
                    })),
                    (Some("escribe"), 1) => {
                        let mut suyo = vec![0x42];
                        // El punto base de la curva: un mensaje bien hecho.
                        suyo.push(0x58);
                        suyo.extend([0x66; 31]);
                        let b64 =
                            |b: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b);
                        json(&serde_json::json!({"mensaje": b64(&suyo), "prueba": b64(&[7; 32])}))
                    }
                    _ => json(&serde_json::json!({"si": true})),
                }
            }
        });
        let fin = empareja(&luis, &malo.donde).await;
        let vista = async {
            let mut foto = luis.casa.mirar();
            let foto = foto.wait_for(|f| {
                let paso = f.pareja.as_ref().map(|p| &p.paso);
                assert!(!matches!(paso, Some(Paso::Confirma | Paso::Cierra)));
                paso.is_some()
            });
            match foto.await.unwrap().pareja.as_ref().map(|p| p.paso.clone()) {
                Some(Paso::Ensena { numero, .. }) => numero,
                otro => panic!("{otro:?}"),
            }
        };
        let vista = tokio::time::timeout(Duration::from_secs(20), vista).await;
        vistos.push(vista.expect("no sale"));
        visto.send(true).unwrap();
        let sale = if manera == 2 {
            Fallo::Cortado
        } else {
            Fallo::Agotado
        };
        assert_eq!(fin.await.unwrap(), Err(sale), "manera {manera}");
        assert!(!se_fia(&luis));
        // Confirmar cuando ya no hay nada que confirmar no hace nada.
        luis.casa.confirmar_pareja();
        assert!(!se_fia(&luis));
    }
    vistos.dedup();
    assert_eq!(vistos.len(), 3, "cada vez, otro número");
}

impl Malo {
    fn llama(&self) -> serde_json::Value {
        let quien = Presentacion::mia("Malo", &self.yo.huella(), 1);
        serde_json::json!({"paso": "llama", "quien": quien, "version": 3})
    }

    async fn dice(&mut self, que: &serde_json::Value) -> (StatusCode, serde_json::Value) {
        let (r, dicho) = self.linea.decir(PAREJA, que).await.unwrap();
        (r, serde_json::from_slice(&dicho).unwrap_or_default())
    }
}

/// Contra quien escribe: cerrar sin haber demostrado nada, devolverle su propia prueba o meterse en lo de otro.
#[tokio::test(flavor = "multi_thread")]
async fn a_quien_escribe_no_se_le_cierra_sin_demostrar_que_se_sabe_el_numero() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    let cierra = serde_json::json!({"paso": "cierra", "si": true});
    assert_eq!(malo.dice(&malo.llama()).await.0, StatusCode::OK);
    assert_eq!(malo.dice(&cierra).await.0, StatusCode::FORBIDDEN);

    let yo = malo.yo.huella();
    let suyo = v.casa.huella();
    // Prueba con un número: la persona ha escrito otro.
    let (_, mensaje) = crate::pareja::un_mensaje_de_quien_llama("111111", &yo, &suyo);
    let escribe = serde_json::json!({"paso": "escribe", "mensaje": mensaje});
    let ((r, dicho), ()) = tokio::join!(malo.dice(&escribe), async {
        hasta(&v, |p| matches!(p, Paso::Escribe { .. })).await;
        let mut otro = Malo::contra(&v).await;
        for que in [
            escribe.clone(),
            cierra.clone(),
            serde_json::json!({"paso": "cierra", "si": false}),
            serde_json::json!({"paso": "era", "prueba": ""}),
        ] {
            assert_eq!(otro.dice(&que).await.0, StatusCode::FORBIDDEN);
        }
        assert!(v.casa.escribir_numero("482913"));
    });
    assert_eq!(r, StatusCode::OK);
    assert_eq!(malo.dice(&cierra).await.0, StatusCode::FORBIDDEN);
    // La que le ha dado él, devuelta.
    let era = serde_json::json!({"paso": "era", "prueba": dicho["prueba"]});
    assert_eq!(malo.dice(&era).await.0, StatusCode::FORBIDDEN);
    assert_eq!(malo.dice(&cierra).await.0, StatusCode::FORBIDDEN);
    assert!(v.casa.mirar().borrow().pareja.is_none() && !se_fia(&v));
}

/// Probar números no sirve de nada: a las tres se acaba, y seguir pide empezar con otro.
#[tokio::test(flavor = "multi_thread")]
async fn a_las_tres_se_acaba_y_lo_ya_emparejado_no_se_toca() {
    let (luis, ana) = (Victima::nueva(), Victima::nueva());
    let quien = luis.casa.llamar(&donde(&ana)).await.unwrap();
    let (de_ana, _) = luis.casa.0.sitio_de(&quien).unwrap();
    luis.casa.0.fiarse(&de_ana, false);
    let antes = luis.casa.0.dentro().conocidos.clone();
    let fin = empareja(&luis, &donde(&ana)).await;
    let mut numeros = Vec::new();
    for quedan in (1..=INTENTOS).rev() {
        let numero = el_que_ensena(&luis, quedan).await;
        hasta(&ana, |p| *p == Paso::Escribe { quedan }).await;
        assert!(ana.casa.escribir_numero(&otro_que(&numero)));
        assert!(!ana.casa.escribir_numero(&numero), "de uno en uno");
        numeros.push(numero);
    }
    numeros.dedup();
    assert_eq!(numeros.len(), 1, "mientras quedan intentos es el mismo");
    assert_eq!(fin.await.unwrap(), Err(Fallo::Agotado));
    assert_eq!(como_acaba(&ana).await, Como::Agotada);
    assert!(!ana.casa.escribir_numero(&numeros[0]), "ya no vale");
    assert!(!se_fia(&ana));
    assert_eq!(luis.casa.0.dentro().conocidos, antes);

    // De nuevo, con otro número y con los tres intentos.
    let fin = empareja(&luis, &donde(&ana)).await;
    let numero = el_que_ensena(&luis, INTENTOS).await;
    hasta(&ana, |p| *p == Paso::Escribe { quedan: INTENTOS }).await;
    luis.casa.dejar_pareja();
    assert_eq!(fin.await.unwrap(), Err(Fallo::Parado));
    assert_ne!(numeros[0], numero);
}

/// Quien insiste sin parar tampoco pasa de tres, aunque no diga nunca que se ha acabado.
#[tokio::test(flavor = "multi_thread")]
async fn quien_no_cuenta_los_intentos_tampoco_tiene_mas() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    assert_eq!(malo.dice(&malo.llama()).await.0, StatusCode::OK);
    let (yo, suyo) = (malo.yo.huella(), v.casa.huella());
    for i in 0..=INTENTOS {
        let (_, mensaje) = crate::pareja::un_mensaje_de_quien_llama("111111", &yo, &suyo);
        let escribe = serde_json::json!({"paso": "escribe", "mensaje": mensaje});
        if i == INTENTOS {
            assert_eq!(malo.dice(&escribe).await.0, StatusCode::FORBIDDEN);
            break;
        }
        let ((r, _), ()) = tokio::join!(malo.dice(&escribe), async {
            hasta(&v, |p| {
                *p == Paso::Escribe {
                    quedan: INTENTOS - i,
                }
            })
            .await;
            assert!(v.casa.escribir_numero("482913"));
        });
        assert_eq!(r, StatusCode::OK);
    }
    let foto = v.casa.mirar().borrow().clone();
    assert!(foto.pareja.is_none());
    assert_eq!(foto.acabada.map(|a| a.como), Some(Como::Agotada));
}

/// Si a quien llama no le llega la respuesta, dice que no y el otro lo deshace. Solo él, y solo lo que él ha cerrado.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_uno_cierra_solo_lo_deshace_el_y_no_borra_lo_de_antes() {
    for ya_era_de_confianza in [false, true] {
        let v = Victima::nueva();
        let mut malo = Malo::contra(&v).await;
        malo.dice(&malo.llama()).await;
        let (yo, suyo) = (malo.yo.huella(), v.casa.huella());
        let (intento, mensaje) = crate::pareja::un_mensaje_de_quien_llama("482913", &yo, &suyo);
        let escribe = serde_json::json!({"paso": "escribe", "mensaje": mensaje});
        let ((r, dicho), ()) = tokio::join!(malo.dice(&escribe), async {
            hasta(&v, |p| matches!(p, Paso::Escribe { .. })).await;
            let con = v.casa.mirar().borrow().pareja.as_ref().unwrap().con.clone();
            if ya_era_de_confianza {
                v.casa.0.fiarse(&con, false);
            }
            assert!(v.casa.escribir_numero("482913"));
        });
        assert_eq!(r, StatusCode::OK);
        let prueba = intento(dicho["mensaje"].as_str().unwrap());
        let era = serde_json::json!({"paso": "era", "prueba": prueba});
        assert_eq!(malo.dice(&era).await.0, StatusCode::OK);
        let cierra = |si| serde_json::json!({"paso": "cierra", "si": si});
        assert_eq!(malo.dice(&cierra(true)).await.0, StatusCode::OK);
        let sabe = |v: &Victima| v.casa.0.dentro().conocidos.get(&yo).cloned();
        assert!(sabe(&v).is_some_and(|c| c.comprobado));

        let mut otro = Malo::contra(&v).await;
        assert_eq!(otro.dice(&cierra(false)).await.0, StatusCode::FORBIDDEN);
        assert!(sabe(&v).is_some());
        for sale in [StatusCode::OK, StatusCode::FORBIDDEN] {
            assert_eq!(malo.dice(&cierra(false)).await.0, sale);
            let queda = sabe(&v).map(|c| c.comprobado);
            assert_eq!(queda, ya_era_de_confianza.then_some(false));
        }
    }
}

/// El otro puede callarse a posta en el cierre: lo que diga la persona mientras tanto cuenta, y se le dice.
#[tokio::test(flavor = "multi_thread")]
async fn se_puede_dejar_mientras_el_otro_no_contesta_al_cierre() {
    let luis = Victima::nueva();
    let yo = Arc::new(Identidad::nueva().unwrap());
    let quienes = (luis.casa.huella(), yo.huella());
    let (escrito, numero) = tokio::sync::watch::channel(String::new());
    let (llega, mut llegan) = tokio::sync::mpsc::unbounded_channel();
    let callado = Impostor::con(yo, move |dice| {
        let (mut numero, llega) = (numero.clone(), llega.clone());
        async move {
            match dice["paso"].as_str() {
                Some("llama") => json(&serde_json::json!({"version": 3})),
                Some("escribe") => {
                    let numero = numero.wait_for(|n| !n.is_empty()).await.unwrap().clone();
                    let mensaje = dice["mensaje"].as_str().unwrap();
                    json(&crate::pareja::lo_que_contesta(
                        &numero,
                        (&quienes.0, &quienes.1),
                        mensaje,
                    ))
                }
                Some("cierra") => {
                    let si = dice["si"] == true;
                    llega.send(si).unwrap();
                    if si {
                        std::future::pending::<()>().await;
                    }
                    json(&serde_json::json!({"si": si}))
                }
                _ => json(&serde_json::json!({"si": true})),
            }
        }
    });
    let fin = empareja(&luis, &callado.donde).await;
    escrito.send(el_que_ensena(&luis, INTENTOS).await).unwrap();
    hasta(&luis, |p| *p == Paso::Confirma).await;
    luis.casa.confirmar_pareja();
    let plazo = Duration::from_secs(20);
    let cierre = tokio::time::timeout(plazo, llegan.recv()).await;
    assert_eq!(cierre.unwrap(), Some(true));
    luis.casa.dejar_pareja();
    assert_eq!(fin.await.unwrap(), Err(Fallo::Parado));
    let deshace = tokio::time::timeout(plazo, llegan.recv()).await;
    assert_eq!(deshace.unwrap(), Some(false), "que lo deshaga");
    assert!(!se_fia(&luis));
}

/// Con las versiones de antes no se empareja, y se dice en vez de esperar: llame quien llame.
#[tokio::test(flavor = "multi_thread")]
async fn con_uno_de_la_version_de_antes_no_se_empareja_y_se_dice() {
    let v = Victima::nueva();
    let mut viejo = Malo::contra(&v).await;
    let quien = Presentacion::mia("Mac viejo", &viejo.yo.huella(), 1);
    // Tal como lo dicen la primera y la segunda.
    for llama in [
        serde_json::json!({"paso": "llama", "compromiso": "00", "quien": quien}),
        serde_json::json!({"paso": "llama", "compromiso": "00", "quien": quien, "version": 2}),
    ] {
        assert_eq!(viejo.dice(&llama).await.0, StatusCode::UPGRADE_REQUIRED);
    }
    let foto = v.casa.mirar().borrow().clone();
    assert!(foto.pareja.is_none());
    assert_eq!(foto.anterior.expect("se cuenta").1, "Mac viejo");

    // Y al revés: sin su compromiso no entienden la pregunta, y por si alguna la entendiera.
    for dicho in [
        None,
        Some(serde_json::json!({"azar": "x"})),
        Some(serde_json::json!({"azar": "x", "version": 2})),
    ] {
        let viejo = Impostor::nuevo(move |_| {
            let dicho = dicho.clone();
            async move { dicho.map_or_else(|| estado(StatusCode::BAD_REQUEST), |d| json(&d)) }
        });
        let fin = empareja(&v, &viejo.donde).await.await.unwrap();
        assert!(
            matches!(&fin, Err(Fallo::Otro(m)) if m.contains("anterior")),
            "{fin:?}"
        );
        let huella = viejo.yo.huella();
        assert!(!v.casa.0.dentro().conocidos.contains_key(&huella));
    }
    // Con uno más nuevo, quien se queda atrás es este.
    let nuevo = Impostor::nuevo(|_| async { estado(StatusCode::UPGRADE_REQUIRED) });
    let fin = empareja(&v, &nuevo.donde).await.await.unwrap();
    assert!(matches!(&fin, Err(Fallo::Otro(m)) if m.contains("más nueva")));
}

#[tokio::test(flavor = "multi_thread")]
async fn si_quien_manda_se_va_no_queda_nada_a_medias() {
    let v = Victima::nueva();
    v.confiada();
    let mut malo = Malo::contra(&v).await;
    let (_, acuerdo) = malo.ofrece(&malo.oferta(&[("a", 1 << 20)])).await;
    let mut dice = format!(
        "POST {} HTTP/1.1\r\nHost: x\r\nContent-Length: 1048576\r\n\r\n",
        subida(&acuerdo.unwrap(), "0")
    )
    .into_bytes();
    dice.extend_from_slice(&[7; 5_000]);
    // Corta tres veces: a la tercera ya no se le espera.
    for _ in 0..3 {
        let tcp = tokio::net::TcpStream::connect((v.sitio.ip, v.sitio.puerto)).await;
        let conector = tls::para_llamar(&malo.yo, None).unwrap();
        let nombre = ServerName::try_from("localhost").unwrap();
        let mut tls = conector.connect(nombre, tcp.unwrap()).await.unwrap();
        tls.write_all(&dice).await.unwrap();
        tls.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        drop(tls);
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let marcha = || v.casa.mirar().borrow().traslados[0].clone();
    let hasta = std::time::Instant::now() + Duration::from_secs(5);
    while marcha().marcha == Marcha::EnMarcha && std::time::Instant::now() < hasta {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(marcha().marcha, Marcha::Fallo(Fallo::Cortado));
    assert_eq!(
        std::fs::read_dir(v.raiz.join("llegada")).unwrap().count(),
        0
    );
}

/// Pulsar dos veces seguidas el interruptor: lo último que se dijo es lo que vale.
#[tokio::test]
async fn si_se_apaga_mientras_se_encendia_no_queda_escuchando() {
    let v = Victima::nueva();
    v.casa.apagar();
    v.casa.encender();
    v.casa.apagar();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(v.casa.mirar().borrow().estado, Estado::Apagada);
    v.casa.encender();
    let mut foto = v.casa.mirar();
    let va = foto.wait_for(|f| matches!(f.estado, Estado::Encendida(_)));
    let va = tokio::time::timeout(Duration::from_secs(5), va).await;
    assert!(va.is_ok_and(|f| f.is_ok()));
}

/// Quien no cifra no demuestra quién es: uno solo puede decir que es sesenta y cuatro. Ni así se queda fuera quien de
/// verdad lo demuestra, ni uno de confianza aunque la lista se llene de otra manera.
#[test]
fn llenar_la_lista_de_aparatos_de_mentira_no_tapa_a_los_de_verdad() {
    let amigo = Identidad::nueva().unwrap().huella();
    let (casa, _llegan) = Vecindad::nueva(Opciones {
        identidad: Identidad::nueva().unwrap(),
        alias: "Víctima".to_owned(),
        llegada: Box::new(std::env::temp_dir),
        conocidos: vec![Conocido {
            huella: amigo.to_string(),
            nombre: "Portátil".to_owned(),
            clase: Clase::Ordenador,
            undaload: true,
            comprobado: true,
            donde: None,
            mio: false,
        }],
        guardar: Box::new(|_| {}),
        puerto: Some(0),
        suyo: None,
    });
    let sitio = || Sitio {
        red: Red::propia(),
        ip: std::net::Ipv4Addr::LOCALHOST,
        puerto: 1,
    };
    let huella = |i: usize| Huella::de_texto(&format!("uno {i}"));
    for i in 0..500 {
        casa.0
            .ver_sin_cifrar(&Presentacion::mia("Falso", &huella(i), 1));
    }
    let hay = || casa.mirar().borrow().aparatos.clone();
    assert!(hay().iter().filter(|a| !a.cifrado).count() <= 16);
    let llega = |quien: Huella| {
        let suya = Presentacion::mia("Uno", &quien, 1);
        casa.0.ver(quien, &suya, sitio());
        hay().iter().any(|a| a.huella == quien && a.presente)
    };
    assert!(llega(huella(1000)), "quien demuestra quién es cabe");
    for i in 0..500 {
        llega(huella(2000 + i));
    }
    assert!(!llega(huella(3000)), "la lista tiene un tope");
    assert!(llega(amigo), "el de confianza entra igual");
}

/// «https://bueno.example/[U+202E]elpmaxe.olam//:sptth» se leería como otra dirección.
#[tokio::test(flavor = "multi_thread")]
async fn un_mensaje_no_se_lee_del_reves() {
    let v = Victima::nueva();
    let mut malo = Malo::contra(&v).await;
    let texto = "Baja \u{202e}olam\u{2066} esto, שלום 👨‍👩‍👧";
    let mut oferta = malo.oferta(&[("nota.txt", texto.len() as u64)]);
    let ficha = oferta.files.get_mut("0").unwrap();
    ficha.file_type = "text/plain".to_owned();
    ficha.preview = Some(texto.to_owned());
    let (casa, mut foto) = (v.casa.clone(), v.casa.mirar());
    let lee = tokio::spawn(async move {
        loop {
            let piden = foto.borrow_and_update().peticiones.first().cloned();
            if let Some(p) = piden {
                casa.responder(p.id, Respuesta::No);
                return p.texto;
            }
            foto.changed().await.unwrap();
        }
    });
    let _ = malo.ofrece(&oferta).await;
    let dicho = lee.await.unwrap().expect("es un mensaje");
    assert_eq!(dicho, "Baja olam esto, שלום 👨‍👩‍👧");
}

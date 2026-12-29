//! Lo que intentaría otra web, otro aparato de la red o un móvil al que ya se ha quitado.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;

use super::*;
use crate::vecindad::Respuesta as Contesta;

struct DeMentira {
    vista: watch::Sender<Vista>,
    raiz: PathBuf,
    torrents: Arc<Mutex<HashMap<String, Value>>>,
    ocultos: Arc<Mutex<HashSet<String>>>,
    eliminados: Arc<Mutex<Vec<(String, bool)>>>,
}

impl Mando for DeMentira {
    fn vista(&self) -> watch::Receiver<Vista> {
        self.vista.subscribe()
    }

    fn pedir(&self, pide: Pide) -> Futuro<Result<Value, String>> {
        Box::pin(async move { Ok(json!({ "dicho": format!("{pide:?}") })) })
    }

    fn torrent(&self, datos: Vec<u8>) -> Futuro<Result<Value, String>> {
        Box::pin(async move { Ok(json!({ "dicho": datos.len() })) })
    }

    fn archivo(&self, id: i64) -> Futuro<Option<Servible>> {
        let nombre = match id {
            1 => "peli.mp4",
            2 => "malo.html",
            3 => "faro.epub",
            _ => return Box::pin(async { None }),
        };
        let ruta = self.raiz.join(nombre);
        Box::pin(async move {
            Some(Servible {
                ruta,
                nombre: nombre.to_owned(),
            })
        })
    }

    fn preparar(&self, _: i64, _: f64) -> Futuro<Result<Preparado, String>> {
        Box::pin(async { Err("no hay conversor".to_owned()) })
    }

    fn libros(&self, texto: String, desde: usize, cuantos: usize) -> Futuro<Libros> {
        let uno = |id, nombre: &str| Libro {
            id,
            titulo: format!("{nombre} <{texto}>"),
            nombre: nombre.to_owned(),
            ..Libro::default()
        };
        let libros: Vec<Libro> = [uno(3, "faro.epub"), uno(1, "peli.mp4")].into();
        let total = libros.len();
        let libros = libros.into_iter().skip(desde).take(cuantos).collect();
        Box::pin(async move { Libros { libros, total } })
    }

    fn libro(&self, id: i64) -> Futuro<Option<Servible>> {
        self.archivo(id)
    }

    fn caratula(&self, id: i64) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        let dicho = format!("carátula {id}").into_bytes();
        Box::pin(async move { Some((dicho, "image/jpeg")) })
    }

    fn miniatura(&self, de: Miniatura, oscuro: bool) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        let dicho = format!("{de:?} {oscuro}").into_bytes();
        Box::pin(async move { Some((dicho, "image/jpeg")) })
    }

    fn undine(&self, gesto: String) -> Futuro<Option<Vec<u8>>> {
        Box::pin(async move { (gesto == "quieta").then(|| vec![7; 9_000]) })
    }

    fn colores(&self) -> String {
        String::new()
    }

    fn qbittorrent(&self, pide: QbPide) -> Futuro<Result<Value, QbFallo>> {
        let mut torrents = self.torrents.lock().unwrap();
        let oculto = |hash: &String| self.ocultos.lock().unwrap().contains(hash);
        let respuesta = match pide {
            QbPide::Info { hashes } => {
                let ocultos = self.ocultos.lock().unwrap();
                Ok(Value::Array(
                    torrents
                        .values()
                        .filter(|f| {
                            !ocultos.contains(f["hash"].as_str().unwrap_or_default())
                                && (hashes.is_empty()
                                    || hashes
                                        .iter()
                                        .any(|h| f["hash"].as_str() == Some(h.as_str())))
                        })
                        .cloned()
                        .collect(),
                ))
            }
            QbPide::Properties { hash, .. } | QbPide::Files { hash } if oculto(&hash) => {
                Err(QbFallo::NoEncontrado)
            }
            QbPide::Properties { hash, save_path } => torrents
                .get(&hash)
                .map(|fila| {
                    json!({
                        "hash": hash,
                        "name": fila["name"],
                        "total_size": fila["total_size"],
                        "progress": fila["progress"],
                        "ratio": fila["ratio"],
                        "ratio_limit": fila["ratio_limit"],
                        "seeding_time": fila["seeding_time"],
                        "seeding_time_limit": fila["seeding_time_limit"],
                        "inactive_seeding_time_limit": fila["inactive_seeding_time_limit"],
                        "is_private": false,
                        "magnet_uri": format!("magnet:?xt=urn:btih:{hash}"),
                        "files": 1,
                        "save_path": save_path
                    })
                })
                .ok_or(QbFallo::NoEncontrado),
            QbPide::Files { hash } => torrents
                .contains_key(&hash)
                .then(|| json!([{"index": 0, "name": "prueba.mkv", "size": 1, "progress": 1.0, "priority": 1}]))
                .ok_or(QbFallo::NoEncontrado),
            QbPide::AddUrl { url, opciones, .. } => {
                let hash = undaload_engines::engine::magnet_infohash(&url)
                    .unwrap_or_else(|| "f".repeat(40));
                if torrents.contains_key(&hash) {
                    return Box::pin(async { Err(QbFallo::Conflicto) });
                }
                let mut fila = qb_fila(&hash, &url);
                fila["stopped"] = json!(opciones.pausada);
                fila["sequential"] = json!(opciones.secuencial);
                fila["ratio_limit"] = opciones.ratio.unwrap_or(-2.0).into();
                fila["seeding_time_limit"] = opciones
                    .compartir_minutos
                    .unwrap_or(-2)
                    .into();
                torrents.insert(hash.clone(), fila);
                Ok(json!({"hash": hash}))
            }
            QbPide::AddFile {
                bytes, opciones, ..
            } => {
                let Some(hash) = undaload_engines::engine::torrent_infohash(&bytes) else {
                    return Box::pin(async { Err(QbFallo::Invalido) });
                };
                let mut fila = qb_fila(&hash, "Prueba");
                fila["stopped"] = json!(opciones.pausada);
                fila["sequential"] = json!(opciones.secuencial);
                fila["ratio_limit"] = opciones.ratio.unwrap_or(-2.0).into();
                fila["seeding_time_limit"] = opciones
                    .compartir_minutos
                    .unwrap_or(-2)
                    .into();
                torrents.insert(hash.clone(), fila);
                Ok(json!({"hash": hash}))
            }
            QbPide::ShareLimits {
                hashes,
                ratio,
                seed_minutos,
                inactivo_minutos,
            } => {
                // Lo mismo que no admite la app.
                if inactivo_minutos.is_some_and(|m| m != -2) {
                    return Box::pin(async { Err(QbFallo::NoAdmitido) });
                }
                for hash in hashes {
                    if let Some(fila) = torrents.get_mut(&hash) {
                        if let Some(ratio) = ratio {
                            fila["ratio_limit"] = json!(ratio);
                        }
                        if let Some(minutos) = seed_minutos {
                            fila["seeding_time_limit"] = json!(minutos);
                        }
                    }
                }
                Ok(json!({}))
            }
            QbPide::Pause { .. }
            | QbPide::Resume { .. }
            | QbPide::SetCategory { .. }
            | QbPide::TopPrio { .. } => Ok(json!({})),
            QbPide::Delete { hashes, papelera } => {
                for hash in hashes.into_iter().filter(|h| !oculto(h)) {
                    self.eliminados
                        .lock()
                        .unwrap()
                        .push((hash.clone(), papelera));
                    torrents.remove(&hash);
                }
                Ok(json!({}))
            }
            QbPide::TransferInfo { .. } => Ok(json!({
                "dl_info_speed": 123,
                "dl_info_data": 456,
                "up_info_speed": 4,
                "up_info_data": 78,
                "dl_rate_limit": 0,
                "up_rate_limit": 0,
                "dht_nodes": 12,
                "connection_status": "connected"
            })),
            QbPide::Preferences => Ok(json!({
                "save_path": self.raiz.to_string_lossy(),
                "max_ratio_act": 0
            })),
            QbPide::CreateCategory { categoria } => {
                let ruta = self.raiz.join(categoria);
                std::fs::create_dir(&ruta)
                    .map(|()| json!({"savePath": ruta.to_string_lossy()}))
                    .map_err(|_| QbFallo::Conflicto)
            }
        };
        Box::pin(async move { respuesta })
    }
}

fn qb_fila(hash: &str, nombre: &str) -> Value {
    json!({
        "hash": hash,
        "name": nombre,
        "total_size": 1,
        "progress": 0.5,
        "state": "downloading",
        "dlspeed": 123,
        "upspeed": 4,
        "ratio": 0.25,
        "ratio_limit": -2,
        "seeding_time": 0,
        "seeding_time_limit": -2,
        "inactive_seeding_time_limit": -2
    })
}

struct Banco {
    pagina: Pagina,
    vecindad: Vecindad,
    raiz: PathBuf,
    aqui: String,
    vista: watch::Sender<Vista>,
    api: Arc<Mutex<HashMap<String, Value>>>,
    ocultos: Arc<Mutex<HashSet<String>>>,
    eliminados: Arc<Mutex<Vec<(String, bool)>>>,
}

/// El estado de lo que no ha contestado nada.
const CERRADA: u16 = 0;

struct Dicho {
    estado: u16,
    /// En minúsculas, para buscar en ellas.
    cabeceras: String,
    /// Como llegan: una llave en minúsculas ya no es la misma.
    tal_cual: String,
    cuerpo: Vec<u8>,
}

impl Dicho {
    fn texto(&self) -> String {
        String::from_utf8_lossy(&self.cuerpo).into_owned()
    }
}

impl Banco {
    fn nuevo() -> Self {
        Self::crear(false)
    }

    fn nuevo_api() -> Self {
        Self::crear(true)
    }

    fn crear(api: bool) -> Self {
        let raiz = std::env::temp_dir().join(format!("pagina-{}", crate::escucha::al_azar()));
        std::fs::create_dir_all(raiz.join("llegada")).unwrap();
        // Como la da la app: la temporal de macOS cuelga de un enlace.
        let raiz = std::fs::canonicalize(raiz).unwrap();
        std::fs::write(raiz.join("peli.mp4"), vec![7; 1000]).unwrap();
        std::fs::write(raiz.join("malo.html"), "<script>alert(1)</script>").unwrap();
        std::fs::write(raiz.join("faro.epub"), "el libro").unwrap();
        let llegada = raiz.join("llegada");
        let (vecindad, _) = Vecindad::nueva(crate::vecindad::Opciones {
            identidad: Identidad::nueva().unwrap(),
            alias: "Estudio".to_owned(),
            llegada: Box::new(move || llegada.clone()),
            conocidos: Vec::new(),
            guardar: Box::new(|_| {}),
            puerto: Some(0),
            suyo: None,
        });
        let vista = watch::Sender::new(Vista::default());
        let torrents = Arc::new(Mutex::new(HashMap::new()));
        let ocultos = Arc::new(Mutex::new(HashSet::new()));
        let eliminados = Arc::new(Mutex::new(Vec::new()));
        let pagina = Pagina::nueva(Opciones {
            mando: Arc::new(DeMentira {
                vista: vista.clone(),
                raiz: raiz.clone(),
                torrents: torrents.clone(),
                ocultos: ocultos.clone(),
                eliminados: eliminados.clone(),
            }),
            vecindad: vecindad.clone(),
            moviles: Vec::new(),
            guardar: Box::new(|_| {}),
            identidad: Identidad::de_la_pagina(&[Ipv4Addr::LOCALHOST]).unwrap(),
            puerto: Some(0),
            nombre: || Some(NOMBRE.to_owned()),
            qbittorrent: api.then(|| QbittorrentConfig {
                usuario: "prueba-sonarr-radarr".to_owned(),
                clave: "clave-de-prueba-larga".to_owned(),
                base: Store::en_memoria().unwrap(),
            }),
        });
        pagina.encender_en(vec![Red::propia()]);
        if api {
            pagina.api_qbittorrent(true, false);
        }
        let (ip, puerto) = pagina.mirar().borrow().direcciones[0];
        Self {
            pagina,
            vecindad,
            raiz,
            aqui: format!("{ip}:{puerto}"),
            vista,
            api: torrents,
            ocultos,
            eliminados,
        }
    }

    async fn abrir(&self) -> TlsStream<TcpStream> {
        let tcp = TcpStream::connect(&self.aqui).await.unwrap();
        let conector = tls::para_llamar(&Identidad::nueva().unwrap(), None).unwrap();
        let nombre = ServerName::try_from("localhost").unwrap();
        conector.connect(nombre, tcp).await.unwrap()
    }

    /// Una petición tal cual, con las cabeceras que se digan.
    async fn pide(&self, que: &str, cabeceras: &[(&str, &str)], cuerpo: &str) -> Dicho {
        self.pide_bytes(que, cabeceras, cuerpo.as_bytes()).await
    }

    async fn pide_bytes(&self, que: &str, cabeceras: &[(&str, &str)], cuerpo: &[u8]) -> Dicho {
        let mut dice = format!("{que} HTTP/1.1\r\nConnection: close\r\n");
        for (clave, valor) in cabeceras {
            dice.push_str(&format!("{clave}: {valor}\r\n"));
        }
        dice.push_str(&format!("Content-Length: {}\r\n\r\n", cuerpo.len()));
        let mut tls = self.abrir().await;
        tls.write_all(dice.as_bytes()).await.unwrap();
        tls.write_all(cuerpo).await.unwrap();
        tls.flush().await.unwrap();
        let mut todo = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), tls.read_to_end(&mut todo)).await;
        if todo.is_empty() {
            return Dicho {
                estado: CERRADA,
                cabeceras: String::new(),
                tal_cual: String::new(),
                cuerpo: todo,
            };
        }
        let fin = todo.windows(4).position(|v| v == b"\r\n\r\n").unwrap();
        let tal_cual = String::from_utf8_lossy(&todo[..fin]).into_owned();
        Dicho {
            estado: tal_cual[9..12].parse().unwrap(),
            cabeceras: tal_cual.to_lowercase(),
            tal_cual,
            cuerpo: todo[fin + 4..].to_vec(),
        }
    }

    async fn api_pide(
        &self,
        que: &str,
        galleta: Option<&str>,
        tipo: Option<&str>,
        agente: Option<&str>,
        cuerpo: &[u8],
    ) -> Dicho {
        let origen = format!("https://{}", self.aqui);
        let mut cabeceras = vec![
            ("Host", self.aqui.as_str()),
            ("Origin", origen.as_str()),
            ("Sec-Fetch-Site", "same-origin"),
        ];
        if let Some(galleta) = galleta {
            cabeceras.push(("Cookie", galleta));
        }
        if let Some(tipo) = tipo {
            cabeceras.push(("Content-Type", tipo));
        }
        if let Some(agente) = agente {
            cabeceras.push(("User-Agent", agente));
        }
        self.pide_bytes(que, &cabeceras, cuerpo).await
    }

    async fn api_entrar(&self, agente: &str) -> String {
        self.api_entrar_con(agente, "clave-de-prueba-larga").await
    }

    async fn api_entrar_con(&self, agente: &str, clave: &str) -> String {
        let r = self
            .api_pide(
                "POST /api/v2/auth/login",
                None,
                Some("application/x-www-form-urlencoded"),
                Some(agente),
                format!("username=prueba-sonarr-radarr&password={clave}").as_bytes(),
            )
            .await;
        assert_eq!(r.estado, 200, "{}", r.texto());
        assert_eq!(r.texto(), "Ok.");
        r.tal_cual
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("set-cookie: "))
            .expect("qB crea la sesión")
            .split_once(':')
            .expect("cabecera set-cookie")
            .1
            .trim()
            .split(';')
            .next()
            .expect("cookie SID")
            .to_owned()
    }

    fn ocultar_torrent(&self, hash: &str) {
        self.api.lock().unwrap().insert(
            hash.to_owned(),
            qb_fila(hash, "Título que no se debe enseñar"),
        );
        self.ocultos.lock().unwrap().insert(hash.to_owned());
    }

    /// Como lo haría su propia página.
    async fn suya(&self, que: &str, galleta: &str, cuerpo: &str) -> Dicho {
        let origen = format!("https://{}", self.aqui);
        let cabeceras = [
            ("Host", self.aqui.as_str()),
            ("Origin", &origen),
            ("Sec-Fetch-Site", "same-origin"),
            ("Cookie", galleta),
        ];
        let sin_origen = [cabeceras[0], cabeceras[2], cabeceras[3]];
        let lee = que.starts_with("GET");
        self.pide(que, if lee { &sin_origen } else { &cabeceras }, cuerpo)
            .await
    }

    async fn entrar(&self, url: &str) -> String {
        let codigo = url.split_once('=').unwrap().1;
        let r = self
            .suya(
                "POST /api/entrar",
                "",
                &json!({"codigo": codigo}).to_string(),
            )
            .await;
        assert_eq!(r.estado, 200, "{}", r.texto());
        let suya = r.cabeceras.lines().find(|l| l.starts_with("set-cookie: "));
        // En minúsculas no vale: se vuelve a leer de la respuesta tal cual.
        assert!(suya.unwrap().contains("samesite=strict"));
        r.texto()
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        self.pagina.apagar();
        self.vecindad.apagar();
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

/// La galleta que daría el navegador, sin pasar por la red.
fn galleta(b: &Banco, url: &str) -> String {
    let codigo = url.split_once('=').unwrap().1;
    let ip = IpAddr::from([127, 0, 0, 1]);
    let entra = cogido(&b.pagina.0.llaves).entrar(codigo, "iPhone", ip, Instant::now());
    b.pagina.0.publicar();
    let espera = b.pagina.mirar().borrow().esperando.clone();
    if let Some(e) = espera {
        b.pagina.contestar(&e.id, true);
    }
    let (galleta, _) = entra.unwrap();
    galleta.split(';').next().unwrap().to_owned()
}

/// Cómo se llama en la red el Mac de las pruebas.
const NOMBRE: &str = "mac-de-ana.local";

impl Banco {
    /// La página, por el nombre del Mac.
    fn por_nombre(&self) -> String {
        let (_, puerto) = self.aqui.split_once(':').unwrap();
        format!("{NOMBRE}:{puerto}")
    }

    async fn llamando_a(&self, host: &str, origen: &str, que: &str, galleta: &str) -> Dicho {
        let origen = format!("https://{origen}");
        let mut cabeceras = vec![("Host", host), ("Cookie", galleta)];
        if que.starts_with("POST") {
            cabeceras.push(("Origin", &origen));
        }
        self.pide(que, &cabeceras, "{}").await
    }
}

/// Al cambiar de dirección, un móvil que entra por el nombre sigue emparejado. Por otro nombre no se entra, ni mezclando
/// el sitio desde el que se pide con otro.
#[tokio::test(flavor = "multi_thread")]
async fn por_el_nombre_del_mac_se_entra_y_por_otro_no() {
    let b = Banco::nuevo();
    let (suya, suyo) = (movil(&b), b.por_nombre());
    let foto = b.pagina.mirar().borrow().clone();
    assert_eq!(foto.por_nombre, Some(format!("https://{suyo}")));
    let r = b.llamando_a(&suyo, "", "GET /api/yo", &suya).await;
    assert_eq!(r.estado, 200, "{}", r.texto());
    let muda = "POST /api/mudanza";
    assert_eq!(b.llamando_a(&suyo, &suyo, muda, &suya).await.estado, 200);
    // La web de uno no puede pedir nada en la del otro.
    assert_eq!(b.llamando_a(&suyo, &b.aqui, muda, &suya).await.estado, 403);
    assert_eq!(b.llamando_a(&b.aqui, &suyo, muda, &suya).await.estado, 403);
    let (_, puerto) = b.aqui.split_once(':').unwrap();
    for otro in [
        NOMBRE.to_owned(),
        format!("{NOMBRE}:1"),
        format!("mac-de-ana.local.malo.example:{puerto}"),
        format!("otro.local:{puerto}"),
        format!("malo.example:{puerto}"),
    ] {
        let r = b.llamando_a(&otro, "", "GET /api/yo", &suya).await;
        assert_eq!(r.estado, 421, "{otro}");
    }
}

/// Otro aparato de la red dice llamarse como el Mac. No tiene su certificado, y quien ya lo aceptó una vez no le llega a
/// decir ni su llave.
#[tokio::test(flavor = "multi_thread")]
async fn quien_se_hace_pasar_por_el_mac_con_su_nombre_no_recibe_nada() {
    use tokio_rustls::TlsAcceptor;
    let b = Banco::nuevo();
    let suya = movil(&b);
    let (malo, otra) = (
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
        Identidad::de_la_pagina(&[]).unwrap(),
    );
    assert_ne!(otra.huella(), b.pagina.huella());
    let donde = malo.local_addr().unwrap();
    let recibe: TlsAcceptor = tls::para_navegadores(&otra).unwrap();
    let oye = tokio::spawn(async move {
        let (tcp, _) = malo.accept().await.unwrap();
        let mut dicho = Vec::new();
        if let Ok(mut tls) = recibe.accept(tcp).await {
            let _ = tls.read_to_end(&mut dicho).await;
        }
        dicho
    });
    // Lo que hace el navegador con un certificado que ya se aceptó: seguir solo con ese.
    let como_el_movil = |huella| tls::para_llamar(&Identidad::nueva().unwrap(), Some(huella));
    let nombre = || ServerName::try_from(NOMBRE).unwrap();
    let conector = como_el_movil(b.pagina.huella()).unwrap();
    let tcp = TcpStream::connect(donde).await.unwrap();
    let mut llega = false;
    if let Ok(mut tls) = conector.connect(nombre(), tcp).await {
        llega = tls.write_all(suya.as_bytes()).await.is_ok();
    }
    assert!(!llega, "ha seguido con otro certificado");
    let oido = tokio::time::timeout(Duration::from_secs(10), oye).await;
    assert!(oido.unwrap().unwrap().is_empty());
    // Con el de verdad, por ese mismo nombre, sí.
    let tcp = TcpStream::connect(&b.aqui).await.unwrap();
    assert!(conector.connect(nombre(), tcp).await.is_ok());
}

/// El paso de la dirección al nombre vale una vez, un rato y desde el móvil que lo pidió. Quien se lo quite no entra, y
/// tampoco deja entrar después con él.
#[test]
fn el_paso_al_nombre_solo_le_vale_a_quien_lo_pidio() {
    let (suyo, otro) = (
        IpAddr::from([192, 168, 1, 7]),
        IpAddr::from([192, 168, 1, 66]),
    );
    let ya = Instant::now();
    let nuevas = || {
        let mut ll = Llaves::default();
        let codigo = ll.nuevo_codigo("https://192.168.1.2:1").url;
        let codigo = codigo.split_once('=').unwrap().1;
        let (galleta, _) = ll.entrar(codigo, "iPhone", suyo, ya).unwrap();
        let espera = ll.esperando().unwrap();
        ll.contestar(&espera.id, true);
        let llave = galleta.split(['=', ';']).nth(1).unwrap().to_owned();
        assert!(ll.abre(&llave).is_some());
        (ll, llave)
    };
    let (mut ll, llave) = nuevas();
    let paso = ll.nueva_mudanza(&llave, suyo);
    let (galleta, _) = ll.entrar(&paso, "iPhone", suyo, ya).expect("es él");
    assert!(galleta.contains(&llave), "sigue siendo el mismo móvil");
    assert_eq!(ll.moviles().len(), 1);
    assert!(ll.entrar(&paso, "iPhone", suyo, ya).is_err(), "una vez");

    let (mut ll, llave) = nuevas();
    let paso = ll.nueva_mudanza(&llave, suyo);
    assert!(ll.entrar(&paso, "iPhone", otro, ya).is_err());
    assert!(ll.entrar(&paso, "iPhone", suyo, ya).is_err(), "se quemó");
    assert!(ll.abre(&llave).is_some(), "donde estaba, sigue");

    let (mut ll, llave) = nuevas();
    let paso = ll.nueva_mudanza(&llave, suyo);
    let tarde = ya + Duration::from_secs(6 * 60);
    assert!(ll.entrar(&paso, "iPhone", suyo, tarde).is_err());

    let (mut ll, llave) = nuevas();
    let paso = ll.nueva_mudanza(&llave, suyo);
    let id = ll.moviles()[0].id.clone();
    ll.quitar(&id);
    assert!(ll.entrar(&paso, "iPhone", suyo, ya).is_err(), "ya no está");
}

fn movil(b: &Banco) -> String {
    galleta(b, &b.pagina.emparejar().unwrap().url)
}

#[test]
fn se_ensena_la_red_en_la_que_estan_los_demas_y_se_puede_elegir_otra() {
    let red =
        |interfaz: &str, ip: [u8; 4], bits| (Red::de_muestra(interfaz, ip.into(), bits), 53_380);
    let (wifi, cable) = (
        red("en0", [192, 168, 1, 23], 24),
        red("en2", [10, 9, 0, 2], 30),
    );
    let ips = |hay: &[(Red, u16)]| ofrecer(hay).iter().map(|d| d.ip).collect::<Vec<_>>();
    assert_eq!(ips(&[cable.clone(), wifi.clone()]), [wifi.0.ip()]);
    assert_eq!(
        ips(std::slice::from_ref(&cable)),
        [cable.0.ip()],
        "si no hay más"
    );
    let otra = red("en7", [10, 0, 0, 5], 24);
    let dos = ofrecer(&[wifi, cable, otra]);
    assert_eq!(dos.len(), 2);
    // El secreto es el mismo por las dos.
    let mut ll = Llaves::default();
    let e = ll.nuevo_codigo(&dos[0].a_mano());
    let por_la_otra = e.en(&dos[1]);
    let secreto = |e: &Enlace| e.url.split_once('#').unwrap().1.to_owned();
    assert_eq!(secreto(&e), secreto(&por_la_otra));
    assert!(por_la_otra.url.starts_with("https://10.0.0.5:53380/#c="));
    assert_eq!(e.en(&dos[0]), e);
}

#[tokio::test(flavor = "multi_thread")]
async fn con_el_codigo_no_basta_hace_falta_un_si_en_el_mac() {
    let b = Banco::nuevo();
    let url = b.pagina.emparejar().unwrap().url;
    let codigo = url.split_once('=').unwrap().1;
    let ip = IpAddr::from([127, 0, 0, 1]);
    let entra = cogido(&b.pagina.0.llaves).entrar(codigo, "iPhone", ip, Instant::now());
    b.pagina.0.publicar();
    let suya = entra.unwrap().0.split(';').next().unwrap().to_owned();
    let e = b.pagina.mirar().borrow().esperando.clone().unwrap();
    // Solo se le dice que espere, y con qué cifras.
    let r = b.suya("GET /api/yo", &suya, "").await;
    assert_eq!(r.texto(), json!({"espera": e.cifras}).to_string());
    for que in [
        "GET /api/cambios",
        "GET /ver/1",
        "GET /caratula/1",
        "GET /puntos/ficha/claro?id=1",
    ] {
        assert_eq!(b.suya(que, &suya, "").await.estado, 401, "{que}");
    }
    let baja = json!({"que": "todas", "pausar": true}).to_string();
    assert_eq!(b.suya("POST /api/pedir", &suya, &baja).await.estado, 401);
    b.pagina.contestar(&e.id, false);
    assert_eq!(b.suya("GET /api/yo", &suya, "").await.estado, 401);
    assert!(b.pagina.mirar().borrow().moviles.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn con_un_nombre_que_apunta_aqui_no_se_entra() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let puerto = b.aqui.split_once(':').unwrap().1;
    // DNS rebinding: el navegador cree que habla con otra web.
    for host in [
        format!("malo.example:{puerto}"),
        format!("localhost:{puerto}"),
        "127.0.0.1".to_owned(),
        format!("127.0.0.1:{puerto}.malo.example"),
        String::new(),
    ] {
        for que in ["GET /", "GET /api/yo", "POST /api/pedir"] {
            let r = b
                .pide(que, &[("Host", &host), ("Cookie", &suya)], "{}")
                .await;
            assert_eq!(r.estado, 421, "{que} con {host:?}");
        }
    }
    let dos = [("Host", b.aqui.as_str()), ("Host", "malo.example")];
    assert!(b.pide("GET /", &dos, "").await.estado >= 400);
    let entera = format!("GET https://{}/", b.aqui);
    let r = b.pide(&entera, &[("Host", &b.aqui)], "").await;
    assert_eq!(r.estado, 421);
}

#[tokio::test(flavor = "multi_thread")]
async fn otra_web_no_puede_pedir_nada_aunque_lleve_la_galleta() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let pausa = r#"{"que":"todas","pausar":true}"#;
    let aqui = b.aqui.as_str();
    let malos: [&[(&str, &str)]; 5] = [
        &[],
        &[("Origin", "https://malo.example")],
        &[("Origin", "null")],
        &[("Origin", "http://127.0.0.1")],
        &[
            ("Origin", "https://malo.example"),
            ("Sec-Fetch-Site", "same-origin"),
        ],
    ];
    for malo in malos {
        let mut cabeceras = vec![("Host", aqui), ("Cookie", suya.as_str())];
        cabeceras.extend_from_slice(malo);
        let r = b.pide("POST /api/pedir", &cabeceras, pausa).await;
        assert_eq!(r.estado, 403, "{malo:?}");
    }
    let bien = b.suya("POST /api/pedir", &suya, pausa).await;
    assert_eq!(bien.estado, 200, "{}", bien.texto());
    // Leer desde otra web, como imagen o como vídeo, tampoco.
    for camino in ["/api/yo", "/ver/1", "/bajar/1", "/pagina.js"] {
        let de_fuera = [
            ("Host", aqui),
            ("Cookie", &suya),
            ("Sec-Fetch-Site", "cross-site"),
        ];
        let r = b.pide(&format!("GET {camino}"), &de_fuera, "").await;
        assert_eq!(r.estado, 403, "{camino}");
    }
    // Abrir la portada desde la cámara o un mensaje es lo normal.
    let desde_fuera = [("Host", aqui), ("Sec-Fetch-Site", "cross-site")];
    assert_eq!(b.pide("GET /", &desde_fuera, "").await.estado, 200);
    // Y nadie de fuera obtiene permiso para leer.
    let origen = format!("https://{aqui}");
    let antes = [("Host", aqui), ("Origin", &origen)];
    let r = b.pide("OPTIONS /api/pedir", &antes, "").await;
    assert_eq!(r.estado, 405);
    assert!(!r.cabeceras.contains("access-control-allow"));
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_emparejar_solo_se_ve_la_puerta() {
    let b = Banco::nuevo();
    for camino in [
        "/api/yo",
        "/api/cambios",
        "/api/cambios?tengo=&viendo=&charla=",
        "/undine/quieta",
        "/ver/1",
        "/bajar/1",
        "/caratula/1",
        "/puntos/ficha/claro?id=1",
        "/puntos/descarga/oscuro?id=a",
        "/llevar/0",
        "/llevar/todo.zip",
        "/api/llevar",
    ] {
        for galleta in ["", "__Host-undaload=", "__Host-undaload=x", "undaload=x"] {
            let r = b.suya(&format!("GET {camino}"), galleta, "").await;
            assert_eq!(r.estado, 401, "{camino} con {galleta:?}");
        }
    }
    for camino in ["/api/pedir", "/api/subir", "/subir"] {
        let r = b.suya(&format!("POST {camino}"), "", "{}").await;
        assert_eq!(r.estado, 401, "{camino}");
    }
    let portada = b.suya("GET /", "", "").await;
    assert_eq!(portada.estado, 200);
    // Ni siquiera el nombre del Mac.
    assert!(!portada.texto().contains("Estudio"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_miniatura_se_pide_por_lo_suyo() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let pide = |camino: &'static str| b.suya(camino, &suya, "");
    let r = pide("GET /puntos/descarga/oscuro?id=alta%3Aun%20%2F%20nombre").await;
    assert_eq!(r.texto(), r#"Descarga("alta:un / nombre") true"#);
    assert!(
        r.cabeceras
            .to_lowercase()
            .contains("content-type: image/jpeg")
    );
    let r = pide("GET /puntos/grupo/claro?id=7").await;
    assert_eq!(r.texto(), "Grupo(7) false");
    for malo in [
        "GET /puntos/ficha/claro",
        "GET /puntos/ficha/claro?id=x",
        "GET /puntos/otra/claro?id=1",
        "GET /puntos/ficha/verde?id=1",
    ] {
        assert_eq!(pide(malo).await.estado, 404, "{malo}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_se_llega_a_ningun_archivo_que_no_sea_de_la_biblioteca() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    for camino in [
        "/ver/../../../../etc/passwd",
        "/ver/%2e%2e%2f%2e%2e%2fetc%2fpasswd",
        "/ver//etc/passwd",
        "/ver/99",
        "/ver/-1",
        "/ver/1/../2",
        "/bajar/99999999999999999999",
        "/llevar/0",
        "/../Cargo.toml",
        "/.env",
    ] {
        let r = b.suya(&format!("GET {camino}"), &suya, "").await;
        assert_eq!(r.estado, 404, "{camino}: {}", r.texto());
    }
    let r = b.suya("GET /ver/1", &suya, "").await;
    assert_eq!((r.estado, r.cuerpo.len()), (200, 1000));
    // Si lo cambian por un enlace, no se sigue.
    std::fs::remove_file(b.raiz.join("peli.mp4")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", b.raiz.join("peli.mp4")).unwrap();
    assert_eq!(b.suya("GET /ver/1", &suya, "").await.estado, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_podria_ejecutarse_solo_se_descarga() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let r = b.suya("GET /ver/2", &suya, "").await;
    assert!(
        r.cabeceras
            .contains("content-type: application/octet-stream")
    );
    assert!(r.cabeceras.contains("content-disposition: attachment"));
    for camino in ["/", "/pagina.js", "/ver/2", "/ver/77", "/nada"] {
        let r = b.suya(&format!("GET {camino}"), &suya, "").await;
        for lleva in [
            "content-security-policy: default-src 'none'",
            "frame-ancestors 'none'",
            "x-content-type-options: nosniff",
            "referrer-policy: no-referrer",
            "cross-origin-resource-policy: same-origin",
            "cache-control: no-store",
        ] {
            assert!(r.cabeceras.contains(lleva), "{camino}: {lleva}");
        }
        assert!(!r.cabeceras.contains("access-control"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn un_trozo_se_da_justo_y_uno_imposible_no() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    for (rango, estado, mide) in [
        ("bytes=0-1", 206, 2),
        ("bytes=990-", 206, 10),
        ("bytes=-5", 206, 5),
        ("bytes=5-99999999", 206, 995),
        ("bytes=1000-", 416, 0),
        ("bytes=9-2", 416, 0),
        // Varios a la vez, o en otra unidad: se da entero, que es lo que manda HTTP con lo que no se atiende.
        ("bytes=0-1,5-6", 200, 1000),
        ("lineas=1-2", 200, 1000),
    ] {
        let cabeceras = [
            ("Host", b.aqui.as_str()),
            ("Cookie", &suya),
            ("Range", rango),
        ];
        let r = b.pide("GET /ver/1", &cabeceras, "").await;
        assert_eq!((r.estado, r.cuerpo.len()), (estado, mide), "{rango}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_un_movil_quitado_se_le_corta_en_mitad_de_lo_que_ve() {
    let b = Banco::nuevo();
    let grande = std::fs::File::create(b.raiz.join("peli.mp4")).unwrap();
    grande.set_len(4 << 30).unwrap();
    let suya = movil(&b);
    let mut tls = b.abrir().await;
    let dice = format!(
        "GET /ver/1 HTTP/1.1\r\nHost: {}\r\nCookie: {suya}\r\n\r\n",
        b.aqui
    );
    tls.write_all(dice.as_bytes()).await.unwrap();
    let mut hueco = vec![0; 1 << 16];
    assert!(tls.read(&mut hueco).await.unwrap() > 0);
    // Y otro que esperaba cambios.
    let espera = b.suya("GET /api/cambios?tengo=x", &suya, "").await;
    let sello: Value = serde_json::from_slice(&espera.cuerpo).unwrap();
    let camino = format!(
        "GET /api/cambios?tengo={}",
        sello["sello"].as_str().unwrap()
    );
    let quitar = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let id = b.pagina.mirar().borrow().moviles[0].id.clone();
        b.pagina.quitar(&id);
    };
    let (cortado, ()) = tokio::join!(b.suya(&camino, &suya, ""), quitar);
    assert_eq!(cortado.estado, 401);
    let mut van = 0_u64;
    let acaba = async {
        while let Ok(n @ 1..) = tls.read(&mut hueco).await {
            van += n as u64;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), acaba)
        .await
        .unwrap();
    assert!(van < 1 << 30, "se cortó tras {van} bytes");
    assert_eq!(b.suya("GET /api/yo", &suya, "").await.estado, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_invitado_solo_hace_aquello_a_lo_que_se_le_invita() {
    let b = Banco::nuevo();
    std::fs::write(b.raiz.join("regalo.txt"), "para ti").unwrap();
    let enlace = b.pagina.invitar(vec![b.raiz.join("regalo.txt")]).unwrap();
    let suya = galleta(&b, &enlace.url);
    let yo = b.suya("GET /api/yo", &suya, "").await.texto();
    assert!(
        yo.contains("regalo.txt") && !yo.contains(b.raiz.to_str().unwrap()),
        "{yo}"
    );
    assert_eq!(b.suya("GET /llevar/0", &suya, "").await.texto(), "para ti");
    for camino in [
        "/ver/1",
        "/bajar/1",
        "/api/cambios",
        "/api/cambios?tengo=&viendo=&charla=",
        "/undine/quieta",
        "/caratula/1",
        "/puntos/ficha/claro?id=1",
        "/llevar/1",
    ] {
        let r = b.suya(&format!("GET {camino}"), &suya, "").await;
        assert_eq!(r.estado, 404, "{camino}");
    }
    for (camino, cuerpo) in [
        ("/api/pedir", r#"{"que":"todas","pausar":true}"#),
        ("/api/pedir", r#"{"que":"decir","texto":"hola"}"#),
        ("/api/torrent", "d4:infoe"),
        ("/api/mudanza", "{}"),
        ("/api/pedir", r#"{"que":"pulsar","clave":"1"}"#),
        (
            "/api/pedir",
            r#"{"que":"viendo","n":"1","orden":{"hace":"pausar"}}"#,
        ),
        ("/api/subir", r#"[{"nombre":"x","mide":1}]"#),
    ] {
        let r = b.suya(&format!("POST {camino}"), &suya, cuerpo).await;
        assert_eq!(r.estado, 404, "{camino}");
    }
    // El que viene a dejar algo no ve nada, y al retirar el enlace se queda fuera.
    let suya = galleta(&b, &b.pagina.invitar(Vec::new()).unwrap().url);
    assert_eq!(b.suya("GET /llevar/0", &suya, "").await.estado, 404);
    let lista = json!([{"nombre": "../../fuera.txt", "mide": 4}]).to_string();
    // Nada entra sin un sí en el Mac, y decir «siempre» no se queda para otra vez: el enlace caduca.
    let contesta = |que: Contesta| {
        let casa = b.vecindad.clone();
        async move {
            let mut foto = casa.mirar();
            let foto = foto.wait_for(|f| !f.peticiones.is_empty()).await;
            let p = foto.unwrap().peticiones[0].clone();
            assert!(p.de_paso && p.archivos == 1 && p.bytes == 4, "{p:?}");
            casa.responder(p.id, que);
        }
    };
    let pide = || b.suya("POST /api/subir", &suya, &lista);
    let (r, ()) = tokio::join!(pide(), contesta(Contesta::No));
    assert_eq!(r.estado, 403, "{}", r.texto());
    assert!(
        std::fs::read_dir(b.raiz.join("llegada"))
            .unwrap()
            .next()
            .is_none()
    );
    let (r, ()) = tokio::join!(pide(), contesta(Contesta::Siempre));
    assert_eq!(r.estado, 200, "{}", r.texto());
    assert!(b.vecindad.0.dentro().conocidos.is_empty());
    let acuerdo: Value = serde_json::from_slice(&r.cuerpo).unwrap();
    let files: HashMap<String, String> = serde_json::from_value(acuerdo["files"].clone()).unwrap();
    let sube = format!(
        "POST /subir?sessionId={}&fileId=0&token={}",
        acuerdo["sessionId"].as_str().unwrap(),
        files["0"]
    );
    // Otro navegador no puede usar su permiso.
    let otro = movil(&b);
    assert_eq!(b.suya(&sube, &otro, "hola").await.estado, 403);
    assert_eq!(b.suya(&sube, &suya, "hola").await.estado, 200);
    let llega = b.raiz.join("llegada/fuera.txt");
    for _ in 0..100 {
        if llega.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(std::fs::read_to_string(llega).unwrap(), "hola");
    assert!(!b.raiz.join("fuera.txt").exists());
    b.pagina.dejar_de_ensenar();
    assert_eq!(b.suya("GET /api/yo", &suya, "").await.estado, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn se_entra_con_el_codigo_y_al_apagar_no_queda_nada_abierto() {
    let b = Banco::nuevo();
    let dicho = b.entrar(&b.pagina.emparejar().unwrap().url).await;
    let foto = b.pagina.mirar().borrow().clone();
    let e = foto.esperando.expect("espera un sí");
    assert!(foto.moviles.is_empty() && dicho.contains(&e.cifras));
    b.pagina.contestar(&e.id, true);
    assert_eq!(b.pagina.mirar().borrow().moviles.len(), 1);
    assert!(b.pagina.mirar().borrow().codigo.is_none(), "vale una vez");
    let mut abierta = b.abrir().await;
    b.pagina.apagar();
    let mut hueco = [0; 1];
    let lee = tokio::time::timeout(Duration::from_secs(5), abierta.read(&mut hueco)).await;
    assert!(!matches!(lee.unwrap(), Ok(1..)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(TcpStream::connect(&b.aqui).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn una_carpeta_se_lleva_en_un_zip_que_se_abre() {
    let b = Banco::nuevo();
    let viaje = b.raiz.join("Viaje");
    std::fs::create_dir_all(viaje.join("día 1")).unwrap();
    std::fs::write(viaje.join("día 1/ñ.txt"), "uno").unwrap();
    std::fs::write(viaje.join("b.bin"), vec![5; 700_000]).unwrap();
    let suya = galleta(&b, &b.pagina.invitar(vec![viaje]).unwrap().url);
    let r = b.suya("GET /llevar/todo.zip", &suya, "").await;
    assert!(r.cabeceras.contains("viaje.zip"));
    let dice = format!("content-length: {}\r\n", r.cuerpo.len());
    assert!(r.cabeceras.contains(&dice), "{}", r.cabeceras);
    let suyo = b.raiz.join("t.zip");
    std::fs::write(&suyo, &r.cuerpo).unwrap();
    let mira = std::process::Command::new("/usr/bin/unzip")
        .arg("-tq")
        .arg(&suyo)
        .output();
    let mira = mira.unwrap();
    assert!(
        mira.status.success(),
        "{}",
        String::from_utf8_lossy(&mira.stdout)
    );
    let mut zip = zip::ZipArchive::new(std::fs::File::open(suyo).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    let mut dentro = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("Viaje/día 1/ñ.txt").unwrap(), &mut dentro)
        .unwrap();
    assert_eq!(dentro, "uno");
}

impl Dicho {
    fn sello(&self) -> String {
        let suyo = self
            .cabeceras
            .lines()
            .find_map(|l| l.strip_prefix("etag: "));
        suyo.expect("lleva sello").to_owned()
    }
}

impl Banco {
    /// Pide `camino` con esa galleta y, además, esas cabeceras.
    async fn con(&self, que: &str, galleta: &str, mas: &[(&str, &str)]) -> Dicho {
        let mut cabeceras = vec![("Host", self.aqui.as_str()), ("Cookie", galleta)];
        cabeceras.extend_from_slice(mas);
        self.pide(que, &cabeceras, "").await
    }
}

/// Lo escribe otra vez con lo mismo de largo, y con otra fecha aunque el disco vaya muy deprisa.
fn cambiar(ruta: &std::path::Path, datos: &[u8]) {
    let antes = ruta.metadata().unwrap().modified().unwrap();
    std::fs::write(ruta, datos).unwrap();
    let suyo = std::fs::File::options().write(true).open(ruta).unwrap();
    suyo.set_modified(antes + Duration::from_secs(1)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn una_bajada_cortada_sigue_por_donde_iba_solo_si_el_archivo_es_el_mismo() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    for camino in ["/bajar/1", "/ver/1"] {
        std::fs::write(b.raiz.join("peli.mp4"), [7; 1000]).unwrap();
        let que = format!("GET {camino}");
        let r = b.con(&que, &suya, &[]).await;
        let sello = r.sello();
        assert!(sello.len() == 34 && sello.starts_with('"'), "{sello}");
        assert_eq!(b.con(&que, &suya, &[]).await.sello(), sello);

        let sigue = [("Range", "bytes=400-"), ("If-Range", sello.as_str())];
        let r = b.con(&que, &suya, &sigue).await;
        assert_eq!((r.estado, r.cuerpo.len()), (206, 600), "{camino}");
        assert!(r.cabeceras.contains("content-range: bytes 400-999/1000"));
        assert_eq!(r.sello(), sello);

        // Sin traerlo si ya se tiene, y nada si se pide justo el que ya no está.
        let r = b.con(&que, &suya, &[("If-None-Match", &sello)]).await;
        assert_eq!((r.estado, r.cuerpo.len()), (304, 0));
        let r = b.con(&que, &suya, &[("If-Match", "\"otro\"")]).await;
        assert_eq!((r.estado, r.cuerpo.len()), (412, 0));
        // Preguntar cuánto ocupa no es pedir un trozo.
        let r = b.con(&que.replace("GET", "HEAD"), &suya, &sigue).await;
        assert_eq!((r.estado, r.cuerpo.len()), (200, 0));
        assert!(r.cabeceras.contains("content-length: 1000"));

        cambiar(&b.raiz.join("peli.mp4"), &[8; 1000]);
        let r = b.con(&que, &suya, &sigue).await;
        assert_eq!((r.estado, r.cuerpo), (200, vec![8; 1000]), "{camino}");
        assert_ne!(b.con(&que, &suya, &[]).await.sello(), sello);
    }
    // Una fecha no vale como sello: no se ha dado ninguna.
    let fecha = "Sat, 26 Dec 2026 06:00:00 GMT";
    let con_fecha = [("Range", "bytes=400-"), ("If-Range", fecha)];
    let r = b.con("GET /bajar/1", &suya, &con_fecha).await;
    assert_eq!(r.estado, 200);
}

/// Dos carpetas con lo mismo dentro, y algo vacío.
fn viajes(b: &Banco) -> Vec<PathBuf> {
    let datos = |semilla: usize, n: usize| -> Vec<u8> {
        (0..n).map(|i| (i * semilla % 251) as u8).collect()
    };
    for (carpeta, semilla) in [("a/Viaje", 7), ("b/Viaje", 13)] {
        let suya = b.raiz.join(carpeta);
        std::fs::create_dir_all(&suya).unwrap();
        std::fs::write(suya.join("día.bin"), datos(semilla, 600_000)).unwrap();
    }
    std::fs::write(b.raiz.join("a/Viaje/vacío.txt"), "").unwrap();
    vec![b.raiz.join("a/Viaje"), b.raiz.join("b/Viaje")]
}

#[tokio::test(flavor = "multi_thread")]
async fn el_zip_se_da_por_tramos_y_juntos_son_el_mismo() {
    let b = Banco::nuevo();
    let rutas = viajes(&b);
    // Con otra invitación, sin nada sumado de antes: el final se pide lo primero.
    let suya = galleta(&b, &b.pagina.invitar(rutas.clone()).unwrap().url);
    let zip = "GET /llevar/todo.zip";
    let final_ = b.con(zip, &suya, &[("Range", "bytes=-300")]).await;
    assert_eq!((final_.estado, final_.cuerpo.len()), (206, 300));

    let suya = galleta(&b, &b.pagina.invitar(rutas).unwrap().url);
    let entero = b.con(zip, &suya, &[]).await;
    let (sello, mide) = (entero.sello(), entero.cuerpo.len());
    assert_eq!(sello, final_.sello());
    assert!(entero.cuerpo.ends_with(&final_.cuerpo));
    for desde in [0, 1, 29, 45, 70_000, 600_050, 600_070, 1_200_100, mide - 1] {
        let rango = format!("bytes={desde}-");
        let sigue = [("Range", rango.as_str()), ("If-Range", &sello)];
        let r = b.con(zip, &suya, &sigue).await;
        assert_eq!(r.estado, 206, "{desde}");
        assert!(r.cuerpo == entero.cuerpo[desde..], "{desde}");
    }
    let r = b.con(zip, &suya, &[("Range", "bytes=50-599999")]).await;
    assert!(r.cuerpo == entero.cuerpo[50..600_000]);
    let pasado = format!("bytes={mide}-");
    let r = b.con(zip, &suya, &[("Range", &pasado)]).await;
    assert_eq!(r.estado, CERRADA);
    let r = b.con("HEAD /llevar/todo.zip", &suya, &[]).await;
    assert!(r.cabeceras.contains(&format!("content-length: {mide}")));

    // Lo abren el de siempre y el de macOS, y de los que se llaman igual no falta ninguno.
    let suyo = b.raiz.join("t.zip");
    std::fs::write(&suyo, &entero.cuerpo).unwrap();
    for (con, como) in [
        ("/usr/bin/unzip", vec!["-tq"]),
        ("/usr/bin/ditto", vec!["-xk"]),
    ] {
        let mut orden = std::process::Command::new(con);
        orden.args(como).arg(&suyo);
        if con.ends_with("ditto") {
            orden.arg(b.raiz.join("fuera"));
        }
        let dicho = orden.output().unwrap();
        assert!(dicho.status.success(), "{con}: {dicho:?}");
    }
    for (dentro, original) in [
        ("día.bin", "a/Viaje/día.bin"),
        ("día-2.bin", "b/Viaje/día.bin"),
    ] {
        let sale = std::fs::read(b.raiz.join("fuera/Viaje").join(dentro)).unwrap();
        assert!(
            sale == std::fs::read(b.raiz.join(original)).unwrap(),
            "{dentro}"
        );
    }

    // Con uno cambiado es otro ZIP: no se junta con lo que ya se tenía.
    cambiar(&b.raiz.join("b/Viaje/día.bin"), &[1; 600_000]);
    let sigue = [("Range", "bytes=70000-"), ("If-Range", sello.as_str())];
    let r = b.con(zip, &suya, &sigue).await;
    assert_eq!((r.estado, r.cuerpo.len()), (200, mide));
    assert_ne!(r.sello(), sello);
}

#[tokio::test(flavor = "multi_thread")]
async fn con_rutas_larguisimas_en_el_zip_no_hay_dos_iguales() {
    let b = Banco::nuevo();
    let dentro = vec!["x".repeat(100); 7].join("/");
    let rutas = ["a/Viaje", "b/Viaje"].map(|c| b.raiz.join(c));
    for (ruta, dice) in rutas.iter().zip(["uno", "dos"]) {
        std::fs::create_dir_all(ruta.join(&dentro)).unwrap();
        std::fs::write(ruta.join(&dentro).join("día.txt"), dice).unwrap();
    }
    let suya = galleta(&b, &b.pagina.invitar(rutas.to_vec()).unwrap().url);
    let r = b.con("GET /llevar/todo.zip", &suya, &[]).await;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(r.cuerpo)).unwrap();
    for (nombre, dice) in [("Viaje/día.txt", "uno"), ("Viaje/día-2.txt", "dos")] {
        let mut lee = String::new();
        let mut suyo = zip.by_name(nombre).unwrap();
        std::io::Read::read_to_string(&mut suyo, &mut lee).unwrap();
        assert_eq!(lee, dice, "{nombre}");
    }
    assert_eq!(zip.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn si_un_archivo_cambia_mientras_baja_se_corta_y_se_dice_cual() {
    const MIDE: u64 = 256 << 20;
    let b = Banco::nuevo();
    let rutas = ["uno.bin", "dos.bin"].map(|n| b.raiz.join(n));
    let suya = galleta(&b, &b.pagina.invitar(Vec::new()).unwrap().url);
    assert_eq!(
        b.con("GET /api/llevar", &suya, &[]).await.texto(),
        r#"{"archivo":null}"#
    );
    for (camino, cual) in [("todo.zip", 0), ("todo.zip", 1), ("1", 1)] {
        for r in &rutas {
            std::fs::File::create(r).unwrap().set_len(MIDE).unwrap();
        }
        let enlace = b.pagina.invitar(rutas.to_vec()).unwrap();
        let (suya, otro) = (galleta(&b, &enlace.url), galleta(&b, &enlace.url));
        let mut tls = b.abrir().await;
        let dice = format!(
            "GET /llevar/{camino} HTTP/1.1\r\nHost: {}\r\nCookie: {suya}\r\n\r\n",
            b.aqui
        );
        tls.write_all(dice.as_bytes()).await.unwrap();
        let mut hueco = vec![0; 1 << 16];
        let mut van = tls.read(&mut hueco).await.unwrap() as u64;
        assert!(hueco.starts_with(b"HTTP/1.1 200"));
        let mas = std::fs::File::options().append(true).open(&rutas[cual]);
        std::io::Write::write_all(&mut mas.unwrap(), b"mas").unwrap();
        let acaba = async {
            while let Ok(n @ 1..) = tls.read(&mut hueco).await {
                van += n as u64;
            }
        };
        let plazo = Duration::from_secs(60);
        tokio::time::timeout(plazo, acaba).await.unwrap();
        let toca = if camino == "1" { MIDE } else { MIDE * 2 };
        assert!(van < toca, "{camino}: se cortó tras {van} bytes");
        // Solo a quien le ha pasado, y una vez.
        let dicho = b.con("GET /api/llevar", &otro, &[]).await.texto();
        assert_eq!(dicho, r#"{"archivo":null}"#);
        let dicho = b.con("GET /api/llevar", &suya, &[]).await.texto();
        let nombre = rutas[cual].file_name().unwrap().to_str().unwrap();
        assert_eq!(dicho, format!(r#"{{"archivo":"{nombre}"}}"#));
        let dicho = b.con("GET /api/llevar", &suya, &[]).await.texto();
        assert_eq!(dicho, r#"{"archivo":null}"#);
    }
    // Y si ya no está cuando se pide.
    let suya = galleta(&b, &b.pagina.invitar(rutas.to_vec()).unwrap().url);
    std::fs::remove_file(&rutas[1]).unwrap();
    // Así lo mira la página antes de bajarlo.
    let mira = [("Range", "bytes=0-0")];
    let r = b.con("GET /llevar/todo.zip", &suya, &mira).await;
    assert_eq!(r.estado, 404);
    let r = b.con("GET /llevar/0", &suya, &mira).await;
    assert_eq!((r.estado, r.cuerpo.len()), (206, 1));
    let dicho = b.con("GET /api/llevar", &suya, &[]).await.texto();
    assert_eq!(dicho, r#"{"archivo":"dos.bin"}"#);
}

/// Una invitación a llevarse `uno.bin` y `dos.bin`, de `MIDE` bytes cada uno.
struct Pasado {
    b: Banco,
    enlace: String,
    uno: Vec<u8>,
}

impl Pasado {
    const MIDE: usize = 24 << 20;

    fn nuevo() -> Self {
        let b = Banco::nuevo();
        let uno: Vec<u8> = (0..Self::MIDE).map(|i| (i / 7 % 251) as u8).collect();
        let rutas = ["uno.bin", "dos.bin"].map(|n| b.raiz.join(n));
        for r in &rutas {
            std::fs::write(r, &uno).unwrap();
        }
        let enlace = b.pagina.invitar(rutas.to_vec()).unwrap().url;
        Self { b, enlace, uno }
    }

    /// Empieza a bajar y se queda con el primer mega: la conexión, el sello y lo que ha llegado.
    async fn empezar(&self, galleta: &str, cual: &str) -> (TlsStream<TcpStream>, String, usize) {
        let mut tls = self.b.abrir().await;
        let dice = format!(
            "GET /llevar/{cual} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nCookie: {galleta}\r\n\r\n",
            self.b.aqui
        );
        tls.write_all(dice.as_bytes()).await.unwrap();
        let mut va = vec![0; 1 << 20];
        tls.read_exact(&mut va).await.unwrap();
        let fin = va.windows(4).position(|v| v == b"\r\n\r\n").unwrap();
        let cabeceras = String::from_utf8_lossy(&va[..fin]).to_lowercase();
        assert!(cabeceras.starts_with("http/1.1 200"), "{cabeceras}");
        let sello = cabeceras.lines().find_map(|l| l.strip_prefix("etag: "));
        (tls, sello.unwrap().to_owned(), va.len() - fin - 4)
    }

    /// Como si hubiera pasado ese rato desde que se hizo el enlace.
    fn pasa(&self, rato: Duration) {
        cogido(&self.b.pagina.0.llaves).caducar_a(Instant::now() + rato);
        self.b.pagina.0.publicar();
    }

    fn rezagados(&self) -> usize {
        self.b.pagina.mirar().borrow().rezagados
    }
}

/// Lo que queda por llegar, hasta que se acaba o se corta.
async fn lo_demas(tls: &mut TlsStream<TcpStream>) -> usize {
    let (mut van, mut hueco) = (0, vec![0; 1 << 16]);
    let lee = async {
        while let Ok(n @ 1..) = tls.read(&mut hueco).await {
            van += n;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), lee)
        .await
        .unwrap();
    van
}

/// En el Mac se ve cuánto se ha llevado, y mirar qué hay no es llevarse nada.
#[tokio::test(flavor = "multi_thread")]
async fn se_ve_cuanto_se_ha_llevado_un_navegador() {
    let p = Pasado::nuevo();
    let b = &p.b;
    let suya = galleta(b, &p.enlace);
    let mira = [("Range", "bytes=0-0")];
    assert_eq!(b.con("GET /llevar/0", &suya, &mira).await.estado, 206);
    assert!(b.pagina.mirar().borrow().llevan.is_empty());

    let hasta = |que: fn(u8) -> bool| {
        let mut foto = b.pagina.mirar();
        async move {
            let ve = foto.wait_for(|f| matches!(f.llevan[..], [n] if que(n)));
            let ve = tokio::time::timeout(Duration::from_secs(10), ve).await;
            assert!(ve.is_ok_and(|f| f.is_ok()), "no se cuenta");
        }
    };
    let (mut tls, ..) = p.empezar(&suya, "todo.zip").await;
    hasta(|n| n < 100).await;
    lo_demas(&mut tls).await;
    hasta(|n| n == 100).await;
    // Al retirarlo no queda nada que contar.
    b.pagina.dejar_de_ensenar();
    assert!(b.pagina.mirar().borrow().llevan.is_empty());
}

/// Con el enlace dado, alguien cambia una carpeta de las ofrecidas por un enlace a otra: lo de fuera no sale, ni suelto ni
/// en el ZIP.
#[tokio::test(flavor = "multi_thread")]
async fn una_carpeta_ofrecida_que_se_cambia_por_un_enlace_no_ensena_lo_de_fuera() {
    let b = Banco::nuevo();
    for (donde, dice) in [("Viaje/dia", "elegido"), ("fuera/dia", "secreto")] {
        std::fs::create_dir_all(b.raiz.join(donde)).unwrap();
        std::fs::write(b.raiz.join(donde).join("carta.txt"), dice).unwrap();
        std::fs::write(b.raiz.join(donde).join("otra.txt"), dice).unwrap();
    }
    let suya = galleta(
        &b,
        &b.pagina.invitar(vec![b.raiz.join("Viaje")]).unwrap().url,
    );
    let r = b.suya("GET /llevar/0", &suya, "").await;
    assert_eq!((r.estado, r.texto().as_str()), (200, "elegido"));
    std::fs::rename(b.raiz.join("Viaje"), b.raiz.join("aparte")).unwrap();
    std::os::unix::fs::symlink(b.raiz.join("fuera"), b.raiz.join("Viaje")).unwrap();
    for camino in ["/llevar/0", "/llevar/1", "/llevar/todo.zip"] {
        let r = b.suya(&format!("GET {camino}"), &suya, "").await;
        assert!(!r.texto().contains("secreto"), "{camino}: {}", r.estado);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn con_el_enlace_caducado_solo_se_termina_lo_empezado_y_solo_quien_lo_empezo() {
    let p = Pasado::nuevo();
    let b = &p.b;
    let (suya, otro) = (galleta(b, &p.enlace), galleta(b, &p.enlace));
    let (tls, sello, llego) = p.empezar(&suya, "0").await;
    drop(tls);
    // El otro ha mirado todo lo que hay y no ha empezado nada.
    for cual in ["0", "1", "todo.zip"] {
        let que = format!("GET /llevar/{cual}");
        let r = b.con(&que, &otro, &[("Range", "bytes=0-0")]).await;
        assert_eq!(r.estado, 206);
        let r = b.con(&que.replace("GET", "HEAD"), &otro, &[]).await;
        assert_eq!(r.estado, 200);
    }
    p.pasa(llaves::VALE_INVITACION);
    let foto = b.pagina.mirar().borrow().clone();
    assert_eq!((foto.invitacion, foto.rezagados), (None, 1));

    let desde = format!("bytes={llego}-");
    let sigue = [("Range", desde.as_str()), ("If-Range", sello.as_str())];
    // Ni con todo lo del primero menos su llave, ni sin ninguna.
    for galleta in [otro.as_str(), "", "__Host-undaload=x"] {
        for camino in [
            "/llevar/0",
            "/llevar/1",
            "/llevar/todo.zip",
            "/api/yo",
            "/api/llevar",
        ] {
            let que = format!("GET {camino}");
            let r = b.con(&que, galleta, &sigue).await;
            let baja = camino.starts_with("/llevar");
            let toca = if baja { CERRADA } else { 401 };
            assert_eq!(r.estado, toca, "{camino} con {galleta:?}");
            let r = b.con(&que, galleta, &[]).await;
            assert_eq!(r.estado, 401, "{camino} con {galleta:?}");
        }
    }
    let codigo = json!({"codigo": p.enlace.split_once('=').unwrap().1}).to_string();
    assert_eq!(b.suya("POST /api/entrar", "", &codigo).await.estado, 403);

    // El que lo empezó tampoco empieza nada: ni otra cosa ni lo mismo desde el principio.
    let ultimo = format!("bytes={}-", Pasado::MIDE - 1);
    let nuevo: [(&str, &[(&str, &str)]); 9] = [
        ("GET /llevar/0", &[]),
        ("HEAD /llevar/0", &[]),
        ("GET /llevar/0", &[("Range", "bytes=0-")]),
        ("GET /llevar/0", &[("Range", "bytes=0-0")]),
        ("GET /llevar/0", &[("Range", &ultimo)]),
        (
            "GET /llevar/0",
            &[("Range", &desde), ("If-Range", "\"otro\"")],
        ),
        ("GET /llevar/1", &sigue),
        ("GET /llevar/1", &[("Range", &desde)]),
        ("GET /llevar/todo.zip", &[("Range", &desde)]),
    ];
    for (que, mas) in nuevo {
        // A quien sigue una bajada, ni una palabra: Safari la pondría en el sitio de lo que ya tenía.
        let r = b.con(que, &suya, mas).await;
        let sigue = mas.first().is_some_and(|(_, r)| !r.starts_with("bytes=0"));
        let toca = if sigue { CERRADA } else { 410 };
        assert_eq!(r.estado, toca, "{que} {mas:?}");
        assert!(r.cuerpo.len() < 200);
    }
    let r = b.suya("POST /api/subir", &suya, r#"[{"nombre":"x","mide":1}]"#);
    assert_eq!(r.await.estado, 404);
    let yo = b.suya("GET /api/yo", &suya, "").await.texto();
    assert!(
        yo.contains(r#""caducado":true"#) && !yo.contains("uno.bin"),
        "{yo}"
    );
    let dicho = b.suya("GET /api/llevar", &suya, "").await.texto();
    assert_eq!(dicho, r#"{"archivo":null,"caducado":true}"#);

    // Pero lo suyo lo termina, y otra vez si se le vuelve a cortar.
    for _ in 0..2 {
        let r = b.con("GET /llevar/0", &suya, &sigue).await;
        assert_eq!(r.estado, 206);
        assert!(r.cuerpo == p.uno[llego..]);
    }
    // Si el archivo cambia, ya no es lo que se estaba llevando.
    cambiar(&b.raiz.join("uno.bin"), &p.uno);
    let r = b.con("GET /llevar/0", &suya, &sigue).await;
    assert_eq!(r.estado, CERRADA);
    p.pasa(bajadas::VALE_REANUDAR + Duration::from_secs(60));
    assert_eq!(p.rezagados(), 0);
    let r = b.con("GET /llevar/0", &suya, &sigue).await;
    assert_eq!(r.estado, CERRADA);
    assert_eq!(b.con("GET /api/yo", &suya, &[]).await.estado, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_esta_bajando_termina_aunque_caduque_y_a_mano_se_corta() {
    let p = Pasado::nuevo();
    let b = &p.b;
    let (uno, dos) = (galleta(b, &p.enlace), galleta(b, &p.enlace));
    let (mut entera, _, llego) = p.empezar(&uno, "0").await;
    let (mut zip, _, del_zip) = p.empezar(&dos, "todo.zip").await;
    p.pasa(llaves::VALE_INVITACION);
    assert_eq!(p.rezagados(), 2);
    assert_eq!(llego + lo_demas(&mut entera).await, Pasado::MIDE);

    // Otro enlace no estorba a quien termina con el de antes, ni al revés.
    let otro = b.pagina.invitar(vec![b.raiz.join("dos.bin")]).unwrap().url;
    let tres = galleta(b, &otro);
    b.pagina.dejar_de_ensenar();
    assert_eq!(b.suya("GET /api/yo", &tres, "").await.estado, 401);
    assert_eq!(b.suya("GET /api/yo", &dos, "").await.estado, 200);
    assert_eq!(p.rezagados(), 2);

    b.pagina.cortar_rezagados();
    assert_eq!(p.rezagados(), 0);
    assert!(del_zip + lo_demas(&mut zip).await < 2 * Pasado::MIDE);
    assert_eq!(b.suya("GET /api/yo", &dos, "").await.estado, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn retirar_el_enlace_corta_en_el_momento_aunque_acabe_de_caducar() {
    for caduca in [false, true] {
        let p = Pasado::nuevo();
        let suya = galleta(&p.b, &p.enlace);
        let (mut tls, sello, llego) = p.empezar(&suya, "0").await;
        if caduca {
            p.pasa(llaves::VALE_INVITACION);
        }
        p.b.pagina.dejar_de_ensenar();
        assert!(llego + lo_demas(&mut tls).await < Pasado::MIDE, "{caduca}");
        let desde = format!("bytes={llego}-");
        let sigue = [("Range", desde.as_str()), ("If-Range", &sello)];
        let r = p.b.con("GET /llevar/0", &suya, &sigue).await;
        assert_eq!((r.estado, p.rezagados()), (CERRADA, 0), "{caduca}");
        assert_eq!(p.b.con("GET /api/yo", &suya, &[]).await.estado, 401);
    }
}

#[tokio::test]
async fn si_se_apaga_mientras_se_encendia_no_queda_la_pagina_abierta() {
    let b = Banco::nuevo();
    b.pagina.apagar();
    b.pagina.encender();
    b.pagina.apagar();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(b.pagina.mirar().borrow().direcciones.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
/// Recorrido anotado a mano desde los proxy públicos de Sonarr y Radarr; no contiene código de sus repositorios.
async fn sonarr_y_radarr_usan_el_subconjunto_qbittorrent_y_no_comparten_descargas() {
    let b = Banco::nuevo_api();
    let sonarr = b.api_entrar("Sonarr/4").await;
    let version = b
        .api_pide(
            "GET /api/v2/app/version",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(version.estado, 200);
    assert_eq!(version.texto(), "v5.0.0");
    let api = b
        .api_pide(
            "GET /api/v2/app/webapiVersion",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(api.estado, 200);
    assert_eq!(api.texto(), "2.11.3");
    let preferencias = b
        .api_pide(
            "GET /api/v2/app/preferences",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(preferencias.estado, 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&preferencias.cuerpo).unwrap()["save_path"],
        b.raiz.to_string_lossy().as_ref()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&preferencias.cuerpo).unwrap()["max_ratio_act"],
        0
    );

    let crea = b
        .api_pide(
            "POST /api/v2/torrents/createCategory",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("category=series&savePath={}/series", b.raiz.display()).as_bytes(),
        )
        .await;
    assert_eq!(crea.estado, 200, "{}", crea.texto());
    let categorias = b
        .api_pide(
            "GET /api/v2/torrents/categories",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert!(serde_json::from_slice::<Value>(&categorias.cuerpo).unwrap()["series"].is_object());

    let hash_sonarr = "0123456789abcdef0123456789abcdef01234567";
    let alta_magnet = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!(
                "urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{hash_sonarr}&category=series&stopped=false&sequentialDownload=true&contentLayout=Original&ratioLimit=2.0&seedingTimeLimit=-1"
            )
            .as_bytes(),
        )
        .await;
    assert_eq!(alta_magnet.estado, 200, "{}", alta_magnet.texto());

    // El que da el Mac de mentira a lo que se pide por una dirección.
    let hash_radarr = "f".repeat(40);
    let radarr = b.api_entrar("Radarr/5").await;
    let alta_url = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&radarr),
            Some("application/x-www-form-urlencoded"),
            Some("Radarr/5"),
            format!(
                "urls=https%3A%2F%2Ftracker.example%2Fpelicula.torrent&savepath={}/radarr",
                b.raiz.display()
            )
            .as_bytes(),
        )
        .await;
    assert_eq!(alta_url.estado, 200, "{}", alta_url.texto());
    let alta_ajena = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&radarr),
            Some("application/x-www-form-urlencoded"),
            Some("Radarr/5"),
            format!("urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{hash_sonarr}").as_bytes(),
        )
        .await;
    assert_eq!(alta_ajena.estado, 200);
    assert_eq!(alta_ajena.texto(), "Ok.");

    let info_sonarr = b
        .api_pide(
            "GET /api/v2/torrents/info?hashes=all",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    let info_sonarr: Value = serde_json::from_slice(&info_sonarr.cuerpo).unwrap();
    assert_eq!(info_sonarr.as_array().unwrap().len(), 1);
    assert_eq!(info_sonarr[0]["hash"], hash_sonarr);
    assert_eq!(info_sonarr[0]["stopped"], false);
    assert_eq!(info_sonarr[0]["sequential"], true);
    assert_eq!(info_sonarr[0]["ratio_limit"], 2.0);
    assert_eq!(info_sonarr[0]["seeding_time_limit"], -1);
    assert_eq!(info_sonarr[0]["seeding_time"], 0);
    let info_radarr = b
        .api_pide(
            "GET /api/v2/torrents/info?hashes=all",
            Some(&radarr),
            None,
            Some("Radarr/5"),
            b"",
        )
        .await;
    let info_radarr: Value = serde_json::from_slice(&info_radarr.cuerpo).unwrap();
    assert_eq!(info_radarr.as_array().unwrap().len(), 2);
    assert!(
        info_radarr
            .as_array()
            .unwrap()
            .iter()
            .any(|fila| fila["hash"] == hash_radarr.as_str())
    );
    let fila_ajena = info_radarr
        .as_array()
        .unwrap()
        .iter()
        .find(|fila| fila["hash"] == hash_sonarr)
        .expect("fila neutra de una alta repetida");
    assert_eq!(fila_ajena["name"], "Descarga en cola");
    assert_eq!(fila_ajena["state"], "queuedDL");
    assert_eq!(
        info_radarr[0]["save_path"],
        b.raiz.join("radarr").to_string_lossy().as_ref()
    );
    let info_ajena = b
        .api_pide(
            &format!("GET /api/v2/torrents/info?hashes={hash_sonarr}"),
            Some(&radarr),
            None,
            Some("Radarr/5"),
            b"",
        )
        .await;
    assert_eq!(info_ajena.estado, 200);
    let info_ajena: Value = serde_json::from_slice(&info_ajena.cuerpo).unwrap();
    assert_eq!(info_ajena.as_array().unwrap().len(), 1);
    assert_eq!(info_ajena[0]["name"], "Descarga en cola");
    for ruta in [
        format!("GET /api/v2/torrents/properties?hash={hash_sonarr}"),
        format!("GET /api/v2/torrents/files?hash={hash_sonarr}"),
    ] {
        let r = b
            .api_pide(&ruta, Some(&radarr), None, Some("Radarr/5"), b"")
            .await;
        assert_eq!(r.estado, 200, "Radarr recibe solo la fila neutra");
        assert!(!r.texto().contains("prueba.mkv"));
    }

    for (ruta, esperado) in [
        (
            format!("GET /api/v2/torrents/properties?hash={hash_sonarr}"),
            "application/json",
        ),
        (
            format!("GET /api/v2/torrents/files?hash={hash_sonarr}"),
            "application/json",
        ),
    ] {
        let r = b
            .api_pide(&ruta, Some(&sonarr), None, Some("Sonarr/4"), b"")
            .await;
        assert_eq!(r.estado, 200, "{}", r.texto());
        assert!(r.cabeceras.contains(esperado));
    }
    let set_categoria = b
        .api_pide(
            "POST /api/v2/torrents/setCategory",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("hashes={hash_sonarr}&category=series").as_bytes(),
        )
        .await;
    assert_eq!(set_categoria.estado, 200, "{}", set_categoria.texto());

    let crea_peliculas = b
        .api_pide(
            "POST /api/v2/torrents/createCategory",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("category=peliculas&savePath={}/peliculas", b.raiz.display()).as_bytes(),
        )
        .await;
    assert_eq!(crea_peliculas.estado, 200, "{}", crea_peliculas.texto());
    let cambia_categoria = b
        .api_pide(
            "POST /api/v2/torrents/setCategory",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("hashes={hash_sonarr}&category=peliculas").as_bytes(),
        )
        .await;
    assert_eq!(cambia_categoria.estado, 200, "{}", cambia_categoria.texto());
    let info_categoria = b
        .api_pide(
            &format!("GET /api/v2/torrents/info?hashes={hash_sonarr}"),
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    let info_categoria: Value = serde_json::from_slice(&info_categoria.cuerpo).unwrap();
    assert_eq!(info_categoria[0]["category"], "peliculas");
    assert_eq!(
        info_categoria[0]["save_path"],
        b.raiz.join("series").to_string_lossy().as_ref()
    );

    for endpoint in ["pause", "stop", "resume", "start", "topPrio"] {
        let r = b
            .api_pide(
                &format!("POST /api/v2/torrents/{endpoint}"),
                Some(&sonarr),
                Some("application/x-www-form-urlencoded"),
                Some("Sonarr/4"),
                format!("hashes={hash_sonarr}").as_bytes(),
            )
            .await;
        assert_eq!(r.estado, 200, "{endpoint}: {}", r.texto());
    }
    let compartir = b
        .api_pide(
            "POST /api/v2/torrents/setShareLimits",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!(
                "hashes={hash_sonarr}&ratioLimit=2.0&seedingTimeLimit=-1&inactiveSeedingTimeLimit=-2"
            )
            .as_bytes(),
        )
        .await;
    assert_eq!(compartir.estado, 200, "{}", compartir.texto());
    let updated = b
        .api_pide(
            &format!("GET /api/v2/torrents/info?hashes={hash_sonarr}"),
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    let updated: Value = serde_json::from_slice(&updated.cuerpo).unwrap();
    assert_eq!(updated[0]["ratio_limit"], 2.0);
    assert_eq!(updated[0]["seeding_time_limit"], -1);
    let limite_inactivo = b
        .api_pide(
            "POST /api/v2/torrents/setShareLimits",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("hashes={hash_sonarr}&ratioLimit=2.0&inactiveSeedingTimeLimit=90").as_bytes(),
        )
        .await;
    assert_eq!(limite_inactivo.estado, 501);
    let transfer = b
        .api_pide(
            "GET /api/v2/transfer/info",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(transfer.estado, 200);
    let transfer: Value = serde_json::from_slice(&transfer.cuerpo).unwrap();
    assert_eq!(transfer["dl_info_speed"], 123);
    assert_eq!(transfer["dl_info_data"], 456);
    assert_eq!(transfer["up_info_data"], 78);
    assert_eq!(transfer["dht_nodes"], 12);
    assert_eq!(transfer["connection_status"], "connected");

    let mut torrent = b"d4:infod6:lengthi1e4:name4:test12:piece lengthi16384e6:pieces20:".to_vec();
    torrent.extend_from_slice(&[
        0x00, 0x80, 0xff, 0x13, 0x00, 0x81, 0xfe, 0x7f, 0x09, 0x00, 0xfe, 0x80, 0x11, 0x00, 0xff,
        0x22, 0x7f, 0x80, 0x00, 0xfd,
    ]);
    torrent.extend_from_slice(b"ee");
    let mut multipart = b"--T181\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\nseries\r\n--T181\r\nContent-Disposition: form-data; name=\"stopped\"\r\n\r\nfalse\r\n--T181\r\nContent-Disposition: form-data; name=\"sequentialDownload\"\r\n\r\ntrue\r\n--T181\r\nContent-Disposition: form-data; name=\"contentLayout\"\r\n\r\nOriginal\r\n--T181\r\nContent-Disposition: form-data; name=\"ratioLimit\"\r\n\r\n1.5\r\n--T181\r\nContent-Disposition: form-data; name=\"seedingTimeLimit\"\r\n\r\n-1\r\n--T181\r\nContent-Disposition: form-data; name=\"torrents\"; filename=\"../../fuera.torrent\"\r\nContent-Type: application/x-bittorrent\r\n\r\n".to_vec();
    multipart.extend_from_slice(&torrent);
    multipart.extend_from_slice(b"\r\n--T181--\r\n");
    let archivo = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&sonarr),
            Some("multipart/form-data; boundary=T181"),
            Some("Sonarr/4"),
            &multipart,
        )
        .await;
    assert_eq!(archivo.estado, 200, "{}", archivo.texto());
    assert!(!b.raiz.parent().unwrap().join("fuera.torrent").exists());
    let file_hash = undaload_engines::engine::torrent_infohash(&torrent).unwrap();
    let datos_archivo = b.api.lock().unwrap().get(&file_hash).cloned().unwrap();
    assert_eq!(datos_archivo["stopped"], false);
    assert_eq!(datos_archivo["sequential"], true);
    assert_eq!(datos_archivo["ratio_limit"], 1.5);
    assert_eq!(datos_archivo["seeding_time_limit"], -1);

    let no_admitida = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!(
                "urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{}&firstLastPiecePrio=true",
                "fedcba9876543210fedcba9876543210fedcba98"
            )
            .as_bytes(),
        )
        .await;
    assert_eq!(no_admitida.estado, 200);
    assert_eq!(no_admitida.texto(), "Fails.");

    // Radarr no puede ordenar ni borrar el torrent que creó Sonarr, aunque conozca su hash.
    let borrar_ajeno = b
        .api_pide(
            "POST /api/v2/torrents/delete",
            Some(&radarr),
            Some("application/x-www-form-urlencoded"),
            Some("Radarr/5"),
            format!("hashes={hash_sonarr}&deleteFiles=true").as_bytes(),
        )
        .await;
    assert_eq!(borrar_ajeno.estado, 200);
    assert!(b.api.lock().unwrap().contains_key(hash_sonarr));
    assert!(
        !b.eliminados
            .lock()
            .unwrap()
            .contains(&(hash_sonarr.to_owned(), true))
    );
    let pausar_ajeno = b
        .api_pide(
            "POST /api/v2/torrents/pause",
            Some(&radarr),
            Some("application/x-www-form-urlencoded"),
            Some("Radarr/5"),
            format!("hashes={hash_sonarr}").as_bytes(),
        )
        .await;
    // Contesta lo mismo que si fuera suya, y no le hace nada.
    assert_eq!(pausar_ajeno.estado, 200);
    let borrar_suyo = b
        .api_pide(
            "POST /api/v2/torrents/delete",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("hashes={hash_sonarr}&deleteFiles=true").as_bytes(),
        )
        .await;
    assert_eq!(borrar_suyo.estado, 200);
    assert!(!b.api.lock().unwrap().contains_key(hash_sonarr));
    assert!(
        b.eliminados
            .lock()
            .unwrap()
            .contains(&(hash_sonarr.to_owned(), true))
    );

    for (programa, ip) in [("Sonarr/4", "127.0.0.1"), ("Radarr/5", "127.0.0.1")] {
        assert!(
            b.pagina
                .mirar()
                .borrow()
                .api_visitas
                .iter()
                .any(|v| { v.programa == programa && v.ip == ip && v.cuando > 0 })
        );
    }
    assert_eq!(
        b.api_pide(
            "GET /api/v2/torrents/rename?hash=anything",
            Some(&sonarr),
            None,
            Some("Sonarr/4"),
            b""
        )
        .await
        .estado,
        404
    );
    assert_eq!(
        b.api_pide(
            "POST /api/v2/auth/logout",
            Some(&sonarr),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            b""
        )
        .await
        .estado,
        200
    );
    assert_eq!(
        b.api_pide("GET /api/v2/app/version", Some(&sonarr), None, None, b"")
            .await
            .estado,
        403
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn la_api_qb_rechaza_sin_clave_origen_ajeno_fuerza_bruta_y_rutas_trampa() {
    let b = Banco::nuevo_api();
    let sin_sesion = b
        .api_pide("GET /api/v2/app/version", None, None, None, b"")
        .await;
    assert_eq!(sin_sesion.estado, 403);
    let origen = format!("https://{}", b.aqui);
    let cookie = b.api_entrar("Sonarr/4").await;
    let fuera = b
        .pide(
            "POST /api/v2/torrents/pause",
            &[
                ("Host", b.aqui.as_str()),
                ("Origin", "https://otra-web.example"),
                ("Cookie", cookie.as_str()),
            ],
            "hashes=all",
        )
        .await;
    assert_eq!(fuera.estado, 403);
    let host_malo = b
        .pide(
            "GET /api/v2/app/version",
            &[
                ("Host", "otra-web.example"),
                ("Origin", &origen),
                ("Cookie", cookie.as_str()),
            ],
            "",
        )
        .await;
    assert_eq!(host_malo.estado, 421);

    let cuerpo_grande = vec![b'a'; 4 * 1024 + 1];
    let login_grande = b
        .api_pide(
            "POST /api/v2/auth/login",
            None,
            Some("application/x-www-form-urlencoded"),
            None,
            &cuerpo_grande,
        )
        .await;
    assert_eq!(login_grande.estado, 413, "se corta antes de pedir la clave");
    let orden_grande = b
        .api_pide(
            "POST /api/v2/torrents/pause",
            Some(&cookie),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            &cuerpo_grande,
        )
        .await;
    assert_eq!(orden_grande.estado, 413);

    for intento in 0..5 {
        let r = b
            .api_pide(
                "POST /api/v2/auth/login",
                None,
                Some("application/x-www-form-urlencoded"),
                None,
                b"username=intruso&password=incorrecta",
            )
            .await;
        assert_eq!(r.estado, if intento == 4 { 403 } else { 200 });
        assert_eq!(r.texto(), "Fails.");
    }
    assert_eq!(
        b.api_pide(
            "POST /api/v2/auth/login",
            None,
            Some("application/x-www-form-urlencoded"),
            None,
            b"username=prueba-sonarr-radarr&password=clave-de-prueba-larga",
        )
        .await
        .estado,
        403,
        "el bloqueo temporal también detiene una clave correcta"
    );

    let traversal = b
        .api_pide(
            "POST /api/v2/torrents/createCategory",
            Some(&cookie),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            b"category=..%2F..%2Fescape&savePath=%2Ftmp%2Fescape",
        )
        .await;
    assert_eq!(traversal.estado, 409);
    assert!(!b.raiz.parent().unwrap().join("escape").exists());
    let absoluta = b
        .api_pide(
            "POST /api/v2/torrents/createCategory",
            Some(&cookie),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            b"category=segura&savePath=%2Ftmp%2Fajeno",
        )
        .await;
    assert_eq!(absoluta.estado, 409);
    assert!(!b.raiz.join("segura").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn una_alta_de_un_torrent_oculto_solo_deja_una_fila_neutra_y_no_lo_borra() {
    let b = Banco::nuevo_api();
    let cliente = b.api_entrar("Sonarr/4").await;
    let hash = "abcdef0123456789abcdef0123456789abcdef01";
    b.ocultar_torrent(hash);

    let alta = b
        .api_pide(
            "POST /api/v2/torrents/add",
            Some(&cliente),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{hash}").as_bytes(),
        )
        .await;
    assert_eq!(alta.estado, 200);
    assert_eq!(alta.texto(), "Ok.");

    let info = b
        .api_pide(
            &format!("GET /api/v2/torrents/info?hashes={hash}"),
            Some(&cliente),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    let info: Value = serde_json::from_slice(&info.cuerpo).unwrap();
    assert_eq!(info[0]["name"], "Descarga en cola");
    assert_eq!(info[0]["state"], "queuedDL");
    assert!(!info.to_string().contains("Título que no se debe enseñar"));

    let propiedades = b
        .api_pide(
            &format!("GET /api/v2/torrents/properties?hash={hash}"),
            Some(&cliente),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(propiedades.estado, 200);
    let propiedades: Value = serde_json::from_slice(&propiedades.cuerpo).unwrap();
    assert_eq!(propiedades["name"], "Descarga en cola");
    assert!(propiedades.get("is_private").is_none());
    let archivos = b
        .api_pide(
            &format!("GET /api/v2/torrents/files?hash={hash}"),
            Some(&cliente),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(
        serde_json::from_slice::<Value>(&archivos.cuerpo).unwrap(),
        json!([])
    );

    let borrar = b
        .api_pide(
            "POST /api/v2/torrents/delete",
            Some(&cliente),
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("hashes={hash}&deleteFiles=true").as_bytes(),
        )
        .await;
    assert_eq!(borrar.estado, 200);
    assert!(b.api.lock().unwrap().contains_key(hash));
    assert!(b.eliminados.lock().unwrap().is_empty());
}

/// Una suya que la app aún no enseña y una que ya estaba no se pueden distinguir, se mire lo que se mire.
#[tokio::test(flavor = "multi_thread")]
async fn una_alta_propia_que_no_se_ensena_no_se_distingue_de_una_repetida() {
    let b = Banco::nuevo_api();
    let cliente = b.api_entrar("Sonarr/4").await;
    let (nueva, repetida) = ("a".repeat(40), "b".repeat(40));
    b.ocultar_torrent(&repetida);
    let pide = async |que: String, cuerpo: String| {
        let forma = Some("application/x-www-form-urlencoded");
        let r = b
            .api_pide(
                &que,
                Some(&cliente),
                forma,
                Some("Sonarr/4"),
                cuerpo.as_bytes(),
            )
            .await;
        (r.estado, r.texto())
    };
    for hash in [&nueva, &repetida] {
        let alta = format!("urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{hash}");
        let dicho = pide("POST /api/v2/torrents/add".to_owned(), alta).await;
        assert_eq!(dicho, (200, "Ok.".to_owned()));
    }
    // Ha entrado, y la app todavía no la enseña.
    b.ocultos.lock().unwrap().insert(nueva.clone());
    for que in [
        "GET /api/v2/torrents/info?hashes=",
        "GET /api/v2/torrents/properties?hash=",
        "GET /api/v2/torrents/files?hash=",
    ] {
        let una = pide(format!("{que}{nueva}"), String::new()).await;
        let otra = pide(format!("{que}{repetida}"), String::new()).await;
        assert_eq!(una.0, 200, "{que}");
        assert_eq!(una.1.replace(&nueva, &repetida), otra.1, "{que}");
    }
    let sin_pedir = "c".repeat(40);
    for orden in ["pause", "stop", "resume", "start", "topPrio", "delete"] {
        for hash in [&nueva, &repetida, &sin_pedir] {
            let dicho = pide(
                format!("POST /api/v2/torrents/{orden}"),
                format!("hashes={hash}&deleteFiles=true"),
            )
            .await;
            assert_eq!(dicho, (200, "Ok.".to_owned()), "{orden} {hash}");
        }
    }
    assert!(b.eliminados.lock().unwrap().is_empty());
    assert!(b.api.lock().unwrap().contains_key(&repetida));
}

/// Reiniciar, apagar la API o que caduque la sesión deja a los programas fuera, y al volver siguen viendo lo suyo.
#[tokio::test(flavor = "multi_thread")]
async fn un_programa_que_vuelve_a_entrar_sigue_viendo_y_manejando_lo_suyo() {
    let b = Banco::nuevo_api();
    let hash = "a".repeat(40);
    let forma = Some("application/x-www-form-urlencoded");
    let antes = b.api_entrar("Sonarr/4.0.1").await;
    let categoria = format!("category=series&savePath={}/series", b.raiz.display());
    for (que, cuerpo) in [
        ("createCategory", categoria),
        (
            "add",
            format!("urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{hash}&category=series"),
        ),
    ] {
        let que = format!("POST /api/v2/torrents/{que}");
        let r = b
            .api_pide(&que, Some(&antes), forma, None, cuerpo.as_bytes())
            .await;
        assert_eq!(r.estado, 200, "{que}");
    }
    b.pagina.api_qbittorrent(false, false);
    b.pagina.api_qbittorrent(true, false);

    let info = "GET /api/v2/torrents/info?category=series";
    let fuera = b.api_pide(info, Some(&antes), None, None, b"").await;
    assert_eq!(fuera.estado, 403);
    let otro = b.api_entrar("Radarr/5").await;
    let nada = b.api_pide(info, Some(&otro), None, None, b"").await;
    assert_eq!(nada.texto(), "[]");
    let vuelve = b.api_entrar("Sonarr/4.0.2").await;
    let suyo = b.api_pide(info, Some(&vuelve), None, None, b"").await;
    let suyo: Value = serde_json::from_slice(&suyo.cuerpo).unwrap();
    assert_eq!(suyo[0]["hash"], hash.as_str());
    assert_eq!(suyo[0]["category"], "series");
    // Y puede volver a usar su categoría sin crearla, que es lo que hace.
    let otra = format!(
        "urls=magnet%3A%3Fxt%3Durn%3Abtih%3A{}&category=series",
        "b".repeat(40)
    );
    let que = "POST /api/v2/torrents/add";
    let r = b
        .api_pide(que, Some(&vuelve), forma, None, otra.as_bytes())
        .await;
    assert_eq!(r.estado, 200, "{}", r.texto());
    let que = "POST /api/v2/torrents/delete";
    let cuerpo = format!("hashes={hash}&deleteFiles=true");
    let r = b
        .api_pide(que, Some(&vuelve), forma, None, cuerpo.as_bytes())
        .await;
    assert_eq!(r.estado, 200);
    assert_eq!(*b.eliminados.lock().unwrap(), [(hash, true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn apagar_la_pagina_echa_a_los_moviles_y_deja_la_api_separada() {
    let b = Banco::nuevo_api();
    let cliente_api = b.api_entrar("Sonarr/4").await;
    let cliente_movil = movil(&b);
    let antes = b.suya("GET /api/yo", &cliente_movil, "").await;
    assert_eq!(antes.estado, 200);

    b.pagina.configurar_pagina(false);

    let pagina_apagada = b.suya("GET /api/yo", &cliente_movil, "").await;
    assert_eq!(pagina_apagada.estado, 404);
    let ruta_trampa = b
        .pide("GET /ruta-que-no-existe", &[("Host", b.aqui.as_str())], "")
        .await;
    assert_eq!(ruta_trampa.estado, 404);
    let api = b
        .api_pide(
            "GET /api/v2/app/version",
            Some(&cliente_api),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(api.estado, 200);

    // Sigue emparejado, y a la vista en Ajustes con su «Quitar»: quitado, ya no entra.
    b.pagina.configurar_pagina(true);
    let vuelve = b.suya("GET /api/yo", &cliente_movil, "").await;
    assert_eq!(vuelve.estado, 200);
    let id = b.pagina.mirar().borrow().moviles[0].id.clone();
    b.pagina.quitar(&id);
    let quitado = b.suya("GET /api/yo", &cliente_movil, "").await;
    assert_eq!(quitado.estado, 401);
}

/// Con «Entrar desde el móvil» apagado, la página se enciende para quien recibe un enlace y para nadie más.
#[tokio::test(flavor = "multi_thread")]
async fn encendida_para_un_invitado_no_entra_un_movil_emparejado() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    assert_eq!(b.suya("GET /ver/1", &suya, "").await.estado, 200);

    b.pagina.dejar_moviles(false);
    // Lo que intente no cuenta como venir: un móvil perdido tiene que acabar caducando.
    let venia = b.pagina.mirar().borrow().moviles.clone();
    let enlace = b.pagina.invitar(Vec::new()).unwrap();
    let invitado = galleta(&b, &enlace.url);
    for camino in ["/ver/1", "/api/yo", "/api/cambios"] {
        let r = b.suya(&format!("GET {camino}"), &suya, "").await;
        assert_eq!(r.estado, 401, "{camino}");
    }
    assert_eq!(b.suya("GET /api/yo", &invitado, "").await.estado, 200);
    b.pagina.0.publicar();
    let foto = b.pagina.mirar().borrow().clone();
    assert_eq!(foto.moviles, venia);
    assert!(foto.dentro.is_empty(), "no consta dentro");

    // Sigue emparejado: al volver a encenderlo entra sin otro código.
    b.pagina.dejar_moviles(true);
    assert_eq!(b.suya("GET /ver/1", &suya, "").await.estado, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn cambiar_la_clave_deja_fuera_a_las_sesiones_api_anteriores() {
    let b = Banco::nuevo_api();
    let anterior = b.api_entrar("Sonarr/4").await;

    b.pagina
        .api_qbittorrent_cambiar_clave("clave-nueva-de-prueba".to_owned());

    let sesion_anterior = b
        .api_pide(
            "GET /api/v2/app/version",
            Some(&anterior),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(sesion_anterior.estado, 403);
    let nuevo = b.api_entrar_con("Sonarr/4", "clave-nueva-de-prueba").await;
    let version = b
        .api_pide(
            "GET /api/v2/app/version",
            Some(&nuevo),
            None,
            Some("Sonarr/4"),
            b"",
        )
        .await;
    assert_eq!(version.estado, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn api_qb_apagada_no_publica_rutas() {
    let b = Banco::nuevo();
    assert_eq!(
        b.api_pide("GET /api/v2/app/version", None, None, None, b"")
            .await
            .estado,
        404
    );
}

/// El puerto lo tienen apuntado Sonarr y los móviles: apagar y encender no lo cambia. Si se lo queda otro programa
/// pasa a uno libre, y con ese sigue aunque el de antes se libere.
#[tokio::test(flavor = "multi_thread")]
async fn el_puerto_es_siempre_el_mismo_mientras_no_se_lo_quede_otro() {
    let b = Banco::nuevo_api();
    let puesto = async || {
        let mut fotos = b.pagina.mirar();
        let foto = fotos.wait_for(|f| !f.direcciones.is_empty());
        let foto = tokio::time::timeout(Duration::from_secs(8), foto).await;
        foto.expect("vuelve a escuchar").unwrap().direcciones[0].1
    };
    let suyo = puesto().await;
    for _ in 0..5 {
        b.pagina.apagar();
        b.pagina.encender_casa(false, true, false);
        assert_eq!(puesto().await, suyo);
    }
    b.pagina.apagar();
    b.pagina.soltar().await;
    let ajeno = Red::propia().escuchar(suyo).expect("se ha soltado");
    b.pagina.encender_casa(false, true, false);
    let otro = puesto().await;
    assert_ne!(otro, suyo);
    drop(ajeno);
    b.pagina.apagar();
    b.pagina.encender_casa(false, true, false);
    assert_eq!(puesto().await, otro);
}

/// Al actualizarse la app, la de antes tarda un momento en soltarlo: no por eso se cambia.
#[tokio::test(flavor = "multi_thread")]
async fn se_espera_un_momento_a_que_quede_libre_el_suyo() {
    let b = Banco::nuevo_api();
    let suyo = b.pagina.mirar().borrow().direcciones[0].1;
    b.pagina.apagar();
    b.pagina.soltar().await;
    let de_antes = Red::propia().escuchar(suyo).expect("se ha soltado");
    b.pagina.encender_casa(false, true, false);
    tokio::time::sleep(Duration::from_millis(400)).await;
    drop(de_antes);
    let mut fotos = b.pagina.mirar();
    let foto = fotos.wait_for(|f| !f.direcciones.is_empty());
    let foto = tokio::time::timeout(Duration::from_secs(8), foto).await;
    assert_eq!(foto.expect("escucha").unwrap().direcciones[0].1, suyo);
}

#[test]
fn un_puerto_ocupado_se_explica_con_palabras_claras() {
    assert_eq!(
        fallo_al_escuchar(true).to_string(),
        "Ahora no hay ningún puerto libre en este Mac"
    );
    assert_eq!(
        fallo_al_escuchar(false).to_string(),
        "No se pudo abrir la página en la red de casa"
    );
}

/// El catálogo de libros se abre con su clave y con un sí en el Mac, y no sirve para nada más.
#[tokio::test(flavor = "multi_thread")]
async fn el_catalogo_solo_da_libros_y_solo_a_quien_se_dejo_entrar() {
    use base64::Engine as _;
    let b = Banco::nuevo();
    let basica = |clave: &str| {
        let junto = format!("quien-sea:{clave}");
        let dicho = base64::engine::general_purpose::STANDARD.encode(junto);
        format!("Basic {dicho}")
    };
    let pide = async |que: &str, clave: Option<&str>| {
        let mut cabeceras = vec![("Host", b.aqui.as_str()), ("User-Agent", "KOReader/2026")];
        let dicho = clave.map(basica);
        if let Some(dicho) = &dicho {
            cabeceras.push(("Authorization", dicho));
        }
        b.pide(que, &cabeceras, "").await
    };
    let enlace = b.pagina.emparejar().unwrap();
    let clave = enlace.lector.unwrap();

    // Sin clave, con otra o con las cifras de los móviles, se pide la clave y no se enseña nada.
    for mala in [None, Some("abcd-efgh-jkmn"), enlace.cifras.as_deref()] {
        let r = pide("GET /opds", mala).await;
        assert_eq!((r.estado, r.texto().as_str()), (401, ""));
        assert!(
            r.cabeceras.contains("www-authenticate: basic"),
            "{}",
            r.cabeceras
        );
    }
    let r = pide("GET /opds", Some(&clave)).await;
    let espera = b.pagina.mirar().borrow().esperando.clone().expect("llama");
    assert!(r.texto().contains(&espera.cifras) && !r.texto().contains("faro"));
    assert!(espera.lector);
    assert_eq!(
        pide("GET /opds/libro/3/faro.epub", Some(&clave))
            .await
            .texto()
            .matches("el libro")
            .count(),
        0
    );
    b.pagina.contestar(&espera.id, true);

    let r = pide("GET /opds?texto=%3Cb%3E", Some(&clave)).await;
    assert_eq!(r.estado, 200);
    assert!(
        r.cabeceras.contains("application/atom+xml"),
        "{}",
        r.cabeceras
    );
    let dicho = r.texto();
    assert_eq!(
        dicho.matches("<entry>").count(),
        1,
        "solo el libro: {dicho}"
    );
    assert!(dicho.contains("faro.epub &lt;&lt;b&gt;&gt;"), "{dicho}");
    let r = pide("GET /opds/libro/3/faro.epub", Some(&clave)).await;
    assert_eq!((r.estado, r.texto().as_str()), (200, "el libro"));
    let r = pide("GET /opds/portada/3", Some(&clave)).await;
    assert_eq!((r.estado, r.texto().as_str()), (200, "carátula 3"));

    // Lo que no es un libro no se da aunque se acierte su número, y lo que no hay, tampoco.
    for no in [
        "/opds/libro/1/peli.mp4",
        "/opds/libro/2/malo.html",
        "/opds/libro/9/x.epub",
        "/opds/portada/1",
        "/opds/portada/9",
        "/opds/portada/x",
        "/opds/libro/3",
        "/opds/x",
    ] {
        assert_eq!(
            pide(&format!("GET {no}"), Some(&clave)).await.estado,
            404,
            "{no}"
        );
    }
    // Ni manda, ni ve las descargas, ni entra en la página con esa llave.
    assert_eq!(pide("DELETE /opds", Some(&clave)).await.estado, 405);
    let origen = format!("https://{}", b.aqui);
    let dicha = basica(&clave);
    let llana = clave.replace('-', "");
    let galleta = format!("{}={llana}", llaves::GALLETA);
    let cabeceras = [
        ("Host", b.aqui.as_str()),
        ("Origin", origen.as_str()),
        ("Authorization", dicha.as_str()),
        ("Cookie", galleta.as_str()),
    ];
    for que in [
        "GET /api/cambios",
        "POST /api/pedir",
        "POST /api/subir",
        "GET /ver/1",
        "GET /bajar/3",
        "GET /puntos/ficha/claro?id=1",
    ] {
        let r = b.pide(que, &cabeceras, "{}").await;
        assert_eq!(r.estado, 404, "{que}: {}", r.texto());
    }

    // En cuanto se le quita, se acabó.
    b.pagina.quitar(&espera.id);
    assert_eq!(pide("GET /opds", Some(&clave)).await.estado, 401);
    // Y con la página apagada no hay catálogo.
    b.pagina.configurar_pagina(false);
    assert_eq!(pide("GET /opds", Some(&clave)).await.estado, 404);
}

/// Las descargas, lo que se está viendo y la conversación van cada una a lo suyo: a quien no mira la conversación no se le
/// manda, y a quien ya tiene algo no se le repite.
#[tokio::test(flavor = "multi_thread")]
async fn cada_cosa_se_manda_a_quien_la_mira_y_cuando_cambia() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let viendo = Viendo {
        n: "7".to_owned(),
        titulo: "Metropolis".to_owned(),
        donde: "En el Mac".to_owned(),
        dicho: String::new(),
        audio: false,
        va: true,
        segundo: 60.0,
        dura: Some(600.0),
        velocidad: 1.0,
        volumen: Some(40),
        callado: false,
        siguiente: false,
        anterior: false,
        subtitulos: Vec::new(),
        en_tele: false,
        a_la_tele: true,
        buscando: false,
        teles: Vec::new(),
        medido: Instant::now(),
    };
    b.vista.send_modify(|v| {
        v.pregunta = true;
        v.viendo = Some(viendo);
        v.charla = Some(r#"{"mensajes":["hola"]}"#.into());
    });
    let pide = async |que: &str| -> Value {
        let r = b.suya(&format!("GET /api/cambios?{que}"), &suya, "").await;
        serde_json::from_slice(&r.cuerpo).unwrap_or_else(|_| panic!("{que}: {}", r.estado))
    };
    let sola = pide("tengo=").await;
    assert!(
        sola["vista"]["pregunta"] == true && sola["viendo"].is_null() && sola["charla"].is_null()
    );
    let todo = pide("tengo=&viendo=&charla=").await;
    assert_eq!(todo["viendo"]["titulo"], "Metropolis");
    assert!(todo["viendo"]["hace"].as_f64().is_some_and(|h| h >= 0.0));
    assert_eq!(todo["charla"]["mensajes"][0], "hola");
    let de = |que: &str| todo[que].as_str().unwrap().to_owned();
    let (uno, dos, tres) = (de("sello"), de("sello_viendo"), de("sello_charla"));
    let tiene = format!("tengo={uno}&viendo={dos}&charla={tres}");
    // Con todo al día se espera, y al cambiar una cosa llega esa y ninguna más.
    let cambia = async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        b.vista
            .send_modify(|v| v.charla = Some(r#"{"mensajes":[]}"#.into()));
    };
    let (nuevo, ()) = tokio::join!(pide(&tiene), cambia);
    assert!(
        nuevo["vista"].is_null() && nuevo.get("viendo").is_none(),
        "{nuevo}"
    );
    assert_eq!(nuevo["charla"]["mensajes"], json!([]));
    // Ha dejado de verse: también se dice.
    let deja = async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        b.vista.send_modify(|v| v.viendo = None);
    };
    let tiene = format!("tengo={uno}&viendo={dos}");
    let (nuevo, ()) = tokio::join!(pide(&tiene), deja);
    assert!(nuevo.as_object().unwrap().contains_key("viendo") && nuevo["viendo"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn el_dibujo_de_undine_va_comprimido_y_solo_por_su_nombre() {
    let b = Banco::nuevo();
    let suya = movil(&b);
    let r = b.suya("GET /undine/quieta", &suya, "").await;
    assert_eq!(r.estado, 200);
    assert!(r.cabeceras.contains("content-encoding: gzip"));
    assert!(r.cabeceras.contains("cache-control: private"));
    for malo in ["otra", "..%2fpeli.mp4", "quieta/x", "", "QUIETA", "a.b"] {
        let r = b.suya(&format!("GET /undine/{malo}"), &suya, "").await;
        assert_eq!(r.estado, 404, "{malo}");
    }
    let manifiesto = b.suya("GET /manifiesto.webmanifest", "", "").await;
    assert_eq!(manifiesto.estado, 200);
    assert!(!manifiesto.texto().contains("Estudio"));
}

/// Lo que dejaba pasar la web de otros programas de torrents: pedir sin haber entrado que el programa se conectara con
/// quien dijera la petición, y señalar un archivo del disco como si fuera una dirección.
#[tokio::test(flavor = "multi_thread")]
async fn por_la_api_qb_no_se_hace_llamar_a_nadie_ni_se_lee_un_archivo_del_mac() {
    let b = Banco::nuevo_api();
    let malo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = malo.local_addr().unwrap().port();
    let anadir = async |galleta: Option<&str>, urls: &str| {
        b.api_pide(
            "POST /api/v2/torrents/add",
            galleta,
            Some("application/x-www-form-urlencoded"),
            Some("Sonarr/4"),
            format!("urls={urls}").as_bytes(),
        )
        .await
        .estado
    };
    let suya = format!("http%3A%2F%2F127.0.0.1%3A{puerto}%2Fa.torrent");
    for galleta in [None, Some("SID="), Some("SID=x"), Some("SID=x; SID=y")] {
        assert_eq!(anadir(galleta, &suya).await, 403, "{galleta:?}");
    }
    let cliente = b.api_entrar("Sonarr/4").await;
    for ruta in [
        "%2Fetc%2Fpasswd",
        "%2FUsers%2Fana%2Fx.torrent",
        "file%3A%2F%2F%2FUsers%2Fana%2Fx.torrent",
        "ftp%3A%2F%2F127.0.0.1%2Fx.torrent",
        "x.torrent",
    ] {
        assert_eq!(anadir(Some(&cliente), ruta).await, 400, "{ruta}");
    }
    assert!(b.api.lock().unwrap().is_empty(), "no se ha añadido nada");
    let llama = tokio::time::timeout(Duration::from_millis(300), malo.accept()).await;
    assert!(llama.is_err(), "ha llamado a quien decía la petición");
}

/// La dirección de Tor de las pruebas.
const FUERA: &str = "abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuvwx.onion";

impl Banco {
    /// Lo que se pide desde fuera, por una conexión que ya ha traído Tor. Con el origen de su propia página.
    async fn de_lejos(&self, que: &str, galleta: &str, cuerpo: &str) -> Dicho {
        self.de_lejos_como(FUERA, &format!("http://{FUERA}"), que, galleta, cuerpo)
            .await
    }

    async fn de_lejos_como(
        &self,
        host: &str,
        origen: &str,
        que: &str,
        galleta: &str,
        cuerpo: &str,
    ) -> Dicho {
        let (mut suya, nuestra) = tokio::io::duplex(64 * 1024);
        let pagina = self.pagina.clone();
        tokio::spawn(async move { pagina.atender_desde_fuera(nuestra).await });
        let origen = if que.starts_with("POST") {
            format!("Origin: {origen}\r\n")
        } else {
            String::new()
        };
        let dice = format!(
            "{que} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{origen}Cookie: {galleta}\r\nContent-Length: {}\r\n\r\n{cuerpo}",
            cuerpo.len()
        );
        // Si no atiende a nadie, ha cerrado antes de que se acabe de escribir.
        let _ = suya.write_all(dice.as_bytes()).await;
        let mut todo = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), suya.read_to_end(&mut todo)).await;
        let Some(fin) = todo.windows(4).position(|v| v == b"\r\n\r\n") else {
            return Dicho {
                estado: CERRADA,
                cabeceras: String::new(),
                tal_cual: String::new(),
                cuerpo: todo,
            };
        };
        let tal_cual = String::from_utf8_lossy(&todo[..fin]).into_owned();
        Dicho {
            estado: tal_cual[9..12].parse().unwrap(),
            cabeceras: tal_cual.to_lowercase(),
            tal_cual,
            cuerpo: todo[fin + 4..].to_vec(),
        }
    }

    /// Empareja un móvil desde fuera, con su sí en el Mac. Da su galleta.
    async fn movil_de_lejos(&self) -> String {
        let enlace = self.pagina.emparejar_desde_fuera().expect("se puede");
        assert!(enlace.url.starts_with(&format!("http://{FUERA}/#c=")));
        assert!(enlace.lector.is_none(), "un lector no entra desde fuera");
        let codigo = enlace.url.split_once('=').unwrap().1;
        let cuerpo = json!({"codigo": codigo}).to_string();
        let r = self.de_lejos("POST /api/entrar", "", &cuerpo).await;
        assert_eq!(r.estado, 200, "{}", r.texto());
        let suya = r
            .tal_cual
            .lines()
            .find_map(|l| {
                l.split_once(": ")
                    .filter(|(c, _)| c.eq_ignore_ascii_case("set-cookie"))
            })
            .expect("una galleta")
            .1
            .to_owned();
        assert!(suya.contains("HttpOnly") && suya.contains("SameSite=Strict"));
        let suya = suya.split(';').next().unwrap().to_owned();
        let espera = self.pagina.mirar().borrow().esperando.clone().unwrap();
        assert!(espera.lejos);
        // Sin el sí del Mac no ve nada.
        assert!(self.de_lejos("GET /api/cambios", &suya, "").await.estado == 401);
        self.pagina.contestar(&espera.id, true);
        suya
    }
}

/// Desde fuera se entra solo con su código, su sí y su llave. La de casa no vale fuera ni la de fuera en casa.
#[tokio::test(flavor = "multi_thread")]
async fn desde_fuera_se_entra_igual_que_en_casa_y_cada_llave_por_su_sitio() {
    let b = Banco::nuevo();
    let en_casa = movil(&b);
    assert_eq!(
        b.de_lejos("GET /", "", "").await.estado,
        CERRADA,
        "aún no se puede"
    );
    assert!(b.pagina.emparejar_desde_fuera().is_none());
    b.pagina.desde_fuera(Some(FUERA.to_owned()));
    assert_eq!(b.de_lejos("GET /", "", "").await.estado, 200);
    assert_eq!(b.de_lejos("GET /api/yo", "", "").await.estado, 401);
    let suya = b.movil_de_lejos().await;
    let yo = b.de_lejos("GET /api/yo", &suya, "").await;
    assert!(
        yo.estado == 200 && yo.texto().contains("\"lejos\":true"),
        "{}",
        yo.texto()
    );
    let (_, llave) = suya.split_once('=').unwrap();
    let (_, la_de_casa) = en_casa.split_once('=').unwrap();
    for (nombre, cual) in [("undaload-lejos", la_de_casa), ("__Host-undaload", llave)] {
        let r = b
            .de_lejos("GET /api/yo", &format!("{nombre}={cual}"), "")
            .await;
        assert_eq!(r.estado, 401, "{nombre}");
    }
    for nombre in ["undaload-lejos", "__Host-undaload"] {
        let r = b
            .suya("GET /api/yo", &format!("{nombre}={llave}"), "")
            .await;
        assert_eq!(r.estado, 401, "{nombre}: en casa");
    }
}

/// Lo que en casa tienen los programas, los lectores y los invitados no sale fuera, y otra web no puede pedir nada.
#[tokio::test(flavor = "multi_thread")]
async fn desde_fuera_no_hay_mas_que_la_pagina() {
    let b = Banco::nuevo_api();
    b.pagina.desde_fuera(Some(FUERA.to_owned()));
    let suya = b.movil_de_lejos().await;
    for que in [
        "GET /api/v2/app/version",
        "POST /api/v2/auth/login",
        "GET /opds",
    ] {
        assert_eq!(b.de_lejos(que, &suya, "").await.estado, 404, "{que}");
    }
    assert_eq!(
        b.de_lejos("POST /api/mudanza", &suya, "{}").await.estado,
        404
    );
    let suyo = format!("http://{FUERA}");
    for (host, origen, da) in [
        ("otra.onion", suyo.as_str(), 421),
        (b.aqui.as_str(), suyo.as_str(), 421),
        (FUERA, "http://otra.onion", 403),
        (FUERA, "https://web.example", 403),
        (FUERA, "null", 403),
    ] {
        let r = b
            .de_lejos_como(host, origen, "POST /api/mi-enlace", &suya, "{}")
            .await;
        assert_eq!(r.estado, da, "{host} {origen}");
    }
    let invitado = b.pagina.invitar(Vec::new()).unwrap().url;
    let codigo = invitado.split_once('=').unwrap().1;
    let cuerpo = json!({"codigo": codigo}).to_string();
    assert_eq!(
        b.de_lejos("POST /api/entrar", "", &cuerpo).await.estado,
        403
    );
    // El código de casa no empareja a nadie desde fuera.
    let de_casa = b.pagina.emparejar().unwrap();
    let codigo = de_casa.url.split_once('=').unwrap().1;
    let cuerpo = json!({"codigo": codigo}).to_string();
    assert_eq!(
        b.de_lejos("POST /api/entrar", "", &cuerpo).await.estado,
        403
    );
}

/// Los navegadores de Tor olvidan las galletas al cerrarse: con su enlace en marcadores vuelve a entrar, hasta que se le
/// quita.
#[tokio::test(flavor = "multi_thread")]
async fn con_su_enlace_vuelve_a_entrar_hasta_que_se_le_quita() {
    let b = Banco::nuevo();
    b.pagina.desde_fuera(Some(FUERA.to_owned()));
    let suya = b.movil_de_lejos().await;
    let r = b.de_lejos("POST /api/mi-enlace", &suya, "{}").await;
    let url: Value = serde_json::from_str(&r.texto()).unwrap();
    let url = url["url"].as_str().unwrap().to_owned();
    let llave = url
        .strip_prefix(&format!("http://{FUERA}/#l="))
        .expect("su enlace");
    let entra = async || {
        let cuerpo = json!({"codigo": llave}).to_string();
        b.de_lejos("POST /api/entrar", "", &cuerpo).await
    };
    let r = entra().await;
    assert!(
        r.estado == 200 && r.texto().contains("dentro"),
        "{}",
        r.texto()
    );
    // En casa ese enlace no abre nada.
    let cuerpo = json!({"codigo": llave}).to_string();
    assert_eq!(b.suya("POST /api/entrar", "", &cuerpo).await.estado, 403);
    let foto = b.pagina.mirar().borrow().clone();
    assert!(foto.moviles.iter().any(|m| m.lejos));
    // Apagado y vuelto a encender sigue emparejado; quitado en el Mac, no.
    b.pagina.desde_fuera(None);
    assert_eq!(entra().await.estado, CERRADA);
    b.pagina.desde_fuera(Some(FUERA.to_owned()));
    assert_eq!(entra().await.estado, 200);
    b.pagina.quitar(&foto.moviles[0].id);
    assert_eq!(entra().await.estado, 403);
    assert_eq!(b.de_lejos("GET /api/yo", &suya, "").await.estado, 401);
}

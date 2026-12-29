//! Lo que se baja con la cuenta de la persona: la clave solo la ve su sitio, y lo que falta se dice.
//! Un servidor hace de sitio y otro, en otro puerto, del almacén al que redirige.

use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use undaload_sources::cuentas::{Clave, Que, Sitio};

use super::pruebas::{dir_temporal, esperar_estado, leer_peticion_http};
use super::*;

const SECRETA: &str = "hf_secreta";
pub(super) const LARGO: usize = 8192;

/// Cómo contesta el sitio a quien no trae la clave buena.
#[derive(Clone, Copy)]
pub(super) struct Negativa {
    /// Sin clave.
    pub sin: &'static str,
    /// Con una que no es [`SECRETA`].
    pub otra: &'static str,
    /// Con la buena; vacío si deja pasar.
    pub buena: &'static str,
}

const PIDE_CUENTA: &str =
    "401 Unauthorized\r\nX-Error-Code: GatedRepo\r\nX-Error-Message: Please log in.";
const PIDE_ACEPTAR: &str = "403 Forbidden\r\nX-Error-Code: GatedRepo\r\nX-Error-Message: Access to model a/b is restricted and you are not in the authorized list.";

pub(super) struct Banco {
    sitio: u16,
    almacen: u16,
    /// Lo que ha llegado a cada uno, con sus cabeceras.
    pub al_sitio: Arc<Mutex<Vec<String>>>,
    pub al_almacen: Arc<Mutex<Vec<String>>>,
    negativa: Arc<Mutex<Negativa>>,
}

impl Banco {
    async fn abrir(negativa: Negativa) -> Self {
        Self::abrir_con(negativa, format!("authorization: bearer {SECRETA}")).await
    }

    /// `buena` es la cabecera que deja pasar, en minúsculas.
    pub(super) async fn abrir_con(negativa: Negativa, buena: String) -> Self {
        let (sitio, almacen) = (
            TcpListener::bind("127.0.0.1:0").await.expect("sitio"),
            TcpListener::bind("127.0.0.1:0").await.expect("almacén"),
        );
        let banco = Self {
            sitio: sitio.local_addr().expect("puerto").port(),
            almacen: almacen.local_addr().expect("puerto").port(),
            al_sitio: Arc::default(),
            al_almacen: Arc::default(),
            negativa: Arc::new(Mutex::new(negativa)),
        };
        let (visto, negativa, destino) = (
            banco.al_sitio.clone(),
            banco.negativa.clone(),
            banco.almacen,
        );
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = sitio.accept().await {
                let peticion = leer_peticion_http(&mut sock).await;
                let llego = peticion.to_ascii_lowercase();
                let n = *bloquear(&negativa);
                let no = if llego.contains(&buena) {
                    n.buena
                } else if llego.contains("authorization:") {
                    n.otra
                } else {
                    n.sin
                };
                bloquear(&visto).push(peticion);
                let cabeza = if no.is_empty() {
                    format!("302 Found\r\nLocation: http://127.0.0.1:{destino}/guardado")
                } else {
                    no.to_owned()
                };
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {cabeza}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        let visto = banco.al_almacen.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = almacen.accept().await {
                let peticion = leer_peticion_http(&mut sock).await;
                let rango = peticion
                    .to_ascii_lowercase()
                    .split("range: bytes=")
                    .nth(1)
                    .and_then(|r| r.lines().next().map(str::to_owned));
                bloquear(&visto).push(peticion);
                let rango_pedido = rango.is_some();
                let (desde, hasta) = rango
                    .and_then(|r| {
                        let (a, b) = r.split_once('-')?;
                        Some((a.parse().ok()?, b.trim().parse().unwrap_or(LARGO - 1)))
                    })
                    .unwrap_or((0, LARGO - 1));
                // A la primera, entero; después, los trozos que pida.
                let cabeza = if rango_pedido {
                    format!("206 Partial Content\r\nContent-Range: bytes {desde}-{hasta}/{LARGO}")
                } else {
                    "200 OK".to_owned()
                };
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {cabeza}\r\nAccept-Ranges: bytes\r\nETag: \"e1\"\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n",
                            hasta + 1 - desde
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.write_all(&vec![b'm'; hasta + 1 - desde]).await;
            }
        });
        banco
    }

    pub(super) fn puerto(&self) -> u16 {
        self.sitio
    }

    /// Lo que dice a quien no trae la clave.
    pub(super) fn contestar(&self, sin: &'static str) {
        bloquear(&self.negativa).sin = sin;
    }

    pub(super) fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/a/b/resolve/main/modelo.gguf",
            self.sitio
        )
    }
}

/// Con la carpeta de estado, la de destino, y las descargas listas para hablar con el banco.
fn preparar(banco: &Banco) -> (PathBuf, PathBuf, Directas) {
    let (estado, destino) = (dir_temporal("cuenta"), dir_temporal("cuenta-dest"));
    // Con partes: cada trozo es otra petición, y ninguna puede llevar la clave al almacén.
    let politica = PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024);
    let d = Directas::con_politica(&estado, politica);
    d.cuentas().ensayar(Sitio::HuggingFace, banco.sitio);
    (estado, destino, d)
}

fn clave(texto: &str) -> Clave {
    Clave::nueva(texto).expect("clave")
}

#[tokio::test(flavor = "multi_thread")]
async fn la_clave_no_llega_al_almacen_ni_al_disco() {
    let banco = Banco::abrir(Negativa {
        sin: PIDE_CUENTA,
        otra: PIDE_CUENTA,
        buena: "",
    })
    .await;
    let (estado, destino, d) = preparar(&banco);
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");

    // Sin cuenta se para diciendo qué falta, sin dar el enlace por perdido.
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let (falta, _) = d.falta_de_cuenta(&id).expect("falta la cuenta");
    assert_eq!(
        (falta.sitio, falta.que),
        (Sitio::HuggingFace, Que::SinCuenta)
    );
    assert!(!d.perdido(&id));
    assert!(bloquear(&banco.al_almacen).is_empty());
    // Al abrir la app otra vez sigue sabiéndose.
    let otra = Directas::nueva_para_pruebas(&estado);
    assert_eq!(otra.falta_de_cuenta(&id).map(|f| f.0), Some(falta));
    drop(otra);

    d.cuentas().poner(Sitio::HuggingFace, clave(SECRETA));
    d.retomar(&id).expect("retomar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read(t.ruta.expect("ruta")).expect("leer"),
        vec![b'm'; LARGO]
    );
    assert!(d.falta_de_cuenta(&id).is_none());

    let al_sitio = bloquear(&banco.al_sitio).clone();
    assert!(al_sitio.iter().any(|p| p.contains(SECRETA)));
    // Nunca en la dirección.
    assert!(
        al_sitio
            .iter()
            .all(|p| !p.lines().next().unwrap_or_default().contains(SECRETA))
    );
    let al_almacen = bloquear(&banco.al_almacen).clone();
    assert!(
        al_almacen.len() > 1,
        "bajó por partes: {}",
        al_almacen.len()
    );
    for peticion in &al_almacen {
        let dice = peticion.to_ascii_lowercase();
        assert!(
            !dice.contains("authorization") && !peticion.contains(SECRETA),
            "{peticion}"
        );
        assert!(dice.contains("user-agent: "), "{peticion}");
    }
    // Pero cada parte se le pide por su sitio: saltar no quita el `Range`.
    let con_rango = |p: &String| p.to_ascii_lowercase().contains("range: bytes=");
    assert!(al_almacen.iter().any(con_rango));
    for entrada in std::fs::read_dir(&estado).expect("estado").flatten() {
        let guardado = std::fs::read(entrada.path()).unwrap_or_default();
        let guardado = String::from_utf8_lossy(&guardado).into_owned();
        assert!(!guardado.contains(SECRETA), "{:?}", entrada.path());
    }
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quien_no_pide_cuenta_no_se_le_ensena_la_clave() {
    let banco = Banco::abrir(Negativa {
        sin: "",
        otra: "",
        buena: "",
    })
    .await;
    let (estado, destino, d) = preparar(&banco);
    d.cuentas().poner(Sitio::HuggingFace, clave(SECRETA));
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let visto = [
        bloquear(&banco.al_sitio).clone(),
        bloquear(&banco.al_almacen).clone(),
    ]
    .concat();
    assert!(visto.iter().all(|p| !p.contains(SECRETA)), "{visto:?}");
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test(flavor = "multi_thread")]
async fn se_distingue_una_clave_caducada_las_condiciones_y_la_busqueda_privada() {
    let banco = Banco::abrir(Negativa {
        sin: PIDE_CUENTA,
        otra: PIDE_CUENTA,
        buena: PIDE_ACEPTAR,
    })
    .await;
    let (estado, destino, d) = preparar(&banco);
    let cuentas = d.cuentas();
    cuentas.poner(Sitio::HuggingFace, clave("hf_vieja"));
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    let que = |d: &Directas| d.falta_de_cuenta(&id).map(|f| f.0.que);
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(que(&d), Some(Que::Caducada));

    cuentas.poner(Sitio::HuggingFace, clave(SECRETA));
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(que(&d), Some(Que::Condiciones));

    // Con la búsqueda privada la clave no sale, y se dice que es por eso.
    let antes = bloquear(&banco.al_sitio).len();
    cuentas.callar(true);
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(que(&d), Some(Que::Callada));
    assert!(
        bloquear(&banco.al_sitio)[antes..]
            .iter()
            .all(|p| !p.contains(SECRETA))
    );

    // Aceptadas en su página, sigue desde donde estaba.
    cuentas.callar(false);
    bloquear(&banco.negativa).buena = "";
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(que(&d), None);
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// A Civitai no se le pide nada sin presentarse, ni para ver si haría falta.
#[tokio::test(flavor = "multi_thread")]
async fn a_civitai_no_le_llega_ninguna_peticion_sin_cuenta() {
    let banco = Banco::abrir(Negativa {
        sin: "",
        otra: PIDE_CUENTA,
        buena: "",
    })
    .await;
    let (estado, destino, d) = preparar(&banco);
    let cuentas = d.cuentas();
    cuentas.ensayar(Sitio::Civitai, banco.sitio);
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let falta = d.falta_de_cuenta(&id).expect("falta la cuenta").0;
    assert_eq!((falta.sitio, falta.que), (Sitio::Civitai, Que::SinCuenta));
    assert!(bloquear(&banco.al_sitio).is_empty());

    cuentas.poner(Sitio::Civitai, clave(SECRETA));
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let con_ella = |p: &String| p.contains(SECRETA);
    assert!(bloquear(&banco.al_sitio).iter().all(con_ella));
    assert!(!bloquear(&banco.al_almacen).iter().any(con_ella));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Lo comprado en itch.io se pide siempre con la cuenta, y la clave no llega al almacén. Detrás de la dirección va
/// qué versión es, que no se le dice a nadie, y otra versión es otra descarga.
#[tokio::test(flavor = "multi_thread")]
async fn lo_comprado_va_con_la_cuenta_y_cada_version_es_otra() {
    let banco = Banco::abrir(Negativa {
        sin: "401 Unauthorized",
        otra: "401 Unauthorized",
        buena: "",
    })
    .await;
    let (estado, destino, d) = preparar(&banco);
    let cuentas = d.cuentas();
    cuentas.ensayar(Sitio::Itch, banco.sitio);
    let url = |version: u8| {
        format!(
            "http://127.0.0.1:{}/uploads/1/download?download_key_id=2#v{version}",
            banco.sitio
        )
    };
    let id = d.agregar(&url(1), Some("a.zip"), destino.clone()).unwrap();
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let (falta, _) = d.falta_de_cuenta(&id).expect("dice qué falta");
    assert_eq!((falta.sitio, falta.que), (Sitio::Itch, Que::SinCuenta));
    assert!(
        bloquear(&banco.al_sitio).is_empty(),
        "sin cuenta no se pregunta"
    );

    cuentas.poner(Sitio::Itch, clave(SECRETA));
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let otra = d
        .agregar(&url(2), Some("a.zip"), destino.join("2"))
        .unwrap();
    assert_ne!(otra, id);
    esperar_estado(&d, &otra, EstadoDescarga::Completada).await;
    let al_sitio = bloquear(&banco.al_sitio).join("\n");
    assert!(al_sitio.contains("download_key_id=2 HTTP/1.1") && !al_sitio.contains("#v"));
    let al_almacen = bloquear(&banco.al_almacen).join("\n").to_ascii_lowercase();
    assert!(!al_almacen.contains("authorization") && !al_almacen.contains(SECRETA));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Si el almacén dice la huella, lo que no la cumple no se da por bueno.
#[tokio::test(flavor = "multi_thread")]
async fn la_huella_que_dice_el_almacen_se_comprueba() {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("almacén");
    let puerto = escucha.local_addr().expect("puerto").port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = escucha.accept().await {
            let peticion = leer_peticion_http(&mut sock).await;
            // El MD5 de «hola», que solo es el de uno de los dos.
            let cuerpo = if peticion.contains("/bien") {
                "hola"
            } else {
                "otro"
            };
            let _ = sock
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nX-Goog-Hash: crc32c=AAAAAA==\r\nX-Goog-Hash: \
                         md5=TRhjIcGn8PNUspfokUqyQA==\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{cuerpo}"
                    )
                    .as_bytes(),
                )
                .await;
        }
    });
    let (estado, destino) = (dir_temporal("huella"), dir_temporal("huella-dest"));
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let url = |cual: &str| format!("http://127.0.0.1:{puerto}/{cual}");
    let id = d
        .agregar(&url("bien"), Some("a.txt"), destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let id = d
        .agregar(&url("mal"), Some("b.txt"), destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert!(!destino.join("b.txt").exists());
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Lo que ha salido hacia cada servidor: quién es y los nombres de las cabeceras.
static PEDIDO: std::sync::Mutex<Vec<(String, Vec<String>)>> = std::sync::Mutex::new(Vec::new());

pub(super) fn anotar(pedido: &reqwest::RequestBuilder) {
    let Some(pedido) = pedido.try_clone().and_then(|p| p.build().ok()) else {
        return;
    };
    let quien = pedido.url().host_str().unwrap_or_default().to_owned();
    let lleva = pedido.headers().keys().map(ToString::to_string).collect();
    bloquear(&PEDIDO).push((quien, lleva));
}

/// Manda a otro servidor: baja entero y, cortado a la mitad, sigue por donde iba.
async fn lo_que_salta_de_servidor_baja_entero_y_se_reanuda(url: &str) {
    use sha2::{Digest as _, Sha256};
    /// Lo pedido se apunta en un solo sitio.
    static DE_UNA_EN_UNA: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _sola = DE_UNA_EN_UNA.lock().await;
    let (estado, destino) = (dir_temporal("saltos"), dir_temporal("saltos-dest"));
    let d = Directas::nueva(&estado);
    bloquear(&PEDIDO).clear();
    let id = d.agregar(url, None, destino.clone()).expect("agregar");
    // Alguno tarda en empezar a darlo.
    let mut entero = None;
    for _ in 0..90 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let todas = d.transferencias();
        let suya = todas.into_iter().find(|t| t.infohash == id).expect("está");
        if suya.estado == EstadoDescarga::Completada {
            entero = Some(std::fs::read(suya.ruta.expect("ruta")).expect("leer"));
            break;
        }
    }
    let entero = entero.unwrap_or_else(|| panic!("{url}: {:?}", d.transferencias()));
    assert!(entero.len() > 10_000, "{url}: {} bytes", entero.len());

    // La primera mitad, cortando la conexión; el resto, desde ahí y solo si es el mismo archivo.
    let mitad = entero.len() / 2;
    let mut cortada = d
        .abrir_respuesta_segura(url, 0, None, None, None)
        .await
        .unwrap_or_else(|_| panic!("{url}: no abre"));
    let dice = |r: &reqwest::Response, cual: &str| {
        let v = r.headers().get(cual)?.to_str().ok()?;
        Some(v.to_owned())
    };
    let (etag, fecha) = (dice(&cortada, "etag"), dice(&cortada, "last-modified"));
    let mut junto = Vec::new();
    while junto.len() < mitad {
        junto.extend_from_slice(&cortada.chunk().await.expect("trozo").expect("queda"));
    }
    drop(cortada);
    junto.truncate(mitad);
    let resto = d
        .abrir_respuesta_segura(url, mitad as u64, None, etag.as_deref(), fecha.as_deref())
        .await
        .unwrap_or_else(|_| panic!("{url}: no sigue"));
    assert_eq!(resto.status().as_u16(), 206, "{url}: ha vuelto a empezar");
    junto.extend_from_slice(&resto.bytes().await.expect("resto"));
    assert_eq!(Sha256::digest(&junto), Sha256::digest(&entero), "{url}");

    let pedido = bloquear(&PEDIDO).clone();
    let primero = pedido[0].0.clone();
    println!("{url}\n   {} bytes, reanudado en {mitad}", entero.len());
    let mut vistos: Vec<_> = pedido
        .iter()
        .map(|(q, l)| format!("{q}: {}", l.join(", ")))
        .collect();
    vistos.sort();
    vistos.dedup();
    println!("   {}", vistos.join("\n   "));
    assert!(pedido.iter().any(|(q, _)| *q != primero), "ya no salta");
    let con_clave = |l: &[String]| l.iter().any(|n| n == "authorization" || n == "cookie");
    assert!(pedido.iter().all(|(_, l)| !con_clave(l)));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// MIT o Unlicense.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_baja_y_sigue_github() {
    lo_que_salta_de_servidor_baja_entero_y_se_reanuda(
        "https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-aarch64-apple-darwin.tar.gz",
    )
    .await;
}

/// MIT.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_baja_y_sigue_hugging_face() {
    lo_que_salta_de_servidor_baja_entero_y_se_reanuda(
        "https://huggingface.co/prajjwal1/bert-tiny/resolve/main/pytorch_model.bin",
    )
    .await;
}

/// Dominio público.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_baja_y_sigue_internet_archive() {
    lo_que_salta_de_servidor_baja_entero_y_se_reanuda(
        "https://archive.org/download/aliceinwonderlan00carriala/aliceinwonderlan00carriala_djvu.txt",
    )
    .await;
}

/// LGPL.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_baja_y_sigue_sourceforge() {
    lo_que_salta_de_servidor_baja_entero_y_se_reanuda(
        "https://downloads.sourceforge.net/project/sevenzip/7-Zip/23.01/7z2301-src.tar.xz",
    )
    .await;
}

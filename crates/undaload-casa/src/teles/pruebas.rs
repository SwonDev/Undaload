//! Una tele de mentira contra el servidor de verdad, sin salir de este Mac.

use std::path::PathBuf;

use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::catalogo::tests::de_muestra;
use super::*;
use crate::Identidad;
use crate::pagina::{Futuro, Libros, Miniatura, Pide, Preparado, Servible, Vista};

/// La Biblioteca de mentira: solo se puede dar el número 1.
struct Falsa {
    vista: watch::Sender<Vista>,
    ruta: PathBuf,
}

impl Mando for Falsa {
    fn vista(&self) -> watch::Receiver<Vista> {
        self.vista.subscribe()
    }

    fn pedir(&self, _: Pide) -> Futuro<Result<Value, String>> {
        Box::pin(async { Err("no".to_owned()) })
    }

    fn archivo(&self, id: i64) -> Futuro<Option<Servible>> {
        let suyo = Servible {
            ruta: self.ruta.clone(),
            nombre: "x.mkv".to_owned(),
        };
        Box::pin(async move { (id == 1).then_some(suyo) })
    }

    fn preparar(&self, _: i64, _: f64) -> Futuro<Result<Preparado, String>> {
        Box::pin(async { Err("no".to_owned()) })
    }

    fn libros(&self, _: String, _: usize, _: usize) -> Futuro<Libros> {
        Box::pin(async { Libros::default() })
    }

    fn libro(&self, _: i64) -> Futuro<Option<Servible>> {
        Box::pin(async { None })
    }

    fn caratula(&self, id: i64) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        Box::pin(async move { (id == 1).then(|| (b"foto".to_vec(), "image/jpeg")) })
    }

    fn miniatura(&self, _: Miniatura, _: bool) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        Box::pin(async { None })
    }

    fn colores(&self) -> String {
        String::new()
    }

    fn estanteria(&self) -> Futuro<Option<Estanteria>> {
        Box::pin(async { Some(de_muestra()) })
    }
}

struct Casa {
    teles: Teles,
    carpeta: PathBuf,
    aqui: String,
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

fn casa(nombre: &str) -> Casa {
    let carpeta =
        std::env::temp_dir().join(format!("undaload-teles-{nombre}-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join("Mi vídeo.mkv");
    std::fs::write(&ruta, b"0123456789").expect("vídeo");
    let mando = Arc::new(Falsa {
        vista: watch::Sender::default(),
        ruta,
    });
    let identidad = Identidad::nueva().expect("identidad");
    // En un grupo que no es el de las teles: nadie de esta casa se entera.
    let grupo = SocketAddrV4::new(Ipv4Addr::new(239, 255, 77, 2), 19_317);
    let teles = Teles::en_el_grupo(
        Opciones {
            mando,
            nombre: "Mac de <prueba>".to_owned(),
            huella: identidad.huella(),
        },
        grupo,
    );
    let red = Red::propia();
    let suya = red.cual().expect("se reconoce").to_owned();
    teles.encender_en(&[red], &[suya]);
    let (ip, puerto) = cogido(&teles.0.marcha).escuchan[0];
    Casa {
        teles,
        carpeta,
        aqui: format!("{ip}:{puerto}"),
    }
}

impl Casa {
    /// La petición de un vídeo o de su portada, como la dan sus direcciones.
    fn de_dentro(&self, orden: &str, cual: &str) -> String {
        format!("{orden} /{}/{cual}", self.teles.0.clave)
    }

    async fn dice(&self, primera: &str, cabeceras: &str, cuerpo: &str) -> String {
        let mut tcp = tokio::net::TcpStream::connect(&self.aqui)
            .await
            .expect("entra");
        let pide = format!(
            "{primera} HTTP/1.1\r\n{cabeceras}Connection: close\r\nContent-Length: {}\r\n\r\n{cuerpo}",
            cuerpo.len()
        );
        tcp.write_all(pide.as_bytes()).await.expect("pide");
        let mut sale = Vec::new();
        tcp.read_to_end(&mut sale).await.expect("contesta");
        String::from_utf8_lossy(&sale).into_owned()
    }

    async fn pide(&self, primera: &str, mas: &str) -> String {
        self.dice(primera, &format!("Host: {}\r\n{mas}", self.aqui), "")
            .await
    }

    async fn accion(&self, donde: &str, accion: &str, datos: &str) -> String {
        let sobre = format!(
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
             <u:{accion} xmlns:u=\"x\">{datos}</u:{accion}></s:Body></s:Envelope>"
        );
        let host = format!("Host: {}\r\n", self.aqui);
        self.dice(&format!("POST /{donde}"), &host, &sobre).await
    }
}

#[tokio::test]
async fn una_tele_entra_mira_busca_y_ve() {
    let c = casa("entra");
    let suyo = c.pide("GET /aparato.xml", "").await;
    assert!(suyo.starts_with("HTTP/1.1 200"), "{suyo}");
    assert!(suyo.contains("Undaload (Mac de &lt;prueba&gt;)"));
    let raiz = c
        .accion("contenido", "Browse", "<ObjectID>0</ObjectID>")
        .await;
    assert!(raiz.contains("<TotalMatches>4</TotalMatches>"), "{raiz}");
    let una = "<ObjectID>peliculas!1</ObjectID><BrowseFlag>BrowseMetadata</BrowseFlag>";
    let una = c.accion("contenido", "Browse", una).await;
    assert!(
        una.contains(&format!("http://{}/{}/ver/1.mkv", c.aqui, c.teles.0.clave)),
        "{una}"
    );
    let busca = "<SearchCriteria>dc:title contains \"arbol\"</SearchCriteria>";
    let hay = c.accion("contenido", "Search", busca).await;
    assert!(hay.contains("<TotalMatches>1</TotalMatches>"), "{hay}");
    let da = c.accion("conexion", "GetProtocolInfo", "").await;
    assert!(da.contains("http-get:*:video/x-matroska:*"), "{da}");

    let ver = c.de_dentro("GET", "ver/1.mkv");
    let trozo = c.pide(&ver, "Range: bytes=2-4\r\n").await;
    assert!(trozo.starts_with("HTTP/1.1 206"), "{trozo}");
    assert!(trozo.ends_with("\r\n\r\n234"), "{trozo}");
    assert!(
        trozo.contains("content-type: video/x-matroska\r\n"),
        "{trozo}"
    );
    assert!(!trozo.contains("Mi v"), "el nombre de su archivo no sale");
    let samsung = "User-Agent: SEC_HHP_[TV] Samsung/1.0\r\n";
    let suyo = c.pide(&ver, samsung).await;
    assert!(suyo.contains("content-type: video/x-mkv\r\n"), "{suyo}");
    let portada = c.de_dentro("GET", "portada/1.jpg");
    assert!(c.pide(&portada, "").await.ends_with("foto"));
}

#[tokio::test]
async fn lo_que_no_se_puede_no_se_da_ni_se_cuela_otra_web() {
    let c = casa("no");
    let tal_cual = str::to_owned;
    for (pide, cuanto) in [
        (c.de_dentro("GET", "ver/2.mkv"), "404"),
        (c.de_dentro("GET", "ver/..%2f..%2fetc%2fpasswd"), "404"),
        (c.de_dentro("GET", "portada/x.jpg"), "404"),
        (c.de_dentro("DELETE", "ver/1.mkv"), "404"),
        // Sin la clave no se sabe ni si está.
        (tal_cual("GET /ver/1.mkv"), "404"),
        (tal_cual("GET /portada/1.jpg"), "404"),
        (tal_cual("GET /otra/ver/1.mkv"), "404"),
        (tal_cual("GET /"), "404"),
        (tal_cual("GET /contenido"), "404"),
        (tal_cual("SUBSCRIBE /avisos/contenido"), "501"),
    ] {
        let dicho = c.pide(&pide, "").await;
        assert!(
            dicho.starts_with(&format!("HTTP/1.1 {cuanto}")),
            "{pide}: {dicho}"
        );
    }
    let ver = c.de_dentro("GET", "ver/1.mkv");
    let otra = c.dice(&ver, "Host: otra.example\r\n", "").await;
    assert!(otra.starts_with("HTTP/1.1 403"), "{otra}");
    for de in ["cross-site", "same-site"] {
        let otra = c.pide(&ver, &format!("Sec-Fetch-Site: {de}\r\n")).await;
        assert!(otra.starts_with("HTTP/1.1 403"), "{otra}");
    }
    let nada = c
        .accion("contenido", "Browse", "<ObjectID>x</ObjectID>")
        .await;
    assert!(nada.contains("<errorCode>701</errorCode>"), "{nada}");
    let nada = c.accion("contenido", "DestroyObject", "").await;
    assert!(nada.contains("<errorCode>401</errorCode>"), "{nada}");
}

#[tokio::test]
async fn solo_se_enciende_en_las_redes_elegidas() {
    let c = casa("redes");
    assert_eq!(c.teles.mirar().borrow().estado, Estado::Encendida);
    let otra = Red::de_muestra("en9", Ipv4Addr::new(192, 168, 7, 7), 24);
    c.teles.encender_en(&[otra], &["este-mac".to_owned()]);
    assert_eq!(c.teles.mirar().borrow().estado, Estado::OtraRed);
    assert!(cogido(&c.teles.0.marcha).escuchan.is_empty());
    c.teles.encender_en(&[], &["este-mac".to_owned()]);
    assert_eq!(c.teles.mirar().borrow().estado, Estado::SinRed);
    // Encendida aquí por primera vez, se apunta esta red.
    c.teles.encender(Vec::new(), true);
    let mut foto = c.teles.mirar();
    let encendida = foto.wait_for(|f| f.estado == Estado::Encendida);
    let encendida = tokio::time::timeout(Duration::from_secs(10), encendida).await;
    assert_eq!(
        encendida.expect("a tiempo").expect("sigue").redes,
        ["este-mac"]
    );
    c.teles.apagar();
    assert_eq!(c.teles.mirar().borrow().estado, Estado::Apagada);
}

#[test]
fn el_numero_no_cambia_y_no_dice_de_que_sale() {
    let huella = Identidad::nueva().expect("identidad").huella();
    let suyo = numero_de(huella);
    assert_eq!(suyo, numero_de(huella));
    let partes: Vec<usize> = suyo.split('-').map(str::len).collect();
    assert_eq!(partes, [8, 4, 4, 4, 12]);
    assert!(!huella.to_string().to_lowercase().contains(&suyo[..8]));
}

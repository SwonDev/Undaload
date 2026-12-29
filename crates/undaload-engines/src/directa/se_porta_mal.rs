//! Servidores que se portan mal, uno por caso: lo que cuentan por ahí las quejas de otros gestores. En todos, lo mismo: o
//! acaba con el archivo bueno, o dice qué pasa; nunca da por bueno uno estropeado ni se queda colgada.
//!
//! El número de cada caso es el suyo en la tabla de donde salen. Con `UNDALOAD_TABLA=ruta` escribe lo que ha pasado.

use std::io::Write as _;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use super::pruebas::{dir_temporal, leer_peticion_http};
use super::*;

/// Lo que se pide, ya leído.
struct Peticion {
    /// Cuántas van con esta, desde 1.
    van: usize,
    ruta: String,
    /// Desde qué byte y hasta cuál, si pide un trozo.
    rango: Option<(usize, Option<usize>)>,
    entera: String,
}

/// Lo que contesta: tal cual, con sus cabeceras. La conexión se cierra detrás.
struct Dice {
    cabeceras: String,
    cuerpo: Vec<u8>,
    /// Se calla sin cerrar.
    cuelga: bool,
}

fn dice(cabeceras: impl Into<String>, cuerpo: impl Into<Vec<u8>>) -> Dice {
    Dice {
        cabeceras: cabeceras.into(),
        cuerpo: cuerpo.into(),
        cuelga: false,
    }
}

/// El archivo bueno.
fn datos() -> Vec<u8> {
    (0..300_000_u32).map(|i| (i * 7 % 251) as u8).collect()
}

/// Otra versión, que mide otra cosa.
fn otros() -> Vec<u8> {
    (0..280_000_u32).map(|i| (i * 11 % 241) as u8).collect()
}

/// Como contesta uno que se porta bien.
fn bien(p: &Peticion, datos: &[u8], ademas: &str) -> Dice {
    let total = datos.len();
    match p.rango {
        Some((a, _)) if a >= total => dice(
            format!(
                "416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0"
            ),
            [],
        ),
        Some((a, b)) => {
            let b = b.unwrap_or(total - 1).min(total - 1);
            dice(
                format!(
                    "206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: {}\r\n{ademas}",
                    b + 1 - a
                ),
                &datos[a..=b],
            )
        }
        None => dice(
            format!("200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\n{ademas}"),
            datos,
        ),
    }
}

/// La primera vez se corta a la mitad: lo siguiente ya es continuar.
fn cortada(p: &Peticion, datos: &[u8], ademas: &str) -> Option<Dice> {
    (p.van == 1).then(|| {
        let mut d = bien(p, datos, ademas);
        d.cuerpo.truncate(datos.len() / 2);
        d
    })
}

async fn servidor(
    contesta: impl Fn(&Peticion) -> Dice + Send + Sync + 'static,
) -> (String, tokio::task::JoinHandle<()>) {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", escucha.local_addr().expect("addr"));
    let contesta = Arc::new(contesta);
    let van = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tarea = tokio::spawn(async move {
        while let Ok((mut toma, _)) = escucha.accept().await {
            let (contesta, van) = (Arc::clone(&contesta), Arc::clone(&van));
            tokio::spawn(async move {
                let entera = leer_peticion_http(&mut toma).await;
                let llana = entera.to_ascii_lowercase();
                let rango = llana.split("range: bytes=").nth(1).and_then(|r| {
                    let (a, b) = r.lines().next()?.split_once('-')?;
                    Some((a.parse().ok()?, b.trim().parse().ok()))
                });
                let p = Peticion {
                    van: van.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1,
                    ruta: entera.split(' ').nth(1).unwrap_or_default().to_owned(),
                    rango,
                    entera,
                };
                let d = contesta(&p);
                let cabeza = format!(
                    "HTTP/1.1 {}\r\nConnection: close\r\n\r\n",
                    d.cabeceras.trim_end()
                );
                let _ = toma.write_all(cabeza.as_bytes()).await;
                let _ = toma.write_all(&d.cuerpo).await;
                let _ = toma.flush().await;
                if d.cuelga {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            });
        }
    });
    (base, tarea)
}

/// En qué ha quedado.
#[derive(Debug)]
enum Queda {
    /// Entera, con estos bytes y este nombre.
    Bien(Vec<u8>, String),
    /// Parada, y esto es lo que dice.
    Parada(String),
}

async fn bajar(url: &str, d: &Directas, destino: &Path) -> Queda {
    let id = d.agregar(url, None, destino.to_owned()).expect("agregar");
    for _ in 0..1_600 {
        let t = d.transferencias().into_iter().find(|t| t.infohash == id);
        let t = t.expect("está en la lista");
        match t.estado {
            EstadoDescarga::Completada => {
                let ruta = t.ruta.expect("ruta");
                let nombre = ruta.file_name().expect("nombre").to_string_lossy();
                return Queda::Bien(std::fs::read(&ruta).expect("leer"), nombre.into_owned());
            }
            EstadoDescarga::Error => return Queda::Parada(d.fallo(&id).expect("motivo")),
            _ => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    panic!("se queda colgada: {:?}", d.transferencias());
}

/// Lo que tiene que pasar.
enum Toca {
    /// Acaba con esos bytes.
    Son(Vec<u8>),
    /// Se para, y lo dice con esas palabras.
    Dice(&'static str),
}

async fn caso(
    numero: u8,
    archivo: &str,
    toca: Toca,
    contesta: impl Fn(&Peticion) -> Dice + Send + Sync + 'static,
) {
    let nombre = format!("mal-{numero}-{}", archivo.replace(['/', '?', '%'], "-"));
    let (estado, destino) = (dir_temporal(&nombre), dir_temporal(&format!("{nombre}-a")));
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let (base, servidor) = servidor(contesta).await;
    let queda = bajar(&format!("{base}/{archivo}"), &d, &destino).await;
    servidor.abort();
    let dicho = match &queda {
        Queda::Bien(b, n) => format!("acaba: {} bytes, «{n}»", b.len()),
        Queda::Parada(motivo) => format!("se para: {motivo}"),
    };
    println!("{numero}\t{dicho}");
    if let Some(tabla) = std::env::var_os("UNDALOAD_TABLA") {
        let tabla = std::fs::File::options()
            .create(true)
            .append(true)
            .open(tabla);
        writeln!(tabla.expect("tabla"), "{numero}\t{dicho}").expect("apuntar");
    }
    match (toca, queda) {
        (Toca::Son(buenos), Queda::Bien(bytes, _)) => {
            assert!(
                bytes == buenos,
                "caso {numero}: da por bueno uno estropeado: {dicho}"
            );
        }
        (Toca::Dice(palabras), Queda::Parada(motivo)) => {
            assert!(motivo.contains(palabras), "caso {numero}: {motivo}");
        }
        (_, queda) => panic!("caso {numero}: {queda:?}"),
    }
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

fn en_gzip(datos: &[u8]) -> Vec<u8> {
    let mut hecho = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    hecho.write_all(datos).expect("comprimir");
    hecho.finish().expect("comprimir")
}

macro_rules! casos {
    ($($prueba:ident: $numero:literal, $archivo:literal, $toca:expr, $contesta:expr;)*) => {$(
        #[tokio::test]
        async fn $prueba() {
            caso($numero, $archivo, $toca, $contesta).await;
        }
    )*};
}

casos! {
    continua_donde_iba: 1, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| bien(p, &datos(), ""))
    };
    no_hace_caso_del_trozo: 2, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| {
            dice(format!("200 OK\r\nContent-Length: {}", datos().len()), datos())
        })
    };
    da_otro_trozo: 3, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| match p.rango {
            // Pide desde el medio y le da desde el principio.
            Some(_) => {
                let n = datos().len();
                let cabeceras = format!("206 Partial Content\r\nContent-Range: bytes 0-{}/{n}\r\nContent-Length: {n}", n - 1);
                dice(cabeceras, datos())
            }
            None => bien(p, &datos(), ""),
        })
    };
    da_menos_de_lo_pedido: 4, "a.bin", Toca::Son(datos()), |p| {
        let n = datos().len();
        cortada(p, &datos(), "ETag: \"v1\"").unwrap_or_else(|| {
            let (a, hasta) = p.rango.unwrap_or((0, None));
            let b = hasta.map_or(n - 1, |b| b.min(n - 1)).min(a + 59_999);
            dice(format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{n}\r\nContent-Length: {}\r\nETag: \"v1\"", b + 1 - a), &datos()[a..=b])
        })
    };
    anuncia_menos_de_lo_que_dice_el_trozo: 5, "a.bin", Toca::Son(datos()), |p| {
        let n = datos().len();
        cortada(p, &datos(), "ETag: \"v1\"").unwrap_or_else(|| {
            let (a, hasta) = p.rango.unwrap_or((0, None));
            let fin = hasta.map_or(n - 1, |b| b.min(n - 1));
            let b = (a + 60_000).min(fin + 1);
            dice(format!("206 Partial Content\r\nContent-Range: bytes {a}-{fin}/{n}\r\nContent-Length: {}\r\nETag: \"v1\"", b - a), &datos()[a..b])
        })
    };
    anuncia_mas_de_lo_que_da: 6, "a.bin", Toca::Dice("servidor corta la descarga"), |p| {
        let mut d = bien(p, &datos(), "");
        d.cabeceras = d.cabeceras.replace(&format!("Content-Length: {}", d.cuerpo.len()), &format!("Content-Length: {}", d.cuerpo.len() + 5_000));
        d.cabeceras = d.cabeceras.replace("Accept-Ranges: bytes\r\n", "");
        d
    };
    se_corta_a_cada_rato: 7, "a.bin", Toca::Son(datos()), |p| {
        let mut d = bien(p, &datos(), "ETag: \"v1\"");
        d.cuerpo.truncate(120_000);
        d
    };
    manda_de_mas_tras_el_trozo: 8, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| {
            let mut d = bien(p, &datos(), "");
            if p.van == 2 {
                // Sin decir cuánto manda, y le sobran cien.
                d.cabeceras = d.cabeceras.lines().filter(|l| !l.starts_with("Content-Length")).collect::<Vec<_>>().join("\r\n");
                d.cuerpo.extend([0; 100]);
            }
            d
        })
    };
    mide_otra_cosa_al_seguir: 9, "a.bin", Toca::Dice("ahora lleva a otro archivo"), |p| {
        cortada(p, &datos(), "ETag: \"v1\"").unwrap_or_else(|| bien(p, &otros(), "ETag: \"v2\""))
    };
    ya_estaba_entera_y_dice_416: 10, "a.bin", Toca::Son(datos()), |p| {
        if p.van == 1 {
            // Sin decir cuánto mide: se corta justo al final y no consta que haya acabado.
            let mut d = dice("200 OK\r\nAccept-Ranges: bytes\r\nTransfer-Encoding: chunked", []);
            d.cuerpo = [format!("{:x}\r\n", datos().len()).into_bytes(), datos(), b"\r\n".to_vec()].concat();
            return d;
        }
        bien(p, &datos(), "")
    };
    dice_416_con_lo_que_aun_falta: 11, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| match p.rango {
            Some(_) => dice(format!("416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0", datos().len()), []),
            None => bien(p, &datos(), ""),
        })
    };
    cada_maquina_dice_otra_etiqueta: 13, "a.bin", Toca::Son(datos()), |p| {
        let suya = format!("ETag: \"nodo-{}\"", p.van);
        cortada(p, &datos(), &suya).unwrap_or_else(|| bien(p, &datos(), &suya))
    };
    con_etiqueta_debil_cambia_por_el_camino: 14, "a.bin", Toca::Son(misma_medida()), |p| {
        cortada(p, &datos(), "ETag: W/\"v1\"").unwrap_or_else(|| bien(p, &misma_medida(), "ETag: W/\"v2\""))
    };
    la_fecha_vuelve_atras: 15, "a.bin", Toca::Son(misma_medida()), |p| {
        cortada(p, &datos(), "Last-Modified: Mon, 05 Jan 2026 10:00:00 GMT").unwrap_or_else(|| {
            bien(p, &misma_medida(), "Last-Modified: Thu, 01 Jan 2026 10:00:00 GMT")
        })
    };
    lo_manda_comprimido_sin_pedirlo: 16, "a.bin", Toca::Son(datos()), |p| {
        bien(p, &en_gzip(&datos()), "Content-Encoding: gzip")
    };
    comprimido_y_cortado: 17, "a.bin", Toca::Son(datos()), |p| {
        let gz = en_gzip(&datos());
        let suya = "Content-Encoding: gzip\r\nETag: \"v1\"";
        cortada(p, &gz, suya).unwrap_or_else(|| bien(p, &gz, suya))
    };
    un_gz_se_queda_como_es: 18, "a.tar.gz", Toca::Son(en_gzip(&datos())), |p| {
        let gz = en_gzip(&datos());
        cortada(p, &gz, "Content-Encoding: x-gzip").unwrap_or_else(|| bien(p, &gz, "Content-Encoding: x-gzip"))
    };
    lo_da_en_varios_trozos_juntos: 19, "a.bin", Toca::Son(datos()), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| match p.rango {
            Some((a, _)) => {
                let n = datos().len();
                let cuerpo = [format!("--xx\r\nContent-Range: bytes {a}-{}/{n}\r\n\r\n", n - 1).into_bytes(), datos()[a..].to_vec(), b"\r\n--xx--\r\n".to_vec()].concat();
                dice(format!("206 Partial Content\r\nContent-Type: multipart/byteranges; boundary=xx\r\nContent-Length: {}", cuerpo.len()), cuerpo)
            }
            None => bien(p, &datos(), ""),
        })
    };
    al_mandar_a_otra_direccion_pierde_el_trozo: 22, "a.bin", Toca::Son(datos()), |p| {
        if p.ruta == "/a.bin" {
            return dice("302 Found\r\nLocation: /b.bin\r\nContent-Length: 0", []);
        }
        // A la segunda ya es continuar, y contesta con todo.
        let todo = || dice(format!("200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}", datos().len()), datos());
        if p.van == 2 {
            let mut d = todo();
            d.cuerpo.truncate(100_000);
            return d;
        }
        todo()
    };
    da_una_pagina_de_error_con_un_200: 35, "a.zip", Toca::Dice("página"), |_| {
        let pagina = "<html><body>Esto no va</body></html>";
        dice(format!("200 OK\r\nContent-Type: text/html\r\nContent-Length: {}", pagina.len()), pagina)
    };
    pide_entrar_con_un_200: 36, "a.zip", Toca::Dice("página"), |p| {
        cortada(p, &datos(), "").unwrap_or_else(|| {
            let pagina = "<html><form action=/login><input type=password></form></html>";
            dice(format!("200 OK\r\nContent-Type: text/html\r\nContent-Length: {}", pagina.len()), pagina)
        })
    };
    comprimido_y_roto: 116, "a.bin", Toca::Dice("dañado"), |p| {
        let mut gz = en_gzip(&datos());
        let medio = gz.len() / 2;
        gz[medio..medio + 40].fill(0xff);
        bien(p, &gz, "Content-Encoding: gzip")
    };
    dice_que_va_comprimido_y_no: 118, "a.bin", Toca::Son(datos()), |p| {
        // Lo que llega es el archivo, con todos sus bytes: rechazarlo sería perder uno bueno por una etiqueta de más.
        bien(p, &datos(), "Content-Encoding: gzip")
    };
    de_una_forma_que_no_se_abre: 117, "a.bin", Toca::Dice("no abre"), |p| {
        bien(p, &datos(), "Content-Encoding: br")
    };
}

/// Otra versión que mide lo mismo: por el tamaño no se nota.
fn misma_medida() -> Vec<u8> {
    datos().iter().map(|b| b ^ 0x5a).collect()
}

/// A quien se le pide el archivo se le dice que no lo comprima.
#[tokio::test]
async fn se_pide_sin_comprimir() {
    let (dicho, oido) = std::sync::mpsc::channel();
    let dicho = Mutex::new(dicho);
    caso(16, "b.bin", Toca::Son(datos()), move |p| {
        let _ = bloquear(&dicho).send(p.entera.to_ascii_lowercase());
        bien(p, &datos(), "")
    })
    .await;
    let entera = oido.recv().expect("una petición");
    assert!(entera.contains("accept-encoding: identity"), "{entera}");
}

/// Uno que se calla a mitad sin cerrar no la deja colgada: pasado el plazo se sigue por donde iba.
#[tokio::test]
async fn si_se_calla_a_mitad_se_sigue() {
    caso(7, "c.bin", Toca::Son(datos()), |p| {
        let mut d = cortada(p, &datos(), "").unwrap_or_else(|| bien(p, &datos(), ""));
        d.cuelga = p.van == 1;
        d
    })
    .await;
}

/// Los casos 26 a 34: el nombre que dice el servidor, y el que se guarda.
#[test]
fn el_nombre_que_dice_el_servidor() {
    for (numero, cabecera, queda) in [
        (26, "attachment; filename*=UTF-8''caf%C3%A9.txt", "café.txt"),
        (
            26,
            "attachment; filename*=iso-8859-1'es'caf%E9.txt",
            "café.txt",
        ),
        (26, "attachment; filename=\"café.txt\"", "café.txt"),
        (
            27,
            "attachment; filename=\"bien.txt\"; filename*=UTF-8''%ZZ%FF.txt",
            "bien.txt",
        ),
        (28, "attachment; filename=\"\"", ""),
        (28, "attachment; filename=", ""),
        (29, "attachment; filename=\"../../etc/passwd\"", "passwd"),
        (
            29,
            "attachment; filename*=UTF-8''..%2F..%2Fetc%2Fpasswd",
            "passwd",
        ),
        (
            30,
            "attachment; filename=\"C:\\\\Windows\\\\x.exe\"",
            "x.exe",
        ),
        (30, "attachment; filename=\"C:\\Windows\\x.exe\"", "x.exe"),
        (32, "attachment; filename=\"uno; dos.txt\"", "uno; dos.txt"),
        (
            32,
            "attachment; filename=\"dijo \\\"hola\\\".txt\"; size=3",
            "dijo hola.txt",
        ),
        (34, "attachment; filename=\"a.pdf\"; filename*=", "a.pdf"),
        (34, "attachment; filename=a.pdf;", "a.pdf"),
        (34, "ATTACHMENT; FileName = \"a.pdf\"", "a.pdf"),
    ] {
        let leido = rutas::nombre_desde_content_disposition(cabecera);
        let queda = Some(queda).filter(|q| !q.is_empty());
        assert_eq!(
            leido.map(|n| sanear_nombre(&n)).as_deref(),
            queda,
            "caso {numero}: {cabecera}"
        );
    }
}

/// El nombre con tildes sin codificar, como llega de verdad por la red.
#[tokio::test]
async fn el_nombre_con_tildes_sin_codificar_llega_entero() {
    let (estado, destino) = (dir_temporal("tildes"), dir_temporal("tildes-a"));
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let suya = "Content-Disposition: attachment; filename=\"canción; en vivo.bin\"";
    let (base, servidor) = servidor(move |p| bien(p, &datos(), suya)).await;
    match bajar(&format!("{base}/x"), &d, &destino).await {
        Queda::Bien(_, nombre) => assert_eq!(nombre, "canción; en vivo.bin"),
        otra @ Queda::Parada(_) => panic!("{otra:?}"),
    }
    servidor.abort();
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

//! Ver por donde se quiera, con vídeos hechos aquí, una web de mentira y el ffmpeg de verdad leyendo de la emisora. De
//! cada caso dice cuánto tarda y qué fotograma sale.

use std::sync::atomic::AtomicUsize;

use tokio::process::Command as Orden;

use super::*;

/// Lo que dura cada vídeo.
const DURA: f64 = 24.0;
/// Lo que se da a un salto.
const PLAZO: Duration = Duration::from_secs(2);

pub(in crate::video) struct Pide {
    camino: String,
    rango: Option<String>,
    cabeceras: String,
}

impl Pide {
    pub(in crate::video) fn lleva(&self, cabecera: &str) -> bool {
        let cabecera = cabecera.to_ascii_lowercase();
        self.cabeceras.lines().any(|l| l == cabecera)
    }
}

pub(in crate::video) struct Contesta {
    estado: u16,
    pub(in crate::video) cabeceras: String,
    cuerpo: Vec<u8>,
}

pub(in crate::video) fn no(estado: u16) -> Contesta {
    Contesta {
        estado,
        cabeceras: String::new(),
        cuerpo: Vec::new(),
    }
}

pub(in crate::video) fn con_cuerpo(estado: u16, datos: &[u8]) -> Contesta {
    Contesta {
        cuerpo: datos.to_vec(),
        ..no(estado)
    }
}

fn lleva_a(donde: &str) -> Contesta {
    Contesta {
        cabeceras: format!("Location: {donde}\r\n"),
        ..no(302)
    }
}

fn entero(datos: &[u8]) -> Contesta {
    Contesta {
        cuerpo: datos.to_vec(),
        ..no(200)
    }
}

pub(in crate::video) fn por_trozos(datos: &[u8], p: &Pide) -> Contesta {
    let total = datos.len() as u64;
    let Some(rango) = &p.rango else {
        return entero(datos);
    };
    match crate::emision::parsear_rango(rango, total) {
        Some((desde, hasta)) => Contesta {
            estado: 206,
            cabeceras: format!("Content-Range: bytes {desde}-{}/{total}\r\n", hasta - 1),
            cuerpo: datos[desde as usize..hasta as usize].to_vec(),
        },
        None => Contesta {
            cabeceras: format!("Content-Range: bytes */{total}\r\n"),
            ..no(416)
        },
    }
}

/// Una web a diez milisegundos. Cuenta lo que ha dado.
pub(in crate::video) struct Casa {
    pub(in crate::video) donde: String,
    pub(in crate::video) peticiones: Arc<AtomicUsize>,
    bytes: Arc<AtomicUsize>,
}

impl Casa {
    pub(in crate::video) fn nueva(da: impl Fn(&Pide) -> Contesta + Send + Sync + 'static) -> Self {
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let donde = format!("http://{}", escucha.local_addr().expect("dirección"));
        let (peticiones, bytes) = (Arc::<AtomicUsize>::default(), Arc::<AtomicUsize>::default());
        let (da, cuenta, pesa) = (Arc::new(da), peticiones.clone(), bytes.clone());
        std::thread::spawn(move || {
            for conexion in escucha.incoming() {
                let Ok(mut c) = conexion else { return };
                let (da, cuenta, pesa) = (da.clone(), cuenta.clone(), pesa.clone());
                std::thread::spawn(move || {
                    let (mut leido, mut trozo) = (Vec::new(), [0; 4096]);
                    while !leido.windows(4).any(|v| v == b"\r\n\r\n") {
                        match c.read(&mut trozo) {
                            Ok(n) if n > 0 => leido.extend_from_slice(&trozo[..n]),
                            _ => return,
                        }
                    }
                    let texto = String::from_utf8_lossy(&leido).into_owned();
                    let cabeceras = texto.to_ascii_lowercase();
                    let rango = cabeceras.lines().find_map(|l| l.strip_prefix("range: "));
                    let pide = Pide {
                        camino: texto.split(' ').nth(1).unwrap_or_default().to_owned(),
                        rango: rango.map(str::to_owned),
                        cabeceras: cabeceras.clone(),
                    };
                    std::thread::sleep(Duration::from_millis(10));
                    let r = da(&pide);
                    cuenta.fetch_add(1, Ordering::SeqCst);
                    let cabecera = format!(
                        "HTTP/1.1 {} X\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        r.estado,
                        r.cabeceras,
                        r.cuerpo.len()
                    );
                    let _ = c.write_all(cabecera.as_bytes());
                    // Solo cuenta lo que se llega a leer.
                    for parte in r.cuerpo.chunks(64 * 1024) {
                        if c.write_all(parte).is_err() {
                            return;
                        }
                        pesa.fetch_add(parte.len(), Ordering::SeqCst);
                    }
                });
            }
        });
        Self {
            donde,
            peticiones,
            bytes,
        }
    }

    /// Da archivos de una carpeta, por trozos.
    fn de(carpeta: &Path) -> Self {
        let carpeta = carpeta.to_path_buf();
        Self::nueva(move |p| {
            let camino = p.camino.split('?').next().unwrap_or_default();
            match std::fs::read(carpeta.join(camino.trim_start_matches('/'))) {
                Ok(datos) => por_trozos(&datos, p),
                Err(_) => no(404),
            }
        })
    }
}

struct Taller {
    banco: Banco,
    videos: Videos,
    herramientas: HerramientasVideo,
    ffmpeg: PathBuf,
    dentro: PathBuf,
    fallan: Vec<String>,
}

impl Taller {
    async fn nuevo(ffmpeg: PathBuf) -> Self {
        let banco = Banco::nuevo("saltos");
        let dentro = banco.dir.join("hechos");
        for carpeta in ["", "ts", "fmp4", "uno", "aparte"] {
            std::fs::create_dir_all(dentro.join(carpeta)).expect("carpeta");
        }
        let videos = banco.videos();
        let herramientas = videos.preparar().await.expect("programas");
        let yo = Self {
            banco,
            videos,
            herramientas,
            ffmpeg,
            dentro,
            fallan: Vec::new(),
        };
        let imagen = format!("testsrc2=size=640x360:rate=25:duration={DURA}");
        let sonido = format!("sine=frequency=440:duration={DURA}");
        let x264 =
            "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 50 -keyint_min 50 -sc_threshold 0";
        let hls = "-f hls -hls_time 2 -hls_playlist_type vod";
        for que in [
            format!("{x264} -c:a aac -movflags +faststart a.mp4"),
            format!("{x264} -c:a aac b.mp4"),
            format!("{x264} -c:a aac -movflags +frag_keyframe+empty_moov+default_base_moof+dash f.mp4"),
            "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 250 -keyint_min 250 -sc_threshold 0 -c:a aac -movflags +faststart g.mp4".to_owned(),
            format!("{x264} -an -movflags +faststart i.mp4"),
            "-vn -c:a aac -movflags +faststart s.m4a".to_owned(),
            format!("{x264} -c:a aac {hls} ts/v.m3u8"),
            format!("{x264} -c:a aac {hls} -hls_segment_type fmp4 fmp4/v.m3u8"),
            format!("{x264} -c:a aac {hls} -hls_flags single_file uno/v.m3u8"),
            format!("{x264} -an {hls} aparte/i.m3u8"),
            format!("-vn -c:a aac {hls} aparte/s.m3u8"),
            format!("{x264} -c:a aac -f mpegts t.ts"),
        ] {
            let mut orden = Orden::new(&yo.ffmpeg);
            orden.current_dir(&yo.dentro).args(["-nostdin", "-v", "error", "-y"]);
            orden.args(["-f", "lavfi", "-i", &imagen, "-f", "lavfi", "-i", &sonido]);
            orden.args(que.split(' '));
            let hecho = orden.output().await.expect("ffmpeg");
            assert!(hecho.status.success(), "{que}: {}", String::from_utf8_lossy(&hecho.stderr));
        }
        yo
    }

    fn leer(&self, nombre: &str) -> Vec<u8> {
        std::fs::read(self.dentro.join(nombre)).expect("está hecho")
    }

    /// Lo que se vería de esa ficha, si se puede ver por donde se quiera.
    async fn directa(&self, ficha: &Value) -> Option<super::super::lejos::Directa> {
        self.banco.dira(ficha);
        let mut ficha = ficha.clone();
        self.videos
            .por_donde_se_quiera(
                &self.herramientas,
                &mut ficha,
                "http://127.0.0.1:9/ver/1",
                None,
            )
            .await
            .expect("se admite")
    }

    /// Qué segundo sale al ir a uno, y lo que tarda. `corre`, lo que lleva de más el reloj de ese envase.
    async fn salta(
        &self,
        r: &Reproduce,
        a: f64,
        corre: f64,
    ) -> std::result::Result<Duration, String> {
        let antes = Instant::now();
        let mut orden = Orden::new(&self.ffmpeg);
        orden.args(["-nostdin", "-v", "error", "-ss", &a.to_string()]);
        orden.args(["-i", r.emision.url(), "-map", "0:v:0", "-frames:v", "1"]);
        orden.args(["-copyts", "-f", "framecrc", "-"]);
        let sale = tokio::time::timeout(Duration::from_secs(20), orden.output()).await;
        let sale = sale
            .map_err(|_| "no contesta".to_owned())?
            .map_err(|e| e.to_string())?;
        let tarda = antes.elapsed();
        let texto = String::from_utf8_lossy(&sale.stdout).into_owned();
        let linea = texto.lines().find(|l| !l.starts_with('#'));
        let sale_en = linea
            .and_then(|l| l.split(',').nth(2)?.trim().parse::<f64>().ok())
            .map(|cuadro| cuadro / 25.0 - corre)
            .ok_or_else(|| format!("sin imagen: {}", String::from_utf8_lossy(&sale.stderr)))?;
        if (sale_en - a).abs() > 0.09 {
            return Err(format!("al ir a {a} sale {sale_en:.2}"));
        }
        if tarda > PLAZO {
            return Err(format!("tarda {tarda:?}"));
        }
        Ok(tarda)
    }

    /// Lo que dice el envase que dura.
    async fn dura(&self, r: &Reproduce) -> Option<f64> {
        let mut orden = Orden::new(&self.ffmpeg);
        orden.args(["-nostdin", "-hide_banner", "-i", r.emision.url()]);
        let sale = orden.output().await.ok()?;
        let texto = String::from_utf8_lossy(&sale.stderr).into_owned();
        let reloj = texto
            .split("Duration: ")
            .nth(1)?
            .split(',')
            .next()?
            .to_owned();
        let mut partes = reloj.split(':').map(|p| p.parse::<f64>().ok());
        Some(partes.next()?? * 3_600.0 + partes.next()?? * 60.0 + partes.next()??)
    }

    fn cuenta(&mut self, n: &str, que: &str, fue: std::result::Result<String, String>) {
        let (como, dicho) = match fue {
            Ok(dicho) => ("cumple", dicho),
            Err(dicho) => ("no cumple", dicho),
        };
        println!("CASO\t{n}\t{que}\t{como}\t{dicho}");
        if como != "cumple" {
            self.fallan.push(format!("{n} {que}"));
        }
    }

    /// Va al principio, cerca del final, a la mitad y hacia atrás.
    async fn cuatro_saltos(&mut self, n: &str, que: &str, r: &Reproduce, corre: f64) {
        let mut peor = Duration::ZERO;
        let mut fue = Ok(());
        for a in [0.0, 19.2, 12.0, 3.0, 23.0] {
            match self.salta(r, a, corre).await {
                Ok(tarda) => peor = peor.max(tarda),
                Err(e) => {
                    fue = Err(e);
                    break;
                }
            }
        }
        self.cuenta(
            n,
            que,
            fue.map(|()| format!("cinco saltos, el peor en {} ms", peor.as_millis())),
        );
    }
}

fn si(vale: bool, dicho: impl Into<String>) -> std::result::Result<String, String> {
    if vale {
        Ok(dicho.into())
    } else {
        Err(dicho.into())
    }
}

fn ficha(url: &str, ext: &str, protocolo: &str) -> Value {
    json!({
        "title": "Paseo", "duration": DURA, "format_id": "1", "ext": ext, "protocol": protocolo, "url": url,
        "formats": [{"format_id": "1"}],
    })
}

async fn reproduce(d: &super::super::lejos::Directa) -> Reproduce {
    Reproduce::nuevo(&d.imagen).await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "con el ffmpeg de verdad: UNDALOAD_FFMPEG"]
async fn los_casos_de_ver_sin_descargar() {
    let ffmpeg = std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG");
    let mut t = Taller::nuevo(ffmpeg.into()).await;
    let casa = Casa::de(&t.dentro);
    let en = |c: &str| format!("{}/{c}", casa.donde);

    // --- Un archivo.
    for (n, nombre, ext) in [
        ("9 11", "a.mp4", "mp4"),
        ("12", "b.mp4", "mp4"),
        ("15 39", "f.mp4", "mp4"),
        ("17 18", "g.mp4", "mp4"),
    ] {
        let d = t
            .directa(&ficha(&en(nombre), ext, "https"))
            .await
            .expect(nombre);
        let r = reproduce(&d).await;
        t.cuatro_saltos(n, nombre, &r, 0.0).await;
        let dura = t.dura(&r).await;
        let vale = dura.is_some_and(|d| (d - DURA).abs() < 0.1);
        t.cuenta(
            if nombre == "b.mp4" { "42" } else { "16 41" },
            nombre,
            si(vale, format!("dura {dura:?}")),
        );
    }
    // Un salto no trae el archivo entero, y mucho menos dos veces.
    let grande = {
        let mut datos = t.leer("a.mp4");
        // Un relleno al final, que cualquier MP4 admite: 40 MB que nadie tiene que pedir.
        let relleno = 40_000_000_u32;
        datos.extend(relleno.to_be_bytes());
        datos.extend(b"free");
        datos.resize(datos.len() + relleno as usize - 8, 0);
        datos
    };
    let total = grande.len();
    let lejos = Casa::nueva(move |p| por_trozos(&grande, p));
    let d = t
        .directa(&ficha(&lejos.donde, "mp4", "https"))
        .await
        .expect("grande");
    let r = reproduce(&d).await;
    let fue = t.salta(&r, 19.2, 0.0).await;
    let pesa = lejos.bytes.load(Ordering::SeqCst);
    t.cuenta(
        "12",
        "lo que se trae para un salto",
        match fue {
            Ok(_) => si(
                pesa < total,
                format!("{} de {} KB", pesa / 1000, total / 1000),
            ),
            Err(e) => Err(e),
        },
    );

    // --- Lo que contesta la emisora a los rangos del reproductor.
    let datos = t.leer("a.mp4");
    let d = t
        .directa(&ficha(&en("a.mp4"), "mp4", "https"))
        .await
        .expect("vale");
    let r = reproduce(&d).await;
    let n = datos.len();
    let web = reqwest::Client::new();
    for (caso, rango, espera) in [
        ("2", "bytes=0-1023".to_owned(), 0..1024),
        ("3", "bytes=-1024".to_owned(), n - 1024..n),
        ("4", format!("bytes={}-{}", n - 1024, n - 1), n - 1024..n),
    ] {
        let dado = web
            .get(r.emision.url())
            .header("Range", &rango)
            .send()
            .await
            .expect("contesta");
        let estado = dado.status().as_u16();
        let cuerpo = dado.bytes().await.unwrap_or_default();
        t.cuenta(
            caso,
            &rango,
            si(
                estado == 206 && cuerpo[..] == datos[espera],
                format!("{estado}, {} bytes", cuerpo.len()),
            ),
        );
    }
    let fuera = web
        .get(r.emision.url())
        .header("Range", format!("bytes={n}-"))
        .send()
        .await;
    let estado = fuera.expect("contesta").status().as_u16();
    t.cuenta(
        "5",
        "más allá del final",
        si(estado == 416, format!("{estado}")),
    );

    // --- Sin rangos, con el índice roto, y con un archivo que cambia.
    for (caso, nombre) in [("6 1", "a.mp4"), ("13 43", "b.mp4")] {
        let datos = t.leer(nombre);
        let corrido = Casa::nueva(move |_| entero(&datos));
        let d = t.directa(&ficha(&corrido.donde, "mp4", "https")).await;
        t.cuenta(
            caso,
            "sin rangos",
            si(d.is_none(), "va por el camino de siempre, con su duración"),
        );
    }
    let mut roto = t.leer("b.mp4");
    let indice = roto.windows(4).rposition(|v| v == b"moov");
    roto[indice.expect("lo lleva") + 4..].fill(0);
    let rota = Casa::nueva(move |p| por_trozos(&roto, p));
    let d = t
        .directa(&ficha(&rota.donde, "mp4", "https"))
        .await
        .expect("se deja pedir");
    let r = reproduce(&d).await;
    let antes = Instant::now();
    let fue = t.salta(&r, 12.0, 0.0).await;
    t.cuenta(
        "19",
        "índice roto",
        si(
            fue.is_err() && antes.elapsed() < Duration::from_secs(5),
            format!("lo dice en {:?}", antes.elapsed()),
        ),
    );
    let (uno, otro) = (
        t.leer("a.mp4"),
        t.leer("a.mp4")
            .into_iter()
            .map(|b| b ^ 1)
            .collect::<Vec<_>>(),
    );
    let cambiado = Arc::new(AtomicBool::new(false));
    let ya = cambiado.clone();
    let cambia = Casa::nueva(move |p| {
        let (datos, etiqueta) = if ya.load(Ordering::SeqCst) {
            (&otro, "dos")
        } else {
            (&uno, "uno")
        };
        let mut r = por_trozos(datos, p);
        r.cabeceras.push_str(&format!("ETag: \"{etiqueta}\"\r\n"));
        r
    });
    let d = t
        .directa(&ficha(&cambia.donde, "mp4", "https"))
        .await
        .expect("vale");
    let r = reproduce(&d).await;
    t.salta(&r, 3.0, 0.0).await.expect("antes de cambiar");
    t.cuenta("7", "misma etiqueta", Ok("se sigue leyendo".to_owned()));
    cambiado.store(true, Ordering::SeqCst);
    let pedido = web
        .get(r.emision.url())
        .header("Range", "bytes=0-")
        .send()
        .await;
    // Lo ya leído es de la versión de antes y vale; lo que falta, no: o sale entera la de antes, o se corta.
    let era = t.leer("a.mp4");
    let mezcla = match pedido {
        Ok(mut dado) => {
            let mut hay = Vec::new();
            while let Ok(Some(parte)) = dado.chunk().await {
                hay.extend_from_slice(&parte);
            }
            !era.starts_with(&hay)
        }
        Err(_) => false,
    };
    t.cuenta(
        "8",
        "cambia el archivo",
        si(
            !mezcla,
            if mezcla {
                "mezcla el nuevo con el viejo"
            } else {
                "se corta en vez de mezclar"
            },
        ),
    );

    // --- Imagen y sonido aparte.
    let mut aparte = ficha("x", "mp4", "https");
    aparte["requested_formats"] = json!([
        {"ext": "mp4", "protocol": "https", "url": en("i.mp4")},
        {"ext": "m4a", "protocol": "https", "url": en("s.m4a")},
    ]);
    let d = t.directa(&aparte).await.expect("los dos");
    let r = reproduce(&d).await;
    t.cuatro_saltos("14", "imagen aparte", &r, 0.0).await;
    let s = Reproduce::nuevo(d.sonido.as_ref().expect("aparte")).await;
    let dura = t.dura(&s).await;
    t.cuenta(
        "14",
        "sonido aparte",
        si(
            dura.is_some_and(|d| (d - DURA).abs() < 0.2),
            format!("dura {dura:?}"),
        ),
    );

    // --- Listas. En MPEG-TS el reloj empieza en 1,4 segundos y un cuadro doble.
    const TS: f64 = 1.48;
    for (caso, lista, corre) in [
        ("21 44 26", "ts/v.m3u8", TS),
        ("22", "fmp4/v.m3u8", 0.0),
        ("23", "uno/v.m3u8", TS),
    ] {
        let mut f = ficha(&en(lista), "mp4", "m3u8_native");
        f["duration"] = Value::Null;
        let d = t.directa(&f).await.expect(lista);
        t.cuenta(
            "44",
            lista,
            si(
                d.dura.is_some_and(|d| (d - DURA).abs() < 0.1),
                format!("dura {:?}", d.dura),
            ),
        );
        let r = reproduce(&d).await;
        t.cuatro_saltos(caso, lista, &r, corre).await;
        for a in [7.96, 8.0, 8.04] {
            let fue = t.salta(&r, a, corre).await;
            t.cuenta(
                "26",
                &format!("{lista} a {a}"),
                fue.map(|t| format!("{} ms", t.as_millis())),
            );
        }
    }
    std::fs::write(
        t.dentro.join("aparte/m.m3u8"),
        "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"es\",DEFAULT=YES,URI=\"s.m3u8\"\n\
         #EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,AUDIO=\"a\"\ni.m3u8\n",
    )
    .expect("maestra");
    let suelta = Manifiesto::leer(&en("aparte/m.m3u8")).expect("es una lista");
    let d = t
        .videos
        .lista_por_donde_se_quiera(&suelta)
        .await
        .expect("está entera");
    let r = reproduce(&d).await;
    t.cuatro_saltos("24", "lista con el sonido en otra", &r, TS)
        .await;
    let s = Reproduce::nuevo(d.sonido.as_ref().expect("aparte")).await;
    let dura = t.dura(&s).await;
    t.cuenta(
        "24",
        "su sonido",
        si(
            dura.is_some_and(|d| (d - DURA).abs() < 0.3),
            format!("dura {dura:?}"),
        ),
    );
    let viva = String::from_utf8(t.leer("ts/v.m3u8"))
        .expect("texto")
        .replace("#EXT-X-ENDLIST", "");
    std::fs::write(t.dentro.join("ts/viva.m3u8"), viva).expect("viva");
    let viva = t
        .directa(&ficha(&en("ts/viva.m3u8"), "mp4", "m3u8_native"))
        .await;
    t.cuenta(
        "27 28 29 45",
        "una emisión en marcha",
        si(viva.is_none(), "la sigue ffmpeg, como siempre"),
    );

    // --- DASH, con los trozos que da yt-dlp.
    let lista = String::from_utf8(t.leer("fmp4/v.m3u8")).expect("texto");
    let mut trozos = vec![json!({"path": "init.mp4"})];
    let mut dura = 2.0;
    for linea in lista.lines() {
        if let Some(d) = linea.strip_prefix("#EXTINF:") {
            dura = d.trim_end_matches(',').parse().expect("segundos");
        } else if !linea.starts_with('#') {
            trozos.push(json!({"path": linea, "duration": dura}));
        }
    }
    let mut dash = ficha(&en("fmp4/v.mpd"), "mp4", "http_dash_segments");
    dash["fragment_base_url"] = en("fmp4/").into();
    dash["fragments"] = trozos.into();
    let d = t.directa(&dash).await.expect("se escribe como lista");
    let r = reproduce(&d).await;
    t.cuatro_saltos("31 34 46", "DASH", &r, 0.0).await;

    // --- Cabeceras, galletas y saltos a otro sitio.
    let datos = t.leer("a.mp4");
    let otra = Casa::nueva(move |p| {
        if p.cabeceras.contains("cookie:") {
            no(400)
        } else {
            por_trozos(&datos, p)
        }
    });
    let destino = otra.donde.replace("127.0.0.1", "localhost");
    let exige = Casa::nueva(move |p| {
        let vale = p.lleva("User-Agent: FixturePlayer/1")
            && p.lleva("Referer: http://127.0.0.1/test")
            && p.lleva("Cookie: fixture=ok");
        if vale { lleva_a(&destino) } else { no(400) }
    });
    let mut f = ficha(&exige.donde, "mp4", "https");
    f["http_headers"] =
        json!({"User-Agent": "FixturePlayer/1", "Referer": "http://127.0.0.1/test"});
    f["cookies"] = "fixture=ok; Domain=127.0.0.1; Path=/".into();
    match t.directa(&f).await {
        Some(d) => {
            let r = reproduce(&d).await;
            t.cuatro_saltos(
                "20 51 52 53 54 55 59",
                "cabeceras y salto a otro servidor",
                &r,
                0.0,
            )
            .await;
        }
        None => t.cuenta(
            "20 51 52 53 54 55 59",
            "cabeceras y salto a otro servidor",
            Err("no llega".to_owned()),
        ),
    }

    // --- Direcciones que caducan.
    let datos = t.leer("a.mp4");
    let caduca = Arc::new(AtomicBool::new(false));
    let ya = caduca.clone();
    let firma = Casa::nueva(move |p| {
        if p.camino.ends_with("clave=1") && ya.load(Ordering::SeqCst) {
            no(403)
        } else {
            por_trozos(&datos, p)
        }
    });
    let d = t
        .directa(&ficha(
            &format!("{}/v?clave=1", firma.donde),
            "mp4",
            "https",
        ))
        .await
        .expect("vale");
    let r = reproduce(&d).await;
    let fue = t.salta(&r, 12.0, 0.0).await;
    t.cuenta(
        "56",
        "antes de caducar",
        fue.map(|t| format!("{} ms", t.as_millis())),
    );
    t.banco.dira(&ficha(
        &format!("{}/v?clave=2", firma.donde),
        "mp4",
        "https",
    ));
    caduca.store(true, Ordering::SeqCst);
    let fue = t.salta(&r, 19.2, 0.0).await;
    t.cuenta(
        "37 38 57 58",
        "después de caducar",
        fue.map(|t| format!("con otra dirección, {} ms", t.as_millis())),
    );
    for estado in [403, 404, 410, 416, 500] {
        let datos = t.leer("a.mp4");
        let mal = Arc::new(AtomicBool::new(false));
        let ya = mal.clone();
        let falla = Casa::nueva(move |p| {
            if ya.load(Ordering::SeqCst) {
                no(estado)
            } else {
                por_trozos(&datos, p)
            }
        });
        let d = t
            .directa(&ficha(&falla.donde, "mp4", "https"))
            .await
            .expect("vale");
        let r = reproduce(&d).await;
        mal.store(true, Ordering::SeqCst);
        let (antes, habia) = (Instant::now(), falla.peticiones.load(Ordering::SeqCst));
        let dado = web
            .get(r.emision.url())
            .header("Range", "bytes=90000-90999")
            .send()
            .await;
        let nada = match dado {
            Ok(dado) => dado.bytes().await.map_or(true, |b| b.is_empty()),
            Err(_) => true,
        };
        let mas = falla.peticiones.load(Ordering::SeqCst) - habia;
        let dicho = format!(
            "se rinde en {:.1} s con {mas} peticiones",
            antes.elapsed().as_secs_f64()
        );
        t.cuenta(
            "36 40 60",
            &format!("{estado} para siempre"),
            si(nada && mas <= 8, dicho),
        );
    }

    // --- Lo que se enseña al pasar por la barra: otra dirección de lo mismo.
    let d = t
        .directa(&ficha(&en("g.mp4"), "mp4", "https"))
        .await
        .expect("vale");
    let r = reproduce(&d).await;
    let muestra = Reproduce {
        emisor: r.emisor.clone(),
        emision: r.emision.muestra().expect("otra"),
    };
    for a in [0.0, 12.0, 17.0, 23.9] {
        let fue = t.salta(&muestra, a, 0.0).await;
        t.cuenta(
            "67 68 70",
            &format!("imagen de {a}"),
            fue.map(|t| format!("{} ms", t.as_millis())),
        );
    }

    // --- Otros envases. Sin índice, ffmpeg cae cerca y no justo, también con uno del disco: vale el segundo.
    let d = t
        .directa(&ficha(&en("t.ts"), "ts", "https"))
        .await
        .expect("vale");
    let r = reproduce(&d).await;
    let fue = match t.salta(&r, 19.2, TS).await {
        Err(e) if e.starts_with("al ir a 19.2 sale") => {
            let sale = e.rsplit(' ').next().and_then(|s| s.parse::<f64>().ok());
            si(sale.is_some_and(|s| (s - 19.2).abs() <= 1.0), e)
        }
        otro => otro.map(|t| format!("{} ms", t.as_millis())),
    };
    t.cuenta("48", "MPEG-TS suelto", fue);

    println!("FALLAN {}: {:?}", t.fallan.len(), t.fallan);
    assert!(t.fallan.is_empty());
}

/// Con vídeos de Internet y los programas de verdad: lo que tarda la primera imagen y cada salto.
/// `UNDALOAD_PUBLICACIONES`, sus páginas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala los programas y ve publicaciones de Internet. UNDALOAD_FFMPEG y UNDALOAD_PUBLICACIONES"]
async fn en_vivo_se_salta_por_publicaciones() {
    let ffmpeg = std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG");
    let dir = std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(
        || std::env::temp_dir().join(format!("undaload saltos {}", std::process::id())),
        PathBuf::from,
    );
    let componentes = GestorComponentes::nuevo(dir.join("datos"));
    let videos = Videos::nuevo(&dir.join("video"), componentes, None);
    videos.preparar().await.expect("programas");
    // El segundo que se pide y si sale imagen, leyendo como lo haría el reproductor.
    let imagen = async |url: &str, a: f64| {
        let antes = Instant::now();
        let mut orden = Orden::new(&ffmpeg);
        orden.args([
            "-nostdin",
            "-v",
            "error",
            "-ss",
            &format!("{a:.1}"),
            "-i",
            url,
        ]);
        orden.args(["-map", "0:v:0", "-frames:v", "1", "-f", "framecrc", "-"]);
        let sale = tokio::time::timeout(Duration::from_secs(60), orden.output()).await;
        let hay = sale.is_ok_and(|s| {
            s.is_ok_and(|s| {
                String::from_utf8_lossy(&s.stdout)
                    .lines()
                    .any(|l| !l.starts_with('#'))
            })
        });
        (hay, antes.elapsed().as_secs_f64())
    };
    let dadas = std::env::var("UNDALOAD_PUBLICACIONES").unwrap_or_default();
    for pagina in dadas.split_whitespace() {
        let servidor = pagina.split('/').nth(2).unwrap_or_default();
        let antes = Instant::now();
        let visto = match videos.ver(pagina).await {
            Ok(visto) => visto,
            Err(e) => {
                println!("VIVO\t{servidor}\tFALLO {e}");
                continue;
            }
        };
        let listo = antes.elapsed().as_secs_f64();
        let Some((suya, sonido)) = visto.servida() else {
            println!(
                "VIVO\t{servidor}\tva llegando de corrido, en {listo:.1} s, dura {:?}",
                visto.dura()
            );
            continue;
        };
        let r = Reproduce::nuevo(suya).await;
        let (_, primera) = imagen(r.emision.url(), 0.0).await;
        println!(
            "VIVO\t{servidor}\tlista {}, sonido aparte {}, dura {:?}, leída en {listo:.1} s, primera imagen a los {:.1} s",
            visto.es_lista(),
            sonido.is_some(),
            visto.dura(),
            listo + primera
        );
        // Con el vídeo ya abierto, un salto es esto: pedir desde otro sitio, leer medio mega y dejarlo a medias.
        if let Servida::Archivo(suyo, _) = suya {
            let web = reqwest::Client::new();
            let mut tardan = Vec::new();
            // Lo que deja pasar una persona entre salto y salto, en milésimas.
            let entre = std::env::var("UNDALOAD_ENTRE").ok();
            let entre = Duration::from_millis(entre.and_then(|e| e.parse().ok()).unwrap_or(0));
            for k in [
                50, 25, 90, 10, 70, 35, 95, 5, 60, 15, 80, 40, 99, 20, 55, 30,
            ] {
                tokio::time::sleep(entre).await;
                let desde = suyo.mide() / 100 * k;
                let antes = Instant::now();
                let pide = web.get(r.emision.url());
                let pide = pide.header("Range", format!("bytes={desde}-")).send().await;
                let mut leido = 0;
                if let Ok(mut dado) = pide {
                    while leido < 500_000 {
                        match dado.chunk().await {
                            Ok(Some(parte)) => leido += parte.len(),
                            _ => break,
                        }
                    }
                }
                let entero = leido >= 500_000 || k == 99;
                tardan.push(if entero {
                    antes.elapsed().as_secs_f64()
                } else {
                    -1.0
                });
            }
            let mal = tardan.iter().filter(|t| **t < 0.0).count();
            tardan.sort_by(f64::total_cmp);
            println!(
                "VIVO\t{servidor}\t16 saltos con él abierto: mediana {:.2} s, el peor {:.2} s, pasan de 2 s {}, fallan {mal}",
                tardan[8],
                tardan[15],
                tardan.iter().filter(|t| **t > 2.0).count()
            );
        }
        let dura = visto.dura().unwrap_or(60.0);
        for parte in [0.5, 0.25, 0.9, 0.1] {
            let (hay, tarda) = imagen(r.emision.url(), dura * parte).await;
            println!(
                "VIVO\t{servidor}\tabrirlo por el {:.0} %: {tarda:.2} s, sale imagen {hay}",
                parte * 100.0
            );
        }
    }
}

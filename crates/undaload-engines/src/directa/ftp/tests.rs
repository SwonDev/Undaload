use super::*;
use crate::directa::pruebas::{dir_temporal, esperar_estado};
use std::sync::atomic::AtomicUsize;
use tokio::net::TcpListener;

/// Un servidor FTP de este Mac con un solo archivo. Apunta cada orden que recibe.
struct Servidor {
    puerto: u16,
    ordenes: Arc<Mutex<Vec<String>>>,
    /// Bytes que manda antes de cortar; cero es que no corta.
    corta: Arc<AtomicUsize>,
    fecha: Arc<Mutex<String>>,
}

/// Cómo contesta.
#[derive(Clone, Copy, PartialEq)]
enum Como {
    Moderno,
    /// Sin `EPSV`, y en `PASV` da una dirección que no es la suya.
    Mentiroso,
    ConClave,
    /// Deja entrar y no admite que se descargue.
    SinDescargas,
    /// De los de antes: la lista, solo como la de `ls`.
    SinMlsd,
}

fn datos(largo: usize) -> Vec<u8> {
    (0..largo).map(|i| (i % 251) as u8).collect()
}

impl Servidor {
    async fn nuevo(cuerpo: Vec<u8>, como: Como) -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("escucha");
        let suyo = Self {
            puerto: escucha.local_addr().expect("puerto").port(),
            ordenes: Arc::default(),
            corta: Arc::default(),
            fecha: Arc::new(Mutex::new("20261201120000".to_owned())),
        };
        let (ordenes, corta, fecha) =
            (suyo.ordenes.clone(), suyo.corta.clone(), suyo.fecha.clone());
        let cuerpo = Arc::new(cuerpo);
        tokio::spawn(async move {
            while let Ok((cliente, _)) = escucha.accept().await {
                let (ordenes, corta, fecha, cuerpo) = (
                    ordenes.clone(),
                    corta.clone(),
                    fecha.clone(),
                    cuerpo.clone(),
                );
                tokio::spawn(async move {
                    let mut c = BufReader::new(cliente);
                    let _ = c
                        .get_mut()
                        .write_all(b"220-Hola\r\n221 todavia no\r\n220 listo\r\n")
                        .await;
                    let (mut por, mut desde) = (None::<TcpListener>, 0_usize);
                    loop {
                        let mut linea = String::new();
                        if c.read_line(&mut linea).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let linea = linea.trim_end().to_owned();
                        ordenes.lock().expect("órdenes").push(linea.clone());
                        let (que, resto) = linea.split_once(' ').unwrap_or((&linea, ""));
                        let abre = || async {
                            let l = TcpListener::bind("127.0.0.1:0").await.expect("datos");
                            let p = l.local_addr().expect("puerto").port();
                            (l, p)
                        };
                        let dice = match que {
                            "USER" => "331 clave".to_owned(),
                            "PASS" if como == Como::ConClave && resto != "se creta" => {
                                "530 no".to_owned()
                            }
                            "PASS" => "230 dentro".to_owned(),
                            "TYPE" => "200 vale".to_owned(),
                            "SIZE" if resto == "/pub/un archivo.bin" => {
                                format!("213 {}", cuerpo.len())
                            }
                            "MDTM" if resto == "/pub/un archivo.bin" => {
                                format!("213 {}", fecha.lock().expect("fecha"))
                            }
                            "EPSV" if como != Como::Mentiroso => {
                                let (l, p) = abre().await;
                                por = Some(l);
                                format!("229 Modo (|||{p}|)")
                            }
                            "PASV" => {
                                let (l, p) = abre().await;
                                por = Some(l);
                                format!("227 Modo (10,0,0,1,{},{})", p / 256, p % 256)
                            }
                            "REST" => {
                                desde = resto.parse().unwrap_or(0);
                                "350 desde ahí".to_owned()
                            }
                            "MLSD" if como == Como::SinMlsd => "500 no la conozco".to_owned(),
                            "MLSD" | "LIST" if resto == "/pub/" => {
                                let _ = c.get_mut().write_all(b"150 va\r\n").await;
                                let (mut d, _) =
                                    por.take().expect("datos").accept().await.expect("viene");
                                let lista = if que == "MLSD" {
                                    "type=cdir; .\r\ntype=dir;modify=20240101; M\u{fa}sica\r\ntype=file;size=12; un archivo.bin\r\ntype=file;size=1; ../fuera.bin\r\n"
                                } else {
                                    "total 3\r\ndrwxr-xr-x 2 ftp ftp 4096 Jan 01 2024 M\u{fa}sica\r\n-rw-r--r-- 1 ftp ftp 12 Jan 01 10:00 un archivo.bin\r\nlrwxrwxrwx 1 ftp ftp 4 Jan 01 10:00 lejos -> /etc\r\n"
                                };
                                let _ = d.write_all(lista.as_bytes()).await;
                                let _ = d.shutdown().await;
                                "226 entera".to_owned()
                            }
                            "RETR" if como == Como::SinDescargas => {
                                "502 orden no admitida".to_owned()
                            }
                            "RETR" if resto == "/pub/un archivo.bin" => {
                                let _ = c.get_mut().write_all(b"150 va\r\n").await;
                                let (mut d, _) =
                                    por.take().expect("datos").accept().await.expect("viene");
                                let tope = corta.swap(0, Ordering::SeqCst);
                                let hasta = if tope > 0 { tope } else { cuerpo.len() };
                                let _ = d.write_all(&cuerpo[desde..hasta]).await;
                                let _ = d.shutdown().await;
                                desde = 0;
                                if tope > 0 {
                                    return;
                                }
                                "226 entero".to_owned()
                            }
                            _ => "550 no está".to_owned(),
                        };
                        let _ = c
                            .get_mut()
                            .write_all(format!("{dice}\r\n").as_bytes())
                            .await;
                    }
                });
            }
        });
        suyo
    }

    fn url(&self, quien: &str) -> String {
        format!(
            "ftp://{quien}127.0.0.1:{}/pub/un%20archivo.bin",
            self.puerto
        )
    }

    fn ha_pedido(&self, orden: &str) -> bool {
        self.ordenes
            .lock()
            .expect("órdenes")
            .iter()
            .any(|o| o.starts_with(orden))
    }
}

#[test]
fn la_direccion_se_lee_y_no_cuela_otra_orden() {
    let d = Destino::leer("ftp://ana:cl%40ve@ejemplo.org/pub/a%20b.iso").expect("vale");
    assert_eq!((d.usuario.as_str(), d.clave.as_str()), ("ana", "cl@ve"));
    assert_eq!((d.ruta.as_str(), d.puerto), ("/pub/a b.iso", 21));
    assert_eq!(d.nombre().as_deref(), Some("a b.iso"));
    for malo in [
        "ftp://ejemplo.org/a%0d%0aDELE%20b",
        "ftp://ana%0aX:1@ejemplo.org/a",
        "ftp://ejemplo.org/pub/",
    ] {
        assert!(Destino::leer(malo).is_err(), "{malo}");
    }
    // Una carpeta tampoco: «MLSD /pub/../privado/» enseñaría otra.
    assert!(Destino::de("ftp://ejemplo.org/pub/%2e%2e%2fprivado/").is_err());
    assert!(Destino::de("ftp://ejemplo.org/pub/a%20b/").is_ok());
}

#[test]
fn del_servidor_solo_se_usa_el_puerto() {
    assert_eq!(puerto_de_epsv("229 Entering (|||6446|)"), Some(6446));
    assert_eq!(puerto_de_pasv("227 Modo (192,168,1,1,19,137)"), Some(5001));
    assert_eq!(puerto_de_pasv("227 Modo 192,168,1,1,19,137"), Some(5001));
    for malo in [
        "227",
        "227 (1,2,3)",
        "227 (1,2,3,4,999,1)",
        "227 (1,2,3,4,0,0)",
    ] {
        assert_eq!(puerto_de_pasv(malo), None, "{malo}");
    }
    assert_eq!(puerto_de_epsv("229 (|||0|)"), None);
}

#[tokio::test]
async fn se_baja_de_uno_moderno_y_de_uno_que_miente_sobre_su_direccion() {
    for como in [Como::Moderno, Como::Mentiroso] {
        let cuerpo = datos(700_000);
        let s = Servidor::nuevo(cuerpo.clone(), como).await;
        let destino = dir_temporal("ftp");
        let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-estado"));
        let url = s.url("");
        assert!(
            d.agregar(&url, None, destino.clone()).is_err(),
            "sin permiso, no"
        );
        let d = d.en_claro(true);
        assert_eq!(
            d.mirar_archivo(&url).await.expect("se mira"),
            Sondeo::Archivo(Archivo {
                nombre: Some("un archivo.bin".into()),
                tamano: Some(700_000),
            })
        );
        let id = d.agregar(&url, None, destino.clone()).expect("alta");
        esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(destino.join("un archivo.bin")).expect("está");
        assert!(bajado == cuerpo);
        let _ = std::fs::remove_dir_all(destino);
    }
}

/// Por un proxy van las dos conexiones, la de las órdenes y la de los datos.
#[tokio::test]
async fn por_un_proxy_van_las_ordenes_y_los_datos() {
    use crate::pruebas::proxy::{DeMentira, por};
    let cuerpo = datos(300_000);
    let s = Servidor::nuevo(cuerpo.clone(), Como::Moderno).await;
    let control = s.puerto;
    let proxy = DeMentira::abrir(0, move |a| {
        let puerto = if a.port() == 21 { control } else { a.port() };
        Some(SocketAddr::from(([127, 0, 0, 1], puerto)))
    })
    .await;
    let por = por(proxy.puerto);
    let destino = dir_temporal("ftp-proxy");
    let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-proxy-estado")).en_claro(true);
    d.con_interfaz(Some(por.clone()));
    let id = d
        .agregar(
            "ftp://203.0.113.5/pub/un%20archivo.bin",
            None,
            destino.clone(),
        )
        .expect("alta");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(destino.join("un archivo.bin")).expect("está") == cuerpo);
    let pedidos = proxy.pedidos();
    assert!(pedidos.iter().any(|p| p == "203.0.113.5:21"));
    assert!(
        pedidos
            .iter()
            .any(|p| p.starts_with("203.0.113.5:") && !p.ends_with(":21"))
    );
    undaload_sources::net::proxy::quitar(&por);
    let _ = std::fs::remove_dir_all(destino);
}

/// Se corta a la mitad y sigue desde ahí. Si entretanto ha cambiado, empieza de nuevo.
#[tokio::test]
async fn tras_un_corte_sigue_por_donde_iba_si_es_el_mismo() {
    for cambia in [false, true] {
        let cuerpo = datos(600_000);
        let s = Servidor::nuevo(cuerpo.clone(), Como::Moderno).await;
        s.corta.store(250_000, Ordering::SeqCst);
        let destino = dir_temporal("ftp-corte");
        let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-corte-estado")).en_claro(true);
        let id = d
            .agregar(&s.url(""), Some("corte.bin"), destino.clone())
            .expect("alta");
        if cambia {
            while !s.ha_pedido("RETR") {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            *s.fecha.lock().expect("fecha") = "20270101000000".to_owned();
        }
        esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        assert_eq!(s.ha_pedido("REST 250000"), !cambia, "cambia: {cambia}");
        assert!(std::fs::read(destino.join("corte.bin")).expect("está") == cuerpo);
        let _ = std::fs::remove_dir_all(destino);
    }
}

#[tokio::test]
async fn dice_que_pide_contrasena_y_vale_la_del_enlace() {
    let s = Servidor::nuevo(datos(10), Como::ConClave).await;
    let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-clave")).en_claro(true);
    let no = d.mirar_archivo(&s.url("")).await.expect_err("pide clave");
    assert!(no.to_string().contains("usuario y contraseña"), "{no}");
    d.mirar_archivo(&s.url("ana:se%20creta@"))
        .await
        .expect("entra");
}

#[tokio::test]
async fn lo_que_no_esta_se_dice() {
    let s = Servidor::nuevo(datos(10), Como::Moderno).await;
    let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-falta")).en_claro(true);
    let url = format!("ftp://127.0.0.1:{}/otro.bin", s.puerto);
    let no = d.mirar_archivo(&url).await.expect_err("no está");
    assert!(no.to_string().contains("no está en el servidor"), "{no}");
}

/// Un 502 de FTP es que no lo admite: decía «No hay conexión ahora mismo» y se volvía a intentar solo.
#[tokio::test]
async fn lo_que_el_servidor_no_admite_no_es_falta_de_red() {
    let s = Servidor::nuevo(datos(10), Como::SinDescargas).await;
    let destino = dir_temporal("ftp-no-admite");
    let d = Directas::nueva_para_pruebas(&dir_temporal("ftp-no-admite-estado")).en_claro(true);
    let id = d.agregar(&s.url(""), None, destino.clone()).expect("alta");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let motivo = d.fallo(&id).expect("motivo");
    assert!(motivo.contains("no ha aceptado la descarga"), "{motivo}");
    let causa = CausaFallo::clasificar_texto(&motivo, None);
    assert!(!causa.es_reintentable_solo(), "{causa:?}");
    let _ = std::fs::remove_dir_all(destino);
}

/// Con las reglas de verdad: ni sin permiso ni a este Mac, aunque se haya dado.
#[tokio::test]
async fn en_produccion_solo_con_permiso_y_solo_fuera() {
    let d = Directas::nueva(&dir_temporal("claro-prod"));
    let carpeta = dir_temporal("claro-prod-dest");
    for url in ["http://ejemplo.org/a.zip", "ftp://ejemplo.org/a.zip"] {
        let no = d
            .agregar(url, None, carpeta.clone())
            .expect_err("sin permiso");
        assert!(no.to_string().contains("no cifra"), "{no}");
        assert!(d.politica_para(url) == d.inner.politica);
        assert!(validar_y_parsear_url(url, d.en_claro(true).politica_para(url)).is_ok());
    }
    for url in [
        "http://127.0.0.1/a.zip",
        "ftp://192.168.1.1/a.zip",
        "http://router.local/a.zip",
        "ftp://[::1]/a",
    ] {
        let con = d.en_claro(true);
        assert!(con.agregar(url, None, carpeta.clone()).is_err(), "{url}");
    }
    assert!(d.transferencias().is_empty());
}

#[tokio::test]
async fn se_ve_lo_que_hay_en_una_carpeta() {
    for como in [Como::Moderno, Como::SinMlsd, Como::Mentiroso] {
        let servidor = Servidor::nuevo(datos(10), como).await;
        let carpeta = dir_temporal("ftp-lista");
        let d = Directas::con_politica(&carpeta, PoliticaRed::PRUEBAS_LOCAL).en_claro(true);
        let url = format!("ftp://127.0.0.1:{}/pub/", servidor.puerto);
        let hay = d.listar_ftp(&url).await.expect("la enseña");
        let cosa = |nombre: &str, carpeta, tamano| EnFtp {
            nombre: nombre.to_owned(),
            carpeta,
            tamano,
        };
        assert_eq!(
            hay,
            [
                cosa("Música", true, None),
                cosa("un archivo.bin", false, Some(12))
            ]
        );
    }
}

#[tokio::test]
async fn el_que_pide_clave_se_dice_y_con_la_suya_entra() {
    let servidor = Servidor::nuevo(datos(10), Como::ConClave).await;
    let carpeta = dir_temporal("ftp-clave");
    let d = Directas::con_politica(&carpeta, PoliticaRed::PRUEBAS_LOCAL).en_claro(true);
    let origen = format!("ftp://127.0.0.1:{}", servidor.puerto);
    let url = format!("{origen}/pub/");
    assert_eq!(d.listar_ftp(&url).await, Err(SinLista::PideUsuario));
    let suya = Credencial::nueva("ana", "se creta").expect("vale");
    d.accesos().poner(&origen, suya);
    assert_eq!(d.listar_ftp(&url).await.map(|h| h.len()), Ok(2));
}

/// Sin que la persona haya escrito esa dirección, a su red no se va; con ella, a ese puerto y a ninguno más.
#[tokio::test]
async fn a_la_casa_solo_se_va_a_donde_ha_dicho_la_persona() {
    let servidor = Servidor::nuevo(datos(10), Como::Moderno).await;
    let otro = Servidor::nuevo(datos(10), Como::Moderno).await;
    let carpeta = dir_temporal("ftp-casa");
    let d = Directas::con_politica(&carpeta, PoliticaRed::PRODUCCION);
    let origen = |s: &Servidor| format!("ftp://127.0.0.1:{}", s.puerto);
    let ver = |s: &Servidor| format!("{}/pub/", origen(s));
    assert!(d.listar_ftp(&ver(&servidor)).await.is_err());
    // Dicho como si fuera de Internet, tampoco: está en la red de casa.
    d.accesos().poner_servidor(&origen(&servidor), false);
    assert!(d.listar_ftp(&ver(&servidor)).await.is_err());
    d.accesos().poner_servidor(&origen(&servidor), true);
    assert_eq!(d.listar_ftp(&ver(&servidor)).await.map(|h| h.len()), Ok(2));
    assert!(d.listar_ftp(&ver(&otro)).await.is_err());
    assert!(otro.ordenes.lock().expect("órdenes").is_empty());
    d.accesos().quitar_servidor(&origen(&servidor));
    assert!(d.listar_ftp(&ver(&servidor)).await.is_err());
}

#[test]
fn una_lista_de_windows_tambien_se_lee() {
    let c = de_list("01-02-24  10:00AM       <DIR>          Mis cosas").expect("carpeta");
    assert!(c.carpeta && c.nombre == "Mis cosas");
    let a = de_list("01-02-24  10:00AM            1234 un mapa.pdf").expect("archivo");
    assert_eq!((a.tamano, &*a.nombre), (Some(1_234), "un mapa.pdf"));
    for no in ["", "total 3", "-rw", "hola que tal"] {
        assert_eq!(de_list(no), None, "{no}");
    }
}

/// Uno que cifra, con el certificado que se ha hecho él. `sin_cifrar` contesta que no sabe.
async fn que_cifra(
    carpeta: &Path,
    cuerpo: Vec<u8>,
    sin_cifrar: bool,
) -> (u16, Arc<Mutex<Vec<String>>>) {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("escucha");
    let puerto = escucha.local_addr().expect("puerto").port();
    let (config, _) = crate::pruebas::tls::certificado(carpeta, "IP:127.0.0.1");
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let ordenes: Arc<Mutex<Vec<String>>> = Arc::default();
    let suyas = ordenes.clone();
    tokio::spawn(async move {
        while let Ok((mut claro, _)) = escucha.accept().await {
            let (tls, suyas, cuerpo) = (tls.clone(), suyas.clone(), cuerpo.clone());
            tokio::spawn(async move {
                let _ = claro.write_all(b"220 listo\r\n").await;
                let mut primera = Vec::new();
                while !primera.ends_with(b"\r\n") {
                    let Ok(b) = claro.read_u8().await else { return };
                    primera.push(b);
                }
                let primera = String::from_utf8_lossy(&primera).trim_end().to_owned();
                suyas
                    .lock()
                    .expect("órdenes")
                    .push(format!("claro {primera}"));
                if sin_cifrar {
                    let _ = claro.write_all(b"502 no\r\n").await;
                    return;
                }
                let _ = claro.write_all(b"234 vale\r\n").await;
                let Ok(c) = tls.accept(claro).await else {
                    return;
                };
                let mut c = BufReader::new(c);
                let mut por = None::<TcpListener>;
                loop {
                    let mut linea = String::new();
                    if c.read_line(&mut linea).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let linea = linea.trim_end().to_owned();
                    suyas.lock().expect("órdenes").push(linea.clone());
                    let dice = match linea.split(' ').next().unwrap_or_default() {
                        "USER" => "331 clave".to_owned(),
                        "PASS" => "230 dentro".to_owned(),
                        "SIZE" => format!("213 {}", cuerpo.len()),
                        "MDTM" => "213 20261201120000".to_owned(),
                        "EPSV" => {
                            let l = TcpListener::bind("127.0.0.1:0").await.expect("datos");
                            let p = l.local_addr().expect("puerto").port();
                            por = Some(l);
                            format!("229 Modo (|||{p}|)")
                        }
                        que @ ("MLSD" | "RETR") => {
                            let _ = c.get_mut().write_all(b"150 va\r\n").await;
                            let (d, _) = por.take().expect("datos").accept().await.expect("viene");
                            let Ok(mut d) = tls.accept(d).await else {
                                return;
                            };
                            let lista = b"type=file;size=12; uno.bin\r\n";
                            let suyo = if que == "RETR" { &cuerpo[..] } else { lista };
                            let _ = d.write_all(suyo).await;
                            let _ = d.flush().await;
                            // Cuelga sin despedirse, como hacen muchos.
                            let _ = d.get_mut().0.shutdown().await;
                            "226 entero".to_owned()
                        }
                        _ => "200 vale".to_owned(),
                    };
                    let _ = c
                        .get_mut()
                        .write_all(format!("{dice}\r\n").as_bytes())
                        .await;
                    let _ = c.get_mut().flush().await;
                }
            });
        }
    });
    (puerto, ordenes)
}

/// Antes de cifrar solo se pide cifrar; el certificado de casa se recuerda, y si es otro no se entra.
#[tokio::test]
async fn por_ftps_va_todo_cifrado_y_se_nota_si_el_servidor_es_otro() {
    let estado = dir_temporal("ftps");
    let cuerpo = datos(300_000);
    let (puerto, ordenes) = que_cifra(&estado, cuerpo.clone(), false).await;
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let origen = format!("ftps://127.0.0.1:{puerto}");
    d.accesos().poner_servidor(&origen, true);
    let hay = d
        .listar_ftp(&format!("{origen}/pub/"))
        .await
        .expect("la enseña");
    assert_eq!(hay.len(), 1);
    let destino = dir_temporal("ftps-destino");
    let id = d
        .agregar(&format!("{origen}/pub/uno.bin"), None, destino.clone())
        .expect("sin preguntar nada: cifra");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(destino.join("uno.bin")).expect("está") == cuerpo);
    {
        let ordenes = ordenes.lock().expect("órdenes");
        let mut en_claro = ordenes.iter().filter_map(|o| o.strip_prefix("claro "));
        assert!(en_claro.all(|o| o == "AUTH TLS"), "{ordenes:?}");
        assert!(ordenes.iter().any(|o| o == "PROT P"));
    }

    // En su sitio hay otro: no se le dice ni quién se es.
    let lista = estado.join(CONOCIDOS);
    let suya = conocidos::nombre("127.0.0.1", puerto);
    conocidos::olvidar(&lista, &suya).expect("fuera");
    conocidos::apuntar(&lista, &suya, &"0".repeat(64)).expect("otro");
    let antes = ordenes.lock().expect("órdenes").len();
    let no = d.listar_ftp(&format!("{origen}/pub/")).await;
    assert_eq!(no, Err(SinLista::Otro(conocidos::HA_CAMBIADO.to_owned())));
    let despues = ordenes.lock().expect("órdenes")[antes..].to_vec();
    assert_eq!(despues, ["claro AUTH TLS"]);
    // Al quitarlo y volver a ponerlo, se mira de nuevo.
    d.olvidar_a(&origen);
    assert!(d.listar_ftp(&format!("{origen}/pub/")).await.is_ok());
    let _ = std::fs::remove_dir_all(destino);
}

/// Con `ftps://`, uno que no cifra no recibe ni el usuario.
#[tokio::test]
async fn si_no_cifra_no_se_sigue_en_claro() {
    let estado = dir_temporal("ftps-claro");
    let (puerto, ordenes) = que_cifra(&estado, datos(10), true).await;
    let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL);
    let origen = format!("ftps://127.0.0.1:{puerto}");
    d.accesos().poner_servidor(&origen, true);
    let no = d.listar_ftp(&format!("{origen}/")).await;
    assert_eq!(no, Err(SinLista::Otro(NO_CIFRA_LO_QUE_MANDA.to_owned())));
    assert_eq!(*ordenes.lock().expect("órdenes"), ["claro AUTH TLS"]);
}

//! Con un Deno de mentira, que es un guion, y un servidor de este Mac en lugar de la web de su autor.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;

use rune_update::packaging::manifest::{Ed25519Keypair, generate_keypair};
use rune_update::trust::sign_message;
use undaload_piezas::{Ficha, Lista, mensaje};

use super::*;

const LISTA: &str = "/lista";

/// Sirve lo que haya en cada ruta y apunta lo que se le pide.
#[derive(Clone)]
struct Web {
    url: String,
    rutas: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// Lo pedido: la ruta y desde qué byte.
    pedido: Arc<Mutex<Vec<(String, usize)>>>,
}

impl Web {
    fn nueva() -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let web = Self {
            url: format!("http://{}", escucha.local_addr().expect("dirección")),
            rutas: Arc::default(),
            pedido: Arc::default(),
        };
        let suya = web.clone();
        std::thread::spawn(move || {
            for toma in escucha.incoming().flatten() {
                suya.atender(toma);
            }
        });
        web
    }

    fn atender(&self, mut toma: std::net::TcpStream) {
        let mut bufer = [0_u8; 4096];
        let n = toma.read(&mut bufer).unwrap_or(0);
        let texto = String::from_utf8_lossy(&bufer[..n]).into_owned();
        let Some(ruta) = texto.split_whitespace().nth(1) else {
            return;
        };
        let desde = texto
            .to_ascii_lowercase()
            .split_once("range: bytes=")
            .and_then(|(_, r)| r.split('-').next()?.parse().ok())
            .unwrap_or(0);
        self.pedido
            .lock()
            .expect("lo pedido")
            .push((ruta.to_owned(), desde));
        let datos = self.rutas.lock().expect("rutas").get(ruta).cloned();
        let Some(datos) = datos else {
            let _ = toma.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return;
        };
        let resto = &datos[desde.min(datos.len())..];
        let estado = if desde > 0 {
            "206 Partial Content"
        } else {
            "200 OK"
        };
        let _ = write!(
            toma,
            "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            resto.len()
        );
        let _ = toma.write_all(resto);
    }

    fn poner(&self, ruta: &str, datos: Vec<u8>) {
        self.rutas
            .lock()
            .expect("rutas")
            .insert(ruta.to_owned(), datos);
    }

    fn pedidos(&self, ruta: &str) -> Vec<usize> {
        let pedido = self.pedido.lock().expect("lo pedido");
        let suyos = pedido.iter().filter(|(r, _)| r.ends_with(ruta));
        suyos.map(|(_, desde)| *desde).collect()
    }
}

/// Un Deno que dice ser `version` y contesta `resultado` al ejecutar algo.
fn deno(version: &str, resultado: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n--version) echo \"deno {version}\";;\nrun) echo \"{resultado}\";;\n\
         espera) /bin/sleep 600; echo;;\nesac\n"
    )
}

struct Banco {
    dir: PathBuf,
    web: Web,
    clave: Ed25519Keypair,
    gestor: GestorComponentes,
}

impl Banco {
    /// Con la 3.0.0 instalada.
    fn nuevo(nombre: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("undaload-al-dia-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("carpeta");
        Self::en(dir)
    }

    fn en(dir: PathBuf) -> Self {
        let (web, clave) = (Web::nueva(), generate_keypair().expect("clave"));
        let mut gestor = GestorComponentes::nuevo(dir.join("datos"))
            .solo_en_carpeta(true)
            .con_comprobador_entorno(CondicionesEntorno::default)
            .con_lista(Some(OrigenLista {
                url: format!("{}{LISTA}", web.url),
                claves: vec![clave.public_key],
            }));
        gestor.espejo = Some(web.url.clone());
        let b = Self {
            dir,
            web,
            clave,
            gestor,
        };
        b.instalar_a_mano("3.0.0");
        b
    }

    fn instalar_a_mano(&self, version: &str) {
        let programa = self.gestor.carpeta_javascript().join("deno");
        std::fs::create_dir_all(programa.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(&programa, deno(version, "7-14-21")).expect("programa");
        asegurar_ejecutable(&programa).expect("permiso");
    }

    fn zip(&self, guion: &str) -> Vec<u8> {
        let (src, zip) = (self.dir.join("src"), self.dir.join("deno.zip"));
        std::fs::create_dir_all(&src).expect("src");
        std::fs::write(src.join("deno"), guion).expect("guion");
        let hecho = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k"])
            .args([&src, &zip])
            .status();
        assert!(hecho.is_ok_and(|s| s.success()));
        std::fs::read(zip).expect("zip")
    }

    fn ruta(version: &str) -> String {
        format!("/denoland/deno/releases/download/v{version}/deno.zip")
    }

    fn entrega(version: &str, paquete: &[u8]) -> Entrega {
        Entrega {
            version: version.to_owned(),
            procesador: None,
            macos: None,
            partes: vec![Parte {
                url: format!("https://github.com{}", Self::ruta(version)),
                bytes: paquete.len() as u64,
                sha256: crate::hash::sha256_bytes(paquete),
            }],
        }
    }

    fn firmar(numero: u64, ficha: Ficha, clave: &Ed25519Keypair) -> Vec<u8> {
        let lista = Lista {
            numero,
            fecha: ahora(),
            piezas: BTreeMap::from([("deno".to_owned(), ficha)]),
            repetidores: Vec::new(),
        };
        let json = serde_json::to_string(&lista).expect("json");
        Lista::sellar(&json, &sign_message(clave.secret_key(), &mensaje(&json))).into_bytes()
    }

    /// Publica una versión con ese guion dentro y la lista que la recomienda.
    fn publicar(&self, numero: u64, version: &str, guion: &str) {
        let paquete = self.zip(guion);
        let ficha = Ficha {
            entregas: vec![Self::entrega(version, &paquete)],
            ..Ficha::default()
        };
        self.web.poner(&Self::ruta(version), paquete);
        self.web
            .poner(LISTA, Self::firmar(numero, ficha, &self.clave));
    }

    async fn poner_al_dia(&self) -> Result<Hecho> {
        self.gestor.buscar_ahora().await?;
        self.gestor.poner_al_dia(Pieza::Deno, Pide::LaApp).await
    }

    fn estado(&self) -> EstadoPieza {
        self.gestor.estado_de(Pieza::Deno)
    }

    /// La que contesta de verdad, no la que dice el registro.
    async fn contesta(&self) -> Option<String> {
        self.gestor.preguntar_version(Pieza::Deno).await
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn cambiada(de: &str, a: &str) -> Hecho {
    Hecho::Cambiada {
        de: de.to_owned(),
        a: a.to_owned(),
    }
}

#[tokio::test]
async fn pasa_a_la_nueva_guarda_la_de_antes_y_se_puede_volver() {
    let b = Banco::nuevo("cambio");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    assert_eq!(
        b.poner_al_dia().await.expect("cambia"),
        cambiada("3.0.0", "3.1.0")
    );
    assert_eq!(b.contesta().await.as_deref(), Some("3.1.0"));
    let e = b.estado();
    assert_eq!(
        (e.version.as_deref(), e.anterior.as_deref()),
        (Some("3.1.0"), Some("3.0.0"))
    );
    assert_eq!(e.situacion, Situacion::AlDia);
    assert!(
        !b.gestor.carpeta().join("piezas-nuevas/deno").exists(),
        "sin restos"
    );

    let vuelta = b.gestor.volver_a_la_anterior(Pieza::Deno).await;
    assert_eq!(vuelta.expect("vuelve"), "3.0.0");
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    assert_eq!(
        b.poner_al_dia().await.expect("nada"),
        Hecho::YaEstaba,
        "no insiste"
    );
    assert_eq!(b.estado().apartada.as_deref(), Some("3.1.0"));

    // Si la persona se lo pide, sí.
    b.gestor.estante().perdonar(Pieza::Deno).expect("perdonar");
    assert_eq!(
        b.poner_al_dia().await.expect("cambia"),
        cambiada("3.0.0", "3.1.0")
    );
}

/// Tres versiones seguidas, una copia rota y descargas a medias: al final solo queda lo que se usa, y lo de la persona.
#[tokio::test]
async fn a_la_larga_solo_queda_lo_que_se_usa() {
    let b = Banco::nuevo("limpio");
    let datos = b.gestor.carpeta().to_owned();
    let deno_ = b.gestor.carpeta_javascript();
    for (i, version) in ["3.1.0", "3.2.0", "3.3.0"].into_iter().enumerate() {
        b.publicar(i as u64 + 1, version, &deno(version, "7-14-21"));
        b.poner_al_dia().await.expect("cambia");
        b.gestor
            .estante()
            .confirmar(Pieza::Deno)
            .expect("confirmar");
    }
    for carpeta in ["deno.rota-1", "piezas-nuevas/ffmpeg", "deno/extraido-tmp"] {
        std::fs::create_dir_all(datos.join(carpeta)).expect("carpeta");
        std::fs::write(datos.join(carpeta).join("algo"), "x").expect("algo");
    }
    std::fs::write(deno_.join("deno-viejo.zip.parcial"), "a medias").expect("a medias");
    // Lo que no ha puesto ella no se toca, aunque se parezca.
    let ajenas = ["deno.rota-mia", "juegos"];
    for ajena in ajenas {
        std::fs::create_dir_all(datos.join(ajena)).expect("ajena");
    }
    let hay = |carpeta: &Path| {
        let dentro = std::fs::read_dir(carpeta).expect("carpeta").flatten();
        let mut nombres: Vec<_> = dentro
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        nombres.sort();
        nombres
    };
    // El primer día se puede volver.
    b.gestor.recoger_a(ahora() + UN_DIA - 60).await;
    assert_eq!(b.estado().anterior.as_deref(), Some("3.2.0"));
    b.gestor.recoger_a(ahora() + UN_DIA + 60).await;
    assert_eq!(b.estado().anterior, None);
    assert_eq!(b.contesta().await.as_deref(), Some("3.3.0"));
    assert_eq!(
        hay(&datos),
        ["deno", ajenas[0], ajenas[1], "piezas-nuevas", "piezas.json"]
    );
    assert_eq!(hay(&deno_), ["deno"]);
    assert!(hay(&datos.join("piezas-nuevas")).is_empty());

    // La que ha dejado de trabajar conserva la de antes.
    b.publicar(4, "3.4.0", &deno("3.4.0", "7-14-21"));
    b.poner_al_dia().await.expect("cambia");
    b.gestor
        .estante()
        .confirmar(Pieza::Deno)
        .expect("confirmar");
    std::fs::write(deno_.join("deno"), deno("3.4.0", "nada")).expect("rota");
    b.gestor.recoger_a(ahora() + 2 * UN_DIA).await;
    assert_eq!(b.estado().anterior.as_deref(), Some("3.3.0"));
}

#[tokio::test]
async fn un_paquete_con_otra_huella_no_entra() {
    let b = Banco::nuevo("huella");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    let mut tocado = b.zip(&deno("3.1.0", "7-14-21"));
    *tocado.last_mut().expect("algo") ^= 1;
    b.web.poner(&Banco::ruta("3.1.0"), tocado);
    let error = b.poner_al_dia().await.expect_err("no vale");
    assert!(
        error.to_string().contains("no es lo que publicó su autor"),
        "{error}"
    );
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    // Puede ser cosa del servidor: mañana se vuelve a intentar.
    assert!(!b.gestor.estante().no_vale(Pieza::Deno, "3.1.0"));
}

/// i2pd sale del GitHub de Undaload, y como las demás, solo con la huella que diga la lista firmada.
#[tokio::test]
async fn el_router_de_i2p_llega_por_la_lista_firmada() {
    let b = Banco::nuevo("i2pd");
    let paquete = crate::i2p::pruebas::paquete(&b.dir, 9);
    let ruta = "/SwonDev/Undaload/releases/download/i2pd-9.0.0/i2pd-9.0.0-macos.tar.gz";
    let entrega = Entrega {
        version: "9.0.0".to_owned(),
        procesador: None,
        macos: None,
        partes: vec![Parte {
            url: format!("https://github.com{ruta}"),
            bytes: paquete.len() as u64,
            sha256: crate::hash::sha256_bytes(&paquete),
        }],
    };
    let ficha = Ficha {
        entregas: vec![entrega],
        ..Ficha::default()
    };
    let lista = Lista {
        numero: 1,
        fecha: ahora(),
        piezas: BTreeMap::from([("i2pd".to_owned(), ficha)]),
        repetidores: Vec::new(),
    };
    let json = serde_json::to_string(&lista).expect("json");
    let firma = sign_message(b.clave.secret_key(), &mensaje(&json));
    b.web
        .poner(LISTA, Lista::sellar(&json, &firma).into_bytes());
    b.gestor.buscar_ahora().await.expect("se recibe");
    assert!(b.web.pedidos(ruta).is_empty(), "nada antes de encenderlo");

    let mut tocado = paquete.clone();
    *tocado.last_mut().expect("algo") ^= 1;
    b.web.poner(ruta, tocado);
    assert!(b.gestor.asegurar_i2pd().await.is_err(), "otra huella");
    assert!(b.gestor.detectar_i2pd().is_none());

    b.web.poner(ruta, paquete);
    let programa = b.gestor.asegurar_i2pd().await.expect("se instala");
    assert_eq!(programa, b.gestor.carpeta_i2pd().join("i2pd"));
    let mut quedan: Vec<_> = std::fs::read_dir(b.gestor.carpeta_i2pd())
        .expect("carpeta")
        .flatten()
        .map(|e| e.file_name())
        .collect();
    quedan.sort();
    assert_eq!(
        quedan,
        ["LEEME.txt", "certificados", "i2pd", "licencias"],
        "sin restos"
    );
    let version = b.gestor.preguntar_version(Pieza::I2pd).await;
    assert_eq!(version.as_deref(), Some("9.0.0"));
    b.gestor.quitar_i2pd().await.expect("se quita");
    assert!(!b.gestor.carpeta_i2pd().exists());
}

/// La primera lista que se publica lleva lo mismo que la app: a cada Mac le toca justo lo que ya le tocaba.
#[test]
fn la_lista_de_fabrica_no_le_cambia_nada_a_ningun_mac() {
    let mut mirados = 0;
    for pieza in GestorComponentes::PIEZAS {
        let ficha = Ficha {
            entregas: GestorComponentes::entregas_de_fabrica(pieza),
            ..Ficha::default()
        };
        for arquitectura in [Arquitectura::Arm64, Arquitectura::X86_64] {
            for macos in [
                "13", "13.7", "14", "14.7", "14.8", "14.9", "15", "15.7", "26", "26.4", "27",
                "27.2", "27.3", "28",
            ] {
                let mac =
                    SistemaMac::nuevo(VersionMac::parsear(macos).expect("versión"), arquitectura);
                let gestor = GestorComponentes::nuevo("/no/existe").con_sistema(mac);
                let Some(suya) = gestor.de_fabrica(pieza) else {
                    continue;
                };
                let de_lista = ficha.para(mac).expect("también está en la lista");
                assert_eq!(
                    (&de_lista.version, de_lista.huella()),
                    (&suya.version, suya.huella()),
                    "{} en {macos} {arquitectura:?}",
                    pieza.id()
                );
                mirados += 1;
            }
        }
    }
    assert!(mirados > 100, "{mirados}");
}

/// Y al recibirla no baja nada, no cambia nada y no tiene nada que contar.
#[tokio::test]
async fn una_lista_igual_a_lo_que_hay_no_hace_ni_dice_nada() {
    let b = Banco::nuevo("igual");
    b.publicar(1, "3.0.0", &deno("3.0.0", "7-14-21"));
    // La que está puesta es justo la que dice la lista, también en su huella.
    b.gestor.buscar_ahora().await.expect("se recibe");
    let lista = b.gestor.estante().lista().expect("la lista");
    let suya = &lista.ficha(Pieza::Deno).expect("deno").entregas[0];
    b.gestor
        .estante()
        .apuntar(Pieza::Deno, &suya.version, &suya.huella())
        .expect("apuntada");
    b.gestor.reconocer(Pieza::Deno).await;
    let antes = format!("{:?}", b.estado());
    for _ in 0..2 {
        b.gestor.buscar_ahora().await.expect("se recibe");
        for quien in [Pide::LaApp, Pide::LaPersona] {
            let hecho = b.gestor.poner_al_dia(Pieza::Deno, quien).await;
            assert_eq!(hecho.expect("nada"), Hecho::YaEstaba);
        }
        assert_eq!(format!("{:?}", b.estado()), antes);
    }
    assert!(b.gestor.estante().lista().is_some_and(|l| l.numero == 1));
    assert!(
        b.web.pedidos(&Banco::ruta("3.0.0")).is_empty(),
        "ha bajado algo"
    );
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
}

/// El repositorio ha desaparecido: ni la lista ni nada suyo contesta. Todo sigue con lo que hay, y cada vez se pregunta
/// menos.
#[tokio::test]
async fn sin_el_repositorio_las_piezas_siguen_y_se_deja_de_insistir() {
    let b = Banco::nuevo("sin-repositorio");
    // La primera vuelta pregunta a cada pieza qué versión es: eso no lo cambia que falte el repositorio.
    b.gestor.reconocer(Pieza::Deno).await;
    let antes = format!("{:?}", b.estado());
    let mut esperas = Vec::new();
    for vez in 1..=7 {
        assert!(b.gestor.ronda().await, "vuelta {vez}");
        assert_eq!(b.web.pedidos(LISTA).len(), vez);
        assert!(!b.gestor.ronda().await, "insiste tras la vuelta {vez}");
        let (_, hasta) = b.gestor.aplazada().expect("aplazada");
        esperas.push((hasta - Instant::now()).as_secs().div_ceil(3600));
        // Como si ya hubiera pasado.
        if let Some((_, hasta)) = b.gestor.aplazada().as_mut() {
            *hasta = Instant::now();
        }
    }
    assert_eq!(esperas, [1, 2, 4, 8, 16, 24, 24]);
    assert_eq!(format!("{:?}", b.estado()), antes);
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    assert!(b.gestor.estante().lista().is_none());

    // Si vuelve, se recibe y se empieza de cero.
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    assert!(b.gestor.ronda().await);
    assert!(b.gestor.aplazada().is_none());
    assert_eq!(b.contesta().await.as_deref(), Some("3.1.0"));
}

#[tokio::test]
async fn una_lista_que_no_es_nuestra_o_es_vieja_no_cambia_nada() {
    let b = Banco::nuevo("firma");
    b.publicar(5, "3.0.0", &deno("3.0.0", "7-14-21"));
    b.gestor.buscar_ahora().await.expect("la buena");
    let paquete = b.zip(&deno("3.1.0", "7-14-21"));
    let ficha = Ficha {
        entregas: vec![Banco::entrega("3.1.0", &paquete)],
        ..Ficha::default()
    };
    b.web.poner(&Banco::ruta("3.1.0"), paquete);
    let ajena = generate_keypair().expect("clave");
    for (caso, lista) in [
        ("otra clave", Banco::firmar(6, ficha.clone(), &ajena)),
        ("vieja", Banco::firmar(4, ficha, &b.clave)),
        ("una página", b"<html>".to_vec()),
        ("enorme", vec![b'x'; undaload_piezas::MAXIMO + 1]),
    ] {
        b.web.poner(LISTA, lista);
        assert!(b.gestor.buscar_ahora().await.is_err(), "{caso}");
        let hecho = b.gestor.poner_al_dia(Pieza::Deno, Pide::LaPersona).await;
        assert_eq!(hecho.expect("nada"), Hecho::YaEstaba, "{caso}");
    }
    assert!(b.web.pedidos("v3.1.0/deno.zip").is_empty(), "ni se baja");
}

#[tokio::test]
async fn lo_que_quedo_a_medias_sigue_por_donde_iba() {
    let b = Banco::nuevo("medias");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    let paquete = b.zip(&deno("3.1.0", "7-14-21"));
    // Como lo deja la app si se cierra a mitad de la bajada.
    let nueva = Banco::entrega("3.1.0", &paquete);
    let taller = b.gestor.carpeta().join("piezas-nuevas/deno");
    std::fs::create_dir_all(taller.join("deno")).expect("taller");
    let suya = format!("{} {}", nueva.version, nueva.huella());
    std::fs::write(taller.join("empezada"), suya).expect("marca");
    std::fs::write(taller.join("deno/deno.zip.parcial"), &paquete[..100]).expect("parcial");
    assert_eq!(
        b.poner_al_dia().await.expect("cambia"),
        cambiada("3.0.0", "3.1.0")
    );
    assert_eq!(b.web.pedidos("v3.1.0/deno.zip"), [100]);
}

#[tokio::test]
async fn una_mas_vieja_que_la_puesta_no_se_pone_salvo_que_se_haya_retirado() {
    let b = Banco::nuevo("vieja");
    b.instalar_a_mano("3.2.0");
    let paquete = b.zip(&deno("3.1.0", "7-14-21"));
    let mut ficha = Ficha {
        entregas: vec![Banco::entrega("3.1.0", &paquete)],
        ..Ficha::default()
    };
    b.web.poner(&Banco::ruta("3.1.0"), paquete);
    b.web
        .poner(LISTA, Banco::firmar(1, ficha.clone(), &b.clave));
    assert_eq!(b.poner_al_dia().await.expect("nada"), Hecho::YaEstaba);
    ficha.retiradas = vec!["3.2.0".to_owned()];
    b.web.poner(LISTA, Banco::firmar(2, ficha, &b.clave));
    assert_eq!(
        b.poner_al_dia().await.expect("cambia"),
        cambiada("3.2.0", "3.1.0")
    );
}

#[tokio::test]
async fn sin_sitio_en_el_disco_se_dice_y_sigue_la_de_antes() {
    let base = std::env::temp_dir().join(format!("undaload-al-dia-lleno-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let disco = crate::manager::pruebas::Disco::montar(&base);
    let b = Banco::en(disco.0.join("app"));
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    let error = b.poner_al_dia().await.expect_err("no cabe");
    assert!(error.to_string().contains("no hay sitio"), "{error}");
    assert!(b.web.pedidos("v3.1.0/deno.zip").is_empty(), "ni se empieza");
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    assert!(matches!(b.estado().situacion, Situacion::HayNueva(v) if v == "3.1.0"));
    drop(b);
    drop(disco);
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn la_que_no_trabaja_no_se_pone_ni_se_vuelve_a_bajar() {
    let b = Banco::nuevo("mala");
    // Arranca y dice bien su versión, pero no sabe hacer su trabajo.
    b.publicar(1, "3.1.0", &deno("3.1.0", "nada"));
    assert!(b.poner_al_dia().await.is_err());
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    let antes = b.web.pedidos("v3.1.0/deno.zip").len();
    assert_eq!(b.poner_al_dia().await.expect("nada"), Hecho::YaEstaba);
    assert_eq!(b.web.pedidos("v3.1.0/deno.zip").len(), antes);
    // La siguiente, si va, sí.
    b.publicar(2, "3.1.1", &deno("3.1.1", "7-14-21"));
    assert_eq!(
        b.poner_al_dia().await.expect("cambia"),
        cambiada("3.0.0", "3.1.1")
    );
}

#[tokio::test]
async fn en_uso_espera_y_se_cambia_sin_volver_a_bajarla() {
    let b = Banco::nuevo("uso");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    let mut usando = std::process::Command::new(b.gestor.carpeta_javascript().join("deno"))
        .arg("espera")
        .spawn()
        .expect("arranca");
    // Con el Mac muy cargado, el guion tarda en llegar a abrirse, y hasta entonces no la usa nadie.
    let limite = Instant::now() + Duration::from_secs(20);
    while !usada(&b.gestor.carpeta_javascript()).await {
        assert!(Instant::now() < limite, "no se nota");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let hecho = b.poner_al_dia().await;
    assert_eq!(hecho.expect("espera"), Hecho::EnUso("3.1.0".to_owned()));
    assert!(matches!(b.estado().situacion, Situacion::Esperando(_)));
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    // El guion y el `sleep` que ha lanzado.
    let _ = std::process::Command::new("/usr/bin/pkill")
        .args(["-P", &usando.id().to_string()])
        .status();
    let _ = usando.kill();
    let _ = usando.wait();
    // Como aMule, que está siempre en marcha y solo se puede cambiar al ir a arrancarlo.
    b.gestor.estrenar_la_lista(Pieza::Deno).await;
    assert_eq!(b.contesta().await.as_deref(), Some("3.1.0"));
    assert_eq!(b.web.pedidos("v3.1.0/deno.zip").len(), 1);
}

#[tokio::test]
async fn si_falla_en_la_primera_hora_vuelve_la_de_antes() {
    let b = Banco::nuevo("estreno");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    b.poner_al_dia().await.expect("cambia");
    b.gestor.revisar_estrenos().await;
    assert_eq!(b.contesta().await.as_deref(), Some("3.1.0"), "va bien");
    let programa = b.gestor.carpeta_javascript().join("deno");
    std::fs::write(&programa, deno("3.1.0", "ya no")).expect("se estropea");
    b.gestor.revisar_estrenos().await;
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
    assert!(b.gestor.estante().no_vale(Pieza::Deno, "3.1.0"));
}

#[tokio::test]
async fn si_se_cae_recien_cambiada_vuelve_la_de_antes_salvo_que_tenga_un_fallo_de_seguridad() {
    for (seguridad, queda) in [(false, "3.0.0"), (true, "3.1.0")] {
        let b = Banco::nuevo(&format!("caida-{seguridad}"));
        b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
        if seguridad {
            let paquete = b.zip(&deno("3.1.0", "7-14-21"));
            let ficha = Ficha {
                aviso: Aviso::Seguridad,
                entregas: vec![Banco::entrega("3.1.0", &paquete)],
                ..Ficha::default()
            };
            b.web.poner(LISTA, Banco::firmar(1, ficha, &b.clave));
        }
        b.poner_al_dia().await.expect("cambia");
        b.gestor.se_ha_caido(Pieza::Deno).await;
        assert_eq!(b.contesta().await.as_deref(), Some(queda));
    }
}

#[tokio::test]
async fn con_poca_bateria_o_datos_limitados_espera_y_a_la_persona_le_hace_caso() {
    let mut b = Banco::nuevo("espera");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    b.gestor.red_limitada(true);
    assert!(matches!(b.poner_al_dia().await, Ok(Hecho::Espera(_))));
    assert!(!b.gestor.ronda().await, "ni pregunta");
    b.gestor.red_limitada(false);
    b.gestor = b
        .gestor
        .clone()
        .con_comprobador_entorno(|| CondicionesEntorno {
            bateria_baja: true,
            red_medida: false,
        });
    assert!(matches!(b.poner_al_dia().await, Ok(Hecho::Espera(_))));
    assert!(b.web.pedidos("deno.zip").is_empty());
    let hecho = b.gestor.poner_al_dia(Pieza::Deno, Pide::LaPersona).await;
    assert_eq!(hecho.expect("cambia"), cambiada("3.0.0", "3.1.0"));
}

#[tokio::test]
async fn sin_red_para_repararla_sirve_la_guardada() {
    let b = Banco::nuevo("reparar");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    b.poner_al_dia().await.expect("cambia");
    b.web.rutas.lock().expect("rutas").clear();
    std::fs::remove_file(b.gestor.carpeta_javascript().join("deno")).expect("borrar");
    b.gestor
        .reparar_pieza(Pieza::Deno)
        .await
        .expect("se arregla");
    assert_eq!(b.contesta().await.as_deref(), Some("3.0.0"));
}

/// Nadie lo ha pedido: la vuelta diaria nota que dice su versión y no trabaja, y la arregla.
#[tokio::test]
async fn la_vuelta_diaria_arregla_la_que_no_trabaja_aunque_la_lista_falle() {
    let b = Banco::nuevo("diaria");
    let programa = b.gestor.carpeta_javascript().join("deno");
    b.publicar(1, "99.0.0", &deno("99.0.0", "7-14-21"));
    b.gestor.ronda().await;
    assert_eq!(
        b.contesta().await.as_deref(),
        Some("99.0.0"),
        "la vuelta la pone"
    );
    std::fs::write(&programa, deno("99.0.0", "nada")).expect("se estropea");
    b.gestor
        .estante()
        .confirmar(Pieza::Deno)
        .expect("pasada su hora");
    // Al día siguiente la lista no llega. Con la app recién abierta el registro se lee del disco.
    let registro = b.gestor.carpeta().join("piezas.json");
    let escrito = std::fs::read_to_string(&registro).expect("registro");
    let mirado = b.gestor.estante().mirado();
    let ayer = escrito.replace(&mirado.to_string(), &(mirado - UN_DIA - 1).to_string());
    std::fs::write(&registro, ayer).expect("registro");
    let mut otro_dia = b.gestor.clone();
    otro_dia.estante = Estante::en(b.gestor.carpeta());
    b.web.poner(LISTA, b"<html>".to_vec());
    assert!(otro_dia.ronda().await, "ha buscado");
    assert!(b.gestor.probar(Pieza::Deno).await.is_ok());
    assert_eq!(b.contesta().await.as_deref(), Some("99.0.0"));
}

/// Con red se repone la misma, y quitarle el permiso también se arregla.
#[tokio::test]
async fn lo_que_falta_esta_danado_o_sin_permiso_se_repone() {
    use std::os::unix::fs::PermissionsExt as _;
    let b = Banco::nuevo("rota");
    b.publicar(1, "3.1.0", &deno("3.1.0", "7-14-21"));
    b.poner_al_dia().await.expect("cambia");
    let programa = b.gestor.carpeta_javascript().join("deno");
    type Rotura = (&'static str, fn(&Path));
    let romper: [Rotura; 4] = [
        ("falta", |p| std::fs::remove_file(p).expect("borrar")),
        ("a medias", |p| std::fs::write(p, "#!/bi").expect("cortar")),
        ("dice su versión y no trabaja", |p| {
            std::fs::write(p, deno("3.1.0", "nada")).expect("cambiar");
        }),
        ("sin permiso", |p| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        }),
    ];
    for (caso, romper) in romper {
        romper(&programa);
        assert!(b.gestor.probar(Pieza::Deno).await.is_err(), "{caso}");
        b.gestor.reparar_pieza(Pieza::Deno).await.expect(caso);
        assert_eq!(b.contesta().await.as_deref(), Some("3.1.0"), "{caso}");
        assert_eq!(b.estado().situacion, Situacion::AlDia, "{caso}");
    }
}

/// Lo de la persona está en la misma carpeta que el programa: quién es en la red y lo que tiene a medio bajar.
#[tokio::test]
async fn rehacer_amule_no_toca_lo_de_la_persona() {
    let dir = std::env::temp_dir().join(format!("undaload-al-dia-amule-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_salida(Salida::cerrada());
    let programas = gestor.carpeta_amule().join("aMule.app/Contents/MacOS");
    std::fs::create_dir_all(&programas).expect("app");
    for nombre in ["amuled", "amuleapi"] {
        std::fs::write(programas.join(nombre), "roto").expect("programa");
    }
    let suyos = ["config/cryptkey.dat", "temp/001.part"].map(|r| gestor.carpeta_amule().join(r));
    for suyo in &suyos {
        std::fs::create_dir_all(suyo.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(suyo, "de la persona").expect("suyo");
    }
    let hecho = tokio::time::timeout(
        Duration::from_secs(5),
        gestor.rehacer(Componente::Amule, &|_, _| {}),
    );
    assert!(!matches!(hecho.await, Ok(Ok(()))), "sin red no se instala");
    for suyo in &suyos {
        assert!(suyo.is_file(), "{}", suyo.display());
    }
    std::fs::remove_dir_all(dir).expect("limpio");
}

#[test]
fn un_paquete_firmado_por_otro_no_pasa_por_el_de_cisco() {
    let cisco = "Package \"c.pkg\":\n   Status: signed by a developer certificate issued by Apple for distribution\n   \
                 Certificate Chain:\n    1. Developer ID Installer: Cisco (DE8Y96K9QP)\n";
    assert!(lo_firma(cisco, "DE8Y96K9QP"));
    assert!(!lo_firma(
        &cisco.replace("DE8Y96K9QP", "AAAAAAAAAA"),
        "DE8Y96K9QP"
    ));
    // Un certificado hecho en casa con el nombre de otro.
    let casero = cisco.replace(
        "a developer certificate issued by Apple for distribution",
        "untrusted certificate",
    );
    assert!(!lo_firma(&casero, "DE8Y96K9QP"));
    assert!(!lo_firma("   Status: no signature\n", "DE8Y96K9QP"));
}

#[test]
fn se_entiende_la_version_que_dice_cada_uno() {
    use super::super::muestras::version_en;
    for (dicho, version) in [
        ("mpv v0.42.0 Copyright © 2000-2026", Some("0.42.0")),
        (
            "deno 2.9.10 (stable, release, aarch64-apple-darwin)",
            Some("2.9.10"),
        ),
        (
            "ffmpeg version 9.1-https://www.martin-riedl.de Copyright",
            Some("9.1"),
        ),
        ("ClamAV 1.5.5/27500/Fri Dec 25", Some("1.5.5")),
        ("7-Zip (z) 26.06 (arm64) : Copyright", Some("26.06")),
        ("mpv v0.42.0 macos 15 arm.zip", Some("0.42.0")),
        ("no dice nada", None),
    ] {
        assert_eq!(version_en(dicho).as_deref(), version, "{dicho}");
    }
}

#[test]
fn los_dias_de_una_version_que_es_una_fecha() {
    assert_eq!(
        dia_de("2026.12.12"),
        Some(undaload_sistema::calendario::dias(2026, 12, 12))
    );
    assert_eq!(dia_de("2026.12.12.1"), dia_de("2026.12.12"));
    assert_eq!(dia_de("2026.13.1"), None);
    assert_eq!(dia_de("9.1"), None);
}

/// Las que trae la app cumplen lo mismo que se le exige a la lista.
#[test]
fn lo_de_fabrica_sale_de_su_sitio_en_todos_los_mac() {
    for (arquitectura, version) in [
        (Arquitectura::Arm64, VersionMac::nueva(14, 8, 0)),
        (Arquitectura::Arm64, VersionMac::nueva(27, 2, 0)),
        (Arquitectura::X86_64, VersionMac::nueva(15, 0, 0)),
    ] {
        let gestor = GestorComponentes::nuevo("/no/existe")
            .con_sistema(SistemaMac::nuevo(version, arquitectura));
        for pieza in GestorComponentes::PIEZAS {
            // Es la única que su autor no publica para todos: solo con procesador de Apple y macOS 15.
            let hay = pieza != Pieza::BloodBrowser
                || arquitectura.es_arm64() && version >= VersionMac::nueva(15, 0, 0);
            let Some(e) = gestor.de_fabrica(pieza) else {
                assert!(!hay, "falta {pieza:?}");
                continue;
            };
            assert!(
                undaload_piezas::numeros(&e.version).is_some(),
                "{pieza:?} {}",
                e.version
            );
            for parte in &e.partes {
                assert!(pieza.admite(&parte.url), "{pieza:?}: {}", parte.url);
            }
        }
    }
}

/// Las de verdad: se montan aparte como al ponerse al día, pasan su muestra y no se dejan engañar por un archivo que
/// intenta colar un filtro (CVE-2026-156405).
#[tokio::test]
#[ignore = "baja 600 MB de sus autores"]
async fn en_vivo_cada_pieza_pasa_su_muestra() {
    let dir = std::env::temp_dir().join(format!("undaload-al-dia-vivo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let mut mal = Vec::new();
    for pieza in GestorComponentes::PIEZAS {
        let empieza = Instant::now();
        let hecho = async {
            let nueva = gestor.de_fabrica(pieza).ok_or("no hay")?;
            let taller = gestor.armar(pieza, &nueva).await?;
            let segunda = Instant::now();
            taller.probar(pieza).await?;
            println!(
                "{pieza:?} {:?}: en {:?}; la muestra, {:?}",
                taller.preguntar_version(pieza).await,
                empieza.elapsed(),
                segunda.elapsed()
            );
            Result::Ok(())
        };
        if let Err(e) = hecho.await {
            mal.push(format!("{pieza:?}: {e}"));
        }
    }
    std::fs::remove_dir_all(dir).expect("limpio");
    assert!(mal.is_empty(), "{mal:#?}");
}

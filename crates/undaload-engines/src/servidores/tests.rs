//! El camino entero con un servidor de mentira en este Mac: entrar, ver qué hay, leer un vídeo y contarle lo visto.

use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};

use super::de_mentira::{CONTRASENA, DeMentira, Dialecto, ID, USUARIO, episodio, pelicula};
use super::{Aviso, Fallo, Tipo, buscar};
use crate::emision::Quien;
use crate::manager::EngineManager;
use crate::store::Store;
use crate::tele::Red;

fn video() -> Vec<u8> {
    (0..700_000_u32).map(|n| (n * 7 % 251) as u8).collect()
}

fn cosas() -> Vec<serde_json::Value> {
    let mide = video().len();
    vec![
        pelicula("peli1", "Metrópolis", 1927, mide),
        episodio("epi1", "Silo", 1, 1, mide),
        episodio("epi2", "Silo", 1, 2, mide),
        json!({"Id": "sin-archivo", "Name": "Aún no", "Type": "Episode", "LocationType": "Virtual"}),
        json!({"Id": "disco", "Name": "Un disco", "Type": "Movie", "MediaSources": [
            {"Id": "disco", "Protocol": "File", "VideoType": "BluRay"}]}),
        json!({"Id": "../../Users", "Name": "Malo", "Type": "Movie", "MediaSources": [
            {"Id": "x", "Protocol": "File"}]}),
    ]
}

async fn dentro(s: &DeMentira) -> EngineManager {
    let m = EngineManager::nueva(Store::en_memoria().expect("base"));
    let (servidor, testigo) = m
        .entrar_en_servidor(&s.direccion(), USUARIO, CONTRASENA, None)
        .await
        .expect("entra");
    assert_eq!(
        (servidor.id.as_str(), &*servidor.usuario_nombre),
        (ID, "Ana")
    );
    let base = format!("{:?}", m.store().servidores().expect("servidores"));
    assert!(!base.contains(testigo.en_claro()) && !base.contains(CONTRASENA));
    m
}

fn ruta(m: &EngineManager, acaba: &str) -> std::path::PathBuf {
    let piezas = m.store().piezas_de(ID).expect("piezas");
    let suya = piezas
        .iter()
        .find(|p| p.ruta.to_string_lossy().ends_with(acaba));
    suya.unwrap_or_else(|| panic!("{acaba}: {piezas:?}"))
        .ruta
        .clone()
}

#[tokio::test]
async fn con_los_dos_se_entra_se_ve_que_hay_y_se_lee_por_donde_se_pida() {
    for (dialecto, tipo) in [
        (Dialecto::Jellyfin, Tipo::Jellyfin),
        (Dialecto::Emby, Tipo::Emby),
    ] {
        let s = DeMentira::nuevo(dialecto, cosas(), video());
        let m = dentro(&s).await;
        assert_eq!(m.store().servidores().expect("servidores")[0].tipo, tipo);
        assert!(m.elementos_de_los_servidores().expect("lee").is_empty());
        assert!(m.repasar_servidor(ID).await.expect("repasa").cambia);
        let hay = m.elementos_de_los_servidores().expect("lee");
        assert_eq!(hay.len(), 3, "solo lo que se puede ver: {hay:?}");
        assert!(hay.iter().all(|e| e.id < 0 && e.solo_lectura && !e.bajado));
        assert!(!m.repasar_servidor(ID).await.expect("repasa").cambia);

        let peli = ruta(&m, "Películas/Metrópolis (1927)/Metrópolis (1927).mkv");
        // Aunque lo corten a cada rato, como hacen con quien está en pausa.
        s.cortar_cada(90_000);
        let e = m.emitir_hecho("", &peli).await.expect("se sirve");
        assert!(e.origen().ruta().is_none() && !e.origen().fuente.entera());
        assert_eq!(
            e.origen().fuente.leer(u64::MAX).await.expect("entero"),
            video()
        );
        let (de, testigo) = super::Cliente::entrar(&s.direccion(), USUARIO, CONTRASENA, None, None)
            .await
            .expect("entra");
        let cliente = super::Cliente::conectar(&de, testigo, None)
            .await
            .expect("es él");
        let lector = super::EnServidor {
            cliente: std::sync::Arc::new(cliente),
            camino: "Videos/peli1/stream?static=true&mediaSourceId=peli1".into(),
        };
        let (mut l, mide) = lector.abrir().await.expect("abre");
        assert_eq!(mide, video().len() as u64);
        l.seek(std::io::SeekFrom::Start(500_000))
            .await
            .expect("salta");
        let mut trozo = vec![0; 100_000];
        l.read_exact(&mut trozo).await.expect("lee");
        assert_eq!(trozo, video()[500_000..600_000]);

        // A la tele se lo da este Mac, que lo va leyendo: ella no habla con el servidor.
        let aqui = std::net::Ipv4Addr::LOCALHOST;
        let quien = Quien::Esta {
            tele: aqui,
            desde: aqui,
        };
        let casa = e
            .origen()
            .fuente
            .en_casa(quien, None)
            .await
            .expect("a la tele");
        let pedido = reqwest::Client::new()
            .get(casa.url())
            .header("Range", "bytes=600000-600099");
        let trozo = pedido.send().await.expect("contesta");
        assert_eq!(trozo.status().as_u16(), 206);
        assert_eq!(
            trozo.bytes().await.expect("llega")[..],
            video()[600_000..600_100]
        );

        let junto = m.al_lado_en_el_servidor(&peli).expect("lee");
        let sub = &junto
            .iter()
            .find(|(r, _)| r.extension() == Some("srt".as_ref()));
        let (sub, _) = sub.expect("sus subtítulos");
        assert!(sub.ends_with("Metrópolis (1927).spa.srt"), "{sub:?}");
        let e = m.emitir_hecho("", sub).await.expect("se sirven");
        let texto = e.origen().fuente.leer(1_000).await.expect("texto");
        assert!(String::from_utf8_lossy(&texto).contains("Hola"));
    }
}

#[tokio::test]
async fn lo_visto_se_guarda_alli_y_lo_hecho_con_el_apagado_se_le_cuenta_despues() {
    for dialecto in [Dialecto::Jellyfin, Dialecto::Emby] {
        let s = DeMentira::nuevo(dialecto, cosas(), video());
        let m = dentro(&s).await;
        m.repasar_servidor(ID).await.expect("repasa");
        let (uno, dos) = (
            ruta(&m, "Silo - S01E01 - El día 2x04 de 1984.mkv"),
            ruta(&m, "Silo - S01E02.mkv"),
        );
        m.contar_al_servidor(&uno, Aviso::Empieza(0.0))
            .await
            .expect("cuenta");
        m.contar_al_servidor(&uno, Aviso::Acaba(1_200.0))
            .await
            .expect("cuenta");
        assert_eq!(
            s.consta("epi1")["PlaybackPositionTicks"],
            12_000_000_000_i64
        );
        m.contar_al_servidor(&dos, Aviso::Visto(true))
            .await
            .expect("cuenta");
        assert_eq!(s.consta("epi2")["Played"], true);

        s.apagar(true);
        assert_eq!(m.repasar_servidor(ID).await, Err(Fallo::NoContesta));
        assert!(m.elementos_de_los_servidores().expect("lee").is_empty());
        s.pedidos();
        m.contar_al_servidor(&dos, Aviso::Visto(false))
            .await
            .expect("se guarda");
        m.contar_al_servidor(&uno, Aviso::Va(1_300.0, false))
            .await
            .expect("nada");
        assert!(
            s.pedidos().is_empty(),
            "al que no contesta no se le insiste"
        );
        // Por dónde se iba y que esté visto son dos cosas: una no borra la otra.
        m.dejar_para_el_servidor(&dos, Aviso::Acaba(1_500.0))
            .expect("se guarda");
        assert_eq!(m.store().por_contar(ID).expect("lee").len(), 2);

        s.apagar(false);
        let repaso = m.repasar_servidor(ID).await.expect("vuelve");
        assert!(repaso.cambia, "lo suyo vuelve a estar a la vista");
        assert_eq!(
            repaso.vistas,
            [],
            "lo de este Mac no llega como si fuera de otro"
        );
        assert_eq!(s.consta("epi2")["Played"], false);
        assert_eq!(
            s.consta("epi2")["PlaybackPositionTicks"],
            15_000_000_000_i64
        );
        // El Mac se durmió a la mitad y se ha seguido viendo: lo que quedó apuntado al dormirse ya no se cuenta.
        m.dejar_para_el_servidor(&uno, Aviso::Acaba(1_250.0))
            .expect("se guarda");
        m.contar_al_servidor(&uno, Aviso::Va(1_600.0, false))
            .await
            .expect("cuenta");
        assert!(m.store().por_contar(ID).expect("lee").is_empty());

        // En la tele del salón se ha visto entero.
        s.visto_en_otro(
            "epi1",
            json!({"Played": true, "PlaybackPositionTicks": 0, "LastPlayedDate": "2099-01-01T00:00:00Z"}),
        );
        let repaso = m.repasar_servidor(ID).await.expect("repasa");
        assert!(!repaso.cambia, "la lista es la misma");
        assert_eq!(repaso.vistas.len(), 1);
        let (p, antes) = &repaso.vistas[0];
        assert!(p.marca.visto && p.ruta == uno && antes.is_some_and(|a| !a.visto));
    }
}

#[tokio::test]
async fn lo_que_ya_no_tiene_se_va_y_al_quitarlo_no_queda_nada() {
    let s = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let m = dentro(&s).await;
    m.repasar_servidor(ID).await.expect("repasa");
    let peli = ruta(&m, "Metrópolis (1927).mkv");
    let id = m.store().pieza(&peli).expect("lee").expect("está").id();
    m.store().poner_favoritos(&[id], true, 1).expect("favorito");
    let hay = m.elementos_de_los_servidores().expect("lee");
    assert!(hay.iter().any(|e| e.id == id && e.favorito));
    // Se le cambia el título: es la misma, y sigue siendo favorita.
    let mut otra = pelicula("peli1", "Metropolis", 1927, 900);
    otra["OfficialRating"] = "XXX".into();
    let raros = [
        json!({"Id": "r1", "Name": null, "Type": "Movie", "MediaSources": null, "Genres": null, "UserData": null}),
        json!({"Id": "r2", "ProductionYear": "ayer", "Type": "Movie"}),
        json!({"Id": 7}),
        json!(null),
    ];
    s.poner(raros.into_iter().chain([otra]).collect());
    m.repasar_servidor(ID)
        .await
        .expect("uno raro no tumba a los demás");
    let hay = m.elementos_de_los_servidores().expect("lee");
    assert_eq!(hay.len(), 1);
    assert!(hay[0].id == id && hay[0].favorito && hay[0].adulto == Some(true));
    assert!(hay[0].ruta.ends_with("Metropolis (1927).mkv"), "{hay:?}");
    // Mientras rehace su lista puede decir que no tiene nada.
    s.poner(Vec::new());
    m.repasar_servidor(ID).await.expect("repasa");
    assert!(m.elementos_de_los_servidores().expect("lee").is_empty());
    s.poner(cosas());
    m.repasar_servidor(ID).await.expect("repasa");
    let hay = m.elementos_de_los_servidores().expect("lee");
    assert!(hay.iter().any(|e| e.id == id && e.favorito), "{hay:?}");
    s.poner(vec![episodio("epi1", "Silo", 1, 1, 10)]);
    assert!(m.repasar_servidor(ID).await.expect("repasa").cambia);
    assert_eq!(m.elementos_de_los_servidores().expect("lee").len(), 1);
    let e = m.emitir_hecho("", &peli).await.expect_err("ya no está");
    assert_eq!(e.to_string(), "Eso ya no está en el servidor");
    let suyas = m.store().piezas_de(ID).expect("lee");
    m.quitar_servidor(ID).await.expect("quita");
    // Se le estaba preguntando justo al quitarlo: lo que llega después ya no se guarda.
    m.store().poner_piezas(ID, &suyas, true).expect("nada");
    assert!(s.pedidos().iter().any(|p| p.camino == "/Sessions/Logout"));
    assert!(m.store().servidores().expect("lee").is_empty());
    assert!(m.store().piezas_de(ID).expect("lee").is_empty());
}

/// Todo lo que hay guardado aquí de ese servidor.
fn guardado(m: &EngineManager) -> String {
    let store = m.store();
    format!(
        "{:?} {:?} {:?} {:?}",
        store.elementos_de_servidor(ID).expect("lee"),
        store.colecciones().expect("lee"),
        store.por_contar(ID).expect("lee"),
        store.servidores().expect("lee")
    )
}

/// Con el certificado anulado, lo suyo se aparta de la vista. No se borra nada, y al volver está como estaba.
#[tokio::test]
async fn si_le_anulan_el_certificado_lo_suyo_se_aparta_y_no_se_borra() {
    let s = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let m = dentro(&s).await;
    m.repasar_servidor(ID).await.expect("repasa");
    let peli = ruta(&m, "Metrópolis (1927).mkv");
    let id = m.store().pieza(&peli).expect("lee").expect("está").id();
    m.store().poner_favoritos(&[id], true, 1).expect("favorito");
    let coleccion = m.store().crear_coleccion("Mías").expect("colección");
    let mias = crate::store::Coleccion {
        id: coleccion,
        nombre: "Mías".to_owned(),
        elementos: vec![id],
        regla: None,
    };
    m.store().guardar_coleccion(&mias).expect("se guarda");
    m.dejar_para_el_servidor(&peli, Aviso::Acaba(600.0))
        .expect("se guarda");
    let antes = guardado(&m);

    m.anotar_servidor(ID, &Err::<(), _>(Fallo::Anulado));
    assert!(m.elementos_de_los_servidores().expect("lee").is_empty());
    assert_eq!(guardado(&m), antes);
    // Mientras tanto no se le cuenta nada, y lo que se haga se guarda.
    s.pedidos();
    m.contar_al_servidor(&peli, Aviso::Acaba(600.0))
        .await
        .expect("se guarda");
    assert!(s.pedidos().is_empty());
    assert_eq!(m.store().por_contar(ID).expect("lee").len(), 1);

    m.repasar_servidor(ID).await.expect("vuelve");
    let hay = m.elementos_de_los_servidores().expect("lee");
    assert!(hay.iter().any(|e| e.id == id && e.favorito), "{hay:?}");
    assert_eq!(m.store().colecciones().expect("lee")[0].elementos, [id]);
    assert_eq!(
        s.consta("peli1")["PlaybackPositionTicks"],
        6_000_000_000_i64,
        "lo que faltaba por contarle"
    );
    assert!(m.store().por_contar(ID).expect("lee").is_empty());
}

#[tokio::test]
async fn no_se_le_da_nada_a_quien_no_es() {
    let s = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let m = dentro(&s).await;
    let mala = m
        .entrar_en_servidor(&s.direccion(), USUARIO, "otra", None)
        .await;
    assert_eq!(
        mala.map(|_| ()).expect_err("no entra").to_string(),
        "El usuario o la contraseña no son esos"
    );
    // Le han cambiado la contraseña, o lo han quitado en su página.
    m.repasar_servidor(ID).await.expect("repasa");
    s.echar(true);
    assert_eq!(m.repasar_servidor(ID).await, Err(Fallo::SinPermiso));
    assert!(m.elementos_de_los_servidores().expect("lee").is_empty());
    s.echar(false);
    // Un salto a otro sitio no se sigue: se llevaría el testigo.
    let otro = DeMentira::nuevo(Dialecto::Jellyfin, Vec::new(), Vec::new());
    s.desviar(&otro.direccion());
    assert_eq!(m.repasar_servidor(ID).await, Err(Fallo::NoContesta));
    assert!(otro.pedidos().is_empty());
    for fuera in [
        "http://8.8.8.8:8096",
        "224.0.0.1",
        "http://[2001:4860:4860::8888]",
    ] {
        let e = super::Cliente::mirar(fuera, None)
            .await
            .expect_err("fuera de casa");
        assert!(e.to_string().contains("fuera de tu casa"), "{fuera}: {e}");
    }
}

#[tokio::test]
async fn el_de_casa_contesta_cuando_se_pregunta_quien_hay() {
    let s = DeMentira::nuevo(Dialecto::Emby, Vec::new(), Vec::new());
    let oye = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let a = oye.local_addr().expect("dirección");
    let dice = json!({"Address": s.direccion(), "Id": ID, "Name": "Salón"}).to_string();
    let contesta = tokio::spawn(async move {
        let mut buf = [0; 100];
        loop {
            let (n, de) = oye.recv_from(&mut buf).await.expect("pregunta");
            let _ = oye.send_to(b"{ruido", de).await;
            if &buf[..n] == b"who is EmbyServer?" {
                let _ = oye.send_to(dice.as_bytes(), de).await;
            }
        }
    });
    let hallados = buscar::preguntar(&Red::propia(), a, Duration::from_millis(400), None).await;
    contesta.abort();
    assert_eq!(hallados.len(), 1);
    assert_eq!(
        (hallados[0].tipo, &*hallados[0].nombre),
        (Tipo::Emby, "Salón")
    );
    assert_eq!(hallados[0].direccion, s.direccion());
}

/// Delante del de mentira, el mismo cifrado con este certificado: los de casa se los hacen ellos.
mod con_cifrado {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::crypto::aws_lc_rs;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

    #[derive(Clone)]
    pub struct Suyo {
        pub cert: CertificateDer<'static>,
        clave: Vec<u8>,
    }

    impl Suyo {
        pub fn huella(&self) -> String {
            crate::hash::sha256_bytes(&self.cert)
        }
    }

    pub fn hecho(nombre: &str, años: [i32; 2]) -> Suyo {
        let clave = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("clave");
        let mut datos = rcgen::CertificateParams::new(vec![nombre.to_owned()]).expect("datos");
        datos.not_before = rcgen::date_time_ymd(años[0], 1, 1);
        datos.not_after = rcgen::date_time_ymd(años[1], 1, 1);
        let cert = datos.self_signed(&clave).expect("firmado");
        Suyo {
            cert: cert.der().clone(),
            clave: clave.serialize_der(),
        }
    }

    /// Su dirección y cuántas veces se ha llegado a hablar con él. Con `firma`, enseña un certificado con la clave de otro.
    pub async fn delante(
        de: &str,
        suyo: &Suyo,
        firma: Option<&Suyo>,
    ) -> (String, Arc<AtomicUsize>) {
        let clave = firma.unwrap_or(suyo).clave.clone();
        let cripto = Arc::new(aws_lc_rs::default_provider());
        let clave = PrivateKeyDer::try_from(clave).expect("clave");
        let firma_con = cripto.key_provider.load_private_key(clave).expect("clave");
        let ensena =
            tokio_rustls::rustls::sign::CertifiedKey::new(vec![suyo.cert.clone()], firma_con);
        let config = ServerConfig::builder_with_provider(cripto)
            .with_safe_default_protocol_versions()
            .expect("versiones")
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(
                tokio_rustls::rustls::sign::SingleCertAndKey::from(ensena),
            ));
        let puerta = TlsAcceptor::from(Arc::new(config));
        let oye = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let donde = format!("https://{}", oye.local_addr().expect("dirección"));
        let hablado = Arc::new(AtomicUsize::new(0));
        let (cuenta, de) = (hablado.clone(), de.replace("http://", ""));
        tokio::spawn(async move {
            while let Ok((toma, _)) = oye.accept().await {
                let (puerta, cuenta, de) = (puerta.clone(), cuenta.clone(), de.clone());
                tokio::spawn(async move {
                    let Ok(mut dentro) = puerta.accept(toma).await else {
                        return;
                    };
                    cuenta.fetch_add(1, Ordering::SeqCst);
                    let mut otro = tokio::net::TcpStream::connect(de)
                        .await
                        .expect("el de atrás");
                    let _ = tokio::io::copy_bidirectional(&mut dentro, &mut otro).await;
                });
            }
        });
        (donde, hablado)
    }
}

fn no_vale<T: std::fmt::Debug>(fin: crate::Result<T>) -> super::Certificado {
    let e = fin.expect_err("no puede entrar");
    match e.downcast_ref::<Fallo>() {
        Some(Fallo::Certificado(c)) => (**c).clone(),
        otro => panic!("{otro:?}: {e}"),
    }
}

/// En la red de una empresa, quien contesta enseña un certificado suyo. Lo que baja la app para sí misma no sigue, y se dice
/// qué pasa y qué hacer, en vez de que no se pudo conectar.
#[tokio::test]
async fn con_una_red_que_se_pone_en_medio_se_dice() {
    use crate::fallos::{EN_MEDIO, causa, en_frase};
    use con_cifrado::{delante, hecho};
    let casa = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let de_la_empresa = hecho("127.0.0.1", [2025, 2090]);
    let (donde, hablado) = delante(&casa.direccion(), &de_la_empresa, None).await;
    let pedido = reqwest::Client::new().get(&donde).send().await;
    let error = pedido.expect_err("no es de fiar");
    assert_eq!(
        causa(&error),
        EN_MEDIO.replacen("No se puede", "no se puede", 1)
    );
    assert_eq!(en_frase(Box::new(error)), EN_MEDIO);
    assert_eq!(hablado.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// Si el certificado no vale no se le dice ni quién es la persona. Si dice que es el suyo se entra, y solo con ese.
#[tokio::test]
async fn el_certificado_que_se_da_por_suyo_vale_y_ninguno_mas() {
    use super::Pega;
    use con_cifrado::{delante, hecho};
    let casa = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    for (como, cert, pega) in [
        (
            "hecho en casa",
            hecho("127.0.0.1", [2025, 2090]),
            Some(Pega::Desconocido),
        ),
        ("de otro nombre", hecho("nas.example", [2025, 2090]), None),
        ("caducado", hecho("127.0.0.1", [2020, 2021]), None),
        (
            "caducado y de otro nombre",
            hecho("nas.example", [2020, 2021]),
            None,
        ),
    ] {
        let (donde, hablado) = delante(&casa.direccion(), &cert, None).await;
        let hablo = || hablado.load(std::sync::atomic::Ordering::SeqCst);
        let m = EngineManager::nueva(Store::en_memoria().expect("base"));
        let visto = no_vale(
            m.entrar_en_servidor(&donde, USUARIO, CONTRASENA, None)
                .await,
        );
        println!("{como}: {:?}", visto.pega);
        assert_eq!(visto.huella, cert.huella(), "{como}");
        assert_eq!(format!("https://{}", visto.donde), donde, "{como}");
        assert_ne!(visto.pega, Pega::HaCambiado, "{como}");
        assert!(
            pega.is_none_or(|p| p == visto.pega),
            "{como}: {:?}",
            visto.pega
        );
        assert_eq!(hablo(), 0, "{como}: se le ha hablado");
        // La de otro no sirve: se vuelve a preguntar, y dice que no es la que se guardó.
        let otra = hecho("127.0.0.1", [2025, 2090]).huella();
        let visto = no_vale(
            m.entrar_en_servidor(&donde, USUARIO, CONTRASENA, Some(&otra))
                .await,
        );
        assert_eq!((visto.pega, hablo()), (Pega::HaCambiado, 0), "{como}");
        // Con la suya, sí, y queda guardada.
        let (servidor, _) = m
            .entrar_en_servidor(&donde, USUARIO, CONTRASENA, Some(&visto.huella))
            .await
            .unwrap_or_else(|e| panic!("{como}: {e}"));
        assert_eq!(servidor.huella.as_deref(), Some(&*visto.huella), "{como}");
        assert!(m.repasar_servidor(ID).await.is_ok(), "{como}");
        // Si deja de fiarse, otra vez no vale.
        m.fiarse_del_servidor(ID, None).expect("se guarda");
        let fin = m.repasar_servidor(ID).await;
        assert!(matches!(fin, Err(Fallo::Certificado(_))), "{como}: {fin:?}");
        assert!(!m.contesta_el_servidor(ID), "{como}");
    }
}

/// En la misma dirección hay ahora otro certificado: no se le da el testigo hasta que la persona lo diga.
#[tokio::test]
async fn si_el_certificado_cambia_se_vuelve_a_preguntar() {
    use super::Pega;
    use con_cifrado::{delante, hecho};
    let casa = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let (uno, otro) = (
        hecho("127.0.0.1", [2025, 2090]),
        hecho("127.0.0.1", [2025, 2091]),
    );
    let (donde, _) = delante(&casa.direccion(), &uno, None).await;
    let m = EngineManager::nueva(Store::en_memoria().expect("base"));
    let (servidor, _) = m
        .entrar_en_servidor(&donde, USUARIO, CONTRASENA, Some(&uno.huella()))
        .await
        .expect("entra");
    assert!(m.repasar_servidor(ID).await.is_ok());
    let (nueva, hablado) = delante(&casa.direccion(), &otro, None).await;
    let hablo = || hablado.load(std::sync::atomic::Ordering::SeqCst);
    let store = m.store();
    store
        .guardar_servidor(&super::Servidor {
            direccion: nueva,
            ..servidor
        })
        .expect("se guarda");
    // Como al volver a buscarlo: la conexión de antes ya no está.
    m.fiarse_del_servidor(ID, Some(uno.huella()))
        .expect("igual");
    let Err(Fallo::Certificado(visto)) = m.repasar_servidor(ID).await else {
        panic!("no puede valer");
    };
    assert_eq!((visto.pega, hablo()), (Pega::HaCambiado, 0));
    assert_eq!(visto.huella, otro.huella());
    m.fiarse_del_servidor(ID, Some(visto.huella))
        .expect("igual");
    assert!(m.repasar_servidor(ID).await.is_ok() && hablo() > 0);
}

/// El certificado lo ve cualquiera que llame. Quien lo enseñe sin tener su clave no pasa, aunque la huella sea la suya.
#[tokio::test]
async fn con_el_certificado_y_sin_su_clave_no_se_entra() {
    use con_cifrado::{delante, hecho};
    let casa = DeMentira::nuevo(Dialecto::Jellyfin, cosas(), video());
    let (suyo, de_otro) = (
        hecho("127.0.0.1", [2025, 2090]),
        hecho("127.0.0.1", [2025, 2090]),
    );
    let (donde, hablado) = delante(&casa.direccion(), &suyo, Some(&de_otro)).await;
    let m = EngineManager::nueva(Store::en_memoria().expect("base"));
    let fin = m
        .entrar_en_servidor(&donde, USUARIO, CONTRASENA, Some(&suyo.huella()))
        .await;
    assert!(fin.is_err());
    assert_eq!(hablado.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(m.store().servidores().expect("base").is_empty());
}

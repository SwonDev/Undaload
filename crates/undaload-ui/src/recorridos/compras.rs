//! Entrar en itch.io, guardar lo comprado y tenerlo al día. La tienda es de mentira: contesta lo que dice su
//! documentación, y sus archivos los da un servidor de este Mac.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;

use serde_json::json;
use undaload_sources::compras::Servidor as Tienda;
use undaload_sources::cuentas::Sitio;

use super::internet::{self, Servidor};
use super::{Persona, casa, recorrido};
use crate::compras::{self, Salud, guardar};
use crate::runtime::LLAVERO;
use crate::state::State;

const SECRETA: &str = "clave-de-mentira-123";

fn puerto(servidor: &Servidor) -> u16 {
    let url = servidor.url("");
    let puerto = url
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .expect("puerto");
    puerto.parse().expect("puerto")
}

/// Los archivos del juego, con esa versión del de Mac.
fn archivos(version: u64, mide: usize) -> String {
    json!({ "uploads": [
        { "id": 10, "filename": "faro.txt", "display_name": "El faro para Mac", "type": "default", "size": mide,
          "storage": "build", "build": { "id": version, "version": version, "user_version": format!("1.{version}") },
          "platforms": { "osx": "all" } },
        { "id": 11, "filename": "faro-win.zip", "type": "default", "size": 9, "storage": "hosted",
          "platforms": { "windows": "all" } },
    ]})
    .to_string()
}

fn poner_tienda(base: &str) {
    let clave = json!({ "access_token": SECRETA, "token_type": "bearer",
        "scope": "profile:me profile:owned game:view:uploads" });
    let compradas = json!({ "owned_keys": [{ "id": 1001, "game_id": 1, "created_at": "2026-01-02T03:04:05Z",
        "game": { "id": 1, "title": "El faro", "url": "https://ola.itch.io/faro", "classification": "game",
            "traits": ["p_osx", "p_windows"], "user": { "username": "ola" } } }]});
    internet::poner(&format!("{base}/oauth/token"), clave.to_string());
    internet::poner(&format!("{base}/oauth/revoke"), "{}");
    internet::poner(
        &format!("{base}/profile/owned-keys?page=1&"),
        compradas.to_string(),
    );
    internet::poner(
        &format!("{base}/profile/owned-keys?page=2&"),
        r#"{"owned_keys":[]}"#,
    );
    internet::poner(
        &format!("{base}/profile"),
        r#"{"user":{"username":"ola","display_name":"Ola Marina"}}"#,
    );
}

/// Pone la tienda de mentira en la app, que al abrirse va a la de verdad.
fn a_la_de_mentira(p: &mut Persona, puerto: u16) {
    p.rt.update(move |s, _| {
        s.compras.cliente = Some("de-prueba");
        s.compras.servidor = Tienda::de_ensayo(puerto);
        s.entorno.cuentas().ensayar(Sitio::Itch, puerto);
    });
    p.mira();
}

/// Lo que hace el navegador cuando la persona dice que sí.
fn di_que_si(pagina: &str) -> String {
    let url = reqwest::Url::parse(pagina).expect("página");
    assert_eq!(url.host_str(), Some("itch.io"));
    let campo = |cual: &str| {
        let suyo = url.query_pairs().find(|(n, _)| n == cual);
        suyo.expect("campo").1.into_owned()
    };
    let vuelta = reqwest::Url::parse(&campo("redirect_uri")).expect("vuelta");
    let puerto = vuelta.port().expect("puerto");
    let mut c = TcpStream::connect(("127.0.0.1", puerto)).expect("espera la vuelta");
    let pide = format!(
        "GET /callback?code=abc&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        campo("state")
    );
    c.write_all(pide.as_bytes()).expect("vuelve");
    let mut dicho = String::new();
    c.read_to_string(&mut dicho).expect("contesta");
    dicho
}

fn copias(s: &State) -> Vec<(String, Salud)> {
    let version = |c: &compras::Copia| c.archivo.version.dicha().unwrap_or_default();
    let copias = s.compras.registro.copias.iter();
    copias.map(|c| (version(c), c.salud)).collect()
}

recorrido!(
    /// Entra en la web de la tienda, ve lo suyo, lo guarda en su carpeta cerrando la app a medias, le llega una
    /// versión nueva y sale. La clave solo está en el Llavero, y lo guardado se queda.
    entrar_guardar_ponerlo_al_dia_y_salir,
    || {
        let uno = vec![b'1'; 1_200_000];
        let ruta = "uploads/10/download?download_key_id=1001";
        let lento = Servidor::lento(&[(ruta, &uno)]);
        let suyo = puerto(&lento);
        let base = format!("http://127.0.0.1:{suyo}");
        poner_tienda(&base);
        internet::poner(&format!("{base}/games/1/uploads"), archivos(1, uno.len()));

        let mut p = Persona::abre();
        a_la_de_mentira(&mut p, suyo);
        // Con las webs en el navegador del Mac, que es donde esta prueba puede hacer de persona. En el de Undaload la
        // vuelta la prueba `compras::entrar`.
        p.rt.update(|s, _| {
            s.preferencias.paginas_aqui = false;
            compras::ir(s);
        });
        p.mira();
        p.pulsa("compras-principal");
        let paginas = p.rt.take_url_requests();
        let [pagina] = paginas.as_slice() else {
            panic!("se abre una página: {paginas:?}")
        };
        assert!(di_que_si(pagina).contains("Undaload"));
        p.hasta("está dentro y con su lista", |s| {
            compras::dentro(s) && s.compras.registro.lista.len() == 1
        });
        p.hasta_ver("El faro");
        let llavero = p.s().entorno.llavero();
        let guardada = llavero.read_account(LLAVERO, Sitio::Itch.en_el_llavero());
        assert!(guardada.expect("leer").is_some());
        assert!(
            internet::pedidas().iter().all(|u| !u.contains(SECRETA)),
            "la clave no va en ninguna dirección"
        );

        // Lo guarda en su carpeta.
        let destino = casa().join("Copias");
        std::fs::create_dir_all(&destino).expect("carpeta");
        let suya = destino.clone();
        p.rt.update(move |s, _| guardar::en_carpeta(s, &suya));
        p.pulsa("guardar-compras");
        p.hasta("se sabe qué archivos tiene", |s| {
            guardar::cuenta(s, &[1]).archivos == [(1, 10)]
        });
        p.pulsa("aceptar-compras");
        p.hasta("va bajando", |s| s.filas().iter().any(|f| f.progreso > 5.0));
        p.cierra();

        // Al volver sigue donde estaba y acaba.
        let mut p = Persona::abre();
        a_la_de_mentira(&mut p, suyo);
        p.hasta("está guardado", |s| copias(s).len() == 1);
        let copia = p.s().compras.registro.copias[0].clone();
        assert!(copia.ruta.starts_with(destino.join("itch.io/El faro")));
        assert_eq!(std::fs::read(&copia.ruta).expect("leer"), uno);
        assert_ne!(copia.salud, Salud::NoMide);

        // Su autor sube otra.
        let dos = vec![b'2'; 5_000];
        let nuevo = Servidor::nuevo(&[(ruta, &dos)]);
        let suyo = puerto(&nuevo);
        let base = format!("http://127.0.0.1:{suyo}");
        poner_tienda(&base);
        internet::poner(&format!("{base}/games/1/uploads"), archivos(2, dos.len()));
        a_la_de_mentira(&mut p, suyo);
        p.rt.update(|s, _| guardar::mirar_nuevas(s));
        p.hasta("sabe que hay otra", |s| guardar::nuevas(s, 1).len() == 1);
        assert_eq!(copias(p.s()).len(), 1, "no baja nada sin que se lo digan");
        p.rt.update(|s, _| {
            compras::ir(s);
            compras::abrir(s, Some(1));
        });
        p.pulsa("compra-principal");
        p.hasta("están las dos", |s| copias(s).len() == 2);
        assert_eq!(std::fs::read(&copia.ruta).expect("la de antes"), uno);
        assert!(guardar::nuevas(p.s(), 1).is_empty());

        // Sale: ni clave ni lista, y los archivos donde estaban.
        p.rt.update(|s, _| crate::cuentas::quitar(s, Sitio::Itch));
        p.hasta("se lo dice a itch.io", |_| {
            internet::pedidas()
                .iter()
                .any(|u| u.ends_with("/oauth/revoke"))
        });
        p.hasta("no queda la clave", |s| {
            let llavero = s.entorno.llavero();
            let hay = llavero.read_account(LLAVERO, Sitio::Itch.en_el_llavero());
            matches!(hay, Ok(None))
        });
        assert!(!compras::dentro(p.s()) && copia.ruta.exists());
        p.cierra();
        let escrito = std::fs::read_to_string(super::datos().join("compras.json")).expect("leer");
        assert!(escrito.contains("El faro") && !escrito.contains(SECRETA));
        let ajustes = std::fs::read_to_string(super::datos().join("ajustes.json")).expect("leer");
        assert!(!ajustes.contains(SECRETA));
    }
);

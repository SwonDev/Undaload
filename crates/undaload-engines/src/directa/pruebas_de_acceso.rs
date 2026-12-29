//! Un servidor que pide usuario y contraseña: solo los ve él, no se escriben en ningún sitio y una vez puestos no se
//! vuelven a preguntar. Reutiliza los dos servidores de las cuentas: el que los pide y el que guarda el archivo.

use base64::Engine as _;

use super::pruebas::{dir_temporal, esperar_estado};
use super::pruebas_de_cuentas::{Banco, LARGO, Negativa};
use super::*;

const PIDE: &str = "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"Archivos\"";
const CLAVE: &str = "s3creta:ñ";

fn buena() -> String {
    let junto = base64::engine::general_purpose::STANDARD.encode(format!("ana:{CLAVE}"));
    format!("authorization: basic {}", junto.to_ascii_lowercase())
}

async fn abrir() -> (Banco, PathBuf, PathBuf, Directas) {
    let banco = Banco::abrir_con(
        Negativa {
            sin: PIDE,
            otra: PIDE,
            buena: "",
        },
        buena(),
    )
    .await;
    let (estado, destino) = (dir_temporal("acceso"), dir_temporal("acceso-dest"));
    let politica = PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024);
    let d = Directas::con_politica(&estado, politica);
    (banco, estado, destino, d)
}

fn suya(clave: &str) -> Credencial {
    Credencial::nueva("ana", clave).expect("credencial")
}

fn llegado(a: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    bloquear(a).iter().map(|p| p.to_ascii_lowercase()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn se_preguntan_una_vez_y_solo_los_ve_quien_los_pide() {
    let (banco, estado, destino, d) = abrir().await;
    assert_eq!(
        d.mirar_archivo(&banco.url()).await.expect("sondeo"),
        Sondeo::ConPuerta
    );
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let puerta = d.puerta(&id).expect("los pide");
    assert_eq!(
        puerta.origen,
        format!("http://127.0.0.1:{}", banco.puerto())
    );
    assert_eq!(puerta.que, Pega::Faltan);
    assert!(puerta.en_claro());
    // No es un enlace perdido: no se le busca otro ni se ofrece su página.
    assert!(!d.perdido(&id) && d.pagina_del_fallo(&id).is_none());
    // Al abrir la app otra vez se sigue sabiendo.
    let otra = Directas::nueva_para_pruebas(&estado);
    assert_eq!(otra.puerta(&id), Some(puerta.clone()));
    drop(otra);

    // Los malos no se quedan puestos.
    let no = d.llamar(&id, suya("otra")).await.expect_err("mala");
    assert!(no.contains("No los reconoce"), "{no}");
    assert!(!d.accesos().hay(&puerta.origen));
    // Ni quitan los que ya hubiera.
    d.accesos().poner(&puerta.origen, suya(CLAVE));
    d.llamar(&id, suya("otra")).await.expect_err("mala");
    assert!(d.accesos().hay(&puerta.origen));
    d.accesos().quitar(&puerta.origen);

    d.llamar(&id, suya(CLAVE)).await.expect("buena");
    d.retomar(&id).expect("retomar");
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert_eq!(
        std::fs::read(t.ruta.expect("ruta")).expect("leer"),
        vec![b'm'; LARGO]
    );
    assert_eq!(d.puerta(&id), None);

    assert!(
        llegado(&banco.al_sitio)
            .iter()
            .any(|p| p.contains(&buena()))
    );
    let al_almacen = llegado(&banco.al_almacen);
    assert!(al_almacen.len() > 1, "bajó por partes");
    assert!(al_almacen.iter().all(|p| !p.contains("authorization")));
    for entrada in std::fs::read_dir(&estado).expect("estado").flatten() {
        let guardado = std::fs::read(entrada.path()).unwrap_or_default();
        let guardado = String::from_utf8_lossy(&guardado).into_owned();
        assert!(
            !guardado.contains("s3creta") && !guardado.contains("\"ana"),
            "{:?}",
            entrada.path()
        );
    }

    // Otra del mismo servidor ya no pregunta.
    let segunda = d
        .agregar(&format!("{}?2", banco.url()), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &segunda, EstadoDescarga::Completada).await;
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test(flavor = "multi_thread")]
async fn unos_que_ya_no_valen_se_prueban_una_vez_y_en_privado_ninguno() {
    let (banco, estado, destino, d) = abrir().await;
    let origen = format!("http://127.0.0.1:{}", banco.puerto());
    d.accesos().poner(&origen, suya("vieja"));
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.puerta(&id).map(|p| p.que), Some(Pega::NoValen));
    let con = |p: &String| p.contains("authorization");
    assert_eq!(
        llegado(&banco.al_sitio).iter().filter(|p| con(p)).count(),
        1
    );

    d.cuentas().callar(true);
    d.accesos().poner(&origen, suya(CLAVE));
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.puerta(&id).map(|p| p.que), Some(Pega::Callada));
    assert_eq!(
        llegado(&banco.al_sitio).iter().filter(|p| con(p)).count(),
        1,
        "en privado no sale"
    );

    d.cuentas().callar(false);
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Los que venían en la dirección y no valen se cambian por los que se escriban.
#[tokio::test(flavor = "multi_thread")]
async fn lo_escrito_manda_sobre_lo_que_llevara_la_direccion() {
    let (banco, estado, destino, d) = abrir().await;
    let con = banco.url().replace("://", "://ana:mala@");
    let id = d.agregar(&con, None, destino.clone()).expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.puerta(&id).map(|p| p.que), Some(Pega::NoValen));
    d.llamar(&id, suya(CLAVE)).await.expect("buena");
    d.retomar(&id).expect("retomar");
    esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    for p in llegado(&banco.al_sitio) {
        assert!(p.matches("authorization:").count() <= 1, "{p}");
    }
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// A quien pide otra cosa no se le sabe contestar: sigue siendo un enlace que no se da.
#[tokio::test(flavor = "multi_thread")]
async fn a_otras_maneras_de_pedirlo_no_se_pregunta() {
    let (banco, estado, destino, d) = abrir().await;
    banco.contestar("401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"x\"");
    let id = d
        .agregar(&banco.url(), None, destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    assert_eq!(d.puerta(&id), None);
    assert!(d.perdido(&id));
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

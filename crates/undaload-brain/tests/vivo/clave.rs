//! El motor solo le contesta a la app: ni a una web ni a otro programa de este Mac.

use undaload_brain::assistant::MachineFacts;
use undaload_brain::instalador::{Eleccion, Lugares};
use undaload_brain::servidor::{EnDisco, Servidor};

/// Un servicio de herramientas sin clave dejaba que cualquier web mandara en el ordenador (CVE-2025-49596).
#[tokio::test]
#[ignore = "carga el modelo"]
async fn sin_su_clave_el_motor_no_contesta() {
    let datos = std::env::temp_dir().join(format!("undaload-clave-{}", std::process::id()));
    let lugares = Lugares::del_usuario(&datos);
    let equipo = MachineFacts::probe();
    let instalacion = lugares
        .instalada(&equipo, Eleccion::default())
        .expect("modelo y motor en disco");
    let servidor = Servidor::arrancar(&instalacion, &equipo, &lugares.propia, EnDisco::DePaso)
        .await
        .expect("arranca");
    let cliente = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("cliente");
    let habla = format!("{}/v1/chat/completions", servidor.base());
    let modelos = format!("{}/v1/models", servidor.base());
    let con_origen = |r: reqwest::RequestBuilder| r.header("origin", "https://malo.example");
    for (como, pide) in [
        ("sin clave", cliente.get(&modelos)),
        ("hablarle sin clave", cliente.post(&habla).body("{}")),
        (
            "con otra clave",
            cliente.post(&habla).bearer_auth("mala").body("{}"),
        ),
        ("desde una web", con_origen(cliente.post(&habla).body("{}"))),
    ] {
        let estado = pide.send().await.expect(como).status().as_u16();
        assert!(matches!(estado, 401 | 403), "{como}: {estado}");
    }
    let suya = cliente.get(&modelos).bearer_auth(servidor.clave());
    assert!(suya.send().await.expect("contesta").status().is_success());
    drop(servidor);
    let _ = std::fs::remove_dir_all(&datos);
}

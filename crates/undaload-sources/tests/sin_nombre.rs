//! Qué fuentes contestan sin decirles qué programa pregunta, para saber a cuáles hay que decírselo por Tor.
//! Una petición a cada una, y ninguna más: `cargo test -p undaload-sources --test sin_nombre -- --ignored --nocapture`

use undaload_encierro as _;

use std::sync::Arc;
use std::time::Duration;

use undaload_sources::adaptadores;
use undaload_sources::category::Category;
use undaload_sources::source::SourceKind;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: una petición a cada fuente"]
async fn las_que_contestan_sin_nombre() {
    let cliente = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .expect("cliente");
    let turno = Arc::new(tokio::sync::Semaphore::new(6));
    let mut todas = tokio::task::JoinSet::new();
    for kind in SourceKind::ALL.into_iter().filter(|k| !k.es_plataforma()) {
        let base = adaptadores::bases(kind).and_then(|b| b.first());
        let clases = [
            None,
            Some(Category::Movies),
            Some(Category::Music),
            Some(Category::Libros),
            Some(Category::Games),
            Some(Category::Recursos),
            Some(Category::Modelos),
        ];
        let ruta = clases
            .into_iter()
            .find_map(|c| adaptadores::rutas(kind, "linux", c).into_iter().next());
        let (Some(base), Some(ruta)) = (base, ruta) else {
            println!("SIN\t{}\tno tiene una dirección fija", kind.id());
            continue;
        };
        let url = if ruta.starts_with("http") {
            ruta
        } else {
            format!("{base}{ruta}")
        };
        let host = reqwest::Url::parse(&url).ok();
        let host = host.and_then(|u| u.host_str().map(str::to_owned));
        let (cliente, turno) = (cliente.clone(), turno.clone());
        todas.spawn(async move {
            let _uno = turno.acquire().await;
            let dicho = match cliente.get(&url).header("Accept", "*/*").send().await {
                Ok(r) => {
                    let estado = r.status().as_u16();
                    let mide = r.bytes().await.map_or(0, |b| b.len());
                    format!("{estado}\t{mide}")
                }
                Err(e) => format!(
                    "ERROR\t{}",
                    if e.is_timeout() {
                        "tarda"
                    } else {
                        "no conecta"
                    }
                ),
            };
            println!(
                "FUENTE\t{}\t{}\t{dicho}",
                kind.id(),
                host.unwrap_or_default()
            );
        });
    }
    todas.join_all().await;
}

//! Las carátulas, contra las fichas de verdad y con obras libres o de dominio público:
//!
//! ```sh
//! cargo test -p undaload-sources --test caratulas_en_vivo -- --ignored --nocapture
//! ```

use undaload_encierro as _;

use std::time::Duration;

use undaload_sources::caratulas::{Buscada, Sin, buscar, traer};
use undaload_sources::net::ReqwestTransport;

async fn pedir(que: Buscada) -> Result<Vec<u8>, Sin> {
    let red = ReqwestTransport::new(Duration::from_secs(20), None).solo_publico();
    let imagen = buscar(&red, &que).await;
    println!("{que:?}: {:?}", imagen.as_ref().map(Vec::len));
    imagen
}

fn es_jpeg_o_png(datos: &[u8]) -> bool {
    datos.starts_with(&[0xff, 0xd8, 0xff]) || datos.starts_with(b"\x89PNG")
}

#[tokio::test]
#[ignore = "en vivo: pregunta a TVmaze"]
async fn en_vivo_de_una_serie_libre() {
    let que = Buscada::Episodio {
        nombres: vec!["Pioneer One".to_owned()],
        numero: Some((1, 1)),
    };
    assert!(es_jpeg_o_png(&pedir(que).await.expect("tiene cartel")));
    let nadie = Buscada::Episodio {
        nombres: vec!["Una serie que no existe de Undaload".to_owned()],
        numero: None,
    };
    assert_eq!(pedir(nadie).await, Err(Sin::Ninguna));
}

#[tokio::test]
#[ignore = "en vivo: pregunta a Open Library"]
async fn en_vivo_de_un_audiolibro() {
    let que = Buscada::Libro {
        titulo: "Walden".to_owned(),
        autor: "Henry David Thoreau".to_owned(),
    };
    assert!(es_jpeg_o_png(&pedir(que).await.expect("tiene portada")));
}

/// Wikidata limita a quien pregunta sin identificarse: que pida esperar no es un fallo.
#[tokio::test]
#[ignore = "en vivo: pregunta a Wikidata y a Commons"]
async fn en_vivo_de_una_pelicula_de_dominio_publico() {
    let que = Buscada::Pelicula {
        titulo: "Metropolis".to_owned(),
        año: 1927,
    };
    match pedir(que).await {
        Ok(imagen) => assert!(es_jpeg_o_png(&imagen)),
        // Si piden que se pregunte menos, no es un fallo.
        Err(e) => assert_eq!(e, Sin::Espera),
    }
}

/// La da otro servidor, al que redirige el suyo.
#[tokio::test]
#[ignore = "en vivo: pide un ejemplo público a Hugging Face"]
async fn en_vivo_el_ejemplo_de_un_modelo() {
    let red = ReqwestTransport::new(Duration::from_secs(20), None).solo_publico();
    let url = "https://huggingface.co/speridlabs/iris-360/resolve/main/assets/gallery/bedroom.webp";
    let imagen = traer(&red, url).await.expect("ejemplo");
    assert!(imagen.starts_with(b"RIFF"));
}

/// «Beneath a Steel Sky», gratuito desde 2003.
#[tokio::test]
#[ignore = "en vivo: pide una portada a ScummVM"]
async fn en_vivo_la_portada_de_un_juego() {
    let red = ReqwestTransport::new(Duration::from_secs(20), None).solo_publico();
    let url = "https://www.scummvm.org/data/screenshots/sky/sky/sky_dos_en_1_1_full.png";
    assert!(es_jpeg_o_png(&traer(&red, url).await.expect("portada")));
}

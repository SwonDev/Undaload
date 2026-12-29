//! Las fichas públicas de verdad, con autores y canales de contenido libre.
//! `cargo test -p undaload-sources --test autoria_en_vivo -- --ignored --nocapture`

use undaload_encierro as _;

use std::time::Duration;

use undaload_sources::autoria::{self, Clase};
use undaload_sources::net::ReqwestTransport;

async fn pausa() {
    tokio::time::sleep(Duration::from_millis(1_200)).await;
}

fn red() -> ReqwestTransport {
    ReqwestTransport::new(Duration::from_secs(30), None).solo_publico()
}

#[tokio::test]
#[ignore = "sale a Internet"]
async fn open_library_y_musicbrainz() {
    let red = red();
    let autores = autoria::buscar_autores(&red, "Cory Doctorow").await;
    let autores = autoria::quienes("Cory Doctorow", autores.expect("Open Library"));
    println!("autores: {autores:?}");
    let libros = autoria::obras(&red, &autores[0].id).await.expect("libros");
    println!("libros: {} · {:?}", libros.len(), libros.first());
    assert!(!libros.is_empty());

    let artistas = autoria::buscar_artistas(&red, "Kevin MacLeod").await;
    let artistas = autoria::quienes("Kevin MacLeod", artistas.expect("MusicBrainz"));
    println!("artistas: {artistas:?}");
    pausa().await;
    let discos = autoria::obras(&red, &artistas[0].id).await.expect("discos");
    println!("discos de Kevin MacLeod: {}", discos.len());
    assert!(!discos.is_empty());

    // Alguien con más de cien discos: tienen que llegar todas las páginas.
    pausa().await;
    let todos = autoria::obras(&red, "mb:83d91898-7763-47d7-b03b-b92132375c47")
        .await
        .expect("Pink Floyd");
    println!("discos de Pink Floyd: {}", todos.len());
    // Sin directos ni recopilatorios quedan muchos menos que en total, pero más que en una página.
    assert!(todos.len() > 50);
}

#[tokio::test]
#[ignore = "sale a Internet"]
async fn wikidata_dice_quien_dirige_y_que() {
    let red = red();
    let gente = autoria::buscar_en_wikidata(&red, "Colin Levy").await;
    let gente = autoria::quienes("Colin Levy", gente.expect("Wikidata"));
    println!("dirección: {gente:?}");
    if let Some(director) = gente.iter().find(|f| f.clase == Clase::Direccion) {
        let cine = autoria::obras(&red, &director.id).await.expect("SPARQL");
        println!("películas: {cine:?}");
    }
    // Kubrick, para que la consulta de películas devuelva algo seguro.
    let cine = autoria::obras(&red, "wd:Q2001").await.expect("SPARQL");
    println!("películas de Q2001: {}", cine.len());
    assert!(!cine.is_empty());
}

#[tokio::test]
#[ignore = "sale a Internet"]
async fn canales_de_peertube_y_de_youtube() {
    let red = red();
    let canales = autoria::buscar_canales(&red, "Blender")
        .await
        .expect("SepiaSearch");
    println!("canales: {}", canales.len());
    let canal = canales.first().expect("algún canal");
    println!("primero: {canal:?}");
    let videos = autoria::obras(&red, &canal.id)
        .await
        .expect("vídeos del canal");
    println!("vídeos: {} · {:?}", videos.len(), videos.first());
    // El canal de Blender en YouTube.
    let videos = autoria::obras(&red, "yt:UCSMOQeBJ2RAnuFungnQOxLg")
        .await
        .expect("canal de YouTube");
    println!("YouTube: {} · {:?}", videos.len(), videos.first());
    assert!(!videos.is_empty());
}

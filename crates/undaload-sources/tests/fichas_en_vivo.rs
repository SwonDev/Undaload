//! Preguntas de verdad a las fichas públicas. Van aparte: `cargo test --test fichas_en_vivo -- --ignored`.

use undaload_encierro as _;

use std::time::Duration;

use undaload_sources::entera::{Clase, Familia};
use undaload_sources::fichas::{LoDe, Tipo, averiguar};
use undaload_sources::net::ReqwestTransport;

fn red() -> ReqwestTransport {
    ReqwestTransport::new(Duration::from_secs(12), None).solo_publico()
}

#[tokio::test]
#[ignore = "usa la red"]
async fn de_una_serie_se_saben_las_temporadas_aunque_se_escriba_a_medias() {
    let f = averiguar(&red(), "one punch", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    println!(
        "{} {:?} · {}",
        f.nombre,
        f.nombres,
        f.que_es(Familia::Serie, None)
    );
    let serie = f.serie.expect("es una serie");
    assert!(serie.temporadas.len() >= 3);
    assert_eq!(serie.temporadas[0].episodios.len(), 12);
    let f = averiguar(&red(), "juego de tronos", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    println!("{} {:?}\n{:?}", f.nombre, f.nombres, f.lecturas);
    assert_eq!(f.serie.expect("es una serie").temporadas.len(), 8);
}

#[tokio::test]
#[ignore = "usa la red"]
async fn de_una_saga_se_saben_sus_peliculas_y_de_dune_que_hay_varias_cosas() {
    let f = averiguar(&red(), "el señor de los anillos", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    println!("{} {:?}\n{:#?}", f.nombre, f.nombres, f.obras);
    assert!(
        f.obras
            .iter()
            .filter(|o| o.clase == Clase::Peliculas)
            .count()
            >= 3
    );
    let f = averiguar(&red(), "dune", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    println!(
        "{} {:?}\n{:?}\n{:#?}",
        f.nombre,
        f.nombres,
        f.otras_lecturas(Familia::Cine),
        f.obras
    );
    assert!(f.lecturas.iter().any(|l| l.tipo == Tipo::Libro));
}

#[tokio::test]
#[ignore = "usa la red"]
async fn de_un_grupo_sus_discos_y_de_una_autora_sus_libros() {
    use undaload_sources::Category;
    let f = averiguar(&red(), "pink floyd", Some(Category::Music), LoDe::NoConsta)
        .await
        .expect("contestan");
    println!("{} {}", f.nombre, f.obras.len());
    assert!(
        f.obras
            .iter()
            .any(|o| o.nombre.contains("Dark Side") && o.año == Some(1973))
    );
    let f = averiguar(
        &red(),
        "brandon sanderson",
        Some(Category::Libros),
        LoDe::NoConsta,
    )
    .await
    .expect("contestan");
    println!("{} {}", f.nombre, f.obras.len());
    assert!(f.obras.iter().any(|o| o.nombre == "Elantris"));
}

//! Títulos corrientes que el filtro no puede parar: cuentos, dibujos, canciones, juegos, medicina, documentales… Si una
//! regla nueva para uno, aquí se ve cuál. La lista es de Wikidata (CC0), por género y sin buscar palabras.

use undaload_encierro as _;

use std::io::Read as _;

use undaload_sources::veto::{Donde, enlace_vetado, vetado};

#[test]
fn ningun_titulo_corriente_se_para() {
    let mut lista = String::new();
    flate2::read::GzDecoder::new(include_bytes!("fixtures/corrientes.txt.gz").as_slice())
        .read_to_string(&mut lista)
        .expect("la lista se lee");
    let titulos: Vec<&str> = lista.lines().filter(|l| !l.starts_with('#')).collect();
    assert!(titulos.len() > 10_000, "faltan títulos: {}", titulos.len());
    let caen: Vec<&str> = std::thread::scope(|hilos| {
        let trozos: Vec<_> = titulos
            .chunks(titulos.len().div_ceil(6))
            .map(|trozo| {
                hilos.spawn(move || {
                    let caen = |t: &&&str| vetado(t, Donde::Corriente) || enlace_vetado(t);
                    trozo.iter().filter(caen).copied().collect::<Vec<_>>()
                })
            })
            .collect();
        trozos
            .into_iter()
            .flat_map(|h| h.join().expect("se lee"))
            .collect()
    });
    assert!(caen.is_empty(), "se paran {}: {caen:#?}", caen.len());
}

//! Sesenta obras de verdad, veinte de ellas difíciles: remakes, títulos repetidos, series que se llaman como una película o un libro y
//! alguna que no existe. Lo que tiene que salir está revisado a mano en `fixtures/sesenta.tsv`. Lo que falta se cuenta; un dato falso
//! es un fallo. Pregunta a los servicios de verdad y despacio, así que tarda: solo se pasa a mano, y puede ir por partes con
//! `UNDALOAD_ESCENA=desde-hasta`.

use std::time::Duration;

use async_trait::async_trait;
use undaload_encierro as _;
use undaload_sources::fichas::detalle::{Cosa, Detalle};
use undaload_sources::fichas::fila::{DeLaLista, Sabido, de_varias};
use undaload_sources::net::client::ReqwestTransport;
use undaload_sources::net::transport::{HttpTransport, Request, Response, TransportError};
use undaload_sources::publicacion::nombre_llano;

const LISTA: &str = include_str!("fixtures/sesenta.tsv");
/// Obras que se piden de una vez, como hace una lista de Undine.
const A_LA_VEZ: usize = 6;
/// Sin decir qué programa pregunta, Wikimedia deja diez por minuto.
const ENTRE: Duration = Duration::from_millis(6_500);

struct Despacio(ReqwestTransport, tokio::sync::Mutex<()>);

#[async_trait]
impl HttpTransport for Despacio {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        let cabeceras = vec![
            ("User-Agent".to_owned(), "Mozilla/5.0".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        let de_wikimedia = r.url.contains("wikidata.org") || r.url.contains("wikipedia.org");
        if de_wikimedia {
            let turno = self.1.lock().await;
            tokio::time::sleep(ENTRE).await;
            drop(turno);
        }
        self.0.get(Request::get(r.url, cabeceras)).await
    }
}

struct Esperada<'a> {
    obra: DeLaLista,
    /// Año, quién y en qué idioma; lo vacío no se mira. «varias» o «no», si no se puede decir cuál es.
    sale: &'a str,
}

fn lista() -> Vec<Esperada<'static>> {
    let filas = LISTA
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty());
    filas
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let cosa = match c[0] {
                "pelicula" => Cosa::Pelicula,
                "serie" => Cosa::Serie,
                "libro" => Cosa::Libro,
                "disco" => Cosa::Disco,
                "juego" => Cosa::Juego,
                "programa" => Cosa::Programa,
                otra => panic!("{otra}"),
            };
            Esperada {
                obra: DeLaLista {
                    titulo: c[1].to_owned(),
                    autor: Some(c[2].to_owned()).filter(|a| !a.is_empty()),
                    año: c[3].parse().ok(),
                    cosa,
                },
                sale: c[4],
            }
        })
        .collect()
}

/// Lo que es mentira de lo que ha salido.
fn falso(sale: &str, s: &Sabido) -> Option<String> {
    let d = match (sale, s) {
        // No saberlo no es mentir.
        (_, Sabido::SinMirar | Sabido::Varias(_)) | ("no", Sabido::NoConsta) => return None,
        (_, Sabido::NoConsta) => return Some("dice que no consta".to_owned()),
        ("varias" | "no", Sabido::Es(d)) => return Some(format!("da por buena {}", d.que_es)),
        (_, Sabido::Es(d)) => d,
    };
    let campos: Vec<&str> = sale.split(';').collect();
    let (año, quien, idioma) = (campos[0], campos[1], campos[2]);
    if let (Ok(bueno), Some(suyo)) = (año.parse::<u16>(), d.año)
        && bueno.abs_diff(suyo) > 1
    {
        return Some(format!("el año: {suyo}"));
    }
    let suyos: Vec<&String> = d.direccion.iter().chain(&d.autores).collect();
    let apellido = nombre_llano(quien).pop();
    if let Some(a) = apellido
        && !suyos.is_empty()
        && !suyos.iter().any(|s| nombre_llano(s).contains(&a))
    {
        return Some(format!("quién: {suyos:?}"));
    }
    match &d.idioma_original {
        Some(i) if !idioma.is_empty() && !i.contains(idioma) => Some(format!("el idioma: {i}")),
        _ => None,
    }
}

/// Lo que le falta de lo que tiene que llevar una de su clase.
fn falta(cosa: Cosa, d: &Detalle) -> Vec<&'static str> {
    let comunes = [
        ("año", d.año.is_none()),
        ("de qué va", d.sinopsis.is_empty() && d.en_ingles.is_empty()),
        ("género", d.generos.is_empty()),
    ];
    let suyos: &[(&str, bool)] = match cosa {
        Cosa::Pelicula | Cosa::Serie => &[
            ("duración", d.minutos.is_none()),
            ("reparto", d.reparto.is_empty()),
            ("idioma", d.idioma_original.is_none()),
        ],
        Cosa::Libro | Cosa::Disco => &[("autor", d.autores.is_empty())],
        Cosa::Juego | Cosa::Programa => &[
            ("autor", d.autores.is_empty()),
            ("dónde funciona", d.plataformas.is_empty()),
        ],
    };
    let todos = comunes.iter().chain(suyos);
    todos
        .filter(|(_, falta)| *falta)
        .map(|(que, _)| *que)
        .collect()
}

#[tokio::test]
#[ignore = "pregunta a Wikidata, Wikipedia y TVmaze, y tarda"]
async fn ningun_dato_es_falso() {
    let red = Despacio(
        ReqwestTransport::new(Duration::from_secs(15), None),
        tokio::sync::Mutex::new(()),
    );
    let todas = lista();
    let partes = std::env::var("UNDALOAD_ESCENA").ok();
    let (desde, hasta) = partes
        .as_deref()
        .and_then(|p| p.split_once('-'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((0, todas.len()));
    let suyas = &todas[desde..hasta.min(todas.len())];
    let (mut falsos, mut enteras) = (Vec::new(), 0);
    for tanda in suyas.chunks(A_LA_VEZ) {
        let obras: Vec<DeLaLista> = tanda.iter().map(|e| e.obra.clone()).collect();
        let salen = de_varias(&red, &obras, Duration::from_secs(600)).await;
        for (e, s) in tanda.iter().zip(&salen) {
            let dice = match s {
                Sabido::Es(d) => {
                    let falta = falta(e.obra.cosa, d);
                    enteras += usize::from(falta.is_empty());
                    let a_medias = if d.a_medias { ", a medias" } else { "" };
                    format!("{} {:?}, falta {falta:?}{a_medias}", d.nombre, d.año)
                }
                Sabido::Varias(v) => format!("varias: {}", v.len()),
                Sabido::NoConsta => "no consta".to_owned(),
                Sabido::SinMirar => "sin mirar".to_owned(),
            };
            let mal = falso(e.sale, s);
            println!(
                "{}\t{:?}\t{dice}\t{}",
                e.obra.titulo,
                e.obra.año,
                mal.as_deref().unwrap_or("bien")
            );
            falsos.extend(mal.map(|m| format!("{} {:?}: {m}", e.obra.titulo, e.obra.año)));
        }
    }
    println!("{enteras} enteras de {}", suyas.len());
    assert!(falsos.is_empty(), "{falsos:#?}");
}

#[test]
fn la_lista_se_entiende() {
    let todas = lista();
    assert_eq!(todas.len(), 60);
    assert!(
        todas
            .iter()
            .all(|e| matches!(e.sale, "varias" | "no") || e.sale.split(';').count() == 3)
    );
}

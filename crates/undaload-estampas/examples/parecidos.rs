//! Mide cuántas miniaturas de una lista de títulos se confunden con otra, y por qué.
//!
//!     parecidos lista.tsv [ancho alto [pares.tsv]]
//!
//! Cada renglón: título, clase, género y autor, con tabuladores. Las de una misma familia no cuentan: esas tienen
//! que parecerse. Con `pares.tsv` deja allí los pares que se confunden, para mirarlos con `lamina`; lleva los
//! títulos, así que de una lista privada no sale de donde esté.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use undaload_estampas::parecido::{SE_CONFUNDEN, Vista};
use undaload_estampas::{Certeza, Clase, Entendido, Obra, entender, familia};

fn clase(nombre: &str) -> Clase {
    match nombre {
        "serie" | "anime" | "Tv" | "Anime" => Clase::Serie,
        "musica" | "Music" => Clase::Musica,
        "libro" | "Libros" => Clase::Libro,
        "comic" => Clase::Comic,
        "juego" | "Games" => Clase::Juego,
        "programa" | "Programas" => Clase::Programa,
        "movil" | "Android" => Clase::Movil,
        "modelo" | "Modelos" => Clase::Modelo,
        "recurso" | "Recursos" => Clase::Recurso,
        "documento" => Clase::Documento,
        "imagen" => Clase::Imagen,
        "adultos" | "Adult" => Clase::Adultos,
        "otro" | "Otros" => Clase::Otro,
        _ => Clase::Pelicula,
    }
}

/// De dónde viene que dos se confundan.
fn causa(a: &Entendido, b: &Entendido) -> &'static str {
    let (suya, otra) = (&a.escena.sujeto, &b.escena.sujeto);
    let hasta = a.certeza.max(b.certeza);
    if suya != otra {
        "otro sujeto"
    } else if suya.is_empty() {
        "oleaje"
    } else if hasta == Certeza::Clase {
        "de su clase"
    } else if hasta == Certeza::Genero {
        "de su género"
    } else if a.por.first() == b.por.first() {
        "mismo sujeto, misma palabra"
    } else {
        "mismo sujeto, otra palabra"
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(lista) = args.first() else {
        eprintln!("parecidos lista.tsv [ancho alto [pares.tsv]]");
        std::process::exit(2);
    };
    let n = |i: usize, si_no: f32| args.get(i).and_then(|m| m.parse().ok()).unwrap_or(si_no);
    let medidas = [n(1, 56.0), n(2, 40.0)];
    let texto = std::fs::read_to_string(lista)?;
    // De cada familia, la primera.
    let mut familias = BTreeMap::new();
    for renglon in texto
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut partes = renglon.split('\t');
        let titulo = partes.next().unwrap_or_default();
        let clase = clase(partes.next().unwrap_or_default());
        let mut o_nada = || partes.next().filter(|p| !p.is_empty());
        let obra = Obra {
            titulo,
            clase,
            genero: o_nada(),
            autor: o_nada(),
            variacion: 0,
            ambiente: true,
        };
        let suya = familia(&obra).0;
        familias.entry(suya).or_insert_with(|| {
            let e = entender(&obra);
            let vista = Vista::de(&e.escena, suya, medidas);
            (titulo, e, vista)
        });
    }
    let todas: Vec<_> = familias.into_values().collect();
    let hilos = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    let mut pares: Vec<(f32, usize, usize)> = std::thread::scope(|s| {
        let todas = &todas;
        let trabajan: Vec<_> = (0..hilos)
            .map(|h| {
                s.spawn(move || {
                    let mut suyos = Vec::new();
                    for i in (h..todas.len()).step_by(hilos) {
                        for (j, otra) in todas.iter().enumerate().skip(i + 1) {
                            let p = todas[i].2.parecido(&otra.2);
                            if p >= SE_CONFUNDEN {
                                suyos.push((p, i, j));
                            }
                        }
                    }
                    suyos
                })
            })
            .collect();
        trabajan
            .into_iter()
            .flat_map(|t| t.join().expect("comparar no falla"))
            .collect()
    });
    pares.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Cada una cuenta por el par en el que más se confunde: van de más a menos.
    let mut con_doble = BTreeMap::new();
    let mut dicho = String::new();
    for &(p, i, j) in &pares {
        let causa = causa(&todas[i].1, &todas[j].1);
        con_doble.entry(i).or_insert(causa);
        con_doble.entry(j).or_insert(causa);
        let _ = writeln!(dicho, "{p:.3}\t{causa}\t{}\t{}", todas[i].0, todas[j].0);
    }
    let mut causas: BTreeMap<&str, usize> = BTreeMap::new();
    for causa in con_doble.values() {
        *causas.entry(causa).or_default() += 1;
    }
    println!(
        "{} familias · {} con doble ({:.0} %) · {} pares",
        todas.len(),
        con_doble.len(),
        100.0 * con_doble.len() as f32 / todas.len().max(1) as f32,
        pares.len()
    );
    for (causa, cuantas) in causas {
        println!("  {cuantas:>4} {causa}");
    }
    if let Some(ruta) = args.get(3) {
        std::fs::write(ruta, dicho)?;
    }
    Ok(())
}

//! Dibuja las miniaturas de una lista de títulos, sin abrir la app.
//!
//!     lamina salida lista.tsv [ancho alto escala [claro]]
//!
//! Cada renglón: título, clase, género, autor y, si lo ha elegido su significado, sujeto; con tabuladores. Deja un PPM por título, numerado,
//! y `lo-entendido.tsv` con lo que ha mandado en cada uno. Con `@sujetos` en vez de lista, todos los dibujos; con
//! `@fotos:carpeta`, las imágenes PPM de esa carpeta pasadas a puntos.

use std::fmt::Write as _;
use std::time::Instant;

use undaload_estampas::acabado::{Aspecto, acabar};
use undaload_estampas::{Certeza, Clase, Detalle, Mapa, Obra, entender, mirar, sujetos};

fn clase(nombre: &str) -> Clase {
    match nombre {
        "serie" | "anime" => Clase::Serie,
        "musica" => Clase::Musica,
        "libro" => Clase::Libro,
        "comic" => Clase::Comic,
        "juego" => Clase::Juego,
        "programa" => Clase::Programa,
        "modelo" => Clase::Modelo,
        "movil" => Clase::Movil,
        "recurso" => Clase::Recurso,
        "documento" => Clase::Documento,
        "imagen" => Clase::Imagen,
        "adultos" => Clase::Adultos,
        "otro" => Clase::Otro,
        _ => Clase::Pelicula,
    }
}

/// Las tintas de la marea en oscuro, como en `temas.rs`.
const DE_NOCHE: [[f32; 3]; 4] = [
    [1.00, 0.56, 0.54],
    [0.70, 0.55, 0.95],
    [0.35, 0.65, 0.96],
    [0.31, 0.88, 0.81],
];

/// Y en claro.
const DE_DIA: [[f32; 3]; 4] = [
    [0.91, 0.36, 0.35],
    [0.54, 0.36, 0.84],
    [0.17, 0.50, 0.85],
    [0.04, 0.60, 0.57],
];

/// Lee un PPM binario de los que escribe ImageMagick.
fn leer_ppm(ruta: &str) -> Option<(usize, usize, Vec<u8>)> {
    let datos = std::fs::read(ruta).ok()?;
    let mut de = 0;
    let mut palabra = || {
        let largo = datos[de..].iter().position(u8::is_ascii_whitespace)?;
        let suya = std::str::from_utf8(&datos[de..de + largo]).ok()?;
        de += largo + 1;
        Some((suya, de))
    };
    (palabra()?.0 == "P6").then_some(())?;
    let ancho: usize = palabra()?.0.parse().ok()?;
    let alto: usize = palabra()?.0.parse().ok()?;
    let (_, de) = palabra()?;
    let rgba = datos[de..]
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|[r, g, b]| [*r, *g, *b, 255])
        .collect();
    Some((ancho, alto, rgba))
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [salida, lista, medidas @ ..] = &args[..] else {
        eprintln!("lamina salida lista.tsv [ancho alto escala [claro]]");
        std::process::exit(2);
    };
    let n = |i: usize, si_no: f32| medidas.get(i).and_then(|m| m.parse().ok()).unwrap_or(si_no);
    let (tamano, escala) = ([n(0, 180.0), n(1, 124.0)], n(2, 2.0));
    let claro = medidas.get(3).is_some_and(|m| m == "claro");
    std::fs::create_dir_all(salida)?;
    let texto = if lista == "@sujetos" {
        sujetos().collect::<Vec<_>>().join("\n")
    } else if let Some(carpeta) = lista.strip_prefix("@fotos:") {
        let mut hay: Vec<String> = std::fs::read_dir(carpeta)?
            .flatten()
            .map(|a| a.path().display().to_string())
            .filter(|r| r.ends_with(".ppm"))
            .collect();
        hay.sort();
        hay.join("\n")
    } else {
        std::fs::read_to_string(lista)?
    };
    let mut dicho = String::new();
    let detalle = if tamano[1] < 60.0 {
        Detalle::Poco
    } else {
        Detalle::Todo
    };
    let mut tardan = Vec::new();
    for (i, renglon) in texto.lines().filter(|l| !l.is_empty()).enumerate() {
        let mut partes = renglon.split('\t');
        let titulo = partes.next().unwrap_or_default();
        let clase = clase(partes.next().unwrap_or_default());
        let mut o_nada = || partes.next().filter(|p| !p.is_empty());
        let (genero, autor) = (o_nada(), o_nada());
        let obra = Obra {
            titulo,
            clase,
            genero,
            autor,
            variacion: 0,
            // Las láminas las mira quien las pide.
            ambiente: true,
        };
        let mut e = entender(&obra);
        if let Some(suya) = o_nada().filter(|_| e.certeza < Certeza::Autor) {
            e.escena = e.escena.clone().con_sujeto(suya, None).unwrap_or(e.escena);
            e.por.push("(significado)");
        }
        if lista == "@sujetos" {
            e.escena.sujeto = titulo.to_owned();
            e.escena.companero = None;
            e.escena.lugar = undaload_estampas::Lugar::Nada;
            e.escena.hora = undaload_estampas::Hora::Cualquiera;
            e.escena.gesto = undaload_estampas::Gesto::Ninguno;
        }
        let foto = lista
            .starts_with("@fotos:")
            .then(|| leer_ppm(titulo))
            .flatten();
        let antes = Instant::now();
        let mapa = match foto {
            Some((w, h, rgba)) => {
                let mirada = mirar(w, h, &rgba);
                println!(
                    "{titulo}: {} caras, {} letras, {} llaman, figura: {}",
                    mirada.caras.len(),
                    mirada.letras.len(),
                    mirada.llama.len(),
                    mirada.figura.is_some()
                );
                Mapa::de_foto(w, h, &rgba, &mirada, detalle)
                    .unwrap_or_else(|| Mapa::de(&e.escena, detalle))
            }
            None => Mapa::de(&e.escena, detalle),
        };
        tardan.push(antes.elapsed().as_secs_f64() * 1e3);
        const CAMINOS: [[f32; 2]; 6] = [
            [2.0, 3.0],
            [0.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
            [3.0, 1.0],
            [1.0, 0.0],
        ];
        let aspecto = Aspecto {
            medidas: tamano,
            oscuro: !claro,
            con_titulo: false,
            tintas: if claro { DE_DIA } else { DE_NOCHE },
            fondo: if claro {
                [0.92, 0.94, 0.93]
            } else {
                [0.13, 0.135, 0.15]
            },
            camino: CAMINOS[(e.escena.semilla >> 7) as usize % CAMINOS.len()],
        };
        let (w, h, rgb) = acabar(&mapa, e.escena.semilla, &aspecto, escala);
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        ppm.extend(rgb);
        std::fs::write(format!("{salida}/{i:03}.ppm"), ppm)?;
        let s = &e.escena;
        let _ = writeln!(
            dicho,
            "{i:03}\t{titulo}\t{:?}\t{}\t{}{}{}\t{} {} {} {}",
            e.certeza,
            e.por.join(", "),
            if s.sujeto.is_empty() {
                "(oleaje)"
            } else {
                &s.sujeto
            },
            s.companero
                .as_deref()
                .map(|c| format!(" + {c}"))
                .unwrap_or_default(),
            if s.cuantos > 1 {
                format!(" ×{}", s.cuantos)
            } else {
                String::new()
            },
            s.lugar.nombre(),
            s.hora.nombre(),
            s.tiempo.nombre(),
            s.gesto.nombre(),
        );
    }
    std::fs::write(format!("{salida}/lo-entendido.tsv"), dicho)?;
    tardan.sort_by(f64::total_cmp);
    if let (Some(medio), Some(peor)) = (tardan.get(tardan.len() / 2), tardan.last()) {
        println!(
            "{} miniaturas · {medio:.2} ms la de en medio · {peor:.2} ms la peor",
            tardan.len()
        );
    }
    Ok(())
}

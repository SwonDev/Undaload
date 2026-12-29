//! Nombres de archivo como se escriben de verdad, con lo que tienen que decir. Los de `nombres.tsv` son de los casos de
//! prueba de parse-torrent-title (Python) y go-ptt, los dos con licencia MIT; cada fila dice de cuál, y sus avisos están en
//! `nombres-licencias.txt`.
//!
//! `UNDALOAD_NOMBRES=archivo.tsv` mide otra lista con las mismas columnas, sin fallar: solo cuenta y enseña.

use std::path::Path;

use super::{Edicion, Numero, Origen, leer, lineas, nombre_llano};
use crate::archivo::{self, Compania};
use crate::idioma::Idioma;

const PROPIOS: &str = include_str!("nombres.tsv");

struct Fila<'a> {
    nombre: &'a str,
    tipo: &'a str,
    titulo: &'a str,
    autor: &'a str,
    años: Vec<u16>,
    temporadas: Vec<u32>,
    volumen: &'a str,
    episodio: &'a str,
    idioma: String,
    calidad: String,
    edicion: String,
}

fn numeros(texto: &str) -> Vec<u32> {
    texto
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

fn filas(datos: &str) -> impl Iterator<Item = Fila<'_>> {
    datos.lines().skip(1).filter_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        let [
            nombre,
            tipo,
            titulo,
            autor,
            año,
            temporada,
            volumen,
            episodio,
            idioma,
            calidad,
            edicion,
            _,
        ] = c[..]
        else {
            return None;
        };
        Some(Fila {
            nombre,
            tipo,
            titulo,
            autor,
            años: numeros(año)
                .into_iter()
                .filter_map(|n| n.try_into().ok())
                .collect(),
            temporadas: numeros(temporada),
            volumen,
            episodio,
            idioma: idioma.to_lowercase(),
            calidad: calidad.to_lowercase(),
            edicion: edicion.to_lowercase(),
        })
    })
}

/// Lee una fila. De una ruta, la imagen y el sonido los dice el archivo, y qué obra es se mira también en su carpeta, como
/// en la Biblioteca.
fn leida(f: &Fila<'_>) -> super::Publicacion {
    const ACABAN: [&str; 5] = [".mkv", ".mp4", ".avi", ".ogm", ".mpg"];
    let es_ruta = ACABAN.iter().any(|a| f.nombre.ends_with(a)) || f.nombre.starts_with("Movies/");
    let ruta = f.nombre.replace('\\', "/");
    let Some((carpeta, archivo)) = ruta.rsplit_once('/').filter(|_| es_ruta) else {
        return leer(f.nombre, f.tipo == "anime");
    };
    let mut p = leer(archivo, f.tipo == "anime");
    let suya = Path::new(carpeta).file_name().and_then(|c| c.to_str());
    let obra = suya.and_then(|c| archivo::leer_con(Path::new(&ruta), c, Compania::Sola));
    if let Some(obra) = obra {
        p.nombre = nombre_llano(&obra.titulo);
        p.año = obra.año.or(p.año);
        p.numero = obra.parte.or(p.numero);
    }
    p
}

fn de_calidad(calidad: &str) -> (Option<u32>, Option<Origen>) {
    let pantalla = calidad
        .split([' ', ',', '_'])
        .find_map(|p| lineas(p).or_else(|| lineas(&format!("{}p", p.split_once('x')?.1))));
    let tiene = |x: &str| calidad.contains(x);
    let origen = if tiene("remux") {
        Some(Origen::Remux)
    } else if tiene("blu") || calidad.starts_with("bd") {
        Some(Origen::Bluray)
    } else if tiene("webrip") {
        Some(Origen::WebRip)
    } else if tiene("web") {
        Some(Origen::WebDl)
    } else if tiene("tv") {
        Some(Origen::Tv)
    } else if tiene("dvd") && !tiene("hd-dvd") {
        Some(Origen::Dvd)
    } else {
        None
    };
    (pantalla, origen)
}

/// Lo mismo, de un cómic: lo lee otra función.
fn fallos_de_comic(f: &Fila<'_>) -> Vec<String> {
    let c = crate::comic::leer(f.nombre);
    let mut mal = Vec::new();
    if nombre_llano(&c.serie) != nombre_llano(f.titulo) {
        mal.push(format!("serie: {:?}, y es {:?}", c.serie, f.titulo));
    }
    let tomo = c.tomo.map(|t| t.to_string()).unwrap_or_default();
    if tomo != f.volumen {
        mal.push(format!("tomo: {tomo:?}, y es {:?}", f.volumen));
    }
    let numero = c.numero.map(|n| n.con_ceros(1)).unwrap_or_default();
    if numero != f.episodio {
        mal.push(format!("número: {numero:?}, y es {:?}", f.episodio));
    }
    mal
}

/// Lo que se lee mal de esa fila. Solo se mira lo que su prueba afirma y aquí se sabe decir.
fn fallos(f: &Fila<'_>) -> Vec<String> {
    if f.tipo == "cómic/libro" {
        return fallos_de_comic(f);
    }
    let mut mal = Vec::new();
    let p = leida(f);
    let mut titulo = nombre_llano(&format!("{} {}", f.autor, f.titulo));
    if !titulo.is_empty() {
        let igual = p.nombre == titulo;
        // «Series Title (1955)»: aquí el año va aparte.
        let ultima = titulo.last().and_then(|t| t.parse().ok());
        if titulo.len() > 1 && ultima.is_some() && ultima == p.año {
            titulo.pop();
        }
        if !igual && p.nombre != titulo {
            mal.push(format!("título: {:?}, y es {titulo:?}", p.nombre.join(" ")));
        }
    }
    if !f.años.is_empty() && !p.año.is_some_and(|a| f.años.contains(&a)) {
        mal.push(format!("año: {:?}, y es {:?}", p.año, f.años));
    }
    let de_la_fecha = f.episodio.strip_prefix("fecha ").map(numeros);
    let episodios = numeros(f.episodio);
    let extremos = |n: &[u32]| Some((*n.first()?, *n.last()?));
    let bien = match (&de_la_fecha, extremos(&f.temporadas), extremos(&episodios)) {
        (Some(d), ..) => {
            matches!(p.numero, Some(Numero::Fecha { año, mes, dia })
                if [u32::from(año), u32::from(mes), u32::from(dia)] == d[..3])
        }
        (None, None, None) => true,
        (None, Some((primera, ultima)), None) => {
            p.numero == Some(Numero::Temporadas { primera, ultima })
        }
        (None, Some((t, _)), Some((a, b))) => matches!(p.numero,
            Some(Numero::Episodios { temporada, desde, hasta })
                if (temporada, desde) == (t, a) && (hasta == b || episodios.len() == 1)),
        (None, None, Some((a, b))) => matches!(p.numero,
            Some(Numero::Absoluto { desde, hasta }) if desde == a && (hasta == b || episodios.len() == 1)),
    };
    if !bien {
        mal.push(format!(
            "número: {:?}, y es t{:?} e«{}»",
            p.numero.map(Numero::clave),
            f.temporadas,
            f.episodio
        ));
    }
    let (pantalla, origen) = de_calidad(&f.calidad);
    if pantalla.is_some() && p.lineas != pantalla {
        mal.push(format!("líneas: {:?}, y son {pantalla:?}", p.lineas));
    }
    // «BluRay Remux» es el disco: aquí se dice lo segundo, que es más.
    let es_el_disco = origen == Some(Origen::Bluray) && p.origen == Some(Origen::Remux);
    if origen.is_some() && p.origen != origen && !es_el_disco {
        mal.push(format!("origen: {:?}, y es {origen:?}", p.origen));
    }
    let dice = |lista: &[&str]| {
        f.idioma
            .split([',', ' '])
            .any(|i| lista.contains(&i.trim()))
    };
    let español = dice(&["es", "es-419", "spanish"]);
    let ingles = dice(&["en", "english"]);
    let bien = if español {
        p.idioma.incluye_espanol()
    } else if f.idioma.is_empty() || dice(&["und", "dual"]) {
        true
    } else if ingles && !f.idioma.contains(',') {
        p.idioma == Idioma::Ingles
    } else {
        matches!(p.idioma, Idioma::Otro | Idioma::Multi)
    };
    if !bien {
        mal.push(format!("idioma: {:?}, y es {}", p.idioma, f.idioma));
    }
    for (palabra, edicion) in [
        ("extended", Edicion::Extendida),
        ("remaster", Edicion::Remasterizada),
        ("director", Edicion::Director),
        ("uncensored", Edicion::SinCensura),
        ("anniversary", Edicion::Especial),
    ] {
        if f.edicion.contains(palabra) && !p.ediciones.contains(&edicion) {
            mal.push(format!("edición: {:?}, y es {}", p.ediciones, f.edicion));
        }
    }
    mal
}

/// Los que aún no se leen enteros, y qué les falta. Si uno se arregla, la prueba también lo dice.
const AUN_NO: [(&str, &str); 2] = [
    ("Z Nation", "«S01-01-13»: tres números seguidos"),
    (
        "Haikyuu!!",
        "la parte de una temporada, que va en `dice_parte`",
    ),
];

#[test]
fn los_nombres_de_verdad_se_leen_bien() {
    let sin_leer = |n: &str| AUN_NO.iter().any(|(x, _)| n.starts_with(x));
    let arreglados: Vec<&str> = filas(PROPIOS)
        .filter(|f| sin_leer(f.nombre) && fallos(f).is_empty())
        .map(|f| f.nombre)
        .collect();
    assert!(arreglados.is_empty(), "ya se leen: {arreglados:?}");
    let mal: Vec<String> = filas(PROPIOS)
        .filter(|f| !sin_leer(f.nombre))
        .map(|f| (f.nombre, fallos(&f)))
        .filter(|(_, mal)| !mal.is_empty())
        .map(|(nombre, mal)| format!("{nombre}\n    {}", mal.join("\n    ")))
        .collect();
    assert!(filas(PROPIOS).count() > 20);
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

#[test]
fn cuantos_se_leen_bien_de_otra_lista() {
    let Some(ruta) = std::env::var_os("UNDALOAD_NOMBRES").filter(|r| !r.is_empty()) else {
        return;
    };
    let datos = std::fs::read_to_string(ruta).expect("la lista");
    let mut cuentas = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for f in filas(&datos) {
        let mal = fallos(&f);
        let suya = cuentas.entry(f.tipo).or_default();
        suya.0 += 1;
        suya.1 += usize::from(mal.is_empty());
        if !mal.is_empty() {
            println!("[{}] {}\n    {}", f.tipo, f.nombre, mal.join("\n    "));
        }
    }
    for (tipo, (hay, bien)) in cuentas {
        println!("{tipo}: {bien} de {hay}");
    }
}

//! Lo que se dejó en los libros: calibre, KOReader y un Kindle.

use std::path::{Path, PathBuf};

use serde_json::Value;
use undaload_sources::adaptadores::fecha;

use super::base::Copia;
use super::lua::{self, Valor};
use super::{App, DeUna, Libro, MAXIMO, PorLibro, Subrayado, Tinta, entero, limpio, renglon};
use crate::Result;

/// Bibliotecas de calibre que se miran.
const MAX_BIBLIOTECAS: usize = 8;
/// Carpetas que se recorren en un lector, y cuánto se baja por ellas.
const MAX_CARPETAS: usize = 50_000;
const HONDO: usize = 12;

pub(super) fn ajustes_de_calibre(casa: &Path) -> PathBuf {
    casa.join("Library/Preferences/calibre/global.py.json")
}

/// Las bibliotecas que conoce calibre: la de ahora y las demás que se han abierto.
fn bibliotecas(casa: &Path) -> Result<Vec<PathBuf>> {
    let ajustes = ajustes_de_calibre(casa);
    let general: Value = serde_json::from_slice(&entero(&ajustes)?)?;
    let ventana = entero(&ajustes.with_file_name("gui.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or_default();
    let otras = ventana["library_usage_stats"].as_object();
    let otras = otras.into_iter().flat_map(|o| o.keys().map(String::as_str));
    let mut suyas: Vec<PathBuf> = Vec::new();
    for una in general["library_path"].as_str().into_iter().chain(otras) {
        let base = Path::new(una).join("metadata.db");
        if !suyas.contains(&base) && base.is_file() {
            suyas.push(base);
        }
    }
    suyas.truncate(MAX_BIBLIOTECAS);
    Ok(suyas)
}

pub(super) fn calibre(casa: &Path) -> Result<DeUna> {
    let mut suyo = DeUna::nueva(App::Calibre);
    let mut fallo = None;
    for base in bibliotecas(casa)? {
        match de_una_biblioteca(&base) {
            Ok(libros) => suyo.libros.extend(libros),
            Err(e) => {
                undaload_sistema::diario::anotar("de otras", crate::fallos::causa(&e));
                fallo = Some(e);
            }
        }
    }
    // Una que no se puede leer no deja sin traer lo de las demás.
    match fallo {
        Some(e) if suyo.libros.is_empty() => Err(e),
        _ => Ok(suyo),
    }
}

fn de_una_biblioteca(ruta: &Path) -> Result<Vec<Libro>> {
    let base = Copia::de(ruta)?;
    // Las de hace años no guardaban nada de lo que se lee.
    if base.columnas("annotations")?.is_empty() {
        return Ok(Vec::new());
    }
    let carpeta = ruta.parent().unwrap_or(ruta);
    let mut hay = PorLibro::default();
    const DE_CUAL: &str = "b.id, b.title,
        COALESCE((SELECT GROUP_CONCAT(a.name, ', ') FROM authors a
                  JOIN books_authors_link l ON l.author = a.id WHERE l.book = b.id), ''),
        b.path || '/' || COALESCE((SELECT d.name || '.' || LOWER(d.format) FROM data d
                                   WHERE d.book = b.id AND d.format = n.format), '')";
    let libro = |titulo: &str, autor: &str, donde: &str| Libro {
        titulo: renglon(titulo),
        // En calibre, la coma de un nombre es una barra.
        autor: renglon(&autor.replace('|', ",")),
        ruta: (!donde.ends_with('/')).then(|| carpeta.join(donde)),
        ..Libro::default()
    };
    let mut consulta = base.db.prepare(&format!(
        "SELECT {DE_CUAL}, n.annot_data FROM annotations n JOIN books b ON b.id = n.book
         WHERE n.annot_type = 'highlight' ORDER BY b.id, n.id LIMIT ?1"
    ))?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok((
            f.get::<_, i64>(0)?,
            f.get::<_, String>(1)?,
            f.get::<_, String>(2)?,
            f.get::<_, String>(3)?,
            f.get::<_, String>(4)?,
        ))
    })?;
    let mut sitios: Vec<(i64, Vec<u64>, Subrayado)> = Vec::new();
    for fila in filas {
        let (id, titulo, autor, donde, datos) = fila?;
        let Ok(x) = serde_json::from_str::<Value>(&datos) else {
            continue;
        };
        let dice = limpio(x["highlighted_text"].as_str().unwrap_or_default());
        // Los quitados siguen ahí para que se quiten en sus otros aparatos.
        if x["removed"].as_bool() == Some(true) || dice.is_empty() {
            continue;
        }
        hay.de(&id.to_string(), || libro(&titulo, &autor, &donde));
        sitios.push((id, sitio(&x), subrayado(&x, dice)));
    }
    sitios.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (id, _, suyo) in sitios {
        hay.de(&id.to_string(), Libro::default)
            .subrayados
            .push(suyo);
    }
    let mut consulta = base.db.prepare(&format!(
        "SELECT {DE_CUAL}, n.pos_frac FROM last_read_positions n JOIN books b ON b.id = n.book
         WHERE n.pos_frac > 0 ORDER BY n.epoch LIMIT ?1"
    ))?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok((
            f.get::<_, i64>(0)?,
            f.get::<_, String>(1)?,
            f.get::<_, String>(2)?,
            f.get::<_, String>(3)?,
            f.get::<_, f64>(4)?,
        ))
    })?;
    for fila in filas {
        let (id, titulo, autor, donde, parte) = fila?;
        // Van de lo más antiguo a lo último: queda lo último.
        hay.de(&id.to_string(), || libro(&titulo, &autor, &donde))
            .parte = Some(parte as f32);
    }
    Ok(hay.acabar())
}

/// Con qué se ordenan los de un libro: el capítulo y los pasos hasta su letra, sin los nombres que llevan en medio.
fn sitio(x: &Value) -> Vec<u64> {
    let mut suyo = vec![x["spine_index"].as_u64().unwrap_or(u64::MAX)];
    let mut dentro = false;
    let mut numero: Option<u64> = None;
    for c in x["start_cfi"].as_str().unwrap_or_default().chars() {
        match c.to_digit(10).filter(|_| !dentro) {
            Some(d) => {
                let n = numero.unwrap_or(0);
                numero = Some(n.saturating_mul(10).saturating_add(u64::from(d)));
            }
            None => suyo.extend(numero.take()),
        }
        dentro = c == '[' || dentro && c != ']';
    }
    suyo.extend(numero);
    suyo
}

fn subrayado(x: &Value, dice: String) -> Subrayado {
    Subrayado {
        dice,
        nota: limpio(x["notes"].as_str().unwrap_or_default()),
        tinta: tinta(x["style"]["which"].as_str().unwrap_or_default()),
        cuando: x["timestamp"].as_str().and_then(fecha).unwrap_or(0),
    }
}

fn tinta(nombre: &str) -> Tinta {
    match nombre {
        "green" | "olive" => Tinta::Verde,
        "blue" | "cyan" => Tinta::Azul,
        "red" | "orange" | "pink" => Tinta::Rojo,
        "purple" => Tinta::Morado,
        _ => Tinta::Amarillo,
    }
}

/// Lo que KOReader dejó junto a unos libros: «Libro.epub» tiene lo suyo en «Libro.sdr».
pub(super) fn koreader_junto_a(libros: &[PathBuf]) -> DeUna {
    let mut suyo = DeUna::nueva(App::KoReader);
    for ruta in libros {
        let Some(tipo) = ruta.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ficha = ruta
            .with_extension("sdr")
            .join(format!("metadata.{tipo}.lua"));
        if let Some(mut libro) = de_koreader(&ficha) {
            libro.ruta = Some(ruta.clone());
            suyo.libros.push(libro);
        }
    }
    suyo.libros.truncate(MAXIMO);
    suyo
}

/// Lo que hay en un lector, o en una carpeta copiada de él.
pub(super) fn koreader_en(raiz: &Path) -> DeUna {
    let mut suyo = DeUna::nueva(App::KoReader);
    let mut pendientes = vec![(raiz.to_owned(), 0)];
    let mut vistas = 0;
    while let Some((carpeta, hondo)) = pendientes.pop() {
        vistas += 1;
        if vistas > MAX_CARPETAS || suyo.libros.len() >= MAXIMO {
            break;
        }
        let Ok(dentro) = std::fs::read_dir(&carpeta) else {
            continue;
        };
        let de_un_libro = carpeta.extension().is_some_and(|e| e == "sdr");
        for uno in dentro.flatten() {
            // Un enlace podría llevar fuera de lo elegido.
            let Ok(tipo) = uno.file_type() else { continue };
            if tipo.is_dir() && hondo < HONDO {
                pendientes.push((uno.path(), hondo + 1));
            } else if tipo.is_file() && de_un_libro {
                let nombre = uno.file_name();
                let nombre = nombre.to_string_lossy();
                if nombre.starts_with("metadata.") && nombre.ends_with(".lua") {
                    suyo.libros.extend(de_koreader(&uno.path()));
                }
            }
        }
    }
    suyo
}

fn de_koreader(ficha: &Path) -> Option<Libro> {
    let b = ficha.is_file().then(|| entero(ficha).ok()).flatten()?;
    let v = lua::leer(&String::from_utf8_lossy(&b))?;
    let dicho = |clave: &str| {
        let suyo = v.de("doc_props").and_then(|p| p.de(clave)?.texto());
        renglon(suyo.unwrap_or_default())
    };
    let titulo = Some(dicho("title")).filter(|t| !t.is_empty());
    let mut libro = Libro {
        titulo: titulo.or_else(|| {
            let carpeta = ficha.parent()?.file_stem()?;
            Some(renglon(&carpeta.to_string_lossy()))
        })?,
        autor: dicho("authors"),
        ruta: None,
        parte: v
            .de("percent_finished")
            .and_then(Valor::numero)
            .filter(|p| *p > 0.0)
            .map(|p| p as f32),
        subrayados: Vec::new(),
    };
    let texto = |x: &Valor, clave: &str| {
        let suyo = x.de(clave).and_then(Valor::texto);
        limpio(suyo.unwrap_or_default())
    };
    let uno = |x: &Valor| Subrayado {
        dice: texto(x, "text"),
        nota: texto(x, "note"),
        tinta: tinta(&texto(x, "color")),
        cuando: fecha(&texto(x, "datetime")).unwrap_or(0),
    };
    match v.de("annotations") {
        // Los que no llevan trazo son señales: su texto lo pone KOReader.
        Some(suyas) => libro.subrayados.extend(
            suyas
                .numeradas()
                .filter(|x| x.de("drawer").is_some())
                .map(uno),
        ),
        // Como se guardaban antes: por páginas, y la nota aparte.
        None => {
            let paginas = v.de("highlight").into_iter().flat_map(Valor::numeradas);
            libro
                .subrayados
                .extend(paginas.flat_map(Valor::numeradas).map(uno));
        }
    }
    libro.subrayados.retain(|x| !x.dice.is_empty());
    (libro.parte.is_some() || !libro.subrayados.is_empty()).then_some(libro)
}

/// «My Clippings.txt»: cinco renglones por cada cosa, en el idioma del Kindle.
pub(super) fn kindle(ruta: &Path) -> Result<DeUna> {
    let b = entero(ruta)?;
    Ok(recortes(&String::from_utf8_lossy(&b)))
}

pub(super) fn recortes(texto: &str) -> DeUna {
    /// Los que no dicen dónde están.
    const SIN_SITIO: (u64, u64) = (0, 0);
    let mut suyo = DeUna::nueva(App::Kindle);
    let mut hay = PorLibro::default();
    // Entre qué sitios está cada uno, para saber de cuál es una nota.
    let mut sitios: std::collections::HashMap<String, Vec<(u64, u64)>> =
        std::collections::HashMap::new();
    let trozos = texto.split("==========").take(MAXIMO);
    for trozo in trozos {
        let mut renglones = trozo.trim_start_matches(['\u{feff}', '\r', '\n']).lines();
        let (Some(primero), Some(segundo)) = (renglones.next(), renglones.next()) else {
            continue;
        };
        let titulado = renglon(primero);
        let dice = limpio(&renglones.collect::<Vec<_>>().join("\n"));
        // Sin texto es una señal, y con el aviso de Amazon es que el libro no dejaba copiar más.
        if titulado.is_empty() || dice.is_empty() || dice.starts_with('<') && dice.ends_with('>') {
            continue;
        }
        let libro = hay.de(&titulado, || {
            let (titulo, autor) = titulado
                .strip_suffix(')')
                .and_then(|t| t.rsplit_once('('))
                .map_or((titulado.as_str(), ""), |(t, a)| (t.trim(), a.trim()));
            Libro {
                titulo: titulo.to_owned(),
                autor: autor.to_owned(),
                ..Libro::default()
            }
        });
        let (es_nota, sitio) = de_que_es(segundo);
        let suyos = sitios.entry(titulado.clone()).or_default();
        if es_nota {
            let de_cual = sitio.and_then(|(a, _)| {
                let mut hay = suyos.iter();
                hay.rposition(|(de, hasta)| (*de..=*hasta).contains(&a))
            });
            if let Some(i) = de_cual {
                let nota = &mut libro.subrayados[i].nota;
                if !nota.is_empty() {
                    nota.push('\n');
                }
                nota.push_str(&dice);
                continue;
            }
        }
        // Al alargar un subrayado, el Kindle deja escrito también el de antes. Los dos están en el mismo sitio: que una
        // palabra suelta salga además en otra frase del libro no la repite.
        let encima = |suyo: (u64, u64)| match sitio {
            Some((de, hasta)) if suyo != SIN_SITIO => de <= suyo.1 && suyo.0 <= hasta,
            _ => true,
        };
        let repetido = libro
            .subrayados
            .iter()
            .zip(suyos.iter())
            .rposition(|(x, donde)| {
                !es_nota && encima(*donde) && (x.dice.contains(&dice) || dice.contains(&x.dice))
            });
        if let Some(i) = repetido {
            if dice.len() > libro.subrayados[i].dice.len() {
                libro.subrayados[i].dice = dice;
                suyos[i] = sitio.unwrap_or(suyos[i]);
            }
            continue;
        }
        libro.subrayados.push(Subrayado {
            dice,
            ..Subrayado::default()
        });
        suyos.push(sitio.unwrap_or(SIN_SITIO));
    }
    suyo.libros = hay.acabar();
    suyo
}

/// Si es una nota y entre qué sitios está. «- La nota en la página 5 | posición 100-102 | Añadido el…».
fn de_que_es(renglon: &str) -> (bool, Option<(u64, u64)>) {
    let partes: Vec<&str> = renglon.split('|').collect();
    let antes = partes[0].to_lowercase();
    let es_nota = [" note", " nota", "notiz", "笔记", "筆記"]
        .iter()
        .any(|p| antes.contains(p));
    // Lo último es la fecha.
    let utiles = &partes[..(partes.len() - 1).max(1)];
    let numeros = |parte: &&str| {
        let mut suyos = parte
            .split(|c: char| !c.is_ascii_digit() && c != '-')
            .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        let ultimo = suyos.next_back()?;
        let (de, a) = ultimo.split_once('-').unwrap_or((ultimo, ultimo));
        let de: u64 = de.parse().ok()?;
        let mut a: u64 = a.parse().unwrap_or(de);
        // «1406-8» es hasta el 1408.
        if a < de {
            let cifras = 10_u64.checked_pow(a.max(1).ilog10() + 1)?;
            a = a.checked_add(de / cifras * cifras)?;
        }
        Some((de, a.max(de)))
    };
    (es_nota, utiles.iter().rev().find_map(numeros))
}

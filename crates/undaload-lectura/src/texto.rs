//! Texto suelto: en qué codificación está y qué es por dentro.

use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

use crate::css::Hojas;
use crate::html::{self, Entorno};
use crate::modelo::{Capitulo, Clase, Libro, Texto};
use crate::obra::Obra;
use crate::{Falla, Lectura, Res, agenda, datos, epub, fichas, markdown, subtitulos};

/// ¿Es texto? Uno con ceros solo lo es si está en UTF-16.
pub(crate) fn parece(cabeza: &[u8]) -> bool {
    if cabeza.is_empty() {
        return true;
    }
    if Encoding::for_bom(cabeza).is_some() || utf16_sin_marca(cabeza).is_some() {
        return true;
    }
    let raros = cabeza
        .iter()
        .filter(|b| matches!(b, 0..=8 | 14..=26 | 28..=31))
        .count();
    !cabeza.contains(&0) && raros * 50 <= cabeza.len()
}

/// UTF-16 sin su marca: en un texto occidental, uno de cada dos bytes es cero.
fn utf16_sin_marca(b: &[u8]) -> Option<&'static Encoding> {
    let ceros = |resto: usize| {
        b.iter()
            .enumerate()
            .filter(|(i, b)| i % 2 == resto && **b == 0)
            .count()
    };
    let (pares, impares, mitad) = (ceros(0), ceros(1), b.len() / 2);
    // Un archivo de números cortos también va a cero sí, cero no; pero en un texto no hay letras de control.
    let de_control = |alto: usize| {
        let raras = b.as_chunks::<2>().0.iter();
        let raras = raras.filter(|p| p[alto] == 0 && matches!(p[1 - alto], 0..=8 | 14..=31));
        raras.count() * 50 > mitad
    };
    if mitad < 4 {
        None
    } else if impares * 10 >= mitad * 7 && pares * 10 < mitad && !de_control(1) {
        Some(encoding_rs::UTF_16LE)
    } else if pares * 10 >= mitad * 7 && impares * 10 < mitad && !de_control(0) {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// El texto y cómo se llama su codificación. Los saltos de línea salen todos iguales.
pub(crate) fn descifrar(b: &[u8]) -> (String, String) {
    let como = if let Some((como, _)) = Encoding::for_bom(b) {
        como
    } else if let Some(como) = utf16_sin_marca(&b[..b.len().min(4096)]) {
        como
    } else if es_utf8(b) {
        UTF_8
    } else {
        let mut adivina = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
        adivina.feed(b, true);
        // Ni la dirección de la que vino ni el idioma del sistema cuentan: solo lo que hay dentro.
        adivina.guess(None, chardetng::Utf8Detection::Deny)
    };
    let (texto, como, _) = como.decode(b);
    let nombre = match como.name() {
        "windows-1252" => "Windows-1252 (latino)".to_owned(),
        otro => otro.to_owned(),
    };
    (saltos(texto), nombre)
}

/// Un archivo cortado a la mitad de una letra sigue siendo UTF-8.
fn es_utf8(b: &[u8]) -> bool {
    match std::str::from_utf8(b) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none(),
    }
}

fn saltos(texto: Cow<'_, str>) -> String {
    if texto.contains('\r') {
        texto.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        texto.into_owned()
    }
}

/// Un XML o un HTML, que dicen dentro cómo están escritos.
pub(crate) fn descifrar_marcado(b: &[u8]) -> String {
    if Encoding::for_bom(b).is_none() && !es_utf8(b) {
        let cabeza = String::from_utf8_lossy(&b[..b.len().min(1024)]);
        let dicho = ["encoding=", "charset="].into_iter().find_map(|marca| {
            let desde = cabeza.find(marca)? + marca.len();
            let resto = cabeza[desde..].trim_start_matches(['"', '\'']);
            let fin =
                resto.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))?;
            Encoding::for_label(&resto.as_bytes()[..fin])
        });
        if let Some(como) = dicho.filter(|c| *c != UTF_8) {
            return como.decode(b).0.into_owned();
        }
        if utf16_sin_marca(&b[..b.len().min(4096)]).is_none() && dicho.is_some() {
            return WINDOWS_1252.decode(b).0.into_owned();
        }
    }
    descifrar(b).0
}

/// De una extensión, la lengua con la que se colorea.
fn lengua(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "rust",
        "py" | "pyw" => "python",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "mjs" | "cjs" => "javascript",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "csharp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "go" => "go",
        "rb" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "gd" => "gdscript",
        "sql" => "sql",
        "css" => "css",
        "scss" => "scss",
        "less" => "less",
        "xml" | "plist" | "xsd" | "xsl" | "opml" | "gpx" | "kml" | "svg" | "opf" | "ncx"
        | "ttml" | "dfxp" | "srv3" | "ytt" => "xml",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "cfg" | "conf" | "properties" | "env" => "ini",
        "diff" | "patch" => "diff",
        "tex" | "sty" | "bib" => "latex",
        "r" => "r",
        "jl" => "julia",
        "dart" => "dart",
        "scala" => "scala",
        "hs" => "haskell",
        "ex" | "exs" => "elixir",
        "clj" => "clojure",
        "zig" => "zig",
        "vue" => "vue",
        "svelte" => "svelte",
        "glsl" | "vert" | "frag" => "glsl",
        "wgsl" => "wgsl",
        "json" | "json5" | "jsonc" | "ipynb" | "webmanifest" | "geojson" => "json",
        "html" | "htm" | "xhtml" => "html",
        _ => return None,
    })
}

pub(crate) fn leer(
    contenido: String,
    codificacion: String,
    recortado: bool,
    extension: &str,
) -> Res<Lectura> {
    match extension {
        "md" | "markdown" | "mdown" | "mkd" => {
            return Ok(Lectura::Libro(Box::new(markdown::leer(&contenido)?)));
        }
        "html" | "htm" | "xhtml" => return de_html(&contenido),
        "csv" | "tsv" | "tab" => {
            if let Some(tabla) = datos::tabla(&contenido, extension != "csv", recortado) {
                return Ok(Lectura::Hojas(vec![crate::Hoja {
                    nombre: String::new(),
                    tabla,
                }]));
            }
        }
        "json" | "geojson" | "ipynb" | "webmanifest" | "jsonl" | "ndjson" | "jsonc" => {
            let varios = matches!(extension, "jsonl" | "ndjson");
            if let Some(json) = datos::json(&contenido, varios) {
                return Ok(Lectura::Json(json));
            }
        }
        "srt" | "vtt" | "ass" | "ssa" | "sub" | "smi" | "sami" | "ttml" | "dfxp" | "sbv"
        | "srv3" | "ytt" | "mpl2" => {
            if let Some(s) = subtitulos::leer(&contenido) {
                return Ok(Lectura::Subtitulos(s));
            }
        }
        "xml" | "musicxml" => {
            if let Some(ficha) = fichas::partitura(&contenido) {
                return Ok(Lectura::Ficha(ficha));
            }
        }
        "ics" | "ical" | "ifb" | "vcs" => {
            if let Some(ficha) = agenda::citas(&contenido) {
                return Ok(Lectura::Ficha(ficha));
            }
        }
        "vcf" | "vcard" => {
            if let Some(ficha) = agenda::contactos(&contenido) {
                return Ok(Lectura::Ficha(ficha));
            }
        }
        "txt" | "text" | "" if parece_prosa(&contenido) => {
            return Ok(Lectura::Libro(Box::new(de_prosa(&contenido, recortado))));
        }
        _ => {}
    }
    if contenido.trim().is_empty() {
        return Err(Falla::Vacio);
    }
    let Lectura::Texto(suyo) = tal_cual(contenido, codificacion, extension) else {
        return Err(Falla::NoEs);
    };
    Ok(Lectura::Texto(Texto { recortado, ..suyo }))
}

/// El texto como está, con su lengua si se conoce por la extensión.
pub(crate) fn tal_cual(contenido: String, codificacion: String, extension: &str) -> Lectura {
    Lectura::Texto(Texto {
        contenido,
        codificacion,
        lengua: lengua(extension).map(str::to_owned),
        recortado: false,
    })
}

fn de_html(contenido: &str) -> Res<Lectura> {
    let mut hojas = Hojas::default();
    let mut titulo = None;
    let mut piezas = html::Piezas::de(contenido);
    while let Some(pieza) = piezas.next() {
        if let html::Pieza::Abre { nombre, .. } = pieza {
            let dentro = |fin: &str| {
                let r = piezas.resto();
                &r[..r.find(fin).unwrap_or(0)]
            };
            match &*nombre {
                "style" => hojas.sumar(dentro("</")),
                "title" if titulo.is_none() => titulo = Some(epub::sin_etiquetas(dentro("</"))),
                "body" => break,
                _ => {}
            }
        }
    }
    let mut obra = Obra::default();
    // Una página suelta no trae sus imágenes, y no se piden a Internet.
    let mut imagen = |_: &str| None;
    html::leer(
        contenido,
        &mut Entorno {
            hojas: &hojas,
            imagen: &mut imagen,
            dibujo: None,
            medio: None,
        },
        &mut obra,
    );
    let mut libro = Libro {
        titulo: titulo.filter(|t| !t.is_empty()),
        formato: "Página web".to_owned(),
        ..Libro::default()
    };
    un_capitulo(&mut libro, obra)?;
    libro
        .reparos
        .push("las imágenes no se piden a Internet".to_owned());
    Ok(Lectura::Libro(Box::new(libro)))
}

/// Cierra un documento de una sola parte: sus enlaces y su índice.
pub(crate) fn un_capitulo(libro: &mut Libro, obra: Obra) -> Res<()> {
    un_capitulo_con(libro, obra, &mut |e| {
        e.nota = false;
        matches!(&e.destino, crate::Destino::Fuera(cita)
            if ["http://", "https://", "mailto:"].iter().any(|s| cita.starts_with(s)))
    })
    .map(|_| ())
}

/// Lo mismo. De los enlaces que no son a un sitio del propio documento decide `fuera`: dice si se quedan. Devuelve
/// dónde está cada sitio con nombre.
pub(crate) fn un_capitulo_con(
    libro: &mut Libro,
    obra: Obra,
    fuera: &mut dyn FnMut(&mut crate::Enlace) -> bool,
) -> Res<std::collections::HashMap<String, crate::Sitio>> {
    use crate::modelo::{Destino, Sitio};
    let mut obra = obra.acabar();
    if obra.bloques.is_empty() {
        return Err(Falla::Vacio);
    }
    if obra.lleno {
        libro
            .reparos
            .push("es tan largo que se ha dejado el final fuera".to_owned());
    }
    let ultimo = obra.bloques.len() as u32 - 1;
    let sitios: std::collections::HashMap<String, Sitio> = obra
        .anclas
        .iter()
        .rev()
        .map(|a| {
            let bloque = a.bloque.min(ultimo);
            let byte = if bloque == a.bloque { a.byte } else { 0 };
            let sitio = Sitio {
                capitulo: 0,
                bloque,
                byte,
            };
            (a.nombre.clone(), sitio)
        })
        .collect();
    let mut vale = |e: &mut crate::Enlace| {
        let Destino::Fuera(cita) = &e.destino else {
            return true;
        };
        let Some(ancla) = cita.strip_prefix('#') else {
            return fuera(e);
        };
        let sitio = sitios.get(ancla).copied();
        if let Some(sitio) = sitio {
            e.destino = Destino::Dentro(sitio);
        }
        sitio.is_some()
    };
    for bloque in &mut obra.bloques {
        match bloque {
            crate::Bloque::Parrafo(p) => p.enlaces.retain_mut(&mut vale),
            crate::Bloque::Tabla(filas) => {
                for celda in filas.iter_mut().flatten() {
                    celda.enlaces.retain_mut(&mut vale);
                }
            }
            _ => {}
        }
    }
    libro.capitulos = vec![Capitulo {
        bloques: obra.bloques,
    }];
    if libro.indice.is_empty() {
        libro.indice_de_titulos();
    }
    Ok(sitios)
}

/// Un documento de una parte pasa a ser la número `capitulo` de otro: sus enlaces de dentro la siguen.
pub(crate) fn recolocar(libro: &mut Libro, capitulo: u32) {
    use crate::modelo::Destino;
    for bloque in libro.capitulos.iter_mut().flat_map(|c| &mut c.bloques) {
        let crate::Bloque::Parrafo(p) = bloque else {
            continue;
        };
        for e in &mut p.enlaces {
            if let Destino::Dentro(sitio) = &mut e.destino {
                sitio.capitulo = capitulo;
            }
        }
    }
}

/// Un relato y no una lista, un registro ni una configuración: frases largas y con puntos.
fn parece_prosa(texto: &str) -> bool {
    const MIRADO: usize = 200_000;
    let mirado = &texto[..texto.floor_char_boundary(MIRADO)];
    let palabras = mirado.split_whitespace().count();
    if palabras < 400 {
        return false;
    }
    let letras = mirado.chars().filter(|c| c.is_alphabetic()).count();
    let vistas = mirado.chars().filter(|c| !c.is_whitespace()).count();
    let frases = mirado.matches(['.', '?', '!', '…']).count();
    let sangradas = mirado
        .lines()
        .filter(|l| l.starts_with("    ") || l.starts_with('\t'))
        .count();
    letras * 100 >= vistas * 85
        && frases * 60 >= palabras
        && sangradas * 2 <= mirado.lines().count().max(1)
}

/// De un texto seguido, sus párrafos. Los de Gutenberg van partidos en líneas y separados por una vacía;
/// otros llevan un párrafo en cada línea.
fn de_prosa(texto: &str, recortado: bool) -> Libro {
    let llenas: Vec<usize> = texto
        .lines()
        .take(5000)
        .map(str::len)
        .filter(|n| *n > 0)
        .collect();
    let media = llenas.iter().sum::<usize>() / llenas.len().max(1);
    let partido = media < 100 && texto.contains("\n\n");
    let mut libro = Libro {
        formato: "Texto".to_owned(),
        ..Libro::default()
    };
    let mut obra = Obra::default();
    let poner = |parrafo: &str, obra: &mut Obra| {
        let limpio = parrafo.trim();
        if limpio.is_empty() {
            return;
        }
        let clase = match titulo_de(limpio) {
            Some(n) => Clase::Titulo(n),
            None => Clase::Normal,
        };
        obra.como(clase, crate::Alinea::Suya);
        // Unos versos o una dirección: líneas cortas que no llegan al margen.
        let corta = |l: &str| l.trim().chars().count() < 45;
        let verso = partido
            && limpio.lines().count() > 1
            && limpio.lines().filter(|l| corta(l)).count() * 10 >= limpio.lines().count() * 9;
        if verso && clase == Clase::Normal {
            obra.como(Clase::Verso, crate::Alinea::Suya);
            for (i, l) in limpio.lines().enumerate() {
                if i > 0 {
                    obra.linea();
                }
                obra.escribir(l.trim(), 0, false);
            }
        } else {
            enfatizar(limpio, obra);
        }
        obra.cortar();
    };
    if partido {
        for parrafo in texto.split("\n\n") {
            poner(parrafo, &mut obra);
        }
    } else {
        for parrafo in texto.lines() {
            poner(parrafo, &mut obra);
        }
    }
    let _ = un_capitulo(&mut libro, obra);
    if recortado {
        libro
            .reparos
            .push("es tan largo que se ha dejado el final fuera".to_owned());
    }
    libro
}

/// Los `_guiones_` con los que Gutenberg escribe la cursiva.
fn enfatizar(texto: &str, obra: &mut Obra) {
    let marcas = texto.matches('_').count();
    if marcas == 0 || !marcas.is_multiple_of(2) {
        obra.escribir(texto, 0, false);
        return;
    }
    for (i, trozo) in texto.split('_').enumerate() {
        let como = if i % 2 == 1 {
            crate::estilo::CURSIVA
        } else {
            0
        };
        obra.escribir(trozo, como, false);
    }
}

/// «Capítulo VIII», «CHAPTER 3. The Mat-Maker», «PRIMERA PARTE».
fn titulo_de(linea: &str) -> Option<u8> {
    const DE_CAPITULO: [&str; 10] = [
        "capítulo",
        "capitulo",
        "chapter",
        "prólogo",
        "prologo",
        "epílogo",
        "epilogo",
        "prologue",
        "epilogue",
        "chapitre",
    ];
    const DE_PARTE: [&str; 5] = ["parte ", "part ", "libro ", "book ", "tomo "];
    if linea.chars().count() > 160 || linea.lines().count() > 3 {
        return None;
    }
    let baja = linea.to_lowercase();
    if DE_PARTE.iter().any(|p| baja.starts_with(p)) || baja.ends_with(" parte") {
        return (linea.chars().count() < 60).then_some(1);
    }
    if DE_CAPITULO.iter().any(|p| baja.starts_with(p)) {
        return Some(2);
    }
    let romano = linea.trim_end_matches('.');
    (!romano.is_empty()
        && romano.len() <= 8
        && romano
            .chars()
            .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C')))
    .then_some(2)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_lee_bien_como_esté_escrito() {
        let dicho = "El pingüino Wenceslao hizo kilómetros bajo exhaustiva lluvia y frío, añoraba a su querido cachorro.";
        for como in [encoding_rs::WINDOWS_1252, encoding_rs::MACINTOSH] {
            let (bytes, _, _) = como.encode(dicho);
            let (texto, _) = descifrar(&bytes);
            if como == encoding_rs::WINDOWS_1252 {
                assert_eq!(texto, dicho);
            }
        }
        let utf16: Vec<u8> = dicho.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(parece(&utf16));
        // Una lista de números cortos no es un texto.
        let numeros: Vec<u8> = (0..400_u16).flat_map(|n| (n % 90).to_le_bytes()).collect();
        assert!(!parece(&numeros));
        assert_eq!(descifrar(&utf16), (dicho.to_owned(), "UTF-16LE".to_owned()));
        let mut con_marca = vec![0xef, 0xbb, 0xbf];
        con_marca.extend(dicho.as_bytes());
        assert_eq!(descifrar(&con_marca).0, dicho);
        let ruso = "Все счастливые семьи похожи друг на друга, каждая несчастливая семья несчастлива по-своему.";
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(ruso);
        assert_eq!(descifrar(&bytes).0, ruso);
        assert!(!parece(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0>\0"));
        assert_eq!(
            descifrar_marcado(b"<?xml version=\"1.0\" encoding=\"iso-8859-1\"?><a>\xf1</a>"),
            "<?xml version=\"1.0\" encoding=\"iso-8859-1\"?><a>\u{f1}</a>"
        );
    }

    #[test]
    fn un_relato_se_junta_en_parrafos_y_una_lista_no() {
        let parrafo = "En un lugar de la Mancha, de cuyo nombre no quiero acordarme,\n\
                       no ha mucho tiempo que vivía un hidalgo de los de lanza en\n\
                       astillero, adarga antigua, rocín flaco y galgo _corredor_.\n\n";
        let relato = format!("CAPÍTULO I\n\n{}", parrafo.repeat(30));
        let Ok(Lectura::Libro(l)) = leer(relato, "UTF-8".into(), false, "txt") else {
            panic!("no es un libro");
        };
        let b = &l.capitulos[0].bloques;
        assert_eq!((b.len(), l.indice.len()), (31, 1));
        let crate::Bloque::Parrafo(p) = &b[1] else {
            panic!()
        };
        assert!(p.sin_sangria && p.texto.ends_with("galgo corredor.") && !p.texto.contains('\n'));
        assert_eq!(p.tramos.len(), 1);
        let lista = "pan=1\nleche=2\n".repeat(400);
        assert!(matches!(
            leer(lista, "UTF-8".into(), false, "txt"),
            Ok(Lectura::Texto(_))
        ));
    }
}

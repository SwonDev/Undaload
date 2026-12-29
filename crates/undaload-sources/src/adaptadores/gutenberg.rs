//! Proyecto Gutenberg: libros de dominio público, que se bajan en EPUB 3 de su web.
//!
//! No deja que un programa use su buscador (`robots.txt`) y pide que se use su catálogo, que renueva una vez por semana.
//! Se baja entero, se queda con lo que hace falta y se busca en él en el Mac: ni sale de aquí lo que se busca ni se le
//! pregunta nada.

use std::fmt::Write as _;

use crate::category::Category;
use crate::clasicos;
use crate::hit::{SearchHit, parse_quality};
use crate::idioma::Idioma;
use crate::magnet::{decode_component, encode_component};
use crate::rank;
use crate::source::SourceKind;
use crate::temas;

use super::comunes::fecha;
use super::lenguas;
use super::recuento::Recuento;

/// Su catálogo, comprimido.
pub const CATALOGO: &str = "https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv.gz";
/// Lo que puede ocupar sin comprimir: hoy son 21 MB.
pub const TOPE_DEL_CATALOGO: usize = 96 * 1024 * 1024;
/// Libros por página.
pub(crate) const POR_PAGINA: usize = 25;
const CABECERA: &str = "Text#,Type,Issued,Title,Language,Authors,";
/// La primera línea de una respuesta: cuántos hay en total.
const HAY: &str = "hay\t";

/// Lo que se le pregunta al catálogo, con su idioma.
pub(crate) fn ruta_busqueda(texto: &str) -> String {
    let en_su_idioma = lenguas::la_exigida(SourceKind::Gutenberg);
    format!(
        "/catalogo?q={}{en_su_idioma}",
        encode_component(texto.trim())
    )
}

/// Lo que separa las maneras de decir un tema.
const OTRA_MANERA: char = '|';

/// Lo que se le pregunta al catálogo por un tema, dicho de una o de varias maneras, con su idioma.
pub(crate) fn ruta_de_tema(maneras: &[String]) -> String {
    let juntas = maneras
        .iter()
        .map(|m| m.replace(OTRA_MANERA, " "))
        .collect::<Vec<_>>()
        .join("|");
    let en_su_idioma = lenguas::la_exigida(SourceKind::Gutenberg);
    format!("/catalogo?tema={}{en_su_idioma}", encode_component(&juntas))
}

/// ¿Lleva las materias de cada libro? El que se guardó antes de que hicieran falta, no.
#[must_use]
pub fn lleva_materias(catalogo: &str) -> bool {
    let primera = catalogo.lines().next().unwrap_or_default();
    partida(primera).1.is_some()
}

/// Una línea del catálogo sin sus materias, y ellas.
fn partida(linea: &str) -> (&str, Option<&str>) {
    const CAMPOS_DEL_LIBRO: usize = 5;
    match linea.match_indices('\t').nth(CAMPOS_DEL_LIBRO - 1) {
        Some((i, _)) => (&linea[..i], Some(&linea[i + 1..])),
        None => (linea, None),
    }
}

/// El catálogo con solo lo que se busca y se enseña: una línea por libro, con su número, su fecha, sus idiomas, su título,
/// quién lo escribió y de qué va. Ocupa algo más de la mitad.
///
/// # Errors
/// Si no es el catálogo, o si ha cambiado de forma.
pub fn preparar(csv: &str) -> Result<String, String> {
    if !csv.trim_start_matches('\u{feff}').starts_with(CABECERA) {
        return Err("gutenberg: su catálogo ha cambiado de forma".to_owned());
    }
    let mut salida = String::with_capacity(csv.len() / 2);
    let mut con_enlaces = 0_usize;
    for campos in filas(csv).skip(1) {
        let [
            numero,
            clase,
            publicado,
            titulo,
            idiomas,
            autores,
            resto @ ..,
        ] = &campos[..]
        else {
            continue;
        };
        let materias = match resto {
            [materias, _, estanterias, ..] => de_que_va(materias, estanterias),
            _ => String::new(),
        };
        // Lo que suena no tiene EPUB, y LibriVox lo da mejor.
        if clase != "Text" || numero.parse::<u32>().is_err() || titulo.trim().is_empty() {
            continue;
        }
        if lleva_un_enlace(titulo) || lleva_un_enlace(autores) {
            con_enlaces += 1;
            continue;
        }
        let _ = writeln!(
            salida,
            "{numero}\t{publicado}\t{}\t{}\t{}\t{materias}",
            idiomas.replace(' ', ""),
            en_una_linea(titulo),
            firmas(autores)
        );
    }
    // Ninguno lleva una dirección en el título ni en quien lo firma. Si de pronto son muchos, alguien ha metido mano, como
    // el 15 de noviembre de 2026, y sirve el catálogo que hubiera.
    const DEMASIADOS: usize = 20;
    if con_enlaces > DEMASIADOS {
        return Err("gutenberg: su catálogo trae enlaces que no son suyos".to_owned());
    }
    // Hay casi ochenta mil: con cuatro, lo que ha llegado no es el catálogo.
    const POCOS: usize = 1_000;
    if salida.lines().count() < POCOS {
        return Err("gutenberg: su catálogo ha llegado a medias".to_owned());
    }
    Ok(salida)
}

/// Sus materias y las estanterías en las que está, en minúsculas y sin lo que se repite.
fn de_que_va(materias: &str, estanterias: &str) -> String {
    let mut suyas: Vec<String> = Vec::new();
    for una in materias.split(';').chain(estanterias.split(';')) {
        let una = una.trim().trim_start_matches("Category: ").to_lowercase();
        let una = una.split_whitespace().collect::<Vec<_>>().join(" ");
        if !una.is_empty() && !lleva_un_enlace(&una) && !suyas.contains(&una) {
            suyas.push(una);
        }
    }
    suyas.join("; ")
}

/// ¿Lleva una dirección o una marca de página web? Un título no la lleva nunca.
fn lleva_un_enlace(texto: &str) -> bool {
    let llano = texto.to_ascii_lowercase();
    ["://", "www.", "href=", "<a "]
        .iter()
        .any(|m| llano.contains(m))
}

/// Las filas de un CSV, con sus campos sin comillas. Un campo entre comillas puede llevar comas y saltos de línea.
fn filas(csv: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    let mut letras = csv.chars().peekable();
    std::iter::from_fn(move || {
        letras.peek()?;
        let (mut campos, mut campo, mut dentro) = (Vec::new(), String::new(), false);
        while let Some(c) = letras.next() {
            match c {
                '"' if dentro && letras.peek() == Some(&'"') => {
                    letras.next();
                    campo.push('"');
                }
                '"' => dentro = !dentro,
                ',' if !dentro => campos.push(std::mem::take(&mut campo)),
                '\n' if !dentro => break,
                '\r' if !dentro => {}
                _ => campo.push(c),
            }
        }
        campos.push(campo);
        Some(campos)
    })
}

/// El título en una línea. Lo que lleva debajo se queda si dice qué parte es o si cabe: «Obras completas» hay veinte.
fn en_una_linea(titulo: &str) -> String {
    const CABE: usize = 90;
    let mut lineas = titulo
        .split(['\n', '\r'])
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty());
    let mut entero = lineas.next().unwrap_or_default();
    for linea in lineas {
        let dice_cual = linea.chars().any(|c| c.is_ascii_digit()) && linea.chars().count() <= CABE;
        let juntos = entero.chars().count() + linea.chars().count();
        if dice_cual || juntos <= CABE {
            entero.push_str(": ");
            entero.push_str(&linea);
        }
    }
    entero
}

/// «Cervantes Saavedra, Miguel de, 1547-1616; Doré, Gustave, 1832-1883 [Illustrator]» es «Miguel de Cervantes Saavedra».
/// Quien traduce o ilustra no lo firma; de varios autores, los dos primeros.
fn firmas(autores: &str) -> String {
    let suyos: Vec<String> = autores
        .split(';')
        .filter(|a| !a.contains('['))
        .map(al_derecho)
        // «Various» no es quien lo firma.
        .filter(|a| !matches!(a.as_str(), "" | "Various" | "Unknown" | "Anonymous"))
        .take(2)
        .collect();
    suyos.join(", ")
}

fn al_derecho(autor: &str) -> String {
    let es_de_fechas = |t: &str| t.chars().any(|c| c.is_ascii_digit());
    let partes: Vec<String> = autor
        .split(',')
        // «John F. (John Fitzgerald)»: lo de entre paréntesis lo desarrolla.
        .map(|t| t.split('(').next().unwrap_or(t).trim().to_owned())
        .filter(|t| !t.is_empty() && !es_de_fechas(t))
        .collect();
    match &partes[..] {
        [] => String::new(),
        [uno] => uno.clone(),
        // «Tolstoy, Leo, graf»: los tratamientos van al final y no se dicen.
        [apellido, nombre, ..] => format!("{nombre} {apellido}"),
    }
}

/// Un libro del catálogo preparado.
#[derive(Clone, Copy)]
struct Libro<'a> {
    numero: u32,
    idiomas: &'a str,
    titulo: &'a str,
    /// Su línea entera.
    linea: &'a str,
}

fn libro(linea: &str) -> Option<Libro<'_>> {
    let mut campos = linea.split('\t');
    let (numero, _, idiomas, titulo) = (
        campos.next()?,
        campos.next()?,
        campos.next()?,
        campos.next()?,
    );
    Some(Libro {
        numero: numero.parse().ok()?,
        idiomas,
        titulo,
        linea,
    })
}

/// Busca en el catálogo preparado lo que dice `ruta` y da su página: cuántos hay y una línea por libro.
///
/// Están todas las palabras, en el título o en quien lo firma. Delante va el que se llama justo así, después los que las
/// llevan todas en el título y, entre iguales, el de título más corto y el más antiguo de su colección.
#[must_use]
pub fn buscar(catalogo: &str, ruta: &str) -> String {
    let de = |cual: &str| {
        let preguntas = ruta.split_once('?').map_or("", |(_, p)| p);
        preguntas
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(c, _)| *c == cual)
            .map(|(_, v)| decode_component(v))
    };
    if let Some(tema) = de("tema") {
        let maneras: Vec<String> = tema.split(OTRA_MANERA).map(str::to_owned).collect();
        return buscar_un_tema(
            catalogo,
            &maneras,
            de("idioma").as_deref(),
            desde(de("start_index")),
        );
    }
    let buscado = de("q").unwrap_or_default();
    let palabras = rank::palabras_clave(&buscado);
    if palabras.is_empty() {
        return buscar_en_otras_letras(
            catalogo,
            &buscado,
            de("idioma").as_deref(),
            desde(de("start_index")),
        );
    }
    let idioma = de("idioma");
    let desde = desde(de("start_index"));
    let mut hallados: Vec<_> = catalogo
        .lines()
        .map(|linea| partida(linea).0)
        .filter_map(|linea| {
            // Casi todas se descartan aquí, sin partir la línea en palabras.
            let llana = rank::plegar(linea).to_lowercase();
            if !palabras.iter().all(|p| llana.contains(p.as_str())) {
                return None;
            }
            let l = libro(linea)?;
            if let Some(pedido) = &idioma
                && !l.idiomas.split(';').any(|i| i == pedido)
            {
                return None;
            }
            let en = |texto: &str| {
                let suyas = rank::tokens(texto);
                palabras.iter().all(|p| suyas.iter().any(|s| s == p))
            };
            let firmado = l.linea.rsplit('\t').next().unwrap_or_default();
            let en_el_titulo = en(l.titulo);
            if !en_el_titulo && !en(&format!("{} {firmado}", l.titulo)) {
                return None;
            }
            let suyas = rank::palabras_clave(l.titulo);
            Some((
                suyas != palabras,
                !en_el_titulo,
                suyas.len(),
                l.numero,
                linea,
            ))
        })
        .collect();
    hallados.sort_unstable();
    una_pagina(hallados.into_iter().map(|(.., linea)| linea), desde)
}

/// Los libros de un tema, por sus materias y sus estanterías. Delante, los que lo dicen todo («cocina mexicana»), los más suyos y
/// los que más se leen.
fn buscar_un_tema(
    catalogo: &str,
    maneras: &[String],
    idioma: Option<&str>,
    desde: usize,
) -> String {
    let pedido = temas::leer(maneras);
    let mut hallados: Vec<_> = catalogo
        .lines()
        .filter_map(|linea| {
            let (linea, materias) = partida(linea);
            let l = libro(linea)?;
            if !idioma.is_none_or(|pedido| l.idiomas.split(';').any(|i| i == pedido)) {
                return None;
            }
            let firmado = linea.rsplit('\t').next().unwrap_or_default();
            let dice = format!("{} {firmado}", l.titulo);
            let sitio = temas::sitio(&pedido, &dice, materias.unwrap_or_default())?;
            Some((sitio, l.numero, linea))
        })
        .collect();
    hallados.sort_unstable();
    una_pagina(hallados.into_iter().map(|(.., linea)| linea), desde)
}

/// El número del primer libro de la página.
fn desde(pedido: Option<String>) -> usize {
    pedido.and_then(|n| n.parse().ok()).unwrap_or(1)
}

fn una_pagina<'a>(hallados: impl ExactSizeIterator<Item = &'a str>, desde: usize) -> String {
    let mut salida = format!("{HAY}{}\n", hallados.len());
    for linea in hallados.skip(desde.saturating_sub(1)).take(POR_PAGINA) {
        salida.push_str(linea);
        salida.push('\n');
    }
    salida
}

/// Lo mismo, con lo que no se separa en palabras, como el chino: cada trozo escrito está en el título. Un clásico se encuentra
/// también con las letras tradicionales: «红楼梦» es «紅樓夢».
fn buscar_en_otras_letras(
    catalogo: &str,
    buscado: &str,
    idioma: Option<&str>,
    desde: usize,
) -> String {
    let trozos: Vec<&str> = buscado.split_whitespace().collect();
    let obra = clasicos::leer(buscado);
    let mut hallados: Vec<_> = catalogo
        .lines()
        .filter(|_| !trozos.is_empty())
        .filter_map(|linea| libro(partida(linea).0))
        .filter(|l| idioma.is_none_or(|pedido| l.idiomas.split(';').any(|i| i == pedido)))
        .filter(|l| {
            trozos.iter().all(|t| l.titulo.contains(t))
                || !l.titulo.is_ascii() && obra.as_ref().is_some_and(|o| o.la_nombra(l.titulo))
        })
        .map(|l| (l.titulo.chars().count(), l.numero, l.linea))
        .collect();
    hallados.sort_unstable();
    una_pagina(hallados.into_iter().map(|(.., linea)| linea), desde)
}

/// Lo que trae una página de [`buscar`].
pub(crate) fn contar(cuerpo: &str) -> Option<Recuento> {
    let total = cuerpo.lines().next()?.strip_prefix(HAY)?.parse().ok()?;
    let entradas = cuerpo.lines().skip(1).count();
    Some(Recuento {
        filas: entradas,
        entradas,
        total: Some(total),
        marca: None,
    })
}

/// Los libros de una página de [`buscar`].
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    if !cuerpo.starts_with(HAY) {
        return Err("gutenberg: no es una página de su catálogo".to_owned());
    }
    Ok(cuerpo.lines().skip(1).filter_map(hit).collect())
}

fn hit(linea: &str) -> Option<SearchHit> {
    let mut campos = linea.split('\t');
    let numero: u32 = campos.next()?.parse().ok()?;
    let (publicado, idiomas, titulo, autor) = (
        campos.next()?,
        campos.next()?,
        campos.next()?,
        campos.next()?,
    );
    // También en lo que se guardó antes de mirarlo al prepararlo.
    if lleva_un_enlace(titulo) || lleva_un_enlace(autor) {
        return None;
    }
    let epub = format!("https://www.gutenberg.org/ebooks/{numero}.epub3.images");
    if !SearchHit::es_descarga_directa_valida(&epub) {
        return None;
    }
    let title = if autor.is_empty() || titulo.contains(autor) {
        titulo.to_owned()
    } else {
        format!("{titulo} — {autor}")
    };
    let varios = idiomas.contains(';');
    let (idioma, lengua) = if varios && idiomas.split(';').any(|i| i == "es") {
        (Idioma::Multi, None)
    } else {
        lenguas::de_codigo(idiomas)
    };
    Some(SearchHit {
        quality: Some(parse_quality(&title)),
        title,
        source: SourceKind::Gutenberg,
        category: Category::Libros,
        category_code: Some("epub".to_owned()),
        infohash: None,
        magnet: None,
        torrent_url: None,
        descarga_directa: Some(epub),
        idioma,
        trackers: vec![],
        size: None,
        seeders: None,
        leechers: None,
        file_count: Some(1),
        grabs: None,
        added: fecha(publicado),
        imdb_id: None,
        sha256s: vec![],
        source_url: Some(format!("https://www.gutenberg.org/ebooks/{numero}")),
        private: false,
        trusted: Some(true),
        tambien_en: vec![],
        video: None,
        procedencia: crate::procedencia::Procedencia {
            autor: (!autor.is_empty()).then(|| autor.to_owned()),
            lengua,
            ..Default::default()
        },
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Unas cuantas de verdad, con lo que las hace difíciles: comas, comillas y saltos de línea dentro de un campo.
    const CSV: &str = r#"Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves
2000,Text,1999-12-01,Don Quijote,es,"Cervantes Saavedra, Miguel de, 1547-1616","Spain -- Fiction; Romances",PQ,"Harvard Classics; Category: Novels"
996,Text,1997-07-01,Don Quixote,en,"Cervantes Saavedra, Miguel de, 1547-1616; Ormsby, John, 1829-1895 [Translator]",x,PQ,
1342,Text,1998-06-01,Pride and Prejudice,en,"Austen, Jane, 1775-1817",x,PR,
9147,Text,2005-10-01,"The Dore Gallery of ""Don Quixote""
Volume 2",en,"Doré, Gustave, 1832-1883 [Illustrator]",x,NE,
320,Text,1995-09-01,Vida De Lazarillo De Tormes,es,Anonymous,x,PQ,
9551,Sound,2005-01-01,Don Quijote leído,es,"Cervantes Saavedra, Miguel de, 1547-1616",x,PQ,
24264,Text,2008-01-01,紅樓夢,zh,"Cao, Xueqin, 1717?-1763",x,PL,
25202,Text,2008-04-01,補紅樓夢,zh,"Langhuanshanqiao, active 18th century-19th century",x,PL,
52323,Text,2016-06-01,唐诗三百首,zh,"Hengtangtuishi, 1711-1778 [Compiler]",x,PL,
3,Text,1973-11-01,John F. Kennedy's Inaugural Address,en,"Kennedy, John F. (John Fitzgerald), 1917-1963",x,E838,
"#;

    /// Con relleno: lo que viene con cuatro libros no se toma por el catálogo.
    fn catalogo() -> String {
        let mut csv = CSV.to_owned();
        for i in 0..1_200 {
            csv.push_str(&format!(
                "{},Text,2001-01-01,Relleno {i},fr,Nadie,x,PQ,\n",
                50_000 + i
            ));
        }
        preparar(&csv).expect("es el catálogo")
    }

    fn titulos(ruta: &str) -> Vec<String> {
        let cuerpo = buscar(&catalogo(), ruta);
        parse(&cuerpo)
            .expect("se lee")
            .into_iter()
            .map(|h| h.title)
            .collect()
    }

    #[test]
    fn se_busca_por_titulo_y_por_quien_lo_firma() {
        assert_eq!(
            titulos(&ruta_busqueda("don quijote")),
            ["Don Quijote — Miguel de Cervantes Saavedra"]
        );
        assert_eq!(titulos(&ruta_busqueda("el quijote de cervantes")).len(), 1);
        assert_eq!(
            titulos("/catalogo?q=austen"),
            ["Pride and Prejudice — Jane Austen"]
        );
        // Una palabra de verdad, y no un trozo de otra.
        assert!(titulos("/catalogo?q=quij").is_empty());
        assert!(titulos("/catalogo?q=").is_empty());
    }

    #[test]
    fn se_busca_por_tema_en_su_idioma() {
        let ruta = |tema: &str| format!("/catalogo?tema={}", encode_component(tema));
        // Ninguno lo lleva en el título.
        assert_eq!(
            titulos(&(ruta("novelas|novels") + "&idioma=es")),
            ["Don Quijote — Miguel de Cervantes Saavedra"]
        );
        assert!(titulos(&(ruta("cocina") + "&idioma=es")).is_empty());
        assert!(titulos(&ruta("")).is_empty());
        assert!(lleva_materias(&catalogo()));
        assert!(!lleva_materias(
            "2000\t1999-12-01\tes\tDon Quijote\tCervantes"
        ));
        // Y por lo que dicen las materias no sale nada al buscar un título.
        assert!(titulos("/catalogo?q=romances").is_empty());
    }

    #[test]
    fn en_chino_se_busca_por_trozos_y_en_las_dos_escrituras() {
        assert_eq!(titulos("/catalogo?q=唐诗三百首&idioma=zh"), ["唐诗三百首"]);
        assert_eq!(titulos("/catalogo?q=唐诗"), ["唐诗三百首"]);
        let sueno = titulos("/catalogo?q=红楼梦&idioma=zh");
        assert_eq!(sueno[0], "紅樓夢 — Xueqin Cao");
        assert!(titulos("/catalogo?q=红楼梦&idioma=es").is_empty());
        assert!(titulos("/catalogo?q=西游记").is_empty());
    }

    #[test]
    fn en_cualquier_idioma_va_delante_el_que_se_llama_asi() {
        let ruta =
            super::super::en_cualquier_idioma(SourceKind::Gutenberg, &ruta_busqueda("don quixote"))
                .expect("se puede pedir en cualquiera");
        assert_eq!(
            titulos(&ruta),
            [
                "Don Quixote — Miguel de Cervantes Saavedra",
                "The Dore Gallery of \"Don Quixote\": Volume 2",
            ]
        );
    }

    #[test]
    fn cada_libro_dice_su_idioma_su_autor_y_de_donde_se_baja() {
        let cuerpo = buscar(&catalogo(), "/catalogo?q=cervantes");
        let hits = parse(&cuerpo).expect("se lee");
        assert_eq!(
            contar(&cuerpo).and_then(|r| r.total),
            Some(2),
            "lo que suena, no"
        );
        let quijote = hits
            .iter()
            .find(|h| h.idioma == Idioma::Castellano)
            .expect("está");
        assert_eq!(
            quijote.descarga_directa.as_deref(),
            Some("https://www.gutenberg.org/ebooks/2000.epub3.images")
        );
        assert_eq!(
            quijote.procedencia.autor.as_deref(),
            Some("Miguel de Cervantes Saavedra")
        );
        assert_eq!(
            al_derecho("Kennedy, John F. (John Fitzgerald), 1917-1963"),
            "John F. Kennedy"
        );
        assert_eq!(al_derecho("United States"), "United States");
        assert_eq!(
            firmas("Tolstoy, Leo, graf, 1828-1910; Maude, Aylmer, 1858-1938 [Translator]"),
            "Leo Tolstoy"
        );
        assert_eq!(firmas("Various"), "");
    }

    /// En noviembre de 2026 metieron enlaces a otra web en las fichas de los libros más pedidos.
    #[test]
    fn una_ficha_con_un_enlace_no_entra_y_muchas_tiran_el_catalogo() {
        let con = |cuantas: usize| {
            let mut csv = CSV.to_owned();
            for i in 0..1_200 {
                csv.push_str(&format!(
                    "{},Text,2001-01-01,Relleno {i},fr,Nadie,x,PQ,\n",
                    50_000 + i
                ));
            }
            for i in 0..cuantas {
                let (titulo, autor) = match i % 3 {
                    0 => ("Relleno https://otra.example", "Nadie"),
                    1 => ("\"Relleno <a href='//otra.example'>aquí</a>\"", "Nadie"),
                    _ => ("Relleno", "WWW.otra.example"),
                };
                csv.push_str(&format!(
                    "{},Text,2001-01-01,{titulo},fr,{autor},x,PQ,\n",
                    60_000 + i
                ));
            }
            preparar(&csv)
        };
        let catalogo = con(3).expect("tres no lo estropean");
        assert!(!catalogo.contains("otra.example"));
        let cuerpo = buscar(&catalogo, "/catalogo?q=relleno");
        assert_eq!(contar(&cuerpo).and_then(|r| r.total), Some(1_200));
        assert!(con(200).is_err(), "así de repente, no es suyo");
        // Y si ya estaba guardada, no se enseña.
        assert!(hit("7\t2001-01-01\tes\tQuijote www.otra.example\tNadie").is_none());
        assert!(hit("7\t2001-01-01\tes\tQuijote\tNadie").is_some());
    }

    #[test]
    fn las_paginas_siguen_donde_acaba_la_anterior() {
        let primera = buscar(&catalogo(), "/catalogo?q=relleno");
        let segunda = buscar(&catalogo(), "/catalogo?q=relleno&start_index=26");
        let r = contar(&primera).expect("se cuenta");
        assert_eq!((r.entradas, r.total), (POR_PAGINA, Some(1_200)));
        let de = |c: &str| c.lines().skip(1).map(str::to_owned).collect::<Vec<_>>();
        assert!(de(&primera).iter().all(|l| !de(&segunda).contains(l)));
        assert_eq!(de(&segunda).len(), POR_PAGINA);
    }

    #[test]
    fn lo_que_no_es_el_catalogo_no_lo_sustituye() {
        assert!(preparar("<html>Estamos en obras</html>").is_err());
        assert!(preparar(CSV).is_err(), "ha llegado a medias");
        assert!(parse("<html></html>").is_err());
    }
}

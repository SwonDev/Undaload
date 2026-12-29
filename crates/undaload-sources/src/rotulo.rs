//! Cómo se rotulan los cómics y los libros que se comparten: el nombre de la obra y, entre corchetes, quién la publica,
//! en qué idioma está, qué versión es y quién la digitalizó. «[Marvel] Ultimate Spiderman 01 - Duende 1 y 2
//! [v2][Abr.2006][Panini][Comic][Spanish-Español][CRG].cbz» es «Ultimate Spiderman 01 - Duende 1 y 2».

use crate::publicacion::nombre_llano;

/// Lo que dice el nombre de un cómic o de un libro, cada cosa por su lado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rotulo {
    /// El nombre de la obra, con su número.
    pub titulo: String,
    /// Quién la publica: «Marvel», «Panini».
    pub editoriales: Vec<String>,
    /// Quién la digitalizó.
    pub grupo: Option<String>,
}

const DE_COMIC: &[&str] = &["cbr", "cbz", "cb7", "cbt"];
const DE_LIBRO: &[&str] = &[
    "epub", "mobi", "azw", "azw3", "fb2", "djvu", "lit", "pdf", "lrf",
];

/// Plegadas, y como se escriben.
const EDITORIALES: &[(&str, &str)] = &[
    ("panini", "Panini"),
    ("panini comics", "Panini"),
    ("marvel", "Marvel"),
    ("marvel comics", "Marvel"),
    ("dc", "DC"),
    ("dc comics", "DC"),
    ("vertigo", "Vertigo"),
    ("image", "Image"),
    ("image comics", "Image"),
    ("dark horse", "Dark Horse"),
    ("dark horse comics", "Dark Horse"),
    ("idw", "IDW"),
    ("dynamite", "Dynamite"),
    ("wildstorm", "WildStorm"),
    ("planeta", "Planeta"),
    ("planeta comic", "Planeta"),
    ("planeta deagostini", "Planeta DeAgostini"),
    ("planeta de agostini", "Planeta DeAgostini"),
    ("norma", "Norma"),
    ("norma editorial", "Norma"),
    ("ecc", "ECC"),
    ("ecc ediciones", "ECC"),
    ("forum", "Forum"),
    ("comics forum", "Forum"),
    ("zinco", "Zinco"),
    ("ediciones zinco", "Zinco"),
    ("vertice", "Vértice"),
    ("bruguera", "Bruguera"),
    ("salvat", "Salvat"),
    ("novaro", "Novaro"),
    ("toutain", "Toutain"),
    ("dolmen", "Dolmen"),
    ("astiberri", "Astiberri"),
    ("la cupula", "La Cúpula"),
    ("ediciones b", "Ediciones B"),
    ("aleta", "Aleta"),
    ("ivrea", "Ivrea"),
    ("glenat", "Glénat"),
    ("milky way", "Milky Way"),
    ("grijalbo", "Grijalbo"),
    ("dargaud", "Dargaud"),
    ("dupuis", "Dupuis"),
    ("shueisha", "Shueisha"),
    ("kodansha", "Kodansha"),
];

/// Lo que dice cómo es la copia y no cómo se llama la obra.
const DE_LA_COPIA: &[&str] = &[
    "comic",
    "comics",
    "manga",
    "tebeo",
    "libro",
    "ebook",
    "epub",
    "mobi",
    "azw3",
    "fb2",
    "pdf",
    "cbr",
    "cbz",
    "lit",
    "djvu",
    "spanish",
    "espanol",
    "esp",
    "castellano",
    "latino",
    "cast",
    "english",
    "ingles",
    "eng",
    "french",
    "frances",
    "italiano",
    "italian",
    "catalan",
    "catala",
    "euskera",
    "gallego",
    "digital",
    "webrip",
    "web",
    "c2c",
    "scan",
    "scans",
    "hq",
    "hd",
    "retail",
    "dvdrip",
    "bdrip",
    "brrip",
    "hdrip",
    "hdtv",
    "microhd",
    "bluray",
    "bdremux",
    "tvrip",
    "satrip",
    "vhsrip",
    "screener",
    "xvid",
    "divx",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "ac3",
    "aac",
    "dts",
    "dual",
    "vose",
    "subs",
    "subtitulos",
    "avi",
    "mkv",
    "mp4",
    "usa",
    "ebooks",
    "jpg",
    "png",
    "color",
    "bn",
    "rip",
    "fixed",
    "ene",
    "feb",
    "mar",
    "abr",
    "may",
    "jun",
    "jul",
    "ago",
    "sep",
    "sept",
    "oct",
    "nov",
    "dic",
    "jan",
    "apr",
    "aug",
    "dec",
];

/// Lo que cuenta por dónde va una obra: con su número, es parte del nombre.
const DE_NUMERO: &[&str] = &[
    "tomo", "vol", "volumen", "volume", "n", "no", "num", "numero", "libro", "parte", "cap",
    "capitulo", "issue", "de", "of",
];

/// Lo que distingue una edición de otra.
const DE_EDICION: &[&str] = &[
    "edicion",
    "integral",
    "absolute",
    "omnibus",
    "especial",
    "anual",
    "annual",
    "deluxe",
    "coleccion",
    "ilustrado",
    "ilustrada",
];

pub(crate) enum Trozo<'a> {
    Suelto(&'a str),
    /// Entre corchetes o llaves.
    Corchetes(&'a str),
    Parentesis(&'a str),
}

/// Qué es lo que va dentro.
enum Dentro {
    Editorial(&'static str),
    DeLaCopia,
    /// «Tomo 3», «01 de 12».
    Numero,
    /// «Edición integral», «Geralt de Rivia 01».
    DelNombre,
    NoSeSabe,
}

/// Lee el nombre de un archivo de leer. Nada si no lo es o si no lleva nada que apartar.
#[must_use]
pub fn leer(original: &str) -> Option<Rotulo> {
    // Sin las marcas que dan la vuelta al texto: se leería un título que no es el que está escrito.
    let original = crate::texto::al_derecho(original);
    let (nombre, extension) = original.trim().rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    let comic = DE_COMIC.contains(&extension.as_str());
    if !comic && !DE_LIBRO.contains(&extension.as_str()) {
        return None;
    }
    let trozos = partir(nombre);
    let corchetes = trozos.iter().filter(|t| matches!(t, Trozo::Corchetes(_)));
    // Con uno solo, en un libro, puede ser del título: solo se aparta lo que se conoce.
    let rotulado = comic || corchetes.count() > 1;
    let con_numero = trozos
        .iter()
        .any(|t| matches!(t, Trozo::Suelto(s) if s.contains(|c: char| c.is_ascii_digit())));

    let mut r = Rotulo::default();
    let (mut titulo, mut desconocidos, mut tras_la_copia) = (String::new(), Vec::new(), false);
    for t in &trozos {
        let (dentro, redondo) = match t {
            Trozo::Suelto(s) => {
                titulo.push_str(s);
                continue;
            }
            Trozo::Corchetes(d) => (*d, false),
            Trozo::Parentesis(d) => (*d, true),
        };
        match que_es(dentro, con_numero) {
            Dentro::Editorial(cual) => {
                if !r.editoriales.iter().any(|e| e == cual) {
                    r.editoriales.push(cual.to_owned());
                }
            }
            // El año entre paréntesis distingue dos series que se llaman igual.
            Dentro::DeLaCopia if redondo && es_ano(dentro) => anadir(&mut titulo, dentro, true),
            Dentro::DeLaCopia => tras_la_copia = true,
            Dentro::Numero => anadir(&mut titulo, dentro, redondo),
            Dentro::DelNombre if redondo => anadir(&mut titulo, dentro, true),
            Dentro::DelNombre => {
                titulo.push('[');
                titulo.push_str(dentro);
                titulo.push(']');
            }
            // «(Digital) (Grupo)»: lo firma quien lo ha digitalizado.
            Dentro::NoSeSabe if redondo && comic && tras_la_copia => desconocidos.push(dentro),
            Dentro::NoSeSabe if redondo => anadir(&mut titulo, dentro, true),
            Dentro::NoSeSabe if rotulado => desconocidos.push(dentro),
            Dentro::NoSeSabe => {
                titulo.push('[');
                titulo.push_str(dentro);
                titulo.push(']');
            }
        }
        titulo.push(' ');
    }
    r.grupo = desconocidos.last().map(|g| g.trim().to_owned());
    r.titulo = asear(&titulo);
    // «[REC].cbr» se llama así.
    let se_lee = r.titulo.chars().filter(|c| c.is_alphabetic()).count() > 1;
    let aparta = comic || asear(nombre) != r.titulo;
    (se_lee && aparta).then_some(r)
}

/// Un vídeo sin lo que lleva detrás entre corchetes, si lo primero que dicen es cómo es la copia: «El laberinto del
/// fauno», de «El laberinto del fauno [DVDRip][Spanish][Grupo].avi».
#[must_use]
pub fn sin_la_copia(nombre: &str) -> Option<&str> {
    let mut desde = 0;
    while let Some(i) = nombre[desde..].find('[').map(|i| i + desde) {
        let fin = nombre[i..].find(']').map(|f| f + i)?;
        if matches!(que_es(&nombre[i + 1..fin], true), Dentro::DeLaCopia) {
            // Tras el último no va nada o solo la extensión.
            let ultimo = nombre.rfind(']')? + 1;
            let cola = &nombre[ultimo..];
            let sin_nada = cola.trim().is_empty() || cola.starts_with('.') && cola.len() < 6;
            let solo_corchetes = sin_nada
                && partir(&nombre[i..ultimo])
                    .iter()
                    .all(|t| !matches!(t, Trozo::Suelto(s) if s.contains(char::is_alphanumeric)));
            let suyo = nombre[..i].trim_end_matches([' ', '-', '_', '.']);
            return (solo_corchetes && suyo.contains(char::is_alphabetic)).then_some(suyo);
        }
        desde = fin + 1;
    }
    None
}

/// Lo que va antes del nombre de un número: «Ultimate Spiderman 01», de «Ultimate Spiderman 01 - Duende 1 y 2». Nada si
/// no lo lleva: en «Ronin 47 - 05» y en «Marea - Tomo 3», lo de detrás es el número.
#[must_use]
pub fn antes_del_subtitulo(nombre: &str) -> Option<&str> {
    let (antes, detras) = nombre.split_once(" - ")?;
    let numerado = antes
        .split_whitespace()
        .skip(1)
        .any(|p| p.trim_start_matches(['#', 'v', 'V']).parse::<u16>().is_ok());
    let con_letras = nombre_llano(detras)
        .iter()
        .any(|p| p.chars().filter(|c| c.is_alphabetic()).count() > 2 && !es_de_numero(p));
    (numerado && con_letras).then_some(antes)
}

fn es_de_numero(palabra: &str) -> bool {
    DE_NUMERO.contains(&palabra)
}

/// Lo que va dentro y lo que va fuera, en su orden. Uno que no se cierra es parte del nombre.
pub(crate) fn partir(nombre: &str) -> Vec<Trozo<'_>> {
    const PARES: [(char, char); 3] = [('[', ']'), ('(', ')'), ('{', '}')];
    // Dónde se cierra el último de cada uno: detrás de ahí no hay que buscar, y un título de fuera puede traer miles.
    let ultimos = PARES.map(|(_, cierre)| nombre.rfind(cierre).unwrap_or(0));
    let (mut trozos, mut hecho, mut desde) = (Vec::new(), 0, 0);
    while let Some(i) = nombre[desde..].find(['[', '(', '{']).map(|i| i + desde) {
        let cual = PARES
            .iter()
            .position(|(abre, _)| nombre[i..].starts_with(*abre))
            .unwrap_or_default();
        let fin = (ultimos[cual] > i)
            .then(|| nombre[i..].find(PARES[cual].1).map(|f| f + i))
            .flatten();
        let Some(fin) = fin else {
            desde = i + 1;
            continue;
        };
        trozos.push(Trozo::Suelto(&nombre[hecho..i]));
        let dentro = &nombre[i + 1..fin];
        trozos.push(if cual == 1 {
            Trozo::Parentesis(dentro)
        } else {
            Trozo::Corchetes(dentro)
        });
        (hecho, desde) = (fin + 1, fin + 1);
    }
    trozos.push(Trozo::Suelto(&nombre[hecho..]));
    trozos
}

fn que_es(dentro: &str, con_numero: bool) -> Dentro {
    let palabras = nombre_llano(dentro);
    let junto = palabras.join(" ");
    if let Some((_, cual)) = EDITORIALES.iter().find(|(e, _)| *e == junto) {
        return Dentro::Editorial(cual);
    }
    let cifras = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    let hay_cifras = palabras.iter().any(|p| cifras(p));
    let de_numero = palabras
        .iter()
        .all(|p| cifras(p) && p.len() < 4 || es_de_numero(p));
    // «[11]» solo es el número si el nombre no lleva otro.
    if hay_cifras && de_numero && (palabras.iter().any(|p| !cifras(p)) || !con_numero) {
        return Dentro::Numero;
    }
    // «v2», «r1.3», «1080p».
    let version = |p: &str| {
        let n = p.strip_prefix(['v', 'r']).or_else(|| p.strip_suffix('p'));
        n.is_some_and(|n| !n.is_empty() && cifras(n))
    };
    if palabras
        .iter()
        .all(|p| cifras(p) || version(p) || DE_LA_COPIA.contains(&p.as_str()))
        || dentro.contains("www.")
    {
        return Dentro::DeLaCopia;
    }
    if palabras.iter().any(|p| DE_EDICION.contains(&p.as_str())) {
        return Dentro::DelNombre;
    }
    // Una serie y por cuál va. Con un año detrás es cuándo se hizo.
    let serie = palabras.len() > 1
        && palabras.last().is_some_and(|p| cifras(p) && p.len() < 4)
        && palabras[..palabras.len() - 1]
            .iter()
            .any(|p| p.chars().count() > 3);
    if serie {
        Dentro::DelNombre
    } else {
        Dentro::NoSeSabe
    }
}

fn es_ano(dentro: &str) -> bool {
    let dentro = dentro.trim();
    dentro.len() == 4 && (dentro.starts_with("19") || dentro.starts_with("20"))
}

fn anadir(titulo: &mut String, dentro: &str, redondo: bool) {
    if !titulo.ends_with([' ', '_']) && !titulo.is_empty() {
        titulo.push(' ');
    }
    if redondo {
        titulo.push('(');
    }
    titulo.push_str(dentro.trim());
    if redondo {
        titulo.push(')');
    }
}

/// Con espacios, sin los que sobran y sin las rayas que se han quedado sin nada al lado.
fn asear(titulo: &str) -> String {
    let con_espacios = if titulo.trim().contains(' ') {
        titulo.replace('_', " ")
    } else {
        crate::obra::legible(titulo)
    };
    let palabras: Vec<&str> = con_espacios.split_whitespace().collect();
    palabras
        .join(" ")
        .trim_matches(|c: char| matches!(c, ' ' | '-' | '_' | '·' | ',' | ':' | '.'))
        .to_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn de(nombre: &str) -> (String, String, String) {
        let r = leer(nombre).unwrap_or_else(|| panic!("no lee «{nombre}»"));
        (
            r.titulo,
            r.editoriales.join(", "),
            r.grupo.unwrap_or_default(),
        )
    }

    #[test]
    fn el_nombre_por_un_lado_y_lo_demas_por_otro() {
        for (nombre, titulo, editoriales, grupo) in [
            (
                "[Marvel] Ultimate Spiderman 01 - Duende 1 y 2 [v2][Abr.2006][72.73.USA][Panini][Comic][Spanish-Español][CRG].cbz",
                "Ultimate Spiderman 01 - Duende 1 y 2",
                "Marvel, Panini",
                "CRG",
            ),
            (
                "[DC] Batman - Año Uno [Edición Absoluta][ECC][CRG].cbr",
                "Batman - Año Uno [Edición Absoluta]",
                "DC, ECC",
                "CRG",
            ),
            (
                "Mortadelo_y_Filemon_[Tomo_03]_[Ediciones B][Spanish].cbr",
                "Mortadelo y Filemon Tomo 03",
                "Ediciones B",
                "",
            ),
            (
                "Sandman [04 de 12] [Norma Editorial] [Comic] [Español].cbr",
                "Sandman 04 de 12",
                "Norma",
                "",
            ),
            (
                "Blacksad [03] [Norma][Español].cbr",
                "Blacksad 03",
                "Norma",
                "",
            ),
            (
                "Saga 001 (2012) (Digital) (Zone-Empire).cbr",
                "Saga 001 (2012)",
                "",
                "Zone-Empire",
            ),
            (
                "[Grupo] Cuadernos de Marea v04 [1080p].cbz",
                "Cuadernos de Marea v04",
                "",
                "Grupo",
            ),
            ("Saga #01.cbz", "Saga #01", "", ""),
            (
                "Sapkowski, Andrzej - [Geralt de Rivia 01] El ultimo deseo [2133] (r1.3).epub",
                "Sapkowski, Andrzej - [Geralt de Rivia 01] El ultimo deseo",
                "",
                "",
            ),
            (
                "Perez-Reverte, Arturo - El club Dumas [9281] (r1.1) [Spanish].epub",
                "Perez-Reverte, Arturo - El club Dumas",
                "",
                "",
            ),
        ] {
            let esperado = (titulo.into(), editoriales.into(), grupo.into());
            assert_eq!(de(nombre), esperado, "{nombre}");
        }
    }

    #[test]
    fn un_video_se_queda_sin_lo_que_dice_de_la_copia() {
        for (nombre, suyo) in [
            (
                "El Laberinto Del Fauno [DVDRip][Spanish][www.ejemplo.com].avi",
                Some("El Laberinto Del Fauno"),
            ),
            (
                "El Laberinto Del Fauno [DVDRip][www.ejemplo.com]",
                Some("El Laberinto Del Fauno"),
            ),
            ("[REC] 2 [DVDRip].avi", Some("[REC] 2")),
            ("[DVDRip].avi", None),
            ("Boda [Ana y Luis].avi", None),
            ("Clase [HDTV] de violín.avi", None),
        ] {
            assert_eq!(sin_la_copia(nombre), suyo, "{nombre}");
        }
    }

    #[test]
    fn las_marcas_que_dan_la_vuelta_al_texto_no_salen() {
        let r = leer("[Panini] Uno \u{202e}sod 01 [CRG\u{202e}].cbz").expect("se lee");
        assert_eq!(
            (r.titulo.as_str(), r.grupo.as_deref()),
            ("Uno sod 01", Some("CRG"))
        );
    }

    /// Lo que ha trabajado este hilo: con el Mac ocupado, el reloj cuenta también lo que se espera turno.
    #[cfg(unix)]
    fn trabajado() -> std::time::Duration {
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `t` es nuestro y vive más que la llamada.
        let fin = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut t) };
        assert_eq!(fin, 0);
        std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    }

    /// Donde no hay ese reloj, el de siempre.
    #[cfg(not(unix))]
    fn trabajado() -> std::time::Duration {
        static DESDE: std::sync::LazyLock<std::time::Instant> =
            std::sync::LazyLock::new(std::time::Instant::now);
        DESDE.elapsed()
    }

    /// Los títulos que llegan de una fuente no tienen tope: antes, cada corchete sin cerrar recorría todo lo que quedaba.
    #[test]
    fn un_titulo_enorme_no_se_atasca() {
        for trozo in ["[", "[(", "[a]", "[a", "(1) "] {
            let titulo = format!("Obra {}.cbz", trozo.repeat(1_000_000 / trozo.len()));
            let antes = trabajado();
            let _ = leer(&titulo);
            let tarda = trabajado().saturating_sub(antes);
            // Sin optimizar.
            assert!(tarda.as_secs() < 5, "«{trozo}»: {tarda:?}");
        }
    }

    #[test]
    fn el_subtitulo_no_es_el_numero() {
        for (nombre, antes) in [
            (
                "Ultimate Spiderman 01 - Duende 1 y 2",
                Some("Ultimate Spiderman 01"),
            ),
            ("Ronin 47 - 05", None),
            ("Cuadernos de Marea - Tomo 4", None),
            ("Pepper&Carrot 38", None),
        ] {
            assert_eq!(antes_del_subtitulo(nombre), antes, "{nombre}");
        }
    }

    #[test]
    fn lo_que_no_lleva_nada_que_apartar_se_queda_como_esta() {
        for nombre in [
            "Informe (2023) final.pdf",
            "Manual [borrador].pdf",
            "Don Quijote de la Mancha.epub",
            "[REC].cbr",
            "012.cbz",
            "Blender 4.2 [Mac].dmg",
        ] {
            assert_eq!(leer(nombre), None, "{nombre}");
        }
    }
}

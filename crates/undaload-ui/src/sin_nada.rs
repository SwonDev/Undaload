//! Cuando no sale nada: el siguiente paso, uno solo, según lo que se ha escrito. No dice por qué falta ni qué habría que
//! buscar: ofrece algo que se puede hacer ahora, y si no hay nada mejor que lo de siempre, se calla.
//!
//! Lo que ya se arregla solo no pasa por aquí: una errata se corrige al buscar (`mas.rs`), un enlace pegado abre
//! «Añadir», y un filtro puesto se dice en su pantalla (`vista/filtros.rs`).

use undaload_sources::{Category, rank, variantes};

use crate::formato::llano;
use crate::runtime;
use crate::state::{Busqueda, State};

/// Lo que se ofrece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Es la dirección de una web.
    Abrir(String),
    /// Era una frase, y dentro hay un nombre.
    Nombre(String),
    /// Lo mismo sin el año, la calidad, la temporada o lo que acompaña.
    ConMenos(String),
    /// La misma obra tiene otro título.
    OtroTitulo(String),
    /// Es una pregunta, o se pide que se le ocurra algo: de eso se encarga el asistente.
    Preguntar(String),
    /// No parece el nombre de nada: un ejemplo de lo que sí hay.
    Ejemplo(&'static str),
}

impl Paso {
    /// Qué se dice.
    pub fn dice(&self) -> &'static str {
        match self {
            Self::Abrir(_) => t!("Eso es una web. Puedo abrirla aquí mismo."),
            Self::Nombre(_) => t!("No hace falta la frase entera: con el nombre basta."),
            Self::ConMenos(_) => t!("Con menos palabras puede salir algo."),
            Self::OtroTitulo(_) => t!("También se conoce por otro título."),
            Self::Preguntar(_) => t!("Eso mejor me lo preguntas en Asistente."),
            Self::Ejemplo(_) => t!("Dime un título, un autor o un programa."),
        }
    }

    /// Lo que dice su botón.
    pub fn boton(&self) -> String {
        match self {
            Self::Abrir(_) => t!("Abrir la web").to_owned(),
            Self::Preguntar(_) => t!("Preguntar a Undine").to_owned(),
            Self::Nombre(que) | Self::ConMenos(que) | Self::OtroTitulo(que) => {
                tf!("Buscar «{}»", que)
            }
            Self::Ejemplo(que) => tf!("Buscar «{}»", que),
        }
    }
}

textos! { /// De cada clase, tres cosas que están en sus fuentes. Cada idioma pone las suyas.
const HAY: [(Category, [&str; 3]); 6] = [
    (Category::Movies, ["Nosferatu 1922", t!("El gabinete del doctor Caligari"), "Big Buck Bunny"]),
    (Category::Music, [t!("Las cuatro estaciones"), t!("Claro de luna"), "Kevin MacLeod"]),
    (Category::Libros, [t!("Don Quijote de la Mancha"), t!("Fortunata y Jacinta"), t!("La Regenta")]),
    (Category::Games, ["OpenTTD", "SuperTuxKart", "Mindustry"]),
    (Category::Programas, ["VLC", "Blender", "LibreOffice"]),
    (Category::Modelos, ["Qwen3 8B", "Whisper", "Gemma 3"]),
]; }

/// Títulos que sí están en las fuentes de esa categoría, menos el que se acaba de buscar.
pub fn de_lo_que_hay(categoria: Category, buscado: &str) -> Vec<&'static str> {
    let buscado = llano(buscado);
    HAY.iter()
        .filter(|(c, _)| *c == categoria)
        .flat_map(|(_, cuales)| cuales.iter().copied())
        .filter(|q| llano(q) != buscado)
        .collect()
}

/// El paso que toca, si hay uno mejor que los de siempre.
pub fn de(s: &State, b: &Busqueda) -> Option<Paso> {
    let escrito = b.texto.trim();
    if let Some(url) = crate::web_escrita::web_en(escrito) {
        return Some(Paso::Abrir(url));
    }
    // Lo que se ha escrito tal cual a propósito no se cambia.
    if b.literal {
        return None;
    }
    if no_es_un_nombre(escrito) {
        return ejemplo(s).map(Paso::Ejemplo);
    }
    if es_una_pregunta(escrito) {
        return Some(Paso::Preguntar(escrito.to_owned()));
    }
    if let Some(nombre) = sin_ordenes(escrito).or_else(|| variantes::nombre_dentro(escrito)) {
        return Some(Paso::Nombre(nombre));
    }
    if let Some(menos) = con_menos(escrito) {
        return Some(if es_una_frase(escrito) {
            Paso::Nombre(menos)
        } else {
            Paso::ConMenos(menos)
        });
    }
    otro_titulo(b).map(Paso::OtroTitulo)
}

/// Lo hace.
pub fn dar(s: &mut State, paso: &Paso) {
    match paso {
        Paso::Abrir(url) => crate::navegador::puente::abrir(s, Some(url.clone())),
        Paso::Nombre(que) | Paso::ConMenos(que) | Paso::OtroTitulo(que) => buscar(s, que),
        Paso::Preguntar(que) => runtime::preguntar_esto(s, que),
        Paso::Ejemplo(que) => buscar(s, que),
    }
}

/// Lo escribe en la barra y lo busca, como si lo hubiera escrito la persona.
pub fn buscar(s: &mut State, que: &str) {
    s.consulta = rune::TextEdit::new(que);
    runtime::buscar(s);
}

fn ejemplo(s: &State) -> Option<&'static str> {
    let clase = s.categoria.unwrap_or(Category::Libros);
    de_lo_que_hay(clase, "")
        .into_iter()
        .chain(de_lo_que_hay(Category::Libros, ""))
        .next()
}

/// «hola», «test», «123456», «asdfgh»: lo que se escribe para ver si va.
fn no_es_un_nombre(escrito: &str) -> bool {
    const PARA_PROBAR: [&str; 18] = [
        "hola",
        "hola hola",
        "prueba",
        "probando",
        "test",
        "testing",
        "test test",
        "hello",
        "hi",
        "asd",
        "asdf",
        "asdfgh",
        "qwerty",
        "aaa",
        "你好",
        "测试",
        "試試",
        "试试",
    ];
    let dicho = llano(escrito);
    PARA_PROBAR.contains(&dicho.as_str())
        || dicho.len() >= 3 && dicho.chars().all(|c| "0123456789".contains(c)) && en_fila(&dicho)
        || !dicho.chars().any(char::is_alphanumeric)
}

/// «123456» y «1111»: seguidas o la misma. «1984» y «2001» son títulos.
fn en_fila(cifras: &str) -> bool {
    let b = cifras.as_bytes();
    b.windows(2).all(|p| p[1] == p[0] + 1) || b.windows(2).all(|p| p[1] == p[0])
}

/// «¿Qué significa…?», «how do I…», «búscame algo bueno»: no hay ningún nombre que buscar. «¿Dónde puedo ver Metrópolis?»
/// sí lo lleva, y se busca. «Cómo entrenar a tu dragón» es un título: hace falta que se pregunte, o que sea largo.
fn es_una_pregunta(escrito: &str) -> bool {
    const EMPIEZA: [&str; 21] = [
        "que significa",
        "que es",
        "por que",
        "como",
        "cual",
        "cuando",
        "quien",
        "no sale",
        "how",
        "why",
        "what is",
        "what does",
        "when",
        "who",
        "can i",
        "can you",
        "怎么",
        "为什么",
        "什么是",
        "搜不到",
        "找不到",
    ];
    const LO_QUE_SEA: [&str; 9] = [
        "algo",
        "alguna",
        "algun",
        "something",
        "anything",
        "una peli para",
        "un libro para",
        "musica para",
        "推荐",
    ];
    let suyo = escrito.trim_start_matches(['¿', '¡']).trim_start();
    let empieza = |cuales: &[&str], texto: &str| {
        cuales
            .iter()
            .any(|c| a_la_misma_altura(texto, c, true).is_some())
    };
    let pedido = sin_lo_de_delante(suyo);
    let se_pregunta = escrito.contains(['¿', '?', '？'])
        || suyo.split_whitespace().count() > 5
        || suyo.chars().any(es_han);
    empieza(&["no encuentro"], suyo)
        || se_pregunta && empieza(&EMPIEZA, suyo)
        || pedido != suyo && empieza(&LO_QUE_SEA, pedido)
}

/// Un carácter de los que se escriben sin espacios.
fn es_han(c: char) -> bool {
    ('\u{2e80}'..='\u{9fff}').contains(&c)
}

/// ¿Queda algo que sea un nombre, y no solo artículos?
fn tiene_nombre(texto: &str) -> bool {
    texto
        .split_whitespace()
        .any(|p| p.chars().any(char::is_alphanumeric) && !rank::es_vacia(p))
}

fn sin_articulo_al_final(escrito: &str) -> &str {
    match escrito.rsplit_once(char::is_whitespace) {
        Some((antes, fin)) if rank::es_vacia(fin) && tiene_nombre(antes) => antes.trim_end(),
        _ => escrito,
    }
}

/// «site:archive.org nosferatu»: eso se escribe en los buscadores de la web.
fn sin_ordenes(escrito: &str) -> Option<String> {
    let es_orden = |p: &str| {
        p.split_once(':').is_some_and(|(antes, tras)| {
            !tras.is_empty()
                && ["site", "filetype", "inurl", "intitle"].contains(&llano(antes).as_str())
        })
    };
    let queda: Vec<&str> = escrito
        .split_whitespace()
        .filter(|p| !es_orden(p))
        .collect();
    let queda = queda.join(" ");
    (queda != escrito && tiene_nombre(&queda)).then_some(queda)
}

/// Con lo que se empieza a pedir algo, y no es parte del nombre.
const DELANTE: [&str; 26] = [
    "quiero ver",
    "quiero escuchar",
    "quiero leer",
    "quiero",
    "busco",
    "buscame",
    "busca",
    "descargar",
    "bajar",
    "ponme",
    "pon",
    "necesito",
    "donde puedo ver",
    "donde ver",
    "ver",
    "how to download",
    "where can i watch",
    "i want to watch",
    "i want",
    "find me",
    "download",
    "watch",
    "下载",
    "我想看",
    "我要",
    "免费下载",
];

/// Lo que acompaña a un nombre y no es suyo. De lo más largo a lo más corto.
const DETRAS: [&str; 69] = [
    "para mi mac",
    "para windows",
    "para mac",
    "para android",
    "for windows",
    "for mac",
    "en español",
    "en castellano",
    "en ingles",
    "para descargar",
    "partido completo",
    "pelicula completa",
    "full movie",
    "tv show",
    "tv series",
    "full album",
    "original pdf",
    "modelo local",
    "download free",
    "free download",
    "descargar",
    "download",
    "gratis",
    "free",
    "completo",
    "completa",
    "full",
    "pelicula",
    "movie",
    "film",
    "serie",
    "series",
    "subtitulado",
    "subtitulada",
    "castellano",
    "español",
    "latino",
    "online",
    "hd",
    "4k",
    "1080p",
    "720p",
    "2160p",
    "pdf",
    "epub",
    "mp3",
    "flac",
    "gguf",
    "weights",
    "local",
    "pc",
    "apk",
    "torrent",
    "movistar",
    "mac",
    "windows",
    "comic",
    "免费下载",
    "下载",
    "免费",
    "高清",
    "全集",
    "电影",
    "电视剧",
    "剧集",
    "中文版",
    "本地部署教程",
    "教程",
    "录屏",
];

/// Lo mismo sin lo que sobra por delante y por detrás. Nada si no sobra nada, o si no quedaría un nombre.
fn con_menos(escrito: &str) -> Option<String> {
    let mut queda = escrito
        .trim()
        .trim_matches(['¿', '?', '¡', '!', '.', ','])
        .trim();
    let entero = queda;
    loop {
        let antes = queda;
        queda = sin_lo_de_delante(queda);
        queda = sin_lo_de_detras(queda);
        queda = sin_numero_de_temporada(queda);
        if queda == antes {
            break;
        }
    }
    let (sin, año) = crate::entera::sin_año(queda, crate::entera::este_año());
    let queda = if año.is_some() && queda == entero {
        sin
    } else {
        queda.to_owned()
    };
    // «F1 la película» no se queda en «F1 la».
    let queda = sin_articulo_al_final(&queda);
    // «A Minecraft Movie» no es «a minecraft», ni «antología.pdf», «antología.».
    let queda = match queda.split_once(char::is_whitespace) {
        Some((a, una)) if matches!(llano(a).as_str(), "a" | "an") && !una.contains(' ') => una,
        _ => queda,
    };
    let queda = queda.trim_end_matches(['.', ',', '-', ':']).to_owned();
    let vale = queda != entero && tiene_nombre(&queda) && !no_es_un_nombre(&queda);
    vale.then_some(queda)
}

/// Quita `cual` de un extremo de lo escrito, si es una palabra entera o se escribe sin espacios, como en chino.
fn sin_lo_de_delante(escrito: &str) -> &str {
    DELANTE
        .iter()
        .find_map(|cual| {
            let n = a_la_misma_altura(escrito, cual, true)?;
            Some(escrito[n..].trim_start())
        })
        .filter(|q| !q.is_empty())
        .unwrap_or(escrito)
}

fn sin_lo_de_detras(escrito: &str) -> &str {
    DETRAS
        .iter()
        .find_map(|cual| {
            let n = a_la_misma_altura(escrito, cual, false)?;
            Some(
                escrito[..n]
                    .trim_end()
                    .trim_end_matches(['-', ',', ':'])
                    .trim_end(),
            )
        })
        .filter(|q| !q.is_empty())
        .unwrap_or(escrito)
}

/// Dónde se corta `escrito` para quitarle `cual`, sin mirar tildes ni mayúsculas.
fn a_la_misma_altura(escrito: &str, cual: &str, delante: bool) -> Option<usize> {
    let letras = cual.chars().count();
    let total = escrito.chars().count();
    if total <= letras {
        return None;
    }
    let corte = if delante { letras } else { total - letras };
    let n = escrito.char_indices().nth(corte)?.0;
    let (trozo, junto) = if delante {
        (&escrito[..n], escrito[n..].chars().next())
    } else {
        (&escrito[n..], escrito[..n].chars().next_back())
    };
    let suelto = !cual.is_ascii() && cual.chars().all(|c| c > '\u{2e80}')
        || junto.is_none_or(|c| !c.is_alphanumeric());
    (suelto && llano(trozo) == llano(cual)).then_some(n)
}

/// «el juego del calamar temporada 3», «Severance season 2», «Separación T2», «S02», «第二季».
fn sin_numero_de_temporada(escrito: &str) -> &str {
    if let Some(n) = escrito
        .find('第')
        .filter(|_| escrito.trim_end().ends_with('季'))
    {
        return if n > 0 {
            escrito[..n].trim_end()
        } else {
            escrito
        };
    }
    // Pegado, solo en chino: «我们与恶的距离2».
    let sin_cifras = escrito.trim_end_matches(|c: char| c.is_ascii_digit());
    if sin_cifras.len() < escrito.len() && sin_cifras.chars().next_back().is_some_and(es_han) {
        return sin_cifras;
    }
    let Some((antes, fin)) = escrito.rsplit_once(char::is_whitespace) else {
        return escrito;
    };
    let cifra = |t: &str| !t.is_empty() && t.len() <= 2 && t.bytes().all(|b| b.is_ascii_digit());
    let fin = llano(fin);
    if fin.strip_prefix(['t', 's']).is_some_and(cifra) {
        return antes.trim_end();
    }
    match antes.trim_end().rsplit_once(char::is_whitespace) {
        Some((nombre, palabra))
            if cifra(&fin)
                && ["temporada", "season", "parte", "part"].contains(&llano(palabra).as_str()) =>
        {
            nombre.trim_end()
        }
        // «Squid Game 3»: con dos palabras delante, el número dice cuál de ellas es. «Expedition 33» se llama así.
        Some(_) if cifra(&fin) && fin.len() == 1 && antes.split_whitespace().count() > 1 => {
            antes.trim_end()
        }
        _ => escrito,
    }
}

/// Se ha pedido hablando: empieza como una pregunta o como un encargo.
fn es_una_frase(escrito: &str) -> bool {
    escrito.starts_with('¿') || escrito.ends_with('?') || sin_lo_de_delante(escrito) != escrito
}

/// El otro nombre de la obra según las fichas, si no es lo que ya se ha buscado.
fn otro_titulo(b: &Busqueda) -> Option<String> {
    let ficha = b.ficha.as_ref()?;
    let buscado = llano(&b.texto);
    std::iter::once(&ficha.nombre)
        .chain(&ficha.nombres)
        .find(|n| {
            let suyo = llano(n);
            !suyo.is_empty() && !buscado.contains(&suyo) && !suyo.contains(&buscado)
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paso(texto: &str) -> Option<Paso> {
        let b = Busqueda {
            texto: texto.to_owned(),
            ..Busqueda::default()
        };
        de(&State::default(), &b)
    }

    #[test]
    fn de_una_frase_se_queda_el_nombre() {
        for (escrito, nombre) in [
            ("quiero ver Nosferatu", "Nosferatu"),
            ("¿dónde puedo ver Metrópolis?", "Metrópolis"),
            ("descargar blender gratis", "blender"),
        ] {
            assert_eq!(
                paso(escrito),
                Some(Paso::Nombre(nombre.to_owned())),
                "{escrito}"
            );
        }
    }

    #[test]
    fn se_quita_lo_que_acompana_y_no_lo_que_es_del_nombre() {
        for (escrito, menos) in [
            ("nosferatu 2024", "nosferatu"),
            ("photoshop gratis", "photoshop"),
            ("qwen3 para mi mac", "qwen3"),
            ("el juego del calamar temporada 3", "el juego del calamar"),
            ("severance season 2", "severance"),
            ("separación severance T2", "separación severance"),
            ("pluribus tv show", "pluribus"),
            ("红楼梦电视剧", "红楼梦"),
            ("鱿鱼游戏第三季", "鱿鱼游戏"),
            ("诺斯费拉图 1922", "诺斯费拉图"),
            ("我们与恶的距离2", "我们与恶的距离"),
            ("squid game 3", "squid game"),
            ("f1 la película", "f1"),
            ("a minecraft movie", "minecraft"),
            ("鲁迅语录合集.pdf", "鲁迅语录合集"),
            ("winrar mac", "winrar"),
        ] {
            assert_eq!(
                paso(escrito),
                Some(Paso::ConMenos(menos.to_owned())),
                "{escrito}"
            );
        }
        for suyo in [
            "1984",
            "2001",
            "la serie",
            "free",
            "Full Metal Jacket",
            "Blade Runner 2049",
            "metropolis",
            "Rocky 4",
            "Clair Obscur Expedition 33",
            "Cómo entrenar a tu dragón",
            "What Is Love",
        ] {
            assert_eq!(paso(suyo), None, "{suyo}");
        }
    }

    #[test]
    fn lo_que_no_es_un_nombre_se_responde_con_un_ejemplo() {
        for escrito in ["hola", "test", "asdfgh", "123456", "测试", "???"] {
            assert!(matches!(paso(escrito), Some(Paso::Ejemplo(_))), "{escrito}");
        }
    }

    #[test]
    fn una_pregunta_se_lleva_al_asistente() {
        for escrito in [
            "¿qué significa farmear aura?",
            "how do i download movies here",
            "búscame algo bueno para ver esta noche",
            "no encuentro nada que sirva",
            "怎么把三体水滴扔进炼丹炉",
            "搜不到东西",
        ] {
            assert_eq!(
                paso(escrito),
                Some(Paso::Preguntar(escrito.to_owned())),
                "{escrito}"
            );
        }
        assert_eq!(
            paso("site:archive.org nosferatu"),
            Some(Paso::Nombre("nosferatu".to_owned()))
        );
    }

    #[test]
    fn una_web_se_abre_y_lo_literal_no_se_toca() {
        assert!(matches!(
            paso("https://ejemplo.org/libros"),
            Some(Paso::Abrir(_))
        ));
        let b = Busqueda {
            texto: "nosferatu 2024".into(),
            literal: true,
            ..Busqueda::default()
        };
        assert_eq!(de(&State::default(), &b), None);
    }

    #[test]
    fn el_otro_titulo_sale_de_las_fichas_y_no_repite_lo_buscado() {
        let con = |nombre: &str, nombres: &[&str]| Busqueda {
            texto: "separación".into(),
            ficha: Some(std::sync::Arc::new(undaload_sources::fichas::Ficha {
                nombre: nombre.into(),
                nombres: nombres.iter().map(|n| (*n).to_owned()).collect(),
                ..Default::default()
            })),
            ..Busqueda::default()
        };
        let s = State::default();
        assert_eq!(
            de(&s, &con("Separación", &["Severance"])),
            Some(Paso::OtroTitulo("Severance".into()))
        );
        assert_eq!(de(&s, &con("Separación", &[])), None);
    }

    /// Lo que se ofrece en cada una de una lista: identificador, idioma, categoría y lo escrito, partidos con tabuladores.
    /// `UNDALOAD_BUSQUEDAS` es la lista.
    #[test]
    #[ignore = "necesita UNDALOAD_BUSQUEDAS"]
    fn que_se_ofrece_en_una_lista() {
        let lista = std::env::var("UNDALOAD_BUSQUEDAS").expect("falta UNDALOAD_BUSQUEDAS");
        let lista = std::fs::read_to_string(lista).expect("se lee");
        for l in lista.lines().skip(1) {
            let mut campos = l.split('\t');
            let (Some(id), Some(texto)) = (campos.next(), campos.nth(2)) else {
                continue;
            };
            println!("{id}\t{texto}\t{:?}", paso(texto));
        }
    }
}

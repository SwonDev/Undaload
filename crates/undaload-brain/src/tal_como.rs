//! El título, tal como lo ha escrito: «I want Hamlet», «quiero Viaje a la luna», «look for the book Dracula please». Se quita lo que
//! se dice para pedirlo, y el resto no se toca: a las fuentes se les pregunta por el nombre entero, con sus «de» y sus «the».

use crate::assistant::{Category, strip_accents};

/// Lo que se ha pedido, con sus palabras.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalComo {
    /// El título, sin tocar.
    pub titulo: String,
    /// De qué clase es, si lo ha dicho.
    pub clase: Option<Category>,
    /// Lo pide para descargarlo.
    pub descarga: bool,
    /// Lo ha pedido preguntando si lo hay: «¿tienes Blender?».
    pub pregunta: bool,
}

const ANTES: &[&str] = &[
    "oye",
    "hola",
    "buenas",
    "hey",
    "hi",
    "hello",
    "ok",
    "okay",
    "vale",
    "venga",
    "bueno",
    "ahora",
    "now",
    "please",
    "por favor",
    "porfa",
    "a ver si",
    "a ver",
    "undine",
    "y",
    "and",
    "tambien",
    "also",
    "请",
    "麻烦",
    "你好",
];
const BUSCA: &[&str] = &[
    "can you find me",
    "could you find me",
    "can you find",
    "could you find",
    "can you search for",
    "can you look for",
    "can you get me",
    "search for",
    "search",
    "look for",
    "look up",
    "find me",
    "find",
    "get me",
    "show me",
    "i want to find",
    "i want",
    "i need",
    "i m looking for",
    "i am looking for",
    "busca",
    "buscame",
    "me buscas",
    "buscar",
    "encuentra",
    "encuentrame",
    "me encuentras",
    "puedes buscar",
    "puedes buscarme",
    "puedes encontrar",
    "puedes encontrarme",
    "quiero encontrar",
    "quiero",
    "quisiera",
    "necesito",
    "estoy buscando",
    "ando buscando",
    "busco",
    "我想要",
    "我要",
    "我想找",
    "我在找",
    "帮我找一下",
    "帮我找",
    "帮我搜",
    "搜索",
    "寻找",
    "查找",
    "找一下",
    "搜一下",
    "找",
    "搜",
];
const DESCARGA: &[&str] = &[
    "consigue",
    "consigueme",
    "me consigues",
    "puedes conseguirme",
    "download",
    "download me",
    "can you download",
    "grab",
    "descarga",
    "descargame",
    "me descargas",
    "puedes descargar",
    "puedes descargarme",
    "baja",
    "bajame",
    "me bajas",
    "puedes bajar",
    "puedes bajarme",
    "下载",
    "帮我下载",
    "我要下载",
    "我想下载",
];
const TIENE: &[&str] = &[
    "tienes",
    "teneis",
    "hay",
    "esta",
    "do you have",
    "have you got",
    "is there",
    "你有没有",
    "有没有",
    "你有",
];
const DE_CLASE: &[(&str, Category)] = &[
    ("the movie", Category::Movies),
    ("the film", Category::Movies),
    ("movie", Category::Movies),
    ("la pelicula", Category::Movies),
    ("pelicula", Category::Movies),
    ("la peli", Category::Movies),
    ("peli", Category::Movies),
    ("电影", Category::Movies),
    ("the series", Category::Tv),
    ("the show", Category::Tv),
    ("the tv show", Category::Tv),
    ("la serie", Category::Tv),
    ("serie", Category::Tv),
    ("电视剧", Category::Tv),
    ("剧集", Category::Tv),
    ("the anime", Category::Anime),
    ("anime", Category::Anime),
    ("el anime", Category::Anime),
    ("动漫", Category::Anime),
    ("动画", Category::Anime),
    ("the book", Category::Books),
    ("the novel", Category::Books),
    ("the comic", Category::Books),
    ("book", Category::Books),
    ("el libro", Category::Books),
    ("libro", Category::Books),
    ("la novela", Category::Books),
    ("novela", Category::Books),
    ("el comic", Category::Books),
    ("el tebeo", Category::Books),
    ("comic", Category::Books),
    ("书", Category::Books),
    ("小说", Category::Books),
    ("漫画", Category::Books),
    ("the music", Category::Music),
    ("the album", Category::Music),
    ("the song", Category::Music),
    ("la musica", Category::Music),
    ("el disco", Category::Music),
    ("el album", Category::Music),
    ("la cancion", Category::Music),
    ("disco", Category::Music),
    ("音乐", Category::Music),
    ("专辑", Category::Music),
    ("歌曲", Category::Music),
    ("the program", Category::Software),
    ("the app", Category::Software),
    ("el programa", Category::Software),
    ("la app", Category::Software),
    ("programa", Category::Software),
    ("软件", Category::Software),
    ("程序", Category::Software),
    ("应用", Category::Software),
    ("the game", Category::Games),
    ("el juego", Category::Games),
    ("juego", Category::Games),
    ("game", Category::Games),
    ("游戏", Category::Games),
];
const DETRAS: &[&str] = &[
    "please",
    "pls",
    "thanks",
    "thank you",
    "for me",
    "instead",
    "anda",
    "porfa",
    "por favor",
    "gracias",
    "si puede ser",
    "si puedes",
    "vale",
    "ya",
    "谢谢",
    "吗",
    "吧",
    "一下",
    "呢",
];

/// ¿Es un ideograma? Ahí no hay espacios que separen las palabras.
fn chino(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

/// Sin tildes, en minúsculas y con los apóstrofos como un hueco. Mide lo mismo en letras.
fn llano(t: &str) -> String {
    strip_accents(&t.to_lowercase()).replace(['\'', '’'], " ")
}

/// Quita de delante la más larga que esté, si acaba ahí la palabra.
fn sin_lo_de_delante<'a>(t: &'a str, lista: &[&str]) -> Option<(&'a str, usize)> {
    let suyo = llano(t);
    let (cual, largo) = lista
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            suyo.strip_prefix(**p).is_some_and(|d| {
                let corta = d.chars().next().is_none_or(|c| !c.is_alphanumeric());
                corta || p.chars().any(chino)
            })
        })
        .map(|(n, p)| (n, p.chars().count()))
        .max_by_key(|(_, l)| *l)?;
    let desde = t.char_indices().nth(largo).map_or(t.len(), |(i, _)| i);
    Some((t[desde..].trim_start_matches([' ', ',', '，', ':']), cual))
}

fn sin_lo_de_detras(t: &str) -> &str {
    let mut t = t.trim();
    loop {
        // «0 A.D.» acaba en punto, y es suyo.
        let sigla = t.ends_with('.')
            && t.rsplit(' ')
                .next()
                .is_some_and(|p| p.matches('.').count() > 1);
        let punto = |c: char| {
            ['!', '?', '。', '！', '？', ',', '，', ' ', '…'].contains(&c) || c == '.' && !sigla
        };
        let limpio = t.trim_end_matches(punto);
        let suyo = llano(limpio);
        let sobra = DETRAS.iter().find(|p| {
            suyo.strip_suffix(**p).is_some_and(|d| {
                !d.trim().is_empty() && (d.ends_with([' ', ',', '，']) || p.chars().any(chino))
            })
        });
        let Some(p) = sobra else {
            return limpio;
        };
        let queda = suyo.chars().count() - p.chars().count();
        let hasta = limpio
            .char_indices()
            .nth(queda)
            .map_or(limpio.len(), |(i, _)| i);
        t = limpio[..hasta].trim_end();
    }
}

/// Lee qué pide y cómo se llama. Nada si no empieza pidiéndolo, o si no queda un nombre.
#[must_use]
pub fn leer(dicho: &str) -> Option<TalComo> {
    let mut resto = dicho.trim().trim_start_matches(['¿', '¡', ' ']);
    while let Some((sin, _)) = sin_lo_de_delante(resto, ANTES) {
        resto = sin;
    }
    let como = [
        (DESCARGA, true, false),
        (BUSCA, false, false),
        (TIENE, false, true),
    ];
    let (mut resto, descarga, pregunta) = como
        .iter()
        .find_map(|(lista, d, p)| Some((sin_lo_de_delante(resto, lista)?.0, *d, *p)))?;
    if let Some((sin, _)) = sin_lo_de_delante(resto, &["me", "for"]) {
        resto = sin;
    }
    let clases: Vec<&str> = DE_CLASE.iter().map(|(p, _)| *p).collect();
    let mut clase = None;
    if let Some((sin, cual)) = sin_lo_de_delante(resto, &clases)
        && !sin_lo_de_detras(sin).is_empty()
    {
        (resto, clase) = (sin, Some(DE_CLASE[cual].1));
    }
    let titulo = sin_lo_de_detras(resto).trim_matches(['"', '«', '»', '“', '”', '《', '》', ' ']);
    let letras = titulo.chars().filter(|c| c.is_alphanumeric()).count();
    (letras > 1 || titulo.chars().any(chino)).then(|| TalComo {
        titulo: titulo.to_owned(),
        clase,
        descarga,
        pregunta,
    })
}

/// ¿Está escrito como un nombre? «Viaje a la luna», «0 A.D.», «大都会». «Algo de miedo» y «una de vaqueros», no.
#[must_use]
pub fn parece_un_nombre(titulo: &str) -> bool {
    const NO_NOMBRAN: &[&str] = &[
        "algo",
        "alguna",
        "algun",
        "una",
        "unas",
        "unos",
        "otra",
        "otro",
        "mas",
        "todo",
        "todas",
        "todos",
        "lo",
        "eso",
        "esa",
        "ese",
        "something",
        "anything",
        "some",
        "another",
        "more",
        "that",
        "this",
        "it",
        "all",
        "que",
        "peliculas",
        "series",
        "libros",
        "musica",
        "juegos",
        "movies",
        "books",
        "games",
        "ayuda",
        "help",
    ];
    const EN_CHINO: &[&str] = &[
        "一部", "一个", "一些", "什么", "推荐", "好看", "好听", "它", "这个", "那个", "别的",
        "其他", "关于", "类似", "更多", "所有", "帮助",
    ];
    const LARGO: usize = 12;
    let Some(primera) = titulo.chars().find(|c| c.is_alphanumeric()) else {
        return false;
    };
    if chino(primera) {
        return titulo.chars().count() <= 20
            && !EN_CHINO.iter().any(|p| titulo.contains(p))
            && !titulo.contains(['，', '、']);
    }
    let suyo = llano(titulo);
    let palabras: Vec<&str> = suyo.split_whitespace().collect();
    let de_nombre = primera.is_uppercase() || primera.is_ascii_digit();
    let vaga = palabras.first().is_some_and(|p| NO_NOMBRAN.contains(p)) && palabras.len() < 3;
    de_nombre && !vaga && palabras.len() <= LARGO && !titulo.contains([',', ';', '¿'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_titulo_se_queda_como_lo_ha_escrito() {
        use Category::{Books, Games, Movies, Software, Tv};
        for (dicho, titulo, clase) in [
            ("I want Hamlet", "Hamlet", None),
            ("I want the movie Metropolis", "Metropolis", Some(Movies)),
            ("Search for A Trip to the Moon", "A Trip to the Moon", None),
            (
                "look for the book Lazarillo de Tormes please",
                "Lazarillo de Tormes",
                Some(Books),
            ),
            (
                "can you find me the movie Safety Last?",
                "Safety Last",
                Some(Movies),
            ),
            ("Find 0 A.D.", "0 A.D.", None),
            ("can you find me the game OpenTTD?", "OpenTTD", Some(Games)),
            (
                "encuéntrame Alicia en el país de las maravillas anda",
                "Alicia en el país de las maravillas",
                None,
            ),
            ("venga ahora busca Viaje a la luna", "Viaje a la luna", None),
            (
                "quiero La noche de los muertos vivientes",
                "La noche de los muertos vivientes",
                None,
            ),
            (
                "tienes Plan 9 del espacio exterior?",
                "Plan 9 del espacio exterior",
                None,
            ),
            (
                "I need the app Inkscape, thanks",
                "Inkscape",
                Some(Software),
            ),
            ("我想要 活死人之夜", "活死人之夜", None),
            (
                "帮我找 电影 外太空第九号计划",
                "外太空第九号计划",
                Some(Movies),
            ),
            ("搜索 卡里加里博士的小屋", "卡里加里博士的小屋", None),
            ("帮我找 电视剧 Caminandes", "Caminandes", Some(Tv)),
        ] {
            let leido = leer(dicho).expect(dicho);
            assert_eq!(
                (leido.titulo.as_str(), leido.clase),
                (titulo, clase),
                "{dicho}"
            );
            assert!(parece_un_nombre(titulo), "{titulo}");
        }
    }

    #[test]
    fn lo_que_no_nombra_nada_no_es_un_titulo() {
        for dicho in [
            "quiero algo de miedo",
            "busca una de vaqueros",
            "I want something funny",
            "我想要一部喜剧",
            "necesito Ayuda",
            "quiero dormir",
        ] {
            assert!(
                leer(dicho).is_none_or(|t| !parece_un_nombre(&t.titulo)),
                "{dicho}"
            );
        }
        for dicho in ["Hamlet", "¿qué tal?", "busca", "quiero"] {
            assert_eq!(leer(dicho), None, "{dicho}");
        }
    }
}

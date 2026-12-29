//! Si lo que se pide es un tema o el nombre de algo, donde las listas de [`crate::lista`] no llegan: en chino, que no separa las
//! palabras, y cuando se cuenta de qué trata.

use crate::assistant::{Category, strip_accents};

/// Con lo que se pide algo en chino. De más larga a más corta.
const PIDE: &[&str] = &[
    "能不能帮我找",
    "可以帮我找",
    "麻烦帮我找",
    "帮我推荐",
    "给我推荐",
    "有没有",
    "帮我找",
    "给我找",
    "帮我搜",
    "帮我下载",
    "我想找",
    "我想看",
    "我想听",
    "我想玩",
    "我想读",
    "我要看",
    "我要听",
    "我要玩",
    "找一下",
    "搜一下",
    "想看",
    "想听",
    "想玩",
    "想读",
    "推荐",
    "搜索",
    "给我",
    "来",
    "找",
    "搜",
    "请",
];
/// «找到你» y «来自深渊» empiezan igual y son títulos.
const SIGUE_EL_NOMBRE: &[&str] = &["到", "回", "死", "自", "不", "生"];
/// Cómo se cuentan las cosas: «una», «unas», «algún».
const CUANTAS: &[&str] = &[
    "一部", "一本", "一款", "一首", "一个", "一些", "一张", "一集", "几部", "几本", "几款", "几首",
    "几个", "一点", "部", "本", "款", "首", "点", "些", "个",
];
/// De qué clase es, por cómo acaba.
const CLASES_EN_CHINO: &[(&str, Category)] = &[
    ("纪录片", Category::Movies),
    ("动画片", Category::Movies),
    ("电视剧", Category::Tv),
    ("连续剧", Category::Tv),
    ("电影", Category::Movies),
    ("动漫", Category::Anime),
    ("小说", Category::Books),
    ("漫画", Category::Books),
    ("游戏", Category::Games),
    ("音乐", Category::Music),
    ("歌曲", Category::Music),
    ("软件", Category::Software),
    ("应用", Category::Software),
    ("片", Category::Movies),
    ("剧", Category::Tv),
    ("书", Category::Books),
    ("歌", Category::Music),
];
/// Lo mismo en lo demás.
const CLASES: &[(&str, Category)] = &[
    ("libro", Category::Books),
    ("libros", Category::Books),
    ("novela", Category::Books),
    ("ensayo", Category::Books),
    ("comic", Category::Books),
    ("pelicula", Category::Movies),
    ("peli", Category::Movies),
    ("pelis", Category::Movies),
    ("documental", Category::Movies),
    ("documentales", Category::Movies),
    ("serie", Category::Tv),
    ("series", Category::Tv),
    ("juego", Category::Games),
    ("juegos", Category::Games),
    ("cancion", Category::Music),
    ("canciones", Category::Music),
    ("book", Category::Books),
    ("books", Category::Books),
    ("novel", Category::Books),
    ("essay", Category::Books),
    ("movie", Category::Movies),
    ("movies", Category::Movies),
    ("film", Category::Movies),
    ("films", Category::Movies),
    ("documentary", Category::Movies),
    ("documentaries", Category::Movies),
    ("show", Category::Tv),
    ("game", Category::Games),
    ("games", Category::Games),
    ("song", Category::Music),
    ("songs", Category::Music),
];

/// ¿Es un carácter chino? La puntuación, no.
#[must_use]
pub fn es_chino(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}')
}

/// Lo que se pide, sin las palabras de pedirlo. Nada, si no hay ninguna o si lo que queda no puede ser lo pedido.
pub(crate) fn sin_pedirlo(dicho: &str) -> Option<&str> {
    let signos = |c: char| {
        c.is_whitespace() || matches!(c, '，' | '。' | '！' | '？' | '、' | '!' | '?' | ',' | '.')
    };
    let mut queda = dicho.trim_matches(signos);
    let mut quitado = false;
    while let Some(sin) = PIDE.iter().find_map(|p| queda.strip_prefix(p)) {
        if SIGUE_EL_NOMBRE.iter().any(|s| sin.starts_with(s)) {
            break;
        }
        quitado = true;
        queda = sin.trim_start_matches(signos);
    }
    (quitado && !queda.is_empty()).then_some(queda)
}

/// Lo que se busca, sin las palabras de pedirlo. Las de una sola letra no se quitan: «请以你的名字呼唤我» es una película.
pub(crate) fn para_buscar(busca: &str) -> Option<&str> {
    const CLARAS: &[&str] = &[
        "能不能帮我找",
        "可以帮我找",
        "麻烦帮我找",
        "帮我推荐",
        "给我推荐",
        "帮我找",
        "给我找",
        "帮我搜",
        "帮我下载",
        "我想找",
        "我想看",
        "我想听",
        "我想玩",
        "我想读",
        "找一下",
        "搜一下",
    ];
    let queda = CLARAS
        .iter()
        .find_map(|p| busca.trim().strip_prefix(p))?
        .trim();
    (!queda.is_empty()).then_some(queda)
}

/// ¿Es una frase aunque vaya sin espacios? «推荐一款恐怖游戏» se tomaba por una palabra suelta, y se buscaba entera.
pub(crate) fn es_una_frase_en_chino(dicho: &str) -> bool {
    /// Un título de más es raro.
    const LARGA: usize = 9;
    dicho.contains(es_chino)
        && (sin_pedirlo(dicho).is_some() || dicho.chars().filter(|c| es_chino(*c)).count() >= LARGA)
}

/// ¿Cuenta de qué trata lo que quiere, en vez de nombrarlo? Dice de qué clase es: «a book about whales», «关于鲸鱼的书».
pub(crate) fn de_que_clase_lo_cuenta(dicho: &str) -> Option<Category> {
    // «El documental sobre pulpos, Lo que el pulpo me enseñó» también da el nombre.
    if dicho.contains(['«', '"', '“', '《', ',', ':', '，', '：']) {
        return None;
    }
    if dicho.contains(es_chino) {
        let queda = sin_pedirlo(dicho).unwrap_or(dicho);
        let sin_cuantas = CUANTAS.iter().find_map(|c| queda.strip_prefix(c));
        let clase = CLASES_EN_CHINO.iter().find(|(c, _)| {
            queda
                .trim_end_matches(['吗', '吧', '？', '?', '。'])
                .ends_with(c)
        });
        // «周杰伦的歌» dice de quién: eso se busca.
        let cuenta = dicho.contains("关于") || dicho.contains("推荐") || sin_cuantas.is_some();
        return clase.filter(|_| cuenta).map(|(_, clase)| *clase);
    }
    let palabras: Vec<&str> = dicho
        .split_whitespace()
        .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    // Con mayúscula es un título: «A Film About Love».
    let clase = |p: &str| {
        CLASES
            .iter()
            .find(|(c, _)| strip_accents(p) == *c)
            .map(|(_, clase)| *clase)
    };
    palabras.windows(2).take(5).find_map(|v| {
        ["about", "sobre", "acerca"]
            .contains(&v[1])
            .then(|| clase(v[0]))?
    })
}

/// ¿Quiere algo de lo que solo dice para qué es o de qué trata? «Música para correr», «来一首适合跑步的歌».
pub(crate) fn es_un_tema(dicho: &str) -> bool {
    if de_que_clase_lo_cuenta(dicho).is_some() {
        return true;
    }
    let llano = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let clase = |p: &str| ["musica", "music"].contains(&p) || CLASES.iter().any(|(c, _)| *c == p);
    palabras
        .windows(2)
        .any(|v| clase(v[0]) && ["para", "for"].contains(&v[1]))
}

/// A quién hay que buscar, si pide música de alguien y se iba a buscar «canciones Triana». Con mayúscula: «canciones de amor» no
/// son de nadie.
pub(crate) fn musica_de(busca: &str, dicho: &str) -> Option<String> {
    const MUSICA: &[&str] = &[
        "musica",
        "canciones",
        "cancion",
        "discos",
        "disco",
        "temas",
        "music",
        "songs",
        "song",
        "albums",
        "tracks",
    ];
    const DE_NADIE: &[&str] = &[
        "navidad",
        "christmas",
        "halloween",
        "semana",
        "ano",
        "disney",
        "eurovision",
    ];
    let limpia = |p: &str| {
        strip_accents(
            &p.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase(),
        )
    };
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    let i = palabras
        .windows(2)
        .position(|v| MUSICA.contains(&&*limpia(v[0])) && ["de", "by"].contains(&&*limpia(v[1])))?;
    let quien = &palabras[i + 2..];
    let primera = quien.first()?;
    if quien.len() > 4
        || !primera.starts_with(|c: char| c.is_uppercase())
        || DE_NADIE.contains(&&*limpia(primera))
    {
        return None;
    }
    // Lo que se iba a buscar es eso mismo, con lo de «canciones» delante.
    let suyas: Vec<String> = quien.iter().map(|p| limpia(p)).collect();
    let iba: Vec<String> = busca.split_whitespace().map(limpia).collect();
    let sobra = |p: &String| MUSICA.contains(&&**p) || p == "de" || p == "by";
    // Un «Los» de delante ya se ha podido quitar.
    let corta = |p: &String| p.chars().count() <= 3;
    let igual = suyas.iter().all(|p| iba.contains(p) || corta(p))
        && suyas.iter().any(|p| iba.contains(p))
        && iba.iter().all(|p| suyas.contains(p) || sobra(p))
        && iba.iter().any(sobra);
    igual.then(|| {
        let nombre = quien.join(" ");
        nombre
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_owned()
    })
}

/// «Música de Extremoduro» nombra a alguien, y «música de piano» no. `en_ingles` es cómo lo ha contado el modelo: a los nombres no
/// los traduce.
pub(crate) fn es_musica_de_alguien(dicho: &str, en_ingles: &[String]) -> bool {
    const DE: &[&str] = &["musica", "canciones", "cancion", "discos", "disco", "temas"];
    const SE_DICE_IGUAL: &[&str] = &[
        "piano",
        "violin",
        "jazz",
        "rock",
        "pop",
        "metal",
        "punk",
        "blues",
        "soul",
        "funk",
        "rap",
        "trap",
        "techno",
        "house",
        "reggae",
        "reggaeton",
        "salsa",
        "samba",
        "tango",
        "bossa",
        "nova",
        "flamenco",
        "disco",
        "gospel",
        "folk",
        "country",
        "indie",
        "chill",
        "lofi",
        "ambient",
        "relax",
        "yoga",
        "spa",
        "halloween",
        "western",
        "opera",
        "swing",
        "karaoke",
    ];
    let llano = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let Some(i) = palabras
        .windows(2)
        .position(|v| DE.contains(&v[0]) && v[1] == "de")
    else {
        return false;
    };
    let quien = &palabras[i + 2..];
    (1..=4).contains(&quien.len())
        && !quien.iter().any(|p| SE_DICE_IGUAL.contains(p))
        && quien.iter().any(|p| en_ingles.iter().any(|e| e == p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en_chino_se_quita_lo_de_pedir_y_se_sabe_si_es_una_frase() {
        for (dicho, queda) in [
            ("推荐一部科幻电影", Some("一部科幻电影")),
            ("请帮我找流浪地球", Some("流浪地球")),
            ("给我找一首安静的歌", Some("一首安静的歌")),
            ("我想听邓丽君的歌", Some("邓丽君的歌")),
            // Son títulos.
            ("找到你", None),
            ("来自深渊", None),
            ("流浪地球", None),
        ] {
            assert_eq!(sin_pedirlo(dicho), queda, "{dicho}");
        }
        assert_eq!(para_buscar("帮我找流浪地球"), Some("流浪地球"));
        assert_eq!(para_buscar("请以你的名字呼唤我"), None);
        for frase in [
            "推荐一部科幻电影",
            "有没有适合睡前听的音乐",
            "想读一本讲海盗的小说",
        ] {
            assert!(es_una_frase_en_chino(frase), "{frase}");
        }
        for nombre in ["流浪地球", "霸王别姬", "三体", "找到你", "Dune", "asdfgh"] {
            assert!(!es_una_frase_en_chino(nombre), "{nombre}");
        }
    }

    #[test]
    fn se_sabe_si_cuenta_de_que_trata_o_lo_nombra() {
        for (dicho, clase) in [
            ("a book about whales", Category::Books),
            ("find me a good documentary about bees", Category::Movies),
            ("un libro sobre el origen del ajedrez", Category::Books),
            ("quiero una peli sobre submarinos", Category::Movies),
            ("推荐一部科幻电影", Category::Movies),
            ("找一本关于海盗的书", Category::Books),
            ("我想玩一款种田游戏", Category::Games),
        ] {
            assert_eq!(de_que_clase_lo_cuenta(dicho), Some(clase), "{dicho}");
        }
        for nombra in [
            "All About Eve",
            "A Short Film About Love",
            "«un libro sobre nada»",
            "el documental sobre pulpos, Lo que el pulpo me enseñó",
            "Todo sobre mi madre",
            "find the movie Alien",
            "我想听邓丽君的歌",
            "找电影《活着》",
            "流浪地球",
        ] {
            assert_eq!(de_que_clase_lo_cuenta(nombra), None, "{nombra}");
        }
    }

    #[test]
    fn de_la_musica_de_alguien_se_busca_su_nombre() {
        for (busca, dicho, queda) in [
            (
                "canciones Camarón",
                "pon canciones de Camarón",
                Some("Camarón"),
            ),
            (
                "songs by Bob Dylan",
                "play some songs by Bob Dylan",
                Some("Bob Dylan"),
            ),
            (
                "música de Los Chichos",
                "ponme música de Los Chichos.",
                Some("Los Chichos"),
            ),
            (
                "discos Planetas",
                "ponme discos de Los Planetas",
                Some("Los Planetas"),
            ),
            ("canciones REM", "canciones de REM", Some("REM")),
            // Ya va bien, o no es de nadie.
            ("Camarón", "pon canciones de Camarón", None),
            ("canciones amor", "canciones de amor", None),
            ("canciones Navidad", "canciones de Navidad", None),
            ("discos Camarón 1979", "discos de Camarón", None),
        ] {
            assert_eq!(musica_de(busca, dicho).as_deref(), queda, "{dicho}");
        }
    }

    #[test]
    fn se_sabe_si_solo_dice_para_que_lo_quiere() {
        for tema in [
            "来一首适合睡觉的歌",
            "música para cocinar",
            "songs for a road trip",
            "un libro sobre barcos",
        ] {
            assert!(es_un_tema(tema), "{tema}");
        }
        for nombre in [
            "三体",
            "find the movie Alien",
            "Triana",
            "pon canciones de Triana",
        ] {
            assert!(!es_un_tema(nombre), "{nombre}");
        }
    }

    #[test]
    fn la_musica_de_alguien_se_busca() {
        let dice = |p: &[&str]| p.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        assert!(es_musica_de_alguien(
            "pon música de Triana",
            &dice(&["triana", "music"])
        ));
        assert!(es_musica_de_alguien(
            "quiero canciones de Rocío Jurado",
            &dice(&["rocio", "jurado"])
        ));
        assert!(!es_musica_de_alguien(
            "música de piano",
            &dice(&["piano", "music"])
        ));
        assert!(!es_musica_de_alguien(
            "música de relajación",
            &dice(&["relaxing", "music"])
        ));
        assert!(!es_musica_de_alguien(
            "música para estudiar",
            &dice(&["study", "music"])
        ));
    }
}

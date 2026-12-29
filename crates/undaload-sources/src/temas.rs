//! De qué va lo que se busca, dicho como lo clasifica cada catálogo.
//!
//! «Un cuento para mi sobrina» no lo lleva ningún título: Gutenberg lo tiene en su estantería «Children & Young Adult Reading», y
//! una biblioteca, en la materia «cuentos infantiles», «children's stories» o «儿童文学». Aquí se pasa de lo que dice la persona, en
//! español, inglés o chino, a esos nombres. Lo que no está en la lista se busca con sus palabras.

use crate::rank;

/// Un tema, con los nombres que le da cada catálogo.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tema {
    /// Cómo lo dice la gente: sin tildes y en minúsculas, en los tres idiomas.
    dichos: &'static [&'static str],
    /// Trozos de las materias y de las estanterías de Gutenberg. Delante, los más suyos.
    en_gutenberg: &'static [&'static str],
    /// Las materias de Internet Archive y de LibriVox, que pone quien lo sube, en su idioma o en inglés.
    pub(crate) materias: &'static [&'static str],
    /// Cómo se etiqueta en música, en inglés. Nada si de música no se dice así.
    pub(crate) de_musica: &'static [&'static str],
}

const fn tema(
    dichos: &'static [&'static str],
    en_gutenberg: &'static [&'static str],
    materias: &'static [&'static str],
    de_musica: &'static [&'static str],
) -> Tema {
    Tema {
        dichos,
        en_gutenberg,
        materias,
        de_musica,
    }
}

/// Van delante los más concretos: una novela de terror es de terror, y la historia de la cocina, de cocina.
#[rustfmt::skip]
const TEMAS: [Tema; 49] = [
    tema(&["cocina", "cocinar", "cocinero", "recetas", "receta", "reposteria", "pasteleria", "gastronomia", "cooking", "cook", "cookery", "cookbook", "cookbooks", "recipes", "recipe", "baking", "烹饪", "烹飪", "菜谱", "菜譜", "食谱", "食譜", "做菜", "做饭", "烘焙", "饮食", "飲食", "美食"],
        &["cookbooks and cooking", "cooking", "cookery", "gastronomy"], &["cocina", "recetas", "gastronomía", "cooking", "cookery", "cookbooks", "recipes", "烹饪", "食谱", "飲食"], &[]),
    tema(&["infantil", "infantiles", "nino", "ninos", "nina", "ninas", "hadas", "children", "childrens", "child", "kids", "fairy", "bedtime", "juvenile", "nursery", "儿童", "兒童", "孩子", "童话", "童話", "睡前"],
        &["fairy tales", "children's stories", "children's fiction", "children's literature", "children's poetry", "fables", "juvenile fiction", "children & young adult"],
        &["cuentos infantiles", "literatura infantil", "cuentos de hadas", "cuentos para niños", "infantil", "fábulas", "children", "children's stories", "juvenile literature", "juvenile fiction", "fairy tales", "儿童文学", "童话", "童話"], &["children"]),
    tema(&["ciencia ficcion", "science fiction", "sci fi", "scifi", "espacio", "space", "科幻"],
        &["science fiction", "science-fiction & fantasy"], &["ciencia ficción", "science fiction", "sci-fi", "科幻"], &["space"]),
    tema(&["novela historica", "novelas historicas", "historical fiction", "historical novel", "historical novels", "历史小说", "歷史小說"],
        &["historical fiction", "historical novels"], &["novela histórica", "historical fiction", "historical novel", "历史小说"], &[]),
    tema(&["policiaca", "policiacas", "policiaco", "detectives", "detective", "misterio", "crimen", "crimenes", "mystery", "mysteries", "crime", "whodunit", "侦探", "偵探", "推理", "悬疑", "公案"],
        &["detective and mystery", "detective fiction", "crime, thrillers and mystery", "mystery fiction", "crime"], &["novela policiaca", "misterio", "crimen", "detective", "mystery", "crime", "侦探", "公案"], &[]),
    tema(&["terror", "miedo", "fantasmas", "vampiros", "horror", "ghost", "ghosts", "scary", "spooky", "恐怖", "鬼", "鬼故事", "志怪"],
        &["ghost stories", "horror tales", "horror", "supernatural", "paranormal"], &["terror", "horror", "fantasmas", "ghost stories", "sobrenatural", "supernatural", "恐怖", "志怪"], &["dark"]),
    tema(&["animacion", "animadas", "dibujos animados", "animation", "animated", "cartoon", "cartoons", "动画", "動畫", "卡通"],
        &["cartoons", "caricatures"], &["animación", "dibujos animados", "animation", "cartoon", "动画"], &[]),
    tema(&["cine negro", "film noir", "noir", "黑色电影"], &["noir fiction", "detective"], &["film noir", "film-noir", "noir", "cine negro"], &[]),
    tema(&["oeste", "vaqueros", "western", "westerns", "cowboy", "cowboys", "西部"], &["western stories", "cowboys", "frontier and pioneer life"], &["western", "oeste", "vaqueros"], &["western", "country"]),
    tema(&["romantica", "romanticas", "romantico", "romanticos", "amor", "romance", "romances", "romantic", "love", "爱情", "愛情", "言情", "浪漫"],
        &["love stories", "romance", "man-woman relationships"], &["romance", "amor", "novela romántica", "love stories", "love", "爱情"], &["romantic", "love"]),
    tema(&["fantasia", "fantasticos", "fantastica", "fantasy", "magia", "magic", "奇幻", "神魔"],
        &["fantasy fiction", "fantasy"], &["fantasía", "fantasy", "literatura fantástica", "奇幻"], &["fantasy", "fairytale"]),
    tema(&["mar", "marinos", "marineros", "barcos", "barco", "vela", "navegar", "navegacion", "piratas", "pirata", "sea", "ships", "sailing", "sailors", "pirates", "pirate", "nautical", "航海", "海盗", "帆船"],
        &["sea stories", "sailing", "pirates", "seafaring life", "ships", "voyages and travels"], &["navegación", "piratas", "barcos", "marina", "sailing", "sea stories", "pirates", "ships", "navigation", "航海"], &["sea", "ocean"]),
    tema(&["aventuras", "aventura", "adventure", "adventures", "冒险", "冒險", "探险", "武侠", "武俠"],
        &["adventure stories", "adventure"], &["aventuras", "adventure", "adventure stories", "冒险"], &["adventure"]),
    tema(&["mitologia", "mitos", "leyendas", "leyenda", "folclore", "folklore", "mythology", "myths", "legends", "legend", "folk tales", "神话", "神話", "传说", "傳說", "民间故事"],
        &["mythology, legends & folklore", "mythology", "legends", "folklore", "tales"], &["mitología", "leyendas", "tradiciones", "folklore", "mythology", "legends", "folk tales", "神话", "民間故事"], &[]),
    tema(&["poesia", "poemas", "poema", "versos", "poetry", "poems", "poem", "verse", "诗", "詩", "诗歌", "詩歌", "诗词", "詩詞", "唐诗", "宋词"],
        &["poetry", "poems"], &["poesía", "poemas", "versos", "poetry", "poems", "诗歌", "詩"], &[]),
    tema(&["teatro", "obras de teatro", "tragedia", "theatre", "theater", "plays", "drama", "dramas", "戏剧", "戲劇", "话剧", "剧本", "戏曲"],
        &["plays/films/dramas", "drama"], &["teatro", "drama", "tragedia", "theatre", "plays", "戏剧", "戲曲"], &[]),
    tema(&["humor", "comedia", "comedias", "risa", "reir", "divertido", "divertida", "divertidas", "humour", "comedy", "comedies", "funny", "satira", "satire", "幽默", "喜剧", "喜劇", "笑话", "笑話", "搞笑"],
        &["humorous stories", "humor", "wit and humor", "satire", "comedies"], &["humor", "comedia", "sátira", "comedy", "humour", "satire", "喜剧", "笑話"], &["funny"]),
    tema(&["biografia", "biografias", "memorias", "vidas", "biography", "biographies", "memoir", "memoirs", "autobiography", "传记", "傳記", "回忆录", "自传"],
        &["biographies", "biography", "autobiography"], &["biografía", "memorias", "biography", "autobiography", "传记", "傳記"], &[]),
    tema(&["viajes", "viaje", "viajar", "viajeros", "travel", "travels", "voyages", "journeys", "旅行", "游记", "遊記", "旅游"],
        &["travel writing", "description and travel", "voyages and travels", "travel"], &["viajes", "viaje", "description and travel", "travel", "voyages and travels", "游记", "遊記"], &["travel"]),
    tema(&["jardin", "jardineria", "huerto", "huerta", "plantas", "gardening", "garden", "gardens", "plants", "horticulture", "园艺", "園藝", "种菜", "花卉"],
        &["gardening", "gardens", "horticulture", "vegetables", "nature/gardening/animals"], &["jardinería", "horticultura", "huerto", "agricultura", "plantas", "gardening", "horticulture", "gardens", "园艺"], &[]),
    tema(&["animales", "animal", "perros", "gatos", "pajaros", "aves", "naturaleza", "animals", "dogs", "cats", "birds", "nature", "wildlife", "动物", "動物", "自然"],
        &["animals", "natural history", "birds", "nature"], &["animales", "naturaleza", "zoología", "animals", "nature", "natural history", "动物"], &["nature"]),
    tema(&["ajedrez", "chess", "象棋", "围棋", "圍棋"], &["chess"], &["ajedrez", "chess", "象棋"], &[]),
    tema(&["deporte", "deportes", "futbol", "sport", "sports", "football", "体育", "體育", "武术", "武術"],
        &["sports", "sports/hobbies", "games"], &["deportes", "deporte", "sports", "athletics", "体育"], &["sport"]),
    tema(&["manualidades", "costura", "coser", "carpinteria", "bricolaje", "ganchillo", "crafts", "sewing", "knitting", "crochet", "woodworking", "carpentry", "手工", "编织", "木工"],
        &["handicraft", "sewing", "knitting", "crocheting", "carpentry", "woodwork", "how to ..."], &["manualidades", "costura", "labores", "carpintería", "handicraft", "sewing", "knitting", "carpentry", "woodwork"], &[]),
    tema(&["arquitectura", "architecture", "建筑", "建築"], &["architecture"], &["arquitectura", "architecture", "建筑"], &[]),
    tema(&["arte", "pintura", "pintores", "dibujo", "dibujar", "art", "painting", "painters", "drawing", "艺术", "藝術", "绘画", "繪畫", "书法", "書法"],
        &["art", "painting", "painters", "drawing"], &["arte", "pintura", "dibujo", "art", "painting", "drawing", "艺术", "繪畫"], &[]),
    tema(&["filosofia", "filosofos", "etica", "philosophy", "ethics", "哲学", "哲學", "儒家", "道家"],
        &["philosophy & ethics", "philosophy", "ethics"], &["filosofía", "ética", "philosophy", "哲学", "哲學"], &[]),
    tema(&["psicologia", "autoayuda", "psychology", "self help", "心理", "心理学", "心理學"],
        &["psychiatry/psychology", "psychology", "conduct of life", "success"], &["psicología", "psychology", "conduct of life", "self-help", "心理学"], &[]),
    tema(&["religion", "espiritualidad", "biblia", "budismo", "spirituality", "bible", "buddhism", "宗教", "佛教", "佛经", "道教"],
        &["religion/spirituality", "religion", "bible", "buddhism"], &["religión", "biblia", "religion", "bible", "buddhism", "宗教", "佛教"], &["spiritual"]),
    tema(&["economia", "negocios", "dinero", "finanzas", "economics", "business", "finance", "money", "经济", "經濟", "商业", "理财"],
        &["economics", "business/management", "finance"], &["economía", "comercio", "finanzas", "economics", "commerce", "finance", "经济", "經濟"], &[]),
    tema(&["politica", "politics", "political", "政治"], &["politics", "political science"], &["política", "derecho político", "politics", "political science", "政治"], &["political"]),
    tema(&["guerra", "guerras", "batallas", "war", "wars", "military", "战争", "戰爭", "军事", "兵法"],
        &["history - warfare", "war", "military"], &["guerra", "historia militar", "war", "military history", "战争", "兵法"], &["war"]),
    tema(&["salud", "medicina", "medicinales", "health", "medicine", "herbal", "医学", "醫學", "中医", "中醫", "养生", "本草", "健康"],
        &["health & medicine", "medicine", "materia medica", "hygiene"], &["medicina", "salud", "higiene", "medicine", "health", "中医", "醫學", "本草"], &["meditation"]),
    tema(&["matematicas", "algebra", "geometria", "mathematics", "math", "maths", "geometry", "数学", "數學", "算术"],
        &["mathematics", "geometry", "algebra"], &["matemáticas", "geometría", "álgebra", "mathematics", "数学", "算術"], &[]),
    tema(&["astronomia", "estrellas", "astronomy", "stars", "天文", "星星"], &["astronomy", "stars"], &["astronomía", "astronomy", "天文"], &[]),
    tema(&["ciencia", "ciencias", "fisica", "quimica", "biologia", "science", "physics", "chemistry", "biology", "科学", "科學", "物理", "化学", "生物"],
        &["science -", "science", "physics", "chemistry", "biology"], &["ciencia", "ciencias naturales", "física", "química", "science", "physics", "chemistry", "科学"], &[]),
    tema(&["idiomas", "gramatica", "aprender ingles", "aprender espanol", "aprender chino", "languages", "grammar", "learn spanish", "learn english", "learn chinese", "语法", "语言", "学英语", "学西班牙语"],
        &["language & communication", "grammar", "readers", "textbooks for foreign speakers"], &["gramática", "enseñanza de idiomas", "grammar", "language", "语法", "語言"], &[]),
    tema(&["documental", "documentales", "documentary", "documentaries", "纪录片", "紀錄片"], &["history", "nature"], &["documental", "documentary", "纪录片"], &[]),
    // De música: de un libro de jazz también vale la materia.
    tema(&["jazz", "swing", "bebop", "爵士", "爵士乐"], &["jazz"], &["jazz", "swing"], &["jazz", "swing"]),
    tema(&["blues", "布鲁斯", "蓝调"], &["blues"], &["blues"], &["blues"]),
    tema(&["musica clasica", "clasica", "opera", "orquesta", "piano", "violin", "sinfonia", "classical", "classical music", "orchestra", "symphony", "古典", "古典音乐", "钢琴", "交响"],
        &["music", "operas", "composers"], &["classical music", "música clásica", "musopen", "orchestra", "symphony"], &["classical", "piano"]),
    tema(&["relajante", "relajarme", "relajar", "dormir", "estudiar", "ambiental", "ambient", "relaxing", "relax", "chill", "sleep", "study", "calm", "轻音乐", "放松", "助眠"],
        &["sleep", "relaxation"], &["ambient", "relax", "chillout", "downtempo"], &["relaxing", "ambient", "chillout"]),
    tema(&["electronica", "techno", "electronic", "electro", "电子", "電子", "电子音乐"], &["electronic"], &["electronic", "electronica", "techno", "house"], &["electronic", "techno"]),
    tema(&["rock", "metal", "punk", "indie", "摇滚", "搖滾"], &["rock music"], &["rock", "indie", "metal", "punk"], &["rock", "indie"]),
    tema(&["flamenco", "guitarra espanola", "弗拉门戈"], &["songs, spanish", "folk songs, spanish"], &["flamenco"], &["flamenco"]),
    tema(&["latina", "latino", "salsa", "cumbia", "tango", "bossa nova", "latin", "拉丁"],
        &["folk music", "songs, spanish"], &["latin", "salsa", "cumbia", "tango", "bossa nova"], &["latin"]),
    tema(&["folk", "celta", "celtica", "acustica", "acoustic", "celtic", "guitarra", "guitar", "民谣", "民乐", "吉他", "古筝"],
        &["folk music", "folk songs", "ballads"], &["folk", "acoustic", "celtic", "guitar"], &["folk", "acoustic"]),
    // Y al final los que caben en cualquiera de los de arriba.
    tema(&["historia", "historico", "historicas", "imperio romano", "edad media", "history", "historical", "ancient", "medieval", "历史", "歷史", "史书", "古代"],
        &["history -", "history"], &["historia", "history", "历史", "歷史"], &[]),
    tema(&["cuento", "cuentos", "relatos", "relato", "historias", "short stories", "short story", "stories", "tales", "novela", "novelas", "novel", "novels", "clasico", "clasicos", "classics", "classic", "故事", "短篇", "小说", "小說", "名著", "经典"],
        &["short stories", "classics of literature", "novels"], &["cuentos", "relatos", "novela", "short stories", "fiction", "短篇小说", "小说", "小說"], &["story"]),
];

/// Estas estanterías las llena la gente con lo que más se lee: entre iguales, delante.
const LO_MAS_LEIDO: [&str; 6] = [
    "best books ever",
    "best loved",
    "harvard classics",
    "classics of literature",
    "nobel prizes",
    "banned books",
];

/// Lo que se pide: el tema, si es uno de los conocidos, y lo que además dicen sus palabras.
#[derive(Debug)]
pub(crate) struct Pedido {
    pub(crate) tema: Option<&'static Tema>,
    /// Las maneras de decirlo que llevan algo más que el tema: de «cocina mexicana», entera.
    pub(crate) enteras: Vec<String>,
}

/// En cuántas maneras se mira. Quien pregunta manda la más suya delante.
const MANERAS: usize = 4;

/// Las palabras, sin tildes y con un espacio a cada lado; lo que no se separa en palabras, como está.
fn llano(dicho: &str) -> String {
    format!(" {} ", rank::tokens(dicho).join(" "))
}

fn lo_nombra(dicho: &str, frase: &str, llana: &str) -> bool {
    if dicho.is_ascii() {
        llana.contains(&format!(" {dicho} "))
    } else {
        frase.contains(dicho)
    }
}

/// De qué se habla, dicho de una o de varias maneras. Manda la primera que se entienda.
pub(crate) fn leer(maneras: &[String]) -> Pedido {
    let maneras = || {
        let dichas = maneras.iter().map(|m| m.trim());
        dichas.filter(|m| !m.is_empty()).take(MANERAS)
    };
    let tema = maneras().find_map(|frase| {
        let llana = llano(frase);
        let suyo = |t: &&Tema| t.dichos.iter().any(|d| lo_nombra(d, frase, &llana));
        TEMAS.iter().find(suyo)
    });
    let dice_mas = |frase: &&str| tema.is_none_or(|t| t.dice_algo_mas(frase));
    let enteras = maneras().filter(dice_mas).map(str::to_owned).collect();
    Pedido { tema, enteras }
}

/// Dicen qué clase de cosa es, y no de qué va.
const DE_RELLENO: [&str; 33] = [
    "libro",
    "libros",
    "audiolibro",
    "audiolibros",
    "cuento",
    "cuentos",
    "novela",
    "novelas",
    "pelicula",
    "peliculas",
    "cine",
    "musica",
    "canciones",
    "book",
    "books",
    "audiobook",
    "audiobooks",
    "story",
    "stories",
    "novel",
    "novels",
    "movie",
    "movies",
    "film",
    "films",
    "music",
    "songs",
    "fiction",
    "literatura",
    "literature",
    "tales",
    "aprender",
    "learn",
];

impl Tema {
    /// ¿Queda algo por decir si se quita el tema? De «libros de cocina» no; de «cocina mexicana», sí.
    fn dice_algo_mas(&self, frase: &str) -> bool {
        if !frase.is_ascii() && rank::palabras_clave(frase).is_empty() {
            let mut resto = frase.to_owned();
            for d in self.dichos.iter().filter(|d| !d.is_ascii()) {
                resto = resto.replace(d, "");
            }
            const DE_CLASE: [&str; 11] = [
                "故事", "小说", "小說", "音乐", "電影", "电影", "文学", "书籍", "书", "類", "类",
            ];
            for d in DE_CLASE {
                resto = resto.replace(d, "");
            }
            return resto.chars().filter(|c| c.is_alphanumeric()).count() > 1;
        }
        let mut llana = llano(frase);
        for d in self.dichos {
            llana = llana.replace(&format!(" {d} "), "  ");
        }
        let resto = rank::palabras_clave(&llana);
        let quedan = resto
            .iter()
            .filter(|p| !rank::es_vacia(p) && p.chars().count() > 1);
        quedan
            .into_iter()
            .any(|p| !DE_RELLENO.contains(&p.as_str()))
    }

    /// Cuánto es de este tema un libro de Gutenberg, por sus materias y estanterías en minúsculas: cero es lo más.
    fn grado(&self, materias: &str) -> Option<usize> {
        self.en_gutenberg.iter().position(|m| nombra(materias, m))
    }
}

/// ¿Lleva la materia, desde el principio de una palabra? «art» no es «heart».
fn nombra(materias: &str, cual: &str) -> bool {
    materias.match_indices(cual).any(|(i, _)| {
        let antes = materias[..i].chars().next_back();
        let despues = materias[i + cual.len()..].chars().next();
        let corta = cual.len() < 5;
        !antes.is_some_and(char::is_alphanumeric)
            && !(corta && despues.is_some_and(char::is_alphanumeric))
    })
}

/// El sitio de un libro de Gutenberg entre los de lo que se pide; el menor, delante. Nada si no es de eso. `titulo` lleva
/// también quién lo firma.
pub(crate) fn sitio(pedido: &Pedido, titulo: &str, materias: &str) -> Option<(bool, usize, bool)> {
    let grado = pedido.tema.map(|t| t.grado(materias));
    let entera = !pedido.enteras.is_empty() && {
        let suyas = rank::tokens(&format!("{titulo} {materias}"));
        pedido.enteras.iter().any(|frase| {
            let palabras = rank::palabras_clave(frase);
            if palabras.is_empty() {
                return titulo.contains(frase.as_str());
            }
            palabras.iter().all(|p| suyas.contains(p))
        })
    };
    let grado = match grado {
        Some(Some(grado)) => grado,
        _ if entera => 0,
        _ => return None,
    };
    let leido = LO_MAS_LEIDO.iter().any(|e| materias.contains(e));
    Some((!entera, grado, !leido))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn de(maneras: &[&str]) -> Pedido {
        leer(&maneras.iter().map(|m| (*m).to_owned()).collect::<Vec<_>>())
    }

    /// El primer nombre que le da a cada uno Internet Archive.
    fn materia(maneras: &[&str]) -> &'static str {
        de(maneras).tema.map_or("", |t| t.materias[0])
    }

    #[test]
    fn se_entiende_en_los_tres_idiomas() {
        for (dicho, suya) in [
            ("cuentos infantiles", "cuentos infantiles"),
            ("bedtime stories", "cuentos infantiles"),
            ("童话故事", "cuentos infantiles"),
            ("libros de cocina", "cocina"),
            ("learn to cook", "cocina"),
            ("家常菜谱", "cocina"),
            ("novela histórica", "novela histórica"),
            ("Historia", "historia"),
            ("历史", "historia"),
            ("viajes", "viajes"),
            ("música relajante", "ambient"),
            ("爵士乐", "jazz"),
        ] {
            assert_eq!(materia(&[dicho]), suya, "{dicho}");
        }
        assert!(de(&["apicultura"]).tema.is_none());
    }

    #[test]
    fn manda_la_primera_manera_que_se_entienda() {
        assert_eq!(materia(&["apicultura", "cooking"]), "cocina");
        assert_eq!(materia(&["terror", "love stories"]), "terror");
        assert!(de(&[]).tema.is_none() && de(&["", " "]).enteras.is_empty());
    }

    #[test]
    fn lo_que_dice_de_mas_no_se_pierde() {
        assert!(
            de(&["libros de cocina", "cooking", "菜谱"])
                .enteras
                .is_empty()
        );
        assert_eq!(
            de(&["cocina mexicana", "cooking"]).enteras,
            ["cocina mexicana"]
        );
        assert_eq!(de(&["apicultura"]).enteras, ["apicultura"]);
        assert_eq!(de(&["四川菜谱大全"]).enteras.len(), 1);
    }

    #[test]
    fn un_libro_es_del_tema_por_sus_materias() {
        let arte = de(&["arte"]);
        assert!(sitio(&arte, "Heart of Darkness", "psychological fiction; heart").is_none());
        assert!(sitio(&arte, "Los pintores", "painting, spanish; art").is_some());
        let mexicana = de(&["mexican cooking"]);
        let suyo = sitio(&mexicana, "La cocinera", "cooking, mexican");
        assert!(
            suyo < sitio(&mexicana, "La cocina", "cooking"),
            "delante, lo que lo dice todo"
        );
        assert!(sitio(&mexicana, "Don Quijote", "romances").is_none());
        // Ningún título se deja fuera por ser infantil el tema.
        let noches = "fairy tales; arabs -- folklore; tales -- arab countries";
        assert!(sitio(&de(&["cuentos infantiles"]), "Las mil y una noches", noches).is_some());
        assert!(sitio(&de(&["leyendas"]), "Las mil y una noches", noches).is_some());
    }

    /// Un tema sin nombre en algún catálogo no encontraría nada en él.
    #[test]
    fn todos_tienen_nombre_en_cada_catalogo() {
        for t in &TEMAS {
            assert!(
                !t.en_gutenberg.is_empty() && !t.materias.is_empty(),
                "{t:?}"
            );
            for d in t.dichos {
                let llano_ya = !d.is_ascii() || llano(d).trim() == *d;
                assert!(llano_ya, "«{d}» no se reconocería nunca");
            }
            assert!(t.en_gutenberg.iter().all(|m| *m == m.to_lowercase()));
        }
    }
}

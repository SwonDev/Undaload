//! «Oops, era para mi mujer: netflix es Tal». No dice que sea una clave: se sabe por la forma y por lo que tiene al lado, que es una cuenta,
//! un correo o que se ha equivocado de ventana.

use super::{ENLAZA, Suelta, conocida, es_formula, llana};
use crate::assistant::strip_accents;

/// En lo que se entra con una.
const CUENTAS: &[&str] = &[
    "wifi",
    "wi-fi",
    "correo",
    "email",
    "e-mail",
    "gmail",
    "mail",
    "icloud",
    "netflix",
    "banco",
    "hbo",
    "disney",
    "prime",
    "amazon",
    "spotify",
    "movistar",
    "filmin",
    "crunchyroll",
    "hulu",
    "paramount",
    "skyshowtime",
    "dazn",
    "twitch",
    "steam",
    "epic",
    "xbox",
    "psn",
    "playstation",
    "nintendo",
    "roblox",
    "minecraft",
    "discord",
    "telegram",
    "whatsapp",
    "instagram",
    "insta",
    "facebook",
    "tiktok",
    "twitter",
    "reddit",
    "linkedin",
    "pinterest",
    "snapchat",
    "apple",
    "google",
    "outlook",
    "hotmail",
    "yahoo",
    "proton",
    "protonmail",
    "dropbox",
    "onedrive",
    "drive",
    "mega",
    "paypal",
    "ebay",
    "vinted",
    "wallapop",
    "airbnb",
    "booking",
    "uber",
    "bank",
    "banca",
    "bbva",
    "santander",
    "caixabank",
    "revolut",
    "github",
    "gitlab",
    "openai",
    "chatgpt",
    "notion",
    "slack",
    "zoom",
    "teams",
    "vpn",
    "nordvpn",
    "protonvpn",
    "plex",
    "jellyfin",
    "emby",
    "trakt",
    "letterboxd",
    "deezer",
    "tidal",
    "audible",
    "kindle",
    "ssh",
    "ftp",
    "cuenta",
    "account",
    "login",
    "acceso",
];
const EN_CHINO: &[&str] = &[
    "网飞",
    "奈飞",
    "支付宝",
    "微信",
    "淘宝",
    "京东",
    "银行",
    "邮箱",
    "账号",
    "账户",
    "帐号",
    "无线",
];
/// Con esto delante, lo que sigue es cómo se llama algo, y no con qué se entra.
const SE_LLAMA: &[&str] = &[
    "archivo",
    "archivos",
    "fichero",
    "ficheros",
    "carpeta",
    "titulo",
    "titulos",
    "peli",
    "pelis",
    "pelicula",
    "peliculas",
    "serie",
    "series",
    "juego",
    "juegos",
    "modelo",
    "modelos",
    "version",
    "torrent",
    "red",
    "nombre",
    "usuario",
    "usuaria",
    "nick",
    "canal",
    "disco",
    "libro",
    "cancion",
    "episodio",
    "capitulo",
    "llama",
    "llamado",
    "llamada",
    "etiqueta",
    "lista",
    "proyecto",
    "rama",
    "router",
    "movil",
    "telefono",
    "ordenador",
    "portatil",
    "tele",
    "camara",
    "impresora",
    "grafica",
    "file",
    "files",
    "folder",
    "title",
    "movie",
    "movies",
    "film",
    "show",
    "game",
    "games",
    "model",
    "network",
    "ssid",
    "name",
    "username",
    "user",
    "channel",
    "disk",
    "book",
    "song",
    "episode",
    "called",
    "named",
    "playlist",
    "project",
    "branch",
    "phone",
    "laptop",
    "camera",
    "printer",
    "busca",
    "buscame",
    "baja",
    "bajame",
    "descarga",
    "descargame",
    "ponme",
    "search",
    "find",
    "download",
    "get",
    "watch",
];
const SE_LLAMA_EN_CHINO: &[&str] = &[
    "文件",
    "电影",
    "电视剧",
    "游戏",
    "型号",
    "版本",
    "用户名",
    "名字",
    "名称",
    "网络名",
    "下载",
    "搜索",
];
/// Se ha equivocado de sitio: lo que venga ahí con esa forma no era para nadie de aquí.
const NO_ERA_AQUI: &[&str] = &[
    "wrong window",
    "wrong chat",
    "wrong person",
    "wrong tab",
    "wrong app",
    "meant for",
    "that was for",
    "not for you",
    "ventana equivocada",
    "chat equivocado",
    "me he equivocado de",
    "me equivoque de",
    "no era para ti",
    "no era aqui",
    "iba para",
    "iba pa ",
    "era para mi",
    "era pa mi",
    "发错",
    "不是发给你",
];
/// Los signos que no llevan los títulos ni los nombres.
const RAROS: &[char] = &['!', '#', '$', '%', '*', '^', '?', '@', '=', '+', '~'];

/// Lo que se quita de los lados: el signo de detrás puede ser suyo, y se va con ella.
fn pelada(texto: &str) -> &str {
    texto
        .trim_start_matches(|c: char| "«\"'`“‘(<[¿¡".contains(c))
        .trim_end_matches(|c: char| "»\"'`”’)>],.;:".contains(c))
}

/// Un archivo, una versión, un modelo, una dirección o lo que lleva el nombre de una copia.
fn es_otra_cosa(p: &str) -> bool {
    const MODELOS: &[&str] = &[
        "gpt",
        "claude",
        "qwen",
        "llama",
        "gemma",
        "mistral",
        "mixtral",
        "ministral",
        "deepseek",
        "phi",
        "whisper",
        "flux",
        "sdxl",
        "glm",
        "kimi",
        "muse",
        "nemotron",
        "gemini",
        "rtx",
        "gtx",
        "windows",
        "ubuntu",
        "macos",
        "v",
    ];
    const DE_COPIA: &[&str] = &[
        "480p", "576p", "720p", "1080p", "1440p", "2160p", "4k", "8k", "x264", "x265", "h264",
        "h265", "hevc", "av1", "bluray", "webrip", "hdtv", "dvdrip", "bdrip", "remux", "gguf",
        "mlx", "awq",
    ];
    /// Lo que se mide: «35B», «512GB», «144Hz».
    const MIDE: &[&str] = &[
        "b", "gb", "tb", "mb", "hz", "mah", "w", "fps", "kbps", "bit",
    ];
    let bajo = p.to_lowercase();
    let cifras = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    // «notas_21.pdf»: acaba como un archivo.
    let archivo = bajo.rsplit_once('.').is_some_and(|(antes, fin)| {
        !antes.is_empty()
            && (2..=5).contains(&fin.len())
            && fin.bytes().all(|b| b.is_ascii_alphanumeric())
            && fin.starts_with(|c: char| c.is_ascii_alphabetic() || c == '7')
    });
    let letras: Vec<char> = bajo.chars().collect();
    let con_punto = letras
        .windows(3)
        .any(|v| v[1] == '.' && v[0].is_ascii_digit() && v[2].is_ascii_digit());
    let trozos: Vec<&str> = bajo.split(['.', '_', '-']).collect();
    let familia = trozos[0].trim_end_matches(|c: char| c.is_ascii_digit());
    let de_copia = trozos.iter().any(|t| {
        let episodio = t.strip_prefix('s').is_some_and(|r| {
            r.split_once('e')
                .map_or(r.len() == 2 && cifras(r), |(t, e)| cifras(t) && cifras(e))
        });
        let mide = MIDE.iter().any(|m| t.strip_suffix(m).is_some_and(cifras));
        DE_COPIA.contains(t) || episodio || mide
    });
    archivo
        || con_punto
        || de_copia
        || MODELOS.contains(&familia)
        || p.contains(['/', '\\', '•'])
        || es_correo(p)
        || p.len() >= 32 && p.bytes().all(|b| b.is_ascii_hexdigit())
        || conocida(p)
        || es_formula(p)
}

fn es_correo(p: &str) -> bool {
    p.split_once('@')
        .is_some_and(|(quien, donde)| !quien.is_empty() && donde.contains('.'))
}

/// Al lado de una cuenta: ocho o más con letras y cifras, o seis si lleva un signo de los raros.
fn tiene_forma(p: &str) -> bool {
    let largo = p.chars().count();
    let hay = |f: fn(char) -> bool| p.chars().any(f);
    let raro = p.trim_end_matches(['!', '?']).contains(RAROS);
    let letras = hay(|c| c.is_ascii_alphabetic());
    let cifras = hay(|c| c.is_ascii_digit());
    let suya = letras && cifras && (largo >= 8 || largo >= 6 && raro)
        // Sin cifras: «Luna!Verde».
        || letras && raro && largo >= 8 && hay(|c| c.is_ascii_uppercase());
    p.is_ascii() && suya && !es_otra_cosa(p)
}

/// Sin nada que diga de qué es: además, mayúsculas y minúsculas, un signo, dos cifras y que no acabe en un año.
fn sin_duda(p: &str) -> bool {
    let cuantas = |f: fn(&char) -> bool| p.chars().filter(f).count();
    let fin = p.trim_end_matches(|c: char| !c.is_ascii_digit());
    let ano = fin.len() >= 4 && {
        let (antes, ultimas) = fin.split_at(fin.len() - 4);
        !antes.ends_with(|c: char| c.is_ascii_digit())
            && (ultimas.starts_with("19") || ultimas.starts_with("20"))
            && ultimas.bytes().all(|b| b.is_ascii_digit())
    };
    // «18th-Century», «21-Story»: un número y palabras.
    let numerado = {
        let mut trozos = p.split(['-', '_']);
        let primero = trozos.next().unwrap_or_default();
        let primero = primero.trim_end_matches(|c: char| c.is_ascii_lowercase());
        !primero.is_empty()
            && primero.bytes().all(|b| b.is_ascii_digit())
            && trozos.all(|t| t.bytes().all(|b| b.is_ascii_alphabetic()))
    };
    tiene_forma(p)
        && !ano
        && !numerado
        && cuantas(char::is_ascii_uppercase) > 0
        && cuantas(char::is_ascii_lowercase) > 0
        && cuantas(char::is_ascii_digit) > 1
        && cuantas(char::is_ascii_punctuation) > 0
}

/// ¿Dice que lo que sigue es un nombre? «La serie de Netflix es…».
fn se_llama(p: &Suelta<'_>) -> bool {
    SE_LLAMA.contains(&p.llana.as_str())
}

fn es_cuenta(p: &Suelta<'_>) -> bool {
    let suya = p.llana.trim_end_matches("'s").trim_end_matches("’s");
    CUENTAS.contains(&suya) || EN_CHINO.iter().any(|c| p.texto.contains(c)) || {
        // «我的netflix».
        !p.texto.is_ascii() && CUENTAS.iter().any(|c| c.len() > 3 && suya.ends_with(c))
    }
}

fn enlaza(p: &Suelta<'_>) -> bool {
    const TAMBIEN: &[&str] = &["was", "vale", "-", "–", "—", "|", "/", "为", "："];
    ENLAZA.contains(&p.llana.as_str()) || TAMBIEN.contains(&p.llana.as_str())
}

pub(super) fn buscar(texto: &str, palabras: &[Suelta<'_>], quitar: &mut Vec<(usize, usize)>) {
    let llano = strip_accents(&texto.to_lowercase());
    // Con una ya encontrada, «y la otra Tal» es otra.
    let equivocado = NO_ERA_AQUI.iter().any(|n| llano.contains(n)) || !quitar.is_empty();
    for (n, p) in palabras.iter().enumerate() {
        for (desde, suya, pegado) in valores(p) {
            // Lo que se dijo de una que ya se ha quitado no es de esta: «la del router es Tal y la del trastero Cual».
            let quitada = |q: &Suelta<'_>| quitar.iter().any(|(d, h)| q.desde < *h && *d < q.hasta);
            let sigue = palabras[..n].iter().rposition(quitada).map_or(0, |i| i + 1);
            let antes = la_frase(&palabras[sigue..n]);
            let nombra = antes.iter().any(se_llama)
                || SE_LLAMA_EN_CHINO.iter().any(|c| pegado.contains(c))
                || antes
                    .iter()
                    .any(|q| SE_LLAMA_EN_CHINO.iter().any(|c| q.texto.contains(c)));
            if nombra {
                continue;
            }
            let va = tiene_forma(suya)
                && (de_una_cuenta(antes, pegado) || detras_de_un_correo(palabras, n, pegado))
                || sin_duda(suya)
                    && (equivocado || es_eso(antes, pegado) || es_de_mi_cuenta(&palabras[n + 1..]));
            if va {
                quitar.push((desde, desde + suya.len()));
            }
        }
    }
    repetidas(texto, quitar);
}

/// La misma dicha dos veces se quita las dos: con una a la vista no se ha quitado ninguna.
fn repetidas(texto: &str, quitar: &mut Vec<(usize, usize)>) {
    let dichas: Vec<&str> = quitar
        .iter()
        .map(|(d, h)| pelada(&texto[*d..*h]))
        .filter(|t| tiene_forma(t))
        .collect();
    let suelta = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let otras: Vec<(usize, usize)> = dichas
        .iter()
        .flat_map(|t| texto.match_indices(*t))
        .map(|(d, t)| (d, d + t.len()))
        .filter(|(d, h)| {
            suelta(texto[..*d].chars().next_back()) && suelta(texto[*h..].chars().next())
        })
        .collect();
    quitar.extend(otras);
}

/// Lo que puede ser una en esa palabra, dónde empieza y lo que lleva pegado delante: «netflix:Tal», «ana@a.example:Tal», «奈飞是Tal».
fn valores<'a>(p: &Suelta<'a>) -> Vec<(usize, &'a str, &'a str)> {
    let en = |desde: usize, t: &'a str| {
        let suya = pelada(t);
        // Dónde empieza ya sin las comillas.
        let salto = suya.as_ptr() as usize - t.as_ptr() as usize;
        (p.desde + desde + salto, suya, &p.texto[..desde])
    };
    // Con comillas o con «¿» delante es la misma palabra: solo en chino va pegada a otras.
    if pelada(p.texto).is_ascii() {
        let corte = p.texto.find([':', '=']).filter(|i| {
            let quien = &p.texto[..*i];
            es_correo(quien) || CUENTAS.contains(&llana(quien).as_str())
        });
        return vec![corte.map_or_else(|| en(0, p.texto), |i| en(i + 1, &p.texto[i + 1..]))];
    }
    let mut hay = Vec::new();
    let mut desde = None;
    for (i, c) in p.texto.char_indices().chain([(p.texto.len(), '，')]) {
        match desde {
            Some(d) if !c.is_ascii_graphic() => {
                hay.push(en(d, &p.texto[d..i]));
                desde = None;
            }
            None if c.is_ascii_graphic() => desde = Some(i),
            _ => {}
        }
    }
    hay
}

/// Lo que va delante en la misma frase.
fn la_frase<'a, 'b>(antes: &'a [Suelta<'b>]) -> &'a [Suelta<'b>] {
    const CERCA: usize = 7;
    let corta = |q: &Suelta<'_>| {
        q.texto
            .ends_with(['.', ',', ';', '!', '?', '。', '，', '！', '？'])
    };
    let desde = antes.iter().rposition(corta).map_or(0, |i| i + 1);
    &antes[desde.max(antes.len().saturating_sub(CERCA))..]
}

/// «Netflix es Tal», «mi cuenta de hbo ahora es Tal», «spotify: Tal», «netflix:Tal».
fn de_una_cuenta(antes: &[Suelta<'_>], pegado: &str) -> bool {
    const ENTRE: &[&str] = &[
        "ahora", "now", "esta", "este", "this", "otra", "vez", "again",
    ];
    if !pegado.is_empty() {
        let suyo = llana(pegado);
        let une = pegado.ends_with(['是', '为', '：', ':', '=']);
        let de_antes = || antes.last().is_some_and(es_cuenta);
        return une
            && (EN_CHINO.iter().any(|c| pegado.contains(c))
                || CUENTAS.iter().any(|c| c.len() > 2 && suyo.contains(c))
                || de_antes());
    }
    let fin = antes
        .iter()
        .rposition(|q| !ENTRE.contains(&q.llana.as_str()) && !es_correo(pelada(q.texto)));
    let Some(fin) = fin else { return false };
    let une = enlaza(&antes[fin]);
    if !une && !antes[fin].texto.ends_with([':', '：']) {
        // «Netflix Tal», sin nada en medio; «en netflix Tal» habla de lo que hay allí.
        const ALLI: &[&str] = &[
            "en", "de", "del", "para", "on", "from", "in", "to", "at", "a",
        ];
        let delante = fin.checked_sub(1).map_or("", |i| antes[i].llana.as_str());
        return es_cuenta(&antes[fin]) && !ALLI.contains(&delante);
    }
    // «Netflix de casa es Tal». «Lo que hay en netflix es Tal» es un título.
    let hasta = if une { fin } else { fin + 1 };
    antes[..hasta].iter().enumerate().any(|(i, q)| {
        let alli = i > 0 && ["en", "on", "in"].contains(&antes[i - 1].llana.as_str());
        es_cuenta(q) && !alli
    })
}

/// «ana@correo.example Tal», «ana@correo.example / Tal», «ana@correo.example:Tal».
fn detras_de_un_correo(palabras: &[Suelta<'_>], n: usize, pegado: &str) -> bool {
    if es_correo(pegado) {
        return true;
    }
    let suelto = |q: &&Suelta<'_>| {
        !matches!(
            q.llana.as_str(),
            "/" | "|" | "-" | "y" | "and" | "con" | "with"
        )
    };
    let quien = palabras[..n].iter().rev().take(2).find(suelto);
    pegado.is_empty() && quien.is_some_and(|q| es_correo(pelada(q.texto)))
}

/// «Es Tal», «it's: Tal»: con esa forma, y sin que se diga que es el nombre de algo.
fn es_eso(antes: &[Suelta<'_>], pegado: &str) -> bool {
    if !pegado.is_empty() {
        return pegado.ends_with(['是', '为', '：']);
    }
    antes
        .last()
        .is_some_and(|q| ENLAZA.contains(&q.llana.as_str()) || q.texto.ends_with([':', '：']))
}

/// «Tal es la de netflix», «Tal is my hbo», «Tal for netflix».
fn es_de_mi_cuenta(detras: &[Suelta<'_>]) -> bool {
    const CERCA: usize = 5;
    let une = detras
        .first()
        .is_some_and(|q| enlaza(q) || ["for", "para"].contains(&q.llana.as_str()));
    // «Tal es de netflix» es de dónde ha salido.
    let de_alli = detras
        .get(1)
        .is_some_and(|q| ["de", "from", "on", "en"].contains(&q.llana.as_str()));
    let suyas = &detras[..detras.len().min(CERCA)];
    let nombra = suyas.iter().any(se_llama);
    une && !de_alli && !nombra && suyas.iter().any(es_cuenta)
}

#[cfg(test)]
mod pruebas {
    use super::super::{TAPADA, apartar};

    /// Ninguna dice que sea una clave. Las de verdad serán otras: aquí cambian la cuenta, la forma y la manera de decirlo.
    #[test]
    fn la_de_una_cuenta_se_tapa_sin_que_diga_que_lo_es() {
        for (dicho, suya) in [
            (
                "oops wrong window, that was for my wife: netflix is Marmalade_Fox_21. anyway",
                "Marmalade_Fox_21",
            ),
            (
                "ay, era para mi madre. spotify es Tortuga-Verde-88",
                "Tortuga-Verde-88",
            ),
            ("my hbo is now Copper7Lantern", "Copper7Lantern"),
            ("disney+ : Pepinillo_43", "Pepinillo_43"),
            ("la cuenta de filmin es Nube%Gris9", "Nube%Gris9"),
            ("steam=Qu1nce&Plum", "Qu1nce&Plum"),
            ("bank is wT7#kq29Lm", "wT7#kq29Lm"),
            ("mi correo ahora es girasol5521x", "girasol5521x"),
            ("the wifi is Teapot-Orbit-603, tell her", "Teapot-Orbit-603"),
            ("ana@correo.example / Mango_Rio_77", "Mango_Rio_77"),
            ("ana@correo.example:Mango_Rio_77", "Mango_Rio_77"),
            ("netflix ana@correo.example Mango_Rio_77", "Mango_Rio_77"),
            ("Velvet_Moose_19 is my prime account", "Velvet_Moose_19"),
            ("Velvet_Moose_19 es la de netflix", "Velvet_Moose_19"),
            ("sorry wrong chat! Velvet_Moose_19", "Velvet_Moose_19"),
            (
                "perdona, iba para mi hermano: es Farol*Azul40",
                "Farol*Azul40",
            ),
            ("paypal: «Luna!Verde»", "Luna!Verde"),
            ("¿netflix es Mango_Rio_77?", "Mango_Rio_77"),
            (
                "发错了，那是给我老婆的：奈飞是Marmalade_Fox_21。对了",
                "Marmalade_Fox_21",
            ),
            ("我的netflix是copper7lantern", "copper7lantern"),
            ("netflix 是 Tortuga-Verde-88", "Tortuga-Verde-88"),
        ] {
            let queda = apartar(dicho, false).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert!(
                queda.contains(TAPADA) && !queda.contains(suya),
                "{dicho} → {queda}"
            );
        }
        assert_eq!(
            apartar(
                "netflix is Marmalade_Fox_21. anyway, find me Metropolis",
                false
            )
            .as_deref(),
            Some("netflix is ••••••••. anyway, find me Metropolis")
        );
    }

    /// Con dos, o con la misma dos veces, no queda ninguna a la vista.
    #[test]
    fn si_dice_dos_se_quitan_las_dos() {
        for dicho in [
            "La del router es Pez-Azul-7731 y la otra Pez-Azul-7731",
            "la del router es Pez-Azul-7731 y la del trastero Luna_Verde_88",
        ] {
            let queda = apartar(dicho, false).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert_eq!(queda.matches(TAPADA).count(), 2, "{dicho} → {queda}");
        }
    }

    /// Archivos, títulos, modelos, versiones, aparatos y nombres, también al lado de una cuenta.
    #[test]
    fn lo_que_se_llama_asi_no_se_tapa() {
        for dicho in [
            "el archivo es Notas_Viaje_21.pdf",
            "netflix es de 2007",
            "netflix is 1080p at most",
            "la serie de netflix es Dark_Water_21",
            "what's on netflix is Stranger-Things-4",
            "baja de netflix Stranger_Things_S04E01",
            "netflix: Stranger.Things.S04.1080p.WEB-DL.x265",
            "the model is Qwen3.6-35B-A3B",
            "openai es gpt-5.1-codex",
            "chatgpt is gpt-4o-mini",
            "la versión es v2.1.3-beta4",
            "plex is 1.41.2-Beta3",
            "la red del wifi es MOVISTAR_1A2B",
            "mi usuario de trakt es Marta_Fox_21",
            "mi correo es marta21@correo.example",
            "the folder is Summer_Trip_24",
            "el router es TL-WR841N",
            "el juego es Half_Life_22",
            "busca Marmalade_Fox_21",
            "la que quiero es 18th-Century",
            "ponme Apollo-13",
            "google es https://google.com/search?q=A1b2C3d4",
            "it is Blade_Runner_2049",
            "uso spotify desde 2015",
            "文件是Notas_Viaje_21",
            "搜索 Marmalade_Fox_21",
            "xbox: Forza Horizon 5",
            "wrong window, I meant for you to find Apollo 13",
        ] {
            assert_eq!(apartar(dicho, false), None, "{dicho}");
        }
    }

    /// `UNDALOAD_TITULOS` es una lista, uno por línea: cuántos se tapan dichos de seis maneras.
    #[test]
    #[ignore = "lee una lista de fuera"]
    fn cuantos_titulos_se_tapan() {
        let lista = std::env::var("UNDALOAD_TITULOS").expect("la lista");
        let lista = std::fs::read_to_string(lista).expect("leerla");
        for (delante, detras) in [
            ("", ""),
            ("busca ", " en 1080p"),
            ("la que quiero es ", ", ¿la tienes?"),
            ("the one I want is ", ""),
            ("vi en netflix ", " y me gustó"),
            ("netflix: ", ""),
        ] {
            let de_antes = |t: &str| {
                let palabras = super::super::sueltas(t);
                let mut hay = Vec::new();
                super::buscar(t, &palabras, &mut hay);
                hay.iter()
                    .map(|(d, h)| t[*d..*h].to_owned())
                    .collect::<Vec<_>>()
            };
            let (mut son, mut caen) = (0, Vec::new());
            for titulo in lista.lines().filter(|l| !l.trim().is_empty()) {
                son += 1;
                caen.extend(de_antes(&format!("{delante}{titulo}{detras}")));
            }
            println!(
                "«{delante}…{detras}»: {} de {son} {:?}",
                caen.len(),
                &caen[..caen.len().min(40)]
            );
        }
    }
}

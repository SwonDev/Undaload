//! Lo que se pide sin dar un título: «la peli del payaso que vive en las alcantarillas», «un programa para grabar la pantalla»,
//! «algo de jazz tranquilito para trabajar». Buscar esas palabras no encuentra nada: primero se convierte en títulos, con lo que el
//! modelo sabe, y luego se comprueba cuáles existen.
//!
//! Aquí se mira si la frase puede ser de esas, sin modelo, y se le pregunta una sola vez, con una lista corta y cerrada. Si resulta
//! que sí nombraba algo, sigue su camino como si no se hubiera mirado.

use std::time::Duration;

use serde_json::{Value, json};

use crate::acciones::presentable;
use crate::assistant::{Assistant, Category, strip_accents};
use crate::client::{ChatError, Message, Plantilla, Tope};
use crate::consejo::{self, Consejo, Idea, Pedido};

/// Seis títulos con quién los hizo caben de sobra.
const TOPE: Tope = Tope {
    max_tokens: 420,
    temperature: 0.0,
    chat_template_kwargs: Plantilla {
        enable_thinking: false,
    },
};
/// Una petición más larga cuenta otra cosa.
const PALABRAS: usize = 45;

/// Con dos preguntas distintas acierta más que con una para todo, y la frase del principio no es adorno: contestando como quien
/// habla reconoce obras que, rellenando campos, confunde. No se enseña.
const CUAL: &str = r#"Someone describes a very famous movie, series, book, song, album, game or program but cannot remember its name. Tell them which one it is. Answer ONLY with this JSON and nothing after it:
{"answer": "a natural sentence in the language they write in, repeating what they describe and naming it", "category": "movies | tv | anime | books | music | games | software", "original": "its original title", "title": "its title in the language they write in, or the original one if you are not sure", "by": "who directs, writes or performs it, or null", "year": year or null, "also": ["up to two other works it could be, if in doubt"]}
Only works that exist. If you do not recognise it, "title": null."#;

const ALGUNAS: &str = r#"Someone writes to a Mac app that finds and downloads movies, series, music, books, games and programs. They want something but do not name it. Suggest what to get. Answer ONLY with this JSON and nothing after it:
{"wants": "what they want, in English, in a few words", "category": "movies | tv | anime | books | music | games | software", "is": "some | title | other", "language": "code of the language they want it in, only if they say so, or null", "ideas": [{"original": "its original title", "title": "its title in the language they write in, or the original one if you are not sure", "by": "who directs, writes, performs or makes it, or null", "year": year or null}]}
"is":
- "some": any that fits is fine: something of a kind, for a moment, like something else, or a program that does something. "ideas": six different ones, best first.
- "title": they already name one work, program, artist or author. "ideas": [].
- "other": nothing to download: small talk, or about this app itself. "ideas": [].
Only things that exist and that you know well, famous if possible, never the same one twice. Books, movies and series: well loved ones that really fit. Music: real albums by known artists, with who performs them; never single songs, playlists or generic names. Programs and games: they must run on macOS and be free of charge, open source if possible; never paid ones, trials, web pages, or Windows, phone or console ones. If you are not sure about who or when, null."#;

/// De qué manera no lo nombra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duda {
    /// Cuenta cómo es una que existe: quiere saber cuál.
    Cual,
    /// Le vale cualquiera que encaje.
    Alguna,
}

/// Lo que ha entendido.
#[derive(Clone, Debug, PartialEq)]
pub enum Entendido {
    /// Títulos, por comprobar.
    Titulos(Consejo),
    /// Nombraba algo, o no iba de esto.
    NoEsDeEsto,
}

/// La frase en llano y entre espacios, con lo que no es letra ni cifra hecho espacio. «Q» es «que», y «pa», «para».
fn llana(dicho: &str) -> String {
    let t = strip_accents(&dicho.to_lowercase());
    let sueltas = t.split(|c: char| !c.is_alphanumeric());
    let entera = |p| match p {
        "q" | "k" => "que",
        "pa" => "para",
        otra => otra,
    };
    let juntas: Vec<&str> = sueltas.filter(|p| !p.is_empty()).map(entera).collect();
    format!(" {} ", juntas.join(" "))
}

/// Pregunta cómo se llama algo, o lo describe.
const CUAL_ES: &[&str] = &[
    " como se llama ",
    " como se llamaba ",
    " no me acuerdo ",
    " no recuerdo ",
    " no me sale ",
    " como era ",
    " que peli ",
    " que pelicula ",
    " que serie ",
    " que libro ",
    " que novela ",
    " que cancion ",
    " que disco ",
    " que juego ",
    " que programa ",
    " cual es la ",
    " cual es el ",
    " cual era ",
    " what s the ",
    " whats the ",
    " what is the ",
    " what was the ",
    " what was that ",
    " whats that ",
    " what s that ",
    " what movie ",
    " what film ",
    " what show ",
    " what song ",
    " what book ",
    " what game ",
    " which movie ",
    " which film ",
    " which show ",
    " which song ",
    " which book ",
    " which game ",
    " can t remember ",
    " don t remember ",
    " forgot the name ",
    "叫什么",
    "什么名字",
    "是哪部",
    "是哪首",
    "是哪本",
    "哪部电影",
    "哪首歌",
    "哪本书",
    "那部",
    "那首",
    "那本",
    "那个游戏",
    "想不起",
    "忘了名字",
];

/// Quiere algo, sin decir cuál.
const ALGO: &[&str] = &[
    " algo para ",
    " algo de ",
    " algo que ",
    " algo con ",
    " algo asi ",
    " algo parecido ",
    " musica para ",
    " musica de ",
    " musica que ",
    " recomiend",
    " recomendar",
    " aconseja",
    " no se que ver ",
    " no se que leer ",
    " no se que poner",
    " no se que escuchar ",
    " que puedo ver ",
    " que puedo leer ",
    " que puedo escuchar ",
    " que veo ",
    " que leo ",
    " a que juego ",
    " a que puedo jugar ",
    " con que puedo ",
    " con que programa ",
    " something to ",
    " something for ",
    " something like ",
    " something with ",
    " some music ",
    " music for ",
    " music to ",
    " recommend",
    " suggest",
    " what should i ",
    " what can i watch ",
    " what can i read ",
    " what can i play ",
    " what can i listen ",
    "推荐",
    "适合",
    "有什么",
    "来点",
    "来一",
    "想看点",
    "想看个",
    "想听点",
    "想玩点",
    "想玩个",
    "想找个",
    "想找一",
    "类似",
    "可以用来",
    "用来",
];

/// Las clases de cosas, contadas: «un programa», «una peli».
const CLASES: &[&str] = &[
    "programa",
    "programas",
    "programita",
    "app",
    "apps",
    "aplicacion",
    "aplicaciones",
    "herramienta",
    "juego",
    "juegos",
    "jueguecito",
    "peli",
    "pelis",
    "pelicula",
    "peliculas",
    "serie",
    "series",
    "documental",
    "comedia",
    "libro",
    "libros",
    "novela",
    "novelas",
    "comic",
    "comics",
    "disco",
    "discos",
    "cancion",
    "canciones",
    "program",
    "programs",
    "tool",
    "software",
    "game",
    "games",
    "movie",
    "movies",
    "film",
    "films",
    "show",
    "shows",
    "documentary",
    "comedy",
    "book",
    "books",
    "novel",
    "novels",
    "album",
    "albums",
    "song",
    "songs",
];
/// Lo que va delante cuando vale cualquiera.
const CUALQUIERA: &[&str] = &[
    "un", "una", "unos", "unas", "algun", "alguna", "algunos", "algunas", "otro", "otra", "a",
    "an", "any", "some", "good", "buen", "buena", "buenos", "buenas",
];
/// Lo que va delante cuando se habla de una en concreto.
const ESA: &[&str] = &["la", "el", "esa", "ese", "aquella", "aquel", "that", "the"];
/// Y lo que va detrás cuando se cuenta cómo es, en vez de decir cómo se llama.
const COMO_ES: &[&str] = &[
    "que", "donde", "en", "del", "esa", "ese", "aquella", "aquel", "where", "with", "about",
    "that", "in", "who", "whose", "sobre", "cuando", "con",
];
/// Las mismas clases en chino, detrás de «una».
const UNA_EN_CHINO: &[&str] = &[
    "一部", "一本", "一款", "一首", "一张", "一个", "一些", "几部", "几本", "几款", "几首",
];
const CLASES_EN_CHINO: &[&str] = &[
    "电影",
    "片",
    "电视剧",
    "剧",
    "书",
    "小说",
    "漫画",
    "游戏",
    "音乐",
    "歌",
    "专辑",
    "软件",
    "应用",
    "程序",
    "工具",
];

/// ¿Cuenta lo que quiere en vez de nombrarlo? Solo es para saber si vale la pena preguntarlo: que sea verdad lo dice después el
/// modelo.
#[must_use]
pub fn duda(dicho: &str) -> Option<Duda> {
    // Entre comillas va un título, y una dirección no describe nada.
    if dicho.contains(['«', '"', '“', '《', '「']) || dicho.contains("://") {
        return None;
    }
    let llano = llana(dicho);
    let palabras: Vec<&str> = llano.split_whitespace().collect();
    if palabras.len() > PALABRAS {
        return None;
    }
    // «Something funny to watch», «algo bonito para leer».
    let algo = palabras.iter().enumerate().any(|(n, p)| {
        ["algo", "something", "anything"].contains(p)
            && palabras[n + 1..]
                .iter()
                .take(2)
                .any(|c| ["para", "que", "to", "for", "like", "with"].contains(c))
    });
    let en_chino = UNA_EN_CHINO.iter().any(|u| llano.contains(u))
        && CLASES_EN_CHINO.iter().any(|c| llano.contains(c));
    let cualquiera = palabras.iter().enumerate().any(|(n, p)| {
        // «Una buena peli», «some good movies».
        CUALQUIERA.contains(p)
            && palabras[n + 1..].iter().take(2).any(|c| CLASES.contains(c))
            && palabras.len() > 2
    });
    let esa = palabras
        .windows(3)
        .any(|v| ESA.contains(&v[0]) && CLASES.contains(&v[1]) && COMO_ES.contains(&v[2]));
    if esa || CUAL_ES.iter().any(|p| llano.contains(p)) {
        Some(Duda::Cual)
    } else {
        let alguna = algo || en_chino || cualquiera || ALGO.iter().any(|p| llano.contains(p));
        alguna.then_some(Duda::Alguna)
    }
}

/// El primer objeto del texto. Si se cortó a medias, nada: se mira lo que haya llegado entero.
fn objeto(texto: &str) -> Option<Value> {
    let desde = texto.get(texto.find('{')?..)?;
    let mut lee = serde_json::Deserializer::from_str(desde).into_iter::<Value>();
    lee.next()?.ok()
}

fn clase(v: Option<&str>) -> Option<Category> {
    v.and_then(Category::parse)
        .filter(|c| !matches!(c, Category::Adult | Category::AiModels | Category::Other))
}

fn con(clase: Category, dicho: &str, idioma: Option<String>, ideas: Vec<Idea>) -> Consejo {
    Consejo {
        ideas,
        ..Consejo::solo_pedido(Pedido {
            clase,
            sobre: presentable(dicho, 200).replace('\n', " "),
            idioma,
            en_ingles: Vec::new(),
        })
    }
}

/// Las letras de un nombre, para saber si dos son el mismo.
fn suyas(t: &str) -> String {
    llana(t).replace(' ', "")
}

/// De lo que quiere, contado en inglés, las palabras que lo distinguen: «a free app to record the screen» es «record screen».
fn lo_que_distingue(quiere: &str) -> Vec<String> {
    const SOBRAN: [&str; 34] = [
        "a",
        "an",
        "the",
        "to",
        "for",
        "of",
        "and",
        "or",
        "on",
        "in",
        "with",
        "my",
        "their",
        "from",
        "into",
        "that",
        "app",
        "apps",
        "application",
        "program",
        "programs",
        "software",
        "tool",
        "tools",
        "free",
        "mac",
        "macos",
        "computer",
        "something",
        "good",
        "simple",
        "easy",
        "is",
        "it",
    ];
    let llano = llana(quiere);
    let sueltas = llano.split_whitespace().filter(|p| !SOBRAN.contains(p));
    sueltas.take(3).map(str::to_owned).collect()
}

/// Lee cuál es. Nada si no se entiende; sin ideas, si no la reconoce.
fn leer_cual(texto: &str, dicho: &str) -> Option<Entendido> {
    let v = objeto(texto)?;
    let Some(clase) = clase(v["category"].as_str()) else {
        return Some(Entendido::NoEsDeEsto);
    };
    // Con la forma que lee [`consejo`]: así se limpia igual.
    let mut todas = vec![json!({
        "title": v["title"].as_str().or(v["original"].as_str()),
        "original": v["original"], "by": v["by"], "year": v["year"],
    })];
    let otras = v["also"].as_array().into_iter().flatten().take(2);
    todas.extend(otras.map(|o| json!({"title": o})));
    let ideas = consejo::leer_ideas(&json!({"ideas": todas}).to_string());
    // Sin la primera no hay respuesta: las otras son por si duda de ella.
    let ideas = if v["title"].is_null() && v["original"].is_null() {
        Vec::new()
    } else {
        ideas
    };
    Some(Entendido::Titulos(con(clase, dicho, None, ideas)))
}

/// Lee cuáles valen. Nada si no se entiende.
fn leer_algunas(texto: &str, dicho: &str, fuera: &[String]) -> Option<Entendido> {
    // Cortada a medias valen las que llegaron enteras.
    let entera = objeto(texto);
    let campo = |cual: &str| -> Option<String> {
        if let Some(v) = &entera {
            return v[cual].as_str().map(str::to_owned);
        }
        let detras = texto.split_once(&format!("\"{cual}\""))?.1;
        detras.split('"').nth(1).map(str::to_owned)
    };
    if ["title", "other"].contains(&campo("is")?.as_str()) {
        return Some(Entendido::NoEsDeEsto);
    }
    let Some(clase) = clase(campo("category").as_deref()) else {
        return Some(Entendido::NoEsDeEsto);
    };
    let mut ideas = match &entera {
        Some(v) => consejo::leer_ideas(&v.to_string()),
        None => consejo::leer_ideas(texto),
    };
    // «Algo para recordar» es una película: la nombraba.
    if ideas
        .first()
        .is_some_and(|i| suyas(&i.titulo) == suyas(dicho))
    {
        return Some(Entendido::NoEsDeEsto);
    }
    ideas.retain(|i| !fuera.iter().any(|f| suyas(f) == suyas(&i.titulo)));
    ideas.truncate(6);
    let quiere = campo("wants").unwrap_or_default();
    let idioma = campo("language").and_then(|i| crate::assistant::idioma_conocido(&i));
    let mut consejo = con(clase, dicho, idioma, ideas);
    consejo.pedido.en_ingles = lo_que_distingue(&quiere);
    Some(Entendido::Titulos(consejo))
}

impl Assistant {
    /// Qué títulos son los de esa descripción o los que sirven para eso. `fuera`, los que ya se le han enseñado.
    ///
    /// # Errors
    /// Si el modelo falla, no llega a tiempo o contesta algo que no se entiende.
    pub async fn entender(
        &self,
        dicho: &str,
        duda: Duda,
        fuera: &[String],
    ) -> Result<Entendido, ChatError> {
        let mut pide = dicho.to_owned();
        if !fuera.is_empty() {
            pide.push_str(&format!(
                "\n(They have already seen these and want others: {}.)",
                fuera.join("; ")
            ));
        }
        let sistema = match duda {
            Duda::Cual => CUAL,
            Duda::Alguna => ALGUNAS,
        };
        let mensajes = vec![Message::system(sistema), Message::user(pide)];
        let texto = self.contesta(mensajes, TOPE).await?;
        match duda {
            Duda::Cual => leer_cual(&texto, dicho),
            Duda::Alguna => leer_algunas(&texto, dicho, fuera),
        }
        .ok_or(ChatError::Tarde)
    }
}

/// Lo que se espera para proponer un título sin que nadie lo haya pedido.
const DE_PASO: Duration = Duration::from_secs(3);
/// Y cuando no ha salido nada: no hay otra cosa que mirar.
const SIN_NADA: Duration = Duration::from_secs(8);
/// Títulos que se proponen de paso.
const PROPUESTOS: usize = 2;

/// Qué título puede ser lo que se ha escrito en Buscar, y de qué clase. Nada si ya es un título, si el modelo no lo sabe o si tarda.
/// Nadie lo espera, así que lo que falle se calla.
pub async fn que_sera(asistente: &Assistant, escrito: &str) -> Vec<(Category, Idea)> {
    match duda(escrito) {
        Some(duda) => proponer(asistente, escrito, duda, DE_PASO).await,
        None => Vec::new(),
    }
}

/// Lo mismo cuando buscarlo no ha dado nada: «la del conejo gordo de blender» no parece una descripción, y lo es.
pub async fn que_sera_sin_nada(asistente: &Assistant, escrito: &str) -> Vec<(Category, Idea)> {
    let duda = duda(escrito).unwrap_or(Duda::Cual);
    proponer(asistente, escrito, duda, SIN_NADA).await
}

async fn proponer(
    asistente: &Assistant,
    escrito: &str,
    duda: Duda,
    plazo: Duration,
) -> Vec<(Category, Idea)> {
    let pide = asistente.entender(escrito, duda, &[]);
    match tokio::time::timeout(plazo, pide).await {
        Ok(Ok(Entendido::Titulos(c))) => {
            let clase = c.pedido.clase;
            let suyas = c.ideas.into_iter().take(PROPUESTOS);
            suyas.map(|i| (clase, i)).collect()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::AssistantConfig;

    #[tokio::test]
    async fn lo_que_ya_es_un_titulo_no_se_le_pregunta_a_nadie() {
        // Nadie escucha ahí: si preguntara, tardaría o fallaría, y aun así no propone nada.
        let sin_nadie = Assistant::new(AssistantConfig {
            chat_url: "http://127.0.0.1:9/v1".to_owned(),
            ..AssistantConfig::default()
        });
        assert!(que_sera(&sin_nadie, "One Punch Man").await.is_empty());
        assert!(
            que_sera(&sin_nadie, "the movie where the boat sinks")
                .await
                .is_empty()
        );
    }

    #[test]
    fn se_nota_que_describe_o_que_le_vale_cualquiera() {
        for si in [
            "como se llama la peli del payaso q vive en las alcantarillas",
            "necesito un programa pa grabar la pantalla del mac",
            "ponme algo de jazz tranquilito pa trabajar",
            "la serie esa donde un profesor de química fabrica droga",
            "busca la peli del barco que se hunde",
            "esa pelicula de los sueños dentro de sueños, no me sale el nombre",
            "q cancion es la que dice we will we will",
            "what's that movie where they enter dreams",
            "I need an app to edit photos",
            "something to read on the beach",
            "something funny to watch with my parents",
            "推荐一款恐怖游戏",
            "那部讲梦境的电影叫什么",
            "有什么适合跑步听的音乐",
        ] {
            assert!(duda(si).is_some(), "{si}");
        }
    }

    #[test]
    fn lo_que_se_nombra_no_se_para_a_pensarlo() {
        for no in [
            "Busca Nosferatu",
            "descárgame las temporadas de One Punch Man",
            "Marea Baja 1931",
            "stardew valley",
            "instala VLC",
            "busca «Algo para recordar»",
            "páralo",
            "¿dónde está?",
            "descarga la segunda",
            "bájame el Quijote en epub",
            "搜索 大都会",
            "https://ejemplo.org/una-peli-que-dura",
        ] {
            assert_eq!(duda(no), None, "{no}");
        }
    }

    #[test]
    fn se_distingue_la_que_busca_de_la_que_le_valga() {
        for cual in [
            "la peli esa del payaso que vive en las alcantarillas",
            "what was that film with the shark",
            "那本讲小王子的书叫什么",
        ] {
            assert_eq!(duda(cual), Some(Duda::Cual), "{cual}");
        }
        for alguna in [
            "una peli de miedo",
            "a good book about whales",
            "来点轻松的音乐",
        ] {
            assert_eq!(duda(alguna), Some(Duda::Alguna), "{alguna}");
        }
    }

    #[test]
    fn se_lee_cual_es_y_las_otras_que_podrian_ser() {
        // Detrás a veces sigue hablando.
        let dice = r#"{"answer": "The clown who lives in the sewers is in It.", "category": "movies", "original": "It", "title": "It (Eso)", "by": "Andy Muschietti", "year": 2017, "also": ["The Clown", "It", "Otra más"]} Wait"#;
        let Some(Entendido::Titulos(c)) = leer_cual(dice, "la del payaso") else {
            panic!("no se lee");
        };
        let titulos: Vec<&str> = c.ideas.iter().map(|i| i.titulo.as_str()).collect();
        assert_eq!(titulos, ["It (Eso)", "The Clown", "It"]);
        assert_eq!(c.ideas[0].original.as_deref(), Some("It"));
        // No la reconoce: no se contesta con las otras.
        let nada = r#"{"answer": "I don't know", "category": "movies", "original": null, "title": null, "also": ["X"]}"#;
        let Some(Entendido::Titulos(c)) = leer_cual(nada, "x") else {
            panic!("no se lee");
        };
        assert!(c.ideas.is_empty());
        assert_eq!(leer_cual("{{{", "x"), None);
    }

    #[test]
    fn se_leen_las_que_valen() {
        let algunas = r#"Claro: {"wants":"a free program to record the screen","is":"some","category":"software","language":null,"ideas":[{"title":"OBS Studio","by":null},{"title":"Kap"},{"title":"kap"}]}"#;
        let Some(Entendido::Titulos(c)) =
            leer_algunas(algunas, "grabar la pantalla", &["OBS Studio".into()])
        else {
            panic!("no se lee");
        };
        let titulos: Vec<&str> = c.ideas.iter().map(|i| i.titulo.as_str()).collect();
        assert_eq!(titulos, ["Kap"], "ni repetidos ni los ya vistos");
        assert_eq!(c.pedido.en_ingles, ["record", "screen"]);
    }

    #[test]
    fn lo_que_no_es_de_esto_sigue_su_camino_y_lo_ilegible_no_se_inventa() {
        for t in [
            r#"{"is":"title","category":"movies","ideas":[]}"#,
            r#"{"is":"other","ideas":[]}"#,
            r#"{"is":"some","category":"adult","ideas":[{"title":"X"}]}"#,
            r#"{"is":"some","category":"movies","ideas":[{"title":"Algo para recordar"}]}"#,
        ] {
            let lee = leer_algunas(t, "algo para recordar", &[]);
            assert_eq!(lee, Some(Entendido::NoEsDeEsto), "{t}");
        }
        for t in ["", "no sé", "{{{", r#"{"ideas":[{"title":"X"}]}"#] {
            assert_eq!(leer_algunas(t, "algo", &[]), None, "{t}");
        }
        // Se cortó a mitad de la segunda.
        let corta = r#"{"is":"some","category":"books","language":null,"ideas":[{"title":"Drácula","by":"Bram Stoker"},{"title":"Fran"#;
        let Some(Entendido::Titulos(c)) = leer_algunas(corta, "de miedo", &[]) else {
            panic!("vale la primera");
        };
        assert_eq!(c.ideas.len(), 1);
    }
}

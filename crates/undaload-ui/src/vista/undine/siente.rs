//! Qué siente con lo que se le pide. Mandan las obras muy conocidas; después, de qué va; y al final, qué clase de cosa
//! es: «un juego de miedo» le da miedo. Las palabras están en `datos/undine.txt`; lo que no salga ahí se le pregunta
//! al léxico de las portadas, que sabe de qué habla un título.

use std::collections::HashMap;
use std::sync::LazyLock;

use undaload_estampas::{Certeza, Clase, Obra, entender};
use undaload_sources::Category;

use super::emocion::Emocion;
use super::letras::es_ideograma;
use crate::formato::llano;

/// Palabras de la frase más larga del diccionario.
const LARGA: usize = 7;
/// Letras de la frase más larga en chino, que no se parte en palabras.
const LARGA_EN_CHINO: usize = 12;
/// Lo que se mira de un texto en chino sin espacios: una petición es más corta.
const TOPE_EN_CHINO: usize = 200;

/// Cuánto manda una frase: una obra, más que un tema; un tema, más que un estilo; y un estilo, más que una clase de cosa.
type Peso = u8;
const OBRA: Peso = 4;
const TEMA: Peso = 3;
const ESTILO: Peso = 2;
const CLASE: Peso = 1;

static FRASES: LazyLock<HashMap<String, (Emocion, Peso)>> = LazyLock::new(|| {
    let mut frases = HashMap::new();
    for linea in include_str!("../../../datos/undine.txt").lines() {
        let Some((de, resto)) = linea.split_once(':') else {
            continue;
        };
        let Some(emocion) = Emocion::TODAS.into_iter().find(|e| e.nombre() == de) else {
            continue;
        };
        let (temas, obras) = resto.split_once('|').unwrap_or((resto, ""));
        let de_que = match emocion {
            Emocion::Cine
            | Emocion::Juego
            | Emocion::Lectura
            | Emocion::Musica
            | Emocion::Lista
            | Emocion::Arte
            | Emocion::Asombro => CLASE,
            Emocion::Anime
            | Emocion::Estudio
            | Emocion::Rock
            | Emocion::Orquesta
            | Emocion::Canto
            | Emocion::Baile => ESTILO,
            _ => TEMA,
        };
        for (lista, peso) in [(temas, de_que), (obras, OBRA)] {
            for frase in lista.split(',') {
                let frase = palabras(frase).join(" ");
                if !frase.is_empty() {
                    frases.entry(frase).or_insert((emocion, peso));
                }
            }
        }
    }
    frases
});

fn palabras(texto: &str) -> Vec<String> {
    llano(texto)
        .replace('ñ', "n")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Lo que ocupa una frase, para que mande la más larga: una palabra cuenta como dos letras chinas.
fn largo(frase: &str) -> usize {
    let mut dentro = false;
    frase
        .chars()
        .map(|c| {
            let otra = c != ' ' && !es_ideograma(c);
            let empieza = otra && !dentro;
            dentro = otra;
            usize::from(es_ideograma(c)) + 2 * usize::from(empieza)
        })
        .sum()
}

/// Títulos que en inglés también son palabras de todos los días: «the app is frozen» no habla de «Frozen».
const CORRIENTES: [&str; 35] = [
    "alien",
    "bolt",
    "brave",
    "cars",
    "chef",
    "community",
    "cosmos",
    "doom",
    "drive",
    "flow",
    "foundation",
    "friends",
    "frozen",
    "ghost",
    "gravity",
    "hook",
    "journey",
    "lost",
    "one piece",
    "outlast",
    "perfect storm",
    "portal",
    "reign",
    "rush",
    "scream",
    "seven",
    "sing",
    "smile",
    "steep",
    "stray",
    "tails",
    "the boys",
    "the office",
    "the thing",
    "wicked",
];

/// Palabras que solo salen en una frase en inglés.
const EN_INGLES: [&str; 22] = [
    "and", "are", "can", "for", "from", "how", "i", "in", "is", "it", "my", "of", "on", "that",
    "the", "this", "to", "what", "where", "why", "with", "you",
];

/// Lo que se dice en inglés alrededor de un título.
const PIDE_EN_INGLES: [&str; 22] = [
    "a", "download", "film", "find", "for", "get", "i", "in", "me", "movie", "of", "on", "play",
    "please", "search", "series", "show", "the", "to", "tonight", "want", "watch",
];

/// Si, quitado ese título, solo queda la manera de pedirlo.
fn solo_pide(todas: &[String], titulo: &str) -> bool {
    let suyas: Vec<&str> = titulo.split(' ').collect();
    todas.iter().map(String::as_str).all(|p| {
        suyas.contains(&p)
            || PIDE_EN_INGLES.contains(&p)
            || RELLENO.contains(&p)
            || p.chars().all(|c| c.is_ascii_digit())
    })
}

/// Lo que se dice alrededor de lo que se pide.
const RELLENO: [&str; 29] = [
    "quiero",
    "ver",
    "busca",
    "buscame",
    "dame",
    "ponme",
    "bajame",
    "descarga",
    "descargame",
    "la",
    "el",
    "una",
    "un",
    "de",
    "en",
    "pelicula",
    "peli",
    "serie",
    "libro",
    "juego",
    "disco",
    "espanol",
    "castellano",
    "por",
    "favor",
    "me",
    "the",
    "movie",
    "film",
];

/// Si le hablan a ella, y nada más: un saludo, las gracias, un piropo.
pub fn le_hablan(texto: &str) -> Option<Emocion> {
    let dicho = palabras(texto).join(" ");
    let sola = |frase: &str| {
        dicho == frase
            || dicho
                .strip_prefix(frase)
                .is_some_and(|resto| resto.trim() == "undine")
            || dicho.strip_prefix("undine ") == Some(frase)
    };
    super::dichos::LE_HABLAN
        .into_iter()
        .find(|(frases, _)| frases.iter().any(|f| sola(f)))
        .map(|(_, e)| e)
}

/// Lo que siente con ese texto, si le dice algo.
pub fn de_texto(texto: &str) -> Option<Emocion> {
    if let Some(e) = le_hablan(texto) {
        return Some(e);
    }
    // Con lo que la app no enseña no hay ni una mueca.
    if undaload_sources::veto::vetado(texto, undaload_sources::veto::Donde::Corriente) {
        return None;
    }
    let todas = palabras(texto);
    // «It» o «Up» solo son películas si no se ha dicho nada más.
    let pocas = todas
        .iter()
        .filter(|p| !RELLENO.contains(&p.as_str()))
        .count()
        <= 1;
    let en_ingles = todas.iter().any(|p| EN_INGLES.contains(&p.as_str()));
    let mut mejor: Option<(Peso, usize, Emocion)> = None;
    let mut era_corriente = false;
    let mut prueba = |frase: &str| {
        let Some(&(emocion, peso)) = FRASES.get(frase) else {
            return;
        };
        let corto = frase.len() < 5 && !pocas;
        let corriente = en_ingles && CORRIENTES.contains(&frase) && !solo_pide(&todas, frase);
        if peso == OBRA && (corto || corriente) {
            era_corriente |= corriente;
            return;
        }
        let largo = largo(frase);
        if mejor.is_none_or(|(p, l, _)| (peso, largo) > (p, l)) {
            mejor = Some((peso, largo, emocion));
        }
    };
    for i in 0..todas.len() {
        for n in (1..=LARGA.min(todas.len() - i)).rev() {
            prueba(&todas[i..i + n].join(" "));
        }
    }
    // El chino va seguido: lo que se busca puede empezar y acabar en cualquier letra.
    for junta in todas.iter().filter(|p| p.chars().any(es_ideograma)) {
        let letras: Vec<char> = junta.chars().take(TOPE_EN_CHINO).collect();
        for i in 0..letras.len() {
            for n in (2..=LARGA_EN_CHINO.min(letras.len() - i)).rev() {
                prueba(&letras[i..i + n].iter().collect::<String>());
            }
        }
    }
    // Si no hablaba de esa obra, tampoco vale el dibujo de su portada: «frozen» allí es un copo de nieve.
    match mejor {
        Some((.., e)) => Some(e),
        None if era_corriente => None,
        None => de_su_escena(texto),
    }
}

/// Por lo que saldría en su portada.
fn de_su_escena(titulo: &str) -> Option<Emocion> {
    let e = entender(&Obra {
        titulo,
        clase: Clase::Otro,
        genero: None,
        autor: None,
        variacion: 0,
        ambiente: false,
    });
    if e.certeza < Certeza::Autor {
        return None;
    }
    Some(match e.escena.sujeto.as_str() {
        "calabaza" | "bruja" => Emocion::Brujas,
        "pirata" | "pirata_barco" => Emocion::Pirata,
        "heroe" => Emocion::Heroina,
        "robot" | "modelo" | "cerebro" => Emocion::Robot,
        "matraz" | "atomo" | "adn" | "microscopio" => Emocion::Ciencia,
        "coche" | "moto" | "bolido" => Emocion::Motor,
        "samurai" | "katana" | "ninja" => Emocion::Anime,
        "romano" => Emocion::Historia,
        "guitarra" | "bateria" => Emocion::Rock,
        "violin" | "partitura" | "arpa" => Emocion::Orquesta,
        "cantante" | "microfono" => Emocion::Canto,
        "dragon" => Emocion::Dragones,
        "castillo" => Emocion::Guardia,
        "pluma" | "carta" | "pergamino" => Emocion::Poesia,
        "isla_palmera" => Emocion::Verano,
        "copo" => Emocion::Frio,
        "leon" | "tigre" | "elefante" | "caballo" | "oso" => Emocion::Animales,
        "dinosaurio" => Emocion::Dinosaurio,
        "montana" | "aguila" => Emocion::Naturaleza,
        "casona" | "calavera" | "fantasma" | "vampiro" | "zombi" | "tumba" | "ataud"
        | "murcielago" | "mano_tumba" | "momia" | "monstruo" | "diablo" | "parca" | "arana"
        | "cuervo" | "muneco" | "hacha" => Emocion::Miedo,
        "payaso" | "mascara" | "marioneta" | "platano" | "pato" | "cerdo" => Emocion::Risa,
        "ordenador" | "programa" | "engranajes" | "engranaje" | "movil" | "portatil"
        | "bombilla" => Emocion::Lista,
        "corazon" | "beso" | "pareja" | "rosa" | "anillo" | "vestido" => Emocion::Amor,
        "espada" | "espadas" | "revolver" | "soldado" | "puno" | "bomba" | "tanque"
        | "luchador" | "boxeador" | "dinamita" | "mira" => Emocion::Accion,
        "nave" | "planeta" | "alien" | "galaxia" | "estrella" | "estrellas" | "luna" | "ovni"
        | "astronauta" | "cohete" | "cometa" | "meteoro" | "eclipse" | "telescopio"
        | "globo_terraqueo" => Emocion::Espacio,
        "piano" | "notas" | "musica" | "dj" | "auriculares" | "casete" | "disco" | "altavoz"
        | "trompeta" | "saxofon" | "tambor" | "flauta" | "acordeon" | "campana" => Emocion::Musica,
        "mando" | "recreativa" | "dados" | "naipes" | "ajedrez" | "cartucho" | "piezas"
        | "laberinto" => Emocion::Juego,
        "libro" | "maquina_escribir" | "pila" | "periodico" => Emocion::Lectura,
        "varita" | "mago" | "unicornio" | "bola_cristal" | "lampara_magica" => Emocion::Magia,
        "lupa" | "detective" | "espia" | "encapuchado" | "silueta_tiza" | "antifaz" | "esposas"
        | "llave" => Emocion::Misterio,
        "cubiertos" | "olla" | "cofia" | "cocinero" | "pizza" | "hamburguesa" | "tarta" | "pan"
        | "helado" => Emocion::Cocina,
        "ola" | "barco" | "submarino" | "pez" | "sirena" | "tiburon" | "ballena" | "delfin"
        | "pulpo" | "ancla" | "timon" | "buzo" | "surfista" | "faro" | "tortuga" => Emocion::Mar,
        "corazon_roto" | "cruz" | "barrotes" | "silla_ruedas" => Emocion::Drama,
        "nina" | "nino" | "bebe" | "globo" | "peonza" | "noria" | "carpa" => Emocion::Infancia,
        "balon" | "baloncesto" | "tenis" | "trofeo" | "medalla" | "estadio" | "corredor"
        | "bici" | "beisbol" => Emocion::Deporte,
        "arbol_navidad" | "trineo" => Emocion::Navidad,
        "vaquero" | "carreta" | "jinete" => Emocion::Oeste,
        "paleta" | "pincel" | "caballete" | "pintor" | "marco" => Emocion::Arte,
        "volcan" | "gigante" => Emocion::Asombro,
        _ => return None,
    })
}

/// Cuando lo que se pide no le dice nada, le queda qué clase de cosa es.
pub fn de_categoria(c: Category) -> Option<Emocion> {
    Some(match c {
        Category::Movies | Category::Tv => Emocion::Cine,
        Category::Anime => Emocion::Anime,
        Category::Games => Emocion::Juego,
        Category::Music => Emocion::Musica,
        Category::Libros => Emocion::Lectura,
        Category::Modelos | Category::Programas | Category::Android => Emocion::Lista,
        Category::Recursos => Emocion::Arte,
        Category::Adult => Emocion::Rubor,
        Category::Otros => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manda_la_obra_despues_el_tema_y_al_final_la_clase() {
        for (texto, emocion) in [
            ("Quiero ver una película de miedo", Emocion::Miedo),
            ("un juego de terror para mi Mac", Emocion::Miedo),
            ("El resplandor en español", Emocion::Miedo),
            ("comedias españolas de los 80", Emocion::Risa),
            ("Un programa para grabar la pantalla", Emocion::Lista),
            ("busca un libro de cocina", Emocion::Cocina),
            ("Matrix en español, menos de 8 GB", Emocion::Accion),
            // Lo primero que se le ofrece a quien estrena la app, y lo que propone ella.
            ("Una del Oeste muda, en buena calidad", Emocion::Oeste),
            ("A silent western, in good quality", Emocion::Oeste),
            ("Los últimos días de Pompeya", Emocion::Historia),
            ("The Last Days of Pompeii", Emocion::Historia),
            ("Películas de Georges Méliès", Emocion::Risa),
            ("Georges Méliès movies", Emocion::Risa),
            ("Viaje a la Luna, de Méliès", Emocion::Espacio),
            ("Cuentos de robots en audiolibro", Emocion::Robot),
            ("Robot stories on audiobook", Emocion::Robot),
            ("Seriales de aventuras de los de antes", Emocion::Heroina),
            ("Old-time adventure serials", Emocion::Heroina),
            ("20.000 leguas de viaje submarino", Emocion::Mar),
            ("canciones de amor", Emocion::Amor),
            ("la serie Frieren", Emocion::Magia),
            ("Canon in D", Emocion::Orquesta),
            ("una peli de piratas", Emocion::Pirata),
            ("The book Treasure Island", Emocion::Pirata),
            ("música relajante para dormir", Emocion::Calma),
            ("hola", Emocion::Saludo),
            ("¡Gracias, Undine!", Emocion::Gracias),
            ("Matilda", Emocion::Estudio),
            ("una serie de anime", Emocion::Anime),
            ("un anime de miedo", Emocion::Miedo),
            ("un curso de cocina", Emocion::Cocina),
            ("un juego para mi Mac", Emocion::Juego),
            ("It", Emocion::Miedo),
            ("la película Up", Emocion::Drama),
        ] {
            assert_eq!(de_texto(texto), Some(emocion), "{texto}");
        }
    }

    /// Lo mismo, pedido en los otros dos idiomas de la app.
    #[test]
    fn en_ingles_y_en_chino_tambien_pone_cara() {
        for (texto, emocion) in [
            ("Rain sounds", Emocion::Lluvia),
            ("Relaxing music", Emocion::Calma),
            ("recipes", Emocion::Cocina),
            ("The Odyssey", Emocion::Historia),
            ("The Jungle Book", Emocion::Animales),
            ("Something for the kids", Emocion::Infancia),
            ("Cat videos", Emocion::Animales),
            ("Travel guides", Emocion::Viaje),
            ("Swan Lake", Emocion::Orquesta),
            ("20,000 Leagues Under the Sea", Emocion::Mar),
            ("Pirate movies", Emocion::Pirata),
            ("A war movie", Emocion::Accion),
            ("a history book", Emocion::Historia),
            ("Play Frozen", Emocion::Frio),
            ("the movie Up", Emocion::Drama),
            ("a romantic comedy from the 40s", Emocion::Amor),
            ("I want to learn Spanish", Emocion::Estudio),
            ("a video game", Emocion::Juego),
            ("一部西部片", Emocion::Oeste),
            ("我想看一部海盗电影", Emocion::Pirata),
            ("唐诗三百首有声书", Emocion::Poesia),
            ("机器人故事有声书", Emocion::Robot),
            ("海底两万里", Emocion::Mar),
            ("给孩子看的", Emocion::Infancia),
            ("放松的音乐", Emocion::Calma),
            ("雨声", Emocion::Lluvia),
            ("我想学英语", Emocion::Estudio),
            ("下载一部电影", Emocion::Cine),
            ("录制屏幕的软件", Emocion::Lista),
            ("《三体》电子书", Emocion::Espacio),
            ("3D打印", Emocion::Obra),
        ] {
            assert_eq!(de_texto(texto), Some(emocion), "{texto}");
        }
    }

    /// Lo que se le dice a la app con palabras que también son títulos.
    #[test]
    fn una_palabra_corriente_en_ingles_no_es_un_titulo() {
        for texto in [
            "everything is frozen",
            "the app is frozen",
            "I lost my file",
            "the thing is that it stopped",
            "share this with my friends",
            "that is the size you want",
        ] {
            assert_eq!(de_texto(texto), None, "{texto}");
        }
        for texto in ["how much space do I have", "clear my download history"] {
            assert_eq!(de_texto(texto), Some(Emocion::Lista), "{texto}");
        }
        for (texto, emocion) in [
            ("quiero ver Frozen con mis hijos", Emocion::Frio),
            ("Download The Thing", Emocion::Miedo),
            ("Watch Friends", Emocion::Risa),
        ] {
            assert_eq!(de_texto(texto), Some(emocion), "{texto}");
        }
    }

    /// La de 1925 es de terror; el musical, que se llama igual, se canta.
    #[test]
    fn el_fantasma_de_1925_da_miedo_y_el_musical_se_canta() {
        for texto in [
            "Ponme El fantasma de la ópera, la de 1925",
            "El fantasma de la ópera (1925)",
            "el fantasma de la opera de 1925",
            "Ponme El fantasma de la ópera, la muda",
            "fantasma de la ópera 1925",
            "Play The Phantom of the Opera, the 1925 one",
            "The Phantom of the Opera (1925)",
            "the silent Phantom of the Opera",
            "1925年的歌剧魅影",
            "歌剧魅影 (1925)",
        ] {
            assert_eq!(de_texto(texto), Some(Emocion::Miedo), "{texto}");
        }
        for texto in [
            "El fantasma de la ópera",
            "Ponme El fantasma de la ópera",
            "el fantasma de la ópera, el musical",
        ] {
            assert_eq!(de_texto(texto), Some(Emocion::Canto), "{texto}");
        }
    }

    /// «A scary movie» es una de miedo; «Scary Movie», la comedia.
    #[test]
    fn una_de_miedo_en_ingles_no_es_la_comedia_que_se_llama_asi() {
        for texto in [
            "a scary movie",
            "Ask her for a scary movie.",
            "Play a really scary movie tonight",
            "I want something scary",
            "a scary film",
            "scary movies",
            "una peli de miedo",
            "Pídele una peli de miedo.",
            "一部恐怖片",
            "我想看一部恐怖片",
        ] {
            assert_eq!(de_texto(texto), Some(Emocion::Miedo), "{texto}");
        }
        for texto in [
            "Scary Movie",
            "Play Scary Movie",
            "Scary Movie 3",
            "scary movie (2000)",
            "Ponme Scary Movie",
            "a comedy",
            "una comedia",
            "一部喜剧",
            "我想看一部喜剧",
        ] {
            assert_eq!(de_texto(texto), Some(Emocion::Risa), "{texto}");
        }
    }

    #[test]
    fn un_titulo_corto_dentro_de_una_frase_no_es_el_titulo() {
        assert_eq!(de_texto("clean it and split it"), None);
        assert_eq!(de_texto("hola, qué tal"), None);
        assert_eq!(de_texto(""), None);
    }

    #[test]
    fn el_diccionario_se_lee_entero() {
        assert!(FRASES.len() > 1000, "{}", FRASES.len());
        assert!(FRASES.keys().all(|f| f.split(' ').count() <= LARGA));
        for f in FRASES.keys().filter(|f| f.chars().any(es_ideograma)) {
            let letras = f.chars().count();
            assert!((2..=LARGA_EN_CHINO).contains(&letras), "{f}");
        }
        for e in Emocion::TODAS {
            let suyas = FRASES.values().filter(|(otra, _)| *otra == e).count();
            let sin_palabras = matches!(
                e,
                Emocion::Rubor
                    | Emocion::Contenta
                    | Emocion::Mareo
                    | Emocion::Saludo
                    | Emocion::Gracias
                    | Emocion::Animo
                    | Emocion::Orgullo
                    | Emocion::Sorpresa
                    | Emocion::Curiosa
                    | Emocion::Enfado
                    | Emocion::Aburrida
                    | Emocion::Complice
            ) || e.es_de_un_suceso();
            assert_eq!(suyas == 0, sin_palabras, "{e:?}");
        }
    }
}

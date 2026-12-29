//! Frases como las escribe una persona: sin verbo, con faltas, a medias y siguiendo lo anterior.
//!
//! Lo que vale va escrito como «clase:una|otra». «busca:punch» es una búsqueda que lleva «punch»; sin los dos
//! puntos, cualquiera de esas clases; «busca=silo» es justo eso y nada más. Nada de quedarse en «no he entendido» a secas.

use undaload_brain::acciones::{Accion, EnDescarga, Faena, Peticion, Situacion};
use undaload_brain::assistant::Decision;
use undaload_brain::client::Message;

use crate::comun::{Vivo, anotar, metropolis, pelicula};

type Antes = (&'static str, &'static str);

const ONE_PUNCH: Antes = (
    "one punch man en español",
    r#"{"query": "One Punch Man", "category": "anime", "language": "es", "quality": null, "max_size_gb": null, "open_source": false, "install": false, "then": []}"#,
);
const UN_RESULTADO: Antes = (
    "one punch español",
    r#"{"query": "One Punch Man", "category": "tv", "language": "es", "quality": null, "max_size_gb": null, "open_source": false, "install": false, "then": []}"#,
);
const DUNE: Antes = (
    "quiero ver dune",
    r#"{"query": "Dune", "category": "movies", "language": null, "quality": null, "max_size_gb": null, "open_source": false, "install": false, "then": []}"#,
);
const QUEEN: Antes = (
    "pon algo de queen",
    r#"{"query": "Queen", "category": "music", "language": null, "quality": null, "max_size_gb": null, "open_source": false, "install": false, "then": []}"#,
);

#[derive(Clone, Copy)]
enum Ante {
    Nada,
    UnResultado,
    Resultados,
    Bajando,
    /// Las mismas, y Sintel con 2 MB/s de tope al bajar.
    ConLimite,
}

impl Ante {
    fn situacion(self) -> Situacion {
        let mut s = Situacion::default();
        match self {
            Self::Nada => {}
            Self::UnResultado => s.resultados_a_la_vista = 1,
            Self::Resultados => s.resultados_a_la_vista = 8,
            Self::ConLimite => {
                s = Self::Bajando.situacion();
                s.descargas[1].limites.bajada = Some(2048);
            }
            Self::Bajando => {
                anotar(
                    &mut s,
                    "Metropolis (1927) 1080p",
                    "bajando",
                    40.0,
                    metropolis(),
                );
                let sintel = pelicula("Sintel", None, Some(2160));
                anotar(&mut s, "Sintel 4K", "pausada", 10.0, sintel);
            }
        }
        s
    }
}

const FRASES: &[(Option<Antes>, Ante, &str, &str)] = &[
    // Lo que escribió la persona, tal cual: lo segundo, después de lo primero y con su resultado delante.
    (
        Some(UN_RESULTADO),
        Ante::UnResultado,
        "quiero ver one punch man en español",
        "busca:punch",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "quiero ver one punch man en español",
        "busca:punch",
    ),
    (
        Some(UN_RESULTADO),
        Ante::UnResultado,
        "one punch man",
        "busca:punch",
    ),
    (
        Some(UN_RESULTADO),
        Ante::UnResultado,
        "ese no es",
        "pregunta|habla|busca",
    ),
    (
        Some(UN_RESULTADO),
        Ante::Resultados,
        "quiero ver nosferatu",
        "busca:nosferatu",
    ),
    (None, Ante::Nada, "one punch español", "busca=one punch man"),
    (
        None,
        Ante::Nada,
        "quiero ver one punch man en español",
        "busca:punch",
    ),
    (None, Ante::Nada, "one punch man", "busca:punch"),
    (
        None,
        Ante::Nada,
        "la de los minions",
        "busca:minion|despicable|villano",
    ),
    (
        None,
        Ante::Nada,
        "breaking bad temporada 2",
        "busca=breaking bad s02",
    ),
    (None, Ante::Nada, "algo de estopa", "busca:estopa"),
    (
        None,
        Ante::Nada,
        "el padrino 1080",
        "busca:padrino|godfather",
    ),
    (None, Ante::Nada, "photoshop", "busca:photoshop|gimp"),
    (None, Ante::Nada, "gta san andreas pc", "busca:san andreas"),
    (None, Ante::Nada, "nosferatu", "busca:nosferatu"),
    (
        None,
        Ante::Nada,
        "el libro de la sombra del viento",
        "busca:sombra|shadow",
    ),
    (None, Ante::Nada, "quiero ver nosferatu", "busca:nosferatu"),
    (
        None,
        Ante::Nada,
        "me apetece ver una de tarantino",
        "busca|pregunta",
    ),
    (None, Ante::Nada, "quiero escuchar a rosalia", "busca:rosal"),
    (
        None,
        Ante::Nada,
        "me gustaria leer el quijote",
        "busca:quijote",
    ),
    (None, Ante::Nada, "me pones naruto?", "busca:naruto"),
    (None, Ante::Nada, "ponme la de shrek", "busca:shrek"),
    (None, Ante::Nada, "pon algo de queen", "busca:queen"),
    (
        None,
        Ante::Nada,
        "kiero jugar al minecraft",
        "busca:minecraft|minetest|luanti",
    ),
    (
        None,
        Ante::Nada,
        "necesito un programa para editar videos",
        "aconseja",
    ),
    (None, Ante::Nada, "vamos a ver dune", "busca:dune"),
    (
        None,
        Ante::Nada,
        "vaja la peli de avatar en castellano",
        "busca:avatar",
    ),
    (
        None,
        Ante::Nada,
        "buscame arry poter y la piedra filosofal",
        "busca:harry|potter",
    ),
    (
        None,
        Ante::Nada,
        "descarga jugo de tronos",
        "busca:juego de tronos|game of thrones|thrones",
    ),
    (None, Ante::Nada, "la ultima de espiderman", "busca:spider"),
    (None, Ante::Nada, "kiero ver los simson", "busca:simpson"),
    (None, Ante::Nada, "instalame el blender", "busca:blender"),
    (None, Ante::Nada, "bajame intersetelar 4k", "busca:interst"),
    (None, Ante::Nada, "ponme algo de miedo", "aconseja"),
    // Las que se escribieron a mano en la app.
    (None, Ante::Nada, "algo de miedo", "aconseja"),
    (None, Ante::Nada, "cuánto queda", "habla:433|libres|nada"),
    (None, Ante::Nada, "silo", "busca=silo"),
    (None, Ante::Nada, "one punch", "busca=one punch man"),
    (
        None,
        Ante::Nada,
        "señor de los anillos",
        "busca:anillos|rings",
    ),
    (
        None,
        Ante::Nada,
        "la casa de papel t3",
        "busca:papel s03|heist s03",
    ),
    (None, Ante::Nada, "ver dune", "busca=dune"),
    (None, Ante::Nada, "silo segunda temporada", "busca=silo s02"),
    (None, Ante::Nada, "ponme a camela", "busca:camela"),
    (None, Ante::Nada, "quiero ver silo en español", "busca=silo"),
    (
        None,
        Ante::Nada,
        "pon la canción de kevin macleod",
        "busca:macleod",
    ),
    (None, Ante::Nada, "algo para reirme", "aconseja"),
    (
        None,
        Ante::Nada,
        "una peli para ver con los niños",
        "aconseja",
    ),
    (None, Ante::Nada, "no se que ver", "pregunta|habla|aconseja"),
    (None, Ante::Nada, "me aburro", "pregunta|habla|aconseja"),
    (
        None,
        Ante::Nada,
        "bájame lo último de bad bunny",
        "busca:bad bunny",
    ),
    (None, Ante::Nada, "bájame lo último de", "pregunta|habla"),
    (
        None,
        Ante::Nada,
        "la serie esa de los dragones",
        "busca:drag|thrones|tronos|pregunta|aconseja",
    ),
    (
        None,
        Ante::Nada,
        "la peli del barco que se hunde",
        "busca:titanic|aconseja",
    ),
    (None, Ante::Nada, "descarga", "pregunta|habla"),
    (None, Ante::Nada, "algo", "pregunta|habla"),
    (None, Ante::Nada, "musica para estudiar", "aconseja"),
    (None, Ante::Nada, "anime", "busca|pregunta|biblioteca"),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "y la segunda temporada",
        "busca:punch",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "en latino no, en castellano",
        "busca:punch",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "esa no, la otra",
        "elige|pregunta",
    ),
    (Some(ONE_PUNCH), Ante::Resultados, "la primera", "elige"),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "la que menos pese",
        "elige|pregunta|tarea|busca",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "mejor en 1080",
        "busca:punch",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "ninguna me vale",
        "pregunta|habla|busca",
    ),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "bajalas todas",
        "tarea|elige|pregunta",
    ),
    (Some(DUNE), Ante::Resultados, "la antigua", "busca:dune"),
    (
        Some(DUNE),
        Ante::Resultados,
        "no esa no, la de villeneuve",
        "busca:dune",
    ),
    (Some(QUEEN), Ante::Resultados, "y de ac/dc", "busca:ac"),
    (
        Some(ONE_PUNCH),
        Ante::Nada,
        "no sale nada",
        "habla|pregunta|busca|tarea",
    ),
    (Some(ONE_PUNCH), Ante::Resultados, "gracias", "habla"),
    (None, Ante::Bajando, "quita eso", "pregunta|borra|para"),
    (None, Ante::Bajando, "cuánto queda", "habla|tarea"),
    (
        None,
        Ante::Bajando,
        "cuanto le falta a metropolis",
        "habla|tarea",
    ),
    (None, Ante::Bajando, "va muy lento", "puertos|habla|tarea"),
    (None, Ante::Bajando, "para", "para|pregunta"),
    (None, Ante::Bajando, "para todo", "para"),
    (None, Ante::Bajando, "sigue", "sigue"),
    (None, Ante::Bajando, "donde estan mis pelis", "biblioteca"),
    (None, Ante::Bajando, "borra la de sintel", "borra"),
    (
        None,
        Ante::Bajando,
        "no se oye",
        "tarea|pregunta|habla|ajustes",
    ),
    (None, Ante::Bajando, "no se ve", "tarea|pregunta|habla"),
    (
        None,
        Ante::Bajando,
        "no me funciona",
        "pregunta|habla|tarea",
    ),
    (
        None,
        Ante::Bajando,
        "ponle subtitulos a metropolis",
        "tarea",
    ),
    (None, Ante::Bajando, "que tengo", "biblioteca|habla|tarea"),
    (
        None,
        Ante::Bajando,
        "ponla en la tele",
        "tele|pregunta|tarea",
    ),
    (
        None,
        Ante::Bajando,
        "se ha parado",
        "habla|sigue|tarea|pregunta",
    ),
    (None, Ante::Nada, "hola", "habla"),
    (None, Ante::Nada, "que sabes hacer", "habla"),
    (None, Ante::Nada, "eres tonto", "habla"),
    (None, Ante::Nada, "asdfgh", "pregunta|habla|busca"),
    (None, Ante::Nada, "es legal esto?", "habla"),
];

/// Escritas después de ajustar nada, y no se ajusta con ellas: dicen cómo va con lo que no se ha visto.
const LIMITE: Antes = (
    "ponle un límite de 2 megas a sintel",
    r#"{"action": "limit", "item": 2, "down_kib": 2048, "up_kib": null}"#,
);

const DE_SUBIDA: Antes = (
    "sube el límite de subida general",
    "Ahora no hay límite de subida para todas. Si quieres poner uno, dime de cuánto, como «2 megas».",
);

/// Era de una que ha salido de la lista.
const DE_NADIE: Antes = (
    "¿qué límite tiene bambi?",
    "El límite de bajada de una descarga es de 2 MB/s.",
);

const NUEVAS: &[(Option<Antes>, Ante, &str, &str)] = &[
    // La cantidad que se dice, del lado y de la descarga de los que se hablaba.
    (
        None,
        Ante::ConLimite,
        "súbele el límite en 1 mega a sintel",
        "limite:de 2 mb/s a 3 mb/s",
    ),
    (
        None,
        Ante::ConLimite,
        "bájale el límite en 500 kb a sintel",
        "limite:de 2 mb/s a 1,51 mb/s",
    ),
    (
        None,
        Ante::ConLimite,
        "baja el límite de 2 megas",
        "habla:en cuanto lo dejo",
    ),
    (
        None,
        Ante::ConLimite,
        "baja el límite un 10 % a sintel",
        "limite:de 2 mb/s a 1,8 mb/s",
    ),
    (
        Some(DE_SUBIDA),
        Ante::ConLimite,
        "500 kb",
        "limite:500 kb/s de subida para todo",
    ),
    (
        Some(DE_NADIE),
        Ante::ConLimite,
        "ponle 1 mega",
        "habla:ya no esta en la lista",
    ),
    (
        None,
        Ante::ConLimite,
        "tiene demasiado tope sintel, que vaya más despacio",
        "limite:de 2 mb/s a 1,25 mb/s",
    ),
    (
        None,
        Ante::ConLimite,
        "que sintel no pase de 1.000 kb",
        "limite:de 2 mb/s a 1000 kb/s",
    ),
    // De cuánto a cuánto, y sin quitar lo que no se ha pedido quitar.
    (
        None,
        Ante::ConLimite,
        "sube un poco el límite de bajada de sintel",
        "limite:de 2 mb/s a 2,5 mb/s",
    ),
    (
        None,
        Ante::Bajando,
        "sube un poco el límite de bajada de sintel",
        "habla:no tiene limite",
    ),
    (
        Some(LIMITE),
        Ante::ConLimite,
        "ponle menos",
        "limite:de 2 mb/s a 1,25 mb/s",
    ),
    (
        Some(LIMITE),
        Ante::ConLimite,
        "baja a la mitad",
        "limite:de 2 mb/s a 1 mb/s",
    ),
    (
        Some(LIMITE),
        Ante::ConLimite,
        "que no pase de 3 megas",
        "limite:de 2 mb/s a 3 mb/s",
    ),
    (
        None,
        Ante::Bajando,
        "que no pase de 2 megas",
        "limite:2 mb/s de bajada para todo",
    ),
    (
        None,
        Ante::Bajando,
        "que metrópolis no pase de 500 kb",
        "limite:500 kb/s",
    ),
    (
        None,
        Ante::ConLimite,
        "quítale el límite a sintel",
        "limite:quito",
    ),
    (
        None,
        Ante::ConLimite,
        "ponme sintel sin límite de velocidad",
        "limite:quito",
    ),
    (
        None,
        Ante::ConLimite,
        "¿cuánto límite tiene sintel?",
        "habla:2 mb/s",
    ),
    (
        None,
        Ante::Nada,
        "quiero ver el señor de los anillos",
        "busca:anillos|rings",
    ),
    (None, Ante::Nada, "tienes la de coco?", "busca:coco"),
    (
        None,
        Ante::Nada,
        "bajame harry poter 3",
        "busca:potter|azkaban",
    ),
    (
        None,
        Ante::Nada,
        "los simpsons temporada 7",
        "busca:simpson",
    ),
    (
        None,
        Ante::Nada,
        "ponme a la oreja de van gogh",
        "busca:oreja",
    ),
    (
        None,
        Ante::Nada,
        "quiero oir a los chunguitos",
        "busca:chunguito",
    ),
    (
        None,
        Ante::Nada,
        "recomiendame algo",
        "pregunta|aconseja|habla",
    ),
    (None, Ante::Nada, "quiero ver chernobyl", "busca=chernobyl"),
    (None, Ante::Nada, "la serie dark", "busca=dark"),
    (
        None,
        Ante::Nada,
        "ponme gladiator en castellano",
        "busca=gladiator",
    ),
    (None, Ante::Bajando, "a que velocidad va", "habla|tarea"),
    (None, Ante::Nada, "necesito el word", "busca:word|office"),
    (
        None,
        Ante::Nada,
        "un juego de coches para el mac",
        "aconseja",
    ),
    (
        None,
        Ante::Nada,
        "me he quedado sin nada que leer",
        "aconseja",
    ),
    (
        None,
        Ante::Nada,
        "algo tranquilito para la siesta",
        "aconseja",
    ),
    (None, Ante::Nada, "la nueva de almodovar", "busca:almod"),
    (None, Ante::Nada, "berserk en catalan", "busca:berserk"),
    (
        None,
        Ante::Nada,
        "friens en ingles con subtitulos",
        "busca:friends|tarea",
    ),
    (
        Some(DUNE),
        Ante::Resultados,
        "la segunda parte",
        "busca:dune|elige",
    ),
    (Some(DUNE), Ante::Resultados, "en 4k", "busca:dune"),
    (
        Some(DUNE),
        Ante::Resultados,
        "esas no me gustan",
        "pregunta|habla|busca",
    ),
    (
        Some(QUEEN),
        Ante::Resultados,
        "solo el greatest hits",
        "busca:greatest|elige",
    ),
    (Some(ONE_PUNCH), Ante::Resultados, "la ultima", "elige"),
    (
        Some(ONE_PUNCH),
        Ante::Resultados,
        "dejalo",
        "habla|pregunta|para",
    ),
    (
        None,
        Ante::Bajando,
        "por que no baja",
        "tarea|puertos|habla|pregunta",
    ),
    (None, Ante::Bajando, "ya ha terminado?", "habla|tarea"),
    (None, Ante::Bajando, "borralo todo", "pregunta|borra|tarea"),
    (None, Ante::Bajando, "ponme metropolis", "ver"),
    (None, Ante::Bajando, "continua con sintel", "sigue"),
    (
        None,
        Ante::Bajando,
        "como va lo mio",
        "habla|tarea|biblioteca",
    ),
    (
        None,
        Ante::Bajando,
        "esto va fatal",
        "habla|pregunta|tarea|puertos",
    ),
];

/// De qué clase es lo decidido y el texto con el que se compara.
fn clase(d: &Decision) -> (&'static str, String) {
    let de_faena = |f: &Faena| match f {
        Faena::EnviarATele => "tele",
        Faena::Papelera => "borra",
        _ => "ver",
    };
    let que = match d {
        Decision::Search(p) => return ("busca", p.query.to_lowercase()),
        Decision::YaEsta { que, .. } => que.first().map_or("ver", de_faena),
        Decision::Tarea => "tarea",
        Decision::Consejo(c) => return ("aconseja", c.pedido.sobre.to_lowercase()),
        Decision::Pregunta { .. } | Decision::SinEntender | Decision::Queja => "pregunta",
        Decision::Reply(t) => return ("habla", t.to_lowercase()),
        Decision::Act(
            Accion::Limitar { .. } | Accion::Descarga(_, EnDescarga::Limitar { .. }),
            t,
        ) => {
            return ("limite", t.to_lowercase());
        }
        Decision::Act(a, _) => match a {
            Accion::Descarga(_, EnDescarga::EnviarATele) => "tele",
            Accion::Descarga(_, EnDescarga::Ver) => "ver",
            Accion::Pausar(_) => "para",
            Accion::Seguir(_) => "sigue",
            Accion::AbrirPuertos | Accion::ExplicarPuertos => "puertos",
            _ => "otra",
        },
        Decision::Mac(p, _) => match p {
            Peticion::Plan(pasos) => pasos.first().map_or("ver", |p| de_faena(&p.que)),
            Peticion::Biblioteca(_) => "biblioteca",
            Peticion::LiberarSitio => "borra",
            Peticion::Ajustes(_) => "ajustes",
            Peticion::Resultado(..) => "elige",
            _ => "otra",
        },
    };
    (que, String::new())
}

/// El año o la temporada que ha puesto el modelo sin que nadie los dijera.
fn inventado(d: &Decision, dicho: &str) -> bool {
    let Decision::Search(p) = d else { return false };
    // También se dice con palabras.
    let dicho = dicho.replace("primera", "1").replace("segunda", "2");
    p.query.split(|c: char| !c.is_alphanumeric()).any(|t| {
        let año = t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit());
        let tramo = t.len() == 3
            && t.to_lowercase().starts_with('s')
            && t[1..].bytes().all(|b| b.is_ascii_digit());
        let numero = t.trim_start_matches(['s', 'S', '0']);
        (año || tramo) && !dicho.contains(numero)
    })
}

fn vale(que: &str, (clase, texto): &(&str, String)) -> bool {
    if let Some((quiere, justo)) = que.split_once('=') {
        return quiere == *clase && texto == justo;
    }
    let Some((quiere, lleva)) = que.split_once(':') else {
        return que.split('|').any(|q| q == *clase);
    };
    let llano: String = texto
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            c => c,
        })
        .collect();
    lleva
        .split('|')
        .any(|l| quiere == *clase && llano.contains(l) || l == *clase)
}

#[tokio::test]
#[ignore = "usa el modelo"]
async fn frases_normales() {
    let vivo = Vivo::arrancar("frases").await;
    let nuevas = pasar(&vivo, NUEVAS).await;
    println!("NUEVAS: {nuevas} de {} frases", NUEVAS.len());
    let bien = pasar(&vivo, FRASES).await;
    println!("{bien} de {} frases", FRASES.len());
    assert!(
        bien * 100 >= FRASES.len() * 93,
        "{bien} de {}",
        FRASES.len()
    );
    assert!(
        nuevas * 100 >= NUEVAS.len() * 80,
        "{nuevas} de {}",
        NUEVAS.len()
    );
}

/// Cuántas salen bien. Las que no, se dicen.
async fn pasar(vivo: &Vivo, frases: &[(Option<Antes>, Ante, &str, &str)]) -> usize {
    let mut bien = 0;
    for (antes, ante, frase, que) in frases {
        let historial: Vec<Message> = antes
            .iter()
            .flat_map(|(dijo, contesto)| [Message::user(*dijo), Message::assistant(*contesto)])
            .collect();
        let d = vivo.decide(&historial, frase, &ante.situacion()).await;
        let c = clase(&d);
        let dicho = format!("{} {frase}", antes.map_or("", |(d, _)| d));
        if vale(que, &c) && !inventado(&d, &dicho) {
            bien += 1;
        } else {
            println!("    ↑ se esperaba {que}, y es {c:?}");
        }
    }
    bien
}

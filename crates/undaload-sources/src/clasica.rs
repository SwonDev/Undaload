//! La música clásica se pide de muchas maneras: «sinfonía 5 beethoven», «fünfte Sinfonie», «la patética», «K. 525». Aquí
//! se sabe qué obra es, cómo la llaman los demás y si un título es ella, un trozo suyo o un disco que la trae con otras.
//!
//! Los números de catálogo y los nombres de `clasica/obras.tsv` son los de uso común; con `*`, los que solo dicen de qué
//! obra se habla si se nombra también a su autor: «Winter» puede ser cualquier cosa, y «Vivaldi Winter» no.

use std::sync::LazyLock;

use crate::rank;

/// Quién la compuso: su apellido, y otras maneras de escribirlo.
const AUTORES: [(&str, &str, &[&str]); 48] = [
    ("beethoven", "Beethoven", &[]),
    ("bach", "Bach", &[]),
    ("mozart", "Mozart", &["mozarts"]),
    ("chopin", "Chopin", &["szopen"]),
    (
        "tchaikovsky",
        "Tchaikovsky",
        &[
            "chaikovski",
            "chaikovsky",
            "tchaikovski",
            "tschaikowsky",
            "tschaikowski",
            "ciaikovski",
            "chaikovskii",
        ],
    ),
    ("dvorak", "Dvorak", &[]),
    ("ravel", "Ravel", &[]),
    ("debussy", "Debussy", &[]),
    ("vivaldi", "Vivaldi", &[]),
    ("handel", "Handel", &["haendel"]),
    ("haydn", "Haydn", &[]),
    ("schubert", "Schubert", &[]),
    ("schumann", "Schumann", &[]),
    ("brahms", "Brahms", &[]),
    ("liszt", "Liszt", &[]),
    ("mendelssohn", "Mendelssohn", &[]),
    ("grieg", "Grieg", &[]),
    ("mussorgsky", "Mussorgsky", &["musorgski", "mussorgski"]),
    ("mahler", "Mahler", &[]),
    ("bruckner", "Bruckner", &[]),
    ("holst", "Holst", &[]),
    ("orff", "Orff", &[]),
    ("pachelbel", "Pachelbel", &[]),
    ("satie", "Satie", &[]),
    (
        "rachmaninoff",
        "Rachmaninoff",
        &["rachmaninov", "rajmaninov"],
    ),
    ("strauss", "Strauss", &[]),
    ("wagner", "Wagner", &[]),
    ("bizet", "Bizet", &[]),
    ("verdi", "Verdi", &[]),
    ("puccini", "Puccini", &[]),
    ("rossini", "Rossini", &[]),
    ("breton", "Breton", &[]),
    ("chapi", "Chapi", &[]),
    ("rodrigo", "Rodrigo", &[]),
    ("albeniz", "Albeniz", &[]),
    ("falla", "Falla", &[]),
    ("granados", "Granados", &[]),
    ("prokofiev", "Prokofiev", &["prokofieff"]),
    ("shostakovich", "Shostakovich", &["schostakowitsch"]),
    ("rimsky", "Rimsky-Korsakov", &["korsakov"]),
    ("stravinsky", "Stravinsky", &["stravinski"]),
    ("sibelius", "Sibelius", &[]),
    ("barber", "Barber", &[]),
    ("gershwin", "Gershwin", &[]),
    ("elgar", "Elgar", &[]),
    ("berlioz", "Berlioz", &[]),
    ("paganini", "Paganini", &[]),
    ("telemann", "Telemann", &[]),
];

/// Apellidos que también son una palabra o un nombre corriente: solos no dicen que se hable de música.
const CORRIENTES: [&str; 5] = ["breton", "rodrigo", "falla", "barber", "chapi"];

/// Las formas de una obra, como se dicen en cada idioma. La primera es como se escribe aquí.
const FORMAS: [&[&str]; 22] = [
    &[
        "symphony",
        "sinfonia",
        "sinfonie",
        "symphonie",
        "symfonie",
        "symfoni",
        "symfonia",
        "symphonia",
    ],
    &["concerto", "concierto", "konzert"],
    &["sonata", "sonate"],
    &["suite"],
    &["serenade", "serenata"],
    &["prelude", "preludio", "praludium", "preludium"],
    &["nocturne", "nocturno", "notturno", "nachtstuck"],
    &["quartet", "cuarteto", "quartett", "quartetto", "quatuor"],
    &["quintet", "quinteto", "quintett", "quintetto", "quintette"],
    &["trio"],
    &["etude", "estudio", "studie"],
    &["waltz", "vals", "valse", "walzer", "valzer"],
    &["ballade", "balada", "ballata"],
    &["scherzo"],
    &["polonaise", "polonesa", "polonasse"],
    &["mazurka"],
    &["overture", "obertura", "ouverture"],
    &[
        "variations",
        "variaciones",
        "variationen",
        "variazioni",
        "variation",
        "variacion",
    ],
    &["mass", "misa", "messe", "messa"],
    &["fugue", "fuga", "fuge"],
    &["toccata", "tocata"],
    &["rhapsody", "rapsodia", "rhapsodie"],
];

/// Varias de esa forma: un disco con todas, y no una.
const PLURALES: [&[&str]; 9] = [
    &[
        "symphony",
        "symphonies",
        "sinfonias",
        "sinfonien",
        "symfonies",
    ],
    &[
        "concerto",
        "concertos",
        "conciertos",
        "konzerte",
        "concerti",
    ],
    &["sonata", "sonatas", "sonaten", "sonates"],
    &["suite", "suites", "suiten"],
    &["prelude", "preludes", "preludios"],
    &["nocturne", "nocturnes", "nocturnos"],
    &["quartet", "quartets", "cuartetos", "quartette", "quatuors"],
    &["etude", "etudes", "estudios"],
    &["waltz", "waltzes", "valses"],
];

/// Instrumentos, igual en todos los idiomas.
const INSTRUMENTOS: [&[&str]; 4] = [
    &[
        "cello",
        "violonchelo",
        "violoncelo",
        "chelo",
        "violoncelle",
        "violoncello",
    ],
    &["piano", "pianoforte", "klavier"],
    &["violin", "violino", "violon", "violine"],
    &["clarinet", "clarinete", "clarinette", "klarinette"],
];

const ORDINALES: [(u32, &[&str]); 14] = [
    (
        1,
        &[
            "first", "primera", "primer", "primero", "primo", "prima", "premiere", "premier",
            "erste", "1st", "1er", "uno",
        ],
    ),
    (
        2,
        &[
            "second", "segunda", "segundo", "seconda", "secondo", "deuxieme", "zweite", "2nd",
            "2a", "deux",
        ],
    ),
    (
        3,
        &[
            "third",
            "tercera",
            "tercer",
            "terza",
            "terzo",
            "troisieme",
            "dritte",
            "3rd",
            "3a",
        ],
    ),
    (
        4,
        &[
            "fourth",
            "cuarta",
            "cuarto",
            "quarta",
            "quarto",
            "quatrieme",
            "vierte",
            "4th",
            "4a",
        ],
    ),
    (
        5,
        &[
            "fifth",
            "quinta",
            "quinto",
            "cinquieme",
            "funfte",
            "5th",
            "5a",
        ],
    ),
    (
        6,
        &["sixth", "sexta", "sesta", "sixieme", "sechste", "6th", "6a"],
    ),
    (
        7,
        &[
            "seventh", "septima", "settima", "septieme", "siebte", "7th", "7a",
        ],
    ),
    (
        8,
        &[
            "eighth", "octava", "ottava", "ottavo", "huitieme", "achte", "8th", "8a",
        ],
    ),
    (
        9,
        &[
            "ninth", "novena", "nona", "neuvieme", "neunte", "9th", "9a", "neuf", "neun",
        ],
    ),
    (10, &["tenth", "decima", "dixieme", "zehnte", "10th"]),
    (13, &["thirteenth", "13th"]),
    (14, &["fourteenth", "14th"]),
    (40, &["fortieth", "vierzigste", "cuadragesima", "40th"]),
    (41, &["41st"]),
];

/// Lo que va delante de un número y no dice nada.
const NUMERO: [&str; 9] = [
    "no", "nr", "n", "num", "numero", "number", "nro", "nos", "numbers",
];

/// Los catálogos que llevan el nombre de un autor: con su número basta.
const CATALOGOS: [(&str, &str); 7] = [
    ("bwv", "bach"),
    ("k", "mozart"),
    ("kv", "mozart"),
    ("rv", "vivaldi"),
    ("woo", "beethoven"),
    ("wo", "beethoven"),
    ("hwv", "handel"),
];

const TEMPOS: [&str; 16] = [
    "allegro",
    "allegretto",
    "andante",
    "andantino",
    "adagio",
    "adagietto",
    "presto",
    "prestissimo",
    "largo",
    "larghetto",
    "lento",
    "scherzo",
    "vivace",
    "menuetto",
    "minuet",
    "rondo",
];

const MOVIMIENTO: [&str; 8] = [
    "movement",
    "mvmt",
    "movimiento",
    "movimento",
    "mouvement",
    "satz",
    "mov",
    "mvt",
];

/// Un disco o una colección con mucho más que la obra.
const DE_VARIAS: [&str; 15] = [
    "recordings",
    "grabaciones",
    "versions",
    "versiones",
    "boxset",
    "collection",
    "coleccion",
    "integral",
    "integrale",
    "anthology",
    "antologia",
    "masterpieces",
    "masterworks",
    "discografia",
    "etc",
];

/// Trozos que se llaman por lo que son.
const TROZOS: [&str; 3] = ["aria", "prelude", "finale"];

/// Lo que se escribe para decir que se quiere un trozo, sin decir cuál.
const DE_UN_TROZO: [&str; 6] = ["act", "acto", "scene", "escena", "section", "seccion"];

/// Lo que se añade a una petición y no todos los títulos dicen.
const RELLENO: [&str; 77] = [
    "full",
    "complete",
    "completa",
    "completo",
    "completas",
    "completos",
    "orchestra",
    "orquesta",
    "orchestre",
    "orchestral",
    "ballet",
    "ballett",
    "balletto",
    "opera",
    "zarzuela",
    "solo",
    "seul",
    "seule",
    "organ",
    "organo",
    "orgel",
    "classical",
    "clasica",
    "musica",
    "music",
    "molto",
    "con",
    "brio",
    "non",
    "cantabile",
    "agitato",
    "troppo",
    "der",
    "die",
    "das",
    "le",
    "les",
    "il",
    "lo",
    "l",
    "d",
    "da",
    "du",
    "pour",
    "per",
    "major",
    "minor",
    "recording",
    "grabacion",
    "enregistrement",
    "score",
    "pdf",
    "sheet",
    "file",
    "partitura",
    "album",
    "release",
    "und",
    "et",
    "e",
    "duration",
    "version",
    "instrumental",
    "facil",
    "easy",
    "beginner",
    "strings",
    "four",
    "hands",
    "sektion",
    "dance",
    "muda",
    "acompanamiento",
    "partita",
    "soundtrack",
    "live",
    "concert",
];

const VIDEO: [&str; 8] = [
    "video",
    "videos",
    "film",
    "movie",
    "pelicula",
    "peliculas",
    "dvd",
    "bluray",
];

const ARREGLO: [&str; 28] = [
    "recomposed",
    "recompuestas",
    "arr",
    "arranged",
    "arrangement",
    "arreglo",
    "arreglada",
    "arreglado",
    "arrangiert",
    "transcription",
    "transcripcion",
    "karaoke",
    "remix",
    "ringtone",
    "tutorial",
    "cover",
    "dubstep",
    "techno",
    "lofi",
    "8bit",
    "analysis",
    "analisis",
    "udemy",
    "lesson",
    "lessons",
    "course",
    "curso",
    "quiz",
];

const NOTAS: [&str; 23] = [
    "do", "re", "mi", "fa", "sol", "la", "si", "ut", "c", "d", "e", "f", "g", "a", "b", "h", "des",
    "es", "as", "cis", "fis", "gis", "bes",
];
const ALTERACIONES: [&str; 8] = [
    "sostenido",
    "bemol",
    "sharp",
    "flat",
    "diese",
    "diesis",
    "bemolle",
    "kreuz",
];
const MODOS: [&str; 12] = [
    "mayor", "menor", "major", "minor", "dur", "moll", "majeur", "mineur", "maggiore", "minore",
    "maj", "min",
];

/// «op 67», «op 27 2», «k 525».
#[derive(Clone, Debug, PartialEq, Eq)]
struct Catalogo {
    de: String,
    numero: String,
    dentro: Option<String>,
}

/// Una obra que se conoce por su nombre.
#[derive(Debug)]
struct Famosa {
    autor: &'static str,
    nombre: &'static str,
    catalogo: Option<Catalogo>,
    /// Sus nombres, y si hace falta decir también de quién es.
    nombres: Vec<Nombre>,
    /// La obra de la que es un trozo.
    dentro_de: Option<&'static str>,
    /// Es un trozo que también da nombre a la obra entera: «Sinfonía n.º 9, Oda a la alegría».
    la_nombra: bool,
}

#[derive(Debug)]
struct Nombre {
    escrito: &'static str,
    palabras: Vec<String>,
    con_autor: bool,
}

static FAMOSAS: LazyLock<Vec<Famosa>> = LazyLock::new(|| {
    include_str!("clasica/obras.tsv")
        .lines()
        .filter_map(|linea| {
            let mut campos = linea.split('\t');
            let (autor, nombre) = (campos.next()?, campos.next()?);
            let catalogo = campos.next().and_then(|c| {
                let palabras = llanas(c);
                catalogo_en(&palabras).map(|(c, _)| c)
            });
            let otros = campos.next().unwrap_or_default().split(';');
            let nombres = std::iter::once(nombre)
                .chain(otros.filter(|o| !o.is_empty()))
                .enumerate()
                .map(|(i, n)| {
                    let escrito = n.trim_end_matches('*');
                    let palabras = sin_tono(&llanas(escrito));
                    Nombre {
                        // «Symphony No. 5» es de muchos; «Goldberg Variations», no.
                        con_autor: n.ends_with('*')
                            || i == 0 && palabras.len() < 3
                            || numerada(&palabras).is_some(),
                        escrito,
                        palabras,
                    }
                })
                .collect();
            let dentro_de = campos.next();
            Some(Famosa {
                autor,
                nombre,
                catalogo,
                nombres,
                dentro_de: dentro_de.map(|d| d.trim_start_matches('~')),
                la_nombra: dentro_de.is_some_and(|d| d.starts_with('~')),
            })
        })
        .collect()
});

/// Cómo se escriben los nombres que se conocen, para corregir una letra que baila.
pub fn escritos() -> impl Iterator<Item = &'static str> {
    FAMOSAS
        .iter()
        .flat_map(|f| f.nombres.iter().map(|n| n.escrito))
}

/// Lo que se pide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieza {
    autor: Option<&'static str>,
    /// Su sitio en la lista de las conocidas.
    famosa: Option<usize>,
    /// «Sinfonía 5»: la forma y el número.
    numerada: Option<(&'static str, String)>,
    catalogo: Option<Catalogo>,
    /// Los trozos que se han escrito: «allegro», «aria».
    aires: Vec<String>,
    /// Se pide un trozo, y no la obra entera.
    trozo: bool,
    /// Cuál, si se dice: «third movement».
    movimiento: Option<u32>,
    /// Se piden todas: «sinfonías de Beethoven».
    todas: bool,
    /// Se ha escrito de quién es, o su número de catálogo: no puede ser otra cosa que se llame igual.
    segura: bool,
    /// Se pide verla: «Bolero Ravel concert video».
    en_video: bool,
    /// Se pide un arreglo.
    arreglada: bool,
    /// Lo demás que se ha escrito: quién la toca, de qué disco es. Quien lo dice quiere esa.
    ademas: Vec<String>,
}

/// Qué es un título de lo que se pide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trae {
    /// La obra, y nada más.
    Sola,
    /// La obra y otras.
    ConOtras,
    /// Un trozo.
    Trozo,
    /// Un arreglo o una lección: para otro instrumento, para cantar encima, para aprenderla.
    Arreglo,
}

/// La obra que se pide con `texto`, si se sabe cuál es.
#[must_use]
pub fn leer(texto: &str) -> Option<Pieza> {
    let palabras = llanas(texto);
    let autor = palabras.iter().find_map(|p| autor_de(p, true));
    let catalogo = catalogo_en(&palabras).map(|(c, _)| c);
    let del_catalogo = catalogo.as_ref().and_then(|c| de_quien_es(&c.de));
    if let (Some(uno), Some(otro)) = (autor, del_catalogo)
        && uno != otro
    {
        return None;
    }
    let autor = autor.or(del_catalogo);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    let sin = sin_tono(&palabras);
    let numerada = numerada(&sin).or_else(|| sinfonia_sin_decirlo(autor, &sin));
    let famosa = famosa(autor, catalogo.as_ref(), numerada.as_ref(), &sin);
    // «Rodrigo 5» no es nada: hace falta reconocer una obra.
    if famosa.is_none() && (autor.is_none() || numerada.is_none() && catalogo.is_none()) {
        return None;
    }
    // Los suyos y los de la obra de la que es un trozo: «Nutcracker, Waltz of the Flowers».
    let suyas = famosa.map(|i| {
        let mia = &FAMOSAS[i];
        let padre = FAMOSAS
            .iter()
            .filter(|f| f.autor == mia.autor && mia.dentro_de == Some(f.nombre));
        padre
            .chain([mia])
            .flat_map(|f| &f.nombres)
            .flat_map(|n| &n.palabras)
    });
    let suyas: Vec<&String> = suyas.into_iter().flatten().collect();
    // «Nocturne 9 2» es el del opus 9, y no el noveno.
    let numerada = numerada.filter(|n| {
        famosa.is_none_or(|i| {
            let suyas = &FAMOSAS[i].nombres;
            suyas
                .iter()
                .any(|s| self::numerada(&s.palabras).as_ref() == Some(n))
        })
    });
    let es_la_forma = |p: &str| numerada.as_ref().is_some_and(|(forma, _)| *forma == p);
    let resto = || {
        sin.iter()
            .map(String::as_str)
            .filter(|p| !suyas.iter().any(|s| *s == p) && !es_la_forma(p))
    };
    let aires: Vec<String> = resto()
        .filter(|p| TEMPOS.contains(p) || TROZOS.contains(p))
        .map(str::to_owned)
        .collect();
    let ademas: Vec<String> = resto()
        .filter(|p| !suyas.iter().any(|s| parecidas(s, p)))
        .filter(|p| !lo_dice_la_peticion(p, autor.or_else(|| famosa.map(|i| FAMOSAS[i].autor))))
        .map(str::to_owned)
        .collect();
    let trozo =
        !aires.is_empty() || resto().any(|p| MOVIMIENTO.contains(&p) || DE_UN_TROZO.contains(&p));
    Some(Pieza {
        autor: autor.or_else(|| famosa.map(|i| FAMOSAS[i].autor)),
        famosa,
        // Los «24 Preludes» son una obra, aunque se llame en plural.
        todas: resto().any(es_plural),
        segura: autor.is_some()
            || famosa.is_some_and(|i| {
                // «New World Symphony», «Moonlight Sonata»: su forma ya dice que es música.
                let con_forma = sin.iter().any(|p| FORMAS.iter().any(|f| f[0] == p));
                con_forma || catalogo.is_some() && FAMOSAS[i].catalogo == catalogo
            }),
        en_video: dice(&VIDEO),
        arreglada: dice(&ARREGLO),
        ademas,
        movimiento: que_movimiento(&palabras),
        numerada,
        catalogo,
        aires,
        trozo,
    })
}

/// ¿Es de las palabras con que se pide una obra, y no el nombre de quien la toca?
fn lo_dice_la_peticion(palabra: &str, autor: Option<&str>) -> bool {
    let listas: [&[&str]; 9] = [
        &TEMPOS,
        &TROZOS,
        &DE_UN_TROZO,
        &MOVIMIENTO,
        &DE_VARIAS,
        &VIDEO,
        &ARREGLO,
        &RELLENO,
        &["op", "bwv", "k", "rv", "woo", "hwv", "m"],
    ];
    let forma = FORMAS.iter().chain(&INSTRUMENTOS).any(|f| f[0] == palabra);
    forma
        || es_plural(palabra)
        || es_numero(palabra)
        || NUMERO.contains(&palabra)
        || rank::es_vacia(palabra)
        || autor.is_some() && autor_de(palabra, true) == autor
        || listas.iter().any(|l| l.contains(&palabra))
}

/// «3rd movement», «movement 3», «iii. presto».
fn que_movimiento(palabras: &[String]) -> Option<u32> {
    let numero = |i: Option<usize>| -> Option<u32> {
        let n = palabras.get(i?)?.parse().ok()?;
        (1..10).contains(&n).then_some(n)
    };
    let dicho = palabras
        .iter()
        .position(|p| MOVIMIENTO.contains(&p.as_str()));
    if let Some(i) = dicho {
        return numero(Some(i + 1)).or_else(|| numero(i.checked_sub(1)));
    }
    (1..palabras.len()).find_map(|i| {
        let trozo = palabras[i].as_str();
        if !TEMPOS.contains(&trozo) && !TROZOS.contains(&trozo) {
            return None;
        }
        // «4. Allegro» es el cuarto; en «Symphony 5 Allegro» y «Beethoven 5 allegro», el cinco es de la sinfonía.
        let de_la_obra = i.checked_sub(2).is_some_and(|j| {
            let antes = palabras[j].as_str();
            FORMAS.iter().chain(&INSTRUMENTOS).any(|f| f[0] == antes)
                || autor_de(antes, true).is_some()
        });
        let antes = palabras[i - 1].as_str();
        let romano = (antes == "i")
            .then_some(1)
            .or_else(|| rank::de_romano(antes));
        romano.or_else(|| numero(Some(i - 1)).filter(|_| !de_la_obra))
    })
}

impl Pieza {
    /// ¿Se pide oírla, y no puede ser otra cosa que se llame igual?
    #[must_use]
    pub fn es_musica(&self) -> bool {
        self.segura && !self.en_video
    }

    /// ¿Se pide verla: un concierto grabado, una película?
    #[must_use]
    pub fn se_pide_en_video(&self) -> bool {
        self.en_video
    }

    /// ¿Dice ese título, o quien lo firma, de quién es, o su número de catálogo?
    #[must_use]
    pub fn la_firma(&self, titulo: &str, autor: &str) -> bool {
        let palabras = llanas(titulo);
        let suyo = |p: &String| autor_de(p, false).is_some_and(|a| self.autor == Some(a));
        let mio = self
            .famosa
            .and_then(|i| FAMOSAS[i].catalogo.as_ref())
            .or(self.catalogo.as_ref());
        palabras.iter().any(suyo)
            || llanas(autor).iter().any(suyo)
            || mio.is_some_and(|mio| {
                catalogos(&palabras)
                    .iter()
                    .any(|c| c.de == mio.de && c.numero == mio.numero)
            })
    }

    /// ¿Se pide un trozo suyo?
    #[cfg(test)]
    fn pide_un_trozo(&self) -> bool {
        self.trozo
    }

    /// Cómo la llaman los demás, con su autor. El primero es con el que se pregunta a las fuentes.
    #[must_use]
    pub fn nombres(&self) -> Vec<String> {
        const BASTAN: usize = 7;
        let autor = self.autor.map(como_se_escribe).unwrap_or_default();
        let mut salen: Vec<String> = Vec::new();
        let mut poner = |nombre: &str| {
            let suyo = llanas(nombre).iter().any(|p| autor_de(p, false).is_some());
            let entero = if suyo || autor.is_empty() {
                nombre.to_owned()
            } else {
                format!("{autor} {nombre}")
            };
            if !salen.iter().any(|n| n.eq_ignore_ascii_case(&entero)) {
                salen.push(entero);
            }
        };
        let famosa = self.famosa.map(|i| &FAMOSAS[i]);
        if let Some(f) = famosa {
            poner(&sin_no(f.nombre));
        }
        if let Some((forma, numero)) = &self.numerada {
            let nombres = FORMAS.iter().find(|f| f[0] == *forma);
            for como in nombres.into_iter().flat_map(|f| f.iter().take(4)) {
                poner(&format!("{como} {numero}"));
            }
        }
        if let Some(c) = famosa
            .and_then(|f| f.catalogo.as_ref())
            .or(self.catalogo.as_ref())
        {
            poner(&c.escrito());
        }
        for n in famosa.into_iter().flat_map(|f| f.nombres.iter().skip(1)) {
            poner(n.escrito);
        }
        salen.truncate(BASTAN);
        // Los que no pueden ser de otra también van solos: muchos discos no dicen de quién es.
        let solos = famosa
            .into_iter()
            .flat_map(|f| f.nombres.iter().filter(|n| !n.con_autor));
        salen.extend(solos.take(2).map(|n| sin_no(n.escrito)));
        // «Karajan Beethoven 5»: las de otros no son la que se pide.
        if !self.ademas.is_empty() {
            let tambien = self.ademas.join(" ");
            for nombre in &mut salen {
                nombre.push(' ');
                nombre.push_str(&tambien);
            }
        }
        // De un trozo que ya tiene nombre no hace falta decir dónde va. De los demás, primero con su aire, y también la obra
        // entera, que lo trae.
        if !self.con_nombre_propio() && !self.aires.is_empty() {
            let con_aire = format!("{} {}", salen[0], self.aires.join(" "));
            salen.insert(0, con_aire);
        }
        salen
    }

    /// Qué trae ese título, que se da por hecho que habla de ella.
    #[must_use]
    pub fn trae(&self, titulo: &str) -> Trae {
        let palabras = sin_tono(&llanas(titulo));
        if !self.arreglada && palabras.iter().any(|p| ARREGLO.contains(&p.as_str())) {
            return Trae::Arreglo;
        }
        let suelto = es_un_movimiento(titulo);
        if self.trozo && !self.con_nombre_propio() {
            return self.trae_el_trozo(&palabras, suelto);
        }
        if !self.trozo && !self.con_nombre_propio() && (suelto || self.trozos_en(&palabras) == 1) {
            return Trae::Trozo;
        }
        if !self.todas && self.con_otras(&palabras) {
            return Trae::ConOtras;
        }
        Trae::Sola
    }

    /// Las palabras de todos sus nombres.
    fn mis_palabras(&self) -> Vec<&'static str> {
        let nombres = self.famosa.into_iter().flat_map(|i| &FAMOSAS[i].nombres);
        nombres
            .flat_map(|n| n.palabras.iter().map(String::as_str))
            .collect()
    }

    /// ¿Dice esa palabra alguno de sus nombres, o de los de la obra de la que es un trozo?
    fn de_la_familia(&self, palabra: &str) -> bool {
        let Some(mia) = self.famosa.map(|i| &FAMOSAS[i]) else {
            return false;
        };
        let suyas = FAMOSAS.iter().filter(|f| f.autor == mia.autor);
        suyas
            .filter(|f| f.nombre == mia.nombre || mia.dentro_de == Some(f.nombre))
            .flat_map(|f| &f.nombres)
            .any(|n| n.palabras.iter().any(|p| p == palabra))
    }

    /// ¿Nombra una forma que no es la de la obra pedida?
    fn trae_otra_forma(&self, palabras: &[String]) -> bool {
        let mias = self.mis_palabras();
        let numerada = self.numerada.as_ref().map(|(forma, _)| *forma);
        SUELTAS.iter().any(|forma| {
            let la_dice = palabras.iter().any(|p| {
                p == forma
                    || PLURALES
                        .iter()
                        .any(|f| f[0] == *forma && f[1..].contains(&p.as_str()))
            });
            la_dice && numerada != Some(*forma) && !mias.contains(forma)
        })
    }

    /// Lo que se pide es un trozo que se conoce por su nombre: «Lacrimosa».
    fn con_nombre_propio(&self) -> bool {
        self.famosa
            .is_some_and(|i| FAMOSAS[i].dentro_de.is_some() && FAMOSAS[i].catalogo.is_none())
    }

    /// Pedido un movimiento: primero ese, después la obra entera, que lo trae, y al final los otros.
    fn trae_el_trozo(&self, palabras: &[String], suelto: bool) -> Trae {
        let el_suyo = match (self.movimiento, que_movimiento(palabras)) {
            (Some(pedido), Some(dicho)) => pedido == dicho,
            _ => !self.aires.is_empty() && self.aires.iter().all(|a| palabras.contains(a)),
        };
        match (el_suyo, suelto) {
            // «Cello Suite No. 3: 1. Prelude» no es el preludio de la primera.
            (true, _) if self.con_otras(palabras) => Trae::Trozo,
            (true, _) => Trae::Sola,
            (false, false) => Trae::ConOtras,
            (false, true) => Trae::Trozo,
        }
    }

    /// Cuántos trozos suyos con nombre propio dice un título. «Requiem: Lacrimosa» es uno; si los dice todos, está entera.
    fn trozos_en(&self, palabras: &[String]) -> usize {
        let Some(mia) = self.famosa.map(|i| &FAMOSAS[i]) else {
            return 0;
        };
        FAMOSAS
            .iter()
            .filter(|f| f.autor == mia.autor && f.dentro_de == Some(mia.nombre) && !f.la_nombra)
            .filter(|f| f.la_dice(palabras, mia))
            .count()
    }

    fn con_otras(&self, palabras: &[String]) -> bool {
        let de_otro = palabras
            .iter()
            .filter_map(|p| autor_de(p, false))
            .any(|a| self.autor.is_some_and(|mio| mio != a) && !CORRIENTES.contains(&a));
        let (numeradas, _) = numeradas(palabras);
        let mios = self.mis_palabras();
        let plural = palabras
            .iter()
            .any(|p| es_plural(p) && !mios.contains(&p.as_str()));
        let mia = self.numerada.clone().or_else(|| {
            let f = &FAMOSAS[self.famosa?];
            f.nombres.iter().find_map(|n| numerada(&n.palabras))
        });
        let otra_numerada = match &mia {
            // El «1. Prelude» de una suite es su trozo, y no el primer preludio de nadie.
            Some(mia) => numeradas
                .iter()
                .any(|n| n != mia && !self.aires.iter().any(|a| a == n.0)),
            // «Symphony No. 2, Waltz of the Flowers»: el vals no es de esa sinfonía. El rondó de la sonata 11, sí.
            None => numeradas
                .iter()
                .any(|(forma, _)| !self.de_la_familia(forma)),
        };
        let suyo = self
            .famosa
            .and_then(|i| FAMOSAS[i].catalogo.as_ref())
            .or(self.catalogo.as_ref());
        let otro_opus = suyo.is_some_and(|mio| {
            catalogos(palabras).iter().any(|c| {
                c.de == mio.de
                    && c.numero.trim_end_matches(char::is_alphabetic)
                        != mio.numero.trim_end_matches(char::is_alphabetic)
            })
        });
        let otra_famosa = || {
            let Some(mia) = self.famosa.map(|i| &FAMOSAS[i]) else {
                return false;
            };
            FAMOSAS
                .iter()
                .filter(|f| f.nombre != mia.nombre && !f.es_de_la_familia(mia))
                .filter(|f| {
                    f.autor == mia.autor
                        || palabras.iter().any(|p| autor_de(p, false) == Some(f.autor))
                })
                .any(|f| f.la_dice(palabras, mia))
        };
        de_otro
            || otra_numerada
            || otro_opus
            || plural && mia.is_some()
            || otra_famosa()
            || palabras.iter().any(|p| DE_VARIAS.contains(&p.as_str()))
            || repite_la_forma(palabras)
            || self.trae_otra_forma(palabras)
    }
}

impl Famosa {
    /// ¿Dice un título alguno de sus nombres, que no lleve ya el de la otra?
    fn la_dice(&self, palabras: &[String], otra: &Self) -> bool {
        self.nombres.iter().any(|n| {
            let suyo = n
                .palabras
                .iter()
                .any(|p| !otra.nombres.iter().any(|o| o.palabras.contains(p)));
            suyo && !n.palabras.is_empty() && n.palabras.iter().all(|p| palabras.contains(p))
        })
    }

    fn es_de_la_familia(&self, otra: &Self) -> bool {
        self.dentro_de == Some(otra.nombre)
            || otra.dentro_de == Some(self.nombre)
            || self.dentro_de.is_some() && self.dentro_de == otra.dentro_de
    }
}

impl Catalogo {
    fn escrito(&self) -> String {
        match &self.dentro {
            Some(dentro) => format!("{} {} {dentro}", self.de, self.numero),
            None => format!("{} {}", self.de, self.numero),
        }
    }
}

/// «Symphony No. 5, 1st Movement», «Op. 67 I. Allegro Con Brio»: un trozo. Si nombra varios, está entera.
#[must_use]
pub fn es_un_movimiento(titulo: &str) -> bool {
    const ROMANOS: [&str; 5] = ["i", "ii", "iii", "iv", "v"];
    let crudas = rank::tokens(titulo);
    let dichos = crudas
        .iter()
        .filter(|p| MOVIMIENTO.contains(&p.as_str()))
        .count();
    let aires = crudas.iter().filter(|p| TEMPOS.contains(&p.as_str()));
    let mut distintos: Vec<&String> = aires.collect();
    distintos.sort();
    distintos.dedup();
    let con_numero = crudas.windows(2).any(|p| {
        let numero = ROMANOS.contains(&p[0].as_str())
            || p[0].len() == 1 && p[0].starts_with(|c: char| c.is_ascii_digit());
        numero && TEMPOS.contains(&p[1].as_str())
    });
    let de_una_obra = || {
        let llanas = sin_tono(&llanas(titulo));
        numerada(&llanas).is_some() || catalogo_en(&llanas).is_some()
    };
    match (dichos, distintos.len()) {
        (0, 1) => con_numero || de_una_obra(),
        (1, 0 | 1) => true,
        _ => false,
    }
}

/// Las formas que no salen en el título de una obra de otra: «Symphony No. 9, Carnival Overture» son dos.
const SUELTAS: [&str; 9] = [
    "overture",
    "ballade",
    "rhapsody",
    "polonaise",
    "mazurka",
    "quartet",
    "quintet",
    "etude",
    "waltz",
];

/// «Toccata and Fugue in D minor, Dorian Toccata and Fugue» son dos. Una sinfónica no cuenta: «London Symphony».
fn repite_la_forma(palabras: &[String]) -> bool {
    FORMAS[1..]
        .iter()
        .any(|f| palabras.iter().filter(|p| *p == f[0]).count() > 1)
}

fn como_se_escribe(autor: &str) -> &'static str {
    AUTORES
        .iter()
        .find(|(a, ..)| *a == autor)
        .map_or("", |(_, escrito, _)| escrito)
}

/// Sin «No.»: hay fuentes que lo buscan como una palabra, y cada título lo escribe de una manera.
fn sin_no(nombre: &str) -> String {
    nombre.replace("No. ", "").replace("Op. ", "Op ")
}

/// De quién es el apellido. Con `a_ojo`, aunque lleve una letra mal.
fn autor_de(palabra: &str, a_ojo: bool) -> Option<&'static str> {
    let exacto = AUTORES
        .iter()
        .find(|(a, _, otros)| *a == palabra || otros.contains(&palabra));
    let parecido = || {
        (a_ojo && palabra.len() > 5)
            .then(|| {
                AUTORES
                    .iter()
                    .find(|(a, ..)| a.len() > 5 && a_una_letra(a, palabra))
            })
            .flatten()
    };
    exacto.or_else(parecido).map(|(a, ..)| *a)
}

/// ¿Es la misma palabra larga con una letra mal? «Preludes» no es un «prelude» mal escrito.
pub(crate) fn parecidas(una: &str, otra: &str) -> bool {
    let plural = una.strip_suffix('s') == Some(otra) || otra.strip_suffix('s') == Some(una);
    una.len() > 5 && otra.len() > 5 && !plural && a_una_letra(una, otra)
}

/// ¿Se llevan una letra de más, de menos o cambiada?
pub(crate) fn a_una_letra(una: &str, otra: &str) -> bool {
    let (una, otra): (Vec<char>, Vec<char>) = (una.chars().collect(), otra.chars().collect());
    if una.len().abs_diff(otra.len()) > 1 {
        return false;
    }
    let igual = una.iter().zip(&otra).take_while(|(a, b)| a == b).count();
    let (resto, suyo) = (&una[igual..], &otra[igual..]);
    let sin = |v: &[char], n: usize| v.get(n..).unwrap_or_default().to_vec();
    sin(resto, 1) == sin(suyo, 1) || sin(resto, 1) == suyo || resto == sin(suyo, 1)
}

fn de_quien_es(catalogo: &str) -> Option<&'static str> {
    CATALOGOS
        .iter()
        .find(|(c, _)| *c == catalogo)
        .map(|(_, a)| *a)
}

/// Las palabras, cada cosa dicha siempre igual: «5.ª Sinfonie» es «5 symphony» y «KV525», «k 525».
fn llanas(texto: &str) -> Vec<String> {
    const PEGADOS: [&str; 9] = ["bwv", "hwv", "woo", "op", "opus", "kv", "rv", "wo", "k"];
    let mut salen: Vec<String> = Vec::new();
    for palabra in rank::tokens(texto) {
        // «Cellosuite», «Cellosuiten».
        if let Some(suite) = palabra
            .strip_prefix("cello")
            .filter(|s| s.starts_with("suite"))
        {
            salen.extend(["cello".to_owned(), una_llana(suite)]);
            continue;
        }
        let pegado = PEGADOS.iter().find_map(|c| {
            let numero = palabra.strip_prefix(c)?;
            numero
                .starts_with(|l: char| l.is_ascii_digit())
                .then_some((*c, numero))
        });
        if let Some((c, numero)) = pegado {
            salen.extend([catalogo_llano(c).to_owned(), numero.to_owned()]);
            continue;
        }
        salen.push(una_llana(&palabra));
    }
    // «No. 5» es «5».
    let numeros: Vec<bool> = salen.iter().map(|p| es_numero(p)).collect();
    let mut i = 0;
    salen.retain(|p| {
        i += 1;
        !(NUMERO.contains(&p.as_str()) && numeros.get(i).copied().unwrap_or_default())
    });
    salen
}

fn una_llana(palabra: &str) -> String {
    let comun = FORMAS
        .iter()
        .chain(&INSTRUMENTOS)
        .find(|nombres| nombres.contains(&palabra))
        .map(|nombres| nombres[0]);
    if let Some(comun) = comun {
        return comun.to_owned();
    }
    if let Some((n, _)) = ORDINALES
        .iter()
        .find(|(_, nombres)| nombres.contains(&palabra))
    {
        return n.to_string();
    }
    catalogo_llano(palabra).to_owned()
}

fn catalogo_llano(palabra: &str) -> &str {
    match palabra {
        "opus" => "op",
        "kv" => "k",
        "wo" => "woo",
        otra => otra,
    }
}

fn es_numero(palabra: &str) -> bool {
    palabra.len() < 5 && palabra.starts_with(|c: char| c.is_ascii_digit())
}

fn es_plural(palabra: &str) -> bool {
    PLURALES.iter().any(|p| p[1..].contains(&palabra))
}

/// Sin la tonalidad, que casi ningún título dice igual: «do menor», «c moll», «mi bemol mayor».
fn sin_tono(palabras: &[String]) -> Vec<String> {
    let es =
        |lista: &[&str], i: usize| palabras.get(i).is_some_and(|p| lista.contains(&p.as_str()));
    let mut salen = Vec::new();
    let mut i = 0;
    while i < palabras.len() {
        let alterada = usize::from(es(&ALTERACIONES, i + 1));
        if es(&NOTAS, i) && es(&MODOS, i + 1 + alterada) {
            i += 2 + alterada;
        } else if es(&NOTAS, i) && alterada == 1 {
            i += 2;
        } else {
            salen.push(palabras[i].clone());
            i += 1;
        }
    }
    salen
}

/// El primer número de catálogo, y dónde acaba.
fn catalogo_en(palabras: &[String]) -> Option<(Catalogo, usize)> {
    const QUE_HAY: [&str; 7] = ["op", "bwv", "k", "rv", "woo", "hwv", "m"];
    (0..palabras.len()).find_map(|i| {
        let de = QUE_HAY.iter().find(|c| *c == &palabras[i])?;
        let numero = palabras.get(i + 1).filter(|n| es_numero(n))?;
        let dentro = palabras
            .get(i + 2)
            .filter(|n| *de == "op" && es_numero(n) && n.len() < 3);
        let catalogo = Catalogo {
            de: (*de).to_owned(),
            numero: numero.clone(),
            dentro: dentro.cloned(),
        };
        Some((catalogo, i + 2 + usize::from(dentro.is_some())))
    })
}

fn catalogos(palabras: &[String]) -> Vec<Catalogo> {
    let (mut salen, mut desde) = (Vec::new(), 0);
    while let Some((catalogo, hasta)) = catalogo_en(&palabras[desde..]) {
        salen.push(catalogo);
        desde += hasta;
    }
    salen
}

/// «Symphony 5», «5 symphony», «cello suite 1»: la forma y su número.
fn numerada(palabras: &[String]) -> Option<(&'static str, String)> {
    numeradas(palabras).0.into_iter().next()
}

/// Todas las que nombra, y si dice alguna forma en plural. «Symphonies 5 & 7» son dos.
fn numeradas(palabras: &[String]) -> (Vec<(&'static str, String)>, bool) {
    const Y: [&str; 7] = ["y", "and", "e", "et", "og", "und", "i"];
    // Los de un catálogo no son el número de la obra.
    let mut quedan: Vec<&str> = Vec::new();
    let mut i = 0;
    let de_un_movimiento = |i: usize| {
        let dice = |j: Option<usize>| {
            j.and_then(|j| palabras.get(j))
                .is_some_and(|p| MOVIMIENTO.contains(&p.as_str()))
        };
        es_numero(&palabras[i]) && (dice(Some(i + 1)) || dice(i.checked_sub(1)))
    };
    while i < palabras.len() {
        if de_un_movimiento(i) {
            i += 1;
            continue;
        }
        match catalogo_en(&palabras[i..=(i + 2).min(palabras.len() - 1)]) {
            Some((c, hasta)) if c.de == palabras[i] => i += hasta,
            _ => {
                quedan.push(&palabras[i]);
                i += 1;
            }
        }
    }
    let forma = |p: &str| {
        let una = FORMAS.iter().find(|f| f[0] == p).map(|f| f[0]);
        una.or_else(|| PLURALES.iter().find(|f| f[1..].contains(&p)).map(|f| f[0]))
    };
    let suelto = |p: &str| es_numero(p) && p.len() < 4 && p.chars().all(|c| c.is_ascii_digit());
    let mut salen: Vec<(&'static str, String)> = Vec::new();
    for (i, p) in quedan.iter().enumerate() {
        let Some(f) = forma(p) else { continue };
        // Delante, si no es ya de otra: «5 symphony».
        if i > 0 && suelto(quedan[i - 1]) && (i < 2 || forma(quedan[i - 2]).is_none()) {
            salen.push((f, quedan[i - 1].to_owned()));
            continue;
        }
        // Detrás, con el instrumento o el autor en medio: «sonata piano 14», «suite cello solo 1».
        let mut j = i + 1;
        while j < quedan.len() && j <= i + 3 && !suelto(quedan[j]) && forma(quedan[j]).is_none() {
            j += 1;
        }
        while j < quedan.len() {
            if suelto(quedan[j]) {
                salen.push((f, quedan[j].to_owned()));
            } else if !Y.contains(&quedan[j]) {
                break;
            }
            j += 1;
        }
    }
    (salen, quedan.iter().any(|p| es_plural(p)))
}

/// «Beethoven ninth», «la quinta de Beethoven»: a los de las sinfonías se les pide así.
fn sinfonia_sin_decirlo(
    autor: Option<&str>,
    palabras: &[String],
) -> Option<(&'static str, String)> {
    const DE_SINFONIAS: [&str; 7] = [
        "beethoven",
        "mahler",
        "bruckner",
        "dvorak",
        "shostakovich",
        "sibelius",
        "brahms",
    ];
    let autor = autor.filter(|a| DE_SINFONIAS.contains(a))?;
    let numeros: Vec<&String> = palabras.iter().filter(|p| es_numero(p)).collect();
    let forma = palabras.iter().any(|p| {
        FORMAS.iter().any(|f| f[0] == p) || es_plural(p) || INSTRUMENTOS.iter().any(|f| f[0] == p)
    });
    let numero = numeros.first()?.parse::<u32>().ok()?;
    let mias = if autor == "shostakovich" { 15 } else { 10 };
    let cerca = palabras
        .iter()
        .position(|p| autor_de(p, true) == Some(autor))
        .zip(palabras.iter().position(|p| p == numeros[0]))
        .is_some_and(|(a, n)| a.abs_diff(n) <= 2);
    (!forma && cerca && (1..=mias).contains(&numero) && catalogo_en(palabras).is_none())
        .then(|| ("symphony", numero.to_string()))
}

/// La conocida que mejor casa, y su sitio en la lista. Si se nombran una obra y un trozo suyo, se quiere el trozo.
fn famosa(
    autor: Option<&str>,
    catalogo: Option<&Catalogo>,
    pedida: Option<&(&'static str, String)>,
    palabras: &[String],
) -> Option<usize> {
    let lleva = |p: &String| {
        palabras.contains(p) || autor.is_some() && palabras.iter().any(|q| parecidas(p, q))
    };
    let casa = |f: &Famosa, n: &Nombre| {
        // «Sinfonía 5» no es la novena porque lleve también un nueve.
        let suya = numerada(&n.palabras);
        let otra = suya.as_ref().is_some_and(|suya| pedida != Some(suya));
        // «La quinta de Beethoven» no dice que sea una sinfonía.
        let por_numero = suya.is_some() && !otra && n.palabras.len() == 2;
        (autor.is_some() || !n.con_autor)
            && autor.is_none_or(|a| a == f.autor)
            && !n.palabras.is_empty()
            && !otra
            && (por_numero || n.palabras.iter().all(lleva))
    };
    let puntos = |f: &Famosa| {
        let suyo = f.catalogo.as_ref().is_some_and(|suyo| {
            catalogo == Some(suyo)
                && autor.is_none_or(|a| a == f.autor)
                && (autor.is_some() || de_quien_es(&suyo.de).is_some())
        });
        let suyas = f.nombres.iter().filter(|n| casa(f, n));
        suyas.map(|n| n.palabras.len() * 2).max().unwrap_or(0) + usize::from(suyo)
    };
    let casan: Vec<(usize, usize)> = FAMOSAS
        .iter()
        .enumerate()
        .map(|(i, f)| (puntos(f), i))
        .filter(|(p, _)| *p > 0)
        .collect();
    // De las que empatan, la primera de la lista.
    let (_, mejor) = *casan
        .iter()
        .max_by_key(|(p, i)| (*p, std::cmp::Reverse(*i)))?;
    let trozo = casan
        .iter()
        .find(|(p, i)| *p > 1 && FAMOSAS[*i].dentro_de == Some(FAMOSAS[mejor].nombre));
    Some(trozo.map_or(mejor, |(_, i)| *i))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// La misma obra, pedida en cinco idiomas, por su número, por su apodo y con erratas.
    #[test]
    fn se_sabe_que_obra_es_la_llamen_como_la_llamen() {
        for (nombre, maneras) in [
            (
                "Beethoven Symphony 5",
                &[
                    "sinfonía 5 beethoven",
                    "beethoven fifth symphony c minor op 67",
                    "fünfte sinfonie beethoven",
                    "symphonie no 5 beethoven ut mineur",
                    "beethoven sinfonia n 5 do minore",
                    "La quinta de Beethoven",
                ][..],
            ),
            (
                "Beethoven Moonlight Sonata",
                &[
                    "claro de luna beethoven",
                    "moonlight sonata op 27 no 2",
                    "mondscheinsonate beethoven",
                    "beethoven sonata 14",
                    "sonata quasi una fantasia",
                ],
            ),
            (
                "Debussy Clair de lune",
                &[
                    "clair de lune debussy",
                    "claro de luna suite bergamasque debussy",
                ],
            ),
            (
                "Beethoven Fur Elise",
                &[
                    "für elise beethoven",
                    "fur elise beethovn",
                    "fur elise woo 59",
                ],
            ),
            (
                "Bach Toccata and Fugue in D minor",
                &[
                    "tocata y fuga en re menor bwv 565",
                    "bach taccata fugue",
                    "bwV 565 organ",
                ],
            ),
            (
                "Bach Cello Suite 1",
                &[
                    "bach suite para violonchelo numero 1 bwv 1007",
                    "cellosuite nr 1 g dur bach",
                    "bach suite de chelo uno",
                ],
            ),
            (
                "Mozart Eine kleine Nachtmusik",
                &[
                    "mozart serenade 13",
                    "K. 525",
                    "petite musique de nuit mozart",
                ],
            ),
            (
                "Mozart Symphony 40",
                &["mozarts vierzigste sinfonie g moll", "mozart k550"],
            ),
            (
                "Chopin Nocturne Op 9 2",
                &["chopen nocturne op 9 number 2", "chopin nocturne 9 2"],
            ),
            (
                "Chopin Raindrop Prelude",
                &[
                    "preludio gota de lluvia op 28 15 chopin",
                    "chopin prelude op 28 no 15",
                ],
            ),
            (
                "Dvorak Symphony 9",
                &[
                    "sinfonía del nuevo mundo dvorak",
                    "neunte sinfonie aus der neuen welt",
                    "Dvořák op. 95",
                ],
            ),
            (
                "Vivaldi Winter",
                &[
                    "las cuatro estaciones invierno vivaldi",
                    "der winter vivaldi vier jahreszeiten",
                ],
            ),
            (
                "Vivaldi The Four Seasons",
                &["vivaldi four seasons", "las cuatro estaciones vivaldi"],
            ),
            ("Mozart Lacrimosa", &["mozart requiem lacrimosa"]),
        ] {
            for manera in maneras {
                let pieza = leer(manera).unwrap_or_else(|| panic!("no se reconoce «{manera}»"));
                assert_eq!(pieza.nombres()[0], nombre, "{manera}");
                assert!(!pieza.pide_un_trozo(), "{manera}");
            }
        }
    }

    #[test]
    fn las_estaciones_son_las_de_quien_se_dice() {
        for (escrito, nombre) in [
            ("las estaciones de vivaldi", "Vivaldi The Four Seasons"),
            ("vivaldi seasons", "Vivaldi The Four Seasons"),
            ("las estaciones de haydn", "Haydn The Seasons"),
            ("haydn die jahreszeiten", "Haydn The Seasons"),
        ] {
            let suyo = leer(escrito).map(|p| p.nombres());
            assert!(
                suyo.as_ref().is_some_and(|n| n[0] == nombre),
                "{escrito}: {suyo:?}"
            );
        }
        assert!(leer("las estaciones").is_none());
    }

    #[test]
    fn un_movimiento_se_pide_con_su_aire() {
        for (escrito, nombre) in [
            (
                "beethoven 5 allegro con brio first movement",
                "Beethoven symphony 5 allegro",
            ),
            (
                "moonlight sonata movement 3 presto agitato",
                "Beethoven Moonlight Sonata presto",
            ),
            (
                "new world symphony largo second movement",
                "Dvorak Symphony 9 largo",
            ),
            ("bach cello suite 1 prelude", "Bach Cello Suite 1 prelude"),
        ] {
            let pieza = leer(escrito).expect("se reconoce");
            assert!(pieza.pide_un_trozo(), "{escrito}");
            assert!(
                pieza.nombres()[0].eq_ignore_ascii_case(nombre),
                "{escrito}: {:?}",
                pieza.nombres()
            );
        }
    }

    #[test]
    fn lo_que_no_es_musica_clasica_no_lo_parece() {
        for otra in [
            "winter",
            "Carmen",
            "Dracula Bram Stoker",
            "Black Swan 2010",
            "Barber Shop 2",
            "Falla 5",
            "Rodrigo Sorogoyen",
            "Bach",
            "Symphony of the Night",
            "Final Fantasy 9",
            "The Phantom of the Opera",
            "krita 5",
            "1984",
            "Windows 11 pro",
            "la primavera",
        ] {
            assert_eq!(leer(otra), None, "{otra}");
        }
    }

    #[test]
    fn se_distingue_la_obra_sola_de_un_disco_con_varias() {
        for (pedida, titulo, trae) in [
            (
                "beethoven symphony 5",
                "Beethoven - Symphony No.5 in C minor vinyl",
                Trae::Sola,
            ),
            (
                "beethoven symphony 5",
                "Beethoven - Symphony No. 5 - Royal Concertgebouw Orchestra, Erich Kleiber (2013)",
                Trae::Sola,
            ),
            (
                "beethoven symphony 5",
                "Beethoven Symphony No. 5, R. Strauss Ein Heldenleben - Bavarian Radio",
                Trae::ConOtras,
            ),
            (
                "beethoven symphony 5",
                "Beethoven - Piano Concerto No.3, Symphony No.5 - Szell, Gilels",
                Trae::ConOtras,
            ),
            (
                "beethoven symphony 5",
                "Beethoven - Symphonies 5 & 7 - Carlos Kleiber",
                Trae::ConOtras,
            ),
            (
                "beethoven symphony 5",
                "Beethoven: Symphony No. 5 In C Minor, Op. 67 / Leonore Overture No. 3, Op. 72b",
                Trae::ConOtras,
            ),
            (
                "beethoven symphony 5",
                "Beethoven Symphony No. 5 In C Minor Op. 67 I. Allegro Con Brio",
                Trae::Trozo,
            ),
            (
                "beethoven symphony 5",
                "Sinfonía N.º 5, Beethoven, Primer Movimiento Allegro Con Brio",
                Trae::Trozo,
            ),
            (
                "beethoven symphony 5",
                "Beethoven Symphony 5 (karaoke)",
                Trae::Arreglo,
            ),
            (
                "beethoven symphony 5 allegro",
                "Beethoven Symphony No. 5 I. Allegro Con Brio",
                Trae::Sola,
            ),
            (
                "sinfonías de beethoven op 67",
                "Beethoven - Symphonies 5 & 7",
                Trae::Sola,
            ),
            ("mozart requiem", "Mozart - Requiem - Karl Bohm", Trae::Sola),
            (
                "mozart requiem",
                "Mozart: Requiem K.626 - Lacrimosa",
                Trae::Trozo,
            ),
            (
                "moonlight sonata beethoven",
                "Beethoven: Moonlight, Pathetique, Appassionata Sonatas",
                Trae::ConOtras,
            ),
            (
                "vivaldi four seasons",
                "Vivaldi - The Four Seasons (Spring, Summer, Autumn, Winter)",
                Trae::Sola,
            ),
            (
                "vivaldi four seasons",
                "Vivaldi - Four Seasons: Winter",
                Trae::Trozo,
            ),
            (
                "beethoven symphony 9",
                "Beethoven: Symphony No. 9 \"Ode to Joy\"",
                Trae::Sola,
            ),
        ] {
            let pieza = leer(pedida).expect("se reconoce");
            assert_eq!(pieza.trae(titulo), trae, "{pedida}: {titulo}");
        }
    }

    #[test]
    fn quien_dice_quien_la_toca_quiere_esa() {
        for (escrito, nombre) in [
            ("karajan beethoven 5", "Beethoven Symphony 5 karajan"),
            (
                "kevin macleod canon in d",
                "Pachelbel Canon in D kevin macleod",
            ),
            (
                "Brandenburg Concerto No. 3 Bach",
                "Bach concerto 3 brandenburg",
            ),
            ("yo-yo ma bach cello suites", "Bach Cello Suites yo yo ma"),
        ] {
            let nombres = leer(escrito).expect("se reconoce").nombres();
            assert_eq!(nombres[0], nombre, "{escrito}");
            let suya = nombre.rsplit(' ').next().expect("algo dice");
            assert!(
                nombres.iter().all(|n| n.contains(suya)),
                "{escrito}: {nombres:?}"
            );
        }
    }

    #[test]
    fn se_sabe_si_un_titulo_dice_de_quien_es() {
        let pieza = leer("moonlight sonata op 27 no 2").expect("se reconoce");
        assert!(pieza.es_musica());
        assert!(pieza.la_firma("Beethoven \"Moonlight Sonata\"", ""));
        assert!(pieza.la_firma("Moonlight Sonata", "Ludwig van Beethoven"));
        assert!(pieza.la_firma("SONATA IN C SHARP MINOR, OP. 27, NO. 2", ""));
        assert!(!pieza.la_firma("Moonlight S01E16 Sonata 1080p", ""));
        assert!(!leer("swan lake ballet").expect("se reconoce").es_musica());
        let en_video = leer("bolero ravel concert video live").expect("se reconoce");
        assert!(en_video.se_pide_en_video() && !en_video.es_musica());
        assert!(leer("new world symphony").expect("se reconoce").es_musica());
    }

    #[test]
    fn lo_que_no_es_la_obra_sola_se_nota_en_el_titulo() {
        for (pedida, titulo, trae) in [
            (
                "für elise beethoven",
                "Beethoven - Für Elise, Eroica Variationen",
                Trae::ConOtras,
            ),
            (
                "mozart k 525",
                "Mozart - Eine Kleine Nachtmusik / Gran Partita (2010)",
                Trae::ConOtras,
            ),
            (
                "toccata and fugue d minor bach",
                "Helmut Walcha Plays Bach Toccata and Fugue in D Minor Dorian Toccata and Fugue etc",
                Trae::ConOtras,
            ),
            (
                "beethoven sonata 14",
                "Beethoven Piano Sonata 14 Moonlight 378 lossless recordings",
                Trae::ConOtras,
            ),
            (
                "beethoven symphony 5",
                "Beethoven Symphony No. 5 - London Symphony Orchestra",
                Trae::Sola,
            ),
            (
                "dvorak symphony 9",
                "Dvorak - Symphony No. 9, Carnival Overture - San Francisco Symphony",
                Trae::ConOtras,
            ),
            (
                "chopin 24 preludes",
                "Chopin - 24 Preludes, Ballade in F - Ivan Moravec",
                Trae::ConOtras,
            ),
            (
                "bolero ravel",
                "Maurice Ravel - Daphnis et Chloé - Bolero",
                Trae::ConOtras,
            ),
            (
                "bolero ravel",
                "Ravel - Boléro - Berliner Philharmoniker",
                Trae::Sola,
            ),
            (
                "bolero ravel",
                "Rodrigo - Concierto de Aranjuez, Ravel - Bolero - Ana Vidovic",
                Trae::ConOtras,
            ),
            (
                "tchaikovsky waltz of the flowers",
                "Tchaikovsky: Symphony No. 2, Op. 17, Waltz of the Flowers from Nutcracker",
                Trae::ConOtras,
            ),
            (
                "marcha turca mozart",
                "Rondo Alla Turca (Turkish March) On Glass Harp Mozart K 331",
                Trae::Sola,
            ),
            (
                "four seasons vivaldi",
                "Vivaldi: The Four Seasons Recomposed by Max Richter",
                Trae::Arreglo,
            ),
            (
                "beethoven sonata 8",
                "Analysis of Sonata No.8 Op.13 Pathetique by Beethoven",
                Trae::Arreglo,
            ),
            (
                "bach cello suite 1 prelude",
                "Bach Cello Suite No.3 in C major BWV 1009 \"1.Prelude\"",
                Trae::Trozo,
            ),
            (
                "bach cello suite 1 prelude",
                "Bach Cello Suite No. 1 in G - 1. Prelude",
                Trae::Sola,
            ),
        ] {
            let pieza = leer(pedida).expect("se reconoce");
            assert_eq!(pieza.trae(titulo), trae, "{pedida}: {titulo}");
        }
    }

    #[test]
    fn pedido_un_movimiento_va_ese_y_despues_la_obra_entera() {
        let tercero = leer("moonlight sonata movement 3 presto agitato").expect("se reconoce");
        for (titulo, trae) in [
            ("Beethoven - Moonlight Sonata 3rd Movement", Trae::Sola),
            (
                "Beethoven Moonlight Sonata, III. Presto agitato",
                Trae::Sola,
            ),
            (
                "beethoven_-_moonlight_sonata_op_27_no_2_mvt_3.mid",
                Trae::Sola,
            ),
            ("Beethoven Piano Sonata No. 14 'Moonlight'", Trae::ConOtras),
            ("Moonlight Sonata, 1st Movement", Trae::Trozo),
            ("Sonata No. 14 Moonlight I. Adagio sostenuto", Trae::Trozo),
        ] {
            assert_eq!(tercero.trae(titulo), trae, "{titulo}");
        }
        let primero = leer("beethoven 5 allegro con brio first movement").expect("se reconoce");
        for (titulo, trae) in [
            (
                "Beethoven (1770–1827) Symphony No 5 in C-minor, Op 67, First movement: Allegro con brio",
                Trae::Sola,
            ),
            (
                "Beethoven Symphony No.5 in C minor Op.67 \"4.Allegro\" Karajan",
                Trae::Trozo,
            ),
            ("Beethoven - Symphonies Nos. 4 & 5", Trae::ConOtras),
        ] {
            assert_eq!(primero.trae(titulo), trae, "{titulo}");
        }
    }

    #[test]
    fn un_movimiento_no_es_la_obra_entera() {
        for (titulo, es) in [
            ("Beethoven Symphony No. 5 Op. 67 I. Allegro Con Brio", true),
            ("Bach Brandenburg Concerto No. 3, 1st Movement", true),
            ("Bach: Brandenburg Concerto No. 3 1st mvmt", true),
            ("Dvorak Symphony No. 9 - Largo", true),
            (
                "Beethoven - Symphony no. 5, Op. 67 (Victor De Sabata)",
                false,
            ),
            (
                "Symphony No. 5: I. Allegro - II. Andante - III. Scherzo",
                false,
            ),
            ("Allegro ma non troppo", false),
            ("Adagio for Strings", false),
        ] {
            assert_eq!(es_un_movimiento(titulo), es, "{titulo}");
        }
    }

    /// Una línea mal escrita en la lista dejaría de encontrar su obra sin decir nada.
    #[test]
    fn todas_las_de_la_lista_se_encuentran_por_su_nombre() {
        assert!(FAMOSAS.len() > 100);
        for f in FAMOSAS.iter() {
            assert!(
                !como_se_escribe(f.autor).is_empty(),
                "«{}» no es ningún autor",
                f.autor
            );
            if let Some(padre) = f.dentro_de {
                assert!(
                    FAMOSAS
                        .iter()
                        .any(|o| o.autor == f.autor && o.nombre == padre),
                    "{}: no está «{padre}»",
                    f.nombre
                );
            }
            let pieza = leer(&format!("{} {}", f.autor, f.nombre));
            let cual = pieza.and_then(|p| p.famosa).map(|i| FAMOSAS[i].nombre);
            assert_eq!(cual, Some(f.nombre), "{} {}", f.autor, f.nombre);
        }
    }
}

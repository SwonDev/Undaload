//! Lo que se le puede pedir al asistente sobre lo que ya se tiene. Enseñar no toca nada; ordenar propone, y
//! es la persona quien dice que sí viendo cómo quedaría.
//!
//! Lo que se pide con palabras claras («enséñame los cómics», «ordena las series», «qué ocupa más») lo
//! entiende la app, sin modelo: así funciona sin tenerlo y no se confunde con una búsqueda.

use crate::assistant::strip_accents;

/// Un apartado de la Biblioteca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apartado {
    /// Todo lo que hay.
    Todo,
    /// Películas.
    Peliculas,
    /// Series.
    Series,
    /// Vídeos que no son ni una cosa ni la otra.
    Videos,
    /// Música.
    Musica,
    /// Cómics.
    Comics,
    /// Libros.
    Libros,
    /// Imágenes.
    Imagenes,
    /// Programas.
    Programas,
    /// Apps de Android.
    Android,
    /// Texturas, objetos en 3D, tipos de letra…
    Recursos,
    /// Juegos.
    Juegos,
    /// Modelos de IA.
    Modelos,
    /// Documentos.
    Documentos,
    /// Lo que se ha marcado como favorito.
    Favoritos,
    /// Lo de adultos.
    Adultos,
    /// Lo que se ha tirado.
    Papelera,
}

impl Apartado {
    /// Todos, con la palabra con la que los pide el modelo y cómo se dicen.
    const TODOS: [(&'static str, Self, &'static str); 17] = [
        ("all", Self::Todo, "todo lo tuyo"),
        ("movies", Self::Peliculas, "tus películas"),
        ("series", Self::Series, "tus series"),
        ("videos", Self::Videos, "tus vídeos"),
        ("music", Self::Musica, "tu música"),
        ("comics", Self::Comics, "tus cómics"),
        ("books", Self::Libros, "tus libros"),
        ("images", Self::Imagenes, "tus imágenes"),
        ("programs", Self::Programas, "tus programas"),
        ("android", Self::Android, "tus apps de Android"),
        ("resources", Self::Recursos, "tus recursos para crear"),
        ("games", Self::Juegos, "tus juegos"),
        ("models", Self::Modelos, "tus modelos de IA"),
        ("documents", Self::Documentos, "tus documentos"),
        ("favorites", Self::Favoritos, "tus favoritos"),
        ("adult", Self::Adultos, "lo de adultos"),
        ("trash", Self::Papelera, "lo que has tirado"),
    ];

    fn ficha(self) -> &'static (&'static str, Self, &'static str) {
        // Están todos: lo comprueba una prueba.
        Self::TODOS
            .iter()
            .find(|(_, a, _)| *a == self)
            .unwrap_or(&Self::TODOS[0])
    }

    pub(crate) fn leer(palabra: &str) -> Option<Self> {
        let (_, a, _) = Self::TODOS.iter().find(|(p, ..)| *p == palabra)?;
        Some(*a)
    }

    pub(crate) fn como_json(self) -> &'static str {
        self.ficha().0
    }

    /// «tus cómics».
    pub fn dicho(self) -> &'static str {
        self.ficha().2
    }

    /// El que nombra una palabra, ya sin acentos y en minúsculas. En plural: «el libro» es uno concreto.
    fn de_palabra(palabra: &str) -> Option<Self> {
        Some(match palabra {
            "biblioteca" => Self::Todo,
            "peliculas" | "pelis" => Self::Peliculas,
            "series" => Self::Series,
            "videos" => Self::Videos,
            "musica" | "canciones" | "discos" => Self::Musica,
            "comics" | "tebeos" | "mangas" => Self::Comics,
            "libros" | "ebooks" => Self::Libros,
            "imagenes" | "fotos" => Self::Imagenes,
            "programas" | "aplicaciones" | "apps" => Self::Programas,
            "android" => Self::Android,
            "recursos" => Self::Recursos,
            "juegos" | "videojuegos" => Self::Juegos,
            "modelos" => Self::Modelos,
            "documentos" | "pdfs" => Self::Documentos,
            "favoritos" | "favoritas" => Self::Favoritos,
            "adultos" | "porno" => Self::Adultos,
            "papelera" => Self::Papelera,
            _ => return None,
        })
    }
}

/// Lo que se hace con la Biblioteca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnBiblioteca {
    /// Ir a un apartado.
    Ver(Apartado),
    /// Proponer cómo quedarían las carpetas; de todo o solo de una clase.
    Ordenar(Apartado),
    /// Poner en colecciones, por su número, lo que venga numerado.
    PorNumero,
    /// Decir qué ocupa más.
    Espacio,
    /// Buscar archivos repetidos.
    Repetidos,
    /// Borrar para siempre lo que hay en su Papelera.
    Vaciar,
}

impl EnBiblioteca {
    /// Lo que se le dice a la persona.
    pub(crate) fn frase(self) -> String {
        match self {
            Self::Ver(a) => format!("Aquí tienes {}.", a.dicho()),
            Self::Ordenar(a) => {
                format!("¿Ordeno {}? Mira antes cómo quedaría.", a.dicho())
            }
            Self::PorNumero => "Las pongo en colecciones, por su número.".to_owned(),
            Self::Espacio => "Esto es lo que más ocupa.".to_owned(),
            Self::Repetidos => {
                "Miro qué tienes repetido. No se quita nada hasta que elijas.".to_owned()
            }
            Self::Vaciar => "¿Vacío la Papelera? Lo que haya no se podrá recuperar.".to_owned(),
        }
    }

    pub(crate) fn como_json(self) -> String {
        match self {
            Self::Ver(a) => format!(r#"{{"action": "library", "kind": "{}"}}"#, a.como_json()),
            Self::Ordenar(a) => format!(r#"{{"action": "tidy", "kind": "{}"}}"#, a.como_json()),
            Self::PorNumero => r#"{"action": "by_number"}"#.to_owned(),
            Self::Espacio => r#"{"action": "biggest"}"#.to_owned(),
            Self::Repetidos => r#"{"action": "duplicates"}"#.to_owned(),
            Self::Vaciar => r#"{"action": "empty_trash"}"#.to_owned(),
        }
    }

    pub(crate) fn leer(accion: &str, clase: Option<&str>) -> Option<Self> {
        let cual = || clase.map_or(Some(Apartado::Todo), Apartado::leer);
        Some(match accion {
            "library" => Self::Ver(cual()?),
            "tidy" => Self::Ordenar(cual().filter(|a| se_ordena(*a))?),
            "biggest" => Self::Espacio,
            "duplicates" => Self::Repetidos,
            _ => return None,
        })
    }
}

/// Lo tirado no se ordena, y los favoritos no son una carpeta.
fn se_ordena(a: Apartado) -> bool {
    !matches!(a, Apartado::Favoritos | Apartado::Papelera)
}

/// Lo que se recuerda de algo que ya se tiene: de «la escena donde hablan de eclipses», «eclipses». Solo con palabras
/// que hablan de recordarlo: «¿qué peli me recomiendas?» o «la foto de perfil» no preguntan dónde salía nada.
#[must_use]
pub fn lo_que_recuerda(texto: &str) -> Option<String> {
    /// Donde puede salir algo.
    const COSAS: &[&str] = &[
        "pdf",
        "libro",
        "documento",
        "archivo",
        "texto",
        "capitulo",
        "episodio",
        "video",
        "peli",
        "pelicula",
        "documental",
        "foto",
        "imagen",
        "conversacion",
        "charla",
    ];
    /// Un sitio de dentro: con «donde» detrás ya se sabe lo que se busca.
    const SITIOS: &[&str] = &[
        "escena", "momento", "parte", "pagina", "minuto", "trozo", "frase",
    ];
    const RECUERDA: &[&str] = &[
        "salia",
        "salian",
        "sale",
        "salen",
        "hablaba",
        "hablaban",
        "habla",
        "hablan",
        "mencionaba",
        "mencionaban",
        "menciona",
        "mencionan",
        "decia",
        "decian",
        "dice",
        "dicen",
        "ponia",
        "aparecia",
        "aparecian",
        "aparece",
        "aparecen",
        "contaba",
        "contaban",
        "explicaba",
        "explicaban",
        "explica",
        "trataba",
        "citaba",
        "veia",
        "veian",
        "lei",
        "vi",
    ];
    const RELLENO: &[&str] = &[
        "de", "del", "lo", "aquello", "eso", "sobre", "acerca", "que", "se",
    ];

    let palabras: Vec<&str> = texto
        .split_whitespace()
        .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|p| !p.is_empty())
        .collect();
    let llanas: Vec<String> = palabras
        .iter()
        .map(|p| strip_accents(&p.to_lowercase()))
        .collect();
    let en =
        |i: usize, cuales: &[&str]| llanas.get(i).is_some_and(|p| cuales.contains(&p.as_str()));
    let mut i = 0;
    // «¿Cuál era el libro que…?»
    if en(0, &["cual", "como"]) && en(1, &["era", "es", "fue", "se"]) {
        i = 2 + usize::from(en(2, &["llamaba", "llama"]));
    }
    let detras_de_donde = |mut i: usize| {
        if en(i, &["en"]) && en(i + 1, &["la", "el", "los", "las"]) {
            i += 2;
        } else if en(i, &["en"]) {
            i += 1;
        }
        en(i, &["donde", "que", "cual"]).then_some(i + 1)
    };
    let recordado = |i: usize| {
        let i = i + usize::from(en(i, &["se", "me"]));
        en(i, RECUERDA).then_some(i + 1)
    };
    let desde = if en(i, &["donde"]) {
        recordado(i + 1)?
    } else if en(i, &["en"]) && en(i + 1, &["que"]) && (en(i + 2, COSAS) || en(i + 2, SITIOS)) {
        recordado(i + 3)?
    } else {
        i += usize::from(en(i, &["el", "la", "aquel", "aquella", "ese", "esa"]));
        if en(i, SITIOS) {
            let sigue = detras_de_donde(i + 1)?;
            recordado(sigue).unwrap_or(sigue)
        } else if en(i, &["conversacion", "charla"]) && en(i + 1, &["sobre"]) {
            i + 2
        } else if en(i, COSAS) {
            recordado(detras_de_donde(i + 1)?)?
        } else {
            return None;
        }
    };
    let desde = (desde..palabras.len()).find(|i| !en(*i, RELLENO))?;
    let dicho = palabras[desde..].join(" ");
    (dicho.chars().filter(|c| c.is_alphanumeric()).count() >= 3).then_some(dicho)
}

/// Lo que se pide con palabras que solo pueden decir una cosa. Con cualquier otra de por medio («cómics de
/// Mortadelo», «ordena las series por fecha») no se adivina: lo entiende el modelo.
pub fn pedida_en(texto: &str) -> Option<EnBiblioteca> {
    const ENSENAR: &[&str] = &[
        "ensename",
        "ensenar",
        "ensenarme",
        "muestrame",
        "mostrar",
        "mostrarme",
        "ver",
        "abre",
        "abreme",
        "abrir",
        "llevame",
        "ve",
    ];
    const ORDENAR: &[&str] = &[
        "ordena",
        "ordename",
        "ordenar",
        "ordenarme",
        "organiza",
        "organizame",
        "organizar",
    ];
    // Dice que habla de lo suyo: «ver películas», a secas, puede ser buscar una.
    const LO_SUYO: &[&str] = &["lo", "mi", "mis", "el", "la", "los", "las", "tengo"];
    const RELLENO: &[&str] = &[
        "a",
        "al",
        "de",
        "del",
        "en",
        "que",
        "todo",
        "todos",
        "todas",
        "quiero",
        "puedes",
        "podrias",
        "por",
        "favor",
        "he",
        "bajado",
        "descargado",
        "bajados",
        "bajadas",
        "ya",
        "me",
    ];
    let llano = strip_accents(&texto.to_lowercase());
    let dichas: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let hay = |lista: &[&str]| dichas.iter().any(|p| lista.contains(p));
    let solo = |listas: &[&[&str]]| dichas.iter().all(|p| listas.iter().any(|l| l.contains(p)));

    const OCUPA: &[&str] = &["ocupa", "ocupan"];
    const CUANTO: &[&str] = &["mas", "tanto", "demasiado"];
    const COSAS: &[&str] = &[
        "que",
        "es",
        "lo",
        "cual",
        "cuales",
        "son",
        "me",
        "te",
        "el",
        "la",
        "los",
        "las",
        "mi",
        "en",
        "disco",
        "mac",
        "sitio",
        "espacio",
        "cosas",
        "archivos",
        "biblioteca",
        "tengo",
        "dime",
    ];
    if hay(OCUPA) && hay(CUANTO) && solo(&[OCUPA, CUANTO, COSAS]) {
        return Some(EnBiblioteca::Espacio);
    }
    const REPETIDOS: &[&str] = &[
        "repetido",
        "repetidos",
        "repetida",
        "repetidas",
        "duplicado",
        "duplicados",
        "duplicada",
        "duplicadas",
    ];
    const BUSCAR: &[&str] = &["busca", "buscame", "buscar", "hay", "algo"];
    if hay(REPETIDOS) && solo(&[REPETIDOS, BUSCAR, COSAS, ENSENAR, LO_SUYO, RELLENO]) {
        return Some(EnBiblioteca::Repetidos);
    }

    let ordenar = hay(ORDENAR);
    if !ordenar && !hay(ENSENAR) || !hay(LO_SUYO) {
        return None;
    }
    // Lo que se ha bajado también se llama así, y ordenarlo es ordenar la Biblioteca.
    const TODO_JUNTO: &[&str] = &["descargas", "archivos", "carpetas", "carpeta"];
    let mut cuales = Vec::new();
    for p in &dichas {
        if let Some(a) = Apartado::de_palabra(p) {
            cuales.push(a);
        } else if ordenar && TODO_JUNTO.contains(p) {
            cuales.push(Apartado::Todo);
        } else if !solo_palabra(p, &[ENSENAR, ORDENAR, LO_SUYO, RELLENO]) {
            return None;
        }
    }
    // «Los cómics de la biblioteca» habla de los cómics.
    if cuales.len() > 1 {
        cuales.retain(|a| *a != Apartado::Todo);
    }
    // «Las apps de Android» son una sola cosa.
    if cuales.contains(&Apartado::Android) {
        cuales.retain(|a| *a != Apartado::Programas);
    }
    let [cual] = cuales[..] else { return None };
    // «Los modelos» también son los que se exploran para bajar: los de aquí hay que decir que son suyos.
    if cual == Apartado::Modelos && !hay(&["mis", "tengo", "biblioteca", "bajado"]) {
        return None;
    }
    if ordenar {
        se_ordena(cual).then_some(EnBiblioteca::Ordenar(cual))
    } else {
        Some(EnBiblioteca::Ver(cual))
    }
}

fn solo_palabra(p: &str, listas: &[&[&str]]) -> bool {
    listas.iter().any(|l| l.contains(&p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_solo_puede_ser_una_cosa_se_entiende_sin_modelo() {
        use Apartado as A;
        use EnBiblioteca as B;
        for (dicho, es) in [
            ("enséñame los cómics", B::Ver(A::Comics)),
            ("Muéstrame mis películas, por favor", B::Ver(A::Peliculas)),
            ("quiero ver la música que tengo", B::Ver(A::Musica)),
            ("abre la biblioteca", B::Ver(A::Todo)),
            ("Enséñame los libros de mi biblioteca", B::Ver(A::Libros)),
            ("abre la papelera", B::Ver(A::Papelera)),
            ("enséñame lo de adultos", B::Ver(A::Adultos)),
            ("enséñame mis modelos", B::Ver(A::Modelos)),
            ("enséñame las apps de Android", B::Ver(A::Android)),
            ("enséñame los modelos que tengo", B::Ver(A::Modelos)),
            ("ordena las series", B::Ordenar(A::Series)),
            ("¿Puedes organizar mis descargas?", B::Ordenar(A::Todo)),
            ("¿Qué ocupa más?", B::Espacio),
            ("qué es lo que más ocupa en el disco", B::Espacio),
            ("¿tengo algo repetido?", B::Repetidos),
            ("busca archivos duplicados", B::Repetidos),
        ] {
            assert_eq!(pedida_en(dicho), Some(es), "{dicho}");
        }
        for otra in [
            "",
            "cómics de Mortadelo",
            "enséñame los cómics de Mortadelo",
            "ver películas",
            "quiero ver la película Metropolis",
            "abre el libro",
            "ordena las series por fecha",
            "ordena la papelera",
            "enséñame los cómics y los libros",
            "qué ocupa más, Dune o Metropolis",
            "abre los ajustes",
            "enséñame los modelos",
            "busca duplicados de Dune",
        ] {
            assert_eq!(pedida_en(otra), None, "{otra}");
        }
    }

    #[test]
    fn cada_apartado_tiene_su_palabra_y_vuelve_de_ella() {
        for (palabra, a, _) in Apartado::TODOS {
            assert_eq!((a.como_json(), Apartado::leer(palabra)), (palabra, Some(a)));
        }
        assert_eq!(EnBiblioteca::leer("library", Some("/etc")), None);
        assert_eq!(EnBiblioteca::leer("tidy", Some("trash")), None);
        assert_eq!(
            EnBiblioteca::leer("tidy", None),
            Some(EnBiblioteca::Ordenar(Apartado::Todo))
        );
    }

    #[test]
    fn solo_se_busca_en_lo_suyo_lo_que_se_recuerda() {
        for (dicho, esperado) in [
            ("¿Dónde salía aquello de los eclipses?", "los eclipses"),
            ("la escena donde hablan de eclipses", "eclipses"),
            (
                "La escena en la que el robot pierde un brazo",
                "el robot pierde un brazo",
            ),
            ("el PDF que mencionaba tarifas", "tarifas"),
            ("¿En qué página hablan de la gravedad?", "la gravedad"),
            ("¿cuál era el libro que hablaba de ballenas?", "ballenas"),
            ("aquella conversación donde se hablaba de trenes", "trenes"),
            ("¿Dónde leí lo del faro?", "faro"),
            ("aquella conversación sobre trenes", "trenes"),
            ("la foto en la que sale un faro", "un faro"),
        ] {
            assert_eq!(lo_que_recuerda(dicho).as_deref(), Some(esperado), "{dicho}");
        }
        for otra in [
            "¿qué peli me recomiendas para esta noche?",
            "qué libro leo después de Dune",
            "la foto de perfil de WhatsApp",
            "el archivo que bajé ayer no se abre",
            "¿cuándo sale la temporada 3 de Silo?",
            "¿en qué serie sale mañana capítulo nuevo?",
            "¿dónde puedo ver Metropolis?",
            "el libro que quiero es Don Quijote",
            "búscame la película de eclipses",
            "la película donde",
            "enséñame mis libros",
            "hola",
        ] {
            assert_eq!(lo_que_recuerda(otra), None, "{otra}");
        }
    }
}

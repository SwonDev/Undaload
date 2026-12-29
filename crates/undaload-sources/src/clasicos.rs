//! Los libros clásicos se piden por su título en cualquier idioma, y hay mil cosas que se llaman igual: la edición para
//! niños, la guía para el examen, el tomo suelto, el cómic, el estudio de otro. Aquí se sabe qué obra se pide, cómo se
//! llama en cada idioma y qué es de ella cada título.
//!
//! La lista, `clasicos/obras.tsv`, está escrita a mano: quién la firma, en qué idioma se escribió, sus nombres en español, en
//! inglés y en chino, y otras maneras de pedirla. Con `*`, las que solo valen si se dice también de quién es.

use std::sync::LazyLock;

use crate::clasica::parecidas;
use crate::rank;

/// Quién la firma, sus otros apellidos y los nombres de pila con que se le escribe.
const AUTORES: [(&str, &[&str], &[&str]); 47] = [
    ("cervantes", &["塞万提斯"], &["miguel", "saavedra"]),
    ("shakespeare", &["莎士比亚"], &["william"]),
    (
        "conan doyle",
        &["doyle", "柯南"],
        &["arthur", "conan", "sir"],
    ),
    ("poe", &[], &["edgar", "allan"]),
    ("carroll", &[], &["lewis"]),
    ("austen", &[], &["jane"]),
    ("shelley", &[], &["mary", "wollstonecraft"]),
    ("stoker", &[], &["bram"]),
    ("fitzgerald", &[], &["scott", "f"]),
    ("twain", &["clemens"], &["mark"]),
    ("baum", &[], &["frank", "l"]),
    ("grimm", &[], &["jacob", "wilhelm", "hermanos", "brothers"]),
    ("homero", &["homer", "荷马"], &[]),
    ("mccay", &[], &["winsor"]),
    ("outcault", &["奥特考特"], &["richard"]),
    ("luo guanzhong", &["guanzhong", "罗贯中"], &["luo"]),
    ("wu chengen", &["chengen", "cheng", "吴承恩"], &["wu", "en"]),
    ("shi naian", &["naian", "nai", "施耐庵"], &["shi", "an"]),
    ("cao xueqin", &["xueqin", "曹雪芹"], &["cao"]),
    (
        "sun tzu",
        &["tzu", "sunzi", "suntzu", "孙武", "孙子"],
        &["sun"],
    ),
    (
        "dostoievski",
        &["dostoyevsky", "dostoevsky", "dostoevski", "dostoyevski"],
        &["fiodor", "fyodor"],
    ),
    ("tolstoi", &["tolstoy"], &["leon", "leo"]),
    ("flaubert", &[], &["gustave"]),
    ("hugo", &["雨果"], &["victor"]),
    ("dumas", &[], &["alejandro", "alexandre"]),
    ("verne", &[], &["julio", "jules"]),
    ("melville", &[], &["herman"]),
    ("stevenson", &[], &["robert", "louis"]),
    ("wilde", &[], &["oscar"]),
    ("wells", &[], &["h", "g", "hg"]),
    ("dickens", &[], &["charles"]),
    ("bronte", &[], &["emily", "charlotte"]),
    ("swift", &[], &["jonathan"]),
    ("defoe", &[], &["daniel"]),
    ("kafka", &[], &["franz"]),
    ("goethe", &[], &["johann", "wolfgang", "von"]),
    ("dante", &["alighieri"], &[]),
    ("collodi", &[], &["carlo"]),
    ("barrie", &[], &["james", "j", "m"]),
    ("kipling", &[], &["rudyard"]),
    ("galdos", &[], &["benito", "perez"]),
    ("clarin", &["alas"], &["leopoldo"]),
    ("rojas", &[], &["fernando"]),
    ("anonimo", &["anonymous"], &[]),
    ("becquer", &[], &["gustavo", "adolfo"]),
    ("zorrilla", &[], &["jose"]),
    ("andersen", &[], &["hans", "christian"]),
];

/// Lo que dice que se habla de un libro, y no de su película.
const DE_LIBRO: [&str; 24] = [
    "libro",
    "libros",
    "book",
    "books",
    "novela",
    "novel",
    "epub",
    "pdf",
    "mobi",
    "ebook",
    "text",
    "texto",
    "tomo",
    "tome",
    "vol",
    "volume",
    "volumen",
    "edition",
    "edicion",
    "translated",
    "translation",
    "traduccion",
    "acto",
    "capitulo",
];

/// Lo que solo se dice de lo que se lee.
const DE_CUENTOS: [&str; 7] = [
    "cuentos",
    "relatos",
    "tales",
    "stories",
    "ilustrada",
    "ilustrado",
    "illustrated",
];

/// Lo que se añade a una petición sin que diga nada.
const RELLENO: [&str; 27] = [
    "completo",
    "completa",
    "completos",
    "complete",
    "full",
    "entero",
    "original",
    "gratis",
    "free",
    "sin",
    "tilde",
    "tildes",
    "orden",
    "version",
    "ilustrada",
    "ilustrado",
    "illustrated",
    "scans",
    "scan",
    "strip",
    "strips",
    "newspaper",
    "tira",
    "tiras",
    "collection",
    "coleccion",
    "todo",
];

const DE_COMIC: [&str; 11] = [
    "comic",
    "comics",
    "manga",
    "graphic",
    "grafica",
    "cbr",
    "cbz",
    "tebeo",
    "historieta",
    "webcomic",
    "manhwa",
];

const DE_AUDIO: [&str; 12] = [
    "audiobook",
    "audiobooks",
    "audiolibro",
    "audiolibros",
    "librivox",
    "binaural",
    "unabridged",
    "narrado",
    "narrada",
    "narrated",
    "mp3",
    "m4b",
];

const INFANTIL: [&str; 24] = [
    "ninos",
    "ninas",
    "kids",
    "children",
    "childrens",
    "infantil",
    "infantiles",
    "juvenil",
    "adolescentes",
    "jovenes",
    "adaptado",
    "adaptada",
    "adaptacion",
    "adaptation",
    "adapted",
    "abridged",
    "abreviada",
    "retold",
    "easy",
    "graded",
    "escolar",
    "simplified",
    "pictures",
    "colorear",
];

const DE_ESTUDIO: [&str; 48] = [
    "guide",
    "guia",
    "study",
    "studies",
    "estudio",
    "estudios",
    "analysis",
    "analisis",
    "comentario",
    "comentarios",
    "commentary",
    "companion",
    "critical",
    "critica",
    "criticism",
    "notes",
    "sparknotes",
    "cliffsnotes",
    "cliffs",
    "essays",
    "essay",
    "ensayo",
    "ensayos",
    "introduction",
    "introduccion",
    "resumen",
    "summary",
    "teaching",
    "teacher",
    "workbook",
    "vocabulary",
    "handbook",
    "encyclopedia",
    "enciclopedia",
    "diccionario",
    "understanding",
    "interpretation",
    "interpretations",
    "readings",
    "annotated",
    "making",
    "cookbook",
    "lectores",
    "investigacion",
    "evolution",
    "evolucion",
    "reception",
    "recepcion",
];

const VARIAS: [&str; 18] = [
    "collection",
    "coleccion",
    "obras",
    "works",
    "antologia",
    "anthology",
    "novels",
    "novelas",
    "boxset",
    "library",
    "biblioteca",
    "pack",
    "books",
    "libros",
    "otros",
    "otras",
    "other",
    "poemas",
];

/// Lo mismo, en chino.
const EN_CHINO: [(&str, Quiere); 13] = [
    ("儿童", Quiere::Infantil),
    ("兒童", Quiere::Infantil),
    ("少儿", Quiere::Infantil),
    ("青少", Quiere::Infantil),
    ("绘本", Quiere::Infantil),
    ("连环画", Quiere::Comic),
    ("漫画", Quiere::Comic),
    ("有声", Quiere::Audio),
    ("研究", Quiere::Estudio),
    ("导读", Quiere::Estudio),
    ("解读", Quiere::Estudio),
    ("赏析", Quiere::Estudio),
    ("笔记", Quiere::Estudio),
];

/// Lo que se quiere de la obra, o lo que es un título suyo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiere {
    Texto,
    /// Una versión para niños, o abreviada.
    Infantil,
    /// Lo que otro ha escrito sobre ella.
    Estudio,
    Comic,
    Audio,
}

/// Lo que se sabe de un resultado.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fila<'a> {
    pub titulo: &'a str,
    pub autor: Option<&'a str>,
    /// El que dice su fuente: «es», «en», «zh» u otro. Nada si no lo dice.
    pub idioma: Option<&'a str>,
    /// Es una grabación, aunque su título no lo diga.
    pub leido: bool,
}

#[derive(Debug)]
struct Obra {
    autor: &'static str,
    /// En el que se escribió.
    original: &'static str,
    /// En español, en inglés y en chino.
    nombres: [&'static str; 3],
    otros: Vec<Nombre>,
    es_un_comic: bool,
}

#[derive(Debug)]
struct Nombre {
    escrito: &'static str,
    palabras: Vec<String>,
    con_autor: bool,
}

const IDIOMAS: [&str; 3] = ["es", "en", "zh"];

static OBRAS: LazyLock<Vec<Obra>> = LazyLock::new(|| {
    include_str!("clasicos/obras.tsv")
        .lines()
        .filter_map(|linea| {
            let mut campos = linea.split('\t');
            let (autor, original) = (campos.next()?, campos.next()?);
            let nombres = [campos.next()?, campos.next()?, campos.next()?];
            let otros = campos.next().unwrap_or_default().split(';');
            let otros: Vec<&'static str> = otros.collect();
            // «Emma*»: su nombre es tan corriente que solo no dice nada.
            let corriente = |n: &str| otros.iter().any(|o| o.strip_suffix('*') == Some(n));
            let otros = nombres
                .into_iter()
                .chain(otros.iter().copied())
                .filter(|n| !n.is_empty())
                .map(|n| Nombre {
                    con_autor: n.ends_with('*') || corriente(n),
                    escrito: n.trim_end_matches('*'),
                    palabras: palabras_de(n.trim_end_matches('*')),
                })
                .collect();
            Some(Obra {
                autor,
                original,
                nombres,
                otros,
                es_un_comic: matches!(autor, "mccay" | "outcault"),
            })
        })
        .collect()
});

/// Cómo se escriben los nombres que se conocen, para corregir una letra que baila.
pub fn escritos() -> impl Iterator<Item = &'static str> {
    OBRAS.iter().flat_map(|o| o.otros.iter().map(|n| n.escrito))
}

/// Un clásico, y lo que se quiere de él.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Libro {
    obra: usize,
    quiere: Quiere,
    tomo: Option<u32>,
    /// El que se pide, si se dice.
    idioma: Option<&'static str>,
    seguro: bool,
}

/// Qué clásico se pide con `texto`. Nada si lleva algo que no es de él: «Dracula 1931 Bela Lugosi» es una película.
#[must_use]
pub fn leer(texto: &str) -> Option<Libro> {
    if en_chino(texto) {
        return leer_en_chino(texto);
    }
    let palabras = palabras_de(texto);
    let habla_de_libros = palabras.iter().any(|p| {
        let p = p.as_str();
        [&DE_LIBRO[..], &DE_AUDIO, &INFANTIL, &DE_CUENTOS]
            .iter()
            .any(|l| l.contains(&p))
    });
    let (obra, suyas) = OBRAS
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            let firmada = palabras.iter().any(|p| firma(p, o.autor, true));
            // «Sherlock Holmes» son muchas cosas; «Sherlock Holmes epub», no.
            let vale = |n: &Nombre| {
                let otra = |p: &String| firma(p, o.autor, true) && !n.palabras.contains(p);
                !n.con_autor || habla_de_libros || palabras.iter().any(otra)
            };
            let mejor = o
                .otros
                .iter()
                .filter(|n| vale(n))
                .filter(|n| !n.palabras.is_empty() && lleva_todas(&palabras, &n.palabras))
                .max_by_key(|n| n.palabras.len())?;
            Some((i, mejor, firmada))
        })
        .max_by_key(|(i, n, firmada)| {
            (
                n.palabras.len() + usize::from(*firmada),
                std::cmp::Reverse(*i),
            )
        })
        .map(|(i, n, _)| (i, &n.palabras))?;
    let o = &OBRAS[obra];
    let resto: Vec<&str> = palabras
        .iter()
        .map(String::as_str)
        .filter(|p| !suyas.iter().any(|s| s == p || casi(s, p, suyas.len())))
        .collect();
    let firmada = palabras.iter().any(|p| firma(p, o.autor, true));
    let dice = |lista: &[&str]| resto.iter().any(|p| lista.contains(p));
    let cifra = |p: &str| p.parse::<u32>().ok();
    // «Alice in Wonderland 1915» es una película; «Frankenstein 1818» no puede serlo.
    let hasta = if o.es_un_comic || dice(&DE_LIBRO) || dice(&["original"]) {
        1930
    } else {
        1890
    };
    let antiguo = |p: &str| cifra(p).is_some_and(|a| (1400..=hasta).contains(&a));
    let de_la_peticion = |p: &&str| {
        firma(p, o.autor, true)
            || de_pila(p, o.autor)
            || [&DE_LIBRO[..], &RELLENO, &DE_COMIC, &DE_AUDIO, &INFANTIL].iter().any(|l| l.contains(p))
            || idioma_dicho(p).is_some()
            || antiguo(p)
            || cifra(p).is_some_and(|n| n < 100) && dice(&DE_LIBRO)
            // «Don Quixote, de la Mancha»: de otro de sus nombres.
            || o.otros.iter().any(|n| n.palabras.iter().any(|s| s == p))
    };
    if !resto.iter().all(de_la_peticion) {
        return None;
    }
    let quiere = if dice(&INFANTIL) {
        Quiere::Infantil
    } else if dice(&DE_AUDIO) {
        Quiere::Audio
    } else if dice(&DE_COMIC) || o.es_un_comic {
        Quiere::Comic
    } else {
        Quiere::Texto
    };
    Some(Libro {
        obra,
        quiere,
        tomo: que_tomo(texto),
        idioma: resto.iter().find_map(|p| idioma_dicho(p)),
        seguro: firmada
            || dice(&DE_LIBRO)
            || dice(&INFANTIL)
            || resto.iter().any(|p| antiguo(p))
            // «Cuentos de Grimm» y «Alicia ilustrada» no son una película.
            || palabras.iter().any(|p| DE_CUENTOS.contains(&p.as_str())),
    })
}

fn leer_en_chino(texto: &str) -> Option<Libro> {
    const RELLENO: [&str; 11] = [
        "第",
        "册",
        "回",
        "篇",
        "电子书",
        "电子版",
        "全本",
        "全集",
        "小说",
        "epub",
        "audiobook",
    ];
    let junto = sin_huecos(texto);
    let (obra, nombre) = OBRAS
        .iter()
        .enumerate()
        .flat_map(|(i, o)| o.otros.iter().map(move |n| (i, sin_huecos(n.escrito))))
        .filter(|(_, n)| en_chino(n) && junto.contains(n.as_str()))
        .max_by_key(|(i, n)| (n.chars().count(), std::cmp::Reverse(*i)))?;
    let mut resto = junto.replacen(&nombre, "", 1);
    let dicho = EN_CHINO.iter().find(|(p, _)| resto.contains(p));
    let tomo = resto
        .contains('册')
        .then(|| resto.chars().find_map(cifra_china))
        .flatten();
    let seguro = !resto.is_empty();
    for p in RELLENO.iter().chain(EN_CHINO.iter().map(|(p, _)| p)) {
        resto = resto.replace(p, "");
    }
    resto.retain(|c| cifra_china(c).is_none() && !"版本书書的 ".contains(c));
    let autor = OBRAS[obra].autor;
    let suyo = AUTORES
        .iter()
        .filter(|(a, ..)| *a == autor)
        .flat_map(|(_, otros, _)| otros.iter());
    for apellido in suyo {
        resto = resto.replace(apellido, "");
    }
    resto.is_empty().then_some(Libro {
        obra,
        quiere: dicho.map_or(
            if OBRAS[obra].es_un_comic {
                Quiere::Comic
            } else {
                Quiere::Texto
            },
            |(_, q)| *q,
        ),
        tomo,
        idioma: Some("zh"),
        seguro,
    })
}

impl Libro {
    /// ¿Se pide el libro, y no lo que se llame así?
    #[must_use]
    pub fn es_seguro(&self) -> bool {
        self.seguro
    }

    /// Cómo se llama, primero en el idioma que se pide o en el de la app, y después en el suyo y en los demás. Los que van en
    /// chino, solo si es el que se quiere: las fuentes en otras letras no lo entienden.
    #[must_use]
    pub fn nombres(&self, de_la_app: &str) -> Vec<String> {
        let o = &OBRAS[self.obra];
        let quiere = self.idioma.unwrap_or(corto(de_la_app));
        let mut salen: Vec<String> = Vec::new();
        for idioma in [quiere, o.original, "en", "es"] {
            let Some(i) = IDIOMAS.iter().position(|x| *x == idioma) else {
                continue;
            };
            let nombre = o.nombres[i];
            let vale = !nombre.is_empty() && (!en_chino(nombre) || quiere == "zh");
            if vale && !salen.iter().any(|n| n.eq_ignore_ascii_case(nombre)) {
                salen.push(nombre.to_owned());
            }
        }
        salen
    }

    /// ¿Se llama así ese título, en cualquiera de sus idiomas?
    #[must_use]
    pub fn la_nombra(&self, titulo: &str) -> bool {
        self.con_que_nombre(titulo, &palabras_de(titulo)).is_some()
    }

    /// El sitio del nombre con que la llama.
    fn con_que_nombre(&self, titulo: &str, palabras: &[String]) -> Option<usize> {
        let o = &OBRAS[self.obra];
        if en_chino(titulo) {
            let junto = sin_huecos(titulo);
            return o
                .otros
                .iter()
                .position(|n| en_chino(n.escrito) && junto.contains(&sin_huecos(n.escrito)));
        }
        let firmada = palabras.iter().any(|p| firma(p, o.autor, false));
        let suyos = || {
            let vale = move |n: &Nombre| firmada || !n.con_autor;
            o.otros
                .iter()
                .enumerate()
                .filter(move |(_, n)| vale(n) && !n.palabras.is_empty())
        };
        let casa = |n: &Nombre| n.palabras.iter().all(|p| palabras.contains(p));
        suyos()
            .filter(|(_, n)| casa(n))
            .max_by_key(|(i, n)| (n.palabras.len(), std::cmp::Reverse(*i)))
            .map(|(i, _)| i)
    }

    /// El puesto de un título entre los suyos: cuanto menos, antes. Primero lo que se quiere; dentro de eso, el idioma, y
    /// después, la que no dice más que su nombre y quién la firma.
    #[must_use]
    pub fn puesto(&self, fila: &Fila<'_>, de_la_app: &str) -> u8 {
        /// Detrás de todo lo que es suyo.
        const NO_ES_SUYO: u8 = 60;
        let palabras = palabras_de(fila.titulo);
        let Some(nombre) = self.con_que_nombre(fila.titulo, &palabras) else {
            return NO_ES_SUYO;
        };
        let nombre = &OBRAS[self.obra].otros[nombre];
        6 * self.que_trae(fila, &palabras, nombre)
            + 2 * self.en_que_idioma(fila, nombre, corto(de_la_app))
            + u8::from(!self.sin_nada_mas(fila, &palabras))
    }

    /// La misma obra, leída en voz alta.
    #[must_use]
    pub fn para_oir(mut self) -> Self {
        self.quiere = Quiere::Audio;
        self
    }

    /// ¿Es algo que comparten varias del mismo, como «Sherlock Holmes»?
    fn es_de_varias(&self, nombre: &Nombre) -> bool {
        let suyos = OBRAS[self.obra].nombres;
        nombre.con_autor && !suyos.contains(&nombre.escrito)
    }

    /// ¿No dice más que cómo se llama, quién la firma y en qué viene? «John Barrymore in Hamlet» dice algo más.
    fn sin_nada_mas(&self, fila: &Fila<'_>, palabras: &[String]) -> bool {
        let o = &OBRAS[self.obra];
        if en_chino(fila.titulo) {
            return self.casi_solo_su_nombre(fila.titulo);
        }
        let autor = palabras_de(fila.autor.unwrap_or_default());
        palabras.iter().all(|p| {
            let s = p.as_str();
            s.len() < 3
                || s.starts_with(|c: char| c.is_ascii_digit())
                || o.otros.iter().any(|n| n.palabras.contains(p))
                || firma(s, o.autor, false)
                || de_pila(s, o.autor)
                || autor.contains(p)
                || idioma_dicho(s).is_some()
                || [&DE_LIBRO[..], &RELLENO, &DE_COMIC, &DE_AUDIO, &INFANTIL]
                    .iter()
                    .any(|l| l.contains(&s))
        })
    }

    /// Lo mismo, en chino: «爱丽丝漫游奇境记» lo es, y «穿越傲慢与偏见，女配夏洛特烦恼», no.
    fn casi_solo_su_nombre(&self, titulo: &str) -> bool {
        /// «小说», «全集».
        const SOBRAN: usize = 2;
        if que_tomo_en_chino(titulo).is_some() {
            return false;
        }
        let o = &OBRAS[self.obra];
        let mut resto = sin_huecos(titulo);
        let suyos = AUTORES.iter().filter(|(a, ..)| *a == o.autor);
        let suyos = suyos.flat_map(|(_, otros, _)| otros.iter().copied());
        let nombres = o.otros.iter().map(|n| n.escrito).chain(suyos);
        let mut nombres: Vec<String> = nombres.filter(|n| en_chino(n)).map(sin_huecos).collect();
        nombres.sort_by_key(|n| std::cmp::Reverse(n.len()));
        for n in nombres {
            resto = resto.replace(&n, "");
        }
        resto.chars().filter(|c| es_chino(*c)).count() <= SOBRAN
    }

    fn que_trae(&self, fila: &Fila<'_>, palabras: &[String], nombre: &Nombre) -> u8 {
        let o = &OBRAS[self.obra];
        let titulo = fila.titulo;
        let es = self.que_es(fila, palabras);
        if es != self.quiere {
            // Quien quiere la de niños y no la hay tiene la entera antes que un estudio.
            return match es {
                Quiere::Texto => 4,
                Quiere::Infantil => 5,
                Quiere::Audio => 6,
                Quiere::Comic => 7,
                Quiere::Estudio => 8,
            };
        }
        // Sin pedir ninguno, media obra en chino vale más que entera en otro idioma.
        let en_chino = || que_tomo_en_chino(titulo).filter(|_| self.tomo.is_some());
        let dicho = que_tomo(titulo).or_else(en_chino);
        let con_otras = || {
            let del_nombre = |p: &str| o.otros.iter().any(|n| n.palabras.iter().any(|s| s == p));
            palabras
                .iter()
                .any(|p| VARIAS.contains(&p.as_str()) && !del_nombre(p))
                || OBRAS
                    .iter()
                    .enumerate()
                    .any(|(i, otra)| i != self.obra && otra.nombra_ademas(palabras, o))
        };
        match (self.tomo, dicho) {
            (Some(pedido), Some(dicho)) if pedido == dicho => 0,
            (Some(_), None) => 1,
            (None, None) if con_otras() => 2,
            // «The Return of Sherlock Holmes» también es suyo, y es otro.
            (None, None) if self.es_de_varias(nombre) => 1,
            (None, None) => 0,
            (_, Some(_)) => 3,
        }
    }

    fn que_es(&self, fila: &Fila<'_>, palabras: &[String]) -> Quiere {
        let o = &OBRAS[self.obra];
        let del_nombre = |p: &str| o.otros.iter().any(|n| n.palabras.iter().any(|s| s == p));
        let dice = |lista: &[&str]| {
            palabras
                .iter()
                .any(|p| lista.contains(&p.as_str()) && !del_nombre(p))
        };
        if let Some((_, q)) = EN_CHINO.iter().find(|(p, _)| fila.titulo.contains(p)) {
            return *q;
        }
        if fila.leido || dice(&DE_AUDIO) {
            return Quiere::Audio;
        }
        // «Official Comics Adaptation» es un cómic, y no una versión para niños.
        if dice(&DE_COMIC) && !o.es_un_comic {
            return Quiere::Comic;
        }
        if dice(&INFANTIL) {
            return Quiere::Infantil;
        }
        if dice(&DE_ESTUDIO) || fila.autor.is_some_and(|a| !o.firmada_por(a)) {
            return Quiere::Estudio;
        }
        if o.es_un_comic {
            return Quiere::Comic;
        }
        Quiere::Texto
    }

    /// El que se quiere, el suyo o el que no se sabe, y los demás.
    fn en_que_idioma(&self, fila: &Fila<'_>, nombre: &Nombre, de_la_app: &str) -> u8 {
        let titulo = fila.titulo;
        let o = &OBRAS[self.obra];
        let quiere = self.idioma.unwrap_or(de_la_app);
        let por_su_nombre = || {
            let suyo = &nombre.palabras;
            // «Hamlet» se llama igual en dos idiomas, y no dice en cuál está; «Drácula», con su tilde, sí.
            let iguales = || (0..3).filter(|i| palabras_de(o.nombres[*i]) == *suyo);
            let uno = match iguales().count() {
                1 => iguales().next(),
                _ => iguales().find(|i| {
                    let n = o.nombres[*i].to_lowercase();
                    !n.is_ascii() && titulo.to_lowercase().contains(&n)
                }),
            }?;
            Some(IDIOMAS[uno])
        };
        let suyo = if en_chino(titulo) {
            Some("zh")
        } else {
            fila.idioma.or_else(por_su_nombre)
        };
        match suyo {
            Some(i) if i == quiere => 0,
            Some(i) if i == o.original => 1,
            None => 1,
            Some(_) => 2,
        }
    }
}

impl Obra {
    /// ¿La nombra también un título que ya nombra `otra`, sin que sea parte del nombre de esa?
    fn nombra_ademas(&self, palabras: &[String], otra: &Self) -> bool {
        self.otros
            .iter()
            .filter(|n| !n.con_autor && !n.palabras.is_empty())
            .any(|n| {
                let suyo = n
                    .palabras
                    .iter()
                    .any(|p| !otra.otros.iter().any(|o| o.palabras.contains(p)));
                suyo && n.palabras.iter().all(|p| palabras.contains(p))
            })
    }

    fn firmada_por(&self, autor: &str) -> bool {
        // De las que no se sabe de quién son, y de las que se firman en otras letras, no se juzga.
        self.autor == "anonimo"
            || self.original == "zh"
            || en_chino(autor)
            || palabras_de(autor)
                .iter()
                .any(|p| firma(p, self.autor, false))
            || matches!(palabras_de(autor).as_slice(), [p] if p == "anonimo" || p == "anonymous" || p == "various")
            || palabras_de(autor).is_empty()
    }
}

fn corto(idioma: &str) -> &'static str {
    IDIOMAS
        .into_iter()
        .find(|i| idioma.starts_with(i))
        .unwrap_or("en")
}

fn idioma_dicho(palabra: &str) -> Option<&'static str> {
    Some(match palabra {
        "espanol" | "castellano" | "spanish" => "es",
        "ingles" | "english" => "en",
        "chino" | "chinese" => "zh",
        _ => return None,
    })
}

/// ¿Es el apellido de quien la firma? Con `a_ojo`, aunque lleve una letra mal.
fn firma(palabra: &str, autor: &str, a_ojo: bool) -> bool {
    AUTORES
        .iter()
        .filter(|(a, ..)| *a == autor)
        .any(|(a, otros, _)| {
            let apellido = a.rsplit(' ').next().unwrap_or(a);
            apellido == palabra || otros.contains(&palabra) || a_ojo && parecidas(apellido, palabra)
        })
}

fn de_pila(palabra: &str, autor: &str) -> bool {
    AUTORES
        .iter()
        .any(|(a, _, pila)| *a == autor && pila.contains(&palabra))
}

/// Las palabras que dicen algo, sin las de relleno ni la «s» de «Grimm's».
fn palabras_de(texto: &str) -> Vec<String> {
    let mut salen = rank::palabras_clave(texto);
    salen.retain(|p| !matches!(p.as_str(), "s" | "del" | "di" | "und"));
    salen
}

fn lleva_todas(tiene: &[String], pide: &[String]) -> bool {
    pide.iter()
        .all(|p| tiene.iter().any(|t| t == p || casi(p, t, pide.len())))
}

/// La misma con una letra mal. Con una sola palabra corta sería casualidad.
fn casi(una: &str, otra: &str, de_cuantas: usize) -> bool {
    parecidas(una, otra)
        || de_cuantas > 1 && una.len().min(otra.len()) > 4 && crate::clasica::a_una_letra(una, otra)
}

fn que_tomo(texto: &str) -> Option<u32> {
    // «Pride and Prejudice [1/2]»: media novela.
    let de_cuantos = texto.split('[').skip(1).find_map(|t| {
        let (n, de) = t.split_once(']')?.0.split_once('/')?;
        let (n, de) = (n.parse().ok()?, de.parse::<u32>().ok()?);
        (de > 1).then_some(n)
    });
    if de_cuantos.is_some() {
        return de_cuantos;
    }
    const TOMO: [&str; 11] = [
        "v", "t", "tomo", "tome", "vol", "volume", "volumen", "part", "parte", "band", "libro",
    ];
    // Con todas: «Tomo I» perdería su «I».
    rank::tokens(texto).windows(2).find_map(|p| {
        let n = p[1].parse::<u32>().ok().or_else(|| {
            if p[1] == "i" {
                Some(1)
            } else {
                rank::de_romano(&p[1])
            }
        })?;
        (TOMO.contains(&p[0].as_str()) && n < 100).then_some(n)
    })
}

/// «第三册», y «上», «中» y «下», que son la primera parte, la de en medio y la última.
fn que_tomo_en_chino(titulo: &str) -> Option<u32> {
    let junto = sin_huecos(titulo);
    if junto.contains('册')
        && let Some(n) = junto.chars().find_map(cifra_china)
    {
        return Some(n);
    }
    let fin =
        junto.trim_end_matches(|c: char| !c.is_alphabetic() || matches!(c, '册' | '卷' | '部'));
    ["上", "中", "下"]
        .iter()
        .position(|p| en_chino(&junto) && fin.ends_with(p))
        .and_then(|i| u32::try_from(i + 1).ok())
}

fn en_chino(texto: &str) -> bool {
    texto.chars().any(es_chino)
}

fn es_chino(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

fn sin_huecos(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '・' | '.' | '-'))
        .collect::<String>()
        .to_lowercase()
}

fn cifra_china(c: char) -> Option<u32> {
    "一二三四五六七八九十"
        .chars()
        .position(|x| x == c)
        .and_then(|i| u32::try_from(i + 1).ok())
        .or_else(|| c.to_digit(10))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_sabe_que_libro_es_en_cualquier_idioma() {
        for (nombre, maneras) in [
            (
                "Don Quijote de la Mancha",
                &[
                    "el quijote para niños",
                    "don quijote epub",
                    "don quijte",
                    "唐吉诃德",
                    "don quijote sin tildes",
                ][..],
            ),
            (
                "Alicia en el país de las maravillas",
                &[
                    "alicia en el pais",
                    "alice in wonderland",
                    "alicia para niños",
                    "爱丽丝漫游奇境",
                ],
            ),
            (
                "Orgullo y prejuicio",
                &["orgullo y perjuicio", "pride prejudice audiobook"],
            ),
            (
                "El gran Gatsby",
                &[
                    "great gatsy",
                    "gatsby en español",
                    "el gran gatsby original 1925",
                ],
            ),
            (
                "Romance de los Tres Reinos",
                &["sanguo yanyi", "three kingdoms complete"],
            ),
            (
                "Sueño en el pabellón rojo",
                &["hong lou meng", "story of the stone"],
            ),
            (
                "El arte de la guerra",
                &["suntzu", "the art of war sun tzu"],
            ),
            ("Little Nemo", &["litle nemo", "little nemo 1905"]),
        ] {
            for manera in maneras {
                let libro = leer(manera).unwrap_or_else(|| panic!("no se reconoce «{manera}»"));
                let en_espanol = OBRAS[libro.obra].nombres[0];
                assert_eq!(en_espanol, nombre, "{manera}");
            }
        }
    }

    #[test]
    fn una_pelicula_o_un_juego_no_son_el_libro() {
        for otra in [
            "dracula 1931 bela lugosi",
            "alice in wonderland 1915",
            "alice madness returns",
            "sherlock holmes",
            "emma",
            "el proceso de nuremberg",
            "assassins creed odyssey",
            "three kingdoms total war",
            "the raven 2012",
            "buscando a nemo",
            "grimm",
        ] {
            assert_eq!(leer(otra), None, "{otra}");
        }
    }

    #[test]
    fn se_pregunta_primero_en_el_idioma_de_la_app_o_en_el_que_se_pide() {
        let nombres = |texto: &str, app: &str| leer(texto).expect("se reconoce").nombres(app);
        assert_eq!(
            nombres("pride and prejudice", "es")[0],
            "Orgullo y prejuicio"
        );
        assert_eq!(
            nombres("orgullo y prejuicio", "en")[0],
            "Pride and Prejudice"
        );
        assert_eq!(nombres("dream of the red chamber", "zh-Hans")[0], "红楼梦");
        assert_eq!(nombres("don quijote en ingles", "es")[0], "Don Quixote");
        // En español no se pregunta en chino a quien no lo entiende.
        assert!(
            nombres("journey to the west", "es")
                .iter()
                .all(|n| !en_chino(n))
        );
    }

    fn orden(pedido: &str, app: &str, filas: &[Fila<'static>]) -> Vec<&'static str> {
        let libro = leer(pedido).expect("se reconoce");
        let mut filas = filas.to_vec();
        filas.sort_by_key(|f| libro.puesto(f, app));
        filas.into_iter().map(|f| f.titulo).collect()
    }

    const fn fila(
        titulo: &'static str,
        autor: Option<&'static str>,
        idioma: Option<&'static str>,
    ) -> Fila<'static> {
        Fila {
            titulo,
            autor,
            idioma,
            leido: false,
        }
    }

    #[test]
    fn primero_la_obra_y_en_el_idioma_que_toca() {
        let filas = [
            fila("Don Quijote de la Mancha [CRG].cbr", None, None),
            fila(
                "El ideal de justicia de Don Quijote de la Mancha — Adolfo Pons",
                Some("Adolfo Pons"),
                Some("es"),
            ),
            fila(
                "The Count of Monte Cristo & Don Quixote - Dumas, Cervantes",
                None,
                None,
            ),
            fila("Don Quijote de la Mancha para niños", None, Some("es")),
            fila("Don Quixote - Miguel De Cervantes", None, Some("en")),
            fila(
                "Don Quijote de la Mancha — Miguel de Cervantes Saavedra",
                Some("Miguel de Cervantes Saavedra"),
                Some("es"),
            ),
        ];
        let en_espanol = orden("don quijote", "es", &filas);
        assert_eq!(
            en_espanol[..3],
            [filas[5].titulo, filas[4].titulo, filas[2].titulo]
        );
        assert_eq!(orden("don quijote", "en", &filas)[0], filas[4].titulo);
        assert_eq!(
            orden("don quijote en ingles", "es", &filas)[0],
            filas[4].titulo
        );
        assert_eq!(
            orden("el quijote para niños", "es", &filas)[..2],
            [filas[3].titulo, filas[5].titulo]
        );
    }

    #[test]
    fn el_tomo_que_se_pide_va_delante_y_si_no_se_pide_detras() {
        let filas = [
            fila("Journey to the West, Volume 1", None, None),
            fila("Journey to the West, Volume 3", None, None),
            fila("Journey to the West — Wu Cheng'en", None, None),
        ];
        assert_eq!(
            orden("journey to the west", "en", &filas)[0],
            filas[2].titulo
        );
        assert_eq!(
            orden("journey to the west volume 3", "en", &filas)[..2],
            [filas[1].titulo, filas[2].titulo]
        );
    }

    #[test]
    fn en_chino_tambien_se_distingue_la_obra_de_un_tomo_y_de_un_estudio() {
        let filas = [
            fila("三国演义 上", None, None),
            fila("三国演义研究", None, None),
            fila("穿越三国演义，我是大英雄关云长", None, None),
            fila("三国演义 儿童版", None, None),
            fila("三国演义", None, None),
        ];
        assert_eq!(orden("三国演义", "zh-Hans", &filas)[0], "三国演义");
        assert_eq!(
            orden("三国演义 儿童版", "zh-Hans", &filas)[0],
            "三国演义 儿童版"
        );
        assert_eq!(orden("三国演义", "zh-Hans", &filas)[4], "三国演义研究");
    }

    #[test]
    fn el_que_se_escucha_solo_va_delante_si_se_pide() {
        let mut leido = fila("Drácula", None, Some("es"));
        leido.leido = true;
        let filas = [leido, fila("Drácula - Bram Stoker.epub", None, None)];
        assert_eq!(orden("dracula libro", "es", &filas)[0], filas[1].titulo);
        assert_eq!(
            orden("dracula audiolibro", "es", &filas)[0],
            filas[0].titulo
        );
    }

    #[test]
    fn todos_los_de_la_lista_se_encuentran_por_su_nombre() {
        assert!(OBRAS.len() > 70);
        for (i, o) in OBRAS.iter().enumerate() {
            assert!(
                AUTORES.iter().any(|(a, ..)| *a == o.autor),
                "«{}» no es nadie",
                o.autor
            );
            for nombre in o.nombres.iter().filter(|n| !n.is_empty()) {
                let pedido = format!("{} {nombre}", if en_chino(nombre) { "" } else { o.autor });
                assert_eq!(leer(&pedido).map(|l| l.obra), Some(i), "{pedido}");
            }
        }
    }
}

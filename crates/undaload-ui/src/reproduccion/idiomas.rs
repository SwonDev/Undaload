//! Cómo se llama cada pista: su idioma con palabras y, de lo que diga su título, solo lo que ayuda a elegir. Y en qué
//! orden se ofrecen: primero las de los idiomas de la persona.
//!
//! Es solo para enseñarlas. Para reconocer la misma pista en otro archivo se guarda su título tal como viene.

use undaload_reproductor::{Pista, Tipo};

use super::Viendo;
use crate::formato;

/// Código, los de tres letras y las palabras con que se le nombra, y cómo se llama aquí.
type Lengua = (&'static str, &'static [&'static str], &'static str);

const LENGUAS: &[Lengua] = &[
    (
        "es",
        &["spa", "esp", "spanish", "espanol", "castellano", "cast"],
        "Español",
    ),
    ("en", &["eng", "english", "ingles"], "Inglés"),
    (
        "fr",
        &["fra", "fre", "french", "frances", "francais"],
        "Francés",
    ),
    ("it", &["ita", "italian", "italiano"], "Italiano"),
    (
        "de",
        &["deu", "ger", "german", "aleman", "deutsch"],
        "Alemán",
    ),
    ("pt", &["por", "portuguese", "portugues"], "Portugués"),
    ("ca", &["cat", "catalan", "catala"], "Catalán"),
    ("gl", &["glg", "galician", "gallego", "galego"], "Gallego"),
    (
        "eu",
        &["eus", "baq", "basque", "euskera", "euskara"],
        "Euskera",
    ),
    ("ast", &["asturian", "asturianu", "asturiano"], "Asturiano"),
    ("an", &["arg", "aragonese", "aragones"], "Aragonés"),
    ("oc", &["oci", "occitan", "occitano"], "Occitano"),
    (
        "nl",
        &[
            "nld",
            "dut",
            "dutch",
            "nederlands",
            "neerlandes",
            "holandes",
        ],
        "Neerlandés",
    ),
    ("sv", &["swe", "swedish", "svenska", "sueco"], "Sueco"),
    ("da", &["dan", "danish", "dansk", "danes"], "Danés"),
    (
        "fi",
        &["fin", "finnish", "suomi", "finlandes", "fines"],
        "Finés",
    ),
    ("no", &["nor", "norwegian", "norsk", "noruego"], "Noruego"),
    ("nb", &["nob", "bokmal"], "Noruego"),
    ("nn", &["nno", "nynorsk"], "Noruego nynorsk"),
    (
        "is",
        &["isl", "ice", "icelandic", "islenska", "islandes"],
        "Islandés",
    ),
    ("fo", &["fao", "faroese"], "Feroés"),
    ("pl", &["pol", "polish", "polski", "polaco"], "Polaco"),
    (
        "cs",
        &["ces", "cze", "czech", "cestina", "cesky", "checo"],
        "Checo",
    ),
    (
        "sk",
        &["slk", "slo", "slovak", "slovencina", "eslovaco"],
        "Eslovaco",
    ),
    (
        "sl",
        &["slv", "slovenian", "slovene", "slovenscina", "esloveno"],
        "Esloveno",
    ),
    ("hu", &["hun", "hungarian", "magyar", "hungaro"], "Húngaro"),
    (
        "ro",
        &["ron", "rum", "romanian", "romana", "rumano"],
        "Rumano",
    ),
    ("bg", &["bul", "bulgarian", "bulgaro"], "Búlgaro"),
    (
        "hr",
        &["hrv", "scr", "croatian", "hrvatski", "croata"],
        "Croata",
    ),
    (
        "sr",
        &["srp", "scc", "serbian", "srpski", "serbio"],
        "Serbio",
    ),
    ("bs", &["bos", "bosnian", "bosanski", "bosnio"], "Bosnio"),
    ("cnr", &["montenegrin"], "Montenegrino"),
    (
        "mk",
        &["mkd", "mac", "macedonian", "macedonio"],
        "Macedonio",
    ),
    (
        "sq",
        &["sqi", "alb", "albanian", "shqip", "albanes"],
        "Albanés",
    ),
    ("el", &["ell", "gre", "greek", "griego"], "Griego"),
    ("ru", &["rus", "russian", "ruso"], "Ruso"),
    ("uk", &["ukr", "ukrainian", "ucraniano"], "Ucraniano"),
    ("be", &["bel", "belarusian", "bielorruso"], "Bielorruso"),
    ("et", &["est", "estonian", "eesti", "estonio"], "Estonio"),
    ("lv", &["lav", "latvian", "latviesu", "leton"], "Letón"),
    (
        "lt",
        &["lit", "lithuanian", "lietuviu", "lituano"],
        "Lituano",
    ),
    ("ga", &["gle", "irish", "gaeilge", "irlandes"], "Irlandés"),
    ("gd", &["gla", "gaelic"], "Gaélico escocés"),
    ("cy", &["cym", "wel", "welsh", "cymraeg", "gales"], "Galés"),
    ("br", &["bre", "breton"], "Bretón"),
    ("co", &["cos", "corsican"], "Corso"),
    ("sc", &["srd", "sardinian"], "Sardo"),
    ("lb", &["ltz", "luxembourgish"], "Luxemburgués"),
    ("fy", &["fry", "frisian"], "Frisón"),
    ("mt", &["mlt", "maltese", "maltes"], "Maltés"),
    ("eo", &["epo", "esperanto"], "Esperanto"),
    ("la", &["latin"], "Latín"),
    ("tr", &["tur", "turkish", "turkce", "turco"], "Turco"),
    ("ar", &["ara", "arabic", "arabe"], "Árabe"),
    ("he", &["heb", "iw", "hebrew", "hebreo"], "Hebreo"),
    ("yi", &["yid", "ji", "yiddish"], "Yidis"),
    ("fa", &["fas", "per", "persian", "farsi", "persa"], "Persa"),
    ("ku", &["kur", "kurdish", "kurdo"], "Kurdo"),
    ("ps", &["pus", "pashto"], "Pastún"),
    ("hy", &["hye", "arm", "armenian", "armenio"], "Armenio"),
    ("ka", &["kat", "geo", "georgian", "georgiano"], "Georgiano"),
    ("az", &["aze", "azerbaijani"], "Azerí"),
    ("kk", &["kaz", "kazakh"], "Kazajo"),
    ("ky", &["kir", "kyrgyz"], "Kirguís"),
    ("uz", &["uzb", "uzbek"], "Uzbeko"),
    ("tk", &["tuk", "turkmen"], "Turcomano"),
    ("tg", &["tgk", "tajik"], "Tayiko"),
    ("tt", &["tat", "tatar"], "Tártaro"),
    ("mn", &["mon", "mongolian", "mongol"], "Mongol"),
    (
        "ja",
        &["jpn", "jp", "japanese", "japones", "nihongo", "日本語"],
        "Japonés",
    ),
    ("ko", &["kor", "korean", "coreano", "한국어"], "Coreano"),
    ("zh", &["zho", "chi", "chinese", "chino", "中文"], "Chino"),
    ("cmn", &["mandarin"], "Chino mandarín"),
    ("yue", &["cantonese", "cantones"], "Cantonés"),
    ("bo", &["bod", "tib", "tibetan"], "Tibetano"),
    ("ug", &["uig", "uyghur"], "Uigur"),
    ("vi", &["vie", "vietnamese", "vietnamita"], "Vietnamita"),
    ("th", &["tha", "thai", "tailandes"], "Tailandés"),
    ("lo", &["lao"], "Lao"),
    ("km", &["khm", "khmer"], "Jemer"),
    ("my", &["mya", "bur", "burmese"], "Birmano"),
    ("id", &["ind", "in", "indonesian", "indonesio"], "Indonesio"),
    ("ms", &["msa", "may", "malay", "malayo"], "Malayo"),
    ("fil", &["filipino"], "Filipino"),
    ("tl", &["tgl", "tagalog"], "Tagalo"),
    ("jv", &["jav", "javanese"], "Javanés"),
    ("hi", &["hin", "hindi"], "Hindi"),
    ("ur", &["urd", "urdu"], "Urdu"),
    ("bn", &["ben", "bengali"], "Bengalí"),
    ("pa", &["pan", "punjabi"], "Panyabí"),
    ("gu", &["guj", "gujarati"], "Guyaratí"),
    ("mr", &["mar", "marathi"], "Maratí"),
    ("ta", &["tam", "tamil"], "Tamil"),
    ("te", &["tel", "telugu"], "Telugu"),
    ("kn", &["kan", "kannada"], "Canarés"),
    ("ml", &["mal", "malayalam"], "Malabar"),
    ("or", &["ori", "odia"], "Oriya"),
    ("as", &["asm", "assamese"], "Asamés"),
    ("si", &["sin", "sinhala"], "Cingalés"),
    ("ne", &["nep", "nepali"], "Nepalí"),
    ("sa", &["san", "sanskrit"], "Sánscrito"),
    ("af", &["afr", "afrikaans"], "Afrikáans"),
    ("sw", &["swa", "swahili"], "Suajili"),
    ("am", &["amh", "amharic"], "Amárico"),
    ("so", &["som", "somali"], "Somalí"),
    ("ha", &["hau", "hausa"], "Hausa"),
    ("yo", &["yor", "yoruba"], "Yoruba"),
    ("ig", &["ibo", "igbo"], "Igbo"),
    ("zu", &["zul", "zulu"], "Zulú"),
    ("xh", &["xho", "xhosa"], "Xhosa"),
    ("mg", &["mlg", "malagasy"], "Malgache"),
    ("rw", &["kin", "kinyarwanda"], "Kiñaruanda"),
    ("mi", &["mri", "mao", "maori"], "Maorí"),
    ("sm", &["smo", "samoan"], "Samoano"),
    ("haw", &["hawaiian"], "Hawaiano"),
    ("qu", &["que", "quechua"], "Quechua"),
    ("ay", &["aym", "aymara"], "Aimara"),
    ("gn", &["grn", "guarani"], "Guaraní"),
    ("nah", &["nahuatl"], "Náhuatl"),
    ("ht", &["hat", "haitian"], "Criollo haitiano"),
    ("iu", &["iku", "inuktitut"], "Inuktitut"),
    ("grc", &[], "Griego antiguo"),
    ("gsw", &[], "Alemán de Suiza"),
    ("sgn", &[], "Lengua de signos"),
    ("tlh", &["klingon"], "Klingon"),
    ("mul", &[], "Varios idiomas"),
    ("zxx", &[], "Sin diálogos"),
];

/// Lo que se dice de un idioma según de dónde es. El que es de su propio país se llama a secas.
const VARIANTES: &[(&str, &[&str], &str)] = &[
    ("es", &["es"], "Castellano"),
    (
        "es",
        &[
            "419", "mx", "ar", "co", "cl", "pe", "ve", "us", "uy", "ec", "bo", "py", "cr", "gt",
            "do", "pr",
        ],
        "Español latino",
    ),
    ("pt", &["br"], "Portugués de Brasil"),
    ("pt", &["pt"], "Portugués de Portugal"),
    ("en", &["us"], "Inglés americano"),
    ("en", &["gb", "uk"], "Inglés británico"),
    ("en", &["au"], "Inglés australiano"),
    ("en", &["ca"], "Inglés de Canadá"),
    ("en", &["ie"], "Inglés de Irlanda"),
    ("en", &["in"], "Inglés de la India"),
    ("fr", &["ca"], "Francés de Canadá"),
    ("fr", &["be"], "Francés de Bélgica"),
    ("fr", &["ch"], "Francés de Suiza"),
    ("de", &["at"], "Alemán de Austria"),
    ("de", &["ch"], "Alemán de Suiza"),
    ("nl", &["be"], "Flamenco"),
    ("zh", &["hans", "cn", "sg"], "Chino simplificado"),
    ("zh", &["hant", "tw", "hk", "mo"], "Chino tradicional"),
];

/// Cómo se dice la región en el título de una pista, y a qué equivale.
const REGIONES: &[(&str, &[&str], &str)] = &[
    (
        "es",
        &[
            "castellano",
            "castilian",
            "european",
            "spain",
            "espana",
            "iberian",
        ],
        "es",
    ),
    (
        "es",
        &[
            "latino",
            "latin",
            "latinoamerica",
            "latinoamericano",
            "latam",
            "american",
            "america",
            "mexico",
        ],
        "419",
    ),
    (
        "pt",
        &["brazilian", "brazil", "brasil", "brasileiro", "brasileno"],
        "br",
    ),
    ("pt", &["european", "portugal", "europeu", "iberian"], "pt"),
    ("en", &["british", "uk"], "gb"),
    ("en", &["american", "us"], "us"),
    ("fr", &["canadian", "canada", "canadien", "quebec"], "ca"),
    ("fr", &["france", "european", "parisian", "vff"], "fr"),
    ("zh", &["simplified", "simplificado", "简体"], "hans"),
    ("zh", &["traditional", "tradicional", "繁體"], "hant"),
    ("nl", &["flemish", "vlaams", "flamenco"], "be"),
];

/// En los que se ofrece buscar subtítulos: los que tienen bastantes en los sitios donde se busca.
const SE_BUSCAN: [&str; 45] = [
    "sq", "de", "ar", "hy", "bn", "bs", "bg", "ca", "cs", "zh", "ko", "hr", "da", "sk", "sl", "es",
    "eo", "et", "eu", "fi", "fr", "gl", "ka", "el", "he", "hi", "hu", "id", "en", "is", "it", "ja",
    "lv", "lt", "mk", "ms", "nl", "no", "fa", "pl", "pt", "ro", "ru", "sv", "tr",
];

/// Los idiomas de la persona, el preferido delante. Mientras no se sepan, el español, que es el de la app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mios(Vec<String>);

impl Default for Mios {
    fn default() -> Self {
        Self(vec!["es".to_owned()])
    }
}

impl Mios {
    /// Los que tiene puestos en macOS: «es-ES», «en-US».
    pub(super) fn de(codigos: &[String]) -> Self {
        if codigos.is_empty() {
            Self::default()
        } else {
            Self(codigos.to_vec())
        }
    }

    /// Como los escribe macOS: «es-ES».
    pub(super) fn escritos(&self) -> &[String] {
        &self.0
    }

    /// Sus códigos de dos letras, sin repetir y sin de dónde son.
    pub(super) fn a_secas(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().filter_map(|i| codigo(i))
    }
}

/// El código de dos letras de un idioma escrito como venga, si lo tiene.
pub(super) fn codigo(escrito: &str) -> Option<&'static str> {
    let suyo = leer(escrito)?.lengua.0;
    let suyo = if ["nb", "nn"].contains(&suyo) {
        "no"
    } else {
        suyo
    };
    (suyo.len() == 2).then_some(suyo)
}

/// Aquellos en los que se pueden buscar subtítulos, con su nombre y por orden alfabético.
pub fn para_buscar() -> Vec<(&'static str, String)> {
    let mut todos: Vec<_> = SE_BUSCAN
        .iter()
        .map(|c| (*c, nombre_de_idioma(c)))
        .collect();
    todos.sort_by_key(|(_, nombre)| formato::llano(nombre));
    todos
}

/// El idioma con el que acaba el nombre de unos subtítulos: «.sv», «.swe.forced». Solo se le pregunta a lo que
/// queda tras quitar el nombre del vídeo: en «Dr. No.srt» no es noruego.
pub(super) fn al_final(resto: &str) -> Option<&'static str> {
    let trozos = palabras(resto);
    let suyo = trozos.iter().rev().find(|p| {
        let llana = p.llana.as_str();
        let del_archivo = FORZADOS.contains(&llana)
            || PARA_SORDOS.contains(&llana)
            || NO_DICEN_NADA.contains(&llana)
            || no_basta(llana) && llana.chars().all(|c| c.is_ascii_digit());
        !del_archivo
    })?;
    codigo(&suyo.llana)
}

/// Un idioma y, si lo dice, de dónde.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Leido {
    lengua: &'static Lengua,
    region: Option<String>,
}

impl Leido {
    fn nombre(&self) -> String {
        let (codigo, _, nombre) = self.lengua;
        let variante = self.region.as_deref().and_then(|r| {
            let suya = VARIANTES
                .iter()
                .find(|(c, suyas, _)| c == codigo && suyas.contains(&r));
            suya.map(|(_, _, nombre)| undaload_idioma::texto(nombre))
        });
        variante
            .unwrap_or_else(|| undaload_idioma::texto(nombre))
            .to_owned()
    }

    /// ¿Le vale a quien lee en `suyo`? Cuanto menos, mejor: el de su país, el que no dice de dónde es, y otro.
    fn cerca_de(&self, suyo: &Self) -> Option<u8> {
        (self.lengua.0 == suyo.lengua.0).then(|| match (&self.region, &suyo.region) {
            (Some(a), Some(b)) if a == b || self.nombre() == suyo.nombre() => 0,
            (None, _) => 1,
            _ => 2,
        })
    }
}

/// Lee un idioma escrito como venga: «sv», «swe», «pt-BR», «zh_Hant», «Swedish».
fn leer(escrito: &str) -> Option<Leido> {
    let llano = formato::llano(escrito);
    let mut partes = llano.split(['-', '_']);
    let raiz = partes.next()?.trim();
    let mut region = partes.find(|p| {
        // De «zh-Hant-TW» vale la escritura; de «sr-Latn-RS», el país.
        VARIANTES.iter().any(|(_, suyas, _)| suyas.contains(p))
    });
    let raiz = match raiz {
        // Los usan los programas de doblaje y de subtítulos, y no están en la norma.
        "pob" | "ptbr" => {
            region = Some("br");
            "pt"
        }
        "lat" | "lati" | "latino" => {
            region = Some("419");
            "es"
        }
        "castellano" | "cast" => {
            region = Some("es");
            "es"
        }
        "chs" => {
            region = Some("hans");
            "zh"
        }
        "cht" => {
            region = Some("hant");
            "zh"
        }
        otra => otra,
    };
    let lengua = LENGUAS
        .iter()
        .find(|(codigo, formas, _)| *codigo == raiz || formas.contains(&raiz))?;
    Some(Leido {
        lengua,
        region: region.map(str::to_owned),
    })
}

/// Un idioma escrito como venga en el vídeo, con palabras.
pub fn nombre_de_idioma(escrito: &str) -> String {
    leer(escrito).map_or_else(
        || tf!("Otro idioma ({})", escrito.trim().to_lowercase()),
        |l| l.nombre(),
    )
}

/// El nombre de un idioma dentro de una frase: en español va en minúscula, y en inglés no.
pub fn idioma_en_frase(escrito: &str) -> String {
    let nombre = nombre_de_idioma(escrito);
    if undaload_idioma::en_espanol() {
        formato::minuscula(&nombre)
    } else {
        nombre
    }
}

/// El de una pista: el que diga su código y, si no lo trae, el que diga su título. La región puede estar en los dos.
fn idioma_de(p: &Pista) -> Option<Leido> {
    let titulo = palabras(p.titulo.as_deref().unwrap_or_default());
    let codigo = p.idioma.as_deref().filter(|i| !["und", "mis"].contains(i));
    let mut leido = match codigo {
        Some(codigo) => leer(codigo)?,
        None => titulo
            .iter()
            // Un código suelto puede ser cualquier palabra: «No», «Me», «It».
            .filter(|p| p.llana.chars().count() > 3)
            .find_map(|p| leer(&p.llana))?,
    };
    if leido.region.is_none() {
        leido.region = titulo
            .iter()
            .find_map(|p| region_en(leido.lengua.0, &p.llana));
    }
    Some(leido)
}

fn region_en(codigo: &str, palabra: &str) -> Option<String> {
    REGIONES
        .iter()
        .find(|(c, formas, _)| *c == codigo && formas.contains(&palabra))
        .map(|(_, _, region)| (*region).to_owned())
}

/// Una palabra de un título, como viene y para comparar.
struct Palabra<'a> {
    escrita: &'a str,
    llana: String,
}

fn palabras(titulo: &str) -> Vec<Palabra<'_>> {
    let separa = |c: char| !c.is_alphanumeric() && !matches!(c, '.' | '\'' | '’');
    // El punto es de «5.1»; entre letras, separa.
    let de_cifras = |p: &str| p.starts_with(|c: char| c.is_ascii_digit());
    titulo
        .split(separa)
        .flat_map(|p| {
            let trozos = if de_cifras(p) { 1 } else { usize::MAX };
            p.splitn(trozos, '.')
        })
        .map(|p| p.trim_matches(['.', '\'', '’']))
        .filter(|p| !p.is_empty())
        .map(|escrita| Palabra {
            escrita,
            llana: formato::llano(escrita),
        })
        .collect()
}

const FORZADOS: [&str; 7] = [
    "forced",
    "forzado",
    "forzados",
    "forzada",
    "forzadas",
    "forces",
    "erzwungen",
];
const PARA_SORDOS: [&str; 8] = [
    "sdh",
    "cc",
    "sordos",
    "hearing",
    "impaired",
    "closed",
    "captions",
    "malentendants",
];
const COMENTARIOS: [&str; 7] = [
    "commentary",
    "commentaries",
    "comentario",
    "comentarios",
    "commentaire",
    "commentaires",
    "kommentar",
];
const DESCRITO: [&str; 5] = [
    "audiodescripcion",
    "audiodescription",
    "descriptive",
    "description",
    "descriptivo",
];
textos! { /// Solo lo escrito en la imagen y lo que se canta.
const SOLO_CARTELES: &str = t!("Solo carteles y canciones"); }
const CARTELES: [&str; 4] = ["signs", "songs", "carteles", "letreros"];
/// Lo que no ayuda a elegir: que están completos, de qué web salieron, con qué se codificaron. Los canales ya se dicen.
const NO_DICEN_NADA: &[&str] = &[
    "full",
    "complete",
    "completo",
    "completos",
    "completa",
    "completas",
    "entero",
    "enteros",
    "normal",
    "regular",
    "default",
    "standard",
    "subtitle",
    "subtitles",
    "subs",
    "sub",
    "subtitulo",
    "subtitulos",
    "subtitulado",
    "titles",
    "untertitel",
    "legendas",
    "track",
    "pista",
    "audio",
    "sound",
    "sonido",
    "text",
    "dialogue",
    "dialogues",
    "dialogos",
    "stereo",
    "estereo",
    "mono",
    "surround",
    "srt",
    "subrip",
    "ass",
    "ssa",
    "pgs",
    "vobsub",
    "sup",
    "utf",
    "utf8",
    "dts",
    "hd",
    "ma",
    "hra",
    "ac3",
    "eac3",
    "ac",
    "aac",
    "lc",
    "flac",
    "opus",
    "vorbis",
    "mp3",
    "truehd",
    "atmos",
    "ddp",
    "dd",
    "dolby",
    "digital",
    "plus",
    "pcm",
    "lpcm",
    "web",
    "dl",
    "webrip",
    "bluray",
    "bd",
    "dvd",
    "retail",
    "netflix",
    "nf",
    "amzn",
    "amazon",
    "hmax",
    "dsnp",
    "itunes",
    "kbps",
    "khz",
    "bit",
    "ch",
];
/// Lo que une palabras: solo no es nada.
const DE_UNION: [&str; 14] = [
    "de", "del", "para", "con", "y", "the", "of", "for", "and", "by", "with", "in", "en", "e",
];

/// «640kbps», «48khz», «24bit», «5.1», «2.0», «6ch»: datos del archivo.
fn es_una_medida(llana: &str) -> bool {
    let numero = llana.trim_end_matches(|c: char| c.is_alphabetic());
    let unidad = &llana[numero.len()..];
    let suelto = unidad.is_empty() && !numero.contains('.');
    !numero.is_empty()
        && !suelto
        && numero.chars().all(|c| c.is_ascii_digit() || c == '.')
        && (unidad.is_empty() || NO_DICEN_NADA.contains(&unidad))
}

/// Un número solo no dice nada, pero en «Montaje de 1984» hace falta.
fn no_basta(llana: &str) -> bool {
    DE_UNION.contains(&llana) || llana.chars().all(|c| c.is_ascii_digit())
}

/// ¿Solo traducen lo que se dice en otro idioma?
pub(super) fn son_forzados(p: &Pista) -> bool {
    p.forzada
        || palabras(p.titulo.as_deref().unwrap_or_default())
            .iter()
            .any(|p| FORZADOS.contains(&p.llana.as_str()))
}

/// ¿Solo traducen lo que está escrito en la imagen o lo que se canta?
fn son_carteles(p: &Pista) -> bool {
    dice_alguna(p, &CARTELES)
}

fn dice_alguna(p: &Pista, cuales: &[&str]) -> bool {
    palabras(p.titulo.as_deref().unwrap_or_default())
        .iter()
        .any(|p| cuales.contains(&p.llana.as_str()))
}

/// ¿Es un sonido que además cuenta lo que se ve?
pub(super) fn describe(p: &Pista) -> bool {
    p.tipo == Tipo::Audio && (p.para_ciegos || dice_alguna(p, &DESCRITO))
}

/// ¿Es de quien comenta la película, y no la película?
fn comenta(p: &Pista) -> bool {
    dice_alguna(p, &COMENTARIOS)
}

/// ¿Traducen todo lo que se dice? Los forzados y los de carteles se ponen solos y no cuentan como «con subtítulos».
pub(super) fn son_enteros(p: &Pista) -> bool {
    p.tipo == Tipo::Subtitulos && !son_forzados(p) && !son_carteles(p) && !comenta(p)
}

fn mismo_idioma(uno: &Pista, otro: &Pista) -> bool {
    let de = |p: &Pista| idioma_de(p).map(|l| l.lengua.0);
    de(uno).is_some() && de(uno) == de(otro)
}

/// El sonido que cuenta lo que se ve, o el que no, para pasar de uno a otro: en el idioma del que suena si lo hay.
pub(super) fn otro_sonido(v: &Viendo, descrito: bool, mios: &Mios) -> Option<i64> {
    let suena = v.de(Tipo::Audio).find(|p| p.puesta);
    let valen: Vec<&Pista> = nombradas(v, Tipo::Audio, mios)
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| describe(p) == descrito && !comenta(p))
        .collect();
    let del_suyo = |p: &&&Pista| suena.is_some_and(|s| mismo_idioma(s, p));
    valen
        .iter()
        .find(del_suyo)
        .or_else(|| valen.first())
        .map(|p| p.id)
}

/// ¿Está ese sonido en el idioma del que suena?
pub(super) fn en_el_que_suena(v: &Viendo, id: i64) -> bool {
    let suena = v.de(Tipo::Audio).find(|p| p.puesta);
    let otro = v.de(Tipo::Audio).find(|p| p.id == id);
    suena
        .zip(otro)
        .is_some_and(|(uno, otro)| mismo_idioma(uno, otro))
}

/// Los subtítulos que se ponen al encenderlos: los primeros de la lista que lo traduzcan todo.
pub(super) fn los_enteros(v: &Viendo, mios: &Mios) -> Option<i64> {
    let todos = nombradas(v, Tipo::Subtitulos, mios);
    let entero = todos.iter().find(|(p, _)| son_enteros(p));
    entero.or(todos.first()).map(|(p, _)| p.id)
}

/// Lo que ayuda a elegir de lo que dice una pista de sí misma, sin contar su idioma.
fn detalles(p: &Pista, leido: Option<&Leido>) -> Vec<String> {
    let titulo = p.titulo.as_deref().unwrap_or_default().trim();
    let todas = palabras(titulo);
    let hay = |cuales: &[&str]| todas.iter().any(|p| cuales.contains(&p.llana.as_str()));
    let codigo = leido.map(|l| l.lengua.0);
    // Su propio idioma, dicho otra vez.
    let repetida = |llana: &str| {
        codigo.is_some_and(|c| {
            region_en(c, llana).is_some() || leer(llana).is_some_and(|l| l.lengua.0 == c)
        })
    };
    let comentarios = hay(&COMENTARIOS);
    let quedan: Vec<&Palabra<'_>> = todas
        .iter()
        .filter(|p| {
            let llana = p.llana.as_str();
            !(FORZADOS.contains(&llana)
                || PARA_SORDOS.contains(&llana)
                || DESCRITO.contains(&llana)
                || CARTELES.contains(&llana)
                || NO_DICEN_NADA.contains(&llana)
                || es_una_medida(llana)
                || repetida(llana))
        })
        .collect();
    let dice_algo = quedan.iter().any(|p| {
        let llana = p.llana.as_str();
        !no_basta(llana) && !COMENTARIOS.contains(&llana)
    });
    let suyo = if comentarios && hay(&["director", "director's", "directors"]) {
        Some(t!("Comentarios del director").to_owned())
    } else if !dice_algo {
        comentarios.then(|| t!("Comentarios").to_owned())
    } else if quedan.len() == todas.len() && !comentarios {
        Some(titulo.to_owned())
    } else {
        Some(en_una_frase(&quedan))
    };
    let canales = p.canales.and_then(|c| match c {
        1 => Some("mono"),
        6 => Some("5.1"),
        8 => Some("7.1"),
        _ => None,
    });
    [
        suyo,
        son_forzados(p).then(|| t!("Forzados").to_owned()),
        hay(&CARTELES).then(|| (*SOLO_CARTELES).to_owned()),
        (p.para_sordos || hay(&PARA_SORDOS)).then(|| t!("Para sordos").to_owned()),
        (p.para_ciegos || hay(&DESCRITO)).then(|| t!("Con audiodescripción").to_owned()),
        canales.map(str::to_owned),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Lo que queda de un título, sin lo que unía a lo que se ha quitado: «Comentarios de Colin Levy».
fn en_una_frase(quedan: &[&Palabra<'_>]) -> String {
    let une = |p: &&Palabra<'_>| DE_UNION.contains(&p.llana.as_str());
    let desde = quedan.iter().position(|p| !une(p)).unwrap_or(0);
    let hasta = quedan.iter().rposition(|p| !une(p)).map_or(0, |i| i + 1);
    let frase: Vec<&str> = quedan[desde..hasta]
        .iter()
        .map(|p| match p.llana.as_str() {
            c if COMENTARIOS.contains(&c) => t!("Comentarios"),
            "by" | "of" if undaload_idioma::en_espanol() => "de",
            "with" if undaload_idioma::en_espanol() => "con",
            "and" if undaload_idioma::en_espanol() => "y",
            _ => p.escrita,
        })
        .collect();
    formato::mayuscula(&frase.join(" "))
}

/// Las pistas de un tipo con su nombre, las de la persona primero: es el orden de las listas y el de las teclas.
pub fn nombradas<'a>(v: &'a Viendo, tipo: Tipo, mios: &Mios) -> Vec<(&'a Pista, String)> {
    let mios: Vec<Leido> = mios.0.iter().filter_map(|i| leer(i)).collect();
    let mut todas: Vec<_> = v
        .de(tipo)
        .enumerate()
        .map(|(puesto, p)| {
            let leido = idioma_de(p);
            let detalles = detalles(p, leido.as_ref());
            let mio = leido.as_ref().and_then(|l| {
                let cual = |(i, suyo): (usize, &Leido)| Some((i, l.cerca_de(suyo)?));
                mios.iter().enumerate().find_map(cual)
            });
            // De los suyos, los que se quieren casi siempre van antes que los que llevan de más o de menos.
            let de_menos = |d: &String| {
                d == t!("Forzados") || d == *SOLO_CARTELES || d.starts_with(t!("Comentarios"))
            };
            let aparte = match mio {
                Some(_) if detalles.iter().any(de_menos) => 2,
                Some(_) if detalles.iter().any(|d| d == t!("Para sordos")) => 1,
                _ => 0_u8,
            };
            let idioma = leido.map(|l| l.nombre()).or_else(|| {
                let codigo = p.idioma.as_deref().filter(|i| !["und", "mis"].contains(i));
                codigo.map(nombre_de_idioma)
            });
            let idioma = idioma.or_else(|| {
                detalles
                    .is_empty()
                    .then(|| tf!("Pista {}, idioma sin indicar", puesto + 1))
            });
            let partes: Vec<String> = idioma.into_iter().chain(detalles).collect();
            let (cual, cerca) = mio.unwrap_or((usize::MAX, 0));
            ((cual, aparte, cerca), p, partes.join(" · "))
        })
        .collect();
    // A igualdad, en el orden del archivo.
    todas.sort_by_key(|(donde, ..)| *donde);
    let mut dichos: Vec<(&Pista, String)> = Vec::with_capacity(todas.len());
    for (_, p, nombre) in todas {
        // Dos que se llaman igual no se distinguirían.
        let iguales = dichos
            .iter()
            .filter(|(_, n)| {
                n.strip_prefix(&nombre)
                    .is_some_and(|r| r.is_empty() || r.starts_with(" ("))
            })
            .count();
        let nombre = if iguales == 0 {
            nombre
        } else {
            format!("{nombre} ({})", iguales + 1)
        };
        dichos.push((p, nombre));
    }
    dichos
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::escenas::pista;

    fn nombres(pistas: Vec<Pista>, mios: &[&str]) -> Vec<String> {
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.pistas = pistas;
        let mios = Mios(mios.iter().map(|i| (*i).to_owned()).collect());
        let tipo = v.pistas[0].tipo;
        nombradas(&v, tipo, &mios)
            .into_iter()
            .map(|(_, n)| n)
            .collect()
    }

    fn sub(id: i64, idioma: &str, titulo: &str) -> Pista {
        pista(id, Tipo::Subtitulos, idioma, titulo, false)
    }

    /// Las de «Sintel», tal como venían en el archivo.
    #[test]
    fn cada_idioma_con_su_nombre_sin_full_y_el_tuyo_el_primero() {
        let suyas = [
            "en", "de", "es", "fr", "it", "pt", "nl", "sv", "da", "fi", "no",
        ];
        let pistas = |titulo: &str| -> Vec<Pista> {
            let con = suyas.iter().zip(1..);
            con.map(|(i, id)| sub(id, i, titulo)).collect()
        };
        let quedan = [
            "Español",
            "Inglés",
            "Alemán",
            "Francés",
            "Italiano",
            "Portugués",
            "Neerlandés",
            "Sueco",
            "Danés",
            "Finés",
            "Noruego",
        ];
        assert_eq!(nombres(pistas("full"), &["es-ES"]), quedan);
        assert_eq!(nombres(pistas("Full Subtitles (SRT)"), &["es-ES"]), quedan);
        let en_otro_mac = nombres(pistas("full"), &["fr-FR", "sv"]);
        assert_eq!(en_otro_mac[..3], ["Francés", "Sueco", "Inglés"]);
    }

    #[test]
    fn los_de_tres_letras_y_los_regionales_tambien_tienen_nombre() {
        for (codigo, nombre) in [
            ("swe", "Sueco"),
            ("dan", "Danés"),
            ("fin", "Finés"),
            ("nor", "Noruego"),
            ("nob", "Noruego"),
            ("cze", "Checo"),
            ("ces", "Checo"),
            ("fil", "Filipino"),
            ("tlh", "Klingon"),
            ("spa", "Español"),
            ("es-ES", "Castellano"),
            ("es-419", "Español latino"),
            ("es-MX", "Español latino"),
            ("pt-BR", "Portugués de Brasil"),
            ("pt_PT", "Portugués de Portugal"),
            ("pob", "Portugués de Brasil"),
            ("br", "Bretón"),
            ("zh-Hant-TW", "Chino tradicional"),
            ("zh-CN", "Chino simplificado"),
            ("sr-Latn-RS", "Serbio"),
            ("fr-FR", "Francés"),
            ("en-GB", "Inglés británico"),
            ("Swedish", "Sueco"),
            ("qaa", "Otro idioma (qaa)"),
        ] {
            assert_eq!(nombre_de_idioma(codigo), nombre, "{codigo}");
        }
        // Una tabla con dos dueños para lo mismo diría uno u otro según el orden.
        let mut vistas = std::collections::HashMap::new();
        for (codigo, formas, nombre) in LENGUAS {
            for forma in std::iter::once(codigo).chain(*formas) {
                let otro = vistas.insert(*forma, *codigo).filter(|o| o != codigo);
                assert_eq!(otro, None, "«{forma}» es de {nombre} y de otro");
            }
        }
    }

    #[test]
    fn del_titulo_queda_lo_que_ayuda_a_elegir() {
        for (idioma, titulo, nombre) in [
            ("spa", "Forzados", "Español · Forzados"),
            ("spa", "Spanish (Forced)", "Español · Forzados"),
            ("eng", "English [SDH]", "Inglés · Para sordos"),
            ("eng", "Full CC", "Inglés · Para sordos"),
            ("spa", "Comentarios", "Español · Comentarios"),
            (
                "spa",
                "Comentario del director",
                "Español · Comentarios del director",
            ),
            (
                "eng",
                "Director's Commentary",
                "Inglés · Comentarios del director",
            ),
            (
                "eng",
                "Commentary by Colin Levy",
                "Inglés · Comentarios de Colin Levy",
            ),
            ("spa", "Latin American", "Español latino"),
            ("spa", "Castellano completo", "Castellano"),
            ("por", "Brazilian Portuguese", "Portugués de Brasil"),
            ("swe", "Svenska", "Sueco"),
            ("eng", "Signs & Songs", "Inglés · Solo carteles y canciones"),
            ("", "Swedish", "Sueco"),
            ("und", "", "Pista 1, idioma sin indicar"),
            ("", "Montaje de 1984", "Montaje de 1984"),
        ] {
            assert_eq!(
                nombres(vec![sub(1, idioma, titulo)], &["es"]),
                [nombre],
                "{idioma} «{titulo}»"
            );
        }
        let sonido = |titulo| pista(1, Tipo::Audio, "eng", titulo, true);
        for titulo in [
            "",
            "DTS-HD MA 5.1",
            "English AC3 5.1 @ 640kbps",
            "Surround 5.1",
        ] {
            assert_eq!(
                nombres(vec![sonido(titulo)], &["es"]),
                ["Inglés · 5.1"],
                "«{titulo}»"
            );
        }
    }

    /// Unos forzados sin título pasarían por los de toda la película.
    #[test]
    fn lo_que_dice_el_archivo_vale_aunque_no_lo_diga_el_titulo() {
        let forzados = Pista {
            forzada: true,
            ..sub(1, "spa", "")
        };
        let sordos = Pista {
            para_sordos: true,
            ..sub(2, "spa", "")
        };
        assert_eq!(
            nombres(vec![forzados, sordos, sub(3, "spa", "")], &["es"]),
            ["Español", "Español · Para sordos", "Español · Forzados"]
        );
        let descrita = Pista {
            para_ciegos: true,
            ..pista(1, Tipo::Audio, "spa", "", true)
        };
        let dicho = nombres(vec![descrita], &["es"]);
        assert!(dicho[0].contains("Con audiodescripción"), "{dicho:?}");
    }

    #[test]
    fn el_idioma_de_unos_sueltos_va_al_final_de_su_nombre() {
        for (resto, suyo) in [
            (".sv", Some("sv")),
            (".swe.forced", Some("sv")),
            (".pt.2", Some("pt")),
            ("3_Swedish", Some("sv")),
            (".de.terror.fi", Some("fi")),
            (".comentario del director", None),
            ("", None),
        ] {
            assert_eq!(al_final(resto), suyo, "«{resto}»");
        }
        let todos = para_buscar();
        assert!(
            todos
                .iter()
                .all(|(c, n)| codigo(c) == Some(*c) && !n.starts_with("Otro"))
        );
        assert_eq!(todos[0].1, "Albanés");
    }

    #[test]
    fn dos_iguales_se_distinguen_y_la_de_tu_pais_va_antes() {
        assert_eq!(
            nombres(
                vec![
                    sub(1, "eng", "full"),
                    sub(2, "eng", "srt"),
                    sub(3, "eng", "")
                ],
                &["es"]
            ),
            ["Inglés", "Inglés (2)", "Inglés (3)"]
        );
        assert_eq!(
            nombres(
                vec![sub(1, "es-419", ""), sub(2, "eng", ""), sub(3, "es-ES", "")],
                &["es-ES"]
            ),
            ["Castellano", "Español latino", "Inglés"]
        );
    }
}

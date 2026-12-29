//! Detección de idioma a partir del título y títulos equivalentes (español / original) de una
//! película o serie, con la API pública de Wikidata.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::magnet::encode_component;
use crate::net::transport::{HttpTransport, TransportError};
use crate::rank::palabras_clave;

/// TTL por defecto de la caché de títulos resueltos en Wikidata (24 horas).
const TTL_CACHE_WIKIDATA: Duration = Duration::from_secs(24 * 60 * 60);

/// Límite de entradas en la caché de Wikidata para acotar memoria.
const MAX_ENTRADAS_CACHE: usize = 1024;

/// Host de la API pública de Wikidata (sin clave).
const WIKIDATA_API: &str = "https://www.wikidata.org/w/api.php";

/// Idioma detectado en un título o declarado por una fuente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Idioma {
    /// Español de España (castellano).
    Castellano,
    /// Español de Latinoamérica.
    Latino,
    /// Versión original subtitulada al español.
    Vose,
    /// Múltiples idiomas (DUAL/MULTi sin variante única confirmada).
    Multi,
    /// Inglés.
    Ingles,
    /// Otro idioma explícito (francés, alemán, italiano, portugués, japonés, ruso…).
    Otro,
    /// Sin marca clara de idioma en el título.
    #[default]
    NoDice,
}

impl Idioma {
    /// Identificador estable para filtros, caché y serialización manual.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Castellano => "castellano",
            Self::Latino => "latino",
            Self::Vose => "vose",
            Self::Multi => "multi",
            Self::Ingles => "ingles",
            Self::Otro => "otro",
            Self::NoDice => "no_dice",
        }
    }

    /// Etiqueta legible para UI e informes.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Castellano => t!("Castellano"),
            Self::Latino => t!("Latino"),
            Self::Vose => "VOSE",
            Self::Multi => t!("Multi"),
            Self::Ingles => t!("Inglés"),
            Self::Otro => t!("Otro"),
            Self::NoDice => t!("Sin especificar"),
        }
    }

    /// ¿Puede contener audio o subtítulos en español?
    pub fn incluye_espanol(&self) -> bool {
        matches!(
            self,
            Self::Castellano | Self::Latino | Self::Vose | Self::Multi
        )
    }
}

/// Pasa a minúsculas plegando tildes y eñe para comparar marcas reales con o sin acentos.
pub(crate) fn plegar_acentos(texto: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let mut out = String::with_capacity(texto.len());
    for ch in texto.nfc() {
        let rep = match ch {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            // Con las demás letras también: «МАЯК» y «Маяк» son el mismo nombre.
            other => other.to_lowercase().next().unwrap_or(other),
        };
        out.push(rep);
    }
    out
}

/// Tokeniza un texto ya plegado en palabras alfanuméricas ASCII.
fn tokens_simples(plegado: &str) -> Vec<&str> {
    plegado
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Comprueba si el texto original tiene una etiqueta `[ES]`, `(ES)`, `[ESP]`, `[CAST]`, `[LAT]`…
fn tiene_etiqueta_corchetes(plegado: &str, codigos: &[&str]) -> bool {
    let bytes = plegado.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let cierre = match bytes[i] {
            b'[' => b']',
            b'(' => b')',
            b'{' => b'}',
            _ => {
                i += 1;
                continue;
            }
        };
        let mut j = i + 1;
        while j < bytes.len() && bytes[j] != cierre {
            j += 1;
        }
        if j < bytes.len() {
            let interior = plegado[i + 1..j].trim();
            if codigos.iter().any(|c| {
                interior == *c
                    || interior
                        .split([' ', '+', '/', '-', '_', ',', '.'])
                        .filter(|p| !p.is_empty())
                        .any(|p| p == *c)
            }) {
                return true;
            }
            i = j + 1;
        } else {
            break;
        }
    }
    false
}

fn contiene_frase_tokens(tokens: &[&str], frase: &[&str]) -> bool {
    if frase.is_empty() || tokens.len() < frase.len() {
        return false;
    }
    tokens.windows(frase.len()).any(|w| w == frase)
}

fn tiene_marca_es_region(plegado: &str, codigos: &[&str]) -> bool {
    for codigo in codigos {
        if let Some(pos) = plegado.find(codigo) {
            let antes_ok = pos == 0 || !plegado.as_bytes()[pos - 1].is_ascii_alphanumeric();
            let fin = pos + codigo.len();
            let despues_ok =
                fin == plegado.len() || !plegado.as_bytes()[fin].is_ascii_alphanumeric();
            if antes_ok && despues_ok {
                return true;
            }
        }
    }
    false
}

fn es_token_multi(tok: &str) -> bool {
    if matches!(
        tok,
        "multi" | "dual" | "multiaudio" | "dualaudio" | "multiidioma"
    ) {
        return true;
    }
    if let Some(resto) = tok.strip_prefix("multi") {
        return !resto.is_empty() && resto.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn es_token_castellano_audio(tokens: &[&str]) -> bool {
    const AUDIO: [&str; 8] = ["ac3", "eac3", "dts", "ddp", "aac", "mp3", "audio", "truehd"];
    for (i, &tok) in tokens.iter().enumerate() {
        if tok == "cast" {
            let prev_audio = i > 0
                && (AUDIO.contains(&tokens[i - 1])
                    || matches!(tokens[i - 1], "1" | "2" | "5" | "7" | "0"));
            let next_audio = i + 1 < tokens.len()
                && (AUDIO.contains(&tokens[i + 1])
                    || matches!(tokens[i + 1], "spa" | "esp" | "ing" | "eng" | "dual"));
            if prev_audio || next_audio {
                return true;
            }
        }
    }
    false
}

fn es_token_lat_audio(tokens: &[&str]) -> bool {
    const CTX: [&str; 10] = [
        "ac3", "eac3", "dts", "ddp", "aac", "audio", "dual", "esp", "spa", "eng",
    ];
    for (i, &tok) in tokens.iter().enumerate() {
        if tok == "lat" {
            let prev_ok = i > 0 && (CTX.contains(&tokens[i - 1]) || tokens[i - 1] == "1");
            let next_ok =
                i + 1 < tokens.len() && (CTX.contains(&tokens[i + 1]) || tokens[i + 1] == "ing");
            if prev_ok || next_ok {
                return true;
            }
        }
    }
    false
}

/// Lo que delata cada idioma en un título, sin decidir todavía.
#[derive(Clone, Copy, Debug, Default)]
struct Senales {
    vose: bool,
    latino: bool,
    castellano: bool,
    /// En español, sin decir de dónde.
    espanol: bool,
    multi: bool,
    otro: bool,
    ingles: bool,
    japones: bool,
}

/// Detecta el idioma de un título a partir de sus marcas reales (distingue España de
/// Latinoamérica y evita falsos positivos con verbos/prefijos como «es», «castlevania» o «flat»).
pub fn detectar(titulo: &str) -> Idioma {
    let s = senales(titulo);
    if s.castellano && s.latino {
        Idioma::Multi
    } else if s.castellano {
        Idioma::Castellano
    } else if s.latino {
        Idioma::Latino
    } else if s.espanol && !s.vose {
        // «[ES]» o «Spanish» junto a «sub» son subtítulos; aquí es audio o un libro en español.
        Idioma::Castellano
    } else if s.vose {
        Idioma::Vose
    } else if s.multi {
        Idioma::Multi
    } else if s.otro {
        // Antes que inglés, por si pone «FR/EN» o «VOSTFR».
        Idioma::Otro
    } else if s.ingles {
        Idioma::Ingles
    } else {
        Idioma::NoDice
    }
}

fn senales(titulo: &str) -> Senales {
    let plegado = plegar_acentos(titulo);
    let tokens = tokens_simples(&plegado);
    if tokens.is_empty() {
        return Senales::default();
    }

    // 1. Subtítulos al español (VOSE / SUB ESP / Subtitulado) antes de marcar audio español.
    let es_vose_explicito = tokens.iter().any(|&t| matches!(t, "vose" | "voses"))
        || contiene_frase_tokens(&tokens, &["sub", "esp"])
        || contiene_frase_tokens(&tokens, &["subs", "esp"])
        || contiene_frase_tokens(&tokens, &["sub", "spa"])
        || contiene_frase_tokens(&tokens, &["subs", "spa"])
        || contiene_frase_tokens(&tokens, &["sub", "es"])
        || contiene_frase_tokens(&tokens, &["subs", "es"])
        || contiene_frase_tokens(&tokens, &["sub", "espanol"])
        || contiene_frase_tokens(&tokens, &["subs", "espanol"])
        || contiene_frase_tokens(&tokens, &["sub", "spanish"])
        || contiene_frase_tokens(&tokens, &["subtitulado", "espanol"])
        || contiene_frase_tokens(&tokens, &["subtitulos", "espanol"])
        || contiene_frase_tokens(&tokens, &["subtitulada", "espanol"])
        || contiene_frase_tokens(&tokens, &["spanish", "subs"])
        || contiene_frase_tokens(&tokens, &["spanish", "sub"])
        || tiene_etiqueta_corchetes(&plegado, &["vose", "sub esp", "subs esp", "sub-esp"]);

    // 2. Latino (América Latina) explícito.
    let es_latino = tokens.iter().any(|&t| {
        matches!(
            t,
            "latino" | "latina" | "latam" | "mexicano" | "esla" | "esmx"
        )
    }) || contiene_frase_tokens(&tokens, &["espanol", "latin"])
        || contiene_frase_tokens(&tokens, &["audio", "latin"])
        || contiene_frase_tokens(&tokens, &["audio", "lat"])
        || contiene_frase_tokens(&tokens, &["latin", "spanish"])
        || contiene_frase_tokens(&tokens, &["latin", "american", "spanish"])
        || tiene_marca_es_region(
            &plegado,
            &[
                "es-419", "es_419", "es-mx", "es_mx", "es-la", "es_la", "es-ar", "es_ar",
            ],
        )
        || tiene_etiqueta_corchetes(
            &plegado,
            &["lat", "latino", "latam", "es-419", "es-mx", "es-la"],
        )
        || es_token_lat_audio(&tokens);

    // 3. Castellano (España) explícito.
    let es_castellano_explicito = tokens
        .iter()
        .any(|&t| matches!(t, "castellano" | "castellanospa" | "eses"))
        || contiene_frase_tokens(&tokens, &["ac3", "5", "1", "castellano"])
        || contiene_frase_tokens(&tokens, &["ac3", "castellano"])
        || contiene_frase_tokens(&tokens, &["espanol", "espana"])
        || contiene_frase_tokens(&tokens, &["spanish", "spain"])
        || contiene_frase_tokens(&tokens, &["castilian", "spanish"])
        || tokens.contains(&"castilian")
        || tiene_marca_es_region(&plegado, &["es-es", "es_es", "spa-es", "esp-es"])
        || tiene_etiqueta_corchetes(&plegado, &["cas", "cast", "castellano", "es-es", "espana"])
        || es_token_castellano_audio(&tokens);

    // 4. Español genérico (sin especificar región → Castellano, salvo que venga acompañado de Latino).
    // Se ignoran tokens precedidos inmediatamente por «sub»/«subs» para no confundir VOSE.
    let mut tiene_esp_audio = false;
    for (i, &tok) in tokens.iter().enumerate() {
        let es_sub_anterior = i > 0
            && matches!(
                tokens[i - 1],
                "sub" | "subs" | "subtitulado" | "subtitulos" | "subtitulada"
            );
        let es_sub_siguiente =
            i + 1 < tokens.len() && matches!(tokens[i + 1], "sub" | "subs" | "subbed");
        if matches!(tok, "espanol" | "esp" | "spa" | "spanish")
            && !es_sub_anterior
            && !es_sub_siguiente
        {
            tiene_esp_audio = true;
            break;
        }
    }
    let tiene_etiqueta_es =
        tiene_etiqueta_corchetes(&plegado, &["es", "esp", "spa", "espanol", "spanish"]);
    let es_espanol_generico = tiene_esp_audio || tiene_etiqueta_es;

    // 5. Multi / Dual.
    let es_multi = tokens.iter().any(|&t| es_token_multi(t))
        || contiene_frase_tokens(&tokens, &["multi", "audio"])
        || contiene_frase_tokens(&tokens, &["dual", "audio"]);

    // 6. Otros idiomas explícitos (antes que inglés por si pone «FR/EN» o «VOSTFR»).
    // Quien subtitula en chino firma con esto. Que traiga subtítulos en chino, «简繁», no dice en qué idioma está.
    const EN_CHINO: [&str; 3] = ["字幕组", "字幕組", "字幕社"];
    let es_otro = EN_CHINO.iter().any(|m| titulo.contains(m))
        || tokens.iter().any(|&t| {
            matches!(
                t,
                // Así dicen en ruso que lleva varias voces, o dos.
                "mvo"
                    | "dvo"
                    | "vostfr"
                    | "french"
                    | "francais"
                    | "truefrench"
                    | "vf"
                    | "german"
                    | "deutsch"
                    | "ger"
                    | "italian"
                    | "italiano"
                    | "ita"
                    | "portuguese"
                    | "portugues"
                    | "dublado"
                    | "dublada"
                    | "dubladas"
                    | "legendado"
                    | "ptbr"
                    | "russian"
                    | "rus"
                    | "japanese"
                    | "jpn"
                    | "korean"
                    | "kor"
                    | "chinese"
                    | "mandarin"
                    | "cantonese"
                    | "polish"
                    | "pol"
                    | "dutch"
                    | "nld"
                    | "hindi"
                    | "arabic"
                    | "catala"
                    | "catalan"
                    | "galego"
                    | "euskera"
                    | "fra"
                    | "fre"
            )
        })
        || tiene_etiqueta_corchetes(
            &plegado,
            &[
                "fr", "fra", "de", "ger", "it", "ita", "pt", "pt-br", "br", "ru", "rus", "jp",
                "jpn", "ja", "ko", "kor", "zh", "chi", "pl", "nl", "hi", "ar", "ca", "gl", "eu",
            ],
        );

    // 7. Inglés explícito.
    let es_ingles = tokens
        .iter()
        .any(|&t| matches!(t, "english" | "eng" | "ingles" | "vo"))
        || tiene_etiqueta_corchetes(&plegado, &["en", "eng", "us", "uk"]);
    let es_japones = tokens
        .iter()
        .any(|&t| matches!(t, "japanese" | "jpn" | "jap" | "japones" | "jp" | "ja"));

    Senales {
        vose: es_vose_explicito,
        latino: es_latino,
        castellano: es_castellano_explicito,
        espanol: es_espanol_generico,
        multi: es_multi,
        otro: es_otro,
        ingles: es_ingles,
        japones: es_japones,
    }
}

/// «EN/FR/ES»: el español entre varios audios separados por barras.
fn en_una_lista(plegado: &str) -> bool {
    plegado
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '/')
        .any(|p| p.contains('/') && p.split('/').any(|x| matches!(x, "es" | "esp" | "spa")))
}

/// Parte un título en lo que dice del sonido y lo que dice de los subtítulos: «Sub Español Latino» no se oye
/// en latino, «English Sub» no se oye en inglés y «Multi-Subs» no lleva varios audios.
fn separar_subtitulos(plegado: &str) -> (String, String) {
    const SUBTITULOS: [&str; 12] = [
        "sub",
        "subs",
        "subbed",
        "subtitle",
        "subtitles",
        "subtitulo",
        "subtitulos",
        "subtitulado",
        "subtitulada",
        "legendado",
        "multisub",
        "multisubs",
    ];
    const DE_IDIOMA: [&str; 35] = [
        "multi",
        "multiple",
        "esp",
        "es",
        "spa",
        "spanish",
        "espanol",
        "castellano",
        "cast",
        "cas",
        "latino",
        "lat",
        "latam",
        "latin",
        "america",
        "la",
        "espana",
        "spain",
        "eng",
        "english",
        "ingles",
        "en",
        "de",
        "por",
        "br",
        "pt",
        "ara",
        "fre",
        "ger",
        "ita",
        "rus",
        "fr",
        "it",
        "jpn",
        "incrustados",
    ];
    let palabras: Vec<&str> = tokens_simples(plegado);
    let es_sub = |i: usize| palabras.get(i).is_some_and(|p| SUBTITULOS.contains(p));
    let mut del_subtitulo = vec![false; palabras.len()];
    // Los idiomas que siguen a «Multiple Subtitle» o a «Subs» son de los subtítulos.
    for i in (0..palabras.len()).filter(|&i| es_sub(i)) {
        del_subtitulo[i] = true;
        let varios = palabras[i].starts_with("multi")
            || i > 0 && matches!(palabras[i - 1], "multi" | "multiple");
        let tope = if varios { usize::MAX } else { 3 };
        let detras = palabras[i + 1..]
            .iter()
            .take_while(|p| DE_IDIOMA.contains(p))
            .take(tope)
            .count();
        for marca in &mut del_subtitulo[i + 1..=i + detras] {
            *marca = true;
        }
        // «English Sub», «Multi-Subs»: el idioma va delante y es uno; si ya lo lleva detrás, no.
        if detras == 0 && i > 0 && DE_IDIOMA.contains(&palabras[i - 1]) {
            del_subtitulo[i - 1] = true;
        }
        if varios && i > 0 {
            del_subtitulo[i - 1] |= palabras[i - 1].starts_with("multi");
        }
    }
    if !del_subtitulo.contains(&true) {
        return (plegado.to_owned(), String::new());
    }
    let mut leido = String::new();
    // Se conserva lo que separa las palabras: «[es]» no es lo mismo que «es».
    let mut hablado = String::with_capacity(plegado.len());
    let (mut n, mut dentro) = (0, false);
    for c in plegado.chars() {
        if c.is_ascii_alphanumeric() {
            dentro = true;
            if del_subtitulo[n] {
                // Lo que se lee es el idioma, sin la palabra que dice que son subtítulos.
                if !es_sub(n) {
                    leido.push(c);
                }
            } else {
                hablado.push(c);
            }
        } else {
            n += usize::from(dentro);
            dentro = false;
            leido.push(if leido.is_empty() { ' ' } else { c });
            hablado.push(c);
        }
    }
    (hablado, leido)
}

/// En qué se oye y en qué se lee una copia, sin dar por hecho lo que no dice.
///
/// «Español» a secas no es castellano ni latino, y «Dual Audio» no es español: en el anime casi siempre es
/// japonés e inglés.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Voces {
    /// Hablada en castellano.
    pub castellano: bool,
    /// Hablada en español de Latinoamérica.
    pub latino: bool,
    /// Hablada en español, sin decir en cuál.
    pub espanol: bool,
    /// Hablada en inglés.
    pub ingles: bool,
    /// Hablada en otro idioma que se nombra.
    pub otro: bool,
    /// Dice que lleva varios audios.
    pub varias: bool,
    /// Con subtítulos en español.
    pub sub_espanol: bool,
}

/// Lo que se puede asegurar del idioma de una copia, de lo que más ayuda a quien habla español a lo que menos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lengua {
    /// En castellano y en latino.
    CastellanoYLatino,
    /// En castellano.
    Castellano,
    /// En latino.
    Latino,
    /// En español, sin decir cuál.
    Espanol,
    /// Con subtítulos en español.
    Subtitulada,
    /// Varios audios, sin decir cuáles o sin que el español esté entre ellos.
    DobleAudio,
    /// En inglés.
    Ingles,
    /// En otro idioma.
    Otra,
    /// No lo dice.
    NoDice,
}

impl Lengua {
    /// Todas, en su orden.
    pub const TODAS: [Self; 9] = [
        Self::CastellanoYLatino,
        Self::Castellano,
        Self::Latino,
        Self::Espanol,
        Self::Subtitulada,
        Self::DobleAudio,
        Self::Ingles,
        Self::Otra,
        Self::NoDice,
    ];

    /// Cómo se dice.
    #[must_use]
    pub fn palabras(self) -> &'static str {
        match self {
            Self::CastellanoYLatino => t!("Castellano y latino"),
            Self::Castellano => t!("Castellano"),
            Self::Latino => t!("Latino"),
            Self::Espanol => t!("Español, no dice cuál"),
            Self::Subtitulada => t!("Subtítulos en español"),
            Self::DobleAudio => t!("Doble audio"),
            Self::Ingles => t!("Inglés"),
            Self::Otra => t!("Otro idioma"),
            Self::NoDice => t!("Idioma sin decir"),
        }
    }

    /// ¿Se oye en español?
    #[must_use]
    pub fn se_oye_en_espanol(self) -> bool {
        matches!(
            self,
            Self::CastellanoYLatino | Self::Castellano | Self::Latino | Self::Espanol
        )
    }
}

impl Voces {
    /// Lo que dice el título. Lo que declara la fuente solo vale cuando el título calla.
    #[must_use]
    pub fn leer(titulo: &str, declarado: Idioma) -> Self {
        let plegado = plegar_acentos(titulo);
        let (hablado, leido) = separar_subtitulos(&plegado);
        let s = senales(&hablado);
        let suyos = senales(&leido);
        // «Spanish - VOSE» es el idioma de los subtítulos, salvo que diga que lleva varios audios.
        let en_original = s.vose && !s.multi;
        let voces = Self {
            castellano: s.castellano,
            latino: s.latino,
            // «Español» al lado de «castellano» o «latino» ya está dicho.
            espanol: (s.espanol || en_una_lista(&hablado))
                && !s.castellano
                && !s.latino
                && !en_original,
            ingles: s.ingles,
            otro: s.otro || s.japones,
            varias: s.multi,
            sub_espanol: s.vose || suyos.castellano || suyos.latino || suyos.espanol,
        };
        if voces != Self::default() || !leido.is_empty() {
            return voces;
        }
        Self {
            castellano: declarado == Idioma::Castellano,
            latino: declarado == Idioma::Latino,
            ingles: declarado == Idioma::Ingles,
            otro: declarado == Idioma::Otro,
            varias: declarado == Idioma::Multi,
            sub_espanol: declarado == Idioma::Vose,
            espanol: false,
        }
    }

    /// Lo más útil que se puede asegurar de ella.
    #[must_use]
    pub fn lengua(self) -> Lengua {
        match self {
            _ if self.castellano && self.latino => Lengua::CastellanoYLatino,
            _ if self.castellano => Lengua::Castellano,
            _ if self.latino => Lengua::Latino,
            _ if self.espanol => Lengua::Espanol,
            _ if self.sub_espanol => Lengua::Subtitulada,
            _ if self.varias || self.ingles && self.otro => Lengua::DobleAudio,
            _ if self.ingles => Lengua::Ingles,
            _ if self.otro => Lengua::Otra,
            _ => Lengua::NoDice,
        }
    }
}

/// Títulos equivalentes resueltos en Wikidata para expandir una consulta de película o serie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitulosEquivalentes {
    /// Título en español (`labels.es`).
    pub espanol: Option<String>,
    /// Título original (`P1476`).
    pub original: Option<String>,
    /// Título en inglés (`labels.en`).
    pub ingles: Option<String>,
    /// Su ficha en `IMDb` (`P345`).
    pub imdb: Option<String>,
}

impl TitulosEquivalentes {
    /// Los otros nombres de la obra: los que no dicen lo mismo que la consulta.
    pub fn otros_nombres(&self, consulta: &str) -> Vec<String> {
        let mut vistos = vec![palabras_clave(consulta)];
        let mut otros = Vec::new();
        for candidato in [&self.original, &self.ingles, &self.espanol] {
            let Some(nombre) = candidato.as_deref().map(str::trim) else {
                continue;
            };
            let clave = palabras_clave(nombre);
            // Sin letras latinas («千と千尋») ningún buscador de estos lo encuentra mejor.
            if !clave.is_empty() && !vistos.contains(&clave) {
                vistos.push(clave);
                otros.push(nombre.to_owned());
            }
        }
        otros
    }
}

/// Caché en memoria (con TTL de 24 h y tope de tamaño) para resoluciones de Wikidata.
#[derive(Default)]
pub struct CacheTitulos {
    entradas: Mutex<HashMap<String, (Instant, Option<TitulosEquivalentes>)>>,
}

impl CacheTitulos {
    /// Crea una caché vacía.
    pub fn new() -> Self {
        Self::default()
    }

    fn obtener(&self, clave: &str, ahora: Instant) -> Option<Option<TitulosEquivalentes>> {
        let guard = match self.entradas.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let (ts, valor) = guard.get(clave)?;
        if ahora.duration_since(*ts) <= TTL_CACHE_WIKIDATA {
            Some(valor.clone())
        } else {
            None
        }
    }

    fn guardar(&self, clave: String, valor: Option<TitulosEquivalentes>, ahora: Instant) {
        let mut guard = match self.entradas.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if guard.len() >= MAX_ENTRADAS_CACHE {
            guard.retain(|_, (ts, _)| ahora.duration_since(*ts) <= TTL_CACHE_WIKIDATA);
            if guard.len() >= MAX_ENTRADAS_CACHE
                && let Some(primera) = guard.keys().next().cloned()
            {
                guard.remove(&primera);
            }
        }
        guard.insert(clave, (ahora, valor));
    }
}

/// Buscar algo por su nombre en Wikidata. Los que lo hacen lo piden igual, y así preguntan una vez y no tres: hay muy
/// pocas para todos.
pub(crate) fn busqueda_en_wikidata(texto: &str, lengua: &str) -> String {
    format!(
        "{WIKIDATA_API}?action=wbsearchentities&search={}&language={lengua}&uselang=es&type=item&limit=20&format=json&maxlag=5",
        encode_component(texto)
    )
}

/// Lo que dice la ficha de una película o una serie, y la de un libro.
const DE_VER: &[&str] = &[
    "pelicula",
    "film",
    "movie",
    "serie",
    "series",
    "television",
    "anime",
];
const DE_LEER: &[&str] = &[
    "novela",
    "novel",
    "libro",
    "book",
    "cuento",
    "story",
    "ensayo",
    "essay",
    "comic",
    "manga",
    "historieta",
    "relato",
    "poema",
    "poem",
    "obra de",
    "teatro",
];

/// Resuelve los títulos equivalentes (español, original e inglés) de la película o serie que se
/// llama exactamente como `consulta`, usando la API pública de Wikidata (sin clave).
pub async fn resolver_titulos_wikidata(
    transporte: &dyn HttpTransport,
    cache: &CacheTitulos,
    consulta: &str,
) -> Result<Option<TitulosEquivalentes>, TransportError> {
    resolver_en_wikidata(transporte, cache, consulta, DE_VER).await
}

/// Lo mismo, de un libro: «Dune Messiah» es «El mesías de Dune».
///
/// # Errors
/// Si no contesta o no se entiende lo que contesta.
pub async fn resolver_libro_wikidata(
    transporte: &dyn HttpTransport,
    cache: &CacheTitulos,
    consulta: &str,
) -> Result<Option<TitulosEquivalentes>, TransportError> {
    resolver_en_wikidata(transporte, cache, consulta, DE_LEER).await
}

async fn resolver_en_wikidata(
    transporte: &dyn HttpTransport,
    cache: &CacheTitulos,
    consulta: &str,
    pistas: &[&str],
) -> Result<Option<TitulosEquivalentes>, TransportError> {
    let limpia = consulta.trim();
    if limpia.is_empty() {
        return Ok(None);
    }
    let clave = format!("{} {}", pistas[0], plegar_acentos(limpia));
    let ahora = Instant::now();
    if let Some(hit) = cache.obtener(&clave, ahora) {
        return Ok(hit);
    }

    let pedir = async |url: String| {
        let respuesta = transporte.get(crate::autoria::ficha_de(url)).await?;
        if respuesta.ok() {
            Ok(respuesta.body_text())
        } else {
            Err(TransportError::Other(format!(
                "wikidata HTTP {}",
                respuesta.status
            )))
        }
    };
    // Primero como se diría en español; si nada se llama así, en inglés.
    let mut qid = None;
    for idioma in ["es", "en"] {
        let url = busqueda_en_wikidata(limpia, idioma);
        qid = la_que_se_llama(&pedir(url).await?, limpia, pistas).map_err(TransportError::Other)?;
        if qid.is_some() {
            break;
        }
    }
    let Some(qid) = qid else {
        cache.guardar(clave, None, ahora);
        return Ok(None);
    };

    let url = format!(
        "{WIKIDATA_API}?action=wbgetentities&ids={}&props=labels|claims&languages=es|en&format=json&maxlag=5",
        encode_component(&qid)
    );
    let resultado =
        parsear_entidad_wikidata(&pedir(url).await?, &qid).map_err(TransportError::Other)?;
    cache.guardar(clave, resultado.clone(), ahora);
    Ok(resultado)
}

/// La primera que se llama como la consulta y es de eso, según su ficha; nada si no es el nombre de ninguna, porque adivinar traería
/// resultados de otra cosa. Una edición suelta no es la obra, y no lleva sus otros títulos.
fn la_que_se_llama(
    cuerpo: &str,
    consulta: &str,
    pistas: &[&str],
) -> Result<Option<String>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("wikidata búsqueda: {e}"))?;
    let Some(items) = v["search"].as_array() else {
        return Ok(None);
    };
    let buscada = palabras_clave(consulta);
    let se_llama = |valor: &Value| valor.as_str().is_some_and(|n| palabras_clave(n) == buscada);
    Ok(items
        .iter()
        .find(|item| {
            let descripcion = plegar_acentos(item["description"].as_str().unwrap_or(""));
            (se_llama(&item["label"]) || se_llama(&item["match"]["text"]))
                && pistas.iter().any(|p| descripcion.contains(p))
                && !["edition", "edicion"]
                    .iter()
                    .any(|p| descripcion.contains(p))
        })
        .and_then(|item| item["id"].as_str())
        .filter(|id| id.starts_with('Q'))
        .map(str::to_owned))
}

/// Extrae título español (`labels.es`), inglés (`labels.en`) y original (`P1476`) de una respuesta
/// JSON `wbgetentities` de Wikidata.
pub fn parsear_entidad_wikidata(
    cuerpo: &str,
    qid: &str,
) -> Result<Option<TitulosEquivalentes>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("wikidata entidad: {e}"))?;
    let Some(entidad) = v["entities"].get(qid) else {
        return Ok(None);
    };
    let espanol = entidad["labels"]["es"]["value"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let ingles = entidad["labels"]["en"]["value"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let original = entidad["claims"]["P1476"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|c| c["mainsnak"]["datavalue"]["value"]["text"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let imdb = entidad["claims"]["P345"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|c| c["mainsnak"]["datavalue"]["value"].as_str())
        .filter(|id| id.starts_with("tt"))
        .map(str::to_owned);

    if espanol.is_none() && ingles.is_none() && original.is_none() {
        return Ok(None);
    }
    Ok(Some(TitulosEquivalentes {
        espanol,
        original,
        ingles,
        imdb,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::transport::Request;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn detecta_castellano_latino_vose_multi_ingles_otro() {
        assert_eq!(
            detectar("The Matrix 1999 1080p BluRay AC3 5.1 Castellano"),
            Idioma::Castellano
        );
        assert_eq!(
            detectar("La Casa de Papel S01 [ES] 1080p WEB-DL"),
            Idioma::Castellano
        );
        assert_eq!(
            detectar("El laberinto del fauno (2006) ESP x264"),
            Idioma::Castellano
        );
        assert_eq!(
            detectar("El laberinto del fauno (2006) SPANISH 1080p"),
            Idioma::Castellano
        );
        assert_eq!(detectar("Don Quijote (Spanish)"), Idioma::Castellano);
        assert_eq!(detectar("La casa de papel S01 Español"), Idioma::Castellano);
        assert_eq!(
            detectar("Matrix 1999 1080p Dual Latino Ingles"),
            Idioma::Latino
        );
        assert_eq!(
            detectar("Spider-Man 2023 [LAT] 1080p WEB-DL"),
            Idioma::Latino
        );
        assert_eq!(detectar("Dune 2021 ES-419 1080p"), Idioma::Latino);
        assert_eq!(detectar("Parasite 2019 1080p VOSE x264"), Idioma::Vose);
        assert_eq!(detectar("Frieren S01E01 Sub Esp 1080p"), Idioma::Vose);
        assert_eq!(
            detectar("Interstellar 2014 MULTi 1080p BluRay"),
            Idioma::Multi
        );
        assert_eq!(
            detectar("La.casa.de.papel.S01.COMPLETE.DUAL.1080p"),
            Idioma::Multi
        );
        assert_eq!(
            detectar("Oppenheimer 2023 Dual Castellano Latino"),
            Idioma::Multi
        );
        assert_eq!(detectar("Dune 2021 1080p ENG x265"), Idioma::Ingles);
        assert_eq!(detectar("Amelie 2001 TRUEFRENCH 1080p"), Idioma::Otro);
        assert_eq!(detectar("Dark S01 1080p German"), Idioma::Otro);
        assert_eq!(detectar("Ubuntu 26.04 LTS desktop amd64"), Idioma::NoDice);
    }

    #[test]
    fn evita_falsos_positivos_con_palabras_comunes() {
        assert_eq!(detectar("El amor es ciego S01"), Idioma::NoDice);
        assert_eq!(detectar("Castlevania S01 1080p"), Idioma::NoDice);
        assert_eq!(detectar("Flat Earth Documentary"), Idioma::NoDice);
        assert_eq!(detectar("Space Jam 1996"), Idioma::NoDice);
        assert_eq!(detectar("Latest Podcast Episode"), Idioma::NoDice);
        assert_eq!(detectar("Esperanza Rising"), Idioma::NoDice);
    }

    #[test]
    fn wikidata_parseo_y_variantes() {
        let busqueda = r#"{
            "search": [
                {"id": "Q1", "label": "El laberinto del fauno", "description": "concepto general"},
                {"id": "Q2", "label": "Laberinto", "description": "película de 1986"},
                {"id": "Q216006", "label": "El laberinto del fauno", "description": "película de 2006 dirigida por Guillermo del Toro"}
            ]
        }"#;
        assert_eq!(
            la_que_se_llama(busqueda, "El laberinto del fauno", DE_VER)
                .unwrap()
                .as_deref(),
            Some("Q216006")
        );

        let entidad = r#"{
            "entities": {
                "Q216006": {
                    "labels": {
                        "es": {"language": "es", "value": "El laberinto del fauno"},
                        "en": {"language": "en", "value": "Pan's Labyrinth"}
                    },
                    "claims": {
                        "P1476": [{"mainsnak": {"datavalue": {"value": {"text": "El laberinto del fauno", "language": "es"}}}}],
                        "P364": [{"mainsnak": {"datavalue": {"value": {"id": "Q1321"}}}}]
                    }
                }
            }
        }"#;
        let titulos = parsear_entidad_wikidata(entidad, "Q216006")
            .unwrap()
            .unwrap();
        assert_eq!(titulos.espanol.as_deref(), Some("El laberinto del fauno"));
        assert_eq!(titulos.ingles.as_deref(), Some("Pan's Labyrinth"));
        assert_eq!(
            titulos.otros_nombres("El laberinto del fauno"),
            ["Pan's Labyrinth"]
        );
        assert_eq!(
            titulos.otros_nombres("pan's labyrinth"),
            ["El laberinto del fauno"]
        );
        // Si nada se llama así, no se adivina.
        assert_eq!(la_que_se_llama(busqueda, "fauno", DE_VER).unwrap(), None);
    }

    struct WikidataStub {
        llamadas: AtomicUsize,
    }

    #[async_trait]
    impl HttpTransport for WikidataStub {
        async fn get(
            &self,
            request: Request,
        ) -> Result<crate::net::transport::Response, TransportError> {
            self.llamadas.fetch_add(1, Ordering::SeqCst);
            let body = if request.url.contains("wbsearchentities") {
                r#"{"search":[{"id":"Q216006","label":"El laberinto del fauno","description":"película de 2006"}]}"#
            } else {
                r#"{"entities":{"Q216006":{"labels":{"es":{"value":"El laberinto del fauno"},"en":{"value":"Pan's Labyrinth"}},"claims":{"P1476":[{"mainsnak":{"datavalue":{"value":{"text":"El laberinto del fauno"}}}}],"P364":[{"mainsnak":{"datavalue":{"value":{"id":"Q1321"}}}}]}}}}"#
            };
            Ok(crate::net::transport::Response {
                status: 200,
                headers: vec![],
                body: body.as_bytes().to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn wikidata_cachea_resultados() {
        let stub = WikidataStub {
            llamadas: AtomicUsize::new(0),
        };
        let cache = CacheTitulos::new();
        let primero = resolver_titulos_wikidata(&stub, &cache, "El laberinto del fauno")
            .await
            .unwrap()
            .unwrap();
        let segundo = resolver_titulos_wikidata(&stub, &cache, "el laberinto del fauno")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(primero, segundo);
        assert_eq!(stub.llamadas.load(Ordering::SeqCst), 2);
    }

    /// «Dune Messiah» es «El mesías de Dune»: ni una edición suelta ni la película.
    #[test]
    fn un_libro_se_reconoce_por_cualquiera_de_sus_titulos() {
        let dice = r#"{"search":[
            {"id":"Q1","label":"Dune Messiah","description":"1969 English book edition by Frank Herbert","match":{"text":"Dune Messiah"}},
            {"id":"Q2","label":"Dune: Part Three","description":"película de 2026","match":{"text":"Dune Messiah"}},
            {"id":"Q3","label":"El mesías de Dune","description":"novela de ciencia ficción de Frank Herbert","match":{"text":"Dune Messiah"}}]}"#;
        let de = |pistas| la_que_se_llama(dice, "Dune Messiah", pistas).unwrap();
        assert_eq!(de(DE_LEER).as_deref(), Some("Q3"));
        assert_eq!(de(DE_VER).as_deref(), Some("Q2"));
    }

    #[test]
    fn spanish_al_lado_de_vose_es_el_de_los_subtitulos() {
        let lengua = |t: &str| Voces::leer(t, Idioma::NoDice).lengua();
        assert_eq!(
            lengua("Breaking Bad - Temporada 5 (1) - Spanish - VOSE"),
            Lengua::Subtitulada
        );
        assert_eq!(lengua("Silo 1x01 Dual Audio Español VOSE"), Lengua::Espanol);
        assert_eq!(lengua("Silo 1x01 Castellano + VOSE"), Lengua::Castellano);
    }
}

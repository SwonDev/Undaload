//! Ranking: score combinado `0.5·relevancia + 0.3·salud_swarm + 0.1·frescura +
//! 0.1·confianza_fuente − penalizaciones(fake)`.

use crate::category::Category;
use crate::hit::{Quality, SearchHit, tokenize};
use crate::idioma::Idioma;
use crate::veto::{Donde, vetado};

/// Pesos y umbrales del score combinado.
#[derive(Clone, Debug, PartialEq)]
pub struct RankConfig {
    /// Peso de la relevancia léxico-title (0.5 por defecto).
    pub relevance: f64,
    /// Peso de la salud del swarm, seeders (0.3 por defecto).
    pub swarm: f64,
    /// Peso de la frescura (0.1 por defecto).
    pub freshness: f64,
    /// Peso de la confianza de la fuente (0.1 por defecto).
    pub confidence: f64,
    /// Semivida de la frescura en días (decay exponencial; 90 por defecto).
    pub freshness_half_life_days: f64,
    /// Seeders a los que la salud del swarm satura a 1.0 (curva log; 500 por defecto).
    pub swarm_saturation: f64,
    /// Techo de penalizaciones fake (0.5 por defecto).
    pub max_penalty: f64,
}

impl Default for RankConfig {
    fn default() -> Self {
        Self {
            relevance: 0.5,
            swarm: 0.3,
            freshness: 0.1,
            confidence: 0.1,
            freshness_half_life_days: 90.0,
            swarm_saturation: 500.0,
            max_penalty: 0.5,
        }
    }
}

/// Desglose observable del score de un hit (debug y tests).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScoreBreakdown {
    /// Relevancia léxico-title (cobertura de tokens de la query, 0..1).
    pub relevance: f64,
    /// Salud del swarm (curva log de seeders; 0.5 neutral sin dato).
    pub swarm: f64,
    /// Frescura (decay exponencial; 0.5 neutral sin fecha).
    pub freshness: f64,
    /// Confianza de la fuente (tabla del registro, 0..1).
    pub confidence: f64,
    /// Penalizaciones fake acumuladas (tope [`RankConfig::max_penalty`]).
    pub penalty: f64,
    /// Total final (0..1).
    pub total: f64,
}

/// Hit con su score calculado.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoredHit {
    /// Hit normalizado.
    pub hit: SearchHit,
    /// Desglose del score.
    pub score: ScoreBreakdown,
}

/// Tokens normalizados sin acentos (para comparar «español»/«espanol» y «trilogía»/«trilogia»).
#[must_use]
pub fn tokens(texto: &str) -> Vec<String> {
    tokenize_fold(texto)
}

/// El texto sin tildes ni otras señales sobre las letras latinas; lo demás, como está.
#[must_use]
pub fn plegar(texto: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let mut salida = String::with_capacity(texto.len());
    // En el nombre de un archivo la tilde puede ir aparte de su letra.
    for letra in texto.nfc() {
        let llana = match letra.to_lowercase().next().unwrap_or(letra) {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'ī' | 'ı' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' | 'ō' | 'ő' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ñ' | 'ń' | 'ň' => 'n',
            'ç' | 'ć' | 'č' => 'c',
            'š' | 'ś' | 'ş' | 'ș' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ł' => 'l',
            'ř' => 'r',
            'ť' | 'ț' | 'ţ' => 't',
            'ď' | 'đ' => 'd',
            'ğ' => 'g',
            _ => {
                salida.push(letra);
                continue;
            }
        };
        salida.push(if letra.is_uppercase() {
            llana.to_ascii_uppercase()
        } else {
            llana
        });
    }
    salida
}

fn tokenize_fold(text: &str) -> Vec<String> {
    tokenize(&plegar(text))
}

/// Los números de las secuelas, que se escriben de las dos maneras.
const ROMANOS: [(u32, &str); 19] = [
    (2, "ii"),
    (3, "iii"),
    (4, "iv"),
    (5, "v"),
    (6, "vi"),
    (7, "vii"),
    (8, "viii"),
    (9, "ix"),
    (10, "x"),
    (11, "xi"),
    (12, "xii"),
    (13, "xiii"),
    (14, "xiv"),
    (15, "xv"),
    (16, "xvi"),
    (17, "xvii"),
    (18, "xviii"),
    (19, "xix"),
    (20, "xx"),
];

/// «iv», para el cuatro.
#[must_use]
pub fn a_romano(numero: u32) -> Option<&'static str> {
    ROMANOS.iter().find(|(n, _)| *n == numero).map(|(_, r)| *r)
}

/// El cuatro, para «iv». Una letra suelta puede ser el nombre («Malcolm X»): esa no se toca.
#[must_use]
pub fn de_romano(palabra: &str) -> Option<u32> {
    (palabra.len() > 1)
        .then(|| {
            ROMANOS
                .iter()
                .find(|(_, r)| r.eq_ignore_ascii_case(palabra))
        })
        .flatten()
        .map(|(n, _)| *n)
}

/// ¿Es el mismo número escrito de otra manera? Quien busca «GTA 5» quiere «GTA V».
fn mismo_numero(pedida: &str, tiene: &str) -> bool {
    if tiene.len() > 5 || pedida.len() > 5 {
        return false;
    }
    let romano = |cifra: &str, letras: &str| {
        let numero = cifra
            .parse::<u32>()
            .ok()
            .filter(|_| !cifra.starts_with('0'));
        numero.and_then(a_romano) == Some(letras)
    };
    // Buscando una letra suelta no se piensa en un número, salvo la uve de «GTA V».
    romano(pedida, tiene) || (pedida.len() > 1 || pedida == "v") && romano(tiene, pedida)
}

fn es_token_idioma_es(token: &str) -> bool {
    matches!(
        token,
        "espanol" | "spanish" | "castellano" | "latino" | "spa" | "esp" | "vose" | "dual" | "multi"
    )
}

/// Coincidencia de idioma español en un título: `1.0` explícito, `0.75` dual/multi/vose, `0.0` ninguno.
fn coincidencia_idioma_es(title_tokens: &[String]) -> f64 {
    const EXPLICITOS: [&str; 7] = [
        "espanol",
        "spanish",
        "castellano",
        "latino",
        "spa",
        "esp",
        "lat",
    ];
    const MULTI: [&str; 4] = ["dual", "multi", "vose", "vos"];
    if title_tokens
        .iter()
        .any(|t| EXPLICITOS.contains(&t.as_str()))
    {
        1.0
    } else if title_tokens.iter().any(|t| MULTI.contains(&t.as_str())) {
        0.75
    } else {
        0.0
    }
}

/// ¿El token de consulta `qt` coincide con `tt` (exacto o familia de modelo p. ej. `qwen`→`qwen4`)?
fn token_coincide(qt: &str, tt: &str) -> bool {
    if qt == tt || mismo_numero(qt, tt) {
        return true;
    }
    if qt.len() >= 3
        && qt.bytes().all(|b| b.is_ascii_alphabetic())
        && let Some(resto) = tt.strip_prefix(qt)
    {
        return resto.bytes().next().is_some_and(|b| b.is_ascii_digit());
    }
    false
}

/// Palabras que no dicen nada de lo que se busca.
const VACIAS: [&str; 24] = [
    "de", "del", "la", "el", "los", "las", "un", "una", "y", "o", "en", "con", "por", "para",
    "the", "of", "and", "a", "an", "to", "in", "on", "for", "al",
];

/// ¿Es una palabra de relleno?
#[must_use]
pub fn es_vacia(palabra: &str) -> bool {
    tokenize_fold(palabra)
        .first()
        .is_some_and(|p| VACIAS.contains(&p.as_str()))
}

/// «It», «Up», «Us»: ninguna de sus palabras dice nada, y dentro de otro título no son él.
#[must_use]
pub fn es_todo_relleno(palabras: &[String]) -> bool {
    palabras
        .iter()
        .all(|p| VACIAS.contains(&p.as_str()) || p.chars().count() < 3)
}

/// Las palabras de una búsqueda que de verdad la describen, sin tildes. Si todas son de relleno
/// («the who»), todas. Vacío con texto que no es latino: ahí no se juzga nada.
#[must_use]
pub fn palabras_clave(texto: &str) -> Vec<String> {
    let todas = tokenize_fold(texto);
    // Una letra suelta es parte del nombre («C», «Vitamina D») menos la que deja «pan's».
    let clave: Vec<String> = tokenize_fold(&sin_genitivo(texto))
        .into_iter()
        .filter(|p| !VACIAS.contains(&p.as_str()))
        .collect();
    if clave.is_empty() { todas } else { clave }
}

/// «Pan's labyrinth» sin la «s» del genitivo, y «don't» sin su «t».
fn sin_genitivo(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for palabra in texto.split_whitespace() {
        let corte = palabra
            .char_indices()
            .rev()
            .find(|(_, c)| matches!(c, '\'' | '’' | '´' | '`'));
        let entera = match corte {
            Some((i, c)) if i > 0 => {
                let cola = &palabra[i + c.len_utf8()..];
                let letras = cola.chars().filter(|c| c.is_alphanumeric()).count();
                if letras == 1 { &palabra[..i] } else { palabra }
            }
            _ => palabra,
        };
        salida.push_str(entera);
        salida.push(' ');
    }
    salida
}

/// Cuánto de lo buscado lleva un texto. De mejor a peor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cobertura {
    /// Todas las palabras.
    Toda,
    /// Más de la mitad.
    Mayoria,
    /// Alguna.
    Parte,
    /// Ninguna.
    Nada,
}

/// Las palabras de un título, para compararlas con lo buscado.
struct Dichas {
    todas: Vec<String>,
    /// Sin quien lo subtitula, si va delante.
    sin_quien: Option<Vec<String>>,
}

/// Con una de estas entre corchetes, delante va quien subtitula y no la obra.
const DE_QUIEN_SUBTITULA: [&str; 7] = ["anime", "sub", "subs", "fansub", "fansubs", "raw", "raws"];

impl Dichas {
    fn de(titulo: &str) -> Self {
        let todas = tokenize_fold(titulo);
        let todas = sin_canales(titulo, &todas)
            .map(|t| tokenize_fold(&t))
            .unwrap_or(todas);
        let grupo = titulo
            .trim_start()
            .strip_prefix('[')
            .and_then(|t| t.split_once(']'))
            .map(|(grupo, _)| tokenize_fold(grupo))
            .filter(|g| g.iter().any(|p| DE_QUIEN_SUBTITULA.contains(&p.as_str())));
        Self {
            sin_quien: grupo.map(|g| todas[g.len().min(todas.len())..].to_vec()),
            todas,
        }
    }

    /// Las que cuentan para esa búsqueda: buscando «The Time Machine», el «Time» de «[Anime Time]» no es el suyo.
    fn para(&self, buscadas: &[String]) -> &[String] {
        let lo_pide = || {
            buscadas
                .iter()
                .any(|p| DE_QUIEN_SUBTITULA.contains(&p.as_str()))
        };
        match &self.sin_quien {
            Some(sin) if !lo_pide() => sin,
            _ => &self.todas,
        }
    }
}

/// El título de un vídeo sin los canales de su sonido: el «5.1» de «Symphony (2024) 1080p 5.1» no es una quinta sinfonía.
fn sin_canales(titulo: &str, palabras: &[String]) -> Option<String> {
    const DE_VIDEO: [&str; 14] = [
        "480p", "576p", "720p", "1080p", "2160p", "x264", "x265", "h264", "h265", "hevc", "bluray",
        "brrip", "webrip", "dvdrip",
    ];
    const CANALES: [&str; 4] = ["5.1", "7.1", "2.0", "2.1"];
    if !CANALES.iter().any(|c| titulo.contains(c))
        || !palabras.iter().any(|p| DE_VIDEO.contains(&p.as_str()))
    {
        return None;
    }
    let mut salida = String::with_capacity(titulo.len());
    let mut resto = titulo;
    while let Some(letra) = resto.chars().next() {
        let suyo = CANALES.iter().find(|c| resto.starts_with(**c));
        let de_numero = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        if suyo.is_some()
            && !de_numero(salida.chars().next_back())
            && !de_numero(resto[3..].chars().next())
        {
            salida.push(' ');
            resto = &resto[3..];
        } else {
            salida.push(letra);
            resto = &resto[letra.len_utf8()..];
        }
    }
    Some(salida)
}

/// Lo que cubre `texto` de la búsqueda que mejor lo describa: la escrita o su título en otro idioma.
#[must_use]
pub fn cobertura(consultas: &[Vec<String>], texto: &str) -> Cobertura {
    let dichas = Dichas::de(texto);
    consultas
        .iter()
        .map(|consulta| {
            if consulta.is_empty() {
                return Cobertura::Toda;
            }
            let tiene = dichas.para(consulta);
            let aciertos = consulta.iter().filter(|p| lleva(tiene, p)).count();
            // «BigBuckBunny.mp4» también lleva las tres palabras.
            if aciertos == consulta.len()
                || consulta.len() > 1 && la_lleva_pegada(tiene, &consulta.concat())
            {
                Cobertura::Toda
            } else if aciertos * 2 > consulta.len() {
                Cobertura::Mayoria
            } else if aciertos > 0 {
                Cobertura::Parte
            } else {
                Cobertura::Nada
            }
        })
        .min()
        .unwrap_or(Cobertura::Toda)
}

/// ¿Lleva `junta` escrita sin espacios? Entera en una palabra o de palabra a palabra: «Pro | GitHub» no lleva «progit».
fn la_lleva_pegada(tiene: &[String], junta: &str) -> bool {
    if tiene.iter().any(|t| t.contains(junta)) {
        return true;
    }
    (0..tiene.len()).any(|desde| {
        let mut falta = junta;
        for t in &tiene[desde..] {
            if let Some(resto) = falta.strip_prefix(t.as_str()) {
                falta = resto;
            } else {
                // La última puede seguir con un número: «Big BuckBunny2».
                return t
                    .strip_prefix(falta)
                    .is_some_and(|cola| !cola.starts_with(char::is_alphabetic));
            }
            if falta.is_empty() {
                return true;
            }
        }
        false
    })
}

/// Tratamientos que un título se deja: «El Quijote» es «Don Quijote».
const TRATAMIENTOS: [&str; 8] = ["don", "dona", "sir", "mr", "mrs", "miss", "dr", "fray"];

/// ¿Nombra `texto` lo que se busca? Las palabras largas dicen más que las cortas: «El Quijote» nombra «Don Quijote», y
/// «Kevin», a secas, no nombra «Kevin MacLeod». Una letra cambiada no cuenta. Quien no pone más que una parte la
/// nombra si esa parte es media: «Frankenstein», buscando «Frankenstein Mary Shelley». De un nombre de dos palabras hacen
/// falta las dos por corta que sea una: «Endless Ocean» no es «Endless Sky».
#[must_use]
pub fn nombra(buscadas: &[String], texto: &str) -> bool {
    /// Qué parte de las letras buscadas hay que llevar, en tantos por ciento.
    const BASTAN: usize = 70;
    const BASTAN_SI_NO_DICE_MAS: usize = 50;
    let tiene = tokenize_fold(texto);
    let todo: usize = buscadas.iter().map(String::len).sum();
    if todo == 0 || buscadas.len() > 1 && la_lleva_pegada(&tiene, &buscadas.concat()) {
        return true;
    }
    // Una errata se perdona si lo demás coincide: a solas, «Sinter» no es «Sintel».
    let alguna = buscadas.iter().any(|p| lleva(&tiene, p));
    let esta =
        |p: &String| lleva(&tiene, p) || alguna && tiene.iter().any(|t| con_una_errata(p, t));
    let lleva_: usize = buscadas.iter().filter(|p| esta(p)).map(String::len).sum();
    let por_ciento = lleva_ * 100 / todo;
    let falta_una_de_dos = buscadas.len() == 2
        && buscadas
            .iter()
            .any(|p| !esta(p) && !TRATAMIENTOS.contains(&p.as_str()) && p.parse::<u32>().is_err());
    por_ciento >= BASTAN && !falta_una_de_dos
        || por_ciento >= BASTAN_SI_NO_DICE_MAS
            && palabras_clave(texto)
                .iter()
                .filter(|p| {
                    let extension = || crate::piezas::extension(&format!("x.{p}")).is_some();
                    !crate::piezas::es_tecnica(p) && p.parse::<u32>().is_err() && !extension()
                })
                .all(|t| lleva(buscadas, t) || buscadas.iter().any(|p| con_una_errata(p, t)))
}

/// Nexos que solo juntan dos cosas: «historia de la música» y «Música: su historia» hablan de lo mismo.
const SOLO_JUNTAN: [&str; 13] = [
    "de", "del", "la", "el", "los", "las", "un", "una", "y", "o", "the", "of", "and",
];

/// Un nombre que lo es por ir en su orden: dos palabras con un nexo que pesa («Broke for Free» no es «Broke in Summer ·
/// Free Music») o unas siglas («0 A.D.» no es «Yakuza 0: Director's Cut»).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnSuOrden {
    /// Las letras, juntas.
    Siglas(String),
    /// Las dos palabras y lo que llevan en medio.
    Dos {
        /// La primera.
        una: String,
        /// La segunda.
        otra: String,
        /// Lo de en medio.
        nexos: Vec<String>,
    },
}

impl EnSuOrden {
    /// El que hay en lo buscado, o nada si da igual cómo vayan sus palabras.
    #[must_use]
    pub fn de(buscado: &str) -> Option<Self> {
        let (pedidas, clave) = (tokenize_fold(buscado), palabras_clave(buscado));
        if clave.len() > 1 && clave.iter().all(|p| p.chars().count() == 1) {
            return Some(Self::Siglas(pedidas.concat()));
        }
        let [una, otra] = <[String; 2]>::try_from(clave).ok()?;
        let i = pedidas.iter().position(|p| *p == una)?;
        let nexos: Vec<String> = pedidas[i + 1..]
            .iter()
            .take_while(|p| **p != otra)
            .cloned()
            .collect();
        nexos
            .iter()
            .any(|p| !solo_junta(p))
            .then_some(Self::Dos { una, otra, nexos })
    }

    /// ¿Lo dice así `texto`?
    #[must_use]
    pub fn lo_dice(&self, texto: &str) -> bool {
        /// Palabras que caben de más entre las dos.
        const DE_MAS: usize = 2;
        let tiene = tokenize_fold(texto);
        let (una, otra, nexos) = match self {
            Self::Siglas(juntas) => return la_lleva_pegada(&tiene, juntas),
            Self::Dos { una, otra, nexos } => (una, otra, nexos),
        };
        if [nexos.concat().as_str(), ""]
            .iter()
            .any(|n| la_lleva_pegada(&tiene, &format!("{una}{n}{otra}")))
        {
            return true;
        }
        let es = |p: &str, t: &String| lleva(std::slice::from_ref(t), p) || con_una_errata(p, t);
        tiene.iter().enumerate().any(|(i, t)| {
            let resto = &tiene[i + 1..];
            let hasta = nexos.len() + DE_MAS + 1;
            es(una, t)
                && resto
                    .iter()
                    .take(hasta)
                    .position(|t| es(otra, t))
                    .is_some_and(|n| {
                        let medio = &resto[..n];
                        medio.iter().all(|m| solo_junta(m))
                            || medio.iter().any(|m| !solo_junta(m) && nexos.contains(m))
                    })
        })
    }
}

fn solo_junta(nexo: &str) -> bool {
    SOLO_JUNTAN.contains(&nexo)
}

/// «MacLeod» y «McLeod», «Quijote» y «Quixote»: la misma palabra con una letra de más, de menos o cambiada.
fn con_una_errata(pedida: &str, tiene: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (pedida.chars().collect(), tiene.chars().collect());
    // En las cortas una letra cambia de palabra: «gata» no es «gasa».
    if a.len() < 5 || b.len() < 5 || a.len().abs_diff(b.len()) > 1 || a.first() != b.first() {
        return false;
    }
    let iguales = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (resto_a, resto_b) = (&a[iguales..], &b[iguales..]);
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => {
            resto_a.get(1..) == resto_b.get(1..)
                // Dos bailadas: «Quijoet».
                || resto_a.len() > 1
                    && resto_a[0] == resto_b[1]
                    && resto_a[1] == resto_b[0]
                    && resto_a[2..] == resto_b[2..]
        }
        std::cmp::Ordering::Less => resto_b.get(1..) == Some(resto_a),
        std::cmp::Ordering::Greater => resto_a.get(1..) == Some(resto_b),
    }
}

/// ¿Está la palabra, o su plural o singular, o una versión de la misma familia (`qwen4`)?
fn lleva(tiene: &[String], palabra: &str) -> bool {
    if es_token_idioma_es(palabra) {
        return coincidencia_idioma_es(tiene) > 0.0;
    }
    tiene.iter().any(|t| {
        token_coincide(palabra, t)
            || palabra.len() > 3
                && (t.strip_suffix('s') == Some(palabra)
                    || palabra.strip_suffix('s') == Some(t)
                    || en_es(t, palabra)
                    || en_es(palabra, t))
    }) || en_dos(tiene, palabra)
}

/// «Nacional» y «nacionales».
fn en_es(plural: &str, singular: &str) -> bool {
    singular.ends_with(['l', 'n', 'r', 'd']) && plural.strip_suffix("es") == Some(singular)
}

/// «Spiderman» en un título que dice «Spider-Man». Con trozos cortos sería casualidad: «ali» no está en
/// «a li».
fn en_dos(tiene: &[String], palabra: &str) -> bool {
    palabra.len() > 5
        && tiene.windows(2).any(|par| {
            par[0].len() > 2
                && par[1].len() > 2
                && par[0].len() + par[1].len() == palabra.len()
                && palabra.starts_with(par[0].as_str())
                && palabra.ends_with(par[1].as_str())
        })
}

/// Extensiones de lo que acompaña a una obra sin ser la obra.
const SUELTAS: [&str; 18] = [
    "jpg", "jpeg", "png", "gif", "webp", "ico", "bmp", "srt", "sub", "ass", "url", "nfo", "txt",
    "sfv", "md5", "lnk", "htm", "html",
];

/// ¿Es una imagen, por cómo acaba?
#[must_use]
pub fn es_una_imagen(titulo: &str) -> bool {
    titulo.trim().rsplit_once('.').is_some_and(|(_, e)| {
        ["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&e.to_ascii_lowercase().as_str())
    })
}

/// ¿Es un archivo suelto (una carátula, unos subtítulos, un enlace) que nadie ha pedido?
#[must_use]
pub fn es_suelto(titulo: &str, consulta: &[String]) -> bool {
    // Zenodo añade detrás la licencia: «foto.jpeg · cc-by-4.0».
    let nombre = titulo.split(" · ").next().unwrap_or(titulo);
    let Some((_, extension)) = nombre.trim().rsplit_once('.') else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    if !SUELTAS.contains(&extension.as_str()) {
        return false;
    }
    const PIDEN: [&str; 15] = [
        "subtitulos",
        "subtitles",
        "foto",
        "fotos",
        "fotografias",
        "imagenes",
        "photo",
        "photos",
        "pictures",
        "wallpaper",
        "wallpapers",
        "imagen",
        "portada",
        "caratula",
        "cover",
    ];
    !consulta
        .iter()
        .any(|p| *p == extension || PIDEN.contains(&p.as_str()))
}

/// Webs, estudios y términos que no salen en otra cosa.
const SOLO_ADULTOS: [&str; 30] = [
    "porn",
    "porno",
    "hentai",
    "onlyfans",
    "fansly",
    "brazzers",
    "bangbros",
    "realitykings",
    "naughtyamerica",
    "evilangel",
    "teamskeet",
    "pornhub",
    "xvideos",
    "xhamster",
    "chaturbate",
    "manyvids",
    "mofos",
    "digitalplayground",
    "julesjordan",
    "javhd",
    "pornstar",
    "creampie",
    "blowjob",
    "gangbang",
    "deepthroat",
    "cumshot",
    "shemale",
    "shemales",
    "transangels",
    "genderxfilms",
];

/// Estudios y series cuyo nombre, en una sola palabra, no quiere decir otra cosa. Van entre corchetes al
/// principio de muchos nombres, y a veces son lo único que lo dice.
const ESTUDIOS_DE_ADULTOS: [&str; 70] = [
    "21sextury",
    "analized",
    "assparade",
    "backroomcastingcouch",
    "badoinkvr",
    "bangbus",
    "bigbuttslikeitbig",
    "bignaturals",
    "bigtitsatschool",
    "bigtitsatwork",
    "bigtitsroundasses",
    "bigwetbutts",
    "brattysis",
    "cherrypimps",
    "cum4k",
    "czechcasting",
    "dadcrush",
    "ddfnetwork",
    "devilsfilm",
    "eroticax",
    "exotic4k",
    "exxxtrasmall",
    "fakehub",
    "faketaxi",
    "familystrokes",
    "girlsdoporn",
    "girlsway",
    "hotwifexxx",
    "househumpers",
    "innocenthigh",
    "legalporno",
    "lesbianx",
    "letsdoeit",
    "lubed4k",
    "milehighmedia",
    "milfhunter",
    "momsbangteens",
    "momslickteens",
    "momsteachsex",
    "mommygotboobs",
    "monstersofcock",
    "myfriendshotmom",
    "mylf",
    "mypervyfamily",
    "naughtyoffice",
    "nubilefilms",
    "nubilesporn",
    "passionhd",
    "perfectgonzo",
    "playboyplus",
    "povd",
    "publicagent",
    "puretaboo",
    "roundandbrown",
    "sexart",
    "sislovesme",
    "spyfam",
    "stepsiblingscaught",
    "teenpies",
    "teensloveanal",
    "teenslovehugecocks",
    "tiny4k",
    "tonightsgirlfriend",
    "tushy",
    "tushyraw",
    "virtualrealporn",
    "vivthomas",
    "woodmancasting",
    "wowgirls",
    "wowporn",
];

/// Estudios que también se escriben en dos palabras.
const SEPARADOS: [&str; 6] = [
    "naughtyamerica",
    "realitykings",
    "bangbros",
    "teamskeet",
    "julesjordan",
    "monstercurves",
];

/// Palabras que también salen en títulos corrientes: hacen falta dos distintas.
const SOSPECHOSAS: [&str; 54] = [
    "buggery",
    "bareback",
    "barebacking",
    "fucktard",
    "fucktards",
    "twinks",
    "sex",
    "sexy",
    "nude",
    "naked",
    "milf",
    "anal",
    "teen",
    "hardcore",
    "erotic",
    "busty",
    "tits",
    "boobs",
    "ass",
    "asses",
    "pussy",
    "cock",
    "cum",
    "squirt",
    "squirting",
    "horny",
    "slut",
    "stepmom",
    "stepsister",
    "orgasm",
    "threesome",
    "fuck",
    "fucks",
    "fucked",
    "fucking",
    "fucker",
    "fuckers",
    "motherfuckers",
    "stepson",
    "stepdaughter",
    "stepbrother",
    "stepbro",
    "stepsis",
    "stepdad",
    "panties",
    "masturbates",
    "masturbating",
    "masturbation",
    "handjob",
    "footjob",
    "nympho",
    "whore",
    "follada",
    "follando",
];

/// Las palabras de un nombre pegado con mayúsculas: de «BigTitsRoundAsses», «big», «tits», «round» y «asses».
fn despegadas(titulo: &str) -> Vec<String> {
    let mut palabras = vec![String::new()];
    let mut antes_minuscula = false;
    for c in titulo.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && antes_minuscula) {
            palabras.push(String::new());
        }
        if c.is_alphanumeric()
            && let Some(ultima) = palabras.last_mut()
        {
            ultima.extend(c.to_lowercase());
        }
        antes_minuscula = c.is_lowercase();
    }
    palabras.retain(|p| !p.is_empty());
    palabras
}

/// ¿Está entre estas palabras el nombre de un estudio de cine para adultos?
pub(crate) fn es_de_un_estudio<P: AsRef<str>>(palabras: &[P]) -> bool {
    // Hay estudios que se escriben separados. «Evil Angel» o «Digital Playground» no: también son
    // títulos corrientes.
    palabras
        .iter()
        .any(|p| ESTUDIOS_DE_ADULTOS.contains(&p.as_ref()))
        || palabras.windows(2).any(|par| {
            SEPARADOS.contains(&format!("{}{}", par[0].as_ref(), par[1].as_ref()).as_str())
        })
}

/// Lo que un nombre lleva de etiqueta, y no de título: «(Russ.Meyer-Sex.comedy-Adult)», «1974 Erotic». Aquí basta una.
const ETIQUETAS_DE_ADULTOS: [&str; 16] = [
    "erotic",
    "erotica",
    "erotico",
    "eroticas",
    "eroticos",
    "erotique",
    "erotik",
    "erotikfilm",
    "erotismo",
    "softcore",
    "sexploitation",
    "nsfw",
    "xrated",
    "pornografico",
    "pornografica",
    "pornographic",
];

/// Lo que no se parte en palabras. «成人» solo no: también es la mayoría de edad y las clases para mayores.
const EN_OTRAS_LETRAS: [&str; 16] = [
    "эротика",
    "Эротика",
    "порно",
    "成人电影",
    "成人電影",
    "成人影片",
    "成人片",
    "色情",
    "情色片",
    "情色电影",
    "三级片",
    "三級片",
    "无码",
    "無碼",
    "里番",
    "18禁",
];

/// Las de dos palabras, y quien no ha dirigido otra cosa.
const POR_PARES: [[&str; 2]; 4] = [
    ["x", "rated"],
    ["russ", "meyer"],
    ["tinto", "brass"],
    ["radley", "metzger"],
];

/// Con esto al lado, la etiqueta es de cine corriente: «Erotic Thriller» es «Instinto básico».
const DE_CINE_CORRIENTE: [&str; 8] = [
    "thriller",
    "thrillers",
    "drama",
    "dramas",
    "mystery",
    "noir",
    "suspense",
    "suspenso",
];

/// «Adult» y lo que le va al lado cuando no quiere decir eso: «Adult Swim», «Young Adult», «Adult Animation».
const ADULTO_CORRIENTE: [&str; 27] = [
    "swim",
    "young",
    "new",
    "animation",
    "animated",
    "cartoon",
    "cartoons",
    "comedy",
    "humor",
    "humour",
    "drama",
    "contemporary",
    "coloring",
    "colouring",
    "education",
    "learning",
    "learners",
    "literacy",
    "language",
    "themes",
    "supervision",
    "fiction",
    "fantasy",
    "edition",
    "life",
    "world",
    "children",
];

/// Las palabras de un nombre que hacen de etiqueta: entre paréntesis o corchetes, o detrás del año.
fn etiquetas(titulo: &str) -> Vec<Vec<String>> {
    let mut trozos = vec![(false, String::new())];
    for c in titulo.chars() {
        match c {
            '(' | '[' | '{' | '【' | '（' => trozos.push((true, String::new())),
            ')' | ']' | '}' | '】' | '）' => trozos.push((false, String::new())),
            _ => {
                if let Some((_, ultimo)) = trozos.last_mut() {
                    ultimo.push(c);
                }
            }
        }
    }
    // El año o cómo viene: de ahí en adelante ya no es el título.
    let acaba_el_titulo = |p: &String| {
        let cifras = p.trim_end_matches('p');
        let numero = !cifras.is_empty() && cifras.bytes().all(|b| b.is_ascii_digit());
        let es_año = p.len() == 4 && (p.starts_with("19") || p.starts_with("20"));
        numero && (es_año || p.ends_with('p'))
            || matches!(
                p.as_str(),
                "dvdrip" | "webrip" | "bluray" | "vhsrip" | "tvrip"
            )
    };
    let mut ha_acabado = false;
    let mut suyas = Vec::new();
    for (i, (dentro, trozo)) in trozos.iter().enumerate() {
        let palabras = tokenize_fold(trozo);
        // «2001: A Space Odyssey» empieza por un número que es su título.
        let fin = palabras
            .iter()
            .enumerate()
            .position(|(n, p)| (i > 0 || n > 0) && acaba_el_titulo(p));
        if *dentro || ha_acabado {
            suyas.push(palabras);
        } else if let Some(n) = fin {
            suyas.push(palabras[n + 1..].to_vec());
        }
        ha_acabado |= fin.is_some();
    }
    suyas
}

/// ¿Es «adult» y lo de al lado no le da otro sentido?
fn dice_adulto(palabras: &[String], i: usize) -> bool {
    let corriente = |n: Option<usize>| {
        let suya = n.and_then(|n| palabras.get(n));
        suya.is_some_and(|p| ADULTO_CORRIENTE.contains(&p.as_str()))
    };
    // «Sex.comedy-Adult»: lo de delante es otra etiqueta. Solo «young» y «new» hacen una con ella.
    let joven = i > 0 && matches!(palabras[i - 1].as_str(), "young" | "new" | "the");
    matches!(
        palabras[i].as_str(),
        "adult" | "adults" | "adultos" | "adultes"
    ) && !joven
        && !corriente(Some(i + 1))
}

/// ¿Lo dice una etiqueta de su nombre? De la música no se mira: «Erotica» es un disco. Un libro o un programa «para adultos» puede ser
/// para colorear, así que ahí «adult» solo no cuenta.
fn lo_dice_una_etiqueta(categoria: Category, titulo: &str) -> bool {
    if categoria == Category::Music {
        return false;
    }
    if EN_OTRAS_LETRAS.iter().any(|e| titulo.contains(e)) {
        return true;
    }
    let de_ver = matches!(
        categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Games | Category::Otros
    );
    etiquetas(titulo).iter().any(|palabras| {
        (0..palabras.len()).any(|i| {
            let corriente = palabras
                .get(i + 1)
                .is_some_and(|p| DE_CINE_CORRIENTE.contains(&p.as_str()));
            ETIQUETAS_DE_ADULTOS.contains(&palabras[i].as_str()) && !corriente
                || de_ver && dice_adulto(palabras, i)
        }) || palabras
            .windows(2)
            .any(|par| POR_PARES.iter().any(|d| d[0] == par[0] && d[1] == par[1]))
    })
}

/// ¿Es de adultos una obra, por un género de su ficha? «Película erótica» lo dice; «thriller erótico» o «comedia sexual», no.
#[must_use]
pub fn es_genero_de_adultos(genero: &str) -> bool {
    let palabras = tokenize_fold(genero);
    let corriente = palabras
        .iter()
        .any(|p| DE_CINE_CORRIENTE.contains(&p.as_str()));
    let suya = |p: &String| {
        ETIQUETAS_DE_ADULTOS.contains(&p.as_str()) || SOLO_ADULTOS.contains(&p.as_str())
    };
    EN_OTRAS_LETRAS.iter().any(|e| genero.contains(e)) || !corriente && palabras.iter().any(suya)
}

/// Detrás de esto, «XXX» es un número: «The Nursery, Vol. XXX», «Capítulo XXX».
fn es_el_treinta(delante: &str) -> bool {
    const SE_NUMERAN: [&str; 15] = [
        "vol", "volume", "volumen", "tomo", "tome", "capitulo", "chapter", "part", "parte", "book",
        "libro", "canto", "acto", "no", "num",
    ];
    SE_NUMERAN.contains(&delante)
}

/// Estudios que se llaman como un título corriente: «Treasure Island» es también la novela de Stevenson.
const ESTUDIOS_CON_NOMBRE_CORRIENTE: [[&str; 2]; 4] = [
    ["treasure", "island"],
    ["evil", "angel"],
    ["elegant", "angel"],
    ["digital", "playground"],
];

/// Con esto detrás del nombre del estudio, es suyo.
const DE_ESE_ESTUDIO: [&str; 9] = [
    "media", "gay", "uncut", "raw", "breeding", "loads", "cruising", "seed", "hole",
];

/// Lo que lleva detrás del nombre una versión de las corrientes: «Treasure Island - Part 2», «Treasure Island - Audiobook».
const DE_UNA_VERSION: [&str; 44] = [
    "stevenson",
    "robert",
    "louis",
    "disney",
    "bbc",
    "muppet",
    "muppets",
    "part",
    "parte",
    "pt",
    "disc",
    "disk",
    "disco",
    "cd",
    "dvd",
    "vol",
    "volume",
    "chapter",
    "chapters",
    "episode",
    "episodes",
    "season",
    "series",
    "complete",
    "movie",
    "film",
    "audiobook",
    "audio",
    "book",
    "unabridged",
    "abridged",
    "read",
    "radio",
    "drama",
    "comic",
    "comics",
    "illustrated",
    "classics",
    "classic",
    "game",
    "soundtrack",
    "ost",
    "remastered",
    "restored",
];

/// Lo que va detrás del guion, si el título empieza por el nombre de uno de esos estudios: «Treasure Island - Tal cosa».
fn tras_el_estudio(titulo: &str) -> Option<Vec<String>> {
    let (delante, detras) = titulo
        .split_once(" - ")
        .or_else(|| titulo.split_once(" – "))
        .unwrap_or((titulo, ""));
    let suyo = tokenize_fold(delante);
    let nombre = suyo.get(..2)?;
    ESTUDIOS_CON_NOMBRE_CORRIENTE
        .iter()
        .any(|e| e[0] == nombre[0] && e[1] == nombre[1])
        .then(|| {
            suyo[2..]
                .iter()
                .cloned()
                .chain(tokenize_fold(detras))
                .collect()
        })
}

/// ¿Parece de uno de esos estudios? Nombre, guion y otra cosa, sin año, temporada ni nada de una versión corriente. Puede no serlo:
/// vale para lo que se enseña sin que nadie lo pida.
#[must_use]
pub fn parece_de_un_estudio(titulo: &str) -> bool {
    let con_guion = titulo.contains(" - ") || titulo.contains(" – ");
    let Some(detras) = tras_el_estudio(titulo).filter(|d| con_guion && !d.is_empty()) else {
        return false;
    };
    let corriente = |p: &String| {
        let numero = p.bytes().any(|b| b.is_ascii_digit());
        numero || DE_UNA_VERSION.contains(&p.as_str())
    };
    !detras.iter().any(corriente)
}

/// ¿Es para adultos? Lo dice su fuente o, donde se equivoca, su título.
#[must_use]
pub fn es_adulto(categoria: Category, titulo: &str) -> bool {
    if categoria == Category::Adult {
        return true;
    }
    let palabras = tokenize_fold(titulo);
    let clara = |p: &str| SOLO_ADULTOS.contains(&p);
    let sueltas = despegadas(titulo);
    let dudosas: std::collections::HashSet<&str> = palabras
        .iter()
        .chain(&sueltas)
        .map(String::as_str)
        .filter(|p| SOSPECHOSAS.contains(p))
        .collect();
    es_de_un_estudio(&palabras)
        || lo_dice_una_etiqueta(categoria, titulo)
        || dudosas.len() > 1
        || de_ver_o_sin_clase(categoria)
            && tras_el_estudio(titulo).is_some_and(|detras| {
                let suya = |p: &String| DE_ESE_ESTUDIO.contains(&p.as_str());
                !dudosas.is_empty() || detras.iter().any(suya)
            })
        || palabras
            .iter()
            .enumerate()
            // «xXx» al principio es la película de acción.
            .any(|(i, p)| clara(p) || p == "xxx" && i > 0 && !es_el_treinta(&palabras[i - 1]))
}

fn de_ver_o_sin_clase(categoria: Category) -> bool {
    matches!(
        categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Otros
    )
}

/// ¿Podría serlo? Basta una palabra que lo haga pensar: para lo que se enseña sin que nadie lo pida.
#[must_use]
pub fn insinua_adultos(titulo: &str) -> bool {
    es_adulto(Category::Otros, titulo)
        || parece_de_un_estudio(titulo)
        || tokenize_fold(titulo)
            .iter()
            .chain(&despegadas(titulo))
            .any(|p| SOSPECHOSAS.contains(&p.as_str()) || p == "xxx")
}

/// Entre qué contenido se busca, por la categoría o por lo que dice la persona.
#[must_use]
pub fn donde_se_busca(texto: &str, categoria: Option<Category>) -> Donde {
    if pide_adultos(texto) {
        Donde::EntreAdultos
    } else {
        Donde::de(categoria)
    }
}

/// ¿Es algo que no se busca en ningún sitio? Se mira antes de preguntar a nadie.
#[must_use]
pub fn consulta_vetada(texto: &str, categoria: Option<Category>) -> bool {
    vetado(texto, donde_se_busca(texto, categoria))
}

/// ¿Pide la persona, con sus palabras, contenido para adultos?
#[must_use]
pub fn pide_adultos(texto: &str) -> bool {
    tokenize_fold(texto).iter().any(|p| {
        SOLO_ADULTOS.contains(&p.as_str()) || matches!(p.as_str(), "xxx" | "erotico" | "erotica")
    })
}

/// Lo que se le pregunta a una fuente: sin el «música de» o el «búscame» de quien habla, que ningún
/// buscador entiende, y sin pasar de lo que aceptan.
#[must_use]
pub fn consulta_para_fuentes(texto: &str, categoria: Option<Category>) -> String {
    // La que tiene un tope menor recorta la suya; esto solo pone fin a un texto pegado sin querer.
    const PALABRAS: usize = 60;
    const BYTES: usize = 500;
    const A_LA_APP: [&str; 2] = ["buscame", "descargame"];
    // «Música de cámara» o «Canciones de Navidad» son nombres: solo sobran al pedir música.
    const DE_MUSICA: [&str; 5] = [
        "musica libre de",
        "musica de",
        "canciones de",
        "free music by",
        "music by",
    ];
    let musica = categoria == Some(Category::Music);
    let delante = A_LA_APP.iter().chain(DE_MUSICA.iter().filter(|_| musica));
    let mut palabras: Vec<&str> = texto.split_whitespace().collect();
    // Varias pasadas: «búscame música libre de…» lleva dos.
    while let Some(n) = delante.clone().find_map(|frase| {
        let n = frase.split(' ').count();
        let empieza = palabras.len() > n
            && palabras[..n]
                .iter()
                .zip(frase.split(' '))
                .all(|(p, f)| tokenize_fold(p) == [f]);
        empieza.then_some(n)
    }) {
        palabras.drain(..n);
    }
    let mut salida = String::new();
    for palabra in palabras.into_iter().take(PALABRAS) {
        let hueco = usize::from(!salida.is_empty());
        if salida.len() + hueco + palabra.len() > BYTES {
            if salida.is_empty() {
                salida = palabra.chars().take(BYTES / 4).collect();
            }
            break;
        }
        salida.push_str(if hueco == 1 { " " } else { "" });
        salida.push_str(palabra);
    }
    salida
}

/// Relevancia: cobertura de los tokens de la query en el título (case-insensitive y sin acentos).
/// Un token numérico que coincida con el season/episode del título también cuenta, los tokens de
/// idioma español aceptan etiquetas equivalentes (`castellano`, `latino`, `dual`, `multi`, `vose`),
/// y los nombres de familia de modelo (`qwen`) coinciden con variantes versionadas (`qwen4`).
pub fn relevance(query: &str, title: &str) -> f64 {
    relevancia_de(query, title, &crate::hit::parse_quality(title))
}

fn relevancia_de(query: &str, title: &str, leido: &Quality) -> f64 {
    let query_tokens = tokenize_fold(query);
    if query_tokens.is_empty() {
        return 0.5; // browse sin query: neutral
    }
    let dichas = Dichas::de(title);
    let title_tokens = dichas.para(&query_tokens);
    let mut matched = 0.0;
    for token in &query_tokens {
        if es_token_idioma_es(token) {
            matched += coincidencia_idioma_es(title_tokens);
            continue;
        }
        if lleva(title_tokens, token) {
            matched += 1.0;
            continue;
        }
        if let Ok(num) = token.parse::<i64>()
            && (Some(num) == leido.season || Some(num) == leido.episode)
        {
            matched += 1.0;
        }
    }
    (matched / query_tokens.len() as f64).clamp(0.0, 1.0)
}

/// Salud del swarm: curva log de seeders (0.5 neutral sin dato de seeders).
pub fn swarm_health(seeders: Option<u64>, saturation: f64) -> f64 {
    let Some(seeders) = seeders else { return 0.5 };
    let seeders = seeders as f64;
    if seeders <= 0.0 {
        return 0.0;
    }
    (seeders.ln() / saturation.ln()).clamp(0.0, 1.0)
}

/// Frescura: decay exponencial por edad en días (0.5 neutral sin fecha).
pub fn freshness(added: Option<i64>, now: i64, half_life_days: f64) -> f64 {
    let Some(added) = added else { return 0.5 };
    let age_days = (now - added).max(0) as f64 / 86_400.0;
    (-age_days / half_life_days).exp()
}

/// Penalizaciones fake (heurísticas TPB-style). Devuelve el peso acumulado y las razones (para
/// diagnóstico y tests).
pub fn fake_penalties(hit: &SearchHit) -> (f64, Vec<String>) {
    let mut penalty = 0.0;
    let mut reasons = Vec::new();
    let media = matches!(
        hit.category,
        Category::Movies | Category::Tv | Category::Anime | Category::Adult
    );
    let title = hit.title.to_lowercase();

    // size-vs-content: media con tamaño ridículo (fake bait o .txt).
    if let Some(size) = hit.size {
        if media && size < 10 * 1024 * 1024 {
            penalty += if size < 1024 * 1024 { 0.30 } else { 0.20 };
            reasons.push("size-vs-content".to_owned());
        }
        if size == 0 {
            penalty += 0.15;
            reasons.push("size-cero".to_owned());
        }
    }

    // seeders=0: swarm muerto (los userscripts de TPB lo marcan sospechoso).
    if hit.seeders == Some(0) {
        penalty += 0.10;
        reasons.push("seeders-cero".to_owned());
    }

    // ejecutables en categorías media: bait .exe/.scr/.bat/.lnk/.msi/.vbs.
    if media {
        for ext in [".exe", ".scr", ".bat", ".lnk", ".msi", ".vbs"] {
            if title.contains(ext) {
                penalty += 0.25;
                reasons.push("ejecutable-en-media".to_owned());
                break;
            }
        }
    }

    (penalty, reasons)
}

fn penalizaciones_de(hit: &SearchHit, query: &str, leido: &Quality) -> (f64, Vec<String>) {
    let q_tokens = tokenize_fold(query);
    if q_tokens.is_empty() {
        return (0.0, vec![]);
    }
    let t_tokens = tokenize_fold(&hit.title);
    let q_lower = query.to_lowercase();
    let t_lower = hit.title.to_lowercase();
    let mut penalty = 0.0;
    let mut reasons = Vec::new();

    // Temporada / episodio pedido vs título.
    let (q_season, q_ep) = extraer_temp_ep_tokens(&q_tokens);
    let (t_season, t_ep) = (
        leido.season.or_else(|| extraer_temp_ep_tokens(&t_tokens).0),
        leido
            .episode
            .or_else(|| extraer_temp_ep_tokens(&t_tokens).1),
    );
    if let Some(qs) = q_season {
        if let Some(ts) = t_season
            && ts != qs
            && !cubre_rango_temporada(&t_lower, qs)
        {
            penalty += 0.35;
            reasons.push("otra-temporada".to_owned());
        } else if q_ep.is_none() && t_ep.is_some() {
            penalty += 0.06;
            reasons.push("episodio-suelto".to_owned());
        }
    }

    // Extras no pedidos: banda sonora, tráiler, sample, teaser…
    const EXTRAS: [&str; 8] = [
        "soundtrack",
        "ost",
        "score",
        "trailer",
        "teaser",
        "sample",
        "featurette",
        "camrip",
    ];
    if EXTRAS
        .iter()
        .any(|w| t_tokens.iter().any(|t| t == w) && !q_tokens.iter().any(|q| q == w))
    {
        penalty += 0.30;
        reasons.push("extra-no-pedido".to_owned());
    }

    // Packs / trilogías / colecciones no pedidas.
    const PACKS: [&str; 8] = [
        "trilogy",
        "trilogia",
        "anthology",
        "collection",
        "pack",
        "boxset",
        "quadrilogy",
        "saga",
    ];
    if PACKS
        .iter()
        .any(|w| t_tokens.iter().any(|t| t == w) && !q_tokens.iter().any(|q| q == w))
    {
        penalty += 0.18;
        reasons.push("pack-no-pedido".to_owned());
    }

    // Secuelas explícitas no pedidas (p. ej. Reloaded/Revolutions cuando se busca «matrix 1999»).
    const SECUELAS: [&str; 6] = [
        "reloaded",
        "revolutions",
        "resurrections",
        "ii",
        "iii",
        "iv",
    ];
    let tiene_part_secuela = (t_lower.contains("part 2") && !q_lower.contains("part 2"))
        || (t_lower.contains("part 3") && !q_lower.contains("part 3"))
        || (t_lower.contains("chapter 2") && !q_lower.contains("chapter 2"))
        || (t_lower.contains("chapter 3") && !q_lower.contains("chapter 3"));
    if tiene_part_secuela
        || SECUELAS.iter().any(|w| {
            t_tokens.iter().any(|t| t == w) && !q_tokens.iter().any(|q| token_coincide(q, w))
        })
    {
        penalty += 0.22;
        reasons.push("secuela-no-pedida".to_owned());
    }

    // Packs enormes (REMUX gigantes en películas o colecciones desmesuradas en series).
    if let Some(size) = hit.size {
        const GIB: u64 = 1024 * 1024 * 1024;
        if (hit.category == Category::Movies && size > 60 * GIB)
            || (hit.category == Category::Tv && size > 100 * GIB)
        {
            penalty += 0.15;
            reasons.push("pack-enorme".to_owned());
        }
    }

    (penalty, reasons)
}

fn extraer_temp_ep_tokens(tokens: &[String]) -> (Option<i64>, Option<i64>) {
    for (i, t) in tokens.iter().enumerate() {
        if let Some(rest) = t.strip_prefix('s') {
            if let Some((s, e)) = rest.split_once('e')
                && let (Ok(sn), Ok(en)) = (s.parse::<i64>(), e.parse::<i64>())
            {
                return (Some(sn), Some(en));
            }
            if !rest.is_empty()
                && rest.len() <= 2
                && let Ok(sn) = rest.parse::<i64>()
            {
                return (Some(sn), None);
            }
        }
        if matches!(t.as_str(), "season" | "temporada")
            && let Some(sig) = tokens.get(i + 1)
            && let Ok(sn) = sig.parse::<i64>()
        {
            return (Some(sn), None);
        }
        if let Some((s, e)) = t.split_once('x')
            && s.len() <= 2
            && !e.is_empty()
            && e.len() <= 2
            && let (Ok(sn), Ok(en)) = (s.parse::<i64>(), e.parse::<i64>())
        {
            return (Some(sn), Some(en));
        }
    }
    (None, None)
}

fn cubre_rango_temporada(titulo_lower: &str, season: i64) -> bool {
    let bytes = titulo_lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b's' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'-' && j + 1 < bytes.len() && bytes[j + 1] == b's' {
                let mut k = j + 2;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if let (Ok(ini), Ok(fin)) = (
                    titulo_lower[i + 1..j].parse::<i64>(),
                    titulo_lower[j + 2..k].parse::<i64>(),
                ) && (ini..=fin).contains(&season)
                {
                    return true;
                }
            }
            i = j;
        }
        i += 1;
    }
    false
}

/// Bonus de idioma al puntuar un hit respecto al idioma preferido o inferido de la consulta.
pub fn bonus_idioma(hit_idioma: Idioma, preferido: Option<Idioma>, query: &str) -> f64 {
    let objetivo = preferido.or_else(|| {
        let q_tokens = tokenize_fold(query);
        if q_tokens.iter().any(|t| t == "latino") {
            Some(Idioma::Latino)
        } else if q_tokens.iter().any(|t| t == "vose") {
            Some(Idioma::Vose)
        } else if q_tokens.iter().any(|t| es_token_idioma_es(t)) {
            Some(Idioma::Castellano)
        } else {
            None
        }
    });
    match (objetivo, hit_idioma) {
        (Some(Idioma::Castellano), Idioma::Castellano) => 0.18,
        (Some(Idioma::Castellano), Idioma::Multi) => 0.10,
        (Some(Idioma::Castellano), Idioma::Vose) => 0.07,
        (Some(Idioma::Castellano), Idioma::Latino) => 0.05,
        (Some(Idioma::Latino), Idioma::Latino) => 0.18,
        (Some(Idioma::Latino), Idioma::Multi) => 0.10,
        (Some(Idioma::Latino), Idioma::Vose) => 0.07,
        (Some(Idioma::Latino), Idioma::Castellano) => 0.05,
        (Some(Idioma::Vose), Idioma::Vose) => 0.18,
        (Some(Idioma::Vose), Idioma::Castellano) => 0.10,
        (Some(Idioma::Vose), Idioma::Latino | Idioma::Multi) => 0.08,
        (Some(Idioma::Multi), Idioma::Multi) => 0.15,
        (Some(Idioma::Multi), Idioma::Castellano | Idioma::Latino) => 0.08,
        (Some(Idioma::Ingles), Idioma::Ingles) => 0.15,
        (Some(Idioma::Ingles), Idioma::Multi) => 0.08,
        _ => 0.0,
    }
}

/// Score completo de un hit (aplica bonus de idioma preferido y penalizaciones de consulta/fake).
pub fn score(
    hit: &SearchHit,
    query: &str,
    confidence: f64,
    now: i64,
    config: &RankConfig,
    idioma_preferido: Option<Idioma>,
) -> ScoredHit {
    let leido = hit
        .quality
        .clone()
        .unwrap_or_else(|| crate::hit::parse_quality(&hit.title));
    let relevance = relevancia_de(query, &hit.title, &leido);
    let swarm = swarm_health(hit.seeders, config.swarm_saturation);
    let fresh = freshness(hit.added, now, config.freshness_half_life_days);
    let (fake_pen, _) = fake_penalties(hit);
    let (query_pen, _) = penalizaciones_de(hit, query, &leido);
    let penalty = (fake_pen + query_pen).min(config.max_penalty);
    let efectivo = if hit.idioma == Idioma::NoDice {
        crate::idioma::detectar(&hit.title)
    } else {
        hit.idioma
    };
    let lang_bonus = bonus_idioma(efectivo, idioma_preferido, query);
    let total = config.relevance * relevance
        + config.swarm * swarm
        + config.freshness * fresh
        + config.confidence * confidence
        + lang_bonus
        - penalty;
    ScoredHit {
        hit: hit.clone(),
        score: ScoreBreakdown {
            relevance,
            swarm,
            freshness: fresh,
            confidence,
            penalty,
            total: total.clamp(0.0, 1.0),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::SourceKind;

    fn hit(title: &str, seeders: Option<u64>, size: Option<u64>) -> SearchHit {
        SearchHit {
            title: title.to_owned(),
            source: SourceKind::Torznab,
            category: Category::Movies,
            category_code: None,
            infohash: None,
            magnet: None,
            torrent_url: None,
            descarga_directa: None,
            idioma: crate::idioma::detectar(title),
            trackers: vec![],
            size,
            seeders,
            leechers: None,
            file_count: None,
            grabs: None,
            added: None,
            imdb_id: None,
            sha256s: vec![],
            quality: None,
            source_url: None,
            private: false,
            trusted: None,
            tambien_en: vec![],
            video: None,
            procedencia: Default::default(),
        }
    }

    #[test]
    fn nombrar_lo_que_se_busca_no_es_compartir_una_palabra() {
        let nombra = |buscado: &str, texto: &str| super::nombra(&palabras_clave(buscado), texto);
        let cancion = "Ana MacLeod Canon in D";
        for (buscado, texto) in [
            (cancion, "musica-Ana-MacLeod-Canon-in-D-Major.mp3"),
            (cancion, "Ana McLeod - Canon in D"),
            ("don quijote", "El Quijote"),
            ("don quijote", "Don Quixote de la Mancha"),
            ("frankenstein mary shelley", "Frankenstein (1818).epub"),
            ("big buk bunny", "Big Buck Bunny 1080p"),
            (
                "la noche de los muertos vivientes",
                "Noche muertos vivientes 1968",
            ),
            ("the who", "The Who - Tommy"),
            ("don quijote", "Quijote ilustrado de Cervantes"),
            ("endless sky", "Endless Sky v0.10.8b"),
            ("endless sky", "EndlessSky-win64.zip"),
            ("pioneer one", "Pioneer.One.S01E06.XviD-VODO.avi"),
            ("big buck bunny", "Big BuckBunny2.mp4"),
        ] {
            assert!(nombra(buscado, texto), "{buscado}: {texto}");
        }
        for (buscado, texto) in [
            (cancion, "Ana S01E01 1080p"),
            (cancion, "Ana Gates I m Him 2 2025"),
            (cancion, "THE CANON OF BALLS v1.4.5"),
            (cancion, "METAL SUITS Build 19339291"),
            (cancion, "Pachelbel's Greatest Hit Canon In D"),
            ("frankenstein mary shelley", "Mary Poppins"),
            ("tears of steel", "Man of Steel 2013"),
            ("endless sky", "Endless Ocean Luminous v1.0.1"),
            ("endless sky", "ENDLESS Legend 2"),
            (
                "pioneer one",
                "Forged.in.Fire.S07E20.French.Pioneer.Sword.720p.mkv",
            ),
            ("pro git", "Academind Pro | GitHub Actions"),
        ] {
            assert!(!nombra(buscado, texto), "{buscado}: {texto}");
        }
        let git = [palabras_clave("pro git")];
        assert_eq!(
            cobertura(&git, "Academind Pro | GitHub Actions"),
            Cobertura::Parte
        );
        assert_eq!(cobertura(&git, "ProGit.epub"), Cobertura::Toda);
    }

    #[test]
    fn las_palabras_de_un_nombre_van_juntas() {
        for (buscado, texto) in [
            ("broke for free", "Broke For Free Calm The Fuck Down"),
            ("broke for free", "BrokeForFree - Night Owl.mp3"),
            (
                "broke for free",
                "Favorite Artist Spotlight - Broke For Free",
            ),
            ("viaje a la luna", "Viaje fantástico a la Luna (1902)"),
            ("back to the future", "Back.to.the.Future.1985.mkv"),
            ("recetas con pollo", "Recetas de pollo"),
            ("0 a.d.", "0 A.D. 0.28.0 - macOS (aarch64)"),
            ("0 a.d.", "0ad-0.27.1-win32.exe"),
        ] {
            let orden = EnSuOrden::de(buscado).expect("importa el orden");
            assert!(orden.lo_dice(texto), "{buscado}: {texto}");
        }
        for (buscado, texto) in [
            (
                "broke for free",
                "Beat The Silence - Broke In Summer | Free Background Music",
            ),
            ("broke for free", "FLAT BROKE IN THE FREE MARKET"),
            ("broke for free", "Breaking Free From Broke"),
            ("broke for free", "How to Go Broke"),
            ("viaje a la luna", "La web de viajes que sueña con la Luna"),
            ("viaje a la luna", "Viaje al centro de la Luna"),
            ("0 a.d.", "Yakuza 0 Director s Cut v1 11"),
            ("0 a.d.", "Pocket 4000 A.D. v1.0"),
            ("0 a.d.", "Warhammer 40000 Dawn of War IV"),
        ] {
            let orden = EnSuOrden::de(buscado).expect("importa el orden");
            assert!(!orden.lo_dice(texto), "{buscado}: {texto}");
        }
        // Solo los junta un «de», no los junta nada o son más de dos: da igual cuál vaya delante.
        for buscado in [
            "historia de la música",
            "tears of steel",
            "beethoven sinfonía",
            "guerra y paz en rusia",
            "matrix",
            "",
        ] {
            assert_eq!(EnSuOrden::de(buscado), None, "{buscado}");
        }
    }

    #[test]
    fn relevancia_es_cobertura_de_tokens() {
        assert!((relevance("the witch", "The Witch 2021 1080p") - 1.0).abs() < 1e-9);
        assert!((relevance("the witch", "Matrix") - 0.0).abs() < 1e-9);
        assert!(
            (relevance("dexter season 2", "Dexter Resurrection S02E09") - 0.666_666_666).abs()
                < 1e-6
        );
        // Browse sin query: neutral 0.5.
        assert!((relevance("", "algo") - 0.5).abs() < 1e-9);
    }

    #[test]
    fn salud_swarm_curva_log_y_neutral() {
        assert!((swarm_health(None, 500.0) - 0.5).abs() < 1e-9);
        assert!((swarm_health(Some(0), 500.0) - 0.0).abs() < 1e-9);
        assert!((swarm_health(Some(500), 500.0) - 1.0).abs() < 1e-9);
        assert!(swarm_health(Some(100), 500.0) > swarm_health(Some(10), 500.0));
        assert!(swarm_health(Some(1000), 500.0) <= 1.0);
    }

    #[test]
    fn frescura_decay_y_neutral() {
        let now = 1_000_000;
        assert!((freshness(None, now, 90.0) - 0.5).abs() < 1e-9);
        assert!((freshness(Some(now), now, 90.0) - 1.0).abs() < 1e-9);
        let edad_90_dias = now - 90 * 86_400;
        assert!((freshness(Some(edad_90_dias), now, 90.0) - 0.3678).abs() < 1e-3);
        // Fecha futura (reloj adelantado) no da negativo.
        assert!(freshness(Some(now + 10), now, 90.0) <= 1.0);
    }

    #[test]
    fn penalizaciones_fake_heuristicas() {
        // Media de 5 MB → size-vs-content.
        let (p, r) = fake_penalties(&hit("Movie 5MB", Some(50), Some(5 * 1024 * 1024)));
        assert!((p - 0.20).abs() < 1e-9);
        assert_eq!(r, vec!["size-vs-content"]);
        // Media de 500 KB → tope alto.
        let (p, _) = fake_penalties(&hit("Movie 500KB", Some(50), Some(500 * 1024)));
        assert!((p - 0.30).abs() < 1e-9);
        // seeders cero + ejecutable en media.
        let (p, r) = fake_penalties(&hit("Instalador.exe", Some(0), Some(5_000_000_000)));
        assert!((p - 0.35).abs() < 1e-9); // 0.10 seeders + 0.25 ejecutable
        assert_eq!(r, vec!["seeders-cero", "ejecutable-en-media"]);
        // Games de 5 MB: no es size-vs-content (no media).
        let mut games = hit("Game 5MB", Some(50), Some(5 * 1024 * 1024));
        games.category = Category::Games;
        let (p, _) = fake_penalties(&games);
        assert!((p - 0.0).abs() < 1e-9);
    }

    #[test]
    fn score_combinado_y_tope_de_penalizacion() {
        let config = RankConfig::default();
        let now = 1_000_000;
        // relevance 1.0, swarm(500)=1.0, frescura 1.0, confianza 1.0 → 0.5+0.3+0.1+0.1 = 1.0
        let mut h = hit("The Witch 1080p", Some(500), Some(9_000_000_000));
        h.added = Some(now);
        let scored = score(&h, "the witch", 1.0, now, &config, None);
        assert!((scored.score.total - 1.0).abs() < 1e-9);
        // Penalización enorme acotada a max_penalty 0.5.
        let mut bad = hit("Movie.exe", Some(0), Some(1024));
        bad.added = Some(now);
        let scored = score(&bad, "movie", 1.0, now, &config, None);
        assert!(scored.score.penalty <= 0.5);
        assert!(scored.score.total >= 0.0);
    }

    #[test]
    fn ranking_real_the_last_of_us_s02() {
        let config = RankConfig::default();
        let now = 1_797_000_000;
        let q = "the last of us s02";
        let mut s02_pack = hit(
            "The Last of Us (2023) S02 (1080p BluRay x265 10bit EAC3 Atmos 7.1 Ghost)",
            Some(229),
            Some(33_608_119_091),
        );
        s02_pack.category = Category::Tv;
        let mut s02_enorme = hit(
            "The.Last.Of.Us.S02.COMPLETE.2160p.UHD.BluRay.REMUX.DV.P7.HDR.MULTi.TrueHD-BTM",
            Some(49),
            Some(233_142_774_408),
        );
        s02_enorme.category = Category::Tv;
        let mut s02_ep = hit(
            "The Last of Us S02E04 1080p WEB H264-SuccessfulCrab",
            Some(299),
            Some(3_575_560_273),
        );
        s02_ep.category = Category::Tv;
        let mut s01 = hit(
            "The.Last.Of.Us.2023.S01.1080p.10bit.BluRay.AAC7.1.HEVC.x265-Vyndros",
            Some(321),
            Some(14_526_648_539),
        );
        s01.category = Category::Tv;

        let sc_pack = score(&s02_pack, q, 0.9, now, &config, None);
        let sc_ep = score(&s02_ep, q, 0.9, now, &config, None);
        let sc_enorme = score(&s02_enorme, q, 0.9, now, &config, None);
        let sc_s01 = score(&s01, q, 0.9, now, &config, None);
        assert!(sc_pack.score.total > sc_ep.score.total);
        assert!(sc_pack.score.total > sc_enorme.score.total);
        assert!(sc_pack.score.total > sc_s01.score.total);
        assert!(sc_ep.score.total > sc_s01.score.total);
    }

    #[test]
    fn ranking_real_ubuntu_2604_y_qwen_gguf() {
        let config = RankConfig::default();
        let now = 1_797_000_000;

        let mut u26 = hit(
            "ubuntu-26.04-desktop-amd64.iso",
            Some(102),
            Some(6_517_612_871),
        );
        u26.category = Category::Programas;
        let mut u24 = hit(
            "ubuntu-24.04.1-desktop-amd64.iso",
            Some(56),
            Some(6_206_227_742),
        );
        u24.category = Category::Programas;
        let mut ulibro = hit(
            "Clinton D., Negus C. Ubuntu Linux Bible 11ed 2025",
            Some(34),
            Some(8_556_380),
        );
        ulibro.category = Category::Libros;
        assert!(
            score(&u26, "ubuntu 26.04", 0.9, now, &config, None)
                .score
                .total
                > score(&u24, "ubuntu 26.04", 0.9, now, &config, None)
                    .score
                    .total
        );
        assert!(
            score(&u26, "ubuntu 26.04", 0.9, now, &config, None)
                .score
                .total
                > score(&ulibro, "ubuntu 26.04", 0.9, now, &config, None)
                    .score
                    .total
        );

        let mut gguf = hit(
            "dealignai/Qwen4-35B-A3B-ABLITERATED-GGUF",
            Some(18),
            Some(23_000),
        );
        gguf.category = Category::Modelos;
        let mut sin_gguf = hit("Qwen/Qwen4-35B-A3B", Some(133), Some(113_675_734_170));
        sin_gguf.category = Category::Modelos;
        let sc_gguf = score(&gguf, "qwen gguf", 0.9, now, &config, None);
        let sc_sin = score(&sin_gguf, "qwen gguf", 0.9, now, &config, None);
        assert!((sc_gguf.score.relevance - 1.0).abs() < 1e-9);
        assert!(sc_gguf.score.total > sc_sin.score.total);
    }

    #[test]
    fn ranking_pondera_idioma_preferido() {
        let config = RankConfig::default();
        let now = 1_797_000_000;
        let cast = hit("Dune 2021 1080p Castellano", Some(30), Some(4_000_000_000));
        let lat = hit("Dune 2021 1080p Latino", Some(30), Some(4_000_000_000));
        let eng = hit("Dune 2021 1080p ENG", Some(200), Some(4_000_000_000));

        let s_cast = score(
            &cast,
            "dune 2021",
            0.9,
            now,
            &config,
            Some(Idioma::Castellano),
        );
        let s_lat = score(
            &lat,
            "dune 2021",
            0.9,
            now,
            &config,
            Some(Idioma::Castellano),
        );
        let s_eng = score(
            &eng,
            "dune 2021",
            0.9,
            now,
            &config,
            Some(Idioma::Castellano),
        );
        assert!(s_cast.score.total > s_lat.score.total);
        assert!(s_cast.score.total > s_eng.score.total);

        let s_lat_pref = score(&lat, "dune 2021", 0.9, now, &config, Some(Idioma::Latino));
        let s_cast_pref = score(&cast, "dune 2021", 0.9, now, &config, Some(Idioma::Latino));
        assert!(s_lat_pref.score.total > s_cast_pref.score.total);
    }

    /// Cien que lo son y cien que lo parecen o que no: con «Up» para una niña salió la de 1976.
    #[test]
    fn se_separa_lo_de_adultos_sin_esconder_lo_demas() {
        let mut mal = Vec::new();
        let mut cuantos = [0, 0];
        for linea in include_str!("rank/adultos.tsv").lines().skip(1) {
            let campos: Vec<&str> = linea.split('\t').collect();
            let [es, clase, titulo] = campos[..] else {
                panic!("{linea}");
            };
            let clase = match clase {
                "cine" => Category::Movies,
                "serie" => Category::Tv,
                "anime" => Category::Anime,
                "juego" => Category::Games,
                "libro" => Category::Libros,
                "musica" => Category::Music,
                _ => Category::Otros,
            };
            let es = es == "sí";
            cuantos[usize::from(es)] += 1;
            if es_adulto(clase, titulo) != es {
                mal.push(format!("{es}: {titulo}"));
            }
        }
        assert_eq!(cuantos, [104, 104]);
        assert!(mal.is_empty(), "{} mal:\n{}", mal.len(), mal.join("\n"));
    }

    #[test]
    fn por_el_genero_de_su_ficha_se_sabe_si_es_de_adultos() {
        for genero in [
            "película erótica",
            "cine pornográfico",
            "erotic film",
            "sexploitation",
            "色情片",
        ] {
            assert!(es_genero_de_adultos(genero), "{genero}");
        }
        for genero in [
            "thriller erótico",
            "comedia sexual",
            "drama",
            "cine para adultos jóvenes",
            "animación",
        ] {
            assert!(!es_genero_de_adultos(genero), "{genero}");
        }
    }

    /// Sin la fuente ni la categoría, a veces solo lo dice el estudio, y en una sola palabra pegada.
    #[test]
    fn el_estudio_de_adultos_se_reconoce_aunque_vaya_pegado() {
        for titulo in [
            "[TeenPies] Una Actriz - Un Título Corriente (18.12.2017) rq.mp4",
            "[BigTitsRoundAsses] Otra Actriz - Otro Título (26.07.2018) rq.mp4",
            "SisLovesMe.23.01.05.Alguien.1080p.mp4",
            "NuevoHornyTits.S01E02.mkv",
        ] {
            assert!(es_adulto(Category::Otros, titulo), "{titulo}");
        }
        for titulo in [
            "Teen Titans Go! T5",
            "Great Tits of Europe (documental)",
            "American Pie (1999)",
            "Cum Sancto Spiritu - Misa en si menor",
            "Assassin's Creed Mirage",
            "McDonald and Dodds S01E01",
            "Teen Wolf (1985)",
            "Kick-Ass (2010)",
            "Sex Education S01",
            "Moby Dick",
        ] {
            assert!(!es_adulto(Category::Otros, titulo), "{titulo}");
        }
    }

    #[test]
    fn una_senal_clara_de_adultos_basta_y_las_ambiguas_van_de_dos_en_dos() {
        for titulo in [
            "OnlyFans 26 11 16 Barbie Angel For GTA VI",
            "Naughty America - Office 2026",
            "Anal Teen Vol 3",
            "Horny Stepson Fucks (January 8, 2026)",
            "Dirty Mother Fuckers 7.ANAL",
            "Monster Curves - Pleasure",
            "Su hijastro follando con Panties",
        ] {
            assert!(es_adulto(Category::Libros, titulo), "{titulo}");
        }
        for titulo in [
            "Sex Education S01",
            "The Only Way Is Essex",
            "Adult Swim Collection",
            "Barbie (2023) 1080p",
            "xXx (2002) 1080p",
            "America the Beautiful",
            "Evil Angel (2009) 1080p",
            "Digital Playground for Kids",
        ] {
            assert!(!es_adulto(Category::Otros, titulo), "{titulo}");
        }
        for pedido in ["onlyfans", "brazzers 2026"] {
            assert!(pide_adultos(pedido), "{pedido}");
        }
    }

    #[test]
    fn para_ensenarlo_sin_que_nadie_lo_pida_basta_una_duda() {
        for titulo in [
            "Sex Education S01",
            "OnlyFans 26",
            "xXx (2002)",
            "Treasure Island - Night Shift",
        ] {
            assert!(insinua_adultos(titulo), "{titulo}");
        }
        for titulo in [
            "Metropolis (1927)",
            "Treasure Island (1950) 1080p",
            "Treasure Island - Part 2",
            "Treasure Island 2026 S01E01 - Chapter 1",
            "The Way Is Essex",
            "Adult Swim Collection",
        ] {
            assert!(!insinua_adultos(titulo), "{titulo}");
        }
    }

    #[test]
    fn lo_mismo_escrito_de_otra_manera_cuenta_entero() {
        let toda = |consulta: &str, titulo: &str| {
            cobertura(&[palabras_clave(consulta)], titulo) == Cobertura::Toda
        };
        for (consulta, titulo) in [
            ("spiderman", "Spider-Man (2002)"),
            ("spider-man", "SpiderMan.2002.1080p"),
            ("rocky 4", "Rocky IV (1985)"),
            ("Rocky IV", "Rocky 4 1985"),
            ("gta v", "GTA 5 repack"),
            ("gta 5", "GTA V"),
            ("episodio nacional", "Episodios nacionales, Galdós"),
            ("METRÓPOLIS", "metropolis.1927"),
            ("la guerra y la paz", "Paz y guerra"),
            ("C programming", "Programming in C, 4th edition"),
            ("Vitamina D", "vitamina-d"),
            ("pan's labyrinth", "Pan Labyrinth 2006"),
            ("Łódź", "Lodz"),
        ] {
            assert!(toda(consulta, titulo), "{consulta}: {titulo}");
        }
        for (consulta, titulo) in [
            ("ali", "a li"),
            ("ali", "alien"),
            ("live", "li ve"),
            ("C programming", "Programming in Rust"),
            ("R", "Rust"),
            ("malcolm x", "Malcolm 10"),
            ("rocky 4", "Rocky III"),
            ("1984", "MCMLXXXIV"),
        ] {
            assert!(!toda(consulta, titulo), "{consulta}: {titulo}");
        }
    }

    #[test]
    fn lo_escrito_llega_entero_a_las_fuentes() {
        let largo = "quiero encontrar una película antigua muda en blanco y negro sobre un vampiro \
                     llamado conde Orlok, dirigida por Murnau en Alemania durante los años veinte: \
                     Nosferatu";
        assert!(consulta_para_fuentes(largo, None).ends_with("Nosferatu"));
        assert_eq!(consulta_para_fuentes("C++", None), "C++");
        let pegado = "palabra ".repeat(500);
        assert!(consulta_para_fuentes(&pegado, None).len() <= 500);
    }
}

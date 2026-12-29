//! Pasa las listas públicas contra anuncios y rastreo (formato de Adblock Plus) a las reglas que entiende
//! WebKit, que las compila y las aplica él: ningún código nuestro ve lo que se navega.
//!
//! Las listas las baja la app en el Mac de cada persona y no van dentro de ella: `EasyList` y compañía son
//! GPL-3 o CC BY-SA 3.0. Lo que WebKit no sabe hacer (guiones, sustituciones, selectores con lógica) se deja
//! fuera: una regla que no compila tira todas las que van con ella.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

/// Las que caben juntas. WebKit admite 150.000 y tarda más que en proporción; así, además, se compilan a la
/// vez.
const POR_TANDA: usize = 40_000;
/// Selectores que comparten una regla. Si uno no vale, WebKit se salta la regla entera.
const SELECTORES: usize = 40;
/// Una lista que mida más no es una lista.
pub const MAX_LISTA: usize = 24 * 1024 * 1024;

/// Lo que ocupan como mucho todas las reglas juntas. Las de verdad no llegan a la mitad: con más, alguna lista ha crecido
/// lo que no debe, y quien las lee tampoco las cargaría.
pub const MAX_REGLAS: usize = 96 * 1024 * 1024;

/// Lo que cuelga de cualquier servidor, delante de un nombre.
const DELANTE: &str = "^[^:]+://+([^:/]+\\.)?";
/// Lo que separa dos trozos de una dirección.
const SEPARA: &str = "[^a-zA-Z0-9_.%-]";

/// Las listas, por dónde se piden.
pub const LISTAS: [(&str, &str); 3] = [
    ("anuncios", "https://easylist.to/easylist/easylist.txt"),
    ("rastreo", "https://easylist.to/easylist/easyprivacy.txt"),
    (
        "espanol",
        "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
    ),
];

/// ¿Es de verdad una lista? Un servidor caído contesta con una página.
#[must_use]
pub fn es_una_lista(texto: &str) -> bool {
    texto.len() <= MAX_LISTA
        && texto.trim_start_matches('\u{feff}').starts_with("[Adblock")
        && texto.lines().count() > 100
}

/// Pasa las listas a las de WebKit. Cada una es un JSON que se compila por su cuenta. Van primero las que bloquean y al
/// final los huecos que se esconden. Nada si no caben todas: unas pocas parecerían el filtro entero.
#[must_use]
pub fn pasar(textos: &[&str]) -> Option<Vec<String>> {
    pasar_en(textos, MAX_REGLAS)
}

fn pasar_en(textos: &[&str], tope: usize) -> Option<Vec<String>> {
    let mut bloquea: Vec<Value> = Vec::new();
    let mut deja: Vec<Value> = Vec::new();
    let mut esconde = Esconde::default();
    for linea in textos.iter().flat_map(|t| t.lines()) {
        let linea = linea.trim();
        if linea.is_empty() || linea.starts_with('!') || linea.starts_with("[Adblock") {
            continue;
        }
        if esconde.leer(linea) {
            continue;
        }
        match linea.strip_prefix("@@") {
            Some(suya) => deja.extend(de_red(suya, true)),
            None => bloquea.extend(de_red(linea, false)),
        }
    }
    let mut queda = tope;
    let mut salen = Vec::new();
    // Se cuenta según salen: lo que se deja pasar se repite en cada una, y una lista hecha a propósito las haría enormes.
    let mut poner = |tanda: String| {
        queda = queda.checked_sub(tanda.len())?;
        salen.push(tanda);
        Some(())
    };
    for tanda in bloquea.chunks(POR_TANDA) {
        // Lo que se deja pasar solo cuenta dentro de su lista: va detrás en todas.
        let todas: Vec<&Value> = tanda.iter().chain(&deja).collect();
        poner(json!(todas).to_string())?;
    }
    let esconde = esconde.reglas();
    if !esconde.is_empty() {
        poner(Value::Array(esconde).to_string())?;
    }
    Some(salen)
}

/// Los huecos de los anuncios: por selector, en qué webs se esconde y en cuáles no.
#[derive(Default)]
struct Esconde<'a> {
    de_todas: BTreeSet<&'a str>,
    /// Web → lo que se esconde en ella.
    de_algunas: BTreeMap<String, BTreeSet<&'a str>>,
    /// Selector → las webs en las que se queda.
    salvo: BTreeMap<&'a str, BTreeSet<String>>,
}

impl<'a> Esconde<'a> {
    /// Dice si la línea era de estas, aunque no se haya podido aprovechar.
    fn leer(&mut self, linea: &'a str) -> bool {
        // «#@#» antes que «##»: la segunda no aparece dentro de la primera, pero un selector lleva almohadillas.
        let corte = linea.find('#').and_then(|i| {
            ["#@#", "##", "#?#", "#$#", "#@?#", "#@$#", "#%#"]
                .iter()
                .find(|m| linea[i..].starts_with(**m))
                .map(|m| (i, *m))
        });
        let Some((i, marca)) = corte else {
            return false;
        };
        let (webs, selector) = (&linea[..i], linea[i + marca.len()..].trim());
        if !matches!(marca, "##" | "#@#") || !vale_de_selector(selector) {
            return true;
        }
        let (en, no): (Vec<String>, Vec<String>) = repartir(webs.split(','));
        if marca == "#@#" {
            if en.is_empty() {
                self.de_todas.remove(selector);
            }
            self.salvo.entry(selector).or_default().extend(en);
            return true;
        }
        if en.is_empty() {
            self.de_todas.insert(selector);
            self.salvo.entry(selector).or_default().extend(no);
        } else {
            for web in en {
                self.de_algunas.entry(web).or_default().insert(selector);
            }
        }
        true
    }

    fn reglas(self) -> Vec<Value> {
        let sin = |selector: &str| self.salvo.get(selector).filter(|w| !w.is_empty());
        let mut salen = Vec::new();
        let (con_salvo, sueltos): (Vec<&str>, Vec<&str>) =
            self.de_todas.iter().partition(|s| sin(s).is_some());
        for varios in sueltos.chunks(SELECTORES) {
            salen.push(ocultar(&varios.join(", "), None));
        }
        for selector in con_salvo {
            let webs: Vec<String> = sin(selector).into_iter().flatten().cloned().collect();
            salen.push(ocultar(selector, Some(("unless-domain", webs))));
        }
        for (web, selectores) in &self.de_algunas {
            let suyos: Vec<&str> = selectores
                .iter()
                .filter(|s| sin(s).is_none_or(|w| !w.contains(web)))
                .copied()
                .collect();
            for varios in suyos.chunks(SELECTORES) {
                salen.push(ocultar(
                    &varios.join(", "),
                    Some(("if-domain", vec![web.clone()])),
                ));
            }
        }
        salen
    }
}

fn ocultar(selector: &str, donde: Option<(&str, Vec<String>)>) -> Value {
    let mut cuando = Map::new();
    cuando.insert("url-filter".to_owned(), json!(".*"));
    if let Some((como, webs)) = donde {
        cuando.insert(como.to_owned(), json!(webs));
    }
    json!({"trigger": cuando, "action": {"type": "css-display-none", "selector": selector}})
}

/// Selectores de CSS de verdad: los de los bloqueadores («:has-text», «+js(…)») no lo son, y con llaves se
/// podría escribir otra cosa.
fn vale_de_selector(s: &str) -> bool {
    const SUYOS: [&str; 16] = [
        ":-abp-",
        ":has-text(",
        ":contains(",
        ":matches-",
        ":upward(",
        ":xpath(",
        ":style(",
        ":remove(",
        ":nth-ancestor(",
        ":min-text-length(",
        ":watch-attr(",
        ":others(",
        ":if(",
        ":if-not(",
        "+js(",
        "^script",
    ];
    !s.is_empty()
        && s.len() < 1_000
        && s.is_ascii()
        && !s.contains(['{', '}', '\\'])
        && !SUYOS.iter().any(|m| s.contains(m))
}

/// Las webs en las que sí y en las que no («~»), como las quiere WebKit: con «*» delante cuentan las que
/// cuelgan de ellas.
fn repartir<'a>(webs: impl Iterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
    let (mut en, mut no) = (Vec::new(), Vec::new());
    for web in webs.map(str::trim).filter(|w| !w.is_empty()) {
        let (cual, web) = match web.strip_prefix('~') {
            Some(web) => (&mut no, web),
            None => (&mut en, web),
        };
        let limpia = web
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
        if limpia {
            cual.push(format!("*{}", web.to_ascii_lowercase()));
        }
    }
    (en, no)
}

/// Una regla de lo que se pide a la red. Nada si WebKit no la sabe hacer: a medias bloquearía de más.
fn de_red(linea: &str, deja: bool) -> Option<Value> {
    let (patron, opciones) = match linea.rfind('$') {
        // El «$» de una dirección no lleva detrás opciones.
        Some(i) if parece_de_opciones(&linea[i + 1..]) => (&linea[..i], Some(&linea[i + 1..])),
        _ => (linea, None),
    };
    // Las que ya vienen como expresión regular usan lo que WebKit no tiene.
    if patron.len() > 1 && patron.starts_with('/') && patron.ends_with('/') {
        return None;
    }
    let mut cuando = Map::new();
    let mut tipos: BTreeSet<&str> = BTreeSet::new();
    let mut menos: BTreeSet<&str> = BTreeSet::new();
    let mut marco = false;
    let mut distingue = false;
    let mut con_web = false;
    for opcion in opciones.into_iter().flat_map(|o| o.split(',')) {
        match opcion {
            "third-party" | "3p" => {
                cuando.insert("load-type".to_owned(), json!(["third-party"]));
            }
            "~third-party" | "1p" | "first-party" => {
                cuando.insert("load-type".to_owned(), json!(["first-party"]));
            }
            "match-case" => distingue = true,
            "important" | "" => {}
            "subdocument" | "frame" => marco = true,
            _ => {
                if let Some(webs) = opcion.strip_prefix("domain=") {
                    let (en, no) = repartir(webs.split('|'));
                    // WebKit no admite las dos cosas en una regla.
                    match (en.is_empty(), no.is_empty()) {
                        (false, true) => cuando.insert("if-domain".to_owned(), json!(en)),
                        (true, false) => cuando.insert("unless-domain".to_owned(), json!(no)),
                        _ => return None,
                    };
                    con_web = true;
                } else if let Some(tipo) = opcion.strip_prefix('~').and_then(tipo) {
                    menos.extend(tipo);
                } else {
                    tipos.extend(tipo(opcion)?);
                }
            }
        }
    }
    if marco {
        // «document» es también la página que se abre: solo la que va dentro de otra.
        if !tipos.is_empty() {
            return None;
        }
        cuando.insert("resource-type".to_owned(), json!(["document"]));
        cuando.insert("load-context".to_owned(), json!(["child-frame"]));
    } else if !tipos.is_empty() {
        cuando.insert("resource-type".to_owned(), json!(tipos));
    } else if !menos.is_empty() || !deja {
        // Sin decir de qué es no cuenta la propia página: se quedaría en blanco sin explicación.
        let quedan: Vec<&str> = TODOS
            .iter()
            .filter(|t| !menos.contains(**t))
            .copied()
            .collect();
        cuando.insert("resource-type".to_owned(), json!(quedan));
    }
    let filtro = a_expresion(patron)?;
    // Algo que vale para cualquier dirección solo tiene sentido en unas webs concretas.
    if filtro == ".*" && !con_web {
        return None;
    }
    cuando.insert("url-filter".to_owned(), json!(filtro));
    if distingue {
        cuando.insert("url-filter-is-case-sensitive".to_owned(), json!(true));
    }
    let hacer = if deja {
        "ignore-previous-rules"
    } else {
        "block"
    };
    Some(json!({"trigger": cuando, "action": {"type": hacer}}))
}

fn parece_de_opciones(texto: &str) -> bool {
    !texto.is_empty()
        && !texto.contains('/')
        && texto.split(',').all(|o| {
            let nombre = o
                .trim_start_matches('~')
                .split('=')
                .next()
                .unwrap_or_default();
            !nombre.is_empty()
                && nombre
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

const TODOS: [&str; 11] = [
    "image",
    "style-sheet",
    "script",
    "font",
    "media",
    "raw",
    "svg-document",
    "ping",
    "fetch",
    "websocket",
    "other",
];

/// Cómo llama WebKit a cada clase de cosa. Nada si no la tiene.
fn tipo(opcion: &str) -> Option<&'static [&'static str]> {
    Some(match opcion {
        "script" => &["script"],
        "image" => &["image"],
        "stylesheet" | "css" => &["style-sheet"],
        "font" => &["font"],
        "media" => &["media"],
        "xmlhttprequest" | "xhr" => &["fetch", "raw"],
        "ping" => &["ping"],
        "websocket" => &["websocket"],
        "popup" => &["popup"],
        "other" | "object" => &["other"],
        _ => return None,
    })
}

/// El patrón de la lista («||anuncios.example^*/banner») como expresión de las que admite WebKit: sin «|», sin
/// contar repeticiones y solo con letras de las de siempre.
fn a_expresion(patron: &str) -> Option<String> {
    if !patron.is_ascii() || patron.len() > 600 {
        return None;
    }
    let (mut sale, resto) = if let Some(resto) = patron.strip_prefix("||") {
        (DELANTE.to_owned(), resto)
    } else if let Some(resto) = patron.strip_prefix('|') {
        ("^".to_owned(), resto)
    } else {
        (String::new(), patron.trim_start_matches('*'))
    };
    let (resto, hasta_el_final) = match resto.strip_suffix('|') {
        Some(resto) => (resto, true),
        None => (resto.trim_end_matches('*'), false),
    };
    let ancla = !sale.is_empty();
    let ultima = resto.len().saturating_sub(1);
    for (i, letra) in resto.char_indices() {
        match letra {
            '*' => sale.push_str(".*"),
            // Al final también vale que se acabe la dirección. Detrás de un servidor siempre hay una barra.
            '^' if i == ultima && resto[..i].contains('/') => {
                sale.push('(');
                sale.push_str(SEPARA);
                sale.push_str(".*)?$");
            }
            '^' => sale.push_str(SEPARA),
            '.' | '+' | '?' | '$' | '{' | '}' | '(' | ')' | '[' | ']' | '\\' | '|' => {
                sale.push('\\');
                sale.push(letra);
            }
            ' '..='~' => sale.push(letra),
            _ => return None,
        }
    }
    if hasta_el_final {
        sale.push('$');
    }
    if resto.is_empty() {
        return (!ancla).then(|| ".*".to_owned());
    }
    Some(sale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una(linea: &str) -> Option<Value> {
        let deja = linea.strip_prefix("@@");
        de_red(deja.unwrap_or(linea), deja.is_some())
    }

    #[test]
    fn una_regla_de_red_dice_lo_mismo_que_en_su_lista() {
        let r = una("||anuncios.example^$third-party,script").expect("vale");
        assert_eq!(
            r,
            json!({
                "trigger": {
                    "url-filter": "^[^:]+://+([^:/]+\\.)?anuncios\\.example[^a-zA-Z0-9_.%-]",
                    "load-type": ["third-party"],
                    "resource-type": ["script"],
                },
                "action": {"type": "block"},
            })
        );
        let r = una("/banner/*.gif|$domain=a.example|b.example").expect("vale");
        assert_eq!(r["trigger"]["url-filter"], "/banner/.*\\.gif$");
        assert_eq!(
            r["trigger"]["if-domain"],
            json!(["*a.example", "*b.example"])
        );
        let r = una("@@||cdn.example/x.js$domain=~a.example").expect("vale");
        assert_eq!(r["action"]["type"], "ignore-previous-rules");
        assert_eq!(r["trigger"]["unless-domain"], json!(["*a.example"]));
        let r = una("||marco.example^$subdocument").expect("vale");
        assert_eq!(r["trigger"]["load-context"], json!(["child-frame"]));
        // El final de una dirección también separa.
        let r = una("||a.example/x^").expect("vale");
        assert!(
            r["trigger"]["url-filter"]
                .as_str()
                .expect("texto")
                .ends_with(".*)?$")
        );
    }

    /// Sin decir de qué es, una regla no puede dejar en blanco la página que se abre.
    #[test]
    fn bloquear_un_servidor_no_bloquea_abrirlo() {
        let r = una("||anuncios.example^").expect("vale");
        let tipos = r["trigger"]["resource-type"].as_array().expect("tipos");
        assert!(!tipos.contains(&json!("document")));
        let r = una("||anuncios.example^$~image").expect("vale");
        let tipos = r["trigger"]["resource-type"].as_array().expect("tipos");
        assert!(!tipos.contains(&json!("image")) && tipos.contains(&json!("script")));
    }

    #[test]
    fn lo_que_webkit_no_sabe_hacer_se_deja_fuera() {
        for no in [
            "/anuncio[0-9]+/",
            "||a.example^$csp=script-src 'none'",
            "||a.example^$redirect=noop.js",
            "||a.example^$removeparam=utm",
            "||a.example^$generichide",
            "||a.example^$document",
            "||a.example^$domain=a.example|~b.a.example",
            "||ñ.example^",
            "*",
            "||",
        ] {
            assert_eq!(una(no), None, "{no}");
        }
    }

    #[test]
    fn los_huecos_se_esconden_donde_toca() {
        let lista = "[Adblock Plus 2.0]\n! nota\n##.anuncio\n###banner\n~foro.example##.promo\n\
             diario.example,~blog.diario.example##.lateral\n#@#.suelto\n##.suelto2\n\
             foro.example#@#.anuncio\nx.example##+js(nada)\nx.example#?#div:has-text(a)\n\
             ##a{color:red}\n";
        let salen = pasar(&[lista]).expect("caben");
        assert_eq!(salen.len(), 1);
        let reglas: Vec<Value> = serde_json::from_str(&salen[0]).expect("json");
        let de = |selector: &str| {
            reglas
                .iter()
                .find(|r| {
                    r["action"]["selector"]
                        .as_str()
                        .expect("selector")
                        .contains(selector)
                })
                .unwrap_or_else(|| panic!("falta {selector}"))
        };
        assert_eq!(
            de(".anuncio")["trigger"]["unless-domain"],
            json!(["*foro.example"])
        );
        assert_eq!(
            de(".promo")["trigger"]["unless-domain"],
            json!(["*foro.example"])
        );
        assert_eq!(
            de(".lateral")["trigger"]["if-domain"],
            json!(["*diario.example"])
        );
        assert!(de("#banner")["trigger"].get("unless-domain").is_none());
        assert!(
            !salen[0].contains("has-text")
                && !salen[0].contains("+js")
                && !salen[0].contains("color")
        );
    }

    /// Lo que bloquea va delante, y si no cabe todo no sale nada.
    #[test]
    fn o_caben_todas_o_no_sale_ninguna() {
        let lista = "[Adblock Plus 2.0]\n##.anuncio\n||rastrea.example^\n";
        let salen = pasar(&[lista]).expect("caben");
        assert!(salen[0].contains("block") && salen[1].contains("css-display-none"));
        let mide: usize = salen.iter().map(String::len).sum();
        assert_eq!(pasar_en(&[lista], mide), Some(salen));
        assert_eq!(pasar_en(&[lista], mide - 1), None);
    }

    #[test]
    fn lo_que_se_deja_pasar_va_en_todas_las_tandas() {
        let mut lista = String::from("[Adblock Plus 2.0]\n@@||bueno.example^$script\n");
        for i in 0..POR_TANDA + 5 {
            lista.push_str(&format!("||a{i}.example^\n"));
        }
        let salen = pasar(&[&lista]).expect("caben");
        assert_eq!(salen.len(), 2);
        for una in &salen {
            let reglas: Vec<Value> = serde_json::from_str(una).expect("json");
            assert_eq!(
                reglas.last().expect("una")["action"]["type"],
                "ignore-previous-rules"
            );
        }
        assert!(es_una_lista(&lista));
        assert!(!es_una_lista("<!doctype html><title>503</title>"));
    }
}

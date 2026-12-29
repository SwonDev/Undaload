//! En qué idioma se pregunta a LibriVox, a Open Library y a Gutenberg, que tienen de casi todos y preguntan cuál, y a
//! Wikisource, que tiene una web para cada uno. Manda el que pide la persona; si no pide ninguno, el de la app.

use serde_json::Value;

use crate::idioma::Idioma;
use crate::magnet::encode_component;
use crate::source::SourceKind;

/// Un idioma, con los nombres que le da cada una.
#[derive(Debug, PartialEq, Eq)]
struct Lengua {
    codigo: &'static str,
    /// El de las bibliotecas, que es el de Open Library.
    de_biblioteca: &'static str,
    /// Internet Archive guarda lo que puso quien lo subió: «chi», «zho» o «Chinese».
    en_archive: &'static [&'static str],
}

const LENGUAS: [Lengua; 10] = [
    // Solo este: lo que sale en español no cambia.
    lengua("es", "spa", &["spa"]),
    lengua("en", "eng", &["eng", "english"]),
    lengua("zh", "chi", &["chi", "zho", "cmn", "yue", "lzh", "chinese"]),
    lengua("fr", "fre", &["fre", "fra", "french"]),
    lengua("it", "ita", &["ita", "italian"]),
    lengua("de", "ger", &["ger", "deu", "german"]),
    lengua("pt", "por", &["por", "portuguese"]),
    lengua("ja", "jpn", &["jpn", "japanese"]),
    lengua("ru", "rus", &["rus", "russian"]),
    lengua("ar", "ara", &["ara", "arabic"]),
];

const fn lengua(
    codigo: &'static str,
    de_biblioteca: &'static str,
    en_archive: &'static [&'static str],
) -> Lengua {
    Lengua {
        codigo,
        de_biblioteca,
        en_archive,
    }
}

tokio::task_local! {
    static PEDIDA: Option<String>;
}

/// Hace una consulta en el idioma que ha pedido la persona, con su código de dos letras.
pub async fn en_la_que_pide<T>(pedida: Option<String>, consulta: impl Future<Output = T>) -> T {
    PEDIDA.scope(pedida, consulta).await
}

/// La que ha pedido la persona en esta consulta, para las tareas que salgan de ella.
#[must_use]
pub fn la_pedida() -> Option<String> {
    PEDIDA.try_with(Clone::clone).ok().flatten()
}

/// La de la consulta que se está haciendo. Nada si es una que estas fuentes no saben buscar.
fn la_de_ahora() -> Option<&'static Lengua> {
    match la_pedida() {
        Some(codigo) => LENGUAS.iter().find(|l| l.codigo == codigo),
        None => la_de_la_app(),
    }
}

fn la_de_la_app() -> Option<&'static Lengua> {
    use undaload_idioma::Idioma as De;
    let codigo = match undaload_idioma::actual() {
        De::Espanol | De::Marcas => "es",
        De::Ingles => "en",
        De::Chino => "zh",
    };
    LENGUAS.iter().find(|l| l.codigo == codigo)
}

/// La Wikisource de ese idioma. Si se pide uno que la app no conoce, la del suyo.
pub(crate) fn wikisource() -> &'static [&'static str] {
    let codigo = la_de_ahora().or_else(la_de_la_app).map(|l| l.codigo);
    match codigo {
        Some("en") => &["https://en.wikisource.org"],
        Some("zh") => &["https://zh.wikisource.org"],
        Some("fr") => &["https://fr.wikisource.org"],
        Some("it") => &["https://it.wikisource.org"],
        Some("de") => &["https://de.wikisource.org"],
        Some("pt") => &["https://pt.wikisource.org"],
        Some("ja") => &["https://ja.wikisource.org"],
        Some("ru") => &["https://ru.wikisource.org"],
        Some("ar") => &["https://ar.wikisource.org"],
        _ => &["https://es.wikisource.org"],
    }
}

/// ¿Se pregunta en este? Con su código de dos letras.
#[must_use]
pub fn se_busca_en(suyo: &str) -> bool {
    codigo() == suyo
}

/// El código de dos letras del idioma en el que se pregunta; si es uno que la app no conoce, el de la app.
pub(crate) fn codigo() -> &'static str {
    let l = la_de_ahora().or_else(la_de_la_app);
    l.map_or("es", |l| l.codigo)
}

/// ¿Se pregunta en español?
pub(crate) fn en_espanol() -> bool {
    la_de_ahora().is_some_and(|l| l.codigo == "es")
}

/// Lo que se añade a la ruta de esa fuente para que solo dé lo de ese idioma.
fn exigencia(kind: SourceKind, l: &Lengua) -> Option<String> {
    Some(match kind {
        SourceKind::Gutenberg => format!("&idioma={}", l.codigo),
        SourceKind::OpenLibrary => format!("&language={}", l.de_biblioteca),
        SourceKind::LibriVox => {
            let suyos = match l.en_archive {
                [uno] => (*uno).to_owned(),
                varios => format!("({})", varios.join(" OR ")),
            };
            encode_component(&format!(" AND language:{suyos}"))
        }
        _ => return None,
    })
}

/// Lo mismo en Internet Archive, cuando se busca un tema: ahí se pide todo lo que esté en él, lo dijera como lo dijera quien lo
/// subió.
pub(crate) fn en_archive() -> Option<String> {
    let l = la_de_ahora()?;
    let en_ingles = (l.codigo == "es").then_some("spanish");
    let suyos: Vec<&str> = l.en_archive.iter().copied().chain(en_ingles).collect();
    Some(format!("language:({})", suyos.join(" OR ")))
}

/// La exigencia de la consulta de ahora.
pub(crate) fn la_exigida(kind: SourceKind) -> String {
    la_de_ahora()
        .and_then(|l| exigencia(kind, l))
        .unwrap_or_default()
}

/// La misma ruta sin exigir ningún idioma, si exigía alguno.
pub(crate) fn sin_exigir(kind: SourceKind, ruta: &str) -> Option<String> {
    LENGUAS.iter().find_map(|l| {
        let suya = exigencia(kind, l)?;
        ruta.contains(&suya).then(|| ruta.replacen(&suya, "", 1))
    })
}

/// El idioma que declara la fuente, y su código si la app no lo distingue de los demás. Del título no se saca: si la fuente
/// no lo dice, no consta.
pub(crate) fn declarado(valor: &Value) -> (Idioma, Option<&'static str>) {
    let dichos: Vec<&str> = match valor {
        Value::String(uno) => vec![uno],
        Value::Array(varios) => varios.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let mut suyas: Vec<Option<&Lengua>> = Vec::new();
    for dicho in dichos {
        // Quien lo subió lo escribió a su manera: «ENG.», «en_US».
        let dicho = dicho.split(['.', '_', '-']).next().unwrap_or(dicho).trim();
        let l = LENGUAS.iter().find(|l| {
            let suyo = |c: &&str| c.eq_ignore_ascii_case(dicho);
            let en_espanol = l.codigo == "es" && dicho.eq_ignore_ascii_case("spanish");
            suyo(&l.codigo) || suyo(&l.de_biblioteca) || l.en_archive.iter().any(suyo) || en_espanol
        });
        if !suyas.contains(&l) {
            suyas.push(l);
        }
    }
    match suyas[..] {
        [] => (Idioma::NoDice, None),
        [Some(l)] => de_codigo(l.codigo),
        [None] => (Idioma::Otro, None),
        // Una de las suyas es la que se ha pedido.
        ref varias => la_de_ahora()
            .filter(|l| varias.contains(&Some(l)))
            .map_or((Idioma::NoDice, None), |l| de_codigo(l.codigo)),
    }
}

/// ¿Es ese el idioma en el que se pregunta?
pub(crate) fn es_la_de_ahora(suyo: (Idioma, Option<&'static str>)) -> bool {
    la_de_ahora().is_some_and(|l| de_codigo(l.codigo) == suyo)
}

/// El de un código de dos letras.
pub(crate) fn de_codigo(codigo: &str) -> (Idioma, Option<&'static str>) {
    match codigo {
        "es" => (Idioma::Castellano, None),
        "en" => (Idioma::Ingles, None),
        "" => (Idioma::NoDice, None),
        otro => {
            let suya = LENGUAS.iter().find(|l| l.codigo == otro);
            (Idioma::Otro, suya.map(|l| l.codigo))
        }
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_idioma::Idioma as De;

    use super::super::{en_cualquier_idioma, rutas, sigue_en_todos};
    use super::*;
    use crate::magnet::decode_component;

    const LAS_TRES: [SourceKind; 3] = [
        SourceKind::LibriVox,
        SourceKind::OpenLibrary,
        SourceKind::Gutenberg,
    ];

    fn pregunta(kind: SourceKind) -> String {
        decode_component(&rutas(kind, "quijote", None).remove(0))
    }

    #[test]
    fn se_busca_en_el_idioma_de_la_app() {
        for (app, pide) in [
            (
                De::Espanol,
                ["AND language:spa&", "&language=spa&", "&idioma=es"],
            ),
            (
                De::Ingles,
                [
                    "AND language:(eng OR english)&",
                    "&language=eng&",
                    "&idioma=en",
                ],
            ),
            (
                De::Chino,
                [
                    "AND language:(chi OR zho OR cmn OR yue OR lzh OR chinese)&",
                    "&language=chi&",
                    "&idioma=zh",
                ],
            ),
        ] {
            undaload_idioma::con(app, || {
                for (kind, pide) in LAS_TRES.into_iter().zip(pide) {
                    let ruta = pregunta(kind);
                    assert!(ruta.contains(pide), "{kind:?} en {app:?}: {ruta}");
                    let suya = rutas(kind, "quijote", None).remove(0);
                    let libre = en_cualquier_idioma(kind, &suya).expect("se puede en todos");
                    assert!(!decode_component(&libre).contains(pide), "{libre}");
                    assert_eq!(en_cualquier_idioma(kind, &libre), None);
                    assert_eq!(sigue_en_todos(kind), app != De::Espanol);
                }
            });
        }
    }

    #[tokio::test]
    async fn manda_el_que_pide_la_persona() {
        for (pedida, pide) in [
            (
                Some("en"),
                ["language:(eng OR english)&", "&language=eng&", "&idioma=en"],
            ),
            (
                Some("fr"),
                [
                    "language:(fre OR fra OR french)&",
                    "&language=fre&",
                    "&idioma=fr",
                ],
            ),
            (None, ["language:spa&", "&language=spa&", "&idioma=es"]),
        ] {
            en_la_que_pide(pedida.map(str::to_owned), async {
                for (kind, pide) in LAS_TRES.into_iter().zip(pide) {
                    let ruta = pregunta(kind);
                    assert!(ruta.contains(pide), "{kind:?}: {ruta}");
                }
            })
            .await;
        }
        // Una que ninguna sabe buscar: en todos.
        en_la_que_pide(Some("eu".to_owned()), async {
            assert!(!pregunta(SourceKind::LibriVox).contains("language:"));
            assert!(!pregunta(SourceKind::Gutenberg).contains("idioma="));
        })
        .await;
    }

    #[test]
    fn de_una_obra_en_varios_se_dice_el_pedido() {
        let varios = serde_json::json!(["eng", "spa", "fre"]);
        assert_eq!(declarado(&varios).0, Idioma::Castellano);
        undaload_idioma::con(De::Ingles, || {
            assert_eq!(declarado(&varios).0, Idioma::Ingles);
        });
        undaload_idioma::con(De::Chino, || {
            assert_eq!(declarado(&varios).0, Idioma::NoDice);
        });
        assert_eq!(declarado(&serde_json::json!(["fre"])).1, Some("fr"));
        for ingles in ["ENG.", "en_US", "English"] {
            assert_eq!(
                declarado(&Value::from(ingles)).0,
                Idioma::Ingles,
                "{ingles}"
            );
        }
        assert_eq!(declarado(&Value::Null), (Idioma::NoDice, None));
    }
}

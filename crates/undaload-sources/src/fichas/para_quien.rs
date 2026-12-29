//! Para quién es una obra: desde qué edad la recomiendan y si es para adultos. Y cómo se llama en cada sitio.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::detalle::{Detalle, todas};
use crate::publicacion::nombre_llano;

/// Desde qué edad la recomienda quien la ha clasificado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edad {
    /// Cero, para todos los públicos.
    pub años: u8,
    /// «ICAA (España)».
    pub quien: String,
}

/// Quien clasifica: su propiedad en Wikidata, cómo se dice y qué edad es cada una de sus fichas.
struct Clasifica {
    propiedad: &'static str,
    quien: &'static str,
    edades: &'static [(&'static str, u8)],
}

/// La de España manda.
const ICAA: Clasifica = Clasifica {
    propiedad: "P3306",
    quien: "ICAA (España)",
    edades: &[
        ("Q27253939", 0),
        ("Q27253957", 0),
        ("Q27253940", 7),
        ("Q27253945", 12),
        ("Q27253947", 16),
        ("Q27253952", 18),
        ("Q27253956", 18),
    ],
};

/// La de los juegos en España.
const PEGI: Clasifica = Clasifica {
    propiedad: "P908",
    quien: "PEGI (Europa)",
    edades: &[
        ("Q14915512", 3),
        ("Q14915514", 7),
        ("Q14915515", 12),
        ("Q14915516", 16),
        ("Q14915517", 18),
    ],
};

/// Las de otros países de Europa.
const EUROPEAS: [Clasifica; 4] = [
    Clasifica {
        propiedad: "P1981",
        quien: "FSK (Alemania)",
        edades: &[
            ("Q20644794", 0),
            ("Q20644795", 6),
            ("Q20644796", 12),
            ("Q20644797", 16),
            ("Q20644798", 18),
        ],
    },
    Clasifica {
        propiedad: "P2629",
        quien: "BBFC (Reino Unido)",
        edades: &[
            ("Q23301853", 0),
            ("Q117744832", 0),
            ("Q23301855", 12),
            ("Q23301856", 12),
            ("Q4550895", 15),
            ("Q4557532", 18),
            ("Q47542339", 18),
            ("Q7274429", 18),
        ],
    },
    Clasifica {
        propiedad: "P2684",
        quien: "Kijkwijzer (Países Bajos)",
        edades: &[
            ("Q23649980", 0),
            ("Q23649981", 6),
            ("Q23649982", 9),
            ("Q23649983", 12),
            ("Q23649984", 16),
        ],
    },
    Clasifica {
        propiedad: "P914",
        quien: "USK (Alemania)",
        edades: &[
            ("Q14920387", 0),
            ("Q14920391", 6),
            ("Q14920392", 12),
            ("Q14920393", 16),
            ("Q14920394", 18),
        ],
    },
];

/// Las de Estados Unidos. «PG» pide que decidan los padres: no es ninguna edad, y no está.
const AMERICANAS: [Clasifica; 2] = [
    Clasifica {
        propiedad: "P1657",
        quien: "MPA (Estados Unidos)",
        edades: &[
            ("Q18665330", 0),
            ("Q18665339", 13),
            ("Q18665344", 17),
            ("Q18665349", 18),
            ("Q47274658", 18),
        ],
    },
    Clasifica {
        propiedad: "P852",
        quien: "ESRB (Estados Unidos)",
        edades: &[
            ("Q14864328", 0),
            ("Q14864327", 3),
            ("Q14864329", 10),
            ("Q14864330", 13),
            ("Q14864331", 17),
            ("Q14864332", 18),
        ],
    },
];

/// Lo que solo se pone a la pornografía: la X de España, la de Francia y la R18 del Reino Unido.
const CLASIFICADAS_X: [(&str, &str); 3] = [
    ("P3306", "Q27253956"),
    ("P2758", "Q23817743"),
    ("P2629", "Q7274429"),
];
/// Cine pornográfico, cine erótico, hentai y pornografía, como clase o como género.
const DE_SEXO: [&str; 4] = ["Q185529", "Q599558", "Q172067", "Q291"];

impl Clasifica {
    /// Si la han clasificado más de una vez, la más alta.
    fn de(&self, ficha: &Value) -> Option<Edad> {
        let suyas = todas(ficha, self.propiedad);
        let años = suyas.iter().filter_map(|q| {
            let (_, años) = self.edades.iter().find(|(cual, _)| cual == q)?;
            Some(*años)
        });
        Some(Edad {
            años: años.max()?,
            quien: self.quien.to_owned(),
        })
    }
}

/// La edad que dice una ficha de Wikidata: la de España; si no consta, la más alta de las europeas; y si tampoco, la de Estados Unidos.
pub(super) fn edad(ficha: &Value) -> Option<Edad> {
    let la_mas_alta = |cuales: &[Clasifica]| {
        let suyas = cuales.iter().filter_map(|c| c.de(ficha));
        suyas.max_by_key(|e| e.años)
    };
    ICAA.de(ficha)
        .or_else(|| PEGI.de(ficha))
        .or_else(|| la_mas_alta(&EUROPEAS))
        .or_else(|| la_mas_alta(&AMERICANAS))
}

/// ¿Es de sexo según su clasificación, su clase o su género?
pub(super) fn es_de_sexo(ficha: &Value) -> bool {
    let tiene = |p: &str, q: &str| todas(ficha, p).iter().any(|x| x == q);
    CLASIFICADAS_X.iter().any(|(p, q)| tiene(p, q))
        || DE_SEXO.iter().any(|q| tiene("P31", q) || tiene("P136", q))
}

/// ¿Lo dice una descripción o un género? «Animación para adultos» no es de sexo: es «Los Simpson».
pub(super) fn dice_que_es_de_sexo(texto: &str) -> bool {
    let llano = nombre_llano(texto);
    let de_sexo = |p: &String| {
        p.starts_with("pornogr")
            || p.starts_with("erotic")
            || p.starts_with("sexploitation")
            || matches!(p.as_str(), "porno" | "hentai")
    };
    let dibujos = |p: &String| p.starts_with("anima") || p == "dibujos" || p == "cartoon";
    llano.iter().any(de_sexo) || dice_adultos(&llano) && !llano.iter().any(dibujos)
}

/// «Para adultos», «adult film». «Para adultos jóvenes» es literatura juvenil.
fn dice_adultos(llano: &[String]) -> bool {
    llano.windows(2).enumerate().any(|(i, v)| {
        let par = (v[0].as_str(), v[1].as_str());
        let sigue = llano.get(i + 2).map(String::as_str);
        matches!(par, ("para", "adultos")) && sigue != Some("jovenes")
            || matches!(par, ("adult", "film" | "video" | "movie" | "animation"))
    })
}

/// «X es una película pornográfica de 1975»: solo en su primera frase y al lado de lo que es. Una sobre esa industria no lo es.
fn empieza_diciendolo(cuenta: &str) -> bool {
    const LO_QUE_ES: [&str; 12] = [
        "pelicula",
        "film",
        "cinta",
        "serie",
        "anime",
        "manga",
        "ova",
        "novela",
        "libro",
        "videojuego",
        "movie",
        "series",
    ];
    let primera = cuenta.split(". ").next().unwrap_or_default();
    let llano = nombre_llano(primera);
    llano.iter().enumerate().any(|(i, p)| {
        let cerca = &llano[i.saturating_sub(2)..(i + 4).min(llano.len())];
        LO_QUE_ES.contains(&p.as_str())
            && !cerca
                .iter()
                .any(|x| matches!(x.as_str(), "sobre" | "about"))
            && cerca
                .iter()
                .any(|x| x.starts_with("pornogr") || x.starts_with("erotic") || x == "hentai")
    })
}

impl Detalle {
    /// Con lo que ya se ha leído, si es de sexo. Lo que otro haya dicho antes no se quita.
    pub(super) fn mirar_si_es_de_adultos(&mut self) {
        self.para_adultos |= dice_que_es_de_sexo(&self.que_es)
            || self.generos.iter().any(|g| dice_que_es_de_sexo(g))
            || empieza_diciendolo(&self.sinopsis)
            || empieza_diciendolo(&self.en_ingles);
    }
}

/// Dónde se estrena con un título en español.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Donde {
    Espana,
    America,
}

/// Cómo se llama allí, si lo dice el principio de su artículo: «Die Hard (titulada Jungla de cristal en España y Duro de matar en
/// Hispanoamérica)», «Lost (conocida en España como Perdidos y en algunos países…)».
pub(super) fn como_se_llama(cuenta: &str, donde: Donde) -> Option<String> {
    const LARGO: usize = 90;
    const AMERICA: [&str; 3] = ["en Hispanoamérica", "en Latinoamérica", "en América Latina"];
    const ANTES: [&str; 19] = [
        "España, y ",
        "España y ",
        "Hispanoamérica, y ",
        "Hispanoamérica y ",
        "Latinoamérica, y ",
        "Latinoamérica y ",
        "América Latina y ",
        "titulada: ",
        "titulado: ",
        "titulada como ",
        "titulado como ",
        "titulada ",
        "titulado ",
        "conocida como ",
        "conocido como ",
        "llamada ",
        "llamado ",
        "estrenada como ",
        "; ",
    ];
    const DESPUES: [&str; 6] = [", y en ", " y en ", ", en ", " y como ", ", y como ", ";"];
    // Solo el paréntesis de detrás del nombre.
    let (_, resto) = cuenta.split_once('(').filter(|(d, _)| d.len() <= 160)?;
    let (dentro, _) = resto.split_once(')')?;
    let aqui: &[&str] = match donde {
        Donde::Espana => &["en España"],
        Donde::America => &AMERICA,
    };
    let (antes, despues) = aqui.iter().find_map(|a| dentro.split_once(a))?;
    let suyo = if let Some(suyo) = despues.strip_prefix(" como ") {
        let fin = DESPUES.iter().filter_map(|d| suyo.find(d)).min();
        &suyo[..fin.unwrap_or(suyo.len())]
    } else {
        let hasta = |a: &&str| Some(antes.rfind(*a)? + a.len());
        let desde = ANTES.iter().filter_map(hasta).max();
        &antes[desde.unwrap_or(0)..]
    };
    let comillas = |c: char| c.is_whitespace() || matches!(c, '«' | '»' | '"' | '“' | '”' | '\'');
    let suyo = suyo.trim_matches(comillas);
    let empieza = suyo.chars().next()?;
    let es_titulo =
        empieza.is_uppercase() || empieza.is_ascii_digit() || matches!(empieza, '¡' | '¿');
    // «Grease Brillantina en Chile, Colombia y Vaselina en el resto de Hispanoamérica» no se puede partir.
    let de_mas = [
        " en ",
        "España",
        "Hispanoamérica",
        "Latinoamérica",
        "título",
        "original",
    ];
    let de_mas = match donde {
        Donde::Espana => &de_mas[1..],
        Donde::America => &de_mas[..],
    };
    let limpio = suyo.chars().count() <= LARGO && !de_mas.iter().any(|x| suyo.contains(x));
    (es_titulo && limpio).then(|| suyo.to_owned())
}

/// El de América y el de China, si constan. El de China, solo en simplificado: «zh» a secas puede ser el de Taiwán.
pub(super) fn de_otros_sitios(ficha: &Value) -> (Option<String>, Option<String>) {
    let en = |lenguas: &[&str]| {
        let hay = lenguas
            .iter()
            .filter_map(|l| ficha.pointer(&format!("/labels/{l}")));
        hay.map(|l| super::legible(l, "value"))
            .find(|n| !n.is_empty())
    };
    (en(&["es-419", "es-mx"]), en(&["zh-cn", "zh-hans"]))
}

impl Detalle {
    /// Con cuál se nombra en el idioma de la app: en español, el de España; en chino, el que se use allí, en simplificado. Si no consta,
    /// el que haya.
    #[must_use]
    pub fn titulo(&self) -> &str {
        use undaload_idioma::Idioma;
        let suyo = match undaload_idioma::actual() {
            Idioma::Chino => self.nombre_chino.as_deref(),
            Idioma::Ingles => self.nombre_ingles.as_deref(),
            _ => None,
        };
        suyo.unwrap_or(&self.nombre)
    }
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    fn ficha(suyas: &[(&str, &[&str])]) -> Value {
        let claims: serde_json::Map<String, Value> = suyas
            .iter()
            .map(|(p, qs)| {
                let suyos = qs.iter().map(
                    |q| json!({"mainsnak": {"datavalue": {"value": {"id": q}}}, "rank": "normal"}),
                );
                ((*p).to_owned(), suyos.collect())
            })
            .collect();
        json!({ "claims": claims })
    }

    #[test]
    fn manda_la_edad_de_espana_y_si_no_la_mas_alta() {
        let de = |suyas: &[(&str, &[&str])]| edad(&ficha(suyas)).map(|e| (e.años, e.quien));
        let icaa = |años| Some((años, "ICAA (España)".to_owned()));
        // «Del revés» y «Titanic».
        assert_eq!(
            de(&[("P1657", &["Q18665334"]), ("P3306", &["Q27253939"])]),
            icaa(0)
        );
        assert_eq!(
            de(&[("P1981", &["Q20644796"]), ("P3306", &["Q27253945"])]),
            icaa(12)
        );
        // «El laberinto del fauno»: en Wikidata no consta la de aquí.
        let fauno = de(&[("P1981", &["Q20644797"]), ("P1657", &["Q18665344"])]);
        assert_eq!(fauno, Some((16, "FSK (Alemania)".to_owned())));
        let solo_alli = de(&[("P1657", &["Q18665344"])]);
        assert_eq!(solo_alli, Some((17, "MPA (Estados Unidos)".to_owned())));
        // «Stardew Valley» tiene dos.
        let juego = de(&[
            ("P908", &["Q14915515", "Q14915514"]),
            ("P914", &["Q14920391"]),
        ]);
        assert_eq!(juego, Some((12, "PEGI (Europa)".to_owned())));
        // Que decidan los padres no es una edad.
        assert_eq!(de(&[("P1657", &["Q18665334"])]), None);
        assert_eq!(de(&[]), None);
    }

    #[test]
    fn se_sabe_cual_es_para_adultos() {
        assert!(es_de_sexo(&ficha(&[("P3306", &["Q27253956"])])));
        assert!(es_de_sexo(&ficha(&[("P136", &["Q185529"])])));
        assert!(!es_de_sexo(&ficha(&[("P3306", &["Q27253952"])])));
        for si in [
            "Película pornográfica de 1975",
            "Cine erótico",
            "hentai",
            "Vídeo para adultos",
            "2004 adult film",
            "sexploitation",
        ] {
            assert!(dice_que_es_de_sexo(si), "{si}");
        }
        for no in [
            "Animación para adultos",
            "Novela para adultos jóvenes",
            "Hardcore punk",
            "Película de 2015 dirigida por Pete Docter",
        ] {
            assert!(!dice_que_es_de_sexo(no), "{no}");
        }
        assert!(empieza_diciendolo(
            "Emmanuelle es una película erótica francesa de 1974. Va de…"
        ));
        assert!(!empieza_diciendolo(
            "Boogie Nights es una película dramática de 1997 sobre la industria pornográfica."
        ));
    }

    /// Principios de artículos de verdad, leídos el 29-dic-2026.
    #[test]
    fn el_titulo_de_espana_sale_de_su_articulo() {
        for (cuenta, suyo) in [
            (
                "Inside Out (conocida en Hispanoamérica como Intensamente y en España como Del revés) es una",
                "Del revés",
            ),
            (
                "Die Hard (titulada Jungla de cristal en España y Duro de matar en Hispanoamérica) es",
                "Jungla de cristal",
            ),
            (
                "Home Alone (titulada  Solo en casa en España y Mi pobre angelito en Hispanoamérica) es",
                "Solo en casa",
            ),
            (
                "Fast & Furious (titulada: Fast & Furious: Aún más rápido en España y Rápidos y furiosos o Rápidos y furiosos 4 en Hispanoamérica) es",
                "Fast & Furious: Aún más rápido",
            ),
            (
                "Brave (titulada Valiente en Hispanoamérica y Brave: Indomable en España) es",
                "Brave: Indomable",
            ),
            (
                "The Hangover (Resacón en Las Vegas en España y ¿Qué pasó ayer? en Hispanoamérica) es",
                "Resacón en Las Vegas",
            ),
            (
                "Moana (titulada Moana: Un mar de aventuras en Hispanoamérica, y Vaiana en España) es",
                "Vaiana",
            ),
            (
                "Lost (conocida en España como Perdidos y en algunos países de Hispanoamérica como Desaparecidos) es",
                "Perdidos",
            ),
            (
                "Grease (Grease en España, Argentina, Perú y Uruguay, Grease Brillantina en Chile) es",
                "Grease",
            ),
        ] {
            assert_eq!(como_se_llama(cuenta, Donde::Espana).as_deref(), Some(suyo));
        }
        for sin in [
            "Pulp Fiction (conocida como Tiempos violentos en Hispanoamérica y por su título original en España) es",
            "Los Goonies (título original: The Goonies) es una película rodada en España",
            "Up (titulada Up: una aventura de altura en Hispanoamérica) es una película",
            "Toy Story es una película infantil",
        ] {
            assert_eq!(como_se_llama(sin, Donde::Espana), None, "{sin}");
        }
        let en_america = [
            (
                "Inside Out (conocida en Hispanoamérica como Intensamente y en España como Del revés) es",
                Some("Intensamente"),
            ),
            (
                "Die Hard (titulada Jungla de cristal en España y Duro de matar en Hispanoamérica) es",
                Some("Duro de matar"),
            ),
            (
                "Moana (titulada Moana: Un mar de aventuras en Hispanoamérica, y Vaiana en España) es",
                Some("Moana: Un mar de aventuras"),
            ),
            (
                "Up (titulada Up: una aventura de altura en Hispanoamérica) es",
                Some("Up: una aventura de altura"),
            ),
            (
                "Grease (Grease en España, Argentina, Perú y Uruguay, Vaselina en el resto de Hispanoamérica) es",
                None,
            ),
        ];
        for (cuenta, suyo) in en_america {
            assert_eq!(como_se_llama(cuenta, Donde::America).as_deref(), suyo);
        }
    }

    #[test]
    fn el_de_china_va_en_simplificado() {
        let con = |labels: Value| de_otros_sitios(&json!({ "labels": labels }));
        let salen = con(json!({
            "zh": {"value": "終極警探"}, "zh-cn": {"value": "虎胆龙威"}, "es-419": {"value": "Duro de matar"},
        }));
        assert_eq!(
            salen,
            (
                Some("Duro de matar".to_owned()),
                Some("虎胆龙威".to_owned())
            )
        );
        assert_eq!(con(json!({"zh": {"value": "終極警探"}})), (None, None));
    }
}

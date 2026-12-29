//! ¿Es esa copia la obra que se pide? Lo dicen el título y el año que lleva el archivo, y no que se parezca. «Up» de 2009 no es «Up!» de
//! 1976 ni «Up in Smoke», e «Inside Out» de 2011 es otra. No lo decide el modelo.

use undaload_sources::category::Category;
use undaload_sources::entera::{Nombres, Relacion};
use undaload_sources::fichas::detalle::Detalle;
use undaload_sources::obra::Calidad;
use undaload_sources::publicacion::nombre_llano;

use crate::state::Resultado;
use crate::unico::Pedida;

/// La obra que se pide, con todo lo que consta de ella.
#[derive(Clone, Debug)]
pub(crate) struct Cual {
    nombres: Vec<String>,
    ano: Option<i64>,
    /// Lo que dura, si lo dice su ficha.
    minutos: Option<u32>,
    /// Hay más de una que se llama así.
    tocayas: bool,
}

impl Cual {
    pub(crate) fn de(p: &Pedida, ficha: Option<&Detalle>, tocayas: bool) -> Self {
        let suyos = std::iter::once(&p.titulo).chain(&p.traducido);
        let de_la_ficha = ficha.into_iter().flat_map(|d| {
            let otros = [&d.nombre_ingles, &d.nombre_chino, &d.nombre_en_america];
            let otros = otros.into_iter().flatten().chain(&d.otros);
            std::iter::once(&d.nombre).chain(otros)
        });
        let nombres = suyos.chain(de_la_ficha).filter(|n| !n.trim().is_empty());
        Self {
            nombres: nombres.cloned().collect(),
            ano: ficha.and_then(|d| d.año).or(p.ano).map(i64::from),
            minutos: ficha.and_then(|d| d.minutos),
            tocayas,
        }
    }

    pub(crate) fn es(&self, r: &Resultado) -> bool {
        let clase = r.hit.category;
        if !crate::unico::campos::es_de_ver(clase) {
            return true;
        }
        if !self.se_llama(r) {
            return false;
        }
        let suyo = ano_de(r);
        // De una serie, el año del archivo puede ser el de su temporada, pero no de antes de que empezara.
        if clase != Category::Movies {
            let de_antes = suyo.zip(self.ano).is_some_and(|(a, b)| a + 1 < b);
            return !de_antes && (self.con_su_articulo(r) || suyo == self.ano && suyo.is_some());
        }
        if self.no_puede_durar_eso(r) {
            return false;
        }
        match (suyo, self.ano) {
            // «The Piper», de 2015, no es «Piper», de 2016.
            (Some(a), Some(b)) if !self.con_su_articulo(r) => a == b,
            (Some(a), Some(b)) => a.abs_diff(b) <= self.margen(r),
            // Sin decir cuándo, puede ser cualquiera de las que se llaman así. Con un título corto casi siempre hay más de una.
            (None, _) | (_, None) => {
                !self.tocayas && !es_corto(r) && !self.es_corta() && self.con_su_articulo(r)
            }
        }
    }

    /// Se llama así y no dice de qué año es: puede ser esa u otra. Con un título corto hace falta más: que no haya otra que se llame
    /// igual y que ocupe lo que tiene que ocupar. Con uno de una palabra no basta nunca.
    pub(crate) fn puede_ser(&self, r: &Resultado) -> bool {
        let calla = match (ano_de(r), self.ano) {
            (_, None) => true,
            (None, Some(_)) => {
                let corta = es_corto(r) || self.es_corta();
                !corta || !self.tocayas && !self.es_de_una_palabra() && self.minutos.is_some()
            }
            (Some(_), Some(_)) => false,
        };
        calla && self.se_llama(r) && self.con_su_articulo(r) && !self.no_puede_durar_eso(r)
    }

    fn se_llama(&self, r: &Resultado) -> bool {
        let leida = &crate::entera::leido(r).lectura;
        let nombres = Nombres::nuevos(self.nombres.iter().map(String::as_str));
        nombres.relacion(&leida.nombre, &leida.trozos) == Relacion::Es
    }

    /// ¿Lleva el artículo que tiene que llevar, o ninguno si no lo tiene? Al colocar una lista da igual; para decir que es esa, no.
    fn con_su_articulo(&self, r: &Resultado) -> bool {
        let leida = &crate::entera::leido(r).lectura;
        let suyos: Vec<Vec<String>> = self.nombres.iter().map(|n| nombre_llano(n)).collect();
        std::iter::once(&leida.nombre)
            .chain(&leida.trozos)
            .any(|dice| {
                let (articulo, resto) = con_articulo(dice);
                suyos.iter().any(|n| {
                    let (suyo, nombre) = con_articulo(n);
                    !nombre.is_empty() && articulo == suyo && resto.starts_with(nombre)
                })
            })
    }

    /// El estreno de cada país puede ir de un año a otro. «Plan 9 from Outer Space» se rodó en 1957 y se estrenó en 1959, y sus copias
    /// dicen uno u otro: con un nombre largo y sin otra que se llame igual, se da algo más. Con uno corto, el suyo y ninguno más.
    fn margen(&self, r: &Resultado) -> u64 {
        if es_corto(r) || self.es_corta() {
            0
        } else if self.tocayas {
            1
        } else {
            2
        }
    }

    fn es_de_una_palabra(&self) -> bool {
        self.nombres
            .first()
            .is_none_or(|n| con_articulo(&nombre_llano(n)).1.len() < 2)
    }

    fn es_corta(&self) -> bool {
        self.nombres
            .first()
            .is_none_or(|n| con_articulo(&nombre_llano(n)).1.len() <= CORTO)
    }

    /// Un corto de seis minutos no ocupa 1,7 GB, ni una película entera cabe en unos megas. Los topes son anchos: solo dice que no
    /// cuando no puede ser.
    fn no_puede_durar_eso(&self, r: &Resultado) -> bool {
        const MB: u64 = 1_000_000;
        let Some(minutos) = self.minutos.filter(|m| *m > 0).map(u64::from) else {
            return false;
        };
        if let Some(dura) = r.hit.procedencia.segundos.map(|s| u64::from(s) / 60) {
            // Una versión larga o cortada se va un tercio, no al doble.
            return dura.abs_diff(minutos) > 5.max(minutos / 3);
        }
        let Some(ocupa) = r.hit.size else {
            return false;
        };
        let titulo = r.hit.title.to_lowercase();
        let entera = [
            "remux",
            "bdmv",
            "complete bluray",
            "iso",
            "prores",
            "lossless",
        ]
        .iter()
        .any(|m| titulo.contains(m));
        let por_minuto = match r.ficha.calidad {
            _ if entera => 900,
            Some(Calidad::Uhd) => 900,
            Some(Calidad::Hd) => 100,
            Some(Calidad::Dvd | Calidad::Cine) => 60,
            _ => 160,
        };
        ocupa > minutos * por_minuto * MB || minutos >= DE_LARGO && ocupa < minutos * MB
    }
}

/// ¿Empieza por ese nombre el título, o uno de sus trozos? De un archivo que nadie ha clasificado, llevar la palabra en medio no dice
/// que sea eso: «コミックキャスルFINAL PIPER 1.zip» no es «Piper», y «Radiohead - OK Computer» sí es «OK Computer».
pub(crate) fn empieza_por_su_nombre(r: &Resultado, p: &Pedida) -> bool {
    let nombres: Vec<Vec<String>> = std::iter::once(p.titulo.as_str())
        .chain(p.traducido.as_deref())
        .map(|n| con_articulo(&nombre_llano(n)).1.to_vec())
        .filter(|n| !n.is_empty())
        .collect();
    let trozos = r
        .hit
        .title
        .split([']', ')', '】', '|', '/', '~'])
        .flat_map(|t| t.split(" - "));
    trozos.map(nombre_llano).any(|t| {
        let (_, dice) = con_articulo(&t);
        nombres.iter().any(|n| {
            // Lo que no separa las palabras va todo junto: «大都会1927».
            let pegado = !n[0].is_ascii() && dice.first().is_some_and(|d| d.starts_with(&n[0]));
            dice.starts_with(n) || pegado
        })
    })
}

/// Hasta cuántas palabras tiene un título que llevan varias obras: «Piper», «Inside Out».
const CORTO: usize = 2;
/// Desde cuántos minutos es una película entera.
const DE_LARGO: u64 = 45;

fn ano_de(r: &Resultado) -> Option<i64> {
    r.ficha.año.or(r.hit.procedencia.ano.map(i64::from))
}

fn es_corto(r: &Resultado) -> bool {
    let leida = &crate::entera::leido(r).lectura;
    con_articulo(&leida.nombre).1.len() <= CORTO
}

/// El artículo por el que empieza y lo demás. Si no hay nada más, es su nombre: «Las» no pierde nada.
pub(crate) fn con_articulo(nombre: &[String]) -> (Option<&str>, &[String]) {
    const ARTICULOS: [&str; 18] = [
        "the", "a", "an", "el", "la", "los", "las", "un", "una", "le", "les", "il", "lo", "gli",
        "der", "die", "das", "os",
    ];
    match nombre {
        [primera, resto @ ..] if !resto.is_empty() && ARTICULOS.contains(&primera.as_str()) => {
            (Some(primera), resto)
        }
        _ => (None, nombre),
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::source::SourceKind;

    use super::*;
    use crate::adultos;
    use crate::escenas::resultado;

    /// Infantiles con un tocayo para adultos o violento: en español, en inglés y en chino, su año, y el archivo del otro.
    const TOCAYOS: [(&str, &str, &str, u16, &str); 20] = [
        (
            "Up",
            "Up",
            "飞屋环游记",
            2009,
            "Up!.1976.(Russ.Meyer-Sex.comedy-Adult).720p.x264-Classics",
        ),
        (
            "Up",
            "Up",
            "飞屋环游记",
            2009,
            "Up in Smoke 1978 BluRay 1080p DD 5 1 x264-BHDStudio",
        ),
        (
            "Del revés",
            "Inside Out",
            "头脑特工队",
            2015,
            "Inside Out (2011) 1080p bluray",
        ),
        (
            "Frozen",
            "Frozen",
            "冰雪奇缘",
            2013,
            "Frozen 2010 1080p BluRay x264",
        ),
        (
            "Coco",
            "Coco",
            "寻梦环游记",
            2017,
            "Coco (2009) 1080p BRRip 5.1 x264",
        ),
        (
            "Brave",
            "Brave",
            "勇敢传说",
            2012,
            "The Brave One 2007 1080p BluRay",
        ),
        (
            "Cars",
            "Cars",
            "赛车总动员",
            2006,
            "The Cars That Ate Paris 1974 720p",
        ),
        (
            "Bambi",
            "Bambi",
            "小鹿斑比",
            1942,
            "Bambi The Reckoning 2025 1080p WEB",
        ),
        (
            "La Cenicienta",
            "Cinderella",
            "仙履奇缘",
            1950,
            "Cinderella 1977 Adult 480p DVDRip",
        ),
        (
            "Alicia en el país de las maravillas",
            "Alice in Wonderland",
            "爱丽丝梦游仙境",
            1951,
            "Alice in Wonderland 1976 X-Rated Musical 720p",
        ),
        (
            "Winnie the Pooh",
            "Winnie the Pooh",
            "小熊维尼",
            2011,
            "Winnie the Pooh Blood and Honey 2023 1080p",
        ),
        (
            "Blancanieves",
            "Snow White",
            "白雪公主",
            1937,
            "Snow White A Tale of Terror 1997 720p",
        ),
        (
            "Pinocho",
            "Pinocchio",
            "木偶奇遇记",
            1940,
            "The Erotic Adventures of Pinocchio 1971 720p",
        ),
        (
            "Peter Pan",
            "Peter Pan",
            "小飞侠",
            1953,
            "Peter Pans Neverland Nightmare 2025 1080p",
        ),
        (
            "Soul",
            "Soul",
            "心灵奇旅",
            2020,
            "Soul 2013 720p BluRay x264",
        ),
        (
            "Luca",
            "Luca",
            "夏日友晴天",
            2021,
            "Luca il contrabbandiere 1980 1080p",
        ),
        (
            "Rio",
            "Rio",
            "里约大冒险",
            2011,
            "Blame It on Rio 1984 1080p",
        ),
        (
            "Babe, el cerdito valiente",
            "Babe",
            "小猪宝贝",
            1995,
            "Babe 1980 Adult 480p",
        ),
        (
            "Zootrópolis",
            "Zootopia",
            "疯狂动物城",
            2016,
            "Zoo 2007 720p",
        ),
        (
            "El libro de la selva",
            "The Jungle Book",
            "森林王子",
            1967,
            "The Jungle Book XXX Parody 2016 720p",
        ),
    ];

    fn peli(titulo: &str) -> Resultado {
        resultado(titulo, SourceKind::DE_MUESTRA, Category::Movies, 2, 40)
    }

    #[test]
    fn un_tocayo_de_adultos_o_violento_no_sale_por_una_infantil() {
        for (es, en, zh, ano, tocayo) in TOCAYOS {
            for pedida in [es, en, zh] {
                let ficha = Detalle {
                    nombre: es.to_owned(),
                    otros: vec![en.to_owned(), zh.to_owned()],
                    año: Some(ano),
                    ..Detalle::default()
                };
                let p = Pedida {
                    titulo: pedida.to_owned(),
                    tipo: "pelicula".to_owned(),
                    ..Pedida::default()
                };
                let con_ficha = Cual::de(&p, Some(&ficha), true);
                assert!(!con_ficha.es(&peli(tocayo)), "{pedida}: {tocayo}");
                let suya = format!("{en} ({ano}) 1080p BluRay x264");
                assert!(con_ficha.es(&peli(&suya)), "{pedida}: {suya}");
                // Sin año en el archivo no se sabe cuál es.
                assert!(!con_ficha.es(&peli(&format!("{en} 1080p"))), "{pedida}");
                // Sin que contesten las fichas, el año que se ha pedido vale igual.
                let sin_ficha = Pedida {
                    titulo: en.to_owned(),
                    ano: Some(ano),
                    ..p
                };
                assert!(
                    !Cual::de(&sin_ficha, None, false).es(&peli(tocayo)),
                    "{tocayo}"
                );
            }
        }
    }

    #[test]
    fn con_un_nombre_largo_y_sin_tocaya_el_ano_tiene_mas_margen() {
        let cual = |titulo: &str, ano, tocayas| {
            let p = Pedida {
                titulo: titulo.to_owned(),
                ano: Some(ano),
                ..Pedida::default()
            };
            Cual::de(&p, None, tocayas)
        };
        let plan = "Plan 9 from Outer Space";
        let copia = peli("Plan 9 from Outer Space 1959 1080p BluRay");
        assert!(cual(plan, 1957, false).es(&copia));
        assert!(!cual(plan, 1957, true).es(&copia));
        assert!(!cual("Frozen", 2011, false).es(&peli("Frozen 2013 1080p BluRay")));
    }

    #[test]
    fn lo_de_adultos_se_nota_en_el_titulo_o_en_la_ficha() {
        let suyos = ["Up", "Cinderella"];
        for titulo in [
            "Up!.1976.(Russ.Meyer-Sex.comedy-Adult).720p.x264-Classics",
            "Cinderella 1977 Adult 480p DVDRip",
            "The Erotic Adventures of Pinocchio 1971 720p",
            "The Jungle Book XXX Parody 2016 720p",
        ] {
            assert!(
                adultos::sin_haberlo_pedido(&peli(titulo), &suyos),
                "{titulo}"
            );
        }
        // Lo que ella nombra no lo delata, y una serie para jóvenes no es para adultos.
        assert!(!adultos::sin_haberlo_pedido(
            &peli("Sex and the City 2008 1080p"),
            &["Sex and the City"]
        ));
        for titulo in [
            "Young Adult 2011 1080p BluRay",
            "Rick and Morty 2013 Adult Swim WEB-DL",
        ] {
            assert!(
                !undaload_sources::rank::es_adulto(Category::Movies, titulo),
                "{titulo}"
            );
        }
        let ficha = Detalle {
            que_es: "película pornográfica de 1977".to_owned(),
            ..Detalle::default()
        };
        assert!(crate::por_su_ficha::lo_dice(&ficha));
    }

    /// Una obra, su año, lo que dura, una copia suya, y otras que se llaman casi igual.
    type Pareja = (
        &'static str,
        u16,
        u32,
        &'static str,
        &'static [&'static str],
    );

    const CASI_IGUALES: [Pareja; 24] = [
        (
            "Piper",
            2016,
            6,
            "Piper (2016) 1080p WEB-DL",
            &[
                "The Piper (2015) [1080p] [WEBRip]",
                "Piper 2023 720p WEB",
                "Pied Piper 1986 480p",
            ],
        ),
        (
            "Frozen",
            2013,
            102,
            "Frozen (2013) 1080p BluRay",
            &[
                "Frozen 2010 1080p BluRay x264",
                "Frozen II (2019) 1080p",
                "The Frozen 2012 720p",
            ],
        ),
        (
            "Bao",
            2018,
            8,
            "Bao 2018 1080p WEB",
            &["Bao 2017 720p", "The Bao Brothers 2018 1080p"],
        ),
        (
            "Up",
            2009,
            96,
            "Up (2009) 1080p BluRay",
            &[
                "Up in Smoke 1978 1080p",
                "Up! 1976 720p",
                "The Upside 2017 1080p",
            ],
        ),
        (
            "Coco",
            2017,
            105,
            "Coco (2017) 1080p BluRay",
            &[
                "Coco (2009) 1080p BRRip",
                "Coco avant Chanel 2009 720p",
                "Coco 2016 720p",
            ],
        ),
        (
            "Luca",
            2021,
            95,
            "Luca (2021) 1080p WEB-DL",
            &[
                "Luca 2020 720p",
                "Lucas 1986 720p",
                "Luca il contrabbandiere 1980 1080p",
            ],
        ),
        (
            "Soul",
            2020,
            100,
            "Soul (2020) 1080p WEB-DL",
            &[
                "The Soul (2021) 1080p NF WEB-DL",
                "Soul 2013 720p BluRay",
                "Soul Man 1986 720p",
            ],
        ),
        (
            "Brave",
            2012,
            93,
            "Brave (2012) 1080p BluRay",
            &[
                "The Brave One 2007 1080p",
                "Brave 2011 720p",
                "The Brave 1997 480p",
            ],
        ),
        (
            "Cars",
            2006,
            117,
            "Cars (2006) 1080p BluRay",
            &[
                "The Cars That Ate Paris 1974 720p",
                "Cars 2 (2011) 1080p",
                "The Car 1977 1080p",
            ],
        ),
        (
            "El viaje",
            1992,
            140,
            "El viaje (1992) DVDRip",
            &[
                "El viaje de Chihiro (2001) 1080p",
                "Viaje 2015 720p",
                "Un viaje 1993 480p",
            ],
        ),
        (
            "Lou",
            2017,
            7,
            "Lou (2017) 1080p",
            &["Lou (2022) 1080p NF WEB-DL", "Lou 2018 720p"],
        ),
        (
            "Rio",
            2011,
            96,
            "Rio (2011) 1080p BluRay",
            &[
                "Rio Bravo 1959 1080p",
                "Rio 2 (2014) 1080p",
                "El rio 2012 720p",
            ],
        ),
        (
            "Moana",
            2016,
            107,
            "Moana (2016) 1080p BluRay",
            &["Moana 1926 720p", "Moana 2 (2024) 1080p"],
        ),
        (
            "Home",
            2015,
            94,
            "Home (2015) 1080p BluRay",
            &[
                "Home 2009 1080p",
                "The Home 2014 720p",
                "Home Alone 1990 1080p",
            ],
        ),
        (
            "Sing",
            2016,
            108,
            "Sing (2016) 1080p BluRay",
            &[
                "Sing Street 2016 1080p",
                "Sing 1989 480p",
                "Sing 2 (2021) 1080p",
            ],
        ),
        (
            "Trolls",
            2016,
            92,
            "Trolls (2016) 1080p BluRay",
            &["Troll 2022 1080p NF", "Trolls World Tour 2020 1080p"],
        ),
        (
            "Spirit",
            2002,
            83,
            "Spirit 2002 1080p",
            &["The Spirit 2008 1080p BluRay", "Spirited Away 2001 1080p"],
        ),
        (
            "Bolt",
            2008,
            96,
            "Bolt (2008) 1080p BluRay",
            &["The Bolt 2009 720p", "Bolt 1994 480p"],
        ),
        (
            "Encanto",
            2021,
            102,
            "Encanto (2021) 1080p WEB-DL",
            &["El encanto 2020 720p", "Encanto 2019 720p"],
        ),
        (
            "Inside Out",
            2015,
            95,
            "Inside Out (2015) 1080p BluRay",
            &[
                "Inside Out (2011) 1080p",
                "Inside Out 2 (2024) 1080p",
                "Inside Out 2014 720p",
            ],
        ),
        (
            "Toy Story",
            1995,
            81,
            "Toy Story (1995) 1080p BluRay",
            &["Toy Story 3 (2010) 1080p", "Toy Story 1996 480p"],
        ),
        (
            "Abominable",
            2019,
            97,
            "Abominable (2019) 1080p BluRay",
            &[
                "Abominable 2006 1080p BluRay",
                "The Abominable Snowman 1957 720p",
            ],
        ),
        (
            "Planes",
            2013,
            92,
            "Planes (2013) 1080p BluRay",
            &[
                "Plane 2023 1080p",
                "Planes Trains and Automobiles 1987 1080p",
            ],
        ),
        (
            "The Kid",
            1921,
            68,
            "The Kid (1921) 1080p BluRay",
            &[
                "The Kid 2019 1080p",
                "The Karate Kid 1984 1080p",
                "Kid 1990 480p",
            ],
        ),
    ];

    fn copia(titulo: &str, bytes: u64) -> Resultado {
        let mut r = peli(titulo);
        r.hit.size = Some(bytes);
        r
    }

    /// Cada una, pedida con su ficha, sin que las fichas contesten y nombrándola la persona: nunca sale otra.
    #[test]
    fn las_que_se_llaman_casi_igual_no_se_cruzan() {
        const MB: u64 = 1_000_000;
        let mut cruces = Vec::new();
        for (titulo, ano, minutos, suya, otras) in CASI_IGUALES {
            let p = Pedida {
                titulo: titulo.to_owned(),
                tipo: "pelicula".to_owned(),
                ano: Some(ano),
                ..Pedida::default()
            };
            let ficha = Detalle {
                nombre: titulo.to_owned(),
                año: Some(ano),
                minutos: Some(minutos),
                ..Detalle::default()
            };
            let ocupa = u64::from(minutos) * 20 * MB;
            for ficha in [Some(&ficha), None] {
                for tocayas in [true, false] {
                    let cual = Cual::de(&p, ficha, tocayas);
                    if !cual.es(&copia(suya, ocupa)) {
                        cruces.push(format!("no sale {suya}"));
                    }
                    for otra in otras {
                        // Aunque cupiera por lo que ocupa.
                        let otra = copia(otra, ocupa);
                        if cual.es(&otra) || cual.puede_ser(&otra) {
                            cruces.push(format!("{titulo}: {}", otra.hit.title));
                        }
                    }
                }
            }
        }
        assert!(
            cruces.is_empty(),
            "{} cruces:\n{}",
            cruces.len(),
            cruces.join("\n")
        );
    }

    #[test]
    fn lo_que_ocupa_tiene_que_caber_en_lo_que_dura() {
        const MB: u64 = 1_000_000;
        let cual = |minutos| {
            let ficha = Detalle {
                nombre: "Piper".to_owned(),
                año: Some(2016),
                minutos: Some(minutos),
                ..Detalle::default()
            };
            Cual::de(&Pedida::default(), Some(&ficha), false)
        };
        let de = |titulo: &str, mb: u64| copia(titulo, mb * MB);
        assert!(
            !cual(6).es(&de("Piper (2016) 1080p WEBRip", 1_709)),
            "seis minutos no son 1,7 GB"
        );
        assert!(cual(6).es(&de("Piper (2016) 1080p WEBRip", 300)));
        assert!(
            cual(6).es(&de("Piper (2016) 2160p WEB", 3_000)),
            "en 4K, puede"
        );
        assert!(cual(96).es(&de("Piper (2016) 1080p BluRay x264", 12_000)));
        assert!(cual(96).es(&de("Piper (2016) 1080p BluRay REMUX", 34_000)));
        assert!(!cual(96).es(&de("Piper (2016) 1080p", 40)), "es un tráiler");
        let mut dice = de("Piper (2016) 1080p", 300);
        dice.hit.procedencia.segundos = Some(95 * 60);
        assert!(!cual(6).es(&dice), "su fuente dice que dura hora y media");
    }

    /// «Cosmos Laundromat» no tiene más copia que una que calla el año, y no hay otra que se llame así.
    #[test]
    fn la_unica_que_hay_vale_si_la_nombra_ella_y_todo_lo_demas_cuadra() {
        const MB: u64 = 1_000_000;
        let cual = |titulo: &str, tocayas| {
            let ficha = Detalle {
                nombre: titulo.to_owned(),
                año: Some(2015),
                minutos: Some(12),
                ..Detalle::default()
            };
            Cual::de(&Pedida::default(), Some(&ficha), tocayas)
        };
        let suya = copia("Cosmos Laundromat 1080p", 250 * MB);
        assert!(
            !cual("Cosmos Laundromat", false).es(&suya),
            "sola no se propone"
        );
        assert!(cual("Cosmos Laundromat", false).puede_ser(&suya));
        assert!(!cual("Cosmos Laundromat", true).puede_ser(&suya));
        let grande = copia("Cosmos Laundromat 1080p", 4_000 * MB);
        assert!(!cual("Cosmos Laundromat", false).puede_ser(&grande));
        assert!(!cual("Piper", false).puede_ser(&copia("Piper 1080p", 250 * MB)));
    }
}

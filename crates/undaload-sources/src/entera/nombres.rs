//! Qué tiene que ver un título con la obra que se busca: si es ella, si deriva de ella o si solo la menciona.

use crate::publicacion::nombre_llano;

/// Qué relación hay entre un título y una obra, de más a menos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relacion {
    /// Se llama como ella.
    Es,
    /// Empieza por su nombre y sigue: una secuela, un disco de ese grupo, un libro de esa autora. Lleva lo que
    /// queda, en palabras sin tildes.
    Deriva(Vec<String>),
    /// La nombra de pasada.
    Menciona,
    /// Nada.
    Ninguna,
}

/// Lo que acompaña a un nombre sin cambiar de qué obra se habla.
const NEUTRAS: [&str; 62] = [
    "tv",
    "serie",
    "series",
    "show",
    "anime",
    "animated",
    "miniserie",
    "miniseries",
    "complete",
    "completa",
    "completo",
    "completas",
    "collection",
    "coleccion",
    "the",
    "la",
    "el",
    "los",
    "las",
    "a",
    "y",
    "and",
    "de",
    "of",
    "en",
    "in",
    "full",
    "all",
    "todas",
    "todos",
    "hd",
    "uhd",
    "bd",
    "integral",
    "uncensored",
    "remastered",
    "espanol",
    "espana",
    "castellano",
    "latino",
    "spanish",
    "english",
    "ingles",
    "multi",
    "dual",
    "audio",
    "dub",
    "sub",
    "subs",
    "vose",
    "season",
    "seasons",
    "temporada",
    "temporadas",
    "pelicula",
    "peli",
    "movie",
    "film",
    "batch",
    "cour",
    "original",
    "version",
];

/// Lo que puede ir delante del nombre: dice qué es, no de qué obra se habla.
const DELANTE: [&str; 21] = [
    "manga",
    "comic",
    "comics",
    "anime",
    "ost",
    "soundtrack",
    "bso",
    "banda",
    "sonora",
    "libro",
    "novela",
    "audiolibro",
    "juego",
    "pelicula",
    "peli",
    "tv",
    "saga",
    "discografia",
    "discography",
    "coleccion",
    "pack",
];

/// ¿No añade nada al nombre?
pub(super) fn es_neutra(palabra: &str) -> bool {
    NEUTRAS.contains(&palabra)
}

/// Un nombre sin su artículo de delante: «The Witcher» y «Witcher» son el mismo.
pub(super) fn sin_articulo(nombre: &[String]) -> &[String] {
    match nombre {
        [a, resto @ ..]
            if !resto.is_empty()
                && matches!(a.as_str(), "the" | "el" | "la" | "los" | "las" | "a") =>
        {
            resto
        }
        _ => nombre,
    }
}

/// Cuántas palabras de `texto` ocupa `nombre` al principio, escrito junto o separado: «onepunch man» y
/// «one-punch man» empiezan igual.
fn empieza_por(texto: &[String], nombre: &[String]) -> Option<usize> {
    let mut quedan = nombre.iter().flat_map(|p| p.chars());
    let mut faltan: usize = nombre.iter().map(|p| p.chars().count()).sum();
    if faltan == 0 {
        return None;
    }
    for (i, palabra) in texto.iter().enumerate() {
        for c in palabra.chars() {
            if quedan.next() != Some(c) {
                return None;
            }
            faltan -= 1;
        }
        if faltan == 0 {
            return Some(i + 1);
        }
    }
    None
}

/// Los nombres de una obra, listos para comparar.
#[derive(Clone, Debug, Default)]
pub struct Nombres {
    /// En palabras, sin artículo y del más largo al más corto: así «one punch man» gana a «one punch».
    llanos: Vec<Vec<String>>,
}

impl Nombres {
    /// Prepara los nombres. Los que no dejan ninguna palabra no cuentan.
    pub fn nuevos<'a>(nombres: impl IntoIterator<Item = &'a str>) -> Self {
        let mut llanos: Vec<Vec<String>> = Vec::new();
        for nombre in nombres {
            let llano = sin_articulo(&nombre_llano(nombre)).to_vec();
            if !llano.is_empty() && !llanos.contains(&llano) {
                llanos.push(llano);
            }
        }
        llanos.sort_by_key(|n| std::cmp::Reverse(n.iter().map(String::len).sum::<usize>()));
        Self { llanos }
    }

    /// ¿Es ese uno de sus nombres?
    pub fn es_uno(&self, llano: &[String]) -> bool {
        let suyo = sin_articulo(llano);
        self.llanos
            .iter()
            .any(|n| empieza_por(suyo, n) == Some(suyo.len()))
    }

    /// Qué relación tiene con la obra lo que se llama `nombre`. `trozos` son las demás partes del título que
    /// suelen llevar otro nombre: lo que va entre paréntesis o tras una barra.
    pub fn relacion(&self, nombre: &[String], trozos: &[Vec<String>]) -> Relacion {
        let suyo = sin_articulo(nombre);
        if let Some(r) = self.al_principio(suyo) {
            return r;
        }
        // «Manga One Punch Man», «OST Dune», «1280 Sintel x264»: lo de delante dice qué es o cómo viene.
        let delante = suyo
            .iter()
            .take_while(|p| {
                DELANTE.contains(&p.as_str()) || es_neutra(p) || crate::piezas::es_tecnica(p)
            })
            .count();
        // «Full of It» no es «It», aunque también se llame «Eso»: cada nombre vale por el suyo.
        let con_peso = || Self {
            llanos: self
                .llanos
                .iter()
                .filter(|n| !crate::rank::es_todo_relleno(n))
                .cloned()
                .collect(),
        };
        if delante > 0
            && let Some(r) = con_peso().al_principio(&suyo[delante..])
        {
            return r;
        }
        // «葬送のフリーレン / Sousou no Frieren», «… (One-Punch Man Season 3)»: el nombre que se conoce va detrás.
        let de_numero = |p: &String| p.trim_start_matches(['s', 't']).parse::<u32>().is_ok();
        let suyo_detras = trozos
            .iter()
            .any(|t| match self.al_principio(sin_articulo(t)) {
                Some(Relacion::Es) => true,
                // Dos números son una temporada y un episodio; seis, la fecha y la hora de una partida.
                Some(Relacion::Deriva(resto)) => {
                    resto.iter().all(|p| es_neutra(p) || de_numero(p))
                        && resto.iter().filter(|p| de_numero(p)).count() < 3
                }
                _ => false,
            });
        if suyo_detras {
            return Relacion::Es;
        }
        let mencionada = std::iter::once(nombre)
            .chain(trozos.iter().map(Vec::as_slice))
            .any(|t| {
                (1..t.len()).any(|i| {
                    self.llanos
                        .iter()
                        .any(|n| empieza_por(&t[i..], n).is_some())
                })
            });
        if mencionada {
            Relacion::Menciona
        } else {
            Relacion::Ninguna
        }
    }

    /// ¿Se llama así, y todo lo demás que dice tiene explicación? «Mary Shelley - Frankenstein» es «Frankenstein» si
    /// `explica` sabe quién es Mary Shelley; «Frankenstein conquista el mundo» es otra cosa. Más exigente que
    /// [`Self::relacion`]: sirve para dar algo por encontrado, no para colocarlo en una lista.
    pub fn es_ella(
        &self,
        nombre: &[String],
        trozos: &[Vec<String>],
        explica: impl Fn(&str) -> bool,
    ) -> bool {
        /// Lo que se dice de una copia o de una edición, y no de otra obra.
        const DE_LA_COPIA: [&str; 34] = [
            "restored",
            "restaurada",
            "restaurado",
            "remasterizada",
            "silent",
            "muda",
            "mudo",
            "bw",
            "colorized",
            "short",
            "corto",
            "cortometraje",
            "edition",
            "edicion",
            "illustrated",
            "ilustrado",
            "ilustrada",
            "ebook",
            "audiobook",
            "audiolibro",
            "librivox",
            "gutenberg",
            "unabridged",
            "novel",
            "novela",
            "libro",
            "epub",
            "pdf",
            "mobi",
            "azw3",
            "djvu",
            "fb2",
            "cbz",
            "cbr",
        ];
        let de_mas = |p: &String| {
            es_neutra(p)
                || crate::piezas::es_tecnica(p)
                || DE_LA_COPIA.contains(&p.as_str())
                || explica(p)
        };
        if self.relacion(nombre, trozos) == Relacion::Es {
            return true;
        }
        (0..nombre.len()).any(|i| {
            self.llanos.iter().any(|n| {
                // «Full of It» no es «It»: a un título sin ninguna palabra que diga algo, lo de delante lo convierte en otro.
                let sin_peso = crate::rank::es_todo_relleno(n);
                let delante = sin_articulo(&nombre[..i]);
                if sin_peso && !delante.iter().all(|p| explica(p)) {
                    return false;
                }
                empieza_por(&nombre[i..], n)
                    .is_some_and(|k| nombre[..i].iter().chain(&nombre[i + k..]).all(de_mas))
            })
        })
    }

    /// Lo que sigue a su nombre, también lo que no cambia de obra: «Remastered», «Complete».
    pub(super) fn cola(&self, nombre: &[String]) -> Vec<String> {
        let suyo = sin_articulo(nombre);
        (0..suyo.len())
            .find_map(|i| {
                let n = self
                    .llanos
                    .iter()
                    .find_map(|n| empieza_por(&suyo[i..], n))?;
                Some(suyo[i + n..].to_vec())
            })
            .unwrap_or_default()
    }

    fn al_principio(&self, texto: &[String]) -> Option<Relacion> {
        let mut resto = texto;
        let mut alguno = false;
        // «Attack on Titan Shingeki no Kyojin»: dos nombres seguidos siguen siendo ella.
        while let Some(n) = self.llanos.iter().find_map(|n| empieza_por(resto, n)) {
            alguno = true;
            resto = sin_articulo(&resto[n..]);
        }
        if !alguno {
            return None;
        }
        let util: Vec<String> = resto.iter().filter(|p| !es_neutra(p)).cloned().collect();
        Some(if util.is_empty() {
            Relacion::Es
        } else {
            Relacion::Deriva(resto.to_vec())
        })
    }
}

/// Las partes de un título que pueden llevar otro nombre de la obra.
pub(super) fn trozos(titulo: &str) -> Vec<Vec<String>> {
    // Detrás del año o de cómo está hecha la copia, una palabra sola es de quien la sube: «Heart Of The Beast (2017) [1080p] [PROPER]»
    // no es «Proper».
    let mut de_la_copia = false;
    let de_copia = |p: &String| {
        let año = p.len() == 4 && p.parse::<u16>().is_ok_and(|n| (1880..=2100).contains(&n));
        año || crate::piezas::es_tecnica(p)
    };
    titulo
        .split(['|', '/', '(', ')', '[', ']', '～'])
        .enumerate()
        .map(|(i, t)| (i, nombre_llano(t)))
        .filter(move |(i, t)| {
            let sola = de_la_copia && t.len() == 1;
            de_la_copia |= t.iter().any(de_copia);
            *i > 0 && !sola
        })
        .map(|(_, t)| t)
        // Con una sola palabra corta casi siempre es una etiqueta.
        .filter(|t| t.len() > 1 || t.first().is_some_and(|p| p.chars().count() > 5))
        .take(8)
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn de(nombres: &[&str], titulo: &str) -> Relacion {
        let leida = crate::publicacion::leer(titulo, true);
        Nombres::nuevos(nombres.iter().copied()).relacion(&leida.nombre, &trozos(titulo))
    }

    #[test]
    fn darla_por_encontrada_pide_mas_que_nombrarla() {
        let es = |titulo: &str| {
            let leida = crate::publicacion::leer(titulo, false);
            Nombres::nuevos(["Frankenstein", "Frankenstein; or, The Modern Prometheus"]).es_ella(
                &leida.nombre,
                &trozos(titulo),
                |p| ["mary", "shelley"].contains(&p),
            )
        };
        for bien in [
            "Frankenstein - Mary Shelley.epub",
            "Mary Shelley - Frankenstein (1818)",
            "Frankenstein; or, the Modern Prometheus",
        ] {
            assert!(es(bien), "{bien}");
        }
        for mal in [
            "Frankenstein conquista el mundo",
            "Abbott and Costello Meet Frankenstein",
            "Frankenstein 2",
            "La novia de Frankenstein",
        ] {
            assert!(!es(mal), "{mal}");
        }
    }

    #[test]
    fn el_articulo_y_lo_de_delante_no_cambian_de_obra() {
        assert_eq!(
            de(&["The Witcher 3"], "Witcher 3 - GOTY"),
            Relacion::Deriva(vec!["goty".into()])
        );
        assert_eq!(de(&["Dune"], "OST Dune"), Relacion::Es);
        assert_eq!(de(&["Dune"], "Dunes of Mars"), Relacion::Ninguna);
    }

    /// Un título sin ninguna palabra que diga algo casi siempre está dentro de otro.
    #[test]
    fn it_no_es_todo_lo_que_lo_lleva() {
        let es = |pedido: &str, titulo: &str| {
            let l = crate::publicacion::leer(titulo, false);
            Nombres::nuevos([pedido]).es_ella(&l.nombre, &trozos(titulo), |_| false)
        };
        for suya in ["It.2017.1080p.BRRip.6CH.MkvCage", "It (1990) [1080p]"] {
            assert!(es("It", suya), "{suya}");
        }
        for otra in [
            "Full of It (2007) 1080p web",
            "Heart Of The Beast (2017) [1080p] [iT] [Castellano]",
            "Just Go With It (2011) 1080p BluRay",
        ] {
            assert!(!es("It", otra), "{otra}");
        }
        assert!(!es("Proper", "Heart Of The Beast (2017) [1080p] [PROPER]"));
        // Con otro nombre que sí dice algo, el corto sigue sin valer dentro de otro título.
        assert_eq!(
            de(&["Eso", "It"], "Full of It (2007) 1080p web"),
            Relacion::Menciona
        );
    }
}

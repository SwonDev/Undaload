//! Títulos conocidos, para sugerirlos al escribir sin preguntarle a nadie, y para entender lo que se deja a medias o lleva
//! una errata: películas, series, juegos y libros con página en bastantes Wikipedias. Salen de Wikidata, que es CC0; los
//! rehace `scripts/titulos.py`. También hay cómics, música y juegos libres, pero esos solo corrigen lo que está mal escrito: no se sugieren.

use std::io::Read as _;

use crate::category::Category;
use crate::errata::{self, Correccion};
use crate::rank;

static LISTA: &[u8] = include_bytes!("../datos/titulos.tsv.gz");

/// Lo que ocupa como mucho, sin comprimir.
const TOPE: u64 = 4 * 1024 * 1024;

/// Las clases que se sugieren al escribir: película, serie, juego y libro.
const SE_SUGIEREN: &str = "psjl";

/// ¿Es de una de esas clases?
fn es_de(linea: &str, clases: &str) -> bool {
    linea.chars().next().is_some_and(|c| clases.contains(c))
}

/// Sin la «y» del medio, que unas veces es «&».
fn sin_y(nombre: &str) -> std::borrow::Cow<'_, str> {
    if nombre.contains(" y ") || nombre.contains(" and ") {
        nombre.replace(" y ", " ").replace(" and ", " ").into()
    } else {
        nombre.into()
    }
}

/// Detrás de esas palabras, ¿empieza otra cosa? «La Niebla y Marea Alta» son dos películas, y no una de Marea Alta. `cuantas` no cuenta
/// las que quita [`sin_y`].
fn van_dos(llano: &str, cuantas: usize) -> bool {
    const JUNTAN: [char; 9] = [',', '&', '+', '，', '、', '和', '与', '跟', '及'];
    let palabra = |c: char| c.is_ascii_alphanumeric();
    let (mut van, mut resto) = (0, llano);
    while van < cuantas {
        let Some(empieza) = resto.find(palabra) else {
            return false;
        };
        let suya = &resto[empieza..];
        let (esta, sigue) = suya.split_at(suya.find(|c| !palabra(c)).unwrap_or(suya.len()));
        van += usize::from(van == 0 || !matches!(esta, "y" | "and"));
        resto = sigue;
    }
    let resto = resto.trim_start();
    resto.starts_with(JUNTAN) || ["y ", "e ", "and "].iter().any(|j| resto.starts_with(j))
}

/// Uno de los que casan con lo escrito.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Titulo {
    /// Como se llama en el idioma en que se escribe.
    pub nombre: String,
    /// Qué es.
    pub clase: Category,
    /// De cuándo es, si se sabe.
    pub ano: Option<u16>,
}

/// La lista, preparada para buscar en ella. Ocupa unos cuatro megas: se tiene mientras se escribe.
#[derive(Debug)]
pub struct Titulos {
    /// Como viene: clase, año y su nombre en español, en inglés y en chino, de más a menos conocido.
    texto: String,
    /// Lo mismo, plegado, con las líneas en el mismo orden.
    llano: String,
    /// Dónde empieza cada línea en uno y en otro.
    lineas: Vec<(u32, u32)>,
}

impl Titulos {
    /// Lee la lista que va dentro de la app.
    ///
    /// # Errors
    /// Si está dañada.
    pub fn leer() -> std::io::Result<Self> {
        let mut texto = String::new();
        flate2::read::GzDecoder::new(LISTA)
            .take(TOPE)
            .read_to_string(&mut texto)?;
        Ok(Self::de(texto))
    }

    fn de(texto: String) -> Self {
        let mut llano = String::with_capacity(texto.len());
        let (mut lineas, mut aqui) = (Vec::new(), 0);
        for linea in texto.split_inclusive('\n') {
            if !linea.starts_with('#') {
                // Caben de sobra: la lista no pasa de `TOPE`.
                lineas.push((aqui as u32, llano.len() as u32));
                llano.push_str(&plegar(linea.trim_end()));
                llano.push('\n');
            }
            aqui += linea.len();
        }
        Self {
            texto,
            llano,
            lineas,
        }
    }

    /// De cuándo es: «2026-12-26».
    #[must_use]
    pub fn fecha(&self) -> Option<&str> {
        let cabecera = self.texto.lines().next()?.strip_prefix('#')?;
        cabecera.rsplit(", ").next()
    }

    /// Los más conocidos que casan con lo escrito: primero los que empiezan así y después los que lo llevan al empezar una
    /// palabra. Ninguno vetado ni para adultos.
    #[must_use]
    pub fn que_casan(&self, escrito: &str, cuantos: usize) -> Vec<Titulo> {
        let escrito = plegar(escrito.trim());
        let palabras: Vec<&str> = escrito.split_whitespace().collect();
        if palabras.is_empty() {
            return Vec::new();
        }
        let (mut empiezan, mut llevan) = (Vec::new(), Vec::new());
        for (i, linea) in self.llano.lines().enumerate() {
            // El caso corriente es que no case: una sola búsqueda por línea.
            if !linea.contains(palabras[0]) || !es_de(linea, SE_SUGIEREN) {
                continue;
            }
            let nombres = linea.split('\t').skip(2);
            let mejor = nombres
                .enumerate()
                .filter_map(|(cual, nombre)| Some((como_casa(nombre, &escrito, &palabras)?, cual)))
                .min();
            match mejor {
                Some((Casa::Empieza, cual)) => empiezan.push((i, cual)),
                Some((Casa::Lleva, cual)) => llevan.push((i, cual)),
                None => {}
            }
            // Van de más a menos conocidos: con bastantes que empiezan así, lo que sigue ya no saldría.
            if empiezan.len() >= cuantos * 2 {
                break;
            }
        }
        let mut salen: Vec<Titulo> = Vec::new();
        for (i, cual) in empiezan.into_iter().chain(llevan) {
            if salen.len() == cuantos {
                break;
            }
            let Some(titulo) = self.titulo(i, cual) else {
                continue;
            };
            let prohibido = prohibido(titulo.clase, &titulo.nombre);
            // Buscarlos sería lo mismo: «Aladdín», de 1992 y de 2019.
            let repetido = || {
                salen
                    .iter()
                    .any(|t| plegar(&t.nombre) == plegar(&titulo.nombre))
            };
            if !prohibido && !repetido() {
                salen.push(titulo);
            }
        }
        salen
    }

    /// ¿Es el nombre entero de uno de ellos? Da igual cómo estén los signos, las tildes y las mayúsculas.
    #[must_use]
    pub fn consta(&self, escrito: &str) -> bool {
        let escritas = palabras(escrito);
        let Some(larga) = escritas.iter().max_by_key(|p| p.len()) else {
            return false;
        };
        let lineas = self.llano.lines();
        lineas
            .filter(|l| es_de(l, SE_SUGIEREN) && l.contains(larga.as_str()))
            .flat_map(|l| l.split('\t').skip(2))
            .any(|nombre| palabras(nombre) == escritas)
    }

    /// Lo escrito con sus palabras enteras: «Pride Prej» es «pride prejudice». Solo si todos los títulos que casan las acaban
    /// igual: «juego de t» puede ser «Juego de Tronos» y muchos más. Una palabra sola ya es algo: «Verdi» no es «Verdict».
    #[must_use]
    pub fn completar(&self, escrito: &str) -> Option<String> {
        /// Con menos letras empieza cualquier cosa.
        const BASTAN: usize = 3;
        let escritas = rank::tokens(escrito);
        let larga = escritas.iter().max_by_key(|p| p.len())?;
        if escritas.len() < 2 || larga.len() < BASTAN {
            return None;
        }
        // Cada palabra, como acaba en los títulos que las llevan todas.
        let mut acaban: Vec<Option<String>> = vec![None; escritas.len()];
        let mut enteras = vec![false; escritas.len()];
        let lineas = self.llano.lines();
        for linea in lineas.filter(|l| es_de(l, SE_SUGIEREN) && l.contains(larga.as_str())) {
            for nombre in linea.split('\t').skip(2) {
                let suyas = rank::tokens(nombre);
                let son: Option<Vec<&String>> = escritas
                    .iter()
                    .map(|p| {
                        let igual = suyas.iter().find(|s| *s == p);
                        igual.or_else(|| suyas.iter().find(|s| s.starts_with(p.as_str())))
                    })
                    .collect();
                for (i, suya) in son.into_iter().flatten().enumerate() {
                    if *suya == escritas[i] {
                        enteras[i] = true;
                    } else if escritas[i].len() < BASTAN
                        || acaban[i].as_ref().is_some_and(|ya| ya != suya)
                    {
                        return None;
                    } else {
                        acaban[i] = Some(suya.clone());
                    }
                }
            }
        }
        // «Star Wars» y «Star Wars Rebels»: la que ya es una palabra se queda como está.
        let salen: Vec<String> = escritas
            .iter()
            .zip(acaban.into_iter().zip(enteras))
            .map(|(p, (acaba, entera))| acaba.filter(|_| !entera).unwrap_or_else(|| p.clone()))
            .collect();
        let completo = salen.join(" ");
        (salen != escritas && !prohibido(Category::Otros, &completo)).then_some(completo)
    }

    /// El título que se quiso escribir, si lo escrito no es ninguno y se queda a una letra de uno solo: «sntel» es «Sintel».
    /// El año del final se respeta.
    #[must_use]
    pub fn bien_escrito(&self, escrito: &str) -> Option<Correccion> {
        self.bien_escrito_en(escrito, SE_SUGIEREN)
    }

    /// Lo mismo que [`Self::bien_escrito`] y [`Self::el_de_delante`], con los cómics, la música y los juegos libres que tocan a lo
    /// que se busca. Si es el nombre de una película o de un libro, no se corrige.
    #[must_use]
    pub fn entre_los_demas(
        &self,
        escrito: &str,
        categoria: Option<Category>,
    ) -> (Option<Correccion>, Option<Correccion>) {
        let clases = match categoria {
            None => "gcm",
            Some(Category::Libros) => "c",
            Some(Category::Music) => "m",
            Some(Category::Games) => "g",
            Some(_) => "",
        };
        if clases.is_empty() || self.consta(escrito) {
            return (None, None);
        }
        // De una en una: «freeoom» está igual de cerca de «Freedoom», el juego, que de una canción que se llama «Freedom».
        let mut de_cada = (0..clases.len()).map(|i| &clases[i..=i]);
        let bien = de_cada.find_map(|c| self.bien_escrito_en(escrito, c));
        (bien, self.el_de_delante_en(escrito, clases))
    }

    fn bien_escrito_en(&self, escrito: &str, clases: &str) -> Option<Correccion> {
        if !errata::corregible_aqui(escrito) {
            return None;
        }
        let llano = plegar(escrito.trim());
        let con_articulo = sin_articulo(&llano) != llano;
        let mut pedidas = rank::tokens(&sin_y(&llano));
        let ano = pedidas
            .pop_if(|p| p.len() == 4 && matches!(p.parse::<u16>(), Ok(1880..=2100)))
            .filter(|_| !pedidas.is_empty());
        let pedido = pedidas.join(" ");
        // La primera letra casi nunca se falla: «krita» no es «Rita». Y así se descartan casi todos sin partirlos.
        let primera = pedido.chars().next()?;
        let mut mejor: Option<(usize, usize, usize, Vec<String>)> = None;
        let mut empate = false;
        let lineas = self.llano.lines().enumerate();
        for (i, linea) in lineas.filter(|(_, l)| es_de(l, clases)) {
            for (cual, nombre) in linea.split('\t').skip(2).enumerate() {
                let nombre = if con_articulo {
                    nombre
                } else {
                    sin_articulo(nombre)
                };
                if !nombre.starts_with(primera) {
                    continue;
                }
                let nombre = sin_y(nombre);
                if nombre.len().abs_diff(pedido.len()) > errata::CAMBIOS + nombre.len() / 4 {
                    continue;
                }
                if rank::tokens(&nombre) == pedidas {
                    return None;
                }
                if !errata::es_evidente(&pedido, &nombre) {
                    continue;
                }
                let lejos = errata::letras_cambiadas(&pedido, &nombre);
                match &mejor {
                    Some((ya, ..)) if *ya < lejos => {}
                    // «Ghosts I-IV» y «Ghosts I–IV» son el mismo.
                    Some((ya, _, _, otro)) if *ya == lejos => {
                        empate |= *otro != rank::tokens(&nombre);
                    }
                    _ => {
                        (mejor, empate) = (Some((lejos, i, cual, rank::tokens(&nombre))), false);
                    }
                }
            }
        }
        let (_, i, cual, nombre) = mejor.filter(|_| !empate)?;
        let titulo = self.titulo(i, cual)?;
        let con_ano = |t: &str| match &ano {
            Some(ano) => format!("{t} {ano}"),
            None => t.to_owned(),
        };
        (!prohibido(titulo.clase, &titulo.nombre)).then(|| Correccion {
            consulta: con_ano(&nombre.join(" ")),
            escrita: con_ano(&titulo.nombre),
        })
    }

    /// El título más largo con el que empieza lo escrito, si detrás solo puede ir quien la hizo: «nosferatu murnau».
    #[must_use]
    pub fn el_de_delante(&self, escrito: &str) -> Option<Correccion> {
        self.el_de_delante_en(escrito, SE_SUGIEREN)
    }

    fn el_de_delante_en(&self, escrito: &str, clases: &str) -> Option<Correccion> {
        let llano = plegar(escrito.trim());
        let con_articulo = sin_articulo(&llano) != llano;
        let pedidas = rank::tokens(&sin_y(&llano));
        let primera = *pedidas.first()?.as_bytes().first()?;
        let mut mejor: Option<(usize, usize, usize)> = None;
        let lineas = self.llano.lines().enumerate();
        for (i, linea) in lineas.filter(|(_, l)| es_de(l, clases)) {
            for (cual, nombre) in linea.split('\t').skip(2).enumerate() {
                let nombre = if con_articulo {
                    nombre
                } else {
                    sin_articulo(nombre)
                };
                // Casi todos se descartan por la primera letra, sin partirlos.
                if nombre.as_bytes().first() != Some(&primera) {
                    continue;
                }
                let suyas = rank::tokens(&sin_y(nombre));
                if errata::va_delante(&suyas, &pedidas)
                    && mejor.is_none_or(|(ya, ..)| suyas.len() > ya)
                {
                    mejor = Some((suyas.len(), i, cual));
                }
            }
        }
        let (cuantas, i, cual) = mejor.filter(|(n, ..)| !van_dos(&llano, *n))?;
        let titulo = self.titulo(i, cual)?;
        (!prohibido(titulo.clase, &titulo.nombre)).then(|| Correccion {
            consulta: pedidas[..cuantas].join(" "),
            escrita: titulo.nombre,
        })
    }

    fn titulo(&self, i: usize, cual: usize) -> Option<Titulo> {
        let desde = self.lineas.get(i)?.0 as usize;
        let mut celdas = self.texto.get(desde..)?.lines().next()?.split('\t');
        let clase = match celdas.next()? {
            "p" => Category::Movies,
            "s" => Category::Tv,
            "j" | "g" => Category::Games,
            "l" | "c" => Category::Libros,
            "m" => Category::Music,
            _ => return None,
        };
        let ano = celdas.next()?.parse().ok();
        let nombre = celdas.nth(cual).filter(|n| !n.is_empty())?.to_owned();
        Some(Titulo { nombre, clase, ano })
    }
}

fn prohibido(clase: Category, nombre: &str) -> bool {
    rank::consulta_vetada(nombre, None)
        || rank::es_adulto(clase, nombre)
        || rank::pide_adultos(nombre)
}

/// ¿Se sugeriría ese nombre con esto escrito? Con la misma vara que los de la lista.
#[must_use]
pub fn casa(nombre: &str, escrito: &str) -> bool {
    let (nombre, escrito) = (plegar(nombre), plegar(escrito.trim()));
    let palabras: Vec<&str> = escrito.split_whitespace().collect();
    !palabras.is_empty() && como_casa(&nombre, &escrito, &palabras).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Casa {
    Empieza,
    Lleva,
}

/// ¿Casa ese nombre? Cada palabra escrita tiene que empezar una de las suyas. En chino no hay espacios: vale en cualquier
/// sitio.
fn como_casa(nombre: &str, escrito: &str, palabras: &[&str]) -> Option<Casa> {
    if nombre.starts_with(escrito) || sin_articulo(nombre).starts_with(escrito) {
        return Some(Casa::Empieza);
    }
    let empieza_una = |palabra: &&str| {
        nombre.match_indices(*palabra).any(|(donde, _)| {
            let antes = nombre[..donde].chars().next_back();
            antes.is_none_or(|c| !c.is_alphanumeric() || !c.is_ascii() && !c.is_lowercase())
        })
    };
    palabras.iter().all(empieza_una).then_some(Casa::Lleva)
}

/// «El padrino» también se busca escribiendo «padrino».
fn sin_articulo(nombre: &str) -> &str {
    const ARTICULOS: [&str; 7] = ["el ", "la ", "los ", "las ", "the ", "a ", "un "];
    let suyo = ARTICULOS.iter().find_map(|a| nombre.strip_prefix(a));
    suyo.unwrap_or(nombre)
}

/// Sin mayúsculas ni tildes, y sin tocar lo que separa las celdas.
fn plegar(texto: &str) -> String {
    rank::plegar(texto).to_lowercase()
}

/// Las palabras de un nombre, sin signos, tildes ni mayúsculas, en cualquier escritura. [`rank::tokens`] solo ve las letras latinas.
#[must_use]
pub fn palabras(texto: &str) -> Vec<String> {
    plegar(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_sabe_si_algo_es_el_nombre_entero_de_uno() {
        let t = Titulos::leer().expect("va dentro de la app");
        for si in [
            "Atrápame si puedes",
            "atrapame si puedes",
            "¿Quién engañó a Roger Rabbit?",
            "谁杀了莎拉？",
            "谁杀了莎拉",
        ] {
            assert!(t.consta(si), "{si}");
        }
        for no in [
            "",
            "?",
            "Atrápame si",
            "solo me salen cosas en inglés",
            "pero he buscado un juego",
            "谁杀了",
            "怎么都是英文的",
            "怎么都是 3D 的",
        ] {
            assert!(!t.consta(no), "{no}");
        }
    }

    fn nombres(t: &Titulos, escrito: &str) -> Vec<String> {
        let salen = t.que_casan(escrito, 6);
        salen.into_iter().map(|t| t.nombre).collect()
    }

    #[test]
    fn salen_los_mas_conocidos_que_empiezan_asi_con_y_sin_articulo() {
        let t = Titulos::leer().expect("va dentro de la app");
        for (escrito, primero) in [
            ("padri", "El padrino"),
            ("el padr", "El padrino"),
            ("juego de t", "Juego de Tronos"),
            ("game of thr", "Game of Thrones"),
            ("minec", "Minecraft"),
            ("教父", "教父"),
        ] {
            let salen = nombres(&t, escrito);
            assert_eq!(
                salen.first().map(String::as_str),
                Some(primero),
                "{escrito}: {salen:?}"
            );
        }
        assert!(nombres(&t, "  ").is_empty() && nombres(&t, "zxqv").is_empty());
    }

    #[test]
    fn los_comics_la_musica_y_los_juegos_libres_corrigen_y_no_se_sugieren() {
        let t = Titulos::leer().expect("va dentro de la app");
        for (escrito, categoria, bien) in [
            ("krzy kat", None, "krazy kat"),
            ("krzy kat", Some(Category::Libros), "krazy kat"),
            (
                "smoke on the watr",
                Some(Category::Music),
                "smoke on the water",
            ),
            ("ghots i-iv", None, "ghosts i iv"),
            ("peper y carrot", None, "pepper carrot"),
        ] {
            let sale = t.entre_los_demas(escrito, categoria).0;
            let sale = sale.map(|c| c.consulta);
            assert!(sale.is_some_and(|s| s.ends_with(bien)), "{escrito}");
            assert!(t.bien_escrito(escrito).is_none(), "{escrito}");
        }
        // «FreeCol» está a dos letras y «Freedoom» a una.
        let otro = t.bien_escrito("freeoom").expect("uno parecido");
        let suyo = t.entre_los_demas("freeoom", None).0;
        let suyo = errata::la_mas_cercana("freeoom", otro, suyo.as_ref());
        assert_eq!(suyo.consulta, "freedoom");
        // Buscando una película no se propone un disco, y lo que ya es un título se queda como está.
        assert_eq!(
            t.entre_los_demas("krzy kat", Some(Category::Movies)).0,
            None
        );
        assert_eq!(t.entre_los_demas("El padrino", None), (None, None));
        assert!(nombres(&t, "krazy ka").is_empty());
    }

    /// Se corregía «La Niebla y Marea Alta» por «La niebla», y Undine se dejaba la segunda.
    #[test]
    fn dos_titulos_juntos_no_son_uno_y_quien_lo_hizo() {
        let t = Titulos::leer().expect("va dentro de la app");
        for dos in [
            "La Niebla y Marea Alta",
            "La Niebla and Marea Alta",
            "La Niebla 和 Marea Alta",
            "Nosferatu, Metropolis",
        ] {
            assert_eq!(t.el_de_delante(dos), None, "{dos}");
        }
        for (de_uno, suyo) in [
            ("nosferatu murnau", "nosferatu"),
            ("romeo y julieta zeffirelli", "romeo julieta"),
        ] {
            let sale = t.el_de_delante(de_uno).map(|c| c.consulta);
            assert_eq!(sale.as_deref(), Some(suyo), "{de_uno}");
        }
    }

    #[test]
    fn casa_por_el_principio_de_cada_palabra_y_no_por_en_medio() {
        let t = Titulos::de(
            "# Wikidata, CC0-1.0, 2026-01-02\n\
             p\t1922\tEl gran faro\tThe Great Lighthouse\n\
             s\t\tFaro norte\n\
             j\t2010\tLos faroleros\n\
             p\t1950\tEl farol\n"
                .to_owned(),
        );
        assert_eq!(
            nombres(&t, "faro"),
            ["Faro norte", "Los faroleros", "El farol", "El gran faro"]
        );
        assert_eq!(nombres(&t, "gran far"), ["El gran faro"]);
        assert_eq!(nombres(&t, "light"), ["The Great Lighthouse"]);
        assert!(nombres(&t, "aro").is_empty());
        assert!(casa("El faro del sur", "faro") && casa("El faro del sur", "sur fa"));
        assert!(!casa("El faro del sur", "aro") && !casa("El faro del sur", " "));
        assert_eq!(t.fecha(), Some("2026-01-02"));
        let norte = &t.que_casan("faro n", 1)[0];
        assert_eq!((norte.clase, norte.ano), (Category::Tv, None));
    }

    #[test]
    fn lo_que_se_deja_a_medias_se_completa_si_solo_puede_ser_eso() {
        let t = Titulos::leer().expect("va dentro de la app");
        for (escrito, entero) in [
            ("Pride and Prej", "pride and prejudice"),
            ("Pride Prej", "pride prejudice"),
            ("The Great Train Rob", "the great train robbery"),
            ("Great Train Rob", "great train robbery"),
            ("battle for wesnot", "battle for wesnoth"),
            ("Ana Karen", "ana karenina"),
        ] {
            assert_eq!(t.completar(escrito).as_deref(), Some(entero), "{escrito}");
        }
        for escrito in [
            "Pride and Prejudice",
            "juego de t",
            "star wars",
            "the time machine",
            "blender",
            "krita",
            "audacity",
            "kevin macleod",
            "linux mint",
            "la casa",
            "verdi",
            "liszt",
            "OpenTT",
            "ubuntu 24.04",
            "",
            "zxqv prej",
        ] {
            assert_eq!(t.completar(escrito), None, "{escrito}");
        }
    }

    #[test]
    fn una_letra_mal_se_corrige_si_solo_puede_ser_un_titulo() {
        let t = Titulos::leer().expect("va dentro de la app");
        for (escrito, titulo) in [
            ("Sntel", "Sintel"),
            ("OpenTDD", "OpenTTD"),
            ("OpenTT", "OpenTTD"),
            ("SupertuxKrat", "SuperTuxKart"),
            ("The Great Train Robery", "The Great Train Robbery"),
            (
                "The Great Train Robery 1903",
                "The Great Train Robbery 1903",
            ),
            ("frankenstien", "Frankenstein"),
        ] {
            let suya = t.bien_escrito(escrito).map(|c| c.escrita);
            assert_eq!(suya.as_deref(), Some(titulo), "{escrito}");
        }
        for escrito in [
            "sintel",
            "audacty",
            "krita",
            "blendr",
            "kokoro tts",
            "calibre",
            "gimp",
            "kdenlive",
            "nosferatu",
            "1903",
        ] {
            assert_eq!(t.bien_escrito(escrito), None, "{escrito}");
        }
    }

    /// Se mira la lista entera: por cada título, que no se sugiera si no se podría buscar.
    #[test]
    fn ninguno_de_los_que_salen_es_vetado_ni_para_adultos() {
        let t = Titulos::leer().expect("va dentro de la app");
        assert!(t.lineas.len() > 20_000, "{}", t.lineas.len());
        let dos_letras = ('a'..='z').flat_map(|a| ('a'..='z').map(move |b| format!("{a}{b}")));
        for escrito in
            dos_letras.chain(["porn", "xxx", "sexo", "hentai", "erotic"].map(str::to_owned))
        {
            for titulo in t.que_casan(&escrito, 6) {
                assert!(!rank::consulta_vetada(&titulo.nombre, None), "{titulo:?}");
                assert!(!rank::pide_adultos(&titulo.nombre), "{titulo:?}");
            }
        }
    }
}

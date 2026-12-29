//! Lo que encuentra una tele al entrar: carpetas y, dentro, lo que se ve o se oye. Se hace de una vez con lo que da la
//! app, y la tele se pasea por ello sin volver a preguntarle.

use std::collections::{BTreeMap, HashMap};

use sha2::{Digest as _, Sha256};
use undaload_idioma::{t, tf};
use unicode_normalization::UnicodeNormalization as _;

/// Lo de «Recién llegado».
const RECIENTES: usize = 40;
/// La carpeta de la que cuelga todo: así la llama el estándar.
pub(super) const RAIZ: &str = "0";
pub(super) const MUSICA: &str = "musica";
pub(super) const FOTOS: &str = "fotos";

/// Qué es una cosa de la Biblioteca.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    Pelicula,
    Episodio {
        serie: String,
        temporada: Option<u32>,
        /// Para ponerlos en orden.
        numero: u32,
    },
    Video,
    Cancion {
        artista: String,
        disco: String,
        /// El número del disco y el de la canción en él.
        puesto: (u32, u32),
    },
    Imagen,
}

/// Una cosa que se le puede dar a una tele. La app ya ha mirado que esté analizada y a la vista.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pieza {
    /// El suyo en la Biblioteca, para pedirla.
    pub id: i64,
    pub que: Que,
    pub titulo: String,
    /// La de su archivo, en minúsculas y sin punto: por ella se sabe lo que es.
    pub extension: String,
    pub mide: u64,
    /// Segundos, si se sabe.
    pub dura: Option<u64>,
    pub año: Option<u16>,
    /// Segundos Unix.
    pub llego: i64,
}

/// Lo que hay en la Biblioteca para las teles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Estanteria {
    pub piezas: Vec<Pieza>,
    /// Las listas de música de la persona, por el número de sus canciones.
    pub listas: Vec<(String, Vec<i64>)>,
}

/// De qué clase es, para el estándar y para buscar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Forma {
    Video,
    Audio,
    Imagen,
}

impl Pieza {
    pub(super) fn forma(&self) -> Forma {
        match self.que {
            Que::Pelicula | Que::Episodio { .. } | Que::Video => Forma::Video,
            Que::Cancion { .. } => Forma::Audio,
            Que::Imagen => Forma::Imagen,
        }
    }

    /// Todo lo que dice, para buscar en ello.
    fn dicho(&self) -> String {
        match &self.que {
            Que::Episodio { serie, .. } => llano(&format!("{serie} {}", self.titulo)),
            Que::Cancion { artista, disco, .. } => {
                llano(&format!("{} {artista} {disco}", self.titulo))
            }
            Que::Pelicula | Que::Video | Que::Imagen => llano(&self.titulo),
        }
    }
}

#[derive(Debug)]
struct Carpeta {
    padre: String,
    titulo: String,
    dentro: Vec<Hijo>,
}

#[derive(Clone, Debug)]
enum Hijo {
    Carpeta(String),
    Pieza(usize),
}

/// Una carpeta o una cosa, como se le cuenta a la tele.
#[derive(Debug)]
pub(super) enum Cosa<'a> {
    Carpeta {
        id: &'a str,
        padre: &'a str,
        titulo: &'a str,
        dentro: usize,
    },
    Pieza {
        /// En qué carpeta se está viendo: la misma puede estar en varias.
        en: &'a str,
        pieza: &'a Pieza,
    },
}

/// Lo que se enseña de una vez, y cuánto hay en total.
#[derive(Debug, Default)]
pub(super) struct Hoja<'a> {
    pub cosas: Vec<Cosa<'a>>,
    pub total: usize,
}

/// Lo que se busca.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Criterio {
    pub forma: Option<Forma>,
    pub palabras: Vec<String>,
    /// Pide carpetas, y buscando no se dan.
    pub de_carpetas: bool,
}

impl Criterio {
    /// `(upnp:class derivedfrom "object.item.videoItem") and dc:title contains "silo"`. Cada tele lo escribe a su
    /// manera, y repite las mismas palabras para el título, el artista y el disco: vale con que estén en alguno.
    pub(super) fn leer(texto: &str) -> Self {
        let mut suyo = Self::default();
        let mut antes = texto;
        while let Some((delante, detras)) = antes.split_once('"') {
            let Some((dicho, resto)) = hasta_la_comilla(detras) else {
                break;
            };
            antes = resto;
            let delante = delante.to_ascii_lowercase();
            // La propiedad es lo último que se nombra antes de las comillas.
            if delante.rfind("upnp:class") > delante.rfind("dc:") {
                let clase = dicho.to_ascii_lowercase();
                suyo.de_carpetas |= clase.starts_with("object.container");
                suyo.forma = suyo.forma.or(if clase.contains("videoitem") {
                    Some(Forma::Video)
                } else if clase.contains("audioitem") {
                    Some(Forma::Audio)
                } else if clase.contains("imageitem") {
                    Some(Forma::Imagen)
                } else {
                    None
                });
                continue;
            }
            for palabra in llano(&dicho).split_whitespace() {
                if !suyo.palabras.iter().any(|p| p == palabra) {
                    suyo.palabras.push(palabra.to_owned());
                }
            }
        }
        suyo
    }

    fn casa(&self, p: &Pieza) -> bool {
        if self.de_carpetas || self.forma.is_some_and(|f| f != p.forma()) {
            return false;
        }
        let dicho = p.dicho();
        self.palabras.iter().all(|x| dicho.contains(x.as_str()))
    }
}

/// Lo escrito entre comillas y lo que va detrás. Una comilla de dentro lleva una barra delante.
fn hasta_la_comilla(texto: &str) -> Option<(String, &str)> {
    let mut dicho = String::new();
    let mut letras = texto.char_indices();
    while let Some((i, c)) = letras.next() {
        match c {
            '\\' => dicho.extend(letras.next().map(|(_, c)| c)),
            '"' => return Some((dicho, &texto[i + 1..])),
            c => dicho.push(c),
        }
    }
    None
}

/// Sin tildes ni mayúsculas.
fn llano(texto: &str) -> String {
    texto
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// Para poner en orden: el 2 va antes que el 10.
fn orden(texto: &str) -> String {
    let mut sale = String::new();
    let mut cifras = String::new();
    for c in llano(texto).chars().chain(['\0']) {
        if c.is_ascii_digit() {
            cifras.push(c);
            continue;
        }
        if !cifras.is_empty() {
            sale.push_str(&format!("{cifras:0>12}"));
            cifras.clear();
        }
        sale.push(c);
    }
    sale
}

/// El nombre de una carpeta para la tele: no cambia mientras se llame igual.
fn clave(de: &str, nombre: &str) -> String {
    let suma = Sha256::digest(nombre.as_bytes());
    let corta: String = suma[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("{de}-{corta}")
}

#[derive(Debug, Default)]
pub(super) struct Catalogo {
    piezas: Vec<Pieza>,
    carpetas: HashMap<String, Carpeta>,
    /// Con qué se nota si ha cambiado algo.
    pub huella: u64,
}

impl Catalogo {
    pub(super) fn de(e: Estanteria) -> Self {
        use std::hash::{DefaultHasher, Hash as _, Hasher as _};
        let mut huella = DefaultHasher::new();
        e.hash(&mut huella);
        let mut c = Self {
            huella: huella.finish(),
            piezas: e.piezas,
            ..Self::default()
        };
        c.poner("-1", RAIZ, "Undaload");
        let ordenes: Vec<String> = c.piezas.iter().map(|p| orden(&p.titulo)).collect();
        let de = |cual: &dyn Fn(&Que) -> bool| {
            let mut suyas: Vec<usize> = (0..c.piezas.len())
                .filter(|i| cual(&c.piezas[*i].que))
                .collect();
            suyas.sort_by(|a, b| ordenes[*a].cmp(&ordenes[*b]));
            suyas
        };
        let peliculas = de(&|q| matches!(q, Que::Pelicula));
        let episodios = de(&|q| matches!(q, Que::Episodio { .. }));
        let videos = de(&|q| matches!(q, Que::Video));
        let canciones = de(&|q| matches!(q, Que::Cancion { .. }));
        let mut fotos = de(&|q| matches!(q, Que::Imagen));
        let mas_nuevas = |suyas: &mut Vec<usize>| {
            suyas.sort_by_key(|i| std::cmp::Reverse(c.piezas[*i].llego));
        };
        mas_nuevas(&mut fotos);
        let mut nuevos = [&peliculas[..], &episodios, &videos].concat();
        // Con pocos no hace falta: son los mismos de debajo.
        let hacen_falta = nuevos.len() > RECIENTES / 2;
        mas_nuevas(&mut nuevos);
        nuevos.truncate(RECIENTES);
        if hacen_falta {
            c.llenar(RAIZ, "nuevos", t!("Recién llegado"), &nuevos);
        }
        c.llenar(RAIZ, "peliculas", t!("Películas"), &peliculas);
        c.poner_series(&episodios);
        c.llenar(RAIZ, "videos", t!("Vídeos"), &videos);
        c.poner_musica(&canciones, &e.listas);
        c.llenar(RAIZ, FOTOS, t!("Fotos"), &fotos);
        c
    }

    fn poner(&mut self, padre: &str, id: &str, titulo: &str) {
        if let Some(p) = self.carpetas.get_mut(padre) {
            p.dentro.push(Hijo::Carpeta(id.to_owned()));
        }
        let nueva = Carpeta {
            padre: padre.to_owned(),
            titulo: titulo.to_owned(),
            dentro: Vec::new(),
        };
        self.carpetas.insert(id.to_owned(), nueva);
    }

    /// Una carpeta con esas cosas; sin ninguna, no se pone.
    fn llenar(&mut self, padre: &str, id: &str, titulo: &str, suyas: &[usize]) {
        if suyas.is_empty() {
            return;
        }
        self.poner(padre, id, titulo);
        if let Some(c) = self.carpetas.get_mut(id) {
            c.dentro = suyas.iter().map(|i| Hijo::Pieza(*i)).collect();
        }
    }

    /// Cada serie, con sus temporadas; la que solo tiene una, con sus capítulos sin dar más pasos.
    fn poner_series(&mut self, episodios: &[usize]) {
        /// De cada temporada, sus capítulos con su número.
        type Temporadas = BTreeMap<Option<u32>, Vec<(u32, usize)>>;
        if episodios.is_empty() {
            return;
        }
        let mut series: BTreeMap<(String, String), Temporadas> = BTreeMap::new();
        for i in episodios {
            if let Que::Episodio {
                serie,
                temporada,
                numero,
            } = &self.piezas[*i].que
            {
                let suya = series.entry((orden(serie), serie.clone())).or_default();
                suya.entry(*temporada).or_default().push((*numero, *i));
            }
        }
        self.poner(RAIZ, "series", t!("Series"));
        for ((_, serie), temporadas) in series {
            let suya = clave("serie", &serie);
            let una_sola = temporadas.len() == 1;
            if !una_sola {
                self.poner("series", &suya, &serie);
            }
            for (temporada, mut capitulos) in temporadas {
                capitulos.sort_unstable();
                let capitulos: Vec<usize> = capitulos.into_iter().map(|(_, i)| i).collect();
                if una_sola {
                    self.llenar("series", &suya, &serie, &capitulos);
                    continue;
                }
                let (cual, titulo) = match temporada {
                    Some(0) => ("0".to_owned(), t!("Especiales").to_owned()),
                    Some(n) => (n.to_string(), tf!("Temporada {n}")),
                    None => ("x".to_owned(), t!("Sin temporada").to_owned()),
                };
                self.llenar(&suya, &format!("{suya}-{cual}"), &titulo, &capitulos);
            }
        }
    }

    fn poner_musica(&mut self, canciones: &[usize], listas: &[(String, Vec<i64>)]) {
        if canciones.is_empty() {
            return;
        }
        self.poner(RAIZ, MUSICA, t!("Música"));
        // Por disco y número, y no por título.
        let mut en_su_disco = canciones.to_vec();
        en_su_disco.sort_by_key(|i| match &self.piezas[*i].que {
            Que::Cancion { disco, puesto, .. } => (orden(disco), *puesto),
            _ => Default::default(),
        });
        let mut discos: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        let mut artistas: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        for i in &en_su_disco {
            if let Que::Cancion { artista, disco, .. } = &self.piezas[*i].que {
                for (en, nombre) in [(&mut discos, disco), (&mut artistas, artista)] {
                    if !nombre.is_empty() {
                        let suyo = en.entry((orden(nombre), nombre.clone())).or_default();
                        suyo.push(*i);
                    }
                }
            }
        }
        for (id, titulo, grupos) in [
            ("discos", t!("Discos"), discos),
            ("artistas", t!("Artistas"), artistas),
        ] {
            if !grupos.is_empty() {
                self.poner(MUSICA, id, titulo);
            }
            for ((_, nombre), suyas) in grupos {
                self.llenar(id, &clave(id, &nombre), &nombre, &suyas);
            }
        }
        let por_id: HashMap<i64, usize> =
            canciones.iter().map(|i| (self.piezas[*i].id, *i)).collect();
        let listas: Vec<(&String, Vec<usize>)> = listas
            .iter()
            .map(|(n, ids)| {
                (
                    n,
                    ids.iter()
                        .filter_map(|id| por_id.get(id).copied())
                        .collect(),
                )
            })
            .filter(|(_, suyas): &(_, Vec<usize>)| !suyas.is_empty())
            .collect();
        if !listas.is_empty() {
            self.poner(MUSICA, "listas", t!("Listas"));
        }
        for (i, (nombre, suyas)) in listas.into_iter().enumerate() {
            // Dos pueden llamarse igual.
            let suya = clave("lista", &format!("{i} {nombre}"));
            self.llenar("listas", &suya, nombre, &suyas);
        }
        self.llenar(MUSICA, "canciones", t!("Canciones"), canciones);
    }

    /// Lo que hay en una carpeta, desde uno y como mucho tantos.
    pub(super) fn dentro(&self, cual: &str, desde: usize, cuantos: usize) -> Option<Hoja<'_>> {
        let (id, c) = self.carpetas.get_key_value(cual)?;
        let hijos = c.dentro.iter().skip(desde).take(cuantos);
        Some(Hoja {
            cosas: hijos
                .filter_map(|h| match h {
                    Hijo::Carpeta(suya) => self.carpeta(suya),
                    Hijo::Pieza(i) => Some(Cosa::Pieza {
                        en: id,
                        pieza: self.piezas.get(*i)?,
                    }),
                })
                .collect(),
            total: c.dentro.len(),
        })
    }

    fn carpeta(&self, cual: &str) -> Option<Cosa<'_>> {
        let (id, c) = self.carpetas.get_key_value(cual)?;
        Some(Cosa::Carpeta {
            id,
            padre: &c.padre,
            titulo: &c.titulo,
            dentro: c.dentro.len(),
        })
    }

    /// Una sola cosa, por el nombre que se le dio a la tele: «peliculas» o «peliculas!12».
    pub(super) fn una(&self, cual: &str) -> Option<Cosa<'_>> {
        let Some((en, id)) = cual.split_once('!') else {
            return self.carpeta(cual);
        };
        let (en, _) = self.carpetas.get_key_value(en)?;
        let id: i64 = id.parse().ok()?;
        let pieza = self.piezas.iter().find(|p| p.id == id)?;
        Some(Cosa::Pieza { en, pieza })
    }

    /// Lo que casa con lo que se busca, por título.
    pub(super) fn buscar(&self, que: &Criterio, desde: usize, cuantos: usize) -> Hoja<'_> {
        let mut casan: Vec<&Pieza> = self.piezas.iter().filter(|p| que.casa(p)).collect();
        casan.sort_by_cached_key(|p| orden(&p.titulo));
        Hoja {
            total: casan.len(),
            cosas: casan
                .into_iter()
                .skip(desde)
                .take(cuantos)
                .map(|pieza| Cosa::Pieza { en: RAIZ, pieza })
                .collect(),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::teles) fn pieza(id: i64, que: Que, titulo: &str) -> Pieza {
        let extension = match que {
            Que::Cancion { .. } => "flac",
            Que::Imagen => "jpg",
            _ => "mkv",
        };
        Pieza {
            id,
            que,
            titulo: titulo.to_owned(),
            extension: extension.to_owned(),
            mide: 1_000,
            dura: Some(3_725),
            año: Some(1927),
            llego: id,
        }
    }

    pub(in crate::teles) fn de_muestra() -> Estanteria {
        let episodio = |serie: &str, temporada, numero| Que::Episodio {
            serie: serie.to_owned(),
            temporada,
            numero,
        };
        let cancion = |disco: &str, n| Que::Cancion {
            artista: "Ana".to_owned(),
            disco: disco.to_owned(),
            puesto: (1, n),
        };
        Estanteria {
            piezas: vec![
                pieza(1, Que::Pelicula, "Volumen 10"),
                pieza(2, Que::Pelicula, "Volumen 2"),
                pieza(3, Que::Pelicula, "Árbol & <cía>"),
                pieza(4, episodio("Silo", Some(2), 1), "E1"),
                pieza(5, episodio("Silo", Some(1), 10), "E10"),
                pieza(6, episodio("Silo", Some(1), 2), "E2"),
                pieza(7, episodio("Mareas", None, 1), "E1"),
                pieza(8, cancion("Bruma", 2), "Alba"),
                pieza(9, cancion("Bruma", 1), "Zarpa"),
                pieza(10, Que::Imagen, "Puerto"),
            ],
            listas: vec![
                ("Coche".to_owned(), vec![8, 99, 9]),
                ("Sin nada aquí".to_owned(), vec![99]),
            ],
        }
    }

    fn ve(c: &Catalogo, cual: &str) -> Vec<String> {
        let hoja = c.dentro(cual, 0, 100).expect("la carpeta");
        assert_eq!(hoja.total, hoja.cosas.len());
        hoja.cosas
            .iter()
            .map(|x| match x {
                Cosa::Carpeta { titulo, dentro, .. } => format!("{titulo} ({dentro})"),
                Cosa::Pieza { pieza, .. } => pieza.titulo.clone(),
            })
            .collect()
    }

    fn cual(c: &Catalogo, en: &str, titulo: &str) -> String {
        let hoja = c.dentro(en, 0, 100).expect("la carpeta");
        let suya = hoja.cosas.iter().find_map(|x| match x {
            Cosa::Carpeta { id, titulo: t, .. } if *t == titulo => Some((*id).to_owned()),
            _ => None,
        });
        suya.expect("esa carpeta")
    }

    #[test]
    fn cada_cosa_en_su_carpeta_y_en_su_orden() {
        let c = Catalogo::de(de_muestra());
        assert_eq!(
            ve(&c, RAIZ),
            ["Películas (3)", "Series (2)", "Música (4)", "Fotos (1)"]
        );
        assert_eq!(
            ve(&c, "peliculas"),
            ["Árbol & <cía>", "Volumen 2", "Volumen 10"]
        );
        // La que solo tiene una temporada enseña ya sus capítulos.
        assert_eq!(ve(&c, "series"), ["Mareas (1)", "Silo (2)"]);
        assert_eq!(ve(&c, &cual(&c, "series", "Mareas")), ["E1"]);
        let silo = cual(&c, "series", "Silo");
        assert_eq!(ve(&c, &silo), ["Temporada 1 (2)", "Temporada 2 (1)"]);
        assert_eq!(ve(&c, &cual(&c, &silo, "Temporada 1")), ["E2", "E10"]);
        assert_eq!(
            ve(&c, MUSICA),
            ["Discos (1)", "Artistas (1)", "Listas (1)", "Canciones (2)"]
        );
        assert_eq!(ve(&c, &cual(&c, "discos", "Bruma")), ["Zarpa", "Alba"]);
        assert_eq!(ve(&c, &cual(&c, "listas", "Coche")), ["Alba", "Zarpa"]);
        assert_eq!(ve(&c, "canciones"), ["Alba", "Zarpa"]);
    }

    #[test]
    fn se_da_por_partes_y_se_vuelve_a_encontrar_por_su_nombre() {
        let c = Catalogo::de(de_muestra());
        let hoja = c.dentro("peliculas", 1, 1).expect("está");
        assert_eq!((hoja.cosas.len(), hoja.total), (1, 3));
        assert!(
            c.dentro("peliculas", 50, 10)
                .expect("está")
                .cosas
                .is_empty()
        );
        assert!(c.dentro("no-esta", 0, 10).is_none());
        let Some(Cosa::Pieza { en, pieza }) = c.una("peliculas!2") else {
            panic!("una película")
        };
        assert_eq!((en, pieza.id), ("peliculas", 2));
        assert!(matches!(
            c.una(RAIZ),
            Some(Cosa::Carpeta { padre: "-1", .. })
        ));
        for malo in ["peliculas!99", "nada!2", "peliculas!x", ""] {
            assert!(c.una(malo).is_none(), "{malo}");
        }
    }

    #[test]
    fn se_busca_como_lo_pide_cada_tele() {
        let c = Catalogo::de(de_muestra());
        let hay = |criterio: &str| -> Vec<i64> {
            let suyo = Criterio::leer(criterio);
            let hoja = c.buscar(&suyo, 0, 100);
            let ids = hoja.cosas.iter().map(|x| match x {
                Cosa::Pieza { pieza, .. } => pieza.id,
                Cosa::Carpeta { .. } => panic!("solo cosas"),
            });
            ids.collect()
        };
        assert_eq!(hay(r#"dc:title contains "arbol""#), [3]);
        assert_eq!(
            hay(
                r#"(upnp:class derivedfrom "object.item.videoItem") and (dc:title contains "silo")"#
            ),
            [4, 6, 5]
        );
        // Lo mismo para el título, el artista y el disco.
        assert_eq!(
            hay(
                r#"upnp:class derivedfrom "object.item.audioItem" and (dc:title contains "BRUMA" or upnp:artist contains "BRUMA")"#
            ),
            [8, 9]
        );
        assert_eq!(hay("*").len(), 10);
        assert!(hay(r#"upnp:class = "object.container.album.musicAlbum""#).is_empty());
        assert!(hay(r#"dc:title contains "a\"b""#).is_empty());
        assert_eq!(hay(r#"dc:title contains "sin cerrar"#).len(), 10);
    }

    #[test]
    fn se_nota_si_cambia_algo_y_sin_nada_no_se_rompe() {
        let antes = Catalogo::de(de_muestra()).huella;
        assert_eq!(Catalogo::de(de_muestra()).huella, antes);
        let mut otra = de_muestra();
        otra.piezas.pop();
        assert_ne!(Catalogo::de(otra).huella, antes);
        assert!(ve(&Catalogo::de(Estanteria::default()), RAIZ).is_empty());
    }
}

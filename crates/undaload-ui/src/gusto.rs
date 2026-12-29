//! Lo que querría quien no dice más que un nombre, de lo que no es un programa: de una serie, el principio; de un libro,
//! el libro y no su cómic ni quien lo lee; de un modelo, el suyo y no una versión que ha hecho otro. Va detrás de llevar lo buscado y
//! delante de cuánta gente lo comparte. Con más palabras manda lo escrito, y esto no opina.

use std::collections::HashSet;

use undaload_sources::category::{Category, Recurso};
use undaload_sources::clasica::{self, Pieza, Trae};
use undaload_sources::clasicos::{self, Fila, Libro};
use undaload_sources::fichas::Tipo;
use undaload_sources::publicacion::{Especie, Numero, nombre_llano};
use undaload_sources::rank;

use crate::consultor::Pedido;
use crate::consultor::escrito::Escrita;
use crate::entera;
use crate::state::Resultado;

/// Palabras de un modelo que alguien ha cambiado a partir de otro, o de una prueba.
const RETOCADO: [&str; 22] = [
    "abliterated",
    "abliterix",
    "uncensored",
    "heretic",
    "nsfw",
    "lora",
    "loras",
    "distill",
    "distilled",
    "finetune",
    "finetuned",
    "ft",
    "merged",
    "merge",
    "pruned",
    "checkpoint",
    "random",
    "test",
    "detox",
    "saes",
    "roleplay",
    "persona",
];

/// Lo mejor primero: si es de la clase de cosa que se busca, y si es por donde se empieza.
pub type Puesto = (u8, u8);

/// Lo que se querría en una búsqueda.
pub struct Gusto {
    /// De qué clase es lo que más se conoce con ese nombre, o lo que se pide con su autor.
    clase: Option<Clase>,
    /// Se ha escrito también quién lo firma: lo que no es de esa clase es otra cosa, se llame como se llame.
    firmado: bool,
    /// La clase que se ha escrito, que manda sobre todo lo que se suponga.
    escrita: Option<Escrita>,
    /// Se ha elegido una categoría que no es de vídeo.
    sin_video: bool,
    /// Se pide una parte, y entonces no se empieza por el principio.
    pide_parte: bool,
    pide_comic: bool,
    pide_audio: bool,
    /// La obra de música clásica que se pide, si es una.
    pieza: Option<Pieza>,
    /// El clásico literario, si es uno.
    libro: Option<Libro>,
    /// Se piden libros: por su autor, por lo que se escribe, por lo que más se conoce o por la categoría.
    solo_libros: bool,
    /// El idioma de la app: la edición que se espera es la suya.
    idioma: &'static str,
    /// Las palabras de lo buscado, juntas.
    junto: String,
    /// Los modelos que tienen otro hermano preparado para conversar.
    a_medias: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Video,
    Musica,
    Libro,
    Programa,
}

impl Clase {
    fn de(categoria: Category) -> Option<Self> {
        Some(match categoria {
            Category::Movies | Category::Tv | Category::Anime => Self::Video,
            Category::Music => Self::Musica,
            Category::Libros => Self::Libro,
            Category::Programas | Category::Games | Category::Android => Self::Programa,
            _ => return None,
        })
    }

    fn de_lo_conocido(tipo: Tipo) -> Option<Self> {
        Some(match tipo {
            Tipo::Serie | Tipo::Pelicula | Tipo::Saga | Tipo::Cine => Self::Video,
            Tipo::Artista | Tipo::Disco => Self::Musica,
            Tipo::Libro | Tipo::Autoria => Self::Libro,
            Tipo::Juego | Tipo::Programa => Self::Programa,
            Tipo::Otra => return None,
        })
    }
}

impl Gusto {
    /// El de lo que se ha pedido, con lo que hay en la lista.
    pub fn de(pedido: &Pedido<'_>, lista: &[Resultado]) -> Self {
        let palabras = nombre_llano(pedido.texto);
        let pide = |cuales: &[&str]| palabras.iter().any(|p| cuales.contains(&p.as_str()));
        let leido = undaload_sources::entera::leer(
            pedido.texto,
            Category::Tv,
            undaload_sources::Idioma::NoDice,
        );
        let en_todo = pedido.categoria.is_none();
        let escrita = pedido.filtros.clase;
        let pieza = clasica::leer(pedido.texto);
        // «Sherlock Holmes audiobook» llega sin su «audiobook», y es lo que dice que se habla de un libro.
        let de_leer = matches!(escrita, Some(Escrita::Libro | Escrita::Audiolibro));
        let libro = if de_leer {
            clasicos::leer(&format!("{} libro", pedido.texto))
        } else {
            clasicos::leer(pedido.texto)
        };
        let libro = libro.filter(|_| pieza.is_none());
        let libro = match escrita {
            Some(Escrita::Audiolibro) => libro.map(Libro::para_oir),
            _ => libro,
        };
        let de_libros = en_todo && libro.as_ref().is_some_and(Libro::es_seguro);
        let de_musica = en_todo && pieza.as_ref().is_some_and(Pieza::es_musica);
        let en_video = en_todo && pieza.as_ref().is_some_and(Pieza::se_pide_en_video);
        let firmada = (en_todo && !de_musica && !en_video && !de_libros)
            .then(|| con_su_autor(&rank::palabras_clave(pedido.texto), lista))
            .flatten()
            .or(de_musica.then_some(Clase::Musica))
            .or(en_video.then_some(Clase::Video))
            .or(de_libros.then_some(Clase::Libro));
        let conocida = pedido.conocida.filter(|_| en_todo);
        let clase = firmada
            .or_else(|| conocida.and_then(Clase::de_lo_conocido))
            .filter(|_| escrita.is_none());
        Self {
            clase,
            solo_libros: clase == Some(Clase::Libro)
                || de_leer
                || pedido.categoria == Some(Category::Libros),
            firmado: firmada.is_some(),
            escrita,
            sin_video: pedido
                .categoria
                .and_then(Clase::de)
                .is_some_and(|c| c != Clase::Video),
            pide_parte: leido.numero.is_some()
                || pide(&["temporada", "season", "capitulo", "episodio", "episode"])
                || clasica::es_un_movimiento(pedido.texto),
            pieza,
            libro,
            idioma: undaload_idioma::actual().id(),
            pide_comic: pide(&["comic", "comics", "tebeo", "tebeos", "manga", "cbr", "cbz"]),
            pide_audio: escrita == Some(Escrita::Audiolibro)
                || pide(&[
                    "audiolibro",
                    "audiolibros",
                    "audiobook",
                    "audiobooks",
                    "mp3",
                ]),
            junto: palabras.concat(),
            a_medias: a_medias(lista),
        }
    }

    /// Su puesto. A quien no le toca ninguna de estas reglas se queda delante, con todos los demás.
    pub fn puesto(&self, r: &Resultado) -> Puesto {
        (self.de_su_clase(r), self.por_donde_se_empieza(r))
    }

    /// «Alice Lewis Carroll»: la película que dice «(Lewis Carroll)» en su título no es lo que él escribió, y de lo que
    /// nadie ha clasificado, o de un sonido para juegos, no se sabe.
    pub fn no_lo_firma(&self, r: &Resultado) -> bool {
        self.escrita.map_or_else(
            || self.firmado && Clase::de(r.hit.category) != self.clase,
            |escrita| !es_lo_escrito(escrita, r),
        )
    }

    /// Se pide una obra de música clásica: qué es cada título lo dice ella, y no las palabras que le sigan.
    pub fn es_de_clasica(&self) -> bool {
        self.pieza.is_some()
    }

    /// ¿Es el clásico que se pide, lo llame como lo llame? «爱丽丝梦游仙境» es «Alicia», y no lleva ni una de sus letras.
    pub fn la_nombra(&self, r: &Resultado) -> bool {
        self.libro
            .as_ref()
            .is_some_and(|l| self.puede_ser_el_libro(r) && l.la_nombra(&r.hit.title))
    }

    /// Lo es, o nadie lo ha clasificado y no es un vídeo. Los que se escuchan están en cualquier sitio.
    fn puede_ser_el_libro(&self, r: &Resultado) -> bool {
        match r.hit.category {
            Category::Libros => true,
            Category::Otros => !entera::leido(r).lectura.de_video,
            _ => self.escrita == Some(Escrita::Audiolibro) && es_audiolibro(r),
        }
    }

    /// Se pide un clásico, y no su película: qué edición es lo dice ya su puesto, y no las palabras que le sigan.
    pub fn pide_un_clasico(&self) -> bool {
        self.solo_libros && self.libro.is_some()
    }

    fn de_su_clase(&self, r: &Resultado) -> u8 {
        let de_un_libro = self.pide_un_clasico();
        if (self.sin_video || de_un_libro) && r.hit.category == Category::Otros {
            return u8::from(entera::leido(r).lectura.de_video);
        }
        match (self.clase, Clase::de(r.hit.category)) {
            (Some(pedida), Some(suya)) => u8::from(pedida != suya),
            // Un «Ode to Joy» de 8 bits para juegos, detrás hasta de un vídeo con la orquesta.
            (Some(_), None) if self.es_de_clasica() && r.hit.category == Category::Recursos => 2,
            (Some(_), None) if de_un_libro => 2,
            _ => 0,
        }
    }

    fn por_donde_se_empieza(&self, r: &Resultado) -> u8 {
        if self.escrita == Some(Escrita::Partitura) {
            let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
            // «Neue Märchen für… — Elise Muller» no es de Beethoven.
            let ajena = self
                .pieza
                .as_ref()
                .is_some_and(|p| !p.la_firma(&r.hit.title, autor));
            return u8::from(!es_partitura(r)) + u8::from(ajena);
        }
        if let Some(pieza) = &self.pieza
            && !matches!(r.hit.category, Category::Libros | Category::Games)
        {
            let trae = match pieza.trae(&r.hit.title) {
                Trae::Sola => 0,
                Trae::ConOtras => 1,
                Trae::Trozo => 2,
                Trae::Arreglo => 3,
            };
            // «Moonlight» y «Sonata» están también en un episodio de una serie: va antes lo que dice de quién es.
            let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
            return 2 * trae + u8::from(!pieza.la_firma(&r.hit.title, autor));
        }
        // Entre vídeos y juegos que se llaman igual no se sabe si se pide el libro, y no se tocan sus puestos.
        if let Some(libro) = self.libro.as_ref().filter(|_| self.solo_libros)
            && self.puede_ser_el_libro(r)
        {
            // Lo que nadie ha clasificado, detrás de su igual que sí consta que es un libro: «三国演义» es también una serie.
            let sin_clasificar = 2 * u8::from(r.hit.category == Category::Otros);
            return libro.puesto(&fila_de(r), self.idioma) + sin_clasificar;
        }
        match r.hit.category {
            Category::Tv | Category::Anime | Category::Movies => self.de_una_serie(r),
            // Lo que nadie clasifica, si su título dice de qué episodio es.
            Category::Otros if r.ficha.capitulo.is_some() => self.de_una_serie(r),
            Category::Libros => {
                let especie = entera::leido(r).lectura.especie;
                let comic = especie == Some(Especie::Comic) || es_de_comic(&r.hit.title);
                let leido = es_audiolibro(r);
                let otra_cosa = comic && !self.pide_comic || leido && !self.pide_audio;
                u8::from(otra_cosa || es_un_tomo_de_varios(&r.hit.title))
            }
            Category::Modelos => self.de_un_modelo(r),
            Category::Music => {
                u8::from(!self.pide_parte && clasica::es_un_movimiento(&r.hit.title))
            }
            _ => 0,
        }
    }

    /// Nadie que escribe «Bonanza» quiere el episodio 25 de la novena temporada: primero, la serie entera o la primera
    /// temporada; después, el primer episodio, las demás temporadas y los demás episodios.
    fn de_una_serie(&self, r: &Resultado) -> u8 {
        /// Con tantos episodios seguidos ya es una temporada.
        const UNA_TEMPORADA: u32 = 6;
        if self.pide_parte {
            return 0;
        }
        // Lo que no dice de qué parte es va entero o no es una serie.
        match r.ficha.capitulo.as_deref().and_then(de_la_ficha) {
            Some(Numero::Temporadas { primera, .. }) => 2 * u8::from(primera > 1),
            Some(Numero::Episodios {
                temporada,
                desde,
                hasta,
            }) => match (
                temporada > 1,
                hasta.saturating_sub(desde) + 1 >= UNA_TEMPORADA,
            ) {
                (false, true) => 0,
                (true, true) => 2,
                (false, false) if desde == 1 => 1,
                _ => 3,
            },
            _ => 0,
        }
    }

    fn de_un_modelo(&self, r: &Resultado) -> u8 {
        let titulo = r.hit.title.to_lowercase();
        let nombre = titulo.rsplit('/').next().unwrap_or(&titulo);
        let palabras = nombre_llano(nombre);
        if palabras.iter().any(|p| RETOCADO.contains(&p.as_str())) {
            return 3;
        }
        let junto = palabras.concat();
        let suyo = junto.strip_prefix("meta").unwrap_or(&junto);
        if !suyo.starts_with(&self.junto) {
            return 2;
        }
        u8::from(self.a_medias.contains(nombre))
    }
}

fn fila_de(r: &Resultado) -> Fila<'_> {
    use undaload_sources::Idioma;
    Fila {
        titulo: &r.hit.title,
        autor: r.hit.procedencia.autor.as_deref(),
        // Open Library dice los de todas sus ediciones, y no el de la que da.
        idioma: match r.hit.idioma {
            _ if r.hit.source == undaload_sources::SourceKind::OpenLibrary => None,
            Idioma::Castellano | Idioma::Latino => Some("es"),
            Idioma::Ingles => Some("en"),
            Idioma::Otro => Some("otro"),
            Idioma::Vose | Idioma::Multi | Idioma::NoDice => None,
        },
        leido: es_audiolibro(r),
    }
}

/// ¿Es de la clase que se ha escrito?
fn es_lo_escrito(escrita: Escrita, r: &Resultado) -> bool {
    match escrita {
        Escrita::Audiolibro => es_audiolibro(r),
        // Muchas las guarda una biblioteca, que las da como libros.
        Escrita::Partitura => r.hit.category == Category::Libros || es_partitura(r),
        Escrita::Midi => es_midi(r),
        Escrita::Libro => r.hit.category == Category::Libros,
        Escrita::Disco => r.hit.category == Category::Music,
    }
}

pub(crate) fn es_audiolibro(r: &Resultado) -> bool {
    entera::leido(r).lectura.especie == Some(Especie::Audiolibro)
        || r.hit.source == undaload_sources::SourceKind::LibriVox
}

fn es_midi(r: &Resultado) -> bool {
    let dice = nombre_llano(&r.hit.title);
    dice.iter().any(|p| p == "midi" || p == "mid")
}

fn es_partitura(r: &Resultado) -> bool {
    r.hit.category_code.as_deref() == Some(Recurso::Partitura.id())
        || nombre_llano(&r.hit.title)
            .iter()
            .any(|p| ["partitura", "partituras"].contains(&p.as_str()))
}

/// «T8 · E4», «T2», «T1–3»: de qué parte es, según lo que se enseña.
fn de_la_ficha(capitulo: &str) -> Option<Numero> {
    let tramo = |letra: char| -> Option<(u32, u32)> {
        let suyo = capitulo.split(" · ").find_map(|p| p.strip_prefix(letra))?;
        let (desde, hasta) = suyo.split_once('–').unwrap_or((suyo, suyo));
        Some((desde.parse().ok()?, hasta.parse().ok()?))
    };
    let temporadas = tramo('T');
    match (temporadas, tramo('E')) {
        (Some((temporada, _)), Some((desde, hasta))) => Some(Numero::Episodios {
            temporada,
            desde,
            hasta,
        }),
        (Some((primera, ultima)), None) => Some(Numero::Temporadas { primera, ultima }),
        _ => None,
    }
}

/// «Frankenstein Mary Shelley»: quien escribe el título y a su autor pide lo que hizo ese autor, y no la película.
///
/// De una sinfonía hay también partituras, que firma el mismo y son libros: manda de lo que haya más.
fn con_su_autor(pedidas: &[String], lista: &[Resultado]) -> Option<Clase> {
    let la_que_mas = |minimo: usize, es_suya: &dyn Fn(&Resultado) -> bool| {
        let cuantas = |de: Category| {
            let suyas = lista.iter().filter(|r| r.hit.category == de);
            suyas.filter(|r| es_suya(r)).count()
        };
        let (libros, musica) = (cuantas(Category::Libros), cuantas(Category::Music));
        (libros.max(musica) >= minimo).then_some(if musica > libros {
            Clase::Musica
        } else {
            Clase::Libro
        })
    };
    // Un apellido suelto puede ser casualidad: hacen falta dos que lo digan.
    la_que_mas(1, &|r| con_su_nombre(pedidas, r))
        .or_else(|| la_que_mas(2, &|r| con_su_apellido(pedidas, r)))
}

/// «Frankenstein Mary Shelley»: el nombre entero de quien lo firma, y algo más.
fn con_su_nombre(pedidas: &[String], r: &Resultado) -> bool {
    let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
    let suyo = rank::palabras_clave(autor);
    suyo.len() > 1 && pedidas.len() > suyo.len() && suyo.iter().all(|p| pedidas.contains(p))
}

/// «Frankenstein Shelley»: el apellido de quien lo firma, y todo lo demás, de su título.
fn con_su_apellido(pedidas: &[String], r: &Resultado) -> bool {
    let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
    let autor = rank::palabras_clave(autor);
    let Some(apellido) = autor.last().filter(|a| a.len() > 3) else {
        return false;
    };
    let titulo = rank::palabras_clave(&r.hit.title);
    let mut resto = pedidas.iter().filter(|p| *p != apellido).peekable();
    pedidas.contains(apellido)
        && resto.peek().is_some()
        && resto.all(|p| titulo.contains(p) && !autor.contains(p))
}

/// Los modelos sin preparar para conversar de los que también está el preparado: «gemma-4-12B» y «gemma-4-12B-it».
fn a_medias(lista: &[Resultado]) -> HashSet<String> {
    lista
        .iter()
        .filter(|r| r.hit.category == Category::Modelos)
        .filter_map(|r| {
            let titulo = r.hit.title.to_lowercase();
            let nombre = titulo.rsplit('/').next()?;
            let base = ["-it", "-instruct", "-chat"]
                .iter()
                .find_map(|cola| nombre.strip_suffix(cola))?;
            Some([base.to_owned(), format!("{base}-base")])
        })
        .flatten()
        .collect()
}

/// «Pride and Prejudice [1/2]»: media novela.
fn es_un_tomo_de_varios(titulo: &str) -> bool {
    titulo
        .split('[')
        .skip(1)
        .filter_map(|t| t.split_once(']')?.0.split_once('/'))
        .any(|(n, de)| n.parse::<u8>().is_ok() && de.parse::<u8>().is_ok_and(|de| de > 1))
}

fn es_de_comic(titulo: &str) -> bool {
    let titulo = titulo.trim().to_lowercase();
    titulo.ends_with(".cbr") || titulo.ends_with(".cbz") || titulo.contains("[crg]")
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::SourceKind;

    use super::*;
    use crate::consultor::Filtros;
    use crate::escenas::resultado;

    #[test]
    fn con_el_apellido_de_quien_lo_firma_tambien_se_quiere_el_libro() {
        let de = |titulo: &str, categoria, autor: Option<&str>| {
            let mut r = resultado(titulo, SourceKind::OpenLibrary, categoria, 0, 0);
            r.hit.procedencia.autor = autor.map(str::to_owned);
            r
        };
        let lista = [
            de(
                "Frankenstein — Mary Shelley",
                Category::Libros,
                Some("Mary Shelley"),
            ),
            de(
                "Frankenstein 1818",
                Category::Libros,
                Some("Mary Wollstonecraft Shelley"),
            ),
            de(
                "Mary Shelley's Frankenstein (1994) 1080p",
                Category::Movies,
                None,
            ),
        ];
        let filtros = Filtros::default();
        let otra_cosa = |texto: &str| {
            let pedido = Pedido {
                texto,
                nombres: &[],
                categoria: None,
                conocida: None,
                filtros: &filtros,
            };
            let gusto = Gusto::de(&pedido, &lista);
            lista.each_ref().map(|r| gusto.no_lo_firma(r))
        };
        assert_eq!(otra_cosa("Frankenstein Shelley"), [false, false, true]);
        assert_eq!(otra_cosa("frankenstein mary shelley"), [false, false, true]);
        for texto in [
            "frankenstein",
            "mary shelley",
            "frankenstein 1994",
            "shelley",
        ] {
            assert_eq!(otra_cosa(texto), [false; 3], "{texto}");
        }
    }

    #[test]
    fn de_una_sinfonia_se_quiere_la_musica_y_no_la_partitura() {
        let de = |titulo: &str, categoria| {
            let mut r = resultado(titulo, SourceKind::InternetArchive, categoria, 0, 0);
            r.hit.procedencia.autor = Some("Ludwig van Beethoven".to_owned());
            r
        };
        let lista = [
            de("Symphony No. 5 in C minor Opus 67", Category::Libros),
            de("Beethoven Symphony No. 5 Op. 67", Category::Music),
            de("Beethoven: Symphony No. 5 in C minor", Category::Music),
            de("Beethoven: Symphony No. 5", Category::Recursos),
        ];
        let filtros = Filtros::default();
        for texto in [
            "Symphony No. 5 Beethoven",
            "symphony 5 ludwig van beethoven",
        ] {
            let pedido = Pedido {
                texto,
                nombres: &[],
                categoria: None,
                conocida: None,
                filtros: &filtros,
            };
            let gusto = Gusto::de(&pedido, &lista);
            let otra_cosa = lista.each_ref().map(|r| gusto.no_lo_firma(r));
            assert_eq!(otra_cosa, [true, false, false, true], "{texto}");
        }
    }

    #[test]
    fn si_se_escribe_de_que_clase_se_quiere_manda_eso() {
        let de = |titulo: &str, categoria| {
            let mut r = resultado(titulo, SourceKind::InternetArchive, categoria, 0, 5);
            r.hit.procedencia.autor = Some("Ludwig van Beethoven".to_owned());
            r
        };
        let mut de_mutopia = de("Symphony No. 5 — Beethoven", Category::Recursos);
        de_mutopia.hit.category_code = Some(Recurso::Partitura.id().to_owned());
        let lista = [
            de("Symphony No. 5 (1977) 1080p", Category::Movies),
            de("Beethoven: Symphony No. 5", Category::Music),
            de("Beethoven: Symphony No. 5 in C minor", Category::Music),
            de("Symphony No. 5 Opus 67", Category::Libros),
            de("Symphony No. 5 [Audiobook]", Category::Libros),
            de_mutopia,
        ];
        let puestos = |clase| {
            let filtros = Filtros {
                clase: Some(clase),
                ..Filtros::default()
            };
            let pedido = Pedido {
                texto: "Symphony No. 5 Beethoven",
                nombres: &[],
                categoria: None,
                conocida: None,
                filtros: &filtros,
            };
            let gusto = Gusto::de(&pedido, &lista);
            let mut orden: Vec<usize> = (0..lista.len()).collect();
            orden.sort_by_key(|&i| (gusto.no_lo_firma(&lista[i]), gusto.puesto(&lista[i])));
            orden
        };
        assert_eq!(puestos(Escrita::Partitura)[..2], [5, 3]);
        assert_eq!(puestos(Escrita::Libro)[..2], [3, 4]);
        assert_eq!(puestos(Escrita::Disco)[..2], [1, 2]);
        assert_eq!(puestos(Escrita::Audiolibro)[0], 4);
    }
}

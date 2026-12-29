//! Adaptadores de las fuentes que no pasan por el consultor: hosts base, cobertura de
//! categoría, rutas de consulta y parseo de cuerpo a [`SearchHit`] (funciones puras, sin red).
//!
//! Torznab se configura por indexador, y OpenFace lo consulta el consultor (`crates/undaload-ui`).
//!
//! Todos los datos vienen de internet y no son de fiar: campos ausentes → `None`, hash inválido
//! → descartado, resultado sin nada por donde bajarlo → descartado, salvo en las que dan el archivo al
//! descargar (`PeerTube`, NASA). Nada de `unwrap`/`expect` fuera de las pruebas.

pub mod abiertas;
mod academictorrents;
mod ambientcg;
pub mod aventuras;
mod bibliotecas;
mod catalogos;
pub(crate) mod civitai;
pub(crate) mod comunes;
mod datos_gob;
mod fosstorrents;
pub mod gutenberg;
mod internet_archive;
mod itch;
mod kenney;
mod kiwix;
pub mod lenguas;
mod librivox;
mod licencias;
mod linuxtracker;
mod modrinth;
mod mutopia;
mod nasa;
mod openaire;
mod openalex;
pub mod openlibrary;
mod paginas;
mod peertube;
mod peppercarrot;
mod plataforma;
pub mod polyhaven;
mod recuento;
pub(crate) mod rss;
pub mod sistemas;
mod smithsonian;
pub mod tiendas;
mod wikimediacommons;
mod wikisource;
mod worldbank;
mod zenodo;

pub use bibliotecas::parse_met_detalle as detalle_met;
pub use comunes::fecha;
pub(crate) use comunes::{contiene_todos, resultado};
pub use nasa::{imagen_de_coleccion, url_coleccion, url_coleccion_de_imagen, video_de_coleccion};
pub use paginas::siguiente;
pub use peertube::{EnlacePeerTube, enlaces_de_ficha, url_ficha};
pub use plataforma::publicacion;
pub use recuento::{Recuento, contar};

use std::time::Duration;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::juego::Juego;
use crate::magnet::encode_component;
use crate::net::snapshot::TTL_FEED_COMPLETO;
use crate::source::SourceKind;

/// Tiempo durante el que se reutiliza un catálogo que se publica a diario.
const TTL_CATALOGO: Duration = Duration::from_secs(24 * 60 * 60);

/// Tiempo durante el que se reutiliza en local un feed completo (`Academic Torrents`).
pub fn ttl_feed(kind: SourceKind) -> Option<Duration> {
    match kind {
        SourceKind::ItchIo => Some(TTL_FEED_COMPLETO),
        // El catálogo entero, que se rehace una vez al día.
        SourceKind::AcademicTorrents
        | SourceKind::FossTorrents
        | SourceKind::Sistemas
        | SourceKind::PolyHaven
        | SourceKind::Incompetech
        | SourceKind::GoogleFonts
        | SourceKind::Geofabrik
        | SourceKind::Kiwix => Some(TTL_CATALOGO),
        _ => None,
    }
}

/// Hosts base por orden de preferencia; `None` si la fuente no tiene adaptador aquí.
pub fn bases(kind: SourceKind) -> Option<&'static [&'static str]> {
    match kind {
        SourceKind::InternetArchive => Some(&["https://archive.org"]),
        SourceKind::AcademicTorrents => Some(&["https://academictorrents.com"]),
        SourceKind::Gutenberg => Some(&["https://www.gutenberg.org"]),
        SourceKind::LibriVox => Some(&["https://archive.org"]),
        SourceKind::OpenLibrary => Some(&["https://openlibrary.org"]),
        SourceKind::FreeProgrammingBooks => {
            Some(&["https://raw.githubusercontent.com/EbookFoundation/free-programming-books/main"])
        }
        SourceKind::FreeTechBooks => Some(&["https://freetechbooks.org"]),
        SourceKind::OpenStax => Some(&["https://openstax.org"]),
        SourceKind::WikimediaCommons => Some(&["https://commons.wikimedia.org"]),
        SourceKind::LinuxTracker => Some(&["https://linuxtracker.org"]),
        SourceKind::PeerTube => Some(&["https://sepiasearch.org"]),
        SourceKind::Wikisource => Some(lenguas::wikisource()),
        SourceKind::FossTorrents => Some(&["https://fosstorrents.com"]),
        SourceKind::Zenodo => Some(&["https://zenodo.org"]),
        SourceKind::DatosGob => Some(&["https://datos.gob.es"]),
        SourceKind::OpenAlex => Some(&["https://api.openalex.org"]),
        SourceKind::Nasa => Some(&["https://images-api.nasa.gov"]),
        SourceKind::GitHub => Some(&["https://api.github.com"]),
        SourceKind::GitLab => Some(&["https://gitlab.com"]),
        SourceKind::HuggingFace => Some(&["https://huggingface.co"]),
        SourceKind::Kiwix => Some(&["https://opds.library.kiwix.org"]),
        SourceKind::Homebrew => Some(&["https://formulae.brew.sh"]),
        SourceKind::HomebrewCasks => Some(&["https://formulae.brew.sh"]),
        SourceKind::Civitai => Some(&["https://civitai.com"]),
        SourceKind::WorldBank => Some(&["https://api.worldbank.org"]),
        SourceKind::PepperCarrot => Some(&["https://www.peppercarrot.com"]),
        SourceKind::ItchIo => Some(&["https://itch.io"]),
        SourceKind::OpenGameArt => Some(&["https://opengameart.org"]),
        SourceKind::LoopLoop => Some(&["https://api.looploop.dev"]),
        SourceKind::AmbientCg => Some(&["https://ambientcg.com"]),
        SourceKind::PolyHaven => Some(&["https://api.polyhaven.com"]),
        SourceKind::Smithsonian => Some(&["https://3d-api.si.edu"]),
        SourceKind::Modrinth => Some(&["https://api.modrinth.com"]),
        SourceKind::OpenAire => Some(&["https://api.openaire.eu"]),
        SourceKind::Mutopia => Some(&["https://www.mutopiaproject.org"]),
        SourceKind::Kenney => Some(&["https://kenney.nl"]),
        SourceKind::HomebrewHub => Some(&["https://hh3.gbdev.io"]),
        SourceKind::MsxDev => Some(&["https://www.msxdev.org"]),
        SourceKind::Gallica => Some(&["https://openapi.bnf.fr"]),
        SourceKind::EuropePmc => Some(&["https://www.ebi.ac.uk"]),
        SourceKind::Met => Some(&["https://collectionapi.metmuseum.org"]),
        SourceKind::Imslp => Some(&["https://imslp.org"]),
        SourceKind::MitOcw => Some(&["https://api.learn.mit.edu"]),
        SourceKind::Incompetech => Some(&["https://incompetech.com"]),
        SourceKind::GoogleFonts => Some(&["https://fonts.google.com"]),
        SourceKind::Openclipart => Some(&["https://openclipart.org"]),
        SourceKind::Geofabrik => Some(&["https://download.geofabrik.de"]),
        // `Sistemas` y `Tiendas` son varios servidores distintos, no respaldos: ver [`sistemas`] y
        // [`tiendas`].
        _ => None,
    }
}

/// ¿Tiene sentido consultar esta fuente para la categoría pedida? (`None` = todas).
pub fn cubre(kind: SourceKind, categoria: Option<Category>) -> bool {
    match kind {
        SourceKind::InternetArchive => matches!(
            categoria,
            None | Some(
                Category::Movies
                    | Category::Music
                    | Category::Libros
                    | Category::Programas
                    | Category::Games
                    | Category::Otros
            )
        ),
        SourceKind::Gutenberg
        | SourceKind::OpenLibrary
        | SourceKind::FreeProgrammingBooks
        | SourceKind::FreeTechBooks
        | SourceKind::OpenStax => cubre_categoria(categoria, Category::Libros),
        SourceKind::OpenGameArt | SourceKind::LoopLoop | SourceKind::Kenney => {
            cubre_categoria(categoria, Category::Recursos)
        }
        SourceKind::LibriVox => {
            matches!(categoria, None | Some(Category::Libros | Category::Music))
        }
        SourceKind::WikimediaCommons => matches!(
            categoria,
            None | Some(Category::Movies | Category::Music | Category::Otros | Category::Recursos)
        ),
        // Las nuevas cubren solo las categorías con las que marcan lo que devuelven: la app
        // descarta lo que no sea de la pedida.
        SourceKind::PeerTube => cubre_categoria(categoria, Category::Movies),
        SourceKind::Nasa => matches!(
            categoria,
            None | Some(Category::Movies | Category::Recursos)
        ),
        SourceKind::Wikisource | SourceKind::Kiwix => cubre_categoria(categoria, Category::Libros),
        SourceKind::FossTorrents => matches!(
            categoria,
            None | Some(Category::Programas | Category::Games)
        ),
        SourceKind::Zenodo | SourceKind::DatosGob => cubre_categoria(categoria, Category::Otros),
        // Solo al pedir «Otros»: en una búsqueda general cuela artículos entre lo que se busca, y
        // sin clave admite cien consultas al día.
        SourceKind::OpenAlex => categoria == Some(Category::Otros),
        // Como OpenAlex: en una búsqueda general cuela tesis entre lo que se busca.
        SourceKind::OpenAire => categoria == Some(Category::Otros),
        // El material para crear solo al pedirlo: un nombre de textura o de obra casa con cualquier cosa.
        SourceKind::AmbientCg
        | SourceKind::PolyHaven
        | SourceKind::Smithsonian
        | SourceKind::Modrinth
        | SourceKind::Mutopia => categoria == Some(Category::Recursos),
        // Sus aplicaciones son para Android: no se mezclan con nada más.
        SourceKind::Fdroid | SourceKind::IzzyOnDroid => categoria == Some(Category::Android),
        SourceKind::Gallica => matches!(
            categoria,
            None | Some(Category::Libros | Category::Music | Category::Movies | Category::Otros)
        ),
        SourceKind::EuropePmc => categoria == Some(Category::Otros),
        SourceKind::Met
        | SourceKind::Imslp
        | SourceKind::GoogleFonts
        | SourceKind::Openclipart
        | SourceKind::Geofabrik => categoria == Some(Category::Recursos),
        // Un curso y una música de fondo, solo a quien pide libros o música: en todo lo demás serían ruido.
        SourceKind::MitOcw => categoria == Some(Category::Libros),
        SourceKind::Incompetech => categoria == Some(Category::Music),
        // Solo al pedir programas o juegos: en todo lo demás serían ruido.
        // De Android, lo que su autor publica ya hecho.
        SourceKind::GitHub if categoria == Some(Category::Android) => true,
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Homebrew => {
            matches!(categoria, Some(Category::Programas | Category::Games))
        }
        SourceKind::HomebrewCasks => categoria == Some(Category::Programas),
        SourceKind::ItchIo | SourceKind::Tiendas => categoria == Some(Category::Games),
        SourceKind::HomebrewHub | SourceKind::MsxDev | SourceKind::Mame | SourceKind::Aventuras => {
            categoria == Some(Category::Games)
        }
        // Solo al pedir modelos: en una búsqueda general llenaría la lista de repositorios.
        SourceKind::HuggingFace => categoria == Some(Category::Modelos),
        SourceKind::Sistemas => cubre_categoria(categoria, Category::Programas),
        SourceKind::LinuxTracker => {
            matches!(
                categoria,
                None | Some(Category::Programas | Category::Otros)
            )
        }
        SourceKind::AcademicTorrents => {
            matches!(categoria, None | Some(Category::Modelos | Category::Otros))
        }
        // Otros tipos.
        SourceKind::Civitai => cubre_categoria(categoria, Category::Modelos),
        SourceKind::PepperCarrot => cubre_categoria(categoria, Category::Libros),
        SourceKind::WorldBank => cubre_categoria(categoria, Category::Otros),
        _ => false,
    }
}

fn cubre_categoria(categoria: Option<Category>, propia: Category) -> bool {
    categoria.is_none() || categoria == Some(propia)
}

/// Rutas (path + query, empiezan por '/') que hay que pedir para una consulta.
/// Sin adaptador, sin rutas.
pub fn rutas(kind: SourceKind, texto: &str, categoria: Option<Category>) -> Vec<String> {
    let q = encode_component(texto);
    match kind {
        SourceKind::InternetArchive => {
            vec![internet_archive::ruta_busqueda(texto, categoria)]
        }
        SourceKind::Gutenberg => vec![gutenberg::ruta_busqueda(texto)],
        SourceKind::LibriVox => vec![librivox::ruta_busqueda(texto)],
        SourceKind::OpenLibrary => vec![openlibrary::ruta_busqueda(texto)],
        SourceKind::FreeProgrammingBooks => {
            vec!["/books/free-programming-books-langs.md".to_owned()]
        }
        SourceKind::FreeTechBooks => vec![format!("/?s={}", encode_component(texto.trim()))],
        SourceKind::OpenStax => vec!["/apps/cms/api/v2/pages/30/".to_owned()],
        SourceKind::WikimediaCommons => {
            vec![wikimediacommons::ruta_busqueda(texto, categoria)]
        }
        SourceKind::LinuxTracker => vec![format!("/torrents/?q={q}")],
        SourceKind::Kiwix => vec![kiwix::RUTA_CATALOGO.to_owned()],
        SourceKind::PeerTube => vec![peertube::ruta_busqueda(texto)],
        SourceKind::Wikisource => vec![wikisource::ruta_busqueda(texto)],
        SourceKind::FossTorrents => vec!["/feed/torrents.xml".to_owned()],
        SourceKind::Zenodo => vec![zenodo::ruta_busqueda(texto)],
        SourceKind::DatosGob => vec![datos_gob::ruta_busqueda(texto)],
        SourceKind::OpenAlex => vec![openalex::ruta_busqueda(texto)],
        SourceKind::Nasa => vec![nasa::ruta_busqueda(texto, categoria)],
        SourceKind::AcademicTorrents => vec!["/database.xml".to_owned()],
        // Otros tipos.
        SourceKind::Civitai => vec![format!(
            "/api/v1/models?query={q}&limit=50&nsfw={}",
            civitai_entero(texto, categoria)
        )],
        SourceKind::WorldBank => worldbank::rutas(),
        SourceKind::PepperCarrot => vec!["/0_sources/episodes.json".to_owned()],
        SourceKind::ItchIo => itch::rutas(texto),
        SourceKind::OpenGameArt => {
            vec![format!(
                "/art-search?keys={}",
                encode_component(texto.trim())
            )]
        }
        SourceKind::LoopLoop => vec![format!(
            "/api/asset-packs?q={}&limit=50",
            encode_component(texto.trim())
        )],
        SourceKind::AmbientCg => vec![ambientcg::ruta_busqueda(texto)],
        SourceKind::PolyHaven => vec![polyhaven::RUTA.to_owned()],
        SourceKind::Smithsonian => vec![smithsonian::ruta_busqueda(texto)],
        SourceKind::Modrinth => vec![modrinth::ruta_busqueda(texto)],
        SourceKind::OpenAire => vec![openaire::ruta_busqueda(texto)],
        SourceKind::Mutopia => vec![mutopia::ruta_busqueda(texto)],
        SourceKind::Gallica => vec![bibliotecas::ruta_gallica(texto)],
        SourceKind::EuropePmc => vec![bibliotecas::ruta_europe_pmc(texto)],
        SourceKind::Met => vec![bibliotecas::ruta_met(texto)],
        SourceKind::Imslp => vec![abiertas::ruta_imslp(texto)],
        SourceKind::MitOcw => vec![abiertas::ruta_mit(texto)],
        SourceKind::Incompetech => vec![abiertas::RUTA_INCOMPETECH.to_owned()],
        SourceKind::GoogleFonts => vec![abiertas::RUTA_GOOGLE_FONTS.to_owned()],
        SourceKind::Openclipart => vec![abiertas::ruta_openclipart(texto)],
        SourceKind::Geofabrik => vec![abiertas::RUTA_GEOFABRIK.to_owned()],
        SourceKind::Kenney => vec![format!("/assets?search={q}")],
        _ => vec![],
    }
}

/// Lo que hay que pedir a esa fuente por un tema, dicho de una o de varias maneras: «cuentos infantiles», «children's stories».
/// Son tandas: a la siguiente solo se llega si la anterior no da nada. Ninguna si esa fuente no sabe de temas; entonces se le
/// pregunta con esas mismas palabras, como siempre.
#[must_use]
pub fn rutas_de_tema(
    kind: SourceKind,
    maneras: &[String],
    categoria: Option<Category>,
) -> Vec<Vec<String>> {
    let pedido = crate::temas::leer(maneras);
    if pedido.tema.is_none() && pedido.enteras.is_empty() {
        return Vec::new();
    }
    match kind {
        SourceKind::Gutenberg => {
            let suya = gutenberg::ruta_de_tema(maneras);
            let en_todos = lenguas::sin_exigir(kind, &suya);
            [Some(suya), en_todos]
                .into_iter()
                .flatten()
                .map(|r| vec![r])
                .collect()
        }
        SourceKind::LibriVox => librivox::rutas_de_tema(&pedido),
        SourceKind::InternetArchive => {
            internet_archive::rutas_de_tema(&pedido, categoria).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// La misma pregunta sin exigir un idioma, en las fuentes a las que se les exige.
pub fn en_cualquier_idioma(kind: SourceKind, ruta: &str) -> Option<String> {
    lenguas::sin_exigir(kind, ruta)
}

/// ¿Dice esta fuente en qué idioma está cada cosa? Entonces manda lo que diga, y del título no se saca.
#[must_use]
pub fn dice_su_idioma(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Gutenberg | SourceKind::OpenLibrary | SourceKind::LibriVox
    )
}

/// ¿Se le pregunta a esta fuente en todos los idiomas en cuanto no tiene nada en el suyo? En español no: ahí se espera a saber
/// si lo que ha llegado sirve.
#[must_use]
pub fn sigue_en_todos(kind: SourceKind) -> bool {
    dice_su_idioma(kind) && !lenguas::en_espanol()
}

/// ¿Es este 404 su manera de decir que no tiene nada con esas palabras?
pub fn es_no_tener_nada(kind: SourceKind, estado: u16, cuerpo: &str) -> bool {
    let _ = (kind, estado, cuerpo);
    false
}

/// Lo que hay que mandar con la consulta, en las fuentes que preguntan con un `POST`.
pub fn cuerpo(kind: SourceKind, texto: &str) -> Option<String> {
    let _ = (kind, texto);
    None
}

/// Lo mismo que [`parsear`] al buscar juegos, con la ficha de cada uno. `None` si esa fuente no sabe nada
/// de juegos y hay que leerla como siempre.
pub fn parsear_juegos(
    kind: SourceKind,
    cuerpo: &str,
    texto: &str,
) -> Option<Result<Vec<(SearchHit, Juego)>, String>> {
    match kind {
        SourceKind::InternetArchive => Some(internet_archive::parse_juegos(cuerpo)),
        SourceKind::HomebrewHub => Some(bibliotecas::parse_homebrew_hub(cuerpo, texto)),
        SourceKind::MsxDev => Some(bibliotecas::parse_msxdev(cuerpo, texto)),
        SourceKind::Mame => Some(bibliotecas::parse_mame(texto)),
        SourceKind::Aventuras => {
            let la_trae_otra = |_: &str| false;
            Some(Ok(aventuras::buscar(texto, la_trae_otra)))
        }
        SourceKind::ItchIo => Some(itch::parse(cuerpo, texto)),
        SourceKind::FossTorrents => Some(fosstorrents::parse_juegos(cuerpo, texto)),
        _ => None,
    }
}

/// ¿Se pide a Civitai también lo que marca para adultos? A él solo se le pregunta con la cuenta de la persona, así que sí,
/// siempre que se busquen modelos o se pida lo de adultos con sus palabras. Al buscar en «Todo», no: la lista de otra cosa no
/// se llena de esto. Y lo escrito tiene que valer también ahí, donde el filtro de menores es más estricto.
#[must_use]
pub fn civitai_entero(texto: &str, categoria: Option<Category>) -> bool {
    (categoria == Some(Category::Modelos) || crate::rank::pide_adultos(texto))
        && !crate::rank::consulta_vetada(texto, Some(Category::Adult))
}

/// Convierte el cuerpo en resultados. Función pura, sin red.
pub fn parsear(kind: SourceKind, cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    match kind {
        SourceKind::InternetArchive => internet_archive::parse(cuerpo),
        SourceKind::Gutenberg => gutenberg::parse(cuerpo),
        SourceKind::LibriVox => librivox::parse(cuerpo),
        SourceKind::OpenLibrary => openlibrary::parse(cuerpo),
        SourceKind::FreeProgrammingBooks => catalogos::free_programming_books(cuerpo, texto),
        SourceKind::FreeTechBooks => catalogos::free_tech_books(cuerpo, texto),
        SourceKind::OpenStax => catalogos::openstax(cuerpo, texto),
        SourceKind::WikimediaCommons => wikimediacommons::parse(cuerpo),
        SourceKind::LinuxTracker => linuxtracker::parse(cuerpo),
        SourceKind::PeerTube => peertube::parse(cuerpo),
        SourceKind::Wikisource => wikisource::parse(cuerpo, lenguas::wikisource()[0]),
        SourceKind::Kiwix => kiwix::parse(cuerpo, texto),
        SourceKind::FossTorrents => fosstorrents::parse(cuerpo, texto),
        SourceKind::Zenodo => zenodo::parse(cuerpo),
        SourceKind::DatosGob => datos_gob::parse(cuerpo),
        SourceKind::OpenAlex => openalex::parse(cuerpo),
        SourceKind::Nasa => nasa::parse(cuerpo),
        SourceKind::AcademicTorrents => academictorrents::parse(cuerpo, texto),
        SourceKind::Civitai => civitai::parse(cuerpo),
        SourceKind::WorldBank => worldbank::parse(cuerpo, texto),
        SourceKind::PepperCarrot => peppercarrot::parse(cuerpo, texto),
        SourceKind::OpenGameArt => catalogos::opengameart(cuerpo, texto),
        SourceKind::LoopLoop => catalogos::looploop(cuerpo, texto),
        SourceKind::AmbientCg => ambientcg::parse(cuerpo),
        SourceKind::PolyHaven => polyhaven::parse(cuerpo, texto),
        SourceKind::Smithsonian => smithsonian::parse(cuerpo),
        SourceKind::Modrinth => modrinth::parse(cuerpo),
        SourceKind::OpenAire => openaire::parse(cuerpo),
        SourceKind::Mutopia => mutopia::parse(cuerpo),
        SourceKind::Gallica => bibliotecas::parse_gallica(cuerpo),
        SourceKind::EuropePmc => bibliotecas::parse_europe_pmc(cuerpo),
        SourceKind::Met => bibliotecas::parse_met(cuerpo),
        SourceKind::Imslp => abiertas::imslp(cuerpo),
        SourceKind::MitOcw => abiertas::mit(cuerpo),
        SourceKind::Incompetech => abiertas::incompetech(cuerpo, texto),
        SourceKind::GoogleFonts => abiertas::google_fonts(cuerpo, texto),
        SourceKind::Openclipart => abiertas::openclipart(cuerpo),
        SourceKind::Geofabrik => abiertas::geofabrik(cuerpo, texto),
        SourceKind::Kenney => kenney::parse(cuerpo, texto),
        _ => Err(format!("{}: sin adaptador", kind.label())),
    }
}

/// Busca en los catálogos ES y EN del Banco Mundial y devuelve fichas con el nombre español.
pub fn parsear_worldbank_bilingue(
    cuerpo_es: &str,
    cuerpo_en: &str,
    texto: &str,
) -> Result<Vec<SearchHit>, String> {
    worldbank::parse_bilingue(cuerpo_es, cuerpo_en, texto)
}

#[cfg(test)]
mod pruebas_de_temas {
    use super::*;
    use crate::magnet::decode_component;

    fn pide(kind: SourceKind, manera: &str, categoria: Category) -> Vec<Vec<String>> {
        let tandas = rutas_de_tema(kind, &[manera.to_owned()], Some(categoria));
        let llana = |t: Vec<String>| t.iter().map(|r| decode_component(r)).collect();
        tandas.into_iter().map(llana).collect()
    }

    #[tokio::test]
    async fn un_tema_se_pide_por_materia_y_en_el_idioma_de_la_persona() {
        lenguas::en_la_que_pide(Some("es".to_owned()), async {
            for kind in [
                SourceKind::Gutenberg,
                SourceKind::LibriVox,
                SourceKind::InternetArchive,
            ] {
                let tandas = pide(kind, "cuentos infantiles", Category::Libros);
                assert_eq!(
                    tandas.len(),
                    2,
                    "{kind:?}: en el suyo y, si no hay, en todos"
                );
                let suyo = |r: &str| r.contains("language:(spa") || r.contains("idioma=es");
                assert!(suyo(&tandas[0][0]) && !suyo(&tandas[1][0]), "{kind:?}");
            }
            let cocina = pide(SourceKind::InternetArchive, "cocina", Category::Libros);
            assert!(cocina[0][0].contains("subject:(\"cocina\" OR \"recetas\""));
            assert!(
                cocina[0][0].contains("1930-12-31"),
                "solo lo que ya es de todos"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn lo_que_dice_de_mas_va_delante() {
        lenguas::en_la_que_pide(Some("es".to_owned()), async {
            let tandas = pide(
                SourceKind::InternetArchive,
                "cocina mexicana",
                Category::Libros,
            );
            let [entera, tema] = &tandas[0][..] else {
                panic!("son dos preguntas");
            };
            assert!(entera.contains("title:mexicana") && !tema.contains("mexicana"));
            // Lo que no se conoce se pide con sus palabras.
            let tandas = pide(SourceKind::LibriVox, "apicultura", Category::Libros);
            assert!(tandas[0].len() == 1 && tandas[0][0].contains("subject:apicultura"));
        })
        .await;
    }
}

//! Catálogo de fuentes de contenido soportadas por Undaload.

/// Fuente de catálogo de contenido.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// `openface.co` — API de repos, torznab y catálogo snapshot (modelos de IA).
    Openface,
    /// Indexador Torznab configurable (Jackett/Prowlarr o feed de un daemon BoltTorrent).
    Torznab,
    /// `archive.org` — Internet Archive (dominio público, música en directo y software).
    InternetArchive,
    /// `academictorrents.com` — RSS de Academic Torrents (datasets y modelos).
    AcademicTorrents,
    /// Red eD2k y Kad, a través de aMule.
    Ed2k,
    /// `www.gutenberg.org` — catálogo del Proyecto Gutenberg (libros de dominio público), que se busca en el Mac.
    Gutenberg,
    /// `archive.org` (colección `librivoxaudio`) — audiolibros de dominio público en español.
    LibriVox,
    /// `openlibrary.org` — catálogo abierto de Open Library con enlace a Internet Archive.
    OpenLibrary,
    /// Catálogo Markdown de libros y cursos gratuitos del repositorio Free Programming Books.
    FreeProgrammingBooks,
    /// `freetechbooks.org` — libros de informática y programación.
    FreeTechBooks,
    /// `openstax.org` — libros universitarios gratuitos con licencia abierta.
    OpenStax,
    /// `commons.wikimedia.org` — vídeos libres de Wikimedia Commons (descarga directa HTTPS).
    WikimediaCommons,
    /// `linuxtracker.org` — torrents de distribuciones Linux y software libre.
    LinuxTracker,
    /// `api.github.com` — proyectos de código abierto.
    GitHub,
    /// `gitlab.com` — proyectos de código abierto.
    GitLab,
    /// `sepiasearch.org` — vídeos de las instancias de `PeerTube`.
    PeerTube,
    /// `wikisource.org` — libros, en la web del idioma que toque.
    Wikisource,
    /// `fosstorrents.com` — torrents de software y juegos libres.
    FossTorrents,
    /// `zenodo.org` — conjuntos de datos en abierto.
    Zenodo,
    /// `datos.gob.es` — catálogo de datos públicos de España.
    DatosGob,
    /// `api.openalex.org` — trabajos académicos en acceso abierto.
    OpenAlex,
    /// `images-api.nasa.gov` — vídeos de la NASA.
    Nasa,
    /// `huggingface.co` — modelos de IA con licencia abierta.
    HuggingFace,
    /// `formulae.brew.sh` — programas libres para Mac con su instalador oficial.
    Homebrew,
    /// Torrents oficiales de distribuciones Linux.
    Sistemas,
    /// `opds.library.kiwix.org` — enciclopedias y manuales libres para leer sin conexión.
    Kiwix,
    /// `civitai.com` — modelos de IA con descarga directa.
    Civitai,
    /// `api.worldbank.org` — indicadores del Banco Mundial (datos).
    WorldBank,
    /// `www.peppercarrot.com` — Pepper&Carrot (cómics libres en español).
    PepperCarrot,
    /// `itch.io` — juegos gratuitos para Mac, por su RSS; se abre la ficha del autor.
    ItchIo,
    /// `opengameart.org` — recursos artísticos mediante su vista de búsqueda permitida.
    OpenGameArt,
    /// `api.looploop.dev` — catálogo de paquetes de recursos con origen y licencia declarados.
    LoopLoop,
    /// Regalos vigentes de las tiendas de juegos.
    Tiendas,
    /// `ambientcg.com` — texturas, materiales, HDRI y modelos CC0.
    AmbientCg,
    /// `polyhaven.com` — HDRI, texturas y modelos CC0.
    PolyHaven,
    /// `3d-api.si.edu` — escaneos 3D de las colecciones del Smithsonian.
    Smithsonian,
    /// `f-droid.org` — aplicaciones libres para Android, con su índice firmado.
    Fdroid,
    /// `apt.izzysoft.de` — el repositorio `IzzyOnDroid`, con su índice firmado.
    IzzyOnDroid,
    /// `modrinth.com` — mods y paquetes; se abre su página.
    Modrinth,
    /// `api.openaire.eu` — tesis y artículos en abierto.
    OpenAire,
    /// `mutopiaproject.org` — partituras libres en PDF y MIDI.
    Mutopia,
    /// `kenney.nl` — paquetes de recursos CC0 (HTML `/assets?search=`).
    Kenney,
    /// Catálogo completo de aplicaciones de macOS en Homebrew Casks.
    HomebrewCasks,
    /// Juegos homebrew publicados por sus autores para consolas retro.
    HomebrewHub,
    /// Juegos de MSX publicados por sus autores.
    MsxDev,
    /// Juegos autorizados que MAME ofrece desde su web.
    Mame,
    /// Aventuras gráficas que sus dueños dejan repartir: la lista va dentro de la app.
    Aventuras,
    /// Biblioteca digital de la BnF con búsqueda SRU.
    Gallica,
    /// Artículos biomédicos de Europe PMC en acceso abierto.
    EuropePmc,
    /// Colección pública del Metropolitan Museum of Art.
    Met,
    /// `imslp.org` — partituras de dominio público o con permiso; se abre la obra.
    Imslp,
    /// `ocw.mit.edu` — cursos del MIT, por la API de `learn.mit.edu`; se abre el curso.
    MitOcw,
    /// `incompetech.com` — música de Kevin MacLeod.
    Incompetech,
    /// `fonts.google.com` — tipografías libres.
    GoogleFonts,
    /// `openclipart.org` — dibujos vectoriales CC0.
    Openclipart,
    /// `download.geofabrik.de` — mapas de `OpenStreetMap` por países y regiones.
    Geofabrik,
    /// Las webs que ha añadido la persona ([`crate::propio`]).
    Propio,
}

impl SourceKind {
    #[doc(hidden)]
    pub const DE_MUESTRA: Self = Self::Torznab;
    #[doc(hidden)]
    pub const OTRA_DE_MUESTRA: Self = Self::LinuxTracker;
    #[doc(hidden)]
    pub const TERCERA_DE_MUESTRA: Self = Self::AcademicTorrents;
    #[doc(hidden)]
    pub const DE_MUESTRA_CON_SERIES: Self = Self::Torznab;
    #[doc(hidden)]
    pub const DE_MUESTRA_CON_AVISOS: Self = Self::Torznab;
    #[doc(hidden)]
    pub const DE_MUESTRA_CON_ANIME: Self = Self::Torznab;
    #[doc(hidden)]
    pub const DE_MUESTRA_CERRADA: Self = Self::FossTorrents;
    #[doc(hidden)]
    pub const DE_MUESTRA_DE_JUEGOS: Self = Self::GitLab;
    /// Todas las fuentes en el orden en que se consultan por defecto.
    pub const ALL: [Self; 57] = [
        Self::Openface,
        Self::Torznab,
        Self::InternetArchive,
        Self::AcademicTorrents,
        Self::Ed2k,
        Self::Gutenberg,
        Self::LibriVox,
        Self::OpenLibrary,
        Self::FreeProgrammingBooks,
        Self::FreeTechBooks,
        Self::OpenStax,
        Self::WikimediaCommons,
        Self::LinuxTracker,
        Self::GitHub,
        Self::GitLab,
        Self::PeerTube,
        Self::Wikisource,
        Self::FossTorrents,
        Self::Zenodo,
        Self::DatosGob,
        Self::OpenAlex,
        Self::Nasa,
        Self::HuggingFace,
        Self::Homebrew,
        Self::Sistemas,
        Self::Kiwix,
        Self::Civitai,
        Self::WorldBank,
        Self::PepperCarrot,
        Self::ItchIo,
        Self::OpenGameArt,
        Self::LoopLoop,
        Self::Tiendas,
        Self::AmbientCg,
        Self::PolyHaven,
        Self::Smithsonian,
        Self::Fdroid,
        Self::IzzyOnDroid,
        Self::Modrinth,
        Self::OpenAire,
        Self::Mutopia,
        Self::HomebrewCasks,
        Self::HomebrewHub,
        Self::MsxDev,
        Self::Mame,
        Self::Aventuras,
        Self::Gallica,
        Self::EuropePmc,
        Self::Met,
        Self::Imslp,
        Self::MitOcw,
        Self::Incompetech,
        Self::GoogleFonts,
        Self::Openclipart,
        Self::Geofabrik,
        Self::Propio,
        Self::Kenney,
    ];

    /// Identificador estable (claves de caché, fixtures y salud).
    pub fn id(&self) -> &'static str {
        match self {
            Self::Openface => "openface",
            Self::Torznab => "torznab",
            Self::InternetArchive => "internetarchive",
            Self::AcademicTorrents => "academictorrents",
            Self::Ed2k => "ed2k",
            Self::Gutenberg => "gutenberg",
            Self::LibriVox => "librivox",
            Self::OpenLibrary => "openlibrary",
            Self::FreeProgrammingBooks => "free-programming-books",
            Self::FreeTechBooks => "freetechbooks",
            Self::OpenStax => "openstax",
            Self::WikimediaCommons => "wikimediacommons",
            Self::LinuxTracker => "linuxtracker",
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::PeerTube => "peertube",
            Self::Wikisource => "wikisource",
            Self::FossTorrents => "fosstorrents",
            Self::Zenodo => "zenodo",
            Self::DatosGob => "datosgob",
            Self::OpenAlex => "openalex",
            Self::Nasa => "nasa",
            Self::HuggingFace => "huggingface",
            Self::Homebrew => "homebrew",
            Self::Sistemas => "sistemas",
            Self::Kiwix => "kiwix",
            Self::Civitai => "civitai",
            Self::WorldBank => "worldbank",
            Self::PepperCarrot => "peppercarrot",
            Self::ItchIo => "itchio",
            Self::OpenGameArt => "opengameart",
            Self::LoopLoop => "looploop",
            Self::Tiendas => "tiendas",
            Self::AmbientCg => "ambientcg",
            Self::PolyHaven => "polyhaven",
            Self::Smithsonian => "smithsonian",
            Self::Fdroid => "fdroid",
            Self::IzzyOnDroid => "izzyondroid",
            Self::Modrinth => "modrinth",
            Self::OpenAire => "openaire",
            Self::Mutopia => "mutopia",
            Self::Kenney => "kenney",
            Self::HomebrewCasks => "homebrew-casks",
            Self::HomebrewHub => "homebrew-hub",
            Self::MsxDev => "msxdev",
            Self::Mame => "mame",
            Self::Aventuras => "aventuras",
            Self::Gallica => "gallica",
            Self::EuropePmc => "europe-pmc",
            Self::Met => "met",
            Self::Imslp => "imslp",
            Self::MitOcw => "mit-ocw",
            Self::Incompetech => "incompetech",
            Self::GoogleFonts => "google-fonts",
            Self::Openclipart => "openclipart",
            Self::Geofabrik => "geofabrik",
            Self::Propio => "propio",
        }
    }

    /// Su nombre a secas: el largo dice detrás de un punto qué hay en ella, y en una lista estrecha se cortaba ahí.
    #[must_use]
    pub fn nombre(&self) -> &'static str {
        let largo = self.label();
        largo.split_once(" · ").map_or(largo, |(nombre, _)| nombre)
    }

    /// Nombre legible para UI y logs.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Openface => "OpenFace",
            Self::Torznab => "Torznab",
            Self::InternetArchive => "Internet Archive",
            Self::AcademicTorrents => "Academic Torrents",
            Self::Ed2k => "eD2k y Kad",
            Self::Gutenberg => "Proyecto Gutenberg",
            Self::LibriVox => "LibriVox",
            Self::OpenLibrary => "Open Library",
            Self::FreeProgrammingBooks => "Free Programming Books",
            Self::FreeTechBooks => "FreeTechBooks",
            Self::OpenStax => "OpenStax",
            Self::WikimediaCommons => "Wikimedia Commons",
            Self::LinuxTracker => "LinuxTracker",
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::PeerTube => "PeerTube",
            Self::Wikisource => "Wikisource",
            Self::FossTorrents => "FOSS Torrents",
            Self::Zenodo => "Zenodo",
            Self::DatosGob => "datos.gob.es",
            Self::OpenAlex => "OpenAlex",
            Self::Nasa => "NASA",
            Self::HuggingFace => "Hugging Face",
            Self::Homebrew => "Homebrew",
            Self::Sistemas => "Sistemas",
            Self::Kiwix => "Kiwix",
            Self::Civitai => "Civitai",
            Self::WorldBank => "World Bank",
            Self::PepperCarrot => "Pepper&Carrot",
            Self::ItchIo => "itch.io",
            Self::OpenGameArt => "OpenGameArt",
            Self::LoopLoop => "LoopLoop",
            Self::Tiendas => "Regalos de tiendas",
            Self::AmbientCg => "ambientCG",
            Self::PolyHaven => "Poly Haven",
            Self::Smithsonian => "Smithsonian 3D",
            Self::Fdroid => "F-Droid",
            Self::IzzyOnDroid => "IzzyOnDroid",
            Self::Modrinth => "Modrinth",
            Self::OpenAire => "OpenAIRE",
            Self::Mutopia => "Mutopia",
            Self::Kenney => "Kenney",
            Self::HomebrewCasks => "Homebrew Casks · programas para Mac",
            Self::HomebrewHub => "Homebrew Hub · juegos GB, GBC, GBA y NES",
            Self::MsxDev => "MSXdev · juegos homebrew de MSX",
            Self::Mame => "MAME · juegos autorizados",
            Self::Aventuras => "Aventuras gratis",
            Self::Gallica => "Gallica · biblioteca digital francesa",
            Self::EuropePmc => "Europe PMC · artículos biomédicos abiertos",
            Self::Met => "The Met · arte de dominio público",
            Self::Imslp => "IMSLP · partituras",
            Self::MitOcw => "MIT OpenCourseWare",
            Self::Incompetech => "Incompetech · música de Kevin MacLeod",
            Self::GoogleFonts => "Google Fonts",
            Self::Openclipart => "Openclipart",
            Self::Geofabrik => "Geofabrik · mapas de OpenStreetMap",
            Self::Propio => "Webs tuyas",
        }
    }

    /// ¿Lo publica quien lo ofrece? No depende de que alguien lo esté compartiendo.
    #[must_use]
    pub fn lo_publica_su_autor(self) -> bool {
        matches!(
            self,
            Self::AmbientCg
                | Self::PolyHaven
                | Self::Smithsonian
                | Self::Fdroid
                | Self::IzzyOnDroid
                | Self::Modrinth
                | Self::OpenAire
                | Self::Mutopia
                | Self::HomebrewHub
                | Self::MsxDev
                | Self::MitOcw
                | Self::Incompetech
                | Self::GoogleFonts
                | Self::Openclipart
                | Self::Geofabrik
        )
    }

    /// ¿Es una web entera para adultos?
    #[must_use]
    pub fn es_de_adultos(self) -> bool {
        false
    }

    /// ¿Es una plataforma de vídeo o audio? Sus resultados son publicaciones, no archivos: se bajan
    /// con `yt-dlp` desde su página.
    #[must_use]
    pub fn es_plataforma(self) -> bool {
        false
    }

    /// Qué da cada una de estas fuentes, en qué idioma y con qué licencia. Sale en «Fuentes», en español: quien lo
    /// enseña lo traduce.
    pub fn ficha(self) -> Option<FichaFuente> {
        use SourceKind as S;
        let ficha = match self {
            S::FreeProgrammingBooks => FichaFuente {
                uso: "Libros y cursos gratuitos de programación, de una lista que cuidan sus lectores.",
                idioma: "Los cursos, en inglés y español; los libros no lo dicen.",
                licencia: "La que ponga cada libro en su página.",
            },
            S::FreeTechBooks => FichaFuente {
                uso: "Libros gratuitos de informática y programación, por título.",
                idioma: "No lo dice.",
                licencia: "La que ponga cada libro, si la pone.",
            },
            S::OpenStax => FichaFuente {
                uso: "Libros de texto universitarios.",
                idioma: "Inglés.",
                licencia: "Abierta. Cuál, en la página de cada libro.",
            },
            S::OpenGameArt => FichaFuente {
                uso: "Dibujos, música y sonidos para hacer juegos.",
                idioma: "No lo dice.",
                licencia: "En la página de cada uno: mírala antes de usarlo.",
            },
            S::LoopLoop => FichaFuente {
                uso: "Material para hacer juegos de varias webs, como Kenney, OpenGameArt o itch.io. Se dice de cuál viene cada uno.",
                idioma: "No siempre lo dice.",
                licencia: "La que ponga cada uno, si la pone.",
            },
            S::Imslp => FichaFuente {
                uso: "Partituras. Se abre la página de cada obra, donde están sus ediciones.",
                idioma: "El de cada edición.",
                licencia: "La de cada edición. El dominio público depende del país: mírala antes de usarla.",
            },
            S::MitOcw => FichaFuente {
                uso: "Cursos completos del MIT, con apuntes, ejercicios y vídeos. Se abre la página de cada uno.",
                idioma: "Inglés.",
                licencia: "CC BY-NC-SA 4.0, salvo lo que cada curso marque como de otros.",
            },
            S::Incompetech => FichaFuente {
                uso: "Música de Kevin MacLeod, por nombre, ánimo o instrumento.",
                idioma: "Sin letra. Las descripciones, en inglés.",
                licencia: "CC BY 4.0: hay que citar a Kevin MacLeod.",
            },
            S::GoogleFonts => FichaFuente {
                uso: "Tipografías, por nombre o estilo.",
                idioma: "Qué alfabetos trae cada una, en su página.",
                licencia: "Casi siempre SIL OFL; alguna, Apache o Ubuntu. Está en su página.",
            },
            S::Openclipart => FichaFuente {
                uso: "Dibujos vectoriales, en SVG.",
                idioma: "Los títulos, casi siempre en inglés.",
                licencia: "CC0: puedes usarlos para lo que quieras.",
            },
            S::Geofabrik => FichaFuente {
                uso: "Mapas de OpenStreetMap por países y regiones, en GeoPackage. De los más grandes se abre su página.",
                idioma: "Los nombres de las zonas, en inglés.",
                licencia: "ODbL 1.0: hay que citar a OpenStreetMap, y compartir igual las bases de datos que hagas con ellos.",
            },
            S::Kenney => FichaFuente {
                uso: "Busca paquetes CC0 de Kenney por nombre.",
                idioma: "No declarado de forma uniforme.",
                licencia: "CC0, según la página del paquete.",
            },
            S::Aventuras => FichaFuente {
                uso: "Aventuras gráficas de siempre, para jugar desde aquí. La lista va dentro de la app.",
                idioma: "En español las que lo tienen; las demás, en inglés.",
                licencia: "Sus dueños dejan repartirlas gratis. El permiso de cada una está en su ficha.",
            },
            _ => return None,
        };
        Some(ficha)
    }
}

/// Lo que conviene saber de una fuente antes de usar lo que da.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FichaFuente {
    pub uso: &'static str,
    pub idioma: &'static str,
    pub licencia: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Las decidió la persona, una a una. Una fuente nueva no llega a la copia pública sin pasar por aquí.
    #[test]
    fn las_que_van_en_la_publica_son_estas() {
        let van = SourceKind::ALL.into_iter();
        let mut van: Vec<&str> = van.map(|k| k.id()).collect();
        van.sort_unstable();
        assert_eq!(
            van,
            [
                "academictorrents",
                "ambientcg",
                "aventuras",
                "civitai",
                "datosgob",
                "ed2k",
                "europe-pmc",
                "fdroid",
                "fosstorrents",
                "free-programming-books",
                "freetechbooks",
                "gallica",
                "geofabrik",
                "github",
                "gitlab",
                "google-fonts",
                "gutenberg",
                "homebrew",
                "homebrew-casks",
                "homebrew-hub",
                "huggingface",
                "imslp",
                "incompetech",
                "internetarchive",
                "itchio",
                "izzyondroid",
                "kenney",
                "kiwix",
                "librivox",
                "linuxtracker",
                "looploop",
                "mame",
                "met",
                "mit-ocw",
                "modrinth",
                "msxdev",
                "mutopia",
                "nasa",
                "openaire",
                "openalex",
                "openclipart",
                "openface",
                "opengameart",
                "openlibrary",
                "openstax",
                "peertube",
                "peppercarrot",
                "polyhaven",
                "propio",
                "sistemas",
                "smithsonian",
                "tiendas",
                "torznab",
                "wikimediacommons",
                "wikisource",
                "worldbank",
                "zenodo"
            ]
        );
    }
}

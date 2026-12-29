//! Lo que se le dice al Finder que la app sabe abrir, sacado de `tabla.txt`: de ahí sale `scripts/tipos.plist`,
//! que se funde en el `Info.plist` al empaquetar, y de ahí se ofrece ser la app de cada familia.
//!
//! Se declara todo lo que tiene visor, reproductor o descompresor, como «alternativa»: sale en «Abrir con» y no
//! le quita nada a nadie. Lo que ejecuta algo no se declara nunca.

use std::path::Path;

use super::{Familia, TABLA, de_extension, lineas};
use crate::politica::TipoArchivo;

/// Los archivos que van juntos al preguntar quién los abre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Grupo {
    Video,
    Musica,
    Imagenes,
    Libros,
    Pdf,
    Oficina,
    Comprimidos,
    /// Los `.torrent` y las demás listas de qué bajar: no se ven, se añaden.
    Torrents,
    /// Texto, código y listas: se abren desde «Abrir con», y no se ofrece ser su app, porque se editan en otra.
    Texto,
}

impl Grupo {
    pub const TODOS: [Self; 9] = [
        Self::Video,
        Self::Musica,
        Self::Imagenes,
        Self::Libros,
        Self::Pdf,
        Self::Oficina,
        Self::Comprimidos,
        Self::Torrents,
        Self::Texto,
    ];

    /// Con qué se guarda.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Musica => "musica",
            Self::Imagenes => "imagenes",
            Self::Libros => "libros",
            Self::Pdf => "pdf",
            Self::Oficina => "oficina",
            Self::Comprimidos => "comprimidos",
            Self::Torrents => "torrents",
            Self::Texto => "texto",
        }
    }

    /// Para la persona, y para el Finder.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Video => t!("Vídeos"),
            Self::Musica => t!("Música y sonido"),
            Self::Imagenes => t!("Fotos e imágenes"),
            Self::Libros => t!("Libros y cómics"),
            Self::Pdf => "PDF",
            Self::Oficina => t!("Documentos de oficina"),
            Self::Comprimidos => t!("Comprimidos"),
            Self::Torrents => t!("Torrents y listas de descarga"),
            Self::Texto => t!("Texto y código"),
        }
    }

    /// ¿Se ofrece que los abra siempre la app?
    #[must_use]
    pub fn se_ofrece(self) -> bool {
        self != Self::Texto
    }
}

const DE_OFICINA: &[&str] = &[
    "rtf", "doc", "dot", "docx", "dotx", "odt", "ott", "fodt", "xls", "xlt", "xlsx", "xltx", "ods",
    "ots", "fods", "csv", "tsv", "ppt", "pps", "pot", "pptx", "ppsx", "potx", "odp", "otp", "fodp",
    "pages", "numbers", "key", "sxw", "stw", "sxc", "stc", "sxi", "sti", "odf", "odg", "otg",
    "fodg", "sxd", "std", "hwp", "hwpx", "wps", "wri", "vsdx", "vstx",
];

/// Lo que dice qué bajar. Abrirlo lleva a añadirlo, así que no hace falta que tenga visor.
const DE_BAJAR: &[&str] = &[
    "strm",
    "strmlnk",
    "torrent",
    "metalink",
    "meta4",
    "emulecollection",
];

/// La música que va escrita y que no puede ser otra cosa: `mod`, `it` o `ay` también son de otros programas.
const DE_MUSICA: &[&str] = &[
    "mid", "midi", "kar", "rmi", "xm", "s3m", "mptm", "spc", "nsf", "nsfe", "gbs", "vgm", "vgz",
    "sid", "psid", "sap", "hes", "kss", "psf", "minipsf", "psf1", "gsf", "minigsf", "2sf",
    "mini2sf", "ncsf", "minincsf", "ssf", "minissf", "sndh", "ahx", "hvl", "mmd0", "mmd1", "mmd2",
    "mmd3",
];

/// Se ven aquí al abrirlos desde la app, y no se ofrece ser la de siempre: ya tienen la suya. Quien pone Undaload
/// para los textos no espera quitarle las citas a Calendario ni los contactos a Contactos.
const DE_OTRAS: &[&str] = &[
    "eml", "emlx", "msg", "mbox", "vcf", "vcard", "ics", "ical", "ifb", "vcs", "mod", "it", "stm",
    "mtm", "okt", "okta", "669", "nst", "wow", "umx", "med", "dbm", "ptm", "ay", "ym", "smf",
    "fbx", "vrm", "pmx", "x3d", "wrl", "lwo", "vox", "blend", "blend1", "dwg", "stl", "3mf", "obj",
    "ply", "off", "dae", "usdz", "usd", "usda", "usdc", "abc", "glb", "gltf", "mtl", "dxf", "gpx",
    "kml", "kmz", "tcx", "fit", "ai", "idml", "mdb", "accdb", "shp", "dbf", "gpkg", "mbtiles",
    "sqlite", "sqlite3", "db", "db3",
];

/// De qué grupo es una extensión, sin su punto. Nada si la app no hace nada con ella o si abrirla ejecuta algo.
#[must_use]
pub fn grupo(extension: &str) -> Option<Grupo> {
    let extension = extension.to_ascii_lowercase();
    let suyo = de_extension(&extension)?;
    if TipoArchivo::de(Path::new(&format!("x.{extension}"))).alto_riesgo() {
        return None;
    }
    if DE_BAJAR.contains(&extension.as_str()) {
        return Some(Grupo::Torrents);
    }
    Some(match suyo.familia {
        Familia::Video => Grupo::Video,
        Familia::Musica => Grupo::Musica,
        Familia::Imagen => Grupo::Imagenes,
        Familia::Comic | Familia::Libro => Grupo::Libros,
        Familia::Comprimido => Grupo::Comprimidos,
        Familia::Documento => match extension.as_str() {
            // macOS ya no los abre: aquí salen como un PDF.
            "pdf" | "ps" | "eps" | "epsf" | "xps" | "oxps" => Grupo::Pdf,
            e if DE_OFICINA.contains(&e) => Grupo::Oficina,
            e if DE_MUSICA.contains(&e) => Grupo::Musica,
            e if DE_OTRAS.contains(&e) => return None,
            _ => Grupo::Texto,
        },
        Familia::Programa | Familia::Modelo | Familia::Otro => return None,
    })
}

/// Las extensiones de un grupo, en el orden de la tabla.
pub fn extensiones(de: Grupo) -> impl Iterator<Item = &'static str> {
    lineas(TABLA)
        .flat_map(|campos| {
            campos
                .first()
                .copied()
                .unwrap_or_default()
                .split_whitespace()
        })
        .filter(move |e| grupo(e) == Some(de))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::fmt::Write as _;
    use std::sync::LazyLock;

    use super::*;
    use crate::trozos::es_trozo;

    impl Grupo {
        /// Lo que son, para macOS, los suyos que él no conoce.
        fn es_para_macos(self) -> &'static [&'static str] {
            match self {
                Self::Video => &["public.movie"],
                Self::Musica => &["public.audio"],
                Self::Imagenes => &["public.image"],
                Self::Comprimidos => &["public.data", "public.archive"],
                Self::Torrents => &["public.data"],
                Self::Libros | Self::Pdf | Self::Oficina | Self::Texto => {
                    &["public.data", "public.content"]
                }
            }
        }
    }

    /// Los identificadores que macOS conoce sin ninguna app puesta, y los que ya tienen nombre de quien los hizo.
    struct Tipo {
        id: &'static str,
        /// macOS no lo trae: lo declara la app.
        importado: bool,
        /// Como lo llaman las webs.
        mime: Option<&'static str>,
    }

    static TIPOS: LazyLock<HashMap<&'static str, Tipo>> = LazyLock::new(|| {
        lineas(include_str!("tipos.txt"))
            .flat_map(|campos| {
                let id = campos[0];
                let importado = campos.get(2) == Some(&"importado");
                let mime = campos.get(3).copied().filter(|m| !m.is_empty());
                campos[1].split_whitespace().map(move |e| {
                    let tipo = Tipo {
                        id,
                        importado,
                        mime,
                    };
                    (e, tipo)
                })
            })
            .collect()
    });

    /// Cómo se identifica una extensión que macOS no conoce, y si hay que declararla. Los trozos (`.001`, `.r00`) no
    /// tienen nombre propio: los usa cualquiera para cualquier cosa.
    fn tipo(extension: &str) -> Option<(String, bool)> {
        if let Some(t) = TIPOS.get(extension) {
            return Some((t.id.to_owned(), t.importado));
        }
        let sirve = !es_trozo(Path::new(&format!("x.{extension}")))
            && extension.bytes().all(|b| b.is_ascii_alphanumeric())
            // De otra app de macOS: el informe de Información del Sistema.
            && extension != "spx";
        sirve.then(|| (format!("es.undaload.tipo.{extension}"), true))
    }

    fn escapar(texto: &str) -> String {
        texto
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn lista<'a>(sangria: &str, textos: impl IntoIterator<Item = &'a str>) -> String {
        let mut fuera = format!("{sangria}<array>\n");
        for t in textos {
            let _ = writeln!(fuera, "{sangria}\t<string>{}</string>", escapar(t));
        }
        let _ = writeln!(fuera, "{sangria}</array>");
        fuera
    }

    /// Los que hace la propia app: cómo acaban y qué son. macOS se los da a ella.
    const PROPIOS: [(&str, &str); 2] = [
        ("extension", "Extensión de Undaload"),
        ("tema", "Tema de Undaload"),
    ];

    fn documento(de: Grupo, clave: &str, cuales: &[String]) -> String {
        // Bajar es lo suyo; lo demás se ofrece sin quitárselo a nadie.
        let rango = if de == Grupo::Torrents {
            "Default"
        } else {
            "Alternate"
        };
        entrada(de.nombre(), rango, clave, cuales)
    }

    fn entrada(nombre: &str, rango: &str, clave: &str, cuales: &[String]) -> String {
        format!(
            "\t\t<dict>\n\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>{}</string>\n\
             \t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>Viewer</string>\n\
             \t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>{rango}</string>\n\
             \t\t\t<key>{clave}</key>\n{}\t\t</dict>\n",
            escapar(nombre),
            lista("\t\t\t", cuales.iter().map(String::as_str)),
        )
    }

    fn declarado(id: &str, que: &str, es: &[&str], suyas: &[&str], mime: &str) -> String {
        format!(
            "\t\t<dict>\n\t\t\t<key>UTTypeIdentifier</key>\n\t\t\t<string>{id}</string>\n\
             \t\t\t<key>UTTypeDescription</key>\n\t\t\t<string>{}</string>\n\
             \t\t\t<key>UTTypeConformsTo</key>\n{}\
             \t\t\t<key>UTTypeTagSpecification</key>\n\t\t\t<dict>\n\
             \t\t\t\t<key>public.filename-extension</key>\n{}{mime}\t\t\t</dict>\n\t\t</dict>\n",
            escapar(que),
            lista("\t\t\t", es.iter().copied()),
            lista("\t\t\t\t", suyas.iter().copied()),
        )
    }

    /// Lo que va en el `Info.plist`: qué abre la app y los tipos que macOS no conoce.
    fn plist() -> String {
        let mut abre = String::new();
        // Por identificador: qué grupo lo declara y con qué extensiones.
        let mut nuevos: BTreeMap<String, (Grupo, Vec<&str>)> = BTreeMap::new();
        for de in Grupo::TODOS {
            let suyas: Vec<&str> = extensiones(de).collect();
            let mut ids: Vec<String> = Vec::new();
            for e in &suyas {
                let Some((id, importado)) = tipo(e) else {
                    continue;
                };
                if importado {
                    nuevos
                        .entry(id.clone())
                        .or_insert((de, Vec::new()))
                        .1
                        .push(e);
                }
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            abre.push_str(&documento(de, "LSItemContentTypes", &ids));
            // También por su extensión: un macOS anterior, u otra app, pueden llamar al tipo de otra manera.
            let suyas: Vec<String> = suyas.into_iter().map(str::to_owned).collect();
            abre.push_str(&documento(de, "CFBundleTypeExtensions", &suyas));
        }
        let mut hace = String::new();
        for (e, que) in PROPIOS {
            let id = format!("es.undaload.{e}");
            abre.push_str(&entrada(
                que,
                "Owner",
                "LSItemContentTypes",
                std::slice::from_ref(&id),
            ));
            hace.push_str(&declarado(
                &id,
                que,
                &["public.data", "public.content"],
                &[e],
                "",
            ));
        }
        let mut declara = String::new();
        for (id, (de, suyas)) in nuevos {
            let que = suyas
                .first()
                .and_then(|e| de_extension(e))
                .map_or("", |f| f.que);
            let mime = suyas.iter().find_map(|e| TIPOS.get(e)?.mime);
            let mime = mime.map_or(String::new(), |m| {
                format!("\t\t\t\t<key>public.mime-type</key>\n\t\t\t\t<string>{m}</string>\n")
            });
            declara.push_str(&declarado(&id, que, de.es_para_macos(), &suyas, &mime));
        }
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <!-- Sale de crates/undaload-engines/src/formatos/finder.rs: no se escribe a mano. -->\n\
             <plist version=\"1.0\">\n<dict>\n\
             \t<key>CFBundleDocumentTypes</key>\n\t<array>\n{abre}\t</array>\n\
             \t<key>UTExportedTypeDeclarations</key>\n\t<array>\n{hace}\t</array>\n\
             \t<key>UTImportedTypeDeclarations</key>\n\t<array>\n{declara}\t</array>\n\
             </dict>\n</plist>\n"
        )
    }

    /// Con `UNDALOAD_ESCRIBIR_TIPOS=1` lo vuelve a escribir.
    #[test]
    fn el_plist_que_se_empaqueta_dice_lo_que_dice_la_tabla() {
        let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/tipos.plist");
        let toca = plist();
        if std::env::var_os("UNDALOAD_ESCRIBIR_TIPOS").is_some() {
            std::fs::write(&ruta, &toca).expect("escribir");
        }
        let hay = std::fs::read_to_string(&ruta).unwrap_or_default();
        assert!(
            hay == toca,
            "scripts/tipos.plist está viejo: repite esta prueba con UNDALOAD_ESCRIBIR_TIPOS=1"
        );
        let vale = std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&ruta)
            .output()
            .expect("plutil");
        assert!(
            vale.status.success(),
            "{}",
            String::from_utf8_lossy(&vale.stdout)
        );
    }

    #[test]
    fn se_declara_todo_lo_que_se_abre_y_nada_que_ejecute() {
        let plist = plist();
        for campos in lineas(TABLA) {
            let f = de_extension(campos[0].split_whitespace().next().expect("una")).expect("suya");
            for e in campos[0].split_whitespace() {
                let declarada = plist.contains(&format!("<string>{e}</string>"));
                let se_abre = DE_BAJAR.contains(&e)
                    || !DE_OTRAS.contains(&e)
                        && !matches!(
                            f.familia,
                            Familia::Programa | Familia::Modelo | Familia::Otro
                        );
                assert_eq!(declarada, se_abre, "«.{e}»");
            }
        }
        // Contactos, Calendario y Mail se quedan con lo suyo.
        for ajena in ["vcf", "ics", "eml"] {
            assert_eq!(grupo(ajena), None, "{ajena}");
        }
        for peligrosa in ["command", "app", "dmg", "docm", "webloc", "js"] {
            assert_eq!(grupo(peligrosa), None, "{peligrosa}");
        }
    }

    /// Reclamar «cualquier dato» sería salir en todos los archivos del Mac.
    #[test]
    fn no_se_reclama_ningun_tipo_generico() {
        for de in Grupo::TODOS {
            for e in extensiones(de) {
                let Some((id, _)) = tipo(e) else { continue };
                assert!(!id.starts_with("dyn."), "{e}: {id}");
                assert!(
                    ![
                        "public.data",
                        "public.item",
                        "public.content",
                        "public.archive",
                        "public.movie",
                        "public.audio",
                        "public.image",
                        "public.text",
                    ]
                    .contains(&id.as_str()),
                    "{e}: {id}"
                );
            }
        }
        assert_eq!(tipo("001"), None, "un trozo puede ser de cualquier cosa");
    }

    /// Son los que ya declaraba la app: con otro nombre, macOS dejaría de abrirlos con ella.
    #[test]
    fn lo_que_dice_que_bajar_conserva_su_nombre() {
        assert_eq!(
            extensiones(Grupo::Torrents).collect::<Vec<_>>(),
            DE_BAJAR.to_vec()
        );
        for (e, id) in [
            ("torrent", "org.bittorrent.torrent"),
            ("metalink", "org.metalinker.metalink"),
            ("meta4", "org.metalinker.meta4"),
            ("emulecollection", "org.emule-project.collection"),
        ] {
            assert_eq!(tipo(e), Some((id.to_owned(), true)));
            assert!(TIPOS[e].mime.is_some(), "{e}");
        }
    }

    #[test]
    fn cada_cosa_va_en_su_grupo() {
        for (e, de) in [
            ("MKV", Grupo::Video),
            ("flac", Grupo::Musica),
            ("cbz", Grupo::Libros),
            ("pdf", Grupo::Pdf),
            ("eps", Grupo::Pdf),
            ("minigsf", Grupo::Musica),
            ("docx", Grupo::Oficina),
            ("7z", Grupo::Comprimidos),
            ("torrent", Grupo::Torrents),
            ("metalink", Grupo::Torrents),
            ("Meta4", Grupo::Torrents),
            ("emulecollection", Grupo::Torrents),
            ("strm", Grupo::Torrents),
            ("json", Grupo::Texto),
        ] {
            assert_eq!(grupo(e), Some(de), "{e}");
        }
        // De otros programas, o de más de uno.
        assert!(["ai", "med"].iter().all(|e| grupo(e).is_none()));
        assert!(!Grupo::Texto.se_ofrece());
    }
}

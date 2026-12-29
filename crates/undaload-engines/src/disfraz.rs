//! Lo que un archivo dice ser y lo que es: disfraces, atajos que ejecutan algo y vídeos que no lo son. Un
//! antivirus no lo mira, porque ninguna de esas cosas es un virus conocido. Vale igual para lo que se
//! baja suelto que para lo que va dentro de un comprimido.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::formatos::Familia;
use crate::pesos::Hallazgo;
use crate::politica::{TipoArchivo, archivo_es_ejecutable, cabecera_ejecutable};

/// Lo que se lee del principio para saber qué es.
const PRINCIPIO: usize = 8 * 1024;
/// Un atajo o un perfil es un texto corto; más grande no se lee.
const MAX_ATAJO: u64 = 256 * 1024;
/// Hasta dónde se busca la marca de un documento de Office con contraseña.
const MAX_OFFICE: u64 = 1024 * 1024;

/// Lo que se ve en un archivo sin compararlo con ninguna lista.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Aspecto {
    /// Se hace pasar por otra cosa para que se abra, o al abrirlo haría otra cosa: no hay motivo bueno para eso.
    pub disfraz: Option<String>,
    /// Hay que saberlo antes de abrirlo, pero puede ser legítimo.
    pub aviso: Option<String>,
    /// Lleva algo dentro que nadie puede mirar sin la contraseña.
    pub cerrado: bool,
}

/// Qué parece `archivo`, que en la descarga o en su comprimido se llama `nombre`, con sus carpetas.
///
/// # Errors
/// Si no se puede leer.
pub(crate) fn mirar(archivo: &Path, nombre: &Path) -> std::io::Result<Aspecto> {
    let mut dudoso = None;
    if let Some(dice) = nombre_disfrazado(nombre) {
        return Ok(Aspecto {
            disfraz: Some(format!("Se hace pasar por {dice} y es un programa")),
            ..Aspecto::default()
        });
    }
    if TipoArchivo::de(nombre) == TipoArchivo::Modelo {
        match crate::pesos::mirar(archivo, &extension(nombre))? {
            Hallazgo::Bien => {}
            Hallazgo::Ejecuta(que) => {
                return Ok(Aspecto {
                    disfraz: Some(format!("Al abrirlo ejecutaría otra cosa ({que})")),
                    ..Aspecto::default()
                });
            }
            Hallazgo::Dudoso(motivo) => dudoso = Some(motivo),
        }
    }
    let mut abierto = File::open(archivo)?;
    let mut inicio = Vec::with_capacity(PRINCIPIO);
    (&mut abierto)
        .take(PRINCIPIO as u64)
        .read_to_end(&mut inicio)?;
    let extension = extension(nombre);
    let clase = clase(&extension);
    let programa = !inicio.is_empty() && archivo_es_ejecutable(archivo)?;
    if programa && let Some(clase) = clase {
        // `#!` es una línea que cabe en un texto cualquiera; en una foto o en unos subtítulos, no.
        let guion = inicio.starts_with(b"#!");
        if guion && matches!(clase, Clase::Texto | Clase::Documento) {
            return Ok(Aspecto {
                aviso: Some("Dice ser un texto y es un guion con órdenes".to_owned()),
                ..Aspecto::default()
            });
        }
        // El TypeScript comparte extensión con los canales de televisión.
        if !(guion && matches!(&*extension, "ts" | "mts")) {
            return Ok(Aspecto {
                disfraz: Some(format!("Se hace pasar por {} y es un programa", clase.un())),
                ..Aspecto::default()
            });
        }
    }
    let aviso = que_hace(&extension, &mut abierto, &inicio)?
        .or(dudoso)
        .or_else(|| {
            let raro = matches!(clase, Some(Clase::Video | Clase::Sonido))
                && pide_cabecera(&extension)
                && !inicio.is_empty()
                && !es_multimedia(&extension, &inicio);
            raro.then(|| {
                "No tiene la forma de un vídeo ni de un sonido: está dañado o es otra cosa"
                    .to_owned()
            })
        });
    let cerrado = inicio.starts_with(OLE)
        && matches!(
            &*extension,
            "docx" | "xlsx" | "pptx" | "docm" | "xlsm" | "pptm"
        )
        && con_contrasena(&mut abierto)?;
    Ok(Aspecto {
        disfraz: None,
        aviso,
        cerrado,
    })
}

/// Lo que la persona cree que es algo por su nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Video,
    Sonido,
    Foto,
    Libro,
    Subtitulos,
    Documento,
    Texto,
    Modelo,
}

impl Clase {
    fn un(self) -> &'static str {
        match self {
            Self::Video => "un vídeo",
            Self::Sonido => "un sonido",
            Self::Foto => "una foto",
            Self::Libro => "un libro",
            Self::Subtitulos => "unos subtítulos",
            Self::Documento => "un documento",
            Self::Texto => "un texto",
            Self::Modelo => "un modelo de IA",
        }
    }
}

fn clase(extension: &str) -> Option<Clase> {
    Some(match extension {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "avif" | "tif" | "tiff"
        | "bmp" => Clase::Foto,
        "pdf" | "epub" | "mobi" | "azw" | "azw3" | "fb2" | "djvu" | "cbz" | "cbr" | "cb7"
        | "cbt" => Clase::Libro,
        "srt" | "sub" | "ass" | "ssa" | "vtt" | "lrc" => Clase::Subtitulos,
        "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" | "rtf" => {
            Clase::Documento
        }
        "txt" | "nfo" | "md" => Clase::Texto,
        "gguf" | "safetensors" | "onnx" | "pt" | "pth" | "ckpt" => Clase::Modelo,
        // Lo demás que se abre como una foto o un vídeo engaña igual.
        otra => match crate::formatos::de_extension(otra)?.familia {
            Familia::Video => Clase::Video,
            Familia::Musica => Clase::Sonido,
            Familia::Imagen => Clase::Foto,
            Familia::Libro | Familia::Comic => Clase::Libro,
            _ => return None,
        },
    })
}

fn extension(nombre: &Path) -> String {
    nombre
        .extension()
        .map(|e| e.to_string_lossy().trim().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Con estas, abrir es ejecutar. De los atajos se dice a dónde llevan. Las de programar (`js`, `sh`, `py`) no están: «vídeo.mp4.js» es un nombre
/// normal en el código de una web, y abiertas en un Mac enseñan su texto.
fn se_ejecuta(extension: &str) -> bool {
    matches!(
        extension,
        "exe"
            | "scr"
            | "com"
            | "pif"
            | "bat"
            | "cmd"
            | "msi"
            | "cpl"
            | "hta"
            | "lnk"
            | "vbs"
            | "vbe"
            | "jse"
            | "wsf"
            | "app"
            | "dmg"
            | "pkg"
            | "mpkg"
            | "command"
            | "tool"
            | "terminal"
            | "workflow"
            | "action"
            | "scpt"
            | "applescript"
            | "jar"
            | "prefpane"
            | "saver"
    )
}

/// ¿Se ejecuta algo al abrir eso, o la carpeta que lo tiene dentro? Por su nombre, y si ya está aquí, también por su principio.
pub(crate) fn corre(ruta: &str, archivo: Option<&Path>) -> bool {
    ruta.split('/')
        .any(|t| se_ejecuta(&extension(Path::new(t))))
        || archivo.is_some_and(es_programa)
}

/// De qué se disfraza un programa por su nombre: «película.mkv.exe», «libro.pdf      .app», o con las letras
/// dadas la vuelta. Un programa de Mac es una carpeta, así que se miran también las que lo contienen.
fn nombre_disfrazado(nombre: &Path) -> Option<&'static str> {
    nombre.iter().find_map(|parte| {
        let parte = parte.to_string_lossy();
        let (antes, fuera) = parte.rsplit_once('.')?;
        if !se_ejecuta(&fuera.trim().to_ascii_lowercase()) {
            return None;
        }
        // Lo que va detrás de estas marcas se pinta al revés: «vkm.exe» se lee «exe.mkv».
        if parte.contains(['\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}']) {
            return Some("otra cosa");
        }
        let (_, dentro) = antes.trim_end().rsplit_once('.')?;
        clase(&dentro.trim().to_ascii_lowercase()).map(Clase::un)
    })
}

/// Qué hará si se abre, si es más que enseñarse.
fn que_hace(extension: &str, archivo: &mut File, inicio: &[u8]) -> std::io::Result<Option<String>> {
    let dice = match extension {
        "command" | "tool" => "Al abrirlo ejecuta órdenes en tu Mac",
        "lnk" if inicio.starts_with(b"L\0\0\0") => {
            "Es un atajo de Windows, que puede ejecutar órdenes al abrirlo"
        }
        "terminal" if en_el_texto(archivo, &["CommandString"])? => {
            "Al abrirlo ejecuta órdenes en tu Mac"
        }
        "mobileconfig" => "Es un perfil: al abrirlo cambia ajustes de tu Mac",
        "webloc" | "url" | "inetloc" | "fileloc" if !lleva_a_una_web(archivo)? => {
            "Es un atajo que no lleva a una web: abre algo de tu Mac o de otro equipo"
        }
        _ => return Ok(None),
    };
    Ok(Some(dice.to_owned()))
}

fn texto_corto(archivo: &mut File) -> std::io::Result<Option<String>> {
    if archivo.metadata()?.len() > MAX_ATAJO {
        return Ok(None);
    }
    archivo.seek(SeekFrom::Start(0))?;
    let mut datos = Vec::new();
    archivo.take(MAX_ATAJO).read_to_end(&mut datos)?;
    // Un plist binario guarda las cadenas tal cual, y en UTF-16 solo si llevan algo que no es inglés.
    datos.retain(|b| *b != 0);
    Ok(Some(String::from_utf8_lossy(&datos).into_owned()))
}

/// Lo que es demasiado largo para ser un atajo cuenta como que sí: no se ha podido descartar.
fn en_el_texto(archivo: &mut File, palabras: &[&str]) -> std::io::Result<bool> {
    Ok(texto_corto(archivo)?.is_none_or(|t| palabras.iter().any(|p| t.contains(p))))
}

fn lleva_a_una_web(archivo: &mut File) -> std::io::Result<bool> {
    let Some(texto) = texto_corto(archivo)? else {
        return Ok(false);
    };
    let mut direcciones = 0;
    for (sitio, _) in texto.match_indices("://") {
        let esquema: String = texto[..sitio]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        // La cabecera de un plist nombra su propia definición, y el binario pega delante la longitud.
        if !["http", "https"]
            .iter()
            .any(|web| esquema.to_ascii_lowercase().ends_with(web))
        {
            return Ok(false);
        }
        direcciones += 1;
    }
    Ok(direcciones > 0)
}

/// La cabecera de los documentos de Office de antes, y de los de ahora cuando llevan contraseña.
const OLE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

fn con_contrasena(archivo: &mut File) -> std::io::Result<bool> {
    let marca: Vec<u8> = "EncryptedPackage"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let largo = archivo.metadata()?.len();
    let mut datos = Vec::new();
    archivo.seek(SeekFrom::Start(0))?;
    archivo.take(MAX_OFFICE).read_to_end(&mut datos)?;
    // El índice del documento va donde quiso quien lo escribió, casi siempre al principio o al final.
    if largo > MAX_OFFICE {
        archivo.seek(SeekFrom::Start(largo.saturating_sub(MAX_OFFICE)))?;
        archivo.take(MAX_OFFICE).read_to_end(&mut datos)?;
    }
    Ok(datos.windows(marca.len()).any(|v| v == marca))
}

/// Formatos con una marca al principio que se conoce. De los demás no se dice nada.
fn pide_cabecera(extension: &str) -> bool {
    matches!(
        extension,
        "mkv"
            | "mp4"
            | "m4v"
            | "mov"
            | "webm"
            | "avi"
            | "wmv"
            | "flv"
            | "mpg"
            | "mpeg"
            | "m2ts"
            | "mts"
            | "3gp"
            | "vob"
            | "ogv"
            | "rm"
            | "rmvb"
            | "divx"
            | "asf"
            | "wav"
            | "mp3"
            | "flac"
            | "ogg"
            | "opus"
            | "m4a"
            | "wma"
            | "aac"
            | "aiff"
            | "aif"
            | "ape"
            | "mka"
            | "m4b"
            | "amr"
    )
}

/// ¿Empieza como un vídeo o un sonido, del formato que sea? Un nombre equivocado (`.avi` con un MP4 dentro)
/// es corriente y no engaña a nadie.
fn es_multimedia(extension: &str, inicio: &[u8]) -> bool {
    TipoArchivo::Media.cabecera_conocida(inicio)
        || matches!(extension, "mp3" | "aac") && con_tramas(inicio)
        // Un trozo de un vídeo cortado: el índice va al final o en otro archivo.
        || inicio.iter().all(|b| *b == 0)
}

/// Un MP3 puede llevar relleno, o la cola de lo que había antes, delante de su primera trama.
fn con_tramas(inicio: &[u8]) -> bool {
    inicio
        .windows(3)
        .filter(|v| {
            v[0] == 0xFF && v[1] & 0xE0 == 0xE0 && v[1] & 0x18 != 0x08 && v[2] & 0xF0 != 0xF0
        })
        .nth(1)
        .is_some()
}

/// ¿Es un programa, por su principio? Para lo que se lee sin tener el archivo entero.
pub(crate) fn es_programa(archivo: &Path) -> bool {
    let mut inicio = [0u8; 64];
    let leidos = File::open(archivo)
        .and_then(|mut f| f.read(&mut inicio))
        .unwrap_or(0);
    let inicio = &inicio[..leidos];
    !inicio.starts_with(b"#!")
        && (cabecera_ejecutable(inicio) || archivo_es_ejecutable(archivo).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Banco(std::path::PathBuf);

    impl Banco {
        fn nuevo(nombre: &str) -> Self {
            let b = std::env::temp_dir()
                .join(format!("undaload-disfraz-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            std::fs::create_dir_all(&b).unwrap();
            Self(b)
        }

        fn mirar(&self, nombre: &str, datos: &[u8]) -> Aspecto {
            let ruta = self.0.join("archivo");
            std::fs::write(&ruta, datos).unwrap();
            super::mirar(&ruta, Path::new(nombre)).unwrap()
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn se_dice_de_que_se_disfraza() {
        for (nombre, dice) in [
            ("película.mkv.exe", Some("un vídeo")),
            ("video.MP4.command", Some("un vídeo")),
            ("instalador.exe", None),
            ("PELÍCULA.MKV.APP/Contents/MacOS/x", Some("un vídeo")),
            (
                "obra/libro.pdf   .app/Contents/Info.plist",
                Some("un libro"),
            ),
            ("foto.jpg.command", Some("una foto")),
            ("subs.srt.scr", Some("unos subtítulos")),
            ("tema.mp3.dmg", Some("un sonido")),
            ("carta.docx.lnk", Some("un documento")),
            ("x\u{202e}vkm.exe", Some("otra cosa")),
            // Nombres de verdad.
            ("Mi programa 1.5.app/Contents/MacOS/Mi", None),
            ("vlc-3.0.dmg", None),
            ("vídeo.mp4.js", None),
            ("index.ts.js", None),
            ("programa.tar.gz", None),
            ("script.txt.sh", None),
            ("אבג\u{200f}.mkv", None),
            ("película.mkv", None),
        ] {
            assert_eq!(nombre_disfrazado(Path::new(nombre)), dice, "{nombre}");
        }
    }

    #[test]
    fn los_atajos_a_una_web_no_se_senalan_y_los_demas_si() {
        let b = Banco::nuevo("atajos");
        let plist = |url: &str| {
            format!(
                "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist><dict><key>URL</key>\
                 <string>{url}</string></dict></plist>"
            )
        };
        for (nombre, texto, avisa) in [
            ("a.webloc", plist("https://blender.org/"), false),
            ("a.webloc", plist("HTTPS://blender.org/"), false),
            ("a.webloc", plist("file:///Applications/x.app"), true),
            ("a.inetloc", plist("smb://equipo/x"), true),
            (
                "a.webloc",
                "bplist00\u{1}\u{2}SURL_\u{10}\u{14}https://blender.org/".to_owned(),
                false,
            ),
            (
                "a.url",
                "[InternetShortcut]\r\nURL=http://a.b/\r\n".to_owned(),
                false,
            ),
            (
                "a.url",
                "[InternetShortcut]\r\nURL=file://a.b/x.exe\r\n".to_owned(),
                true,
            ),
            ("a.url", "nada".to_owned(), true),
        ] {
            assert_eq!(
                b.mirar(nombre, texto.as_bytes()).aviso.is_some(),
                avisa,
                "{nombre} {texto}"
            );
        }
    }

    #[test]
    fn un_documento_de_office_con_contrasena_se_reconoce() {
        let b = Banco::nuevo("office");
        let mut cerrado = OLE.to_vec();
        cerrado.resize(4096, 0);
        assert!(
            !b.mirar("carta.docx", &cerrado).cerrado,
            "uno antiguo con otro nombre"
        );
        cerrado.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(b.mirar("carta.docx", &cerrado).cerrado);
        cerrado.resize(3 * MAX_OFFICE as usize, 0);
        cerrado.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(b.mirar("cuentas.xlsx", &cerrado).cerrado);
        assert!(!b.mirar("carta.docx", b"PK\x03\x04").cerrado);
    }
}

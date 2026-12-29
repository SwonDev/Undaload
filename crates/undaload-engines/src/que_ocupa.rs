//! Qué ocupa el sitio del disco, cosa por cosa: cómo se llama, dónde está, qué es, cuándo se usó y si se puede recuperar. Solo mira.
//!
//! De las carpetas principales de la persona —Descargas, Escritorio, su inicio, iCloud— se cuenta lo de dentro, nunca ellas: quien reciba la
//! lista va a proponer borrar algo de ella.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Lo que se está midiendo. Lo que falte se dice que falta.
const PLAZO: Duration = Duration::from_secs(25);
/// Las que se cuentan.
const COSAS: usize = 24;
/// Con menos no merece la pena mirarlo.
const PEQUENO: u64 = 5_000_000;
const DIA: u64 = 86_400;

/// Si se quita, qué pasa con ello. Por este orden se propone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Vuelve {
    /// Lo que un programa guarda para ir más rápido: lo hace otra vez solo.
    SeRehace,
    /// Un instalador, o algo que vino de internet.
    SeVuelveABajar,
    /// No consta que esté en otro sitio.
    EsUnico,
    /// Lo gobierna un programa: se quita desde él.
    DeUnPrograma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clase {
    Carpeta,
    Video,
    Musica,
    Imagen,
    Documento,
    Instalador,
    Comprimido,
    App,
    /// La fototeca, una biblioteca de música o un proyecto: por fuera es un archivo y por dentro una carpeta.
    Paquete,
    CopiaDeMovil,
    DePaso,
    Otra,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cosa {
    pub ruta: PathBuf,
    pub bytes: u64,
    /// Los que lleva, si es una carpeta.
    pub archivos: usize,
    pub clase: Clase,
    pub vuelve: Vuelve,
    /// Días desde que se abrió o cambió por última vez.
    pub dias: Option<u64>,
    /// Otra de la lista que ocupa justo lo mismo, letra por letra, y tiene la misma extensión: puede ser la misma.
    pub como: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contado {
    /// Lo que más ocupa, y de ello, delante lo que menos se pierde.
    pub cosas: Vec<Cosa>,
    /// Lo que ocupa en total cada sitio que se ha mirado.
    pub sitios: Vec<(PathBuf, u64)>,
    pub a_medias: bool,
    /// Donde macOS no ha dejado entrar.
    pub vedados: Vec<PathBuf>,
}

/// Todo lo de esa persona: `casa` es su carpeta personal.
#[must_use]
pub fn en_su_mac(casa: &Path) -> Contado {
    let biblioteca = casa.join("Library");
    let mut sitios: Vec<PathBuf> = las_de(casa)
        .into_iter()
        .filter(|r| r.is_dir() && !r.is_symlink() && *r != biblioteca && !oculta(r))
        .collect();
    sitios.extend(
        [
            "Caches",
            "Logs",
            "Developer/Xcode/DerivedData",
            "Developer/Xcode/iOS DeviceSupport",
            "Developer/Xcode/Archives",
            "Developer/CoreSimulator/Devices",
            "Application Support/MobileSync/Backup",
            "Application Support",
            "Mobile Documents/com~apple~CloudDocs",
        ]
        .map(|r| biblioteca.join(r)),
    );
    sitios.push(casa.join(".Trash"));
    contar(&sitios, &biblioteca)
}

/// Lo que hay dentro de esa carpeta.
#[must_use]
pub fn dentro_de(carpeta: &Path, casa: &Path) -> Contado {
    contar(&[carpeta.to_owned()], &casa.join("Library"))
}

fn contar(sitios: &[PathBuf], biblioteca: &Path) -> Contado {
    let mut medida = Medida {
        hasta: Instant::now() + PLAZO,
        a_medias: false,
        ahora: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    };
    let mut contado = Contado::default();
    let mut todas = Vec::new();
    for sitio in sitios {
        let Ok(datos) = sitio.symlink_metadata() else {
            continue;
        };
        if std::fs::read_dir(sitio).is_err() {
            contado.vedados.push(sitio.clone());
            continue;
        }
        let mut total = 0;
        for r in las_de(sitio) {
            // Ya cuentan por su lado.
            if sitios.contains(&r) || sitios.iter().any(|s| s != sitio && s.starts_with(&r)) {
                continue;
            }
            let Some(cosa) = medida.mirar(&r, datos.dev(), biblioteca) else {
                continue;
            };
            total += cosa.bytes;
            todas.push(cosa);
        }
        if total > 0 {
            contado.sitios.push((sitio.clone(), total));
        }
    }
    // La Papelera del Mac se vacía entera: lo que haya dentro no se propone.
    todas.retain(|c| c.bytes >= PEQUENO && !c.ruta.iter().any(|p| p == ".Trash"));
    todas.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    todas.truncate(COSAS);
    las_que_miden_igual(&mut todas);
    todas.sort_by_key(|c| (c.vuelve, std::cmp::Reverse(c.bytes)));
    contado.cosas = todas;
    contado.sitios.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
    contado.a_medias = medida.a_medias;
    contado
}

fn las_que_miden_igual(cosas: &mut [Cosa]) {
    let mide: Vec<Option<(u64, String, PathBuf)>> = cosas
        .iter()
        .map(|c| {
            let m = c.ruta.symlink_metadata().ok().filter(|m| m.is_file())?;
            Some((m.len(), extension(&c.ruta), c.ruta.clone()))
        })
        .collect();
    for (i, c) in cosas.iter_mut().enumerate() {
        let Some((len, ext, _)) = &mide[i] else {
            continue;
        };
        let otra = mide.iter().enumerate().find_map(|(j, m)| {
            let (l, e, r) = m.as_ref()?;
            (j != i && l == len && e == ext).then(|| r.clone())
        });
        c.como = otra;
    }
}

fn las_de(carpeta: &Path) -> Vec<PathBuf> {
    let hay = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    hay.map(|e| e.path()).collect()
}

fn oculta(ruta: &Path) -> bool {
    ruta.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

fn extension(ruta: &Path) -> String {
    let suya = ruta.extension().unwrap_or_default();
    suya.to_string_lossy().to_lowercase()
}

struct Medida {
    hasta: Instant,
    a_medias: bool,
    ahora: u64,
}

impl Medida {
    /// Sin seguir enlaces, sin pasar a otro disco y sin contar lo que está solo en iCloud, que aquí no ocupa.
    fn mirar(&mut self, ruta: &Path, disco: u64, biblioteca: &Path) -> Option<Cosa> {
        let m = ruta.symlink_metadata().ok()?;
        if m.is_symlink() || m.dev() != disco {
            return None;
        }
        let (mut bytes, mut archivos, mut ultima) = (0, 0, 0);
        let mut por_ver = vec![ruta.to_owned()];
        while let Some(r) = por_ver.pop() {
            if Instant::now() > self.hasta {
                self.a_medias = true;
                break;
            }
            let Ok(m) = r.symlink_metadata() else {
                continue;
            };
            if m.dev() != disco || m.is_symlink() {
                continue;
            }
            bytes += m.blocks() * 512;
            if m.is_dir() {
                por_ver.extend(las_de(&r));
            } else {
                archivos += 1;
                ultima = ultima.max(m.mtime()).max(m.atime());
            }
        }
        let clase = clase_de(ruta, m.is_dir(), biblioteca);
        let ultima = u64::try_from(ultima).ok().filter(|u| *u > 0);
        Some(Cosa {
            vuelve: que_se_pierde(ruta, clase, biblioteca),
            ruta: ruta.to_owned(),
            bytes,
            archivos,
            clase,
            dias: ultima.map(|u| self.ahora.saturating_sub(u) / DIA),
            como: None,
        })
    }
}

fn clase_de(ruta: &Path, es_carpeta: bool, biblioteca: &Path) -> Clase {
    if ruta.starts_with(biblioteca.join("Application Support/MobileSync/Backup")) {
        return Clase::CopiaDeMovil;
    }
    if de_paso(ruta, biblioteca) {
        return Clase::DePaso;
    }
    match extension(ruta).as_str() {
        "app" => Clase::App,
        "photoslibrary" | "musiclibrary" | "tvlibrary" | "imovielibrary" | "fcpbundle"
        | "logicx" | "band" | "photolibrary" | "aplibrary" | "sparsebundle" | "utm" | "pvm"
        | "vmwarevm" => Clase::Paquete,
        _ if es_carpeta => Clase::Carpeta,
        "mkv" | "mp4" | "avi" | "mov" | "m4v" | "webm" | "ts" | "wmv" | "mpg" | "mpeg" => {
            Clase::Video
        }
        "mp3" | "flac" | "m4a" | "wav" | "aiff" | "ogg" | "opus" | "m4b" => Clase::Musica,
        "jpg" | "jpeg" | "png" | "heic" | "gif" | "tif" | "tiff" | "raw" | "dng" | "cr2"
        | "psd" => Clase::Imagen,
        "pdf" | "doc" | "docx" | "pages" | "odt" | "txt" | "rtf" | "xls" | "xlsx" | "numbers"
        | "key" | "ppt" | "pptx" | "epub" | "tex" | "md" => Clase::Documento,
        "dmg" | "pkg" | "mpkg" | "xip" | "iso" | "ipsw" | "exe" | "msi" => Clase::Instalador,
        _ if crate::descomprimir::es_comprimido(ruta) => Clase::Comprimido,
        _ => Clase::Otra,
    }
}

/// Lo que los programas vuelven a hacer cuando les falta.
fn de_paso(ruta: &Path, biblioteca: &Path) -> bool {
    [
        "Caches",
        "Logs",
        "Developer/Xcode/DerivedData",
        "Developer/Xcode/iOS DeviceSupport",
    ]
    .iter()
    .any(|c| ruta.starts_with(biblioteca.join(c)))
        || ruta.ends_with("node_modules")
}

fn que_se_pierde(ruta: &Path, clase: Clase, biblioteca: &Path) -> Vuelve {
    match clase {
        Clase::DePaso => Vuelve::SeRehace,
        Clase::Instalador => Vuelve::SeVuelveABajar,
        Clase::App => Vuelve::DeUnPrograma,
        // Del sitio de un programa solo sabe él: ni se propone ni se dice que sobra.
        _ if clase != Clase::CopiaDeMovil
            && ruta.starts_with(biblioteca)
            && !ruta.starts_with(biblioteca.join("Mobile Documents")) =>
        {
            Vuelve::DeUnPrograma
        }
        Clase::Video | Clase::Musica | Clase::Comprimido if vino_de_internet(ruta) => {
            Vuelve::SeVuelveABajar
        }
        _ => Vuelve::EsUnico,
    }
}

/// Lo dice el navegador al guardarlo. De dónde vino no se mira.
fn vino_de_internet(ruta: &Path) -> bool {
    crate::biblioteca::atributo(ruta, "com.apple.metadata:kMDItemWhereFroms").is_some()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn deja(casa: &Path, ruta: &str, megas: usize) {
        let suya = casa.join(ruta);
        std::fs::create_dir_all(suya.parent().expect("carpeta")).expect("se hace");
        std::fs::write(suya, vec![7_u8; megas * 1_000_000]).expect("se escribe");
    }

    #[test]
    fn se_cuenta_lo_de_dentro_y_nunca_la_carpeta_principal() {
        let casa = std::env::temp_dir().join(format!("undaload-que-ocupa-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&casa);
        deja(&casa, "Downloads/instaladores viejos/uno.dmg", 9);
        deja(&casa, "Downloads/Programa.dmg", 6);
        deja(&casa, "Desktop/tesis/tesis final.docx", 12);
        deja(&casa, "Movies/boda.mov", 7);
        deja(&casa, "Movies/boda copia.mov", 7);
        deja(&casa, "Library/Caches/de.un.programa/datos", 8);
        deja(&casa, "Library/Application Support/Programa/base", 20);
        deja(&casa, "Documents/nota.txt", 0);
        let hay = en_su_mac(&casa);
        let nombre = |r: &Path| r.strip_prefix(&casa).expect("dentro").display().to_string();
        let cuales: Vec<String> = hay.cosas.iter().map(|c| nombre(&c.ruta)).collect();
        for principal in [
            "Downloads",
            "Desktop",
            "Movies",
            "Library",
            "Library/Caches",
            "Library/Application Support",
        ] {
            assert!(!cuales.contains(&principal.to_owned()), "{cuales:?}");
        }
        let puesto = |n: &str| {
            cuales
                .iter()
                .position(|c| c == n)
                .unwrap_or_else(|| panic!("{n}: {cuales:?}"))
        };
        // Delante lo que se rehace, luego lo que se vuelve a bajar, lo único después y lo de los programas al final.
        assert!(puesto("Library/Caches/de.un.programa") < puesto("Downloads/Programa.dmg"));
        assert!(puesto("Downloads/Programa.dmg") < puesto("Desktop/tesis"));
        assert!(puesto("Desktop/tesis") < puesto("Library/Application Support/Programa"));
        let de = |n: &str| &hay.cosas[puesto(n)];
        assert_eq!(de("Desktop/tesis").vuelve, Vuelve::EsUnico);
        assert_eq!(de("Desktop/tesis").archivos, 1);
        assert_eq!(de("Desktop/tesis").dias, Some(0));
        assert_eq!(
            de("Movies/boda.mov").como.as_deref(),
            Some(casa.join("Movies/boda copia.mov").as_path())
        );
        assert_eq!(hay.sitios[0].0, casa.join("Library/Application Support"));

        let una = dentro_de(&casa.join("Downloads/instaladores viejos"), &casa);
        assert_eq!(una.cosas.len(), 1);
        assert_eq!(una.cosas[0].clase, Clase::Instalador);
        std::fs::remove_dir_all(&casa).expect("se quita");
    }
}

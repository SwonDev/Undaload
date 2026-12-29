//! Subtítulos en su propio archivo junto a un vídeo: los que ya estaban y los que llegan o cambian
//! mientras se ve.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Result;

/// Extensiones que se conocen. Las de [`TAL_CUAL`] las lee el reproductor; las demás se le dan pasadas a SRT.
pub const EXTENSIONES: [&str; 13] = [
    "srt", "ass", "ssa", "vtt", "sub", "smi", "sami", "ttml", "dfxp", "sbv", "srv3", "ytt", "mpl2",
];
const TAL_CUAL: [&str; 4] = ["srt", "ass", "ssa", "vtt"];
/// Carpetas en las que suelen ir, además de la del vídeo.
const CARPETAS: [&str; 5] = ["subs", "sub", "subtitles", "subtitulos", "subtítulos"];
/// Más grande que esto no son subtítulos.
pub(crate) const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Entradas que se miran de cada carpeta: la del vídeo puede ser la de todas las descargas.
const MAX_ENTRADAS: usize = 5_000;
/// Los que se añaden como mucho a un vídeo.
const MAX_NUEVOS: usize = 30;

/// ¿Es un archivo de subtítulos, por su extensión?
#[must_use]
pub fn es_de_subtitulos(ruta: &Path) -> bool {
    ruta.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONES.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// ¿Los entiende el reproductor como están?
#[must_use]
pub fn va_tal_cual(ruta: &Path) -> bool {
    ruta.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TAL_CUAL.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// ¿`nombre` empieza por el de un vídeo, sin partirlo? Lo de «Lección 10» no es de «Lección 1».
#[must_use]
pub fn lleva_el_nombre(nombre: &str, video: &str) -> bool {
    !video.is_empty()
        && nombre
            .strip_prefix(video)
            .is_some_and(|resto| !resto.starts_with(char::is_alphanumeric))
}

/// Unos subtítulos ya leídos, en UTF-8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leidos {
    pub texto: String,
    /// De qué clase son: «srt», «ass», «vtt».
    pub extension: &'static str,
    /// En qué estaban escritos, si no era Unicode: es una suposición, o lo que se haya dicho.
    pub codificacion: Option<String>,
}

/// Lee unos subtítulos del disco. Los que no están en Unicode, en la `codificacion` que se diga o, sin ella, en
/// la que parezcan.
///
/// # Errors
/// Con lo que hay que decirle a la persona: no se pueden leer, o no lo son.
pub fn leer(ruta: &Path, codificacion: Option<&str>) -> Result<Leidos> {
    use std::io::Read as _;
    let mut datos = Vec::new();
    crate::dentro::abrir_suelto(ruta)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut datos)?;
    let en_unicode = std::str::from_utf8(&datos).is_ok()
        || datos.starts_with(&[0xFF, 0xFE])
        || datos.starts_with(&[0xFE, 0xFF]);
    let codificacion = (!en_unicode)
        .then(|| codificacion.map_or_else(|| adivinar(&datos).to_owned(), str::to_owned));
    let en = codificacion.as_deref().unwrap_or("utf-8");
    let no = "ese archivo no tiene subtítulos que se puedan leer";
    let texto = undaload_sources::subtitulos::descifrar(&datos, en).map_err(|_| no)?;
    let (texto, extension) = match undaload_sources::subtitulos::clase(&texto) {
        Some(extension) => (texto, extension),
        None => (crate::taller::lectura::a_srt(&texto).ok_or(no)?, "srt"),
    };
    Ok(Leidos {
        texto,
        extension,
        codificacion,
    })
}

/// Un texto en las letras que parezca que usa.
#[must_use]
pub fn en_letras(datos: &[u8]) -> Option<String> {
    let en = if std::str::from_utf8(datos).is_ok() {
        "utf-8"
    } else {
        adivinar(datos)
    };
    undaload_sources::subtitulos::descifrar(datos, en).ok()
}

fn adivinar(datos: &[u8]) -> &'static str {
    let mut mira = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    mira.feed(datos, true);
    mira.guess(None, chardetng::Utf8Detection::Deny).name()
}

type Huella = (SystemTime, u64);

fn huella(ruta: &Path) -> Option<Huella> {
    let m = std::fs::symlink_metadata(ruta).ok()?;
    let vale = m.is_file() && (1..=MAX_BYTES).contains(&m.len());
    vale.then(|| Some((m.modified().ok()?, m.len())))?
}

/// Sigue los subtítulos de un vídeo.
#[derive(Debug)]
pub struct Vigia {
    video: PathBuf,
    ignorados: HashSet<OsString>,
    /// Los que ya se tienen, tal como estaban.
    puestos: HashMap<PathBuf, Option<Huella>>,
    antes: HashMap<PathBuf, Huella>,
}

impl Vigia {
    /// `conocidos`: los que ya se han puesto. `ignorados`: nombres de los que la persona no quiso
    /// bajar, que pueden estar en el disco a medias.
    #[must_use]
    pub fn nuevo(video: &Path, conocidos: Vec<PathBuf>, ignorados: HashSet<OsString>) -> Self {
        Self {
            video: video.to_owned(),
            ignorados,
            puestos: conocidos
                .into_iter()
                .map(|r| {
                    let h = huella(&r);
                    (r, h)
                })
                .collect(),
            antes: HashMap::new(),
        }
    }

    /// Los que han llegado o cambiado, cuando llevan quietos desde la mirada anterior: así no se
    /// coge uno a medio escribir. Lee el disco.
    pub fn mirar(&mut self) -> Vec<PathBuf> {
        let mut ahora = HashMap::new();
        for ruta in self.puestos.keys().cloned().chain(self.al_lado()) {
            if let Some(h) = huella(&ruta) {
                ahora.insert(ruta, h);
            }
        }
        let mut listos: Vec<PathBuf> = ahora
            .iter()
            .filter(|(r, h)| self.antes.get(*r) == Some(h))
            .filter(|(r, h)| self.puestos.get(*r) != Some(&Some(**h)))
            .map(|(r, _)| r.clone())
            .collect();
        listos.sort();
        listos.retain(|r| self.puestos.contains_key(r) || self.puestos.len() < MAX_NUEVOS);
        for ruta in &listos {
            self.puestos.insert(ruta.clone(), ahora.get(ruta).copied());
        }
        self.antes = ahora;
        listos
    }

    /// Los que llevan el nombre del vídeo, en su carpeta o en la de subtítulos.
    fn al_lado(&self) -> Vec<PathBuf> {
        let (Some(carpeta), Some(base)) = (self.video.parent(), self.video.file_stem()) else {
            return Vec::new();
        };
        let base = base.to_string_lossy().to_lowercase();
        let entradas = |c: &Path| {
            std::fs::read_dir(c)
                .into_iter()
                .flatten()
                .flatten()
                .take(MAX_ENTRADAS)
        };
        let mut rutas = Vec::new();
        for e in entradas(carpeta) {
            let nombre = e.file_name().to_string_lossy().to_lowercase();
            // `file_type` no sigue los enlaces: una carpeta enlazada no cuenta.
            if CARPETAS.contains(&nombre.as_str()) && e.file_type().is_ok_and(|t| t.is_dir()) {
                rutas.extend(entradas(&e.path()).map(|e| e.path()));
            } else {
                rutas.push(e.path());
            }
        }
        // Con su índice al lado, un «.sub» son imágenes de un DVD.
        let indices: HashSet<PathBuf> = rutas
            .iter()
            .filter(|r| r.extension().is_some_and(|e| e.eq_ignore_ascii_case("idx")))
            .map(|r| r.with_extension(""))
            .collect();
        rutas.retain(|r| {
            let es_de_imagenes = r.extension().is_some_and(|e| e.eq_ignore_ascii_case("sub"))
                && indices.contains(&r.with_extension(""));
            es_de_subtitulos(r)
                && !es_de_imagenes
                && r.file_name().is_some_and(|n| {
                    !self.ignorados.contains(n)
                        && lleva_el_nombre(&n.to_string_lossy().to_lowercase(), &base)
                })
        });
        rutas
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_que_no_estan_en_unicode_se_leen_en_lo_que_parecen_o_en_lo_que_se_diga() {
        let base = std::env::temp_dir().join(format!("undaload-letras-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let ruta = base.join("ruso.srt");
        // «Привет, как дела» en windows-1251.
        let ruso = b"\xcf\xf0\xe8\xe2\xe5\xf2, \xea\xe0\xea \xe4\xe5\xeb\xe0";
        let frase = [
            b"1\n00:00:01,000 --> 00:00:02,000\n".as_slice(),
            ruso,
            b"\n",
        ]
        .concat();
        std::fs::write(&ruta, &frase).expect("escribe");
        let solo = leer(&ruta, None).expect("se lee");
        assert!(solo.texto.contains("Привет, как дела"), "{}", solo.texto);
        assert_eq!(solo.codificacion.as_deref(), Some("windows-1251"));
        let mal = leer(&ruta, Some("windows-1252")).expect("se lee");
        assert!(mal.texto.contains("Ïðèâåò"), "{}", mal.texto);
        // En Unicode no hay nada que elegir.
        std::fs::write(&ruta, "1\n00:00:01,000 --> 00:00:02,000\n¿Qué?\n").expect("escribe");
        let bien = leer(&ruta, Some("windows-1251")).expect("se lee");
        assert!(bien.texto.contains("¿Qué?") && bien.codificacion.is_none());
        std::fs::write(&ruta, "esto es una carta").expect("escribe");
        assert!(leer(&ruta, None).is_err());
        // Los que el reproductor no entiende le llegan en SRT.
        let otro = base.join("peli.smi");
        std::fs::write(
            &otro,
            b"<SAMI><SYNC Start=1000><P>\xbfQu\xe9 ma\xf1ana?<SYNC Start=2000><P>&nbsp;",
        )
        .expect("escribe");
        let hay = leer(&otro, None).expect("se lee");
        assert_eq!(hay.extension, "srt");
        assert!(
            hay.texto
                .starts_with("1\n00:00:01,000 --> 00:00:02,000\n¿Qué mañana?\n"),
            "{}",
            hay.texto
        );
        assert!(es_de_subtitulos(&otro) && !va_tal_cual(&otro));
        std::fs::remove_dir_all(&base).expect("limpia");
    }

    #[test]
    fn se_ven_los_que_llegan_y_los_que_cambian_cuando_estan_quietos() {
        let base = std::env::temp_dir().join(format!("undaload-sueltos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Subs")).expect("carpeta");
        let en = |nombre: &str| base.join(nombre);
        let escribir = |nombre: &str, que: &str| std::fs::write(en(nombre), que).expect("escribe");
        escribir("Peli.mkv", "vídeo");
        escribir("Peli.es.srt", "uno");
        escribir("Otra.es.srt", "de otro vídeo");
        escribir("Peli.fr.srt", "no se quiso bajar");
        escribir("Peli2.es.srt", "de la segunda parte");
        escribir("Peli.txt", "no son subtítulos");
        std::os::unix::fs::symlink("/etc/hosts", en("Peli.enlace.srt")).expect("enlace");
        let ignorados = HashSet::from([OsString::from("Peli.fr.srt")]);
        let mut v = Vigia::nuevo(&en("Peli.mkv"), vec![en("Peli.es.srt")], ignorados);
        assert!(v.mirar().is_empty());
        assert!(v.mirar().is_empty(), "el que ya está puesto no se repite");

        escribir("Subs/PELI.en.ass", "a me");
        assert!(
            v.mirar().is_empty(),
            "recién llegado aún puede estar a medias"
        );
        escribir("Subs/PELI.en.ass", "a medias no, entero");
        assert!(v.mirar().is_empty());
        assert_eq!(v.mirar(), [en("Subs/PELI.en.ass")]);
        assert!(v.mirar().is_empty());

        escribir("Peli.es.srt", "corregido");
        assert!(v.mirar().is_empty());
        assert_eq!(v.mirar(), [en("Peli.es.srt")]);
        std::fs::remove_file(en("Peli.es.srt")).expect("borra");
        assert!(v.mirar().is_empty() && v.mirar().is_empty());
        std::fs::remove_dir_all(&base).expect("limpia");
    }
}

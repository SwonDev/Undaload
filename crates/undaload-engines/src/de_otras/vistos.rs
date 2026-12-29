//! Por dónde se iba en mpv, IINA, VLC y Kodi, y lo que este último da por visto.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use md5::{Digest as _, Md5};

use super::base::Copia;
use super::plist::{self, Valor};
use super::{App, DeUna, MAXIMO, Punto, Que, Visto, entero};
use crate::Result;

/// De 1970 a 2001, que es desde donde cuenta macOS.
pub(super) const DESDE_2001: i64 = 978_307_200;
/// Lo que mide como mucho lo que apunta mpv de un archivo.
const MAX_APUNTE: u64 = 64 << 10;

/// Con qué apunta mpv cada archivo: la huella de su ruta o, si se le ha dicho, la de su nombre.
pub(super) struct Huellas(HashMap<String, PathBuf>);

impl Huellas {
    pub(super) fn de(conocidos: &[PathBuf]) -> Self {
        use std::os::unix::ffi::OsStrExt as _;
        let mut suyas = HashMap::with_capacity(conocidos.len() * 2);
        for ruta in conocidos {
            let nombre = ruta.file_name().unwrap_or_default();
            // Dos que se llamen igual no se distinguen por el nombre: vale el primero.
            suyas
                .entry(huella(nombre.as_bytes()))
                .or_insert_with(|| ruta.clone());
        }
        for ruta in conocidos {
            suyas.insert(huella(ruta.as_os_str().as_bytes()), ruta.clone());
        }
        Self(suyas)
    }
}

pub(super) fn huella(b: &[u8]) -> String {
    Md5::digest(b).iter().map(|x| format!("{x:02X}")).collect()
}

/// ¿Hay algo dentro?
pub(super) fn con_algo(carpeta: &Path) -> bool {
    std::fs::read_dir(carpeta).is_ok_and(|mut d| d.next().is_some())
}

/// Dónde los guarda mpv: la de ahora y la de antes.
pub(super) fn carpetas_de_mpv(casa: &Path) -> [PathBuf; 2] {
    [
        casa.join(".local/state/mpv/watch_later"),
        casa.join(".config/mpv/watch_later"),
    ]
}

fn de_iina(soporte: &Path) -> PathBuf {
    soporte.join("com.colliderli.iina")
}

pub(super) fn puntos_de_iina(soporte: &Path) -> PathBuf {
    de_iina(soporte).join("watch_later")
}

pub(super) fn mpv(casa: &Path, huellas: &Huellas) -> DeUna {
    let mut suyo = DeUna::nueva(App::Mpv);
    for carpeta in carpetas_de_mpv(casa) {
        apuntes(&carpeta, huellas, &HashMap::new(), &mut suyo);
    }
    suyo
}

/// Lo que dice el historial de IINA de cada vídeo, por su huella: dónde está, cuánto dura y cuándo se vio.
type Historial = HashMap<String, (PathBuf, Option<f64>, i64)>;

pub(super) fn iina(soporte: &Path, huellas: &Huellas) -> DeUna {
    let historial = entero(&de_iina(soporte).join("history.plist"))
        .and_then(|b| plist::leer(&b))
        .map(|v| historial(&v))
        .unwrap_or_default();
    let mut suyo = DeUna::nueva(App::Iina);
    apuntes(&puntos_de_iina(soporte), huellas, &historial, &mut suyo);
    suyo
}

fn historial(todo: &Valor) -> Historial {
    let objetos = todo.de("$objects").map(Valor::lista).unwrap_or_default();
    let seguir = |v: Option<&'_ Valor>| -> Option<Valor> {
        match v? {
            Valor::Enlace(i) => objetos.get(*i).cloned(),
            otro => Some(otro.clone()),
        }
    };
    let mut salen = Historial::new();
    for uno in objetos {
        let Some(md5) = seguir(uno.de("IINAPHMpvmd5")) else {
            continue;
        };
        let url = seguir(uno.de("IINAPHUrl")).and_then(|u| seguir(u.de("NS.relative")));
        let ruta = url.as_ref().and_then(Valor::texto).and_then(ruta_de_url);
        let (Some(md5), Some(ruta)) = (md5.texto(), ruta) else {
            continue;
        };
        let dura = seguir(uno.de("IINAPHDuration")).and_then(|d| d.numero());
        let fecha = seguir(uno.de("IINAPHDate")).and_then(|f| f.de("NS.time")?.numero());
        let cuando = fecha.map_or(0, |f| f as i64 + DESDE_2001);
        salen.insert(
            md5.to_uppercase(),
            (ruta, dura.filter(|d| *d > 0.0), cuando),
        );
    }
    salen
}

/// Lee lo que mpv apunta de cada archivo que se deja a medias: uno por cada uno, y su nombre es una huella.
fn apuntes(carpeta: &Path, huellas: &Huellas, historial: &Historial, suyo: &mut DeUna) {
    let Ok(dentro) = std::fs::read_dir(carpeta) else {
        return;
    };
    for uno in dentro.flatten().take(MAXIMO) {
        let Ok(m) = uno.metadata() else { continue };
        if !m.is_file() || m.len() > MAX_APUNTE {
            continue;
        }
        let Ok(b) = std::fs::read(uno.path()) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&b);
        // Los de las carpetas por las que se pasó no dicen por dónde se iba.
        let Some(segundo) = texto
            .lines()
            .find_map(|l| l.strip_prefix("start="))
            .and_then(|n| n.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.0)
        else {
            continue;
        };
        let clave = uno.file_name().to_string_lossy().to_uppercase();
        let escrita = texto
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("# "))
            .filter(|r| r.starts_with('/'))
            .map(PathBuf::from);
        let de_cuando = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let sabida = historial.get(&clave);
        let ruta = huellas
            .0
            .get(&clave)
            .cloned()
            .or_else(|| sabida.map(|(r, _, _)| r.clone()))
            .or(escrita);
        match ruta {
            Some(ruta) => suyo.puntos.push(Punto {
                ruta,
                segundo,
                duracion: sabida.and_then(|(_, d, _)| *d),
                cuando: de_cuando,
            }),
            None => suyo.sin_reconocer += 1,
        }
    }
}

/// Dónde está lo que dice una dirección `file://`.
pub(super) fn ruta_de_url(url: &str) -> Option<PathBuf> {
    let resto = url.strip_prefix("file://")?;
    let resto = resto.strip_prefix("localhost").unwrap_or(resto);
    if !resto.starts_with('/') {
        return None;
    }
    let mut b = resto.bytes();
    let mut sale = Vec::with_capacity(resto.len());
    while let Some(x) = b.next() {
        if x == b'%' {
            let cifra = |x: Option<u8>| char::from(x?).to_digit(16);
            let (alto, bajo) = (cifra(b.next())?, cifra(b.next())?);
            sale.push((alto * 16 + bajo) as u8);
        } else {
            sale.push(x);
        }
    }
    (!sale.contains(&0)).then(|| PathBuf::from(OsString::from_vec(sale)))
}

pub(super) fn ajustes_de_vlc(casa: &Path) -> PathBuf {
    casa.join("Library/Preferences/org.videolan.vlc.plist")
}

/// VLC recuerda por dónde se iba en los treinta últimos, dentro de sus ajustes. No dice cuándo: solo en qué orden.
pub(super) fn vlc(casa: &Path) -> Result<DeUna> {
    let ruta = ajustes_de_vlc(casa);
    let ajustes = plist::leer(&entero(&ruta)?)?;
    let escrito = ruta.metadata()?.modified()?;
    let ultimo = escrito
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let orden: Vec<&str> = ajustes
        .de("recentlyPlayedMediaList")
        .map(Valor::lista)
        .unwrap_or_default()
        .iter()
        .filter_map(Valor::texto)
        .collect();
    let mut suyo = DeUna::nueva(App::Vlc);
    if let Some(Valor::Dic(puntos)) = ajustes.de("recentlyPlayedMedia") {
        for (url, segundo) in puntos {
            let (Some(ruta), Some(segundo)) = (ruta_de_url(url), segundo.numero()) else {
                continue;
            };
            let detras = orden
                .iter()
                .position(|u| u == url)
                .map_or(orden.len(), |i| orden.len() - 1 - i);
            suyo.puntos.push(Punto {
                ruta,
                segundo,
                duracion: None,
                cuando: ultimo - detras as i64,
            });
        }
    }
    suyo.puntos.sort_by_key(|p| std::cmp::Reverse(p.cuando));
    Ok(suyo)
}

/// La de la última versión que se ha usado: Kodi deja también las de antes.
pub(super) fn base_de_kodi(soporte: &Path) -> Option<PathBuf> {
    let dentro = std::fs::read_dir(soporte.join("Kodi/userdata/Database")).ok()?;
    let suyas = dentro.flatten().filter_map(|e| {
        let nombre = e.file_name();
        let version = nombre
            .to_str()?
            .strip_prefix("MyVideos")?
            .strip_suffix(".db")?;
        Some((version.parse::<u32>().ok()?, e.path()))
    });
    suyas.max().map(|(_, ruta)| ruta)
}

pub(super) fn kodi(soporte: &Path) -> Result<DeUna> {
    let mut suyo = DeUna::nueva(App::Kodi);
    let Some(ruta) = base_de_kodi(soporte) else {
        return Ok(suyo);
    };
    let base = Copia::de(&ruta)?;
    let mut consulta = base.db.prepare(
        "SELECT p.strPath, f.strFilename, COALESCE(f.playCount, 0),
                CAST(COALESCE(strftime('%s', f.lastPlayed, 'utc'), 0) AS INTEGER),
                b.timeInSeconds, b.totalTimeInSeconds
         FROM files f JOIN path p ON p.idPath = f.idPath
         LEFT JOIN bookmark b ON b.idFile = f.idFile AND b.type = 1
         WHERE f.playCount > 0 OR b.timeInSeconds > 0
         ORDER BY f.lastPlayed DESC LIMIT ?1",
    )?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok((
            f.get::<_, Option<String>>(0)?.unwrap_or_default(),
            f.get::<_, Option<String>>(1)?.unwrap_or_default(),
            f.get::<_, i64>(2)?,
            f.get::<_, i64>(3)?,
            f.get::<_, Option<f64>>(4)?,
            f.get::<_, Option<f64>>(5)?,
        ))
    })?;
    for fila in filas {
        let (carpeta, nombre, veces, cuando, segundo, dura) = fila?;
        // De un disco, una lista o un servidor no se sabe el archivo; de lo que estaba en la red, solo el nombre.
        if nombre.is_empty() || nombre.contains("://") {
            continue;
        }
        let ruta = if carpeta.starts_with('/') {
            Path::new(&carpeta).join(&nombre)
        } else {
            PathBuf::from(&nombre)
        };
        if veces > 0 {
            suyo.vistos.push(Visto {
                que: Que::Archivo(ruta.clone()),
                cuando,
            });
        }
        if let Some(segundo) = segundo.filter(|s| *s > 0.0) {
            suyo.puntos.push(Punto {
                ruta,
                segundo,
                duracion: dura.filter(|d| *d > 0.0),
                cuando,
            });
        }
    }
    Ok(suyo)
}

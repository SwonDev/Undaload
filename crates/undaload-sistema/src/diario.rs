//! Diario de fallos: el detalle técnico se apunta aquí y a la pantalla llega una frase en español.
//! No se apunta nada personal: ni direcciones, rutas, nombres, correos, IP o claves.

use std::fmt::Display;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Lo que puede ocupar antes de pasar a `diario.1.txt`, que sustituye al anterior.
const TOPE: u64 = 256 * 1024;
/// Lo más largo de un apunte.
const LINEA: usize = 400;

static DONDE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Lo apuntado hace poco: un fallo que se repite cada pocos segundos taparía a los demás.
static HACE_POCO: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
const REPETIR: Duration = Duration::from_secs(10 * 60);
/// Cuántos distintos se recuerdan.
const RECORDADOS: usize = 32;

/// ¿Es nuevo, o hace ya un rato que se apuntó?
fn toca(dicho: &str) -> bool {
    let mut hace_poco = HACE_POCO.lock().unwrap_or_else(PoisonError::into_inner);
    hace_poco.retain(|(_, cuando)| cuando.elapsed() < REPETIR);
    if hace_poco.iter().any(|(d, _)| d == dicho) {
        return false;
    }
    if hace_poco.len() == RECORDADOS {
        hace_poco.remove(0);
    }
    hace_poco.push((dicho.to_owned(), Instant::now()));
    true
}

/// Desde ahora los apuntes van a `diario.txt` dentro de `carpeta`. Sin llamarla no se escribe nada.
pub fn abrir(carpeta: &Path) {
    *DONDE.lock().unwrap_or_else(PoisonError::into_inner) = Some(carpeta.join("diario.txt"));
}

thread_local! {
    /// Lo que se apunta en este hilo mientras alguien lo recoge.
    static RECOGIDO: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Hace algo y dice lo que ha apuntado desde este mismo hilo: con eso las pruebas saben que un fallo no se ha
/// callado, sin compartir el archivo.
#[doc(hidden)]
pub fn recoger(hacer: impl FnOnce()) -> Vec<String> {
    RECOGIDO.set(Some(Vec::new()));
    hacer();
    RECOGIDO.take().unwrap_or_default()
}

/// Apunta un fallo de `parte` (una palabra: «torrents», «asistente»). El mismo, una vez cada diez minutos.
pub fn anotar(parte: &str, detalle: impl Display) {
    RECOGIDO.with_borrow_mut(|r| {
        if let Some(r) = r {
            r.push(format!("{parte}: {}", limpio(&detalle.to_string())));
        }
    });
    let donde = DONDE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(archivo) = donde.as_ref() else {
        return;
    };
    let segundos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dicho = format!("{parte}: {}", limpio(&detalle.to_string()));
    if !toca(&dicho) {
        return;
    }
    let linea = format!("{segundos} {dicho}\n");
    if crate::ventana::es_aqui() {
        // Pasa pocas veces: no merece tener siempre un hilo esperando.
        let archivo = archivo.clone();
        let hilo = std::thread::Builder::new().name("diario".to_owned());
        let _ = hilo.spawn(move || escribir(&archivo, &linea));
    } else {
        escribir(archivo, &linea);
    }
}

fn escribir(archivo: &Path, linea: &str) {
    /// Dos a la vez podrían guardar aparte el mismo.
    static TURNO: Mutex<()> = Mutex::new(());
    let _turno = TURNO.lock().unwrap_or_else(PoisonError::into_inner);
    if std::fs::metadata(archivo).is_ok_and(|m| m.len() > TOPE) {
        let _ = std::fs::rename(archivo, archivo.with_extension("1.txt"));
    }
    // Si no se puede apuntar no hay nada mejor que hacer: la persona ya tiene su frase.
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(archivo) {
        let _ = f.write_all(linea.as_bytes());
    }
}

/// Lo dicen los discos en FAT, como muchos pendrives.
pub const NO_LO_ADMITE: &str = "Ese disco no admite archivos de más de 4 GB: usa otro";

/// Lo que se le dice a la persona cuando falla el disco o la conexión, según su clase.
#[must_use]
pub fn del_disco(clase: ErrorKind) -> &'static str {
    match clase {
        ErrorKind::NotFound => "No se encuentra el archivo o la carpeta",
        ErrorKind::PermissionDenied => "Sin permiso para acceder al archivo o la carpeta",
        ErrorKind::AlreadyExists => "Ya existe un archivo con ese nombre",
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "No queda espacio en el disco",
        ErrorKind::ReadOnlyFilesystem => "El disco es de solo lectura",
        ErrorKind::FileTooLarge => NO_LO_ADMITE,
        ErrorKind::TimedOut => "Ha tardado demasiado",
        ErrorKind::ConnectionRefused
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected
        | ErrorKind::BrokenPipe
        | ErrorKind::UnexpectedEof => "Se cortó la conexión",
        ErrorKind::HostUnreachable => "No hay conexión con ese equipo",
        ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown => "Este Mac no tiene red",
        ErrorKind::AddrInUse => "Otra aplicación está usando ese puerto",
        ErrorKind::InvalidData => "El archivo está dañado",
        ErrorKind::InvalidFilename => "El nombre del archivo no es válido",
        ErrorKind::ResourceBusy => "El archivo está en uso",
        _ => "No se pudo leer o escribir en el disco",
    }
}

/// El texto sin lo que pueda identificar a alguien o lo que descarga.
#[must_use]
pub fn limpio(texto: &str) -> String {
    let sin_nombres = sin_entrecomillados(texto);
    let mut palabras = Vec::new();
    // Tras una ruta, lo que sigue hasta el signo que la cierra puede ser parte de su nombre.
    let mut en_ruta = false;
    for palabra in sin_nombres.split_whitespace() {
        let cierra = palabra.ends_with([':', ',', ';', ')']);
        if en_ruta {
            en_ruta = !cierra;
            continue;
        }
        let sustituta = if palabra.contains("://") || palabra.starts_with("magnet:") {
            Some("<dirección>")
        } else if palabra.contains(['/', '\\']) {
            en_ruta = !cierra;
            Some("<ruta>")
        } else if palabra.contains('@') {
            Some("<correo>")
        } else if es_ip(palabra) {
            Some("<ip>")
        } else if es_archivo(palabra) {
            Some("<archivo>")
        } else if palabra
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t.len() >= 16)
        {
            Some("<clave>")
        } else {
            None
        };
        palabras.push(sustituta.unwrap_or(palabra));
    }
    palabras.join(" ").chars().take(LINEA).collect()
}

/// Los nombres suelen ir entre comillas: fuera con su contenido.
fn sin_entrecomillados(texto: &str) -> String {
    let mut salida = String::new();
    let mut cierre = None;
    let mut anterior = ' ';
    for c in texto.chars() {
        match cierre {
            Some(fin) if c == fin => cierre = None,
            Some(_) => {}
            None => {
                let abre = match c {
                    '«' => Some('»'),
                    '“' => Some('”'),
                    '"' | '`' => Some(c),
                    // Un apóstrofo dentro de una palabra no abre nada.
                    '\'' if !anterior.is_alphanumeric() => Some('\''),
                    _ => None,
                };
                if let Some(fin) = abre {
                    cierre = Some(fin);
                    salida.push_str("<nombre>");
                } else {
                    salida.push(c);
                }
            }
        }
        anterior = c;
    }
    salida
}

fn es_ip(palabra: &str) -> bool {
    let limpia = palabra.trim_matches(|c: char| !c.is_ascii_hexdigit() && c != '.' && c != ':');
    let puntos = limpia.split(['.']).count() >= 4
        && limpia
            .split(['.', ':'])
            .all(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
    puntos || limpia.matches(':').count() >= 3
}

fn es_archivo(palabra: &str) -> bool {
    const EXTENSIONES: [&str; 14] = [
        "mkv", "mp4", "avi", "mp3", "flac", "epub", "pdf", "zip", "rar", "iso", "dmg", "torrent",
        "srt", "exe",
    ];
    palabra
        .trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
        .rsplit_once('.')
        .is_some_and(|(nombre, ext)| {
            !nombre.is_empty() && EXTENSIONES.contains(&ext.to_ascii_lowercase().as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_queda_nada_personal() {
        for (entra, sale) in [
            (
                "GET https://privado.example/announce?passkey=abc123 falló",
                "GET <dirección> falló",
            ),
            (
                "no se abre /Users/ana/Downloads/Mi boda 2019.mp4: permiso denegado",
                "no se abre <ruta> permiso denegado",
            ),
            (
                "error con «Mi película» de ana@example.org",
                "error con <nombre> de <correo>",
            ),
            (
                "conexión a 192.168.1.20:6881 rechazada",
                "conexión a <ip> rechazada",
            ),
            ("falta Sintel.2010.mkv aquí", "falta <archivo> aquí"),
            (
                "clave 0123456789abcdef0123456789abcdef mala",
                "clave <clave> mala",
            ),
            (
                "couldn't connect (os error 61)",
                "couldn't connect (os error 61)",
            ),
        ] {
            assert_eq!(limpio(entra), sale, "{entra}");
        }
    }

    #[test]
    fn se_apunta_con_tope_y_solo_si_se_abrio() {
        let carpeta = std::env::temp_dir().join(format!("undaload-diario-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        abrir(&carpeta);
        anotar("prueba", "no se abre /Users/ana/x");
        let archivo = carpeta.join("diario.txt");
        let texto = std::fs::read_to_string(&archivo).expect("diario");
        assert!(texto.ends_with("prueba: no se abre <ruta>\n"), "{texto}");
        for _ in 0..50 {
            anotar("prueba", "no se abre /Users/ana/x");
        }
        let otra = std::fs::read_to_string(&archivo).expect("diario");
        assert_eq!(otra, texto, "el mismo, una sola vez");
        std::fs::write(&archivo, vec![b'x'; TOPE as usize + 1]).expect("lleno");
        anotar("prueba", "otro");
        assert!(carpeta.join("diario.1.txt").exists());
        assert!(std::fs::metadata(&archivo).expect("nuevo").len() < TOPE);
        *DONDE.lock().unwrap_or_else(PoisonError::into_inner) = None;
        std::fs::remove_dir_all(&carpeta).expect("limpieza");
    }
}

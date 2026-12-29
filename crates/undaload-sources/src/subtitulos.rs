//! Subtítulos de fuera, con la cuenta de la persona en los sitios que haya para buscarlos.
//!
//! Solo se pregunta cuando ella lo pide o lo ha dejado puesto. Sale lo justo: el título, el número de episodio, los
//! idiomas y, a quien la entiende, la huella con la que se reconoce el archivo exacto. Lo que llega es texto de
//! cualquiera: se mide, se comprueba que son subtítulos y se vuelve a escribir en UTF-8.

use std::io::{Seek, SeekFrom};
use std::time::Duration;

use crate::cuentas::{Clave, Sitio};
use crate::net::HttpTransport;

/// Lo que se espera a una respuesta.
pub const PLAZO: Duration = Duration::from_secs(25);
/// Lo más que ocupa una respuesta de búsqueda.
pub const MAX_LISTA: usize = 4 * 1024 * 1024;
/// Lo más que ocupan unos subtítulos, y el paquete de una temporada.
const MAX_TEXTO: usize = 4 * 1024 * 1024;
/// Los que se enseñan.
const MAX_HALLADOS: usize = 60;
/// Trozo del principio y del final del archivo que entra en su huella.
const TROZO: u64 = 64 * 1024;

/// Lo que se busca.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pedido {
    /// Cómo se llama la obra.
    pub titulo: String,
    pub año: Option<u16>,
    /// Temporada y episodio.
    pub episodio: Option<(u32, u32)>,
    /// El archivo exacto, por su huella.
    pub huella: Option<String>,
    /// Nombre del archivo, sin su extensión: sirve para saber cuáles se hicieron para él.
    pub nombre: String,
    /// En qué idiomas, por orden de preferencia: «es», «en».
    pub idiomas: Vec<String>,
}

/// Unos subtítulos que se pueden bajar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallado {
    pub sitio: Sitio,
    /// «es», «en».
    pub idioma: String,
    /// Es español de América.
    pub de_america: bool,
    /// De dónde es, si el sitio lo distingue: «pt-br», «zh-tw».
    pub variante: Option<String>,
    /// Para qué copia se hicieron, como lo escribió quien los subió.
    pub para: String,
    /// Son de este mismo archivo: van a su hora.
    pub exactos: bool,
    /// Dicen también los ruidos.
    pub para_sordos: bool,
    /// Solo lo que se habla en otro idioma.
    pub forzados: bool,
    /// Los tradujo una máquina.
    pub automaticos: bool,
    /// Veces que se han bajado.
    pub bajadas: u64,
    /// Vienen con los de toda la temporada.
    pub paquete: bool,
    parecido: usize,
}

const SIN_SITIO: &str = "Aún no hay dónde buscar subtítulos";

/// Pregunta a un sitio.
///
/// # Errors
/// Si no contesta o no hay ninguno.
pub async fn buscar(
    _: &dyn HttpTransport,
    _: Sitio,
    _: &Clave,
    _: &Pedido,
) -> Result<Vec<Hallado>, String> {
    Err(SIN_SITIO.to_owned())
}

/// Trae uno de los hallados.
///
/// # Errors
/// Si no se puede bajar o no hay de dónde.
pub async fn bajar(
    _: &dyn HttpTransport,
    _: &Clave,
    _: &Hallado,
    _: Option<(u32, u32)>,
) -> Result<Bajado, String> {
    Err(SIN_SITIO.to_owned())
}

/// Lo que ha llegado, ya comprobado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bajado {
    /// En UTF-8.
    pub texto: String,
    /// «srt», «ass» o «vtt».
    pub extension: &'static str,
    /// Las que quedan hoy, si el sitio lo dice.
    pub quedan: Option<u64>,
}

/// La huella con la que se reconoce un archivo: lo que mide y la suma de su principio y su final.
///
/// # Errors
/// Si no se puede leer o es demasiado pequeño.
pub fn huella(archivo: &mut (impl std::io::Read + Seek)) -> std::io::Result<String> {
    let mide = archivo.seek(SeekFrom::End(0))?;
    if mide < TROZO {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    let mut suma = mide;
    let mut trozo = vec![0; TROZO as usize];
    for desde in [0, mide - TROZO] {
        archivo.seek(SeekFrom::Start(desde))?;
        archivo.read_exact(&mut trozo)?;
        for ocho in trozo.as_chunks::<8>().0 {
            suma = suma.wrapping_add(u64::from_le_bytes(*ocho));
        }
    }
    Ok(format!("{suma:016x}"))
}

/// Lo mejor, primero: en su idioma, los de este archivo, los que no hizo una máquina, los de una copia parecida.
fn ordenar(hallados: &mut Vec<Hallado>, p: &Pedido) {
    hallados.retain(|h| p.idiomas.contains(&h.idioma));
    let puesto = |i: &String| p.idiomas.iter().position(|x| x == i);
    hallados.sort_by_key(|h| {
        (
            puesto(&h.idioma),
            !h.exactos,
            h.automaticos,
            h.forzados,
            std::cmp::Reverse(h.parecido),
            h.de_america,
            h.para_sordos,
            std::cmp::Reverse(h.bajadas),
        )
    });
    hallados.truncate(MAX_HALLADOS);
}

/// Junta lo de varios sitios con el mismo orden.
#[must_use]
pub fn juntar(listas: Vec<Vec<Hallado>>, p: &Pedido) -> Vec<Hallado> {
    let mut todos: Vec<Hallado> = listas.into_iter().flatten().collect();
    ordenar(&mut todos, p);
    todos
}

/// Mira que sean subtítulos de texto y los deja en UTF-8. Dice también de qué clase son.
///
/// # Errors
/// Con lo que hay que decirle a la persona si no lo son.
pub fn comprobar(bytes: &[u8]) -> Result<(String, &'static str), String> {
    comprobar_en(bytes, "windows-1252")
}

/// Como [`comprobar`], y los que no están en Unicode se leen en la `codificacion` que se diga, por su nombre de
/// la web: «windows-1251», «Shift_JIS».
///
/// # Errors
/// Los mismos.
pub fn comprobar_en(bytes: &[u8], codificacion: &str) -> Result<(String, &'static str), String> {
    let texto = descifrar(bytes, codificacion)?;
    let extension = clase(&texto).ok_or(NO)?;
    Ok((texto, extension))
}

const NO: &str = "Lo que ha llegado no son subtítulos";

/// El texto de unos subtítulos, sean de la clase que sean, con los saltos de línea de aquí.
///
/// # Errors
/// Si no es texto o no cabe.
pub fn descifrar(bytes: &[u8], codificacion: &str) -> Result<String, String> {
    if bytes.len() > MAX_TEXTO {
        return Err("Lo que ha llegado es demasiado grande para ser subtítulos".into());
    }
    let (codigo, marca) = encoding_rs::Encoding::for_bom(bytes).unwrap_or_else(|| {
        let suyo = if std::str::from_utf8(bytes).is_ok() {
            encoding_rs::UTF_8
        } else {
            encoding_rs::Encoding::for_label(codificacion.as_bytes())
                .unwrap_or(encoding_rs::WINDOWS_1252)
        };
        (suyo, 0)
    });
    let (texto, _) = codigo.decode_without_bom_handling(&bytes[marca..]);
    if texto.contains('\0') {
        return Err(NO.into());
    }
    Ok(texto.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Las que entiende cualquier reproductor, por lo que llevan dentro.
#[must_use]
pub fn clase(texto: &str) -> Option<&'static str> {
    let principio = texto.trim_start();
    Some(if principio.starts_with("WEBVTT") {
        "vtt"
    } else if principio.starts_with("[Script Info]") && texto.contains("\nDialogue:") {
        "ass"
    } else if texto.lines().take(60).any(|l| l.contains(" --> ")) {
        "srt"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn solo_pasan_subtitulos_de_texto_y_en_utf8() {
        assert!(comprobar(b"<html>Entra con tu cuenta</html>").is_err());
        assert!(comprobar(b"MZ\0\0 --> \0").is_err());
        let latino = b"1\r\n00:00:01,000 --> 00:00:02,000\r\n\xbfQu\xe9?\r\n";
        let (texto, extension) = comprobar(latino).expect("vale");
        assert!(texto.contains("¿Qué?\n") && extension == "srt");
        assert_eq!(comprobar(b"\xef\xbb\xbfWEBVTT\n\n").expect("vale").1, "vtt");
    }

    #[test]
    fn la_huella_es_lo_que_mide_mas_la_suma_de_los_extremos() {
        let mut bytes = vec![0; 200_000];
        bytes[0] = 1;
        bytes[199_992] = 2;
        // 200.000 + 1 + 2, en hexadecimal.
        assert_eq!(
            huella(&mut Cursor::new(&bytes)).expect("huella"),
            "0000000000030d43"
        );
        assert!(huella(&mut Cursor::new(&bytes[..100])).is_err());
    }
}

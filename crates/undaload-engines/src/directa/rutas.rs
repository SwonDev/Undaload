//! Saneamiento de nombres, rutas temporales, reservas y movimiento sin pisar archivos.

use std::path::{Path, PathBuf};

use reqwest::Url;
use undaload_sources::texto::cambia_el_sentido;

use super::{MAX_BYTES_NOMBRE, decodificar_porcentaje};

/// Ruta temporal `<nombre>.parcial` junto al destino final.
pub(crate) fn ruta_parcial_de(final_path: &Path) -> PathBuf {
    let mut nombre = final_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "descarga".to_owned());
    nombre.push_str(".parcial");
    match final_path.parent() {
        Some(padre) => padre.join(nombre),
        None => PathBuf::from(nombre),
    }
}

fn crear_nuevo(ruta: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(ruta)
        .map(drop)
}

/// Elige una ruta libre y se la queda creando su `.parcial`: dos descargas a la vez con el mismo
/// nombre no pueden acabar en el mismo archivo.
pub(super) fn reservar_ruta(carpeta: &Path, nombre: &str) -> std::io::Result<PathBuf> {
    loop {
        let ruta = ruta_sin_colision(carpeta, nombre);
        match crear_nuevo(&ruta_parcial_de(&ruta)) {
            Ok(()) => return Ok(ruta),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// Pone `origen` en `ruta`, que tiene que estar libre. El nombre se ocupa antes de mover, así que
/// nunca se sustituye algo que aparezca mientras tanto. También vale para una carpeta: solo ocupa el sitio de
/// otra vacía.
pub(crate) fn mover_a_libre(origen: &Path, ruta: &Path) -> std::io::Result<()> {
    if origen.symlink_metadata()?.is_dir() {
        std::fs::create_dir(ruta)?;
        return std::fs::rename(origen, ruta).inspect_err(|_| {
            let _ = std::fs::remove_dir(ruta);
        });
    }
    crear_nuevo(ruta)?;
    std::fs::rename(origen, ruta).inspect_err(|_| {
        // Lo que se apartó está vacío: con algo dentro, es de otro.
        if ruta.symlink_metadata().is_ok_and(|m| m.len() == 0) {
            let _ = std::fs::remove_file(ruta);
        }
    })
}

/// Mueve `origen` a `carpeta` con ese nombre, o con otro parecido si está cogido.
pub(crate) fn mover_sin_pisar(
    origen: &Path,
    carpeta: &Path,
    nombre: &str,
) -> std::io::Result<PathBuf> {
    loop {
        let ruta = ruta_sin_colision(carpeta, nombre);
        match mover_a_libre(origen, &ruta) {
            Ok(()) => return Ok(ruta),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// Como [`mover_sin_pisar`], para cambiar el nombre de un archivo en su carpeta. Cambiar solo
/// mayúsculas no choca consigo mismo, aunque para el disco sean el mismo nombre.
pub(crate) fn cambiar_nombre(antes: &Path, nombre: &str) -> std::io::Result<PathBuf> {
    let carpeta = antes.parent().unwrap_or(Path::new("/"));
    let suyo = antes.file_name().unwrap_or_default().to_string_lossy();
    let ruta = carpeta.join(nombre);
    if suyo.to_lowercase() == nombre.to_lowercase() && !es_otro(antes, &ruta) {
        std::fs::rename(antes, &ruta)?;
        return Ok(ruta);
    }
    mover_sin_pisar(antes, carpeta, nombre)
}

/// ¿Hay en `ruta` algo que no es `antes`? En un disco que distingue mayúsculas, «A» y «a» son dos archivos.
pub(crate) fn es_otro(antes: &Path, ruta: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let cual = |r: &Path| r.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
    cual(ruta).is_some_and(|hay| Some(hay) != cual(antes))
}

/// Elige una ruta en `carpeta` que no pise archivos ni `.parcial` existentes.
fn ruta_sin_colision(carpeta: &Path, nombre: &str) -> PathBuf {
    let limpio = sanear_nombre(nombre);
    let candidato = carpeta.join(&limpio);
    if !candidato.exists() && !ruta_parcial_de(&candidato).exists() {
        return candidato;
    }
    let (stem, ext) = dividir_extension(&limpio);
    for n in 2..10_000u32 {
        let sufijo = match ext {
            Some(e) => format!("-{n}.{e}"),
            None => format!("-{n}"),
        };
        let max_stem = MAX_BYTES_NOMBRE.saturating_sub(sufijo.len());
        let stem_cortado = recortar_utf8(stem, max_stem);
        let nuevo = format!("{stem_cortado}{sufijo}");
        let ruta = carpeta.join(nuevo);
        if !ruta.exists() && !ruta_parcial_de(&ruta).exists() {
            return ruta;
        }
    }
    carpeta.join(format!("descarga-{}", std::process::id()))
}

/// Nombre de archivo o de carpeta que ha escrito la persona, listo para el disco. Nada si no queda
/// ninguno: «AC/DC» es un nombre y no una ruta, así que las barras se cambian por guiones.
#[must_use]
pub fn nombre_elegido(escrito: &str) -> Option<String> {
    let sin_barras = escrito
        .trim()
        .replace(": ", " - ")
        .replace(['/', '\\', ':'], "-");
    if !sin_barras.contains(char::is_alphanumeric) {
        return None;
    }
    let limpio = sanear_nombre(&sin_barras);
    // Un punto al final no se ve y en otros sistemas no se admite.
    Some(limpio.trim_end_matches(['.', ' ']).to_owned())
}

/// Cómo se llama en el disco un vídeo que se titula así: el mismo que se enseña antes de bajarlo. Los signos
/// que no se admiten se cambian por otros que se leen igual de bien, y no por sus parecidos de ancho doble,
/// que es lo que hace `yt-dlp`.
#[must_use]
pub fn nombre_de_obra(titulo: &str) -> String {
    let normal: String = titulo
        .chars()
        .filter_map(|c| {
            Some(match c {
                '：' => ':',
                '？' => '?',
                '＊' => '*',
                '⧸' | '／' => '/',
                '⧹' | '＼' => '\\',
                '"' | '＂' => '\'',
                '<' | '>' | '＜' | '＞' => return None,
                '|' | '｜' => '-',
                otro => otro,
            })
        })
        .collect();
    let junto = normal.split_whitespace().collect::<Vec<_>>().join(" ");
    nombre_elegido(&junto).unwrap_or_else(|| "Vídeo".to_owned())
}

/// Sanea un nombre de archivo: sin rutas, sin ocultos, sin control y máximo 200 bytes UTF-8.
#[must_use]
pub fn sanear_nombre(crudo: &str) -> String {
    let base = crudo
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty() && *s != "." && *s != "..")
        .unwrap_or("");
    let mut limpio = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_control()
            || cambia_el_sentido(ch)
            || matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            continue;
        }
        limpio.push(ch);
    }
    let sin_oculto = limpio.trim().trim_start_matches('.').trim();
    let base_final = if sin_oculto.is_empty() {
        "descarga"
    } else {
        sin_oculto
    };
    if base_final.len() <= MAX_BYTES_NOMBRE {
        return base_final.to_owned();
    }
    let (stem, ext) = dividir_extension(base_final);
    match ext {
        Some(e) if e.len() + 1 < MAX_BYTES_NOMBRE => {
            let max_stem = MAX_BYTES_NOMBRE - (e.len() + 1);
            format!("{}.{e}", recortar_utf8(stem, max_stem))
        }
        _ => recortar_utf8(base_final, MAX_BYTES_NOMBRE).to_owned(),
    }
}

pub(super) fn dividir_extension(nombre: &str) -> (&str, Option<&str>) {
    match nombre.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 16 => {
            (stem, Some(ext))
        }
        _ => (nombre, None),
    }
}

fn recortar_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut fin = max_bytes;
    while fin > 0 && !s.is_char_boundary(fin) {
        fin -= 1;
    }
    &s[..fin]
}

pub(crate) fn nombre_desde_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let ultimo = parsed.path_segments()?.rfind(|s| !s.is_empty())?;
    let dec = decodificar_porcentaje(ultimo);
    (!dec.trim().is_empty()).then_some(dec)
}

pub(super) fn nombre_desde_content_disposition(header: &str) -> Option<String> {
    let campos = campos_de_cabecera(header);
    let de = |cual: &str| {
        let suyo = campos.iter().find(|(nombre, _)| nombre == cual)?;
        Some(suyo.1.trim()).filter(|v| !v.is_empty())
    };
    let codificado = de("filename*").and_then(|valor| {
        let (juego, texto) = match valor.split_once('\'') {
            Some((juego, resto)) => (juego, resto.split_once('\'').map_or(resto, |(_, t)| t)),
            None => ("utf-8", valor),
        };
        let leido = if juego.eq_ignore_ascii_case("iso-8859-1") {
            de_latin1(texto)
        } else {
            decodificar_porcentaje(texto)
        };
        // Con escapes que no son letras vale más el otro nombre, si lo hay.
        let vale = !leido.trim().is_empty() && !leido.contains('\u{fffd}');
        (vale || de("filename").is_none() && !leido.trim().is_empty()).then_some(leido)
    });
    codificado.or_else(|| {
        let suyo = de("filename")?.trim_matches('\'').trim();
        (!suyo.is_empty()).then(|| suyo.to_owned())
    })
}

/// Lo escrito con escapes de ISO-8859-1, donde cada byte es una letra.
fn de_latin1(texto: &str) -> String {
    let bytes = texto.as_bytes();
    let (mut leido, mut i) = (String::new(), 0);
    while i < bytes.len() {
        let par = (bytes[i] == b'%')
            .then(|| texto.get(i + 1..i + 3))
            .flatten();
        if let Some(byte) = par.and_then(|p| u8::from_str_radix(p, 16).ok()) {
            leido.push(char::from(byte));
            i += 3;
        } else {
            leido.push(char::from(bytes[i]));
            i += 1;
        }
    }
    leido
}

/// Los `nombre=valor` de una cabecera. Un punto y coma entre comillas es del valor, y no separa nada.
fn campos_de_cabecera(cabecera: &str) -> Vec<(String, String)> {
    let (mut campos, mut valor) = (Vec::new(), String::new());
    let (mut nombre, mut entre_comillas) = (None::<String>, false);
    let mut letras = cabecera.chars().peekable();
    loop {
        match letras.next() {
            // Solo escapa comillas y barras: en «C:\\cosas» las barras son de la ruta.
            Some('\\') if entre_comillas => {
                valor.extend(letras.next_if(|c| matches!(c, '"' | '\\')).or(Some('\\')));
            }
            Some('"') => entre_comillas = !entre_comillas,
            Some('=') if nombre.is_none() && !entre_comillas => {
                nombre = Some(std::mem::take(&mut valor).trim().to_ascii_lowercase());
            }
            Some(c) if c != ';' || entre_comillas => valor.push(c),
            fin => {
                let suyo = std::mem::take(&mut valor);
                if let Some(nombre) = nombre.take() {
                    campos.push((nombre, suyo));
                }
                if fin.is_none() {
                    return campos;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directa::pruebas::dir_temporal;

    #[test]
    fn sanear_nombre_quita_rutas_ocultos_control_y_tope_200() {
        assert_eq!(sanear_nombre("../../etc/passwd"), "passwd");
        assert_eq!(sanear_nombre("dir\\sub\\libro.epub"), "libro.epub");
        assert_eq!(sanear_nombre(".oculto"), "oculto");
        assert_eq!(sanear_nombre("..."), "descarga");
        assert_eq!(sanear_nombre("hola\x00\n.txt"), "hola.txt");
        // En el Finder se leería «fotoppa.jpg».
        assert_eq!(sanear_nombre("foto\u{202e}gpj.app"), "fotogpj.app");
        let largo = format!("{}.epub", "á".repeat(150));
        let saneado = sanear_nombre(&largo);
        assert!(saneado.len() <= MAX_BYTES_NOMBRE);
        assert!(saneado.ends_with(".epub"));
    }

    #[test]
    fn el_nombre_que_se_escribe_no_sale_de_su_carpeta() {
        let de = |t: &str| nombre_elegido(t);
        assert_eq!(de(" AC/DC: en vivo ").as_deref(), Some("AC-DC - en vivo"));
        assert_eq!(de("../../etc/passwd").as_deref(), Some("-..-etc-passwd"));
        assert_eq!(de(".oculto").as_deref(), Some("oculto"));
        assert_eq!(de("Fin...").as_deref(), Some("Fin"));
        assert_eq!(de("a\0b\nc").as_deref(), Some("abc"));
        assert_eq!(de("¿Qué?").as_deref(), Some("¿Qué"));
        for nada in ["", "  ", "..", "/", "?"] {
            assert_eq!(de(nada), None, "{nada:?}");
        }
        assert!(de(&"ñ".repeat(300)).is_some_and(|n| n.len() <= MAX_BYTES_NOMBRE));
    }

    #[test]
    fn un_titulo_se_guarda_con_signos_normales() {
        for (titulo, nombre) in [
            ("Caminandes 3: Llamigos", "Caminandes 3 - Llamigos"),
            ("Caminandes 3： Llamigos", "Caminandes 3 - Llamigos"),
            (
                "¿Qué es esto？ | Capítulo 1/2",
                "¿Qué es esto - Capítulo 1-2",
            ),
            ("Dice \"hola\"", "Dice 'hola'"),
            ("？？", "Vídeo"),
        ] {
            assert_eq!(nombre_de_obra(titulo), nombre);
            // Ya no cambia más: lo que se enseña es lo que queda.
            assert_eq!(
                sanear_nombre(&format!("{nombre}.mp4")),
                format!("{nombre}.mp4")
            );
        }
    }

    #[test]
    fn extrae_content_disposition_y_colision() {
        assert_eq!(
            nombre_desde_content_disposition("attachment; filename*=UTF-8''Don%20Quijote.epub")
                .as_deref(),
            Some("Don Quijote.epub")
        );
        assert_eq!(
            nombre_desde_content_disposition("attachment; filename=\"libro.pdf\"").as_deref(),
            Some("libro.pdf")
        );
        let dir = dir_temporal("colision");
        std::fs::write(dir.join("libro.epub"), b"existente").expect("write");
        let ruta = ruta_sin_colision(&dir, "libro.epub");
        assert_eq!(ruta, dir.join("libro-2.epub"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dos_a_la_vez_con_el_mismo_nombre_no_se_pisan() {
        let (origen, destino) = (dir_temporal("pisar"), dir_temporal("pisar-dest"));
        std::fs::create_dir_all(&origen).expect("origen");
        std::fs::create_dir_all(&destino).expect("destino");
        std::thread::scope(|hilos| {
            for i in 0..16 {
                let (origen, destino) = (&origen, &destino);
                hilos.spawn(move || {
                    let mio = origen.join(i.to_string());
                    std::fs::write(&mio, i.to_string()).expect("escribir");
                    let ruta = mover_sin_pisar(&mio, destino, "vídeo.mp4").expect("mover");
                    assert_eq!(std::fs::read_to_string(ruta).expect("leer"), i.to_string());
                    reservar_ruta(destino, "libro.epub").expect("reservar");
                });
            }
        });
        let contenidos: std::collections::HashSet<String> = std::fs::read_dir(&destino)
            .expect("listar")
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "mp4"))
            .map(|e| std::fs::read_to_string(e.path()).expect("leer"))
            .collect();
        assert_eq!(contenidos.len(), 16);
        let reservas = std::fs::read_dir(&destino).expect("listar").count() - 16;
        assert_eq!(reservas, 16);
        let _ = std::fs::remove_dir_all(&origen);
        let _ = std::fs::remove_dir_all(&destino);
    }
}

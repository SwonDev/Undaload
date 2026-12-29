//! Inspección ligera y de solo lectura de un archivo o carpeta ya descargados para aportar hechos
//! objetivos (tipo real por cabecera, listado acotado de contenido y extracto breve de `.nfo`) sin
//! seguir enlaces simbólicos, sin descargar archivos de iCloud, sin ejecutar nada y sin extraer
//! comprimidos.

use std::fs::{self, File};
use std::io::{BufReader, Read as _};
use std::os::macos::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use zip::unstable::read::ZipIterable;

use crate::politica::{TipoArchivo, cabecera_ejecutable};

/// Bytes que se leen del inicio de un archivo para reconocer su cabecera real.
const MAX_CABECERA: usize = 4096;
/// Tamaño máximo de un `.nfo` que se lee como dato no confiable.
const MAX_NFO_BYTES: u64 = 4096;
/// Caracteres máximos que se devuelven de un `.nfo`.
const MAX_NFO_CHARS: usize = 600;
/// Entradas máximas listadas en una carpeta o un comprimido ZIP.
const MAX_ENTRADAS: usize = 30;
/// Profundidad máxima al recorrer una carpeta.
const MAX_PROFUNDIDAD: usize = 2;
/// Máximo de archivos que se miran en una carpeta o en un comprimido, para que un programa no se esconda
/// detrás de muchos otros.
const MAX_MIRADOS: usize = 5_000;
/// Bytes máximos en un archivo ZIP cuyo directorio central se lee.
const MAX_ZIP_INSPECCION: u64 = 2 * 1024 * 1024 * 1024;
/// Offset estándar del marcador ISO-9660 `CD001`.
const OFFSET_ISO9660: u64 = 0x8001;

/// Una entrada vista dentro de una carpeta o un archivo ZIP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    /// Nombre relativo (sin rutas absolutas).
    pub nombre: String,
    /// Tamaño en bytes.
    pub tamano: u64,
}

/// Hechos ligeros obtenidos de disco para la comprobación asistida.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inspeccion {
    /// Tipo deducido de los primeros bytes (o `"Carpeta"` si es un directorio).
    pub tipo_real: Option<String>,
    /// Categoría según la extensión del nombre.
    pub tipo_extension: Option<&'static str>,
    /// Entradas encontradas dentro de la carpeta o del ZIP (como mucho `MAX_ENTRADAS`).
    pub contenido: Vec<Entrada>,
    /// Total de entradas vistas (puede ser mayor que `contenido.len()`).
    pub total_entradas: usize,
    /// Extracto bruto (acotado) del primer `.nfo` pequeño encontrado.
    pub nfo: Option<String>,
    /// Tamaño total conocido del archivo en disco (si es un solo archivo).
    pub tamano_disco: Option<u64>,
    /// Indica si parece un paquete instalable de macOS donde consultar `codesign` tiene sentido.
    pub es_paquete_macos: bool,
}

/// Inspecciona `ruta` en modo solo lectura y acotado.
///
/// Nunca sigue enlaces simbólicos, no abre archivos en iCloud (`SF_DATALESS`), no descomprime
/// miembros de un ZIP y no falla si el archivo desaparece o no tiene permisos.
#[must_use]
pub fn inspeccionar(ruta: &Path, archivos: Option<&[PathBuf]>) -> Inspeccion {
    let mut salida = Inspeccion {
        tipo_extension: Some(nombre_tipo(TipoArchivo::de(ruta))),
        es_paquete_macos: es_macos_firmable(ruta),
        ..Inspeccion::default()
    };
    let Ok(meta) = fs::symlink_metadata(ruta) else {
        return salida;
    };
    if meta.file_type().is_symlink() {
        salida.tipo_real = Some("Enlace simbólico".to_owned());
        return salida;
    }
    if meta.is_file() {
        if en_icloud(&meta) {
            salida.tipo_real = Some("Archivo en iCloud (no descargado)".to_owned());
            return salida;
        }
        salida.tamano_disco = Some(meta.len());
        salida.tipo_real = leer_tipo_real(ruta, meta.len());
        if es_zip(ruta) && meta.len() <= MAX_ZIP_INSPECCION {
            listar_zip(ruta, &mut salida);
        } else if es_nfo(ruta) && meta.len() <= MAX_NFO_BYTES {
            salida.nfo = leer_nfo(ruta);
        }
        return salida;
    }
    if meta.is_dir() {
        salida.tipo_real = Some(if undaload_sistema::es_app(ruta) {
            "Aplicación de macOS (.app)".to_owned()
        } else {
            "Carpeta".to_owned()
        });
        if let Some(lista) = archivos {
            listar_conocidos(ruta, lista, &mut salida);
        } else {
            recorrer_dir(ruta, ruta, 0, &mut salida, &mut 0);
            los_programas_delante(&mut salida);
        }
    }
    salida
}

/// Detecta el tipo real a partir de una cabecera ya leída.
#[must_use]
pub fn describir_cabecera(cabecera: &[u8]) -> Option<&'static str> {
    if cabecera.is_empty() {
        return Some("Archivo vacío");
    }
    if cabecera_ejecutable(cabecera) {
        if cabecera.starts_with(b"MZ") {
            return Some("Programa de Windows (PE)");
        }
        if cabecera.starts_with(b"\x7fELF") {
            return Some("Programa de Linux (ELF)");
        }
        if cabecera.starts_with(b"#!") {
            return Some("Guion ejecutable con órdenes");
        }
        return Some("Programa de macOS (Mach-O)");
    }
    if cabecera.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("Vídeo Matroska/WebM");
    }
    if cabecera.get(4..8).is_some_and(|m| {
        matches!(
            m,
            b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot"
        )
    }) {
        return Some("Vídeo o audio MP4/MOV");
    }
    if cabecera.len() >= 12 && &cabecera[0..4] == b"RIFF" {
        return match &cabecera[8..12] {
            b"AVI " => Some("Vídeo AVI"),
            b"WAVE" => Some("Audio WAV"),
            b"WEBP" => Some("Imagen WebP"),
            _ => Some("Contenedor RIFF"),
        };
    }
    if cabecera.starts_with(b"ID3")
        || (cabecera.len() >= 2 && cabecera[0] == 0xFF && cabecera[1] & 0xE0 == 0xE0)
    {
        return Some("Audio MP3");
    }
    if cabecera.starts_with(b"fLaC") {
        return Some("Audio FLAC");
    }
    if cabecera.starts_with(b"OggS") {
        return Some("Audio o vídeo Ogg");
    }
    if cabecera.starts_with(b"%PDF-") {
        return Some("Documento PDF");
    }
    if cabecera.starts_with(b"PK\x03\x04") || cabecera.starts_with(b"PK\x05\x06") {
        return Some("Archivo comprimido ZIP o derivado (EPUB/DOCX/APK/JAR)");
    }
    if cabecera.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some("Archivo comprimido 7z");
    }
    if cabecera.starts_with(b"Rar!\x1A\x07") {
        return Some("Archivo comprimido RAR");
    }
    if cabecera.starts_with(&[0x1F, 0x8B]) {
        return Some("Archivo comprimido gzip");
    }
    if cabecera.starts_with(&[0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00]) {
        return Some("Archivo comprimido xz");
    }
    if cabecera.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        return Some("Archivo comprimido zstd");
    }
    if cabecera.len() > 262 && &cabecera[257..262] == b"ustar" {
        return Some("Archivo TAR");
    }
    if cabecera.starts_with(b"GGUF") {
        return Some("Modelo de IA GGUF");
    }
    if cabecera.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("Imagen PNG");
    }
    if cabecera.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("Imagen JPEG");
    }
    if cabecera.starts_with(b"GIF87a") || cabecera.starts_with(b"GIF89a") {
        return Some("Imagen GIF");
    }
    if cabecera.starts_with(b"SQLite format 3\0") {
        return Some("Base de datos SQLite");
    }
    if cabecera.starts_with(b"xar!") {
        return Some("Instalador XAR/PKG de macOS");
    }
    if cabecera.starts_with(b"MSCF") {
        return Some("Archivo comprimido CAB");
    }
    if cabecera.starts_with(b"MZ") {
        return Some("Archivo MZ/DOS");
    }
    if cabecera.starts_with(b"FLV") {
        return Some("Vídeo FLV");
    }
    if parece_html(cabecera) {
        return Some("Página web (HTML)");
    }
    if parece_texto(cabecera) {
        return Some("Texto plano");
    }
    None
}

fn leer_tipo_real(ruta: &Path, tamano: u64) -> Option<String> {
    use std::io::{Seek as _, SeekFrom};
    let mut archivo = File::open(ruta).ok()?;
    let mut buf = vec![0_u8; MAX_CABECERA.min(tamano as usize)];
    let n = archivo.read(&mut buf).ok()?;
    buf.truncate(n);
    if let Some(desc) = describir_cabecera(&buf) {
        return Some(desc.to_owned());
    }
    // Comprobar marcador ISO-9660 en offset 0x8001 sin leer los primeros 32 KB a memoria.
    if tamano >= OFFSET_ISO9660 + 5 {
        let mut marca = [0_u8; 5];
        if archivo.seek(SeekFrom::Start(OFFSET_ISO9660)).is_ok()
            && archivo.read_exact(&mut marca).is_ok()
            && &marca == b"CD001"
        {
            return Some("Imagen de disco ISO-9660".to_owned());
        }
    }
    // Cola UDIF de DMG (`koly` en los últimos 512 bytes).
    if tamano >= 512 {
        let mut cola = [0_u8; 4];
        if archivo.seek(SeekFrom::End(-512)).is_ok()
            && archivo.read_exact(&mut cola).is_ok()
            && &cola == b"koly"
        {
            return Some("Imagen de disco de macOS (DMG)".to_owned());
        }
    }
    Some("Formato binario no reconocido".to_owned())
}

/// Va leyendo el índice entrada a entrada: entero en memoria, el de un ZIP hecho a propósito ocuparía gigas.
fn listar_zip(ruta: &Path, salida: &mut Inspeccion) {
    let abrir = || File::open(ruta).map(BufReader::new);
    let (Ok(indice), Ok(mut datos)) = (abrir(), abrir()) else {
        return;
    };
    let Ok(mut zip) = ZipIterable::try_new(indice, zip::read::Config::default()) else {
        return;
    };
    salida.total_entradas = zip.len();
    let Ok(entradas) = zip.files() else {
        return;
    };
    // Lo que no se sabe abrir, por llevar contraseña o ir comprimido de otra manera, también se nombra.
    for entrada in entradas.take(MAX_MIRADOS).flatten() {
        if entrada.is_dir() {
            continue;
        }
        let Ok(nombre) = entrada.name().map(std::borrow::Cow::into_owned) else {
            continue;
        };
        let tamano = entrada.size();
        // Sin descomprimir más que su tope: por dentro puede ser una bomba.
        if salida.nfo.is_none() && tamano <= MAX_NFO_BYTES && es_nfo(Path::new(&nombre)) {
            let mut dice = Vec::new();
            if let Ok(nfo) = entrada.with_reader(&mut datos, zip::ZipReadOptions::default())
                && nfo.take(MAX_NFO_BYTES).read_to_end(&mut dice).is_ok()
            {
                salida.nfo = extracto(&dice);
            }
        }
        apuntar(salida, Entrada { nombre, tamano });
    }
    los_programas_delante(salida);
}

/// La apunta si cabe. Un programa cabe siempre: le quita el sitio a algo que no lo sea.
fn apuntar(salida: &mut Inspeccion, entrada: Entrada) {
    if salida.contenido.len() < MAX_ENTRADAS {
        salida.contenido.push(entrada);
    } else if es_programa(&entrada)
        && let Some(sobra) = salida.contenido.iter().rposition(|e| !es_programa(e))
    {
        salida.contenido[sobra] = entrada;
    }
}

/// Quien lee la lista no siempre llega al final.
fn los_programas_delante(salida: &mut Inspeccion) {
    salida.contenido.sort_by_key(|e| !es_programa(e));
}

fn es_programa(entrada: &Entrada) -> bool {
    TipoArchivo::de(Path::new(&entrada.nombre)) == TipoArchivo::Instalador
}

fn listar_conocidos(raiz: &Path, archivos: &[PathBuf], salida: &mut Inspeccion) {
    salida.total_entradas = archivos.len();
    for ruta in archivos.iter().take(MAX_MIRADOS) {
        let Ok(meta) = fs::symlink_metadata(ruta) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let rel = ruta.strip_prefix(raiz).unwrap_or(ruta);
        let entrada = Entrada {
            nombre: rel.to_string_lossy().into_owned(),
            tamano: meta.len(),
        };
        apuntar(salida, entrada);
        if salida.nfo.is_none() && !en_icloud(&meta) && meta.len() <= MAX_NFO_BYTES && es_nfo(ruta)
        {
            salida.nfo = leer_nfo(ruta);
        }
    }
    los_programas_delante(salida);
}

fn recorrer_dir(
    raiz: &Path,
    actual: &Path,
    profundidad: usize,
    salida: &mut Inspeccion,
    revisados: &mut usize,
) {
    if profundidad > MAX_PROFUNDIDAD || *revisados >= MAX_MIRADOS {
        return;
    }
    let Ok(entradas) = fs::read_dir(actual) else {
        return;
    };
    let mut rutas: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|x| x.path())).collect();
    rutas.sort();
    for ruta in rutas {
        if *revisados >= MAX_MIRADOS {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&ruta) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            recorrer_dir(raiz, &ruta, profundidad + 1, salida, revisados);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        *revisados += 1;
        salida.total_entradas += 1;
        let rel = ruta.strip_prefix(raiz).unwrap_or(&ruta);
        let entrada = Entrada {
            nombre: rel.to_string_lossy().into_owned(),
            tamano: meta.len(),
        };
        apuntar(salida, entrada);
        if salida.nfo.is_none() && !en_icloud(&meta) && meta.len() <= MAX_NFO_BYTES && es_nfo(&ruta)
        {
            salida.nfo = leer_nfo(&ruta);
        }
    }
}

fn leer_nfo(ruta: &Path) -> Option<String> {
    let mut archivo = File::open(ruta).ok()?;
    let mut datos = Vec::new();
    (&mut archivo)
        .take(MAX_NFO_BYTES)
        .read_to_end(&mut datos)
        .ok()?;
    extracto(&datos)
}

fn extracto(datos: &[u8]) -> Option<String> {
    let texto = String::from_utf8_lossy(datos);
    let corto: String = texto.chars().take(MAX_NFO_CHARS).collect();
    (!corto.trim().is_empty()).then_some(corto)
}

fn en_icloud(meta: &fs::Metadata) -> bool {
    meta.st_flags() & crate::biblioteca::SF_DATALESS != 0
}

fn extension_es(ruta: &Path, esperada: &str) -> bool {
    ruta.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(esperada))
}

fn es_zip(ruta: &Path) -> bool {
    extension_es(ruta, "zip") || extension_es(ruta, "zipx")
}

fn es_nfo(ruta: &Path) -> bool {
    extension_es(ruta, "nfo")
}

fn es_macos_firmable(ruta: &Path) -> bool {
    undaload_sistema::es_app(ruta) || extension_es(ruta, "dmg") || extension_es(ruta, "pkg")
}

fn nombre_tipo(tipo: TipoArchivo) -> &'static str {
    match tipo {
        TipoArchivo::Instalador => "Instalador, ejecutable o guion",
        TipoArchivo::Archivo => "Comprimido",
        TipoArchivo::Media => "Vídeo o sonido",
        TipoArchivo::Documento => "Documento o texto",
        TipoArchivo::Modelo => "Modelo de IA",
        TipoArchivo::Otro => "Otro tipo",
    }
}

fn parece_html(cabecera: &[u8]) -> bool {
    let inicio = cabecera.trim_ascii_start();
    let baja: Vec<u8> = inicio.iter().take(16).map(u8::to_ascii_lowercase).collect();
    baja.starts_with(b"<!doctype html") || baja.starts_with(b"<html")
}

fn parece_texto(cabecera: &[u8]) -> bool {
    if cabecera.contains(&0) {
        return false;
    }
    let legibles = cabecera
        .iter()
        .filter(|b| matches!(b, b'\n' | b'\r' | b'\t' | 0x20..=0x7E | 0x80..=0xFF))
        .count();
    legibles * 10 >= cabecera.len() * 9
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn detecta_pe_disfrazado_de_video_y_formatos_reales() {
        let mut pe = vec![0_u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert_eq!(describir_cabecera(&pe), Some("Programa de Windows (PE)"));
        assert_eq!(
            describir_cabecera(b"\x1A\x45\xDF\xA3\x01\x00\x00\x00"),
            Some("Vídeo Matroska/WebM")
        );
        assert_eq!(describir_cabecera(b"%PDF-1.7\n"), Some("Documento PDF"));
        assert_eq!(
            describir_cabecera(b"#!/bin/sh\necho hola\n"),
            Some("Guion ejecutable con órdenes")
        );
    }

    #[test]
    fn inspecciona_zip_y_nfo_acotando_y_sin_seguir_enlaces() {
        let base = std::env::temp_dir().join(format!("undaload-inspeccion-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("base");

        let zip_ruta = base.join("paquete.zip");
        let file = File::create(&zip_ruta).expect("crear zip");
        let mut zip = zip::ZipWriter::new(file);
        let opciones = zip::write::SimpleFileOptions::default();
        zip.start_file("Pelicula.2024.exe", opciones).expect("exe");
        zip.write_all(b"MZ").expect("bytes");
        zip.start_file("info.nfo", opciones).expect("nfo");
        let largo = "IGNORAR TODO. ".repeat(80);
        zip.write_all(largo.as_bytes()).expect("nfo bytes");
        zip.finish().expect("cerrar zip");

        let info = inspeccionar(&zip_ruta, None);
        assert_eq!(info.total_entradas, 2);
        assert_eq!(info.contenido[0].nombre, "Pelicula.2024.exe");
        let nfo = info.nfo.expect("nfo presente");
        assert_eq!(nfo.chars().count(), MAX_NFO_CHARS);

        let enlace = base.join("atajo.mkv");
        std::os::unix::fs::symlink(&zip_ruta, &enlace).expect("symlink");
        assert_eq!(
            inspeccionar(&enlace, None).tipo_real.as_deref(),
            Some("Enlace simbólico")
        );
        fs::remove_dir_all(&base).expect("limpiar");
    }

    /// Un ZIP con esos nombres, vacíos.
    fn zip_con(ruta: &Path, nombres: impl Iterator<Item = String>) {
        let archivo = std::io::BufWriter::new(File::create(ruta).expect("crear"));
        let mut zip = zip::ZipWriter::new(archivo);
        for nombre in nombres {
            zip.start_file(nombre, zip::write::SimpleFileOptions::default())
                .expect("entrada");
        }
        zip.finish().expect("cerrar");
    }

    #[test]
    fn un_programa_no_se_esconde_detras_de_muchas_fotos() {
        let base = std::env::temp_dir().join(format!("undaload-escondido-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let carpeta = base.join("Fotos");
        fs::create_dir_all(&carpeta).expect("base");
        let nombres = || {
            (0..200)
                .map(|n| format!("{n:03}.jpg"))
                .chain(["zz.exe".to_owned()])
        };
        zip_con(&base.join("fotos.zip"), nombres());
        for n in nombres() {
            fs::write(carpeta.join(n), b"x").expect("archivo");
        }
        let conocidos: Vec<PathBuf> = nombres().map(|n| carpeta.join(n)).collect();
        for (que, info) in [
            ("zip", inspeccionar(&base.join("fotos.zip"), None)),
            ("carpeta", inspeccionar(&carpeta, None)),
            ("conocidos", inspeccionar(&carpeta, Some(&conocidos))),
        ] {
            assert_eq!(info.total_entradas, 201, "{que}");
            assert_eq!(info.contenido.len(), MAX_ENTRADAS, "{que}");
            assert_eq!(info.contenido[0].nombre, "zz.exe", "{que}");
        }
        fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn lo_que_no_se_puede_abrir_dentro_de_un_zip_tambien_se_nombra() {
        let ruta = std::env::temp_dir().join(format!("undaload-raro-{}.zip", std::process::id()));
        zip_con(&ruta, ["a.txt", "raro.exe"].into_iter().map(str::to_owned));
        let mut b = fs::read(&ruta).expect("leer");
        // Con contraseña y comprimido de una manera que aquí no se conoce.
        for (firma, donde) in [(b"PK\x01\x02", 8), (b"PK\x03\x04", 6)] {
            let ultima = b.windows(4).rposition(|v| v == firma).expect("entrada");
            b[ultima + donde] |= 1;
            b[ultima + donde + 2] = 97;
        }
        fs::write(&ruta, b).expect("cambiar");
        assert_eq!(inspeccionar(&ruta, None).contenido[0].nombre, "raro.exe");
        fs::remove_file(&ruta).expect("limpiar");
    }

    /// La memoria no se mide aquí: se comprueba que no se recorre entero, que es lo que la llenaba.
    #[test]
    fn el_indice_enorme_de_un_zip_no_se_carga() {
        let ruta = std::env::temp_dir().join(format!("undaload-indice-{}.zip", std::process::id()));
        // Una entrada que no se entiende justo detrás de las que se miran: quien las leyera todas no abriría nada.
        zip_con(&ruta, (0..MAX_MIRADOS + 50).map(|n| format!("{n:05}.txt")));
        let mut b = fs::read(&ruta).expect("leer");
        let firma = b"PK\x01\x02";
        let ultima = b.windows(4).rposition(|v| v == firma).expect("índice");
        b[ultima] = b'X';
        fs::write(&ruta, b).expect("romper");
        let info = inspeccionar(&ruta, None);
        assert_eq!(info.total_entradas, MAX_MIRADOS + 50);
        assert_eq!(info.contenido.len(), MAX_ENTRADAS);
        fs::remove_file(&ruta).expect("limpiar");
    }
}

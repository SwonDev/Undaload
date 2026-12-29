//! Política de verificación por tipo de archivo (gate, paso 5): qué capas del gate se aplican
//! según la extensión, más la heurística estructural de medios (cabeceras de codec conocidas).
//!
//! - `app/dmg/pkg/exe/scripts/macros…` → [`Instalador`](TipoArchivo::Instalador): fail cerrado
//!   (alto riesgo).
//! - `archives` → [`Archivo`](TipoArchivo::Archivo): scan de cada miembro (bsdtar extrae).
//! - `media` (mkv/mp3/…) → [`Media`](TipoArchivo::Media): heurística estructural + YARA (no
//!   ejecutar). Los disfraces y las cabeceras raras, de este tipo y de los demás, en `disfraz.rs`.
//! - `docs/office` → [`Documento`](TipoArchivo::Documento): scan completo.
//! - pesos `.gguf/.safetensors/…` → [`Modelo`](TipoArchivo::Modelo): hash-vs-manifiesto basta
//!   (fuente verificada).

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use crate::formatos::{self, Familia};

/// Tipo de archivo según su extensión (gate, política por tipo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TipoArchivo {
    /// Ejecutables, instaladores, scripts y documentos con macros: fail cerrado (alto riesgo).
    Instalador,
    /// Contenedores (zip, tar, gz, …): el scan se aplica a cada miembro.
    Archivo,
    /// Audio/vídeo (mkv, mp4, mp3, …): heurística estructural + YARA (no ejecutar).
    Media,
    /// Documentos y office (pdf, docx, srt, …): scan completo.
    Documento,
    /// Pesos de modelo (gguf, safetensors, …): hash-vs-manifiesto basta (fuente verificada).
    Modelo,
    /// Extensión desconocida: tratamiento conservador (scan completo).
    Otro,
}

impl TipoArchivo {
    /// Tipo por la extensión del nombre (minúsculas); sin extensión o desconocida →
    /// [`Otro`](Self::Otro).
    #[must_use]
    pub fn de(ruta: &Path) -> Self {
        let Some(extension) = ruta.extension().and_then(|e| e.to_str()) else {
            return Self::Otro;
        };
        match extension.to_ascii_lowercase().as_str() {
            // Ejecutables e instaladores.
            "exe" | "dll" | "sys" | "scr" | "bat" | "cmd" | "com" | "msi" | "msp" | "mst"
            | "app" | "dmg" | "pkg" | "iso" | "apk" | "deb" | "rpm" | "jar"
            // Scripts de sistema y escritorio.
            | "lnk" | "js" | "jse" | "vbs" | "vbe" | "ps1" | "psm1" | "psd1" | "wsf" | "wsh"
            | "hta" | "command" | "tool" | "terminal" | "workflow" | "action" | "sh" | "fish"
            // Accesos directos y perfiles de macOS: abrirlos lanza o cambia algo.
            | "inetloc" | "fileloc" | "webloc" | "url" | "mobileconfig" | "prefpane" | "saver"
            | "kext" | "plugin" | "pif" | "cpl"
            | "mpkg" | "ipa" | "bash" | "zsh" | "scpt" | "applescript"
            // Los de otros sistemas: aquí no se abren, y con un emulador sí.
            | "msix" | "msixbundle" | "appx" | "appxbundle" | "ocx" | "drv" | "reg" | "inf"
            | "xapk" | "apks" | "apkm" | "aab" | "udeb" | "appimage" | "flatpak" | "flatpakref"
            | "snap" | "run" | "desktop" | "jnlp"
            // Lo que se añade a macOS o a otro programa, y las automatizaciones.
            | "scptd" | "shortcut" | "qlgenerator" | "mdimporter" | "vst" | "vst3" | "component"
            | "aaxplugin" | "clap" | "mjs" | "cjs"
            // Documentos de oficina con macros.
            | "docm" | "xlsm" | "pptm" | "dotm" | "xltm" | "potm" | "xlam" | "ppam" | "sldm"
            | "xlsb" | "ppsm" => {
                Self::Instalador
            }
            "zip" | "zipx" | "7z" | "rar" | "tar" | "cab" | "lzh" | "lha" | "arj" | "cpio" | "xar"
            | "wim" | "gz" | "bz2" | "xz" | "zst" | "lz4" | "lzma" | "br" | "lz" | "z" | "tgz"
            | "tbz" | "tbz2" | "txz" | "tzst" | "tlz" | "taz" | "cpgz" => Self::Archivo,
            _ if crate::trozos::es_trozo(ruta) => Self::Archivo,
            e if formatos::es(e, &[Familia::Video, Familia::Musica]) => {
                Self::Media
            }
            "pdf" | "ps" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx"
            | "odp" | "rtf" | "txt" | "md" | "srt" | "sub" | "ass" | "vtt" | "torrent" | "json"
            | "xml" | "yaml" | "yml" | "csv" => Self::Documento,
            "gguf" | "safetensors" | "onnx" | "pt" | "pth" | "bin" | "model" | "ckpt" => {
                Self::Modelo
            }
            _ => Self::Otro,
        }
    }

    /// Alto riesgo (veredicto desconocido → pedir más scan en vez de instalar): instaladores.
    #[must_use]
    pub fn alto_riesgo(&self) -> bool {
        matches!(self, Self::Instalador)
    }

    /// Contenedor: el scan se aplica a cada miembro, no al contenedor entero.
    #[must_use]
    pub fn scan_miembros(&self) -> bool {
        matches!(self, Self::Archivo)
    }

    /// Hash-vs-manifiesto basta (pesos de modelo de fuente verificada).
    #[cfg(test)]
    #[must_use]
    pub fn hash_basta(&self) -> bool {
        matches!(self, Self::Modelo)
    }

    /// Heurística estructural: `cabecera` empieza con una cabecera de codec/contenedor conocida
    /// (solo [`Media`](Self::Media); el resto de tipos siempre pasa).
    #[must_use]
    pub fn cabecera_conocida(&self, cabecera: &[u8]) -> bool {
        !matches!(self, Self::Media) || cabecera_media_conocida(cabecera)
    }
}

/// `true` si `c` comienza con la firma de un ejecutable (PE real con `MZ` y `PE\0\0` en
/// `e_lfanew`, ELF, Mach-O 32/64/universal o shebang `#!`).
#[must_use]
pub fn cabecera_ejecutable(c: &[u8]) -> bool {
    if c.len() >= 0x40 && c[0] == 0x4D && c[1] == 0x5A {
        let off = u32::from_le_bytes([c[0x3C], c[0x3D], c[0x3E], c[0x3F]]) as usize;
        if off >= 0x40
            && let Some(firma) = c.get(off..off.saturating_add(4))
            && firma == b"PE\0\0"
        {
            return true;
        }
    }
    c.starts_with(b"\x7fELF")
        || c.starts_with(&[0xFE, 0xED, 0xFA, 0xCE])
        || c.starts_with(&[0xFE, 0xED, 0xFA, 0xCF])
        || c.starts_with(&[0xCE, 0xFA, 0xED, 0xFE])
        || c.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
        || (c.len() >= 8
            && c[0..4] == [0xCA, 0xFE, 0xBA, 0xBE]
            && (1..=20).contains(&u32::from_be_bytes([c[4], c[5], c[6], c[7]])))
        // Con su ruta: las notas de voz `.amr` empiezan por «#!AMR».
        || c.strip_prefix(b"#!")
            .is_some_and(|resto| resto.trim_ascii_start().starts_with(b"/"))
}

/// Comprueba en disco si `ruta` empieza con la firma de un ejecutable, leyendo `e_lfanew`
/// mediante seek para soportar cabeceras DOS extensas.
pub fn archivo_es_ejecutable(ruta: &Path) -> std::io::Result<bool> {
    let mut archivo = File::open(ruta)?;
    let tamano = archivo.metadata()?.len();
    let mut cabecera = [0u8; 0x40];
    let leidos = archivo.read(&mut cabecera)?;
    let inicio = &cabecera[..leidos];
    if leidos >= 0x40 && inicio[0] == 0x4D && inicio[1] == 0x5A {
        let off =
            u32::from_le_bytes([inicio[0x3C], inicio[0x3D], inicio[0x3E], inicio[0x3F]]) as u64;
        if off >= 0x40 && off.saturating_add(4) <= tamano {
            archivo.seek(SeekFrom::Start(off))?;
            let mut firma = [0u8; 4];
            if archivo.read_exact(&mut firma).is_ok() && &firma == b"PE\0\0" {
                return Ok(true);
            }
        }
    }
    Ok(cabecera_ejecutable(inicio))
}

/// Cabeceras de codec/contenedor conocidas para [`TipoArchivo::Media`].
fn cabecera_media_conocida(c: &[u8]) -> bool {
    const MARCAS: [&[u8]; 17] = [
        &[0x1A, 0x45, 0xDF, 0xA3], // MKV/WebM (EBML)
        b"ID3",                    // MP3 con tag ID3
        b"fLaC",
        b"OggS",
        b"FLV",
        b".RMF",
        b"#!AMR",
        b"MAC ",
        b"APETAGEX",
        b"ADIF",
        b"caff",
        b"wvpk",
        b"DSD ",
        b"FRM8",
        &[0x30, 0x26, 0xB2, 0x75], // WMV y WMA (ASF)
        &[0, 0, 1, 0xBA],          // MPEG y VOB
        &[0, 0, 1, 0xB3],          // MPEG sin contenedor
    ];
    // Los MOV de antes empiezan por cualquiera de sus partes.
    const PARTES: [&[u8]; 7] = [
        b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot",
    ];
    let en = |donde: usize, que: &[&[u8]]| que.iter().any(|q| c.get(donde..donde + 4) == Some(*q));
    c.len() >= 2
        && (MARCAS.iter().any(|m| c.starts_with(m))
            || en(4, &PARTES)
            || (c[0] == 0xFF && c[1] & 0xE0 == 0xE0) // sync frame MP3
            || en(0, &[b"RIFF", b"RIFX", b"RF64"]) && en(8, &[b"WAVE", b"AVI "])
            || en(0, &[b"FORM"]) && en(8, &[b"AIFF", b"AIFC"])
            // Un canal de televisión: paquetes de 188 bytes, o de 192 en una cámara.
            || c[0] == 0x47 && c.get(188).is_none_or(|b| *b == 0x47)
            || c.get(4) == Some(&0x47) && c.get(196).is_none_or(|b| *b == 0x47))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tipo(extension: &str) -> TipoArchivo {
        TipoArchivo::de(&PathBuf::from(format!("archivo.{extension}")))
    }

    #[test]
    fn extension_mapa_a_tipo() {
        assert_eq!(tipo("exe"), TipoArchivo::Instalador);
        assert_eq!(tipo("dmg"), TipoArchivo::Instalador);
        assert_eq!(tipo("pkg"), TipoArchivo::Instalador);
        // En macOS, abrirlos también lanza o cambia algo.
        for otro in [
            "terminal",
            "tool",
            "workflow",
            "inetloc",
            "fileloc",
            "mobileconfig",
            "ipa",
            "webloc",
            "url",
        ] {
            assert_eq!(tipo(otro), TipoArchivo::Instalador, "{otro}");
        }
        assert_eq!(tipo("zip"), TipoArchivo::Archivo);
        assert_eq!(tipo("tar"), TipoArchivo::Archivo);
        assert_eq!(tipo("gz"), TipoArchivo::Archivo);
        assert_eq!(tipo("7z"), TipoArchivo::Archivo);
        assert_eq!(tipo("mkv"), TipoArchivo::Media);
        assert_eq!(tipo("mp3"), TipoArchivo::Media);
        assert_eq!(tipo("MP4"), TipoArchivo::Media);
        assert_eq!(tipo("pdf"), TipoArchivo::Documento);
        assert_eq!(tipo("docx"), TipoArchivo::Documento);
        assert_eq!(tipo("srt"), TipoArchivo::Documento);
        assert_eq!(tipo("gguf"), TipoArchivo::Modelo);
        assert_eq!(tipo("safetensors"), TipoArchivo::Modelo);
        assert_eq!(tipo("xyz"), TipoArchivo::Otro);
        // Sin extensión: Otro.
        assert_eq!(
            TipoArchivo::de(&PathBuf::from("sin-extension")),
            TipoArchivo::Otro
        );
    }

    #[test]
    fn banderas_de_politica() {
        assert!(TipoArchivo::Instalador.alto_riesgo());
        assert!(!TipoArchivo::Documento.alto_riesgo());
        assert!(TipoArchivo::Archivo.scan_miembros());
        assert!(!TipoArchivo::Media.scan_miembros());
        assert!(TipoArchivo::Modelo.hash_basta());
        assert!(!TipoArchivo::Instalador.hash_basta());
    }

    #[test]
    fn scripts_y_macros_son_alto_riesgo() {
        for ext in [
            "lnk", "js", "vbs", "ps1", "bat", "cmd", "scr", "msi", "command", "sh", "app", "pkg",
            "dmg", "docm", "xlsm", "pptm",
        ] {
            let t = tipo(ext);
            assert_eq!(t, TipoArchivo::Instalador, ".{ext} debe ser alto riesgo");
            assert!(t.alto_riesgo(), ".{ext} debe tener alto_riesgo()");
        }
    }

    #[test]
    fn reconoce_un_programa_por_su_cabecera() {
        let mut pe = vec![0u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert!(cabecera_ejecutable(&pe));
        assert!(cabecera_ejecutable(b"\x7fELF\x02\x01\x01\x00"));
        assert!(cabecera_ejecutable(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01"));
        assert!(cabecera_ejecutable(b"#!/bin/sh\necho hola\n"));
        assert!(!cabecera_ejecutable(&[0x1A, 0x45, 0xDF, 0xA3, 0x00]));
    }

    #[test]
    fn cabeceras_media_conocidas() {
        // MKV/WebM (EBML).
        assert!(TipoArchivo::Media.cabecera_conocida(&[0x1A, 0x45, 0xDF, 0xA3, 0x00]));
        // MP4: «ftyp» en offset 4.
        assert!(
            TipoArchivo::Media.cabecera_conocida(&[0x00, 0x00, 0x00, 0x01, b'f', b't', b'y', b'p'])
        );
        // MP3 con ID3 y sync frame.
        assert!(TipoArchivo::Media.cabecera_conocida(b"ID3\x03\x00"));
        assert!(TipoArchivo::Media.cabecera_conocida(&[0xFF, 0xFB, 0x00]));
        // FLAC, OGG/Opus y WAV.
        assert!(TipoArchivo::Media.cabecera_conocida(b"fLaC\x00"));
        assert!(TipoArchivo::Media.cabecera_conocida(b"OggS\x00"));
        assert!(TipoArchivo::Media.cabecera_conocida(b"RIFF\x00\x00\x00\x00WAVE"));
        // Los demás formatos corrientes.
        for otra in [
            &b"RIFF\x10\0\0\0AVI LIST"[..],
            b"\x30\x26\xb2\x75\x8e\x66\xcf\x11",
            b"\0\0\0\x08wide\0\0\x10\0mdat",
            b"\0\0\x01\xba\x44\0",
            b"FORM\0\0\0\0AIFC",
            b"#!AMR\n",
            b"FLV\x01",
            b"\x47\x40\x11\x10",
        ] {
            assert!(TipoArchivo::Media.cabecera_conocida(otra), "{otra:?}");
        }
        assert!(!cabecera_ejecutable(b"#!AMR\n"), "es una nota de voz");
        // Basura: cabecera desconocida.
        assert!(!TipoArchivo::Media.cabecera_conocida(b"chat noir disfrazado de mkv"));
        // No-media: siempre pasa.
        assert!(TipoArchivo::Documento.cabecera_conocida(b"cualquier cosa"));
    }

    /// Un programa de Windows puede llevar su firma lejos del principio, y se llame como se llame hay que verla.
    #[test]
    fn un_programa_se_reconoce_por_dentro() {
        let c = std::env::temp_dir().join(format!("undaload-ejecutable-{}", std::process::id()));
        std::fs::create_dir_all(&c).expect("carpeta");
        let es = |n: &str, que: &[u8]| {
            std::fs::write(c.join(n), que).expect("escribir");
            archivo_es_ejecutable(&c.join(n)).expect("leer")
        };
        let windows = |donde: u32, firma: &[u8]| {
            let mut b = vec![0; 0x40];
            b[..2].copy_from_slice(b"MZ");
            b[0x3c..].copy_from_slice(&donde.to_le_bytes());
            b.resize(donde.min(100_000) as usize, 0);
            b.extend(firma);
            b
        };
        assert!(es("foto.jpg", &windows(0x80, b"PE\0\0")));
        assert!(es("lejos.txt", &windows(90_000, b"PE\0\0")));
        assert!(!es("cortado", &windows(90_000, b"PE")));
        assert!(!es("miente", &windows(u32::MAX, b"PE\0\0")));
        assert!(!es("otro", &windows(0x80, b"nada")));
        assert!(es("guion.txt", b"#!/bin/sh\nls") && es("elf", b"\x7fELF\x02"));
        assert!(!es("voz.amr", b"#!AMR\n") && !es("vacio", b"") && !es("texto", b"MZ"));
        let _ = std::fs::remove_dir_all(&c);
    }
}

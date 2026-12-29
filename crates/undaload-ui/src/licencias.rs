//! Licencias del trabajo ajeno: lo que va dentro de la app, con sus textos, y los programas que se
//! descargan aparte.
//!
//! La lista de dentro la genera `scripts/licencias.py` y va comprimida en el ejecutable: solo se lee
//! al abrir su ventana, y se suelta al cerrarla.

use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;

use serde::Deserialize;
use undaload_engines::componentes;

static LISTA: &[u8] = include_bytes!("../../../licencias/lista.json.gz");
/// Los textos de lo que se descarga aparte, por su nombre.
static SUELTAS: &[u8] = include_bytes!("../../../licencias/aparte.json.gz");

/// Una pieza ajena de las que van dentro.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Pieza {
    /// Nombre.
    pub nombre: String,
    /// Versión.
    pub version: String,
    /// Quiénes la hacen, si lo dice.
    pub autores: Vec<String>,
    /// Dónde está su código; vacía si no lo dice.
    pub web: String,
}

/// Un texto de licencia y las piezas a las que se aplica.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Texto {
    id: String,
    texto: String,
    piezas: Vec<Pieza>,
}

/// Una fila de la lista: una pieza con una de sus licencias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ficha {
    /// La pieza.
    pub pieza: Pieza,
    /// Identificador de la licencia, como `MIT`.
    pub licencia: Rc<str>,
    /// Su texto entero.
    pub texto: Rc<str>,
    /// Si se descarga de su sitio en vez de ir dentro: para qué se usa y qué hay en su enlace.
    pub aparte: Option<(&'static str, Enlace)>,
}

/// La lista va dentro de la app: si no se lee, el detalle solo sirve en el diario.
fn danada(detalle: impl std::fmt::Display) -> String {
    undaload_sistema::diario::anotar("licencias", detalle);
    t!("La lista de licencias está dañada").to_owned()
}

/// Lee la lista de lo que va dentro, por orden alfabético.
///
/// # Errors
/// Si la lista está dañada.
pub fn dentro() -> Result<Vec<Ficha>, String> {
    let mut json = String::new();
    flate2::read::GzDecoder::new(LISTA)
        .read_to_string(&mut json)
        .map_err(danada)?;
    let textos: Vec<Texto> = serde_json::from_str(&json).map_err(danada)?;
    let mut fichas = Vec::new();
    for t in textos {
        let (licencia, texto): (Rc<str>, Rc<str>) = (t.id.into(), t.texto.into());
        fichas.extend(t.piezas.into_iter().map(|pieza| Ficha {
            pieza,
            licencia: licencia.clone(),
            texto: texto.clone(),
            aparte: None,
        }));
    }
    fichas.sort_by(|a, b| a.pieza.nombre.cmp(&b.pieza.nombre));
    Ok(fichas)
}

/// El texto sin los cortes de línea ni las sangrías de cuando se leía en una terminal: cada párrafo
/// ocupa el ancho que haya.
#[must_use]
pub fn en_parrafos(texto: &str) -> String {
    // Una línea corta acaba ahí a propósito: un título, una firma, el final de un párrafo.
    const LLENA: usize = 55;
    let mut salida = String::with_capacity(texto.len());
    let mut sigue = false;
    for linea in texto.lines().map(str::trim) {
        if !salida.is_empty() {
            salida.push(if sigue && !linea.is_empty() {
                ' '
            } else {
                '\n'
            });
        }
        salida.push_str(linea);
        sigue = linea.chars().count() >= LLENA;
    }
    salida
}

/// Los textos de lo que se descarga aparte, y cuáles lleva cada cosa.
#[derive(Deserialize)]
struct Sueltas {
    textos: HashMap<String, String>,
    de: HashMap<String, Vec<String>>,
}

/// De qué es el enlace de una pieza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enlace {
    /// Donde está su código.
    Codigo,
    /// Su página: un modelo, o algo cuyo código no es libre.
    Pagina,
}

/// Lo que la app descarga de su sitio oficial y usa sin tocarlo. Nada de esto va dentro, y lo reparte su autor; menos
/// i2pd, que lo compilamos nosotros, también sin tocarlo.
///
/// # Errors
/// Si los textos están dañados.
pub fn aparte() -> Result<Vec<Ficha>, String> {
    let mut json = String::new();
    flate2::read::GzDecoder::new(SUELTAS)
        .read_to_string(&mut json)
        .map_err(danada)?;
    let sueltas: Sueltas = serde_json::from_str(&json).map_err(danada)?;
    let ficha = |clave: &str,
                 nombre: &str,
                 para: &'static str,
                 licencia: &str,
                 web: &str,
                 enlace: Enlace|
     -> Result<Ficha, String> {
        let suyos = sueltas.de.get(clave).and_then(|cuales| {
            let textos = cuales.iter().map(|c| sueltas.textos.get(c));
            textos.collect::<Option<Vec<_>>>()
        });
        let suyos = suyos.ok_or_else(|| danada(format!("sin el texto de {clave}")))?;
        let texto = suyos.into_iter().map(String::as_str).collect::<Vec<_>>();
        Ok(Ficha {
            pieza: Pieza {
                nombre: nombre.to_owned(),
                version: String::new(),
                autores: Vec::new(),
                web: web.to_owned(),
            },
            licencia: licencia.replace(" (binario externo)", "").into(),
            texto: texto.join("\n\n\n").into(),
            aparte: Some((para, enlace)),
        })
    };
    let programa = |nombre: &str, para: &'static str, licencia: &str, web: &str| {
        ficha(nombre, nombre, para, licencia, web, Enlace::Codigo)
    };
    let modelo = |clave: &str, nombre: &str, para: &'static str, web: &str| {
        ficha(clave, nombre, para, "Apache-2.0", web, Enlace::Pagina)
    };
    let de_gallery = |nombre: &str, licencia: &str, web: &str| {
        programa(nombre, t!("Lo usa gallery-dl"), licencia, web)
    };
    let de_i2pd = |nombre: &str, licencia: &str, web: &str| {
        programa(nombre, t!("Lo usa i2pd"), licencia, web)
    };
    let mut todas: Vec<Ficha> = [
        programa(
            "aMule",
            t!("eD2k y Kad"),
            &componentes::artefacto_amule_oficial().licencia,
            "https://github.com/amule-org/amule",
        ),
        programa(
            "ClamAV",
            t!("Antivirus"),
            &componentes::artefacto_clamav_oficial().licencia,
            "https://github.com/Cisco-Talos/clamav",
        ),
        programa(
            "mpv",
            t!("Reproductor"),
            &componentes::artefacto_mpv_oficial().licencia,
            "https://github.com/mpv-player/mpv",
        ),
        programa(
            "FFmpeg",
            t!("Une vídeo y sonido, y convierte para la tele"),
            &componentes::artefacto_ffmpeg_oficial().licencia,
            "https://git.ffmpeg.org/ffmpeg.git",
        ),
        programa(
            "yt-dlp",
            t!("Vídeos de páginas web"),
            t!("Unlicense, con componentes GPL-3.0-or-later"),
            "https://github.com/yt-dlp/yt-dlp",
        ),
        programa(
            "Deno",
            t!("Lo usa yt-dlp"),
            &componentes::artefacto_deno_oficial().licencia,
            "https://github.com/denoland/deno",
        ),
        programa(
            "7-Zip",
            t!("Mira dentro de las imágenes de disco"),
            t!("LGPL-2.1-or-later con la restricción de unRAR"),
            "https://github.com/ip7z/7zip",
        ),
        programa(
            "gallery-dl",
            t!("Galerías de imágenes"),
            "GPL-2.0-only",
            "https://github.com/mikf/gallery-dl",
        ),
        de_gallery(
            "Python",
            "PSF-2.0",
            "https://github.com/astral-sh/python-build-standalone",
        ),
        de_gallery("Requests", "Apache-2.0", "https://github.com/psf/requests"),
        de_gallery("urllib3", "MIT", "https://github.com/urllib3/urllib3"),
        de_gallery("idna", "BSD-3-Clause", "https://github.com/kjd/idna"),
        de_gallery(
            "certifi",
            "MPL-2.0",
            "https://github.com/certifi/python-certifi",
        ),
        de_gallery(
            "charset-normalizer",
            "MIT",
            "https://github.com/jawah/charset_normalizer",
        ),
        programa(
            "cua-driver",
            t!("Maneja otras apps para Undine"),
            "MIT",
            "https://github.com/trycua/cua",
        ),
        programa(
            "Blood Browser",
            t!("Lee webs para Undine"),
            "MIT",
            "https://github.com/context-dot-dev/blood-browser",
        ),
        programa(
            "Engram",
            t!("Guarda lo que Undine recuerda de ti"),
            "MIT",
            "https://github.com/Gentleman-Programming/engram",
        ),
        programa(
            "i2pd",
            t!("Entra en I2P para los torrents de esa red"),
            "BSD-3-Clause",
            "https://github.com/PurpleI2P/i2pd",
        ),
        de_i2pd(
            "OpenSSL",
            "Apache-2.0",
            "https://github.com/openssl/openssl",
        ),
        de_i2pd("Boost", "BSL-1.0", "https://github.com/boostorg/boost"),
        programa(
            "Splash",
            t!("Motor de Undine"),
            "Apache-2.0",
            "https://github.com/incoai/splash",
        ),
        modelo(
            "Qwen4 35B",
            t!("Qwen4 35B sin censura"),
            t!("Modelo de Undine"),
            "https://huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF",
        ),
        modelo(
            "Nanbeige4.3 3B",
            t!("Nanbeige4.3 3B sin censura"),
            t!("Modelo de Undine en los Mac con menos memoria"),
            "https://huggingface.co/barozp/Nanbeige4.3-3B-Uncensored-GGUF",
        ),
        modelo(
            "DFlash 2",
            t!("Qwen4 35B DFlash 2"),
            t!("Acelera a Undine"),
            "https://huggingface.co/RadixArk/Qwen4-35B-A3B-Dflash2",
        ),
        programa(
            "llama.cpp",
            t!("Motor del orden por significado"),
            "MIT",
            "https://github.com/ggml-org/llama.cpp",
        ),
        modelo(
            "EmbeddingGemma 2",
            "EmbeddingGemma 2",
            t!("Modelo del orden por significado"),
            "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF",
        ),
        programa(
            "ScummVM",
            t!("Abre juegos antiguos"),
            "GPL-3.0-or-later",
            "https://github.com/scummvm/scummvm",
        ),
        programa(
            "Mast",
            t!("Abre los juegos de Windows"),
            "AGPL-3.0-only",
            "https://github.com/metalsharp/mast",
        ),
        programa(
            "EasyList",
            t!("Listas contra anuncios y rastreo del navegador"),
            t!("GPL-3.0-or-later o CC BY-SA 3.0"),
            "https://github.com/easylist/easylist",
        ),
    ]
    .into_iter()
    .collect::<Result<_, String>>()?;
    todas.push(Ficha {
        pieza: Pieza {
            nombre: t!("Visual C++, DirectX y .NET").to_owned(),
            version: String::new(),
            autores: vec!["Microsoft".to_owned()],
            web: "https://visualstudio.microsoft.com/license-terms/vs2022-cruntime/".to_owned(),
        },
        licencia: t!("Condiciones de Microsoft").into(),
        texto: t!(
            "Son de Microsoft y no son libres. Se descargan de su web solo si un juego de Windows los pide, y se \
             instalan dentro de la carpeta de los juegos. Al usarlos se aceptan sus condiciones, que están en su página."
        )
        .into(),
        aparte: Some((t!("Los piden algunos juegos de Windows"), Enlace::Pagina)),
    });
    Ok(todas)
}

/// Todo lo ajeno: primero lo que se descarga aparte y después lo que va dentro.
///
/// # Errors
/// Si alguna de las dos listas está dañada.
pub fn todo() -> Result<Vec<Ficha>, String> {
    let mut todo = aparte()?;
    todo.extend(dentro()?);
    Ok(todo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_lista_trae_cada_pieza_con_su_texto() {
        let fichas = dentro().expect("lista");
        for nombre in ["rune", "librqbit", "tokio", "rusqlite", "arti-client"] {
            let ficha = fichas.iter().find(|f| f.pieza.nombre == nombre);
            let ficha = ficha.unwrap_or_else(|| panic!("falta {nombre}"));
            assert!(ficha.texto.len() > 200, "{nombre} sin texto");
        }
        // El aviso que pide conservar la variante de librqbit.
        assert!(
            fichas
                .iter()
                .any(|f| f.pieza.nombre == "librqbit" && f.texto.contains("Copyright 2026 Piwqust"))
        );
    }

    #[test]
    fn los_parrafos_se_juntan_sin_perder_palabras() {
        let largo = "Se permite usar, copiar y repartir este programa para lo que se quiera";
        assert_eq!(
            en_parrafos(&format!(
                "   Título\n\n   {largo}\n   sin pagar.\n\nFirma\nOtra"
            )),
            format!("Título\n\n{largo} sin pagar.\n\nFirma\nOtra")
        );
        for f in dentro().expect("lista") {
            let parrafos = en_parrafos(&f.texto);
            assert!(
                f.texto.split_whitespace().eq(parrafos.split_whitespace()),
                "{}",
                f.pieza.nombre
            );
        }
    }

    #[test]
    fn lo_que_se_descarga_aparte_lleva_su_licencia_entera_y_su_origen() {
        const MARCAS: [(&str, &str); 10] = [
            ("AGPL-3.0", "GNU AFFERO GENERAL PUBLIC LICENSE"),
            ("LGPL-2.1", "GNU LESSER GENERAL PUBLIC LICENSE"),
            ("GPL-3.0", "Version 3, 29 June 2007"),
            ("GPL-2.0", "Version 2, June 1991"),
            ("MPL-2.0", "Mozilla Public License Version 2.0"),
            ("Apache-2.0", "Apache License"),
            ("PSF-2.0", "PYTHON SOFTWARE FOUNDATION LICENSE"),
            ("BSD-3-Clause", "Redistribution and use in source"),
            ("BSL-1.0", "Boost Software License"),
            ("MIT", "Permission is hereby granted"),
        ];
        let aparte = aparte().expect("textos");
        for f in &aparte {
            let nombre = &f.pieza.nombre;
            assert!(f.pieza.web.starts_with("https://"), "{nombre}");
            if f.pieza.autores.first().is_some_and(|a| a == "Microsoft") {
                continue;
            }
            let marca = MARCAS.iter().find(|(l, _)| f.licencia.contains(l));
            let (_, marca) = marca.unwrap_or_else(|| panic!("{nombre}: {}", f.licencia));
            assert!(f.texto.contains(marca), "{nombre} sin su texto");
        }
        // Una pieza nueva que la app se baje tiene que salir aquí.
        for pieza in undaload_engines::piezas::Pieza::TODAS {
            let suyo = pieza.nombre().to_lowercase();
            assert!(
                aparte.iter().any(|f| f.pieza.nombre.to_lowercase() == suyo),
                "falta {suyo}"
            );
        }
    }

    #[test]
    fn los_datos_de_pais_dbip_muestran_origen_licencia_y_atribucion() {
        let fichas = dentro().expect("lista");
        let ficha = fichas
            .iter()
            .find(|f| f.pieza.nombre == "DB-IP Lite (país)")
            .expect("ficha DB-IP");
        assert_eq!(ficha.licencia.as_ref(), "CC-BY-4.0");
        assert_eq!(ficha.pieza.version, "2026-12, base incluida sin modificar");
        assert_eq!(ficha.pieza.autores, vec!["DB-IP.com".to_owned()]);
        assert_eq!(ficha.pieza.web, "https://db-ip.com/db/lite.php");
        assert!(ficha.texto.contains("DB-IP.com"));
        assert!(
            ficha
                .texto
                .contains("https://creativecommons.org/licenses/by/4.0/")
        );
        assert!(
            ficha
                .texto
                .contains("https://creativecommons.org/licenses/by/4.0/legalcode")
        );
        assert!(ficha.texto.contains("sin cambios"));
    }
}

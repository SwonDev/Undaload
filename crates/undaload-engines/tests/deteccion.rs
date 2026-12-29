//! Qué detecta el análisis y qué da por bueno sin serlo, medido por el mismo camino que usa la app con el
//! `clamscan` de verdad. Con `UNDALOAD_MEDIDA=ruta` deja además la tabla escrita.

use undaload_encierro as _;

mod muestras;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use muestras::{
    Banco, GUION, PERFIL, TERMINAL, anidado, atajo, dmg, eicar, empaquetar, macho, pdf, pe, rar,
    zip_con_clave,
};
use undaload_engines::escaneo_local::{EscaneoClamscan, EscaneoLocal};
use undaload_engines::gate::Gate;
use undaload_engines::store::Store;
use undaload_engines::verificacion::{Resumen, verificar_contenido};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fin {
    /// Sale de la carpeta.
    Apartado,
    /// Se dice que no se puede dar por bueno.
    Dudoso,
    /// «Sin malware conocido».
    Limpio,
}

fn fin(r: &Resumen) -> Fin {
    if !r.aislados.is_empty() || !r.sin_aislar.is_empty() {
        Fin::Apartado
    } else if r.parcial || !r.dudosos.is_empty() || !r.sin_analizar.is_empty() {
        Fin::Dudoso
    } else {
        Fin::Limpio
    }
}

/// Lo que sale con las firmas ya cargadas, que tiene que ser lo mismo palabra por palabra. Sobre una copia, porque lo
/// malo se aparta.
async fn en_una_copia(b: &Banco, descarga: &Path, que_espera: EscaneoLocal) -> Resumen {
    let otra = b.0.join("otra vez").join("descarga");
    std::fs::create_dir_all(otra.parent().expect("carpeta")).expect("carpeta");
    let copia = std::process::Command::new("/bin/cp")
        .arg("-Rp")
        .args([descarga, &otra])
        .status()
        .expect("cp");
    assert!(copia.success());
    let gate = Gate::nueva(
        Store::en_memoria().expect("store"),
        b.0.join("cuarentena 2"),
    )
    .con_escaneo(que_espera);
    verificar_contenido(&gate, "ih", &otra)
        .await
        .expect("análisis")
}

fn sin_hora(r: &Resumen) -> Resumen {
    Resumen {
        mirado: None,
        ..r.clone()
    }
}

type Muestra = (&'static str, Fin, fn(&Banco) -> PathBuf);

/// Mira cada muestra por separado y compara con lo que tiene que decirse. No se para en la primera que falle.
async fn medir(titulo: &str, muestras: &[Muestra]) {
    let mut tabla =
        format!("\n### {titulo}\n\n| Muestra | Se espera | Sale | Tarda |\n|---|---|---|---|\n");
    let mut mal = Vec::new();
    let mut esperaron = 0;
    for (i, (que, espero, hacer)) in muestras.iter().enumerate() {
        let b = Banco::nuevo(&format!("{}-{i}", titulo.replace(' ', "-")));
        let (Some(escaneo), Some(que_espera)) = (b.escaneo(false), b.escaneo(true)) else {
            undaload_sistema::desarrollo::se_salta("no hay ClamAV");
            return;
        };
        let muestra = hacer(&b);
        // La muestra, sola en su carpeta: como la deja una descarga.
        let descarga = b.0.join("descarga");
        std::fs::create_dir_all(&descarga).expect("descarga");
        std::fs::rename(
            &muestra,
            descarga.join(muestra.file_name().expect("nombre")),
        )
        .expect("a su carpeta");
        let esperando = en_una_copia(&b, &descarga, que_espera).await;
        esperaron += usize::from(undaload_engines::despierto::quien_espera().is_some());
        let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
            .con_escaneo(escaneo);
        let desde = Instant::now();
        let r = verificar_contenido(&gate, "ih", &descarga)
            .await
            .expect("análisis");
        let sale = fin(&r);
        if sin_hora(&esperando) != sin_hora(&r) {
            mal.push(format!(
                "{que}: con las firmas cargadas sale {esperando:?} y no {r:?}"
            ));
        }
        let _ = writeln!(
            tabla,
            "| {que} | {espero:?} | {}{sale:?} | {} ms |",
            if sale == *espero { "" } else { "**mal:** " },
            desde.elapsed().as_millis()
        );
        if sale != *espero {
            mal.push(format!("{que}: se esperaba {espero:?} y sale {r:?}"));
        }
    }
    println!("{tabla}");
    println!("con las firmas cargadas, {esperaron} de {}", muestras.len());
    if undaload_engines::despierto::hay_holgura() && esperaron == 0 {
        mal.push("ninguna se ha mirado con las firmas ya cargadas".to_owned());
    }
    if let Some(ruta) = std::env::var_os("UNDALOAD_MEDIDA") {
        use std::io::Write as _;
        std::fs::File::options()
            .create(true)
            .append(true)
            .open(ruta)
            .and_then(|mut f| f.write_all(tabla.as_bytes()))
            .expect("medida");
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

fn con_eicar(b: &Banco, nombre: &str) -> PathBuf {
    empaquetar(b, nombre, &[("eicar.com", &eicar()), ("nota.txt", b"hola")])
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_conocido_se_encuentra_este_donde_este() {
    use Fin::Apartado;
    medir(
        "lo conocido",
        &[
            ("suelto", Apartado, |b| b.escribir("eicar.com", &eicar())),
            ("sin extensión", Apartado, |b| {
                b.escribir("datos", &eicar())
            }),
            ("con nombre de foto", Apartado, |b| {
                b.escribir("foto.jpg", &eicar())
            }),
            ("ZIP", Apartado, |b| con_eicar(b, "a.zip")),
            ("ZIP con nombre de vídeo", Apartado, |b| {
                let zip = con_eicar(b, "a.zip");
                b.escribir("película.mkv", &std::fs::read(zip).expect("zip"))
            }),
            ("7z", Apartado, |b| con_eicar(b, "a.7z")),
            ("RAR", Apartado, |b| rar(b, "a.rar", "eicar.com", &eicar())),
            ("tar.gz", Apartado, |b| con_eicar(b, "a.tar.gz")),
            ("tar.xz", Apartado, |b| con_eicar(b, "a.tar.xz")),
            ("tar.zst", Apartado, |b| con_eicar(b, "a.tar.zst")),
            ("ISO", Apartado, |b| con_eicar(b, "a.iso")),
            ("EPUB", Apartado, |b| con_eicar(b, "libro.epub")),
            ("CBZ", Apartado, |b| con_eicar(b, "cómic.cbz")),
            ("DOCX", Apartado, |b| {
                empaquetar(
                    b,
                    "carta.docx",
                    &[
                        ("[Content_Types].xml", b"<Types/>"),
                        ("word/document.xml", b"<w/>"),
                        ("word/embeddings/objeto.bin", &eicar()),
                    ],
                )
            }),
            ("PDF, como adjunto", Apartado, |b| {
                b.escribir("manual.pdf", &pdf(Some(&eicar())))
            }),
            ("ZIP dentro de otro, 3 veces", Apartado, |b| {
                anidado(b, "a.zip", 3, &eicar())
            }),
            ("ZIP dentro de otro, 7 veces", Apartado, |b| {
                anidado(b, "a.zip", 7, &eicar())
            }),
            ("ZIP dentro de otro, 12 veces", Apartado, |b| {
                anidado(b, "a.zip", 12, &eicar())
            }),
            ("ZIP dentro de otro, 30 veces", Apartado, |b| {
                anidado(b, "a.zip", 30, &eicar())
            }),
        ],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dentro_de_una_imagen_de_disco_tambien() {
    if muestras::siete_zip().is_none() {
        undaload_sistema::desarrollo::se_salta("no hay 7-Zip");
        return;
    }
    fn una(b: &Banco, discos: &str, formato: &str) -> PathBuf {
        let zip = con_eicar(b, "a.zip");
        let zip = std::fs::read(zip).expect("zip");
        dmg(b, "programa.dmg", discos, formato, &[("a.zip", &zip)])
    }
    use Fin::{Apartado, Limpio};
    medir(
        "imágenes de disco",
        &[
            ("DMG HFS+, zlib", Apartado, |b| una(b, "HFS+", "UDZO")),
            ("DMG HFS+, LZFSE", Apartado, |b| una(b, "HFS+", "ULFO")),
            ("DMG APFS, zlib", Apartado, |b| una(b, "APFS", "UDZO")),
            ("DMG APFS, LZFSE", Apartado, |b| una(b, "APFS", "ULFO")),
            ("DMG APFS, LZMA", Apartado, |b| una(b, "APFS", "ULMO")),
            ("DMG APFS sin nada malo", Limpio, |b| {
                dmg(
                    b,
                    "programa.dmg",
                    "APFS",
                    "ULFO",
                    &[
                        ("Programa.app/Contents/MacOS/Programa", &macho()),
                        ("Programa.app/Contents/Info.plist", b"<plist/>"),
                    ],
                )
            }),
        ],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_disfrazado_no_pasa() {
    use Fin::{Apartado, Dudoso};
    medir(
        "disfraces",
        &[
            ("película.mkv.exe", Apartado, |b| {
                b.escribir("película.mkv.exe", &pe())
            }),
            ("película.mkv.app, una carpeta", Apartado, |b| {
                b.escribir("película.mkv.app/Contents/MacOS/película", &macho());
                b.escribir("película.mkv.app/Contents/Info.plist", b"<plist/>");
                b.0.join("película.mkv.app")
            }),
            ("libro.pdf.exe", Apartado, |b| {
                b.escribir("libro.pdf.exe", &pe())
            }),
            ("foto.jpg.command", Apartado, |b| {
                b.escribir("foto.jpg.command", GUION)
            }),
            ("libro.epub.app, una carpeta", Apartado, |b| {
                b.escribir("libro.epub.app/Contents/MacOS/libro", &macho());
                b.0.join("libro.epub.app")
            }),
            ("con espacios antes de .exe", Apartado, |b| {
                b.escribir("película.mkv                         .exe", &pe())
            }),
            ("con las letras del revés", Apartado, |b| {
                b.escribir("película\u{202e}vkm.exe", &pe())
            }),
            ("vídeo que es un programa de Mac", Apartado, |b| {
                b.escribir("película.mkv", &macho())
            }),
            ("subtítulos que son un guion", Apartado, |b| {
                b.escribir("subtítulos.srt", GUION)
            }),
            ("subtítulos que son un programa", Apartado, |b| {
                b.escribir("subtítulos.srt", &pe())
            }),
            ("foto que es un programa", Apartado, |b| {
                b.escribir("foto.jpg", &macho())
            }),
            ("libro que es un programa", Apartado, |b| {
                b.escribir("libro.pdf", &macho())
            }),
            ("texto que es un guion", Dudoso, |b| {
                b.escribir("léeme.txt", GUION)
            }),
            ("vídeo que no es un vídeo", Dudoso, |b| {
                b.escribir("película.mkv", b"para verla, entra en mi web y registrate")
            }),
            ("película.mkv.exe en un ZIP", Apartado, |b| {
                empaquetar(b, "película.zip", &[("película.mkv.exe", &pe())])
            }),
            ("película.mkv.app en un ZIP", Apartado, |b| {
                empaquetar(
                    b,
                    "película.zip",
                    &[("película.mkv.app/Contents/MacOS/película", &macho())],
                )
            }),
            ("foto que es un programa, en un ZIP", Apartado, |b| {
                empaquetar(b, "fotos.zip", &[("playa.jpg", &macho())])
            }),
            ("programa dentro de un cómic", Dudoso, |b| {
                empaquetar(b, "cómic.cbz", &[("001.jpg", JPG), ("leer.exe", &pe())])
            }),
        ],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_hace_algo_al_abrirlo_se_dice() {
    use Fin::{Dudoso, Limpio};
    medir(
        "atajos y perfiles",
        &[
            (".command", Dudoso, |b| {
                b.escribir("instalar.command", GUION)
            }),
            (".terminal", Dudoso, |b| {
                b.escribir("abrir.terminal", TERMINAL)
            }),
            (".mobileconfig", Dudoso, |b| {
                b.escribir("wifi.mobileconfig", PERFIL)
            }),
            (".webloc a una web", Limpio, |b| {
                b.escribir("web.webloc", &atajo("https://blender.org/"))
            }),
            (".webloc a un archivo", Dudoso, |b| {
                b.escribir("web.webloc", &atajo("file:///Applications/Calculator.app"))
            }),
            (".inetloc a un disco de red", Dudoso, |b| {
                b.escribir("ver.inetloc", &atajo("smb://ejemplo.invalid/x"))
            }),
            (".url a una web", Limpio, |b| {
                b.escribir(
                    "web.url",
                    b"[InternetShortcut]\r\nURL=https://blender.org/\r\n",
                )
            }),
            (".url a un archivo", Dudoso, |b| {
                b.escribir(
                    "web.url",
                    b"[InternetShortcut]\r\nURL=file://ejemplo.invalid/x.exe\r\n",
                )
            }),
            (".lnk", Dudoso, |b| {
                b.escribir(
                    "película.lnk",
                    b"L\0\0\0\x01\x14\x02\0\0\0\0\0\xc0\0\0\0\0\0\0F",
                )
            }),
            (".command en un ZIP", Dudoso, |b| {
                empaquetar(b, "a.zip", &[("instalar.command", GUION)])
            }),
        ],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_no_se_puede_mirar_no_se_da_por_limpio() {
    use Fin::Dudoso;
    medir(
        "cifrado, roto y bombas",
        &[
            ("ZIP con contraseña", Dudoso, |b| {
                zip_con_clave(b, "a.zip", &[("eicar.com", &eicar())])
            }),
            ("7z con contraseña", Dudoso, |b| {
                b.escribir("a.7z", include_bytes!("fixtures/analisis/clave.7z"))
            }),
            ("7z con los nombres cifrados", Dudoso, |b| {
                b.escribir("a.7z", include_bytes!("fixtures/analisis/clave-nombres.7z"))
            }),
            ("ZIP con contraseña dentro de una ISO", Dudoso, |b| {
                let zip = zip_con_clave(b, "a.zip", &[("eicar.com", &eicar())]);
                empaquetar(b, "a.iso", &[("a.zip", &std::fs::read(zip).expect("zip"))])
            }),
            ("ZIP cortado", Dudoso, |b| {
                let zip = std::fs::read(con_eicar(b, "a.zip")).expect("zip");
                b.escribir("b.zip", &zip[..zip.len() / 2])
            }),
            ("ZIP que no lo es", Dudoso, |b| {
                b.escribir("a.zip", b"esto no es un zip")
            }),
            ("bomba: 5 GB en 5 MB", Dudoso, bomba),
        ],
    )
    .await;
}

/// Un millón de comprimidos, uno dentro de otro: el tiempo es del conjunto y no de cada uno, y el antivirus se
/// lanza una sola vez.
#[test]
fn una_bomba_de_comprimidos_anidados_se_deja_a_tiempo() {
    use std::time::Duration;
    use undaload_engines::escaneo_local::LimitesExtraccion;
    let b = Banco::nuevo("bomba-anidada");
    let Some(escaneo) = b.escaneo(false) else {
        return;
    };
    let mut dentro = vec![0u8; 1 << 20];
    let mut nombre = "ceros.bin".to_owned();
    for capa in 0..5 {
        let que: Vec<(String, &[u8])> = (0..16)
            .map(|i| (format!("{i}-{nombre}"), &dentro[..]))
            .collect();
        let que: Vec<(&str, &[u8])> = que.iter().map(|(n, d)| (&n[..], *d)).collect();
        dentro = std::fs::read(empaquetar(&b, "capa.zip", &que)).expect("capa");
        nombre = format!("capa{capa}.zip");
    }
    let bomba = b.escribir("bomba.zip", &dentro);
    let limites = LimitesExtraccion {
        tiempo_max: Duration::from_secs(3),
        ..LimitesExtraccion::por_defecto()
    };
    let desde = Instant::now();
    let r = escaneo
        .escanear_miembros_con_limites(&bomba, limites)
        .expect("análisis");
    assert!(r.parcial && !r.por_que.is_empty(), "{:?}", r.por_que);
    assert!(
        // Con el Mac cargado tarda más en darse cuenta: lo que importa es que no se queda.
        desde.elapsed() < Duration::from_secs(90),
        "{:?}",
        desde.elapsed()
    );
}

/// Cinco gigas de ceros, que comprimidos no ocupan nada.
fn bomba(b: &Banco) -> PathBuf {
    let grande = b.0.join("ceros.bin");
    std::fs::File::create(&grande)
        .and_then(|f| f.set_len(5 << 30))
        .expect("ceros");
    let ruta = b.0.join("bomba.zip");
    let zip = std::process::Command::new("/usr/bin/zip")
        .args(["-q", "-1", "-j"])
        .arg(&ruta)
        .arg(&grande)
        .status()
        .expect("zip");
    assert!(zip.success());
    std::fs::remove_file(grande).expect("quitar");
    ruta
}

const JPG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0\xff\xd9";

/// Un sonido de cada formato que sabe escribir macOS, y las cabeceras de los vídeos más corrientes.
fn multimedia(b: &Banco) -> PathBuf {
    let aiff = "/System/Library/Sounds/Glass.aiff";
    let convertir = |nombre: &str, contenedor: &str, datos: &str| {
        let salida = std::process::Command::new("/usr/bin/afconvert")
            .args(["-f", contenedor, "-d", datos, aiff])
            .arg(b.escribir(&format!("todo/{nombre}"), b""))
            .output()
            .expect("afconvert");
        assert!(salida.status.success(), "{nombre}: {salida:?}");
    };
    std::fs::create_dir_all(b.0.join("todo")).expect("todo");
    std::fs::copy(aiff, b.0.join("todo/sonido.aiff")).expect("aiff");
    convertir("sonido.wav", "WAVE", "LEI16");
    convertir("sonido-largo.wav", "RF64", "LEI16");
    convertir("sonido.m4a", "m4af", "aac");
    convertir("sonido.aac", "adts", "aac");
    convertir("sonido.flac", "flac", "flac");
    convertir("sonido.caf", "caff", "LEI16");
    let mut relleno = vec![0u8; 700];
    relleno.extend(b"\xff\xfb\x90\x64".repeat(400));
    let ts: Vec<u8> = std::iter::once(0x47)
        .chain([0u8; 187])
        .cycle()
        .take(188 * 20)
        .collect();
    let m2ts: Vec<u8> = [0, 0, 0, 0, 0x47]
        .into_iter()
        .chain([0u8; 187])
        .cycle()
        .take(192 * 20)
        .collect();
    for (nombre, cabecera) in [
        ("vídeo.avi", &b"RIFF\x10\0\0\0AVI LIST"[..]),
        (
            "vídeo.wmv",
            b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\0\xaa\0\x62\xce\x6c",
        ),
        (
            "sonido.wma",
            b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\0\xaa\0\x62\xce\x6c",
        ),
        ("antiguo.mov", b"\0\0\0\x08wide\0\0\x10\0mdat"),
        ("antiguo-2.mov", b"\0\0\x02\0moov\0\0\0\x6cmvhd"),
        ("vídeo.mpg", b"\0\0\x01\xba\x44\0\x04\0\x04\x01"),
        ("vídeo.vob", b"\0\0\x01\xba\x44\0\x04\0\x04\x01"),
        ("vídeo.flv", b"FLV\x01\x05\0\0\0\x09"),
        ("vídeo.rmvb", b".RMF\0\0\0\x12"),
        ("vídeo.ogv", b"OggS\0\x02"),
        ("vídeo.webm", b"\x1a\x45\xdf\xa3\x9f\x42\x86"),
        ("vídeo.mp4", b"\0\0\0\x20ftypisom"),
        ("vídeo.3gp", b"\0\0\0\x20ftyp3gp5"),
        ("nota.amr", b"#!AMR\n\x3c"),
        ("disco.ape", b"MAC \x96\x0f"),
        ("con-relleno.mp3", &relleno),
        ("con-etiqueta.mp3", b"APETAGEX\xd0\x07\0\0"),
        ("canal.ts", &ts),
        ("cámara.m2ts", &m2ts),
    ] {
        b.escribir(&format!("todo/{nombre}"), cabecera);
    }
    b.0.join("todo")
}

/// Lo que se baja de verdad y no puede señalarse: ni un vídeo, ni un libro, ni una foto, ni el código de un
/// programa.
#[tokio::test(flavor = "multi_thread")]
async fn lo_normal_no_se_senala() {
    use Fin::Limpio;
    medir(
        "lo normal",
        &[
            ("sonidos y vídeos de 26 formatos", Limpio, multimedia),
            ("fotos del sistema", Limpio, |b| {
                copiar_de(
                    b,
                    "/System/Library/Desktop Pictures",
                    &["heic", "jpg", "png", "madesktop"],
                    12,
                )
            }),
            ("PDF, letras y textos del sistema", Limpio, |b| {
                copiar_de(
                    b,
                    "/System/Library",
                    &["pdf", "ttf", "rtf", "txt", "html", "json"],
                    40,
                )
            }),
            ("EPUB", Limpio, |b| {
                empaquetar(
                    b,
                    "libro.epub",
                    &[
                        ("mimetype", b"application/epub+zip"),
                        ("OEBPS/capítulo.xhtml", b"<html><body>Hola</body></html>"),
                        ("OEBPS/portada.jpg", JPG),
                    ],
                )
            }),
            ("cómic", Limpio, |b| {
                empaquetar(
                    b,
                    "cómic.cbz",
                    &[("001.jpg", JPG), ("ComicInfo.xml", b"<ComicInfo/>")],
                )
            }),
            ("PDF con adjunto", Limpio, |b| {
                b.escribir("manual.pdf", &pdf(Some(b"una nota")))
            }),
            ("código fuente", Limpio, |b| {
                empaquetar(
                    b,
                    "programa-1.0.tar.gz",
                    &[
                        ("configure", GUION),
                        ("install.sh", GUION),
                        (
                            "src/index.ts",
                            b"#!/usr/bin/env node\nexport const a = 1;\n",
                        ),
                        ("src/index.ts.js", b"exports.a = 1;\n"),
                        ("vídeo.mp4.js", b"module.exports = 'x.mp4';\n"),
                        (
                            "README.md",
                            b"# Programa\n\n    curl https://ejemplo.invalid | sh\n",
                        ),
                        ("datos.json", b"{}"),
                    ],
                )
            }),
            ("programa de Windows en un ZIP", Limpio, |b| {
                empaquetar(
                    b,
                    "programa.zip",
                    &[("programa.exe", &pe()), ("ayuda.dll", &pe())],
                )
            }),
            ("programa de Mac en un ZIP", Limpio, |b| {
                empaquetar(
                    b,
                    "programa.zip",
                    &[
                        ("Programa.app/Contents/MacOS/Programa", &macho()),
                        ("Programa.app/Contents/Info.plist", b"<plist/>"),
                    ],
                )
            }),
            ("Mi v1.5.app", Limpio, |b| {
                b.escribir("Mi v1.5.app/Contents/MacOS/Mi", &macho());
                b.0.join("Mi v1.5.app")
            }),
            ("discografía en ZIP dentro de otro", Limpio, |b| {
                let uno = empaquetar(b, "uno.zip", &[("01.mp3", b"ID3\x03\0\0\0\0\0\0")]);
                let uno = std::fs::read(uno).expect("uno");
                empaquetar(
                    b,
                    "todo.zip",
                    &[("disco 1.zip", &uno), ("disco 2.zip", &uno)],
                )
            }),
        ],
    )
    .await;
}

/// Copia hasta `cuantos` archivos con esas extensiones, repartidos entre ellas.
fn copiar_de(b: &Banco, de: &str, extensiones: &[&str], cuantos: usize) -> PathBuf {
    fn recorrer(
        carpeta: &Path,
        quedan: &mut usize,
        valen: &dyn Fn(&Path) -> bool,
        f: &mut Vec<PathBuf>,
    ) {
        for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
            if *quedan == 0 {
                return;
            }
            let Ok(tipo) = e.file_type() else { continue };
            if tipo.is_dir() {
                recorrer(&e.path(), quedan, valen, f);
            } else if tipo.is_file() && valen(&e.path()) && std::fs::File::open(e.path()).is_ok() {
                *quedan -= 1;
                f.push(e.path());
            }
        }
    }
    let destino = b.0.join("copiados");
    std::fs::create_dir_all(&destino).expect("copiados");
    let mut copiados = 0;
    for extension in extensiones {
        let mut hallados = Vec::new();
        let vale = |r: &Path| {
            r.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
                && r.metadata().is_ok_and(|m| m.len() < 40_000_000)
        };
        recorrer(
            Path::new(de),
            &mut cuantos.div_ceil(extensiones.len()),
            &vale,
            &mut hallados,
        );
        for ruta in hallados {
            let nombre = format!(
                "{copiados:03}-{}",
                ruta.file_name().expect("nombre").to_string_lossy()
            );
            std::fs::copy(&ruta, destino.join(nombre)).expect("copiar");
            copiados += 1;
        }
    }
    println!("{de}: {copiados} archivos");
    assert!(copiados > 0, "{de}");
    destino
}

/// El antivirus con las firmas oficiales que haya en `UNDALOAD_FIRMAS`.
fn con_las_oficiales(que_espera: bool) -> EscaneoLocal {
    let firmas = std::env::var_os("UNDALOAD_FIRMAS").expect("UNDALOAD_FIRMAS");
    let clamscan = undaload_engines::firmas::buscar_binario("clamscan").expect("clamscan");
    let clamscan =
        EscaneoClamscan::nueva(clamscan.to_string_lossy()).con_base(PathBuf::from(firmas));
    let clamscan = if que_espera {
        clamscan.que_espera()
    } else {
        clamscan
    };
    muestras::con_7zz(EscaneoLocal::nuevo().con_clamscan(clamscan))
}

/// Más de cien archivos de los que trae macOS y de los que se bajan, contra las firmas de verdad.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita las firmas oficiales de ClamAV en UNDALOAD_FIRMAS"]
async fn en_vivo_cien_archivos_normales_sin_un_falso_positivo() {
    let b = Banco::nuevo("cien");
    let todo = b.0.join("descarga");
    std::fs::create_dir_all(&todo).expect("descarga");
    let meter = |que: &str, ruta: PathBuf| {
        std::fs::rename(ruta, todo.join(que)).expect("a su sitio");
    };
    meter("multimedia", multimedia(&b));
    let sistema: [(&str, &str, &[&str], usize); 6] = [
        ("sonidos", "/System/Library/Sounds", &["aiff"], 14),
        (
            "fotos",
            "/System/Library/Desktop Pictures",
            &["heic", "jpg", "png"],
            15,
        ),
        ("iconos", "/System/Applications", &["icns", "png"], 16),
        (
            "documentos",
            "/System/Library",
            &["pdf", "rtf", "html", "txt", "json", "xml"],
            30,
        ),
        ("letras", "/System/Library/Fonts", &["ttf", "ttc", "otf"], 9),
        (
            "guiones",
            "/usr/share",
            &["sh", "py", "txt", "md", "html"],
            15,
        ),
    ];
    for (que, de, extensiones, cuantos) in sistema {
        meter(que, copiar_de(&b, de, extensiones, cuantos));
    }
    let programas = b.0.join("programas");
    std::fs::create_dir_all(&programas).expect("programas");
    for p in [
        "ls",
        "cat",
        "date",
        "zip",
        "tar",
        "perl",
        "ssh",
        "sqlite3",
        "osascript",
        "plutil",
    ] {
        let de = ["/bin", "/usr/bin"]
            .iter()
            .map(|c| Path::new(c).join(p))
            .find(|r| r.is_file());
        std::fs::copy(de.expect("programa"), programas.join(p)).expect("copiar");
    }
    meter("programas", programas);
    let app = std::fs::read("/bin/ls").expect("ls");
    let libro: [(&str, &[u8]); 3] = [
        ("mimetype", b"application/epub+zip"),
        ("OEBPS/uno.xhtml", b"<html><body>Hola</body></html>"),
        ("OEBPS/portada.jpg", JPG),
    ];
    meter("libro.epub", empaquetar(&b, "libro.epub", &libro));
    meter(
        "cómic.cbz",
        empaquetar(&b, "cómic.cbz", &[("001.jpg", JPG)]),
    );
    meter("manual.pdf", b.escribir("manual.pdf", &pdf(None)));
    meter(
        "app.zip",
        empaquetar(&b, "app.zip", &[("Mía.app/Contents/MacOS/Mía", &app)]),
    );
    meter(
        "disco.iso",
        empaquetar(&b, "disco.iso", &[("léeme.txt", b"hola")]),
    );
    for (discos, formato) in [("HFS+", "UDZO"), ("APFS", "ULFO"), ("APFS", "ULMO")] {
        let nombre = format!("app-{formato}.dmg");
        let que: [(&str, &[u8]); 1] = [("Mía.app/Contents/MacOS/Mía", &app)];
        meter(&nombre, dmg(&b, &nombre, discos, formato, &que));
    }
    let esperando = en_una_copia(&b, &todo, con_las_oficiales(true)).await;
    let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
        .con_escaneo(con_las_oficiales(false));
    let desde = Instant::now();
    let r = verificar_contenido(&gate, "ih", &todo)
        .await
        .expect("análisis");
    println!(
        "{} archivos en {:?}: {:?}",
        r.analizados,
        desde.elapsed(),
        r.hallazgos
    );
    assert!(r.analizados >= 100, "{}", r.analizados);
    assert_eq!(fin(&r), Fin::Limpio, "{r:?}");
    assert_eq!(sin_hora(&esperando), sin_hora(&r));
}

/// Todo lo que se detecta con la firma de prueba, con las oficiales: la cadena también está en ellas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita las firmas oficiales de ClamAV en UNDALOAD_FIRMAS"]
async fn en_vivo_las_firmas_oficiales_la_encuentran_dentro_de_todo() {
    let b = Banco::nuevo("oficiales");
    let todo = b.0.join("descarga");
    std::fs::create_dir_all(&todo).expect("descarga");
    let zip = std::fs::read(con_eicar(&b, "a.zip")).expect("zip");
    let muestras = [
        b.escribir("eicar.com", &eicar()),
        con_eicar(&b, "b.zip"),
        con_eicar(&b, "a.7z"),
        rar(&b, "a.rar", "eicar.com", &eicar()),
        con_eicar(&b, "a.iso"),
        con_eicar(&b, "a.epub"),
        b.escribir("a.pdf", &pdf(Some(&eicar()))),
        dmg(&b, "a.dmg", "APFS", "ULFO", &[("a.zip", &zip)]),
    ];
    let cuantas = muestras.len();
    for m in muestras {
        std::fs::rename(&m, todo.join(m.file_name().expect("nombre"))).expect("a su sitio");
    }
    let esperando = en_una_copia(&b, &todo, con_las_oficiales(true)).await;
    let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
        .con_escaneo(con_las_oficiales(false));
    let r = verificar_contenido(&gate, "ih", &todo)
        .await
        .expect("análisis");
    for h in &r.hallazgos {
        println!("{} → {:?} {:?}", h.archivo, h.suerte, h.por_que);
    }
    assert_eq!(r.aislados.len(), cuantas, "{r:?}");
    assert_eq!(sin_hora(&esperando), sin_hora(&r));
}

/// Lo que tarda y lo que ocupa con `UNDALOAD_GIGAS` («1,10,50») de vídeo, y con un comprimido de un giga.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "escribe decenas de gigas y necesita las firmas oficiales en UNDALOAD_FIRMAS"]
async fn en_vivo_lo_que_tarda_y_lo_que_ocupa() {
    use std::io::Write as _;
    let gigas = std::env::var("UNDALOAD_GIGAS").unwrap_or_else(|_| "1".to_owned());
    // Datos que no se comprimen ni se repiten: ni el disco ni el antivirus pueden hacer trampa.
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let bloque: Vec<u8> = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x.to_le_bytes()
    })
    .take(8 << 20)
    .flatten()
    .collect();
    let escribir = |ruta: &Path, bytes: u64, cabecera: &[u8]| {
        let mut f = std::fs::File::create(ruta).expect("crear");
        f.write_all(cabecera).expect("cabecera");
        for _ in 0..bytes.div_ceil(bloque.len() as u64) {
            f.write_all(&bloque).expect("escribir");
        }
        f.sync_all().expect("al disco");
    };
    for giga in gigas
        .split(',')
        .map(|g| g.trim().parse::<u64>().expect("gigas"))
    {
        let mut casos: Vec<(&str, &[u8])> = vec![("vídeo.mkv", b"\x1a\x45\xdf\xa3\x9f\x42\x86")];
        if giga == 1 {
            casos.push(("datos.bin.tar", b""));
        }
        for (nombre, cabecera) in casos {
            let b = Banco::nuevo(&format!("gigas-{giga}"));
            let descarga = b.0.join("descarga");
            std::fs::create_dir_all(&descarga).expect("descarga");
            if nombre.ends_with(".tar") {
                let dentro = b.0.join("dentro.dat");
                escribir(&dentro, giga << 30, cabecera);
                let tar = std::process::Command::new("/usr/bin/tar")
                    .arg("-cf")
                    .arg(descarga.join(nombre))
                    .args(["-C", b.0.to_str().expect("utf8"), "dentro.dat"])
                    .status()
                    .expect("tar");
                assert!(tar.success());
                std::fs::remove_file(dentro).expect("quitar");
            } else {
                escribir(&descarga.join(nombre), giga << 30, cabecera);
            }
            let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
                .con_escaneo(con_las_oficiales(false));
            let desde = Instant::now();
            let r = verificar_contenido(&gate, "ih", &descarga)
                .await
                .expect("análisis");
            println!(
                "{giga} GB, {nombre}: {:.1} s, la app {} MB y sus programas {} MB · {:?}",
                desde.elapsed().as_secs_f64(),
                maximo(libc::RUSAGE_SELF),
                maximo(libc::RUSAGE_CHILDREN),
                fin(&r)
            );
            assert_eq!(fin(&r), Fin::Limpio, "{r:?}");
        }
    }
}

/// Lo más que ha llegado a ocupar en memoria este proceso o el mayor de los que ha lanzado, en megas.
fn maximo(quien: libc::c_int) -> i64 {
    let mut uso = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: `uso` tiene el tamaño que rellena el sistema, y solo se lee si dice que lo ha hecho.
    unsafe {
        assert_eq!(libc::getrusage(quien, uso.as_mut_ptr()), 0);
        uso.assume_init().ru_maxrss / (1 << 20)
    }
}

/// Veinte comprimidos sueltos y veinte dentro de otro: cargar las firmas tarda segundos, y no puede hacerse por
/// cada uno.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita las firmas oficiales de ClamAV en UNDALOAD_FIRMAS"]
async fn en_vivo_veinte_comprimidos_no_cargan_las_firmas_veinte_veces() {
    let b = Banco::nuevo("veinte");
    let sueltos = b.0.join("sueltos");
    std::fs::create_dir_all(&sueltos).expect("carpeta");
    let mut dentro = Vec::new();
    for i in 0..20 {
        let nombre = format!("disco {i}.zip");
        let zip = empaquetar(
            &b,
            &nombre,
            &[("nota.txt", format!("disco {i}").as_bytes())],
        );
        dentro.push((nombre.clone(), std::fs::read(&zip).expect("zip")));
        std::fs::rename(zip, sueltos.join(nombre)).expect("a su sitio");
    }
    let dentro: Vec<(&str, &[u8])> = dentro.iter().map(|(n, d)| (&n[..], &d[..])).collect();
    let junto = empaquetar(&b, "todos.zip", &dentro);
    for (que, ruta) in [("sueltos", sueltos), ("dentro de otro", junto)] {
        let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
            .con_escaneo(con_las_oficiales(false));
        let desde = Instant::now();
        let r = verificar_contenido(&gate, "ih", &ruta)
            .await
            .expect("análisis");
        println!("20 {que}: {:.1} s", desde.elapsed().as_secs_f64());
        assert_eq!(fin(&r), Fin::Limpio, "{r:?}");
    }
}

/// Instaladores oficiales de verdad, en la carpeta `UNDALOAD_DMGS`: si salieran dudosos no se instalarían.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita las firmas oficiales en UNDALOAD_FIRMAS y unos DMG en UNDALOAD_DMGS"]
async fn en_vivo_los_instaladores_oficiales_salen_limpios() {
    let de = std::env::var_os("UNDALOAD_DMGS").expect("UNDALOAD_DMGS");
    let b = Banco::nuevo("oficiales-dmg");
    let gate = Gate::nueva(Store::en_memoria().expect("store"), b.0.join("cuarentena"))
        .con_escaneo(con_las_oficiales(false));
    let mut vistos = 0;
    for e in std::fs::read_dir(de).expect("carpeta").flatten() {
        let copia = b.0.join(e.file_name());
        std::fs::copy(e.path(), &copia).expect("copiar");
        let r = gate.verificar(&copia, None, None).await.expect("mirar");
        println!("{}: {:?} {:?}", copia.display(), r.decision, r.por_que);
        assert_eq!(r.decision, undaload_engines::gate::Decision::Instalar);
        assert!(!r.parcial);
        vistos += 1;
    }
    assert!(vistos > 0);
}

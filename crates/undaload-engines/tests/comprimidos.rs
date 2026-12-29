//! Los comprimidos, con los programas de verdad: partidos, con contraseña, de cada formato, dañados y
//! hostiles. Las muestras RAR están hechas a propósito; lo demás se construye al momento.

use undaload_encierro as _;

#[expect(
    dead_code,
    reason = "la comparten varias pruebas y aquí no se usa entera"
)]
mod muestras;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use muestras::{Banco, siete_zip};
use undaload_engines::claves::Clave;
use undaload_engines::contenido::{self, Entrada};
use undaload_engines::crear::{Clase, Receta};
use undaload_engines::descomprimir::{Como, Cupo, Marcha, Salida, comprimidos, descomprimir};
use undaload_engines::gate::Gate;
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_engines::verificacion::verificar_contenido;
use undaload_engines::{abridor, trozos};

/// Las contraseñas que se saben son de toda la app: las pruebas que las usan van de una en una.
static A_SOLAS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `None` si en este Mac no hay 7-Zip.
async fn con_7zz() -> Option<tokio::sync::MutexGuard<'static, ()>> {
    let suyo = A_SOLAS.lock().await;
    let Some(programa) = siete_zip() else {
        undaload_sistema::desarrollo::se_salta("no hay 7-Zip");
        return None;
    };
    abridor::usar_7zz(Some(programa));
    Some(suyo)
}

fn fijo(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/comprimidos")
        .join(nombre)
}

/// Copia al banco las muestras que empiezan por `nombre`.
fn traer(b: &Banco, nombre: &str) {
    for e in fs::read_dir(fijo("")).expect("muestras").flatten() {
        let suyo = e.file_name().to_string_lossy().into_owned();
        if suyo.starts_with(&format!("{nombre}.")) {
            fs::copy(e.path(), b.0.join(&suyo)).expect("copiar");
        }
    }
}

fn sacar(archivo: &Path) -> Result<Salida, String> {
    descomprimir(archivo, &mut Cupo::default(), Como::default())
        .map_err(|e| e.to_string())
        .map(|s| s.expect("no estaba hecho"))
}

fn nombres(archivo: &Path) -> Vec<String> {
    let mut hay: Vec<String> = contenido::mirar(archivo)
        .unwrap_or_else(|e| panic!("{}: {e}", archivo.display()))
        .into_iter()
        .filter(|e| !e.carpeta)
        .map(|e| e.nombre)
        .collect();
    hay.sort();
    hay
}

fn hacer(programa: &str, argumentos: &[&str], en: &Path) {
    let fin = Command::new(programa)
        .args(argumentos)
        .current_dir(en)
        .stdin(Stdio::null())
        .output()
        .expect("programa");
    assert!(fin.status.success(), "{programa} {argumentos:?}: {fin:?}");
}

fn siete(argumentos: &[&str], en: &Path) {
    let programa = siete_zip().expect("7-Zip");
    hacer(&programa.to_string_lossy(), argumentos, en);
}

/// Lo que traen todas las muestras RAR.
fn es_el_cuento(carpeta: &Path) {
    let ruido = fs::read(carpeta.join("ruido.bin")).expect("ruido");
    assert_eq!(ruido.len(), 6000);
    let texto = fs::read_to_string(carpeta.join("Capítulo 1/ñandú.txt")).expect("cuento");
    assert!(texto.starts_with("Había una vez un ñandú."));
}

#[tokio::test(flavor = "multi_thread")]
async fn un_rar_partido_es_una_sola_cosa_y_se_abre_por_cualquiera_de_sus_trozos() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("rar-partido");
    traer(&b, "abierto");
    let cual = |n: u32| b.0.join(format!("abierto.part{n}.rar"));
    let c = trozos::de(&cual(2)).expect("va con otros");
    assert_eq!(c.principal, cual(1));
    assert_eq!((c.trozos.len(), c.falta()), (3, None));
    assert_eq!(comprimidos(&b.0), [cual(1)]);
    assert_eq!(nombres(&cual(1)), nombres(&cual(3)));
    // Uno de dentro, sin descomprimir los demás.
    let suelto = contenido::sacar(
        &cual(1),
        "Cuento de prueba/Capítulo 1/ñandú.txt",
        &b.0.join("uno"),
    )
    .expect("sacar uno");
    assert!(fs::read_to_string(suelto).expect("leer").contains("ñandú"));
    let fin = sacar(&cual(3)).expect("sacar");
    assert_eq!(fin.ruta, b.0.join("abierto"));
    assert!(fin.danados.is_empty());
    es_el_cuento(&fin.ruta);
}

#[tokio::test(flavor = "multi_thread")]
async fn dice_que_trozo_falta_aunque_sea_el_ultimo() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("rar-falta");
    traer(&b, "abierto");
    traer(&b, "viejo");
    for (quitar, queda, falta) in [
        (
            "abierto.part3.rar",
            "abierto.part1.rar",
            "abierto.part3.rar",
        ),
        (
            "abierto.part1.rar",
            "abierto.part2.rar",
            "abierto.part1.rar",
        ),
        ("viejo.part3.rar", "viejo.part2.rar", "viejo.part3.rar"),
    ] {
        fs::rename(b.0.join(quitar), b.0.join("aparte")).expect("quitar");
        let queda = b.0.join(queda);
        let dicho = trozos::de(&queda).and_then(|c| c.falta()).expect("falta");
        assert!(dicho.contains(falta), "{dicho}");
        let no = sacar(&queda).expect_err("no está entero");
        assert!(no.contains(falta), "{no}");
        fs::rename(b.0.join("aparte"), b.0.join(quitar)).expect("volver");
    }
    // Los demás formatos: un 7z y un ZIP cortados, y el ZIP partido de siempre.
    b.escribir("o/a.bin", &ruido(200_000));
    siete(&["a", "-v50k", "c.7z", "o"], &b.0);
    siete(&["a", "-v50k", "c.zip", "o"], &b.0);
    hacer(
        "/usr/bin/zip",
        &["-q", "-r", "-s", "64k", "p.zip", "o"],
        &b.0,
    );
    for (principal, ultimo) in [("c.7z.001", "c.7z.004"), ("p.zip", "p.z02")] {
        let principal = b.0.join(principal);
        let c = trozos::de(&principal).expect("va con otros");
        assert_eq!(c.falta(), None, "{c:?}");
        fs::rename(b.0.join(ultimo), b.0.join("aparte")).expect("quitar");
        let falta = trozos::de(&principal)
            .and_then(|c| c.falta())
            .expect("falta");
        assert!(falta.contains(ultimo), "{falta}");
        fs::rename(b.0.join("aparte"), b.0.join(ultimo)).expect("volver");
    }
    for principal in ["c.7z.001", "c.zip.001", "p.zip"] {
        let fin = sacar(&b.0.join(principal)).unwrap_or_else(|e| panic!("{principal}: {e}"));
        assert_eq!(
            fs::read(fin.ruta.join("a.bin")).expect("leer"),
            ruido(200_000)
        );
        fs::remove_dir_all(fin.ruta).expect("quitar");
    }
}

/// Bytes que no se comprimen, siempre los mismos.
fn ruido(cuantos: usize) -> Vec<u8> {
    let mut n = 0x2545_F491_4F6C_DD1D_u64;
    (0..cuantos)
        .map(|_| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n >> 32) as u8
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn la_contrasena_se_pide_una_vez_y_vale_para_los_demas() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("rar-clave");
    let clave = |t: &str| Clave::nueva(t).expect("clave");
    traer(&b, "con-clave");
    traer(&b, "cerrado");
    traer(&b, "solido");
    traer(&b, "viejo-cerrado");
    let con_clave = b.0.join("con-clave.part1.rar");
    let cerrado = b.0.join("cerrado.part2.rar");
    for archivo in [&con_clave, &cerrado] {
        let no = sacar(archivo).expect_err("sin contraseña");
        assert!(no.contains("contraseña"), "{no}");
        let mala = contenido::probar_clave(archivo, &clave("no es")).expect_err("no es");
        assert_eq!(mala.to_string(), "Con esa contraseña no se abre");
    }
    // Lo que lleva sí se ve cuando solo va cifrado lo de dentro; con la lista cifrada, no.
    assert!(contenido::mirar(&cerrado).is_err());
    contenido::probar_clave(&con_clave, &clave("cláve1")).expect("es esa");
    es_el_cuento(&sacar(&con_clave).expect("con la suya").ruta);
    // La misma abre los demás sin volver a preguntar.
    es_el_cuento(&sacar(&cerrado).expect("la recuerda").ruta);
    es_el_cuento(&sacar(&b.0.join("solido.rar")).expect("la recuerda").ruta);
    assert_eq!(nombres(&cerrado).len(), 3);
    contenido::probar_clave(&b.0.join("viejo-cerrado.rar"), &clave("no es")).expect_err("no es");
    // ZIP y 7z, con la lista cifrada y sin cifrar.
    b.escribir("o/a.txt", b"hola");
    siete(&["a", "-potra", "-mem=AES256", "z.zip", "o"], &b.0);
    siete(&["a", "-pmas", "-mhe=on", "s.7z", "o"], &b.0);
    for (nombre, suya) in [("z.zip", "otra"), ("s.7z", "mas")] {
        let archivo = b.0.join(nombre);
        assert!(sacar(&archivo).is_err(), "{nombre}");
        contenido::probar_clave(&archivo, &clave(suya)).expect(nombre);
        let fin = sacar(&archivo).expect(nombre);
        assert_eq!(fs::read(fin.ruta.join("a.txt")).expect("leer"), b"hola");
    }
    siete(&["a", "libre.7z", "o"], &b.0);
    let no = contenido::probar_clave(&b.0.join("libre.7z"), &clave("x")).expect_err("no lleva");
    assert_eq!(no.to_string(), "No lleva contraseña");
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_formato_se_ve_y_se_abre() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("formatos");
    b.escribir("Año/nota.txt", "año nuevo\n".repeat(300).as_bytes());
    b.escribir("Año/dos.bin", &ruido(3000));
    for (nombre, como) in [
        ("a.tar", "ustar"),
        ("a.cpio", "cpio"),
        ("a.xar", "xar"),
        ("a.zip", "zip"),
    ] {
        hacer(
            "/usr/bin/tar",
            &["--format", como, "-cf", nombre, "Año"],
            &b.0,
        );
    }
    for (nombre, filtro) in [
        ("a.tar.gz", "-z"),
        ("a.tar.bz2", "-j"),
        ("a.txz", "-J"),
        ("a.tar.lzma", "--lzma"),
        ("a.tar.lz", "--lzip"),
        ("a.tar.Z", "-Z"),
    ] {
        hacer("/usr/bin/tar", &[filtro, "-cf", nombre, "Año"], &b.0);
    }
    for nombre in ["b.7z", "b.wim", "b.zip"] {
        siete(&["a", nombre, "Año"], &b.0);
    }
    if let Some(zstd) = undaload_engines::firmas::buscar_binario("zstd") {
        hacer(
            &zstd.to_string_lossy(),
            &["-q", "a.tar", "-o", "a.tar.zst"],
            &b.0,
        );
    }
    b.escribir("a.deb", &deb(&b));
    hacer(
        "/usr/bin/zip",
        &["-q", "-fz", "-r", "zip64.zip", "Año"],
        &b.0,
    );
    let mut van = 0;
    let mut hay: Vec<PathBuf> = fs::read_dir(&b.0)
        .expect("listar")
        .flatten()
        .map(|e| e.path())
        .filter(|r| r.is_file())
        .collect();
    hay.sort();
    for archivo in hay {
        let dicho = archivo.display().to_string();
        if archivo.extension().is_some_and(|e| e == "deb") {
            // Se ve lo que trae; no se descomprime solo, porque es un programa de otro sistema.
            assert!(!comprimidos(&archivo).contains(&archivo));
            continue;
        }
        let dentro = nombres(&archivo);
        assert_eq!(dentro.len(), 2, "{dicho}: {dentro:?}");
        let fin = sacar(&archivo).unwrap_or_else(|e| panic!("{dicho}: {e}"));
        assert_eq!(
            fs::read(fin.ruta.join("dos.bin")).expect(&dicho),
            ruido(3000),
            "{dicho}"
        );
        let uno = dentro
            .iter()
            .find(|n| n.ends_with("nota.txt"))
            .expect("nota");
        let suelto = contenido::sacar(&archivo, uno, &b.0.join("uno")).expect(&dicho);
        assert!(
            fs::read_to_string(&suelto)
                .expect("leer")
                .starts_with("año nuevo")
        );
        fs::remove_file(suelto).expect("quitar");
        fs::remove_dir_all(fin.ruta).expect("quitar");
        van += 1;
    }
    assert!(van >= 13, "{van}");
    // Uno suelto no es una carpeta con uno dentro.
    fs::copy(b.0.join("Año/nota.txt"), b.0.join("nota.txt")).expect("copiar");
    hacer("/usr/bin/gzip", &["nota.txt"], &b.0);
    let fin = sacar(&b.0.join("nota.txt.gz")).expect("suelto");
    assert_eq!(fin.ruta, b.0.join("nota.txt"));
    assert!(fin.ruta.is_file());
}

/// Un paquete de Debian, con sus datos en otro dentro.
fn deb(b: &Banco) -> Vec<u8> {
    hacer("/usr/bin/tar", &["-cJf", "data.tar.xz", "Año"], &b.0);
    let datos = fs::read(b.0.join("data.tar.xz")).expect("datos");
    fs::remove_file(b.0.join("data.tar.xz")).expect("quitar");
    let mut hecho = b"!<arch>\n".to_vec();
    for (nombre, que) in [("debian-binary", &b"2.0\n"[..]), ("data.tar.xz", &datos)] {
        hecho.extend(
            format!(
                "{nombre:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
                0,
                0,
                0,
                100_644,
                que.len()
            )
            .bytes(),
        );
        hecho.extend(que);
        if que.len() % 2 == 1 {
            hecho.push(b'\n');
        }
    }
    hecho
}

#[tokio::test(flavor = "multi_thread")]
async fn de_un_deb_se_ve_lo_que_instala() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("deb");
    b.escribir("Año/nota.txt", b"hola");
    let suyo = deb(&b);
    let archivo = b.escribir("a.deb", &suyo);
    let hay: Vec<Entrada> = contenido::mirar(&archivo).expect("mirar");
    let nota = hay
        .iter()
        .find(|e| e.nombre.ends_with("nota.txt"))
        .unwrap_or_else(|| panic!("{hay:?}"));
    let suelto = contenido::sacar(&archivo, &nota.nombre, &b.0.join("uno")).expect("sacar");
    assert_eq!(fs::read(suelto).expect("leer"), b"hola");
}

#[tokio::test(flavor = "multi_thread")]
async fn de_uno_danado_se_salva_lo_que_se_puede_y_solo_si_se_pide() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("danado");
    traer(&b, "abierto");
    let trozo = b.0.join("abierto.part2.rar");
    let mut datos = fs::read(&trozo).expect("leer");
    datos[1500..1510].fill(0x55);
    fs::write(&trozo, datos).expect("romper");
    let primero = b.0.join("abierto.part1.rar");
    let no = sacar(&primero).expect_err("está roto");
    assert!(no.contains("dañado"), "{no}");
    assert!(!b.0.join("abierto").exists());
    let como = Como {
        lo_que_se_pueda: true,
        ..Como::default()
    };
    let fin = descomprimir(&primero, &mut Cupo::default(), como)
        .expect("salvar")
        .expect("nuevo");
    assert_eq!(fin.ruta, b.0.join("abierto (incompleto)"));
    assert_eq!(fin.danados, ["Cuento de prueba/ruido.bin"]);
    assert!(fin.ruta.join("ruido (dañado).bin").is_file());
    assert!(fin.ruta.join("otro.bin").is_file());
    // Un ZIP cortado por la mitad ha perdido su índice, y lo que llegó se salva.
    for n in 0..60 {
        b.escribir(&format!("o/{n:02}.txt"), &ruido(500));
    }
    siete(&["a", "entero.zip", "o"], &b.0);
    let entero = fs::read(b.0.join("entero.zip")).expect("leer");
    let cortado = b.escribir("cortado.zip", &entero[..entero.len() / 2]);
    assert!(sacar(&cortado).is_err());
    let fin = descomprimir(&cortado, &mut Cupo::default(), como)
        .expect("salvar")
        .expect("nuevo");
    let salvados = fs::read_dir(&fin.ruta).expect("listar").count();
    assert!((20..=40).contains(&salvados), "{salvados}");
    assert!(!fin.danados.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn se_para_y_espera_cuando_se_pide() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("marcha");
    for n in 0..6 {
        b.escribir(&format!("o/{n}.bin"), &ruido(300_000));
    }
    siete(&["a", "-mx=5", "g.7z", "o"], &b.0);
    let archivo = b.0.join("g.7z");
    let marcha = Marcha::default();
    marcha.pausar(true);
    std::thread::scope(|hilos| {
        let hecho = hilos.spawn(|| {
            let como = Como {
                marcha: Some(&marcha),
                ..Como::default()
            };
            descomprimir(&archivo, &mut Cupo::default(), como).map_err(|e| e.to_string())
        });
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(!hecho.is_finished(), "en pausa no avanza");
        marcha.parar();
        let no = hecho.join().expect("hilo").expect_err("parado");
        assert_eq!(no, "se ha dejado a medias");
    });
    assert!(!b.0.join("g").exists());
    let ocultas = fs::read_dir(&b.0)
        .expect("listar")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .count();
    assert_eq!(ocultas, 0);
    let marcha = Marcha::default();
    let como = Como {
        marcha: Some(&marcha),
        ..Como::default()
    };
    descomprimir(&archivo, &mut Cupo::default(), como).expect("entero");
    assert!(marcha.parte().is_some_and(|p| p > 0.9), "{marcha:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn los_nombres_de_un_zip_antiguo_salen_bien_y_dos_iguales_no_se_pisan() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("nombres");
    for (nombre, bytes, esperado) in [
        ("dos.zip", &b"canci\xa2n a\xa4o.txt"[..], "canción año.txt"),
        ("windows.zip", b"canci\xf3n a\xf1o.txt", "canción año.txt"),
        (
            "ruso.zip",
            b"\xaf\xe0\xa8\xa2\xa5\xe2 \xac\xa8\xe0.txt",
            "привет мир.txt",
        ),
        (
            "japones.zip",
            b"\x93\xfa\x96{\x8c\xea\x82\xcc\x83t\x83@\x83C\x83\x8b.txt",
            "日本語のファイル.txt",
        ),
    ] {
        let archivo = b.escribir(nombre, &zip_con(&[(bytes, b"a")]));
        let junto = |t: &str| -> String {
            // `tar` separa las tildes.
            objc2_foundation::NSString::from_str(t)
                .precomposedStringWithCanonicalMapping()
                .to_string()
        };
        let hay: Vec<String> = nombres(&archivo).iter().map(|n| junto(n)).collect();
        assert_eq!(hay, [esperado], "{nombre}");
        let fin = sacar(&archivo).expect(nombre);
        assert!(fin.ruta.join(esperado).is_file(), "{nombre}");
    }
    let iguales = b.escribir(
        "iguales.zip",
        &zip_con(&[(b"Nota.txt", b"uno"), (b"nota.txt", b"dos")]),
    );
    let fin = sacar(&iguales).expect("iguales");
    assert_eq!(fs::read_dir(fin.ruta).expect("listar").count(), 2);
    // El mismo nombre con la tilde junta y con la tilde suelta: en el disco de un Mac, uno pisaría al otro.
    let tildes = b.escribir(
        "tildes.zip",
        &zip_con(&[
            ("caf\u{e9}.txt".as_bytes(), b"uno"),
            ("cafe\u{301}.txt".as_bytes(), b"dos"),
        ]),
    );
    let fin = sacar(&tildes).expect("tildes");
    let mut dicen: Vec<Vec<u8>> = fs::read_dir(fin.ruta)
        .expect("listar")
        .flatten()
        .map(|e| fs::read(e.path()).expect("leer"))
        .collect();
    dicen.sort();
    assert_eq!(dicen, [b"dos".to_vec(), b"uno".to_vec()]);
    let hostil = b.escribir(
        "hostil.zip",
        &zip_con(&[
            (b"../../fuera.txt", b"x"),
            (b"/abs.txt", b"x"),
            (b"@lista", b"x"),
            (b"-o fuera", b"x"),
            (b"a[1]*.txt", b"x"),
        ]),
    );
    let fin = sacar(&hostil);
    assert!(!b.0.join("fuera.txt").exists() && !Path::new("/abs.txt").exists());
    if let Ok(fin) = fin {
        assert!(fin.ruta.starts_with(&b.0));
    }
    for raro in ["@lista", "-o fuera", "a[1]*.txt"] {
        let suelto = contenido::sacar(&hostil, raro, &b.0.join("uno")).expect(raro);
        assert_eq!(fs::read(suelto).expect("leer"), b"x");
    }
}

/// Un ZIP sin comprimir con esos nombres tal cual, sin decir en qué letras están.
fn zip_con(que: &[(&[u8], &[u8])]) -> Vec<u8> {
    let (mut hecho, mut indice) = (Vec::new(), Vec::new());
    for (nombre, datos) in que {
        let suma = suma(datos);
        let desde = hecho.len() as u32;
        let mut comun = Vec::new();
        for n in [20_u16, 0, 0, 0, 0x21] {
            comun.extend(n.to_le_bytes());
        }
        for n in [suma, datos.len() as u32, datos.len() as u32] {
            comun.extend(n.to_le_bytes());
        }
        comun.extend((nombre.len() as u16).to_le_bytes());
        comun.extend(0_u16.to_le_bytes());
        hecho.extend(b"PK\x03\x04");
        hecho.extend(&comun);
        hecho.extend(*nombre);
        hecho.extend(*datos);
        indice.extend(b"PK\x01\x02\x14\0");
        indice.extend(&comun);
        indice.extend([0; 10]);
        indice.extend(desde.to_le_bytes());
        indice.extend(*nombre);
    }
    let (en, mide, cuantos) = (hecho.len() as u32, indice.len() as u32, que.len() as u16);
    hecho.extend(indice);
    hecho.extend(b"PK\x05\x06\0\0\0\0");
    hecho.extend(cuantos.to_le_bytes());
    hecho.extend(cuantos.to_le_bytes());
    hecho.extend(mide.to_le_bytes());
    hecho.extend(en.to_le_bytes());
    hecho.extend([0; 2]);
    hecho
}

fn suma(datos: &[u8]) -> u32 {
    !datos.iter().fold(!0_u32, |mut c, b| {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        c
    })
}

/// El análisis de verdad, con la firma de prueba. `None` si en este Mac no hay ClamAV.
fn gate(b: &Banco) -> Option<Gate> {
    let store = Store::abrir(&b.0.join("undaload.db")).expect("base");
    Some(Gate::nueva(store, b.0.join("cuarentena")).con_escaneo(b.escaneo(true)?))
}

#[tokio::test(flavor = "multi_thread")]
async fn los_trozos_se_analizan_juntos_y_lo_que_se_dice_es_de_todos() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("analisis");
    let Some(gate) = gate(&b) else {
        undaload_sistema::desarrollo::se_salta("no hay ClamAV");
        return;
    };
    // Todos en una descarga: con todos, limpio; sin uno, no se sabe y se dice cuál falta.
    let bajada = b.0.join("bajada");
    fs::create_dir(&bajada).expect("carpeta");
    for n in 1..=3 {
        let nombre = format!("abierto.part{n}.rar");
        fs::copy(fijo(&nombre), bajada.join(nombre)).expect("copiar");
    }
    let r = verificar_contenido(&gate, "aa", &bajada)
        .await
        .expect("mirar");
    assert_eq!((r.analizados, r.parcial), (3, false), "{r:?}");
    assert!(
        r.dudosos.is_empty() && r.motores.contains(&"clamscan".to_owned()),
        "{r:?}"
    );
    fs::rename(bajada.join("abierto.part2.rar"), b.0.join("aparte")).expect("quitar");
    let r = verificar_contenido(&gate, "bb", &bajada)
        .await
        .expect("mirar");
    assert!(r.parcial && r.dudosos.len() == 2, "{r:?}");
    assert!(
        r.hallazgos[0].por_que[0].contains("abierto.part2.rar"),
        "{r:?}"
    );
    fs::rename(b.0.join("aparte"), bajada.join("abierto.part2.rar")).expect("volver");
    // Cada uno en su descarga: el segundo se mira con los demás, que están a su lado.
    let r = verificar_contenido(&gate, "cc", &bajada.join("abierto.part2.rar"))
        .await
        .expect("mirar");
    assert_eq!((r.analizados, r.parcial), (1, false), "{r:?}");
    // Con otro segundo trozo ya no es lo que se miró.
    let roto = bajada.join("abierto.part2.rar");
    let mut datos = fs::read(&roto).expect("leer");
    datos[1500] ^= 0xFF;
    fs::write(&roto, datos).expect("cambiar");
    let r = verificar_contenido(&gate, "dd", &bajada.join("abierto.part1.rar"))
        .await
        .expect("mirar");
    assert!(r.parcial, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_malo_repartido_o_cerrado_se_encuentra_y_se_apartan_todos_sus_trozos() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("malo");
    let Some(gate) = gate(&b) else {
        undaload_sistema::desarrollo::se_salta("no hay ClamAV");
        return;
    };
    b.escribir("o/a.bin", &ruido(100_000));
    b.escribir("o/z.com.txt", &muestras::eicar());
    let bajada = b.0.join("bajada");
    fs::create_dir(&bajada).expect("carpeta");
    siete(&["a", "-v40k", "bajada/m.7z", "o"], &b.0);
    let r = verificar_contenido(&gate, "aa", &bajada)
        .await
        .expect("mirar");
    assert_eq!(r.aislados.len(), 3, "{r:?}");
    assert_eq!(fs::read_dir(&bajada).expect("listar").count(), 0);
    // Con contraseña no se sabe; al dar con ella, sí.
    siete(&["a", "-pabrete", "-mhe=on", "bajada/c.7z", "o"], &b.0);
    let r = verificar_contenido(&gate, "bb", &bajada)
        .await
        .expect("mirar");
    assert!(r.parcial && r.aislados.is_empty(), "{r:?}");
    let clave = Clave::nueva("abrete").expect("clave");
    contenido::probar_clave(&bajada.join("c.7z"), &clave).expect("es esa");
    let r = verificar_contenido(&gate, "bb", &bajada)
        .await
        .expect("mirar");
    assert_eq!(r.aislados, ["c.7z"], "{r:?}");
}

#[test]
fn todo_lo_que_se_abre_se_analiza_por_dentro() {
    use undaload_engines::politica::TipoArchivo;
    for nombre in [
        "a.zip",
        "a.zipx",
        "a.7z",
        "a.rar",
        "a.tar",
        "a.cab",
        "a.lzh",
        "a.lha",
        "a.arj",
        "a.cpio",
        "a.xar",
        "a.wim",
        "a.gz",
        "a.bz2",
        "a.xz",
        "a.zst",
        "a.lz4",
        "a.lzma",
        "a.br",
        "a.lz",
        "a.Z",
        "a.tgz",
        "a.tbz",
        "a.tbz2",
        "a.txz",
        "a.tzst",
        "a.tlz",
        "a.taz",
        "a.cpgz",
        "a.part2.rar",
        "a.r07",
        "a.7z.003",
        "a.zip.001",
        "a.z01",
        "peli.mkv.001",
    ] {
        let ruta = Path::new(nombre);
        assert!(
            undaload_engines::descomprimir::es_comprimido(ruta),
            "{nombre}"
        );
        assert!(TipoArchivo::de(ruta).scan_miembros(), "{nombre}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn se_hacen_con_contrasena_y_en_trozos_y_se_vuelven_a_abrir() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("crear");
    let bajadas = b.0.join("bajadas");
    let store = Store::abrir(&b.0.join("undaload.db")).expect("base");
    let m = EngineManager::nueva(store).con_rqbit_persistente(&bajadas, &b.0.join("sesion"));
    let grande = b.escribir("bajadas/Año/a.bin", &ruido(2_500_000));
    b.escribir("bajadas/Año/.DS_Store", b"x");
    b.escribir("bajadas/Año/._a.bin", b"x");
    for (clase, nombre, clave) in [
        (Clase::Zip, "uno", "avestruz 7"),
        (Clase::SieteZ, "dos", "ñandú 7"),
    ] {
        let clave = Clave::nueva(clave).expect("clave");
        let receta = Receta {
            clase,
            clave: Some(clave.clone()),
            trozo: Some(1 << 20),
        };
        let marcha = std::sync::Arc::new(Marcha::default());
        let hecho = m
            .comprimir(
                "Comprimir",
                vec![bajadas.join("Año")],
                bajadas.clone(),
                nombre,
                receta,
                marcha.clone(),
            )
            .await
            .expect(nombre);
        let carpeta = bajadas.join(format!("{nombre} en trozos"));
        assert_eq!(hecho.quedan, std::slice::from_ref(&carpeta));
        let primero = comprimidos(&carpeta).pop().expect("primero");
        let c = trozos::de(&primero).expect("va en trozos");
        assert_eq!((c.trozos.len(), c.falta()), (3, None), "{c:?}");
        assert!(marcha.parte().is_some_and(|p| p > 0.4), "{marcha:?}");
        let mala = Clave::nueva("otra").expect("clave");
        assert!(
            contenido::probar_clave(&primero, &mala).is_err(),
            "{nombre}"
        );
        contenido::probar_clave(&primero, &clave).expect(nombre);
        let fin = sacar(&primero).expect(nombre);
        assert_eq!(
            fs::read_dir(&fin.ruta).expect("listar").count(),
            1,
            "{nombre}"
        );
        assert_eq!(
            fs::read(fin.ruta.join("a.bin")).expect("leer"),
            ruido(2_500_000)
        );
    }
    // En un ZIP, una con eñes no la entendería otro programa.
    let receta = Receta {
        clave: Some(Clave::nueva("ñandú").expect("clave")),
        ..Receta::default()
    };
    assert!(receta.por_que_no().is_some_and(|no| no.contains("7z")));
    // Lo que cabe en un trozo sale entero.
    let receta = Receta {
        trozo: Some(1 << 30),
        ..Receta::default()
    };
    let hecho = m
        .comprimir(
            "Comprimir",
            vec![grande],
            bajadas.clone(),
            "tres",
            receta,
            Default::default(),
        )
        .await
        .expect("tres");
    assert_eq!(hecho.quedan, [bajadas.join("tres.zip")]);
}

/// Un disco de verdad, pequeño, que se quita al acabar.
struct Disco {
    punto: PathBuf,
}

impl Disco {
    fn nuevo(b: &Banco, formato: &str, megas: u32) -> Self {
        let nombre = formato.replace([' ', '-'], "");
        let imagen = b.0.join(format!("{nombre}.dmg"));
        let punto = b.0.join(format!("disco-{nombre}"));
        fs::create_dir_all(&punto).expect("punto");
        let ruta = |r: &Path| r.to_string_lossy().into_owned();
        hacer(
            "/usr/bin/hdiutil",
            &[
                "create",
                "-quiet",
                "-size",
                &format!("{megas}m"),
                "-fs",
                formato,
                "-volname",
                "PRUEBA",
                "-layout",
                "NONE",
                &ruta(&imagen),
            ],
            &b.0,
        );
        hacer(
            "/usr/bin/hdiutil",
            &[
                "attach",
                "-quiet",
                "-nobrowse",
                "-mountpoint",
                &ruta(&punto),
                &ruta(&imagen),
            ],
            &b.0,
        );
        Self { punto }
    }
}

impl Drop for Disco {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(&self.punto)
            .status();
    }
}

fn ocultas(en: &Path) -> usize {
    fs::read_dir(en)
        .expect("listar")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".undaload"))
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn con_el_disco_lleno_no_queda_nada_y_en_uno_de_los_de_antes_sale_todo() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("discos");
    b.escribir("o/a.bin", &vec![7; 60 << 20]);
    siete(&["a", "grande.7z", "o"], &b.0);
    let lleno = Disco::nuevo(&b, "APFS", 40);
    let suyo = lleno.punto.join("grande.7z");
    fs::copy(b.0.join("grande.7z"), &suyo).expect("copiar");
    let no = sacar(&suyo).expect_err("no cabe");
    assert!(no.contains("no cabe"), "{no}");
    assert_eq!(ocultas(&lleno.punto), 0);
    let fat = Disco::nuevo(&b, "MS-DOS FAT32", 200);
    // Lo normal, en FAT y en exFAT, sale: sin enlaces ni permisos.
    let exfat = Disco::nuevo(&b, "ExFAT", 200);
    for disco in [&fat, &exfat] {
        traer(&b, "abierto");
        for n in 1..=3 {
            let nombre = format!("abierto.part{n}.rar");
            fs::copy(b.0.join(&nombre), disco.punto.join(nombre)).expect("copiar");
        }
        es_el_cuento(
            &sacar(&disco.punto.join("abierto.part2.rar"))
                .expect("sacar")
                .ruta,
        );
        fs::write(disco.punto.join("nota.txt.gz"), gz(&b)).expect("escribir");
        let fin = sacar(&disco.punto.join("nota.txt.gz")).expect("suelto");
        assert_eq!(fs::read(fin.ruta).expect("leer"), b"hola");
        assert_eq!(ocultas(&disco.punto), 0);
    }
}

fn gz(b: &Banco) -> Vec<u8> {
    let nota = b.escribir("nota.txt", b"hola");
    hacer("/usr/bin/gzip", &["-kf", &nota.to_string_lossy()], &b.0);
    fs::read(b.0.join("nota.txt.gz")).expect("leer")
}

#[tokio::test(flavor = "multi_thread")]
async fn donde_se_distinguen_las_mayusculas_los_trozos_se_juntan_igual() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("mayusculas");
    let disco = Disco::nuevo(&b, "Case-sensitive APFS", 200);
    for (n, nombre) in [
        (1, "Abierto.part1.rar"),
        (2, "abierto.PART2.rar"),
        (3, "ABIERTO.part3.RAR"),
    ] {
        fs::copy(
            fijo(&format!("abierto.part{n}.rar")),
            disco.punto.join(nombre),
        )
        .expect("copiar");
    }
    let fin = sacar(&disco.punto.join("abierto.PART2.rar")).expect("sacar");
    es_el_cuento(&fin.ruta);
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_situacion_rara_se_dice_con_palabras() {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("raras");
    let vacio = b.escribir("vacio.zip", b"");
    let a_medias = b.escribir("a-medias.7z", b"7z\xbc\xaf\x27\x1c\0\x04");
    b.escribir("o/a.txt", b"hola");
    siete(&["a", "bien.7z", "o"], &b.0);
    let cerrado = b.0.join("cerrado.7z");
    fs::copy(b.0.join("bien.7z"), &cerrado).expect("copiar");
    fs::set_permissions(&cerrado, fs::Permissions::from_mode(0o000)).expect("permisos");
    std::os::unix::fs::symlink(b.0.join("bien.7z"), b.0.join("enlace.7z")).expect("enlace");
    for (archivo, dice) in [
        (vacio, "vacío"),
        (a_medias, "dañado"),
        (cerrado, "permiso"),
        (b.0.join("no está.7z"), "no se encuentra"),
        (b.0.join("enlace.7z"), "enlace"),
    ] {
        let no = sacar(&archivo).expect_err("no se puede");
        let frase = undaload_engines::fallos::en_frase(no.clone().into());
        assert!(
            frase.to_lowercase().contains(dice),
            "{}: «{no}», «{frase}»",
            archivo.display()
        );
    }
    // Una carpeta en la que no se puede escribir: se dice, y desde ahí se saca a otra.
    let fija = b.0.join("fija");
    fs::create_dir(&fija).expect("carpeta");
    fs::copy(b.0.join("bien.7z"), fija.join("bien.7z")).expect("copiar");
    fs::set_permissions(&fija, fs::Permissions::from_mode(0o555)).expect("permisos");
    let no = sacar(&fija.join("bien.7z")).expect_err("no deja");
    assert!(no.contains("otra carpeta"), "{no}");
    let mut hay = contenido::mirar(&fija.join("bien.7z")).expect("mirar");
    hay.retain(|e| !e.carpeta);
    let sale = contenido::sacar_elegidos(&fija.join("bien.7z"), &hay[..1], &b.0, || true);
    sale.expect("a otra carpeta");
    fs::set_permissions(&fija, fs::Permissions::from_mode(0o755)).expect("permisos");
    // Nombres larguísimos, dentro y fuera.
    let largo = "ñ".repeat(125);
    b.escribir(&format!("l/{largo}.txt"), b"hola");
    siete(&["a", "l.7z", "l"], &b.0);
    let suyo = b.0.join(format!("{}.7z", "é".repeat(126)));
    fs::rename(b.0.join("l.7z"), &suyo).expect("mover");
    let fin = sacar(&suyo).expect("nombre largo");
    assert_eq!(fs::read_dir(fin.ruta).expect("listar").count(), 1);
}

/// Lo que va en un TAR: su nombre, qué es («0» archivo, «1» enlace duro, «2» simbólico), a dónde lleva y sus datos.
type DeUnTar<'a> = (&'a str, u8, &'a str, &'a [u8]);

/// Un TAR hecho a mano.
fn tar_con(cosas: &[DeUnTar]) -> Vec<u8> {
    let mut todo = Vec::new();
    for (nombre, clase, lleva, datos) in cosas {
        let mut c = [0_u8; 512];
        c[..nombre.len()].copy_from_slice(nombre.as_bytes());
        c[100..108].copy_from_slice(b"0000644\0");
        c[124..136].copy_from_slice(format!("{:011o}\0", datos.len()).as_bytes());
        c[136..148].copy_from_slice(b"00000000000\0");
        c[148..156].fill(b' ');
        c[156] = *clase;
        c[157..157 + lleva.len()].copy_from_slice(lleva.as_bytes());
        c[257..265].copy_from_slice(b"ustar\x0000");
        let suma: u32 = c.iter().map(|b| u32::from(*b)).sum();
        c[148..156].copy_from_slice(format!("{suma:06o}\0 ").as_bytes());
        todo.extend(c);
        todo.extend(*datos);
        todo.resize(todo.len().next_multiple_of(512), 0);
    }
    todo.resize(todo.len() + 1024, 0);
    todo
}

/// Un número como los escribe un 7z.
fn numero_de_7z(n: u64) -> Vec<u8> {
    let (mut primero, mut marca) = (0_u8, 0x80_u8);
    for i in 0..8 {
        if n < 1 << (7 * (i + 1)) {
            let mut b = vec![primero | (n >> (8 * i)) as u8];
            b.extend(&n.to_le_bytes()[..i]);
            return b;
        }
        primero |= marca;
        marca >>= 1;
    }
    [&[0xff][..], &n.to_le_bytes()].concat()
}

/// El mismo 7z, que donde decía medir `dice` dice ahora `otro`, con sus sumas bien puestas.
fn mentido(bien: &[u8], dice: u64, otro: u64) -> Vec<u8> {
    let en = |i: usize| u64::from_le_bytes(bien[i..i + 8].try_into().expect("ocho")) as usize;
    let (desde, mide) = (32 + en(12), en(20));
    let (dice, otro) = (numero_de_7z(dice), numero_de_7z(otro));
    let ficha = &bien[desde..desde + mide];
    let i = ficha
        .windows(dice.len())
        .position(|v| v == dice)
        .expect("dice lo que mide");
    let ficha = [&ficha[..i], &otro, &ficha[i + dice.len()..]].concat();
    let mut donde = bien[12..20].to_vec();
    donde.extend((ficha.len() as u64).to_le_bytes());
    donde.extend(suma(&ficha).to_le_bytes());
    let cabeza = [&bien[..8], &suma(&donde).to_le_bytes(), &donde].concat();
    [&cabeza[..], &bien[32..desde], &ficha].concat()
}

/// Los casos difíciles que tocan a sacar archivos, por su número. Ninguno deja nada a medias ni sale de su carpeta, y
/// el original sigue donde estaba. Los demás ya se miran en las otras pruebas: los que faltan (113), los nombres (118 y
/// 120), las contraseñas (126 a 128) y los límites (131 y 132). El de más de 4 GB (133) habría que escribirlo entero.
#[tokio::test(flavor = "multi_thread")]
async fn los_que_se_portan_mal_no_dejan_nada_a_medias() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("portan-mal");
    let nada = |n: u16, archivo: &Path| {
        let empieza = std::time::Instant::now();
        let no = sacar(archivo).expect_err("no se puede");
        assert!(empieza.elapsed().as_secs() < 30, "{n}: {no}");
        assert_eq!(ocultas(&b.0), 0, "{n}: queda algo a medias");
        assert!(archivo.is_file(), "{n}: el original sigue");
        no
    };
    // Las carpetas que hay antes de empezar con cada uno son las que quedan después.
    let carpetas = || {
        let hay = fs::read_dir(&b.0).expect("listar").flatten();
        hay.filter(|e| e.path().is_dir()).count()
    };
    b.escribir("o/a.bin", &ruido(200_000));
    siete(&["a", "-v50k", "c.7z", "o"], &b.0);
    let (primero, segundo) = (b.0.join("c.7z.001"), b.0.join("c.7z.002"));
    let habia = carpetas();

    // 114: falta uno de en medio.
    fs::rename(&segundo, b.0.join("aparte")).expect("quitar");
    let no = nada(114, &primero);
    assert!(no.contains("c.7z.002"), "{no}");
    // 116: está, mide lo mismo y no es él.
    fs::write(&segundo, vec![0; 51_200]).expect("relleno");
    nada(116, &primero);
    fs::rename(b.0.join("aparte"), &segundo).expect("volver");
    // 115: el último llegó cortado.
    let ultimo = b.0.join("c.7z.004");
    let entero = fs::read(&ultimo).expect("último");
    fs::write(&ultimo, &entero[..100]).expect("cortar");
    nada(115, &primero);
    fs::write(&ultimo, &entero).expect("volver");
    assert_eq!(carpetas(), habia);
    let fin = sacar(&primero).expect("con todos, sí");
    fs::remove_dir_all(fin.ruta).expect("quitar");

    // 122: un enlace duro a algo de fuera.
    b.escribir("fuera/secreto.txt", b"secreto");
    let intacto = |n: u16| {
        let secreto = fs::read(b.0.join("fuera/secreto.txt")).expect("leer");
        assert_eq!(secreto, b"secreto", "{n}");
        let hay = fs::read_dir(b.0.join("fuera")).expect("listar").count();
        assert_eq!(hay, 1, "{n}: escribe fuera");
    };
    let habia = carpetas();
    let duro: [DeUnTar; 2] = [
        ("duro.txt", b'1', "../fuera/secreto.txt", b""),
        ("buena.txt", b'0', "", b"hola"),
    ];
    nada(122, &b.escribir("duro.tar", &tar_con(&duro)));
    intacto(122);
    // 124: uno que se atraviesa para escribir fuera. `tar` se niega y 7-Zip lo saca sin el enlace: sale lo que trae, en una
    // carpeta de verdad y dentro de la suya.
    let atraviesa: [DeUnTar; 2] = [
        ("dir", b'2', "../fuera", b""),
        ("dir/secreto.txt", b'0', "", b"pisado"),
    ];
    let fin = sacar(&b.escribir("atraviesa.tar", &tar_con(&atraviesa))).expect("sin el enlace");
    let raiz = b.0.canonicalize().expect("raíz").join("atraviesa");
    let sale = fin.ruta.join("secreto.txt").canonicalize().expect("sale");
    assert_eq!(sale, raiz.join("secreto.txt"), "dentro de la suya");
    assert_eq!(fs::read(sale).expect("leer"), b"pisado");
    intacto(124);
    fs::remove_dir_all(fin.ruta).expect("quitar");
    // Y con las demás maneras de salirse: se abra o no, fuera no se escribe nada.
    let entera = format!("/tmp/undaload-fuera-{}.txt", std::process::id());
    let maneras: [&[DeUnTar]; 5] = [
        &[("../fuera/nuevo.txt", b'0', "", b"pisado")],
        &[("a/../../fuera/secreto.txt", b'0', "", b"pisado")],
        &[(entera.as_str(), b'0', "", b"pisado")],
        &[
            ("x", b'2', "../fuera/secreto.txt", b""),
            ("x", b'0', "", b"pisado"),
        ],
        &[
            ("a", b'2', ".", b""),
            ("a/b", b'2', "../fuera", b""),
            ("b/nuevo.txt", b'0', "", b"pisado"),
        ],
    ];
    for (i, cosas) in maneras.into_iter().enumerate() {
        if let Ok(fin) = sacar(&b.escribir(&format!("sale{i}.tar"), &tar_con(cosas))) {
            assert!(fin.ruta.starts_with(&b.0), "{i}");
            // Uno que solo trae un archivo con su nombre sale sin carpeta.
            let _ = fs::remove_dir_all(&fin.ruta).or_else(|_| fs::remove_file(&fin.ruta));
        }
        intacto(124);
        assert!(!Path::new(&entera).exists(), "{i}: escribe fuera");
    }
    assert_eq!(carpetas(), habia);

    // 125: un enlace cifrado no sale sin su contraseña, y con ella, si lleva fuera, tampoco.
    fs::create_dir(b.0.join("l")).expect("carpeta");
    std::os::unix::fs::symlink("/etc/hosts", b.0.join("l/enlace")).expect("enlace");
    b.escribir("l/a.txt", b"hola");
    siete(
        &["a", "-snl", "-pde enlaces", "-mem=AES256", "l.zip", "l"],
        &b.0,
    );
    fs::remove_dir_all(b.0.join("l")).expect("quitar");
    let cerrado = b.0.join("l.zip");
    nada(125, &cerrado);
    assert!(!b.0.join("l").exists());
    let clave = Clave::nueva("de enlaces").expect("clave");
    contenido::probar_clave(&cerrado, &clave).expect("es esa");
    let fin = sacar(&cerrado).expect("con la suya");
    assert_eq!(fs::read(fin.ruta.join("a.txt")).expect("leer"), b"hola");
    assert!(fin.ruta.join("enlace").symlink_metadata().is_err());

    // 129: dice medir cuatro gigas y trae cuatro letras.
    let habia = carpetas();
    let mut enorme = zip_con(&[(b"a.txt", b"hola")]);
    let indice = enorme.windows(4).position(|v| v == b"PK\x01\x02");
    for sitio in [22, indice.expect("índice") + 24] {
        enorme[sitio..sitio + 4].copy_from_slice(&0xffff_fff0_u32.to_le_bytes());
    }
    nada(129, &b.escribir("enorme.zip", &enorme));
    // 130: lo mismo en un 7z con BCJ2, que reserva según lo que se le dice.
    fs::create_dir(b.0.join("p")).expect("carpeta");
    let programa = fs::read("/bin/ls").expect("un programa");
    b.escribir("p/ls.exe", &programa);
    let bcj2 = "a -m0=BCJ2 -m1=LZMA -m2=LZMA -m3=LZMA -mb0:1 -mb0s1:2 -mb0s2:3 -mhc=off p.7z p";
    siete(&bcj2.split(' ').collect::<Vec<_>>(), &b.0);
    let habia = habia + 1;
    let bien = fs::read(b.0.join("p.7z")).expect("7z");
    for dice in [u64::MAX, 1 << 40] {
        let malo = mentido(&bien, programa.len() as u64, dice);
        nada(130, &b.escribir("malo.7z", &malo));
    }
    assert_eq!(carpetas(), habia);
}

#[tokio::test(flavor = "multi_thread")]
async fn los_que_no_se_pueden_hacer_aqui_se_abren_igual() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("hechos");
    for (nombre, dentro) in [
        ("hecho.cab", "dir1/file1"),
        ("hecho.lzh", "file1"),
        ("hecho.rpm", "etc/file1"),
    ] {
        let archivo = b.0.join(nombre);
        fs::copy(fijo(nombre), &archivo).expect("copiar");
        let hay = nombres(&archivo);
        assert!(hay.iter().any(|n| n.ends_with(dentro)), "{nombre}: {hay:?}");
        let cual = hay.iter().find(|n| n.ends_with(dentro)).expect("está");
        contenido::sacar(&archivo, cual, &b.0.join("uno")).expect(nombre);
        fs::remove_dir_all(b.0.join("uno")).expect("quitar");
    }
    // Una imagen de disco de macOS y un CD, sin montarlos.
    b.escribir("o/nota.txt", b"hola");
    for orden in [
        &[
            "create",
            "-quiet",
            "-srcfolder",
            "o",
            "-fs",
            "HFS+",
            "hfs.dmg",
        ][..],
        &[
            "create",
            "-quiet",
            "-srcfolder",
            "o",
            "-fs",
            "APFS",
            "apfs.dmg",
        ],
        &[
            "makehybrid",
            "-quiet",
            "-iso",
            "-joliet",
            "-o",
            "cd.iso",
            "o",
        ],
    ] {
        hacer("/usr/bin/hdiutil", orden, &b.0);
        let nombre = *orden.iter().find(|a| a.contains('.')).expect("nombre");
        let hay = nombres(&b.0.join(nombre));
        let nota = hay.iter().find(|n| n.to_lowercase().ends_with("nota.txt"));
        let nota = nota.unwrap_or_else(|| panic!("{nombre}: {hay:?}"));
        let suelta = contenido::sacar(&b.0.join(nombre), nota, &b.0.join("uno")).expect(nombre);
        assert_eq!(fs::read(suelta).expect("leer"), b"hola", "{nombre}");
        fs::remove_dir_all(b.0.join("uno")).expect("quitar");
    }
}

/// El visor abre por lo que hay dentro: el análisis tiene que mirar por lo mismo, se llame como se llame.
#[tokio::test(flavor = "multi_thread")]
async fn un_comprimido_con_otro_nombre_se_analiza_por_dentro() {
    let Some(_a_solas) = con_7zz().await else {
        return;
    };
    let b = Banco::nuevo("otro-nombre");
    let Some(gate) = gate(&b) else {
        undaload_sistema::desarrollo::se_salta("no hay ClamAV");
        return;
    };
    b.escribir("m/a.bin", &ruido(5000));
    b.escribir("m/z.com.txt", &muestras::eicar());
    siete(&["a", "-m0=PPMd", "malo.7z", "m"], &b.0);
    siete(&["a", "malo.wim", "m"], &b.0);
    siete(&["a", "malo.zip", "m"], &b.0);
    let bajada = b.0.join("bajada");
    for (n, (de, nombre)) in [
        ("malo.7z", "sin extensión"),
        ("malo.7z", "foto.jpg"),
        ("malo.wim", "película.mkv"),
        ("malo.wim", "programa.deb"),
        ("malo.zip", "foto.png"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::create_dir_all(&bajada).expect("carpeta");
        fs::copy(b.0.join(de), bajada.join(nombre)).expect("copiar");
        let r = verificar_contenido(&gate, &format!("s{n}"), &bajada)
            .await
            .expect("mirar");
        assert_eq!(r.aislados, [nombre], "{r:?}");
        // Y metido dentro de otro.
        fs::copy(b.0.join(de), bajada.join(nombre)).expect("copiar");
        let fuera = b.0.join("fuera");
        fs::create_dir_all(&fuera).expect("carpeta");
        hacer("/usr/bin/tar", &["-cf", "fuera/dos.tar", "bajada"], &b.0);
        let r = verificar_contenido(&gate, &format!("a{n}"), &fuera)
            .await
            .expect("mirar");
        assert_eq!(r.aislados, ["dos.tar"], "{nombre}: {r:?}");
        fs::remove_dir_all(&fuera).expect("quitar");
        fs::remove_dir_all(&bajada).expect("quitar");
    }
}

//! Lo de los comprimidos que necesita el proceso encerrado: LZ4, Brotli y arreglar con PAR2. Va sin el armazón
//! de pruebas porque ese proceso es este mismo programa.

use undaload_encierro as _;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{Key, KeyEvent, Mods};
use undaload_engines::descomprimir::{Como, Cupo, Marcha, descomprimir};
use undaload_engines::{abridor, claves, contenido, firmas, remendar, trozos};
use undaload_ui::que_es::Asunto;
use undaload_ui::runtime::Entorno;
use undaload_ui::state::{Dialogo, State};
use undaload_ui::visor::{self, Cosa};

type Ventana = HeadlessStepper<State>;

struct Sitio(PathBuf);

impl Drop for Sitio {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let base = Sitio(std::env::temp_dir().join(format!("undaload-compr-{}", std::process::id())));
    let _ = fs::remove_dir_all(&base.0);
    fs::create_dir_all(&base.0).expect("carpeta");
    let base_real = base.0.canonicalize().expect("ruta");
    abridor::usar_7zz(siete_zip());
    lo_que_no_lee_nadie_lo_lee_el_taller(&base_real);
    println!("test lo_que_no_lee_nadie_lo_lee_el_taller ... ok");
    con_sus_par2_se_rehace_lo_roto_y_lo_que_falta(&base_real);
    println!("test con_sus_par2_se_rehace_lo_roto_y_lo_que_falta ... ok");
    lo_de_dentro_de_uno_partido_y_cerrado_se_lee_con_su_visor(&base_real);
    println!("test lo_de_dentro_de_uno_partido_y_cerrado_se_lee_con_su_visor ... ok");
    una_foto_sin_extension_se_copia_en_otro_formato(&base_real);
    println!("test una_foto_sin_extension_se_copia_en_otro_formato ... ok");
    cada_formato_se_ve_por_dentro_se_saca_y_roto_no_deja_nada(&base_real);
    println!("test cada_formato_se_ve_por_dentro_se_saca_y_roto_no_deja_nada ... ok");
    println!("\ntest result: ok. 5 passed; 0 failed");
}

/// Lo que haría la persona: abrirlo, escribir la contraseña mal, luego bien, y leer algo de lo que trae sin
/// haber descomprimido nada.
fn lo_de_dentro_de_uno_partido_y_cerrado_se_lee_con_su_visor(base: &Path) {
    let carpeta = base.join("cerrado");
    fs::create_dir(&carpeta).expect("carpeta");
    for n in 1..=4 {
        let nombre = format!("cerrado.part{n}.rar");
        let de = "undaload-engines/tests/fixtures/comprimidos";
        fs::copy(muestra(de, &nombre), carpeta.join(nombre)).expect("copiar");
    }
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let _dentro = asincrono.enter();
    let entorno = Entorno::en(&base.join("datos"), &carpeta).expect("entorno");
    let mut app = undaload_ui::app_aislada()
        .headless_stepper(HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    let suyo = carpeta.join("cerrado.part2.rar");
    app.update(move |s, tx| {
        s.entorno = entorno;
        s.foco = None;
        visor::abrir(s, Cosa::Suya(&suyo), tx);
    });
    hasta(&mut app, "Lleva contraseña");
    for (clave, sale) in [
        ("no es", "Con esa contraseña no se abre"),
        ("cláve1", "ñandú.txt"),
    ] {
        escribir(&mut app, clave);
        pulsar(&mut app, "abrir-con-clave");
        hasta(&mut app, sale);
    }
    pulsar(&mut app, "mirar-0");
    hasta(&mut app, "Había una vez");
    assert_eq!(fs::read_dir(&carpeta).expect("listar").count(), 4);
}

/// Se pulsa la ficha del cuadro y la copia aparece al lado. La segunda no pisa la primera, y el original no
/// cambia.
fn una_foto_sin_extension_se_copia_en_otro_formato(base: &Path) {
    let carpeta = base.join("fotos");
    fs::create_dir(&carpeta).expect("carpeta");
    let foto = carpeta.join("Copia del móvil");
    let hecha = std::process::Command::new("sips")
        .args(["-s", "format", "heic"])
        .arg(muestra("undaload-taller/tests/muestras", "foto.png"))
        .arg("--out")
        .arg(&foto)
        .output()
        .expect("sips");
    assert!(hecha.status.success(), "{hecha:?}");
    let antes = fs::read(&foto).expect("foto");
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let _dentro = asincrono.enter();
    let entorno = Entorno::en(&base.join("datos-fotos"), &carpeta).expect("entorno");
    let mut app = undaload_ui::app_aislada()
        .headless_stepper(HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.foco = None;
    });
    let visto = undaload_engines::formatos::por_dentro(&foto).expect("leer");
    assert_eq!(visto, Some("heic"));
    for sale in ["Copia del móvil.png", "Copia del móvil (2).png"] {
        let ruta = foto.clone();
        app.update(move |s, _| {
            s.dialogo = Some(Dialogo::QueEs(Asunto {
                descarga: None,
                ruta,
                por_dentro: visto,
                app: None,
                segun_macos: None,
                mirando: false,
                traba: None,
            }));
        });
        hasta(&mut app, "Hacer una copia en");
        pulsar(&mut app, "pasar-a-PNG");
        hasta(&mut app, "en PNG, a su lado");
        esperar_a_que_acabe(&mut app);
        let copia = fs::read(carpeta.join(sale)).expect(sale);
        assert!(copia.starts_with(b"\x89PNG"), "{sale}");
    }
    assert_eq!(fs::read(&foto).expect("foto"), antes);
    assert_eq!(fs::read_dir(&carpeta).expect("listar").count(), 3);
}

fn esperar_a_que_acabe(app: &mut Ventana) {
    let limite = Instant::now() + Duration::from_secs(20);
    let sigue = Arc::new(AtomicBool::new(true));
    while sigue.load(Ordering::Relaxed) {
        assert!(Instant::now() < limite, "no acaba");
        let dice = Arc::clone(&sigue);
        app.update(move |s, _| {
            dice.store(s.biblioteca.en_marcha.is_some(), Ordering::Relaxed);
        });
        vuelta(app);
    }
}

fn escribir(app: &mut Ventana, texto: &str) {
    pulsar(app, "clave-visor");
    app.runtime_mut().key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    app.runtime_mut().key(KeyEvent {
        key: Key::Text(texto.to_owned()),
        mods: Mods::default(),
    });
    vuelta(app);
}

fn pulsar(app: &mut Ventana, clave: &str) {
    app.runtime_mut().click(clave);
    vuelta(app);
}

fn vuelta(app: &mut Ventana) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(8));
}

fn hasta(app: &mut Ventana, que: &str) {
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        vuelta(app);
        let elementos = app.runtime().elements();
        let hay: Vec<String> = elementos
            .iter()
            .flat_map(|e| [e.label.clone(), e.text.clone()])
            .flatten()
            .map(|t| t.replace('\u{ad}', ""))
            .collect();
        if hay.iter().any(|t| t.contains(que)) {
            return;
        }
        assert!(Instant::now() < limite, "no llega «{que}»: {hay:?}");
    }
}

/// El de `UNDALOAD_7ZZ`, el que instala la app o el del sistema.
fn siete_zip() -> Option<PathBuf> {
    let propio = std::env::var_os("UNDALOAD_7ZZ")
        .map(PathBuf::from)
        .or_else(|| {
            let casa = PathBuf::from(std::env::var_os("HOME")?);
            Some(casa.join("Library/Application Support/Undaload/7zz/7zz"))
        });
    propio
        .filter(|p| p.is_file())
        .or_else(|| firmas::buscar_binario("7zz"))
}

fn muestra(de: &str, nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(de)
        .join(nombre)
}

fn lo_que_no_lee_nadie_lo_lee_el_taller(base: &Path) {
    let carpeta = base.join("sueltos");
    fs::create_dir(&carpeta).expect("carpeta");
    let de = "undaload-taller/tests/muestras";
    for (nombre, sale, dentro) in [
        ("hola.txt.br", "hola.txt", "hola.txt"),
        ("hola-dos-veces.lz4", "hola-dos-veces", "hola-dos-veces"),
        ("hola.tar.lz", "hola", "hola.txt"),
    ] {
        let archivo = carpeta.join(nombre);
        fs::copy(muestra(de, nombre), &archivo).expect("copiar");
        let hay = contenido::mirar(&archivo).expect(nombre);
        assert_eq!(hay.len(), 1, "{nombre}: {hay:?}");
        assert_eq!(hay[0].nombre, dentro, "{nombre}");
        let fin = descomprimir(&archivo, &mut Cupo::default(), Como::default())
            .expect(nombre)
            .expect(nombre);
        assert_eq!(fin.ruta, carpeta.join(sale), "{nombre}");
        let texto = if fin.ruta.is_dir() {
            fin.ruta.join(dentro)
        } else {
            fin.ruta.clone()
        };
        assert!(
            fs::read_to_string(texto)
                .expect(nombre)
                .starts_with("Hola, ñandú.")
        );
        // El siguiente puede llamarse igual.
        if fin.ruta.is_dir() {
            fs::remove_dir_all(fin.ruta).expect("quitar");
        } else {
            fs::remove_file(fin.ruta).expect("quitar");
        }
    }
    let roto = carpeta.join("roto.br");
    fs::write(&roto, [0xA5; 900]).expect("escribir");
    assert!(descomprimir(&roto, &mut Cupo::default(), Como::default()).is_err());
}

fn con_sus_par2_se_rehace_lo_roto_y_lo_que_falta(base: &Path) {
    let de = "undaload-engines/tests/fixtures/comprimidos";
    let traer = |que: &str| {
        let carpeta = base.join(que);
        fs::create_dir(&carpeta).expect("carpeta");
        for nombre in [
            "abierto.part1.rar",
            "abierto.part2.rar",
            "abierto.part3.rar",
            "abierto.par2",
            "abierto.vol0+7.par2",
        ] {
            fs::copy(muestra(de, nombre), carpeta.join(nombre)).expect("copiar");
        }
        carpeta
    };
    let bien = |primero: &Path| {
        assert_eq!(trozos::de(primero).expect("trozos").falta(), None);
        let fin = descomprimir(primero, &mut Cupo::default(), Como::default())
            .expect("abrir")
            .expect("nuevo");
        assert_eq!(
            fs::read(fin.ruta.join("ruido.bin")).expect("leer").len(),
            6000
        );
    };
    // Roto por dentro. El original no cambia.
    let carpeta = traer("roto");
    let trozo = carpeta.join("abierto.part2.rar");
    let mut datos = fs::read(&trozo).expect("leer");
    datos[1500..1510].fill(0x55);
    fs::write(&trozo, &datos).expect("romper");
    let primero = carpeta.join("abierto.part1.rar");
    assert_eq!(remendar::ayudas(&primero).len(), 2);
    let nuevo = remendar::remendar(&primero, &Marcha::default()).expect("arreglar");
    assert_eq!(nuevo, carpeta.join("abierto reparado/abierto.part1.rar"));
    assert_eq!(fs::read(&trozo).expect("leer"), datos);
    bien(&nuevo);
    // Falta uno entero.
    let carpeta = traer("falta");
    fs::remove_file(carpeta.join("abierto.part1.rar")).expect("quitar");
    let nuevo = remendar::remendar(&carpeta.join("abierto.part2.rar"), &Marcha::default());
    bien(&nuevo.expect("rehacer"));
    // Faltan dos: no llega, y lo dice. No queda nada a medias.
    let carpeta = traer("faltan");
    fs::remove_file(carpeta.join("abierto.part1.rar")).expect("quitar");
    fs::remove_file(carpeta.join("abierto.part2.rar")).expect("quitar");
    let no = remendar::remendar(&carpeta.join("abierto.part3.rar"), &Marcha::default())
        .expect_err("no llega")
        .to_string();
    assert!(no.contains("hacen falta 12 bloques y hay 7"), "{no}");
    assert_eq!(fs::read_dir(&carpeta).expect("listar").count(), 3);
    // Entero, y con unos PAR2 que no lo son.
    let carpeta = traer("entero");
    let primero = carpeta.join("abierto.part1.rar");
    assert!(remendar::remendar(&primero, &Marcha::default()).is_err());
    fs::remove_file(carpeta.join("abierto.vol0+7.par2")).expect("quitar");
    fs::write(carpeta.join("abierto.par2"), [0xA5; 3000]).expect("romper");
    assert!(remendar::remendar(&primero, &Marcha::default()).is_err());
}

/// Uno de cada formato que se puede fabricar en este Mac, hecho en el momento: se lista, se saca entero y se compara
/// byte a byte. Partido, con contraseña y cortado, lo mismo o un porqué, y nunca restos.
fn cada_formato_se_ve_por_dentro_se_saca_y_roto_no_deja_nada(base: &Path) {
    let Some(siete) = siete_zip() else {
        println!("sin 7-Zip no hay con qué hacerlos");
        return;
    };
    let taller = base.join("matriz");
    let origen = taller.join("origen");
    fs::create_dir_all(origen.join("Fotos ñ")).expect("origen");
    let texto = "Hola, ñandú. ".repeat(4_000);
    // Ruido que no se comprime: así los trozos existen de verdad.
    let mut semilla = 7_u32;
    let ruido: Vec<u8> = (0..200_000)
        .map(|_| {
            semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (semilla >> 24) as u8
        })
        .collect();
    fs::write(origen.join("LEEME.txt"), &texto).expect("texto");
    fs::write(origen.join("Fotos ñ/ruido.bin"), &ruido).expect("ruido");
    let hacer = |programa: &Path, argumentos: &[&str]| {
        std::process::Command::new(programa)
            .args(argumentos)
            .current_dir(&origen)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|fin| fin.success())
    };
    let siete = |argumentos: &[&str]| hacer(&siete, argumentos);
    let tar = |argumentos: &[&str]| hacer(Path::new("/usr/bin/tar"), argumentos);
    let (todo, fuera) = (["LEEME.txt", "Fotos ñ"], taller.join("hechos"));
    fs::create_dir(&fuera).expect("hechos");
    let en = |nombre: &str| fuera.join(nombre).display().to_string();
    let mut hechos: Vec<(&str, bool)> = Vec::new();
    for (nombre, como) in [
        ("normal.zip", &["-tzip"][..]),
        ("deflate64.zip", &["-tzip", "-mm=Deflate64"]),
        ("bzip2.zipx", &["-tzip", "-mm=BZip2"]),
        ("lzma.zipx", &["-tzip", "-mm=LZMA"]),
        ("ppmd.zipx", &["-tzip", "-mm=PPMd"]),
        ("normal.7z", &["-t7z"]),
        ("ppmd.7z", &["-t7z", "-m0=PPMd"]),
        ("suelto.7z", &["-t7z", "-ms=off", "-m0=BZip2"]),
        ("paquete.wim", &["-twim"]),
        ("partido.7z", &["-t7z", "-v60k"]),
        ("partido.zip", &["-tzip", "-v60k"]),
    ] {
        let sitio = en(nombre);
        let mut orden = vec!["a", "-y"];
        orden.extend(como);
        orden.extend([sitio.as_str(), todo[0], todo[1]]);
        hechos.push((nombre, siete(&orden)));
    }
    for (nombre, como) in [
        ("normal.tar", &["-cf"][..]),
        ("normal.tar.gz", &["-czf"]),
        ("normal.tgz", &["-czf"]),
        ("normal.tar.bz2", &["-cjf"]),
        ("normal.tar.xz", &["-cJf"]),
        ("normal.tar.zst", &["--zstd", "-cf"]),
        ("normal.tar.lzma", &["--lzma", "-cf"]),
        ("normal.tar.Z", &["--compress", "-cf"]),
        ("normal.cpio", &["--format=cpio", "-cf"]),
        ("normal.xar", &["--format=xar", "-cf"]),
    ] {
        let sitio = en(nombre);
        let mut orden = como.to_vec();
        orden.extend([sitio.as_str(), todo[0], todo[1]]);
        hechos.push((nombre, tar(&orden)));
    }
    let mut mal = Vec::new();
    for (nombre, hecho) in hechos {
        let Some(archivo) = [nombre.to_owned(), format!("{nombre}.001")]
            .iter()
            .map(|n| fuera.join(n))
            .find(|r| hecho && r.is_file())
        else {
            mal.push(format!("{nombre}: no se ha podido fabricar"));
            continue;
        };
        if let Err(e) = se_ve_y_se_saca(&archivo, &texto, &ruido) {
            mal.push(format!("{nombre}: {e}"));
        }
        // Cortado por la mitad, a solas: sale algo o se dice, y no queda nada a medias.
        let sitio = taller.join(format!("roto-{}", nombre.replace('.', "-")));
        fs::create_dir(&sitio).expect("roto");
        let roto = sitio.join(nombre);
        let bytes = fs::read(&archivo).expect(nombre);
        fs::write(&roto, &bytes[..bytes.len() / 2]).expect("cortar");
        let _ = contenido::mirar(&roto);
        let fin = descomprimir(&roto, &mut Cupo::default(), Como::default());
        let quedan: Vec<_> = fs::read_dir(&sitio)
            .expect("leer")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if !matches!(fin, Ok(Some(_))) && quedan.len() != 1 {
            mal.push(format!("{nombre} cortado deja {quedan:?}"));
        }
    }
    assert!(mal.is_empty(), "{mal:#?}");
    // Con contraseña: sin ella se pide; con otra no vale; con la suya, entero.
    // Cada uno con la suya: la app recuerda la del anterior y prueba con ella.
    for (nombre, suya, como) in [
        ("viejo.zip", "faro1", &["-tzip", "-mem=ZipCrypto"][..]),
        ("aes.zip", "faro2", &["-tzip", "-mem=AES256"]),
        ("ciego.7z", "faro3", &["-t7z", "-mhe=on"]),
    ] {
        let sitio = en(nombre);
        let con_clave = format!("-p{suya}");
        let mut orden = vec!["a", "-y", con_clave.as_str()];
        orden.extend(como);
        orden.extend([sitio.as_str(), todo[0], todo[1]]);
        assert!(siete(&orden), "{nombre}");
        let archivo = fuera.join(nombre);
        let sin = descomprimir(&archivo, &mut Cupo::default(), Como::default());
        let dicho = format!("{sin:?}").to_lowercase();
        assert!(dicho.contains("contraseña"), "{nombre}: {dicho}");
        let clave = |c: &str| claves::Clave::nueva(c).expect("clave");
        assert!(
            contenido::probar_clave(&archivo, &clave("otra")).is_err(),
            "{nombre}"
        );
        contenido::probar_clave(&archivo, &clave(suya)).expect(nombre);
        se_ve_y_se_saca(&archivo, &texto, &ruido).expect(nombre);
    }
}

fn se_ve_y_se_saca(archivo: &Path, texto: &str, ruido: &[u8]) -> Result<(), String> {
    let hay = contenido::mirar(archivo).map_err(|e| format!("no se lista: {e}"))?;
    let nombres: Vec<&str> = hay.iter().map(|e| e.nombre.as_str()).collect();
    if !nombres.iter().any(|n| n.ends_with("LEEME.txt")) {
        return Err(format!("se lista {nombres:?}"));
    }
    let fin = descomprimir(archivo, &mut Cupo::default(), Como::default())
        .map_err(|e| format!("no se saca: {e}"))?
        .ok_or("no se saca")?;
    let suyo = |r: &str| fs::read(fin.ruta.join(r)).map_err(|e| format!("{r}: {e}"));
    // Las tildes pueden llegar partidas en dos: se busca lo que haya.
    let fotos = fs::read_dir(&fin.ruta)
        .map_err(|e| e.to_string())?
        .flatten()
        .find(|e| e.path().is_dir())
        .ok_or("falta la carpeta")?;
    let bien = suyo("LEEME.txt")? == texto.as_bytes()
        && fs::read(fotos.path().join("ruido.bin")).map_err(|e| e.to_string())? == ruido;
    fs::remove_dir_all(&fin.ruta).map_err(|e| e.to_string())?;
    if bien {
        Ok(())
    } else {
        Err("lo que sale no es lo que entró".to_owned())
    }
}

//! Un perfil hecho a mano, con lo que escribe aMule y con lo que nunca escribiría.

use std::path::{Path, PathBuf};

use base64::Engine as _;

use super::met::{Clientes, Conocidos, DePartes, Huella, Mal, TROZO};
use super::*;
use crate::compartir::Md4;

pub(crate) fn carpeta(nombre: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("undaload-emule-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("carpeta");
    dir.canonicalize().expect("carpeta")
}

/// Todo lo que hay en una carpeta, con su fecha: para ver que no se ha tocado.
pub(crate) fn foto(raiz: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut todo = Vec::new();
    let mut faltan = vec![raiz.to_owned()];
    while let Some(c) = faltan.pop() {
        for e in std::fs::read_dir(c).expect("leer").flatten() {
            let m = e.path().symlink_metadata().expect("datos");
            if m.is_dir() {
                faltan.push(e.path());
            } else {
                let b = std::fs::read(e.path()).unwrap_or_default();
                todo.push((e.path(), b, m.modified().expect("fecha")));
            }
        }
    }
    todo.sort();
    todo
}

fn md4(b: &[u8]) -> Huella {
    let mut suma = Md4::nuevo();
    suma.actualizar(b);
    suma.finalizar()
}

pub(crate) fn datos(cuantos: usize, semilla: u64) -> Vec<u8> {
    (0..cuantos as u64)
        .map(|i| ((i + semilla).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as u8)
        .collect()
}

fn etiqueta(b: &mut Vec<u8>, nombre: &[u8], n: u32) {
    b.push(3);
    b.extend((nombre.len() as u16).to_le_bytes());
    b.extend(nombre);
    b.extend(n.to_le_bytes());
}

fn etiqueta_texto(b: &mut Vec<u8>, cual: u8, dice: &[u8]) {
    b.extend([2, 1, 0, cual]);
    b.extend((dice.len() as u16).to_le_bytes());
    b.extend(dice);
}

/// Como lo escribe aMule: el nombre dos veces, su categoría y los trozos dañados incluidos.
pub(crate) fn part_met(nombre: &str, todo: &[u8], huecos: &[(u32, u32)], parada: bool) -> Vec<u8> {
    let mut trozos: Vec<Huella> = todo.chunks(TROZO as usize).map(md4).collect();
    if (todo.len() as u64).is_multiple_of(TROZO) {
        trozos.push(md4(&[]));
    }
    let huella = if trozos.len() == 1 {
        trozos.remove(0)
    } else {
        md4(trozos.as_flattened())
    };
    let mut b = vec![0xE0];
    b.extend(1_700_000_000_u32.to_le_bytes());
    b.extend(huella);
    b.extend((trozos.len() as u16).to_le_bytes());
    b.extend(trozos.as_flattened());
    b.extend((9 + huecos.len() as u32 * 2).to_le_bytes());
    etiqueta_texto(&mut b, 1, &[b"\xEF\xBB\xBF", nombre.as_bytes()].concat());
    etiqueta_texto(&mut b, 1, b"otro nombre.avi");
    etiqueta(&mut b, &[2], todo.len() as u32);
    etiqueta(&mut b, &[0x14], parada.into());
    etiqueta(&mut b, &[0x18], 2);
    etiqueta(&mut b, &[0x50], 12_345);
    // La categoría tres de allí es otra carpeta aquí.
    etiqueta(&mut b, &[0x53], 3);
    etiqueta_texto(&mut b, 0x24, b"0,1");
    etiqueta_texto(&mut b, 0x27, b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567");
    for (i, (de, a)) in huecos.iter().enumerate() {
        etiqueta(&mut b, &[&[9], i.to_string().as_bytes()].concat(), *de);
        etiqueta(&mut b, &[&[10], i.to_string().as_bytes()].concat(), *a);
    }
    b
}

fn conocido(nombre: &str, semilla: u8) -> Vec<u8> {
    let mut b = 1_700_000_000_u32.to_le_bytes().to_vec();
    b.extend([semilla; 16]);
    b.extend([0, 0]);
    b.extend(2_u32.to_le_bytes());
    etiqueta_texto(&mut b, 1, nombre.as_bytes());
    etiqueta(&mut b, &[2], 4096);
    b
}

pub(crate) fn known_met(semillas: &[u8]) -> Vec<u8> {
    let mut b = vec![0x0E];
    b.extend((semillas.len() as u32).to_le_bytes());
    for s in semillas {
        b.extend(conocido(&format!("archivo {s}.txt"), *s));
    }
    b
}

/// Cada uno: quién es, lo subido, lo bajado, cuándo se le vio y con qué clave.
pub(crate) fn clients_met(clientes: &[(u8, u64, u64, u32, u8)]) -> Vec<u8> {
    let mut b = vec![0x12];
    b.extend((clientes.len() as u32).to_le_bytes());
    for (quien, sube, baja, visto, clave) in clientes {
        b.extend([*quien; 16]);
        b.extend((*sube as u32).to_le_bytes());
        b.extend((*baja as u32).to_le_bytes());
        b.extend(visto.to_le_bytes());
        b.extend(((sube >> 32) as u32).to_le_bytes());
        b.extend(((baja >> 32) as u32).to_le_bytes());
        b.extend([0, 0, 76]);
        b.extend([*clave; 80]);
    }
    b
}

/// Una clave que lo parece: a quien la lee aquí solo le importa que esté entera.
pub(crate) fn cryptkey(semilla: u8) -> Vec<u8> {
    let mut der = vec![0x30, 0x82, 1, 0];
    der.extend([semilla; 256]);
    let mut b64 = base64::engine::general_purpose::STANDARD.encode(der);
    // aMule la parte en renglones.
    for i in (72..b64.len()).step_by(73) {
        b64.insert(i, '\n');
    }
    b64.into_bytes()
}

/// Un aMule con dos descargas a medias, una dañada, dos carpetas y su identidad.
pub(crate) fn perfil(raiz: &Path, clave: &[u8]) -> PathBuf {
    let suyo = raiz.join("aMule");
    let (temporal, compartida) = (raiz.join("disco/Temp de aMule"), raiz.join("Compartido"));
    for c in [&suyo.join("Incoming"), &temporal, &compartida] {
        std::fs::create_dir_all(c).expect("carpeta");
    }
    let poner = |ruta: PathBuf, b: &[u8]| std::fs::write(ruta, b).expect("escribir");
    poner(
        suyo.join("amule.conf"),
        format!(
            "[eMule]\nPort=4662\nTempDir={}\nIncomingDir={}\n[ExternalConnect]\nECPassword=secreto\nTempDir=/no\n",
            temporal.display(),
            suyo.join("Incoming").display()
        )
        .as_bytes(),
    );
    poner(
        suyo.join("shareddir.dat"),
        format!("{}\n/Volumes/Ya no está/Cosas\n", compartida.display()).as_bytes(),
    );
    poner(suyo.join(PREFERENCIAS), &[&[0x14][..], &[7; 16]].concat());
    poner(suyo.join(CLAVE), clave);
    poner(suyo.join(CONOCIDOS), &known_met(&[1, 2]));
    poner(
        suyo.join(CLIENTES),
        &clients_met(&[(1, 10, 5 << 32, 100, 1)]),
    );
    // Un trozo entero bueno, otro que se ha estropeado, y el último a medias.
    let mut todo = datos(TROZO as usize * 2 + 500_000, 1);
    let ficha = part_met(
        "La ría (1920).avi",
        &todo,
        &[(19_500_000, 19_956_000)],
        true,
    );
    poner(temporal.join("001.part.met"), &ficha);
    todo[TROZO as usize + 77] ^= 0xFF;
    poner(temporal.join("001.part"), &todo);
    let pequena = datos(300_000, 2);
    poner(
        temporal.join("002.part.met"),
        &part_met("Faros.pdf", &pequena, &[(200_000, 300_000)], false),
    );
    poner(temporal.join("002.part"), &pequena[..200_000]);
    poner(temporal.join("003.part.met"), b"\xE0basura");
    poner(temporal.join("003.part"), b"algo");
    suyo
}

#[test]
fn se_ve_lo_que_hay_y_lo_que_no_se_puede_traer() {
    let base = carpeta("mirar");
    let suyo = perfil(&base, &cryptkey(9));
    let antes = foto(&base);
    let p = examinar(&suyo).expect("perfil");
    assert_eq!(p.cual, Cual::Amule);
    let vistas: Vec<_> = p
        .descargas
        .iter()
        .map(|d| (d.nombre.as_str(), d.tamano, d.en_disco, d.parada))
        .collect();
    assert_eq!(
        vistas,
        [
            ("La ría (1920).avi", 19_956_000, 19_500_000, true),
            ("Faros.pdf", 300_000, 200_000, false)
        ]
    );
    assert_eq!(p.descartadas.len(), 1);
    assert_eq!(p.descartadas[0].nombre, "003.part.met");
    assert_eq!((p.conocidos, p.personas, p.identidad), (2, 1, true));
    assert_eq!(p.carpetas, [base.join("Compartido"), suyo.join("Incoming")]);
    assert_eq!(p.carpetas_que_faltan, 1);
    assert_eq!(foto(&base), antes, "mirar no toca nada");
    std::fs::remove_dir_all(base).expect("borrar");
}

#[test]
fn el_de_un_windows_se_encuentra_desde_su_carpeta_y_sus_rutas_no_enganan() {
    let base = carpeta("windows");
    let (config, temporal) = (base.join("config"), base.join("Temp"));
    std::fs::create_dir_all(&config).expect("config");
    std::fs::create_dir_all(&temporal).expect("temp");
    let utf16 = |t: &str| {
        let mut b = vec![0xFF, 0xFE];
        b.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
        b
    };
    // Detrás de la identidad, eMule guarda dónde estaba su ventana.
    let numero = [&[0x14][..], &[3; 16], &[0; 44]].concat();
    std::fs::write(config.join(PREFERENCIAS), numero).expect("número");
    std::fs::write(config.join(CLAVE), cryptkey(1)).expect("clave");
    let ajustes =
        utf16("[eMule]\r\nTempDir=C:\\eMule\\Temp\r\nIncomingDir=C:\\eMule\\Incoming\r\n");
    std::fs::write(config.join("preferences.ini"), ajustes).expect("ajustes");
    std::fs::write(config.join("shareddir.dat"), utf16("D:\\Música\\\r\n")).expect("lista");
    let todo = datos(1000, 5);
    let ficha = part_met("Marea.txt", &todo, &[(500, 1000)], false);
    std::fs::write(temporal.join("001.part.met"), ficha).expect("ficha");
    std::fs::write(temporal.join("001.part"), &todo[..500]).expect("datos");

    let p = examinar(&base).expect("perfil");
    assert_eq!((p.cual, p.identidad), (Cual::Emule, true));
    assert_eq!(p.descargas.len(), 1);
    assert_eq!((p.carpetas.len(), p.carpetas_que_faltan), (0, 1));
    assert!(examinar(&temporal).is_err(), "ahí no hay ningún perfil");
    std::fs::remove_dir_all(base).expect("borrar");
}

#[test]
fn sin_la_clave_no_hay_identidad() {
    let base = carpeta("clave");
    let suyo = perfil(&base, b"");
    assert!(identidad(&suyo).is_none(), "vacía");
    for mala in [&b"no es base64!"[..], b"MIIBCA==", &cryptkey(1)[..100]] {
        std::fs::write(suyo.join(CLAVE), mala).expect("clave");
        assert!(identidad(&suyo).is_none());
    }
    std::fs::write(suyo.join(CLAVE), cryptkey(4)).expect("clave");
    assert!(identidad(&suyo).is_some());
    std::fs::write(suyo.join(PREFERENCIAS), [0; 17]).expect("número");
    assert!(identidad(&suyo).is_none(), "sin número");
    std::fs::remove_dir_all(base).expect("borrar");
}

#[test]
fn lo_copiado_se_comprueba_y_el_original_no_se_toca() {
    let base = carpeta("copiar");
    let suyo = perfil(&base, &cryptkey(9));
    let p = examinar(&suyo).expect("perfil");
    let antes = foto(&base);
    let paso = carpeta("copiar-paso");
    let datos = paso.join("0.part");
    let c = copiar(&p.descargas[0], &datos, &|_| {}).expect("copiar");
    assert_eq!(c.danados, 1);
    assert_eq!(c.en_disco, 19_500_000 - TROZO);
    assert_eq!(foto(&base), antes, "el otro sigue como estaba");

    let b = std::fs::read(paso.join("0.part.met")).expect("ficha");
    let nueva = DePartes::leer(&b).expect("se lee");
    assert_eq!(nueva.nombre, "La ría (1920).avi");
    assert_eq!(nueva.huecos, [(TROZO, TROZO * 2), (19_500_000, 19_956_000)]);
    assert!(nueva.parada && nueva.trozos.len() == 3);
    let dicha = std::time::UNIX_EPOCH + std::time::Duration::from_secs(nueva.fecha.into());
    let suya = datos.metadata().and_then(|m| m.modified()).expect("fecha");
    assert_eq!(suya, dicha, "si no, aMule la repasaría entera");
    // La categoría de allí y los trozos que daba por malos no pasan.
    let hay = |cual: u8| {
        b.windows(4)
            .any(|v| v[1..] == [1, 0, cual] && matches!(v[0], 2 | 3))
    };
    assert!(hay(0x18) && hay(0x27) && hay(0x50));
    assert!(!hay(0x53) && !hay(0x24));

    let segunda = paso.join("1.part");
    let c = copiar(&p.descargas[1], &segunda, &|_| {}).expect("copiar");
    assert_eq!((c.danados, c.en_disco), (0, 200_000));
    for c in [base, paso] {
        std::fs::remove_dir_all(c).expect("borrar");
    }
}

#[test]
fn una_descarga_que_es_un_enlace_no_se_sigue() {
    let base = carpeta("enlace");
    let suyo = perfil(&base, &cryptkey(9));
    let temporal = base.join("disco/Temp de aMule");
    let secreto = base.join("secreto.txt");
    std::fs::write(&secreto, datos(300_000, 2)).expect("secreto");
    std::fs::remove_file(temporal.join("002.part")).expect("quitar");
    std::os::unix::fs::symlink(&secreto, temporal.join("002.part")).expect("enlace");
    let p = examinar(&suyo).expect("perfil");
    assert_eq!(p.descargas.len(), 1);
    assert!(p.descartadas.iter().any(|d| d.nombre == "Faros.pdf"));
    std::fs::remove_dir_all(base).expect("borrar");
}

#[test]
fn una_ficha_con_miles_de_huecos_no_atasca() {
    let todo = datos(TROZO as usize * 2, 3);
    let huecos: Vec<(u32, u32)> = (0..45_000).map(|n| (n * 4, n * 4 + 2)).collect();
    let b = part_met("Muchos.bin", &todo, &huecos, false);
    let antes = std::time::Instant::now();
    let d = DePartes::leer(&b).expect("se lee");
    assert_eq!(d.huecos.len(), 45_000);
    assert_eq!(d.enteros().len(), 1, "el segundo trozo no tiene ninguno");
    assert!(antes.elapsed().as_secs() < 5, "{:?}", antes.elapsed());
}

#[test]
fn una_ficha_se_entiende_igual_despues_de_escribirla() {
    let todo = datos(TROZO as usize * 2, 3);
    let b = part_met(
        "Un múltiplo.bin",
        &todo,
        &[(5, 10), (8, 40), (100, 200)],
        false,
    );
    let d = DePartes::leer(&b).expect("se lee");
    assert_eq!(d.huecos, [(5, 40), (100, 200)]);
    assert_eq!(d.trozos.len(), 3, "el de más va vacío");
    assert_eq!(d.enteros().len(), 1);
    assert_eq!(DePartes::leer(&d.escribir()), Ok(d.clone()));
    // De más de 4 GB, con los números largos.
    let mut grande = d;
    grande.tamano = 6 << 30;
    grande.trozos.clear();
    grande.huecos = vec![(5 << 30, 6 << 30)];
    assert_eq!(grande.escribir()[0], 0xE2);
    assert_eq!(DePartes::leer(&grande.escribir()), Ok(grande));
}

#[test]
fn un_nombre_no_se_sale_de_su_carpeta() {
    let nombre = |n: &str| {
        let b = part_met(n, &datos(10, 1), &[(0, 10)], false);
        DePartes::leer(&b).expect("se lee").nombre
    };
    assert_eq!(nombre("../../.ssh/id"), "-..-.ssh-id");
    assert_eq!(nombre("..").as_str(), "");
    assert_eq!(nombre("a\u{202e}fdp.exe\n"), "afdp.exe");
    assert!(nombre(&"ñ".repeat(400)).len() <= 240);
}

#[test]
fn lo_danado_no_tumba_nada() {
    let buena = part_met("Ola.bin", &datos(TROZO as usize + 9, 1), &[(7, 90)], false);
    let (conocidos, clientes) = (known_met(&[1, 2, 3]), clients_met(&[(1, 2, 3, 4, 5); 3]));
    for corte in 0..buena.len() {
        assert!(DePartes::leer(&buena[..corte]).is_err(), "{corte}");
    }
    for corte in 0..conocidos.len() {
        assert!(Conocidos::leer(&conocidos[..corte]).is_err(), "{corte}");
    }
    for corte in 0..clientes.len() {
        assert!(Clientes::leer(&clientes[..corte]).is_err(), "{corte}");
    }
    // Sin el final de un hueco, lo que falta pasaría por bajado.
    let mut a_medias = part_met("Ola.bin", &datos(100, 1), &[], false);
    let cuantas = a_medias.len();
    etiqueta(&mut a_medias, b"\x090", 7);
    let i = 1 + 4 + 16 + 2;
    a_medias[i] += 1;
    assert!(cuantas < a_medias.len());
    assert_eq!(DePartes::leer(&a_medias), Err(Mal::Danado));
    let mut vieja = buena.clone();
    vieja[0] = 0xE1;
    assert_eq!(DePartes::leer(&vieja), Err(Mal::Antiguo));
    // Con cualquier byte cambiado acaba, y lo que dice cabe en lo que mide.
    let mut azar = 0x2545_F491_4F6C_DD1D_u64;
    for _ in 0..30_000 {
        let mut b = buena.clone();
        for _ in 0..3 {
            azar ^= azar << 13;
            azar ^= azar >> 7;
            azar ^= azar << 17;
            let i = (azar >> 16) as usize % b.len();
            b[i] = azar as u8;
        }
        if let Ok(d) = DePartes::leer(&b) {
            assert!(d.en_disco() <= d.tamano);
            assert!(d.huecos.iter().all(|(de, a)| de < a && *a <= d.tamano));
            assert!(DePartes::leer(&d.escribir()).is_ok());
        }
    }
}

#[test]
fn traerlo_dos_veces_no_duplica_ni_regala_creditos() {
    let (mios, suyos) = (known_met(&[1, 5]), known_met(&[1, 2]));
    let junta = juntar_conocidos(Some(&mios), &suyos).expect("junta");
    assert_eq!(Conocidos::leer(&junta).expect("se lee").cuantos(), 3);
    assert_eq!(juntar_conocidos(Some(&junta), &suyos), Some(junta));

    let mia = clients_met(&[(1, 100, 7, 50, 1), (2, 1, 1, 50, 1), (3, 9, 9, 10, 1)]);
    // Con el primero coincide la clave; el tercero se ha visto después con otra.
    let otra = clients_met(&[(1, 40, 6 << 32, 60, 1), (3, 2, 2, 90, 8), (4, 5, 5, 5, 5)]);
    let mut con_cola = mia.clone();
    con_cola.extend(b"cola");
    let junta = juntar_clientes(Some(&con_cola), &otra).expect("junta");
    let mut espera = clients_met(&[
        (1, 100, 6 << 32, 60, 1),
        (2, 1, 1, 50, 1),
        (3, 2, 2, 90, 8),
        (4, 5, 5, 5, 5),
    ]);
    espera.extend(b"cola");
    assert_eq!(junta, espera);
    assert_eq!(juntar_clientes(Some(&junta), &otra), Some(junta));
    // Uno propio dañado no se lleva por delante el que llega, ni al revés.
    assert_eq!(juntar_clientes(Some(b"roto"), &otra), Some(otra));
    assert_eq!(juntar_clientes(Some(&mia), b"roto"), None);
}

#[test]
fn se_sabe_si_esta_abierto_por_su_candado() {
    let base = carpeta("candado");
    let candado = base.join("muleLock");
    assert!(!super::cogida(&candado), "no existe");
    std::fs::write(&candado, b"1").expect("candado");
    assert!(!super::cogida(&candado), "de otra vez");
    // El propio proceso no se ve a sí mismo: lo coge otro.
    let mut otro = std::process::Command::new("/usr/bin/perl")
        .args([
            "-MFcntl=:DEFAULT,:flock",
            "-e",
            "open F,'+<',$ARGV[0] or die; my $c=pack('qqlss',0,0,0,F_WRLCK,0); fcntl(F,F_SETLK,$c) or die; print \"ya\\n\"; close STDOUT; sleep 20",
        ])
        .arg(&candado)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("perl");
    let mut dicho = String::new();
    std::io::Read::read_to_string(&mut otro.stdout.take().expect("salida"), &mut dicho)
        .expect("leer");
    assert_eq!(dicho.trim(), "ya");
    assert!(super::cogida(&candado));
    otro.kill().expect("matar");
    otro.wait().expect("esperar");
    assert!(!super::cogida(&candado));
    std::fs::remove_dir_all(base).expect("borrar");
}

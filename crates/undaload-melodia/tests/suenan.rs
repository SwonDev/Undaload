//! Cada muestra lleva un la de 440, y tiene que oírse ese y no otro. Las muestras se hicieron para esto, byte a byte, y
//! son de dominio público (CC0).

use undaload_encierro as _;

use std::cell::Cell;
use std::io::Cursor;
use std::path::PathBuf;

use undaload_melodia::{Falla, Vecinos, mirar, tocar};

fn muestra(nombre: &str) -> Vec<u8> {
    let ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/muestras");
    std::fs::read(ruta.join(nombre)).expect(nombre)
}

/// Los bits de un FLAC, de mayor a menor.
struct Bits<'a>(&'a [u8], usize);

impl Bits<'_> {
    fn sacar(&mut self, n: usize) -> u64 {
        (0..n).fold(0, |v, _| {
            let bit = self.0[self.1 / 8] >> (7 - self.1 % 8) & 1;
            self.1 += 1;
            v << 1 | u64::from(bit)
        })
    }

    fn con_signo(&mut self, n: usize) -> i64 {
        let v = self.sacar(n) as i64;
        v << (64 - n) >> (64 - n)
    }
}

/// Lo que hay en un FLAC de los que se hacen aquí: con esto se comprueba también que está bien escrito.
fn abrir(b: &[u8]) -> (u32, Vec<[i64; 2]>, String) {
    assert_eq!(&b[..4], b"fLaC");
    let mut f = Bits(b, 8 * 18);
    let ritmo = f.sacar(20) as u32;
    f.sacar(8);
    let cuantas = f.sacar(36) as usize;
    let mide = u32::from_be_bytes([0, b[43], b[44], b[45]]) as usize;
    let etiquetas = String::from_utf8_lossy(&b[46..46 + mide]).into_owned();
    let mut f = Bits(b, 8 * (46 + mide));
    let mut sale = Vec::new();
    while f.1 / 8 < b.len() {
        assert_eq!(f.sacar(16), 0b1111_1111_1111_1000);
        let (largo, _) = (f.sacar(4), f.sacar(4));
        let (reparto, _) = (f.sacar(4), f.sacar(4));
        // El número del bloque, como un carácter.
        let primero = f.sacar(8) as u8;
        f.sacar(8 * (primero.leading_ones() as usize).saturating_sub(1));
        let n = if largo == 12 {
            4096
        } else {
            f.sacar(16) as usize + 1
        };
        f.sacar(8);
        let mas = |c| usize::from(matches!((reparto, c), (8, 1) | (9, 0)));
        let c = [canal(&mut f, n, 16 + mas(0)), canal(&mut f, n, 16 + mas(1))];
        f.1 = f.1.next_multiple_of(8) + 16;
        for (a, b) in c[0].iter().zip(&c[1]) {
            sale.push(match reparto {
                8 => [*a, a - b],
                9 => [a + b, *b],
                _ => [*a, *b],
            });
        }
    }
    assert_eq!(sale.len(), cuantas);
    (ritmo, sale, etiquetas)
}

fn canal(f: &mut Bits<'_>, n: usize, bits: usize) -> Vec<i64> {
    f.sacar(1);
    let clase = f.sacar(6) as usize;
    f.sacar(1);
    match clase {
        0 => return vec![f.con_signo(bits); n],
        1 => return (0..n).map(|_| f.con_signo(bits)).collect(),
        _ => {}
    }
    let orden = clase - 8;
    let mut v: Vec<i64> = (0..orden).map(|_| f.con_signo(bits)).collect();
    f.sacar(2);
    let parte = f.sacar(4) as usize;
    for t in 0..1 << parte {
        let k = f.sacar(4) as usize;
        for _ in 0..(n >> parte) - if t == 0 { orden } else { 0 } {
            let mut alto = 0;
            while f.sacar(1) == 0 {
                alto += 1;
            }
            let u = alto << k | f.sacar(k);
            let resto = (u >> 1) as i64 ^ -((u & 1) as i64);
            let antes = |i: usize| v[v.len() - i];
            let espera = match orden {
                0 => 0,
                1 => antes(1),
                2 => 2 * antes(1) - antes(2),
                3 => 3 * antes(1) - 3 * antes(2) + antes(3),
                _ => 4 * antes(1) - 6 * antes(2) + 4 * antes(3) - antes(4),
            };
            v.push(espera + resto);
        }
    }
    v
}

/// Lo fuerte que suena una frecuencia.
fn fuerza(son: &[f64], ritmo: f64, hz: f64) -> f64 {
    let paso = std::f64::consts::TAU * hz / ritmo;
    let (a, b) = son.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, v)| {
        let (s, c) = (paso * i as f64).sin_cos();
        (a + v * c, b + v * s)
    });
    a.hypot(b) / son.len() as f64
}

fn oir(nombre: &str, cual: usize) -> (f64, Vec<u8>) {
    let mut sale = Cursor::new(Vec::new());
    // Con seis segundos basta: el resto es igual.
    let quedan = Cell::new(120);
    let seguir = || {
        quedan.set(quedan.get() - 1);
        quedan.get() > 0
    };
    let b = muestra(nombre);
    match tocar(&b, nombre, &[], cual, &mut sale, &seguir) {
        Ok(dura) => (dura, sale.into_inner()),
        Err(Falla::Demasiado) => (f64::INFINITY, Vec::new()),
        Err(e) => panic!("{nombre}: {e}"),
    }
}

#[test]
fn cada_una_suena_en_su_nota() {
    for (nombre, dura) in [
        ("faro.nsfe", 2.5),
        ("faro.ay", 2.5),
        ("faro.sap", 2.5),
        ("faro.ym", 2.0),
        ("en-lha.ym", 2.0),
        ("faro.spc", 3.5),
        ("faro.vgm", 1.0),
        ("opm.vgm", 1.0),
        ("opll.vgm", 1.0),
        ("faro.mtm", 7.68),
        ("faro.stm", 7.62),
        ("faro.okt", 7.68),
        ("faro.669", 8.2),
        ("faro.psf", 2.5),
        ("faro.ptm", 7.7),
        ("faro.dbm", 7.7),
        ("faro.ssf", 2.5),
        ("faro.gsf", 2.5),
        ("faro.2sf", 2.5),
        ("faro.ncsf", 2.5),
        ("en-ice.sndh", 2.0),
    ] {
        let (segundos, b) = oir(nombre, 0);
        assert!((segundos - dura).abs() < 0.1, "{nombre} dura {segundos}");
        let (ritmo, son, _) = abrir(&b);
        let son: Vec<f64> = son[2000..]
            .iter()
            .take(ritmo as usize / 2)
            .map(|m| (m[0] + m[1]) as f64)
            .collect();
        let la = fuerza(&son, f64::from(ritmo), 440.0);
        assert!(la > 100.0, "{nombre}: apenas suena, {la}");
        for otra in [392.0, 415.3, 466.2, 493.9] {
            let suya = fuerza(&son, f64::from(ritmo), otra);
            assert!(
                suya < la / 4.0,
                "{nombre}: {otra} Hz da {suya} y el la, {la}"
            );
        }
    }
}

/// Las que no dicen cuánto duran: se corta a mano, que lo que importa es la nota.
#[test]
fn las_de_varias_canciones_dan_la_que_se_pide() {
    for nombre in [
        "faro.nsf",
        "faro.gbs",
        "faro.sid",
        "faro.ay",
        "faro.kss",
        "faro.hes",
        "faro.sndh",
        "faro.ahx",
        "faro.hvl",
        "faro.med",
    ] {
        let b = muestra(nombre);
        for (cual, hz) in [(0, 440.0), (1, 660.0)] {
            // Un la en las dos: ese solo tiene una canción.
            if nombre == "faro.hes" && cual == 1 {
                continue;
            }
            let mut sale = Cursor::new(Vec::new());
            tocar(&b, nombre, &[], cual, &mut sale, &|| true).expect(nombre);
            let (ritmo, son, _) = abrir(sale.get_ref());
            let son: Vec<f64> = son[2000..24_000].iter().map(|m| m[0] as f64).collect();
            let suya = fuerza(&son, f64::from(ritmo), hz);
            let otra = fuerza(
                &son,
                f64::from(ritmo),
                if cual == 0 { 660.0 } else { 440.0 },
            );
            assert!(
                suya > 50.0 && otra < suya / 4.0,
                "{nombre} {cual}: {suya} y {otra}"
            );
        }
    }
}

#[test]
fn una_pista_que_no_suena_lo_dice() {
    let b = muestra("callada.kss");
    let hace = |cual| {
        tocar(
            &b,
            "callada.kss",
            &[],
            cual,
            Cursor::new(Vec::new()),
            &|| true,
        )
    };
    assert_eq!(hace(0), Err(Falla::Vacio));
    assert!(hace(1).is_ok());
}

#[test]
fn las_que_no_dicen_cuanto_duran_se_apagan_solas() {
    let b = muestra("faro.nsf");
    let mut sale = Cursor::new(Vec::new());
    let dura = tocar(&b, "faro.nsf", &[], 1, &mut sale, &|| true).expect("suena");
    assert!((150.0..=158.0).contains(&dura), "{dura}");
    let (_, son, _) = abrir(sale.get_ref());
    let pico = |t: &[[i64; 2]]| t.iter().map(|m| m[0].abs()).max().unwrap_or(0);
    assert!(pico(&son[..44_100]) > 2000);
    assert!(pico(&son[son.len() - 4000..]) < 200);
}

#[test]
fn lo_que_dicen_de_si_llega_al_reproductor() {
    let c = mirar(&muestra("faro.nsfe"), "faro.nsfe").expect("se lee");
    let titulos: Vec<_> = c.pistas.iter().map(|p| p.titulo.as_str()).collect();
    assert_eq!(titulos, ["Marea", "Ría"]);
    assert_eq!((c.album.as_str(), c.autor.as_str()), ("Faros", "Undaload"));
    let (_, _, etiquetas) = abrir(&oir("faro.nsfe", 0).1);
    for e in [
        "TITLE=Marea",
        "ALBUM=Faros",
        "ARTIST=Undaload",
        "TRACKNUMBER=1",
    ] {
        assert!(etiquetas.contains(e), "{e}: {etiquetas:?}");
    }
    let c = mirar(&muestra("faro.ay"), "faro.ay").expect("se lee");
    assert_eq!(
        (c.pistas[1].titulo.as_str(), c.pistas[1].segundos),
        ("Ria", Some(2.0))
    );
    let c = mirar(&muestra("faro.vgz"), "faro.vgz").expect("se lee");
    assert_eq!(c.formato, "Música de Sega Mega Drive");
    // Una vuelta de más y lo que tarda en apagarse.
    assert_eq!(c.pistas[0].segundos, Some(1.5));
    assert_eq!(c.pistas[0].fundido, Some(8.0));
    for (nombre, album) in [("faro.gbs", "Faro de Vilán"), ("faro.sid", "Faro de Vilán")] {
        let c = mirar(&muestra(nombre), nombre).expect(nombre);
        assert_eq!((c.album.as_str(), c.pistas.len()), (album, 2), "{nombre}");
    }
}

#[test]
fn se_conocen_por_dentro_y_no_por_el_nombre() {
    for nombre in [
        "faro.nsf",
        "faro.spc",
        "faro.gbs",
        "faro.sid",
        "faro.vgm",
        "faro.kar",
        "faro.ay",
        "faro.kss",
        "faro.sap",
        "faro.hes",
        "faro.ym",
        "faro.psf",
        "faro.sndh",
        "faro.ahx",
        "faro.hvl",
        "faro.med",
        "faro.dbm",
        "faro.ptm",
        "faro.ssf",
        "faro.gsf",
        "faro.2sf",
        "faro.ncsf",
    ] {
        assert!(mirar(&muestra(nombre), "sin nombre").is_ok(), "{nombre}");
    }
    assert_eq!(mirar(b"nada que ver", "a.nsf").err(), Some(Falla::NoEs));
    assert_eq!(mirar(b"", "a.mod").err(), Some(Falla::NoEs));
    // El de un chip que no se imita lo dice.
    assert_eq!(
        mirar(&muestra("mudo.vgm"), "a.vgm").err(),
        Some(Falla::SinChip)
    );
}

/// Uno de PlayStation que lleva los sonidos aparte y cambia de nota con un reloj del sistema, al segundo.
#[test]
fn la_de_playstation_busca_sus_sonidos() {
    let (b, sonidos) = (muestra("marea.minipsf"), muestra("faro.psflib"));
    let c = mirar(&b, "marea.minipsf").expect("se lee");
    assert_eq!(
        (c.aparte.as_str(), c.pistas[0].segundos),
        ("faro.psflib", Some(2.0))
    );
    let con = |vecinos: Vecinos<'_>| {
        let mut sale = Cursor::new(Vec::new());
        tocar(&b, "marea.minipsf", vecinos, 0, &mut sale, &|| true).map(|_| sale.into_inner())
    };
    assert_eq!(con(&[]), Err(Falla::FaltaVecino));
    assert_eq!(con(&[("otro.psflib", &sonidos)]), Err(Falla::FaltaVecino));
    assert_eq!(con(&[("faro.psflib", b"nada")]), Err(Falla::Danado));
    // Las de otras consolas van en el mismo envoltorio: se dice de cuál son y lo que cuentan de sí.
    let mut otra = muestra("faro.psf");
    otra[3] = 0x12;
    let c = mirar(&otra, "faro.dsf").expect("se lee");
    assert_eq!(c.formato, "Música de Dreamcast");
    assert_eq!(
        (c.album.as_str(), c.pistas[0].titulo.as_str()),
        ("Faro de Vilán", "Marea")
    );
    let hecho = tocar(&otra, "faro.dsf", &[], 0, Cursor::new(Vec::new()), &|| true);
    assert_eq!(hecho, Err(Falla::SinChip));
    let (ritmo, son, _) =
        abrir(&con(&[("otro.psflib", b"nada"), ("Faro.PSFLIB", &sonidos)]).expect("suena"));
    for (desde, hz, otra) in [(4_000, 440.0, 660.0), (50_000, 660.0, 440.0)] {
        let son: Vec<f64> = son[desde..desde + 30_000]
            .iter()
            .map(|m| m[0] as f64)
            .collect();
        let suya = fuerza(&son, f64::from(ritmo), hz);
        assert!(
            suya > 1000.0 && fuerza(&son, f64::from(ritmo), otra) < suya / 10.0,
            "{hz}: {suya}"
        );
    }
}

/// Un archivo de consola, hecho aquí.
fn envolver(version: u8, reserva: &[u8], programa: &[u8], etiquetas: &str) -> Vec<u8> {
    use std::io::Write as _;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(programa).expect("en memoria");
    let z = z.finish().expect("en memoria");
    let mut b = vec![b'P', b'S', b'F', version];
    b.extend((reserva.len() as u32).to_le_bytes());
    b.extend((z.len() as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend(reserva);
    b.extend(z);
    b.extend(b"[TAG]");
    b.extend(etiquetas.as_bytes());
    b
}

/// La reserva y el programa de una muestra, ya sin comprimir.
fn desenvolver(b: &[u8]) -> (Vec<u8>, Vec<u8>) {
    use std::io::Read as _;
    let reserva = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let mut programa = Vec::new();
    let _ = flate2::read::ZlibDecoder::new(&b[16 + reserva..]).read_to_end(&mut programa);
    (b[16..16 + reserva].to_vec(), programa)
}

/// Lo fuerte que suenan esas dos notas al principio.
fn notas(b: &[u8], nombre: &str, vecinos: Vecinos<'_>, hz: [f64; 2]) -> Result<[f64; 2], Falla> {
    let mut sale = Cursor::new(Vec::new());
    tocar(b, nombre, vecinos, 0, &mut sale, &|| true)?;
    let (ritmo, son, _) = abrir(sale.get_ref());
    let son: Vec<f64> = son[2000..24_000].iter().map(|m| m[0] as f64).collect();
    Ok(hz.map(|hz| fuerza(&son, f64::from(ritmo), hz)))
}

/// La canción es un trocito que cambia una nota o elige otra, y lo demás está en el archivo de al lado.
#[test]
fn las_de_nintendo_buscan_sus_sonidos() {
    for (nombre, aparte) in [
        ("marea.minigsf", "faro.gsflib"),
        ("marea.minincsf", "faro.ncsflib"),
    ] {
        let (b, sonidos) = (muestra(nombre), muestra(aparte));
        assert_eq!(mirar(&b, nombre).expect("se lee").aparte, aparte);
        let con = |vecinos: Vecinos<'_>| notas(&b, nombre, vecinos, [660.0, 440.0]);
        assert_eq!(con(&[]), Err(Falla::FaltaVecino), "{nombre}");
        // El de otra consola, aunque se llame igual, no vale.
        let ajeno = muestra("faro.psflib");
        assert_eq!(con(&[(aparte, &ajeno)]), Err(Falla::Danado), "{nombre}");
        let [mi, la] = con(&[(aparte, &sonidos)]).expect(nombre);
        assert!(mi > 500.0 && la < mi / 10.0, "{nombre}: {mi} y {la}");
    }
}

/// Los de Sega llevan a veces varios, y cada uno va encima de los de antes.
#[test]
fn los_archivos_de_al_lado_se_ponen_por_orden() {
    let (_, programa) = desenvolver(&muestra("faro.ssf"));
    let b = envolver(0x11, &[], &programa, "_lib2=octava.ssflib\nlength=1\n");
    // La octava, donde la lee el programa: una más arriba.
    let octava = envolver(0x11, &[], &[0xF0, 4, 0, 0, 0, 0], "");
    let hz = [882.0, 441.0];
    let falta = notas(&b, "a.ssf", &[], hz);
    assert_eq!(falta, Err(Falla::FaltaVecino));
    let [alto, bajo] = notas(&b, "a.ssf", &[("octava.ssflib", &octava)], hz).expect("suena");
    assert!(alto > 1000.0 && bajo < alto / 10.0, "{alto} y {bajo}");
    // Uno que se pide a sí mismo no da vueltas.
    let rosca = envolver(0x11, &[], &programa, "_lib=rosca.ssf\n_lib2=rosca.ssf\n");
    let vecinos: Vecinos<'_> = &[("rosca.ssf", &rosca)];
    assert_eq!(notas(&rosca, "rosca.ssf", vecinos, hz), Err(Falla::Danado));
}

#[test]
fn los_de_amiga_y_atari_dicen_como_se_llaman() {
    for (nombre, formato, album, titulos) in [
        (
            "faro.sndh",
            "Música de Atari ST",
            "Faro de Vilan",
            &["Marea", "Ría"][..],
        ),
        ("faro.med", "Música de OctaMED", "", &["Marea", "Ría"]),
        ("faro.ahx", "Música de AHX", "Marea", &["", ""]),
        ("faro.hvl", "Música de HivelyTracker", "Marea", &["", ""]),
        ("faro.dbm", "Música de módulos", "", &["Marea"]),
        ("faro.ptm", "Música de módulos", "", &["Marea"]),
    ] {
        let c = mirar(&muestra(nombre), nombre).expect(nombre);
        assert_eq!((c.formato.as_str(), c.album.as_str()), (formato, album));
        let suyos: Vec<_> = c.pistas.iter().map(|p| p.titulo.as_str()).collect();
        assert_eq!(suyos, titulos, "{nombre}");
    }
}

/// El programa que lleva dentro también lo ha escrito cualquiera, y va comprimido: los golpes, por dentro.
#[test]
fn un_programa_de_consola_roto_no_tumba_nada() {
    let mut azar = 0x9E37_79B9_7F4A_7C15_u64;
    let mut dado = |hasta: usize| {
        azar ^= azar << 13;
        azar ^= azar >> 7;
        azar ^= azar << 17;
        (azar % hasta as u64) as usize
    };
    let golpes = std::env::var("UNDALOAD_GOLPES")
        .ok()
        .and_then(|n| n.parse().ok());
    // Dónde está la cabecera de cada uno y dónde las instrucciones, que son pocas.
    for (nombre, cabecera, programa) in [
        ("faro.psf", 0x10..0x38, 0x800..0xA00),
        ("faro.psflib", 0x10..0x38, 0x800..0xA00),
        ("faro.ssf", 0..12, 0x404..0x470),
        ("faro.gsf", 0..12, 12..0x110),
        ("faro.2sf", 0..0x50, 0x208..0x260),
        ("faro.ncsf", 0..0x40, 0x40..0x300),
    ] {
        let b = muestra(nombre);
        let (reserva, sano) = desenvolver(&b);
        for vez in 0..golpes.unwrap_or(300) {
            let mut p = sano.clone();
            for _ in 0..=vez % 4 {
                let donde = if vez % 5 == 0 { &cabecera } else { &programa };
                let i = donde.start + dado(donde.len());
                if let Some(v) = p.get_mut(i) {
                    *v = dado(256) as u8;
                }
            }
            if vez % 7 == 0 {
                p.truncate(dado(p.len()));
            }
            let quedan = Cell::new(3);
            let seguir = || {
                quedan.set(quedan.get() - 1);
                quedan.get() > 0
            };
            let b = envolver(b[3], &reserva, &p, "");
            let _ = tocar(&b, nombre, &[], 0, Cursor::new(Vec::new()), &seguir);
        }
    }
}

/// Un archivo estropeado puede sonar mal o no sonar, pero ni tumba al que lo toca ni lo deja colgado.
#[test]
fn a_golpes_no_se_cae_ninguna() {
    let mut azar = 0x2545_F491_4F6C_DD1D_u64;
    let mut dado = |hasta: usize| {
        azar ^= azar << 13;
        azar ^= azar >> 7;
        azar ^= azar << 17;
        (azar % hasta.max(1) as u64) as usize
    };
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/muestras");
    let mut todas: Vec<_> = std::fs::read_dir(carpeta)
        .expect("muestras")
        .map(|e| e.expect("entrada").path())
        .collect();
    todas.sort();
    let golpes = std::env::var("UNDALOAD_GOLPES")
        .ok()
        .and_then(|n| n.parse().ok());
    for ruta in todas {
        let nombre = ruta
            .file_name()
            .expect("nombre")
            .to_string_lossy()
            .into_owned();
        let sana = std::fs::read(&ruta).expect("muestra");
        for vez in 0..golpes.unwrap_or(120) {
            let mut b = sana.clone();
            match vez % 4 {
                0 => b.truncate(dado(b.len())),
                1 => {
                    // Casi todo lo que manda está al principio.
                    let i = dado(b.len().min(0x120));
                    b[i] = dado(256) as u8;
                }
                2 => {
                    for _ in 0..8 {
                        let i = dado(b.len());
                        b[i] = dado(256) as u8;
                    }
                }
                _ => {
                    let i = dado(b.len().saturating_sub(4));
                    b[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0x7F]);
                }
            }
            let quedan = Cell::new(12);
            let seguir = || {
                quedan.set(quedan.get() - 1);
                quedan.get() > 0
            };
            let pistas = mirar(&b, &nombre).map_or(1, |c| c.pistas.len());
            let _ = tocar(
                &b,
                &nombre,
                &[],
                dado(pistas),
                Cursor::new(Vec::new()),
                &seguir,
            );
        }
    }
}

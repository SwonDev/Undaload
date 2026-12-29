//! Archivos estropeados a propósito: de cada muestra salen cientos con bytes cambiados, trozos quitados y repetidos.
//! Ninguno puede tumbar a un lector ni tenerlo dando vueltas. Los golpes son siempre los mismos: con
//! `UNDALOAD_GOLPES=n` se dan más, y con `UNDALOAD_ARCHIVOS` (rutas separadas por «:»), a otros archivos.

use undaload_encierro as _;

use std::io::Cursor;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use undaload_lectura::malla::{self, Mirada3d};
use undaload_lectura::{Partes, djvu, postscript};

struct Azar(u64);

impl Azar {
    fn hasta(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn estropear(bien: &[u8], azar: &mut Azar) -> Vec<u8> {
    let mut b = bien.to_vec();
    for _ in 0..=azar.hasta(6) {
        if b.len() < 8 {
            break;
        }
        // La mitad de los golpes, al principio: es donde están las medidas y los sitios.
        let tope = if azar.hasta(2) == 0 {
            b.len().min(600)
        } else {
            b.len()
        };
        let i = azar.hasta(tope - 4);
        match azar.hasta(6) {
            0 => b[i] ^= 1 << azar.hasta(8),
            1 => b[i..i + 4].fill(0xFF),
            2 => b[i..i + 4].fill(0),
            3 => b.truncate(i + 4),
            4 => {
                let n = azar.hasta(40).min(b.len() - i);
                b.drain(i..i + n);
            }
            _ => {
                let n = azar.hasta(40).min(b.len() - i);
                let otra = b[i..i + n].to_vec();
                let donde = azar.hasta(b.len());
                b.splice(donde..donde, otra);
            }
        }
    }
    b
}

/// Todo lo que haría el taller con él.
fn abrir(b: &[u8], nombre: &str) {
    let mut f = Cursor::new(b.to_vec());
    let cabeza = &b[..b.len().min(4096)];
    if djvu::lo_es(cabeza) {
        if let Ok(d) = djvu::Djvu::abrir(b) {
            let _ = (d.medida(0), d.pintar(0, 0.1), d.escrito(0), d.indice());
        }
        return;
    }
    if postscript::lo_es(cabeza) {
        let _ = postscript::a_pdf(b);
    }
    if malla::lo_es(cabeza, b.len() as u64, nombre)
        && let Ok(m) = malla::leer(&mut f, nombre, None)
    {
        let v = Mirada3d {
            giro: 0.6,
            alza: 0.4,
            cerca: 1.0,
            corre: [0.0; 2],
            ancho: 160,
            alto: 120,
            alambre: false,
            fina: false,
        };
        let mut puntos = vec![0; 160 * 120 * 4];
        malla::pintar(&m, &v, &mut puntos, &|| true);
    }
    let _ = undaload_lectura::traducir(&mut f, cabeza, nombre);
    let _ = undaload_lectura::dibujar(&mut f, nombre);
    let _ = undaload_lectura::leer(&mut f, nombre);
    let _ = undaload_lectura::previa(&mut f, cabeza);
    let _ = undaload_lectura::mirar(&mut f);
    if let Ok(p) = Partes::de(&mut f, &|| true) {
        let _ = p.leer(&mut f, nombre, 0, Some("faro"), &|| true);
    }
}

#[test]
fn ningun_archivo_estropeado_tumba_a_un_lector() {
    let golpes = std::env::var("UNDALOAD_GOLPES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60);
    let archivos: Vec<PathBuf> = match std::env::var("UNDALOAD_ARCHIVOS") {
        Ok(suyos) => suyos.split(':').map(PathBuf::from).collect(),
        Err(_) => {
            let aqui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload/tests/muestras");
            let hay = std::fs::read_dir(aqui).expect("muestras").flatten();
            hay.map(|e| e.path()).collect()
        }
    };
    let mut mal = Vec::new();
    for ruta in archivos {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let bien = std::fs::read(&ruta).expect("muestra");
        let mut azar = Azar(0x9E37_79B9_7F4A_7C15 ^ bien.len() as u64);
        for n in 0..golpes {
            let b = estropear(&bien, &mut azar);
            let empieza = Instant::now();
            if catch_unwind(|| abrir(&b, &nombre)).is_err() {
                mal.push(format!("{nombre}, golpe {n}: se rinde"));
            }
            // Holgado: es sin optimizar y en un Mac ocupado.
            if empieza.elapsed() > Duration::from_secs(20) {
                mal.push(format!("{nombre}, golpe {n}: {:?}", empieza.elapsed()));
            }
        }
    }
    assert!(mal.is_empty(), "{mal:#?}");
}

//! Hacer torrents de lo que sale de una carpeta. No se les da la carpeta: se les da la lista ya filtrada, con
//! los nombres de fuera y leída sin el lugar. Un torrent no puede cambiar, así que la carpeta se reparte en
//! varios y al cambiar algo solo se rehace el suyo.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use sha1::{Digest as _, Sha1};

use crate::catalogo::{Catalogo, Pieza};
use crate::lector::Lector;

/// Con más archivos sueltos que estos van todos en un torrent; con menos, cada uno en el suyo.
const SUELTOS: usize = 30;

/// Lo que va en un mismo torrent: una carpeta de las de fuera del todo, o un archivo suelto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unidad {
    /// Cómo se llama el torrent.
    pub nombre: String,
    /// Es un solo archivo, sin carpeta.
    pub suelto: bool,
    pub piezas: Vec<Arc<Pieza>>,
}

impl Unidad {
    /// Cambia si cambia algo de lo que lleva dentro.
    #[must_use]
    pub fn sello(&self) -> String {
        let mut h = Sha1::new();
        h.update(self.nombre.as_bytes());
        h.update([u8::from(self.suelto)]);
        for p in &self.piezas {
            h.update(p.sello.to_le_bytes());
            h.update(p.huella.tamano.to_le_bytes());
            h.update(p.fuera.as_bytes());
            h.update([0]);
        }
        en_hex(&h.finalize())
    }

    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.piezas.iter().map(|p| p.huella.tamano).sum()
    }

    /// En cuántas partes la reparte su torrent.
    #[must_use]
    pub fn partes(&self) -> u32 {
        u32::try_from(self.bytes().div_ceil(largo_de_pieza(self.bytes()))).unwrap_or(u32::MAX)
    }
}

/// Reparte la carpeta en torrents. `nombre`, el suyo, para los sueltos que van juntos.
#[must_use]
pub fn repartir(catalogo: &Catalogo, nombre: &str) -> Vec<Unidad> {
    let mut carpetas: BTreeMap<&str, Vec<Arc<Pieza>>> = BTreeMap::new();
    let mut sueltos = Vec::new();
    for pieza in catalogo.piezas().values() {
        match pieza.fuera.split_once('/') {
            Some((primera, _)) => carpetas.entry(primera).or_default().push(Arc::clone(pieza)),
            None => sueltos.push(Arc::clone(pieza)),
        }
    }
    let mut todas: Vec<Unidad> = carpetas
        .into_iter()
        .map(|(nombre, piezas)| Unidad {
            nombre: nombre.to_owned(),
            suelto: false,
            piezas,
        })
        .collect();
    if sueltos.len() > SUELTOS {
        todas.push(Unidad {
            nombre: nombre.to_owned(),
            suelto: false,
            piezas: sueltos,
        });
    } else {
        todas.extend(sueltos.into_iter().map(|p| Unidad {
            nombre: p.fuera.clone(),
            suelto: true,
            piezas: vec![p],
        }));
    }
    for unidad in &mut todas {
        unidad.piezas.sort_by(|a, b| a.fuera.cmp(&b.fuera));
    }
    // Un torrent sin un solo byte no se puede hacer.
    todas.retain(|u| u.bytes() > 0);
    todas
}

/// Un `.torrent` hecho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hecho {
    pub bytes: Vec<u8>,
    pub infohash: String,
}

impl Hecho {
    /// Uno que ya hizo [`hacer`] y se guardó. Nada si está roto.
    #[must_use]
    pub fn leer(bytes: Vec<u8>) -> Option<Self> {
        let desde = memchr::memmem::find(&bytes, b"4:infod")? + 6;
        let info = bytes.get(desde..bytes.len().checked_sub(1)?)?;
        let infohash = en_hex(&Sha1::digest(info));
        Some(Self { bytes, infohash })
    }
}

/// Lee todo y hace el `.torrent`. No lleva fecha, ni programa, ni nada que hable de este Mac. Bloquea.
///
/// # Errors
/// Si algo no se puede leer o ha cambiado, o si `seguir` dice que no.
pub fn hacer(
    unidad: &Unidad,
    lector: &Lector,
    rastreadores: &[&str],
    seguir: &dyn Fn(u64) -> bool,
) -> io::Result<Hecho> {
    /// Lo que se lee de una vez.
    const SORBO: u64 = 4 << 20;
    let cada = largo_de_pieza(unidad.bytes());
    let (mut huellas, mut suma, mut van, mut leido) = (Vec::new(), Sha1::new(), 0u64, 0u64);
    for pieza in &unidad.piezas {
        let mut desde = 0;
        while desde < pieza.huella.tamano {
            if !seguir(leido) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let largo = SORBO.min(pieza.huella.tamano - desde);
            let datos = lector.leer(pieza, desde, largo as usize)?;
            let mut resto = datos.as_slice();
            while !resto.is_empty() {
                let cabe = ((cada - van) as usize).min(resto.len());
                suma.update(&resto[..cabe]);
                van += cabe as u64;
                resto = &resto[cabe..];
                if van == cada {
                    huellas.extend(std::mem::take(&mut suma).finalize());
                    van = 0;
                }
            }
            desde += largo;
            leido += largo;
        }
    }
    if van > 0 {
        huellas.extend(suma.finalize());
    }
    let mut info = Vec::new();
    info.push(b'd');
    if unidad.suelto {
        texto(&mut info, b"length");
        numero(&mut info, unidad.bytes());
    } else {
        texto(&mut info, b"files");
        info.push(b'l');
        for pieza in &unidad.piezas {
            info.push(b'd');
            texto(&mut info, b"length");
            numero(&mut info, pieza.huella.tamano);
            texto(&mut info, b"path");
            info.push(b'l');
            for parte in dentro(unidad, pieza).split('/') {
                texto(&mut info, parte.as_bytes());
            }
            info.extend(b"ee");
        }
        info.push(b'e');
    }
    texto(&mut info, b"name");
    texto(&mut info, unidad.nombre.as_bytes());
    texto(&mut info, b"piece length");
    numero(&mut info, cada);
    texto(&mut info, b"pieces");
    texto(&mut info, &huellas);
    info.push(b'e');

    let mut bytes = Vec::with_capacity(info.len() + 512);
    bytes.push(b'd');
    if let Some(primero) = rastreadores.first() {
        texto(&mut bytes, b"announce");
        texto(&mut bytes, primero.as_bytes());
        texto(&mut bytes, b"announce-list");
        bytes.push(b'l');
        for r in rastreadores {
            bytes.push(b'l');
            texto(&mut bytes, r.as_bytes());
            bytes.push(b'e');
        }
        bytes.push(b'e');
    }
    texto(&mut bytes, b"info");
    bytes.extend(&info);
    bytes.push(b'e');
    Ok(Hecho {
        bytes,
        infohash: en_hex(&Sha1::digest(&info)),
    })
}

/// Cómo se llama una pieza dentro de su torrent.
fn dentro<'p>(unidad: &Unidad, pieza: &'p Pieza) -> &'p str {
    pieza
        .fuera
        .strip_prefix(&unidad.nombre)
        .and_then(|r| r.strip_prefix('/'))
        .unwrap_or(&pieza.fuera)
}

/// De 16 KiB a 16 MiB: unas mil quinientas piezas.
fn largo_de_pieza(bytes: u64) -> u64 {
    (bytes / 1_500)
        .next_power_of_two()
        .clamp(16 << 10, 16 << 20)
}

fn texto(a: &mut Vec<u8>, que: &[u8]) {
    a.extend(que.len().to_string().as_bytes());
    a.push(b':');
    a.extend(que);
}

fn numero(a: &mut Vec<u8>, n: u64) {
    a.push(b'i');
    a.extend(n.to_string().as_bytes());
    a.push(b'e');
}

fn en_hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut a, b| {
        let _ = write!(a, "{b:02x}");
        a
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogo::{Memoria, Opciones, mirar};
    use crate::filtro::Persona;
    use crate::pruebas::Taller;
    use crate::raiz::Raiz;

    fn catalogo(t: &Taller) -> (Catalogo, Lector) {
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).unwrap();
        let mut c = Catalogo::nuevo([0; 16]);
        let opciones = Opciones {
            sin_lugar: true,
            persona: Persona::nueva("Ana Núñez", "anunez"),
        };
        c.poner(&mirada, &opciones, None);
        (c, Lector::nuevo(raiz))
    }

    #[test]
    fn el_torrent_solo_lleva_lo_que_sale() {
        let t = Taller::nuevo("torrente");
        t.poner("c/Viaje/a.bin", &[1; 40_000]);
        t.poner("c/Viaje/fotos/playa.jpg", &crate::lugar::ejemplos::jpeg());
        t.poner("c/Viaje/.env", b"CLAVE=1");
        t.poner("c/Viaje/id_rsa", b"clave");
        t.poner("c/CV de Ana Núñez.pdf", b"cv");
        t.poner("c/vacio.txt", b"");
        let (c, lector) = catalogo(&t);
        let unidades = repartir(&c, "c");
        let nombres: Vec<_> = unidades
            .iter()
            .map(|u| (u.nombre.as_str(), u.piezas.len()))
            .collect();
        assert_eq!(nombres, [("Viaje", 2), ("CV.pdf", 1)]);
        let hecho = hacer(
            &unidades[0],
            &lector,
            &["udp://a.example:1/announce"],
            &|_| true,
        )
        .unwrap();
        let dicho = String::from_utf8_lossy(&hecho.bytes);
        for no in [
            ".env", "id_rsa", "Ana", "anunez", "creat", "undaload", "/Users", "Undaload",
        ] {
            assert!(!dicho.contains(no), "{no}");
        }
        assert!(dicho.contains("4:pathl5:fotos9:playa.jpgee"), "{dicho}");
        // Las piezas son de la foto sin el lugar, no de la del disco.
        let mut todo = vec![1; 40_000];
        let foto = &unidades[0].piezas[1];
        let limpia = lector.leer(foto, 0, foto.huella.tamano as usize).unwrap();
        assert_ne!(limpia, crate::lugar::ejemplos::jpeg());
        todo.extend(limpia);
        let huellas: Vec<u8> = todo.chunks(16 << 10).flat_map(Sha1::digest).collect();
        assert!(hecho.bytes.windows(huellas.len()).any(|v| v == huellas));
        assert_eq!(
            hecho,
            hacer(
                &unidades[0],
                &lector,
                &["udp://a.example:1/announce"],
                &|_| true
            )
            .unwrap()
        );
        assert_eq!(Hecho::leer(hecho.bytes.clone()), Some(hecho));
        assert_eq!(unidades[0].partes(), 3);
        assert!(hacer(&unidades[0], &lector, &[], &|_| false).is_err());
    }

    #[test]
    fn al_cambiar_algo_solo_cambia_su_torrent() {
        let t = Taller::nuevo("unidades");
        t.poner("c/A/1.txt", b"1");
        t.poner("c/B/1.txt", b"1");
        let sellos = |t: &Taller| -> Vec<String> {
            repartir(&catalogo(t).0, "c")
                .iter()
                .map(Unidad::sello)
                .collect()
        };
        let antes = sellos(&t);
        assert_eq!(antes, sellos(&t));
        t.poner("c/B/2.txt", b"2");
        let ahora = sellos(&t);
        assert!(antes[0] == ahora[0] && antes[1] != ahora[1]);
        for n in 0..40 {
            t.poner(&format!("c/{n}.txt"), b"x");
        }
        let muchos = repartir(&catalogo(&t).0, "Mi carpeta");
        assert_eq!(muchos.len(), 3);
        assert_eq!(
            (muchos[2].nombre.as_str(), muchos[2].piezas.len()),
            ("Mi carpeta", 40)
        );
    }
}

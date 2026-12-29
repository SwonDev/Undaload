//! Archivos con los mismos bytes, y cuánto se recuperaría de verdad al quitar uno. Un clon de APFS o un
//! enlace duro tienen lo mismo dentro y no ocupan: quitarlos no libera nada, y se dice.

use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::hash::sha256_archivo;
use crate::store::{Elemento, Store};

/// Por debajo de esto no merece la pena preguntar a nadie.
const MINIMO: u64 = 64 * 1024;

/// Unos archivos que llevan dentro lo mismo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Iguales {
    /// Lo que mide cada uno.
    pub tamano: u64,
    /// Los que son, del más antiguo al más nuevo.
    pub elementos: Vec<Copia>,
}

/// Uno de ellos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copia {
    pub id: i64,
    /// Los que comparten sus bloques en el disco llevan el mismo número.
    pub familia: u64,
    /// Lo que ocupa él solo, sin contar lo que comparte.
    pub suyo: u64,
}

impl Iguales {
    /// Lo que se recuperaría dejando solo `queda`.
    #[must_use]
    pub fn se_recupera(&self, queda: i64) -> u64 {
        let familia_que_queda = self
            .elementos
            .iter()
            .find(|c| c.id == queda)
            .map(|c| c.familia);
        let mut familias: HashMap<u64, u64> = HashMap::new();
        for c in self.elementos.iter().filter(|c| c.id != queda) {
            let suma = familias.entry(c.familia).or_default();
            if Some(c.familia) == familia_que_queda {
                *suma += c.suyo;
            } else {
                // Se va la familia entera: sus bloques, una vez.
                *suma = self.tamano;
            }
        }
        familias.values().sum()
    }
}

/// Busca los repetidos de una lista. Solo lee los que miden lo mismo que otro, apunta su huella para no
/// repetirlo y se para si se le dice. Lo que está en iCloud sin bajar no se lee: habría que bajarlo.
pub fn buscar(
    store: &Store,
    elementos: &[Elemento],
    parar: &AtomicBool,
    avance: impl Fn(usize, usize),
) -> Vec<Iguales> {
    let mut por_tamano: HashMap<u64, Vec<&Elemento>> = HashMap::new();
    for e in elementos
        .iter()
        .filter(|e| !e.paquete && !e.en_nube && !e.falta && e.tamano >= MINIMO)
    {
        por_tamano.entry(e.tamano).or_default().push(e);
    }
    por_tamano.retain(|_, v| v.len() > 1);
    let total: usize = por_tamano.values().map(Vec::len).sum();
    let mut van = 0;
    let mut iguales = Vec::new();
    for (tamano, suyos) in por_tamano {
        let mut por_huella: HashMap<String, Vec<&Elemento>> = HashMap::new();
        for e in suyos {
            if parar.load(Ordering::Relaxed) {
                return Vec::new();
            }
            avance(van, total);
            van += 1;
            let huella = e.huella.clone().or_else(|| {
                let huella = sha256_archivo(&e.ruta).ok()?;
                // Si no se puede apuntar, se volverá a leer la próxima vez.
                let _ = store.guardar_huella(e, &huella);
                Some(huella)
            });
            if let Some(huella) = huella {
                por_huella.entry(huella).or_default().push(e);
            }
        }
        for mut mismos in por_huella.into_values().filter(|v| v.len() > 1) {
            mismos.sort_by_key(|e| (e.anadido, e.id));
            let elementos: Vec<Copia> = mismos
                .iter()
                .map(|e| {
                    let (familia, suyo) = bloques(&e.ruta).unwrap_or((e.inodo, e.tamano));
                    Copia {
                        id: e.id,
                        familia,
                        suyo,
                    }
                })
                .collect();
            iguales.push(Iguales { tamano, elementos });
        }
    }
    avance(total, total);
    // Primero, donde más se gana.
    iguales.sort_by_key(|i| {
        let queda = i.elementos.first().map_or(0, |c| c.id);
        (std::cmp::Reverse(i.se_recupera(queda)), queda)
    });
    iguales
}

/// Lo que ocupa de verdad un archivo, y con cuántos lo comparte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bloque {
    /// En qué disco está, por su número.
    pub disco: u64,
    /// Los que comparten sus bloques llevan el mismo número.
    pub familia: u64,
    /// Lo que ocupa él solo: lo que se recupera quitándolo a él y a nadie más.
    pub suyo: u64,
    /// Cuántos son en su familia, contándolo a él.
    pub parientes: u32,
    /// Lo que mide.
    pub mide: u64,
}

/// Lo que se recuperaría quitando todos esos. Lo que comparten entre ellos se cuenta una vez, y solo si no
/// queda fuera nadie más que lo use.
#[must_use]
pub fn se_recupera(bloques: &[Bloque]) -> u64 {
    let mut familias: HashMap<(u64, u64), Vec<&Bloque>> = HashMap::new();
    for b in bloques {
        familias.entry((b.disco, b.familia)).or_default().push(b);
    }
    let de = |suyos: Vec<&Bloque>| {
        let entera = suyos
            .iter()
            .all(|b| usize::try_from(b.parientes).is_ok_and(|n| n <= suyos.len()));
        // De uno solo ya lo dice APFS, también si comparte una parte con otro que se cambió después.
        if entera && suyos.len() > 1 {
            suyos.iter().map(|b| b.mide).max().unwrap_or(0)
        } else {
            suyos.iter().map(|b| b.suyo).sum()
        }
    };
    familias.into_values().map(de).sum()
}

/// Mira lo que ocupan un archivo o todos los de una carpeta.
#[must_use]
pub fn medir(ruta: &Path) -> Vec<Bloque> {
    let Ok(datos) = ruta.symlink_metadata() else {
        return Vec::new();
    };
    if datos.is_dir() {
        let dentro = std::fs::read_dir(ruta).into_iter().flatten().flatten();
        return dentro.flat_map(|e| medir(&e.path())).collect();
    }
    // Los huecos de un archivo no ocupan.
    let mide = datos.blocks() * 512;
    let solo = Bloque {
        disco: datos.dev(),
        familia: datos.ino(),
        suyo: mide,
        parientes: 1,
        mide,
    };
    let enlaces = datos.nlink();
    if enlaces > 1 {
        // Un enlace duro es el mismo archivo con otro nombre: quitar uno no libera nada.
        return vec![Bloque {
            suyo: 0,
            parientes: u32::try_from(enlaces).unwrap_or(u32::MAX),
            ..solo
        }];
    }
    let de_apfs = bloques_con_parientes(ruta);
    vec![de_apfs.map_or(solo, |(suyo, familia, parientes)| Bloque {
        disco: datos.dev(),
        familia,
        suyo,
        parientes: parientes.max(1),
        mide,
    })]
}

/// Con quién comparte sus bloques y cuánto ocupa solo él, según APFS. Nada en un disco que no lo dice.
fn bloques(ruta: &Path) -> Option<(u64, u64)> {
    let (suyo, familia, _) = bloques_con_parientes(ruta)?;
    Some((familia, suyo))
}

/// Lo que ocupa solo él, su familia y cuántos son en ella.
fn bloques_con_parientes(ruta: &Path) -> Option<(u64, u64, u32)> {
    #[repr(C)]
    struct Lista {
        cuantos: u16,
        reservado: u16,
        comunes: u32,
        volumen: u32,
        carpeta: u32,
        archivo: u32,
        mas: u32,
    }
    /// Van en el orden de sus números: lo privado (0x8), la familia (0x100) y cuántos son (0x1000).
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Default)]
    struct Respuesta {
        mide: u32,
        suyo: u64,
        familia: u64,
        parientes: u32,
    }
    const PRIVADO: u32 = 0x8;
    const FAMILIA: u32 = 0x100;
    const PARIENTES: u32 = 0x1000;
    /// `FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED`.
    const OPCIONES: u32 = 0x1 | 0x20;
    let nombre = CString::new(ruta.as_os_str().as_bytes()).ok()?;
    let mut lista = Lista {
        cuantos: 5,
        reservado: 0,
        comunes: 0,
        volumen: 0,
        carpeta: 0,
        archivo: 0,
        mas: PRIVADO | FAMILIA | PARIENTES,
    };
    let mut respuesta = Respuesta::default();
    // SAFETY: la cadena acaba en cero, la lista tiene la forma de `attrlist` y la respuesta mide lo que se
    // dice: su tamaño, dos enteros de 64 bits y uno de 32, que es lo que se pide.
    let fin = unsafe {
        libc::getattrlist(
            nombre.as_ptr(),
            (&raw mut lista).cast(),
            (&raw mut respuesta).cast(),
            size_of::<Respuesta>(),
            OPCIONES,
        )
    };
    let entera = usize::try_from({ respuesta.mide }).ok()? == size_of::<Respuesta>();
    (fin == 0 && entera && { respuesta.familia } != 0).then_some((
        respuesta.suyo,
        respuesta.familia,
        respuesta.parientes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con archivos de verdad: un clon no ocupa, y quitar los dos libera lo que mide uno.
    #[test]
    fn lo_que_comparten_se_cuenta_una_vez() {
        let base = std::env::temp_dir().join(format!("undaload-bloques-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let [a, b, c] = ["a", "b", "c"].map(|n| base.join(n));
        let bytes: Vec<u8> = (0..4_000_000_u32).map(|i| (i * 31 % 251) as u8).collect();
        std::fs::write(&a, &bytes).expect("a");
        // En APFS `std::fs::copy` clona.
        std::fs::copy(&a, &b).expect("b");
        std::fs::write(&c, &bytes).expect("c");
        // Con el disco ocupado, lo recién escrito tarda en tener su sitio.
        for escrito in [&a, &b, &c] {
            let archivo = std::fs::File::open(escrito).expect("abrir");
            archivo.sync_all().expect("al disco");
        }
        let de = |rutas: &[&Path]| {
            let todos: Vec<Bloque> = rutas.iter().flat_map(|r| medir(r)).collect();
            se_recupera(&todos)
        };
        let uno = de(&[&c]);
        assert!((4_000_000..4_200_000).contains(&uno), "{uno}");
        let entero = de(&[&a, &b]);
        assert!((4_000_000..4_200_000).contains(&entero), "{entero}");
        assert!(de(&[&a]) < 100_000, "lo comparte con su clon");
        assert_eq!(de(&[&base]), uno + entero, "la carpeta, con todo");
        let duro = base.join("d");
        std::fs::hard_link(&c, &duro).expect("enlace");
        assert_eq!(de(&[&c]), 0, "sigue con otro nombre");
        assert_eq!(de(&[&c, &duro]), uno);
        let _ = std::fs::remove_dir_all(&base);
    }
}

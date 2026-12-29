//! Lo que aún se está bajando, para no enseñarlo en la Biblioteca. Hacerlo no le pregunta nada al disco: dónde está de
//! verdad un archivo solo se mira cuando en la carpeta hay otro que se llama igual, y una vez.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization as _;

use super::de_verdad;

struct Suyo {
    /// Donde lo tiene su motor.
    ruta: PathBuf,
    /// La misma, sin enlaces y con las mayúsculas que tiene en el disco.
    de_verdad: OnceCell<PathBuf>,
}

pub(super) struct SinAcabar(HashMap<String, Vec<Suyo>>);

/// macOS no distingue mayúsculas ni cómo están escritas las tildes: el mismo archivo puede llamarse de otra forma en el
/// torrent y en el disco.
fn llano(nombre: &OsStr) -> String {
    let nombre = nombre.to_string_lossy();
    if nombre.is_ascii() {
        return nombre.to_ascii_lowercase();
    }
    nombre.nfd().flat_map(char::to_lowercase).collect()
}

impl SinAcabar {
    pub(super) fn de(rutas: impl Iterator<Item = PathBuf>) -> Self {
        #[cfg(test)]
        cuentas::suma(1, 0);
        let mut por_nombre: HashMap<String, Vec<Suyo>> = HashMap::new();
        for ruta in rutas {
            let Some(nombre) = ruta.file_name().map(llano) else {
                continue;
            };
            por_nombre.entry(nombre).or_default().push(Suyo {
                ruta,
                de_verdad: OnceCell::new(),
            });
        }
        Self(por_nombre)
    }

    /// ¿Es algo que se está bajando?
    pub(super) fn es(&self, ruta: &Path) -> bool {
        let suyos = ruta.file_name().and_then(|n| self.0.get(&llano(n)));
        suyos.is_some_and(|suyos| {
            suyos.iter().any(|s| s.ruta == ruta)
                || suyos.iter().any(|s| {
                    s.de_verdad.get_or_init(|| {
                        #[cfg(test)]
                        cuentas::suma(0, 1);
                        de_verdad(&s.ruta)
                    }) == ruta
                })
        })
    }
}

/// Las veces que se ha hecho la lista y las que se ha preguntado al disco, en este hilo.
#[cfg(test)]
pub(super) mod cuentas {
    use std::cell::Cell;

    thread_local! {
        static VAN: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    }

    pub(super) fn suma(listas: usize, preguntas: usize) {
        let (l, p) = VAN.get();
        VAN.set((l + listas, p + preguntas));
    }

    /// Lo que se ha hecho mientras tanto.
    pub(in crate::manager::biblioteca) fn durante<T>(
        hacer: impl FnOnce() -> T,
    ) -> (T, (usize, usize)) {
        VAN.set((0, 0));
        (hacer(), VAN.get())
    }
}

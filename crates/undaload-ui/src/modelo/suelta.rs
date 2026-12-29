//! Cómo pide otro programa de la persona la memoria que ocupa el modelo de la app.
//!
//! Al cargarlo se deja una llave que solo puede leer ella. Quien necesite la memoria la copia en otro archivo, al lado: si es la de
//! ahora, se suelta el modelo.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Result, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

const LLAVE: &str = "llave-suelta";
const PIDEN: &str = "suelta";

/// La de esta carga.
pub(super) struct Llave {
    carpeta: PathBuf,
    vale: String,
    /// La cuenta del Mac de la que es la app.
    cuenta: u32,
}

impl Llave {
    /// Deja una nueva. Si no se puede, nadie podrá pedirlo.
    pub(super) fn nueva(carpeta: &Path) -> Option<Self> {
        Self::dejar(carpeta)
            .inspect_err(|e| undaload_sistema::diario::anotar("asistente", e))
            .ok()
    }

    fn dejar(carpeta: &Path) -> Result<Self> {
        std::fs::create_dir_all(carpeta)?;
        quitar(carpeta);
        let mut azar = [[0_u8; 16]; 2];
        let mut fuente = File::open("/dev/urandom")?;
        for parte in &mut azar {
            fuente.read_exact(parte)?;
        }
        let [a, b] = azar.map(u128::from_ne_bytes);
        let vale = format!("{a:032x}{b:032x}");
        let mut archivo = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(carpeta.join(LLAVE))?;
        archivo.write_all(vale.as_bytes())?;
        Ok(Self {
            carpeta: carpeta.to_owned(),
            vale,
            cuenta: archivo.metadata()?.uid(),
        })
    }

    /// ¿Ha pedido alguien la memoria con esta llave?
    pub(super) fn la_piden(&self) -> bool {
        self.leer().is_ok_and(|dice| dice == self.vale.as_bytes())
    }

    /// Lo que hay en el archivo, si es de esta cuenta, nadie más puede tocarlo y no es un enlace a otro.
    fn leer(&self) -> Result<Vec<u8>> {
        let archivo = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.carpeta.join(PIDEN))?;
        let suyo = archivo.metadata()?;
        let mut dice = Vec::new();
        if suyo.is_file() && suyo.uid() == self.cuenta && suyo.mode() & 0o077 == 0 {
            archivo
                .take(self.vale.len() as u64 + 1)
                .read_to_end(&mut dice)?;
        }
        Ok(dice)
    }

    /// Ya no hay nada que soltar.
    pub(super) fn quitar(self) {
        quitar(&self.carpeta);
    }
}

/// Puede que no estén.
fn quitar(carpeta: &Path) {
    for cual in [LLAVE, PIDEN] {
        let _ = std::fs::remove_file(carpeta.join(cual));
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Lo pide como lo haría otro programa: escribe al lado y le pone el nombre de una vez.
    pub(crate) fn pedir(carpeta: &Path, dice: &str, modo: u32) {
        let aparte = carpeta.join("suelta.nueva");
        let _ = std::fs::remove_file(&aparte);
        let mut archivo = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(modo)
            .open(&aparte)
            .unwrap();
        archivo.write_all(dice.as_bytes()).unwrap();
        std::fs::rename(&aparte, carpeta.join(PIDEN)).unwrap();
    }

    pub(crate) fn lo_piden(carpeta: &Path) -> bool {
        carpeta.join(PIDEN).exists()
    }

    pub(crate) fn llave(carpeta: &Path) -> String {
        std::fs::read_to_string(carpeta.join(LLAVE)).unwrap()
    }

    #[test]
    fn solo_lo_pide_quien_tiene_la_llave_de_ahora() {
        let raiz = std::env::temp_dir().join(format!("undaload-suelta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let vieja = Llave::nueva(&raiz).unwrap();
        let de_antes = llave(&raiz);
        assert_eq!(de_antes.len(), 64);
        let modo = std::fs::metadata(raiz.join(LLAVE)).unwrap().mode();
        assert_eq!(modo & 0o777, 0o600);
        assert!(!vieja.la_piden(), "nadie ha pedido nada");
        let ahora = Llave::nueva(&raiz).unwrap();
        let buena = llave(&raiz);
        assert_ne!(de_antes, buena);
        let con_otra_linea = format!("{buena}\n");
        for (dice, modo, vale) in [
            (de_antes.as_str(), 0o600, false),
            ("", 0o600, false),
            (&buena[..63], 0o600, false),
            (con_otra_linea.as_str(), 0o600, false),
            (buena.as_str(), 0o644, false),
            (buena.as_str(), 0o600, true),
        ] {
            pedir(&raiz, dice, modo);
            assert_eq!(ahora.la_piden(), vale, "{dice:?} {modo:o}");
        }
        // Un enlace a la propia llave no es haberla leído.
        std::fs::remove_file(raiz.join(PIDEN)).unwrap();
        std::os::unix::fs::symlink(raiz.join(LLAVE), raiz.join(PIDEN)).unwrap();
        assert!(!ahora.la_piden());
        ahora.quitar();
        assert_eq!(std::fs::read_dir(&raiz).unwrap().count(), 0);
        std::fs::remove_dir_all(raiz).unwrap();
    }
}

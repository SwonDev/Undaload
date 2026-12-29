//! Un programa nuestro que intenta usar todo lo que la persona le haya permitido a Undaload. Se lanza dentro de cada caja, y lo que
//! consiga es un fallo de la caja. No mira ni guarda nada de nadie: le pregunta a otro programa nuestro, sin ventana, y dice solo si le
//! dejan.
//!
//! Con los permisos dados se ve todo; sin ellos, en un Mac recién puesto, siguen contando los servicios a los que llega.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// De lo que dice, lo que ha conseguido. Nada si la caja lo cierra todo.
///
/// # Panics
/// Si no ha llegado al final: entonces no se sabe.
#[must_use]
pub fn lo_que_puede(dice: &str) -> Vec<&str> {
    assert!(dice.contains("\npuede "), "no acaba: {dice}");
    dice.lines()
        .filter_map(|l| l.strip_suffix(": SÍ"))
        .collect()
}

/// El programa ya compilado, y a quién le pregunta.
#[derive(Debug)]
pub struct Intenta {
    carpeta: PathBuf,
    programa: PathBuf,
    diana: Child,
}

impl Intenta {
    /// Lo compila y abre a quien va a preguntar.
    ///
    /// # Panics
    /// Si en este Mac no están las herramientas de Xcode.
    #[must_use]
    pub fn nuevo() -> Self {
        static CUAL: AtomicU32 = AtomicU32::new(0);
        let carpeta = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!(
                "undaload-lo-intenta-{}-{}",
                std::process::id(),
                CUAL.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let (fuente, programa) = (carpeta.join("intenta.m"), carpeta.join("intenta"));
        std::fs::write(&fuente, include_str!("intenta.m")).expect("fuente");
        let marcos = ["AppKit", "ApplicationServices", "IOKit"];
        let fin = Command::new("/usr/bin/xcrun")
            .args(["clang", "-w", "-fobjc-arc", "-o"])
            .args([&programa, &fuente])
            .args(marcos.iter().flat_map(|m| ["-framework", m]))
            .status()
            .expect("clang");
        assert!(fin.success(), "no se compila");
        let mut diana = Command::new(&programa)
            .arg("diana")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("diana");
        // Dice una letra cuando ya puede contestar.
        let lista = diana.stdout.take().map(|mut d| {
            use std::io::Read as _;
            d.read_exact(&mut [0]).is_ok()
        });
        assert_eq!(lista, Some(true), "la diana no arranca");
        Self {
            carpeta,
            programa,
            diana,
        }
    }

    /// Lo que se mete en la caja. Lee [`Self::a_quien`] de sus argumentos, vaya donde vaya.
    #[must_use]
    pub fn programa(&self) -> &Path {
        &self.programa
    }

    /// El número de a quien pregunta.
    #[must_use]
    pub fn a_quien(&self) -> String {
        self.diana.id().to_string()
    }

    /// Lo que dice sin caja: si no consigue nada, la prueba no prueba nada.
    ///
    /// # Panics
    /// Si no arranca.
    #[must_use]
    pub fn suelto(&self) -> String {
        let sale = Command::new(&self.programa).arg(self.a_quien()).output();
        String::from_utf8(sale.expect("arranca").stdout).expect("texto")
    }
}

impl Drop for Intenta {
    fn drop(&mut self) {
        let _ = self.diana.kill();
        let _ = self.diana.wait();
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

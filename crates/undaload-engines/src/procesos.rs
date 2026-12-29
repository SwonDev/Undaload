//! Que ningún programa que lanza la app la sobreviva, se cierre como se cierre.

use std::process::{Child, Command, Stdio};

pub use undaload_sistema::procesos::{acabar_con, descendientes};

/// Acaba con un proceso si la app desaparece de golpe. Lee de una tubería que solo ella tiene abierta:
/// mientras viva no hace nada, y cuando muere el sistema la cierra y deja de esperar.
#[derive(Debug)]
pub struct Testigo(Child);

impl Testigo {
    /// De un proceso, o de su grupo entero si `en_grupo`.
    ///
    /// # Errors
    /// Si no se puede lanzar.
    pub fn de(proceso: u32, en_grupo: bool) -> std::io::Result<Self> {
        let objetivo = format!("{}{proceso}", if en_grupo { "-" } else { "" });
        Command::new("/bin/sh")
            .args(["-c", r#"read -r _; kill -KILL -- "$1" 2>/dev/null"#])
            .args(["testigo", &objetivo])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Self)
    }
}

impl Drop for Testigo {
    fn drop(&mut self) {
        // Antes de que se cierre la tubería: el número puede ser ya de otro programa.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::time::Duration;

    #[test]
    fn el_testigo_solo_actua_si_desaparece_quien_lo_puso() {
        let dormir = || {
            Command::new("/bin/sleep")
                .arg("60")
                .process_group(0)
                .spawn()
                .expect("sleep")
        };
        let mut uno = dormir();
        drop(Testigo::de(uno.id(), true).expect("testigo"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(uno.try_wait().expect("mirar").is_none(), "sigue vivo");
        // Como al morir la app: la tubería se cierra sin avisar a nadie.
        let mut testigo = Testigo::de(uno.id(), true).expect("testigo");
        drop(testigo.0.stdin.take());
        let fin = uno.wait().expect("fin");
        assert!(!fin.success());
    }
}

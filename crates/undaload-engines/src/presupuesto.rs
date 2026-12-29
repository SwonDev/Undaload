//! Cuánto disco se puede ocupar a la vez abriendo comprimidos. Cada uno tiene su tope, pero varios a la vez
//! llenarían el disco igual: todos piden sitio aquí antes de escribir, y nadie cuenta con el de otro.

use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Lo que puede haber abierto a la vez en toda la app. Lo justo para el mayor de los que se abren.
pub(crate) const TECHO: u64 = 128 * 1024 * 1024 * 1024;
/// Lo que se espera a que otros acaben antes de darse por vencido.
pub(crate) const ESPERA: Duration = Duration::from_secs(10 * 60);
/// Cabría solo, pero no con lo que se está abriendo ahora.
pub(crate) const OCUPADO: &str =
    "Se están abriendo otros comprimidos a la vez y no queda sitio: prueba en un rato";

/// El de toda la app.
pub(crate) static DE_LA_APP: Presupuesto = Presupuesto::nuevo(TECHO);

#[derive(Debug)]
pub(crate) struct Presupuesto {
    techo: u64,
    cuenta: Mutex<Cuenta>,
    suelta: Condvar,
}

#[derive(Debug)]
struct Cuenta {
    ultimo: u64,
    apuntes: Vec<Apunte>,
}

#[derive(Debug)]
struct Apunte {
    id: u64,
    disco: u64,
    /// Lo que ocupa o va a ocupar.
    bytes: u64,
    /// La parte que aún no está escrita: el espacio libre del disco todavía no la descuenta.
    pendiente: u64,
}

impl Cuenta {
    /// ¿Caben `bytes` en total y `nuevos` más de los que ya hay en `disco`, sin contar el apunte `yo`?
    fn cabe(
        &self,
        techo: u64,
        yo: u64,
        bytes: u64,
        nuevos: u64,
        sitio: Sitio,
    ) -> Result<(), String> {
        if bytes > techo {
            return Err(format!("límite de bytes extraídos superado ({techo})"));
        }
        let exigido = nuevos.saturating_add(sitio.margen);
        if exigido > sitio.libre {
            return Err(format!(
                "espacio insuficiente en disco para extraer ({nuevos} bytes necesarios, {} libres)",
                sitio.libre
            ));
        }
        let otros = || self.apuntes.iter().filter(|a| a.id != yo);
        let abierto = otros().fold(bytes, |suma, a| suma.saturating_add(a.bytes));
        let prometido = otros()
            .filter(|a| a.disco == sitio.disco)
            .fold(exigido, |suma, a| suma.saturating_add(a.pendiente));
        if abierto > techo || prometido > sitio.libre {
            return Err(OCUPADO.to_owned());
        }
        Ok(())
    }
}

/// El disco en el que se va a escribir.
#[derive(Clone, Copy, Debug)]
struct Sitio {
    disco: u64,
    libre: u64,
    margen: u64,
}

impl Sitio {
    fn de(carpeta: &Path, margen: u64) -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt as _;
        let disco = std::fs::metadata(carpeta).map_err(|e| crate::fallos::causa(&e))?;
        let libre = crate::salud::espacio_libre_bytes(carpeta)
            .ok_or("no se sabe cuánto espacio queda en el disco")?;
        Ok(Self {
            disco: disco.dev(),
            libre,
            margen,
        })
    }
}

impl Presupuesto {
    pub(crate) const fn nuevo(techo: u64) -> Self {
        Self {
            techo,
            cuenta: Mutex::new(Cuenta {
                ultimo: 0,
                apuntes: Vec::new(),
            }),
            suelta: Condvar::new(),
        }
    }

    fn cuenta(&self) -> MutexGuard<'_, Cuenta> {
        self.cuenta.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Aparta `bytes` en el disco de `carpeta`, que después tiene que seguir con `margen` libres.
    ///
    /// # Errors
    /// Si no caben: [`OCUPADO`], cuando es por lo que otros tienen abierto.
    pub(crate) fn reservar(
        &'static self,
        carpeta: &Path,
        bytes: u64,
        margen: u64,
    ) -> Result<Reserva, String> {
        let mut cuenta = self.cuenta();
        let sitio = Sitio::de(carpeta, margen)?;
        let id = cuenta.ultimo + 1;
        cuenta.cabe(self.techo, id, bytes, bytes, sitio)?;
        cuenta.ultimo = id;
        cuenta.apuntes.push(Apunte {
            id,
            disco: sitio.disco,
            bytes,
            pendiente: bytes,
        });
        Ok(Reserva {
            de: self,
            id,
            margen,
        })
    }

    /// Hace `abrir`, y otra vez cada vez que alguien acaba si lo único que falta es sitio, hasta `plazo`.
    /// Quien llama no puede tener nada reservado: dos esperándose no acabarían nunca.
    pub(crate) fn por_turno<T>(
        &self,
        plazo: Duration,
        mut abrir: impl FnMut() -> crate::Result<T>,
    ) -> crate::Result<T> {
        let hasta = Instant::now() + plazo;
        loop {
            let fin = abrir();
            let queda = hasta.saturating_duration_since(Instant::now());
            let ocupado = fin.as_ref().is_err_and(|e| e.to_string() == OCUPADO);
            if !ocupado || queda.is_zero() {
                return fin;
            }
            // Puede haberse soltado justo antes de ponerse a esperar: se prueba igual cada poco.
            drop(
                self.suelta
                    .wait_timeout(self.cuenta(), queda.min(Duration::from_secs(5))),
            );
        }
    }
}

/// Un sitio apartado. Se suelta sola: al borrar lo que se sacó, o al quedar ya como un archivo más.
#[derive(Debug)]
pub(crate) struct Reserva {
    de: &'static Presupuesto,
    id: u64,
    margen: u64,
}

impl Reserva {
    /// Ya hay `escritos` en `carpeta`. Si son más de los que se dijo, se aparta también lo que falta.
    ///
    /// # Errors
    /// Como [`Presupuesto::reservar`].
    pub(crate) fn cubrir(&self, carpeta: &Path, escritos: u64) -> Result<(), String> {
        let mut cuenta = self.de.cuenta();
        let reservados = cuenta
            .apuntes
            .iter()
            .find(|a| a.id == self.id)
            .map_or(0, |a| a.bytes);
        if escritos > reservados {
            // Lo de más ya está en el disco: solo falta que quede el margen.
            let sitio = Sitio::de(carpeta, self.margen)?;
            cuenta.cabe(self.de.techo, self.id, escritos, 0, sitio)?;
        }
        if let Some(mio) = cuenta.apuntes.iter_mut().find(|a| a.id == self.id) {
            mio.bytes = reservados.max(escritos);
            mio.pendiente = mio.bytes - escritos;
        }
        Ok(())
    }

    /// No se va a escribir más.
    pub(crate) fn escrita(&self) {
        let mut cuenta = self.de.cuenta();
        if let Some(mio) = cuenta.apuntes.iter_mut().find(|a| a.id == self.id) {
            mio.bytes -= mio.pendiente;
            mio.pendiente = 0;
        }
    }
}

impl Drop for Reserva {
    fn drop(&mut self) {
        let mut cuenta = self.de.cuenta();
        cuenta.apuntes.retain(|a| a.id != self.id);
        self.de.suelta.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRE: Sitio = Sitio {
        disco: 1,
        libre: 1_000,
        margen: 100,
    };

    fn con(apuntes: &[(u64, u64, u64)]) -> Cuenta {
        Cuenta {
            ultimo: 9,
            apuntes: apuntes
                .iter()
                .enumerate()
                .map(|(i, (disco, bytes, pendiente))| Apunte {
                    id: i as u64,
                    disco: *disco,
                    bytes: *bytes,
                    pendiente: *pendiente,
                })
                .collect(),
        }
    }

    #[test]
    fn lo_prometido_a_otros_no_cuenta_como_libre() {
        let pedir = |c: &Cuenta, bytes| c.cabe(2_000, 9, bytes, bytes, LIBRE);
        assert!(pedir(&con(&[]), 900).is_ok());
        assert!(pedir(&con(&[]), 901).unwrap_err().contains("espacio"));
        // El libre aún no descuenta lo que otro va a escribir, y sí lo que ya ha escrito.
        assert_eq!(pedir(&con(&[(1, 500, 500)]), 500).unwrap_err(), OCUPADO);
        assert!(pedir(&con(&[(1, 500, 0)]), 500).is_ok());
        assert!(pedir(&con(&[(2, 500, 500)]), 500).is_ok(), "es otro disco");
    }

    #[test]
    fn el_techo_es_de_todos_juntos() {
        let pedir = |c: &Cuenta, bytes| c.cabe(700, 9, bytes, bytes, LIBRE);
        assert!(pedir(&con(&[]), 700).is_ok());
        assert!(pedir(&con(&[]), 701).unwrap_err().contains("límite"));
        assert_eq!(pedir(&con(&[(2, 400, 0)]), 301).unwrap_err(), OCUPADO);
        assert!(pedir(&con(&[(2, 400, 0)]), 300).is_ok());
    }

    #[test]
    fn quien_no_cabe_espera_a_que_otro_suelte() {
        static P: Presupuesto = Presupuesto::nuevo(1_000);
        let aqui = std::env::temp_dir();
        let primera = P.reservar(&aqui, 800, 0).expect("cabe");
        assert_eq!(P.reservar(&aqui, 300, 0).unwrap_err(), OCUPADO);
        // Escribe menos de lo que dijo: lo que sobra es de los demás.
        primera.cubrir(&aqui, 600).expect("menos");
        primera.escrita();
        let segunda = P.reservar(&aqui, 300, 0).expect("ahora sí");
        // Y si escribe más, lo pide.
        assert!(segunda.cubrir(&aqui, 400).is_ok());
        assert_eq!(segunda.cubrir(&aqui, 401).unwrap_err(), OCUPADO);

        let espera = std::thread::spawn(|| {
            P.por_turno(ESPERA, || Ok(P.reservar(&std::env::temp_dir(), 900, 0)?))
                .is_ok()
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!espera.is_finished());
        drop(primera);
        drop(segunda);
        assert!(espera.join().expect("hilo"));
        let nada = P.por_turno(Duration::ZERO, || {
            let _una = P.reservar(&aqui, 900, 0)?;
            Ok(P.reservar(&aqui, 900, 0)?)
        });
        assert_eq!(nada.expect_err("no cabe").to_string(), OCUPADO);
    }
}

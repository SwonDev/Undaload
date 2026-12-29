//! Lo que ha gastado este proceso, según macOS, para los bancos de medida.

use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Uso {
    /// Millones de instrucciones: no dependen de lo ocupado que esté el Mac.
    pub(crate) minstr: f64,
    pub(crate) mciclos: f64,
    pub(crate) despertares: f64,
    /// Megas de memoria, como los cuenta el Monitor de Actividad.
    pub(crate) memoria: f64,
}

impl Uso {
    pub(crate) fn ahora() -> Self {
        // SAFETY: la llamada solo escribe en una estructura propia, a cero y del tipo que pide.
        let uso = unsafe {
            let mut uso: libc::rusage_info_v4 = std::mem::zeroed();
            let donde = (&raw mut uso).cast();
            let leido = libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, donde);
            assert_eq!(leido, 0, "proc_pid_rusage");
            uso
        };
        Self {
            minstr: uso.ri_instructions as f64 / 1e6,
            mciclos: uso.ri_cycles as f64 / 1e6,
            despertares: uso.ri_interrupt_wkups as f64,
            memoria: uso.ri_phys_footprint as f64 / 1e6,
        }
    }

    /// Lo gastado desde `antes`, por segundo.
    pub(crate) fn desde(&self, antes: &Self, rato: Duration) -> Self {
        let cada = |ahora: f64, antes: f64| (ahora - antes) / rato.as_secs_f64();
        Self {
            minstr: cada(self.minstr, antes.minstr),
            mciclos: cada(self.mciclos, antes.mciclos),
            despertares: cada(self.despertares, antes.despertares),
            memoria: self.memoria,
        }
    }
}

impl fmt::Display for Uso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.1} Minstr/s, {:.1} Mciclos/s, {:.1} despertares/s, {:.0} MB",
            self.minstr, self.mciclos, self.despertares, self.memoria
        )
    }
}

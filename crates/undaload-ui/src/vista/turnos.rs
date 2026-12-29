//! Búferes pequeños que se turnan.
//!
//! Rune escribe derecho en un búfer que no usa nadie. Si lo usa el fotograma que se está pintando, o uno que la tarjeta aún
//! no ha acabado, tiene que copiarlo aparte, y con la primera copia Metal reserva unos 50 MB que ya no devuelve. Por eso cada
//! cosa que se pinta lleva el suyo, y uno no se vuelve a usar hasta que su fotograma ha acabado seguro.

use rune::wgpu;

/// Fotogramas que descansa cada uno. La ventana tiene tres a la vez como mucho.
const DESCANSO: u64 = 4;
/// Los que llevan tantos sin hacer falta sobran.
const SOBRA: u64 = 120;

/// Los que hacen el mismo papel, y en qué fotograma se usó cada uno.
pub(super) struct Turnos<T>(Vec<(u64, T)>);

impl<T> Default for Turnos<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Turnos<T> {
    /// Uno que ya se puede escribir en el fotograma `ahora`. Si no queda ninguno libre, se hace otro.
    pub(super) fn tomar(&mut self, ahora: u64, nuevo: impl FnOnce() -> T) -> &T {
        self.0.retain(|(usado, _)| usado + SOBRA > ahora);
        let libre = self
            .0
            .iter()
            .position(|(usado, _)| usado + DESCANSO <= ahora);
        let cual = libre.unwrap_or_else(|| {
            self.0.push((ahora, nuevo()));
            self.0.len() - 1
        });
        let (usado, suyo) = &mut self.0[cual];
        *usado = ahora;
        suyo
    }
}

/// Escribe un bloque entero en uno de los que se turnan.
pub(super) fn escribir(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    donde: &wgpu::Buffer,
    bytes: &[u8],
) {
    #[cfg(test)]
    let antes = wgpu::metal_device_blit_encoders_created(device);
    #[cfg(not(test))]
    let _ = device;
    queue.write_buffer(donde, 0, bytes);
    #[cfg(test)]
    pruebas::COPIADAS
        .set(pruebas::COPIADAS.get() + wgpu::metal_device_blit_encoders_created(device) - antes);
}

#[cfg(test)]
pub(super) mod pruebas {
    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// Escrituras de este hilo que la tarjeta ha tenido que copiar.
        pub(in crate::vista) static COPIADAS: Cell<u64> = const { Cell::new(0) };
    }

    #[test]
    fn ninguno_se_repite_antes_de_descansar_ni_se_acumulan() {
        let mut turnos = Turnos::default();
        let mut hechos = 0;
        let mut usado = std::collections::HashMap::new();
        for ahora in 1..400_u64 {
            // Dos por fotograma, y una racha de cinco.
            let cuantos = if ahora == 200 { 5 } else { 2 };
            for _ in 0..cuantos {
                let cual = *turnos.tomar(ahora, || {
                    hechos += 1;
                    hechos
                });
                let antes = usado.insert(cual, ahora);
                assert!(
                    antes.is_none_or(|a| a + DESCANSO <= ahora),
                    "{cual} en {ahora}"
                );
            }
        }
        assert!(hechos <= 11, "{hechos}");
        assert_eq!(turnos.0.len(), 8, "los de la racha se sueltan");
    }
}

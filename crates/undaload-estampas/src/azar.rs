//! Números que parecen al azar y son siempre los mismos para la misma obra.

#[derive(Clone, Debug)]
pub(crate) struct Azar(u64);

impl Azar {
    pub(crate) fn nuevo(semilla: u64) -> Self {
        Self(semilla)
    }

    fn siguiente(&mut self) -> u64 {
        // SplitMix64: reparte bien aunque las semillas se parezcan.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Entre `de` y `a`.
    pub(crate) fn entre(&mut self, de: f32, a: f32) -> f32 {
        de + (a - de) * (self.siguiente() >> 40) as f32 / (1u32 << 24) as f32
    }

    pub(crate) fn uno_de<T: Copy>(&mut self, cuales: &[T]) -> T {
        cuales[(self.siguiente() % cuales.len() as u64) as usize]
    }

    /// Sale una de cada `n` veces.
    pub(crate) fn toca(&mut self, n: u64) -> bool {
        self.siguiente().is_multiple_of(n)
    }
}

/// Un número propio de cada texto.
pub fn semilla(de: &str) -> u64 {
    // FNV-1a: no hace falta más que repartir bien.
    de.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

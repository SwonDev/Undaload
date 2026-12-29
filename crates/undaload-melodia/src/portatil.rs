//! Lo que comparten la Game Boy Advance y la DS: las rutinas del sistema que copian y abren trozos de memoria.

use crate::arm::Memoria;

/// Copia, o repite siempre el primero.
pub fn copiar(p: &mut impl Memoria, de: u32, a: u32, n: u32, largo: bool, repite: bool) {
    let ancho = if largo { 4 } else { 2 };
    for i in 0..n {
        let (de, a) = (
            de.wrapping_add(if repite { 0 } else { i * ancho }),
            a.wrapping_add(i * ancho),
        );
        if largo {
            let v = p.leer32(de & !3);
            p.poner32(a & !3, v);
        } else {
            let v = p.leer16(de & !1);
            p.poner16(a & !1, v);
        }
    }
}

/// Los trozos comprimidos que abre el sistema. Lo que ocupan abiertos lo dicen ellos, con un tope.
pub trait Trozos: Memoria {
    /// Lo que ocupa abierto. Más que la memoria no puede ser.
    fn mide(&mut self, a: u32) -> usize {
        (self.leer32(a & !3) >> 8).min(0x4_0000) as usize
    }

    fn sin_repetir(&mut self, a: u32) -> Vec<u8> {
        let n = self.mide(a);
        let mut va = a.wrapping_add(4);
        let mut sale = Vec::with_capacity(n);
        let mut sigue = |p: &mut Self| {
            va = va.wrapping_add(1);
            p.leer8(va.wrapping_sub(1))
        };
        while sale.len() < n {
            let marcas = sigue(self);
            for i in (0..8).rev() {
                if sale.len() >= n {
                    break;
                }
                if marcas >> i & 1 == 0 {
                    sale.push(sigue(self));
                    continue;
                }
                let (x, y) = (sigue(self), sigue(self));
                let lejos = usize::from(x & 15) << 8 | usize::from(y);
                for _ in 0..(x >> 4) + 3 {
                    let v = sale.len().checked_sub(lejos + 1).map_or(0, |i| sale[i]);
                    sale.push(v);
                }
            }
        }
        sale.truncate(n);
        sale
    }

    fn sin_contar(&mut self, a: u32) -> Vec<u8> {
        let n = self.mide(a);
        let mut va = a.wrapping_add(4);
        let mut sale = Vec::with_capacity(n);
        while sale.len() < n {
            let marca = self.leer8(va);
            let cuantos = usize::from(marca & 0x7F) + if marca & 0x80 != 0 { 3 } else { 1 };
            va = va.wrapping_add(1);
            for i in 0..cuantos {
                sale.push(self.leer8(va));
                if marca & 0x80 == 0 || i + 1 == cuantos {
                    va = va.wrapping_add(1);
                }
            }
        }
        sale.truncate(n);
        sale
    }

    /// Cada dato es lo que cambia desde el anterior.
    fn sumando(&mut self, a: u32, de_dos: bool) -> Vec<u8> {
        let n = self.mide(a);
        let mut antes = 0_u16;
        let mut sale = Vec::with_capacity(n + 1);
        while sale.len() < n {
            let va = a.wrapping_add(4 + sale.len() as u32);
            if de_dos {
                antes = antes.wrapping_add(self.leer16(va & !1));
                sale.extend(antes.to_le_bytes());
            } else {
                antes = antes.wrapping_add(self.leer8(va).into()) & 0xFF;
                sale.push(antes as u8);
            }
        }
        sale
    }

    fn de_huffman(&mut self, a: u32) -> Vec<u8> {
        let n = self.mide(a);
        let bits = u32::from(self.leer8(a) & 15);
        let raiz = a.wrapping_add(5);
        let mut va = a
            .wrapping_add(4)
            .wrapping_add((u32::from(self.leer8(a.wrapping_add(4))) + 1) * 2);
        let mut sale = Vec::with_capacity(n);
        if !matches!(bits, 4 | 8) {
            return sale;
        }
        let (mut nudo, mut medio) = (raiz, None);
        // Cada palabra da al menos un paso por el árbol: con esto llega de sobra.
        for _ in 0..n * 2 + 8 {
            let palabra = self.leer32(va & !3);
            va = va.wrapping_add(4);
            for i in (0..32).rev() {
                let v = self.leer8(nudo);
                let lado = palabra >> i & 1;
                nudo = (nudo & !1).wrapping_add(u32::from(v & 63) * 2 + 2 + lado);
                if v >> (7 - lado) & 1 == 0 {
                    continue;
                }
                let dato = self.leer8(nudo);
                nudo = raiz;
                match (bits, medio.take()) {
                    (8, _) => sale.push(dato),
                    (_, None) => medio = Some(dato & 15),
                    (_, Some(m)) => sale.push(m | dato << 4),
                }
                if sale.len() >= n {
                    return sale;
                }
            }
        }
        sale
    }
}

impl<M: Memoria> Trozos for M {}

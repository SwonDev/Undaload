//! Música de Sega Saturn: el programa del procesador de sonido de la consola, con su memoria.

use crate::bytes::le32;
use crate::m68::{M68, Memoria};
use crate::scsp::{MEMORIA, Scsp};
use crate::{Falla, Maquina, Res};

/// Vueltas del procesador por cada muestra.
const POR_MUESTRA: i32 = 256;

struct Placa(Scsp);

impl Memoria for Placa {
    fn leer8(&mut self, a: u32) -> u8 {
        let v = self.leer16(a & !1).to_be_bytes();
        v[(a & 1) as usize]
    }

    fn leer16(&mut self, a: u32) -> u16 {
        let a = a & 0xFF_FFFE;
        match a {
            0..0x10_0000 => {
                let i = a as usize & (MEMORIA - 2);
                u16::from_be_bytes([self.0.ram[i], self.0.ram[i + 1]])
            }
            0x10_0000..0x10_1000 => self.0.leer(a),
            _ => 0,
        }
    }

    fn poner8(&mut self, a: u32, v: u8) {
        let a = a & 0xFF_FFFF;
        if a < 0x10_0000 {
            self.0.ram[a as usize & (MEMORIA - 1)] = v;
            return;
        }
        let mut antes = self.leer16(a & !1).to_be_bytes();
        antes[(a & 1) as usize] = v;
        self.poner16(a & !1, u16::from_be_bytes(antes));
    }

    fn poner16(&mut self, a: u32, v: u16) {
        let a = a & 0xFF_FFFE;
        match a {
            0..0x10_0000 => {
                let i = a as usize & (MEMORIA - 2);
                self.0.ram[i..i + 2].copy_from_slice(&v.to_be_bytes());
            }
            0x10_0000..0x10_1000 => self.0.escribir(a, v),
            _ => {}
        }
    }
}

struct Saturn {
    cpu: M68,
    placa: Placa,
    debe: i32,
}

/// Cada capa dice dónde va, y encima de las de antes.
pub fn maquina(capas: &[Vec<u8>]) -> Res<Box<dyn Maquina>> {
    let mut placa = Placa(Scsp::nuevo());
    for c in capas {
        let desde = le32(c, 0)? as usize & (MEMORIA - 1);
        let suyo = &c[4..];
        let n = suyo.len().min(MEMORIA - desde);
        placa.0.ram[desde..desde + n].copy_from_slice(&suyo[..n]);
    }
    let mut cpu = M68::nuevo();
    let mut largo = |a| u32::from(placa.leer16(a)) << 16 | u32::from(placa.leer16(a + 2));
    (cpu.a[7], cpu.pc) = (largo(0), largo(4));
    if cpu.pc == 0 {
        return Err(Falla::Danado);
    }
    Ok(Box::new(Saturn {
        cpu,
        placa,
        debe: 0,
    }))
}

impl Maquina for Saturn {
    fn ritmo(&self) -> u32 {
        44_100
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            self.debe += POR_MUESTRA;
            while self.debe > 0 {
                let nivel = self.placa.0.aviso();
                if nivel > 0 {
                    self.cpu
                        .aviso(&mut self.placa, nivel, 24 + u32::from(nivel));
                }
                self.debe -= if self.cpu.parado {
                    self.debe
                } else {
                    self.cpu.paso(&mut self.placa) as i32
                };
            }
            *s = self.placa.0.paso();
        }
    }
}

//! Un programa de Windows que solo sale con un número. Con él se sabe si el motor funciona, encerrado y sin pantalla,
//! antes de darle un juego. Se escribe aquí, byte a byte: no hay ningún ejecutable ajeno que guardar.

/// Con qué sale.
pub const SALE: u8 = 77;

/// Dónde empieza su única sección cuando está cargado.
const SECCION: u32 = 0x1000;

/// El archivo entero: un PE de 64 bits que llama a `ExitProcess`.
#[must_use]
pub fn programa() -> Vec<u8> {
    let mut codigo = vec![0x48, 0x83, 0xec, 0x28, 0xb9, SALE, 0, 0, 0, 0xff, 0x15];
    // La llamada se mide desde la instrucción siguiente.
    let siguiente = SECCION + codigo.len() as u32 + 4;
    codigo.extend((SECCION + 0x90 - siguiente).to_le_bytes());
    // De ahí no se vuelve: si se volviera, se para.
    codigo.push(0xcc);

    let mut seccion = vec![0; 0x200];
    let mut poner =
        |donde: usize, que: &[u8]| seccion[donde..donde + que.len()].copy_from_slice(que);
    poner(0, &codigo);
    // De KERNEL32.dll se pide una función: su directorio, las dos tablas y los nombres.
    let directorio = [SECCION + 0x80, 0, 0, SECCION + 0xb0, SECCION + 0x90];
    for (i, n) in directorio.into_iter().enumerate() {
        poner(0x40 + 4 * i, &n.to_le_bytes());
    }
    for tabla in [0x80, 0x90] {
        poner(tabla, &u64::from(SECCION + 0xa0).to_le_bytes());
    }
    poner(0xa2, b"ExitProcess");
    poner(0xb0, b"KERNEL32.dll");

    let mut b = vec![0; 0x80];
    b[..2].copy_from_slice(b"MZ");
    b[60] = 0x80;
    b.extend(b"PE\0\0");
    let dos = |b: &mut Vec<u8>, lista: &[u16]| b.extend(lista.iter().flat_map(|n| n.to_le_bytes()));
    let cuatro =
        |b: &mut Vec<u8>, lista: &[u32]| b.extend(lista.iter().flat_map(|n| n.to_le_bytes()));
    let ocho =
        |b: &mut Vec<u8>, lista: &[u64]| b.extend(lista.iter().flat_map(|n| n.to_le_bytes()));
    dos(&mut b, &[0x8664, 1]);
    cuatro(&mut b, &[0, 0, 0]);
    dos(&mut b, &[240, 0x22]);
    // La cabecera opcional: de 64 bits, dónde empieza y cómo se carga.
    dos(&mut b, &[0x20b, 14]);
    cuatro(&mut b, &[0x200, 0, 0, SECCION, SECCION]);
    ocho(&mut b, &[0x1_4000_0000]);
    cuatro(&mut b, &[SECCION, 0x200]);
    dos(&mut b, &[6, 0, 0, 0, 6, 0]);
    cuatro(&mut b, &[0, 0x2000, 0x200, 0]);
    // De consola: no puede sacar ninguna ventana.
    dos(&mut b, &[3, 0x8100]);
    ocho(&mut b, &[0x10_0000, 0x1000, 0x10_0000, 0x1000]);
    cuatro(&mut b, &[0, 16]);
    for i in 0..16 {
        cuatro(
            &mut b,
            &match i {
                1 => [SECCION + 0x40, 0x28],
                12 => [SECCION + 0x90, 0x10],
                _ => [0, 0],
            },
        );
    }
    b.extend(b".text\0\0\0");
    cuatro(&mut b, &[0x200, SECCION, 0x200, 0x200, 0, 0]);
    dos(&mut b, &[0, 0]);
    cuatro(&mut b, &[0xe000_0020]);
    b.resize(0x200, 0);
    b.extend(seccion);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::pe::{Clase, Ejecutable, Procesador, leer};

    /// Es el mismo, byte a byte, que se ha visto salir con 77 con Mast 1.0.0.
    #[test]
    fn es_el_que_se_probo() {
        let b = programa();
        assert_eq!(
            crate::hash::sha256_bytes(&b),
            "2a2d41a6846c31c6031d4eeee15419fce4cbadc8cf35d190df4710e2cebc9025"
        );
        let r = std::env::temp_dir().join(format!("undaload-minimo-{}.exe", std::process::id()));
        std::fs::write(&r, b).expect("escribir");
        assert!(matches!(
            leer(&r),
            Some(Ejecutable::Pe(c)) if c.clase == Clase::Consola && c.procesador == Procesador::X64
        ));
        let _ = std::fs::remove_file(r);
    }
}

//! A qué programa lleva un acceso directo de Windows. Lo escribe el instalador: es la manera de saber cuál es el juego.

use std::path::Path;

/// Lo más que mide uno; los hay con el icono dentro.
const TOPE: u64 = 1 << 20;

/// La ruta de Windows a la que lleva, como «C:\Program Files\Juego\juego.exe».
pub(super) fn destino(ruta: &Path) -> Option<String> {
    if ruta.metadata().ok()?.len() > TOPE {
        return None;
    }
    leer(&std::fs::read(ruta).ok()?)
}

fn numero(b: &[u8], en: usize) -> Option<usize> {
    let cuatro = b.get(en..en.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(cuatro.try_into().ok()?)).ok()
}

fn leer(b: &[u8]) -> Option<String> {
    const LISTA: usize = 1;
    const SITIO: usize = 2;
    if numero(b, 0)? != 0x4c {
        return None;
    }
    let que = numero(b, 20)?;
    let mut en = 0x4c;
    if que & LISTA != 0 {
        let mide = b.get(en..en + 2)?;
        en += 2 + usize::from(u16::from_le_bytes([mide[0], mide[1]]));
    }
    if que & SITIO == 0 {
        return None;
    }
    let sitio = b.get(en..)?;
    let cabecera = numero(sitio, 4)?;
    // Con la cabecera larga también viene en UTF-16, que no pierde letras.
    if cabecera >= 0x24
        && let Some(desde) = numero(sitio, 28).filter(|d| *d != 0)
    {
        let letras: Vec<u16> = sitio
            .get(desde..)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p))
            .take_while(|l| *l != 0)
            .collect();
        return String::from_utf16(&letras).ok().filter(|t| !t.is_empty());
    }
    let desde = numero(sitio, 16)?;
    let texto = sitio.get(desde..)?.split(|c| *c == 0).next()?;
    // De un Windows antiguo pueden venir en otra tabla de letras: sin acentos da igual.
    Some(String::from_utf8_lossy(texto).into_owned()).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Como los que escribe el instalador de OpenTTD, con la ruta en las dos letras.
    pub(super) fn uno(ruta: &str, largo: bool) -> Vec<u8> {
        let mut b = vec![0; 0x4c];
        b[0] = 0x4c;
        b[20] = 2;
        let cabecera: u32 = if largo { 0x24 } else { 0x1c };
        let corto = [ruta.as_bytes(), &[0]].concat();
        let mut sitio = vec![0; cabecera as usize];
        sitio[4..8].copy_from_slice(&cabecera.to_le_bytes());
        sitio[16..20].copy_from_slice(&cabecera.to_le_bytes());
        if largo {
            let desde = cabecera + u32::try_from(corto.len()).expect("corto");
            sitio[28..32].copy_from_slice(&desde.to_le_bytes());
        }
        sitio.extend(corto);
        if largo {
            sitio.extend(ruta.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        b.extend(sitio);
        b
    }

    #[test]
    fn lee_adonde_lleva() {
        let ruta = r"C:\Program Files (x86)\Señor\juego.exe";
        assert_eq!(leer(&uno(ruta, true)).as_deref(), Some(ruta));
        let llano = r"C:\Juegos\a.exe";
        assert_eq!(leer(&uno(llano, false)).as_deref(), Some(llano));
    }

    #[test]
    fn uno_roto_no_lleva_a_ningun_sitio() {
        let bueno = uno(r"C:\a.exe", true);
        for corte in 0..bueno.len() {
            let _ = leer(&bueno[..corte]);
        }
        let mut loco = bueno;
        loco[0x4c + 28..0x4c + 32].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(leer(&loco), None);
        assert_eq!(leer(b"nada"), None);
    }
}

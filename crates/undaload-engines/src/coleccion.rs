//! Las colecciones de eMule (`.emulecollection`): una lista de archivos de eD2k que alguien ha juntado. Las hay
//! con un enlace en cada línea y las hay en el formato de etiquetas de eMule.

use std::path::Path;

use crate::Result;
use crate::amule::{Ed2kLink, construir_enlace_ed2k};

/// Lo más que se lee de una.
pub const MAXIMO: usize = 4 << 20;
/// Los archivos que se miran como mucho.
const ARCHIVOS: usize = 10_000;

/// Una colección leída.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coleccion {
    /// Cómo la llamó quien la hizo, si lo dice.
    pub nombre: Option<String>,
    /// Sus archivos, como enlaces de eD2k.
    pub enlaces: Vec<String>,
}

/// ¿Se llama como una?
#[must_use]
pub fn lo_es(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("emulecollection"))
}

/// Lee una colección.
///
/// # Errors
/// Si es demasiado grande o no trae ningún archivo que se entienda.
pub fn leer(datos: &[u8]) -> Result<Coleccion> {
    if datos.len() > MAXIMO {
        return Err("esa colección es demasiado grande".into());
    }
    let mut hallada = de_lineas(datos).or_else(|| Lector(datos).coleccion());
    if let Some(c) = &mut hallada {
        crate::veto::admitir(c.nombre.as_deref())?;
        c.enlaces
            .retain(|e| crate::veto::admitir_enlace(e, None).is_ok());
    }
    hallada
        .filter(|c| !c.enlaces.is_empty())
        .ok_or_else(|| "en esa colección no hay ningún archivo que se entienda".into())
}

fn de_lineas(datos: &[u8]) -> Option<Coleccion> {
    let texto = std::str::from_utf8(datos).ok()?;
    let enlaces: Vec<String> = texto
        .lines()
        .map(str::trim)
        .filter(|l| Ed2kLink::parse(l).is_ok())
        .take(ARCHIVOS)
        .map(str::to_owned)
        .collect();
    (!enlaces.is_empty()).then_some(Coleccion {
        nombre: None,
        enlaces,
    })
}

/// El valor de una etiqueta, de los que hacen falta aquí.
enum Valor {
    Huella([u8; 16]),
    Texto(String),
    Numero(u64),
    Otro,
}

const NOMBRE: u8 = 0x01;
const TAMANO: u8 = 0x02;
const HUELLA: u8 = 0x28;

/// Va comiéndose los datos. Cualquier cosa que no cuadre acaba la lectura.
struct Lector<'a>(&'a [u8]);

impl Lector<'_> {
    fn coleccion(mut self) -> Option<Coleccion> {
        if !matches!(self.u32()?, 1 | 2) {
            return None;
        }
        let mut coleccion = Coleccion::default();
        for _ in 0..self.u32()? {
            if let (NOMBRE, Valor::Texto(nombre)) = self.etiqueta()? {
                coleccion.nombre = Some(nombre);
            }
        }
        let cuantos = usize::try_from(self.u32()?).ok()?.min(ARCHIVOS);
        for _ in 0..cuantos {
            // Lo leído hasta donde se estropea vale.
            let Some(enlace) = self.archivo() else { break };
            coleccion.enlaces.extend(enlace);
        }
        Some(coleccion)
    }

    /// El enlace de un archivo; dentro, nada si le falta algo.
    fn archivo(&mut self) -> Option<Option<String>> {
        let (mut nombre, mut tamano, mut huella) = (None, None, None);
        for _ in 0..self.u32()? {
            match self.etiqueta()? {
                (NOMBRE, Valor::Texto(t)) => nombre = Some(t),
                (TAMANO, Valor::Numero(n)) => tamano = Some(n),
                (HUELLA, Valor::Huella(h)) => huella = Some(h),
                _ => {}
            }
        }
        let suyo = nombre.zip(tamano).zip(huella).map(|((nombre, tamano), h)| {
            let h: String = h.iter().map(|b| format!("{b:02x}")).collect();
            construir_enlace_ed2k(&nombre, tamano, &h)
        });
        // Un nombre con una barra vertical partiría el enlace en dos.
        Some(suyo.filter(|e| Ed2kLink::parse(e).is_ok()))
    }

    fn etiqueta(&mut self) -> Option<(u8, Valor)> {
        let tipo = self.u8()?;
        let cual = if tipo & 0x80 != 0 {
            self.u8()?
        } else {
            let largo = usize::from(self.u16()?);
            let nombre = self.trozo(largo)?;
            // Las que se llaman con más de una letra no son de las que se miran.
            if largo == 1 { nombre[0] } else { 0 }
        };
        let valor = match tipo & 0x7f {
            0x01 => Valor::Huella(self.trozo(16)?.try_into().ok()?),
            0x02 => {
                let largo = usize::from(self.u16()?);
                self.texto(largo)?
            }
            0x03 => Valor::Numero(self.u32()?.into()),
            0x04 => self.saltar(4)?,
            0x05 => self.saltar(1)?,
            0x06 => {
                let bits = usize::from(self.u16()?);
                self.saltar(bits / 8 + 1)?
            }
            0x07 => {
                let largo = usize::try_from(self.u32()?).ok()?;
                self.saltar(largo)?
            }
            0x08 => Valor::Numero(self.u16()?.into()),
            0x09 => Valor::Numero(self.u8()?.into()),
            0x0a => {
                let largo = usize::from(self.u8()?);
                self.saltar(largo)?
            }
            0x0b => {
                let bytes = self.trozo(8)?.try_into().ok()?;
                Valor::Numero(u64::from_le_bytes(bytes))
            }
            // Un texto corto, con su largo en el propio tipo.
            corto @ 0x11..=0x20 => self.texto(usize::from(corto - 0x10))?,
            _ => return None,
        };
        Some((cual, valor))
    }

    fn texto(&mut self, largo: usize) -> Option<Valor> {
        let bytes = self.trozo(largo)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let limpio = String::from_utf8_lossy(bytes)
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        Some(Valor::Texto(limpio))
    }

    fn saltar(&mut self, cuanto: usize) -> Option<Valor> {
        self.trozo(cuanto).map(|_| Valor::Otro)
    }

    fn trozo(&mut self, cuanto: usize) -> Option<&[u8]> {
        let (suyo, resto) = self.0.split_at_checked(cuanto)?;
        self.0 = resto;
        Some(suyo)
    }

    fn u8(&mut self) -> Option<u8> {
        self.trozo(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.trozo(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.trozo(4)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNO: &str = "ed2k://|file|uno.avi|700|0123456789ABCDEF0123456789ABCDEF|/";

    /// Una etiqueta con nombre de una letra, como las escribe eMule en su versión más antigua.
    fn larga(tipo: u8, cual: u8, valor: &[u8]) -> Vec<u8> {
        [&[tipo, 1, 0, cual], valor].concat()
    }

    fn de_etiquetas() -> Vec<u8> {
        let huella: Vec<u8> = (0..16_u8)
            .map(|i| [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef][usize::from(i % 8)])
            .collect();
        let mut d = Vec::new();
        d.extend(2_u32.to_le_bytes());
        d.extend(1_u32.to_le_bytes());
        d.extend(larga(0x02, NOMBRE, b"\x06\x00Corto."));
        d.extend(2_u32.to_le_bytes());
        // Uno entero, con las etiquetas cortas y una que no se conoce.
        d.extend(4_u32.to_le_bytes());
        d.extend([0x81, HUELLA].iter().chain(&huella));
        d.extend([0x88, TAMANO, 0xbc, 0x02]);
        d.extend([0x90 + 7, NOMBRE].iter().chain(b"uno.avi"));
        d.extend(larga(0x03, 0xf7, &[1, 0, 0, 0]));
        // A otro le falta la huella.
        d.extend(1_u32.to_le_bytes());
        d.extend([0x89, TAMANO, 9]);
        d
    }

    #[test]
    fn se_leen_las_dos_clases_de_coleccion() {
        let texto = format!("Una lista\r\n{UNO}\r\n\r\nhttps://otra.cosa/\r\n");
        assert_eq!(leer(texto.as_bytes()).expect("líneas").enlaces, [UNO]);
        let c = leer(&de_etiquetas()).expect("etiquetas");
        assert_eq!(
            (c.nombre.as_deref(), &c.enlaces[..]),
            (Some("Corto."), &[UNO.to_owned()][..])
        );
    }

    #[test]
    fn una_cortada_o_inventada_no_pasa_de_ahi() {
        let entera = de_etiquetas();
        for corte in 0..entera.len() {
            // Da lo que tenga entero, o dice que no se entiende.
            if let Ok(c) = leer(&entera[..corte]) {
                assert_eq!(c.enlaces, [UNO]);
            }
        }
        let mut infinita = 1_u32.to_le_bytes().to_vec();
        infinita.extend(0_u32.to_le_bytes());
        infinita.extend(u32::MAX.to_le_bytes());
        infinita.extend(u32::MAX.to_le_bytes());
        for datos in [&infinita[..], b"", b"hola", &[0; 64]] {
            assert!(leer(datos).is_err());
        }
        assert!(leer(&vec![b' '; MAXIMO + 1]).is_err());
    }

    #[test]
    fn se_reconoce_por_su_nombre() {
        assert!(
            lo_es(Path::new("/tmp/Mis cosas.EmuleCollection")) && !lo_es(Path::new("a.torrent"))
        );
    }
}

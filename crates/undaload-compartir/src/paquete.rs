//! Un ZIP sin comprimir del que se sabe cada byte antes de leer nada, menos las sumas de los archivos. Así se dice
//! cuánto va a ocupar y se puede dar desde cualquier punto: una bajada cortada sigue por donde iba.
//!
//! La suma de cada archivo va detrás de él y otra vez en el índice del final. Lleva las medidas de 64 bits solo donde
//! hacen falta: lo demás lo abre cualquier programa, por viejo que sea.

/// Desde aquí una medida no cabe en 32 bits. El tope mismo significa «mira en las de 64».
const TOPE: u64 = u32::MAX as u64;
/// La suma va detrás, y el nombre es UTF-8.
const MARCAS: u16 = 1 << 3 | 1 << 11;
/// El 1 de enero de 1980, la primera fecha que hay en un ZIP.
const FECHA: u32 = 0x0021 << 16;
/// Un archivo normal, que su dueño puede cambiar y los demás leer.
const PERMISOS: u32 = 0o100_644 << 16;

/// Un archivo dentro del ZIP.
pub struct Entrada {
    nombre: String,
    pub mide: u64,
    /// Dónde empieza lo suyo.
    pub desde: u64,
}

pub struct Paquete {
    pub entradas: Vec<Entrada>,
    /// Dónde empieza el índice.
    pub indice: u64,
    /// Lo que ocupa entero.
    pub mide: u64,
}

/// Escribe números como los quiere un ZIP: lo de menos peso, primero.
struct Ficha(Vec<u8>);

impl Ficha {
    fn dos(mut self, n: u16) -> Self {
        self.0.extend(n.to_le_bytes());
        self
    }

    fn cuatro(mut self, n: u32) -> Self {
        self.0.extend(n.to_le_bytes());
        self
    }

    fn ocho(mut self, n: u64) -> Self {
        self.0.extend(n.to_le_bytes());
        self
    }

    fn texto(mut self, t: &str) -> Self {
        self.0.extend(t.as_bytes());
        self
    }
}

/// En 32 bits, o el tope si no cabe.
fn corto(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn corto_16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

impl Entrada {
    fn grande(&self) -> bool {
        self.mide >= TOPE
    }

    /// La versión de ZIP que hay que saber leer.
    fn version(&self) -> u16 {
        if self.grande() || self.desde >= TOPE {
            45
        } else {
            20
        }
    }

    /// Lo que va delante de sus datos.
    pub fn cabecera(&self) -> Vec<u8> {
        let ficha = Ficha(Vec::with_capacity(50 + self.nombre.len()))
            .cuatro(0x0403_4b50)
            .dos(self.version())
            .dos(MARCAS)
            .dos(0)
            .cuatro(FECHA)
            .cuatro(0)
            .cuatro(corto(self.mide))
            .cuatro(corto(self.mide))
            .dos(corto_16(self.nombre.len()))
            .dos(if self.grande() { 20 } else { 0 })
            .texto(&self.nombre);
        if self.grande() {
            ficha.dos(1).dos(16).ocho(self.mide).ocho(self.mide).0
        } else {
            ficha.0
        }
    }

    /// Dónde empiezan sus datos.
    pub fn datos(&self) -> u64 {
        let extra = if self.grande() { 20 } else { 0 };
        self.desde + 30 + self.nombre.len() as u64 + extra
    }

    /// Dónde acaban, y empieza su suma.
    pub fn detras(&self) -> u64 {
        self.datos() + self.mide
    }

    /// Lo que va detrás de sus datos.
    pub fn remate(&self, suma: u32) -> Vec<u8> {
        let ficha = Ficha(Vec::with_capacity(24))
            .cuatro(0x0807_4b50)
            .cuatro(suma);
        if self.grande() {
            ficha.ocho(self.mide).ocho(self.mide).0
        } else {
            ficha.cuatro(corto(self.mide)).cuatro(corto(self.mide)).0
        }
    }

    /// Dónde acaba todo lo suyo.
    pub fn fin(&self) -> u64 {
        self.detras() + if self.grande() { 24 } else { 16 }
    }

    /// Lo suyo en el índice.
    fn en_el_indice(&self, suma: u32) -> Vec<u8> {
        let mut largas = Vec::new();
        if self.grande() {
            largas.extend([self.mide, self.mide]);
        }
        if self.desde >= TOPE {
            largas.push(self.desde);
        }
        let extra = if largas.is_empty() {
            0
        } else {
            4 + 8 * largas.len()
        };
        let mut ficha = Ficha(Vec::with_capacity(46 + self.nombre.len() + extra))
            .cuatro(0x0201_4b50)
            // Hecho en un Unix: así se entienden los permisos.
            .dos(3 << 8 | self.version())
            .dos(self.version())
            .dos(MARCAS)
            .dos(0)
            .cuatro(FECHA)
            .cuatro(suma)
            .cuatro(corto(self.mide))
            .cuatro(corto(self.mide))
            .dos(corto_16(self.nombre.len()))
            .dos(corto_16(extra))
            .dos(0)
            .dos(0)
            .dos(0)
            .cuatro(PERMISOS)
            .cuatro(corto(self.desde))
            .texto(&self.nombre);
        if !largas.is_empty() {
            ficha = ficha.dos(1).dos(corto_16(extra - 4));
            for n in largas {
                ficha = ficha.ocho(n);
            }
        }
        ficha.0
    }
}

impl Paquete {
    /// Con esos nombres y esas medidas, en ese orden.
    pub fn nuevo(archivos: impl IntoIterator<Item = (String, u64)>) -> Self {
        let mut van = 0;
        let entradas: Vec<Entrada> = archivos
            .into_iter()
            .map(|(nombre, mide)| {
                let e = Entrada {
                    nombre,
                    mide,
                    desde: van,
                };
                van = e.fin();
                e
            })
            .collect();
        let mut suyo = Self {
            entradas,
            indice: van,
            mide: 0,
        };
        // Las sumas no cambian lo que ocupa.
        suyo.mide = van + suyo.final_con(|_| 0).len() as u64;
        suyo
    }

    /// Todo lo que va detrás de los archivos.
    pub fn final_con(&self, suma: impl Fn(usize) -> u32) -> Vec<u8> {
        let mut todo = Vec::new();
        for (i, e) in self.entradas.iter().enumerate() {
            todo.extend(e.en_el_indice(suma(i)));
        }
        let (cuantos, ocupa) = (self.entradas.len(), todo.len() as u64);
        let mut ficha = Ficha(todo);
        if cuantos >= usize::from(u16::MAX) || ocupa >= TOPE || self.indice >= TOPE {
            ficha = ficha
                .cuatro(0x0606_4b50)
                .ocho(44)
                .dos(3 << 8 | 45)
                .dos(45)
                .cuatro(0)
                .cuatro(0)
                .ocho(cuantos as u64)
                .ocho(cuantos as u64)
                .ocho(ocupa)
                .ocho(self.indice)
                .cuatro(0x0706_4b50)
                .cuatro(0)
                .ocho(self.indice + ocupa)
                .cuatro(1);
        }
        ficha
            .cuatro(0x0605_4b50)
            .dos(0)
            .dos(0)
            .dos(corto_16(cuantos))
            .dos(corto_16(cuantos))
            .cuatro(corto(ocupa))
            .cuatro(corto(self.indice))
            .dos(0)
            .0
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read, Seek, SeekFrom};

    use super::*;

    /// El ZIP entero sin ocupar lo que ocupa: lo de los archivos se lee como ceros.
    struct Hueco<'a> {
        p: &'a Paquete,
        final_: Vec<u8>,
        en: u64,
    }

    impl Read for Hueco<'_> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let p = self.p;
            let (desde, trozo) = if self.en >= p.indice {
                (p.indice, self.final_.clone())
            } else {
                let e = p.entradas.iter().find(|e| self.en < e.fin()).unwrap();
                if self.en < e.datos() {
                    (e.desde, e.cabecera())
                } else if self.en < e.detras() {
                    let n = (e.detras() - self.en).min(b.len() as u64) as usize;
                    b[..n].fill(0);
                    self.en += n as u64;
                    return Ok(n);
                } else {
                    (e.detras(), e.remate(0))
                }
            };
            let mut queda = &trozo[(self.en - desde) as usize..];
            let n = queda.read(b)?;
            self.en += n as u64;
            Ok(n)
        }
    }

    impl Seek for Hueco<'_> {
        fn seek(&mut self, a: SeekFrom) -> std::io::Result<u64> {
            self.en = match a {
                SeekFrom::Start(n) => n,
                SeekFrom::End(n) => self.p.mide.saturating_add_signed(n),
                SeekFrom::Current(n) => self.en.saturating_add_signed(n),
            };
            Ok(self.en)
        }
    }

    #[test]
    fn lo_que_pasa_de_cuatro_gigas_tambien_se_lee() {
        const GIGA: u64 = 1 << 30;
        let archivos = [
            ("a.txt", 3),
            ("justo por debajo", TOPE - 1),
            ("justo", TOPE),
            ("peli.mkv", 60 * GIGA),
            ("detrás de todo.txt", 7),
            ("vacío", 0),
        ];
        let p = Paquete::nuevo(archivos.map(|(n, m)| (n.to_owned(), m)));
        let final_ = p.final_con(|_| 0);
        assert_eq!(p.mide, p.indice + final_.len() as u64);
        let mut zip = zip::ZipArchive::new(Hueco {
            p: &p,
            final_,
            en: 0,
        })
        .unwrap();
        for (i, (nombre, mide)) in archivos.into_iter().enumerate() {
            let suyo = zip.by_index_raw(i).unwrap();
            assert_eq!((&*suyo.name().unwrap(), suyo.size()), (nombre, mide));
            assert_eq!(suyo.data_start(), Some(p.entradas[i].datos()));
        }
    }

    #[test]
    fn lo_pequeno_no_lleva_nada_de_sesenta_y_cuatro_bits() {
        let p = Paquete::nuevo([("a".to_owned(), 1), ("b".to_owned(), 0)]);
        let e = &p.entradas[0];
        assert_eq!((e.cabecera().len(), e.remate(9).len()), (31, 16));
        assert_eq!(p.final_con(|_| 0).len(), 2 * 47 + 22);
        // Y sin nada dentro también es un ZIP.
        let vacio = Paquete::nuevo([]);
        assert_eq!(vacio.mide, 22);
        let suyo = Cursor::new(vacio.final_con(|_| 0));
        assert!(zip::ZipArchive::new(suyo).unwrap().is_empty());
    }
}

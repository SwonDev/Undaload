//! Textos que no caben de una vez: registros, volcados y tablas de gigas. Se recorren una vez para saber dónde empieza
//! cada parte, y después solo se lee la que se mira.

use std::io::{Read as _, SeekFrom};

use serde::{Deserialize, Serialize};

use crate::{Falla, Fuente, Lectura, Res, datos, texto};

/// Lo que mide una parte: llena de sobra una pantalla y se lee en un momento.
const PARTE: u64 = 4 << 20;
/// Una línea más larga que esto se corta: una parte no puede ser el archivo entero.
const LINEA: usize = 1 << 20;
const MAX_PARTES: usize = 1 << 20;
const TROZO: usize = 1 << 20;

/// Dónde empieza cada parte: su byte y cuántas líneas hay antes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partes {
    sitios: Vec<(u64, u64)>,
    tamano: u64,
}

/// Una parte de un texto largo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParteLarga {
    /// Cuál es, desde cero.
    pub cual: u32,
    /// Cuántas hay.
    pub partes: u32,
    /// Cuántas líneas van delante.
    pub antes: u64,
    /// Lo que trae: texto o una tabla.
    pub lectura: Lectura,
}

impl Partes {
    /// Las busca. `seguir` dice si aún hace falta.
    ///
    /// # Errors
    /// Si no se puede leer o ya no hacía falta.
    pub fn de(fuente: &mut dyn Fuente, seguir: &dyn Fn() -> bool) -> Result<Self, Falla> {
        let tamano = fuente.seek(SeekFrom::End(0))?;
        fuente.rewind()?;
        let mut sitios = vec![(0, 0)];
        let (mut va, mut lineas) = (0_u64, 0_u64);
        let mut b = vec![0; TROZO];
        let mut ancho = 1;
        while va < tamano {
            if !seguir() || sitios.len() >= MAX_PARTES {
                return Err(Falla::Demasiado);
            }
            let hay = fuente.read(&mut b)?;
            if hay == 0 {
                break;
            }
            let suyo = &b[..hay];
            if va == 0 && suyo.starts_with(b"\xff\xfe") {
                // En UTF-16 el salto lleva detrás otro byte.
                ancho = 2;
            }
            let toca = sitios.last().map_or(0, |s| s.0) + PARTE;
            let fin = va + hay as u64;
            if fin > toca && toca < tamano {
                let desde = usize::try_from(toca.saturating_sub(va))
                    .unwrap_or(0)
                    .min(hay);
                // Tras el primer salto; si no lo hay cerca, por donde caiga.
                let corte = match memchr::memchr(b'\n', &suyo[desde..]) {
                    Some(n) => Some(desde + n + ancho),
                    None if fin - toca > LINEA as u64 => Some(desde + LINEA.min(hay - desde)),
                    None => None,
                };
                if let Some(c) = corte.filter(|c| *c <= hay) {
                    let aqui = lineas + memchr::memchr_iter(b'\n', &suyo[..c]).count() as u64;
                    if va + (c as u64) < tamano {
                        sitios.push((va + c as u64, aqui));
                    }
                }
            }
            lineas += memchr::memchr_iter(b'\n', suyo).count() as u64;
            va = fin;
        }
        Ok(Self { sitios, tamano })
    }

    /// Cuántas son.
    #[must_use]
    pub fn cuantas(&self) -> u32 {
        self.sitios.len() as u32
    }

    fn bytes(&self, fuente: &mut dyn Fuente, cual: usize) -> Res<Vec<u8>> {
        let (desde, _) = *self.sitios.get(cual).ok_or(Falla::NoEs)?;
        let fin = self.sitios.get(cual + 1).map_or(self.tamano, |s| s.0);
        fuente.seek(SeekFrom::Start(desde))?;
        let mut b = Vec::new();
        fuente.take(fin - desde).read_to_end(&mut b)?;
        Ok(b)
    }

    /// Una parte. Con `con`, la primera desde `cual` en la que ponga eso, dando la vuelta al llegar al final.
    ///
    /// # Errors
    /// [`Falla::NoEs`] si no está esa parte o no lo pone en ninguna.
    pub fn leer(
        &self,
        fuente: &mut dyn Fuente,
        nombre: &str,
        cual: u32,
        con: Option<&str>,
        seguir: &dyn Fn() -> bool,
    ) -> Result<ParteLarga, Falla> {
        let hay = self.sitios.len();
        let mut cual = (cual as usize).min(hay - 1);
        let mut b = self.bytes(fuente, cual)?;
        if let Some(que) = con.map(str::to_lowercase).filter(|q| !q.is_empty()) {
            let mut miradas = 0;
            while !texto::descifrar(&b).0.to_lowercase().contains(&que) {
                miradas += 1;
                if miradas >= hay {
                    return Err(Falla::NoEs);
                }
                if !seguir() {
                    return Err(Falla::Demasiado);
                }
                cual = (cual + 1) % hay;
                b = self.bytes(fuente, cual)?;
            }
        }
        // La marca de cómo está escrito va solo al principio del archivo.
        if cual > 0 {
            let mut marca = [0; 2];
            fuente.rewind()?;
            fuente.read_exact(&mut marca)?;
            if matches!(&marca, b"\xff\xfe" | b"\xfe\xff") {
                b.splice(0..0, marca);
            }
        }
        let extension = crate::extension(nombre);
        let (mut contenido, codificacion) = texto::descifrar(&b);
        drop(b);
        let antes = self.sitios[cual].1;
        let tabla = matches!(extension.as_str(), "csv" | "tsv" | "tab" | "psv");
        if tabla && cual > 0 {
            // Cada parte de una tabla lleva los nombres de sus columnas.
            let (primera, _) = texto::descifrar(&self.bytes(fuente, 0)?);
            if let Some((nombres, _)) = primera.split_once('\n') {
                contenido.insert_str(0, &format!("{nombres}\n"));
            }
        }
        let hojas = tabla
            .then(|| {
                datos::tabla(
                    &contenido,
                    matches!(extension.as_str(), "tsv" | "tab"),
                    false,
                )
            })
            .flatten();
        let lectura = match hojas {
            Some(tabla) => Lectura::Hojas(vec![crate::Hoja {
                nombre: String::new(),
                tabla,
            }]),
            None => texto::tal_cual(contenido, codificacion, &extension),
        };
        Ok(ParteLarga {
            cual: cual as u32,
            partes: hay as u32,
            antes,
            lectura,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Cursor;

    fn texto(t: &ParteLarga) -> &str {
        match &t.lectura {
            Lectura::Texto(x) => &x.contenido,
            otra => panic!("{otra:?}"),
        }
    }

    #[test]
    fn las_partes_empiezan_en_su_linea_y_no_se_pierde_ninguna() {
        let todo: String = (0..900_000)
            .map(|n| format!("línea número {n}\n"))
            .collect();
        let mut f = Cursor::new(todo.as_bytes().to_vec());
        let p = Partes::de(&mut f, &|| true).expect("partes");
        assert_eq!(u64::from(p.cuantas()), (todo.len() as u64).div_ceil(PARTE));
        let mut junto = String::new();
        for n in 0..p.cuantas() {
            let t = p.leer(&mut f, "a.log", n, None, &|| true).expect("parte");
            assert!(texto(&t).starts_with(&format!("línea número {}\n", t.antes)));
            junto.push_str(texto(&t));
        }
        assert_eq!(junto, todo);
        let t = p
            .leer(&mut f, "a.log", 1, Some("NÚMERO 899999"), &|| true)
            .expect("está");
        assert_eq!(t.cual + 1, t.partes);
        assert_eq!(
            p.leer(&mut f, "a.log", 0, Some("marea"), &|| true),
            Err(Falla::NoEs)
        );
        assert_eq!(Partes::de(&mut f, &|| false), Err(Falla::Demasiado));
    }

    #[test]
    fn cada_parte_de_una_tabla_lleva_sus_nombres_y_una_linea_sin_fin_se_corta() {
        let filas: String = (0..400_000).map(|n| format!("Muros {n};{n}\n")).collect();
        let mut f = Cursor::new(format!("puerto;metros\n{filas}").into_bytes());
        let p = Partes::de(&mut f, &|| true).expect("partes");
        let t = p.leer(&mut f, "a.csv", 1, None, &|| true).expect("parte");
        let Lectura::Hojas(h) = &t.lectura else {
            panic!("no es una tabla");
        };
        assert_eq!(h[0].tabla.cabecera, ["puerto", "metros"]);
        let mut f = Cursor::new(vec![b'x'; 12 << 20]);
        let p = Partes::de(&mut f, &|| true).expect("partes");
        assert!(p.cuantas() >= 2, "{p:?}");
    }
}

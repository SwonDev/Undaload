//! Lo que llega del proceso encerrado se mira antes de enseñarlo: si alguien se hiciera con él, no podría tumbar
//! la ventana con unas cuentas imposibles.

use crate::zim::Articulo;
use crate::{Bloque, Destino, Enlace, Lectura, Libro, Parrafo};

/// Una tabla de un libro no pasa de estas columnas, ni una casilla ocupa más.
const MAX_COLUMNAS: usize = 1024;

impl Lectura {
    /// Las cuentas cuadran: nada apunta fuera de lo que hay, ni corta una letra por la mitad.
    #[must_use]
    pub fn se_entiende(&self) -> bool {
        match self {
            Self::Libro(l) => libro(l),
            Self::Enciclopedia(e) => e.articulo.se_entiende(),
            Self::Hojas(hojas) => {
                !hojas.is_empty()
                    && hojas.iter().all(|h| {
                        let n = h.tabla.columnas as usize;
                        n <= MAX_COLUMNAS
                            && h.tabla.cabecera.len() <= n
                            && h.tabla.filas.iter().all(|f| f.len() <= n)
                    })
            }
            Self::Json(j) => !j.nudos.is_empty() && u32::try_from(j.nudos.len()).is_ok(),
            Self::Texto(_) | Self::Subtitulos(_) | Self::Ficha(_) => true,
        }
    }
}

impl Articulo {
    /// Lo mismo, de un artículo de una enciclopedia.
    #[must_use]
    pub fn se_entiende(&self) -> bool {
        libro(&self.libro) && (self.sitio.capitulo as usize) < self.libro.capitulos.len()
    }
}

fn libro(l: &Libro) -> bool {
    let hay = l.capitulos.len();
    !l.capitulos.is_empty()
        && (l.comienzo.capitulo as usize) < hay
        && l.indice.iter().all(|p| (p.sitio.capitulo as usize) < hay)
        && l.capitulos
            .iter()
            .flat_map(|c| &c.bloques)
            .all(|b| match b {
                Bloque::Parrafo(p) => parrafo(p, hay),
                Bloque::Tabla(filas) => filas.iter().all(|f| {
                    f.iter().map(|c| usize::from(c.ancho)).sum::<usize>() <= MAX_COLUMNAS
                        && f.iter().all(|c| enlaces(&c.enlaces, &c.texto, hay))
                }),
                Bloque::Imagen { .. } | Bloque::Raya => true,
                Bloque::Medio(m) => (m.recurso as usize) < l.recursos.len(),
            })
}

fn parrafo(p: &Parrafo, capitulos: usize) -> bool {
    let cabe = |de: u32, a: u32| {
        de <= a && p.texto.is_char_boundary(de as usize) && p.texto.is_char_boundary(a as usize)
    };
    p.tramos.is_sorted_by(|a, b| a.a <= b.de)
        && p.tramos.iter().all(|t| cabe(t.de, t.a))
        && enlaces(&p.enlaces, &p.texto, capitulos)
}

fn enlaces(suyos: &[Enlace], texto: &str, capitulos: usize) -> bool {
    suyos.iter().all(|e| {
        e.de <= e.a
            && texto.is_char_boundary(e.de as usize)
            && texto.is_char_boundary(e.a as usize)
            && !matches!(&e.destino, Destino::Dentro(s) if s.capitulo as usize >= capitulos)
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::{Capitulo, Hoja, Json, Tabla, Tramo};

    #[test]
    fn unas_cuentas_imposibles_no_pasan() {
        let con = |de, a| {
            let p = Parrafo {
                texto: "añil".to_owned(),
                tramos: vec![Tramo { de, a, estilo: 1 }],
                ..Parrafo::default()
            };
            Lectura::Libro(Box::new(Libro {
                capitulos: vec![Capitulo {
                    bloques: vec![Bloque::Parrafo(p)],
                }],
                ..Libro::default()
            }))
        };
        assert!(con(0, 5).se_entiende());
        assert!(!con(0, 6).se_entiende(), "fuera del texto");
        assert!(!con(0, 2).se_entiende(), "media eñe");
        assert!(!con(3, 1).se_entiende(), "al revés");
        assert!(!Lectura::Libro(Box::default()).se_entiende());
        assert!(!Lectura::Json(Json::default()).se_entiende());
        let hoja = |columnas| {
            Lectura::Hojas(vec![Hoja {
                nombre: String::new(),
                tabla: Tabla {
                    filas: vec![vec![String::new(); 3]],
                    columnas,
                    ..Tabla::default()
                },
            }])
        };
        assert!(hoja(3).se_entiende());
        assert!(!hoja(2).se_entiende());
        assert!(!hoja(u32::MAX).se_entiende());
    }
}

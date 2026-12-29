//! Páginas web guardadas: el WebArchive de Safari. Se saca la página principal y se lee como cualquier otra: lo que
//! llame de fuera no se pide.

use crate::html::{Pieza, Piezas};
use crate::{Falla, Res};

const MAX_COSAS: usize = 200_000;

/// ¿Lo es? Va en una lista de propiedades de Apple, escrita o en binario.
pub(crate) fn lo_es(b: &[u8]) -> bool {
    const CLAVE: &[u8] = b"WebMainResource";
    let cabeza = &b[..b.len().min(4096)];
    (cabeza.starts_with(b"bplist00") || cabeza.starts_with(b"<?xml"))
        && cabeza.windows(CLAVE.len()).any(|v| v == CLAVE)
}

/// El HTML de la página principal.
pub(crate) fn pagina(b: &[u8]) -> Res<Vec<u8>> {
    if b.starts_with(b"bplist00") {
        let l = Lista::abrir(b).ok_or(Falla::Danado)?;
        let principal = l.de(l.raiz, "WebMainResource").ok_or(Falla::Danado)?;
        let datos = l.de(principal, "WebResourceData").ok_or(Falla::Danado)?;
        return l.datos(datos).map(<[u8]>::to_vec).ok_or(Falla::Danado);
    }
    let texto = String::from_utf8_lossy(b);
    let desde = texto.find("WebMainResource").ok_or(Falla::Danado)?;
    let (mut clave, mut letras) = (String::new(), String::new());
    for pieza in Piezas::de(&texto[desde..]) {
        match pieza {
            Pieza::Abre { .. } => letras.clear(),
            Pieza::Letras(t) | Pieza::Tal(t) => letras.push_str(t),
            Pieza::Cierra(n) if &*n == "key" => clave = letras.trim().to_owned(),
            Pieza::Cierra(n) if &*n == "data" && clave == "WebResourceData" => {
                return crate::malla::base64(&letras).ok_or(Falla::Danado);
            }
            Pieza::Cierra(_) => {}
        }
    }
    Err(Falla::Danado)
}

/// Una lista de propiedades en binario.
struct Lista<'a> {
    b: &'a [u8],
    tabla: usize,
    ancho: usize,
    ancho_de_cita: usize,
    cuantos: usize,
    raiz: usize,
}

fn numero(b: &[u8]) -> usize {
    b.iter()
        .fold(0_usize, |n, b| n.wrapping_shl(8) | usize::from(*b))
}

impl<'a> Lista<'a> {
    fn abrir(b: &'a [u8]) -> Option<Self> {
        let cola = b.get(b.len().checked_sub(32)?..)?;
        let suya = Self {
            b,
            ancho: usize::from(cola[6]),
            ancho_de_cita: usize::from(cola[7]),
            cuantos: numero(&cola[8..16]),
            raiz: numero(&cola[16..24]),
            tabla: numero(&cola[24..32]),
        };
        let bien = (1..=8).contains(&suya.ancho)
            && (1..=8).contains(&suya.ancho_de_cita)
            && suya.cuantos <= MAX_COSAS;
        bien.then_some(suya)
    }

    /// Qué es una cosa, cuánto trae y dónde empieza lo suyo.
    fn cosa(&self, cual: usize) -> Option<(u8, usize, usize)> {
        if cual >= self.cuantos {
            return None;
        }
        let i = self.tabla.checked_add(cual * self.ancho)?;
        let i = numero(self.b.get(i..i.checked_add(self.ancho)?)?);
        let marca = *self.b.get(i)?;
        let (tipo, mide) = (marca >> 4, usize::from(marca & 15));
        if mide < 15 || !matches!(tipo, 4..=6 | 10 | 13) {
            return Some((tipo, mide, i + 1));
        }
        // Lo que no cabe en cuatro bits va detrás, como un número.
        let ancho = 1_usize << (*self.b.get(i + 1)? & 3);
        let mide = numero(self.b.get(i + 2..i + 2 + ancho)?);
        Some((tipo, mide, i + 2 + ancho))
    }

    fn datos(&self, cual: usize) -> Option<&'a [u8]> {
        let (tipo, mide, i) = self.cosa(cual)?;
        (tipo == 4).then(|| self.b.get(i..i.checked_add(mide)?))?
    }

    /// Lo que un objeto guarda con ese nombre.
    fn de(&self, cual: usize, clave: &str) -> Option<usize> {
        let (tipo, mide, i) = self.cosa(cual)?;
        if tipo != 13 || mide > MAX_COSAS {
            return None;
        }
        let cita = |n: usize| {
            let i = i.checked_add(n * self.ancho_de_cita)?;
            Some(numero(self.b.get(i..i + self.ancho_de_cita)?))
        };
        (0..mide).find_map(|n| {
            let (tipo, largo, i) = self.cosa(cita(n)?)?;
            let suya = self.b.get(i..i.checked_add(largo)?)?;
            (tipo == 5 && suya == clave.as_bytes()).then(|| cita(mide + n))?
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sale_la_pagina_y_no_lo_demas() {
        let xml = b"<?xml version=\"1.0\"?><plist><dict><key>WebMainResource</key><dict><key>WebResourceData</key><data>PGI+aG9sYTwvYj4=</data></dict><key>WebSubresources</key><array/></dict></plist>";
        assert!(lo_es(xml));
        assert_eq!(pagina(xml).as_deref(), Ok(&b"<b>hola</b>"[..]));
        assert_eq!(pagina(b"bplist00WebMainResource"), Err(Falla::Danado));
        assert_eq!(
            pagina(&[&b"bplist00"[..], &[0xFF; 40]].concat()),
            Err(Falla::Danado)
        );
    }
}

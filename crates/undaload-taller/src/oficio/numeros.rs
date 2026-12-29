//! Los números que un PDF lleva impresos: las primeras páginas en romanos, las de un anexo con su letra. PDFKit los da de uno
//! en uno y tarda segundos con cinco mil páginas, así que se lee la lista del PDF, que es corta.

use std::collections::BTreeMap;
use std::ffi::{c_long, c_void};
use std::ptr::null;

use rune_objc::cf::{CFString, CfRef};

use super::pdf::Pdf;
use super::sistema::*;

/// Trozos numerados de otra manera: más no los trae ninguno de verdad.
const MAX_TRAMOS: usize = 10_000;
const MAX_HONDO: u8 = 8;
/// Letras de un número: más no caben en su sitio.
const MAX_LETRAS: usize = 16;

/// Cómo se numeran las páginas desde una en adelante.
#[derive(Clone, Debug, Default, PartialEq)]
struct Tramo {
    antes: String,
    /// `D`, `r`, `R`, `a` o `A`. Nada, si solo va lo de antes.
    estilo: Option<u8>,
    primero: u32,
}

impl Tramo {
    /// Lo que pone la que hace `van` desde donde empieza.
    fn dice(&self, van: u32) -> String {
        let n = self.primero.saturating_add(van);
        let numero = match self.estilo {
            None => String::new(),
            Some(b'r') => romano(n).to_lowercase(),
            Some(b'R') => romano(n),
            Some(b'a') => en_letras(n).to_lowercase(),
            Some(b'A') => en_letras(n),
            Some(_) => n.to_string(),
        };
        let todo = format!("{}{numero}", self.antes);
        todo.trim().chars().take(MAX_LETRAS).collect()
    }
}

fn romano(n: u32) -> String {
    const CIFRAS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let mut queda = n;
    let mut fuera = String::new();
    for (vale, letra) in CIFRAS {
        while queda >= vale {
            fuera.push_str(letra);
            queda -= vale;
        }
    }
    fuera
}

/// De la A a la Z, y luego AA, BB…: así lo manda el formato.
fn en_letras(n: u32) -> String {
    let Some(i) = n.checked_sub(1).filter(|i| *i < 26 * 8) else {
        return n.to_string();
    };
    let letra = char::from(b'A' + (i % 26) as u8);
    std::iter::repeat_n(letra, i as usize / 26 + 1).collect()
}

/// El de cada página, y vacío en las que no dicen más que su puesto. Si son todas, ninguno.
pub(super) fn de(pdf: &Pdf) -> Vec<String> {
    let mut tramos = BTreeMap::new();
    let mut quedan = MAX_TRAMOS;
    // SAFETY: el documento está vivo, y lo que da es suyo y dura lo que él.
    unsafe {
        let mut raiz = null();
        if CGPDFDictionaryGetDictionary(
            CGPDFDocumentGetCatalog(pdf.suyo()),
            c"PageLabels".as_ptr(),
            &raw mut raiz,
        ) {
            rama(raiz, 0, &mut quedan, &mut tramos);
        }
    }
    puestos(&tramos, pdf.paginas())
}

fn puestos(tramos: &BTreeMap<u32, Tramo>, paginas: u32) -> Vec<String> {
    if tramos.is_empty() {
        return Vec::new();
    }
    let mut hay = false;
    let mut suyos = tramos.iter().peekable();
    let mut va: Option<(u32, &Tramo)> = None;
    let fuera: Vec<String> = (0..paginas)
        .map(|p| {
            while let Some((desde, t)) = suyos.next_if(|(desde, _)| **desde <= p) {
                va = Some((*desde, t));
            }
            let dice = va.map_or_else(String::new, |(desde, t)| t.dice(p - desde));
            if dice == (p + 1).to_string() {
                return String::new();
            }
            hay |= !dice.is_empty();
            dice
        })
        .collect();
    if hay { fuera } else { Vec::new() }
}

/// Lee una rama de la lista, que puede venir en árbol.
///
/// # Safety
/// `d` es un diccionario de un PDF vivo.
unsafe fn rama(d: *const c_void, hondo: u8, quedan: &mut usize, tramos: &mut BTreeMap<u32, Tramo>) {
    // SAFETY: lo asegura quien llama; lo que da cada una es del mismo PDF.
    unsafe {
        let mut hijas = null();
        if hondo < MAX_HONDO && CGPDFDictionaryGetArray(d, c"Kids".as_ptr(), &raw mut hijas) {
            for i in 0..CGPDFArrayGetCount(hijas) {
                if *quedan == 0 {
                    return;
                }
                *quedan -= 1;
                let mut hija = null();
                if CGPDFArrayGetDictionary(hijas, i, &raw mut hija) {
                    rama(hija, hondo + 1, quedan, tramos);
                }
            }
        }
        let mut pares = null();
        if !CGPDFDictionaryGetArray(d, c"Nums".as_ptr(), &raw mut pares) {
            return;
        }
        for i in 0..CGPDFArrayGetCount(pares) / 2 {
            if *quedan == 0 {
                return;
            }
            *quedan -= 1;
            let (mut desde, mut como): (c_long, _) = (0, null());
            if CGPDFArrayGetInteger(pares, i * 2, &raw mut desde)
                && CGPDFArrayGetDictionary(pares, i * 2 + 1, &raw mut como)
                && let Ok(desde) = u32::try_from(desde)
            {
                tramos.insert(desde, tramo(como));
            }
        }
    }
}

/// # Safety
/// `d` es un diccionario de un PDF vivo.
unsafe fn tramo(d: *const c_void) -> Tramo {
    // SAFETY: lo asegura quien llama; el nombre acaba en cero y la copia del texto es de quien la pide.
    unsafe {
        let (mut estilo, mut antes, mut primero) = (null(), null(), 1);
        let estilo =
            CGPDFDictionaryGetName(d, c"S".as_ptr(), &raw mut estilo).then(|| *estilo.cast::<u8>());
        let antes = CGPDFDictionaryGetString(d, c"P".as_ptr(), &raw mut antes)
            .then(|| CfRef::<CFString>::from_create_rule(CGPDFStringCopyTextString(antes).cast()))
            .flatten()
            .map_or_else(String::new, |t| t.to_string_utf8());
        CGPDFDictionaryGetInteger(d, c"St".as_ptr(), &raw mut primero);
        Tramo {
            antes: antes
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_LETRAS)
                .collect(),
            estilo,
            primero: u32::try_from(primero).unwrap_or(1).max(1),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn tramo(antes: &str, estilo: Option<u8>, primero: u32) -> Tramo {
        Tramo {
            antes: antes.to_owned(),
            estilo,
            primero,
        }
    }

    #[test]
    fn se_numeran_como_manda_el_formato() {
        for (n, dice) in [
            (4, "IV"),
            (1994, "MCMXCIV"),
            (3999, "MMMCMXCIX"),
            (4000, "4000"),
        ] {
            assert_eq!(romano(n), dice);
        }
        for (n, dice) in [
            (1, "A"),
            (26, "Z"),
            (27, "AA"),
            (54, "BBB"),
            (100_000, "100000"),
        ] {
            assert_eq!(en_letras(n), dice);
        }
    }

    #[test]
    fn solo_se_dicen_los_que_no_coinciden_con_su_puesto() {
        let suyos = |t: &[(u32, Tramo)], n| puestos(&t.iter().cloned().collect(), n);
        let libro = [
            (0, tramo("", Some(b'r'), 1)),
            (3, tramo("", Some(b'D'), 1)),
            (5, tramo("A-", Some(b'D'), 8)),
        ];
        assert_eq!(suyos(&libro, 7), ["i", "ii", "iii", "1", "2", "A-8", "A-9"]);
        assert!(suyos(&[(0, tramo("", Some(b'D'), 1))], 3).is_empty());
        assert!(suyos(&[], 3).is_empty());
        // La que no dice nada, y las que vuelven a coincidir, van por su puesto.
        let portada = [
            (0, tramo("Portada", None, 1)),
            (1, tramo("", None, 1)),
            (2, tramo("", Some(b'D'), 3)),
        ];
        assert_eq!(suyos(&portada, 4), ["Portada", "", "", ""]);
        let largo = suyos(&[(0, tramo(&"x".repeat(90), Some(b'D'), 1))], 1);
        assert_eq!(largo[0].len(), MAX_LETRAS);
    }
}

//! MOBI y AZW3 sin DRM: una base de datos de Palm con el texto comprimido. Los antiguos llevan HTML con
//! direcciones por byte; los nuevos (KF8), un EPUB troceado que hay que volver a montar.
//!
//! El formato no tiene norma publicada: está descrito en la wiki de MobileRead.

use std::collections::{BTreeSet, HashMap};

use crate::css::Hojas;
use crate::epub::sin_etiquetas;
use crate::html::{self, Entorno};
use crate::imagen;
use crate::modelo::{Bloque, Capitulo, Destino, Libro, Punto, Recurso, Sitio, una_linea};
use crate::obra::{Ancla, Obra};
use crate::{Falla, MAX_TEXTO, Res};

const NADA: u32 = u32::MAX;
const MAX_TROZOS: usize = 65_535;
const MAX_ENTRADAS: usize = 200_000;

pub(crate) fn es(b: &[u8]) -> bool {
    matches!(b.get(60..68), Some(b"BOOKMOBI" | b"TEXtREAd"))
        // Topaz y KFX: solo los hay protegidos.
        || b.starts_with(b"TPZ")
        || b.starts_with(b"\xeaDRMION\xee")
}

fn u16_de(b: &[u8], i: usize) -> Res<u16> {
    b.get(i..i.saturating_add(2))
        .and_then(|b| b.try_into().ok())
        .map(u16::from_be_bytes)
        .ok_or(Falla::Danado)
}

fn u32_de(b: &[u8], i: usize) -> Res<u32> {
    b.get(i..i.saturating_add(4))
        .and_then(|b| b.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(Falla::Danado)
}

/// Los trozos de los que se compone el archivo.
struct Palm<'a> {
    b: &'a [u8],
    desde: Vec<usize>,
}

impl<'a> Palm<'a> {
    fn abrir(b: &'a [u8]) -> Res<Self> {
        if !matches!(b.get(60..68), Some(b"BOOKMOBI" | b"TEXtREAd")) {
            return Err(Falla::ConDrm);
        }
        let cuantos = usize::from(u16_de(b, 76)?);
        let mut desde = Vec::with_capacity(cuantos + 1);
        for i in 0..cuantos {
            desde.push(u32_de(b, 78 + i * 8)? as usize);
        }
        desde.push(b.len());
        Ok(Self { b, desde })
    }

    fn trozo(&self, cual: usize) -> Res<&'a [u8]> {
        let (de, a) = (
            *self.desde.get(cual).ok_or(Falla::Danado)?,
            *self.desde.get(cual + 1).ok_or(Falla::Danado)?,
        );
        self.b.get(de..a).ok_or(Falla::Danado)
    }

    fn cuantos(&self) -> usize {
        self.desde.len() - 1
    }
}

/// La cabecera de un libro; un archivo puede traer dos, la antigua y la nueva.
struct Cabecera<'a> {
    b: &'a [u8],
    /// En qué trozo está.
    base: usize,
    compresion: u16,
    trozos: usize,
    largo: usize,
    version: u32,
    utf8: bool,
}

impl<'a> Cabecera<'a> {
    fn leer(p: &Palm<'a>, base: usize) -> Res<Self> {
        let b = p.trozo(base)?;
        if u16_de(b, 12)? != 0 {
            return Err(Falla::ConDrm);
        }
        let es_mobi = b.get(16..20) == Some(b"MOBI");
        let dato = |i: usize| {
            if es_mobi { u32_de(b, i) } else { Ok(0) }
        };
        Ok(Self {
            b,
            base,
            compresion: u16_de(b, 0)?,
            trozos: usize::from(u16_de(b, 8)?),
            largo: dato(20)? as usize,
            version: dato(36)?,
            utf8: dato(28)? == 65001,
        })
    }

    /// Un dato de la cabecera que apunta a otro trozo. Los libros antiguos la llevan más corta.
    fn apunta(&self, i: usize) -> Option<usize> {
        if i + 4 > self.largo + 16 {
            return None;
        }
        u32_de(self.b, i)
            .ok()
            .filter(|n| *n != NADA && *n != 0)
            .map(|n| n as usize)
    }

    fn texto(&self, b: &[u8]) -> String {
        if self.utf8 {
            String::from_utf8_lossy(b).into_owned()
        } else {
            encoding_rs::WINDOWS_1252
                .decode_without_bom_handling(b)
                .0
                .into_owned()
        }
    }

    /// Los datos sueltos del libro: autor, título, portada.
    fn fichas(&self) -> HashMap<u32, Vec<&'a [u8]>> {
        let mut hay: HashMap<u32, Vec<&[u8]>> = HashMap::new();
        let desde = 16 + self.largo;
        if self.largo == 0
            || u32_de(self.b, 128).is_ok_and(|n| n & 0x40 == 0)
            || self.b.get(desde..desde.saturating_add(4)) != Some(b"EXTH")
        {
            return hay;
        }
        let cuantas = u32_de(self.b, desde + 8).unwrap_or(0).min(2000);
        let mut i = desde + 12;
        for _ in 0..cuantas {
            let (Ok(tipo), Ok(largo)) = (u32_de(self.b, i), u32_de(self.b, i + 4)) else {
                break;
            };
            let Some(datos) = self.b.get(i + 8..i.saturating_add(largo as usize)) else {
                break;
            };
            hay.entry(tipo).or_default().push(datos);
            i += largo as usize;
        }
        hay
    }

    /// Todo el texto, ya descomprimido.
    fn cuerpo(&self, p: &Palm<'a>) -> Res<Vec<u8>> {
        let sobra = if self.largo >= 228 {
            u32_de(self.b, 240).unwrap_or(0) as u16
        } else {
            0
        };
        let mut huff = match self.compresion {
            17480 => Some(Huff::leer(
                p,
                self.base + self.apunta(112).ok_or(Falla::Danado)?,
                self.apunta(116).ok_or(Falla::Danado)?,
            )?),
            1 | 2 => None,
            _ => return Err(Falla::Danado),
        };
        let mut todo = Vec::new();
        for i in 1..=self.trozos {
            let Ok(trozo) = p.trozo(self.base + i) else {
                break;
            };
            let trozo = sin_cola(trozo, sobra);
            match &mut huff {
                Some(h) => h.soltar(trozo, &mut todo, 0)?,
                None if self.compresion == 2 => lz77(trozo, &mut todo),
                None => todo.extend_from_slice(trozo),
            }
            if todo.len() > MAX_TEXTO * 2 {
                return Err(Falla::Demasiado);
            }
        }
        Ok(todo)
    }
}

/// Quita del final de un trozo lo que no es texto.
fn sin_cola(mut b: &[u8], sobra: u16) -> &[u8] {
    for _ in 0..(sobra >> 1).count_ones() {
        let mut n = 0_usize;
        for x in &b[b.len().saturating_sub(4)..] {
            if x & 0x80 != 0 {
                n = 0;
            }
            n = (n << 7) | usize::from(x & 0x7f);
        }
        b = &b[..b.len().saturating_sub(n)];
    }
    if sobra & 1 != 0
        && let Some(ultimo) = b.last()
    {
        b = &b[..b.len().saturating_sub(usize::from(ultimo & 3) + 1)];
    }
    b
}

fn lz77(b: &[u8], sale: &mut Vec<u8>) {
    let principio = sale.len();
    let mut i = 0;
    while let Some(x) = b.get(i).copied() {
        i += 1;
        match x {
            1..=8 => {
                let fin = (i + usize::from(x)).min(b.len());
                sale.extend_from_slice(&b[i..fin]);
                i = fin;
            }
            0 | 9..=0x7f => sale.push(x),
            0x80..=0xbf => {
                let Some(y) = b.get(i).copied() else { return };
                i += 1;
                let par = (usize::from(x) << 8) | usize::from(y);
                let (lejos, largo) = ((par & 0x3fff) >> 3, (par & 7) + 3);
                if lejos == 0 || lejos > sale.len() - principio {
                    continue;
                }
                for _ in 0..largo {
                    sale.push(sale[sale.len() - lejos]);
                }
            }
            0xc0.. => {
                sale.push(b' ');
                sale.push(x ^ 0x80);
            }
        }
    }
}

/// La otra compresión: códigos de largo variable y un diccionario que se usa a sí mismo.
struct Huff {
    directos: Vec<u32>,
    limites: Vec<(u32, u32)>,
    palabras: Vec<(Vec<u8>, bool)>,
}

impl Huff {
    fn leer(p: &Palm<'_>, desde: usize, cuantos: usize) -> Res<Self> {
        let h = p.trozo(desde)?;
        if !h.starts_with(b"HUFF") {
            return Err(Falla::Danado);
        }
        let (uno, dos) = (u32_de(h, 8)? as usize, u32_de(h, 12)? as usize);
        let directos = (0..256)
            .map(|i| u32_de(h, uno.saturating_add(i * 4)))
            .collect::<Res<Vec<_>>>()?;
        let mut limites = vec![(0, 0)];
        for i in 0..32 {
            let suyo = dos.saturating_add(i * 8);
            limites.push((u32_de(h, suyo)?, u32_de(h, suyo + 4)?));
        }
        let mut palabras = Vec::new();
        for i in 1..cuantos.min(256) {
            let c = p.trozo(desde + i)?;
            if !c.starts_with(b"CDIC") {
                return Err(Falla::Danado);
            }
            let (largo, total, bits) = (
                u32_de(c, 4)? as usize,
                u32_de(c, 8)? as usize,
                u32_de(c, 12)?,
            );
            let suyas = (1_usize << bits.min(16)).min(total.saturating_sub(palabras.len()));
            for j in 0..suyas {
                let donde =
                    largo.saturating_add(usize::from(u16_de(c, largo.saturating_add(j * 2))?));
                let x = u16_de(c, donde)?;
                let fin = donde + 2 + usize::from(x & 0x7fff);
                let palabra = c.get(donde + 2..fin).ok_or(Falla::Danado)?;
                palabras.push((palabra.to_vec(), x & 0x8000 != 0));
            }
        }
        Ok(Self {
            directos,
            limites,
            palabras,
        })
    }

    fn soltar(&mut self, b: &[u8], sale: &mut Vec<u8>, hondo: usize) -> Res<()> {
        // Una palabra puede estar hecha de otras; una que se contenga a sí misma no acabaría.
        if hondo > 24 {
            return Err(Falla::Danado);
        }
        let bits_hay = b.len() * 8;
        let mut i = 0;
        while i < bits_hay {
            let mut junto = 0_u64;
            for k in 0..5 {
                junto = (junto << 8) | u64::from(b.get(i / 8 + k).copied().unwrap_or(0));
            }
            let bits = (junto >> (8 - i % 8)) as u32;
            let x = self.directos[(bits >> 24) as usize];
            let (mut largo, mut tope) = ((x & 0x1f) as usize, x >> 8);
            if largo == 0 {
                return Err(Falla::Danado);
            }
            if x & 0x80 == 0 {
                while largo < 32 && (bits >> (32 - largo)) < self.limites[largo].0 {
                    largo += 1;
                }
                tope = self.limites[largo].1;
            }
            i += largo;
            if i > bits_hay {
                break;
            }
            let cual = tope.wrapping_sub(bits >> (32 - largo)) as usize;
            let (palabra, lista) = self.palabras.get(cual).ok_or(Falla::Danado)?.clone();
            if lista {
                sale.extend_from_slice(&palabra);
            } else {
                let mut hecha = Vec::new();
                self.soltar(&palabra, &mut hecha, hondo + 1)?;
                if hecha.len() > 1 << 20 {
                    return Err(Falla::Demasiado);
                }
                sale.extend_from_slice(&hecha);
                self.palabras[cual] = (hecha, true);
            }
            if sale.len() > MAX_TEXTO * 2 {
                return Err(Falla::Demasiado);
            }
        }
        Ok(())
    }
}

/// Una entrada de un índice: su nombre y sus valores por etiqueta.
struct Entrada {
    nombre: Vec<u8>,
    valores: HashMap<u8, Vec<u32>>,
}

impl Entrada {
    fn valor(&self, etiqueta: u8, cual: usize) -> Option<u32> {
        self.valores.get(&etiqueta)?.get(cual).copied()
    }
}

struct Indice {
    entradas: Vec<Entrada>,
    /// Los textos, por su sitio.
    textos: HashMap<u32, Vec<u8>>,
}

fn variable(b: &[u8], i: &mut usize) -> u32 {
    let mut n = 0_u32;
    for _ in 0..4 {
        let Some(x) = b.get(*i) else { break };
        *i += 1;
        n = (n << 7) | u32::from(x & 0x7f);
        if x & 0x80 != 0 {
            break;
        }
    }
    n
}

fn indice(p: &Palm<'_>, desde: usize) -> Res<Indice> {
    let c = p.trozo(desde)?;
    if !c.starts_with(b"INDX") {
        return Err(Falla::Danado);
    }
    let (largo, cuantos) = (u32_de(c, 4)? as usize, u32_de(c, 24)? as usize);
    let con_textos = u32_de(c, 52)? as usize;
    let t = c.get(largo..).ok_or(Falla::Danado)?;
    if !t.starts_with(b"TAGX") {
        return Err(Falla::Danado);
    }
    let (fin, controles) = (u32_de(t, 4)? as usize, u32_de(t, 8)? as usize);
    let etiquetas: Vec<[u8; 4]> = t.get(12..fin).ok_or(Falla::Danado)?.as_chunks().0.to_vec();
    let mut hay = Indice {
        entradas: Vec::new(),
        textos: HashMap::new(),
    };
    if cuantos > MAX_TROZOS || con_textos > MAX_TROZOS || controles > 64 {
        return Err(Falla::Danado);
    }
    for n in 0..con_textos {
        let Ok(b) = p.trozo(desde + cuantos + 1 + n) else {
            break;
        };
        let mut i = 0;
        while i < b.len() {
            let donde = i;
            let mide = variable(b, &mut i) as usize;
            let Some(dicho) = b.get(i..i + mide) else {
                break;
            };
            i += mide;
            hay.textos
                .insert((n as u32) * 0x1_0000 + donde as u32, dicho.to_vec());
            if hay.textos.len() > MAX_ENTRADAS {
                return Err(Falla::Demasiado);
            }
        }
    }
    for n in 0..cuantos {
        let b = p.trozo(desde + 1 + n)?;
        let (idxt, suyas) = (u32_de(b, 20)? as usize, u32_de(b, 24)? as usize);
        for j in 0..suyas {
            if hay.entradas.len() >= MAX_ENTRADAS {
                return Err(Falla::Demasiado);
            }
            let donde = usize::from(u16_de(b, idxt.saturating_add(4 + j * 2))?);
            let mide = usize::from(*b.get(donde).ok_or(Falla::Danado)?);
            let nombre = b
                .get(donde + 1..donde + 1 + mide)
                .ok_or(Falla::Danado)?
                .to_vec();
            hay.entradas.push(Entrada {
                nombre,
                valores: valores(b, donde + 1 + mide, controles, &etiquetas),
            });
        }
    }
    Ok(hay)
}

fn valores(
    b: &[u8],
    desde: usize,
    controles: usize,
    etiquetas: &[[u8; 4]],
) -> HashMap<u8, Vec<u32>> {
    enum Cuantos {
        Veces(usize),
        Bytes(usize),
    }
    let mut i = desde + controles;
    let mut control = desde;
    let mut pendientes = Vec::new();
    for [etiqueta, por_vez, mascara, fin] in etiquetas {
        if fin & 1 != 0 {
            control += 1;
            continue;
        }
        let puesto = b.get(control).copied().unwrap_or(0) & mascara;
        if puesto == 0 {
            continue;
        }
        let cuantos = if puesto == *mascara && mascara.count_ones() > 1 {
            Cuantos::Bytes(variable(b, &mut i) as usize)
        } else {
            Cuantos::Veces(usize::from(puesto >> mascara.trailing_zeros()) * usize::from(*por_vez))
        };
        pendientes.push((*etiqueta, cuantos));
    }
    let mut hay = HashMap::new();
    for (etiqueta, cuantos) in pendientes {
        let mut suyos = Vec::new();
        match cuantos {
            Cuantos::Veces(n) => {
                for _ in 0..n {
                    suyos.push(variable(b, &mut i));
                }
            }
            Cuantos::Bytes(n) => {
                let fin = i.saturating_add(n).min(b.len());
                while i < fin {
                    suyos.push(variable(b, &mut i));
                }
            }
        }
        hay.insert(etiqueta, suyos);
    }
    hay
}

/// Un número en base 32, como los escribe KF8: 0-9 y A-V.
fn base32(b: &str) -> Option<usize> {
    usize::from_str_radix(b, 32).ok()
}

/// Mete en el marcado una señal en cada sitio al que se va por su byte. Si cae dentro de una etiqueta o de
/// una letra, se adelanta hasta donde empieza.
fn con_senales(b: &[u8], sitios: &BTreeSet<usize>) -> Vec<u8> {
    let mut sale = Vec::with_capacity(b.len() + sitios.len() * 32);
    let mut esperan = sitios.iter().copied().peekable();
    let mut i = 0;
    while i < b.len() {
        let fin = if b[i] == b'<' {
            b[i..]
                .iter()
                .position(|x| *x == b'>')
                .map_or(b.len(), |n| i + n + 1)
        } else {
            let mut fin = i + 1;
            while b.get(fin).is_some_and(|x| x & 0xc0 == 0x80) {
                fin += 1;
            }
            fin
        };
        while let Some(s) = esperan.next_if(|s| *s < fin) {
            sale.extend_from_slice(format!("<a id=\"byte{s}\"></a>").as_bytes());
        }
        sale.extend_from_slice(&b[i..fin]);
        i = fin;
    }
    for s in esperan {
        sale.extend_from_slice(format!("<a id=\"byte{s}\"></a>").as_bytes());
    }
    sale
}

/// Una parte del libro, con el sitio que ocupa en el texto entero.
struct Parte {
    desde: usize,
    marcado: Vec<u8>,
}

pub(crate) fn leer(b: &[u8]) -> Res<Libro> {
    let p = Palm::abrir(b)?;
    let vieja = Cabecera::leer(&p, 0)?;
    let fichas = vieja.fichas();
    let numero = |cual: u32| {
        fichas
            .get(&cual)
            .and_then(|f| u32_de(f[0], 0).ok())
            .filter(|n| *n != NADA)
            .map(|n| n as usize)
    };
    // Las imágenes son las mismas para los dos libros y las sitúa la cabecera antigua.
    let imagenes = vieja.apunta(108);
    let nueva = if vieja.version >= 8 {
        None
    } else {
        numero(121)
            .and_then(|n| Cabecera::leer(&p, n).ok())
            .filter(|c| c.version >= 8)
    };
    let c = nueva.as_ref().unwrap_or(&vieja);
    let mut libro = Libro {
        formato: if c.version >= 8 { "AZW3" } else { "MOBI" }.to_owned(),
        ..Libro::default()
    };
    datos(&vieja, &fichas, &mut libro);

    let mut cual_es = HashMap::new();
    if let Some(desde) = imagenes {
        for i in desde..p.cuantos() {
            let trozo = p.trozo(i)?;
            if trozo.starts_with(b"BOUNDARY") {
                break;
            }
            let cabeza = &trozo[..trozo.len().min(imagen::CABECERA)];
            if let Some(medida) = imagen::medida(cabeza) {
                cual_es.insert(i - desde + 1, libro.recursos.len() as u32);
                libro.recursos.push(Recurso {
                    nombre: i.to_string(),
                    medida: Some(medida),
                });
            }
        }
        libro.portada = numero(201).and_then(|n| cual_es.get(&(n + 1)).copied());
    }

    let cuerpo = c.cuerpo(&p)?;
    let mut hojas = Hojas::default();
    let (partes, trozos) = if c.version >= 8 {
        montar(&p, c, &cuerpo, &mut hojas)?
    } else {
        (por_saltos(cuerpo), Vec::new())
    };

    // A dónde lleva una dirección de las suyas, en bytes del texto.
    let byte_de = |cita: &str| -> Option<usize> {
        if let Some(n) = cita.strip_prefix("filepos:") {
            return n.trim().parse().ok();
        }
        let resto = cita.strip_prefix("kindle:pos:fid:")?;
        let (cual, lejos) = resto.split_once(":off:")?;
        let trozo: &usize = trozos.get(base32(cual)?)?;
        trozo.checked_add(base32(lejos.get(..10).unwrap_or(lejos))?)
    };
    let ncx = c.apunta(244).and_then(|n| indice(&p, c.base + n).ok());
    let puntos: Vec<(String, u8, usize)> = ncx
        .iter()
        .flat_map(|i| i.entradas.iter().map(move |e| (i, e)))
        .filter_map(|(i, e)| {
            let titulo = c.texto(i.textos.get(&e.valor(3, 0)?)?);
            let byte = match (e.valor(6, 0), e.valor(6, 1)) {
                (Some(cual), Some(lejos)) => {
                    trozos.get(cual as usize)?.checked_add(lejos as usize)?
                }
                _ => e.valor(1, 0)? as usize,
            };
            let nivel = e.valor(4, 0).unwrap_or(0).min(8) as u8;
            Some((una_linea(&sin_etiquetas(&titulo)), nivel, byte))
        })
        .filter(|(titulo, ..)| !titulo.is_empty())
        .collect();

    let mut sitios: BTreeSet<usize> = puntos.iter().map(|p| p.2).collect();
    for parte in &partes {
        citas(&parte.marcado, &byte_de, &mut sitios);
    }

    let mut anclas: HashMap<String, Sitio> = HashMap::new();
    for parte in &partes {
        let fin = parte.desde + parte.marcado.len();
        let suyos: BTreeSet<usize> = sitios
            .range(parte.desde..fin.max(parte.desde + 1))
            .map(|s| s - parte.desde)
            .collect();
        let marcado = c.texto(&con_senales(&parte.marcado, &suyos));
        let mut imagen = |cita: &str| {
            let n = if let Some(n) = cita.strip_prefix("recindex:") {
                n.trim().parse().ok()?
            } else {
                let resto = cita.strip_prefix("kindle:embed:")?;
                base32(resto.split('?').next()?)?
            };
            cual_es.get(&n).copied()
        };
        let mut obra = Obra::default();
        html::leer(
            &marcado,
            &mut Entorno {
                hojas: &hojas,
                imagen: &mut imagen,
                dibujo: None,
                medio: None,
            },
            &mut obra,
        );
        let obra = obra.acabar();
        let capitulo = libro.capitulos.len() as u32;
        let ultimo = (obra.bloques.len() as u32).saturating_sub(1);
        for Ancla {
            nombre,
            bloque,
            byte,
        } in obra.anclas
        {
            // Las señales de esta parte cuentan desde su principio.
            let nombre = match nombre
                .strip_prefix("byte")
                .and_then(|n| n.parse::<usize>().ok())
            {
                Some(n) => format!("byte{}", n + parte.desde),
                None => continue,
            };
            anclas.insert(
                nombre,
                Sitio {
                    capitulo,
                    bloque: bloque.min(ultimo),
                    byte: if bloque > ultimo { 0 } else { byte },
                },
            );
        }
        if !obra.bloques.is_empty() {
            libro.capitulos.push(Capitulo {
                bloques: obra.bloques,
            });
        }
    }
    if libro.vacio() {
        return Err(Falla::Vacio);
    }
    let ultimo = libro.capitulos.len() as u32 - 1;
    let sitio_de = |byte: usize| {
        anclas.get(&format!("byte{byte}")).map(|s| Sitio {
            capitulo: s.capitulo.min(ultimo),
            ..*s
        })
    };
    for capitulo in &mut libro.capitulos {
        for bloque in &mut capitulo.bloques {
            let Bloque::Parrafo(p) = bloque else { continue };
            p.enlaces.retain_mut(|e| {
                let Destino::Fuera(cita) = &e.destino else {
                    return true;
                };
                if let Some(sitio) = byte_de(cita).and_then(sitio_de) {
                    e.destino = Destino::Dentro(sitio);
                    return true;
                }
                e.nota = false;
                ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|s| cita.starts_with(s))
            });
        }
    }
    libro.indice = puntos
        .into_iter()
        .filter_map(|(titulo, nivel, byte)| {
            Some(Punto {
                titulo,
                nivel,
                sitio: sitio_de(byte)?,
            })
        })
        .collect();
    if libro.indice.is_empty() {
        libro.indice_de_titulos();
    }
    Ok(libro)
}

pub(crate) fn recurso(b: &[u8], nombre: &str) -> Res<Vec<u8>> {
    let cual = nombre.parse().map_err(|_| Falla::NoEs)?;
    Ok(Palm::abrir(b)?.trozo(cual)?.to_vec())
}

fn datos(c: &Cabecera<'_>, fichas: &HashMap<u32, Vec<&[u8]>>, libro: &mut Libro) {
    let dicho = |cual: u32| {
        fichas
            .get(&cual)
            .map(|f| una_linea(&c.texto(f[0])))
            .filter(|t| !t.is_empty())
    };
    libro.titulo = dicho(503).or_else(|| {
        let (de, largo) = (
            u32_de(c.b, 84).ok()? as usize,
            u32_de(c.b, 88).ok()? as usize,
        );
        let nombre = c.b.get(de..de.checked_add(largo)?)?;
        (c.largo > 0 && largo > 0).then(|| una_linea(&c.texto(nombre)))
    });
    libro.autores = fichas
        .get(&100)
        .into_iter()
        .flatten()
        .take(50)
        .map(|b| una_linea(&c.texto(b)))
        .filter(|t| !t.is_empty())
        .collect();
    libro.editorial = dicho(101);
    libro.resumen = dicho(103).map(|t| sin_etiquetas(&t));
    libro.fecha = dicho(106);
    libro.idioma = dicho(524).or_else(|| {
        let suyo = match u32_de(c.b, 92).ok()? & 0xff {
            7 => "de",
            9 => "en",
            10 => "es",
            12 => "fr",
            16 => "it",
            22 => "pt",
            3 => "ca",
            _ => return None,
        };
        Some(suyo.to_owned())
    });
}

/// Los libros antiguos son una sola página larga con señales de «página nueva».
fn por_saltos(cuerpo: Vec<u8>) -> Vec<Parte> {
    const SENAL: &[u8] = b"<mbp:pagebreak";
    let mut cortes = vec![0];
    let mut i = 0;
    while let Some(n) = cuerpo[i..].iter().position(|b| *b == b'<') {
        i += n;
        if cuerpo
            .get(i..i + SENAL.len())
            .is_some_and(|e| e.eq_ignore_ascii_case(SENAL))
            && cortes.len() < MAX_TROZOS
        {
            cortes.push(i);
        }
        i += 1;
    }
    cortes.push(cuerpo.len());
    cortes
        .windows(2)
        .filter(|c| c[1] > c[0])
        .map(|c| Parte {
            desde: c[0],
            marcado: cuerpo[c[0]..c[1]].to_vec(),
        })
        .collect()
}

/// Vuelve a montar las páginas de un KF8: cada una es un esqueleto en el que se encajan sus trozos. Da
/// también dónde empieza cada trozo, que es a lo que apuntan los enlaces.
fn montar(
    p: &Palm<'_>,
    c: &Cabecera<'_>,
    cuerpo: &[u8],
    hojas: &mut Hojas,
) -> Res<(Vec<Parte>, Vec<usize>)> {
    // El texto va primero, y detrás las hojas de estilo.
    let mut flujos = Vec::new();
    if let Some(n) = c.apunta(192)
        && let Ok(f) = p.trozo(c.base + n)
        && f.starts_with(b"FDST")
    {
        for i in 0..(u32_de(f, 8)? as usize).min(MAX_TROZOS) {
            let (de, a) = (
                u32_de(f, 12 + i * 8)? as usize,
                u32_de(f, 16 + i * 8)? as usize,
            );
            flujos.push(cuerpo.get(de..a.min(cuerpo.len())).ok_or(Falla::Danado)?);
        }
    }
    for flujo in flujos.iter().skip(1) {
        // También puede ser un dibujo: ese no lleva llaves.
        let texto = String::from_utf8_lossy(flujo);
        if !texto.trim_start().starts_with('<') {
            hojas.sumar(&texto);
        }
    }
    let texto = flujos.first().copied().unwrap_or(cuerpo);
    let suyo = |n: usize| {
        c.apunta(n)
            .ok_or(Falla::Danado)
            .and_then(|n| indice(p, c.base + n))
    };
    let Ok(esqueletos) = suyo(252) else {
        return Ok((
            vec![Parte {
                desde: 0,
                marcado: texto.to_vec(),
            }],
            Vec::new(),
        ));
    };
    let trozos = suyo(248)?;
    let donde: Vec<usize> = trozos
        .entradas
        .iter()
        .map(|t| {
            std::str::from_utf8(&t.nombre)
                .ok()
                .and_then(|n| n.parse().ok())
                .ok_or(Falla::Danado)
        })
        .collect::<Res<_>>()?;
    let mut partes = Vec::new();
    let mut va = 0_usize;
    for e in &esqueletos.entradas {
        let cuantos = e.valor(1, 0).ok_or(Falla::Danado)? as usize;
        let (desde, largo) = (
            e.valor(6, 0).ok_or(Falla::Danado)? as usize,
            e.valor(6, 1).ok_or(Falla::Danado)? as usize,
        );
        let mut i = desde.checked_add(largo).ok_or(Falla::Danado)?;
        let mut pagina = texto.get(desde..i).ok_or(Falla::Danado)?.to_vec();
        for t in va..va.saturating_add(cuantos).min(trozos.entradas.len()) {
            let mide = trozos.entradas[t].valor(6, 1).ok_or(Falla::Danado)? as usize;
            let trozo = texto
                .get(i..i.checked_add(mide).ok_or(Falla::Danado)?)
                .ok_or(Falla::Danado)?;
            let encaja = donde[t].checked_sub(desde).ok_or(Falla::Danado)?;
            if encaja > pagina.len() {
                return Err(Falla::Danado);
            }
            pagina.splice(encaja..encaja, trozo.iter().copied());
            i += mide;
        }
        va = va.saturating_add(cuantos);
        partes.push(Parte {
            desde,
            marcado: pagina,
        });
    }
    Ok((partes, donde))
}

/// Apunta todos los sitios a los que se enlaza desde aquí.
fn citas(b: &[u8], byte_de: &impl Fn(&str) -> Option<usize>, sitios: &mut BTreeSet<usize>) {
    let marcado = String::from_utf8_lossy(b);
    for pieza in html::Piezas::de(&marcado) {
        if let html::Pieza::Abre {
            nombre, atributos, ..
        } = pieza
            && nombre == "a"
            && let Some(cita) = html::destino(atributos)
            && let Some(byte) = byte_de(&cita)
            && sitios.len() < MAX_ENTRADAS
        {
            sitios.insert(byte);
        }
    }
}

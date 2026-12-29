//! RTF: el texto con sus cursivas, sus párrafos y sus imágenes.

use encoding_rs::{Encoding, WINDOWS_1252};

use crate::imagen;
use crate::modelo::{Alinea, Clase, Libro, Recurso, estilo, una_linea};
use crate::obra::Obra;
use crate::{Falla, Res, texto};

const MAX_HONDO: usize = 500;
const MAX_IMAGENES: usize = 2000;

/// Grupos que no son texto del documento.
const APARTE: [&str; 22] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "listtable",
    "listoverridetable",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "generator",
    "rsidtbl",
    "themedata",
    "datastore",
    "latentstyles",
    "xmlnstbl",
    "fldinst",
    "filetbl",
    "nonshppict",
];

#[derive(Clone, Debug)]
struct Grupo {
    como: u8,
    oculto: bool,
    /// Bytes que siguen a un `\u`, para los que no saben de Unicode.
    salta: usize,
    destino: Destino,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destino {
    Texto,
    Titulo,
    Autor,
    Imagen,
}

struct Lector<'a> {
    b: &'a [u8],
    i: usize,
    como_escribe: &'static Encoding,
    /// Letras de fuera de ASCII a la espera: en chino o japonés, cada una son dos.
    sueltas: Vec<u8>,
    saltar: usize,
    alto: Option<u32>,
}

enum Cosa<'a> {
    Abre,
    Cierra,
    Orden(&'a str, Option<i32>),
    Byte(u8),
    /// Tras `\bin`, bytes que no son RTF.
    Fin,
}

impl<'a> Lector<'a> {
    fn cosa(&mut self) -> Cosa<'a> {
        loop {
            let Some(b) = self.b.get(self.i).copied() else {
                return Cosa::Fin;
            };
            self.i += 1;
            match b {
                b'{' => return Cosa::Abre,
                b'}' => return Cosa::Cierra,
                b'\r' | b'\n' => {}
                b'\\' => {
                    let desde = self.i;
                    while self.b.get(self.i).is_some_and(u8::is_ascii_alphabetic) {
                        self.i += 1;
                    }
                    if self.i == desde {
                        let Some(signo) = self.b.get(self.i).copied() else {
                            return Cosa::Fin;
                        };
                        self.i += 1;
                        match signo {
                            b'\'' => {
                                let n = self
                                    .b
                                    .get(self.i..self.i + 2)
                                    .and_then(|h| std::str::from_utf8(h).ok())
                                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                                self.i += 2;
                                if let Some(n) = n {
                                    return Cosa::Byte(n);
                                }
                            }
                            b'~' => return Cosa::Orden("~", None),
                            b'*' => return Cosa::Orden("*", None),
                            b'_' => return Cosa::Byte(b'-'),
                            b'\\' | b'{' | b'}' => return Cosa::Byte(signo),
                            b'\r' | b'\n' => return Cosa::Orden("par", None),
                            _ => {}
                        }
                        continue;
                    }
                    let nombre = std::str::from_utf8(&self.b[desde..self.i]).unwrap_or_default();
                    let numero = self.i;
                    if self.b.get(self.i) == Some(&b'-') {
                        self.i += 1;
                    }
                    while self.b.get(self.i).is_some_and(u8::is_ascii_digit) && self.i - numero < 11
                    {
                        self.i += 1;
                    }
                    let n = std::str::from_utf8(&self.b[numero..self.i])
                        .ok()
                        .and_then(|n| n.parse().ok());
                    if self.b.get(self.i) == Some(&b' ') {
                        self.i += 1;
                    }
                    if nombre == "bin" {
                        self.i = self
                            .i
                            .saturating_add(usize::try_from(n.unwrap_or(0)).unwrap_or(0));
                        continue;
                    }
                    return Cosa::Orden(nombre, n);
                }
                b => return Cosa::Byte(b),
            }
        }
    }

    fn vaciar(&mut self, donde: &mut String) {
        if !self.sueltas.is_empty() {
            let (dicho, _) = self.como_escribe.decode_without_bom_handling(&self.sueltas);
            donde.push_str(&dicho);
            self.sueltas.clear();
        }
    }
}

pub(crate) fn leer(b: &[u8]) -> Res<Libro> {
    let mut libro = Libro {
        formato: "Texto con formato (RTF)".to_owned(),
        ..Libro::default()
    };
    let mut obra = Obra::default();
    recorrer(b, &mut libro, &mut obra, None)?;
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

pub(crate) fn recurso(b: &[u8], nombre: &str) -> Res<Vec<u8>> {
    let cual = nombre.parse().map_err(|_| Falla::NoEs)?;
    let mut libro = Libro::default();
    recorrer(b, &mut libro, &mut Obra::default(), Some(cual))?.ok_or(Falla::NoEs)
}

/// Lee el documento o, con `busca`, solo llega a esa imagen y la devuelve.
fn recorrer(
    b: &[u8],
    libro: &mut Libro,
    obra: &mut Obra,
    busca: Option<usize>,
) -> Res<Option<Vec<u8>>> {
    let mut l = Lector {
        b,
        i: 0,
        como_escribe: WINDOWS_1252,
        sueltas: Vec::new(),
        saltar: 0,
        alto: None,
    };
    let mut pila = vec![Grupo {
        como: 0,
        oculto: false,
        salta: 1,
        destino: Destino::Texto,
    }];
    let mut texto = String::new();
    let mut imagen = String::new();
    let mut recien_abierto = false;
    let mut aparte = false;
    let mut titulo: Option<u8> = None;
    let mut en_tabla = false;
    loop {
        let cosa = l.cosa();
        let abierto = std::mem::replace(&mut recien_abierto, matches!(cosa, Cosa::Abre));
        let g = pila.last_mut().ok_or(Falla::Danado)?;
        if let Cosa::Byte(b) = cosa {
            if l.saltar > 0 {
                l.saltar -= 1;
            } else if g.destino == Destino::Imagen {
                if imagen.len() < 128 << 20 {
                    imagen.push(b as char);
                }
            } else if !g.oculto {
                if b < 0x80 && l.sueltas.is_empty() {
                    texto.push(b as char);
                } else {
                    l.sueltas.push(b);
                    // La segunda mitad de una letra de dos bytes puede ser ASCII.
                    if l.como_escribe.is_single_byte() || l.sueltas.len() == 2 {
                        l.vaciar(&mut texto);
                    }
                }
            }
            continue;
        }
        l.vaciar(&mut texto);
        // Lo que se llevaba escrito es del estilo de antes.
        if !matches!(cosa, Cosa::Orden("u", _)) && !texto.is_empty() {
            match g.destino {
                Destino::Texto => obra.escribir(&texto, g.como, true),
                Destino::Titulo => libro.titulo = Some(una_linea(&texto)),
                Destino::Autor => libro.autores = vec![una_linea(&texto)],
                Destino::Imagen => {}
            }
            texto.clear();
        }
        match cosa {
            Cosa::Fin => break,
            Cosa::Abre => {
                if pila.len() >= MAX_HONDO {
                    return Err(Falla::Danado);
                }
                let nuevo = pila[pila.len() - 1].clone();
                pila.push(nuevo);
                l.saltar = 0;
            }
            Cosa::Cierra => {
                let era = pila.pop().ok_or(Falla::Danado)?;
                if era.destino == Destino::Imagen
                    && pila.last().is_some_and(|g| g.destino != Destino::Imagen)
                    && !era.oculto
                {
                    let bytes = hexadecimal(&imagen);
                    imagen.clear();
                    if let Some(medida) = imagen::medida(&bytes)
                        && libro.recursos.len() < MAX_IMAGENES
                    {
                        let n = libro.recursos.len();
                        if busca == Some(n) {
                            return Ok(Some(bytes));
                        }
                        libro.recursos.push(Recurso {
                            nombre: n.to_string(),
                            medida: Some(medida),
                        });
                        obra.imagen(n as u32, String::new());
                    }
                }
                l.saltar = 0;
                if pila.is_empty() {
                    break;
                }
            }
            Cosa::Orden(nombre, n) => {
                if abierto && (aparte || APARTE.contains(&nombre)) {
                    g.oculto = !matches!(nombre, "shppict") || g.oculto;
                }
                aparte = false;
                let si = n != Some(0);
                let mut letra = |bit: u8| {
                    if si {
                        g.como |= bit;
                    } else {
                        g.como &= !bit;
                    }
                };
                match nombre {
                    // Con esto delante, quien no conozca el grupo se lo salta.
                    "*" => {
                        aparte = true;
                        recien_abierto = true;
                    }
                    "ansicpg" => {
                        let etiqueta = format!("windows-{}", n.unwrap_or(1252));
                        l.como_escribe = match n {
                            Some(932) => encoding_rs::SHIFT_JIS,
                            Some(936) => encoding_rs::GBK,
                            Some(949) => encoding_rs::EUC_KR,
                            Some(950) => encoding_rs::BIG5,
                            Some(65001) => encoding_rs::UTF_8,
                            _ => Encoding::for_label(etiqueta.as_bytes()).unwrap_or(WINDOWS_1252),
                        };
                    }
                    "mac" => l.como_escribe = encoding_rs::MACINTOSH,
                    "uc" => g.salta = usize::try_from(n.unwrap_or(1)).unwrap_or(1).min(16),
                    "u" => {
                        let unidad = n.unwrap_or(0) as u32 & 0xffff;
                        l.saltar = g.salta;
                        let letra = match (l.alto.take(), unidad) {
                            (_, 0xd800..=0xdbff) => {
                                l.alto = Some(unidad);
                                None
                            }
                            (Some(alto), 0xdc00..=0xdfff) => char::from_u32(
                                0x10000 + ((alto - 0xd800) << 10) + (unidad - 0xdc00),
                            ),
                            (_, u) => char::from_u32(u),
                        };
                        if !g.oculto {
                            texto.extend(letra);
                        }
                    }
                    "b" => letra(estilo::NEGRITA),
                    "i" => letra(estilo::CURSIVA),
                    "ul" => letra(estilo::SUBRAYADO),
                    "strike" => letra(estilo::TACHADO),
                    "super" => letra(estilo::SUBIDO),
                    "sub" => letra(estilo::BAJADO),
                    "ulnone" => g.como &= !estilo::SUBRAYADO,
                    "nosupersub" => g.como &= !(estilo::SUBIDO | estilo::BAJADO),
                    "plain" => g.como = 0,
                    "v" => g.oculto = si,
                    "pict" => g.destino = Destino::Imagen,
                    "info" => {}
                    "title" if g.destino == Destino::Texto && abierto => {
                        g.destino = Destino::Titulo
                    }
                    "author" if abierto => g.destino = Destino::Autor,
                    _ if g.oculto => {}
                    "par" | "sect" => {
                        if let Some(n) = titulo {
                            obra.como(Clase::Titulo(n), Alinea::Suya);
                        }
                        obra.cortar();
                    }
                    "pard" => {
                        titulo = None;
                        obra.como(Clase::Normal, Alinea::Suya);
                    }
                    "outlinelevel" => {
                        titulo = n.and_then(|n| u8::try_from(n + 1).ok()).filter(|n| *n <= 6);
                        if let Some(n) = titulo {
                            obra.como(Clase::Titulo(n), Alinea::Suya);
                        }
                    }
                    "qc" => obra.como(titulo.map_or(Clase::Normal, Clase::Titulo), Alinea::Centro),
                    "qr" => obra.como(titulo.map_or(Clase::Normal, Clase::Titulo), Alinea::Final),
                    "page" | "pagebb" => obra.salto_de_pagina(),
                    "line" => obra.linea(),
                    "trowd" if !en_tabla => {
                        en_tabla = true;
                        obra.abrir_tabla();
                        obra.fila();
                        obra.abrir_celda(false, 1);
                    }
                    "cell" if en_tabla => obra.abrir_celda(false, 1),
                    "row" if en_tabla => {
                        obra.fila();
                        obra.abrir_celda(false, 1);
                    }
                    "tab" => texto.push('\t'),
                    "~" => texto.push('\u{a0}'),
                    "emdash" => texto.push('—'),
                    "endash" => texto.push('–'),
                    "lquote" => texto.push('‘'),
                    "rquote" => texto.push('’'),
                    "ldblquote" => texto.push('“'),
                    "rdblquote" => texto.push('”'),
                    "bullet" => texto.push('•'),
                    _ => {}
                }
                // La tabla acaba con el primer párrafo que no es suyo.
                if nombre == "pard" && en_tabla {
                    let sigue = b[l.i..b.len().min(l.i + 200)]
                        .windows(6)
                        .any(|v| v == b"\\intbl");
                    if !sigue {
                        en_tabla = false;
                        obra.cerrar_tabla();
                    }
                }
            }
            Cosa::Byte(_) => {}
        }
    }
    Ok(None)
}

fn hexadecimal(texto: &str) -> Vec<u8> {
    let cifras: Vec<u8> = texto
        .bytes()
        .filter_map(|b| (b as char).to_digit(16).map(|n| n as u8))
        .collect();
    let (pares, _) = cifras.as_chunks::<2>();
    pares.iter().map(|[a, b]| (a << 4) | b).collect()
}

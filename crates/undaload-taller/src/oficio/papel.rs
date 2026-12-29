//! Lo que hay en un PDF además de su dibujo, con PDFKit: texto con el sitio de cada letra, índice, enlaces y
//! notas que se añaden en una copia. Sus guiones no se ejecutan y sus enlaces no se abren: solo se cuentan.

use std::borrow::Cow;
use std::fs::File;
use std::io::Write as _;
use std::os::fd::AsRawFd as _;

use rune_objc::app_kit::NSColor;
use rune_objc::cf::NSString;
use rune_objc::core_graphics::CGContext;
use rune_objc::foundation::{NSArray, NSData, NSDictionary, NSURL, NSValue};
use rune_objc::runtime::{BOOL, CGPoint, CGRect, NSRange, objc_bool};
use rune_objc::{AnyObject, Retained, autoreleasepool, class, msg_send};

use super::Paro;
use super::mapa::rect;
use super::sistema::CGContextFillRect;
use super::{casillas, formulario};
use crate::mensajes::{
    ComoMarca, DatosPdf, EnlacePdf, Fallo, IrPdf, MarcaPdf, PaginaPdf, PuntoPdf, Rellenos,
};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// Letras de una página: más no las lee nadie.
const MAX_LETRAS: usize = 200_000;
const MAX_PUNTOS: usize = 20_000;
const MAX_HONDO: u8 = 16;
const MAX_ENLACES: usize = 5000;
/// Letras que se leen de una nota, y de todas las de una página.
const MAX_NOTA: usize = 4000;
const MAX_NOTAS: usize = 400_000;
/// Y las de sus campos, con sus opciones.
const MAX_CAMPOS: usize = 2_000_000;
/// `kPDFDisplayBoxCropBox`.
const RECORTADA: isize = 1;

/// Un archivo puesto en memoria sin leerlo entero.
struct Puesto {
    donde: *mut libc::c_void,
    mide: usize,
}

impl Puesto {
    fn nuevo(archivo: &File) -> Result<Self, Fallo> {
        let mide = archivo.metadata().map_err(|_| Fallo::Danado)?.len() as usize;
        if mide == 0 {
            return Err(Fallo::Danado);
        }
        // SAFETY: se pide memoria nueva, de solo lectura y privada, sobre un archivo abierto.
        let donde = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                mide,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                archivo.as_raw_fd(),
                0,
            )
        };
        if donde == libc::MAP_FAILED {
            return Err(Fallo::Demasiado);
        }
        Ok(Self { donde, mide })
    }
}

impl Drop for Puesto {
    fn drop(&mut self) {
        // SAFETY: es lo que devolvió `mmap`, y quien lo usaba ya se ha soltado.
        unsafe { libc::munmap(self.donde, self.mide) };
    }
}

pub(super) struct Papel {
    /// Va antes: se suelta antes que la memoria de la que lee.
    doc: Retained<AnyObject>,
    _puesto: Puesto,
}

// SAFETY: PDFKit no ata un documento a su hilo; quien lo tiene lo usa desde uno a la vez.
unsafe impl Send for Papel {}

/// Un objeto que presta otro, retenido mientras se usa.
pub(super) fn suyo(p: *mut AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: es nulo o un objeto vivo que acaba de devolver el sistema.
    unsafe { Retained::retain_raw(p) }
}

pub(super) fn texto(p: *mut AnyObject) -> String {
    // SAFETY: es nulo o un `NSString` vivo.
    unsafe { NSString::retain_ptr(p) }.map_or_else(String::new, |t| t.to_string_utf8())
}

fn es_de_formulario(nota: &AnyObject) -> bool {
    // SAFETY: es una `PDFAnnotation` viva.
    texto(unsafe { msg_send![nota, type] }) == "Widget"
}

/// Cómo se pasa de los puntos de una página a su sitio de cero a uno, de pie y con el cero arriba.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pie {
    caja: CGRect,
    cuartos: u8,
}

impl Pie {
    fn de(pagina: &AnyObject) -> Self {
        // SAFETY: es una `PDFPage` viva, y los dos métodos dan números.
        let (caja, giro): (CGRect, isize) = unsafe {
            (
                msg_send![pagina, boundsForBox: RECORTADA],
                msg_send![pagina, rotation],
            )
        };
        Self {
            caja,
            cuartos: (giro / 90).rem_euclid(4) as u8,
        }
    }

    fn punto(self, x: f64, y: f64) -> (f64, f64) {
        let u = (x - self.caja.origin.x) / self.caja.size.width;
        let v = (y - self.caja.origin.y) / self.caja.size.height;
        match self.cuartos {
            0 => (u, 1.0 - v),
            1 => (v, u),
            2 => (1.0 - u, v),
            _ => (1.0 - v, 1.0 - u),
        }
    }

    fn vuelta(self, x: f64, y: f64) -> (f64, f64) {
        let (u, v) = match self.cuartos {
            0 => (x, 1.0 - y),
            1 => (y, x),
            2 => (1.0 - x, y),
            _ => (1.0 - y, 1.0 - x),
        };
        (
            self.caja.origin.x + u * self.caja.size.width,
            self.caja.origin.y + v * self.caja.size.height,
        )
    }

    pub(super) fn a_uno(self, r: CGRect) -> [f32; 4] {
        let (x0, y0) = self.punto(r.origin.x, r.origin.y);
        let (x1, y1) = self.punto(r.origin.x + r.size.width, r.origin.y + r.size.height);
        let sano = |n: f64| {
            if n.is_finite() {
                n.clamp(-1.0, 2.0) as f32
            } else {
                0.0
            }
        };
        [
            sano(x0.min(x1)),
            sano(y0.min(y1)),
            sano((x1 - x0).abs()),
            sano((y1 - y0).abs()),
        ]
    }

    fn a_puntos(self, [x, y, w, h]: [f32; 4]) -> CGRect {
        let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
        let (a, b) = (self.vuelta(x, y), self.vuelta(x + w, y + h));
        rect(
            a.0.min(b.0),
            a.1.min(b.1),
            (a.0 - b.0).abs(),
            (a.1 - b.1).abs(),
        )
    }
}

impl Papel {
    pub fn abrir(archivo: &File, clave: &str) -> Result<Self, Fallo> {
        let puesto = Puesto::nuevo(archivo)?;
        autoreleasepool(|| {
            // SAFETY: la memoria vive tanto como el documento, que se suelta antes, y nadie la suelta por él.
            let doc = unsafe {
                let datos: *mut AnyObject = msg_send![
                    class!(NSData),
                    dataWithBytesNoCopy: puesto.donde,
                    length: puesto.mide,
                    freeWhenDone: objc_bool(false)
                ];
                let vacio: *mut AnyObject = msg_send![class!(PDFDocument), alloc];
                let doc: *mut AnyObject = msg_send![vacio, initWithData: datos];
                Retained::from_retained(doc)
            }
            .ok_or(Fallo::Danado)?;
            // SAFETY: el documento y la clave están vivos.
            let abierto = unsafe {
                let cerrado: BOOL = msg_send![&*doc, isLocked];
                if cerrado == objc_bool(false) {
                    true
                } else {
                    let clave = NSString::from_str(clave);
                    let bien: BOOL = msg_send![&*doc, unlockWithPassword: clave.as_objc_ptr()];
                    bien != objc_bool(false)
                }
            };
            if !abierto {
                return Err(Fallo::ConClave);
            }
            Ok(Self {
                doc,
                _puesto: puesto,
            })
        })
    }

    fn paginas(&self) -> usize {
        // SAFETY: el documento está vivo.
        unsafe { msg_send![&*self.doc, pageCount] }
    }

    fn hoja(&self, cual: usize) -> Result<Retained<AnyObject>, Fallo> {
        if cual >= self.paginas() {
            return Err(Fallo::NoEsta);
        }
        // SAFETY: el documento está vivo y la página existe.
        suyo(unsafe { msg_send![&*self.doc, pageAtIndex: cual] }).ok_or(Fallo::Danado)
    }

    /// A qué página lleva un destino, y a qué altura.
    fn destino(&self, d: *mut AnyObject) -> Option<IrPdf> {
        let d = suyo(d)?;
        // SAFETY: es un `PDFDestination` vivo; su página puede faltar.
        let (hoja, punto): (*mut AnyObject, CGPoint) =
            unsafe { (msg_send![&*d, page], msg_send![&*d, point]) };
        let hoja = suyo(hoja)?;
        // SAFETY: las dos cosas están vivas.
        let cual: usize = unsafe { msg_send![&*self.doc, indexForPage: &*hoja] };
        if cual >= self.paginas() {
            return None;
        }
        let y = Pie::de(&hoja).punto(punto.x, punto.y).1;
        Some(IrPdf {
            pagina: cual as u32,
            // «Donde estaba» se escribe con un número enorme.
            y: if (0.0..=1.0).contains(&y) {
                y as f32
            } else {
                0.0
            },
        })
    }

    pub fn datos(&self, paro: &Paro) -> Result<DatosPdf, Fallo> {
        autoreleasepool(|| {
            let mut datos = DatosPdf::default();
            // SAFETY: el documento está vivo; el diccionario puede faltar.
            let (atributos, copia): (*mut AnyObject, BOOL) = unsafe {
                (
                    msg_send![&*self.doc, documentAttributes],
                    msg_send![&*self.doc, allowsCopying],
                )
            };
            datos.se_copia = copia != objc_bool(false);
            if let Some(a) = suyo(atributos) {
                // SAFETY: `documentAttributes` es un diccionario.
                let a: Retained<NSDictionary> = unsafe { a.cast() };
                let dicho = |clave: &str| {
                    let valor = a.object_for_str_key(&NSString::from_str(clave))?;
                    // SAFETY: vivo; solo se lee si es un texto.
                    let es: BOOL = unsafe { msg_send![&*valor, isKindOfClass: class!(NSString)] };
                    let dicho = (es != objc_bool(false)).then(|| texto(valor.as_ptr()))?;
                    let dicho = dicho.trim().chars().take(1000).collect::<String>();
                    (!dicho.is_empty()).then_some(dicho)
                };
                datos.titulo = dicho("Title");
                datos.autor = dicho("Author");
                datos.tema = dicho("Subject");
                datos.hecho_con = dicho("Creator");
            }
            // SAFETY: el documento está vivo.
            let raiz = suyo(unsafe { msg_send![&*self.doc, outlineRoot] });
            if let Some(raiz) = raiz {
                self.ramas(&raiz, 0, &mut datos.indice, paro)?;
            }
            Ok(datos)
        })
    }

    fn ramas(
        &self,
        rama: &AnyObject,
        nivel: u8,
        indice: &mut Vec<PuntoPdf>,
        paro: &Paro,
    ) -> Result<(), Fallo> {
        paro.seguir()?;
        // SAFETY: es un `PDFOutline` vivo.
        let cuantas: usize = unsafe { msg_send![rama, numberOfChildren] };
        for i in 0..cuantas {
            if indice.len() >= MAX_PUNTOS {
                return Ok(());
            }
            // SAFETY: la rama está viva y el hijo existe.
            let Some(hijo) = suyo(unsafe { msg_send![rama, childAtIndex: i] }) else {
                continue;
            };
            // SAFETY: vivo; lo que le falte lo da nulo.
            let (titulo, destino): (*mut AnyObject, *mut AnyObject) =
                unsafe { (msg_send![&*hijo, label], msg_send![&*hijo, destination]) };
            let titulo: String = texto(titulo)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(400)
                .collect();
            if !titulo.is_empty() {
                indice.push(PuntoPdf {
                    titulo,
                    nivel,
                    ir: self.destino(destino),
                });
            }
            if nivel < MAX_HONDO {
                self.ramas(&hijo, nivel + 1, indice, paro)?;
            }
        }
        Ok(())
    }

    /// El texto de una página, con el sitio de cada letra, y sus enlaces.
    pub fn pagina(&self, cual: u32, paro: &Paro) -> Result<PaginaPdf, Fallo> {
        autoreleasepool(|| {
            let hoja = self.hoja(cual as usize)?;
            let pie = Pie::de(&hoja);
            // SAFETY: la página está viva; sin texto da nulo.
            let dicho = texto(unsafe { msg_send![&*hoja, string] });
            let mut sale = PaginaPdf::default();
            let mut i = 0_usize;
            for letra in dicho.chars() {
                if sale.letras.len() >= MAX_LETRAS {
                    break;
                }
                if sale.letras.len().is_multiple_of(2000) {
                    paro.seguir()?;
                }
                // `characterBoundsAtIndex:` no cuenta los saltos ni los espacios que PDFKit añade, y se
                // desplaza. Lo que selecciona un tramo del texto, en cambio, es siempre lo suyo.
                let caja = if letra.is_whitespace() {
                    CGRect::default()
                } else {
                    let tramo = NSRange {
                        location: i,
                        length: letra.len_utf16(),
                    };
                    // SAFETY: la página está viva; un tramo sin sitio da nulo.
                    suyo(unsafe { msg_send![&*hoja, selectionForRange: tramo] }).map_or_else(
                        CGRect::default,
                        // SAFETY: es una `PDFSelection` viva.
                        |s| unsafe { msg_send![&*s, boundsForPage: &*hoja] },
                    )
                };
                sale.texto.push(letra);
                sale.letras.push(if caja.size.width > 0.0 {
                    pie.a_uno(caja)
                } else {
                    [0.0; 4]
                });
                i += letra.len_utf16();
            }
            // SAFETY: la página está viva.
            let notas = suyo(unsafe { msg_send![&*hoja, annotations] });
            if let Some(notas) = notas {
                // SAFETY: `annotations` es una lista.
                let notas: Retained<NSArray> = unsafe { notas.cast() };
                let (mut letras, mut de_campos) = (0, 0);
                // SAFETY: el documento está vivo.
                let se_rellena: BOOL = unsafe { msg_send![&*self.doc, allowsFormFieldEntry] };
                for nota in notas.to_vec().into_iter().take(MAX_ENLACES) {
                    if es_de_formulario(&nota) {
                        if se_rellena != objc_bool(false) {
                            let suyo = formulario::campo(&nota, pie);
                            de_campos += suyo.as_ref().map_or(0, formulario::peso);
                            if de_campos > MAX_CAMPOS {
                                break;
                            }
                            sale.campos.extend(suyo);
                        }
                        continue;
                    }
                    let suyo = self.enlace(&nota, pie);
                    letras += suyo
                        .as_ref()
                        .and_then(|e| e.nota.as_ref())
                        .map_or(0, |(dice, _)| dice.len());
                    if letras > MAX_NOTAS {
                        break;
                    }
                    sale.enlaces.extend(suyo);
                }
            }
            Ok(sale)
        })
    }

    fn enlace(&self, nota: &AnyObject, pie: Pie) -> Option<EnlacePdf> {
        // SAFETY: es una `PDFAnnotation` viva; lo que le falte lo da nulo.
        let (tipo, caja, web, destino): (*mut AnyObject, CGRect, *mut AnyObject, *mut AnyObject) = unsafe {
            (
                msg_send![nota, type],
                msg_send![nota, bounds],
                msg_send![nota, URL],
                msg_send![nota, destination],
            )
        };
        let mut sale = EnlacePdf {
            caja: pie.a_uno(caja),
            ir: None,
            fuera: None,
            nota: None,
        };
        let tipo = texto(tipo);
        if tipo != "Link" {
            // La ventanita de una nota repite lo que dice la nota.
            if tipo == "Popup" {
                return None;
            }
            // SAFETY: como arriba.
            let (dice, quien) = unsafe { (msg_send![nota, contents], msg_send![nota, userName]) };
            let corto = |t: *mut AnyObject| -> Option<String> {
                let t = texto(t);
                let t: String = t.trim().chars().take(MAX_NOTA).collect();
                (!t.is_empty()).then_some(t)
            };
            sale.nota = Some((corto(dice)?, corto(quien)));
            return Some(sale);
        }
        sale.ir = self.destino(destino);
        if sale.ir.is_none() {
            // SAFETY: `URL` es un `NSURL`.
            let web: Retained<NSURL> = unsafe { suyo(web)?.cast() };
            let web = web.absolute_string()?.to_string_utf8();
            let vale = ["http://", "https://", "mailto:"]
                .iter()
                .any(|e| web.starts_with(e));
            if !vale || web.len() > 4000 {
                return None;
            }
            sale.fuera = Some(web);
        }
        Some(sale)
    }

    /// Pone en los campos de una página lo que diga `con`.
    pub fn rellenar(&self, cual: u32, con: &Rellenos) -> Result<(), Fallo> {
        autoreleasepool(|| self.poner_en(cual as usize, con, None))
    }

    fn poner_en(
        &self,
        cual: usize,
        con: &Rellenos,
        mut senales: Option<&mut Vec<bool>>,
    ) -> Result<(), Fallo> {
        let hoja = self.hoja(cual)?;
        let pie = Pie::de(&hoja);
        // SAFETY: la página está viva.
        let (notas, se_rellena): (*mut AnyObject, BOOL) = unsafe {
            (
                msg_send![&*hoja, annotations],
                msg_send![&*self.doc, allowsFormFieldEntry],
            )
        };
        let Some(notas) = suyo(notas).filter(|_| se_rellena != objc_bool(false)) else {
            return Ok(());
        };
        // SAFETY: `annotations` es una lista.
        let notas: Retained<NSArray> = unsafe { notas.cast() };
        for nota in notas.to_vec().into_iter().take(MAX_ENLACES) {
            if es_de_formulario(&nota) {
                formulario::rellenar(&nota, pie, con, senales.as_deref_mut());
            }
        }
        Ok(())
    }

    /// Pinta la página llenando `donde`, con lo que lleve encima.
    pub fn pintar(&self, cual: u32, c: &CGContext, donde: CGRect) -> Result<(), Fallo> {
        autoreleasepool(|| {
            let hoja = self.hoja(cual as usize)?;
            let Pie { caja, cuartos } = Pie::de(&hoja);
            let (ancho, alto) = if cuartos % 2 == 1 {
                (caja.size.height, caja.size.width)
            } else {
                (caja.size.width, caja.size.height)
            };
            if !(ancho >= 1.0 && alto >= 1.0) {
                return Err(Fallo::Danado);
            }
            c.save_gstate();
            c.set_rgb_fill_color(1.0, 1.0, 1.0, 1.0);
            // SAFETY: el contexto está vivo.
            unsafe { CGContextFillRect(c, donde) };
            c.translate_ctm(donde.origin.x, donde.origin.y);
            c.scale_ctm(donde.size.width / ancho, donde.size.height / alto);
            let suyo = std::ptr::from_ref(c).cast_mut().cast::<std::ffi::c_void>();
            // SAFETY: la página y el contexto están vivos.
            let () = unsafe { msg_send![&*hoja, drawWithBox: RECORTADA, toContext: suyo] };
            c.restore_gstate();
            c.flush();
            Ok(())
        })
    }

    /// Escribe en `destino` una copia con las marcas puestas y el formulario relleno. El original no se toca, y este
    /// documento, que se queda con ellos, no se vuelve a usar.
    pub fn anotar(
        self,
        marcas: &[MarcaPdf],
        con: &Rellenos,
        destino: &File,
        paro: &Paro,
    ) -> Result<(), Fallo> {
        autoreleasepool(|| {
            let mut casillas = Vec::new();
            if !con.is_empty() {
                for cual in 0..self.paginas() {
                    paro.seguir()?;
                    self.poner_en(cual, con, Some(&mut casillas))?;
                }
            }
            for marca in marcas {
                paro.seguir()?;
                self.poner(marca)?;
            }
            // SAFETY: el documento está vivo; si no puede escribirlo da nulo.
            let datos = suyo(unsafe { msg_send![&*self.doc, dataRepresentation] })
                .ok_or(Fallo::NoSeGuarda)?;
            // SAFETY: `dataRepresentation` es un `NSData`, que no cambia mientras se lee.
            let datos: Retained<NSData> = unsafe { datos.cast() };
            let mut destino = destino;
            // SAFETY: como arriba.
            let mut escrito = Cow::Borrowed(unsafe { datos.as_bytes() });
            if !casillas.is_empty() {
                let puestas = casillas::poner(escrito.into_owned(), &casillas);
                escrito = Cow::Owned(puestas.ok_or(Fallo::NoSeGuarda)?);
            }
            destino
                .write_all(&escrito)
                .and_then(|()| destino.sync_all())
                .map_err(|_| Fallo::NoSeGuarda)
        })
    }

    fn poner(&self, marca: &MarcaPdf) -> Result<(), Fallo> {
        let hoja = self.hoja(marca.pagina as usize)?;
        let pie = Pie::de(&hoja);
        let cajas: Vec<CGRect> = marca.cajas.iter().map(|c| pie.a_puntos(*c)).collect();
        let Some(primera) = cajas.first() else {
            return Ok(());
        };
        let mut toda = *primera;
        for c in &cajas[1..] {
            let (x0, y0) = (toda.origin.x.min(c.origin.x), toda.origin.y.min(c.origin.y));
            let x1 = (toda.origin.x + toda.size.width).max(c.origin.x + c.size.width);
            let y1 = (toda.origin.y + toda.size.height).max(c.origin.y + c.size.height);
            toda = rect(x0, y0, x1 - x0, y1 - y0);
        }
        let (tipo, toda) = match marca.como {
            ComoMarca::Resaltar => ("Highlight", toda),
            ComoMarca::Subrayar => ("Underline", toda),
            ComoMarca::Tachar => ("StrikeOut", toda),
            // El papelito mide siempre lo mismo.
            ComoMarca::Nota => (
                "Text",
                rect(
                    toda.origin.x,
                    toda.origin.y + toda.size.height - 20.0,
                    20.0,
                    20.0,
                ),
            ),
        };
        let tipo = NSString::from_str(tipo);
        // SAFETY: todo lo que se pasa está vivo; `initWithBounds:…` consume lo que da `alloc`.
        let nota = unsafe {
            let vacia: *mut AnyObject = msg_send![class!(PDFAnnotation), alloc];
            let nada: *const AnyObject = std::ptr::null();
            let nota: *mut AnyObject = msg_send![
                vacia,
                initWithBounds: toda,
                forType: tipo.as_objc_ptr(),
                withProperties: nada
            ];
            Retained::from_retained(nota)
        }
        .ok_or(Fallo::NoSeGuarda)?;
        let [r, g, b] = marca.color.map(f64::from);
        let color = NSColor::with_srgb(r, g, b, 1.0);
        // SAFETY: la nota, el color, el texto y la lista están vivos.
        unsafe {
            let () = msg_send![&*nota, setColor: color.as_objc_ptr()];
            if !marca.nota.is_empty() {
                let dicho = NSString::from_str(&marca.nota);
                let () = msg_send![&*nota, setContents: dicho.as_objc_ptr()];
            }
            if marca.como != ComoMarca::Nota {
                // Cada renglón son sus cuatro esquinas, contadas desde la de la marca.
                let esquinas: Vec<Retained<NSValue>> = cajas
                    .iter()
                    .flat_map(|c| {
                        let (x, y) = (c.origin.x - toda.origin.x, c.origin.y - toda.origin.y);
                        let (x1, y1) = (x + c.size.width, y + c.size.height);
                        [(x, y1), (x1, y1), (x, y), (x1, y)]
                    })
                    .map(|(x, y)| NSValue::with_point(CGPoint { x, y }))
                    .collect();
                let todas: Vec<*const AnyObject> = esquinas
                    .iter()
                    .map(|e| e.as_ptr().cast_const().cast())
                    .collect();
                let lista = NSArray::from_ptrs(&todas);
                let () = msg_send![&*nota, setQuadrilateralPoints: &*lista];
            }
            let () = msg_send![&*hoja, addAnnotation: &*nota];
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_va_vuelve_en_cualquier_postura() {
        let caja = rect(10.0, 20.0, 200.0, 400.0);
        for cuartos in 0..4 {
            let pie = Pie { caja, cuartos };
            let r = rect(30.0, 60.0, 50.0, 12.0);
            let v = pie.a_puntos(pie.a_uno(r));
            assert!(
                (v.origin.x - r.origin.x).abs() < 0.01 && (v.origin.y - r.origin.y).abs() < 0.01
            );
            assert!((v.size.width - r.size.width).abs() < 0.01, "{cuartos}");
        }
        // De pie: arriba a la izquierda es el cero.
        let arriba = Pie { caja, cuartos: 0 }.punto(10.0, 420.0);
        assert_eq!(arriba, (0.0, 0.0));
        // Girada un cuarto a la derecha, lo de arriba a la izquierda queda arriba a la derecha.
        assert_eq!(Pie { caja, cuartos: 1 }.punto(10.0, 420.0), (1.0, 0.0));
    }
}

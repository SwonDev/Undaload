//! De la página que deja la vista previa a un PDF, con WebKit: una hoja por diapositiva, o a lo largo si no las hay.
//! Sin guiones, sin guardar nada y con una regla que corta todo lo que no sea un archivo de esa carpeta.

use std::cell::RefCell;
use std::ffi::c_void;
use std::io::Read as _;
use std::path::Path;
use std::ptr::null_mut;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune_objc::block::RcBlock;
use rune_objc::cf::CfRef;
use rune_objc::core_graphics::{CGContext, CGDataProviderRef};
use rune_objc::foundation::{NSData, NSString};
use rune_objc::runtime::{CGRect, NO};
use rune_objc::{AnyObject, autoreleasepool, class, msg_send};

use super::HECHO;
use crate::oficio::mapa::rect;
use crate::oficio::sistema::{
    CGContextDrawPDFPage, CGPDFDocumentCreateWithProvider, CGPDFDocumentGetNumberOfPages,
    CGPDFDocumentGetPage, CGPDFPageGetBoxRect, RECORTADA,
};

type Id = *mut AnyObject;

const REGLAS: &str = r#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}},{"trigger":{"url-filter":"^file:"},"action":{"type":"ignore-previous-rules"}}]"#;
/// Lo que se espera a cada cosa. Quien lanzó esto tiene además su plazo.
const PLAZO: Duration = Duration::from_secs(20);
const ANCHO: f64 = 1000.0;
/// Alto de una hoja respecto a su ancho, si la página no va por diapositivas.
const HOJA: f64 = 1.414;
const MAX_HOJAS: usize = 1500;

/// Dónde está cada diapositiva, o la página entera: `x y ancho alto` por líneas. Es nuestro y corre en un mundo
/// aparte; los guiones de la página no corren en ninguno.
const MEDIR: &str = "(() => {
  const caja = e => { const r = e.getBoundingClientRect();
    return [r.left + scrollX, r.top + scrollY, r.width, r.height].join(' ') };
  let hojas = [...document.querySelectorAll('.slide')];
  if (!hojas.length) hojas = [...document.querySelectorAll('body > div > img:only-child')];
  hojas = hojas.filter(e => e.getBoundingClientRect().width > 40);
  const d = document.documentElement, b = document.body;
  let ancho = 0;
  for (const e of [...b.querySelectorAll('*')].slice(0, 50000)) ancho = Math.max(ancho, e.getBoundingClientRect().right);
  ancho = Math.max(200, Math.min(ancho + 24, Math.max(d.scrollWidth, b.scrollWidth)));
  const todo = ['T', 0, 0, ancho, Math.max(d.scrollHeight, b.scrollHeight)].join(' ');
  return hojas.length ? hojas.map(caja).join('\\n') : todo;
})()";

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPDFContextCreateWithURL(
        url: *const c_void,
        caja: *const CGRect,
        info: *const c_void,
    ) -> *mut CGContext;
    fn CGPDFContextClose(c: *mut CGContext);
    fn CGContextBeginPage(c: *mut CGContext, caja: *const CGRect);
    fn CGContextEndPage(c: *mut CGContext);
    fn CGDataProviderCreateWithCFData(d: *const c_void) -> CGDataProviderRef;
}

fn ruta(de: &Path) -> Id {
    let texto = NSString::from_str(&de.to_string_lossy());
    // SAFETY: con una cadena viva; el resultado lo suelta la bolsa de quien llama.
    unsafe { msg_send![class!(NSURL), fileURLWithPath: texto.as_objc_ptr()] }
}

/// Da vueltas al bucle del sistema hasta que haya algo, o se acabe el plazo.
fn esperar<T>(listo: impl Fn() -> Option<T>) -> Option<T> {
    let limite = Instant::now() + PLAZO;
    while Instant::now() < limite {
        if let Some(ya) = listo() {
            return Some(ya);
        }
        autoreleasepool(|| {
            let modo = NSString::from_str("kCFRunLoopDefaultMode");
            // SAFETY: son mensajes de Foundation en el hilo principal.
            unsafe {
                let bucle: Id = msg_send![class!(NSRunLoop), currentRunLoop];
                let hasta: Id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.02_f64];
                let _: bool = msg_send![bucle, runMode: modo.as_objc_ptr(), beforeDate: hasta];
            }
        });
    }
    None
}

/// Lo que un bloque deja al acabar: nada todavía, o lo que haya.
type Buzon<T> = Rc<RefCell<Option<Option<T>>>>;

fn recoger<T>(b: &Buzon<T>) -> Option<T> {
    esperar(|| b.borrow_mut().take()).flatten()
}

/// La regla que lo corta todo, ya compilada. Sin ella no se carga nada.
fn regla(donde: &Path) -> Option<Id> {
    let hecha: Buzon<Id> = Rc::default();
    let dentro = Rc::clone(&hecha);
    let bloque = RcBlock::new(move |lista: Id, _: Id| {
        // SAFETY: WebKit da una lista viva o nula; se queda lo que dure el proceso.
        let suya = (!lista.is_null()).then(|| unsafe {
            let suya: Id = msg_send![lista, retain];
            suya
        });
        *dentro.borrow_mut() = Some(suya);
    });
    let (nombre, reglas) = (
        NSString::from_str("nada-de-fuera"),
        NSString::from_str(REGLAS),
    );
    // SAFETY: hilo principal; WebKit copia el bloque.
    unsafe {
        let almacen: Id = msg_send![class!(WKContentRuleListStore), storeWithURL: ruta(donde)];
        let () = msg_send![
            almacen,
            compileContentRuleListForIdentifier: nombre.as_objc_ptr(),
            encodedContentRuleList: reglas.as_objc_ptr(),
            completionHandler: &*bloque
        ];
    }
    recoger(&hecha)
}

/// Pasa las páginas de `carpeta` a un solo PDF y lo deja en `sitio`: `Preview.html` o, si no está, sus hojas.
pub(super) fn imprimir(carpeta: &Path, sitio: &Path) -> Option<()> {
    autoreleasepool(|| {
        let primera = carpeta.join("Preview.html");
        let paginas = if primera.exists() {
            vec![primera]
        } else {
            (0..1000)
                .map(|n| carpeta.join(format!("Attachment{n}.html")))
                .filter(|p| p.exists())
                .collect()
        };
        let regla = regla(sitio)?;
        let hecho = sitio.join(HECHO);
        // SAFETY: la dirección es de un archivo de nuestra carpeta; el contexto lo suelta `CfRef`.
        let salida = unsafe {
            CfRef::from_create_rule(CGPDFContextCreateWithURL(
                ruta(&hecho).cast_const().cast(),
                std::ptr::null(),
                std::ptr::null(),
            ))
        }?;
        let salida = salida.as_ptr().cast_mut();
        // De una que no salga se pasa a la siguiente.
        let van: usize = paginas
            .iter()
            .filter_map(|p| una_pagina(carpeta, p, regla, salida))
            .sum();
        // SAFETY: el contexto está vivo y no se usa después.
        unsafe { CGPDFContextClose(salida) };
        (van > 0).then_some(())
    })
}

/// El ancho para el que se hizo una página, si lo dice.
fn ancho_de(pagina: &Path) -> f64 {
    let mut principio = Vec::new();
    let _ = std::fs::File::open(pagina).map(|f| f.take(4096).read_to_end(&mut principio));
    let texto = String::from_utf8_lossy(&principio);
    texto
        .match_indices("viewport")
        .find_map(|(i, _)| {
            let n = texto[i..].split('>').next()?.split_once("width=")?.1;
            let fin = n
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(n.len());
            n[..fin].parse::<f64>().ok()
        })
        .filter(|n| n.is_finite() && *n >= 1.0)
        .map_or(ANCHO, |n| n.clamp(400.0, 5_000.0))
}

/// Imprime una y dice cuántas hojas ha dado.
fn una_pagina(carpeta: &Path, pagina: &Path, regla: Id, salida: *mut CGContext) -> Option<usize> {
    autoreleasepool(|| {
        let vista = vista(regla, ancho_de(pagina));
        // SAFETY: hilo principal, con una vista viva.
        unsafe {
            let _: Id = msg_send![
                vista,
                loadFileURL: ruta(pagina),
                allowingReadAccessToURL: ruta(carpeta)
            ];
        }
        esperar(|| {
            // SAFETY: como arriba.
            let (cargando, va): (bool, f64) = unsafe {
                (
                    msg_send![vista, isLoading],
                    msg_send![vista, estimatedProgress],
                )
            };
            (!cargando && va >= 1.0).then_some(())
        })?;
        let hojas = medir(vista)?;
        let van = hojas
            .iter()
            .filter_map(|h| una(vista, *h))
            .filter(|b| copiar(b, salida))
            .count();
        Some(van)
    })
}

fn vista(regla: Id, ancho: f64) -> Id {
    // SAFETY: hilo principal; son objetos de WebKit creados aquí que duran lo que el proceso.
    unsafe {
        let ajustes: Id = msg_send![class!(WKWebViewConfiguration), new];
        let almacen: Id = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
        let () = msg_send![ajustes, setWebsiteDataStore: almacen];
        let gustos: Id = msg_send![ajustes, defaultWebpagePreferences];
        let () = msg_send![gustos, setAllowsContentJavaScript: NO];
        let contenido: Id = msg_send![ajustes, userContentController];
        let () = msg_send![contenido, addContentRuleList: regla];
        let vista: Id = msg_send![class!(WKWebView), alloc];
        msg_send![vista, initWithFrame: rect(0.0, 0.0, ancho, ancho * HOJA), configuration: ajustes]
    }
}

fn medir(vista: Id) -> Option<Vec<CGRect>> {
    let dicho: Buzon<String> = Rc::default();
    let dentro = Rc::clone(&dicho);
    let bloque = RcBlock::new(move |valor: Id, _: Id| {
        // SAFETY: el guion devuelve siempre un texto; si falla llega nulo.
        let suyo = unsafe { NSString::retain_ptr(valor.cast_const().cast()) };
        *dentro.borrow_mut() = Some(suyo.map(|t| t.to_string()));
    });
    let guion = NSString::from_str(MEDIR);
    // SAFETY: hilo principal; WebKit copia el bloque.
    unsafe {
        let mundo: Id = msg_send![class!(WKContentWorld), defaultClientWorld];
        let () = msg_send![
            vista,
            evaluateJavaScript: guion.as_objc_ptr(),
            inFrame: null_mut::<AnyObject>(),
            inContentWorld: mundo,
            completionHandler: &*bloque
        ];
    }
    Some(hojas(&recoger(&dicho)?))
}

/// Las hojas de lo que se ha medido. La página la escribe quien hizo el documento: nada de aquí se cree sin tope.
fn hojas(dicho: &str) -> Vec<CGRect> {
    let numeros = |l: &str| -> Option<[f64; 4]> {
        let n: Vec<f64> = l.split(' ').filter_map(|n| n.parse().ok()).collect();
        let n: [f64; 4] = n.try_into().ok()?;
        n.iter()
            .all(|n| n.is_finite() && (0.0..=1e7).contains(n))
            .then_some(n)
    };
    if let Some([_, _, ancho, alto]) = dicho.strip_prefix("T ").and_then(numeros) {
        let (ancho, cada) = (
            ancho.clamp(200.0, 5_000.0),
            ancho.clamp(200.0, 5_000.0) * HOJA,
        );
        let cuantas = ((alto / cada).ceil().max(1.0) as usize).min(MAX_HOJAS);
        return (0..cuantas)
            .map(|n| rect(0.0, n as f64 * cada, ancho, cada))
            .collect();
    }
    dicho
        .lines()
        .take(MAX_HOJAS)
        .filter_map(numeros)
        .filter(|[_, _, w, h]| (1.0..=20_000.0).contains(w) && (1.0..=20_000.0).contains(h))
        .map(|[x, y, w, h]| rect(x, y, w, h))
        .collect()
}

/// Un trozo de la página, en un PDF de una hoja.
fn una(vista: Id, hoja: CGRect) -> Option<Vec<u8>> {
    let hecho: Buzon<Vec<u8>> = Rc::default();
    let dentro = Rc::clone(&hecho);
    let bloque = RcBlock::new(move |datos: Id, _: Id| {
        // SAFETY: WebKit da un `NSData` vivo o nulo; sus bytes se copian antes de volver.
        let suyos = unsafe {
            let (cuantos, base): (usize, *const u8) = if datos.is_null() {
                (0, std::ptr::null())
            } else {
                (msg_send![datos, length], msg_send![datos, bytes])
            };
            (cuantos > 0 && !base.is_null())
                .then(|| std::slice::from_raw_parts(base, cuantos).to_vec())
        };
        *dentro.borrow_mut() = Some(suyos);
    });
    // SAFETY: hilo principal; WebKit copia el bloque y los ajustes.
    unsafe {
        let como: Id = msg_send![class!(WKPDFConfiguration), new];
        let () = msg_send![como, setRect: hoja];
        let () = msg_send![vista, createPDFWithConfiguration: como, completionHandler: &*bloque];
        let () = msg_send![como, release];
    }
    recoger(&hecho)
}

/// Pasa las hojas de un PDF a otro.
fn copiar(bytes: &[u8], salida: *mut CGContext) -> bool {
    let datos = NSData::with_bytes(bytes);
    // SAFETY: un `NSData` es un `CFData`; lo que se crea aquí lo suelta `CfRef`, y las hojas duran lo que su
    // documento.
    unsafe {
        let da = CGDataProviderCreateWithCFData(datos.as_objc_ptr().cast_const().cast());
        let Some(da) = CfRef::from_create_rule(da) else {
            return false;
        };
        let Some(pdf) = CfRef::from_create_rule(CGPDFDocumentCreateWithProvider(da.as_ptr()))
        else {
            return false;
        };
        let cuantas = CGPDFDocumentGetNumberOfPages(pdf.as_ptr());
        for n in 1..=cuantas {
            let hoja = CGPDFDocumentGetPage(pdf.as_ptr(), n);
            if !hoja.is_null() {
                let caja = CGPDFPageGetBoxRect(hoja, RECORTADA);
                CGContextBeginPage(salida, &raw const caja);
                CGContextDrawPDFPage(salida, hoja);
                CGContextEndPage(salida);
            }
        }
        cuantas > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_dice_medir_la_pagina_tiene_tope() {
        let una = hojas("8 5 720 540\n8 550 720 540");
        assert_eq!((una.len(), una[1].origin.y), (2, 550.0));
        let larga = hojas("T 0 0 1000 3000");
        assert_eq!(larga.len(), 3);
        assert_eq!(hojas("T 0 0 1000 9999999").len(), MAX_HOJAS);
        assert!(hojas("8 5 inf 540\nnada\n1 2 3").is_empty());
    }
}

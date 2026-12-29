//! Los campos de un formulario de un PDF: qué se puede rellenar, y con qué está relleno. Sus cuentas y sus comprobaciones son
//! guiones, y no se ejecutan.

use rune_objc::cf::NSString;
use rune_objc::foundation::NSArray;
use rune_objc::runtime::{BOOL, CGRect, objc_bool};
use rune_objc::{AnyObject, Retained, class, msg_send};

use super::casillas::SENAL;
use super::papel::{Pie, suyo, texto};
use crate::mensajes::{CampoPdf, ClaseCampo, Rellenos};

/// Letras de un campo: más no las rellena nadie.
const MAX_VALE: usize = 100_000;
const MAX_OPCIONES: usize = 5000;
const MAX_NOMBRE: usize = 1000;

fn corto(t: &str, tope: usize) -> String {
    t.chars().take(tope).collect()
}

fn si(b: BOOL) -> bool {
    b != objc_bool(false)
}

/// Lo que una nota lleva apuntado con esa clave.
fn apuntado(nota: &AnyObject, clave: &str) -> Option<Retained<AnyObject>> {
    let clave = NSString::from_str(clave);
    // SAFETY: las dos cosas están vivas; lo que falte lo da nulo.
    suyo(unsafe { msg_send![nota, valueForAnnotationKey: clave.as_objc_ptr()] })
}

fn apuntar(nota: &AnyObject, clave: &str, vale: &str) {
    let (clave, vale) = (NSString::from_str(clave), NSString::from_str(vale));
    // SAFETY: las tres cosas están vivas, y la nota se queda con copias.
    let _: BOOL = unsafe {
        msg_send![nota, setValue: vale.as_objc_ptr(), forAnnotationKey: clave.as_objc_ptr()]
    };
}

/// El texto que hay en `o`, si es un texto.
fn letras(o: &AnyObject) -> Option<String> {
    // SAFETY: está vivo, y solo se lee si es lo que dice.
    let es: BOOL = unsafe { msg_send![o, isKindOfClass: class!(NSString)] };
    si(es).then(|| texto(std::ptr::from_ref(o).cast_mut()))
}

fn lista(o: Retained<AnyObject>) -> Vec<Retained<AnyObject>> {
    // SAFETY: está vivo, y solo se trata como una lista si lo es.
    unsafe {
        let es: BOOL = msg_send![&*o, isKindOfClass: class!(NSArray)];
        if si(es) {
            o.cast::<NSArray>().to_vec()
        } else {
            Vec::new()
        }
    }
}

/// Lo que se guarda y lo que se lee de cada opción.
fn opciones(nota: &AnyObject) -> Vec<(String, String)> {
    let hay = apuntado(nota, "/Opt").map(lista).unwrap_or_default();
    hay.into_iter()
        .take(MAX_OPCIONES)
        .filter_map(|o| {
            if let Some(una) = letras(&o) {
                return Some((una.clone(), una));
            }
            let dos: Vec<String> = lista(o).iter().filter_map(|x| letras(x)).collect();
            match &dos[..] {
                [guarda, dice, ..] => Some((guarda.clone(), dice.clone())),
                _ => None,
            }
        })
        .map(|(guarda, dice)| (corto(&guarda, MAX_NOMBRE), corto(&dice, MAX_NOMBRE)))
        .collect()
}

fn nombre(nota: &AnyObject) -> String {
    // SAFETY: es una nota viva; si no tiene, da nulo.
    texto(unsafe { msg_send![nota, fieldName] })
}

fn vale(nota: &AnyObject) -> String {
    // SAFETY: como arriba.
    corto(
        &texto(unsafe { msg_send![nota, widgetStringValue] }),
        MAX_VALE,
    )
}

/// Las letras que lleva, para no juntar de más en una página.
pub(super) fn peso(c: &CampoPdf) -> usize {
    let opciones = match &c.clase {
        ClaseCampo::Lista { opciones } => opciones.iter().map(|(a, b)| a.len() + b.len()).sum(),
        _ => 0,
    };
    c.nombre.len() + c.dice.len() + c.vale.len() + opciones
}

/// El campo que hay en esa nota, si se puede rellenar.
pub(super) fn campo(nota: &AnyObject, pie: Pie) -> Option<CampoPdf> {
    // SAFETY: es una `PDFAnnotation` viva.
    let (tipo, caja, fijo, secreto): (*mut AnyObject, CGRect, BOOL, BOOL) = unsafe {
        (
            msg_send![nota, widgetFieldType],
            msg_send![nota, bounds],
            msg_send![nota, isReadOnly],
            msg_send![nota, isPasswordField],
        )
    };
    let nombre = nombre(nota);
    // Una clave no se guarda, y uno sin nombre no se sabe cuál es.
    if si(fijo) || si(secreto) || nombre.is_empty() || nombre.len() > MAX_NOMBRE {
        return None;
    }
    let mut vale = vale(nota);
    let clase = match texto(tipo).as_str() {
        "/Tx" => {
            // SAFETY: como arriba.
            let (renglones, tope): (BOOL, isize) =
                unsafe { (msg_send![nota, isMultiline], msg_send![nota, maximumLength]) };
            ClaseCampo::Letras {
                renglones: si(renglones),
                tope: u32::try_from(tope).unwrap_or(0),
            }
        }
        "/Btn" => {
            // SAFETY: como arriba.
            let (que, como, marca): (isize, isize, *mut AnyObject) = unsafe {
                (
                    msg_send![nota, widgetControlType],
                    msg_send![nota, buttonWidgetState],
                    msg_send![nota, buttonWidgetStateString],
                )
            };
            let marca = corto(&texto(marca), MAX_NOMBRE);
            vale = if como == 1 {
                marca.clone()
            } else {
                String::new()
            };
            match que {
                1 => ClaseCampo::Una { marca },
                2 => ClaseCampo::Casilla { marca },
                // Los demás botones solo sirven para lanzar guiones.
                _ => return None,
            }
        }
        "/Ch" => {
            let opciones = opciones(nota);
            if opciones.is_empty() {
                return None;
            }
            if let Some((guarda, _)) = opciones.iter().find(|(_, dice)| *dice == vale) {
                vale.clone_from(guarda);
            }
            ClaseCampo::Lista { opciones }
        }
        // Una firma no se rellena.
        _ => return None,
    };
    let dice = apuntado(nota, "/TU").and_then(|t| letras(&t));
    Some(CampoPdf {
        caja: pie.a_uno(caja),
        nombre,
        dice: corto(dice.unwrap_or_default().trim(), MAX_NOMBRE),
        clase,
        vale,
    })
}

/// Pone en esa nota lo que diga `con`. Con `senales`, una casilla no se marca: se señala y se apunta ahí cómo va, para la copia.
pub(super) fn rellenar(
    nota: &AnyObject,
    pie: Pie,
    con: &Rellenos,
    senales: Option<&mut Vec<bool>>,
) {
    let Some(suyo) = con.get(&nombre(nota)) else {
        return;
    };
    let Some(campo) = campo(nota, pie) else {
        return;
    };
    match campo.clase {
        ClaseCampo::Letras { .. } if *suyo != campo.vale => {
            // Lo que empieza por una barra lo guarda como un nombre, y al abrirlo no se lee.
            let dice = if suyo.starts_with('/') {
                format!(" {suyo}")
            } else {
                suyo.clone()
            };
            let dice = NSString::from_str(&dice);
            // SAFETY: las dos cosas están vivas, y se queda con una copia.
            let () = unsafe { msg_send![nota, setWidgetStringValue: dice.as_objc_ptr()] };
        }
        ClaseCampo::Lista { .. } if *suyo != campo.vale => apuntar(nota, "/V", suyo),
        ClaseCampo::Casilla { marca } | ClaseCampo::Una { marca } => {
            let va = !marca.is_empty() && *suyo == marca;
            if let Some(senales) = senales {
                apuntar(nota, SENAL, &format!("/x{}", senales.len()));
                senales.push(va);
            } else if va == campo.vale.is_empty() {
                // SAFETY: la nota está viva.
                let () = unsafe { msg_send![nota, setButtonWidgetState: isize::from(va)] };
            }
        }
        _ => {}
    }
}

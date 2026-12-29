//! Accesibilidad de macOS: leer los botones de una app y pulsar uno. Nada más.
//!
//! No se entra en el contenido (webs, textos, listas): el de un paquete lo escribe quien lo hizo y
//! puede dibujar un botón con el mismo rótulo que el del Instalador. Tampoco cuenta lo que pinte otro
//! proceso dentro de la ventana.

use std::ffi::c_void;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};

use crate::Pantalla;
use crate::guia::{Control, Papel, Vista};

/// Lo que se espera a que conteste la otra app, en segundos.
const RESPUESTA: f32 = 1.5;
const MAX_HONDO: usize = 14;
const MAX_ELEMENTOS: usize = 1_500;
/// Lo que lleva contenido ajeno.
const CONTENIDO: [&str; 7] = [
    "AXWebArea",
    "AXScrollArea",
    "AXTextArea",
    "AXTable",
    "AXOutline",
    "AXBrowser",
    "AXList",
];
/// Quien pide la clave o un permiso en nombre de macOS.
const DEL_SISTEMA: [&str; 4] = [
    "SecurityAgent",
    "coreautha",
    "coreauthd",
    "UserNotificationCenter",
];

type AXError = i32;
type Elemento = CFTypeRef;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Elemento;
    fn AXUIElementCopyAttributeValue(
        elemento: Elemento,
        atributo: CFStringRef,
        valor: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementPerformAction(elemento: Elemento, accion: CFStringRef) -> AXError;
    fn AXUIElementGetPid(elemento: Elemento, pid: *mut i32) -> AXError;
    fn AXUIElementSetMessagingTimeout(elemento: Elemento, segundos: f32) -> AXError;
    fn CGWindowListCopyWindowInfo(que: u32, desde: u32) -> *const c_void;
}

/// ¿Se niega macOS a que veamos ese proceso? Con el permiso de una app para otra, o dado para que pregunte cada vez, lo
/// que contesta [`crate::permiso::hay`] no basta: la última palabra la tiene cada lectura.
pub fn negado(pid: i32) -> bool {
    Ventanas::de(pid).is_some_and(|v| v.negada())
}

/// ¿Hay un campo de contraseña en alguna ventana de ese proceso? Mira también el contenido, que [`Ventanas`] se salta. Nada
/// si no se ha podido mirar entera: entonces no se sabe.
#[must_use]
pub fn hay_secreto(pid: i32) -> Option<bool> {
    /// Un panel de Ajustes no llega a la quinta parte.
    const MAX: usize = 6_000;
    let app = Ventanas::de(pid)?.app;
    let mut pendientes = hijos(&app, "AXWindows")?;
    if pendientes.is_empty() {
        return None;
    }
    let mut mirados = 0;
    while let Some(elemento) = pendientes.pop() {
        mirados += 1;
        if mirados > MAX {
            return None;
        }
        // Uno que se ha ido mientras se miraba deja la mirada a medias.
        const SECRETO: &str = "AXSecureTextField";
        let papel = de_texto(&elemento, "AXRole")??;
        // Hay botones de SwiftUI que contestan con un error al pedirles el subpapel, siempre. Una contraseña se escribe en un
        // campo de texto: solo en esos hace falta saberlo.
        let se_escribe = ["AXTextField", "AXTextArea", "AXComboBox"].contains(&papel.as_str());
        let subpapel = de_texto(&elemento, "AXSubrole");
        if se_escribe && subpapel.is_none() {
            return None;
        }
        if papel == SECRETO || subpapel.flatten().as_deref() == Some(SECRETO) {
            return Some(true);
        }
        pendientes.extend(hijos(&elemento, "AXChildren")?);
    }
    Some(false)
}

/// Que un elemento no tenga ese atributo es una respuesta; que no conteste, no.
fn o_no_tiene<T>(leido: Result<Option<T>, AXError>) -> Option<Option<T>> {
    /// `kAXErrorAttributeUnsupported` y `kAXErrorNoValue`.
    const NO_TIENE: [AXError; 2] = [-25_205, -25_212];
    match leido {
        Ok(v) => Some(v),
        Err(e) if NO_TIENE.contains(&e) => Some(None),
        Err(_) => None,
    }
}

fn de_texto(elemento: &CFType, atributo: &str) -> Option<Option<String>> {
    let leido = o_no_tiene(copiar(elemento, atributo))?;
    Some(leido.and_then(|v| Some(v.downcast::<CFString>()?.to_string())))
}

fn hijos(elemento: &CFType, atributo: &str) -> Option<Vec<CFType>> {
    let Some(valor) = o_no_tiene(copiar(elemento, atributo))? else {
        return Some(Vec::new());
    };
    Some(de_lista(&valor.downcast::<CFArray>()?, usize::MAX))
}

/// Las ventanas de un proceso.
pub struct Ventanas {
    pid: i32,
    app: CFType,
    /// Los de la última mirada, en el mismo orden que sus controles.
    vistos: Vec<CFType>,
    /// Avisos de macOS que ya estaban puestos al empezar: son de otra cosa.
    de_antes: Vec<i64>,
}

impl Ventanas {
    /// Las de ese proceso y ningún otro.
    pub fn de(pid: i32) -> Option<Self> {
        // SAFETY: crea un elemento con dueño, que `wrap_under_create_rule` libera al soltarlo.
        let app = unsafe {
            let app = AXUIElementCreateApplication(pid);
            if app.is_null() {
                return None;
            }
            AXUIElementSetMessagingTimeout(app, RESPUESTA);
            CFType::wrap_under_create_rule(app)
        };
        Some(Self {
            pid,
            app,
            vistos: Vec::new(),
            de_antes: avisos_del_sistema(),
        })
    }

    fn vive(&self) -> bool {
        // SAFETY: la señal 0 no hace nada: solo pregunta si el proceso existe.
        unsafe { kill(self.pid, 0) == 0 }
    }

    fn negada(&self) -> bool {
        /// `kAXErrorAPIDisabled`.
        const NO_DEJA: AXError = -25_211;
        copiar(&self.app, "AXWindows").is_err_and(|fallo| fallo == NO_DEJA)
    }

    /// Apunta los botones que haya debajo de `elemento`.
    fn recorrer(&mut self, elemento: &CFType, hondo: usize, mirados: &mut usize, v: &mut Vista) {
        *mirados += 1;
        if hondo > MAX_HONDO || *mirados > MAX_ELEMENTOS || self.dueno(elemento) != Some(self.pid) {
            return;
        }
        let papel = texto(elemento, "AXRole").unwrap_or_default();
        if CONTENIDO.contains(&papel.as_str()) {
            return;
        }
        if texto(elemento, "AXSubrole").as_deref() == Some("AXSecureTextField") {
            v.controles.push(Control {
                rotulo: String::new(),
                papel: Papel::Secreto,
                activo: true,
            });
            self.vistos.push(elemento.clone());
            return;
        }
        if papel == "AXButton" {
            if let Some(control) = boton(elemento) {
                v.controles.push(control);
                self.vistos.push(elemento.clone());
            }
            return;
        }
        for hijo in lista(elemento, "AXChildren") {
            self.recorrer(&hijo, hondo + 1, mirados, v);
        }
    }

    fn dueno(&self, elemento: &CFType) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: el elemento vive durante la llamada y `pid` es un entero propio.
        (unsafe { AXUIElementGetPid(elemento.as_CFTypeRef(), &mut pid) } == 0).then_some(pid)
    }
}

impl Pantalla for Ventanas {
    fn mirar(&mut self) -> Option<Vista> {
        if !self.vive() {
            return None;
        }
        self.vistos.clear();
        let mut vista = Vista {
            controles: Vec::new(),
            pide_clave: avisos_del_sistema()
                .iter()
                .any(|a| !self.de_antes.contains(a)),
            sin_permiso: self.negada(),
        };
        let mut mirados = 0;
        for ventana in lista(&self.app.clone(), "AXWindows") {
            self.recorrer(&ventana, 0, &mut mirados, &mut vista);
        }
        Some(vista)
    }

    fn pulsar(&mut self, i: usize, esperado: &Control) -> bool {
        let Some(elemento) = self.vistos.get(i) else {
            return false;
        };
        // La ventana ha podido cambiar desde que se miró: tiene que ser el mismo botón y suyo.
        if self.dueno(elemento) != Some(self.pid) || boton(elemento).as_ref() != Some(esperado) {
            return false;
        }
        let accion = CFString::from_static_string("AXPress");
        // SAFETY: el elemento y la cadena viven durante la llamada.
        let fin = unsafe {
            AXUIElementPerformAction(elemento.as_CFTypeRef(), accion.as_concrete_TypeRef())
        };
        // Un botón que abre un cuadro no contesta hasta que se cierra: también se ha pulsado.
        const SIN_RESPUESTA: AXError = -25_204;
        fin == 0 || fin == SIN_RESPUESTA
    }
}

unsafe extern "C" {
    fn kill(pid: i32, senal: i32) -> i32;
}

fn boton(elemento: &CFType) -> Option<Control> {
    Some(Control {
        // Los de cerrar y minimizar la ventana no llevan título: no son de nadie.
        rotulo: texto(elemento, "AXTitle").filter(|t| !t.is_empty())?,
        papel: Papel::Boton,
        activo: valor(elemento, "AXEnabled")
            .and_then(|v| v.downcast::<CFBoolean>())
            .is_some_and(bool::from),
    })
}

fn valor(elemento: &CFType, atributo: &str) -> Option<CFType> {
    copiar(elemento, atributo).ok()?
}

/// Lo que tiene ese atributo, si tiene algo, o el error de macOS.
fn copiar(elemento: &CFType, atributo: &str) -> Result<Option<CFType>, AXError> {
    let atributo = CFString::new(atributo);
    let mut valor: CFTypeRef = std::ptr::null();
    // SAFETY: el elemento y el atributo viven durante la llamada; lo que deja en `valor` es nuestro y
    // lo libera el envoltorio.
    unsafe {
        let fin = AXUIElementCopyAttributeValue(
            elemento.as_CFTypeRef(),
            atributo.as_concrete_TypeRef(),
            &mut valor,
        );
        if fin != 0 {
            return Err(fin);
        }
        Ok((!valor.is_null()).then(|| CFType::wrap_under_create_rule(valor)))
    }
}

fn texto(elemento: &CFType, atributo: &str) -> Option<String> {
    let valor = valor(elemento, atributo)?;
    Some(valor.downcast::<CFString>()?.to_string())
}

fn lista(elemento: &CFType, atributo: &str) -> Vec<CFType> {
    let valor = valor(elemento, atributo).and_then(|v| v.downcast::<CFArray>());
    valor.map_or_else(Vec::new, |v| de_lista(&v, MAX_ELEMENTOS))
}

fn de_lista(lista: &CFArray, tope: usize) -> Vec<CFType> {
    lista
        .iter()
        .take(tope)
        // SAFETY: son elementos de una lista de Core Foundation viva; se retienen al envolverlos.
        .map(|e| unsafe { CFType::wrap_under_get_rule(*e) })
        .collect()
}

/// Una ventana de las que se manejan, no un menú ni un aviso, y dónde está: x, y, ancho y alto en puntos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marco {
    pub numero: i64,
    pub sitio: [f64; 4],
}

/// La ventana `numero` y las que tiene por delante. Nada si no está a la vista.
pub fn por_delante(numero: u32) -> Option<(Marco, Vec<Marco>)> {
    /// `kCGWindowListOptionOnScreenAboveWindow` y `kCGWindowListOptionIncludingWindow`.
    const ELLA_Y_LAS_DE_ENCIMA: u32 = 1 << 1 | 1 << 3;
    // SAFETY: devuelve una lista nuestra, o nulo si no hay sesión gráfica.
    let ventanas: CFArray<CFDictionary<CFString, CFType>> = unsafe {
        let lista = CGWindowListCopyWindowInfo(ELLA_Y_LAS_DE_ENCIMA, numero);
        if lista.is_null() {
            return None;
        }
        CFArray::wrap_under_create_rule(lista.cast())
    };
    let [cual, capa, opaca, sitio] = [
        "kCGWindowNumber",
        "kCGWindowLayer",
        "kCGWindowAlpha",
        "kCGWindowBounds",
    ]
    .map(CFString::new);
    let lados = ["X", "Y", "Width", "Height"].map(CFString::new);
    let cifra = |v: &CFDictionary<CFString, CFType>, clave: &CFString| {
        v.find(clave)?.downcast::<CFNumber>()?.to_f64()
    };
    let (ella, delante): (Vec<_>, Vec<_>) = ventanas
        .iter()
        .filter(|v| cifra(v, &capa) == Some(0.0) && cifra(v, &opaca) == Some(1.0))
        .filter_map(|v| {
            let caja = v.find(&sitio)?.downcast::<CFDictionary>()?;
            // SAFETY: macOS documenta ese diccionario con texto por clave y números por valor; se retiene al envolverlo.
            let caja: CFDictionary<CFString, CFType> =
                unsafe { CFDictionary::wrap_under_get_rule(caja.as_concrete_TypeRef()) };
            let [x, y, ancho, alto] = lados.each_ref().map(|l| cifra(&caja, l));
            Some(Marco {
                numero: v.find(&cual)?.downcast::<CFNumber>()?.to_i64()?,
                sitio: [x?, y?, ancho?, alto?],
            })
        })
        .partition(|m| m.numero == i64::from(numero));
    Some((ella.into_iter().next()?, delante))
}

/// Las ventanas a la vista con las que macOS pide la clave o un permiso, por su número.
pub fn avisos_del_sistema() -> Vec<i64> {
    const A_LA_VISTA: u32 = 1;
    // SAFETY: devuelve una lista nuestra, o nulo si no hay sesión gráfica.
    let ventanas: CFArray<CFDictionary<CFString, CFType>> = unsafe {
        let lista = CGWindowListCopyWindowInfo(A_LA_VISTA, 0);
        if lista.is_null() {
            return Vec::new();
        }
        CFArray::wrap_under_create_rule(lista.cast())
    };
    let [dueno, opaca, numero] =
        ["kCGWindowOwnerName", "kCGWindowAlpha", "kCGWindowNumber"].map(CFString::new);
    ventanas
        .iter()
        .filter(|v| {
            let suyo = v
                .find(&dueno)
                .and_then(|d| d.downcast::<CFString>())
                .is_some_and(|d| DEL_SISTEMA.contains(&d.to_string().as_str()));
            // Los hay que dejan puesta una ventana transparente.
            let se_ve = v
                .find(&opaca)
                .and_then(|a| a.downcast::<CFNumber>())
                .and_then(|a| a.to_f64())
                .is_none_or(|a| a > 0.0);
            suyo && se_ve
        })
        .filter_map(|v| v.find(&numero)?.downcast::<CFNumber>()?.to_i64())
        .collect()
}

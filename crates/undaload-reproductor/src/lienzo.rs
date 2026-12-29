//! Donde pinta mpv: superficies de memoria gráfica que la app lee sin copiarlas. Hay varias y se
//! turnan, para no pintar nunca en la que se está enseñando.

use std::ffi::{c_int, c_uint, c_void};
use std::ptr::{from_ref, null_mut};

use rune_objc::cf::{CFDictionary, CFNumber, CfRef, kCFBooleanTrue};
use rune_objc::io_surface::{
    IOSurface, kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfaceIsGlobal,
    kIOSurfacePixelFormat, kIOSurfaceWidth,
};

use crate::luz::AMPLIA;
use crate::mpv::Destino;

/// Una se ve, otra espera su turno y queda margen para la que la tarjeta gráfica aún lee.
const CUANTAS: usize = 4;
/// Lado mayor que se admite: por encima no hay pantallas.
const LADO_MAXIMO: u32 = 8192;
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

const TEXTURA: c_uint = 0x84f5; // GL_TEXTURE_RECTANGLE
const MARCO: c_uint = 0x8d40; // GL_FRAMEBUFFER
const COLOR: c_uint = 0x8ce0; // GL_COLOR_ATTACHMENT0
const COMPLETO: c_uint = 0x8cd5; // GL_FRAMEBUFFER_COMPLETE
const RGBA8: c_uint = 0x8058; // GL_RGBA8
const GL_BGRA: c_uint = 0x80e1;
const EMPAQUETADO: c_uint = 0x8367; // GL_UNSIGNED_INT_8_8_8_8_REV
const RGBA16F: c_uint = 0x881a; // GL_RGBA16F
const RGBA: c_uint = 0x1908; // GL_RGBA
const MEDIO: c_uint = 0x140b; // GL_HALF_FLOAT

/// Cómo se guarda cada punto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Formato {
    /// Ocho bits por color, hasta el blanco de la interfaz.
    #[default]
    DeSiempre,
    /// Media precisión: cabe la luz de un vídeo HDR.
    Amplio,
}

impl Formato {
    /// Bytes por punto y nombre del formato para macOS.
    fn en_memoria(self) -> (i32, u32) {
        match self {
            Self::DeSiempre => (4, BGRA),
            Self::Amplio => (8, AMPLIA),
        }
    }

    /// Lo mismo para OpenGL: el de dentro, los canales y el tipo.
    fn en_opengl(self) -> [c_uint; 3] {
        match self {
            Self::DeSiempre => [RGBA8, GL_BGRA, EMPAQUETADO],
            Self::Amplio => [RGBA16F, RGBA, MEDIO],
        }
    }
}

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(
        atributos: *const c_int,
        formato: *mut *mut c_void,
        cuantos: *mut c_int,
    ) -> c_int;
    fn CGLCreateContext(
        formato: *mut c_void,
        compartido: *mut c_void,
        contexto: *mut *mut c_void,
    ) -> c_int;
    fn CGLSetCurrentContext(contexto: *mut c_void) -> c_int;
    fn CGLTexImageIOSurface2D(
        contexto: *mut c_void,
        destino: c_uint,
        interno: c_uint,
        ancho: c_int,
        alto: c_int,
        formato: c_uint,
        tipo: c_uint,
        superficie: *const IOSurface,
        plano: c_uint,
    ) -> c_int;
    fn glGenTextures(n: c_int, texturas: *mut c_uint);
    fn glDeleteTextures(n: c_int, texturas: *const c_uint);
    fn glBindTexture(destino: c_uint, textura: c_uint);
    fn glGenFramebuffers(n: c_int, marcos: *mut c_uint);
    fn glDeleteFramebuffers(n: c_int, marcos: *const c_uint);
    fn glBindFramebuffer(destino: c_uint, marco: c_uint);
    fn glFramebufferTexture2D(
        destino: c_uint,
        punto: c_uint,
        clase: c_uint,
        textura: c_uint,
        nivel: c_int,
    );
    fn glCheckFramebufferStatus(destino: c_uint) -> c_uint;
    fn glFinish();
}

/// Contexto de OpenGL sin ventana, activo en el hilo que lo crea. Dura lo que el proceso.
pub(crate) struct Contexto(*mut c_void);

impl Contexto {
    pub fn nuevo() -> Result<Self, String> {
        const PERFIL: c_int = 99; // kCGLPFAOpenGLProfile
        const V3_2: c_int = 0x3200;
        const ACELERADO: c_int = 73;
        const SIN_PANTALLA: c_int = 96; // kCGLPFAAllowOfflineRenderers
        let atributos = [PERFIL, V3_2, ACELERADO, SIN_PANTALLA, 0];
        let (mut formato, mut cuantos, mut contexto) = (null_mut(), 0, null_mut());
        // SAFETY: la lista acaba en cero y los punteros de salida son locales; un fallo deja nulos
        // y se comprueba.
        let bien = unsafe {
            CGLChoosePixelFormat(atributos.as_ptr(), &raw mut formato, &raw mut cuantos) == 0
                && !formato.is_null()
                && CGLCreateContext(formato, null_mut(), &raw mut contexto) == 0
                && CGLSetCurrentContext(contexto) == 0
        };
        if bien {
            Ok(Self(contexto))
        } else {
            Err("este Mac no ofrece aceleración gráfica".to_owned())
        }
    }
}

struct Hoja {
    superficie: CfRef<IOSurface>,
    textura: c_uint,
    marco: c_uint,
    libre: bool,
}

impl Drop for Hoja {
    fn drop(&mut self) {
        // SAFETY: son los nombres que creó esta hoja, en el hilo del contexto.
        unsafe {
            glDeleteFramebuffers(1, &raw const self.marco);
            glDeleteTextures(1, &raw const self.textura);
        }
    }
}

/// Las superficies de un tamaño.
pub(crate) struct Lienzo {
    hojas: Vec<Hoja>,
    ancho: u32,
    alto: u32,
    formato: Formato,
}

impl Lienzo {
    pub fn nuevo(
        contexto: &Contexto,
        (ancho, alto): (u32, u32),
        formato: Formato,
    ) -> Result<Self, String> {
        Self::con(contexto, (ancho, alto), formato, CUANTAS)
    }

    /// Una sola superficie, para copiar lo que se ve.
    pub fn de_una(
        contexto: &Contexto,
        (ancho, alto): (u32, u32),
        formato: Formato,
    ) -> Result<Self, String> {
        Self::con(contexto, (ancho, alto), formato, 1)
    }

    fn con(
        contexto: &Contexto,
        (ancho, alto): (u32, u32),
        formato: Formato,
        cuantas: usize,
    ) -> Result<Self, String> {
        let (ancho, alto) = (ancho.clamp(2, LADO_MAXIMO), alto.clamp(2, LADO_MAXIMO));
        let hojas = (0..cuantas)
            .map(|_| hoja(contexto, ancho, alto, formato))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            hojas,
            ancho,
            alto,
            formato,
        })
    }

    pub fn mide(&self) -> (u32, u32) {
        (self.ancho, self.alto)
    }

    pub fn formato(&self) -> Formato {
        self.formato
    }

    /// Números con los que la app encuentra las superficies.
    pub fn numeros(&self) -> Vec<u32> {
        self.hojas.iter().map(|h| h.superficie.id()).collect()
    }

    /// La app ya no usa esa superficie. Si es de un tamaño anterior, no hay nada que hacer.
    pub fn liberar(&mut self, numero: u32) {
        if let Some(h) = self.hojas.iter_mut().find(|h| h.superficie.id() == numero) {
            h.libre = true;
        }
    }

    pub fn hay_sitio(&self) -> bool {
        self.hojas.iter().any(|h| h.libre)
    }

    /// Pinta en una superficie libre y la da por ocupada. Vuelve cuando el dibujo está terminado.
    pub fn pintar(
        &mut self,
        pintar: impl FnOnce(&mut Destino) -> Result<(), String>,
    ) -> Result<Option<u32>, String> {
        let Some(hoja) = self.hojas.iter_mut().find(|h| h.libre) else {
            return Ok(None);
        };
        pintar(&mut Destino {
            fbo: hoja.marco as c_int,
            ancho: self.ancho as c_int,
            alto: self.alto as c_int,
            formato: self.formato.en_opengl()[0] as c_int,
        })?;
        // SAFETY: hay un contexto activo en este hilo.
        unsafe { glFinish() };
        hoja.libre = false;
        Ok(Some(hoja.superficie.id()))
    }
}

fn hoja(contexto: &Contexto, ancho: u32, alto: u32, formato: Formato) -> Result<Hoja, String> {
    let [interno, canales, tipo] = formato.en_opengl();
    let superficie = superficie(ancho as i32, alto as i32, formato).ok_or("sin memoria gráfica")?;
    let (mut textura, mut marco) = (0, 0);
    // SAFETY: el contexto está activo en este hilo, los nombres son locales y la superficie, que
    // vive en la hoja, tiene el tamaño y el formato que se declaran.
    let completo = unsafe {
        glGenTextures(1, &raw mut textura);
        glBindTexture(TEXTURA, textura);
        let unida = CGLTexImageIOSurface2D(
            contexto.0,
            TEXTURA,
            interno,
            ancho as c_int,
            alto as c_int,
            canales,
            tipo,
            from_ref::<IOSurface>(&superficie),
            0,
        ) == 0;
        glGenFramebuffers(1, &raw mut marco);
        glBindFramebuffer(MARCO, marco);
        glFramebufferTexture2D(MARCO, COLOR, TEXTURA, textura, 0);
        let estado = glCheckFramebufferStatus(MARCO);
        glBindFramebuffer(MARCO, 0);
        unida && estado == COMPLETO
    };
    let hoja = Hoja {
        superficie,
        textura,
        marco,
        libre: true,
    };
    if completo {
        Ok(hoja)
    } else {
        Err("no se puede pintar en la memoria compartida".to_owned())
    }
}

pub(crate) fn superficie(ancho: i32, alto: i32, formato: Formato) -> Option<CfRef<IOSurface>> {
    let (bytes, nombre) = formato.en_memoria();
    let [ancho, alto, bytes, formato] =
        [ancho, alto, bytes, nombre.cast_signed()].map(CFNumber::from_i32);
    // SAFETY: son constantes del sistema que valen siempre. Global es lo que deja encontrarla desde
    // la app por su número.
    let (claves, si) = unsafe {
        (
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
                kIOSurfaceIsGlobal,
            ]
            .map(|c| c.cast::<c_void>()),
            kCFBooleanTrue.cast::<c_void>(),
        )
    };
    let valores = [
        from_ref::<CFNumber>(&ancho).cast(),
        from_ref::<CFNumber>(&alto).cast(),
        from_ref::<CFNumber>(&bytes).cast(),
        from_ref::<CFNumber>(&formato).cast(),
        si,
    ];
    // SAFETY: claves y valores son objetos de CoreFoundation vivos, del tipo que espera cada clave.
    unsafe {
        let propiedades = CFDictionary::from_pairs(&claves, &valores);
        IOSurface::create(&propiedades)
    }
}

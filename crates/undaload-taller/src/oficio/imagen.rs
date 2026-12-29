//! Imágenes con ImageIO, que lee JPEG, PNG, WebP, AVIF, HEIC, JPEG XL, GIF, TIFF, BMP, PSD y los RAW de
//! las cámaras.

use std::ffi::c_void;
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::ptr::null;
use std::sync::Arc;

use rune_objc::cf::{
    CFData, CFDictionary, CFNumber, CFString, CFStringRef, CFTypeRef, CfRef, kCFBooleanFalse,
    kCFBooleanTrue,
};
use rune_objc::core_graphics::CGImage;

use super::mapa::{Mapa, Postura};
use super::sistema::*;
use crate::mensajes::{Detalle, Fallo, MAX_CUADROS, Medida, PUNTOS_IMAGEN, Toma};

/// Lo más que se reduce al decodificar: lo que admite el decodificador de JPEG.
const REDUCCION: usize = 8;

/// Los RAW de las cámaras, por su extensión, y cómo los llama macOS. Muchos son un TIFF con la miniatura delante: sin
/// decirle cuál es, da la miniatura por la foto, o no encuentra ninguna.
const RAW: [(&str, &str); 22] = [
    ("3fr", "com.hasselblad.3fr-raw-image"),
    ("arw", "com.sony.arw-raw-image"),
    ("cr2", "com.canon.cr2-raw-image"),
    ("cr3", "com.canon.cr3-raw-image"),
    ("crw", "com.canon.crw-raw-image"),
    ("dcr", "com.kodak.raw-image"),
    ("dng", "com.adobe.raw-image"),
    ("erf", "com.epson.raw-image"),
    ("fff", "com.hasselblad.fff-raw-image"),
    ("iiq", "com.phaseone.raw-image"),
    ("mos", "com.leafamerica.raw-image"),
    ("mrw", "com.konicaminolta.raw-image"),
    ("nef", "com.nikon.raw-image"),
    ("nrw", "com.nikon.nrw-raw-image"),
    ("pef", "com.pentax.raw-image"),
    ("raf", "com.fuji.raw-image"),
    ("raw", "com.panasonic.raw-image"),
    ("rw2", "com.panasonic.rw2-raw-image"),
    ("rwl", "com.leica.rwl-raw-image"),
    ("sr2", "com.sony.sr2-raw-image"),
    ("srf", "com.sony.raw-image"),
    ("srw", "com.samsung.raw-image"),
];

/// Cómo llama macOS al RAW que dice ser, si lo dice.
pub(super) fn raw_de(nombre: &str) -> Option<&'static str> {
    let (_, extension) = nombre.rsplit_once('.')?;
    RAW.iter()
        .find(|(suya, _)| extension.eq_ignore_ascii_case(suya))
        .map(|(_, tipo)| *tipo)
}

/// De qué clase es cada cosa.
mod clase {
    use rune_objc::cf::{
        CFArrayGetTypeID, CFDictionaryGetTypeID, CFNumberGetTypeID, CFStringGetTypeID, CFTypeID,
    };

    pub fn diccionario() -> CFTypeID {
        // SAFETY: no recibe nada.
        unsafe { CFDictionaryGetTypeID() }
    }
    pub fn texto() -> CFTypeID {
        // SAFETY: no recibe nada.
        unsafe { CFStringGetTypeID() }
    }
    pub fn numero() -> CFTypeID {
        // SAFETY: no recibe nada.
        unsafe { CFNumberGetTypeID() }
    }
    pub fn lista() -> CFTypeID {
        // SAFETY: no recibe nada.
        unsafe { CFArrayGetTypeID() }
    }
}

/// Un diccionario de propiedades.
pub(super) struct Datos(CfRef<CFDictionary>);

impl Datos {
    fn de(dado: *const CFDictionary) -> Option<Self> {
        // SAFETY: lo da una función «Copy» de ImageIO: es un diccionario con su referencia, o nada.
        unsafe { CfRef::from_create_rule(dado) }.map(Self)
    }

    fn valor(&self, clave: &str) -> Option<CFTypeRef> {
        let clave = CFString::from_str(clave);
        // SAFETY: las claves de estos diccionarios son textos.
        unsafe { self.0.get_raw(clave.as_type_ref()) }.filter(|v| !v.is_null())
    }

    /// El valor, si es de la clase que se espera.
    fn como<T>(&self, clave: &str, suya: rune_objc::cf::CFTypeID) -> Option<CfRef<T>> {
        let valor = self.valor(clave)?;
        // SAFETY: es un objeto vivo del diccionario; se comprueba de qué clase es antes de usarlo, y se
        // retiene porque es prestado.
        unsafe {
            (rune_objc::cf::CFGetTypeID(valor) == suya)
                .then(|| CfRef::from_get_rule(valor.cast::<T>()))
                .flatten()
        }
    }

    pub fn dentro(&self, clave: &str) -> Option<Self> {
        self.como::<CFDictionary>(clave, clase::diccionario())
            .map(Self)
    }

    pub fn texto(&self, clave: &str) -> Option<String> {
        let texto = self.como::<CFString>(clave, clase::texto())?;
        // Nadie pone aquí más que un nombre.
        let limpio: String = texto
            .to_string_utf8()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let limpio = limpio.trim();
        (!limpio.is_empty()).then(|| limpio.to_owned())
    }

    pub fn numero(&self, clave: &str) -> Option<f64> {
        self.como::<CFNumber>(clave, clase::numero())?
            .to_f64()
            .filter(|n| n.is_finite())
    }

    fn si(&self, clave: &str) -> bool {
        // SAFETY: `kCFBooleanTrue` es un objeto único que vale siempre.
        self.valor(clave) == Some(unsafe { kCFBooleanTrue }.cast())
            || self.numero(clave) == Some(1.0)
    }

    /// El primer número de una lista: así viene la sensibilidad.
    fn primero(&self, clave: &str) -> Option<f64> {
        use rune_objc::cf::CFArray;
        let lista = self.como::<CFArray>(clave, clase::lista())?;
        let valor = lista.get_raw(0).filter(|v| !v.is_null())?;
        // SAFETY: es un objeto vivo de la lista, y se comprueba su clase.
        let numero = unsafe {
            (rune_objc::cf::CFGetTypeID(valor) == clase::numero())
                .then(|| CfRef::from_get_rule(valor.cast::<CFNumber>()))
                .flatten()
        }?;
        numero.to_f64()
    }
}

/// De donde se lee una imagen.
pub(super) struct Fuente {
    suya: CfRef<CGImageSource>,
    tipo: String,
}

// SAFETY: ImageIO admite usar una fuente desde cualquier hilo; aquí, además, cada una la usa uno a la vez.
unsafe impl Send for Fuente {}

/// Lo que dice la cabecera de una imagen.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cabecera {
    /// Como está guardada.
    ancho: usize,
    alto: usize,
    pub postura: Postura,
}

impl Cabecera {
    pub fn medida(self) -> Medida {
        let (ancho, alto) = self.de_pie();
        Medida {
            ancho: ancho as f32,
            alto: alto as f32,
        }
    }

    pub fn de_pie(self) -> (usize, usize) {
        if self.postura.tumba() {
            (self.alto, self.ancho)
        } else {
            (self.ancho, self.alto)
        }
    }
}

unsafe extern "C" fn leer_archivo(
    suyo: *mut c_void,
    donde: *mut c_void,
    desde: i64,
    cuanto: usize,
) -> usize {
    // SAFETY: `suyo` es el `Arc<File>` de `proveedor`, que vive hasta `soltar_archivo`; el sistema da un
    // hueco de `cuanto` bytes.
    let (archivo, hueco) = unsafe {
        (
            &*suyo.cast::<File>(),
            std::slice::from_raw_parts_mut(donde.cast::<u8>(), cuanto),
        )
    };
    let mut hay = 0;
    while hay < cuanto {
        match archivo.read_at(&mut hueco[hay..], (desde.max(0) as u64) + hay as u64) {
            Ok(0) => break,
            Ok(n) => hay += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    hay
}

unsafe extern "C" fn soltar_archivo(suyo: *mut c_void) {
    // SAFETY: es el que se cedió en `proveedor`, y el sistema llama a esto una sola vez.
    drop(unsafe { Arc::from_raw(suyo.cast::<File>().cast_const()) });
}

/// Da un archivo al sistema sin cargarlo entero.
pub(super) fn proveedor(
    archivo: &Arc<File>,
) -> Result<CfRef<rune_objc::core_graphics::CGDataProvider>, Fallo> {
    let tamano = archivo.metadata().map_err(|_| Fallo::Danado)?.len();
    if tamano == 0 {
        return Err(Fallo::Danado);
    }
    let como = LeerDirecto {
        version: 0,
        puntero: None,
        soltar_puntero: None,
        leer: Some(leer_archivo),
        acabar: Some(soltar_archivo),
    };
    let suyo = Arc::into_raw(Arc::clone(archivo)).cast_mut().cast();
    // SAFETY: las funciones cumplen lo que pide cada una y el sistema copia la tabla.
    unsafe {
        let p = CGDataProviderCreateDirect(suyo, tamano as i64, &raw const como);
        CfRef::from_create_rule(p)
    }
    .ok_or(Fallo::Danado)
}

fn opciones(pares: &[(CFStringRef, CFTypeRef)]) -> CfRef<CFDictionary> {
    let (claves, valores): (Vec<_>, Vec<_>) =
        pares.iter().map(|(c, v)| (c.cast::<c_void>(), *v)).unzip();
    // SAFETY: claves y valores son objetos vivos de CoreFoundation, y el diccionario los retiene.
    unsafe { CFDictionary::from_pairs(&claves, &valores) }
}

impl Fuente {
    fn nueva(suya: *const CGImageSource) -> Result<Self, Fallo> {
        // SAFETY: lo da una función «Create» de ImageIO.
        let suya = unsafe { CfRef::from_create_rule(suya) }.ok_or(Fallo::Desconocido)?;
        // SAFETY: la fuente está viva; el texto es prestado y se retiene.
        let tipo = unsafe { CfRef::<CFString>::from_get_rule(CGImageSourceGetType(suya.as_ptr())) }
            .ok_or(Fallo::Desconocido)?
            .to_string_utf8();
        // ImageIO también abre PDF y otras cosas que aquí van por su camino.
        if tipo == "com.adobe.pdf" {
            return Err(Fallo::Desconocido);
        }
        Ok(Self { suya, tipo })
    }

    /// `raw` es el que dice ser por su nombre. macOS lo comprueba: si por dentro es otra cosa, se abre como lo que es.
    pub fn de_archivo(archivo: &Arc<File>, raw: Option<&'static str>) -> Result<Self, Fallo> {
        let datos = proveedor(archivo)?;
        if let Some(raw) = raw {
            let tipo = CFString::from_str(raw);
            // SAFETY: la constante vale siempre; el proveedor y las opciones están vivos.
            let suya = unsafe {
                let con = opciones(&[(kCGImageSourceTypeIdentifierHint, tipo.as_type_ref())]);
                CGImageSourceCreateWithDataProvider(datos.as_ptr(), con.as_ptr())
            };
            if let Ok(suya) = Self::nueva(suya)
                && suya.tipo == raw
                && suya.cabecera(0).is_ok()
            {
                return Ok(suya);
            }
        }
        // SAFETY: el proveedor está vivo y la fuente lo retiene.
        Self::nueva(unsafe { CGImageSourceCreateWithDataProvider(datos.as_ptr(), null()) })
    }

    pub fn de_bytes(bytes: &[u8]) -> Result<Self, Fallo> {
        let datos = CFData::from_bytes(bytes);
        // SAFETY: los datos están vivos y la fuente los retiene.
        Self::nueva(unsafe { CGImageSourceCreateWithData(datos.as_ptr(), null()) })
    }

    /// ¿Reconoce macOS una imagen en este principio? Para saberlo del archivo entero se lo lee entero.
    pub fn lo_es(principio: &[u8]) -> bool {
        let datos = CFData::from_bytes(principio);
        // SAFETY: la fuente recién creada y los datos están vivos; del tipo solo se mira si lo hay.
        unsafe {
            CfRef::from_create_rule(CGImageSourceCreateIncremental(null())).is_some_and(|suya| {
                CGImageSourceUpdateData(suya.as_ptr(), datos.as_ptr(), false);
                !CGImageSourceGetType(suya.as_ptr()).is_null()
            })
        }
    }

    /// Lo que mide una imagen de la que solo se tiene el principio.
    pub fn medir_principio(bytes: &[u8]) -> Option<Medida> {
        let datos = CFData::from_bytes(bytes);
        // SAFETY: la fuente recién creada y los datos están vivos.
        let suya = unsafe {
            let suya = CfRef::from_create_rule(CGImageSourceCreateIncremental(null()))?;
            CGImageSourceUpdateData(suya.as_ptr(), datos.as_ptr(), false);
            suya
        };
        let fuente = Self {
            suya,
            tipo: String::new(),
        };
        fuente.cabecera(0).ok().map(Cabecera::medida)
    }

    pub fn cuantos(&self) -> usize {
        // SAFETY: la fuente está viva.
        unsafe { CGImageSourceGetCount(self.suya.as_ptr()) }
    }

    /// Los cuadros de una animación. Un TIFF de varias páginas también los tiene, y un icono, tamaños.
    pub fn cuadros(&self) -> usize {
        self.cuantos().clamp(1, MAX_CUADROS)
    }

    fn propiedades(&self, cual: usize) -> Option<Datos> {
        // SAFETY: la fuente está viva; un número de más devuelve nada.
        Datos::de(unsafe { CGImageSourceCopyPropertiesAtIndex(self.suya.as_ptr(), cual, null()) })
    }

    pub fn cabecera(&self, cual: usize) -> Result<Cabecera, Fallo> {
        let datos = self.propiedades(cual).ok_or(Fallo::Danado)?;
        let lado = |clave| {
            datos
                .numero(clave)
                .filter(|n| (1.0..=f64::from(u32::MAX)).contains(n))
                .map(|n| n as usize)
        };
        let (Some(ancho), Some(alto)) = (lado("PixelWidth"), lado("PixelHeight")) else {
            return Err(Fallo::Danado);
        };
        if ancho as u64 * alto as u64 > PUNTOS_IMAGEN {
            return Err(Fallo::Demasiado);
        }
        Ok(Cabecera {
            ancho,
            alto,
            postura: Postura::de_exif(datos.numero("Orientation").unwrap_or(1.0) as i64),
        })
    }

    /// La imagen como está guardada, con su perfil y sus bits.
    pub fn original(&self, cual: usize) -> Result<CfRef<CGImage>, Fallo> {
        // SAFETY: la constante vale siempre.
        let sin_guardar = unsafe { (kCGImageSourceShouldCache, kCFBooleanFalse.cast()) };
        self.crear(cual, &[sin_guardar])
    }

    fn crear(
        &self,
        cual: usize,
        con: &[(CFStringRef, CFTypeRef)],
    ) -> Result<CfRef<CGImage>, Fallo> {
        let con = opciones(con);
        // SAFETY: la fuente y las opciones están vivas; lo devuelto trae su referencia.
        let imagen = unsafe {
            CfRef::from_create_rule(CGImageSourceCreateImageAtIndex(
                self.suya.as_ptr(),
                cual,
                con.as_ptr(),
            ))
        };
        imagen.ok_or_else(|| self.por_que())
    }

    fn miniatura(&self, cual: usize, lado: usize) -> Result<CfRef<CGImage>, Fallo> {
        let lado = CFNumber::from_i64(lado as i64);
        // SAFETY: las constantes valen siempre, y la fuente y las opciones están vivas.
        let imagen = unsafe {
            let con = opciones(&[
                (
                    kCGImageSourceCreateThumbnailFromImageAlways,
                    kCFBooleanTrue.cast(),
                ),
                (kCGImageSourceThumbnailMaxPixelSize, lado.as_type_ref()),
            ]);
            CfRef::from_create_rule(CGImageSourceCreateThumbnailAtIndex(
                self.suya.as_ptr(),
                cual,
                con.as_ptr(),
            ))
        };
        imagen.ok_or_else(|| self.por_que())
    }

    fn por_que(&self) -> Fallo {
        /// `kCGImageStatusUnknownType`.
        const NO_SE_SABE: i32 = -3;
        // SAFETY: la fuente está viva.
        match unsafe { CGImageSourceGetStatus(self.suya.as_ptr()) } {
            NO_SE_SABE => Fallo::Desconocido,
            _ => Fallo::Danado,
        }
    }

    /// La decodifica de pie, con al menos `escala` de su tamaño si cabe en `puntos`.
    pub fn decodificar(&self, cual: usize, escala: f64, puntos: usize) -> Result<Mapa, Fallo> {
        let cab = self.cabecera(cual)?;
        let (ancho, alto) = cab.de_pie();
        let mut entre = 1;
        while entre < REDUCCION && 1.0 / (entre * 2) as f64 >= escala {
            entre *= 2;
        }
        while (ancho / entre).max(1) * (alto / entre).max(1) > puntos {
            entre *= 2;
        }
        let imagen = if entre == 1 {
            self.original(cual)?
        } else if self.tipo.contains("raw-image") || entre > REDUCCION {
            self.miniatura(cual, ancho.max(alto).div_ceil(entre))?
        } else {
            let factor = CFNumber::from_i64(entre as i64);
            // SAFETY: las constantes valen siempre.
            let (sin_guardar, reducida) = unsafe {
                (
                    (kCGImageSourceShouldCache, kCFBooleanFalse.cast()),
                    (kCGImageSourceSubsampleFactor, factor.as_type_ref()),
                )
            };
            self.crear(cual, &[sin_guardar, reducida])?
        };
        let mapa = Mapa::de(
            &imagen,
            cab.postura,
            ancho.div_ceil(entre),
            alto.div_ceil(entre),
        )?;
        // De algunos AVIF macOS da la medida, no sabe sacar los puntos y no dice que ha fallado: sería una foto invisible.
        // Una imagen opaca sin un solo punto tampoco puede ser otra cosa.
        if (!mapa.transparente || self.tipo == "public.avif") && mapa.vacio() {
            return Err(Fallo::SinSoporte);
        }
        Ok(mapa)
    }

    pub fn detalle(&self, cual: usize) -> Result<Detalle, Fallo> {
        let medida = self.cabecera(cual)?.medida();
        let datos = self.propiedades(cual).ok_or(Fallo::Danado)?;
        let cuantos = self.cuadros();
        // SAFETY: la fuente está viva.
        let de_todo = Datos::de(unsafe { CGImageSourceCopyProperties(self.suya.as_ptr(), null()) });
        let (cuadros, vueltas) = if cuantos > 1 {
            self.ritmo(cuantos, de_todo.as_ref())
        } else {
            (Vec::new(), 0)
        };
        Ok(Detalle {
            medida,
            formato: self.tipo.clone(),
            perfil: datos.texto("ProfileName"),
            bits: datos.numero("Depth").map(|b| b as u32),
            transparente: datos.si("HasAlpha"),
            resolucion: datos.numero("DPIWidth").filter(|r| *r > 0.0),
            cuadros,
            vueltas,
            toma: toma(&datos),
            histograma: Default::default(),
        })
    }

    /// Cuánto dura cada cuadro y cuántas veces se repite. Vacío si no es una animación.
    fn ritmo(&self, cuantos: usize, de_todo: Option<&Datos>) -> (Vec<f32>, u32) {
        /// Lo que tarda un cuadro que no lo dice, o que dice tan poco que nadie le hace caso.
        const DE_SERIE: f64 = 0.1;
        let Some(clase) = ["{GIF}", "{PNG}", "{WebP}", "{HEICS}", "{AVIS}"]
            .into_iter()
            .find(|c| {
                self.propiedades(0)
                    .and_then(|d| d.dentro(c))
                    .is_some_and(|d| d.numero("DelayTime").is_some())
            })
        else {
            return (Vec::new(), 0);
        };
        let cuadros = (0..cuantos)
            .map(|i| {
                let suyo = self.propiedades(i).and_then(|d| d.dentro(clase));
                let dura = suyo
                    .and_then(|d| {
                        d.numero("UnclampedDelayTime")
                            .filter(|t| *t > 0.0)
                            .or_else(|| d.numero("DelayTime"))
                    })
                    .filter(|t| (0.011..=3600.0).contains(t));
                dura.unwrap_or(DE_SERIE) as f32
            })
            .collect();
        let vueltas = de_todo
            .and_then(|d| d.dentro(clase))
            .and_then(|d| d.numero("LoopCount"))
            .unwrap_or(0.0);
        (cuadros, vueltas as u32)
    }
}

fn toma(datos: &Datos) -> Toma {
    let (exif, tiff) = (datos.dentro("{Exif}"), datos.dentro("{TIFF}"));
    let de = |clave| {
        exif.as_ref()
            .and_then(|d| d.numero(clave))
            .filter(|n| *n > 0.0)
    };
    let marca = tiff.as_ref().and_then(|d| d.texto("Make"));
    let modelo = tiff.as_ref().and_then(|d| d.texto("Model"));
    let camara = match (marca, modelo) {
        // «Canon» y «Canon EOS 5D»: la marca ya va dentro.
        (Some(marca), Some(modelo)) => {
            let primera = marca.split(' ').next().unwrap_or(&marca);
            Some(
                if modelo.to_lowercase().starts_with(&primera.to_lowercase()) {
                    modelo
                } else {
                    format!("{marca} {modelo}")
                },
            )
        }
        (marca, modelo) => modelo.or(marca),
    };
    Toma {
        camara,
        objetivo: exif.as_ref().and_then(|d| d.texto("LensModel")),
        exposicion: de("ExposureTime"),
        apertura: de("FNumber"),
        iso: exif
            .as_ref()
            .and_then(|d| d.primero("ISOSpeedRatings"))
            .map(|n| n as u32),
        focal: de("FocalLength"),
        fecha: exif.as_ref().and_then(|d| d.texto("DateTimeOriginal")),
        con_sitio: datos.dentro("{GPS}").is_some(),
    }
}

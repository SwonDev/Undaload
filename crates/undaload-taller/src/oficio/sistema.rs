//! Lo que se usa de macOS para leer y Rune no trae: ImageIO, los PDF de CoreGraphics y libarchive.

use std::ffi::{c_char, c_int, c_long, c_void};

use rune_objc::cf::{CFDataRef, CFDictionaryRef, CFStringRef};
use rune_objc::core_graphics::{CGContext, CGContextRef, CGDataProviderRef, CGImageRef};
use rune_objc::runtime::{CGAffineTransform, CGRect};

/// Un objeto del sistema del que solo se tiene la dirección.
macro_rules! opaco {
    ($($(#[$nota:meta])* $nombre:ident;)*) => {$(
        $(#[$nota])*
        #[repr(C)]
        pub(crate) struct $nombre([u8; 0]);
    )*};
}

opaco! {
    /// De donde ImageIO lee una imagen.
    CGImageSource;
    /// Donde ImageIO escribe una imagen.
    CGImageDestination;
    /// Donde van a parar los bytes que se escriben.
    CGDataConsumer;
    /// Un PDF.
    CGPDFDocument;
    /// Una página, que es de su PDF.
    CGPDFPage;
    /// Un comprimido.
    Archive;
    /// Algo de un comprimido.
    ArchiveEntry;
}

#[repr(C)]
pub(crate) struct LeerDirecto {
    pub version: u32,
    pub puntero: Option<unsafe extern "C" fn(*mut c_void) -> *const c_void>,
    pub soltar_puntero: Option<unsafe extern "C" fn(*mut c_void, *const c_void)>,
    pub leer: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, i64, usize) -> usize>,
    pub acabar: Option<unsafe extern "C" fn(*mut c_void)>,
}

#[repr(C)]
pub(crate) struct Escribir {
    pub poner: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> usize>,
    pub acabar: Option<unsafe extern "C" fn(*mut c_void)>,
}

/// `kCGInterpolationNone`.
pub(crate) const SIN_SUAVIZAR: c_int = 1;
/// `kCGInterpolationHigh`.
pub(crate) const SUAVE: c_int = 3;
/// `kCGPDFCropBox`.
pub(crate) const RECORTADA: c_int = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CGDataProviderCreateDirect(
        suyo: *mut c_void,
        tamano: i64,
        como: *const LeerDirecto,
    ) -> CGDataProviderRef;
    pub(crate) fn CGDataProviderCreateWithData(
        suyo: *mut c_void,
        datos: *const c_void,
        tamano: usize,
        soltar: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize)>,
    ) -> CGDataProviderRef;
    pub(crate) fn CGDataConsumerCreate(
        suyo: *mut c_void,
        como: *const Escribir,
    ) -> *const CGDataConsumer;
    pub(crate) fn CGPDFContextCreate(
        donde: *const CGDataConsumer,
        caja: *const CGRect,
        datos: CFDictionaryRef,
    ) -> CGContextRef;
    pub(crate) fn CGContextBeginPage(c: *mut CGContext, caja: *const CGRect);
    pub(crate) fn CGContextEndPage(c: *mut CGContext);
    pub(crate) fn CGPDFContextClose(c: *mut CGContext);
    pub(crate) fn CGContextSetInterpolationQuality(c: CGContextRef, calidad: c_int);
    pub(crate) fn CGContextClipToRect(c: CGContextRef, donde: CGRect);
    pub(crate) fn CGContextConcatCTM(c: CGContextRef, t: CGAffineTransform);
    pub(crate) fn CGContextFillRect(c: CGContextRef, donde: CGRect);
    pub(crate) fn CGPDFDocumentCreateWithProvider(p: CGDataProviderRef) -> *const CGPDFDocument;
    pub(crate) fn CGPDFDocumentGetNumberOfPages(d: *const CGPDFDocument) -> usize;
    pub(crate) fn CGPDFDocumentIsUnlocked(d: *const CGPDFDocument) -> bool;
    pub(crate) fn CGPDFDocumentUnlockWithPassword(
        d: *const CGPDFDocument,
        clave: *const c_char,
    ) -> bool;
    pub(crate) fn CGPDFDocumentGetPage(d: *const CGPDFDocument, n: usize) -> *const CGPDFPage;
    pub(crate) fn CGPDFPageGetBoxRect(p: *const CGPDFPage, caja: c_int) -> CGRect;
    pub(crate) fn CGPDFPageGetRotationAngle(p: *const CGPDFPage) -> c_int;
    pub(crate) fn CGPDFPageGetDictionary(p: *const CGPDFPage) -> *const c_void;
    pub(crate) fn CGPDFDictionaryGetArray(
        d: *const c_void,
        clave: *const c_char,
        donde: *mut *const c_void,
    ) -> bool;
    pub(crate) fn CGPDFArrayGetCount(a: *const c_void) -> usize;
    pub(crate) fn CGPDFDocumentGetCatalog(d: *const CGPDFDocument) -> *const c_void;
    pub(crate) fn CGPDFDictionaryGetDictionary(
        d: *const c_void,
        clave: *const c_char,
        donde: *mut *const c_void,
    ) -> bool;
    pub(crate) fn CGPDFDictionaryGetInteger(
        d: *const c_void,
        clave: *const c_char,
        donde: *mut c_long,
    ) -> bool;
    pub(crate) fn CGPDFDictionaryGetName(
        d: *const c_void,
        clave: *const c_char,
        donde: *mut *const c_char,
    ) -> bool;
    pub(crate) fn CGPDFDictionaryGetString(
        d: *const c_void,
        clave: *const c_char,
        donde: *mut *const c_void,
    ) -> bool;
    pub(crate) fn CGPDFStringCopyTextString(t: *const c_void) -> CFStringRef;
    pub(crate) fn CGPDFArrayGetInteger(a: *const c_void, cual: usize, donde: *mut c_long) -> bool;
    pub(crate) fn CGPDFArrayGetDictionary(
        a: *const c_void,
        cual: usize,
        donde: *mut *const c_void,
    ) -> bool;
    pub(crate) fn CGContextDrawPDFPage(c: CGContextRef, p: *const CGPDFPage);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    pub(crate) static kCGImageSourceTypeIdentifierHint: CFStringRef;
    pub(crate) static kCGImageSourceShouldCache: CFStringRef;
    pub(crate) static kCGImageSourceSubsampleFactor: CFStringRef;
    pub(crate) static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
    pub(crate) static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
    pub(crate) static kCGImageDestinationLossyCompressionQuality: CFStringRef;

    pub(crate) fn CGImageSourceCreateWithDataProvider(
        p: CGDataProviderRef,
        opciones: CFDictionaryRef,
    ) -> *const CGImageSource;
    pub(crate) fn CGImageSourceCreateWithData(
        datos: CFDataRef,
        opciones: CFDictionaryRef,
    ) -> *const CGImageSource;
    pub(crate) fn CGImageSourceCreateIncremental(opciones: CFDictionaryRef)
    -> *const CGImageSource;
    pub(crate) fn CGImageSourceUpdateData(f: *const CGImageSource, datos: CFDataRef, fin: bool);
    pub(crate) fn CGImageSourceGetCount(f: *const CGImageSource) -> usize;
    pub(crate) fn CGImageSourceGetType(f: *const CGImageSource) -> CFStringRef;
    pub(crate) fn CGImageSourceGetStatus(f: *const CGImageSource) -> i32;
    pub(crate) fn CGImageSourceCopyProperties(
        f: *const CGImageSource,
        opciones: CFDictionaryRef,
    ) -> CFDictionaryRef;
    pub(crate) fn CGImageSourceCopyPropertiesAtIndex(
        f: *const CGImageSource,
        cual: usize,
        opciones: CFDictionaryRef,
    ) -> CFDictionaryRef;
    pub(crate) fn CGImageSourceCreateImageAtIndex(
        f: *const CGImageSource,
        cual: usize,
        opciones: CFDictionaryRef,
    ) -> CGImageRef;
    pub(crate) fn CGImageSourceCreateThumbnailAtIndex(
        f: *const CGImageSource,
        cual: usize,
        opciones: CFDictionaryRef,
    ) -> CGImageRef;
    pub(crate) fn CGImageDestinationCreateWithDataConsumer(
        c: *const CGDataConsumer,
        tipo: CFStringRef,
        cuantas: usize,
        opciones: CFDictionaryRef,
    ) -> *const CGImageDestination;
    pub(crate) fn CGImageDestinationAddImage(
        d: *const CGImageDestination,
        imagen: CGImageRef,
        propiedades: CFDictionaryRef,
    );
    pub(crate) fn CGImageDestinationFinalize(d: *const CGImageDestination) -> bool;
}

/// `kCFStringNormalizationFormC`: cada letra con su tilde, y no la letra y la tilde aparte.
pub(crate) const JUNTAS: isize = 2;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CFStringCreateMutableCopy(
        con: *const c_void,
        tope: isize,
        texto: CFStringRef,
    ) -> CFStringRef;
    pub(crate) fn CFStringNormalize(texto: CFStringRef, forma: isize);
}

/// Lo que contestan casi todas las funciones de libarchive.
pub(crate) const BIEN: c_int = 0;
pub(crate) const FIN: c_int = 1;
/// Se puede seguir, con algún reparo.
pub(crate) const CON_REPAROS: c_int = -20;
/// Un archivo, y no una carpeta ni un enlace.
pub(crate) const ES_ARCHIVO: u32 = 0o100_000;

#[link(name = "archive")]
unsafe extern "C" {
    pub(crate) fn archive_read_new() -> *mut Archive;
    pub(crate) fn archive_read_free(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_filter_gzip(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_filter_bzip2(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_filter_xz(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_zip_seekable(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_zip_streamable(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_rar(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_rar5(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_7zip(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_support_format_tar(a: *mut Archive) -> c_int;
    pub(crate) fn archive_read_add_passphrase(a: *mut Archive, clave: *const c_char) -> c_int;
    pub(crate) fn archive_read_open_fd(a: *mut Archive, fd: c_int, bloque: usize) -> c_int;
    pub(crate) fn archive_read_next_header(a: *mut Archive, e: *mut *mut ArchiveEntry) -> c_int;
    pub(crate) fn archive_read_data(a: *mut Archive, donde: *mut c_void, cuanto: usize) -> isize;
    pub(crate) fn archive_error_string(a: *mut Archive) -> *const c_char;
    pub(crate) fn archive_entry_pathname_utf8(e: *mut ArchiveEntry) -> *const c_char;
    pub(crate) fn archive_entry_pathname(e: *mut ArchiveEntry) -> *const c_char;
    pub(crate) fn archive_entry_size(e: *mut ArchiveEntry) -> i64;
    pub(crate) fn archive_entry_filetype(e: *mut ArchiveEntry) -> u16;
    pub(crate) fn archive_entry_is_encrypted(e: *mut ArchiveEntry) -> c_int;
}

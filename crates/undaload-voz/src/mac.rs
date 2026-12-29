//! Lo que se le pide a macOS: descomprimir, pasar caracteres chinos a pinyin y saber si algo está sonando.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::time::{Duration, Instant};

use crate::RITMO;

type Estado = i32;
type Ref = *const c_void;

/// Cómo son las muestras (`AudioStreamBasicDescription`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Formato {
    ritmo: f64,
    clase: u32,
    marcas: u32,
    octetos_por_paquete: u32,
    cuadros_por_paquete: u32,
    octetos_por_cuadro: u32,
    pistas: u32,
    bits: u32,
    reservado: u32,
}

impl Formato {
    /// Coma flotante de 32 bits, con las pistas entrelazadas.
    pub(crate) fn de(pistas: u32) -> Self {
        /// `kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked`.
        const FLOTANTE_Y_JUNTO: u32 = 1 | 8;
        Self {
            ritmo: f64::from(RITMO),
            clase: u32::from_be_bytes(*b"lpcm"),
            marcas: FLOTANTE_Y_JUNTO,
            octetos_por_paquete: 4 * pistas,
            cuadros_por_paquete: 1,
            octetos_por_cuadro: 4 * pistas,
            pistas,
            bits: 32,
            reservado: 0,
        }
    }
}

/// Un hueco para muestras (`AudioBuffer`).
#[repr(C)]
#[derive(Debug)]
pub(crate) struct Hueco {
    pub pistas: u32,
    pub octetos: u32,
    pub datos: *mut c_void,
}

/// `AudioBufferList` con un solo hueco, que es lo que hay con las pistas entrelazadas.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct Huecos {
    pub cuantos: u32,
    pub uno: Hueco,
}

/// Qué se le pregunta a CoreAudio (`AudioObjectPropertyAddress`).
#[repr(C)]
struct Pregunta {
    cual: u32,
    donde: u32,
    parte: u32,
}

type Lee = extern "C" fn(*mut c_void, i64, u32, *mut c_void, *mut u32) -> Estado;
type Mide = extern "C" fn(*mut c_void) -> i64;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioFileOpenWithCallbacks(
        dato: *mut c_void,
        lee: Lee,
        escribe: Ref,
        mide: Mide,
        cambia: Ref,
        clase: u32,
        archivo: *mut Ref,
    ) -> Estado;
    fn AudioFileClose(archivo: Ref) -> Estado;
    fn ExtAudioFileWrapAudioFileID(archivo: Ref, escribir: u8, sale: *mut Ref) -> Estado;
    fn ExtAudioFileSetProperty(archivo: Ref, cual: u32, mide: u32, dato: Ref) -> Estado;
    fn ExtAudioFileRead(archivo: Ref, cuadros: *mut u32, huecos: *mut Huecos) -> Estado;
    fn ExtAudioFileDispose(archivo: Ref) -> Estado;
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        objeto: u32,
        pregunta: *const Pregunta,
        mide_matiz: u32,
        matiz: Ref,
        mide: *mut u32,
        dato: *mut c_void,
    ) -> Estado;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFStringTransformMandarinLatin: Ref;
    fn CFStringCreateMutable(reserva: Ref, tope: isize) -> *mut c_void;
    fn CFStringAppendCString(texto: *mut c_void, letras: *const c_char, clase: u32);
    fn CFStringTransform(texto: *mut c_void, trozo: *mut c_void, cual: Ref, al_reves: u8) -> u8;
    fn CFStringGetLength(texto: Ref) -> isize;
    fn CFStringGetCString(texto: Ref, sale: *mut c_char, cabe: isize, clase: u32) -> u8;
    fn CFStringCreateWithCString(reserva: Ref, letras: *const c_char, clase: u32) -> Ref;
    fn CFPreferencesGetAppBooleanValue(clave: Ref, app: Ref, existe: *mut u8) -> u8;
    fn CFRelease(cosa: Ref);
}

const UTF8: u32 = 0x0800_0100;

extern "C" fn lee(
    dato: *mut c_void,
    desde: i64,
    cuantos: u32,
    sale: *mut c_void,
    van: *mut u32,
) -> Estado {
    // SAFETY: `dato` es la dirección del `&[u8]` que `descomprimir` mantiene vivo mientras el archivo está abierto.
    let bytes = unsafe { *dato.cast::<&[u8]>() };
    let resto = usize::try_from(desde)
        .ok()
        .and_then(|d| bytes.get(d..))
        .unwrap_or(&[]);
    let toca = resto.len().min(cuantos as usize);
    // SAFETY: AudioToolbox da sitio para `cuantos` octetos en `sale` y un número en `van`; `toca` no pasa de ahí.
    unsafe {
        ptr::copy_nonoverlapping(resto.as_ptr(), sale.cast::<u8>(), toca);
        *van = toca as u32;
    }
    0
}

extern "C" fn mide(dato: *mut c_void) -> i64 {
    // SAFETY: como en `lee`.
    unsafe { *dato.cast::<&[u8]>() }.len() as i64
}

/// Un M4A en memoria, en muestras a [`RITMO`] con esas pistas entrelazadas.
pub(crate) fn descomprimir(m4a: &[u8], pistas: u32) -> Option<Vec<f32>> {
    /// `kExtAudioFileProperty_ClientDataFormat`.
    const COMO_LO_QUIERO: u32 = u32::from_be_bytes(*b"cfmt");
    const TANDA: usize = 8192;
    let mut bytes = m4a;
    let dato = (&raw mut bytes).cast::<c_void>();
    let formato = Formato::de(pistas);
    let mut muestras = Vec::new();
    let mut tanda = vec![0f32; TANDA * pistas as usize];
    // SAFETY: todo lo que se pasa vive hasta el final del bloque. Cada archivo que se abre se cierra, y antes el de
    // fuera que el de dentro. `tanda` tiene sitio para los cuadros que se piden.
    unsafe {
        let (mut archivo, mut lector) = (ptr::null(), ptr::null());
        if AudioFileOpenWithCallbacks(
            dato,
            lee,
            ptr::null(),
            mide,
            ptr::null(),
            0,
            &raw mut archivo,
        ) != 0
        {
            return None;
        }
        let abierto = ExtAudioFileWrapAudioFileID(archivo, 0, &raw mut lector) == 0;
        let mut bien = abierto
            && ExtAudioFileSetProperty(
                lector,
                COMO_LO_QUIERO,
                size_of::<Formato>() as u32,
                (&raw const formato).cast(),
            ) == 0;
        while bien {
            let mut cuadros = TANDA as u32;
            let octetos = (tanda.len() * 4) as u32;
            let hueco = Hueco {
                pistas,
                octetos,
                datos: tanda.as_mut_ptr().cast(),
            };
            let mut huecos = Huecos {
                cuantos: 1,
                uno: hueco,
            };
            bien = ExtAudioFileRead(lector, &raw mut cuadros, &raw mut huecos) == 0;
            if !bien || cuadros == 0 {
                break;
            }
            muestras.extend_from_slice(&tanda[..(cuadros * pistas) as usize]);
        }
        if abierto {
            ExtAudioFileDispose(lector);
        }
        AudioFileClose(archivo);
        (bien && !muestras.is_empty()).then_some(muestras)
    }
}

/// «你好» en «nǐ hǎo», con el diccionario de macOS. Lo que no es chino se queda como está.
pub(crate) fn a_pinyin(texto: &str) -> Option<String> {
    let letras = std::ffi::CString::new(texto).ok()?;
    // SAFETY: `letras` acaba en cero y vive más que la llamada; el texto creado se suelta una vez, y el hueco mide lo
    // que se dice: cada carácter ocupa cuatro octetos como mucho, y el cero del final.
    unsafe {
        let suyo = CFStringCreateMutable(ptr::null(), 0);
        if suyo.is_null() {
            return None;
        }
        CFStringAppendCString(suyo, letras.as_ptr(), UTF8);
        CFStringTransform(suyo, ptr::null_mut(), kCFStringTransformMandarinLatin, 0);
        let cabe = CFStringGetLength(suyo) * 4 + 1;
        let mut hueco = vec![0u8; cabe.max(1) as usize];
        let bien = CFStringGetCString(suyo, hueco.as_mut_ptr().cast(), cabe, UTF8) != 0;
        CFRelease(suyo);
        bien.then(|| {
            CStr::from_bytes_until_nul(&hueco)
                .ok()?
                .to_str()
                .ok()
                .map(str::to_owned)
        })?
    }
}

/// `kAudioObjectPropertyScopeGlobal`.
const EN_GENERAL: u32 = u32::from_be_bytes(*b"glob");

/// `kAudioObjectPropertyScopeOutput`.
const AL_SALIR: u32 = u32::from_be_bytes(*b"outp");

fn preguntar(objeto: u32, cual: &[u8; 4], donde: u32) -> Option<u32> {
    let pregunta = Pregunta {
        cual: u32::from_be_bytes(*cual),
        donde,
        parte: 0,
    };
    let (mut dato, mut mide) = (0u32, 4u32);
    // SAFETY: lo que se pregunta con esto mide cuatro octetos, que es lo que se dice en `mide`.
    let estado = unsafe {
        AudioObjectGetPropertyData(
            objeto,
            &raw const pregunta,
            0,
            ptr::null(),
            &raw mut mide,
            (&raw mut dato).cast(),
        )
    };
    (estado == 0).then_some(dato)
}

/// `kAudioObjectSystemObject`.
const EL_MAC: u32 = 1;

/// ¿Está en marcha ese aparato, sea quien sea quien lo usa?
fn en_marcha(cual: &[u8; 4]) -> bool {
    /// `kAudioDevicePropertyDeviceIsRunningSomewhere`.
    const EN_ALGUN_SITIO: &[u8; 4] = b"gone";
    preguntar(EL_MAC, cual, EN_GENERAL)
        .filter(|&a| a != 0)
        .and_then(|a| preguntar(a, EN_ALGUN_SITIO, EN_GENERAL))
        .is_some_and(|s| s != 0)
}

/// Alguna app está usando el micrófono: una llamada, un dictado o una grabación. No escucha ni pide permiso.
#[must_use]
pub fn microfono_en_uso() -> bool {
    en_marcha(b"dIn ")
}

/// Por la salida de sonido ya va algo, de la app que sea. Con lo nuestro sonando también dice que sí.
#[must_use]
pub fn sonando_algo() -> bool {
    en_marcha(b"dOut")
}

/// El Mac está en silencio: el altavoz, o lo que haya conectado, mudo o con el volumen a cero. Si no sabe decirlo, no.
#[must_use]
pub fn sin_volumen() -> bool {
    /// `kAudioDevicePropertyMute` y `kAudioHardwareServiceDeviceProperty_VirtualMainVolume`, que es de coma flotante.
    const MUDO: &[u8; 4] = b"mute";
    const VOLUMEN: &[u8; 4] = b"vmvc";
    let Some(salida) = preguntar(EL_MAC, b"dOut", EN_GENERAL).filter(|&a| a != 0) else {
        return false;
    };
    preguntar(salida, MUDO, AL_SALIR).is_some_and(|m| m != 0)
        || preguntar(salida, VOLUMEN, AL_SALIR).is_some_and(|v| f32::from_bits(v) <= 0.0)
}

/// «Reproducir efectos de sonido de la interfaz», en Ajustes del Sistema. Sin tocarlo, está puesto.
#[must_use]
pub fn efectos_de_interfaz() -> bool {
    // SAFETY: las dos cadenas acaban en cero, se crean aquí y se sueltan una vez cada una.
    unsafe {
        let crea = |t: &CStr| CFStringCreateWithCString(ptr::null(), t.as_ptr(), UTF8);
        let (clave, app) = (
            crea(c"com.apple.sound.uiaudio.enabled"),
            crea(c".GlobalPreferences"),
        );
        if clave.is_null() || app.is_null() {
            return true;
        }
        let mut existe = 0u8;
        let puesto = CFPreferencesGetAppBooleanValue(clave, app, &raw mut existe) != 0;
        CFRelease(clave);
        CFRelease(app);
        existe == 0 || puesto
    }
}

/// `AudioTimeStamp`: cuándo se va a oír lo que se pide.
#[repr(C)]
pub(crate) struct Sello {
    _muestra: f64,
    /// En el reloj del Mac.
    hora: u64,
    _ritmo: f64,
    _palabra: u64,
    _cinta: [u32; 6],
    marcas: u32,
    _reserva: u32,
}

#[repr(C)]
#[derive(Default)]
struct Escala {
    por: u32,
    entre: u32,
}

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(sale: *mut Escala) -> i32;
}

impl Sello {
    /// El momento en que sale del Mac. Sin hora, ahora mismo.
    pub(crate) fn instante(&self) -> Instant {
        /// `kAudioTimeStampHostTimeValid`.
        const CON_HORA: u32 = 2;
        let ahora = Instant::now();
        if self.marcas & CON_HORA == 0 {
            return ahora;
        }
        let mut escala = Escala::default();
        // SAFETY: la primera no recibe nada, y la segunda escribe dos enteros donde se le dice.
        let (hoy, bien) = unsafe { (mach_absolute_time(), mach_timebase_info(&raw mut escala)) };
        if bien != 0 || escala.entre == 0 {
            return ahora;
        }
        let nanos = u128::from(self.hora.saturating_sub(hoy)) * u128::from(escala.por)
            / u128::from(escala.entre);
        // Más de un segundo no es una hora de verdad.
        ahora + Duration::from_nanos(nanos.min(1_000_000_000) as u64)
    }
}

/// Lo que tarda en oírse lo que sale del Mac: poco en los altavoces, y más en unos auriculares sin cable.
pub(crate) fn lo_que_tarda_en_salir() -> Duration {
    /// `kAudioDevicePropertyLatency`, en muestras.
    const TARDA: &[u8; 4] = b"ltnc";
    let muestras = preguntar(EL_MAC, b"dOut", EN_GENERAL)
        .filter(|&a| a != 0)
        .and_then(|a| preguntar(a, TARDA, AL_SALIR))
        .unwrap_or(0);
    Duration::from_secs_f32((muestras as f32 / crate::RITMO as f32).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasa_a_pinyin() {
        assert_eq!(a_pinyin("你好").expect("macOS lo sabe"), "nǐ hǎo");
        assert_eq!(a_pinyin("Undaload").expect("se queda igual"), "Undaload");
    }

    #[test]
    fn lo_que_no_es_sonido_no_suena() {
        assert!(descomprimir(b"esto no es un sonido", 1).is_none());
    }
}

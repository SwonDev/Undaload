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
    fn CFURLCreateFromFileSystemRepresentation(
        reserva: Ref,
        ruta: *const u8,
        mide: isize,
        carpeta: u8,
    ) -> Ref;
    fn CFBundleCreate(reserva: Ref, donde: Ref) -> Ref;
    fn CFBundleGetValueForInfoDictionaryKey(app: Ref, clave: Ref) -> Ref;
    fn CFGetTypeID(cosa: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(dato: Ref) -> u8;
    fn CFRelease(cosa: Ref);
}

unsafe extern "C" {
    fn proc_pidpath(pid: i32, sale: *mut c_void, cabe: u32) -> i32;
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
    // SAFETY: `letras` acaba en cero y vive más que la llamada; el texto creado se suelta una vez.
    unsafe {
        let suyo = CFStringCreateMutable(ptr::null(), 0);
        if suyo.is_null() {
            return None;
        }
        CFStringAppendCString(suyo, letras.as_ptr(), UTF8);
        CFStringTransform(suyo, ptr::null_mut(), kCFStringTransformMandarinLatin, 0);
        let pinyin = letras_de(suyo);
        CFRelease(suyo);
        pinyin
    }
}

/// Lo que dice un texto de macOS.
///
/// # Safety
///
/// `texto` es un `CFString` vivo.
unsafe fn letras_de(texto: Ref) -> Option<String> {
    // SAFETY: lo asegura quien llama, y el hueco mide lo que se dice: cada carácter ocupa cuatro octetos como mucho, y el
    // cero del final.
    unsafe {
        let cabe = CFStringGetLength(texto) * 4 + 1;
        let mut hueco = vec![0u8; cabe.max(1) as usize];
        if CFStringGetCString(texto, hueco.as_mut_ptr().cast(), cabe, UTF8) == 0 {
            return None;
        }
        let letras = CStr::from_bytes_until_nul(&hueco).ok()?;
        letras.to_str().ok().map(str::to_owned)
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

/// Por qué no es momento de sonar. Con el nombre de la app, si se sabe cuál es.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Estorba {
    /// El Mac está en silencio, o con el volumen a cero.
    SinVolumen,
    /// Alguna usa el micrófono: una llamada, un dictado o una grabación.
    Microfono(Option<String>),
    /// Por la salida de sonido ya va algo.
    Suena(Option<String>),
    /// La persona ha quitado los efectos de sonido de la interfaz en macOS.
    SinEfectos,
}

/// Mira si ahora se puede sonar, y si no, por qué. No escucha ni pide permiso. Con `abierta`, la salida ya la tiene lo
/// nuestro y no se mira quién más suena.
#[must_use]
pub fn que_estorba(abierta: bool) -> Option<Estorba> {
    if sin_volumen() {
        return Some(Estorba::SinVolumen);
    }
    let (graban, suenan) = (en_marcha(b"dIn "), !abierta && en_marcha(b"dOut"));
    if graban || suenan {
        let estorba = match con_sonido() {
            Some(apps) => quien_estorba(&apps, graban, suenan),
            // Sin saber de quién es, se calla.
            None if graban => Some(Estorba::Microfono(None)),
            None => Some(Estorba::Suena(None)),
        };
        if estorba.is_some() {
            return estorba;
        }
    }
    (!efectos_de_interfaz()).then_some(Estorba::SinEfectos)
}

/// Un programa con el sonido abierto.
#[derive(Clone, Debug, Default)]
struct ConSonido {
    nombre: Option<String>,
    /// Vive en la barra de menús, sin icono en el Dock.
    de_la_barra: bool,
    graba: bool,
    suena: bool,
}

impl ConSonido {
    /// Un mezclador o un ecualizador: recoge lo que suena en el Mac y lo devuelve, así que tiene abiertas la entrada y la
    /// salida a todas horas aunque no suene nada. Lo que de verdad suene es de otra app, que también sale en la lista.
    /// Una llamada abre las dos igual, pero es de una app con ventana o de macOS.
    fn solo_lo_pasa(&self) -> bool {
        self.de_la_barra && self.graba && self.suena
    }
}

fn quien_estorba(apps: &[ConSonido], graban: bool, suenan: bool) -> Option<Estorba> {
    let quien = |hace: fn(&ConSonido) -> bool| {
        let mut suyas = apps.iter().filter(|a| hace(a) && !a.solo_lo_pasa());
        let una = suyas.next()?;
        // Mejor una que se pueda nombrar.
        Some(
            una.nombre
                .clone()
                .or_else(|| suyas.find_map(|a| a.nombre.clone())),
        )
    };
    let microfono = graban.then(|| quien(|a| a.graba)).flatten();
    let suena = || suenan.then(|| quien(|a| a.suena)).flatten();
    microfono
        .map(Estorba::Microfono)
        .or_else(|| suena().map(Estorba::Suena))
}

/// Los programas que tienen el sonido abierto ahora. Nada, si macOS no lo dice.
fn con_sonido() -> Option<Vec<ConSonido>> {
    /// `kAudioHardwarePropertyProcessObjectList`.
    const PROGRAMAS: u32 = u32::from_be_bytes(*b"prs#");
    /// Los que caben. Suele haber unas decenas.
    const CABEN: usize = 1024;
    let pregunta = Pregunta {
        cual: PROGRAMAS,
        donde: EN_GENERAL,
        parte: 0,
    };
    let mut lista = vec![0u32; CABEN];
    let mut mide = (CABEN * 4) as u32;
    // SAFETY: `lista` tiene sitio para los octetos que se dicen en `mide`, y macOS apunta ahí cuántos ha escrito.
    let estado = unsafe {
        AudioObjectGetPropertyData(
            EL_MAC,
            &raw const pregunta,
            0,
            ptr::null(),
            &raw mut mide,
            lista.as_mut_ptr().cast(),
        )
    };
    lista.truncate(mide as usize / 4);
    if estado != 0 || lista.is_empty() {
        return None;
    }
    let hace = |programa, cual| preguntar(programa, cual, EN_GENERAL).is_some_and(|s| s != 0);
    // `kAudioProcessPropertyIsRunningInput`, `kAudioProcessPropertyIsRunningOutput` y `kAudioProcessPropertyPID`.
    let abiertos = lista.into_iter().filter_map(|programa| {
        let (graba, suena) = (hace(programa, b"piri"), hace(programa, b"piro"));
        if !graba && !suena {
            return None;
        }
        let app = preguntar(programa, b"ppid", EN_GENERAL)
            .and_then(ruta_de)
            .and_then(|r| la_app(&r).map(ficha));
        let (nombre, de_la_barra) = app.unwrap_or_default();
        Some(ConSonido {
            nombre,
            de_la_barra,
            graba,
            suena,
        })
    });
    Some(abiertos.collect())
}

/// Dónde está el programa de ese proceso.
fn ruta_de(pid: u32) -> Option<String> {
    /// `PROC_PIDPATHINFO_MAXSIZE`.
    const CABE: usize = 4096;
    let mut hueco = vec![0u8; CABE];
    // SAFETY: `hueco` mide lo que se dice.
    let largo = unsafe {
        proc_pidpath(
            i32::try_from(pid).ok()?,
            hueco.as_mut_ptr().cast(),
            CABE as u32,
        )
    };
    hueco.truncate(usize::try_from(largo).ok().filter(|l| *l > 0)?);
    String::from_utf8(hueco).ok()
}

/// La app a la que pertenece ese programa. La de fuera: los navegadores suenan desde otra que llevan dentro.
fn la_app(ruta: &str) -> Option<&str> {
    const APP: &str = ".app";
    ruta.find(".app/").map(|hasta| &ruta[..hasta + APP.len()])
}

/// Cómo se llama esa app, y si vive en la barra de menús.
fn ficha(ruta: &str) -> (Option<String>, bool) {
    let del_archivo = || {
        let nombre = std::path::Path::new(ruta).file_stem()?;
        Some(nombre.to_string_lossy().into_owned())
    };
    // SAFETY: las cadenas acaban en cero y la ruta mide lo que se dice. Lo que se crea aquí se suelta una vez; lo que da
    // la ficha es suyo, se usa antes de soltarla y se comprueba de qué clase es.
    unsafe {
        let donde = CFURLCreateFromFileSystemRepresentation(
            ptr::null(),
            ruta.as_ptr(),
            ruta.len() as isize,
            1,
        );
        if donde.is_null() {
            return (del_archivo(), false);
        }
        let app = CFBundleCreate(ptr::null(), donde);
        CFRelease(donde);
        if app.is_null() {
            return (del_archivo(), false);
        }
        let dato = |clave: &CStr| {
            let clave = CFStringCreateWithCString(ptr::null(), clave.as_ptr(), UTF8);
            if clave.is_null() {
                return ptr::null();
            }
            let dato = CFBundleGetValueForInfoDictionaryKey(app, clave);
            CFRelease(clave);
            dato
        };
        let texto = |clave: &CStr| {
            let dato = dato(clave);
            let vale = !dato.is_null() && CFGetTypeID(dato) == CFStringGetTypeID();
            vale.then(|| letras_de(dato)).flatten()
        };
        let sin_dock = |clave: &CStr| {
            let puesto = dato(clave);
            if !puesto.is_null() && CFGetTypeID(puesto) == CFBooleanGetTypeID() {
                return CFBooleanGetValue(puesto) != 0;
            }
            // Las más viejas lo ponen con letras.
            texto(clave).is_some_and(|t| matches!(t.as_str(), "1" | "YES" | "true"))
        };
        let nombre = texto(c"CFBundleDisplayName")
            .or_else(|| texto(c"CFBundleName"))
            .filter(|n| !n.trim().is_empty())
            .or_else(del_archivo);
        let de_la_barra = sin_dock(c"LSUIElement") || sin_dock(c"LSBackgroundOnly");
        CFRelease(app);
        (nombre, de_la_barra)
    }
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

    fn app(nombre: &str, graba: bool, suena: bool) -> ConSonido {
        ConSonido {
            nombre: Some(nombre.to_owned()),
            graba,
            suena,
            ..ConSonido::default()
        }
    }

    fn de_la_barra(nombre: &str, graba: bool, suena: bool) -> ConSonido {
        ConSonido {
            de_la_barra: true,
            ..app(nombre, graba, suena)
        }
    }

    #[test]
    fn un_mezclador_abierto_sin_sonar_no_la_calla() {
        let mezclador = de_la_barra("Mezclador", true, true);
        let solo = [mezclador.clone()];
        assert_eq!(quien_estorba(&solo, true, true), None);
        let con_musica = [mezclador.clone(), app("Música", false, true)];
        assert_eq!(
            quien_estorba(&con_musica, true, true),
            Some(Estorba::Suena(Some("Música".into()))),
            "la música de verdad la sigue callando"
        );
        let con_dictado = [mezclador, de_la_barra("Dictado", true, false)];
        assert_eq!(
            quien_estorba(&con_dictado, true, true),
            Some(Estorba::Microfono(Some("Dictado".into())))
        );
    }

    #[test]
    fn en_una_llamada_calla_dure_lo_que_dure() {
        let llamada = [app("FaceTime", true, true)];
        assert_eq!(
            quien_estorba(&llamada, true, true),
            Some(Estorba::Microfono(Some("FaceTime".into())))
        );
        // La de macOS no es de ninguna app.
        let sin_nombre = [ConSonido {
            nombre: None,
            ..app("", true, true)
        }];
        assert_eq!(
            quien_estorba(&sin_nombre, true, true),
            Some(Estorba::Microfono(None))
        );
    }

    #[test]
    fn lo_que_suena_desde_la_barra_tambien_la_calla() {
        let lluvia = [de_la_barra("Lluvia", false, true)];
        assert_eq!(
            quien_estorba(&lluvia, false, true),
            Some(Estorba::Suena(Some("Lluvia".into())))
        );
        assert_eq!(
            quien_estorba(&lluvia, false, false),
            None,
            "con lo nuestro sonando no se mira"
        );
    }

    #[test]
    fn la_app_es_la_de_fuera() {
        let dentro =
            "/Applications/Un Navegador.app/Contents/Helpers/Ayuda.app/Contents/MacOS/Ayuda";
        assert_eq!(la_app(dentro), Some("/Applications/Un Navegador.app"));
        assert_eq!(la_app("/usr/libexec/avconferenced"), None);
    }

    #[test]
    fn la_ficha_dice_el_nombre_y_si_vive_en_la_barra() {
        let casa = std::env::temp_dir().join(format!("undaload-ficha-{}", std::process::id()));
        let hacer = |nombre: &str, mas: &str| {
            let app = casa.join(format!("{nombre}.app"));
            std::fs::create_dir_all(app.join("Contents")).expect("carpeta de pruebas");
            let ficha = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{mas}</dict></plist>"
            );
            std::fs::write(app.join("Contents/Info.plist"), ficha).expect("ficha de pruebas");
            super::ficha(app.to_str().expect("ruta de pruebas"))
        };
        let barra = hacer(
            "uno",
            "<key>CFBundleName</key><string>Mezclador</string><key>LSUIElement</key><true/>",
        );
        let vieja = hacer("dos", "<key>LSUIElement</key><string>1</string>");
        let normal = hacer(
            "tres",
            "<key>CFBundleDisplayName</key><string>Música</string>",
        );
        std::fs::remove_dir_all(&casa).expect("se recoge lo de la prueba");
        assert_eq!(barra, (Some("Mezclador".into()), true));
        assert_eq!(vieja, (Some("dos".into()), true));
        assert_eq!(normal, (Some("Música".into()), false));
    }

    #[test]
    #[ignore = "para mirar a mano quién tiene el sonido abierto en este Mac"]
    fn quien_tiene_el_sonido_abierto() {
        // La primera vez macOS tarda más.
        for _ in 0..2 {
            let estorba = que_estorba(false);
            let antes = Instant::now();
            let apps = con_sonido();
            println!("{estorba:?}. {apps:?} en {:?}", antes.elapsed());
        }
    }

    #[test]
    fn lo_que_no_es_sonido_no_suena() {
        assert!(descomprimir(b"esto no es un sonido", 1).is_none());
    }
}

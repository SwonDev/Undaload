//! Avisos de macOS cuando cambia algo en unas carpetas, también de lo que pasó con la app cerrada. No lee
//! el disco: dice en qué carpetas hay que volver a mirar.

use std::ffi::{OsStr, c_char, c_void};
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Result;

/// Una carpeta en la que ha cambiado algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cambio {
    pub carpeta: PathBuf,
    /// Se perdió la cuenta: hay que mirar también lo que cuelga de ella.
    pub entera: bool,
    /// Número del aviso: con él se sigue la próxima vez.
    pub numero: u64,
}

type Referencia = *mut c_void;
type Avisar = Box<dyn Fn(Vec<Cambio>) + Send + Sync>;

#[repr(C)]
struct Contexto {
    version: isize,
    info: *mut c_void,
    retener: *const c_void,
    soltar: *const c_void,
    describir: *const c_void,
}

type Respuesta =
    extern "C" fn(Referencia, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        reserva: *const c_void,
        respuesta: Respuesta,
        contexto: *const Contexto,
        rutas: *const c_void,
        desde: u64,
        espera: f64,
        opciones: u32,
    ) -> Referencia;
    fn FSEventStreamSetDispatchQueue(flujo: Referencia, cola: *mut c_void);
    fn FSEventStreamStart(flujo: Referencia) -> u8;
    fn FSEventStreamStop(flujo: Referencia);
    fn FSEventStreamInvalidate(flujo: Referencia);
    fn FSEventStreamRelease(flujo: Referencia);
    fn FSEventsGetCurrentEventId() -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    fn CFStringCreateWithBytes(
        reserva: *const c_void,
        bytes: *const u8,
        cuantos: isize,
        codificacion: u32,
        externa: u8,
    ) -> *const c_void;
    fn CFArrayCreate(
        reserva: *const c_void,
        valores: *const *const c_void,
        cuantos: isize,
        funciones: *const c_void,
    ) -> *const c_void;
    fn CFRelease(objeto: *const c_void);
}

unsafe extern "C" {
    static _dispatch_source_type_vnode: c_void;
    fn dispatch_source_create(
        tipo: *const c_void,
        archivo: usize,
        de_que: usize,
        cola: *mut c_void,
    ) -> *mut c_void;
    fn dispatch_source_set_event_handler_f(fuente: *mut c_void, hacer: extern "C" fn(*mut c_void));
    fn dispatch_source_set_cancel_handler_f(fuente: *mut c_void, hacer: extern "C" fn(*mut c_void));
    fn dispatch_source_cancel(fuente: *mut c_void);
    fn dispatch_set_context(objeto: *mut c_void, contexto: *mut c_void);
    fn dispatch_resume(objeto: *mut c_void);
    fn dispatch_queue_create(nombre: *const c_char, atributos: *const c_void) -> *mut c_void;
    fn dispatch_release(objeto: *mut c_void);
    fn dispatch_sync_f(cola: *mut c_void, contexto: *mut c_void, hacer: extern "C" fn(*mut c_void));
}

const UTF8: u32 = 0x0800_0100;
const NO_AVISA: &str = "macOS no puede avisar de los cambios de esas carpetas";
/// Se juntan los avisos de este rato: una copia de mil archivos no son mil vueltas.
const ESPERA: f64 = 0.8;
/// `kFSEventStreamCreateFlagWatchRoot`: también si la propia carpeta se mueve o se va su disco.
const CON_LA_RAIZ: u32 = 0x4;
/// Hay que mirar lo de dentro: `MustScanSubDirs`, `UserDropped`, `KernelDropped`, `EventIdsWrapped`,
/// `RootChanged`, `Mount` y `Unmount`.
const ENTERA: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40 | 0x80;
/// `HistoryDone`: ya se ha contado lo que pasó con la app cerrada. No es ningún cambio.
const AL_DIA: u32 = 0x10;

/// `DISPATCH_VNODE_DELETE`, `RENAME` y `REVOKE`: la borran, la mueven o se va su disco.
const SE_VA: usize = 0x1 | 0x20 | 0x40;

/// Mientras exista, avisa.
pub struct Vigilante {
    flujos: Vec<Referencia>,
    /// De las que se vigilan sin mirar las de encima, si se van.
    raices: Vec<*mut c_void>,
    cola: *mut c_void,
    /// Lo que se llama con cada aviso; suyo hasta que todo se cierra.
    avisar: *mut Avisar,
}

/// Una carpeta de la que se quiere saber si se va, y la que se vigila por ella: esa misma o una de dentro.
struct Raiz {
    vigilada: PathBuf,
    avisar: *mut Avisar,
    /// Abierta mientras se vigila.
    _abierta: File,
}

// SAFETY: los flujos y la cola son de CoreServices y libdispatch, que admiten usarse desde cualquier hilo, y
// lo que se llama es `Send + Sync`.
unsafe impl Send for Vigilante {}
// SAFETY: no hay ningún método que use lo de dentro con `&self`.
unsafe impl Sync for Vigilante {}

impl std::fmt::Debug for Vigilante {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vigilante")
    }
}

/// El número de aviso de ahora mismo: lo que se mire después ya lo cuenta.
#[must_use]
pub fn ahora() -> u64 {
    // SAFETY: no recibe nada y solo devuelve un número.
    unsafe { FSEventsGetCurrentEventId() }
}

/// Quien ya usaba la app dio permiso para Descargas al empezar. En una instalación nueva, no.
static HAY_PERMISO: AtomicBool = AtomicBool::new(true);

/// Esta instalación no tiene permiso para mirar Descargas ni ninguna de las que guarda macOS.
pub fn sin_permiso() {
    HAY_PERMISO.store(false, Ordering::Release);
}

/// Vigila unas carpetas desde el aviso `desde`, y cuenta también lo que pasó mientras nadie miraba.
///
/// # Errors
/// Si macOS no puede vigilarlas.
pub fn vigilar(
    carpetas: &[PathBuf],
    desde: u64,
    avisar: impl Fn(Vec<Cambio>) + Send + Sync + 'static,
) -> Result<Vigilante> {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    let casa = casa.filter(|_| !HAY_PERMISO.load(Ordering::Acquire));
    vigilar_en(carpetas, desde, casa.as_deref(), Box::new(avisar))
}

/// ¿Está dentro de una de las que macOS no deja mirar sin preguntar?
fn guardada(carpeta: &Path, casa: &Path) -> bool {
    let suyas = [
        "Downloads",
        "Documents",
        "Desktop",
        "Library/Mobile Documents",
    ];
    let discos = Path::new("/Volumes");
    suyas.iter().any(|s| carpeta.starts_with(casa.join(s)))
        || carpeta.starts_with(discos) && carpeta != discos
}

/// Las que se abren para saber si se va `carpeta`: ella, y las de encima que haya creado la app.
fn raices<'a>(carpeta: &'a Path, casa: &Path) -> impl Iterator<Item = &'a Path> {
    let de_la_app = casa.join("Downloads/Undaload");
    let encima = carpeta.ancestors().skip(1);
    std::iter::once(carpeta).chain(encima.take_while(move |a| a.starts_with(&de_la_app)))
}

/// Para saber si se mueve una carpeta, `CON_LA_RAIZ` abre todas las que tiene por encima, y con eso macOS pregunta por
/// Descargas, Documentos o el disco entero. Con `casa`, que es la de quien no ha dado permiso, las de ahí se vigilan sin
/// mirar las de encima.
fn vigilar_en(
    carpetas: &[PathBuf],
    desde: u64,
    casa: Option<&Path>,
    avisar: Avisar,
) -> Result<Vigilante> {
    if carpetas.is_empty() {
        return Err("no hay ninguna carpeta que vigilar".into());
    }
    let (guardadas, demas): (Vec<&PathBuf>, Vec<&PathBuf>) = carpetas
        .iter()
        .partition(|c| casa.is_some_and(|casa| guardada(c, casa)));
    // SAFETY: el nombre acaba en cero.
    let cola = unsafe { dispatch_queue_create(c"undaload.biblioteca".as_ptr(), std::ptr::null()) };
    let mut vigilante = Vigilante {
        flujos: Vec::new(),
        raices: Vec::new(),
        cola,
        avisar: Box::into_raw(Box::new(avisar)),
    };
    for (suyas, opciones) in [(demas, CON_LA_RAIZ), (guardadas.clone(), 0)] {
        if suyas.is_empty() {
            continue;
        }
        let flujo = crear_flujo(&suyas, desde, opciones, vigilante.avisar);
        if flujo.is_null() {
            return Err(NO_AVISA.into());
        }
        vigilante.flujos.push(flujo);
        // SAFETY: el flujo y la cola están vivos: son de `vigilante`.
        let empieza = unsafe {
            FSEventStreamSetDispatchQueue(flujo, cola);
            FSEventStreamStart(flujo)
        };
        if empieza == 0 {
            return Err(NO_AVISA.into());
        }
    }
    if let Some(casa) = casa {
        for vigilada in guardadas {
            for raiz in raices(vigilada, casa) {
                vigilante.vigilar_raiz(raiz, vigilada);
            }
        }
    }
    Ok(vigilante)
}

/// Un flujo sin empezar, o nulo. `avisar` tiene que vivir hasta que se cierre.
fn crear_flujo(
    carpetas: &[&PathBuf],
    desde: u64,
    opciones: u32,
    avisar: *mut Avisar,
) -> Referencia {
    // SAFETY: las cadenas y la lista se crean aquí, el flujo se queda con su propia copia y se sueltan antes de salir.
    unsafe {
        let textos: Vec<*const c_void> = carpetas
            .iter()
            .map(|c| {
                let bytes = c.as_os_str().as_bytes();
                CFStringCreateWithBytes(
                    std::ptr::null(),
                    bytes.as_ptr(),
                    bytes.len().cast_signed(),
                    UTF8,
                    0,
                )
            })
            .filter(|t| !t.is_null())
            .collect();
        let lista = CFArrayCreate(
            std::ptr::null(),
            textos.as_ptr(),
            textos.len().cast_signed(),
            &raw const kCFTypeArrayCallBacks,
        );
        let contexto = Contexto {
            version: 0,
            info: avisar.cast(),
            retener: std::ptr::null(),
            soltar: std::ptr::null(),
            describir: std::ptr::null(),
        };
        let flujo = if lista.is_null() {
            std::ptr::null_mut()
        } else {
            FSEventStreamCreate(
                std::ptr::null(),
                recibir,
                &raw const contexto,
                lista,
                desde,
                ESPERA,
                opciones,
            )
        };
        for texto in textos {
            CFRelease(texto);
        }
        if !lista.is_null() {
            CFRelease(lista);
        }
        flujo
    }
}

impl Vigilante {
    /// Avisa de que hay que mirar `vigilada` entera cuando `raiz` se borra, se mueve o vuelve. Si no se puede abrir, de lo
    /// de dentro se avisa igual.
    fn vigilar_raiz(&mut self, raiz: &Path, vigilada: &Path) {
        let abierta = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_EVTONLY)
            .open(raiz);
        let Ok(abierta) = abierta else { return };
        let numero = usize::try_from(abierta.as_raw_fd()).unwrap_or_default();
        // SAFETY: el archivo abierto y lo que usan las dos funciones van en `Raiz`, que se suelta en `olvidar`, cuando ya no
        // puede llegar ningún aviso. `avisar` vive más: `drop` espera a que la cola se vacíe.
        unsafe {
            let fuente = dispatch_source_create(
                &raw const _dispatch_source_type_vnode,
                numero,
                SE_VA,
                self.cola,
            );
            if fuente.is_null() {
                return;
            }
            let suyo = Box::new(Raiz {
                vigilada: vigilada.to_owned(),
                avisar: self.avisar,
                _abierta: abierta,
            });
            dispatch_set_context(fuente, Box::into_raw(suyo).cast());
            dispatch_source_set_event_handler_f(fuente, se_va);
            dispatch_source_set_cancel_handler_f(fuente, olvidar);
            dispatch_resume(fuente);
            self.raices.push(fuente);
        }
    }
}

extern "C" fn se_va(raiz: *mut c_void) {
    // SAFETY: es la `Raiz` de esta fuente, que no se suelta hasta después del último aviso.
    let raiz = unsafe { &*raiz.cast::<Raiz>() };
    let cambio = Cambio {
        carpeta: raiz.vigilada.clone(),
        entera: true,
        numero: ahora(),
    };
    // SAFETY: vive mientras no se suelte el `Vigilante`, que espera a que esto acabe.
    unsafe { (*raiz.avisar)(vec![cambio]) };
}

extern "C" fn olvidar(raiz: *mut c_void) {
    // SAFETY: salió de `Box::into_raw`, y esto se llama una sola vez.
    drop(unsafe { Box::from_raw(raiz.cast::<Raiz>()) });
}

extern "C" fn recibir(
    _: Referencia,
    info: *mut c_void,
    cuantos: usize,
    rutas: *const *const c_char,
    marcas: *const u32,
    numeros: *const u64,
) {
    // SAFETY: `info` es el `Avisar` de este flujo, vivo mientras no se cierre, y las tres listas tienen
    // `cuantos` elementos durante la llamada.
    let (avisar, cambios) = unsafe {
        let cambios: Vec<Cambio> = (0..cuantos)
            .filter(|i| *marcas.add(*i) & AL_DIA == 0)
            .map(|i| {
                let ruta = std::ffi::CStr::from_ptr(*rutas.add(i)).to_bytes();
                Cambio {
                    carpeta: limpia(Path::new(OsStr::from_bytes(ruta))),
                    entera: *marcas.add(i) & ENTERA != 0,
                    numero: *numeros.add(i),
                }
            })
            .collect();
        (&*info.cast::<Avisar>(), cambios)
    };
    if !cambios.is_empty() {
        avisar(cambios);
    }
}

/// Llegan con una barra al final.
fn limpia(ruta: &Path) -> PathBuf {
    ruta.components().collect()
}

impl Drop for Vigilante {
    fn drop(&mut self) {
        extern "C" fn nada(_: *mut c_void) {}
        // SAFETY: los flujos y las fuentes están vivos hasta aquí y se cierran una vez. Cerrados, ya no entra nada nuevo en
        // la cola; al vaciarla no queda ninguna llamada en marcha que use `avisar`.
        unsafe {
            for flujo in self.flujos.drain(..) {
                FSEventStreamStop(flujo);
                FSEventStreamInvalidate(flujo);
                FSEventStreamRelease(flujo);
            }
            for fuente in self.raices.drain(..) {
                dispatch_source_cancel(fuente);
                dispatch_release(fuente);
            }
            dispatch_sync_f(self.cola, std::ptr::null_mut(), nada);
            dispatch_release(self.cola);
            drop(Box::from_raw(self.avisar));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn avisa_de_lo_nuevo_y_de_lo_que_paso_sin_mirar() {
        let b = std::env::temp_dir().join(format!("undaload-fsevents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("dentro")).unwrap();
        let b = b.canonicalize().unwrap();
        let esperar = |recibe: &mpsc::Receiver<Vec<Cambio>>, donde: &Path| {
            let limite = Instant::now() + Duration::from_secs(20);
            while Instant::now() < limite {
                let hay = recibe
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap_or_default();
                if let Some(c) = hay.iter().find(|c| c.carpeta == donde) {
                    return c.numero;
                }
            }
            panic!("no avisa de {}", donde.display());
        };
        let (envia, recibe) = mpsc::channel();
        let v = vigilar(std::slice::from_ref(&b), ahora(), move |c| {
            let _ = envia.send(c);
        })
        .unwrap();
        std::fs::write(b.join("dentro/a.txt"), "a").unwrap();
        let numero = esperar(&recibe, &b.join("dentro"));
        drop(v);

        // Con nadie mirando.
        std::fs::write(b.join("b.txt"), "b").unwrap();
        let (envia, recibe) = mpsc::channel();
        let _v = vigilar(std::slice::from_ref(&b), numero, move |c| {
            let _ = envia.send(c);
        })
        .unwrap();
        esperar(&recibe, &b);
        std::fs::remove_dir_all(&b).unwrap();
    }

    /// Sin permiso, lo de Descargas se vigila sin abrir Descargas, y se sabe igual si se mueve, si vuelve y si se borra.
    #[test]
    fn sin_permiso_avisa_tambien_si_se_mueve_o_se_borra() {
        let b = std::env::temp_dir().join(format!("undaload-raices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        let (descargas, fuera) = (b.join("Downloads"), b.join("Fuera"));
        let suya = descargas.join("Undaload/Series");
        std::fs::create_dir_all(&suya).unwrap();
        std::fs::create_dir_all(&fuera).unwrap();
        let (b, descargas) = (b.canonicalize().unwrap(), descargas.canonicalize().unwrap());
        let (suya, fuera) = (descargas.join("Undaload/Series"), b.join("Fuera"));

        let de = |c: &Path| raices(c, &b).map(Path::to_owned).collect::<Vec<_>>();
        assert_eq!(de(&suya), [suya.clone(), descargas.join("Undaload")]);
        let elegida = descargas.join("Cosas/Cine");
        assert_eq!(
            de(&elegida),
            std::slice::from_ref(&elegida),
            "«Cosas» no es de la app"
        );
        assert!(guardada(&elegida, &b) && guardada(Path::new("/Volumes/Disco/Cine"), &b));
        assert!(!guardada(&fuera, &b) && !guardada(Path::new("/Volumes"), &b));

        let (envia, recibe) = mpsc::channel();
        let de_las_dos = [suya.clone(), fuera.clone()];
        let avisar: Avisar = Box::new(move |c| {
            let _ = envia.send(c);
        });
        let v = vigilar_en(&de_las_dos, ahora(), Some(&b), avisar).unwrap();
        assert_eq!((v.flujos.len(), v.raices.len()), (2, 2));
        let esperar = |que: &str, donde: &Path, entera: bool| {
            let limite = Instant::now() + Duration::from_secs(20);
            while Instant::now() < limite {
                let hay = recibe.recv_timeout(Duration::from_secs(1));
                let suyo = |c: &Cambio| c.carpeta == donde && c.entera == entera;
                if hay.unwrap_or_default().iter().any(suyo) {
                    return;
                }
            }
            panic!("no avisa: {que}");
        };
        std::fs::write(suya.join("a.txt"), "a").unwrap();
        esperar("algo nuevo en la de Descargas", &suya, false);
        std::fs::write(fuera.join("a.txt"), "a").unwrap();
        esperar("algo nuevo en la otra", &fuera, false);
        std::fs::rename(descargas.join("Undaload"), b.join("Papelera")).unwrap();
        esperar("se mueve la de encima", &suya, true);
        std::fs::rename(b.join("Papelera"), descargas.join("Undaload")).unwrap();
        esperar("vuelve", &suya, true);
        std::fs::remove_dir_all(&suya).unwrap();
        esperar("se borra", &suya, true);
        drop(v);
        assert!(recibe.iter().count() < 20, "suelto, ya no avisa");
        std::fs::remove_dir_all(&b).unwrap();
    }
}

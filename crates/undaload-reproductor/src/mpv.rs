//! Lo justo de la API de libmpv, cargada en marcha desde el mpv que instala la app.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 4;

unsafe extern "C" {
    fn dlopen(ruta: *const c_char, modo: c_int) -> *mut c_void;
    fn dlsym(asa: *mut c_void, nombre: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

/// Busca un símbolo en todo lo cargado; es como OpenGL encuentra sus funciones.
pub(crate) unsafe extern "C" fn buscar_en_todo(
    _: *mut c_void,
    nombre: *const c_char,
) -> *mut c_void {
    const EN_TODO: *mut c_void = -2_isize as *mut c_void;
    // SAFETY: mpv pasa un nombre terminado en cero, y `RTLD_DEFAULT` es un asa válida en macOS.
    unsafe { dlsym(EN_TODO, nombre) }
}

/// `mpv_format`.
pub(crate) mod formato {
    pub const TEXTO: i32 = 1;
    pub const SI_O_NO: i32 = 3;
    pub const NUMERO: i32 = 5;
}

/// `mpv_event_id`.
pub(crate) mod suceso {
    pub const CERRAR: i32 = 1;
    pub const RESPUESTA: i32 = 5;
    pub const EMPIEZA: i32 = 6;
    pub const FIN: i32 = 7;
    pub const ABIERTO: i32 = 8;
    pub const COLOCADO: i32 = 21;
    pub const PROPIEDAD: i32 = 22;
    pub const ENGANCHE: i32 = 25;
}

/// `mpv_render_param_type`.
pub(crate) mod parametro {
    pub const API: i32 = 1;
    pub const OPENGL: i32 = 2;
    pub const DESTINO: i32 = 3;
    pub const VOLTEAR: i32 = 4;
    /// Desde mpv 0.43; los de antes no lo miran.
    pub const PINTOR: i32 = 23;
}

/// `mpv_event_hook`.
#[repr(C)]
struct Enganche {
    nombre: *const c_char,
    cual: u64,
}

#[repr(C)]
pub(crate) struct Evento {
    pub id: i32,
    pub error: i32,
    pub etiqueta: u64,
    pub datos: *mut c_void,
}

#[repr(C)]
pub(crate) struct Propiedad {
    pub nombre: *const c_char,
    pub formato: i32,
    pub datos: *mut c_void,
}

#[repr(C)]
pub(crate) struct Fin {
    pub motivo: i32,
    pub error: i32,
}

/// `MPV_END_FILE_REASON_ERROR`.
pub(crate) const FIN_POR_ERROR: i32 = 4;

#[repr(C)]
pub(crate) struct Parametro {
    pub tipo: i32,
    pub datos: *mut c_void,
}

impl Parametro {
    pub const FIN: Self = Self {
        tipo: 0,
        datos: null_mut(),
    };
}

#[repr(C)]
pub(crate) struct InicioOpenGl {
    pub buscar: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub contexto: *mut c_void,
}

#[repr(C)]
pub(crate) struct Destino {
    pub fbo: c_int,
    pub ancho: c_int,
    pub alto: c_int,
    pub formato: c_int,
}

type Asa = *mut c_void;

macro_rules! funciones {
    ($($campo:ident = $nombre:literal: fn($($tipo:ty),*) $(-> $vuelta:ty)?;)*) => {
        /// Las funciones que se usan.
        struct Funciones { $($campo: unsafe extern "C" fn($($tipo),*) $(-> $vuelta)?,)* }

        impl Funciones {
            /// SAFETY: `asa` tiene que ser una libmpv abierta con `dlopen`.
            unsafe fn buscar(asa: *mut c_void) -> Result<Self, String> {
                Ok(Self { $($campo: {
                    // SAFETY: el asa es válida y el nombre acaba en cero.
                    let f = unsafe { dlsym(asa, concat!($nombre, "\0").as_ptr().cast()) };
                    if f.is_null() {
                        return Err(format!("este mpv no trae {}", $nombre));
                    }
                    // SAFETY: la firma es la que declara client.h o render.h para ese nombre.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($tipo),*) $(-> $vuelta)?>(f) }
                },)* })
            }
        }
    };
}

funciones! {
    version = "mpv_client_api_version": fn() -> std::ffi::c_ulong;
    crear = "mpv_create": fn() -> Asa;
    iniciar = "mpv_initialize": fn(Asa) -> c_int;
    opcion = "mpv_set_option_string": fn(Asa, *const c_char, *const c_char) -> c_int;
    orden = "mpv_command_async": fn(Asa, u64, *const *const c_char) -> c_int;
    orden_ya = "mpv_command": fn(Asa, *const *const c_char) -> c_int;
    enganchar = "mpv_hook_add": fn(Asa, u64, *const c_char, c_int) -> c_int;
    seguir = "mpv_hook_continue": fn(Asa, u64) -> c_int;
    poner = "mpv_set_property_string": fn(Asa, *const c_char, *const c_char) -> c_int;
    leer = "mpv_get_property_string": fn(Asa, *const c_char) -> *mut c_char;
    soltar = "mpv_free": fn(*mut c_void);
    observar = "mpv_observe_property": fn(Asa, u64, *const c_char, i32) -> c_int;
    esperar = "mpv_wait_event": fn(Asa, f64) -> *const Evento;
    error = "mpv_error_string": fn(c_int) -> *const c_char;
    pintor = "mpv_render_context_create": fn(*mut *mut c_void, Asa, *mut Parametro) -> c_int;
    al_cambiar = "mpv_render_context_set_update_callback": fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);
    que_toca = "mpv_render_context_update": fn(*mut c_void) -> u64;
    pintar = "mpv_render_context_render": fn(*mut c_void, *mut Parametro) -> c_int;
}

/// Una libmpv en marcha. Dura lo que el proceso, así que no se libera: al salir se va todo.
pub(crate) struct Mpv {
    f: Funciones,
    asa: Asa,
    /// Lo que se ha pedido y aún no ha contestado, por el número con el que se pidió.
    pedidas: Mutex<HashMap<u64, String>>,
    numero: AtomicU64,
}

// SAFETY: client.h permite llamar a `mpv_handle` desde cualquier hilo, y aquí solo uno espera
// sucesos. El pintor se usa únicamente desde el hilo que lo crea.
unsafe impl Send for Mpv {}
// SAFETY: lo mismo.
unsafe impl Sync for Mpv {}

impl Mpv {
    pub fn cargar(biblioteca: &Path, opciones: &[(&str, &str)]) -> Result<Self, String> {
        let ruta = CString::new(biblioteca.as_os_str().as_encoded_bytes())
            .map_err(|_| "ruta imposible".to_owned())?;
        // SAFETY: la ruta acaba en cero y es la copia de mpv que ha preparado la app.
        let biblioteca = unsafe { dlopen(ruta.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
        if biblioteca.is_null() {
            // SAFETY: tras un fallo, `dlerror` devuelve un texto válido hasta la próxima llamada.
            let motivo = unsafe { CStr::from_ptr(dlerror()) };
            return Err(format!(
                "no se pudo cargar mpv: {}",
                motivo.to_string_lossy()
            ));
        }
        // SAFETY: el asa acaba de abrirse y no se cierra nunca.
        let f = unsafe { Funciones::buscar(biblioteca)? };
        // SAFETY: no recibe nada.
        let version = unsafe { (f.version)() };
        // El número mayor cambia cuando deja de ser compatible.
        if version >> 16 != 2 {
            return Err(format!("esta versión de mpv no se conoce: {version:x}"));
        }
        // SAFETY: no recibe nada; devuelve nulo si falla.
        let asa = unsafe { (f.crear)() };
        if asa.is_null() {
            return Err("mpv no arranca".to_owned());
        }
        let mpv = Self {
            f,
            asa,
            pedidas: Mutex::default(),
            numero: AtomicU64::new(1),
        };
        for (nombre, valor) in opciones {
            let (n, v) = (texto(nombre)?, texto(valor)?);
            // SAFETY: el asa vive y los textos acaban en cero; mpv los copia.
            let fin = unsafe { (mpv.f.opcion)(mpv.asa, n.as_ptr(), v.as_ptr()) };
            mpv.comprobar(fin)
                .map_err(|e| format!("mpv no admite {nombre}: {e}"))?;
        }
        // SAFETY: el asa vive y aún no se ha iniciado.
        mpv.comprobar(unsafe { (mpv.f.iniciar)(mpv.asa) })?;
        Ok(mpv)
    }

    pub fn comprobar(&self, codigo: c_int) -> Result<(), String> {
        if codigo >= 0 {
            return Ok(());
        }
        // SAFETY: devuelve siempre un texto fijo.
        let motivo = unsafe { CStr::from_ptr((self.f.error)(codigo)) };
        Err(motivo.to_string_lossy().into_owned())
    }

    /// Da una orden y espera a que esté cumplida. Quien la da solo mira si ha podido: el motivo de mpv no va a ningún sitio.
    pub fn ordenar_ya(&self, partes: &[&str]) -> Result<(), String> {
        let textos = partes
            .iter()
            .map(|p| texto(p))
            .collect::<Result<Vec<_>, _>>()?;
        let mut punteros: Vec<_> = textos.iter().map(|t| t.as_ptr()).collect();
        punteros.push(std::ptr::null());
        // SAFETY: el asa vive y la lista acaba en nulo; mpv no se la queda.
        self.comprobar(unsafe { (self.f.orden_ya)(self.asa, punteros.as_ptr()) })
    }

    /// Pide que mpv se pare en ese momento de cada archivo hasta que se le diga que siga.
    pub fn enganchar(&self, momento: &str) -> Result<(), String> {
        let momento = texto(momento)?;
        // SAFETY: el asa vive y el nombre acaba en cero; mpv lo copia.
        self.comprobar(unsafe { (self.f.enganchar)(self.asa, 0, momento.as_ptr(), 0) })
    }

    /// Hace `que` y deja que mpv siga. Vale para el suceso [`suceso::ENGANCHE`].
    pub fn en_el_enganche(&self, e: &Evento, que: impl FnOnce()) {
        que();
        if e.datos.is_null() {
            return;
        }
        // SAFETY: con este suceso, `datos` es un `mpv_event_hook`, y vale hasta la siguiente espera.
        let cual = unsafe { (*e.datos.cast::<Enganche>()).cual };
        // SAFETY: el asa vive y ese es el número que ha dado mpv.
        unsafe { (self.f.seguir)(self.asa, cual) };
    }

    /// Da una orden sin esperar a que se cumpla.
    pub fn ordenar(&self, partes: &[&str]) -> Result<(), String> {
        let textos = partes
            .iter()
            .map(|p| texto(p))
            .collect::<Result<Vec<_>, _>>()?;
        let mut punteros: Vec<*const c_char> = textos.iter().map(|t| t.as_ptr()).collect();
        punteros.push(std::ptr::null());
        let numero = self.numero.fetch_add(1, Ordering::Relaxed);
        self.pendientes()
            .insert(numero, partes[..partes.len().min(2)].join(" "));
        // SAFETY: la lista acaba en nulo y mpv copia los textos antes de volver.
        let fin = self.comprobar(unsafe { (self.f.orden)(self.asa, numero, punteros.as_ptr()) });
        if fin.is_err() {
            self.pendientes().remove(&numero);
        }
        fin
    }

    fn pendientes(&self) -> MutexGuard<'_, HashMap<u64, String>> {
        self.pedidas.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Contesta a lo que se pidió: si no lo ha hecho, qué era y por qué.
    pub fn respuesta(&self, e: &Evento) -> Option<String> {
        let que = self.pendientes().remove(&e.etiqueta)?;
        let motivo = self.comprobar(e.error).err()?;
        Some(format!("{que}: {motivo}"))
    }

    /// Lo que vale ahora una propiedad, escrito. Se espera a que mpv conteste.
    pub fn leer(&self, nombre: &str) -> Option<String> {
        let nombre = texto(nombre).ok()?;
        // SAFETY: el asa vive y el nombre acaba en cero; lo que devuelve es nulo o un texto acabado en cero
        // que hay que soltar con `mpv_free`, y no se usa después.
        unsafe {
            let valor = (self.f.leer)(self.asa, nombre.as_ptr());
            if valor.is_null() {
                return None;
            }
            let leido = CStr::from_ptr(valor).to_string_lossy().into_owned();
            (self.f.soltar)(valor.cast());
            Some(leido)
        }
    }

    /// Cambia un ajuste y espera a que esté cambiado.
    pub fn poner(&self, nombre: &str, valor: &str) -> Result<(), String> {
        let (n, v) = (texto(nombre)?, texto(valor)?);
        // SAFETY: el asa vive y los textos acaban en cero; mpv los copia.
        self.comprobar(unsafe { (self.f.poner)(self.asa, n.as_ptr(), v.as_ptr()) })
            .map_err(|e| format!("{nombre}: {e}"))
    }

    pub fn observar(&self, nombre: &str, formato: i32) -> Result<(), String> {
        let nombre = texto(nombre)?;
        // SAFETY: el asa vive y el nombre acaba en cero.
        self.comprobar(unsafe { (self.f.observar)(self.asa, 0, nombre.as_ptr(), formato) })
    }

    /// Espera el siguiente suceso. Solo puede llamarse desde un hilo, y lo que apunta vale hasta la
    /// siguiente llamada.
    pub fn esperar(&self) -> &Evento {
        // SAFETY: mpv devuelve siempre un puntero válido, que cambia en la siguiente llamada; el
        // único que llama no guarda la referencia.
        unsafe { &*(self.f.esperar)(self.asa, -1.0) }
    }

    /// Crea el pintor sobre el contexto de OpenGL activo en este hilo.
    pub fn pintor(&self) -> Result<Pintor<'_>, String> {
        let mut inicio = InicioOpenGl {
            buscar: buscar_en_todo,
            contexto: null_mut(),
        };
        let mut parametros = [
            Parametro {
                tipo: parametro::API,
                datos: c"opengl".as_ptr().cast_mut().cast(),
            },
            Parametro {
                tipo: parametro::OPENGL,
                datos: (&raw mut inicio).cast(),
            },
            // El de siempre, por su nombre. Desde la 0.43, sin decirlo pondría otro que entiende a su manera los ajustes
            // de luz: se cambiará cuando se haya medido.
            Parametro {
                tipo: parametro::PINTOR,
                datos: c"gpu".as_ptr().cast_mut().cast(),
            },
            Parametro::FIN,
        ];
        let mut asa = null_mut();
        // SAFETY: los parámetros viven durante la llamada y acaban en `FIN`.
        self.comprobar(unsafe {
            (self.f.pintor)(&raw mut asa, self.asa, parametros.as_mut_ptr())
        })?;
        Ok(Pintor { mpv: self, asa })
    }
}

/// El que dibuja los fotogramas.
pub(crate) struct Pintor<'a> {
    mpv: &'a Mpv,
    asa: *mut c_void,
}

impl Pintor<'_> {
    /// Llama a `avisar` con `dato` cuando haya algo que pintar.
    ///
    /// # Safety
    /// `dato` tiene que valer para siempre y `avisar` poder llamarse desde cualquier hilo.
    pub unsafe fn al_cambiar(&self, avisar: unsafe extern "C" fn(*mut c_void), dato: *mut c_void) {
        // SAFETY: el pintor vive; lo demás lo garantiza quien llama.
        unsafe { (self.mpv.f.al_cambiar)(self.asa, Some(avisar), dato) };
    }

    /// ¿Hay un fotograma nuevo?
    pub fn hay_cuadro(&self) -> bool {
        // SAFETY: el pintor vive y este es su hilo.
        unsafe { (self.mpv.f.que_toca)(self.asa) & 1 != 0 }
    }

    pub fn pintar(&self, destino: &mut Destino) -> Result<(), String> {
        // Las superficies empiezan por arriba, igual que mpv sin voltear.
        let mut voltear: c_int = 0;
        let mut parametros = [
            Parametro {
                tipo: parametro::DESTINO,
                datos: std::ptr::from_mut(destino).cast(),
            },
            Parametro {
                tipo: parametro::VOLTEAR,
                datos: (&raw mut voltear).cast(),
            },
            Parametro::FIN,
        ];
        // SAFETY: el pintor vive, este es su hilo y los parámetros duran la llamada.
        self.mpv
            .comprobar(unsafe { (self.mpv.f.pintar)(self.asa, parametros.as_mut_ptr()) })
    }
}

fn texto(t: &str) -> Result<CString, String> {
    CString::new(t).map_err(|_| "texto con un cero dentro".to_owned())
}

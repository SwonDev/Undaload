//! Ninguna prueba sale a Internet, ni el visor sin ventana.
//!
//! Todo lo que habla con alguien acaba en unas pocas funciones de macOS: conectar, enviar y preguntar un nombre. Aquí
//! están esas mismas, y a quien lleva este crate el enlazador le da las de aquí: da igual que lo pida `reqwest`, los
//! torrents, Tor o algo que aún no exista. Con este Mac se habla; con cualquier otro, falla como sin red, se dice qué
//! prueba ha sido y adónde iba, y el ejecutable acaba en error aunque la prueba pase.
//!
//! Basta con nombrarlo: `use undaload_encierro as _;`, en el `lib.rs` de cada crate con `#[cfg(test)]` y en cada archivo
//! de `tests/`. La app no lo nombra, así que no lo lleva: lo comprueba `la_app_no_lleva_el_encierro`.
//!
//! Salen las pruebas que se llaman `en_vivo…`, las que se piden con `--ignored` y todo con `UNDALOAD_SOLO_LOCAL=0`.
//! Un recorrido, nunca: es la app entera, y al abrirse llama a mucha gente.
//! No llega a otros procesos: los que lanza una prueba van en su propia caja.
//!
//! Tampoco escriben en las carpetas de Aplicaciones de este Mac: ver `aplicaciones.rs`. Y lo que dejan se recoge solo: ver
//! [`recoger`].

#![cfg(target_os = "macos")]

mod aplicaciones;
pub mod intenta;
pub mod puertos;
pub mod recoger;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

pub use recoger::carpeta_corta;

use libc::{addrinfo, iovec, msghdr, sockaddr, socklen_t, ssize_t};

/// Con esto se reconoce un ejecutable que lo lleva.
#[used]
static MARCA: &str = MARCA_DE_AQUI;
const MARCA_DE_AQUI: &str = "undaload-encierro va dentro";

/// La función de macOS a la que se sustituye.
fn de_verdad(cual: &'static AtomicUsize, nombre: &'static CStr) -> *const c_void {
    let mut sitio = cual.load(Ordering::Relaxed);
    if sitio == 0 {
        // SAFETY: el nombre acaba en cero. `RTLD_NEXT` busca detrás de este ejecutable: en macOS.
        sitio = unsafe { libc::dlsym(libc::RTLD_NEXT, nombre.as_ptr()) } as usize;
        assert!(sitio != 0, "macOS no tiene {nombre:?}");
        cual.store(sitio, Ordering::Relaxed);
    }
    sitio as *const c_void
}

/// `$nombre` de macOS, con su forma.
macro_rules! la_de_macos {
    ($nombre:literal, $forma:ty) => {{
        static SITIO: AtomicUsize = AtomicUsize::new(0);
        let sitio = de_verdad(&SITIO, $nombre);
        // SAFETY: es la función de ese nombre, y `$forma` es la que tiene en la documentación de macOS.
        unsafe { std::mem::transmute::<*const c_void, $forma>(sitio) }
    }};
}
use la_de_macos;

thread_local! {
    /// La prueba que abrió este hilo, o el que abrió al que lo abrió.
    static DE: RefCell<Option<Arc<str>>> = const { RefCell::new(None) };
}

/// De qué prueba es este hilo.
fn de_quien() -> Option<Arc<str>> {
    let heredado = DE.try_with(|d| d.borrow().clone()).ok().flatten();
    heredado.or_else(|| {
        let hilo = std::thread::current();
        // Cada prueba corre en un hilo que se llama como ella.
        hilo.name().filter(|n| *n != "main").map(Arc::from)
    })
}

/// Lo que se está haciendo, para decirlo.
fn quien() -> String {
    if let Some(de) = de_quien() {
        return format!("la prueba «{de}»");
    }
    let mut argumentos = std::env::args();
    let suyo = argumentos.next().unwrap_or_default();
    let suyo = suyo.rsplit('/').next().unwrap_or_default().to_owned();
    match argumentos.skip_while(|a| a != "--scene").nth(1) {
        Some(escena) => format!("la escena «{escena}» de {suyo}"),
        None => suyo,
    }
}

/// ¿Es de las que hablan con Internet a propósito?
fn es_en_vivo(de: Option<&str>, argumentos: impl Iterator<Item = String>) -> bool {
    let mut argumentos = argumentos;
    let programa = argumentos.next().unwrap_or_default();
    let programa = programa.rsplit('/').next().unwrap_or_default().to_owned();
    programa.contains("en_vivo")
        || de.is_some_and(|d| d.contains("en_vivo"))
        || argumentos.any(|a| a == "--ignored" || a == "--include-ignored")
}

/// Lo lleva el proceso de cada recorrido de `undaload-ui`, que se lanza con `--include-ignored` y no por eso sale.
const RECORRIDO: &str = "UNDALOAD_RECORRIDO";

fn puede_salir() -> bool {
    static TODO: OnceLock<bool> = OnceLock::new();
    static NADA: OnceLock<bool> = OnceLock::new();
    if *NADA.get_or_init(|| std::env::var_os(RECORRIDO).is_some()) {
        return false;
    }
    let todo = *TODO.get_or_init(|| {
        std::env::var_os("UNDALOAD_SOLO_LOCAL").is_some_and(|v| v == "0")
            || es_en_vivo(None, std::env::args())
    });
    todo || es_en_vivo(de_quien().as_deref(), std::iter::empty())
}

static INTENTOS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Lo dice una vez y deja el ejecutable condenado a acabar en error.
fn apuntar(adonde: &str) {
    let dicho = format!("{} intenta hablar con {adonde}", quien());
    let mut intentos = INTENTOS.lock().unwrap_or_else(PoisonError::into_inner);
    let primera = intentos.is_empty();
    if !intentos.insert(dicho.clone()) {
        return;
    }
    drop(intentos);
    if primera {
        // SAFETY: `al_acabar` no recibe nada y dura lo que el programa.
        unsafe { libc::atexit(al_acabar) };
    }
    escribir(&format!("\nNinguna prueba sale de este Mac: {dicho}\n"));
    if std::env::var_os("UNDALOAD_DE_DONDE").is_some() {
        escribir(&format!("{}\n", std::backtrace::Backtrace::force_capture()));
    }
}

/// Derecho a la salida de errores: lo que se escribe en una prueba que pasa no se ve.
fn escribir(texto: &str) {
    // SAFETY: son los bytes de `texto`, que vive durante la llamada.
    unsafe { libc::write(2, texto.as_ptr().cast(), texto.len()) };
}

extern "C" fn al_acabar() {
    let intentos = INTENTOS.lock().unwrap_or_else(PoisonError::into_inner);
    let lista: String = intentos.iter().map(|i| format!("  - {i}\n")).collect();
    escribir(&format!(
        "\nHAN INTENTADO SALIR A INTERNET, y no han podido. Tienen que hablar con un servidor de este Mac o no preguntar:\n{lista}"
    ));
    // SAFETY: acaba el proceso. Aunque todas las pruebas hayan pasado, no está bien.
    unsafe { libc::_exit(101) };
}

/// La dirección y el puerto que hay ahí, si son de Internet o de casa y no de otra clase.
///
/// # Safety
/// `a` es nulo o apunta a `largo` bytes con una dirección de macOS.
unsafe fn direccion(a: *const sockaddr, largo: socklen_t) -> Option<(IpAddr, u16)> {
    if a.is_null() {
        return None;
    }
    // SAFETY: lo promete quien llama; se comprueba lo que mide antes de leerlo como una u otra.
    unsafe {
        match c_int::from((*a).sa_family) {
            libc::AF_INET if largo as usize >= size_of::<libc::sockaddr_in>() => {
                let v4 = a.cast::<libc::sockaddr_in>().read_unaligned();
                let ip = Ipv4Addr::from_bits(u32::from_be(v4.sin_addr.s_addr));
                Some((ip.into(), u16::from_be(v4.sin_port)))
            }
            libc::AF_INET6 if largo as usize >= size_of::<libc::sockaddr_in6>() => {
                let v6 = a.cast::<libc::sockaddr_in6>().read_unaligned();
                let ip = Ipv6Addr::from(v6.sin6_addr.s6_addr);
                Some((ip.to_canonical(), u16::from_be(v6.sin6_port)))
            }
            _ => None,
        }
    }
}

/// ¿Es de este Mac? También las que tiene en la red de casa: lo que va a ellas no sale.
fn es_de_aqui(ip: IpAddr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() {
        return true;
    }
    let mut lista = std::ptr::null_mut();
    // SAFETY: macOS deja en `lista` una lista suya, que se recorre sin tocarla y se le devuelve al acabar.
    unsafe {
        if libc::getifaddrs(&mut lista) != 0 {
            return false;
        }
        let mut esta = false;
        let mut una = lista;
        while !una.is_null() && !esta {
            let suya = (*una).ifa_addr;
            if !suya.is_null() {
                let largo = socklen_t::from((*suya).sa_len);
                esta =
                    direccion(suya, largo).is_some_and(|(suya, _)| sin_zona(suya) == sin_zona(ip));
            }
            una = (*una).ifa_next;
        }
        libc::freeifaddrs(lista);
        esta
    }
}

/// ¿Es de las que solo existen dentro de una casa?
fn es_de_casa(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// macOS mete el número de la interfaz dentro de las direcciones de enlace.
fn sin_zona(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) if v6.is_unicast_link_local() => {
            let mut s = v6.segments();
            s[1] = 0;
            Ipv6Addr::from(s).into()
        }
        otra => otra,
    }
}

/// ¿Está atado a la interfaz interna? Entonces no sale, vaya adonde vaya.
fn atado_aqui(s: c_int, v6: bool) -> bool {
    let (nivel, opcion) = if v6 {
        (libc::IPPROTO_IPV6, libc::IPV6_BOUND_IF)
    } else {
        (libc::IPPROTO_IP, libc::IP_BOUND_IF)
    };
    let atado = entero(s, nivel, opcion).unwrap_or_default();
    // SAFETY: el nombre acaba en cero.
    atado != 0 && atado.cast_unsigned() == unsafe { libc::if_nametoindex(c"lo0".as_ptr()) }
}

fn entero(s: c_int, nivel: c_int, opcion: c_int) -> Option<c_int> {
    let mut valor: c_int = 0;
    let mut largo = size_of::<c_int>() as socklen_t;
    // SAFETY: `valor` tiene los bytes que dice `largo`.
    let fin = unsafe { libc::getsockopt(s, nivel, opcion, (&raw mut valor).cast(), &mut largo) };
    (fin == 0).then_some(valor)
}

fn es_de_paquetes(s: c_int) -> bool {
    entero(s, libc::SOL_SOCKET, libc::SO_TYPE) == Some(libc::SOCK_DGRAM)
}

static CORTADA: AtomicBool = AtomicBool::new(false);

/// Deja a este proceso sin red, tampoco con este Mac, hasta que se le devuelva: como quitar el wifi, sin tocar el de nadie.
/// Lo que ya estaba conectado sigue; lo que se intente desde ahora falla como sin red, y no es una falta de la prueba.
pub fn cortar(si: bool) {
    CORTADA.store(si, Ordering::SeqCst);
}

/// El único puerto al que se puede llamar, o cero si se puede a todos.
static ENTRADA: AtomicU16 = AtomicU16::new(0);

/// Desde ahora nadie llega a este proceso, salvo por `menos`: como cuando se le dice que no al cortafuegos de macOS, sin tocar
/// el de nadie. Quien escucha no se entera de que han llamado.
pub fn cerrar_entrada(menos: u16) {
    ENTRADA.store(menos, Ordering::SeqCst);
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn accept(s: c_int, de: *mut sockaddr, largo: *mut socklen_t) -> c_int {
    type Forma = unsafe extern "C" fn(c_int, *mut sockaddr, *mut socklen_t) -> c_int;
    let la_suya = la_de_macos!(c"accept", Forma);
    let menos = ENTRADA.load(Ordering::SeqCst);
    loop {
        // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
        let llega = unsafe { la_suya(s, de, largo) };
        if llega < 0 || menos == 0 || puertos::el_de(s) == Some(menos) {
            return llega;
        }
        // SAFETY: lo acaba de dar macOS y no lo tiene nadie más.
        unsafe { libc::close(llega) };
    }
}

/// ¿Se deja ir a esa dirección? Si no, queda apuntado.
///
/// # Safety
/// Como [`direccion`].
unsafe fn deja(s: c_int, a: *const sockaddr, largo: socklen_t) -> bool {
    // SAFETY: lo promete quien llama.
    let Some((ip, puerto)) = (unsafe { direccion(a, largo) }) else {
        return true;
    };
    if CORTADA.load(Ordering::SeqCst) {
        return false;
    }
    if es_de_aqui(ip) || atado_aqui(s, ip.is_ipv6()) || puede_salir() {
        return true;
    }
    apuntar(&std::net::SocketAddr::new(ip, puerto).to_string());
    false
}

fn no() -> c_int {
    // SAFETY: `__error` da el sitio de `errno` de este hilo.
    unsafe { *libc::__error() = libc::ENETUNREACH };
    -1
}

/// Alguno de paquetes se ha conectado fuera. Eso no manda nada, y se usa para saber qué dirección tiene este Mac; lo
/// que se mira es si después envía.
static PAQUETES_FUERA: AtomicBool = AtomicBool::new(false);

/// ¿Puede enviar uno que ya sabe adónde va?
fn deja_enviar(s: c_int) -> bool {
    let cortada = CORTADA.load(Ordering::SeqCst);
    if !cortada && !PAQUETES_FUERA.load(Ordering::Relaxed) || !es_de_paquetes(s) {
        return true;
    }
    // SAFETY: es una tabla de bytes, y cabe cualquier dirección.
    let mut a: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut largo = size_of::<libc::sockaddr_storage>() as socklen_t;
    // SAFETY: macOS escribe como mucho `largo` bytes en `a`, que los tiene.
    unsafe {
        libc::getpeername(s, (&raw mut a).cast(), &mut largo) != 0
            || deja(s, (&raw const a).cast(), largo)
    }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn connect(s: c_int, a: *const sockaddr, largo: socklen_t) -> c_int {
    type Forma = unsafe extern "C" fn(c_int, *const sockaddr, socklen_t) -> c_int;
    let la_suya = la_de_macos!(c"connect", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        if es_de_paquetes(s) {
            if let Some((ip, _)) = direccion(a, largo).filter(|(ip, _)| !es_de_aqui(*ip)) {
                // Con alguien de casa basta conectar para que macOS pregunte a la persona si deja usar la red local.
                if es_de_casa(ip) && !deja(s, a, largo) {
                    return no();
                }
                PAQUETES_FUERA.store(true, Ordering::Relaxed);
            }
        } else if !deja(s, a, largo) {
            return no();
        }
        la_suya(s, a, largo)
    }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn connectx(
    s: c_int,
    extremos: *const libc::sa_endpoints_t,
    asociacion: libc::sae_associd_t,
    como: c_uint,
    datos: *const iovec,
    cuantos: c_uint,
    enviado: *mut usize,
    conexion: *mut libc::sae_connid_t,
) -> c_int {
    type Forma = unsafe extern "C" fn(
        c_int,
        *const libc::sa_endpoints_t,
        libc::sae_associd_t,
        c_uint,
        *const iovec,
        c_uint,
        *mut usize,
        *mut libc::sae_connid_t,
    ) -> c_int;
    let la_suya = la_de_macos!(c"connectx", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        if !extremos.is_null() && !deja(s, (*extremos).sae_dstaddr, (*extremos).sae_dstaddrlen) {
            return no();
        }
        la_suya(
            s, extremos, asociacion, como, datos, cuantos, enviado, conexion,
        )
    }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn send(s: c_int, que: *const c_void, n: usize, como: c_int) -> ssize_t {
    type Forma = unsafe extern "C" fn(c_int, *const c_void, usize, c_int) -> ssize_t;
    let la_suya = la_de_macos!(c"send", Forma);
    if !deja_enviar(s) {
        return no() as ssize_t;
    }
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe { la_suya(s, que, n, como) }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendto(
    s: c_int,
    que: *const c_void,
    n: usize,
    como: c_int,
    a: *const sockaddr,
    largo: socklen_t,
) -> ssize_t {
    type Forma = unsafe extern "C" fn(
        c_int,
        *const c_void,
        usize,
        c_int,
        *const sockaddr,
        socklen_t,
    ) -> ssize_t;
    let la_suya = la_de_macos!(c"sendto", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        let va = if a.is_null() {
            deja_enviar(s)
        } else {
            deja(s, a, largo)
        };
        if !va {
            return no() as ssize_t;
        }
        la_suya(s, que, n, como, a, largo)
    }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendmsg(s: c_int, que: *const msghdr, como: c_int) -> ssize_t {
    type Forma = unsafe extern "C" fn(c_int, *const msghdr, c_int) -> ssize_t;
    let la_suya = la_de_macos!(c"sendmsg", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        let va = match que.as_ref() {
            Some(m) if !m.msg_name.is_null() => deja(s, m.msg_name.cast(), m.msg_namelen),
            _ => deja_enviar(s),
        };
        if !va {
            return no() as ssize_t;
        }
        la_suya(s, que, como)
    }
}

/// ¿Se puede preguntar ese nombre sin que lo oiga nadie más?
fn se_sabe_aqui(nombre: &str) -> bool {
    let suyo = nombre.trim_end_matches('.').to_ascii_lowercase();
    // Una dirección escrita en cifras no se pregunta. macOS también entiende «127.1» y «2130706433».
    let en_cifras = suyo.parse::<IpAddr>().is_ok()
        || suyo
            .split('%')
            .next()
            .is_some_and(|s| s.parse::<Ipv6Addr>().is_ok())
        || !suyo.is_empty() && suyo.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    suyo.is_empty() || en_cifras || suyo == "localhost" || suyo.ends_with(".localhost")
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getaddrinfo(
    nombre: *const c_char,
    servicio: *const c_char,
    pista: *const addrinfo,
    hallado: *mut *mut addrinfo,
) -> c_int {
    type Forma = unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const addrinfo,
        *mut *mut addrinfo,
    ) -> c_int;
    let la_suya = la_de_macos!(c"getaddrinfo", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        if !nombre.is_null() {
            let suyo = CStr::from_ptr(nombre).to_string_lossy();
            if !se_sabe_aqui(&suyo) && !puede_salir() {
                apuntar(&format!(
                    "quien lleva los nombres, para preguntar por «{suyo}»"
                ));
                return libc::EAI_NONAME;
            }
        }
        la_suya(nombre, servicio, pista, hallado)
    }
}

type Empieza = extern "C" fn(*mut c_void) -> *mut c_void;

/// Un hilo que nace de una prueba.
struct Nace {
    empieza: Empieza,
    dato: *mut c_void,
    de: Arc<str>,
}

extern "C" fn nacer(suyo: *mut c_void) -> *mut c_void {
    // SAFETY: es la caja que ha dejado `pthread_create`, y solo se abre aquí.
    let Nace { empieza, dato, de } = *unsafe { Box::from_raw(suyo.cast::<Nace>()) };
    let _ = DE.try_with(|d| d.replace(Some(de)));
    empieza(dato)
}

/// Los hilos heredan de qué prueba son: lo que pide a la red casi nunca es el suyo.
///
/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pthread_create(
    hilo: *mut libc::pthread_t,
    como: *const libc::pthread_attr_t,
    empieza: Empieza,
    dato: *mut c_void,
) -> c_int {
    type Forma = unsafe extern "C" fn(
        *mut libc::pthread_t,
        *const libc::pthread_attr_t,
        Empieza,
        *mut c_void,
    ) -> c_int;
    let crear = la_de_macos!(c"pthread_create", Forma);
    let Some(de) = de_quien() else {
        // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
        return unsafe { crear(hilo, como, empieza, dato) };
    };
    let suyo = Box::into_raw(Box::new(Nace { empieza, dato, de }));
    // SAFETY: lo mismo, y la caja la abre el hilo que nace o, si no nace, se cierra aquí.
    unsafe {
        let fin = crear(hilo, como, nacer, suyo.cast());
        if fin != 0 {
            drop(Box::from_raw(suyo));
        }
        fin
    }
}

#[cfg(test)]
mod tests;

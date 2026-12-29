//! Qué discos hay puestos, cuáles son de la red y si contestan.
//!
//! A un disco de la red que no contesta no se le puede preguntar nada: la llamada se queda parada dentro de
//! macOS, a veces más de un minuto, y con ella el hilo que la hizo. Por eso lo que hay montado se lee de la lista
//! que ya tiene el sistema, que no sale del Mac, y si contesta lo prueba otro hilo mientras aquí se espera un
//! momento.

use std::collections::HashMap;
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Un disco puesto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volumen {
    pub punto: PathBuf,
    /// De dónde sale: «//ana@nas/Cine», «/dev/disk5s1».
    pub origen: String,
    pub de_la_red: bool,
}

/// Lo que hay montado, sin preguntarle nada a ningún disco.
#[must_use]
pub fn puestos() -> Vec<Volumen> {
    // SAFETY: con un puntero nulo solo dice cuántos hay.
    let cuantos = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    // Alguno más, por si aparece otro entre medias.
    let caben = usize::try_from(cuantos).unwrap_or_default() + 8;
    let mut lista: Vec<libc::statfs> = Vec::with_capacity(caben);
    let bytes =
        libc::c_int::try_from(caben * size_of::<libc::statfs>()).unwrap_or(libc::c_int::MAX);
    // SAFETY: el sistema escribe como mucho `bytes`, que caben en lo reservado, y dice cuántos ha puesto.
    let hay = unsafe {
        let hay = libc::getfsstat(lista.as_mut_ptr(), bytes, libc::MNT_NOWAIT);
        let hay = usize::try_from(hay).unwrap_or_default().min(caben);
        lista.set_len(hay);
        hay
    };
    let texto = |letras: &[libc::c_char]| {
        let bytes: Vec<u8> = letras
            .iter()
            .map(|c| c.to_ne_bytes()[0])
            .take_while(|b| *b != 0)
            .collect();
        PathBuf::from(OsStr::from_bytes(&bytes))
    };
    lista[..hay]
        .iter()
        .map(|d| Volumen {
            punto: texto(&d.f_mntonname),
            origen: texto(&d.f_mntfromname).to_string_lossy().into_owned(),
            de_la_red: d.f_flags & libc::MNT_LOCAL as u32 == 0,
        })
        .collect()
}

/// Los discos que la persona ha enchufado: ni el del Mac, ni los de la red, ni las imágenes, que también las monta la app
/// para instalar.
#[must_use]
pub fn enchufados() -> Vec<PathBuf> {
    puestos()
        .into_iter()
        .filter(|v| !v.de_la_red && v.punto.parent() == Some(Path::new("/Volumes")))
        .map(|v| v.punto)
        .filter(|punto| de_quita_y_pon(punto))
        .collect()
}

/// ¿Es un aparato que se conecta y se quita? De una imagen, macOS no dice si está dentro o fuera del Mac.
fn de_quita_y_pon(punto: &Path) -> bool {
    match dentro_y_expulsable(punto) {
        // Una tarjeta va en una ranura del Mac: está dentro, y se expulsa.
        (Some(true), expulsable) => expulsable == Some(true),
        (Some(false), _) => true,
        (None, _) => false,
    }
}

/// ¿Está en el disco del Mac? Ni en la red, ni en uno enchufado, ni en una tarjeta, ni en una imagen. Lee del disco: no es
/// para el hilo de la interfaz.
#[must_use]
pub fn es_de_dentro(ruta: &Path) -> bool {
    // A uno de la red que no contesta no se le pregunta nada.
    if es_de_la_red(ruta) {
        return false;
    }
    // Un enlace puede llevar a otro disco.
    let Ok(ruta) = ruta.canonicalize() else {
        return false;
    };
    de(&ruta).is_some_and(|v| {
        !v.de_la_red && matches!(dentro_y_expulsable(&v.punto), (Some(true), e) if e != Some(true))
    })
}

/// Lo que dice macOS de ese disco: si está dentro del Mac y si se expulsa.
fn dentro_y_expulsable(punto: &Path) -> (Option<bool>, Option<bool>) {
    use objc2_foundation::{
        NSNumber, NSString, NSURL, NSURLResourceKey, NSURLVolumeIsEjectableKey,
        NSURLVolumeIsInternalKey,
    };
    let Some(ruta) = punto.to_str() else {
        return (None, None);
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(ruta));
    let dice = |clave: &NSURLResourceKey| -> Option<bool> {
        let mut valor = None;
        // SAFETY: `valor` vive durante la llamada, y estas claves dan un número o nada.
        unsafe { url.getResourceValue_forKey_error(&mut valor, clave) }.ok()?;
        Some(valor?.downcast::<NSNumber>().ok()?.as_bool())
    };
    // SAFETY: son constantes de Foundation.
    unsafe {
        (
            dice(NSURLVolumeIsInternalKey),
            dice(NSURLVolumeIsEjectableKey),
        )
    }
}

/// En cuál de esos está `ruta`: el que está puesto más adentro.
fn el_de<'a>(ruta: &Path, puestos: &'a [Volumen]) -> Option<&'a Volumen> {
    puestos
        .iter()
        .filter(|v| ruta.starts_with(&v.punto))
        .max_by_key(|v| v.punto.components().count())
}

/// El disco en el que está `ruta`.
#[must_use]
pub fn de(ruta: &Path) -> Option<Volumen> {
    el_de(ruta, &puestos()).cloned()
}

/// ¿Está en un disco de la red? Lo que cambien en él otros aparatos no lo avisa macOS.
#[must_use]
pub fn es_de_la_red(ruta: &Path) -> bool {
    de(ruta).is_some_and(|v| v.de_la_red)
}

/// El disco de la red en el que está `ruta`, si no contesta.
pub(crate) fn mudo(ruta: &Path) -> Option<Volumen> {
    de(ruta).filter(|v| v.de_la_red && !SONDAS.contesta(&v.punto, preguntar))
}

/// Le pregunta algo que tiene que contestar él, y no lo que recuerde el Mac.
fn preguntar(punto: &Path) -> bool {
    let Ok(ruta) = CString::new(punto.as_os_str().as_bytes()) else {
        return false;
    };
    let mut datos = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `ruta` acaba en cero y `datos` tiene el tamaño que rellena el sistema; no se lee.
    unsafe { libc::statfs(ruta.as_ptr(), datos.as_mut_ptr()) == 0 }
}

/// Lo que vale una respuesta.
const VALE: Duration = Duration::from_secs(5);
/// Lo que se espera aquí por ella. Puede ser el hilo de la interfaz.
const AQUI: Duration = Duration::from_millis(250);
/// Un disco que se despierta tarda; más que esto es que no está.
const MUDO: Duration = Duration::from_secs(4);

static SONDAS: Sondas = Sondas(Mutex::new(None));

/// Lo que se sabe de cada disco de la red, por dónde está puesto.
struct Sondas(Mutex<Option<HashMap<PathBuf, Arc<Sonda>>>>);

#[derive(Default)]
struct Sonda(Mutex<Sabido>, Condvar);

#[derive(Clone, Copy, Default)]
struct Sabido {
    /// Lo último que contestó, y cuándo.
    ultima: Option<(bool, Instant)>,
    /// Desde cuándo se espera otra respuesta. Nunca hay dos preguntas a la vez: con un disco colgado se
    /// amontonarían los hilos.
    esperando: Option<Instant>,
}

impl Sonda {
    fn sabido(&self) -> MutexGuard<'_, Sabido> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Sondas {
    fn contesta(&self, punto: &Path, preguntar: fn(&Path) -> bool) -> bool {
        let sonda = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default()
            .entry(punto.to_owned())
            .or_default()
            .clone();
        let mut sabido = sonda.sabido();
        if sabido.esperando.is_none() {
            if let Some((si, cuando)) = sabido.ultima
                && cuando.elapsed() < VALE
            {
                return si;
            }
            sabido.esperando = Some(Instant::now());
            let (suya, punto) = (sonda.clone(), punto.to_owned());
            let hilo = std::thread::Builder::new()
                .name("disco de la red".into())
                .spawn(move || {
                    let si = preguntar(&punto);
                    *suya.sabido() = Sabido {
                        ultima: Some((si, Instant::now())),
                        esperando: None,
                    };
                    suya.1.notify_all();
                });
            if hilo.is_err() {
                sabido.esperando = None;
                return true;
            }
        }
        let (sabido, _) = sonda
            .1
            .wait_timeout_while(sabido, AQUI, |s| s.esperando.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        match sabido.esperando {
            // Mientras no se pase del plazo, sigue como estaba: puede estar despertándose.
            Some(desde) => desde.elapsed() < MUDO && sabido.ultima.is_none_or(|(si, _)| si),
            None => sabido.ultima.is_some_and(|(si, _)| si),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

    use super::*;

    fn volumen(punto: &str, de_la_red: bool) -> Volumen {
        Volumen {
            punto: punto.into(),
            origen: String::new(),
            de_la_red,
        }
    }

    #[test]
    fn cada_ruta_es_del_disco_puesto_mas_adentro() {
        let puestos = [
            volumen("/", false),
            volumen("/Volumes/NAS", true),
            volumen("/Volumes/NAS/dentro", false),
        ];
        let de = |r: &str| el_de(Path::new(r), &puestos).map(|v| v.punto.display().to_string());
        assert_eq!(de("/Users/ana/a.mkv").as_deref(), Some("/"));
        assert_eq!(
            de("/Volumes/NAS/Cine/a.mkv").as_deref(),
            Some("/Volumes/NAS")
        );
        assert_eq!(de("/Volumes/NAS-1/a.mkv").as_deref(), Some("/"));
        assert_eq!(
            de("/Volumes/NAS/dentro/a").as_deref(),
            Some("/Volumes/NAS/dentro")
        );
    }

    #[test]
    fn el_disco_del_mac_esta_puesto_y_no_es_de_la_red() {
        let raiz = de(Path::new("/")).expect("está");
        assert!(
            !raiz.de_la_red && raiz.origen.starts_with("/dev/"),
            "{raiz:?}"
        );
        assert!(mudo(&std::env::temp_dir()).is_none());
    }

    #[test]
    fn el_disco_del_mac_no_esta_enchufado() {
        assert!(!de_quita_y_pon(Path::new("/")));
        assert!(enchufados().iter().all(|p| p.starts_with("/Volumes")));
    }

    #[test]
    fn de_dentro_es_lo_que_no_esta_en_otro_disco() {
        let carpeta = std::env::temp_dir();
        assert_eq!(es_de_dentro(&carpeta), es_de_dentro(Path::new("/")));
        assert!(!es_de_dentro(&carpeta.join("no-esta.mkv")));
        assert!(enchufados().iter().all(|p| !es_de_dentro(p)));
    }

    /// Cómo está el disco de mentira: 0 contesta, 1 se queda colgado, 2 da error.
    static COMO: AtomicU8 = AtomicU8::new(0);
    static PREGUNTAS: AtomicUsize = AtomicUsize::new(0);

    fn de_mentira(_: &Path) -> bool {
        PREGUNTAS.fetch_add(1, Ordering::SeqCst);
        while COMO.load(Ordering::SeqCst) == 1 {
            std::thread::sleep(Duration::from_millis(5));
        }
        COMO.load(Ordering::SeqCst) == 0
    }

    /// Hace como que lo que se sabe es de hace un rato.
    fn envejecer(s: &Sondas, punto: &Path, cuanto: Duration) {
        let todas = s.0.lock().unwrap();
        let mut sabido = todas.as_ref().unwrap()[punto].sabido();
        let antes = |i: Instant| i.checked_sub(cuanto).expect("el Mac lleva un rato");
        sabido.ultima = sabido.ultima.map(|(si, i)| (si, antes(i)));
        sabido.esperando = sabido.esperando.map(antes);
    }

    #[test]
    fn un_disco_colgado_no_para_a_nadie_y_al_volver_se_sabe() {
        let (s, punto) = (Sondas(Mutex::new(None)), Path::new("/Volumes/NAS"));
        let contesta = || {
            let antes = Instant::now();
            let si = s.contesta(punto, de_mentira);
            assert!(
                antes.elapsed() < Duration::from_secs(2),
                "{:?}",
                antes.elapsed()
            );
            si
        };
        assert!(contesta() && contesta());
        assert_eq!(PREGUNTAS.load(Ordering::SeqCst), 1, "lo recién sabido vale");
        // Se cuelga: al principio puede estar despertándose.
        COMO.store(1, Ordering::SeqCst);
        envejecer(&s, punto, VALE);
        assert!(contesta());
        envejecer(&s, punto, MUDO);
        for _ in 0..3 {
            assert!(!contesta());
        }
        assert_eq!(PREGUNTAS.load(Ordering::SeqCst), 2, "no se amontonan");
        // Vuelve.
        COMO.store(0, Ordering::SeqCst);
        while !contesta() {}
        // Lo desconectan: contesta macOS por él, con un error.
        COMO.store(2, Ordering::SeqCst);
        envejecer(&s, punto, VALE);
        assert!(!contesta());
    }
}

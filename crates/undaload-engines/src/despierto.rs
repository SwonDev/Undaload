//! Un `clamscan` que ya ha cargado las firmas y espera el siguiente archivo. Cargarlas son segundos y más de un
//! gigabyte, y casi nunca se mira uno solo.
//!
//! Es el mismo programa, con las mismas opciones y la misma caja que cuando se lanza para un archivo. La lista de lo que
//! tiene que mirar es su entrada, que lee línea a línea: mientras siga abierta, espera. No escucha en ningún sitio, y al
//! desaparecer la app se le cierra la entrada y termina.
//!
//! Solo ahorra tiempo: lo que no conteste, porque se caiga o porque no se le pueda dar, se mira como si no existiera.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use crate::escaneo_local::{CarpetaTemporal, EstadoClamscan};
use crate::procesos::Testigo;

/// Lo que espera al siguiente antes de irse.
const RATO: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 20 });
/// Cada cuánto se mira si le toca irse, o si alguien tiene más prisa.
const ENTRE_MIRADAS: Duration = Duration::from_millis(250);
/// Lo que se deja de intentar si se ha caído.
const TRAS_CAERSE: Duration = Duration::from_secs(60);
/// Lo que tiene que quedar disponible en el Mac para tenerlo esperando.
const HOLGURA: u64 = 4 << 30;
/// Los que se le dan de una vez. Lo que ocupan sus rutas cabe en la tubería.
const JUNTOS: usize = 32;
/// `clamscan` lee la lista en trozos de 1.024 bytes: una ruta más larga se la creería dos.
pub(crate) const RUTA_MAXIMA: usize = 1_000;

/// Con qué se lanzó. Si algo cambia, y las firmas cambian solas, ese ya no vale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clave {
    programa: PathBuf,
    firmas: Vec<(OsString, u64, Option<SystemTime>)>,
    de_fondo: bool,
}

impl Clave {
    pub(crate) fn de(programa: &Path, base: &Path, de_fondo: bool) -> std::io::Result<Self> {
        let mut firmas = Vec::new();
        for e in std::fs::read_dir(base)? {
            let e = e?;
            // Lo demás de la carpeta es de quien las baja.
            let suya = Path::new(&e.file_name())
                .extension()
                .is_some_and(|x| !["conf", "dat", "log", "sign"].iter().any(|n| x == *n));
            if suya && let Ok(m) = e.metadata() {
                firmas.push((e.path().into_os_string(), m.len(), m.modified().ok()));
            }
        }
        firmas.sort();
        Ok(Self {
            programa: programa.to_owned(),
            firmas,
            de_fondo,
        })
    }
}

/// Cómo ha ido una tanda de preguntas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fin {
    Todo,
    /// Otro análisis tiene más prisa.
    Cede,
    /// Se ha caído, o no llegó a arrancar.
    Caido,
}

#[derive(Debug)]
struct Despierto {
    clave: Clave,
    hijo: Child,
    entra: ChildStdin,
    dice: Receiver<String>,
    /// Se le da detrás de los demás: cuando contesta de él, ha acabado con todos.
    centinela: String,
    ultimo: Instant,
    _testigo: Testigo,
    /// Donde saca lo que llevan dentro los archivos.
    _temporal: CarpetaTemporal,
}

impl Despierto {
    fn nuevo(clave: Clave, orden: &Command, temporal: CarpetaTemporal) -> crate::Result<Self> {
        let centinela = temporal.ruta().join("fin");
        std::fs::write(&centinela, "fin\n")?;
        let centinela = centinela
            .to_str()
            .ok_or("la carpeta temporal no se puede escribir")?
            .to_owned();
        // Por la misma tubería, para que lo que diga llegue en el orden en que lo dice.
        let (sale, por_donde) = std::io::pipe()?;
        let mut hijo = Command::new(orden.get_program())
            .args(orden.get_args())
            .env_clear()
            .envs(orden.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(por_donde.try_clone()?)
            .stderr(por_donde)
            .process_group(0)
            .spawn()?;
        let listo = (|| {
            let testigo = Testigo::de(hijo.id(), true)?;
            let (envia, dice) = channel();
            std::thread::Builder::new()
                .name("antivirus".to_owned())
                .spawn(move || {
                    let mut sale = BufReader::new(sale);
                    let mut linea = Vec::new();
                    while sale.read_until(b'\n', &mut linea).is_ok_and(|n| n > 0) {
                        let dicha = String::from_utf8_lossy(&linea).trim_end().to_owned();
                        if envia.send(dicha).is_err() {
                            return;
                        }
                        linea.clear();
                    }
                })?;
            Ok::<_, std::io::Error>((testigo, dice))
        })();
        let (Ok((testigo, dice)), Some(entra)) = (listo, hijo.stdin.take()) else {
            acabar(&mut hijo);
            return Err("no se ha podido preparar el antivirus".into());
        };
        Ok(Self {
            clave,
            hijo,
            entra,
            dice,
            centinela,
            ultimo: Instant::now(),
            _testigo: testigo,
            _temporal: temporal,
        })
    }

    /// Pregunta por `rutas` y apunta en `estados` lo que conteste. Lo que no diga con claridad se queda sin apuntar.
    fn preguntar(
        &mut self,
        rutas: &[&str],
        estados: &mut [Option<EstadoClamscan>],
        ceder: impl Fn() -> bool,
    ) -> Fin {
        for (rutas, estados) in rutas.chunks(JUNTOS).zip(estados.chunks_mut(JUNTOS)) {
            let mut lista = String::new();
            for ruta in rutas.iter().copied().chain([self.centinela.as_str()]) {
                lista.push_str(ruta);
                lista.push('\n');
            }
            if self.entra.write_all(lista.as_bytes()).is_err() {
                return Fin::Caido;
            }
            let puestos: HashMap<&str, usize> = rutas.iter().copied().zip(0..).collect();
            let mut dicho: Vec<Vec<String>> = vec![Vec::new(); rutas.len()];
            loop {
                // En cada respuesta: con archivos pequeños no se calla nunca.
                if ceder() {
                    return Fin::Cede;
                }
                let linea = match self.dice.recv_timeout(ENTRE_MIRADAS) {
                    Ok(linea) => linea,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Fin::Caido,
                };
                let Some((ruta, estado)) = linea.rsplit_once(": ") else {
                    continue;
                };
                if ruta == self.centinela {
                    break;
                }
                if let Some(i) = puestos.get(ruta) {
                    dicho[*i].push(estado.to_owned());
                }
            }
            for (estado, dicho) in estados.iter_mut().zip(dicho) {
                *estado = crate::escaneo_local::de_lo_dicho(dicho);
            }
        }
        self.ultimo = Instant::now();
        Fin::Todo
    }

    fn sigue(&mut self) -> bool {
        matches!(self.hijo.try_wait(), Ok(None))
    }
}

impl Drop for Despierto {
    fn drop(&mut self) {
        acabar(&mut self.hijo);
    }
}

/// Con los suyos y sin esperar a que recoja: su carpeta se borra aparte, y la memoria hace falta ya.
fn acabar(hijo: &mut Child) {
    if let Ok(grupo) = libc::pid_t::try_from(hijo.id()) {
        // SAFETY: no recibe punteros. El grupo es del hijo, que no se ha recogido: el número sigue siendo suyo.
        unsafe { libc::killpg(grupo, libc::SIGKILL) };
    }
    let _ = hijo.kill();
    let _ = hijo.wait();
}

/// El sitio del antivirus: en toda la app hay uno como mucho, esperando o trabajando.
#[derive(Debug)]
pub(crate) struct Sitio {
    vivo: Option<Despierto>,
    caido: Option<Instant>,
    /// Hay un hilo que lo echará cuando le toque.
    vigilado: bool,
}

static SITIO: Mutex<Sitio> = Mutex::new(Sitio {
    vivo: None,
    caido: None,
    vigilado: false,
});

/// Alguien necesita la memoria: al acabar con lo que esté mirando, que no se quede.
static HACE_FALTA: AtomicBool = AtomicBool::new(false);

/// El turno de lanzar uno para un solo análisis. Si había otro esperando, se va: dos serían el doble de memoria.
pub(crate) fn turno() -> MutexGuard<'static, Sitio> {
    let mut sitio = SITIO.lock().unwrap_or_else(PoisonError::into_inner);
    sitio.vivo = None;
    sitio
}

/// Echa al que esté esperando, si lo hay. Con uno a medias no espera: se irá al acabar.
pub fn soltar() {
    match SITIO.try_lock() {
        Ok(mut sitio) => sitio.vivo = None,
        Err(TryLockError::Poisoned(e)) => e.into_inner().vivo = None,
        Err(TryLockError::WouldBlock) => HACE_FALTA.store(true, Ordering::SeqCst),
    }
}

/// Cómo se lanza uno: con su clave, y la orden para la carpeta que se le dé.
pub(crate) struct Receta<'a> {
    pub(crate) clave: Clave,
    pub(crate) orden: &'a dyn Fn(&Path) -> crate::Result<Command>,
    pub(crate) prefijo: &'static str,
}

impl Receta<'_> {
    fn lanzar(&self) -> crate::Result<Despierto> {
        let temporal = CarpetaTemporal::crear(self.prefijo)?;
        let orden = (self.orden)(temporal.ruta())?;
        Despierto::nuevo(self.clave.clone(), &orden, temporal)
    }
}

/// Pregunta por `rutas` al que esté esperando, o a uno nuevo que luego se queda un rato. `ceder` dice si hay alguien con
/// más prisa: entonces contesta de los que lleve, y hay que volver a llamar.
pub(crate) fn preguntar(
    receta: &Receta<'_>,
    rutas: &[&str],
    estados: &mut [Option<EstadoClamscan>],
    ceder: impl Fn() -> bool,
) -> bool {
    let mut sitio = SITIO.lock().unwrap_or_else(PoisonError::into_inner);
    let sitio = &mut *sitio;
    if sitio.caido.is_some_and(|c| c.elapsed() < TRAS_CAERSE) {
        sitio.vivo = None;
        return true;
    }
    if let Some(v) = &mut sitio.vivo
        && (v.clave != receta.clave || !v.sigue())
    {
        sitio.vivo = None;
    }
    let mut vivo = match sitio.vivo.take().map_or_else(|| receta.lanzar(), Ok) {
        Ok(vivo) => vivo,
        Err(e) => {
            undaload_sistema::diario::anotar("antivirus", e);
            sitio.caido = Some(Instant::now());
            return true;
        }
    };
    match vivo.preguntar(rutas, estados, ceder) {
        Fin::Cede => return false,
        Fin::Caido => {
            undaload_sistema::diario::anotar(
                "antivirus",
                "se ha cerrado a medias: se repite aparte",
            );
            sitio.caido = Some(Instant::now());
        }
        Fin::Todo => quedarse(sitio, vivo),
    }
    true
}

/// Lo deja esperando, si al Mac le sobra memoria.
fn quedarse(sitio: &mut Sitio, vivo: Despierto) {
    if HACE_FALTA.swap(false, Ordering::SeqCst) || !hay_holgura() {
        return;
    }
    sitio.vivo = Some(vivo);
    if !sitio.vigilado {
        let hilo = std::thread::Builder::new().name("antivirus-espera".to_owned());
        sitio.vigilado = hilo.spawn(vigilar).is_ok();
        if !sitio.vigilado {
            // Sin nadie que lo eche no puede quedarse.
            sitio.vivo = None;
        }
    }
}

fn vigilar() {
    loop {
        std::thread::sleep(ENTRE_MIRADAS);
        let mut sitio = match SITIO.try_lock() {
            Ok(sitio) => sitio,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => continue,
        };
        let espera = sitio
            .vivo
            .as_mut()
            .is_some_and(|v| v.ultimo.elapsed() < RATO && v.sigue());
        if !espera || !hay_holgura() {
            sitio.vivo = None;
            sitio.vigilado = false;
            return;
        }
    }
}

/// Carga las firmas para algo que está a punto de llegar. Si no llega, se va como los demás.
pub(crate) fn preparar(receta: &Receta<'_>) {
    let Ok(mut sitio) = SITIO.try_lock() else {
        return;
    };
    let caido = sitio.caido.is_some_and(|c| c.elapsed() < TRAS_CAERSE);
    if sitio.vivo.is_some() || caido || !hay_holgura() {
        return;
    }
    match receta.lanzar() {
        Ok(vivo) => quedarse(&mut sitio, vivo),
        Err(e) => undaload_sistema::diario::anotar("antivirus", e),
    }
}

/// ¿Le sobra memoria al Mac, según él? Sin saberlo, no.
#[doc(hidden)]
#[must_use]
pub fn hay_holgura() -> bool {
    #[cfg(test)]
    if pruebas::SOBRA.load(Ordering::SeqCst) {
        return true;
    }
    let (Some(apuro), Some(libre), Some(total)) = (
        del_sistema::<i32>(c"kern.memorystatus_vm_pressure_level"),
        del_sistema::<i32>(c"kern.memorystatus_level"),
        del_sistema::<u64>(c"hw.memsize"),
    ) else {
        return false;
    };
    let libre = u64::try_from(libre).unwrap_or_default().min(100);
    apuro <= 1 && total / 100 * libre >= HOLGURA
}

/// Con esta memoria o menos, la app se mide: el sistema y lo demás ya la tienen casi llena.
pub const POCA_MEMORIA: u64 = 8 << 30;

/// Es un Mac de poca memoria. Sin saberlo, no.
#[must_use]
pub fn con_poca_memoria() -> bool {
    memoria_del_mac().is_some_and(|m| m <= POCA_MEMORIA)
}

/// Los octetos de memoria que tiene este Mac.
#[must_use]
pub fn memoria_del_mac() -> Option<u64> {
    del_sistema(c"hw.memsize")
}

pub(crate) fn del_sistema<T: Copy + Default>(nombre: &std::ffi::CStr) -> Option<T> {
    let mut valor = T::default();
    let mut mide = size_of::<T>();
    // SAFETY: el nombre acaba en cero, y se escribe en `valor` como mucho lo que mide, que se comprueba después.
    let fin = unsafe {
        libc::sysctlbyname(
            nombre.as_ptr(),
            (&raw mut valor).cast(),
            &raw mut mide,
            std::ptr::null_mut(),
            0,
        )
    };
    (fin == 0 && mide == size_of::<T>()).then_some(valor)
}

/// El proceso que está esperando, si lo hay.
#[doc(hidden)]
#[must_use]
pub fn quien_espera() -> Option<u32> {
    let sitio = SITIO.lock().unwrap_or_else(PoisonError::into_inner);
    sitio.vivo.as_ref().map(|v| v.hijo.id())
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    static UNA: Mutex<()> = Mutex::new(());

    /// La memoria que quede en el Mac no decide lo que sale en una prueba.
    pub(super) static SOBRA: AtomicBool = AtomicBool::new(false);

    thread_local! {
        static MIA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Este hilo trabaja para la prueba que tiene el sitio.
    pub(crate) fn tambien_mia() {
        MIA.set(true);
    }

    /// Las demás pruebas que analizan esperan a la que tiene el sitio: si no, le echarían al que cuenta.
    pub(crate) fn a_su_vez() -> Option<MutexGuard<'static, ()>> {
        (!MIA.get()).then(|| UNA.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// El sitio es de toda la app, y en las pruebas, de todas: de una en una, y como si nadie hubiera estado.
    pub(crate) fn para_mi() -> MutexGuard<'static, ()> {
        tambien_mia();
        SOBRA.store(true, Ordering::SeqCst);
        let mia = UNA.lock().unwrap_or_else(PoisonError::into_inner);
        let mut sitio = turno();
        sitio.caido = None;
        HACE_FALTA.store(false, Ordering::SeqCst);
        drop(sitio);
        mia
    }

    #[test]
    fn el_mac_dice_como_anda_de_memoria() {
        assert!(del_sistema::<u64>(c"hw.memsize").is_some_and(|m| m > 1 << 30));
        assert!(
            del_sistema::<i32>(c"kern.memorystatus_level").is_some_and(|l| (0..=100).contains(&l))
        );
        assert_eq!(del_sistema::<i32>(c"kern.no_existe"), None);
        assert_eq!(
            del_sistema::<i32>(c"hw.memsize"),
            None,
            "no cabe: no se adivina"
        );
    }
}

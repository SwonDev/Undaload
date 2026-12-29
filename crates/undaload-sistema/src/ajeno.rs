//! Lanzar un programa que no es nuestro sin prestarle los permisos de la app.
//!
//! macOS le apunta a quien lanza lo que hace el lanzado: si la persona ha dejado a Undaload manejar otras apps, un
//! programa lanzado como siempre también podría. [`Ajeno`] responde solo de sí mismo, va en su propio grupo y escribe lo
//! que dice en un archivo.

use std::collections::BTreeSet;
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io::{Error, Result};
use std::os::fd::{AsRawFd as _, BorrowedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::process::Command;
use std::ptr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

unsafe extern "C" {
    /// De `libquarantine`, dentro de libSystem: es lo que usan Terminal y los navegadores.
    fn responsibility_spawnattrs_setdisclaim(
        atributos: *mut libc::posix_spawnattr_t,
        si: libc::c_int,
    ) -> libc::c_int;
    /// A quién le pregunta macOS por los permisos de ese proceso.
    fn responsibility_get_pid_responsible_for_pid(proceso: libc::pid_t) -> libc::pid_t;
}

/// ¿Responde este proceso de sí mismo? Si no, macOS le deja lo que la persona le haya permitido a quien lo lanzó.
#[must_use]
pub fn responde_solo() -> bool {
    es_su_responsable(std::process::id())
}

/// ¿Responde de sí mismo el proceso con ese número?
#[must_use]
pub fn es_su_responsable(proceso: u32) -> bool {
    // SAFETY: pregunta un número y no toca nada más.
    libc::pid_t::try_from(proceso)
        .is_ok_and(|p| unsafe { responsibility_get_pid_responsible_for_pid(p) == p })
}

/// El número del proceso por cuyos permisos le pregunta macOS a este.
#[must_use]
pub fn quien_responde() -> Option<u32> {
    // SAFETY: preguntan un número y no tocan nada más.
    let quien = unsafe { responsibility_get_pid_responsible_for_pid(libc::getpid()) };
    u32::try_from(quien).ok()
}

/// Lo que el núcleo sabe de la vida de un proceso (`proc_uniqidentifierinfo`).
#[repr(C)]
struct Vida {
    programa: [u8; 16],
    unico: u64,
    padre: u64,
    /// Cambia cada vez que el proceso pasa a ser otro programa.
    version: i32,
    /// La que tenía el padre cuando nació este. Cero en los macOS que no lo cuentan.
    del_padre: i32,
    reservado: [u64; 2],
}

impl Vida {
    fn de(proceso: u32) -> Option<Self> {
        const CUAL: libc::c_int = 17;
        let proceso = libc::c_int::try_from(proceso).ok()?;
        let cabe = libc::c_int::try_from(size_of::<Self>()).ok()?;
        // SAFETY: es una tabla de números, y todo ceros es un valor suyo.
        let mut vida: Self = unsafe { std::mem::zeroed() };
        // SAFETY: escribe como mucho `cabe` en `vida`, que los tiene, y dice cuánto.
        let escrito = unsafe { libc::proc_pidinfo(proceso, CUAL, 1, (&raw mut vida).cast(), cabe) };
        (escrito == cabe).then_some(vida)
    }
}

/// Quién ha lanzado este proceso, si sigue siendo el programa que era entonces. Un programa puede lanzar a otro y convertirse luego en
/// Undaload, y mirar solo dónde está el del padre no lo distingue.
#[must_use]
pub fn quien_me_lanza() -> Option<u32> {
    let padre = std::os::unix::process::parent_id();
    let (yo, suya) = (Vida::de(std::process::id())?, Vida::de(padre)?);
    let el_mismo = yo.del_padre == 0 || yo.del_padre == suya.version;
    (yo.padre == suya.unico && el_mismo).then_some(padre)
}

/// ¿Ha lanzado `programa` este proceso?
#[must_use]
pub fn me_lanza(programa: &Path) -> bool {
    let suya = quien_me_lanza()
        .and_then(|p| i32::try_from(p).ok())
        .and_then(crate::tuneles::ruta_de);
    match (
        suya.map(|r| Path::new(&r).canonicalize()),
        programa.canonicalize(),
    ) {
        (Some(Ok(suya)), Ok(programa)) => suya == programa,
        _ => false,
    }
}

/// Que este proceso responda de sí mismo, para no usar los permisos de la app que lo ha lanzado. Si aún no responde, vuelve a empezar
/// aquí mismo: el mismo programa y los mismos argumentos, con el mismo número, la misma caja y las mismas tuberías. Va lo primero en
/// `main`, con un solo hilo.
///
/// # Errors
/// Si macOS no deja. Entonces sigue teniendo los de quien lo lanzó.
pub fn responder_por_mi() -> Result<()> {
    /// Ya se ha vuelto a empezar una vez.
    const YA: &str = "UNDALOAD_RESPONDE_SOLO";
    if responde_solo() {
        return Ok(());
    }
    if std::env::var_os(YA).is_some() {
        return Err(Error::other("macOS no deja que responda de sí mismo"));
    }
    let en_c = |b: &[u8]| CString::new(b).map_err(|_| Error::other("un argumento lleva un cero"));
    let programa = en_c(std::env::current_exe()?.as_os_str().as_bytes())?;
    let dichos = std::env::args_os()
        .map(|a| en_c(a.as_bytes()))
        .collect::<Result<Vec<_>>>()?;
    let puestas = std::env::vars_os()
        .chain([variable(YA, "1")])
        .map(|(n, v)| en_c(&[n.as_bytes(), b"=", v.as_bytes()].concat()))
        .collect::<Result<Vec<_>>>()?;
    Err(seguir_como(&programa, &dichos, &puestas))
}

/// Lo que se le dice al auxiliar para que dé el paso.
const POR_SU_CUENTA: &str = "--por-su-cuenta";
/// Quién lo da, al lado de la app.
const QUIEN: &str = "undaload-reproductor";

/// Una orden para `programa`, a falta de sus argumentos, que responderá de sí mismo y no usará los permisos de la app. Conserva el
/// número de proceso, las tuberías y a quien lo lanza. Lo hace el auxiliar que va al lado de la app; sin él, sale como siempre.
#[must_use]
pub fn por_su_cuenta(programa: &str) -> Command {
    let auxiliar = std::env::current_exe().map(|este| este.with_file_name(QUIEN));
    match auxiliar {
        Ok(auxiliar) if auxiliar.is_file() => {
            let mut orden = Command::new(auxiliar);
            orden.args([POR_SU_CUENTA, programa]);
            orden
        }
        _ => Command::new(programa),
    }
}

/// Si a este proceso le han pedido el paso de [`por_su_cuenta`], lo da y deja de ser él. Solo vuelve, con el código de salida, si no ha
/// podido. No mira quién lo pide: el programa no gana nada que no tuviera, y pierde lo que le prestaba quien lo lanza.
#[must_use]
pub fn dar_el_paso() -> Option<i32> {
    let mut dichos = std::env::args_os().skip(1);
    if dichos.next()? != POR_SU_CUENTA {
        return None;
    }
    let en_c = |b: &[u8]| CString::new(b).ok();
    let dichos: Option<Vec<_>> = dichos.map(|a| en_c(a.as_bytes())).collect();
    let puestas: Option<Vec<_>> = std::env::vars_os()
        .map(|(n, v)| en_c(&[n.as_bytes(), b"=", v.as_bytes()].concat()))
        .collect();
    if let (Some(dichos), Some(puestas)) = (dichos, puestas)
        && let Some(programa) = dichos.first()
    {
        eprintln!("{}", seguir_como(programa, &dichos, &puestas));
    }
    Some(126)
}

/// Este proceso pasa a ser `programa`, que responde de sí mismo. Si sale bien, no vuelve.
fn seguir_como(programa: &CString, dichos: &[CString], puestas: &[CString]) -> Error {
    let lista = |de: &[CString]| -> Vec<*mut libc::c_char> {
        let punteros = de.iter().map(|c| c.as_ptr().cast_mut());
        punteros.chain([ptr::null_mut()]).collect()
    };
    let (dichos_c, puestas_c) = (lista(dichos), lista(puestas));
    // SAFETY: los atributos y las señales se inician antes de usarse; los textos y las listas viven hasta después de la llamada. Con
    // `SETEXEC` no nace otro proceso: si sale bien, no vuelve.
    let fallo = unsafe {
        let mut atributos: libc::posix_spawnattr_t = ptr::null_mut();
        let mut codigo = libc::posix_spawnattr_init(&raw mut atributos);
        if codigo == 0 {
            // Rust no hace caso de `SIGPIPE`, y eso se hereda: quien viene detrás la quiere como siempre.
            let mut de_siempre: libc::sigset_t = 0;
            libc::sigemptyset(&raw mut de_siempre);
            libc::sigaddset(&raw mut de_siempre, libc::SIGPIPE);
            libc::posix_spawnattr_setsigdefault(&raw mut atributos, &raw const de_siempre);
            let banderas = libc::POSIX_SPAWN_SETEXEC | libc::POSIX_SPAWN_SETSIGDEF;
            codigo = libc::posix_spawnattr_setflags(&raw mut atributos, banderas as libc::c_short);
            if codigo == 0 {
                codigo = responsibility_spawnattrs_setdisclaim(&raw mut atributos, 1);
            }
            if codigo == 0 {
                codigo = libc::posix_spawn(
                    ptr::null_mut(),
                    programa.as_ptr(),
                    ptr::null(),
                    &raw const atributos,
                    dichos_c.as_ptr(),
                    puestas_c.as_ptr(),
                );
            }
            libc::posix_spawnattr_destroy(&raw mut atributos);
        }
        codigo
    };
    Error::from_raw_os_error(fallo)
}

/// Un programa con todo lo que ha lanzado, que comparte su grupo.
#[derive(Debug)]
pub struct Ajeno {
    grupo: libc::pid_t,
    fin: Option<i32>,
}

impl Ajeno {
    /// Arranca `programa` con esos argumentos y nada más que ese entorno. Lo que diga va a `salida`.
    ///
    /// # Errors
    /// Si no arranca.
    pub fn nuevo(
        programa: &Path,
        argumentos: &[OsString],
        entorno: &[(OsString, OsString)],
        salida: &File,
    ) -> Result<Self> {
        Self::con_entrada(programa, argumentos, entorno, None, salida)
    }

    /// Lo mismo, y lee de `entrada`.
    ///
    /// # Errors
    /// Si no arranca.
    pub fn con_entrada(
        programa: &Path,
        argumentos: &[OsString],
        entorno: &[(OsString, OsString)],
        entrada: Option<BorrowedFd<'_>>,
        salida: &File,
    ) -> Result<Self> {
        let en_c =
            |b: &[u8]| CString::new(b).map_err(|_| Error::other("un argumento lleva un cero"));
        let programa = en_c(programa.as_os_str().as_bytes())?;
        let mut dichos = vec![programa.clone()];
        for argumento in argumentos {
            dichos.push(en_c(argumento.as_bytes())?);
        }
        let mut puestas = Vec::with_capacity(entorno.len());
        for (nombre, valor) in entorno {
            puestas.push(en_c(&[nombre.as_bytes(), b"=", valor.as_bytes()].concat())?);
        }
        let lista = |de: &[CString]| -> Vec<*mut libc::c_char> {
            let punteros = de.iter().map(|c| c.as_ptr().cast_mut());
            punteros.chain([ptr::null_mut()]).collect()
        };
        let (dichos_c, puestas_c) = (lista(&dichos), lista(&puestas));
        let bien = |codigo: libc::c_int| match codigo {
            0 => Ok(()),
            otro => Err(Error::from_raw_os_error(otro)),
        };
        let mut pid = 0;
        // SAFETY: atributos y acciones se inician antes de usarse y se sueltan al final, falle lo que falle; los
        // textos, las listas y el archivo viven hasta después de arrancar.
        unsafe {
            let mut atributos: libc::posix_spawnattr_t = ptr::null_mut();
            let mut acciones: libc::posix_spawn_file_actions_t = ptr::null_mut();
            bien(libc::posix_spawnattr_init(&raw mut atributos))?;
            if let Err(e) = bien(libc::posix_spawn_file_actions_init(&raw mut acciones)) {
                libc::posix_spawnattr_destroy(&raw mut atributos);
                return Err(e);
            }
            let hecho = (|| {
                let banderas = libc::POSIX_SPAWN_SETPGROUP | libc::POSIX_SPAWN_CLOEXEC_DEFAULT;
                bien(libc::posix_spawnattr_setflags(
                    &raw mut atributos,
                    banderas as libc::c_short,
                ))?;
                bien(libc::posix_spawnattr_setpgroup(&raw mut atributos, 0))?;
                bien(responsibility_spawnattrs_setdisclaim(&raw mut atributos, 1))?;
                bien(match entrada {
                    Some(entrada) => libc::posix_spawn_file_actions_adddup2(
                        &raw mut acciones,
                        entrada.as_raw_fd(),
                        0,
                    ),
                    None => libc::posix_spawn_file_actions_addopen(
                        &raw mut acciones,
                        0,
                        c"/dev/null".as_ptr(),
                        libc::O_RDONLY,
                        0,
                    ),
                })?;
                for cual in [1, 2] {
                    bien(libc::posix_spawn_file_actions_adddup2(
                        &raw mut acciones,
                        salida.as_raw_fd(),
                        cual,
                    ))?;
                }
                bien(libc::posix_spawn(
                    &raw mut pid,
                    programa.as_ptr(),
                    &raw const acciones,
                    &raw const atributos,
                    dichos_c.as_ptr(),
                    puestas_c.as_ptr(),
                ))
            })();
            libc::posix_spawn_file_actions_destroy(&raw mut acciones);
            libc::posix_spawnattr_destroy(&raw mut atributos);
            hecho?;
        }
        Ok(Self {
            grupo: pid,
            fin: None,
        })
    }

    /// El grupo en el que van él y los suyos.
    #[must_use]
    pub fn grupo(&self) -> i32 {
        self.grupo
    }

    /// Con qué salió el primero, si ya ha acabado: lo que lanzó puede seguir. Una señal cuenta como 128 y su número.
    pub fn salio(&mut self) -> Option<i32> {
        if self.fin.is_none() {
            let mut estado = 0;
            // SAFETY: es hijo nuestro y aún no se ha recogido.
            let quien = unsafe { libc::waitpid(self.grupo, &raw mut estado, libc::WNOHANG) };
            if quien == self.grupo {
                self.fin = Some(if libc::WIFEXITED(estado) {
                    libc::WEXITSTATUS(estado)
                } else {
                    128 + libc::WTERMSIG(estado)
                });
            } else if quien < 0 {
                self.fin = Some(-1);
            }
        }
        self.fin
    }

    /// ¿Queda alguno del grupo?
    pub fn vive(&mut self) -> bool {
        self.salio();
        queda_alguno(self.grupo)
    }

    /// Pide a todos que acaben y, al cumplirse el plazo, los corta.
    pub fn parar(&mut self, plazo: Duration) {
        if self.vive() {
            avisar(self.grupo, libc::SIGTERM);
        }
        let limite = Instant::now() + plazo;
        while self.vive() && Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Se pregunta otra vez: el número de un grupo vacío puede ser ya de otro.
        if self.vive() {
            avisar(self.grupo, libc::SIGKILL);
            while self.salio().is_none() {
                std::thread::sleep(Duration::from_millis(2));
            }
            // Los demás tardan un poco más si estaban con la tarjeta gráfica, y aún tienen abierto lo suyo.
            let limite = Instant::now() + TRAS_CORTAR;
            while self.vive() && Instant::now() < limite {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// Los que siguen cuando la app se cierra.
static SIGUEN: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

/// Lanza a uno que tiene que seguir cuando la app se cierre: quien pone la versión nueva y quien vigila su estreno. Son
/// los únicos; a los demás se los lleva el cierre ([`crate::procesos::acabar_con`]).
///
/// Mientras nace nadie puede preguntar quién sigue: si no, el cierre lo vería entre los suyos sin saber que lo es.
///
/// # Errors
/// Si no arranca.
pub fn que_siga(lanzar: impl FnOnce() -> Result<Ajeno>) -> Result<Ajeno> {
    let mut siguen = SIGUEN.lock().unwrap_or_else(PoisonError::into_inner);
    let suyo = lanzar()?;
    siguen.extend(u32::try_from(suyo.grupo));
    Ok(suyo)
}

/// Los números de [`que_siga`].
#[must_use]
pub fn los_que_siguen() -> BTreeSet<u32> {
    SIGUEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Lo que se espera a que macOS recoja un grupo ya cortado.
const TRAS_CORTAR: Duration = Duration::from_secs(5);

fn avisar(grupo: libc::pid_t, senal: libc::c_int) {
    // SAFETY: es el grupo que se creó para él.
    unsafe { libc::killpg(grupo, senal) };
}

fn queda_alguno(grupo: libc::pid_t) -> bool {
    // SAFETY: la señal cero solo pregunta. Un zombi contesta «no permitido», y ya no está vivo.
    unsafe { libc::killpg(grupo, 0) == 0 }
}

/// Lo que hay que poner delante de las variables: de fuera no se hereda nada.
#[must_use]
pub fn variable(nombre: &str, valor: impl AsRef<OsStr>) -> (OsString, OsString) {
    (nombre.into(), valor.as_ref().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Este mismo programa hace de lanzado: dice si lo ha lanzado quien se le nombra.
    #[test]
    fn solo_cuenta_quien_lo_ha_lanzado_de_verdad() {
        const QUIEN: &str = "UNDALOAD_QUIEN_LANZA";
        if let Some(quien) = std::env::var_os(QUIEN) {
            println!("me lanza: {}", me_lanza(Path::new(&quien)));
            return;
        }
        let este = std::env::current_exe().expect("esta prueba");
        let suyo = "solo_cuenta_quien_lo_ha_lanzado_de_verdad";
        let dice = |orden: &mut Command, quien: &Path| {
            let fin = orden.env(QUIEN, quien).output().expect("arranca");
            let dice = String::from_utf8_lossy(&fin.stdout).into_owned();
            assert!(dice.contains("me lanza: "), "{dice}");
            dice.contains("me lanza: true")
        };
        let mio = || {
            let mut orden = Command::new(&este);
            orden.args([suyo, "--nocapture"]);
            orden
        };
        assert!(dice(&mut mio(), &este));
        assert!(!dice(&mut mio(), Path::new("/bin/sleep")));
        // Quien lo lanza se convierte luego en el programa que se espera.
        let guion = |cuando: &str| {
            let mut orden = Command::new("/bin/bash");
            orden
                .arg("-c")
                .arg(format!(
                    "({cuando} exec \"$0\" {suyo} --nocapture) & exec /bin/sleep 1"
                ))
                .arg(&este);
            orden
        };
        assert!(!dice(&mut guion("sleep 0.4;"), Path::new("/bin/sleep")));
    }

    fn lanzar(que: &str, nombre: &str) -> (Ajeno, std::path::PathBuf) {
        let ruta =
            std::env::temp_dir().join(format!("undaload-ajeno-{nombre}-{}", std::process::id()));
        let salida = File::create(&ruta).expect("archivo");
        let argumentos = ["-c".into(), que.into()];
        let entorno = [variable("PATH", "/bin:/usr/bin")];
        let suyo = Ajeno::nuevo(Path::new("/bin/sh"), &argumentos, &entorno, &salida);
        (suyo.expect("arranca"), ruta)
    }

    fn hasta(que: &str, mut listo: impl FnMut() -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !listo() {
            assert!(Instant::now() < limite, "no llega: {que}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn dice_con_que_salio_y_guarda_lo_que_dijo() {
        let (mut suyo, ruta) = lanzar("echo hola; echo mal >&2; echo $HOME; exit 57", "salida");
        hasta("acabar", || suyo.salio().is_some());
        assert_eq!(suyo.salio(), Some(57));
        let dicho = std::fs::read_to_string(&ruta).expect("salida");
        assert_eq!(dicho, "hola\nmal\n\n", "sin el entorno de la app");
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn lee_de_la_entrada_que_se_le_da() {
        use std::io::Write as _;
        use std::os::fd::AsFd as _;
        let ruta =
            std::env::temp_dir().join(format!("undaload-ajeno-entrada-{}", std::process::id()));
        let salida = File::create(&ruta).expect("archivo");
        let (lee, mut escribe) = std::io::pipe().expect("tubería");
        let cat = Path::new("/bin/cat");
        let mut suyo =
            Ajeno::con_entrada(cat, &[], &[], Some(lee.as_fd()), &salida).expect("arranca");
        escribe.write_all(b"hola").expect("se le dice");
        drop(escribe);
        hasta("acabar", || suyo.salio().is_some());
        assert_eq!(std::fs::read_to_string(&ruta).expect("salida"), "hola");
        let _ = std::fs::remove_file(ruta);
    }

    /// Un lanzador abre el juego y se va: cerrado es que no quede nadie, y parar es pararlos a todos.
    #[test]
    fn lo_que_deja_abierto_cuenta_y_tambien_se_para() {
        let (mut suyo, ruta) = lanzar("sleep 60 & exit 4", "hijo");
        hasta("acabar el primero", || suyo.salio().is_some());
        assert_eq!(suyo.salio(), Some(4));
        assert!(suyo.vive());
        suyo.parar(Duration::from_secs(5));
        hasta("vaciarse", || !suyo.vive());
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn quien_no_hace_caso_se_corta() {
        let (mut suyo, ruta) = lanzar(
            "trap '' TERM; echo ya; while :; do sleep 0.1; done",
            "terco",
        );
        hasta("arrancar", || {
            std::fs::read_to_string(&ruta).is_ok_and(|t| t.contains("ya"))
        });
        suyo.parar(Duration::from_millis(200));
        hasta("vaciarse", || !suyo.vive());
        assert_eq!(suyo.salio(), Some(128 + libc::SIGKILL));
        let _ = std::fs::remove_file(ruta);
    }
}

//! Que se caiga un programa auxiliar sin que macOS saque su aviso de «se cerró inesperadamente».
//!
//! Quien lee archivos de fuera puede caerse: para eso va aparte. Pero macOS se lo cuenta a la persona con una ventana
//! que no dice nada útil y que no viene a cuento. De los nuestros se encarga [`morir_callado`]. A los de macOS, que no
//! se pueden cambiar, los lanza [`Vigilado`]: su caída va a un puerto nuestro y no al del sistema, que así no hace ni
//! informe ni aviso.

use std::ffi::{CString, OsStr};
use std::io::{Error, Result};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr;

/// Desde aquí, si este proceso se cae, sale con un código de error y nada más. Es para los que hacen un encargo de
/// la app: la app en sí tiene que dejar su informe.
pub fn morir_callado() {
    extern "C" fn salir(senal: libc::c_int) {
        // SAFETY: `_exit` se puede llamar dentro de una señal.
        unsafe { libc::_exit(128 + senal) }
    }
    for senal in [
        libc::SIGABRT,
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGTRAP,
        libc::SIGFPE,
        libc::SIGSYS,
    ] {
        // SAFETY: la acción está entera, y la función solo sale del proceso. Con la pila agotada corre en la aparte
        // que pone Rust.
        unsafe {
            let mut accion: libc::sigaction = std::mem::zeroed();
            accion.sa_sigaction = salir as extern "C" fn(libc::c_int) as usize;
            accion.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(senal, &raw const accion, ptr::null_mut());
        }
    }
}

type Puerto = u32;

const DERECHO_A_RECIBIR: u32 = 1;
const HACER_ENVIO: u32 = 20;
const ENVIAR_UNA_VEZ: u32 = 18;
const ENVIAR: i32 = 1;
const RECIBIR: i32 = 2;
const ENVIAR_CON_PLAZO: i32 = 0x10;
const RECIBIR_CON_PLAZO: i32 = 0x100;
/// `EXC_MASK_CRASH | EXC_MASK_CORPSE_NOTIFY`. Lo primero dice que el proceso se cae; lo segundo es con lo que se
/// despierta a quien hace el informe. De los programas de macOS solo se desvía lo segundo, y es lo que calla el aviso.
const CAIDAS: u32 = 1 << 10 | 1 << 13;
/// `EXCEPTION_IDENTITY_PROTECTED | MACH_EXCEPTION_CODES`: dice quién se cae sin dar mando sobre él.
const SIN_MANDO: i32 = (4_u32 | 0x8000_0000).cast_signed();

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Cabecera {
    bits: u32,
    mide: u32,
    lejos: Puerto,
    aqui: Puerto,
    vale: Puerto,
    id: i32,
}

/// La contestación que espera el sistema: `KERN_SUCCESS`, «ya está atendida».
#[repr(C)]
struct Atendida {
    cabecera: Cabecera,
    ndr: [u8; 8],
    fin: i32,
}

#[repr(C, align(8))]
struct Recibido {
    cabecera: Cabecera,
    resto: [u8; 1_000],
}

unsafe extern "C" {
    static mach_task_self_: Puerto;
    fn mach_port_allocate(tarea: Puerto, derecho: u32, nombre: *mut Puerto) -> i32;
    fn mach_port_insert_right(tarea: Puerto, nombre: Puerto, de: Puerto, como: u32) -> i32;
    fn mach_port_deallocate(tarea: Puerto, nombre: Puerto) -> i32;
    fn mach_port_mod_refs(tarea: Puerto, nombre: Puerto, derecho: u32, cuantos: i32) -> i32;
    fn mach_msg(
        mensaje: *mut Cabecera,
        opciones: i32,
        envia: u32,
        recibe: u32,
        puerto: Puerto,
        plazo: u32,
        aviso: Puerto,
    ) -> i32;
    fn mach_msg_destroy(mensaje: *mut Cabecera);
    fn posix_spawnattr_setexceptionports_np(
        atributos: *mut libc::posix_spawnattr_t,
        cuales: u32,
        puerto: Puerto,
        como: libc::c_int,
        estado: libc::c_int,
    ) -> libc::c_int;
    fn posix_spawn_file_actions_addchdir_np(
        acciones: *mut libc::posix_spawn_file_actions_t,
        ruta: *const libc::c_char,
    ) -> libc::c_int;
}

/// Donde llegan las caídas de un proceso.
struct Buzon(Puerto);

impl Buzon {
    fn nuevo() -> Result<Self> {
        let mut puerto = 0;
        // SAFETY: `puerto` es nuestro, y si falla lo segundo lo suelta `Drop`.
        unsafe {
            if mach_port_allocate(mach_task_self_, DERECHO_A_RECIBIR, &raw mut puerto) != 0 {
                return Err(Error::other("no hay puerto para vigilar un proceso"));
            }
            let suyo = Self(puerto);
            if mach_port_insert_right(mach_task_self_, puerto, puerto, HACER_ENVIO) != 0 {
                return Err(Error::other("no se puede vigilar un proceso"));
            }
            Ok(suyo)
        }
    }

    /// ¿Ha llegado una caída? Si es que sí, ya queda contestada.
    fn mirar(&self) -> bool {
        let mut recibido = Recibido {
            cabecera: Cabecera::default(),
            resto: [0; 1_000],
        };
        let cabe = size_of::<Recibido>() as u32;
        // SAFETY: el mensaje cabe en `recibido`, que es nuestro; la contestación lleva su medida, y lo que traía el
        // mensaje se suelta una sola vez: su puerto de respuesta se gasta al contestar.
        unsafe {
            let pedido = &raw mut recibido.cabecera;
            let opciones = RECIBIR | RECIBIR_CON_PLAZO;
            if mach_msg(pedido, opciones, 0, cabe, self.0, 0, 0) != 0 {
                return false;
            }
            let mide = size_of::<Atendida>() as u32;
            let mut dicho = Atendida {
                cabecera: Cabecera {
                    bits: ENVIAR_UNA_VEZ,
                    mide,
                    lejos: recibido.cabecera.lejos,
                    id: recibido.cabecera.id + 100,
                    ..Cabecera::default()
                },
                ndr: [0, 0, 0, 0, 1, 0, 0, 0],
                fin: 0,
            };
            let opciones = ENVIAR | ENVIAR_CON_PLAZO;
            if mach_msg(&raw mut dicho.cabecera, opciones, mide, 0, 0, 100, 0) == 0 {
                recibido.cabecera.lejos = 0;
                recibido.cabecera.bits &= !0x1f;
            }
            mach_msg_destroy(&raw mut recibido.cabecera);
        }
        true
    }
}

impl Drop for Buzon {
    fn drop(&mut self) {
        // SAFETY: los dos derechos son de este puerto y no los usa nadie más.
        unsafe {
            mach_port_deallocate(mach_task_self_, self.0);
            mach_port_mod_refs(mach_task_self_, self.0, DERECHO_A_RECIBIR, -1);
        }
    }
}

/// Cómo va un proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Va {
    Sigue,
    /// Ha acabado, bien o mal.
    Acabo(bool),
    /// Se ha caído.
    Cayo,
}

/// Un programa de macOS que hace un encargo, sin red de seguridad del sistema: si se cae, solo lo sabemos nosotros. Va
/// en su propio grupo, sin entrada ni salida, y no sobrevive a este valor.
pub struct Vigilado {
    pid: libc::pid_t,
    buzon: Buzon,
    fin: Option<Va>,
}

impl Vigilado {
    /// Arranca `programa` con esos argumentos y nada más que ese entorno.
    ///
    /// # Errors
    /// Si no arranca, o si no se le puede vigilar: sin eso no se lanza.
    pub fn nuevo(
        programa: &Path,
        argumentos: &[&OsStr],
        entorno: &[(&str, &OsStr)],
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
        let buzon = Buzon::nuevo()?;
        let mut pid = 0;
        let bien = |codigo: libc::c_int| match codigo {
            0 => Ok(()),
            otro => Err(Error::from_raw_os_error(otro)),
        };
        // SAFETY: atributos y acciones se inician antes de usarse y se sueltan al final, falle lo que falle; los
        // textos y las listas viven hasta después de arrancar.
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
                bien(posix_spawnattr_setexceptionports_np(
                    &raw mut atributos,
                    CAIDAS,
                    buzon.0,
                    SIN_MANDO,
                    0,
                ))?;
                for (cual, modo) in [
                    (0, libc::O_RDONLY),
                    (1, libc::O_WRONLY),
                    (2, libc::O_WRONLY),
                ] {
                    bien(libc::posix_spawn_file_actions_addopen(
                        &raw mut acciones,
                        cual,
                        c"/dev/null".as_ptr(),
                        modo,
                        0,
                    ))?;
                }
                bien(posix_spawn_file_actions_addchdir_np(
                    &raw mut acciones,
                    c"/".as_ptr(),
                ))?;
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
            pid,
            buzon,
            fin: None,
        })
    }

    #[must_use]
    pub fn pid(&self) -> libc::pid_t {
        self.pid
    }

    /// Mira cómo va, sin esperar. Hay que preguntarlo a menudo: el que se cae se queda parado hasta que se le atiende.
    pub fn como_va(&mut self) -> Va {
        if let Some(fin) = self.fin {
            return fin;
        }
        let cayo = self.buzon.mirar();
        if cayo {
            self.cortar();
            self.fin = Some(Va::Cayo);
            return Va::Cayo;
        }
        let mut estado = 0;
        // SAFETY: es hijo nuestro y aún no se ha recogido.
        let quien = unsafe { libc::waitpid(self.pid, &raw mut estado, libc::WNOHANG) };
        if quien == 0 {
            return Va::Sigue;
        }
        let fin = if quien == self.pid && libc::WIFEXITED(estado) {
            Va::Acabo(libc::WEXITSTATUS(estado) == 0)
        } else {
            Va::Cayo
        };
        self.fin = Some(fin);
        fin
    }

    /// Acaba con él y con los suyos, y lo recoge. Mientras tanto se sigue atendiendo por si estaba cayéndose.
    fn cortar(&mut self) {
        // SAFETY: es el grupo que se creó para él, y aún no se ha recogido.
        unsafe { libc::killpg(self.pid, libc::SIGKILL) };
        loop {
            self.buzon.mirar();
            // SAFETY: es hijo nuestro; el estado no hace falta.
            let quien = unsafe { libc::waitpid(self.pid, ptr::null_mut(), libc::WNOHANG) };
            if quien != 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

impl Drop for Vigilado {
    fn drop(&mut self) {
        if self.fin.is_none() {
            self.cortar();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn acaba(que: &str) -> (Va, libc::pid_t) {
        let mut proceso = Vigilado::nuevo(
            Path::new("/bin/sh"),
            &[OsStr::new("-c"), OsStr::new(que)],
            &[("PATH", OsStr::new("/bin:/usr/bin"))],
        )
        .expect("arranca");
        let limite = Instant::now() + Duration::from_secs(20);
        loop {
            match proceso.como_va() {
                Va::Sigue => assert!(Instant::now() < limite, "no acaba"),
                fin => return (fin, proceso.pid()),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// ¿Ha hecho macOS un informe de ese proceso? Los guarda con el nombre del programa y dentro va el número.
    fn hay_informe(programa: &str, pid: libc::pid_t) -> bool {
        let carpeta = Path::new(&std::env::var_os("HOME").expect("casa"))
            .join("Library/Logs/DiagnosticReports");
        let suyo = format!("\"pid\" : {pid},");
        std::fs::read_dir(carpeta)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(programa))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .any(|informe| informe.contains(&suyo))
    }

    #[test]
    fn dice_si_acaba_bien_o_mal() {
        assert_eq!(acaba("exit 0").0, Va::Acabo(true));
        assert_eq!(acaba("exit 3").0, Va::Acabo(false));
    }

    /// `/bin/sh` es de macOS, como `qlmanage`, y se cae igual que él: con un aborto.
    #[test]
    fn la_caida_de_un_programa_de_macos_se_queda_aqui() {
        let (fin, pid) = acaba("kill -ABRT $$; sleep 5");
        assert_eq!(fin, Va::Cayo);
        // El informe, si lo hubiera, tarda un poco en escribirse.
        std::thread::sleep(Duration::from_secs(3));
        assert!(!hay_informe("sh", pid) && !hay_informe("bash", pid));
    }

    #[test]
    fn no_sobrevive_a_quien_lo_lanzo() {
        let proceso =
            Vigilado::nuevo(Path::new("/bin/sleep"), &[OsStr::new("60")], &[]).expect("arranca");
        let pid = proceso.pid();
        drop(proceso);
        // SAFETY: solo pregunta si sigue ahí.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    }
}

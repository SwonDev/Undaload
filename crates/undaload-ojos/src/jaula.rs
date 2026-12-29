//! El proceso de Blood, encerrado. Puede leerse a sí mismo y lo del sistema que necesita para arrancar, y nada más: ni lo
//! de la persona, ni la red, ni otros programas. Se le habla por dos tuberías, así que tampoco hay ningún puerto.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Lo contrario que `undaload_sistema::caja`, que parte de dejarlo todo: esto ejecuta los guiones de cualquier web y su
/// autor avisa de que nadie lo ha auditado. Lo que no esté aquí, no. Tampoco se le dice si algo de la persona existe, ni
/// cómo se llama su Mac.
///
/// Las letras del Mac no están a propósito: las cargaba todas y pasaba de 20 a 520 MB para leer el mismo texto. Lleva unas
/// suyas dentro, solo latinas, y para manejar una página se le dan otras pocas.
const REGLAS: &str = "(version 1)(deny default)\
    (allow process-fork)(allow process-exec* (literal (param \"PROGRAMA\")))\
    (allow signal (target same-sandbox))\
    (allow sysctl-read)(deny sysctl-read (sysctl-name \"kern.hostname\"))\
    (allow file-read-metadata)(deny file-read-metadata (subpath \"/Users\") (subpath \"/Volumes\") (subpath \"/Applications\"))\
    (allow file-read-metadata (literal (param \"PROGRAMA\")) (path-ancestors (param \"PROGRAMA\")))\
    (allow file-read-data (literal (param \"PROGRAMA\")) (literal \"/\")\
     (subpath \"/usr/lib\") (subpath \"/usr/share/zoneinfo\")\
     (subpath \"/private/var/db/timezone\") (subpath (param \"LETRAS\"))\
     (literal \"/dev/null\") (literal \"/dev/random\") (literal \"/dev/urandom\"))\
    (allow file-write-data (literal \"/dev/null\"))";

/// La orden que lo arranca. `letras` es la carpeta que tomará por la personal: ahí busca sus letras. Quien la use le pone la entrada y la salida, que son las dos tuberías.
///
/// # Errors
/// Si el programa no está.
pub(crate) fn orden(programa: &Path, letras: Option<&Path>, idioma: &str) -> io::Result<Command> {
    // Las reglas comparan rutas sin enlaces simbólicos.
    let programa = programa.canonicalize()?;
    let mut suyo = OsString::from("PROGRAMA=");
    suyo.push(&programa);
    let casa = letras.unwrap_or(Path::new("/var/empty"));
    let letras = casa.canonicalize()?;
    let mut suyas = OsString::from("LETRAS=");
    suyas.push(&letras);
    let mut orden = Command::new("/usr/bin/sandbox-exec");
    orden
        .arg("-D")
        .arg(suyo)
        .arg("-D")
        .arg(suyas)
        .args(["-p", REGLAS])
        .arg(&programa)
        .args([
            "--remote-debugging-pipe",
            "--no-startup-window",
            "--disable-extensions",
            "--disable-back-forward-cache",
        ])
        .arg(format!("--lang={idioma}"))
        .env_clear()
        .env("HOME", casa)
        // La hora de aquí diría dónde está la persona.
        .env("TZ", "UTC")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Con su propio grupo se acaba de una vez con él y con el proceso de cada página.
        .process_group(0);
    // SAFETY: entre `fork` y `exec` solo se llama a `dup2`, que se puede llamar ahí, y sobre las tres que se acaban de
    // poner.
    unsafe { orden.pre_exec(por_donde_las_espera) };
    Ok(orden)
}

/// Escucha por la 3 y habla por la 4, como Chrome. En la salida corriente no puede escribir: se mezclaría.
fn por_donde_las_espera() -> io::Result<()> {
    for (de, a) in [(0, 3), (1, 4), (2, 0), (2, 1)] {
        // SAFETY: las tres primeras están abiertas, y copiar una sobre otra no toca memoria.
        if unsafe { libc::dup2(de, a) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Acaba con él y con los suyos, estén como estén.
pub(crate) fn matar(grupo: i32) {
    if grupo > 1 {
        // SAFETY: solo manda una señal, y a un grupo que se creó para esto.
        unsafe { libc::kill(-grupo, libc::SIGKILL) };
    }
}

/// Los bytes que ocupan entre todos. Cero si ya no hay ninguno.
pub(crate) fn ocupa(grupo: i32) -> u64 {
    const DEL_GRUPO: u32 = 2;
    let mut suyos = [0_i32; 64];
    let bytes = i32::try_from(size_of_val(&suyos)).unwrap_or(0);
    // SAFETY: escribe como mucho `bytes` en `suyos`, que los tiene.
    let escritos = unsafe {
        libc::proc_listpids(
            DEL_GRUPO,
            grupo.cast_unsigned(),
            suyos.as_mut_ptr().cast(),
            bytes,
        )
    };
    let cuantos = usize::try_from(escritos).unwrap_or(0) / size_of::<i32>();
    suyos.iter().take(cuantos).map(|pid| de_uno(*pid)).sum()
}

fn de_uno(pid: i32) -> u64 {
    // SAFETY: es una tabla de números, y todo ceros es un valor suyo.
    let mut uso: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: con esa versión escribe una `rusage_info_v4`, que es lo que hay ahí.
    let mal = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut uso).cast()) };
    if mal == 0 { uso.ri_phys_footprint } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_lee_webs_no_usa_los_permisos_de_la_app() {
        let intenta = undaload_encierro::intenta::Intenta::nuevo();
        let mut orden = orden(intenta.programa(), None, "es").expect("orden");
        let sale = orden
            .args([intenta.a_quien().as_str(), "por-la-4"])
            .output()
            .expect("arranca");
        let dice = String::from_utf8_lossy(&sale.stdout);
        assert_eq!(undaload_encierro::intenta::lo_que_puede(&dice), [""; 0]);
    }
}

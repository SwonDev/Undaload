//! Quién llama a la puerta, dicho por macOS y no por él. El nombre se lo pone cada uno; la firma de su programa, no.
//!
//! Se le reconoce por dos cosas a la vez: el programa que pide y la app que responde por él, que es de quien son los permisos de
//! macOS. Así, dejar entrar a uno desde la Terminal no se lo deja a otro programa que se llame igual, ni al mismo desde otra app.

use std::os::fd::AsRawFd;
use std::path::Path;

use undaload_sistema::procesos::padre_de;

use crate::fuera::quien::{DeQuien, programa_de, requisito};

/// Un programa que llama.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quien {
    /// Con qué se le reconoce la próxima vez.
    pub(super) clave: String,
    /// La app que responde por él, para decírselo a la persona.
    pub(super) app: String,
}

/// La ficha que da macOS del proceso del otro lado. Lleva su número y cuál de los que lo han tenido es.
pub(super) type Ficha = [u8; 32];

pub(super) fn ficha(con: &impl AsRawFd) -> Option<Ficha> {
    /// `sys/un.h`: el nivel de los enchufes de este Mac, y la ficha de quien hay al otro lado.
    const SOL_LOCAL: libc::c_int = 0;
    const LOCAL_PEERTOKEN: libc::c_int = 6;
    let mut suya: Ficha = [0; 32];
    let mut mide = suya.len() as libc::socklen_t;
    // SAFETY: escribe como mucho `mide`, que es lo que ocupa.
    let fin = unsafe {
        libc::getsockopt(
            con.as_raw_fd(),
            SOL_LOCAL,
            LOCAL_PEERTOKEN,
            suya.as_mut_ptr().cast(),
            &raw mut mide,
        )
    };
    (fin == 0 && mide as usize == suya.len()).then_some(suya)
}

/// El número de proceso que lleva dentro.
fn numero(ficha: &Ficha) -> Option<u32> {
    let suyo = ficha.get(20..24)?;
    Some(u32::from_ne_bytes(suyo.try_into().ok()?))
}

/// La app que responde por ese proceso ante los permisos de macOS: por lo que se escribe en la Terminal, la Terminal.
fn responde_por(proceso: u32) -> Option<u32> {
    type Suya = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;
    // SAFETY: el nombre acaba en cero, y se busca entre lo que ya está cargado.
    let suya = unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_get_pid_responsible_for_pid".as_ptr(),
        )
    };
    if suya.is_null() {
        return None;
    }
    // SAFETY: es la de libSystem que se llama así, y esa es su forma.
    let suya = unsafe { std::mem::transmute::<*mut libc::c_void, Suya>(suya) };
    // SAFETY: solo recibe un número.
    let de_quien = unsafe { suya(i32::try_from(proceso).ok()?) };
    u32::try_from(de_quien).ok().filter(|p| *p > 0)
}

/// Quién es. Nada si macOS no lo sabe decir: entonces no entra. Tarda unas decenas de milisegundos.
pub(super) fn es(ficha: &Ficha) -> Option<Quien> {
    let suyo = numero(ficha)?;
    let firma = requisito(DeQuien::Ficha(ficha))?;
    let responde = responde_por(suyo)?;
    let app = requisito(DeQuien::Proceso(responde))?;
    let nuestra = requisito(DeQuien::Proceso(std::process::id()));
    // `undaload usa` y `undaload mcp` solo llevan y traen: quien pide es quien los ha llamado.
    let pide = if nuestra.as_ref() == Some(&firma) {
        let padre = padre_de(suyo).filter(|p| *p > 1 && responde != suyo)?;
        let el = requisito(DeQuien::Proceso(padre))?;
        // Si mientras se miraba ha acabado, ese número puede ser ya de otro.
        (padre_de(suyo) == Some(padre)).then_some(el)?
    } else {
        firma
    };
    // Lo que haya lanzado la propia app, como un juego, no puede pedir en su nombre.
    if nuestra.as_ref() == Some(&app) {
        return None;
    }
    Some(Quien {
        clave: format!("{pide}\n{app}"),
        app: se_llama(&programa_de(responde)?),
    })
}

/// «Terminal», de `/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal`.
fn se_llama(programa: &Path) -> String {
    let de_app = programa.ancestors().filter(|p| undaload_sistema::es_app(p));
    let suyo = de_app.last();
    let suyo = suyo.map_or_else(|| programa.file_name(), Path::file_stem);
    suyo.unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_app_se_llama_como_en_aplicaciones() {
        for (programa, app) in [
            (
                "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
                "Terminal",
            ),
            (
                "/Applications/Una.app/Contents/Frameworks/Otra (Helper).app/Contents/MacOS/Otra",
                "Una",
            ),
            ("/opt/homebrew/bin/tmux", "tmux"),
        ] {
            assert_eq!(se_llama(Path::new(programa)), app);
        }
    }

    /// Dos programas distintos no son el mismo, los llame quien los llame.
    #[test]
    fn cada_programa_tiene_su_clave() {
        let en =
            undaload_encierro::carpeta_corta().join(format!("puerta-quien-{}", std::process::id()));
        let _ = std::fs::remove_file(&en);
        let oye = std::os::unix::net::UnixListener::bind(&en).expect("enchufe");
        let quien = |programa: &str, palabras: &[&str]| {
            let mut suyo = std::process::Command::new(programa)
                .args(palabras)
                .arg(&en)
                .stdin(std::process::Stdio::piped())
                .spawn()
                .expect("arranca");
            let (con, _) = oye.accept().expect("llama");
            let es = ficha(&con).as_ref().and_then(es);
            let _ = suyo.kill();
            let _ = suyo.wait();
            es
        };
        let nc = quien("/usr/bin/nc", &["-U"]).expect("se sabe quién es");
        assert_eq!(quien("/usr/bin/nc", &["-U"]), Some(nc.clone()));
        assert!(nc.clave.contains("com.apple.nc"), "{nc:?}");
        let por_perl =
            "use IO::Socket::UNIX; my $s = IO::Socket::UNIX->new(Peer => $ARGV[0]); sleep 20";
        let otro = quien("/usr/bin/perl", &["-e", por_perl]).expect("también");
        assert_ne!(otro.clave, nc.clave);
        let _ = std::fs::remove_file(en);
    }
}

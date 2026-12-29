//! El hilo entre la app y el taller: un enchufe Unix por el que van mensajes, bytes y archivos ya abiertos.
//!
//! Cada envío son ocho bytes con lo que miden el mensaje y lo que lleva detrás, el mensaje en JSON y los
//! bytes. Los archivos van pegados a los ocho primeros.

use std::fs::File;
use std::io::{Error, ErrorKind, Read as _, Result, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, RawFd};
use std::os::unix::net::UnixStream;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Lo más largo que se acepta: el índice de un comprimido con miles de archivos.
const MENSAJE_MAXIMO: u32 = 32 << 20;
/// Archivos que van en un envío.
pub(crate) const ARCHIVOS: usize = 9;

/// Sitio de sobra, y bien alineado, para la cabecera y los números de los archivos.
#[repr(C, align(8))]
struct Sobre([u8; 64]);

const fn cabida(archivos: usize) -> u32 {
    // SAFETY: solo hace una cuenta.
    unsafe { libc::CMSG_SPACE((archivos * size_of::<RawFd>()) as u32) }
}
const _: () = assert!(cabida(ARCHIVOS) as usize <= size_of::<Sobre>());

/// Manda un mensaje, con lo que lleva detrás y los archivos que van con él.
pub(crate) fn enviar(
    mut canal: &UnixStream,
    mensaje: &impl Serialize,
    detras: &[u8],
    archivos: &[&File],
) -> Result<()> {
    let texto = serde_json::to_vec(mensaje)?;
    let largo = |n: usize| u32::try_from(n).map_err(|_| Error::from(ErrorKind::InvalidInput));
    let mut cabecera = [0; 8];
    cabecera[..4].copy_from_slice(&largo(texto.len())?.to_le_bytes());
    cabecera[4..].copy_from_slice(&largo(detras.len())?.to_le_bytes());
    let mandados = if archivos.is_empty() {
        0
    } else {
        con_archivos(canal, &mut cabecera, archivos)?
    };
    canal.write_all(&cabecera[mandados..])?;
    canal.write_all(&texto)?;
    canal.write_all(detras)
}

/// Manda la cabecera con archivos y dice cuántos bytes suyos han salido.
fn con_archivos(canal: &UnixStream, cabecera: &mut [u8; 8], archivos: &[&File]) -> Result<usize> {
    if archivos.len() > ARCHIVOS {
        return Err(ErrorKind::InvalidInput.into());
    }
    let numeros: Vec<RawFd> = archivos.iter().map(|a| a.as_raw_fd()).collect();
    let mut sobre = Sobre([0; 64]);
    let mut trozo = libc::iovec {
        iov_base: cabecera.as_mut_ptr().cast(),
        iov_len: cabecera.len(),
    };
    // SAFETY: todo a cero es un `msghdr` válido.
    let mut envio: libc::msghdr = unsafe { std::mem::zeroed() };
    envio.msg_iov = &raw mut trozo;
    envio.msg_iovlen = 1;
    envio.msg_control = (&raw mut sobre).cast();
    envio.msg_controllen = cabida(numeros.len());
    // SAFETY: el sobre está alineado y, como se comprueba al compilar, le caben la cabecera y los números;
    // todo lo apuntado vive hasta que vuelve `sendmsg`.
    let fin = unsafe {
        let c = libc::CMSG_FIRSTHDR(&raw const envio);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(size_of_val(numeros.as_slice()) as u32);
        std::ptr::copy_nonoverlapping(
            numeros.as_ptr().cast::<u8>(),
            libc::CMSG_DATA(c),
            size_of_val(numeros.as_slice()),
        );
        libc::sendmsg(canal.as_raw_fd(), &raw const envio, 0)
    };
    usize::try_from(fin).map_err(|_| Error::last_os_error())
}

/// Recibe un mensaje. `tope` es lo más que puede llevar detrás. Al cerrarse el otro lado da
/// [`ErrorKind::UnexpectedEof`].
pub(crate) fn recibir<T: DeserializeOwned>(
    mut canal: &UnixStream,
    tope: u64,
) -> Result<(T, Vec<u8>, Vec<File>)> {
    let mut cabecera = [0_u8; 8];
    let mut archivos = Vec::new();
    let mut hay = 0;
    while hay < cabecera.len() {
        hay += recoger(canal, &mut cabecera[hay..], &mut archivos)?;
    }
    let [a, b, c, d, e, f, g, h] = cabecera;
    let (texto, detras) = (
        u32::from_le_bytes([a, b, c, d]),
        u32::from_le_bytes([e, f, g, h]),
    );
    if texto > MENSAJE_MAXIMO || u64::from(detras) > tope {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut mensaje = vec![0; texto as usize];
    canal.read_exact(&mut mensaje)?;
    let mut bytes = vec![0; detras as usize];
    canal.read_exact(&mut bytes)?;
    Ok((serde_json::from_slice(&mensaje)?, bytes, archivos))
}

/// Lee lo que haya, y se queda con los archivos que vengan pegados.
fn recoger(canal: &UnixStream, donde: &mut [u8], archivos: &mut Vec<File>) -> Result<usize> {
    let mut sobre = Sobre([0; 64]);
    let mut trozo = libc::iovec {
        iov_base: donde.as_mut_ptr().cast(),
        iov_len: donde.len(),
    };
    // SAFETY: todo a cero es un `msghdr` válido.
    let mut envio: libc::msghdr = unsafe { std::mem::zeroed() };
    envio.msg_iov = &raw mut trozo;
    envio.msg_iovlen = 1;
    envio.msg_control = (&raw mut sobre).cast();
    envio.msg_controllen = size_of::<Sobre>() as u32;
    // SAFETY: los punteros son a variables locales con el tamaño que se dice.
    let leidos = unsafe { libc::recvmsg(canal.as_raw_fd(), &raw mut envio, 0) };
    let leidos = match usize::try_from(leidos) {
        Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
        Ok(n) => n,
        Err(_) => {
            let error = Error::last_os_error();
            return if error.kind() == ErrorKind::Interrupted {
                Ok(0)
            } else {
                Err(error)
            };
        }
    };
    // SAFETY: `recvmsg` ha dejado en el sobre cabeceras bien formadas de `msg_controllen` bytes; cada número
    // es un archivo recién abierto en este proceso, que no tiene otro dueño.
    unsafe {
        let mut c = libc::CMSG_FIRSTHDR(&raw const envio);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let bytes = ((*c).cmsg_len as usize).saturating_sub(libc::CMSG_LEN(0) as usize);
                for i in 0..bytes / size_of::<RawFd>() {
                    let numero = libc::CMSG_DATA(c).cast::<RawFd>().add(i).read_unaligned();
                    libc::fcntl(numero, libc::F_SETFD, libc::FD_CLOEXEC);
                    archivos.push(File::from_raw_fd(numero));
                }
            }
            c = libc::CMSG_NXTHDR(&raw const envio, c);
        }
    }
    Ok(leidos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Seek as _;

    #[test]
    fn van_y_vuelven_mensajes_bytes_y_archivos() {
        let (a, b) = UnixStream::pair().expect("par");
        let ruta = std::env::temp_dir().join(format!("undaload-canal-{}", std::process::id()));
        std::fs::write(&ruta, "dentro").expect("archivo");
        let (uno, dos) = (
            File::open(&ruta).expect("uno"),
            File::open(&ruta).expect("dos"),
        );
        enviar(&a, &"hola", b"detras", &[&uno, &dos]).expect("con dos");
        enviar(&a, &7_u32, &[], &[]).expect("sin nada");
        let (texto, bytes, archivos) = recibir::<String>(&b, 100).expect("llega");
        assert_eq!((texto.as_str(), bytes.as_slice()), ("hola", &b"detras"[..]));
        assert_eq!(archivos.len(), 2);
        let mut leido = String::new();
        let mut suyo = &archivos[1];
        suyo.rewind().expect("al principio");
        suyo.read_to_string(&mut leido).expect("se lee");
        assert_eq!(leido, "dentro");
        let (numero, bytes, archivos) = recibir::<u32>(&b, 0).expect("llega");
        assert!(numero == 7 && bytes.is_empty() && archivos.is_empty());

        // Quien habla puede mentir: ni se reserva lo que dice, ni se acepta lo que no es.
        let mut suelto = &a;
        suelto.write_all(&[0xff; 8]).expect("mentira");
        assert_eq!(
            recibir::<u32>(&b, u64::MAX).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        enviar(&a, &0_u32, b"demasiado", &[]).expect("manda");
        assert_eq!(
            recibir::<u32>(&b, 3).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        drop(a);
        std::fs::remove_file(ruta).expect("limpia");
    }
}

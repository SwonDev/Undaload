//! Lo que queda en el disco de un archivo que la persona ha quitado de un torrent.
//!
//! Las piezas de un torrent no respetan los límites entre archivos: la última de uno suele llevar el
//! principio del siguiente. Para seguir compartiendo los que se conservan, del quitado quedan solo
//! esos bytes, en su sitio y con huecos en lo demás. Va con su mismo nombre, porque el motor lo
//! crearía otra vez, y oculto, porque no sirve para abrirlo.

use std::cell::Cell;
use std::ffi::CString;
use std::fs::{File, Metadata};
use std::io;
use std::marker::PhantomData;
use std::os::fd::AsRawFd as _;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{FileExt, MetadataExt as _};
use std::path::Path;

use crate::abridor::Marcha;

/// `UF_HIDDEN`: el Finder no lo enseña.
const OCULTO: u32 = 0x8000;
/// `UF_IMMUTABLE` y `UF_APPEND`: el candado del Finder y el de solo añadir. Con ellos no se mueve ni se borra.
const CANDADOS: u32 = 0x2 | 0x4;
/// Lo que un disco con huecos puede reservar de más, por redondeo.
const REDONDEO: u64 = 1024 * 1024;
const TROZO: usize = 256 * 1024;

fn ocupa(m: &Metadata) -> u64 {
    m.blocks() * 512
}

/// ¿Es un resto? Un torrent no puede ocultar así un archivo suyo: la marca no viaja en él.
#[must_use]
pub fn es_resto(m: &Metadata) -> bool {
    m.is_file() && m.st_flags() & OCULTO != 0 && (m.len() == 0 || ocupa(m) < m.len())
}

/// Pone unas marcas y quita otras, sin seguir enlaces.
fn marcar(ruta: &Path, poner: u32, quitar: u32) -> io::Result<()> {
    let ahora = ruta.symlink_metadata()?.st_flags();
    let marcas = (ahora | poner) & !quitar;
    if marcas == ahora {
        return Ok(());
    }
    let ruta = CString::new(ruta.as_os_str().as_bytes())?;
    // SAFETY: es una cadena terminada en cero que vive durante la llamada.
    if unsafe { libc::lchflags(ruta.as_ptr(), marcas) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Convierte en hueco lo que haya entre dos posiciones. Va después de escribir lo demás: APFS, por
/// debajo de unos 16 MB, rellena con ceros lo que se salta.
fn ahuecar(archivo: &File, desde: u64, hasta: u64) {
    // El sistema pide bloques enteros.
    let bloque = archivo.metadata().map_or(4096, |m| m.blksize());
    let (desde, hasta) = (desde.next_multiple_of(bloque), hasta / bloque * bloque);
    let Some(largo) = hasta.checked_sub(desde).filter(|n| *n > 0) else {
        return;
    };
    let hueco = libc::fpunchhole_t {
        fp_flags: 0,
        reserved: 0,
        fp_offset: desde as libc::off_t,
        fp_length: largo as libc::off_t,
    };
    // SAFETY: el descriptor está abierto y `hueco` vive durante la llamada, que solo lo lee. Si el
    // disco no admite huecos no cambia nada, y quien llama mira lo que ocupa.
    unsafe { libc::fcntl(archivo.as_raw_fd(), libc::F_PUNCHHOLE, &raw const hueco) };
}

pub(crate) fn ocultar(ruta: &Path) -> io::Result<()> {
    marcar(ruta, OCULTO, 0)
}

/// Vuelve a enseñarlo, si estaba oculto.
pub(crate) fn descubrir(ruta: &Path) {
    if ruta
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.st_flags() & OCULTO != 0)
    {
        let _ = marcar(ruta, 0, OCULTO);
    }
}

/// Escribe en `resto` los `trozos` (desde dónde y cuántos bytes) de `original`, cada uno en su sitio.
/// Van en orden. Falla sin dejar nada si el disco no admite huecos: ocuparía como el original.
pub(crate) fn dejar(original: &Path, resto: &Path, trozos: &[(u64, u64)]) -> io::Result<()> {
    let de = File::open(original)?;
    let a = File::options().write(true).create_new(true).open(resto)?;
    let hecho = (|| {
        let largo = trozos.iter().map(|(d, n)| d + n).max().unwrap_or(0);
        a.set_len(largo)?;
        let guardado: u64 = trozos.iter().map(|(_, n)| n).sum();
        let cabe = || -> io::Result<()> {
            if ocupa(&a.metadata()?) > guardado + REDONDEO {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "el formato de este disco no permite quitar solo este archivo: ocuparía lo mismo",
                ));
            }
            Ok(())
        };
        // Antes de escribir: rellenar un archivo grande puede tardar minutos.
        cabe()?;
        for (desde, cuantos) in trozos {
            copiar_tramo(&de, &a, *desde, *cuantos)?;
        }
        let mut hasta = 0;
        for (desde, cuantos) in trozos {
            ahuecar(&a, hasta, *desde);
            hasta = desde + cuantos;
        }
        a.sync_all()?;
        cabe()
    })();
    if hecho.is_err() {
        let _ = std::fs::remove_file(resto);
    }
    hecho
}

/// Por dónde va una copia.
struct Cuenta<'a> {
    marcha: &'a Marcha,
    /// Lo que ya constaba de otros archivos.
    antes: u64,
    /// Por qué ha fallado, si ha fallado: al dejarlo, macOS solo dice que se ha dejado.
    fallo: Cell<i32>,
}

/// Lo que `copyfile` lleva consigo para ir contándolo.
struct Estado<'a>(libc::copyfile_state_t, PhantomData<&'a Cuenta<'a>>);

impl<'a> Estado<'a> {
    fn que_cuenta(cuenta: &'a Cuenta<'a>) -> io::Result<Self> {
        // SAFETY: no recibe nada; lo que da se suelta en `drop`.
        let estado = Self(unsafe { libc::copyfile_state_alloc() }, PhantomData);
        if estado.0.is_null() {
            return Err(io::Error::last_os_error());
        }
        let avisa = al_copiar as *const () as *const libc::c_void;
        for (que, valor) in [
            (libc::COPYFILE_STATE_STATUS_CB, avisa),
            (libc::COPYFILE_STATE_STATUS_CTX, (&raw const *cuenta).cast()),
        ] {
            // SAFETY: el estado es de `copyfile_state_alloc`, y `cuenta` vive más que él. De estos dos se guarda el
            // puntero, no lo que hay en él.
            if unsafe { libc::copyfile_state_set(estado.0, que.cast_unsigned(), valor) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(estado)
    }
}

impl Drop for Estado<'_> {
    fn drop(&mut self) {
        // SAFETY: es el que dio `copyfile_state_alloc`, y nadie más lo tiene.
        unsafe { libc::copyfile_state_free(self.0) };
    }
}

/// Lo llama macOS cada poco mientras copia.
extern "C" fn al_copiar(
    que: libc::c_int,
    paso: libc::c_int,
    estado: libc::copyfile_state_t,
    _de: *const libc::c_char,
    _a: *const libc::c_char,
    cuenta: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: es la `Cuenta` que se le dio a este estado, que vive mientras dura la copia y nadie cambia.
    let Some(cuenta) = (unsafe { cuenta.cast::<Cuenta<'_>>().as_ref() }) else {
        return libc::COPYFILE_QUIT;
    };
    // Con un «sigue», lo intentaría otra vez sin parar: un disco lleno o quitado no se arregla solo.
    if paso == libc::COPYFILE_ERR {
        let fallo = io::Error::last_os_error().raw_os_error();
        let fallo = fallo.filter(|e| *e != 0);
        cuenta.fallo.set(fallo.unwrap_or(libc::EIO));
        return libc::COPYFILE_QUIT;
    }
    if que == libc::COPYFILE_COPY_DATA {
        let mut bytes: libc::off_t = 0;
        let donde = (&raw mut bytes).cast();
        // SAFETY: el estado es el de esta copia, y ese dato es un `off_t`.
        let leido = unsafe {
            libc::copyfile_state_get(estado, libc::COPYFILE_STATE_COPIED.cast_unsigned(), donde)
        };
        if leido == 0 {
            let van = u64::try_from(bytes).unwrap_or(0);
            cuenta.marcha.va_por(cuenta.antes + van);
        }
    }
    if cuenta.marcha.parada() {
        libc::COPYFILE_QUIT
    } else {
        libc::COPYFILE_CONTINUE
    }
}

/// Lo que se dice al dejarlo a la mitad.
pub const DEJADO: &str = "se ha dejado: todo sigue donde estaba";

/// Lo que se va a leer de un archivo al copiarlo: los huecos no se leen.
pub(crate) fn por_copiar(m: &Metadata) -> u64 {
    m.len().min(ocupa(m))
}

fn copiar_tramo(de: &File, a: &File, desde: u64, cuantos: u64) -> io::Result<()> {
    let mut bufer = vec![0; TROZO];
    let (mut pos, fin) = (desde, desde + cuantos);
    while pos < fin {
        let cabe = usize::try_from(fin - pos).map_or(TROZO, |n| n.min(TROZO));
        let bufer = &mut bufer[..cabe];
        de.read_exact_at(bufer, pos)?;
        a.write_all_at(bufer, pos)?;
        pos += cabe as u64;
    }
    Ok(())
}

/// Copia un archivo a otro disco con sus marcas, la de cuarentena incluida. Los huecos se conservan si
/// el otro disco los admite. No pisa nada, y si falla no deja nada. El candado se queda en el original: con él, la
/// copia no se podría poner en su nombre ni quitar.
///
/// En `marcha`, si se da, suma lo que va copiando, y deja de copiar si se le pide.
pub(crate) fn copiar(origen: &Path, destino: &Path, marcha: Option<&Marcha>) -> io::Result<()> {
    copiar_como(origen, destino, 0, marcha)
}

/// Como [`copiar`], sin ocupar nada si los dos están en el mismo disco y admite clones.
pub(crate) fn clonar(origen: &Path, destino: &Path) -> io::Result<()> {
    copiar_como(origen, destino, libc::COPYFILE_CLONE, None)
}

fn copiar_como(
    origen: &Path,
    destino: &Path,
    ademas: u32,
    marcha: Option<&Marcha>,
) -> io::Result<()> {
    if destino.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let ruta = |r: &Path| CString::new(r.as_os_str().as_bytes());
    let (de, a) = (ruta(origen)?, ruta(destino)?);
    let como = ademas
        | libc::COPYFILE_METADATA
        | libc::COPYFILE_DATA
        | libc::COPYFILE_DATA_SPARSE
        | libc::COPYFILE_EXCL
        | libc::COPYFILE_NOFOLLOW;
    let cuenta = marcha.map(|marcha| Cuenta {
        marcha,
        antes: marcha.hecho(),
        fallo: Cell::new(0),
    });
    let contada = cuenta.as_ref().map(Estado::que_cuenta).transpose()?;
    let estado = contada.as_ref().map_or(std::ptr::null_mut(), |e| e.0);
    // SAFETY: son dos cadenas terminadas en cero que viven durante la llamada, igual que el estado, que
    // admite nulo.
    if unsafe { libc::copyfile(de.as_ptr(), a.as_ptr(), estado, como) } == 0 {
        marcar(destino, 0, CANDADOS)
    } else {
        let fallo = match cuenta.as_ref().map(|c| c.fallo.get()) {
            Some(suyo) if suyo != 0 => io::Error::from_raw_os_error(suyo),
            _ => io::Error::last_os_error(),
        };
        // Si ha aparecido mientras tanto, es de otro.
        if fallo.kind() != io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(destino);
        }
        if marcha.is_some_and(Marcha::parada) {
            return Err(io::Error::other(DEJADO));
        }
        Err(fallo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_copia_de_un_archivo_bloqueado_se_puede_mover_y_borrar() {
        let base = std::env::temp_dir().join(format!("undaload-candado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (original, copia) = (base.join("o"), base.join("c"));
        std::fs::write(&original, "obra").expect("original");
        marcar(&original, CANDADOS, 0).expect("bloquear");
        copiar(&original, &copia, None).expect("copiar");
        std::fs::rename(&copia, base.join("d")).expect("se mueve");
        std::fs::remove_file(base.join("d")).expect("se borra");
        assert!(std::fs::remove_file(&original).is_err(), "el suyo sigue");
        marcar(&original, 0, CANDADOS).expect("soltar");
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn un_resto_guarda_lo_justo_y_se_distingue_de_un_archivo_oculto() {
        let base = std::env::temp_dir().join(format!("undaload-restos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (original, resto, copia) = (base.join("o"), base.join("r"), base.join("c"));
        let datos: Vec<u8> = (0..8_000_000_u32).map(|n| (n % 251) as u8 + 1).collect();
        std::fs::write(&original, &datos).expect("original");
        dejar(&original, &resto, &[(0, 100), (7_999_000, 1_000)]).expect("resto");
        let m = resto.metadata().expect("m");
        assert_eq!(m.len(), 8_000_000);
        assert!(ocupa(&m) < 200_000, "ocupa {}", ocupa(&m));
        assert!(!es_resto(&m), "aún se ve");
        ocultar(&resto).expect("ocultar");
        assert!(es_resto(&resto.metadata().expect("m")));
        copiar(&resto, &copia, None).expect("copiar");
        let c = copia.metadata().expect("c");
        assert!(es_resto(&c) && ocupa(&c) < 600_000, "ocupa {}", ocupa(&c));
        let leido = std::fs::read(&copia).expect("leer");
        assert_eq!(leido[..100], datos[..100]);
        assert_eq!(leido[7_999_000..], datos[7_999_000..]);
        assert!(leido[100..7_999_000].iter().all(|b| *b == 0));
        // Uno entero que la persona haya ocultado no es un resto.
        ocultar(&original).expect("ocultar");
        assert!(!es_resto(&original.metadata().expect("m")));
        descubrir(&resto);
        assert!(!es_resto(&resto.metadata().expect("m")));
        assert!(dejar(&original, &resto, &[]).is_err(), "no pisa nada");
        assert!(copiar(&original, &resto, None).is_err(), "no pisa nada");
        assert!(resto.exists(), "ni borra lo que ya estaba");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn al_copiar_se_sabe_cuanto_va_y_se_puede_dejar() {
        const M: u64 = 1 << 20;
        let base = std::env::temp_dir().join(format!("undaload-contada-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (origen, copia) = (base.join("a medias.mkv"), base.join("copia.mkv"));
        let f = File::create(&origen).expect("origen");
        // Como un torrent a medias: tres trozos sueltos en uno de cuarenta.
        for donde in [0, 20, 39] {
            f.write_all_at(&[7; M as usize], donde * M).expect("trozo");
        }
        drop(f);
        let antes = origen.metadata().expect("origen");
        assert!(ocupa(&antes) < 10 * M, "este disco no hace huecos");

        let marcha = Marcha::default();
        marcha.empezar(por_copiar(&antes));
        copiar(&origen, &copia, Some(&marcha)).expect("copiar");
        assert_eq!(marcha.parte(), Some(1.0));
        let hecha = copia.metadata().expect("copia");
        assert_eq!(hecha.len(), antes.len());
        assert!(ocupa(&hecha) < 10 * M, "los huecos se han llenado de ceros");
        // El siguiente se suma a lo que ya iba.
        marcha.empezar(por_copiar(&antes) * 2);
        for otra in ["1", "2"] {
            copiar(&origen, &base.join(otra), Some(&marcha)).expect("copiar");
        }
        assert_eq!(marcha.parte(), Some(1.0));

        std::fs::remove_file(&copia).expect("quitar");
        marcha.empezar(por_copiar(&antes));
        assert!(marcha.se_puede_dejar());
        marcha.parar();
        assert!(copiar(&origen, &copia, Some(&marcha)).is_err());
        assert!(!copia.exists(), "no deja nada a medias");
        assert_eq!(origen.metadata().expect("sigue").len(), antes.len());
        assert!(!marcha.rematar(), "lo dejado no se da por bueno");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    #[ignore = "monta una imagen de disco con hdiutil"]
    fn en_vivo_si_se_llena_el_disco_se_dice_y_no_se_insiste() {
        let base = std::env::temp_dir().join(format!("undaload-lleno-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        {
            let disco = crate::manager::pruebas::Disco::montar(&base);
            let (origen, copia) = (base.join("o"), disco.0.join("c"));
            std::fs::write(&origen, vec![7; 12 << 20]).expect("original");
            let error = copiar(&origen, &copia, Some(&Marcha::default())).expect_err("no cabe");
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            assert!(!copia.exists());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// macOS pregunta qué hacer al fallar: si se le dice que siga, vuelve a intentar lo mismo para siempre.
    #[test]
    fn al_fallar_no_se_insiste() {
        let marcha = Marcha::default();
        let cuenta = Cuenta {
            marcha: &marcha,
            antes: 0,
            fallo: Cell::new(0),
        };
        let suya = (&raw const cuenta).cast_mut().cast();
        let nada = std::ptr::null_mut();
        let dice = |paso| {
            let que = libc::COPYFILE_COPY_DATA;
            al_copiar(que, paso, nada, std::ptr::null(), std::ptr::null(), suya)
        };
        assert_eq!(dice(libc::COPYFILE_ERR), libc::COPYFILE_QUIT);
        assert_ne!(cuenta.fallo.get(), 0);
    }

    /// En un disco sin huecos el resto ocuparía lo que el original: se dice y no se toca nada.
    #[test]
    #[ignore = "monta una imagen de disco con hdiutil"]
    fn en_vivo_un_disco_sin_huecos_se_niega_sin_dejar_nada() {
        let base = std::env::temp_dir().join(format!("undaload-restos-hfs-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        {
            let disco = crate::manager::pruebas::Disco::montar(&base);
            let (original, resto) = (disco.0.join("o"), disco.0.join("r"));
            std::fs::write(&original, vec![7; 4_000_000]).expect("original");
            let borde = [(0, 100), (3_999_000, 1_000)];
            let error = dejar(&original, &resto, &borde).expect_err("no cabe con huecos");
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
            assert!(!resto.exists() && original.exists());
            // Sin nada que compartir al final no hacen falta huecos: ahí sí se puede.
            dejar(&original, &resto, &[(0, 100)]).expect("solo el principio");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}

//! Un archivo que solo hace falta un rato, para dárselo a macOS cuando no debe quedar guardado. Se borra al soltarlo y, si
//! la app se cierra antes de golpe, al abrirla otra vez.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::escaneo_local::{CarpetaTemporal, TEMPORAL_DE_RATO, TEMPORAL_TARJETA};

/// Uno de ellos, en una carpeta que solo lee la persona.
#[derive(Debug)]
pub struct DeRato {
    _carpeta: CarpetaTemporal,
    ruta: PathBuf,
}

impl DeRato {
    /// # Errors
    /// Si no se puede escribir.
    pub fn con(nombre: &str, bytes: &[u8]) -> Result<Self> {
        let carpeta = CarpetaTemporal::crear(TEMPORAL_DE_RATO)?;
        let ruta = carpeta.ruta().join(nombre);
        std::fs::write(&ruta, bytes)?;
        Ok(Self {
            _carpeta: carpeta,
            ruta,
        })
    }

    /// Dónde está, mientras no se suelte.
    #[must_use]
    pub fn ruta(&self) -> &Path {
        &self.ruta
    }
}

/// Una carpeta para lo que puede estar abierto días: lo sacado de un comprimido, lo que suena de un documento o lo que ve una
/// tele. macOS borra de la temporal lo que lleva tres días sin usarse, aunque siga abierto; de esta, no.
#[derive(Debug)]
pub struct Aparte(CarpetaTemporal);

impl Aparte {
    /// # Errors
    /// Si no se puede crear.
    pub fn nueva() -> Result<Self> {
        CarpetaTemporal::crear_en(&donde_dura(), TEMPORAL_DE_RATO).map(Self)
    }

    /// Dónde está, mientras no se suelte.
    #[must_use]
    pub fn ruta(&self) -> &Path {
        self.0.ruta()
    }
}

/// Donde macOS no borra lo que lleva días sin usarse. Lo de la app que quede ahí lo quita ella al abrirse.
#[must_use]
pub fn donde_dura() -> PathBuf {
    cache_del_mac().unwrap_or_else(std::env::temp_dir)
}

/// Donde macOS deja lo que prepara para la tarjeta gráfica un proceso encerrado, que en ningún otro sitio puede escribir. Sin
/// ella lo prepara otra vez en cada salto de un vídeo, y tarda más de un segundo.
///
/// Es de un solo proceso y nace vacía: lo que deje un vídeo no lo lee ni la app ni el siguiente.
#[derive(Debug)]
pub struct DeLaTarjeta(CarpetaTemporal);

/// Lo que puede medir un archivo suyo, y lo que pueden pesar todos. Lo de un vídeo no llega a un mega.
const TOPE_DE_UNO: u64 = 32 << 20;
pub const TOPE_DE_TODOS: u64 = 256 << 20;

impl DeLaTarjeta {
    /// # Errors
    /// Si macOS no dice dónde va o no se puede crear.
    pub fn nueva() -> Result<Self> {
        let donde = cache_del_mac().ok_or("macOS no dice dónde guarda lo de la tarjeta")?;
        CarpetaTemporal::crear_en(&donde, TEMPORAL_TARJETA).map(Self)
    }

    /// Dónde está, mientras no se suelte.
    #[must_use]
    pub fn ruta(&self) -> &Path {
        self.0.ruta()
    }

    /// Lo que pesa lo que hay dentro, sin seguir ningún enlace. Con miles de archivos no se cuenta más: es demasiado.
    #[must_use]
    pub fn pesa(&self) -> u64 {
        const MUCHOS: usize = 5_000;
        let (mut pesa, mut cuantos, mut quedan) = (0_u64, 0, vec![self.ruta().to_owned()]);
        while let Some(una) = quedan.pop() {
            for e in std::fs::read_dir(una).into_iter().flatten().flatten() {
                cuantos += 1;
                if cuantos > MUCHOS {
                    return u64::MAX;
                }
                // De un enlace, lo que mide él.
                match e.metadata() {
                    Ok(m) if m.is_dir() => quedan.push(e.path()),
                    Ok(m) => pesa = pesa.saturating_add(m.len()),
                    Err(_) => {}
                }
            }
        }
        pesa
    }

    /// Lo que hay que darle a [`usar_la_de`].
    #[must_use]
    pub fn nombre(&self) -> &OsStr {
        self.ruta().file_name().unwrap_or_default()
    }
}

/// Desde aquí, lo que macOS guarde para este proceso va en la carpeta de ese nombre y no en la de todos. Se llama antes de
/// usar la tarjeta gráfica. Dice si se ha podido.
///
/// A partir de aquí, ningún archivo que escriba puede pasar de [`TOPE_DE_UNO`], y eso ya no lo puede cambiar.
///
/// Hay una variable de entorno para lo mismo, pero macOS no le hace caso en una app con la firma de las publicadas.
pub fn usar_la_de(nombre: &OsStr) -> bool {
    let Ok(nombre) = CString::new(nombre.as_bytes()) else {
        return false;
    };
    // SAFETY: el nombre acaba en cero. Se busca, y no se enlaza, por si un macOS no la trae: entonces es nulo.
    let sitio = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_set_user_dir_suffix".as_ptr()) };
    if sitio.is_null() {
        return false;
    }
    // SAFETY: es la función de libSystem con ese nombre, que recibe un texto acabado en cero, lo copia y dice si vale.
    let usar = unsafe {
        std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(*const libc::c_char) -> bool>(
            sitio,
        )
    };
    let tope = libc::rlimit {
        rlim_cur: TOPE_DE_UNO,
        rlim_max: TOPE_DE_UNO,
    };
    // SAFETY: el texto y el tope viven durante las llamadas. Sin atender la señal, escribir de más da un error y no lo cierra.
    unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
        libc::setrlimit(libc::RLIMIT_FSIZE, &raw const tope) == 0 && usar(nombre.as_ptr())
    }
}

/// La carpeta de cachés de la persona que da macOS, que no es la de su biblioteca.
pub(crate) fn cache_del_mac() -> Option<PathBuf> {
    let mut letras = [0_u8; libc::PATH_MAX as usize];
    // SAFETY: escribe como mucho lo que mide, con su cero al final, y dice cuánto ocupa.
    let mide = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            letras.as_mut_ptr().cast(),
            letras.len(),
        )
    };
    let suya = letras.get(..mide.checked_sub(1)?)?;
    (!suya.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(suya)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LA_PIDE: &str = "UNDALOAD_PIDE_LA_DE_LA_TARJETA";

    /// Solo hace algo cuando la lanza la de abajo.
    #[test]
    fn uno_que_la_pide() {
        if let Some(nombre) = std::env::var_os(LA_PIDE) {
            assert!(usar_la_de(&nombre));
            let suya = cache_del_mac().expect("la hay");
            let largo = |mide| {
                let uno = std::fs::File::create(suya.join("largo"));
                uno.and_then(|a| a.set_len(mide))
            };
            assert!(largo(TOPE_DE_UNO).is_ok() && largo(TOPE_DE_UNO + 1).is_err());
            println!("\nla suya: {}", suya.display());
        }
    }

    #[test]
    fn la_de_la_tarjeta_nace_vacia_es_de_uno_y_se_va() {
        let [una, otra] = [(); 2].map(|()| DeLaTarjeta::nueva().expect("se crea"));
        assert_ne!(una.nombre(), otra.nombre());
        assert_eq!(una.ruta().read_dir().expect("se lee").count(), 0);
        // Es donde macOS le guarda lo suyo a un proceso que la pide. Vale para todo el proceso: se mira en otro.
        let suya = std::process::Command::new(std::env::current_exe().expect("este"))
            .args(["--exact", "de_rato::tests::uno_que_la_pide", "--nocapture"])
            .env(LA_PIDE, una.nombre())
            .output()
            .expect("arranca");
        let dicho = String::from_utf8_lossy(&suya.stdout).into_owned();
        let suya = dicho.lines().find_map(|l| l.split_once("la suya: "));
        let suya = PathBuf::from(suya.expect("lo dice").1);
        assert_eq!(
            suya.canonicalize().expect("está"),
            una.ruta().canonicalize().expect("está")
        );
        let ruta = una.ruta().to_owned();
        std::fs::write(ruta.join("a"), "a").expect("escribe");
        drop(una);
        assert!(!ruta.exists() && otra.ruta().exists());
    }

    /// macOS vacía la temporal de lo que lleva tres días sin usarse: lo que puede durar más no va en ella.
    #[test]
    fn lo_que_dura_dias_no_va_en_la_temporal() {
        let aparte = Aparte::nueva().expect("se crea");
        let ruta = aparte.ruta().to_owned();
        let donde = ruta
            .parent()
            .expect("carpeta")
            .canonicalize()
            .expect("está");
        let temporal = std::env::temp_dir().canonicalize().expect("está");
        assert!(!donde.starts_with(&temporal) && !temporal.starts_with(&donde));
        assert_eq!(donde.file_name(), Some(OsStr::new("C")), "{donde:?}");
        std::fs::write(ruta.join("a"), "a").expect("escribe");
        drop(aparte);
        assert!(!ruta.exists());
    }

    #[test]
    fn dura_lo_que_se_tiene() {
        let uno = DeRato::con("a.jpg", b"hola").expect("se escribe");
        let ruta = uno.ruta().to_owned();
        assert_eq!(std::fs::read(&ruta).expect("está"), b"hola");
        drop(uno);
        assert!(!ruta.exists() && !ruta.parent().expect("carpeta").exists());
    }

    /// Con la caja puesta: ni en otro sitio, ni saliendo de ella por un enlace, ni llevándose nada de fuera.
    #[test]
    fn de_la_carpeta_de_la_tarjeta_no_se_sale() {
        use undaload_sistema::caja::Caja;
        let tarjeta = DeLaTarjeta::nueva().expect("se crea");
        let suya = tarjeta.ruta();
        let fuera = std::env::temp_dir().join(format!("undaload-fuera-{}", std::process::id()));
        std::fs::create_dir_all(&fuera).expect("carpeta");
        let intacto = fuera.join("intacto");
        std::fs::write(&intacto, "de la persona").expect("escribe");
        let hace = |programa: &str, a: &[&Path]| {
            let caja = Caja {
                programa: Path::new(programa),
                lee: Some(&fuera),
                escribe: Some(suya),
                puerto: None,
            };
            let salida = caja.orden().expect("orden").args(a).output();
            salida.expect("arranca").status.success()
        };
        assert!(hace("/usr/bin/touch", &[&suya.join("bien")]));
        assert!(!hace("/usr/bin/touch", &[&fuera.join("mal")]));
        // Un enlace de los que apuntan se puede hacer, y no lleva a ningún sitio.
        let enlace = suya.join("enlace");
        assert!(hace("/bin/ln", &[Path::new("-s"), &fuera, &enlace]));
        assert!(!hace("/usr/bin/touch", &[&enlace.join("mal")]));
        assert!(!hace(
            "/bin/cp",
            &[&suya.join("bien"), &enlace.join("intacto")]
        ));
        // Uno de los otros sería el mismo archivo con dos nombres: ni hacerlo.
        assert!(!hace("/bin/ln", &[&intacto, &suya.join("duro")]));
        assert!(!hace("/bin/mv", &[&intacto, &suya.join("robado")]));

        // Ni cambiando la carpeta entera por un enlace, y al borrarla se borra él.
        let otra = DeLaTarjeta::nueva().expect("se crea");
        let caja = Caja {
            programa: Path::new("/bin/rmdir"),
            lee: None,
            escribe: Some(otra.ruta()),
            puerto: None,
        };
        let quitada = caja.orden().expect("orden").arg(otra.ruta()).status();
        if quitada.expect("arranca").success() {
            std::os::unix::fs::symlink(&fuera, otra.ruta()).expect("enlace");
        }
        let suelta = otra.ruta().to_owned();
        drop(otra);
        assert!(suelta.symlink_metadata().is_err());

        let ruta = suya.to_owned();
        drop(tarjeta);
        assert!(!ruta.exists());
        let queda: Vec<_> = std::fs::read_dir(&fuera)
            .expect("sigue")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(queda, ["intacto"], "al borrarla no se sigue el enlace");
        assert_eq!(std::fs::read(&intacto).expect("sigue"), b"de la persona");
        std::fs::remove_dir_all(&fuera).expect("limpia");
    }

    #[test]
    fn se_sabe_lo_que_pesa_sin_seguir_enlaces() {
        let tarjeta = DeLaTarjeta::nueva().expect("se crea");
        std::fs::create_dir(tarjeta.ruta().join("a")).expect("carpeta");
        std::fs::write(tarjeta.ruta().join("a/b"), [0; 1_000]).expect("escribe");
        std::os::unix::fs::symlink("/System/Library", tarjeta.ruta().join("s")).expect("enlace");
        assert!((1_000..2_000).contains(&tarjeta.pesa()));
    }
}

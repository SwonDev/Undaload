//! Un archivo tal como era en un momento. Las firmas, las reglas y la huella miran esto y no la ruta: entre
//! que una lo lee y otra lo vuelve a leer pueden haber puesto otro en su sitio, y lo que se dijo del primero
//! acabaría valiendo para el segundo.

use std::fs::{File, Metadata, Permissions};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::escaneo_local::{
    CarpetaTemporal, PRINCIPIO_YARA, TEMPORAL_COPIA, le_basta_el_principio,
};
use crate::hash;

/// Lo que cambia en un archivo cuando se toca o se pone otro en su sitio. La fecha de cambio la pone el
/// sistema: la de escritura se puede dejar como estaba. En exFAT no la hay, y no se nota lo que se escriba
/// encima.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identidad {
    disco: u64,
    nodo: u64,
    bytes: u64,
    escrito: (i64, i64),
    cambiado: (i64, i64),
}

impl Identidad {
    fn de(m: &Metadata) -> Self {
        Self {
            disco: m.dev(),
            nodo: m.ino(),
            bytes: m.len(),
            escrito: (m.mtime(), m.mtime_nsec()),
            cambiado: (m.ctime(), m.ctime_nsec()),
        }
    }
}

/// Un archivo tal como era al [`tomar`](Self::tomar)la.
#[derive(Debug)]
pub(crate) struct Instantanea {
    original: PathBuf,
    era: Identidad,
    marca: String,
    ruta: PathBuf,
    sha256: String,
    /// La huella de lo único que se mira de un vídeo enorme, si se mira el original.
    principio: Option<String>,
    /// Dónde está el clon. Nada si su disco no sabe clonar: entonces se mira el original.
    clon: Option<Clon>,
}

/// Dónde está un clon. Se borra con él.
#[derive(Debug)]
enum Clon {
    /// En una carpeta para él solo.
    Aparte(CarpetaTemporal),
    /// Con los demás de su carpeta.
    Junto(PathBuf),
}

impl Drop for Clon {
    fn drop(&mut self) {
        if let Self::Junto(copia) = self {
            let _ = std::fs::remove_file(copia);
        }
    }
}

impl Instantanea {
    /// Un clon no ocupa ni tarda. Sin él se mira el original y se comprueba después que no ha cambiado:
    /// copiarlo aparte pediría otro tanto de disco.
    ///
    /// # Errors
    /// Si no es un archivo o no se puede leer.
    pub(crate) fn tomar(archivo: &Path) -> Result<Self> {
        Self::tomar_en(archivo, &std::env::temp_dir())
    }

    /// Lo mismo, con el clon en `donde`, que es para los que se miran juntos y estaban en la misma carpeta: con miles, una
    /// carpeta por cada uno cuesta más que mirarlos. Los trozos de un comprimido van aparte, porque quien abre uno lee
    /// los que tenga al lado.
    ///
    /// # Errors
    /// Como [`Self::tomar`].
    pub(crate) fn tomar_en(archivo: &Path, donde: &Path) -> Result<Self> {
        if !crate::trozos::puede_ser_trozo(archivo) {
            let abierto = crate::dentro::abrir_suelto(archivo)?;
            let m = abierto.metadata()?;
            let copia = donde.join(archivo.file_name().ok_or("no tiene nombre")?);
            // Si ya hay uno que se llama igual, o su disco no sabe clonar, sigue por el camino de siempre.
            if m.is_file() && crate::dentro::clonar(&abierto, &copia).is_ok() {
                let clon = Clon::Junto(copia.clone());
                std::fs::set_permissions(&copia, Permissions::from_mode(0o400))?;
                return Ok(Self {
                    original: archivo.to_owned(),
                    era: Identidad::de(&m),
                    marca: marca_de(&m),
                    sha256: hash::sha256_archivo(&copia)?,
                    principio: None,
                    ruta: copia,
                    clon: Some(clon),
                });
            }
        }
        Self::tomar_con(archivo, donde, crate::dentro::clonar)
    }

    /// Ya no hace falta leerlo más: su clon se borra sin esperar a los que iban con él.
    pub(crate) fn soltar(&self) {
        match &self.clon {
            Some(Clon::Junto(copia)) => {
                let _ = std::fs::remove_file(copia);
            }
            Some(Clon::Aparte(carpeta)) => {
                let _ = std::fs::remove_dir_all(carpeta.ruta());
            }
            None => {}
        }
    }

    fn tomar_con(
        archivo: &Path,
        donde: &Path,
        clonar: fn(&File, &Path) -> std::io::Result<()>,
    ) -> Result<Self> {
        let abierto = crate::dentro::abrir_suelto(archivo)?;
        let m = abierto.metadata()?;
        if !m.is_file() {
            return Err("no es un archivo".into());
        }
        // Con su nombre: por él se sabe de qué clase es.
        let aparte = CarpetaTemporal::crear_en(donde, TEMPORAL_COPIA)?;
        let copia = aparte
            .ruta()
            .join(archivo.file_name().ok_or("no tiene nombre")?);
        let (ruta, clon) = if clonar(&abierto, &copia).is_ok() {
            std::fs::set_permissions(&copia, Permissions::from_mode(0o400))?;
            (copia, Some(Clon::Aparte(aparte)))
        } else {
            (archivo.to_owned(), None)
        };
        let (principio, sha256) = if clon.is_none() && le_basta_el_principio(archivo) {
            let (principio, entero) = hash::del_principio_y_entero(&ruta, PRINCIPIO_YARA)?;
            (Some(principio), entero)
        } else {
            (None, hash::sha256_archivo(&ruta)?)
        };
        Ok(Self {
            original: archivo.to_owned(),
            era: Identidad::de(&m),
            marca: marca_de(&m),
            sha256,
            principio,
            ruta,
            clon,
        })
    }

    /// Como [`Self::tomar`] en un disco que no sabe clonar.
    #[cfg(test)]
    pub(crate) fn sin_clonar(archivo: &Path) -> Result<Self> {
        Self::tomar_con(archivo, &std::env::temp_dir(), |_, _| {
            Err(std::io::Error::from_raw_os_error(libc::ENOTSUP))
        })
    }

    /// Lo que pasa en un disco sin fecha de cambio: lo que se escribe encima no se nota en la ficha.
    #[cfg(test)]
    pub(crate) fn como_en_exfat(&mut self) {
        self.era = Identidad::de(&self.original.metadata().expect("ficha"));
    }

    /// Lo que hay que leer para saber cómo es.
    pub(crate) fn ruta(&self) -> &Path {
        &self.ruta
    }

    /// Dónde está el de verdad.
    pub(crate) fn original(&self) -> &Path {
        &self.original
    }

    pub(crate) fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Cómo era: ver [`marca`].
    pub(crate) fn marca(&self) -> &str {
        &self.marca
    }

    /// ¿Es lo que hay ahora en su sitio lo mismo que se ha mirado?
    pub(crate) fn sigue(&self) -> bool {
        // Con un clon, un cambio puede ser solo de su ficha, como cuando lo toca Finder: lo dice la huella.
        if self.clon.is_some() {
            return self.sin_tocar() || self.se_lee_igual();
        }
        // Volver a leer entero un vídeo enorme tarda minutos, y solo se ha mirado su principio.
        self.sin_tocar()
            && match &self.principio {
                Some(era) => {
                    hash::del_principio(&self.original, PRINCIPIO_YARA).is_ok_and(|h| h == *era)
                }
                None => self.se_lee_igual(),
            }
    }

    fn sin_tocar(&self) -> bool {
        crate::dentro::abrir_suelto(&self.original)
            .and_then(|f| Ok(f.metadata()?))
            .is_ok_and(|m| Identidad::de(&m) == self.era)
    }

    fn se_lee_igual(&self) -> bool {
        hash::sha256_archivo(&self.original).is_ok_and(|h| h == self.sha256)
    }
}

/// Los trozos de un comprimido, tal como eran, en la misma carpeta y con sus nombres: quien lo abre busca cada
/// uno al lado del anterior.
#[derive(Debug)]
pub(crate) struct Juntas<'a> {
    fotos: Vec<&'a Instantanea>,
    /// Por dónde se empieza a abrir.
    ruta: PathBuf,
    /// Donde están puestos. Nada si se miran los originales.
    _aparte: Option<CarpetaTemporal>,
    huella: String,
}

impl<'a> Juntas<'a> {
    /// `fotos` son las de todos los trozos que hay, por orden, y `primero` por el que se empieza.
    ///
    /// # Errors
    /// Si no se pueden juntar.
    pub(crate) fn nueva(fotos: Vec<&'a Instantanea>, primero: &Path) -> Result<Self> {
        let nombre = primero.file_name().ok_or("no tiene nombre")?;
        let (ruta, aparte) = if fotos.iter().all(|f| f.clon.is_some()) {
            let aparte = CarpetaTemporal::crear(TEMPORAL_COPIA)?;
            for f in &fotos {
                let suyo = f.ruta.file_name().ok_or("no tiene nombre")?;
                std::fs::hard_link(&f.ruta, aparte.ruta().join(suyo))?;
            }
            (aparte.ruta().join(nombre), Some(aparte))
        } else {
            (primero.to_owned(), None)
        };
        // Lo que se diga es de todos juntos: con otro segundo trozo, el primero ya no es lo que era.
        let mut huellas = String::from("trozos\n");
        for f in &fotos {
            huellas.push_str(&f.sha256);
            huellas.push('\n');
        }
        Ok(Self {
            huella: hash::sha256_bytes(huellas.as_bytes()),
            ruta,
            _aparte: aparte,
            fotos,
        })
    }

    /// ¿Siguen siendo todos lo que se ha mirado?
    pub(crate) fn siguen(&self) -> bool {
        self.fotos.iter().all(|f| f.sigue())
    }

    pub(crate) fn ruta(&self) -> &Path {
        &self.ruta
    }

    pub(crate) fn huella(&self) -> &str {
        &self.huella
    }
}

/// Cómo es un archivo ahora, para reconocerlo otro día: lo que ocupa y cuándo se escribió. Nada si no se
/// puede saber.
pub(crate) fn marca(archivo: &Path) -> Option<String> {
    Some(marca_de(&std::fs::symlink_metadata(archivo).ok()?))
}

fn marca_de(m: &Metadata) -> String {
    format!("{}:{}.{}", m.len(), m.mtime(), m.mtime_nsec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con miles de archivos, ni una carpeta por cada uno ni todos los clones hasta el final.
    #[test]
    fn los_que_se_miran_juntos_comparten_carpeta_y_se_van_segun_acaban() {
        let b = std::env::temp_dir().join(format!("undaload-juntos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        let (suya, paso) = (b.join("Carrete"), b.join("paso"));
        std::fs::create_dir_all(suya.join("dentro")).unwrap();
        std::fs::create_dir_all(&paso).unwrap();
        let tomar = |nombre: &str| {
            std::fs::write(suya.join(nombre), nombre).unwrap();
            Instantanea::tomar_en(&suya.join(nombre), &paso).unwrap()
        };
        let hay = || -> (usize, usize) {
            let (carpetas, archivos): (Vec<_>, Vec<_>) = std::fs::read_dir(&paso)
                .unwrap()
                .flatten()
                .partition(|e| e.path().is_dir());
            (carpetas.len(), archivos.len())
        };
        let (una, dos) = (tomar("1.jpg"), tomar("2.jpg"));
        assert_eq!(hay(), (0, 2));
        // Los que podrían leerse unos a otros, o se llaman igual, siguen aparte.
        let (trozo, tocaya) = (tomar("cine.part1.rar"), tomar("dentro/1.jpg"));
        assert_eq!(hay(), (2, 2));
        assert_eq!(std::fs::read_to_string(una.ruta()).unwrap(), "1.jpg");
        assert_eq!(
            std::fs::read_to_string(tocaya.ruta()).unwrap(),
            "dentro/1.jpg"
        );
        una.soltar();
        assert_eq!(hay(), (2, 1), "sin esperar a los demás");
        assert!(una.sigue(), "lo que se dijo de él sigue valiendo");
        trozo.soltar();
        drop((una, dos, trozo, tocaya));
        assert_eq!(hay(), (0, 0));
        assert!(suya.join("1.jpg").exists(), "los de la persona no se tocan");
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn se_nota_que_hay_otro_en_su_sitio() {
        let b = std::env::temp_dir().join(format!("undaload-instantanea-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        let archivo = b.join("notas.txt");
        let fecha =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let poner = |donde: &Path, que: &str| {
            std::fs::write(donde, que).unwrap();
            File::options()
                .write(true)
                .open(donde)
                .unwrap()
                .set_modified(fecha)
                .unwrap();
        };
        type Tomar = fn(&Path) -> Result<Instantanea>;
        for tomar in [Instantanea::tomar as Tomar, Instantanea::sin_clonar] {
            poner(&archivo, "uno");
            let foto = tomar(&archivo).unwrap();
            assert!(foto.sigue());

            // Mismo tamaño y misma fecha, escrito encima y con otro archivo.
            poner(&archivo, "dos");
            assert_eq!(marca(&archivo).as_deref(), Some(foto.marca()));
            assert!(!foto.sigue());
            poner(&archivo, "uno");
            let foto = tomar(&archivo).unwrap();
            poner(&b.join("otro"), "dos");
            std::fs::rename(b.join("otro"), &archivo).unwrap();
            assert!(!foto.sigue());
            std::fs::remove_file(&archivo).unwrap();
            assert!(!foto.sigue());
        }

        // De un vídeo enorme sin clonar vuelve a leerse lo que se miró, y en exFAT es lo único que lo delata.
        let video = b.join("peli.mkv");
        poner(&video, "uno");
        let largo = |que: &str| {
            use std::os::unix::fs::FileExt as _;
            let f = File::options().write(true).open(&video).unwrap();
            f.write_all_at(que.as_bytes(), 0).unwrap();
            f.set_len((2 << 30) + 1).unwrap();
            f.set_modified(fecha).unwrap();
        };
        largo("uno");
        let mut foto = Instantanea::sin_clonar(&video).unwrap();
        assert!(foto.principio.is_some() && foto.sigue());
        largo("dos");
        foto.como_en_exfat();
        assert!(!foto.sigue());

        // Un clon guarda lo que había, y que cambie la ficha del original no quiere decir nada.
        poner(&archivo, "uno");
        let foto = Instantanea::tomar(&archivo).unwrap();
        std::fs::set_permissions(&archivo, Permissions::from_mode(0o600)).unwrap();
        assert!(foto.sigue());
        poner(&archivo, "dos");
        assert_eq!(std::fs::read_to_string(foto.ruta()).unwrap(), "uno");
        assert_eq!(foto.sha256(), crate::hash::sha256_bytes(b"uno"));
        assert_eq!(foto.ruta().file_name(), archivo.file_name());
        let _ = std::fs::remove_dir_all(b);
    }
}

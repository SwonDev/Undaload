//! La cuenta propia de la persona en una web. Solo se usa si esa web la pide para ese vídeo: antes se prueba
//! siempre sin ella. La sesión llega de fuera, vive en la memoria y pasa a `yt-dlp` en un archivo que solo ven
//! él y la persona, y que se borra en cuanto acaba.

use std::io::{Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::sync::atomic::AtomicU64;

use undaload_cuenta::Sesion;

use super::*;

/// Lo que se dice si la web pide una cuenta y no hay ninguna.
pub(super) const PIDE_CUENTA: &str = "Esa página pide entrar con una cuenta";
/// Lo que decía la versión que no las usaba: puede quedar en una descarga guardada.
const PEDIA_CUENTA: &str = "Requiere iniciar sesión en la página";
/// Lo que se dice de lo que solo ve quien paga o quien está invitado.
pub(super) const DE_SOCIOS: &str = "Es solo para los miembros de ese canal o esa página";
pub(super) const PRIVADO: &str = "Es un vídeo privado: solo lo ve quien tiene permiso de su autor";
/// Lo que se dice si tampoco se puede con la cuenta.
const NO_LLEGA: &str = "Tu cuenta de esa página no da acceso a este vídeo, o su sesión ha caducado";

/// Lo más que se lee del archivo que devuelve `yt-dlp`.
const MAX_ARCHIVO: u64 = 1024 * 1024;

/// ¿Se arregla entrando con una cuenta que pueda verlo?
#[must_use]
pub fn pide_cuenta(fallo: &str) -> bool {
    [PIDE_CUENTA, PEDIA_CUENTA, DE_SOCIOS, PRIVADO, NO_LLEGA]
        .iter()
        .any(|f| fallo.starts_with(f))
}

impl Cuentas {
    /// Corta lo que esté usando las sesiones de `sitio`, o todas, y borra sus archivos.
    fn cortar(&self, sitio: Option<&str>) {
        let suyas = self
            .en_uso
            .iter()
            .filter(|u| sitio.is_none_or(|s| u.sitio == s));
        for uso in suyas {
            let _ = std::fs::remove_dir_all(&uso.carpeta);
            if let Some(grupo) = uso.grupo {
                // Con `INT` no basta: quien arranca en segundo plano desde una terminal lo hereda ignorado.
                senal(grupo, "-TERM");
            }
        }
    }
}

type AlRenovar = Arc<dyn Fn(Sesion) + Send + Sync>;

/// Una orden que está usando una sesión.
struct Uso {
    numero: u64,
    sitio: String,
    carpeta: PathBuf,
    /// Su grupo de procesos, en cuanto arranca.
    grupo: Option<u32>,
}

/// Las sesiones que hay y si se pueden usar.
#[derive(Default)]
pub(super) struct Cuentas {
    sesiones: Vec<Sesion>,
    calladas: bool,
    /// Ya se sabe cuáles hay. Al abrir la app el Llavero tarda, y puede preguntar antes a la persona.
    pub(super) leidas: bool,
    en_uso: Vec<Uso>,
    al_renovar: Option<AlRenovar>,
}

/// Una sesión en uso. Al soltarla se borra su archivo y se aprende lo que la web haya cambiado.
pub(super) struct Prestada {
    interior: Arc<Interior>,
    sesion: Sesion,
    numero: u64,
    carpeta: PathBuf,
}

impl Prestada {
    pub(super) fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    pub(super) fn archivo(&self) -> PathBuf {
        self.carpeta.join("galletas.txt")
    }

    /// Apunta quién la usa, para poder cortarlo si la persona la quita. Si ya la ha quitado, se corta ahora.
    pub(super) fn la_usa(&self, proceso: &Proceso) {
        let mut cuentas = bloquear(&self.interior.cuentas);
        let sigue = !cuentas.calladas
            && cuentas
                .sesiones
                .iter()
                .any(|s| s.sitio == self.sesion.sitio);
        if let Some(uso) = cuentas.en_uso.iter_mut().find(|u| u.numero == self.numero) {
            uso.grupo = Some(proceso.grupo);
        }
        if !sigue {
            cuentas.cortar(Some(&self.sesion.sitio));
        }
    }
}

impl Drop for Prestada {
    fn drop(&mut self) {
        let mut texto = String::new();
        let leido = std::fs::File::open(self.archivo())
            .and_then(|a| std::io::Read::take(a, MAX_ARCHIVO).read_to_string(&mut texto));
        let _ = std::fs::remove_dir_all(&self.carpeta);
        bloquear(&self.interior.cuentas)
            .en_uso
            .retain(|u| u.numero != self.numero);
        if leido.is_err() {
            return;
        }
        let Some(nueva) = self.sesion.renovada(&texto).filter(|n| *n != self.sesion) else {
            return;
        };
        let avisar = {
            let mut cuentas = bloquear(&self.interior.cuentas);
            // Si mientras tanto se ha quitado o se ha vuelto a entrar, esta ya no cuenta.
            let Some(suya) = cuentas.sesiones.iter_mut().find(|s| **s == self.sesion) else {
                return;
            };
            suya.clone_from(&nueva);
            cuentas.al_renovar.clone()
        };
        if let Some(avisar) = avisar {
            avisar(nueva);
        }
    }
}

/// Donde se dejan los archivos mientras se usan: al lado de los datos de vídeo y no dentro, que ahí llegan
/// todos los programas.
pub(super) fn carpeta_de_cuentas(datos: &Path) -> PathBuf {
    let mut ruta = datos.as_os_str().to_owned();
    ruta.push("-cuentas");
    PathBuf::from(ruta)
}

impl Videos {
    /// Pone la sesión de una web, en lugar de la que hubiera.
    pub fn poner_cuenta(&self, sesion: Sesion) {
        let mut cuentas = bloquear(&self.interior.cuentas);
        cuentas.sesiones.retain(|s| s.sitio != sesion.sitio);
        cuentas.sesiones.push(sesion);
    }

    /// Olvida la sesión de una web, y la da por si hay que devolverla. Lo que la esté usando se corta.
    pub fn quitar_cuenta(&self, sitio: &str) -> Option<Sesion> {
        let mut cuentas = bloquear(&self.interior.cuentas);
        let suya = cuentas.sesiones.extract_if(.., |s| s.sitio == sitio).last();
        cuentas.cortar(Some(sitio));
        suya
    }

    /// Ya se han puesto todas las que había guardadas, o no hay ninguna: lo que esperaba por ellas empieza.
    pub fn cuentas_leidas(&self) {
        bloquear(&self.interior.cuentas).leidas = true;
        self.despachar();
    }

    /// ¿Hay sesión de esa web?
    #[must_use]
    pub fn tiene_cuenta(&self, sitio: &str) -> bool {
        bloquear(&self.interior.cuentas)
            .sesiones
            .iter()
            .any(|s| s.sitio == sitio)
    }

    /// Con `true` no se usa ninguna, aunque las haya, y se corta lo que las esté usando.
    pub fn callar_cuentas(&self, calladas: bool) {
        let mut cuentas = bloquear(&self.interior.cuentas);
        cuentas.calladas = calladas;
        if calladas {
            cuentas.cortar(None);
        }
    }

    /// ¿Hay una con la que probar esa dirección?
    #[must_use]
    pub fn hay_cuenta_para(&self, url: &str) -> bool {
        let cuentas = bloquear(&self.interior.cuentas);
        !cuentas.calladas && cuentas.sesiones.iter().any(|s| s.vale_para(url))
    }

    /// Recibe las sesiones que las webs van renovando, para guardarlas.
    pub fn al_renovar_cuenta(&self, avisar: impl Fn(Sesion) + Send + Sync + 'static) {
        bloquear(&self.interior.cuentas).al_renovar = Some(Arc::new(avisar));
    }

    /// Deja en el disco la sesión que vale para esa dirección, para un solo uso. Sin ella, o si lo que ha
    /// pasado no lo arregla una cuenta, devuelve el mismo `fallo`.
    pub(super) fn prestar_por(
        &self,
        fallo: Fallo,
        url: &str,
    ) -> std::result::Result<Prestada, Fallo> {
        static NUMERO: AtomicU64 = AtomicU64::new(0);
        let sesion = {
            let cuentas = bloquear(&self.interior.cuentas);
            cuentas
                .sesiones
                .iter()
                .find(|s| {
                    let callada = self.por_tor || cuentas.calladas;
                    fallo.pide_cuenta() && !callada && s.vale_para(url)
                })
                .cloned()
        };
        let sesion = sesion.ok_or(fallo)?;
        let numero = NUMERO.fetch_add(1, Ordering::Relaxed);
        let prestada = Prestada {
            interior: self.interior.clone(),
            numero,
            carpeta: carpeta_de_cuentas(&self.interior.datos).join(numero.to_string()),
            sesion,
        };
        bloquear(&self.interior.cuentas).en_uso.push(Uso {
            numero,
            sitio: prestada.sesion.sitio.clone(),
            carpeta: prestada.carpeta.clone(),
            grupo: None,
        });
        let escrito = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&prestada.carpeta)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(prestada.archivo())
            })
            .and_then(|mut a| a.write_all(prestada.sesion.a_netscape().as_bytes()));
        match escrito {
            Ok(()) => Ok(prestada),
            Err(e) => Err(Fallo::definitivo(format!(
                "No se pudo usar tu cuenta: {}",
                crate::fallos::causa(&e)
            ))),
        }
    }
}

impl Fallo {
    /// El de una web que quiere una cuenta.
    pub(super) fn de_cuenta() -> Self {
        Self {
            suyo: true,
            ..Self::definitivo(PIDE_CUENTA)
        }
    }

    /// ¿Se arregla entrando con una cuenta?
    pub(super) fn pide_cuenta(&self) -> bool {
        self.suyo && pide_cuenta(&self.texto)
    }

    /// Lo mismo, si ha pasado usando la cuenta.
    pub(super) fn con_cuenta(self) -> Self {
        if self.pide_cuenta() {
            Self {
                texto: NO_LLEGA.to_owned(),
                ..self
            }
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_cuando_lo_arregla_una_cuenta() {
        for (dicho, si) in [
            (
                "ERROR: [vimeo] 1: Private video. Sign in if you've been granted access",
                true,
            ),
            (
                "ERROR: [x] 1: This video is only available for registered users. Use --cookies",
                true,
            ),
            (
                "ERROR: [youtube] a: Join this channel to get access to members-only content",
                true,
            ),
            // Con una cuenta no se saltan ni los robots, ni el país, ni la protección.
            (
                "ERROR: [youtube] a: Sign in to confirm you’re not a bot. Use --cookies",
                false,
            ),
            ("ERROR: [x] 1: This video is DRM protected; log in", false),
            (
                "ERROR: [x] 1: This video is not available in your country, log in",
                false,
            ),
            ("ERROR: [x] 1: Video unavailable", false),
        ] {
            let fallo = explicar(dicho);
            assert_eq!(fallo.pide_cuenta(), si, "{dicho}: {}", fallo.texto);
            assert_eq!(fallo.con_cuenta().texto == NO_LLEGA, si, "{dicho}");
        }
        assert!(pide_cuenta(
            "Requiere iniciar sesión en la página, y Undaload no usa cuentas"
        ));
    }
}

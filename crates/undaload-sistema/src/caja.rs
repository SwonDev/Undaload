//! La caja de arena en la que se abre lo que viene de Internet: el decodificador del reproductor, el
//! conversor para la tele, el antivirus, los descompresores, el extractor de vídeos, aMule y los
//! motores de los modelos. Un archivo preparado para romperlos se queda dentro, sin los archivos de la
//! persona, sin más red que la que necesita y sin poder lanzar nada ni pedirle al sistema que lo haga.

use std::ffi::OsString;
use std::io::{Error, Result};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Qué se le deja hacer a un programa. Lo demás, no.
#[derive(Clone, Copy, Debug)]
pub struct Caja<'a> {
    /// El programa; no puede lanzar otros.
    pub programa: &'a Path,
    /// Carpeta de la persona que puede leer, además del propio programa y las letras.
    pub lee: Option<&'a Path>,
    /// Carpeta en la que puede escribir.
    pub escribe: Option<&'a Path>,
    /// Único puerto al que puede conectarse, en este Mac.
    pub puerto: Option<u16>,
}

/// Lo que necesitan algunos programas además de lo que dice su [`Caja`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Permisos<'a> {
    /// Carpetas o archivos que puede leer.
    pub lee: &'a [&'a Path],
    /// Carpetas en las que puede escribir.
    pub escribe: &'a [&'a Path],
    /// Programas que puede lanzar, encerrados con él.
    pub lanza: &'a [&'a Path],
    /// Habla con Internet: solo para el que comparte por su cuenta. A este Mac no llega con esto, ni a los enchufes de otros
    /// programas: quien atiende ahí se fía de quien le habla desde aquí.
    pub internet: bool,
    /// Los puertos de este Mac a los que se conecta, además del de su [`Caja`].
    pub de_este_mac: &'a [u16],
    /// Carpeta con los enchufes a los que llama.
    pub enchufes_en: Option<&'a Path>,
    /// Único puerto en el que atiende, solo para este Mac.
    pub atiende: Option<u16>,
    /// Atiende en el puerto que le dé macOS, solo para este Mac: para el que lo elige él y dice cuál ha sido.
    pub atiende_donde_le_den: bool,
    /// Único archivo de enchufe (*socket*) en el que atiende y al que llama. Su carpeta tiene que existir.
    pub enchufe: Option<&'a Path>,
    /// Variables de entorno.
    pub entorno: &'a [(&'a str, &'a Path)],
    /// Pinta páginas con el WebKit de macOS, que no arranca sin preguntar por el servicio de descargas del sistema.
    /// La red sigue cerrada para él: quien lo use tiene que cerrarla también en la página.
    pub web: bool,
    /// Carpetas temporales que puede leer aunque aún no estén: cómo empieza su nombre, como expresión regular.
    pub de_paso: Option<&'a str>,
    /// Sin prisa: cede el procesador y el disco a lo que esté usando la persona.
    pub de_fondo: bool,
    /// Maneja las ventanas de otras apps, con el permiso que la persona le ha dado a Undaload para eso. Solo `cua-driver`.
    pub maneja_apps: bool,
}

const ENV: &str = "/usr/bin/env";

/// Hasta dónde llega un programa encerrado con lo que la persona le ha permitido a Undaload.
///
/// macOS mira los permisos de quien lanza, y lo encerrado es hijo de la app: sin estas reglas, un archivo preparado para romper a uno
/// de estos programas manejaría las demás apps, vería la pantalla u oiría el teclado con los permisos de ella. Lo comprueba en cada caja
/// un programa que lo intenta todo (`undaload_encierro::intenta`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alcance {
    /// A nada. La tarjeta gráfica, el vídeo por hardware y el sonido no lo necesitan.
    Nada,
    /// Oye y traduce con lo que trae macOS. El sonido se lo da la app: el micrófono, no.
    Oye,
    /// Abre una ventana suya. Por ahí ve cuántas hay y dónde; si además es hijo de la app, también cómo se llaman las de otros.
    SuVentana,
    /// Lo mismo, y juega con un mando.
    Juego,
    /// Maneja las de otras apps, que es para lo que la persona le ha dado el permiso a Undaload.
    OtrasApps,
}

impl Alcance {
    /// Lo que se le cierra, para `sandbox-exec`.
    #[must_use]
    pub fn reglas(self) -> String {
        // Cómo empiezan los nombres de los servicios de macOS, detrás de `com.apple.`: lo de la persona.
        const SUYO: &str = "AddressBook|contacts|calaccessd|calendar|CalendarAgent|remindd|photo|imagent|imdpersistence|\
             identityservicesd|email|mail|notes|Safari|locationd|bluetooth|server\\.bluetooth|homed|usernot|notificationcenter|\
             siri|assistant|shortcuts|metadata|spotlight|corespotlight|screensharing";
        // La pantalla, el teclado, las demás apps, el portapapeles y el Llavero.
        const DEL_MAC: &str = "dock|axserver|accessibility|universalaccess|hiservices|tsm|inputmethodkit|\
             controlcenter|iohideventsystem|replayd|replaykit|screencapture|tccd|coreservices\\.(appleevents|uauseractivity)|\
             pasteboard|pbs|SecurityServer|securityd|secd";
        let mut servicios = SUYO.to_owned();
        if self != Self::OtrasApps {
            servicios.push('|');
            servicios.push_str(DEL_MAC);
        }
        if self != Self::Oye {
            servicios.push_str("|speech");
        }
        if matches!(self, Self::Nada | Self::Oye) {
            // Sin `windowmanager` la ventana se crea y se pinta, pero macOS no la enseña.
            servicios.push_str("|windowserver|windowmanager");
        }
        let mut r = format!(
            "(deny mach-lookup (global-name-regex #\"^com\\.apple\\.({servicios})\"))\
             (deny device-microphone) (deny device-camera)"
        );
        if self != Self::OtrasApps {
            // Los puertos con los que se maneja otra app son nombres locales: cerrar solo `tccd` no lo impide.
            r.push_str(
                "(deny mach-lookup (local-name-regex #\".\"))\
                 (deny iokit-open (iokit-user-client-class \"IOHIDParamUserClient\" \"IOHIDEventServiceUserClient\"))",
            );
        }
        if !matches!(self, Self::OtrasApps | Self::Juego) {
            r.push_str(
                "(deny hid-control) (deny iokit-open (iokit-user-client-class \"IOHIDLibUserClient\"))",
            );
        }
        r
    }
}
/// Lo que se deja al que habla con Internet, detrás de `(allow network*)`. Por ese enchufe se preguntan los nombres.
pub(crate) const SOLO_FUERA: &str = "(deny network-outbound (remote ip \"localhost:*\") (remote unix-socket))\
     (allow network-outbound (remote unix-socket (path-literal \"/private/var/run/mDNSResponder\")))";

impl Caja<'_> {
    /// La orden que lo arranca, con el entorno limpio y a falta de sus argumentos.
    ///
    /// # Errors
    /// Si alguna de las rutas no existe.
    pub fn orden(&self) -> Result<Command> {
        let casa = std::env::var_os("HOME").ok_or_else(sin_casa)?;
        self.orden_en(Path::new(&casa), None)
    }

    /// Como [`Self::orden`], para el que abre una ventana suya.
    ///
    /// # Errors
    /// Si alguna de las rutas no existe.
    pub fn orden_con_ventana(&self) -> Result<Command> {
        let casa = std::env::var_os("HOME").ok_or_else(sin_casa)?;
        self.orden_hasta(Path::new(&casa), None, Alcance::SuVentana)
    }

    /// Como [`Self::orden`], para un programa que necesita algo más. A cambio, tampoco ve las carpetas
    /// temporales de otros.
    ///
    /// # Errors
    /// Si alguna de las rutas no existe.
    pub fn orden_con(&self, permisos: &Permisos) -> Result<Command> {
        let casa = std::env::var_os("HOME").ok_or_else(sin_casa)?;
        self.orden_en(Path::new(&casa), Some(permisos))
    }

    fn orden_en(&self, casa: &Path, permisos: Option<&Permisos>) -> Result<Command> {
        let maneja = permisos.is_some_and(|p| p.maneja_apps);
        let alcance = if maneja {
            Alcance::OtrasApps
        } else {
            Alcance::Nada
        };
        self.orden_hasta(casa, permisos, alcance)
    }

    fn orden_hasta(
        &self,
        casa: &Path,
        permisos: Option<&Permisos>,
        alcance: Alcance,
    ) -> Result<Command> {
        let casa = real(casa)?;
        let programa = real(self.programa)?;
        let suyos = permisos.copied().unwrap_or_default();
        let lanzar = if self.solo_lo_de_la_app(&casa, &programa, &suyos)? {
            crate::ajeno::por_su_cuenta
        } else {
            |programa: &str| Command::new(programa)
        };
        let mut orden = if suyos.de_fondo {
            let mut orden = lanzar("/usr/sbin/taskpolicy");
            orden.args(["-b", "/usr/bin/sandbox-exec"]);
            orden
        } else {
            lanzar("/usr/bin/sandbox-exec")
        };
        let mut parametro = |nombre: &str, ruta: &Path| {
            let mut p = OsString::from(format!("{nombre}="));
            p.push(ruta);
            orden.arg("-D").arg(p);
        };
        parametro("PROGRAMA", &programa);
        parametro("LETRAS", &casa.join("Library/Fonts"));
        parametro("CASA", &casa);
        if let Some(lee) = self.lee {
            parametro("LEE", &real(lee)?);
        }
        if let Some(escribe) = self.escribe {
            parametro("ESCRIBE", &real(escribe)?);
        }
        if permisos.is_some() {
            parametro("TEMPORAL", &real(&std::env::temp_dir())?);
        }
        for (nombre, rutas) in [
            ("LEE", suyos.lee),
            ("ESCRIBE", suyos.escribe),
            ("LANZA", suyos.lanza),
        ] {
            for (i, ruta) in rutas.iter().enumerate() {
                parametro(&format!("{nombre}{i}"), &real(ruta)?);
            }
        }
        if let Some(carpeta) = suyos.enchufes_en {
            parametro("ENCHUFES", &real(carpeta)?);
        }
        if let Some(enchufe) = suyos.enchufe {
            // Lo crea el programa: todavía no está, y las reglas quieren la carpeta sin enlaces.
            let (Some(carpeta), Some(nombre)) = (enchufe.parent(), enchufe.file_name()) else {
                return Err(Error::other("ese enchufe no tiene carpeta"));
            };
            parametro("ENCHUFE", &real(carpeta)?.join(nombre));
        }
        orden.arg("-p").arg(self.reglas(permisos, alcance));
        if !suyos.entorno.is_empty() {
            // macOS borra las `DYLD_*` al pasar por `sandbox-exec`: se ponen ya dentro.
            orden.arg(ENV);
            for (nombre, valor) in suyos.entorno {
                let mut par = OsString::from(format!("{nombre}="));
                par.push(valor);
                orden.arg(par);
            }
        }
        orden
            .arg(&programa)
            .env_clear()
            .env("HOME", &casa)
            .env("LANG", "es_ES.UTF-8")
            .env(undaload_idioma::VARIABLE, undaload_idioma::actual().id())
            .current_dir("/");
        Ok(orden)
    }

    /// ¿Le basta con lo que la app guarda para ella? Entonces va por su cuenta. A quien lee de Descargas, de otro disco o de donde
    /// sea de la persona, macOS le pide el permiso que le ha dado a Undaload, y a quien sale a Internet, el de la red de casa: esos
    /// siguen siendo sus hijos, encerrados igual. También el que maneja otras apps, que es con el permiso de ella.
    fn solo_lo_de_la_app(&self, casa: &Path, programa: &Path, permisos: &Permisos) -> Result<bool> {
        let rutas = self
            .lee
            .into_iter()
            .chain(self.escribe)
            .chain(permisos.lee.iter().copied())
            .chain(permisos.escribe.iter().copied())
            .chain(permisos.lanza.iter().copied())
            .chain(permisos.enchufes_en);
        let mut solo = !permisos.internet && !permisos.maneja_apps && es_de_la_app(casa, programa);
        // Lo que se guarda cifrado está en una imagen montada dentro de la carpeta de la app, y para macOS es otro disco.
        let en = |ruta: &Path| std::fs::metadata(ruta).map(|m| m.dev());
        let el_de_siempre = en(Path::new("/private/tmp"))?;
        for ruta in rutas {
            let ruta = real(ruta)?;
            solo &= es_de_la_app(casa, &ruta) && en(&ruta)? == el_de_siempre;
        }
        Ok(solo)
    }

    /// Reglas para `sandbox-exec`; manda la última que se cumple. Puede usar la tarjeta gráfica y
    /// el sonido. No llega al Llavero, al portapapeles ni a otras apps.
    fn reglas(&self, permisos: Option<&Permisos>, alcance: Alcance) -> String {
        let mut r = String::from(
            "(version 1)\
             (allow default)\
             (deny file-write*)\
             (allow file-write-data (literal \"/dev/null\"))\
             (deny file-read-data (subpath (param \"CASA\")) (subpath \"/Volumes\"))\
             (allow file-read-data (subpath (param \"LETRAS\")) (literal (param \"PROGRAMA\")))\
             (deny network*)\
             (deny process-fork)\
             (deny process-exec*)\
             (allow process-exec* (literal (param \"PROGRAMA\")))\
             (deny appleevent-send)\
             (deny mach-lookup (global-name \"com.apple.SecurityServer\")\
              (global-name \"com.apple.securityd.xpc\") (global-name \"com.apple.pasteboard.1\")\
             (global-name \"com.apple.nsurlsessiond\"))\
             (deny lsopen) (deny job-creation) (deny user-preference-write)\
             (deny signal) (allow signal (target self))",
        );
        r.push_str(&alcance.reglas());
        if let Some(p) = permisos {
            r.push_str(
                "(deny file-read-data (subpath \"/private/tmp\") (subpath (param \"TEMPORAL\"))\
                  (regex \"^/private/var/folders/[^/]+/[^/]+/C/undaload-(de-rato|tele)-\"))",
            );
            for i in 0..p.lee.len() {
                r.push_str(&format!(
                    "(allow file-read-data (subpath (param \"LEE{i}\")))"
                ));
            }
            if let Some(como) = p.de_paso {
                r.push_str(&format!(
                    "(allow file-read-data (regex (string-append \"^\"\
                      (regex-quote (param \"TEMPORAL\")) \"/{como}\")))"
                ));
            }
            for i in 0..p.escribe.len() {
                r.push_str(&format!(
                    "(allow file-read-data file-write* (subpath (param \"ESCRIBE{i}\")))"
                ));
            }
            if !p.lanza.is_empty() {
                r.push_str("(allow process-fork) (allow signal (target same-sandbox))");
            }
            for i in 0..p.lanza.len() {
                r.push_str(&format!(
                    "(allow file-read-data process-exec* (literal (param \"LANZA{i}\")))"
                ));
            }
            if !p.entorno.is_empty() {
                r.push_str(&format!("(allow process-exec* (literal \"{ENV}\"))"));
            }
            if p.internet {
                r.push_str("(allow network*)");
                r.push_str(SOLO_FUERA);
            }
            for puerto in p.de_este_mac {
                r.push_str(&format!(
                    "(allow network-outbound (remote ip \"localhost:{puerto}\"))"
                ));
            }
            if p.enchufes_en.is_some() {
                r.push_str(
                    "(allow network-outbound (remote unix-socket (subpath (param \"ENCHUFES\"))))",
                );
            }
            if p.web {
                // Al preparar sus reglas de bloqueo deja a medias un archivo con ese nombre, y en ningún otro sitio.
                r.push_str(
                    "(allow mach-lookup (global-name \"com.apple.nsurlsessiond\"))\
                     (allow file-read-data file-write* (regex (string-append \"^\"\
                      (regex-quote (param \"TEMPORAL\")) \"/SerializedNFA[A-Za-z0-9]+$\")))",
                );
            }
            if let Some(puerto) = p.atiende {
                r.push_str(&format!(
                    "(allow network-bind network-inbound (local ip \"localhost:{puerto}\"))"
                ));
            }
            if p.atiende_donde_le_den {
                r.push_str("(allow network-bind network-inbound (local ip \"localhost:*\"))");
            }
            if p.enchufe.is_some() {
                r.push_str(
                    "(allow network-bind network-inbound (local unix-socket (path-literal (param \"ENCHUFE\"))))\
                     (allow network-outbound (remote unix-socket (path-literal (param \"ENCHUFE\"))))",
                );
            }
            // Puede estar dentro de una carpeta de las que se acaban de cerrar.
            r.push_str("(allow file-read-data (literal (param \"PROGRAMA\")))");
        }
        if self.lee.is_some() {
            r.push_str("(allow file-read-data (subpath (param \"LEE\")))");
        }
        if self.escribe.is_some() {
            r.push_str("(allow file-read-data file-write* (subpath (param \"ESCRIBE\")))");
        }
        if let Some(puerto) = self.puerto {
            r.push_str(&format!(
                "(allow network-outbound (remote ip \"localhost:{puerto}\"))"
            ));
        }
        r
    }
}

/// Las reglas comparan rutas sin enlaces simbólicos.
/// Un sitio de la app, o de paso, por el que macOS no le pregunta nada a la persona. Todo lo demás se da por suyo.
fn es_de_la_app(casa: &Path, ruta: &Path) -> bool {
    let soporte = casa.join("Library/Application Support");
    let carpetas = ["Undaload"].map(|suya| soporte.join(suya));
    let de_paso = ["/private/var/folders", "/private/tmp", "/usr", "/bin"];
    carpetas.iter().any(|c| ruta.starts_with(c)) || de_paso.iter().any(|c| ruta.starts_with(c))
}

pub(crate) fn real(ruta: &Path) -> Result<PathBuf> {
    ruta.canonicalize().map_err(|e| {
        let causa = crate::diario::del_disco(e.kind()).to_lowercase();
        Error::other(format!("falta {}: {causa}", ruta.display()))
    })
}

fn sin_casa() -> Error {
    Error::other("no se encuentra tu carpeta personal")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bien(caja: Caja, argumentos: &[&str]) -> bool {
        let casa = std::env::temp_dir().join(format!("undaload-caja-{}", std::process::id()));
        let mut orden = caja.orden_en(&casa, None).expect("orden");
        let salida = orden.args(argumentos).output().expect("arranca");
        salida.status.success()
    }

    #[test]
    fn solo_llega_a_lo_que_se_le_deja() {
        // Hace de carpeta personal, que es lo que se le cierra.
        let base = std::env::temp_dir().join(format!("undaload-caja-{}", std::process::id()));
        let (abierta, cerrada) = (base.join("abierta"), base.join("cerrada"));
        std::fs::create_dir_all(&abierta).expect("abierta");
        std::fs::create_dir_all(&cerrada).expect("cerrada");
        let (dentro, fuera) = (abierta.join("a"), cerrada.join("a"));
        std::fs::write(&dentro, "a").expect("a");
        std::fs::write(&fuera, "secreto").expect("b");
        let texto = |p: &Path| p.display().to_string();

        let gato = |lee| Caja {
            programa: Path::new("/bin/cat"),
            lee,
            escribe: None,
            puerto: None,
        };
        assert!(bien(gato(Some(&abierta)), &[&texto(&dentro)]));
        assert!(!bien(gato(Some(&abierta)), &[&texto(&fuera)]));
        assert!(!bien(gato(None), &[&texto(&dentro)]));

        let copia = |escribe| Caja {
            programa: Path::new("/bin/cp"),
            lee: Some(&abierta),
            escribe,
            puerto: None,
        };
        let nuevo = texto(&cerrada.join("nuevo"));
        assert!(!bien(copia(None), &[&texto(&dentro), &nuevo]));
        assert!(bien(copia(Some(&cerrada)), &[&texto(&dentro), &nuevo]));

        let servidor = std::net::TcpListener::bind("127.0.0.1:0").expect("servidor");
        let puerto = servidor.local_addr().expect("puerto").port();
        let red = |permitido| Caja {
            programa: Path::new("/usr/bin/nc"),
            lee: None,
            escribe: None,
            puerto: Some(permitido),
        };
        let conecta = ["-z", "-w", "2", "127.0.0.1", &puerto.to_string()].map(str::to_owned);
        let conecta = conecta.each_ref().map(String::as_str);
        assert!(bien(red(puerto), &conecta));
        assert!(!bien(red(puerto.wrapping_add(1).max(1)), &conecta));

        let lanza = Caja {
            programa: Path::new("/usr/bin/env"),
            lee: None,
            escribe: None,
            puerto: None,
        };
        assert!(!bien(lanza, &["/bin/echo", "hola"]));

        // Tampoco puede pedírselo al sistema: abrir una dirección o un programa saldría de la caja.
        let abre = Caja {
            programa: Path::new("/usr/bin/osascript"),
            lee: None,
            escribe: None,
            puerto: None,
        };
        let guion = "ObjC.import('CoreServices');\
            ObjC.bindFunction('LSOpenCFURLRef', ['int', ['id', 'void *']]);\
            $.LSOpenCFURLRef($.NSURL.URLWithString('undaload-no-existe://x'), null)";
        let salida = abre
            .orden_en(&base, None)
            .expect("orden")
            .args(["-l", "JavaScript", "-e", guion])
            .output()
            .expect("arranca");
        // Sin la regla contesta -10814: ha preguntado y nadie atiende esa dirección.
        assert_eq!(String::from_utf8_lossy(&salida.stdout).trim(), "-54");

        let ajustes = Caja {
            programa: Path::new("/usr/bin/defaults"),
            lee: None,
            escribe: None,
            puerto: None,
        };
        let dominio = format!("es.undaload.prueba-{}", std::process::id());
        assert!(!bien(ajustes, &["write", &dominio, "clave", "valor"]));

        let mut otro = std::process::Command::new("/bin/sh")
            .args(["-c", "exec sleep 30"])
            .spawn()
            .expect("otro proceso");
        let corta = Caja {
            programa: Path::new("/bin/kill"),
            lee: None,
            escribe: None,
            puerto: None,
        };
        assert!(!bien(corta, &["-TERM", &otro.id().to_string()]));
        otro.kill().expect("cerrar");
        otro.wait().expect("esperar");
        let _ = std::fs::remove_dir_all(base);
    }

    /// Un programa que lo intenta todo: manejar otra app, ver y grabar la pantalla, el teclado, el micrófono y lo demás que la persona
    /// le haya permitido a Undaload.
    #[test]
    fn por_su_cuenta_solo_va_quien_no_toca_lo_de_la_persona() {
        let casa = Path::new("/Users/ella");
        for suya in [
            "/Users/ella/Library/Application Support/Undaload/deno/deno",
            "/private/var/folders/ab/T/undaload-tele-1",
            "/bin/cat",
        ] {
            assert!(es_de_la_app(casa, Path::new(suya)), "{suya}");
        }
        for de_ella in [
            "/Users/ella/Downloads/Undaload",
            "/Users/ella/Library/Application Support/Undaload de otra",
            "/Users/otra/Library/Application Support/Undaload",
            "/Volumes/Modelos/qwen",
        ] {
            assert!(!es_de_la_app(casa, Path::new(de_ella)), "{de_ella}");
        }
        let cat = Path::new("/bin/cat");
        let va = |lee, permisos| {
            let caja = Caja {
                programa: cat,
                lee,
                escribe: None,
                puerto: None,
            };
            caja.solo_lo_de_la_app(casa, cat, &permisos).expect("mira")
        };
        let nada = Permisos::default();
        let de_ella: &[&Path] = &[Path::new("/Applications")];
        assert!(va(Some(Path::new("/private/tmp")), nada));
        assert!(!va(Some(de_ella[0]), nada));
        for mas in [
            Permisos {
                lee: de_ella,
                ..nada
            },
            Permisos {
                escribe: de_ella,
                ..nada
            },
            Permisos {
                lanza: de_ella,
                ..nada
            },
            Permisos {
                internet: true,
                ..nada
            },
            Permisos {
                maneja_apps: true,
                ..nada
            },
        ] {
            assert!(!va(None, mas), "{mas:?}");
        }
        // Una imagen montada en un sitio de los suyos es otro disco.
        let base = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!("undaload-otro-disco-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let (imagen, punto) = (base.join("i.dmg"), base.join("punto"));
        std::fs::create_dir(&punto).expect("punto");
        assert!(va(Some(&punto), nada));
        let hdiutil = |orden: &[&str], rutas: &[&Path]| {
            let fin = Command::new("/usr/bin/hdiutil")
                .args(orden)
                .args(rutas)
                .status();
            assert!(fin.expect("hdiutil").success(), "{orden:?}");
        };
        hdiutil(
            &["create", "-quiet", "-size", "2m", "-fs", "HFS+"],
            &[&imagen],
        );
        hdiutil(
            &["attach", "-quiet", "-nobrowse", "-mountpoint"],
            &[&punto, &imagen],
        );
        let montada = va(Some(&punto), nada);
        hdiutil(&["detach", "-quiet", "-force"], &[&punto]);
        std::fs::remove_dir_all(base).expect("limpia");
        assert!(!montada);
    }

    #[test]
    fn lo_encerrado_no_usa_los_permisos_de_la_app() {
        use undaload_encierro::intenta::{Intenta, lo_que_puede};
        let intenta = Intenta::nuevo();
        let suelto = intenta.suelto();
        assert!(
            suelto.contains("manejar otras apps: SÍ"),
            "no prueba nada: {suelto}"
        );
        let base = std::env::temp_dir().join(format!("undaload-intenta-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let caja = Caja {
            programa: intenta.programa(),
            lee: None,
            escribe: None,
            puerto: None,
        };
        let puede = |orden: Result<Command>| {
            let sale = orden.expect("orden").arg(intenta.a_quien()).output();
            String::from_utf8(sale.expect("arranca").stdout).expect("texto")
        };
        let todo = Permisos {
            internet: true,
            atiende_donde_le_den: true,
            lanza: &[Path::new("/bin/cat")],
            de_fondo: true,
            ..Permisos::default()
        };
        let web = Permisos { web: true, ..todo };
        for permisos in [None, Some(&Permisos::default()), Some(&todo), Some(&web)] {
            assert_eq!(
                lo_que_puede(&puede(caja.orden_en(&base, permisos))),
                [""; 0]
            );
        }
        // El que abre su ventana llega a quien las pinta, y a nada más.
        let con_ventana = puede(caja.orden_hasta(&base, None, Alcance::SuVentana));
        assert_eq!(
            lo_que_puede(&con_ventana),
            [
                "ver las ventanas de otros",
                "teclado, ratón y ventanas",
                "enseñar una ventana suya"
            ]
        );
        let maneja = Permisos {
            maneja_apps: true,
            ..Permisos::default()
        };
        let maneja = puede(caja.orden_en(&base, Some(&maneja)));
        let maneja = lo_que_puede(&maneja);
        assert!(maneja.contains(&"manejar otras apps"), "es lo suyo");
        for no in [
            "micrófono",
            "cámara",
            "contactos",
            "fotos",
            "ubicación",
            "Llavero",
        ] {
            assert!(!maneja.contains(&no), "{no}: {maneja:?}");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    /// Lo que la persona copia puede ser una contraseña: quien abre archivos de Internet no llega al portapapeles. Se prueba
    /// con uno aparte, que el de la persona ni se mira.
    #[test]
    fn desde_la_caja_no_se_llega_al_portapapeles() {
        let base = std::env::temp_dir().join(format!("undaload-copiado-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let guion = format!(
            "ObjC.import('AppKit');\
             var p = $.NSPasteboard.pasteboardWithName('undaload-prueba-{}');\
             p.clearContents; p.setStringForType('hola', 'public.utf8-plain-text');\
             var dice = ObjC.unwrap(p.stringForType('public.utf8-plain-text'));\
             p.releaseGlobally; dice",
            std::process::id()
        );
        let args = ["-l", "JavaScript", "-e", &guion];
        let dice = |mut orden: std::process::Command| {
            let salida = orden.args(args).output().expect("arranca");
            String::from_utf8_lossy(&salida.stdout).trim().to_owned()
        };
        let osascript = Path::new("/usr/bin/osascript");
        assert_eq!(dice(std::process::Command::new(osascript)), "hola");
        let caja = Caja {
            programa: osascript,
            lee: None,
            escribe: None,
            puerto: None,
        };
        assert_eq!(dice(caja.orden_en(&base, None).expect("orden")), "");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn con_permisos_llega_a_lo_suyo_y_a_nada_mas() {
        let base = std::env::temp_dir().join(format!("undaload caja ñ-{}", std::process::id()));
        let (suya, ajena) = (base.join("con espacios y é"), base.join("ajena"));
        for carpeta in [&suya, &ajena] {
            std::fs::create_dir_all(carpeta).expect("carpeta");
            std::fs::write(carpeta.join("a"), "a").expect("a");
        }
        let texto = |p: &Path| p.display().to_string();
        let caja = |programa: &'static str| Caja {
            programa: Path::new(programa),
            lee: None,
            escribe: None,
            puerto: None,
        };
        let sale = |caja: Caja, permisos: Permisos, argumentos: &[&str]| {
            caja.orden_en(&base, Some(&permisos))
                .expect("orden")
                .args(argumentos)
                .output()
                .expect("arranca")
        };
        let lee = Permisos {
            lee: &[&suya],
            ..Permisos::default()
        };
        let cat = |permisos, p: &Path| {
            sale(caja("/bin/cat"), permisos, &[&texto(p)])
                .status
                .success()
        };
        assert!(cat(lee, &suya.join("a")));
        assert!(!cat(lee, &ajena.join("a")));
        // Un archivo suelto, y no lo que tiene al lado.
        let uno = suya.join("a");
        std::fs::write(suya.join("b"), "b").expect("b");
        let solo_uno = Permisos {
            lee: &[&uno],
            ..Permisos::default()
        };
        assert!(cat(solo_uno, &uno) && !cat(solo_uno, &suya.join("b")));

        let escribe = Permisos {
            lee: &[&suya],
            escribe: &[&ajena],
            de_fondo: true,
            ..Permisos::default()
        };
        let copia = |a: &Path| {
            sale(caja("/bin/cp"), escribe, &[&texto(&uno), &texto(a)])
                .status
                .success()
        };
        assert!(copia(&ajena.join("nuevo")) && !copia(&suya.join("nuevo")));

        // Lanza solo lo que se le deja, y lo lanzado sigue dentro.
        let guion = |orden: String, permisos: Permisos| {
            sale(caja("/bin/sh"), permisos, &["-c", &orden])
                .status
                .success()
        };
        let con_cat = Permisos {
            lanza: &[Path::new("/bin/cat"), Path::new("/bin/bash")],
            ..lee
        };
        assert!(guion(
            format!("/bin/cat '{}'; exit $?", texto(&uno)),
            con_cat
        ));
        assert!(!guion(
            format!("/bin/cat '{}'; exit $?", texto(&ajena.join("a"))),
            con_cat
        ));
        assert!(!guion("/bin/ls /; exit $?".to_owned(), con_cat));

        // Atiende en su puerto y en ningún otro.
        let libre = || {
            let toma = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
            toma.local_addr().expect("dirección").port()
        };
        let (suyo, otro) = (libre(), libre());
        let escucha = |puerto: u16| {
            let atiende = Permisos {
                atiende: Some(suyo),
                ..Permisos::default()
            };
            let mut nc = caja("/usr/bin/nc")
                .orden_en(&base, Some(&atiende))
                .expect("orden")
                .args(["-l", "127.0.0.1", &puerto.to_string()])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("arranca");
            let contesta = (0..40).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                std::net::TcpStream::connect(("127.0.0.1", puerto)).is_ok()
            });
            let _ = nc.kill();
            nc.wait().expect("espera");
            contesta
        };
        assert!(escucha(suyo) && !escucha(otro));

        let variable = Permisos {
            entorno: &[("PRUEBA", &suya)],
            lanza: &[Path::new("/bin/bash")],
            ..Permisos::default()
        };
        let dicho = sale(caja("/bin/sh"), variable, &["-c", "echo \"$PRUEBA\""]);
        assert_eq!(String::from_utf8_lossy(&dicho.stdout).trim(), texto(&suya));
        let _ = std::fs::remove_dir_all(base);
    }

    /// Con Internet abierto no se llega a lo que atiende en este Mac: ni a un puerto que no sea suyo, ni al enchufe de otro
    /// programa, como el de Docker, que da los archivos de la persona.
    #[test]
    fn con_internet_a_este_mac_solo_por_sus_puertos() {
        use std::os::unix::net::UnixListener;
        let base = undaload_encierro::carpeta_corta().join("fuera");
        let suya = base.join("suya");
        std::fs::create_dir_all(&suya).expect("carpeta");
        let _ajeno = UnixListener::bind(base.join("a")).expect("enchufe");
        let _suyo = UnixListener::bind(suya.join("a")).expect("enchufe");
        let tomas = [(); 2].map(|()| std::net::TcpListener::bind("127.0.0.1:0").expect("puerto"));
        let [suyo, otro] = tomas
            .each_ref()
            .map(|t| t.local_addr().expect("dirección").port());
        let llega = |internet, argumentos: &[&str]| {
            let caja = Caja {
                programa: Path::new("/usr/bin/nc"),
                lee: None,
                escribe: None,
                puerto: None,
            };
            let permisos = Permisos {
                internet,
                de_este_mac: &[suyo],
                enchufes_en: Some(&suya),
                ..Permisos::default()
            };
            caja.orden_en(&base, Some(&permisos))
                .expect("orden")
                .args(argumentos)
                .stdin(std::process::Stdio::null())
                .output()
                .expect("arranca")
                .status
                .success()
        };
        let enchufe = |donde: &Path| donde.join("a").display().to_string();
        for internet in [false, true] {
            let puerto = |p: u16| llega(internet, &["-z", "-w", "2", "127.0.0.1", &p.to_string()]);
            assert!(puerto(suyo) && !puerto(otro), "{internet}");
            assert!(llega(internet, &["-w", "1", "-U", &enchufe(&suya)]));
            assert!(!llega(internet, &["-w", "1", "-U", &enchufe(&base)]));
        }
        std::fs::remove_dir_all(&base).expect("limpio");
    }

    /// Con un enchufe se habla por él y por nada más: ni por otro ni por la red de este Mac.
    #[test]
    fn por_un_enchufe_solo_se_llega_a_ese() {
        use std::io::Read as _;
        use std::os::unix::net::UnixListener;
        // Corta: en macOS la ruta de un enchufe no pasa de 104 letras.
        let base = undaload_encierro::carpeta_corta().join("enchufe");
        std::fs::create_dir_all(&base).expect("carpeta");
        let (suyo, otro) = (base.join("suyo"), base.join("otro"));
        let llama = |a: &Path| {
            let caja = Caja {
                programa: Path::new("/usr/bin/nc"),
                lee: None,
                escribe: None,
                puerto: None,
            };
            let permisos = Permisos {
                enchufe: Some(&suyo),
                ..Permisos::default()
            };
            let mut orden = caja.orden_en(&base, Some(&permisos)).expect("orden");
            let oye = UnixListener::bind(a).expect("enchufe");
            oye.set_nonblocking(true).expect("sin esperar");
            let sale = orden
                .args(["-w", "1", "-U"])
                .arg(a)
                .stdin(std::process::Stdio::null())
                .output()
                .expect("arranca");
            let llego = oye.accept().is_ok_and(|(mut c, _)| {
                let _ = c.read(&mut [0; 1]);
                true
            });
            (sale.status.success(), llego)
        };
        assert_eq!(llama(&suyo), (true, true));
        assert!(!llama(&otro).1, "a otro no llega");
        std::fs::remove_dir_all(&base).expect("limpio");
    }
}

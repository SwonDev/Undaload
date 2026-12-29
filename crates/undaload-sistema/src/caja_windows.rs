//! La caja en la que va un juego de Windows con el motor que lo abre.
//!
//! El motor trae la suya, pero deja llegar a los servicios de este Mac y a las partidas de los demás juegos. Y no se
//! suman: si por fuera ya están cerradas la red y las carpetas de la persona, no pone la suya, y si solo lo está una de
//! las dos no arranca. Así que esta es la única, y tiene que cerrarlo todo.

use std::ffi::OsString;
use std::io::Result;
use std::path::Path;

use crate::caja::{Alcance, SOLO_FUERA, real};

/// Si puede enseñar ventanas. Lo que se instala en silencio, no: así no puede preguntar ni asustar a nadie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pantalla {
    Cerrada,
    Abierta,
}

/// Hasta dónde llega.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Red {
    /// A ningún sitio, ni a este Mac.
    Cerrada,
    /// A Internet y a la red de casa, porque la persona ha dicho que sí. A este Mac, no.
    Internet,
}

/// Lo que se le deja a un juego. Todas las rutas tienen que existir.
#[derive(Clone, Copy, Debug)]
pub struct CajaDeWindows<'a> {
    /// El paquete del motor: lo lee y lanza lo que lleva dentro.
    pub motor: &'a Path,
    /// La copia que hace el motor de sus procesos.
    pub procesos: &'a Path,
    /// Con qué se abre el juego. Lo lee; solo escribe con qué motor gráfico ha pintado.
    pub ajustes: &'a Path,
    /// Lo suyo: su disco `C:`, con el juego y las partidas, y sus cachés.
    pub suyo: &'a Path,
    /// Una carpeta temporal de esta vez, donde se hablan sus procesos.
    pub temporal: &'a Path,
    /// Donde macOS guarda los sombreadores del motor. Es la única que comparten los juegos.
    pub grafica: &'a Path,
    pub pantalla: Pantalla,
    pub red: Red,
}

/// Quien pone la caja.
pub const PROGRAMA: &str = "/usr/bin/sandbox-exec";

impl CajaDeWindows<'_> {
    /// Los argumentos de [`PROGRAMA`], a falta de lo que se lanza.
    ///
    /// # Errors
    /// Si alguna de las rutas no existe.
    pub fn argumentos(&self) -> Result<Vec<OsString>> {
        let mut dichos = Vec::new();
        for (nombre, ruta) in [
            ("MOTOR", self.motor),
            ("PROCESOS", self.procesos),
            ("AJUSTES", self.ajustes),
            ("SUYO", self.suyo),
            ("TEMPORAL", self.temporal),
            ("GRAFICA", self.grafica),
        ] {
            let mut parametro = OsString::from(format!("{nombre}="));
            parametro.push(real(ruta)?);
            dichos.extend(["-D".into(), parametro]);
        }
        dichos.extend(["-p".into(), self.reglas().into()]);
        Ok(dichos)
    }

    /// Manda la última que se cumple.
    fn reglas(&self) -> String {
        let mut r = String::from(
            "(version 1)\
             (allow default)\
             (deny file-write*)\
             (allow file-write-data (literal \"/dev/null\") (literal \"/dev/dtracehelper\"))\
             (deny file-read-data (subpath \"/Users\") (subpath \"/Volumes\") (subpath \"/private/tmp\")\
              (subpath \"/private/var/folders\"))\
             (allow file-read-data (subpath (param \"MOTOR\")) (subpath (param \"PROCESOS\"))\
              (subpath (param \"AJUSTES\")))\
             (allow file-read-data file-write* (subpath (param \"SUYO\")) (subpath (param \"TEMPORAL\"))\
              (subpath (param \"GRAFICA\")))\
             (deny file-write* (subpath (param \"AJUSTES\")))\
             (allow file-write* (regex (string-append \"^\" (regex-quote (param \"AJUSTES\"))\
              \"/last-game\\\\.conf(\\\\.[0-9]+)?$\")))\
             (deny process-exec*)\
             (allow process-exec* (subpath (param \"MOTOR\")) (subpath (param \"PROCESOS\")))\
             (deny lsopen) (deny appleevent-send) (deny job-creation) (deny user-preference-write)\
             (deny signal) (allow signal (target same-sandbox))\
             (deny mach-lookup (global-name \"com.apple.SecurityServer\")\
              (global-name \"com.apple.securityd.xpc\") (global-name \"com.apple.nsurlsessiond\")\
              (global-name \"com.apple.pasteboard.1\"))",
        );
        r.push_str(&match self.pantalla {
            Pantalla::Cerrada => Alcance::Nada.reglas(),
            Pantalla::Abierta => Alcance::Juego.reglas(),
        });
        match self.red {
            Red::Cerrada => r.push_str("(deny network*)"),
            Red::Internet => {
                r.push_str(SOLO_FUERA);
                r.push_str("(deny network-inbound) (deny network-bind)");
            }
        }
        // Sin sus enchufes no se hablan los procesos del juego, y fallan los instaladores de Microsoft.
        r.push_str(
            "(allow network-bind network-inbound (local unix-socket (subpath (param \"TEMPORAL\"))))\
             (allow network-outbound (remote unix-socket (subpath (param \"TEMPORAL\"))))",
        );
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::process::Command;

    struct Sitio(PathBuf);

    impl Sitio {
        fn nuevo(nombre: &str) -> Self {
            let base = undaload_encierro::carpeta_corta().join(format!("ñ {nombre}"));
            let _ = std::fs::remove_dir_all(&base);
            for c in ["procesos", "ajustes", "suyo", "temporal", "grafica", "otro"] {
                std::fs::create_dir_all(base.join(c)).expect("carpeta");
                std::fs::write(base.join(c).join("a"), "a").expect("a");
            }
            Self(base)
        }

        /// Hace de motor la carpeta en la que está el programa: fuera de ella, los de macOS no arrancan.
        fn sale(&self, red: Red, motor: &str, programa: &str, argumentos: &[&str]) -> bool {
            let en = |c: &str| self.0.join(c);
            let caja = CajaDeWindows {
                motor: Path::new(motor),
                procesos: &en("procesos"),
                ajustes: &en("ajustes"),
                suyo: &en("suyo"),
                temporal: &en("temporal"),
                grafica: &en("grafica"),
                pantalla: Pantalla::Abierta,
                red,
            };
            Command::new(PROGRAMA)
                .args(caja.argumentos().expect("caja"))
                .arg(programa)
                .args(argumentos)
                .output()
                .expect("arranca")
                .status
                .success()
        }

        fn con(&self, programa: &str, argumentos: &[&str]) -> bool {
            self.sale(Red::Cerrada, "/bin", programa, argumentos)
        }

        fn ruta(&self, r: &str) -> String {
            self.0.join(r).display().to_string()
        }
    }

    impl Drop for Sitio {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_llega_a_lo_de_otro_juego_ni_cambia_con_que_se_abre() {
        let s = Sitio::nuevo("archivos");
        for suya in ["suyo/a", "temporal/a", "grafica/a", "ajustes/a"] {
            assert!(s.con("/bin/cat", &[&s.ruta(suya)]), "lee {suya}");
        }
        assert!(
            !s.con("/bin/cat", &[&s.ruta("otro/a")]),
            "las partidas de otro"
        );

        let copia = |a: &str| s.con("/bin/cp", &[&s.ruta("suyo/a"), &s.ruta(a)]);
        assert!(copia("suyo/partida") && copia("grafica/b") && copia("temporal/b"));
        assert!(copia("ajustes/last-game.conf") && copia("ajustes/last-game.conf.77"));
        for ajena in [
            "otro/b",
            "ajustes/choices.conf",
            "procesos/b",
            "ajustes/last-game.confX",
        ] {
            assert!(!copia(ajena), "escribe en {ajena}");
        }
    }

    /// Un juego se lanza por su cuenta (`Ajeno`) y no usa lo que la persona le haya permitido a Undaload. Con las reglas basta para
    /// casi todo: su ventana sí la abre, y por ahí vería las de otros si alguien lo lanzara como hijo.
    #[test]
    fn un_juego_tiene_su_ventana_y_nada_mas() {
        use undaload_encierro::intenta::{Intenta, lo_que_puede};
        let intenta = Intenta::nuevo();
        let s = Sitio::nuevo("intenta");
        let en = |c: &str| s.0.join(c);
        let motor = intenta.programa().parent().expect("carpeta");
        let puede = |pantalla| {
            let caja = CajaDeWindows {
                motor,
                procesos: &en("procesos"),
                ajustes: &en("ajustes"),
                suyo: &en("suyo"),
                temporal: &en("temporal"),
                grafica: &en("grafica"),
                pantalla,
                red: Red::Internet,
            };
            let mut argumentos = caja.argumentos().expect("caja");
            argumentos.extend([intenta.programa().into(), intenta.a_quien().into()]);
            let sale = en("salida");
            let salida = std::fs::File::create(&sale).expect("salida");
            let mut suyo =
                crate::ajeno::Ajeno::nuevo(Path::new(PROGRAMA), &argumentos, &[], &salida)
                    .expect("arranca");
            for _ in 0..200 {
                if std::fs::read_to_string(&sale).is_ok_and(|d| d.contains("\npuede ")) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            suyo.parar(std::time::Duration::from_secs(2));
            std::fs::read_to_string(sale).expect("dice")
        };
        assert_eq!(lo_que_puede(&puede(Pantalla::Cerrada)), [""; 0]);
        assert_eq!(
            lo_que_puede(&puede(Pantalla::Abierta)),
            [
                "ver las ventanas de otros",
                "teclado, ratón y ventanas",
                "enseñar una ventana suya"
            ]
        );
    }

    #[test]
    fn solo_lanza_lo_del_motor() {
        let s = Sitio::nuevo("lanzar");
        assert!(s.con("/bin/ls", &["/"]));
        assert!(!s.con("/usr/bin/true", &[]));
        assert!(s.sale(Red::Cerrada, "/usr/bin", "/usr/bin/true", &[]));
    }

    /// Con la red abierta tampoco: en este Mac hay servicios que se fían de quien les habla desde él.
    #[test]
    fn a_este_mac_no_llega_ni_con_internet() {
        let s = Sitio::nuevo("red");
        let servidor = TcpListener::bind("127.0.0.1:0").expect("servidor");
        let puerto = servidor.local_addr().expect("puerto").port().to_string();
        let _enchufe = UnixListener::bind(s.0.join("temporal/s")).expect("enchufe");
        let _ajeno = UnixListener::bind(s.0.join("otro/s")).expect("enchufe");
        for red in [Red::Cerrada, Red::Internet] {
            let llega = |a: &[&str]| s.sale(red, "/usr/bin", "/usr/bin/nc", a);
            // El suyo demuestra que dentro de la caja `nc` va.
            assert!(llega(&["-w", "1", "-U", &s.ruta("temporal/s")]), "{red:?}");
            assert!(!llega(&["-z", "-w", "2", "127.0.0.1", &puerto]), "{red:?}");
            assert!(!llega(&["-w", "1", "-U", &s.ruta("otro/s")]), "{red:?}");
        }
    }
}

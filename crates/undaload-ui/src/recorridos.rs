//! La app de verdad, recorrida como la usa la persona: arranca por donde arranca, pasa por `setup`, y lo que se
//! mira es el final. Aquí no se llama a nada intermedio: si una pieza deja de estar enchufada, el recorrido no
//! llega.
//!
//! Cada uno va en su proceso y encerrado: con otra carpeta personal, sin escribir fuera de ella, sin más red
//! que la de este Mac, sin poder pedirle nada a otra app y sin poder dormir el Mac. De Internet hace
//! [`internet`]; de macOS, [`mac`].

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rune::credentials::Credentials;
use rune::{Env, Key, KeyEvent, QuitCleanupStatus, QuitReason, Runtime};

use crate::preferencias::Preferencias;
use crate::runtime::{self, LLAVERO, PorAbrir};
use crate::state::{Dialogo, State};

pub(crate) mod internet;
pub(crate) mod mac;

mod abrir_y_cerrar;
mod asistente;
mod avisos;
mod biblioteca;
mod carpeta_suya;
mod casa;
pub(crate) mod compartir;
mod compras;
mod contrato;
mod del_mac;
mod despedida;
mod enchufes;
mod gasto;
mod llegar;
mod lo_suyo;
mod puertos;
mod quitar;
mod reservadas;
mod seguir;
mod sin_nadie;
mod sitio;
mod soltar;
mod turnos;
mod ver_sin_descargar;
mod webs;

/// Se lee todo menos los datos de la persona. La papelera de las pruebas va en `TMPDIR`, que es de aquí.
///
/// Lo que sale se mira por adónde va: con `local ip`, un enchufe recién abierto cuenta como de aquí y llega al router.
const CAJA: &str = r#"(version 1)
(allow default)
(deny network*)
(allow network-bind network-inbound (local ip "localhost:*"))
(allow network-outbound (remote ip "localhost:*"))
(deny lsopen)
(deny appleevent-send)
(deny process-exec (literal "/usr/bin/pmset"))
(deny file-write*)
(allow file-write* (subpath (param "SUYA")) (literal "/dev/null") (literal "/dev/dtracehelper"))
(deny file-read* (subpath (param "DATOS")))
"#;

/// Los que se llaman así acaban de golpe en cuanto se lista, se abre, se crea o se cambia algo en la carpeta Descargas: es
/// lo que haría que macOS preguntara a la persona. Que exista o no sí se puede mirar.
/// Tampoco tienen el acceso total al disco que pueda tener quien lanza las pruebas: una app nueva no lo tiene.
const SIN_DESCARGAS: &str = "sin_tocar_descargas";
const NI_TOCARLA: &str = r#"(deny file-read-data file-write*
    (subpath (string-append (param "SUYA") "/casa/Downloads"))
    (with send-signal SIGKILL))
(deny file-read-data (literal "/Library/Application Support/com.apple.TCC/TCC.db"))
"#;

/// Y estos, en cuanto se mira Descargas entera. La carpeta que crea la app dentro sí se puede usar.
const SIN_MIRARLA: &str = "sin_mirar_descargas_entera";
const NI_MIRARLA: &str = r#"(deny file-read-data
    (literal (string-append (param "SUYA") "/casa/Downloads"))
    (with send-signal SIGKILL))
(deny file-read-data (literal "/Library/Application Support/com.apple.TCC/TCC.db"))
"#;

/// Quien lanza un recorrido se lo dice al que lo hace.
const DENTRO: &str = "UNDALOAD_RECORRIDO";

/// Este proceso es el de un recorrido: solo hay una app en él.
pub(crate) fn dentro() -> bool {
    std::env::var_os(DENTRO).is_some()
}

/// Dónde se ve el otro disco, dentro de la carpeta personal del recorrido.
const OTRO_DISCO: &str = "Otro disco";

/// Un disco de verdad y vacío, que no sale en el Finder. Se monta desde fuera: dentro de la caja no se puede.
struct OtroDisco(PathBuf);

impl OtroDisco {
    fn montar(suya: &Path) -> Self {
        let (imagen, punto) = (suya.join("otro.dmg"), suya.join("casa").join(OTRO_DISCO));
        std::fs::create_dir_all(&punto).expect("carpeta");
        hdiutil(|c| {
            c.args(["create", "-size", "24m", "-fs", "APFS", "-volname"])
                .args(["Undaload de prueba", "-quiet"])
                .arg(&imagen)
        });
        hdiutil(|c| {
            c.args(["attach", "-nobrowse", "-noautoopen", "-quiet"])
                .arg("-mountpoint")
                .args([&punto, &imagen])
        });
        Self(punto)
    }
}

impl Drop for OtroDisco {
    fn drop(&mut self) {
        // Sin quitarlo, al borrar la carpeta se borraría lo de dentro y quedaría montado.
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force", "-quiet"])
            .arg(&self.0)
            .status();
    }
}

fn hdiutil(con: impl FnOnce(&mut Command) -> &mut Command) {
    let fin = con(&mut Command::new("/usr/bin/hdiutil")).output();
    let fin = fin.expect("hdiutil");
    assert!(fin.status.success(), "{fin:?}");
}

/// Hace un recorrido en su propio proceso, con otro disco puesto si le hace falta.
pub(crate) fn encerrar(prueba: &str, otro_disco: bool) {
    let (_, prueba) = prueba.split_once("::").expect("con su crate");
    let nombre = prueba.rsplit("::").next().expect("nombre");
    let suya = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&suya);
    std::fs::create_dir_all(suya.join("casa")).expect("carpeta");
    std::fs::create_dir_all(suya.join("tmp")).expect("carpeta");
    let suya = suya.canonicalize().expect("carpeta");
    let disco = otro_disco.then(|| OtroDisco::montar(&suya));
    let datos = runtime::carpeta_de_datos().expect("HOME");
    let mut caja = CAJA.to_owned();
    for (cual, regla) in [(SIN_DESCARGAS, NI_TOCARLA), (SIN_MIRARLA, NI_MIRARLA)] {
        if nombre.contains(cual) {
            std::fs::create_dir_all(suya.join("casa/Downloads")).expect("carpeta");
            caja.push_str(regla);
        }
    }
    let fin = Command::new("/usr/bin/sandbox-exec")
        .arg("-D")
        .arg(format!("SUYA={}", suya.display()))
        .arg("-D")
        .arg(format!("DATOS={}", datos.display()))
        .args(["-p", &caja])
        .arg(std::env::current_exe().expect("esta prueba"))
        .args(["--exact", prueba, "--nocapture", "--include-ignored"])
        .env(DENTRO, &suya)
        .env("HOME", suya.join("casa"))
        .env("TMPDIR", suya.join("tmp"))
        .env("RUNE_CREDENTIALS", "memory")
        .output()
        .expect("sandbox-exec");
    drop(disco);
    // Lo que se haya bloqueado no se dejaría borrar.
    let _ = Command::new("/usr/bin/chflags")
        .args(["-R", "nouchg"])
        .arg(&suya)
        .status();
    let _ = std::fs::remove_dir_all(&suya);
    let dicho = String::from_utf8_lossy(&fin.stdout);
    let quejas = String::from_utf8_lossy(&fin.stderr);
    // Los que miden lo cuentan.
    print!("{dicho}");
    assert!(
        fin.status.success() && dicho.contains("1 passed"),
        "{dicho}\n{quejas}"
    );
}

/// La misma prueba fuera y dentro: fuera se lanza encerrada, dentro se hace.
macro_rules! recorrido {
    ($(#[$doc:meta])* $nombre:ident, $hacer:expr) => {
        $crate::recorridos::recorrido!($(#[$doc])* $nombre, otro_disco = false, $hacer);
    };
    ($(#[$doc:meta])* $nombre:ident, otro_disco = $disco:literal, $hacer:expr) => {
        $(#[$doc])*
        #[test]
        fn $nombre() {
            if !$crate::recorridos::dentro() {
                let suyo = concat!(module_path!(), "::", stringify!($nombre));
                $crate::recorridos::encerrar(suyo, $disco);
                return;
            }
            $crate::recorridos::exigir_caja();
            let hacer: fn() = $hacer;
            hacer();
        }
    };
}
pub(crate) use recorrido;

/// Fuera de la caja no se hace nada: esto baja, tira y borra de verdad.
pub(crate) fn exigir_caja() {
    let casa = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let suya = PathBuf::from(std::env::var_os(DENTRO).expect(DENTRO));
    assert!(casa.starts_with(&suya), "con la carpeta de la persona, no");
    let testigo = suya.with_extension("testigo");
    if std::fs::write(&testigo, b"").is_ok() {
        let _ = std::fs::remove_file(&testigo);
        panic!("esto solo se hace encerrado");
    }
    // Solo lee los ajustes de energía: si ni eso puede, tampoco dormir el Mac.
    let energia = Command::new("/usr/bin/pmset").arg("-g").output();
    assert!(energia.is_err(), "desde aquí se podría dormir el Mac");
    // De la red para documentación. Por UDP, conectar no manda nada: solo dice si se podría.
    let fuera = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9"));
    assert!(fuera.is_err(), "desde aquí se llega a otros equipos");
    undaload_sistema::desarrollo::admitir_servidores_de_aqui();
}

fn casa() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}

fn datos() -> PathBuf {
    runtime::carpeta_de_datos().expect("HOME")
}

/// Deja los ajustes como si la persona ya los hubiera cambiado otro día.
fn con_ajustes(cambiar: impl FnOnce(&mut Preferencias)) {
    let ruta = datos().join("ajustes.json");
    std::fs::create_dir_all(datos()).expect("datos");
    let mut p = Preferencias::guardadas(&ruta).unwrap_or_default();
    cambiar(&mut p);
    p.guardar(&ruta).expect("ajustes");
}

/// Una clave que la persona guardó otro día.
fn en_el_llavero(cuenta: &str, secreto: &str) {
    Credentials::system()
        .write_account(LLAVERO, cuenta, secreto.as_bytes())
        .expect("en memoria");
}

/// Quien usa la app.
struct Persona {
    rt: Runtime<State>,
    antes: Instant,
}

impl Persona {
    /// Abre la app, como si pulsara su icono.
    fn abre() -> Self {
        Self::abrir(None)
    }

    fn abrir(aviso: Option<&str>) -> Self {
        static PREPARADA: std::sync::Once = std::sync::Once::new();
        PREPARADA
            .call_once(|| assert_eq!(crate::al_dia::preparar(), crate::al_dia::Arranque::Sigue));
        let app = crate::montar(
            || crate::con_datos_de(PorAbrir::de_recorrido),
            runtime::setup,
        );
        let mut persona = Self {
            rt: app.headless_runtime((1120.0, 740.0), Env::new(true, 1.0)),
            antes: Instant::now(),
        };
        // macOS lo entrega en cuanto alguien lo atiende: antes del primer fotograma.
        if let Some(id) = aviso {
            mac::pulsar(id);
        }
        persona.mira();
        // El estreno de una versión tapa lo demás hasta que se cierra.
        if matches!(persona.s().dialogo, Some(Dialogo::Estreno)) {
            persona.tecla(Key::Escape);
        }
        persona
    }

    fn s(&self) -> &State {
        &self.rt.state
    }

    /// Deja pasar un momento.
    fn mira(&mut self) {
        for _ in 0..2 {
            let ahora = Instant::now();
            self.rt.frame((ahora - self.antes).as_secs_f64());
            self.antes = ahora;
        }
    }

    /// Espera a que pase algo. El plazo es largo porque el Mac puede estar ocupado: lo normal es un momento.
    #[track_caller]
    fn hasta(&mut self, que: &str, ya: impl Fn(&State) -> bool) {
        // Suelta tarda un segundo, pero con toda la tanda y otras compilaciones a la vez se han pasado los 40.
        let limite = Instant::now() + Duration::from_secs(120);
        loop {
            self.mira();
            if ya(self.s()) {
                return;
            }
            let s = self.s();
            assert!(
                Instant::now() < limite,
                "no llega: {que}\naviso: {:?}\naltas: {:?}\nfilas: {:?}\nmotivos: {:?} {:?}\navisos: {:?}",
                s.aviso,
                s.altas,
                s.filas(),
                s.motivos_seguido,
                s.fallos_canal,
                mac::avisos()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Espera a que se lea algo.
    #[track_caller]
    fn hasta_ver(&mut self, texto: &str) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !self.lee(texto) {
            assert!(Instant::now() < limite, "no se lee «{texto}»");
            std::thread::sleep(Duration::from_millis(10));
            self.mira();
        }
    }

    /// Deja pasar un rato en el que no tiene que pasar algo.
    #[track_caller]
    fn sin_que(&mut self, que: &str, pasa: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_millis(1_500);
        while Instant::now() < limite {
            self.mira();
            assert!(!pasa(self.s()), "{que}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[track_caller]
    fn pulsa(&mut self, clave: &str) {
        self.mira();
        self.rt.click(clave);
        self.mira();
    }

    /// Baja o sube la lista hasta que algo se ve entero, para lo que puede quedar más abajo que la ventana.
    #[track_caller]
    fn trae(&mut self, clave: &'static str) {
        let limite = Instant::now() + Duration::from_secs(20);
        self.mira();
        self.rt.update(move |_, tx| tx.scroll_into_view(clave));
        loop {
            self.mira();
            let elementos = self.rt.elements();
            let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
            if suyo.is_some_and(|e| e.visible[3] > 0.0 && e.visible[3] >= e.rect[3] - 0.5) {
                return;
            }
            assert!(Instant::now() < limite, "no se llega a «{clave}»");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// El primer control a la vista cuyo nombre empieza así.
    #[track_caller]
    fn pulsa_el_de(&mut self, principio: &str) {
        self.mira();
        let elementos = self.rt.elements();
        let suyo = elementos.iter().find(|e| {
            let nombre = e.label.as_deref().unwrap_or_default();
            nombre.starts_with(principio) && e.rect[2] > 0.0 && e.focusable
        });
        let Some(suyo) = suyo else {
            let hay: Vec<_> = elementos.iter().filter_map(|e| e.label.clone()).collect();
            panic!("no hay «{principio}»: {hay:?}");
        };
        self.clic(suyo.rect);
    }

    /// El ratón baja y sube en medio de algo.
    fn clic(&mut self, [x, y, ancho, alto]: [f32; 4]) {
        let (x, y) = (x + ancho * 0.5, y + alto * 0.5);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.mira();
    }

    /// Dónde está algo.
    #[track_caller]
    fn donde(&self, clave: &str) -> [f32; 4] {
        let elementos = self.rt.elements();
        let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
        suyo.unwrap_or_else(|| panic!("no está «{clave}»")).rect
    }

    fn tecla(&mut self, tecla: Key) {
        self.rt.key(KeyEvent::from(tecla));
        self.mira();
    }

    /// ⌘ y una letra, con mayúsculas si va en mayúscula.
    fn atajo(&mut self, letra: char) {
        let tecla = Key::Command(letra.to_ascii_lowercase());
        self.con_comando(tecla, letra.is_uppercase());
    }

    /// ⌥⌘ y una letra.
    fn con_opcion(&mut self, letra: char) {
        let mut tecla = KeyEvent::from(Key::Command(letra));
        (tecla.mods.cmd, tecla.mods.alt) = (true, true);
        self.rt.key(tecla);
        self.mira();
    }

    fn con_comando(&mut self, tecla: Key, shift: bool) {
        let mut tecla = KeyEvent::from(tecla);
        (tecla.mods.cmd, tecla.mods.shift) = (true, shift);
        self.rt.key(tecla);
        self.mira();
    }

    /// Elige todo lo que hay en la Biblioteca: pulsa en su lista, que le da el teclado, y ⌘A.
    #[track_caller]
    fn elige_todo(&mut self, cuantos: usize) {
        self.hasta("se ven", |s| s.biblioteca.entradas.len() == cuantos);
        self.clic(self.donde("biblioteca-lista"));
        self.atajo('a');
        assert_eq!(self.s().biblioteca.elegidos().len(), cuantos);
    }

    /// Trae unos archivos del Finder y los suelta encima de algo.
    #[track_caller]
    fn suelta_en(&mut self, clave: &str, rutas: &[&Path]) {
        self.mira();
        let [x, y, ancho, alto] = self.donde(clave);
        let ahi = Some((x + ancho * 0.5, y + alto * 0.5));
        let rutas: Vec<PathBuf> = rutas.iter().map(|r| (*r).to_owned()).collect();
        self.rt.drag_files(rutas.clone(), ahi);
        self.mira();
        self.rt.drop_files(rutas, ahi);
        self.mira();
    }

    /// Lo que se ha dicho y aún no se ha quitado.
    fn dichos(&self) -> Vec<String> {
        let s = self.s();
        let todos = s.aviso.iter().chain(&s.avisos_detras);
        todos.map(|a| a.texto.clone()).collect()
    }

    fn lee(&self, texto: &str) -> bool {
        self.rt.elements().iter().any(|e| {
            let suyos = [&e.text, &e.label].into_iter().flatten();
            suyos
                .into_iter()
                .any(|t| t.replace('\u{a0}', " ").contains(texto))
        })
    }

    /// Pega una dirección en «Añadir» y la baja.
    fn baja(&mut self, enlace: &str) {
        self.pulsa("abrir-anadir");
        self.rt.click_by_role("textbox", "Enlace");
        self.rt.paste(enlace);
        self.mira();
        if enlace.starts_with("http") {
            self.hasta("se sabe qué es", |s| {
                s.pagina.as_ref().is_some_and(|p| p.que.is_some())
            });
        }
        self.pulsa("anadir");
        self.hasta("el cuadro se cierra", |s| s.dialogo.is_none());
    }

    /// ⌘Q, con un sí si pregunta porque hay algo en marcha, y se espera a que acabe de cerrarse.
    fn cierra(mut self) {
        self.rt.request_quit(QuitReason::User);
        let limite = Instant::now() + Duration::from_secs(20);
        while self.rt.quit_cleanup_status() != QuitCleanupStatus::Completed {
            // Pasado su tope la app se cierra igual, pero aquí ya no se sabe si ha guardado. Pasa con el Mac muy cargado.
            assert!(
                self.rt.quit_cleanup_status() != QuitCleanupStatus::TimedOut,
                "cerrar ha tardado más de {:?}, que es el tope: mira la carga del Mac y pásala sola. {}",
                crate::salir::TOPE,
                crate::salir::por_donde_va()
            );
            assert!(
                Instant::now() < limite,
                "no se cierra: {:?}, con {:?} delante",
                self.rt.quit_cleanup_status(),
                self.s().dialogo
            );
            let pregunta = matches!(self.s().dialogo, Some(Dialogo::Salir));
            if pregunta && !self.rt.quitted() {
                self.pulsa("salir-del-todo");
                // Sin ventana, lo que pide ese botón no vuelve solo a quien cierra la app.
                self.rt.request_quit(QuitReason::User);
            }
            self.mira();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Un archivo de verdad.
fn escribir(ruta: &Path, datos: &[u8]) {
    std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
    std::fs::write(ruta, datos).expect("archivo");
}

/// Lo bloquea como el Finder: no se deja mover ni borrar. O lo desbloquea.
fn bloquear(ruta: &Path, si: bool) {
    let fin = Command::new("/usr/bin/chflags")
        .arg(if si { "uchg" } else { "nouchg" })
        .arg(ruta)
        .status();
    assert!(fin.expect("chflags").success());
}

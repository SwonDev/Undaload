//! Un solo dueño de los datos. Dos Undaload abiertas a la vez, estén donde estén, usan la misma carpeta:
//! se pisarían lo guardado, y una que se pone al día podría reponer una copia encima de lo que ha
//! escrito la otra.
//!
//! El cerrojo es de la propia carpeta y no de un archivo suyo: así vale por el camino que se llegue a
//! ella, aunque se le cambie el nombre, y nadie lo quita borrando o reponiendo lo de dentro. Lo guarda
//! macOS mientras viva el proceso: si se cae, se suelta solo.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Donde el dueño dice quién es. En su propia carpeta: lo suelto en la de datos se copia y se repone.
const QUIEN: &str = "en-uso/quien";
/// Lo que tomaban las versiones que aún no conocen este cerrojo.
const DE_ANTES: &str = "sesion/en-uso";
/// Lo que se espera a uno que se está cerrando: guardar en un disco lento le puede llevar once segundos.
const CERRANDOSE: Duration = Duration::from_secs(20);
/// Lo mismo, si quien pide los datos puede contarlo: una app que no enseña nada parece que no funciona.
const SIN_DECIR: Duration = Duration::from_secs(4);
/// Lo que se espera a que un dueño recién llegado diga quién es, y a que acabe de cerrarse uno de antes,
/// que no lo dice.
const CALLADO: Duration = Duration::from_secs(3);
const CADA: Duration = Duration::from_millis(100);

/// Los datos son de este proceso hasta que se suelte o termine.
#[derive(Debug)]
pub struct Cerrojo {
    carpeta: PathBuf,
    app: Option<PathBuf>,
    /// Nada si el disco no sabe bloquear.
    puesto: Option<File>,
}

/// Lo que ha pasado al pedir los datos.
#[derive(Debug)]
pub enum Toma {
    /// Son de este proceso.
    Mia(Cerrojo),
    /// Ya hay otra abierta con ellos.
    DeOtra(Otra),
}

/// La app que tiene los datos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Otra {
    /// Su paquete `.app`, si está en uno.
    pub app: Option<PathBuf>,
    /// Los va a dejar, pero está tardando: se cierra o está cambiando la versión.
    pub cerrando: bool,
}

/// Se queda con los datos de `carpeta`, que se crea si falta. `app` es el paquete de quien los pide.
/// Si el dueño se está cerrando, espera a que acabe.
///
/// # Errors
/// Si no se puede crear o abrir la carpeta.
pub fn tomar(carpeta: &Path, app: Option<&Path>) -> io::Result<Toma> {
    tomar_como(carpeta, app, false, CERRANDOSE)
}

/// Lo mismo, para la app: si el dueño tarda en cerrarse, lo dice pronto para que se pueda contar.
///
/// # Errors
/// Si no se puede crear o abrir la carpeta.
pub fn tomar_o_contarlo(carpeta: &Path, app: Option<&Path>) -> io::Result<Toma> {
    tomar_como(carpeta, app, false, SIN_DECIR)
}

/// Lo mismo, para un rato: quien llegue espera desde el primer momento. Tomarlos y decirlo después dejaba un instante en el
/// que se daba con una abierta que no lo está, y se iba sin abrir nada.
///
/// # Errors
/// Si no se puede crear o abrir la carpeta.
pub fn tomar_de_paso(carpeta: &Path, app: Option<&Path>) -> io::Result<Toma> {
    tomar_como(carpeta, app, true, CERRANDOSE)
}

/// ¿Los tiene alguien que los va a dejar: una app que se cierra o quien está cambiando la versión? No se queda con ellos.
#[must_use]
pub fn se_van_a_dejar(carpeta: &Path) -> bool {
    los_tiene_alguien(carpeta) && Quien::leer(carpeta).is_some_and(|q| q.cerrando)
}

/// ¿Los tiene alguien, sea quien sea? No se queda con ellos.
#[must_use]
pub fn los_tiene_alguien(carpeta: &Path) -> bool {
    File::open(carpeta).is_ok_and(|puerta| match puerta.try_lock() {
        Ok(()) => {
            let _ = puerta.unlock();
            false
        }
        Err(e) => matches!(e, TryLockError::WouldBlock),
    })
}

fn tomar_como(
    carpeta: &Path,
    app: Option<&Path>,
    cerrando: bool,
    paciencia: Duration,
) -> io::Result<Toma> {
    std::fs::create_dir_all(carpeta)?;
    let puerta = File::open(carpeta)?;
    let desde = Instant::now();
    let puesto = loop {
        match puerta.try_lock() {
            Ok(()) => break Some(puerta),
            Err(TryLockError::WouldBlock) => {}
            // Hay discos que no saben bloquear: ahí no se puede saber, y no es motivo para no abrir.
            Err(TryLockError::Error(_)) => break None,
        }
        let quien = Quien::leer(carpeta);
        let espera = match &quien {
            Some(q) if q.cerrando => paciencia,
            Some(q) if vive(q.proceso) => Duration::ZERO,
            _ => CALLADO,
        };
        if desde.elapsed() >= espera {
            let cerrando = quien.as_ref().is_some_and(|q| q.cerrando);
            let app = quien.and_then(|q| q.app);
            return Ok(Toma::DeOtra(Otra { app, cerrando }));
        }
        std::thread::sleep(CADA);
    };
    let desde = Instant::now();
    while let Some(app) = la_de_antes(carpeta) {
        if desde.elapsed() >= CALLADO {
            return Ok(Toma::DeOtra(Otra {
                app: app(),
                cerrando: false,
            }));
        }
        std::thread::sleep(CADA);
    }
    let cerrojo = Cerrojo {
        carpeta: carpeta.to_path_buf(),
        app: app.map(Path::to_path_buf),
        puesto,
    };
    cerrojo.decir_quien(cerrando);
    Ok(Toma::Mia(cerrojo))
}

impl Cerrojo {
    /// Es seguro que no hay otra. En un disco que no sabe bloquear no se puede saber.
    #[must_use]
    pub fn firme(&self) -> bool {
        self.puesto.is_some()
    }

    /// Este proceso está acabando: quien llegue ahora espera en vez de traerlo delante.
    pub fn cerrando(&self) {
        self.decir_quien(true);
    }

    /// Si no se puede escribir, quien llegue no sabrá a quién traer delante, pero tampoco entrará.
    fn decir_quien(&self, cerrando: bool) {
        let ruta = self.carpeta.join(QUIEN);
        let app = self.app.as_deref().unwrap_or(Path::new("")).display();
        let estado = if cerrando { "cerrando" } else { "abierta" };
        let texto = format!("{}\n{estado}\n{app}", std::process::id());
        let _ = ruta.parent().map(std::fs::create_dir_all);
        // Entero o nada: puede haber alguien leyéndolo.
        let nuevo = ruta.with_extension("nuevo");
        if std::fs::write(&nuevo, texto)
            .and_then(|()| std::fs::rename(&nuevo, &ruta))
            .is_err()
        {
            // Con el disco lleno quedaría lo del dueño de antes: una abierta parecería que se está cerrando.
            let _ = std::fs::remove_file(&nuevo);
            let _ = std::fs::remove_file(&ruta);
        }
    }
}

impl Drop for Cerrojo {
    /// Cerrar el archivo no basta: un proceso que se esté lanzando justo ahora lo tiene también, hasta que
    /// arranca del todo, y quien llegara entretanto creería que los datos siguen cogidos.
    fn drop(&mut self) {
        if let Some(puesto) = &self.puesto {
            let _ = puesto.unlock();
        }
    }
}

struct Quien {
    proceso: u32,
    cerrando: bool,
    app: Option<PathBuf>,
}

impl Quien {
    fn leer(carpeta: &Path) -> Option<Self> {
        let texto = std::fs::read_to_string(carpeta.join(QUIEN)).ok()?;
        let mut partes = texto.splitn(3, '\n');
        Some(Self {
            proceso: partes.next()?.parse().ok()?,
            cerrando: partes.next()? == "cerrando",
            app: partes.next().filter(|a| !a.is_empty()).map(PathBuf::from),
        })
    }
}

/// ¿Sigue en marcha ese proceso?
#[must_use]
pub fn vive(proceso: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", &proceso.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|fin| fin.success())
}

/// Si una versión sin este cerrojo tiene abiertos los datos, cómo saber cuál es. Al volver no queda
/// cogido nada: es lo que tomará después el motor de torrents.
fn la_de_antes(carpeta: &Path) -> Option<impl FnOnce() -> Option<PathBuf>> {
    let ruta = carpeta.join(DE_ANTES);
    let archivo = File::options().write(true).open(&ruta).ok()?;
    matches!(archivo.try_lock(), Err(TryLockError::WouldBlock)).then_some(move || {
        let yo = std::process::id().to_string();
        let pids = salida(
            Command::new("/usr/sbin/lsof")
                .arg("-t")
                .arg("--")
                .arg(&ruta),
        );
        let otro = pids.lines().find(|p| *p != yo)?;
        let suyo = salida(Command::new("/bin/ps").args(["-o", "comm=", "-p", otro]));
        let app = Path::new(suyo.trim()).ancestors().nth(3)?;
        crate::es_app(app).then(|| app.to_path_buf())
    })
}

fn salida(orden: &mut Command) -> String {
    let hecho = orden.stdin(Stdio::null()).stderr(Stdio::null()).output();
    hecho.map_or_else(
        |_| String::new(),
        |s| String::from_utf8_lossy(&s.stdout).into_owned(),
    )
}

impl Otra {
    /// La enseña, con su ventana si la tenía cerrada: es lo que haría pulsar su icono. Dice si se ha podido.
    #[must_use]
    pub fn traer_delante(&self) -> bool {
        self.app.as_deref().is_some_and(|app| {
            Command::new("/usr/bin/open")
                .arg(app)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|fin| fin.success())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let ruta =
            std::env::temp_dir().join(format!("undaload-unico-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        ruta
    }

    fn mia(carpeta: &Path, app: &str) -> Cerrojo {
        match tomar(carpeta, Some(Path::new(app))).expect("tomar") {
            Toma::Mia(c) => c,
            Toma::DeOtra(otra) => panic!("es de {otra:?}"),
        }
    }

    #[test]
    fn solo_hay_un_dueno_por_cualquier_camino() {
        let base = temporal("uno");
        let datos = base.join("datos");
        let primero = mia(&datos, "/A/Undaload.app");
        assert!(primero.firme());
        let atajo = base.join("atajo");
        std::os::unix::fs::symlink(&datos, &atajo).expect("enlace");
        for camino in [&datos, &atajo] {
            let Toma::DeOtra(otra) = tomar(camino, None).expect("tomar") else {
                panic!("dos dueños por {}", camino.display());
            };
            assert_eq!(otra.app.as_deref(), Some(Path::new("/A/Undaload.app")));
        }
        // Ni borrando lo de dentro ni cambiando la carpeta de nombre.
        std::fs::remove_dir_all(datos.join("en-uso")).expect("borrar");
        let mudada = base.join("mudada");
        std::fs::rename(&datos, &mudada).expect("mudar");
        assert!(matches!(tomar(&mudada, None), Ok(Toma::DeOtra(_))));
        drop(primero);
        mia(&mudada, "/B/Undaload.app");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_que_se_cierra_se_le_espera() {
        let base = temporal("cerrando");
        let primero = mia(&base, "/A/Undaload.app");
        primero.cerrando();
        let hilo = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(primero);
        });
        let desde = Instant::now();
        mia(&base, "/A/Undaload.app");
        assert!(desde.elapsed() >= Duration::from_millis(500));
        hilo.join().expect("hilo");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_que_los_toma_de_paso_se_le_espera_desde_el_principio() {
        let base = temporal("de-paso");
        let Ok(Toma::Mia(suyo)) = tomar_de_paso(&base, None) else {
            panic!("son de otro");
        };
        assert!(Quien::leer(&base).is_some_and(|q| q.cerrando));
        assert!(se_van_a_dejar(&base));
        let hilo = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(suyo);
        });
        mia(&base, "/A/Undaload.app");
        hilo.join().expect("hilo");
        assert!(Quien::leer(&base).is_some_and(|q| !q.cerrando));
        assert!(!se_van_a_dejar(&base), "ya no los tiene nadie");
        assert!(!los_tiene_alguien(&base));
        let abierta = mia(&base, "/A/Undaload.app");
        assert!(los_tiene_alguien(&base) && !se_van_a_dejar(&base));
        drop(abierta);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Lo que dejó escrito el de antes no se le atribuye a quien los tiene ahora.
    #[test]
    fn si_no_puede_decir_quien_es_no_vale_lo_del_anterior() {
        let base = temporal("sin-sitio");
        mia(&base, "/A/Undaload.app").cerrando();
        assert!(Quien::leer(&base).is_some_and(|q| q.cerrando));
        // Como con el disco lleno: no se puede escribir, y borrar sí.
        std::fs::create_dir(base.join(QUIEN).with_extension("nuevo")).expect("estorbo");
        let ahora = mia(&base, "/B/Undaload.app");
        assert!(Quien::leer(&base).is_none());
        let Ok(Toma::DeOtra(otra)) = tomar_o_contarlo(&base, None) else {
            panic!("dos dueños");
        };
        assert!(!otra.cerrando, "está abierta");
        drop(ahora);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Quien puede contarlo se entera antes de rendirse, y sabe que no es otra abierta.
    #[test]
    fn si_tarda_en_dejarlos_se_dice_que_los_va_a_dejar() {
        let base = temporal("tarda");
        let Ok(Toma::Mia(suyo)) = tomar_de_paso(&base, Some(Path::new("/A/Undaload.app"))) else {
            panic!("son de otro");
        };
        let desde = Instant::now();
        let Ok(Toma::DeOtra(otra)) = tomar_o_contarlo(&base, None) else {
            panic!("dos dueños");
        };
        assert!(desde.elapsed() < CERRANDOSE / 2 && otra.cerrando);
        drop(suyo);
        let abierta = mia(&base, "/A/Undaload.app");
        let Ok(Toma::DeOtra(otra)) = tomar_o_contarlo(&base, None) else {
            panic!("dos dueños");
        };
        assert!(!otra.cerrando, "esa se trae delante");
        drop(abierta);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn una_version_sin_este_cerrojo_tambien_cuenta() {
        let base = temporal("de-antes");
        std::fs::create_dir_all(base.join("sesion")).expect("carpeta");
        let suyo = File::create(base.join(DE_ANTES)).expect("archivo");
        suyo.lock().expect("cogido");
        assert!(matches!(tomar(&base, None), Ok(Toma::DeOtra(_))));
        drop(suyo);
        assert!(!Otra::default().traer_delante(), "no se sabe cuál es");
        mia(&base, "/A/Undaload.app");
        // El motor lo toma después: no puede haberse quedado cogido.
        let motor = File::open(base.join(DE_ANTES)).expect("archivo");
        assert!(motor.try_lock().is_ok());
        let _ = std::fs::remove_dir_all(base);
    }
}

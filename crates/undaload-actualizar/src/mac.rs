//! Lo que depende de macOS: el paquete `.app`, dónde está y cómo se copia, se cambia y se abre.

use std::ffi::OsString;
use std::hash::{BuildHasher as _, Hasher as _};
use std::io;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rune_update::macos::{bundle, receipt};
use rune_update::tx::macos::{self as cambio, DestDirLock};
use undaload_sistema::VersionMac;
use undaload_sistema::ajeno::Ajeno;

use crate::origen::MARCA;
use crate::registro::{Mudanza, Registro};
use crate::{NOMBRE, Reabrir, anotar, copia, secuencia};

/// Cómo se llama la copia de la app que se guarda por si hay que volver.
pub(crate) const ANTERIOR: &str = "anterior";

/// Por qué la app no puede ponerse al día donde está.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estorbo {
    /// macOS la abre desde una copia escondida y de solo lectura, porque no se ha movido desde que se
    /// descargó.
    SinColocar,
    /// Está en una imagen de disco.
    EnImagen,
    /// Su carpeta o ella misma son de otra persona.
    SinPermiso,
}

/// El `.app` en el que está `ejecutable`.
pub(crate) fn paquete_de(ejecutable: &Path) -> Option<PathBuf> {
    bundle::bundle_root_from_exe(ejecutable)
}

/// Una carpeta de esta persona en el mismo disco que `app`.
pub(crate) fn cerca_de(app: &Path, carpeta: &Path) -> PathBuf {
    receipt::resolve_stage_root(app, carpeta, NOMBRE)
}

/// Versión de un paquete, aunque no se llame `.app`.
pub(crate) fn version_de(paquete: &Path) -> Option<String> {
    paquete
        .is_dir()
        .then(|| bundle::bundle_info(paquete).ok())
        .flatten()
        .map(|info| info.version)
}

/// Identificador y versión que dice un paquete, sin lanzar nada para saberlo.
pub(crate) fn identidad(paquete: &Path) -> Option<(String, String)> {
    bundle::read_plist_identity(paquete).ok()
}

/// El macOS de este Mac, como lo dice él. No cambia sin reiniciar.
pub(crate) fn version_del_mac() -> String {
    static SUYA: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SUYA.get_or_init(|| {
        undaload_sistema::detectar_version().map_or_else(String::new, |v| v.to_string())
    })
    .clone()
}

/// El macOS que pide `paquete`, si es posterior al de este Mac. El ensayo no lo nota: su ejecutable arranca, y es macOS
/// quien no lo abre después, con la de antes ya cambiada.
pub(crate) fn pide_otro_macos(paquete: &Path) -> Option<String> {
    let pide = bundle::read_plist_string(
        &paquete.join("Contents/Info.plist"),
        "LSMinimumSystemVersion",
    )
    .ok()?;
    let este = VersionMac::parsear(&version_del_mac())?;
    (VersionMac::parsear(&pide)? > este).then_some(pide)
}

/// De qué copia dice ser `paquete`. Nada en la publicada.
pub(crate) fn marca(paquete: &Path) -> Option<String> {
    bundle::read_plist_string(&paquete.join("Contents/Info.plist"), "UndaloadCopia").ok()
}

/// Si `paquete` es la app `id`, pero en una copia distinta de la publicada.
pub(crate) fn es_otra_copia_de(paquete: &Path, id: &str) -> bool {
    marca(paquete).is_some() && identificador(paquete).is_some_and(|suyo| suyo == id)
}

/// Qué impide sustituir `app`, si algo lo hace.
pub(crate) fn estorbo(app: &Path) -> Option<Estorbo> {
    if app
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Some(Estorbo::SinColocar);
    }
    let padre = app.parent()?;
    let prueba = padre.join(format!(".undaload-prueba-{}", std::process::id()));
    match std::fs::File::create_new(&prueba) {
        Ok(_) => {
            let _ = std::fs::remove_file(prueba);
        }
        Err(e) if e.kind() == io::ErrorKind::ReadOnlyFilesystem => return Some(Estorbo::EnImagen),
        Err(_) => return Some(Estorbo::SinPermiso),
    }
    bundle::check_replaceable(app, "Undaload")
        .is_err()
        .then_some(Estorbo::SinPermiso)
}

/// Copia `app` en `destino`, entera o nada. En APFS no ocupa sitio. El destino no acaba en `.app` para
/// que macOS no la tome por otra Undaload con la que abrir enlaces.
pub(crate) fn clonar(app: &Path, destino: &Path) -> Result<(), String> {
    let provisional = destino.with_extension("nuevo");
    let hacer = || {
        copia::borrar(&provisional).map_err(|e| e.to_string())?;
        orden(
            Command::new("/bin/cp")
                .args(["-c", "-R", "-p"])
                .arg(app)
                .arg(&provisional),
        )?;
        copia::borrar(destino)
            .and_then(|()| std::fs::rename(&provisional, destino))
            .map_err(|e| e.to_string())
    };
    hacer().inspect_err(|_| {
        let _ = copia::borrar(&provisional);
    })
}

/// Una copia de una app en una carpeta recién hecha, solo de esta persona y con un nombre que nadie sabe de antemano. Lo que
/// se ejecuta o se instala es siempre una de estas, mirada después de copiarla: lo que haya en otro sitio lo puede cambiar
/// cualquier programa entre que se mira y se usa. Se borra sola; si se corta, la barre `rune-update` por su nombre.
pub(crate) struct Aparte {
    carpeta: PathBuf,
    pub(crate) app: PathBuf,
}

impl Aparte {
    /// Copia `app` en `raiz`, que tiene que ser del mismo disco que la instalada.
    pub(crate) fn copiar(app: &Path, raiz: &Path) -> Result<Self, String> {
        let azar = std::hash::RandomState::new().build_hasher().finish();
        let carpeta = raiz.join(format!("stage-{}-{azar:016x}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&carpeta)
            .map_err(|e| e.to_string())?;
        let nombre = app.file_name().ok_or("la app no tiene nombre")?;
        let suya = Self {
            app: carpeta.join(nombre),
            carpeta,
        };
        orden(
            Command::new("/bin/cp")
                .args(["-c", "-R", "-p"])
                .arg(app)
                .arg(&suya.app),
        )?;
        // De un enlace se copia el enlace: lo que vale es a donde lleva, y eso no es una copia.
        if !suya.app.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("no es una app".to_owned());
        }
        Ok(suya)
    }
}

impl Drop for Aparte {
    fn drop(&mut self) {
        let _ = copia::borrar(&self.carpeta);
    }
}

/// Lanza una Undaload sin prestarle lo que la persona ha permitido a esta: responde de sí misma. Si es de verdad tiene los
/// mismos permisos, que van con su firma; si en el último momento la han cambiado por otra cosa, no ha ganado nada.
pub(crate) fn lanzar(
    ejecutable: &Path,
    argumentos: &[OsString],
    entrada: Option<BorrowedFd<'_>>,
) -> io::Result<Ajeno> {
    let entorno: Vec<_> = std::env::vars_os().collect();
    let nada = std::fs::File::options().write(true).open("/dev/null")?;
    Ajeno::con_entrada(ejecutable, argumentos, &entorno, entrada, &nada)
}

/// Lo mismo, y que siga cuando esta se cierre: es quien cambia el paquete o vigila el estreno.
pub(crate) fn lanzar_y_que_siga(
    ejecutable: &Path,
    argumentos: &[OsString],
    entrada: Option<BorrowedFd<'_>>,
) -> io::Result<Ajeno> {
    undaload_sistema::ajeno::que_siga(|| lanzar(ejecutable, argumentos, entrada))
}

/// Con qué recuerda macOS lo que se le permite a la app. Vale su ruta o, con un `+` delante, el número de un proceso.
pub(crate) fn requisito(cual: &Path) -> Option<String> {
    let salida = Command::new("/usr/bin/codesign")
        .args(["-d", "-r-"])
        .arg(cual)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .find_map(|l| l.split_once("designated => "))
        .map(|(_, requisito)| requisito.to_owned())
}

fn orden(cual: &mut Command) -> Result<(), String> {
    let salida = cual
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if salida.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&salida.stderr).trim().to_owned())
    }
}

/// A quién se cree, además de a las claves: a lo firmado con los certificados que admite la firma de este proceso. Que una
/// firma esté bien no dice nada, porque sin certificado la hace cualquiera. Nada si este mismo va sin él: entonces no hay
/// con qué comparar, y ni se instala ni se lanza ninguna otra app.
///
/// Se lee del proceso en marcha, y no de su archivo, que otro puede haber cambiado: es lo que dice el `+`, que no sale en el
/// manual. Sin él, `codesign` contesta con lo que haya ahora en su ruta.
pub(crate) fn los_mios() -> Option<&'static str> {
    static MIO: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    MIO.get_or_init(|| {
        requisito(Path::new(&format!("+{}", std::process::id())))
            // Sin certificado, el requisito es la huella de esta compilación.
            .filter(|r| r.contains("certificate "))
    })
    .as_deref()
}

/// ¿Está ese proceso firmado como este?
fn es_de_los_mios(proceso: u32) -> bool {
    los_mios().is_some_and(|mios| {
        orden(
            Command::new("/usr/bin/codesign")
                .args(["--verify", &format!("-R={mios}")])
                .arg(proceso.to_string()),
        )
        .is_ok()
    })
}

/// ¿Lo que se le ha pedido a este proceso viene de otra Undaload? Lanzado desde la Terminal responde ella por él, y no una Undaload:
/// tampoco gana nada, y así lo ensaya `scripts/publicar.sh`.
pub(crate) fn lo_pide_una_de_las_mias() -> bool {
    use undaload_sistema::ajeno::{quien_me_lanza, quien_responde};
    !quien_responde().is_none_or(|q| q == std::process::id() || es_de_los_mios(q))
        || quien_me_lanza().is_some_and(es_de_los_mios)
}

/// ¿Es `app` una Undaload de esta misma copia, firmada por quien firma esta y sin nada tocado, tampoco por dentro?
///
/// # Errors
/// Con lo que falla, para el diario.
pub(crate) fn es_de_las_mias(app: &Path) -> Result<(), String> {
    let mios = los_mios().ok_or("esta copia va sin certificado: no hay con qué comparar")?;
    // Las dos copias comparten un certificado.
    if marca(app).as_deref() != MARCA {
        return Err("es de otra copia de Undaload".to_owned());
    }
    orden(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(format!("-R={mios}"))
            .arg(app),
    )
}

/// ¿Cambia este disco una carpeta por otra de un solo paso? En APFS, sí. En Mac OS Plus y en ExFAT, no: hay un momento
/// en que la app no está.
pub(crate) fn de_un_paso(carpeta: &Path) -> bool {
    let prueba = |n| carpeta.join(format!(".undaload-paso-{}-{n}", std::process::id()));
    let (una, otra) = (prueba(1), prueba(2));
    let puestas = std::fs::write(&una, b"").and_then(|()| std::fs::write(&otra, b""));
    // Si no se puede ni escribir, lo dirá quien haga el cambio.
    let vale = puestas.is_err() || cambio::renamex_swap(&una, &otra).is_ok();
    for resto in [una, otra] {
        let _ = std::fs::remove_file(resto);
    }
    vale
}

/// Pone `nueva` en el sitio de `app` en un disco que no lo hace de un paso. La de antes se aparta a la vista y con su
/// versión en el nombre, «Undaload 0.66.0.app»: si se corta ahí, es la que la persona encuentra, y al abrirla vuelve a su
/// sitio sola con [`acabar_la_mudanza`]. Quien llama tiene el turno de `app`. Con `vale` se mira lo ya puesto: si no, vuelve
/// la que estaba.
fn mudar(registro: &Path, nueva: &Path, app: &Path, vale: Vale) -> Result<(), String> {
    let dicho = |e: io::Error| e.to_string();
    let suya = version_de(app).ok_or("no se entiende la app que hay")?;
    let carpeta = app.parent().ok_or("la app no está en ninguna carpeta")?;
    let nombre = app.file_stem().unwrap_or_default().to_string_lossy();
    let aparte = std::iter::once(String::new())
        .chain((2..100).map(|n| format!(" ({n})")))
        .map(|n| carpeta.join(format!("{nombre} {suya}{n}.app")))
        .find(|a| a.symlink_metadata().is_err())
        .ok_or("no hay dónde apartar la de antes")?;
    // Primero, entera en este disco. Con estos nombres, lo que deje un corte lo barre `rune-update` al abrir.
    let entrando = escondida(app, "incoming");
    cambio::move_bundle(nueva, &entrando).map_err(dicho)?;
    let dejar = |motivo: String| {
        let _ = cambio::move_bundle(&entrando, nueva);
        motivo
    };
    copia::al_disco(&entrando).map_err(|e| dejar(e.to_string()))?;
    let mudanza = Mudanza {
        sitio: app.to_path_buf(),
        aparte: aparte.clone(),
    };
    Registro::cambiar(registro, |r| r.mudanza = Some(mudanza)).map_err(|e| dejar(e.to_string()))?;
    let hecho = std::fs::rename(app, &aparte).map_err(dicho).and_then(|()| {
        std::fs::rename(&entrando, app)
            .map_err(dicho)
            .and_then(|()| {
                vale(app).inspect_err(|_| {
                    let _ = std::fs::rename(app, &entrando);
                })
            })
            .inspect_err(|_| {
                let _ = std::fs::rename(&aparte, app);
            })
    });
    let _ = std::fs::File::open(carpeta).and_then(|c| c.sync_all());
    if let Err(e) = hecho {
        // Si la de antes no ha podido volver, sigue apuntado: lo hace ella al abrirse.
        if version_de(app).is_some() {
            let _ = Registro::cambiar(registro, |r| r.mudanza = None);
        }
        return Err(dejar(e));
    }
    tirar_la_apartada(app, &aparte);
    let _ = Registro::cambiar(registro, |r| r.mudanza = None);
    Ok(())
}

/// Que macOS sepa qué app hay ahora ahí.
pub(crate) fn dar_de_alta(app: &Path) {
    let _ = cambio::ls_register_url(app);
}

/// Con qué se reconoce una app firmada: la huella de su ejecutable y de todo lo que él sella.
pub(crate) fn huella_de_la_firma(app: &Path) -> Option<String> {
    let salida = Command::new("/usr/bin/codesign")
        .args(["-d", "-vvv"])
        .arg(app)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&salida.stderr)
        .lines()
        .find_map(|l| l.strip_prefix("CDHash="))
        .map(str::to_owned)
}

/// Un nombre junto a `app` que no se ve en el Finder.
fn escondida(app: &Path, para: &str) -> PathBuf {
    let nombre = app.file_name().unwrap_or_default().to_string_lossy();
    app.with_file_name(format!(".{nombre}.{para}-{}-0", std::process::id()))
}

/// Primero se quita de la vista: a medio borrar no la puede abrir nadie.
fn tirar_la_apartada(app: &Path, aparte: &Path) {
    let fuera = escondida(app, "previous");
    let _ = std::fs::rename(aparte, &fuera).and_then(|()| copia::borrar(&fuera));
}

/// Acaba un cambio que se quedó a medias. Si este proceso es la que estaba apartada, dice dónde hay que abrir la app.
pub(crate) fn acabar_la_mudanza(m: &Mudanza, esta: &Path) -> Option<PathBuf> {
    // Lo escribe la propia app, pero de aquí salen carpetas que se mueven y se borran.
    let nombre = |ruta: &Path| Some(ruta.file_stem()?.to_str()?.to_owned());
    let vecinas = m.sitio.parent() == m.aparte.parent()
        && undaload_sistema::es_app(&m.sitio)
        && undaload_sistema::es_app(&m.aparte)
        && nombre(&m.sitio)
            .zip(nombre(&m.aparte))
            .is_some_and(|(s, a)| a.starts_with(&format!("{s} ")));
    let suya = identidad(esta).map(|(id, _)| id);
    let es_nuestra = |app: &Path| suya.is_some() && identidad(app).map(|(id, _)| id) == suya;
    if !vecinas || !es_nuestra(&m.aparte) {
        return None;
    }
    if m.sitio.symlink_metadata().is_err() {
        if let Err(e) = std::fs::rename(&m.aparte, &m.sitio) {
            anotar(format_args!("la app no ha podido volver a su sitio: {e}"));
            return None;
        }
        anotar("la app ha vuelto a su sitio después de un corte");
        return (esta == m.aparte).then(|| m.sitio.clone());
    }
    if !es_nuestra(&m.sitio) {
        return None;
    }
    if esta == m.aparte {
        // Está la nueva: se sigue en ella, que tirará esta.
        return Some(m.sitio.clone());
    }
    tirar_la_apartada(&m.sitio, &m.aparte);
    None
}

/// Qué se le pide a la que se pone: [`es_de_las_mias`], menos en las pruebas de aquí, que no firman.
type Vale = fn(&Path) -> Result<(), String>;

/// Pone `nueva` en el sitio de `app` y borra la que había. `registro` es la carpeta donde se apunta si no se puede de un paso.
///
/// Se mira después de ponerla, además de antes: entre mirar y mover, otro programa puede parar a este todo lo que quiera y
/// cambiar lo ya mirado. Si no vale, vuelve la que estaba.
pub(crate) fn poner(registro: &Path, nueva: &Path, app: &Path) -> Result<(), String> {
    poner_si(registro, nueva, app, es_de_las_mias)
}

fn poner_si(registro: &Path, nueva: &Path, app: &Path, vale: Vale) -> Result<(), String> {
    version_de(nueva).ok_or("la copia no está entera")?;
    let _turno = DestDirLock::acquire(app, true).map_err(|e| e.to_string())?;
    if !app.parent().is_some_and(de_un_paso) {
        mudar(registro, nueva, app, vale)?;
        dar_de_alta(app);
        return Ok(());
    }
    let hecho = cambio::swap(app, nueva).map_err(|e| e.to_string())?;
    if let Err(motivo) = vale(app) {
        cambio::rollback(&hecho)
            .map_err(|e| format!("{motivo}; y no ha vuelto la de antes: {e}"))?;
        return Err(motivo);
    }
    // Si no se puede borrar la otra, la barre el próximo arranque.
    let _ = cambio::commit(&hecho);
    Ok(())
}

pub(crate) fn abrir(app: &Path, ejecutable: &Path, como: Reabrir, sin_ventana: bool) {
    let mut lanzar = match como {
        Reabrir::Sistema => {
            let mut lanzar = Command::new("/usr/bin/open");
            if sin_ventana {
                lanzar.arg("-g");
            }
            lanzar.arg(app);
            lanzar
        }
        Reabrir::Directo => Command::new(app.join(ejecutable)),
    };
    let lanzada = lanzar
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(e) = lanzada {
        anotar(format_args!("no se pudo abrir la app: {e}"));
    }
}

/// Abre `app` para que siga ella en vez de este proceso, que tiene que terminar.
pub(crate) fn dar_paso(app: &Path, ejecutable: &Path, como: Reabrir) {
    match como {
        // Antes de que termine, macOS traería delante a este.
        Reabrir::Sistema => {
            if let Err(e) = abrir_al_terminar(app) {
                anotar(e);
            }
        }
        Reabrir::Directo => abrir(app, ejecutable, como, false),
    }
}

/// La cuenta del Mac con la que corre este proceso.
pub(crate) fn esta_cuenta() -> u32 {
    receipt::current_euid()
}

/// Si una cuenta del Mac que no es `yo` tiene abierto este mismo ejecutable: cambiárselo por debajo la dejaría a medias.
pub(crate) fn abierta_en_otra_cuenta(ejecutable: &Path, yo: u32) -> bool {
    procesos().is_some_and(|p| de_otra_cuenta(&p, yo, ejecutable))
}

/// De quién es cada proceso y cuál es.
fn procesos() -> Option<String> {
    let salida = Command::new("/bin/ps")
        .args(["-axww", "-o", "pid=,uid=,comm="])
        // Abierta desde el Finder no hay idioma puesto, y entonces «ú» sale como «M-CM-:».
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&salida.stdout).into_owned())
}

fn de_otra_cuenta(procesos: &str, yo: u32, ejecutable: &Path) -> bool {
    let este = std::process::id();
    // La misma ruta se puede escribir de varias formas: la tilde junta o aparte, y con mayúsculas o sin ellas.
    let es_el_mismo = |ruta: &Path| {
        ruta == ejecutable
            || ruta.file_name() == ejecutable.file_name()
                && receipt::file_id(ruta).is_some_and(|id| receipt::file_id(ejecutable) == Some(id))
    };
    procesos.lines().any(|linea| {
        let suyo = || {
            let (pid, resto) = linea.trim_start().split_once(' ')?;
            let (cuenta, ruta) = resto.trim_start().split_once(' ')?;
            let otra = pid.parse() != Ok(este) && cuenta.parse() != Ok(yo);
            Some(otra && es_el_mismo(Path::new(ruta.trim())))
        };
        suyo().unwrap_or_default()
    })
}

const HAY_OTRA: &str =
    "En Aplicaciones ya hay otra Undaload. Arrastra esta encima para sustituirla";

/// Lleva `app` a Aplicaciones, donde sí puede ponerse al día, y la abre desde allí en cuanto termine este
/// proceso. Si no hay permiso, a la carpeta Aplicaciones de la persona.
///
/// # Errors
/// Con lo que hay que contarle a la persona.
pub fn pasar_a_aplicaciones(app: &Path, casa: &Path) -> Result<PathBuf, String> {
    let comun = Path::new("/Applications");
    let carpeta = if bundle::probe_writable_dir(comun).is_ok() {
        comun.to_path_buf()
    } else {
        casa.join("Applications")
    };
    let destino = colocar(app, &carpeta)?;
    // La que ya hubiera allí puede ser de cualquiera. Una copia sin certificado no tiene con qué saberlo.
    if los_mios().is_some() && es_de_las_mias(&destino).is_err() {
        return Err(HAY_OTRA.to_owned());
    }
    abrir_al_terminar(&destino)?;
    Ok(destino)
}

/// Otra como `app` y posterior a ella, en las Aplicaciones del Mac o en las de la persona. La más nueva, si hay varias. Como
/// se va a abrir sola, tiene que estar firmada por quien firma esta.
#[must_use]
pub fn otra_mas_nueva(app: &Path, casa: &Path) -> Option<PathBuf> {
    mas_nueva_en(
        app,
        &[PathBuf::from("/Applications"), casa.join("Applications")],
        |otra| es_de_las_mias(otra).is_ok(),
    )
}

fn mas_nueva_en(app: &Path, carpetas: &[PathBuf], vale: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let (suya, mia) = identidad(app)?;
    let mia = secuencia(&mia)?;
    carpetas
        .iter()
        .filter_map(|c| std::fs::read_dir(c).ok())
        .flat_map(|dentro| dentro.flatten().map(|e| e.path()))
        .filter(|otra| undaload_sistema::es_app(otra))
        .filter_map(|otra| {
            let (id, version) = identidad(&otra)?;
            let version = secuencia(&version)?;
            // Ni la publicada por la de este Mac, ni al revés: no llevan lo mismo.
            let vale = id == suya && version > mia && marca(&otra) == marca(app);
            vale.then_some((version, otra))
        })
        .filter(|(_, otra)| vale(otra))
        .max()
        .map(|(_, otra)| otra)
}

/// Abre esa app en cuanto termine este proceso.
///
/// # Errors
/// Con lo que hay que contarle a la persona.
pub fn abrir_al_terminar(app: &Path) -> Result<(), String> {
    let esperar_y_abrir =
        r#"while /bin/kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; done; exec /usr/bin/open "$2""#;
    Command::new("/bin/sh")
        .args(["-c", esperar_y_abrir, "sh", &std::process::id().to_string()])
        .arg(app)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|_| "Ya está en Aplicaciones, pero no he podido abrirla desde allí".to_owned())
}

fn colocar(app: &Path, carpeta: &Path) -> Result<PathBuf, String> {
    let destino = carpeta.join(app.file_name().ok_or("No encuentro la app")?);
    if destino.exists() {
        // Puede ser la de siempre, con esta abierta sin querer: no se pisa nada.
        return match (version_de(&destino), version_de(app)) {
            (Some(suya), Some(esta))
                if crate::secuencia(&suya) >= crate::secuencia(&esta)
                    && identificador(&destino) == identificador(app) =>
            {
                Ok(destino)
            }
            _ => Err(HAY_OTRA.to_owned()),
        };
    }
    std::fs::create_dir_all(carpeta).map_err(|_| "No puedo escribir en Aplicaciones".to_owned())?;
    clonar(app, &destino).map_err(|e| {
        anotar(format_args!("no se pudo llevar a Aplicaciones: {e}"));
        "No he podido copiarla en Aplicaciones".to_owned()
    })?;
    // La persona ya la abrió y macOS ya le preguntó: con la marca puesta seguiría escondiéndola.
    let _ = orden(
        Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&destino),
    );
    Ok(destino)
}

fn identificador(app: &Path) -> Option<String> {
    bundle::bundle_info(app).ok().map(|info| info.id)
}

#[cfg(test)]
mod pruebas {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::pruebas::temporal;

    #[test]
    fn solo_cuenta_la_misma_app_en_otra_cuenta() {
        let exe = Path::new("/Applications/Undaload.app/Contents/MacOS/undaload");
        let linea = |uid: u32| format!("  1  0 /sbin/launchd\n 77  {uid} {}\n", exe.display());
        assert!(de_otra_cuenta(&linea(502), 501, exe));
        assert!(!de_otra_cuenta(&linea(501), 501, exe));
        assert!(!de_otra_cuenta(" 77  502 /usr/bin/otra cosa\n", 501, exe));
        assert!(!abierta_en_otra_cuenta(
            &std::env::current_exe().expect("exe"),
            esta_cuenta()
        ));
    }

    /// El Finder da la tilde aparte y quien la escribe la da junta; y `ps`, sin idioma puesto, ni una ni otra.
    #[test]
    fn con_tildes_en_la_ruta_tambien_se_sabe_quien_la_tiene_abierta() {
        let t = temporal("tildes");
        let (junta, aparte) = ("Pr\u{fa}eba.app", "Pru\u{301}eba.app");
        std::fs::create_dir_all(t.join(junta)).expect("carpeta");
        let programa = t.join(junta).join("dormir");
        std::fs::copy("/bin/sleep", &programa).expect("programa");
        let firmado = Command::new("/usr/bin/codesign")
            .args(["-f", "-s", "-"])
            .arg(&programa)
            .output();
        assert!(firmado.expect("codesign").status.success());
        let mut abierto = Command::new(&programa).arg("30").spawn().expect("abre");
        let limite = Instant::now() + Duration::from_secs(10);
        let ve = || {
            let de_otra = |p: String| de_otra_cuenta(&p, u32::MAX, &t.join(aparte).join("dormir"));
            procesos().is_some_and(de_otra)
        };
        while !ve() && Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(50));
        }
        let visto = ve();
        abierto.kill().expect("cerrar");
        abierto.wait().expect("fin");
        assert!(visto, "no la reconoce");
        let _ = std::fs::remove_dir_all(t);
    }

    fn paquete(donde: &Path, id: &str, version: &str) {
        std::fs::create_dir_all(donde.join("Contents/MacOS")).expect("carpeta");
        let plist = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>{id}</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
        );
        std::fs::write(donde.join("Contents/Info.plist"), plist).expect("plist");
    }

    #[test]
    fn se_encuentra_la_mas_nueva_y_no_la_de_otro() {
        let t = temporal("mas-nueva");
        let (una, otra) = (t.join("una"), t.join("otra"));
        let esta = una.join("Undaload.app");
        paquete(&esta, "a", "0.66.0");
        let busca = || {
            let carpetas = [una.clone(), otra.clone(), t.join("no-hay")];
            // La más nueva de todas no está firmada por quien debe.
            mas_nueva_en(&esta, &carpetas, |a| !a.ends_with("Falsa.app"))
        };
        assert_eq!(busca(), None);
        paquete(&otra.join("Vieja.app"), "a", "0.65.0");
        paquete(&otra.join("Ajena.app"), "b", "9.0.0");
        paquete(&otra.join("Falsa.app"), "a", "9.0.0");
        assert_eq!(busca(), None);
        paquete(&otra.join("Undaload.app"), "a", "0.67.0");
        paquete(&una.join("Undaload 2.app"), "a", "0.68.0");
        assert_eq!(busca(), Some(una.join("Undaload 2.app")));
        let _ = std::fs::remove_dir_all(t);
    }

    /// En cada punto en que se puede cortar queda una entera a la vista, y al abrirla acaba todo en su sitio.
    #[test]
    fn un_cambio_en_dos_pasos_cortado_se_acaba_solo() {
        let t = temporal("mudanza");
        let (app, aparte) = (t.join("Undaload.app"), t.join("Undaload 0.1.0.app"));
        let registro = t.join("registro");
        let m = Mudanza {
            sitio: app.clone(),
            aparte: aparte.clone(),
        };
        let a_la_vista = || {
            let dentro = std::fs::read_dir(&t).expect("carpeta").flatten();
            let mut apps: Vec<_> = dentro
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| undaload_sistema::es_app(Path::new(n)))
                .collect();
            apps.sort();
            apps
        };
        // Sin cortes.
        paquete(&app, "a", "0.1.0");
        paquete(&t.join("nueva"), "a", "0.2.0");
        mudar(&registro, &t.join("nueva"), &app, |_| Ok(())).expect("cambiada");
        assert_eq!(version_de(&app).as_deref(), Some("0.2.0"));
        assert_eq!(Registro::leer(&registro).mudanza, None);
        // Entre los dos pasos: solo está la de antes, apartada.
        std::fs::remove_dir_all(&app).expect("fuera");
        paquete(&aparte, "a", "0.1.0");
        assert_eq!(acabar_la_mudanza(&m, &aparte), Some(app.clone()));
        assert_eq!(version_de(&app).as_deref(), Some("0.1.0"));
        // Con la nueva puesta y la de antes sin tirar: se abra la que se abra, sigue la nueva.
        std::fs::remove_dir_all(&app).expect("fuera");
        paquete(&app, "a", "0.2.0");
        paquete(&aparte, "a", "0.1.0");
        assert_eq!(acabar_la_mudanza(&m, &aparte), Some(app.clone()));
        assert_eq!(acabar_la_mudanza(&m, &app), None);
        assert_eq!(version_de(&app).as_deref(), Some("0.2.0"));
        assert_eq!(a_la_vista(), ["Undaload.app"]);
        // Lo que no es suyo no se toca, lo diga quien lo diga.
        paquete(&aparte, "otra", "0.1.0");
        assert_eq!(acabar_la_mudanza(&m, &app), None);
        assert!(aparte.exists());
        let _ = std::fs::remove_dir_all(t);
    }

    /// Se mira lo ya puesto: si no vale vuelve la que estaba, de un paso o de dos.
    #[test]
    fn si_lo_puesto_no_vale_vuelve_la_que_estaba() {
        let t = temporal("no-vale");
        let (app, nueva, registro) = (t.join("Undaload.app"), t.join("nueva"), t.join("registro"));
        let no: Vale = |puesta| {
            assert_eq!(
                version_de(puesta).as_deref(),
                Some("0.2.0"),
                "se mira ya puesta"
            );
            Err("de otro".to_owned())
        };
        paquete(&app, "a", "0.1.0");
        for de_un_paso in [true, false] {
            paquete(&nueva, "a", "0.2.0");
            let hecho = if de_un_paso {
                poner_si(&registro, &nueva, &app, no)
            } else {
                mudar(&registro, &nueva, &app, no)
            };
            assert_eq!(hecho, Err("de otro".to_owned()), "{de_un_paso}");
            assert_eq!(version_de(&app).as_deref(), Some("0.1.0"), "{de_un_paso}");
            assert!(Registro::leer(&registro).mudanza.is_none());
            let apps = std::fs::read_dir(&t).expect("carpeta").flatten();
            let apps = apps.filter(|e| e.file_name().to_string_lossy().contains(".app"));
            assert_eq!(apps.count(), 1, "deja restos: {de_un_paso}");
        }
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn se_coloca_sin_pisar_otra() {
        let t = temporal("colocar");
        let (aqui, alli) = (t.join("bajada/Undaload.app"), t.join("Aplicaciones"));
        paquete(&aqui, "a", "0.2.0");
        let _ = Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0083;0;Safari;"])
            .arg(&aqui)
            .status();
        let puesta = colocar(&aqui, &alli).expect("colocada");
        assert_eq!(version_de(&puesta).as_deref(), Some("0.2.0"));
        let marcas = Command::new("/usr/bin/xattr").arg(&puesta).output();
        let marcas = String::from_utf8(marcas.expect("xattr").stdout).expect("texto");
        assert!(!marcas.contains("quarantine"), "{marcas}");
        // La misma, o una posterior: se abre la que hay.
        assert_eq!(colocar(&aqui, &alli), Ok(puesta.clone()));
        for (id, version) in [("a", "0.1.0"), ("otra", "9.0.0")] {
            paquete(&puesta, id, version);
            assert!(colocar(&aqui, &alli).is_err(), "{id} {version}");
            assert_eq!(version_de(&puesta).as_deref(), Some(version), "no se pisa");
        }
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn dice_que_impide_sustituirla() {
        let t = temporal("estorbo");
        let escondida = t.join("AppTranslocation/X/d/Undaload.app");
        std::fs::create_dir_all(&escondida).expect("carpeta");
        assert_eq!(estorbo(&escondida), Some(Estorbo::SinColocar));
        let app = t.join("Undaload.app");
        std::fs::create_dir_all(&app).expect("carpeta");
        assert_eq!(estorbo(&app), None);
        let cerrada = std::os::unix::fs::PermissionsExt::from_mode(0o555);
        std::fs::set_permissions(&t, cerrada).expect("permisos");
        assert_eq!(estorbo(&app), Some(Estorbo::SinPermiso));
        let abierta = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&t, abierta).expect("permisos");
        let _ = std::fs::remove_dir_all(t);
    }
}

//! La red común: lo que no tiene lector propio lo prepara la vista previa de macOS, y se ve aquí dentro.
//!
//! `qlmanage` solo sabe enseñar lo que lleva un generador de los de siempre. Lo que enseña la extensión de una app no lo
//! sabe arrancar: aborta, y macOS le decía a la persona que se había cerrado inesperadamente. Por eso solo se le da lo
//! de [`CON_GENERADOR`], y va [`Vigilado`]: si aun así se cae, no se entera nadie más que nosotros.
//!
//! Va en dos procesos, cada uno con su plazo. `qlmanage` lee el documento encerrado por el propio macOS, que no le
//! deja red ni más archivos que el suyo, y deja una página web o un PDF en una carpeta nuestra. No cabe en nuestra
//! caja: él pone la suya, y macOS no deja poner dos. Si es una página, otro proceso, este sí en nuestra caja, la pasa
//! a PDF con WebKit sin guiones y sin nada que no esté en esa carpeta. Lo que sale es tan de fuera como lo que
//! entró: se devuelve abierto, para dárselo a un [`crate::Taller`].

use std::ffi::OsStr;
use std::fs::{DirBuilder, File};
use std::io::{Read as _, Seek as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use undaload_sistema::caja::{Caja, Permisos};
use undaload_sistema::callado::{Va, Vigilado};

use crate::mensajes::Fallo;
use crate::taller::{Lanzador, ocupa};

mod escena;
mod imprimir;

/// Argumento con el que se arranca el que acaba lo que empezó macOS. Detrás va qué hace.
pub(crate) const ARGUMENTO: &str = "--previa";
const A_PDF: &str = "pdf";
const A_MALLA: &str = "malla";
/// Cómo se llama lo que deja, en la única carpeta en la que escribe.
const HECHO: &str = "hecho.obj";
/// Escenas que lee Model I/O, de macOS: USD, que no se parece a ninguna otra, y Alembic.
const ESCENAS: [&str; 5] = ["usdz", "usd", "usda", "usdc", "abc"];
const VISTA_RAPIDA: &str = "/usr/bin/qlmanage";
/// Lo que macOS enseña con un generador suyo de `/System/Library/QuickLook`: Office, iWork, texto con formato,
/// calendarios, tarjetas de visita, certificados, letras,
/// recortes e Illustrator.
const CON_GENERADOR: [&str; 54] = [
    "doc",
    "docx",
    "docm",
    "dot",
    "dotx",
    "dotm",
    "xls",
    "xlsx",
    "xlsm",
    "xlt",
    "xltx",
    "xltm",
    "ppt",
    "pptx",
    "pptm",
    "pps",
    "ppsx",
    "ppsm",
    "pot",
    "potx",
    "potm",
    "csv",
    "key",
    "kth",
    "numbers",
    "nmbtemplate",
    "pages",
    "template",
    "rtf",
    "odt",
    "plist",
    "webarchive",
    "html",
    "htm",
    "xhtml",
    "ics",
    "vcs",
    "vcf",
    "cer",
    "crt",
    "der",
    "pem",
    "p12",
    "pfx",
    "ai",
    "pdf",
    "ttf",
    "otf",
    "ttc",
    "dfont",
    "webloc",
    "inetloc",
    "textclipping",
    "pictclipping",
];
/// Lo más que ocupa lo que se le da.
const MAX_ENTRA: u64 = 1 << 30;
/// Lo más que puede dejar escrito.
const MAX_SALE: u64 = 1 << 30;
const MAX_PIEZAS: usize = 20_000;
/// Memoria de cada proceso.
const MEMORIA: u64 = 2 << 30;
const PLAZO: Duration = Duration::from_secs(30);
const VISTAZO: Duration = Duration::from_millis(40);

/// Abre algo que ha dejado otro proceso. Si es un enlace, no: quien trata archivos de fuera podría dejar uno hacia
/// cualquier cosa de la persona, y quien lo abre es la app, que sí llega a ellas.
fn abrir_dejado(ruta: &Path) -> Result<File, Fallo> {
    let archivo = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(ruta)
        .map_err(|_| Fallo::Desconocido)?;
    let datos = archivo.metadata().map_err(|_| Fallo::Desconocido)?;
    if datos.is_file() && datos.len() <= MAX_SALE {
        Ok(archivo)
    } else {
        Err(Fallo::Desconocido)
    }
}

fn leer_dejado(ruta: &Path) -> Result<Vec<u8>, Fallo> {
    let mut b = Vec::new();
    abrir_dejado(ruta)?
        .take(MAX_SALE)
        .read_to_end(&mut b)
        .map_err(|_| Fallo::Danado)?;
    Ok(b)
}

/// Una carpeta solo nuestra que se va al soltarla.
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva() -> std::io::Result<Self> {
        static VAN: AtomicU64 = AtomicU64::new(0);
        let ruta = std::env::temp_dir().canonicalize()?.join(format!(
            "undaload-previa-{}-{}",
            std::process::id(),
            VAN.fetch_add(1, Ordering::Relaxed)
        ));
        let mut hacer = DirBuilder::new();
        hacer.mode(0o700);
        hacer.create(&ruta)?;
        let suya = Self(ruta);
        for dentro in ["entra", "sale", "reglas"] {
            hacer.create(suya.0.join(dentro))?;
        }
        Ok(suya)
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Un proceso que hace un encargo.
trait Encargado {
    fn pid(&self) -> libc::pid_t;
    fn como_va(&mut self) -> Va;
}

impl Encargado for Vigilado {
    fn pid(&self) -> libc::pid_t {
        Self::pid(self)
    }

    fn como_va(&mut self) -> Va {
        Self::como_va(self)
    }
}

/// Uno de los nuestros, que se cae callado. No sobrevive a quien lo lanzó.
struct Atado(Child);

impl Encargado for Atado {
    fn pid(&self) -> libc::pid_t {
        self.0.id() as libc::pid_t
    }

    fn como_va(&mut self) -> Va {
        match self.0.try_wait() {
            Ok(Some(fin)) => Va::Acabo(fin.success()),
            Ok(None) => Va::Sigue,
            Err(_) => Va::Cayo,
        }
    }
}

impl Drop for Atado {
    fn drop(&mut self) {
        // SAFETY: es el grupo que se creó para él, y aún no se ha recogido.
        unsafe { libc::killpg(self.0.id() as libc::pid_t, libc::SIGKILL) };
        let _ = self.0.wait();
    }
}

/// Lo que ocupa una carpeta, sin seguir enlaces.
fn lleno(carpeta: &Path) -> bool {
    let mut pendientes = vec![carpeta.to_owned()];
    let (mut suma, mut piezas) = (0, 0);
    while let Some(esta) = pendientes.pop() {
        for e in std::fs::read_dir(esta).into_iter().flatten().flatten() {
            let Ok(datos) = e.metadata() else { continue };
            piezas += 1;
            suma += datos.len();
            if datos.is_dir() {
                pendientes.push(e.path());
            }
            if suma > MAX_SALE || piezas > MAX_PIEZAS {
                return true;
            }
        }
    }
    false
}

/// Espera a que acabe, sin dejarle pasarse de tiempo, de memoria ni de disco.
fn vigilar(mut proceso: impl Encargado, sale: &Path) -> Result<bool, Fallo> {
    let limite = Instant::now() + PLAZO;
    loop {
        match proceso.como_va() {
            Va::Acabo(bien) => return Ok(bien),
            Va::Cayo => return Err(Fallo::LoTumba),
            Va::Sigue => {}
        }
        if Instant::now() > limite {
            return Err(Fallo::Tarda);
        }
        if ocupa(proceso.pid()).is_some_and(|m| m > MEMORIA) || lleno(sale) {
            return Err(Fallo::Demasiado);
        }
        std::thread::sleep(VISTAZO);
    }
}

/// La extensión, que es lo que le dice a macOS qué es. Solo letras y cifras.
fn extension(nombre: &str) -> Option<String> {
    let suya = Path::new(nombre)
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    let bien = (1..=12).contains(&suya.len()) && suya.bytes().all(|b| b.is_ascii_alphanumeric());
    bien.then_some(suya)
}

/// Lo que enseña macOS de un archivo, ya abierto: un PDF, una imagen o, de una escena, un OBJ, que hay que darle al
/// taller con un nombre que acabe así. Espera a que acabe: fuera del hilo de la interfaz.
///
/// # Errors
/// [`Fallo::Desconocido`] si macOS no sabe enseñarlo, y lo que pase si tarda, se hincha o no arranca.
pub fn vista_previa(lanzador: &Lanzador, archivo: &File, nombre: &str) -> Result<File, Fallo> {
    let extension = extension(nombre).ok_or(Fallo::Desconocido)?;
    let es_escena = ESCENAS.contains(&extension.as_str());
    let la_sabe = CON_GENERADOR.contains(&extension.as_str())
        && undaload_sistema::desarrollo::con_vista_rapida();
    if !es_escena && !la_sabe {
        return Err(Fallo::Desconocido);
    }
    let sin_taller = |e: std::io::Error| Fallo::SinTaller(e.to_string());
    if archivo.metadata().map_err(|_| Fallo::Danado)?.len() > MAX_ENTRA {
        return Err(Fallo::Demasiado);
    }
    let carpeta = Carpeta::nueva().map_err(sin_taller)?;
    // Con otro nombre y a solas: ni el suyo ni sus vecinos le importan a quien lo lee.
    let documento = carpeta
        .0
        .join("entra")
        .join(format!("documento.{extension}"));
    let mut origen = archivo.try_clone().map_err(|_| Fallo::Danado)?;
    origen.rewind().map_err(|_| Fallo::Danado)?;
    let mut copia = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&documento)
        .map_err(sin_taller)?;
    std::io::copy(&mut origen.take(MAX_ENTRA), &mut copia).map_err(|_| Fallo::Danado)?;
    drop(copia);
    if es_escena {
        return aparte(lanzador, &carpeta, A_MALLA, &documento);
    }
    let sale = carpeta.0.join("sale");
    let casa = std::env::var_os("HOME").unwrap_or_default();
    let temporal = std::env::temp_dir();
    let proceso = Vigilado::nuevo(
        Path::new(VISTA_RAPIDA),
        &[
            OsStr::new("-p"),
            OsStr::new("-o"),
            sale.as_os_str(),
            documento.as_os_str(),
        ],
        &[
            ("HOME", &casa),
            ("TMPDIR", temporal.as_os_str()),
            ("LANG", OsStr::new("es_ES.UTF-8")),
        ],
    )
    .map_err(sin_taller)?;
    vigilar(proceso, &sale)?;
    // Contesta que bien aunque no haya hecho nada: lo que cuenta es lo que deja.
    let hecho = sale.join(format!("documento.{extension}.qlpreview"));
    let suelto = |cual: &str| {
        let ruta = hecho.join(cual);
        let datos = ruta.symlink_metadata().ok()?;
        (datos.is_file() && datos.len() > 0).then_some(ruta)
    };
    for cual in [
        "Preview.pdf",
        "Preview.png",
        "Preview.jpg",
        "Preview.jpeg",
        "Preview.tiff",
    ] {
        if let Some(ruta) = suelto(cual) {
            return abrir_dejado(&ruta);
        }
    }
    // Una dirección (`Preview.url`) no se sigue nunca.
    let pagina = suelto("Preview.html").ok_or(Fallo::Desconocido)?;
    for pagina in paginas(&hecho, &pagina)? {
        encerrar(&pagina)?;
    }
    aparte(lanzador, &carpeta, A_PDF, &hecho)
}

/// Las páginas que hay que imprimir. Un libro de cálculo deja en la primera solo sus pestañas, y cada hoja en la suya.
fn paginas(hecho: &Path, primera: &Path) -> Result<Vec<PathBuf>, Fallo> {
    let mal = |_| Fallo::Danado;
    let contenido = leer_dejado(primera)?;
    let con_marco = contenido
        .windows(7)
        .any(|v| v.eq_ignore_ascii_case(b"<iframe"));
    if !con_marco {
        return Ok(vec![primera.to_owned()]);
    }
    let mut hojas: Vec<(u32, PathBuf)> = std::fs::read_dir(hecho)
        .map_err(mal)?
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file()))
        .filter_map(|e| {
            let nombre = e.file_name().to_string_lossy().into_owned();
            let numero = nombre
                .strip_prefix("Attachment")?
                .strip_suffix(".html")?
                .parse()
                .ok()?;
            Some((numero, e.path()))
        })
        .collect();
    hojas.sort();
    // El guion ya está puesto en su sitio: quien imprime lee estas y no la de las pestañas.
    std::fs::remove_file(primera).map_err(mal)?;
    Ok(hojas.into_iter().map(|h| h.1).collect())
}

/// Pone delante de la página lo que se le deja cargar: lo de su carpeta y nada más.
fn encerrar(pagina: &Path) -> Result<(), Fallo> {
    const REGLA: &[u8] = b"<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src file: data:; style-src file: 'unsafe-inline'; font-src file: data:; frame-src file:; object-src 'none'; form-action 'none'; base-uri 'none'\">";
    let mal = |_| Fallo::Danado;
    let contenido = leer_dejado(pagina)?;
    std::fs::remove_file(pagina).map_err(mal)?;
    let mut nueva = File::create_new(pagina).map_err(mal)?;
    // Detrás del «doctype», o la página se mediría como las de los noventa.
    let corte = contenido
        .get(..9)
        .filter(|c| c.eq_ignore_ascii_case(b"<!DOCTYPE"))
        .and_then(|_| contenido.iter().position(|b| *b == b'>'))
        .map_or(0, |i| i + 1);
    nueva
        .write_all(&contenido[..corte])
        .and_then(|()| nueva.write_all(REGLA))
        .and_then(|()| nueva.write_all(&contenido[corte..]))
        .map_err(mal)
}

/// Lo hace otro proceso nuestro, en nuestra caja: solo ve `lee` y solo escribe en la carpeta de las reglas.
fn aparte(lanzador: &Lanzador, carpeta: &Carpeta, que: &str, lee: &Path) -> Result<File, Fallo> {
    let sin_taller = |e: std::io::Error| Fallo::SinTaller(e.to_string());
    let reglas = carpeta.0.join("reglas");
    let mut orden = Caja {
        programa: &lanzador.programa,
        lee: lanzador.programa.parent(),
        escribe: None,
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &[lee],
        escribe: &[&reglas],
        web: que == A_PDF,
        ..Permisos::default()
    })
    .map_err(sin_taller)?;
    let proceso = orden
        .arg(ARGUMENTO)
        .arg(que)
        .arg(lee)
        .arg(&reglas)
        // WebKit deja ahí lo que está a medias: que sea en lo nuestro.
        .env("TMPDIR", &reglas)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(sin_taller)?;
    if !vigilar(Atado(proceso), &reglas)? {
        return Err(Fallo::Desconocido);
    }
    abrir_dejado(&reglas.join(HECHO))
}

/// Hace de impresor, si a este proceso le toca.
pub(crate) fn atender(mut argumentos: impl Iterator<Item = String>) -> Option<i32> {
    let (que, lee, sitio) = (argumentos.next()?, argumentos.next()?, argumentos.next()?);
    let (lee, sitio) = (Path::new(&lee), Path::new(&sitio));
    let hecho = match que.as_str() {
        A_PDF => imprimir::imprimir(lee, sitio),
        A_MALLA => escena::pasar(lee, &sitio.join(HECHO)),
        _ => None,
    };
    Some(i32::from(hecho.is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin llegar a lanzar nada: lo que no tiene generador lo tumba.
    #[test]
    fn a_macos_solo_se_le_da_lo_que_sabe_ensenar() {
        let lanzador = Lanzador {
            programa: PathBuf::from("/no/hay/programa"),
        };
        let archivo = File::open("/dev/null").expect("abre");
        for raro in ["raro.bathy", "mapa.hdr", "disco.iso", "sin_extension"] {
            let fallo = vista_previa(&lanzador, &archivo, raro).err();
            assert_eq!(fallo, Some(Fallo::Desconocido), "{raro}");
        }
        let mut suyas = CON_GENERADOR.to_vec();
        suyas.sort_unstable();
        suyas.dedup();
        assert_eq!(suyas.len(), CON_GENERADOR.len());
        assert!(ESCENAS.iter().all(|e| !CON_GENERADOR.contains(e)));
    }

    #[test]
    fn del_nombre_solo_pasa_una_extension_limpia() {
        assert_eq!(extension("Informe.DOC").as_deref(), Some("doc"));
        for mala in ["sin", "a.", "a.do/c", "a.d c", "a.demasiadolarga1"] {
            assert_eq!(extension(mala), None, "{mala}");
        }
    }

    #[test]
    fn lo_que_deja_otro_proceso_no_puede_ser_un_enlace() {
        let c = Carpeta::nueva().expect("se crea");
        let (bueno, enlace) = (c.0.join("bueno"), c.0.join("enlace"));
        std::fs::write(&bueno, "hola").expect("escribir");
        std::os::unix::fs::symlink(&bueno, &enlace).expect("enlazar");
        assert_eq!(leer_dejado(&bueno).expect("se lee"), b"hola");
        assert!(abrir_dejado(&enlace).is_err() && abrir_dejado(&c.0).is_err());
    }

    #[test]
    fn la_carpeta_es_solo_nuestra_y_se_va() {
        use std::os::unix::fs::PermissionsExt as _;
        let c = Carpeta::nueva().expect("se crea");
        let ruta = c.0.clone();
        let modo = ruta.metadata().expect("está").permissions().mode();
        assert_eq!(modo & 0o777, 0o700);
        drop(c);
        assert!(!ruta.exists());
    }
}

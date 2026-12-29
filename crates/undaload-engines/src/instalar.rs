//! Instala en Aplicaciones un programa ya descargado y analizado.
//!
//! Dos pasos, para que la persona decida con la información delante: [`preparar`] aparta una copia del
//! paquete, comprueba que el análisis la da por limpia, la abre, busca la app y mira quién la firma;
//! [`instalar`] la pone en su sitio. Desde el análisis solo se toca esa copia, así que cambiar el
//! archivo de la carpeta de descargas no sirve de nada. No se ejecuta nada
//! del paquete, no se piden permisos de administrador y no se quita la marca de cuarentena: la
//! primera apertura la sigue decidiendo macOS.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::process::Command;

use crate::Result;
use crate::cuarentena::Cuarentena;
use crate::fallos::{Sirve, con_arreglo};
use crate::gate::{Decision, Gate};
use crate::presupuesto::Reserva;
use crate::programa::Encaje;
use crate::store::VeredictoMalware;
use undaload_sistema::caja::{Caja, Permisos};

/// Quién responde de la app.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Firma {
    /// Firmada por un desarrollador identificado y revisada por Apple.
    Notarizada(String),
    /// Firmada por un desarrollador identificado, sin revisar.
    Identificada(String),
    /// Sin firma de nadie identificado, como mucho software libre.
    Anonima,
}

/// Una app lista para instalar.
#[derive(Clone, Debug)]
pub struct Preparada {
    /// Nombre visible.
    pub nombre: String,
    /// Versión.
    pub version: Option<String>,
    /// Quién la firma.
    pub firma: Firma,
    /// Dónde quedará.
    pub destino: PathBuf,
    /// Versión que ya hay instalada, si la hay.
    pub anterior: Option<String>,
    /// La anterior la firmó el mismo desarrollador. Sin firma en la anterior no se puede saber.
    pub mismo_autor: bool,
    /// Cómo se lleva con este Mac. Si no va en él, no se llega a preparar.
    pub encaje: Encaje,
    identificador: String,
    equipo: Option<String>,
    app: PathBuf,
    /// SHA-256 del paquete que se ha abierto, no del que haya ahora en su carpeta.
    paquete: Option<String>,
    // Lo que se comprobó: el contenido de la app y qué había en su sitio.
    huella: String,
    ocupa: Option<(u64, u64)>,
    // El paquete sigue abierto mientras alguien tenga esto.
    _abierto: Arc<Abierto>,
}

impl Preparada {
    /// Con qué se la reconocerá para quitarla, una vez puesta en su sitio.
    #[must_use]
    pub fn como_instalada(&self, descarga: &str) -> crate::store::Instalada {
        crate::store::Instalada {
            ruta: self.destino.clone(),
            identificador: self.identificador.clone(),
            nombre: self.nombre.clone(),
            version: self.version.clone(),
            equipo: self.equipo.clone(),
            descarga: Some(descarga.to_owned()),
        }
    }

    /// Dónde está mientras no se instala, y quién es.
    pub(crate) fn quien_es(&self) -> (&Path, &str, Option<&str>) {
        (&self.app, &self.identificador, self.equipo.as_deref())
    }

    /// Apple la ha revisado y no hay nada en su sitio: no queda nada que decidir que no se supiera al
    /// pedir que se instalara.
    #[must_use]
    pub fn sin_dudas(&self) -> bool {
        matches!(self.firma, Firma::Notarizada(_))
            && self.anterior.is_none()
            && self.ocupa.is_none()
    }

    /// ¿Salió de un paquete con esa huella, la que publica su autor? Solo vale un SHA-256.
    #[must_use]
    pub fn es_la_publicada(&self, huella: &str) -> bool {
        huella.len() == 64
            && self
                .paquete
                .as_deref()
                .is_some_and(|suya| suya.eq_ignore_ascii_case(huella))
    }

    /// La de mentira, como si hubiera salido de un paquete con esa huella.
    #[must_use]
    pub fn de_un_paquete(mut self, huella: &str) -> Self {
        self.paquete = Some(huella.to_owned());
        self
    }

    /// Una de mentira, para enseñar la pantalla sin abrir nada.
    #[must_use]
    pub fn de_muestra(nombre: &str, version: &str, firma: Firma, anterior: Option<&str>) -> Self {
        Self {
            nombre: nombre.to_owned(),
            version: Some(version.to_owned()),
            mismo_autor: firma != Firma::Anonima,
            firma,
            // En una carpeta que no existe: si alguien llega a instalarla, no se escribe en ninguna de verdad.
            destino: std::env::temp_dir()
                .join("undaload-no-existe")
                .join(format!("{nombre}.app")),
            anterior: anterior.map(str::to_owned),
            encaje: Encaje::Va,
            identificador: String::new(),
            equipo: None,
            app: PathBuf::new(),
            paquete: None,
            huella: String::new(),
            ocupa: None,
            _abierto: Arc::new(Abierto {
                base: std::env::temp_dir().join("undaload-no-existe"),
                sitio: None,
            }),
        }
    }
}

/// Carpeta propia con la copia del paquete y lo que lleva dentro. Al soltarla se cierra y se borra.
#[derive(Debug)]
pub(crate) struct Abierto {
    base: PathBuf,
    /// Lo que ocupa si se ha descomprimido.
    sitio: Option<Reserva>,
}

impl Abierto {
    fn dentro(&self) -> PathBuf {
        self.base.join("dentro")
    }
}

impl Drop for Abierto {
    fn drop(&mut self) {
        recoger(&self.base);
    }
}

/// Suelta la imagen, si la hay, y borra la carpeta. Con la imagen aún puesta no se borra nada.
fn recoger(base: &Path) {
    let dentro = base.join("dentro");
    if montada(&dentro) {
        let _ = std::process::Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force", "-quiet"])
            .arg(&dentro)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    if !montada(&dentro) {
        let _ = std::fs::remove_dir_all(base);
    }
}

/// ¿Hay otro volumen puesto en esta carpeta?
fn montada(carpeta: &Path) -> bool {
    let volumen = |p: &Path| p.symlink_metadata().ok().map(|m| m.dev());
    match (volumen(carpeta), carpeta.parent().and_then(volumen)) {
        (Some(suyo), Some(fuera)) => suyo != fuera,
        _ => false,
    }
}

/// Lo que dejó a medias una sesión que se cerró de golpe. Lo de otra copia de la app aún abierta no se
/// toca: puede estar instalando.
fn recoger_restos(trabajo: &Path) {
    for entrada in std::fs::read_dir(trabajo).into_iter().flatten().flatten() {
        let nombre = entrada.file_name();
        let suya = nombre
            .to_str()
            .and_then(|n| n.split_once('-'))
            .and_then(|(pid, _)| pid.parse::<u32>().ok());
        if suya.is_some_and(|pid| !en_marcha(pid)) {
            recoger(&entrada.path());
        }
    }
}

/// Las carpetas de trabajo que se están cerrando.
static CERRANDO: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Una carpeta de trabajo que se cierra con la app: mientras dure, en ella no se abre nada más.
#[derive(Debug)]
pub struct Cierre(PathBuf);

impl Cierre {
    /// Desde ahora no se abre nada en `trabajo`.
    #[must_use]
    pub fn de(trabajo: PathBuf) -> Self {
        cerrando().push(trabajo.clone());
        Self(trabajo)
    }

    /// Expulsa las imágenes que esta copia de la app tenga puestas y borra lo que haya abierto. Insiste hasta
    /// `plazo`: puede haber una a medio montar, o cortarse la orden que la expulsa.
    pub fn recoger(&self, plazo: Duration) {
        let limite = std::time::Instant::now() + plazo;
        let mias = format!("{}-", std::process::id());
        loop {
            let mut quedan = false;
            for entrada in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
                if entrada.file_name().to_string_lossy().starts_with(&mias) {
                    recoger(&entrada.path());
                    quedan |= entrada.path().exists();
                }
            }
            if !quedan || std::time::Instant::now() >= limite {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Cierre {
    fn drop(&mut self) {
        let mut cuales = cerrando();
        if let Some(i) = cuales.iter().position(|c| *c == self.0) {
            cuales.swap_remove(i);
        }
    }
}

fn cerrando() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    CERRANDO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// ¿Sigue abierto ese proceso? Ante la duda, sí.
fn en_marcha(pid: u32) -> bool {
    pid == std::process::id()
        || std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_or(true, |s| s.success())
}

/// Lo más que se espera a cada herramienta del sistema.
const ESPERA: Duration = Duration::from_secs(300);
/// Niveles de carpetas en los que se busca la app.
pub(crate) const PROFUNDIDAD: usize = 3;

/// Lo que trae una app, y con lo que se monta sin instalar nada.
const DE_APPS: [&str; 2] = ["dmg", "zip"];
const IMAGENES: [&str; 2] = ["dmg", "iso"];

/// ¿Es una imagen de disco que se sabe montar?
#[must_use]
pub fn montable(ruta: &Path) -> bool {
    extension(ruta).is_some_and(|e| IMAGENES.contains(&e.as_str()))
}

/// Una imagen montada, solo para leer. Al soltarla se expulsa.
#[derive(Clone, Debug)]
pub struct Montada(Arc<Abierto>);

impl Montada {
    /// Dónde se ve lo que trae.
    #[must_use]
    pub fn carpeta(&self) -> PathBuf {
        self.0.dentro()
    }

    /// ¿Sigue puesta? Al cerrar la app se expulsa aunque se esté leyendo, y entonces parece vacía.
    pub(crate) fn sigue(&self) -> bool {
        montada(&self.carpeta())
    }
}

/// Monta una copia de la imagen, solo para leer y sin que nada de ella se abra solo.
///
/// # Errors
/// Si el análisis no la da por limpia o macOS no puede montarla.
pub async fn montar(imagen: &Path, gate: &Gate, trabajo: &Path) -> Result<Montada> {
    Ok(Montada(Arc::new(
        abrir(imagen, &IMAGENES, gate, trabajo).await?,
    )))
}

/// Lo que se ha encontrado para instalar.
#[derive(Clone, Debug)]
pub enum Hallado {
    /// Una app que se copia a Aplicaciones.
    App(Box<Preparada>),
    /// Un paquete que tiene que abrir el Instalador de macOS.
    Paquete(Paquete),
}

/// Busca qué hay que instalar: un `.pkg`, o una app o un `.pkg` dentro de lo que se haya bajado.
///
/// # Errors
/// Si no sale limpio, no hay nada que instalar o no se puede saber de quién es.
pub async fn buscar(
    ruta: &Path,
    gate: &Gate,
    trabajo: &Path,
    aplicaciones: &Path,
) -> Result<Hallado> {
    if de_instalador(ruta) {
        let abierto = apartar(ruta, &["pkg"], gate, trabajo).await?;
        let pkg = abierto.base.join("paquete.pkg");
        return Ok(Hallado::Paquete(revisar_paquete(abierto, pkg).await?));
    }
    if extension(ruta).as_deref() == Some("dmg") {
        let abierto = abrir(ruta, &DE_APPS, gate, trabajo).await?;
        let raiz = abierto.dentro();
        let suyo = tokio::task::spawn_blocking(move || {
            // Con una app delante, el paquete que haya será otra cosa.
            unica(&raiz, "app")
                .is_err_and(|n| n == 0)
                .then(|| unica(&raiz, "pkg").ok())
        })
        .await?
        .flatten();
        if let Some(pkg) = suyo {
            return Ok(Hallado::Paquete(revisar_paquete(abierto, pkg).await?));
        }
    }
    preparar(ruta, gate, trabajo, aplicaciones)
        .await
        .map(|lista| Hallado::App(Box::new(lista)))
}

/// Un paquete `.pkg` que Apple ha revisado, apartado para que lo abra el Instalador.
#[derive(Clone, Debug)]
pub struct Paquete {
    /// Quién lo firma.
    pub autor: String,
    /// La copia que se comprobó.
    pub ruta: PathBuf,
    _abierto: Arc<Abierto>,
}

impl Paquete {
    /// Uno de mentira, para enseñar la pantalla sin abrir nada.
    #[must_use]
    pub fn de_muestra(autor: &str) -> Self {
        let base = std::env::temp_dir().join("undaload-no-existe");
        Self {
            autor: autor.to_owned(),
            ruta: base.join("paquete.pkg"),
            _abierto: Arc::new(Abierto { base, sitio: None }),
        }
    }
}

/// ¿Es un paquete del Instalador de macOS?
#[must_use]
pub fn de_instalador(ruta: &Path) -> bool {
    extension(ruta).as_deref() == Some("pkg")
}

/// Comprueba que Apple ha revisado un paquete ya apartado y limpio. Puede cambiar el sistema entero y
/// pide la contraseña: sin eso no se le abre a nadie.
async fn revisar_paquete(abierto: Abierto, ruta: PathBuf) -> Result<Paquete> {
    let Some(autor) = autor_de_paquete(&ruta).await? else {
        return Err(con_arreglo(
            Sirve::AMano,
            "Apple no ha revisado ese paquete: si te fías de su autor, ábrelo tú desde el Finder",
        ));
    };
    Ok(Paquete {
        autor,
        ruta,
        _abierto: Arc::new(abierto),
    })
}

/// Quién firma un paquete del Instalador; nada si Apple no lo ha revisado.
pub(crate) async fn autor_de_paquete(ruta: &Path) -> Result<Option<String>> {
    let revision = Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "install", "-vv"])
        .arg(ruta)
        .stdin(Stdio::null())
        .output()
        .await?;
    let texto = String::from_utf8_lossy(&revision.stderr).into_owned();
    Ok(autor_del_paquete(&texto).filter(|_| revision.status.success()))
}

/// Lo mismo de uno que no viene dentro de nada, si el análisis lo da por limpio.
pub(crate) async fn autor_de_uno_suelto(
    pkg: &Path,
    gate: &Gate,
    trabajo: &Path,
) -> Result<Option<String>> {
    let abierto = apartar(pkg, &["pkg"], gate, trabajo).await?;
    autor_de_paquete(&abierto.base.join("paquete.pkg")).await
}

/// El firmante de un paquete revisado, según `spctl`: «origin=Developer ID Installer: Nombre (EQUIPO)».
fn autor_del_paquete(texto: &str) -> Option<String> {
    if !texto.lines().any(|l| l == "source=Notarized Developer ID") {
        return None;
    }
    let (nombre, _) = texto
        .lines()
        .find_map(|l| l.strip_prefix("origin=Developer ID Installer: "))?
        .strip_suffix(')')?
        .rsplit_once(" (")?;
    let vale = !nombre.trim().is_empty() && !nombre.chars().any(invisible);
    vale.then(|| nombre.trim().chars().take(80).collect())
}

/// ¿Es un paquete que la app sabe instalar?
#[must_use]
pub fn instalable(ruta: &Path) -> bool {
    extension(ruta).is_some_and(|e| DE_APPS.contains(&e.as_str()))
}

pub(crate) fn extension(ruta: &Path) -> Option<String> {
    ruta.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// Aparta el paquete, exige que el análisis lo dé por limpio, encuentra la app y comprueba su firma.
/// `trabajo` es una carpeta de la app para lo temporal y `aplicaciones`, donde se instalará.
///
/// Si el contenido es el que ya se analizó, el veredicto sale de la caché; si ha cambiado, se analiza
/// otra vez y puede tardar.
pub async fn preparar(
    paquete: &Path,
    gate: &Gate,
    trabajo: &Path,
    aplicaciones: &Path,
) -> Result<Preparada> {
    // Una app suelta llega sin envase del que tener la huella: entonces responde su firma.
    let suelta = paquete.is_dir();
    let mut del_paquete = None;
    let abierto = Arc::new(if suelta {
        apartar_suelta(paquete.to_owned(), trabajo.to_owned()).await?
    } else {
        let fuera = abrir(paquete, &DE_APPS, gate, trabajo).await?;
        let tipo = extension(paquete).unwrap_or_default();
        let copia = fuera.base.join(format!("paquete.{tipo}"));
        let suya = tokio::task::spawn_blocking(move || crate::hash::sha256_archivo(&copia));
        del_paquete = Some(suya.await??);
        match envuelto(&fuera.dentro()) {
            // Se aparta y se analiza como si hubiera llegado suelto: dentro del otro no se le vio.
            Some(otro) => abrir(&otro, &DE_APPS, gate, trabajo).await?,
            None => fuera,
        }
    });
    let raiz = abierto.dentro();
    let app = tokio::task::spawn_blocking(move || unica_app(&raiz)).await??;
    // Las herramientas del sistema imprimen esta ruta: un salto de línea en una carpeta del paquete
    // colaría líneas en lo que se lee de ellas.
    if app
        .strip_prefix(abierto.dentro())?
        .to_string_lossy()
        .chars()
        .any(invisible)
    {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "El paquete trae nombres que no son de fiar: no se instala",
        ));
    }
    let info = app.join("Contents/Info.plist");
    let id = dato(&info, "CFBundleIdentifier").await.ok_or_else(|| {
        con_arreglo(
            Sirve::OtraCopia,
            "El paquete no trae una app de Mac completa",
        )
    })?;
    let nombre_carpeta = app
        .file_name()
        .ok_or_else(|| con_arreglo(Sirve::OtraCopia, "La app no tiene nombre"))?
        .to_string_lossy()
        .into_owned();
    // Un nombre oculto o con caracteres que no se ven engañaría en la pregunta.
    if nombre_carpeta.starts_with('.') || nombre_carpeta.chars().any(invisible) {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "El nombre de la app no es de fiar: no se instala",
        ));
    }
    let dentro = crate::dentro::raiz(&abierto.dentro())?;
    let suya = dentro.join(app.strip_prefix(abierto.dentro())?);
    let encaje = crate::programa::encaje_de(&dentro, &suya).await?;
    if !encaje.sirve() {
        let por_que = encaje.dicho().unwrap_or_default();
        // Es de esa copia: repetirlo daría lo mismo.
        return Err(con_arreglo(
            Sirve::OtraCopia,
            format!("{por_que}: no se instala"),
        ));
    }
    let destino = aplicaciones.join(&nombre_carpeta);
    let ocupa = quien(&destino);
    // Antes de mirar la firma: si algo cambia después, la copia no coincidirá.
    let huella = huella_de(&app).await?;
    let (firma, equipo) = firma(&app).await?;
    if suelta && !matches!(firma, Firma::Notarizada(_)) {
        return Err(con_arreglo(
            Sirve::AMano,
            "Va suelta y Apple no la ha revisado, así que no se puede saber si es la de su autor: \
             ábrela tú desde el Finder si te fías",
        ));
    }
    let mut mismo_autor = false;
    let anterior = if destino.symlink_metadata().is_ok() {
        let suya = destino.join("Contents/Info.plist");
        // Con el mismo nombre pero otra identidad no es una actualización: no se pisa.
        if dato(&suya, "CFBundleIdentifier").await.as_deref() != Some(id.as_str()) {
            return Err(format!(
                "Ya tienes otra app llamada «{nombre_carpeta}» en Aplicaciones, y no es esta"
            )
            .into());
        }
        // El identificador lo escribe cualquiera; la firma, no. Una app firmada solo la actualiza
        // quien la firmó.
        match self::firma(&destino).await {
            Ok((Firma::Notarizada(autor) | Firma::Identificada(autor), suyo)) if suyo != equipo => {
                return Err(format!(
                    "Ya tienes una app con este nombre firmada por {autor}, y esta no tiene la misma \
                     firma. Si te fías de esta, quita antes la que tienes."
                )
                .into());
            }
            // De la App Store o de otra clase: tiene firmante, aunque no se sepa contrastar.
            Ok((Firma::Anonima, _)) if !sin_firmante(&detalle_firma(&destino).await?) => {
                return Err(
                    "La app que ya tienes con este nombre lleva una firma que no se puede \
                            comparar con la de esta. Si te fías de esta, quita antes la que tienes."
                        .into(),
                );
            }
            Ok((suya, _)) => mismo_autor = suya != Firma::Anonima,
            Err(_) => {
                return Err(
                    "No se pudo comprobar quién firma la app que ya tienes. Si te fías de \
                            esta, quita antes la que tienes."
                        .into(),
                );
            }
        }
        Some(
            dato(&suya, "CFBundleShortVersionString")
                .await
                .unwrap_or_default(),
        )
    } else {
        None
    };
    let nombre = Path::new(&nombre_carpeta)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(Preparada {
        nombre,
        version: dato(&info, "CFBundleShortVersionString").await,
        firma,
        destino,
        anterior,
        mismo_autor,
        encaje,
        identificador: id,
        equipo,
        app,
        paquete: del_paquete,
        huella,
        ocupa,
        _abierto: abierto,
    })
}

/// Dónde ha quedado una app, y la versión que había, que está en la Papelera.
#[derive(Debug)]
pub struct Puesta {
    pub ruta: PathBuf,
    pub anterior: Option<crate::salud::Tirado>,
}

/// Copia la app a Aplicaciones. Si ya había una versión, va a la Papelera.
///
/// # Errors
/// Si no se puede copiar o cambiar por la que había; entonces queda la que había.
pub async fn instalar(preparada: &Preparada) -> Result<Puesta> {
    // De una en una: comparten la carpeta de Aplicaciones y el nombre de la copia.
    static TURNO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turno = TURNO.lock().await;
    let destino = preparada.destino.clone();
    if quien(&destino) != preparada.ocupa {
        return Err("Aplicaciones ha cambiado mientras tanto: vuelve a intentarlo".into());
    }
    let aplicaciones = destino.parent().ok_or("No hay carpeta de Aplicaciones")?;
    // Se copia al lado y se cambia de golpe: un corte no deja media app.
    let nueva = crate::de_paso::sitio(aplicaciones, "nueva", ".app")?;
    tokio::fs::create_dir(&nueva).await?;
    // Se va sola también si se deja a medias. Con todo bien ya no está ahí.
    let _oculta = crate::descomprimir::Oculta(nueva.clone());
    let copia = ejecutar(
        Command::new("/usr/bin/ditto")
            .arg("--noqtn")
            .arg(&preparada.app)
            .arg(&nueva),
    )
    .await;
    if let Err(e) = copia {
        return Err(format!(
            "No se pudo copiar a Aplicaciones: {}",
            crate::fallos::causa(&e)
        )
        .into());
    }
    if huella_de(&nueva).await.ok().as_deref() != Some(preparada.huella.as_str()) {
        return Err("La app ha cambiado desde que se comprobó: no se instala".into());
    }
    // La marca hace que macOS la revise al abrirla por primera vez.
    let marcada = Cuarentena::nueva(aplicaciones).marcar(&nueva);
    let anterior = marcada.and_then(|()| cambiar(&nueva, &destino, preparada.ocupa))?;
    Ok(Puesta {
        ruta: destino,
        anterior,
    })
}

/// Qué carpeta concreta hay en `ruta`: si la cambian por otra del mismo nombre, se nota.
fn quien(ruta: &Path) -> Option<(u64, u64)> {
    ruta.symlink_metadata().ok().map(|m| (m.dev(), m.ino()))
}

async fn huella_de(app: &Path) -> Result<String> {
    let app = app.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut lineas = Vec::new();
        resumir(&app, &app, &mut lineas)?;
        lineas.sort_unstable();
        Ok(crate::hash::sha256_bytes(lineas.join("\0").as_bytes()))
    })
    .await?
}

/// Una línea por cada cosa que hay dentro: ruta, permiso de ejecución y contenido o destino.
fn resumir(raiz: &Path, carpeta: &Path, lineas: &mut Vec<String>) -> Result<()> {
    for entrada in std::fs::read_dir(carpeta)? {
        let ruta = entrada?.path();
        let datos = ruta.symlink_metadata()?;
        let nombre = format!("{:?}", ruta.strip_prefix(raiz)?);
        if datos.is_dir() {
            lineas.push(format!("d {nombre}"));
            resumir(raiz, &ruta, lineas)?;
        } else if datos.is_symlink() {
            lineas.push(format!("l {nombre} {:?}", std::fs::read_link(&ruta)?));
        } else if datos.is_file() {
            let ejecutable = datos.mode() & 0o111 != 0;
            let huella = crate::hash::sha256_archivo(&ruta)?;
            lineas.push(format!("f {nombre} {ejecutable} {huella}"));
        } else {
            return Err(con_arreglo(
                Sirve::OtraCopia,
                "La app trae archivos especiales: no se instala",
            ));
        }
    }
    Ok(())
}

/// Pone `nueva` en `destino`. La anterior se aparta, y solo va a la Papelera con la nueva en su sitio:
/// si algo falla, vuelve a donde estaba.
///
/// `ocupa` es lo que había al preguntar. Se comprueba ya apartado, cuando nadie puede cambiarlo.
fn cambiar(
    nueva: &Path,
    destino: &Path,
    ocupa: Option<(u64, u64)>,
) -> Result<Option<crate::salud::Tirado>> {
    let aplicaciones = destino.parent().ok_or("No hay carpeta de Aplicaciones")?;
    if ocupa.is_none() {
        // Si entre tanto ha aparecido otra app, esto falla: no se pisa una carpeta con contenido.
        std::fs::rename(nueva, destino)?;
        return Ok(None);
    }
    let nombre = destino
        .file_name()
        .ok_or_else(|| con_arreglo(Sirve::OtraCopia, "La app no tiene nombre"))?;
    let aparte = crate::de_paso::carpeta(aplicaciones, "anterior")?;
    let anterior = aparte.join(nombre);
    let cambio = std::fs::rename(destino, &anterior)
        .and_then(|()| {
            if quien(&anterior) != ocupa {
                std::fs::rename(&anterior, destino)?;
                return Err(std::io::Error::other("ya no es la misma app"));
            }
            std::fs::rename(nueva, destino).inspect_err(|_| {
                let _ = std::fs::rename(&anterior, destino);
            })
        })
        .map_err(|e| {
            format!(
                "No se pudo cambiar la anterior: {}",
                crate::fallos::causa(&e)
            )
            .into()
        })
        .and_then(|()| {
            // Está aparte un momento: su sitio es el de la nueva.
            crate::salud::tirar_lo_de(&anterior, destino)
                .map(Some)
                .map_err(|causa| {
                    let _ = std::fs::rename(destino, nueva);
                    let _ = std::fs::rename(&anterior, destino);
                    format!("No se pudo retirar la anterior: {causa}").into()
                })
        });
    // Solo si quedó vacía.
    let _ = std::fs::remove_dir(&aparte);
    cambio
}

/// Lo que cambia un nombre sin que se vea: controles, espacios raros y los caracteres que Unicode manda
/// no dibujar (`Default_Ignorable_Code_Point`).
pub(crate) fn invisible(c: char) -> bool {
    c.is_control() || (c.is_whitespace() && c != ' ') || undaload_sistema::letras::no_se_dibuja(c)
}

/// Una carpeta propia y vacía donde trabajar con un paquete.
fn sitio_nuevo(trabajo: &Path) -> Result<Abierto> {
    static SIGUIENTE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    recoger_restos(trabajo);
    let abierto = Abierto {
        base: trabajo.join(format!(
            "{}-{}",
            std::process::id(),
            SIGUIENTE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )),
        sitio: None,
    };
    // Con el candado puesto: o se crea antes de cerrar, y se recoge, o ya no se crea.
    let cuales = cerrando();
    if cuales.iter().any(|c| c == trabajo) {
        return Err("La app se está cerrando".into());
    }
    std::fs::create_dir_all(abierto.dentro())?;
    drop(cuales);
    Ok(abierto)
}

/// Aparta la única app que haya en `carpeta`, o ella misma si lo es.
async fn apartar_suelta(carpeta: PathBuf, trabajo: PathBuf) -> Result<Abierto> {
    tokio::task::spawn_blocking(move || {
        let app = if undaload_sistema::es_app(&carpeta) {
            carpeta
        } else {
            unica_app(&carpeta)?
        };
        let abierto = sitio_nuevo(&trabajo)?;
        let nombre = app
            .file_name()
            .ok_or_else(|| con_arreglo(Sirve::OtraCopia, "La app no tiene nombre"))?;
        crate::ordenar::clonar(
            &crate::dentro::abrir_suelto(&app)?,
            &abierto.dentro().join(nombre),
        )?;
        Ok(abierto)
    })
    .await?
}

/// Aparta una copia del paquete y exige que el análisis la dé por limpia.
async fn apartar(
    paquete: &Path,
    formatos: &[&str],
    gate: &Gate,
    trabajo: &Path,
) -> Result<Abierto> {
    let tipo = extension(paquete)
        .filter(|e| formatos.contains(&e.as_str()))
        .ok_or_else(|| {
            con_arreglo(
                Sirve::AMano,
                "Este formato lo tienes que abrir tú desde el Finder",
            )
        })?;
    let abierto = sitio_nuevo(trabajo)?;
    let copia = abierto.base.join(format!("paquete.{tipo}"));
    // En el mismo disco es un clon: ni tarda ni ocupa.
    tokio::fs::copy(paquete, &copia)
        .await
        .map_err(|e| format!("No se pudo leer el paquete: {}", crate::fallos::causa(&e)))?;
    let reporte = gate.verificar(&copia, None, None).await?;
    if reporte.veredicto != VeredictoMalware::Limpio
        || reporte.decision != Decision::Instalar
        || reporte.parcial
    {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "El análisis no lo da por limpio: no se instala",
        ));
    }
    Ok(abierto)
}

/// Aparta una copia limpia de un `zip`, sin abrirla: para lo que no es una app. La copia dura lo que
/// lo primero.
pub(crate) async fn apartar_zip(
    zip: &Path,
    gate: &Gate,
    trabajo: &Path,
) -> Result<(Abierto, PathBuf)> {
    let abierto = apartar(zip, &["zip"], gate, trabajo).await?;
    let copia = abierto.base.join("paquete.zip");
    Ok((abierto, copia))
}

/// Aparta el paquete y lo abre: monta una imagen o descomprime un zip.
async fn abrir(paquete: &Path, formatos: &[&str], gate: &Gate, trabajo: &Path) -> Result<Abierto> {
    let mut abierto = apartar(paquete, formatos, gate, trabajo).await?;
    let tipo = extension(paquete).unwrap_or_default();
    let (dentro, copia) = (
        abierto.dentro(),
        abierto.base.join(format!("paquete.{tipo}")),
    );
    if IMAGENES.contains(&tipo.as_str()) {
        // Sin entrada: una imagen con licencia que aceptar falla en vez de aceptarse sola.
        ejecutar(
            Command::new("/usr/bin/hdiutil")
                .args(["attach", "-readonly", "-nobrowse", "-noautoopen", "-quiet"])
                .arg("-mountpoint")
                .arg(&dentro)
                .arg(&copia),
        )
        .await
        .map_err(|_| {
            con_arreglo(Sirve::AMano,
                "No se pudo abrir la imagen; si pide aceptar una licencia, ábrela tú desde el Finder",
            )
        })?;
    } else {
        let sitio = tokio::task::spawn_blocking(move || {
            crate::escaneo_local::extraer_programa(&copia, &dentro)
        })
        .await?
        .map_err(|e| format!("No se pudo descomprimir: {}", crate::fallos::causa(&e)))?;
        abierto.sitio = Some(sitio);
    }
    Ok(abierto)
}

/// La única app del nivel menos profundo que tenga alguna: muchas imágenes traen el desinstalador en
/// una subcarpeta. Con varias al mismo nivel no se adivina cuál se quiere.
fn unica_app(raiz: &Path) -> Result<PathBuf> {
    unica(raiz, "app").map_err(|n| match n {
        0 => con_arreglo(
            Sirve::AMano,
            "Dentro no hay ninguna app: ábrelo tú desde el Finder",
        ),
        n => con_arreglo(
            Sirve::AMano,
            format!("Dentro hay {n} apps: ábrelo tú desde el Finder y elige"),
        ),
    })
}

/// El paquete que viene dentro de otro: hay quien publica un `.zip` con el `.dmg` dentro. Solo si no hay
/// ninguna app a la vista y es el único.
fn envuelto(raiz: &Path) -> Option<PathBuf> {
    if unica(raiz, "app") != Err(0) {
        return None;
    }
    match (unica(raiz, "dmg"), unica(raiz, "zip")) {
        (Ok(uno), Err(0)) | (Err(0), Ok(uno)) => Some(uno),
        _ => None,
    }
}

/// Lo único con esa extensión en el nivel menos profundo que tenga algo. Si no, cuántos hay.
pub(crate) fn unica(raiz: &Path, que: &str) -> std::result::Result<PathBuf, usize> {
    let mut encontradas = las_de(raiz, que);
    match encontradas.len() {
        1 => Ok(encontradas.remove(0)),
        n => Err(n),
    }
}

/// Lo que hay con esa extensión en el nivel menos profundo que tenga algo.
pub(crate) fn las_de(raiz: &Path, que: &str) -> Vec<PathBuf> {
    let mut encontradas = Vec::new();
    let mut nivel = vec![raiz.to_path_buf()];
    for _ in 0..PROFUNDIDAD {
        let mut siguiente = Vec::new();
        for carpeta in nivel {
            let Ok(entradas) = std::fs::read_dir(&carpeta) else {
                continue;
            };
            for entrada in entradas.flatten() {
                // `file_type` no sigue enlaces: ni el atajo a Aplicaciones de las imágenes ni uno
                // malicioso sacan la búsqueda de aquí.
                let Ok(tipo) = entrada.file_type() else {
                    continue;
                };
                let ruta = entrada.path();
                let oculta = entrada.file_name().to_string_lossy().starts_with('.');
                let suya = extension(&ruta).as_deref() == Some(que);
                // Una app es una carpeta y un paquete, un archivo.
                if suya
                    && (!oculta || que == "app")
                    && tipo.is_dir() == (que == "app")
                    && !tipo.is_symlink()
                {
                    encontradas.push(ruta);
                } else if !tipo.is_dir() || suya {
                    continue;
                } else if !oculta && entrada.file_name() != "__MACOSX" {
                    siguiente.push(ruta);
                }
            }
        }
        if !encontradas.is_empty() {
            break;
        }
        nivel = siguiente;
    }
    encontradas
}

/// Lo que solo cumple un certificado que Apple ha dado a este desarrollador para repartir apps. Sin
/// exigirlo, uno hecho en casa podría llevar el nombre de cualquiera. Y como `codesign` también
/// imprime textos que elige quien firma, el nombre y el equipo leídos se contrastan aquí con el
/// certificado.
fn exigencia(certificado: &str, equipo: &str) -> String {
    let citar = |t: &str| t.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "-R=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
         and certificate leaf[subject.CN] = \"{}\" and certificate leaf[subject.OU] = \"{}\"",
        citar(certificado),
        citar(equipo)
    )
}

pub(crate) async fn detalle_firma(app: &Path) -> Result<String> {
    let salida = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .stdin(Stdio::null())
        .output()
        .await?;
    Ok(String::from_utf8_lossy(&salida.stderr).into_owned())
}

/// ¿Consta que no la firma nadie? Cualquier otra respuesta cuenta como que sí.
fn sin_firmante(detalle: &str) -> bool {
    let con_autor = detalle.lines().any(|l| l.starts_with("Authority="));
    !con_autor
        && detalle
            .lines()
            .any(|l| l == "Signature=adhoc" || l.ends_with(": code object is not signed at all"))
}

/// El identificador que declara una app.
pub(crate) async fn identificador_de(app: &Path) -> Option<String> {
    dato(&app.join("Contents/Info.plist"), "CFBundleIdentifier").await
}

/// El equipo de quien la firma; nada si no la firma nadie identificado.
pub(crate) async fn equipo_de(app: &Path) -> Result<Option<String>> {
    Ok(firma(app).await?.1)
}

/// El equipo que dice la firma de una app, sin comprobar que cuadre con su contenido: para saber si es la misma.
pub(crate) async fn equipo_que_dice(app: &Path) -> Option<String> {
    let detalle = detalle_firma(app).await.ok()?;
    detalle
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .filter(|e| *e != "not set")
        .map(str::to_owned)
}

/// Quién firma la app y el identificador de su equipo.
pub(crate) async fn firma(app: &Path) -> Result<(Firma, Option<String>)> {
    let detalle = detalle_firma(app).await?;
    let Some((certificado, autor, equipo)) = autor_de(&detalle) else {
        return Ok((Firma::Anonima, None));
    };
    // Una firma que no cuadra con el contenido es peor que no tenerla.
    ejecutar(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app),
    )
    .await
    .map_err(|_| {
        con_arreglo(
            Sirve::OtraCopia,
            "La firma de la app no corresponde a su contenido: no se instala",
        )
    })?;
    let autentica = ejecutar(
        Command::new("/usr/bin/codesign")
            .args(["--verify", &exigencia(&certificado, &equipo)])
            .arg(app),
    )
    .await;
    if autentica.is_err() {
        return Ok((Firma::Anonima, None));
    }
    let revision = Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute", "-vv"])
        .arg(app)
        .stdin(Stdio::null())
        .output()
        .await?;
    let texto = String::from_utf8_lossy(&revision.stderr).into_owned();
    let revisada = revision.status.success()
        && texto
            .lines()
            .any(|l| l.starts_with("source=Notarized Developer ID"));
    let firma = if revisada {
        Firma::Notarizada(autor)
    } else {
        Firma::Identificada(autor)
    };
    Ok((firma, Some(equipo)))
}

/// Certificado, nombre y equipo del desarrollador identificado, según lo que imprime `codesign`:
/// «Developer ID Application: Ada Ejemplo (A1B2C3D4E5)». Falta contrastarlo con [`exigencia`].
fn autor_de(detalle: &str) -> Option<(String, String, String)> {
    let certificado = detalle
        .lines()
        .filter_map(|l| l.strip_prefix("Authority="))
        .find(|c| c.starts_with("Developer ID Application: "))?;
    let (nombre, equipo) = certificado
        .strip_prefix("Developer ID Application: ")?
        .strip_suffix(')')?
        .rsplit_once(" (")?;
    let valido = !nombre.trim().is_empty()
        && !certificado.chars().any(invisible)
        && equipo.len() == 10
        && equipo.chars().all(|c| c.is_ascii_alphanumeric());
    valido.then(|| {
        (
            certificado.to_owned(),
            nombre.trim().chars().take(80).collect(),
            equipo.to_owned(),
        )
    })
}

async fn dato(plist: &Path, clave: &str) -> Option<String> {
    let salida = encerrado("/usr/bin/plutil", plist)
        .ok()?
        .args(["-extract", clave, "raw", "-o", "-"])
        .arg(plist)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    (salida.status.success() && !texto.is_empty()).then(|| {
        texto
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect()
    })
}

/// Un programa del sistema que abre lo que trae el paquete: solo lee `que`.
pub(crate) fn encerrado(programa: &str, que: &Path) -> Result<Command> {
    let caja = Caja {
        programa: Path::new(programa),
        lee: None,
        escribe: None,
        puerto: None,
    };
    Ok(caja
        .orden_con(&Permisos {
            lee: &[que],
            ..Permisos::default()
        })?
        .into())
}

async fn ejecutar(orden: &mut Command) -> Result<()> {
    let salida = tokio::time::timeout(
        ESPERA,
        orden
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "tardó demasiado")??;
    if salida.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&salida.stderr);
    Err(crate::fallos::ajeno(
        "macOS no pudo completarlo",
        error.trim(),
    ))
}

/// Paquetes de mentira para las pruebas: ninguno lleva nada que se pueda ejecutar.
#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use std::process::Command as Orden;

    pub(crate) fn base(nombre: &str) -> PathBuf {
        let b =
            std::env::temp_dir().join(format!("undaload-instalar-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        b.canonicalize().unwrap()
    }

    pub(crate) fn app(en: &Path, nombre: &str, id: &str, version: &str) -> PathBuf {
        let app = en.join(format!("{nombre}.app"));
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
            ),
        )
        .unwrap();
        std::fs::write(app.join("Contents/MacOS/x"), "#!/bin/sh\n").unwrap();
        app
    }

    /// Un analizador que ya dio por limpio lo que hay ahora en `paquete`.
    pub(crate) fn limpio(paquete: &Path) -> Gate {
        let store = crate::store::Store::en_memoria().unwrap();
        let huella = crate::hash::sha256_archivo(paquete).unwrap();
        store
            .guardar_en_cache(&huella, VeredictoMalware::Limpio, &["prueba".to_owned()])
            .unwrap();
        Gate::nueva(store, std::env::temp_dir())
    }

    pub(crate) fn zip(carpeta: &Path, zip: &Path) {
        let bien = Orden::new("/usr/bin/ditto")
            .args(["-c", "-k"])
            .arg(carpeta)
            .arg(zip)
            .status()
            .unwrap();
        assert!(bien.success());
    }

    /// Una imagen de disco con lo que hay en `carpeta`.
    pub(crate) fn imagen(carpeta: &Path, dmg: &Path) {
        let creada = Orden::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .arg(carpeta)
            .arg(dmg)
            .status()
            .unwrap();
        assert!(creada.success());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as Orden;

    use super::pruebas::{app, base, limpio, zip as comprimir};

    #[tokio::test]
    async fn instala_actualiza_y_no_pisa_a_otra() {
        let b = base("flujo");
        let (dentro, aplicaciones) = (b.join("dentro"), b.join("Aplicaciones"));
        std::fs::create_dir_all(&aplicaciones).unwrap();
        app(&dentro, "Prueba", "org.prueba", "2.0");
        let zip = b.join("Prueba.zip");
        comprimir(&dentro, &zip);

        let p = preparar(&zip, &limpio(&zip), &b.join("tmp"), &aplicaciones)
            .await
            .unwrap();
        assert_eq!(
            (p.nombre.as_str(), p.version.as_deref()),
            ("Prueba", Some("2.0"))
        );
        assert_eq!(
            (p.firma.clone(), p.anterior.clone()),
            (Firma::Anonima, None)
        );
        // Ni lo que cambia después de mirarlo ni lo que aparece en su sitio se instala.
        let trampa = p.app.join("Contents/MacOS/x");
        let original = std::fs::read(&trampa).unwrap();
        std::fs::write(&trampa, "otra cosa").unwrap();
        assert!(
            instalar(&p)
                .await
                .unwrap_err()
                .to_string()
                .contains("ha cambiado")
        );
        std::fs::write(&trampa, original).unwrap();
        std::fs::create_dir(aplicaciones.join("Prueba.app")).unwrap();
        assert!(
            instalar(&p)
                .await
                .unwrap_err()
                .to_string()
                .contains("mientras tanto")
        );
        std::fs::remove_dir(aplicaciones.join("Prueba.app")).unwrap();
        assert_eq!(std::fs::read_dir(&aplicaciones).unwrap().count(), 0);
        let en = instalar(&p).await.unwrap().ruta;
        assert!(en.join("Contents/MacOS/x").is_file());
        let marca = Cuarentena::nueva(&aplicaciones).marca(&en).unwrap();
        assert!(marca.is_some(), "macOS tiene que revisarla al abrirla");
        drop(p);
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);

        // Otra app con el mismo nombre no se toca.
        std::fs::remove_dir_all(&en).unwrap();
        app(&aplicaciones, "Prueba", "com.otra", "1.0");
        let error = preparar(&zip, &limpio(&zip), &b.join("tmp"), &aplicaciones)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("no es esta"), "{error}");
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn un_paquete_dentro_de_otro_tambien_se_analiza() {
        let b = base("envuelto");
        app(&b.join("app"), "Doble", "org.doble", "1.0");
        std::fs::create_dir_all(b.join("fuera")).unwrap();
        let (dentro, zip) = (b.join("fuera/Doble.zip"), b.join("Doble-Mac.zip"));
        comprimir(&b.join("app"), &dentro);
        std::fs::write(b.join("fuera/leeme.txt"), "hola").unwrap();
        comprimir(&b.join("fuera"), &zip);
        let (tmp, aplicaciones) = (b.join("tmp"), b.join("Aplicaciones"));
        let gate = limpio(&zip);
        gate.store()
            .guardar_en_cache(
                &crate::hash::sha256_archivo(&dentro).unwrap(),
                VeredictoMalware::Limpio,
                &["prueba".to_owned()],
            )
            .unwrap();
        let p = preparar(&zip, &gate, &tmp, &aplicaciones).await.unwrap();
        assert_eq!(p.nombre, "Doble");
        // La huella que se publica es la del que se baja, y no la del que lleva dentro.
        let de = |ruta: &Path| crate::hash::sha256_archivo(ruta).unwrap();
        assert!(p.es_la_publicada(&de(&zip)) && p.es_la_publicada(&de(&zip).to_uppercase()));
        assert!(!p.es_la_publicada(&de(&dentro)) && !p.es_la_publicada(""));
        assert!(!p.es_la_publicada(&"0".repeat(64)), "una que no cuadra");
        drop(p);
        // Que el de fuera esté limpio no dice nada del de dentro.
        let gate = limpio(&zip);
        gate.store()
            .guardar_en_cache(
                &crate::hash::sha256_archivo(&dentro).unwrap(),
                VeredictoMalware::Malware,
                &["prueba".to_owned()],
            )
            .unwrap();
        assert!(preparar(&zip, &gate, &tmp, &aplicaciones).await.is_err());
        assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
        // Con dos no se adivina cuál es.
        std::fs::copy(&dentro, b.join("fuera/Otro.zip")).unwrap();
        assert_eq!(envuelto(&b.join("fuera")), None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn monta_una_imagen_y_la_suelta() {
        let b = base("dmg");
        let dentro = b.join("dentro");
        app(&dentro, "Imagen", "org.imagen", "1.5");
        std::os::unix::fs::symlink("/Applications", dentro.join("Applications")).unwrap();
        let dmg = b.join("Imagen.dmg");
        let creada = Orden::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .arg(&dentro)
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(creada.success());
        let aplicaciones = b.join("Aplicaciones");
        std::fs::create_dir_all(&aplicaciones).unwrap();
        let p = preparar(&dmg, &limpio(&dmg), &b.join("tmp"), &aplicaciones)
            .await
            .unwrap();
        assert_eq!(p.nombre, "Imagen");
        assert!(instalar(&p).await.unwrap().ruta.is_dir());
        drop(p);
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn una_imagen_se_monta_para_mirarla_y_se_expulsa_al_soltarla() {
        let b = base("montar");
        std::fs::create_dir_all(b.join("dentro")).unwrap();
        std::fs::write(b.join("dentro/nota.txt"), "hola").unwrap();
        let dmg = b.join("Notas.dmg");
        let creada = Orden::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .arg(b.join("dentro"))
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(creada.success());
        let m = montar(&dmg, &limpio(&dmg), &b.join("tmp")).await.unwrap();
        let nota = m.carpeta().join("nota.txt");
        assert_eq!(std::fs::read_to_string(&nota).unwrap(), "hola");
        assert!(std::fs::write(&nota, "otra").is_err(), "solo para leer");
        drop(m);
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);
        // Al cerrar la app se expulsa aunque alguien la siga usando, y no se monta ninguna más.
        let m = montar(&dmg, &limpio(&dmg), &b.join("tmp")).await.unwrap();
        assert!(m.sigue());
        let cierre = Cierre::de(b.join("tmp"));
        cierre.recoger(Duration::from_secs(20));
        assert!(!m.sigue());
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);
        assert!(
            montar(&dmg, &limpio(&dmg), &b.join("tmp")).await.is_err(),
            "la app se está cerrando"
        );
        drop((m, cierre));
        // Ni un comprimido es una imagen, ni una sin analizar se monta.
        assert!(
            montar(&b.join("x.zip"), &limpio(&dmg), &b.join("tmp"))
                .await
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Una de muestra, instalada sin querer, dejaba una carpeta en las Aplicaciones de quien pasaba las pruebas.
    #[tokio::test]
    async fn una_de_muestra_no_se_puede_instalar() {
        let muestra = Preparada::de_muestra("App", "2", Firma::Anonima, None);
        let carpeta = muestra.destino.parent().expect("carpeta").to_owned();
        assert!(carpeta.starts_with(std::env::temp_dir()) && !carpeta.exists());
        assert!(instalar(&muestra).await.is_err());
        assert!(!carpeta.exists());
    }

    #[tokio::test]
    async fn una_app_suelta_solo_vale_si_apple_la_ha_revisado() {
        let b = base("suelta");
        let aplicaciones = b.join("Aplicaciones");
        std::fs::create_dir_all(&aplicaciones).unwrap();
        app(&b.join("Descarga/Mac"), "Suelta", "org.suelta", "1");
        let gate = Gate::nueva(crate::store::Store::en_memoria().unwrap(), b.join("c"));
        for cual in [b.join("Descarga"), b.join("Descarga/Mac/Suelta.app")] {
            let error = preparar(&cual, &gate, &b.join("tmp"), &aplicaciones)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("no la ha revisado"), "{error}");
        }
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn un_paquete_sin_revisar_no_llega_al_instalador() {
        let b = base("pkg");
        std::fs::create_dir_all(b.join("raiz")).unwrap();
        std::fs::write(b.join("raiz/x"), "x").unwrap();
        let pkg = b.join("Cosa.pkg");
        let hecho = Orden::new("/usr/bin/pkgbuild")
            .args(["--quiet", "--identifier", "org.cosa", "--root"])
            .arg(b.join("raiz"))
            .arg(&pkg)
            .status()
            .unwrap();
        assert!(hecho.success());
        // Ni suelto ni dentro de una imagen, que es como suelen venir.
        std::fs::create_dir_all(b.join("imagen/Mac")).unwrap();
        std::fs::copy(&pkg, b.join("imagen/Mac/Cosa.pkg")).unwrap();
        let dmg = b.join("Cosa.dmg");
        let hecha = Orden::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .arg(b.join("imagen"))
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(hecha.success());
        for cual in [&pkg, &dmg] {
            let error = buscar(cual, &limpio(cual), &b.join("tmp"), &b)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("no ha revisado"), "{error}");
        }
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&b);
        // Lo que dice `spctl`: la revisión tiene que ir en su propia línea.
        let bien = "x.pkg: accepted\nsource=Notarized Developer ID\norigin=Developer ID Installer: Ana Pi (ABCDE12345)\n";
        assert_eq!(autor_del_paquete(bien).as_deref(), Some("Ana Pi"));
        for mal in [
            "x.pkg: rejected\nsource=Unnotarized Developer ID\norigin=Developer ID Installer: Ana Pi (ABCDE12345)",
            "source=Notarized Developer ID.pkg: rejected\norigin=Developer ID Installer: Ana Pi (ABCDE12345)",
            "source=Notarized Developer ID",
        ] {
            assert_eq!(autor_del_paquete(mal), None);
        }
    }

    #[tokio::test]
    async fn solo_abre_lo_que_se_analizo() {
        let b = base("cambiado");
        let zip = b.join("Prueba.zip");
        app(&b.join("dentro"), "Prueba", "org.prueba", "2.0");
        comprimir(&b.join("dentro"), &zip);
        let store = crate::store::Store::en_memoria().unwrap();
        let huella = crate::hash::sha256_archivo(&zip).unwrap();
        store
            .guardar_en_cache(&huella, VeredictoMalware::Malware, &["prueba".to_owned()])
            .unwrap();
        let gate = Gate::nueva(store, b.join("cuarentena"));
        // Un resto de otra sesión se recoge al empezar.
        // El 4294967295 no es de ningún proceso; el 1 siempre está en marcha.
        std::fs::create_dir_all(b.join("tmp/4294967295-0/dentro")).unwrap();
        std::fs::create_dir_all(b.join("tmp/1-0/dentro")).unwrap();
        let error = preparar(&zip, &gate, &b.join("tmp"), &b).await.unwrap_err();
        assert!(error.to_string().contains("análisis"), "{error}");
        assert!(
            b.join("tmp/1-0").is_dir(),
            "otra copia de la app lo está usando"
        );
        assert_eq!(std::fs::read_dir(b.join("tmp")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn si_el_cambio_falla_vuelve_la_anterior() {
        let b = base("vuelta");
        let destino = app(&b, "Prueba", "org.prueba", "1.0");
        assert!(cambiar(&b.join("no-existe.app"), &destino, quien(&destino)).is_err());
        assert!(destino.join("Contents/MacOS/x").is_file());
        // Otra app puesta en su sitio después de preguntar se queda donde estaba.
        let nueva = app(&b, "Nueva", "org.prueba", "2.0");
        let error = cambiar(&nueva, &destino, Some((0, 0))).unwrap_err();
        assert!(error.to_string().contains("no es la misma"), "{error}");
        assert!(cambiar(&nueva, &destino, None).is_err());
        std::fs::remove_dir_all(&nueva).unwrap();
        assert!(destino.join("Contents/MacOS/x").is_file());
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Si se devuelve, tiene que volver a Aplicaciones y no a la carpeta oculta en la que se apartó.
    #[test]
    fn de_la_version_anterior_se_apunta_su_sitio_y_no_donde_se_aparto() {
        let b = base("anterior");
        let destino = app(&b, "Prueba", "org.prueba", "1.0");
        let otra = b.join("otra");
        std::fs::create_dir_all(&otra).unwrap();
        let nueva = app(&otra, "Nueva", "org.prueba", "2.0");
        let tirada = cambiar(&nueva, &destino, quien(&destino)).unwrap().unwrap();
        assert_eq!(tirada.de, destino);
        assert!(tirada.a.join("Contents/MacOS/x").is_file());
        assert!(destino.is_dir() && !nueva.exists());
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn solo_se_instala_sin_preguntar_lo_revisado_que_no_sustituye_nada() {
        let de = |firma, anterior| Preparada::de_muestra("X", "1", firma, anterior).sin_dudas();
        assert!(de(Firma::Notarizada("Ana".into()), None));
        assert!(!de(Firma::Notarizada("Ana".into()), Some("0.9")));
        assert!(!de(Firma::Identificada("Ana".into()), None));
        assert!(!de(Firma::Anonima, None));
    }

    #[test]
    fn los_nombres_que_enganan_no_valen() {
        assert!("Firefox\u{202e}gpj.app".chars().any(invisible));
        assert!("linea\nsource=Notarized.app".chars().any(invisible));
        assert!("Caza\u{34f}mar.app".chars().any(invisible));
        // Con las tildes juntas o sueltas, como las guarda el Mac.
        assert!(!"Año Ñandú 2.app".chars().any(invisible));
        assert!(!"An\u{303}o.app".chars().any(invisible));
    }

    #[test]
    fn ni_enlaces_ni_varias_apps() {
        let b = base("varias");
        std::os::unix::fs::symlink("/Applications", b.join("Falsa.app")).unwrap();
        assert!(unica_app(&b).is_err());
        app(&b, "Una", "a", "1");
        assert!(unica_app(&b).unwrap().ends_with("Una.app"));
        app(&b, "Dos", "b", "1");
        assert!(unica_app(&b).unwrap_err().to_string().contains("2 apps"));
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn no_sustituye_a_una_firmada_por_otro() {
        let b = base("firmada");
        let aplicaciones = b.join("Aplicaciones");
        std::fs::create_dir_all(&aplicaciones).unwrap();
        // Una de Apple: tiene firmante, pero no es un desarrollador identificado.
        let suya = aplicaciones.join("Calculator.app");
        let copiada = Orden::new("/bin/cp")
            .args(["-RX", "/System/Applications/Calculator.app"])
            .arg(&suya)
            .status()
            .unwrap();
        assert!(copiada.success());
        app(
            &b.join("dentro"),
            "Calculator",
            "com.apple.calculator",
            "99",
        );
        let zip = b.join("Calculator.zip");
        comprimir(&b.join("dentro"), &zip);
        let error = preparar(&zip, &limpio(&zip), &b.join("tmp"), &aplicaciones)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("comparar"), "{error}");

        // Una sin firma sí se actualiza.
        std::fs::remove_dir_all(&suya).unwrap();
        app(&aplicaciones, "Calculator", "com.apple.calculator", "1");
        let p = preparar(&zip, &limpio(&zip), &b.join("tmp"), &aplicaciones)
            .await
            .unwrap();
        assert_eq!(p.anterior.as_deref(), Some("1"));
        assert!(
            !p.mismo_autor,
            "sin firma no consta que sea del mismo autor"
        );
        drop(p);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn reconoce_al_desarrollador_identificado() {
        let texto = "Identifier=x\nAuthority=Developer ID Application: Ada Ejemplo (A1B2C3D4E5)\nAuthority=Apple Root CA";
        let (certificado, nombre, equipo) = autor_de(texto).unwrap();
        assert_eq!(
            (nombre.as_str(), equipo.as_str()),
            ("Ada Ejemplo", "A1B2C3D4E5")
        );
        assert_eq!(autor_de("Signature=adhoc"), None);
        assert_eq!(
            autor_de("Authority=Developer ID Application: Sin equipo"),
            None
        );
        // Unas comillas en el nombre no pueden cambiar lo que se exige.
        assert!(exigencia(&certificado, &equipo).contains(r#"= "A1B2C3D4E5""#));
        assert!(exigencia(r#"a" or "b"#, "x").contains(r#""a\" or \"b""#));
    }

    #[test]
    fn cada_paquete_va_por_su_camino() {
        let de = |n: &str| {
            let r = Path::new(n);
            (instalable(r), de_instalador(r), montable(r))
        };
        assert_eq!(de("Faro.DMG"), (true, false, true));
        assert_eq!(de("Faro.zip"), (true, false, false));
        assert_eq!(de("disco.iso"), (false, false, true));
        // El del Instalador puede cambiar el sistema entero: nunca por el camino de las apps.
        assert_eq!(de("Faro.Pkg"), (false, true, false));
        for otro in [
            "Faro.pkg.txt",
            "Faro.app",
            "pkg",
            ".dmg",
            "Faro.exe",
            "Faro.mpkg",
        ] {
            assert_eq!(de(otro), (false, false, false), "{otro}");
        }
    }
}

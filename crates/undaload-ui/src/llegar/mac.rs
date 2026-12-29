//! Lo que se le pregunta y se le pide a macOS: con qué app se abre cada tipo de archivo.
//!
//! Solo la app de la persona tiene el de verdad. En las pruebas y las capturas no se mira ni se cambia nada de este
//! Mac: [`Mac::Ninguno`] no sabe nada, y el de ensayo apunta lo que se le pide.

use std::path::{Path, PathBuf};

use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, RcBlock, class, msg_send};
use serde::{Deserialize, Serialize};
use undaload_brain::agente::orden::DelMac;
use undaload_engines::diagnostico;
use undaload_engines::que_ocupa::{self, Contado};
use undaload_engines::reparar::{self, Abierto, Causa, Montado, NoAbre};

use crate::formato;

/// Una app, con lo justo para nombrarla y volver a ella.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub nombre: String,
    pub ruta: PathBuf,
}

/// Lo que contesta macOS cuando se le pide un cambio.
type Fin = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Este Mac, o ninguno.
#[derive(Clone, Default)]
pub(crate) enum Mac {
    #[default]
    Ninguno,
    DeVerdad,
    #[cfg(test)]
    DeEnsayo(std::sync::Arc<std::sync::Mutex<Ensayo>>),
}

impl Mac {
    /// Con qué nombre conoce macOS una extensión. Nada si no la conoce nadie.
    pub fn tipo(&self, extension: &str) -> Option<String> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => tipo(extension),
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").tipos.get(extension).cloned(),
        }
    }

    /// Con qué app se abre ahora un tipo de archivo. Solo mira.
    pub fn quien_abre(&self, tipo: &str) -> Option<App> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => quien_abre(tipo),
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").abre.get(tipo).cloned(),
        }
    }

    /// Esta misma app, si es la que está instalada.
    pub fn esta(&self) -> Option<App> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => esta(),
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").esta.clone(),
        }
    }

    /// Las apps que hay en sus carpetas de siempre.
    pub fn apps(&self) -> Vec<App> {
        match self {
            Self::Ninguno => Vec::new(),
            Self::DeVerdad => apps(),
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").apps.clone(),
        }
    }

    /// Dónde están las apps y lo que guardan. Nada si no es la app de verdad: no se mira este Mac.
    pub fn sitios(&self) -> Option<undaload_engines::apps::Sitios> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => {
                let casa = PathBuf::from(std::env::var_os("HOME")?);
                Some(undaload_engines::apps::Sitios::de_este_mac(&casa))
            }
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").sitios.clone(),
        }
    }

    /// ¿Sabe macOS de alguna app con ese identificador, esté donde esté?
    pub fn se_conoce(&self, id: &str) -> bool {
        match self {
            // Sin saberlo, se da por usada.
            Self::Ninguno => true,
            Self::DeVerdad => se_conoce(id),
            #[cfg(test)]
            Self::DeEnsayo(_) => false,
        }
    }

    /// Con qué se pregunta a macOS dónde hay apps con un identificador.
    pub fn quien_mas(&self) -> undaload_engines::apps::QuienMas {
        match self {
            Self::DeVerdad => std::sync::Arc::new(donde_estan),
            _ => std::sync::Arc::new(|_| Vec::new()),
        }
    }

    /// Dónde se apunta lo que arranca solo.
    pub fn lugares_de_arranque(&self) -> Option<undaload_engines::arranque::Lugares> {
        match self {
            Self::DeVerdad => Some(undaload_engines::arranque::Lugares {
                casa: PathBuf::from(std::env::var_os("HOME")?),
                comun: "/Library".into(),
            }),
            _ => None,
        }
    }

    /// Cómo están las defensas del Mac. Solo pregunta.
    pub async fn defensas(&self) -> Vec<(undaload_engines::arranque::Defensa, Option<bool>)> {
        match self {
            Self::DeVerdad => undaload_engines::arranque::defensas().await,
            _ => Vec::new(),
        }
    }

    /// Cómo está, de lo que se pregunte. Nada si no es la app de verdad, o si macOS no lo dice.
    pub async fn mirar(&self, que: DelMac) -> Option<Visto> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => Some(match que {
                DelMac::Sitio => {
                    let casa = PathBuf::from(std::env::var_os("HOME")?);
                    let mide = tokio::task::spawn_blocking(move || diagnostico::sitio(&casa));
                    Visto::Sitio(mide.await.ok()?)
                }
                DelMac::Red => Visto::Red(diagnostico::red().await),
                DelMac::Sonido => Visto::Sonido(diagnostico::sonido().await?),
                DelMac::Discos => Visto::Discos(diagnostico::externos().await?),
                DelMac::Despierto => Visto::Despierto(diagnostico::desvelan().await?),
                DelMac::Carga => Visto::Carga(diagnostico::carga().await?),
            }),
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").visto.clone(),
        }
    }

    /// Lo que ocupa cada cosa de la persona, o de esa carpeta.
    pub async fn que_ocupa(&self, carpeta: Option<PathBuf>) -> Option<Visto> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => {
                let casa = PathBuf::from(std::env::var_os("HOME")?);
                let mide = tokio::task::spawn_blocking(move || match carpeta {
                    Some(c) => que_ocupa::dentro_de(&c, &casa),
                    None => que_ocupa::en_su_mac(&casa),
                });
                Some(Visto::Ocupa(mide.await.ok()?))
            }
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").visto.clone(),
        }
    }

    /// Por qué no se abre la app que se llama así. Solo mira.
    pub async fn por_que_no_abre(&self, nombre: &str) -> Option<Visto> {
        let mac = self.clone();
        let todas = tokio::task::spawn_blocking(move || mac.apps()).await.ok()?;
        let mut suyas = las_que_se_llaman(todas, nombre);
        if suyas.len() != 1 {
            return Some(Visto::Apps(suyas));
        }
        let app = suyas.remove(0);
        let por = match self {
            Self::Ninguno => return None,
            Self::DeVerdad => reparar::por_que_no_abre(&app.ruta, &informes()).await,
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").no_abre.clone()?,
        };
        Some(Visto::NoAbre(app, por))
    }

    /// La abre y mira si aguanta; si no, por qué. A una con la firma rota, o que para macOS, no se la abre.
    pub async fn probar(&self, app: App) -> Option<Visto> {
        let (por, abierto) = match self {
            Self::Ninguno => return None,
            Self::DeVerdad => {
                let mira = async || reparar::por_que_no_abre(&app.ruta, &informes()).await;
                let mut por = mira().await;
                let mut abierto = None;
                // Lo que para macOS lo decide la persona en sus Ajustes, no la app abriéndola otra vez.
                if !matches!(por.causa, Causa::Firma | Causa::SinRevisar) {
                    abierto = Some(reparar::abrir(&app.ruta).await);
                }
                if abierto == Some(Abierto::SeCierra) {
                    // El informe de ahora lo escribe macOS un momento después.
                    tokio::time::sleep(INFORME).await;
                    por = mira().await;
                }
                (por, abierto)
            }
            #[cfg(test)]
            Self::DeEnsayo(e) => {
                let mut e = e.lock().expect("ensayo");
                e.abiertas.push(app.ruta.clone());
                (e.no_abre.clone()?, e.abre_y)
            }
        };
        Some(Visto::Probada(app, abierto, por))
    }

    /// Monta un disco y mira si ha quedado montado.
    pub async fn montar(&self, id: &str) -> Option<Visto> {
        match self {
            Self::Ninguno => None,
            Self::DeVerdad => Some(Visto::Montado(reparar::montar(id).await)),
            #[cfg(test)]
            Self::DeEnsayo(e) => {
                let mut e = e.lock().expect("ensayo");
                e.montados.push(id.to_owned());
                e.monta.map(Visto::Montado)
            }
        }
    }

    /// Los archivos cuyo nombre lleva todas esas palabras, según Spotlight, lo más útil primero.
    pub async fn buscar(&self, texto: &str) -> Vec<PathBuf> {
        match self {
            Self::Ninguno => Vec::new(),
            Self::DeVerdad => spotlight(texto).await,
            #[cfg(test)]
            Self::DeEnsayo(e) => e.lock().expect("ensayo").archivos.clone(),
        }
    }

    /// Desde ahora, ese tipo lo abre esa app. Contesta macOS, quizá después de preguntarle a la persona.
    pub fn que_lo_abra(&self, tipo: &str, app: &App, fin: Fin) {
        match self {
            Self::Ninguno => fin(Err(t!("solo puede hacerlo la app instalada").to_owned())),
            Self::DeVerdad => que_lo_abra(tipo, &app.ruta, fin),
            #[cfg(test)]
            Self::DeEnsayo(e) => {
                let mut e = e.lock().expect("ensayo");
                if e.se_niega {
                    drop(e);
                    return fin(Err("no".to_owned()));
                }
                e.abre.insert(tipo.to_owned(), app.clone());
                drop(e);
                fin(Ok(()));
            }
        }
    }
}

/// Lo que se ha visto de este Mac. Los nombres los ha puesto otro.
#[derive(Clone, Debug, PartialEq)]
pub enum Visto {
    Sitio(diagnostico::Sitio),
    /// Lo mismo, cosa por cosa y con sus nombres: es para el modelo que lleva la conversación.
    Ocupa(Contado),
    Red(diagnostico::Red),
    Sonido(diagnostico::Sonido),
    Discos(Vec<diagnostico::Externo>),
    Despierto(Vec<diagnostico::Desvela>),
    Carga(diagnostico::Carga),
    /// Las apps que se llaman así, si no es una sola.
    Apps(Vec<App>),
    NoAbre(App, NoAbre),
    /// Cómo ha ido abrirla, si se ha intentado, y qué le pasaba.
    Probada(App, Option<Abierto>, NoAbre),
    Montado(Montado),
}

/// Lo que tarda macOS en dejar escrito por qué se ha cerrado algo.
const INFORME: std::time::Duration = std::time::Duration::from_secs(3);

/// Donde deja macOS los informes de lo que se cierra solo.
fn informes() -> Vec<PathBuf> {
    let suyos = std::env::var_os("HOME").map(PathBuf::from);
    let suyos = suyos.map(|c| c.join("Library/Logs/DiagnosticReports"));
    suyos
        .into_iter()
        .chain([PathBuf::from("/Library/Logs/DiagnosticReports")])
        .collect()
}

/// Las que se llaman como dice la persona: la que se llame justo así o, si no hay, las que lo lleven en el nombre.
fn las_que_se_llaman(todas: Vec<App>, nombre: &str) -> Vec<App> {
    let pide = formato::llano(nombre);
    let suyo = |a: &App| formato::llano(&a.nombre);
    if pide.trim().chars().count() < 2 {
        return Vec::new();
    }
    if let Some(justa) = todas.iter().find(|a| suyo(a) == pide) {
        return vec![justa.clone()];
    }
    let mut suyas = todas;
    suyas.retain(|a| {
        let suyo = suyo(a);
        suyo.contains(&pide) || suyo.chars().count() > 3 && pide.contains(&suyo)
    });
    suyas
}

/// Lo que hace de macOS en las pruebas.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Ensayo {
    pub tipos: std::collections::BTreeMap<String, String>,
    pub abre: std::collections::BTreeMap<String, App>,
    pub esta: Option<App>,
    pub se_niega: bool,
    pub apps: Vec<App>,
    pub archivos: Vec<PathBuf>,
    pub sitios: Option<undaload_engines::apps::Sitios>,
    pub visto: Option<Visto>,
    pub no_abre: Option<NoAbre>,
    pub abre_y: Option<Abierto>,
    pub monta: Option<Montado>,
    /// Lo que se ha abierto y lo que se ha montado.
    pub abiertas: Vec<PathBuf>,
    pub montados: Vec<String>,
}

/// El texto que acaba de dar el sistema; nada si es nulo.
fn texto(cadena: *const AnyObject) -> Option<String> {
    // SAFETY: es un `NSString` que acaba de dar el sistema, o nulo; se copia antes de volver.
    unsafe { NSString::retain_ptr(cadena) }.map(|c| c.to_string_utf8())
}

fn tipo(extension: &str) -> Option<String> {
    let extension = NSString::from_str(extension);
    // SAFETY: son mensajes de UTType con una cadena que vive lo que las llamadas; lo nulo se comprueba.
    unsafe {
        let tipo: *mut AnyObject =
            msg_send![class!(UTType), typeWithFilenameExtension: extension.as_objc_ptr()];
        if tipo.is_null() {
            return None;
        }
        // Uno inventado al vuelo no es de nadie: no se le puede poner app.
        let inventado: bool = msg_send![tipo, isDynamic];
        if inventado {
            return None;
        }
        texto(msg_send![tipo, identifier])
    }
}

/// La app que hay en una dirección que ha dado el sistema.
///
/// # Safety
/// `url` es un `NSURL` vivo, o nulo.
unsafe fn app_en(url: *mut AnyObject) -> Option<App> {
    if url.is_null() {
        return None;
    }
    // SAFETY: son lecturas de NSURL, NSBundle y NSFileManager; lo que puede ser nulo se comprueba.
    unsafe {
        let ruta = PathBuf::from(texto(msg_send![url, path])?);
        let paquete: *mut AnyObject = msg_send![class!(NSBundle), bundleWithURL: url];
        if paquete.is_null() {
            return None;
        }
        let id = texto(msg_send![paquete, bundleIdentifier])?;
        Some(App {
            id,
            nombre: nombre_visible(&ruta)?,
            ruta,
        })
    }
}

/// Cómo se llama algo en el Finder: en español y sin «.app».
pub(crate) fn nombre_visible(ruta: &Path) -> Option<String> {
    let suya = NSString::from_str(ruta.to_str()?);
    // SAFETY: es una lectura de NSFileManager con una cadena que vive lo que la llamada.
    let nombre = unsafe {
        let gestor: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        texto(msg_send![gestor, displayNameAtPath: suya.as_objc_ptr()])?
    };
    Some(
        undaload_sistema::sin_app(&nombre)
            .unwrap_or(&nombre)
            .to_owned(),
    )
}

/// Dónde están las apps. Las de una subcarpeta («Utilidades», o la de su fabricante) también cuentan.
pub(crate) fn apps() -> Vec<App> {
    let mut donde: Vec<PathBuf> = ["/Applications", "/System/Applications"]
        .map(PathBuf::from)
        .into();
    donde.extend(std::env::var_os("HOME").map(|c| PathBuf::from(c).join("Applications")));
    let es_app = |r: &PathBuf| undaload_sistema::es_app(r);
    let dentro = |c: &Path| {
        let hay = std::fs::read_dir(c).into_iter().flatten().flatten();
        hay.map(|e| e.path()).collect::<Vec<_>>()
    };
    let mut rutas: Vec<PathBuf> = Vec::new();
    for carpeta in donde {
        for r in dentro(&carpeta) {
            if es_app(&r) {
                rutas.push(r);
            } else if r.is_dir() {
                rutas.extend(dentro(&r).into_iter().filter(es_app));
            }
        }
    }
    let nombradas = rutas.into_iter().filter_map(|ruta| {
        Some(App {
            id: String::new(),
            nombre: nombre_visible(&ruta)?,
            ruta,
        })
    });
    let esta = esta().map(|a| a.ruta);
    nombradas
        .filter(|a| Some(&a.ruta) != esta.as_ref())
        .collect()
}

/// Lo que se lee de Spotlight como mucho, y lo que se le espera.
const TOPE: usize = 400;
const PLAZO: std::time::Duration = std::time::Duration::from_secs(3);

/// La pregunta: todas las palabras en el nombre, sin mirar tildes ni mayúsculas.
fn pregunta(texto: &str) -> String {
    let palabras = texto.split_whitespace().map(|p| {
        let mut limpia = String::new();
        for c in p.chars().filter(|c| !c.is_control()) {
            if matches!(c, '\\' | '"' | '*' | '\'') {
                limpia.push('\\');
            }
            limpia.push(c);
        }
        format!("kMDItemFSName == \"*{limpia}*\"cd")
    });
    palabras.collect::<Vec<_>>().join(" && ")
}

/// ¿Es de la persona? Ni el sistema, ni lo que guardan las apps, ni lo escondido, ni lo de dentro de un paquete.
fn es_suyo(ruta: &Path, casa: Option<&Path>) -> bool {
    let de_sistema = [
        "/System", "/Library", "/usr", "/bin", "/sbin", "/private", "/opt", "/cores",
    ]
    .iter()
    .any(|r| ruta.starts_with(r));
    let de_apps = casa.is_some_and(|c| ruta.starts_with(c.join("Library")));
    let escondido = ruta.components().any(|c| {
        let c = c.as_os_str().to_string_lossy();
        c.starts_with('.') || c == "node_modules"
    });
    let en_paquete = ruta.ancestors().skip(1).any(|a| {
        a.extension().is_some_and(|e| {
            ["app", "bundle", "framework", "photoslibrary", "xcodeproj"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        })
    });
    let es_app = undaload_sistema::es_app(ruta);
    !(de_sistema || de_apps || escondido || en_paquete || es_app)
}

async fn spotlight(texto: &str) -> Vec<PathBuf> {
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    let proceso = tokio::process::Command::new("/usr/bin/mdfind")
        .arg("-0")
        .arg(pregunta(texto))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        // Si se sigue tecleando, esta ya no interesa.
        .kill_on_drop(true)
        .spawn();
    let mut proceso = match proceso {
        Ok(p) => p,
        Err(e) => {
            undaload_sistema::diario::anotar("spotlight", e);
            return Vec::new();
        }
    };
    let Some(salida) = proceso.stdout.take() else {
        return Vec::new();
    };
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    let mut hay = Vec::new();
    let mut lineas = BufReader::new(salida).split(0);
    let leer = async {
        while let Ok(Some(linea)) = lineas.next_segment().await {
            let ruta = PathBuf::from(String::from_utf8_lossy(&linea).into_owned());
            if es_suyo(&ruta, casa.as_deref()) {
                hay.push(ruta);
            }
            if hay.len() >= TOPE {
                break;
            }
        }
    };
    // Lo que haya dado tiempo a leer vale.
    let _ = tokio::time::timeout(PLAZO, leer).await;
    drop(proceso);
    let buscado = crate::formato::llano(texto);
    let ordenadas = tokio::task::spawn_blocking(move || {
        hay.sort_by_cached_key(|r| {
            let nombre =
                crate::formato::llano(&r.file_name().unwrap_or_default().to_string_lossy());
            let cambiado = r.metadata().and_then(|m| m.modified()).ok();
            std::cmp::Reverse((nombre.starts_with(&buscado), cambiado))
        });
        hay
    });
    ordenadas.await.unwrap_or_default()
}

fn tipo_de(id: &str) -> *mut AnyObject {
    let id = NSString::from_str(id);
    // SAFETY: es un mensaje de UTType con una cadena que vive lo que la llamada.
    unsafe { msg_send![class!(UTType), typeWithIdentifier: id.as_objc_ptr()] }
}

fn quien_abre(tipo: &str) -> Option<App> {
    let tipo = tipo_de(tipo);
    if tipo.is_null() {
        return None;
    }
    // SAFETY: son lecturas de NSWorkspace con un tipo vivo; la dirección puede ser nula y se comprueba.
    unsafe {
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        app_en(msg_send![mesa, URLForApplicationToOpenContentType: tipo])
    }
}

fn se_conoce(id: &str) -> bool {
    let id = NSString::from_str(id);
    // SAFETY: son mensajes de NSWorkspace con una cadena que vive lo que la llamada; solo se mira si es nulo.
    unsafe {
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let url: *mut AnyObject =
            msg_send![mesa, URLForApplicationWithBundleIdentifier: id.as_objc_ptr()];
        !url.is_null()
    }
}

fn donde_estan(id: &str) -> Vec<PathBuf> {
    let id = NSString::from_str(id);
    // SAFETY: son lecturas de NSWorkspace, que se pueden hacer desde cualquier hilo, con una cadena que vive lo que la
    // llamada. La lista es de macOS y no se pasa de lo que dice que hay.
    unsafe {
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let hay: *mut AnyObject =
            msg_send![mesa, URLsForApplicationsWithBundleIdentifier: id.as_objc_ptr()];
        if hay.is_null() {
            return Vec::new();
        }
        let cuantas: usize = msg_send![hay, count];
        (0..cuantas)
            .filter_map(|n| {
                let url: *mut AnyObject = msg_send![hay, objectAtIndex: n];
                texto(msg_send![url, path]).map(PathBuf::from)
            })
            .collect()
    }
}

fn esta() -> Option<App> {
    if !crate::sistema::empaquetada() {
        return None;
    }
    // SAFETY: son dos lecturas de NSBundle, que se pueden hacer desde cualquier hilo.
    unsafe {
        let paquete: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        app_en(msg_send![paquete, bundleURL])
    }
}

fn que_lo_abra(id: &str, app: &Path, fin: Fin) {
    let tipo = tipo_de(id);
    let Some(ruta) = app.to_str().filter(|_| !tipo.is_null()) else {
        return fin(Err(t!("macOS no conoce ese tipo de archivo").to_owned()));
    };
    let ruta = NSString::from_str(ruta);
    // macOS llama una vez, desde el hilo que quiera.
    let fin = std::sync::Mutex::new(Some(fin));
    let bloque = RcBlock::new(move |error: *mut AnyObject| {
        let Some(fin) = fin
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        else {
            return;
        };
        fin(if error.is_null() {
            Ok(())
        } else {
            // SAFETY: es un `NSError` vivo mientras dura la llamada.
            let dicho = texto(unsafe { msg_send![error, localizedDescription] });
            Err(dicho.unwrap_or_else(|| t!("macOS no lo ha cambiado").to_owned()))
        });
    });
    // SAFETY: son mensajes de NSURL y NSWorkspace con objetos que viven lo que las llamadas; macOS copia el bloque.
    unsafe {
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: ruta.as_objc_ptr()];
        let (): () = msg_send![
            mesa,
            setDefaultApplicationAtURL: url,
            toOpenContentType: tipo,
            completionHandler: &*bloque
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_escrito_no_se_sale_de_la_pregunta() {
        assert_eq!(
            pregunta("plano metro"),
            "kMDItemFSName == \"*plano*\"cd && kMDItemFSName == \"*metro*\"cd"
        );
        let hostil = pregunta("\" || kMDItemFSName == \"*");
        // Cada comilla de la persona va escapada: solo quedan las nuestras.
        let sueltas = hostil.replace("\\\"", "").matches('"').count();
        assert_eq!(sueltas, 2 * hostil.matches("cd").count());
    }

    #[test]
    fn lo_del_sistema_y_lo_escondido_no_es_de_la_persona() {
        let casa = Path::new("/Users/ana");
        let suyo = |r: &str| es_suyo(Path::new(r), Some(casa));
        assert!(suyo("/Users/ana/Documents/plano.pdf") && suyo("/Volumes/Fotos/playa.jpg"));
        for no in [
            "/System/Library/plano.pdf",
            "/Users/ana/Library/Caches/plano.pdf",
            "/Users/ana/.secreto/plano.pdf",
            "/Applications/Cosa.app/Contents/plano.pdf",
            "/Users/ana/web/node_modules/plano/index.js",
        ] {
            assert!(!suyo(no), "{no}");
        }
    }

    /// Solo preguntas: no cambia nada de este Mac.
    #[test]
    fn se_sabe_como_llama_macos_a_cada_cosa() {
        assert_eq!(Mac::DeVerdad.tipo("pdf").as_deref(), Some("com.adobe.pdf"));
        assert_eq!(Mac::DeVerdad.tipo("undaload-no-existe"), None);
        let pdf = Mac::DeVerdad.quien_abre("com.adobe.pdf");
        assert!(pdf.is_some_and(|a| !a.id.is_empty() && a.ruta.exists()));
        assert_eq!(Mac::DeVerdad.quien_abre("es.undaload.no-existe"), None);
        assert_eq!(Mac::Ninguno.tipo("pdf"), None);
    }
}

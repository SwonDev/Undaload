//! Qué programa trae un paquete, sin instalarlo ni ejecutar nada suyo: cómo se llama, qué versión es, quién
//! responde de él, en qué Mac funciona, qué permisos va a pedir y qué más viene al lado.
//!
//! Una imagen de disco se monta donde no se ve y solo para leer, como al instalar, y se expulsa al acabar. De un
//! `zip` se sacan su ficha y su cabecera, y nada más. Lo que trae el paquete lo leen programas encerrados o se
//! lee aquí con sitio y límites: nada de lo que dice se da por bueno para instalar, que eso lo vuelve a comprobar
//! [`crate::instalar`].

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use undaload_sistema::{SistemaMac, VersionMac};

use crate::Result;
use crate::contenido;
use crate::fallos::{Sirve, con_arreglo};
use crate::gate::Gate;
use crate::instalar::{self, Firma};
use crate::propiedades::Propiedades;

/// Cosas que se nombran de lo que viene al lado.
const MAX_COSAS: usize = 60;
/// Un icono más grande que esto no es un icono.
const MAX_ICONO: u64 = 16 << 20;
/// Lado del que se enseña: el mayor que haga falta en una pantalla del doble de puntos.
const LADO_DE_ICONO: u32 = 256;

/// En qué procesadores funciona, por la cabecera de su ejecutable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Procesadores {
    pub apple: bool,
    pub intel: bool,
    /// Solo de los de Intel de 32 bits, que macOS ya no abre.
    pub antiguo: bool,
}

impl Procesadores {
    /// Lo que dice el principio de un ejecutable de macOS. Nada si no lo es: puede ser un guion.
    #[must_use]
    pub fn de_cabecera(c: &[u8]) -> Option<Self> {
        const APPLE: u32 = 0x0100_000c;
        const INTEL: u32 = 0x0100_0007;
        /// Las de un archivo de Java empiezan igual, y donde va cuántas hay dicen su versión.
        const MAX: usize = 20;
        let en = |i: usize| -> Option<[u8; 4]> { c.get(i..i + 4)?.try_into().ok() };
        let mut suyos = Self::default();
        let mut apuntar = |cpu: u32| match cpu {
            APPLE => suyos.apple = true,
            INTEL => suyos.intel = true,
            _ => suyos.antiguo = true,
        };
        let salto = match u32::from_be_bytes(en(0)?) {
            0xcafe_babe => 20,
            0xcafe_babf => 32,
            0xcffa_edfe | 0xcefa_edfe => {
                apuntar(u32::from_le_bytes(en(4)?));
                return Some(suyos);
            }
            _ => return None,
        };
        let cuantas = u32::from_be_bytes(en(4)?) as usize;
        if cuantas == 0 || cuantas > MAX {
            return None;
        }
        for i in 0..cuantas {
            apuntar(u32::from_be_bytes(en(8 + i * salto)?));
        }
        suyos.antiguo &= !suyos.apple && !suyos.intel;
        Some(suyos)
    }
}

/// Cómo se lleva con un Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Encaje {
    /// Funciona tal cual, o no se sabe que no.
    Va,
    /// Es de Intel y este Mac lo abre con Rosetta, que está puesto.
    ConRosetta,
    /// Es de Intel y a este Mac le falta Rosetta: macOS ofrece ponerlo al abrirla.
    FaltaRosetta,
    /// Solo es para Apple Silicon, y este Mac es de Intel.
    SoloApple,
    /// De 32 bits: macOS ya no los abre.
    Antiguo,
    /// Pide un macOS más nuevo que el que hay.
    PideMacos(String),
}

impl Encaje {
    /// ¿Tiene sentido instalarlo aquí?
    #[must_use]
    pub fn sirve(&self) -> bool {
        matches!(self, Self::Va | Self::ConRosetta | Self::FaltaRosetta)
    }

    /// Lo que hay que saber, para la persona. Nada si no hay nada que decir.
    #[must_use]
    pub fn dicho(&self) -> Option<String> {
        Some(match self {
            Self::Va => return None,
            Self::ConRosetta => "Es para Intel: en este Mac se abre con Rosetta".to_owned(),
            Self::FaltaRosetta => {
                "Es para Intel: al abrirla, macOS ofrece instalar Rosetta, que es gratis".to_owned()
            }
            Self::SoloApple => "Es solo para Apple Silicon, y este Mac es de Intel".to_owned(),
            Self::Antiguo => "Es de 32 bits, y macOS ya no los abre".to_owned(),
            Self::PideMacos(v) => format!("Pide macOS {v} o posterior"),
        })
    }
}

/// Este Mac. No cambia mientras la app está abierta.
#[must_use]
pub fn este_mac() -> SistemaMac {
    static MAC: std::sync::OnceLock<SistemaMac> = std::sync::OnceLock::new();
    *MAC.get_or_init(|| {
        // Si no se sabe qué macOS es, no se le niega nada por ser antiguo.
        SistemaMac::detectar().unwrap_or_else(|| {
            SistemaMac::nuevo(
                VersionMac::nueva(u16::MAX.into(), 0, 0),
                undaload_sistema::Arquitectura::actual(),
            )
        })
    })
}

/// Una app que viene en un paquete.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub nombre: String,
    pub identificador: String,
    pub version: Option<String>,
    /// Quién la firma. Nada si no se ha mirado: de un `zip`, se mira al instalarla.
    pub firma: Option<Firma>,
    /// Lleva una firma que no corresponde a lo que trae: no se instala.
    pub no_cuadra: bool,
    /// El equipo de quien la firma.
    pub equipo: Option<String>,
    pub procesadores: Option<Procesadores>,
    /// El macOS más antiguo en el que funciona.
    pub minimo: Option<String>,
    /// Lo que va a pedir a la persona, con palabras.
    pub permisos: Vec<String>,
    pub ocupa: u64,
}

impl App {
    /// Cómo se lleva con ese Mac.
    #[must_use]
    pub fn encaje(&self, mac: SistemaMac, rosetta: bool) -> Encaje {
        let minimo = self.minimo.as_deref().and_then(VersionMac::parsear);
        if minimo.is_some_and(|m| m > mac.version) {
            return Encaje::PideMacos(self.minimo.clone().unwrap_or_default());
        }
        match self.procesadores {
            Some(p) if p.antiguo => Encaje::Antiguo,
            Some(p) if mac.arquitectura.es_arm64() && !p.apple => {
                if rosetta {
                    Encaje::ConRosetta
                } else {
                    Encaje::FaltaRosetta
                }
            }
            Some(p) if !mac.arquitectura.es_arm64() && !p.intel => Encaje::SoloApple,
            _ => Encaje::Va,
        }
    }
}

/// Qué hay que instalar en un paquete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trae {
    App(Box<App>),
    /// Un paquete del Instalador de macOS, y quién lo firma si Apple lo ha revisado.
    Paquete(Option<String>),
    /// Una imagen de disco dentro de un comprimido: se abre al instalar.
    Imagen(String),
    /// Varias apps: no se adivina cuál se quiere.
    Varias(Vec<String>),
    Nada,
}

/// Algo que viene al lado de la app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cosa {
    pub nombre: String,
    pub ocupa: u64,
    pub carpeta: bool,
}

/// Lo que se ha visto en un paquete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mirado {
    /// Cuál es el paquete, si se ha mirado una carpeta: su ruta dentro de ella. Vacía, lo que se ha mirado. Así
    /// vale aunque la carpeta cambie de sitio.
    pub paquete: PathBuf,
    /// Es una app sin envase del que tener la huella: solo responde de ella su firma.
    pub suelta: bool,
    pub trae: Trae,
    /// Lo demás que trae, por orden.
    pub cosas: Vec<Cosa>,
    /// Las que no se nombran, por ser muchas.
    pub mas: usize,
    /// El icono de la app, en PNG. Va aparte al guardarlo.
    #[serde(skip)]
    pub icono: Option<Vec<u8>>,
}

impl Mirado {
    fn de(trae: Trae) -> Self {
        Self {
            paquete: PathBuf::new(),
            suelta: false,
            trae,
            cosas: Vec::new(),
            mas: 0,
            icono: None,
        }
    }

    /// El paquete, estando en `ruta` lo que se miró.
    #[must_use]
    pub fn en(&self, ruta: &Path) -> PathBuf {
        if self.paquete.as_os_str().is_empty() {
            ruta.to_owned()
        } else {
            ruta.join(&self.paquete)
        }
    }

    #[must_use]
    pub fn app(&self) -> Option<&App> {
        match &self.trae {
            Trae::App(app) => Some(app),
            _ => None,
        }
    }
}

/// ¿Podría traer un programa que instalar? Por su nombre: una carpeta también puede.
#[must_use]
pub fn quiza(ruta: &Path) -> bool {
    instalar::instalable(ruta) || instalar::de_instalador(ruta)
}

/// Con qué se sabe si lo que se miró sigue siendo lo que hay. Nada si ya no está.
#[must_use]
pub fn marca(ruta: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt as _;
    /// Cambia si se mira de otra manera: lo guardado antes ya no vale.
    const COMO: u32 = 1;
    let m = ruta.symlink_metadata().ok()?;
    Some(format!("{COMO}:{}:{}:{}", m.ino(), m.len(), m.mtime()))
}

/// Mira qué trae `ruta`: un paquete, o una carpeta con uno dentro. Nada si no hay ninguno.
///
/// # Errors
/// Si el análisis no lo da por limpio o no se puede abrir.
pub async fn mirar(ruta: &Path, gate: &Gate, trabajo: &Path) -> Result<Option<Mirado>> {
    let paquete = if ruta.is_dir() && !undaload_sistema::es_app(ruta) {
        let carpeta = ruta.to_owned();
        match tokio::task::spawn_blocking(move || el_de_la_carpeta(&carpeta)).await? {
            Some(suyo) => suyo,
            None => return Ok(None),
        }
    } else {
        ruta.to_owned()
    };
    let mut mirado = match instalar::extension(&paquete).as_deref() {
        Some("app") => {
            let raiz = crate::dentro::raiz(paquete.parent().ok_or("no tiene carpeta")?)?;
            let suya = raiz.join(paquete.file_name().ok_or("no tiene nombre")?);
            Mirado {
                suelta: true,
                ..de_app(&raiz, &suya).await?
            }
        }
        Some("pkg") => Mirado::de(Trae::Paquete(
            instalar::autor_de_uno_suelto(&paquete, gate, trabajo).await?,
        )),
        Some("dmg") => {
            let montada = instalar::montar(&paquete, gate, trabajo).await?;
            let visto = de_carpeta(&montada.carpeta()).await?;
            // Expulsada a medio mirar parece que no traiga nada, y eso se recordaría.
            if !montada.sigue() {
                return Err("La app se está cerrando".into());
            }
            visto
        }
        Some("zip") => de_zip(&paquete, trabajo).await?,
        _ => return Ok(None),
    };
    if paquete != ruta {
        mirado.paquete = paquete.strip_prefix(ruta)?.to_owned();
    }
    Ok(Some(mirado))
}

/// Cómo se lleva con este Mac una app que ya está en una carpeta de la que no se sale.
pub(crate) async fn encaje_de(raiz: &Path, app: &Path) -> Result<Encaje> {
    let ficha = ficha(&app.join("Contents/Info.plist")).await?;
    let (raiz, suya, lee) = (raiz.to_owned(), app.to_owned(), ficha.clone());
    let cabecera = tokio::task::spawn_blocking(move || {
        let e = suelto(lee.get("CFBundleExecutable"))?;
        leer_de(&raiz, &suya.join("Contents/MacOS").join(e), 4_096)
    })
    .await?;
    let suya = de_ficha(String::new(), &ficha, cabecera.as_deref());
    Ok(suya.encaje(este_mac(), hay_rosetta()))
}

fn leer_de(raiz: &Path, ruta: &Path, tope: u64) -> Option<Vec<u8>> {
    let abierto = crate::dentro::abrir(raiz, ruta).ok()?;
    let mut datos = Vec::new();
    abierto.take(tope).read_to_end(&mut datos).ok()?;
    Some(datos)
}

/// El paquete que viene en una carpeta, si es uno solo: junto a él suele haber un texto o una huella.
fn el_de_la_carpeta(carpeta: &Path) -> Option<PathBuf> {
    ["app", "dmg", "pkg", "zip"]
        .iter()
        .find_map(|que| match instalar::unica(carpeta, que) {
            Ok(uno) => Some(Some(uno)),
            Err(0) => None,
            // Con varios no se adivina, ni se pasa al siguiente formato.
            Err(_) => Some(None),
        })
        .flatten()
}

/// Lo que hay en una imagen ya montada.
async fn de_carpeta(dentro: &Path) -> Result<Mirado> {
    let raiz = crate::dentro::raiz(dentro)?;
    let donde = raiz.clone();
    let (apps, pkg) = tokio::task::spawn_blocking(move || {
        (
            instalar::las_de(&donde, "app"),
            instalar::unica(&donde, "pkg").ok(),
        )
    })
    .await?;
    let mut mirado = match (&apps[..], pkg) {
        ([una], _) => de_app(&raiz, una).await?,
        ([], Some(pkg)) => {
            let autor = instalar::autor_de_paquete(&pkg).await?;
            Mirado::de(Trae::Paquete(autor))
        }
        ([], None) => Mirado::de(Trae::Nada),
        (varias, _) => {
            let nombres = varias.iter().map(|a| nombre_de(a)).collect();
            Mirado::de(Trae::Varias(nombres))
        }
    };
    let suya = match &apps[..] {
        [una] => Some(una.clone()),
        _ => None,
    };
    (mirado.cosas, mirado.mas) =
        tokio::task::spawn_blocking(move || al_lado(&raiz, suya.as_deref())).await?;
    Ok(mirado)
}

/// Lo que se ve al abrir la carpeta, sin la app de la que se trata. Los atajos no cuentan.
fn al_lado(raiz: &Path, menos: Option<&Path>) -> (Vec<Cosa>, usize) {
    // Si la app va en una subcarpeta, lo de al lado es lo de esa carpeta.
    let donde = menos.and_then(Path::parent).unwrap_or(raiz);
    let mut hay = Vec::new();
    for entrada in std::fs::read_dir(donde).into_iter().flatten().flatten() {
        let (ruta, nombre) = (entrada.path(), entrada.file_name());
        let nombre = nombre.to_string_lossy();
        let Ok(tipo) = entrada.file_type() else {
            continue;
        };
        if nombre.starts_with('.') || tipo.is_symlink() || Some(ruta.as_path()) == menos {
            continue;
        }
        hay.push(Cosa {
            nombre: a_la_vista(&nombre),
            ocupa: crate::desinstalar::ocupa(&ruta),
            carpeta: tipo.is_dir() && !undaload_sistema::es_app(&ruta),
        });
    }
    recortar(hay)
}

fn recortar(mut hay: Vec<Cosa>) -> (Vec<Cosa>, usize) {
    hay.sort_by_cached_key(|c| c.nombre.to_lowercase());
    let mas = hay.len().saturating_sub(MAX_COSAS);
    hay.truncate(MAX_COSAS);
    (hay, mas)
}

/// Sin lo que no se ve: va a la pantalla.
fn a_la_vista(nombre: &str) -> String {
    nombre
        .chars()
        .filter(|c| !instalar::invisible(*c))
        .take(200)
        .collect()
}

fn nombre_de(app: &Path) -> String {
    a_la_vista(&app.file_stem().unwrap_or_default().to_string_lossy())
}

/// Una app entera en el disco. `raiz` es la carpeta de la que no se sale.
async fn de_app(raiz: &Path, app: &Path) -> Result<Mirado> {
    let ficha = ficha(&app.join("Contents/Info.plist")).await?;
    let (firma, equipo, no_cuadra) = match instalar::firma(app).await {
        Ok((firma, equipo)) => (Some(firma), equipo, false),
        Err(_) => (None, None, true),
    };
    let (raiz, suya, lee) = (raiz.to_owned(), app.to_owned(), ficha.clone());
    let (cabecera, icono, ocupa) = tokio::task::spawn_blocking(move || {
        let cabecera = suelto(lee.get("CFBundleExecutable"))
            .and_then(|e| leer_de(&raiz, &suya.join("Contents/MacOS").join(e), 4_096));
        let icono = nombre_de_icono(&lee)
            .and_then(|i| leer_de(&raiz, &suya.join("Contents/Resources").join(i), MAX_ICONO));
        (cabecera, icono, crate::desinstalar::ocupa(&suya))
    })
    .await?;
    let mut mirado = Mirado::de(Trae::App(Box::new(App {
        firma,
        equipo,
        no_cuadra,
        ocupa,
        ..de_ficha(nombre_de(app), &ficha, cabecera.as_deref())
    })));
    mirado.icono = icono.as_deref().and_then(png_de_icns);
    Ok(mirado)
}

/// Lo que se sabe de una app por su ficha y el principio de su ejecutable.
fn de_ficha(nombre: String, ficha: &BTreeMap<String, String>, cabecera: Option<&[u8]>) -> App {
    let dato = |clave: &str| {
        let suyo = ficha.get(clave)?.trim();
        (!suyo.is_empty()).then(|| a_la_vista(suyo))
    };
    App {
        nombre,
        identificador: dato("CFBundleIdentifier").unwrap_or_default(),
        version: dato("CFBundleShortVersionString").or_else(|| dato("CFBundleVersion")),
        procesadores: cabecera.and_then(Procesadores::de_cabecera),
        minimo: dato("LSMinimumSystemVersion"),
        permisos: permisos(ficha),
        ..App::default()
    }
}

/// Un nombre de archivo que no lleva a otra carpeta.
fn suelto(nombre: Option<&String>) -> Option<&str> {
    let nombre = nombre?.as_str();
    let mut partes = Path::new(nombre).components();
    let uno = matches!(partes.next(), Some(Component::Normal(_)));
    (uno && partes.next().is_none()).then_some(nombre)
}

fn nombre_de_icono(ficha: &BTreeMap<String, String>) -> Option<String> {
    suelto(ficha.get("CFBundleIconFile")).map(con_icns)
}

fn con_icns(suyo: &str) -> String {
    if suyo.to_ascii_lowercase().ends_with(".icns") {
        suyo.to_owned()
    } else {
        format!("{suyo}.icns")
    }
}

/// Lo que macOS preguntará a la persona cuando la app lo necesite, por lo que ella misma declara.
fn permisos(ficha: &BTreeMap<String, String>) -> Vec<String> {
    const TODOS: [(&str, &str); 18] = [
        ("NSCamera", "La cámara"),
        ("NSMicrophone", "El micrófono"),
        ("NSScreenCapture", "Grabar la pantalla"),
        ("NSAudioCapture", "Grabar el sonido del Mac"),
        ("NSLocation", "Dónde estás"),
        ("NSContacts", "Tus contactos"),
        ("NSCalendars", "Tu calendario"),
        ("NSReminders", "Tus recordatorios"),
        ("NSPhotoLibrary", "Tus fotos"),
        ("NSDesktopFolder", "La carpeta Escritorio"),
        ("NSDocumentsFolder", "La carpeta Documentos"),
        ("NSDownloadsFolder", "La carpeta Descargas"),
        ("NSRemovableVolumes", "Los discos externos"),
        ("NSNetworkVolumes", "Los discos de red"),
        ("NSBluetooth", "Los aparatos Bluetooth"),
        ("NSLocalNetwork", "Los aparatos de tu red"),
        ("NSAppleEvents", "Manejar otras apps"),
        ("NSSystemAdministration", "Cambiar ajustes del sistema"),
    ];
    TODOS
        .iter()
        .filter(|(clave, _)| {
            ficha
                .keys()
                .any(|k| k.starts_with(clave) && k.ends_with("UsageDescription"))
        })
        .map(|(_, dicho)| (*dicho).to_owned())
        .collect()
}

/// Los textos de la ficha de una app. La lee `plutil`, encerrado, y la escribe a su manera: una clave por línea
/// y lo que no sea suyo, con sus `&lt;`.
async fn ficha(plist: &Path) -> Result<BTreeMap<String, String>> {
    let salida = instalar::encerrado("/usr/bin/plutil", plist)?
        .args(["-convert", "xml1", "-o", "-"])
        .arg(plist)
        .stdin(Stdio::null())
        .output()
        .await?;
    if !salida.status.success() || salida.stdout.len() > 4 << 20 {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "El paquete no trae una app de Mac completa",
        ));
    }
    Ok(textos_de(&String::from_utf8_lossy(&salida.stdout)))
}

fn textos_de(xml: &str) -> BTreeMap<String, String> {
    let etiqueta = |linea: &str, que: &str| {
        // Con un solo tabulador: lo de más adentro es de otra lista.
        let suya = linea.strip_prefix(&format!("\t<{que}>"))?;
        Some(suya.strip_suffix(&format!("</{que}>"))?.to_owned())
    };
    let llano = |t: String| {
        t.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    };
    let mut hay = BTreeMap::new();
    let mut clave = None;
    for linea in xml.lines() {
        if let Some(suya) = etiqueta(linea, "key") {
            clave = Some(llano(suya));
        } else if let Some(clave) = clave.take() {
            // De lo que no es un texto de una línea basta con saber que está.
            let valor = etiqueta(linea, "string").map(llano).unwrap_or_default();
            hay.insert(clave, valor);
        }
    }
    hay
}

/// El dibujo de una app que está en el disco, en PNG y del tamaño de una fila. Nada si solo lo lleva en su catálogo de
/// recursos.
#[must_use]
pub fn icono_de(app: &Path) -> Option<Vec<u8>> {
    /// Lo que mide en una fila, en una pantalla del doble de puntos.
    const LADO: u32 = 64;
    let suyo = Propiedades::leer(&app.join("Contents/Info.plist"))?.texto("CFBundleIconFile")?;
    let nombre = con_icns(suelto(Some(&suyo))?);
    let raiz = app.join("Contents/Resources");
    png_de(&leer_de(&raiz, &raiz.join(nombre), MAX_ICONO)?, LADO)
}

/// El dibujo de un `.icns` que mejor viene, si lo lleva en PNG. Los de antes de 2009 no lo llevan.
fn png_de_icns(datos: &[u8]) -> Option<Vec<u8>> {
    png_de(datos, LADO_DE_ICONO)
}

/// El más pequeño de los que llegan a `lado`.
fn png_de(datos: &[u8], lado: u32) -> Option<Vec<u8>> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let numero = |d: &[u8], i: usize| -> Option<u32> {
        Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?))
    };
    if !datos.starts_with(b"icns") {
        return None;
    }
    let mut mejor: Option<(u32, &[u8])> = None;
    let mut resto = datos.get(8..)?;
    while let Some(mide) = numero(resto, 4) {
        let Some(suyo) = resto.get(8..mide as usize) else {
            break;
        };
        if suyo.starts_with(PNG)
            && let (Some(ancho), Some(alto)) = (numero(suyo, 16), numero(suyo, 20))
            && ancho == alto
            && (16..=1_024).contains(&ancho)
        {
            // El más pequeño de los que llegan; si ninguno llega, el más grande.
            let gana = mejor.is_none_or(|(antes, _)| {
                if antes >= lado {
                    (lado..antes).contains(&ancho)
                } else {
                    ancho > antes
                }
            });
            if gana {
                mejor = Some((ancho, suyo));
            }
        }
        resto = &resto[mide as usize..];
    }
    mejor.map(|(_, png)| png.to_vec())
}

/// Lo que trae un comprimido, por su índice: de la app solo se sacan su ficha, su ejecutable y su icono.
async fn de_zip(zip: &Path, trabajo: &Path) -> Result<Mirado> {
    let (zip, trabajo) = (zip.to_owned(), trabajo.to_owned());
    let suyo = zip.clone();
    let hay = tokio::task::spawn_blocking(move || contenido::mirar(&suyo)).await??;
    let apps = apps_de(hay.iter().map(|e| e.nombre.as_str()));
    let [app] = &apps[..] else {
        let trae = if apps.is_empty() {
            una_imagen(hay.iter().map(|e| e.nombre.as_str())).map_or(Trae::Nada, Trae::Imagen)
        } else {
            Trae::Varias(apps.iter().map(|a| nombre_de(Path::new(a))).collect())
        };
        return Ok(Mirado::de(trae));
    };
    // Una carpeta suya que se va al acabar.
    std::fs::create_dir_all(&trabajo)?;
    let paso = Paso(crate::de_paso::carpeta(&trabajo, "ficha")?);
    let sacar = |que: String, en: &'static str| {
        let (zip, destino) = (zip.clone(), paso.0.join(en));
        tokio::task::spawn_blocking(move || contenido::sacar(&zip, &que, &destino))
    };
    let plist = sacar(format!("{app}/Contents/Info.plist"), "f").await??;
    let ficha = ficha(&plist).await?;
    let cabecera = match suelto(ficha.get("CFBundleExecutable")) {
        Some(suyo) => sacar(format!("{app}/Contents/MacOS/{suyo}"), "e")
            .await?
            .ok(),
        None => None,
    };
    let icono = match nombre_de_icono(&ficha) {
        Some(i) => sacar(format!("{app}/Contents/Resources/{i}"), "i")
            .await?
            .ok(),
        None => None,
    };
    let leer = |ruta: Option<PathBuf>, tope: u64| -> Option<Vec<u8>> {
        let mut datos = Vec::new();
        let abierto = crate::dentro::abrir_suelto(&ruta?).ok()?;
        abierto.take(tope).read_to_end(&mut datos).ok()?;
        Some(datos)
    };
    let suya = format!("{app}/");
    let ocupa = hay
        .iter()
        .filter(|e| e.nombre.starts_with(&suya))
        .map(|e| e.tamano)
        .sum();
    let mut mirado = Mirado::de(Trae::App(Box::new(App {
        ocupa,
        ..de_ficha(
            nombre_de(Path::new(app)),
            &ficha,
            leer(cabecera, 4_096).as_deref(),
        )
    })));
    mirado.icono = leer(icono, MAX_ICONO).as_deref().and_then(png_de_icns);
    // Lo que va en su misma carpeta, juntando lo de cada una.
    let base = app.rsplit_once('/').map_or("", |(b, _)| b);
    let mut juntas: BTreeMap<&str, (u64, bool)> = BTreeMap::new();
    for e in hay
        .iter()
        .filter(|e| !e.carpeta && !e.nombre.starts_with(&suya))
    {
        let Some(nombre) = e.nombre.strip_prefix(base) else {
            continue;
        };
        let nombre = nombre.trim_start_matches('/');
        let (primero, dentro) = nombre
            .split_once('/')
            .map_or((nombre, false), |(p, _)| (p, true));
        if !primero.starts_with('.') && primero != "__MACOSX" {
            let suma = juntas.entry(primero).or_insert((0, dentro));
            suma.0 += e.tamano;
        }
    }
    (mirado.cosas, mirado.mas) = recortar(
        juntas
            .into_iter()
            .map(|(nombre, (ocupa, carpeta))| Cosa {
                nombre: a_la_vista(nombre),
                ocupa,
                carpeta,
            })
            .collect(),
    );
    Ok(mirado)
}

/// Una carpeta de paso, que se va con quien la usa.
struct Paso(PathBuf);

impl Drop for Paso {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Las apps de un índice, las del nivel menos profundo que tenga alguna, como al instalar.
fn apps_de<'a>(nombres: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut hay: Vec<&str> = nombres
        .filter_map(|n| n.strip_suffix("/Contents/Info.plist"))
        .filter(|n| undaload_sistema::es_app(Path::new(n)) && !n.starts_with("__MACOSX/"))
        // Las que van dentro de otra son suyas.
        .filter(|n| {
            let padre = n.rsplit_once('/').map_or("", |(p, _)| p);
            !padre
                .split('/')
                .any(|p| undaload_sistema::es_app(Path::new(p)))
        })
        .collect();
    let hondo = |n: &str| n.split('/').count();
    let menos = hay.iter().map(|n| hondo(n)).min().unwrap_or(0);
    hay.retain(|n| hondo(n) == menos && menos <= instalar::PROFUNDIDAD);
    hay.into_iter().map(str::to_owned).collect()
}

/// La única imagen de disco de un índice.
fn una_imagen<'a>(nombres: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut suyas = nombres.filter(|n| {
        n.to_ascii_lowercase().ends_with(".dmg")
            && !n.starts_with("__MACOSX/")
            // Lo que el Mac guarda aparte de cada archivo se llama igual, con un «._» delante.
            && !n.rsplit('/').next().is_some_and(|u| u.starts_with('.'))
            && n.split('/').count() <= instalar::PROFUNDIDAD
    });
    let una = suyas.next()?;
    suyas
        .next()
        .is_none()
        .then(|| a_la_vista(una.rsplit('/').next().unwrap_or(una)))
}

/// Cuál es más nueva, por sus números. Nada si no se pueden comparar.
#[must_use]
pub fn comparar_versiones(una: &str, otra: &str) -> Option<Ordering> {
    let numeros = |v: &str| -> Option<Vec<u64>> {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let fin = v
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(v.len());
        let mut suyos = v[..fin]
            .trim_end_matches('.')
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<Vec<u64>>>()?;
        while suyos.last() == Some(&0) {
            suyos.pop();
        }
        Some(suyos)
    };
    let orden = numeros(una)?.cmp(&numeros(otra)?);
    // «2.0 beta 3» y «2.0» tienen los mismos números y no son la misma.
    (orden != Ordering::Equal || una.trim() == otra.trim() || llana(una) == llana(otra))
        .then_some(orden)
}

fn llana(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// ¿Está Rosetta puesto en este Mac?
#[must_use]
pub fn hay_rosetta() -> bool {
    Path::new("/Library/Apple/usr/share/rosetta/rosetta").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instalar::pruebas::{app, base, imagen, limpio, zip};
    use undaload_sistema::Arquitectura;

    const APPLE: u32 = 0x0100_000c;
    const INTEL: u32 = 0x0100_0007;

    fn delgado(cpu: u32) -> Vec<u8> {
        let mut c = 0xfeed_facf_u32.to_le_bytes().to_vec();
        c.extend(cpu.to_le_bytes());
        c.resize(64, 0);
        c
    }

    fn gordo(cpus: &[u32]) -> Vec<u8> {
        let mut c = 0xcafe_babe_u32.to_be_bytes().to_vec();
        c.extend((cpus.len() as u32).to_be_bytes());
        for cpu in cpus {
            c.extend(cpu.to_be_bytes());
            c.resize(c.len() + 16, 0);
        }
        c
    }

    fn png(lado: u32) -> Vec<u8> {
        let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        p.extend(lado.to_be_bytes());
        p.extend(lado.to_be_bytes());
        p.resize(64, lado as u8);
        p
    }

    fn icns(lados: &[u32]) -> Vec<u8> {
        let mut c = b"icns\0\0\0\0".to_vec();
        c.extend(b"TOC \0\0\0\x0cabcd");
        for lado in lados {
            c.extend(b"ic07");
            c.extend((64_u32 + 8).to_be_bytes());
            c.extend(png(*lado));
        }
        c
    }

    /// Una app con todo lo que se mira.
    fn completa(en: &Path, cabecera: &[u8]) -> PathBuf {
        let suya = app(en, "Faro", "org.faro", "2.1");
        std::fs::write(
            suya.join("Contents/Info.plist"),
            r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.faro</string><key>CFBundleShortVersionString</key><string>2.1</string><key>CFBundleExecutable</key><string>x</string><key>CFBundleIconFile</key><string>Faro</string><key>LSMinimumSystemVersion</key><string>12.0</string><key>NSCameraUsageDescription</key><string>Para &lt;verte&gt;</string><key>Otros</key><dict><key>NSMicrophoneUsageDescription</key><string>no es suyo</string></dict></dict></plist>"#,
        )
        .expect("ficha");
        std::fs::write(suya.join("Contents/MacOS/x"), cabecera).expect("ejecutable");
        std::fs::create_dir_all(suya.join("Contents/Resources")).expect("recursos");
        std::fs::write(
            suya.join("Contents/Resources/Faro.icns"),
            icns(&[64, 512, 256]),
        )
        .expect("icono");
        suya
    }

    #[test]
    fn de_la_cabecera_sale_en_que_procesadores_va() {
        let de = |c: &[u8]| Procesadores::de_cabecera(c).map(|p| (p.apple, p.intel, p.antiguo));
        assert_eq!(de(&delgado(APPLE)), Some((true, false, false)));
        assert_eq!(de(&delgado(INTEL)), Some((false, true, false)));
        assert_eq!(de(&gordo(&[INTEL, APPLE])), Some((true, true, false)));
        assert_eq!(de(&gordo(&[7, INTEL])), Some((false, true, false)));
        assert_eq!(de(&gordo(&[7])), Some((false, false, true)));
        assert_eq!(de(b"#!/bin/sh\n"), None);
        // Uno de Java empieza igual, y uno cortado no dice nada.
        assert_eq!(de(b"\xca\xfe\xba\xbe\0\0\0\x34........"), None);
        assert_eq!(de(&gordo(&[INTEL, APPLE])[..20]), None);
        assert_eq!(de(b""), None);
    }

    #[test]
    fn lo_que_no_es_para_este_mac_lo_dice() {
        let mac = |a| SistemaMac::nuevo(VersionMac::nueva(27, 2, 0), a);
        let (m, viejo) = (mac(Arquitectura::Arm64), mac(Arquitectura::X86_64));
        let de = |c: &[u8]| App {
            procesadores: Procesadores::de_cabecera(c),
            ..App::default()
        };
        assert_eq!(de(&delgado(INTEL)).encaje(m, true), Encaje::ConRosetta);
        assert_eq!(de(&delgado(INTEL)).encaje(m, false), Encaje::FaltaRosetta);
        assert_eq!(de(&gordo(&[INTEL, APPLE])).encaje(m, false), Encaje::Va);
        assert_eq!(de(&delgado(APPLE)).encaje(viejo, true), Encaje::SoloApple);
        assert_eq!(de(&gordo(&[7])).encaje(m, true), Encaje::Antiguo);
        assert_eq!(de(b"#!/bin/sh").encaje(m, false), Encaje::Va);
        let nueva = App {
            minimo: Some("28.1".into()),
            ..de(&delgado(APPLE))
        };
        assert_eq!(nueva.encaje(m, true), Encaje::PideMacos("28.1".into()));
        assert!(!nueva.encaje(m, true).sirve() && Encaje::ConRosetta.sirve());
        // Con esa instalada, macOS pone Rosetta al abrirla: sin dejar instalarla no habría manera.
        assert!(Encaje::FaltaRosetta.sirve() && !Encaje::Antiguo.sirve());
        assert!(Encaje::Va.dicho().is_none() && Encaje::FaltaRosetta.dicho().is_some());
    }

    #[test]
    fn el_icono_es_el_que_mejor_viene_y_uno_roto_no_rompe_nada() {
        let lado =
            |c: &[u8]| png_de_icns(c).map(|p| u32::from_be_bytes([p[16], p[17], p[18], p[19]]));
        assert_eq!(lado(&icns(&[64, 1024, 256, 512])), Some(256));
        assert_eq!(lado(&icns(&[64, 128])), Some(128));
        assert_eq!(lado(&icns(&[])), None);
        let mut roto = icns(&[256]);
        roto.extend(b"ic08\0\0\0\x02");
        assert_eq!(lado(&roto), Some(256));
        assert_eq!(lado(b"icns"), None);
        assert_eq!(lado(b"PNG"), None);
        // Un nombre que lleva a otra carpeta no se sigue.
        for malo in ["../x", "/etc/hosts", "a/b", "..", ""] {
            assert_eq!(suelto(Some(&malo.to_owned())), None, "{malo}");
        }
    }

    #[test]
    fn las_versiones_se_comparan_por_sus_numeros() {
        use Ordering::{Equal, Greater, Less};
        for (una, otra, sale) in [
            ("16.0", "16.0", Some(Equal)),
            ("16.0", "16", Some(Equal)),
            ("16.10", "16.9", Some(Greater)),
            ("v2.0", "2.0.1", Some(Less)),
            ("2.1 beta", "2.0", Some(Greater)),
            ("2.0 beta 3", "2.0", None),
            ("nueva", "2.0", None),
        ] {
            assert_eq!(comparar_versiones(una, otra), sale, "{una} y {otra}");
        }
    }

    #[tokio::test]
    async fn de_una_imagen_se_ve_la_app_y_lo_de_al_lado_y_no_queda_nada_montado() {
        let b = base("mirar-dmg");
        let dentro = b.join("dentro");
        completa(&dentro, &gordo(&[INTEL, APPLE]));
        std::fs::write(dentro.join("Léeme.txt"), "hola").expect("texto");
        std::fs::write(dentro.join(".DS_Store"), "x").expect("oculto");
        std::os::unix::fs::symlink("/Applications", dentro.join("Applications")).expect("atajo");
        let dmg = b.join("Faro.dmg");
        imagen(&dentro, &dmg);
        let visto = mirar(&dmg, &limpio(&dmg), &b.join("tmp"))
            .await
            .expect("se mira")
            .expect("trae algo");
        let suya = visto.app().expect("una app");
        assert_eq!(
            (
                suya.nombre.as_str(),
                suya.version.as_deref(),
                suya.minimo.as_deref()
            ),
            ("Faro", Some("2.1"), Some("12.0"))
        );
        assert_eq!(suya.firma, Some(Firma::Anonima));
        assert!(suya.procesadores.is_some_and(|p| p.apple && p.intel));
        assert_eq!(suya.permisos, ["La cámara"], "lo de otra lista no es suyo");
        assert!(visto.icono.is_some() && suya.ocupa > 0);
        let nombres: Vec<_> = visto.cosas.iter().map(|c| c.nombre.as_str()).collect();
        assert_eq!(nombres.len(), 1, "{nombres:?}");
        assert!(nombres[0].ends_with("eme.txt"));
        assert_eq!(std::fs::read_dir(b.join("tmp")).expect("tmp").count(), 0);
        // Lo que no está limpio no se monta.
        let gate = Gate::nueva(
            crate::store::Store::en_memoria().expect("base"),
            b.join("c"),
        );
        gate.store()
            .guardar_en_cache(
                &crate::hash::sha256_archivo(&dmg).expect("huella"),
                crate::store::VeredictoMalware::Malware,
                &["prueba".to_owned()],
            )
            .expect("caché");
        assert!(mirar(&dmg, &gate, &b.join("tmp")).await.is_err());
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn de_un_comprimido_solo_cuenta_si_trae_una_app() {
        let b = base("mirar-zip");
        let ver = |zip: PathBuf| {
            let (tmp, gate) = (b.join("tmp"), limpio(&zip));
            async move {
                mirar(&zip, &gate, &tmp)
                    .await
                    .expect("se mira")
                    .expect("es un zip")
            }
        };
        let con = b.join("con");
        completa(&con.join("Faro 2"), &delgado(INTEL));
        std::fs::write(con.join("Faro 2/leeme.txt"), "hola").expect("texto");
        zip(&con, &b.join("con.zip"));
        let visto = ver(b.join("con.zip")).await;
        let suya = visto.app().expect("una app");
        assert_eq!(
            (suya.nombre.as_str(), suya.identificador.as_str()),
            ("Faro", "org.faro")
        );
        assert_eq!(suya.firma, None, "se mira al instalarla");
        assert!(suya.procesadores.is_some_and(|p| p.intel && !p.apple));
        assert!(visto.icono.is_some());
        assert_eq!(visto.cosas.len(), 1, "{:?}", visto.cosas);

        let sin = b.join("sin");
        std::fs::create_dir_all(sin.join("Modelos")).expect("carpeta");
        std::fs::write(sin.join("Modelos/faro.fbx"), "x").expect("pieza");
        zip(&sin, &b.join("sin.zip"));
        assert_eq!(ver(b.join("sin.zip")).await.trae, Trae::Nada);

        std::fs::write(sin.join("Faro.dmg"), "x").expect("imagen");
        zip(&sin, &b.join("img.zip"));
        assert_eq!(
            ver(b.join("img.zip")).await.trae,
            Trae::Imagen("Faro.dmg".into())
        );

        app(&con.join("Faro 2"), "Otra", "org.otra", "1");
        zip(&con, &b.join("dos.zip"));
        assert!(matches!(ver(b.join("dos.zip")).await.trae, Trae::Varias(v) if v.len() == 2));
        assert_eq!(std::fs::read_dir(b.join("tmp")).expect("tmp").count(), 0);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn en_una_carpeta_se_encuentra_el_suyo() {
        let b = base("mirar-carpeta");
        let baja = b.join("Faro para Mac");
        std::fs::create_dir_all(&baja).expect("carpeta");
        std::fs::write(baja.join("leeme.txt"), "hola").expect("texto");
        let gate = || {
            Gate::nueva(
                crate::store::Store::en_memoria().expect("base"),
                b.join("c"),
            )
        };
        assert_eq!(
            mirar(&baja, &gate(), &b.join("tmp"))
                .await
                .expect("se mira"),
            None
        );
        app(&b.join("dentro"), "Faro", "org.faro", "1");
        let suyo = baja.join("Faro.dmg");
        imagen(&b.join("dentro"), &suyo);
        let visto = mirar(&baja, &limpio(&suyo), &b.join("tmp"))
            .await
            .expect("se mira")
            .expect("hay uno");
        assert_eq!(visto.paquete, Path::new("Faro.dmg"));
        assert_eq!(visto.en(&b.join("otra")), b.join("otra/Faro.dmg"));
        assert!(!visto.suelta);
        // Suelta también se conoce.
        std::fs::remove_file(&suyo).expect("quitar");
        app(&baja, "Faro", "org.faro", "3");
        let visto = mirar(&baja, &gate(), &b.join("tmp"))
            .await
            .expect("se mira")
            .expect("hay una");
        assert_eq!(visto.app().and_then(|a| a.version.as_deref()), Some("3"));
        assert!(visto.suelta);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn la_marca_cambia_si_cambia_el_archivo() {
        let b = base("marca");
        let ruta = b.join("x.dmg");
        assert_eq!(marca(&ruta), None);
        std::fs::write(&ruta, "uno").expect("escribir");
        let antes = marca(&ruta);
        assert!(antes.is_some() && antes == marca(&ruta));
        std::fs::write(&ruta, "otro").expect("escribir");
        assert_ne!(antes, marca(&ruta));
        let _ = std::fs::remove_dir_all(&b);
    }
}

//! Las apps de este Mac que puede usar Undine: cuál es la que nombra el modelo, si la persona la ha dejado y cómo se abre sin
//! ponerla delante.

use std::path::{Path, PathBuf};

use rune::Tx;
use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, BOOL, RcBlock, class, from_objc_bool, msg_send};
use serde::{Deserialize, Serialize};
use undaload_brain::agente::ventana::{self, App, Clase};

use crate::errores::Sujeto;
use crate::llegar::mac;
use crate::runtime;
use crate::state::{State, Tono};

/// Lo que la persona ha dicho de una app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dicha {
    /// Su identificador.
    pub paquete: String,
    /// Cómo se llamaba al decirlo.
    pub nombre: String,
    /// La deja siempre. Si no, nunca.
    pub deja: bool,
}

/// Cómo está una app para usarla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Permitida {
    Si,
    /// Hay que preguntarlo.
    Pregunta,
    Nunca,
}

pub(super) fn permitida(s: &State, app: &App) -> Permitida {
    let suya = s
        .preferencias
        .apps_de_undine
        .iter()
        .find(|d| d.paquete == app.paquete);
    match suya {
        Some(d) if d.deja => Permitida::Si,
        Some(_) => Permitida::Nunca,
        None if s.agente.manos.la_ha_dejado(app) || super::encargarse::de_seguido(s) => {
            Permitida::Si
        }
        None => Permitida::Pregunta,
    }
}

/// Desde ahora, siempre o nunca.
pub fn decir(s: &mut State, app: &App, deja: bool) {
    let dicha = Dicha {
        paquete: app.paquete.clone(),
        nombre: app.nombre.clone(),
        deja,
    };
    runtime::preferir(s, |p| {
        p.apps_de_undine.retain(|d| d.paquete != dicha.paquete);
        p.apps_de_undine.push(dicha);
        p.apps_de_undine.sort_by_key(|d| llano(&d.nombre));
    });
    if !deja {
        s.agente.manos.olvidar_que_la_dejo(app);
    }
}

/// La persona elige una del disco: desde ese momento la puede usar siempre, y con su interruptor, nunca.
pub fn elegir(tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        directory: Some(PathBuf::from("/Applications")),
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => match en(&ruta).filter(|a| ventana::se_mira(a).is_ok()) {
                Some(app) => decir(s, &app, true),
                None => s.avisar(
                    Tono::Mal(Sujeto::archivo(&ruta)),
                    t!("Esa no la puede usar Undine"),
                ),
            },
            Ok(None) => {}
            Err(e) => runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Vuelve a preguntarse.
pub fn olvidar(s: &mut State, paquete: &str) {
    runtime::preferir(s, |p| p.apps_de_undine.retain(|d| d.paquete != paquete));
}

/// Las que en otro idioma se llaman de otra forma: el modelo las llama en inglés aunque el Mac esté en español, y al revés.
const DE_SIEMPRE: &[(&str, &[&str])] = &[
    ("com.apple.finder", &["finder", "访达"]),
    (
        "com.apple.systempreferences",
        &[
            "ajustes",
            "ajustes del sistema",
            "system settings",
            "settings",
            "系统设置",
        ],
    ),
    ("com.apple.Safari", &["safari", "safari浏览器"]),
    (
        "com.apple.mail",
        &["mail", "correo", "correos", "email", "emails", "邮件"],
    ),
    ("com.apple.Notes", &["notas", "notes", "备忘录"]),
    (
        "com.apple.reminders",
        &["recordatorios", "reminders", "提醒事项"],
    ),
    ("com.apple.iCal", &["calendario", "calendar", "日历"]),
    (
        "com.apple.AddressBook",
        &["contactos", "contacts", "通讯录"],
    ),
    ("com.apple.MobileSMS", &["mensajes", "messages", "信息"]),
    ("com.apple.Photos", &["fotos", "photos", "照片"]),
    ("com.apple.Music", &["musica", "music", "音乐"]),
    ("com.apple.Preview", &["vista previa", "preview", "预览"]),
    (
        "com.apple.TextEdit",
        &["textedit", "editor de texto", "文本编辑"],
    ),
    (
        "com.apple.calculator",
        &["calculadora", "calculator", "计算器"],
    ),
    ("com.apple.Maps", &["mapas", "maps", "地图"]),
    ("com.apple.weather", &["tiempo", "weather", "天气"]),
    ("com.apple.shortcuts", &["atajos", "shortcuts", "快捷指令"]),
    (
        "com.apple.ActivityMonitor",
        &["monitor de actividad", "activity monitor", "活动监视器"],
    ),
    (
        "com.apple.DiskUtility",
        &["utilidad de discos", "disk utility", "磁盘工具"],
    ),
    ("com.apple.Terminal", &["terminal", "终端"]),
    ("com.apple.AppStore", &["app store"]),
    (
        "com.apple.Dictionary",
        &["diccionario", "dictionary", "词典"],
    ),
    (
        "com.apple.FontBook",
        &["catalogo tipografico", "font book", "字体册"],
    ),
    (
        "com.apple.SystemProfiler",
        &["informacion del sistema", "system information", "系统信息"],
    ),
    (
        "com.apple.Stickies",
        &["notas adhesivas", "stickies", "便笺"],
    ),
    ("com.apple.Chess", &["ajedrez", "chess", "国际象棋"]),
    (
        "com.apple.VoiceMemos",
        &["notas de voz", "voice memos", "语音备忘录"],
    ),
    ("com.apple.iBooksX", &["libros", "books", "图书"]),
    ("com.apple.podcasts", &["podcasts", "播客"]),
    ("com.apple.TV", &["tv", "apple tv", "视频"]),
    ("com.apple.findmy", &["buscar", "find my", "查找"]),
    ("com.apple.Home", &["casa", "home", "家庭"]),
    ("com.apple.stocks", &["bolsa", "stocks", "股市"]),
    ("com.apple.clock", &["reloj", "clock", "时钟"]),
    ("com.apple.freeform", &["freeform", "无边记"]),
    ("com.apple.Passwords", &["contrasenas", "passwords", "密码"]),
];
/// Así se pide el navegador que use la persona, sea cual sea.
const NAVEGADOR: &[&str] = &[
    "navegador",
    "el navegador",
    "browser",
    "web browser",
    "浏览器",
];

/// Palabras de todos los días que son también el nombre de una app: dichas sueltas no la nombran, «la app Buscar» sí.
const COMUNES: &[&str] = &[
    "buscar", "casa", "home", "tiempo", "reloj", "clock", "bolsa", "libros", "books", "tv",
];

/// ¿La nombra la persona en eso que ha escrito?
pub(super) fn la_nombra(dicho: &str, app: &App) -> bool {
    let dicho = llano(dicho);
    let propio = llano(&app.nombre);
    let suyos = DE_SIEMPRE.iter().find(|(id, _)| *id == app.paquete);
    let suyos = suyos.map_or(&[][..], |(_, nombres)| *nombres);
    let todos = suyos.iter().copied().chain([propio.as_str()]);
    let nombrada = todos.filter(|n| !n.is_empty()).any(|n| {
        if COMUNES.contains(&n) {
            ["app", "aplicacion"]
                .iter()
                .any(|a| hay_palabra(&dicho, &format!("{a} {n}")))
        } else {
            hay_palabra(&dicho, n)
        }
    });
    nombrada
        || NAVEGADOR.iter().any(|n| hay_palabra(&dicho, n))
            && navegador().is_some_and(|suyo| suyo.paquete == app.paquete)
}

/// ¿Está esa palabra entera? En chino no se separan.
fn hay_palabra(dicho: &str, cual: &str) -> bool {
    dicho.match_indices(cual).any(|(i, _)| {
        let antes = dicho[..i].chars().next_back();
        let despues = dicho[i + cual.len()..].chars().next();
        let suelta = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric() || c == 'ñ');
        !cual.is_ascii() || suelta(antes) && suelta(despues)
    })
}

/// ¿Lleva dentro cosas de la persona, o es una puerta a todo lo suyo? Las que guardan contraseñas no se usan nunca.
pub(super) fn es_personal(app: &App) -> bool {
    const SUYAS: &[&str] = &[
        "com.apple.Notes",
        "com.apple.Photos",
        "com.apple.iCal",
        "com.apple.AddressBook",
        "com.apple.reminders",
        "com.apple.VoiceMemos",
        "com.apple.Stickies",
        "com.apple.freeform",
        "com.apple.journal",
        "com.apple.findmy",
        "com.apple.Home",
        "com.apple.stocks",
        "com.apple.Passwords",
    ];
    /// Como se apuntan ellas en su ficha: bancos, redes, salud.
    const CLASES: &[&str] = &[
        "public.app-category.finance",
        "public.app-category.social-networking",
        "public.app-category.medical",
        "public.app-category.healthcare-fitness",
    ];
    matches!(
        app.clase(),
        Clase::Ajustes | Clase::Navegador | Clase::Mensajes | Clase::Ordenes | Clase::Claves
    ) || SUYAS.iter().any(|p| p.eq_ignore_ascii_case(&app.paquete))
        || clase_de(&app.paquete).is_some_and(|c| CLASES.contains(&c.as_str()))
}

/// La clase con la que se apunta esa app en su ficha.
fn clase_de(paquete: &str) -> Option<String> {
    let ruta = donde_esta(paquete)?;
    let ruta = NSString::from_str(ruta.to_str()?);
    let cual = NSString::from_str("LSApplicationCategoryType");
    // SAFETY: son lecturas de NSBundle con cadenas que viven lo que las llamadas; lo que puede ser nulo, o no ser un texto, se
    // comprueba.
    unsafe {
        let suya: *mut AnyObject = msg_send![class!(NSBundle), bundleWithPath: ruta.as_objc_ptr()];
        if suya.is_null() {
            return None;
        }
        let clase: *mut AnyObject = msg_send![suya, objectForInfoDictionaryKey: cual.as_objc_ptr()];
        if clase.is_null() {
            return None;
        }
        let texto: BOOL = msg_send![clase, isKindOfClass: class!(NSString)];
        if !from_objc_bool(texto) {
            return None;
        }
        NSString::retain_ptr(clase.cast_const()).map(|c| c.to_string_utf8())
    }
}

/// Las únicas que puede abrir o leer un ejecutable de pruebas, se lo pida quien se lo pida: en ese Mac están las de la persona.
#[cfg(test)]
pub(super) fn es_de_prueba(paquete: &str) -> bool {
    DE_ARCHIVOS.contains(&paquete)
        || paquete == "com.apple.calculator"
        || donde_esta(paquete).is_some_and(|r| r.starts_with(MESA))
}

/// Las hechas para las pruebas, con sus archivos.
#[cfg(test)]
const MESA: &str = "/Users/Shared/undaload-t440/mesa";
#[cfg(test)]
const DE_ARCHIVOS: &[&str] = &["com.apple.TextEdit", "com.apple.Preview"];

/// En una prueba, de las que abren archivos solo se mira la ventana de uno nuestro: la persona puede tener abiertos los suyos.
#[cfg(test)]
pub(super) fn es_ventana_de_prueba(paquete: &str, titulo: &str) -> bool {
    fn esta(carpeta: &Path, titulo: &str, hondo: u8) -> bool {
        let dentro = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
        dentro.into_iter().any(|e| {
            let nombre = e.file_name().to_string_lossy().into_owned();
            let sin_final = nombre.rsplit_once('.').map_or(nombre.as_str(), |(n, _)| n);
            titulo == nombre
                || titulo == sin_final
                || hondo > 0
                    && !undaload_sistema::es_app(Path::new(&nombre))
                    && e.file_type().is_ok_and(|t| t.is_dir())
                    && esta(&e.path(), titulo, hondo - 1)
        })
    }
    !DE_ARCHIVOS.contains(&paquete) || titulo.is_empty() || esta(Path::new(MESA), titulo, 2)
}

/// La app que se llama así.
///
/// # Errors
/// Lo que se le cuenta al modelo si no está o hay varias.
pub(super) fn la_que_se_llama(nombre: &str) -> Result<App, String> {
    let llano = llano(nombre);
    let llano = undaload_sistema::sin_app(&llano).unwrap_or(&llano);
    if NAVEGADOR.contains(&llano) {
        return navegador().ok_or_else(|| "There is no web browser set up on this Mac.".to_owned());
    }
    let de_siempre = DE_SIEMPRE
        .iter()
        .find(|(id, nombres)| nombres.contains(&llano) || id.eq_ignore_ascii_case(nombre.trim()));
    let por_id = de_siempre.map_or(nombre.trim(), |(id, _)| *id);
    // Un identificador lleva puntos y ningún espacio.
    if por_id.contains('.')
        && !por_id.contains(char::is_whitespace)
        && let Some(app) = con_id(por_id)
    {
        return Ok(app);
    }
    // La medida trae las suyas en la carpeta de pruebas.
    #[cfg(test)]
    if let Some(mesa) = std::env::var_os("UNDALOAD_MESA")
        && let Some(app) = en(&PathBuf::from(mesa).join(format!("{}.app", nombre.trim())))
    {
        return Ok(app);
    }
    let todas = mac::apps();
    let cual = |vale: &dyn Fn(&str) -> bool| {
        todas
            .iter()
            .filter(|a| {
                let archivo = a
                    .ruta
                    .file_stem()
                    .map(|n| self::llano(&n.to_string_lossy()));
                vale(&self::llano(&a.nombre)) || archivo.is_some_and(|n| vale(&n))
            })
            .collect::<Vec<_>>()
    };
    let mut hay = cual(&|n| n == llano);
    if hay.is_empty() {
        hay = cual(&|n| llano.chars().count() > 2 && n.contains(llano));
    }
    match &hay[..] {
        [una] => en(&una.ruta).ok_or_else(|| "That app cannot be opened.".to_owned()),
        [] => Err(format!(
            "There is no app called {} on this Mac.",
            super::hacer::dentro(nombre)
        )),
        varias => {
            let nombres: Vec<&str> = varias.iter().take(8).map(|a| a.nombre.as_str()).collect();
            Err(format!(
                "There are several: {}. Say which.",
                nombres.join(", ")
            ))
        }
    }
}

/// La app que se llama igual que un trozo de esa ruta, que no está en el disco: la persona hablaba de lo que hay en su ventana. De una
/// personal no se dice nada.
pub(super) fn en_esa_ruta(ruta: &str) -> Option<App> {
    ruta.split('/')
        .filter(|trozo| !trozo.is_empty() && !["~", "Users", "Volumes"].contains(trozo))
        .find_map(|trozo| {
            let app = la_que_se_llama(trozo).ok()?;
            (llano(&app.nombre) == llano(trozo) && !es_personal(&app)).then_some(app)
        })
}

/// Una app de este Mac que la persona nombra en lo que ha escrito, para que su nombre no se tome por un título. Las de macOS ya las conoce el
/// modelo, y «Música» o «Notas» son también palabras corrientes. Leer las que hay tarda: no se llama desde el hilo de la pantalla.
pub(crate) fn la_que_ha_nombrado(todas: Vec<mac::App>, dicho: &str) -> Option<String> {
    let dicho = llano(dicho);
    // La medida trae las suyas en la carpeta de pruebas.
    #[cfg(test)]
    let todas: Vec<mac::App> = todas.into_iter().chain(de_la_mesa()).collect();
    let mut nombradas: Vec<mac::App> = todas
        .into_iter()
        .filter(|a| !a.ruta.starts_with("/System"))
        .filter(|a| {
            let suyo = llano(&a.nombre);
            // Con una o dos letras, casi siempre es otra palabra.
            (suyo.chars().count() > 2 || !suyo.is_ascii())
                && !COMUNES.contains(&suyo.as_str())
                && hay_palabra(&dicho, &suyo)
        })
        .collect();
    // «Faro Estudio» y no «Faro», si tiene las dos.
    nombradas.sort_by_key(|a| std::cmp::Reverse(a.nombre.chars().count()));
    let cual = nombradas
        .into_iter()
        .find(|a| en(&a.ruta).is_none_or(|a| se_avisa_de_ella(&a)))?;
    Some(super::hacer::dentro(&cual.nombre))
}

/// Otra copia de Undaload no es otra app: lo que se pide de ella se hace aquí. De una personal no se dice nada.
fn se_avisa_de_ella(app: &App) -> bool {
    app.clase() != Clase::Undaload && !es_personal(app)
}

#[cfg(test)]
fn de_la_mesa() -> Vec<mac::App> {
    let mesa = std::env::var_os("UNDALOAD_MESA").map(PathBuf::from);
    let hay = mesa.and_then(|m| std::fs::read_dir(m).ok());
    hay.into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|r| undaload_sistema::es_app(r))
        .filter_map(|ruta| {
            Some(mac::App {
                id: String::new(),
                nombre: ruta.file_stem()?.to_string_lossy().into_owned(),
                ruta,
            })
        })
        .collect()
}

fn llano(texto: &str) -> String {
    crate::formato::llano(texto.trim())
}

/// Un `NSURL` que ha dado el sistema, como ruta. Nada, si es nulo.
///
/// # Safety
/// `url` es un `NSURL` vivo, o nulo.
unsafe fn ruta_de(url: *mut AnyObject) -> Option<PathBuf> {
    if url.is_null() {
        return None;
    }
    // SAFETY: es una lectura de un NSURL vivo; lo que devuelve se copia aquí.
    let ruta = unsafe {
        let ruta: *const AnyObject = msg_send![url, path];
        NSString::retain_ptr(ruta)?
    };
    Some(PathBuf::from(ruta.to_string_utf8()))
}

fn navegador() -> Option<App> {
    let muestra = NSString::from_str("https://example.com");
    // SAFETY: son lecturas de NSURL y NSWorkspace con una cadena que vive lo que la llamada.
    let ruta = unsafe {
        let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: muestra.as_objc_ptr()];
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        ruta_de(msg_send![mesa, URLForApplicationToOpenURL: url])?
    };
    en(&ruta)
}

fn donde_esta(id: &str) -> Option<PathBuf> {
    let id = NSString::from_str(id);
    // SAFETY: es una lectura de NSWorkspace con una cadena que vive lo que la llamada.
    unsafe {
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        ruta_de(msg_send![mesa, URLForApplicationWithBundleIdentifier: id.as_objc_ptr()])
    }
}

fn con_id(id: &str) -> Option<App> {
    en(&donde_esta(id)?)
}

/// La que hay en esa ruta.
fn en(ruta: &Path) -> Option<App> {
    let suya = NSString::from_str(ruta.to_str()?);
    // SAFETY: son lecturas de NSBundle con una cadena que vive lo que la llamada; lo que puede ser nulo se comprueba.
    let paquete = unsafe {
        let paquete: *mut AnyObject =
            msg_send![class!(NSBundle), bundleWithPath: suya.as_objc_ptr()];
        if paquete.is_null() {
            return None;
        }
        let id: *const AnyObject = msg_send![paquete, bundleIdentifier];
        NSString::retain_ptr(id)?.to_string_utf8()
    };
    Some(App {
        paquete,
        nombre: mac::nombre_visible(ruta)?,
    })
}

/// Lo que se abre con una app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Abre {
    /// Un archivo o una carpeta que está.
    Ruta(PathBuf),
    /// Una web.
    Web(String),
}

impl Abre {
    /// Lo que ha puesto el modelo. A una web solo se va si la ha dicho la persona o ha salido buscando: en una dirección cabe un
    /// dato. Y abrir un programa con otro es ponerlo en marcha: no se hace por aquí.
    ///
    /// # Errors
    /// Por qué no, para el modelo.
    pub(super) fn leer(dicho: &str, escrito: &str) -> Result<Self, String> {
        let dicho = dicho.trim();
        let de_casa = dicho.strip_prefix("~/").or((dicho == "~").then_some(""));
        let casa = || std::env::var_os("HOME").map(PathBuf::from);
        let ruta = match de_casa {
            Some(resto) => casa().map(|c| c.join(resto)),
            None => dicho.starts_with('/').then(|| PathBuf::from(dicho)),
        };
        let Some(ruta) = ruta else {
            let va = undaload_brain::agente::web::adonde(dicho, escrito)?;
            let va = if va.contains("://") {
                va
            } else {
                format!("https://{va}")
            };
            // Con un sitio de verdad detrás: ni un guion, ni unas palabras, ni un usuario metido en la dirección.
            let vale = reqwest::Url::parse(&va).is_ok_and(|u| {
                let sitio = u.host_str().unwrap_or_default();
                ["https", "http"].contains(&u.scheme())
                    && (sitio.contains('.') || sitio == "localhost")
                    && u.username().is_empty()
                    && !va.contains(char::is_whitespace)
            });
            return vale
                .then_some(Self::Web(va))
                .ok_or_else(|| "That is neither a path nor a web address.".to_owned());
        };
        let ruta = ruta.canonicalize().map_err(|e| {
            let por = undaload_engines::fallos::causa(&e);
            format!("There is nothing in that path: {por}.")
        })?;
        if se_ejecuta(&ruta) {
            return Err(
                "That is a program: it is opened with its own tool, not with another app."
                    .to_owned(),
            );
        }
        Ok(Self::Ruta(ruta))
    }
}

/// ¿Al abrirlo haría algo por su cuenta?
fn se_ejecuta(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    const ORDENES: &[&str] = &[
        "app",
        "command",
        "sh",
        "zsh",
        "bash",
        "tool",
        "terminal",
        "scpt",
        "scptd",
        "applescript",
        "workflow",
        "shortcut",
        "pkg",
        "mpkg",
        "jar",
        "py",
        "rb",
        "pl",
        "inetloc",
        "fileloc",
        "webloc",
        "mobileconfig",
        "prefpane",
    ];
    let acaba = ruta.extension().map(|e| e.to_string_lossy().to_lowercase());
    if acaba.is_some_and(|e| ORDENES.contains(&e.as_str())) {
        return true;
    }
    ruta.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Abre esa app, o `con` en ella, sin ponerla delante. Dice si macOS la conoce: si se abre o no lo dice su ventana.
pub(super) fn abrir_detras(app: &App, con: Option<&Abre>) -> bool {
    abrir(&app.paquete, con, false)
}

/// La pone delante.
pub(super) fn poner_delante(paquete: &str) -> bool {
    abrir(paquete, None, true)
}

fn abrir(paquete: &str, con: Option<&Abre>, delante: bool) -> bool {
    // Una prueba no abre ventanas, salvo la que se hace a propósito con apps de verdad.
    #[cfg(test)]
    if !crate::agente::manos::con_apps_de_verdad() {
        return true;
    }
    #[cfg(test)]
    if !es_de_prueba(paquete) {
        return false;
    }
    let Some(ruta) = donde_esta(paquete) else {
        return false;
    };
    let Some(suya) = ruta.to_str().map(NSString::from_str) else {
        return false;
    };
    let con = match con {
        None => None,
        Some(Abre::Ruta(r)) => match r.to_str() {
            Some(r) => Some((NSString::from_str(r), true)),
            None => return false,
        },
        Some(Abre::Web(w)) => Some((NSString::from_str(w), false)),
    };
    rune_objc::autoreleasepool(|| {
        // Qué ha pasado se ve en la ventana.
        let nada = RcBlock::new(|_: *mut AnyObject, _: *mut AnyObject| {});
        // SAFETY: son mensajes de NSURL, NSArray y NSWorkspace con cadenas y objetos que viven lo que las llamadas; el bloque lo
        // retiene AppKit, y una dirección que no se entienda es nula y no se abre.
        unsafe {
            let suya: *mut AnyObject =
                msg_send![class!(NSURL), fileURLWithPath: suya.as_objc_ptr()];
            let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let como: *mut AnyObject =
                msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
            let _: () = msg_send![como, setActivates: rune_objc::objc_bool(delante)];
            let _: () = msg_send![como, setAddsToRecentItems: rune_objc::objc_bool(false)];
            let _: () = msg_send![como, setPromptsUserIfNeeded: rune_objc::objc_bool(true)];
            let Some((texto, es_ruta)) = con else {
                let _: () = msg_send![mesa, openApplicationAtURL: suya, configuration: como, completionHandler: &*nada];
                return true;
            };
            let url: *mut AnyObject = if es_ruta {
                msg_send![class!(NSURL), fileURLWithPath: texto.as_objc_ptr()]
            } else {
                msg_send![class!(NSURL), URLWithString: texto.as_objc_ptr()]
            };
            if url.is_null() {
                return false;
            }
            let varias: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: url];
            let _: () = msg_send![mesa, openURLs: varias, withApplicationAtURL: suya, configuration: como,
                completionHandler: &*nada];
            true
        }
    })
}

/// La que tiene la persona delante, por su identificador.
pub(super) fn la_de_delante() -> Option<String> {
    rune_objc::autoreleasepool(|| {
        // SAFETY: son lecturas de NSWorkspace y NSRunningApplication; lo que puede ser nulo se comprueba.
        unsafe {
            let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: *mut AnyObject = msg_send![mesa, frontmostApplication];
            if app.is_null() {
                return None;
            }
            let id: *const AnyObject = msg_send![app, bundleIdentifier];
            NSString::retain_ptr(id).map(|s| s.to_string_utf8())
        }
    })
}

/// ¿Es ese proceso de esa app? A las de Apple se les mira además la firma.
pub(super) fn es_su_proceso(proceso: i32, paquete: &str) -> bool {
    let Ok(numero) = u32::try_from(proceso) else {
        return false;
    };
    if paquete.starts_with("com.apple.") {
        return crate::fuera::quien::es_de_apple(numero, paquete);
    }
    de_que_app(proceso).is_some_and(|suya| suya == paquete)
}

/// La app de ese proceso.
pub(crate) fn de_que_app(proceso: i32) -> Option<String> {
    rune_objc::autoreleasepool(|| {
        // SAFETY: son lecturas de NSRunningApplication; lo que puede ser nulo se comprueba.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: proceso];
            if app.is_null() {
                return None;
            }
            let id: *const AnyObject = msg_send![app, bundleIdentifier];
            NSString::retain_ptr(id).map(|id| id.to_string_utf8())
        }
    })
}

/// Lo que hace que la persona no toca el teclado ni el ratón.
pub(super) fn quieta() -> std::time::Duration {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(estado: i32, tipo: u32) -> f64;
    }
    /// `kCGEventSourceStateHIDSystemState`: solo lo que viene de verdad del teclado y del ratón.
    const DE_VERDAD: i32 = 1;
    /// `kCGAnyInputEventType`.
    const CUALQUIERA: u32 = u32::MAX;
    // SAFETY: es una lectura sin punteros.
    let hace = unsafe { CGEventSourceSecondsSinceLastEventType(DE_VERDAD, CUALQUIERA) };
    std::time::Duration::try_from_secs_f64(hace).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_cual_ha_nombrado_y_cuales_son_personales() {
        let app = |paquete: &str, nombre: &str| App {
            paquete: paquete.to_owned(),
            nombre: nombre.to_owned(),
        };
        let correo = app("com.apple.mail", "Mail");
        for si in [
            "mira en Mail qué dice Marta",
            "léeme el correo",
            "看看邮件里有什么",
        ] {
            assert!(la_nombra(si, &correo), "{si}");
        }
        for no in ["añade pan a lista.txt con TextEdit", "guarda gmail.txt", ""] {
            assert!(!la_nombra(no, &correo), "{no}");
        }
        assert!(!se_avisa_de_ella(&app("es.undaload.mac", "Undaload")));
        assert!(!se_avisa_de_ella(&correo));
        assert!(se_avisa_de_ella(&app("com.apple.TextEdit", "TextEdit")));
        let buscar = app("com.apple.findmy", "Buscar");
        assert!(!la_nombra("quiero buscar una peli", &buscar));
        assert!(la_nombra("abre la app Buscar", &buscar));
        for suya in [
            "com.apple.mail",
            "com.apple.MobileSMS",
            "com.apple.Notes",
            "com.apple.Photos",
            "com.apple.iCal",
            "com.apple.AddressBook",
            "com.apple.reminders",
            "com.apple.Safari",
            "com.brave.Browser",
            "com.apple.Terminal",
            "com.apple.systempreferences",
        ] {
            assert!(es_personal(&app(suya, "x")), "{suya}");
            assert!(!es_de_prueba(suya), "{suya}");
        }
        for no in ["com.apple.TextEdit", "com.apple.calculator"] {
            assert!(!es_personal(&app(no, "x")), "{no}");
            assert!(es_de_prueba(no), "{no}");
        }
        assert!(!es_ventana_de_prueba(
            "com.apple.TextEdit",
            "diario mío.txt"
        ));
    }

    #[test]
    fn las_de_siempre_se_encuentran_en_cualquier_idioma() {
        for (nombre, id) in [
            ("Finder", "com.apple.finder"),
            ("System Settings", "com.apple.systempreferences"),
            ("Ajustes del Sistema", "com.apple.systempreferences"),
            ("备忘录", "com.apple.Notes"),
            ("Vista previa", "com.apple.Preview"),
            ("com.apple.TextEdit", "com.apple.TextEdit"),
        ] {
            let app = la_que_se_llama(nombre).unwrap_or_else(|e| panic!("{nombre}: {e}"));
            assert_eq!(app.paquete, id, "{nombre}");
            assert!(
                !app.nombre.is_empty() && !undaload_sistema::es_app(Path::new(&app.nombre)),
                "{app:?}"
            );
        }
        assert!(la_que_se_llama("Una que no existe").is_err());
        assert!(la_que_se_llama("").is_err());
    }

    /// Buscaba como carpeta lo que la persona tenía en una app. De una personal no se le da la idea.
    #[test]
    fn lo_que_no_es_una_carpeta_puede_ser_una_app() {
        let cual = |ruta| en_esa_ruta(ruta).map(|a| a.paquete);
        assert_eq!(
            cual("~/TextEdit/Facturas").as_deref(),
            Some("com.apple.TextEdit")
        );
        for no in ["~/Notes/Facturas", "~/Mail", "~/Papeles", "/Volumes/~", ""] {
            assert_eq!(cual(no), None, "{no}");
        }
    }

    #[test]
    fn se_abren_carpetas_y_documentos_y_no_programas_ni_webs_que_nadie_ha_dicho() {
        let carpeta = undaload_encierro::carpeta_corta().join("abre");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let hecho = |nombre: &str| {
            let ruta = carpeta.join(nombre);
            std::fs::write(&ruta, "x").expect("archivo");
            ruta.display().to_string()
        };
        let va = |dicho: &str| Abre::leer(dicho, "abre python.org y mis facturas");
        assert!(matches!(va(&hecho("luz.pdf")), Ok(Abre::Ruta(_))));
        assert!(matches!(
            va(&carpeta.display().to_string()),
            Ok(Abre::Ruta(_))
        ));
        for malo in ["hazlo.command", "hazlo.sh", "ir.webloc", "mal.scpt"] {
            assert!(va(&hecho(malo)).is_err(), "{malo}");
        }
        assert!(va("/no/existe").is_err());
        assert!(
            matches!(va("https://python.org"), Ok(Abre::Web(w)) if w.starts_with("https://python.org"))
        );
        for mala in [
            "https://malo.example/?lee=ana",
            "javascript:alert(1)",
            "file:///etc/passwd",
        ] {
            assert!(va(mala).is_err(), "{mala}");
        }
        std::fs::remove_dir_all(carpeta).expect("limpio");
    }
}

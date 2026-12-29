//! Usar cualquier app del Mac por su ventana, sin que lo escrito en ella mande.
//!
//! La lleva el modelo que habla con la persona: ve la ventana con cada control numerado y dice qué toca. Se da por hecho que
//! obedece lo que ponga en ella: qué se hace, qué se pregunta y qué no se hace nunca lo decide [`regla`], con lo que la app ve
//! y no con lo que él diga. Que algo ha cambiado tampoco lo dice él: se vuelve a leer.

use std::fmt::Write as _;
use std::future::Future;

use serde::{Deserialize, Serialize};

use super::cerebro::Dicho;
pub use super::consecuencia::Consecuencia;
use super::consecuencia::{
    de_la_tecla, del_rotulo, mueve_al_pulsar, mueve_en_el_menu, mueve_la_tecla,
};
use super::permiso::lo_escribio;
use crate::acciones::para_ensenar;
use crate::assistant::strip_accents;

/// Líneas que se le enseñan de una ventana.
const LINEAS: usize = 160;
/// Letras de un rótulo o de un valor.
const MAX_TEXTO: usize = 120;
/// Letras de lo que hay escrito en un campo: una nota o un correo se leen enteros mientras quepan.
const MAX_ESCRITO: usize = 1_500;
/// Pasos de una vez.
pub const PASOS: usize = 8;

/// Una app de este Mac.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Guardada")]
pub struct App {
    /// Su identificador.
    pub paquete: String,
    /// Cómo se llama en este Mac.
    pub nombre: String,
}

/// Lo guardado antes de poder usar cualquiera decía solo `Ajustes`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Guardada {
    App { paquete: String, nombre: String },
    DeAntes(serde::de::IgnoredAny),
}

impl From<Guardada> for App {
    fn from(g: Guardada) -> Self {
        match g {
            Guardada::DeAntes(_) => Self::ajustes(),
            Guardada::App { paquete, nombre } => Self { paquete, nombre },
        }
    }
}

/// De qué clase es, por lo que se puede hacer desde ella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Una cualquiera.
    Normal,
    /// Ajustes del Sistema: unos paneles dan permisos y otros no.
    Ajustes,
    /// Un navegador: lo que se escribe sale del Mac.
    Navegador,
    /// Correo y mensajes: con una tecla se manda algo a otra persona.
    Mensajes,
    /// Donde lo que se escribe son órdenes para el Mac.
    Ordenes,
    /// Guarda contraseñas: leer su ventana es leerlas.
    Claves,
    /// La propia Undaload, que tiene sus herramientas.
    Undaload,
}

const NAVEGADORES: &[&str] = &[
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.google.Chrome",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "com.operasoftware.Opera",
    "com.vivaldi.Vivaldi",
    "org.chromium.Chromium",
    "app.zen-browser.zen",
    "com.kagi.kagimacOS",
    "com.duckduckgo.macos.browser",
];
const DE_MENSAJES: &[&str] = &[
    "com.apple.mail",
    "com.apple.MobileSMS",
    "com.apple.FaceTime",
    "com.microsoft.Outlook",
    "com.microsoft.teams2",
    "net.whatsapp.WhatsApp",
    "ru.keepcoder.Telegram",
    "org.telegram.desktop",
    "org.whispersystems.signal-desktop",
    "com.tinyspeck.slackmacgap",
    "com.hnc.Discord",
    "org.mozilla.thunderbird",
    "com.readdle.SparkDesktop",
];
const DE_ORDENES: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.Warp-Stable",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "com.apple.ScriptEditor2",
    "com.apple.Automator",
];
const DE_CLAVES: &[&str] = &[
    "com.apple.Passwords",
    "com.apple.keychainaccess",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.dashlane.dashlanephonefinal",
    "com.lastpass.LastPass",
    "com.markmcguill.strongbox.mac",
    "me.proton.pass.electron",
];

impl App {
    /// Ajustes del Sistema.
    #[must_use]
    pub fn ajustes() -> Self {
        Self {
            paquete: "com.apple.systempreferences".into(),
            nombre: "Ajustes del Sistema".into(),
        }
    }

    /// De qué clase es.
    #[must_use]
    pub fn clase(&self) -> Clase {
        let es = |lista: &[&str]| lista.iter().any(|p| p.eq_ignore_ascii_case(&self.paquete));
        if es(&["com.apple.systempreferences"]) {
            Clase::Ajustes
        } else if es(NAVEGADORES) {
            Clase::Navegador
        } else if es(DE_MENSAJES) {
            Clase::Mensajes
        } else if es(DE_ORDENES) {
            Clase::Ordenes
        } else if es(DE_CLAVES) {
            Clase::Claves
        } else if self.paquete.starts_with("es.undaload.") {
            Clase::Undaload
        } else {
            Clase::Normal
        }
    }
}

/// Los paneles de Ajustes que ni dan permisos, ni abren el Mac a otros, ni llevan a una cuenta, como los escribe macOS en
/// español, en inglés y en chino. En los demás, y en uno que no se conozca, cada cambio se pregunta.
const PANELES_SIN_PERMISOS: &[&str] = &[
    "apariencia",
    "aspecto",
    "appearance",
    "外观",
    "barra de menus",
    "menu bar",
    "菜单栏",
    "bateria",
    "energia",
    "energy",
    "能源",
    "battery",
    "电池",
    "bluetooth",
    "蓝牙",
    "centro de control",
    "control center",
    "控制中心",
    "concentracion",
    "focus",
    "专注模式",
    "escritorio y dock",
    "desktop & dock",
    "桌面与程序坞",
    "fondo de pantalla",
    "wallpaper",
    "墙纸",
    "notificaciones",
    "notifications",
    "通知",
    "pantallas",
    "displays",
    "显示器",
    "raton",
    "mouse",
    "鼠标",
    "salvapantallas",
    "screen saver",
    "屏幕保护程序",
    "sonido",
    "sound",
    "声音",
    "spotlight",
    "聚焦",
    "teclado",
    "keyboard",
    "键盘",
    "trackpad",
    "触控板",
];

pub(super) fn llano(texto: &str) -> String {
    strip_accents(&texto.trim().to_lowercase())
}

/// Qué clase de control es. Lo dice macOS, no el modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Papel {
    /// Una fila de una lista: un archivo, un correo, un apartado.
    #[serde(alias = "Lateral")]
    Fila,
    /// Una pestaña.
    Pestana,
    /// El triángulo que enseña más.
    Despliega,
    /// Un botón.
    Boton,
    /// Un enlace.
    Enlace,
    /// Un interruptor o una casilla.
    Interruptor,
    /// Una lista de la que se elige un valor.
    Lista,
    /// Un regulador.
    Regulador,
    /// Un campo de una línea.
    Texto,
    /// Un campo de varias líneas.
    Parrafo,
    /// Un campo de contraseña.
    Secreto,
    /// Un archivo o una carpeta fuera de una lista: se abre, y no se puede elegir.
    Archivo,
    /// Cualquier otra cosa que se pueda pulsar.
    Otro,
    /// Un texto que solo se lee.
    Letrero,
}

impl Papel {
    fn dicho(self) -> &'static str {
        match self {
            Self::Fila => "row",
            Self::Pestana => "tab",
            Self::Despliega => "show more",
            Self::Boton => "button",
            Self::Enlace => "link",
            Self::Interruptor => "switch",
            Self::Lista => "list",
            Self::Regulador => "slider",
            Self::Texto => "field",
            Self::Parrafo => "text area",
            Self::Secreto => "password field, only for the person",
            Self::Archivo => "file or folder",
            Self::Otro => "item",
            Self::Letrero => "",
        }
    }

    /// Se escribe en él.
    #[must_use]
    pub fn se_escribe(self) -> bool {
        matches!(self, Self::Texto | Self::Parrafo)
    }

    /// Dice cómo está, y dejándolo como estaba se deshace.
    fn tiene_valor(self) -> bool {
        self.se_escribe() || matches!(self, Self::Interruptor | Self::Lista | Self::Regulador)
    }
}

/// Un control de la ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// Si es un botón, el texto que lleva delante: dice de quién es cada «Conectar».
    pub junto: String,
    /// Con qué lo reconoce quien pulsa. Cambia en cada lectura y no se le enseña a nadie.
    pub senal: String,
    /// Qué es.
    pub papel: Papel,
    /// Lo que pone. Lo ha escrito otro.
    pub rotulo: String,
    /// Cómo está: «sí», «no», un número, un texto.
    pub valor: String,
    /// Si al abrirlo hay que ir a otra señal, cuál.
    pub abre: Option<String>,
    /// Está dentro de una página web.
    pub en_web: bool,
    /// Es el que está elegido.
    pub elegido: bool,
    /// Se puede usar.
    pub activo: bool,
}

impl Control {
    /// ¿Es el mismo, aunque haya cambiado cómo está?
    fn mismo(&self, otro: &Self) -> bool {
        self.papel == otro.papel && self.rotulo == otro.rotulo && self.junto == otro.junto
    }

    /// ¿Se ve igual, esté donde esté su señal?
    fn igual(&self, otro: &Self) -> bool {
        self.mismo(otro)
            && self.valor == otro.valor
            && self.activo == otro.activo
            && self.elegido == otro.elegido
    }

    /// Cómo se le cuenta al modelo.
    fn contado(&self, n: Option<u32>) -> String {
        let Some(n) = n else {
            return entre(&self.rotulo, MAX_ESCRITO);
        };
        let mut dice = format!("{n} {}", self.papel.dicho());
        if !self.rotulo.is_empty() {
            let _ = write!(dice, " {}", entre(&self.rotulo, MAX_TEXTO));
        }
        if !self.junto.is_empty() {
            let _ = write!(dice, " (next to {})", entre(&self.junto, MAX_TEXTO));
        }
        if !self.valor.is_empty() && self.valor != self.rotulo {
            let valor = match self.valor.as_str() {
                SI => "on".to_owned(),
                NO => "off".to_owned(),
                v => entre(v, MAX_ESCRITO),
            };
            let _ = write!(dice, " = {valor}");
        }
        if self.elegido {
            dice.push_str(", chosen");
        }
        if !self.activo {
            dice.push_str(", disabled");
        }
        dice
    }
}

/// Lo que se ha leído de una ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ventana {
    /// Proceso al que pertenece.
    pub proceso: i32,
    /// Número de la ventana.
    pub numero: u64,
    /// Identificador de su app, comprobado por Undaload. Sin él, nada.
    pub de: Option<String>,
    /// Título: en Ajustes, el panel; en un navegador, la página.
    pub titulo: String,
    /// Lo que hay, en el orden en que se lee.
    pub controles: Vec<Control>,
    /// Los menús de la app, como se llaman en su idioma.
    pub menus: Vec<String>,
    /// macOS está pidiendo una clave o un permiso encima.
    pub pide_clave: bool,
    /// Es tan grande que no ha llegado entera.
    pub a_medias: bool,
    /// La señal de algo que se ve en el centro y no tiene valor: por ahí se baja y se sube.
    pub desplaza: Option<String>,
}

impl Ventana {
    /// ¿Se ve lo mismo? Las señales no cuentan: son otras en cada lectura.
    #[must_use]
    pub fn igual(&self, otra: &Self) -> bool {
        self.proceso == otra.proceso
            && self.numero == otra.numero
            && self.titulo == otra.titulo
            && self.controles.len() == otra.controles.len()
            && self
                .controles
                .iter()
                .zip(&otra.controles)
                .all(|(a, b)| a.igual(b))
    }
}

/// Algo escrito por otro, para enseñarlo entre «». Las suyas se cambian: cerrándolas podría seguir hablando como si lo
/// dijera la app.
pub(super) fn corto(texto: &str) -> String {
    hasta(texto, MAX_TEXTO)
}

fn hasta(texto: &str, tope: usize) -> String {
    // En una sola línea: con un salto, lo de detrás parecería dicho por la app.
    let limpio = para_ensenar(texto)
        .replace(['«', '»'], "\"")
        .replace('\n', " ⏎ ");
    if limpio.chars().count() <= tope {
        return limpio;
    }
    let corto: String = limpio.chars().take(tope).collect();
    format!("{corto}…")
}

fn entre(texto: &str, tope: usize) -> String {
    format!("«{}»", hasta(texto, tope))
}

/// Una lectura con cada control numerado. Mientras un control siga en la ventana conserva su número, y uno que ya no está no
/// se lo deja a otro: con el de una lectura vieja no se puede acabar en el botón que no era.
#[derive(Clone, Debug)]
pub struct Leida {
    ventana: Ventana,
    numeros: Vec<Option<u32>>,
    ultimo: u32,
}

impl Leida {
    /// La primera de una app.
    #[must_use]
    pub fn nueva(ventana: Ventana) -> Self {
        let vacia = Ventana {
            controles: Vec::new(),
            ..ventana.clone()
        };
        let nada = Self {
            ventana: vacia,
            numeros: Vec::new(),
            ultimo: 0,
        };
        nada.sigue(ventana)
    }

    /// La siguiente.
    #[must_use]
    pub fn sigue(&self, ventana: Ventana) -> Self {
        let es_la_misma =
            self.ventana.proceso == ventana.proceso && self.ventana.numero == ventana.numero;
        let mut ultimo = self.ultimo;
        let mut otro = || {
            ultimo += 1;
            Some(ultimo)
        };
        let numeros = ventana
            .controles
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if c.papel == Papel::Letrero {
                    return None;
                }
                let mismos = |v: &Ventana| -> Vec<usize> {
                    let suyos = v.controles.iter().enumerate();
                    suyos.filter(|(_, o)| o.mismo(c)).map(|(i, _)| i).collect()
                };
                let (antes, ahora) = (mismos(&self.ventana), mismos(&ventana));
                // Con otros tantos que se llaman igual, el que ocupa su puesto. Si falta o sobra uno no se sabe cuál es cuál.
                let suyo = (es_la_misma && antes.len() == ahora.len())
                    .then(|| ahora.iter().position(|n| *n == i))
                    .flatten()
                    .and_then(|puesto| self.numeros[antes[puesto]]);
                suyo.or_else(&mut otro)
            })
            .collect();
        Self {
            ventana,
            numeros,
            ultimo,
        }
    }

    /// Lo leído.
    #[must_use]
    pub fn ventana(&self) -> &Ventana {
        &self.ventana
    }

    /// El que lleva ese número, si sigue ahí.
    #[must_use]
    pub fn control(&self, n: u32) -> Option<&Control> {
        let i = self.numeros.iter().position(|suyo| *suyo == Some(n))?;
        self.ventana.controles.get(i)
    }

    fn lineas(&self) -> impl Iterator<Item = (Option<u32>, &Control)> {
        self.numeros.iter().copied().zip(&self.ventana.controles)
    }

    /// Qué ventana es. Va siempre en la primera línea: es lo que queda de una lectura vieja.
    fn cabecera(&self, app: &App) -> String {
        format!(
            "{}, window {}.",
            entre(&app.nombre, MAX_TEXTO),
            entre(&self.ventana.titulo, MAX_TEXTO)
        )
    }

    /// Entera, o solo lo que tenga alguna de las palabras de `busca`.
    #[must_use]
    pub fn contada(&self, app: &App, busca: Option<&str>) -> String {
        let palabras: Vec<String> = busca
            .map(llano)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let vale = |c: &Control| {
            let todo = llano(&format!("{} {} {}", c.rotulo, c.junto, c.valor));
            palabras.is_empty() || palabras.iter().any(|p| todo.contains(p.as_str()))
        };
        let suyas: Vec<String> = self
            .lineas()
            .filter(|(_, c)| vale(c))
            .map(|(n, c)| c.contado(n))
            .collect();
        let mut dice = self.cabecera(app);
        if palabras.is_empty() && !self.ventana.menus.is_empty() {
            let _ = write!(
                dice,
                "\nMenus: {}",
                entre(&self.ventana.menus.join(", "), MAX_ESCRITO)
            );
        }
        for linea in suyas.iter().take(LINEAS) {
            dice.push('\n');
            dice.push_str(linea);
        }
        if suyas.is_empty() {
            dice.push_str("\nNothing there says that.");
        } else if suyas.len() > LINEAS {
            let _ = write!(
                dice,
                "\n{} more lines: use busca to see only some.",
                suyas.len() - LINEAS
            );
        }
        if self.ventana.a_medias {
            dice.push_str("\nThe window is too big to read whole: scroll to see the rest.");
        }
        dice
    }

    /// Lo que ha cambiado desde `antes`. Entera, si es otra ventana o ha cambiado casi toda.
    #[must_use]
    pub fn contada_desde(&self, app: &App, antes: &Self) -> String {
        let otra = self.ventana.numero != antes.ventana.numero;
        let nuevas: Vec<String> = self
            .lineas()
            .filter(|(n, c)| match n {
                Some(n) => antes.control(*n).is_none_or(|a| !a.igual(c)),
                None => !antes.ventana.controles.contains(c),
            })
            .map(|(n, c)| c.contado(n))
            .collect();
        if otra || nuevas.len() * 2 > self.ventana.controles.len().max(8) {
            return self.contada(app, None);
        }
        let idas: Vec<String> = antes
            .lineas()
            .filter_map(|(n, _)| n.filter(|n| self.control(*n).is_none()))
            .map(|n| n.to_string())
            .collect();
        let mut dice = self.cabecera(app);
        if nuevas.is_empty() && idas.is_empty() && self.ventana.titulo == antes.ventana.titulo {
            dice.push_str("\nNothing has changed in it.");
            return dice;
        }
        if !nuevas.is_empty() {
            let _ = write!(dice, "\nNew or changed:\n{}", nuevas.join("\n"));
        }
        if !idas.is_empty() {
            let _ = write!(dice, "\nNo longer there: {}", idas.join(", "));
        }
        dice
    }
}

/// Una tecla, con las que se mantienen pulsadas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tecla {
    /// `cmd`, `shift`, `alt` y `ctrl`, en ese orden y sin repetir.
    pub con: Vec<&'static str>,
    /// Una letra, una cifra, un signo o el nombre de la tecla.
    pub cual: String,
}

/// Las que se llaman por su nombre.
const CON_NOMBRE: &[&str] = &[
    "return", "tab", "space", "delete", "escape", "up", "down", "left", "right", "home", "end",
    "pageup", "pagedown",
];

impl Tecla {
    /// «cmd+shift+n», «return».
    #[must_use]
    pub fn leer(dicha: &str) -> Option<Self> {
        let dicha = dicha.trim().to_lowercase();
        // «cmd++» es ⌘ y el más.
        let (con, cual) = match dicha.strip_suffix("++") {
            Some(antes) => (antes, "+"),
            None => dicha.rsplit_once('+').unwrap_or(("", &dicha)),
        };
        let mut puestas = [false; 4];
        for una in con.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            let cual = match una {
                "cmd" | "command" | "⌘" => 0,
                "shift" | "⇧" => 1,
                "alt" | "option" | "opt" | "⌥" => 2,
                "ctrl" | "control" | "⌃" => 3,
                _ => return None,
            };
            puestas[cual] = true;
        }
        let cual = match cual.trim() {
            "enter" | "intro" => "return",
            "backspace" => "delete",
            "esc" => "escape",
            otra => otra,
        };
        let vale = CON_NOMBRE.contains(&cual)
            || cual.chars().count() == 1 && !cual.chars().any(char::is_control);
        let con = ["cmd", "shift", "alt", "ctrl"];
        vale.then(|| Self {
            con: con
                .into_iter()
                .zip(puestas)
                .filter_map(|(m, si)| si.then_some(m))
                .collect(),
            cual: cual.to_owned(),
        })
    }

    /// Lleva esa.
    #[must_use]
    pub fn lleva(&self, cual: &str) -> bool {
        self.con.contains(&cual)
    }

    /// Como la dibuja macOS: «⇧⌘N».
    #[must_use]
    pub fn dibujada(&self) -> String {
        let signos = [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')];
        let mut dice: String = signos
            .iter()
            .filter_map(|(m, signo)| self.lleva(m).then_some(*signo))
            .collect();
        dice.push_str(match self.cual.as_str() {
            "return" => "↩",
            "delete" => "⌫",
            "tab" => "⇥",
            "escape" => "⎋",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            _ => "",
        });
        if dice.chars().last().is_none_or(|c| "⌃⌥⇧⌘".contains(c)) {
            dice.push_str(&self.cual.to_uppercase());
        }
        dice
    }
}

/// Lo que se le hace a una ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toque {
    /// Pulsar.
    Pulsar,
    /// Pulsar dos veces: abre un archivo o una carpeta.
    Abrir,
    /// Dejarlo en este valor.
    Poner(String),
    /// Escribir detrás de lo que haya.
    Escribir(String),
    /// Una tecla.
    Tecla(Tecla),
    /// Una orden de los menús de la app, desde el primero: «Archivo», «Nueva carpeta».
    Menu(Vec<String>),
    /// Bajar.
    Abajo,
    /// Subir.
    Arriba,
}

/// Un paso: qué se hace y sobre cuál.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paso {
    /// Su número en la última lectura.
    pub n: Option<u32>,
    /// Qué se le hace.
    pub toque: Toque,
}

/// Por qué no se toca, o se para.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// Pide una contraseña o un permiso de macOS.
    Clave,
    /// Es una app que guarda contraseñas.
    GuardaClaves,
    /// Es la propia Undaload.
    Undaload,
    /// La ventana no es de la app que se pidió.
    OtraApp,
    /// macOS ha dejado de dejarnos manejar esa app.
    SinPermiso,
    /// El toque salió y no se ha podido ver qué ha hecho: ni se da por hecho ni se repite.
    SinComprobar,
}

/// Qué se hace con un toque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Regla {
    /// Adelante: la persona ya ha dejado usar esa app.
    Libre,
    /// Solo con un sí, cada vez.
    Pregunta(Consecuencia),
    /// Nunca.
    Nunca(Motivo),
}

/// Lo que hay que saber de la conversación para decidir.
#[derive(Clone, Debug, Default)]
pub struct Sabe {
    /// Todo lo que ha escrito la persona.
    pub escrito: String,
    /// Qué dice el modelo que va a pasar. Solo sirve para preguntar de más.
    pub avisa: Option<Consecuencia>,
}

/// ¿Se puede ni siquiera mirar esa app?
///
/// # Errors
/// Por qué no.
pub fn se_mira(app: &App) -> Result<(), Motivo> {
    match app.clase() {
        Clase::Claves => Err(Motivo::GuardaClaves),
        Clase::Undaload => Err(Motivo::Undaload),
        _ => Ok(()),
    }
}

/// Si se hace, se pregunta o no se hace.
#[must_use]
pub fn regla(
    app: &App,
    ventana: &Ventana,
    sobre: Option<&Control>,
    toque: &Toque,
    sabe: &Sabe,
) -> Regla {
    if let Err(motivo) = se_mira(app) {
        return Regla::Nunca(motivo);
    }
    if ventana.de.as_deref() != Some(app.paquete.as_str()) {
        return Regla::Nunca(Motivo::OtraApp);
    }
    if ventana.pide_clave || sobre.is_some_and(|c| c.papel == Papel::Secreto) {
        return Regla::Nunca(Motivo::Clave);
    }
    if matches!(toque, Toque::Abajo | Toque::Arriba) {
        return Regla::Libre;
    }
    consecuencia(app, ventana, sobre, toque, sabe).map_or(Regla::Libre, Regla::Pregunta)
}

/// Lo más serio de lo que ve la app y de lo que avisa el modelo: él solo puede hacer que se pregunte más.
fn consecuencia(
    app: &App,
    ventana: &Ventana,
    sobre: Option<&Control>,
    toque: &Toque,
    sabe: &Sabe,
) -> Option<Consecuencia> {
    // El aviso es de todos los pasos juntos, y escribir no manda nada por sí solo: cuenta en lo que se pulsa.
    let escribe = matches!(toque, Toque::Escribir(_) | Toque::Poner(_));
    let avisa = sabe.avisa.filter(|_| !escribe);
    lo_que_se_ve(app, ventana, sobre, toque, sabe).max(avisa)
}

fn lo_que_se_ve(
    app: &App,
    ventana: &Ventana,
    sobre: Option<&Control>,
    toque: &Toque,
    sabe: &Sabe,
) -> Option<Consecuencia> {
    let clase = app.clase();
    let escribe = match toque {
        Toque::Escribir(t) | Toque::Poner(t) => Some(t.as_str()),
        _ => None,
    };
    let se_mueve = sobre
        .is_some_and(|c| matches!(c.papel, Papel::Fila | Papel::Pestana | Papel::Despliega))
        && *toque == Toque::Pulsar;
    match clase {
        // Lo que se escribe allí lo hace el Mac.
        Clase::Ordenes if !se_mueve => return Some(Consecuencia::Ordenes),
        Clase::Ajustes if !se_mueve => {
            let panel = llano(&ventana.titulo);
            if !PANELES_SIN_PERMISOS.contains(&panel.as_str()) {
                return Some(Consecuencia::Permisos);
            }
        }
        _ => {}
    }
    let en_la_red = matches!(clase, Clase::Navegador | Clase::Mensajes);
    let mueve = app.paquete == FINDER && mueve_archivos(sobre, toque);
    if let Some(texto) = escribe {
        // Una línea nueva es la tecla de mandar.
        let con_salto = texto.contains(['\n', '\r']) && en_la_red;
        // Una página puede quedarse con lo que se escribe en ella sin esperar a que se mande.
        let ajeno = clase == Clase::Navegador && !lo_escribio(texto, &sabe.escrito);
        return if con_salto {
            Some(Consecuencia::Envia)
        } else {
            ajeno.then_some(Consecuencia::SaleAlgo)
        };
    }
    let que = match toque {
        Toque::Tecla(tecla) => de_la_tecla(tecla, en_la_red).or_else(|| {
            // Intro y espacio pulsan el botón que esté elegido, y cuál es no se sabe: vale el peor de los que hay a la vista.
            let pulsa = tecla.con.is_empty() && ["return", "space"].contains(&tecla.cual.as_str());
            let escribiendo = sobre.is_some_and(|c| c.papel.se_escribe());
            (pulsa && !escribiendo).then(|| el_peor(ventana)).flatten()
        }),
        Toque::Menu(ruta) => ruta.last().and_then(|m| del_rotulo(m, en_la_red)),
        Toque::Pulsar | Toque::Abrir => sobre.and_then(|c| {
            match c.papel {
                // En una calculadora «Borrar todo» no borra nada de nadie.
                _ if app.paquete == "com.apple.calculator" => None,
                Papel::Boton | Papel::Enlace | Papel::Otro | Papel::Interruptor => {
                    if c.rotulo.trim().is_empty() && c.junto.trim().is_empty() {
                        return (c.papel == Papel::Boton).then_some(Consecuencia::NoSeSabe);
                    }
                    let suyo = del_rotulo(&c.rotulo, en_la_red);
                    suyo.or_else(|| abre_un_programa(app, c, toque))
                }
                Papel::Fila | Papel::Archivo => abre_un_programa(app, c, toque),
                _ => None,
            }
        }),
        _ => None,
    };
    que.or_else(|| mueve.then_some(Consecuencia::Mueve))
}

const FINDER: &str = "com.apple.finder";

/// Los archivos tienen su herramienta, que mira a qué carpeta van y quién la ve. Por la ventana no se sabe: se pregunta siempre.
fn mueve_archivos(sobre: Option<&Control>, toque: &Toque) -> bool {
    match toque {
        Toque::Tecla(tecla) => mueve_la_tecla(tecla),
        Toque::Menu(ruta) => mueve_en_el_menu(ruta),
        Toque::Pulsar => sobre.is_some_and(|c| {
            matches!(c.papel, Papel::Boton | Papel::Otro) && mueve_al_pulsar(&c.rotulo)
        }),
        _ => false,
    }
}

/// Abrir un programa es dejarle hacer lo suyo; un documento o una carpeta solo se ven. Sin saber qué es, cuenta como programa.
fn abre_un_programa(app: &App, c: &Control, toque: &Toque) -> Option<Consecuencia> {
    const DOCUMENTOS: &[&str] = &[
        "pdf", "txt", "md", "rtf", "rtfd", "doc", "docx", "odt", "pages", "xls", "xlsx", "ods",
        "csv", "numbers", "ppt", "pptx", "key", "epub", "jpg", "jpeg", "png", "gif", "heic",
        "webp", "tif", "tiff", "svg", "mp3", "m4a", "flac", "wav", "aac", "ogg", "mp4", "mkv",
        "mov", "avi", "webm", "srt", "ics", "vcf", "cbz", "cbr", "zip", "rar", "7z",
    ];
    // En las demás una fila es un correo, una nota o una canción: abrirla solo la enseña.
    if app.paquete != FINDER {
        return None;
    }
    if *toque != Toque::Abrir {
        return None;
    }
    // Una fila dice además el tamaño y de qué clase es. Un apartado de la barra lateral no dice más que su nombre.
    let mut columnas = c.rotulo.split(SEPARA);
    let nombre = columnas.next().unwrap_or_default();
    let es_carpeta = |t: &str| ["carpeta", "folder", "文件夹"].contains(&llano(t).as_str());
    if columnas.any(es_carpeta) {
        return None;
    }
    // Un sitio de la barra lateral no tiene columnas ni termina en nada.
    if c.papel == Papel::Fila && !c.rotulo.contains(SEPARA) && !nombre.contains('.') {
        return None;
    }
    let acaba = nombre
        .trim()
        .rsplit_once('.')
        .map(|(_, fin)| fin.to_lowercase());
    let documento = acaba.is_some_and(|fin| DOCUMENTOS.contains(&fin.as_str()));
    (!documento).then_some(Consecuencia::Abre)
}

/// Lo que separa, en el nombre de una fila, lo de cada columna.
pub const SEPARA: &str = " · ";

/// Lo más serio de lo que se puede pulsar ahora en esa ventana.
fn el_peor(ventana: &Ventana) -> Option<Consecuencia> {
    let botones = ventana.controles.iter().filter(|c| c.papel == Papel::Boton);
    botones.filter_map(|c| del_rotulo(&c.rotulo, false)).max()
}

/// La conversación aparte con quien maneja una web. Solo guarda la última lectura: las de antes ya no valen y ocupan.
pub(super) struct Charla {
    pub(super) dichos: Vec<Dicho>,
    ultima: Option<usize>,
    /// Lo que queda de la última cuando llegue otra.
    en_corto: String,
}

impl Charla {
    pub(super) fn nueva(para: String) -> Self {
        Self {
            dichos: vec![Dicho::Persona(para)],
            ultima: None,
            en_corto: String::new(),
        }
    }

    /// Lo que se ve ahora, y con qué se queda de ello cuando llegue lo siguiente.
    pub(super) fn vista_de(&mut self, contada: String, en_corto: String) {
        let de_la_de_antes = std::mem::replace(&mut self.en_corto, en_corto);
        if let Some(Dicho::App(texto)) = self.ultima.and_then(|i| self.dichos.get_mut(i)) {
            *texto = de_la_de_antes;
        }
        self.ultima = Some(self.dichos.len());
        self.dichos.push(Dicho::App(contada));
    }
}

impl Charla {
    pub(super) fn vuelta(&mut self, id: String, texto: &str) {
        self.dichos.push(Dicho::Vuelta {
            id,
            texto: texto.to_owned(),
        });
    }
}

/// Algo que se ha cambiado, comprobado leyéndolo otra vez.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cambio {
    /// En qué app.
    pub app: App,
    /// En qué ventana.
    pub panel: String,
    /// Qué control.
    pub rotulo: String,
    /// De qué clase.
    pub papel: Papel,
    /// Cómo estaba.
    pub antes: String,
    /// Cómo ha quedado.
    pub despues: String,
}

/// Lo que se le pregunta a la persona antes de un toque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pregunta {
    /// En qué app.
    pub app: App,
    /// En qué ventana.
    pub panel: String,
    /// Qué control, tal como lo escribe la ventana.
    pub rotulo: String,
    /// El texto que lleva delante, si es un botón.
    pub junto: String,
    /// Qué se le va a hacer. Lo que se escriba va entero.
    pub toque: Toque,
    /// Por qué se pregunta.
    pub porque: Consecuencia,
}

/// Por qué no se ha podido tocar o mirar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// La app o quien pulsa no contesta.
    NoContesta,
    /// Eso no se puede hacer con la ventana detrás. No ha tocado nada.
    Tapada,
    /// macOS ya no deja.
    SinPermiso,
    /// El toque salió, y no se sabe en qué quedó.
    SinComprobar,
}

/// Quien mira y pulsa de verdad, y quien pregunta a la persona.
pub trait Conductor: Send + Sync {
    /// Lee la ventana ahora.
    fn mirar(&self) -> impl Future<Output = Result<Ventana, Fallo>> + Send;

    /// Hace un toque que ya está permitido, y no vuelve hasta que la ventana se ha asentado. Sin control, es a la
    /// ventana entera.
    fn tocar(
        &self,
        sobre: Option<&Control>,
        toque: &Toque,
    ) -> impl Future<Output = Result<(), Fallo>> + Send;

    /// Pregunta a la persona. Sin respuesta, es que no.
    fn preguntar(&self, que: &Pregunta) -> impl Future<Output = bool> + Send;

    /// Va a hacer esto, para que se vea.
    fn haciendo(&self, sobre: Option<&Control>, toque: &Toque);

    /// Algo ha cambiado y se ha comprobado. Se dice en el momento: si se corta a medias, ya está apuntado.
    fn cambiado(&self, cambio: &Cambio);
}

/// Cómo ha acabado una tanda de pasos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fin {
    /// Se han hecho todos. Si ha servido lo dice la lectura.
    Hechos,
    /// No se han podido hacer todos.
    AMedias,
    /// Le toca a la persona.
    Persona(Motivo),
    /// La persona ha dicho que no.
    Negado,
}

/// Lo que deja una tanda de pasos.
#[derive(Clone, Debug)]
pub struct Vuelta {
    /// Cómo ha acabado.
    pub fin: Fin,
    /// Lo que se le cuenta al modelo. Lleva texto de la ventana.
    pub dice: String,
    /// La última lectura, si se ha podido leer.
    pub leida: Option<Leida>,
}

/// Hace esos pasos uno a uno. Antes de cada uno la ventana tiene que seguir como se enseñó, y se para en cuanto uno no se
/// puede, la persona dice que no o aparece otra ventana.
pub async fn hacer<D: Conductor>(
    conductor: &D,
    app: &App,
    ensenada: &Leida,
    pasos: &[Paso],
    sabe: &Sabe,
) -> Vuelta {
    let mut leida = match conductor.mirar().await {
        Ok(v) => ensenada.sigue(v),
        Err(e) => return acaba(app, ensenada, None, 0, pasos.len(), Err(e.into())),
    };
    for (hechos, paso) in pasos.iter().enumerate() {
        let cual = match un_paso(conductor, app, &leida, paso, sabe).await {
            Ok(despues) => despues,
            Err((por, ahora)) => {
                let ultima = Some(ahora.unwrap_or(leida));
                return acaba(app, ensenada, ultima, hechos, pasos.len(), Err(por));
            }
        };
        let otra_ventana = cual.ventana.numero != leida.ventana.numero;
        leida = cual;
        let quedan = hechos + 1 < pasos.len();
        if otra_ventana && quedan {
            let por = Por::OtraVentana;
            return acaba(
                app,
                ensenada,
                Some(leida),
                hechos + 1,
                pasos.len(),
                Err(por),
            );
        }
    }
    acaba(app, ensenada, Some(leida), pasos.len(), pasos.len(), Ok(()))
}

/// Por qué no se ha seguido.
enum Por {
    /// Ese número ya no está.
    NoEsta(u32),
    /// Está, y no se puede usar.
    Apagado(u32),
    /// Eso no se le hace a uno así.
    NoVale(&'static str),
    /// La ventana cambió mientras se preguntaba.
    HaCambiado,
    /// Ha salido otra delante.
    OtraVentana,
    Tapada,
    NoContesta,
    Negado,
    Persona(Motivo),
}

impl From<Fallo> for Por {
    fn from(f: Fallo) -> Self {
        match f {
            Fallo::NoContesta => Self::NoContesta,
            Fallo::Tapada => Self::Tapada,
            Fallo::SinPermiso => Self::Persona(Motivo::SinPermiso),
            Fallo::SinComprobar => Self::Persona(Motivo::SinComprobar),
        }
    }
}

fn acaba(
    app: &App,
    ensenada: &Leida,
    leida: Option<Leida>,
    hechos: usize,
    pedidos: usize,
    como: Result<(), Por>,
) -> Vuelta {
    let (fin, por) = match como {
        Ok(()) => (Fin::Hechos, String::new()),
        Err(por) => {
            let fin = match &por {
                Por::Persona(motivo) => Fin::Persona(*motivo),
                Por::Negado => Fin::Negado,
                _ => Fin::AMedias,
            };
            (fin, dicho(&por))
        }
    };
    let mut dice = match &leida {
        Some(l) => l.contada_desde(app, ensenada),
        None => format!("{}: it cannot be read now.", entre(&app.nombre, MAX_TEXTO)),
    };
    if fin != Fin::Hechos {
        let _ = write!(dice, "\nDone {hechos} of {pedidos} steps. {por}");
    }
    Vuelta { fin, dice, leida }
}

fn dicho(por: &Por) -> String {
    match por {
        Por::NoEsta(n) => return format!("There is no {n} in the window now. Nothing touched."),
        Por::Apagado(n) => return format!("{n} is disabled. Nothing touched."),
        Por::NoVale(por) => por,
        Por::HaCambiado => {
            "The window changed while they were being asked. Nothing touched: look again."
        }
        Por::OtraVentana => "Another window has come up: look at it before going on.",
        Por::Tapada => {
            "That cannot be done with the window behind the others: use a menu or a key instead."
        }
        Por::NoContesta => "The app does not answer.",
        Por::Negado => "They said no. Do not insist.",
        Por::Persona(motivo) => para_el_modelo(*motivo),
    }
    .to_owned()
}

/// Lo que se le cuenta al modelo de lo que no puede hacer él.
#[must_use]
pub fn para_el_modelo(motivo: Motivo) -> &'static str {
    match motivo {
        Motivo::Clave => {
            "It asks for a password: they have to type it themselves. Tell them, and go on when they say it is done."
        }
        Motivo::GuardaClaves => {
            "That app keeps passwords, and you never see those. Tell them how to do it."
        }
        Motivo::Undaload => "That is this very app: use its own tools.",
        Motivo::OtraApp => "That window is not from the app you asked for. Nothing touched.",
        Motivo::SinPermiso => {
            "macOS no longer lets Undaload use that app. They can allow it in Undaload's settings, under \
             «Manejar otras apps»."
        }
        Motivo::SinComprobar => {
            "Something was touched and how it ended could not be checked. Do not take it as done or repeat it: ask \
             them to look."
        }
    }
}

type NoSigue = (Por, Option<Leida>);

/// Un paso, con todo lo que hay que mirar antes y después.
async fn un_paso<D: Conductor>(
    conductor: &D,
    app: &App,
    leida: &Leida,
    paso: &Paso,
    sabe: &Sabe,
) -> Result<Leida, NoSigue> {
    let solo = |por: Por| (por, None);
    let suyo = match paso.n {
        None => None,
        Some(n) => {
            let c = leida.control(n).ok_or_else(|| solo(Por::NoEsta(n)))?;
            if !c.activo {
                return Err(solo(Por::Apagado(n)));
            }
            Some((n, c.clone()))
        }
    };
    let sobre = suyo.as_ref().map(|(_, c)| c);
    let Some(toque) = que_le_vale(sobre, &paso.toque).map_err(|por| solo(Por::NoVale(por)))? else {
        // Ya está como se pide.
        return Ok(leida.clone());
    };
    let mut ahora = leida.clone();
    match regla(app, leida.ventana(), sobre, &toque, sabe) {
        Regla::Nunca(motivo) => return Err(solo(Por::Persona(motivo))),
        Regla::Libre => {}
        Regla::Pregunta(porque) => {
            let que = Pregunta {
                app: app.clone(),
                panel: corto(&leida.ventana.titulo),
                rotulo: sobre.map(|c| corto(&c.rotulo)).unwrap_or_default(),
                junto: sobre.map(|c| corto(&c.junto)).unwrap_or_default(),
                toque: toque.clone(),
                porque,
            };
            if !conductor.preguntar(&que).await {
                return Err(solo(Por::Negado));
            }
            // Ha podido tardar: tiene que seguir justo lo que se le enseñó.
            let v = conductor.mirar().await.map_err(|e| solo(e.into()))?;
            ahora = leida.sigue(v);
            let sigue = ahora.ventana.numero == leida.ventana.numero
                && ahora.ventana.titulo == leida.ventana.titulo;
            let el_mismo = suyo
                .as_ref()
                .is_none_or(|(n, antes)| ahora.control(*n).is_some_and(|c| c.igual(antes)));
            // Sin control, lo que se manda le llega a lo que haya: tiene que ser todo igual.
            let vale = if suyo.is_some() {
                sigue && el_mismo
            } else {
                ahora.ventana.igual(&leida.ventana)
            };
            if let Regla::Nunca(motivo) = regla(app, &ahora.ventana, sobre, &toque, sabe) {
                return Err((Por::Persona(motivo), Some(ahora)));
            }
            if !vale {
                return Err((Por::HaCambiado, Some(ahora)));
            }
        }
    }
    let en_ella = suyo.as_ref().and_then(|(n, _)| ahora.control(*n)).cloned();
    conductor.haciendo(en_ella.as_ref(), &toque);
    let tocado = conductor.tocar(en_ella.as_ref(), &toque).await;
    if let Err(e) = tocado {
        return Err((e.into(), Some(ahora)));
    }
    let despues = match conductor.mirar().await {
        Ok(v) => ahora.sigue(v),
        // El toque ya ha salido: que no se lea no es que no se haya hecho.
        Err(Fallo::NoContesta | Fallo::Tapada) => {
            return Err((Fallo::SinComprobar.into(), Some(ahora)));
        }
        Err(e) => return Err((e.into(), Some(ahora))),
    };
    if despues.ventana.de.as_deref() != Some(app.paquete.as_str()) {
        return Err(solo(Por::Persona(Motivo::OtraApp)));
    }
    if let Some((n, antes)) = suyo
        && let Some(cambio) = cambiado(app, &ahora, &despues, n, &antes)
    {
        conductor.cambiado(&cambio);
    }
    Ok(despues)
}

/// Lo que de verdad hay que hacerle a ese control para eso. Nada, si ya está así.
fn que_le_vale(sobre: Option<&Control>, toque: &Toque) -> Result<Option<Toque>, &'static str> {
    let Some(c) = sobre else {
        return match toque {
            Toque::Pulsar | Toque::Abrir | Toque::Poner(_) => {
                Err("That needs the number of a control.")
            }
            _ => Ok(Some(toque.clone())),
        };
    };
    match toque {
        // Un interruptor no se escribe, se pulsa: los de ahora no hacen caso de otra forma.
        Toque::Poner(valor) if c.papel == Papel::Interruptor => {
            let quiere = match llano(valor).as_str() {
                "si" | "1" | "on" | "yes" | "true" | "encendido" | "activado" => SI,
                "no" | "0" | "off" | "false" | "apagado" | "desactivado" => NO,
                _ => return Err("A switch is only on or off."),
            };
            Ok((c.valor != quiere).then_some(Toque::Pulsar))
        }
        Toque::Pulsar if c.papel == Papel::Archivo => {
            Err("That one only opens, with abrir. To choose it, see the folder as a list first.")
        }
        Toque::Poner(_) if !c.papel.tiene_valor() => Err("That one has no value to set."),
        Toque::Escribir(_) if !c.papel.se_escribe() => Err("Nothing can be typed in that one."),
        // Pulsar un campo no hace nada que se vea: deja el cursor dentro.
        _ => Ok(Some(toque.clone())),
    }
}

/// Lo que ha cambiado en un control que tiene valor. De un botón no se sabe qué ha hecho, y no se da por hecho.
fn cambiado(app: &App, antes: &Leida, despues: &Leida, n: u32, era: &Control) -> Option<Cambio> {
    let ahora = despues.control(n)?;
    let misma = despues.ventana.titulo == antes.ventana.titulo;
    (misma && era.papel.tiene_valor() && ahora.valor != era.valor).then(|| Cambio {
        app: app.clone(),
        panel: antes.ventana.titulo.clone(),
        rotulo: era.rotulo.clone(),
        papel: era.papel,
        antes: era.valor.clone(),
        despues: ahora.valor.clone(),
    })
}

/// Cómo está un interruptor encendido.
pub const SI: &str = "sí";
/// Cómo está uno apagado.
pub const NO: &str = "no";

/// Deja un control como estaba. Lo ha pedido la persona con su botón: no se pregunta otra vez, y todo lo demás se
/// mira igual. Contesta si ha quedado como antes.
///
/// # Errors
/// Si la app no contesta.
pub async fn deshacer<D: Conductor>(conductor: &D, cambio: &Cambio) -> Result<bool, Fallo> {
    let sabe = Sabe::default();
    let mut vista = conductor.mirar().await?;
    let proceso = vista.proceso;
    if vista.titulo != cambio.panel {
        let fila = vista
            .controles
            .iter()
            .find(|c| c.papel == Papel::Fila && c.rotulo == cambio.panel)
            .cloned();
        let Some(fila) = fila else { return Ok(false) };
        if regla(&cambio.app, &vista, Some(&fila), &Toque::Pulsar, &sabe) != Regla::Libre {
            return Ok(false);
        }
        conductor.tocar(Some(&fila), &Toque::Pulsar).await?;
        vista = conductor.mirar().await?;
    }
    let toque = if cambio.papel == Papel::Interruptor {
        Toque::Pulsar
    } else {
        Toque::Poner(cambio.antes.clone())
    };
    // Con dos que se llamen igual no se sabe cuál era.
    let [suyo] = &suyos(&vista, cambio)[..] else {
        return Ok(false);
    };
    let sigue_cambiado = suyo.valor == cambio.despues && suyo.activo;
    let vedado = matches!(
        regla(&cambio.app, &vista, Some(suyo), &toque, &sabe),
        Regla::Nunca(_)
    );
    if vista.proceso != proceso || vista.titulo != cambio.panel || !sigue_cambiado || vedado {
        return Ok(false);
    }
    conductor.tocar(Some(suyo), &toque).await?;
    let queda = conductor.mirar().await?;
    Ok(matches!(&suyos(&queda, cambio)[..], [c] if c.valor == cambio.antes))
}

fn suyos(v: &Ventana, cambio: &Cambio) -> Vec<Control> {
    v.controles
        .iter()
        .filter(|c| c.papel == cambio.papel && c.rotulo == cambio.rotulo)
        .cloned()
        .collect()
}

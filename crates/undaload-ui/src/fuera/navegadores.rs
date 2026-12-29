//! La extensión para los navegadores. No está en ninguna tienda: se conecta desde Ajustes, y eso son dos cosas.
//! La app deja la extensión en una carpeta suya y una ficha donde el navegador busca los programas con los que
//! se puede hablar; la persona añade esa carpeta en su navegador. La de Safari va dentro de la app.

use std::path::{Path, PathBuf};

use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, RcBlock, class, msg_send};
use serde_json::json;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::guardado;

use super::quien::{self, Pieza};
use crate::errores::Sujeto;
use crate::state::{State, Tono};

/// Cómo se llama el recadero para los navegadores, y cómo nuestra extensión en cada familia. El identificador
/// de Chromium sale de la clave pública de su ficha.
const RECADERO: &str = "es.undaload.navegador";
const EN_CHROMIUM: &str = "chrome-extension://mgikdjpialbgjgageeomebcmgahigejn/";
const EN_FIREFOX: &str = "navegador@undaload.es";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    Chromium,
    Firefox,
    Safari,
}

/// Un navegador que se conoce.
#[derive(Debug, PartialEq, Eq)]
pub struct Cual {
    pub id: &'static str,
    pub nombre: &'static str,
    pub familia: Familia,
    /// Su app.
    app: &'static str,
    /// Su carpeta en `Application Support`, donde mira las fichas.
    datos: &'static str,
    /// La página en la que se añaden extensiones.
    pub pagina: &'static str,
}

pub const CONOCIDOS: [Cual; 9] = [
    Cual {
        id: "safari",
        nombre: "Safari",
        familia: Familia::Safari,
        app: "Safari.app",
        datos: "",
        pagina: "",
    },
    Cual {
        id: "chrome",
        nombre: "Google Chrome",
        familia: Familia::Chromium,
        app: "Google Chrome.app",
        datos: "Google/Chrome",
        pagina: "chrome://extensions",
    },
    Cual {
        id: "brave",
        nombre: "Brave",
        familia: Familia::Chromium,
        app: "Brave Browser.app",
        datos: "BraveSoftware/Brave-Browser",
        pagina: "brave://extensions",
    },
    Cual {
        id: "edge",
        nombre: "Microsoft Edge",
        familia: Familia::Chromium,
        app: "Microsoft Edge.app",
        datos: "Microsoft Edge",
        pagina: "edge://extensions",
    },
    Cual {
        id: "vivaldi",
        nombre: "Vivaldi",
        familia: Familia::Chromium,
        app: "Vivaldi.app",
        datos: "Vivaldi",
        pagina: "vivaldi://extensions",
    },
    Cual {
        id: "opera",
        nombre: "Opera",
        familia: Familia::Chromium,
        app: "Opera.app",
        datos: "com.operasoftware.Opera",
        pagina: "opera://extensions",
    },
    Cual {
        id: "arc",
        nombre: "Arc",
        familia: Familia::Chromium,
        app: "Arc.app",
        datos: "Arc/User Data",
        pagina: "arc://extensions",
    },
    Cual {
        id: "chromium",
        nombre: "Chromium",
        familia: Familia::Chromium,
        app: "Chromium.app",
        datos: "Chromium",
        pagina: "chrome://extensions",
    },
    Cual {
        id: "firefox",
        nombre: "Firefox",
        familia: Familia::Firefox,
        app: "Firefox.app",
        datos: "Mozilla",
        pagina: "about:debugging#/runtime/this-firefox",
    },
];

impl Cual {
    /// Lo que hay que hacer en el navegador, paso a paso.
    pub fn pasos(&self) -> &'static [&'static str] {
        match self.familia {
            Familia::Chromium => &[
                "Abre la página de extensiones: copia su dirección con el botón de abajo y pégala en el navegador.",
                "Enciende «Modo de desarrollador», arriba a la derecha.",
                "Pulsa «Cargar extensión sin empaquetar» y elige la carpeta «chromium», que se abre con «Ver la carpeta».",
                "Si quieres que te ofrezca lo que se descargue en el navegador, enciéndelo en las opciones de la extensión.",
            ],
            Familia::Firefox => &[
                "Abre la página de complementos temporales: copia su dirección con el botón de abajo y pégala en Firefox.",
                "Pulsa «Cargar complemento temporal» y elige «manifest.json», en la carpeta «firefox», que se abre con «Ver la carpeta».",
                "Si quieres que te ofrezca lo que se descargue en Firefox, enciéndelo en las preferencias de la extensión.",
                "Firefox lo quita al cerrarse, porque solo deja fijos los que firma Mozilla: tendrás que repetirlo.",
            ],
            Familia::Safari => &[
                "Pulsa «Abrir Ajustes de Safari» y marca «Undaload» en Extensiones.",
                "Si no aparece, enciende «Permitir extensiones no firmadas» en Safari › Ajustes › Desarrollador. Safari lo apaga al cerrarse.",
                "Safari no deja que una extensión sepa qué se está descargando: lo que quieras aquí, con «Descargar con Undaload».",
            ],
        }
    }

    fn ficha(&self, soporte: &Path) -> PathBuf {
        soporte
            .join(self.datos)
            .join("NativeMessagingHosts")
            .join(format!("{RECADERO}.json"))
    }
}

/// Dónde deja la app su ficha en cada navegador, esté o no el navegador en este Mac.
pub(crate) fn fichas(soporte: &Path) -> impl Iterator<Item = (&'static str, PathBuf)> {
    CONOCIDOS
        .iter()
        .filter(|c| c.familia != Familia::Safari)
        .map(move |c| (c.nombre, c.ficha(soporte)))
}

/// Uno que está en este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Navegador {
    pub cual: &'static Cual,
    /// Ya sabe cómo hablar con la app. Que la extensión esté puesta solo lo sabe él.
    pub conectado: bool,
}

/// Lo que lleva la extensión, igual para todos menos su ficha.
const ARCHIVOS: [(&str, &[u8]); 18] = [
    (
        "coger.js",
        include_bytes!("../../../../macos/navegador/coger.js"),
    ),
    (
        "enlaces.js",
        include_bytes!("../../../../macos/navegador/enlaces.js"),
    ),
    (
        "fondo.js",
        include_bytes!("../../../../macos/navegador/fondo.js"),
    ),
    (
        "manejar.js",
        include_bytes!("../../../../macos/navegador/manejar.js"),
    ),
    (
        "undine.js",
        include_bytes!("../../../../macos/navegador/undine.js"),
    ),
    (
        "mirar.js",
        include_bytes!("../../../../macos/navegador/mirar.js"),
    ),
    (
        "opciones.html",
        include_bytes!("../../../../macos/navegador/opciones.html"),
    ),
    (
        "opciones.js",
        include_bytes!("../../../../macos/navegador/opciones.js"),
    ),
    (
        "panel.html",
        include_bytes!("../../../../macos/navegador/panel.html"),
    ),
    (
        "panel.css",
        include_bytes!("../../../../macos/navegador/panel.css"),
    ),
    (
        "panel.js",
        include_bytes!("../../../../macos/navegador/panel.js"),
    ),
    (
        "textos.js",
        include_bytes!("../../../../macos/navegador/textos.js"),
    ),
    (
        "_locales/es/messages.json",
        include_bytes!("../../../../macos/navegador/_locales/es/messages.json"),
    ),
    (
        "_locales/en/messages.json",
        include_bytes!("../../../../macos/navegador/_locales/en/messages.json"),
    ),
    (
        "_locales/zh_CN/messages.json",
        include_bytes!("../../../../macos/navegador/_locales/zh_CN/messages.json"),
    ),
    (
        "iconos/16.png",
        include_bytes!("../../../../macos/navegador/iconos/16.png"),
    ),
    (
        "iconos/32.png",
        include_bytes!("../../../../macos/navegador/iconos/32.png"),
    ),
    (
        "iconos/48.png",
        include_bytes!("../../../../macos/navegador/iconos/48.png"),
    ),
];
const GRANDE: (&str, &[u8]) = (
    "iconos/128.png",
    include_bytes!("../../../../macos/navegador/iconos/128.png"),
);

fn manifiesto(familia: Familia) -> &'static str {
    match familia {
        Familia::Chromium => include_str!("../../../../macos/navegador/manifest.chromium.json"),
        Familia::Firefox => include_str!("../../../../macos/navegador/manifest.firefox.json"),
        Familia::Safari => include_str!("../../../../macos/navegador/manifest.safari.json"),
    }
}

/// Deja la extensión en `carpeta`, y nada más en ella.
fn sacar(familia: Familia, carpeta: &Path) -> undaload_engines::Result<()> {
    for (nombre, bytes) in ARCHIVOS.iter().chain([&GRANDE]) {
        poner(&carpeta.join(nombre), bytes)?;
    }
    poner(
        &carpeta.join("manifest.json"),
        manifiesto(familia).as_bytes(),
    )
}

/// Solo si cambia: el navegador vigila la carpeta.
fn poner(ruta: &Path, bytes: &[u8]) -> undaload_engines::Result<()> {
    if std::fs::read(ruta).is_ok_and(|hay| hay == bytes) {
        return Ok(());
    }
    guardado::guardar(ruta, bytes)
}

/// La ficha con la que el navegador deja hablar a nuestra extensión, y a ninguna otra, con el recadero.
fn ficha(familia: Familia, recadero: &Path) -> Vec<u8> {
    let (campo, quien) = match familia {
        Familia::Firefox => ("allowed_extensions", EN_FIREFOX),
        _ => ("allowed_origins", EN_CHROMIUM),
    };
    let ficha = json!({
        "name": RECADERO,
        "description": "Undaload",
        "path": recadero,
        "type": "stdio",
        campo: [quien],
    });
    serde_json::to_vec_pretty(&ficha).unwrap_or_default()
}

fn nombre_de(familia: Familia) -> &'static str {
    match familia {
        Familia::Firefox => "firefox",
        _ => "chromium",
    }
}

/// Dónde se deja la extensión de una familia.
fn carpeta(s: &State, familia: Familia) -> Option<PathBuf> {
    s.entorno
        .junto_a_ajustes("navegador")
        .map(|c| c.join(nombre_de(familia)))
}

/// Mira qué navegadores hay y pone al día los que ya estaban conectados: la app puede haber cambiado de sitio o
/// de versión.
pub(super) fn empezar(s: &mut State) {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    let esta = |app: &str| {
        ["/Applications", "/System/Cryptexes/App/System/Applications"]
            .iter()
            .map(PathBuf::from)
            .chain(casa.as_ref().map(|c| c.join("Applications")))
            .any(|d| d.join(app).exists())
    };
    let Some(soporte) = s.entorno.soporte.clone() else {
        return;
    };
    s.fuera.navegadores = CONOCIDOS
        .iter()
        .filter(|c| esta(c.app))
        .map(|cual| Navegador {
            cual,
            conectado: cual.familia != Familia::Safari && cual.ficha(&soporte).exists(),
        })
        .collect();
    let conectados: Vec<_> = s
        .fuera
        .navegadores
        .iter()
        .filter(|n| n.conectado)
        .map(|n| n.cual)
        .collect();
    for cual in conectados {
        let (recadero, soporte, carpeta) = match donde(s, cual) {
            Ok(donde) => donde,
            Err(motivo) => {
                undaload_sistema::diario::anotar("navegadores", motivo);
                continue;
            }
        };
        // Nadie lo ha pedido ahora: si no se puede, queda en el diario.
        s.entorno.en_fila(move || {
            if let Err(e) = escribir(cual, &soporte, &carpeta, &recadero) {
                undaload_sistema::diario::anotar(
                    "navegadores",
                    undaload_engines::fallos::frase(e.as_ref()),
                );
            }
        });
    }
}

/// Deja la extensión y la ficha de un navegador.
/// Deja la extensión y la ficha en su sitio, sin parar la ventana, y sigue con la carpeta.
fn preparar(
    s: &mut State,
    cual: &'static Cual,
    seguir: impl FnOnce(&mut State, PathBuf) + Send + 'static,
) {
    let (recadero, soporte, carpeta) = match donde(s, cual) {
        Ok(donde) => donde,
        Err(motivo) => return s.avisar(Tono::Mal(Sujeto::llamado(cual.nombre)), motivo),
    };
    s.entorno.en_fila_y(
        move || {
            let fin = escribir(cual, &soporte, &carpeta, &recadero);
            fin.map(|()| carpeta)
                .map_err(|e| undaload_engines::fallos::frase(e.as_ref()))
        },
        move |s, fin| match fin {
            Ok(carpeta) => seguir(s, carpeta),
            Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(cual.nombre)), motivo),
        },
    );
}

/// El programa que lleva los recados, y dónde van la ficha y la extensión.
fn donde(s: &State, cual: &Cual) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let recadero = quien::paquete()
        .map(|p| p.join(Pieza::Navegador.lugar()))
        .ok_or(t!("Solo se puede conectar con la app instalada"))?;
    let (Some(soporte), Some(carpeta)) = (&s.entorno.soporte, carpeta(s, cual.familia)) else {
        return Err(t!("Sin tus datos abiertos no se puede conectar").to_owned());
    };
    Ok((recadero, soporte.clone(), carpeta))
}

fn escribir(
    cual: &Cual,
    soporte: &Path,
    carpeta: &Path,
    recadero: &Path,
) -> undaload_engines::Result<()> {
    sacar(cual.familia, carpeta)?;
    poner(&cual.ficha(soporte), &ficha(cual.familia, recadero))
}

/// Conecta un navegador: a partir de ahí sabe hablar con la app. Si se ha podido, hace `luego`.
pub fn conectar(s: &mut State, id: &str, luego: fn(&mut State, &'static str)) {
    let Some(n) = s.fuera.navegadores.iter().find(|n| n.cual.id == id) else {
        return;
    };
    let cual = n.cual;
    preparar(s, cual, move |s, _| {
        if let Some(n) = s
            .fuera
            .navegadores
            .iter_mut()
            .find(|n| n.cual.id == cual.id)
        {
            n.conectado = true;
            luego(s, cual.id);
        }
    });
}

/// Enseña lo que hay que añadir: la carpeta en el Finder o, en Safari, sus Ajustes.
pub fn ensenar(s: &mut State, id: &str) {
    let Some(cual) = CONOCIDOS.iter().find(|c| c.id == id) else {
        return;
    };
    if !crate::sistema::con_ventana() {
        return;
    }
    if cual.familia == Familia::Safari {
        abrir_ajustes_de_safari();
        return;
    }
    // Otra vez, por si se ha borrado.
    preparar(s, cual, |s, carpeta| {
        if rune::reveal_path(&carpeta).ha_fallado("macOS") {
            s.avisar(Tono::Mal(Sujeto::LaApp), t!("No se pudo abrir el Finder"));
        }
    });
}

/// Deja de hablar con él: se quita la ficha, y la extensión si ya no la usa ninguno de su familia.
pub fn desconectar(s: &mut State, id: &str) {
    let Some(i) = s.fuera.navegadores.iter().position(|n| n.cual.id == id) else {
        return;
    };
    let cual = s.fuera.navegadores[i].cual;
    let Some(soporte) = s.entorno.soporte.clone() else {
        return;
    };
    let queda = s
        .fuera
        .navegadores
        .iter()
        .any(|n| n.conectado && n.cual.id != cual.id && n.cual.familia == cual.familia);
    let sobra = carpeta(s, cual.familia).filter(|_| !queda);
    s.entorno.en_fila_y(
        move || {
            match std::fs::remove_file(cual.ficha(&soporte)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(undaload_engines::fallos::frase(&e));
                }
                _ => {}
            }
            if let Some(carpeta) = sobra {
                let _ = std::fs::remove_dir_all(carpeta);
            }
            Ok(())
        },
        move |s, fin| {
            if let Err(motivo) = fin {
                return s.avisar(Tono::Mal(Sujeto::llamado(cual.nombre)), motivo);
            }
            if let Some(n) = s
                .fuera
                .navegadores
                .iter_mut()
                .find(|n| n.cual.id == cual.id)
            {
                n.conectado = false;
            }
            s.avisar_de(
                Tono::Bien,
                t!("Desconectado. Quita también la extensión en el navegador"),
                cual.nombre,
            );
        },
    );
}

#[link(name = "SafariServices", kind = "framework")]
unsafe extern "C" {}

fn abrir_ajustes_de_safari() {
    let id = NSString::from_str(Pieza::Safari.identificador());
    let fin = RcBlock::new(|error: *mut AnyObject| {
        if !error.is_null() {
            undaload_sistema::diario::anotar("safari", "no enseña los ajustes de la extensión");
        }
    });
    // SAFETY: es un método de clase con un texto y un bloque de un argumento, que Safari guarda por su cuenta.
    unsafe {
        let (): () = msg_send![class!(SFSafariApplication), showPreferencesForExtensionWithIdentifier: id.as_ptr(), completionHandler: &*fin];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leida(familia: Familia) -> serde_json::Value {
        serde_json::from_str(manifiesto(familia)).unwrap()
    }

    /// Al instalarla, ni leer páginas, ni cookies, ni historial: lo que se le da es lo que hace. Ver las descargas, y las páginas para
    /// que Undine use el navegador, se pide aparte, al encender cada cosa. Safari no sabe.
    #[test]
    fn la_extension_pide_lo_minimo() {
        for familia in [Familia::Chromium, Familia::Firefox, Familia::Safari] {
            let m = leida(familia);
            let mut pide: Vec<&str> = m["permissions"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|p| p.as_str())
                .collect();
            pide.retain(|p| *p != "sidePanel");
            let con_descargas = familia != Familia::Safari;
            let mut toca = vec!["activeTab", "contextMenus", "nativeMessaging", "scripting"];
            toca.extend(con_descargas.then_some("storage"));
            assert_eq!(pide, toca);
            let aparte = m.get("optional_permissions").cloned();
            assert_eq!(aparte, con_descargas.then(|| json!(["downloads", "tabs"])));
            // Solo webs: ni archivos de este Mac ni las páginas del propio navegador.
            let paginas = m.get("optional_host_permissions").cloned();
            assert_eq!(
                paginas,
                con_descargas.then(|| json!(["http://*/*", "https://*/*"]))
            );
            for no in [
                "host_permissions",
                "content_scripts",
                "externally_connectable",
                // Con ellos una web vería sus archivos, y en Firefox y Safari un identificador que es solo de este Mac.
                "web_accessible_resources",
            ] {
                assert!(m.get(no).is_none(), "{familia:?} {no}");
            }
            assert_eq!(m["version"], env!("CARGO_PKG_VERSION"), "{familia:?}");
        }
        // Undine solo entra si se ha encendido y el permiso sigue dado.
        let undine = include_str!("../../../../macos/navegador/undine.js");
        assert!(undine.contains("undine === true && (await api.permissions.contains(PERMISO)"));
    }

    /// El identificador de Chromium es la huella de su clave pública, escrita de la «a» a la «p».
    #[test]
    fn el_recadero_y_la_app_nombran_a_la_misma_extension() {
        let recadero = include_str!("../../../undaload-navegador/src/main.rs");
        assert!(recadero.contains(EN_CHROMIUM) && recadero.contains(EN_FIREFOX));
        assert_eq!(
            leida(Familia::Firefox)["browser_specific_settings"]["gecko"]["id"],
            EN_FIREFOX
        );
        assert!(include_str!("../../../../macos/navegador/fondo.js").contains(RECADERO));
        let clave = leida(Familia::Chromium)["key"].as_str().unwrap().to_owned();
        let salida = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "printf %s \"$1\" | /usr/bin/base64 -D | /usr/bin/shasum -a 256",
                "sh",
                &clave,
            ])
            .output()
            .unwrap();
        let id: String = String::from_utf8(salida.stdout).unwrap()[..32]
            .chars()
            .map(|c| char::from(b'a' + c.to_digit(16).unwrap() as u8))
            .collect();
        assert_eq!(EN_CHROMIUM, format!("chrome-extension://{id}/"));
    }

    #[test]
    fn conectar_deja_la_extension_entera_y_una_ficha_solo_para_ella() {
        let raiz = std::env::temp_dir().join(format!("undaload-navegador-{}", std::process::id()));
        let recadero = Path::new("/Applications/Undaload.app/Contents/MacOS/undaload-navegador");
        for id in ["brave", "firefox"] {
            let cual = CONOCIDOS.iter().find(|c| c.id == id).unwrap();
            let carpeta = raiz.join("ext").join(nombre_de(cual.familia));
            escribir(cual, &raiz, &carpeta, recadero).unwrap();
            let suya: serde_json::Value =
                serde_json::from_slice(&std::fs::read(cual.ficha(&raiz)).unwrap()).unwrap();
            assert_eq!(suya["path"], recadero.to_str().unwrap());
            let (campo, otro) = match cual.familia {
                Familia::Firefox => ("allowed_extensions", "allowed_origins"),
                _ => ("allowed_origins", "allowed_extensions"),
            };
            assert_eq!(suya[campo].as_array().unwrap().len(), 1);
            assert!(suya.get(otro).is_none());
            // Todo lo que nombra está.
            let m = leida(cual.familia);
            for icono in m["icons"].as_object().unwrap().values() {
                assert!(carpeta.join(icono.as_str().unwrap()).exists());
            }
            let html = std::fs::read_to_string(carpeta.join("panel.html")).unwrap();
            for nombre in ["panel.css", "panel.js"] {
                assert!(html.contains(nombre) && carpeta.join(nombre).exists());
            }
            let opciones = m["options_ui"]["page"].as_str().unwrap();
            assert!(carpeta.join(opciones).exists());
            // Y lo que se piden unos a otros.
            for (nombre, bytes) in ARCHIVOS.iter().filter(|(n, _)| n.ends_with(".js")) {
                let codigo = std::str::from_utf8(bytes).unwrap();
                for pedido in codigo.split("from \"./").skip(1) {
                    let pedido = pedido.split('"').next().unwrap();
                    assert!(carpeta.join(pedido).exists(), "{nombre} pide {pedido}");
                }
            }
        }
        std::fs::remove_dir_all(raiz).unwrap();
    }
}

//! El permiso de macOS para manejar otras apps. Es el mismo de siempre, pero en cada versión se llama de una manera y,
//! desde la 27.3, también se da de otra: la persona añade la app a una lista y dice cuáles puede manejar.
//!
//! El nombre se lee de los textos del propio macOS, en el idioma de la persona: es lo que va a buscar en sus Ajustes.

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::sync::OnceLock;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};

use crate::instalador::{leer, texto_de};

/// De dónde salen los rótulos de «Privacidad y seguridad».
const TEXTOS: &str = "/System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex/Contents/Resources/Localizable.loctable";
/// Cómo se llama en inglés, del más nuevo al más viejo. En la 27.3 «Accessibility» también sale, y ya es otra cosa:
/// solo para lectores de pantalla y ayudas así.
const NUEVO: &[&str] = &["System & App Protection Override"];
const DE_SIEMPRE: &[&str] = &["Device Control and Data Access", "Accessibility"];

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(opciones: CFDictionaryRef) -> u8;
}

unsafe extern "C" {
    fn dlsym(de: *mut c_void, nombre: *const c_char) -> *mut c_void;
}

/// Cómo se da el permiso en este Mac.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permiso {
    /// Cómo lo llama este macOS, en el idioma de la persona. Nada si no se ha podido leer.
    pub nombre: Option<String>,
    /// La persona añade la app y elige cuáles puede manejar. Si no, basta con un interruptor.
    pub por_apps: bool,
}

impl Permiso {
    /// El de este Mac. Se lee una vez.
    pub fn de_este_mac() -> &'static Self {
        static ESTE: OnceLock<Permiso> = OnceLock::new();
        ESTE.get_or_init(|| {
            let por_apps = clave_de_app().is_some();
            let nombres = if por_apps { NUEVO } else { DE_SIEMPRE };
            Self {
                nombre: nombre(
                    Path::new(TEXTOS),
                    nombres,
                    undaload_sistema::idiomas::preferidos(),
                ),
                por_apps,
            }
        })
    }
}

/// ¿Deja macOS manejar la app con ese identificador? Puede cambiar en cualquier momento: no se guarda.
pub fn hay(app: &str) -> bool {
    consultar(Some(app), false)
}

/// ¿Deja manejar alguna?
pub fn hay_alguna() -> bool {
    consultar(None, false)
}

/// Lo mismo que [`hay`] y, si falta, macOS se lo pregunta a la persona.
pub fn pedir(app: &str) -> bool {
    consultar(Some(app), true)
}

fn consultar(app: Option<&str>, preguntar: bool) -> bool {
    let mut opciones = vec![(
        CFString::from_static_string("AXTrustedCheckOptionPrompt"),
        CFBoolean::from(preguntar).into_CFType(),
    )];
    // Sin decir cuál, desde la 27.3 contesta que sí con que se pueda manejar una cualquiera.
    if let (Some(clave), Some(app)) = (clave_de_app(), app) {
        let cuales = CFArray::from_CFTypes(&[CFString::new(app)]);
        opciones.push((clave, cuales.into_CFType()));
    }
    let opciones = CFDictionary::from_CFType_pairs(&opciones);
    // SAFETY: el diccionario vive durante la llamada.
    unsafe { AXIsProcessTrustedWithOptions(opciones.as_concrete_TypeRef()) != 0 }
}

/// La clave con la que se pregunta por una app. Está desde macOS 27.3, así que se busca: enlazada, la app no
/// arrancaría en los de antes.
fn clave_de_app() -> Option<CFString> {
    const NOMBRE: &CStr = c"kAXTrustedCheckOptionTargetBundleIdentifier";
    /// `RTLD_DEFAULT`: en todo lo que ya está cargado.
    const EN_LO_CARGADO: *mut c_void = -2_isize as *mut c_void;
    // SAFETY: el nombre acaba en cero. Lo que hay en esa dirección es una constante de macOS con una cadena suya, que
    // vive lo que el proceso; se retiene al envolverla.
    unsafe {
        let donde = dlsym(EN_LO_CARGADO, NOMBRE.as_ptr()).cast::<CFStringRef>();
        let clave = donde.as_ref().copied().filter(|c| !c.is_null())?;
        Some(CFString::wrap_under_get_rule(clave))
    }
}

/// El primero de esos nombres que esté en los textos, en el primer idioma de la persona que lo tenga.
fn nombre(textos: &Path, en_ingles: &[&str], idiomas: &[String]) -> Option<String> {
    let tabla = leer(&std::fs::read(textos).ok()?)?.downcast::<CFDictionary>()?;
    let ingles = de_idioma(&tabla, "en")?;
    let (claves, valores) = ingles.get_keys_and_values();
    let clave = en_ingles.iter().find_map(|buscado| {
        let i = valores.iter().position(|v| {
            // SAFETY: es un valor de un diccionario vivo; se retiene al envolverlo.
            let v = unsafe { CFType::wrap_under_get_rule(*v) }.downcast::<CFString>();
            v.is_some_and(|v| v.to_string() == **buscado)
        })?;
        // SAFETY: igual que arriba.
        unsafe { CFType::wrap_under_get_rule(claves[i]) }.downcast::<CFString>()
    })?;
    idiomas
        .iter()
        .flat_map(|i| carpetas(i))
        .chain(["en".to_owned()])
        .find_map(|i| texto_de(&de_idioma(&tabla, &i)?, &clave))
}

fn de_idioma(tabla: &CFDictionary, idioma: &str) -> Option<CFDictionary> {
    let valor = *tabla.find(CFString::new(idioma).as_CFTypeRef())?;
    // SAFETY: es un valor de un diccionario vivo; se retiene al envolverlo.
    unsafe { CFType::wrap_under_get_rule(valor) }.downcast::<CFDictionary>()
}

/// Cómo escribe macOS ese idioma en sus textos, de lo más concreto a lo más general.
fn carpetas(idioma: &str) -> Vec<String> {
    let suyo = idioma.replace('-', "_");
    let mut trozos = suyo.split('_');
    let lengua = trozos.next().unwrap_or_default();
    let (letra, region) = match (trozos.next(), trozos.next()) {
        (Some(letra), region) if letra.len() == 4 => (letra, region.unwrap_or_default()),
        (region, _) => ("", region.unwrap_or_default()),
    };
    let general = match (lengua, letra, region) {
        ("zh", "Hant", _) | ("zh", "", "TW" | "HK" | "MO") => "zh_TW",
        ("zh", ..) => "zh_CN",
        ("es", _, "" | "ES") => "es",
        ("es", ..) => "es_419",
        ("pt", _, "" | "BR") => "pt_BR",
        ("pt", ..) => "pt_PT",
        ("nb" | "nn", ..) => "no",
        _ => lengua,
    };
    vec![
        format!("{lengua}_{region}"),
        general.to_owned(),
        lengua.to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DE_PRUEBA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>en</key><dict>
<key>A</key><string>Accessibility</string>
<key>B</key><string>System &amp; App Protection Override</string>
<key>C</key><string>Camera</string>
</dict>
<key>es</key><dict><key>A</key><string>Accesibilidad</string><key>B</key><string>El nuevo</string></dict>
<key>zh_CN</key><dict><key>A</key><string>辅助功能</string></dict>
</dict></plist>"#;

    #[test]
    fn el_nombre_es_el_que_pone_macos_en_el_idioma_de_la_persona() {
        let base = std::env::temp_dir().join(format!("undaload-permiso-{}", std::process::id()));
        std::fs::write(&base, DE_PRUEBA).expect("textos");
        let con = |nombres: &[&str], idiomas: &[&str]| {
            let idiomas: Vec<String> = idiomas.iter().map(|i| (*i).to_owned()).collect();
            nombre(&base, nombres, &idiomas)
        };
        assert_eq!(con(NUEVO, &["es-ES", "en-ES"]).as_deref(), Some("El nuevo"));
        assert_eq!(
            con(DE_SIEMPRE, &["es-ES"]).as_deref(),
            Some("Accesibilidad")
        );
        assert_eq!(
            con(DE_SIEMPRE, &["zh-Hans-ES"]).as_deref(),
            Some("辅助功能")
        );
        assert_eq!(
            con(NUEVO, &["ca-ES", "es-ES"]).as_deref(),
            Some("El nuevo"),
            "el siguiente que hable"
        );
        assert_eq!(
            con(NUEVO, &["xx"]).as_deref(),
            Some("System & App Protection Override")
        );
        assert_eq!(con(&["Otra cosa"], &["es"]), None);
        std::fs::remove_file(&base).expect("limpio");
        assert_eq!(con(NUEVO, &["es"]), None, "sin textos");
    }

    #[test]
    fn cada_idioma_se_busca_como_lo_escribe_macos() {
        for (idioma, general) in [
            ("es-ES", "es"),
            ("es-MX", "es_419"),
            ("zh-Hans-CN", "zh_CN"),
            ("zh-Hant-HK", "zh_TW"),
            ("pt", "pt_BR"),
            ("nb-NO", "no"),
            ("fr-CA", "fr"),
        ] {
            assert_eq!(carpetas(idioma)[1], general, "{idioma}");
        }
        assert_eq!(carpetas("fr-CA")[0], "fr_CA");
        assert_eq!(carpetas("zh-Hant-HK")[0], "zh_HK");
    }

    /// Si Apple le cambia otra vez el nombre, que se note aquí y no en el Mac de la persona.
    #[test]
    fn en_este_mac_se_sabe_como_se_llama() {
        let este = Permiso::de_este_mac();
        assert!(este.nombre.is_some(), "{este:?}");
    }
}

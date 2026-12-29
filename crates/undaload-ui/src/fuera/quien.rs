//! Quién llama al canal. La clave la puede leer cualquier programa de la persona, así que no basta: además, el
//! proceso del otro lado tiene que ser una pieza de este mismo paquete y estar firmado por quien lo firmó.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, class, msg_send};

/// Lo que va dentro del paquete y puede hablar con la app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pieza {
    /// Las acciones de Atajos y Siri.
    Atajos,
    /// El widget y el control.
    Panel,
    /// La extensión de Safari.
    Safari,
    /// El recadero de los demás navegadores.
    Navegador,
}

impl Pieza {
    pub const TODAS: [Self; 4] = [Self::Atajos, Self::Panel, Self::Safari, Self::Navegador];

    /// Dónde está su programa, dentro del paquete.
    pub fn lugar(self) -> &'static str {
        match self {
            Self::Atajos => "Contents/Extensions/Atajos.appex/Contents/MacOS/Atajos",
            Self::Panel => "Contents/PlugIns/Panel.appex/Contents/MacOS/Panel",
            Self::Safari => "Contents/PlugIns/Safari.appex/Contents/MacOS/Safari",
            Self::Navegador => "Contents/MacOS/undaload-navegador",
        }
    }

    /// Con qué identificador va firmada (`scripts/firmar.sh`).
    pub fn identificador(self) -> &'static str {
        match self {
            Self::Atajos => "es.undaload.app.atajos",
            Self::Panel => "es.undaload.app.panel",
            Self::Safari => "es.undaload.app.safari",
            Self::Navegador => "es.undaload.app.navegador",
        }
    }

    /// La que está en `programa`, si es de `paquete`.
    fn de(paquete: &Path, programa: &Path) -> Option<Self> {
        let dentro = programa.strip_prefix(paquete).ok()?;
        Self::TODAS
            .into_iter()
            .find(|p| dentro == Path::new(p.lugar()))
    }
}

/// El paquete de la app en marcha. Fuera de uno, al desarrollar, no hay.
pub fn paquete() -> Option<&'static Path> {
    static PAQUETE: OnceLock<Option<PathBuf>> = OnceLock::new();
    PAQUETE
        .get_or_init(|| {
            let programa = std::env::current_exe().ok()?.canonicalize().ok()?;
            let paquete = programa.ancestors().nth(3)?;
            undaload_sistema::es_app(paquete).then(|| paquete.to_owned())
        })
        .as_deref()
}

/// Qué pieza tiene el puerto `suyo` y habla con el `nuestro`. Bloquea unas decenas de milisegundos.
///
/// # Errors
/// Si no es de este paquete o su firma no es la de la app.
pub fn llama(suyo: u16, nuestro: u16) -> Result<Pieza, &'static str> {
    let paquete = paquete().ok_or(t!("la app no está en su paquete"))?;
    let proceso =
        undaload_sistema::puerto::quien_llama(suyo, nuestro).ok_or(t!("no se sabe quién es"))?;
    let programa = programa_de(proceso).ok_or(t!("no se sabe qué programa es"))?;
    let pieza = Pieza::de(paquete, &programa).ok_or(t!("no es una pieza de la app"))?;
    match clausula() {
        // Sin certificado no hay con qué comparar: queda que está dentro del paquete.
        None => Ok(pieza),
        Some(clausula) => cumple(
            proceso,
            &format!("identifier \"{}\" and {clausula}", pieza.identificador()),
        )
        .then_some(pieza)
        .ok_or(t!("su firma no es la de la app")),
    }
}

pub(crate) fn programa_de(proceso: u32) -> Option<PathBuf> {
    let mut ruta = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: se escribe como mucho lo que mide el búfer.
    let largo = unsafe {
        libc::proc_pidpath(
            i32::try_from(proceso).ok()?,
            ruta.as_mut_ptr().cast(),
            u32::try_from(ruta.len()).ok()?,
        )
    };
    ruta.truncate(usize::try_from(largo).ok().filter(|n| *n > 0)?);
    PathBuf::from(String::from_utf8(ruta).ok()?)
        .canonicalize()
        .ok()
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributePid: *const AnyObject;
    static kSecGuestAttributeAudit: *const AnyObject;
    fn SecCodeCopySelf(opciones: u32, codigo: *mut *mut AnyObject) -> i32;
    fn SecCodeCopyGuestWithAttributes(
        anfitrion: *const AnyObject,
        atributos: *const AnyObject,
        opciones: u32,
        codigo: *mut *mut AnyObject,
    ) -> i32;
    fn SecCodeCopyDesignatedRequirement(
        codigo: *const AnyObject,
        opciones: u32,
        requisito: *mut *mut AnyObject,
    ) -> i32;
    fn SecRequirementCopyString(
        requisito: *const AnyObject,
        opciones: u32,
        texto: *mut *mut AnyObject,
    ) -> i32;
    fn SecRequirementCreateWithString(
        texto: *const AnyObject,
        opciones: u32,
        requisito: *mut *mut AnyObject,
    ) -> i32;
    fn SecCodeCheckValidity(
        codigo: *const AnyObject,
        opciones: u32,
        requisito: *const AnyObject,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cosa: *const AnyObject);
}

/// Un objeto de Core Foundation del que somos dueños.
struct Propio(*mut AnyObject);

impl Propio {
    /// Llama a una función que lo deja escrito y devuelve cero si ha ido bien.
    fn con(pedir: impl FnOnce(*mut *mut AnyObject) -> i32) -> Option<Self> {
        let mut suyo = null_mut();
        let fin = pedir(&raw mut suyo);
        let suyo = (!suyo.is_null()).then_some(Self(suyo));
        suyo.filter(|_| fin == 0)
    }
}

impl Drop for Propio {
    fn drop(&mut self) {
        // SAFETY: lo dio una función «Copy» o «Create», y solo se suelta aquí.
        unsafe { CFRelease(self.0) }
    }
}

/// Quién firma, tal como lo pide el requisito de la propia app: lo que va detrás de su identificador. Sin
/// certificado, nada: el requisito es entonces la huella de esa compilación.
fn clausula() -> Option<&'static str> {
    static CLAUSULA: OnceLock<Option<String>> = OnceLock::new();
    CLAUSULA
        .get_or_init(|| {
            // SAFETY: son funciones de Security con punteros válidos; lo que devuelven lo suelta `Propio`.
            let texto = unsafe {
                let yo = Propio::con(|p| SecCodeCopySelf(0, p))?;
                let pide = Propio::con(|p| SecCodeCopyDesignatedRequirement(yo.0, 0, p))?;
                let texto = Propio::con(|p| SecRequirementCopyString(pide.0, 0, p))?;
                NSString::retain_ptr(texto.0.cast())?.to_string()
            };
            firmante(&texto)
        })
        .as_deref()
}

/// `identifier "…" and (certificate …)`: lo que hay detrás del primer `and`.
fn firmante(requisito: &str) -> Option<String> {
    let (_, detras) = requisito.strip_prefix("identifier ")?.split_once(" and ")?;
    detras
        .contains("certificate ")
        .then(|| format!("({detras})"))
}

/// ¿Es esa app de Apple, sin tocar?
pub(crate) fn es_de_apple(proceso: u32, identificador: &str) -> bool {
    cumple(
        proceso,
        &format!("identifier \"{identificador}\" and anchor apple"),
    )
}

/// Cómo se señala un proceso.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DeQuien<'a> {
    /// Por su número, que al acabar pasa a otro.
    Proceso(u32),
    /// Por la ficha que da macOS de quien hay al otro lado de un enchufe: es suya y de ninguno más.
    Ficha(&'a [u8; 32]),
}

impl DeQuien<'_> {
    /// Su código. Se llama con un `autoreleasepool` puesto.
    fn codigo(self) -> Option<Propio> {
        // SAFETY: son funciones de Security con punteros válidos; lo que se les da vive mientras se usa.
        unsafe {
            let (dato, cual): (*mut AnyObject, _) = match self {
                Self::Proceso(p) => (
                    msg_send![class!(NSNumber), numberWithInt: i32::try_from(p).ok()?],
                    kSecGuestAttributePid,
                ),
                Self::Ficha(f) => (
                    msg_send![class!(NSData), dataWithBytes: f.as_ptr().cast::<c_void>(), length: f.len()],
                    kSecGuestAttributeAudit,
                ),
            };
            let atributos: *mut AnyObject =
                msg_send![class!(NSDictionary), dictionaryWithObject: dato, forKey: cual];
            Propio::con(|p| SecCodeCopyGuestWithAttributes(null(), atributos, 0, p))
        }
    }
}

/// Lo que pide a otro su firma para ser el mismo programa, con quien lo firma dentro. Nada si no lo cumple ni él, que puede llevar escrito
/// el de otro, o si no va firmado.
pub(crate) fn requisito(de: DeQuien<'_>) -> Option<String> {
    rune_objc::autoreleasepool(|| {
        let codigo = de.codigo()?;
        // SAFETY: son funciones de Security con punteros válidos; lo que devuelven lo suelta `Propio`.
        unsafe {
            let pide = Propio::con(|p| SecCodeCopyDesignatedRequirement(codigo.0, 0, p))?;
            if SecCodeCheckValidity(codigo.0, 0, pide.0) != 0 {
                return None;
            }
            let texto = Propio::con(|p| SecRequirementCopyString(pide.0, 0, p))?;
            Some(NSString::retain_ptr(texto.0.cast())?.to_string())
        }
    })
}

/// ¿Está ese proceso firmado así, y sin tocar?
fn cumple(proceso: u32, requisito: &str) -> bool {
    let comprobar = || {
        let codigo = DeQuien::Proceso(proceso).codigo()?;
        // SAFETY: son funciones de Security con punteros válidos; los textos viven mientras se usan, y lo que devuelven lo suelta
        // `Propio`.
        unsafe {
            let texto = NSString::from_str(requisito);
            let pide =
                Propio::con(|p| SecRequirementCreateWithString(texto.as_ptr().cast(), 0, p))?;
            Some(SecCodeCheckValidity(codigo.0, 0, pide.0) == 0)
        }
    };
    rune_objc::autoreleasepool(comprobar).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_vale_lo_que_esta_en_su_sitio_dentro_del_paquete() {
        let app = Path::new("/Applications/Undaload.app");
        for p in Pieza::TODAS {
            assert_eq!(Pieza::de(app, &app.join(p.lugar())), Some(p));
        }
        for otro in [
            "/Applications/Undaload.app/Contents/MacOS/undaload",
            "/Applications/Otra.app/Contents/PlugIns/Panel.appex/Contents/MacOS/Panel",
            "/tmp/Contents/MacOS/undaload-navegador",
        ] {
            assert_eq!(Pieza::de(app, Path::new(otro)), None, "{otro}");
        }
    }

    #[test]
    fn de_la_firma_vale_quien_firma_y_no_la_huella_de_una_compilacion() {
        assert_eq!(
            firmante("identifier \"es.undaload.app\" and (certificate leaf = H\"aa\" or certificate leaf = H\"bb\")")
                .as_deref(),
            Some("((certificate leaf = H\"aa\" or certificate leaf = H\"bb\"))")
        );
        assert!(
            firmante(
                "identifier \"x\" and anchor apple generic and certificate leaf[subject.OU] = AB"
            )
            .is_some()
        );
        assert_eq!(firmante("cdhash H\"aa\""), None);
        assert_eq!(firmante("identifier \"x\" and cdhash H\"aa\""), None);
    }

    #[test]
    fn la_firma_de_un_proceso_se_comprueba_de_verdad() {
        let mut otro = std::process::Command::new("/bin/sleep")
            .arg("20")
            .spawn()
            .expect("arranca");
        let suyo = "identifier \"com.apple.sleep\" and anchor apple";
        assert!(cumple(otro.id(), suyo));
        assert!(!cumple(
            otro.id(),
            "identifier \"es.undaload.app.panel\" and anchor apple"
        ));
        assert!(!cumple(std::process::id(), suyo));
        // Lo que se acaba de compilar no tiene quien lo firme.
        assert_eq!(clausula(), None);
        assert_eq!(
            programa_de(otro.id()).as_deref(),
            Some(Path::new("/bin/sleep"))
        );
        otro.kill().expect("se cierra");
        otro.wait().expect("acaba");
    }

    /// Los identificadores y los sitios están también en los guiones que hacen y firman las piezas.
    #[test]
    fn cada_pieza_se_llama_igual_aqui_y_en_su_paquete() {
        for (pieza, ficha) in [
            (
                Pieza::Atajos,
                include_str!("../../../../macos/atajos/Info.plist"),
            ),
            (
                Pieza::Panel,
                include_str!("../../../../macos/panel/Info.plist"),
            ),
            (
                Pieza::Safari,
                include_str!("../../../../macos/safari/Info.plist"),
            ),
        ] {
            assert!(ficha.contains(&format!("<string>{}</string>", pieza.identificador())));
        }
        let guion = include_str!("../../../../scripts/piezas.sh");
        for (nombre, carpeta) in [
            ("Atajos", "Extensions"),
            ("Panel", "PlugIns"),
            ("Safari", "PlugIns"),
        ] {
            assert!(
                guion.contains(&format!("paquete {nombre} {carpeta} ")),
                "{nombre}"
            );
        }
    }
}

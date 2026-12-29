//! Lo que se le dice a la persona cuando algo falla. Los errores de las bibliotecas y del sistema
//! llegan en inglés y con detalles: aquí se cambian por una frase según su clase y el detalle va al
//! diario. Las frases escritas en la app pasan tal cual.

use std::any::Any;
use std::borrow::Cow;
use std::error::Error;
use std::fmt::Display;
use std::io::ErrorKind;

use undaload_sistema::diario::{self, del_disco};

/// La frase para un error que sube de un motor.
#[must_use]
pub fn frase(error: &(dyn Error + Send + Sync + 'static)) -> String {
    let dicho = if let Some(e) = error.downcast_ref::<std::io::Error>() {
        match propio(e) {
            Some(frase) => return frase,
            None => del_disco(e.kind()),
        }
    } else if let Some(e) = error.downcast_ref::<reqwest::Error>() {
        if es_de_la_fecha(e) {
            FECHA
        } else if es_del_certificado(e) {
            EN_MEDIO
        } else if e.is_timeout() {
            "El servidor tarda demasiado en contestar"
        } else if e.is_connect() {
            "No se pudo conectar con el servidor"
        } else {
            "La conexión con el servidor ha fallado"
        }
    } else if error.downcast_ref::<rusqlite::Error>().is_some() {
        "No se pudo leer o guardar la lista de descargas"
    } else if error.downcast_ref::<serde_json::Error>().is_some() {
        "Los datos recibidos no se entienden"
    } else if error
        .downcast_ref::<reqwest::header::InvalidHeaderValue>()
        .is_some()
    {
        "La dirección no es válida"
    } else if error.downcast_ref::<tokio::task::JoinError>().is_some() {
        "La tarea se ha interrumpido"
    } else {
        return error.to_string();
    };
    diario::anotar("motor", error);
    dicho.to_owned()
}

/// Con el reloj mal, ningún certificado vale y todo parece caído. También pasa si el del servidor ha caducado de verdad.
pub const FECHA: &str = "El certificado del servidor no vale para la fecha que tiene este Mac. Si está mal, corrígela en \
     Ajustes del Sistema › General › Fecha y hora";

/// Quien contesta no puede demostrar quién es. En una empresa o un centro, la red abre lo cifrado y lo vuelve a cerrar con un
/// certificado suyo: si está en el Llavero de este Mac, macOS lo da por bueno y esto no pasa.
pub const EN_MEDIO: &str = "No se puede comprobar que sea su servidor. Suele ser la red de una empresa o un centro, que se \
     pone en medio: prueba con otra, o pide que añadan su certificado a este Mac";

/// ¿Es porque el certificado no vale para la fecha de este Mac?
#[must_use]
pub fn es_de_la_fecha(error: &(dyn Error + 'static)) -> bool {
    // macOS lo dice con sus palabras, y detrás su número: los dos son de `SecBase.h`.
    dice(
        error,
        &[
            "certificate expired",
            "certificate not valid yet",
            ": -67818",
            ": -67819",
        ],
    )
}

/// ¿Es porque quien contesta no puede demostrar que es quien dice?
#[must_use]
pub fn es_del_certificado(error: &(dyn Error + 'static)) -> bool {
    dice(error, &["invalid peer certificate"])
}

fn dice(error: &(dyn Error + 'static), algo: &[&str]) -> bool {
    std::iter::successors(Some(error), |&e| e.source()).any(|e| {
        let motivo = e.to_string();
        algo.iter().any(|f| motivo.contains(f))
    })
}

/// Un `io::Error` con texto propio es una frase escrita en la app.
fn propio(error: &std::io::Error) -> Option<String> {
    match (error.kind(), error.get_ref()) {
        (ErrorKind::Other, Some(dicho)) => Some(dicho.to_string()),
        _ => None,
    }
}

/// Lo que pasó, en pocas palabras y en minúscula, para acabar una frase de la app: «No se pudo abrir
/// el archivo: sin permiso…». Vale para cualquier error; lo que no se reconoce queda en el diario.
#[must_use]
pub fn causa<E: Display + 'static>(error: &E) -> String {
    let cualquiera = error as &dyn Any;
    let dicho = if let Some(e) = cualquiera.downcast_ref::<Box<dyn Error + Send + Sync>>() {
        frase(e.as_ref())
    } else {
        diario::anotar("motor", error);
        if let Some(e) = cualquiera.downcast_ref::<std::io::Error>() {
            propio(e).unwrap_or_else(|| del_disco(e.kind()).to_owned())
        } else if let Some(e) = cualquiera.downcast_ref::<reqwest::Error>() {
            if es_de_la_fecha(e) {
                FECHA.to_owned()
            } else if es_del_certificado(e) {
                EN_MEDIO.to_owned()
            } else {
                "no se pudo conectar".to_owned()
            }
        } else {
            "algo ha fallado dentro de Undaload. Vuelve a intentarlo".to_owned()
        }
    };
    let mut letras = dicho.chars();
    letras
        .next()
        .map(|primera| primera.to_lowercase().chain(letras).collect())
        .unwrap_or_default()
}

/// Qué sirve cuando no ha salido algo que se hacía con un archivo ya descargado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sirve {
    /// Repetirlo: lo que ha fallado puede cambiar.
    OtraVez,
    /// Otra copia: con esta volverá a fallar siempre.
    OtraCopia,
    /// Que siga la persona en el Finder: aquí no se puede.
    AMano,
    /// La contraseña que falta.
    SuClave,
}

const SU_CLAVE: [&str; 1] = ["contraseña"];
const A_MANO: [&str; 8] = [
    "ábrelo tú desde el Finder",
    "ábrela tú desde el Finder",
    "lo tienes que abrir tú",
    "que se sepa abrir",
    "ningún vídeo que convertir",
    "demasiados de una vez",
    "nada que ordenar",
    "ese nombre",
];
const OTRA_COPIA: [&str; 12] = [
    "no corresponde a su contenido",
    "no son de fiar",
    "no es de fiar",
    "no trae una app de Mac completa",
    "La app no tiene nombre",
    "trae archivos especiales",
    "no lo da por limpio",
    "dañado",
    "comprimido está vacío",
    "no reconoce ese vídeo",
    "no ha podido con ese vídeo",
    "hay vídeo",
];

/// Una frase para la persona y lo que sirve en ese caso, juntos: así cambiar cómo se dice no cambia lo que se ofrece.
#[derive(Debug)]
struct ConArreglo {
    dicho: Cow<'static, str>,
    sirve: Sirve,
}

impl Display for ConArreglo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.dicho)
    }
}

impl Error for ConArreglo {}

/// Un fallo del que se sabe qué sirve. `Err(fallos::con_arreglo(Sirve::OtraCopia, "el archivo comprimido está vacío"))`.
pub fn con_arreglo(
    sirve: Sirve,
    dicho: impl Into<Cow<'static, str>>,
) -> Box<dyn Error + Send + Sync> {
    Box::new(ConArreglo {
        dicho: dicho.into(),
        sirve,
    })
}

/// Un fallo ya en frase, para guardarlo o mandarlo a la interfaz sin perder lo que sirve.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Motivo {
    /// Lo que lee la persona.
    pub dicho: String,
    /// Lo que sirve, si lo dijo quien falló.
    pub sirve: Option<Sirve>,
}

impl Motivo {
    /// Uno del que se sabe qué sirve.
    #[must_use]
    pub fn con(sirve: Sirve, dicho: impl Into<String>) -> Self {
        Self {
            dicho: dicho.into(),
            sirve: Some(sirve),
        }
    }
}

impl From<Box<dyn Error + Send + Sync>> for Motivo {
    fn from(error: Box<dyn Error + Send + Sync>) -> Self {
        let sirve = error.downcast_ref::<ConArreglo>().map(|e| e.sirve);
        Self {
            dicho: en_frase(error),
            sirve,
        }
    }
}

impl From<String> for Motivo {
    fn from(dicho: String) -> Self {
        Self { dicho, sirve: None }
    }
}

impl From<&str> for Motivo {
    fn from(dicho: &str) -> Self {
        dicho.to_owned().into()
    }
}

impl std::ops::Deref for Motivo {
    type Target = str;

    fn deref(&self) -> &str {
        &self.dicho
    }
}

impl Display for Motivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.dicho)
    }
}

/// Lo que sirve con ese motivo, por su frase: para lo que quedó apuntado y para lo que llega como texto. El mismo archivo da siempre lo mismo: repetirlo solo sirve si lo que ha fallado es otra
/// cosa.
#[must_use]
pub fn que_sirve(motivo: &str) -> Sirve {
    let dice = |frases: &[&str]| frases.iter().any(|f| motivo.contains(f));
    if dice(&SU_CLAVE) {
        Sirve::SuClave
    } else if dice(&A_MANO) {
        Sirve::AMano
    } else if dice(&OTRA_COPIA) {
        Sirve::OtraCopia
    } else {
        Sirve::OtraVez
    }
}

/// ¿Está parada porque su disco no admite un archivo tan grande? Repetirla ahí daría siempre lo mismo.
#[must_use]
pub fn pide_otro_disco(motivo: &str) -> bool {
    motivo.contains("no admite archivos de más de 4 GB")
}

/// Un motivo que dejó escrito una versión anterior: si lleva dentro el mensaje de una biblioteca, no
/// se enseña.
#[must_use]
pub(crate) fn guardado(motivo: &str) -> String {
    const DE_LA_RED: [&str; 3] = [
        "error sending request",
        "error decoding response",
        "request or response body",
    ];
    let dicho = if motivo.contains("(os error 27)") {
        diario::NO_LO_ADMITE
    } else if DE_LA_RED.iter().any(|m| motivo.contains(m)) {
        "Se cortó la conexión. Pulsa Reintentar"
    } else if motivo.contains("(os error ") {
        "Falló el disco o la conexión. Pulsa Reintentar"
    } else {
        return motivo.to_owned();
    };
    diario::anotar("motor", motivo);
    dicho.to_owned()
}

/// Como [`frase`], para encadenar en un `map_err`.
#[must_use]
pub fn en_frase(error: Box<dyn Error + Send + Sync>) -> String {
    frase(error.as_ref())
}

/// Deja `frase` como error y el detalle en el diario: para lo que viene de fuera y ya no se puede
/// reconocer por su tipo.
pub fn ajeno(frase: &str, detalle: impl Display) -> Box<dyn Error + Send + Sync> {
    diario::anotar("motor", &detalle);
    frase.into()
}

/// Lo que se dice cuando el programa que saca algo de `paquete` falla. Si es que no cabe, eso: `frase` haría pensar que ha
/// llegado mal. No todos lo cuentan: con el disco lleno, `pkgutil` dice que el archivo está mal hecho. Así que cuenta también
/// que no haya sitio para lo que suele llevar dentro.
pub(crate) fn al_sacar(
    frase: &str,
    dicho: &[u8],
    paquete: &std::path::Path,
) -> Box<dyn Error + Send + Sync> {
    const CRECE: u64 = 4;
    let dicho = String::from_utf8_lossy(dicho);
    let hace_falta = paquete.metadata().map_or(0, |m| m.len() * CRECE);
    let lleno = ["space left", "enough space", "disk full"]
        .iter()
        .any(|s| dicho.to_ascii_lowercase().contains(s))
        || crate::salud::espacio_libre_bytes(paquete).is_some_and(|libre| libre < hace_falta);
    let frase = if lleno {
        del_disco(ErrorKind::StorageFull)
    } else {
        frase
    };
    ajeno(frase, dicho.trim())
}

/// `if tx.open_path(&carpeta).ha_fallado("macOS") { s.avisar(…) }`
pub trait HaFallado {
    /// ¿Ha salido mal? Deja el porqué en el diario, que es donde se busca cuando la persona lo cuenta.
    fn ha_fallado(self, parte: &str) -> bool;
}

impl<T, E: Display> HaFallado for Result<T, E> {
    fn ha_fallado(self, parte: &str) -> bool {
        self.inspect_err(|e| diario::anotar(parte, e)).is_err()
    }
}

/// `leer(&ruta).diciendo("copia", "Ese archivo está dañado")?`
pub trait Diciendo<T> {
    /// Cambia el error por una frase para la persona. El porqué queda en el diario.
    ///
    /// # Errors
    /// La frase, si había fallado.
    fn diciendo(self, parte: &str, frase: &str) -> Result<T, String>;
}

impl<T, E: Display> Diciendo<T> for Result<T, E> {
    fn diciendo(self, parte: &str, frase: &str) -> Result<T, String> {
        self.map_err(|e| {
            diario::anotar(parte, e);
            frase.to_owned()
        })
    }
}

/// `resultado.o_falla("No se pudo pausar el torrent")?`
pub trait OFalla<T> {
    /// Cambia el error ajeno por `frase`.
    fn o_falla(self, frase: &str) -> crate::Result<T>;
}

impl<T, E: Display> OFalla<T> for Result<T, E> {
    fn o_falla(self, frase: &str) -> crate::Result<T> {
        self.map_err(|e| ajeno(frase, format_args!("{e:#}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_no_cabe_no_se_dice_que_no_se_pudo_descomprimir() {
        let sin_paquete = std::path::Path::new("/no/existe/mpv.zip");
        let dice = |motivo: &str| {
            al_sacar(
                "No se pudo descomprimir mpv",
                motivo.as_bytes(),
                sin_paquete,
            )
            .to_string()
        };
        // `ditto` y `tar`, con el disco lleno.
        for motivo in [
            "ditto: /x/mpv: No space left on device",
            "tar: 7zz: Write failed: Not enough space",
        ] {
            assert_eq!(dice(motivo), "No queda espacio en el disco", "{motivo}");
        }
        assert_eq!(
            dice("ditto: Couldn't read PKZip signature"),
            "No se pudo descomprimir mpv"
        );
    }

    /// Cambiar la frase no puede cambiar lo que se ofrece.
    #[test]
    fn lo_que_sirve_lo_dice_quien_falla_y_no_su_frase() {
        for cual in [
            Sirve::OtraVez,
            Sirve::OtraCopia,
            Sirve::AMano,
            Sirve::SuClave,
        ] {
            // Por la frase sería otra cosa.
            let e = con_arreglo(cual, "está dañado, y se dice de cualquier manera");
            let motivo = Motivo::from(e);
            assert_eq!(motivo.sirve, Some(cual));
            assert_eq!(motivo.dicho, "está dañado, y se dice de cualquier manera");
        }
        // Lo que aún no lo dice se entiende como hasta ahora.
        let suelto = Motivo::from(Box::<dyn Error + Send + Sync>::from("está vacío"));
        assert_eq!(suelto.sirve, None);
        assert_eq!(
            que_sirve("el archivo comprimido está vacío"),
            Sirve::OtraCopia
        );
        assert_eq!(causa(&con_arreglo(Sirve::AMano, "Ábrelo tú")), "ábrelo tú");
        // Y al pasar a la interfaz no se pierde.
        let motivo = Motivo::from(con_arreglo(Sirve::SuClave, "Hace falta la suya"));
        assert_eq!(motivo, Motivo::con(Sirve::SuClave, "Hace falta la suya"));
        assert_eq!(Motivo::from("Se cortó").sirve, None);
    }

    /// Lo que se ofrece tras un fallo sale de su frase. Si alguien la cambia donde se dice y no aquí, se queda sin su botón
    /// y nadie se entera.
    #[test]
    fn cada_frase_con_la_que_se_reconoce_un_fallo_la_sigue_diciendo_alguien() {
        use std::path::{Path, PathBuf};
        fn fuentes(carpeta: &Path, todas: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(carpeta).expect("se lee").flatten() {
                let ruta = e.path();
                let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
                // Lo que dicen las pruebas no lo lee nadie.
                let de_prueba = ["pruebas", "tests", "escenas", "fallos.rs"]
                    .iter()
                    .any(|p| nombre.starts_with(p));
                if de_prueba {
                    continue;
                }
                if ruta.is_dir() {
                    fuentes(&ruta, todas);
                } else if ruta.extension().is_some_and(|e| e == "rs") {
                    todas.push(ruta);
                }
            }
        }
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut todas = Vec::new();
        for suyo in ["undaload-engines", "undaload-ui", "undaload-taller"] {
            fuentes(&crates.join(suyo).join("src"), &mut todas);
        }
        let dicen: Vec<String> = todas
            .iter()
            .map(|r| std::fs::read_to_string(r).expect("se lee"))
            .map(|t| match t.find("#[cfg(test)]\nmod ") {
                Some(pruebas) => t[..pruebas].to_owned(),
                None => t,
            })
            .collect();
        for frase in SU_CLAVE.iter().chain(&A_MANO).chain(&OTRA_COPIA) {
            assert!(
                dicen.iter().any(|t| t.contains(frase)),
                "ya no lo dice nadie: «{frase}»"
            );
        }
    }

    fn dicho<E: Error + Send + Sync + 'static>(e: E) -> String {
        frase(&e)
    }

    /// Palabras que solo salen de un mensaje sin traducir.
    fn suena_ajeno(texto: &str) -> bool {
        let t = texto.to_lowercase();
        [
            "os error",
            "error(",
            "::",
            "failed",
            "not ",
            "denied",
            "refused",
            "invalid",
            "timed out",
        ]
        .iter()
        .any(|m| t.contains(m))
    }

    #[test]
    fn con_el_reloj_mal_se_dice_que_es_la_fecha() {
        use std::io::Error as Io;
        let de = |dentro: &str| Io::other(Io::other(dentro.to_owned()));
        for dentro in [
            "invalid peer certificate: certificate expired: verification time 1 (UNIX)",
            "invalid peer certificate: certificate not valid yet: verification time 1 (UNIX)",
            // Así lo dice macOS, con el reloj adelantado y con el reloj atrasado.
            "invalid peer certificate: “uno.example” certificate is expired: -67818",
        ] {
            assert!(es_de_la_fecha(&de(dentro)), "{dentro}");
        }
        for otro in [
            "invalid peer certificate: UnknownIssuer",
            "connection refused",
        ] {
            assert!(!es_de_la_fecha(&de(otro)), "{otro}");
        }
    }

    #[test]
    fn ningun_error_del_sistema_llega_en_ingles() {
        use std::io::ErrorKind as K;
        for clase in [
            K::NotFound,
            K::PermissionDenied,
            K::AlreadyExists,
            K::StorageFull,
            K::ReadOnlyFilesystem,
            K::TimedOut,
            K::ConnectionRefused,
            K::ConnectionReset,
            K::BrokenPipe,
            K::UnexpectedEof,
            K::HostUnreachable,
            K::NetworkDown,
            K::AddrInUse,
            K::InvalidData,
            K::InvalidInput,
            K::Unsupported,
            K::Interrupted,
            K::WouldBlock,
            K::OutOfMemory,
            K::Other,
        ] {
            let texto = dicho(std::io::Error::from(clase));
            assert!(!suena_ajeno(&texto), "{clase:?}: {texto}");
        }
        let disco = std::fs::read("/no/existe/nunca").expect_err("no existe");
        assert_eq!(dicho(disco), "No se encuentra el archivo o la carpeta");
    }

    #[test]
    fn los_errores_de_las_bibliotecas_tampoco() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let red = rt
            .block_on(reqwest::get("http://127.0.0.1:1/"))
            .expect_err("nadie escucha");
        assert_eq!(dicho(red), "No se pudo conectar con el servidor");
        let base = rusqlite::Connection::open("/no/existe/base.db").expect_err("sin carpeta");
        assert!(!suena_ajeno(&dicho(base)));
        let json = serde_json::from_str::<u8>("<html>").expect_err("no es JSON");
        assert_eq!(dicho(json), "Los datos recibidos no se entienden");
        let ajeno: crate::Result<()> = Err::<(), _>("peer connection refused: os error 61")
            .o_falla("No se pudo pausar el torrent");
        assert_eq!(
            en_frase(ajeno.expect_err("falla")),
            "No se pudo pausar el torrent"
        );
    }

    #[test]
    fn lo_guardado_con_un_mensaje_ajeno_no_vuelve_a_salir() {
        let viejo = "error escribiendo: No space left on device (os error 28)";
        assert_eq!(
            guardado(viejo),
            "Falló el disco o la conexión. Pulsa Reintentar"
        );
        let de_red = "error sending request for url: tcp connect error (os error 61)";
        assert_eq!(guardado(de_red), "Se cortó la conexión. Pulsa Reintentar");
        assert_eq!(guardado("El disco está lleno"), "El disco está lleno");
        let en_fat = guardado("error writing piece: File too large (os error 27)");
        let error = std::io::Error::from_raw_os_error(27);
        assert!(pide_otro_disco(&en_fat) && pide_otro_disco(&causa(&error)));
    }

    #[test]
    fn traducido_se_clasifica_igual_que_sin_traducir() {
        use crate::salud::CausaFallo;
        use std::io::ErrorKind as K;
        for clase in [
            K::StorageFull,
            K::ReadOnlyFilesystem,
            K::PermissionDenied,
            K::NotFound,
            K::TimedOut,
            K::ConnectionReset,
            K::ConnectionRefused,
            K::BrokenPipe,
            K::NetworkDown,
            K::HostUnreachable,
        ] {
            let error = std::io::Error::from(clase);
            assert_eq!(
                CausaFallo::clasificar_texto(&causa(&error), None),
                CausaFallo::clasificar_io(&error, None),
                "{clase:?}: {}",
                causa(&error)
            );
        }
    }

    #[test]
    fn las_frases_de_la_app_pasan_tal_cual() {
        let propia: Box<dyn Error + Send + Sync> = "Ese torrent ya no está".into();
        assert_eq!(en_frase(propia), "Ese torrent ya no está");
        assert_eq!(
            dicho(std::io::Error::other("ya no es la misma app")),
            "ya no es la misma app"
        );
        assert_eq!(
            causa(&std::io::Error::other("ya no es la misma app")),
            "ya no es la misma app"
        );
    }
}

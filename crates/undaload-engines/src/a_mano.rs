//! Los archivos de la persona que no son de Undaload: ver una carpeta, crear otra, mover, copiar, cambiar un nombre y tirar a la
//! Papelera. Nunca pisa nada ni borra para siempre, y de cada cosa queda dónde estaba, para devolverla.

use std::collections::{HashMap, HashSet};
use std::os::macos::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use crate::Result;

/// Cosas de una vez.
pub const DE_UNA_VEZ: usize = 500;

/// Algo que hay en una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cosa {
    /// Su nombre, tal como está en el disco.
    pub nombre: String,
    /// Es una carpeta. Un paquete, como una app, no lo es.
    pub carpeta: bool,
    /// Lo que ocupa, si es un archivo.
    pub bytes: Option<u64>,
    /// Cuándo se cambió, en segundos desde 1970.
    pub cambiado: Option<i64>,
}

/// Dónde estaba algo y dónde está.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Es nuevo: una carpeta o una copia.
    Nuevo(PathBuf),
    /// Estaba en un sitio y está en otro.
    Llevado { de: PathBuf, a: PathBuf },
}

/// La ruta que se ha escrito, si es de la persona: su carpeta, la compartida o un disco. Ni el sistema, ni lo que guardan las
/// apps, ni lo escondido. Los enlaces se siguen hasta su carpeta de verdad.
///
/// # Errors
/// Si no está, o no es un sitio en el que se pueda tocar.
pub fn suya(escrita: &str) -> Result<PathBuf> {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    suya_en(escrita, casa.as_deref())
}

fn suya_en(escrita: &str, casa: Option<&Path>) -> Result<PathBuf> {
    let escrita = escrita.trim();
    let ruta = match (escrita, casa) {
        ("~", Some(casa)) => casa.to_owned(),
        (r, Some(casa)) if r.starts_with("~/") => casa.join(&r[2..]),
        (r, _) if r.starts_with('/') => PathBuf::from(r),
        _ => return Err("la ruta tiene que empezar por ~/ o por /".into()),
    };
    // La última parte puede ser un enlace, y entonces lo que se toca es él.
    let ruta = match (ruta.parent(), ruta.file_name()) {
        (Some(carpeta), Some(nombre)) => carpeta
            .canonicalize()
            .map_err(|_| "esa carpeta no existe")?
            .join(nombre),
        _ => return Err("ese sitio no se puede tocar".into()),
    };
    let casa = casa.and_then(|c| c.canonicalize().ok());
    let nube = casa
        .as_ref()
        .map(|c| c.join("Library/Mobile Documents/com~apple~CloudDocs"));
    // Lo que está en iCloud Drive es suyo aunque macOS lo guarde entre lo de las apps.
    let (base, resto) = [nube, casa, Some(PathBuf::from("/Users/Shared"))]
        .into_iter()
        .flatten()
        .find_map(|base| {
            let resto = ruta.strip_prefix(&base).ok()?.to_owned();
            Some((base, resto))
        })
        .or_else(|| {
            // Un disco enchufado: «/Volumes/Grande/…». El de arranque sale ahí como un enlace, y ya se ha seguido.
            let resto = ruta.strip_prefix("/Volumes").ok()?;
            let disco = resto.components().next()?;
            let base = Path::new("/Volumes").join(disco);
            let resto = resto.strip_prefix(disco).ok()?.to_owned();
            Some((base, resto))
        })
        .ok_or("ese sitio no es de la persona: es del sistema o de otra app")?;
    let nombres = || resto.components().map(|c| c.as_os_str().to_string_lossy());
    let de_apps =
        !base.ends_with("com~apple~CloudDocs") && nombres().next().is_some_and(|n| n == "Library");
    if de_apps || nombres().any(|n| n.starts_with('.')) {
        return Err("ese sitio no es de la persona: es del sistema o de otra app".into());
    }
    // Lo de dentro de una app o de una fototeca lo lleva ella.
    let dentro_de_un_paquete = ruta
        .ancestors()
        .skip(1)
        .take_while(|a| *a != base)
        .any(crate::biblioteca::es_paquete);
    if dentro_de_un_paquete {
        return Err("eso está dentro de una app o de un paquete, y no se toca".into());
    }
    Ok(ruta)
}

/// Lo mismo, y además que sea algo que se pueda mover o tirar: ni la carpeta personal, ni un disco, ni las que macOS pone.
fn que_se_mueve(ruta: &Path) -> Result<()> {
    const DE_MACOS: &[&str] = &[
        "Desktop",
        "Documents",
        "Downloads",
        "Movies",
        "Music",
        "Pictures",
        "Public",
        "Applications",
        "Library",
    ];
    ruta.symlink_metadata().map_err(|_| "no está")?;
    let casa = std::env::var_os("HOME").and_then(|c| PathBuf::from(c).canonicalize().ok());
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let de_casa = casa.as_deref();
    let fija = Some(ruta) == de_casa
        || ruta.parent() == de_casa && DE_MACOS.contains(&nombre.as_ref())
        || ruta.parent() == Some(Path::new("/Volumes"))
        || ruta == Path::new("/Users/Shared");
    if fija {
        return Err("esa carpeta es fija y no se mueve".into());
    }
    Ok(())
}

/// Una carpeta de las que la persona tiene a primera vista: en la suya, en la de iCloud o en la raíz de un disco. Dentro puede
/// estar todo lo que ha hecho en un año, así que entera no se tira nunca por aquí.
fn es_de_las_grandes(ruta: &Path) -> bool {
    let casa = std::env::var_os("HOME").and_then(|c| PathBuf::from(c).canonicalize().ok());
    let nube = casa
        .as_ref()
        .map(|c| c.join("Library/Mobile Documents/com~apple~CloudDocs"));
    es_grande_en(ruta, &[casa, nube])
}

fn es_grande_en(ruta: &Path, casas: &[Option<PathBuf>]) -> bool {
    let arriba = ruta.parent();
    let es_carpeta =
        ruta.symlink_metadata().is_ok_and(|m| m.is_dir()) && !crate::biblioteca::es_paquete(ruta);
    es_carpeta
        && (casas.iter().flatten().any(|c| arriba == Some(c.as_path()))
            || arriba.and_then(Path::parent) == Some(Path::new("/Volumes")))
}

/// Cuántas cosas hay dentro de una carpeta y lo que ocupan, para decirlo antes de tirarla. Con tope: si pasa de ahí, dice que son
/// más.
#[must_use]
pub fn dentro(carpeta: &Path) -> Dentro {
    const TOPE: usize = 20_000;
    let mut d = Dentro::default();
    let mut pendientes = vec![carpeta.to_owned()];
    while let Some(una) = pendientes.pop() {
        for entrada in std::fs::read_dir(una).into_iter().flatten().flatten() {
            if d.cosas >= TOPE {
                d.hay_mas = true;
                return d;
            }
            let Ok(datos) = entrada.metadata() else {
                continue;
            };
            if datos.is_dir() {
                pendientes.push(entrada.path());
            } else {
                d.cosas += 1;
                d.bytes += datos.len();
            }
        }
    }
    d
}

/// Lo que lleva una carpeta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dentro {
    /// Archivos, sin contar las carpetas.
    pub cosas: usize,
    /// Lo que ocupan.
    pub bytes: u64,
    /// Hay más de los que se han contado.
    pub hay_mas: bool,
}

/// Lo que hay en una carpeta, por nombre y con las carpetas delante. Lo escondido no sale.
///
/// # Errors
/// Si no es una carpeta o no se puede leer.
pub fn ver(carpeta: &Path) -> Result<Vec<Cosa>> {
    let mut hay = Vec::new();
    for entrada in std::fs::read_dir(carpeta).map_err(|e| crate::fallos::causa(&e))? {
        let entrada = entrada?;
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        // «Icon\r» es el icono que alguien le puso a la carpeta.
        if nombre.starts_with('.') || nombre == "Icon\r" {
            continue;
        }
        let Ok(datos) = entrada.metadata() else {
            continue;
        };
        let es_carpeta = datos.is_dir() && !crate::biblioteca::es_paquete(&entrada.path());
        hay.push(Cosa {
            nombre,
            carpeta: es_carpeta,
            bytes: datos.is_file().then(|| datos.len()),
            cambiado: datos
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|t| i64::try_from(t.as_secs()).ok()),
        });
    }
    hay.sort_by_cached_key(|c| (!c.carpeta, c.nombre.to_lowercase()));
    Ok(hay)
}

/// Los archivos de una carpeta que llevan dentro lo mismo que otro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repetidos {
    /// Cada grupo: lo que mide cada uno, y sus nombres.
    pub grupos: Vec<(u64, Vec<String>)>,
    /// Los que miden lo mismo que otro y están solo en iCloud: para compararlos habría que descargarlos.
    pub en_la_nube: Vec<String>,
    /// Los que no se han podido leer.
    pub sin_leer: Vec<String>,
    /// Carpetas que hay dentro. No se miran.
    pub carpetas: usize,
}

/// Compara los archivos de una carpeta por lo que llevan dentro. Solo lee los que miden lo mismo que otro.
///
/// # Errors
/// Si no es una carpeta o no se puede leer.
pub fn repetidos(carpeta: &Path) -> Result<Repetidos> {
    let mut r = Repetidos::default();
    let mut por_tamano: HashMap<u64, Vec<String>> = HashMap::new();
    for c in ver(carpeta)? {
        r.carpetas += usize::from(c.carpeta);
        if let Some(bytes) = c.bytes.filter(|b| *b > 0) {
            por_tamano.entry(bytes).or_default().push(c.nombre);
        }
    }
    for (bytes, nombres) in por_tamano.into_iter().filter(|(_, n)| n.len() > 1) {
        let mut vistos = HashSet::new();
        let mut por_huella: HashMap<String, Vec<String>> = HashMap::new();
        for nombre in nombres {
            let ruta = carpeta.join(&nombre);
            let Some((cual, _)) = sello(&ruta) else {
                r.sin_leer.push(nombre);
                continue;
            };
            // Dos nombres del mismo archivo no son dos copias.
            if !vistos.insert(cual) {
                continue;
            }
            if en_la_nube(&ruta) {
                r.en_la_nube.push(nombre);
            } else if let Ok(huella) = huella(&ruta) {
                por_huella.entry(huella).or_default().push(nombre);
            } else {
                r.sin_leer.push(nombre);
            }
        }
        let iguales = por_huella.into_values().filter(|n| n.len() > 1);
        r.grupos.extend(iguales.map(|n| (bytes, n)));
    }
    for (_, nombres) in &mut r.grupos {
        nombres.sort_by_cached_key(|n| n.to_lowercase());
    }
    r.grupos
        .sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    r.en_la_nube.sort();
    r.sin_leer.sort();
    Ok(r)
}

fn en_la_nube(ruta: &Path) -> bool {
    ruta.symlink_metadata()
        .is_ok_and(|m| m.st_flags() & crate::biblioteca::SF_DATALESS != 0)
}

/// Qué archivo es, por su disco y su número: el nombre se puede escribir de más de una forma.
type Cual = (u64, u64);
/// Lo que mide y cuándo se tocó por última vez: si cambia, lo apuntado ya no vale.
type Sello = (u64, i64, i64, i64, i64);

fn sello(ruta: &Path) -> Option<(Cual, Sello)> {
    let m = ruta.symlink_metadata().ok().filter(|m| m.is_file())?;
    let sello = (
        m.st_size(),
        m.st_mtime(),
        m.st_mtime_nsec(),
        m.st_ctime(),
        m.st_ctime_nsec(),
    );
    Some(((m.st_dev(), m.st_ino()), sello))
}

/// ¿Son el mismo archivo? Un nombre vale con mayúsculas o sin ellas, y con la tilde junta o aparte; y un archivo puede tener dos.
#[must_use]
pub fn es_el_mismo(uno: &Path, otro: &Path) -> bool {
    let cual = |ruta: &Path| sello(ruta).map(|(cual, _)| cual);
    cual(uno).is_some_and(|c| cual(otro) == Some(c))
}

struct Leida {
    sello: Sello,
    huella: String,
    ruta: PathBuf,
}

/// Lo que lleva dentro cada archivo comparado, mientras la app está abierta.
static LEIDAS: LazyLock<Mutex<HashMap<Cual, Leida>>> = LazyLock::new(Mutex::default);
const MAX_LEIDAS: usize = 20_000;

fn huella(ruta: &Path) -> Result<String> {
    if let Some(ya) = huella_sabida(ruta) {
        return Ok(ya);
    }
    // El sello, de antes de leerlo: si cambia mientras tanto, no vale.
    let (cual, sello) = sello(ruta).ok_or("no es un archivo")?;
    let huella = crate::hash::sha256_archivo(ruta)?;
    let mut leidas = LEIDAS.lock().unwrap_or_else(PoisonError::into_inner);
    if leidas.len() >= MAX_LEIDAS {
        leidas.clear();
    }
    let leida = Leida {
        sello,
        huella: huella.clone(),
        ruta: ruta.to_owned(),
    };
    leidas.insert(cual, leida);
    Ok(huella)
}

/// Lo que se sabe que lleva dentro, sin volver a leerlo. Nada si no se ha comparado, o si ha cambiado desde entonces.
#[must_use]
pub fn huella_sabida(ruta: &Path) -> Option<String> {
    let (cual, sello) = sello(ruta)?;
    let leidas = LEIDAS.lock().unwrap_or_else(PoisonError::into_inner);
    let leida = leidas.get(&cual).filter(|l| l.sello == sello)?;
    Some(leida.huella.clone())
}

/// De las que se van, una de la que no quedaría ninguna copia, si se sabe que las tenía.
#[must_use]
pub fn sin_ninguna(se_van: &[PathBuf]) -> Option<PathBuf> {
    let van: HashSet<Cual> = se_van
        .iter()
        .filter_map(|r| sello(r).map(|(cual, _)| cual))
        .collect();
    let se_queda_sin = |ruta: &&PathBuf| {
        let (Some((suyo, _)), Some(huella)) = (sello(ruta), huella_sabida(ruta)) else {
            return false;
        };
        let leidas = LEIDAS.lock().unwrap_or_else(PoisonError::into_inner);
        let copias: Vec<Cual> = leidas
            .iter()
            .filter(|(cual, l)| **cual != suyo && l.huella == huella)
            .filter(|(cual, l)| sello(&l.ruta) == Some((**cual, l.sello)))
            .map(|(cual, _)| *cual)
            .collect();
        !copias.is_empty() && copias.iter().all(|cual| van.contains(cual))
    };
    se_van.iter().find(se_queda_sin).cloned()
}

/// Crea una carpeta, con las que falten por el camino. Si ya está, no hace nada.
///
/// # Errors
/// Si hay un archivo con ese nombre o el disco no deja.
pub fn crear(carpeta: &Path) -> Result<Option<Paso>> {
    if carpeta.is_dir() {
        return Ok(None);
    }
    let nombre = carpeta.file_name().unwrap_or_default().to_string_lossy();
    if crate::directa::nombre_elegido(&nombre).as_deref() != Some(nombre.as_ref()) {
        return Err("ese nombre no vale para una carpeta".into());
    }
    std::fs::create_dir(carpeta).map_err(|e| crate::fallos::causa(&e))?;
    Ok(Some(Paso::Nuevo(carpeta.to_owned())))
}

/// Lleva algo a una carpeta, sin pisar nada. A otro disco va una copia comprobada, y el original, a la Papelera.
///
/// # Errors
/// Si no está, si la carpeta está dentro de él o si el disco no deja.
pub fn llevar(cosa: &Path, carpeta: &Path) -> Result<Vec<Paso>> {
    que_se_mueve(cosa)?;
    let nombre = destino(cosa, carpeta)?;
    if cosa.parent() == Some(carpeta) {
        return Ok(Vec::new());
    }
    let (a, copiado) = crate::biblioteca::llevar_todo(cosa, carpeta, &nombre)?;
    if !copiado {
        return Ok(vec![Paso::Llevado {
            de: cosa.to_owned(),
            a,
        }]);
    }
    let mut pasos = vec![Paso::Nuevo(a)];
    pasos.push(tirar(cosa)?);
    Ok(pasos)
}

/// Deja una copia de algo en una carpeta, sin pisar nada.
///
/// # Errors
/// Si no está, si la carpeta está dentro de él o si no cabe.
pub fn copiar(cosa: &Path, carpeta: &Path) -> Result<Paso> {
    // Entera, una de las de siempre lleva todo lo de la persona.
    que_se_mueve(cosa)?;
    let nombre = destino(cosa, carpeta)?;
    crate::biblioteca::copiar_todo(cosa, carpeta, &nombre).map(Paso::Nuevo)
}

fn destino(cosa: &Path, carpeta: &Path) -> Result<String> {
    cosa.symlink_metadata().map_err(|_| "no está")?;
    if !carpeta.is_dir() {
        return Err("esa carpeta no existe".into());
    }
    if carpeta.starts_with(cosa) {
        return Err("una carpeta no cabe dentro de sí misma".into());
    }
    let nombre = cosa.file_name().and_then(|n| n.to_str());
    Ok(nombre.ok_or("ese nombre no se entiende")?.to_owned())
}

/// Cambia un nombre. La terminación se queda la que tenía.
///
/// # Errors
/// Si no está, el nombre no vale o el disco no deja.
pub fn nombrar(cosa: &Path, nombre: &str) -> Result<Paso> {
    que_se_mueve(cosa)?;
    let a = crate::ordenar::cambiar_nombre(cosa, nombre)?;
    Ok(Paso::Llevado {
        de: cosa.to_owned(),
        a,
    })
}

/// Lo manda a la Papelera.
///
/// # Errors
/// Si no está o macOS no deja.
pub fn tirar(cosa: &Path) -> Result<Paso> {
    que_se_mueve(cosa)?;
    if es_de_las_grandes(cosa) {
        return Err("es una de sus carpetas principales y entera no se tira: mira dentro y elige qué sobra, por su nombre".into());
    }
    // Entero, como lo hace para lo suyo: devuelve de dónde era y dónde ha quedado.
    let a = crate::salud::tirar_lo_de(cosa, cosa)?.a;
    Ok(Paso::Llevado {
        de: cosa.to_owned(),
        a,
    })
}

/// Deja algo donde estaba. Lo nuevo va a la Papelera, por si se ha tocado mientras.
///
/// # Errors
/// Si ya no está o en su sitio hay otra cosa.
pub fn devolver(paso: &Paso) -> Result<()> {
    match paso {
        Paso::Nuevo(ruta) => {
            crate::salud::tirar(ruta)?;
        }
        Paso::Llevado { de, a } => {
            if de.symlink_metadata().is_ok() {
                return Err("en su sitio hay ahora otra cosa".into());
            }
            let carpeta = de.parent().ok_or("no tiene carpeta")?;
            let nombre = de.file_name().unwrap_or_default().to_string_lossy();
            crate::biblioteca::mover_a_libre(a, carpeta, &nombre)
                .map_err(|e| crate::fallos::causa(&e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesa(que: &str) -> PathBuf {
        let mesa = undaload_encierro::carpeta_corta().join(format!("a-mano-{que}"));
        let _ = std::fs::remove_dir_all(&mesa);
        std::fs::create_dir_all(mesa.join("casa/Documentos/Viejas")).expect("carpetas");
        let mesa = mesa.canonicalize().expect("mesa");
        std::fs::write(mesa.join("casa/Documentos/luz.pdf"), "luz").expect("archivo");
        mesa.join("casa")
    }

    #[test]
    fn solo_se_toca_lo_de_la_persona() {
        let casa = mesa("rutas");
        for dentro in [
            "Library/Mail",
            ".ssh",
            "Library/Mobile Documents/com~apple~CloudDocs/Notas",
            "Cosa.app/Contents",
        ] {
            std::fs::create_dir_all(casa.join(dentro)).expect("carpeta");
        }
        std::os::unix::fs::symlink("/etc", casa.join("atajo")).expect("enlace");
        let va = |r: &str| suya_en(r, Some(&casa));
        for vale in [
            "~/Documentos/luz.pdf",
            "~/Documentos/Nueva",
            "~/Library/Mobile Documents/com~apple~CloudDocs/Notas",
            "~/Cosa.app",
        ] {
            assert!(va(vale).is_ok(), "{vale}: {:?}", va(vale));
        }
        for no in [
            "~/Library/Mail",
            "~/.ssh",
            "~/.ssh/id",
            "~/Documentos/../.ssh/id",
            "~/atajo/passwd",
            "~/Cosa.app/Contents",
            "/etc/passwd",
            "/System/Library",
            "/Applications/Safari.app",
            "/Volumes",
            "Documentos",
            "/",
            "",
        ] {
            assert!(va(no).is_err(), "{no}: {:?}", va(no));
        }
    }

    #[test]
    fn se_mueve_se_nombra_y_se_copia_sin_pisar_y_todo_vuelve() {
        let docs = mesa("mover").join("Documentos");
        let luz = docs.join("luz.pdf");
        std::fs::write(docs.join("Viejas/luz.pdf"), "otra").expect("archivo");
        let nueva = docs.join("Facturas");
        let creada = crear(&nueva).expect("crea").expect("es nueva");
        assert_eq!(crear(&nueva).expect("ya está"), None);

        // Con uno que se llama igual, no lo pisa.
        let pasos = llevar(&luz, &docs.join("Viejas")).expect("lleva");
        let [Paso::Llevado { a, .. }] = &pasos[..] else {
            panic!("{pasos:?}")
        };
        assert!(a.ends_with("Viejas/luz-2.pdf"), "{a:?}");
        assert_eq!(
            std::fs::read(docs.join("Viejas/luz.pdf")).expect("sigue"),
            b"otra"
        );
        devolver(&pasos[0]).expect("vuelve");
        assert!(luz.exists());

        let nombrada = nombrar(&luz, "Luz de enero").expect("cambia");
        assert!(
            docs.join("Luz de enero.pdf").exists(),
            "conserva la terminación"
        );
        devolver(&nombrada).expect("vuelve");
        assert!(matches!(copiar(&luz, &nueva), Ok(Paso::Nuevo(_))));
        assert!(luz.exists());

        assert!(llevar(&docs.join("Viejas"), &docs.join("Viejas")).is_err());
        // Conserva la terminación: con ese nombre no se abre como un programa.
        let programa = nombrar(&luz, "luz.command").expect("cambia");
        assert!(docs.join("luz.command.pdf").exists());
        devolver(&programa).expect("vuelve");
        let Paso::Nuevo(donde) = creada else {
            panic!("nueva")
        };
        assert_eq!(donde, nueva);
        // Si en su sitio hay otra cosa, no la pisa.
        let ida = llevar(&luz, &nueva).expect("lleva");
        std::fs::write(&luz, "nuevo").expect("otro en su sitio");
        assert!(devolver(&ida[0]).is_err());
        assert_eq!(std::fs::read(&luz).expect("sigue"), b"nuevo");
    }

    #[test]
    fn una_carpeta_principal_entera_no_se_tira_y_lo_de_dentro_si() {
        let casa = mesa("grandes");
        let docs = casa.join("Documentos");
        let casas = [Some(casa.clone()), None];
        assert!(es_grande_en(&docs, &casas));
        assert!(!es_grande_en(&docs.join("Viejas"), &casas));
        std::fs::write(casa.join("suelto.dmg"), "x").expect("archivo");
        assert!(
            !es_grande_en(&casa.join("suelto.dmg"), &casas),
            "un archivo sí"
        );
        assert!(matches!(
            tirar(&docs.join("Viejas")),
            Ok(Paso::Llevado { .. })
        ));
        let d = dentro(&docs);
        assert_eq!((d.cosas, d.bytes, d.hay_mas), (1, 3, false));
    }

    #[test]
    fn son_repetidos_los_que_llevan_lo_mismo_dentro() {
        let docs = mesa("repetidos").join("Documentos");
        for (nombre, dentro) in [
            ("nana.mp3", "la nana"),
            ("nana copia.mp3", "la nana"),
            ("nana copia final BUENA.mp3", "la nana"),
            // Mide lo mismo y no lo es.
            ("nana vieja.mp3", "la nona"),
            ("vacío.txt", ""),
            ("vacío 2.txt", ""),
        ] {
            std::fs::write(docs.join(nombre), dentro).expect("archivo");
        }
        std::fs::hard_link(docs.join("luz.pdf"), docs.join("luz otra vez.pdf")).expect("enlace");
        let nana = |n: &str| docs.join(n);
        assert_eq!(huella_sabida(&nana("nana.mp3")), None, "sin comparar");
        let r = repetidos(&docs).expect("compara");
        let suyos = ["nana copia final BUENA.mp3", "nana copia.mp3", "nana.mp3"];
        assert_eq!(r.grupos, [(7, suyos.map(str::to_owned).to_vec())]);
        assert_eq!((r.carpetas, r.sin_leer.len()), (1, 0));
        // Siempre queda una.
        let todas: Vec<PathBuf> = suyos.iter().map(|n| nana(n)).collect();
        assert_eq!(sin_ninguna(&todas).as_deref(), Some(todas[0].as_path()));
        assert_eq!(sin_ninguna(&todas[1..]), None);
        assert_eq!(sin_ninguna(&[nana("nana vieja.mp3")]), None);
        assert!(es_el_mismo(&nana("luz.pdf"), &nana("luz otra vez.pdf")));
        assert!(!es_el_mismo(&nana("nana.mp3"), &nana("nana copia.mp3")));
        assert!(!es_el_mismo(&nana("no está"), &nana("no está")));
        // Si se toca después de comparar, ya no consta.
        std::fs::write(nana("nana.mp3"), "la otra").expect("cambia");
        assert_eq!(huella_sabida(&nana("nana.mp3")), None);
    }

    #[test]
    fn se_ve_lo_que_hay_con_las_carpetas_delante() {
        let docs = mesa("ver").join("Documentos");
        std::fs::write(docs.join(".oculto"), "x").expect("archivo");
        let hay = ver(&docs).expect("lee");
        let nombres: Vec<_> = hay.iter().map(|c| (c.nombre.as_str(), c.carpeta)).collect();
        assert_eq!(nombres, [("Viejas", true), ("luz.pdf", false)]);
        assert_eq!(hay[1].bytes, Some(3));
    }
}

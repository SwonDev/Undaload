//! Cómo se escriben y se leen los archivos pequeños en los que la app recuerda cosas: de golpe, para
//! que un corte no deje medio archivo, y sin que uno que no se pudo leer acabe pisado por otro vacío.

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::Result;
use crate::salud::respaldar_corrupto;

/// Qué se le pide al disco antes de seguir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disco {
    /// Que lo tenga: ni un corte de luz lo quita. Le hace vaciar todo lo pendiente, y tarda.
    Consta,
    /// Que lo escriba antes que lo que venga después: un corte deja lo de antes o lo nuevo, nunca una
    /// mezcla. Diez veces más rápido.
    EnOrden,
}

/// Guarda `datos` en `ruta`: se escribe al lado, se espera al disco y se cambia de una vez.
///
/// # Errors
/// Si no se puede escribir; lo que hubiera en `ruta` sigue como estaba.
pub fn guardar(ruta: &Path, datos: &[u8]) -> Result<()> {
    guardar_con(ruta, datos, Disco::Consta)
}

pub(crate) fn guardar_con(ruta: &Path, datos: &[u8], disco: Disco) -> Result<()> {
    static SIGUIENTE: AtomicU64 = AtomicU64::new(0);
    undaload_sistema::ventana::aqui_no("guardar un archivo");
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    let mut nombre = ruta.file_name().map(OsString::from).unwrap_or_default();
    nombre.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        SIGUIENTE.fetch_add(1, Ordering::Relaxed)
    ));
    let temporal = ruta.with_file_name(nombre);
    let escribir = || -> std::io::Result<()> {
        let mut archivo = std::fs::File::create(&temporal)?;
        archivo.write_all(datos)?;
        match disco {
            Disco::Consta => archivo.sync_all()?,
            Disco::EnOrden => poner_en_orden(&archivo)?,
        }
        std::fs::rename(&temporal, ruta)
    };
    escribir().map_err(|e| {
        let _ = std::fs::remove_file(&temporal);
        e.into()
    })
}

fn poner_en_orden(archivo: &std::fs::File) -> std::io::Result<()> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: `archivo` está abierto mientras dura la llamada.
    if unsafe { libc::fcntl(archivo.as_raw_fd(), libc::F_BARRIERFSYNC) } == -1 {
        // Hay discos que no saben: entonces, como siempre.
        return archivo.sync_all();
    }
    Ok(())
}

/// Como [`guardar`], y conserva al lado lo que había antes, por si el nuevo se estropea.
///
/// # Errors
/// Si no se puede escribir; lo que hubiera en `ruta` sigue como estaba.
pub fn guardar_con_anterior(ruta: &Path, datos: &[u8]) -> Result<()> {
    con_anterior(ruta, datos, Disco::Consta)
}

pub(crate) fn con_anterior(ruta: &Path, datos: &[u8], disco: Disco) -> Result<()> {
    if std::fs::read(ruta).is_ok_and(|hay| hay == datos) {
        return Ok(());
    }
    let copia = anterior(ruta);
    let aparte = aparte_de(&copia);
    let _ = std::fs::remove_file(&aparte);
    // Otro nombre para el mismo archivo: el de ahora no deja de estar en su sitio ni un momento.
    if std::fs::hard_link(ruta, &aparte).is_ok() || std::fs::copy(ruta, &aparte).is_ok() {
        let _ = std::fs::rename(&aparte, &copia);
        // Si un corte dejó los dos nombres en el mismo archivo, `rename` no hace nada y este sobra.
        let _ = std::fs::remove_file(&aparte);
    }
    guardar_con(ruta, datos, disco)
}

/// Por donde pasa la copia de antes hasta tener su nombre.
fn aparte_de(copia: &Path) -> PathBuf {
    copia.with_extension("tmp")
}

/// Borra lo que dejó a medio escribir una app que se cerró de golpe. Lo de esta puede estar en curso.
pub fn recoger_restos(ruta: &Path) {
    let (Some(carpeta), Some(nombre)) = (ruta.parent(), ruta.file_name()) else {
        return;
    };
    let _ = std::fs::remove_file(aparte_de(&anterior(ruta)));
    let inicio = format!("{}.", nombre.to_string_lossy());
    let propio = format!("{inicio}{}.", std::process::id());
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let nombre = entrada.file_name();
        let nombre = nombre.to_string_lossy();
        if nombre.starts_with(&inicio) && nombre.ends_with(".tmp") && !nombre.starts_with(&propio) {
            let _ = std::fs::remove_file(entrada.path());
        }
    }
}

/// Dónde queda lo que había antes de la última vez que se guardó `ruta`.
#[must_use]
pub fn anterior(ruta: &Path) -> PathBuf {
    let mut extension = OsString::from("anterior");
    if let Some(suya) = ruta.extension() {
        extension.push(".");
        extension.push(suya);
    }
    ruta.with_extension(extension)
}

/// Lee `ruta` y, si está dañado, vacío o no se deja leer, lo aparta con otro nombre y prueba con el
/// [`anterior`]. `None` si no había nada o no se entiende ninguno de los dos. Lo apartado queda en [`apartados`].
pub fn leer<T>(ruta: &Path, entender: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    recoger_restos(ruta);
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let danado = match std::fs::read(ruta) {
        Ok(datos) => {
            if let Some(leido) = entender(&datos) {
                return Some(leido);
            }
            undaload_sistema::diario::anotar("datos", format_args!("{nombre}: no se entiende"));
            true
        }
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        // Darlo por ausente haría que el siguiente guardado lo pisara.
        Err(e) => {
            undaload_sistema::diario::anotar("datos", format_args!("{nombre}: {e}"));
            true
        }
    };
    let esta = danado.then(|| respaldar_corrupto(ruta)).flatten();
    let de_antes = std::fs::read(anterior(ruta))
        .ok()
        .and_then(|datos| entender(&datos));
    if danado {
        por_contar().push(Apartado {
            era: ruta.to_owned(),
            esta,
            recuperado: de_antes.is_some(),
        });
    }
    de_antes
}

/// Un archivo de la app que no se ha podido leer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apartado {
    /// Dónde estaba.
    pub era: PathBuf,
    /// Dónde está ahora, entero.
    pub esta: Option<PathBuf>,
    /// Se ha vuelto a lo que había antes del último cambio. Si no, se empieza de nuevo.
    pub recuperado: bool,
}

fn por_contar() -> std::sync::MutexGuard<'static, Vec<Apartado>> {
    static HAY: Mutex<Vec<Apartado>> = Mutex::new(Vec::new());
    HAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Los que [`leer`] ha tenido que apartar y aún no se han contado a la persona, si son `suyos`. Se dan una vez.
pub fn apartados(suyos: impl Fn(&Path) -> bool) -> Vec<Apartado> {
    let mut hay = por_contar();
    if hay.is_empty() {
        return Vec::new();
    }
    hay.extract_if(.., |a| suyos(&a.era)).collect()
}

/// Versión del formato de las listas de descargas directas y de vídeos.
const VERSION_LISTA: u64 = 1;

/// Una lista de descargas guardada: lo que se entiende y, tal cual, lo que no. Lo segundo lo habrá
/// escrito otra versión; se vuelve a guardar para no quitárselo.
pub(crate) fn leer_lista<T>(
    ruta: &Path,
    entender: impl Fn(&Value) -> Option<T>,
) -> (Vec<T>, Vec<Value>) {
    // Antes las direcciones se guardaban con su contraseña.
    crate::credenciales::purgar(ruta);
    let guardado = leer(ruta, |datos| {
        let v: Value = serde_json::from_slice(datos).ok()?;
        v["descargas"].is_array().then_some(v)
    });
    let Some(guardado) = guardado else {
        return (Vec::new(), Vec::new());
    };
    let version = guardado["version"].as_u64().unwrap_or(VERSION_LISTA);
    if version > VERSION_LISTA {
        // Al guardarla con el formato de ahora se perdería lo que tenga de más.
        let copia = ruta.with_extension(format!("version-{version}.json"));
        if let Ok(datos) = std::fs::read(ruta) {
            let _ = guardar(&copia, &datos);
        }
    }
    let (mut suyas, mut ajenas) = (Vec::new(), Vec::new());
    for v in guardado["descargas"].as_array().into_iter().flatten() {
        match entender(v) {
            Some(suya) => suyas.push(suya),
            None => ajenas.push(v.clone()),
        }
    }
    (suyas, ajenas)
}

pub(crate) fn escribir_lista(suyas: impl Iterator<Item = Value>, ajenas: &[Value]) -> Vec<u8> {
    let mut descargas: Value = suyas.chain(ajenas.iter().cloned()).collect();
    crate::credenciales::limpiar(&mut descargas);
    format!(
        "{:#}",
        json!({ "version": VERSION_LISTA, "descargas": descargas })
    )
    .into_bytes()
}

/// Para probar qué pasa cuando no se puede guardar: la carpeta queda sin permiso de escritura, y lo
/// que ya tenía se sigue leyendo.
#[cfg(test)]
pub(crate) struct SoloLectura(PathBuf);

#[cfg(test)]
impl SoloLectura {
    pub(crate) fn en(carpeta: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(0o500)).expect("cerrar");
        Self(carpeta.to_path_buf())
    }
}

#[cfg(test)]
impl Drop for SoloLectura {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn carpeta(nombre: &str) -> PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-guardado-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        c
    }

    fn texto(datos: &[u8]) -> Option<String> {
        String::from_utf8(datos.to_vec())
            .ok()
            .filter(|t| t.ends_with('.'))
    }

    fn nombres(carpeta: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(carpeta)
            .expect("listar")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        n.sort();
        n
    }

    #[test]
    fn lo_danado_se_aparta_y_se_vuelve_a_lo_anterior() {
        let c = carpeta("anterior");
        let ruta = c.join("estado.json");
        assert_eq!(leer(&ruta, texto), None);
        guardar_con_anterior(&ruta, b"uno.").expect("uno");
        guardar_con_anterior(&ruta, b"dos.").expect("dos");
        // Repetir lo mismo no gasta la copia.
        guardar_con_anterior(&ruta, b"dos.").expect("dos");
        assert_eq!(nombres(&c), ["estado.anterior.json", "estado.json"]);
        assert_eq!(leer(&ruta, texto).as_deref(), Some("dos."));
        for danado in [&b""[..], b"do", b"\xff\xfe"] {
            guardar(&ruta, danado).expect("dañar");
            assert_eq!(leer(&ruta, texto).as_deref(), Some("uno."));
            assert!(!ruta.exists());
        }
        let apartados = nombres(&c)
            .iter()
            .filter(|n| n.contains("corrupto"))
            .count();
        assert_eq!(apartados, 3, "cada uno con su nombre: {:?}", nombres(&c));
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    #[test]
    fn de_una_lista_se_conserva_lo_que_no_se_entiende() {
        let c = carpeta("lista");
        let ruta = c.join("lista.json");
        let de_otra = r#"{"version":7,"nuevo":1,"descargas":[{"id":"a"},{"cosa":[1]},{"id":"b"}]}"#;
        guardar(&ruta, de_otra.as_bytes()).expect("guardar");
        let entender = |v: &Value| Some(v["id"].as_str()?.to_owned());
        let (suyas, ajenas) = leer_lista(&ruta, entender);
        assert_eq!((suyas.len(), ajenas.len()), (2, 1));
        let datos = escribir_lista(suyas.iter().map(|id| json!({ "id": id })), &ajenas);
        guardar_con_anterior(&ruta, &datos).expect("guardar");
        assert_eq!(leer_lista(&ruta, entender), (suyas, ajenas));
        assert_eq!(
            std::fs::read_to_string(c.join("lista.version-7.json")).expect("copia"),
            de_otra
        );
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    #[test]
    fn lo_que_dejo_a_medias_un_cierre_forzado_se_recoge() {
        let c = carpeta("restos");
        let ruta = c.join("estado.json");
        guardar(&ruta, b"uno.").expect("guardar");
        let mio = format!("estado.json.{}.900.tmp", std::process::id());
        for resto in [
            "estado.json.1.7.tmp",
            "estado.anterior.tmp",
            &mio,
            "otro.json.1.7.tmp",
        ] {
            std::fs::write(c.join(resto), b"a med").expect("resto");
        }
        assert_eq!(leer(&ruta, texto).as_deref(), Some("uno."));
        let mut quedan = ["estado.json", &mio, "otro.json.1.7.tmp"].map(str::to_owned);
        quedan.sort();
        assert_eq!(nombres(&c), quedan);
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    /// Muere justo después de apartar lo de antes y antes de poner lo nuevo.
    #[test]
    fn un_corte_entre_la_copia_y_lo_nuevo_no_deja_nada_suelto() {
        let c = carpeta("entre");
        let ruta = c.join("estado.json");
        guardar(&ruta, b"uno.").expect("guardar");
        std::fs::hard_link(&ruta, anterior(&ruta)).expect("copia");
        guardar_con_anterior(&ruta, b"dos.").expect("guardar");
        assert_eq!(nombres(&c), ["estado.anterior.json", "estado.json"]);
        assert_eq!(std::fs::read(anterior(&ruta)).expect("leer"), b"uno.");
        assert_eq!(leer(&ruta, texto).as_deref(), Some("dos."));
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    #[test]
    fn lo_que_no_se_deja_leer_no_se_pisa() {
        let c = carpeta("permiso");
        let ruta = c.join("estado.json");
        guardar(&ruta, b"mio.").expect("guardar");
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        assert_eq!(leer(&ruta, texto), None);
        guardar(&ruta, b"nuevo.").expect("guardar");
        let apartado = nombres(&c)
            .into_iter()
            .find(|n| n.contains("corrupto"))
            .expect("apartado");
        let apartado = c.join(apartado);
        std::fs::set_permissions(&apartado, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        assert_eq!(std::fs::read(apartado).expect("leer"), b"mio.");
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    #[test]
    fn si_no_se_puede_escribir_queda_lo_de_antes_y_ningun_resto() {
        let c = carpeta("falla");
        let ruta = c.join("estado.json");
        guardar(&ruta, b"uno.").expect("guardar");
        std::fs::set_permissions(&c, std::fs::Permissions::from_mode(0o500)).expect("chmod");
        assert!(guardar_con_anterior(&ruta, b"dos.").is_err());
        std::fs::set_permissions(&c, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        assert_eq!(std::fs::read(&ruta).expect("leer"), b"uno.");
        assert_eq!(nombres(&c), ["estado.json"]);
        std::fs::remove_dir_all(c).expect("limpiar");
    }

    /// Se quita lo que dejó otra app al cerrarse de golpe, y nada más: ni lo de esta, ni lo de otro archivo.
    #[test]
    fn de_los_restos_solo_se_quitan_los_suyos_y_de_otra() {
        let c = carpeta("restos");
        let yo = std::process::id();
        let mio = format!("ajustes.json.{yo}.3.tmp");
        let ajenos = [
            "ajustes.json.1.0.tmp".to_owned(),
            format!("ajustes.json.{yo}9.0.tmp"),
        ];
        let quedan = [
            mio.as_str(),
            "ajustes.json",
            "ajustes.anterior.json",
            "ajustes.json.notas",
            "otros.json.1.0.tmp",
        ];
        for n in ajenos.iter().map(String::as_str).chain(quedan) {
            std::fs::write(c.join(n), "x").expect("escribir");
        }
        recoger_restos(&c.join("ajustes.json"));
        let mut esperados = quedan.map(str::to_owned).to_vec();
        esperados.sort();
        assert_eq!(nombres(&c), esperados);
        let _ = std::fs::remove_dir_all(&c);
    }

    /// Empezar de nuevo sin decirlo parece que la app haya perdido lo de la persona.
    #[test]
    fn lo_que_no_se_puede_leer_se_aparta_entero_y_se_cuenta_una_vez() {
        let c = carpeta("apartados");
        let (rota, cerrada) = (c.join("rota.json"), c.join("cerrada.json"));
        let suyos = || apartados(|r| r.starts_with(&c));
        assert_eq!(leer(&c.join("no-esta.json"), texto), None);
        assert!(suyos().is_empty(), "no haberla no es un fallo");

        guardar_con_anterior(&rota, b"uno.").expect("guardar");
        guardar_con_anterior(&rota, b"dos.").expect("guardar");
        std::fs::write(&rota, b"a medias").expect("dañar");
        std::fs::write(&cerrada, b"tres.").expect("escribir");
        std::fs::set_permissions(&cerrada, std::fs::Permissions::from_mode(0o000)).expect("cerrar");
        assert_eq!(leer(&rota, texto).as_deref(), Some("uno."));
        assert_eq!(leer(&cerrada, texto), None);
        assert!(apartados(|r| r.ends_with("otra.json")).is_empty());
        let hay = suyos();
        assert_eq!(hay.len(), 2);
        assert!(hay[0].era == rota && hay[0].recuperado);
        assert!(hay[1].era == cerrada && !hay[1].recuperado);
        let esta = hay[0].esta.as_ref().expect("apartada");
        assert_eq!(std::fs::read(esta).expect("leer"), b"a medias");
        // Lo que se guarde después no pisa lo que no se pudo leer.
        guardar(&cerrada, b"nuevo.").expect("guardar");
        let esta = hay[1].esta.as_ref().expect("apartada");
        std::fs::set_permissions(esta, std::fs::Permissions::from_mode(0o600)).expect("abrir");
        assert_eq!(std::fs::read(esta).expect("leer"), b"tres.");
        assert!(suyos().is_empty(), "solo se cuenta una vez");
        std::fs::remove_dir_all(&c).expect("limpiar");
    }
}

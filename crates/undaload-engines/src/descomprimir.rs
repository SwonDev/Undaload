//! Descomprime lo descargado que ya ha pasado el análisis, junto al original y sin tocarlo.
//!
//! Se trabaja en una carpeta oculta del mismo disco y solo al final aparece el resultado: si algo
//! falla o se pasa de los límites no queda nada a medias.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Result;
pub use crate::abridor::{Como, Marcha};
use crate::cuarentena::quitar_ejecucion;
use crate::escaneo_local::{LimitesExtraccion, extraer_en};
use crate::fallos::{Sirve, con_arreglo};
use crate::presupuesto;
use crate::trozos;

/// Las que se abren. Todo lo que esté aquí lo abre también el análisis: lo comprueba una prueba.
pub(crate) const EXTENSIONES: [&str; 40] = [
    ".zip",
    ".zipx",
    ".7z",
    ".rar",
    ".tar",
    ".cab",
    ".lzh",
    ".lha",
    ".arj",
    ".cpio",
    ".xar",
    ".wim",
    ".gz",
    ".bz2",
    ".xz",
    ".zst",
    ".lz4",
    ".lzma",
    ".br",
    ".lz",
    ".z",
    ".tgz",
    ".tbz",
    ".tbz2",
    ".txz",
    ".tzst",
    ".tlz",
    ".taz",
    ".tar.gz",
    ".tar.bz2",
    ".tar.xz",
    ".tar.zst",
    ".tar.lz4",
    ".tar.lzma",
    ".tar.br",
    ".tar.lz",
    ".tar.z",
    ".cpgz",
    ".cpio.gz",
    ".cpio.xz",
];
/// Un archivo grande tarda; el análisis ya ha puesto el tope de tamaño.
const TIEMPO: Duration = Duration::from_secs(600);

/// Nombre sin la extensión de comprimido, si es uno que se sabe abrir. De un trozo, el del conjunto.
pub(crate) fn sin_extension(ruta: &Path) -> Option<String> {
    let entero = trozos::entero(ruta);
    let nombre = entero.as_deref().unwrap_or(ruta).file_name()?.to_str()?;
    let minusculas = nombre.to_lowercase();
    // Pasar a minúsculas puede cambiar los bytes de un nombre raro: entonces no se toca.
    if minusculas.len() != nombre.len() {
        return None;
    }
    let extension = EXTENSIONES
        .iter()
        .filter(|e| minusculas.ends_with(**e))
        .max_by_key(|e| e.len());
    let base = match extension {
        Some(extension) => nombre.get(..nombre.len() - extension.len())?,
        // Una película cortada en trozos también se junta, y conserva su nombre.
        None if entero.is_some() => nombre,
        None => return None,
    };
    let base = base.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!base.is_empty()).then(|| base.to_owned())
}

/// ¿Es, por su nombre, un comprimido que se sabe abrir?
#[must_use]
pub fn es_comprimido(ruta: &Path) -> bool {
    sin_extension(ruta).is_some()
}

/// Los comprimidos de una descarga: ella misma, o los que haya sueltos en su carpeta. De uno partido sale solo
/// el primer trozo que haya.
#[must_use]
pub fn comprimidos(descarga: &Path) -> Vec<PathBuf> {
    let sirve =
        |r: &PathBuf| r.symlink_metadata().is_ok_and(|m| m.is_file()) && sin_extension(r).is_some();
    if !es_carpeta(descarga) {
        return Some(descarga.to_owned())
            .filter(sirve)
            .into_iter()
            .collect();
    }
    let mut dentro: Vec<PathBuf> = std::fs::read_dir(descarga)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(sirve)
        .collect();
    for c in trozos::juntar(&dentro.iter().map(PathBuf::as_path).collect::<Vec<_>>()) {
        let queda = c.primero();
        dentro.retain(|r| r == queda || !c.trozos.contains(r));
    }
    dentro.sort();
    dentro
}

/// La carpeta en la que queda lo de un comprimido, si es uno que se sabe abrir.
#[must_use]
pub fn carpeta_de(archivo: &Path) -> Option<PathBuf> {
    Some(archivo.parent()?.join(sin_extension(archivo)?))
}

/// Una carpeta de trabajo que se va con quien la usa.
pub(crate) struct Oculta(pub(crate) PathBuf);

impl Drop for Oculta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Lo que aún se puede sacar de una descarga. Cada comprimido tiene su tope, pero cien en la misma carpeta
/// llenarían el disco igual.
#[derive(Debug)]
pub struct Cupo {
    queda: u64,
}

impl Default for Cupo {
    fn default() -> Self {
        Self {
            queda: presupuesto::TECHO,
        }
    }
}

impl Cupo {
    /// Saca `archivo` en `destino`, que está vacío. Da lo que ha salido roto.
    ///
    /// # Errors
    /// Si no se puede abrir, no cabe o supera los límites o lo que queda.
    pub(crate) fn sacar(
        &mut self,
        archivo: &Path,
        destino: &Path,
        limites: LimitesExtraccion,
        como: Como<'_>,
    ) -> Result<Vec<String>> {
        let max_bytes = limites.max_bytes.min(self.queda);
        let limites = LimitesExtraccion {
            max_bytes,
            ..limites
        };
        let (bytes, danados) = extraer_en(archivo, destino, limites, como)?;
        self.queda -= bytes.min(self.queda);
        Ok(danados)
    }
}

/// Lo que queda de descomprimir algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Salida {
    /// La carpeta, o el archivo si solo era uno comprimido sin más.
    pub ruta: PathBuf,
    /// Lo que no ha salido o ha salido roto. Solo lo hay si se pidió lo que se pudiera salvar.
    pub danados: Vec<String>,
}

/// Descomprime `archivo` en una carpeta con su nombre, a su lado. `None` si esa carpeta ya está:
/// se hizo antes, o es de la persona.
///
/// # Errors
/// Si le faltan trozos, no se puede abrir, no cabe, supera los límites de tamaño, número de archivos o tiempo,
/// o se le pide que lo deje. Entonces no queda nada.
pub fn descomprimir(archivo: &Path, cupo: &mut Cupo, como: Como<'_>) -> Result<Option<Salida>> {
    let limites = LimitesExtraccion::para(archivo);
    descomprimir_con(
        archivo,
        cupo,
        LimitesExtraccion {
            tiempo_max: limites.tiempo_max.max(TIEMPO),
            ..limites
        },
        como,
    )
}

fn descomprimir_con(
    archivo: &Path,
    cupo: &mut Cupo,
    limites: LimitesExtraccion,
    como: Como<'_>,
) -> Result<Option<Salida>> {
    let (Some(carpeta), Some(nombre)) = (archivo.parent(), sin_extension(archivo)) else {
        return Err(con_arreglo(
            Sirve::AMano,
            "no es un archivo comprimido que se sepa abrir",
        ));
    };
    let mut destino = carpeta.join(&nombre);
    if destino.symlink_metadata().is_ok() {
        return Ok(None);
    }
    let instante = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let oculta = Oculta(carpeta.join(format!(
        ".undaload-descomprimir-{}-{instante}",
        std::process::id()
    )));
    let dentro = oculta.0.join("contenido");
    std::fs::create_dir_all(&dentro).map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
        if matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem) {
            "su carpeta no deja escribir: mira lo que trae y sácalo en otra carpeta".into()
        } else {
            e.into()
        }
    })?;
    let danados = cupo.sacar(archivo, &dentro, limites, como)?;
    crate::veto::admitir_del_disco(&dentro)?;
    let raiz = dentro.canonicalize()?;
    repasar(&dentro, &raiz, false)?;
    for roto in &danados {
        senalar(&dentro, roto);
    }
    marcar(&dentro)?;
    if !danados.is_empty() {
        destino = carpeta.join(con_final(&nombre, " (incompleto)"));
    }

    // Si todo venía ya en una carpeta, sobra otra alrededor. Un programa sí conserva la suya.
    let mut entradas = std::fs::read_dir(&dentro)?
        .flatten()
        .map(|e| e.path())
        .filter(|r| r.file_name() != Some(OsStr::new("__MACOSX")) && !es_la_ficha_de_otro(r));
    let origen = match (entradas.next(), entradas.next()) {
        (None, _) => {
            return Err(con_arreglo(
                Sirve::OtraCopia,
                "el archivo comprimido está vacío",
            ));
        }
        (Some(unica), None) if es_carpeta(&unica) && unica.extension().is_none() => unica,
        // «foto.tif.gz» es «foto.tif», no una carpeta con ella.
        (Some(unica), None)
            if danados.is_empty() && unica.file_name() == Some(OsStr::new(&nombre)) =>
        {
            unica
        }
        _ => dentro.clone(),
    };
    // Crear la carpeta ocupa el nombre; mover una carpeta sobre otra vacía la sustituye. Un archivo no: se
    // enlaza con su nombre nuevo, que falla si ya hay algo.
    let ocupado = if es_carpeta(&origen) {
        std::fs::create_dir(&destino)
    } else {
        poner_archivo(&origen, &destino)
    };
    match ocupado {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    if es_carpeta(&origen)
        && let Err(e) = std::fs::rename(&origen, &destino)
    {
        let _ = std::fs::remove_dir(&destino);
        return Err(e.into());
    }
    // Ha cambiado de nombre y de sitio: un enlace que pasaba por el de antes ahora puede dar en lo que haya al lado.
    if es_carpeta(&destino)
        && let Err(e) = destino
            .canonicalize()
            .map_err(Into::into)
            .and_then(|raiz| repasar(&destino, &raiz, false))
    {
        let _ = std::fs::remove_dir_all(&destino);
        return Err(e);
    }
    Ok(Some(Salida {
        ruta: destino,
        danados,
    }))
}

/// Pone un archivo en un nombre libre. En exFAT no hay enlaces, y entonces se mueve.
fn poner_archivo(de: &Path, a: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(de, a) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            if a.symlink_metadata().is_ok() {
                return Err(std::io::ErrorKind::AlreadyExists.into());
            }
            std::fs::rename(de, a)
        }
        otro => otro,
    }
}

/// Un nombre con algo detrás, recortado si hace falta para que el disco lo admita.
fn con_final(base: &str, fin: &str) -> String {
    /// Lo que mide como mucho un nombre, en bytes.
    const LARGO: usize = 255;
    let cabe = LARGO.saturating_sub(fin.len());
    format!("{}{fin}", &base[..base.floor_char_boundary(cabe)])
}

/// Le pone a lo que ha salido roto un nombre que lo diga: una película a medias se ve en parte.
fn senalar(dentro: &Path, roto: &str) {
    let suya: PathBuf = Path::new(roto)
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .collect();
    let ruta = dentro.join(suya);
    if !ruta.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return;
    }
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let extension = ruta
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let nombre = con_final(&base, &tf!(" (dañado){extension}"));
    let _ = std::fs::rename(&ruta, ruta.with_file_name(nombre));
}

fn es_carpeta(ruta: &Path) -> bool {
    ruta.symlink_metadata().is_ok_and(|m| m.is_dir())
}

/// Quita lo que no sea archivo o carpeta, los enlaces que salen fuera y los permisos de ejecución.
/// Dentro de un programa de macOS se conservan los permisos: sin ellos no abre, y Gatekeeper lo
/// comprueba igual.
pub(crate) fn repasar(carpeta: &Path, raiz: &Path, en_programa: bool) -> Result<()> {
    for entrada in std::fs::read_dir(carpeta)? {
        let ruta = entrada?.path();
        let tipo = ruta.symlink_metadata()?.file_type();
        if tipo.is_dir() {
            let programa = en_programa || undaload_sistema::es_app(&ruta);
            repasar(&ruta, raiz, programa)?;
        } else if tipo.is_symlink() {
            let absoluto = std::fs::read_link(&ruta)?.is_absolute();
            if absoluto || !ruta.canonicalize().is_ok_and(|r| r.starts_with(raiz)) {
                std::fs::remove_file(&ruta)?;
            }
        } else if tipo.is_file() {
            if !en_programa {
                quitar_ejecucion(&ruta)?;
            }
        } else {
            std::fs::remove_file(&ruta)?;
        }
    }
    Ok(())
}

/// Marca todo como descargado de Internet, que es lo que hace que macOS lo compruebe al abrirlo.
pub(crate) fn marcar(carpeta: &Path) -> Result<()> {
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let valor = format!("0083;{epoch:x};undaload");
    marcar_con(carpeta, valor.as_bytes()).map_err(|e| {
        undaload_sistema::diario::anotar("comprimidos", format_args!("cuarentena: {e}"));
        "no se pudo marcar lo descomprimido como descargado".into()
    })
}

fn marcar_con(ruta: &Path, valor: &[u8]) -> std::io::Result<()> {
    let nombre = std::ffi::CString::new(ruta.as_os_str().as_bytes())?;
    // SAFETY: las dos cadenas acaban en cero, el valor mide lo que se dice y todo vive durante la llamada. De un
    // enlace se marca él, y no a dónde lleva.
    let fin = unsafe {
        libc::setxattr(
            nombre.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            valor.as_ptr().cast(),
            valor.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if fin != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if !es_carpeta(ruta) {
        return Ok(());
    }
    // Se mira antes de marcar nada: en exFAT la marca de cada uno se guarda en otro archivo, `._nombre`, que
    // aparece a su lado y no admite marcas.
    let dentro: Vec<PathBuf> = std::fs::read_dir(ruta)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<_>>()?;
    for suyo in &dentro {
        if !es_la_ficha_de_otro(suyo) {
            marcar_con(suyo, valor)?;
        }
    }
    Ok(())
}

/// ¿Es el `._nombre` en el que macOS guarda lo que un disco no sabe apuntar de `nombre`?
fn es_la_ficha_de_otro(ruta: &Path) -> bool {
    ruta.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("._"))
        .is_some_and(|n| ruta.with_file_name(n).symlink_metadata().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    struct Banco(PathBuf);

    impl Banco {
        fn nuevo(nombre: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "undaload-descomprimir-{nombre}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("bajadas")).expect("banco");
            std::fs::create_dir_all(dir.join("origen")).expect("banco");
            Self(dir)
        }

        fn escribir(&self, ruta: &str, texto: &str) -> PathBuf {
            let ruta = self.0.join("origen").join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
            std::fs::write(&ruta, texto).expect("escribir");
            ruta
        }

        fn empaquetar(&self, nombre: &str, que: &[&str]) -> PathBuf {
            let destino = self.0.join("bajadas").join(nombre);
            let fin = Command::new("tar")
                .args(["-a", "-c", "-f"])
                .arg(&destino)
                .args(que)
                .current_dir(self.0.join("origen"))
                .status()
                .expect("tar");
            assert!(fin.success());
            destino
        }

        /// Lo que hay en la carpeta de descargas, sin contar los comprimidos.
        fn quedan(&self) -> usize {
            std::fs::read_dir(self.0.join("bajadas"))
                .expect("listar")
                .flatten()
                .filter(|e| e.path().is_dir())
                .count()
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reconoce_los_que_sabe_abrir() {
        for (nombre, base) in [
            ("Libro.ZIP", Some("Libro")),
            ("datos.v2.tar.gz", Some("datos.v2")),
            ("copia.7z", Some("copia")),
            ("serie.part01.rar", Some("serie")),
            ("serie.r07", Some("serie")),
            ("copia.7z.002", Some("copia")),
            ("peli.mkv.001", Some("peli.mkv")),
            ("foto.tif.gz", Some("foto.tif")),
            ("part.rar", Some("part")),
            (".zip", None),
            ("...zip", None),
            ("novela.epub", None),
            ("vídeo.mkv", None),
        ] {
            assert_eq!(
                sin_extension(Path::new(nombre)).as_deref(),
                base,
                "{nombre}"
            );
        }
    }

    #[test]
    fn todo_lo_que_se_abre_lo_abre_antes_el_analisis() {
        for extension in EXTENSIONES {
            let ruta = PathBuf::from(format!("a{extension}"));
            assert!(
                crate::politica::TipoArchivo::de(&ruta).scan_miembros(),
                "{extension}"
            );
        }
    }

    /// Un programa abre igual se escriba como se escriba, y macOS lo revisa igual: a los dos, la misma marca y los mismos
    /// permisos, y al que solo lo parece, ninguno.
    #[test]
    fn un_programa_con_su_extension_en_mayusculas_sale_como_los_demas() {
        let b = Banco::nuevo("mayusculas");
        for suya in [
            "Faro.app",
            "Otro Faro.APP",
            "Tercero.App",
            "Faro.apps",
            "app",
        ] {
            for (dentro, modo) in [
                ("Contents/MacOS/Faro", 0o755),
                ("Contents/Info.plist", 0o644),
            ] {
                let ruta = b.escribir(&format!("Faros/{suya}/{dentro}"), "#!/bin/sh\necho hola\n");
                std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(modo))
                    .expect("chmod");
            }
        }
        let zip = b.empaquetar("Faros.zip", &["Faros"]);
        let fin = descomprimir(&zip, &mut Cupo::default(), Como::default())
            .expect("descomprimir")
            .expect("nuevo")
            .ruta;
        let cuarentena = crate::cuarentena::Cuarentena::nueva(&b.0);
        for (suya, abre) in [
            ("Faro.app", true),
            ("Otro Faro.APP", true),
            ("Tercero.App", true),
            ("Faro.apps", false),
            ("app", false),
        ] {
            let programa = fin.join(suya).join("Contents/MacOS/Faro");
            let modo = programa.metadata().expect(suya).permissions().mode();
            assert_eq!(modo & 0o111 != 0, abre, "{suya}: {modo:o}");
            for marcado in [
                fin.join(suya),
                programa,
                fin.join(suya).join("Contents/Info.plist"),
            ] {
                let marca = cuarentena
                    .marca(&marcado)
                    .expect("leer")
                    .unwrap_or_default();
                assert!(marca.starts_with("0083;"), "{}: {marca}", marcado.display());
            }
            if abre {
                let tipo = crate::politica::TipoArchivo::de(Path::new(suya));
                assert!(tipo.alto_riesgo(), "{suya}: se avisa igual");
            }
        }
    }

    #[test]
    fn descomprime_al_lado_marca_todo_y_no_repite() {
        let b = Banco::nuevo("normal");
        let guion = b.escribir("Colección/guion.sh", "echo hola");
        std::fs::set_permissions(&guion, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        b.escribir("Colección/fotos/a.txt", "a");
        let zip = b.empaquetar("Mi colección.zip", &["Colección"]);

        let fin = descomprimir(&zip, &mut Cupo::default(), Como::default())
            .expect("descomprimir")
            .expect("nuevo");
        let fin = fin.ruta;
        assert_eq!(fin, b.0.join("bajadas/Mi colección"));
        // Sin una carpeta dentro de otra.
        let guion = fin.join("guion.sh");
        assert_eq!(std::fs::read_to_string(&guion).expect("leer"), "echo hola");
        let modo = guion.metadata().expect("meta").permissions().mode();
        assert_eq!(modo & 0o111, 0);
        let marca = crate::cuarentena::Cuarentena::nueva(&b.0)
            .marca(&fin.join("fotos/a.txt"))
            .expect("marca");
        assert!(marca.is_some_and(|m| m.ends_with(";undaload")));
        assert!(zip.is_file(), "el original sigue");
        assert_eq!(b.quedan(), 1);

        std::fs::write(fin.join("nota.txt"), "mía").expect("nota");
        assert!(
            descomprimir(&zip, &mut Cupo::default(), Como::default())
                .expect("otra vez")
                .is_none()
        );
        assert!(fin.join("nota.txt").is_file());
        assert_eq!(comprimidos(&b.0.join("bajadas")), [zip]);
    }

    #[test]
    fn quita_los_enlaces_que_salen_y_conserva_los_de_dentro() {
        let b = Banco::nuevo("enlaces");
        b.escribir("a.txt", "a");
        let origen = b.0.join("origen");
        std::os::unix::fs::symlink("/etc/passwd", origen.join("fuera")).expect("enlace");
        std::os::unix::fs::symlink("../../../..", origen.join("arriba")).expect("enlace");
        std::os::unix::fs::symlink("a.txt", origen.join("dentro")).expect("enlace");
        // Mientras se saca, su carpeta se llama «contenido»; después, daría en la descarga de al lado.
        std::os::unix::fs::symlink("../contenido/a.txt", origen.join("vecino")).expect("enlace");
        let vecina = b.0.join("bajadas/contenido");
        std::fs::create_dir_all(&vecina).expect("vecina");
        std::fs::write(vecina.join("a.txt"), "ajeno").expect("ajeno");
        let todos = ["a.txt", "fuera", "arriba", "dentro", "vecino"];
        let tar = b.empaquetar("x.tar.gz", &todos);
        let fin = descomprimir(&tar, &mut Cupo::default(), Como::default())
            .expect("descomprimir")
            .expect("nuevo")
            .ruta;
        assert!(fin.join("fuera").symlink_metadata().is_err());
        assert!(fin.join("arriba").symlink_metadata().is_err());
        assert!(fin.join("vecino").symlink_metadata().is_err());
        std::fs::remove_dir_all(vecina).expect("quitar");
        assert_eq!(
            std::fs::read_to_string(fin.join("dentro")).expect("leer"),
            "a"
        );
        // Un enlace a un comprimido o a una carpeta con ellos no es de la descarga.
        let ajena = b.0.join("ajena");
        std::fs::create_dir(&ajena).expect("ajena");
        std::fs::rename(&tar, ajena.join("suyo.tar.gz")).expect("mover");
        std::os::unix::fs::symlink(ajena.join("suyo.tar.gz"), &tar).expect("enlace");
        std::os::unix::fs::symlink(&ajena, b.0.join("bajadas/otra")).expect("enlace");
        assert!(comprimidos(&tar).is_empty());
        assert!(comprimidos(&b.0.join("bajadas/otra")).is_empty());
        std::fs::remove_dir_all(&fin).expect("quitar");
        assert!(descomprimir(&tar, &mut Cupo::default(), Como::default()).is_err());
        assert_eq!(b.quedan(), 1, "solo el enlace");
    }

    #[test]
    fn si_falla_o_se_pasa_no_deja_nada() {
        let b = Banco::nuevo("fallos");
        let roto = b.0.join("bajadas/roto.zip");
        std::fs::write(&roto, "esto no es un zip").expect("escribir");
        assert!(descomprimir(&roto, &mut Cupo::default(), Como::default()).is_err());
        b.escribir("uno.txt", "1");
        b.escribir("dos.txt", "2");
        let zip = b.empaquetar("dos.zip", &["uno.txt", "dos.txt"]);
        let limites = LimitesExtraccion {
            max_miembros: 1,
            ..LimitesExtraccion::por_defecto()
        };
        assert!(descomprimir_con(&zip, &mut Cupo::default(), limites, Como::default()).is_err());
        assert_eq!(b.quedan(), 0);
    }
}

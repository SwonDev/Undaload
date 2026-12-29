//! La biblioteca de música: qué canciones hay, qué dicen de sí mismas y cómo cambiarlo sin romper nada.
//!
//! Lo que se recuerda está en `store/musica.rs`. Aquí, además, se escriben las etiquetas: siempre en una copia,
//! que solo ocupa el sitio del original si el sonido sigue siendo el mismo, y con el original guardado para
//! poder volver. Lo que se comparte no se toca nunca: cambiarle un byte lo rompería para los demás.

use std::fs::File;
use std::os::macos::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
pub use undaload_etiquetas::{
    Cambios, DeFuera, Entrada, Etiquetas, Ganancia, Leida, Letra, Verso, escribir_m3u, leer_lista,
};

use crate::convertir::encerrado;
use crate::engine::EngineKind;
use crate::store::Store;
use crate::taller::{self, Taller, Urgencia};
use crate::{Result, dentro};

/// Un audio que la persona tiene.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pieza {
    /// Con qué lo conoce la Biblioteca. No cambia aunque se renombre; cero, si no lo conoce.
    #[serde(default)]
    pub id: i64,
    /// Dónde está.
    pub ruta: PathBuf,
    /// La descarga de la que viene, si viene de una.
    #[serde(default)]
    pub descarga: Option<String>,
    /// Bytes.
    #[serde(default)]
    pub tamano: u64,
    /// Segundos Unix.
    #[serde(default)]
    pub modificado: i64,
}

impl Pieza {
    /// La de un archivo del disco, tal como está ahora.
    #[must_use]
    pub fn de(ruta: &Path, descarga: Option<String>) -> Option<Self> {
        let datos = ruta.symlink_metadata().ok().filter(|d| d.is_file())?;
        Some(Self {
            id: 0,
            ruta: ruta.to_owned(),
            descarga,
            tamano: datos.len(),
            modificado: datos.st_mtime(),
        })
    }
}

/// ¿Está solo en iCloud? Leerlo lo bajaría entero, y mirar la biblioteca no puede llenar el disco.
#[must_use]
pub fn en_la_nube(ruta: &Path) -> bool {
    /// `SF_DATALESS`: el archivo tiene ficha y tamaño, y su contenido no está aquí.
    const SIN_CONTENIDO: u32 = 0x4000_0000;
    ruta.symlink_metadata()
        .is_ok_and(|d| d.st_flags() & SIN_CONTENIDO != 0)
}

/// Lo que ha pasado con un audio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Oida {
    /// Veces que se ha oído casi entera.
    pub veces: u32,
    /// Cuándo fue la última, en segundos Unix.
    pub ultima: i64,
    /// Por dónde iba; cero es el principio.
    pub segundo: f64,
    /// A cuántas veces su velocidad se oye.
    pub velocidad: Option<f64>,
    /// La persona ha dicho que es un audiolibro, o que no.
    pub libro: Option<bool>,
    /// Le gusta. Lo sabe la Biblioteca, y de ella se copia.
    pub favorita: bool,
}

/// Una canción de la biblioteca.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cancion {
    /// El archivo.
    pub pieza: Pieza,
    /// Lo que dice. Nada mientras no se ha leído. La letra no viene: se pide al ponerla.
    pub e: Option<Etiquetas>,
    /// Lo que la persona ha cambiado sin tocar el archivo.
    pub propio: Cambios,
    /// Cuándo se añadió, en segundos Unix.
    pub anadida: i64,
    /// Lo que se ha oído.
    pub oida: Oida,
}

/// En qué orden van las de una lista que se hace sola.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PorQue {
    /// Lo último que ha llegado.
    #[default]
    Recientes,
    /// Lo que más se oye.
    MasOidas,
    /// Lo que hace más que no se oye.
    Olvidadas,
    /// Por artista, disco y número.
    Artista,
}

/// Qué lleva una lista que se hace sola. Lo que no se dice da igual.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglas {
    /// Artista o parte de su nombre.
    pub artista: String,
    /// Género o parte de su nombre.
    pub genero: String,
    /// Desde qué año.
    pub desde: Option<u16>,
    /// Hasta qué año.
    pub hasta: Option<u16>,
    /// Solo las favoritas.
    pub favoritas: bool,
    /// Solo las que no se han oído.
    pub sin_oir: bool,
    /// Oídas al menos estas veces.
    pub oidas: u32,
    /// Llegadas en los últimos días; cero, siempre.
    pub dias: u32,
    /// En qué orden.
    pub orden: PorQue,
    /// Cuántas como mucho; cero, todas.
    pub tope: u32,
}

/// Una lista de la persona.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lista {
    /// Con qué se reconoce.
    pub id: i64,
    /// Cómo se llama.
    pub nombre: String,
    /// Si se hace sola, con qué.
    pub reglas: Option<Reglas>,
    /// Lo que se ha puesto en ella, en su orden.
    pub rutas: Vec<PathBuf>,
}

/// Qué se ha hecho con unas etiquetas nuevas.
#[derive(Clone, Debug, PartialEq)]
pub enum Etiquetado {
    /// Están en el archivo.
    Escrito(Box<Vuelta>),
    /// El archivo se comparte: el cambio solo se ve aquí.
    SoloAqui,
}

/// Cómo dejar un archivo como estaba.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vuelta {
    /// Dónde está.
    pub ruta: PathBuf,
    /// El original, si cabía guardarlo.
    guardado: Option<PathBuf>,
    /// Cómo quedó al cambiarlo: si después lo ha tocado otro, no se pisa.
    tamano: u64,
    modificado: i64,
    /// Lo que decía antes.
    decia: Cambios,
    /// Cómo es ahora.
    pub e: Etiquetas,
}

/// ¿Lo está compartiendo algún motor, o puede volver a compartirlo?
///
/// # Errors
/// Si no se puede leer la base.
pub fn se_comparte(store: &Store, ruta: &Path) -> Result<bool> {
    Ok(store.listar()?.into_iter().any(|d| {
        matches!(d.motor, EngineKind::Rqbit | EngineKind::Amule)
            && d.ruta.is_some_and(|suya| ruta.starts_with(suya))
    }))
}

/// Cambia las etiquetas de un audio. `ffmpeg`, si está, comprueba que el sonido no ha cambiado. En
/// `originales` se guarda el de antes.
///
/// # Errors
/// Si no se puede escribir en su carpeta, el archivo no se entiende o lo que sale no suena igual. Entonces
/// el original sigue como estaba.
pub async fn etiquetar(
    store: &Store,
    taller: &Taller,
    ffmpeg: Option<&Path>,
    ruta: &Path,
    cambios: &Cambios,
    originales: &Path,
) -> Result<Etiquetado> {
    if se_comparte(store, ruta)? {
        return Ok(Etiquetado::SoloAqui);
    }
    let (origen, taller) = (ruta.to_owned(), taller.clone());
    let nuevos = cambios.clone();
    let hecha =
        tokio::task::spawn_blocking(move || escribir_en_copia(&taller, &origen, &nuevos)).await??;
    if let Some(ffmpeg) = ffmpeg {
        let (antes, ahora) =
            tokio::try_join!(sonido_de(ffmpeg, ruta), sonido_de(ffmpeg, &hecha.copia.0))?;
        if antes != ahora {
            return Err(
                "al escribirlas cambiaba el sonido: el archivo se ha dejado como estaba".into(),
            );
        }
    }
    let (ruta, originales) = (ruta.to_owned(), originales.to_owned());
    let vuelta = tokio::task::spawn_blocking(move || poner(hecha, &ruta, &originales)).await??;
    Ok(Etiquetado::Escrito(Box::new(vuelta)))
}

/// Un archivo de trabajo, que se va si no llega a su sitio.
struct Copia(PathBuf);

impl Drop for Copia {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Hecha {
    copia: Copia,
    /// Lo que medía y cuándo cambió el original al copiarlo.
    era: (u64, i64),
    antes: Etiquetas,
    e: Etiquetas,
}

fn senas(ruta: &Path) -> std::io::Result<(u64, i64)> {
    let datos = ruta.symlink_metadata()?;
    Ok((
        datos.len(),
        datos.st_mtime_nsec() + datos.st_mtime() * 1_000_000_000,
    ))
}

fn escribir_en_copia(taller: &Taller, ruta: &Path, cambios: &Cambios) -> Result<Hecha> {
    let original = dentro::abrir_suelto(ruta)?;
    let era = senas(ruta)?;
    let carpeta = ruta.parent().ok_or("no tiene carpeta")?;
    let copia = Copia(carpeta.join(format!(
        ".undaload-etiquetas-{}",
        crate::emision::token_aleatorio()?
    )));
    match dentro::clonar(&original, &copia.0) {
        Ok(()) => {}
        Err(e) if e.raw_os_error() == Some(libc::ENOTSUP) => {
            std::fs::copy(ruta, &copia.0).map_err(|e| crate::fallos::causa(&e))?;
        }
        Err(e) => return Err(crate::fallos::causa(&e).into()),
    }
    let doc = taller.abrir(original);
    let antes = doc.cancion(Urgencia::Pronto).esperar()?;
    let abierta = File::options()
        .read(true)
        .write(true)
        .open(&copia.0)
        .map_err(|e| crate::fallos::causa(&e))?;
    let e = doc.etiquetar(cambios.clone(), abierta).esperar()?;
    let igual = e.formato == antes.formato && (e.duracion - antes.duracion).abs() < 0.1;
    if !igual {
        return Err("al escribirlas cambiaba el archivo: se ha dejado como estaba".into());
    }
    Ok(Hecha {
        copia,
        era,
        antes,
        e,
    })
}

/// La huella de lo que suena, sin lo que dice.
async fn sonido_de(ffmpeg: &Path, ruta: &Path) -> Result<String> {
    let ruta = ruta.to_owned();
    let archivo = tokio::task::spawn_blocking(move || dentro::abrir_suelto(&ruta)).await??;
    let mirar = encerrado(ffmpeg, archivo, None)?
        .args([
            "-loglevel",
            "error",
            "-i",
            "fd:",
            "-map",
            "0:a:0",
            "-c",
            "copy",
        ])
        .args(["-f", "md5", "pipe:1"])
        .stderr(Stdio::null())
        .output();
    let salida = tokio::time::timeout(Duration::from_secs(120), mirar)
        .await
        .map_err(|_| "tarda demasiado en comprobarse")??;
    let huella = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    if salida.status.success() && huella.starts_with("MD5=") {
        Ok(huella)
    } else {
        Err("no se pudo comprobar el sonido".into())
    }
}

fn decia(e: &Etiquetas) -> Cambios {
    let texto = |t: &Option<String>| Some(t.clone().unwrap_or_default());
    let numero = |n: Option<u32>| Some(n.map(|n| n.to_string()).unwrap_or_default());
    Cambios {
        titulo: texto(&e.titulo),
        artista: texto(&e.artista),
        album: texto(&e.album),
        artista_album: texto(&e.artista_album),
        genero: texto(&e.genero),
        ano: numero(e.ano.map(u32::from)),
        pista: numero(e.pista),
        disco: numero(e.disco),
        letra: texto(&e.letra),
    }
}

/// Cambia una ruta por otra de golpe: ninguna de las dos deja de estar en ningún momento.
fn cambiar(una: &Path, otra: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;
    let (a, b) = (
        CString::new(una.as_os_str().as_bytes())?,
        CString::new(otra.as_os_str().as_bytes())?,
    );
    // SAFETY: las dos cadenas acaban en cero y viven durante la llamada.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Si entre tanto lo ha cambiado otro programa, lo suyo manda.
fn sigue_igual(hecha: &Hecha, ruta: &Path) -> Result<()> {
    if senas(ruta)? == hecha.era {
        Ok(())
    } else {
        Err("ha cambiado mientras tanto: prueba otra vez".into())
    }
}

fn poner(hecha: Hecha, ruta: &Path, originales: &Path) -> Result<Vuelta> {
    sigue_igual(&hecha, ruta)?;
    let guardado = match cambiar(&hecha.copia.0, ruta) {
        // Lo que queda con el nombre de la copia es el original.
        Ok(()) => guardar_original(&hecha.copia.0, originales),
        // Un disco que no sabe hacerlo de golpe por los dos lados: solo por uno, y se vuelve escribiendo.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => {
            std::fs::rename(&hecha.copia.0, ruta).map_err(|e| crate::fallos::causa(&e))?;
            None
        }
        Err(e) => return Err(crate::fallos::causa(&e).into()),
    };
    let (tamano, modificado) = senas(ruta)?;
    Ok(Vuelta {
        ruta: ruta.to_owned(),
        guardado,
        tamano,
        modificado,
        decia: decia(&hecha.antes),
        e: hecha.e,
    })
}

/// Se lo lleva a la carpeta de la app, si está en el mismo disco.
fn guardar_original(suelto: &Path, originales: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(originales).ok()?;
    let destino = originales.join(crate::emision::token_aleatorio().ok()?);
    std::fs::rename(suelto, &destino).ok()?;
    Some(destino)
}

/// Deja un archivo como estaba antes de cambiar sus etiquetas.
///
/// # Errors
/// Si ya no está, si ahora se comparte, o si lo ha cambiado otro programa y no se puede escribir. Entonces se
/// queda como está.
pub async fn devolver(store: &Store, taller: &Taller, vuelta: Vuelta) -> Result<Etiquetas> {
    // Ha podido empezar a compartirse después de cambiarlo.
    if se_comparte(store, &vuelta.ruta)? {
        return Err("se está compartiendo, y cambiarlo lo rompería".into());
    }
    let taller = taller.clone();
    tokio::task::spawn_blocking(move || {
        let ahora = senas(&vuelta.ruta).map_err(|e| crate::fallos::causa(&e))?;
        let intacto = ahora == (vuelta.tamano, vuelta.modificado);
        if let Some(original) = vuelta.guardado.as_ref().filter(|g| intacto && g.is_file())
            && cambiar(original, &vuelta.ruta).is_ok()
        {
            // Lo que queda guardado es lo que se quería quitar.
            let _ = std::fs::remove_file(original);
            let doc = taller::abrir(&taller, &vuelta.ruta)?;
            return Ok(doc.cancion(Urgencia::Pronto).esperar()?);
        }
        let hecha = escribir_en_copia(&taller, &vuelta.ruta, &vuelta.decia)?;
        sigue_igual(&hecha, &vuelta.ruta)?;
        std::fs::rename(&hecha.copia.0, &vuelta.ruta).map_err(|e| crate::fallos::causa(&e))?;
        Ok(hecha.e)
    })
    .await?
}

/// Borra los originales guardados que ya no puede pedir nadie.
pub fn limpiar_originales(originales: &Path, vivos: &[Vuelta]) {
    for e in std::fs::read_dir(originales)
        .into_iter()
        .flatten()
        .flatten()
    {
        let ruta = e.path();
        if !vivos.iter().any(|v| v.guardado.as_ref() == Some(&ruta)) {
            let _ = std::fs::remove_file(ruta);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// El original que aún se puede pedir no se borra: es lo único que devuelve la canción a como estaba.
    #[test]
    fn solo_se_borran_los_originales_que_ya_no_se_pueden_pedir() {
        let c = std::env::temp_dir().join(format!("undaload-originales-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        for n in ["uno", "dos", "tres"] {
            std::fs::write(c.join(n), n).expect("escribir");
        }
        let vuelta = |guardado: Option<PathBuf>| Vuelta {
            ruta: "/x/a.mp3".into(),
            guardado,
            tamano: 0,
            modificado: 0,
            decia: Cambios::default(),
            e: Etiquetas::default(),
        };
        limpiar_originales(&c, &[vuelta(Some(c.join("dos"))), vuelta(None)]);
        let hay: Vec<_> = std::fs::read_dir(&c).expect("listar").flatten().collect();
        assert_eq!(hay.len(), 1);
        assert_eq!(hay[0].path(), c.join("dos"));
        let _ = std::fs::remove_dir_all(&c);
    }

    /// Un archivo cambiado en su copia, sin pasar por el taller.
    fn hecha(ruta: &Path, nuevo: &[u8]) -> Hecha {
        let copia = Copia(ruta.with_file_name(".undaload-etiquetas-prueba"));
        std::fs::write(&copia.0, nuevo).expect("copia");
        Hecha {
            copia,
            era: senas(ruta).expect("señas"),
            antes: Etiquetas::default(),
            e: Etiquetas::default(),
        }
    }

    fn carpeta(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        c
    }

    #[test]
    fn al_cambiarlo_se_guarda_el_original_byte_a_byte() {
        let c = carpeta("musica-poner");
        let (ruta, originales) = (c.join("a.mp3"), c.join("originales"));
        std::fs::write(&ruta, b"el original").expect("escribir");
        let v = poner(hecha(&ruta, b"el cambiado"), &ruta, &originales).expect("poner");
        assert_eq!(std::fs::read(&ruta).expect("leer"), b"el cambiado");
        let guardado = v.guardado.expect("mismo disco");
        assert!(guardado.starts_with(&originales));
        assert_eq!(std::fs::read(guardado).expect("leer"), b"el original");
        assert!(!c.join(".undaload-etiquetas-prueba").exists());
        let _ = std::fs::remove_dir_all(&c);
    }

    #[test]
    fn lo_que_otro_programa_cambia_mientras_tanto_no_se_pisa() {
        let c = carpeta("musica-pisar");
        let (ruta, originales) = (c.join("a.mp3"), c.join("originales"));
        std::fs::write(&ruta, b"el original").expect("escribir");
        let h = hecha(&ruta, b"el cambiado");
        std::fs::write(&ruta, b"lo que ha puesto otro").expect("escribir");
        assert!(poner(h, &ruta, &originales).is_err());
        assert_eq!(
            std::fs::read(&ruta).expect("leer"),
            b"lo que ha puesto otro"
        );
        assert!(!originales.exists());
        assert!(!c.join(".undaload-etiquetas-prueba").exists());
        let _ = std::fs::remove_dir_all(&c);
    }
}

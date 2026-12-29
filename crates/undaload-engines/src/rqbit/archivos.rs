use super::*;

/// Lee un archivo `.torrent` comprobando que no supere los 16 MiB.
pub(crate) async fn leer_torrent_seguro(ruta: &Path) -> Result<Vec<u8>> {
    let meta = tokio::fs::metadata(ruta).await.map_err(|e| {
        format!(
            "no se pudo leer el archivo .torrent {}: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
    })?;
    if !meta.is_file() {
        return Err(format!("no es un archivo .torrent válido: {}", ruta.display()).into());
    }
    if meta.len() > MAX_TAMANO_TORRENT {
        return Err("el archivo .torrent pasa de 16 MB, lo máximo que se admite".into());
    }
    let capacidad = usize::try_from(meta.len())
        .map_err(|_| "el archivo .torrent pasa de 16 MB, lo máximo que se admite")?;
    let archivo = tokio::fs::File::open(ruta).await.map_err(|e| {
        format!(
            "no se pudo abrir {}: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
    })?;
    let mut lector = archivo.take(MAX_TAMANO_TORRENT + 1);
    let mut bytes = Vec::with_capacity(capacidad);
    lector.read_to_end(&mut bytes).await.map_err(|e| {
        format!(
            "no se pudo leer {}: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
    })?;
    if bytes.len() as u64 > MAX_TAMANO_TORRENT {
        return Err("el archivo .torrent pasa de 16 MB, lo máximo que se admite".into());
    }
    Ok(bytes)
}

/// Nombre y archivos de un torrent tal como los nombra el motor en el disco.
pub(crate) struct Contenido {
    pub(crate) nombre: Option<String>,
    /// Rutas dentro de la carpeta del torrent, sin los archivos de relleno.
    pub(crate) archivos: Vec<PathBuf>,
    /// El número de cada uno en el torrent, contando los de relleno.
    numeros: Vec<usize>,
    /// Lo que ocupa cada uno.
    pub(crate) tamanos: Vec<u64>,
    /// Lo que ocupan.
    pub(crate) tamano: u64,
    /// Si el motor le da una carpeta propia.
    con_carpeta: bool,
}

impl Contenido {
    pub(crate) fn leer(info: &TorrentMetaV1Info<ByteBuf<'_>>, reglas: NameRules) -> Result<Self> {
        Self::leer_con(info, reglas, &Renombres::new())
    }

    /// Como [`Self::leer`], con los nombres que la persona ha puesto dentro.
    pub(super) fn leer_con(
        info: &TorrentMetaV1Info<ByteBuf<'_>>,
        reglas: NameRules,
        renombres: &Renombres,
    ) -> Result<Self> {
        let info = info.clone().validate_with(reglas).map_err(|e| {
            format!(
                "el archivo .torrent no es válido: {}",
                crate::fallos::causa(&e)
            )
        })?;
        Ok(Self {
            nombre: info.name().map(|n| n.into_owned()),
            archivos: info
                .iter_file_details()
                .enumerate()
                .filter(|(_, f)| !f.attrs().padding)
                .map(|(i, f)| {
                    renombres
                        .get(&i)
                        .cloned()
                        .unwrap_or_else(|| f.filename.to_pathbuf())
                })
                .collect(),
            numeros: info
                .iter_file_details()
                .enumerate()
                .filter(|(_, f)| !f.attrs().padding)
                .map(|(i, _)| i)
                .collect(),
            tamanos: info
                .iter_file_details()
                .filter(|f| !f.attrs().padding)
                .map(|f| f.len)
                .collect(),
            tamano: info
                .iter_file_details()
                .filter(|f| !f.attrs().padding)
                .fold(0, |t: u64, f| t.saturating_add(f.len)),
            con_carpeta: info.iter_file_details().nth(1).is_some(),
        })
    }

    /// Los archivos con su número, que no es su sitio en la lista si hay relleno.
    pub(crate) fn numerados(&self) -> Vec<(usize, PathBuf)> {
        self.numeros
            .iter()
            .copied()
            .zip(self.archivos.iter().cloned())
            .collect()
    }

    /// ¿Se le puede cambiar el nombre a su carpeta? A un archivo suelto no.
    pub(crate) fn renombrable(&self) -> bool {
        self.archivos.len() > 1
    }

    /// Dónde los deja el motor si se guardan en `base` sin elegir carpeta.
    pub(super) fn carpeta_en(&self, base: &Path) -> PathBuf {
        match &self.nombre {
            Some(nombre) if self.con_carpeta => base.join(nombre),
            _ => base.to_path_buf(),
        }
    }

    pub(super) fn alguno_en(&self, carpeta: &Path) -> bool {
        self.archivos.iter().any(|a| carpeta.join(a).exists())
    }
}

/// De quién es un torrent que se da de alta.
#[derive(Clone, Copy)]
pub(super) enum Procedencia<'a> {
    Nuevo,
    /// Ya estaba en la lista, quizá en una carpeta a la que la persona puso nombre.
    Nuestro(Option<&'a str>),
}

/// Con qué reglas se nombraron los archivos de un torrent nuestro que ya está en el disco. Hasta
/// librqbit 9.1.0 no se miraban los campos `*.utf-8`; leído con las de ahora, uno de entonces no
/// encontraría sus archivos y se bajaría otra vez.
pub(super) fn reglas_en_disco(
    info: &TorrentMetaV1Info<ByteBuf<'_>>,
    base: &Path,
    destino: Option<&Path>,
    suya: Procedencia<'_>,
    renombres: &Renombres,
) -> NameRules {
    let hay = |reglas| {
        Contenido::leer_con(info, reglas, renombres).is_ok_and(|c| {
            c.alguno_en(&match destino {
                Some(d) => carpeta_propia(d, &c, suya),
                None => c.carpeta_en(base),
            })
        })
    };
    if !hay(NameRules::Utf8) && hay(NameRules::Legacy) {
        NameRules::Legacy
    } else {
        NameRules::Utf8
    }
}

/// Dónde van los archivos de un torrent al guardarlo en `destino`: uno solo, suelto; varios, en una
/// carpeta con su nombre. Al recuperar uno que ya era nuestro se respeta donde esté.
pub(super) fn carpeta_propia(
    destino: &Path,
    contenido: &Contenido,
    suya: Procedencia<'_>,
) -> PathBuf {
    if !contenido.con_carpeta {
        return destino.to_path_buf();
    }
    let del_torrent = contenido.nombre.as_deref().unwrap_or_default();
    let nombre = sanitizar_nombre_carpeta(del_torrent);
    if let Procedencia::Nuestro(puesto) = suya {
        let ya_es_la_suya = match puesto {
            Some(puesto) => destino.file_name().is_some_and(|n| *n == *puesto),
            None => es_su_carpeta(destino, del_torrent),
        };
        if ya_es_la_suya || contenido.alguno_en(destino) {
            return destino.to_path_buf();
        }
    }
    destino.join(nombre)
}

pub(super) async fn guardar_torrent_seguro(
    sesion_dir: &Path,
    infohash: &str,
    bytes: &[u8],
) -> Result<PathBuf> {
    for numero in 1..=10_000u32 {
        let nombre = if numero == 1 {
            format!("{infohash}.torrent")
        } else {
            format!("{infohash}-{numero}.torrent")
        };
        let ruta = sesion_dir.join(nombre);
        let mut archivo = match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&ruta)
            .await
        {
            Ok(archivo) => archivo,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "no se pudo guardar el .torrent en {}: {}",
                    ruta.display(),
                    crate::fallos::causa(&error)
                )
                .into());
            }
        };

        if let Err(error) = archivo.write_all(bytes).await {
            drop(archivo);
            let _ = tokio::fs::remove_file(&ruta).await;
            return Err(format!(
                "no se pudo guardar el .torrent en {}: {}",
                ruta.display(),
                crate::fallos::causa(&error)
            )
            .into());
        }
        if let Err(error) = archivo.flush().await {
            drop(archivo);
            let _ = tokio::fs::remove_file(&ruta).await;
            return Err(format!(
                "no se pudo guardar el .torrent en {}: {}",
                ruta.display(),
                crate::fallos::causa(&error)
            )
            .into());
        }
        return Ok(ruta);
    }
    Err("no se encontró un nombre libre para guardar el .torrent".into())
}

pub(crate) fn subcarpeta_unica(base: &Path, nombre: &str) -> Result<PathBuf> {
    let limpio = sanitizar_nombre_carpeta(nombre);
    let candidato = base.join(&limpio);
    if !candidato.exists() {
        std::fs::create_dir_all(&candidato)?;
        return Ok(candidato);
    }
    for numero in 2..=10_000u32 {
        let candidato = base.join(format!("{limpio} ({numero})"));
        if !candidato.exists() {
            std::fs::create_dir_all(&candidato)?;
            return Ok(candidato);
        }
    }
    Err("no se encontró un nombre de subcarpeta libre".into())
}

/// ¿Es la carpeta que se le hizo a un torrent que se llama así? O lleva su nombre o el de su obra.
pub(crate) fn es_su_carpeta(carpeta: &Path, nombre: &str) -> bool {
    lleva_el_nombre(carpeta, nombre)
        || renombrar::carpeta_de_obra(nombre).is_some_and(|obra| lleva_el_nombre(carpeta, &obra))
}

/// La carpeta de su obra en `base`, si sus archivos están ahí y no en la que llevaría su nombre.
pub(super) fn la_de_su_obra(info: &TorrentMetaV1Info<ByteBuf<'_>>, base: &Path) -> Option<PathBuf> {
    let contenido = Contenido::leer(info, NameRules::default()).ok()?;
    let obra = base.join(renombrar::carpeta_de_obra(contenido.nombre.as_deref()?)?);
    let hay = contenido.alguno_en(&obra) && !contenido.alguno_en(&contenido.carpeta_en(base));
    hay.then_some(obra)
}

/// ¿Hay en la carpeta algo que no es de un torrent con esos archivos? Así se llaman también las que hace la persona
/// para sus películas. Los subtítulos que se dejan junto al vídeo y el recibo no cuentan.
pub(super) fn con_algo_ajeno(carpeta: &Path, suyos: &[PathBuf]) -> bool {
    let suyo = |nombre: &str| {
        nombre.starts_with('.')
            || nombre.ends_with(".recibo.txt")
            || suyos.iter().any(|ruta| {
                ruta.iter()
                    .next()
                    .is_some_and(|primero| *primero == *nombre)
                    || ruta
                        .file_stem()
                        .and_then(|t| nombre.strip_prefix(t.to_str()?))
                        .is_some_and(|resto| resto.starts_with('.'))
            })
    };
    let Ok(hay) = std::fs::read_dir(carpeta) else {
        return false;
    };
    hay.flatten()
        .any(|e| !e.file_name().to_str().is_some_and(suyo))
}

/// ¿Se llama la carpeta como el torrent? Con « (2)» y siguientes cuando el nombre ya estaba cogido.
pub(super) fn lleva_el_nombre(carpeta: &Path, nombre: &str) -> bool {
    let Some(carpeta) = carpeta.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let limpio = sanitizar_nombre_carpeta(nombre);
    carpeta.strip_prefix(&limpio).is_some_and(|resto| {
        resto.is_empty()
            || resto
                .strip_prefix(" (")
                .and_then(|r| r.strip_suffix(')'))
                .is_some_and(|n| n.parse::<u32>().is_ok())
    })
}

pub(super) fn sanitizar_nombre_carpeta(nombre: &str) -> String {
    crate::directa::sanear_nombre(nombre)
}

/// Archivos de un torrent que cambian de carpeta.
#[derive(Clone)]
pub(super) struct Traslado {
    pub(super) de: PathBuf,
    pub(super) a: PathBuf,
    pub(super) relativas: Vec<PathBuf>,
}

pub(super) struct Movido {
    relativa: PathBuf,
    /// Entre discos el original sigue en su sitio hasta comprobar la copia.
    pub(super) copiado: bool,
}

/// Dos rutas están en el mismo disco, así que un `rename` basta.
pub(super) fn mismo_dispositivo(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((a.metadata(), b.metadata()), (Ok(a), Ok(b)) if a.dev() == b.dev())
}

impl Traslado {
    pub(super) fn llevar(&self, marcha: Option<&Marcha>) -> Result<Vec<Movido>> {
        let mut movidos = Vec::new();
        for relativa in &self.relativas {
            let origen = self.de.join(relativa);
            // Lo que aún no se ha bajado no existe; un enlace simbólico no es nuestro.
            if !origen.symlink_metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            match mover_archivo(&origen, &self.a.join(relativa), marcha) {
                Ok(copiado) => movidos.push(Movido {
                    relativa: relativa.clone(),
                    copiado,
                }),
                Err(error) => {
                    self.deshacer(&movidos);
                    // La carpeta del que ha fallado ya estaba hecha.
                    let fallido = Movido {
                        relativa: relativa.clone(),
                        copiado: false,
                    };
                    quitar_carpetas_vacias(&self.a, &[fallido]);
                    if marcha.is_some_and(Marcha::parada) {
                        return Err(DEJADO.into());
                    }
                    return Err(format!(
                        "no se pudo mover «{}»: {}",
                        relativa.display(),
                        crate::fallos::causa(&error)
                    )
                    .into());
                }
            }
        }
        Ok(movidos)
    }

    pub(super) fn deshacer(&self, movidos: &[Movido]) {
        for m in movidos {
            let destino = self.a.join(&m.relativa);
            if m.copiado {
                let _ = std::fs::remove_file(&destino);
            } else {
                let _ = std::fs::rename(&destino, self.de.join(&m.relativa));
            }
        }
        quitar_carpetas_vacias(&self.a, movidos);
    }

    /// Retira los originales copiados y las carpetas que se hayan quedado vacías.
    pub(super) fn limpiar(&self, movidos: &[Movido], base: &Path) {
        for m in movidos.iter().filter(|m| m.copiado) {
            let _ = std::fs::remove_file(self.de.join(&m.relativa));
        }
        quitar_carpetas_vacias(&self.de, movidos);
        if std::fs::canonicalize(&self.de).is_ok_and(|de| de != base) && movidos.len() > 1 {
            let _ = std::fs::remove_dir(&self.de);
        }
    }
}

fn mover_archivo(origen: &Path, destino: &Path, marcha: Option<&Marcha>) -> std::io::Result<bool> {
    if let Some(padre) = destino.parent() {
        std::fs::create_dir_all(padre)?;
    }
    match std::fs::rename(origen, destino) {
        Ok(()) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            crate::restos::copiar(origen, destino, marcha).map(|()| true)
        }
        Err(e) => Err(e),
    }
}

/// Borra las subcarpetas de `raiz` que sostenían archivos movidos y ya no tienen nada.
/// `remove_dir` falla si queda algo dentro, que es justo lo que se quiere.
pub(super) fn quitar_carpetas_vacias(raiz: &Path, movidos: &[Movido]) {
    for m in movidos {
        for padre in m.relativa.ancestors().skip(1) {
            if !padre.as_os_str().is_empty() {
                let _ = std::fs::remove_dir(raiz.join(padre));
            }
        }
    }
}

/// Un torrent de un archivo vive suelto en la carpeta de descargas; uno de varios, en la suya.
pub(super) fn ruta_de(handle: &ManagedTorrent) -> Option<PathBuf> {
    handle
        .with_metadata(|meta| match &meta.file_infos[..] {
            [unico] => handle.output_folder().join(&unico.relative_filename),
            _ => handle.output_folder().to_path_buf(),
        })
        .ok()
}

pub(super) fn segundos_restantes(stats: &TorrentStats) -> Option<u64> {
    let velocidad = stats.live.as_ref()?.download_speed.as_bytes();
    let faltan = stats.total_bytes.checked_sub(stats.progress_bytes)?;
    (velocidad > 0 && faltan > 0).then(|| faltan / velocidad)
}

pub(super) fn infohash_de(rsp: AddTorrentResponse) -> Result<String> {
    let handle = rsp
        .into_handle()
        .ok_or("alta list-only sin handle de torrent")?;
    Ok(handle.info_hash().as_string())
}

pub(super) fn progreso_de(stats: &TorrentStats) -> f64 {
    if stats.total_bytes > 0 {
        (stats.progress_bytes as f64 / stats.total_bytes as f64 * 100.0).clamp(0.0, 100.0)
    } else if stats.finished {
        100.0
    } else {
        0.0
    }
}

pub(super) fn estado_de(stats: &TorrentStats) -> EstadoDescarga {
    match stats.state {
        TorrentStatsState::Live => {
            if stats.finished {
                EstadoDescarga::Completada
            } else {
                EstadoDescarga::Descargando
            }
        }
        TorrentStatsState::Paused => EstadoDescarga::Pausada,
        TorrentStatsState::Initializing { paused } => {
            if paused {
                EstadoDescarga::Pausada
            } else {
                EstadoDescarga::Descargando
            }
        }
        TorrentStatsState::Error => EstadoDescarga::Error,
    }
}

/// TorrentIdOrHash a partir de un infohash (40 hex) o de un magnet v1, v2 o híbrido.
pub fn hash_o_id(infohash: &str) -> Result<TorrentIdOrHash> {
    // Se pregunta también por lo que no es un torrent, y muchas veces: no es un fallo que apuntar en el diario.
    let magnet = Magnet::parse(infohash).map_err(|_| "ese torrent no se reconoce")?;
    let id = magnet
        .as_id20()
        .or_else(|| magnet.as_id32().map(|v2| v2.truncate_for_dht()))
        .ok_or("ese torrent no se reconoce")?;
    Ok(TorrentIdOrHash::Hash(id))
}

pub(super) fn clave_prioridad(id: TorrentIdOrHash) -> String {
    match id {
        TorrentIdOrHash::Id(id) => format!("id:{id:?}"),
        TorrentIdOrHash::Hash(hash) => hash.as_string(),
    }
}

//! Trae torrents de qBittorrent, Transmission, Deluge y BitTorrent/µTorrent.
//!
//! Solo lee: ni escribe ni borra nada en las carpetas del otro programa. Antes de ofrecer un torrent
//! comprueba que sus datos están donde dice y que ningún archivo mide más de lo que debe, porque el
//! motor ajusta la longitud de lo que abre; el contenido lo comprueba después librqbit, pieza a
//! pieza, con el torrent en pausa.

use std::path::{Component, Path, PathBuf};

use crate::Result;
use crate::bencode::{self, BVal};
use crate::rastreadores;
use crate::rqbit::MAX_TAMANO_TORRENT;

/// Tope de torrents que se miran de un programa.
const MAXIMO_TORRENTS: usize = 5_000;

/// De dónde se traen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Programa {
    Qbittorrent,
    Transmission,
    Deluge,
    UTorrent,
    BitTorrent,
}

impl Programa {
    /// Programas compatibles para importar torrents.
    pub const TODOS: [Self; 5] = [
        Self::Qbittorrent,
        Self::Transmission,
        Self::Deluge,
        Self::UTorrent,
        Self::BitTorrent,
    ];

    /// Nombre visible del programa.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Qbittorrent => "qBittorrent",
            Self::Transmission => "Transmission",
            Self::Deluge => "Deluge",
            Self::UTorrent => "µTorrent",
            Self::BitTorrent => "BitTorrent",
        }
    }

    /// Su carpeta de datos dentro de `~/Library/Application Support`.
    #[must_use]
    pub fn carpeta(self, soporte: &Path) -> PathBuf {
        match self {
            Self::UTorrent => soporte.join("uTorrent"),
            Self::BitTorrent => soporte.join("BitTorrent"),
            _ => soporte.join(self.nombre()),
        }
    }

    fn procesos(self) -> &'static [&'static str] {
        match self {
            Self::Qbittorrent => &["qbittorrent", "qbittorrent-nox"],
            Self::Transmission => &["Transmission", "transmission-daemon"],
            Self::Deluge => &["deluge", "deluged"],
            Self::UTorrent => &["uTorrent", "uTorrent Web"],
            Self::BitTorrent => &["BitTorrent", "BitTorrent Web"],
        }
    }

    fn carpetas(self, soporte: &Path) -> Vec<PathBuf> {
        let principal = self.carpeta(soporte);
        if self != Self::Deluge {
            return vec![principal];
        }
        let mut carpetas = vec![principal];
        if let Some(casa) = std::env::var_os("HOME").map(PathBuf::from) {
            let config = casa.join(".config/deluge");
            if !carpetas.contains(&config) {
                carpetas.push(config);
            }
        }
        carpetas
    }

    /// ¿Está abierto ahora?
    #[must_use]
    pub fn abierto(self) -> bool {
        self.procesos().iter().any(|nombre| {
            std::process::Command::new("/usr/bin/pgrep")
                .args(["-ix", nombre])
                .output()
                .is_ok_and(|salida| salida.status.success())
        })
    }
}

/// Un torrent que se puede traer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidato {
    pub infohash: String,
    pub nombre: String,
    /// El `.torrent` del otro programa.
    pub torrent: PathBuf,
    /// Carpeta donde están sus archivos.
    pub carpeta: PathBuf,
    /// Rastreadores que el otro programa tenía apuntados aparte.
    pub rastreadores: Vec<String>,
    /// Archivos elegidos (`None` = todos).
    pub elegidos: Option<Vec<usize>>,
    /// Allí no estaba parado.
    pub en_marcha: bool,
    /// Están todos los archivos elegidos, con su tamaño.
    pub completo: bool,
    /// Bytes que ya hay en el disco.
    pub en_disco: u64,
    pub tamano: u64,
    pub subido: u64,
}

impl Candidato {
    /// El `.torrent` con los rastreadores que tenía el otro programa. En uno privado los suyos
    /// sustituyen a los del archivo: el motor usa solo uno y el antiguo puede llevar una clave que ya
    /// no vale.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        let bytes = leer_acotado(&self.torrent)?;
        if self.rastreadores.is_empty() {
            return Ok(bytes);
        }
        let del_archivo = bencode::rastreadores(&bytes)?;
        let mut lista = if bencode::es_privado(&bytes) {
            Vec::new()
        } else {
            del_archivo.clone()
        };
        for url in &self.rastreadores {
            if !lista.contains(url) {
                lista.push(url.clone());
            }
        }
        if lista == del_archivo {
            return Ok(bytes);
        }
        bencode::con_rastreadores(&bytes, &lista)
    }
}

/// Uno que no se puede traer, y por qué.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descartado {
    pub nombre: String,
    pub motivo: String,
}

/// Lo encontrado en un programa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Examen {
    pub programa: Programa,
    pub candidatos: Vec<Candidato>,
    pub descartados: Vec<Descartado>,
    pub abierto: bool,
}

/// Mira todos los programas que dejan datos en `soporte` (`~/Library/Application Support`). Los que
/// no están instalados o no tienen nada no aparecen.
#[must_use]
pub fn detectar(soporte: &Path) -> Vec<Examen> {
    Programa::TODOS
        .into_iter()
        .map(|programa| {
            let mut examen = Examen {
                programa,
                candidatos: Vec::new(),
                descartados: Vec::new(),
                abierto: programa.abierto(),
            };
            for carpeta in programa.carpetas(soporte) {
                let examinado = examinar(programa, &carpeta);
                examen.candidatos.extend(examinado.candidatos);
                examen.descartados.extend(examinado.descartados);
            }
            examen
        })
        .filter(|e| !e.candidatos.is_empty() || !e.descartados.is_empty())
        .collect()
}

/// Lee la carpeta de datos `raiz` de `programa`.
#[must_use]
pub fn examinar(programa: Programa, raiz: &Path) -> Examen {
    let mut examen = examinar_entera(programa, raiz);
    // Lo que no se admite, ni se ofrece ni se dice que se queda fuera.
    let vale = |nombre: &str| !crate::veto::alguno([nombre]);
    examen.candidatos.retain(|c| vale(&c.nombre));
    examen.descartados.retain(|d| vale(&d.nombre));
    examen
}

fn examinar_entera(programa: Programa, raiz: &Path) -> Examen {
    if matches!(programa, Programa::UTorrent | Programa::BitTorrent) {
        return examinar_resume_dat(programa, raiz);
    }
    let (torrents, resumes, extension) = match programa {
        Programa::Qbittorrent => (raiz.join("BT_backup"), raiz.join("BT_backup"), "fastresume"),
        Programa::Transmission => (raiz.join("Torrents"), raiz.join("Resume"), "resume"),
        Programa::Deluge => {
            let estado = raiz.join("state");
            (estado.clone(), estado, "fastresume")
        }
        Programa::UTorrent | Programa::BitTorrent => unreachable!("ya se examinaron antes"),
    };
    let mut examen = Examen {
        programa,
        candidatos: Vec::new(),
        descartados: Vec::new(),
        abierto: false,
    };
    let mut archivos: Vec<PathBuf> = std::fs::read_dir(&torrents)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e == "torrent" || e == "magnet")
        })
        .take(MAXIMO_TORRENTS)
        .collect();
    archivos.sort();
    for ruta in archivos {
        let visible = ruta
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        if ruta.extension().is_some_and(|e| e == "magnet") {
            examen.descartados.push(Descartado {
                nombre: visible,
                motivo: "es un magnet del que aún no se sabe qué contiene".into(),
            });
            continue;
        }
        let resume = resumes.join(format!("{visible}.{extension}"));
        match leer_candidato(programa, &ruta, &resume) {
            Ok(candidato) => examen.candidatos.push(candidato),
            Err((nombre, motivo)) => examen.descartados.push(Descartado {
                nombre: nombre.unwrap_or(visible),
                motivo,
            }),
        }
    }
    if programa == Programa::Qbittorrent
        && examen.candidatos.is_empty()
        && raiz.join("torrents.db").is_file()
    {
        examen.descartados.push(Descartado {
            nombre: "Lista de qBittorrent".into(),
            motivo: "la guarda en una base de datos; cambia en sus opciones avanzadas el \
                     almacenamiento de datos de reanudación a archivos"
                .into(),
        });
    }
    examen
}

/// Los clientes µTorrent y BitTorrent guardan los estados en un único `resume.dat`: cada clave
/// señala el `.torrent` y su valor es el estado de ese trabajo. Solo se leen nombres relativos
/// normales, para que una clave dañada no saque la lectura de la carpeta elegida.
fn examinar_resume_dat(programa: Programa, raiz: &Path) -> Examen {
    let mut examen = Examen {
        programa,
        candidatos: Vec::new(),
        descartados: Vec::new(),
        abierto: false,
    };
    let ruta_resume = raiz.join("resume.dat");
    let datos = match leer_acotado(&ruta_resume) {
        Ok(datos) => datos,
        Err(_) => return examen,
    };
    let estado = match bencode::leer(&datos) {
        Ok(estado) => estado,
        Err(_) => {
            examen.descartados.push(Descartado {
                nombre: "resume.dat".into(),
                motivo: "la lista de reanudación está dañada".into(),
            });
            return examen;
        }
    };
    let Some(entradas) = estado.dict_entries() else {
        examen.descartados.push(Descartado {
            nombre: "resume.dat".into(),
            motivo: "la lista de reanudación no es una lista de torrents".into(),
        });
        return examen;
    };
    for (clave, estado_torrent) in entradas.iter().take(MAXIMO_TORRENTS) {
        let visible = std::str::from_utf8(clave)
            .ok()
            .map(str::to_owned)
            .unwrap_or_else(|| "torrent sin nombre".into());
        let nombre = Path::new(&visible);
        let relativo = if nombre.extension().is_some_and(|ext| ext == "torrent") {
            nombre.to_path_buf()
        } else {
            nombre.with_extension("torrent")
        };
        if nombre.is_absolute() || !es_llana(&relativo) {
            examen.descartados.push(Descartado {
                nombre: visible,
                motivo: "el nombre de su archivo torrent no es una ruta segura".into(),
            });
            continue;
        }
        let base = nombre_torrent_simple(&relativo);
        let alternativas = [
            raiz.join(&relativo),
            raiz.join("Torrents").join(&base),
            raiz.join("torrents").join(&base),
        ];
        let Some(torrent) = alternativas.iter().find(|ruta| ruta.is_file()) else {
            examen.descartados.push(Descartado {
                nombre: visible,
                motivo: "no se encuentra el archivo .torrent que nombra su estado".into(),
            });
            continue;
        };
        match leer_candidato_estado(programa, torrent, estado_torrent) {
            Ok(candidato) => examen.candidatos.push(candidato),
            Err((nombre, motivo)) => examen.descartados.push(Descartado {
                nombre: nombre.unwrap_or(visible),
                motivo,
            }),
        }
    }
    examen
}

fn nombre_torrent_simple(ruta: &Path) -> PathBuf {
    ruta.file_name()
        .map_or_else(|| ruta.to_path_buf(), PathBuf::from)
}

fn leer_acotado(ruta: &Path) -> Result<Vec<u8>> {
    let datos = std::fs::metadata(ruta)?;
    if !datos.is_file() || datos.len() > MAX_TAMANO_TORRENT {
        return Err("no es un archivo de un tamaño razonable".into());
    }
    Ok(std::fs::read(ruta)?)
}

/// Archivo del torrent tal como lo nombra el motor.
struct Archivo {
    relativo: PathBuf,
    tamano: u64,
    relleno: bool,
}

type Rechazo = (Option<String>, String);

fn leer_candidato(
    programa: Programa,
    torrent: &Path,
    resume: &Path,
) -> std::result::Result<Candidato, Rechazo> {
    let datos = leer_acotado(resume).map_err(|_| (None, "no se encuentra su estado".into()))?;
    let estado = bencode::leer(&datos).map_err(|_| (None, "su estado está dañado".into()))?;
    leer_candidato_estado(programa, torrent, &estado)
}

fn leer_candidato_estado(
    programa: Programa,
    torrent: &Path,
    estado: &BVal<'_>,
) -> std::result::Result<Candidato, Rechazo> {
    let sin_nombre = |motivo: &str| (None, motivo.to_string());
    let bytes = leer_acotado(torrent).map_err(|_| sin_nombre("no se puede leer su .torrent"))?;
    let meta =
        librqbit::torrent_from_bytes(&bytes).map_err(|_| sin_nombre("su .torrent no es válido"))?;
    let infohash = meta.info_hash.as_string();
    let info = meta
        .info
        .data
        .validate()
        .map_err(|_| sin_nombre("su .torrent no es válido"))?;
    // Un v2 no trae la lista `files`: la pone el motor al leerlo.
    let varios = info.info().files.is_some();
    let nombre = info
        .name()
        .map_or_else(|| infohash.clone(), |n| n.to_string());
    let rechazar = |motivo: &str| (Some(nombre.clone()), motivo.to_string());
    let archivos: Vec<Archivo> = info
        .iter_file_details()
        .map(|d| Archivo {
            relativo: d.filename.to_pathbuf(),
            tamano: d.len,
            relleno: d.attrs().padding,
        })
        .collect();

    let texto = |clave: &str| {
        estado
            .dict_get(clave.as_bytes())
            .and_then(BVal::as_str)
            .filter(|t| !t.is_empty())
    };
    let entero = |clave: &str| estado.dict_get(clave.as_bytes()).and_then(BVal::as_u64);
    let lista = |clave: &str| estado.dict_get(clave.as_bytes()).and_then(BVal::as_list);

    let carpetas: Vec<&str> = match programa {
        // Con carpeta de incompletos, lo que está a medias no está en la de destino.
        Programa::Qbittorrent => [
            texto("qBt-savePath"),
            texto("qBt-downloadPath"),
            texto("save_path"),
        ]
        .into_iter()
        .flatten()
        .filter(|c| Path::new(c).is_absolute())
        .collect(),
        Programa::Transmission => [
            texto("destination"),
            texto("incomplete-dir").or_else(|| texto("incomplete_dir")),
        ]
        .into_iter()
        .flatten()
        .filter(|c| Path::new(c).is_absolute())
        .collect(),
        Programa::Deluge => [
            texto("save_path"),
            texto("download_location"),
            texto("move_completed_path"),
        ]
        .into_iter()
        .flatten()
        .filter(|c| Path::new(c).is_absolute())
        .collect(),
        Programa::UTorrent | Programa::BitTorrent => texto("path")
            .filter(|c| Path::new(c).is_absolute())
            .map(|c| {
                let ruta = Path::new(c);
                if ruta.is_file() {
                    ruta.parent().unwrap_or(ruta).to_str().unwrap_or(c)
                } else {
                    c
                }
            })
            .into_iter()
            .collect(),
    };
    if carpetas.is_empty() {
        return Err(rechazar("no dice en qué carpeta está"));
    }

    let renombrados: Option<Vec<&str>> = lista(match programa {
        Programa::Qbittorrent => "mapped_files",
        Programa::Transmission => "files",
        Programa::Deluge => "mapped_files",
        Programa::UTorrent | Programa::BitTorrent => "mapped_files",
    })
    .filter(|l| !l.is_empty())
    .map(|l| l.iter().map(|v| v.as_str().unwrap_or_default()).collect());
    let sin_subcarpeta = texto("qBt-contentLayout") == Some("NoSubfolder");
    let subcarpeta = subcarpeta(
        &archivos,
        renombrados.as_deref(),
        (varios && !sin_subcarpeta).then_some(nombre.as_str()),
    )
    .ok_or_else(|| rechazar("tiene archivos con el nombre cambiado"))?;
    // El análisis recorre la carpeta del torrent: sin una propia miraría, y podría apartar, lo que
    // la persona tenga al lado.
    if archivos.len() > 1 && subcarpeta.as_os_str().is_empty() {
        return Err(rechazar(
            "sus archivos están sueltos en la carpeta de descargas, mezclados con otros",
        ));
    }

    let elegidos: Vec<usize> = (0..archivos.len())
        .filter(|&i| {
            if archivos[i].relleno {
                return false;
            }
            match programa {
                Programa::Qbittorrent => lista("file_priority")
                    .and_then(|l| l.get(i))
                    .is_none_or(|v| v.as_u64() != Some(0)),
                Programa::Transmission => lista("dnd")
                    .and_then(|l| l.get(i))
                    .is_none_or(|v| v.as_u64() == Some(0)),
                Programa::Deluge => lista("file_priority")
                    .and_then(|l| l.get(i))
                    .is_none_or(|v| v.as_u64().is_some_and(|prioridad| prioridad > 0)),
                Programa::UTorrent | Programa::BitTorrent => estado
                    .dict_get(b"prio")
                    .and_then(BVal::as_bytes)
                    .and_then(|prio| prio.get(i))
                    .is_none_or(|prioridad| *prioridad != 0),
            }
        })
        .collect();
    if elegidos.is_empty() {
        return Err(rechazar("no tiene ningún archivo elegido"));
    }
    let todos = elegidos.len() == archivos.iter().filter(|a| !a.relleno).count();

    let mut motivo = "su carpeta no está (¿disco sin conectar?)";
    let mut hallado = None;
    for base in carpetas {
        let carpeta = Path::new(base).join(&subcarpeta);
        if !carpeta.is_dir() {
            continue;
        }
        if archivos.len() > 1 && es_de_la_persona(&carpeta) {
            motivo = "su carpeta es una de las tuyas, no una propia del torrent";
            continue;
        }
        match revisar(&carpeta, &archivos, &elegidos) {
            Ok((en_disco, completo)) => {
                hallado = Some((carpeta, en_disco, completo));
                break;
            }
            Err(por_que) => motivo = por_que,
        }
    }
    let Some((carpeta, en_disco, completo)) = hallado else {
        return Err(rechazar(motivo));
    };

    let en_marcha = match programa {
        // Parado es en pausa y fuera de la gestión automática; en cola sigue siendo activo.
        Programa::Qbittorrent => {
            !(entero("paused") == Some(1) && entero("auto_managed") != Some(1))
        }
        Programa::Transmission => entero("paused") != Some(1),
        Programa::Deluge => entero("paused") != Some(1),
        Programa::UTorrent | Programa::BitTorrent => {
            entero("started").is_some_and(|started| started > 0)
        }
    };
    let apuntados = if matches!(programa, Programa::UTorrent | Programa::BitTorrent) {
        lista("trackers")
            .into_iter()
            .flatten()
            .filter_map(BVal::as_str)
            .filter(|u| rastreadores::es_valido(u))
            .map(str::to_string)
            .collect()
    } else {
        lista("trackers")
            .into_iter()
            .flatten()
            .filter_map(BVal::as_list)
            .flatten()
            .filter_map(BVal::as_str)
            .filter(|u| rastreadores::es_valido(u))
            .map(str::to_string)
            .collect()
    };
    Ok(Candidato {
        infohash,
        torrent: torrent.to_path_buf(),
        carpeta,
        rastreadores: apuntados,
        tamano: elegidos.iter().map(|&i| archivos[i].tamano).sum(),
        elegidos: (!todos).then_some(elegidos),
        en_marcha,
        completo,
        en_disco,
        subido: entero(match programa {
            Programa::Qbittorrent => "total_uploaded",
            Programa::Transmission => "uploaded",
            Programa::Deluge => "total_uploaded",
            Programa::UTorrent | Programa::BitTorrent => "uploaded",
        })
        .unwrap_or(0),
        nombre,
    })
}

/// La carpeta personal, las que cuelgan de ella y la raíz de un disco.
fn es_de_la_persona(carpeta: &Path) -> bool {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    casa.is_some_and(|casa| carpeta == casa || carpeta.parent() == Some(casa.as_path()))
        || carpeta.components().count() <= 3 && carpeta.starts_with("/Volumes")
}

/// Una ruta relativa sin vueltas atrás ni raíces.
fn es_llana(ruta: &Path) -> bool {
    ruta.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Carpeta, dentro de la de descarga, donde los archivos se llaman como en el `.torrent`. Con
/// archivos renombrados uno a uno no la hay: el motor no sabe seguirlos.
fn subcarpeta(
    archivos: &[Archivo],
    renombrados: Option<&[&str]>,
    raiz: Option<&str>,
) -> Option<PathBuf> {
    let Some(renombrados) = renombrados else {
        let raiz = PathBuf::from(raiz.unwrap_or_default());
        return es_llana(&raiz).then_some(raiz);
    };
    // qBittorrent cuenta también el relleno que un v2 lleva detrás del último archivo.
    let de_relleno = |r: &&str| Path::new(r).components().any(|c| c.as_os_str() == ".pad");
    if renombrados.len() < archivos.len() || !renombrados[archivos.len()..].iter().all(de_relleno) {
        return None;
    }
    let mut comun: Option<PathBuf> = None;
    for (archivo, nuevo) in archivos.iter().zip(renombrados) {
        if archivo.relleno {
            continue;
        }
        let nuevo = Path::new(nuevo);
        if !es_llana(nuevo) || !nuevo.ends_with(&archivo.relativo) {
            return None;
        }
        let sobran = nuevo.components().count() - archivo.relativo.components().count();
        let delante: PathBuf = nuevo.components().take(sobran).collect();
        if comun.as_ref().is_some_and(|c| *c != delante) {
            return None;
        }
        comun = Some(delante);
    }
    comun
}

/// Bytes presentes de lo elegido y si está entero; error si algo no es de este torrent.
fn revisar(
    carpeta: &Path,
    archivos: &[Archivo],
    elegidos: &[usize],
) -> std::result::Result<(u64, bool), &'static str> {
    let mut en_disco = 0;
    let mut completo = true;
    for (i, archivo) in archivos.iter().enumerate() {
        if archivo.relleno {
            continue;
        }
        if !es_llana(&archivo.relativo) {
            return Err("sus archivos tienen rutas que no son válidas");
        }
        let ruta = carpeta.join(&archivo.relativo);
        let elegido = elegidos.contains(&i);
        match ruta.symlink_metadata() {
            Ok(datos) if !datos.is_file() => {
                return Err("uno de sus archivos es un enlace o una carpeta");
            }
            Ok(datos) if datos.len() > archivo.tamano => {
                return Err("un archivo de la carpeta no coincide con el torrent");
            }
            Ok(datos) => {
                if elegido {
                    en_disco += datos.len();
                    completo &= datos.len() == archivo.tamano;
                }
            }
            Err(_) if elegido => {
                completo = false;
                for sufijo in [".part", ".!qB"] {
                    let mut parcial = ruta.clone().into_os_string();
                    parcial.push(sufijo);
                    if Path::new(&parcial).exists() {
                        return Err(
                            "está a medias con un nombre provisional; termínalo en el otro \
                             programa",
                        );
                    }
                }
            }
            Err(_) => {}
        }
    }
    if en_disco == 0 {
        return Err("no tiene nada descargado en su carpeta");
    }
    Ok((en_disco, completo))
}

/// Datos de ejemplo de los dos programas, para las pruebas.
#[cfg(test)]
pub(crate) mod ejemplo {
    /// El `.torrent` de lo que hay en `ruta`, en el formato que se pida.
    pub(crate) async fn torrent_de(
        ruta: &std::path::Path,
        formato: librqbit::TorrentFormat,
    ) -> Vec<u8> {
        let creado = librqbit::create_torrent(
            ruta,
            librqbit::CreateTorrentOptions {
                piece_length: Some(16_384),
                format: formato,
                ..librqbit::CreateTorrentOptions::default()
            },
            &librqbit::spawn_utils::BlockingSpawner::new(1),
        )
        .await
        .expect("crear");
        creado.as_bytes().expect("bytes").to_vec()
    }

    use sha1::{Digest, Sha1};

    pub(crate) const PIEZA: usize = 16_384;

    pub(crate) fn texto(t: &str) -> String {
        format!("{}:{t}", t.len())
    }

    /// Torrent de `archivos` (ruta y contenido); con uno solo y sin barra, de un archivo.
    pub(crate) fn torrent(nombre: &str, archivos: &[(&str, Vec<u8>)], suelto: bool) -> Vec<u8> {
        let junto: Vec<u8> = archivos.iter().flat_map(|(_, d)| d.clone()).collect();
        let piezas: Vec<u8> = junto
            .chunks(PIEZA)
            .flat_map(|c| Sha1::digest(c).to_vec())
            .collect();
        let mut t = b"d4:infod".to_vec();
        if suelto {
            t.extend(format!("6:lengthi{}e", junto.len()).bytes());
        } else {
            t.extend(b"5:filesl");
            for (ruta, datos) in archivos {
                let partes: String = ruta.split('/').map(texto).collect();
                t.extend(format!("d6:lengthi{}e4:pathl{partes}ee", datos.len()).bytes());
            }
            t.extend(b"e");
        }
        t.extend(format!("4:name{}12:piece lengthi{PIEZA}e", texto(nombre)).bytes());
        t.extend(format!("6:pieces{}:", piezas.len()).bytes());
        t.extend(piezas);
        t.extend(b"ee");
        t
    }

    pub(crate) fn datos(n: usize, semilla: u8) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8 ^ semilla).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::ejemplo::{datos, texto, torrent};
    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-importar-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        c
    }

    fn escribir(ruta: &Path, datos: &[u8]) {
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpetas");
        std::fs::write(ruta, datos).expect("escribir");
    }

    /// Todos los archivos bajo `raiz` con su contenido, para comprobar que nada ha cambiado.
    fn foto(raiz: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut todo = Vec::new();
        let mut pendientes = vec![raiz.to_path_buf()];
        while let Some(c) = pendientes.pop() {
            for e in std::fs::read_dir(c).expect("leer").flatten() {
                if e.path().is_dir() {
                    pendientes.push(e.path());
                } else {
                    todo.push((e.path(), std::fs::read(e.path()).expect("leer")));
                }
            }
        }
        todo.sort();
        todo
    }

    #[test]
    fn qbittorrent_dice_carpeta_estado_eleccion_y_lo_subido_sin_tocar_nada() {
        let raiz = carpeta("qb");
        let bajadas = raiz.join("bajadas");
        let (a, b) = (datos(20_000, 1), datos(5_000, 2));
        let t = torrent("Álbum", &[("uno.bin", a.clone()), ("dos.bin", b)], false);
        escribir(&raiz.join("BT_backup/aaaa.torrent"), &t);
        let guardado = bajadas.to_string_lossy();
        let estado = format!(
            "d12:auto_managedi0e13:file_priorityli4ei0ee6:pausedi1e12:qBt-savePath{}\
             14:total_uploadedi900e8:trackersll{}eee",
            texto(&guardado),
            texto("udp://extra.ejemplo.org:80/announce"),
        );
        escribir(&raiz.join("BT_backup/aaaa.fastresume"), estado.as_bytes());
        escribir(&bajadas.join("Álbum/uno.bin"), &a);
        let antes = foto(&raiz);

        let examen = examinar(Programa::Qbittorrent, &raiz);
        assert!(examen.descartados.is_empty(), "{:?}", examen.descartados);
        let c = &examen.candidatos[0];
        assert_eq!(c.carpeta, bajadas.join("Álbum"));
        assert_eq!(c.elegidos, Some(vec![0]));
        assert!(c.completo && !c.en_marcha);
        assert_eq!((c.en_disco, c.tamano, c.subido), (20_000, 20_000, 900));
        let con_extra = c.bytes().expect("bytes");
        assert_eq!(
            bencode::rastreadores(&con_extra).expect("leer"),
            ["udp://extra.ejemplo.org:80/announce"]
        );
        assert_eq!(foto(&raiz), antes);
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn de_qbittorrent_se_traen_tambien_los_v2_y_los_hibridos() {
        for formato in [librqbit::TorrentFormat::V2, librqbit::TorrentFormat::Hybrid] {
            let raiz = carpeta(&format!("qb-{formato:?}"));
            let obra = raiz.join("bajadas/Obra");
            escribir(&obra.join("a.bin"), &datos(20_000, 1));
            escribir(&obra.join("b.bin"), &datos(5_000, 2));
            let t = super::ejemplo::torrent_de(&obra, formato).await;
            escribir(&raiz.join("BT_backup/v2.torrent"), &t);
            // Tal como los numera libtorrent, con relleno detrás de cada archivo; el segundo,
            // descartado.
            let archivos = [
                "Obra/a.bin",
                "Obra/.pad/12768",
                "Obra/b.bin",
                "Obra/.pad/11384",
            ];
            let estado = format!(
                "d13:file_priorityli4ei4ei0ei4ee12:mapped_filesl{}e12:qBt-savePath{}e",
                archivos.map(texto).concat(),
                texto(&raiz.join("bajadas").to_string_lossy()),
            );
            escribir(&raiz.join("BT_backup/v2.fastresume"), estado.as_bytes());

            let examen = examinar(Programa::Qbittorrent, &raiz);
            assert!(examen.descartados.is_empty(), "{:?}", examen.descartados);
            let c = &examen.candidatos[0];
            assert_eq!(c.carpeta, obra);
            assert_eq!(c.elegidos, Some(vec![0]), "{formato:?}");
            assert_eq!((c.en_disco, c.tamano), (20_000, 20_000));
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[test]
    fn transmission_dice_su_estado_y_descarta_lo_que_no_se_puede_traer() {
        let raiz = carpeta("tr");
        let bajadas = raiz.join("bajadas");
        let guardar = |clave: &str, nombre: &str, contenido: &[u8], extra: &str| {
            let t = torrent(nombre, &[(nombre, contenido.to_vec())], true);
            escribir(&raiz.join(format!("Torrents/{clave}.torrent")), &t);
            let estado = format!(
                "d11:destination{}{extra}e",
                texto(&bajadas.to_string_lossy())
            );
            escribir(
                &raiz.join(format!("Resume/{clave}.resume")),
                estado.as_bytes(),
            );
        };
        let bueno = datos(40_000, 3);
        guardar("a", "bueno.iso", &bueno, "6:pausedi0e8:uploadedi5e");
        escribir(&bajadas.join("bueno.iso"), &bueno);
        guardar("b", "ausente.iso", &datos(10, 4), "");
        guardar("c", "mayor.iso", &datos(10, 5), "");
        escribir(&bajadas.join("mayor.iso"), &datos(11, 5));
        guardar("d", "parcial.iso", &datos(10, 6), "");
        escribir(&bajadas.join("parcial.iso.part"), b"x");
        guardar("e", "renombrado.iso", &datos(10, 7), "5:filesl8:otro.isoe");
        escribir(&raiz.join("Torrents/f.magnet"), b"magnet:?xt=urn:btih:00");
        escribir(&raiz.join("Torrents/g.torrent"), b"roto");
        escribir(
            &raiz.join("Resume/g.resume"),
            format!("d11:destination{}e", texto(&bajadas.to_string_lossy())).as_bytes(),
        );
        let antes = foto(&raiz);

        let examen = examinar(Programa::Transmission, &raiz);
        assert_eq!(examen.candidatos.len(), 1);
        let c = &examen.candidatos[0];
        assert_eq!(c.nombre, "bueno.iso");
        assert!(c.completo && c.en_marcha);
        assert_eq!((c.subido, c.elegidos.clone()), (5, None));
        let motivos: Vec<&str> = examen
            .descartados
            .iter()
            .map(|d| d.motivo.as_str())
            .collect();
        for esperado in [
            "no tiene nada",
            "no coincide",
            "nombre provisional",
            "nombre cambiado",
            "magnet",
            "no es válido",
        ] {
            assert!(
                motivos.iter().any(|m| m.contains(esperado)),
                "falta «{esperado}» en {motivos:?}"
            );
        }
        assert_eq!(foto(&raiz), antes);
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[test]
    fn deluge_usa_su_estado_fastresume_y_no_modifica_sus_archivos() {
        let raiz = carpeta("deluge");
        let bajadas = raiz.join("bajadas");
        let destino = bajadas.join("Trabajo");
        let contenido = datos(24_000, 8);
        escribir(&destino.join("archivo.bin"), &contenido);
        let torrent = torrent("Trabajo", &[("archivo.bin", contenido.clone())], false);
        escribir(&raiz.join("state/1234.torrent"), &torrent);
        let resume = format!(
            "d9:save_path{}14:total_uploadedi777e6:pausedi1e13:file_priorityli1eee",
            texto(&bajadas.to_string_lossy())
        );
        escribir(&raiz.join("state/1234.fastresume"), resume.as_bytes());
        let antes = foto(&raiz);

        let examen = examinar(Programa::Deluge, &raiz);
        assert!(examen.descartados.is_empty(), "{:?}", examen.descartados);
        let candidato = examen.candidatos.first().expect("descarga de Deluge");
        assert_eq!(candidato.nombre, "Trabajo");
        assert_eq!(candidato.carpeta, destino);
        assert_eq!(candidato.elegidos, None);
        assert!(!candidato.en_marcha);
        assert!(candidato.completo);
        assert_eq!(
            (candidato.en_disco, candidato.tamano, candidato.subido),
            (24_000, 24_000, 777)
        );
        assert_eq!(foto(&raiz), antes);
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[test]
    fn utorrent_y_bittorrent_leen_resume_dat_sin_seguir_rutas_danadas() {
        for programa in [Programa::UTorrent, Programa::BitTorrent] {
            let raiz = carpeta(programa.nombre());
            let archivo = raiz.join("bajadas/archivo.bin");
            let contenido = datos(18_000, 22);
            escribir(&archivo, &contenido);
            escribir(
                &raiz.join("trabajo.torrent"),
                &torrent("archivo.bin", &[("archivo.bin", contenido.clone())], true),
            );
            let ruta = archivo.to_string_lossy();
            let mut resume = format!(
                "d15:trabajo.torrentd4:path{}7:startedi1e8:uploadedi99e4:prio1:",
                texto(&ruta),
            );
            resume.push('\x01');
            resume.push_str(&format!(
                "e16:../fuera.torrentd4:path{}7:startedi1eee",
                texto(&ruta),
            ));
            escribir(&raiz.join("resume.dat"), resume.as_bytes());
            let antes = foto(&raiz);

            let examen = examinar(programa, &raiz);
            assert_eq!(
                examen.candidatos.len(),
                1,
                "{}: {:?}",
                programa.nombre(),
                examen.descartados
            );
            let candidato = &examen.candidatos[0];
            assert_eq!(candidato.carpeta, archivo.parent().expect("carpeta"));
            assert!(candidato.completo && candidato.en_marcha);
            assert_eq!(
                (candidato.en_disco, candidato.tamano, candidato.subido),
                (18_000, 18_000, 99)
            );
            assert!(
                examen
                    .descartados
                    .iter()
                    .any(|d| d.motivo.contains("ruta segura"))
            );
            assert_eq!(foto(&raiz), antes);
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[test]
    fn lo_suelto_no_se_trae_y_la_carpeta_de_incompletos_si_se_mira() {
        let raiz = carpeta("sueltos");
        let incompletos = raiz.join("incompletos");
        let guardar = |clave: &str, t: Vec<u8>, extra: String| {
            escribir(&raiz.join(format!("BT_backup/{clave}.torrent")), &t);
            escribir(
                &raiz.join(format!("BT_backup/{clave}.fastresume")),
                format!("d{extra}e").as_bytes(),
            );
        };
        let (a, b) = (datos(10, 1), datos(10, 2));
        guardar(
            "a",
            torrent("Disco", &[("uno", a.clone()), ("dos", b.clone())], false),
            format!(
                "17:qBt-contentLayout11:NoSubfolder12:qBt-savePath{}",
                texto(&raiz.to_string_lossy())
            ),
        );
        escribir(&raiz.join("uno"), &a);
        escribir(&raiz.join("dos"), &b);
        guardar(
            "b",
            torrent("medio", &[("medio", datos(10, 3))], true),
            format!(
                "16:qBt-downloadPath{}12:qBt-savePath{}",
                texto(&incompletos.to_string_lossy()),
                texto(&raiz.join("destino").to_string_lossy())
            ),
        );
        escribir(&incompletos.join("medio"), &datos(4, 3));

        let examen = examinar(Programa::Qbittorrent, &raiz);
        assert_eq!(examen.candidatos.len(), 1, "{:?}", examen.descartados);
        assert_eq!(examen.candidatos[0].carpeta, incompletos);
        assert!(!examen.candidatos[0].completo);
        assert!(examen.descartados[0].motivo.contains("sueltos"));
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[test]
    fn en_uno_privado_manda_el_rastreador_que_tenia_el_otro_programa() {
        let raiz = carpeta("privado");
        let mut t = torrent("p", &[("p", datos(10, 1))], true);
        t.truncate(t.len() - 2);
        t.extend(b"7:privatei1eee");
        let viejo = "http://privado.ejemplo.org/clave-vieja".to_string();
        let nuevo = "http://privado.ejemplo.org/clave-nueva".to_string();
        let ruta = raiz.join("p.torrent");
        escribir(
            &ruta,
            &bencode::con_rastreadores(&t, std::slice::from_ref(&viejo)).expect("con rastreador"),
        );
        let candidato = Candidato {
            infohash: String::new(),
            nombre: String::new(),
            torrent: ruta,
            carpeta: raiz.clone(),
            rastreadores: vec![nuevo.clone()],
            elegidos: None,
            en_marcha: false,
            completo: true,
            en_disco: 0,
            tamano: 0,
            subido: 0,
        };
        assert_eq!(
            bencode::rastreadores(&candidato.bytes().expect("bytes")).expect("leer"),
            [nuevo]
        );
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[test]
    fn la_subcarpeta_sigue_los_renombrados_de_la_carpeta_entera() {
        let archivos: Vec<Archivo> = ["a.bin", "b/c.bin"]
            .into_iter()
            .map(|r| Archivo {
                relativo: r.into(),
                tamano: 1,
                relleno: false,
            })
            .collect();
        assert_eq!(subcarpeta(&archivos, None, Some("T")), Some("T".into()));
        assert_eq!(
            subcarpeta(&archivos, Some(&["Otra/a.bin", "Otra/b/c.bin"]), Some("T")),
            Some("Otra".into())
        );
        assert_eq!(
            subcarpeta(&archivos, Some(&["a.bin", "b/c.bin"]), None),
            Some("".into())
        );
        assert_eq!(
            subcarpeta(&archivos, Some(&["X/a.bin", "Y/b/c.bin"]), None),
            None
        );
        assert_eq!(
            subcarpeta(&archivos, Some(&["../a.bin", "../b/c.bin"]), None),
            None
        );
        assert_eq!(subcarpeta(&archivos, None, Some("..")), None);
    }

    #[test]
    fn una_carpeta_sin_nada_no_ofrece_nada() {
        let raiz = carpeta("vacia");
        assert!(detectar(&raiz).is_empty());
        std::fs::remove_dir_all(raiz).expect("borrar");
    }
}

//! Nombres propios para lo que hay dentro de un torrent. Cambia cómo se llama en este Mac; la
//! huella, lo que se comparte y las semillas web siguen con los nombres del `.torrent`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use undaload_sources::publicacion::{self, Numero};
use undaload_sources::{Category, archivo, obra};

use super::*;
use crate::directa::nombre_elegido;

/// Dónde queda cada archivo que se llama de otra forma, por su número y dentro de la carpeta del
/// torrent.
pub type Renombres = BTreeMap<usize, PathBuf>;

/// Lo que cambia al llamar `nuevo` a un archivo o carpeta de un torrent.
#[derive(Debug, Default, PartialEq)]
pub struct Cambio {
    /// Cómo queda lo renombrado.
    pub destino: PathBuf,
    /// Los archivos que cambian de sitio.
    pub archivos: Renombres,
}

/// Llama `nuevo` a `nodo`, un archivo o una carpeta de los que hay en `archivos`. Los archivos
/// conservan su extensión. Sin cambios si ya se llamaba así.
///
/// # Errors
/// Si el nombre no vale, no existe `nodo` o ya hay otro así, sin contar mayúsculas.
pub fn renombrar_nodo(archivos: &[(usize, PathBuf)], nodo: &Path, nuevo: &str) -> Result<Cambio> {
    let (suyos, ajenos): (Vec<_>, Vec<_>) = archivos
        .iter()
        .partition(|(_, ruta)| ruta.starts_with(nodo));
    if nodo.as_os_str().is_empty() || suyos.is_empty() {
        return Err("eso ya no está en el torrent".into());
    }
    let es_archivo = suyos.len() == 1 && suyos[0].1 == nodo;
    let mut nombre = nombre_elegido(nuevo).ok_or("ese nombre no vale")?;
    if es_archivo
        && let Some(extension) = nodo.extension()
        && !Path::new(&nombre)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        nombre = format!("{nombre}.{}", extension.to_string_lossy());
    }
    let destino = nodo.with_file_name(&nombre);
    if destino == nodo {
        return Ok(Cambio {
            destino,
            archivos: Renombres::new(),
        });
    }
    let llano = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let buscado = llano(&destino);
    let choca = ajenos.iter().any(|(_, ruta)| {
        let ruta = llano(ruta);
        ruta.starts_with(&buscado) || buscado.starts_with(&ruta)
    });
    if choca {
        return Err(format!("en ese sitio ya hay algo que se llama «{nombre}»").into());
    }
    let archivos = suyos
        .iter()
        .map(|(indice, ruta)| {
            let resto = ruta.strip_prefix(nodo).unwrap_or(Path::new(""));
            let queda = if resto.as_os_str().is_empty() {
                destino.clone()
            } else {
                destino.join(resto)
            };
            (*indice, queda)
        })
        .collect();
    Ok(Cambio { destino, archivos })
}

/// Un nombre sin las etiquetas de la versión (resolución, códec, grupo…), con puntos y guiones bajos
/// como espacios y con la extensión de antes. `None` si no hay nada que limpiar.
#[must_use]
pub fn nombre_limpio(nombre: &str, es_archivo: bool) -> Option<String> {
    let ruta = Path::new(nombre);
    let extension = es_archivo
        .then(|| ruta.extension().and_then(|e| e.to_str()))
        .flatten()
        .filter(|e| e.len() <= 5);
    let mut tronco = match extension {
        Some(e) => &nombre[..nombre.len() - e.len() - 1],
        None => nombre,
    };
    // En un subtítulo, el idioma del final es parte del nombre: con él se elige al reproducir.
    let mut idioma = "";
    if extension.is_some_and(|e| {
        e.eq_ignore_ascii_case("idx")
            || crate::sueltos::EXTENSIONES
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
    }) && let Some((antes, fin)) = tronco.rsplit_once('.')
        && (2..=3).contains(&fin.len())
        && fin.chars().all(|c| c.is_ascii_alphabetic())
    {
        (tronco, idioma) = (antes, &tronco[antes.len()..]);
    }
    // Lo que va entre corchetes son etiquetas de quien lo subió.
    let mut sin_corchetes = String::new();
    let mut dentro = 0_u32;
    for c in tronco.chars() {
        match c {
            '[' | '{' => dentro += 1,
            ']' | '}' => dentro = dentro.saturating_sub(1),
            _ if dentro == 0 => sin_corchetes.push(c),
            _ => {}
        }
    }
    let palabras: Vec<&str> = sin_corchetes
        .split(|c: char| c.is_whitespace() || c == '_' || c == '.')
        .filter(|p| !p.is_empty())
        .collect();
    let mut limpias = Vec::new();
    for (n, palabra) in palabras.iter().enumerate() {
        let base = palabra.trim_matches(['(', ')']).to_lowercase();
        // Desde la primera etiqueta, todo lo que sigue describe el archivo, no la obra.
        let primera = |p: &str| p.split('-').next().unwrap_or_default().to_owned();
        let etiqueta = primera(&base);
        // «Web» o «Proper» también son palabras de un título: solo cuentan tras el año o el
        // episodio, o delante de otra que no deja dudas.
        let tras_fecha = limpias.last().is_some_and(|p: &&str| es_fecha(p));
        let ante_clara = palabras
            .get(n + 1)
            .is_some_and(|p| es_etiqueta(&primera(&p.to_lowercase())));
        let corta = es_etiqueta(&etiqueta)
            || AMBIGUAS.contains(&etiqueta.as_str()) && (tras_fecha || ante_clara);
        if corta && !limpias.is_empty() {
            break;
        }
        limpias.push(*palabra);
    }
    let mut limpio = limpias
        .join(" ")
        .trim_end_matches([' ', '-', '('])
        .to_owned();
    if let Some((antes, ultima)) = limpio.rsplit_once(' ')
        && es_ano(ultima)
    {
        limpio = format!("{antes} ({ultima})");
    }
    if let Some(sufijo) = extension {
        limpio = format!("{limpio}{idioma}.{sufijo}");
    }
    let vale = limpio.chars().any(char::is_alphanumeric) && !limpio.starts_with('.');
    (vale && limpio != nombre).then_some(limpio)
}

/// Cómo se llama la carpeta de un torrent nuevo: como la obra, «Sintel (2010)» y no
/// «www.ejemplo.org - Sintel.2010.1080p.WEB.H264-GRUPO». `None` si no se sabe mejorar; entonces lleva el nombre del
/// torrent. Con él se reconoce luego la carpeta, que no se apunta en ningún sitio: cambiar lo que devuelve para un
/// nombre deja sin reconocer las que ya se hicieron.
#[must_use]
pub(super) fn carpeta_de_obra(nombre: &str) -> Option<String> {
    let suyo = sin_su_web(nombre);
    // Como si fuera un vídeo suelto. Una barra lo partiría en carpetas.
    let archivo = format!("{}.mkv", suyo.replace('/', " "));
    let de_la_obra = match publicacion::leer(&archivo, false).numero {
        Some(Numero::Temporadas { primera, ultima }) => {
            let serie = obra::leer(suyo, Category::Tv).titulo;
            let cuales = if primera == ultima {
                format!("Temporada {primera}")
            } else {
                format!("Temporadas {primera} a {ultima}")
            };
            // «Temporada 1» no dice de qué serie.
            let de_alguna = |p: &str| {
                p.contains(char::is_alphabetic)
                    && !["temporada", "season"].contains(&&*p.to_lowercase())
            };
            serie
                .split_whitespace()
                .any(de_alguna)
                .then(|| format!("{serie} - {cuales}"))
        }
        _ => archivo::leer(Path::new(&archivo))
            .filter(|o| o.publica && o.parte.is_none())
            .and_then(|o| Some(format!("{} ({})", o.titulo, o.año?))),
    };
    // Sin saber qué es ni nada que quitarle, el del torrent.
    let mejor = de_la_obra.or_else(|| (suyo != nombre).then(|| suyo.to_owned()))?;
    let queda = nombre_elegido(&mejor)?;
    (queda != sanitizar_nombre_carpeta(nombre)).then_some(queda)
}

/// Sin la dirección que pone delante la web de la que salió: «www.ejemplo.org - ».
fn sin_su_web(nombre: &str) -> &str {
    let Some((delante, resto)) = nombre.split_once(" - ") else {
        return nombre;
    };
    let web = delante.trim().trim_matches(['[', ']', ' ']).to_lowercase();
    let es_web = web.starts_with("www.") && !web.contains(' ') && web.matches('.').count() >= 2;
    if es_web && resto.contains(char::is_alphanumeric) {
        resto.trim_start()
    } else {
        nombre
    }
}

fn es_ano(palabra: &str) -> bool {
    palabra.len() == 4
        && palabra
            .parse::<u16>()
            .is_ok_and(|a| (1900..2100).contains(&a))
}

/// Un año o un episodio, tras los que ya no sigue el título.
fn es_fecha(palabra: &str) -> bool {
    let p = palabra.trim_matches(['(', ')']).to_lowercase();
    es_ano(&p)
        || p.strip_prefix('s').is_some_and(|resto| {
            resto.split_once('e').is_some_and(|(t, e)| {
                !t.is_empty() && t.parse::<u16>().is_ok() && e.parse::<u16>().is_ok()
            })
        })
}

/// Etiquetas que a veces son parte del título.
const AMBIGUAS: &[&str] = &["web", "proper", "nf", "dv", "hdr", "uhd", "4k", "atmos"];

fn es_etiqueta(palabra: &str) -> bool {
    const ETIQUETAS: &[&str] = &[
        "2160p", "1080p", "1080i", "720p", "576p", "480p", "hdr10", "bluray", "brrip", "bdrip",
        "bdremux", "remux", "webrip", "webdl", "hdtv", "dvdrip", "hdrip", "microhd", "x264",
        "x265", "h264", "h265", "hevc", "avc", "xvid", "divx", "av1", "10bit", "8bit", "aac",
        "ac3", "eac3", "dts", "ddp5", "dd5", "truehd", "flac", "repack", "amzn", "dsnp",
    ];
    ETIQUETAS.contains(&palabra)
}

impl RqbitEngine {
    /// Cada archivo de un torrent, con su número y donde está dentro de su carpeta.
    ///
    /// # Errors
    /// Si no está en la sesión o aún no se sabe qué trae.
    pub fn archivos_de(&self, infohash: &str) -> Result<Vec<(usize, PathBuf)>> {
        self.torrent(infohash)?
            .with_metadata(|m| {
                m.file_infos
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| !f.attrs.padding)
                    .map(|(i, f)| (i, f.relative_filename.clone()))
                    .collect()
            })
            .map_err(|_| "todavía no se sabe qué trae".into())
    }

    /// Los nombres que tiene puestos dentro.
    #[must_use]
    pub fn renombres_de(&self, infohash: &str) -> Renombres {
        self.torrent(infohash)
            .ok()
            .and_then(|h| h.with_metadata(|m| m.renames.clone()).ok())
            .unwrap_or_default()
    }

    /// Los que habrá que ponerle cuando se dé de alta otra vez.
    pub fn recordar_renombres(&self, infohash: &str, renombres: Renombres) {
        let mut guardados = candado(&self.renombres);
        if renombres.is_empty() {
            guardados.remove(infohash);
        } else {
            guardados.insert(infohash.to_owned(), renombres);
        }
    }

    pub(super) fn renombres_recordados(&self, infohash: &str) -> Renombres {
        candado(&self.renombres)
            .get(infohash)
            .cloned()
            .unwrap_or_default()
    }

    /// Los nombres que trae el `.torrent` para cada archivo.
    ///
    /// # Errors
    /// Si no está en la sesión o aún no se sabe qué trae.
    pub fn originales_de(&self, infohash: &str) -> Result<Vec<(usize, PathBuf)>> {
        self.torrent(infohash)?
            .with_metadata(|m| {
                m.info
                    .iter_file_details()
                    .enumerate()
                    .filter(|(_, f)| !f.attrs().padding)
                    .map(|(i, f)| (i, f.filename.to_pathbuf()))
                    .collect()
            })
            .map_err(|_| "todavía no se sabe qué trae".into())
    }

    /// La carpeta que es solo suya; uno de un solo archivo va en la de descargas.
    #[must_use]
    pub fn carpeta_propia_de(&self, infohash: &str) -> Option<PathBuf> {
        self.carpeta_exclusiva(infohash)
            .filter(|c| *c != self.carpeta_base)
    }

    /// El nombre que trae el `.torrent`.
    #[must_use]
    pub fn nombre_original(&self, infohash: &str) -> Option<String> {
        self.torrent(infohash).ok()?.name()
    }

    /// Llama de otra forma a lo de un torrent, en el disco y en el motor, sin volver a bajar nada.
    /// `cambios` dice qué hay dentro (como se llama ahora) y cómo se va a llamar, y se aplica en orden:
    /// primero lo de dentro de una carpeta y luego ella. `carpeta` es el nombre para la suya.
    ///
    /// # Errors
    /// Si un nombre no vale o ya lo tiene otro, no tiene carpeta suya o no se puede cambiar o apuntar.
    /// Entonces queda todo como estaba.
    pub async fn renombrar(
        &self,
        infohash: &str,
        cambios: &[(PathBuf, String)],
        carpeta: Option<&str>,
        apuntes: &dyn Apuntes,
    ) -> Result<()> {
        let _turno = self.readmision.lock().await;
        self.exigir_comprobado(infohash)?;
        let suya = self.torrent(infohash)?.output_folder().to_path_buf();
        let mut actuales = self.archivos_de(infohash)?;
        let mut todos = self.renombres_de(infohash);
        let mut traslados = Vec::new();
        // Se decide todo antes de tocar el disco.
        for (nodo, nuevo) in cambios {
            let cambio = renombrar_nodo(&actuales, nodo, nuevo)?;
            if cambio.archivos.is_empty() {
                continue;
            }
            for (indice, ruta) in &cambio.archivos {
                if let Some(archivo) = actuales.iter_mut().find(|(i, _)| i == indice) {
                    archivo.1.clone_from(ruta);
                }
            }
            todos.extend(cambio.archivos);
            traslados.push((suya.join(nodo), suya.join(cambio.destino)));
        }
        let dentro = !traslados.is_empty();
        let mut nombre = None;
        if let [(_, unico)] = actuales.as_slice()
            && dentro
        {
            nombre = unico.file_name().map(|n| n.to_string_lossy().into_owned());
        }
        let mut destino = None;
        if let Some(nuevo) = carpeta {
            let propia = self
                .carpeta_propia_de(infohash)
                .ok_or("esta descarga no tiene una carpeta suya a la que cambiar el nombre")?;
            let nuevo = nombre_elegido(nuevo).ok_or("ese nombre no vale para una carpeta")?;
            let queda = propia.with_file_name(&nuevo);
            if queda != propia {
                traslados.push((propia, queda.clone()));
                (nombre, destino) = (Some(nuevo), Some(queda));
            }
        }
        if traslados.is_empty() {
            return Ok(());
        }
        let vuelta = self.apuntar_como_esta(infohash, vuelta::comprobar(&traslados)?)?;
        let cambios = Cambios {
            carpeta: destino,
            renombres: Some(todos.clone()),
            ..Cambios::default()
        };
        let quedan = Quedan {
            renombres: dentro.then(|| todos.clone()),
            nombre: nombre.clone(),
            ruta: None,
        };
        self.llevar(infohash, &vuelta, cambios, quedan, apuntes)
            .await?;
        self.recordar_renombres(infohash, todos);
        if let Some(nombre) = nombre {
            self.recordar_nombre(infohash, &nombre);
        }
        Ok(())
    }

    /// Lo que hace falta para dejar un torrent como está ahora.
    pub(super) fn apuntar_como_esta(
        &self,
        infohash: &str,
        traslados: Vec<(PathBuf, PathBuf)>,
    ) -> Result<Vuelta> {
        let handle = self.torrent(infohash)?;
        Ok(Vuelta {
            traslados,
            carpeta: handle.output_folder().to_path_buf(),
            renombres: self.renombres_de(infohash),
            torrent: STANDARD.encode(bytes_con_sus_rastreadores(&handle)?),
            entrada: self
                .sesion
                .as_deref()
                .and_then(|s| vuelta::entrada(s, infohash)),
        })
    }

    /// Mueve en el disco lo que diga `vuelta`, da de alta otra vez con `cambios` y lo apunta. Con el
    /// turno de las readmisiones cogido.
    async fn llevar(
        &self,
        infohash: &str,
        vuelta: &Vuelta,
        cambios: Cambios,
        quedan: Quedan,
        apuntes: &dyn Apuntes,
    ) -> Result<()> {
        let handle = self.torrent(infohash)?;
        let estaba_parado = handle.is_paused();
        apuntes.empezar(vuelta)?;
        let fin = async {
            if !estaba_parado {
                self.session
                    .pause(&handle)
                    .await
                    .o_falla("No se pudo pausar el torrent")?;
            }
            vuelta.mover()?;
            let cambios = Cambios {
                pausado: Some(estaba_parado),
                ..cambios
            };
            self.readmitir_con_turno(infohash, cambios, || {
                vuelta.deshacer();
            })
            .await?;
            apuntes.terminar(&Quedan {
                ruta: self.ruta(infohash),
                ..quedan
            })
        }
        .await;
        if let Err(error) = fin {
            return Err(self
                .volver(infohash, vuelta, estaba_parado, apuntes, error)
                .await);
        }
        // La orden acaba cuando admite la siguiente. Si la comprobación falla, el torrent queda
        // con su error a la vista y los nombres ya están puestos.
        let _ = self.torrent(infohash)?.wait_until_initialized().await;
        Ok(())
    }

    /// Deja un torrent como dice `vuelta` tras `error`, que es lo que devuelve para contarlo. Si no se
    /// puede, lo apuntado se queda y se deshace al abrir la sesión la próxima vez. Con el turno de las
    /// readmisiones cogido.
    pub(super) async fn volver(
        &self,
        infohash: &str,
        vuelta: &Vuelta,
        estaba_parado: bool,
        apuntes: &dyn Apuntes,
        error: Box<dyn std::error::Error + Send + Sync>,
    ) -> Box<dyn std::error::Error + Send + Sync> {
        let vuelto = async {
            let handle = self.torrent(infohash)?;
            let cambiado = handle.output_folder() != vuelta.carpeta
                || self.renombres_de(infohash) != vuelta.renombres;
            if cambiado {
                // Aún puede estar comprobando los datos, y así no se deja pausar.
                let _ = handle.wait_until_initialized().await;
                if !handle.is_paused() {
                    self.session
                        .pause(&handle)
                        .await
                        .o_falla("No se pudo pausar el torrent")?;
                }
            }
            if !vuelta.deshacer() {
                return Err("no ha vuelto todo a su sitio".into());
            }
            if cambiado {
                let cambios = Cambios {
                    carpeta: Some(vuelta.carpeta.clone()),
                    renombres: Some(vuelta.renombres.clone()),
                    pausado: Some(estaba_parado),
                    // Lo que se sabía del disco puede ser de una copia que no salió bien.
                    comprobar_todo: true,
                };
                self.readmitir_con_turno(infohash, cambios, || ()).await?;
                let _ = self.torrent(infohash)?.wait_until_initialized().await;
            } else if !estaba_parado && handle.is_paused() {
                self.session
                    .unpause(&handle)
                    .await
                    .o_falla("No se pudo continuar el torrent")?;
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        }
        .await;
        match vuelto {
            Ok(()) => {
                // Si no se puede borrar, al abrir la próxima vez no habrá nada que deshacer.
                let _ = apuntes.olvidar();
                error
            }
            Err(otro) => {
                undaload_sistema::diario::anotar("torrents", otro);
                format!(
                    "{}. Tampoco se ha podido dejar como estaba: cierra Undaload y vuelve a abrirla, y \
                     se recoloca solo",
                    crate::fallos::causa(&error)
                )
                .into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lista() -> Vec<(usize, PathBuf)> {
        ["Temporada 1/e01.mkv", "Temporada 1/e02.mkv", "leeme.txt"]
            .iter()
            .enumerate()
            .map(|(i, r)| (i, PathBuf::from(r)))
            .collect()
    }

    /// Con esto se reconocen las carpetas ya hechas: si una línea cambia, las de esa forma se dejan de reconocer.
    #[test]
    fn la_carpeta_se_llama_como_la_obra() {
        for (torrent, carpeta) in [
            (
                "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD",
                Some("Sintel (2010)"),
            ),
            (
                "[ www.ejemplo.com ] - Tears of Steel (2012) 720p",
                Some("Tears of Steel (2012)"),
            ),
            (
                "Pioneer.One.S01.720p.WEB-GRUPO",
                Some("Pioneer One - Temporada 1"),
            ),
            (
                "www.ejemplo.org - Curso de guitarra",
                Some("Curso de guitarra"),
            ),
            // De lo que no se sabe qué es, el suyo.
            ("Kevin MacLeod - Royalty Free [FLAC]", None),
            ("Sintel (2010)", None),
            ("Sintel", None),
            ("Temporada 1", None),
            ("ubuntu-26.10-desktop-amd64", None),
            ("../../fuera", None),
        ] {
            assert_eq!(carpeta_de_obra(torrent).as_deref(), carpeta, "{torrent}");
        }
        let hecha = |n: &str| PathBuf::from("/d/Cine").join(n);
        let uindex = "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD";
        assert!(es_su_carpeta(&hecha("Sintel (2010)"), uindex));
        assert!(es_su_carpeta(&hecha("Sintel (2010) (2)"), uindex));
        assert!(es_su_carpeta(&hecha(uindex), uindex), "las de antes");
        assert!(!es_su_carpeta(&hecha("Sintel"), uindex));
    }

    #[test]
    fn renombrar_conserva_la_extension_y_arrastra_la_carpeta() {
        let uno =
            renombrar_nodo(&lista(), Path::new("Temporada 1/e01.mkv"), "Piloto").expect("archivo");
        assert_eq!(uno.destino, Path::new("Temporada 1/Piloto.mkv"));
        assert_eq!(uno.archivos.len(), 1);
        let otra = renombrar_nodo(&lista(), Path::new("leeme.txt"), "Notas.pdf").expect("ext");
        assert_eq!(otra.destino, Path::new("Notas.pdf.txt"));
        let carpeta = renombrar_nodo(&lista(), Path::new("Temporada 1"), "T1").expect("carpeta");
        assert_eq!(carpeta.archivos[&1], Path::new("T1/e02.mkv"));
        assert_eq!(carpeta.archivos.len(), 2);
    }

    #[test]
    fn no_se_pisa_ni_se_sale_de_su_carpeta() {
        let con = |nodo: &str, nuevo: &str| renombrar_nodo(&lista(), Path::new(nodo), nuevo);
        assert!(con("Temporada 1/e01.mkv", "E02").is_err());
        assert!(con("Temporada 1", "leeme.TXT").is_err());
        assert!(con("no está", "x").is_err());
        assert!(con("leeme.txt", "  ").is_err());
        let fuera = con("leeme.txt", "../../fuera").expect("saneado");
        assert_eq!(fuera.destino.components().count(), 1, "{fuera:?}");
        // Cambiar solo las mayúsculas no es chocar consigo mismo.
        assert_eq!(
            con("leeme.txt", "LEEME").expect("mayúsculas").destino,
            Path::new("LEEME.txt")
        );
    }

    #[test]
    fn el_nombre_limpio_quita_las_etiquetas_y_no_toca_lo_que_ya_esta_bien() {
        let limpio = |n| nombre_limpio(n, true);
        assert_eq!(
            limpio("Sintel.2010.1080p.BluRay.x264-GRUPO.mkv").as_deref(),
            Some("Sintel (2010).mkv")
        );
        assert_eq!(
            limpio("[web] Frieren_S01E01_720p [ES].mp4").as_deref(),
            Some("Frieren S01E01.mp4")
        );
        assert_eq!(
            limpio("La.Serie.S01E02.720p.WEB-GRUPO.es.srt").as_deref(),
            Some("La Serie S01E02.es.srt")
        );
        assert_eq!(limpio("Big Buck Bunny.mkv"), None);
        assert_eq!(limpio("Charlotte's Web.mkv"), None);
        assert_eq!(limpio("A Proper Story.mkv"), None);
        assert_eq!(
            limpio("Obra.2020.WEB.x264.mkv").as_deref(),
            Some("Obra (2020).mkv")
        );
        assert_eq!(
            limpio("Obra.S01E02.PROPER.720p.mkv").as_deref(),
            Some("Obra S01E02.mkv")
        );
        assert_eq!(limpio("1984.epub"), None);
        assert_eq!(
            nombre_limpio("Ubuntu.24.04.desktop", false).as_deref(),
            Some("Ubuntu 24 04 desktop")
        );
    }
}

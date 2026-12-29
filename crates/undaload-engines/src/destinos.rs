//! Qué programas de este Mac abren modelos de IA y en qué carpeta los busca cada uno.
//!
//! Un modelo se deja donde su programa ya mira, y una sola vez. Las carpetas se encuentran por lo que cada
//! programa deja escrito, sin abrirlo ni preguntarle nada.
//!
//! La persona puede tener dicho dónde van sus modelos en `~/.config/modelos-locales/rutas.env`. Es un guion
//! de la terminal con un «si el disco está, aquí; si no, allí»: no se ejecuta, se lee, y se toma siempre
//! la primera de las dos. Si ese disco no está conectado se para y se dice: guardarlo en otro sitio sería
//! justo lo que no quiere.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use undaload_sources::cuentas::Sitio;
use undaload_sources::explorar::{Archivo, Clase, Opcion, Pieza, Tarjeta};

use crate::Result;
use crate::directa::sanear_nombre;
use crate::salud;

/// Un programa que abre modelos, o una carpeta donde se guardan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Programa {
    /// LM Studio.
    LmStudio,
    /// Ollama.
    Ollama,
    /// `ComfyUI`.
    ComfyUi,
    /// Stability Matrix.
    StabilityMatrix,
    /// La caché que comparten los programas de Hugging Face.
    CacheHf,
    /// La carpeta de modelos de la persona.
    Carpeta,
    /// «Modelos», dentro de las descargas.
    Descargas,
}

impl Programa {
    /// Todos.
    pub const TODOS: [Self; 7] = [
        Self::LmStudio,
        Self::Ollama,
        Self::ComfyUi,
        Self::StabilityMatrix,
        Self::CacheHf,
        Self::Carpeta,
        Self::Descargas,
    ];

    /// Con qué se guarda.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::LmStudio => "lm-studio",
            Self::Ollama => "ollama",
            Self::ComfyUi => "comfyui",
            Self::StabilityMatrix => "stability-matrix",
            Self::CacheHf => "cache-hf",
            Self::Carpeta => "carpeta",
            Self::Descargas => "descargas",
        }
    }

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::LmStudio => t!("LM Studio"),
            Self::Ollama => t!("Ollama"),
            Self::ComfyUi => "ComfyUI",
            Self::StabilityMatrix => t!("Stability Matrix"),
            Self::CacheHf => t!("Caché de Hugging Face"),
            Self::Carpeta => t!("Tu carpeta de modelos"),
            Self::Descargas => t!("Descargas"),
        }
    }
}

/// Un sitio donde dejar un modelo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destino {
    /// De quién es.
    pub programa: Programa,
    /// Su carpeta de modelos.
    pub raiz: PathBuf,
}

/// Lo que hay en este Mac.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sitios {
    /// Dónde se puede dejar un modelo.
    pub destinos: Vec<Destino>,
    /// El disco que la persona eligió para sus modelos y que ahora no está.
    pub falta_disco: Option<String>,
    /// Está Draw Things: importa los modelos desde su propio menú, y nadie más puede ponérselos.
    pub draw_things: bool,
}

/// Mira qué programas hay. `casa` es la carpeta de la persona; `elegida`, su carpeta de modelos si la ha
/// puesto en la app, y `descargas`, la de la app.
#[must_use]
pub fn detectar(casa: &Path, elegida: Option<&Path>, descargas: &Path) -> Sitios {
    let mut sitios = Sitios {
        draw_things: Path::new("/Applications/Draw Things.app").exists()
            || casa.join("Applications/Draw Things.app").exists(),
        ..Sitios::default()
    };
    let mut poner = |programa, raiz: Option<PathBuf>| {
        if let Some(raiz) = raiz {
            sitios.destinos.push(Destino { programa, raiz });
        }
    };
    let apoyo = casa.join("Library/Application Support");
    poner(Programa::LmStudio, lm_studio(casa));
    let ollama = casa.join(".ollama/models");
    poner(
        Programa::Ollama,
        ollama.join("blobs").is_dir().then_some(ollama),
    );
    poner(Programa::ComfyUi, comfyui(casa, &apoyo));
    poner(Programa::StabilityMatrix, stability_matrix(casa, &apoyo));

    let rutas = std::fs::read_to_string(casa.join(".config/modelos-locales/rutas.env"))
        .ok()
        .map(|texto| Rutas::leer(&texto, casa));
    let cache = casa.join(".cache/huggingface/hub");
    let (cache, suya) = match rutas {
        Some(r) => {
            sitios.falta_disco = r
                .todas()
                .find_map(salud::volumen_ausente)
                // Con otra carpeta elegida en la app, manda esa.
                .filter(|_| elegida.is_none());
            (r.cache.or(Some(cache)), r.carpeta)
        }
        None => (Some(cache), None),
    };
    let mut poner = |programa, raiz: Option<PathBuf>| {
        if let Some(raiz) = raiz {
            sitios.destinos.push(Destino { programa, raiz });
        }
    };
    poner(Programa::CacheHf, cache.filter(|c| c.is_dir()));
    let suya = elegida.map(Path::to_path_buf).or(suya);
    poner(Programa::Carpeta, suya.filter(|c| c.is_dir()));
    poner(Programa::Descargas, Some(descargas.join("Modelos")));
    sitios
}

/// Su carpeta de modelos está en sus ajustes; de fábrica, en `~/.lmstudio/models`.
fn lm_studio(casa: &Path) -> Option<PathBuf> {
    let base = [".lmstudio", ".cache/lm-studio"]
        .map(|c| casa.join(c))
        .into_iter()
        .find(|c| c.is_dir())?;
    let dicha = leer_json(&base.join("settings.json"))
        .and_then(|v| v["downloadsFolder"].as_str().map(PathBuf::from))
        .filter(|r| r.is_absolute());
    Some(dicha.unwrap_or_else(|| base.join("models")))
}

/// La app de escritorio apunta dónde se instaló; quien lo instala a mano suele ponerlo en su carpeta.
fn comfyui(casa: &Path, apoyo: &Path) -> Option<PathBuf> {
    let dicha = leer_json(&apoyo.join("ComfyUI/config.json"))
        .and_then(|v| v["basePath"].as_str().map(PathBuf::from));
    dicha
        .into_iter()
        .chain([casa.join("Documents/ComfyUI"), casa.join("ComfyUI")])
        .map(|r| r.join("models"))
        .find(|r| r.is_dir())
}

fn stability_matrix(casa: &Path, apoyo: &Path) -> Option<PathBuf> {
    let suyas = [
        apoyo.join("StabilityMatrix"),
        casa.join(".config/StabilityMatrix"),
    ];
    let dicha = suyas.iter().find_map(|s| {
        let v = leer_json(&s.join("library.json"))?;
        v["LibraryPath"].as_str().map(PathBuf::from)
    });
    dicha
        .into_iter()
        .chain(suyas.iter().cloned())
        .find(|r| r.join("settings.json").is_file() && r.join("Models").is_dir())
        .map(|r| r.join("Models"))
}

fn leer_json(ruta: &Path) -> Option<Value> {
    const TOPE: u64 = 4 * 1024 * 1024;
    let ocupa = std::fs::metadata(ruta).ok()?.len();
    if ocupa > TOPE {
        return None;
    }
    // Hay programas de Windows que escriben una marca delante.
    let texto = std::fs::read_to_string(ruta).ok()?;
    serde_json::from_str(texto.trim_start_matches('\u{feff}')).ok()
}

/// Lo que dice `rutas.env`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Rutas {
    /// `HF_HUB_CACHE`.
    cache: Option<PathBuf>,
    /// `MODELOS_LOCALES`.
    carpeta: Option<PathBuf>,
    /// Las que comprueba con `[ -d … ]` antes de usarlas: son las que la persona prefiere.
    comprobadas: Vec<PathBuf>,
}

impl Rutas {
    /// Lee el guion sin ejecutarlo. De cada nombre vale la primera vez que aparece: es la que va en el
    /// «si el disco está».
    fn leer(texto: &str, casa: &Path) -> Self {
        let mut rutas = Self::default();
        for renglon in texto.lines() {
            let renglon = renglon.trim();
            if renglon.starts_with('#') {
                continue;
            }
            if let Some((_, detras)) = renglon.split_once("-d ") {
                rutas.comprobadas.extend(ruta_escrita(detras, casa));
                continue;
            }
            let asigna = renglon.strip_prefix("export ").unwrap_or(renglon);
            let Some((nombre, valor)) = asigna.split_once('=') else {
                continue;
            };
            let sitio = match nombre {
                "HF_HUB_CACHE" => &mut rutas.cache,
                "MODELOS_LOCALES" => &mut rutas.carpeta,
                _ => continue,
            };
            if sitio.is_none() {
                *sitio = ruta_escrita(valor, casa);
            }
        }
        rutas
    }

    fn todas(&self) -> impl Iterator<Item = &Path> {
        self.comprobadas
            .iter()
            .chain(&self.cache)
            .chain(&self.carpeta)
            .map(PathBuf::as_path)
    }
}

/// `"$HOME/AI/models"   # comentario` → la ruta. Con cualquier otra cosa por medio, nada.
fn ruta_escrita(texto: &str, casa: &Path) -> Option<PathBuf> {
    let texto = texto.trim();
    let valor = match texto.chars().next()? {
        c @ ('"' | '\'') => texto[1..].split(c).next()?,
        _ => texto.split([' ', ';', ']', '#']).next()?,
    };
    let valor = ["${HOME}", "$HOME", "~"]
        .iter()
        .find_map(|h| valor.strip_prefix(h))
        .map_or_else(
            || PathBuf::from(valor),
            |resto| casa.join(resto.trim_start_matches('/')),
        );
    let limpia = valor.is_absolute()
        && !valor.to_string_lossy().contains(['$', '`'])
        && !valor.components().any(|c| c == Component::ParentDir);
    limpia.then_some(valor)
}

/// En qué carpeta de `ComfyUI` va cada pieza.
fn en_comfyui(raiz: &Path, pieza: Pieza) -> PathBuf {
    let nombres: &[&str] = match pieza {
        Pieza::Modelo | Pieza::Ajustes => &["checkpoints"],
        // Las instalaciones de hace tiempo las llaman de otra manera.
        Pieza::Difusion => &["diffusion_models", "unet"],
        Pieza::Codificador => &["text_encoders", "clip"],
        Pieza::Lora => &["loras"],
        Pieza::ControlNet => &["controlnet"],
        Pieza::Vae => &["vae"],
        Pieza::Vision => &["clip_vision"],
        Pieza::Ampliador => &["upscale_models"],
    };
    nombres
        .iter()
        .map(|n| raiz.join(n))
        .find(|r| r.is_dir())
        .unwrap_or_else(|| raiz.join(nombres[0]))
}

fn en_stability_matrix(raiz: &Path, pieza: Pieza) -> PathBuf {
    raiz.join(match pieza {
        Pieza::Modelo | Pieza::Ajustes => "StableDiffusion",
        Pieza::Difusion => "DiffusionModels",
        Pieza::Codificador => "TextEncoders",
        Pieza::Lora => "Lora",
        Pieza::ControlNet => "ControlNet",
        Pieza::Vae => "VAE",
        Pieza::Vision => "ClipVision",
        Pieza::Ampliador => "ESRGAN",
    })
}

/// ¿Es de los que abren los programas de imagen?
fn de_imagen(clase: Clase) -> bool {
    matches!(
        clase,
        Clase::Imagen
            | Clase::Video
            | Clase::Musica
            | Clase::Lora
            | Clase::ControlNet
            | Clase::Vae
            | Clase::Ampliar
            | Clase::Adultos
    )
}

fn es_gguf(a: &Archivo) -> bool {
    a.ruta.to_ascii_lowercase().ends_with(".gguf")
}

impl Destino {
    /// ¿Abre su programa esta opción de este modelo?
    #[must_use]
    pub fn admite(&self, t: &Tarjeta, o: &Opcion) -> bool {
        let gguf = o.archivos.first().is_some_and(es_gguf);
        match self.programa {
            // Lo que no es GGUF lo abre si está hecho para los Mac.
            Programa::LmStudio => {
                t.clase == Clase::Chat && (gguf || o.juntos && t.autor == "mlx-community")
            }
            // Solo sabe de los que le puede explicar Hugging Face, y de los que van en un archivo.
            Programa::Ollama => {
                t.clase == Clase::Chat
                    && gguf
                    && t.sitio == Sitio::HuggingFace
                    && o.archivos
                        .iter()
                        .filter(|a| a.pieza == Pieza::Modelo)
                        .count()
                        == 1
            }
            Programa::ComfyUi | Programa::StabilityMatrix => de_imagen(t.clase) && !o.juntos,
            Programa::CacheHf => t.sitio == Sitio::HuggingFace && o.juntos && t.revision.is_some(),
            Programa::Carpeta | Programa::Descargas => true,
        }
    }

    /// Dónde queda un archivo.
    #[must_use]
    pub fn lugar(&self, t: &Tarjeta, o: &Opcion, a: &Archivo) -> PathBuf {
        let nombre = sanear_nombre(a.nombre());
        let suya = |raiz: PathBuf| {
            if o.juntos {
                por_dentro(&raiz, &a.ruta)
            } else {
                raiz.join(&nombre)
            }
        };
        match self.programa {
            Programa::LmStudio => suya(
                self.raiz
                    .join(sanear_nombre(&t.autor))
                    .join(sanear_nombre(ultimo(&t.id, &t.nombre))),
            ),
            Programa::ComfyUi => en_comfyui(&self.raiz, a.pieza).join(nombre),
            Programa::StabilityMatrix => en_stability_matrix(&self.raiz, a.pieza).join(nombre),
            Programa::CacheHf => por_dentro(
                &self
                    .raiz
                    .join(format!("models--{}", t.id.replace('/', "--")))
                    .join("snapshots")
                    .join(sanear_nombre(t.revision.as_deref().unwrap_or_default())),
                &a.ruta,
            ),
            // Ollama guarda cada archivo con su huella por nombre.
            Programa::Ollama => self.raiz.join("blobs").join(format!(
                "sha256-{}",
                sanear_nombre(a.sha256.as_deref().unwrap_or_default())
            )),
            Programa::Carpeta | Programa::Descargas => {
                suya(self.raiz.join(sanear_nombre(ultimo(&t.id, &t.nombre))))
            }
        }
    }

    /// ¿Está ya ahí, entero? Se mira por su nombre y lo que mide.
    #[must_use]
    pub fn lo_tiene(&self, t: &Tarjeta, o: &Opcion) -> bool {
        !o.archivos.is_empty()
            && o.archivos.iter().all(|a| {
                std::fs::metadata(self.lugar(t, o, a))
                    .is_ok_and(|m| m.is_file() && a.tamano.is_none_or(|t| t == m.len()))
            })
    }
}

/// El nombre de la carpeta de un modelo: el del repositorio o, en Civitai, el que le ha puesto su autor.
fn ultimo<'a>(id: &'a str, nombre: &'a str) -> &'a str {
    id.rsplit_once('/').map_or(nombre, |(_, n)| n)
}

/// Una ruta de dentro de un repositorio, tramo a tramo, sin que ninguno pueda salir de `raiz`.
fn por_dentro(raiz: &Path, ruta: &str) -> PathBuf {
    ruta.split('/')
        .filter(|t| !matches!(*t, "" | "." | ".."))
        .fold(raiz.to_path_buf(), |r, t| r.join(sanear_nombre(t)))
}

impl Sitios {
    /// Los que sirven para esta opción, el que más conviene delante.
    #[must_use]
    pub fn para(&self, t: &Tarjeta, o: &Opcion) -> Vec<&Destino> {
        self.destinos.iter().filter(|d| d.admite(t, o)).collect()
    }

    /// Dónde está ya, si alguno lo tiene.
    #[must_use]
    pub fn quien_lo_tiene(&self, t: &Tarjeta, o: &Opcion) -> Option<&Destino> {
        self.destinos.iter().find(|d| d.lo_tiene(t, o))
    }
}

/// Lo que necesita Ollama para reconocer un modelo, según Hugging Face: cómo se conversa con él y con qué
/// ajustes. Las piezas pequeñas se bajan aparte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifiesto {
    texto: String,
    /// Las piezas que no son el modelo: huella y lo que miden.
    pub piezas: Vec<(String, u64)>,
    grandes: Vec<String>,
}

/// Lo más que mide una de las piezas pequeñas.
pub const PIEZA_DE_OLLAMA: u64 = 1024 * 1024;

/// De qué dirección sale el manifiesto de esa compresión.
#[must_use]
pub fn url_de_manifiesto(t: &Tarjeta, o: &Opcion) -> String {
    format!("https://huggingface.co/v2/{}/manifests/{}", t.id, o.nombre)
}

/// De dónde sale una de sus piezas.
#[must_use]
pub fn url_de_pieza(t: &Tarjeta, huella: &str) -> String {
    format!("https://huggingface.co/v2/{}/blobs/sha256:{huella}", t.id)
}

impl Manifiesto {
    /// Lo lee y comprueba que habla de los mismos archivos que se han bajado.
    ///
    /// # Errors
    /// Si no se entiende o es de otro modelo.
    pub fn leer(texto: &str, o: &Opcion) -> Result<Self> {
        const OTRO: &str = "Hugging Face no da a Ollama los datos de este modelo";
        let v: Value = serde_json::from_str(texto).map_err(|_| OTRO)?;
        let (mut piezas, mut grandes) = (Vec::new(), Vec::new());
        let capas = v["layers"].as_array().ok_or(OTRO)?;
        for capa in capas.iter().chain([&v["config"]]) {
            let huella = capa["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(OTRO)?
                .to_ascii_lowercase();
            let mide = capa["size"].as_u64().ok_or(OTRO)?;
            if o.archivos
                .iter()
                .any(|a| a.sha256.as_deref() == Some(huella.as_str()))
            {
                grandes.push(huella);
            } else if mide <= PIEZA_DE_OLLAMA {
                piezas.push((huella, mide));
            } else {
                return Err(OTRO.into());
            }
        }
        if grandes.is_empty() {
            return Err(OTRO.into());
        }
        Ok(Self {
            texto: texto.to_owned(),
            piezas,
            grandes,
        })
    }

    /// Lo apunta en Ollama, que ya tiene el archivo grande en su almacén. `piezas` es lo que se ha bajado
    /// de las pequeñas.
    ///
    /// # Errors
    /// Si falta algo, no coincide con su huella o no se puede escribir.
    pub fn apuntar(
        &self,
        raiz: &Path,
        t: &Tarjeta,
        o: &Opcion,
        piezas: &[(String, Vec<u8>)],
    ) -> Result<()> {
        let blobs = raiz.join("blobs");
        for (huella, _) in &self.piezas {
            let (_, bytes) = piezas
                .iter()
                .find(|(h, _)| h == huella)
                .ok_or("falta una pieza del modelo para Ollama")?;
            if crate::hash::sha256_bytes(bytes) != *huella {
                return Err("una pieza del modelo no es la que publica Hugging Face".into());
            }
            let sitio = blobs.join(format!("sha256-{huella}"));
            if !sitio.exists() {
                crate::guardado::guardar(&sitio, bytes)?;
            }
        }
        if !self
            .grandes
            .iter()
            .all(|h| blobs.join(format!("sha256-{h}")).exists())
        {
            return Err("no se encuentra el modelo descargado".into());
        }
        // El manifiesto, al final: hasta que está, Ollama no sabe nada.
        if ollama_tiene_otro(raiz, t, o) {
            return Err("Ollama ya tiene otra versión con ese nombre".into());
        }
        let sitio = manifiesto_en(raiz, t, o).ok_or("el modelo no tiene autor")?;
        if let Some(carpeta) = sitio.parent() {
            salud::crear_carpeta_segura(carpeta)?;
        }
        crate::guardado::guardar(&sitio, self.texto.as_bytes())?;
        Ok(())
    }
}

/// Apunta en la caché de Hugging Face qué revisión es la de ahora, si no lo había hecho nadie: así los
/// programas la encuentran sin preguntar.
///
/// # Errors
/// Si no se puede escribir.
pub fn apuntar_revision(raiz: &Path, t: &Tarjeta) -> Result<()> {
    let Some(revision) = &t.revision else {
        return Ok(());
    };
    let refs = raiz
        .join(format!("models--{}", t.id.replace('/', "--")))
        .join("refs");
    let sitio = refs.join("main");
    if !sitio.exists() {
        salud::crear_carpeta_segura(&refs)?;
        crate::guardado::guardar(&sitio, revision.as_bytes())?;
    }
    Ok(())
}

/// La huella que da git a un archivo: así firma Hugging Face los que no guarda aparte.
#[must_use]
pub fn huella_de_git(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    crate::hash::hexadecimal(&h.finalize())
}

/// ¿Es lo que hay en `ruta` ese archivo, por su huella? Lo lee entero.
#[must_use]
pub fn es_ese_archivo(a: &Archivo, ruta: &Path) -> bool {
    match (&a.sha256, &a.git) {
        (Some(h), _) => crate::hash::sha256_archivo(ruta).is_ok_and(|suya| suya == *h),
        // Con la de git solo van los pequeños.
        (None, Some(_)) => std::fs::read(ruta).is_ok_and(|bytes| es_el_que_se_vio(a, &bytes)),
        (None, None) => false,
    }
}

/// Pone `origen` justo en `lugar`, en el mismo disco. Si ahí ya hay algo, no lo toca.
///
/// # Errors
/// Si está ocupado o no se puede escribir ahí.
pub fn poner(origen: &Path, lugar: &Path) -> std::io::Result<()> {
    if let Some(carpeta) = lugar.parent() {
        salud::crear_carpeta_segura(carpeta)?;
    }
    crate::directa::mover_a_libre(origen, lugar)
}

/// ¿Tiene ya Ollama, con el nombre que llevaría este, un modelo con otros archivos?
#[must_use]
pub fn ollama_tiene_otro(raiz: &Path, t: &Tarjeta, o: &Opcion) -> bool {
    let Some(sitio) = manifiesto_en(raiz, t, o) else {
        return false;
    };
    std::fs::read_to_string(sitio).is_ok_and(|texto| {
        o.archivos
            .iter()
            .filter_map(|a| a.sha256.as_deref())
            .any(|huella| !texto.contains(huella))
    })
}

fn manifiesto_en(raiz: &Path, t: &Tarjeta, o: &Opcion) -> Option<PathBuf> {
    let (autor, nombre) = t.id.split_once('/')?;
    Some(
        raiz.join("manifests/hf.co")
            .join(sanear_nombre(autor))
            .join(sanear_nombre(nombre))
            .join(sanear_nombre(&o.nombre)),
    )
}

/// ¿Es ese archivo lo que se vio al elegirlo?
#[must_use]
pub fn es_el_que_se_vio(a: &Archivo, bytes: &[u8]) -> bool {
    match (&a.sha256, &a.git) {
        (Some(h), _) => crate::hash::sha256_bytes(bytes) == *h,
        (None, Some(h)) => huella_de_git(bytes) == *h,
        (None, None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directa::pruebas::dir_temporal;
    use undaload_sources::explorar::Licencia;

    fn tarjeta(sitio: Sitio, id: &str, clase: Clase) -> Tarjeta {
        Tarjeta {
            sitio,
            id: id.to_owned(),
            nombre: "Faro: v1/2".to_owned(),
            autor: id.split('/').next().unwrap_or_default().to_owned(),
            clase,
            muestras: Vec::new(),
            base: None,
            licencia: Licencia::default(),
            condiciones: None,
            bajadas: 0,
            gusta: 0,
            publicado: None,
            millones: None,
            ocupa: None,
            a_ojo: false,
            disparadores: Vec::new(),
            adultos: false,
            revision: Some("a".repeat(40)),
            web: String::new(),
        }
    }

    fn archivo(ruta: &str, pieza: Pieza, datos: &[u8]) -> Archivo {
        Archivo {
            ruta: ruta.to_owned(),
            url: String::new(),
            tamano: Some(datos.len() as u64),
            sha256: Some(crate::hash::sha256_bytes(datos)),
            git: None,
            pieza,
        }
    }

    fn opcion(nombre: &str, juntos: bool, archivos: Vec<Archivo>) -> Opcion {
        Opcion {
            nombre: nombre.to_owned(),
            explicacion: "",
            archivos,
            juntos,
            recomendada: false,
            con_codigo: false,
        }
    }

    fn escribir(ruta: &Path, texto: &str) {
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(ruta, texto).expect("escribir");
    }

    #[test]
    fn cada_programa_se_encuentra_por_lo_que_deja_escrito() {
        let casa = dir_temporal("destinos");
        let descargas = casa.join("Downloads");
        let nada = detectar(&casa, None, &descargas);
        assert_eq!(nada.destinos.len(), 1);
        assert_eq!(nada.destinos[0].raiz, descargas.join("Modelos"));

        let otra = casa.join("Disco/LM");
        escribir(
            &casa.join(".lmstudio/settings.json"),
            &format!(r#"{{"downloadsFolder":"{}"}}"#, otra.display()),
        );
        std::fs::create_dir_all(casa.join(".ollama/models/blobs")).unwrap();
        let comfy = casa.join("Trabajo/Comfy");
        std::fs::create_dir_all(comfy.join("models/unet")).unwrap();
        escribir(
            &casa.join("Library/Application Support/ComfyUI/config.json"),
            &format!(r#"{{"basePath":"{}"}}"#, comfy.display()),
        );
        let matriz = casa.join("Matriz");
        escribir(&matriz.join("settings.json"), "{}");
        std::fs::create_dir_all(matriz.join("Models")).unwrap();
        escribir(
            &casa.join("Library/Application Support/StabilityMatrix/library.json"),
            &format!("\u{feff}{{\"LibraryPath\":\"{}\"}}", matriz.display()),
        );
        std::fs::create_dir_all(casa.join(".cache/huggingface/hub")).unwrap();
        let mia = casa.join("Mis modelos");
        std::fs::create_dir_all(&mia).unwrap();

        let s = detectar(&casa, Some(&mia), &descargas);
        let raiz = |p| {
            let d = s.destinos.iter().find(|d| d.programa == p);
            d.map(|d| d.raiz.clone())
        };
        assert_eq!(raiz(Programa::LmStudio), Some(otra));
        assert_eq!(raiz(Programa::Ollama), Some(casa.join(".ollama/models")));
        assert_eq!(raiz(Programa::ComfyUi), Some(comfy.join("models")));
        assert_eq!(raiz(Programa::StabilityMatrix), Some(matriz.join("Models")));
        assert_eq!(
            raiz(Programa::CacheHf),
            Some(casa.join(".cache/huggingface/hub"))
        );
        assert_eq!(raiz(Programa::Carpeta), Some(mia));
        assert_eq!(s.falta_disco, None);
        let _ = std::fs::remove_dir_all(&casa);
    }

    /// Como el de la persona: con el disco puesto, allí; si no, en el del Mac.
    const GUION: &str = r#"# HF_HUB_CACHE="/no/vale"
MODELOS_LOCALES="$HOME/AI/models"   # vista mezclada
export MODELOS_LOCALES
if [ -d "/Volumes/UNDALOAD_NO_ESTA/AI/hub" ]; then
  export HF_HUB_CACHE="/Volumes/UNDALOAD_NO_ESTA/AI/hub"
else
  export HF_HUB_CACHE="$HOME/.cache/huggingface/hub"
fi
"#;

    #[test]
    fn del_guion_manda_la_primera_y_sin_su_disco_se_para() {
        let casa = dir_temporal("rutas");
        let r = Rutas::leer(GUION, &casa);
        assert_eq!(
            r.cache,
            Some(PathBuf::from("/Volumes/UNDALOAD_NO_ESTA/AI/hub"))
        );
        assert_eq!(r.carpeta, Some(casa.join("AI/models")));

        escribir(&casa.join(".config/modelos-locales/rutas.env"), GUION);
        std::fs::create_dir_all(casa.join("AI/models")).unwrap();
        std::fs::create_dir_all(casa.join(".cache/huggingface/hub")).unwrap();
        let descargas = casa.join("Downloads");
        let s = detectar(&casa, None, &descargas);
        assert_eq!(s.falta_disco.as_deref(), Some("UNDALOAD_NO_ESTA"));
        // No se cuela la del Mac, que es la de «si no está».
        assert!(!s.destinos.iter().any(|d| d.programa == Programa::CacheHf));
        // Si la persona elige otra carpeta en la app, se hace lo que diga.
        let elegida = casa.join("AI/models");
        assert_eq!(
            detectar(&casa, Some(&elegida), &descargas).falta_disco,
            None
        );
        let _ = std::fs::remove_dir_all(&casa);
    }

    #[test]
    fn una_ruta_rara_no_se_toma() {
        let casa = Path::new("/Users/ola");
        let lee = |t: &str| ruta_escrita(t, casa);
        assert_eq!(lee("\"$HOME/IA\" # x"), Some(casa.join("IA")));
        assert_eq!(lee("~/IA; then"), Some(casa.join("IA")));
        assert_eq!(
            lee("'/Volumes/D/a b'"),
            Some(PathBuf::from("/Volumes/D/a b"))
        );
        for mala in [
            "$(rm -rf x)",
            "\"$OTRA/x\"",
            "relativa",
            "/a/../b",
            "\"`x`\"",
            "",
        ] {
            assert_eq!(lee(mala), None, "{mala}");
        }
    }

    #[test]
    fn cada_pieza_va_a_la_carpeta_donde_se_busca() {
        let casa = dir_temporal("lugares");
        let comfy = Destino {
            programa: Programa::ComfyUi,
            raiz: casa.join("models"),
        };
        std::fs::create_dir_all(casa.join("models/clip")).unwrap();
        let t = tarjeta(Sitio::Civitai, "7", Clase::Imagen);
        let o = opcion(
            "fp16",
            false,
            vec![
                archivo("faro.safetensors", Pieza::Modelo, b"m"),
                archivo("t5.safetensors", Pieza::Codificador, b"t"),
                archivo("ae.safetensors", Pieza::Vae, b"v"),
            ],
        );
        assert!(comfy.admite(&t, &o));
        let en: Vec<_> = o.archivos.iter().map(|a| comfy.lugar(&t, &o, a)).collect();
        assert_eq!(
            en,
            [
                casa.join("models/checkpoints/faro.safetensors"),
                casa.join("models/clip/t5.safetensors"),
                casa.join("models/vae/ae.safetensors"),
            ]
        );
        // Lo de imagen no es para LM Studio, ni lo de conversar para ComfyUI.
        let lm = Destino {
            programa: Programa::LmStudio,
            raiz: casa.join("lm"),
        };
        let chat = tarjeta(Sitio::HuggingFace, "a/B-GGUF", Clase::Chat);
        let q4 = opcion(
            "Q4_K_M",
            false,
            vec![archivo("d/b-q4.gguf", Pieza::Modelo, b"g")],
        );
        assert!(!lm.admite(&t, &o) && lm.admite(&chat, &q4) && !comfy.admite(&chat, &q4));
        assert_eq!(
            lm.lugar(&chat, &q4, &q4.archivos[0]),
            casa.join("lm/a/B-GGUF/b-q4.gguf")
        );
        assert!(!lm.lo_tiene(&chat, &q4));
        escribir(&casa.join("lm/a/B-GGUF/b-q4.gguf"), "g");
        assert!(lm.lo_tiene(&chat, &q4));
        // A medias no cuenta.
        escribir(&casa.join("lm/a/B-GGUF/b-q4.gguf"), "gg");
        assert!(!lm.lo_tiene(&chat, &q4));
        let _ = std::fs::remove_dir_all(&casa);
    }

    #[test]
    fn un_repositorio_entero_conserva_sus_carpetas_y_no_se_sale() {
        let cache = Destino {
            programa: Programa::CacheHf,
            raiz: PathBuf::from("/c"),
        };
        let t = tarjeta(Sitio::HuggingFace, "a/B", Clase::Imagen);
        let o = opcion(
            "Completo",
            true,
            vec![
                archivo("vae/config.json", Pieza::Ajustes, b"{}"),
                archivo("../../etc/x.json", Pieza::Ajustes, b"{}"),
            ],
        );
        let base = format!("/c/models--a--B/snapshots/{}", "a".repeat(40));
        assert_eq!(
            cache.lugar(&t, &o, &o.archivos[0]),
            Path::new(&base).join("vae/config.json")
        );
        assert_eq!(
            cache.lugar(&t, &o, &o.archivos[1]),
            Path::new(&base).join("etc/x.json")
        );
        // Un nombre de Civitai con barras se queda en un solo tramo.
        let suya = Destino {
            programa: Programa::Carpeta,
            raiz: PathBuf::from("/m"),
        };
        let civitai = tarjeta(Sitio::Civitai, "7", Clase::Lora);
        let lora = opcion(
            "fp16",
            false,
            vec![archivo("x.safetensors", Pieza::Lora, b"x")],
        );
        let en = suya.lugar(&civitai, &lora, &lora.archivos[0]);
        assert_eq!(en.components().count(), 4, "{en:?}");
    }

    #[test]
    fn ollama_lo_reconoce_sin_ocupar_dos_veces() {
        let casa = dir_temporal("ollama");
        let raiz = casa.join("models");
        std::fs::create_dir_all(raiz.join("blobs")).unwrap();
        let (modelo, plantilla, config) = (
            vec![7u8; 300_000],
            b"{{ .Prompt }}".to_vec(),
            b"{}".to_vec(),
        );
        let t = tarjeta(Sitio::HuggingFace, "a/B-GGUF", Clase::Chat);
        let o = opcion(
            "Q4_K_M",
            false,
            vec![archivo("b-q4.gguf", Pieza::Modelo, &modelo)],
        );
        let h = crate::hash::sha256_bytes;
        let texto = format!(
            r#"{{"schemaVersion":2,"config":{{"digest":"sha256:{}","size":2}},"layers":[{{"digest":"sha256:{}","size":300000}},{{"digest":"sha256:{}","size":13}}]}}"#,
            h(&config),
            h(&modelo),
            h(&plantilla)
        );
        let m = Manifiesto::leer(&texto, &o).unwrap();
        assert_eq!(m.piezas.len(), 2);
        let piezas = vec![(h(&plantilla), plantilla.clone()), (h(&config), config)];
        let ollama = Destino {
            programa: Programa::Ollama,
            raiz: raiz.clone(),
        };
        // Sin el modelo en su almacén no se apunta.
        assert!(m.apuntar(&raiz, &t, &o, &piezas).is_err() && !ollama.lo_tiene(&t, &o));
        std::fs::write(ollama.lugar(&t, &o, &o.archivos[0]), &modelo).unwrap();
        // Una pieza cambiada por el camino no se guarda, y Ollama no se entera de nada.
        let malas = vec![(h(&plantilla), b"otra".to_vec()), piezas[1].clone()];
        assert!(m.apuntar(&raiz, &t, &o, &malas).is_err());
        assert!(!raiz.join("manifests").exists());

        m.apuntar(&raiz, &t, &o, &piezas).unwrap();
        let guardado = raiz.join("manifests/hf.co/a/B-GGUF/Q4_K_M");
        assert_eq!(std::fs::read_to_string(guardado).unwrap(), texto);
        let blob = raiz.join(format!("blobs/sha256-{}", h(&modelo)));
        assert_eq!(std::fs::read(&blob).unwrap(), modelo);
        assert!(ollama.admite(&t, &o) && ollama.lo_tiene(&t, &o));
        // El de otro modelo no vale para este.
        let otra = opcion(
            "Q8_0",
            false,
            vec![archivo("b-q8.gguf", Pieza::Modelo, b"otro")],
        );
        assert!(Manifiesto::leer(&texto, &otra).is_err());
        let _ = std::fs::remove_dir_all(&casa);
    }

    #[test]
    fn se_comprueba_con_la_huella_que_haya() {
        // `printf 'hola\n' | git hash-object --stdin`.
        assert_eq!(
            huella_de_git(b"hola\n"),
            "5c1b14949828006ed75a3e8858957f86a2f7e2eb"
        );
        let mut a = archivo("a.json", Pieza::Ajustes, b"hola\n");
        assert!(es_el_que_se_vio(&a, b"hola\n") && !es_el_que_se_vio(&a, b"otra"));
        a.sha256 = None;
        assert!(!es_el_que_se_vio(&a, b"hola\n"), "sin huella no se sabe");
        a.git = Some(huella_de_git(b"hola\n"));
        assert!(es_el_que_se_vio(&a, b"hola\n") && !es_el_que_se_vio(&a, b"otra"));
    }

    /// Con la misma huella que se vio antes de bajarlo se da por suyo lo que ya hay en el disco, y no se vuelve a bajar.
    #[test]
    fn lo_que_hay_en_el_disco_se_reconoce_por_su_huella_y_nunca_se_pisa() {
        let casa = dir_temporal("huella-en-disco");
        std::fs::create_dir_all(&casa).expect("carpeta");
        let (bien, mal) = (casa.join("bien"), casa.join("mal"));
        std::fs::write(&bien, b"hola\n").expect("escribir");
        std::fs::write(&mal, b"otra").expect("escribir");
        let mut a = archivo("a.json", Pieza::Ajustes, b"hola\n");
        assert!(es_ese_archivo(&a, &bien) && !es_ese_archivo(&a, &mal));
        assert!(!es_ese_archivo(&a, &casa.join("no-esta")));
        a.sha256 = None;
        assert!(!es_ese_archivo(&a, &bien), "sin huella no se sabe");
        a.git = Some(huella_de_git(b"hola\n"));
        assert!(es_ese_archivo(&a, &bien) && !es_ese_archivo(&a, &mal));

        assert!(poner(&bien, &mal).is_err(), "está ocupado");
        assert_eq!(std::fs::read(&mal).expect("leer"), b"otra");
        poner(&bien, &casa.join("otra/carpeta/nuevo")).expect("poner");
        assert!(!bien.exists());
        let _ = std::fs::remove_dir_all(&casa);
    }

    #[test]
    fn la_revision_se_apunta_una_vez_y_la_que_haya_puesto_otro_se_queda() {
        let casa = dir_temporal("revision");
        let mut t = tarjeta(Sitio::HuggingFace, "autor/faro", Clase::Chat);
        let sitio = casa.join("models--autor--faro/refs/main");
        apuntar_revision(&casa, &t).expect("apuntar");
        assert_eq!(std::fs::read_to_string(&sitio).unwrap(), "a".repeat(40));
        t.revision = Some("b".repeat(40));
        apuntar_revision(&casa, &t).expect("apuntar");
        assert_eq!(std::fs::read_to_string(&sitio).unwrap(), "a".repeat(40));
        // Sin saber cuál es no se inventa.
        let mut otra = tarjeta(Sitio::HuggingFace, "autor/otra", Clase::Chat);
        otra.revision = None;
        apuntar_revision(&casa, &otra).expect("nada que apuntar");
        assert!(!casa.join("models--autor--otra").exists());
        // Un nombre con «..» no sale de la carpeta.
        let mala = tarjeta(Sitio::HuggingFace, "../../fuera", Clase::Chat);
        apuntar_revision(&casa, &mala).expect("apuntar");
        assert!(casa.join("models--..--..--fuera/refs/main").is_file());

        let o = opcion("Q4_K_M", false, Vec::new());
        assert_eq!(
            url_de_manifiesto(&t, &o),
            "https://huggingface.co/v2/autor/faro/manifests/Q4_K_M"
        );
        assert_eq!(
            url_de_pieza(&t, "ab"),
            "https://huggingface.co/v2/autor/faro/blobs/sha256:ab"
        );
        let _ = std::fs::remove_dir_all(casa);
    }
}

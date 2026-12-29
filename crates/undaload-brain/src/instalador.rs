//! El modelo del asistente, sin que la persona tenga que saber que existe: se busca en el equipo y se
//! descarga lo que falte.
//!
//! Todo es público y con licencia Apache-2.0 o MIT: el motor (`incoai/splash` o `ggml-org/llama.cpp`,
//! según el Mac), los pesos y, para Splash, su borrador. Cada archivo está fijado a una revisión y a
//! su SHA-256: lo que no coincide no se usa. Lo que ya está en disco no se vuelve a bajar.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use undaload_piezas::{Estante, Pieza as Programa};
use undaload_sistema::{VersionMac, diario};

use crate::assistant::MachineFacts;
use crate::eleccion::{self, Ajuste, CATALOGO, Calidad, Motor, Otro, SinMotor};
use crate::memoria::Falta;
use crate::motores::{self, Taller};

/// Nombre con el que se sirve el modelo, igual que en los gestores locales.
pub const MODELO: &str = "qwen4-35b-a3b-uncensored";
const GIB: u64 = 1 << 30;
/// Espacio que queda libre después de instalar: el sistema lo necesita.
const RESERVA_DISCO: u64 = 10 * GIB;
/// Sin datos durante este tiempo, la conexión se da por perdida y se reanuda.
const ESPERA_DATOS: Duration = Duration::from_secs(30);
const INTENTOS: u32 = 6;

/// Entre un intento y otro, lo más que se espera cuando el servidor no contesta.
const ESPERA_MAXIMA: Duration = Duration::from_secs(300);
/// Ha vuelto Internet: quien esté esperando para seguir bajando no espera más.
static VUELVE_LA_RED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Avisa de que ha vuelto Internet.
pub fn vuelve_la_red() {
    VUELVE_LA_RED.notify_waiters();
}

/// Hasta cuándo se insiste si se corta la red.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paciencia {
    /// Unas cuantas veces.
    Justa,
    /// Hasta que vuelva: son muchos gigas, y empezar otra vez obliga a releer lo que ya hay.
    Toda,
}

/// Cómo va una pieza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Va {
    /// Bytes que lleva.
    Lleva(u64),
    /// Los mismos, parada hasta que vuelva la red.
    Espera(u64),
}

/// Se cumple cuando se elige otra red: lo que esté bajando por la de antes se suelta.
pub type Caduca = Pin<Box<dyn Future<Output = ()> + Send>>;

type Abrir =
    dyn Fn(reqwest::ClientBuilder) -> reqwest::Result<(reqwest::Client, Caduca)> + Send + Sync;

/// Por dónde se sale a Internet. Lo pone la app, que es quien sabe si hay una VPN elegida: aquí no se abre
/// ninguna conexión hacia fuera por otro camino.
#[derive(Clone)]
pub struct Red(Arc<Abrir>);

impl Red {
    /// `abrir` termina el cliente que se le da para que salga por donde toca, y dice cuándo deja de valer.
    #[must_use]
    pub fn nueva(
        abrir: impl Fn(reqwest::ClientBuilder) -> reqwest::Result<(reqwest::Client, Caduca)>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self(Arc::new(abrir))
    }

    /// Para servidores de mentira en este Mac.
    #[cfg(test)]
    pub(crate) fn de_pruebas() -> Self {
        Self::nueva(|_| Ok((reqwest::Client::new(), Box::pin(std::future::pending()))))
    }

    fn abrir(&self) -> Result<(reqwest::Client, Caduca), Fallo> {
        let cliente = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .user_agent("Undaload")
            .https_only(true);
        (self.0)(cliente).map_err(sin_red)
    }
}

impl std::fmt::Debug for Red {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Red")
    }
}

/// Un archivo que se descarga y se comprueba.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieza {
    /// Ruta relativa a la carpeta de instalación.
    pub destino: PathBuf,
    /// Dirección, fijada a una revisión.
    pub url: String,
    /// Donde está el mismo archivo, si de ahí lo han quitado.
    pub espejos: Vec<String>,
    /// Tamaño exacto en bytes.
    pub bytes: u64,
    /// SHA-256 en hexadecimal.
    pub sha256: Cow<'static, str>,
    /// Los que valen en su lugar si ya están en el Mac.
    pub tambien: &'static [Otro],
}

pub(crate) const BORRADOR_CARPETA: &str = "Qwen4-35B-A3B-Dflash2";
/// Lo que ha bajado la app, que es lo único que ofrece borrar.
const REGISTRO: &str = "descargado.json";

/// De dónde se baja un archivo.
pub(crate) fn url_de(repo: &str, revision: &str, a: &eleccion::Archivo) -> String {
    let suya = || {
        format!(
            "https://huggingface.co/{repo}/resolve/{revision}/{}",
            a.archivo
        )
    };
    a.sitio.clone().unwrap_or_else(suya)
}

fn pieza(carpeta: &str, repo: &str, revision: &str, a: &'static eleccion::Archivo) -> Pieza {
    Pieza {
        destino: Path::new(carpeta).join(&a.archivo),
        url: url_de(repo, revision, a),
        espejos: a.espejos.clone(),
        bytes: a.bytes,
        sha256: Cow::Borrowed(&a.sha256),
        tambien: &a.tambien,
    }
}

pub(crate) fn piezas_pesos(calidad: Calidad) -> impl Iterator<Item = Pieza> {
    let q = calidad.datos();
    q.trozos
        .iter()
        .map(move |a| pieza(&q.carpeta, &q.repo, &q.revision, a))
}

pub(crate) fn piezas_borrador() -> impl Iterator<Item = Pieza> {
    let b = &CATALOGO.borrador;
    b.piezas
        .iter()
        .map(|a| pieza(BORRADOR_CARPETA, &b.repo, &b.revision, a))
}

/// Lo que la persona ha elegido; lo que falte lo decide la app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Eleccion {
    /// Calidad.
    pub calidad: Option<Calidad>,
    /// Contexto en tokens.
    pub contexto: Option<u32>,
}

impl Eleccion {
    /// ¿Ha elegido algo?
    pub fn propia(&self) -> bool {
        self.calidad.is_some() || self.contexto.is_some()
    }
}

/// Con qué se debería servir el modelo en este Mac. Lo elegido que aquí no puede ser, como en unos
/// ajustes traídos de otro Mac, no cuenta.
///
/// # Errors
/// Si en este Mac no arranca ningún motor.
pub fn deseado(equipo: &MachineFacts, eleccion: Eleccion) -> Result<Ajuste, Impedimento> {
    let motor = eleccion::motor(equipo).map_err(Impedimento::Motor)?;
    let serie = eleccion::recomendado(equipo, motor);
    let vale = |a: &Ajuste| eleccion::motivo(equipo, a).is_none();
    let suya = eleccion
        .calidad
        .map_or(serie, |calidad| Ajuste::con(equipo, motor, calidad));
    let pedido = eleccion
        .contexto
        .filter(|c| eleccion::CONTEXTOS.contains(c));
    let con_el_pedido = |a: Ajuste| Ajuste {
        contexto: pedido.unwrap_or(a.contexto),
        ..a
    };
    let elegidos = [con_el_pedido(suya), suya, con_el_pedido(serie)];
    Ok(elegidos.into_iter().find(vale).unwrap_or(serie))
}

/// Dónde está cada pieza ya utilizable y con qué ajuste se sirve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalacion {
    /// Motor, calidad y contexto.
    pub ajuste: Ajuste,
    /// Carpeta del motor.
    pub motor: PathBuf,
    /// Archivo GGUF (el primero, si son varios).
    pub pesos: PathBuf,
    /// Carpeta del borrador, si el motor lo usa.
    pub borrador: Option<PathBuf>,
}

/// Por qué no se puede instalar.
#[derive(Clone, Debug, PartialEq)]
pub enum Impedimento {
    /// Ningún motor sirve con el macOS de este Mac.
    Motor(SinMotor),
    /// Falta disco, en bytes.
    Disco(u64),
    /// El disco elegido para los modelos no está conectado o no se pudo medir.
    Almacenamiento(PathBuf),
}

impl Impedimento {
    /// Explicación para la persona.
    pub fn mensaje(&self) -> String {
        let version = |v: &VersionMac| v.to_string();
        match self {
            Self::Motor(SinMotor { minimo, tiene }) => format!(
                "Undine necesita macOS {} o posterior y este Mac tiene macOS {}.",
                version(minimo),
                version(tiene)
            ),
            Self::Disco(falta) => format!(
                "Faltan {:.0} GB libres en el disco para instalar a Undine.",
                (*falta as f64 / 1e9).ceil()
            ),
            Self::Almacenamiento(ruta) => format!(
                "El disco donde guardas los modelos no está conectado: {}",
                ruta.display()
            ),
        }
    }
}

/// Lo que va pasando mientras se instala.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Avance {
    /// Descargando: bytes en disco y total de lo que faltaba.
    Bajando {
        /// Bytes ya en disco.
        hechos: u64,
        /// Bytes de todas las piezas que faltaban.
        total: u64,
    },
    /// Parada hasta que vuelva la red, y por dónde iba.
    Esperando {
        /// Bytes ya en disco.
        hechos: u64,
        /// Bytes de todas las piezas que faltaban.
        total: u64,
    },
    /// Comprobando que lo descargado es lo publicado.
    Comprobando,
}

/// Fallo al instalar o servir.
#[derive(Debug)]
pub enum Fallo {
    /// El equipo no puede.
    Impedimento(Impedimento),
    /// Disco.
    Disco(std::io::Error),
    /// Red, tras agotar los reintentos.
    Red(String),
    /// Un archivo no es el publicado.
    Alterado(String),
    /// Ya no está en ninguno de sus sitios.
    Retirado(String),
    /// El motor no llegó a estar listo.
    Motor(String),
    /// La versión que se iba a poner del motor no vale.
    Paquete(String),
    /// Otro programa se quedó con el puerto del motor, también al probar con otros. No dice nada del modelo.
    Puerto,
    /// El motor se negó a cargar el modelo porque no le cabe.
    SinMemoria,
}

impl Fallo {
    /// Explicación para la persona.
    pub fn mensaje(&self) -> String {
        match self {
            Self::Impedimento(i) => i.mensaje(),
            Self::Disco(e) => {
                diario::anotar("asistente", e);
                format!(
                    "No se pudo escribir en el disco: {}",
                    diario::del_disco(e.kind())
                )
            }
            Self::Red(e) => format!("No se pudo descargar a Undine: {e}"),
            Self::Alterado(que) => {
                format!("«{que}» no coincide con el original y se ha descartado.")
            }
            Self::Retirado(que) => {
                format!("«{que}» ya no está donde se publicaba.")
            }
            Self::Motor(e) => format!("Undine no pudo arrancar: {e}"),
            Self::Paquete(e) => format!("No se pudo preparar el motor: {e}"),
            Self::Puerto => format!("Undine no pudo arrancar: {}", crate::servidor::PUERTO_AJENO),
            Self::SinMemoria => Falta::default().frase(),
        }
    }
}

impl From<std::io::Error> for Fallo {
    fn from(e: std::io::Error) -> Self {
        Self::Disco(e)
    }
}

/// Dónde se busca y dónde se instala.
#[derive(Clone, Debug)]
pub struct Lugares {
    /// Carpetas donde puede haber modelos; en la primera se instalan los que falten.
    pub modelos: Vec<PathBuf>,
    /// Cachés de Hugging Face.
    pub hub: Vec<PathBuf>,
    /// Dónde puede tener la persona su propio Splash.
    pub splash: Vec<PathBuf>,
    /// Qué versión de cada motor se usa. Sin él, la más nueva que haya.
    pub estante: Option<Estante>,
    /// Donde se instala el motor y se guarda su registro.
    pub propia: PathBuf,
}

impl Lugares {
    /// Los de este usuario. Si tiene elegido un sitio para sus modelos (`rutas.env`), manda.
    pub fn del_usuario(datos: &Path) -> Self {
        let casa = crate::expand_home("~");
        let rutas = std::fs::read_to_string(casa.join(".config/modelos-locales/rutas.env"))
            .unwrap_or_default();
        let propia = datos.join("asistente");
        let elegida = variable(&rutas, "MODELOS_LOCALES", &casa);
        let hub = variable(&rutas, "HF_HUB_CACHE", &casa);
        Self {
            modelos: elegida
                .into_iter()
                .chain([propia.join("modelos"), casa.join("AI/models")])
                .collect(),
            hub: hub
                .into_iter()
                .chain([casa.join(".cache/huggingface/hub")])
                .collect(),
            splash: vec![casa.join("AI/runtimes/splash/actual")],
            estante: None,
            propia,
        }
    }

    fn revisiones(&self, repo: &str) -> Vec<PathBuf> {
        let carpeta = format!("models--{}", repo.replace('/', "--"));
        self.hub
            .iter()
            .flat_map(|h| subcarpetas(&h.join(&carpeta).join("snapshots")))
            .collect()
    }

    /// Primero las que llevan su nombre; después, las demás que haya entre los modelos: la persona llama a las suyas como quiere.
    fn carpetas_de_pesos(&self, calidad: Calidad) -> impl Iterator<Item = PathBuf> {
        let q = calidad.datos();
        let activa = self.activa(Programa::Qwen4, &q.carpeta);
        let de_siempre = self
            .modelos
            .iter()
            .map(move |m| m.join(&q.carpeta))
            .chain(self.revisiones(&q.repo))
            .chain(self.modelos.iter().flat_map(|m| subcarpetas(m)));
        activa.into_iter().chain(de_siempre)
    }

    /// Los modelos que hay en las carpetas de este Mac, los haya puesto quien los haya puesto, con lo que miden. Los que están a
    /// medias, no.
    pub(crate) fn a_mano(&self) -> Vec<(PathBuf, u64)> {
        let en_las_suyas = self.modelos.iter().flat_map(|m| subcarpetas(m));
        let del_hub = Calidad::todas().flat_map(|c| self.revisiones(&c.datos().repo));
        let carpetas: BTreeSet<PathBuf> = en_las_suyas.chain(del_hub).collect();
        carpetas
            .iter()
            .flat_map(|c| [c.clone(), c.join("ngram")])
            .flat_map(|c| std::fs::read_dir(c).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter(|r| r.extension().is_some_and(|e| e == "gguf"))
            .map(|r| {
                let bytes = tamano(&r);
                (r, bytes)
            })
            .collect()
    }

    /// Las calidades que ya están enteras en el disco, y su archivo.
    pub fn en_disco(&self) -> Vec<(Calidad, PathBuf)> {
        let suyo = |c| self.carpetas_de_pesos(c).find_map(|d| pesos_en(&d, c));
        Calidad::con_la_pequena()
            .filter_map(|c| Some((c, suyo(c)?)))
            .collect()
    }

    /// Un motor donde lo instala la app.
    #[must_use]
    pub fn taller(&self, motor: Motor) -> Taller<'_> {
        Taller {
            motor,
            carpeta: &self.propia,
            estante: self.estante.as_ref(),
        }
    }

    fn motor(&self, motor: Motor) -> Option<PathBuf> {
        if let Some((_, suyo)) = self.taller(motor).puesto() {
            return Some(suyo);
        }
        match motor {
            Motor::Splash => self
                .splash
                .iter()
                .find(|m| motores::sirve(motor, m) && motores::probada(m))
                .cloned(),
            // El que ordena los resultados por significado es el mismo programa.
            Motor::Llama => {
                let indice = self.propia.with_file_name("significado");
                let suyo = Taller {
                    carpeta: &indice,
                    ..self.taller(motor)
                };
                suyo.puesto().map(|(_, carpeta)| carpeta)
            }
        }
    }

    fn borrador(&self) -> Option<PathBuf> {
        if let Some(suya) = self.activa(Programa::Dflash2, BORRADOR_CARPETA) {
            return Some(suya);
        }
        self.modelos
            .iter()
            .flat_map(|m| {
                [
                    m.join(BORRADOR_CARPETA),
                    m.join("Qwen4-35B-A3B-GSQ-RCO-GGUF/borrador-dflash2"),
                ]
            })
            .chain(self.revisiones(&CATALOGO.borrador.repo))
            .find(|c| c.join("config.json").is_file() && c.join("model.safetensors").is_file())
            .or_else(|| self.borrador_de_la_persona())
    }

    /// El borrador en una carpeta con otro nombre, sola o dentro de la del modelo. Casi todos tienen esos dos archivos: se reconoce por
    /// lo que mide.
    fn borrador_de_la_persona(&self) -> Option<PathBuf> {
        let suyo = |c: &PathBuf| {
            let mide = |p: &eleccion::Archivo| tamano(&c.join(&p.archivo)) == p.bytes;
            CATALOGO.borrador.piezas.iter().all(mide)
        };
        let carpetas = self.modelos.iter().flat_map(|m| subcarpetas(m));
        carpetas
            .flat_map(|c| [c.clone()].into_iter().chain(subcarpetas(&c)))
            .find(suyo)
    }

    /// Lo que se puede servir ya. Si lo elegido no está en el disco, vale la mejor de las que están y
    /// este Mac puede con ella: nadie se queda sin asistente por mirar otra calidad.
    pub fn instalada(&self, equipo: &MachineFacts, eleccion: Eleccion) -> Option<Instalacion> {
        let ajuste = deseado(equipo, eleccion).ok()?;
        let motor = eleccion::motor(equipo).ok()?;
        self.con_ajuste(ajuste).or_else(|| {
            self.en_disco()
                .iter()
                .rev()
                .map(|(calidad, _)| match *calidad {
                    // El pequeño va con su motor y su contexto, y desde él se vuelve a los del grande.
                    c if c == Calidad::PEQUENA || ajuste.calidad == Calidad::PEQUENA => {
                        Ajuste::con(equipo, motor, c)
                    }
                    calidad => Ajuste { calidad, ..ajuste },
                })
                .filter(|a| eleccion::motivo(equipo, a).is_none())
                .find_map(|a| self.con_ajuste(a))
        })
    }

    /// La instalación con ese ajuste exacto, si no falta nada.
    pub fn con_ajuste(&self, ajuste: Ajuste) -> Option<Instalacion> {
        let borrador = match ajuste.motor {
            Motor::Splash => Some(self.borrador()?),
            Motor::Llama => None,
        };
        Some(Instalacion {
            ajuste,
            motor: self.motor(ajuste.motor)?,
            pesos: self
                .carpetas_de_pesos(ajuste.calidad)
                .find_map(|c| pesos_en(&c, ajuste.calidad))?,
            borrador,
        })
    }

    /// Qué piezas faltan para servir con ese ajuste.
    pub fn faltan(&self, ajuste: Ajuste) -> Vec<Pieza> {
        let mut piezas = Vec::new();
        if self.motor(ajuste.motor).is_none() {
            piezas.extend(motores::paquete(&self.taller(ajuste.motor).elegida()));
        }
        if ajuste.motor == Motor::Splash && self.borrador().is_none() {
            piezas.extend(piezas_borrador());
        }
        if !self.en_disco().iter().any(|(c, _)| *c == ajuste.calidad) {
            piezas.extend(piezas_pesos(ajuste.calidad));
        }
        piezas
    }

    /// Los archivos de esa instalación que no son los publicados: cortados al restaurar una copia, o tocados.
    /// Lee gigas, así que solo se hace cuando el motor no arranca y no es por la memoria.
    pub async fn danados(&self, ajuste: Ajuste) -> Vec<PathBuf> {
        let Some(hay) = self.con_ajuste(ajuste) else {
            return Vec::new();
        };
        let sitio = |carpeta: Option<&Path>,
                     piezas: Vec<Pieza>|
         -> Vec<(PathBuf, u64, Cow<'static, str>)> {
            let publicadas = carpeta.map(|c| Self::como_en(c, piezas));
            publicadas
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let ruta = carpeta?.join(p.destino.file_name()?);
                    // Uno entero que trajo la persona no se publica así: no hay con qué compararlo.
                    let bytes = std::fs::metadata(&ruta).ok()?.len();
                    let otro = p.tambien.iter().find(|o| o.bytes == bytes);
                    let (bytes, sha256) = otro.map_or((p.bytes, p.sha256), |o| {
                        (o.bytes, Cow::Borrowed(o.sha256.as_str()))
                    });
                    Some((ruta, bytes, sha256))
                })
                .collect()
        };
        let mut suyos = sitio(hay.pesos.parent(), piezas_pesos(ajuste.calidad).collect());
        suyos.extend(sitio(hay.borrador.as_deref(), piezas_borrador().collect()));
        tokio::task::spawn_blocking(move || {
            suyos
                .into_iter()
                .filter(|(ruta, bytes, sha256)| !es_el_publicado(ruta, *bytes, sha256))
                .map(|(ruta, ..)| ruta)
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    /// Quita lo dañado que instaló la app, para volver a bajarlo, y devuelve lo que no es suyo: eso no lo toca.
    pub fn quitar_danados(&self, danados: Vec<PathBuf>) -> Vec<PathBuf> {
        let suyos: Vec<PathBuf> = Calidad::con_la_pequena()
            .flat_map(piezas_pesos)
            .chain(piezas_borrador())
            .map(|p| self.carpeta_de(&p).join(&p.destino))
            .collect();
        danados
            .into_iter()
            .filter(|ruta| {
                let suyo = suyos.contains(ruta) || self.es_de_una_revision(ruta);
                !(suyo && std::fs::remove_file(ruta).is_ok())
            })
            .collect()
    }

    /// Bytes que hay que bajar de verdad: sin lo ya bajado ni lo que ya está en el Mac.
    pub fn por_bajar(&self, piezas: &[Pieza]) -> u64 {
        if piezas.is_empty() {
            return 0;
        }
        let a_mano = self.a_mano();
        piezas
            .iter()
            .filter(|p| self.gemela(p, &a_mano).is_none() && self.otra(p, &a_mano).is_none())
            .map(|p| p.bytes.saturating_sub(self.bajado(p)))
            .sum()
    }

    fn bajado(&self, pieza: &Pieza) -> u64 {
        let destino = self.carpeta_de(pieza).join(&pieza.destino);
        tamano(&destino).max(tamano(&parcial(&destino)))
    }

    /// Un archivo que mide lo mismo y ya está en el Mac, se llame como se llame: varias calidades comparten la tabla, y puede que la
    /// persona ya tuviera el modelo. Se copia y se comprueba antes de darlo por bueno.
    pub(crate) fn gemela(&self, pieza: &Pieza, a_mano: &[(PathBuf, u64)]) -> Option<PathBuf> {
        let suyo = self.carpeta_de(pieza).join(&pieza.destino);
        // Ya en su sitio no hay nada que copiar.
        if tamano(&suyo) == pieza.bytes {
            return None;
        }
        let igual = a_mano.iter().find(|(_, bytes)| *bytes == pieza.bytes);
        igual.map(|(ruta, _)| ruta.clone())
    }

    /// Uno de los que valen en su lugar y ya está en el Mac.
    pub(crate) fn otra(&self, pieza: &Pieza, a_mano: &[(PathBuf, u64)]) -> Option<PathBuf> {
        pieza.tambien.iter().find_map(|o| {
            let igual = a_mano.iter().find(|(_, bytes)| *bytes == o.bytes);
            igual.map(|(ruta, _)| ruta.clone())
        })
    }

    /// Pone en el sitio de una pieza un enlace a la que ya tiene la persona: la suya no se mueve ni se copia.
    pub(crate) fn enlazar(&self, pieza: &Pieza, suya: &Path) -> std::io::Result<()> {
        let destino = self.carpeta_de(pieza).join(&pieza.destino);
        let suya = suya.canonicalize()?;
        if destino.canonicalize().is_ok_and(|d| d == suya) {
            return Ok(());
        }
        if let Some(carpeta) = destino.parent() {
            std::fs::create_dir_all(carpeta)?;
        }
        // Solo se quita otro enlace: un archivo de verdad con ese nombre se deja.
        if destino.is_symlink() {
            std::fs::remove_file(&destino)?;
        }
        std::os::unix::fs::symlink(suya, &destino)?;
        anotar_descarga(self, destino)
    }

    fn carpeta_de(&self, pieza: &Pieza) -> &Path {
        match &self.modelos[..] {
            [primera, ..] if pieza.destino.components().count() > 1 => primera,
            _ => &self.propia,
        }
    }

    /// Los pesos que ha bajado la app y siguen en el disco. Los demás son de la persona o de otros
    /// programas y no se tocan.
    pub(crate) fn descargados(&self) -> Vec<PathBuf> {
        std::fs::read(self.propia.join(REGISTRO))
            .ok()
            .and_then(|datos| serde_json::from_slice(&datos).ok())
            .unwrap_or_default()
    }

    fn apuntar(&self, rutas: &[PathBuf]) -> std::io::Result<()> {
        let texto = serde_json::to_vec_pretty(rutas)?;
        let destino = self.propia.join(REGISTRO);
        let aparte = destino.with_extension("tmp");
        std::fs::create_dir_all(&self.propia)?;
        std::fs::write(&aparte, texto)?;
        std::fs::rename(aparte, destino)
    }

    /// Bytes que se recuperan borrando una calidad, si la bajó la app.
    pub fn borrable(&self, calidad: Calidad) -> Option<u64> {
        let suyos = self.archivos_de(calidad);
        (!suyos.is_empty()).then(|| suyos.iter().map(|r| ocupa(r)).sum())
    }

    fn archivos_de(&self, calidad: Calidad) -> Vec<PathBuf> {
        let trozos = &calidad.datos().trozos;
        self.descargados()
            .into_iter()
            .filter(|r| {
                r.is_file()
                    && r.file_name()
                        .is_some_and(|n| trozos.iter().any(|t| n == t.archivo.as_str()))
            })
            .collect()
    }

    /// Borra los pesos de una calidad que bajó la app.
    ///
    /// # Errors
    /// Si el disco no deja.
    pub fn borrar(&self, calidad: Calidad) -> std::io::Result<()> {
        let trozos = &calidad.datos().trozos;
        self.quitar_archivos(|r| {
            r.file_name()
                .is_some_and(|n| trozos.iter().any(|t| n == t.archivo.as_str()))
        })
    }

    /// Borra lo que bajó la app y cumpla eso, y la carpeta que se quede sin nada suyo.
    pub(crate) fn quitar_archivos(&self, cuales: impl Fn(&Path) -> bool) -> std::io::Result<()> {
        let (fuera, quedan): (Vec<_>, Vec<_>) =
            self.descargados().into_iter().partition(|r| cuales(r));
        for ruta in &fuera {
            match std::fs::remove_file(ruta) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let carpeta = ruta.parent().unwrap_or(ruta);
            if !quedan.iter().any(|q| q.starts_with(carpeta)) {
                crate::revisiones::quitar_marca(carpeta);
                // Solo se va si está vacía.
                let _ = std::fs::remove_dir(carpeta);
            }
        }
        self.apuntar(&quedan)
    }
}

impl Lugares {
    /// Lo que bajó la app y no le sirve a nadie: se quedó a medias. Con un modelo entero en el disco, nada.
    ///
    /// Los trozos sueltos llevan su marca o están en el registro. El borrador entero, si no está apuntado, solo cuenta
    /// cuando lo siguiente se empezó a bajar justo detrás: si no, puede ser de la persona.
    fn a_medias(&self) -> Vec<PathBuf> {
        if !self.en_disco().is_empty() {
            return Vec::new();
        }
        let pesos: Vec<PathBuf> = Calidad::con_la_pequena()
            .flat_map(piezas_pesos)
            .map(|p| self.carpeta_de(&p).join(&p.destino))
            .collect();
        let empezados: Vec<PathBuf> = pesos
            .iter()
            .map(|r| parcial(r))
            .filter(|r| r.is_file())
            .collect();
        let apuntados = self.descargados();
        let fecha =
            |r: &Path, cual: fn(&std::fs::Metadata) -> std::io::Result<std::time::SystemTime>| {
                std::fs::metadata(r).and_then(|m| cual(&m)).ok()
            };
        let justo_antes = |ruta: &Path| {
            let acabo = fecha(ruta, std::fs::Metadata::modified);
            empezados.iter().any(|e| {
                let empezo = fecha(e, std::fs::Metadata::created);
                acabo.zip(empezo).is_some_and(|(acabo, empezo)| {
                    empezo
                        .duration_since(acabo)
                        .is_ok_and(|d| d < Duration::from_secs(120))
                })
            })
        };
        let del_borrador =
            || piezas_borrador().map(|p| (self.carpeta_de(&p).join(&p.destino), p.bytes));
        // El último en acabar es el que da paso a los pesos: si ese es de la app, lo son todos.
        let borrador_suyo = del_borrador().all(|(r, bytes)| tamano(&r) == bytes)
            && del_borrador().any(|(r, _)| apuntados.contains(&r) || justo_antes(&r));
        let mut suyos: Vec<PathBuf> = pesos
            .into_iter()
            .filter(|r| r.is_file() && apuntados.contains(r))
            .collect();
        suyos.extend(
            del_borrador()
                .map(|(r, _)| parcial(&r))
                .filter(|r| r.is_file()),
        );
        if borrador_suyo {
            suyos.extend(del_borrador().map(|(r, _)| r));
        }
        suyos.extend(empezados);
        suyos.sort();
        suyos.dedup();
        suyos
    }

    /// Quita lo empezado de otras calidades, que ya no se va a seguir. `hacen_falta` es lo que aún se va a bajar.
    pub fn quitar_lo_empezado(&self, hacen_falta: &[Pieza]) {
        let todas = Calidad::con_la_pequena()
            .flat_map(piezas_pesos)
            .chain(piezas_borrador());
        for p in todas.filter(|p| !hacen_falta.iter().any(|h| h.destino == p.destino)) {
            let suyo = parcial(&self.carpeta_de(&p).join(&p.destino));
            if suyo.is_file()
                && let Err(e) = std::fs::remove_file(suyo)
            {
                diario::anotar("asistente", e);
            }
        }
    }

    /// Bytes que se recuperan quitando lo que se quedó a medias.
    #[must_use]
    pub fn ocupa_lo_de_a_medias(&self) -> u64 {
        self.a_medias().iter().map(|r| ocupa(r)).sum()
    }

    /// Quita lo que se quedó a medias y dice cuánto ocupaba.
    ///
    /// # Errors
    /// Si el disco no deja.
    pub fn quitar_lo_de_a_medias(&self) -> std::io::Result<u64> {
        let suyos = self.a_medias();
        let ocupaba = suyos.iter().map(|r| ocupa(r)).sum();
        for ruta in &suyos {
            std::fs::remove_file(ruta)?;
            // La carpeta, solo si se queda vacía.
            if let Some(carpeta) = ruta.parent() {
                let _ = std::fs::remove_dir(carpeta);
            }
        }
        let mut quedan = self.descargados();
        let antes = quedan.len();
        quedan.retain(|r| !suyos.contains(r));
        if quedan.len() != antes {
            self.apuntar(&quedan)?;
        }
        Ok(ocupaba)
    }
}

/// Valor de una variable de un archivo de entorno de shell. Si se asigna varias veces, vale la
/// primera cuya carpeta exista: así es como el archivo elige entre el disco externo y el interno.
fn variable(texto: &str, nombre: &str, casa: &Path) -> Option<PathBuf> {
    let mut valores = texto.lines().filter_map(|linea| {
        let linea = linea.trim().trim_start_matches("export ").trim_start();
        let valor = linea.strip_prefix(nombre)?.strip_prefix('=')?;
        let valor = valor.split(" #").next()?.trim().trim_matches('"');
        (!valor.is_empty()).then(|| PathBuf::from(valor.replace("$HOME", &casa.to_string_lossy())))
    });
    let primero = valores.next()?;
    if primero.exists() {
        return Some(primero);
    }
    Some(valores.find(|v| v.exists()).unwrap_or(primero))
}

fn subcarpetas(ruta: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(ruta)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.is_dir())
        .collect()
}

/// El GGUF de una calidad en una carpeta: entero, o el primer trozo si están los dos.
fn pesos_en(carpeta: &Path, calidad: Calidad) -> Option<PathBuf> {
    let q = calidad.datos();
    let entero = q.trozos.first()?.archivo.replace("-00001-of-00002", "");
    let entero = carpeta.join(entero);
    if entero.is_file() {
        return Some(entero);
    }
    let mut trozos = q.trozos.iter().map(|t| carpeta.join(&t.archivo));
    let primero = trozos.next()?;
    (primero.is_file() && trozos.all(|t| t.is_file())).then_some(primero)
}

pub(crate) fn interprete(motor: &Path) -> PathBuf {
    motor.join("python/bin/python3")
}

pub(crate) fn lanzador(motor: &Path) -> PathBuf {
    motor.join("install/launcher.py")
}

/// Lo que impide bajar `faltan` bytes, si algo lo impide.
pub fn impedimento(lugares: &Lugares, faltan: u64) -> Option<Impedimento> {
    let destino = lugares.modelos.first().unwrap_or(&lugares.propia);
    let libre = (faltan > 0).then(|| libre_en(destino)).flatten();
    impedimento_con(lugares, faltan, libre)
}

fn impedimento_con(lugares: &Lugares, faltan: u64, libre: Option<u64>) -> Option<Impedimento> {
    if faltan == 0 {
        return None;
    }
    let destino = lugares.modelos.first().unwrap_or(&lugares.propia);
    // Un enlace roto o un volumen sin montar: crear la carpeta llenaría el disco interno.
    let desconectado = destino.is_symlink() && !destino.exists()
        || destino.starts_with("/Volumes")
            && destino
                .components()
                .take(3)
                .collect::<PathBuf>()
                .symlink_metadata()
                .is_err();
    if desconectado {
        return Some(Impedimento::Almacenamiento(destino.clone()));
    }
    // Si no se puede medir el espacio libre, no empezamos a bajar ~25 GB a ciegas.
    let Some(libre) = libre else {
        return Some(Impedimento::Almacenamiento(destino.clone()));
    };
    let necesario = faltan.saturating_add(RESERVA_DISCO);
    (libre < necesario).then(|| Impedimento::Disco(necesario - libre))
}

/// Bytes libres en el volumen de `ruta` o, si aún no existe, en el de su primer padre.
pub(crate) fn libre_en(ruta: &Path) -> Option<u64> {
    let existente = ruta.ancestors().find(|p| p.exists())?;
    let salida = std::process::Command::new("/bin/df")
        .arg("-k")
        .arg(existente)
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout);
    let kib: u64 = texto
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    Some(kib * 1024)
}

/// Descarga y comprueba lo que falte para lo elegido. Se puede cancelar soltando el futuro: lo ya
/// bajado se conserva y la próxima vez sigue por donde iba.
///
/// # Errors
/// Si el Mac no puede, falla la red o el disco, o un archivo no es el publicado.
pub async fn instalar(
    lugares: &Lugares,
    equipo: &MachineFacts,
    eleccion: Eleccion,
    red: &Red,
    avisar: impl Fn(Avance),
) -> Result<Instalacion, Fallo> {
    let ajuste = deseado(equipo, eleccion).map_err(Fallo::Impedimento)?;
    if let Some(lista) = lugares.con_ajuste(ajuste) {
        return Ok(lista);
    }
    let piezas = lugares.faltan(ajuste);
    if let Some(i) = impedimento(lugares, lugares.por_bajar(&piezas)) {
        return Err(Fallo::Impedimento(i));
    }
    let a_mano = lugares.a_mano();
    // Lo que ya está en el Mac no cuenta: es cosa de un momento.
    let (copias, mut bajadas): (Vec<_>, Vec<_>) = piezas
        .iter()
        .map(|p| (p, lugares.gemela(p, &a_mano)))
        .partition(|(_, gemela)| gemela.is_some());
    let mut enlazadas = Vec::new();
    bajadas.retain(|(p, _)| {
        let otra = lugares.otra(p, &a_mano);
        enlazadas.extend(otra.iter().map(|ruta| (*p, ruta.clone())));
        otra.is_none()
    });
    for (pieza, suya) in enlazadas {
        lugares.enlazar(pieza, &suya)?;
    }
    let total = bajadas.iter().map(|(p, _)| p.bytes).sum();
    let mut hechos = 0;
    for (pieza, _) in bajadas {
        let destino = lugares.carpeta_de(pieza).join(&pieza.destino);
        // Si ya estaba puede ser de la persona: no se apunta como traído por la app.
        if tamano(&destino) == pieza.bytes {
            hechos += pieza.bytes;
            continue;
        }
        let contar = |va| {
            avisar(match va {
                Va::Lleva(bytes) => Avance::Bajando {
                    hechos: hechos + bytes,
                    total,
                },
                Va::Espera(bytes) => Avance::Esperando {
                    hechos: hechos + bytes,
                    total,
                },
            });
        };
        let empezado = tamano(&parcial(&destino)) > 0;
        match bajar_con(red, pieza, &destino, Paciencia::Toda, &contar).await {
            // Lo que había a medias era de otro archivo, como el que se publicaba antes con ese nombre: se baja entero.
            Err(Fallo::Alterado(_)) if empezado => {
                bajar_con(red, pieza, &destino, Paciencia::Toda, &contar).await?;
            }
            otro => otro?,
        }
        hechos += pieza.bytes;
        anotar_descarga(lugares, destino)?;
    }
    avisar(Avance::Comprobando);
    for (pieza, gemela) in copias {
        let destino = lugares.carpeta_de(pieza).join(&pieza.destino);
        if let Some(gemela) = gemela {
            copiar(&gemela, &parcial(&destino)).await?;
        }
        match bajar(red, pieza, &destino, |_| {}).await {
            // La copia no era buena: se baja.
            Err(Fallo::Alterado(_)) => bajar(red, pieza, &destino, |_| {}).await?,
            otro => otro?,
        }
        anotar_descarga(lugares, destino)?;
    }
    if !ajuste.calidad.datos().reserva && ajuste.calidad != Calidad::PEQUENA {
        lugares.apuntar_revision(Programa::Qwen4);
    }
    if ajuste.motor == Motor::Splash {
        lugares.apuntar_revision(Programa::Dflash2);
    }
    let taller = lugares.taller(ajuste.motor);
    let elegida = taller.elegida();
    let paquete = lugares.propia.join(motores::paquete(&elegida)?.destino);
    if paquete.is_file() {
        // A un lado, y de golpe a su sitio: a medias nunca parece instalado.
        let aparte = lugares.propia.join("extrayendo");
        let motor = motores::desplegar(&paquete, &aparte, ajuste.motor, &elegida.version).await?;
        let destino = lugares.propia.join(motor.file_name().unwrap_or_default());
        if destino.exists() {
            tokio::fs::remove_dir_all(&destino).await?;
        }
        tokio::fs::rename(&motor, destino).await?;
        tokio::fs::remove_dir_all(&aparte).await?;
        tokio::fs::remove_file(&paquete).await?;
        taller.apuntar_instalada(&elegida);
    }
    lugares
        .con_ajuste(ajuste)
        .ok_or_else(|| Fallo::Motor("la instalación quedó incompleta".to_owned()))
}

/// Apunta que esos archivos del modelo los ha traído la app, para poder borrarlos después.
pub(crate) fn anotar_descarga(lugares: &Lugares, ruta: PathBuf) -> std::io::Result<()> {
    let del_modelo = ["gguf", "safetensors", "json"];
    if ruta
        .extension()
        .is_none_or(|e| !del_modelo.iter().any(|d| e == *d))
    {
        return Ok(());
    }
    let mut todos = lugares.descargados();
    if !todos.contains(&ruta) {
        todos.push(ruta);
        lugares.apuntar(&todos)?;
    }
    Ok(())
}

/// Copia sin ocupar más sitio cuando el disco lo permite: en APFS, `copy` clona.
pub(crate) async fn copiar(desde: &Path, hasta: &Path) -> std::io::Result<()> {
    if let Some(carpeta) = hasta.parent() {
        tokio::fs::create_dir_all(carpeta).await?;
    }
    tokio::fs::copy(desde, hasta).await.map(|_| ())
}

/// Un fallo de la conexión, en pocas palabras; el detalle, al diario.
pub(crate) fn sin_red(error: reqwest::Error) -> Fallo {
    diario::anotar("asistente", &error);
    let que = if quien_contesta_no_es(&error) {
        "no se puede comprobar que sea su servidor. Suele ser la red de una empresa o un centro, que se pone en medio: \
         prueba con otra, o pide que añadan su certificado a este Mac"
    } else if error.is_timeout() {
        "el servidor no responde"
    } else if error.is_connect() {
        "no se pudo conectar"
    } else {
        "la descarga ha fallado"
    };
    Fallo::Red(que.to_owned())
}

/// ¿Enseña un certificado del que este Mac no se fía? Uno que solo ha caducado suele ser el reloj, y no es esto.
fn quien_contesta_no_es(error: &(dyn std::error::Error + 'static)) -> bool {
    let motivos: Vec<String> = std::iter::successors(Some(error), |&e| e.source())
        .map(ToString::to_string)
        .collect();
    let dice = |algo: &str| motivos.iter().any(|m| m.contains(algo));
    let de_la_fecha = ["expired", "not valid yet", ": -67818", ": -67819"];
    dice("invalid peer certificate") && !de_la_fecha.iter().any(|f| dice(f))
}

pub(crate) fn parcial(destino: &Path) -> PathBuf {
    let mut nombre = destino.as_os_str().to_owned();
    nombre.push(".parcial");
    PathBuf::from(nombre)
}

/// Lo que se recupera al borrarlo: de un enlace, nada que se note.
fn ocupa(ruta: &Path) -> u64 {
    std::fs::symlink_metadata(ruta).map_or(0, |m| m.len())
}

pub(crate) fn tamano(ruta: &Path) -> u64 {
    std::fs::metadata(ruta).map_or(0, |m| m.len())
}

/// Descarga una pieza con reanudación. Solo recibe su nombre definitivo cuando su SHA-256 es el
/// publicado, así que un archivo con ese nombre está completo y comprobado.
pub(crate) async fn bajar(
    red: &Red,
    pieza: &Pieza,
    destino: &Path,
    avisar: impl Fn(u64),
) -> Result<(), Fallo> {
    let contar = |va| match va {
        Va::Lleva(bytes) | Va::Espera(bytes) => avisar(bytes),
    };
    bajar_con(red, pieza, destino, Paciencia::Justa, contar).await
}

/// Una parte de un modelo: son muchos gigas, y si se corta la red se espera a que vuelva.
pub(crate) async fn bajar_del_modelo(
    red: &Red,
    pieza: &Pieza,
    destino: &Path,
) -> Result<(), Fallo> {
    bajar_con(red, pieza, destino, Paciencia::Toda, |_| {}).await
}

async fn bajar_con(
    red: &Red,
    pieza: &Pieza,
    destino: &Path,
    paciencia: Paciencia,
    contar: impl Fn(Va),
) -> Result<(), Fallo> {
    let avisar = |bytes| contar(Va::Lleva(bytes));
    if tamano(destino) == pieza.bytes {
        return Ok(());
    }
    let nombre = destino
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if let Some(padre) = destino.parent() {
        tokio::fs::create_dir_all(padre).await?;
    }
    let ruta = parcial(destino);
    let mut archivo = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&ruta)
        .await?;
    // Lo que ya estaba también cuenta para la suma: se lee una vez al reanudar.
    let mut suma = Sha256::new();
    let mut hechos = 0_u64;
    let mut bufer = vec![0_u8; 1 << 20];
    loop {
        let n = archivo.read(&mut bufer).await?;
        if n == 0 {
            break;
        }
        suma.update(&bufer[..n]);
        hechos += n as u64;
    }
    if hechos > pieza.bytes {
        archivo.set_len(0).await?;
        archivo.rewind().await?;
        suma = Sha256::new();
        hechos = 0;
    }
    avisar(hechos);

    let mut intento = 0;
    let mut sitios = std::iter::once(&pieza.url).chain(&pieza.espejos);
    let mut url = sitios.next().unwrap_or(&pieza.url);
    while hechos < pieza.bytes {
        let antes = hechos;
        let desde = (pieza, url.as_str());
        match tramo(red, desde, &mut archivo, &mut suma, &mut hechos, &avisar).await {
            Ok(()) => {}
            // Es el mismo archivo: por el sitio siguiente se sigue donde iba.
            Err(Fallo::Retirado(_)) => match sitios.next() {
                Some(otro) => url = otro,
                None => return Err(Fallo::Retirado(nombre)),
            },
            Err(Fallo::Red(motivo)) => {
                // Son muchos gigas: lo que cuenta es fallar varias veces seguidas sin avanzar.
                if hechos > antes {
                    intento = 0;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                intento += 1;
                // Con alguien en medio de la conexión no se arregla esperando: eso hay que decirlo.
                let insiste = paciencia == Paciencia::Toda && !motivo.contains("certificado");
                if intento >= INTENTOS && !insiste {
                    return Err(Fallo::Red(motivo));
                }
                if insiste {
                    contar(Va::Espera(hechos));
                }
                let espera = Duration::from_secs(1 << intento.min(9)).min(ESPERA_MAXIMA);
                tokio::select! {
                    () = tokio::time::sleep(espera) => {}
                    () = VUELVE_LA_RED.notified() => {}
                }
            }
            Err(otro) => return Err(otro),
        }
    }
    archivo.sync_all().await?;
    drop(archivo);
    if hexadecimal(&suma.finalize()) != *pieza.sha256 {
        tokio::fs::remove_file(&ruta).await?;
        return Err(Fallo::Alterado(nombre));
    }
    tokio::fs::rename(&ruta, destino).await?;
    Ok(())
}

/// Pide desde donde se quedó y escribe hasta el final o hasta que se corte. Si se elige otra red lo deja sin
/// fallar: lo que falta se pide por la nueva.
async fn tramo(
    red: &Red,
    (pieza, url): (&Pieza, &str),
    archivo: &mut tokio::fs::File,
    suma: &mut Sha256,
    hechos: &mut u64,
    avisar: &impl Fn(u64),
) -> Result<(), Fallo> {
    let fallo = |e: reqwest::Error| sin_red(e.without_url());
    let (http, mut caduca) = red.abrir()?;
    let mut peticion = http.get(url);
    if *hechos > 0 {
        peticion = peticion.header("Range", format!("bytes={hechos}-"));
    }
    let respuesta = tokio::select! {
        biased;
        () = &mut caduca => return Ok(()),
        r = tokio::time::timeout(ESPERA_DATOS, peticion.send()) => r,
    };
    let respuesta = respuesta
        .map_err(|_| Fallo::Red("el servidor no responde".to_owned()))?
        .map_err(fallo)?;
    // Hugging Face contesta 401 cuando ya no existe el sitio entero.
    if matches!(respuesta.status().as_u16(), 401 | 403 | 404 | 410 | 451) {
        return Err(Fallo::Retirado(url.to_owned()));
    }
    let mut respuesta = respuesta.error_for_status().map_err(fallo)?;
    // Sin 206 el servidor manda el archivo entero: se empieza de cero.
    if *hechos > 0 && respuesta.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        archivo.set_len(0).await?;
        archivo.rewind().await?;
        *suma = Sha256::new();
        *hechos = 0;
    } else if *hechos > 0 && inicio_del_trozo(&respuesta) != Some(*hechos) {
        // Pegar otro trozo solo se notaría en la suma, después de bajarlo todo.
        return Err(Fallo::Red(
            "el servidor mandó otra parte del archivo".to_owned(),
        ));
    }
    loop {
        let trozo = tokio::select! {
            biased;
            () = &mut caduca => {
                archivo.flush().await?;
                return Ok(());
            }
            trozo = tokio::time::timeout(ESPERA_DATOS, respuesta.chunk()) => trozo,
        };
        let trozo = trozo
            .map_err(|_| Fallo::Red("la conexión se quedó parada".to_owned()))?
            .map_err(fallo)?;
        let Some(trozo) = trozo else { break };
        if *hechos + trozo.len() as u64 > pieza.bytes {
            return Err(Fallo::Red("el archivo es mayor de lo publicado".to_owned()));
        }
        archivo.write_all(&trozo).await?;
        suma.update(&trozo);
        *hechos += trozo.len() as u64;
        avisar(*hechos);
    }
    archivo.flush().await?;
    if *hechos < pieza.bytes {
        return Err(Fallo::Red("la conexión se cortó".to_owned()));
    }
    Ok(())
}

/// Primer byte de lo que manda el servidor: «bytes 6-15/16» es 6.
fn inicio_del_trozo(respuesta: &reqwest::Response) -> Option<u64> {
    let rango = respuesta.headers().get("Content-Range")?.to_str().ok()?;
    let (inicio, _) = rango.trim().strip_prefix("bytes")?.split_once('-')?;
    inicio.trim().parse().ok()
}

/// ¿Es ese archivo, byte a byte?
fn es_el_publicado(ruta: &Path, bytes: u64, sha256: &str) -> bool {
    use std::io::Read as _;
    if tamano(ruta) != bytes {
        return false;
    }
    let Ok(mut archivo) = std::fs::File::open(ruta) else {
        return false;
    };
    let (mut suma, mut trozo) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match archivo.read(&mut trozo) {
            Ok(0) => return hexadecimal(&suma.finalize()) == sha256,
            Ok(n) => suma.update(&trozo[..n]),
            Err(_) => return false,
        }
    }
}

/// La suma SHA-256 de algo que cabe en la memoria.
#[must_use]
pub fn suma_de(datos: &[u8]) -> String {
    hexadecimal(&Sha256::digest(datos))
}

pub(crate) fn hexadecimal(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::net::TcpListener;

    #[test]
    fn el_corte_de_red_se_cuenta_una_sola_vez() {
        let fallo = Fallo::Red("la conexión se cortó".to_owned());
        assert_eq!(
            fallo.mensaje(),
            "No se pudo descargar a Undine: la conexión se cortó"
        );
    }

    fn carpeta(nombre: &str) -> PathBuf {
        let ruta = std::env::temp_dir().join(format!(
            "undaload-instalador-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).unwrap();
        ruta
    }

    fn equipo(ram_gib: f64) -> MachineFacts {
        crate::eleccion::tests::mac("Apple M5 Pro", 16, ram_gib)
    }

    fn lugares(raiz: &Path) -> Lugares {
        Lugares {
            modelos: vec![raiz.join("modelos")],
            hub: vec![raiz.join("hub")],
            splash: Vec::new(),
            estante: None,
            propia: raiz.join("propia"),
        }
    }

    fn de_fabrica(motor: Motor) -> Pieza {
        motores::paquete(&motores::de_fabrica(motor)).unwrap()
    }

    fn calidad(sigla: &str) -> Calidad {
        Calidad::de(sigla).unwrap()
    }

    fn con(sigla: &str) -> Eleccion {
        Eleccion {
            calidad: Some(calidad(sigla)),
            contexto: None,
        }
    }

    /// Un archivo del tamaño publicado que no ocupa nada.
    fn hueco(carpeta: &Path, archivo: &eleccion::Archivo) {
        std::fs::create_dir_all(carpeta).unwrap();
        let f = std::fs::File::create(carpeta.join(&archivo.archivo)).unwrap();
        f.set_len(archivo.bytes).unwrap();
    }

    fn crear(ruta: &Path) {
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, b"x").unwrap();
    }

    /// Sirve `cuerpo` y corta cada conexión tras `corte` bytes. Devuelve los `Range` pedidos.
    async fn servidor(
        cuerpo: &'static [u8],
        corte: usize,
    ) -> (String, std::sync::Arc<Mutex<Vec<usize>>>) {
        let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/archivo", escucha.local_addr().unwrap());
        let pedidos = std::sync::Arc::new(Mutex::new(Vec::new()));
        let registro = pedidos.clone();
        tokio::spawn(async move {
            loop {
                let (mut toma, _) = escucha.accept().await.unwrap();
                let mut bufer = [0_u8; 4096];
                let n = toma.read(&mut bufer).await.unwrap();
                let texto = String::from_utf8_lossy(&bufer[..n]).to_lowercase();
                let desde = texto
                    .split_once("range: bytes=")
                    .and_then(|(_, r)| r.split('-').next()?.parse().ok())
                    .unwrap_or(0);
                registro.lock().unwrap().push(desde);
                let resto = &cuerpo[desde..];
                let estado = if desde > 0 {
                    let fin = cuerpo.len();
                    format!(
                        "206 Partial Content\r\ncontent-range: bytes {desde}-{}/{fin}",
                        fin - 1
                    )
                } else {
                    "200 OK".to_owned()
                };
                let cabecera = format!(
                    "HTTP/1.1 {estado}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    resto.len()
                );
                let _ = toma.write_all(cabecera.as_bytes()).await;
                let _ = toma.write_all(&resto[..resto.len().min(corte)]).await;
            }
        });
        (url, pedidos)
    }

    const CUERPO: &[u8] = b"la marea sube y la marea baja";
    // printf 'la marea sube y la marea baja' | shasum -a 256
    const SUMA: &str = "e80351e2eaeebab6b2d4cde21d7a068ed96800534fa7d48d8585eda2f9445e8d";

    fn pieza(url: String, sha256: &'static str) -> Pieza {
        Pieza {
            destino: "archivo".into(),
            url,
            espejos: Vec::new(),
            tambien: &[],
            bytes: CUERPO.len() as u64,
            sha256: sha256.into(),
        }
    }

    #[tokio::test]
    async fn una_descarga_cortada_sigue_por_donde_iba() {
        let raiz = carpeta("corte");
        let (url, pedidos) = servidor(CUERPO, 20).await;
        let destino = raiz.join("archivo");
        bajar(&Red::de_pruebas(), &pieza(url, SUMA), &destino, |_| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), CUERPO);
        assert_eq!(*pedidos.lock().unwrap(), [0, 20]);
        assert!(!parcial(&destino).exists());
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[tokio::test]
    async fn muchos_cortes_avanzando_no_agotan_los_intentos() {
        let raiz = carpeta("cortes");
        // Cuatro bytes por conexión: más cortes que intentos seguidos.
        let (url, pedidos) = servidor(CUERPO, 4).await;
        let destino = raiz.join("archivo");
        bajar(&Red::de_pruebas(), &pieza(url, SUMA), &destino, |_| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), CUERPO);
        assert!(pedidos.lock().unwrap().len() > INTENTOS as usize);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// Contesta siempre que ahí ya no hay nada.
    async fn retirado(estado: &'static str) -> String {
        let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/archivo", escucha.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut toma, _)) = escucha.accept().await {
                let _ = toma.read(&mut [0_u8; 4096]).await;
                let dice =
                    format!("HTTP/1.1 {estado}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = toma.write_all(dice.as_bytes()).await;
            }
        });
        url
    }

    /// Su autor lo ha quitado: sigue por el espejo desde donde iba, y se comprueba igual. Sin ninguno, se dice que ya no está.
    #[tokio::test]
    async fn si_lo_quitan_de_su_sitio_se_baja_de_un_espejo() {
        let raiz = carpeta("retirado");
        let destino = raiz.join("archivo");
        let (espejo, pedidos) = servidor(CUERPO, usize::MAX).await;
        std::fs::write(parcial(&destino), &CUERPO[..9]).unwrap();
        let suya = Pieza {
            espejos: vec![retirado("404 Not Found").await, espejo],
            ..pieza(retirado("401 Unauthorized").await, SUMA)
        };
        bajar(&Red::de_pruebas(), &suya, &destino, |_| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), CUERPO);
        assert_eq!(*pedidos.lock().unwrap(), [9]);
        std::fs::remove_file(&destino).unwrap();
        let sola = pieza(retirado("404 Not Found").await, SUMA);
        let fin = bajar(&Red::de_pruebas(), &sola, &destino, |_| {}).await;
        assert!(matches!(fin, Err(Fallo::Retirado(que)) if que == "archivo"));
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[tokio::test]
    async fn al_reabrir_la_app_se_aprovecha_lo_bajado() {
        let raiz = carpeta("reabrir");
        let (url, pedidos) = servidor(CUERPO, usize::MAX).await;
        let destino = raiz.join("archivo");
        std::fs::write(parcial(&destino), &CUERPO[..9]).unwrap();
        bajar(&Red::de_pruebas(), &pieza(url, SUMA), &destino, |_| {})
            .await
            .unwrap();
        assert_eq!(*pedidos.lock().unwrap(), [9]);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[tokio::test]
    async fn al_elegir_otra_red_se_suelta_la_de_antes_y_sigue_por_la_nueva() {
        let raiz = carpeta("otra-red");
        let (url, pedidos) = servidor(CUERPO, usize::MAX).await;
        let destino = raiz.join("archivo");
        let vueltas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let abiertas = vueltas.clone();
        let red = Red::nueva(move |_| {
            // La primera deja de valer nada más abrirse.
            let primera = abiertas.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
            let caduca: Caduca = if primera {
                Box::pin(std::future::ready(()))
            } else {
                Box::pin(std::future::pending())
            };
            Ok((reqwest::Client::new(), caduca))
        });
        bajar(&red, &pieza(url, SUMA), &destino, |_| {})
            .await
            .unwrap();
        assert_eq!(vueltas.load(std::sync::atomic::Ordering::Relaxed), 2);
        assert_eq!(
            *pedidos.lock().unwrap(),
            [0],
            "por la de antes no se pide nada"
        );
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[tokio::test]
    async fn un_archivo_alterado_no_se_instala() {
        let raiz = carpeta("alterado");
        let (url, _) = servidor(CUERPO, usize::MAX).await;
        let destino = raiz.join("archivo");
        let otra = "0000000000000000000000000000000000000000000000000000000000000000";
        let error = bajar(&Red::de_pruebas(), &pieza(url, otra), &destino, |_| {})
            .await
            .unwrap_err();
        assert!(matches!(error, Fallo::Alterado(_)));
        assert!(!destino.exists() && !parcial(&destino).exists());
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn lo_que_ya_esta_en_disco_no_se_baja() {
        let raiz = carpeta("disco");
        let l = lugares(&raiz);
        let mac = equipo(24.0);
        let serie = deseado(&mac, Eleccion::default()).unwrap();
        assert_eq!(l.faltan(serie).len(), 5);

        // Un trozo suelto no sirve; los dos, sí.
        let pesos = raiz.join("modelos").join(&serie.calidad.datos().carpeta);
        let trozos = &serie.calidad.datos().trozos;
        crear(&pesos.join(&trozos[0].archivo));
        assert!(l.en_disco().is_empty());
        crear(&pesos.join(&trozos[1].archivo));
        assert_eq!(
            l.en_disco(),
            [(serie.calidad, pesos.join(&trozos[0].archivo))]
        );

        let revision = raiz.join("hub/models--RadixArk--Qwen4-35B-A3B-Dflash2/snapshots/abc");
        crear(&revision.join("config.json"));
        crear(&revision.join("model.safetensors"));
        assert_eq!(l.faltan(serie), [de_fabrica(Motor::Splash)]);

        let motor = raiz.join("propia/splash-1.9.2-arm64-macos26");
        crear(&interprete(&motor));
        crear(&lanzador(&motor));
        let lista = l.instalada(&mac, Eleccion::default()).unwrap();
        assert_eq!(lista.borrador, Some(revision));
        // Lo elegido no está: mientras, sirve lo que hay.
        assert_eq!(l.instalada(&mac, con("AD-IQ3_S")), Some(lista));
        // En un Mac que no puede con Splash hace falta el otro motor, y nada más.
        let m2 = crate::eleccion::tests::mac("Apple M2", 10, 24.0);
        let otro = deseado(&m2, con("AD-IQ2_XS")).unwrap();
        for t in &otro.calidad.datos().trozos {
            crear(
                &raiz
                    .join("modelos/Qwen4-35B-A3B-Uncensored-GGUF")
                    .join(&t.archivo),
            );
        }
        assert_eq!(l.faltan(otro), [de_fabrica(Motor::Llama)]);
        crear(&raiz.join("propia/llama-b13583/llama-server"));
        let lista = l.instalada(&m2, Eleccion::default()).unwrap();
        assert_eq!((lista.ajuste.motor, lista.borrador), (Motor::Llama, None));
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// Al elegir el modelo de otro programa, lo que se había empezado a bajar solo ocupa sitio. Lo de la persona no se toca.
    #[test]
    fn lo_que_se_quedo_a_medias_se_quita_y_lo_de_la_persona_no() {
        let raiz = carpeta("a-medias");
        let l = lugares(&raiz);
        let calidad = Calidad::todas().next().unwrap();
        let pesos = raiz.join("modelos").join("Qwen4-35B-A3B-Uncensored-GGUF");
        let trozos = &calidad.datos().trozos;
        let (uno, otro) = (
            pesos.join(&trozos[0].archivo),
            pesos.join(&trozos[1].archivo),
        );
        assert_eq!(l.ocupa_lo_de_a_medias(), 0);
        // Un trozo que puso la persona, sin apuntar, y el que estaba bajando la app.
        crear(&uno);
        std::fs::write(&uno, b"suyo").unwrap();
        std::fs::write(parcial(&otro), CUERPO).unwrap();
        assert_eq!(l.ocupa_lo_de_a_medias(), CUERPO.len() as u64);
        // Apuntado, lo trajo la app.
        l.apuntar(std::slice::from_ref(&uno)).unwrap();
        assert_eq!(l.ocupa_lo_de_a_medias(), CUERPO.len() as u64 + 4);
        assert_eq!(l.quitar_lo_de_a_medias().unwrap(), CUERPO.len() as u64 + 4);
        assert!(!uno.exists() && !parcial(&otro).exists() && l.descargados().is_empty());

        // Entero no está a medias, aunque haya otro empezado.
        crear(&uno);
        crear(&otro);
        l.apuntar(&[uno.clone(), otro.clone()]).unwrap();
        assert_eq!(l.quitar_lo_de_a_medias().unwrap(), 0);
        assert!(uno.exists() && otro.exists());
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// Con la calidad cambiada a mitad, lo empezado de la otra sobra; lo que se está siguiendo, no.
    #[test]
    fn lo_empezado_de_otra_calidad_se_quita() {
        let raiz = carpeta("empezado");
        let l = lugares(&raiz);
        let empezado = |sigla: &str| {
            let p = piezas_pesos(calidad(sigla)).next().unwrap();
            let ruta = parcial(&l.carpeta_de(&p).join(&p.destino));
            crear(&ruta);
            ruta
        };
        let (sobra, sigue) = (empezado("Q4_K_S"), empezado("IQ3_XXS"));
        let suya = raiz.join("modelos/lo-mio/otro.gguf.parcial");
        crear(&suya);
        let hacen_falta: Vec<Pieza> = piezas_pesos(calidad("IQ3_XXS")).collect();
        l.quitar_lo_empezado(&hacen_falta);
        assert!(!sobra.exists() && sigue.exists() && suya.exists());
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn se_compara_byte_a_byte_con_lo_publicado() {
        let raiz = carpeta("publicado");
        let ruta = raiz.join("a.gguf");
        std::fs::write(&ruta, CUERPO).unwrap();
        let (bytes, huella) = (CUERPO.len() as u64, SUMA);
        assert!(es_el_publicado(&ruta, bytes, huella));
        let mut tocado = CUERPO.to_vec();
        tocado[3] ^= 1;
        std::fs::write(&ruta, tocado).unwrap();
        assert!(!es_el_publicado(&ruta, bytes, huella));
        std::fs::write(&ruta, &CUERPO[..9]).unwrap();
        assert!(!es_el_publicado(&ruta, bytes, huella));
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[tokio::test]
    async fn un_modelo_a_medias_se_quita_si_es_de_la_app_y_vuelve_a_faltar() {
        let raiz = carpeta("danado");
        let l = lugares(&raiz);
        let mac = equipo(24.0);
        let serie = deseado(&mac, Eleccion::default()).unwrap();
        let motor = raiz.join("propia/splash-1.9.2-arm64-macos26");
        crear(&interprete(&motor));
        crear(&lanzador(&motor));
        let pesos = raiz.join("modelos").join(&serie.calidad.datos().carpeta);
        let ajena = raiz.join("hub/models--RadixArk--Qwen4-35B-A3B-Dflash2/snapshots/abc");
        for t in &serie.calidad.datos().trozos {
            crear(&pesos.join(&t.archivo));
        }
        crear(&ajena.join("config.json"));
        crear(&ajena.join("model.safetensors"));
        // Están todos, y ninguno entero: parecía instalado y no arrancaba nunca.
        assert!(l.con_ajuste(serie).is_some());
        let danados = l.danados(serie).await;
        assert_eq!(danados.len(), 4, "{danados:?}");
        let quedan = l.quitar_danados(danados);
        assert!(quedan.len() == 2 && quedan.iter().all(|r| r.starts_with(&ajena)));
        assert!(
            ajena.join("model.safetensors").is_file(),
            "lo de otros no se toca"
        );
        assert!(l.con_ajuste(serie).is_none());
        assert_eq!(l.faltan(serie).len(), 2, "solo los pesos");
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn se_reconoce_el_archivo_entero() {
        let raiz = carpeta("entero");
        let l = lugares(&raiz);
        let ruta = raiz
            .join("modelos")
            .join("Qwen4-35B-A3B-Uncensored-GGUF")
            .join("Qwen4-35B-A3B-Uncensored-AD-IQ2_XS.gguf");
        crear(&ruta);
        assert_eq!(l.en_disco(), [(calidad("AD-IQ2_XS"), ruta)]);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn al_cambiar_entre_las_pequenas_solo_se_baja_el_primer_archivo() {
        let raiz = carpeta("gemela");
        let l = lugares(&raiz);
        let pesos = raiz.join("modelos").join("Qwen4-35B-A3B-Uncensored-GGUF");
        for t in &calidad("AD-IQ2_XS").datos().trozos {
            hueco(&pesos, t);
        }
        let de = |sigla: &str| -> (Vec<Pieza>, u64) {
            let piezas: Vec<Pieza> = piezas_pesos(calidad(sigla)).collect();
            let falta = l.por_bajar(&piezas);
            (piezas, falta)
        };
        let (piezas, falta) = de("AD-IQ3_S");
        assert_eq!(falta, 19_568_091_424, "solo el primero");
        assert!(l.gemela(&piezas[1], &l.a_mano()).is_some());
        let (piezas, falta) = de("AD-IQ4_XS");
        assert_eq!(falta, piezas.iter().map(|p| p.bytes).sum::<u64>());
        // Lo que se quedó a medias descuenta.
        let (piezas, _) = de("AD-IQ2_XXS");
        let a_medias = parcial(&pesos.join(piezas[0].destino.file_name().unwrap()));
        std::fs::File::create(&a_medias)
            .unwrap()
            .set_len(1_000)
            .unwrap();
        assert_eq!(l.por_bajar(&piezas), 11_619_170_592 - 1_000);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// La tabla que ya tenía la persona, con más bits, se enlaza: no se descarga, no se mueve y no se borra con lo demás.
    #[test]
    fn la_tabla_de_la_persona_se_aprovecha_sin_tocarla() {
        let raiz = carpeta("tabla");
        let l = lugares(&raiz);
        let piezas: Vec<Pieza> = piezas_pesos(calidad("IQ3_XXS")).collect();
        let entera: u64 = piezas.iter().map(|p| p.bytes).sum();
        assert_eq!(l.por_bajar(&piezas), entera);
        let suya = raiz.join("modelos/Otra-GGUF/ngram/la-suya.gguf");
        std::fs::create_dir_all(suya.parent().unwrap()).unwrap();
        let mide = piezas[1].tambien[0].bytes;
        std::fs::File::create(&suya).unwrap().set_len(mide).unwrap();
        assert_eq!(l.por_bajar(&piezas), piezas[0].bytes, "solo el modelo");
        let a_mano = l.a_mano();
        assert_eq!(l.gemela(&piezas[1], &a_mano), None, "no se copia");
        for _ in 0..2 {
            l.enlazar(&piezas[1], &l.otra(&piezas[1], &a_mano).unwrap())
                .unwrap();
        }
        let puesta = l.modelos[0].join(&piezas[1].destino);
        assert!(puesta.is_symlink() && tamano(&puesta) == mide);
        crear(&l.modelos[0].join(&piezas[0].destino));
        assert_eq!(l.en_disco().len(), 1);
        // Al borrar la calidad se va el enlace, y no se cuenta lo que mide la de la persona.
        assert!(l.borrable(calidad("IQ3_XXS")).unwrap() < 4096);
        l.borrar(calidad("IQ3_XXS")).unwrap();
        assert!(!puesta.is_symlink() && tamano(&suya) == mide);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// En una carpeta de la persona con otro nombre y su tabla enlazada se usa donde está: ni se baja, ni se copia, ni se borra.
    #[test]
    fn el_que_la_persona_tiene_en_su_carpeta_se_usa_ahi() {
        let raiz = carpeta("en-la-suya");
        let l = lugares(&raiz);
        let serie = deseado(&equipo(24.0), Eleccion::default()).unwrap();
        let trozos = &serie.calidad.datos().trozos;
        let suya = raiz.join("modelos/Qwen4-35B-A3B-ISTA-Uncensored-GGUF");
        hueco(&suya, &trozos[0]);
        let tabla = raiz.join("modelos/Qwen4-35B-A3B-GSQ-RCO-GGUF/ngram/la-de-41.gguf");
        std::fs::create_dir_all(tabla.parent().unwrap()).unwrap();
        let mide = trozos[1].tambien[0].bytes;
        std::fs::File::create(&tabla)
            .unwrap()
            .set_len(mide)
            .unwrap();
        std::os::unix::fs::symlink(&tabla, suya.join(&trozos[1].archivo)).unwrap();
        assert_eq!(
            l.en_disco(),
            [(serie.calidad, suya.join(&trozos[0].archivo))]
        );
        // Solo faltan el motor y su borrador. Con el borrador dentro de la misma carpeta, el motor.
        assert_eq!(l.faltan(serie).len(), 3);
        for a in &CATALOGO.borrador.piezas {
            hueco(&suya.join("borrador"), a);
        }
        assert_eq!(l.faltan(serie), [de_fabrica(Motor::Splash)]);
        assert_eq!(l.borrable(serie.calidad), None);
        l.borrar(serie.calidad).unwrap();
        // Aunque estuviera dañado: se dice, y no se toca.
        let suyos = vec![suya.join(&trozos[0].archivo), suya.join(&trozos[1].archivo)];
        assert_eq!(l.quitar_danados(suyos.clone()), suyos);
        assert!(suyos.iter().all(|r| r.is_file()));
        std::fs::remove_dir_all(raiz).unwrap();
    }

    /// El modelo que la persona bajó por su cuenta a otra carpeta, con otro nombre, no se vuelve a bajar.
    #[test]
    fn el_modelo_que_ya_tenia_la_persona_no_se_baja() {
        let raiz = carpeta("ya-lo-tenia");
        let l = lugares(&raiz);
        let trozos = &calidad("IQ2_S").datos().trozos;
        let suya = raiz.join("modelos/lo-mio");
        std::fs::create_dir_all(&suya).unwrap();
        let modelo = std::fs::File::create(suya.join("modelo.gguf")).unwrap();
        modelo.set_len(trozos[0].bytes).unwrap();
        // En la caché de Hugging Face, la tabla está en su subcarpeta.
        let q = calidad("IQ2_S").datos();
        let hub = raiz.join(format!(
            "hub/models--{}/snapshots/abc/ngram",
            q.repo.replace('/', "--")
        ));
        std::fs::create_dir_all(&hub).unwrap();
        let tabla = std::fs::File::create(hub.join("tabla.gguf")).unwrap();
        tabla.set_len(trozos[1].bytes).unwrap();
        let piezas: Vec<Pieza> = piezas_pesos(calidad("IQ2_S")).collect();
        assert_eq!(l.por_bajar(&piezas), 0);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn al_seguir_con_un_archivo_terminado_no_se_copia_a_si_mismo() {
        let raiz = carpeta("a-medias");
        let l = lugares(&raiz);
        let pesos = raiz.join("modelos").join("Qwen4-35B-A3B-Uncensored-GGUF");
        let trozos = &calidad("AD-IQ2_XS").datos().trozos;
        hueco(&pesos, &trozos[0]);
        let piezas: Vec<Pieza> = piezas_pesos(calidad("AD-IQ2_XS")).collect();
        assert_eq!(l.gemela(&piezas[0], &l.a_mano()), None);
        assert_eq!(
            l.por_bajar(&piezas),
            trozos[1].bytes,
            "solo falta el segundo"
        );
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn solo_se_borra_lo_que_bajo_la_app() {
        let raiz = carpeta("borrar");
        let l = lugares(&raiz);
        let pesos = raiz.join("modelos").join("Qwen4-35B-A3B-Uncensored-GGUF");
        let (suya, ajena) = (calidad("AD-IQ2_XXS"), calidad("AD-IQ2_XS"));
        for t in suya.datos().trozos.iter().chain(&ajena.datos().trozos) {
            crear(&pesos.join(&t.archivo));
        }
        for t in &suya.datos().trozos {
            anotar_descarga(&l, pesos.join(&t.archivo)).unwrap();
        }
        assert_eq!((l.borrable(suya), l.borrable(ajena)), (Some(2), None));
        l.borrar(ajena).unwrap();
        l.borrar(suya).unwrap();
        assert_eq!(l.en_disco().len(), 1, "la de la persona sigue");
        assert_eq!(l.borrable(suya), None);
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn lo_elegido_manda_si_este_mac_puede() {
        let mac = equipo(24.0);
        let serie = deseado(&mac, Eleccion::default()).unwrap();
        assert_eq!(serie.calidad, calidad("IQ3_XXS"));
        assert_eq!(
            deseado(&mac, con("AD-IQ3_S")).unwrap().calidad,
            calidad("AD-IQ3_S")
        );
        let corto = Eleccion {
            calidad: None,
            contexto: Some(32 * 1024),
        };
        assert_eq!(deseado(&mac, corto).unwrap().contexto, 32 * 1024);
        let raro = Eleccion {
            calidad: None,
            contexto: Some(7),
        };
        assert_eq!(deseado(&mac, raro), Ok(serie));
        // Unos ajustes traídos de un Mac con más memoria.
        let m1 = crate::eleccion::tests::mac("Apple M1", 8, 24.0);
        let a = deseado(&m1, con("Q8_0")).unwrap();
        assert_eq!(a.calidad, calidad("IQ2_S"));
        // Con 8 GB va el pequeño, también con unos ajustes que piden una del grande.
        for pide in [Eleccion::default(), con("AD-IQ2_XS")] {
            let a = deseado(&equipo(8.0), pide).unwrap();
            assert_eq!((a.calidad, a.motor), (Calidad::PEQUENA, Motor::Llama));
        }
        // Y quien puede con el grande puede elegir el pequeño.
        let suyo = Eleccion {
            calidad: Some(Calidad::PEQUENA),
            contexto: None,
        };
        let a = deseado(&mac, suyo).unwrap();
        assert_eq!((a.calidad, a.motor), (Calidad::PEQUENA, Motor::Llama));
    }

    /// En un Mac de 8 GB se baja un archivo y el motor, en su carpeta. Al pasar a otro con más memoria, el pequeño sigue
    /// sirviendo hasta que esté el grande.
    #[test]
    fn el_pequeno_se_instala_aparte_y_sirve_mientras_llega_el_grande() {
        let raiz = carpeta("pequeno");
        let l = lugares(&raiz);
        let ocho = equipo(8.0);
        let ajuste = deseado(&ocho, Eleccion::default()).unwrap();
        let faltan = l.faltan(ajuste);
        assert_eq!(faltan.len(), 2, "{faltan:?}");
        let pesos = raiz.join("modelos").join(&ajuste.calidad.datos().carpeta);
        hueco(&pesos, &ajuste.calidad.datos().trozos[0]);
        crear(&raiz.join("propia/llama-b13583/llama-server"));
        assert!(l.faltan(ajuste).is_empty());
        for mac in [&ocho, &equipo(24.0)] {
            let hay = l.instalada(mac, Eleccion::default()).unwrap();
            assert_eq!(hay.ajuste.calidad, Calidad::PEQUENA);
            assert!(hay.ajuste.motor == Motor::Llama && hay.borrador.is_none());
            assert!(hay.pesos.starts_with(&pesos));
        }
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn se_avisa_antes_de_empezar_si_no_hay_sitio() {
        let raiz = carpeta("impedimento");
        let l = lugares(&raiz);
        assert_eq!(impedimento(&l, 0), None);
        assert_eq!(impedimento(&l, 1), None);
        assert!(matches!(
            impedimento(&l, u64::MAX / 2),
            Some(Impedimento::Disco(_))
        ));
        assert!(matches!(
            impedimento_con(&l, 25 * GIB, None),
            Some(Impedimento::Almacenamiento(_))
        ));
        let sin_montar = Lugares {
            modelos: vec!["/Volumes/DiscoQueNoExiste/modelos".into()],
            ..l
        };
        assert!(matches!(
            impedimento(&sin_montar, 1),
            Some(Impedimento::Almacenamiento(_))
        ));
        std::fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn se_respeta_el_disco_que_la_persona_eligio() {
        let casa = Path::new("/casa");
        let texto = "MODELOS=\"no\"\nMODELOS_LOCALES=\"$HOME/AI/models\"   # vista\n\
                     export HF_HUB_CACHE=\"/Volumes/NoMontado/hub\"\n\
                     export HF_HUB_CACHE=\"/usr\"\n";
        assert_eq!(
            variable(texto, "MODELOS_LOCALES", casa),
            Some("/casa/AI/models".into())
        );
        assert_eq!(variable(texto, "HF_HUB_CACHE", casa), Some("/usr".into()));
        assert_eq!(variable(texto, "OTRA", casa), None);
    }

    /// De verdad: lo que vive una persona nueva. Baja el motor, el borrador y los pesos en la carpeta
    /// de `UNDALOAD_DESCARGA`, cortando cada pocos segundos y siguiendo. No carga el modelo.
    #[tokio::test]
    #[ignore = "descarga 25 GB"]
    async fn en_vivo_descarga_desde_cero_con_cortes() {
        let raiz = PathBuf::from(std::env::var("UNDALOAD_DESCARGA").expect("UNDALOAD_DESCARGA"));
        let l = lugares(&raiz);
        let mac = MachineFacts::probe();
        assert!(l.instalada(&mac, Eleccion::default()).is_none());
        let inicio = std::time::Instant::now();
        let falta = Mutex::new(u64::MAX);
        let mut cortes = 0_u32;
        let lista = loop {
            let antes = *falta.lock().unwrap();
            let red = Red::de_pruebas();
            let tarea = instalar(&l, &mac, Eleccion::default(), &red, |a| {
                if let Avance::Bajando { hechos, total } = a {
                    *falta.lock().unwrap() = total - hechos;
                }
            });
            // Seguidos al principio y luego espaciados: al seguir se relee lo ya bajado.
            let plazo = Duration::from_secs(match cortes {
                0..6 => 3,
                6..10 => 45,
                _ => 900,
            });
            match tokio::time::timeout(plazo, tarea).await {
                Ok(fin) => break fin.expect("instala"),
                Err(_) => cortes += 1,
            }
            let ahora = *falta.lock().unwrap();
            println!("corte {cortes}: faltan {ahora}");
            assert!(ahora <= antes, "nunca se pierde lo bajado");
        };
        println!("{:?} en {:?}, {cortes} cortes", lista, inicio.elapsed());
        assert!(cortes > 0);
        assert!(l.faltan(lista.ajuste).is_empty());
        for carpeta in [l.propia.clone(), lista.pesos.parent().unwrap().into()] {
            for e in std::fs::read_dir(carpeta).unwrap() {
                let nombre = e.unwrap().file_name().into_string().unwrap();
                assert!(!nombre.ends_with(".parcial") && !nombre.ends_with(".gz"));
            }
        }
    }
}

//! Quién atiende al asistente: un servidor de modelos que ya esté en marcha en este Mac o el
//! propio de la app, que se instala y arranca cuando hace falta.
//!
//! El propio cuida de la memoria: antes de cargar mira si hay, y si el Mac se apura o el motor se
//! cierra, baja un escalón, lo dice y lo recuerda.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_brain::assistant::{MachineFacts, Por};
use undaload_brain::client::{ChatClient, ChatError};
use undaload_brain::contexto::Contexto;
use undaload_brain::eleccion::{self, Ajuste, Calidad, Estimacion, Motor, Nivel, Opcion};
use undaload_brain::instalador::{
    self, Avance, Caduca, Eleccion, Fallo, Instalacion, Lugares, Red,
};
use undaload_brain::memoria::{self, Falta, Memoria, Presion};
use undaload_brain::servidor::{EnDisco, Servidor};
use undaload_brain::significado::{Apartado, Significado};
use undaload_brain::{AssistantConfig, ManagerClient};
use undaload_engines::guardado;
use undaload_engines::salida::Salida;
use undaload_sistema::ritmo;

mod pieza;
mod relevo;
mod suelta;

/// Gestores de modelos que puede haber en este equipo; se prefiere el que ya tenga cargado el
/// nuestro.
const GESTORES: [&str; 4] = [
    "http://127.0.0.1:8794",
    "http://127.0.0.1:8792",
    "http://127.0.0.1:8790",
    "http://127.0.0.1:8796",
];
/// Sin preguntas durante este tiempo, el motor ya ha soltado la memoria él solo.
const DORMIDO: Duration = Duration::from_secs(600);
/// Miradas seguidas con macOS pidiendo memoria antes de hacerle caso: un pico no cuenta.
const APUROS: u32 = 3;
/// Con menos de esta parte de lo que necesita, cargar el modelo dejaría el Mac sin memoria.
const PARTE_MINIMA: f64 = 0.6;
/// Lo que hay que esperar de más para volver a intentarlo cuando el motor dijo que no con esto libre, en GiB.
const DE_MAS: f64 = 1.0;

/// Lo que ocupa Splash además de su tope, en GiB. Es lo que le cuenta un gestor.
const APARTE: f64 = 1.0;
/// Entre cuánto y cuánto se le da al nuestro en lugar del de un gestor, en GiB. Medido en un M5 Pro de 24 GB: con 12
/// contesta igual que con 13, y con 10 un cuarto más despacio (70 tokens por segundo). Por debajo no está probado, y lo
/// que pase de 12 le viene mejor al resto del Mac.
const EN_SU_LUGAR: (f64, f64) = (10.0, 12.0);
/// Hasta qué parte de la memoria del Mac puede quedar reservada con el modelo puesto: 21 de 24 GB. En uno de 24, macOS se ha caído
/// con 22,4. Un vídeo delante reserva entre uno y dos.
const TECHO: f64 = 21.0 / 24.0;

/// Lo que recuerda de la conversación en privado, en tokens: lo que está siempre en la memoria. Lo que pasa de ahí va al disco, y en
/// privado no se escribe nada.
const EN_PRIVADO: u32 = 64 * 1024;

/// A qué ritmo se espera por el modelo. En las pruebas, mucho más deprisa.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ritmos {
    /// Cada cuánto se mira. Es leer un número del sistema y, si cabe, preguntar a los gestores cómo están.
    pub(crate) cada: Duration,
    /// Sin cifras no se sabe si cabe: se vuelve a pedir, y muy de vez en cuando.
    pub(crate) a_ciegas: Duration,
    /// Después se deja, y se dice.
    pub(crate) tope: Duration,
    /// Lo que se queda cargado el nuestro sin usarse cuando está en lugar del de un gestor. Mientras está, los demás
    /// programas de la persona no pueden cargar el suyo.
    pub(crate) en_su_lugar: Duration,
}

impl Ritmos {
    const DE_SERIE: Self = Self {
        cada: Duration::from_secs(5),
        a_ciegas: Duration::from_secs(90),
        tope: Duration::from_secs(30 * 60),
        en_su_lugar: Duration::from_secs(300),
    };
}
textos! { const CAMBIO_LA_RED: &str = t!("Has cambiado de red mientras contestaba. Vuelve a preguntármelo."); }
textos! { const NO_PASA: &str = t!("Undine está instalada, pero en este Mac no contesta bien."); }
textos! { /// Ya no está en ninguno de sus sitios, y no hay otro que poner en su lugar.
pub(crate) const RETIRADO: &str = t!("Quien publicaba el modelo de Undine lo ha retirado. No es cosa tuya, y todo lo demás funciona sin ella. La app lo volverá a intentar sola con la próxima versión."); }
/// Cada cuánto se cuenta el avance de la descarga.
const RITMO_AVISOS: Duration = Duration::from_millis(250);

textos! { /// Puertos locales documentados/usados por los motores compatibles. Nunca se barre una red.
const MOTORES_CONOCIDOS: [(&str, u16); 8] = [
    (t!("LM Studio"), 1234),
    (t!("Ollama"), 11434),
    ("llama.cpp", 8080),
    (t!("Motor de Undaload"), 8794),
    (t!("Motor de Undaload"), 8792),
    (t!("Motor de Undaload"), 8790),
    (t!("Motor de Undaload"), 8796),
    (t!("Gestor de modelos"), 8800),
]; }
/// Los demás puertos de un gestor de modelos que da uno a cada programa.
const DEL_GESTOR: std::ops::RangeInclusive<u16> = 8810..=8820;

/// Un servidor que ha contestado a una petición OpenAI-compatible en este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotorCompatible {
    /// Nombre conocido del programa, cuando su puerto coincide.
    pub nombre: String,
    /// Base de la API. Se consultó solo en `127.0.0.1`.
    pub base: String,
    /// Los modelos que anuncia y valen para conversar.
    pub modelos: Vec<undaload_brain::ajenos::Anunciado>,
    /// Tiene alguno cargado, valga o no.
    pub con_uno: bool,
    /// Está contestando a alguien.
    pub ocupado: bool,
}

/// Busca solo en puertos conocidos del Mac y devuelve los servidores que tienen con quién conversar.
pub async fn detectar_motores_compatibles() -> Vec<MotorCompatible> {
    let Ok(cliente) = undaload_engines::salida::a_este_mac() else {
        return Vec::new();
    };
    let gestor = MOTORES_CONOCIDOS[7].0;
    let conocidos = MOTORES_CONOCIDOS.iter().copied();
    let mut encontrados = Vec::new();
    for (nombre, puerto) in conocidos.chain(DEL_GESTOR.map(|p| (gestor, p))) {
        let base = format!("http://127.0.0.1:{puerto}/v1");
        let Some(suyo) = undaload_brain::ajenos::preguntar(&cliente, &base).await else {
            continue;
        };
        // En un puerto de aquí puede estar el modelo de otro Mac, por un túnel. Aquí solo se dan los de este.
        let mira = move || undaload_sistema::puerto::es_de_este_mac(puerto);
        let de_aqui = tokio::task::spawn_blocking(mira).await.unwrap_or(false);
        if de_aqui && !suyo.modelos.is_empty() {
            encontrados.push(MotorCompatible {
                nombre: nombre.to_owned(),
                base,
                modelos: suyo.modelos,
                con_uno: suyo.con_uno,
                ocupado: suyo.ocupado,
            });
        }
    }
    encontrados
}

/// Situación del modelo.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Modelo {
    /// Todavía no se ha preguntado.
    #[default]
    Desconocido,
    /// Cargado y listo.
    Listo,
    /// Se cargará con el primer mensaje.
    EnReposo,
    /// Hay que descargarlo: bytes.
    Falta(u64),
    /// Lo que toca no cabe en el disco y esta versión más ligera sí: bytes.
    FaltaLigera(u64),
    /// Descargando.
    Bajando(Descarga),
    /// Comprobando lo descargado.
    Comprobando,
    /// Cargando en memoria.
    Arrancando,
    /// Este Mac no puede con él, y por qué.
    Impedido(String),
    /// La instalación falló, y por qué.
    Fallo(String),
}

impl Modelo {
    /// ¿Se está instalando?
    pub fn instalando(&self) -> bool {
        matches!(self, Self::Bajando(_) | Self::Comprobando)
    }

    /// ¿Puede contestar, aunque tenga que cargarse antes?
    pub fn disponible(&self) -> bool {
        matches!(
            self,
            Self::Desconocido | Self::Listo | Self::EnReposo | Self::Arrancando
        )
    }
}

/// Avance de la descarga del modelo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descarga {
    /// Bytes en disco.
    pub hechos: u64,
    /// Bytes totales.
    pub total: u64,
    /// Bytes por segundo, ya suavizados.
    pub velocidad: f64,
    /// Qué se está bajando, si ya se sabe.
    pub cual: Option<Calidad>,
}

impl Descarga {
    /// De 0 a 1.
    pub fn fraccion(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.hechos as f64 / self.total as f64) as f32
    }

    /// Segundos que faltan.
    pub fn restante(self) -> Option<u64> {
        (self.velocidad > 1.0)
            .then(|| (self.total.saturating_sub(self.hechos) as f64 / self.velocidad) as u64)
    }
}

/// Lo que va contando el modelo de la app.
#[derive(Clone, Debug, PartialEq)]
pub enum Noticia {
    /// Cambia su situación.
    Situacion(Modelo),
    /// Ha tenido que ocupar menos, y en qué se nota.
    Rebajado(&'static str),
    /// El grande no va bien en este Mac: hay que traer el pequeño.
    TraerElPequeno,
    /// Se empieza a descargar uno mejor que el que hay, y cuánto ocupa en bytes.
    Mejora(u64),
    /// Ya contesta ese.
    Relevado,
    /// Sus archivos estaban dañados y se han quitado: hay que volver a bajarlos.
    Danado,
    /// Otra app lo tiene ocupado y hay que esperar turno, o ya no.
    Ocupado(bool),
}

/// Lo que se recuerda de una vez para otra, en `asistente/ajuste.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Recuerdo {
    /// Con qué funcionó cuando lo de serie, o lo elegido, no cabía.
    rebajado: Option<Rebaja>,
    /// Tokens por segundo medidos aquí, por calidad.
    velocidades: BTreeMap<String, f64>,
    /// Se instaló sin sitio para probarlo: se mira cómo va con la primera respuesta.
    sin_probar: bool,
    /// El grande no va bien aquí: toca el pequeño, aunque aún no esté descargado.
    pequeno: bool,
    /// En los Mac en los que solo midiendo se sabe si el grande irá bien: ya se ha medido.
    medido: bool,
    /// Y la calidad con la que irá bien, si alguna.
    grande: Option<String>,
    /// La que ha relevado a la de antes, ya probada aquí.
    probada: Option<String>,
    /// A cuál ha relevado, mientras se guarda por si acaso, y desde cuándo.
    antes: Option<String>,
    desde: u64,
    /// La que iba a relevarla y aquí no va.
    no_va: Option<String>,
    /// De cuál se ha dicho que se descarga.
    avisado: Option<String>,
    /// Hasta cuándo no se vuelve a intentar, en segundos desde 1970.
    otro_dia: u64,
    /// En qué Mac se midió todo esto. Con otro chip u otra memoria se vuelve a mirar desde el principio.
    mac: String,
}

/// Lo que cambia con otro Mac, o al ampliarlo.
fn cual_es(equipo: &MachineFacts) -> String {
    let (chip, gpu) = (equipo.chip.as_deref().unwrap_or("?"), equipo.gpu_cores);
    format!("{chip}, {} GPU, {:.0} GB", gpu.unwrap_or(0), equipo.ram_gib)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Rebaja {
    calidad: String,
    contexto: u32,
    recorte: u32,
}

/// Qué hacer antes de cargar el modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arranque {
    Adelante,
    Bajar,
    AhoraNo,
}

/// Según cómo ande de memoria el Mac y lo que se quiere cargar.
fn arranque(memoria: Option<Memoria>, e: &Estimacion) -> Arranque {
    let Some(m) = memoria else {
        return Arranque::Adelante;
    };
    let hace_falta = f64::from(e.memoria) / 1024.0;
    match m.presion {
        Presion::Critica => Arranque::AhoraNo,
        _ if m.disponible_gib < hace_falta * PARTE_MINIMA => Arranque::AhoraNo,
        Presion::Alta => Arranque::Bajar,
        Presion::Normal => Arranque::Adelante,
    }
}

/// En qué se nota pasar de un ajuste al siguiente.
fn en_que_se_nota(antes: &Ajuste, ahora: &Ajuste) -> &'static str {
    if ahora.contexto < antes.contexto && ahora.calidad == antes.calidad {
        t!("Este Mac iba justo de memoria. Undine sigue, pero recuerda menos de la conversación")
    } else if ahora.calidad == Calidad::PEQUENA && antes.calidad != Calidad::PEQUENA {
        t!("Este Mac iba justo de memoria. Undine sigue, con el modelo pequeño")
    } else if ahora.calidad < antes.calidad {
        t!("Este Mac iba justo de memoria. Undine sigue, con la calidad más ligera")
    } else {
        t!("Este Mac iba justo de memoria. Undine sigue, algo más despacio")
    }
}

/// Una calidad, tal como se enseña en los ajustes.
#[derive(Clone, Debug, PartialEq)]
pub struct Fila {
    /// Qué es y qué esperar.
    pub opcion: Opcion,
    /// Ya está en el disco.
    pub en_disco: bool,
    /// Bytes que habría que bajar.
    pub por_bajar: u64,
    /// Por qué no se puede elegir.
    pub impide: Option<String>,
    /// Bytes que se recuperan al borrarla, si la bajó la app.
    pub borrable: Option<u64>,
    /// Tokens por segundo medidos en este Mac.
    pub medida: Option<f64>,
}

/// Todo lo que hace falta para enseñar los ajustes del asistente.
#[derive(Clone, Debug, PartialEq)]
pub struct Panorama {
    /// Las calidades, de menos a más.
    pub filas: Vec<Fila>,
    /// Los contextos, con la calidad vigente.
    pub contextos: Vec<Opcion>,
    /// Con qué se sirve, o se serviría.
    pub vigente: Ajuste,
    /// Lo decide la app.
    pub automatico: bool,
    /// Va con menos de lo que le tocaría porque el Mac iba justo.
    pub rebajado: bool,
    /// Lo sirve otro programa de este Mac.
    pub ajeno: bool,
    /// Quién contesta ahora mismo.
    pub contesta: Contesta,
}

/// Quién tiene cargado el modelo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Contesta {
    /// Nadie: se cargará con la primera pregunta.
    #[default]
    Nadie,
    /// El gestor de modelos que ya usa la persona.
    Gestor,
    /// El de la app, con esa memoria en MiB. `en_su_lugar`: hay un gestor, y no le cabía.
    Propio {
        /// Qué motor y con qué.
        ajuste: Ajuste,
        /// Lo que ocupa, en MiB.
        memoria: u32,
        /// Hace las veces del gestor.
        en_su_lugar: bool,
    },
}

/// Lo que se instalaría: lo elegido o, si no se ha elegido calidad y la que toca no cabe en el
/// disco, la mejor más ligera que sí quepa. Devuelve si es la ligera.
fn que_instalar(lugares: &Lugares, equipo: &MachineFacts, eleccion: Eleccion) -> (Eleccion, bool) {
    let cabe = |e: Eleccion| {
        let ajuste = instalador::deseado(equipo, e).ok()?;
        let faltan = lugares.por_bajar(&lugares.faltan(ajuste));
        Some((ajuste, instalador::impedimento(lugares, faltan).is_none()))
    };
    let toca = match cabe(eleccion) {
        Some((ajuste, false)) if eleccion.calidad.is_none() => ajuste.calidad,
        _ => return (eleccion, false),
    };
    let con = |calidad| Eleccion {
        calidad: Some(calidad),
        ..eleccion
    };
    mas_ligera(toca, |c| {
        cabe(con(c)).is_some_and(|(a, si)| si && a.calidad == c)
    })
    .map_or((eleccion, false), |c| (con(c), true))
}

/// La mejor por debajo de `toca` que cabe; la última, la del modelo pequeño.
fn mas_ligera(toca: Calidad, cabe: impl Fn(Calidad) -> bool) -> Option<Calidad> {
    let menores = |reserva| {
        Calidad::todas()
            .rev()
            .filter(move |c| *c < toca && c.datos().reserva == reserva)
    };
    // Antes otro tamaño de la misma compresión que la que se guarda de reserva.
    let pequeno = (toca != Calidad::PEQUENA).then_some(Calidad::PEQUENA);
    menores(false)
        .chain(menores(true))
        .chain(pequeno)
        .find(|c| cabe(*c))
}

/// Un motor en marcha.
trait EnMarcha: Send {
    fn vivo(&mut self) -> bool;
    fn ajuste(&self) -> Ajuste;
    fn base(&self) -> &str;
    fn clave(&self) -> &str;
    fn velocidad(&self) -> Option<f64>;
    fn en_disco(&self) -> EnDisco;
    fn limite(&self) -> Duration;
}

impl EnMarcha for Servidor {
    fn vivo(&mut self) -> bool {
        self.vivo()
    }
    fn ajuste(&self) -> Ajuste {
        self.ajuste()
    }
    fn base(&self) -> &str {
        self.base()
    }
    fn clave(&self) -> &str {
        self.clave()
    }
    fn limite(&self) -> Duration {
        Servidor::limite(self)
    }
    fn en_disco(&self) -> EnDisco {
        Servidor::en_disco(self)
    }
    fn velocidad(&self) -> Option<f64> {
        self.velocidad()
    }
}

type Arrancado<'a> = Pin<Box<dyn Future<Output = Result<Box<dyn EnMarcha>, Fallo>> + Send + 'a>>;

/// Lo que cambia de un Mac a otro: cómo se carga el modelo y cuánta memoria queda.
trait Mac: Send + Sync {
    fn arrancar<'a>(
        &'a self,
        instalacion: &'a Instalacion,
        equipo: &'a MachineFacts,
        propia: &'a Path,
        en_disco: EnDisco,
    ) -> Arrancado<'a>;
    fn memoria(&self, ram_gib: f64) -> Option<Memoria>;
    /// La que macOS no puede mover, en GiB: es la que mira un gestor antes de negarse.
    fn reservada(&self) -> Option<f64>;

    /// Apaga lo que tenga cargado Undaload además del asistente y espera a que suelte la memoria. No vuelve mientras viva
    /// lo que devuelve.
    fn apartar<'a>(&'a self) -> Pin<Box<dyn Future<Output = Option<Apartado>> + Send + 'a>>;
    /// ¿Era nuestro ese proceso? Lo es también el que ya no está: lo que estorbaba se ha ido.
    fn es_nuestro(&self, pid: u32) -> bool;
    fn vive(&self, pid: u32) -> bool;
    /// Lo deprisa que lee el disco de esa carpeta y que mueve la memoria. Tarda un par de segundos.
    fn ritmo(&self, carpeta: &Path) -> std::io::Result<ritmo::Ritmo>;
    /// Lo que hay que apartar.
    fn con_significado(&self, _suyo: Significado) {}

    /// Lo primero que se le pide a uno recién instalado.
    fn probar<'a>(
        &'a self,
        base: &'a str,
        clave: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

    /// Los archivos de una instalación que no son los que se publicaron.
    fn danados<'a>(
        &'a self,
        lugares: &'a Lugares,
        ajuste: Ajuste,
    ) -> Pin<Box<dyn Future<Output = Vec<PathBuf>> + Send + 'a>>;
}

/// Este, y lo que Undaload tiene cargado además del asistente.
struct EsteMac(OnceLock<Significado>);

impl Mac for EsteMac {
    fn apartar<'a>(&'a self) -> Pin<Box<dyn Future<Output = Option<Apartado>> + Send + 'a>> {
        Box::pin(async move { Some(self.0.get()?.apartar().await) })
    }

    fn es_nuestro(&self, pid: u32) -> bool {
        !self.vive(pid) || undaload_sistema::puerto::es_descendiente(pid, std::process::id())
    }

    fn vive(&self, pid: u32) -> bool {
        i32::try_from(pid).is_ok_and(|p| {
            // SAFETY: con la señal cero no se manda nada: solo dice si está. El de otro usuario contesta `EPERM`.
            let fin = unsafe { libc::kill(p, 0) };
            fin == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
        })
    }

    fn ritmo(&self, carpeta: &Path) -> std::io::Result<ritmo::Ritmo> {
        ritmo::Ritmo::medir(carpeta)
    }

    fn con_significado(&self, suyo: Significado) {
        let _ = self.0.set(suyo);
    }

    fn arrancar<'a>(
        &'a self,
        instalacion: &'a Instalacion,
        equipo: &'a MachineFacts,
        propia: &'a Path,
        en_disco: EnDisco,
    ) -> Arrancado<'a> {
        Box::pin(async move {
            let servidor = Servidor::arrancar(instalacion, equipo, propia, en_disco).await?;
            Ok(Box::new(servidor) as Box<dyn EnMarcha>)
        })
    }

    fn memoria(&self, ram_gib: f64) -> Option<Memoria> {
        Memoria::ahora(ram_gib)
    }

    fn probar<'a>(
        &'a self,
        base: &'a str,
        clave: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(undaload_brain::motores::primera_prueba(
            base,
            clave,
            instalador::MODELO,
        ))
    }

    fn reservada(&self) -> Option<f64> {
        memoria::reservada()
    }

    fn danados<'a>(
        &'a self,
        lugares: &'a Lugares,
        ajuste: Ajuste,
    ) -> Pin<Box<dyn Future<Output = Vec<PathBuf>> + Send + 'a>> {
        Box::pin(lugares.danados(ajuste))
    }
}

/// El modelo que instala y sirve la app.
pub struct Propio {
    mac: Arc<dyn Mac>,
    lugares: Lugares,
    /// Los gestores de modelos que puede haber en marcha en este Mac.
    gestores: Vec<String>,
    /// A qué ritmo se espera por él.
    pub(crate) ritmos: Ritmos,
    /// Por dónde se baja.
    red: Red,
    /// Por dónde se habla con un motor de Internet.
    salida: Salida,
    /// Con qué se le habla a un servidor de Internet con la búsqueda privada puesta.
    por_tor: OnceLock<undaload_engines::por_tor::Tor>,
    cliente_por_tor: OnceLock<undaload_engines::por_tor::Cliente>,
    /// Se mira la primera vez que hace falta, que nunca es en el hilo de la ventana.
    equipo: OnceLock<MachineFacts>,
    eleccion: Mutex<Eleccion>,
    recuerdo: Mutex<Recuerdo>,
    servidor: Arc<tokio::sync::Mutex<Option<Box<dyn EnMarcha>>>>,
    /// El que está en marcha hace las veces del de un gestor, que no podía cargarlo.
    sustituye: Arc<AtomicBool>,
    /// Se acaba de quitar un modelo dañado.
    danado: AtomicBool,
    /// Está instalado y no ha pasado la prueba, ni con lo mínimo.
    no_pasa: AtomicBool,
    ocupado: AtomicBool,
    /// Se está trayendo o probando el que releva al de antes.
    relevando: AtomicBool,
    /// La persona ha elegido otra cosa.
    cambia: tokio::sync::Notify,
    /// La app se está cerrando: no se arranca nada más.
    cerrado: AtomicBool,
    /// Respuestas en curso.
    contestando: Arc<AtomicU32>,
    /// De esas, las que está dando nuestro motor: hasta que acaben no se cambia por otro.
    en_el_nuestro: AtomicU32,
    /// La persona está en privado, pregunte quien pregunte.
    en_privado: AtomicBool,
    /// Miradas seguidas con poca memoria.
    apuros: AtomicU32,
    /// Última vez que se usó.
    usado: Arc<Mutex<Option<Instant>>>,
    /// Sube cada vez que se carga: quien vigilara al de antes lo deja.
    vigia: Arc<AtomicU32>,
    /// El último techo que ha dicho un gestor: no siempre lo dice.
    techo: Mutex<Option<f64>>,
    /// Cuánta conversación admite el último que ha atendido, y quién era.
    contexto: Mutex<Option<Sabido>>,
}

/// Lo que ha dicho de su contexto un servidor.
#[derive(Clone, Debug)]
struct Sabido {
    url: String,
    modelo: String,
    /// Nada, si no lo ha dicho.
    cabe: Option<Contexto>,
    /// Deja pedir las herramientas que solo ha leído en la charla.
    lo_leido: bool,
    cuando: Instant,
}

/// Cada cuánto se vuelve a preguntar: su dueño puede haberlo cargado con otro.
const CONTEXTO_VALE: Duration = Duration::from_secs(600);
/// Hasta dónde se llena la charla con el modelo de otro equipo. No se sabe a qué ritmo irá: si escribe despacio, se nota al contestar.
const LIGERA_FUERA: u32 = eleccion::CHARLA_LARGA;

/// Lo que se espera a que se sepa por dónde ir antes de decir que Tor no está.
const ESPERAR_A_TOR: Duration = Duration::from_secs(60);

/// Los modelos se bajan por donde haya elegido la persona, y al elegir otra red siguen por ella.
pub(crate) fn por_la_salida(salida: &Salida) -> Red {
    let salida = salida.clone();
    Red::nueva(move |cliente| {
        let (cliente, cambio) = salida.abrir(cliente)?;
        let caduca: Caduca = Box::pin(cambio.llega());
        Ok((cliente, caduca))
    })
}

fn abrir<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Propio {
    /// Con los datos de la app en `datos` y lo que haya elegido la persona. Lo que baje va por `salida`.
    pub fn nuevo(datos: &Path, eleccion: Eleccion, salida: Salida) -> Self {
        Self::en(
            Arc::new(EsteMac(OnceLock::new())),
            Lugares::del_usuario(datos),
            OnceLock::new(),
            eleccion,
            salida,
        )
    }

    fn equipo(&self) -> &MachineFacts {
        self.equipo
            .get_or_init(|| MachineFacts::de_este_mac().clone())
    }

    fn en(
        mac: Arc<dyn Mac>,
        lugares: Lugares,
        equipo: OnceLock<MachineFacts>,
        eleccion: Eleccion,
        salida: Salida,
    ) -> Self {
        let recuerdo = guardado::leer(&lugares.propia.join("ajuste.json"), |datos| {
            serde_json::from_slice(datos).ok()
        });
        Self {
            mac,
            lugares,
            gestores: GESTORES.map(str::to_owned).to_vec(),
            ritmos: Ritmos::DE_SERIE,
            red: por_la_salida(&salida),
            salida,
            por_tor: OnceLock::new(),
            cliente_por_tor: OnceLock::new(),
            equipo,
            eleccion: Mutex::new(eleccion),
            recuerdo: Mutex::new(recuerdo.unwrap_or_default()),
            servidor: Arc::default(),
            sustituye: Arc::default(),
            danado: AtomicBool::new(false),
            no_pasa: AtomicBool::new(false),
            ocupado: AtomicBool::new(false),
            relevando: AtomicBool::new(false),
            cambia: tokio::sync::Notify::new(),
            cerrado: AtomicBool::new(false),
            contestando: Arc::default(),
            en_el_nuestro: AtomicU32::new(0),
            en_privado: AtomicBool::new(false),
            apuros: AtomicU32::new(0),
            usado: Arc::default(),
            vigia: Arc::default(),
            techo: Mutex::default(),
            contexto: Mutex::default(),
        }
    }

    /// Cuánta conversación admite el modelo que atiende. Nada hasta que conteste por primera vez, o si no hay manera de saberlo.
    pub(crate) fn contexto(&self) -> Option<Contexto> {
        abrir(&self.contexto).as_ref()?.cabe
    }

    /// ¿Se le pueden dar herramientas escritas en la charla? No, hasta que conteste por primera vez.
    pub(crate) fn deja_pedir_lo_leido(&self) -> bool {
        abrir(&self.contexto).as_ref().is_some_and(|s| s.lo_leido)
    }

    /// Pide, y de paso se entera de cuánto admite quien contesta si no se sabe o hace rato.
    async fn enterandose<T, F: Future<Output = Result<T, ChatError>>>(
        &self,
        config: AssistantConfig,
        pedir: impl Fn(AssistantConfig) -> F,
    ) -> Result<T, ChatError> {
        let sabido = abrir(&self.contexto).as_ref().is_some_and(|s| {
            s.url == config.chat_url
                && s.modelo == config.chat_model
                && s.cuando.elapsed() < CONTEXTO_VALE
        });
        if sabido {
            return pedir(config).await;
        }
        let suyo = config.clone();
        let respuesta = pedir(config).await;
        // Si se ha negado o se ha caído, no hay a quién preguntarle.
        if respuesta.is_ok() {
            self.preguntar_el_contexto(&suyo).await;
        }
        respuesta
    }

    async fn preguntar_el_contexto(&self, config: &AssistantConfig) {
        let cliente = ChatClient::de(config);
        let tope = cliente.contexto(&config.chat_model).await;
        let lo_leido = cliente.deja_pedir_lo_leido(&config.chat_model).await;
        let ligera = if config.motor_elegido {
            LIGERA_FUERA
        } else {
            // Lo sirva la app o un gestor de este Mac, lee y escribe este Mac.
            self.vigente()
                .map_or(LIGERA_FUERA, |i| eleccion::ligera(self.equipo(), &i.ajuste))
        };
        *abrir(&self.contexto) = Some(Sabido {
            url: config.chat_url.clone(),
            modelo: config.chat_model.clone(),
            cabe: tope.map(|tope| Contexto::nuevo(tope, ligera)),
            lo_leido,
            cuando: Instant::now(),
        });
    }

    /// Con qué se sale por Tor. Hasta que haga falta no se abre nada.
    pub(crate) fn con_tor(&self, tor: undaload_engines::por_tor::Tor) {
        let _ = self.por_tor.set(tor);
    }

    /// La app se cierra y el motor ya no está: que no se quede montado su disco. No tarda más de `plazo`.
    pub(crate) fn desmontar(&self, plazo: Duration) {
        undaload_brain::cofre::desmontar_ya(&self.lugares.propia, plazo);
    }

    /// Al abrir la app: si la vez anterior se quedó montado, se quita.
    pub(crate) async fn recoger(&self) {
        // Con el servidor cogido no puede arrancar un motor a la vez y quedarse sin el suyo.
        let servidor = self.servidor.lock().await;
        if servidor.is_none() {
            undaload_brain::cofre::recoger(&self.lugares.propia).await;
        }
    }

    /// Entra o sale de la búsqueda privada. Se nota en la siguiente pregunta.
    pub(crate) fn poner_en_privado(&self, puesto: bool) {
        self.en_privado.store(puesto, Ordering::Release);
    }

    /// Tras entrar o salir de privado: si el nuestro estaba cargado y así no vale, se pone ya el otro, para que no lo espere
    /// la siguiente pregunta. Dormido solo se quita: nadie lo está usando.
    pub(crate) async fn al_cambiar_de_modo(
        &self,
        config: AssistantConfig,
        avisar: impl Fn(Noticia),
    ) {
        let en_disco = self.que_puede_escribir(false);
        let no_vale = self.servidor.lock().await.as_mut().is_some_and(|s| {
            s.vivo() && s.ajuste().motor == Motor::Splash && s.en_disco() != en_disco
        });
        if !no_vale || config.motor_elegido {
            return;
        }
        if self.usado_hace(DORMIDO) {
            // Si ahora no se puede, lo dirá la siguiente pregunta, que lo vuelve a intentar.
            if let Err(e) = self.preparar(config, en_disco, &avisar).await {
                undaload_sistema::diario::anotar("asistente", e);
            }
        } else if !self.contestando() {
            self.soltar().await;
        }
    }

    fn que_puede_escribir(&self, en_privado: bool) -> EnDisco {
        if en_privado || self.en_privado.load(Ordering::Acquire) {
            EnDisco::Nada
        } else {
            EnDisco::DePaso
        }
    }

    /// Apaga el servidor propio para siempre: la app se cierra.
    pub async fn cerrar(&self) {
        self.cerrado.store(true, Ordering::Release);
        *self.servidor.lock().await = None;
    }

    /// Cambia lo elegido. Se nota en la siguiente pregunta, y lo que se rebajó antes se olvida: la
    /// persona quiere probar otra cosa.
    pub fn elegir(&self, eleccion: Eleccion) {
        *abrir(&self.eleccion) = eleccion;
        self.cambia.notify_waiters();
        self.no_pasa.store(false, Ordering::Release);
        self.recordar(|r| {
            r.rebajado = None;
            r.pequeno = false;
            (r.medido, r.grande) = (false, None);
            (r.no_va, r.otro_dia) = (None, 0);
        });
    }

    /// Lo elegido o, si lo decide la app, lo que se ha visto que va bien aquí.
    fn lo_que_toca(&self) -> Eleccion {
        self.mirar_si_es_otro_mac();
        let suya = *abrir(&self.eleccion);
        let visto = {
            let r = abrir(&self.recuerdo);
            if r.pequeno {
                Some(Calidad::PEQUENA)
            } else {
                r.grande.as_deref().and_then(Calidad::de)
            }
        };
        Eleccion {
            calidad: suya
                .calidad
                .or(visto)
                .or_else(|| self.relevo().map(|(vieja, _)| vieja)),
            ..suya
        }
    }

    /// Antes de descargar nada: en un Mac dudoso mide lo que decide si el grande irá bien. Si no, dice con cuál se queda.
    async fn salir_de_dudas(&self) -> Option<Noticia> {
        let decidido = {
            let r = abrir(&self.recuerdo);
            r.pequeno || r.medido || abrir(&self.eleccion).calidad.is_some()
        };
        eleccion::quiza(self.equipo()).filter(|_| !decidido)?;
        let (mac, carpeta) = (self.mac.clone(), self.lugares.propia.clone());
        let ritmo = tokio::task::spawn_blocking(move || mac.ritmo(&carpeta)).await;
        // Sin poder medirlo, el que seguro que va.
        let grande = match ritmo {
            Ok(Ok(ritmo)) => {
                undaload_sistema::diario::anotar("asistente", format!("ritmo: {ritmo:?}"));
                eleccion::la_que_ira_bien(self.equipo(), &ritmo)
            }
            _ => None,
        };
        self.recordar(|r| {
            r.medido = true;
            r.grande = grande.map(|a| a.calidad.datos().sigla.clone());
        });
        grande.is_none().then(|| {
            Noticia::Rebajado(t!(
                "En este Mac el modelo grande iría lento, así que Undine lleva el pequeño. El grande sigue en Ajustes, por si lo prefieres"
            ))
        })
    }

    /// Los datos de la app pasan de un Mac a otro con el asistente de migración: lo medido en el de antes no vale en este.
    fn mirar_si_es_otro_mac(&self) {
        let este = cual_es(self.equipo());
        self.recordar(|r| {
            if !r.mac.is_empty() && r.mac != este {
                *r = Recuerdo {
                    sin_probar: true,
                    ..Recuerdo::default()
                };
            }
            r.mac = este;
        });
    }

    /// Suelta el motor en marcha: el siguiente arrancará con lo que esté elegido entonces.
    pub async fn soltar(&self) {
        self.sustituye.store(false, Ordering::Release);
        *self.servidor.lock().await = None;
    }

    /// Borra los pesos de una calidad que bajó la app. La que se está usando, no.
    pub fn borrar(&self, calidad: Calidad) -> Result<(), String> {
        self.lugares.borrar(calidad).map_err(|e| {
            undaload_sistema::diario::anotar("asistente", &e);
            tf!(
                "No se pudo borrar: {}",
                undaload_sistema::diario::del_disco(e.kind())
            )
        })
    }

    /// Lo que ocupa lo que se quedó a medias, en bytes.
    pub(crate) fn ocupa_lo_de_a_medias(&self) -> u64 {
        self.lugares.ocupa_lo_de_a_medias()
    }

    /// Quita lo que se quedó a medias. Mientras se baja, no.
    pub(crate) fn quitar_lo_de_a_medias(&self) -> Result<(), String> {
        if self.ocupado.load(Ordering::Acquire) {
            return Err(t!("Se está descargando ahora mismo").to_owned());
        }
        self.lugares.quitar_lo_de_a_medias().map_err(|e| {
            undaload_sistema::diario::anotar("asistente", &e);
            tf!(
                "No se pudo borrar: {}",
                undaload_sistema::diario::del_disco(e.kind())
            )
        })?;
        Ok(())
    }

    fn recordar(&self, cambio: impl FnOnce(&mut Recuerdo)) {
        let mut recuerdo = abrir(&self.recuerdo);
        let antes = recuerdo.clone();
        cambio(&mut recuerdo);
        if *recuerdo == antes {
            return;
        }
        let guardar = || -> undaload_engines::Result<()> {
            let datos = serde_json::to_vec_pretty(&*recuerdo)?;
            guardado::guardar(&self.lugares.propia.join("ajuste.json"), &datos)
        };
        if let Err(e) = guardar() {
            undaload_sistema::diario::anotar("asistente", e);
        }
    }

    /// Lo que se puede servir ya, con lo que se rebajó la última vez.
    fn vigente(&self) -> Option<Instalacion> {
        let toca = self.lo_que_toca();
        let lista = self.lugares.instalada(self.equipo(), toca)?;
        let rebaja = abrir(&self.recuerdo).rebajado.clone();
        rebaja
            .and_then(|r| {
                let calidad = Calidad::de(&r.calidad)?;
                self.lugares.con_ajuste(Ajuste {
                    contexto: r.contexto,
                    recorte: r.recorte,
                    ..Ajuste::con(self.equipo(), lista.ajuste.motor, calidad)
                })
            })
            .or(Some(lista))
    }

    /// El siguiente ajuste que ocupa menos con lo que ya hay en el disco.
    fn escalon(&self, ajuste: &Ajuste) -> Option<Ajuste> {
        let en_disco: Vec<Calidad> = self.lugares.en_disco().iter().map(|(c, _)| *c).collect();
        eleccion::escalon(self.equipo(), ajuste, &en_disco)
    }

    fn quedarse_con(&self, a: &Ajuste) {
        let rebaja = Rebaja {
            calidad: a.calidad.datos().sigla.clone(),
            contexto: a.contexto,
            recorte: a.recorte,
        };
        self.recordar(|r| r.rebajado = Some(rebaja));
    }

    /// ¿Lo ha usado la persona en ese rato?
    pub(crate) fn usado_hace(&self, rato: Duration) -> bool {
        abrir(&self.usado).is_some_and(|u| u.elapsed() < rato)
    }

    #[cfg(test)]
    pub(crate) fn se_acaba_de_usar(&self) {
        *abrir(&self.usado) = Some(Instant::now());
    }

    /// Configuración del modelo si ya está cargado en memoria (propio o de un gestor), sin cargar
    /// ni despertar nada y sin molestar si está atendiendo otra petición.
    pub async fn ya_cargado(&self, modelo: &str) -> Option<AssistantConfig> {
        use undaload_brain::opinar::PLAZO_OPINION;
        if let Ok(mut servidor) = self.servidor.try_lock()
            && let Some(activo) = servidor.as_mut()
            && activo.vivo()
            && self.contestando.load(Ordering::Acquire) == 0
            && (activo.en_disco() == EnDisco::Nada || !self.en_privado.load(Ordering::Acquire))
        {
            return Some(AssistantConfig {
                chat_model: modelo.to_owned(),
                chat_url: format!("{}/v1", activo.base()),
                chat_key: Some(activo.clave().to_owned()),
                limite: activo.limite().min(PLAZO_OPINION),
                ..AssistantConfig::default()
            });
        }
        if abrir(&self.eleccion).propia() {
            return None;
        }
        for base in &self.gestores {
            let cliente = al_gestor(base);
            let Ok(Ok(estado)) =
                tokio::time::timeout(Duration::from_secs(1), cliente.state()).await
            else {
                continue;
            };
            if estado.loaded_model() == Some(modelo) && estado.en_vuelo == 0 {
                return Some(AssistantConfig {
                    chat_model: modelo.to_owned(),
                    chat_url: format!("{base}/v1"),
                    chat_key: None,
                    limite: PLAZO_OPINION,
                    ..AssistantConfig::default()
                });
            }
        }
        None
    }

    /// ¿Se le puede pedir algo sin quitárselo a nadie? Si no se sabe, sí.
    pub(crate) async fn libre(&self) -> bool {
        if self.contestando() {
            return false;
        }
        let url = abrir(&self.contexto).as_ref().map(|s| s.url.clone());
        let Some(url) = url.filter(|u| undaload_brain::ocurrente::es_de_este_mac(u)) else {
            return true;
        };
        let gestor = al_gestor(url.trim_end_matches('/').trim_end_matches("/v1"));
        let estado = tokio::time::timeout(Duration::from_secs(2), gestor.state()).await;
        !matches!(estado, Ok(Ok(e)) if e.en_vuelo > 0)
    }

    /// ¿Está contestando a alguien ahora mismo?
    pub(crate) fn contestando(&self) -> bool {
        self.contestando.load(Ordering::Acquire) > 0
    }

    /// Situación actual, o `None` si se está instalando o arrancando y ya la cuenta esa tarea.
    pub async fn situacion(&self, modelo: &str) -> Option<Modelo> {
        if self.ocupado.load(Ordering::Acquire) {
            return None;
        }
        if let Some((_, cargado)) = self.ajeno(modelo).await {
            return Some(if cargado || self.vivo().await {
                Modelo::Listo
            } else {
                Modelo::EnReposo
            });
        }
        if self
            .servidor
            .try_lock()
            .is_ok_and(|mut s| s.as_mut().is_some_and(|s| s.vivo()))
        {
            return Some(Modelo::Listo);
        }
        let (lugares, equipo) = (self.lugares.clone(), self.equipo().clone());
        let eleccion = self.lo_que_toca();
        let no_pasa = self.no_pasa.load(Ordering::Acquire);
        tokio::task::spawn_blocking(move || {
            if lugares.instalada(&equipo, eleccion).is_some() {
                return if no_pasa {
                    Modelo::Fallo((*NO_PASA).to_owned())
                } else {
                    Modelo::EnReposo
                };
            }
            let (eleccion, ligera) = que_instalar(&lugares, &equipo, eleccion);
            let ajuste = match instalador::deseado(&equipo, eleccion) {
                Ok(ajuste) => ajuste,
                Err(motivo) => return Modelo::Impedido(motivo.mensaje()),
            };
            let faltan = lugares.por_bajar(&lugares.faltan(ajuste));
            match instalador::impedimento(&lugares, faltan) {
                Some(motivo) => Modelo::Impedido(motivo.mensaje()),
                None if ligera => Modelo::FaltaLigera(faltan),
                None => Modelo::Falta(faltan),
            }
        })
        .await
        .ok()
    }

    /// Otro programa de este Mac que ya sirve el modelo. Si la persona ha elegido calidad o contexto en Undaload, solo vale el
    /// que ya está cargado: dos a la vez no caben.
    async fn ajeno(&self, modelo: &str) -> Option<(String, bool)> {
        let bases = self.gestores.iter().map(String::as_str);
        let (base, cargado) = gestor_entre(bases, modelo).await?;
        (cargado || !abrir(&self.eleccion).propia()).then(|| (base.to_owned(), cargado))
    }

    /// Ese ajuste en lo que dejan libre los demás, con lo que hay reservado. `None` si no cabe.
    fn en_lo_que_queda(&self, a: &Ajuste, reservada: Option<f64>) -> Option<Ajuste> {
        let Some(hay) = reservada.filter(|_| a.motor == Motor::Splash) else {
            return Some(*a);
        };
        let libre = self.equipo().ram_gib * TECHO - hay - APARTE;
        eleccion::con_tope(self.equipo(), a, libre * 1024.0)
    }

    /// Cuántas peticiones lleva a la vez quien sirve ese modelo, con la nuestra, si lo dice. A uno de Internet no se le pregunta.
    pub(crate) async fn cuantas_atiende(&self, config: &AssistantConfig) -> Option<usize> {
        let base = if config.motor_elegido {
            let suya = config.direccion_elegida.as_deref()?;
            crate::calidad::es_de_casa(suya).then(|| suya.to_owned())?
        } else {
            self.ajeno(&config.chat_model).await?.0
        };
        let gestor = al_gestor(base.trim_end_matches('/').trim_end_matches("/v1"));
        let estado = tokio::time::timeout(Duration::from_secs(2), gestor.state()).await;
        Some(estado.ok()?.ok()?.en_vuelo as usize)
    }

    /// ¿Está el nuestro en marcha?
    async fn vivo(&self) -> bool {
        self.servidor
            .lock()
            .await
            .as_mut()
            .is_some_and(|s| s.vivo())
    }

    /// Con qué se cargaría el nuestro ahora mismo en lugar del de un gestor que se ha negado: el mismo modelo y la misma
    /// calidad, con lo que quede bajo el mismo techo. Se mide cada vez.
    async fn en_su_lugar(&self, falta: &Falta) -> Option<Instalacion> {
        let techo = {
            let mut sabido = abrir(&self.techo);
            *sabido = falta.techo.or(*sabido);
            *sabido
        };
        let (mac, ram) = (self.mac.clone(), self.equipo().ram_gib);
        let medir = move || (mac.reservada(), mac.memoria(ram));
        let (reservada, memoria) = tokio::task::spawn_blocking(medir).await.ok()?;
        let (minimo, maximo) = EN_SU_LUGAR;
        // Sin techo que respetar manda lo que se mira siempre antes de cargarlo, unas líneas más abajo.
        let libre = match techo {
            Some(techo) => techo - reservada? - APARTE,
            None => maximo,
        };
        if libre < minimo {
            return None;
        }
        let libre = libre.min(maximo);
        let entero = self.vigente()?.ajuste;
        let ajuste = eleccion::con_tope(self.equipo(), &entero, libre * 1024.0)?;
        let e = eleccion::estimar(self.equipo(), &ajuste);
        // Un gestor solo mira la reservada; si además macOS va apurado, no se carga nada.
        if arranque(memoria, &e) == Arranque::AhoraNo {
            return None;
        }
        self.lugares.con_ajuste(ajuste)
    }

    /// El gestor no puede cargarlo: lo sirve la app con menos memoria. Dice si está listo.
    async fn sustituir(&self, falta: &Falta, en_disco: EnDisco, avisar: &impl Fn(Noticia)) -> bool {
        // Dos modelos a la vez, nunca: ni el nuestro con el de otra app.
        if falta.ajeno.is_some()
            || self.cerrado.load(Ordering::Acquire)
            || self.otro_cargado().await
        {
            return false;
        }
        let mut servidor = self.servidor.lock().await;
        let Some(instalacion) = self.en_su_lugar(falta).await else {
            return false;
        };
        let _ocupado = Ocupado::nuevo(&self.ocupado);
        *servidor = None;
        avisar(Noticia::Situacion(Modelo::Arrancando));
        let propia = &self.lugares.propia;
        let (mac, equipo) = (&self.mac, self.equipo());
        match mac.arrancar(&instalacion, equipo, propia, en_disco).await {
            Ok(nuevo) => {
                *servidor = Some(nuevo);
                self.sustituye.store(true, Ordering::Release);
                *abrir(&self.usado) = Some(Instant::now());
                avisar(Noticia::Situacion(Modelo::Listo));
                self.irse_si_estorba();
                true
            }
            Err(fallo) => {
                undaload_sistema::diario::anotar("asistente", fallo.mensaje());
                avisar(Noticia::Situacion(Modelo::EnReposo));
                false
            }
        }
    }

    /// Mientras el nuestro está cargado, los demás programas de la persona no pueden cargar el suyo. Se suelta en cuanto uno lo
    /// pide, y al rato de no usarse si hay algún gestor. A media respuesta, nunca.
    fn irse_si_estorba(&self) {
        let (servidor, usado) = (self.servidor.clone(), self.usado.clone());
        let (contestando, marca) = (self.contestando.clone(), self.sustituye.clone());
        let (gestores, ritmos) = (self.gestores.clone(), self.ritmos);
        let vigia = self.vigia.clone();
        let vez = vigia.fetch_add(1, Ordering::AcqRel) + 1;
        let llave = suelta::Llave::nueva(&self.lugares.propia);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(ritmos.cada).await;
                if vigia.load(Ordering::Acquire) != vez || servidor.lock().await.is_none() {
                    return;
                }
                if contestando.load(Ordering::Acquire) > 0 {
                    continue;
                }
                let hace = abrir(&usado).map_or(Duration::MAX, |u| u.elapsed());
                let ya_sobra = if marca.load(Ordering::Acquire) {
                    hace >= ritmos.en_su_lugar || alguno_cargado(&gestores).await
                } else {
                    hace >= DORMIDO && alguno_en_marcha(&gestores).await
                };
                if !ya_sobra && !llave.as_ref().is_some_and(suelta::Llave::la_piden) {
                    continue;
                }
                // Si acaban de preguntarle, se queda.
                let mut servidor = servidor.lock().await;
                if contestando.load(Ordering::Acquire) == 0 {
                    marca.store(false, Ordering::Release);
                    *servidor = None;
                    if let Some(llave) = llave {
                        llave.quitar();
                    }
                    return;
                }
            }
        });
    }

    /// ¿Hay ya sitio para el modelo que antes no cabía? Aquí solo se mira. Pedírselo a un gestor para probar haría
    /// que los demás programas de la persona soltaran el suyo, así que se le pide cuando cabe de verdad y nadie
    /// tiene otro cargado. `a_ciegas`: ya toca probar aunque no se sepan las cifras.
    pub(crate) async fn cabe(&self, modelo: &str, falta: &Falta, a_ciegas: bool) -> bool {
        let (mac, ram) = (self.mac.clone(), self.equipo().ram_gib);
        let medir = move || (mac.reservada(), mac.memoria(ram));
        let Ok((reservada, memoria)) = tokio::task::spawn_blocking(medir).await else {
            return false;
        };
        match self.ajeno(modelo).await {
            Some((_, true)) => true,
            // Espera a que otra app suelte el suyo: es mirar si sigue ahí.
            Some((_, false)) if falta.ajeno.is_some() => {
                !falta.ajeno.is_some_and(|pid| self.mac.vive(pid)) && !self.otro_cargado().await
            }
            Some((_, false)) => {
                let hay_sitio = match (reservada, falta.necesita, falta.techo) {
                    (Some(hay), Some(necesita), Some(techo)) => hay + necesita <= techo,
                    _ => a_ciegas,
                };
                let sitio = hay_sitio || self.en_su_lugar(falta).await.is_some();
                sitio && !self.otro_cargado().await
            }
            None => {
                let mas_que_antes = match (falta.habia, memoria) {
                    (Some(habia), Some(m)) => m.disponible_gib >= habia + DE_MAS,
                    _ => true,
                };
                let vigente = self.vigente();
                mas_que_antes
                    && vigente.is_some_and(|v| {
                        let e = eleccion::estimar(self.equipo(), &v.ajuste);
                        arranque(memoria, &e) != Arranque::AhoraNo
                            && self.en_lo_que_queda(&v.ajuste, reservada).is_some()
                    })
            }
        }
    }

    async fn otro_cargado(&self) -> bool {
        alguno_cargado(&self.gestores).await
    }

    /// Contesta un gestor de la persona: el nuestro solo le quitaría sitio.
    pub(crate) async fn soltar_si_hay_gestor(&self, modelo: &str) {
        if self.ajeno(modelo).await.is_some() {
            self.soltar().await;
        }
    }

    /// Lo que se enseña en los ajustes. `None` si este Mac no puede con el modelo.
    pub async fn panorama(&self, modelo: &str) -> Option<Panorama> {
        let gestor = self.ajeno(modelo).await;
        let ajeno = gestor.is_some();
        let propio = self.servidor.try_lock().ok().and_then(|mut s| {
            let s = s.as_mut()?;
            s.vivo().then(|| s.ajuste())
        });
        let contesta = match (gestor, propio) {
            (Some((_, true)), _) => Contesta::Gestor,
            (_, Some(ajuste)) => Contesta::Propio {
                memoria: eleccion::estimar(self.equipo(), &ajuste).memoria,
                ajuste,
                en_su_lugar: self.sustituye.load(Ordering::Acquire),
            },
            _ => Contesta::Nadie,
        };
        let eleccion = self.lo_que_toca();
        let recuerdo = abrir(&self.recuerdo).clone();
        let vigente = match self.vigente() {
            Some(lista) => lista.ajuste,
            None => instalador::deseado(self.equipo(), eleccion).ok()?,
        };
        let en_disco: Vec<Calidad> = self.lugares.en_disco().iter().map(|(c, _)| *c).collect();
        let pedido = eleccion.contexto.unwrap_or(vigente.contexto);
        // En un Mac dudoso que ha salido bien, lo recomendado es el grande.
        let grande = recuerdo.grande.as_deref().and_then(Calidad::de);
        let fila = |mut opcion: Opcion| {
            let calidad = opcion.ajuste.calidad;
            if let Some(grande) = grande {
                opcion.recomendada = calidad == grande;
                if calidad != Calidad::PEQUENA {
                    opcion.nivel = opcion.recomendada.then_some(Nivel::Grande);
                }
            }
            let por_bajar = self.lugares.por_bajar(&self.lugares.faltan(opcion.ajuste));
            let sitio = || instalador::impedimento(&self.lugares, por_bajar);
            Fila {
                en_disco: en_disco.contains(&calidad),
                por_bajar,
                impide: opcion
                    .motivo
                    .map(|m| m.mensaje().to_owned())
                    .or_else(|| sitio().map(|i| i.mensaje())),
                borrable: self
                    .lugares
                    .borrable(calidad)
                    .filter(|_| calidad != vigente.calidad),
                medida: recuerdo.velocidades.get(&calidad.datos().sigla).copied(),
                opcion,
            }
        };
        Some(Panorama {
            filas: eleccion::calidades(self.equipo(), vigente.motor, pedido)
                .into_iter()
                .map(fila)
                .collect(),
            contextos: eleccion::contextos(self.equipo(), vigente.motor, vigente.calidad),
            automatico: !abrir(&self.eleccion).propia(),
            rebajado: recuerdo.rebajado.is_some(),
            vigente,
            ajeno,
            contesta,
        })
    }

    /// Descarga lo que falte y lo prueba. Cancelable: lo bajado se aprovecha la próxima vez.
    ///
    /// # Errors
    /// Si no se pudo traer otra calidad y se sigue con la que había; si no había ninguna, la
    /// situación ya lo cuenta.
    pub async fn instalar(&self, avisar: impl Fn(Noticia)) -> Result<(), String> {
        let _ocupado = Ocupado::nuevo(&self.ocupado);
        let ritmo = Mutex::new(Ritmo::default());
        let decir = |modelo| avisar(Noticia::Situacion(modelo));
        if let Some(noticia) = self.salir_de_dudas().await {
            avisar(noticia);
        }
        let mut era_el_pequeno = self.lo_que_toca().calidad == Some(Calidad::PEQUENA);
        // La que toca en lugar de otra que ya no está publicada.
        let mut en_su_lugar = None;
        let fin = loop {
            let toca = Eleccion {
                calidad: en_su_lugar.or(self.lo_que_toca().calidad),
                ..self.lo_que_toca()
            };
            let (eleccion, _) = que_instalar(&self.lugares, self.equipo(), toca);
            let (lugares, equipo) = (&self.lugares, self.equipo());
            let cual = instalador::deseado(equipo, eleccion)
                .ok()
                .map(|a| a.calidad);
            let contar = |avance| match avance {
                Avance::Bajando { hechos, total } => {
                    let descarga = abrir(&ritmo).anotar(Instant::now(), hechos, total);
                    if let Some(descarga) = descarga {
                        decir(Modelo::Bajando(Descarga { cual, ..descarga }));
                    }
                }
                Avance::Esperando { hechos, total } => decir(Modelo::Bajando(Descarga {
                    hechos,
                    total,
                    velocidad: 0.0,
                    cual,
                })),
                Avance::Comprobando => decir(Modelo::Comprobando),
            };
            let fin = instalador::instalar(lugares, equipo, eleccion, &self.red, contar).await;
            // Su autor lo ha quitado de todas partes: la siguiente que haya. Si la eligió la persona, se le dice y decide ella.
            if matches!(fin, Err(Fallo::Retirado(_))) && abrir(&self.eleccion).calidad.is_none() {
                let siguiente = cual.and_then(|c| mas_ligera(c, |otra| self.va_y_cabe(otra)));
                if siguiente.is_some() {
                    en_su_lugar = siguiente;
                    continue;
                }
            }
            if fin.is_err() {
                break fin.map(|_| Ok(()));
            }
            decir(Modelo::Comprobando);
            self.soltar_si_ya_no_toca().await;
            let estreno = self.estrenar(&avisar).await;
            // En la prueba se ha visto que el grande no va bien aquí: se trae el pequeño y se prueba igual.
            let toca_el_pequeno = self.lo_que_toca().calidad == Some(Calidad::PEQUENA);
            if toca_el_pequeno && !era_el_pequeno {
                era_el_pequeno = true;
                continue;
            }
            if estreno.is_ok() {
                self.quitar_el_que_no_vale();
                self.quitar_lo_empezado();
            }
            break Ok(estreno);
        };
        let motivo = match fin {
            Ok(estreno) => {
                decir(estreno.map_or_else(Modelo::Fallo, |()| Modelo::EnReposo));
                return Ok(());
            }
            Err(Fallo::Impedimento(i)) => Modelo::Impedido(i.mensaje()),
            // Con otro instalado se sigue con él, y basta con decir cuál no se ha podido traer.
            Err(Fallo::Retirado(_)) if self.vigente().is_none() => {
                Modelo::Fallo((*RETIRADO).to_owned())
            }
            Err(fallo) => Modelo::Fallo(fallo.mensaje()),
        };
        match motivo {
            Modelo::Impedido(que) | Modelo::Fallo(que) if self.vigente().is_some() => {
                decir(Modelo::EnReposo);
                Err(que)
            }
            otra => {
                decir(otra);
                Ok(())
            }
        }
    }

    /// Recién instalado, se carga y se le pide algo antes de darlo por bueno. Si no carga o no contesta bien, se baja un
    /// escalón con lo que ya hay en el disco. Se queda cargado: lo normal es usarlo enseguida.
    ///
    /// # Errors
    /// Si no lo consigue ni con lo mínimo, con lo que se le dice a la persona.
    async fn estrenar(&self, avisar: &impl Fn(Noticia)) -> Result<(), String> {
        self.no_pasa.store(false, Ordering::Release);
        // Que se está arrancando ya lo cuenta la instalación.
        let rebajas = |noticia| {
            if matches!(noticia, Noticia::Rebajado(_)) {
                avisar(noticia);
            }
        };
        let mut servidor = self.servidor.lock().await;
        let en_disco = self.que_puede_escribir(false);
        let mut primero = None;
        loop {
            let Some(lista) = self.vigente() else {
                return Ok(());
            };
            if servidor.as_mut().is_some_and(|s| s.vivo()) || self.cerrado.load(Ordering::Acquire) {
                return Ok(());
            }
            let e = eleccion::estimar(self.equipo(), &lista.ajuste);
            let memoria = self.mac.memoria(self.equipo().ram_gib);
            // En privado va con otro contexto, y con otro modelo cargado o sin sitio no se le quita a nadie.
            if en_disco == EnDisco::Nada
                || arranque(memoria, &e) != Arranque::Adelante
                || self.otro_cargado().await
            {
                self.recordar(|r| r.sin_probar = true);
                return Ok(());
            }
            let suyo = match self.arrancar(en_disco, &rebajas).await {
                Ok(suyo) => suyo,
                Err(ChatError::SinMemoria(_)) => {
                    self.recordar(|r| r.sin_probar = true);
                    return Ok(());
                }
                Err(motivo) => {
                    // Al reintentar se baja lo que se haya quitado por dañado.
                    self.danado.store(false, Ordering::Release);
                    return Err(motivo.message());
                }
            };
            let fin = self.mac.probar(suyo.base(), suyo.clave()).await;
            let ajuste = suyo.ajuste();
            let Err(motivo) = fin else {
                *servidor = Some(suyo);
                *abrir(&self.usado) = Some(Instant::now());
                drop(servidor);
                self.irse_si_estorba();
                self.recordar(|r| r.sin_probar = false);
                if let Some(antes) = primero {
                    avisar(Noticia::Rebajado(en_que_se_nota(&antes, &ajuste)));
                }
                // Si hay que traer el pequeño, lo hace quien está instalando.
                if let Some(noticia @ Noticia::Rebajado(_)) = self.apuntar_velocidad().await {
                    avisar(noticia);
                }
                return Ok(());
            };
            undaload_sistema::diario::anotar("asistente", format!("la prueba: {motivo}"));
            drop(suyo);
            let Some(menor) = self.escalon(&ajuste) else {
                if self.pasar_al_pequeno(&ajuste) {
                    return Ok(());
                }
                // Al reintentar se empieza otra vez por lo que le toca.
                self.recordar(|r| r.rebajado = None);
                self.no_pasa.store(true, Ordering::Release);
                return Err((*NO_PASA).to_owned());
            };
            self.quedarse_con(&menor);
            primero = primero.or(Some(ajuste));
        }
    }

    /// ¿Va esa calidad en este Mac, y hay disco para lo que le falte?
    fn va_y_cabe(&self, calidad: Calidad) -> bool {
        let pide = Eleccion {
            calidad: Some(calidad),
            ..*abrir(&self.eleccion)
        };
        instalador::deseado(self.equipo(), pide).is_ok_and(|a| {
            let faltan = self.lugares.por_bajar(&self.lugares.faltan(a));
            a.calidad == calidad && instalador::impedimento(&self.lugares, faltan).is_none()
        })
    }

    /// Si el grande no pasó la prueba y ya contesta el pequeño, borra lo que descargó de él la app: son más de 20 GB para nada.
    fn quitar_el_que_no_vale(&self) {
        let va = self.vigente().map(|v| v.ajuste.calidad);
        if !abrir(&self.recuerdo).pequeno || va != Some(Calidad::PEQUENA) {
            return;
        }
        self.quitar(|_| true);
    }

    /// Recién traído otro, el que estuviera cargado sobra: con él en marcha no se probaría el nuevo. Si está contestando, acaba.
    async fn soltar_si_ya_no_toca(&self) {
        let toca = self.vigente().map(|v| v.ajuste.calidad);
        let sobra = |s: &Box<dyn EnMarcha>| Some(s.ajuste().calidad) != toca;
        while self.servidor.lock().await.as_ref().is_some_and(sobra) {
            if self.en_el_nuestro.load(Ordering::Acquire) == 0 {
                self.soltar().await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// Apunta que aquí toca el pequeño. No, si ya es ese o si la persona ha elegido otra cosa.
    fn pasar_al_pequeno(&self, desde: &Ajuste) -> bool {
        if desde.calidad == Calidad::PEQUENA || abrir(&self.eleccion).calidad.is_some() {
            return false;
        }
        self.recordar(|r| {
            r.rebajado = None;
            r.pequeno = true;
        });
        true
    }

    /// Si contesta más despacio de lo que se lee, lo que se hace y se le dice a la persona. Con otra calidad más ligera en el
    /// disco se pasa a ella; otra del grande son muchos gigas, así que lo que se trae es el pequeño.
    async fn si_va_lento(&self, ajuste: &Ajuste, velocidad: f64) -> Option<Noticia> {
        if velocidad >= eleccion::minima(self.equipo(), ajuste) {
            return None;
        }
        let Some(ligera) = eleccion::mas_rapida(self.equipo(), ajuste) else {
            return Some(Noticia::Rebajado(t!(
                "En este Mac Undine contesta despacio. Si tienes un ordenador más capaz en casa, en Ajustes puedes \
                 usar el suyo"
            )));
        };
        if self.lugares.con_ajuste(ligera).is_none() {
            return Some(if self.pasar_al_pequeno(ajuste) {
                Noticia::TraerElPequeno
            } else {
                Noticia::Rebajado(t!(
                    "En este Mac Undine contesta despacio. Hay una calidad más ligera, que va más deprisa: ponla en Ajustes"
                ))
            });
        }
        self.quedarse_con(&ligera);
        let mut servidor = self.servidor.lock().await;
        if self.en_el_nuestro.load(Ordering::Acquire) == 0 {
            *servidor = None;
        }
        Some(Noticia::Rebajado(t!(
            "En este Mac Undine iba despacio. Sigue, con una calidad más ligera"
        )))
    }

    /// Pregunta al modelo con `pedir`, arrancándolo si hace falta. Si el motor se cierra a mitad, se
    /// vuelve a preguntar con un ajuste que ocupe menos.
    pub async fn atender<T, F: Future<Output = Result<T, ChatError>>>(
        &self,
        config: AssistantConfig,
        avisar: impl Fn(Noticia),
        pedir: impl Fn(AssistantConfig) -> F,
    ) -> Result<T, ChatError> {
        // Lo sirva quien lo sirva en este Mac, le hace más falta el sitio que al antivirus que espera otro archivo.
        undaload_engines::despierto::soltar();
        if config.motor_elegido {
            return self.al_elegido(config, pedir).await;
        }
        let _contestando = Contestando::nuevo(&self.contestando);
        let mut repetido = false;
        let mut apartado = None;
        loop {
            // Lo nuestro se quita antes de pedir que se cargue: un gestor lo cuenta como el modelo de otra app, y no pone dos.
            if apartado.is_none() && !self.cargado(&config.chat_model).await {
                apartado = self.mac.apartar().await;
            }
            let en_disco = self.que_puede_escribir(config.en_privado);
            let (config, en_el_nuestro) = self.preparar(config.clone(), en_disco, &avisar).await?;
            let propio = en_el_nuestro.is_some();
            let respuesta = if propio {
                self.enterandose(config, &pedir).await
            } else {
                self.por_turno(config, &avisar, &|c| self.enterandose(c, &pedir))
                    .await
            };
            drop(en_el_nuestro);
            *abrir(&self.usado) = Some(Instant::now());
            let motivo = match respuesta {
                Ok(bien) => {
                    if let Some(noticia) = self.apuntar_velocidad().await {
                        avisar(noticia);
                    }
                    return Ok(bien);
                }
                // Se ha negado por algo que era nuestro, o que ya no está: se repite sin esperar, una vez.
                Err(ChatError::SinMemoria(Falta {
                    ajeno: Some(pid), ..
                })) if !propio && !repetido && self.era_nuestro(pid).await => {
                    repetido = true;
                    if apartado.is_none() {
                        apartado = self.mac.apartar().await;
                    }
                    continue;
                }
                // Al gestor no le cabe entero: con menos memoria lo sirve la app.
                Err(ChatError::SinMemoria(falta))
                    if !propio && self.sustituir(&falta, en_disco, &avisar).await =>
                {
                    continue;
                }
                Err(motivo) => motivo,
            };
            let mut servidor = self.servidor.lock().await;
            if !propio || servidor.as_mut().is_some_and(|s| s.vivo()) {
                return Err(motivo);
            }
            // Si ya no está, lo quitó `vigilar`, que también bajó el escalón.
            let caido = servidor.take().map(|s| s.ajuste());
            drop(servidor);
            // Con ese hueco no ha podido ser: ni se insiste ni se recuerda, que lo suyo es que lo sirva el gestor.
            if self.sustituye.swap(false, Ordering::AcqRel) {
                return Err(motivo);
            }
            // Lo de privado va con menos contexto, y eso no se recuerda.
            if en_disco == EnDisco::Nada && caido.is_some_and(|a| a.motor == Motor::Splash) {
                return Err(motivo);
            }
            if let Some(antes) = caido {
                let Some(ahora) = self.escalon(&antes) else {
                    return Err(motivo);
                };
                self.quedarse_con(&ahora);
                avisar(Noticia::Rebajado(en_que_se_nota(&antes, &ahora)));
            }
        }
    }

    /// Pregunta al servidor que ha elegido la persona. Uno de Internet va por donde sale la app: con una VPN elegida, por
    /// ella y por ninguna otra, y si se cambia a mitad se corta.
    async fn al_elegido<T, F: Future<Output = Result<T, ChatError>>>(
        &self,
        config: AssistantConfig,
        pedir: impl Fn(AssistantConfig) -> F,
    ) -> Result<T, ChatError> {
        let falta = |que: &str| ChatError::NoCarga(que.to_owned());
        let base = config
            .direccion_elegida
            .clone()
            .ok_or_else(|| falta(t!("Elige la dirección del motor de Undine.")))?;
        let modelo = config
            .modelo_elegido
            .clone()
            .ok_or_else(|| falta(t!("Elige el modelo del servidor de Undine.")))?;
        let de_casa = crate::calidad::es_de_casa(&base);
        let config = AssistantConfig {
            chat_url: base,
            chat_model: modelo,
            chat_key: None,
            ..config
        };
        if de_casa {
            return self.enterandose(config, pedir).await;
        }
        if config.en_privado || self.en_privado.load(Ordering::Acquire) {
            use undaload_engines::por_tor::{Ahora, Cliente};
            let tor = self
                .por_tor
                .get()
                .ok_or_else(|| falta(t!("La búsqueda privada no está disponible")))?;
            if matches!(tor.ahora(), Ahora::No(_)) && !tor.espera(ESPERAR_A_TOR).await {
                return Err(falta(t!(
                    "Con la búsqueda privada se le habla por Tor, y Tor no está. Prueba dentro de un momento."
                )));
            }
            let suyo = self
                .cliente_por_tor
                .get_or_init(|| Cliente::nuevo(tor.clone()));
            let cliente = suyo
                .dar()
                .await
                .map_err(|e| ChatError::NoCarga(undaload_engines::fallos::en_frase(e)))?;
            let por = Some(Por(cliente));
            return self
                .enterandose(AssistantConfig { por, ..config }, pedir)
                .await;
        }
        // Antes de mirar cuál es: un cambio entre las dos cosas también cuenta.
        let mut cambio = self.salida.cambio();
        // Sin VPN va directo: así también vale un servidor de casa que se llame por su nombre.
        let por = match self.salida.interfaz() {
            Some(_) => Some(Por(self.salida.cifrado().map_err(|e| {
                ChatError::NoCarga(undaload_engines::fallos::en_frase(e.into()))
            })?)),
            None => None,
        };
        let config = AssistantConfig { por, ..config };
        cambio
            .mientras(self.enterandose(config, pedir))
            .await
            .unwrap_or_else(|| Err(falta(*CAMBIO_LA_RED)))
    }

    /// ¿Hay ya alguien con el modelo puesto? Entonces no hay que hacerle sitio.
    async fn cargado(&self, modelo: &str) -> bool {
        self.vivo().await || matches!(self.ajeno(modelo).await, Some((_, true)))
    }

    async fn era_nuestro(&self, pid: u32) -> bool {
        let mac = self.mac.clone();
        tokio::task::spawn_blocking(move || mac.es_nuestro(pid))
            .await
            .unwrap_or_default()
    }

    /// Con el registro de versiones de la app.
    pub(crate) fn con_estante(mut self, estante: undaload_engines::piezas::Estante) -> Self {
        self.lugares.estante = Some(estante);
        self
    }

    /// El servidor de significado, para apartarlo cuando haga falta sitio.
    pub(crate) fn con_significado(self, suyo: Significado) -> Self {
        self.mac.con_significado(suyo);
        self
    }

    /// Pregunta a un gestor que también atiende a otras apps. El sitio en su cola no se suelta: se espera el turno,
    /// se dice que está ocupado, y solo cuenta como tardar el rato en que no lo está.
    async fn por_turno<T, F: Future<Output = Result<T, ChatError>>>(
        &self,
        config: AssistantConfig,
        avisar: &impl Fn(Noticia),
        pedir: &impl Fn(AssistantConfig) -> F,
    ) -> Result<T, ChatError> {
        let Ritmos { cada, tope, .. } = self.ritmos;
        let gestor = al_gestor(config.chat_url.trim_end_matches("/v1"));
        let (limite, modelo) = (config.limite, config.chat_model.clone());
        let pedido = pedir(AssistantConfig {
            limite: tope * 2,
            ..config
        });
        tokio::pin!(pedido);
        let empezo = Instant::now();
        let (mut ocupado, mut libre) = (false, Duration::ZERO);
        let mut miro = empezo;
        loop {
            let mirar = async {
                tokio::time::sleep(cada).await;
                let estado = tokio::time::timeout(Duration::from_secs(2), gestor.state()).await;
                // La nuestra también está en vuelo.
                estado.is_ok_and(|e| {
                    e.is_ok_and(|e| e.en_vuelo > 1 && e.loaded_model() == Some(&modelo))
                })
            };
            let con_otros = tokio::select! {
                respuesta = &mut pedido => return respuesta,
                con_otros = mirar => con_otros,
            };
            if con_otros != ocupado {
                ocupado = con_otros;
                avisar(Noticia::Ocupado(ocupado));
            }
            if !ocupado {
                libre += miro.elapsed();
            }
            miro = Instant::now();
            if libre > limite {
                return Err(ChatError::Tarde);
            }
            if empezo.elapsed() > tope {
                return Err(if ocupado {
                    ChatError::Ocupado
                } else {
                    ChatError::Tarde
                });
            }
        }
    }

    /// Apunta lo rápido que ha ido. La primera vez, si va lento, da lo que hay que decir.
    async fn apuntar_velocidad(&self) -> Option<Noticia> {
        let (ajuste, velocidad) = self
            .servidor
            .lock()
            .await
            .as_ref()
            .and_then(|s| Some((s.ajuste(), s.velocidad()?)))?;
        // Con un vídeo delante va con menos memoria, y eso no dice cómo va aquí.
        if self
            .vigente()
            .is_some_and(|v| ajuste.recorte > v.ajuste.recorte)
        {
            return None;
        }
        let sigla = ajuste.calidad.datos().sigla.clone();
        let mut primera = false;
        self.recordar(|r| {
            primera = r.velocidades.insert(sigla, velocidad.round()).is_none() || r.sin_probar;
            r.sin_probar = false;
        });
        if !primera || self.sustituye.load(Ordering::Acquire) {
            return None;
        }
        self.si_va_lento(&ajuste, velocidad).await
    }

    /// Configuración del asistente apuntando a quien vaya a contestar, y si es el de la app.
    async fn preparar(
        &self,
        config: AssistantConfig,
        en_disco: EnDisco,
        avisar: &impl Fn(Noticia),
    ) -> Result<(AssistantConfig, Option<Contestando<'_>>), ChatError> {
        let gestor = self.ajeno(&config.chat_model).await;
        // El nuestro está en su lugar porque no le cabía. Si ha acabado cargándolo, se usa el suyo.
        let sustituye = self.sustituye.load(Ordering::Acquire);
        let gestor = match gestor {
            Some((_, false)) if sustituye && self.vivo().await => None,
            Some(suyo) => {
                self.soltar().await;
                Some(suyo)
            }
            None => None,
        };
        if let Some((base, _)) = gestor {
            let config = AssistantConfig {
                chat_url: format!("{base}/v1"),
                chat_key: None,
                ..config
            };
            return Ok((config, None));
        }
        let mut servidor = self.servidor.lock().await;
        if self.cerrado.load(Ordering::Acquire) {
            return Err(ChatError::NoCarga(
                t!("Undaload se está cerrando.").to_owned(),
            ));
        }
        // Lo que pueda escribir se decide al arrancarlo: al entrar en privado, y al salir, hace falta otro.
        let otro = servidor.as_mut().is_some_and(|s| {
            s.vivo() && s.ajuste().motor == Motor::Splash && s.en_disco() != en_disco
        });
        if otro {
            while self.en_el_nuestro.load(Ordering::Acquire) > 0 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            self.sustituye.store(false, Ordering::Release);
            *servidor = None;
        }
        if !servidor.as_mut().is_some_and(|s| s.vivo()) {
            let _ocupado = Ocupado::nuevo(&self.ocupado);
            *servidor = None;
            let nuevo = self.arrancar(en_disco, avisar).await;
            avisar(if nuevo.is_ok() {
                Noticia::Situacion(Modelo::Listo)
            } else if self.danado.swap(false, Ordering::AcqRel) {
                Noticia::Danado
            } else {
                Noticia::Situacion(Modelo::EnReposo)
            });
            *servidor = Some(nuevo?);
            self.irse_si_estorba();
        }
        *abrir(&self.usado) = Some(Instant::now());
        let activo = servidor
            .as_ref()
            .ok_or_else(|| ChatError::NoCarga(t!("Undine no arrancó.").to_owned()))?;
        let config = AssistantConfig {
            chat_url: format!("{}/v1", activo.base()),
            chat_key: Some(activo.clave().to_owned()),
            limite: activo.limite(),
            ..config
        };
        Ok((config, Some(Contestando::nuevo(&self.en_el_nuestro))))
    }

    /// Carga el modelo, bajando escalones mientras no quepa.
    async fn arrancar(
        &self,
        en_disco: EnDisco,
        avisar: &impl Fn(Noticia),
    ) -> Result<Box<dyn EnMarcha>, ChatError> {
        let sin_instalar = || ChatError::NoCarga(t!("Undine aún no está instalada.").to_owned());
        let lista = self.vigente().ok_or_else(sin_instalar)?;
        let mut entero = lista.ajuste;
        let callado = en_disco == EnDisco::Nada && entero.motor == Motor::Splash;
        if callado {
            // Sin disco, la conversación tiene que caber entera en la memoria.
            entero.contexto = entero.contexto.min(EN_PRIVADO);
        }
        let memoria = self.mac.memoria(self.equipo().ram_gib);
        let no_cabe = |a: &Ajuste, habia| {
            let e = eleccion::estimar(self.equipo(), a);
            ChatError::SinMemoria(Falta {
                necesita: Some(f64::from(e.memoria) / 1024.0),
                techo: None,
                habia,
                ajeno: None,
            })
        };
        // Lo que ocupen los demás se le quita, sin decirlo ni recordarlo: contesta igual, algo más despacio.
        entero = self
            .en_lo_que_queda(&entero, self.mac.reservada())
            .ok_or_else(|| no_cabe(&entero, None))?;
        let mut ajuste = entero;
        // Lo que se baja porque ahora hay otra app grande abierta no se recuerda.
        match arranque(memoria, &eleccion::estimar(self.equipo(), &ajuste)) {
            Arranque::Adelante => {}
            Arranque::Bajar => ajuste = self.escalon(&ajuste).unwrap_or(ajuste),
            Arranque::AhoraNo => return Err(no_cabe(&ajuste, None)),
        }
        let mut pasajero = ajuste;
        loop {
            let instalacion = self.lugares.con_ajuste(ajuste).ok_or_else(sin_instalar)?;
            avisar(Noticia::Situacion(Modelo::Arrancando));
            let propia = &self.lugares.propia;
            let (mac, equipo) = (&self.mac, self.equipo());
            let fin = mac.arrancar(&instalacion, equipo, propia, en_disco).await;
            match fin {
                Ok(servidor) => {
                    if ajuste != pasajero && !callado {
                        self.quedarse_con(&ajuste);
                    }
                    if ajuste != entero {
                        avisar(Noticia::Rebajado(en_que_se_nota(&entero, &ajuste)));
                    }
                    return Ok(servidor);
                }
                Err(Fallo::Motor(_)) if self.deshacer_estreno() => {
                    // Vuelve lo de antes, que puede ser otra calidad.
                    if let Some(lista) = self.vigente() {
                        (entero, ajuste, pasajero) = (lista.ajuste, lista.ajuste, lista.ajuste);
                    }
                }
                Err(fallo @ (Fallo::Motor(_) | Fallo::SinMemoria)) => match self.escalon(&ajuste) {
                    Some(menor) => ajuste = menor,
                    // Lo ha dicho el propio motor: ni con lo mínimo.
                    None if matches!(fallo, Fallo::SinMemoria) => {
                        return Err(no_cabe(&ajuste, memoria.map(|m| m.disponible_gib)));
                    }
                    // Ni con lo mínimo: no era la memoria, y no hay nada que recordar.
                    None => {
                        let danado = self.quitar_danado([entero, ajuste]).await;
                        return Err(ChatError::NoCarga(
                            danado.unwrap_or_else(|| fallo.mensaje()),
                        ));
                    }
                },
                Err(otro) => return Err(ChatError::NoCarga(otro.mensaje())),
            }
        }
    }

    /// El motor no arranca: si es porque el modelo está a medias o tocado, lo quita y pide que se baje otra
    /// vez. Dice qué ha pasado, o nada si está entero.
    async fn quitar_danado(&self, ajustes: [Ajuste; 2]) -> Option<String> {
        let mut danados = self.mac.danados(&self.lugares, ajustes[0]).await;
        if ajustes[1].calidad != ajustes[0].calidad {
            for otro in self.mac.danados(&self.lugares, ajustes[1]).await {
                if !danados.contains(&otro) {
                    danados.push(otro);
                }
            }
        }
        if danados.is_empty() {
            return None;
        }
        if let [ajeno, ..] = &self.lugares.quitar_danados(danados)[..] {
            return Some(tf!(
                "Mi modelo está dañado y no lo instalé yo, así que no lo toco. Borra «{}» y descargaré uno bueno.",
                ajeno.display()
            ));
        }
        self.danado.store(true, Ordering::Release);
        Some(
            t!("Mi modelo estaba dañado. Lo estoy descargando otra vez: vuelve a preguntarme cuando acabe.")
                .to_owned(),
        )
    }

    /// Mira si el Mac va justo mientras el modelo está cargado y, si es así, lo suelta. Se llama cada
    /// pocos segundos.
    pub async fn vigilar(&self) -> Option<Noticia> {
        let despierto = abrir(&self.usado).is_some_and(|u| u.elapsed() < DORMIDO);
        let cargado = self.servidor.try_lock().is_ok_and(|s| s.is_some());
        if !despierto || !cargado {
            self.apuros.store(0, Ordering::Relaxed);
            return None;
        }
        let (mac, ram) = (self.mac.clone(), self.equipo().ram_gib);
        let memoria = tokio::task::spawn_blocking(move || mac.memoria(ram))
            .await
            .ok()??;
        self.con_presion(memoria.presion).await
    }

    async fn con_presion(&self, presion: Presion) -> Option<Noticia> {
        let seguidas = match presion {
            Presion::Normal => {
                self.apuros.store(0, Ordering::Relaxed);
                return None;
            }
            Presion::Alta => self.apuros.fetch_add(1, Ordering::Relaxed) + 1,
            Presion::Critica => APUROS,
        };
        // A media respuesta solo se corta si macOS está a punto de cerrar procesos.
        let ocupado = self.contestando.load(Ordering::Acquire) > 0;
        if seguidas < APUROS || ocupado && presion != Presion::Critica {
            return None;
        }
        self.apuros.store(0, Ordering::Relaxed);
        let suyo = self.servidor.try_lock().ok()?.take()?;
        let (antes, callado) = (suyo.ajuste(), suyo.en_disco() == EnDisco::Nada);
        drop(suyo);
        // El que está en lugar del de un gestor ya va con menos de lo suyo: se suelta, y no se recuerda.
        // Tampoco el de privado, que lleva menos contexto.
        let sustituia = self.sustituye.swap(false, Ordering::AcqRel);
        if sustituia || callado && antes.motor == Motor::Splash {
            return Some(Noticia::Situacion(Modelo::EnReposo));
        }
        let ahora = self.escalon(&antes)?;
        self.quedarse_con(&ahora);
        Some(Noticia::Rebajado(en_que_se_nota(&antes, &ahora)))
    }
}

/// Cuenta una respuesta en curso, también si se cancela.
struct Contestando<'a>(&'a AtomicU32);

impl<'a> Contestando<'a> {
    fn nuevo(cuenta: &'a AtomicU32) -> Self {
        cuenta.fetch_add(1, Ordering::AcqRel);
        Self(cuenta)
    }
}

impl Drop for Contestando<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Por dónde se habla con un gestor. Son todos de este Mac.
fn al_gestor(base: &str) -> ManagerClient {
    ManagerClient::new().with_base(base)
}

/// Algún gestor tiene un modelo cargado.
async fn alguno_cargado(gestores: &[String]) -> bool {
    for base in gestores {
        let cliente = al_gestor(base);
        let estado = tokio::time::timeout(Duration::from_secs(2), cliente.state()).await;
        if estado.is_ok_and(|e| e.is_ok_and(|e| e.loaded_model().is_some())) {
            return true;
        }
    }
    false
}

/// Algún gestor contesta, tenga o no algo cargado.
async fn alguno_en_marcha(gestores: &[String]) -> bool {
    for base in gestores {
        let cliente = al_gestor(base);
        let estado = tokio::time::timeout(Duration::from_secs(2), cliente.state()).await;
        if estado.is_ok_and(|e| e.is_ok()) {
            return true;
        }
    }
    false
}

/// Gestor que conviene usar y si ya tiene cargado el modelo.
async fn gestor_entre<'a>(
    bases: impl IntoIterator<Item = &'a str>,
    modelo: &str,
) -> Option<(&'a str, bool)> {
    let mut primero = None;
    for base in bases {
        let cliente = al_gestor(base);
        let Ok(Ok(estado)) = tokio::time::timeout(Duration::from_secs(2), cliente.state()).await
        else {
            continue;
        };
        if estado.loaded_model() == Some(modelo) {
            return Some((base, true));
        }
        // Uno en marcha que no conoce nuestro modelo no sirve: mejor instalar el propio.
        let lo_tiene = tokio::time::timeout(Duration::from_secs(2), cliente.models())
            .await
            .is_ok_and(|r| r.is_ok_and(|m| m.iter().any(|m| m.id == modelo)));
        if lo_tiene {
            primero = primero.or(Some((base, false)));
        }
    }
    primero
}

/// Marca la tarea en curso y la desmarca también si se cancela.
struct Ocupado<'a>(&'a AtomicBool);

impl<'a> Ocupado<'a> {
    fn nuevo(marca: &'a AtomicBool) -> Self {
        marca.store(true, Ordering::Release);
        Self(marca)
    }
}

impl Drop for Ocupado<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Convierte miles de avisos por segundo en unos pocos, con la velocidad suavizada.
#[derive(Default)]
struct Ritmo {
    ultimo: Option<(Instant, u64)>,
    velocidad: f64,
}

impl Ritmo {
    fn anotar(&mut self, ahora: Instant, hechos: u64, total: u64) -> Option<Descarga> {
        if let Some((antes, llevaba)) = self.ultimo {
            let pasado = ahora.duration_since(antes);
            if pasado < RITMO_AVISOS && hechos < total {
                return None;
            }
            let instantanea =
                hechos.saturating_sub(llevaba) as f64 / pasado.as_secs_f64().max(0.001);
            self.velocidad = if self.velocidad == 0.0 {
                instantanea
            } else {
                0.9 * self.velocidad + 0.1 * instantanea
            };
        }
        self.ultimo = Some((ahora, hechos));
        Some(Descarga {
            hechos,
            total,
            velocidad: self.velocidad,
            cual: None,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn sin_sitio_para_la_recomendada_se_ofrece_la_mejor_que_quepa() {
        let (menor, mayor) = (Calidad::PEQUENA, Calidad::de("Q4_K_S").unwrap());
        assert_eq!(mas_ligera(mayor, |_| true), Calidad::de("Q3_K_XL"));
        let de_reserva = |c: Calidad| c.datos().reserva;
        assert_eq!(mas_ligera(mayor, de_reserva), Calidad::de("AD-IQ3_S"));
        // Si quitan el que se baja, el de SC117 antes que el de AtomicChat.
        let serie = Calidad::de("IQ3_XXS").unwrap();
        assert_eq!(mas_ligera(serie, de_reserva), Calidad::de("SC117-IQ3_XXS"));
        assert_eq!(mas_ligera(mayor, |c| c == menor), Some(menor));
        assert_eq!(mas_ligera(mayor, |_| false), None);
        assert_eq!(mas_ligera(menor, |_| true), None);
    }

    #[test]
    fn la_descarga_se_cuenta_pocas_veces_y_con_su_velocidad() {
        let inicio = Instant::now();
        let mut ritmo = Ritmo::default();
        assert!(ritmo.anotar(inicio, 0, 10_000).is_some());
        assert!(
            ritmo
                .anotar(inicio + Duration::from_millis(10), 100, 10_000)
                .is_none()
        );
        let d = ritmo
            .anotar(inicio + Duration::from_secs(1), 1_000, 10_000)
            .unwrap();
        assert_eq!(d.restante(), Some(9));
        assert!((d.fraccion() - 0.1).abs() < 1e-6);
    }

    /// Un gestor de mentira con ese modelo en su catálogo y ninguno cargado.
    async fn gestor_con(modelo: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", escucha.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut toma, _)) = escucha.accept().await {
                let mut leido = vec![0; 2048];
                let n = toma.read(&mut leido).await.unwrap_or(0);
                let cuerpo = if leido[..n].starts_with(b"GET /health") {
                    r#"{"status":"ok","modelo":null}"#.to_owned()
                } else {
                    format!(r#"{{"object":"list","data":[{{"id":"{modelo}"}}]}}"#)
                };
                let respuesta = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
                let _ = toma.write_all(respuesta.as_bytes()).await;
            }
        });
        base
    }

    #[tokio::test]
    async fn un_gestor_sin_nuestro_modelo_no_impide_instalar_el_propio() {
        let otro = gestor_con("otro-modelo").await;
        let bueno = gestor_con("nuestro").await;
        assert_eq!(gestor_entre([otro.as_str()], "nuestro").await, None);
        assert_eq!(
            gestor_entre([otro.as_str(), bueno.as_str()], "nuestro").await,
            Some((bueno.as_str(), false))
        );
    }

    #[tokio::test]
    async fn ya_cargado_no_pide_nada_cuando_no_hay_modelo_o_esta_ocupado() {
        use std::sync::atomic::AtomicUsize;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn servidor(cuerpo: &'static str) -> (String, Arc<AtomicUsize>) {
            let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", escucha.local_addr().unwrap());
            let posts = Arc::new(AtomicUsize::new(0));
            let cuenta = posts.clone();
            tokio::spawn(async move {
                while let Ok((mut toma, _)) = escucha.accept().await {
                    let mut leido = vec![0; 2048];
                    let n = toma.read(&mut leido).await.unwrap_or(0);
                    if leido[..n].starts_with(b"POST ") {
                        cuenta.fetch_add(1, Ordering::Relaxed);
                    }
                    let respuesta = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                         Connection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    );
                    let _ = toma.write_all(respuesta.as_bytes()).await;
                }
            });
            (base, posts)
        }

        let vacio = servidor(r#"{"status":"ok","modelo":null,"en_vuelo":0}"#).await;
        let otro = servidor(r#"{"status":"ok","modelo":"otro","en_vuelo":0}"#).await;
        let ocupado = servidor(r#"{"status":"ok","modelo":"nuestro","en_vuelo":1}"#).await;
        let listo = servidor(r#"{"status":"ok","modelo":"nuestro","en_vuelo":0}"#).await;

        let base = std::env::temp_dir().join(format!("undaload-ya-cargado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let hacer = |gestor: &str| ConGestor::nuevo(&base, gestor).propio;

        assert!(hacer(&vacio.0).ya_cargado("nuestro").await.is_none());
        assert!(hacer(&otro.0).ya_cargado("nuestro").await.is_none());
        assert!(hacer(&ocupado.0).ya_cargado("nuestro").await.is_none());
        let cfg = hacer(&listo.0)
            .ya_cargado("nuestro")
            .await
            .expect("debe devolver config");
        assert_eq!(cfg.chat_url, format!("{}/v1", listo.0));
        assert_eq!(cfg.chat_model, "nuestro");
        for posts in [vacio.1, otro.1, ocupado.1, listo.1] {
            assert_eq!(posts.load(Ordering::Relaxed), 0, "nunca debe mandar POST");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn una_instalacion_cancelada_no_deja_el_modelo_ocupado() {
        let marca = AtomicBool::new(false);
        let ocupado = Ocupado::nuevo(&marca);
        assert!(marca.load(Ordering::Acquire));
        drop(ocupado);
        assert!(!marca.load(Ordering::Acquire));
    }

    /// Un Mac de mentira: apunta con qué se arranca y hace lo que se le diga.
    struct Ficticio {
        arranques: Mutex<Vec<Ajuste>>,
        /// Cuántos arranques seguidos se cierran antes de cargar.
        fallan: AtomicU32,
        /// Falla porque el puerto es de otro programa, y no el motor.
        sin_puerto: AtomicBool,
        vivo: Arc<AtomicBool>,
        memoria: Mutex<Memoria>,
        reservada: Mutex<f64>,
        danados: Mutex<Vec<PathBuf>>,
        /// Veces que se ha apartado lo demás de la app.
        apartados: AtomicU32,
        /// Procesos de la app, y todos los que siguen en marcha.
        nuestros: Mutex<Vec<u32>>,
        vivos: Mutex<Vec<u32>>,
        /// Lo que podía escribir cada uno de los que se han arrancado.
        en_disco: Mutex<Vec<EnDisco>>,
        /// Cuántas pruebas seguidas no pasa el que se acaba de instalar.
        suspende: AtomicU32,
        /// Lo que apunta el motor, en tokens por segundo.
        velocidad: Arc<Mutex<f64>>,
        /// Lo que da al medir el disco y la memoria.
        ritmo: Mutex<Option<ritmo::Ritmo>>,
    }

    struct Fingido(Ajuste, Arc<AtomicBool>, EnDisco, Arc<Mutex<f64>>);

    impl EnMarcha for Fingido {
        fn vivo(&mut self) -> bool {
            self.1.load(Ordering::Acquire)
        }
        fn ajuste(&self) -> Ajuste {
            self.0
        }
        fn base(&self) -> &str {
            "http://127.0.0.1:1"
        }
        fn clave(&self) -> &str {
            "clave"
        }
        fn velocidad(&self) -> Option<f64> {
            Some(*abrir(&self.3))
        }
        fn limite(&self) -> Duration {
            Duration::from_secs(1)
        }
        fn en_disco(&self) -> EnDisco {
            self.2
        }
    }

    impl Mac for Ficticio {
        fn arrancar<'a>(
            &'a self,
            i: &'a Instalacion,
            _: &'a MachineFacts,
            _: &'a Path,
            en_disco: EnDisco,
        ) -> Arrancado<'a> {
            abrir(&self.arranques).push(i.ajuste);
            abrir(&self.en_disco).push(en_disco);
            let falla = self.fallan.load(Ordering::Acquire) > 0;
            if falla {
                self.fallan.fetch_sub(1, Ordering::AcqRel);
            } else {
                self.vivo.store(true, Ordering::Release);
            }
            let vivo = self.vivo.clone();
            let sin_puerto = self.sin_puerto.load(Ordering::Acquire);
            Box::pin(async move {
                if falla && sin_puerto {
                    return Err(Fallo::Puerto);
                }
                if falla {
                    return Err(Fallo::Motor("se cerró".to_owned()));
                }
                let va = self.velocidad.clone();
                Ok(Box::new(Fingido(i.ajuste, vivo, en_disco, va)) as Box<dyn EnMarcha>)
            })
        }
        fn probar<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            let quedan = self.suspende.load(Ordering::Acquire);
            self.suspende
                .store(quedan.saturating_sub(1), Ordering::Release);
            Box::pin(std::future::ready(if quedan > 0 {
                Err("contesta otra cosa".to_owned())
            } else {
                Ok(())
            }))
        }
        fn memoria(&self, _: f64) -> Option<Memoria> {
            Some(*abrir(&self.memoria))
        }
        fn reservada(&self) -> Option<f64> {
            Some(*abrir(&self.reservada))
        }
        fn apartar<'a>(&'a self) -> Pin<Box<dyn Future<Output = Option<Apartado>> + Send + 'a>> {
            self.apartados.fetch_add(1, Ordering::AcqRel);
            Box::pin(std::future::ready(None))
        }
        fn es_nuestro(&self, pid: u32) -> bool {
            !self.vive(pid) || abrir(&self.nuestros).contains(&pid)
        }
        fn vive(&self, pid: u32) -> bool {
            abrir(&self.vivos).contains(&pid)
        }
        fn ritmo(&self, _: &Path) -> std::io::Result<ritmo::Ritmo> {
            abrir(&self.ritmo).ok_or_else(|| std::io::ErrorKind::PermissionDenied.into())
        }
        fn danados<'a>(
            &'a self,
            _: &'a Lugares,
            _: Ajuste,
        ) -> Pin<Box<dyn Future<Output = Vec<PathBuf>> + Send + 'a>> {
            Box::pin(std::future::ready(abrir(&self.danados).clone()))
        }
    }

    const K: u32 = 1024;
    const HOLGADA: Memoria = Memoria {
        presion: Presion::Normal,
        disponible_gib: 18.0,
    };

    fn m5() -> MachineFacts {
        MachineFacts {
            ram_gib: 24.0,
            arm64: true,
            chip: Some("Apple M5 Pro".to_owned()),
            disk_free_gib: None,
            gpu_cores: Some(16),
            macos: None,
        }
    }

    /// Un Mac con todo instalado y esas calidades en el disco. La carpeta se borra al soltarla.
    struct Prueba {
        raiz: std::path::PathBuf,
        mac: Arc<Ficticio>,
        propio: Propio,
    }

    impl Drop for Prueba {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.raiz);
        }
    }

    impl Prueba {
        fn nueva(nombre: &str, calidades: &[&str]) -> Self {
            let raiz = std::env::temp_dir()
                .join(format!("undaload-propio-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&raiz);
            let crear = |ruta: std::path::PathBuf| {
                std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
                std::fs::write(ruta, b"x").unwrap();
            };
            crear(raiz.join("splash/python/bin/python3"));
            crear(raiz.join("splash/install/launcher.py"));
            let suya = br#"{"version": "1.9.2"}"#;
            std::fs::write(raiz.join("splash/release.json"), suya).unwrap();
            crear(raiz.join("modelos/Qwen4-35B-A3B-Dflash2/config.json"));
            crear(raiz.join("modelos/Qwen4-35B-A3B-Dflash2/model.safetensors"));
            for sigla in calidades {
                for t in &Calidad::de(sigla).unwrap().datos().trozos {
                    let carpeta = raiz
                        .join("modelos")
                        .join(&Calidad::de(sigla).unwrap().datos().carpeta);
                    crear(carpeta.join(&t.archivo));
                }
            }
            let mac = Arc::new(Ficticio {
                arranques: Mutex::default(),
                fallan: AtomicU32::new(0),
                sin_puerto: AtomicBool::new(false),
                vivo: Arc::default(),
                memoria: Mutex::new(HOLGADA),
                reservada: Mutex::new(4.7),
                danados: Mutex::default(),
                apartados: AtomicU32::default(),
                nuestros: Mutex::default(),
                vivos: Mutex::default(),
                en_disco: Mutex::default(),
                suspende: AtomicU32::new(0),
                velocidad: Arc::new(Mutex::new(88.4)),
                ritmo: Mutex::default(),
            });
            let propio = Self::abrir(&raiz, &mac);
            Self { raiz, mac, propio }
        }

        /// Con contexto elegido y sin contar los gestores que haya en marcha en este Mac.
        fn abrir(raiz: &Path, mac: &Arc<Ficticio>) -> Propio {
            let lugares = Lugares {
                modelos: vec![raiz.join("modelos")],
                hub: Vec::new(),
                splash: vec![raiz.join("splash")],
                estante: None,
                propia: raiz.join("propia"),
            };
            let eleccion = Eleccion {
                calidad: None,
                contexto: Some(128 * K),
            };
            let mut propio = Propio::en(
                mac.clone(),
                lugares,
                m5().into(),
                eleccion,
                Salida::default(),
            );
            propio.gestores.clear();
            propio
        }

        /// Como en un Mac con gestores, que es donde no se ha elegido nada.
        fn con_gestores(mut self, bases: &[&str]) -> Self {
            self.propio.elegir(Eleccion::default());
            self.propio.gestores = bases.iter().map(|b| (*b).to_owned()).collect();
            self.propio.ritmos = Ritmos {
                cada: Duration::from_millis(30),
                a_ciegas: Duration::from_millis(150),
                tope: Duration::from_millis(1500),
                en_su_lugar: Duration::from_millis(400),
            };
            self
        }

        async fn preguntar(&self, responde: &[bool]) -> (Result<u32, String>, Vec<&'static str>) {
            let vez = AtomicU32::new(0);
            let avisos = Mutex::new(Vec::new());
            let fin = self
                .propio
                .atender(
                    AssistantConfig::default(),
                    |n| {
                        if let Noticia::Rebajado(que) = n {
                            abrir(&avisos).push(que);
                        }
                    },
                    |config| {
                        assert_eq!(config.chat_key.as_deref(), Some("clave"));
                        let n = vez.fetch_add(1, Ordering::AcqRel);
                        let bien = responde[n as usize];
                        if !bien {
                            self.mac.vivo.store(false, Ordering::Release);
                        }
                        async move {
                            if bien {
                                Ok(n)
                            } else {
                                Err(ChatError::NoCarga("se cortó".to_owned()))
                            }
                        }
                    },
                )
                .await
                .map_err(|e| e.message());
            (fin, avisos.into_inner().unwrap())
        }

        fn arranques(&self) -> Vec<(u32, u32)> {
            abrir(&self.mac.arranques)
                .iter()
                .map(|a| (a.contexto / K, a.recorte))
                .collect()
        }
    }

    /// En privado no se le pregunta a un motor que pueda escribir en el disco, tampoco si ya estaba cargado.
    #[tokio::test]
    async fn en_privado_contesta_un_motor_que_no_escribe() {
        let p = Prueba::nueva("privado", &["Q4_K_S"]);
        let preguntar = async |en_privado| {
            let config = AssistantConfig {
                en_privado,
                ..AssistantConfig::default()
            };
            let fin = p.propio.atender(config, |_| {}, async |_| Ok(())).await;
            fin.map_err(|e| e.message()).expect("contesta");
        };
        let con = || {
            let suyos = std::mem::take(&mut *abrir(&p.mac.en_disco));
            let contextos = std::mem::take(&mut *abrir(&p.mac.arranques));
            let contextos = contextos.iter().map(|a| a.contexto / K);
            suyos.into_iter().zip(contextos).collect::<Vec<_>>()
        };
        preguntar(false).await;
        preguntar(false).await;
        assert_eq!(con(), [(EnDisco::DePaso, 128)]);
        // Una conversación que empezó en privado sigue siéndolo.
        preguntar(true).await;
        preguntar(true).await;
        assert_eq!(con(), [(EnDisco::Nada, 64)]);
        preguntar(false).await;
        assert_eq!(con(), [(EnDisco::DePaso, 128)], "se ha quedado con menos");

        // Con la búsqueda privada puesta no hace falta que lo diga quien pregunta.
        p.propio.poner_en_privado(true);
        assert!(p.propio.ya_cargado("nuestro").await.is_none());
        preguntar(false).await;
        assert_eq!(con(), [(EnDisco::Nada, 64)]);
        assert!(p.propio.ya_cargado("nuestro").await.is_some());
        assert!(abrir(&p.propio.recuerdo).rebajado.is_none());
    }

    /// Con el asistente a mano, el otro motor se pone al cambiar de modo, diciéndolo, y la pregunta ya lo encuentra puesto.
    #[tokio::test]
    async fn al_cambiar_de_modo_se_recarga_sin_esperar_a_la_pregunta() {
        let p = Prueba::nueva("cambia-de-modo", &["Q4_K_S"]);
        let dicho = Mutex::new(Vec::new());
        let cambiar = async |puesto| {
            p.propio.poner_en_privado(puesto);
            let avisar = |n| abrir(&dicho).push(n);
            let config = AssistantConfig::default();
            p.propio.al_cambiar_de_modo(config, avisar).await;
            std::mem::take(&mut *abrir(&dicho))
        };
        let con = || std::mem::take(&mut *abrir(&p.mac.en_disco));
        assert_eq!(cambiar(true).await, [], "no había nada que recargar");
        assert_eq!(cambiar(false).await, []);
        assert!(p.preguntar(&[true]).await.0.is_ok());
        assert_eq!(con(), [EnDisco::DePaso]);

        let cargando = [
            Noticia::Situacion(Modelo::Arrancando),
            Noticia::Situacion(Modelo::Listo),
        ];
        assert_eq!(cambiar(true).await, cargando);
        assert_eq!(con(), [EnDisco::Nada]);
        assert!(p.preguntar(&[true]).await.0.is_ok());
        assert_eq!(con(), [], "la pregunta lo ha vuelto a cargar");
        assert_eq!(cambiar(false).await, cargando);
        assert_eq!(con(), [EnDisco::DePaso]);

        // Con el motor dormido no se carga nada: se quita, y ya se pondrá si se pregunta.
        *abrir(&p.propio.usado) = None;
        assert_eq!(cambiar(true).await, []);
        assert_eq!(con(), []);
        assert!(!p.propio.vivo().await);
    }

    /// Al entrar en privado no se corta lo que se estuviera contestando.
    #[tokio::test]
    async fn al_entrar_en_privado_acaba_lo_que_estaba_a_medias() {
        let p = Prueba::nueva("privado-a-medias", &["Q4_K_S"]);
        let (dentro, fin) = (tokio::sync::Notify::new(), AtomicBool::new(false));
        let largo = p.propio.atender(
            AssistantConfig::default(),
            |_| {},
            async |_| {
                dentro.notify_one();
                tokio::time::sleep(Duration::from_millis(400)).await;
                fin.store(true, Ordering::Release);
                Ok(())
            },
        );
        let privado = async {
            dentro.notified().await;
            p.propio.poner_en_privado(true);
            let pide = async |_| Ok(fin.load(Ordering::Acquire));
            p.propio
                .atender(AssistantConfig::default(), |_| {}, pide)
                .await
        };
        let (uno, otro) = tokio::join!(largo, privado);
        assert!(uno.is_ok());
        assert!(otro.is_ok_and(|acabado| acabado), "se ha cortado");
        assert_eq!(*abrir(&p.mac.en_disco), [EnDisco::DePaso, EnDisco::Nada]);
    }

    #[tokio::test]
    async fn al_abrir_se_recoge_el_disco_y_con_el_motor_puesto_no_se_toca() {
        let p = Prueba::nueva("recoge", &["Q4_K_S"]);
        p.propio.recoger().await;
        assert!(p.preguntar(&[true]).await.0.is_ok());
        // Con el motor puesto, su disco es suyo.
        p.propio.recoger().await;
        assert!(p.propio.vivo().await);
    }

    #[tokio::test]
    async fn el_motor_elegido_usa_su_base_sin_arrancar_el_de_undaload() {
        let prueba = Prueba::nueva("motor-elegido", &["Q4_K_S"]);
        ya_dijo_cuanto_le_cabe(&prueba, "http://127.0.0.1:1234/v1", "modelo-local");
        let config = AssistantConfig {
            motor_elegido: true,
            direccion_elegida: Some("http://127.0.0.1:1234/v1".to_owned()),
            modelo_elegido: Some("modelo-local".to_owned()),
            ..AssistantConfig::default()
        };
        let recibida = prueba
            .propio
            .atender(
                config,
                |_| {},
                |config| async move {
                    assert_eq!(config.chat_url, "http://127.0.0.1:1234/v1");
                    assert_eq!(config.chat_model, "modelo-local");
                    Ok::<_, ChatError>(())
                },
            )
            .await;
        assert!(recibida.is_ok());
        assert!(abrir(&prueba.mac.arranques).is_empty());
    }

    /// Con una VPN elegida, lo que se escribe a un motor de Internet va por ella. A uno de casa se llega sin ella.
    #[tokio::test]
    async fn con_una_vpn_elegida_un_motor_de_internet_va_por_ella() {
        let prueba = Prueba::nueva("motor-vpn", &["Q4_K_S"]);
        let va_atado = async |direccion: &str| {
            let contesta = |config: AssistantConfig| async move { Ok(config.por.is_some()) };
            let config = elegido(direccion);
            ya_dijo_cuanto_le_cabe(&prueba, direccion, "modelo");
            let fin = prueba.propio.atender(config, |_| {}, contesta).await;
            fin.map_err(|e| e.message())
        };
        let fuera = "https://modelos.example/v1";
        assert_eq!(va_atado(fuera).await, Ok(false));
        prueba.propio.salida.elegir(Some("utun4".to_owned()));
        assert_eq!(va_atado(fuera).await, Ok(true));
        for de_casa in ["http://127.0.0.1:1234/v1", "http://192.168.1.8:1234/v1"] {
            assert_eq!(va_atado(de_casa).await, Ok(false), "{de_casa}");
        }
    }

    /// Elegir otra red corta lo que estuviera hablando con Internet por la de antes, y no lo de casa.
    #[tokio::test]
    async fn al_elegir_una_vpn_se_corta_lo_que_iba_a_internet() {
        for (direccion, se_corta) in [
            ("https://modelos.example/v1", true),
            ("http://192.168.1.8:1234/v1", false),
        ] {
            let prueba = Prueba::nueva(&format!("motor-corta-{se_corta}"), &["Q4_K_S"]);
            ya_dijo_cuanto_le_cabe(&prueba, direccion, "modelo");
            let salida = prueba.propio.salida.clone();
            let contesta = |_| {
                let salida = salida.clone();
                async move {
                    salida.elegir(Some("utun4".to_owned()));
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    Ok(())
                }
            };
            let fin = prueba
                .propio
                .atender(elegido(direccion), |_| {}, contesta)
                .await;
            let esperado = if se_corta {
                Err((*CAMBIO_LA_RED).to_owned())
            } else {
                Ok(())
            };
            assert_eq!(fin.map_err(|e| e.message()), esperado, "{direccion}");
        }
    }

    /// Su contexto ya se sabe: al contestar no se le pregunta, y la prueba no llama a nadie de verdad.
    fn ya_dijo_cuanto_le_cabe(p: &Prueba, direccion: &str, modelo: &str) {
        *abrir(&p.propio.contexto) = Some(Sabido {
            url: direccion.to_owned(),
            modelo: modelo.to_owned(),
            cabe: None,
            lo_leido: false,
            cuando: Instant::now(),
        });
    }

    fn elegido(direccion: &str) -> AssistantConfig {
        AssistantConfig {
            motor_elegido: true,
            direccion_elegida: Some(direccion.to_owned()),
            modelo_elegido: Some("modelo".to_owned()),
            ..AssistantConfig::default()
        }
    }

    #[test]
    fn los_motores_se_buscan_en_puertos_locales_conocidos() {
        assert!(MOTORES_CONOCIDOS.iter().all(|(_, p)| *p > 0));
        assert_eq!(MOTORES_CONOCIDOS[0], ("LM Studio", 1234));
        assert_eq!(MOTORES_CONOCIDOS[1], ("Ollama", 11434));
        assert_eq!(MOTORES_CONOCIDOS[2], ("llama.cpp", 8080));
        // Los del gestor de la persona, que da un puerto a cada programa.
        assert_eq!(MOTORES_CONOCIDOS[7].1, 8800);
        assert!(DEL_GESTOR.contains(&8810) && DEL_GESTOR.contains(&8820));
    }

    #[tokio::test]
    async fn si_el_motor_muere_se_vuelve_a_preguntar_con_menos_y_se_recuerda() {
        let p = Prueba::nueva("muere", &["IQ3_XXS"]);
        let (fin, avisos) = p.preguntar(&[false, true]).await;
        assert_eq!(fin, Ok(1), "la persona no tiene que repetirlo");
        assert_eq!(p.arranques(), [(128, 0), (128, 2048)]);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        // Al reabrir la app se empieza por lo que funcionó.
        let otra = Prueba::abrir(&p.raiz, &p.mac);
        assert_eq!(otra.vigente().unwrap().ajuste.recorte, 2048);
        let medidas = abrir(&otra.recuerdo).velocidades.clone();
        assert_eq!(medidas.get("IQ3_XXS"), Some(&88.0));
        // Si la persona elige otra vez, se prueba entero.
        let elegido = *abrir(&otra.eleccion);
        otra.elegir(elegido);
        assert_eq!(otra.vigente().unwrap().ajuste.recorte, 0);
    }

    #[tokio::test]
    async fn si_no_carga_porque_esta_danado_se_quita_y_se_pide_otra_vez() {
        let p = Prueba::nueva("danado", &["IQ3_XXS"]);
        let trozo = &Calidad::de("IQ3_XXS").unwrap().datos().trozos[1].archivo;
        let carpeta = &Calidad::de("IQ3_XXS").unwrap().datos().carpeta;
        let suyo = p.raiz.join("modelos").join(carpeta).join(trozo);
        abrir(&p.mac.danados).push(suyo.clone());
        p.mac.fallan.store(99, Ordering::Release);
        let noticias = Mutex::new(Vec::new());
        let fin = p
            .propio
            .atender(
                AssistantConfig::default(),
                |n| abrir(&noticias).push(n),
                |_| async { Ok(0) },
            )
            .await;
        let dicho = fin.unwrap_err().message();
        assert!(
            dicho.contains("dañado") && dicho.contains("descargando otra vez"),
            "{dicho}"
        );
        assert!(!suyo.exists() && p.propio.vigente().is_none());
        let noticias = noticias.into_inner().unwrap();
        assert!(
            matches!(noticias.last(), Some(Noticia::Danado)),
            "si no, diría que está listo"
        );

        // Lo que no bajó la app no se toca, y se dice dónde está.
        let p = Prueba::nueva("danado-ajeno", &["IQ3_XXS"]);
        let ajeno = p.raiz.join("de-otro.gguf");
        std::fs::write(&ajeno, b"x").unwrap();
        abrir(&p.mac.danados).push(ajeno.clone());
        p.mac.fallan.store(99, Ordering::Release);
        let (fin, _) = p.preguntar(&[]).await;
        assert!(fin.unwrap_err().contains("de-otro.gguf") && ajeno.exists());
        assert!(p.propio.vigente().is_some());
    }

    /// Quedarse sin puerto no dice nada del modelo: ni se baja a uno menor, ni se da por dañado, ni se recuerda.
    #[tokio::test]
    async fn que_otro_tenga_el_puerto_no_cambia_de_modelo() {
        let p = Prueba::nueva("puerto", &["IQ2_S", "IQ3_XXS"]);
        p.mac.sin_puerto.store(true, Ordering::Release);
        p.mac.fallan.store(1, Ordering::Release);
        let (fin, _) = p.preguntar(&[]).await;
        assert!(fin.unwrap_err().contains("otro programa"));
        assert_eq!(p.arranques(), [(128, 0)]);
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        assert_eq!(p.arranques(), [(128, 0), (128, 0)], "la siguiente, entero");
        assert!(abrir(&p.propio.recuerdo).rebajado.is_none());
    }

    #[tokio::test]
    async fn si_no_carga_baja_escalones_y_si_no_era_la_memoria_lo_olvida() {
        let p = Prueba::nueva("carga", &["IQ2_S", "IQ3_XXS"]);
        p.mac.fallan.store(3, Ordering::Release);
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        assert_eq!(
            p.arranques(),
            [(128, 0), (128, 2048), (128, 2048), (32, 2048)]
        );
        let ultimo = *abrir(&p.mac.arranques).last().unwrap();
        assert_eq!(ultimo.calidad, Calidad::de("IQ2_S").unwrap());

        let p = Prueba::nueva("roto", &["IQ3_XXS"]);
        p.mac.fallan.store(u32::MAX, Ordering::Release);
        let (fin, avisos) = p.preguntar(&[]).await;
        assert!(fin.is_err() && avisos.is_empty());
        assert_eq!(p.arranques().last(), Some(&(16, 2048)));
        assert_eq!(p.propio.vigente().unwrap().ajuste.contexto, 128 * K);
    }

    #[tokio::test]
    async fn sin_memoria_libre_no_se_carga_nada() {
        let p = Prueba::nueva("lleno", &["IQ3_XXS"]);
        for (presion, disponible_gib) in [(Presion::Normal, 5.0), (Presion::Critica, 18.0)] {
            *abrir(&p.mac.memoria) = Memoria {
                presion,
                disponible_gib,
            };
            let dicho = p.preguntar(&[]).await.0.unwrap_err();
            assert!(
                dicho.contains("no quepo") && dicho.contains("14 GB"),
                "{dicho}"
            );
        }
        assert!(p.arranques().is_empty());
        // Con el Mac algo apurado, un escalón menos solo por esta vez.
        *abrir(&p.mac.memoria) = Memoria {
            presion: Presion::Alta,
            ..HOLGADA
        };
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        assert_eq!(p.arranques(), [(128, 2048)]);
        assert_eq!(p.propio.vigente().unwrap().ajuste.contexto, 128 * K);
    }

    /// Con una película puesta hay más memoria reservada: carga con lo que queda, sin decirlo ni recordarlo. Si no hay sitio, se dice.
    #[tokio::test]
    async fn con_un_video_delante_carga_con_lo_que_queda() {
        let p = Prueba::nueva("video", &["IQ3_XXS"]);
        let entero = p.propio.vigente().unwrap().ajuste;
        for (reservada, justo) in [(5.7, false), (8.0, true)] {
            p.propio.soltar().await;
            abrir(&p.mac.arranques).clear();
            *abrir(&p.mac.reservada) = reservada;
            assert_eq!(p.preguntar(&[true]).await, (Ok(0), Vec::new()));
            let va = abrir(&p.mac.arranques)[0];
            assert_eq!((va.calidad, va.contexto), (entero.calidad, entero.contexto));
            assert_eq!(va.recorte > 0, justo, "{reservada}");
            let ocupa = f64::from(eleccion::estimar(&m5(), &va).memoria) / 1024.0;
            assert!(reservada + ocupa + APARTE <= 21.0, "{reservada}: {ocupa}");
            assert_eq!(p.propio.vigente().unwrap().ajuste, entero);
        }
        p.propio.soltar().await;
        abrir(&p.mac.arranques).clear();
        *abrir(&p.mac.reservada) = 11.5;
        let dicho = p.preguntar(&[]).await.0.unwrap_err();
        assert!(dicho.contains("no quepo"), "{dicho}");
        assert!(p.arranques().is_empty(), "no se carga lo que no cabe");
        let falta = Falta::default();
        assert!(!p.propio.cabe("m", &falta, false).await);
        *abrir(&p.mac.reservada) = 5.7;
        assert!(
            p.propio.cabe("m", &falta, false).await,
            "ya no está el vídeo"
        );
    }

    /// Otro programa necesita la memoria: se la deja, pero no a media respuesta, y con la siguiente pregunta vuelve.
    #[tokio::test]
    async fn si_otro_programa_lo_pide_el_nuestro_se_va() {
        use suelta::tests::{llave, pedir};
        let p = Prueba::nueva("piden", &["IQ3_XXS"]).con_gestores(&[]);
        let suya = p.raiz.join("propia");
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        pedir(&suya, "otra cosa", 0o600);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(p.propio.vivo().await, "sin la llave, no");
        let contesta = Contestando::nuevo(&p.propio.contestando);
        pedir(&suya, &llave(&suya), 0o600);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(p.propio.vivo().await, "está contestando");
        drop(contesta);
        let limite = Instant::now() + Duration::from_secs(10);
        while p.propio.vivo().await {
            assert!(Instant::now() < limite, "no se suelta");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!suya.join("suelta").exists());
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        assert_eq!(p.arranques().len(), 2);
    }

    #[tokio::test]
    async fn si_sube_la_presion_suelta_el_modelo_y_lo_dice() {
        let p = Prueba::nueva("presion", &["IQ3_XXS"]);
        assert_eq!(
            p.propio.vigilar().await,
            None,
            "sin cargar no hay nada que soltar"
        );
        p.preguntar(&[true]).await.0.unwrap();
        let pone = |presion| {
            *abrir(&p.mac.memoria) = Memoria { presion, ..HOLGADA };
        };
        // Un pico no cuenta.
        pone(Presion::Alta);
        assert_eq!(p.propio.vigilar().await, None);
        pone(Presion::Normal);
        assert_eq!(p.propio.vigilar().await, None);
        pone(Presion::Alta);
        assert_eq!(p.propio.vigilar().await, None);
        assert_eq!(p.propio.vigilar().await, None);
        assert!(matches!(
            p.propio.vigilar().await,
            Some(Noticia::Rebajado(_))
        ));
        assert!(p.propio.servidor.lock().await.is_none());
        // Crítica: al momento.
        pone(Presion::Normal);
        p.preguntar(&[true]).await.0.unwrap();
        pone(Presion::Critica);
        assert!(matches!(
            p.propio.vigilar().await,
            Some(Noticia::Rebajado(_))
        ));
        assert_eq!(p.arranques(), [(128, 0), (128, 2048)]);
        assert_eq!(p.propio.vigente().unwrap().ajuste.contexto, 32 * K);
    }

    #[tokio::test]
    async fn al_cerrar_la_app_no_se_vuelve_a_arrancar() {
        let p = Prueba::nueva("cerrar", &["IQ3_XXS"]);
        p.preguntar(&[true]).await.0.unwrap();
        p.propio.cerrar().await;
        assert!(p.preguntar(&[]).await.0.is_err());
        assert_eq!(p.arranques().len(), 1);
    }

    #[tokio::test]
    async fn si_no_se_puede_traer_otra_calidad_se_sigue_con_la_que_habia() {
        let p = Prueba::nueva("sin-sitio", &["IQ3_XXS"]);
        let mut propio = Prueba::abrir(&p.raiz, &p.mac);
        // El disco de los modelos nuevos no está; el de siempre, sí.
        propio
            .lugares
            .modelos
            .insert(0, "/Volumes/DiscoQueNoExiste/modelos".into());
        propio.elegir(Eleccion {
            calidad: Calidad::de("Q4_K_S"),
            contexto: None,
        });
        let visto = Mutex::new(Vec::new());
        let fin = propio.instalar(|m| abrir(&visto).push(m)).await;
        assert!(fin.is_err_and(|e| e.contains("no está conectado")));
        assert_eq!(
            *abrir(&visto),
            [Noticia::Situacion(Modelo::EnReposo)],
            "sin instalar nada no hay nada que probar"
        );
        assert!(p.arranques().is_empty());
    }

    /// Lo que ve la persona mientras se instala y al acabar.
    async fn instala(p: &Prueba) -> Vec<Noticia> {
        let visto = Mutex::new(Vec::new());
        let fin = p.propio.instalar(|n| abrir(&visto).push(n)).await;
        assert_eq!(fin, Ok(()));
        visto.into_inner().unwrap()
    }

    #[tokio::test]
    async fn recien_instalado_se_prueba_y_se_queda_cargado() {
        let p = Prueba::nueva("estreno", &["IQ3_XXS"]).con_gestores(&[]);
        let visto = instala(&p).await;
        assert_eq!(visto.last(), Some(&Noticia::Situacion(Modelo::EnReposo)));
        assert!(visto.contains(&Noticia::Situacion(Modelo::Comprobando)));
        assert!(!visto.contains(&Noticia::Situacion(Modelo::Arrancando)));
        assert_eq!(p.arranques().len(), 1);
        assert_eq!(p.preguntar(&[true]).await, (Ok(0), Vec::new()));
        assert_eq!(p.arranques().len(), 1, "la primera pregunta no espera");
    }

    #[tokio::test]
    async fn si_no_pasa_la_prueba_baja_y_si_no_hay_mas_lo_dice() {
        let p = Prueba::nueva("suspende", &["IQ3_XXS"]).con_gestores(&[]);
        p.mac.suspende.store(1, Ordering::Release);
        let visto = instala(&p).await;
        assert_eq!(visto.last(), Some(&Noticia::Situacion(Modelo::EnReposo)));
        assert_eq!(p.arranques(), [(256, 0), (256, 2048)]);
        assert_eq!(p.propio.vigente().unwrap().ajuste.contexto, 256 * K);
        let dicho = |n: &Noticia| matches!(n, Noticia::Rebajado(_));
        assert_eq!(visto.iter().filter(|n| dicho(n)).count(), 1, "y se dice");

        let p = Prueba::nueva("suspende-todo", &["IQ3_XXS"]).con_gestores(&[]);
        p.mac.suspende.store(99, Ordering::Release);
        let no = Modelo::Fallo((*NO_PASA).to_owned());
        assert_eq!(
            instala(&p).await.last(),
            Some(&Noticia::Situacion(no.clone()))
        );
        assert_eq!(p.arranques().last(), Some(&(16, 2048)));
        assert!(
            p.propio.servidor.lock().await.is_none(),
            "no se queda cargado"
        );
        assert_eq!(p.propio.situacion("nuestro").await, Some(no));
        // Al reintentar empieza por lo que le toca, y si pasa se olvida.
        p.mac.suspende.store(0, Ordering::Release);
        instala(&p).await;
        assert_eq!(p.arranques().last(), Some(&(256, 0)));
        assert_eq!(p.propio.situacion("nuestro").await, Some(Modelo::Listo));
    }

    #[tokio::test]
    async fn sin_sitio_para_probarlo_se_mira_con_la_primera_respuesta() {
        let p = Prueba::nueva("sin-probar", &["IQ3_XXS"]).con_gestores(&[]);
        *abrir(&p.mac.velocidad) = 6.0;
        *abrir(&p.mac.memoria) = Memoria {
            disponible_gib: 4.0,
            ..HOLGADA
        };
        let visto = instala(&p).await;
        assert_eq!(visto.last(), Some(&Noticia::Situacion(Modelo::EnReposo)));
        assert!(p.arranques().is_empty(), "no se ahoga el Mac por probar");
        *abrir(&p.mac.memoria) = HOLGADA;
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        // Lo decidió la app y va despacio: toca el pequeño, y se cambia sola cuando lo tenga. Hasta entonces contesta este.
        assert_eq!(p.propio.lo_que_toca().calidad, Some(Calidad::PEQUENA));
        assert!(!abrir(&p.propio.recuerdo).sin_probar, "se mira una vez");
        assert_eq!(p.preguntar(&[true]).await, (Ok(0), Vec::new()));
    }

    /// En un Mac que en las cuentas podía con el grande y en la prueba va despacio: se trae el pequeño, sin preguntar.
    #[tokio::test]
    async fn si_el_grande_va_lento_y_lo_decidio_la_app_toca_el_pequeno() {
        let p = Prueba::nueva("al-pequeno", &["IQ3_XXS"]).con_gestores(&[]);
        p.propio.elegir(Eleccion::default());
        *abrir(&p.mac.velocidad) = 3.0;
        let ajuste = p.propio.vigente().unwrap().ajuste;
        let dice = p.propio.si_va_lento(&ajuste, 3.0).await;
        assert_eq!(dice, Some(Noticia::TraerElPequeno));
        assert_eq!(p.propio.lo_que_toca().calidad, Some(Calidad::PEQUENA));
        // Hasta que llegue sigue contestando el que hay.
        assert_eq!(p.propio.vigente().unwrap().ajuste.calidad, ajuste.calidad);
        assert!(matches!(
            p.propio.panorama("nuestro").await,
            Some(Panorama {
                automatico: true,
                ..
            })
        ));
        // Al elegir ella, se olvida.
        p.propio.elegir(Eleccion::default());
        assert_eq!(p.propio.lo_que_toca(), Eleccion::default());
    }

    /// En un M1 Pro de 16 GB se mide antes de descargar: si va a ir bien, el grande; si no, o si no se puede medir, el pequeño y se dice.
    #[tokio::test]
    async fn en_un_mac_dudoso_se_mide_antes_de_descargar() {
        let rapido = ritmo::Ritmo {
            disco: 6_000.0,
            memoria: 60_000.0,
        };
        let lento = ritmo::Ritmo {
            disco: 300.0,
            memoria: 6_000.0,
        };
        for (que, ritmo, bien) in [
            ("rapido", Some(rapido), true),
            ("lento", Some(lento), false),
            ("sin-medir", None, false),
        ] {
            let mut p = Prueba::nueva(&format!("dudoso-{que}"), &[]).con_gestores(&[]);
            p.propio.equipo = OnceLock::from(MachineFacts {
                ram_gib: 16.0,
                chip: Some("Apple M1 Pro".to_owned()),
                gpu_cores: Some(16),
                ..m5()
            });
            p.propio.elegir(Eleccion::default());
            *abrir(&p.mac.ritmo) = ritmo;
            let dice = p.propio.salir_de_dudas().await;
            assert_eq!(dice.is_none(), bien, "{que}: {dice:?}");
            assert_eq!(p.propio.lo_que_toca().calidad.is_some(), bien, "{que}");
            // Una vez.
            *abrir(&p.mac.ritmo) = Some(rapido);
            assert_eq!(p.propio.salir_de_dudas().await, None);
            assert_eq!(p.propio.lo_que_toca().calidad.is_some(), bien, "{que}");
        }
    }

    /// Quien tenía el modelo de antes: contesta el suyo hasta que el nuevo pasa la prueba. Entonces se cambia, y el de antes solo se
    /// borra si lo bajó la app.
    #[tokio::test]
    async fn el_de_antes_contesta_hasta_que_el_nuevo_esta_probado() {
        let (vieja, nueva) = ("AD-IQ2_XS", "IQ3_XXS");
        for bajado in [false, true] {
            let nombre = format!("relevo-{bajado}");
            let p = Prueba::nueva(&nombre, &[vieja, nueva]).con_gestores(&[]);
            let suyos: Vec<PathBuf> = Calidad::de(vieja)
                .unwrap()
                .datos()
                .trozos
                .iter()
                .map(|t| {
                    p.raiz
                        .join("modelos/Qwen4-35B-A3B-Uncensored-GGUF")
                        .join(&t.archivo)
                })
                .collect();
            if bajado {
                std::fs::create_dir_all(p.raiz.join("propia")).unwrap();
                let apuntados = serde_json::to_vec(&suyos).unwrap();
                std::fs::write(p.raiz.join("propia/descargado.json"), apuntados).unwrap();
            }
            let va = || {
                p.propio
                    .vigente()
                    .unwrap()
                    .ajuste
                    .calidad
                    .datos()
                    .sigla
                    .clone()
            };
            assert_eq!(va(), vieja);
            let dicho = Mutex::new(Vec::new());
            let avisar = |n| abrir(&dicho).push(n);
            // Con una red que cuenta los datos no se hace nada.
            p.propio.relevar("nuestro", || false, avisar).await;
            assert!(p.arranques().is_empty() && va() == vieja);
            p.propio.relevar("nuestro", || true, avisar).await;
            assert_eq!((va().as_str(), p.arranques().len()), (nueva, 1));
            // Estaba todo en el disco: no se dice que se descarga nada.
            assert_eq!(*abrir(&dicho), [Noticia::Relevado]);
            assert!(suyos.iter().all(|r| r.exists()), "se guarda un día");
            p.propio.recordar(|r| r.desde = 0);
            p.propio.relevar("nuestro", || true, avisar).await;
            assert!(suyos.iter().all(|r| r.exists() != bajado), "{bajado}");
            // Una vez.
            p.propio.relevar("nuestro", || true, avisar).await;
            assert_eq!(p.arranques().len(), 1);
            assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        }
    }

    /// Si el nuevo no arranca o contesta mal, sigue el de antes, no se dice nada y no se insiste.
    #[tokio::test]
    async fn si_el_nuevo_no_va_se_queda_el_de_antes() {
        for (que, fallan, suspende, velocidad) in [
            ("no-arranca", 99, 0, 88.0),
            ("contesta-mal", 0, 1, 88.0),
            ("lento", 0, 0, 3.0),
        ] {
            let nombre = format!("relevo-{que}");
            let p = Prueba::nueva(&nombre, &["AD-IQ2_XS", "IQ3_XXS"]).con_gestores(&[]);
            p.mac.fallan.store(fallan, Ordering::Release);
            p.mac.suspende.store(suspende, Ordering::Release);
            *abrir(&p.mac.velocidad) = velocidad;
            let dicho = Mutex::new(Vec::new());
            for _ in 0..2 {
                let avisar = |n| abrir(&dicho).push(n);
                p.propio.relevar("nuestro", || true, avisar).await;
                p.mac.fallan.store(0, Ordering::Release);
            }
            assert!(abrir(&dicho).is_empty(), "{que}");
            let va = p.propio.vigente().unwrap().ajuste.calidad;
            assert_eq!(va.datos().sigla, "AD-IQ2_XS", "{que}");
            let probados = abrir(&p.mac.arranques)
                .iter()
                .filter(|a| a.calidad != va)
                .count();
            assert!(probados == 1 || que == "no-arranca", "{que}: {probados}");
            assert!(p.propio.servidor.lock().await.is_none(), "{que}");
        }
    }

    /// El nuevo deja de arrancar en su primer día: vuelve el de antes, y la persona no tiene que repetir lo que ha preguntado.
    #[tokio::test]
    async fn en_su_primer_dia_el_nuevo_puede_volver_atras() {
        let p = Prueba::nueva("relevo-vuelta", &["AD-IQ2_XS", "IQ3_XXS"]).con_gestores(&[]);
        p.propio.relevar("nuestro", || true, |_| {}).await;
        let va = || {
            let suya = p.propio.vigente().unwrap().ajuste.calidad;
            suya.datos().sigla.clone()
        };
        assert_eq!(va(), "IQ3_XXS");
        p.propio.soltar().await;
        p.mac.fallan.store(1, Ordering::Release);
        assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
        assert_eq!(va(), "AD-IQ2_XS");
        // Y no se insiste.
        p.propio.relevar("nuestro", || true, |_| {}).await;
        assert_eq!(va(), "AD-IQ2_XS");
    }

    /// Una versión nueva del modelo: la buena se pone, la rota y la más lenta no, y si la puesta deja de arrancar vuelve la de antes.
    #[tokio::test]
    async fn el_modelo_se_pone_al_dia_solo_si_va_igual_de_bien() {
        use undaload_brain::revisiones::de_fabrica;
        use undaload_engines::piezas::{Estante, Hecho, Pieza};
        const NUEVA: &str = "2027.01.05";
        for (que, fallan, velocidad) in [("buena", 0, 88.0), ("rota", 1, 88.0), ("lenta", 0, 40.0)]
        {
            let nombre = format!("al-dia-{que}");
            let mut p = Prueba::nueva(&nombre, &["IQ3_XXS"]).con_gestores(&[]);
            let q = Calidad::de("IQ3_XXS").unwrap().datos();
            let carpeta = p.raiz.join("modelos").join(&q.carpeta);
            // Lo ha bajado la app, y en la lista hay otra: solo cambia el archivo de este Mac, que aquí mide un byte y ya ha llegado.
            let suyos: Vec<PathBuf> = q.trozos.iter().map(|t| carpeta.join(&t.archivo)).collect();
            std::fs::create_dir_all(p.raiz.join("propia")).unwrap();
            let apuntados = serde_json::to_vec(&suyos).unwrap();
            std::fs::write(p.raiz.join("propia/descargado.json"), apuntados).unwrap();
            let fabrica = de_fabrica(Pieza::Qwen4).unwrap();
            let mut entrega = fabrica.clone();
            entrega.version = NUEVA.to_owned();
            for parte in &mut entrega.partes {
                parte.bytes = 1;
                if parte.sha256 == q.trozos[0].sha256 {
                    parte.sha256 = "ab".repeat(32);
                }
            }
            std::fs::create_dir_all(carpeta.join(NUEVA)).unwrap();
            for t in &q.trozos {
                std::fs::write(carpeta.join(NUEVA).join(&t.archivo), b"x").unwrap();
            }
            let registro = serde_json::json!({
                "piezas": {"qwen4": {"version": fabrica.version, "huella": fabrica.huella()}},
                "lista": {"numero": 1, "fecha": 1, "piezas": {"qwen4": {"entregas": [entrega]}}},
            });
            let datos = p.raiz.join("datos");
            std::fs::create_dir_all(&datos).unwrap();
            std::fs::write(datos.join("piezas.json"), registro.to_string()).unwrap();
            p.propio.lugares.estante = Some(Estante::en(&datos));
            p.propio
                .recordar(|r| r.velocidades = [("IQ3_XXS".to_owned(), 88.0)].into());
            p.mac.fallan.store(fallan, Ordering::Release);
            *abrir(&p.mac.velocidad) = velocidad;

            let en_la_nueva = || {
                p.propio
                    .vigente()
                    .unwrap()
                    .pesos
                    .starts_with(carpeta.join(NUEVA))
            };
            let hecho = p.propio.poner_al_dia_el_modelo(Pieza::Qwen4).await;
            assert_eq!(hecho.is_ok(), que == "buena", "{que}: {hecho:?}");
            assert_eq!(en_la_nueva(), que == "buena", "{que}");
            let otra_vez = p.propio.poner_al_dia_el_modelo(Pieza::Qwen4).await;
            assert_eq!(otra_vez, Ok(Hecho::YaEstaba), "{que}: no se insiste");
            assert!(
                suyos.iter().all(|r| r.is_file()),
                "{que}: la de antes se guarda"
            );
            if que == "buena" {
                assert_eq!(
                    p.propio.piezas_del_modelo()[0].version.as_deref(),
                    Some(NUEVA)
                );
                p.mac.fallan.store(1, Ordering::Release);
                assert_eq!(p.preguntar(&[true]).await.0, Ok(0));
                assert!(!en_la_nueva(), "ha vuelto la de antes");
            }
        }
    }

    /// Si la calidad la eligió la persona, no se le cambia.
    #[tokio::test]
    async fn a_quien_eligio_no_se_le_releva() {
        let p = Prueba::nueva("relevo-elegido", &["AD-IQ2_XS", "IQ3_XXS"]).con_gestores(&[]);
        p.propio.elegir(Eleccion {
            calidad: Calidad::de("AD-IQ2_XS"),
            contexto: None,
        });
        p.propio.relevar("nuestro", || true, |_| {}).await;
        assert!(p.arranques().is_empty());
        // Tampoco a quien ya tiene una con más bits, aunque sea de las de antes.
        let otra = Prueba::nueva("relevo-mas-bits", &["AD-IQ3_S", "SC117-IQ2_S"]).con_gestores(&[]);
        assert_eq!(otra.propio.relevo(), None);
        let va = p.propio.vigente().unwrap().ajuste.calidad;
        assert_eq!(Some(va), Calidad::de("AD-IQ2_XS"));
    }

    /// Los datos vienen de otro Mac: lo medido allí no cuenta.
    #[tokio::test]
    async fn en_otro_mac_se_vuelve_a_mirar() {
        let p = Prueba::nueva("otro-mac", &["IQ3_XXS"]);
        p.propio.recordar(|r| {
            r.mac = "Apple M1, 8 GPU, 8 GB".to_owned();
            r.pequeno = true;
            r.velocidades.insert("IQ3_XXS".to_owned(), 3.0);
        });
        assert_eq!(p.propio.lo_que_toca().calidad, None);
        let r = abrir(&p.propio.recuerdo).clone();
        assert!(r.velocidades.is_empty() && r.sin_probar && r.mac.contains("M5 Pro"));
        // En el mismo no se olvida nada.
        p.propio.recordar(|r| r.sin_probar = false);
        let antes = abrir(&p.propio.recuerdo).clone();
        let _ = p.propio.lo_que_toca();
        assert_eq!(*abrir(&p.propio.recuerdo), antes);
    }

    /// Lo eligió la persona: bajar otra lo decide ella; si ya está en el disco, se pone.
    #[tokio::test]
    async fn si_va_lento_se_pasa_a_una_mas_ligera_solo_si_ya_esta() {
        for (hay, cambia) in [(&["Q4_K_S"][..], false), (&["IQ3_XXS", "Q4_K_S"][..], true)] {
            let p = Prueba::nueva(&format!("lento-{cambia}"), hay).con_gestores(&[]);
            p.propio.elegir(Eleccion {
                calidad: Calidad::de("Q4_K_S"),
                contexto: Some(128 * K),
            });
            *abrir(&p.mac.velocidad) = 6.0;
            let visto = instala(&p).await;
            let dicho = visto.iter().find_map(|n| match n {
                Noticia::Rebajado(que) => Some(*que),
                _ => None,
            });
            assert!(dicho.is_some_and(|d| d.contains("ligera")), "{visto:?}");
            let queda = p.propio.vigente().unwrap().ajuste.calidad;
            assert_eq!(queda < Calidad::de("Q4_K_S").unwrap(), cambia);
            assert_eq!(p.propio.servidor.lock().await.is_none(), cambia);
        }
    }

    #[tokio::test]
    async fn el_panorama_dice_que_hay_y_que_falta() {
        let p = Prueba::nueva("panorama", &["IQ3_XXS"]);
        let v = p.propio.panorama("nuestro").await.unwrap();
        assert_eq!(v.vigente.calidad, Calidad::de("IQ3_XXS").unwrap());
        assert!(!v.automatico && !v.rebajado && !v.ajeno);
        let de = |sigla| {
            let suya = |f: &&Fila| f.opcion.ajuste.calidad.datos().sigla == sigla;
            v.filas.iter().find(suya).expect("está")
        };
        let (ligera, serie) = (de("IQ2_S"), de("IQ3_XXS"));
        assert!(serie.en_disco && serie.por_bajar == 0 && serie.opcion.recomendada);
        assert!(!ligera.en_disco && ligera.por_bajar > 11_000_000_000);
        assert_eq!(serie.borrable, None, "no la bajó la app");
        assert_eq!(v.contextos.len(), eleccion::CONTEXTOS.len());
    }

    /// Un gestor de mentira: cuenta las peticiones de chat y contesta lo que toque.
    #[derive(Default)]
    pub(crate) struct Gestor {
        /// Lo que le han pedido de chat.
        pub(crate) chats: AtomicU32,
        /// Tiene cargado el nuestro.
        pub(crate) cargado: AtomicBool,
        /// No le cabe: se niega como el de verdad.
        pub(crate) lleno: AtomicBool,
        /// Las que tiene en vuelo de otros.
        pub(crate) de_otros: AtomicU32,
        /// La nuestra se queda esperando mientras sea cierto.
        pub(crate) retiene: AtomicBool,
        /// Dice que está libre, y la nuestra tarda mientras sea cierto.
        pub(crate) tarda: AtomicBool,
        /// Lo que contesta el modelo.
        pub(crate) dice: Mutex<String>,
        /// Se niega con esto, tantas veces, aunque le quepa.
        pub(crate) niega: Mutex<Option<(u32, String)>>,
        /// Contesta letra a letra y no acaba nunca.
        pub(crate) dicta: AtomicBool,
        /// Las letras que ha mandado así.
        pub(crate) letras: AtomicU32,
        /// Las veces que le han cerrado la conexión mientras dictaba.
        pub(crate) cortadas: AtomicU32,
    }

    impl Gestor {
        pub(crate) const NO: &str = "«qwen4-35b-a3b-uncensored» necesita ~15.0 GiB (límite de Splash) y el wired está \
             en 5.38 (ahora): quedaría en 20.38 GiB, por encima del techo de 19.5. Cierra el navegador u otra app \
             que use la GPU y reintenta";

        /// En marcha en un puerto de este Mac. Devuelve su dirección.
        pub(crate) fn servir(self: &Arc<Self>, en: &tokio::runtime::Handle) -> String {
            let escucha = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            escucha.set_nonblocking(true).unwrap();
            let base = format!("http://{}", escucha.local_addr().unwrap());
            let yo = self.clone();
            en.spawn(async move {
                let escucha = tokio::net::TcpListener::from_std(escucha).unwrap();
                while let Ok((toma, _)) = escucha.accept().await {
                    tokio::spawn(yo.clone().atender(toma));
                }
            });
            base
        }

        /// Manda letras hasta que le cierren, como un motor que sigue generando.
        async fn dictar(&self, mut toma: tokio::net::TcpStream, a_trozos: bool) {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (tipo, letra) = if a_trozos {
                let una = serde_json::json!({"choices": [{"delta": {"content": "a"}}]});
                ("text/event-stream", format!("data: {una}\n\n"))
            } else {
                ("application/json", " ".to_owned())
            };
            // Sin decir cuánto va a medir: acaba cuando se cierre.
            let cabeza =
                format!("HTTP/1.1 200 OK\r\ncontent-type: {tipo}\r\nconnection: close\r\n\r\n");
            let mut sigue = toma.write_all(cabeza.as_bytes()).await.is_ok();
            let mut nada = [0_u8; 1];
            while sigue {
                sigue = toma.write_all(letra.as_bytes()).await.is_ok();
                self.letras.fetch_add(1, Ordering::AcqRel);
                let lee = toma.read(&mut nada);
                if let Ok(fin) = tokio::time::timeout(Duration::from_millis(10), lee).await {
                    sigue &= fin.is_ok_and(|n| n > 0);
                }
            }
            self.cortadas.fetch_add(1, Ordering::AcqRel);
        }

        async fn atender(self: Arc<Self>, mut toma: tokio::net::TcpStream) {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let mut leido = Vec::new();
            let mut trozo = [0_u8; 8192];
            let (cabeza, cuerpo) = loop {
                let n = toma.read(&mut trozo).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                leido.extend_from_slice(&trozo[..n]);
                let texto = String::from_utf8_lossy(&leido).into_owned();
                let Some((cabeza, cuerpo)) = texto.split_once("\r\n\r\n") else {
                    continue;
                };
                let largo = cabeza
                    .to_lowercase()
                    .lines()
                    .find_map(|l| {
                        l.strip_prefix("content-length:")?
                            .trim()
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if cuerpo.len() >= largo {
                    break (cabeza.to_owned(), cuerpo.to_owned());
                }
            };
            const MODELO: &str = "qwen4-35b-a3b-uncensored";
            let (estado, tipo, dicho) = if cabeza.starts_with("GET /health") {
                let modelo = self.cargado.load(Ordering::Acquire).then_some(MODELO);
                let nuestras = u32::from(self.retiene.load(Ordering::Acquire));
                let en_vuelo = self.de_otros.load(Ordering::Acquire) + nuestras;
                let dicho =
                    serde_json::json!({"status": "ok", "modelo": modelo, "en_vuelo": en_vuelo});
                ("200 OK", "application/json", dicho.to_string())
            } else if cabeza.starts_with("GET /v1/models") {
                let dicho =
                    serde_json::json!({"data": [{"id": MODELO, "context_length": 262_144}]});
                ("200 OK", "application/json", dicho.to_string())
            } else if cabeza.starts_with("GET ") {
                ("404 Not Found", "application/json", "{}".to_owned())
            } else {
                self.chats.fetch_add(1, Ordering::AcqRel);
                while self.retiene.load(Ordering::Acquire) || self.tarda.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                let a_trozos = cuerpo.contains("\"stream\":true");
                if self.dicta.load(Ordering::Acquire) {
                    self.cargado.store(true, Ordering::Release);
                    return self.dictar(toma, a_trozos).await;
                }
                let niega = {
                    let mut niega = abrir(&self.niega);
                    let dice = niega.as_ref().map(|(_, dice)| dice.clone());
                    *niega = niega
                        .take()
                        .filter(|(n, _)| *n > 1)
                        .map(|(n, d)| (n - 1, d));
                    dice.or_else(|| {
                        self.lleno
                            .load(Ordering::Acquire)
                            .then(|| Self::NO.to_owned())
                    })
                };
                if let Some(no) = niega {
                    let no = serde_json::json!({"error": {"message": no}});
                    if a_trozos {
                        // Ya había contestado que sí: el no va dentro.
                        let dicho = format!(": cargando\n\ndata: {no}\n\ndata: [DONE]\n\n");
                        ("200 OK", "text/event-stream", dicho)
                    } else {
                        (
                            "503 Service Unavailable",
                            "application/json",
                            no.to_string(),
                        )
                    }
                } else {
                    self.cargado.store(true, Ordering::Release);
                    let dice = abrir(&self.dice).clone();
                    if a_trozos {
                        let uno = serde_json::json!({"choices": [{"delta": {"content": dice}, "finish_reason": "stop"}]});
                        (
                            "200 OK",
                            "text/event-stream",
                            format!("data: {uno}\n\ndata: [DONE]\n\n"),
                        )
                    } else if dice.is_empty() {
                        ("200 OK", "application/json", r#"{"choices":[]}"#.to_owned())
                    } else {
                        let uno = serde_json::json!({"choices": [{"message": {"content": dice}, "finish_reason": "stop"}]});
                        ("200 OK", "application/json", uno.to_string())
                    }
                }
            };
            let respuesta = format!(
                "HTTP/1.1 {estado}\r\ncontent-type: {tipo}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{dicho}",
                dicho.len()
            );
            let _ = toma.write_all(respuesta.as_bytes()).await;
        }
    }

    /// Un Mac sin modelo instalado, con ese gestor y esa memoria reservada, que se puede cambiar.
    pub(crate) struct ConGestor {
        pub(crate) propio: Arc<Propio>,
        mac: Arc<Ficticio>,
    }

    impl ConGestor {
        pub(crate) fn nuevo(raiz: &Path, base: &str) -> Self {
            let mac = Arc::new(Ficticio {
                arranques: Mutex::default(),
                fallan: AtomicU32::new(0),
                sin_puerto: AtomicBool::new(false),
                vivo: Arc::default(),
                memoria: Mutex::new(HOLGADA),
                reservada: Mutex::new(9.0),
                danados: Mutex::default(),
                apartados: AtomicU32::default(),
                nuestros: Mutex::default(),
                vivos: Mutex::default(),
                en_disco: Mutex::default(),
                suspende: AtomicU32::new(0),
                velocidad: Arc::new(Mutex::new(88.4)),
                ritmo: Mutex::default(),
            });
            let mut propio = Prueba::abrir(raiz, &mac);
            propio.elegir(Eleccion::default());
            propio.gestores = vec![base.to_owned()];
            propio.ritmos = Ritmos {
                cada: Duration::from_millis(30),
                a_ciegas: Duration::from_millis(150),
                tope: Duration::from_secs(3),
                en_su_lugar: Duration::from_millis(400),
            };
            Self {
                propio: Arc::new(propio),
                mac,
            }
        }

        pub(crate) fn reservar(&self, gib: f64) {
            *abrir(&self.mac.reservada) = gib;
        }
    }

    /// Pregunta de verdad por HTTP, a quien toque.
    async fn de_verdad(p: &Prueba, noticias: &Mutex<Vec<Noticia>>) -> Result<String, ChatError> {
        use undaload_brain::client::{ChatClient, ChatRequest, Message};
        p.propio
            .atender(
                AssistantConfig::default(),
                |n| abrir(noticias).push(n),
                |config| async move {
                    if config.chat_key.is_some() {
                        return Ok("el nuestro".to_owned());
                    }
                    let cliente = ChatClient::new().with_base(&config.chat_url);
                    let pide = ChatRequest::new(&config.chat_model, vec![Message::user("hola")]);
                    let dicho = cliente.complete(pide).await?;
                    Ok(dicho.text().unwrap_or("nada").to_owned())
                },
            )
            .await
    }

    fn con_gestor(nombre: &str, lleno: bool) -> (Prueba, Arc<Gestor>) {
        let gestor = Arc::new(Gestor {
            lleno: AtomicBool::new(lleno),
            dice: Mutex::new("el gestor".to_owned()),
            ..Gestor::default()
        });
        let base = gestor.servir(&tokio::runtime::Handle::current());
        let p = Prueba::nueva(nombre, &["IQ3_XXS"]).con_gestores(&[&base]);
        (p, gestor)
    }

    /// El caso de la persona: al gestor le falta un cuarto de giga. Contesta el nuestro, con el mismo modelo y la misma
    /// calidad, y cabe bajo el mismo techo.
    #[tokio::test]
    async fn si_al_gestor_no_le_cabe_lo_sirve_la_app_en_el_hueco_que_hay() {
        let (p, gestor) = con_gestor("en-su-lugar", true);
        let noticias = Mutex::default();
        for (reservada, entra) in [(4.76, true), (7.5, true), (8.8, false)] {
            *abrir(&p.mac.reservada) = reservada;
            p.propio.soltar().await;
            abrir(&p.mac.arranques).clear();
            let fin = de_verdad(&p, &noticias).await;
            if !entra {
                assert!(matches!(fin, Err(ChatError::SinMemoria(_))), "{fin:?}");
                assert!(
                    abrir(&p.mac.arranques).is_empty(),
                    "no se arranca lo que no cabe"
                );
                continue;
            }
            assert_eq!(fin.unwrap(), "el nuestro");
            let usado = abrir(&p.mac.arranques)[0];
            assert_eq!(usado.calidad, Calidad::de("IQ3_XXS").unwrap());
            let e = eleccion::estimar(p.propio.equipo(), &usado);
            let ocupa = f64::from(e.memoria) / 1024.0;
            assert!(reservada + ocupa + APARTE <= 19.5, "{reservada}: {ocupa}");
            assert!(ocupa <= 12.0 && ocupa > 10.0, "{reservada}: {ocupa}");
        }
        assert!(
            p.propio.vigente().unwrap().ajuste.recorte == 0,
            "no se recuerda"
        );
        assert_eq!(
            gestor.chats.load(Ordering::Acquire),
            3,
            "una vez cada pregunta"
        );
    }

    /// Con la calidad elegida en Undaload también vale el que otro programa ya tiene cargado: dos no caben.
    #[tokio::test]
    async fn con_calidad_elegida_se_usa_el_que_ya_este_cargado() {
        let (p, gestor) = con_gestor("elegida", false);
        p.propio.elegir(Eleccion {
            calidad: Calidad::de("IQ3_XXS"),
            contexto: None,
        });
        let noticias = Mutex::default();
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el nuestro");
        assert_eq!(gestor.chats.load(Ordering::Acquire), 0);
        gestor.cargado.store(true, Ordering::Release);
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el gestor");
        assert!(!p.propio.vivo().await, "dos a la vez, nunca");
        assert_eq!(abrir(&p.mac.arranques).len(), 1);
    }

    const OTRO: &str =
        "hay otro modelo cargado (pid 812) y no caben dos en 24 GB. Ciérralo y reintenta.";

    /// Lo que pasó con la 58: el gestor contaba nuestro servidor de significado como de otra app, y se esperaban 90 s.
    #[tokio::test]
    async fn si_lo_que_estorba_es_nuestro_se_quita_y_se_repite_al_momento() {
        let (p, gestor) = con_gestor("nuestro", false);
        let noticias = Mutex::default();
        *abrir(&p.mac.vivos) = vec![812];
        *abrir(&p.mac.nuestros) = vec![812];
        *abrir(&gestor.niega) = Some((1, OTRO.to_owned()));
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el gestor");
        assert_eq!(gestor.chats.load(Ordering::Acquire), 2);
        assert!(p.mac.apartados.load(Ordering::Acquire) > 0);
        // Con el modelo ya puesto no se aparta nada.
        p.mac.apartados.store(0, Ordering::Release);
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el gestor");
        assert_eq!(p.mac.apartados.load(Ordering::Acquire), 0);
    }

    #[tokio::test]
    async fn si_es_de_otra_app_se_dice_y_se_espera_a_que_acabe() {
        let (p, gestor) = con_gestor("de-otra", false);
        let noticias = Mutex::default();
        *abrir(&p.mac.vivos) = vec![812];
        *abrir(&gestor.niega) = Some((9, OTRO.to_owned()));
        let Err(ChatError::SinMemoria(falta)) = de_verdad(&p, &noticias).await else {
            panic!("se niega");
        };
        assert!(
            falta.frase().contains("ocupado con otra app"),
            "{}",
            falta.frase()
        );
        assert_eq!(gestor.chats.load(Ordering::Acquire), 1, "no se insiste");
        assert!(abrir(&p.mac.arranques).is_empty(), "dos a la vez, nunca");
        let modelo = "qwen4-35b-a3b-uncensored";
        assert!(!p.propio.cabe(modelo, &falta, true).await, "sigue ahí");
        abrir(&p.mac.vivos).clear();
        assert!(p.propio.cabe(modelo, &falta, false).await, "ya se ha ido");
    }

    /// Cuánta conversación cabe lo dice quien ha contestado, y no se le vuelve a preguntar en cada frase.
    #[tokio::test]
    async fn el_contexto_se_sabe_en_cuanto_contesta() {
        let (p, gestor) = con_gestor("contexto", false);
        let noticias = Mutex::default();
        assert_eq!(p.propio.contexto(), None);
        *abrir(&p.mac.vivos) = vec![812];
        *abrir(&gestor.niega) = Some((9, OTRO.to_owned()));
        assert!(de_verdad(&p, &noticias).await.is_err());
        assert_eq!(p.propio.contexto(), None, "se ha negado");
        *abrir(&gestor.niega) = None;
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el gestor");
        let sabido = p.propio.contexto().expect("lo ha dicho");
        assert_eq!(sabido.tope, 256 * K);
        // Cabe más de lo que este Mac lleva ligero: se resume antes.
        let suyo = p.propio.vigente().unwrap().ajuste;
        let ligera = eleccion::ligera(p.propio.equipo(), &suyo);
        assert!(
            sabido.resumir == ligera && ligera < sabido.tope,
            "{sabido:?}"
        );
    }

    /// Sin cifras del gestor se mide con las nuestras, y contesta el nuestro sin esperar.
    #[tokio::test]
    async fn si_se_niega_sin_cifras_se_mide_y_contesta_el_nuestro() {
        let (p, gestor) = con_gestor("sin-cifras", false);
        let noticias = Mutex::default();
        *abrir(&gestor.niega) = Some((9, "out of memory".to_owned()));
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el nuestro");
        assert_eq!(gestor.chats.load(Ordering::Acquire), 1);
        // Y si el Mac va apurado, no se carga.
        p.propio.soltar().await;
        *abrir(&p.mac.memoria) = Memoria {
            presion: Presion::Critica,
            disponible_gib: 2.0,
        };
        let fin = de_verdad(&p, &noticias).await;
        assert!(matches!(fin, Err(ChatError::SinMemoria(_))), "{fin:?}");
    }

    #[tokio::test]
    async fn el_que_esta_en_lugar_del_gestor_no_estorba() {
        let (p, gestor) = con_gestor("no-estorba", true);
        let noticias = Mutex::default();
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el nuestro");
        let v = p.propio.panorama("qwen4-35b-a3b-uncensored").await.unwrap();
        assert!(
            v.ajeno
                && matches!(
                    v.contesta,
                    Contesta::Propio {
                        en_su_lugar: true,
                        ..
                    }
                )
        );
        // La siguiente la contesta el que ya está: al gestor no se le vuelve a pedir.
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el nuestro");
        assert_eq!(gestor.chats.load(Ordering::Acquire), 1);
        // Sin preguntas, se va solo.
        let limite = Instant::now() + Duration::from_secs(10);
        while p.propio.vivo().await {
            assert!(Instant::now() < limite, "no se suelta");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // Si el gestor ya lo tiene cargado, contesta el suyo y nunca hay dos.
        gestor.lleno.store(false, Ordering::Release);
        assert_eq!(de_verdad(&p, &noticias).await.unwrap(), "el gestor");
        assert!(!p.propio.vivo().await);
        assert_eq!(abrir(&p.mac.arranques).len(), 1);
        // Con otro modelo cargado en un gestor tampoco se pone el nuestro.
        gestor.lleno.store(true, Ordering::Release);
        assert!(
            !p.propio
                .sustituir(&Falta::leer(Gestor::NO).unwrap(), EnDisco::DePaso, &|_| {},)
                .await
        );
    }

    /// Lo que pasó a las 18:29: el modelo está cargado y atiende a otra app durante minutos.
    #[tokio::test]
    async fn si_el_modelo_esta_con_otra_app_se_espera_el_turno_y_se_dice() {
        let (p, gestor) = con_gestor("ocupado", false);
        gestor.cargado.store(true, Ordering::Release);
        gestor.de_otros.store(1, Ordering::Release);
        gestor.retiene.store(true, Ordering::Release);
        let noticias = Mutex::default();
        let suelta = async {
            tokio::time::sleep(Duration::from_millis(400)).await;
            gestor.retiene.store(false, Ordering::Release);
        };
        let (fin, ()) = tokio::join!(de_verdad(&p, &noticias), suelta);
        assert_eq!(fin.unwrap(), "el gestor");
        assert_eq!(
            gestor.chats.load(Ordering::Acquire),
            1,
            "no se pierde el sitio"
        );
        assert!(
            abrir(&noticias).contains(&Noticia::Ocupado(true)),
            "{noticias:?}"
        );

        // Si no le toca nunca, se dice que está ocupado y no que se ha liado.
        gestor.retiene.store(true, Ordering::Release);
        let fin = de_verdad(&p, &noticias).await.unwrap_err();
        assert!(matches!(fin, ChatError::Ocupado), "{fin:?}");
        // Y si no contesta sin estar con nadie, es él.
        gestor.de_otros.store(0, Ordering::Release);
        let fin = de_verdad(&p, &noticias).await.unwrap_err();
        assert!(matches!(fin, ChatError::Tarde), "{fin:?}");
        gestor.retiene.store(false, Ordering::Release);
    }

    /// Mirar si ya cabe no le pide nada al gestor: cada petición puede echar el modelo de otro programa.
    #[tokio::test]
    async fn mirar_si_cabe_no_molesta_a_nadie() {
        let (p, gestor) = con_gestor("mirar", true);
        let falta = Falta::leer(Gestor::NO).unwrap();
        let modelo = "qwen4-35b-a3b-uncensored";
        for (reservada, cabe) in [(9.0, false), (4.4, true), (5.4, true)] {
            *abrir(&p.mac.reservada) = reservada;
            assert_eq!(
                p.propio.cabe(modelo, &falta, false).await,
                cabe,
                "{reservada}"
            );
        }
        // Sin cifras se mide aquí; si no hay sitio, solo cuando toca probar.
        let nada = Falta::default();
        assert!(p.propio.cabe(modelo, &nada, false).await);
        abrir(&p.mac.memoria).presion = Presion::Critica;
        assert!(!p.propio.cabe(modelo, &nada, false).await);
        assert!(p.propio.cabe(modelo, &nada, true).await);
        assert_eq!(gestor.chats.load(Ordering::Acquire), 0);
    }

    /// Para probar con el gestor de verdad que suelta el modelo cuando se lo piden, y nunca a media respuesta. Lo primero que escribe es
    /// la carpeta donde se le pide; luego contesta algo largo y espera, noventa segundos en total.
    #[tokio::test]
    #[ignore = "carga el modelo"]
    async fn en_vivo_suelta_el_modelo_si_se_lo_piden() {
        use undaload_brain::client::{ChatRequest, Message, Plantilla, RetryPolicy, Tope};
        const PIDE: &str =
            "Cuéntame con todo detalle la historia de los faros, de la antigüedad a hoy.";
        let datos =
            std::env::temp_dir().join(format!("undaload-suelta-vivo-{}", std::process::id()));
        let mut propio = Propio::nuevo(&datos, Eleccion::default(), Salida::default());
        let suya = propio.lugares.propia.clone();
        println!("{}", suya.display());
        assert!(
            !alguno_cargado(&propio.gestores).await,
            "hay un modelo en uso"
        );
        propio.gestores.clear();
        let empieza = &Mutex::new(Instant::now());
        let fin = propio
            .atender(
                AssistantConfig::default(),
                |n| println!("  {n:?}"),
                |config| async move {
                    println!("cargado; empieza a contestar");
                    *abrir(empieza) = Instant::now();
                    // Sin reintentos: si se corta, que se vea.
                    let una = RetryPolicy {
                        attempts: 1,
                        ..RetryPolicy::default()
                    };
                    let pide = ChatRequest::new(&config.chat_model, vec![Message::user(PIDE)]);
                    let pide = pide.con_tope(Tope {
                        max_tokens: 3500,
                        temperature: 1.0,
                        chat_template_kwargs: Plantilla {
                            enable_thinking: true,
                        },
                    });
                    ChatClient::de(&config).with_retry(una).complete(pide).await
                },
            )
            .await;
        let empieza = *abrir(empieza);
        let van = || empieza.elapsed().as_secs_f32();
        let dicho = fin.expect("se ha cortado a media respuesta");
        let letras = dicho.text().map_or(0, |t| t.chars().count());
        println!("{:.1} s: ha acabado de contestar, {letras} letras", van());
        let mut pedido = suelta::tests::lo_piden(&suya);
        while propio.vivo().await && van() < 90.0 {
            pedido = suelta::tests::lo_piden(&suya);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if propio.vivo().await {
            println!("{:.1} s: sigue cargado; pedido: {pedido}", van());
        } else {
            println!("{:.1} s: lo ha soltado; pedido: {pedido}", van());
        }
        propio.cerrar().await;
        let _ = std::fs::remove_dir_all(&datos);
    }

    /// El camino entero con Splash y los pesos de este Mac: un gestor de mentira se niega como el de verdad, y la app
    /// contesta sola. No carga nada si no cabe bajo el techo.
    #[tokio::test]
    #[ignore = "carga el modelo"]
    async fn en_vivo_contesta_el_nuestro_si_al_gestor_no_le_cabe() {
        use undaload_brain::Assistant;
        use undaload_brain::acciones::Situacion;
        use undaload_brain::client::Message;
        let gestor = Arc::new(Gestor::default());
        gestor.lleno.store(true, Ordering::Release);
        let base = gestor.servir(&tokio::runtime::Handle::current());
        let datos = std::env::temp_dir().join(format!("undaload-en-vivo-{}", std::process::id()));
        let red = Salida::default();
        let mut propio = Propio::nuevo(&datos, Eleccion::default(), red);
        propio.gestores.push(base);
        // Los de la persona, por delante: si alguno tiene algo cargado, no se carga nada.
        assert!(
            !alguno_cargado(&propio.gestores).await,
            "hay un modelo en uso"
        );
        propio.gestores.drain(..GESTORES.len());
        propio.ritmos.en_su_lugar = Duration::from_secs(12);
        println!("reservada {:.2}", memoria::reservada().unwrap());
        for pide in ["Un juego para mi Mac", "algo parecido a Blade Runner"] {
            let empieza = Instant::now();
            let fin = propio
                .atender(
                    AssistantConfig::default(),
                    |n| println!("  {n:?}"),
                    |config| async move {
                        Assistant::new(config)
                            .decide(vec![Message::user(pide)], pide, &Situacion::default())
                            .await
                    },
                )
                .await;
            println!("{pide}: {} ms {fin:?}", empieza.elapsed().as_millis());
            assert!(fin.is_ok(), "{fin:?}");
        }
        let v = propio.panorama("qwen4-35b-a3b-uncensored").await.unwrap();
        println!(
            "{:?} · reservada {:.2}",
            v.contesta,
            memoria::reservada().unwrap()
        );
        assert!(matches!(
            v.contesta,
            Contesta::Propio {
                en_su_lugar: true,
                ..
            }
        ));
        assert_eq!(gestor.chats.load(Ordering::Acquire), 1);
        let limite = Instant::now() + Duration::from_secs(60);
        while propio.vivo().await {
            assert!(Instant::now() < limite, "no se suelta");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        println!("suelto · reservada {:.2}", memoria::reservada().unwrap());
        let _ = std::fs::remove_dir_all(&datos);
    }
}

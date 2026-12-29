//! Qué motor, qué calidad y cuánto contexto le tocan a cada Mac, y qué memoria y velocidad esperar.
//!
//! El modelo es una mezcla de expertos: Splash tiene en memoria los que caben y lee del disco los
//! demás, así que lo que ocupa no es el tamaño del archivo. Las cuentas salen de las pruebas del 6 de
//! diciembre de 2026 en un M5 Pro de 24 GB (`calibracion.json` y sus registros) y de lo que pesa cada
//! parte de cada cuantización (`datos/modelos.json`, que genera `scripts/modelos.py`).
//!
//! Donde ese no va —los Mac de 8 GB, y los M1 y M2 de 16— va otro más pequeño con `llama-server`: es la calidad de debajo de
//! todas, y por eso se baja a ella como a cualquier otra. Ningún Mac se queda sin asistente.

use std::sync::LazyLock;

use serde::Deserialize;
use undaload_sistema::VersionMac;
use undaload_sistema::ritmo::Ritmo;

use crate::assistant::MachineFacts;
use crate::significado::MIN_LLAMA_SERVER;

/// Versión mínima de macOS que exige `engine/splash` en `splash-1.9.2-arm64-macos26.tar.gz`
/// (`otool -l`: `LC_BUILD_VERSION minos 26.4`, confirmado también en el README de `incoai/splash`).
pub const MIN_SPLASH: VersionMac = VersionMac::nueva(26, 4, 0);
/// Primera generación que admite Splash: su motor pide la familia 9 de GPU de Apple.
const GENERACION_SPLASH: u32 = 3;

const MIB: u64 = 1 << 20;
const K: u32 = 1024;
/// Contextos que se ofrecen, en tokens.
pub const CONTEXTOS: [u32; 6] = [16 * K, 32 * K, 64 * K, 128 * K, 256 * K, 512 * K];

/// Parte de la memoria del Mac que se le deja al motor: la que se probó, 14 de 24 GB.
const PARTE: f64 = 14.0 / 24.0;
/// Memoria anunciada mínima para Splash, y desde la que un Mac va holgado. macOS redondea y siempre se deja 1 GB de margen.
const MINIMA_SPLASH_GIB: f64 = 15.0;
const HOLGADO_GIB: f64 = 23.0;
/// Y desde la que sobra para la conversación más larga.
const DE_SOBRA_GIB: f64 = 31.0;

// Splash, en MiB. Con 14 GiB de tope guardó 6854 MiB de expertos a 32K, 6163 a 128K y 6073 a 256K.
/// Pesos del borrador DFlash2.
const BORRADOR: f64 = 754.0;
/// Lo demás que reserva: arenas, bloques de contexto que vuelven del disco, tabla y estados.
const RESERVAS: f64 = 3910.0;
/// Contexto en BF16 por cada 1024 tokens, hasta 64K. Desde ahí va al disco.
const CONTEXTO_POR_K: f64 = 20.625;
const CONTEXTO_EN_MEMORIA: u32 = 64 * K;
/// Lo que cuesta en memoria cada 1024 tokens a partir de 64K (de 64K a 512K, 319 MiB).
const CONTEXTO_LEJOS_POR_K: f64 = 0.71;
/// Con menos expertos en memoria, Splash no arranca: con el IQ3_XXS pide 9807 MiB.
const EXPERTOS_MINIMOS: f64 = 0.15;
/// Parte de los expertos en memoria desde la que una calidad se recomienda: con 0,42 se probó el IQ3_XXS en uno de 24 GB.
const EXPERTOS_COMODOS: f64 = 0.42;
/// Lo que Splash aparta para los expertos antes de dar sitio a la conversación, si nada puede ir al disco. Con el IQ3_XXS y 14 GiB, le
/// caben 227.313 tokens.
const EXPERTOS_SIN_DISCO: f64 = 0.185;
/// La conversación más larga que se lleva sin apartar nada en el disco.
const SIN_DISCO: u32 = 200_000;

// `llama-server`, en MiB: lo que dice `llama-fit-params` del mismo GGUF, y encaja con lo medido.
/// Contexto en Q8 por cada 1024 tokens, con el del adelanto de palabras.
const LLAMA_CONTEXTO_POR_K: f64 = 14.6;
/// Estados, cálculo y cuatro puntos de control de 63 MiB.
const LLAMA_RESERVAS: f64 = 450.0;

// El pequeño, con `llama-server`: medido en un M5 Pro con lo que tendría un Mac de 8 GB.
/// Contexto por cada 1024 tokens, en MiB.
const PEQUENO_CONTEXTO_POR_K: f64 = 46.75;
/// Cálculo y puntos de control, en MiB.
const PEQUENO_RESERVAS: f64 = 350.0;
/// Milisegundos por token al contestar.
const PEQUENO_MS: f64 = 12.0;
/// Tokens por segundo al leer.
const PEQUENO_LEE: f64 = 1500.0;
/// La conversación que lleva en un Mac de 8 GB, y en los demás.
const PEQUENO_CONTEXTO: (u32, u32) = (16 * K, 32 * K);

// El grande en `llama-server` con parte de los expertos en el disco: los M1 y M2 de 16 GB. Medido en el M5 Pro con 4430 MiB para
// expertos: 34,7 tokens/s y 24,6 MiB leídos por token.
/// Lo que ocupa de más con esa caché, en MiB.
const A_TROZOS_DE_MAS: f64 = 1024.0;
/// MiB que lee por token por cada MiB de expertos y por la parte que falta al cuadrado.
const A_TROZOS_LEE: f64 = 0.009;
/// Milisegundos que añade cada MiB leído, en aquel disco.
const A_TROZOS_MS: f64 = 0.626;
/// Lo que da [`Ritmo::medir`] en aquel Mac.
const RITMO_M5_PRO: Ritmo = Ritmo {
    disco: 6000.0,
    memoria: 60_000.0,
};
/// Unas diez palabras por segundo: razonando antes de contestar, con menos se hace esperar.
const RAZONANDO: f64 = 14.0;

/// Milisegundos por token en un M5 Pro de 16 núcleos con todo en memoria (de 93,4 y 74,5 tokens/s).
const SPLASH_MS: f64 = 7.7;
const LLAMA_MS: f64 = 13.4;
/// Lo que se añade en cuanto falta algún experto, también por la GPU: cada paso se para a ver cuáles hay que traer.
const PASOS_MS: f64 = 4.2;
/// Milisegundos por MiB de expertos y por la parte que falta al cuadrado. Con lo anterior, da lo medido en un M5 Pro con el
/// 65 % en memoria (81 tokens/s) y lo más bajo de lo que publica Splash 1.9.2 de un M4 de 16 GB. Con el 20 % se queda corto
/// a propósito (64, y se midieron 79 con la 1.9.2): el disco de aquel Mac es de los rápidos.
const DISCO_MS: f64 = 0.0006;
/// Por debajo de esto contesta más despacio de lo que se tarda en leerlo.
pub const VELOCIDAD_MINIMA: f64 = 10.0;
/// Lo que tiene que ganar una calidad más ligera para que cambiar a ella se note.
const SE_NOTA: f64 = 1.15;

/// Tokens por segundo al leer una conversación nueva, con 16 núcleos: Splash en un M5 Pro (209.000 en 124 s) y en un M4, por lo que
/// publica de uno de 10 (4.000 en 8,4 s), y `llama-server` en el M5 Pro (108.000 en 190 s).
const LEE_M5: f64 = 1680.0;
const LEE_M4: f64 = 770.0;
const LEE_LLAMA: f64 = 568.0;
/// Lo que escribe un M5 Pro con la conversación llena hasta ahí, en partes de lo que escribe con ella corta. Medido hasta 419.000 tokens.
const AL_LLENARSE: [(f64, f64); 4] = [(0.0, 1.0), (108e3, 0.87), (209e3, 0.44), (419e3, 0.30)];
/// Una charla sigue ligera mientras al contestar no baje de estos tokens por segundo.
pub const LIGERA: f64 = 40.0;
/// Y, aunque no baje, como mucho hasta estos tokens.
pub const CHARLA_LARGA: u32 = 200_000;
/// En un Mac que ya escribe por debajo con la charla corta, o si lo leído no se guarda en el disco, mientras releerla entera no pase de
/// estos segundos.
const RELEER_S: f64 = 60.0;
/// Resumir antes que esto la dejaría sin lo que se acaba de decir: solo sus órdenes y sus herramientas son unos 4.000.
const CHARLA_MINIMA: u32 = 20 * K;
/// En `llama-server`, lo más que se le hace leer de una vez.
const LLAMA_LEER_S: f64 = 600.0;
/// Desde aquí la conversación más larga que se ofrece se lee en menos de diez minutos.
const LEE_DE_SOBRA: f64 = 900.0;

/// Lo último que se quita antes de rendirse, en MiB: más expertos se quedan en el disco.
const RECORTE: u32 = 2048;
/// El contexto con el que se entra en un hueco justo, y de cuánto en cuánto se le quita memoria a Splash, en MiB.
const CONTEXTO_CORTO: u32 = 32 * K;
const TRAMO: f64 = 128.0;
/// Un escalón que libera menos que esto no arregla nada.
const ESCALON_MINIMO: f64 = 300.0;

/// Quién sirve el modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motor {
    /// Splash con el borrador DFlash2.
    Splash,
    /// `llama-server` con el adelanto de palabras del propio modelo (MTP).
    Llama,
}

/// Ningún motor sirve: el macOS de este Mac es anterior al que piden. La app se abre desde el 13.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinMotor {
    /// El que hace falta.
    pub minimo: VersionMac,
    /// El que tiene.
    pub tiene: VersionMac,
}

/// ¿Tiene chip y memoria para Splash, sin mirar su macOS?
fn da_para_splash(equipo: &MachineFacts) -> bool {
    equipo.generation().is_some_and(|g| g >= GENERACION_SPLASH)
        && equipo.ram_gib >= MINIMA_SPLASH_GIB
}

/// El motor que le toca a este Mac. Por memoria no se queda fuera ninguno: donde no cabe el modelo grande va el pequeño.
///
/// # Errors
/// Si no hay ninguno, con el motivo.
pub fn motor(equipo: &MachineFacts) -> Result<Motor, SinMotor> {
    let de = |minimo| equipo.macos.is_none_or(|v| v >= minimo);
    if da_para_splash(equipo) && de(MIN_SPLASH) {
        Ok(Motor::Splash)
    } else if de(MIN_LLAMA_SERVER) {
        Ok(Motor::Llama)
    } else {
        Err(SinMotor {
            minimo: MIN_LLAMA_SERVER,
            tiene: equipo.macos.unwrap_or(MIN_LLAMA_SERVER),
        })
    }
}

/// Lo que ocupan en memoria los expertos del grande cuando no caben todos y `llama-server` lee del disco los demás, en MiB. Solo con
/// las calidades más ligeras y en los Mac de 16 y 18 GB.
#[must_use]
pub fn a_trozos(equipo: &MachineFacts, a: &Ajuste) -> Option<u32> {
    let suyo = a.motor == Motor::Llama
        && (Calidad::RESPALDO..=Calidad::LIGERA).contains(&a.calidad)
        && (MINIMA_SPLASH_GIB..HOLGADO_GIB).contains(&equipo.ram_gib);
    let q = a.calidad.datos();
    let fijo = mib(q.resto + q.expertos_mtp) + contexto_llama(a.contexto) + LLAMA_RESERVAS;
    let sitio = tope(equipo) - fijo - A_TROZOS_DE_MAS;
    (suyo && sitio < mib(q.expertos) && sitio > 0.0).then_some(sitio as u32)
}

/// Las del grande que podrían ir bien donde solo midiendo se sabe, de mejor a peor.
fn dudosas(equipo: &MachineFacts) -> impl Iterator<Item = Ajuste> {
    let llama = motor(equipo) == Ok(Motor::Llama);
    [Calidad::LIGERA, Calidad::RESPALDO]
        .into_iter()
        .filter(move |_| llama)
        .map(move |calidad| Ajuste::con(equipo, Motor::Llama, calidad))
        .filter(move |a| a_trozos(equipo, a).is_some())
}

/// El grande, en los Mac en los que solo midiéndolos se sabe si irá bien. Mientras no se sepa, lo suyo es el pequeño.
#[must_use]
pub fn quiza(equipo: &MachineFacts) -> Option<Ajuste> {
    dudosas(equipo).next()
}

/// La mejor del grande que irá bien en un Mac de esos, según lo medido.
#[must_use]
pub fn la_que_ira_bien(equipo: &MachineFacts, ritmo: &Ritmo) -> Option<Ajuste> {
    dudosas(equipo).find(|a| a_ese_ritmo(equipo, a, ritmo) >= RAZONANDO)
}

/// Tokens por segundo que se esperan de ese ajuste en un Mac con ese ritmo.
fn a_ese_ritmo(equipo: &MachineFacts, a: &Ajuste, ritmo: &Ritmo) -> f64 {
    let expertos = mib(a.calidad.datos().expertos);
    let falta = 1.0 - f64::from(a_trozos(equipo, a).unwrap_or(u32::MAX)).min(expertos) / expertos;
    let lee = falta.powi(2) * expertos * A_TROZOS_LEE;
    // Manda lo que vaya más justo: la GPU o la memoria.
    let calcula = LLAMA_MS * (1.0 / potencia(equipo)).max(RITMO_M5_PRO.memoria / ritmo.memoria);
    1000.0 / (calcula + lee * A_TROZOS_MS * RITMO_M5_PRO.disco / ritmo.disco)
}

/// Los tokens por segundo por debajo de los que ese ajuste no vale.
#[must_use]
pub fn minima(equipo: &MachineFacts, a: &Ajuste) -> f64 {
    if a_trozos(equipo, a).is_some() {
        RAZONANDO
    } else {
        VELOCIDAD_MINIMA
    }
}

fn contexto_llama(contexto: u32) -> f64 {
    f64::from(contexto) / f64::from(K) * LLAMA_CONTEXTO_POR_K
}

/// El grande con todo en memoria, en MiB.
fn llama_entero(calidad: Calidad, contexto: u32) -> f64 {
    let q = calidad.datos();
    mib(q.resto + q.expertos + q.expertos_mtp) + contexto_llama(contexto) + LLAMA_RESERVAS
}

/// El macOS con el que este Mac pasaría del modelo pequeño al grande. Nada, si ya lleva el grande o ni así podría.
#[must_use]
pub fn con_otro_macos(equipo: &MachineFacts) -> Option<VersionMac> {
    let viejo = equipo.macos.is_some_and(|v| v < MIN_SPLASH);
    let con_el_pequeno = || recomendado(equipo, Motor::Llama).calidad == Calidad::PEQUENA;
    (viejo && da_para_splash(equipo) && con_el_pequeno()).then_some(MIN_SPLASH)
}

/// Un archivo publicado.
#[derive(Debug, Deserialize)]
pub struct Archivo {
    /// Con qué nombre se guarda.
    pub archivo: String,
    /// De dónde se baja, si no es con ese nombre y de su repositorio.
    pub sitio: Option<String>,
    /// Tamaño exacto.
    pub bytes: u64,
    /// SHA-256 en hexadecimal.
    pub sha256: String,
    /// Otros sitios con ese mismo archivo, por si un día lo quitan del suyo. Lo que venga de ellos se comprueba igual.
    #[serde(default)]
    pub espejos: Vec<String>,
    /// Otros archivos que valen en su lugar si ya están en el Mac: el mismo contenido, con más bits.
    #[serde(default)]
    pub tambien: Vec<Otro>,
}

/// Un archivo del que solo hace falta saber cuál es.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Otro {
    /// Tamaño exacto.
    pub bytes: u64,
    /// SHA-256 en hexadecimal.
    pub sha256: String,
}

/// Una cuantización del modelo, con lo que pesa cada parte en bytes.
#[derive(Debug, Deserialize)]
pub struct Cuantizacion {
    /// Nombre técnico, como en los archivos.
    pub sigla: String,
    /// Repositorio de Hugging Face.
    pub repo: String,
    /// Revisión.
    pub revision: String,
    /// Carpeta en la que se guarda: la que le pondría la persona al bajarlo por su cuenta.
    pub carpeta: String,
    /// No se recomienda: está por si un día quitan las otras, y para quien ya la tenga.
    pub reserva: bool,
    /// Sus archivos: en el grande, el modelo y la tabla de palabras; en el pequeño, uno solo.
    pub trozos: Vec<Archivo>,
    /// Expertos que Splash puede dejar en el disco.
    pub expertos: u64,
    /// Expertos del bloque que adelanta palabras.
    pub expertos_mtp: u64,
    /// Tabla de palabras, que los dos motores leen del disco.
    pub tabla: u64,
    /// Lo que siempre está en memoria.
    pub resto: u64,
}

/// Un modelo.
#[derive(Debug, Deserialize)]
pub struct Pesos {
    /// Cómo se llama.
    pub nombre: String,
    /// De qué día es la revisión de las que se recomiendan.
    #[serde(default)]
    pub version: String,
    /// Las que se ofrecen, de menos a más calidad.
    pub cuantizaciones: Vec<Cuantizacion>,
}

/// El borrador DFlash2.
#[derive(Debug, Deserialize)]
pub struct Borrador {
    /// Repositorio de Hugging Face.
    pub repo: String,
    /// Revisión.
    pub revision: String,
    /// De qué día es.
    pub version: String,
    /// Configuración y pesos.
    pub piezas: Vec<Archivo>,
}

/// Todo lo que publica cada repositorio.
#[derive(Debug, Deserialize)]
pub struct Catalogo {
    /// El modelo.
    pub pesos: Pesos,
    /// Su borrador.
    pub borrador: Borrador,
    /// El pequeño, con una sola cuantización.
    pub pequeno: Pesos,
}

/// Lo que se puede descargar.
pub static CATALOGO: LazyLock<Catalogo> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../datos/modelos.json"))
        .expect("modelos.json lo genera scripts/modelos.py")
});

/// Una de las cuantizaciones del modelo grande o, por debajo de todas, el pequeño; mayor es mejor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Calidad(usize);

impl Calidad {
    /// El modelo pequeño.
    pub const PEQUENA: Self = Self(0);
    /// La que menos ocupa del grande, que solo está de reserva.
    const RESPALDO: Self = Self(1);
    /// La más ligera de las que se recomiendan.
    const LIGERA: Self = Self(4);
    /// La mejor que se da de serie. Las de más bits se pueden elegir, pero nadie ha medido todavía cómo escriben.
    const MEJOR: Self = Self(8);

    /// Las del modelo grande, de menos a más.
    pub fn todas() -> impl DoubleEndedIterator<Item = Self> {
        (1..=CATALOGO.pesos.cuantizaciones.len()).map(Self)
    }

    /// Las que se recomiendan: una sola compresión, de menos a más.
    fn principales() -> impl DoubleEndedIterator<Item = Self> {
        Self::todas().filter(|c| !c.datos().reserva)
    }

    /// Todas y, delante, el pequeño.
    pub fn con_la_pequena() -> impl DoubleEndedIterator<Item = Self> {
        std::iter::once(Self::PEQUENA).chain(Self::todas())
    }

    /// La que se llama así («AD-IQ2_XS»).
    pub fn de(sigla: &str) -> Option<Self> {
        Self::con_la_pequena().find(|c| c.datos().sigla == sigla)
    }

    /// De dónde sale.
    pub fn pesos(self) -> &'static Pesos {
        if self == Self::PEQUENA {
            &CATALOGO.pequeno
        } else {
            &CATALOGO.pesos
        }
    }

    /// Sus archivos y lo que pesan.
    pub fn datos(self) -> &'static Cuantizacion {
        &self.pesos().cuantizaciones[self.0.saturating_sub(1)]
    }
}

/// Con qué se sirve el modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ajuste {
    /// Motor.
    pub motor: Motor,
    /// Cuantización.
    pub calidad: Calidad,
    /// Contexto en tokens.
    pub contexto: u32,
    /// Memoria que se le quita al motor porque este Mac iba justo, en MiB.
    pub recorte: u32,
}

impl Ajuste {
    /// Esa calidad con lo que le toca en este Mac. El pequeño va siempre con `llama-server`.
    #[must_use]
    pub fn con(equipo: &MachineFacts, motor: Motor, calidad: Calidad) -> Self {
        let motor = if calidad == Calidad::PEQUENA {
            Motor::Llama
        } else {
            motor
        };
        Self {
            motor,
            calidad,
            contexto: contexto_de_serie(equipo, motor, calidad),
            recorte: 0,
        }
    }
}

/// Qué esperar de un ajuste.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimacion {
    /// Memoria del motor, en MiB. En Splash, también su tope.
    pub memoria: u32,
    /// Parte de los expertos que cabe en memoria, de 0 a 1.
    pub en_memoria: f64,
    /// Tokens por segundo al contestar.
    pub velocidad: f64,
    /// Está probado en un Mac como este; si no, es una cuenta.
    pub medido: bool,
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / MIB as f64
}

/// Tope del motor en este Mac, en MiB.
fn tope(equipo: &MachineFacts) -> f64 {
    (equipo.ram_gib * PARTE * 1024.0).floor()
}

/// Lo que ocupa el contexto en Splash, en MiB.
fn contexto_splash(contexto: u32) -> f64 {
    let k = |tokens: u32| f64::from(tokens) / f64::from(K);
    k(contexto.min(CONTEXTO_EN_MEMORIA)) * CONTEXTO_POR_K
        + k(contexto.saturating_sub(CONTEXTO_EN_MEMORIA)) * CONTEXTO_LEJOS_POR_K
}

/// Cuánto rinde la GPU frente a la de un M5 Pro de 16 núcleos.
fn potencia(equipo: &MachineFacts) -> f64 {
    let por_nucleo = match equipo.generation() {
        None | Some(0 | 1) => 0.45,
        Some(2) => 0.55,
        Some(3) => 0.65,
        Some(4) => 0.74,
        Some(_) => 1.0,
    };
    f64::from(equipo.gpu_cores.unwrap_or(8)) / 16.0 * por_nucleo
}

/// Lo probado: motor, calidad y contexto, en un M5 Pro de 16 núcleos y 24 GB.
fn probado(equipo: &MachineFacts, a: &Ajuste) -> bool {
    let igual = equipo.generation() == Some(5)
        && equipo.gpu_cores == Some(16)
        && (23.0..25.0).contains(&equipo.ram_gib);
    let contextos: &[u32] = match a.motor {
        Motor::Splash => &[32 * K, 128 * K, 256 * K],
        Motor::Llama => &[128 * K],
    };
    igual
        && a.recorte == 0
        && a.calidad.datos().sigla == "AD-IQ2_XS"
        && contextos.contains(&a.contexto)
}

/// Memoria y velocidad que se esperan de un ajuste en este Mac.
pub fn estimar(equipo: &MachineFacts, a: &Ajuste) -> Estimacion {
    let q = a.calidad.datos();
    let (memoria, en_memoria, ms) = match a.motor {
        Motor::Splash => {
            let (fijo, presupuesto) = reparto(equipo, a);
            let parte = ((presupuesto - fijo) / mib(q.expertos)).clamp(0.0, 1.0);
            let ms = splash_ms(equipo, parte, mib(q.expertos));
            (presupuesto, parte, ms)
        }
        Motor::Llama if a.calidad == Calidad::PEQUENA => {
            let contexto = f64::from(a.contexto) / f64::from(K) * PEQUENO_CONTEXTO_POR_K;
            let memoria = mib(q.resto) + contexto + PEQUENO_RESERVAS;
            (memoria, 1.0, PEQUENO_MS / potencia(equipo))
        }
        Motor::Llama if let Some(cache) = a_trozos(equipo, a) => {
            let parte = f64::from(cache) / mib(q.expertos);
            let ms = 1000.0 / a_ese_ritmo(equipo, a, &RITMO_M5_PRO);
            (tope(equipo), parte, ms)
        }
        Motor::Llama => {
            let memoria = llama_entero(a.calidad, a.contexto);
            (memoria, 1.0, LLAMA_MS / potencia(equipo))
        }
    };
    Estimacion {
        memoria: memoria.ceil() as u32,
        en_memoria,
        velocidad: 1000.0 / ms,
        medido: probado(equipo, a),
    }
}

/// Lo que tarda Splash en cada token, en milisegundos, con esa parte de los expertos en memoria.
fn splash_ms(equipo: &MachineFacts, parte: f64, expertos: f64) -> f64 {
    let pasos = if parte < 1.0 { PASOS_MS } else { 0.0 };
    (SPLASH_MS + pasos) / potencia(equipo) + (1.0 - parte).powi(2) * expertos * DISCO_MS
}

/// Lo que Splash ocupa sin expertos y su tope con este ajuste, en MiB. Pedir menos contexto o menos
/// calidad que lo de serie baja también el tope: si no, Splash llenaría el hueco con más expertos.
fn reparto(equipo: &MachineFacts, a: &Ajuste) -> (f64, f64) {
    let q = a.calidad.datos();
    let contexto = contexto_splash(a.contexto);
    let fijo = mib(q.resto) + BORRADOR + RESERVAS + contexto;
    let serie = contexto_de_serie(equipo, Motor::Splash, a.calidad);
    let (mejor, parte) = calidad_comoda(equipo, serie);
    let menos_contexto = (contexto_splash(serie) - contexto).max(0.0);
    let menos_calidad = if a.calidad < mejor && !q.reserva {
        parte * (mib(mejor.datos().expertos) - mib(q.expertos))
    } else {
        0.0
    };
    let presupuesto = tope(equipo) - menos_contexto - menos_calidad - f64::from(a.recorte);
    (fijo, presupuesto.min(fijo + mib(q.expertos)).floor())
}

/// Qué parte de los expertos le cabe a Splash con el tope de este Mac.
fn en_memoria(equipo: &MachineFacts, calidad: Calidad, contexto: u32) -> f64 {
    let q = calidad.datos();
    let fijo = mib(q.resto) + BORRADOR + RESERVAS + contexto_splash(contexto);
    ((tope(equipo) - fijo) / mib(q.expertos)).clamp(0.0, 1.0)
}

/// El contexto con el que arranca Splash cuando no puede apartar nada en el disco, con ese tope en MiB.
#[must_use]
pub fn sin_disco(a: &Ajuste, tope: u32) -> u32 {
    let q = a.calidad.datos();
    let fijo = mib(q.resto) + BORRADOR + RESERVAS + mib(q.expertos) * EXPERTOS_SIN_DISCO;
    let caben = ((f64::from(tope) - fijo) / CONTEXTO_POR_K).max(1.0) as u32 * K;
    a.contexto.min(SIN_DISCO).min(caben)
}

/// La mejor de las recomendadas con bastantes expertos en memoria, y qué parte cabe.
fn calidad_comoda(equipo: &MachineFacts, contexto: u32) -> (Calidad, f64) {
    let parte = |c| en_memoria(equipo, c, contexto);
    Calidad::principales()
        .rev()
        .filter(|c| *c <= Calidad::MEJOR)
        .map(|c| (c, parte(c)))
        .find(|(_, p)| *p >= EXPERTOS_COMODOS)
        .unwrap_or_else(|| (Calidad::LIGERA, parte(Calidad::LIGERA)))
}

/// Contexto de serie: 256K donde quepan, y más donde sobre. En Splash, de 64K a 256K solo se van 136 MiB, porque lo demás va al disco, y
/// está probado hasta 419.000 tokens que encuentra lo que se le dijo al principio. En `llama-server` todo es memoria y se lee despacio:
/// lo que quepa y lea en diez minutos.
fn contexto_de_serie(equipo: &MachineFacts, motor: Motor, calidad: Calidad) -> u32 {
    let lee = lectura(equipo, motor, calidad);
    match motor {
        Motor::Llama if calidad == Calidad::PEQUENA => {
            let (justo, holgado) = PEQUENO_CONTEXTO;
            if equipo.ram_gib < MINIMA_SPLASH_GIB {
                justo
            } else {
                holgado
            }
        }
        Motor::Splash => {
            let de_sobra = equipo.ram_gib >= DE_SOBRA_GIB && equipo.gpu_cores >= Some(14);
            let largo = de_sobra && lee >= LEE_DE_SOBRA;
            [512 * K, 256 * K, 128 * K, 64 * K]
                .into_iter()
                .filter(|c| largo || *c < 512 * K)
                .find(|c| en_memoria(equipo, calidad, *c) >= EXPERTOS_MINIMOS)
                .unwrap_or(32 * K)
        }
        Motor::Llama if equipo.ram_gib < HOLGADO_GIB => 32 * K,
        Motor::Llama => {
            let cabe = |c: u32| llama_entero(calidad, c) <= tope(equipo);
            let a_tiempo = |c: u32| c <= 64 * K || f64::from(c) <= lee * LLAMA_LEER_S;
            [256 * K, 128 * K, 64 * K]
                .into_iter()
                .find(|c| a_tiempo(*c) && cabe(*c))
                .unwrap_or(32 * K)
        }
    }
}

/// Tokens por segundo al leer una conversación nueva.
fn lectura(equipo: &MachineFacts, motor: Motor, calidad: Calidad) -> f64 {
    if calidad == Calidad::PEQUENA {
        return PEQUENO_LEE * potencia(equipo);
    }
    let nucleos = f64::from(equipo.gpu_cores.unwrap_or(8)) / 16.0;
    match (motor, equipo.generation()) {
        (Motor::Llama, _) => LEE_LLAMA * potencia(equipo),
        (Motor::Splash, Some(5..)) => LEE_M5 * nucleos,
        (Motor::Splash, Some(4)) => LEE_M4 * nucleos,
        (Motor::Splash, _) => LEE_M4 * nucleos * 0.65 / 0.74,
    }
}

/// Hasta cuántos tokens sigue ligera una charla en este Mac. Caben más, y una tarea que lo necesite puede usarlos: de ahí en adelante,
/// lo normal es resumir.
#[must_use]
pub fn ligera(equipo: &MachineFacts, a: &Ajuste) -> u32 {
    let corta = estimar(equipo, a).velocidad;
    let releer = if corta < LIGERA || a.motor == Motor::Llama {
        lectura(equipo, a.motor, a.calidad) * RELEER_S
    } else {
        f64::from(CHARLA_LARGA)
    };
    // El que ya escribe por debajo con la charla corta no tiene un punto en el que empiece a pesar por eso.
    let escribir = if corta < LIGERA {
        f64::INFINITY
    } else {
        let parte = LIGERA / corta;
        AL_LLENARSE
            .windows(2)
            .find(|t| t[1].1 <= parte)
            .map_or(f64::INFINITY, |t| {
                let [(desde, antes), (hasta, luego)] = [t[0], t[1]];
                desde + (hasta - desde) * (antes - parte) / (antes - luego)
            })
    };
    (releer.min(escribir) as u32).max(CHARLA_MINIMA)
}

/// Lo que se instala si la persona no elige nada: el grande donde vaya bien y, si no, el pequeño.
pub fn recomendado(equipo: &MachineFacts, motor: Motor) -> Ajuste {
    let con = |calidad| Ajuste::con(equipo, motor, calidad);
    let va_bien = |a: &Ajuste| motivo(equipo, a).is_none();
    let grande = match motor {
        Motor::Splash => {
            let contexto = con(Calidad::LIGERA).contexto;
            Some(con(calidad_comoda(equipo, contexto).0)).filter(va_bien)
        }
        Motor::Llama => {
            let caben: Vec<Ajuste> = Calidad::principales()
                .rev()
                .filter(|c| *c <= Calidad::MEJOR)
                .map(con)
                .filter(|a| a_trozos(equipo, a).is_none() && va_bien(a))
                .collect();
            // Más bits, pero no a cambio de recordar muy poco.
            let recuerda = |k: u32| caben.iter().find(|a| a.contexto >= k * K);
            recuerda(128).or_else(|| recuerda(0)).copied()
        }
    };
    grande.unwrap_or_else(|| con(Calidad::PEQUENA))
}

/// Por qué algo no se puede elegir en este Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// No deja memoria para lo demás.
    Memoria,
    /// Contestaría más despacio de lo que se lee.
    Lenta,
}

impl Motivo {
    /// Explicación para la persona.
    pub fn mensaje(self) -> &'static str {
        match self {
            Self::Memoria => "No cabe en la memoria de este Mac",
            Self::Lenta => "Iría demasiado lento en este Mac",
        }
    }
}

/// Lo que impide usar un ajuste, si algo lo impide.
pub fn motivo(equipo: &MachineFacts, a: &Ajuste) -> Option<Motivo> {
    let e = estimar(equipo, a);
    if f64::from(e.memoria) > tope(equipo) || e.en_memoria < EXPERTOS_MINIMOS {
        Some(Motivo::Memoria)
    } else {
        // Donde lee del disco no basta con una cuenta para negárselo a quien lo quiera.
        let lenta = a_trozos(equipo, a).is_none() && e.velocidad < VELOCIDAD_MINIMA;
        lenta.then_some(Motivo::Lenta)
    }
}

/// Nombre de una calidad para quien no quiere saber de siglas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nivel {
    /// El otro modelo, el de los Mac donde no va el grande.
    Pequeno,
    /// Y el grande, donde lo de serie es el pequeño.
    Grande,
    /// La que menos ocupa.
    Ligero,
    /// La que va mejor en conjunto.
    Equilibrado,
    /// Acierta más y va más despacio.
    Mejor,
}

impl Nivel {
    /// Nombre visible.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Pequeno => t!("Pequeño"),
            Self::Grande => t!("Grande"),
            Self::Ligero => t!("Ligero"),
            Self::Equilibrado => t!("Equilibrado"),
            Self::Mejor => t!("Mejor"),
        }
    }
}

/// Una calidad, tal como se ofrece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opcion {
    /// Con qué se serviría.
    pub ajuste: Ajuste,
    /// Qué esperar.
    pub estimacion: Estimacion,
    /// Su nombre sencillo, si es una de las tres que se enseñan de entrada.
    pub nivel: Option<Nivel>,
    /// Es la de serie.
    pub recomendada: bool,
    /// Por qué no se puede elegir.
    pub motivo: Option<Motivo>,
}

/// El pequeño y todas las calidades del grande, con ese contexto o el más largo que lleven.
pub fn calidades(equipo: &MachineFacts, motor: Motor, contexto: u32) -> Vec<Opcion> {
    let serie = recomendado(equipo, motor).calidad;
    let menor = Calidad::principales().rfind(|c| *c < serie);
    let mayor = Calidad::principales().find(|c| *c > serie);
    let opcion = |calidad: Calidad| {
        let suyo = Ajuste::con(equipo, motor, calidad);
        let ajuste = Ajuste {
            contexto: if calidad == Calidad::PEQUENA {
                contexto.min(suyo.contexto)
            } else {
                contexto
            },
            ..suyo
        };
        // En un Mac justo lo de serie ya es lo más ligero del grande, y así se llama. El pequeño es otro modelo.
        let nivel = match calidad {
            Calidad::PEQUENA => Some(Nivel::Pequeno).filter(|_| serie == calidad),
            _ if serie == Calidad::PEQUENA => {
                (quiza(equipo).map(|a| a.calidad) == Some(calidad)).then_some(Nivel::Grande)
            }
            Calidad::LIGERA if serie == calidad => Some(Nivel::Ligero),
            _ if serie == calidad => Some(Nivel::Equilibrado),
            _ if menor == Some(calidad) => Some(Nivel::Ligero),
            _ if mayor == Some(calidad) => Some(Nivel::Mejor),
            _ => None,
        };
        Opcion {
            ajuste,
            estimacion: estimar(equipo, &ajuste),
            nivel,
            recomendada: serie == calidad,
            motivo: motivo(equipo, &ajuste),
        }
    };
    Calidad::con_la_pequena().map(opcion).collect()
}

/// Los contextos que se ofrecen con esa calidad.
pub fn contextos(equipo: &MachineFacts, motor: Motor, calidad: Calidad) -> Vec<Opcion> {
    CONTEXTOS
        .into_iter()
        .map(|contexto| {
            let ajuste = Ajuste {
                motor,
                calidad,
                contexto,
                recorte: 0,
            };
            Opcion {
                ajuste,
                estimacion: estimar(equipo, &ajuste),
                nivel: None,
                recomendada: contexto == contexto_de_serie(equipo, motor, calidad),
                motivo: motivo(equipo, &ajuste),
            }
        })
        .collect()
}

/// Un tipo de Mac y lo que lleva.
#[derive(Clone, Debug, PartialEq)]
pub struct CadaMac {
    /// Cuál, dicho para la persona.
    pub cual: &'static str,
    /// Con qué va.
    pub ajuste: Ajuste,
    /// El que llevará si al medirlo se ve que va bien.
    pub quiza: Option<Ajuste>,
    /// Lo que se descarga, en bytes.
    pub bytes: u64,
    /// Es como este.
    pub este: bool,
}

/// Qué lleva cada Mac. Sale de las mismas cuentas con las que se elige: las de este o, en las demás filas, las del más justo de cada
/// una con su macOS al día.
#[must_use]
pub fn cada_mac(este: &MachineFacts) -> Vec<CadaMac> {
    let chip = |g: u32| este.generation().is_some_and(|suya| suya >= g);
    let entre = |desde: f64, hasta: f64| (desde..hasta).contains(&este.ram_gib);
    let filas = [
        (
            t!("8 GB"),
            "Apple M1",
            7,
            8.0,
            entre(0.0, MINIMA_SPLASH_GIB),
        ),
        (
            t!("16 GB, con M1 o M2"),
            "Apple M1",
            7,
            16.0,
            entre(MINIMA_SPLASH_GIB, HOLGADO_GIB) && !chip(GENERACION_SPLASH),
        ),
        (
            t!("16 o 18 GB, con M3 o posterior"),
            "Apple M3",
            8,
            16.0,
            entre(MINIMA_SPLASH_GIB, HOLGADO_GIB) && chip(GENERACION_SPLASH),
        ),
        (
            t!("24 GB, con M2"),
            "Apple M2",
            8,
            24.0,
            entre(HOLGADO_GIB, DE_SOBRA_GIB) && !chip(GENERACION_SPLASH),
        ),
        (
            t!("24 GB, con M3 o posterior"),
            "Apple M3",
            8,
            24.0,
            entre(HOLGADO_GIB, DE_SOBRA_GIB) && chip(GENERACION_SPLASH),
        ),
        (
            t!("32 GB o más"),
            "Apple M4",
            8,
            32.0,
            entre(DE_SOBRA_GIB, f64::INFINITY),
        ),
    ];
    filas
        .into_iter()
        .map(|(cual, chip, gpu, ram_gib, es_este)| {
            let equipo = if es_este {
                este.clone()
            } else {
                MachineFacts {
                    ram_gib,
                    arm64: true,
                    chip: Some(chip.to_owned()),
                    disk_free_gib: None,
                    gpu_cores: Some(gpu),
                    macos: None,
                }
            };
            let ajuste = recomendado(&equipo, motor(&equipo).unwrap_or(Motor::Llama));
            let bytes = ajuste.calidad.datos().trozos.iter().map(|t| t.bytes).sum();
            CadaMac {
                cual,
                ajuste,
                quiza: quiza(&equipo),
                bytes,
                este: es_este,
            }
        })
        .collect()
}

/// El siguiente ajuste que ocupa menos. En Splash, primero menos expertos en memoria: la conversación larga va al disco, y acortarla quita
/// mucho y no libera casi nada. Después, una calidad más ligera que ya esté en el disco, y lo último menos contexto. En `llama-server`,
/// donde todo es memoria, al revés. Si ni así, el pequeño. `None` si no queda nada que quitar.
pub fn escalon(equipo: &MachineFacts, a: &Ajuste, en_disco: &[Calidad]) -> Option<Ajuste> {
    let ahora = f64::from(estimar(equipo, a).memoria);
    let menos_contexto = CONTEXTOS
        .into_iter()
        .rev()
        .filter(|c| *c < a.contexto)
        .map(|contexto| Ajuste { contexto, ..*a });
    let menos_calidad = Calidad::todas()
        .rev()
        .filter(|c| *c < a.calidad && en_disco.contains(c))
        .map(|calidad| Ajuste { calidad, ..*a });
    let recorte = (a.motor == Motor::Splash && a.recorte == 0).then_some(Ajuste {
        recorte: RECORTE,
        ..*a
    });
    let pequeno = (a.calidad != Calidad::PEQUENA && en_disco.contains(&Calidad::PEQUENA))
        .then(|| Ajuste::con(equipo, a.motor, Calidad::PEQUENA));
    let vale = |nuevo: &Ajuste| {
        let e = estimar(equipo, nuevo);
        ahora - f64::from(e.memoria) >= ESCALON_MINIMO && e.en_memoria >= EXPERTOS_MINIMOS
    };
    let mut recorte = recorte.into_iter();
    let mut menos_contexto = menos_contexto;
    let mut menos_calidad = menos_calidad;
    let del_mismo = match a.motor {
        Motor::Splash => recorte
            .find(vale)
            .or_else(|| menos_calidad.find(vale))
            .or_else(|| menos_contexto.find(vale)),
        Motor::Llama => menos_contexto
            .find(vale)
            .or_else(|| menos_calidad.find(vale)),
    };
    del_mismo.or_else(|| pequeno.filter(vale))
}

/// La mejor calidad por debajo de esa que contestaría bastante más deprisa; si no hay ninguna del grande, el pequeño. `None` si ya
/// es ese, o si tampoco lo haría.
#[must_use]
pub fn mas_rapida(equipo: &MachineFacts, a: &Ajuste) -> Option<Ajuste> {
    let ahora = estimar(equipo, a).velocidad;
    Calidad::con_la_pequena()
        .rev()
        .filter(|c| *c < a.calidad)
        .map(|calidad| match calidad {
            Calidad::PEQUENA => Ajuste::con(equipo, a.motor, calidad),
            _ => Ajuste { calidad, ..*a },
        })
        .find(|n| motivo(equipo, n).is_none() && estimar(equipo, n).velocidad >= ahora * SE_NOTA)
}

/// El mismo modelo con la misma calidad en `mib` de memoria: con menos contexto y, en Splash, leyendo del disco los
/// expertos que no quepan. `None` si ni así.
#[must_use]
pub fn con_tope(equipo: &MachineFacts, a: &Ajuste, mib: f64) -> Option<Ajuste> {
    let ocupa = |a: &Ajuste| f64::from(estimar(equipo, a).memoria);
    if ocupa(a) <= mib {
        return Some(*a);
    }
    let corto = Ajuste {
        contexto: a.contexto.min(CONTEXTO_CORTO),
        ..*a
    };
    // En Splash la conversación larga va al disco y conservarla cuesta poco: primero se prueba a dejar allí más expertos.
    let recortado = |a: &Ajuste| Ajuste {
        recorte: a.recorte + ((ocupa(a) - mib).max(0.0) / TRAMO).ceil() as u32 * TRAMO as u32,
        ..*a
    };
    let caminos = match a.motor {
        Motor::Splash => vec![recortado(a), recortado(&corto)],
        Motor::Llama => vec![corto],
    };
    caminos
        .into_iter()
        .find(|n| ocupa(n) <= mib && motivo(equipo, n).is_none())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// La que se midió en un M5 Pro de 24 GB.
    fn tres_bits() -> Calidad {
        Calidad::de("IQ3_XXS").expect("está")
    }

    /// Un Mac con macOS 27.
    pub(crate) fn mac(chip: &str, gpu: u32, ram_gib: f64) -> MachineFacts {
        MachineFacts {
            ram_gib,
            arm64: chip.starts_with("Apple"),
            chip: Some(chip.to_owned()),
            disk_free_gib: None,
            gpu_cores: Some(gpu),
            macos: Some(VersionMac::nueva(27, 0, 0)),
        }
    }

    fn sigla(equipo: &MachineFacts, motor: Motor) -> &'static str {
        recomendado(equipo, motor).calidad.datos().sigla.as_str()
    }

    /// El mismo modelo y la misma calidad en el hueco que haya: menos memoria, algo más despacio.
    #[test]
    fn en_un_hueco_justo_cabe_con_menos_expertos_en_memoria() {
        let equipo = mac("Apple M5 Pro", 16, 24.0);
        let entero = recomendado(&equipo, Motor::Splash);
        assert_eq!(con_tope(&equipo, &entero, 14.0 * 1024.0), Some(entero));
        let mut antes = estimar(&equipo, &entero).velocidad + 1.0;
        for gib in [13.0, 12.0, 11.0, 10.0] {
            let a = con_tope(&equipo, &entero, gib * 1024.0).unwrap_or_else(|| panic!("{gib}"));
            let e = estimar(&equipo, &a);
            // La conversación larga se conserva mientras quepa: está en el disco.
            let contexto = if gib < 11.0 { 32 * K } else { entero.contexto };
            assert_eq!((a.calidad, a.contexto), (entero.calidad, contexto));
            assert!(f64::from(e.memoria) <= gib * 1024.0, "{gib}: {e:?}");
            assert!(f64::from(e.memoria) > (gib - 0.2) * 1024.0, "{gib}: {e:?}");
            assert!(e.velocidad < antes, "{gib}: {e:?}");
            antes = e.velocidad;
        }
        assert_eq!(con_tope(&equipo, &entero, 9.0 * 1024.0), None);
        let llama = Ajuste {
            motor: Motor::Llama,
            ..entero
        };
        assert_eq!(con_tope(&equipo, &llama, 9.0 * 1024.0), None);
    }

    #[test]
    fn el_catalogo_es_coherente_y_esta_fijado() {
        let huella = |h: &str, n| h.len() == n && h.bytes().all(|b| b.is_ascii_hexdigit());
        let c = &*CATALOGO;
        assert!(huella(&c.borrador.revision, 40));
        assert_eq!(c.pesos.cuantizaciones.len(), 18);
        assert_eq!(c.borrador.piezas.len(), 2);
        let mut antes = 0;
        for q in &c.pesos.cuantizaciones {
            assert!(huella(&q.revision, 40), "{}", q.sigla);
            for (i, t) in q.trozos.iter().enumerate() {
                assert!(huella(&t.sha256, 64), "{}", t.archivo);
                let trozo = format!("-{:05}-of-00002.gguf", i + 1);
                let suyo = q.sigla.trim_start_matches("SC117-");
                assert!(
                    t.archivo.ends_with(&trozo) && t.archivo.contains(suyo),
                    "{}",
                    t.archivo
                );
            }
            // El tamaño publicado y las partes de la cabecera salen de sitios distintos.
            let archivos: u64 = q.trozos.iter().map(|t| t.bytes).sum();
            let partes = q.expertos + q.expertos_mtp + q.tabla + q.resto;
            assert!(
                archivos > partes && archivos - partes < 32 * MIB,
                "{}",
                q.sigla
            );
            assert!(q.expertos > antes, "de menos a más: {}", q.sigla);
            antes = q.expertos;
        }
        assert!(c.borrador.piezas.iter().all(|p| huella(&p.sha256, 64)));
        // El pequeño: un archivo y nada que dejar en el disco.
        let [q] = &c.pequeno.cuantizaciones[..] else {
            panic!("una sola")
        };
        assert!(huella(&q.revision, 40) && huella(&q.trozos[0].sha256, 64));
        assert_eq!((q.trozos.len(), q.expertos, q.tabla), (1, 0, 0));
        // De estos no hay otro que poner en su lugar: si los quitan de un sitio, tienen que estar en otro.
        let con_espejo = |a: &Archivo| a.espejos.iter().any(|e| !e.contains(&q.repo));
        assert!(con_espejo(&q.trozos[0]) && c.borrador.piezas.iter().all(con_espejo));
        // A quien ya tenga el de antes le sigue valiendo.
        assert!(q.trozos[0].tambien[0].sha256.starts_with("897d21c87953"));
        assert!((q.resto..q.resto + 32 * MIB).contains(&q.trozos[0].bytes));
        // Las que se nombran por su sitio en la lista.
        for (c, sigla) in [
            (Calidad::RESPALDO, "AD-IQ2_XXS"),
            (Calidad::LIGERA, "IQ2_S"),
            (Calidad::MEJOR, "IQ3_XXS"),
        ] {
            assert_eq!(c.datos().sigla, sigla);
        }
        assert_eq!(Calidad::principales().next(), Some(Calidad::LIGERA));
        // El que ganó a ciegas, y su tabla: en su repositorio se llama de otra manera, y la misma con más bits también vale.
        let q = Calidad::de("IQ3_XXS").expect("está").datos();
        assert!(q.trozos[0].sha256.starts_with("1a9630e0f6c4"));
        assert!(q.trozos[1].sha256.starts_with("4d5b8de34dff"));
        let sitio = q.trozos[1].sitio.as_deref().expect("va aparte");
        assert!(sitio.starts_with("https://huggingface.co/Abiray/"));
        assert!(sitio.ends_with("/ngram/Qwen4-35B-A3B-ngram-IQ4_NL.gguf"));
        let mas_bits = |o: &Otro| huella(&o.sha256, 64) && o.bytes > q.trozos[1].bytes;
        assert!(q.trozos[1].tambien.len() == 2 && q.trozos[1].tambien.iter().all(mas_bits));
        // La que ya se instaló y comprobó en vivo.
        let q = Calidad::de("AD-IQ2_XS").unwrap().datos();
        assert!(q.trozos[0].sha256.starts_with("ea8aebb0039f"));
        assert_eq!(q.trozos[0].bytes, 12_709_689_632);
        // Comparten la tabla: al cambiar entre ellas no se vuelve a bajar.
        let tabla = |s| &Calidad::de(s).unwrap().datos().trozos[1].sha256;
        assert_eq!(tabla("IQ2_S"), tabla("IQ3_XXS"));
        assert_eq!(tabla("IQ3_XXS"), tabla("Q4_K_S"));
        assert_eq!(tabla("IQ3_XXS"), tabla("SC117-IQ3_XXS"));
        assert_eq!(tabla("AD-IQ2_XXS"), tabla("AD-IQ2_XS"));
        assert_eq!(tabla("AD-IQ2_XS"), tabla("AD-IQ3_S"));
    }

    #[test]
    fn cada_mac_lleva_su_motor() {
        assert_eq!(motor(&mac("Apple M3", 10, 24.0)), Ok(Motor::Splash));
        assert_eq!(motor(&mac("Apple M5 Pro", 16, 24.0)), Ok(Motor::Splash));
        assert_eq!(motor(&mac("Apple M2 Max", 38, 64.0)), Ok(Motor::Llama));
        assert_eq!(motor(&mac("Apple M1", 8, 24.0)), Ok(Motor::Llama));
        // Con macOS anterior al de Splash, también un M4 va con el otro.
        let viejo = |macos| MachineFacts {
            macos: Some(macos),
            ..mac("Apple M4", 10, 24.0)
        };
        assert_eq!(motor(&viejo(VersionMac::nueva(26, 3, 9))), Ok(Motor::Llama));
        assert_eq!(motor(&viejo(MIN_SPLASH)), Ok(Motor::Splash));
        let antiguo = VersionMac::nueva(13, 0, 0);
        assert_eq!(
            motor(&viejo(antiguo)),
            Err(SinMotor {
                minimo: MIN_LLAMA_SERVER,
                tiene: antiguo
            })
        );
        // Con 16 GB le basta con poner macOS al día para llevar el grande; con 8, ni así. Mientras, los dos llevan el pequeño.
        let sin_actualizar = |ram_gib| MachineFacts {
            ram_gib,
            ..viejo(VersionMac::nueva(26, 3, 9))
        };
        for (ram_gib, macos) in [(16.0, Some(MIN_SPLASH)), (8.0, None)] {
            let equipo = sin_actualizar(ram_gib);
            assert_eq!(motor(&equipo), Ok(Motor::Llama));
            assert_eq!(recomendado(&equipo, Motor::Llama).calidad, Calidad::PEQUENA);
            assert_eq!(con_otro_macos(&equipo), macos, "{ram_gib}");
        }
        // Con 24 ya lleva el grande: no se le pide nada.
        assert_eq!(con_otro_macos(&sin_actualizar(24.0)), None);
        // Con 16 GB, Splash, que puede dejar expertos en el disco.
        assert_eq!(motor(&mac("Apple M4", 10, 16.0)), Ok(Motor::Splash));
        assert_eq!(motor(&mac("Apple M2", 10, 16.0)), Ok(Motor::Llama));
        assert_eq!(motor(&mac("Apple M3", 10, 8.0)), Ok(Motor::Llama));
    }

    /// En los M1 y M2 de 16 GB decide lo que se mida: con un disco y una memoria como los de los rápidos, el grande; si no, el pequeño.
    #[test]
    fn en_los_dudosos_decide_lo_medido() {
        let de = |partes: f64| Ritmo {
            disco: RITMO_M5_PRO.disco * partes,
            memoria: RITMO_M5_PRO.memoria * partes,
        };
        for (chip, gpu) in [("Apple M1 Pro", 16), ("Apple M2 Pro", 19)] {
            let equipo = mac(chip, gpu, 16.0);
            let grande = quiza(&equipo).expect("dudoso");
            assert_eq!((grande.calidad, grande.contexto), (Calidad::LIGERA, 32 * K));
            assert_eq!(la_que_ira_bien(&equipo, &de(0.6)), Some(grande), "{chip}");
            assert_eq!(la_que_ira_bien(&equipo, &de(0.1)), None, "{chip}");
            // Se puede elegir aunque no sea lo de serie, y cabe.
            assert_eq!(motivo(&equipo, &grande), None);
            assert!(estimar(&equipo, &grande).memoria as f64 <= tope(&equipo));
        }
        // El M1 básico no llega ni con el disco de uno rápido: es la GPU.
        assert_eq!(la_que_ira_bien(&mac("Apple M1", 7, 16.0), &de(1.0)), None);
        // Un M2 con un disco normal, con la que menos lee.
        let otra = la_que_ira_bien(&mac("Apple M2", 10, 16.0), &de(0.5));
        assert_eq!(otra.map(|a| a.calidad), Some(Calidad::RESPALDO));
        // En los demás no hay duda.
        for (chip, gpu, ram) in [
            ("Apple M1", 8, 8.0),
            ("Apple M2", 10, 24.0),
            ("Apple M4", 10, 16.0),
        ] {
            assert_eq!(quiza(&mac(chip, gpu, ram)), None, "{chip} {ram}");
        }
    }

    /// Lo que se midió en el M5 Pro con parte de los expertos en el disco: 34,7 tokens por segundo.
    #[test]
    fn la_cuenta_a_trozos_da_lo_que_se_midio() {
        let equipo = mac("Apple M5 Pro", 16, 24.0);
        let expertos = mib(Calidad::de("AD-IQ2_XS").expect("está").datos().expertos);
        let lee = (1.0 - 4430.0 / expertos).powi(2) * expertos * A_TROZOS_LEE;
        assert!((lee - 24.6).abs() < 1.5, "{lee}");
        let cuenta = 1000.0 / (LLAMA_MS / potencia(&equipo) + lee * A_TROZOS_MS);
        assert!((cuenta - 34.7).abs() < 2.0, "{cuenta}");
    }

    /// Lo que lleva cada Mac, para mirarlo: `cargo test -p undaload-brain tabla_de_los_mac -- --ignored --nocapture`.
    #[test]
    #[ignore = "solo enseña una tabla"]
    fn tabla_de_los_mac() {
        for (chip, gpu) in [
            ("M1", 8),
            ("M2", 10),
            ("M3", 10),
            ("M4", 10),
            ("M5", 10),
            ("M6", 10),
        ] {
            for ram in [8.0, 16.0, 24.0, 32.0, 48.0, 64.0, 128.0] {
                let equipo = mac(&format!("Apple {chip}"), gpu, ram);
                let a = recomendado(&equipo, motor(&equipo).expect("hay motor"));
                let e = estimar(&equipo, &a);
                let q = a.calidad.datos();
                let gb = q.trozos.iter().map(|t| t.bytes).sum::<u64>() as f64 / 1e9;
                println!(
                    "{chip} | {ram:.0} GB | {} | {:?} | {}K | {gb:.1} GB | {:.0} % de expertos | {:.0} tokens/s",
                    q.sigla,
                    a.motor,
                    a.contexto / K,
                    e.en_memoria * 100.0,
                    e.velocidad
                );
            }
        }
    }

    /// Todos los chips y memorias que ha vendido Apple desde el M1, y el del MacBook Neo: siempre hay uno, cabe y va bien.
    #[test]
    fn ningun_mac_se_queda_sin_modelo() {
        for (chip, gpu, memorias, pequeno) in [
            ("Apple M1", 7, &[8.0, 16.0][..], &[8.0, 16.0][..]),
            ("Apple M1 Pro", 14, &[16.0, 32.0], &[16.0]),
            ("Apple M2", 8, &[8.0, 16.0, 24.0], &[8.0, 16.0]),
            ("Apple M2 Pro", 16, &[16.0, 32.0], &[16.0]),
            ("Apple M3", 8, &[8.0, 16.0, 24.0], &[8.0]),
            ("Apple M3 Pro", 14, &[18.0, 36.0], &[]),
            ("Apple M4", 8, &[16.0, 24.0, 32.0], &[]),
            ("Apple M5", 8, &[16.0, 24.0, 32.0], &[]),
            ("Apple M5 Max", 32, &[36.0, 128.0], &[]),
            ("Apple A18 Pro", 5, &[8.0], &[8.0]),
        ] {
            for ram in memorias {
                let equipo = mac(chip, gpu, *ram);
                let a = recomendado(&equipo, motor(&equipo).expect("hay motor"));
                assert_eq!(motivo(&equipo, &a), None, "{chip} {ram}: {a:?}");
                let lleva_el_pequeno = a.calidad == Calidad::PEQUENA;
                assert_eq!(lleva_el_pequeno, pequeno.contains(ram), "{chip} {ram}");
                assert!(!lleva_el_pequeno || a.motor == Motor::Llama);
                // Y se señala una sola fila de la tabla: la suya, con lo que de verdad lleva.
                let suyas: Vec<_> = cada_mac(&equipo).into_iter().filter(|m| m.este).collect();
                assert_eq!(suyas.len(), 1, "{chip} {ram}");
                assert_eq!(
                    suyas[0].ajuste.calidad.pesos().nombre,
                    a.calidad.pesos().nombre
                );
            }
        }
    }

    #[test]
    fn las_cuentas_dan_lo_que_se_midio() {
        let equipo = mac("Apple M5 Pro", 16, 24.0);
        let calidad = Calidad::de("AD-IQ2_XS").unwrap();
        let con = |motor, contexto| Ajuste {
            motor,
            calidad,
            contexto,
            recorte: 0,
        };
        // Expertos en memoria con 14 GiB de tope, según los registros `prueba-Splash-*`. Con 32K la
        // app pide además un tope menor, así que se compara con el de la prueba.
        for (contexto, medido) in [(32 * K, 6854.0), (128 * K, 6163.0), (256 * K, 6073.0)] {
            let fijo = mib(calidad.datos().resto) + BORRADOR + RESERVAS + contexto_splash(contexto);
            let cuenta = 14.0 * 1024.0 - fijo;
            let error: f64 = (cuenta - medido) / medido;
            assert!(error.abs() < 0.01, "{contexto}: {cuenta} y no {medido}");
        }
        // Con el de serie, el tope entero; con menos conversación se le pide también algo menos de memoria.
        let serie = contexto_de_serie(&equipo, Motor::Splash, Calidad::LIGERA);
        assert_eq!(
            estimar(&equipo, &con(Motor::Splash, serie)).memoria,
            14 * 1024
        );
        let e = estimar(&equipo, &con(Motor::Splash, 128 * K));
        assert!((14_000..14 * 1024).contains(&e.memoria), "{}", e.memoria);
        assert!(e.medido && (0.61..0.66).contains(&e.en_memoria));
        assert!((81.0 - e.velocidad).abs() < 12.0, "{}", e.velocidad);
        // De 128K a 256K, 91 MiB.
        let costo = contexto_splash(256 * K) - contexto_splash(128 * K);
        assert!((85.0..95.0).contains(&costo), "{costo}");
        // `llama-server`: 13 280 MiB a 128K sin el adelanto de palabras ni los puntos de control.
        let e = estimar(&equipo, &con(Motor::Llama, 128 * K));
        assert!((13_900..14_700).contains(&e.memoria), "{}", e.memoria);
        assert!((74.5 - e.velocidad).abs() < 1.0);
    }

    /// `docs/performance.md` de Splash: M5 Pro de 20 núcleos y 64 GB, M5 Max de 32 y 36 GB, y M4 de 10
    /// y 16 GB con el 14 % de 13 200 MiB de expertos.
    #[test]
    fn las_cuentas_se_acercan_a_lo_que_publica_splash_sin_pasarse() {
        let en_memoria = |chip, gpu| 1000.0 * potencia(&mac(chip, gpu, 64.0)) / SPLASH_MS;
        for (cuenta, publicado) in [
            (en_memoria("Apple M5 Pro", 20), 179.0),
            (en_memoria("Apple M5 Max", 32), 299.0),
        ] {
            let parte: f64 = cuenta / publicado;
            assert!((0.8..1.0).contains(&parte), "{cuenta} frente a {publicado}");
        }
        // De 31 a 42 con la 1.9.2: se dice lo más bajo.
        let cuenta = 1000.0 / splash_ms(&mac("Apple M4", 10, 16.0), 0.14, 13_200.0);
        assert!((28.0..33.0).contains(&cuenta), "{cuenta}");
        // Medido aquí con la memoria de uno de 16 GB: 78,6. No se promete más.
        let cuenta = 1000.0 / splash_ms(&mac("Apple M5 Pro", 16, 24.0), 0.202, 9_520.0);
        assert!((55.0..78.6).contains(&cuenta), "{cuenta}");
    }

    #[test]
    fn lo_de_serie_cabe_y_crece_con_el_mac() {
        let m5 = |ram| mac("Apple M5 Pro", 16, ram);
        assert_eq!(sigla(&m5(16.0), Motor::Splash), "IQ2_S");
        for ram in [24.0, 32.0, 48.0, 128.0] {
            assert_eq!(sigla(&m5(ram), Motor::Splash), "IQ3_XXS", "{ram}");
        }
        assert_eq!(sigla(&mac("Apple M2", 10, 24.0), Motor::Llama), "IQ2_S");
        assert_eq!(
            sigla(&mac("Apple M2 Pro", 19, 32.0), Motor::Llama),
            "IQ3_XXS"
        );
        for ram in [8.0, 16.0, 24.0, 32.0, 36.0, 48.0, 64.0, 96.0, 128.0] {
            for chip in ["Apple M1", "Apple M4", "Apple M5 Max"] {
                let equipo = mac(chip, 10, ram);
                let Ok(motor) = motor(&equipo) else { continue };
                let a = recomendado(&equipo, motor);
                let e = estimar(&equipo, &a);
                assert!(
                    f64::from(e.memoria) <= ram * 1024.0 * PARTE + 1.0,
                    "{chip} {ram}"
                );
            }
        }
    }

    /// Lo que se le recomienda a cada Mac y hasta dónde sigue ligera la charla en él, en miles de tokens.
    #[test]
    fn a_cada_mac_la_conversacion_que_lleva_bien() {
        let de = |chip, gpu, ram| {
            let equipo = mac(chip, gpu, ram);
            let a = recomendado(&equipo, motor(&equipo).unwrap());
            (a.contexto / K, ligera(&equipo, &a) / 1000)
        };
        for (chip, gpu, ram, cabe, va_ligera) in [
            ("Apple M3", 10, 16.0, 32, 25),
            ("Apple M4", 10, 16.0, 32, 28),
            ("Apple M5", 10, 16.0, 32, 54),
            ("Apple M4", 10, 24.0, 256, 28),
            ("Apple M5", 10, 24.0, 256, 111),
            ("Apple M5 Pro", 16, 24.0, 256, 178),
            ("Apple M4 Pro", 20, 48.0, 512, 191),
            ("Apple M4 Max", 40, 64.0, 512, 200),
            // Los que van con `llama-server` leen despacio.
            ("Apple M2", 10, 24.0, 32, 20),
            ("Apple M1 Pro", 16, 32.0, 128, 20),
            ("Apple M2 Max", 38, 64.0, 256, 44),
        ] {
            assert_eq!(de(chip, gpu, ram), (cabe, va_ligera), "{chip} {gpu} {ram}");
        }
    }

    /// Con el IQ3_XXS y 14 GiB, Splash dijo que le cabían 227.313 tokens. En privado no se le pide más de lo que cabe: no arrancaría.
    #[test]
    fn sin_poder_apartar_en_el_disco_se_pide_lo_que_cabe() {
        let a = |calidad| Ajuste {
            motor: Motor::Splash,
            calidad,
            contexto: 256 * K,
            recorte: 0,
        };
        let q = tres_bits().datos();
        let fijo = mib(q.resto) + BORRADOR + RESERVAS + mib(q.expertos) * EXPERTOS_SIN_DISCO;
        let caben = (14.0 * 1024.0 - fijo) / CONTEXTO_POR_K * 1024.0;
        assert!((caben / 227_313.0 - 1.0).abs() < 0.01, "{caben}");
        assert_eq!(sin_disco(&a(tres_bits()), 14 * 1024), SIN_DISCO);
        let justo = sin_disco(&a(Calidad::LIGERA), 9557);
        assert!((8 * K..32 * K).contains(&justo), "{justo}");
        let corto = Ajuste {
            contexto: 16 * K,
            ..a(tres_bits())
        };
        assert_eq!(sin_disco(&corto, 14 * 1024), 16 * K);
    }

    #[test]
    fn si_va_lento_solo_vale_una_que_se_note() {
        let equipo = mac("Apple M5 Pro", 16, 32.0);
        let con = |sigla| Ajuste {
            motor: Motor::Splash,
            calidad: Calidad::de(sigla).unwrap(),
            contexto: 128 * K,
            recorte: 0,
        };
        let q4 = con("AD-Q4_K_M");
        let otra = mas_rapida(&equipo, &q4).expect("hay otra");
        assert!(otra.calidad < q4.calidad && otra.contexto == q4.contexto);
        let gana = estimar(&equipo, &otra).velocidad / estimar(&equipo, &q4).velocidad;
        assert!(gana >= SE_NOTA, "{gana}");
        // Por debajo de la más ligera solo queda el pequeño, y únicamente si de verdad va más deprisa.
        let m3 = mac("Apple M3", 8, 16.0);
        for equipo in [&equipo, &m3] {
            let ultima = con("AD-IQ2_XXS");
            let otra = mas_rapida(equipo, &ultima);
            assert!(otra.is_none_or(|o| o.calidad == Calidad::PEQUENA && o.motor == Motor::Llama));
        }
        // En `llama-server` todo está en memoria: con otra calidad no va más deprisa.
        let llama = Ajuste {
            motor: Motor::Llama,
            ..q4
        };
        let otra = mas_rapida(&equipo, &llama);
        assert!(otra.is_none_or(|o| o.calidad == Calidad::PEQUENA));
    }

    #[test]
    fn se_ofrecen_tres_y_lo_que_no_puede_ser_dice_por_que() {
        let equipo = mac("Apple M5 Pro", 16, 24.0);
        let todas = calidades(&equipo, Motor::Splash, 128 * K);
        let niveles: Vec<_> = todas
            .iter()
            .filter_map(|o| Some((o.nivel?.nombre(), o.ajuste.calidad.datos().sigla.as_str())))
            .collect();
        assert_eq!(
            niveles,
            [
                ("Ligero", "Q2_K_XL"),
                ("Equilibrado", "IQ3_XXS"),
                ("Mejor", "Q3_K")
            ]
        );
        assert_eq!(todas.iter().filter(|o| o.recomendada).count(), 1);
        // Delante de las del grande va el pequeño.
        assert_eq!(todas[0].ajuste.calidad, Calidad::PEQUENA);
        let de = |lista: &[Opcion], c| *lista.iter().find(|o| o.ajuste.calidad == c).expect("está");
        let [ligera, serie] = [Calidad::LIGERA, tres_bits()].map(|c| de(&todas, c).estimacion);
        let mejor = de(&todas, Calidad::de("Q4_K_S").expect("está")).estimacion;
        assert!(ligera.memoria < serie.memoria && mejor.velocidad < serie.velocidad);
        // La que ya tuviera la persona no va peor que antes por no ser ya la recomendada.
        let suya = de(&todas, Calidad::de("AD-IQ2_XS").expect("está")).estimacion;
        assert!(suya.medido && suya.en_memoria > 0.6);
        // En `llama-server` todo tiene que caber.
        let m1 = mac("Apple M1", 8, 24.0);
        let ultima = calidades(&m1, Motor::Llama, 32 * K).pop().unwrap();
        assert_eq!(ultima.motivo, Some(Motivo::Memoria));
        // Con 16 GB hay una sola que recomendar, y se llama «Ligero».
        let justo = calidades(&mac("Apple M4", 10, 16.0), Motor::Splash, 32 * K);
        let suya = de(&justo, Calidad::LIGERA);
        assert!(suya.recomendada && suya.motivo.is_none() && !suya.estimacion.medido);
        assert_eq!(suya.nivel, Some(Nivel::Ligero));
        // En uno dudoso, el grande se ofrece con su nombre.
        let m1 = calidades(&mac("Apple M1", 8, 16.0), Motor::Llama, 32 * K);
        let grandes: Vec<_> = m1
            .iter()
            .filter(|o| o.nivel == Some(Nivel::Grande))
            .collect();
        assert!(grandes.len() == 1 && grandes[0].ajuste.calidad == Calidad::LIGERA);
        assert!(justo.last().unwrap().motivo.is_some());
        // Con 8, el pequeño, y ninguna del grande.
        let ocho = calidades(&mac("Apple M1", 7, 8.0), Motor::Llama, 16 * K);
        assert!(ocho[0].recomendada && ocho[0].nivel == Some(Nivel::Pequeno));
        assert!(ocho[1..].iter().all(|o| o.motivo.is_some()));
    }

    #[test]
    fn si_va_justo_la_conversacion_larga_es_lo_ultimo_que_se_quita() {
        let equipo = mac("Apple M5 Pro", 16, 24.0);
        let ligera = Calidad::LIGERA;
        let mut a = recomendado(&equipo, Motor::Splash);
        let mut camino = Vec::new();
        let mut memoria = estimar(&equipo, &a).memoria;
        while let Some(nuevo) = escalon(&equipo, &a, &[Calidad::PEQUENA, ligera, a.calidad]) {
            let ocupa = estimar(&equipo, &nuevo).memoria;
            assert!(ocupa < memoria, "cada escalón libera memoria");
            memoria = ocupa;
            if nuevo.calidad == Calidad::PEQUENA {
                // Lo último que queda, con su motor.
                assert_eq!((nuevo.motor, nuevo.recorte), (Motor::Llama, 0));
                break;
            }
            camino.push((nuevo.contexto / K, nuevo.calidad == ligera, nuevo.recorte));
            a = nuevo;
        }
        assert_eq!(
            camino,
            [
                (256, false, RECORTE),
                (256, true, RECORTE),
                (32, true, RECORTE),
                (16, true, RECORTE)
            ]
        );
        // El Qwen4 que trae Undaload, en su MacBook: con el Mac apurado sigue recordando 256K o más.
        let apurado = escalon(&equipo, &recomendado(&equipo, Motor::Splash), &[]);
        assert!(apurado.is_some_and(|a| a.contexto >= 256 * K));
        // Una calidad que habría que descargar no es un escalón.
        let sin_ligera = escalon(
            &equipo,
            &Ajuste {
                contexto: 16 * K,
                ..recomendado(&equipo, Motor::Splash)
            },
            &[],
        );
        assert_eq!(sin_ligera.map(|a| a.recorte), Some(RECORTE));
    }
}

//! Lo que hace sonar la voz y los sonidos.
//!
//! Un solo hilo, que nace con el primer encargo, descomprime y compone lejos de la interfaz, y se va al rato de callar:
//! en reposo no hay hilo, ni salida abierta, ni sonido en memoria.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::guion::{Silaba, de_las_notas};
use crate::mac::{Formato, Huecos, Sello, descomprimir};
use crate::oidos::{self, Estorba};
use crate::reloj::Reloj;
use crate::{Animo, Frase, Idioma, Medida, RITMO, Sonido, TOPE, Voz, perla};

/// A cuánto suena algo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumen(f32);

impl Volumen {
    /// Del 0 al 100 de un regulador. A medio camino se oye la mitad, que no es la mitad de fuerza.
    #[must_use]
    pub fn de(por_ciento: u8) -> Self {
        let v = f32::from(por_ciento.min(100)) / 100.0;
        Self(v * v)
    }

    /// Esos decibelios menos.
    #[must_use]
    pub fn menos(self, decibelios: f32) -> Self {
        Self(self.0 * 10f32.powf(-decibelios / 20.0))
    }
}

/// Lo que tarda en apagarse al callar de golpe, para que no chasque.
const SE_APAGA: f32 = 0.06;
/// Lo que espera callado antes de irse.
const RATO: Duration = Duration::from_millis(1500);
/// Lo que espera si la persona acaba de preguntar algo: lo que tarda el modelo en contestar.
const A_PUNTO: Duration = Duration::from_secs(20);
/// Lo que suben los sonidos con el regulador entero. Con 70, que es como viene, quedan como se grabaron.
const SONIDOS: f32 = 2.0;
/// El aire que coge entre un trozo y el siguiente.
const AIRE: f32 = 0.07;
/// Cuánto bajan los demás mientras habla.
const DEBAJO: f32 = 0.5;

/// Cómo dice algo Undine.
#[derive(Clone, Copy, Debug)]
pub struct Como {
    pub idioma: Idioma,
    pub animo: Animo,
    pub medida: Medida,
    pub volumen: Volumen,
}

/// Por dónde va lo que se está oyendo.
#[derive(Clone, Debug)]
pub struct Va {
    /// Cuál es: el número que dieron [`Altavoz::dice`] o [`Altavoz::sigue`].
    pub frase: u64,
    /// Los segundos que lleva. Bajo cero, lo que falta para que se empiece a oír.
    pub segundos: f32,
    /// Sus sílabas, con los tiempos de verdad.
    pub guion: Arc<[Silaba]>,
}

/// Si puede quedarse callado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cuando {
    /// Calla con el micrófono en uso, con otra app sonando o con los efectos de la interfaz apagados en macOS.
    #[default]
    SiNoEstorba,
    /// La persona lo está probando en Ajustes.
    APrueba,
}

#[derive(Debug)]
enum Encargo {
    /// Que lo que tarda la primera vez no lo pague quien pulsa. Con un idioma, también su voz.
    Prepara(Option<Idioma>),
    Suena(Sonido, Volumen, Cuando),
    Dice {
        frase: u64,
        texto: String,
        como: Como,
        cuando: Cuando,
    },
    /// Más de lo que está diciendo.
    Sigue {
        frase: u64,
        texto: String,
        como: Como,
    },
    Calla(Que),
    /// Que mire si ahora podría sonar.
    Mira,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Que {
    Voz,
    Todo,
}

type Buzon = Arc<Mutex<Option<Sender<Encargo>>>>;

/// Por donde se le pide que suene algo. No espera a nada.
#[derive(Clone, Debug, Default)]
pub struct Altavoz {
    buzon: Buzon,
    /// Qué toma sonó la última vez de cada uno. Dura más que el hilo: no se repite la misma dos veces seguidas.
    tomas: Arc<Mutex<HashMap<Sonido, usize>>>,
    /// El número de la última frase encargada.
    frases: Arc<AtomicU64>,
    reloj: Arc<Reloj>,
    /// Lo que estorbaba la última vez que se miró.
    estorba: Arc<Mutex<Option<Estorba>>>,
    /// No hace sonar nada.
    mudo: bool,
}

impl Altavoz {
    /// Uno que cuenta lo que se le encarga y no hace sonar nada: para las pruebas.
    #[must_use]
    pub fn mudo() -> Self {
        Self {
            mudo: true,
            ..Self::default()
        }
    }

    /// Hace sonar uno. Si se repite mucho en poco rato, cada vez más bajo.
    pub fn suena(&self, sonido: Sonido, volumen: Volumen, cuando: Cuando) {
        self.encargar(Encargo::Suena(sonido, volumen, cuando));
    }

    /// Deja a macOS lo suyo listo, en otro hilo y sin abrir la salida: la primera vez tarda una décima.
    pub fn preparar(&self) {
        self.encargar(Encargo::Prepara(None));
    }

    /// Undine va a contestar: abre su voz y espera despierta, para que se la oiga a la vez que sale la primera letra.
    pub fn va_a_hablar(&self, idioma: Idioma) {
        self.encargar(Encargo::Prepara(Some(idioma)));
    }

    /// Undine dice eso, a su manera. Si estaba hablando, lo deja. Devuelve el número de la frase, para [`Self::va`].
    pub fn dice(&self, texto: String, como: Como, cuando: Cuando) -> u64 {
        let frase = self.otra_frase();
        self.encargar(Encargo::Dice {
            frase,
            texto,
            como,
            cuando,
        });
        frase
    }

    fn otra_frase(&self) -> u64 {
        // La cero es que no habla.
        self.frases.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Lo que se está oyendo ahora mismo de lo que dice, contando lo que tarda en salir por el altavoz. Nada, si calla.
    #[must_use]
    pub fn va(&self) -> Option<Va> {
        self.reloj.va()
    }

    /// Undine sigue con lo que estaba diciendo, detrás de lo que le quede. Si se la ha callado, no dice nada; y entre
    /// todo no pasa de [`TOPE`].
    pub fn sigue(&self, texto: String, como: Como) -> u64 {
        let frase = self.otra_frase();
        self.encargar(Encargo::Sigue { frase, texto, como });
        frase
    }

    /// Undine se calla. Los demás sonidos siguen.
    pub fn que_se_calle(&self) {
        self.avisar(Encargo::Calla(Que::Voz));
    }

    /// Silencio.
    pub fn silencio(&self) {
        self.avisar(Encargo::Calla(Que::Todo));
    }

    /// Mira, en su hilo, si ahora podría sonar. Lo que vea lo dice [`Self::que_estorba`].
    pub fn mirar(&self) {
        self.encargar(Encargo::Mira);
    }

    /// Lo que no la dejaba sonar la última vez que se le mandó [mirar](Self::mirar).
    #[must_use]
    pub fn que_estorba(&self) -> Option<Estorba> {
        self.estorba
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Hay algo sonando, o a punto.
    #[must_use]
    pub fn en_marcha(&self) -> bool {
        self.buzon
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Solo si hay alguien al otro lado: para callar no se despierta a nadie.
    fn avisar(&self, encargo: Encargo) {
        if let Some(sitio) = &*self.buzon.lock().unwrap_or_else(PoisonError::into_inner) {
            // Si ya se ha ido, tampoco hay nada que callar.
            let _ = sitio.send(encargo);
        }
    }

    fn encargar(&self, encargo: Encargo) {
        if self.mudo {
            return;
        }
        let mut sitio = self.buzon.lock().unwrap_or_else(PoisonError::into_inner);
        let devuelto = match &*sitio {
            Some(hilo) => match hilo.send(encargo) {
                Ok(()) => return,
                Err(mpsc::SendError(encargo)) => encargo,
            },
            None => encargo,
        };
        let (deja, recoge) = mpsc::channel();
        // Recién hecho: tiene quien lo recoja.
        let _ = deja.send(devuelto);
        let (buzon, tomas) = (Arc::clone(&self.buzon), Arc::clone(&self.tomas));
        let (reloj, visto) = (Arc::clone(&self.reloj), Arc::clone(&self.estorba));
        let hilo = thread::Builder::new()
            .name("undaload-altavoz".into())
            .spawn(move || atender(&recoge, &buzon, &tomas, &reloj, &visto));
        // Sin sitio para un hilo más, se queda sin sonar y ya.
        *sitio = hilo.is_ok().then_some(deja);
    }
}

/// Lo que lleva dicho Undine de lo que está diciendo.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Boca {
    /// El hilo acaba de nacer: lo que diga puede ser el final de algo que tardaba en llegar.
    Nueva,
    /// Se la ha callado, o no era momento de hablar.
    Callada,
    /// Lleva estos segundos.
    Hablando(f32),
}

impl Boca {
    /// Lo que aún puede hablar, si puede.
    fn queda(self) -> Option<f32> {
        /// Menos que esto no llega a sonar a nada.
        const POCO: f32 = 0.35;
        let queda = match self {
            Self::Nueva => TOPE,
            Self::Callada => return None,
            Self::Hablando(lleva) => TOPE - lleva - AIRE,
        };
        (queda >= POCO).then_some(queda)
    }
}

/// El hilo: recoge encargos hasta que lleva un rato callado.
fn atender(
    recoge: &Receiver<Encargo>,
    buzon: &Buzon,
    tomas: &Mutex<HashMap<Sonido, usize>>,
    reloj: &Arc<Reloj>,
    visto: &Mutex<Option<Estorba>>,
) {
    let mezcla = Arc::new(Mutex::new(Mezcla::con(Arc::clone(reloj))));
    let mut salida = None;
    let mut veces = Veces::default();
    let mut voz: Option<(Idioma, Voz)> = None;
    let mut semilla = semilla();
    let mut boca = Boca::Nueva;
    // Lo que sigue suena si sonó lo primero.
    let mut como_antes = Cuando::SiNoEstorba;
    let mut espera = RATO;
    loop {
        match recoge.recv_timeout(espera) {
            Ok(encargo) => {
                espera = RATO;
                semilla = semilla.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
                let estorba = |cuando| {
                    cuando == Cuando::SiNoEstorba && oidos::que_estorba(salida.is_some()).is_some()
                };
                let nuevo = match encargo {
                    Encargo::Calla(que) => {
                        cerrojo(&mezcla).callar(que);
                        boca = Boca::Callada;
                        continue;
                    }
                    Encargo::Mira => {
                        let hay = oidos::que_estorba(salida.is_some());
                        *visto.lock().unwrap_or_else(PoisonError::into_inner) = hay;
                        continue;
                    }
                    Encargo::Prepara(Some(idioma)) => {
                        abrir(&mut voz, idioma);
                        espera = A_PUNTO;
                        continue;
                    }
                    Encargo::Prepara(None) => {
                        // Con el volumen a nada y sin arrancarla no se oye ni ocupa el altavoz.
                        drop(Salida::montar(&mezcla));
                        let _ = (
                            descomprimir(Sonido::Envia.tomas()[0], 2),
                            estorba(Cuando::SiNoEstorba),
                        );
                        continue;
                    }
                    Encargo::Dice { cuando, .. } if estorba(cuando) => {
                        boca = Boca::Callada;
                        continue;
                    }
                    Encargo::Suena(_, _, cuando) if estorba(cuando) => continue,
                    Encargo::Sigue { .. } if estorba(como_antes) => continue,
                    Encargo::Suena(sonido, volumen, _) => {
                        veces.otra(sonido, Instant::now()).and_then(|baja| {
                            let toma = otra_toma(
                                &mut tomas.lock().unwrap_or_else(PoisonError::into_inner),
                                sonido,
                                semilla,
                            );
                            if sonido.es_gesto() {
                                // Una sola boca.
                                cerrojo(&mezcla).callar(Que::Voz);
                                boca = Boca::Callada;
                            }
                            suelto(sonido, toma, volumen.0 * baja)
                        })
                    }
                    Encargo::Dice {
                        frase,
                        texto,
                        como,
                        cuando,
                    } => {
                        como_antes = cuando;
                        cerrojo(&mezcla).callar(Que::Voz);
                        boca = Boca::Hablando(0.0);
                        decir(&mut voz, &texto, como, semilla, como.medida.tope()).map(
                            |(dicho, guion)| {
                                boca = Boca::Hablando(dura(&dicho));
                                reloj.va_a_sonar(frase, guion, dura(&dicho));
                                Sonando {
                                    frase,
                                    ..Sonando::nuevo(&en_dos(&dicho), como.volumen.0, true)
                                }
                            },
                        )
                    }
                    Encargo::Sigue { frase, texto, como } => boca.queda().and_then(|queda| {
                        let (dicho, mut guion) = decir(&mut voz, &texto, como, semilla, queda)?;
                        let mut con_aire = vec![0.0; (AIRE * RITMO as f32) as usize];
                        con_aire.extend(dicho);
                        for s in &mut guion {
                            s.cuando += AIRE;
                        }
                        boca = Boca::Hablando(TOPE - queda + dura(&con_aire));
                        reloj.va_a_sonar(frase, guion, dura(&con_aire));
                        Some(Sonando {
                            frase,
                            detras: true,
                            ..Sonando::nuevo(&en_dos(&con_aire), como.volumen.0, true)
                        })
                    }),
                };
                if let Some(nuevo) = nuevo {
                    cerrojo(&mezcla).suenan.push(nuevo);
                    if salida.is_none() {
                        reloj.tarda(oidos::lo_que_tarda_en_salir());
                        salida = Salida::montar(&mezcla).filter(Salida::arrancar);
                    }
                    if salida.is_none() {
                        // Sin salida de sonido no se acumula lo que nadie va a oír.
                        cerrojo(&mezcla).suenan.clear();
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let mut mezcla = cerrojo(&mezcla);
                mezcla.acabados.clear();
                if !mezcla.suenan.is_empty() {
                    continue;
                }
                drop(mezcla);
                let mut sitio = buzon.lock().unwrap_or_else(PoisonError::into_inner);
                // Con el buzón cogido nadie encarga: si está vacío, ya se puede ir.
                match recoge.try_recv() {
                    Ok(Encargo::Calla(_)) | Err(_) => {
                        *sitio = None;
                        return;
                    }
                    Ok(encargo) => {
                        if let Some(yo) = &*sitio {
                            let _ = yo.send(encargo);
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Su voz en ese idioma. Tarda una décima la primera vez.
fn abrir(voz: &mut Option<(Idioma, Voz)>, idioma: Idioma) -> Option<&Voz> {
    if voz.as_ref().is_none_or(|(de, _)| *de != idioma) {
        *voz = perla(idioma).map(|v| (idioma, v));
    }
    voz.as_ref().map(|(_, voz)| voz)
}

/// Eso, dicho por ella en no más de esos segundos. La voz de cada idioma se abre la primera vez que hace falta.
fn decir(
    voz: &mut Option<(Idioma, Voz)>,
    texto: &str,
    como: Como,
    semilla: u64,
    tope: f32,
) -> Option<(Vec<f32>, Vec<Silaba>)> {
    let voz = abrir(voz, como.idioma)?;
    let frase = Frase::leer(texto, como.idioma)?.a_medida(como.medida);
    let (dicho, notas) = voz.con_notas(&frase, como.animo, semilla, tope);
    Some((dicho, de_las_notas(&frase, &notas, como.idioma)))
}

/// Lo que dura, en segundos, una pista.
fn dura(una: &[f32]) -> f32 {
    una.len() as f32 / RITMO as f32
}

fn cerrojo(mezcla: &Mutex<Mezcla>) -> std::sync::MutexGuard<'_, Mezcla> {
    mezcla.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Otra cada vez: dos frases iguales no salen idénticas.
fn semilla() -> u64 {
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    ahora.map_or(1, |d| d.as_nanos() as u64)
}

/// Una toma al azar que no sea la de la última vez.
fn otra_toma(antes: &mut HashMap<Sonido, usize>, sonido: Sonido, semilla: u64) -> usize {
    let cuantas = sonido.tomas().len().max(1);
    let azar = (semilla >> 33) as usize;
    let toma = match antes.get(&sonido) {
        Some(ultima) if cuantas > 1 => (ultima + 1 + azar % (cuantas - 1)) % cuantas,
        _ => azar % cuantas,
    };
    antes.insert(sonido, toma);
    toma
}

fn suelto(sonido: Sonido, toma: usize, volumen: f32) -> Option<Sonando> {
    let sube = if sonido.es_gesto() { 1.0 } else { SONIDOS };
    let datos = descomprimir(sonido.tomas().get(toma)?, 2)?;
    Some(Sonando::nuevo(&datos, volumen * sube, sonido.es_gesto()))
}

/// Cuántas veces ha sonado cada uno hace poco.
#[derive(Debug, Default)]
struct Veces(HashMap<Sonido, (Instant, u32)>);

impl Veces {
    /// A cuánto suena ahora, o nada si es a la vez que el anterior.
    fn otra(&mut self, sonido: Sonido, ahora: Instant) -> Option<f32> {
        const A_LA_VEZ: Duration = Duration::from_millis(90);
        const SEGUIDOS: Duration = Duration::from_millis(1500);
        let (cuando, van) = self.0.get(&sonido).copied().unwrap_or((ahora, 0));
        let hace = ahora.duration_since(cuando);
        if van > 0 && hace < A_LA_VEZ {
            return None;
        }
        let van = if van > 0 && hace < SEGUIDOS {
            van + 1
        } else {
            1
        };
        self.0.insert(sonido, (ahora, van));
        // Cada repetición, cuatro decibelios menos, y hasta doce.
        Some(if sonido.es_grande() {
            1.0
        } else {
            0.63f32.powi((van - 1).min(3) as i32)
        })
    }
}

/// De una pista a dos iguales.
fn en_dos(una: &[f32]) -> Vec<f32> {
    una.iter().flat_map(|&m| [m, m]).collect()
}

#[derive(Debug)]
struct Sonando {
    /// Dos pistas entrelazadas.
    datos: Box<[f32]>,
    /// Por qué cuadro va.
    va: usize,
    volumen: f32,
    es_voz: bool,
    /// Qué frase es, si lo es.
    frase: u64,
    /// Espera a que acabe lo que está diciendo.
    detras: bool,
    /// Si se está apagando, lo que le queda, de 1 a 0.
    queda: Option<f32>,
}

impl Sonando {
    fn nuevo(datos: &[f32], volumen: f32, es_voz: bool) -> Self {
        Self {
            datos: datos.into(),
            va: 0,
            volumen,
            es_voz,
            frase: 0,
            detras: false,
            queda: None,
        }
    }

    fn acabado(&self) -> bool {
        self.va * 2 >= self.datos.len() || self.queda.is_some_and(|q| q <= 0.0)
    }
}

/// Lo que suena a la vez.
#[derive(Debug)]
struct Mezcla {
    suenan: Vec<Sonando>,
    /// Lo que ya ha sonado: lo suelta el hilo, porque soltar memoria mientras se sirve sonido puede cortarlo.
    acabados: Vec<Sonando>,
    /// Lo que bajan los demás, que cambia poco a poco.
    debajo: f32,
    reloj: Arc<Reloj>,
}

impl Mezcla {
    fn con(reloj: Arc<Reloj>) -> Self {
        // Con sitio de sobra: mientras se sirve sonido no se pide memoria.
        Self {
            suenan: Vec::with_capacity(32),
            acabados: Vec::with_capacity(64),
            debajo: 1.0,
            reloj,
        }
    }

    fn callar(&mut self, que: Que) {
        self.reloj.calla();
        for s in self
            .suenan
            .iter_mut()
            .filter(|s| que == Que::Todo || s.es_voz)
        {
            // A lo que no ha empezado no hay que bajarle nada.
            s.queda.get_or_insert(if s.detras { 0.0 } else { 1.0 });
        }
    }

    /// Llena un trozo de salida, en dos pistas entrelazadas, que se empieza a oír en ese momento.
    fn servir(&mut self, salida: &mut [f32], se_oye: Instant) {
        const PASO: f32 = 1.0 / (SE_APAGA * RITMO as f32);
        salida.fill(0.0);
        // Una sola boca: el siguiente trozo entra cuando no queda nadie hablando.
        if !self.suenan.iter().any(|s| s.es_voz && !s.detras)
            && let Some(siguiente) = self.suenan.iter_mut().find(|s| s.detras)
        {
            siguiente.detras = false;
        }
        // Al salir el primer trozo de una frase se sabe cuándo se va a oír entera.
        if let Some(s) = self
            .suenan
            .iter()
            .find(|s| s.frase != 0 && s.va == 0 && !s.detras && s.queda.is_none())
        {
            self.reloj.empieza(s.frase, se_oye);
        }
        let hacia = if self.suenan.iter().any(|s| s.es_voz && s.queda.is_none()) {
            DEBAJO
        } else {
            1.0
        };
        let (antes, cuadros) = (self.debajo, salida.len() / 2);
        self.debajo += (hacia - antes) * (cuadros as f32 / (0.08 * RITMO as f32)).min(1.0);
        for s in self.suenan.iter_mut().filter(|s| !s.detras) {
            for (i, sale) in salida.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                if s.acabado() {
                    break;
                }
                let otros = antes + (self.debajo - antes) * i as f32 / cuadros as f32;
                let fuerza =
                    s.volumen * s.queda.unwrap_or(1.0) * if s.es_voz { 1.0 } else { otros };
                sale[0] += s.datos[s.va * 2] * fuerza;
                sale[1] += s.datos[s.va * 2 + 1] * fuerza;
                s.va += 1;
                s.queda = s.queda.map(|q| q - PASO);
            }
        }
        for m in salida {
            *m = m.clamp(-1.0, 1.0);
        }
        let mut i = 0;
        while i < self.suenan.len() {
            if self.suenan[i].acabado() && self.acabados.len() < self.acabados.capacity() {
                // En orden: los trozos de una frase esperan su vez.
                self.acabados.push(self.suenan.remove(i));
            } else {
                i += 1;
            }
        }
    }
}

type Unidad = *mut c_void;
type Sirve = extern "C" fn(*mut c_void, *mut u32, *const Sello, u32, u32, *mut Huecos) -> i32;

#[repr(C)]
struct QuienEs {
    clase: u32,
    cual: u32,
    fabricante: u32,
    marcas: u32,
    mascara: u32,
}

#[repr(C)]
struct QuienSirve {
    sirve: Sirve,
    dato: *mut c_void,
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioComponentFindNext(desde: *const c_void, quien: *const QuienEs) -> *const c_void;
    fn AudioComponentInstanceNew(cual: *const c_void, sale: *mut Unidad) -> i32;
    fn AudioComponentInstanceDispose(unidad: Unidad) -> i32;
    fn AudioUnitSetProperty(
        unidad: Unidad,
        cual: u32,
        lado: u32,
        parte: u32,
        dato: *const c_void,
        mide: u32,
    ) -> i32;
    fn AudioUnitInitialize(unidad: Unidad) -> i32;
    fn AudioUnitUninitialize(unidad: Unidad) -> i32;
    fn AudioOutputUnitStart(unidad: Unidad) -> i32;
    fn AudioOutputUnitStop(unidad: Unidad) -> i32;
}

/// La salida de sonido del Mac, abierta. Es la que esté puesta: si se conectan unos auriculares, macOS la cambia.
struct Salida {
    unidad: Unidad,
    /// Lo que lee macOS desde su hilo mientras la salida esté abierta.
    _mezcla: Arc<Mutex<Mezcla>>,
}

impl Salida {
    /// Lista para arrancar.
    fn montar(mezcla: &Arc<Mutex<Mezcla>>) -> Option<Self> {
        /// `kAudioUnitProperty_StreamFormat`, `kAudioUnitProperty_SetRenderCallback` y `kAudioUnitScope_Input`.
        const FORMATO: u32 = 8;
        const QUIEN_SIRVE: u32 = 23;
        const ENTRADA: u32 = 1;
        let quien = QuienEs {
            clase: u32::from_be_bytes(*b"auou"),
            cual: u32::from_be_bytes(*b"def "),
            fabricante: u32::from_be_bytes(*b"appl"),
            marcas: 0,
            mascara: 0,
        };
        let formato = Formato::de(2);
        let sirve = QuienSirve {
            sirve,
            dato: Arc::as_ptr(mezcla).cast_mut().cast(),
        };
        let mut unidad = ptr::null_mut();
        // SAFETY: lo que se pasa por puntero vive hasta el final de cada llamada y mide lo que se dice. La mezcla vive
        // tanto como la salida, que guarda un `Arc` y la para antes de soltarlo.
        unsafe {
            let cual = AudioComponentFindNext(ptr::null(), &raw const quien);
            if cual.is_null() || AudioComponentInstanceNew(cual, &raw mut unidad) != 0 {
                return None;
            }
            // Desde aquí, si algo falla, `Drop` la cierra.
            let salida = Self {
                unidad,
                _mezcla: Arc::clone(mezcla),
            };
            let mide = size_of::<Formato>() as u32;
            let bien = AudioUnitSetProperty(
                unidad,
                FORMATO,
                ENTRADA,
                0,
                (&raw const formato).cast(),
                mide,
            ) == 0
                && AudioUnitSetProperty(
                    unidad,
                    QUIEN_SIRVE,
                    ENTRADA,
                    0,
                    (&raw const sirve).cast(),
                    size_of::<QuienSirve>() as u32,
                ) == 0
                && AudioUnitInitialize(unidad) == 0;
            bien.then_some(salida)
        }
    }

    /// Empieza a pedir muestras. Dice si ha podido.
    fn arrancar(&self) -> bool {
        // SAFETY: la unidad está montada y es suya.
        unsafe { AudioOutputUnitStart(self.unidad) == 0 }
    }
}

impl Drop for Salida {
    fn drop(&mut self) {
        // SAFETY: la unidad es suya y no se usa más. Al volver de parar, macOS ya no llama a `sirve`.
        unsafe {
            AudioOutputUnitStop(self.unidad);
            AudioUnitUninitialize(self.unidad);
            AudioComponentInstanceDispose(self.unidad);
        }
    }
}

extern "C" fn sirve(
    dato: *mut c_void,
    _marcas: *mut u32,
    cuando: *const Sello,
    _entrada: u32,
    cuadros: u32,
    huecos: *mut Huecos,
) -> i32 {
    // SAFETY: `dato` es la mezcla que guarda `Salida`; macOS da cuándo se va a oír, y un hueco con sitio para esos cuadros en el formato
    // que se le pidió: dos pistas entrelazadas de coma flotante.
    unsafe {
        let mezcla = &*dato.cast::<Mutex<Mezcla>>();
        let hueco = &(*huecos).uno;
        let cabe = (cuadros as usize * 2).min(hueco.octetos as usize / 4);
        let salida = std::slice::from_raw_parts_mut(hueco.datos.cast::<f32>(), cabe);
        cerrojo(mezcla).servir(salida, (*cuando).instante());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gesto;

    fn tono(cuadros: usize, es_voz: bool) -> Sonando {
        Sonando::nuevo(&vec![0.5; cuadros * 2], 1.0, es_voz)
    }

    #[test]
    fn todos_los_sonidos_se_entienden_y_son_cortos() {
        for sonido in Sonido::TODOS
            .into_iter()
            .chain(Gesto::TODOS.map(Sonido::Undine))
        {
            for toma in sonido.tomas() {
                let m = descomprimir(toma, 2).expect("macOS lo entiende");
                let dura = m.len() as f32 / 2.0 / RITMO as f32;
                let tope = match sonido {
                    Sonido::Entradilla => 7.0,
                    Sonido::Undine(_) => 1.3,
                    _ => 2.3,
                };
                assert!((0.05..tope).contains(&dura), "{sonido:?}: {dura}");
                let pico = m.iter().fold(0.0f32, |p, x| p.max(x.abs()));
                assert!((0.02..0.65).contains(&pico), "{sonido:?}: {pico}");
                // Sin silencio delante: lo que se pulsa suena ya. Lo que crece poco a poco es así.
                let crece = matches!(
                    sonido,
                    Sonido::Logro | Sonido::Papelera | Sonido::Deshace | Sonido::Undine(_)
                );
                let espera = match sonido {
                    Sonido::Entradilla => 400,
                    _ if crece => 60,
                    _ => 8,
                };
                let entra = m
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .position(|c| c[0].abs().max(c[1].abs()) > pico * 0.02);
                assert!(
                    entra.is_some_and(|c| c < RITMO as usize * espera / 1000),
                    "{sonido:?}: {entra:?}"
                );
            }
        }
    }

    #[test]
    fn nunca_la_misma_toma_dos_veces_seguidas() {
        let (mut antes, mut semilla) = (HashMap::new(), 3u64);
        let mut ultima = usize::MAX;
        for _ in 0..200 {
            semilla = semilla.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
            let toma = otra_toma(&mut antes, Sonido::Undine(Gesto::Risa), semilla);
            assert_ne!(toma, ultima);
            ultima = toma;
        }
        assert_eq!(
            otra_toma(&mut antes, Sonido::Tele, 9),
            otra_toma(&mut antes, Sonido::Tele, 8),
            "solo tiene una"
        );
    }

    #[test]
    fn al_callar_se_apaga_sin_salto() {
        let mut m = Mezcla::con(Arc::default());
        m.suenan.push(tono(48_000, true));
        m.suenan.push(tono(48_000, false));
        let mut trozo = [0.0; 1024];
        m.servir(&mut trozo, Instant::now());
        m.callar(Que::Voz);
        let mut antes = trozo[1022];
        for _ in 0..8 {
            m.servir(&mut trozo, Instant::now());
            for c in trozo.as_chunks::<2>().0 {
                assert!((c[0] - antes).abs() < 0.01, "{antes} -> {}", c[0]);
                antes = c[0];
            }
        }
        assert_eq!(m.suenan.len(), 1, "los demás siguen");
        m.callar(Que::Todo);
        for _ in 0..8 {
            m.servir(&mut trozo, Instant::now());
        }
        assert!(m.suenan.is_empty());
        assert!(trozo.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn un_trozo_sigue_al_otro_y_al_callar_no_queda_ninguno() {
        let trozo = |detras| Sonando {
            detras,
            ..tono(1000, true)
        };
        let mut m = Mezcla::con(Arc::default());
        m.suenan.extend([trozo(false), trozo(true), trozo(true)]);
        let mut sale = [0.0; 1024];
        m.servir(&mut sale, Instant::now());
        assert!(sale.iter().all(|x| *x == 0.5), "uno solo a la vez");
        for _ in 0..8 {
            m.servir(&mut sale, Instant::now());
        }
        assert!(m.suenan.is_empty(), "han sonado los tres");
        m.suenan.extend([trozo(false), trozo(true)]);
        m.servir(&mut sale, Instant::now());
        m.callar(Que::Voz);
        for _ in 0..8 {
            m.servir(&mut sale, Instant::now());
        }
        assert!(m.suenan.is_empty());
    }

    #[test]
    fn entre_todos_los_trozos_no_pasa_del_tope() {
        assert_eq!(Boca::Callada.queda(), None);
        assert_eq!(Boca::Nueva.queda(), Some(TOPE));
        let queda = Boca::Hablando(1.0).queda().expect("cabe más");
        assert!((queda - (TOPE - 1.0 - AIRE)).abs() < 1e-6);
        assert_eq!(Boca::Hablando(2.3).queda(), None);
    }

    #[test]
    fn lo_repetido_se_agrupa_y_baja_y_lo_grande_no() {
        let (mut v, t) = (Veces::default(), Instant::now());
        let ms = Duration::from_millis;
        assert_eq!(v.otra(Sonido::Para, t), Some(1.0));
        assert_eq!(v.otra(Sonido::Para, t + ms(40)), None, "a la vez");
        let baja = v.otra(Sonido::Para, t + ms(400)).expect("suena");
        assert!(baja < 0.7);
        assert!(v.otra(Sonido::Para, t + ms(800)).expect("suena") < baja);
        assert_eq!(
            v.otra(Sonido::Para, t + ms(5000)),
            Some(1.0),
            "pasado un rato, como siempre"
        );
        assert_eq!(v.otra(Sonido::Termina, t), Some(1.0));
        assert_eq!(v.otra(Sonido::Termina, t + ms(500)), Some(1.0));
    }

    /// Con el volumen a cero: mide sin que se oiga nada.
    #[test]
    #[ignore = "usa la salida de sonido del Mac"]
    fn el_reloj_va_con_lo_que_suena() {
        let altavoz = Altavoz::default();
        let como = Como {
            idioma: Idioma::Espanol,
            animo: Animo::Contenta,
            medida: Medida::Frase,
            volumen: Volumen::de(0),
        };
        altavoz.va_a_hablar(como.idioma);
        thread::sleep(Duration::from_secs(2));
        let t = Instant::now();
        let una = altavoz.dice("Ya está bajando,".into(), como, Cuando::APrueba);
        let otra = altavoz.sigue(" y tarda muy poco.".into(), como);
        let mut vistas: Vec<(u64, f32, f32)> = Vec::new();
        while t.elapsed() < Duration::from_secs(4) {
            if let Some(va) = altavoz.va()
                && vistas.last().is_none_or(|v| v.0 != va.frase)
            {
                let acaba = va.guion.last().map_or(0.0, |s| s.cuando + s.dura);
                vistas.push((va.frase, t.elapsed().as_secs_f32() - va.segundos, acaba));
            }
            thread::sleep(Duration::from_millis(1));
        }
        println!("{vistas:?}, tarda {:?}", oidos::lo_que_tarda_en_salir());
        let frases: Vec<u64> = vistas.iter().map(|v| v.0).collect();
        assert_eq!(frases, [una, otra]);
        assert!(altavoz.va().is_none());
    }

    /// Abre la salida de verdad con el volumen a cero: mide sin que se oiga nada.
    #[test]
    #[ignore = "usa la salida de sonido del Mac"]
    fn suena_enseguida_y_en_reposo_no_queda_nada() {
        let mezcla = Arc::new(Mutex::new(Mezcla::con(Arc::default())));
        let t = Instant::now();
        drop(Salida::montar(&mezcla));
        println!("preparar, {:?}", t.elapsed());
        for vuelta in 0..2 {
            let t = Instant::now();
            let suena = suelto(Sonido::Envia, 0, 0.0).expect("se entiende");
            let listo = t.elapsed();
            cerrojo(&mezcla).suenan.push(suena);
            let salida = Salida::montar(&mezcla)
                .filter(Salida::arrancar)
                .expect("hay salida");
            let abierta = t.elapsed();
            while cerrojo(&mezcla).suenan.first().is_some_and(|s| s.va == 0) {
                assert!(
                    t.elapsed() < Duration::from_secs(3),
                    "no ha llegado a sonar"
                );
                thread::sleep(Duration::from_micros(200));
            }
            println!(
                "{vuelta}: descomprimido {listo:?}, abierta {abierta:?}, sonando {:?}",
                t.elapsed()
            );
            // Con la salida ya abierta.
            let t = Instant::now();
            cerrojo(&mezcla).suenan.clear();
            let otro = suelto(Sonido::Sigue, 0, 0.0).expect("se entiende");
            cerrojo(&mezcla).suenan.push(otro);
            while cerrojo(&mezcla).suenan.first().is_some_and(|s| s.va == 0) {
                assert!(
                    t.elapsed() < Duration::from_secs(3),
                    "no ha llegado a sonar"
                );
                thread::sleep(Duration::from_micros(200));
            }
            println!("{vuelta}: el siguiente, {:?}", t.elapsed());
            drop(salida);
        }
        let altavoz = Altavoz::default();
        let t = Instant::now();
        let como = Como {
            idioma: Idioma::Espanol,
            animo: Animo::Contenta,
            medida: Medida::Frase,
            volumen: Volumen(0.0),
        };
        altavoz.dice("Ya ha terminado.".into(), como, Cuando::APrueba);
        println!("encargar cuesta {:?}", t.elapsed());
        assert!(altavoz.en_marcha());
        thread::sleep(Duration::from_secs(5));
        assert!(!altavoz.en_marcha(), "se ha ido solo");
    }
}

//! Hojear un vídeo sin abrirlo: al señalarlo va pasando por unos cuantos momentos suyos, y moviendo el puntero de lado a
//! lado se elige cuál.
//!
//! Los fotogramas los saca otro proceso como el del reproductor, encerrado igual y sin sonido, saltando a los que ya
//! vienen enteros en el archivo. Solo del vídeo que se señala, de uno en uno, y se corta en cuanto el puntero se va. Salen
//! del archivo que la persona ya tiene: ni se pide un trozo que falte ni se pregunta nada a nadie.
//!
//! Se guardan pequeños, con un nombre que no dice de qué son. Los de lo que es de Adultos o se pidió en privado, solo en
//! memoria.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use rune::{Live, Pixels, Tx};
use tokio::sync::mpsc::UnboundedReceiver;
use undaload_engines::EngineKind;
use undaload_engines::emision::Emision;
use undaload_engines::manager::EngineManager;
use undaload_engines::servidores::es_de_servidor;
use undaload_reproductor::{Cuadro, Imagen, Lanzador, Orden, Reproductor, Suceso};

use crate::biblioteca::{self, Clase, Ficha};
use crate::caratulas;
use crate::continuar::Tarjeta;
use crate::descarga::{self, Acceso};
use crate::reproduccion;
use crate::runtime::{Buzon, Evento};
use crate::state::{Fila, State};

/// En cuántos se reparte un vídeo.
pub(crate) const MOMENTOS: usize = 10;
/// Lo que se ve cada uno.
const CADA: f64 = 0.7;
/// Lo que tiene que estarse encima antes de empezar: al pasar de largo no se abre nada.
const AL_POSARSE: f64 = 0.06;
/// Tras elegir uno con el puntero, lo que se queda quieto antes de seguir solo.
const TRAS_ELEGIR: f64 = 1.6;
/// El proceso se suelta al llevar esto sin usarse: pasar de una portada a la de al lado no arranca otro.
const SIN_USAR: Duration = Duration::from_secs(15);
/// Un salto que tarda más no va a llegar.
const PLAZO: Duration = Duration::from_secs(3);
/// Lo que miden guardados: lo que ocupa una portada en una pantalla Retina.
const ANCHO: u32 = 480;
const ALTO: u32 = 270;
/// Lo que ocupan en el disco, en bytes.
const EN_DISCO: u64 = 80 << 20;
/// De cuántos vídeos se quedan abiertos: unos 5 MB cada uno.
const EN_MEMORIA: usize = 6;
/// Con menos de estos que valgan, se enseñan también los dudosos: hay vídeos que son casi todo letras.
const POCOS: usize = 3;

/// Qué se señala.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cual {
    /// Uno de la Biblioteca.
    Suyo(i64),
    /// Una descarga, aunque no haya acabado.
    Descarga(String),
    /// Una obra de «Continuar viendo».
    Continuar(String),
}

/// Un vídeo del que se pueden sacar momentos.
#[derive(Clone, Debug)]
struct Video {
    /// Con qué se recuerdan los suyos.
    clave: String,
    id: String,
    /// Cuál de los de su descarga, si se sabe.
    indice: Option<usize>,
    /// Su archivo, si ya está entero.
    ruta: Option<PathBuf>,
    /// Los suyos no se escriben en el disco.
    callado: bool,
}

impl Video {
    /// Con qué nombre se guarda uno de sus momentos. Los que no llevan la «b» se sacaron con sus franjas negras.
    fn guardado(&self, i: usize) -> String {
        format!("{}-{i}b", self.clave)
    }
}

/// En qué está uno de los momentos.
#[derive(Debug, Default)]
enum Momento {
    #[default]
    Falta,
    Hay(Pixels),
    /// Ahí no hay nada que enseñar: un fundido, un rótulo o lo mismo que en el anterior.
    Nada,
}

/// Los de un vídeo.
#[derive(Debug)]
struct Tira {
    clave: String,
    callada: bool,
    momentos: [Momento; MOMENTOS],
}

impl Tira {
    fn hay(&self, i: usize) -> Option<&Pixels> {
        match &self.momentos[i] {
            Momento::Hay(suyo) => Some(suyo),
            _ => None,
        }
    }

    /// El que hay más cerca de ese.
    fn cerca(&self, i: usize) -> Option<usize> {
        (0..MOMENTOS)
            .filter(|n| self.hay(*n).is_some())
            .min_by_key(|n| n.abs_diff(i))
    }

    /// El que va después, dando la vuelta.
    fn despues(&self, i: usize) -> Option<usize> {
        (1..MOMENTOS)
            .map(|n| (i + n) % MOMENTOS)
            .find(|n| self.hay(*n).is_some())
    }
}

/// Lo que se está señalando.
#[derive(Debug)]
struct Senalado {
    cual: Cual,
    /// En qué sitio de la ventana: la misma obra puede verse en dos.
    donde: &'static str,
    /// Dónde está su fila en la ventana, si sus momentos salen junto a ella.
    fila: Option<Cell<[f32; 4]>>,
    video: Video,
    numero: u64,
    desde: Option<f64>,
    empezado: bool,
    /// El que se ve, y el de antes, que se funde con él.
    puesto: Option<usize>,
    antes: Option<usize>,
    cambio: f64,
    /// Por dónde va el puntero, de 0 a 1, y si acaba de moverse.
    puntero: Option<f32>,
    movido: Cell<bool>,
    elegido: Option<f64>,
    /// El que hace más falta, para sacarlo antes.
    quiere: Arc<AtomicUsize>,
    tarea: Option<tokio::task::AbortHandle>,
    /// La última vuelta de la ventana en la que se ha dibujado.
    vista: Cell<u64>,
}

impl Drop for Senalado {
    fn drop(&mut self) {
        if let Some(tarea) = &self.tarea {
            tarea.abort();
        }
    }
}

/// Los momentos que se enseñan y los que se recuerdan.
#[derive(Debug)]
pub struct Hojeo {
    senalado: Option<Senalado>,
    /// Los últimos que se han mirado, el de ahora al final.
    tiras: Vec<Tira>,
    vivo: Arc<tokio::sync::Mutex<Option<Vivo>>>,
    /// Cuántas veces se ha usado el proceso: si no cambia, es que ya no hace falta.
    usos: Arc<AtomicU64>,
    /// Por dónde va, de 0 a 1.
    pub(crate) raya: Live<f32>,
    vuelta: Cell<u64>,
    guardados: u32,
    /// El reproductor que ponen las pruebas.
    #[cfg(test)]
    de_prueba: Option<Lanzador>,
}

impl Default for Hojeo {
    fn default() -> Self {
        Self {
            senalado: None,
            tiras: Vec::new(),
            vivo: Arc::default(),
            usos: Arc::default(),
            raya: Live::new(0.0),
            vuelta: Cell::new(0),
            guardados: 0,
            #[cfg(test)]
            de_prueba: None,
        }
    }
}

/// Lo que se ve de un vídeo que se señala.
pub(crate) struct Hoja<'a> {
    /// El de ahora, con su número.
    pub ahora: (usize, &'a Pixels),
    /// El de antes, que sigue debajo mientras se funden.
    pub antes: Option<(usize, &'a Pixels)>,
}

impl Hojeo {
    /// La ventana se vuelve a componer: lo que no se dibuje desde ahora ya no se ve.
    pub(crate) fn otra_vuelta(&self) {
        self.vuelta.set(self.vuelta.get() + 1);
    }

    /// Hay algo señalado.
    pub(crate) fn activo(&self) -> bool {
        self.senalado.is_some()
    }

    /// Lo que se enseña junto a la fila que se señala, y dónde está ella.
    pub(crate) fn de_una_fila(&self) -> Option<(Hoja<'_>, [f32; 4])> {
        let x = self.senalado.as_ref()?;
        let marco = x.fila.as_ref()?.get();
        Some((self.la_de(x)?, marco)).filter(|(_, m)| m[2] > 0.0)
    }

    /// Tapa ahora mismo la imagen de eso, con su raya de por dónde va: la de por dónde se iba sobra.
    pub(crate) fn tapa(&self, cual: Option<&Cual>, donde: &str) -> bool {
        cual.is_some_and(|cual| self.hoja(cual, donde).is_some())
    }

    fn tira(&self, clave: &str) -> Option<&Tira> {
        self.tiras.iter().find(|t| t.clave == clave)
    }

    /// Lo que se enseña en ese sitio, si es lo que se señala.
    pub(crate) fn hoja(&self, cual: &Cual, donde: &str) -> Option<Hoja<'_>> {
        let x = self
            .senalado
            .as_ref()
            .filter(|x| x.donde == donde && x.cual == *cual)?;
        x.vista.set(self.vuelta.get());
        self.la_de(x)
    }

    fn la_de(&self, x: &Senalado) -> Option<Hoja<'_>> {
        let tira = self.tira(&x.video.clave)?;
        let de = |i: usize| Some((i, tira.hay(i)?));
        Some(Hoja {
            ahora: de(x.puesto?)?,
            antes: x.antes.and_then(de),
        })
    }

    /// Se ha dibujado la fila de uno: si es la que se señala, sigue a la vista.
    pub(crate) fn se_ve_la_fila(&self, cual: &Cual, donde: &str) -> bool {
        let suya = self.senalado.as_ref();
        let suya = suya.filter(|x| x.donde == donde && x.cual == *cual);
        if let Some(x) = suya {
            x.vista.set(self.vuelta.get());
        }
        suya.is_some()
    }

    /// Dónde ha quedado la fila que se señala.
    pub(crate) fn colocar(&self, marco: [f32; 4]) {
        if let Some(fila) = self.senalado.as_ref().and_then(|x| x.fila.as_ref()) {
            fila.set(marco);
        }
    }

    /// Suelta los de lo que no se escribe en el disco: se ha cerrado el candado.
    pub(crate) fn olvidar_callados(&mut self) {
        self.senalado.take_if(|x| x.video.callado);
        self.tiras.retain(|t| !t.callada);
    }
}

/// ¿Es un vídeo del que se puedan sacar momentos? Se pregunta de cada portada que se dibuja: no toca el disco.
pub(crate) fn se_hojea(s: &State, f: &Ficha) -> bool {
    let de_video = matches!(f.l.clase, Clase::Peliculas | Clase::Series | Clase::Videos);
    // Lo de iCloud habría que traerlo, y lo de un servidor, pedírselo.
    if !de_video || f.e.paquete || f.e.falta || f.e.en_nube || es_de_servidor(&f.e.ruta) {
        return false;
    }
    let fila = f.e.descarga.as_deref().and_then(|d| s.fila_por_id(d));
    biblioteca::acceso(s, fila.as_ref(), &f.e) == Acceso::Libre
}

/// Lo mismo de una descarga: con algo ya bajado basta.
pub(crate) fn se_hojea_la_fila(s: &State, f: &Fila) -> bool {
    let ruta = f.ruta.as_deref().unwrap_or(&f.nombre);
    let ruta = std::path::Path::new(ruta.strip_suffix(".parcial").unwrap_or(ruta));
    let de_video = matches!(s.para_ver.get(&f.id), Some(reproduccion::Clase::Video))
        || reproduccion::Clase::de(ruta) == Some(reproduccion::Clase::Video);
    de_video
        && f.motor != EngineKind::Amule
        && f.progreso > 0.0
        && !s.en_disco.contains_key(&f.id)
        && descarga::acceso(s, f) == Acceso::Libre
}

fn el_suyo(s: &State, f: &Ficha) -> Video {
    let fila = f.e.descarga.as_deref();
    Video {
        clave: huella(&crate::visor::clave_de(
            &f.e.ruta,
            f.e.tamano,
            f.e.modificado,
        )),
        id: fila.map_or_else(
            || format!("{}{}", reproduccion::SUYO, f.e.ruta.display()),
            str::to_owned,
        ),
        indice: None,
        ruta: Some(f.e.ruta.clone()),
        callado: f.adulta || fila.is_some_and(|id| crate::fuera::se_pidio_en_privado(s, id)),
    }
}

fn video(s: &State, cual: &Cual) -> Option<Video> {
    match cual {
        Cual::Suyo(id) => {
            let f = s.biblioteca.ficha(*id).filter(|f| se_hojea(s, f))?;
            Some(el_suyo(s, f))
        }
        Cual::Descarga(id) => {
            let fila = s.fila_por_id(id).filter(|f| se_hojea_la_fila(s, f))?;
            // Entera y en la Biblioteca, es el mismo vídeo.
            let suya = s.biblioteca.de_descarga(id).filter(|f| se_hojea(s, f));
            if let Some(f) = suya.filter(|_| fila.terminada()) {
                return Some(el_suyo(s, f));
            }
            Some(a_medias(id, None))
        }
        Cual::Continuar(obra) => {
            let t = s.continuar.tarjetas.iter().find(|t| t.obra == *obra)?;
            let sitio = t.sitio.as_ref().filter(|_| se_hojea_la_tarjeta(t))?;
            let es = |f: &&Arc<Ficha>| {
                f.e.ruta == sitio.ruta
                    || f.e.descarga.as_ref() == Some(&sitio.id) && f.e.ruta.ends_with(&sitio.ruta)
            };
            if let Some(f) = s.biblioteca.fichas.iter().find(es) {
                return se_hojea(s, f).then(|| el_suyo(s, f));
            }
            // Uno de la persona que la Biblioteca aún no tiene: no se sabe si es de adultos, y no se guarda.
            if sitio.ruta.is_absolute() {
                return Some(Video {
                    ruta: Some(sitio.ruta.clone()),
                    ..a_medias(&sitio.id, None)
                });
            }
            let suya = s.fila_por_id(&sitio.id)?;
            se_hojea_la_fila(s, &suya).then(|| a_medias(&sitio.id, Some(sitio.indice)))
        }
    }
}

/// Uno que aún baja, o que la Biblioteca no tiene. Va cambiando: no se guarda.
fn a_medias(id: &str, indice: Option<usize>) -> Video {
    Video {
        clave: format!("bajando:{id}:{}", indice.unwrap_or_default()),
        id: id.to_owned(),
        indice,
        ruta: None,
        callado: true,
    }
}

/// ¿Es de un vídeo que se tiene? Lo que se ve sin descargar habría que pedirlo.
pub(crate) fn se_hojea_la_tarjeta(t: &Tarjeta) -> bool {
    use crate::continuar::Como;
    let suyo = |x: &crate::continuar::Sitio| !es_de_servidor(&x.ruta);
    !t.de_audio
        && matches!(t.como, Como::Lista | Como::EnPausa)
        && !t.obra.starts_with(reproduccion::EN_LINEA)
        && t.sitio.as_ref().is_some_and(suyo)
}

fn huella(que: &str) -> String {
    undaload_engines::hash::sha256_bytes(format!("momentos\0{que}").as_bytes())[..32].to_owned()
}

/// El puntero llega a un vídeo, o se va de él. Con `en_fila`, sus momentos salen junto a la suya.
pub(crate) fn senalar(
    s: &mut State,
    cual: &Cual,
    (donde, en_fila): (&'static str, bool),
    dentro: bool,
    tx: &mut Tx,
) {
    let es = |x: &Senalado| x.cual == *cual && x.donde == donde;
    if !dentro {
        if s.hojeo.senalado.take_if(|x| es(x)).is_some() {
            tx.request_poll();
        }
        return;
    }
    if s.hojeo.senalado.as_ref().is_some_and(es) {
        return;
    }
    let Some(video) = video(s, cual) else { return };
    let numero = s.entorno.numero();
    s.hojeo.raya.set(0.0);
    s.hojeo.senalado = Some(Senalado {
        cual: cual.clone(),
        donde,
        fila: en_fila.then(Cell::default),
        video,
        numero,
        desde: None,
        empezado: false,
        puesto: None,
        antes: None,
        cambio: 0.0,
        puntero: None,
        movido: Cell::new(false),
        elegido: None,
        quiere: Arc::default(),
        tarea: None,
        vista: Cell::new(s.hojeo.vuelta.get()),
    });
    tx.request_poll();
}

/// El puntero se mueve por encima: por dónde va dice qué momento.
pub(crate) fn mover(s: &mut State, donde: &str, parte: f32, tx: &mut Tx) {
    let Some(x) = s.hojeo.senalado.as_mut().filter(|x| x.donde == donde) else {
        return;
    };
    let parte = parte.clamp(0.0, 0.999);
    // Al entrar también se mueve, y eso no es elegir.
    let estaba = x.puntero.get_or_insert(parte);
    let toca = |p: f32| (p * MOMENTOS as f32) as usize;
    if toca(*estaba) == toca(parte) {
        tx.live_only();
        return;
    }
    x.puntero = Some(parte);
    x.movido.set(true);
    x.quiere.store(toca(parte), Ordering::Relaxed);
    tx.request_poll();
}

/// Cambia el momento cuando toca, y suelta lo que ya no se señala. Con `calma` solo cambia al mover el puntero. Dice si hay
/// que volver a componer la ventana.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool, calma: bool, tx: &mut Tx) -> bool {
    let vuelta = s.hojeo.vuelta.get();
    // Al cambiar de sección se va de debajo del puntero sin que salga.
    let sobra = |x: &mut Senalado| !visible || vuelta > x.vista.get() + 1;
    if s.hojeo.senalado.take_if(sobra).is_some() {
        return true;
    }
    let Some(x) = &mut s.hojeo.senalado else {
        return false;
    };
    let lleva = ahora - *x.desde.get_or_insert(ahora);
    if !x.empezado {
        if lleva < AL_POSARSE {
            espera(tx, AL_POSARSE - lleva);
            return false;
        }
        x.empezado = true;
        empezar(s);
    }
    let h = &mut s.hojeo;
    let Some(x) = &mut h.senalado else {
        return false;
    };
    let Some(tira) = h.tiras.iter().find(|t| t.clave == x.video.clave) else {
        return false;
    };
    let elegido = x.movido.take();
    if elegido {
        x.elegido = Some(ahora);
    }
    let del_puntero = x.puntero.map(|p| (p * MOMENTOS as f32) as usize);
    let esperando = x.elegido.is_some_and(|t| ahora - t < TRAS_ELEGIR);
    let toca = match x.puesto {
        // El primero que haya, sin esperar a su turno.
        None => tira.cerca(del_puntero.filter(|_| x.elegido.is_some()).unwrap_or(0)),
        Some(_) if esperando || calma => {
            let cual = del_puntero.filter(|_| x.elegido.is_some());
            cual.and_then(|i| tira.cerca(i)).or(x.puesto)
        }
        Some(i) if ahora - x.cambio >= CADA => tira.despues(i).or(x.puesto),
        otro => otro,
    };
    // Sin otro al que pasar no hay a qué esperar: el que llegue despierta a la ventana.
    if !calma
        && let Some(i) = toca
        && tira.despues(i).is_some()
    {
        let queda = if esperando {
            x.elegido.map_or(CADA, |t| t + TRAS_ELEGIR - ahora)
        } else if toca == x.puesto {
            x.cambio + CADA - ahora
        } else {
            CADA
        };
        espera(tx, queda);
    }
    if toca == x.puesto {
        return false;
    }
    x.antes = x.puesto;
    x.puesto = toca;
    x.cambio = ahora;
    if let Some(i) = toca {
        h.raya.set((i + 1) as f32 / MOMENTOS as f32);
    }
    true
}

fn espera(tx: &mut Tx, cuanto: f64) {
    crate::reloj::Reloj::Hojear.en(tx, Duration::from_secs_f64(cuanto.max(0.01)));
}

/// Pide los que falten del que se señala.
fn empezar(s: &mut State) {
    let lanzador = reproduccion::lanzador_de_muestra(s);
    let carpeta = s.entorno.junto_a_ajustes("momentos");
    let guarda = !s.preferencias.privada;
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let h = &mut s.hojeo;
    #[cfg(test)]
    let lanzador = h.de_prueba.clone().or(lanzador);
    let Some(x) = &mut h.senalado else { return };
    // La de ahora, al final; las que hace más que no se miran se sueltan.
    let suya = h.tiras.iter().position(|t| t.clave == x.video.clave);
    let tira = suya.map_or_else(
        || Tira {
            clave: x.video.clave.clone(),
            callada: x.video.callado,
            momentos: Default::default(),
        },
        |i| h.tiras.remove(i),
    );
    let faltan = std::array::from_fn(|i| matches!(tira.momentos[i], Momento::Falta));
    h.tiras.push(tira);
    let sobran = h.tiras.len().saturating_sub(EN_MEMORIA);
    h.tiras.drain(..sobran);
    if !faltan.contains(&true) {
        return;
    }
    let encargo = Encargo {
        numero: x.numero,
        carpeta: carpeta.filter(|_| !x.video.callado),
        guarda,
        video: x.video.clone(),
        faltan,
        quiere: Arc::clone(&x.quiere),
        lanzador,
        motores,
        buzon,
    };
    let (vivo, usos) = (Arc::clone(&h.vivo), Arc::clone(&h.usos));
    let turno = usos.fetch_add(1, Ordering::Relaxed) + 1;
    x.tarea = Some(s.entorno.lanzar_cortable({
        let vivo = Arc::clone(&vivo);
        async move {
            encargo.sacar(&vivo).await;
        }
    }));
    s.entorno.lanzar(async move {
        tokio::time::sleep(SIN_USAR).await;
        // Si se ha vuelto a usar, lo soltará quien lo haya usado después.
        if usos.load(Ordering::Relaxed) == turno {
            *vivo.lock().await = None;
        }
    });
}

/// Ha llegado un momento de lo que se señala; nada, si ahí no hay qué enseñar.
pub(crate) fn recibir(s: &mut State, numero: u64, i: usize, puntos: Option<(u32, u32, Vec<u8>)>) {
    let h = &mut s.hojeo;
    let Some(x) = h.senalado.as_ref().filter(|x| x.numero == numero) else {
        return;
    };
    let clave = &x.video.clave;
    if let Some(tira) = h.tiras.iter_mut().find(|t| t.clave == *clave)
        && let Some(suyo) = tira.momentos.get_mut(i)
    {
        *suyo = puntos.map_or(Momento::Nada, |(ancho, alto, rgba)| {
            Momento::Hay(Pixels::from_rgba(ancho, alto, rgba))
        });
    }
    h.guardados += 1;
    if h.guardados % 200 == 1
        && let Some(carpeta) = s.entorno.junto_a_ajustes("momentos")
    {
        s.entorno.en_fila(move || {
            caratulas::barrer(&carpeta, &std::collections::HashSet::new(), EN_DISCO);
        });
    }
}

/// El proceso que saca los fotogramas, abierto y a la espera.
#[derive(Debug)]
struct Vivo {
    reproductor: Reproductor,
    sucesos: UnboundedReceiver<Suceso>,
    puerto: u16,
}

impl Vivo {
    async fn arrancar(lanzador: &Lanzador, puerto: u16) -> Option<Self> {
        let (envio, sucesos) = tokio::sync::mpsc::unbounded_channel();
        let contar = move |suceso| {
            let _ = envio.send(suceso);
        };
        let reproductor = Reproductor::arrancar(lanzador, puerto, contar, None).ok()?;
        let mut suyo = Self {
            reproductor,
            sucesos,
            puerto,
        };
        while !matches!(suyo.siguiente(PLAZO * 4).await?, Suceso::Listo) {}
        Some(suyo)
    }

    /// Al tamaño que hace falta para que, quitadas las franjas, lo que quede siga siendo nítido.
    fn pedir_sin(&mut self, [lados, arriba]: [f64; 2]) {
        let queda = 1.0 - 2.0 * f64::max(lados, arriba);
        let a = |mide: u32| (f64::from(mide) / queda.max(0.5)).round() as u32;
        self.reproductor.ordenar(Orden::Tamano {
            ancho: a(ANCHO),
            alto: a(ALTO),
        });
    }

    /// Lo siguiente que cuente. Nada si no dice nada o ya no está.
    async fn siguiente(&mut self, plazo: Duration) -> Option<Suceso> {
        let suceso = tokio::time::timeout(plazo, self.sucesos.recv()).await;
        suceso
            .ok()
            .flatten()
            .filter(|s| !matches!(s, Suceso::Fallo(_) | Suceso::Muerto))
    }

    /// Abre otro vídeo. Dice lo que dura y su forma.
    async fn abrir(&mut self, url: &str) -> Option<(f64, Option<f64>)> {
        // Lo que quedara del anterior.
        while self.sucesos.try_recv().is_ok() {}
        self.pedir_sin([0.0; 2]);
        self.reproductor.ordenar(Orden::Abrir {
            url: url.to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: true,
            lista: false,
            de_audio: false,
        });
        let (mut abierto, mut dura, mut forma) = (false, None, None);
        loop {
            match self.siguiente(PLAZO).await? {
                Suceso::Abierto(_) => abierto = true,
                Suceso::Duracion(d) if d > 0.0 => dura = Some(d),
                Suceso::Proporcion(p) => forma = Some(p),
                // El del principio llega con todo lo demás ya dicho.
                Suceso::Cuadro(_) if abierto => return Some((dura?, forma)),
                _ => {}
            }
        }
    }

    /// Va al fotograma clave más cercano a ese segundo y lo trae.
    async fn ir(&mut self, segundo: f64) -> Option<Cuadro> {
        /// Sin otro aviso en este rato, el fotograma que haya llegado es el suyo.
        const POR_SI_ACASO: Duration = Duration::from_millis(400);
        self.reproductor.ordenar(Orden::Ir {
            segundo,
            exacto: false,
        });
        // Al abrir y al saltar puede llegar alguno más del sitio de antes: el bueno viene detrás de decir adónde va.
        let (mut en_camino, mut suelto) = (false, false);
        loop {
            let plazo = if suelto { POR_SI_ACASO } else { PLAZO };
            match self.siguiente(plazo).await {
                Some(Suceso::Tiempo(t)) if (t - segundo).abs() < 0.5 => en_camino = true,
                Some(Suceso::Cuadro(_)) if en_camino => break,
                Some(Suceso::Cuadro(_)) => suelto = true,
                Some(_) => {}
                None if suelto => break,
                None => return None,
            }
        }
        self.reproductor.cuadro()
    }
}

struct Encargo {
    numero: u64,
    /// Dónde se guardan; nada, si no se guardan.
    carpeta: Option<PathBuf>,
    /// Con la búsqueda privada se usan los que haya sin que se note, y no se deja ninguno nuevo.
    guarda: bool,
    video: Video,
    faltan: [bool; MOMENTOS],
    quiere: Arc<AtomicUsize>,
    lanzador: Option<Lanzador>,
    motores: Arc<EngineManager>,
    buzon: Buzon,
}

impl Encargo {
    fn enviar(&mut self, i: usize, puntos: Option<(u32, u32, Vec<u8>)>) {
        self.faltan[i] = false;
        self.buzon.enviar(Evento::Hojeado(self.numero, i, puntos));
    }

    /// El que toca: el que se señala o, si ya está, el que va detrás.
    fn toca(&self) -> Option<usize> {
        let quiere = self.quiere.load(Ordering::Relaxed);
        (0..MOMENTOS)
            .map(|n| (quiere + n) % MOMENTOS)
            .find(|i| self.faltan[*i])
    }

    async fn sacar(mut self, vivo: &tokio::sync::Mutex<Option<Vivo>>) {
        self.del_disco().await;
        if !self.faltan.contains(&true) {
            return;
        }
        let Some(lanzador) = self.lanzador.clone() else {
            return;
        };
        let Some((emision, indice)) = self.emitir().await else {
            return;
        };
        let mut vivo = vivo.lock().await;
        if vivo.as_ref().is_none_or(|v| v.puerto != emision.puerto()) {
            *vivo = Vivo::arrancar(&lanzador, emision.puerto()).await;
        }
        let Some(v) = vivo.as_mut() else { return };
        if self.con(v, &emision, indice).await.is_none() {
            // No contesta o el archivo no se deja: el siguiente empieza con uno nuevo.
            *vivo = None;
        }
    }

    /// Los que ya se sacaron otro día.
    async fn del_disco(&mut self) {
        let Some(carpeta) = self.carpeta.clone() else {
            return;
        };
        let guarda = self.guarda;
        let quiere = self.quiere.load(Ordering::Relaxed);
        for i in (0..MOMENTOS).map(|n| (quiere + n) % MOMENTOS) {
            if !self.faltan[i] {
                continue;
            }
            let ruta = caratulas::archivo(&carpeta, &self.video.guardado(i));
            let leida = tokio::task::spawn_blocking(move || {
                let bytes = caratulas::leer_guardada(&ruta, guarda)?;
                // Vacío es que ahí no había nada que enseñar.
                Some((!bytes.is_empty()).then(|| caratulas::abrir(&bytes)))
            });
            match leida.await.ok().flatten() {
                Some(None) => self.enviar(i, None),
                Some(Some(Some(puntos))) => self.enviar(i, Some(puntos)),
                _ => {}
            }
        }
    }

    /// Una dirección suya que solo da lo que ya hay, y cuál de sus archivos es.
    async fn emitir(&self) -> Option<(Emision, usize)> {
        let (id, motores) = (&self.video.id, &self.motores);
        if let Some(ruta) = &self.video.ruta {
            let suya = motores.emitir_hecho(id, ruta).await.ok()?;
            return Some((suya.muestra().ok()?, 0));
        }
        if let Some(indice) = self.video.indice {
            let suya = motores.emitir(id, indice).await.ok()?;
            return Some((suya.muestra().ok()?, indice));
        }
        let archivos = motores.detalle(id).await.map(|d| d.archivos);
        let de_video = |ruta: &std::path::Path| {
            reproduccion::Clase::de(ruta) == Some(reproduccion::Clase::Video)
        };
        let indice = archivos
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.elegido && de_video(&a.ruta))
            .max_by_key(|a| a.bajado)
            .map_or(0, |a| a.indice);
        let suya = motores.emitir(id, indice).await.ok()?;
        Some((suya.muestra().ok()?, indice))
    }

    async fn con(&mut self, v: &mut Vivo, emision: &Emision, indice: usize) -> Option<()> {
        let (dura, forma) = v.abrir(emision.url()).await?;
        let franjas = self.franjas(v, emision, indice, (dura, forma)).await?;
        if franjas != [0.0; 2] {
            v.pedir_sin(franjas);
        }
        let (de, cada) = reparto(dura);
        let mut dudosos: Vec<(usize, Imagen)> = Vec::new();
        let mut vacios = Vec::new();
        let mut buenos: Vec<Imagen> = Vec::new();
        while let Some(i) = self.toca() {
            let mut mejor = None;
            let mut sin_datos = false;
            // Si cae en un fundido o en un rótulo, un poco más allá habrá algo.
            for corrido in [0.5, 0.8, 0.2] {
                let segundo = de + (i as f64 + corrido) * cada;
                if self.video.ruta.is_none()
                    && !self.motores.hay_en(&self.video.id, indice, segundo / dura)
                {
                    sin_datos = true;
                    continue;
                }
                let imagen = match v.ir(segundo).await {
                    Some(c) => {
                        en_otro_hilo(move || c.reducir_sin(forma, franjas, ANCHO, ALTO)).await
                    }
                    None => None,
                };
                if emision.ha_faltado() {
                    sin_datos = true;
                    // Se ha topado con un trozo que falta: para seguir hay que volver a abrirlo.
                    if imagen.is_none() {
                        v.abrir(emision.url()).await?;
                    }
                    continue;
                }
                let imagen = imagen?;
                // Con pocos fotogramas clave, dos sitios dan el mismo.
                if imagen.oscura() || buenos.contains(&imagen) {
                    continue;
                }
                if imagen.lisa() {
                    dudosos.push((i, imagen));
                    continue;
                }
                mejor = Some(imagen);
                break;
            }
            match mejor {
                Some(imagen) => {
                    self.guardar(i, Some(&imagen)).await;
                    self.enviar(i, Some(en_rgba(&imagen)));
                    buenos.push(imagen);
                }
                None if sin_datos => self.faltan[i] = false,
                None => {
                    vacios.push(i);
                    self.enviar(i, None);
                }
            }
        }
        dudosos.dedup_by_key(|(i, _)| *i);
        let caben = POCOS.saturating_sub(buenos.len());
        for (i, imagen) in dudosos.into_iter().take(caben) {
            self.guardar(i, Some(&imagen)).await;
            self.enviar(i, Some(en_rgba(&imagen)));
            vacios.retain(|n| *n != i);
        }
        for i in vacios {
            self.guardar(i, None).await;
        }
        Some(())
    }

    /// Las franjas negras que trae el propio vídeo, miradas una vez: las que están en varios sitios suyos. Un cielo de noche
    /// es de uno solo.
    async fn franjas(
        &self,
        v: &mut Vivo,
        emision: &Emision,
        indice: usize,
        (dura, forma): (f64, Option<f64>),
    ) -> Option<[f64; 2]> {
        let mut hay: Option<[f64; 2]> = None;
        for parte in [0.3, 0.5, 0.7] {
            if self.video.ruta.is_none() && !self.motores.hay_en(&self.video.id, indice, parte) {
                continue;
            }
            let cuadro = v.ir(dura * parte).await;
            if emision.ha_faltado() {
                if cuadro.is_none() {
                    v.abrir(emision.url()).await?;
                }
                continue;
            }
            let cuadro = cuadro?;
            if let Some([x, y]) = en_otro_hilo(move || cuadro.franjas(forma)).await {
                let suyas = hay.map_or([x, y], |[a, b]| [a.min(x), b.min(y)]);
                hay = Some(suyas);
                if suyas == [0.0; 2] {
                    break;
                }
            }
        }
        Some(hay.unwrap_or_default())
    }

    async fn guardar(&self, i: usize, imagen: Option<&Imagen>) {
        let Some(carpeta) = self.carpeta.clone().filter(|_| self.guarda) else {
            return;
        };
        let (clave, imagen) = (self.video.guardado(i), imagen.cloned());
        let _ = tokio::task::spawn_blocking(move || match imagen {
            Some(imagen) => {
                caratulas::escribir(Some(&carpeta), &clave, &imagen);
            }
            None => {
                let vacio = caratulas::archivo(&carpeta, &clave);
                // Solo recuerda que ahí no hay imagen: sin ello, la próxima vez se vuelve a mirar.
                let _ = undaload_engines::guardado::guardar(&vacio, &[]);
            }
        })
        .await;
    }
}

async fn en_otro_hilo<T: Send + 'static>(
    hacer: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(hacer).await.ok()?
}

fn en_rgba(i: &Imagen) -> (u32, u32, Vec<u8>) {
    let puntos = i.rgb.as_chunks::<3>().0;
    let rgba = puntos.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]);
    (i.ancho, i.alto, rgba.collect())
}

/// Desde qué segundo se reparten y cuánto le toca a cada uno: sin las cabeceras del principio ni los créditos del final.
fn reparto(dura: f64) -> (f64, f64) {
    let (de, hasta) = ((dura * 0.08).min(120.0), (dura * 0.1).min(420.0));
    (de, (dura - de - hasta) / MOMENTOS as f64)
}

#[cfg(test)]
mod pruebas;

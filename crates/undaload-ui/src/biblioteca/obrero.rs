//! El trabajo de fondo de la Biblioteca: lee el índice al abrir, sin tocar el disco, y después lo pone al día
//! con lo que termina de bajar y con lo que macOS avisa que ha cambiado.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use undaload_engines::biblioteca::diario::Estado;
use undaload_engines::biblioteca::{Hondo, datos};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::fsevents::{self, Cambio, Vigilante};
use undaload_engines::manager::EngineManager;
use undaload_engines::salud::volumen_ausente;
use undaload_engines::store::{Coleccion, Elemento, Raiz, Store};
use undaload_engines::tinta::{self, Aparato};
use undaload_engines::volumenes;

use super::acciones::Vuelta;
use super::cambios::Escrito;
use super::fotos::Mirador;
use super::obras::{self, Saber};
use super::{Clase, Ficha, Lectura, Noticia, Preparado, canciones, junto, parecidos};
use crate::errores::Sujeto;
use crate::runtime::{Buzon, Evento};
use crate::state::State;

/// Donde macOS pone los discos.
const DISCOS: &str = "/Volumes";

type Avisar = Box<dyn Fn(Vec<Cambio>) + Send + Sync>;

/// Cómo se entera de lo que cambia. En las pruebas, con un macOS que no quiere vigilar nada.
#[derive(Clone, Copy)]
pub(crate) struct Vigilancia {
    pub vigilar: fn(&[PathBuf], u64, Avisar) -> undaload_engines::Result<Vigilante>,
    /// Los lectores de tinta que hay conectados.
    pub lectores: fn() -> Vec<Aparato>,
    /// Los discos enchufados.
    pub enchufados: fn() -> Vec<PathBuf>,
    /// Cada cuánto se mira si ha vuelto un disco.
    pub ronda: Duration,
    /// Cada cuánto se mira a mano lo que macOS no vigila, con la ventana delante. Detrás no se mira: ya se
    /// hará al volver.
    pub cada_rato: Duration,
    /// ¿Está en un disco de la red? Lo que cambien en él otros aparatos no lo avisa macOS.
    pub de_la_red: fn(&Path) -> bool,
    /// Cada cuánto se repasa uno, con la ventana delante. Recorrerlo entero le cuesta, y puede ser enorme.
    pub cada_lejos: Duration,
}

impl Default for Vigilancia {
    fn default() -> Self {
        Self {
            vigilar: |carpetas, desde, avisar| fsevents::vigilar(carpetas, desde, avisar),
            // Lo que haya enchufado a este Mac no puede cambiar lo que sale en una prueba.
            lectores: if cfg!(test) {
                Vec::new
            } else {
                tinta::conectados
            },
            enchufados: if cfg!(test) {
                Vec::new
            } else {
                volumenes::enchufados
            },
            ronda: Duration::from_secs(5),
            cada_rato: Duration::from_secs(60),
            de_la_red: volumenes::es_de_la_red,
            cada_lejos: Duration::from_secs(15 * 60),
        }
    }
}
/// Lo que se espera entre dos tandas de mirar por dentro: que no acapare el disco.
const AL_PASO: Duration = Duration::from_millis(300);

/// Lo que tarda en enseñarse lo primero de una carpeta que se acaba de añadir.
const PRIMERAS: Duration = Duration::from_millis(200);

/// Lo que se le puede pedir.
enum Encargo {
    /// Ha terminado, cambiado de sitio o salido de la lista alguna descarga.
    Descargas,
    /// Hay una carpeta más, o una menos.
    Carpetas,
    /// Puede haber un disco más, o uno menos.
    Discos,
    /// macOS avisa de cambios.
    Cambios(Vec<Cambio>),
    /// La app ha tocado algo: leer otra vez el índice.
    Releer,
    /// La ventana está delante, o ha dejado de estarlo.
    Ventana(bool),
    /// La persona pide mirarlo todo ahora.
    Mirar,
    /// Mirar las fotos por dentro, o dejar de hacerlo.
    Fotos(bool),
    /// Se ha acabado de repasar una carpeta de un disco de la red: si ha cambiado algo, o por qué no se ha podido.
    Repasada(PathBuf, Result<bool, String>),
}

/// Con quién se habla. Al soltarlo, acaba.
#[derive(Clone)]
pub struct Obrero(Sender<Encargo>);

impl Obrero {
    /// Hay algo nuevo en la lista de descargas.
    pub fn descargas(&self) {
        let _ = self.0.send(Encargo::Descargas);
    }

    /// Ha cambiado qué carpetas se miran.
    pub fn carpetas(&self) {
        let _ = self.0.send(Encargo::Carpetas);
    }

    /// Mirar qué carpetas hay a la vista.
    pub fn discos(&self) {
        let _ = self.0.send(Encargo::Discos);
    }

    /// Se ha tocado el índice.
    pub fn releer(&self) {
        let _ = self.0.send(Encargo::Releer);
    }

    /// La ventana pasa delante o detrás.
    pub fn ventana(&self, delante: bool) {
        let _ = self.0.send(Encargo::Ventana(delante));
    }

    /// La persona quiere que se miren sus fotos por dentro, o ya no.
    pub fn fotos(&self, si: bool) {
        let _ = self.0.send(Encargo::Fotos(si));
    }

    /// Mirar otra vez todas las carpetas, y leer el índice.
    pub fn mirar(&self) {
        let _ = self.0.send(Encargo::Mirar);
    }
}

/// Todo lo que se enseña, recién leído.
pub struct Indice {
    pub preparado: Preparado,
    pub colecciones: Vec<Coleccion>,
    pub saber: Saber,
    pub carpetas: Vec<(PathBuf, Option<String>)>,
    pub general: Option<PathBuf>,
    pub vueltas: Vec<Vuelta>,
    /// Es la primera lectura: lo que se puede deshacer viene de la sesión anterior.
    pub vueltas_nuevas: bool,
    /// Los que esta lectura ha llevado a Adultos.
    pub llevados: Vec<i64>,
    /// Hasta qué cambio de los de la persona estaba escrito al empezar a leerlo.
    pub hasta: u64,
}

/// Pone en marcha la Biblioteca.
pub fn empezar(s: &mut State) {
    empezar_con(s, Vigilancia::default());
}

pub(crate) fn empezar_con(s: &mut State, como: Vigilancia) {
    let delante = s.oceano.en_foco.get();
    let (envia, recibe) = channel();
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.biblioteca.obrero = Some(Obrero(envia.clone()));
    let hilos = s.entorno.runtime.handle().clone();
    // Sin taller, como en las pruebas, las fotos se quedan sin mirar.
    let mirador = s.biblioteca.miniaturas.lanzador.clone().map(Mirador::nuevo);
    let con_fotos = s.preferencias.leer_por_dentro;
    let escrito = s.biblioteca.cambios.escrito();
    let hilo = std::thread::Builder::new()
        .name("biblioteca".into())
        .spawn(move || {
            let obra = Obra {
                motores,
                buzon,
                envia,
                como,
                primera: Cell::new(true),
                escrito,
                mirador,
                con_fotos: Cell::new(con_fotos),
                contado: Cell::new(Instant::now()),
            };
            obra.leer();
            // Lo que se cortó al cerrar la app, antes de mirar dónde está cada cosa.
            obra.reparar(&hilos);
            obra.trabajar(&recibe, delante);
        });
    if let Err(e) = hilo {
        undaload_sistema::diario::anotar("biblioteca", e);
    }
}

/// Lo que usa mientras trabaja.
struct Obra {
    motores: Arc<EngineManager>,
    buzon: Buzon,
    envia: Sender<Encargo>,
    como: Vigilancia,
    /// Aún no se ha podido leer ni una vez: falta lo de la sesión anterior.
    primera: Cell<bool>,
    /// Lo que ya está escrito de lo que cambia la persona.
    escrito: Escrito,
    /// Con qué se miran las fotos.
    mirador: Option<Mirador>,
    con_fotos: Cell<bool>,
    /// Cuándo se contó a la interfaz lo último que se ha visto en ellas.
    contado: Cell<Instant>,
}

/// Las carpetas que están en discos de la red. Cada una se repasa en su propio hilo: si el disco se cuelga a la
/// mitad, lo demás de la Biblioteca sigue.
#[derive(Default)]
struct Lejos {
    /// Las que se están repasando ahora.
    en_marcha: HashSet<PathBuf>,
    /// Cuándo se acabó de repasar cada una.
    repasadas: HashMap<PathBuf, Instant>,
}

impl Lejos {
    /// ¿Toca repasar esa, si lo sabido vale `lo_que_vale`?
    fn toca(&self, carpeta: &Path, lo_que_vale: Duration) -> bool {
        !self.en_marcha.contains(carpeta)
            && self
                .repasadas
                .get(carpeta)
                .is_none_or(|c| c.elapsed() >= lo_que_vale)
    }
}

impl Obra {
    /// Acaba o deshace lo que se cortó. De lo que no se puede porque falta un disco se dice cuál.
    fn reparar(&self, hilos: &tokio::runtime::Handle) {
        match hilos.block_on(self.motores.reparar_diario()) {
            Ok(0) => {}
            // También se vuelve a leer lo que se puede deshacer.
            Ok(_) => {
                self.primera.set(true);
                self.leer();
            }
            Err(e) => undaload_sistema::diario::anotar("biblioteca", e),
        }
        let faltan = hilos.block_on(self.motores.sin_reparar());
        for (titulo, disco) in faltan
            .inspect_err(|e| undaload_sistema::diario::anotar("biblioteca", e))
            .unwrap_or_default()
        {
            self.buzon.enviar(Evento::NoSePudo(Sujeto::Llamado(titulo), tf!(
                    "Se quedó a medias y falta el disco «{disco}». Conéctalo y vuelve a abrir Undaload para terminarlo"
                )));
        }
    }

    /// Pide a macOS que avise de los discos que llegan y de los que se van.
    fn vigilar_discos(&self) -> Option<Vigilante> {
        let envia = self.envia.clone();
        let avisar: Avisar = Box::new(move |cambios| {
            // Lo que se escriba dentro de uno no viene a cuento.
            let raiz = Path::new(DISCOS);
            let suyo = |c: &Cambio| c.carpeta == raiz || c.carpeta.parent() == Some(raiz);
            if cambios.iter().any(suyo) {
                let _ = envia.send(Encargo::Discos);
            }
        });
        (self.como.vigilar)(&[DISCOS.into()], fsevents::ahora(), avisar)
            .inspect_err(|e| undaload_sistema::diario::anotar("biblioteca", e))
            .ok()
    }

    /// Mira si se ha conectado o desconectado un lector de tinta, y lo cuenta solo si cambia.
    fn mirar_lectores(&self, habia: &mut Vec<Aparato>) {
        let hay = (self.como.lectores)();
        if *habia != hay {
            habia.clone_from(&hay);
            self.buzon
                .enviar(Evento::Biblioteca(Noticia::Lectores(hay)));
        }
    }

    /// Cuenta qué hay enchufado: lo que ya estaba al abrir, y lo que cambie después.
    fn mirar_enchufados(&self, habia: &mut Option<Vec<PathBuf>>) {
        let hay = (self.como.enchufados)();
        if habia.as_ref() != Some(&hay) {
            *habia = Some(hay.clone());
            self.buzon
                .enviar(Evento::DeUndine(crate::vista::undine::Noticia::Enchufados(
                    hay,
                )));
        }
    }

    fn trabajar(&self, recibe: &Receiver<Encargo>, mut delante: bool) {
        /// Al volver a la ventana, lo de la red se da por bueno este rato.
        const RECIEN: Duration = Duration::from_secs(120);
        let motores = &self.motores;
        let mut ya = ya_en_el_indice(motores);
        let mut puestas = a_la_vista(motores).unwrap_or_default();
        let mut lejos = Lejos::default();
        let (mut cerca, mut red) = self.repartir(&puestas);
        self.repasar(&mut lejos, &red, Duration::ZERO);
        let mut vigilante = self.vigilar(&cerca);
        let mut mirado = Instant::now();
        // Sin vigilante tampoco se sabe lo que cambió con la app cerrada.
        let a_mano = vigilante.is_none() && !cerca.is_empty() && self.mirar(&cerca);
        if self.descargas(&mut ya) || a_mano {
            self.leer();
        }
        let mut por_dentro = true;
        let discos = self.vigilar_discos();
        let mut lectores = Vec::new();
        self.mirar_lectores(&mut lectores);
        let mut enchufados = None;
        self.mirar_enchufados(&mut enchufados);
        loop {
            // Cuando no hay nada más urgente, qué dicen de sí mismos los libros y los cómics.
            if por_dentro {
                por_dentro = self.mirar_por_dentro() || self.mirar_fotos();
            }
            // Sin carpetas a la vista no hay nada que vigilar: no es que macOS no quiera.
            let a_mano = vigilante.is_none() && !cerca.is_empty();
            // Si avisa de todo lo que hace falta, no se despierta a mirar.
            let falta = || {
                let todas = motores.carpetas_de_la_biblioteca().unwrap_or_default();
                todas.len() != puestas.len()
            };
            let encargo = if por_dentro {
                recibe.recv_timeout(AL_PASO)
            } else if discos.is_none() || delante && (a_mano || !red.is_empty() || falta()) {
                recibe.recv_timeout(self.como.ronda)
            } else {
                recibe.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let cambia = match encargo {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) | Ok(Encargo::Discos) => {
                    self.mirar_lectores(&mut lectores);
                    self.mirar_enchufados(&mut enchufados);
                    match a_la_vista(motores) {
                        // Sin poder leer cuáles son, siguen siendo las que eran.
                        Some(ahora) if ahora != puestas => {
                            // De la que vuelve no se sabe qué ha pasado mientras.
                            lejos.repasadas.retain(|c, _| puestas.contains(c));
                            puestas = ahora;
                            let antes = std::mem::take(&mut cerca);
                            (cerca, red) = self.repartir(&puestas);
                            self.repasar(&mut lejos, &red, self.como.cada_lejos);
                            if antes != cerca {
                                // El de antes se suelta primero: dos avisarían de lo mismo.
                                drop(vigilante.take());
                                vigilante = self.vigilar(&cerca);
                            }
                            true
                        }
                        _ if a_mano && delante && mirado.elapsed() >= self.como.cada_rato => {
                            vigilante = self.vigilar(&cerca);
                            mirado = Instant::now();
                            self.mirar(&cerca)
                        }
                        _ => {
                            if delante {
                                self.repasar(&mut lejos, &red, self.como.cada_lejos);
                            }
                            continue;
                        }
                    }
                }
                Ok(Encargo::Carpetas) => {
                    puestas = a_la_vista(motores).unwrap_or(puestas);
                    (cerca, red) = self.repartir(&puestas);
                    self.repasar(&mut lejos, &red, self.como.cada_lejos);
                    drop(vigilante.take());
                    vigilante = self.vigilar(&cerca);
                    true
                }
                Ok(Encargo::Ventana(ahora)) => {
                    let vuelve = ahora && !delante;
                    delante = ahora;
                    if vuelve && !red.is_empty() {
                        self.repasar(&mut lejos, &red, RECIEN.min(self.como.cada_lejos));
                        // Puede haberse ido o vuelto mientras no se miraba.
                        let _ = self.envia.send(Encargo::Discos);
                    }
                    if !(vuelve && a_mano) {
                        continue;
                    }
                    mirado = Instant::now();
                    self.mirar(&cerca)
                }
                Ok(Encargo::Mirar) => {
                    puestas = a_la_vista(motores).unwrap_or(puestas);
                    (cerca, red) = self.repartir(&puestas);
                    self.repasar(&mut lejos, &red, Duration::ZERO);
                    drop(vigilante.take());
                    vigilante = self.vigilar(&cerca);
                    mirado = Instant::now();
                    self.mirar(&cerca);
                    true
                }
                Ok(Encargo::Fotos(si)) => {
                    self.con_fotos.set(si);
                    por_dentro = true;
                    continue;
                }
                Ok(Encargo::Repasada(carpeta, fin)) => {
                    lejos.en_marcha.remove(&carpeta);
                    lejos.repasadas.insert(carpeta.clone(), Instant::now());
                    self.repasada(&carpeta, fin)
                }
                Ok(Encargo::Descargas) => self.descargas(&mut ya),
                Ok(Encargo::Releer) => true,
                Ok(Encargo::Cambios(cambios)) => {
                    let cambia = motores.atender_cambios(&cambios);
                    if let Some(ultimo) = cambios.iter().map(|c| c.numero).max() {
                        let _ = motores
                            .store()
                            .poner_avisos(&cerca, ultimo)
                            .ha_fallado("biblioteca");
                    }
                    cambia
                }
            };
            if cambia {
                self.leer();
                por_dentro = true;
            }
        }
    }

    /// Lee lo que unos cuantos llevan escrito dentro, y lo guarda. Dice si quedan más.
    fn mirar_por_dentro(&self) -> bool {
        /// De una vez: entre medias se atiende lo que haya cambiado.
        const TANDA: usize = 60;
        let store = self.motores.store();
        let elementos = match store.elementos() {
            Ok(elementos) => elementos,
            Err(e) => {
                undaload_sistema::diario::anotar("biblioteca", e);
                return false;
            }
        };
        let mut faltan = elementos
            .into_iter()
            // Lo que está en iCloud se bajaría entero por mirarlo.
            .filter(|e| e.tirado == 0 && !e.falta && !e.en_nube)
            // De lo que está lejos no se sabe qué dice: apuntar que nada sería no volver a mirarlo.
            .filter(|e| volumen_ausente(&e.ruta).is_none())
            .filter_map(|e| {
                let l = Lectura::guardada(e.lectura.as_deref()?)?;
                l.sin_mirar().then_some((e.id, e.ruta, l))
            });
        let suyas: Vec<_> = faltan.by_ref().take(TANDA).collect();
        let quedan = faltan.next().is_some();
        if suyas.is_empty() {
            return false;
        }
        let leidas: Vec<(i64, String)> = suyas
            .into_iter()
            .filter_map(|(id, ruta, mut l)| {
                // Nada también es una respuesta: no se vuelve a abrir. Si su disco se ha ido a la mitad, no lo es.
                l.dice = Some(datos::leer(&ruta).into());
                volumen_ausente(&ruta).is_none().then(|| (id, l.escrita()))
            })
            .collect();
        if leidas.is_empty() {
            return false;
        }
        if let Err(e) = store.guardar_lecturas_de_obra(&leidas) {
            undaload_sistema::diario::anotar("biblioteca", e);
            return false;
        }
        self.leer();
        quedan
    }

    /// Mira unas cuantas fotos y vídeos: cuándo se hicieron y qué se ve. Dice si quedan más.
    fn mirar_fotos(&self) -> bool {
        /// De una vez: entre medias se atiende lo que haya cambiado.
        const TANDA: Duration = Duration::from_secs(2);
        /// Contarlo cuesta leer el índice entero: con miles de fotos no se hace a cada tanda.
        const CADA: Duration = Duration::from_secs(20);
        let Some(mirador) = self.mirador.as_ref().filter(|_| self.con_fotos.get()) else {
            return false;
        };
        let store = self.motores.store();
        let elementos = match store.elementos() {
            Ok(elementos) => elementos,
            Err(e) => {
                undaload_sistema::diario::anotar("biblioteca", e);
                return false;
            }
        };
        let empieza = Instant::now();
        let mut faltan = elementos
            .into_iter()
            .filter(|e| e.tirado == 0 && !e.falta && !e.en_nube && !e.paquete)
            // Lo que no está limpio no se abre ni aquí.
            .filter(|e| !e.bajado || e.acceso == super::LIMPIO)
            .filter(|e| volumen_ausente(&e.ruta).is_none())
            .filter_map(|e| {
                let l = Lectura::guardada(e.lectura.as_deref()?)?;
                l.sin_ver().then_some((e.id, e.ruta, l))
            })
            .peekable();
        let mut leidas = Vec::new();
        while empieza.elapsed() < TANDA
            && let Some((id, ruta, mut l)) = faltan.next()
        {
            l.dice = Some(mirador.mirar(&ruta, l.clase));
            if volumen_ausente(&ruta).is_some() {
                break;
            }
            leidas.push((id, l.escrita()));
        }
        if leidas.is_empty() {
            return false;
        }
        if let Err(e) = store.guardar_lecturas_de_obra(&leidas) {
            undaload_sistema::diario::anotar("biblioteca", e);
            return false;
        }
        let quedan = faltan.peek().is_some();
        if !quedan || self.contado.get().elapsed() >= CADA {
            self.leer();
            self.contado.set(Instant::now());
        }
        quedan
    }

    /// Lee el índice y se lo da a la interfaz. Si no se puede, se dice, y sigue a la vista lo de antes.
    fn leer(&self) {
        let noticia = match indice(&self.motores, &self.escrito, self.primera.get()) {
            Ok(indice) => {
                self.primera.set(false);
                Noticia::Indice(Box::new(indice))
            }
            Err(e) => Noticia::SinIndice(undaload_engines::fallos::causa(&e)),
        };
        self.buzon.enviar(Evento::Biblioteca(noticia));
    }

    fn descargas(&self, ya: &mut HashSet<(String, String)>) -> bool {
        self.motores.mirar_descargas(ya).unwrap_or_else(|e| {
            undaload_sistema::diario::anotar("biblioteca", e);
            false
        })
    }

    /// Las que avisa macOS y las que están en discos de la red.
    fn repartir(&self, carpetas: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (red, cerca) = carpetas
            .iter()
            .cloned()
            .partition(|c| (self.como.de_la_red)(c));
        (cerca, red)
    }

    /// Repasa enteras las de la red que toquen, cada una en su hilo.
    fn repasar(&self, lejos: &mut Lejos, red: &[PathBuf], lo_que_vale: Duration) {
        for c in red {
            if !lejos.toca(c, lo_que_vale) {
                continue;
            }
            let nueva = self.motores.store().aviso_de(c).ok().flatten().is_none();
            if nueva {
                self.buzon
                    .enviar(Evento::Biblioteca(Noticia::Mirando(true)));
            }
            let (motores, envia, carpeta) = (self.motores.clone(), self.envia.clone(), c.clone());
            let hilo = std::thread::Builder::new()
                .name("biblioteca lejos".into())
                .spawn(move || {
                    let fin = motores
                        .mirar_en(&carpeta, Hondo::Todo)
                        .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
                    let _ = envia.send(Encargo::Repasada(carpeta, fin));
                });
            if hilo.is_ok() {
                lejos.en_marcha.insert(c.clone());
            }
        }
    }

    /// Se ha acabado de repasar una. Dice si ha cambiado algo.
    fn repasada(&self, carpeta: &Path, fin: Result<bool, String>) -> bool {
        let store = self.motores.store();
        let nueva = store.aviso_de(carpeta).ok().flatten().is_none();
        if nueva {
            self.buzon
                .enviar(Evento::Biblioteca(Noticia::Mirando(false)));
        }
        match fin {
            Ok(cambia) => {
                // Ya se ha mirado entera: con esto deja de ser nueva.
                let _ = store.poner_avisos(&[carpeta.to_owned()], fsevents::ahora());
                cambia || nueva
            }
            // La que se acaba de añadir se está esperando. De las demás ya se ve que su disco no está.
            Err(motivo) if nueva => {
                self.buzon
                    .enviar(Evento::NoSePudo(Sujeto::archivo(carpeta), motivo));
                false
            }
            Err(motivo) => {
                undaload_sistema::diario::anotar("biblioteca", motivo);
                false
            }
        }
    }

    /// Mira a mano las carpetas, enteras: para cuando macOS no avisa. Dice si ha cambiado algo.
    fn mirar(&self, carpetas: &[PathBuf]) -> bool {
        let (mut cambia, mut fallo) = (false, None);
        for c in carpetas {
            match self.motores.mirar_en(c, Hondo::Todo) {
                Ok(suya) => cambia |= suya,
                Err(e) => {
                    let motivo = undaload_engines::fallos::causa(&e);
                    fallo.get_or_insert((c.clone(), motivo));
                }
            }
        }
        self.buzon
            .enviar(Evento::Biblioteca(Noticia::SinMirar(fallo)));
        cambia
    }

    /// Mira enteras las carpetas nuevas y pide a macOS que avise de lo que cambie en todas.
    fn vigilar(&self, carpetas: &[PathBuf]) -> Option<Vigilante> {
        let (motores, buzon) = (&self.motores, &self.buzon);
        let store = motores.store();
        let ahora = fsevents::ahora();
        let mut desde = ahora;
        for c in carpetas {
            // Un número mayor que el de ahora es de otro Mac.
            match store.aviso_de(c).ok().flatten().filter(|a| *a <= ahora) {
                Some(aviso) => desde = desde.min(aviso),
                None => {
                    buzon.enviar(Evento::Biblioteca(Noticia::Mirando(true)));
                    // Lo primero se ve enseguida. Cada lectura es del índice entero, así que se espacian.
                    let empieza = Instant::now();
                    let mut toca = PRIMERAS;
                    let al_ir = || {
                        if empieza.elapsed() >= toca {
                            self.leer();
                            toca = empieza.elapsed() * 2;
                        }
                    };
                    match motores.mirar_poco_a_poco(c, al_ir) {
                        Ok(_) => {
                            let _ = store
                                .poner_avisos(std::slice::from_ref(c), ahora)
                                .ha_fallado("biblioteca");
                            self.leer();
                        }
                        Err(e) => buzon.enviar(Evento::NoSePudo(
                            Sujeto::archivo(c),
                            undaload_engines::fallos::frase(e.as_ref()),
                        )),
                    }
                    buzon.enviar(Evento::Biblioteca(Noticia::Mirando(false)));
                }
            }
        }
        if carpetas.is_empty() {
            return None;
        }
        let envia = self.envia.clone();
        let avisar: Avisar = Box::new(move |cambios| {
            let _ = envia.send(Encargo::Cambios(cambios));
        });
        // Si no quiere, se mira a mano: cada rato, y al volver a la ventana.
        (self.como.vigilar)(carpetas, desde, avisar)
            .inspect_err(|e| undaload_sistema::diario::anotar("biblioteca", e))
            .ok()
    }
}

/// Las descargas de las que ya se sabe: no hace falta volver a mirarlas al abrir.
fn ya_en_el_indice(motores: &EngineManager) -> HashSet<(String, String)> {
    let store = motores.store();
    let elementos = store.elementos().unwrap_or_default();
    store
        .listar()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|d| {
            let ruta = d.ruta?;
            elementos
                .iter()
                .any(|e| {
                    e.descarga.as_deref() == Some(d.infohash.as_str()) && e.ruta.starts_with(&ruta)
                })
                .then_some((d.infohash, ruta))
        })
        .collect()
}

/// Las carpetas que se miran y tienen su disco puesto; nada si no se puede leer cuáles son.
fn a_la_vista(motores: &EngineManager) -> Option<Vec<PathBuf>> {
    let mut todas = motores
        .carpetas_de_la_biblioteca()
        .inspect_err(|e| undaload_sistema::diario::anotar("biblioteca", e))
        .ok()?;
    todas.retain(|c| motores.disco_ausente(c).is_none() && c.is_dir());
    Some(todas)
}

/// Lo que dice el nombre de cada uno, y si no constaba. Leerlo cuesta: con miles nuevos se reparte.
fn leer_nombres(elementos: &[Elemento], raices: &[PathBuf]) -> Vec<(Lectura, bool)> {
    /// Con menos, repartirlo tarda más que hacerlo.
    const POCOS: usize = 100;
    let leer = |e: &Elemento| {
        let guardada = e.lectura.as_deref().and_then(Lectura::guardada);
        let nueva = guardada.is_none();
        let l = guardada.unwrap_or_else(|| Lectura::de(&e.ruta, e.paquete, raices));
        // Lo visto y lo que puede salir de la app se deciden por el nombre: se lee aquí, y no al dibujar.
        crate::continuar::identificar(&e.ruta);
        (l, nueva)
    };
    // Uno se queda libre para la ventana.
    let hilos =
        std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1));
    if elementos.len() < POCOS || hilos == 1 {
        return elementos.iter().map(leer).collect();
    }
    std::thread::scope(|s| {
        let trozos = elementos.chunks(elementos.len().div_ceil(hilos));
        let van: Vec<_> = trozos
            .map(|suyos| {
                (
                    suyos,
                    s.spawn(move || suyos.iter().map(leer).collect::<Vec<_>>()),
                )
            })
            .collect();
        van.into_iter()
            // Si uno se cae, lo suyo se lee aquí.
            .flat_map(|(suyos, hilo)| {
                hilo.join()
                    .unwrap_or_else(|_| suyos.iter().map(leer).collect())
            })
            .collect()
    })
}

/// Pone a lo que se ha descargado el nombre de la tarjeta de la que salió, si llegó una sola cosa y la persona no le ha puesto
/// otro. Se guarda con lo leído de su archivo: sigue ahí aunque la descarga se quite de la lista.
fn con_sus_tarjetas(
    store: &Store,
    elementos: &[Elemento],
    leidas: &mut [(Lectura, bool)],
) -> undaload_engines::Result<()> {
    let tarjetas = store.nombres_de_tarjeta()?;
    if tarjetas.is_empty() {
        return Ok(());
    }
    // Lo que acompaña a una película o a un libro no es otra cosa.
    let cuenta = |e: &Elemento, l: &Lectura| {
        e.tirado == 0
            && l.clase != Clase::Imagenes
            && !junto::es_texto(&e.ruta)
            && !crate::reproduccion::es_muestra(&e.ruta)
    };
    let mut suyos: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, (e, (l, _))) in elementos.iter().zip(leidas.iter()).enumerate() {
        if let Some(d) = e.descarga.as_deref().filter(|d| tarjetas.contains_key(*d))
            && cuenta(e, l)
        {
            suyos.entry(d).or_default().push(i);
        }
    }
    // Un archivo, o las canciones de un solo disco.
    let es_una_cosa = |cuales: &[usize], leidas: &[(Lectura, bool)]| match cuales {
        [] => false,
        [_] => true,
        [primera, resto @ ..] => {
            let disco = |i: &usize| {
                let l = &leidas[*i].0;
                let grupo = l.grupo.as_ref().map(|g| &g.clave);
                grupo.filter(|_| l.clase == Clase::Musica)
            };
            disco(primera).is_some() && resto.iter().all(|i| disco(i) == disco(primera))
        }
    };
    let ajustes = store.todos_ajustes()?;
    for d in store.listar()? {
        let (Some(cuales), Some(tarjeta)) =
            (suyos.get(d.infohash.as_str()), tarjetas.get(&d.infohash))
        else {
            continue;
        };
        let renombrada = ajustes
            .get(&d.infohash)
            .is_some_and(|a| !a.renombres.is_empty());
        if renombrada || !es_una_cosa(cuales, leidas) {
            continue;
        }
        for i in cuales {
            let (l, por_guardar) = &mut leidas[*i];
            if l.tarjeta.is_none() && se_llama_asi(&elementos[*i].ruta, &d.nombre) {
                l.tarjeta = Some(tarjeta.clone());
                *por_guardar = true;
            }
        }
    }
    Ok(())
}

/// ¿Sigue el archivo, o la carpeta en la que llegó, con el nombre con el que se descargó?
fn se_llama_asi(ruta: &Path, nombre: &str) -> bool {
    ruta.file_stem().is_some_and(|t| t == nombre)
        || ruta.components().any(|c| c.as_os_str() == nombre)
}

/// Todo lo que se enseña. Lo que aún no se ha leído de su nombre se lee aquí, una vez.
pub(super) fn indice(
    motores: &EngineManager,
    escrito: &Escrito,
    primera: bool,
) -> undaload_engines::Result<Indice> {
    // Antes de leer nada: lo que se escriba mientras tanto puede no salir.
    let hasta = escrito.hasta();
    let store = motores.store();
    let general = motores.carpeta_general();
    let carpetas: Vec<Raiz> = store.raices()?;
    let raices: Vec<PathBuf> = carpetas
        .iter()
        .map(|r| r.ruta.clone())
        .chain(general.clone())
        .collect();
    let mut elementos = store.elementos()?;
    // Lo de los servidores de casa que contestan. Su nombre se lee cada vez: no está en la tabla de lo del Mac.
    elementos.extend(motores.elementos_de_los_servidores()?);
    let colecciones = store.colecciones()?;
    let elementos: Vec<Elemento> = elementos
        .into_iter()
        // Los que se apuntaron antes de saber que son de la app.
        .filter(|e| !undaload_engines::recibo::es_de_undaload(&e.ruta))
        .collect();
    let mut leidas = leer_nombres(&elementos, &raices);
    con_sus_tarjetas(store, &elementos, &mut leidas)?;
    let mut nuevas = Vec::new();
    let fichas: Vec<Ficha> = elementos
        .into_iter()
        .zip(leidas)
        .map(|(e, (l, nueva))| {
            // Lo de un servidor de casa no está en el índice: no hay dónde guardarlo.
            if nueva && e.id > 0 {
                nuevas.push((e.id, l.escrita()));
            }
            Ficha::nueva(e, l)
        })
        .collect();
    let mut fichas = junto::juntar(
        fichas,
        &junto::Contexto::leer(store, &raices, &colecciones)?,
    );
    canciones::decir(&mut fichas, &store.canciones()?);
    let saber = Saber::leer(store.obras()?);
    obras::unir(&mut fichas, &saber);
    if !nuevas.is_empty() {
        let _ = store
            .guardar_lecturas_de_obra(&nuevas)
            .ha_fallado("biblioteca");
    }
    let vueltas = if primera {
        let mut hechos = store.cambios_apuntados(Estado::Hecho)?;
        // El último, encima.
        hechos.reverse();
        hechos
            .into_iter()
            .map(|a| Vuelta::Diario {
                apunte: a.id,
                titulo: a.titulo,
            })
            .collect()
    } else {
        Vec::new()
    };
    // Lo último: si algo de lo de antes falla, no se lleva nada sin decirlo.
    let mut llevados = parecidos::a_adultos(&fichas, &raices);
    if !llevados.is_empty()
        && let Err(e) = store.deducir_adultos(&llevados)
    {
        undaload_sistema::diario::anotar("biblioteca", e);
        llevados.clear();
    }
    for f in fichas.iter_mut().filter(|f| llevados.contains(&f.e.id)) {
        (f.e.adulto, f.e.adulto_deducido, f.adulta) = (Some(true), true, true);
    }
    Ok(Indice {
        preparado: Preparado::de(fichas),
        saber,
        colecciones,
        carpetas: carpetas
            .into_iter()
            .map(|r| {
                let disco = motores.disco_ausente(&r.ruta);
                (r.ruta, disco)
            })
            .collect(),
        general,
        vueltas,
        vueltas_nuevas: primera,
        llevados,
        hasta,
    })
}

#[cfg(test)]
mod pruebas_de_tarjeta {
    use undaload_engines::EngineKind;
    use undaload_engines::engine::EstadoDescarga;
    use undaload_engines::recibo::Recibo;
    use undaload_engines::store::Descarga;

    use super::*;

    /// Una descarga con ese nombre, el de su tarjeta y lo que trae.
    fn con(nombre: &str, tarjeta: &str, rutas: &[&str]) -> (Store, Vec<Elemento>) {
        let store = Store::en_memoria().expect("base");
        let suya = Descarga {
            infohash: "aa".into(),
            nombre: nombre.into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: None,
        };
        store.alta(&suya).expect("apuntada");
        let recibo = Recibo {
            titulo: nombre.into(),
            tarjeta: Some(tarjeta.into()),
            ..Recibo::default()
        };
        store.guardar_recibo("aa", &recibo).expect("recibo");
        let elementos = rutas.iter().zip(1..).map(|(ruta, id)| Elemento {
            id,
            ruta: ruta.into(),
            descarga: Some("aa".into()),
            bajado: true,
            ..Elemento::default()
        });
        (store, elementos.collect())
    }

    /// Lo que se lee de ellos, y las fichas con las que se ven.
    fn fichas(store: &Store, elementos: &[Elemento]) -> (Vec<(Lectura, bool)>, Vec<Ficha>) {
        let raices = [PathBuf::from("/yo/Undaload")];
        let mut leidas = leer_nombres(elementos, &raices);
        con_sus_tarjetas(store, elementos, &mut leidas).expect("se leen");
        let fichas = elementos
            .iter()
            .zip(&leidas)
            .map(|(e, (l, _))| Ficha::nueva(e.clone(), l.clone()))
            .collect();
        let con = junto::Contexto::leer(store, &raices, &[]).expect("contexto");
        let mut fichas = junto::juntar(fichas, &con);
        obras::unir(&mut fichas, &Saber::default());
        (leidas, fichas)
    }

    #[test]
    fn en_la_biblioteca_se_llama_como_en_su_tarjeta() {
        for (nombre, tarjeta, rutas) in [
            (
                "satplus-sintel",
                "Sintel (2010)",
                &["/yo/Undaload/satplus-sintel/satplus-sintel.mp4"][..],
            ),
            (
                "pg2000-images-3.epub",
                "Don Quijote",
                &["/yo/Undaload/Libros/pg2000-images-3.epub"],
            ),
            // Lo que lo acompaña no es otra cosa.
            (
                "nsf1922",
                "Nosferatu (1922)",
                &[
                    "/yo/Undaload/nsf1922/nsf.mkv",
                    "/yo/Undaload/nsf1922/nsf.srt",
                    "/yo/Undaload/nsf1922/portada.jpg",
                ],
            ),
        ] {
            let (store, elementos) = con(nombre, tarjeta, rutas);
            let (leidas, fichas) = fichas(&store, &elementos);
            assert_eq!(fichas[0].l.titulo, tarjeta, "{nombre}");
            assert!(leidas[0].1, "se guarda");
            // Quitada de Descargas, sigue llamándose así.
            let guardados: Vec<Elemento> = elementos
                .iter()
                .zip(&leidas)
                .map(|(e, (l, _))| Elemento {
                    lectura: Some(l.escrita()),
                    descarga: None,
                    ..e.clone()
                })
                .collect();
            let (_, despues) = self::fichas(&Store::en_memoria().expect("base"), &guardados);
            assert_eq!(despues[0].l.titulo, tarjeta, "{nombre}, sin su descarga");
        }
    }

    #[test]
    fn el_disco_se_llama_como_en_su_tarjeta_y_cada_cancion_por_su_titulo() {
        let nombre = "Miles Davis - Kind Of Blue [1959, 2009 Columbia 88697524922 REM] FLAC 88";
        let pista = |n: &str| format!("/yo/Undaload/Música/{nombre}/{n}.flac");
        let rutas = [pista("01 - So What"), pista("02 - Freddie Freeloader")];
        let rutas: Vec<&str> = rutas.iter().map(String::as_str).collect();
        let (store, elementos) = con(nombre, "Miles Davis - Kind Of Blue (2009)", &rutas);
        let (_, fichas) = fichas(&store, &elementos);
        let grupo = fichas[0].l.grupo.as_ref().expect("va en su disco");
        assert_eq!(grupo.titulo, "Miles Davis - Kind Of Blue (2009)");
        assert!(fichas[0].l.titulo.ends_with("So What"));
    }

    #[test]
    fn el_nombre_que_le_pone_la_persona_manda_y_un_paquete_de_varias_no_tiene_uno() {
        // Le ha cambiado el nombre al archivo: ya no es el que tenía su descarga.
        let (store, elementos) = con(
            "pg2000-images-3.epub",
            "Don Quijote",
            &["/yo/Undaload/Libros/El de mi abuela.epub"],
        );
        let (_, suyas) = fichas(&store, &elementos);
        assert_eq!(suyas[0].l.titulo, "El de mi abuela");
        let (store, elementos) = con(
            "Libros",
            "Cervantes, obras",
            &[
                "/yo/Undaload/Libros/Don Quijote.epub",
                "/yo/Undaload/Libros/La Galatea.epub",
            ],
        );
        let (_, suyas) = fichas(&store, &elementos);
        assert_eq!(suyas[0].l.titulo, "Don Quijote");
    }
}

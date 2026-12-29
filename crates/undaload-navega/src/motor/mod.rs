//! WebKit: los almacenes, las páginas y lo que cuentan. Todo ocurre en el hilo principal de este proceso.
//!
//! Una página no se abre hasta que su almacén tiene puesto el intermediario y están compiladas las reglas que
//! se cumplen siempre: sin eso, la primera petición ya habría salido por otro lado.

mod delegado;
mod objc;
mod salida;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rune_objc::block::RcBlock;
use rune_objc::runtime::{AnyObject, BOOL, NO, YES};
use rune_objc::{class, msg_send, sel};
use serde::de::DeserializeOwned;

use self::objc::{Id, a_carpeta, a_url, leer, recta, texto};
use undaload_cuenta::Galleta;

use crate::dicho::{Camino, Credencial, Fuente, Hacia, PlataformaWeb, Por, Tecla};
use crate::pagina::{
    Asa, Cosas, Delante, EN_LOS_MARCOS, Elemento, GUION, Hecho, Mirada, Mirado, Probado, Servido,
    Texto, aislar,
};
use crate::puerta::Puerta;
use crate::reglas;
use crate::router::{self, Dato, Encargo, Mando, Sobra, Vista};

// Sin nada que llamar por su nombre: solo para que se cargue.
#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

/// Cómo se presenta a las webs: como Safari, que es el mismo motor. Diciendo «Undaload» muchas no abrirían, y
/// a quien lo usa se le reconocería en todas partes.
pub const COMO: &str = "Version/27.2 Safari/605.1.15";

/// Con quién va lo que se abre cuando Tor no puede y se sigue por la conexión normal. El intermediario no deja salir por
/// ella a nadie más.
pub const SIN_TOR: &str = "sin-tor";
/// Con lo que empieza el de una página que la persona ha abierto por su conexión: `undaload_engines::camino::POR_MI_CONEXION`.
pub const POR_MI_CONEXION: &str = "mia-";

/// Con lo que empieza el nombre de la sesión de una web que corta el operador. El intermediario la lleva por Tor, y a ninguna
/// otra.
pub const CORTADA: &str = "cortada-";

/// El mundo en el que corre [`GUION`].
const MUNDO: &str = "undaload";

/// Lo más que tarda una página en contestar al asistente, y lo que aún puede hacer por su cuenta después de contestar.
/// Mientras, nada de lo que pida cuenta como de la persona.
const CONTESTAR: Duration = Duration::from_secs(30);
const COLETAZO: Duration = Duration::from_secs(2);

/// Una página abierta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cual(pub u64);

/// Con qué sesión va una página.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sesion {
    /// Recuerda dónde se ha entrado.
    Guardada,
    /// Lo que se mira desde una ficha: no deja nada al cerrar el navegador.
    Anonima,
    /// No deja nada al cerrarse. Las de un mismo número comparten lo suyo mientras dure alguna.
    Privada(u32),
    /// La del router de casa: solo llega a él y no deja nada.
    Router,
    /// La que tiene la persona en una plataforma, aparte de las demás.
    Plataforma(PlataformaWeb),
    /// La de una fuente de la persona, aparte de todo lo demás.
    Fuente(Fuente),
    /// Una página que la persona ha abierto por su conexión aunque lo demás vaya por Tor. Nueva y vacía cada vez, y solo para
    /// esa web: ir a otra vuelve a Tor.
    PorMiConexion(u64),
    /// La de las webs que corta el operador, que van por Tor: vacía, y no deja nada. Las de cada ventana privada van aparte.
    Cortada(u32),
}

/// De qué almacén tira una página. Por Tor ninguna usa uno que se guarde, aunque ya estuviera abierto al cambiar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Almacen {
    De(Sesion),
    Tor,
    /// La de cuando Tor no puede y se sigue por la conexión normal: nueva cada vez, y con nadie dentro.
    SinTor,
}

impl Almacen {
    fn para(sesion: Sesion, por_tor: bool, relevado: bool) -> Self {
        match sesion {
            Sesion::PorMiConexion(_) => Self::De(sesion),
            _ if por_tor && relevado => Self::SinTor,
            Sesion::Guardada
            | Sesion::Anonima
            | Sesion::Plataforma(_)
            | Sesion::Fuente(_)
            | Sesion::Cortada(_)
                if por_tor =>
            {
                Self::Tor
            }
            otra => Self::De(otra),
        }
    }
}

/// Lo que pasa en una página.
#[derive(Clone, Debug, PartialEq)]
pub enum Suceso {
    /// Algo de lo que dice [`Pagina::estado`] es distinto.
    Cambia,
    /// Ha llegado a otra dirección y empieza a verse.
    Llega,
    /// Ha terminado de cargar.
    Lista,
    /// No se ha podido abrir esa dirección.
    Falla(Fallo, String),
    /// Por Tor, la web ha contestado con ese código, que es el que dan muchas para no dejar entrar. Lo que haya mandado se ve.
    Rechaza(u16),
    /// Se ha cerrado sola: falta memoria o se ha roto.
    Caida,
    /// Es de antes de cambiar de camino con Tor, y quiere ir ahí: hay que abrirlo en otra, con la sesión de ahora.
    Releva(String),
    /// Lo mismo mandando un formulario. No se manda.
    NoManda,
    /// Ha abierto otra; ya está hecha y tiene ese nombre.
    Abre { cual: Cual, delante: bool },
    /// Se cierra ella: lo ha pedido un guion en algo que abrió otra página.
    SeCierra,
    /// Pregunta algo y espera. Lo segundo es el sitio de quien lo pregunta, que puede no ser el de la página: un marco
    /// de otra web, o quien da un archivo. Va vacío si no es de ninguno.
    Pregunta(Pregunta, String),
    /// Un enlace que no se ve, pulsado por la persona: se baja.
    Bajar(String),
    /// Un archivo que solo da la web con su sesión ha llegado a la carpeta de espera. Empezó a bajar hace eso.
    Archivo {
        ruta: PathBuf,
        nombre: String,
        hace: Duration,
    },
    /// La web en la que se entra manda de vuelta a la app, con esa dirección. No se ha ido a ella.
    Vuelve(String),
    /// Y ese no ha llegado.
    ArchivoFallido(String),
    /// La persona ha tocado la página mientras la llevaba el asistente.
    Toca,
    /// No ha ido: habría que mandar otra vez un formulario, y no lo pide la persona.
    NoReenvia,
}

/// Por qué no se ha abierto una página.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// El servidor no contesta o no existe.
    NoContesta,
    /// Su certificado no vale: puede no ser quien dice.
    Certificado,
    /// No se ha podido abrir cifrada: puede que solo esté sin cifrar.
    SinCifrar,
    /// Este Mac no tiene red.
    SinRed,
}

/// Lo que pregunta una web.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pregunta {
    /// Dice algo.
    Aviso(String),
    /// Sí o no.
    Confirma(String),
    /// Pide que se escriba algo; trae lo que propone.
    Escribe(String, String),
    /// Quiere dejar un archivo, con ese nombre.
    Guarda(String),
    /// Para ir ahí hay que mandar otra vez un formulario.
    Reenvia,
    /// El router pide usuario y clave en un cuadro, y no en su página. Dice si ya se ha probado y no valía.
    Entrar { otra_vez: bool },
}

/// Lo que se contesta.
#[derive(Clone, PartialEq, Eq)]
pub enum Dicho {
    No,
    Si,
    Escrito(String),
    /// El usuario y la clave del router. WebKit los usa y los olvida al cerrar: aquí no se guardan.
    Entrar(String, String),
}

// Lo que escribe la persona, y menos una clave, no puede acabar en un registro.
impl std::fmt::Debug for Dicho {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::No => "No",
            Self::Si => "Si",
            Self::Escrito(_) => "Escrito",
            Self::Entrar(..) => "Entrar",
        })
    }
}

/// Sobre qué se ha abierto el menú del botón derecho.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Pulsado {
    enlace: String,
    medio: String,
    imagen: bool,
}

/// Cómo está una página ahora mismo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    pub url: String,
    pub titulo: String,
    /// De 0 a 1 mientras carga.
    pub progreso: Option<f64>,
    pub atras: bool,
    pub adelante: bool,
    /// Ella y todo lo que lleva dentro han llegado cifrados.
    pub cifrada: bool,
}

/// Quién contesta a la pregunta de una web.
enum Espera {
    Aviso(RcBlock<dyn Fn()>),
    Confirma(RcBlock<dyn Fn(BOOL)>),
    Escribe(RcBlock<dyn Fn(Id)>),
    /// Dónde dejar un archivo. Sin sitio, no se baja.
    Guarda(RcBlock<dyn Fn(Id)>, PathBuf),
    /// Con qué se entra en el router.
    Entrar(RcBlock<dyn Fn(isize, Id)>),
    /// Si se manda otra vez un formulario, y las preferencias con las que iría, retenidas.
    Reenvia(RcBlock<dyn Fn(isize, Id)>, Id),
}

/// Lo que se guarda de cada página, por su vista.
struct Puesta {
    cual: Cual,
    sesion: Sesion,
    /// Se abrió sin Tor, por la conexión normal. Al volver él no puede ir a ninguna otra parte, y al revés tampoco.
    relevada: bool,
    /// El que lleva sus reglas y su guion.
    contenido: Id,
    /// Está puesto el filtro.
    filtrada: Cell<bool>,
    /// Cuántas veces ha llegado a otra dirección.
    vuelta: Cell<u64>,
    espera: RefCell<Option<Espera>>,
    /// Lo próximo que se abra lo ha pedido la persona, y no la página.
    pedida: Cell<bool>,
    /// Lo que se está abriendo lo ha pedido la persona.
    va_a_lo_pedido: Cell<bool>,
    /// Lo último que se ha intentado abrir: si falla, es eso lo que ha fallado.
    adonde: RefCell<String>,
    /// Se está probando cifrada algo que se pidió sin cifrar.
    cifrada_por_nosotros: Cell<bool>,
    /// Lo último que se pidió manda datos: no se puede volver a pedir por otro lado.
    manda_datos: Cell<bool>,
    pulsado: RefCell<Pulsado>,
    /// Hasta cuándo no cuenta como de la persona lo que pida la página: la está rellenando el asistente.
    sin_persona: Cell<Option<Instant>>,
    /// Se está probando un mando: la página no puede hablar con nadie.
    callada: Cell<bool>,
    /// Adónde manda de vuelta la web en la que se está entrando en ella.
    donde_vuelve: RefCell<Option<String>>,
    /// Mientras estaba callada ha querido hablar o irse.
    quiso: Cell<bool>,
    /// Se ha visto parar la petición de prueba: lo demás que se pare también se verá.
    vigilada: Cell<bool>,
    /// Lo que se le da a la página en cuanto pida un archivo, en vez de abrir el panel de macOS.
    para_subir: RefCell<Option<ParaSubir>>,
    /// Los marcos de otros sitios que han llegado con esta página.
    marcos: RefCell<Vec<Rc<Marco>>>,
    /// En cuál está cada mando de la última mirada que no es de la propia página.
    en_marco: RefCell<HashMap<u32, Rc<Marco>>>,
}

/// Una descarga que lleva WebKit.
struct Bajando {
    cual: Cual,
    empezo: Instant,
    /// Dónde se deja, cuando la persona dice que sí.
    ruta: PathBuf,
    nombre: String,
    /// En qué dirección estaba la página al empezar. Después puede irse a otra.
    desde: String,
}

/// Un archivo que espera a que lo pida el campo para el que se dijo que sí.
struct ParaSubir {
    ruta: PathBuf,
    /// En qué marco está ese campo; nada si es de la propia página.
    marco: Option<Rc<Marco>>,
}

/// Un marco de la página, dicho por WebKit.
struct Marco {
    info: Id,
    /// Con esto dice quién es a la página, y así se sabe cuál de los que se ven es él: ni su puesto ni su dirección
    /// valen, que los cambia la web.
    sena: String,
    /// Si la web lo tiene aislado, qué número le ha tocado; cero si no.
    aislado: Cell<u32>,
}

impl Drop for Marco {
    fn drop(&mut self) {
        // SAFETY: lo retuvo `llega_un_marco`, y se suelta una vez.
        unsafe {
            let _: () = msg_send![self.info, release];
        }
    }
}

/// El número del siguiente trozo aislado. No se repite nunca, ni en otra página ni en otra pestaña: el sí a uno se
/// reconoce por él, y valdría para el que lo heredara.
fn otro_aislado() -> u32 {
    static VAN: AtomicU32 = AtomicU32::new(0);
    VAN.fetch_add(1, Ordering::Relaxed) + 1
}

/// Una que no se puede adivinar.
fn una_sena() -> String {
    // SAFETY: crea un identificador y copia su texto.
    unsafe {
        let id: Id = msg_send![class!(NSUUID), UUID];
        leer(msg_send![id, UUIDString])
    }
}

/// Con más marcos que estos, los demás son anuncios.
const MARCOS: usize = 40;

impl Puesta {
    /// `info` es un `WKFrameInfo` vivo.
    fn llega_un_marco(&self, info: Id) {
        let mut marcos = self.marcos.borrow_mut();
        if marcos.len() >= MARCOS {
            // El más viejo suele ser uno que ya cambió de página.
            marcos.remove(0);
        }
        // SAFETY: es un objeto vivo de WebKit; lo suelta `Marco`.
        let info: Id = unsafe { msg_send![info, retain] };
        marcos.push(Rc::new(Marco {
            info,
            sena: una_sena(),
            aislado: Cell::new(0),
        }));
    }

    fn sin_marcos(&self) {
        self.marcos.borrow_mut().clear();
        self.en_marco.borrow_mut().clear();
        // Lo que esperaba era para la página de antes.
        self.para_subir.take();
    }

    fn es_de_la_persona(&self) -> bool {
        self.sin_persona.get().is_none_or(|h| h < Instant::now())
    }
}

/// Todo lo del motor. Solo lo toca el hilo principal.
struct Dentro {
    puestas: RefCell<HashMap<usize, Rc<Puesta>>>,
    /// Las que ha abierto otra y aún no ha recogido nadie.
    sueltas: RefCell<HashMap<Cual, Id>>,
    sucesos: RefCell<VecDeque<(Cual, Suceso)>>,
    despertar: RefCell<Option<Rc<dyn Fn()>>>,
    siguiente: Cell<u64>,
    camino: RefCell<Option<Camino>>,
    /// Cómo ha ido preparar lo de siempre; nada mientras se prepara.
    listo: RefCell<Option<Result<(), String>>>,
    /// Los que hacen falta, según se piden.
    almacenes: RefCell<HashMap<Almacen, Id>>,
    /// Cuántas veces ha llegado alguna página a otra dirección. Es de todas: así un asa de una pestaña no vale
    /// en otra.
    vueltas: Cell<u64>,
    /// Las reglas que se usan, por el nombre con que están compiladas.
    vigentes: RefCell<HashMap<String, String>>,
    delegado: Cell<Id>,
    /// Donde WebKit deja las reglas compiladas.
    compiladas: Cell<Id>,
    /// Las reglas que se cumplen siempre.
    fijas: Cell<Id>,
    /// Las de la sesión del router, y los nombres a los que se le deja ir.
    del_router: Cell<Id>,
    router: RefCell<Vec<String>>,
    /// Las que se quitan donde la persona lo diga: las galletas de otros y las listas.
    de_otros: Cell<Id>,
    /// Las de [`reglas::sin_hablar`]; nulas si este macOS no las entiende.
    sin_hablar: Cell<Id>,
    listas: RefCell<Vec<Id>>,
    /// Webs sin filtro.
    abiertas: RefCell<HashSet<String>>,
    /// Servidores a los que la persona deja ir sin cifrar.
    sin_cifrar: RefCell<HashSet<String>>,
    /// Donde se deja lo que baja con la sesión de una web.
    espera: RefCell<PathBuf>,
    /// Descarga → de qué página es, dónde queda y cómo se llama.
    bajando: RefCell<HashMap<usize, Bajando>>,
    /// Hay que abrir las páginas en modo de aislamiento.
    aislar: Cell<bool>,
    /// Tor no puede y se sigue por la conexión normal: ver [`Motor::sin_tor`].
    relevado: Cell<bool>,
    /// Los procesos de lo que va por Tor, que dan la hora en UTC. Dentro, nulos si este macOS no sabe.
    procesos_en_utc: Cell<Option<Id>>,
}

impl Dentro {
    fn nuevo() -> Self {
        let nada = || Cell::new(ptr::null_mut());
        Self {
            puestas: RefCell::default(),
            sueltas: RefCell::default(),
            sucesos: RefCell::default(),
            despertar: RefCell::default(),
            siguiente: Cell::new(1),
            camino: RefCell::default(),
            listo: RefCell::default(),
            almacenes: RefCell::default(),
            vueltas: Cell::new(0),
            vigentes: RefCell::default(),
            delegado: nada(),
            compiladas: nada(),
            fijas: nada(),
            del_router: nada(),
            router: RefCell::default(),
            de_otros: nada(),
            sin_hablar: nada(),
            listas: RefCell::default(),
            abiertas: RefCell::default(),
            sin_cifrar: RefCell::default(),
            espera: RefCell::default(),
            bajando: RefCell::default(),
            aislar: Cell::new(true),
            relevado: Cell::new(false),
            procesos_en_utc: Cell::new(None),
        }
    }

    fn puesta(&self, vista: Id) -> Option<Rc<Puesta>> {
        self.puestas.borrow().get(&(vista as usize)).cloned()
    }

    /// Lo apunta y despierta a quien lo lee. Dos cambios seguidos de lo mismo son uno.
    fn contar(&self, de: Cual, suceso: Suceso) {
        {
            let mut cola = self.sucesos.borrow_mut();
            if suceso == Suceso::Cambia && cola.back() == Some(&(de, Suceso::Cambia)) {
                return;
            }
            cola.push_back((de, suceso));
        }
        let despertar = self.despertar.borrow().clone();
        if let Some(despertar) = despertar {
            despertar();
        }
    }

    /// Un número que no ha tenido ninguna página.
    fn otra_vuelta(&self) -> u64 {
        self.vueltas.set(self.vueltas.get() + 1);
        self.vueltas.get()
    }

    /// Esa página es de antes de cambiar de camino: de ella no se sigue a ninguna otra, que uniría lo que se miraba por Tor
    /// con la dirección de la persona.
    fn es_de_antes(&self, p: &Puesta) -> bool {
        let suya = matches!(p.sesion, Sesion::PorMiConexion(_));
        self.por_tor() && !suya && p.relevada != self.relevado.get()
    }

    fn por_tor(&self) -> bool {
        self.camino
            .borrow()
            .as_ref()
            .is_some_and(|c| c.por == Por::Tor)
    }
}

thread_local! {
    static DENTRO: Dentro = Dentro::nuevo();
}

/// El motor. Hay uno por proceso, en su hilo principal.
#[derive(Debug)]
pub struct Motor(std::marker::PhantomData<*const ()>);

impl Motor {
    /// Lo prepara. [`Self::listo`] dice cuándo se puede abrir algo; `despertar` se llama cada vez que haya
    /// algo que leer. `carpeta` es donde guarda lo compilado y `espera`, donde deja lo que baja.
    ///
    /// # Errors
    /// Si este macOS no sabe llevar las páginas por donde va la app: sin eso no se abre ninguna.
    pub fn empezar(
        camino: Camino,
        carpeta: &Path,
        espera: &Path,
        despertar: Rc<dyn Fn()>,
    ) -> Result<Self, String> {
        let hecho = DENTRO.with(|d| {
            *d.despertar.borrow_mut() = Some(despertar);
            *d.espera.borrow_mut() = espera.to_owned();
            *d.camino.borrow_mut() = Some(camino);
            // SAFETY: hilo principal, que es el único que crea un `Motor` (no se puede mandar a otro). Los
            // objetos de `new` se quedan mientras viva el proceso.
            unsafe {
                d.delegado.set(msg_send![delegado::clase(), new]);
                // Con uno de usar y tirar se sabe si este macOS puede, sin dejar nada en el disco.
                let prueba = d.nuevo_almacen(Almacen::De(Sesion::Privada(0)));
                if prueba.is_null() {
                    return false;
                }
                let _: () = msg_send![prueba, release];
                let donde = carpeta.join("compiladas");
                let _ = std::fs::create_dir_all(&donde);
                let compiladas: Id = msg_send![
                    class!(WKContentRuleListStore),
                    storeWithURL: a_carpeta(&donde)
                ];
                let _: Id = msg_send![compiladas, retain];
                d.compiladas.set(compiladas);
                // Se prueba con unas preferencias de usar y tirar si se pueden apagar los atajos.
                let gustos: Id = msg_send![class!(WKPreferences), new];
                d.aislar.set(!salida::cerrar_atajos(gustos));
                let _: () = msg_send![gustos, release];
            }
            true
        });
        if !hecho {
            return Err(
                "Hace falta macOS 14 o posterior para que las páginas vayan por donde va Undaload"
                    .to_owned(),
            );
        }
        compilar_fijas();
        compilar(SIN_HABLAR, reglas::sin_hablar(), |hecha| {
            DENTRO.with(|d| d.sin_hablar.set(hecha.unwrap_or(ptr::null_mut())));
        });
        compilar("de-otros", reglas::de_otros(), |hecha| {
            DENTRO.with(|d| d.de_otros.set(hecha.unwrap_or(ptr::null_mut())));
            repartir_reglas();
        });
        Ok(Self(std::marker::PhantomData))
    }

    /// Si ya se puede abrir algo, o por qué no se va a poder.
    #[must_use]
    pub fn listo(&self) -> Option<Result<(), String>> {
        DENTRO.with(|d| d.listo.borrow().clone())
    }

    /// Ahora se sale por otro sitio, con el mismo intermediario. De Tor no se entra ni se sale: esas sesiones
    /// no se pueden mezclar y la app cierra el navegador.
    pub fn por(&self, por: Por) {
        DENTRO.with(|d| {
            if let Some(camino) = d.camino.borrow_mut().as_mut() {
                camino.por = por;
            }
            // Las páginas abiertas también dejan, o vuelven, a preguntar por las webs fraudulentas.
            let vistas: Vec<usize> = d.puestas.borrow().keys().copied().collect();
            for vista in vistas {
                // SAFETY: hilo principal; las apuntadas están vivas hasta que se quitan. La configuración es una
                // copia, pero sus preferencias son las de la página.
                unsafe {
                    let ajustes: Id = msg_send![vista as Id, configuration];
                    let gustos: Id = msg_send![ajustes, preferences];
                    d.avisar_de_fraudes(gustos);
                }
            }
        });
    }

    /// Tor no puede y se sigue por la conexión normal, o ya ha vuelto. Lo que se abra desde ahora lleva una sesión nueva y
    /// vacía; lo que ya se ve se queda como está, sin poder ir a ninguna parte con la suya.
    pub fn sin_tor(&self, si: bool) {
        DENTRO.with(|d| {
            if d.relevado.replace(si) == si {
                return;
            }
            // La de la otra vez no se vuelve a usar.
            if let Some(vieja) = d.almacenes.borrow_mut().remove(&Almacen::SinTor) {
                // SAFETY: se retuvo al crearlo; las páginas que lo usen lo retienen ellas.
                let _: () = unsafe { msg_send![vieja, release] };
            }
        });
    }

    /// Lo que se abra por Tor desde ahora lleva una sesión nueva y vacía. Las páginas de antes hay que cerrarlas.
    pub fn identidad_nueva(&self) {
        DENTRO.with(|d| {
            let de_tor = |a: &Almacen| {
                matches!(
                    a,
                    Almacen::Tor | Almacen::SinTor | Almacen::De(Sesion::PorMiConexion(_))
                )
            };
            d.almacenes.borrow_mut().retain(|cual, viejo| {
                let sigue = !de_tor(cual);
                if !sigue {
                    // SAFETY: se retuvo al crearlo; las páginas que lo usen lo retienen ellas.
                    let _: () = unsafe { msg_send![*viejo, release] };
                }
                sigue
            });
        });
    }

    /// Lo que ha pasado desde la última vez.
    #[must_use]
    pub fn sucesos(&self) -> Vec<(Cual, Suceso)> {
        DENTRO.with(|d| d.sucesos.borrow_mut().drain(..).collect())
    }

    /// Una página en blanco. Nada si aún no está listo.
    #[must_use]
    pub fn nueva(&self, sesion: Sesion) -> Option<Pagina> {
        if !matches!(self.listo(), Some(Ok(()))) {
            return None;
        }
        let (cual, vista) = DENTRO.with(|d| d.nueva(sesion, None))?;
        Some(Pagina { cual, vista })
    }

    /// Una que ha abierto otra página.
    #[must_use]
    pub fn recoger(&self, cual: Cual) -> Option<Pagina> {
        let vista = DENTRO.with(|d| d.sueltas.borrow_mut().remove(&cual))?;
        Some(Pagina { cual, vista })
    }

    /// Las listas ya pasadas a reglas de WebKit. Las compila, y si alguna no sale se quedan las de antes.
    pub fn filtrar(&self, tandas: Vec<String>, al_acabar: impl Fn(bool) + 'static) {
        let faltan = Rc::new(Cell::new(tandas.len()));
        let hechas: Rc<RefCell<Vec<Id>>> = Rc::default();
        let al_acabar = Rc::new(al_acabar);
        if tandas.is_empty() {
            al_acabar(false);
        }
        let todas = tandas.len();
        for (i, tanda) in tandas.into_iter().enumerate() {
            let (faltan, hechas, al_acabar) = (faltan.clone(), hechas.clone(), al_acabar.clone());
            compilar(&format!("lista-{i}"), tanda, move |hecha| {
                hechas.borrow_mut().extend(hecha);
                faltan.set(faltan.get() - 1);
                if faltan.get() > 0 {
                    return;
                }
                let bien = hechas.borrow().len() == todas;
                if bien {
                    DENTRO.with(|d| {
                        *d.listas.borrow_mut() = hechas.take();
                        // Puede haber menos tandas que la otra vez.
                        d.vigentes.borrow_mut().retain(|nombre, _| {
                            nombre
                                .strip_prefix("lista-")
                                .is_none_or(|n| n.parse().is_ok_and(|n: usize| n < todas))
                        });
                    });
                    repartir_reglas();
                    limpiar_compiladas();
                }
                al_acabar(bien);
            });
        }
    }

    /// Webs en las que la persona ha quitado el filtro.
    pub fn sin_filtro_en(&self, webs: impl IntoIterator<Item = String>) {
        DENTRO.with(|d| *d.abiertas.borrow_mut() = webs.into_iter().collect());
        repartir_reglas();
    }

    /// Servidores a los que deja ir sin cifrar. Vale cuando [`Self::listo`] vuelva a decir que sí.
    pub fn sin_cifrar_en(&self, servidores: impl IntoIterator<Item = String>) {
        DENTRO.with(|d| *d.sin_cifrar.borrow_mut() = servidores.into_iter().collect());
        compilar_fijas();
    }

    /// Prepara la sesión del router: a qué dirección y a qué nombres suyos puede ir. Al acabar dice si se puede
    /// abrir una página con [`Sesion::Router`].
    pub fn preparar_router(&self, suyos: Vec<String>, al_acabar: impl Fn(bool) + 'static) {
        let reglas = reglas::del_router(&suyos);
        DENTRO.with(|d| {
            d.del_router.set(ptr::null_mut());
            *d.router.borrow_mut() = suyos;
        });
        compilar("router", reglas, move |hecha| {
            DENTRO.with(|d| d.del_router.set(hecha.unwrap_or(ptr::null_mut())));
            al_acabar(hecha.is_some());
        });
    }

    /// Borra lo que las webs han dejado en este Mac: galletas, cachés y lo que guardan. `desde` es cuántos
    /// segundos atrás; sin él, todo.
    pub fn olvidar(&self, desde: Option<f64>, al_acabar: impl Fn() + 'static) {
        DENTRO.with(|d| {
            let Some(almacen) = d.almacen(Sesion::Guardada) else {
                return;
            };
            // SAFETY: hilo principal; el almacén vive lo que el proceso y WebKit copia el bloque.
            unsafe {
                let clases: Id = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];
                let fecha: Id = match desde {
                    Some(hace) => msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: -hace],
                    None => msg_send![class!(NSDate), distantPast],
                };
                let hecho = RcBlock::new(al_acabar);
                let _: () = msg_send![
                    almacen,
                    removeDataOfTypes: clases,
                    modifiedSince: fecha,
                    completionHandler: &*hecho
                ];
            }
        });
    }
}

/// Borra lo guardado de una plataforma y avisa al acabar. Sus páginas tienen que estar cerradas: una abierta lo
/// volvería a escribir. Va en el hilo principal, y vale también con el navegador sin abrir.
pub fn olvidar_sesion(plataforma: PlataformaWeb, al_acabar: impl Fn() + 'static) {
    olvidar_almacen(plataforma.almacen(), al_acabar);
}

/// Lo mismo con lo de una fuente.
pub fn olvidar_fuente(fuente: Fuente, al_acabar: impl Fn() + 'static) {
    olvidar_almacen(&fuente.almacen(), al_acabar);
}

fn olvidar_almacen(donde: &str, al_acabar: impl Fn() + 'static) {
    // SAFETY: hilo principal; el almacén por identificador es de macOS 14, y antes no hay nada que borrar. Lo retiene
    // WebKit mientras borra.
    unsafe {
        let clase = class!(WKWebsiteDataStore);
        let sabe: BOOL = msg_send![clase, respondsToSelector: sel!(dataStoreForIdentifier:)];
        if sabe == NO {
            return al_acabar();
        }
        let id: Id = msg_send![class!(NSUUID), alloc];
        let id: Id = msg_send![id, initWithUUIDString: texto(donde)];
        let almacen: Id = msg_send![clase, dataStoreForIdentifier: id];
        let _: () = msg_send![id, release];
        let todo: Id = msg_send![clase, allWebsiteDataTypes];
        let siempre: Id = msg_send![class!(NSDate), distantPast];
        let hecho = RcBlock::new(al_acabar);
        let _: () = msg_send![
            almacen,
            removeDataOfTypes: todo,
            modifiedSince: siempre,
            completionHandler: &*hecho
        ];
    }
}

fn compilar_fijas() {
    let permitidos: Vec<String> = DENTRO.with(|d| {
        *d.listo.borrow_mut() = None;
        let mut todos: Vec<String> = d.sin_cifrar.borrow().iter().cloned().collect();
        todos.sort();
        todos
    });
    compilar("fijas", reglas::de_siempre(&permitidos), |hecha| {
        DENTRO.with(|d| {
            *d.listo.borrow_mut() = Some(match hecha {
                Some(_) => Ok(()),
                None => Err("macOS no ha aceptado las reglas que protegen este Mac".to_owned()),
            });
            if let Some(hecha) = hecha {
                d.fijas.set(hecha);
            }
        });
        repartir_reglas();
        // Quien espera a que esté listo no tiene otra página que se lo diga.
        DENTRO.with(|d| d.contar(Cual(0), Suceso::Cambia));
    });
}

/// Borra las compiladas que ya no se usan: cada lista nueva deja la suya, y ocupan.
fn limpiar_compiladas() {
    let compiladas = DENTRO.with(|d| d.compiladas.get());
    let vistas = RcBlock::new(move |todas: Id| {
        let vigentes: HashSet<String> =
            DENTRO.with(|d| d.vigentes.borrow().values().cloned().collect());
        // SAFETY: hilo principal; WebKit da una lista viva de cadenas, y copia el bloque.
        unsafe {
            let cuantas: usize = msg_send![todas, count];
            for i in 0..cuantas {
                let nombre = leer(msg_send![todas, objectAtIndex: i]);
                if vigentes.contains(&nombre) {
                    continue;
                }
                let nada = RcBlock::new(|_: Id| {});
                let _: () = msg_send![
                    compiladas,
                    removeContentRuleListForIdentifier: texto(&nombre),
                    completionHandler: &*nada
                ];
            }
        }
    });
    // SAFETY: hilo principal; el almacén de reglas vive lo que el proceso.
    unsafe {
        let _: () = msg_send![
            compiladas,
            getAvailableContentRuleListIdentifiers: &*vistas
        ];
    }
}

/// Compila unas reglas, o usa las de la otra vez si son las mismas. Da la lista, retenida.
fn compilar(nombre: &str, reglas: String, al_acabar: impl Fn(Option<Id>) + 'static) {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut resumen = DefaultHasher::new();
    reglas.hash(&mut resumen);
    let suyo = format!("{nombre}-{:016x}", resumen.finish());
    let (de_que, apuntada) = (nombre.to_owned(), suyo.clone());
    let al_acabar = move |hecha: Option<Id>| {
        if hecha.is_some() {
            DENTRO.with(|d| {
                d.vigentes
                    .borrow_mut()
                    .insert(de_que.clone(), apuntada.clone())
            });
        }
        al_acabar(hecha);
    };
    let compiladas = DENTRO.with(|d| d.compiladas.get());
    let al_acabar = Rc::new(al_acabar);
    let retener = |lista: Id| {
        // SAFETY: WebKit da una lista viva o nula; se retiene mientras viva el proceso.
        (!lista.is_null()).then(|| unsafe {
            let suya: Id = msg_send![lista, retain];
            suya
        })
    };
    let ya = {
        let suyo = suyo.clone();
        RcBlock::new(move |lista: Id, _: Id| {
            if let Some(lista) = retener(lista) {
                al_acabar(Some(lista));
                return;
            }
            let al_acabar = al_acabar.clone();
            let hecha = RcBlock::new(move |lista: Id, _: Id| al_acabar(retener(lista)));
            // SAFETY: hilo principal; el almacén vive lo que el proceso y WebKit copia el bloque.
            unsafe {
                let _: () = msg_send![
                    compiladas,
                    compileContentRuleListForIdentifier: texto(&suyo),
                    encodedContentRuleList: texto(&reglas),
                    completionHandler: &*hecha
                ];
            }
        })
    };
    // SAFETY: lo mismo que arriba.
    unsafe {
        let _: () = msg_send![
            compiladas,
            lookUpContentRuleListForIdentifier: texto(&suyo),
            completionHandler: &*ya
        ];
    }
}

/// Así se llama la lista que avisa a [`delegado`] de lo que ha parado.
const SIN_HABLAR: &str = "sin-hablar";
/// Lo que pide `pagina.js` nada más callar la página, para saber que lo que se pare se ve. No existe.
const DE_PRUEBA: &str = "https://undaload.invalid/";

/// Corre en el mundo de la página, que es donde viven sus canales, y solo mientras se prueba un mando: lo que fuera a mandar
/// por ellos no sale, y se cuenta. Lo mismo con las ventanas, que sin gesto de la persona WebKit no abre ni lo dice. También en los marcos que son de ella.
const SIN_CANALES: &str = r#"
    let quiso = false;
    const deshacer = [];
    const callar = (w) => {
      const [de, manda, abre] = [w.WebSocket.prototype, w.WebSocket.prototype.send, w.WebSocket];
      de.send = function () { quiso = true; };
      w.WebSocket = new Proxy(abre, { construct: (t, a, n) => { quiso = true; return Reflect.construct(t, a, n); } });
      const [puesto, ventana] = [w.WebSocket, w.open];
      w.open = () => { quiso = true; return null; };
      deshacer.push(() => { de.send = manda; w.open = ventana; if (w.WebSocket === puesto) w.WebSocket = abre; });
      for (let i = 0; i < w.length; i++) {
        let suya = null;
        try { suya = w[i].WebSocket && w[i]; } catch {}
        if (suya) callar(suya);
      }
    };
    callar(window);
    await new Promise((sigue) => addEventListener(sena, sigue, { once: true }));
    for (const d of deshacer) d();
    return JSON.stringify(quiso);
"#;

/// Deja a la página sin poder hablar con nadie, o se lo devuelve.
fn callar(p: &Puesta, si: bool) {
    p.callada.set(si);
    DENTRO.with(|d| d.poner_reglas(p));
}

/// Les pone a todas las páginas abiertas las reglas de ahora.
fn repartir_reglas() {
    DENTRO.with(|d| {
        let puestas: Vec<Rc<Puesta>> = d.puestas.borrow().values().cloned().collect();
        for p in puestas {
            d.poner_reglas(&p);
        }
    });
}

impl Dentro {
    fn poner_reglas(&self, p: &Puesta) {
        // SAFETY: hilo principal; el controlador de la página y las listas están retenidos.
        unsafe {
            let _: () = msg_send![p.contenido, removeAllContentRuleLists];
            if p.sesion == Sesion::Router {
                // Estas lo cortan todo menos el router. Las de siempre lo pasarían a cifrado.
                let _: () = msg_send![p.contenido, addContentRuleList: self.del_router.get()];
                return;
            }
            let poner = |lista: Id| {
                if !lista.is_null() {
                    let _: () = msg_send![p.contenido, addContentRuleList: lista];
                }
            };
            poner(self.fijas.get());
            if p.callada.get() {
                poner(self.sin_hablar.get());
            }
            if p.filtrada.get() {
                poner(self.de_otros.get());
                self.listas.borrow().iter().copied().for_each(poner);
            }
        }
    }

    /// Los procesos de las páginas que van por Tor, que dan la hora en UTC: la del Mac diría por dónde anda la persona. Lo hace
    /// WebKit, también en los marcos y en los trabajadores, sin poner nada en las páginas. Nulo si este macOS no sabe.
    fn en_utc(&self) -> Id {
        if let Some(ya) = self.procesos_en_utc.get() {
            return ya;
        }
        // SAFETY: hilo principal. No son públicos, así que se comprueba que estén, y los tipos son los de sus cabeceras. Se
        // retiene para lo que dure el navegador.
        let suyos: Id = unsafe {
            let hace: BOOL = msg_send![
                class!(WKProcessPool),
                instancesRespondToSelector: sel!(_initWithConfiguration:)
            ];
            match rune_objc::sel::lookup_class(c"_WKProcessPoolConfiguration") {
                Some(clase) if hace != NO => {
                    let ajustes: Id = msg_send![clase, new];
                    let sabe: BOOL =
                        msg_send![ajustes, respondsToSelector: sel!(setTimeZoneOverride:)];
                    let grupo = if sabe == NO {
                        ptr::null_mut()
                    } else {
                        let _: () = msg_send![ajustes, setTimeZoneOverride: texto("UTC")];
                        let grupo: Id = msg_send![class!(WKProcessPool), alloc];
                        msg_send![grupo, _initWithConfiguration: ajustes]
                    };
                    let _: () = msg_send![ajustes, release];
                    grupo
                }
                _ => ptr::null_mut(),
            }
        };
        self.procesos_en_utc.set(Some(suyos));
        suyos
    }

    /// Un almacén que sale por el intermediario; nulo si no se puede.
    unsafe fn nuevo_almacen(&self, cual: Almacen) -> Id {
        /// El de las sesiones que se guardan. Fijo: es como WebKit encuentra las de la otra vez.
        const SUYO: &str = "6B1D9C52-7E0A-4B7C-9E55-0D5A4C2F8A61";
        let camino = self.camino.borrow().clone();
        let Some(camino) = camino else {
            return ptr::null_mut();
        };
        // Con quién va, y dónde se guarda, si se guarda.
        let (quien, donde) = match cual {
            Almacen::De(Sesion::Guardada) => ("v0".to_owned(), Some(SUYO.to_owned())),
            Almacen::De(Sesion::Plataforma(suya)) => {
                (suya.quien().to_owned(), Some(suya.almacen().to_owned()))
            }
            Almacen::De(Sesion::Fuente(suya)) => (suya.quien(), Some(suya.almacen())),
            Almacen::De(Sesion::Privada(n)) => (format!("v{n}"), None),
            Almacen::De(Sesion::Router) => (router::QUIEN.to_owned(), None),
            Almacen::De(Sesion::Anonima) => ("ficha".to_owned(), None),
            Almacen::De(Sesion::PorMiConexion(n)) => (format!("{POR_MI_CONEXION}{n}"), None),
            Almacen::De(Sesion::Cortada(n)) => (format!("{CORTADA}{n}"), None),
            Almacen::Tor => ("tor".to_owned(), None),
            Almacen::SinTor => (SIN_TOR.to_owned(), None),
        };
        // SAFETY: hilo principal; el almacén por identificador es de macOS 14, y antes de esa versión se
        // devuelve nulo sin llegar a él.
        unsafe {
            let clase = class!(WKWebsiteDataStore);
            let sabe: BOOL = msg_send![clase, respondsToSelector: sel!(dataStoreForIdentifier:)];
            if sabe == NO {
                return ptr::null_mut();
            }
            let almacen: Id = if let Some(donde) = donde {
                let id: Id = msg_send![class!(NSUUID), alloc];
                let id: Id = msg_send![id, initWithUUIDString: texto(&donde)];
                let almacen: Id = msg_send![clase, dataStoreForIdentifier: id];
                let _: () = msg_send![id, release];
                almacen
            } else {
                msg_send![clase, nonPersistentDataStore]
            };
            if almacen.is_null() || !salida::poner(almacen, &camino, &quien) {
                return ptr::null_mut();
            }
            msg_send![almacen, retain]
        }
    }

    fn almacen(&self, sesion: Sesion) -> Option<Id> {
        // Sin sus reglas podría salir de él, y por Tor no hay red de casa.
        if sesion == Sesion::Router && (self.del_router.get().is_null() || self.por_tor()) {
            return None;
        }
        let cual = Almacen::para(sesion, self.por_tor(), self.relevado.get());
        if let Some(almacen) = self.almacenes.borrow().get(&cual) {
            return Some(*almacen);
        }
        // SAFETY: hilo principal.
        let almacen = unsafe { self.nuevo_almacen(cual) };
        if almacen.is_null() {
            return None;
        }
        self.almacenes.borrow_mut().insert(cual, almacen);
        Some(almacen)
    }

    /// Hace una página, con sus ajustes o con los que da WebKit cuando la abre otra.
    fn nueva(&self, sesion: Sesion, de_otra: Option<Id>) -> Option<(Cual, Id)> {
        let relevada = self.por_tor() && self.relevado.get();
        let almacen = self.almacen(sesion)?;
        let cual = Cual(self.siguiente.replace(self.siguiente.get() + 1));
        // SAFETY: hilo principal. Los selectores y sus tipos son los de las cabeceras de WebKit, todos de
        // macOS 13 o anteriores. La vista y su controlador se sueltan en `quitar`.
        unsafe {
            let ajustes: Id = match de_otra {
                Some(suyos) => suyos,
                None => {
                    let nuevos: Id = msg_send![class!(WKWebViewConfiguration), new];
                    msg_send![nuevos, autorelease]
                }
            };
            if de_otra.is_none() && self.por_tor() && !matches!(sesion, Sesion::PorMiConexion(_)) {
                let suyos = self.en_utc();
                if !suyos.is_null() {
                    let _: () = msg_send![ajustes, setProcessPool: suyos];
                }
            }
            let _: () = msg_send![ajustes, setWebsiteDataStore: almacen];
            let _: () = msg_send![ajustes, setApplicationNameForUserAgent: texto(COMO)];
            let _: () = msg_send![ajustes, setUpgradeKnownHostsToHTTPS: YES];
            // Un vídeo con sonido espera a que se pulse.
            let _: () = msg_send![ajustes, setMediaTypesRequiringUserActionForPlayback: 1_usize];
            // La tele pediría el vídeo ella, sin la VPN ni el filtro. Para eso está la de la app.
            let _: () = msg_send![ajustes, setAllowsAirPlayForMediaPlayback: NO];
            let gustos: Id = msg_send![class!(WKPreferences), new];
            let _: bool = salida::cerrar_atajos(gustos);
            let _: () = msg_send![gustos, setElementFullscreenEnabled: YES];
            let _: () = msg_send![gustos, setJavaScriptCanOpenWindowsAutomatically: NO];
            self.avisar_de_fraudes(gustos);
            if sesion == Sesion::Router {
                salida::sin_frenar(gustos);
            }
            let _: () = msg_send![ajustes, setPreferences: gustos];
            let _: () = msg_send![gustos, release];

            let contenido: Id = msg_send![class!(WKUserContentController), new];
            let mundo: Id = msg_send![class!(WKContentWorld), worldWithName: texto(MUNDO)];
            let guion: Id = msg_send![class!(WKUserScript), alloc];
            let guion: Id = msg_send![
                guion,
                initWithSource: texto(GUION),
                injectionTime: 0_isize,
                forMainFrameOnly: YES,
                inContentWorld: mundo
            ];
            let _: () = msg_send![contenido, addUserScript: guion];
            let _: () = msg_send![guion, release];
            let marcos: Id = msg_send![class!(WKUserScript), alloc];
            let marcos: Id = msg_send![
                marcos,
                initWithSource: texto(EN_LOS_MARCOS),
                injectionTime: 0_isize,
                forMainFrameOnly: NO,
                inContentWorld: mundo
            ];
            let _: () = msg_send![contenido, addUserScript: marcos];
            let _: () = msg_send![marcos, release];
            if sesion == Sesion::Router {
                let suyo: Id = msg_send![class!(WKUserScript), alloc];
                let suyo: Id = msg_send![
                    suyo,
                    initWithSource: texto(router::GUION),
                    injectionTime: 0_isize,
                    forMainFrameOnly: YES,
                    inContentWorld: mundo
                ];
                let _: () = msg_send![contenido, addUserScript: suyo];
                let _: () = msg_send![suyo, release];
            }
            let _: () = msg_send![
                contenido,
                addScriptMessageHandler: self.delegado.get(),
                contentWorld: mundo,
                name: texto("undaload")
            ];
            let _: () = msg_send![ajustes, setUserContentController: contenido];

            let vista: Id = msg_send![delegado::clase_de_vista(), alloc];
            let vista: Id = msg_send![vista, initWithFrame: recta(0.0, 0.0, 800.0, 600.0), configuration: ajustes];
            if vista.is_null() {
                return None;
            }
            let _: () = msg_send![vista, setNavigationDelegate: self.delegado.get()];
            let _: () = msg_send![vista, setUIDelegate: self.delegado.get()];
            let _: () = msg_send![vista, setAllowsBackForwardNavigationGestures: YES];
            let _: () = msg_send![vista, setAllowsMagnification: YES];
            for clave in delegado::SE_MIRA {
                let _: () = msg_send![
                    vista,
                    addObserver: self.delegado.get(),
                    forKeyPath: texto(clave),
                    options: 0_usize,
                    context: ptr::null_mut::<c_void>()
                ];
            }
            let puesta = Rc::new(Puesta {
                cual,
                sesion,
                relevada,
                contenido,
                filtrada: Cell::new(true),
                vuelta: Cell::new(self.otra_vuelta()),
                espera: RefCell::default(),
                pedida: Cell::new(false),
                va_a_lo_pedido: Cell::new(false),
                adonde: RefCell::default(),
                cifrada_por_nosotros: Cell::new(false),
                manda_datos: Cell::new(false),
                pulsado: RefCell::default(),
                sin_persona: Cell::new(None),
                callada: Cell::new(false),
                donde_vuelve: RefCell::default(),
                quiso: Cell::new(false),
                vigilada: Cell::new(false),
                para_subir: RefCell::default(),
                marcos: RefCell::default(),
                en_marco: RefCell::default(),
            });
            self.poner_reglas(&puesta);
            self.puestas.borrow_mut().insert(vista as usize, puesta);
            Some((cual, vista))
        }
    }

    /// El aviso de webs fraudulentas pregunta a un servicio de fuera, y no por el intermediario: solo con la
    /// conexión de siempre.
    ///
    /// # Safety
    /// En el hilo principal, con un `WKPreferences` vivo.
    unsafe fn avisar_de_fraudes(&self, gustos: Id) {
        let normal = self
            .camino
            .borrow()
            .as_ref()
            .is_some_and(|c| c.por == Por::Normal);
        let puesto = if normal { YES } else { NO };
        // SAFETY: lo garantiza quien llama.
        let _: () = unsafe { msg_send![gustos, setFraudulentWebsiteWarningEnabled: puesto] };
    }

    /// Suelta una vista y, con la última de una sesión privada, todo lo de esa sesión.
    fn quitar(&self, vista: Id) {
        let Some(p) = self.puestas.borrow_mut().remove(&(vista as usize)) else {
            return;
        };
        // Una web que espera respuesta se queda colgada, y WebKit se queja si nunca llega.
        contestar_a(&p, &Dicho::No);
        // SAFETY: hilo principal; es de `nueva`, y nadie la usa después.
        unsafe {
            for clave in delegado::SE_MIRA {
                let _: () = msg_send![
                    vista,
                    removeObserver: self.delegado.get(),
                    forKeyPath: texto(clave)
                ];
            }
            let _: () = msg_send![vista, setNavigationDelegate: ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![vista, setUIDelegate: ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![vista, stopLoading];
            let _: () = msg_send![vista, removeFromSuperview];
            // El controlador retiene al delegado hasta que se le quita.
            let _: () = msg_send![p.contenido, removeAllScriptMessageHandlers];
            let _: () = msg_send![p.contenido, release];
            let _: () = msg_send![vista, release];
        }
        if self.puestas.borrow().values().any(|o| o.sesion == p.sesion) {
            return;
        }
        // El de siempre se queda. Con los demás se va lo que tuvieran; lo de una plataforma está guardado.
        if p.sesion == Sesion::Guardada {
            return;
        }
        let suyo = self.almacenes.borrow_mut().remove(&Almacen::De(p.sesion));
        if let Some(almacen) = suyo {
            // SAFETY: se retuvo al crearlo, y ninguna página lo usa ya. Con el del router se van las galletas y la clave.
            let _: () = unsafe { msg_send![almacen, release] };
        }
    }

    /// El filtro que le toca a esa web.
    fn acomodar(&self, p: &Puesta, url: &str) {
        let quiere = crate::direccion::sitio(url)
            .is_none_or(|sitio| !self.abiertas.borrow().contains(&sitio));
        if p.filtrada.replace(quiere) != quiere {
            self.poner_reglas(p);
        }
    }
}

fn contestar_a(p: &Puesta, dicho: &Dicho) {
    let Some(espera) = p.espera.borrow_mut().take() else {
        return;
    };
    match espera {
        Espera::Aviso(b) => b.call(()),
        Espera::Confirma(b) => b.call((if *dicho == Dicho::No { NO } else { YES },)),
        Espera::Escribe(b) => b.call((match dicho {
            Dicho::Escrito(t) => texto(t),
            Dicho::Si => texto(""),
            Dicho::No | Dicho::Entrar(..) => ptr::null_mut(),
        },)),
        Espera::Entrar(b) => {
            let Dicho::Entrar(usuario, clave) = dicho else {
                // `NSURLSessionAuthChallengeCancelAuthenticationChallenge`: enseña lo que diga el router.
                return b.call((2, ptr::null_mut()));
            };
            // SAFETY: con dos cadenas vivas. Vale mientras dure la sesión, que no se guarda (`...ForSession`).
            let con: Id = unsafe {
                msg_send![
                    class!(NSURLCredential),
                    credentialWithUser: texto(usuario),
                    password: texto(clave),
                    persistence: 1_usize
                ]
            };
            // `NSURLSessionAuthChallengeUseCredential`.
            b.call((0, con));
        }
        // `WKNavigationActionPolicyAllow` o `...Cancel`.
        Espera::Reenvia(b, gustos) => {
            b.call((isize::from(*dicho != Dicho::No), gustos));
            // SAFETY: las retuvo quien preguntó, y se sueltan una vez.
            unsafe {
                let _: () = msg_send![gustos, release];
            }
        }
        Espera::Guarda(b, ruta) => b.call((if *dicho == Dicho::No {
            ptr::null_mut()
        } else {
            // SAFETY: con una cadena viva.
            unsafe { msg_send![class!(NSURL), fileURLWithPath: texto(&ruta.to_string_lossy())] }
        },)),
    }
}

/// Deja que otra app se ponga delante. Desde macOS 14 ninguna puede si la que está no quiere, y la app y el
/// navegador son dos procesos.
///
/// Se llama en el hilo principal.
pub fn ceder(pid: i32) {
    // SAFETY: hilo principal; con un proceso que ya no está se devuelve nulo, y el selector se comprueba.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let otra: Id = msg_send![
            class!(NSRunningApplication),
            runningApplicationWithProcessIdentifier: pid
        ];
        let sabe: BOOL = msg_send![app, respondsToSelector: sel!(yieldActivationToApplication:)];
        if !otra.is_null() && sabe != NO {
            let _: () = msg_send![app, yieldActivationToApplication: otra];
        }
    }
}

/// ¿Es ese proceso el que la persona tiene delante?
#[must_use]
pub fn esta_delante(pid: i32) -> bool {
    // SAFETY: `NSRunningApplication` se puede consultar desde cualquier hilo; con un proceso que ya no está se
    // devuelve nulo, y mandarle un mensaje a nulo contesta que no.
    unsafe {
        let otra: Id = msg_send![
            class!(NSRunningApplication),
            runningApplicationWithProcessIdentifier: pid
        ];
        let activa: BOOL = msg_send![otra, isActive];
        activa != NO
    }
}

/// Una página abierta. Al soltarla se cierra.
#[derive(Debug)]
pub struct Pagina {
    cual: Cual,
    vista: Id,
}

impl Drop for Pagina {
    fn drop(&mut self) {
        // Al salir del proceso el hilo puede haber soltado ya lo suyo.
        let _ = DENTRO.try_with(|d| d.quitar(self.vista));
    }
}

/// Lo que admite un guion.
enum Valor<'a> {
    Texto(&'a str),
    Numero(f64),
}

impl Pagina {
    /// Cómo se llama.
    #[must_use]
    pub fn cual(&self) -> Cual {
        self.cual
    }

    /// Es de antes de cambiar de camino con Tor: para ir a otra parte hace falta una nueva.
    #[must_use]
    pub fn es_de_antes(&self) -> bool {
        self.puesta()
            .is_some_and(|p| DENTRO.with(|d| d.es_de_antes(&p)))
    }

    /// Con qué sesión va.
    #[must_use]
    pub fn sesion(&self) -> Option<Sesion> {
        self.puesta().map(|p| p.sesion)
    }

    fn puesta(&self) -> Option<Rc<Puesta>> {
        DENTRO.with(|d| d.puesta(self.vista))
    }

    /// La pone dentro de una vista de la ventana, que manda en su tamaño.
    ///
    /// # Safety
    /// `hueco` es una `NSView` viva, y se llama en el hilo principal.
    pub unsafe fn meter_en(&self, hueco: *mut c_void) {
        let hueco: Id = hueco.cast();
        // SAFETY: lo garantiza quien llama; la vista está viva mientras viva `self`.
        unsafe {
            let padre: Id = msg_send![self.vista, superview];
            if padre != hueco {
                let _: () = msg_send![hueco, addSubview: self.vista];
            }
        }
    }

    /// Le da el teclado.
    pub fn enfocar(&self) {
        // SAFETY: hilo principal; la ventana puede ser nula y entonces no hace nada.
        unsafe {
            let ventana: Id = msg_send![self.vista, window];
            let _: BOOL = msg_send![ventana, makeFirstResponder: self.vista];
        }
    }

    /// Lo que se abre ahora no lo pide la página.
    fn lo_pide_la_persona(&self) {
        if let Some(p) = self.puesta() {
            p.pedida.set(true);
        }
    }

    /// Va a una dirección, siempre cifrada salvo que la persona haya dicho otra cosa.
    pub fn ir(&self, url: &str) {
        let direccion = a_url(url);
        // WebKit se adelanta a conectar antes de preguntar si puede: aquí no llega ni a pedírselo.
        let derecho = url::Url::parse(url).is_ok_and(|u| crate::direccion::se_salta_el_camino(&u));
        if direccion.is_null() || derecho {
            return;
        }
        // Es de antes de cambiar de camino con Tor: ni se adelanta.
        if self.es_de_antes() {
            DENTRO.with(|d| d.contar(self.cual, Suceso::Releva(url.to_owned())));
            return;
        }
        self.lo_pide_la_persona();
        // SAFETY: hilo principal, con una dirección viva.
        unsafe {
            let peticion: Id = msg_send![class!(NSURLRequest), requestWithURL: direccion];
            let _: Id = msg_send![self.vista, loadRequest: peticion];
        }
    }

    pub fn atras(&self) {
        self.lo_pide_la_persona();
        // SAFETY: hilo principal.
        let _: Id = unsafe { msg_send![self.vista, goBack] };
    }

    pub fn adelante(&self) {
        self.lo_pide_la_persona();
        // SAFETY: hilo principal.
        let _: Id = unsafe { msg_send![self.vista, goForward] };
    }

    pub fn recargar(&self) {
        // SAFETY: hilo principal.
        let _: Id = unsafe { msg_send![self.vista, reload] };
    }

    /// Vuelve atrás porque lo pide el asistente. Si para eso hay que mandar otra vez un formulario, no se va: ver
    /// `que_se_hace`.
    pub fn atras_el_asistente(&self) {
        let al_acabar = self.sin_la_persona();
        self.atras();
        al_acabar();
    }

    /// La abre otra vez porque lo pide el asistente. Recargar la respuesta a un formulario lo manda de nuevo, y sería
    /// otro pedido u otro mensaje: se pide su dirección, sin datos.
    pub fn abrir_otra_vez(&self, url: &str) {
        let al_acabar = self.sin_la_persona();
        self.ir(url);
        al_acabar();
    }

    pub fn parar(&self) {
        // SAFETY: hilo principal.
        let _: () = unsafe { msg_send![self.vista, stopLoading] };
    }

    /// Agranda la página entera, letra y dibujos.
    pub fn ampliar(&self, cuanto: f64) {
        // SAFETY: hilo principal.
        let _: () = unsafe { msg_send![self.vista, setPageZoom: cuanto] };
    }

    /// Cómo está ahora.
    #[must_use]
    pub fn estado(&self) -> Estado {
        // SAFETY: hilo principal; son las propiedades de `WKWebView`.
        unsafe {
            let url = delegado::que_ensena(self.vista);
            let si = |b: BOOL| b != NO;
            let carga = si(msg_send![self.vista, isLoading]);
            let progreso: f64 = msg_send![self.vista, estimatedProgress];
            Estado {
                titulo: leer(msg_send![self.vista, title]),
                progreso: carga.then_some(progreso),
                atras: si(msg_send![self.vista, canGoBack]),
                adelante: si(msg_send![self.vista, canGoForward]),
                cifrada: url.starts_with("https://")
                    && si(msg_send![self.vista, hasOnlySecureContent]),
                url,
            }
        }
    }

    /// Busca en la página y dice si está. Da la vuelta al llegar al final.
    pub fn buscar(&self, que: &str, hacia_atras: bool, al_saberlo: impl Fn(bool) + 'static) {
        // SAFETY: hilo principal; WebKit copia el bloque y le pasa un `WKFindResult` vivo.
        unsafe {
            let como: Id = msg_send![class!(WKFindConfiguration), new];
            let atras = if hacia_atras { YES } else { NO };
            let _: () = msg_send![como, setBackwards: atras];
            let _: () = msg_send![como, setWraps: YES];
            let hallado = RcBlock::new(move |fin: Id| {
                let esta: BOOL = msg_send![fin, matchFound];
                al_saberlo(esta != NO);
            });
            let _: () = msg_send![
                self.vista,
                findString: texto(que),
                withConfiguration: como,
                completionHandler: &*hallado
            ];
            let _: () = msg_send![como, release];
        }
    }

    /// Abre el cuadro de imprimir de macOS, que también guarda en PDF.
    pub fn imprimir(&self) {
        // SAFETY: hilo principal; sin ventana no hay dónde ponerlo.
        unsafe {
            let ventana: Id = msg_send![self.vista, window];
            if ventana.is_null() {
                return;
            }
            let papel: Id = msg_send![class!(NSPrintInfo), sharedPrintInfo];
            let trabajo: Id = msg_send![self.vista, printOperationWithPrintInfo: papel];
            // Sin medida, WebKit imprime una hoja en blanco.
            let hoja: Id = msg_send![trabajo, view];
            let _: () = msg_send![hoja, setFrame: recta(0.0, 0.0, 595.0, 842.0)];
            let _: () = msg_send![
                trabajo,
                runOperationModalForWindow: ventana,
                delegate: ptr::null_mut::<AnyObject>(),
                didRunSelector: Option::<rune_objc::runtime::Sel>::None,
                contextInfo: ptr::null_mut::<c_void>()
            ];
        }
    }

    /// Contesta a lo que ha preguntado la web.
    pub fn contestar(&self, dicho: &Dicho) {
        if let Some(p) = self.puesta() {
            contestar_a(&p, dicho);
        }
    }

    /// Lo que se puede bajar de ella.
    pub fn cosas(&self, al_saberlo: impl FnOnce(Option<Cosas>) + 'static) {
        self.pedir("return JSON.stringify(undaload.cosas())", &[], al_saberlo);
    }

    /// ¿Tiene un texto que leer?
    pub fn se_puede_leer(&self, al_saberlo: impl FnOnce(bool) + 'static) {
        self.pedir(
            "return JSON.stringify(undaload.sePuedeLeer())",
            &[],
            move |si: Option<bool>| al_saberlo(si.unwrap_or_default()),
        );
    }

    /// Enseña solo su texto, con ese estilo. Dice si ha podido.
    pub fn leer_aparte(&self, estilo: &str, al_saberlo: impl FnOnce(bool) + 'static) {
        self.pedir(
            "return JSON.stringify(undaload.leerAparte(estilo))",
            &[("estilo", Valor::Texto(estilo))],
            move |si: Option<bool>| al_saberlo(si.unwrap_or_default()),
        );
    }

    /// Vuelve a la página de siempre.
    pub fn dejar_de_leer(&self) {
        self.pedir(
            "undaload.dejarDeLeer(); return 'true'",
            &[],
            |_: Option<bool>| {},
        );
    }

    /// Saca el vídeo a una ventanita, o lo devuelve. Dice si había alguno.
    pub fn flotar(&self, al_saberlo: impl FnOnce(bool) + 'static) {
        self.pedir(
            "return JSON.stringify(undaload.flotar())",
            &[],
            move |si: Option<bool>| al_saberlo(si.unwrap_or_default()),
        );
    }

    /// El asistente empieza o deja de llevarla: mientras, se avisa si la toca la persona.
    pub fn atender(&self, si: bool) {
        let codigo = if si {
            "undaload.atender(true); return 'true'"
        } else {
            "undaload.atender(false); return 'true'"
        };
        if !si && let Some(p) = self.puesta() {
            p.sin_persona.set(None);
            // A los marcos se les pide que atiendan al mirarlos.
            for m in p.marcos.borrow().iter() {
                let codigo = "globalThis.undaload?.atender(false); return 'true'";
                pedir_en(self.vista, m.info, false, codigo, &[], |_: Option<bool>| {});
            }
        }
        self.pedir_con(false, codigo, &[], |_: Option<bool>| {});
    }

    /// Su texto, para el asistente. De qué sitio es lo dice el documento que se lee: la dirección de la vista cambia en
    /// cuanto se va a otra, con la de antes aún delante.
    pub fn texto(&self, al_saberlo: impl FnOnce(Option<Texto>) + 'static) {
        if self.es_de_una_fuente() {
            return al_saberlo(None);
        }
        self.pedir_con(
            false,
            "return JSON.stringify(undaload.texto())",
            &[],
            move |t: Option<Texto>| {
                al_saberlo(t.and_then(|t| {
                    let sitio = crate::direccion::de_origen(&t.origen)?;
                    Some(Texto { sitio, ..t })
                }));
            },
        );
    }

    /// Lo que se puede pulsar o rellenar en ella, y de qué sitio es, en la misma respuesta. Lo que no es de una web, como
    /// una página en blanco, no se mira.
    pub fn elementos(&self, al_saberlo: impl FnOnce(Option<Mirada>) + 'static) {
        let Some(puesta) = self.puesta().filter(|_| !self.es_de_una_fuente()) else {
            return al_saberlo(None);
        };
        puesta.en_marco.borrow_mut().clear();
        let vuelta = puesta.vuelta.get();
        let cargando = self.estado().progreso.is_some();
        let vista = self.vista;
        self.pedir_con(
            false,
            "return JSON.stringify(undaload.elementos(vuelta))",
            &[("vuelta", Valor::Numero(vuelta as f64))],
            move |m: Option<Mirado>| {
                let mirada = m.and_then(|m| {
                    Some(Mirada {
                        sitio: crate::direccion::de_origen(&m.origen)?,
                        origen: m.origen,
                        pestana: 0,
                        cargando,
                        mandos: m.mandos,
                        tapados: m.tapados,
                        tapan: m.tapan,
                        puerta: m.delante.puerta(),
                        asoma: m.asoma,
                    })
                });
                match mirada {
                    Some(m) if puesta.vuelta.get() == vuelta => {
                        mirar_los_marcos(vista, &puesta, m, al_saberlo);
                    }
                    otra => al_saberlo(otra),
                }
            },
        );
    }

    /// De qué web es lo que hay delante, y si es una puerta que solo puede pasar la persona.
    pub fn puerta(&self, al_saberlo: impl FnOnce(Option<(String, Option<Puerta>)>) + 'static) {
        self.pedir_con(
            false,
            "return JSON.stringify(undaload.delante())",
            &[],
            move |d: Option<Delante>| {
                al_saberlo(
                    d.and_then(|d| Some((crate::direccion::de_origen(&d.origen)?, d.puerta()))),
                );
            },
        );
    }

    /// El documento que se ve en ella, si no es una página: un PDF, por ejemplo. Lo pide otra vez, con la sesión que tenga.
    pub fn documento(&self, al_saberlo: impl FnOnce(Option<Servido>) + 'static) {
        if self.es_de_una_fuente() || self.es_del_router() {
            return al_saberlo(None);
        }
        let tope = crate::documento::MAX_DE_WEB as f64;
        self.pedir_con(
            false,
            "return JSON.stringify(await undaload.documento(tope))",
            &[("tope", Valor::Numero(tope))],
            move |d: Option<Option<Servido>>| al_saberlo(d.flatten()),
        );
    }

    /// Dónde está, en puntos desde la esquina de arriba. Nada si ya no está.
    pub fn senalar(&self, asa: Asa, al_saberlo: impl FnOnce(Option<[f64; 4]>) + 'static) {
        if !self.vale(asa) {
            return al_saberlo(None);
        }
        let (vista, marco) = (self.vista, self.marco_de(asa));
        let en = marco.as_ref().map_or(ptr::null_mut(), |m| m.info);
        pedir_en(
            vista,
            en,
            false,
            "return JSON.stringify(undaload.senalar(n))",
            &[("n", Valor::Numero(f64::from(asa.n)))],
            move |donde: Option<Option<[f64; 4]>>| match (donde.flatten(), marco) {
                // Lo que dice un marco es desde su esquina, no desde la de la página.
                (Some([x, y, ancho, alto]), Some(m)) => {
                    donde_estan(vista, &[m], move |sitios| {
                        let suyo = sitios.first().copied().flatten();
                        al_saberlo(suyo.map(|[mx, my, ..]| [mx + x, my + y, ancho, alto]));
                    });
                }
                (donde, _) => al_saberlo(donde),
            },
        );
    }

    /// Lo pulsa, si sigue diciendo lo mismo que cuando se enseñó. Lo que es de la persona no se toca ni
    /// pidiéndolo bien.
    pub fn pulsar(&self, e: &Elemento, al_saberlo: impl FnOnce(Hecho) + 'static) {
        // La persona ha dicho que sí a esto: es como si lo pulsara ella.
        if let Some(p) = self.puesta() {
            p.sin_persona.set(None);
        }
        self.hacer(
            "return JSON.stringify(undaload.pulsar(n, JSON.parse(era)))",
            e,
            "",
            true,
            al_saberlo,
        );
    }

    /// Lo pulsa sin que la persona haya dicho que sí, con la página incomunicada: abre un menú, cambia de pestaña o despliega
    /// algo, y si lo que hacía era pedir, mandar o ir a otra parte, no sale y se dice. [`Hecho::Apagado`], sin tocarlo, si
    /// no se puede asegurar: la página ya tiene por dónde hablar, o este macOS no sabe callarla.
    pub fn probar(&self, e: &Elemento, al_saberlo: impl FnOnce(Probado) + 'static) {
        self.probar_con(e, "", al_saberlo);
    }

    /// En esta página se va a entrar en una web que al acabar manda a `donde`, una dirección de este Mac en la que espera la
    /// app. En vez de ir, se cuenta con [`Suceso::Vuelve`], una sola vez. Vale también para las ventanas que abra ella.
    pub fn esperar_vuelta(&self, donde: String) {
        if let Some(p) = self.puesta() {
            p.donde_vuelve.replace(Some(donde));
        }
    }

    /// Le da a una tecla estando en ese mando, con las mismas condiciones.
    pub fn teclear(&self, e: &Elemento, cual: Tecla, al_saberlo: impl FnOnce(Probado) + 'static) {
        self.probar_con(e, cual.en_la_web(), al_saberlo);
    }

    /// Corre la página, o la lista en la que está ese mando, y espera a lo que cargue al correrla. Es lo que hace la rueda:
    /// ni pulsa nada ni necesita permiso.
    pub fn mover(
        &self,
        e: Option<&Elemento>,
        hacia: Hacia,
        al_saberlo: impl FnOnce(Hecho) + 'static,
    ) {
        if e.is_some_and(|e| !self.vale(e.asa)) || self.es_del_router() || self.es_de_una_fuente() {
            return al_saberlo(Hecho::YaNoEsta);
        }
        let marco = e.and_then(|e| self.marco_de(e.asa));
        let en = marco.as_ref().map_or(ptr::null_mut(), |m| m.info);
        let hacia = match hacia {
            Hacia::PaginaAbajo => "abajo",
            Hacia::PaginaArriba => "arriba",
            Hacia::Final => "final",
        };
        let al_acabar = self.sin_la_persona();
        pedir_en(
            self.vista,
            en,
            false,
            "return JSON.stringify(await undaload.mover(n, hacia))",
            &[
                ("n", Valor::Numero(e.map_or(-1.0, |e| f64::from(e.asa.n)))),
                ("hacia", Valor::Texto(hacia)),
            ],
            move |h: Option<Hecho>| {
                drop(marco);
                al_acabar();
                al_saberlo(h.unwrap_or(Hecho::YaNoEsta));
            },
        );
    }

    fn probar_con(&self, e: &Elemento, tecla: &str, al_saberlo: impl FnOnce(Probado) + 'static) {
        let no = |hecho| Probado { hecho, quiso: true };
        let hay = DENTRO.with(|d| !d.sin_hablar.get().is_null());
        let Some(puesta) = self.puesta().filter(|p| hay && p.sesion != Sesion::Router) else {
            return al_saberlo(no(Hecho::Apagado));
        };
        let al_acabar = self.sin_la_persona();
        puesta.quiso.set(false);
        puesta.vigilada.set(false);
        let vista = self.vista;
        callar(&puesta, true);
        // De los canales y de las ventanas no avisa WebKit. Este contesta cuando el otro le dice que ha acabado.
        let sena = una_sena();
        let hecho = Rc::new(Cell::new(Hecho::YaNoEsta));
        let fin = {
            let hecho = hecho.clone();
            move |canal: Option<bool>| {
                callar(&puesta, false);
                al_acabar();
                // Si no se ha visto la petición de prueba, lo demás tampoco se habría visto.
                let quiso = canal.unwrap_or(true) || puesta.quiso.get() || !puesta.vigilada.get();
                al_saberlo(Probado {
                    hecho: hecho.get(),
                    quiso,
                });
            }
        };
        correr(
            vista,
            ptr::null_mut(),
            Mundo::DeLaPagina,
            false,
            SIN_CANALES,
            &[("sena", Valor::Texto(&sena))],
            fin,
        );
        self.hacer(
            "return JSON.stringify(await undaload.probar(n, JSON.parse(era), texto))",
            e,
            tecla,
            false,
            move |h| {
                hecho.set(h);
                pedir_en(
                    vista,
                    ptr::null_mut(),
                    false,
                    "dispatchEvent(new Event(sena)); return 'true'",
                    &[("sena", Valor::Texto(&sena))],
                    |_: Option<bool>| {},
                );
            },
        );
    }

    /// Va adonde lleva ese enlace, sin pulsarlo.
    pub fn seguir_enlace(&self, e: &Elemento, al_saberlo: impl FnOnce(Hecho) + 'static) {
        if !e.solo_lleva() {
            return al_saberlo(Hecho::Apagado);
        }
        let al_acabar = self.sin_la_persona();
        self.hacer(
            "return JSON.stringify(undaload.ir(n, JSON.parse(era)))",
            e,
            "",
            false,
            move |h| {
                al_acabar();
                al_saberlo(h);
            },
        );
    }

    /// Escribe en él, con las mismas condiciones. Nadie ha dicho que sí a lo que la web haga al enterarse: ni corre con
    /// el gesto de la persona ni se le atiende lo que pida.
    pub fn rellenar(&self, e: &Elemento, que: &str, al_saberlo: impl FnOnce(Hecho) + 'static) {
        let al_acabar = self.sin_la_persona();
        self.hacer(
            "return JSON.stringify(await undaload.rellenar(n, JSON.parse(era), texto))",
            e,
            que,
            false,
            move |h| {
                al_acabar();
                al_saberlo(h);
            },
        );
    }

    /// Pone ese archivo en un campo de archivo, como si la persona lo hubiera elegido en el panel de macOS. En otro
    /// mando, no.
    pub fn subir(&self, e: &Elemento, ruta: &Path, al_saberlo: impl FnOnce(Hecho) + 'static) {
        let Some(puesta) = self.puesta().filter(|_| e.crudo.tipo == "file") else {
            return al_saberlo(Hecho::Apagado);
        };
        puesta.sin_persona.set(None);
        *puesta.para_subir.borrow_mut() = Some(ParaSubir {
            ruta: ruta.to_owned(),
            marco: self.marco_de(e.asa),
        });
        self.hacer_en(
            "return JSON.stringify(await undaload.subir(n, JSON.parse(era)))",
            e,
            "",
            // WebKit solo deja pedir un archivo a quien acaba de tocar la página.
            true,
            move |h| {
                puesta.para_subir.take();
                al_saberlo(h);
            },
        );
    }

    /// Entra en la página con esa cuenta, solo si es de ese origen. Lo comprueba la propia página, a la vez que escribe:
    /// ver `entrar` en `pagina.js`. Nunca en un marco.
    pub fn entrar(&self, origen: &str, con: &Credencial, al_saberlo: impl FnOnce(Hecho) + 'static) {
        if self.es_del_router() || self.es_de_una_fuente() {
            return al_saberlo(Hecho::YaNoEsta);
        }
        if let Some(p) = self.puesta() {
            p.sin_persona.set(None);
        }
        self.pedir_con(
            true,
            "return JSON.stringify(undaload.entrar(de, usuario, clave))",
            &[
                ("de", Valor::Texto(origen)),
                ("usuario", Valor::Texto(&con.usuario)),
                ("clave", Valor::Texto(&con.clave)),
            ],
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::Hecho)),
        );
    }

    /// Lo que hay en la página del router. Solo en su sesión.
    pub fn mirar_router(&self, e: &Encargo, al_saberlo: impl FnOnce(Option<Vista>) + 'static) {
        if !self.es_del_router() {
            return al_saberlo(None);
        }
        let vuelta = self.puesta().map_or(0, |p| p.vuelta.get());
        let puertos: Vec<u16> = e.puertos.iter().map(|p| p.puerto).collect();
        let puertos = serde_json::to_string(&puertos).unwrap_or_default();
        let sobran = serde_json::to_string(&e.sobran).unwrap_or_default();
        self.pedir_con(
            false,
            "return JSON.stringify(undaloadRouter.mirar(vuelta, JSON.parse(puertos), mac, JSON.parse(sobran)))",
            &[
                ("vuelta", Valor::Numero(vuelta as f64)),
                ("puertos", Valor::Texto(&puertos)),
                ("mac", Valor::Texto(&e.mac.to_string())),
                ("sobran", Valor::Texto(&sobran)),
            ],
            al_saberlo,
        );
    }

    /// Dónde está un mando del router, contando los marcos.
    pub fn senalar_en_router(&self, asa: Asa, al_saberlo: impl FnOnce(Option<[f64; 4]>) + 'static) {
        if !self.es_del_router() || !self.vale(asa) {
            return al_saberlo(None);
        }
        self.pedir_con(
            false,
            "return JSON.stringify(undaloadRouter.senalar(n))",
            &[("n", Valor::Numero(f64::from(asa.n)))],
            move |donde: Option<Option<[f64; 4]>>| al_saberlo(donde.flatten()),
        );
    }

    /// Pulsa un mando del router: de los que llevan a los puertos, o de los que guardan con `la_persona`, que ha
    /// dicho que sí a esos `datos`; si ya no son los que hay escritos, no. Los demás, nunca.
    pub fn pulsar_en_router(
        &self,
        m: &Mando,
        la_persona: bool,
        datos: &[Dato],
        al_saberlo: impl FnOnce(Hecho) + 'static,
    ) {
        if !(router::solo_mueve(m) || la_persona && router::guarda(m)) {
            return al_saberlo(Hecho::Apagado);
        }
        if !self.es_del_router() || !self.vale(m.asa) {
            return al_saberlo(Hecho::YaNoEsta);
        }
        self.pedir_con(
            true,
            "return JSON.stringify(undaloadRouter.pulsar(n, JSON.parse(era), JSON.parse(datos)))",
            &[
                ("n", Valor::Numero(f64::from(m.asa.n))),
                (
                    "era",
                    Valor::Texto(&serde_json::to_string(m).unwrap_or_default()),
                ),
                (
                    "datos",
                    Valor::Texto(&serde_json::to_string(datos).unwrap_or_default()),
                ),
            ],
            // Si la página se va a otra al pulsar, ya no hay quien conteste: se ha pulsado.
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::Hecho)),
        );
    }

    /// Quita del router una regla que puso la app, con el botón de su fila. La fila se vuelve a mirar en la página justo
    /// antes: si ya no es esa, no se pulsa.
    pub fn quitar_en_router(
        &self,
        m: &Mando,
        cual: &Sobra,
        al_saberlo: impl FnOnce(Hecho) + 'static,
    ) {
        if !router::quita(m) {
            return al_saberlo(Hecho::Apagado);
        }
        if !self.es_del_router() || !self.vale(m.asa) {
            return al_saberlo(Hecho::YaNoEsta);
        }
        self.pedir_con(
            true,
            "return JSON.stringify(undaloadRouter.quitar(n, JSON.parse(era), JSON.parse(sobra)))",
            &[
                ("n", Valor::Numero(f64::from(m.asa.n))),
                (
                    "era",
                    Valor::Texto(&serde_json::to_string(m).unwrap_or_default()),
                ),
                (
                    "sobra",
                    Valor::Texto(&serde_json::to_string(cual).unwrap_or_default()),
                ),
            ],
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::Hecho)),
        );
    }

    /// Dice que sí en el cuadro con el que el router pregunta si se quita la regla.
    pub fn confirmar_en_router(&self, m: &Mando, al_saberlo: impl FnOnce(Hecho) + 'static) {
        if !router::confirma(m) {
            return al_saberlo(Hecho::Apagado);
        }
        if !self.es_del_router() || !self.vale(m.asa) {
            return al_saberlo(Hecho::YaNoEsta);
        }
        self.pedir_con(
            true,
            "return JSON.stringify(undaloadRouter.pulsar(n, JSON.parse(era), []))",
            &[
                ("n", Valor::Numero(f64::from(m.asa.n))),
                (
                    "era",
                    Valor::Texto(&serde_json::to_string(m).unwrap_or_default()),
                ),
            ],
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::Hecho)),
        );
    }

    /// Escribe una regla entera, o nada si algo de ella ha cambiado.
    pub fn rellenar_en_router(&self, datos: &[Dato], al_saberlo: impl FnOnce(Hecho) + 'static) {
        if !self.es_del_router() || datos.iter().any(|d| !self.vale(d.mando.asa)) {
            return al_saberlo(Hecho::YaNoEsta);
        }
        self.pedir_con(
            false,
            "return JSON.stringify(undaloadRouter.rellenar(JSON.parse(datos)))",
            &[(
                "datos",
                Valor::Texto(&serde_json::to_string(datos).unwrap_or_default()),
            )],
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::YaNoEsta)),
        );
    }

    /// Entra en el router con lo que ha guardado la persona. Solo en su sesión, de la que no se sale: ver
    /// `sesion::Router`.
    pub fn entrar_en_router(&self, con: &Credencial, al_saberlo: impl FnOnce(Hecho) + 'static) {
        if !self.es_del_router() {
            return al_saberlo(Hecho::YaNoEsta);
        }
        self.pedir_con(
            true,
            "return JSON.stringify(undaloadRouter.entrar(usuario, clave))",
            &[
                ("usuario", Valor::Texto(&con.usuario)),
                ("clave", Valor::Texto(&con.clave)),
            ],
            move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::Hecho)),
        );
    }

    /// Mientras la app se mueve sola por el router, avisa si la toca la persona.
    pub fn atender_en_router(&self, si: bool) {
        let codigo = if si {
            "undaloadRouter.atender(true); return 'true'"
        } else {
            "undaloadRouter.atender(false); return 'true'"
        };
        self.pedir_con(false, codigo, &[], |_: Option<bool>| {});
    }

    fn es_del_router(&self) -> bool {
        self.puesta().is_some_and(|p| p.sesion == Sesion::Router)
    }

    /// Desde ahora, lo que pida la página no es de la persona. Devuelve lo que hay que llamar cuando conteste.
    fn sin_la_persona(&self) -> impl FnOnce() + 'static {
        let puesta = self.puesta();
        let durante = |cuanto: Duration| Some(Instant::now() + cuanto);
        if let Some(p) = &puesta {
            p.sin_persona.set(durante(CONTESTAR));
        }
        move || {
            if let Some(p) = puesta {
                p.sin_persona.set(durante(COLETAZO));
            }
        }
    }

    fn hacer(
        &self,
        codigo: &str,
        e: &Elemento,
        que: &str,
        con_gesto: bool,
        al_saberlo: impl FnOnce(Hecho) + 'static,
    ) {
        if e.de_la_persona().is_some() {
            return al_saberlo(Hecho::Apagado);
        }
        self.hacer_en(codigo, e, que, con_gesto, al_saberlo);
    }

    fn hacer_en(
        &self,
        codigo: &str,
        e: &Elemento,
        que: &str,
        con_gesto: bool,
        al_saberlo: impl FnOnce(Hecho) + 'static,
    ) {
        if !self.vale(e.asa) {
            return al_saberlo(Hecho::YaNoEsta);
        }
        let marco = self.marco_de(e.asa);
        if marco.is_none() != e.marco.is_empty() {
            return al_saberlo(Hecho::YaNoEsta);
        }
        let era = serde_json::to_string(&e.crudo).unwrap_or_default();
        let (vista, n) = (self.vista, f64::from(e.asa.n));
        let (codigo, que) = (codigo.to_owned(), que.to_owned());
        let al_saberlo = Cell::new(Some(al_saberlo));
        let hacer = move |en: Option<Id>| {
            let Some(al_saberlo) = al_saberlo.take() else {
                return;
            };
            let Some(en) = en else {
                return al_saberlo(Hecho::YaNoEsta);
            };
            pedir_en(
                vista,
                en,
                con_gesto,
                &codigo,
                &[
                    ("n", Valor::Numero(n)),
                    ("era", Valor::Texto(&era)),
                    ("texto", Valor::Texto(&que)),
                ],
                // Si la página se va a otra al pulsar, ya no hay quien conteste: se ha pulsado.
                move |fin: Option<Hecho>| al_saberlo(fin.unwrap_or(Hecho::YaNoEsta)),
            );
        };
        let Some(marco) = marco else {
            return hacer(Some(ptr::null_mut()));
        };
        // Desde dentro no se sabe si lo han tapado o escondido desde fuera: se mira otra vez, justo antes.
        let suyo = marco.clone();
        let puesta = self.puesta();
        donde_estan(vista, &[marco], move |sitios| {
            let se_ve = sitios.first().copied().flatten().is_some();
            let sigue = puesta.is_some_and(|p| {
                let en_marco = p.en_marco.borrow();
                en_marco.values().any(|m| Rc::ptr_eq(m, &suyo))
            });
            hacer((se_ve && sigue).then_some(suyo.info));
        });
    }

    fn marco_de(&self, asa: Asa) -> Option<Rc<Marco>> {
        self.puesta()?.en_marco.borrow().get(&asa.n).cloned()
    }

    fn vale(&self, asa: Asa) -> bool {
        !self.es_de_una_fuente() && self.puesta().is_some_and(|p| p.vuelta.get() == asa.vuelta)
    }

    /// La persona está poniendo ahí su cuenta: el asistente ni mira, ni lee, ni toca, se lo pida quien se lo pida.
    fn es_de_una_fuente(&self) -> bool {
        matches!(self.sesion(), Some(Sesion::Fuente(_)))
    }

    /// Las galletas que hay para ese origen en la sesión de una fuente. De otra página, ninguna.
    pub fn galletas(&self, origen: &str, al_tenerlas: impl Fn(Vec<Galleta>) + 'static) {
        if !self.es_de_una_fuente() {
            return al_tenerlas(Vec::new());
        }
        let origen = origen.to_owned();
        // SAFETY: hilo principal, y la vista vive mientras viva esta página.
        unsafe {
            undaload_cuenta::galletas_de(self.vista, move |todas| {
                al_tenerlas(undaload_cuenta::las_de(&origen, todas));
            });
        }
    }

    fn pedir<T: DeserializeOwned + 'static>(
        &self,
        codigo: &str,
        con: &[(&str, Valor)],
        al_saberlo: impl FnOnce(Option<T>) + 'static,
    ) {
        self.pedir_con(true, codigo, con, al_saberlo);
    }

    /// Como [`pedir_en`], en la propia página.
    fn pedir_con<T: DeserializeOwned + 'static>(
        &self,
        con_gesto: bool,
        codigo: &str,
        con: &[(&str, Valor)],
        al_saberlo: impl FnOnce(Option<T>) + 'static,
    ) {
        pedir_en(
            self.vista,
            ptr::null_mut(),
            con_gesto,
            codigo,
            con,
            al_saberlo,
        );
    }
}

/// Dónde corre un guion.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mundo {
    /// El nuestro: ve la página y ella no lo ve.
    Aparte,
    DeLaPagina,
}

/// Corre un guion en el mundo aparte.
fn pedir_en<T: DeserializeOwned + 'static>(
    vista: Id,
    marco: Id,
    con_gesto: bool,
    codigo: &str,
    con: &[(&str, Valor)],
    al_saberlo: impl FnOnce(Option<T>) + 'static,
) {
    correr(
        vista,
        marco,
        Mundo::Aparte,
        con_gesto,
        codigo,
        con,
        al_saberlo,
    );
}

/// Con `marco` nulo es el de la página. Los argumentos van sueltos: nunca pegados al código. La llamada pública de
/// WebKit va siempre como si la persona acabara de tocar la página; la otra no es pública, y se comprueba que esté.
fn correr<T: DeserializeOwned + 'static>(
    vista: Id,
    marco: Id,
    donde: Mundo,
    con_gesto: bool,
    codigo: &str,
    con: &[(&str, Valor)],
    al_saberlo: impl FnOnce(Option<T>) + 'static,
) {
    let al_saberlo = Cell::new(Some(al_saberlo));
    // SAFETY: hilo principal; WebKit copia el bloque y le pasa un objeto vivo o nulo, que solo se lee si
    // es una cadena.
    unsafe {
        let argumentos: Id = msg_send![class!(NSMutableDictionary), dictionary];
        for (nombre, valor) in con {
            let valor: Id = match valor {
                Valor::Texto(t) => texto(t),
                Valor::Numero(n) => msg_send![class!(NSNumber), numberWithDouble: *n],
            };
            let _: () = msg_send![argumentos, setObject: valor, forKey: texto(nombre)];
        }
        let mundo: Id = match donde {
            Mundo::Aparte => msg_send![class!(WKContentWorld), worldWithName: texto(MUNDO)],
            Mundo::DeLaPagina => msg_send![class!(WKContentWorld), pageWorld],
        };
        let hecho = RcBlock::new(move |fin: Id, _: Id| {
            let Some(al_saberlo) = al_saberlo.take() else {
                return;
            };
            let es_texto = !fin.is_null() && {
                let si: BOOL = msg_send![fin, isKindOfClass: class!(NSString)];
                si != NO
            };
            let dicho = if es_texto { leer(fin) } else { String::new() };
            al_saberlo(serde_json::from_str(&dicho).ok());
        });
        let sin_gesto = sel!(_callAsyncJavaScript:arguments:inFrame:inContentWorld:withUserGesture:completionHandler:);
        let sabe: BOOL = msg_send![vista, respondsToSelector: sin_gesto];
        if !con_gesto && sabe != NO {
            let _: () = msg_send![
                vista,
                _callAsyncJavaScript: texto(codigo),
                arguments: argumentos,
                inFrame: marco,
                inContentWorld: mundo,
                withUserGesture: NO,
                completionHandler: &*hecho
            ];
            return;
        }
        let _: () = msg_send![
            vista,
            callAsyncJavaScript: texto(codigo),
            arguments: argumentos,
            inFrame: marco,
            inContentWorld: mundo,
            completionHandler: &*hecho
        ];
    }
}

/// Dónde se ve cada marco en la página, por la seña que él le ha dado. Nada del que no se ve.
fn donde_estan(
    vista: Id,
    marcos: &[Rc<Marco>],
    al_saberlo: impl FnOnce(Vec<Option<[f64; 4]>>) + 'static,
) {
    let senas: Vec<&str> = marcos.iter().map(|m| m.sena.as_str()).collect();
    let senas = serde_json::to_string(&senas).unwrap_or_default();
    pedir_en(
        vista,
        ptr::null_mut(),
        false,
        "return JSON.stringify(await undaload.marcos(JSON.parse(senas)))",
        &[("senas", Valor::Texto(&senas))],
        move |sitios: Option<Vec<Option<[f64; 4]>>>| al_saberlo(sitios.unwrap_or_default()),
    );
}

/// Lo que contesta un marco, y cuál es.
type DeUnMarco = (Rc<Marco>, Mirado);

/// Añade a lo mirado lo que hay en los marcos de otros sitios que se ven, diciendo de quién es cada cosa.
fn mirar_los_marcos(
    vista: Id,
    puesta: &Rc<Puesta>,
    mirada: Mirada,
    al_saberlo: impl FnOnce(Option<Mirada>) + 'static,
) {
    let marcos = puesta.marcos.borrow().clone();
    if marcos.is_empty() {
        return al_saberlo(Some(mirada));
    }
    let vuelta = puesta.vuelta.get();
    let faltan = Rc::new(Cell::new(marcos.len()));
    let llegan: Rc<RefCell<Vec<DeUnMarco>>> = Rc::default();
    let puesta = puesta.clone();
    let al_acabar = Rc::new(Cell::new(Some(move |todos: Vec<DeUnMarco>| {
        juntar(vista, &puesta, mirada, todos, al_saberlo)
    })));
    let codigo = format!(
        "{GUION}\nundaload.atender(true); undaload.presentarse(sena); \
         return JSON.stringify(undaload.elementos(vuelta))"
    );
    for marco in marcos {
        let (faltan, llegan, al_acabar) = (faltan.clone(), llegan.clone(), al_acabar.clone());
        let (en, sena) = (marco.info, marco.sena.clone());
        let con = [
            ("vuelta", Valor::Numero(vuelta as f64)),
            ("sena", Valor::Texto(&sena)),
        ];
        pedir_en(vista, en, false, &codigo, &con, move |m: Option<Mirado>| {
            // El que ya no está no contesta nada.
            llegan.borrow_mut().extend(m.map(|m| (marco, m)));
            faltan.set(faltan.get() - 1);
            if faltan.get() == 0
                && let Some(al_acabar) = al_acabar.take()
            {
                al_acabar(llegan.take());
            }
        });
    }
}

fn juntar(
    vista: Id,
    puesta: &Rc<Puesta>,
    mut mirada: Mirada,
    todos: Vec<DeUnMarco>,
    al_saberlo: impl FnOnce(Option<Mirada>) + 'static,
) {
    let de_quien = |marco: &Marco, m: &Mirado| match &m.aislado {
        None => crate::direccion::de_origen(&m.origen),
        // Lo que la web aísla puede haberlo escrito cualquiera: es un trozo aparte, y cada uno el suyo.
        Some(de) => {
            if marco.aislado.get() == 0 {
                marco.aislado.set(otro_aislado());
            }
            let de = if de.is_empty() { &mirada.sitio } else { de };
            Some(aislar(marco.aislado.get(), de))
        }
    };
    let suyos: Vec<(Rc<Marco>, String, Vec<Elemento>)> = todos
        .into_iter()
        .filter_map(|(marco, m)| de_quien(&marco, &m).map(|sitio| (marco, sitio, m.mandos)))
        .collect();
    let marcos: Vec<_> = suyos.iter().map(|(marco, ..)| marco.clone()).collect();
    let puesta = puesta.clone();
    donde_estan(vista, &marcos, move |sitios| {
        for ((marco, sitio, mandos), se_ve) in suyos.into_iter().zip(sitios) {
            // Del que no se ve no se cuenta nada: la persona no lo tiene delante.
            if se_ve.is_none() {
                continue;
            }
            let mut en_marco = puesta.en_marco.borrow_mut();
            for mut e in mandos {
                en_marco.insert(e.asa.n, marco.clone());
                e.marco.clone_from(&sitio);
                mirada.mandos.push(e);
            }
        }
        al_saberlo(Some(mirada));
    });
}

#[cfg(test)]
mod pruebas {
    use super::{Almacen, Sesion};
    use crate::dicho::{Fuente, PlataformaWeb};

    #[test]
    fn por_tor_no_se_usa_ninguna_sesion_guardada_y_cada_privada_sigue_a_lo_suyo() {
        let civitai = Sesion::Plataforma(PlataformaWeb::Civitai);
        let fuente = Sesion::Fuente(Fuente([1; 16]));
        for sesion in [Sesion::Guardada, Sesion::Anonima, civitai, fuente] {
            assert_eq!(Almacen::para(sesion, true, false), Almacen::Tor);
            assert_eq!(Almacen::para(sesion, true, true), Almacen::SinTor);
            assert_eq!(Almacen::para(sesion, false, false), Almacen::De(sesion));
        }
        for sesion in [Sesion::Privada(1), Sesion::Privada(2)] {
            assert_eq!(Almacen::para(sesion, true, false), Almacen::De(sesion));
            assert_eq!(Almacen::para(sesion, true, true), Almacen::SinTor);
        }
    }
}

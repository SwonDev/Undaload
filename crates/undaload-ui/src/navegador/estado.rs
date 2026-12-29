//! El navegador por dentro: ventanas, pestañas y lo que pasa en ellas. Vive en su propio proceso; con la app
//! habla por la entrada y la salida.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rune::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use rune::{NativeView, TextEdit, Tx, Waker, WindowHandle};
use undaload_cuenta::Galleta;
use undaload_navega::dicho::{
    self, Aspecto, Aviso as AvisoALaApp, Contestado, Corte, EnFuente, EnPestana, Entra, Fuente,
    Orden, Pedido, PlataformaWeb, Por, Tor,
};
use undaload_navega::direccion::{self, Entrada};
use undaload_navega::motor::{
    self, Cual, Dicho, Estado, Fallo, Motor, Pagina, Pregunta, Sesion, Suceso,
};
use undaload_navega::pagina::{Cosas, Hecho, Mirada, Probado, Servido, Texto};
use undaload_navega::puerta::Puerta;
use undaload_sources::veto;

use super::libro::{self, Hacia, Libro, Propuesta, vetada};
use super::otra_salida::{PorMiConexion, Rechazo};
use super::portadas::Portadas;
use super::router::Guia;
use crate::apariencia::{Apariencia, Cual as CualTema, Densidad, Efectos, Letra};
use crate::reloj::Reloj;
use crate::temas::Identidad;
use crate::temas::suyo::TemaSuyo;
use crate::theme::Tema;
use crate::vista::{Mar, Oceano};
use crate::vueltas::Vueltas;

/// La ventana con la que se abre.
pub const PRIMERA: &str = "main";
/// Pestañas de una ventana. Con más, el Mac se queda sin memoria antes de que se lean los títulos.
const TOPE: usize = 60;
/// Lo que dura un aviso, en segundos.
const DURA: f64 = 5.0;
/// Se escribe lo que se recuerda cuando lleva este rato sin cambiar.
const REPOSO: f64 = 1.5;
/// Cada cuánto se vuelve a mirar qué se puede bajar mientras se está en una página: muchas lo ponen después.
const MIRAR: f64 = 4.0;

/// Una página que se ve, o que se verá.
pub struct Pestana {
    pub id: u64,
    pub(super) pagina: Option<Pagina>,
    /// Dónde va dentro de la ventana.
    pub hueco: NativeView,
    pub estado: Estado,
    pub cosas: Cosas,
    /// Tiene un texto que leer.
    pub se_lee: bool,
    /// Se está leyendo sin lo demás.
    pub leyendo: bool,
    pub fallo: Option<Fallo>,
    /// Lo que se sabe de si la corta el operador, cuando no se ha abierto.
    pub corte: Option<Corte>,
    /// Se le ha preguntado a la app, y aún no lo sabe.
    mirando_corte: bool,
    /// Se ha abierto para entrar en una cuenta: por Tor no se manda.
    para_entrar: bool,
    pub caida: bool,
    pub pregunta: Option<Pregunta>,
    /// El sitio de quien lo pregunta, que puede no ser el de la página. Vacío si no es de ninguno.
    pub quien_pregunta: String,
    /// Desde cuándo está a la vista lo que espera un sí. Ver [`Nav::pulsar_si`].
    pub(super) asoma: Instant,
    pub respuesta: TextEdit,
    /// La lleva el asistente.
    pub asistida: bool,
    /// La ha abierto una que lleva él: lo que baje de ahí es de su encargo.
    pub de_la_asistida: bool,
    /// Lo que señala el asistente, en puntos de la página.
    pub senalado: Option<[f64; 4]>,
    /// Lo que se abrirá cuando el motor esté listo.
    pub(super) por_ir: Option<String>,
    /// Adónde vuelve la web en la que se entra en ella, hasta que hay página a la que decírselo.
    pub(super) vuelve: Option<String>,
    /// Ha acabado de llegar lo último que se abrió.
    lista: bool,
    /// No ha vuelto adonde pedía el asistente: habría mandado otra vez un formulario.
    reenviaba: bool,
    /// Con qué sesión va. De lo que no va con la suya no se apunta nada.
    pub(super) entra: Entra,
    /// La clave del router mientras se escribe, si la pide en un cuadro. Se borra al contestar.
    pub clave: TextEdit,
    /// Lo último que se quiso abrir: con un fallo, la página no lo sabe.
    pub quiso: String,
    /// No deja entrar a quien va por Tor.
    pub rechaza: Option<Rechazo>,
    pub(super) suya: PorMiConexion,
    mirada: f64,
}

impl std::fmt::Debug for Pestana {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pestana")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Algo que solo puede pasar la persona, y a lo que espera el asistente.
#[derive(Clone, Debug, PartialEq)]
pub struct Turno {
    pub numero: u64,
    /// En qué pestaña.
    pub id: u64,
    pub para: Puerta,
    /// La web en la que ha empezado, y a la que hay que volver.
    pub sitio: String,
    /// Cuántas veces seguidas se ha mirado y ya no había nada.
    iguales: u8,
    mirada: f64,
}

impl Turno {
    pub(super) fn de_muestra(id: u64, para: Puerta, sitio: &str) -> Self {
        Self {
            numero: 0,
            id,
            para,
            sitio: sitio.to_owned(),
            iguales: 0,
            mirada: f64::MIN,
        }
    }
}

/// Cada cuánto se mira si la puerta sigue ahí, y cuántas veces seguidas tiene que no estar.
const MIRAR_LA_PUERTA: f64 = 1.0;
const IGUALES: u8 = 2;

/// Lo que se puede asegurar de cómo llega una página.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cifrado {
    Si,
    No,
    /// Su certificado no vale: no se sabe con quién se habla.
    SinComprobar,
    /// No ha llegado nada.
    NoSeSabe,
}

impl Pestana {
    /// La página que hay en ella. Sin ninguna, la que no es de nadie.
    fn cual(&self) -> Cual {
        self.pagina.as_ref().map_or(Cual(0), Pagina::cual)
    }

    /// Lo que baje de aquí es de lo que se le ha encargado al asistente.
    fn es_del_asistente(&self) -> bool {
        self.asistida || self.de_la_asistida
    }

    pub(super) fn nueva(id: u64) -> Self {
        Self {
            id,
            pagina: None,
            hueco: NativeView::new(),
            estado: Estado::default(),
            cosas: Cosas::default(),
            se_lee: false,
            leyendo: false,
            fallo: None,
            corte: None,
            mirando_corte: false,
            para_entrar: false,
            caida: false,
            pregunta: None,
            quien_pregunta: String::new(),
            asoma: Instant::now(),
            respuesta: TextEdit::default(),
            clave: TextEdit::new("").secure(),
            asistida: false,
            de_la_asistida: false,
            senalado: None,
            por_ir: None,
            vuelve: None,
            lista: false,
            reenviaba: false,
            entra: Entra::Suya,
            quiso: String::new(),
            rechaza: None,
            suya: PorMiConexion::No,
            mirada: 0.0,
        }
    }

    fn con(id: u64, url: Option<String>, entra: Entra) -> Self {
        Self {
            quiso: url.clone().unwrap_or_default(),
            por_ir: url,
            entra,
            ..Self::nueva(id)
        }
    }

    /// Se puede apuntar en el historial y en lo que estaba abierto.
    fn se_apunta(&self) -> bool {
        self.entra == Entra::Suya
    }

    /// Va por Tor porque la corta el operador.
    pub fn por_tor(&self) -> bool {
        self.entra == Entra::PorTor
    }

    /// La página de otra dirección escrita a mano: lo que se supiera de la de antes ya no cuenta, y si iba por Tor por estar
    /// cortada y la nueva es de otra web, vuelve a ir como las demás.
    fn cambia_de_web(&mut self, destino: &str) {
        (self.corte, self.mirando_corte, self.para_entrar) = (None, false, false);
        if self.por_tor() && !direccion::misma_web(self.url(), destino) {
            self.entra = Entra::Suya;
            self.pagina = None;
        }
    }

    /// Lo que espera un sí acaba de quedar a la vista.
    fn asomar(&mut self) {
        self.asoma = Instant::now();
    }

    /// Dónde está, o adónde iba.
    pub fn url(&self) -> &str {
        if self.fallo.is_some() || self.estado.url.is_empty() {
            &self.quiso
        } else {
            &self.estado.url
        }
    }

    /// La dirección sola no basta: puede empezar por `https` y que la página no se haya abierto así.
    pub fn cifrado(&self) -> Cifrado {
        let sin_cifrar = self.url().starts_with("http://") && !self.url().contains(".onion");
        match self.fallo {
            Some(Fallo::Certificado) => Cifrado::SinComprobar,
            Some(Fallo::SinCifrar) => Cifrado::No,
            _ if sin_cifrar => Cifrado::No,
            Some(Fallo::NoContesta | Fallo::SinRed) => Cifrado::NoSeSabe,
            None => Cifrado::Si,
        }
    }

    /// No tiene ninguna página: enseña la de inicio.
    pub fn en_blanco(&self) -> bool {
        matches!(self.url(), "" | "about:blank")
    }

    /// Lo que se lee en la pestaña.
    pub fn titulo(&self) -> String {
        if self.en_blanco() {
            return t!("Nueva pestaña").to_owned();
        }
        let titulo = self.estado.titulo.trim();
        if titulo.is_empty() || self.fallo.is_some() {
            direccion::sitio(self.url()).unwrap_or_else(|| t!("Página").to_owned())
        } else {
            titulo.to_owned()
        }
    }

    /// Cuántas cosas se pueden bajar. Con un vídeo en marcha, la propia página cuenta: es como mejor sale.
    pub fn cuantas(&self) -> usize {
        if self.fallo.is_some() || self.caida {
            return 0;
        }
        self.cosas.cosas.len() + usize::from(self.cosas.video)
    }
}

/// Lo que se abre a un lado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Bajar,
    Sitio,
    Historial,
    Marcadores,
    Pestanas,
    Ajustes,
}

/// Buscar en la página.
#[derive(Default)]
pub struct Busca {
    pub texto: TextEdit,
    /// Si está; nada mientras no se sabe.
    pub esta: Option<bool>,
}

/// Cómo salió lo que se dice en la propia ventana. No hace falta decir de qué: está debajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tono {
    Bien,
    Mal,
}

/// Algo que se dice un momento.
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    pub tono: Tono,
    pub texto: String,
    hasta: Option<f64>,
}

/// Una ventana.
pub struct Ventana {
    pub clave: String,
    /// Es privada, y de qué sesión.
    pub privada: Option<u32>,
    /// Es la del router, y por dónde va.
    pub guia: Option<Guia>,
    pub pestanas: Vec<Pestana>,
    pub elegida: usize,
    pub barra: TextEdit,
    /// Se está escribiendo en la barra.
    pub escribiendo: bool,
    /// Cuál de las propuestas está elegida con las flechas.
    pub propuesta: Option<usize>,
    pub panel: Option<Panel>,
    pub filtro: TextEdit,
    pub busca: Option<Busca>,
    pub aviso: Option<Aviso>,
    /// Las que se han cerrado, la última al final.
    pub(super) cerradas: Vec<(String, Entra)>,
    asa: Option<WindowHandle>,
    por_abrir: bool,
    /// Hay que llevar el teclado a la barra o a la página.
    foco: Option<Foco>,
    /// La pestaña que ya se ha llevado a la vista: con muchas, la elegida puede quedar fuera de la tira.
    mostrada: Option<u64>,
    vueltas: Vueltas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foco {
    Barra,
    Buscar,
    Pagina,
}

impl Ventana {
    pub(super) fn nueva(clave: &str, privada: Option<u32>) -> Self {
        Self {
            clave: clave.to_owned(),
            privada,
            guia: None,
            pestanas: Vec::new(),
            elegida: 0,
            barra: TextEdit::default(),
            escribiendo: false,
            propuesta: None,
            panel: None,
            filtro: TextEdit::default(),
            busca: None,
            aviso: None,
            cerradas: Vec::new(),
            asa: None,
            por_abrir: false,
            foco: None,
            mostrada: None,
            vueltas: Vueltas::default(),
        }
    }

    /// Lo que se fuera a llevar el teclado ya no hace falta.
    pub(super) fn sin_foco(&mut self) {
        self.foco = None;
        self.escribiendo = false;
    }

    pub fn actual(&self) -> Option<&Pestana> {
        self.pestanas.get(self.elegida)
    }

    pub fn actual_mut(&mut self) -> Option<&mut Pestana> {
        self.pestanas.get_mut(self.elegida)
    }

    pub fn avisar(&mut self, tono: Tono, texto: impl Into<String>) {
        self.aviso = Some(Aviso {
            tono,
            texto: texto.into(),
            hasta: None,
        });
    }

    /// Lo que enseña la barra cuando no se escribe en ella: el sitio, que es lo que hay que mirar.
    pub fn poner_barra(&mut self) {
        if self.escribiendo {
            return;
        }
        let dice = self
            .actual()
            .filter(|p| !p.en_blanco())
            .map(|p| direccion::sitio(p.url()).unwrap_or_else(|| p.url().to_owned()))
            .unwrap_or_default();
        if self.barra.text != dice {
            // En su sitio: uno nuevo perdería el teclado que tenga el campo.
            self.barra.replace_text(dice);
        }
    }

    /// Abre un panel, o lo cierra si ya era ese.
    pub fn alternar(&mut self, cual: Panel) {
        self.panel = (self.panel != Some(cual)).then_some(cual);
        self.filtro = TextEdit::default();
    }
}

/// El filtro de anuncios.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Filtro {
    /// Se está trayendo o compilando. Los rastreadores más corrientes ya se cortan.
    #[default]
    Preparando,
    Puesto,
    /// No se ha podido, y por qué.
    Falta(String),
}

/// Quien escribe a la app.
pub type Salida = Arc<Mutex<Box<dyn Write + Send>>>;

/// Con qué se arranca de verdad. En las escenas no hay nada de esto.
pub struct Arranque {
    pub empezar: dicho::Empezar,
    pub ordenes: Receiver<Orden>,
    pub salida: Salida,
}

/// Todo lo del navegador.
pub struct Nav {
    pub(super) motor: Option<Motor>,
    /// Los archivos que ha pedido el asistente y aún no han acabado: de qué página salen y cómo se llaman.
    del_asistente: Vec<(Cual, String)>,
    /// No se puede abrir ninguna página, y por qué.
    pub impedido: Option<String>,
    pub por: Por,
    pub tema: Tema,
    pub aspecto: Apariencia,
    pub libro: Libro,
    pub filtro: Filtro,
    pub ventanas: Vec<Ventana>,
    /// Para lo que se pida desde una ventana que ya no está.
    pub suelta: TextEdit,
    pub agua: Oceano,
    /// Las de lo marcado, en la página de inicio.
    pub portadas: Portadas,
    /// La página de las escenas, ya pintada.
    pub muestra: Option<rune::Pixels>,
    arranque: Option<Arranque>,
    ordenes: Option<Receiver<Orden>>,
    salida: Option<Salida>,
    carpeta: Option<PathBuf>,
    despertador: Option<Waker>,
    siguiente: u64,
    pub(super) privadas: u32,
    /// Solo entra en el router, sin enseñarse.
    pub callado: bool,
    /// Donde se apunta cómo se llama este Mac en la lista de cada router.
    pub(super) del_router: Option<PathBuf>,
    /// Cómo va Tor, si se va por él. La app lo dice nada más abrirlo.
    pub tor: Option<Tor>,
    /// Desde cuándo hay una página esperando a que entre.
    espera_desde: Option<f64>,
    /// Lleva demasiado.
    pub tor_tarda: bool,
    guardado: Libro,
    cambiado: Option<f64>,
    /// Lo que se está escribiendo fuera del hilo de la ventana.
    escritura: Option<JoinHandle<Result<(), String>>>,
    /// En qué fuentes se está entrando, y en qué pestaña.
    pub(super) entradas: Vec<(u64, EnFuente)>,
    /// Lo que tiene que pasar la persona para que el asistente siga.
    pub(super) turnos: Vec<Turno>,
    /// Donde se deja lo que hay que darle a la app.
    espera: Option<PathBuf>,
    /// El candado de lo de adultos está echado.
    tapado: bool,
    /// Lo que ha contestado una página, para aplicarlo en la siguiente vuelta.
    llegadas: Rc<RefCell<Vec<Llegada>>>,
    /// Lo que ha pedido abrir el asistente y aún no ha llegado: a qué contesta, y en qué pestaña.
    abriendo: Vec<(u64, u64)>,
    pub quieto: Cell<bool>,
    /// La ventana que la persona ha tenido delante la última.
    pub delante: RefCell<String>,
    /// Es la primera vez que se abre: se dice qué tiene de distinto, hasta que se cierre la línea.
    pub presenta: bool,
}

type Llegada = Box<dyn FnOnce(&mut Nav)>;

impl Default for Nav {
    fn default() -> Self {
        let mut primera = Ventana::nueva(PRIMERA, None);
        primera.pestanas.push(Pestana::nueva(1));
        Self {
            motor: None,
            del_asistente: Vec::new(),
            impedido: None,
            por: Por::Normal,
            tema: Tema::default(),
            aspecto: Apariencia::nueva(Identidad::default(), crate::transparencia::DE_SERIE),
            libro: Libro::default(),
            filtro: Filtro::default(),
            ventanas: vec![primera],
            suelta: TextEdit::default(),
            agua: Oceano::default(),
            portadas: Portadas::default(),
            muestra: None,
            arranque: None,
            ordenes: None,
            salida: None,
            carpeta: None,
            despertador: None,
            siguiente: 2,
            privadas: 0,
            callado: false,
            del_router: None,
            tor: None,
            espera_desde: None,
            tor_tarda: false,
            guardado: Libro::default(),
            cambiado: None,
            escritura: None,
            entradas: Vec::new(),
            turnos: Vec::new(),
            espera: None,
            tapado: false,
            llegadas: Rc::default(),
            abriendo: Vec::new(),
            quieto: Cell::new(false),
            delante: RefCell::new(PRIMERA.to_owned()),
            presenta: false,
        }
    }
}

fn aspecto_de(a: &Aspecto) -> (Tema, Apariencia) {
    let suyo = TemaSuyo::leer("suyo", &a.suyo).ok();
    let puesta = suyo.map_or_else(
        || CualTema::DeSerie(Identidad::de_id(&a.identidad).unwrap_or_default()),
        |t| CualTema::Suyo(Arc::new(t)),
    );
    let apariencia = Apariencia::nueva(puesta, a.transparencia).con(
        Densidad::de_id(&a.densidad).unwrap_or_default(),
        Letra::de_id(&a.letra).unwrap_or_default(),
        Efectos::de_id(&a.efectos).unwrap_or_default(),
    );
    (Tema::de_id(&a.tema).unwrap_or_default(), apariencia)
}

impl Nav {
    /// El de verdad, con lo que ha mandado la app.
    pub fn con(arranque: Arranque) -> Self {
        let e = &arranque.empezar;
        let (tema, aspecto) = aspecto_de(&e.aspecto);
        let libro = if e.camino.por == Por::Tor {
            // Con la búsqueda privada no se enseña por dónde se ha andado sin ella, ni se apunta nada.
            Libro {
                recordar: false,
                ..Libro::default()
            }
        } else {
            Libro::leer(&e.carpeta)
        };
        let mut n = Self {
            presenta: e.camino.por != Por::Tor && !libro.presentado,
            por: e.camino.por.clone(),
            tema,
            aspecto,
            guardado: libro.clone(),
            libro,
            carpeta: (e.camino.por != Por::Tor && !e.callado).then(|| e.carpeta.clone()),
            espera: Some(e.espera.clone()),
            callado: e.callado,
            // El que no se enseña ya tiene ahí la suya.
            del_router: Some(if e.callado {
                e.carpeta.clone()
            } else {
                e.carpeta.join("router")
            }),
            ..Self::default()
        };
        if let Some(url) = &e.abrir {
            n.ventanas[0].pestanas[0].por_ir = Some(url.clone());
            n.ventanas[0].pestanas[0].quiso.clone_from(url);
            n.ventanas[0].pestanas[0].entra = n.la_que_vale(url, e.entra);
            n.decir_que_va_sin_sesion(e.entra);
        } else {
            n.ventanas[0].foco = Some(Foco::Barra);
        }
        let suyo = super::libro::archivo(&e.carpeta);
        if let Some(roto) = undaload_engines::guardado::apartados(|r| r == suyo).pop() {
            n.decir_que_no_se_lee(&roto);
        }
        n.arranque = Some(arranque);
        n
    }

    /// Ya hay hilo principal y ventana: se pone en marcha el motor.
    pub fn poner_en_marcha(&mut self, despertador: Waker) {
        self.despertador = Some(despertador.clone());
        // Una captura es un solo fotograma: ahí no hay otro en el que llegar.
        if self.arranque.is_some() && !self.callado {
            self.portadas.encender(despertador.clone());
        }
        let Some(Arranque {
            empezar,
            ordenes,
            salida,
        }) = self.arranque.take()
        else {
            return;
        };
        self.ordenes = Some(ordenes);
        self.salida = Some(salida);
        let hecho = Motor::empezar(
            empezar.camino,
            &empezar.carpeta,
            &empezar.espera,
            Rc::new(move || despertador()),
        );
        match hecho {
            Ok(motor) => {
                motor.sin_cifrar_en(self.libro.sin_cifrar.iter().cloned());
                motor.sin_filtro_en(self.libro.sin_filtro.iter().cloned());
                self.motor = Some(motor);
                self.decir(&AvisoALaApp::Listo);
                for servidor in self.libro.sin_cifrar.clone() {
                    self.decir(&AvisoALaApp::PideSinCifrar(servidor));
                }
            }
            Err(motivo) => self.impedir(motivo),
        }
    }

    fn impedir(&mut self, motivo: String) {
        self.decir(&AvisoALaApp::Impedido(motivo.clone()));
        self.impedido = Some(motivo);
    }

    pub(super) fn decir(&self, que: &AvisoALaApp) {
        if let Some(salida) = &self.salida {
            let mut salida = salida.lock().unwrap_or_else(PoisonError::into_inner);
            // Si la app ya no está, la entrada se cierra y este proceso se va.
            let _ = dicho::decir(&mut *salida, que);
        }
    }

    /// Algo que macOS le ha dado al navegador y era para la app.
    pub fn del_mac(&self, enlaces: Vec<String>, archivos: Vec<PathBuf>) {
        self.ceder_a_la_app();
        self.decir(&AvisoALaApp::DelMac { enlaces, archivos });
    }

    /// La app se va a poner delante: lo que se baja se elige en ella.
    fn ceder_a_la_app(&self) {
        if self.salida.is_some() {
            // SAFETY: no tiene argumentos y no falla nunca.
            motor::ceder(unsafe { libc::getppid() });
        }
    }

    pub(super) fn numero(&mut self) -> u64 {
        self.siguiente += 1;
        self.siguiente
    }

    /// La ventana de quien pide algo.
    pub fn de(&self, clave: Option<&str>) -> Option<&Ventana> {
        let clave = clave.unwrap_or(PRIMERA);
        self.ventanas.iter().find(|v| v.clave == clave)
    }

    pub fn de_mut(&mut self, clave: Option<&str>) -> Option<&mut Ventana> {
        let clave = clave.unwrap_or(PRIMERA);
        self.ventanas.iter_mut().find(|v| v.clave == clave)
    }

    fn pestana_de(&mut self, cual: Cual) -> Option<(&mut Pestana, usize)> {
        self.ventanas.iter_mut().enumerate().find_map(|(i, v)| {
            v.pestanas
                .iter_mut()
                .find(|p| p.pagina.as_ref().is_some_and(|x| x.cual() == cual))
                .map(|p| (p, i))
        })
    }

    pub(super) fn con_id(&mut self, id: u64) -> Option<&mut Pestana> {
        self.ventanas
            .iter_mut()
            .flat_map(|v| &mut v.pestanas)
            .find(|p| p.id == id)
    }

    /// Algo que ha contestado una página se aplica en la siguiente vuelta, con el estado en la mano.
    pub(super) fn luego<T: 'static>(
        &self,
        hacer: impl FnOnce(&mut Self, T) + 'static,
    ) -> impl FnOnce(T) + 'static {
        let (llegadas, despertador) = (self.llegadas.clone(), self.despertador.clone());
        move |que| {
            llegadas
                .borrow_mut()
                .push(Box::new(move |n: &mut Self| hacer(n, que)));
            if let Some(despertar) = despertador {
                despertar();
            }
        }
    }

    // ---------------------------------------------------------------------------------- lo que pide la persona

    /// Lo escrito en la barra, o la propuesta elegida.
    pub fn ir_a_lo_escrito(&mut self, tx: &Tx) {
        let Some(v) = self.de(tx.window_key()) else {
            return;
        };
        let escrito = v.barra.text.clone();
        let elegida = v
            .propuesta
            .and_then(|i| self.proponer(&escrito).into_iter().nth(i));
        match elegida {
            Some(p) => self.ir(tx.window_key(), &p.url),
            None => self.ir(tx.window_key(), &escrito),
        }
    }

    /// Va a una dirección, o busca, en la pestaña que se ve.
    pub fn ir(&mut self, clave: Option<&str>, escrito: &str) {
        let destino = match direccion::entender(escrito) {
            Entrada::Nada => return,
            Entrada::Ir(url) => url,
            Entrada::Buscar(texto) => self.libro.buscador.buscar(&texto),
            Entrada::Bajar(enlace) => {
                self.dejar_de_escribir(clave);
                self.bajar(clave, vec![enlace]);
                return;
            }
            Entrada::No(motivo) => {
                if let Some(v) = self.de_mut(clave) {
                    v.avisar(Tono::Mal, motivo);
                }
                return;
            }
        };
        self.dejar_de_escribir(clave);
        if veto::enlace_vetado(&destino) {
            if let Some(v) = self.de_mut(clave) {
                v.avisar(Tono::Mal, veto::NO);
            }
            return;
        }
        // En la del router no se va a ningún otro sitio.
        if self.de(clave).is_some_and(|v| v.guia.is_some()) {
            return self.otra_ventana(false, Some(destino));
        }
        let Some(v) = self.de_mut(clave) else { return };
        if v.panel == Some(Panel::Pestanas) {
            v.panel = None;
        }
        v.foco = Some(Foco::Pagina);
        let Some(p) = v.actual_mut() else { return };
        // Por la conexión de la persona va esa web, y no la siguiente.
        if !direccion::misma_web(p.url(), &destino) {
            p.vuelve_a_tor();
        }
        p.cambia_de_web(&destino);
        p.quiso.clone_from(&destino);
        (p.fallo, p.rechaza) = (None, None);
        p.caida = false;
        p.por_ir = Some(destino);
        self.abrir_lo_pendiente();
        if let Some(v) = self.de_mut(clave) {
            v.poner_barra();
        }
    }

    pub fn dejar_de_escribir(&mut self, clave: Option<&str>) {
        if let Some(v) = self.de_mut(clave) {
            v.escribiendo = false;
            v.propuesta = None;
            v.poner_barra();
        }
    }

    /// Se ha entrado en la barra: ahí está la dirección entera, para copiarla o cambiarla.
    pub fn empezar_a_escribir(&mut self, clave: Option<&str>) {
        let Some(v) = self.de_mut(clave) else { return };
        if v.escribiendo {
            return;
        }
        v.escribiendo = true;
        let url = v
            .actual()
            .filter(|p| !p.en_blanco())
            .map(|p| p.url().to_owned())
            .unwrap_or_default();
        let hasta = url.len();
        v.barra.replace_text(url);
        v.barra.set_selection(0, hasta);
    }

    /// Una pestaña más.
    pub fn otra_pestana(&mut self, clave: Option<&str>, url: Option<String>) {
        self.otra_pestana_con(clave, url, Entra::Suya);
    }

    fn otra_pestana_con(&mut self, clave: Option<&str>, url: Option<String>, entra: Entra) {
        if self.de(clave).is_some_and(|v| v.guia.is_some()) {
            return self.otra_ventana_con(false, url, entra);
        }
        let id = self.numero();
        let Some(v) = self.de_mut(clave) else { return };
        if v.pestanas.len() >= TOPE {
            v.avisar(
                Tono::Mal,
                t!("Hay muchas pestañas abiertas: cierra alguna antes"),
            );
            return;
        }
        self.irse_de_la_asistida(clave, id);
        let Some(v) = self.de_mut(clave) else { return };
        v.escribiendo = false;
        v.foco = Some(if url.is_some() {
            Foco::Pagina
        } else {
            Foco::Barra
        });
        let p = Pestana::con(id, url, entra);
        let donde = (v.elegida + 1).min(v.pestanas.len());
        v.pestanas.insert(donde, p);
        v.elegida = donde;
        v.busca = None;
        v.panel = None;
        v.poner_barra();
        self.abrir_lo_pendiente();
    }

    pub fn elegir(&mut self, clave: Option<&str>, id: u64) {
        self.irse_de_la_asistida(clave, id);
        let Some(v) = self.de_mut(clave) else { return };
        let Some(i) = v.pestanas.iter().position(|p| p.id == id) else {
            return;
        };
        v.elegida = i;
        v.pestanas[i].asomar();
        v.escribiendo = false;
        v.busca = None;
        if matches!(v.panel, Some(Panel::Pestanas)) {
            v.panel = None;
        }
        v.foco = Some(Foco::Pagina);
        v.poner_barra();
        self.mirar_la_que_se_ve(clave);
    }

    /// La de al lado, dando la vuelta.
    pub fn correr(&mut self, clave: Option<&str>, cuanto: isize) {
        let Some(v) = self.de(clave) else { return };
        let todas = v.pestanas.len() as isize;
        if todas < 2 {
            return;
        }
        let nueva = (v.elegida as isize + cuanto).rem_euclid(todas) as usize;
        let id = v.pestanas[nueva].id;
        self.elegir(clave, id);
    }

    /// Cierra una pestaña. Con la última se cierra la ventana.
    pub fn cerrar(&mut self, clave: Option<&str>, id: u64, tx: &mut Tx) {
        let Some(v) = self.de_mut(clave) else { return };
        if v.pestanas.len() == 1 && v.pestanas[0].id == id {
            tx.close_window();
            return;
        }
        self.quitar_pestana(clave, id);
    }

    /// Cierra una que no es la única.
    pub(super) fn quitar_pestana(&mut self, clave: Option<&str>, id: u64) {
        let Some(v) = self.de_mut(clave) else { return };
        let Some(i) = v.pestanas.iter().position(|p| p.id == id) else {
            return;
        };
        let p = v.pestanas.remove(i);
        let (cual, preguntaba) = (p.cual(), p.pregunta.clone());
        // La de una fuente se abre desde ella, con su franja: suelta no se sabría para qué es.
        if !p.en_blanco() && v.guia.is_none() && !matches!(p.entra, Entra::Fuente(_)) {
            // Al volver a abrirla se prueba otra vez por la conexión normal.
            let entra = if p.por_tor() { Entra::Suya } else { p.entra };
            v.cerradas.push((p.url().to_owned(), entra));
        }
        if i < v.elegida || v.elegida >= v.pestanas.len() {
            v.elegida = v.elegida.saturating_sub(1);
        }
        if let Some(p) = v.actual_mut() {
            p.asomar();
        }
        v.busca = None;
        v.escribiendo = false;
        v.poner_barra();
        self.mirar_la_que_se_ve(clave);
        self.ya_no_pregunta(cual, preguntaba.as_ref());
    }

    /// La última que se cerró, o las de la vez anterior.
    pub fn volver_a_abrir(&mut self, clave: Option<&str>) {
        let Some(v) = self.de_mut(clave) else { return };
        if let Some((url, entra)) = v.cerradas.pop() {
            self.otra_pestana_con(clave, Some(url), entra);
        } else if v.privada.is_none() {
            self.abrir_las_de_antes(clave);
        }
    }

    /// Las que estaban abiertas la última vez.
    pub fn abrir_las_de_antes(&mut self, clave: Option<&str>) {
        let (ultimas, tapadas): (Vec<_>, Vec<_>) = std::mem::take(&mut self.libro.ultimas)
            .into_iter()
            .partition(|url| self.se_ensena(url, ""));
        self.libro.ultimas = tapadas;
        let vacia = self
            .de(clave)
            .and_then(|v| v.actual().filter(|p| p.en_blanco()).map(|p| p.id));
        for url in &ultimas {
            self.otra_pestana(clave, Some(url.clone()));
        }
        if let (false, Some(id), Some(v)) = (ultimas.is_empty(), vacia, self.de_mut(clave))
            && let Some(i) = v.pestanas.iter().position(|p| p.id == id)
            // En la ventana del router se abren en otra: la suya no se queda sin ninguna.
            && v.pestanas.len() > 1
        {
            v.pestanas.remove(i);
            v.elegida = v.elegida.saturating_sub(usize::from(i <= v.elegida));
        }
        if let Some(v) = self.de_mut(clave) {
            v.poner_barra();
        }
    }

    /// Otra ventana, corriente o privada.
    pub fn otra_ventana(&mut self, privada: bool, url: Option<String>) {
        self.otra_ventana_con(privada, url, Entra::Suya);
    }

    fn otra_ventana_con(&mut self, privada: bool, url: Option<String>, entra: Entra) {
        let numero = self.numero();
        let sesion = privada.then(|| {
            self.privadas += 1;
            self.privadas
        });
        let mut v = Ventana::nueva(&format!("ventana-{numero}"), sesion);
        if url.is_none() {
            v.foco = Some(Foco::Barra);
        }
        v.pestanas.push(Pestana::con(numero, url, entra));
        v.por_abrir = true;
        v.poner_barra();
        self.ventanas.push(v);
        self.abrir_lo_pendiente();
        self.despertar();
    }

    pub(super) fn despertar(&self) {
        if let Some(despertar) = &self.despertador {
            despertar();
        }
    }

    /// Se ha cerrado una ventana. Dice si era la última.
    pub fn al_cerrar(&mut self, clave: Option<&str>) -> bool {
        let clave = clave.unwrap_or(PRIMERA).to_owned();
        if let Some(i) = self.ventanas.iter().position(|v| v.clave == clave) {
            let v = self.ventanas.remove(i);
            for p in &v.pestanas {
                self.ya_no_pregunta(p.cual(), p.pregunta.as_ref());
            }
            if v.guia.is_some() {
                self.decir(&AvisoALaApp::RouterFuera);
            }
            if v.privada.is_none() && self.libro.recordar {
                let abiertas: Vec<String> = v
                    .pestanas
                    .iter()
                    .filter(|p| !p.en_blanco() && p.se_apunta())
                    .map(|p| p.url().to_owned())
                    .collect();
                if !abiertas.is_empty() {
                    self.libro.ultimas = abiertas;
                }
            }
        }
        self.contar_las_dejadas();
        let quedan: Vec<u64> = self
            .ventanas
            .iter()
            .flat_map(|v| &v.pestanas)
            .map(|p| p.id)
            .collect();
        let idas: Vec<u64> = self
            .turnos
            .iter()
            .map(|t| t.id)
            .filter(|id| !quedan.contains(id))
            .collect();
        for id in idas {
            self.acabar_turno(id, false);
        }
        self.ventanas.is_empty()
    }

    /// Se cierra el navegador entero: se queda apuntado lo que estaba abierto y se empieza a escribir.
    pub fn despedirse(&mut self) {
        while let Some(clave) = self.ventanas.last().map(|v| v.clave.clone()) {
            self.al_cerrar(Some(&clave));
        }
        self.guardar();
    }

    /// Hace algo con la página que se ve.
    pub fn con_la_pagina(&mut self, clave: Option<&str>, hacer: impl FnOnce(&Pagina)) {
        if let Some(pagina) = self
            .de(clave)
            .and_then(Ventana::actual)
            .and_then(|p| p.pagina.as_ref())
        {
            hacer(pagina);
        }
    }

    pub fn recargar(&mut self, clave: Option<&str>) {
        let Some(p) = self.de_mut(clave).and_then(Ventana::actual_mut) else {
            return;
        };
        p.caida = false;
        if p.pagina.as_ref().is_some_and(Pagina::es_de_antes) {
            // Con otra sesión, y sin mandar nada de lo que tuviera escrito.
            p.fallo = None;
            p.quiso.clone_from(&p.estado.url);
            p.por_ir = Some(p.estado.url.clone());
            self.abrir_lo_pendiente();
        } else if p.fallo.take().is_some() || p.estado.url.is_empty() {
            p.por_ir = (!p.quiso.is_empty()).then(|| p.quiso.clone());
            self.abrir_lo_pendiente();
        } else {
            self.con_la_pagina(clave, Pagina::recargar);
        }
    }

    pub fn ampliar(&mut self, clave: Option<&str>, hacia: Hacia) {
        let Some(url) = self
            .de(clave)
            .and_then(Ventana::actual)
            .filter(|p| !p.en_blanco())
            .map(|p| p.url().to_owned())
        else {
            return;
        };
        let cuanto = self.libro.ampliar(&url, hacia);
        // Todas las de esa web, no solo la que se ve.
        for p in self.ventanas.iter().flat_map(|v| &v.pestanas) {
            if direccion::sitio(p.url()) == direccion::sitio(&url)
                && let Some(pagina) = &p.pagina
            {
                pagina.ampliar(cuanto);
            }
        }
    }

    pub fn marcar(&mut self, clave: Option<&str>) {
        let Some((url, titulo)) = self
            .de(clave)
            .and_then(Ventana::actual)
            .filter(|p| !p.en_blanco() && p.fallo.is_none())
            .filter(|_| self.de(clave).is_some_and(|v| v.guia.is_none()))
            .map(|p| (p.url().to_owned(), p.titulo()))
        else {
            return;
        };
        let marcada = self.libro.alternar(&url, &titulo);
        if let Some(v) = self.de_mut(clave) {
            v.avisar(
                Tono::Bien,
                if marcada {
                    t!("Guardada en Marcadores")
                } else {
                    t!("Quitada de Marcadores")
                },
            );
        }
    }

    /// Manda algo a Undaload. El cuadro de añadir, el análisis y dónde queda son cosa suya.
    pub fn bajar(&mut self, clave: Option<&str>, enlaces: Vec<String>) {
        self.mandar_a_bajar(clave, enlaces, false);
    }

    fn mandar_a_bajar(&mut self, clave: Option<&str>, enlaces: Vec<String>, del_asistente: bool) {
        if enlaces.is_empty() {
            return;
        }
        self.ceder_a_la_app();
        self.decir(&if del_asistente {
            AvisoALaApp::BajarParaElAsistente(enlaces)
        } else {
            AvisoALaApp::Bajar(enlaces)
        });
        let dice = if self.por == Por::Tor && !self.relevado() {
            t!("Enviado a Undaload: ahí ves si va por Tor")
        } else {
            t!("Enviado a Undaload")
        };
        if let Some(v) = self.de_mut(clave) {
            v.avisar(Tono::Bien, dice);
        }
    }

    /// Todo lo de la página que se ve. El vídeo de la propia página va por su dirección.
    pub fn bajar_todo(&mut self, clave: Option<&str>) {
        let Some(p) = self.de(clave).and_then(Ventana::actual) else {
            return;
        };
        let mut enlaces: Vec<String> = Vec::new();
        if p.cosas.video {
            enlaces.push(p.url().to_owned());
        }
        enlaces.extend(p.cosas.cosas.iter().map(|c| c.url.clone()));
        self.bajar(clave, enlaces);
    }

    /// Quita o pone el filtro en la web que se ve, y la vuelve a cargar.
    pub fn alternar_filtro(&mut self, clave: Option<&str>) {
        let Some(sitio) = self
            .de(clave)
            .and_then(Ventana::actual)
            .and_then(|p| direccion::sitio(p.url()))
        else {
            return;
        };
        if !self.libro.sin_filtro.remove(&sitio) {
            self.libro.sin_filtro.insert(sitio);
        }
        if let Some(motor) = &self.motor {
            motor.sin_filtro_en(self.libro.sin_filtro.iter().cloned());
        }
        self.recargar(clave);
    }

    /// La persona quiere entrar aunque vaya sin cifrar. Lo tiene que permitir también el intermediario.
    pub fn sin_cifrar(&mut self, clave: Option<&str>) {
        let Some(servidor) = self
            .de(clave)
            .and_then(Ventana::actual)
            .and_then(|p| servidor(p.url()))
        else {
            return;
        };
        self.decir(&AvisoALaApp::PideSinCifrar(servidor));
    }

    /// Deja de permitirlo: a partir de ahora, cifrada o nada.
    pub fn otra_vez_cifrada(&mut self, clave: Option<&str>) {
        let Some(servidor) = self
            .de(clave)
            .and_then(Ventana::actual)
            .and_then(|p| servidor(p.url()))
        else {
            return;
        };
        if self.libro.sin_cifrar.remove(&servidor)
            && let Some(motor) = &self.motor
        {
            motor.sin_cifrar_en(self.libro.sin_cifrar.iter().cloned());
        }
    }

    pub fn leer(&mut self, clave: Option<&str>, estilo: &str) {
        let Some((id, leyendo)) = self
            .de(clave)
            .and_then(Ventana::actual)
            .map(|p| (p.id, p.leyendo))
        else {
            return;
        };
        if leyendo {
            self.con_la_pagina(clave, Pagina::dejar_de_leer);
            if let Some(p) = self.con_id(id) {
                p.leyendo = false;
            }
            return;
        }
        let hecho = self.luego(move |n: &mut Self, si: bool| {
            if let Some(p) = n.con_id(id) {
                p.leyendo = si;
            }
        });
        self.con_la_pagina(clave, |p| p.leer_aparte(estilo, hecho));
    }

    pub fn flotar(&mut self, clave: Option<&str>) {
        let suya = clave.map(str::to_owned);
        let hecho = self.luego(move |n: &mut Self, si: bool| {
            if let (false, Some(v)) = (si, n.de_mut(suya.as_deref())) {
                v.avisar(Tono::Mal, t!("Aquí no hay ningún vídeo en marcha"));
            }
        });
        self.con_la_pagina(clave, |p| p.flotar(hecho));
    }

    pub fn abrir_busca(&mut self, clave: Option<&str>) {
        if let Some(v) = self.de_mut(clave) {
            if v.busca.is_none() {
                v.busca = Some(Busca::default());
            }
            v.foco = Some(Foco::Buscar);
        }
    }

    pub fn cerrar_busca(&mut self, clave: Option<&str>) {
        if let Some(v) = self.de_mut(clave) {
            v.busca = None;
            v.foco = Some(Foco::Pagina);
        }
    }

    /// Busca lo escrito en la página, hacia delante o hacia atrás.
    pub fn buscar(&mut self, clave: Option<&str>, hacia_atras: bool) {
        let Some(texto) = self
            .de(clave)
            .and_then(|v| v.busca.as_ref())
            .map(|b| b.texto.text.clone())
        else {
            return;
        };
        if texto.is_empty() {
            if let Some(b) = self.de_mut(clave).and_then(|v| v.busca.as_mut()) {
                b.esta = None;
            }
            return;
        }
        let suya = clave.map(str::to_owned);
        let (llegadas, despertador) = (self.llegadas.clone(), self.despertador.clone());
        self.con_la_pagina(clave, |p| {
            p.buscar(&texto, hacia_atras, move |si| {
                let suya = suya.clone();
                llegadas.borrow_mut().push(Box::new(move |n: &mut Self| {
                    if let Some(b) = n.de_mut(suya.as_deref()).and_then(|v| v.busca.as_mut()) {
                        b.esta = Some(si);
                    }
                }));
                if let Some(despertar) = &despertador {
                    despertar();
                }
            });
        });
    }

    /// Atiende lo que ha pasado en las páginas. Dice si había algo.
    fn recoger_sucesos(&mut self) -> bool {
        let sucesos = self.motor.as_ref().map(Motor::sucesos).unwrap_or_default();
        let hay = !sucesos.is_empty();
        for (cual, que) in sucesos {
            self.suceso(cual, que);
        }
        hay
    }

    /// La persona pulsa un sí. Una web sabe cuándo se va a pulsar, porque lo pide ella: con un doble clic, el segundo
    /// caería en lo que acaba de aparecer debajo. Hasta que no lleva un momento a la vista, no cuenta.
    pub fn pulsar_si(&mut self, clave: Option<&str>, hacer: impl FnOnce(&mut Self, Option<&str>)) {
        const UN_MOMENTO: Duration = Duration::from_millis(500);
        // Lo que se ve puede no ser ya lo que se pregunta.
        self.recoger_sucesos();
        let ya = self
            .de(clave)
            .and_then(Ventana::actual)
            .is_some_and(|p| p.asoma.elapsed() >= UN_MOMENTO);
        if ya {
            hacer(self, clave);
        }
    }

    /// Contesta a lo que pregunta la web.
    pub fn contestar(&mut self, clave: Option<&str>, si: bool) {
        let Some(p) = self.de_mut(clave).and_then(Ventana::actual_mut) else {
            return;
        };
        let Some(pregunta) = p.pregunta.take() else {
            return;
        };
        let (cual, dice) = (p.cual(), pregunta.clone());
        let dicho = match (si, pregunta) {
            (false, _) => Dicho::No,
            (true, Pregunta::Escribe(..)) => Dicho::Escrito(p.respuesta.text.clone()),
            (true, Pregunta::Entrar { .. }) => {
                Dicho::Entrar(p.respuesta.text.clone(), p.clave.text.clone())
            }
            (true, _) => Dicho::Si,
        };
        p.respuesta = TextEdit::default();
        p.clave = TextEdit::new("").secure();
        if let Some(pagina) = &p.pagina {
            pagina.contestar(&dicho);
        }
        match dice {
            Pregunta::Guarda(nombre) if si => {
                if self.del_asistente.contains(&(cual, nombre.clone())) {
                    self.decir(&AvisoALaApp::Baja(nombre));
                }
            }
            otra => self.ya_no_pregunta(cual, Some(&otra)),
        }
    }

    /// Ha dicho que no, o se ha cerrado la pestaña que preguntaba eso: si era por un archivo, no se guarda.
    fn ya_no_pregunta(&mut self, cual: Cual, que: Option<&Pregunta>) {
        if let Some(Pregunta::Guarda(nombre)) = que
            && self.deja_de_ser_del_asistente(cual, nombre)
        {
            self.decir(&AvisoALaApp::NoGuarda(nombre.clone()));
        }
    }

    /// Ya no se espera ese archivo. Contesta si era de los del asistente.
    fn deja_de_ser_del_asistente(&mut self, cual: Cual, nombre: &str) -> bool {
        let suyos = &mut self.del_asistente;
        let i = suyos.iter().position(|(c, n)| *c == cual && n == nombre);
        i.map(|i| suyos.remove(i)).is_some()
    }

    /// Esa página pregunta algo; `antes` es lo que preguntaba, a lo que ya se le ha contestado que no: solo cabe una.
    pub(super) fn pregunta_ahora(
        &mut self,
        cual: Cual,
        que: &Pregunta,
        antes: Option<Pregunta>,
        asistida: bool,
    ) {
        if let Some(Pregunta::Guarda(otro)) = antes
            && self.deja_de_ser_del_asistente(cual, &otro)
        {
            self.decir(&AvisoALaApp::NoBaja(otro));
        }
        if let Pregunta::Guarda(nombre) = que
            && asistida
        {
            self.del_asistente.push((cual, nombre.clone()));
            self.decir(&AvisoALaApp::PideGuardar(nombre.clone()));
        }
    }

    pub(super) fn llega_un_archivo(
        &mut self,
        cual: Cual,
        ruta: PathBuf,
        nombre: String,
        hace: Duration,
    ) {
        let del_asistente = self.deja_de_ser_del_asistente(cual, &nombre);
        self.decir(&AvisoALaApp::Archivo {
            ruta,
            nombre,
            hace,
            del_asistente,
        });
    }

    /// Olvida el historial y lo que las webs han dejado. Lo marcado se queda.
    pub fn borrar_datos(&mut self, clave: Option<&str>, desde: Option<f64>) {
        let ahora = crate::consultor::ahora();
        self.libro.olvidar_desde(desde.map(|d| ahora - d as i64));
        let suya = clave.map(str::to_owned);
        let (llegadas, despertador) = (self.llegadas.clone(), self.despertador.clone());
        if let Some(motor) = &self.motor {
            motor.olvidar(desde, move || {
                let suya = suya.clone();
                llegadas.borrow_mut().push(Box::new(move |n: &mut Self| {
                    if let Some(v) = n.de_mut(suya.as_deref()) {
                        v.avisar(
                            Tono::Bien,
                            t!("Borrado: el historial, las sesiones y lo que guardaban las webs"),
                        );
                    }
                }));
                if let Some(despertar) = &despertador {
                    despertar();
                }
            });
        }
    }

    /// El asistente trabaja en una pestaña: si la persona se va a otra, no la sigue.
    fn irse_de_la_asistida(&mut self, clave: Option<&str>, a: u64) {
        let deja = |p: &Pestana| p.asistida && p.id != a;
        if self.de(clave).and_then(Ventana::actual).is_some_and(deja) {
            self.parar_al_asistente();
        }
    }

    /// La persona para al asistente.
    pub fn parar_al_asistente(&mut self) {
        let mut alguna = false;
        for p in self.ventanas.iter_mut().flat_map(|v| &mut v.pestanas) {
            p.de_la_asistida = false;
            if std::mem::take(&mut p.asistida) {
                alguna = true;
                p.senalado = None;
                if let Some(pagina) = &p.pagina {
                    pagina.atender(false);
                }
            }
        }
        if alguna {
            self.decir(&AvisoALaApp::LoLlevaLaPersona);
        }
    }

    // -------------------------------------------------------------------------------------- lo que pasa

    /// Va por Tor, y Tor aún no está o no se sabe: las páginas esperan, que por fuera de él no se abre ninguna.
    pub fn sin_tor(&self) -> bool {
        self.por == Por::Tor && !matches!(self.tor, Some(Tor::Listo | Tor::Normal))
    }

    /// Esa página espera a que entre: lo que se ve en su sitio es el aviso, y de ella aún no hay nada.
    pub fn espera_a_tor(&self, p: &Pestana) -> bool {
        !p.por_mi_conexion() && p.por_ir.as_deref().is_some_and(|url| self.no_va_ahora(url))
    }

    /// Mientras se va por la conexión normal, lo que solo existe dentro de Tor también espera.
    fn no_va_ahora(&self, url: &str) -> bool {
        self.sin_tor() || self.relevado() && direccion::solo_por_tor(url)
    }

    /// Tor no puede y se va por la conexión normal.
    pub fn relevado(&self) -> bool {
        self.por == Por::Tor && self.tor == Some(Tor::Normal)
    }

    /// Tor va de otra manera. Al pasar a la conexión normal, y al volver, lo que se abra lleva otra sesión; lo que no
    /// acababa de llegar se pide otra vez con ella, si no era un formulario.
    fn cambia_tor(&mut self, como: Tor) {
        let antes = self.tor.replace(como);
        if !matches!(self.tor, Some(Tor::Listo | Tor::Normal)) {
            return;
        }
        let relevado = self.relevado();
        if let Some(motor) = &self.motor {
            motor.sin_tor(relevado);
        }
        let venia = matches!(antes, Some(Tor::Avisando | Tor::Esperando | Tor::Normal));
        if !relevado && !venia {
            return;
        }
        for v in &mut self.ventanas {
            for p in &mut v.pestanas {
                let a_medias = p.estado.progreso.is_some() && !p.lista;
                let fallo = matches!(p.fallo, Some(Fallo::NoContesta | Fallo::SinRed));
                if p.por_ir.is_none() && !p.quiso.is_empty() && (a_medias || fallo) {
                    p.fallo = None;
                    p.por_ir = Some(p.quiso.clone());
                }
            }
        }
        // Abrir algo quita el aviso que hubiera: este va después.
        self.abrir_lo_pendiente();
        for v in &mut self.ventanas {
            v.avisar(
                if relevado { Tono::Mal } else { Tono::Bien },
                if relevado {
                    t!("Tor no responde: vas por tu conexión normal. Lo que abras empieza sin sesiones")
                } else {
                    t!("Tor ha vuelto: lo que abras va otra vez por él")
                },
            );
        }
    }

    /// Prefiere esperar a que vuelva.
    pub fn esperar_a_tor(&mut self) {
        self.tor = Some(Tor::Esperando);
        self.decir(&AvisoALaApp::EsperaATor);
    }

    /// Cuánto lleva esperando una página a que entre Tor.
    fn mirar_tor(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        /// Entrando por primera vez suele bastar con menos de la mitad.
        const TARDA: f64 = 60.0;
        let esperan = self.sin_tor()
            && self
                .ventanas
                .iter()
                .flat_map(|v| &v.pestanas)
                .any(|p| p.por_ir.is_some());
        if !esperan {
            self.espera_desde = None;
            return std::mem::take(&mut self.tor_tarda);
        }
        let hasta = *self.espera_desde.get_or_insert(ahora) + TARDA;
        if ahora < hasta {
            tx.wake_at(hasta);
            return false;
        }
        !std::mem::replace(&mut self.tor_tarda, true)
    }

    /// La persona quiere que se intente otra vez, sin esperar a que toque.
    pub fn otra_vez_tor(&mut self) {
        (self.espera_desde, self.tor_tarda) = (None, false);
        self.tor = Some(Tor::Volviendo);
        self.decir(&AvisoALaApp::PideTor);
    }

    /// Abre lo que esperaba a que hubiera motor.
    pub(super) fn abrir_lo_pendiente(&mut self) {
        // También al cambiar las reglas de siempre: con las de antes, la página iría por donde ya no toca.
        let Some(motor) = self.motor.as_ref().filter(|m| m.listo() == Some(Ok(()))) else {
            return;
        };
        let (sin_tor, relevado) = (self.sin_tor(), self.relevado());
        for v in &mut self.ventanas {
            let (router, privada) = (v.guia.is_some(), v.privada);
            for p in v.pestanas.iter_mut().filter(|p| p.por_ir.is_some()) {
                let suyo = p.por_ir.as_deref();
                let espera = sin_tor || relevado && suyo.is_some_and(direccion::solo_por_tor);
                if espera && !p.por_mi_conexion() {
                    continue;
                }
                // La que había es de otro camino: con su sesión no se puede ir a ninguna parte.
                p.pagina.take_if(|x| x.es_de_antes());
                if p.pagina.is_none() {
                    p.pagina = motor.nueva(match (privada, p.entra) {
                        _ if router => Sesion::Router,
                        _ if let PorMiConexion::Va(n) = p.suya => Sesion::PorMiConexion(n),
                        (_, Entra::PorTor) => Sesion::Cortada(privada.unwrap_or(0)),
                        (Some(n), _) => Sesion::Privada(n),
                        (None, Entra::Suya) => Sesion::Guardada,
                        (None, Entra::SinRastro) => Sesion::Anonima,
                        (None, Entra::Con(suya)) => Sesion::Plataforma(suya),
                        (None, Entra::Fuente(suya)) => Sesion::Fuente(suya),
                    });
                }
                let Some(pagina) = &p.pagina else { continue };
                if let Some(donde) = p.vuelve.take() {
                    pagina.esperar_vuelta(donde);
                }
                if let Some(url) = p.por_ir.take() {
                    pagina.ampliar(self.libro.tamano(&url));
                    pagina.ir(&url);
                }
            }
        }
    }

    /// Pone cada página en su sitio de la ventana.
    fn colocar(&mut self) {
        for p in self.ventanas.iter().flat_map(|v| &v.pestanas) {
            let Some(pagina) = &p.pagina else { continue };
            let Ok(asa) = p.hueco.window_handle() else {
                continue;
            };
            if let RawWindowHandle::AppKit(suya) = asa.as_raw() {
                // SAFETY: es la `NSView` del hueco, viva mientras lo esté `hueco`; esto corre en el hilo de la
                // interfaz, que es el principal.
                unsafe { pagina.meter_en(suya.ns_view.as_ptr()) };
            }
        }
    }

    /// Mira qué se puede bajar y si se puede leer.
    fn mirar(&mut self, id: u64) {
        let del_router = |v: &Ventana| v.guia.is_some() && v.pestanas.iter().any(|p| p.id == id);
        if self.ventanas.iter().any(del_router) {
            return;
        }
        let cosas = self.luego(move |n: &mut Self, cosas: Option<Cosas>| {
            if let Some(p) = n.con_id(id) {
                p.cosas = cosas.unwrap_or_default();
            }
        });
        let se_lee = self.luego(move |n: &mut Self, si: bool| {
            if let Some(p) = n.con_id(id) {
                p.se_lee = si;
            }
        });
        if let Some(pagina) = self.con_id(id).and_then(|p| p.pagina.as_ref()) {
            pagina.cosas(cosas);
            pagina.se_puede_leer(se_lee);
        }
    }

    fn mirar_la_que_se_ve(&mut self, clave: Option<&str>) {
        if let Some(id) = self.de(clave).and_then(Ventana::actual).map(|p| p.id) {
            self.mirar(id);
        }
    }

    fn suceso(&mut self, cual: Cual, que: Suceso) {
        let libre = self.por != Por::Tor;
        let sin_tor = self.sin_tor();
        match que {
            Suceso::Abre {
                cual: otra,
                delante,
            } => return self.recoger(cual, otra, delante),
            Suceso::Bajar(enlace) => {
                let suya = self
                    .pestana_de(cual)
                    .map(|(p, i)| (p.es_del_asistente(), i));
                let clave = suya.map(|(_, i)| self.ventanas[i].clave.clone());
                let del_asistente = suya.is_some_and(|(si, _)| si);
                return self.mandar_a_bajar(clave.as_deref(), vec![enlace], del_asistente);
            }
            Suceso::Archivo { ruta, nombre, hace } => {
                return self.llega_un_archivo(cual, ruta, nombre, hace);
            }
            Suceso::Pregunta(ref pregunta, _) => {
                let suya = self
                    .pestana_de(cual)
                    .map(|(p, _)| (p.pregunta.take(), p.es_del_asistente()));
                if let Some((antes, asistida)) = suya {
                    self.pregunta_ahora(cual, pregunta, antes, asistida);
                }
            }
            // Aunque su pestaña ya no esté.
            Suceso::ArchivoFallido(ref nombre) if self.deja_de_ser_del_asistente(cual, nombre) => {
                self.decir(&AvisoALaApp::NoBaja(nombre.clone()));
            }
            _ => {}
        }
        let Some((p, donde)) = self.pestana_de(cual) else {
            return;
        };
        let (id, mut visitada, mut mirar, mut poner, mut cerrar, mut avisa) =
            (p.id, None, false, false, false, None);
        let mut titulada = None;
        let mut falla = None;
        match que {
            Suceso::Cambia => {
                if let Some(pagina) = &p.pagina {
                    let estado = pagina.estado();
                    poner = estado.url != p.estado.url;
                    // El título suele llegar después que la página.
                    titulada = (estado.titulo != p.estado.titulo)
                        .then(|| (estado.url.clone(), estado.titulo.clone()));
                    p.estado = estado;
                    if vetada(&p.estado.url, &p.estado.titulo) {
                        // Se sabe ahora, por cómo se llama: no se queda a la vista ni se apunta.
                        titulada = None;
                        p.por_ir = Some("about:blank".to_owned());
                        avisa = Some(veto::NO.to_owned());
                    }
                }
            }
            Suceso::Llega => {
                p.fallo = None;
                p.rechaza = p.rechaza.filter(|r| r.por_llegar).map(|r| Rechazo {
                    por_llegar: false,
                    ..r
                });
                (p.corte, p.mirando_corte) = (None, false);
                p.caida = false;
                p.leyendo = false;
                p.se_lee = false;
                p.senalado = None;
                p.cosas = Cosas::default();
                if let Some(pagina) = &p.pagina {
                    p.estado = pagina.estado();
                    p.quiso.clone_from(&p.estado.url);
                    if p.asistida {
                        pagina.atender(true);
                    }
                }
                poner = true;
            }
            Suceso::Lista => {
                if let Some(pagina) = &p.pagina {
                    p.estado = pagina.estado();
                }
                visitada = Some((p.estado.url.clone(), p.estado.titulo.clone()));
                mirar = true;
                p.lista = true;
            }
            // Sin Tor no es la web la que falla: se pide otra vez en cuanto entre.
            Suceso::Rechaza(codigo) => {
                p.rechaza = Some(Rechazo {
                    codigo,
                    por_llegar: true,
                });
            }
            Suceso::Falla(Fallo::NoContesta | Fallo::SinRed, cual)
                if sin_tor && !p.por_mi_conexion() =>
            {
                if !cual.is_empty() {
                    p.quiso = cual;
                }
                p.por_ir = (!p.quiso.is_empty()).then(|| p.quiso.clone());
                p.asomar();
                poner = true;
            }
            Suceso::Falla(fallo, cual) => {
                p.fallo = Some(fallo);
                p.corte = None;
                p.asomar();
                // Si lo pedía un enlace, lo último que se quiso es eso, y no la página en la que estaba.
                if !cual.is_empty() {
                    p.quiso = cual;
                }
                poner = true;
                falla = Some(fallo);
            }
            Suceso::Releva(url) => {
                p.vuelve_a_tor();
                p.quiso.clone_from(&url);
                p.fallo = None;
                p.por_ir = Some(url);
                poner = true;
            }
            Suceso::NoManda => {
                avisa = Some(
                    t!("No se ha enviado: esa página es de antes de cambiar de conexión. Recárgala y rellénalo otra vez")
                        .to_owned(),
                );
            }
            Suceso::Caida => p.caida = true,
            Suceso::NoReenvia => p.reenviaba = true,
            Suceso::SeCierra => cerrar = true,
            Suceso::Pregunta(pregunta, de) => {
                p.quien_pregunta = de;
                p.asomar();
                p.clave = TextEdit::new("").secure();
                p.respuesta = match &pregunta {
                    Pregunta::Escribe(_, propone) => TextEdit::new(propone),
                    _ => TextEdit::default(),
                };
                p.pregunta = Some(pregunta);
            }
            Suceso::Vuelve(a) => {
                self.decir(&AvisoALaApp::Vuelve(a));
                self.ventanas[donde].avisar(
                    Tono::Bien,
                    t!("Ya está. Puedes cerrar esta página y volver a Undaload."),
                );
                return;
            }
            Suceso::ArchivoFallido(nombre) => {
                avisa = Some(tf!("No ha llegado entero: {nombre}"));
            }
            Suceso::Toca => {
                if p.asistida {
                    self.parar_al_asistente();
                }
                self.router_tocado();
                return;
            }
            Suceso::Abre { .. } | Suceso::Bajar(_) | Suceso::Archivo { .. } => {}
        }
        if let Some(fallo) = falla {
            self.por_si_la_cortan(id, fallo);
        }
        // Por si hay que sacarla de lo que se ha visto que es.
        self.abrir_lo_pendiente();
        let v = &mut self.ventanas[donde];
        if poner {
            v.poner_barra();
        }
        if let Some(avisa) = avisa {
            v.avisar(Tono::Mal, avisa);
        }
        let clave = v.clave.clone();
        let se_apunta = v.privada.is_none()
            && v.pestanas
                .iter()
                .find(|p| p.id == id)
                .is_some_and(Pestana::se_apunta);
        if cerrar {
            if v.pestanas.len() > 1 {
                self.cerrar(Some(&clave), id, &mut Tx::default());
            } else if let Some(asa) = &v.asa {
                asa.close();
            }
            return;
        }
        if se_apunta && libre {
            if let Some((url, titulo)) = visitada {
                self.libro.visitar(&url, &titulo, crate::consultor::ahora());
            }
            if let Some((url, titulo)) = titulada {
                self.libro.titular(&url, &titulo);
            }
        }
        if let Some((url, _)) = self
            .con_id(id)
            .filter(|_| mirar)
            .map(|p| (p.estado.url.clone(), ()))
        {
            let cuanto = self.libro.tamano(&url);
            if let Some(pagina) = self.con_id(id).and_then(|p| p.pagina.as_ref()) {
                pagina.ampliar(cuanto);
            }
            self.mirar(id);
        }
    }

    /// Una página ha abierto otra: va a su lado, en la misma ventana.
    fn recoger(&mut self, de: Cual, otra: Cual, delante: bool) {
        let id = self.numero();
        let Some(pagina) = self.motor.as_ref().and_then(|m| m.recoger(otra)) else {
            return;
        };
        let Some((de_la_asistida, i)) = self.pestana_de(de).map(|(p, i)| (p.es_del_asistente(), i))
        else {
            return;
        };
        let v = &mut self.ventanas[i];
        // Una web que no para de abrir ventanas no se queda con el Mac: al soltarla, se cierra.
        if v.pestanas.len() >= TOPE {
            return;
        }
        let mut p = Pestana::nueva(id);
        p.de_la_asistida = de_la_asistida;
        p.estado = pagina.estado();
        p.quiso.clone_from(&p.estado.url);
        // La que abre un enlace que sale de una plataforma ya no va con la sesión de ella.
        p.entra = match pagina.sesion() {
            Some(Sesion::Anonima) => Entra::SinRastro,
            Some(Sesion::Plataforma(suya)) => Entra::Con(suya),
            Some(Sesion::Fuente(suya)) => Entra::Fuente(suya),
            Some(Sesion::Cortada(_)) => Entra::PorTor,
            _ => Entra::Suya,
        };
        p.suya = Self::suya_de(&pagina);
        p.pagina = Some(pagina);
        let donde = (v.elegida + 1).min(v.pestanas.len());
        v.pestanas.insert(donde, p);
        if delante {
            v.elegida = donde;
            v.busca = None;
            v.poner_barra();
        }
    }

    pub(super) fn orden(&mut self, que: Orden) {
        match que {
            Orden::Empezar(_) => {}
            Orden::Abrir(url) => self.abrir_lo_que_manda_la_app(url, Entra::Suya),
            Orden::AbrirCon(url, entra) => self.abrir_lo_que_manda_la_app(url, entra),
            Orden::AbrirParaEntrar { url, vuelta } => self.abrir_para_entrar(url, vuelta),
            Orden::EntrarEnFuente(que) => self.entrar_en_fuente(que),
            Orden::OlvidarFuente(suya) => self.olvidar_fuente(suya),
            Orden::QuePaseElla { numero, url, para } => self.que_pase_ella(numero, url, para),
            Orden::OlvidarSesion(suya) => self.olvidar_sesion(suya),
            Orden::Delante => {
                if let Some(clave) = self.ventanas.first().map(|v| v.clave.clone()) {
                    self.delante(&clave);
                }
            }
            Orden::Aspecto(a) => (self.tema, self.aspecto) = aspecto_de(&a),
            Orden::Candado(echado) => self.echar_el_candado(echado),
            Orden::Por(por) => {
                if let Some(motor) = &self.motor {
                    motor.por(por.clone());
                }
                self.por = por;
                self.dejar_las_plataformas();
            }
            Orden::Tor(como) => self.cambia_tor(como),
            Orden::OtraSalida(sitio) => self.otra_salida(&sitio),
            Orden::PorMiConexion(numero) => self.por_mi_conexion(numero),
            Orden::IdentidadNueva => self.identidad_nueva(),
            Orden::Corte(id, url, que) => self.se_sabe_si_la_cortan(id, &url, que),
            Orden::Filtro(carpeta) => self.poner_filtro(&carpeta),
            Orden::SinFiltro(motivo) => {
                if self.filtro != Filtro::Puesto {
                    self.filtro = Filtro::Falta(motivo);
                }
            }
            Orden::Bajado(fin) => {
                if let Some(v) = self.ventanas.first_mut() {
                    match fin {
                        Ok(dicho) => v.avisar(Tono::Bien, dicho),
                        Err(motivo) => v.avisar(Tono::Mal, motivo),
                    }
                }
            }
            Orden::SinCifrar(suyo) => {
                let nuevo = self.libro.sin_cifrar.insert(suyo.clone());
                if let Some(motor) = &self.motor {
                    motor.sin_cifrar_en(self.libro.sin_cifrar.iter().cloned());
                }
                if nuevo {
                    for p in self.ventanas.iter_mut().flat_map(|v| &mut v.pestanas) {
                        if matches!(p.fallo, Some(Fallo::SinCifrar | Fallo::NoContesta))
                            && servidor(&p.quiso).as_ref() == Some(&suyo)
                        {
                            p.fallo = None;
                            p.quiso = p.quiso.replacen("https://", "http://", 1);
                            p.por_ir = Some(p.quiso.clone());
                        }
                    }
                }
            }
            Orden::Asistente(numero, pedido) => self.asistir(numero, pedido),
            Orden::Router(encargo, como) => self.abrir_router(*encargo, como),
            Orden::RouterListo(_)
            | Orden::RouterFin { .. }
            | Orden::RouterPuertos(_)
            | Orden::ClaveRouter(_) => {
                self.del_router(que);
            }
        }
    }

    /// Lo que hace la app con su candado, aquí también.
    pub(super) fn echar_el_candado(&mut self, echado: bool) {
        self.tapado = echado;
        if echado {
            self.recoger_lo_de_adultos();
        }
    }

    #[cfg(test)]
    pub(super) fn guardar_en(&mut self, carpeta: &std::path::Path) {
        self.carpeta = Some(carpeta.to_owned());
    }

    #[cfg(test)]
    pub(super) fn hablar_a(&mut self, salida: Salida) {
        self.salida = Some(salida);
    }

    /// Una escritura que no acaba hasta que se suelta lo que devuelve, como con el disco atascado.
    #[cfg(test)]
    pub(super) fn atascar_el_disco(&mut self) -> std::sync::mpsc::Sender<()> {
        let (suelta, espera) = std::sync::mpsc::channel::<()>();
        self.escritura = Some(std::thread::spawn(move || {
            let _ = espera.recv();
            Ok(())
        }));
        suelta
    }

    /// ¿Se puede enseñar esa página en una lista? Con el candado echado, las de adultos no salen.
    pub fn se_ensena(&self, url: &str, titulo: &str) -> bool {
        !self.tapado || !libro::de_adultos(url, titulo)
    }

    /// Lo que se propone con eso escrito.
    pub fn proponer(&self, escrito: &str) -> Vec<Propuesta> {
        let cuantas = if self.tapado { usize::MAX } else { PROPUESTAS };
        let mut salen = self.libro.proponer(escrito, cuantas);
        salen.retain(|p| self.se_ensena(&p.url, &p.titulo));
        salen.truncate(PROPUESTAS);
        salen
    }

    /// Se ha echado el candado: se cierran las páginas de adultos, y no vuelven con «Abrir la que se cerró».
    /// Con qué sesión se abre de verdad: la de una plataforma no sale de ella y, por Tor, no se usa.
    fn la_que_vale(&self, url: &str, entra: Entra) -> Entra {
        match entra {
            Entra::Con(suya) if self.por == Por::Tor || !suya.admite(url) => Entra::SinRastro,
            otra => otra,
        }
    }

    /// Esa página no se ha abierto. Si puede ser cosa del operador, se le pregunta a la app, que es quien lo sabe. Donde la
    /// persona tiene una sesión abierta o va a entrar, no: por otro camino no se manda nada suyo.
    pub(super) fn por_si_la_cortan(&mut self, id: u64, fallo: Fallo) {
        let del_router = |v: &Ventana| v.guia.is_some() && v.pestanas.iter().any(|p| p.id == id);
        if self.por != Por::Normal
            || !matches!(fallo, Fallo::NoContesta | Fallo::Certificado)
            || self.ventanas.iter().any(del_router)
        {
            return;
        }
        let Some(p) = self.con_id(id) else { return };
        if !matches!(p.entra, Entra::Suya | Entra::SinRastro)
            || p.para_entrar
            || !p.quiso.starts_with("https://")
        {
            return;
        }
        p.mirando_corte = true;
        let url = p.quiso.clone();
        self.decir(&AvisoALaApp::NoLlega(id, url));
    }

    /// La app ha mirado si a esa página la corta el operador.
    fn se_sabe_si_la_cortan(&mut self, id: u64, url: &str, que: Corte) {
        let normal = self.por == Por::Normal;
        // Mientras se miraba, la persona pudo irse a otra o elegir otra red.
        let suya = |p: &&mut Pestana| normal && p.fallo.is_some() && p.quiso == url;
        let Some(p) = self.con_id(id).filter(suya) else {
            return;
        };
        p.mirando_corte = que == Corte::Probando;
        if que != Corte::PorTor {
            p.corte = Some(que).filter(|q| *q != Corte::No);
            return;
        }
        // Con una sesión nueva: lo que hubiera de la persona en esa web se queda aquí.
        (p.entra, p.pagina) = (Entra::PorTor, None);
        (p.fallo, p.corte, p.lista) = (None, None, false);
        p.por_ir = Some(url.to_owned());
        self.abrir_lo_pendiente();
        let suya = |v: &&mut Ventana| v.pestanas.iter().any(|p| p.id == id);
        if let Some(v) = self.ventanas.iter_mut().find(suya) {
            v.avisar(Tono::Bien, *crate::corte::LA_ABRO_POR_TOR);
        }
    }

    /// Lo que dice la persona cuando se le pregunta, delante de una que no se ha abierto.
    pub fn quiere_cortadas(&mut self, clave: Option<&str>, si: bool) {
        let Some(p) = self.de_mut(clave).and_then(Ventana::actual_mut) else {
            return;
        };
        (p.corte, p.mirando_corte) = (si.then_some(Corte::Probando), si);
        let (id, url) = (p.id, p.quiso.clone());
        self.decir(&AvisoALaApp::QuiereCortadas(si, id, url));
    }

    fn abrir_lo_que_manda_la_app(&mut self, url: String, entra: Entra) {
        let quiso = entra;
        let entra = self.la_que_vale(&url, quiso);
        // En la primera ventana corriente: lo de una privada no se mezcla con lo que manda la app.
        let clave = self
            .ventanas
            .iter()
            .find(|v| v.privada.is_none())
            .map(|v| v.clave.clone());
        let Some(clave) = clave else {
            self.otra_ventana_con(false, Some(url), entra);
            return self.decir_que_va_sin_sesion(quiso);
        };
        let vacia = self
            .de(Some(&clave))
            .and_then(Ventana::actual)
            .filter(|p| p.en_blanco())
            .map(|p| p.id);
        if let Some(p) = vacia.and_then(|id| self.con_id(id))
            && p.pagina.is_none()
        {
            p.entra = entra;
            self.ir(Some(&clave), &url);
        } else if vacia.is_some() && entra == Entra::Suya {
            self.ir(Some(&clave), &url);
        } else {
            self.otra_pestana_con(Some(&clave), Some(url), entra);
        }
        self.delante(&clave);
        self.decir_que_va_sin_sesion(quiso);
    }

    /// Una web en la que se entra y que al acabar manda a la app. En una pestaña suya, que es la que sabe adónde vuelve: con
    /// dos entradas a la vez, cada una espera la suya.
    fn abrir_para_entrar(&mut self, url: String, vuelta: String) {
        let antes = self.la_del_asistente().map(|(id, _)| id);
        self.abrir_lo_que_manda_la_app(url, Entra::SinRastro);
        let Some((id, quiso)) = self.la_del_asistente() else {
            return;
        };
        let Some(p) = self.con_id(id) else { return };
        // Con demasiadas pestañas no se abre, y la de delante sigue siendo la de antes.
        if Some(id) == antes && p.vuelve.is_some() || quiso.is_empty() {
            return;
        }
        p.para_entrar = true;
        // Aún no ha salido nada: lo que se le ha pedido a la página espera a que acabe esta vuelta.
        if let Some(pagina) = &p.pagina {
            pagina.esperar_vuelta(vuelta);
        } else {
            p.vuelve = Some(vuelta);
        }
    }

    /// El asistente ha llegado a algo que solo puede pasar la persona. Se le pone delante, y en cuanto pasa se le dice a él.
    fn que_pase_ella(&mut self, numero: u64, url: Option<String>, para: Puerta) {
        if let Some(url) = url {
            self.abrir_lo_que_manda_la_app(url, Entra::Suya);
        }
        let Some((id, quiso)) = self.la_del_asistente().filter(|(_, q)| !q.is_empty()) else {
            return self.decir(&AvisoALaApp::HaPasado(numero, false));
        };
        // Lo que se escriba ahora es cosa de ella.
        if let Some(p) = self.con_id(id) {
            p.senalado = None;
            if std::mem::take(&mut p.asistida)
                && let Some(pagina) = &p.pagina
            {
                pagina.atender(false);
            }
        }
        // En una misma pestaña solo hay uno: al de antes se le dice que no.
        self.acabar_turno(id, false);
        self.turnos.push(Turno {
            numero,
            id,
            para,
            sitio: direccion::sitio(&quiso).unwrap_or_default(),
            iguales: 0,
            mirada: f64::MIN,
        });
    }

    /// Qué se espera de la persona en esa pestaña.
    pub fn turno(&self, id: u64) -> Option<&Turno> {
        self.turnos.iter().find(|t| t.id == id)
    }

    /// Ya ha pasado, o lo deja.
    pub fn acabar_turno(&mut self, id: u64, pasa: bool) {
        let (acaban, siguen) = std::mem::take(&mut self.turnos)
            .into_iter()
            .partition(|t| t.id == id);
        self.turnos = siguen;
        let acaban: Vec<Turno> = acaban;
        for t in acaban {
            self.decir(&AvisoALaApp::HaPasado(t.numero, pasa));
        }
    }

    /// Mira cada segundo si la puerta sigue ahí. Lo que se mira no sale de este proceso.
    fn mirar_los_turnos(&mut self, ahora: f64, tx: &mut Tx) {
        let vivas: Vec<u64> = self
            .ventanas
            .iter()
            .flat_map(|v| &v.pestanas)
            .map(|p| p.id)
            .collect();
        let idas: Vec<u64> = self
            .turnos
            .iter()
            .map(|t| t.id)
            .filter(|id| !vivas.contains(id))
            .collect();
        for id in idas {
            self.acabar_turno(id, false);
        }
        let mut tocan = Vec::new();
        for t in self
            .turnos
            .iter_mut()
            .filter(|t| ahora - t.mirada >= MIRAR_LA_PUERTA)
        {
            t.mirada = ahora;
            tocan.push(t.id);
        }
        for id in tocan {
            let fin = self.luego(
                move |n: &mut Self, dice: Option<(String, Option<Puerta>)>| {
                    n.dice_la_puerta(id, dice)
                },
            );
            self.con_pagina(id, |p| p.puerta(fin));
        }
        if !self.turnos.is_empty() {
            tx.wake_at(ahora + MIRAR_LA_PUERTA);
        }
    }

    /// Ha pasado cuando está otra vez en la web en la que empezó, sin nada delante, y sigue así: entre medias puede haber ido
    /// a la de Google, y al volver las páginas cambian un par de veces.
    pub(super) fn dice_la_puerta(&mut self, id: u64, dice: Option<(String, Option<Puerta>)>) {
        let quieta = self.con_id(id).is_some_and(|p| {
            p.estado.progreso.is_none() && p.pregunta.is_none() && p.fallo.is_none()
        });
        let Some(t) = self.turnos.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let suya = |donde: &str| {
            direccion::sitio(donde).is_some_and(|s| direccion::mismo_sitio(&s, &t.sitio))
        };
        let pasa = quieta && matches!(&dice, Some((donde, None)) if suya(donde));
        t.iguales = if pasa { t.iguales + 1 } else { 0 };
        if t.iguales >= IGUALES {
            self.acabar_turno(id, true);
        }
    }

    /// La persona va a entrar en una de sus fuentes. En una pestaña para ella sola, que lleva arriba para qué es.
    fn entrar_en_fuente(&mut self, que: EnFuente) {
        // Si ya estaba abierta, se empieza otra vez: la de antes puede haberse quedado en cualquier parte.
        self.entradas.retain(|(_, otra)| otra.fuente != que.fuente);
        self.cerrar_lo_de(que.fuente);
        self.abrir_lo_que_manda_la_app(que.url.clone(), Entra::Fuente(que.fuente));
        let suya = Entra::Fuente(que.fuente);
        let puesta = self
            .ventanas
            .iter()
            .flat_map(|v| &v.pestanas)
            .find(|p| p.entra == suya)
            .map(|p| p.id);
        match puesta {
            Some(id) => self.entradas.push((id, que)),
            None => self.decir(&AvisoALaApp::SesionDeFuente(que.fuente, None)),
        }
    }

    /// En qué fuente se está entrando en esa pestaña.
    pub fn entrada(&self, id: u64) -> Option<&EnFuente> {
        self.entradas
            .iter()
            .find(|(de, _)| *de == id)
            .map(|(_, que)| que)
    }

    /// La persona dice que ya ha entrado: a la app se le da lo que ha dejado esa web, y se cierra.
    pub fn ya_ha_entrado(&mut self, id: u64) {
        let Some(que) = self.entrada(id).cloned() else {
            return;
        };
        let fin = self.luego(move |n: &mut Self, galletas: Vec<Galleta>| {
            // Con dos toques seguidos llegan dos; la segunda ya no tiene a quién.
            if n.entrada(id).is_none() {
                return;
            }
            n.entradas.retain(|(de, _)| *de != id);
            n.decir(&AvisoALaApp::SesionDeFuente(que.fuente, Some(galletas)));
            // Si no había nada más, se va la ventana: ya no hay a qué volver en ella.
            let suya = Entra::Fuente(que.fuente);
            for v in &n.ventanas {
                if v.pestanas.iter().all(|p| p.entra == suya || p.en_blanco())
                    && let Some(asa) = &v.asa
                {
                    asa.close();
                }
            }
            n.cerrar_lo_de(que.fuente);
        });
        let origen = self
            .entrada(id)
            .map(|q| q.origen.clone())
            .unwrap_or_default();
        self.con_pagina(id, move |p| {
            // Una sola vez, aunque WebKit llamara dos.
            let fin = std::cell::Cell::new(Some(fin));
            p.galletas(&origen, move |g| {
                if let Some(fin) = fin.take() {
                    fin(g);
                }
            });
        });
    }

    /// Cierra lo que haya abierto con la sesión de esa fuente, también lo que haya abierto su web.
    fn cerrar_lo_de(&mut self, fuente: Fuente) {
        let suyas: Vec<(String, u64)> = self
            .ventanas
            .iter()
            .flat_map(|v| v.pestanas.iter().map(|p| (v.clave.clone(), p)))
            .filter(|(_, p)| p.entra == Entra::Fuente(fuente))
            .map(|(clave, p)| (clave, p.id))
            .collect();
        for (clave, id) in suyas {
            self.quitar_pestana(Some(&clave), id);
        }
        self.reponer_las_vacias();
    }

    /// Una ventana sin pestañas se queda con una en blanco.
    fn reponer_las_vacias(&mut self) {
        let vacias: Vec<String> = self
            .ventanas
            .iter()
            .filter(|v| v.pestanas.is_empty())
            .map(|v| v.clave.clone())
            .collect();
        for clave in vacias {
            self.otra_pestana(Some(&clave), None);
        }
    }

    /// Las que se han cerrado sin decir que ya se había entrado.
    fn contar_las_dejadas(&mut self) {
        let vivas: Vec<u64> = self
            .ventanas
            .iter()
            .flat_map(|v| &v.pestanas)
            .map(|p| p.id)
            .collect();
        let (siguen, dejadas) = std::mem::take(&mut self.entradas)
            .into_iter()
            .partition(|(id, _)| vivas.contains(id));
        self.entradas = siguen;
        let dejadas: Vec<(u64, EnFuente)> = dejadas;
        for (_, que) in dejadas {
            self.decir(&AvisoALaApp::SesionDeFuente(que.fuente, None));
        }
    }

    fn olvidar_fuente(&mut self, suya: Fuente) {
        self.cerrar_lo_de(suya);
        motor::olvidar_fuente(suya, || {});
    }

    /// Los marcadores no han desaparecido: están en otro archivo.
    fn decir_que_no_se_lee(&mut self, roto: &undaload_engines::guardado::Apartado) {
        let nombre = roto.esta.as_ref().and_then(|r| r.file_name());
        let Some((nombre, v)) = nombre.zip(self.ventanas.first_mut()) else {
            return;
        };
        v.avisar(
            Tono::Mal,
            tf!(
                "No se han podido leer tus marcadores ni el historial. Están aparte, en «{}». El historial queda apagado",
                nombre.to_string_lossy()
            ),
        );
    }

    /// Quien tiene cuenta espera entrar con ella: por Tor no, y se dice cómo.
    fn decir_que_va_sin_sesion(&mut self, quiso: Entra) {
        if let (Entra::Con(suya), Por::Tor) = (quiso, &self.por)
            && let Some(v) = self.ventanas.iter_mut().rfind(|v| v.privada.is_none())
        {
            v.avisar(
                Tono::Bien,
                tf!(
                    "Con la búsqueda privada no se usa tu sesión de {}. Para entrar con ella, apágala y vuelve a abrir \
                     la página",
                    suya.nombre()
                ),
            );
        }
    }

    /// Al pasar a Tor, lo que estaba abierto con la sesión de una plataforma se vuelve a abrir sin ella.
    fn dejar_las_plataformas(&mut self) {
        if self.por != Por::Tor {
            return;
        }
        // Una entrada a medias no se pasa a Tor: se dice que se ha dejado, y se vuelve a empezar desde la fuente.
        let suyas: Vec<Fuente> = self.entradas.iter().map(|(_, que)| que.fuente).collect();
        for fuente in suyas {
            self.cerrar_lo_de(fuente);
        }
        for v in &mut self.ventanas {
            for (_, entra) in &mut v.cerradas {
                if matches!(entra, Entra::Con(_)) {
                    *entra = Entra::SinRastro;
                }
            }
            for p in &mut v.pestanas {
                if matches!(p.entra, Entra::Con(_)) {
                    let url = Some(p.url().to_owned()).filter(|url| !url.is_empty());
                    *p = Pestana::con(p.id, url, Entra::SinRastro);
                }
            }
        }
        self.abrir_lo_pendiente();
    }

    /// Cierra lo que haya abierto con esa sesión y después la borra: una página viva la volvería a escribir.
    fn olvidar_sesion(&mut self, suya: PlataformaWeb) {
        for v in &mut self.ventanas {
            v.cerradas.retain(|(_, entra)| *entra != Entra::Con(suya));
            for p in &mut v.pestanas {
                if p.entra == Entra::Con(suya) {
                    *p = Pestana::nueva(p.id);
                }
            }
            v.poner_barra();
        }
        let (llegadas, despertador) = (self.llegadas.clone(), self.despertador.clone());
        motor::olvidar_sesion(suya, move || {
            llegadas.borrow_mut().push(Box::new(move |n: &mut Self| {
                n.decir(&AvisoALaApp::SesionOlvidada(suya));
            }));
            if let Some(despertar) = &despertador {
                despertar();
            }
        });
    }

    fn recoger_lo_de_adultos(&mut self) {
        let mut quedan_vacias = Vec::new();
        for v in &mut self.ventanas {
            let elegida = v.actual().map(|p| p.id);
            v.pestanas
                .retain(|p| !libro::de_adultos(p.url(), &p.estado.titulo));
            v.cerradas.retain(|(url, _)| !libro::de_adultos(url, ""));
            if v.pestanas.is_empty() {
                quedan_vacias.push(v.clave.clone());
            } else {
                v.elegida = v
                    .pestanas
                    .iter()
                    .position(|p| Some(p.id) == elegida)
                    .unwrap_or_else(|| v.elegida.min(v.pestanas.len() - 1));
            }
            v.busca = None;
            v.escribiendo = false;
            v.poner_barra();
        }
        for clave in quedan_vacias {
            self.otra_pestana(Some(&clave), None);
        }
    }

    pub(super) fn delante(&self, clave: &str) {
        if let Some(asa) = self.de(Some(clave)).and_then(|v| v.asa.as_ref()) {
            asa.focus();
        }
    }

    fn poner_filtro(&mut self, carpeta: &std::path::Path) {
        let Some(motor) = &self.motor else { return };
        let mut rutas: Vec<PathBuf> = std::fs::read_dir(carpeta)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|r| r.extension().is_some_and(|e| e == "json"))
            .collect();
        rutas.sort();
        let tandas: Vec<String> = rutas
            .iter()
            .filter_map(|r| std::fs::read_to_string(r).ok())
            .collect();
        let (llegadas, despertador) = (self.llegadas.clone(), self.despertador.clone());
        motor.filtrar(tandas, move |bien| {
            llegadas.borrow_mut().push(Box::new(move |n: &mut Self| {
                if bien {
                    n.filtro = Filtro::Puesto;
                } else if n.filtro != Filtro::Puesto {
                    n.filtro = Filtro::Falta(t!("macOS no ha aceptado las listas").to_owned());
                }
            }));
            if let Some(despertar) = &despertador {
                despertar();
            }
        });
    }

    // ---------------------------------------------------------------------------------------- el asistente

    /// Lo que pide el asistente se hace en la página que la persona tiene delante, y se ve que la lleva él. Los
    /// permisos los ha mirado ya la app; aquí se vuelve a comprobar lo que no toca nunca.
    fn asistir(&mut self, numero: u64, pedido: Pedido) {
        let no = |motivo: &str| Contestado::No(motivo.to_owned());
        let contesta = move |n: &Self, que| n.decir(&AvisoALaApp::Contesta(numero, que));
        let pedido = match pedido {
            Pedido::Abrir(donde) => return self.abrir_para_el_asistente(numero, &donde),
            otro => otro,
        };
        let suya = self.delante.borrow().clone();
        let Some(v) = self.ventanas.iter_mut().find(|v| v.clave == suya) else {
            return contesta(
                self,
                no(t!("No hay ninguna página abierta que se pueda mirar")),
            );
        };
        // Lo de una ventana privada no sale de ella.
        if v.privada.is_some() {
            return contesta(
                self,
                no(t!(
                    "La ventana que tiene delante es privada, y ahí no se entra"
                )),
            );
        }
        let Some(p) = v.actual_mut() else {
            return contesta(
                self,
                no(t!("No hay ninguna página abierta que se pueda mirar")),
            );
        };
        if matches!(p.entra, Entra::Fuente(_)) {
            return contesta(
                self,
                no(t!(
                    "Está entrando en una de sus fuentes, y esa página es solo suya"
                )),
            );
        }
        let id = p.id;
        // Puede haber una contraseña a medio escribir.
        if self.turnos.iter().any(|t| t.id == id) {
            return contesta(
                self,
                no(t!(
                    "Lo que pide esa página se está haciendo a mano: se te avisa en cuanto acabe"
                )),
            );
        }
        let Some(p) = self.con_id(id) else { return };
        // De una que no se ha abierto también se puede salir.
        if let Pedido::Pestana(que) = pedido {
            // Las que tardan en llegar se contestan cuando llegan.
            match self.mover_pestanas(&suya, id, que) {
                Some(dicho) => contesta(self, dicho),
                None => self.abriendo.push((numero, id)),
            }
            return;
        }
        let Some(pagina) = p.pagina.as_ref().filter(|_| p.fallo.is_none() && !p.caida) else {
            return contesta(self, no(t!("La página que se ve no se ha abierto")));
        };
        if !p.asistida {
            p.asistida = true;
            pagina.atender(true);
        }
        p.senalado = None;
        match pedido {
            Pedido::Leer => {
                // Si es un PDF u otro documento, lo que sirve la web; si no, lo que se lee en la página.
                let fin = self.luego(move |n: &mut Self, d: Option<Servido>| {
                    if let Some(d) = d {
                        let dicho = n
                            .dejar_en_espera(d)
                            .unwrap_or_else(|| no(t!("No se ha podido leer la página")));
                        return contesta(n, dicho);
                    }
                    let fin = n.luego(move |n: &mut Self, t: Option<Texto>| {
                        let dicho = match t {
                            Some(t) => Contestado::Texto(Texto { pestana: id, ..t }),
                            None => no(t!("No se ha podido leer la página")),
                        };
                        contesta(n, dicho);
                    });
                    n.con_pagina(id, |p| p.texto(fin));
                });
                self.con_pagina(id, |p| p.documento(fin));
            }
            Pedido::Elementos => {
                let fin = self.luego(move |n: &mut Self, m: Option<Mirada>| {
                    let dicho = match m {
                        Some(m) => Contestado::Elementos(Mirada { pestana: id, ..m }),
                        None => no(t!("No se ha podido mirar la página")),
                    };
                    contesta(n, dicho);
                });
                self.con_pagina(id, |p| p.elementos(fin));
            }
            Pedido::Senalar(asa) => {
                let fin = self.luego(move |n: &mut Self, donde: Option<[f64; 4]>| {
                    if let Some(p) = n.con_id(id) {
                        p.senalado = donde;
                    }
                    contesta(
                        n,
                        Contestado::Hecho(donde.map_or(Hecho::YaNoEsta, |_| Hecho::Hecho)),
                    );
                });
                self.con_pagina(id, |p| p.senalar(asa, fin));
            }
            Pedido::Pulsar(e) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.pulsar(&e, fin));
            }
            Pedido::Probar(e) => {
                let fin = self.luego(move |n: &mut Self, h: Probado| {
                    contesta(n, Contestado::Probado(h));
                });
                self.con_pagina(id, |p| p.probar(&e, fin));
            }
            Pedido::Tecla(e, cual) => {
                let fin = self.luego(move |n: &mut Self, h: Probado| {
                    contesta(n, Contestado::Probado(h));
                });
                self.con_pagina(id, |p| p.teclear(&e, cual, fin));
            }
            Pedido::Mover(e, hacia) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.mover(e.as_ref(), hacia, fin));
            }
            Pedido::Ir(e) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.seguir_enlace(&e, fin));
            }
            Pedido::Subir(e, ruta) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.subir(&e, &ruta, fin));
            }
            Pedido::Entrar(..) if self.con_id(id).is_some_and(|p| p.por_tor()) => {
                contesta(
                    self,
                    no(t!(
                        "Esa web va por Tor porque la corta el operador, y ahí no se mandan sus contraseñas"
                    )),
                );
            }
            Pedido::Entrar(origen, con) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.entrar(&origen, &con, fin));
            }
            Pedido::Pestana(_) | Pedido::Abrir(_) => {}
            Pedido::Rellenar(e, que) => {
                let fin =
                    self.luego(move |n: &mut Self, h: Hecho| contesta(n, Contestado::Hecho(h)));
                self.con_pagina(id, |p| p.rellenar(&e, &que, fin));
            }
        }
    }

    /// Le deja a la app un documento para que lo lea. Solo lo puede abrir la persona, y ella lo borra al acabar.
    fn dejar_en_espera(&self, d: Servido) -> Option<Contestado> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        if !undaload_navega::documento::es_de_leer(
            Some(&d.tipo),
            d.disposicion.as_deref(),
            &d.direccion,
        ) {
            return None;
        }
        let cuerpo =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &d.cuerpo).ok()?;
        let carpeta = self.espera.as_ref()?;
        std::fs::create_dir_all(carpeta).ok()?;
        let ruta = carpeta.join(format!("leer-{}", crate::navegador::puente::al_azar()));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&ruta)
            .and_then(|mut f| f.write_all(&cuerpo))
            .ok()?;
        Some(Contestado::Documento {
            ruta,
            direccion: d.direccion,
            tipo: d.tipo,
            disposicion: d.disposicion,
        })
    }

    /// Abre lo que ha dicho la persona y contesta cuando ha llegado, en [`Self::contar_las_abiertas`]. Pasa por las mismas
    /// comprobaciones que lo que se escribe en la barra, haya o no una página abierta.
    fn abrir_para_el_asistente(&mut self, numero: u64, donde: &str) {
        let abre = self.destino_para_el_asistente(donde).and_then(|url| {
            // Se va él a otra: no es que la persona siga por su lado.
            self.soltar_las_asistidas();
            let antes = self.la_del_asistente();
            self.abrir_lo_que_manda_la_app(url.clone(), Entra::Suya);
            // Con demasiadas pestañas no se abre, y la de delante es la de antes.
            self.la_del_asistente()
                .filter(|(id, quiso)| *quiso == url && antes.as_ref() != Some(&(*id, url.clone())))
                .map(|(id, _)| id)
                .ok_or(t!("Hay muchas pestañas abiertas: cierra alguna antes"))
        });
        match abre {
            Ok(id) => {
                if let Some(p) = self.con_id(id) {
                    p.lista = false;
                }
                self.abriendo.push((numero, id));
            }
            Err(motivo) => self.decir(&AvisoALaApp::Contesta(
                numero,
                Contestado::No(motivo.trim_end_matches('.').to_owned()),
            )),
        }
    }

    /// Adónde se va con lo que ha dicho la persona, o por qué no se va.
    pub(super) fn destino_para_el_asistente(&self, donde: &str) -> Result<String, &'static str> {
        let destino = match direccion::entender(donde) {
            Entrada::Ir(url) => Ok(url),
            Entrada::Buscar(texto) if undaload_sources::rank::consulta_vetada(&texto, None) => {
                Err(veto::NO)
            }
            Entrada::Buscar(texto) => Ok(self.libro.buscador.buscar(&texto)),
            Entrada::No(motivo) => Err(motivo),
            Entrada::Bajar(_) | Entrada::Nada => Err(t!("Esa página no se puede abrir")),
        };
        destino.and_then(|url: String| {
            if veto::enlace_vetado(&url) {
                Err(veto::NO)
            } else {
                Ok(url)
            }
        })
    }

    /// La pestaña que se ve en la ventana donde abre la app, y adónde va.
    fn la_del_asistente(&self) -> Option<(u64, String)> {
        let v = self.ventanas.iter().find(|v| v.privada.is_none())?;
        v.actual().map(|p| (p.id, p.quiso.clone()))
    }

    /// El asistente deja la página que llevaba, sin que nadie le haya parado.
    fn soltar_las_asistidas(&mut self) {
        for p in self.ventanas.iter_mut().flat_map(|v| &mut v.pestanas) {
            p.de_la_asistida = false;
            if std::mem::take(&mut p.asistida) {
                p.senalado = None;
                if let Some(pagina) = &p.pagina {
                    pagina.atender(false);
                }
            }
        }
    }

    /// Dice a la app cómo han quedado las páginas que ha pedido abrir el asistente.
    fn contar_las_abiertas(&mut self) {
        let abriendo = std::mem::take(&mut self.abriendo);
        for (numero, id) in abriendo {
            let dicho = match self.con_id(id) {
                // Puede que se abra por Tor: aún no se sabe cómo acaba.
                Some(p) if p.mirando_corte => {
                    self.abriendo.push((numero, id));
                    continue;
                }
                Some(p) if p.fallo.is_some() || p.caida => {
                    Contestado::No(t!("La página no se ha podido abrir").to_owned())
                }
                Some(p) if p.reenviaba => Contestado::No(
                    t!("Para volver ahí habría que mandar otra vez un formulario: eso lo haces tú")
                        .to_owned(),
                ),
                Some(p) if p.lista => Contestado::Hecho(Hecho::Hecho),
                Some(_) => {
                    self.abriendo.push((numero, id));
                    continue;
                }
                None => Contestado::No(t!("La página que se ve no se ha abierto").to_owned()),
            };
            self.decir(&AvisoALaApp::Contesta(numero, dicho));
        }
    }

    /// Se mueve el asistente, no la persona: no cuenta como que ella siga por su lado.
    fn mover_pestanas(&mut self, clave: &str, id: u64, que: EnPestana) -> Option<Contestado> {
        let cuantas = self.de(Some(clave)).map_or(0, |v| v.pestanas.len());
        match que {
            EnPestana::Atras if !self.con_id(id).is_some_and(|p| p.estado.atras) => {
                return Some(Contestado::No(t!("No hay una página anterior").to_owned()));
            }
            EnPestana::Atras | EnPestana::Recargar => {
                let mut url = String::new();
                if let Some(p) = self.con_id(id) {
                    (p.lista, p.reenviaba) = (false, false);
                    // De una que no se abrió, lo que se prueba otra vez es lo que se quería abrir.
                    (p.fallo, p.caida) = (None, false);
                    url.clone_from(&p.quiso);
                }
                self.con_pagina(id, |p| {
                    if que == EnPestana::Atras {
                        p.atras_el_asistente();
                    } else {
                        p.abrir_otra_vez(&url);
                    }
                });
                return None;
            }
            EnPestana::Otra | EnPestana::Cerrar if cuantas < 2 => {
                return Some(Contestado::No(t!("No hay otra pestaña").to_owned()));
            }
            EnPestana::Otra | EnPestana::Cerrar => {
                self.soltar_las_asistidas();
                if que == EnPestana::Otra {
                    self.correr(Some(clave), 1);
                } else {
                    self.quitar_pestana(Some(clave), id);
                }
            }
        }
        Some(Contestado::Hecho(Hecho::Hecho))
    }

    pub(super) fn con_pagina(&mut self, id: u64, hacer: impl FnOnce(&Pagina)) {
        if let Some(pagina) = self.con_id(id).and_then(|p| p.pagina.as_ref()) {
            hacer(pagina);
        }
    }

    // --------------------------------------------------------------------------------------------- latir

    /// Una vuelta: lo que han dicho la app y las páginas, y lo que toca por el reloj. Dice si algo ha cambiado.
    pub fn latir(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        let mut cambia = false;
        // Si la primera ventana es la del router, aún no se ha dicho nada.
        if self.presenta && self.ventanas.iter().any(|v| v.guia.is_none()) {
            self.libro.presentado = true;
        }
        while let Some(orden) = self.ordenes.as_ref().and_then(|o| o.try_recv().ok()) {
            self.orden(orden);
            cambia = true;
        }
        if let Some(Err(motivo)) = self.motor.as_ref().and_then(Motor::listo)
            && self.impedido.is_none()
        {
            self.impedir(motivo);
            cambia = true;
        }
        cambia |= self.recoger_sucesos();
        let llegadas = std::mem::take(&mut *self.llegadas.borrow_mut());
        for llegada in llegadas {
            llegada(self);
            cambia = true;
        }
        cambia |= self.portadas.latir();
        self.abrir_lo_pendiente();
        cambia |= self.mirar_tor(ahora, tx);
        self.contar_las_abiertas();
        self.colocar();
        self.latir_router(ahora, tx);
        cambia |= self.lo_del_reloj(ahora, tx);
        self.poner_el_foco(tx);
        self.abrir_ventanas(tx);
        cambia
    }

    /// Una vuelta, y el agua de la página de inicio si es lo que se ve.
    pub fn latir_con_agua(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        /// Cada cuánto se mueve el agua si nadie la mira o nadie toca nada.
        const TRANQUILA: Duration = Duration::from_millis(33);
        let otra = self.ventanas.len() > 1;
        let suyas = self.de_mut(tx.window_key()).map(|v| &mut v.vueltas);
        let mut vueltas = suyas.map(std::mem::take).unwrap_or_default();
        vueltas.vuelta(otra, tx);
        if let Some(v) = self.de_mut(tx.window_key()) {
            v.vueltas = vueltas;
        }
        let mut cambia = self.latir(ahora, tx);
        let se_ve = tx.window_visible()
            && self
                .de(tx.window_key())
                .and_then(Ventana::actual)
                .is_some_and(|p| {
                    p.en_blanco() || p.fallo.is_some() || p.caida || self.impedido.is_some()
                });
        if self.agua.avanzar(ahora, se_ve.then_some(Mar::Calma)) {
            if self.agua.despierto() {
                tx.wake_after(Duration::ZERO);
            } else {
                Reloj::Agua.en(tx, TRANQUILA);
            }
        }
        if se_ve && !self.agua.listos.get() && ahora < 30.0 {
            // Se vuelve a pintar hasta que el dibujo por puntos esté compilado.
            Reloj::Compilando.en(tx, Duration::from_millis(250));
            cambia = true;
        }
        cambia | crate::vista::tinta::latir()
    }

    fn lo_del_reloj(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        let mut cambia = false;
        for v in &mut self.ventanas {
            let Some(aviso) = &mut v.aviso else { continue };
            let hasta = *aviso.hasta.get_or_insert(ahora + DURA);
            if ahora >= hasta {
                v.aviso = None;
                cambia = true;
            } else {
                tx.wake_at(hasta);
            }
        }
        cambia |= self.mirar_la_escritura();
        if !self.entradas.is_empty() {
            self.contar_las_dejadas();
        }
        self.mirar_los_turnos(ahora, tx);
        if self.libro != self.guardado {
            let desde = *self.cambiado.get_or_insert(ahora);
            if ahora - desde >= REPOSO && self.escritura.is_some() {
                // La de antes aún no ha acabado: dos a la vez podrían llegar cambiadas de orden.
                tx.wake_at(ahora + REPOSO);
            } else if ahora - desde >= REPOSO {
                self.guardar_aparte();
            } else {
                tx.wake_at(desde + REPOSO);
            }
        }
        // Solo la que se mira, y solo si se está mirando.
        if tx.window_visible() {
            let toca: Vec<u64> = self
                .ventanas
                .iter_mut()
                .filter_map(Ventana::actual_mut)
                .filter(|p| p.pagina.is_some() && !p.en_blanco() && p.estado.progreso.is_none())
                .filter_map(|p| {
                    let ya = ahora - p.mirada >= MIRAR;
                    if ya {
                        p.mirada = ahora;
                    }
                    ya.then_some(p.id)
                })
                .collect();
            for id in toca {
                self.mirar(id);
            }
            if self
                .ventanas
                .iter()
                .any(|v| v.actual().is_some_and(|p| p.pagina.is_some()))
            {
                tx.wake_at(ahora + MIRAR);
            }
        }
        cambia
    }

    /// Escribe ya lo que se recuerda, sin esperar a que esté: el navegador se va, y eso no depende del disco.
    pub fn guardar(&mut self) {
        self.guardar_aparte();
    }

    /// Espera a que acabe lo que se esté escribiendo, pero no más de `tope`. Dice si ha acabado.
    pub fn esperar_a_escribir(&mut self, tope: Duration) -> bool {
        let hasta = std::time::Instant::now() + tope;
        while self.escritura.as_ref().is_some_and(|h| !h.is_finished()) {
            if std::time::Instant::now() >= hasta {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.mirar_la_escritura();
        true
    }

    /// Lo que se esté escribiendo, para que lo espere otro hilo.
    pub fn escribiendo(&mut self) -> Option<JoinHandle<Result<(), String>>> {
        self.escritura.take()
    }

    /// Lo escribe en otro hilo: con años de historial y el disco ocupado, la ventana se pararía. Si hay otra a medias va
    /// detrás de ella: dos a la vez podrían llegar cambiadas de orden.
    fn guardar_aparte(&mut self) {
        self.cambiado = None;
        if self.libro == self.guardado {
            return;
        }
        // Si falla, se deja para el próximo cambio: repetirlo cada segundo no lo arregla.
        self.guardado = self.libro.clone();
        let Some(carpeta) = self.carpeta.clone() else {
            return;
        };
        let (libro, despertador) = (self.libro.clone(), self.despertador.clone());
        let antes = self.escritura.take();
        self.escritura = Some(std::thread::spawn(move || {
            // Si aquella ha fallado no importa: esta lleva lo mismo y lo de después.
            let _ = antes.map(JoinHandle::join);
            let fin = libro.guardar(&carpeta);
            if let Some(despertar) = despertador {
                despertar();
            }
            fin
        }));
    }

    /// Recoge cómo ha acabado la escritura, si ha acabado. Dice si hay algo que contar.
    fn mirar_la_escritura(&mut self) -> bool {
        let Some(hilo) = self.escritura.take_if(|hilo| hilo.is_finished()) else {
            return false;
        };
        let motivo = match hilo.join() {
            Ok(Ok(())) => return false,
            Ok(Err(motivo)) => motivo,
            Err(_) => t!("algo ha fallado al escribirlo en el disco").to_owned(),
        };
        if let Some(v) = self.ventanas.first_mut() {
            v.avisar(Tono::Mal, tf!("El historial no se ha guardado: {motivo}"));
        }
        true
    }

    fn poner_el_foco(&mut self, tx: &mut Tx) {
        let clave = tx.window_key().map(str::to_owned);
        let Some(v) = self.de_mut(clave.as_deref()) else {
            return;
        };
        let elegida = v.actual().map(|p| p.id);
        if v.mostrada != elegida {
            v.mostrada = elegida;
            if let Some(id) = elegida {
                tx.scroll_into_view_in(TIRA, format!("pestana-{id}"));
            }
        }
        match v.foco.take() {
            Some(Foco::Barra) => tx.focus("direccion", false),
            Some(Foco::Buscar) => tx.focus("buscar-en-la-pagina", false),
            Some(Foco::Pagina) => {
                let lista = v
                    .actual()
                    .filter(|p| p.hueco.in_window())
                    .and_then(|p| p.pagina.as_ref());
                match lista {
                    Some(pagina) => pagina.enfocar(),
                    // Aún no está en la ventana: se vuelve a intentar.
                    None if v.actual().is_some_and(|p| p.pagina.is_some()) => {
                        v.foco = Some(Foco::Pagina);
                    }
                    None => {}
                }
            }
            None => {}
        }
    }

    pub fn a_la_barra(&mut self, clave: Option<&str>) {
        if let Some(v) = self.de_mut(clave) {
            v.foco = Some(Foco::Barra);
        }
    }

    fn abrir_ventanas(&mut self, tx: &mut Tx) {
        for (i, v) in self.ventanas.iter_mut().enumerate() {
            if std::mem::take(&mut v.por_abrir) {
                v.asa =
                    Some(tx.open_shared_window(super::ventana(&v.clave, v.privada.is_some(), i)));
            }
        }
    }

    /// Con qué se trae delante la primera ventana.
    pub fn recordar_asa(&mut self, asa: WindowHandle) {
        if let Some(v) = self.ventanas.first_mut() {
            v.asa = Some(asa);
        }
    }
}

/// La tira de pestañas.
pub const TIRA: &str = "tira";
/// Lo que se propone como mucho al escribir.
const PROPUESTAS: usize = 6;

fn servidor(url: &str) -> Option<String> {
    let resto = url.split_once("://")?.1;
    let servidor = resto.split(['/', '?', '#']).next()?;
    let servidor = servidor.rsplit('@').next()?.split(':').next()?;
    (!servidor.is_empty()).then(|| servidor.to_ascii_lowercase())
}

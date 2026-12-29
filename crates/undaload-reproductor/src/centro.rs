//! Lo que se ve u oye, en el Centro de control, la pantalla bloqueada y las teclas multimedia.
//!
//! macOS entrega esas órdenes a la última app que ha dicho qué suena. [`Centro`] lo dice mientras
//! exista; al soltarlo no queda nada puesto y las teclas vuelven a quien las tuviera.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::Arc;

use rune_objc::foundation::{NSMutableDictionary, NSNumber, NSString};
use rune_objc::{AnyObject, CGSize, RcBlock, Retained, class, msg_send};

/// Segundos de las órdenes de saltar que se ofrecen.
pub const SALTO: f64 = 10.0;

/// Lado con el que se ofrece la carátula. Quien la pide la ajusta a su sitio.
const LADO: f64 = 600.0;

const MARCO: &CStr = c"/System/Library/Frameworks/MediaPlayer.framework/MediaPlayer";
/// `MPRemoteCommandHandlerStatusSuccess`.
const HECHO: isize = 0;

/// Lo que se pide desde fuera de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mando {
    /// Sigue.
    Seguir,
    /// Pausa.
    Pausar,
    /// Una cosa o la otra, según esté.
    Alternar,
    /// Adelanta esos segundos, o retrocede si son negativos.
    Saltar(f64),
    /// Va a un segundo.
    Ir(f64),
    /// Pasa al siguiente.
    Siguiente,
    /// Vuelve al anterior.
    Anterior,
}

/// Lo que se cuenta.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Puesto {
    /// Qué es.
    pub titulo: String,
    /// De quién es, si es música o un audiolibro.
    pub artista: Option<String>,
    /// De qué disco o de qué libro.
    pub album: Option<String>,
    /// Su carátula: un archivo que ha escrito esta app. El sistema la decodifica en este proceso, así que
    /// nunca puede ser la que traía lo que se abre.
    pub caratula: Option<PathBuf>,
    /// Cuánto dura, si se sabe.
    pub duracion: Option<f64>,
    /// Por dónde va.
    pub segundo: f64,
    /// Avanza: ni en pausa, ni esperando datos.
    pub en_marcha: bool,
    /// A cuántas veces su velocidad.
    pub velocidad: f64,
    /// Es solo sonido.
    pub de_audio: bool,
    /// Hay otro detrás al que pasar.
    pub con_siguiente: bool,
    /// Hay otro delante al que volver.
    pub con_anterior: bool,
    /// Ofrece saltar unos segundos. macOS enseña o esto o las otras dos, y en una canción se espera pasar de una a
    /// otra.
    pub con_saltos: bool,
}

unsafe extern "C" {
    fn dlopen(ruta: *const c_char, modo: c_int) -> *mut c_void;
    fn dlsym(asa: *mut c_void, nombre: *const c_char) -> *mut c_void;
}

type Orden = Retained<AnyObject>;

/// La ficha de lo que suena. Se usa solo desde el hilo de la interfaz.
pub struct Centro {
    /// `MPNowPlayingInfoCenter`.
    ficha: Retained<AnyObject>,
    /// Cada orden con lo que hay que devolver para dejar de atenderla.
    atendidas: Vec<(Orden, Retained<AnyObject>)>,
    siguiente: Orden,
    anterior: Orden,
    saltos: Vec<Orden>,
    /// La última carátula, para no leerla cada vez.
    lamina: std::cell::RefCell<Option<(PathBuf, Retained<AnyObject>)>>,
    claves: Claves,
}

impl std::fmt::Debug for Centro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Centro").finish_non_exhaustive()
    }
}

/// Nombres de los campos, que los da el propio marco.
struct Claves {
    titulo: Retained<AnyObject>,
    artista: Retained<AnyObject>,
    album: Retained<AnyObject>,
    caratula: Retained<AnyObject>,
    duracion: Retained<AnyObject>,
    segundo: Retained<AnyObject>,
    ritmo: Retained<AnyObject>,
    clase: Retained<AnyObject>,
}

impl Claves {
    /// SAFETY: `marco` tiene que ser MediaPlayer, abierto con `dlopen`.
    unsafe fn leer(marco: *mut c_void) -> Option<Self> {
        let clave = |nombre: &CStr| {
            // SAFETY: son constantes `NSString *` que el marco exporta con ese nombre y que duran
            // lo que el proceso.
            unsafe {
                let sitio = dlsym(marco, nombre.as_ptr()).cast::<*mut AnyObject>();
                Retained::retain_raw(*sitio.as_ref()?)
            }
        };
        Some(Self {
            titulo: clave(c"MPMediaItemPropertyTitle")?,
            artista: clave(c"MPMediaItemPropertyArtist")?,
            album: clave(c"MPMediaItemPropertyAlbumTitle")?,
            caratula: clave(c"MPMediaItemPropertyArtwork")?,
            duracion: clave(c"MPMediaItemPropertyPlaybackDuration")?,
            segundo: clave(c"MPNowPlayingInfoPropertyElapsedPlaybackTime")?,
            ritmo: clave(c"MPNowPlayingInfoPropertyPlaybackRate")?,
            clase: clave(c"MPNowPlayingInfoPropertyMediaType")?,
        })
    }
}

impl Centro {
    /// Empieza a atender las teclas. `al_pulsar` puede llegar desde cualquier hilo.
    ///
    /// # Errors
    /// Si el sistema no lo ofrece.
    pub fn nuevo(al_pulsar: impl Fn(Mando) + Send + Sync + 'static) -> Result<Self, String> {
        const RTLD_LAZY: c_int = 1;
        let falta = || "este Mac no ofrece el Centro de control".to_owned();
        // SAFETY: es una ruta del sistema terminada en cero; abrirlo dos veces no hace nada.
        let marco = unsafe { dlopen(MARCO.as_ptr(), RTLD_LAZY) };
        if marco.is_null() {
            return Err(falta());
        }
        // SAFETY: `marco` es MediaPlayer y no se cierra nunca. Los dos centros son objetos únicos
        // del sistema, y los mensajes, los de sus clases; lo que puede ser nulo se comprueba.
        unsafe {
            let claves = Claves::leer(marco).ok_or_else(falta)?;
            let ficha =
                Retained::retain_raw(msg_send![class!(MPNowPlayingInfoCenter), defaultCenter])
                    .ok_or_else(falta)?;
            let ordenes: Retained<AnyObject> = Retained::retain_raw(msg_send![
                class!(MPRemoteCommandCenter),
                sharedCommandCenter
            ])
            .ok_or_else(falta)?;
            let al_pulsar: Arc<dyn Fn(Mando) + Send + Sync> = Arc::new(al_pulsar);
            let mut atendidas = Vec::new();
            let mut atender = |cruda: *mut AnyObject, mando: fn(*mut AnyObject) -> Mando| {
                let orden = Retained::retain_raw(cruda)?;
                let avisar = al_pulsar.clone();
                let bloque = RcBlock::new(move |suceso: *mut AnyObject| -> isize {
                    avisar(mando(suceso));
                    HECHO
                });
                let ficha: *mut AnyObject =
                    msg_send![&*orden, addTargetWithHandler: bloque.as_ptr()];
                atendidas.push((orden.clone(), Retained::retain_raw(ficha)?));
                let () = msg_send![&*orden, setEnabled: true];
                Some(orden)
            };
            atender(msg_send![&*ordenes, playCommand], |_| Mando::Seguir);
            atender(msg_send![&*ordenes, pauseCommand], |_| Mando::Pausar);
            atender(msg_send![&*ordenes, togglePlayPauseCommand], |_| {
                Mando::Alternar
            });
            let adelante = atender(msg_send![&*ordenes, skipForwardCommand], |_| {
                Mando::Saltar(SALTO)
            });
            let atras = atender(msg_send![&*ordenes, skipBackwardCommand], |_| {
                Mando::Saltar(-SALTO)
            });
            atender(
                msg_send![&*ordenes, changePlaybackPositionCommand],
                |suceso| {
                    // SAFETY: a esta orden le llega un `MPChangePlaybackPositionCommandEvent` vivo.
                    Mando::Ir(msg_send![suceso, positionTime])
                },
            );
            let siguiente = atender(msg_send![&*ordenes, nextTrackCommand], |_| Mando::Siguiente)
                .ok_or_else(falta)?;
            let anterior = atender(msg_send![&*ordenes, previousTrackCommand], |_| {
                Mando::Anterior
            })
            .ok_or_else(falta)?;
            let diez = NSNumber::new_f64(SALTO);
            let saltos: *mut AnyObject =
                msg_send![class!(NSArray), arrayWithObject: diez.as_objc_ptr()];
            let de_saltar: Vec<Orden> = [adelante, atras].into_iter().flatten().collect();
            for orden in &de_saltar {
                let () = msg_send![&**orden, setPreferredIntervals: saltos];
            }
            Ok(Self {
                ficha,
                atendidas,
                siguiente,
                anterior,
                saltos: de_saltar,
                lamina: std::cell::RefCell::default(),
                claves,
            })
        }
    }

    /// La carátula como la quiere el sistema. `None` si el archivo no está o no es una imagen.
    fn lamina(&self, ruta: &std::path::Path) -> Option<Retained<AnyObject>> {
        if let Some((_, l)) = self.lamina.borrow().as_ref().filter(|(r, _)| r == ruta) {
            return Some(l.clone());
        }
        let camino = NSString::from_str(ruta.to_str()?);
        // SAFETY: `alloc` e `init…` devuelven un objeto propio o nulo, y se comprueba. El bloque se queda la imagen,
        // que no cambia y se puede leer desde cualquier hilo, y lo copia quien lo recibe.
        let hecha: Retained<AnyObject> = unsafe {
            let sitio: *mut AnyObject = msg_send![class!(NSImage), alloc];
            let imagen: Retained<AnyObject> = Retained::from_retained(
                msg_send![sitio, initWithContentsOfFile: camino.as_objc_ptr().cast_mut()],
            )?;
            let bloque = RcBlock::new(move |_: CGSize| -> *mut AnyObject { imagen.as_ptr() });
            let sitio: *mut AnyObject = msg_send![class!(MPMediaItemArtwork), alloc];
            let lado = CGSize {
                width: LADO,
                height: LADO,
            };
            Retained::from_retained(
                msg_send![sitio, initWithBoundsSize: lado, requestHandler: bloque.as_ptr()],
            )?
        };
        *self.lamina.borrow_mut() = Some((ruta.to_owned(), hecha.clone()));
        Some(hecha)
    }

    /// Cuenta qué se ve y por dónde va. Entre una vez y otra, macOS calcula el segundo solo.
    pub fn contar(&self, p: &Puesto) {
        // SAFETY: el diccionario y sus valores viven durante las llamadas y quien los recibe se
        // queda su propia referencia; los mensajes son los de NSMutableDictionary,
        // MPNowPlayingInfoCenter y MPRemoteCommand.
        unsafe {
            let datos = NSMutableDictionary::with_capacity(8);
            let poner = |clave: &AnyObject, valor: *mut AnyObject| {
                let () = msg_send![datos.as_objc_ptr(), setObject: valor, forKey: clave];
            };
            let titulo = NSString::from_str(&p.titulo);
            poner(&self.claves.titulo, titulo.as_objc_ptr().cast_mut());
            for (clave, dicho) in [
                (&self.claves.artista, &p.artista),
                (&self.claves.album, &p.album),
            ] {
                if let Some(dicho) = dicho {
                    let dicho = NSString::from_str(dicho);
                    poner(clave, dicho.as_objc_ptr().cast_mut());
                }
            }
            if let Some(lamina) = p.caratula.as_deref().and_then(|r| self.lamina(r)) {
                poner(&self.claves.caratula, lamina.as_ptr());
            }
            let numero = |clave: &AnyObject, n: f64| {
                poner(clave, NSNumber::new_f64(n).as_objc_ptr());
            };
            if let Some(dura) = p.duracion.filter(|d| d.is_finite()) {
                numero(&self.claves.duracion, dura);
            }
            numero(&self.claves.segundo, p.segundo.max(0.0));
            numero(
                &self.claves.ritmo,
                if p.en_marcha { p.velocidad } else { 0.0 },
            );
            // `MPNowPlayingInfoMediaType`: audio o vídeo.
            numero(&self.claves.clase, if p.de_audio { 1.0 } else { 2.0 });
            let () = msg_send![&*self.ficha, setNowPlayingInfo: datos.as_objc_ptr()];
            // `MPNowPlayingPlaybackState`: en marcha o en pausa. En el Mac no lo deduce.
            let estado: usize = if p.en_marcha { 1 } else { 2 };
            let () = msg_send![&*self.ficha, setPlaybackState: estado];
            let () = msg_send![&*self.siguiente, setEnabled: p.con_siguiente];
            let () = msg_send![&*self.anterior, setEnabled: p.con_anterior];
            for orden in &self.saltos {
                let () = msg_send![&**orden, setEnabled: p.con_saltos];
            }
        }
    }
}

impl Drop for Centro {
    fn drop(&mut self) {
        let nada: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: son los objetos y las fichas que dio el sistema en `nuevo`; la información admite
        // nulo, y tres es `MPNowPlayingPlaybackStateStopped`.
        unsafe {
            for (orden, ficha) in &self.atendidas {
                let () = msg_send![&**orden, removeTarget: ficha.as_ptr()];
                let () = msg_send![&**orden, setEnabled: false];
            }
            let () = msg_send![&*self.ficha, setNowPlayingInfo: nada];
            let () = msg_send![&*self.ficha, setPlaybackState: 3_usize];
        }
    }
}

//! El proceso que lee. Es este mismo programa arrancado con un argumento, dentro de una caja de arena: un
//! archivo preparado para romper a quien lo abre se queda aquí, sin tus archivos, sin Internet y sin poder
//! escribir ni lanzar nada.

mod analisis;
mod casillas;
mod comprimido;
mod documento;
mod envoltura;
mod ficha;
mod firmas;
mod formulario;
mod guardar;
mod imagen;
mod lamina;
mod lectura;
pub(crate) mod mapa;
mod midi;
mod muestra;
mod musica;
mod numeros;
mod papel;
mod pasar;
mod pdf;
mod retoque;
pub(crate) mod sistema;
mod svg;
mod word;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fs::File;
use std::os::fd::AsFd as _;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock};

use rune_objc::app_kit::{NSApplication, NSApplicationActivationPolicy};
use rune_objc::autoreleasepool;

use crate::canal;
use crate::mensajes::{Aviso, Fallo, Orden, Que};
use documento::Documento;
use lamina::Superficie;

/// Argumento con el que se arranca. Detrás va la memoria que puede gastar, en bytes.
pub(crate) const ARGUMENTO: &str = "--taller";
/// Trabajos a la vez: la página que se mira y las que vienen.
const MANOS: usize = 3;

/// ¿Le han pedido a este proceso alguno de los oficios de [`atender`]?
#[must_use]
pub fn le_toca() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| {
        [
            ARGUMENTO,
            crate::previa::ARGUMENTO,
            crate::remiendo::ARGUMENTO,
            crate::lector::ARGUMENTO,
            crate::ojos::ARGUMENTO,
        ]
        .iter()
        .any(|suyo| a == *suyo)
    })
}

/// Si a este proceso le toca hacer de taller, lo hace y devuelve con qué código salir. Va lo primero en
/// `main`, antes de que exista ninguna ventana.
#[must_use]
pub fn atender() -> Option<i32> {
    if let Some(codigo) = crate::lector::atender().or_else(crate::ojos::atender) {
        return Some(codigo);
    }
    let mut argumentos = std::env::args().skip(1);
    let oficio = argumentos.next()?;
    if [
        crate::previa::ARGUMENTO,
        crate::remiendo::ARGUMENTO,
        ARGUMENTO,
    ]
    .contains(&oficio.as_str())
    {
        undaload_sistema::callado::morir_callado();
    }
    if oficio == crate::previa::ARGUMENTO {
        sin_icono_en_el_dock();
        return crate::previa::atender(argumentos).or(Some(1));
    }
    if oficio == crate::remiendo::ARGUMENTO {
        sin_icono_en_el_dock();
        return crate::remiendo::atender(argumentos).or(Some(1));
    }
    if oficio != ARGUMENTO {
        return None;
    }
    // Sin su número no hay trabajo, y seguir abriría la ventana de la app.
    let Some(memoria) = argumentos.next().and_then(|n| n.parse().ok()) else {
        eprintln!("{ARGUMENTO} va seguido de la memoria que puede gastar, en bytes");
        return Some(2);
    };
    undaload_idioma::poner_el_del_entorno();
    sin_icono_en_el_dock();
    Some(match trabajar(memoria) {
        Ok(()) => 0,
        Err(_) => 1,
    })
}

/// Este proceso va dentro del paquete de la app: sin decirlo, macOS lo da de alta como otra app más.
fn sin_icono_en_el_dock() {
    // SAFETY: `atender` es lo primero de `main`, así que este es el hilo principal.
    let app = unsafe { NSApplication::shared_application() };
    let _ = app.set_activation_policy(NSApplicationActivationPolicy::Prohibited);
}

/// Deja a un trabajo a medias cuando ya no hace falta.
#[derive(Clone, Default)]
pub(crate) struct Paro(Arc<AtomicBool>);

impl Paro {
    fn parar(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// # Errors
    /// [`Fallo::Cancelado`] si ya no hace falta.
    fn seguir(&self) -> Result<(), Fallo> {
        if self.0.load(Ordering::Relaxed) {
            Err(Fallo::Cancelado)
        } else {
            Ok(())
        }
    }
}

struct Trabajo {
    id: u64,
    doc: u32,
    a_solas: bool,
    que: Que,
    destino: Option<File>,
    paro: Paro,
}

/// Lo que viene con un documento.
pub(crate) enum Segundo {
    Nada,
    /// Un archivo vacío en el que dejar lo que se va descomprimiendo, o el PDF que sale de este.
    Prestado(File),
    /// Otros de los que este necesita algo, y cómo se llaman.
    Vecinos(Vec<(File, String)>),
}

/// Lo abierto, o por qué no se ha podido.
type Abierto = Arc<Mutex<Apertura>>;

enum Apertura {
    Pendiente(File, Segundo, String),
    Lista(Result<Arc<Documento>, Fallo>),
    /// No se ha podido, y por qué. Aún se puede contar lo que lleva.
    Rota(Fallo, File),
    /// Un PDF a la espera de su contraseña.
    ConClave(File, String),
}

#[derive(Default)]
struct Mesa {
    /// Lo más urgente primero y, a igualdad, lo que se pidió antes.
    cola: BinaryHeap<(Reverse<u8>, Reverse<u64>)>,
    trabajos: HashMap<u64, Trabajo>,
    /// Los que están en marcha.
    en_marcha: HashMap<u64, Paro>,
    docs: HashMap<u32, Abierto>,
    cerrado: bool,
}

struct Taller {
    canal: UnixStream,
    /// Los avisos salen de uno en uno.
    habla: Mutex<()>,
    mesa: Mutex<Mesa>,
    hay: Condvar,
    /// El sospechoso de tumbar al anterior trabaja con esto cerrado para los demás.
    turno: RwLock<()>,
    /// Láminas que la app aún no ha cogido.
    entregadas: Mutex<HashMap<u32, Superficie>>,
    memoria: usize,
}

fn trabajar(memoria: usize) -> std::io::Result<()> {
    // Un lector que se rinde a la mitad dejaría esperando a quien pidió. Se acaba el proceso, que es lo que la app
    // sabe tratar: arranca otro y, si vuelve a pasar, falla solo ese archivo.
    std::panic::set_hook(Box::new(|_| {
        // SAFETY: acaba el proceso en el acto, sin pasar por nada nuestro.
        unsafe { libc::_exit(101) }
    }));
    let canal = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    // SAFETY: es la primera cosa que hace el proceso con textos, y aún no hay más hilos. Sin esto
    // libarchive no sabe leer nombres con tildes.
    unsafe { libc::setlocale(libc::LC_CTYPE, c"es_ES.UTF-8".as_ptr()) };
    let taller = Arc::new(Taller {
        canal,
        habla: Mutex::default(),
        mesa: Mutex::default(),
        hay: Condvar::new(),
        turno: RwLock::default(),
        entregadas: Mutex::default(),
        memoria,
    });
    for _ in 0..MANOS {
        let taller = Arc::clone(&taller);
        std::thread::Builder::new()
            // Los decodificadores ajenos gastan mucha pila.
            .stack_size(8 << 20)
            .spawn(move || taller.mano())?;
    }
    // Al cerrarse el otro lado se acaba todo.
    while let Ok((orden, _, archivos)) = canal::recibir::<Orden>(&taller.canal, 0) {
        taller.ordenar(orden, archivos);
    }
    taller.mesa().cerrado = true;
    taller.hay.notify_all();
    Ok(())
}

impl Taller {
    fn mesa(&self) -> MutexGuard<'_, Mesa> {
        self.mesa.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ordenar(&self, orden: Orden, archivos: Vec<File>) {
        let mut archivos = archivos.into_iter();
        let mut mesa = self.mesa();
        match orden {
            Orden::Abrir {
                doc,
                nombre,
                vecinos,
            } => {
                let Some(archivo) = archivos.next() else {
                    return;
                };
                let segundo = if vecinos.is_empty() {
                    archivos.next().map_or(Segundo::Nada, Segundo::Prestado)
                } else {
                    Segundo::Vecinos(archivos.zip(vecinos).collect())
                };
                let suyo = Apertura::Pendiente(archivo, segundo, nombre);
                mesa.docs.insert(doc, Arc::new(Mutex::new(suyo)));
            }
            Orden::Cerrar { doc } => {
                mesa.docs.remove(&doc);
            }
            Orden::Hacer {
                id,
                doc,
                urgencia,
                a_solas,
                que,
            } => {
                mesa.cola.push((Reverse(urgencia), Reverse(id)));
                mesa.trabajos.insert(
                    id,
                    Trabajo {
                        id,
                        doc,
                        a_solas,
                        que,
                        destino: archivos.next(),
                        paro: Paro::default(),
                    },
                );
                self.hay.notify_one();
            }
            Orden::Cancelar { id } => {
                // Su sitio en la cola se queda, y al llegarle el turno no hay nada que hacer.
                mesa.trabajos.remove(&id);
                if let Some(paro) = mesa.en_marcha.get(&id) {
                    paro.parar();
                }
            }
            Orden::Soltar { numero } => {
                self.entregadas
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&numero);
            }
        }
    }

    fn mano(&self) {
        loop {
            let (trabajo, doc) = {
                let mut mesa = self
                    .hay
                    .wait_while(self.mesa(), |m| m.cola.is_empty() && !m.cerrado)
                    .unwrap_or_else(PoisonError::into_inner);
                if mesa.cerrado {
                    return;
                }
                let Some((_, Reverse(id))) = mesa.cola.pop() else {
                    continue;
                };
                let Some(trabajo) = mesa.trabajos.remove(&id) else {
                    continue;
                };
                mesa.en_marcha.insert(id, trabajo.paro.clone());
                let doc = mesa.docs.get(&trabajo.doc).cloned();
                (trabajo, doc)
            };
            autoreleasepool(|| self.hacer(&trabajo, doc.as_ref()));
            self.mesa().en_marcha.remove(&trabajo.id);
        }
    }

    fn hacer(&self, trabajo: &Trabajo, doc: Option<&Abierto>) {
        let id = trabajo.id;
        let solo = trabajo
            .a_solas
            .then(|| self.turno.write().unwrap_or_else(PoisonError::into_inner));
        let junto = solo
            .is_none()
            .then(|| self.turno.read().unwrap_or_else(PoisonError::into_inner));
        self.contar(&Aviso::Empieza { id }, &[]);
        let hecho = doc
            .ok_or(Fallo::NoEsta)
            .and_then(|d| match &trabajo.que {
                Que::Clave(clave) => self.abierto(d, Some(clave)),
                Que::LoDeDentro | Que::Previa { .. } | Que::Cartel { .. } | Que::Tocar { .. } => {
                    self.como_este(d)
                }
                _ => self.abierto(d, None),
            })
            .and_then(|d| d.hacer(&trabajo.que, trabajo.destino.as_ref(), &trabajo.paro));
        drop((solo, junto));
        let (obra, detras) = match hecho {
            Ok((obra, detras, hoja)) => {
                if let Some(hoja) = hoja {
                    self.entregadas
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(hoja.numero(), hoja);
                }
                (Ok(obra), detras)
            }
            Err(e) => (Err(e), Vec::new()),
        };
        self.contar(&Aviso::Hecho { id, obra }, &detras);
    }

    /// Abierto o, si no se puede, tal cual: de lo dañado también se dice algo.
    fn como_este(&self, doc: &Abierto) -> Result<Arc<Documento>, Fallo> {
        self.abierto(doc, None).or_else(|fallo| {
            let suyo = doc.lock().unwrap_or_else(PoisonError::into_inner);
            let (Apertura::Rota(_, archivo) | Apertura::ConClave(archivo, _)) = &*suyo else {
                return Err(fallo);
            };
            let archivo = archivo.try_clone().map_err(|_| fallo)?;
            Ok(Arc::new(Documento::crudo(archivo, self.memoria / 3)))
        })
    }

    /// Abre un documento la primera vez que se le pide algo.
    fn abierto(&self, doc: &Abierto, clave: Option<&str>) -> Result<Arc<Documento>, Fallo> {
        let mut suyo = doc.lock().unwrap_or_else(PoisonError::into_inner);
        match &*suyo {
            Apertura::Lista(ya) => return ya.clone(),
            Apertura::Rota(fallo, _) => return Err(fallo.clone()),
            Apertura::Pendiente(..) | Apertura::ConClave(..) => {}
        }
        let antes = std::mem::replace(&mut *suyo, Apertura::Lista(Err(Fallo::LoTumba)));
        let (archivo, segundo, nombre) = match antes {
            Apertura::Pendiente(archivo, segundo, nombre) => (archivo, segundo, nombre),
            Apertura::ConClave(archivo, nombre) => {
                if clave.is_none() {
                    *suyo = Apertura::ConClave(archivo, nombre);
                    return Err(Fallo::ConClave);
                }
                (archivo, Segundo::Nada, nombre)
            }
            Apertura::Lista(_) | Apertura::Rota(..) => return Err(Fallo::LoTumba),
        };
        let otra_vez = archivo.try_clone();
        let abierto = Documento::abrir(
            archivo,
            segundo,
            self.memoria / 3,
            clave.unwrap_or_default(),
            &nombre,
        )
        .map(Arc::new);
        *suyo = match (&abierto, otra_vez) {
            (Err(Fallo::ConClave), Ok(archivo)) => Apertura::ConClave(archivo, nombre),
            (Err(fallo), Ok(archivo)) => Apertura::Rota(fallo.clone(), archivo),
            _ => Apertura::Lista(abierto.clone()),
        };
        abierto
    }

    fn contar(&self, aviso: &Aviso, detras: &[u8]) {
        let _turno = self.habla.lock().unwrap_or_else(PoisonError::into_inner);
        if canal::enviar(&self.canal, aviso, detras, &[]).is_err() {
            // Ya no hay nadie al otro lado.
            std::process::exit(0);
        }
    }
}

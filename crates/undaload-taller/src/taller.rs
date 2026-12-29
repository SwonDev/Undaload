//! El lado de la app: arranca el taller, le pide cosas y lo vigila.
use undaload_etiquetas::{Cambios, Etiquetas};

use std::collections::BTreeMap;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use undaload_lectura::escribir::Envase;
use undaload_lectura::malla::Mirada3d;
use undaload_lectura::zim::{Articulo, Titulo};
use undaload_lectura::{Lectura, ParteLarga};
use undaload_melodia::Cartel;
use undaload_sistema::caja::{Caja, Permisos};

use crate::canal;
use crate::lamina::Lamina;
use crate::mensajes::{
    Aviso, DatosMalla, DatosPdf, Detalle, Envoltura, Fallo, FichaComic, Guardar, Indice,
    MAX_ENTRADA, MAX_TITULOS, MarcaPdf, Medida, Mirada, Muestra, Obra, Orden, PaginaPdf, Pintar,
    Que, Rellenos, Sentido,
};
use crate::oficio::ARGUMENTO;

/// Cada cuánto se mira cómo va lo que está en marcha.
const VISTAZO: Duration = Duration::from_millis(100);
/// Veces que se intenta algo que tumba al taller.
const GOLPES: u8 = 2;
/// Veces seguidas que se arranca sin que llegue a acabar nada.
const CAIDAS: u8 = 4;
/// Sin nada abierto ni pedido, el proceso se cierra.
const QUIETO: Duration = Duration::from_secs(20);

/// Con qué se arranca el proceso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lanzador {
    /// Un programa que llama a [`crate::atender`] nada más empezar: este mismo.
    pub programa: PathBuf,
}

impl Lanzador {
    /// Este mismo programa.
    ///
    /// # Errors
    /// Si el sistema no dice cuál es.
    pub fn este() -> std::io::Result<Self> {
        Ok(Self {
            programa: std::env::current_exe()?,
        })
    }
}

/// Hasta dónde se le deja llegar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limites {
    /// Bytes de memoria.
    pub memoria: u64,
    /// Lo que puede tardar cada cosa desde que se empieza.
    pub plazo: Duration,
    /// Cede el procesador a lo que esté usando la persona: para miniaturas.
    pub de_fondo: bool,
}

impl Default for Limites {
    fn default() -> Self {
        /// Con menos no cabe una foto de 200 megapíxeles.
        const SUELO: u64 = 1536 << 20;
        const TECHO: u64 = 4 << 30;
        Self {
            memoria: (memoria_del_mac() / 6).clamp(SUELO, TECHO),
            plazo: Duration::from_secs(20),
            de_fondo: false,
        }
    }
}

fn memoria_del_mac() -> u64 {
    let (mut tiene, mut mide) = (0_u64, size_of::<u64>());
    // SAFETY: el nombre acaba en cero y se escribe en variables locales del tamaño que se dice.
    let fin = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut tiene).cast(),
            &raw mut mide,
            std::ptr::null_mut(),
            0,
        )
    };
    if fin == 0 { tiene } else { 0 }
}

/// Lo que ocupa de verdad un proceso.
pub(crate) fn ocupa(pid: libc::pid_t) -> Option<u64> {
    // SAFETY: todo a cero vale, y la versión pedida es la de la estructura.
    unsafe {
        let mut datos: libc::rusage_info_v4 = std::mem::zeroed();
        let fin = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut datos).cast());
        (fin == 0).then_some(datos.ri_phys_footprint)
    }
}

/// Cuánta prisa corre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgencia {
    /// Se está mirando.
    Ya,
    /// Es lo siguiente.
    Pronto,
    /// Cuando se pueda.
    DeFondo,
}

/// Lo que llega de un trabajo: qué es, lo que lleva detrás y los píxeles.
type Hecho = (Obra, Vec<u8>, Option<Lamina>);
type Resultado = Result<Hecho, Fallo>;

struct Encargo {
    doc: u32,
    urgencia: Urgencia,
    que: Que,
    destino: Option<Arc<File>>,
    responder: Sender<Resultado>,
    /// Veces que lo ha tumbado.
    golpes: u8,
    empezado: Option<Instant>,
}

struct Vivo {
    proceso: Child,
    ordenes: Sender<(Orden, Vec<Arc<File>>)>,
    generacion: u64,
}

/// Otros archivos que puede llevar al lado el que se abre.
pub const VECINOS: usize = crate::canal::ARCHIVOS - 1;

/// Cómo se llama un archivo, cómo sus vecinos, y con qué se leen.
type Abierto = (String, Vec<String>, Vec<Arc<File>>);

#[derive(Default)]
struct Estado {
    vivo: Option<Vivo>,
    generacion: u64,
    ultimo: u64,
    docs: BTreeMap<u32, Abierto>,
    encargos: BTreeMap<u64, Encargo>,
    /// Se está arrancando en otro hilo.
    arrancando: bool,
    /// Veces que se ha caído desde lo último que acabó.
    caidas: u8,
    /// Desde cuándo no hay nada que hacer.
    quieto: Option<Instant>,
}

struct Dentro {
    lanzador: Lanzador,
    limites: Limites,
    estado: Mutex<Estado>,
    cambio: Condvar,
}

/// Un proceso que lee lo que se le da. Se puede tener uno por visor, y otro para miniaturas: lo que tumbe a
/// uno no toca al otro. Arranca con el primer encargo y se cierra al soltarlo.
#[derive(Clone)]
pub struct Taller(Arc<Dentro>);

impl std::fmt::Debug for Taller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taller").finish_non_exhaustive()
    }
}

impl Taller {
    /// Un taller que aún no ha arrancado.
    #[must_use]
    pub fn nuevo(lanzador: Lanzador, limites: Limites) -> Self {
        Self(Arc::new(Dentro {
            lanzador,
            limites,
            estado: Mutex::default(),
            cambio: Condvar::new(),
        }))
    }

    /// Le da un archivo ya abierto. No lo mira nadie hasta que se le pide algo.
    #[must_use]
    pub fn abrir(&self, archivo: File) -> Documento {
        self.abrir_como(archivo, "")
    }

    /// Como [`Self::abrir`], con su nombre: un OBJ o un mapa no se distinguen de un texto sin él.
    #[must_use]
    pub fn abrir_como(&self, archivo: File, nombre: &str) -> Documento {
        self.abrir_con(archivo, nombre, Vec::new())
    }

    /// Como [`Self::abrir_como`], con otros archivos de los que este necesita algo, y sus nombres: los puntos de un glTF,
    /// los colores de un OBJ, los sonidos de una música. Los que pasen de [`VECINOS`] se quedan fuera.
    #[must_use]
    pub fn abrir_con(
        &self,
        archivo: File,
        nombre: &str,
        vecinos: Vec<(File, String)>,
    ) -> Documento {
        let (vecinos, como): (Vec<_>, Vec<_>) = vecinos.into_iter().take(VECINOS).unzip();
        // Lo que obliga a descomprimir desde el principio, o a hacer otro archivo, necesita dónde dejarlo.
        let prestado = (vecinos.is_empty() && necesita_sitio(&archivo, nombre))
            .then(sin_nombre)
            .and_then(Result::ok);
        let archivos: Vec<_> = std::iter::once(archivo)
            .chain(vecinos)
            .chain(prestado)
            .map(Arc::new)
            .collect();
        let mut e = self.0.estado();
        e.ultimo += 1;
        let numero = e.ultimo as u32;
        e.docs
            .insert(numero, (nombre.to_owned(), como.clone(), archivos.clone()));
        if let Some(vivo) = &e.vivo {
            let orden = Orden::Abrir {
                doc: numero,
                nombre: nombre.to_owned(),
                vecinos: como,
            };
            let _ = vivo.ordenes.send((orden, archivos));
        }
        drop(e);
        Documento(Arc::new(Suyo {
            taller: self.clone(),
            numero,
        }))
    }

    /// Lo que ocupa ahora el proceso, si está en marcha.
    #[must_use]
    pub fn ocupa(&self) -> Option<u64> {
        let e = self.0.estado();
        ocupa(e.vivo.as_ref()?.proceso.id() as libc::pid_t)
    }

    /// El proceso, si está en marcha. Cambia si hubo que volver a arrancarlo.
    #[must_use]
    pub fn proceso(&self) -> Option<u32> {
        self.0.estado().vivo.as_ref().map(|v| v.proceso.id())
    }

    fn encargar(
        &self,
        doc: u32,
        urgencia: Urgencia,
        que: Que,
        destino: Option<File>,
    ) -> (u64, Receiver<Resultado>) {
        let (responder, respuesta) = channel();
        if !que.se_entiende() {
            let _ = responder.send(Err(Fallo::Demasiado));
            return (0, respuesta);
        }
        let mut e = self.0.estado();
        e.ultimo += 1;
        let id = e.ultimo;
        let encargo = Encargo {
            doc,
            urgencia,
            que,
            destino: destino.map(Arc::new),
            responder,
            golpes: 0,
            empezado: None,
        };
        if e.vivo.is_none() {
            e.encargos.insert(id, encargo);
            // Arrancar un proceso toca el disco: quien pide puede ser la interfaz, y no espera.
            if !std::mem::replace(&mut e.arrancando, true) {
                let dentro = Arc::clone(&self.0);
                std::thread::spawn(move || {
                    let nuevo = dentro.lanzar();
                    dentro.arrancar(&mut dentro.estado(), nuevo);
                });
            }
        } else {
            mandar(&e, id, &encargo);
            e.encargos.insert(id, encargo);
        }
        drop(e);
        self.0.cambio.notify_all();
        (id, respuesta)
    }

    fn cancelar(&self, id: u64) {
        let mut e = self.0.estado();
        let Some(encargo) = e.encargos.remove(&id) else {
            return;
        };
        let _ = encargo.responder.send(Err(Fallo::Cancelado));
        if let Some(vivo) = &e.vivo {
            let _ = vivo.ordenes.send((Orden::Cancelar { id }, Vec::new()));
        }
    }
}

impl Drop for Dentro {
    fn drop(&mut self) {
        let e = self
            .estado
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(vivo) = e.vivo.take() {
            matar(vivo.proceso);
        }
    }
}

/// No guarda nada: se corta en seco.
fn matar(mut proceso: Child) {
    let _ = proceso.kill();
    std::thread::spawn(move || proceso.wait());
}

fn mandar(e: &Estado, id: u64, encargo: &Encargo) {
    if let Some(vivo) = &e.vivo {
        let orden = Orden::Hacer {
            id,
            doc: encargo.doc,
            urgencia: encargo.urgencia as u8,
            a_solas: encargo.golpes > 0,
            que: encargo.que.clone(),
        };
        let _ = vivo
            .ordenes
            .send((orden, encargo.destino.iter().cloned().collect()));
    }
}

/// ¿Empieza como un 7z, un RAR o un TAR comprimido, o como un PostScript, un XPS o un dibujo por páginas, que se pasan a PDF? Solo se miran sus
/// primeros bytes y su nombre.
fn necesita_sitio(archivo: &File, nombre: &str) -> bool {
    let mut marca = [0; 6];
    archivo.read_exact_at(&mut marca, 0).is_ok()
        && [
            &b"7z\xbc\xaf"[..],
            b"Rar!",
            b"\x1f\x8b",
            b"BZh",
            b"\xfd7zXZ",
            b"%!",
            b"\x04%!",
            b"\x1b%-123",
            b"\xc5\xd0\xd3\xc6",
        ]
        .iter()
        .any(|m| marca.starts_with(m))
        || marca.starts_with(b"PK") && undaload_lectura::xps::se_llama(nombre)
        || undaload_lectura::dibujos::se_llama(nombre)
}

/// Un archivo que no está en ninguna carpeta: se va solo cuando nadie lo tiene abierto.
fn sin_nombre() -> std::io::Result<File> {
    static NUMERO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ruta = std::env::temp_dir().join(format!(
        "undaload-taller-{}-{}",
        std::process::id(),
        NUMERO.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let archivo = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&ruta)?;
    std::fs::remove_file(ruta)?;
    Ok(archivo)
}

impl Dentro {
    fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Arranca el proceso y le da todo lo pendiente. Si no puede, lo dice a quien esperaba.
    fn arrancar(self: &Arc<Self>, e: &mut Estado, nuevo: std::io::Result<(Child, UnixStream)>) {
        e.arrancando = false;
        match nuevo.and_then(|(proceso, canal)| self.atender(e, proceso, canal)) {
            Ok(vivo) => e.vivo = Some(vivo),
            Err(motivo) => {
                for (_, encargo) in std::mem::take(&mut e.encargos) {
                    undaload_sistema::diario::anotar("taller", &motivo);
                    let fallo = Fallo::SinTaller(motivo.to_string());
                    let _ = encargo.responder.send(Err(fallo));
                }
                return;
            }
        }
        e.quieto = None;
        if let Some(vivo) = &e.vivo {
            for (doc, (nombre, vecinos, archivos)) in &e.docs {
                let orden = Orden::Abrir {
                    doc: *doc,
                    nombre: nombre.clone(),
                    vecinos: vecinos.clone(),
                };
                let _ = vivo.ordenes.send((orden, archivos.clone()));
            }
        }
        for (id, encargo) in &e.encargos {
            mandar(e, *id, encargo);
        }
    }

    /// Lanza el proceso. Es lo que tarda: va sin el cerrojo.
    fn lanzar(&self) -> std::io::Result<(Child, UnixStream)> {
        let (suyo, nuestro) = UnixStream::pair()?;
        let mut orden = Caja {
            programa: &self.lanzador.programa,
            lee: None,
            escribe: None,
            puerto: None,
        }
        .orden_con(&Permisos {
            de_fondo: self.limites.de_fondo,
            ..Permisos::default()
        })?;
        let proceso = orden
            .arg(ARGUMENTO)
            .arg(self.limites.memoria.to_string())
            .stdin(Stdio::from(OwnedFd::from(suyo)))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok((proceso, nuestro))
    }

    /// Pone a los que le hablan, le escuchan y lo vigilan.
    fn atender(
        self: &Arc<Self>,
        e: &mut Estado,
        proceso: Child,
        nuestro: UnixStream,
    ) -> std::io::Result<Vivo> {
        e.generacion += 1;
        let generacion = e.generacion;
        let (ordenes, pendientes) = channel::<(Orden, Vec<Arc<File>>)>();
        let escribe = nuestro.try_clone()?;
        // Escribir puede esperar a que el otro lea, y la interfaz no espera a nadie.
        std::thread::spawn(move || {
            for (orden, archivos) in pendientes {
                let archivos: Vec<&File> = archivos.iter().map(|a| &**a).collect();
                if canal::enviar(&escribe, &orden, &[], &archivos).is_err() {
                    return;
                }
            }
        });
        let dentro = Arc::downgrade(self);
        std::thread::spawn(move || {
            let fin = escuchar(&nuestro, &dentro, generacion);
            if let Some(dentro) = dentro.upgrade() {
                dentro.caido(generacion, fin);
            }
        });
        let dentro = Arc::downgrade(self);
        std::thread::spawn(move || vigilar(&dentro, generacion));
        Ok(Vivo {
            proceso,
            ordenes,
            generacion,
        })
    }

    /// El proceso de esa generación ya no vale: se arranca otro y se le da lo que quedaba. Lo que tenía en
    /// marcha es sospechoso: la próxima vez va a solas y, si vuelve a pasar, es suyo.
    fn caido(self: &Arc<Self>, generacion: u64, motivo: Fallo) {
        let mut e = self.estado();
        if e.vivo.as_ref().is_none_or(|v| v.generacion != generacion) {
            return;
        }
        if let Some(vivo) = e.vivo.take() {
            matar(vivo.proceso);
        }
        let mut siguen = BTreeMap::new();
        for (id, mut encargo) in std::mem::take(&mut e.encargos) {
            if encargo.empezado.take().is_some() {
                encargo.golpes += 1;
                if encargo.golpes >= GOLPES {
                    let _ = encargo.responder.send(Err(motivo.clone()));
                    continue;
                }
            }
            siguen.insert(id, encargo);
        }
        e.encargos = siguen;
        e.caidas += 1;
        if e.caidas >= CAIDAS {
            // Ni siquiera llega a empezar: volver a arrancarlo no lo va a arreglar.
            e.caidas = 0;
            for (_, encargo) in std::mem::take(&mut e.encargos) {
                let _ = encargo.responder.send(Err(motivo.clone()));
            }
        }
        if !e.encargos.is_empty() && !std::mem::replace(&mut e.arrancando, true) {
            drop(e);
            let nuevo = self.lanzar();
            self.arrancar(&mut self.estado(), nuevo);
        } else {
            drop(e);
        }
        self.cambio.notify_all();
    }

    /// Algo tarda demasiado: falla ya, sin otra oportunidad, y los demás siguen en otro proceso.
    fn caducar(self: &Arc<Self>, generacion: u64) -> bool {
        let mut e = self.estado();
        let plazo = self.limites.plazo;
        let caducados: Vec<u64> = e
            .encargos
            .iter()
            .filter(|(_, x)| {
                x.empezado
                    .is_some_and(|t| t.elapsed() > self.plazo_de(x, plazo))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in &caducados {
            if let Some(encargo) = e.encargos.remove(id) {
                let _ = encargo.responder.send(Err(Fallo::Tarda));
            }
        }
        if caducados.is_empty() {
            return false;
        }
        // Los que iban con él no tienen la culpa.
        for encargo in e.encargos.values_mut() {
            encargo.empezado = None;
        }
        drop(e);
        self.caido(generacion, Fallo::Tarda);
        true
    }

    /// Pasar por un comprimido seguido lleva su tiempo, y no es culpa de la página que se pide.
    #[expect(clippy::unused_self, reason = "se lee mejor junto a quien lo usa")]
    fn plazo_de(&self, encargo: &Encargo, plazo: Duration) -> Duration {
        match encargo.que {
            Que::Guardar(_)
            | Que::Medidas(_)
            | Que::Indice
            | Que::Lectura { .. }
            | Que::ParteLarga { .. }
            | Que::Tocar { .. }
            | Que::PasarLibro { .. }
            | Que::LaminaDeLibro { .. }
            | Que::AnotarPdf(..) => plazo * 6,
            _ if encargo.golpes == 0 => plazo * 3,
            _ => plazo,
        }
    }
}

/// Atiende lo que cuenta el taller hasta que calla, y dice por qué ha callado.
fn escuchar(canal: &UnixStream, dentro: &Weak<Dentro>, generacion: u64) -> Fallo {
    loop {
        let Ok((aviso, detras, _)) = canal::recibir::<Aviso>(canal, MAX_ENTRADA) else {
            return Fallo::LoTumba;
        };
        let Some(dentro) = dentro.upgrade() else {
            return Fallo::Cancelado;
        };
        match aviso {
            Aviso::Empieza { id } => {
                let mut e = dentro.estado();
                if e.generacion == generacion
                    && let Some(encargo) = e.encargos.get_mut(&id)
                {
                    encargo.empezado = Some(Instant::now());
                }
            }
            Aviso::Hecho { id, obra } => {
                if obra.as_ref().is_ok_and(|o| !o.se_entiende()) {
                    return Fallo::LoTumba;
                }
                let mut lamina = None;
                if let Ok(Obra::Lamina {
                    numero,
                    ancho,
                    alto,
                    transparente,
                }) = obra
                {
                    lamina = Lamina::de(numero, ancho, alto, transparente);
                    let e = dentro.estado();
                    if let Some(vivo) = e.vivo.as_ref().filter(|v| v.generacion == generacion) {
                        let _ = vivo.ordenes.send((Orden::Soltar { numero }, Vec::new()));
                    }
                    if lamina.is_none() {
                        return Fallo::LoTumba;
                    }
                }
                let mut e = dentro.estado();
                if e.generacion == generacion
                    && let Some(encargo) = e.encargos.remove(&id)
                {
                    e.caidas = 0;
                    let _ = encargo.responder.send(obra.map(|o| (o, detras, lamina)));
                }
            }
        }
    }
}

/// Mira cada poco lo que ocupa y lo que tarda. Mientras no hay nada en marcha, duerme.
fn vigilar(dentro: &Weak<Dentro>, generacion: u64) {
    loop {
        let Some(dentro) = dentro.upgrade() else {
            return;
        };
        let e = dentro.estado();
        let Some(pid) = e
            .vivo
            .as_ref()
            .filter(|v| v.generacion == generacion)
            .map(|v| v.proceso.id())
        else {
            return;
        };
        let ocupado = !e.encargos.is_empty();
        let mut e = if ocupado {
            drop(e);
            if ocupa(pid as libc::pid_t).is_some_and(|m| m > dentro.limites.memoria) {
                dentro.caido(generacion, Fallo::Demasiado);
                return;
            }
            if dentro.caducar(generacion) {
                return;
            }
            dentro.estado()
        } else {
            e
        };
        if ocupado || !e.docs.is_empty() {
            e.quieto = None;
        } else if e.quieto.get_or_insert_with(Instant::now).elapsed() > QUIETO {
            if let Some(vivo) = e.vivo.take() {
                matar(vivo.proceso);
            }
            return;
        }
        let espera = if ocupado { VISTAZO } else { QUIETO / 4 };
        drop(
            dentro
                .cambio
                .wait_timeout(e, espera)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

struct Suyo {
    taller: Taller,
    numero: u32,
}

impl Drop for Suyo {
    fn drop(&mut self) {
        let mut e = self.taller.0.estado();
        e.docs.remove(&self.numero);
        if let Some(vivo) = &e.vivo {
            let orden = Orden::Cerrar { doc: self.numero };
            let _ = vivo.ordenes.send((orden, Vec::new()));
        }
    }
}

/// Un archivo dado a un [`Taller`]. Se cierra al soltar la última copia.
///
/// Nada de aquí espera: cada cosa que se pide devuelve una [`Espera`], que sí lo hace, en el hilo que la
/// recoja.
#[derive(Clone)]
pub struct Documento(Arc<Suyo>);

impl std::fmt::Debug for Documento {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Documento({})", self.0.numero)
    }
}

impl Documento {
    fn pedir<T>(
        &self,
        urgencia: Urgencia,
        que: Que,
        destino: Option<File>,
        leer: fn(Hecho) -> Option<T>,
    ) -> Espera<T> {
        let taller = self.0.taller.clone();
        let (id, respuesta) = taller.encargar(self.0.numero, urgencia, que, destino);
        Espera {
            respuesta,
            leer,
            cancelador: Cancelador { taller, id },
            _doc: self.clone(),
        }
    }

    /// Qué es y qué trae.
    pub fn indice(&self) -> Espera<Indice> {
        self.pedir(Urgencia::Ya, Que::Indice, None, |(o, _, _)| match o {
            Obra::Indice(i) => Some(i),
            _ => None,
        })
    }

    /// Lo que miden unas páginas, como mucho 512 de una vez. De la que no se puede leer, nada.
    pub fn medidas(&self, paginas: Vec<u32>, urgencia: Urgencia) -> Espera<Vec<Option<Medida>>> {
        self.pedir(urgencia, Que::Medidas(paginas), None, |(o, _, _)| match o {
            Obra::Medidas(m) => Some(m),
            _ => None,
        })
    }

    /// Una página, o un trozo, al tamaño exacto en que se va a ver.
    pub fn pintar(&self, que: Pintar, urgencia: Urgencia) -> Espera<Lamina> {
        self.pedir(urgencia, Que::Pintar(que), None, |(_, _, l)| l)
    }

    /// Como [`Self::pintar`], con el papel oscuro y la tinta clara: para leer un documento de noche.
    pub fn pintar_de_noche(&self, que: Pintar, urgencia: Urgencia) -> Espera<Lamina> {
        self.pedir(urgencia, Que::PintarDeNoche(que), None, |(_, _, l)| l)
    }

    /// Lo que se sabe de una pieza en tres dimensiones.
    pub fn datos_malla(&self) -> Espera<DatosMalla> {
        self.pedir(Urgencia::Ya, Que::DatosMalla, None, |(o, _, _)| match o {
            Obra::DatosMalla(d) => Some(*d),
            _ => None,
        })
    }

    /// Una pieza en tres dimensiones, vista desde donde se diga.
    pub fn pintar_malla(&self, que: Mirada3d) -> Espera<Lamina> {
        self.pedir(Urgencia::Ya, Que::PintarMalla(que), None, |(_, _, l)| l)
    }

    /// Una parte de un texto que no cabe de una vez: la que hace `cual` o, con `con`, la primera desde ella en la que
    /// ponga eso.
    pub fn tramo(&self, nombre: &str, cual: u32, con: Option<String>) -> Espera<ParteLarga> {
        let que = Que::ParteLarga {
            nombre: nombre.to_owned(),
            cual,
            con,
        };
        self.pedir(Urgencia::Ya, que, None, |(o, b, _)| match o {
            Obra::ParteLarga => serde_json::from_slice(&b)
                .ok()
                .filter(|p: &ParteLarga| p.cual < p.partes && p.lectura.se_entiende()),
            _ => None,
        })
    }

    /// Qué música trae, si es de la que no va grabada sino escrita: de consola, de módulos o MIDI.
    pub fn cartel(&self, nombre: &str) -> Espera<Cartel> {
        let que = Que::Cartel {
            nombre: nombre.to_owned(),
        };
        self.pedir(Urgencia::Ya, que, None, |(o, _, _)| match o {
            Obra::Cartel(c) => Some(*c),
            _ => None,
        })
    }

    /// Toca una de sus pistas, la deja en `destino` como un FLAC con sus etiquetas y dice cuántos segundos dura.
    pub fn tocar(
        &self,
        nombre: &str,
        cual: usize,
        destino: File,
        urgencia: Urgencia,
    ) -> Espera<f64> {
        let que = Que::Tocar {
            nombre: nombre.to_owned(),
            cual: cual as u32,
        };
        self.pedir(urgencia, que, Some(destino), |(o, _, _)| match o {
            Obra::Tocado { segundos } => Some(segundos),
            _ => None,
        })
    }

    /// Lo que se puede saber de algo que no se lee, sin ejecutarlo.
    pub fn que_lleva(&self) -> Espera<Lectura> {
        self.pedir(Urgencia::Ya, Que::LoDeDentro, None, |(o, b, _)| match o {
            Obra::Lectura => serde_json::from_slice(&b).ok().filter(Lectura::se_entiende),
            _ => None,
        })
    }

    /// La vista previa que dejó dentro el programa que lo hizo, con `lado` píxeles como mucho.
    pub fn previa(&self, lado: u32) -> Espera<Lamina> {
        self.pedir(Urgencia::Pronto, Que::Previa { lado }, None, |(_, _, l)| l)
    }

    /// Márgenes y viñetas de una página.
    pub fn mirar(&self, pagina: u32, sentido: Sentido, urgencia: Urgencia) -> Espera<Mirada> {
        let que = Que::Mirar { pagina, sentido };
        self.pedir(urgencia, que, None, |(o, _, _)| match o {
            Obra::Mirada(m) => Some(m),
            _ => None,
        })
    }

    /// Lo que se sabe de una imagen, con su histograma.
    pub fn detalle(&self, pagina: u32) -> Espera<Detalle> {
        self.pedir(
            Urgencia::Pronto,
            Que::Detalle { pagina },
            None,
            |(o, _, _)| match o {
                Obra::Detalle(d) => Some(*d),
                _ => None,
            },
        )
    }

    /// Los bytes de algo que va dentro de un comprimido, si no pasan de `maximo`.
    pub fn leer(&self, entrada: u32, maximo: u64, urgencia: Urgencia) -> Espera<Vec<u8>> {
        let que = Que::Leer { entrada, maximo };
        self.pedir(urgencia, que, None, |(o, bytes, _)| {
            matches!(o, Obra::Bytes).then_some(bytes)
        })
    }

    /// La ficha de un cómic, que es esa entrada.
    pub fn ficha_comic(&self, entrada: u32) -> Espera<FichaComic> {
        self.pedir(
            Urgencia::Pronto,
            Que::FichaComic { entrada },
            None,
            |(o, _, _)| match o {
                Obra::FichaComic(f) => Some(*f),
                _ => None,
            },
        )
    }

    /// Lee un libro, un documento o la ficha de lo que no se lee. `nombre` ayuda cuando lo de dentro no dice
    /// qué es.
    pub fn lectura(&self, nombre: &str) -> Espera<Lectura> {
        let nombre = nombre.to_owned();
        self.pedir(
            Urgencia::Ya,
            Que::Lectura { nombre },
            None,
            |(o, detras, _)| match o {
                Obra::Lectura => serde_json::from_slice(&detras)
                    .ok()
                    .filter(Lectura::se_entiende),
                _ => None,
            },
        )
    }

    /// Un artículo de una enciclopedia que se ha abierto con [`Self::lectura`]. Con `ancla`, dice por dónde empieza ese
    /// apartado.
    pub fn articulo(&self, ruta: &str, ancla: Option<&str>) -> Espera<Articulo> {
        let que = Que::Articulo {
            ruta: ruta.to_owned(),
            ancla: ancla.map(str::to_owned),
        };
        self.pedir(Urgencia::Ya, que, None, |(o, detras, _)| match o {
            Obra::Articulo => serde_json::from_slice(&detras)
                .ok()
                .filter(Articulo::se_entiende),
            _ => None,
        })
    }

    /// Los artículos cuyo título empieza por `texto`, y `cuantos` como mucho.
    pub fn titulos(&self, texto: &str, cuantos: u32) -> Espera<Vec<Titulo>> {
        let que = Que::Titulos {
            texto: texto.to_owned(),
            cuantos: cuantos.min(MAX_TITULOS),
        };
        self.pedir(Urgencia::Ya, que, None, |(o, detras, _)| match o {
            Obra::Titulos => serde_json::from_slice(&detras)
                .ok()
                .filter(|t: &Vec<Titulo>| t.len() <= MAX_TITULOS as usize),
            _ => None,
        })
    }

    /// Una imagen de un artículo: el nombre de uno de sus recursos.
    pub fn lamina_de_articulo(
        &self,
        ruta: &str,
        pintar: Pintar,
        urgencia: Urgencia,
    ) -> Espera<Lamina> {
        let que = Que::LaminaDeArticulo {
            ruta: ruta.to_owned(),
            pintar,
        };
        self.pedir(urgencia, que, None, |(_, _, l)| l)
    }

    /// Una imagen de un libro que se ha pedido con [`Self::lectura`] y ese mismo nombre.
    pub fn lamina_de_libro(
        &self,
        nombre: &str,
        cual: u32,
        pintar: Pintar,
        urgencia: Urgencia,
    ) -> Espera<Lamina> {
        let que = Que::LaminaDeLibro {
            nombre: nombre.to_owned(),
            cual,
            pintar,
        };
        self.pedir(urgencia, que, None, |(_, _, l)| l)
    }

    /// Escribe el libro en otro formato en `destino`, recién creado y vacío, y dice lo que ocupa. De un PDF pasa lo que
    /// pone y no sus dibujos; si son fotos de páginas, [`Fallo::Vacio`].
    pub fn pasar_libro(&self, nombre: &str, en: Envase, destino: File) -> Espera<u64> {
        let que = Que::PasarLibro {
            nombre: nombre.to_owned(),
            en,
        };
        self.pedir(Urgencia::Ya, que, Some(destino), |(o, _, _)| match o {
            Obra::Pasado { bytes } => Some(bytes),
            _ => None,
        })
    }

    /// La muestra de un tipo de letra, con el fondo transparente.
    pub fn muestra(&self, que: Muestra) -> Espera<Lamina> {
        self.pedir(Urgencia::Ya, Que::Muestra(que), None, |(_, _, l)| l)
    }

    /// Le da su contraseña a un PDF o a un comprimido, como un cómic. Si no es, [`Fallo::ConClave`], y se puede probar con otra.
    pub fn clave(&self, clave: &str) -> Espera<()> {
        let que = Que::Clave(clave.to_owned());
        self.pedir(Urgencia::Ya, que, None, |(o, _, _)| {
            matches!(o, Obra::Abierto).then_some(())
        })
    }

    /// Lo que un PDF cuenta de sí mismo, con su índice.
    pub fn datos_pdf(&self) -> Espera<DatosPdf> {
        self.pedir(Urgencia::Pronto, Que::DatosPdf, None, |(o, _, _)| match o {
            Obra::DatosPdf(d) => Some(*d),
            _ => None,
        })
    }

    /// El texto y los enlaces de una página de un PDF.
    pub fn pagina_pdf(&self, cual: u32, urgencia: Urgencia) -> Espera<PaginaPdf> {
        self.pedir(urgencia, Que::PaginaPdf(cual), None, |(o, detras, _)| {
            match o {
                // Lo ha escrito quien ha abierto el archivo: se comprueba que cuadra.
                Obra::PaginaPdf => serde_json::from_slice(&detras)
                    .ok()
                    .filter(|p: &PaginaPdf| p.letras.len() == p.texto.chars().count()),
                _ => None,
            }
        })
    }

    /// Una página de un PDF con esto en su formulario, y con el papel oscuro si es de noche.
    pub fn pintar_relleno(
        &self,
        pintar: Pintar,
        con: Rellenos,
        noche: bool,
        urgencia: Urgencia,
    ) -> Espera<Lamina> {
        let que = Que::PintarRelleno { pintar, con, noche };
        self.pedir(urgencia, que, None, |(_, _, l)| l)
    }

    /// Escribe en `destino`, recién creado y vacío, una copia de un PDF con esas marcas y esto en su formulario.
    pub fn anotar_pdf(&self, marcas: Vec<MarcaPdf>, con: Rellenos, destino: File) -> Espera<()> {
        let que = Que::AnotarPdf(marcas, con);
        self.pedir(Urgencia::Ya, que, Some(destino), |(o, _, _)| {
            matches!(o, Obra::Abierto).then_some(())
        })
    }

    /// Escribe una copia en `destino`, recién creado y vacío. Da lo que mide.
    pub fn guardar(&self, que: Guardar, destino: File) -> Espera<(u32, u32)> {
        let destino = Some(destino);
        self.pedir(
            Urgencia::Pronto,
            Que::Guardar(que),
            destino,
            |(o, _, _)| match o {
                Obra::Guardado { ancho, alto } => Some((ancho, alto)),
                _ => None,
            },
        )
    }
}

/// Lo de los comprimidos sueltos.
impl Documento {
    /// Escribe en `destino`, recién creado y vacío, lo que hay debajo de esa capa. Da cuánto es; si pasa de
    /// `maximo` bytes, [`Fallo::Demasiado`].
    pub fn desenvolver(&self, cual: Envoltura, maximo: u64, destino: File) -> Espera<u64> {
        let que = Que::Desenvolver { cual, maximo };
        self.pedir(Urgencia::Ya, que, Some(destino), |(o, _, _)| match o {
            Obra::Desenvuelto { bytes } => Some(bytes),
            _ => None,
        })
    }
}

/// Lo de los audios.
impl Documento {
    /// Lo que dice un audio.
    pub fn cancion(&self, urgencia: Urgencia) -> Espera<Etiquetas> {
        self.pedir(urgencia, Que::Cancion, None, de_cancion)
    }

    /// Su carátula, recortada a un cuadrado de `lado` píxeles.
    pub fn caratula(&self, lado: u32, urgencia: Urgencia) -> Espera<Lamina> {
        self.pedir(urgencia, Que::Caratula { lado }, None, |(_, _, l)| l)
    }

    /// Cambia las etiquetas de `copia`, que es una copia de este audio abierta para leer y escribir. Da cómo
    /// han quedado. Si falla, la copia no vale.
    pub fn etiquetar(&self, cambios: Cambios, copia: File) -> Espera<Etiquetas> {
        let que = Que::Etiquetar(Box::new(cambios));
        self.pedir(Urgencia::Pronto, que, Some(copia), de_cancion)
    }
}

fn de_cancion((obra, _, _): Hecho) -> Option<Etiquetas> {
    match obra {
        Obra::Cancion(e) => Some(*e),
        _ => None,
    }
}

/// Algo que se ha pedido. Si se suelta sin esperarlo, se deja de hacer.
#[must_use = "sin esperarla, se cancela"]
pub struct Espera<T> {
    respuesta: Receiver<Resultado>,
    leer: fn(Hecho) -> Option<T>,
    cancelador: Cancelador,
    /// El documento sigue abierto mientras se le espera.
    _doc: Documento,
}

impl<T> std::fmt::Debug for Espera<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Espera({})", self.cancelador.id)
    }
}

impl<T> Espera<T> {
    /// Espera a que esté. Nunca en el hilo de la interfaz. Acaba siempre: lo que tarda demasiado, falla.
    ///
    /// # Errors
    /// Por qué no se ha podido.
    pub fn esperar(self) -> Result<T, Fallo> {
        let hecho = self.respuesta.recv().unwrap_or(Err(Fallo::Cancelado))?;
        (self.leer)(hecho).ok_or(Fallo::LoTumba)
    }

    /// Con qué cancelarlo desde otro hilo.
    #[must_use]
    pub fn cancelador(&self) -> Cancelador {
        self.cancelador.clone()
    }
}

impl<T> Drop for Espera<T> {
    fn drop(&mut self) {
        self.cancelador.cancelar();
    }
}

/// Deja de hacer algo que se pidió.
#[derive(Clone, Debug)]
pub struct Cancelador {
    taller: Taller,
    id: u64,
}

impl Cancelador {
    /// Ya no hace falta. Si ya estaba hecho, no pasa nada.
    pub fn cancelar(&self) {
        self.taller.cancelar(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_limites_caben_en_cualquier_mac() {
        let l = Limites::default();
        assert!((1536 << 20..=4 << 30).contains(&l.memoria));
        assert!(ocupa(std::process::id() as libc::pid_t).is_some_and(|m| m > 1 << 20));
    }

    #[test]
    fn lo_prestado_no_esta_en_ninguna_carpeta() {
        use std::os::unix::fs::MetadataExt as _;
        let archivo = sin_nombre().expect("se crea");
        archivo.write_all_at(b"hola", 0).expect("se escribe");
        assert_eq!(archivo.metadata().expect("datos").nlink(), 0);
        let mut leido = [0; 4];
        archivo.read_exact_at(&mut leido, 0).expect("se lee");
        assert_eq!(&leido, b"hola");
    }

    #[test]
    fn si_no_arranca_lo_dice() {
        let lanzador = Lanzador {
            programa: "/no/existe".into(),
        };
        let taller = Taller::nuevo(lanzador, Limites::default());
        let doc = taller.abrir(File::open("/dev/null").expect("se abre"));
        assert!(matches!(doc.indice().esperar(), Err(Fallo::SinTaller(_))));
    }
}

//! Lo que llega: dónde se deja mientras entra y qué se hace cuando ya está.
//!
//! Cada envío entra en una carpeta suya, escondida dentro de la de descargas, y solo cuando ha acabado sale a
//! la vista con su nombre. Así lo que hay a medias no lo abre nadie ni se mezcla con lo de la persona, y al
//! analizarlo se sabe que en esa carpeta no hay nada de otros.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, ErrorKind, Write as _};
use std::net::IpAddr;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use http_body_util::BodyExt as _;
use hyper::body::Incoming;
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use undaload_engines::cuarentena::Cuarentena;
use undaload_engines::directa::sanear_nombre;
use undaload_engines::manager::mover_si_libre;
use undaload_engines::salud;

use crate::escucha::PLAZO_TROZO;
use crate::mensajes::Ficha;
use crate::nombres::Sitios;
use crate::vecindad::{Avance, Llegado, Marcha, Yo, cogido};
use crate::{Fallo, Huella};

/// Donde entra todo, dentro de la carpeta de descargas.
const ETAPA: &str = ".undaload-casa";
/// Sin que pase nada en este tiempo, quien mandaba se ha ido.
const PLAZO_QUIETA: Duration = Duration::from_secs(30);
/// Veces que se admite que se vuelva a intentar un archivo.
const INTENTOS: u8 = 3;
/// Trozos que esperan a que el disco los escriba. Con más, solo se gasta memoria.
const EN_COLA: usize = 16;

/// Un envío aceptado.
pub(crate) struct Sesion {
    pub id: String,
    pub traslado: u64,
    pub huella: Huella,
    pub ip: IpAddr,
    de: String,
    etapa: PathBuf,
    destino: PathBuf,
    archivos: Mutex<HashMap<String, Entrante>>,
    avance: Arc<Avance>,
    corte: CancellationToken,
    cerrada: AtomicBool,
    ultimo: Mutex<Instant>,
    /// Por qué no se ha quedado alguno, si no fue por un corte.
    motivo: Mutex<Option<Fallo>>,
    /// Los que están escribiendo en el disco: hasta que sueltan sus archivos no se mueve nada de sitio.
    escriben: TaskTracker,
}

struct Entrante {
    permiso: String,
    ruta: PathBuf,
    mide: u64,
    sha256: Option<String>,
    cambiado: Option<SystemTime>,
    va: Va,
    intentos: u8,
    /// Suelta lo que esté entrando de él.
    corte: CancellationToken,
    /// Lo tiene quien lo escribe hasta que el disco acaba, también si su conexión ya se ha ido.
    disco: Arc<tokio::sync::Mutex<()>>,
    /// Está entero en su sitio, aunque quien lo manda no haya llegado a saberlo.
    entero: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Va {
    Pendiente,
    Entrando,
    Hecho,
    Fallido,
}

/// Por qué no se ha quedado un archivo.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoEntra {
    /// No tiene permiso, o ya lo gastó.
    SinPermiso,
    /// Manda más o menos de lo que dijo.
    NoMideEso,
    /// No es lo que dijo que era.
    OtraHuella,
    SinSitio,
    Cortado,
    /// El disco no deja.
    Disco,
    /// No se ha podido marcar como venido de fuera.
    SinMarca,
}

/// Un archivo con su sitio ya pensado.
pub(crate) struct Previsto {
    id: String,
    entrante: Entrante,
}

/// Decide dónde va cada archivo y con qué permiso. Nada si alguno trae un nombre que no se admite.
pub(crate) fn prever(fichas: &HashMap<String, Ficha>) -> Option<Vec<Previsto>> {
    let mut sitios = Sitios::default();
    // El mismo orden siempre: con dos iguales, que el «-2» no dependa del azar.
    let mut ordenadas: Vec<_> = fichas.iter().collect();
    ordenadas.sort_by(|(a, x), (b, y)| x.file_name.cmp(&y.file_name).then(a.cmp(b)));
    ordenadas
        .into_iter()
        .map(|(id, f)| {
            let entrante = Entrante {
                permiso: crate::escucha::al_azar(),
                ruta: sitios.dar(&f.file_name)?,
                mide: f.size,
                sha256: f.sha256.clone(),
                cambiado: f
                    .metadata
                    .as_ref()
                    .and_then(|m| fecha(m.modified.as_deref()?)),
                va: Va::Pendiente,
                intentos: 0,
                corte: CancellationToken::new(),
                disco: Arc::default(),
                entero: Arc::default(),
            };
            Some(Previsto {
                id: id.clone(),
                entrante,
            })
        })
        .collect()
}

/// Cuándo se cambió, si lo dice y no es mañana.
fn fecha(dicha: &str) -> Option<SystemTime> {
    let formato = &time::format_description::well_known::Rfc3339;
    let cuando = SystemTime::from(time::OffsetDateTime::parse(dicha, formato).ok()?);
    (cuando <= SystemTime::now() && cuando > SystemTime::UNIX_EPOCH).then_some(cuando)
}

/// Lo que cabe sin dejar el disco sin aire.
pub(crate) fn cabe(destino: &Path, bytes: u64) -> bool {
    let hay = std::iter::successors(Some(destino), |r| r.parent())
        .find(|r| r.exists())
        .and_then(salud::espacio_libre_bytes);
    hay.is_none_or(|libre| libre.saturating_sub(salud::ESPACIO_MINIMO_BYTES) >= bytes)
}

/// Lo que quedó a medias de otra vez: la app se cerró de golpe.
pub(crate) fn tirar_restos(destino: &Path) {
    let etapa = destino.join(ETAPA);
    if etapa.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir_all(etapa);
    }
}

impl Sesion {
    /// Prepara la carpeta y da a cada archivo su permiso.
    pub fn abrir(
        yo: &Arc<Yo>,
        traslado: u64,
        (huella, ip, de): (Huella, IpAddr, String),
        previstos: Vec<Previsto>,
        (avance, corte): (Arc<Avance>, CancellationToken),
    ) -> Result<(Arc<Self>, HashMap<String, String>), Fallo> {
        let destino = (yo.llegada)();
        let id = crate::escucha::al_azar();
        let etapa = preparar_etapa(&destino, &id)?;
        let permisos = previstos
            .iter()
            .map(|p| (p.id.clone(), p.entrante.permiso.clone()))
            .collect();
        let sesion = Arc::new(Self {
            id: id.clone(),
            traslado,
            huella,
            ip,
            de,
            etapa,
            destino,
            archivos: Mutex::new(previstos.into_iter().map(|p| (p.id, p.entrante)).collect()),
            avance,
            corte,
            cerrada: AtomicBool::new(false),
            ultimo: Mutex::new(Instant::now()),
            motivo: Mutex::default(),
            escriben: TaskTracker::new(),
        });
        yo.dentro().sesiones.insert(id, sesion.clone());
        let (yo, suya) = (yo.clone(), sesion.clone());
        tokio::spawn(async move { suya.vigilar(&yo).await });
        Ok((sesion, permisos))
    }

    /// Si quien manda se va sin decir nada, se acaba igual.
    async fn vigilar(self: &Arc<Self>, yo: &Arc<Yo>) {
        loop {
            tokio::select! {
                () = self.corte.cancelled() => return,
                () = tokio::time::sleep(PLAZO_QUIETA / 10) => {}
            }
            let entrando = cogido(&self.archivos)
                .values()
                .any(|a| a.va == Va::Entrando);
            if !entrando && cogido(&self.ultimo).elapsed() > PLAZO_QUIETA {
                self.cerrar(yo, Some(Fallo::Cortado));
                return;
            }
        }
    }

    /// Recibe un archivo entero.
    pub async fn recibir(
        self: &Arc<Self>,
        yo: &Arc<Yo>,
        archivo: &str,
        permiso: &str,
        anunciado: Option<u64>,
        cuerpo: Incoming,
    ) -> Result<(), NoEntra> {
        self.soltar_el_de_antes(archivo, permiso).await;
        let (ruta, previsto, corte, disco, entero) = {
            let mut archivos = cogido(&self.archivos);
            let a = archivos.get_mut(archivo).ok_or(NoEntra::SinPermiso)?;
            if !crate::escucha::mismo_secreto(&a.permiso, permiso)
                || a.va != Va::Pendiente
                || self.cerrada.load(Ordering::Acquire)
            {
                return Err(NoEntra::SinPermiso);
            }
            a.va = Va::Entrando;
            a.intentos += 1;
            a.corte = CancellationToken::new();
            (
                self.etapa.join(&a.ruta),
                (a.mide, a.sha256.clone(), a.cambiado),
                a.corte.clone(),
                a.disco.clone(),
                a.entero.clone(),
            )
        };
        let mut turno = Turno {
            de: self,
            archivo,
            puesto: 0,
            fin: Va::Pendiente,
        };
        let mide = previsto.0;
        // La vez anterior puede seguir acabando en el disco sin que quede nadie al otro lado.
        let sitio = tokio::select! {
            () = self.corte.cancelled() => None,
            () = corte.cancelled() => None,
            sitio = disco.lock_owned() => Some(sitio),
        };
        let hecho = match sitio {
            _ if anunciado.is_some_and(|n| n != mide) => Err(NoEntra::NoMideEso),
            None => Err(NoEntra::Cortado),
            Some(_) if entero.load(Ordering::Acquire) => {
                self.ya_esta(&mut turno, mide, cuerpo).await
            }
            Some(sitio) => {
                let suyo = (sitio, entero.clone());
                self.escribir(&mut turno, ruta, previsto, cuerpo, &corte, suyo)
                    .await
            }
        };
        match &hecho {
            Ok(()) => turno.fin = Va::Hecho,
            // Volver a intentarlo no lo arregla.
            Err(NoEntra::SinSitio | NoEntra::Disco | NoEntra::NoMideEso) => {
                turno.fin = Va::Fallido;
                entero.store(false, Ordering::Release);
            }
            Err(NoEntra::SinMarca) => {
                turno.fin = Va::Fallido;
                *cogido(&self.motivo) = Some(Fallo::Otro(SIN_MARCA.to_owned()));
            }
            Err(_) => {}
        }
        drop(turno);
        if hecho == Err(NoEntra::SinSitio) {
            self.cerrar(yo, Some(Fallo::SinSitio));
        } else if self.no_falta_ninguno() {
            self.cerrar(yo, None);
        }
        hecho
    }

    /// Quien vuelve a mandar uno que aquí aún consta entrando ha perdido la conexión de antes. Sin esto se le diría que
    /// no hasta que aquí se notara el corte, y entonces ya se habría rendido.
    async fn soltar_el_de_antes(&self, archivo: &str, permiso: &str) {
        /// De sobra para que el disco suelte el archivo.
        const VECES: u8 = 100;
        for _ in 0..VECES {
            {
                let archivos = cogido(&self.archivos);
                let suyo = archivos.get(archivo).filter(|a| {
                    a.va == Va::Entrando
                        && a.intentos < INTENTOS
                        && crate::escucha::mismo_secreto(&a.permiso, permiso)
                });
                let Some(suyo) = suyo else { return };
                suyo.corte.cancel();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Llegó entero la otra vez, y la conexión se fue antes de poder decirlo. Se oye lo que mande de nuevo y lo que hay
    /// no se toca.
    async fn ya_esta(
        &self,
        turno: &mut Turno<'_>,
        mide: u64,
        mut cuerpo: Incoming,
    ) -> Result<(), NoEntra> {
        let mut quedan = mide;
        loop {
            let trozo = tokio::select! {
                () = self.corte.cancelled() => break,
                trozo = tokio::time::timeout(PLAZO_TROZO, cuerpo.frame()) => trozo,
            };
            let Ok(Some(Ok(trozo))) = trozo else { break };
            if let Ok(datos) = trozo.into_data() {
                quedan = quedan
                    .checked_sub(datos.len() as u64)
                    .ok_or(NoEntra::NoMideEso)?;
            }
        }
        turno.puesto = mide;
        self.avance.bytes.fetch_add(mide, Ordering::Relaxed);
        Ok(())
    }

    async fn escribir(
        &self,
        turno: &mut Turno<'_>,
        ruta: PathBuf,
        (mide, sha256, cambiado): (u64, Option<String>, Option<SystemTime>),
        mut cuerpo: Incoming,
        corte: &CancellationToken,
        (sitio, entero): (tokio::sync::OwnedMutexGuard<()>, Arc<AtomicBool>),
    ) -> Result<(), NoEntra> {
        let (manda, recibe) = mpsc::channel::<Bytes>(EN_COLA);
        let destino = self.destino.clone();
        let mut disco = self.escriben.spawn_blocking(move || {
            let marcar = |ruta: &Path| Cuarentena::nueva(&destino).asegurar_si_falta(ruta);
            let hecho = en_disco(&ruta, marcar, recibe, sha256.as_deref(), mide, cambiado);
            entero.store(hecho.is_ok(), Ordering::Release);
            drop(sitio);
            hecho
        });
        let mut quedan = mide;
        let cortado = loop {
            let trozo = tokio::select! {
                () = self.corte.cancelled() => break true,
                () = corte.cancelled() => break true,
                trozo = tokio::time::timeout(PLAZO_TROZO, cuerpo.frame()) => trozo,
            };
            let trozo = match trozo {
                Ok(Some(Ok(trozo))) => trozo,
                Ok(None) => break quedan > 0,
                Ok(Some(Err(_))) | Err(_) => break true,
            };
            let Ok(datos) = trozo.into_data() else {
                continue;
            };
            let n = datos.len() as u64;
            // Ni un byte más de lo que se aceptó.
            let Some(faltan) = quedan.checked_sub(n) else {
                drop(manda);
                let _ = disco.await;
                return Err(NoEntra::NoMideEso);
            };
            quedan = faltan;
            if manda.send(datos).await.is_err() {
                // El disco ha dicho que no.
                return (&mut disco).await.unwrap_or(Err(NoEntra::Disco));
            }
            turno.puesto += n;
            self.avance.bytes.fetch_add(n, Ordering::Relaxed);
        };
        // También si se ha cortado: hasta que el disco no borra lo que había, no cabe otro en su sitio.
        drop(manda);
        let fin = disco.await.unwrap_or(Err(NoEntra::Disco));
        if cortado { Err(NoEntra::Cortado) } else { fin }
    }

    fn no_falta_ninguno(&self) -> bool {
        let archivos = cogido(&self.archivos);
        archivos
            .values()
            .all(|a| matches!(a.va, Va::Hecho | Va::Fallido))
    }

    /// Acaba, una sola vez. Lo que ha llegado entero se queda, también si se cortó a medias.
    pub fn cerrar(self: &Arc<Self>, yo: &Arc<Yo>, fallo: Option<Fallo>) {
        if self.cerrada.swap(true, Ordering::AcqRel) {
            return;
        }
        self.corte.cancel();
        self.escriben.close();
        let (suya, yo) = (self.clone(), yo.clone());
        tokio::spawn(async move {
            suya.escriben.wait().await;
            // Mover y borrar miles de archivos puede tardar.
            let _ = tokio::task::spawn_blocking(move || suya.recoger(&yo, fallo)).await;
        });
    }

    fn recoger(&self, yo: &Yo, fallo: Option<Fallo>) {
        let (hechos, son): (Vec<(PathBuf, u64)>, usize) = {
            let archivos = cogido(&self.archivos);
            // También el que está entero y su conexión no llegó a saberlo.
            let hechos = archivos
                .values()
                .filter(|a| a.va == Va::Hecho || a.entero.load(Ordering::Acquire));
            (
                hechos.map(|a| (a.ruta.clone(), a.mide)).collect(),
                archivos.len(),
            )
        };
        let faltan = son - hechos.len();
        let fallo = fallo.filter(|f| faltan > 0 || *f != Fallo::Cortado);
        let puesto = sacar(&self.etapa, &self.destino, &hechos, son, &self.de);
        let _ = std::fs::remove_dir_all(&self.etapa);
        // Solo se va si no queda otro envío dentro.
        let _ = std::fs::remove_dir(self.destino.join(ETAPA));
        let marcha = match (&puesto, fallo) {
            (Ok(_), None) if faltan == 0 => Marcha::Hecho,
            (Err(e), None) if faltan == 0 => Marcha::Fallo(e.clone()),
            (_, fallo) => {
                let motivo = || cogido(&self.motivo).take().unwrap_or(Fallo::Cortado);
                Marcha::Fallo(fallo.unwrap_or_else(motivo))
            }
        };
        let ruta = puesto.ok().flatten();
        yo.dentro().sesiones.remove(&self.id);
        yo.cambiar(self.traslado, |t| {
            t.ficha.marcha = marcha;
            t.ficha.ruta.clone_from(&ruta);
        });
        if let Some(ruta) = ruta {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            // Si nadie escucha, la app se está cerrando: lo que ha llegado está en su carpeta.
            let _ = yo.llegados.send(Llegado {
                traslado: self.traslado,
                sesion: self.id.clone(),
                nombre: nombre.into_owned(),
                bytes: hechos.iter().map(|(_, n)| n).sum(),
                ruta,
                de: self.de.clone(),
            });
        }
    }
}

/// Lo que se está recibiendo. Si se suelta a medias, el archivo vuelve a estar pendiente y su cuenta, a cero.
struct Turno<'a> {
    de: &'a Sesion,
    archivo: &'a str,
    puesto: u64,
    fin: Va,
}

impl Drop for Turno<'_> {
    fn drop(&mut self) {
        let mut archivos = cogido(&self.de.archivos);
        if let Some(a) = archivos.get_mut(self.archivo) {
            a.va = match self.fin {
                Va::Pendiente if a.intentos >= INTENTOS => Va::Fallido,
                fin => fin,
            };
        }
        drop(archivos);
        if self.fin == Va::Hecho {
            self.de.avance.hechos.fetch_add(1, Ordering::Relaxed);
        } else {
            self.de
                .avance
                .bytes
                .fetch_sub(self.puesto, Ordering::Relaxed);
        }
        *cogido(&self.de.ultimo) = Instant::now();
    }
}

/// Crea la carpeta de un envío. Si alguien ha puesto un enlace en su sitio, no se sigue.
fn preparar_etapa(destino: &Path, id: &str) -> Result<PathBuf, Fallo> {
    salud::crear_carpeta_segura(destino)?;
    let raiz = destino.join(ETAPA);
    let mut crear = std::fs::DirBuilder::new();
    crear.mode(0o700);
    match crear.create(&raiz) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if !raiz.symlink_metadata()?.is_dir() {
                return Err(Fallo::Otro(
                    "hay algo en el sitio donde se deja lo que llega".to_owned(),
                ));
            }
        }
        otro => otro?,
    }
    let suya = raiz.join(id);
    crear.create(&suya)?;
    Ok(suya)
}

const SIN_MARCA: &str = "ese disco no deja marcar lo que llega de fuera, y sin la marca macOS no avisa al \
                         abrirlo: elige otra carpeta para las descargas";

/// Escribe lo que va llegando. Un archivo que no acaba bien, o que no se puede marcar, se borra; lo que ya hubiera en su
/// sitio, no.
fn en_disco(
    ruta: &Path,
    marcar: impl Fn(&Path) -> undaload_engines::Result<()>,
    mut llega: mpsc::Receiver<Bytes>,
    sha256: Option<&str>,
    mide: u64,
    cambiado: Option<SystemTime>,
) -> Result<(), NoEntra> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta).map_err(|e| del_disco(&e))?;
    }
    // Nuevo siempre: ni pisa nada ni sigue un enlace. Desde aquí lo ha creado esta vez, y se puede borrar.
    let archivo = File::create_new(ruta).map_err(|e| del_disco(&e))?;
    let hecho = (move || {
        let mut escribe = BufWriter::with_capacity((mide as usize).clamp(4096, 1 << 20), archivo);
        let mut suma = sha256.map(|_| Sha256::new());
        let mut van = 0;
        while let Some(trozo) = llega.blocking_recv() {
            escribe.write_all(&trozo).map_err(|e| del_disco(&e))?;
            van += trozo.len() as u64;
            if let Some(suma) = &mut suma {
                suma.update(&trozo);
            }
        }
        if van != mide {
            return Err(NoEntra::Cortado);
        }
        let archivo = escribe.into_inner().map_err(|e| del_disco(e.error()))?;
        if let (Some(suma), Some(dicha)) = (suma, sha256) {
            let suya: String = suma.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if !suya.eq_ignore_ascii_case(dicha) {
                return Err(NoEntra::OtraHuella);
            }
        }
        if let Some(cuando) = cambiado {
            // La fecha es un detalle: hay discos que no la guardan.
            let _ = archivo.set_modified(cuando);
        }
        drop(archivo);
        // Que macOS sepa que viene de fuera antes de que nadie pueda abrirlo.
        marcar(ruta).map_err(|e| {
            undaload_sistema::diario::anotar("casa", e);
            NoEntra::SinMarca
        })
    })();
    if hecho.is_err() {
        let _ = std::fs::remove_file(ruta);
    }
    hecho
}

fn del_disco(e: &std::io::Error) -> NoEntra {
    undaload_sistema::diario::anotar("casa", e);
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => NoEntra::SinSitio,
        _ => NoEntra::Disco,
    }
}

/// Pasa a la vista lo que ha llegado, sin pisar nada, y dice dónde ha quedado.
fn sacar(
    etapa: &Path,
    destino: &Path,
    hechos: &[(PathBuf, u64)],
    son: usize,
    de: &str,
) -> Result<Option<PathBuf>, Fallo> {
    let Some((primera, _)) = hechos.first() else {
        return Ok(None);
    };
    let arriba = |r: &Path| match r.components().next() {
        Some(Component::Normal(n)) => Some(n.to_owned()),
        _ => None,
    };
    let suya = arriba(primera);
    let juntos = hechos.iter().all(|(r, _)| arriba(r) == suya);
    let (origen, nombre) = match suya {
        // Un archivo solo, o una carpeta con todo dentro: tal cual.
        Some(n) if juntos && (son == 1 || primera.components().count() > 1) => {
            (etapa.join(&n), n.to_string_lossy().into_owned())
        }
        _ => (
            etapa.to_owned(),
            sanear_nombre(&undaload_idioma::tf!(
                "De {quien}",
                quien = de.replace(['/', '\\', ':'], "-")
            )),
        ),
    };
    if origen == etapa {
        // Deja de estar escondida: que se abra como cualquier otra.
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(etapa, std::fs::Permissions::from_mode(0o755))?;
    }
    let (base, extension) = match nombre.rsplit_once('.') {
        Some((b, e)) if origen.is_file() && !b.is_empty() => (b.to_owned(), format!(".{e}")),
        _ => (nombre.clone(), String::new()),
    };
    for n in 1..10_000 {
        let cual = if n == 1 {
            nombre.clone()
        } else {
            format!("{base}-{n}{extension}")
        };
        let ruta = destino.join(cual);
        match mover_si_libre(&origen, &ruta) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            hecho => return Ok(hecho.map(|()| Some(ruta))?),
        }
    }
    Err(Fallo::Otro(
        "no se encontró un nombre libre para lo que ha llegado".to_owned(),
    ))
}

#[cfg(test)]
impl Sesion {
    /// Como queda si la conexión se va con todo ya en el disco y antes de que se pueda contestar.
    pub(crate) fn dejar_entero(&self, archivo: &str, dice: &[u8]) {
        let archivos = cogido(&self.archivos);
        let a = &archivos[archivo];
        assert!(a.va == Va::Pendiente && a.mide == dice.len() as u64);
        std::fs::write(self.etapa.join(&a.ruta), dice).unwrap();
        a.entero.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fallaba al crearlo, porque ya estaba, y la limpieza lo borraba.
    #[test]
    fn lo_que_ya_habia_en_su_sitio_no_se_borra() {
        let base = std::env::temp_dir().join(format!("ya-estaba-{}", crate::escucha::al_azar()));
        std::fs::create_dir_all(&base).unwrap();
        let ruta = base.join("a.bin");
        std::fs::write(&ruta, b"entero").unwrap();
        let (manda, recibe) = mpsc::channel(1);
        manda.try_send(Bytes::from_static(b"hola")).unwrap();
        drop(manda);
        let hecho = en_disco(&ruta, |_| Ok(()), recibe, None, 4, None);
        assert_eq!(hecho, Err(NoEntra::Disco));
        assert_eq!(std::fs::read(&ruta).unwrap(), b"entero");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn lo_que_no_se_puede_marcar_no_se_da_por_recibido() {
        let base = std::env::temp_dir().join(format!("sin-marca-{}", crate::escucha::al_azar()));
        std::fs::create_dir_all(&base).unwrap();
        let ruta = base.join("Viaje/a.bin");
        let llega = || {
            let (manda, recibe) = mpsc::channel(1);
            manda.try_send(Bytes::from_static(b"hola")).unwrap();
            recibe
        };
        let marcar = |r: &Path| -> undaload_engines::Result<()> {
            assert!(r.exists());
            Err("este disco no guarda marcas".into())
        };
        let hecho = en_disco(&ruta, marcar, llega(), None, 4, None);
        assert_eq!(hecho, Err(NoEntra::SinMarca));
        assert!(!ruta.exists(), "no se queda sin ella");
        assert_eq!(en_disco(&ruta, |_| Ok(()), llega(), None, 4, None), Ok(()));
        assert_eq!(std::fs::read(&ruta).unwrap(), b"hola");
        std::fs::remove_dir_all(base).unwrap();
    }
}

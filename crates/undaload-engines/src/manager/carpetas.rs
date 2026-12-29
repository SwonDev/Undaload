//! Las carpetas que la persona comparte con cualquiera, y el límite de las que comparte en privado.
//!
//! Van en una sesión de torrents aparte de la de las descargas, atada a la VPN que se diga: así una carpeta
//! sale por la VPN aunque las descargas no la usen. Con la VPN, ni la red de casa, ni el router, ni eD2k se
//! enteran. Si la VPN se cae, la sesión se corta y la carpeta espera; por la conexión normal no sale nunca sin
//! que la persona lo haya dicho.
//!
//! Los torrents no saben dónde está la carpeta: leen por [`Lector`], que solo da lo que sale.

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use librqbit::api::TorrentIdOrHash;
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{
    BoxStorageFactory, StorageFactory, StorageFactoryExt as _, TorrentStorage,
};
use librqbit::{AddTorrent, AddTorrentOptions, ManagedTorrentShared, TorrentMetadata};
use tokio_util::sync::CancellationToken;
use undaload_compartir::catalogo::{Catalogo, Pieza};
use undaload_compartir::lector::Lector;
use undaload_compartir::ritmo::Ritmo;
use undaload_compartir::torrente::{self, Hecho, Unidad};

use super::EngineManager;
use crate::Result;
use crate::compartir::{TRACKERS_PUBLICOS, codificar_url};
use crate::control::{Cuota, Uso};
use crate::fallos::OFalla as _;
use crate::rqbit::{OpcionesRed, RqbitEngine};

/// Con los torrents por un proxy no hay por dónde entrar: él solo lleva lo que sale de aquí.
pub const SIN_ENTRADA: &str = "los torrents salen por el proxy, y por él nadie puede llegar hasta esta carpeta. Se \
     compartirá cuando los torrents dejen de ir por él";

/// Por dónde sale lo que se comparte con cualquiera.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Salida {
    /// Solo por esta interfaz.
    Vpn(String),
    /// Por la conexión de siempre: lo ha dicho la persona, sabiendo que se verá su dirección.
    Normal,
}

/// Una carpeta que se quiere compartir con cualquiera.
#[derive(Clone, Debug)]
pub struct Publicacion {
    pub carpeta: i64,
    pub nombre: String,
    pub salida: Salida,
    /// También por eD2k. Solo cuenta con [`Salida::Normal`]: no puede ir atado a una VPN.
    pub en_ed2k: bool,
    pub catalogo: Catalogo,
    pub lector: Arc<Lector>,
}

/// Uno de los torrents de una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publicado {
    pub infohash: String,
    pub nombre: String,
    pub bytes: u64,
    pub archivos: usize,
}

impl Publicado {
    /// El enlace que se da a quien se quiera. No lleva nada de este Mac.
    #[must_use]
    pub fn magnet(&self) -> String {
        let rastreadores: String = TRACKERS_PUBLICOS
            .iter()
            .map(|r| format!("&tr={}", codificar_url(r)))
            .collect();
        format!(
            "magnet:?xt=urn:btih:{}&dn={}{rastreadores}",
            self.infohash,
            codificar_url(&self.nombre)
        )
    }
}

/// Cómo está una carpeta pública.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marcha {
    /// Leyéndola para hacer los torrents: cuánto va de cuánto.
    Preparando(u64, u64),
    EnMarcha,
    /// La VPN no está. Si estaba y se ha caído, `true`.
    SinVpn(bool),
    Fallo(String),
}

/// Una carpeta pública, ahora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstadoPublica {
    pub carpeta: i64,
    pub marcha: Marcha,
    pub torrents: Vec<Publicado>,
    /// Bytes por segundo.
    pub sube: u64,
    /// Dado desde que se abrió la app.
    pub dado: u64,
    /// Gente conectada.
    pub gente: usize,
    /// Qué ha pasado con eD2k, si se pidió y no ha podido ser.
    pub aviso_ed2k: Option<String>,
}

struct Puesta {
    que: Publicacion,
    marcha: Marcha,
    torrents: Vec<Publicado>,
    /// Lo dado en sesiones ya cerradas.
    dado: u64,
    aviso_ed2k: Option<String>,
    /// Lo publicado en eD2k, para no repetirlo si no cambia nada.
    en_ed2k: Option<String>,
    /// Corta la preparación si la carpeta cambia o se quita.
    corte: CancellationToken,
}

/// Todas, y los límites de las privadas.
#[derive(Default)]
pub(super) struct Carpetas {
    pub(super) sube: Arc<Ritmo>,
    pub(super) baja: Arc<Ritmo>,
    /// Hay alguna privada en marcha: si no, no se le guarda parte del límite.
    privadas: AtomicBool,
    /// Lo que había pasado la última vez que se miró.
    medida: Mutex<Option<(Instant, u64, u64)>>,
    limite: Mutex<Cuota>,
    puestas: Mutex<HashMap<i64, Puesta>>,
    sesiones: Mutex<HashMap<Salida, RqbitEngine>>,
    /// Qué VPN era la de cada interfaz al abrir su sesión.
    de_quien: Mutex<HashMap<String, Option<String>>>,
    /// Publicar y despublicar, de una en una.
    turno: tokio::sync::Mutex<()>,
    vigilando: AtomicBool,
}

/// Lo que las pruebas dicen que hay en cada interfaz; de lo que no dicen, ella misma.
#[cfg(test)]
static QUIENES: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// Qué VPN hay ahora en esa interfaz, si se puede saber.
async fn quien_es(vpn: String) -> Option<String> {
    #[cfg(test)]
    return match cogido(&QUIENES).as_ref().and_then(|q| q.get(&vpn)) {
        Some(dicho) => dicho.clone(),
        None => Some(vpn),
    };
    #[cfg(not(test))]
    tokio::task::spawn_blocking(move || {
        let hay = undaload_sistema::tuneles::hay()?;
        hay.into_iter().find(|t| t.interfaz == vpn)?.sena
    })
    .await
    .ok()?
}

fn cogido<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Carpetas {
    pub(super) fn hay_privadas(&self) -> bool {
        self.privadas.load(Ordering::Acquire)
    }

    pub(super) fn hay_publicas(&self) -> bool {
        !cogido(&self.sesiones).is_empty()
    }

    /// Lo que están haciendo las privadas y las públicas.
    pub(super) fn usos(&self) -> [Uso; 2] {
        let (sube, baja, ahora) = (self.sube.pasado(), self.baja.pasado(), Instant::now());
        let antes = cogido(&self.medida).replace((ahora, sube, baja));
        let por_segundo = |de: u64, a: u64| {
            antes.map_or(0, |(cuando, ..)| {
                let s = ahora.duration_since(cuando).as_secs_f64().max(0.05);
                (a.saturating_sub(de) as f64 / s) as u64
            })
        };
        let (subia, bajaba) = antes.map_or((sube, baja), |(_, s, b)| (s, b));
        let (subida, bajada) = (por_segundo(subia, sube), por_segundo(bajaba, baja));
        let privadas = Uso {
            existe: self.hay_privadas(),
            baja: bajada > 0,
            sube: subida > 0,
            bajada,
            subida,
        };
        let de_todas: u64 = cogido(&self.sesiones)
            .values()
            .flat_map(RqbitEngine::listar)
            .filter_map(|t| t.subida)
            .sum();
        let publicas = Uso {
            existe: self.hay_publicas(),
            sube: de_todas > 0,
            subida: de_todas,
            ..Uso::default()
        };
        [privadas, publicas]
    }

    pub(super) fn limitar(&self, privadas: Cuota, publicas: Cuota) {
        self.sube.fijar(privadas.subida);
        self.baja.fijar(privadas.bajada);
        *cogido(&self.limite) = publicas;
        self.repartir_publicas();
    }

    /// Con dos sesiones, la mitad para cada una.
    fn repartir_publicas(&self) {
        let limite = *cogido(&self.limite);
        let sesiones = cogido(&self.sesiones);
        let cuantas = u32::try_from(sesiones.len().max(1)).unwrap_or(1);
        let parte = limite
            .subida
            .and_then(|s| std::num::NonZeroU32::new((s.get() / cuantas).max(1)));
        for sesion in sesiones.values() {
            sesion.limites(limite.bajada, parte);
        }
    }
}

/// Da a un torrent lo que sale de la carpeta. Ni escribe ni borra.
struct Almacen {
    lector: Arc<Lector>,
    piezas: Arc<Vec<Arc<Pieza>>>,
}

impl Clone for Almacen {
    fn clone(&self) -> Self {
        Self {
            lector: Arc::clone(&self.lector),
            piezas: Arc::clone(&self.piezas),
        }
    }
}

impl StorageFactory for Almacen {
    type Storage = Self;

    fn create(&self, _: &ManagedTorrentShared, meta: &TorrentMetadata) -> anyhow::Result<Self> {
        let iguales = meta.file_infos.len() == self.piezas.len()
            && meta
                .file_infos
                .iter()
                .zip(self.piezas.iter())
                .all(|(f, p)| f.len == p.huella.tamano);
        anyhow::ensure!(iguales, "el torrent no es el de esta carpeta");
        Ok(self.clone())
    }

    /// La sesión se niega a apuntar en su lista lo que no se lee del disco, y sin lista no hay forma de
    /// decirle que lo dado ya está comprobado. Esa lista no se usa: se borra en [`EngineManager::sesion_publica`].
    fn is_type_id(&self, cual: TypeId) -> bool {
        cual == TypeId::of::<FilesystemStorageFactory>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl TorrentStorage for Almacen {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }

    fn pread_exact(&self, archivo: usize, desde: u64, a: &mut [u8]) -> anyhow::Result<()> {
        let pieza = self
            .piezas
            .get(archivo)
            .ok_or_else(|| anyhow::anyhow!("no hay tantos archivos"))?;
        a.copy_from_slice(&self.lector.leer(pieza, desde, a.len())?);
        Ok(())
    }

    fn pwrite_all(&self, _: usize, _: u64, _: &[u8]) -> anyhow::Result<()> {
        anyhow::bail!("la carpeta de la persona no se escribe")
    }

    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, _: usize, _: u64) -> anyhow::Result<()> {
        Ok(())
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(self.clone()))
    }
}

/// Cada cuánto se mira si la VPN sigue. Lo que sale está atado a ella y no necesita esto para pararse: es
/// para decirlo pronto y para volver cuando vuelva.
const REVISION: Duration = Duration::from_secs(1);

impl EngineManager {
    /// Por aquí pasa lo que suben las carpetas privadas, con el límite de todos.
    #[must_use]
    pub fn ritmo_de_subida(&self) -> Arc<Ritmo> {
        Arc::clone(&self.inner.carpetas.sube)
    }

    /// Y lo que se baja de las de otros.
    #[must_use]
    pub fn ritmo_de_bajada(&self) -> Arc<Ritmo> {
        Arc::clone(&self.inner.carpetas.baja)
    }

    /// Si hay alguna carpeta privada en marcha.
    pub fn con_privadas(&self, hay: bool) {
        self.inner.carpetas.privadas.store(hay, Ordering::Release);
    }

    fn casa_de_publicas(&self) -> Result<PathBuf> {
        self.inner
            .rqbit_sesion
            .as_deref()
            .map(|s| s.with_file_name("carpetas"))
            .ok_or_else(|| "no hay dónde guardar los torrents de las carpetas".into())
    }

    /// Comparte una carpeta con cualquiera, o pone al día la que ya se compartía: lo que no ha cambiado sigue
    /// igual. Vuelve cuando está en marcha o se sabe por qué no.
    pub async fn publicar(&self, que: Publicacion) {
        let (carpeta, corte) = (que.carpeta, CancellationToken::new());
        {
            let mut puestas = cogido(&self.inner.carpetas.puestas);
            let antes = puestas.remove(&carpeta);
            if let Some(antes) = &antes {
                antes.corte.cancel();
            }
            let (torrents, dado, en_ed2k, aviso_ed2k) = antes
                .map(|a| (a.torrents, a.dado, a.en_ed2k, a.aviso_ed2k))
                .unwrap_or_default();
            puestas.insert(
                carpeta,
                Puesta {
                    marcha: Marcha::Preparando(0, que.catalogo.bytes()),
                    corte: corte.clone(),
                    que,
                    torrents,
                    dado,
                    aviso_ed2k,
                    en_ed2k,
                },
            );
        }
        self.poner_en_marcha(carpeta, &corte).await;
        self.vigilar_publicas();
    }

    async fn poner_en_marcha(&self, carpeta: i64, corte: &CancellationToken) {
        let _turno = self.inner.carpetas.turno.lock().await;
        if corte.is_cancelled() {
            return;
        }
        let marcha = match self.intentar(carpeta, corte).await {
            Ok(marcha) => marcha,
            Err(e) => Marcha::Fallo(crate::fallos::en_frase(e)),
        };
        if corte.is_cancelled() {
            return;
        }
        if let Some(puesta) = cogido(&self.inner.carpetas.puestas).get_mut(&carpeta) {
            puesta.marcha = marcha;
        }
        self.soltar_sesiones_vacias().await;
    }

    async fn intentar(&self, carpeta: i64, corte: &CancellationToken) -> Result<Marcha> {
        let Some(que) = cogido(&self.inner.carpetas.puestas)
            .get(&carpeta)
            .map(|p| p.que.clone())
        else {
            return Ok(Marcha::EnMarcha);
        };
        self.exigir_salida()?;
        // Con una salida elegida para todos los torrents, no hay otra. Tampoco una VPN: se saltaría el proxy.
        match (&que.salida, self.interfaz_vpn()) {
            (_, Some(por)) if undaload_sources::net::proxy::lo_es(&por) => {
                return Err(SIN_ENTRADA.into());
            }
            (Salida::Normal, Some(vpn)) => {
                return Err(
                    format!("todo lo de Undaload sale solo por {vpn}: la carpeta también").into(),
                );
            }
            _ => {}
        }
        // Los torrents se hacen antes de saber si está la VPN: leer la carpeta no sale de aquí.
        let hechos = self.hacer_torrents(&que, corte).await?;
        // De la otra salida, fuera antes de nada.
        self.quitar_de_otras(&que, &HashSet::new()).await;
        let Some(motor) = self.sesion_publica(&que.salida).await? else {
            return Ok(Marcha::SinVpn(false));
        };
        let quedan: HashSet<String> = hechos.iter().map(|(p, ..)| p.infohash.clone()).collect();
        let ya: HashSet<String> = motor.listar().into_iter().map(|t| t.infohash).collect();
        for (publicado, unidad, bytes) in &hechos {
            if !ya.contains(&publicado.infohash) {
                sembrar(&motor, &que.lector, unidad, publicado, bytes.clone()).await?;
            }
        }
        self.quitar_de_otras(&que, &quedan).await;
        let torrents = hechos.into_iter().map(|(p, ..)| p).collect();
        if let Some(puesta) = cogido(&self.inner.carpetas.puestas).get_mut(&carpeta) {
            puesta.torrents = torrents;
        }
        self.en_ed2k(&que).await;
        Ok(Marcha::EnMarcha)
    }

    /// Quita de las sesiones los torrents de esta carpeta que no estén entre los que `quedan` en la suya.
    async fn quitar_de_otras(&self, que: &Publicacion, quedan: &HashSet<String>) {
        let suyos: Vec<String> = cogido(&self.inner.carpetas.puestas)
            .get(&que.carpeta)
            .map(|p| p.torrents.iter().map(|t| t.infohash.clone()).collect())
            .unwrap_or_default();
        // Dos carpetas pueden llevar lo mismo: el torrent es uno.
        let ajenos = self.los_de_otras(que.carpeta);
        let sesiones: Vec<(Salida, RqbitEngine)> = cogido(&self.inner.carpetas.sesiones)
            .iter()
            .map(|(s, m)| (s.clone(), m.clone()))
            .collect();
        for (salida, motor) in sesiones {
            for hash in &suyos {
                let es_la_suya = salida == que.salida;
                if es_la_suya && (quedan.is_empty() || quedan.contains(hash))
                    || ajenos.contains(hash)
                {
                    continue;
                }
                self.sumar_y_quitar(&motor, que.carpeta, hash).await;
            }
        }
    }

    fn los_de_otras(&self, carpeta: i64) -> HashSet<String> {
        cogido(&self.inner.carpetas.puestas)
            .iter()
            .filter(|(c, _)| **c != carpeta)
            .flat_map(|(_, p)| p.torrents.iter().map(|t| t.infohash.clone()))
            .collect()
    }

    async fn sumar_y_quitar(&self, motor: &RqbitEngine, carpeta: i64, hash: &str) {
        let dado = motor
            .listar()
            .iter()
            .find(|t| t.infohash == hash)
            .and_then(|t| t.subido)
            .unwrap_or(0);
        if let Some(p) = cogido(&self.inner.carpetas.puestas).get_mut(&carpeta) {
            p.dado += dado;
        }
        if let Ok(id) = TorrentIdOrHash::parse(hash) {
            let _ = motor.session().delete(id, false).await;
        }
    }

    async fn hacer_torrents(
        &self,
        que: &Publicacion,
        corte: &CancellationToken,
    ) -> Result<Vec<(Publicado, Unidad, Vec<u8>)>> {
        let guardados = self.casa_de_publicas()?.join("torrents");
        std::fs::create_dir_all(&guardados)?;
        let unidades = torrente::repartir(&que.catalogo, &que.nombre);
        let total: u64 = unidades.iter().map(Unidad::bytes).sum();
        let leido = Arc::new(AtomicU64::new(0));
        let mut hechos = Vec::with_capacity(unidades.len());
        for unidad in unidades {
            let en = guardados.join(format!("{}-{}.torrent", que.carpeta, unidad.sello()));
            let base = leido.fetch_add(unidad.bytes(), Ordering::Relaxed);
            let (lector, corte, manager, carpeta) = (
                Arc::clone(&que.lector),
                corte.clone(),
                self.clone(),
                que.carpeta,
            );
            // Leer cientos de gigas lleva su rato: fuera del motor asíncrono y diciendo por dónde va.
            let (unidad, hecho) = tokio::task::spawn_blocking(move || -> Result<_> {
                if let Some(hecho) = std::fs::read(&en).ok().and_then(Hecho::leer) {
                    return Ok((unidad, hecho));
                }
                let seguir = |van: u64| {
                    if let Some(p) = cogido(&manager.inner.carpetas.puestas).get_mut(&carpeta) {
                        p.marcha = Marcha::Preparando(base + van, total);
                    }
                    !corte.is_cancelled()
                };
                let hecho = torrente::hacer(&unidad, &lector, TRACKERS_PUBLICOS, &seguir)
                    .o_falla("Algo de la carpeta ha cambiado mientras se preparaba")?;
                let a_medias = en.with_extension("nuevo");
                std::fs::write(&a_medias, &hecho.bytes)?;
                std::fs::rename(a_medias, &en)?;
                Ok((unidad, hecho))
            })
            .await??;
            let publicado = Publicado {
                infohash: hecho.infohash,
                nombre: unidad.nombre.clone(),
                bytes: unidad.bytes(),
                archivos: unidad.piezas.len(),
            };
            hechos.push((publicado, unidad, hecho.bytes));
        }
        Ok(hechos)
    }

    /// La sesión de esa salida, abierta si hace falta. Nada si su VPN no está.
    async fn sesion_publica(&self, salida: &Salida) -> Result<Option<RqbitEngine>> {
        if let Some(motor) = cogido(&self.inner.carpetas.sesiones).get(salida) {
            return Ok(Some(motor.clone()));
        }
        let (interfaz, nombre) = match salida {
            Salida::Vpn(vpn) => {
                if !RqbitEngine::interfaz_esta(vpn) {
                    return Ok(None);
                }
                (Some(vpn.clone()), "vpn")
            }
            Salida::Normal => (None, "normal"),
        };
        let sesion = self.casa_de_publicas()?.join(nombre);
        // Lo que se comparte lo dicen las carpetas, no lo que quedara de la otra vez.
        let _ = std::fs::remove_file(sesion.join("session.json"));
        let red = OpcionesRed {
            interfaz,
            upnp: false,
            sin_casa: true,
            ..OpcionesRed::default()
        };
        let bloqueo = self.bloqueo_para_la_sesion().await;
        let motor = RqbitEngine::persistente_hasta(
            sesion.join("nada"),
            &sesion,
            red,
            bloqueo,
            self.corte_de_red(),
            None,
        )
        .await?;
        if let Salida::Vpn(vpn) = salida {
            let suya = quien_es(vpn.clone()).await;
            cogido(&self.inner.carpetas.de_quien).insert(vpn.clone(), suya);
        }
        cogido(&self.inner.carpetas.sesiones).insert(salida.clone(), motor.clone());
        self.inner.carpetas.repartir_publicas();
        Ok(Some(motor))
    }

    /// Deja de compartir una carpeta. Lo que hubiera de ella en las sesiones y en eD2k se va.
    pub async fn despublicar(&self, carpeta: i64) {
        let Some(corte) = cogido(&self.inner.carpetas.puestas)
            .get(&carpeta)
            .map(|p| p.corte.clone())
        else {
            return;
        };
        corte.cancel();
        let _turno = self.inner.carpetas.turno.lock().await;
        let ajenos = self.los_de_otras(carpeta);
        let Some(puesta) = cogido(&self.inner.carpetas.puestas).remove(&carpeta) else {
            return;
        };
        let sesiones: Vec<RqbitEngine> = cogido(&self.inner.carpetas.sesiones)
            .values()
            .cloned()
            .collect();
        for motor in sesiones {
            for t in puesta
                .torrents
                .iter()
                .filter(|t| !ajenos.contains(&t.infohash))
            {
                if let Ok(id) = TorrentIdOrHash::parse(&t.infohash) {
                    let _ = motor.session().delete(id, false).await;
                }
            }
        }
        if puesta.en_ed2k.is_some() {
            self.quitar_de_ed2k(carpeta).await;
        }
        self.soltar_sesiones_vacias().await;
    }

    /// Borra los torrents guardados de una carpeta que ya no se comparte. Después de [`Self::despublicar`].
    pub fn olvidar_publica(&self, carpeta: i64) {
        let Ok(guardados) = self.casa_de_publicas().map(|c| c.join("torrents")) else {
            return;
        };
        let suyo = format!("{carpeta}-");
        for entrada in std::fs::read_dir(guardados).into_iter().flatten().flatten() {
            if entrada.file_name().to_string_lossy().starts_with(&suyo) {
                let _ = std::fs::remove_file(entrada.path());
            }
        }
    }

    /// Una sesión sin nada que dar sobra: sigue teniendo un puerto abierto y hablando con la DHT.
    async fn soltar_sesiones_vacias(&self) {
        let usadas: HashSet<Salida> = cogido(&self.inner.carpetas.puestas)
            .values()
            .map(|p| p.que.salida.clone())
            .collect();
        cogido(&self.inner.carpetas.de_quien)
            .retain(|vpn, _| usadas.contains(&Salida::Vpn(vpn.clone())));
        let sobran: Vec<RqbitEngine> = cogido(&self.inner.carpetas.sesiones)
            .extract_if(|s, _| !usadas.contains(s))
            .map(|(_, m)| m)
            .collect();
        for motor in sobran {
            motor.cerrar().await;
        }
        self.inner.carpetas.repartir_publicas();
    }

    /// Cómo está cada carpeta pública.
    #[must_use]
    pub fn publicadas(&self) -> Vec<EstadoPublica> {
        let listas: HashMap<Salida, Vec<crate::engine::Transferencia>> =
            cogido(&self.inner.carpetas.sesiones)
                .iter()
                .map(|(s, m)| (s.clone(), m.listar()))
                .collect();
        cogido(&self.inner.carpetas.puestas)
            .values()
            .map(|p| {
                let hashes: HashSet<&str> =
                    p.torrents.iter().map(|t| t.infohash.as_str()).collect();
                let suyos: Vec<_> = listas
                    .get(&p.que.salida)
                    .into_iter()
                    .flatten()
                    .filter(|t| hashes.contains(t.infohash.as_str()))
                    .collect();
                EstadoPublica {
                    carpeta: p.que.carpeta,
                    marcha: p.marcha.clone(),
                    torrents: p.torrents.clone(),
                    sube: suyos.iter().filter_map(|t| t.subida).sum(),
                    dado: p.dado + suyos.iter().filter_map(|t| t.subido).sum::<u64>(),
                    gente: suyos
                        .iter()
                        .filter_map(|t| t.pares)
                        .map(|n| n as usize)
                        .sum(),
                    aviso_ed2k: p.aviso_ed2k.clone(),
                }
            })
            .collect()
    }

    /// Mira cada poco si las VPN siguen ahí. Acaba cuando no queda ninguna carpeta que dependa de una.
    fn vigilar_publicas(&self) {
        if self.inner.carpetas.vigilando.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some(asa) = self.ejecutor() else {
            self.inner
                .carpetas
                .vigilando
                .store(false, Ordering::Release);
            return;
        };
        let yo = self.clone();
        asa.spawn(async move {
            loop {
                tokio::time::sleep(REVISION).await;
                let vpns: HashSet<String> = cogido(&yo.inner.carpetas.puestas)
                    .values()
                    .filter_map(|p| match &p.que.salida {
                        Salida::Vpn(v) => Some(v.clone()),
                        Salida::Normal => None,
                    })
                    .collect();
                if vpns.is_empty() || yo.exigir_abierta().is_err() {
                    yo.inner.carpetas.vigilando.store(false, Ordering::Release);
                    return;
                }
                for vpn in vpns {
                    yo.revisar_vpn(vpn).await;
                }
            }
        });
    }

    async fn revisar_vpn(&self, vpn: String) {
        let salida = Salida::Vpn(vpn);
        let Salida::Vpn(nombre) = &salida else { return };
        let abierta = cogido(&self.inner.carpetas.sesiones).get(&salida).cloned();
        let esta = RqbitEngine::interfaz_esta(nombre);
        if let Some(motor) = abierta {
            if esta
                && !motor.interfaz_renovada()
                && !motor.session().cancellation_token().is_cancelled()
            {
                return;
            }
            // Caída, o ha vuelto con otra dirección: lo de antes se corta en el acto.
            motor.cortar();
            self.guardar_lo_dado(&salida, &motor);
            cogido(&self.inner.carpetas.sesiones).remove(&salida);
            for p in cogido(&self.inner.carpetas.puestas).values_mut() {
                if p.que.salida == salida && p.marcha == Marcha::EnMarcha {
                    p.marcha = Marcha::SinVpn(true);
                }
            }
            motor.cerrar().await;
        }
        if !esta || !self.es_la_misma(nombre).await {
            return;
        }
        let esperan: Vec<(i64, CancellationToken)> = cogido(&self.inner.carpetas.puestas)
            .iter()
            .filter(|(_, p)| p.que.salida == salida && matches!(p.marcha, Marcha::SinVpn(_)))
            .map(|(c, p)| (*c, p.corte.clone()))
            .collect();
        for (carpeta, corte) in esperan {
            self.poner_en_marcha(carpeta, &corte).await;
        }
    }

    /// ¿Es la que hay ahora en esa interfaz la VPN por la que salían las carpetas? El número se lo puede quedar otra.
    async fn es_la_misma(&self, vpn: &str) -> bool {
        let Some(antes) = cogido(&self.inner.carpetas.de_quien).get(vpn).cloned() else {
            // Aún no ha salido nada por ella: la acaban de elegir.
            return true;
        };
        antes.is_some() && quien_es(vpn.to_owned()).await == antes
    }

    fn guardar_lo_dado(&self, salida: &Salida, motor: &RqbitEngine) {
        let lista = motor.listar();
        for p in cogido(&self.inner.carpetas.puestas).values_mut() {
            if p.que.salida != *salida {
                continue;
            }
            p.dado += lista
                .iter()
                .filter(|t| p.torrents.iter().any(|s| s.infohash == t.infohash))
                .filter_map(|t| t.subido)
                .sum::<u64>();
        }
    }

    /// Al cerrar la app.
    pub(super) async fn cerrar_publicas(&self) {
        let todas: Vec<RqbitEngine> = cogido(&self.inner.carpetas.sesiones)
            .drain()
            .map(|(_, m)| m)
            .collect();
        for motor in todas {
            motor.cerrar().await;
        }
    }

    /// La publica en eD2k, o la quita si ya no toca. Lo que diga se cuenta aparte: el torrent sigue.
    async fn en_ed2k(&self, que: &Publicacion) {
        let quiere = que.en_ed2k && que.salida == Salida::Normal;
        let sello = format!("{}-{}", que.catalogo.version(), que.nombre);
        let tenia = cogido(&self.inner.carpetas.puestas)
            .get(&que.carpeta)
            .and_then(|p| p.en_ed2k.clone());
        if !quiere {
            if tenia.is_some() {
                self.quitar_de_ed2k(que.carpeta).await;
            }
            self.apuntar_ed2k(que.carpeta, None, None);
            return;
        }
        if tenia.as_ref() == Some(&sello) {
            return;
        }
        match self.poner_en_ed2k(que).await {
            Ok(()) => self.apuntar_ed2k(que.carpeta, Some(sello), None),
            Err(e) => {
                let motivo = crate::fallos::en_frase(e);
                self.apuntar_ed2k(que.carpeta, None, Some(motivo));
            }
        }
    }

    fn apuntar_ed2k(&self, carpeta: i64, puesto: Option<String>, aviso: Option<String>) {
        if let Some(p) = cogido(&self.inner.carpetas.puestas).get_mut(&carpeta) {
            (p.en_ed2k, p.aviso_ed2k) = (puesto, aviso);
        }
    }

    fn escaparate_ed2k(&self, carpeta: i64) -> Result<PathBuf> {
        Ok(self
            .raiz_compartidos_ed2k()?
            .join(format!("carpeta-{carpeta}")))
    }

    pub(super) async fn quitar_de_ed2k(&self, carpeta: i64) {
        let Ok(suya) = self.escaparate_ed2k(carpeta) else {
            return;
        };
        // Sin la carpeta no queda nada que servir, conteste aMule o no.
        let _ = std::fs::remove_dir_all(&suya);
        if let Ok(cliente) = self.amule_cliente().await {
            let _ = cliente.dejar_de_compartir_carpeta(&suya).await;
        }
    }

    /// aMule solo sabe compartir carpetas: se le hace una con clones de lo que sale, que no ocupan.
    async fn poner_en_ed2k(&self, que: &Publicacion) -> Result<()> {
        let cliente = self
            .inner
            .amule_cliente
            .lock()
            .await
            .clone()
            .ok_or("eD2k no está en marcha")?;
        let (suya, piezas, lector) = (
            self.escaparate_ed2k(que.carpeta)?,
            Arc::clone(que.catalogo.piezas()),
            Arc::clone(&que.lector),
        );
        let en = suya.clone();
        let hecho = tokio::task::spawn_blocking(move || -> Result<()> {
            if en.exists() {
                std::fs::remove_dir_all(&en)?;
            }
            std::fs::create_dir_all(&en)?;
            for pieza in piezas.values() {
                let destino = en.join(&pieza.fuera);
                if let Some(padre) = destino.parent() {
                    std::fs::create_dir_all(padre)?;
                }
                lector
                    .clonar(pieza, &destino)
                    .o_falla("eD2k necesita que la carpeta esté en el disco de Undaload")?;
            }
            Ok(())
        })
        .await?;
        let fin = match hecho {
            Ok(()) => cliente.compartir_carpeta(&suya, true).await,
            Err(e) => Err(e),
        };
        if fin.is_err() {
            let _ = std::fs::remove_dir_all(&suya);
        }
        fin
    }
}

async fn sembrar(
    motor: &RqbitEngine,
    lector: &Arc<Lector>,
    unidad: &Unidad,
    publicado: &Publicado,
    bytes: Vec<u8>,
) -> Result<()> {
    // Las huellas acaban de salir de estos archivos, y el sello dice que no han cambiado: comprobarlos otra
    // vez sería leer la carpeta entera cada vez que se abre la app.
    let TorrentIdOrHash::Hash(hash) =
        TorrentIdOrHash::parse(&publicado.infohash).o_falla("No se pudo preparar el torrent")?
    else {
        return Err("el torrent no tiene huella".into());
    };
    motor
        .session()
        .assume_complete(hash, unidad.partes())
        .await
        .o_falla("No se pudo preparar el torrent")?;
    let almacen = Almacen {
        lector: Arc::clone(lector),
        piezas: Arc::new(unidad.piezas.clone()),
    };
    let opciones = AddTorrentOptions {
        seed_only: true,
        overwrite: true,
        trust_fastresume: true,
        storage_factory: Some(almacen.boxed()),
        ..AddTorrentOptions::default()
    };
    motor
        .session()
        .add_torrent(AddTorrent::from_bytes(bytes), Some(opciones))
        .await
        .o_falla("No se pudo compartir")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::pruebas::{gestor, opciones_local_aislada};
    use undaload_compartir::catalogo::{Memoria, Opciones, mirar};
    use undaload_compartir::raiz::Raiz;

    struct Casa(PathBuf);

    impl Casa {
        fn nueva(para: &str) -> Self {
            let b = std::env::temp_dir()
                .join(format!("undaload-publica-{para}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            std::fs::create_dir_all(b.join("suya")).expect("carpeta");
            Self(b.canonicalize().expect("carpeta"))
        }

        fn poner(&self, r: &str, datos: &[u8]) {
            let ruta = self.0.join("suya").join(r);
            std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
            std::fs::write(ruta, datos).expect("archivo");
        }

        fn publicacion(&self, salida: Salida) -> Publicacion {
            let raiz = Raiz::nueva(&self.0.join("suya")).expect("raíz");
            let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).expect("mirar");
            let mut catalogo = Catalogo::nuevo([1; 16]);
            catalogo.poner(&mirada, &Opciones::default(), None);
            Publicacion {
                carpeta: 1,
                nombre: "suya".into(),
                salida,
                en_ed2k: false,
                catalogo,
                lector: Arc::new(Lector::nuevo(raiz)),
            }
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn unica(m: &EngineManager) -> EstadoPublica {
        let mut todas = m.publicadas();
        assert_eq!(todas.len(), 1);
        todas.remove(0)
    }

    async fn hasta(m: &EngineManager, quiero: Marcha) {
        for _ in 0..200 {
            if unica(m).marcha == quiero {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("sigue en {:?} y no en {quiero:?}", unica(m).marcha);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cualquiera_se_lleva_lo_que_sale_y_nada_mas() {
        let casa = Casa::nueva("da");
        casa.poner("Viaje/peli.bin", &vec![7; 300_000]);
        casa.poner("Viaje/nota.txt", b"hola");
        casa.poner("Viaje/.env", b"CLAVE=1");
        casa.poner("suelto.txt", b"suelto");
        let m = gestor(&casa.0.join("mia"));
        m.publicar(casa.publicacion(Salida::Normal)).await;
        let e = unica(&m);
        assert_eq!(e.marcha, Marcha::EnMarcha);
        let nombres: Vec<_> = e
            .torrents
            .iter()
            .map(|t| (t.nombre.as_str(), t.archivos))
            .collect();
        assert_eq!(nombres, [("Viaje", 2), ("suelto.txt", 1)]);
        assert!(e.torrents[0].magnet().starts_with("magnet:?xt=urn:btih:"));
        assert!(
            m.listar().await.expect("lista").is_empty(),
            "no salen entre las descargas"
        );

        let puerto = cogido(&m.inner.carpetas.sesiones)[&Salida::Normal]
            .puerto_escucha()
            .expect("puerto");
        let otro = RqbitEngine::nueva_con_opciones(casa.0.join("otro"), opciones_local_aislada())
            .await
            .expect("quien baja");
        let magnet = format!(
            "magnet:?xt=urn:btih:{}&x.pe=127.0.0.1:{puerto}",
            e.torrents[0].infohash
        );
        let id = otro.agregar_magnet(&magnet).await.expect("alta");
        for _ in 0..200 {
            if otro
                .listar()
                .iter()
                .any(|t| t.infohash == id && t.terminada())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let suya = casa.0.join("otro/Viaje");
        assert_eq!(
            std::fs::read(suya.join("peli.bin")).expect("ha llegado"),
            vec![7; 300_000]
        );
        assert!(suya.join("nota.txt").exists() && !suya.join(".env").exists());
        assert!(unica(&m).dado >= 300_000);

        // Al cambiar algo solo se rehace lo suyo, y lo dado se conserva.
        casa.poner("suelto.txt", b"otro suelto");
        m.publicar(casa.publicacion(Salida::Normal)).await;
        let ahora = unica(&m);
        assert_eq!(ahora.torrents[0], e.torrents[0]);
        assert_ne!(ahora.torrents[1].infohash, e.torrents[1].infohash);
        assert!(ahora.dado >= 300_000);
        assert_eq!(
            cogido(&m.inner.carpetas.sesiones)[&Salida::Normal]
                .listar()
                .len(),
            2
        );

        let guardados = casa.0.join("mia/carpetas/torrents");
        let cuantos = || std::fs::read_dir(&guardados).expect("torrents").count();
        assert_eq!(cuantos(), 3);
        m.despublicar(1).await;
        m.olvidar_publica(1);
        assert_eq!(cuantos(), 0);
        assert!(m.publicadas().is_empty());
        assert!(
            !m.inner.carpetas.hay_publicas(),
            "sin carpetas no queda ninguna sesión"
        );
        otro.cerrar().await;
        m.cerrar().await;
    }

    /// Con alguien bajando, la app lleva la carpeta a otro sitio. Quien la lee es el mismo en todas las publicaciones: los
    /// torrents que ya se estaban dando no se vuelven a poner.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_moverla_quien_la_baja_sigue_con_el_mismo_torrent() {
        let casa = Casa::nueva("mueve");
        let peli: Vec<u8> = (0..6_000_000_u32).map(|n| (n / 7) as u8).collect();
        casa.poner("Viaje/peli.bin", &peli);
        casa.poner("Viaje/nota.txt", b"hola");
        casa.poner("suelto.txt", b"suelto");
        let m = gestor(&casa.0.join("mia"));
        let primera = casa.publicacion(Salida::Normal);
        let lector = Arc::clone(&primera.lector);
        m.publicar(primera).await;
        let viaje = unica(&m).torrents[0].clone();
        casa.poner("suelto.txt", b"otro suelto");
        let segunda = Publicacion {
            lector: Arc::clone(&lector),
            ..casa.publicacion(Salida::Normal)
        };
        m.publicar(segunda).await;
        assert_eq!(unica(&m).torrents[0], viaje);

        let puerto = cogido(&m.inner.carpetas.sesiones)[&Salida::Normal]
            .puerto_escucha()
            .expect("puerto");
        let otro = RqbitEngine::nueva_con_opciones(casa.0.join("otro"), opciones_local_aislada())
            .await
            .expect("quien baja");
        otro.limites(std::num::NonZeroU32::new(1_500_000), None);
        let magnet = format!(
            "magnet:?xt=urn:btih:{}&x.pe=127.0.0.1:{puerto}",
            viaje.infohash
        );
        let id = otro.agregar_magnet(&magnet).await.expect("alta");
        let hecho = || otro.progreso_bytes(&id).map_or(0, |(hecho, _)| hecho);
        for _ in 0..200 {
            if hecho() > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!((1..6_000_000).contains(&hecho()), "a mitad: {}", hecho());

        let mut mudanzas = m.store().mudanzas();
        let quien = Arc::clone(&lector);
        let avisado = tokio::spawn(async move {
            let (_, a) = mudanzas.recv().await.expect("se dice");
            quien.mudar(Raiz::nueva(&a).expect("está"));
        });
        let cambio = crate::manager::CambioDeSitio {
            de: casa.0.join("suya"),
            carpeta: casa.0.join("alli"),
            nombre: "La de verano".into(),
        };
        m.cambiar_de_sitio("Mover", vec![cambio], |_, _| {})
            .await
            .expect("se mueve");
        avisado.await.expect("avisado");
        assert!(!casa.0.join("suya").exists() && hecho() < 6_000_000);
        for _ in 0..400 {
            if otro
                .listar()
                .iter()
                .any(|t| t.infohash == id && t.terminada())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let llegada = std::fs::read(casa.0.join("otro/Viaje/peli.bin")).expect("ha llegado");
        assert!(llegada == peli, "llega entera");
        assert_eq!(unica(&m).marcha, Marcha::EnMarcha);
        otro.cerrar().await;
        m.cerrar().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sin_su_vpn_no_sale_y_al_caerse_se_corta() {
        let casa = Casa::nueva("vpn");
        casa.poner("a.txt", b"hola");
        let m = gestor(&casa.0.join("mia"));
        m.publicar(casa.publicacion(Salida::Vpn("utun-que-no-hay".into())))
            .await;
        assert_eq!(unica(&m).marcha, Marcha::SinVpn(false));
        assert!(!m.inner.carpetas.hay_publicas(), "ni sesión ni puerto");

        // `lo0` hace de VPN.
        let vpn = Salida::Vpn("lo0".into());
        m.publicar(casa.publicacion(vpn.clone())).await;
        assert_eq!(unica(&m).marcha, Marcha::EnMarcha);
        let motor = cogido(&m.inner.carpetas.sesiones)[&vpn].clone();
        let (puerto, corte) = (
            motor.puerto_escucha().expect("puerto"),
            motor.session().cancellation_token().clone(),
        );
        drop(motor);
        crate::rqbit::CAIDAS
            .lock()
            .expect("caídas")
            .push("lo0".into());
        hasta(&m, Marcha::SinVpn(true)).await;
        assert!(corte.is_cancelled());
        assert!(!m.inner.carpetas.hay_publicas(), "ni por otra");
        for _ in 0..40 {
            if std::net::TcpStream::connect(("127.0.0.1", puerto)).is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", puerto)).is_err(),
            "ya no escucha"
        );
        // En su número hay ahora otra, o no se sabe cuál: por esa no sale.
        for otra in [Some("otra".to_owned()), None] {
            cogido(&QUIENES)
                .get_or_insert_default()
                .insert("lo0".into(), otra);
            crate::rqbit::CAIDAS.lock().expect("caídas").clear();
            tokio::time::sleep(REVISION * 3).await;
            assert_eq!(unica(&m).marcha, Marcha::SinVpn(true));
            assert!(!m.inner.carpetas.hay_publicas(), "sale por otra VPN");
        }
        *cogido(&QUIENES) = None;
        hasta(&m, Marcha::EnMarcha).await;
        m.cerrar().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn con_una_vpn_para_todo_no_se_puede_elegir_otra_salida() {
        let casa = Casa::nueva("manda");
        casa.poner("a.txt", b"hola");
        let m = gestor(&casa.0.join("mia"));
        m.fijar_red(Some("utun-que-no-hay".into()), None);
        m.publicar(casa.publicacion(Salida::Normal)).await;
        let Marcha::Fallo(motivo) = unica(&m).marcha else {
            panic!("{:?}", unica(&m));
        };
        assert!(motivo.contains("utun-que-no-hay"), "{motivo}");
        assert!(!m.inner.carpetas.hay_publicas());
        m.cerrar().await;
    }

    /// Con los torrents por un proxy nadie puede llegar: no se comparte, tampoco por una VPN, que se lo saltaría.
    #[tokio::test(flavor = "multi_thread")]
    async fn con_los_torrents_por_un_proxy_no_se_comparte_y_se_dice() {
        let casa = Casa::nueva("proxy");
        casa.poner("a.txt", b"hola");
        let m = gestor(&casa.0.join("mia"));
        let por = "proxy-de-la-app-de-prueba".to_owned();
        m.fijar_red(Some(por.clone()), Some(por.clone()));
        for salida in [Salida::Normal, Salida::Vpn("lo0".into()), Salida::Vpn(por)] {
            m.publicar(casa.publicacion(salida.clone())).await;
            let Marcha::Fallo(motivo) = unica(&m).marcha else {
                panic!("{salida:?}: {:?}", unica(&m));
            };
            assert!(
                motivo.contains("nadie puede llegar"),
                "{salida:?}: {motivo}"
            );
            assert!(!m.inner.carpetas.hay_publicas(), "{salida:?}");
        }
        m.cerrar().await;
    }

    /// Con `scripts/banco/fugas.sh`: cada conexión, envío y nombre que pide una carpeta pública va atado a su
    /// interfaz, también mientras se cae y después.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "lo lanza scripts/banco/fugas.sh"]
    async fn una_carpeta_publica_no_sale_por_otra_interfaz() {
        let apuntes = PathBuf::from(std::env::var("UNDALOAD_FUGAS").expect("UNDALOAD_FUGAS"));
        let desde = || std::fs::read_to_string(&apuntes).unwrap_or_default();
        let suelto = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("udp");
        suelto.send_to(b"x", "127.0.0.1:9").await.expect("enviar");
        let control = desde();
        assert!(control.contains("SIN-ATAR sendto 127.0.0.1 9"), "{control}");

        let casa = Casa::nueva("fugas");
        casa.poner("a.bin", &vec![1; 100_000]);
        let m = gestor(&casa.0.join("mia"));
        m.publicar(casa.publicacion(Salida::Vpn("lo0".into())))
            .await;
        assert_eq!(unica(&m).marcha, Marcha::EnMarcha, "{:?}", unica(&m));
        tokio::time::sleep(Duration::from_secs(12)).await;
        crate::rqbit::CAIDAS
            .lock()
            .expect("caídas")
            .push("lo0".into());
        hasta(&m, Marcha::SinVpn(true)).await;
        let al_caer = desde().len();
        tokio::time::sleep(Duration::from_secs(6)).await;
        let despues = desde()[al_caer..].to_owned();
        assert!(
            despues.lines().count() <= 2,
            "caída, sigue saliendo: {despues}"
        );
        crate::rqbit::CAIDAS.lock().expect("caídas").clear();
        hasta(&m, Marcha::EnMarcha).await;
        m.cerrar().await;
        let visto = desde()[control.len()..].to_owned();
        let sueltas: Vec<&str> = visto
            .lines()
            .filter(|l| l.starts_with("SIN-ATAR"))
            .collect();
        assert!(sueltas.is_empty(), "salen por donde quieren: {sueltas:#?}");
        // Los rastreadores (hay que preguntar por su nombre) y la DHT sí se han intentado, y nada ha ido a la
        // búsqueda en casa ni al router.
        for intento in ["lo0 sendto 1.1.1.1 53", " 6881"] {
            assert!(visto.contains(intento), "falta «{intento}»:\n{visto}");
        }
        for casa in [
            "239.192.152.143",
            "239.255.255.250",
            " 1900",
            " 6771",
            "224.0.0.",
        ] {
            assert!(
                !visto.contains(casa),
                "se anuncia en casa ({casa}):\n{visto}"
            );
        }
        println!("{} salidas, todas por la interfaz", visto.lines().count());
    }
}

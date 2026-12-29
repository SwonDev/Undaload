//! Qué archivo es cada descarga de eD2k terminada. aMule no lo dice, y sin saberlo no se puede ver, ni
//! abrir, ni analizar: mirar su carpeta daría por bueno el archivo de otra.
//!
//! Solo lo demuestra la huella. El nombre, el tamaño y dónde estaba dicen por dónde empezar a buscar. Se
//! calcula aparte, de una en una, y se apunta con el tamaño y la fecha del archivo: no se repite mientras
//! no cambien.

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::EngineManager;
use super::llegada::{CARPETA_ED2K, llevar};
use super::ordenes::parecidos;
use crate::Result;
use crate::amuled::sin_enlaces;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::salud::volumen_de;
use crate::store::{Descarga, Sello};

/// Lo que se espera para volver a buscar uno que no estaba.
const OTRA_VEZ: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 30 });

/// Lo que tiene que llevar una fuera de la lista de aMule para darla por ida.
const AUSENTE: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 15 });

/// Lo que se espera sin que el disco dé ni un trozo más. Uno dormido tarda unos segundos en arrancar.
const SIN_LEER: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

const NO_CONTESTA: &str = "su disco no contesta. Si es externo, desconéctalo y vuelve a conectarlo";

/// En qué ha quedado buscar una.
enum Buscado {
    Hecho,
    /// Se ha llevado a su carpeta: aMule tiene que volver a mirarlas.
    Llevado,
    /// Ni está ni la tiene aMule.
    Perdido,
}

/// Con qué se calcula una huella. En las pruebas, con un disco que no contesta.
#[derive(Clone, Copy, Debug)]
struct Huella(fn(&Path, &dyn Fn()) -> Result<String>);

impl Default for Huella {
    fn default() -> Self {
        Self(crate::compartir::hash_ed2k_contando)
    }
}

/// Lo que se sabe del archivo de una terminada que no está a la vista.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EnDisco {
    /// Se están comparando huellas.
    Buscando,
    /// Se ha mirado donde podía estar, y no está.
    Falta,
    /// Su disco no está conectado: cuál.
    SinDisco(String),
    /// No se ha podido mirar, y por qué. No quiere decir que no esté.
    SinPoderMirar(String),
}

/// Lo que se va sabiendo de ellos con la app abierta.
#[derive(Debug, Default)]
pub(super) struct Busquedas {
    estados: HashMap<String, (EnDisco, Instant)>,
    /// Los comprobados, para no leer la base en cada vuelta.
    comprobados: HashMap<String, (PathBuf, Sello)>,
    /// Los que se parecían y no eran, con su sello.
    descartados: HashSet<(String, PathBuf, Sello)>,
    /// Las registradas que aMule no tiene, desde cuándo.
    ausentes: HashMap<String, Instant>,
    /// Las que se le han vuelto a pedir solas: cuántas veces y cuándo la última.
    pedidas: HashMap<String, (usize, Instant)>,
    huella: Huella,
    /// Lecturas que el disco no ha soltado: dónde miraban, y si siguen ahí. No se pueden cortar.
    atascadas: Vec<(Vec<PathBuf>, Weak<()>)>,
}

impl Busquedas {
    /// ¿Hay una lectura atascada en el disco de alguno de estos? Otra se quedaría igual.
    fn atascado(&mut self, sitios: &[PathBuf]) -> bool {
        self.atascadas.retain(|(_, sigue)| sigue.strong_count() > 0);
        let discos: Vec<_> = sitios.iter().map(|s| volumen_de(s)).collect();
        self.atascadas
            .iter()
            .any(|(otros, _)| otros.iter().any(|o| discos.contains(&volumen_de(o))))
    }
}

/// Lo que se espera entre una vez y la siguiente al volver a pedir una que aMule sigue sin tener.
const ENTRE_PEDIDAS: [Duration; 4] = [
    Duration::from_secs(if cfg!(test) { 0 } else { 60 }),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(2 * 3600),
];

/// Si no cambia, sigue siendo el que se comprobó.
pub(super) fn sello(ruta: &Path) -> Option<Sello> {
    let m = std::fs::symlink_metadata(ruta).ok()?;
    let fecha = m.mtime().saturating_mul(1_000_000_000) + m.mtime_nsec();
    m.is_file().then_some((m.len(), fecha))
}

impl EngineManager {
    /// Qué se sabe de los archivos de eD2k que tendrían que estar y no están a la vista.
    pub(super) fn en_disco(&self) -> HashMap<String, EnDisco> {
        let busquedas = self.busquedas();
        let estados = busquedas.estados.iter();
        estados
            .map(|(id, (e, _))| (id.clone(), e.clone()))
            .collect()
    }

    fn busquedas(&self) -> MutexGuard<'_, Busquedas> {
        self.inner
            .busquedas_ed2k
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn anotar_busqueda(&self, infohash: &str, estado: Option<EnDisco>) {
        let mut busquedas = self.busquedas();
        match estado {
            Some(e) => {
                busquedas
                    .estados
                    .insert(infohash.to_owned(), (e, Instant::now()));
            }
            None => {
                busquedas.estados.remove(infohash);
            }
        }
    }

    /// Las huellas se calculan de una en una: leen archivos enteros. Quien tiene el turno es también el
    /// único que mueve o apunta los de eD2k.
    pub(super) fn turno_de_huellas(&self) -> MutexGuard<'_, ()> {
        self.inner
            .huellas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Se ha comprobado que `ruta` es el archivo de esa descarga.
    pub(super) fn dar_por_suyo(&self, infohash: &str, ruta: &Path) -> Result<()> {
        let sello = sello(ruta).ok_or("El archivo ha cambiado mientras se comprobaba")?;
        self.inner.store.comprobado(infohash, ruta, sello)?;
        let mut busquedas = self.busquedas();
        busquedas.estados.remove(infohash);
        busquedas
            .comprobados
            .insert(infohash.to_owned(), (ruta.to_owned(), sello));
        Ok(())
    }

    /// ¿Se comprobó que `ruta` es el suyo, y no ha cambiado desde entonces?
    pub(super) fn es_el_comprobado(&self, infohash: &str, ruta: &Path) -> Result<bool> {
        let Some(ahora) = sello(ruta) else {
            return Ok(false);
        };
        let suyo = |(r, s): &(PathBuf, Sello)| r == ruta && *s == ahora;
        if self.busquedas().comprobados.get(infohash).is_some_and(suyo) {
            return Ok(true);
        }
        let Some((pista, Some(entonces))) = self.inner.store.pista(infohash)? else {
            return Ok(false);
        };
        let apuntado = (pista, entonces);
        let igual = suyo(&apuntado);
        if igual {
            self.busquedas()
                .comprobados
                .insert(infohash.to_owned(), apuntado);
        }
        Ok(igual)
    }

    /// ¿Lleva un rato sin estar en la lista de aMule? Recién abierto o recién pedida, aún puede salir.
    fn se_ha_ido(&self, infohash: &str) -> bool {
        self.busquedas()
            .ausentes
            .entry(infohash.to_owned())
            .or_insert_with(Instant::now)
            .elapsed()
            >= AUSENTE
    }

    /// Está en la lista de aMule, o se le ha vuelto a pedir: que tenga su rato para salir en ella.
    pub(super) fn la_tiene_amule(&self, infohash: &str) {
        let mut busquedas = self.busquedas();
        busquedas.ausentes.remove(infohash);
        let parada = |(e, _): &(EnDisco, Instant)| *e != EnDisco::Buscando;
        if busquedas.estados.get(infohash).is_some_and(parada) {
            busquedas.estados.remove(infohash);
        }
    }

    /// Pone a cada una de eD2k terminada, esté o no en la lista de aMule, el archivo que es. Una que no
    /// constaba como terminada y aMule ya no tiene pudo acabar mientras se cerraba: si `contesta`, también
    /// se busca.
    pub(super) fn situar_ed2k(&self, filas: &mut [Transferencia], contesta: bool) -> Result<()> {
        if !contesta {
            self.busquedas().ausentes.clear();
        }
        for d in self.inner.store.listar()? {
            if d.motor != EngineKind::Amule || self.inner.store.es_compartido_propio(&d.infohash)? {
                continue;
            }
            // Lo que se apartó no se ha perdido: ponerlo en duda dejaría sin efecto el análisis que lo está
            // apartando, y nadie sabría que tenía malware.
            if self.tiene_malware(&d.infohash)? {
                continue;
            }
            let fila = filas.iter_mut().find(|f| f.infohash == d.infohash);
            let estado = fila.as_ref().map_or(d.estado, |f| f.estado);
            if estado == EstadoDescarga::Completada {
                let ruta = self.situar(&d, fila.as_deref())?;
                if let Some(fila) = fila {
                    fila.ruta = ruta;
                }
            } else if fila.is_some() {
                self.la_tiene_amule(&d.infohash);
            } else if contesta && self.se_ha_ido(&d.infohash) {
                self.buscar(&d, None, false)?;
            }
        }
        Ok(())
    }

    fn situar(&self, d: &Descarga, fila: Option<&Transferencia>) -> Result<Option<PathBuf>> {
        let guardada = d.ruta.as_deref().map(PathBuf::from);
        if let Some(ruta) = guardada {
            if self.es_el_comprobado(&d.infohash, &ruta)? {
                return Ok(Some(ruta));
            }
            // Mientras no se compruebe no se enseña, ni se abre, ni se analiza. Queda de pista.
            self.inner.store.poner_en_duda(&d.infohash, &ruta)?;
        }
        // Vuelve a estar donde estaba, como cuando se conecta otra vez su disco.
        if let Some((pista, _)) = self.inner.store.pista(&d.infohash)?
            && self.es_el_comprobado(&d.infohash, &pista)?
        {
            self.inner.store.cambiar_ruta(&d.infohash, &pista)?;
            self.anotar_busqueda(&d.infohash, None);
            return Ok(Some(pista));
        }
        self.buscar(d, fila, true)?;
        Ok(None)
    }

    /// Busca aparte el archivo de `d`. Si no `consta` que terminó, encontrarlo lo demuestra.
    fn buscar(&self, d: &Descarga, fila: Option<&Transferencia>, consta: bool) -> Result<()> {
        if let Some((estado, cuando)) = self.busquedas().estados.get(&d.infohash)
            && (*estado == EnDisco::Buscando || cuando.elapsed() < OTRA_VEZ)
        {
            return Ok(());
        }
        let nombre = fila
            .map(|f| f.nombre.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(&d.nombre);
        let tamano = fila.and_then(|f| f.tamano).or(d.tamano);
        let pista = self.inner.store.pista(&d.infohash)?.map(|(r, _)| r);
        let sitios = self.archivos_de_ed2k(Some(d), nombre)?;
        let elegida = self.elegida_de(d, pista.as_deref());
        if self.busquedas().atascado(&sitios) {
            let estado = EnDisco::SinPoderMirar(NO_CONTESTA.to_owned());
            self.anotar_busqueda(&d.infohash, Some(estado));
            return Ok(());
        }
        self.anotar_busqueda(&d.infohash, Some(EnDisco::Buscando));
        let (gestor, id) = (self.clone(), d.infohash.clone());
        let perdida = id.clone();
        let mirar = move || {
            let _turno = gestor.turno_de_huellas();
            let estado = match gestor.el_suyo_si_contesta(&id, &sitios, tamano) {
                Ok(Some(ruta)) => {
                    let puesta = gestor.a_la_elegida(&id, ruta.clone(), elegida.as_deref());
                    match gestor.apuntar_hallado(&id, &puesta, pista, consta) {
                        Ok(()) if puesta != ruta => return Buscado::Llevado,
                        Ok(()) => return Buscado::Hecho,
                        Err(e) => EnDisco::SinPoderMirar(crate::fallos::en_frase(e)),
                    }
                }
                Ok(None) => EnDisco::Falta,
                Err(e) => sitios
                    .iter()
                    .find_map(|s| crate::salud::volumen_ausente(s))
                    .map_or_else(
                        || EnDisco::SinPoderMirar(crate::fallos::en_frase(e)),
                        EnDisco::SinDisco,
                    ),
            };
            let falta = estado == EnDisco::Falta;
            gestor.anotar_busqueda(&id, Some(estado));
            if falta && !consta {
                Buscado::Perdido
            } else {
                Buscado::Hecho
            }
        };
        let gestor = self.clone();
        tokio::spawn(async move {
            let espera = gestor.inner.cola_de_huellas.lock().await;
            let fin = tokio::task::spawn_blocking(mirar).await;
            drop(espera);
            match fin.unwrap_or(Buscado::Hecho) {
                Buscado::Hecho => {}
                Buscado::Perdido => gestor.recuperar_la_perdida(&perdida).await,
                // Que lo siga compartiendo desde donde está ahora.
                Buscado::Llevado => {
                    if let Ok(cliente) = gestor.amule_cliente().await {
                        cliente.recargar_compartidos().await;
                    }
                }
            }
        });
        Ok(())
    }

    /// La carpeta de eD2k que eligió la persona para esa, si no es la general. No existe hasta que le llega algo, y
    /// aMule deja en la general lo que no encuentra dónde poner.
    fn elegida_de(&self, d: &Descarga, pista: Option<&Path>) -> Option<PathBuf> {
        let general = self.carpeta_de_ed2k()?;
        let guardada = d.ruta.as_deref().map(Path::new);
        let elegida = [guardada, pista]
            .into_iter()
            .flatten()
            .find(|r| r.ends_with(CARPETA_ED2K))?;
        (sin_enlaces(elegida) != sin_enlaces(&general)).then(|| elegida.to_owned())
    }

    /// Lleva a la carpeta elegida lo que ha acabado en la general, y la crea: ya hay qué guardar en ella. Si no se puede,
    /// se queda donde está, que también es de eD2k. Con el turno de huellas cogido.
    fn a_la_elegida(&self, id: &str, ruta: PathBuf, elegida: Option<&Path>) -> PathBuf {
        let en_la_general =
            ruta.parent().map(sin_enlaces) == self.carpeta_de_ed2k().map(|g| sin_enlaces(&g));
        let Some(elegida) = elegida.filter(|_| en_la_general) else {
            return ruta;
        };
        let llevada = crate::salud::crear_carpeta_segura(elegida)
            .and_then(|()| llevar(&ruta, elegida, id, None));
        match llevada {
            Ok(puesta) => {
                self.que_lo_sigan(Some(ruta), Some(puesta.clone()));
                puesta
            }
            Err(e) => {
                undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
                drop(self.sin_carpetas_vacias(vec![elegida.to_owned()]));
                ruta
            }
        }
    }

    /// Ni la tiene aMule ni llegó a terminar: se le vuelve a pedir, cada vez con más calma si no la coge. En
    /// el diario queda una vez, no una por intento.
    async fn recuperar_la_perdida(&self, id: &str) {
        let van = {
            let mut busquedas = self.busquedas();
            let van = busquedas.pedidas.get(id).copied();
            if let Some((veces, cuando)) = van
                && cuando.elapsed() < ENTRE_PEDIDAS[(veces - 1).min(ENTRE_PEDIDAS.len() - 1)]
            {
                return;
            }
            let veces = van.map_or(0, |(veces, _)| veces);
            busquedas
                .pedidas
                .insert(id.to_owned(), (veces + 1, Instant::now()));
            veces
        };
        let dicho = match self.volver_a_darsela(id).await {
            Ok(false) => return,
            Ok(true) => "aMule había perdido una descarga: se le ha vuelto a pedir".to_owned(),
            Err(e) => format!(
                "aMule ha perdido una descarga y no la vuelve a coger: {}",
                crate::fallos::causa(&e)
            ),
        };
        if van == 0 {
            undaload_sistema::diario::anotar("eD2k", dicho);
        }
    }

    /// Dice si se la ha quedado. No hace nada si mientras tanto ha dejado de hacer falta.
    async fn volver_a_darsela(&self, id: &str) -> Result<bool> {
        let store = &self.inner.store;
        // Con un alta en marcha podría ser la suya.
        let _alta = self.inner.altas_ed2k.lock().await;
        let Some(d) = store.obtener(id)? else {
            return Ok(false);
        };
        let quieta = matches!(d.estado, EstadoDescarga::EnCola | EstadoDescarga::Pausada);
        if !quieta && d.estado != EstadoDescarga::Descargando
            || store.por_quitar()?.iter().any(|q| q == id)
        {
            return Ok(false);
        }
        let cliente = self.amule_cliente().await?;
        if cliente.listar().await?.iter().any(|f| f.infohash == id) {
            self.la_tiene_amule(id);
            return Ok(false);
        }
        let Some(enlace) = self.enlace_de(&d)? else {
            // De antes de guardar los enlaces, y sin saber ni cuánto ocupa: que no conste como bajando.
            store.actualizar(id, EstadoDescarga::Error, 0.0)?;
            return Err("no se sabe con qué pedirla".into());
        };
        let elegida = d.ruta.as_deref().map(Path::new);
        // En un disco que no está se crearía en el de este Mac: cuando vuelva.
        if elegida.is_some_and(|r| crate::salud::volumen_ausente(r).is_some()) {
            return Ok(false);
        }
        let (carpeta, categoria) = self.donde_acaba_en_ed2k(elegida).await?;
        // Para usar una carpeta nueva se reinicia, y entonces es otro.
        let cliente = self.amule_cliente().await?;
        cliente.agregar(&enlace, categoria).await?;
        if !self.sale_en_la_lista(&cliente, id).await {
            return Err("dice que sí y no la tiene".into());
        }
        // La persona la ha quitado mientras se le pedía.
        if store.obtener(id)?.is_none() || store.por_quitar()?.iter().any(|q| q == id) {
            cliente.quitar(id).await?;
            return Ok(false);
        }
        if quieta {
            let _ = cliente.pausar(id).await;
        }
        if d.estado == EstadoDescarga::EnCola {
            self.poner_en_cola(id);
        }
        if let Some(carpeta) = carpeta.filter(|c| Some(c.as_path()) != elegida) {
            store.cambiar_ruta(id, &carpeta)?;
        }
        // Lo que llevara se perdió con ella.
        store.actualizar(id, d.estado, 0.0)?;
        store.olvidar_alta_de_ed2k(id)?;
        self.la_tiene_amule(id);
        Ok(true)
    }

    fn apuntar_hallado(
        &self,
        id: &str,
        ruta: &Path,
        pista: Option<PathBuf>,
        consta: bool,
    ) -> Result<()> {
        let store = &self.inner.store;
        if pista.as_deref() == Some(ruta) {
            store.cambiar_ruta(id, ruta)?;
        } else {
            // Lo que se analizó era de otro sitio, quizá de otro archivo.
            store.situar(id, Some(ruta))?;
        }
        if !consta {
            store.actualizar(id, EstadoDescarga::Completada, 100.0)?;
        }
        self.dar_por_suyo(id, ruta)
    }

    /// Como [`Self::el_suyo`], en un hilo aparte: una lectura que no vuelve no se puede cortar, pero tampoco
    /// tiene por qué dejar a todas las demás esperando su turno.
    fn el_suyo_si_contesta(
        &self,
        id: &str,
        sitios: &[PathBuf],
        tamano: Option<u64>,
    ) -> Result<Option<PathBuf>> {
        /// Cada cuánto se mira si sigue leyendo.
        const MIRAR: Duration = Duration::from_millis(250);
        let (envia, recibe) = std::sync::mpsc::channel();
        let leido = Arc::new(Mutex::new(Instant::now()));
        let sigue = Arc::new(());
        let atascada = (sitios.to_vec(), Arc::downgrade(&sigue));
        {
            let (gestor, id, sitios) = (self.clone(), id.to_owned(), sitios.to_vec());
            let leido = Arc::clone(&leido);
            std::thread::Builder::new()
                .name("huellas".into())
                .spawn(move || {
                    let _sigue = sigue;
                    let marcar = || {
                        *leido.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
                    };
                    let _ = envia.send(gestor.el_suyo(&id, &sitios, tamano, &marcar));
                })?;
        }
        loop {
            match recibe.recv_timeout(MIRAR) {
                Ok(fin) => return fin,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("no se ha podido comprobar".into());
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let callado = leido
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .elapsed();
            if callado >= SIN_LEER {
                self.busquedas().atascadas.push(atascada);
                undaload_sistema::diario::anotar(
                    "eD2k",
                    "un disco no contesta al buscar un archivo",
                );
                return Err(NO_CONTESTA.into());
            }
        }
    }

    /// El que tiene la huella `id` entre los de `sitios` y los que miden lo mismo a su lado.
    ///
    /// # Errors
    /// Si no aparece y alguno no se ha podido mirar: podría ser ese.
    fn el_suyo(
        &self,
        id: &str,
        sitios: &[PathBuf],
        tamano: Option<u64>,
        leido: &dyn Fn(),
    ) -> Result<Option<PathBuf>> {
        let mut fallo = None;
        let huella = self.busquedas().huella.0;
        for sitio in sitios {
            leido();
            if let Some(disco) = crate::salud::volumen_ausente(sitio) {
                fallo.get_or_insert_with(|| format!("El disco «{disco}» no está conectado").into());
                continue;
            }
            let candidatos = match parecidos(sitio, tamano) {
                Ok(c) => c,
                Err(e) => {
                    fallo.get_or_insert(e);
                    continue;
                }
            };
            for ruta in candidatos {
                let Some(sello) = sello(&ruta) else { continue };
                let visto = (id.to_owned(), ruta.clone(), sello);
                if self.busquedas().descartados.contains(&visto) {
                    continue;
                }
                leido();
                match huella(&ruta, leido) {
                    Ok(h) if h.eq_ignore_ascii_case(id) => return Ok(Some(ruta)),
                    Ok(_) => {
                        self.busquedas().descartados.insert(visto);
                    }
                    Err(e) => {
                        fallo.get_or_insert(e);
                    }
                }
            }
        }
        fallo.map_or(Ok(None), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::hash_ed2k;
    use crate::store::{Store, Veredicto, VeredictoMalware};

    struct Banco {
        base: PathBuf,
        m: EngineManager,
    }

    impl Banco {
        fn nuevo(nombre: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("eD2k")).expect("base");
            std::fs::create_dir_all(base.join("Otros/eD2k")).expect("base");
            let base = base.canonicalize().expect("base");
            let m = Self::abrir(&base);
            Self { base, m }
        }

        fn abrir(base: &Path) -> EngineManager {
            let store = Store::abrir(&base.join("datos.sqlite")).expect("store");
            EngineManager::nueva(store).con_directas(base)
        }

        fn reabrir(&mut self) {
            self.m = Self::abrir(&self.base);
        }

        fn escribe(&self, donde: &str, datos: &[u8]) -> PathBuf {
            let ruta = self.base.join(donde);
            std::fs::write(&ruta, datos).expect("archivo");
            ruta
        }

        /// Una terminada que se llama «mio.mp4» y mide seis bytes.
        fn alta(&self, id: &str, ruta: &Path, estado: EstadoDescarga) {
            let d = Descarga {
                infohash: id.into(),
                nombre: "mio.mp4".into(),
                motor: EngineKind::Amule,
                estado,
                progreso: 99.0,
                tamano: Some(6),
                ruta: Some(ruta.display().to_string()),
            };
            self.m.store().alta(&d).expect("alta");
            let limpio = Veredicto {
                infohash: id.into(),
                archivo: "mio.mp4".into(),
                resultado: VeredictoMalware::Limpio,
                escaner: "clamscan".into(),
            };
            self.m.store().alta_veredicto(&limpio).expect("veredicto");
        }

        fn ficha(&self, id: &str) -> Descarga {
            self.m.store().obtener(id).expect("leer").expect("ficha")
        }

        /// Una vuelta de la app, y lo que tarde en mirar.
        async fn vuelta(&self) {
            self.m.situar_ed2k(&mut [], true).expect("situar");
            for _ in 0..500 {
                let buscando = |(e, _): &(EnDisco, Instant)| *e == EnDisco::Buscando;
                if !self.m.busquedas().estados.values().any(buscando) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("no acaba de buscar");
        }

        fn de(&self, id: &str) -> Option<EnDisco> {
            self.m.en_disco().remove(id)
        }

        fn analizada(&self, id: &str) -> bool {
            !self.m.store().veredictos(id).expect("leer").is_empty()
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    const HECHA: EstadoDescarga = EstadoDescarga::Completada;

    /// Lo que pasó: bajó a la carpeta general, se guardó «Otros» y se analizó el vídeo que había allí.
    #[tokio::test]
    async fn se_encuentra_el_suyo_y_se_olvida_el_analisis_del_de_otra() {
        let b = Banco::nuevo("situar");
        b.escribe("Otros/ajeno.mp4", b"otra cosa");
        let mio = b.escribe("mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &b.base.join("Otros"), HECHA);
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
        assert!(!b.analizada(&id) && b.de(&id).is_none());
    }

    /// Único en su carpeta, con el nombre y el tamaño justos, y no es.
    #[tokio::test]
    async fn sin_su_huella_no_vale_aunque_se_llame_y_mida_igual() {
        let mut b = Banco::nuevo("impostor");
        let otro = b.escribe("eD2k/mio.mp4", b"ajeno!");
        b.alta("aa", &otro, HECHA);
        // Desde la primera vuelta deja de constar, antes de leerlo.
        b.m.situar_ed2k(&mut [], true).expect("situar");
        assert_eq!(b.ficha("aa").ruta, None);
        b.vuelta().await;
        assert_eq!(b.de("aa"), Some(EnDisco::Falta));
        // El bueno, con el nombre que le pone aMule cuando está cogido.
        let mio = b.escribe("eD2k/mio(0).mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &otro, HECHA);
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
        b.reabrir();
        let mut filas = [];
        b.m.situar_ed2k(&mut filas, true).expect("situar");
        assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
    }

    #[tokio::test]
    async fn se_comprueba_una_sola_vez_mientras_no_cambie() {
        let mut b = Banco::nuevo("una-vez");
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &mio, HECHA);
        b.vuelta().await;
        assert!(b.analizada(&id), "era el suyo: lo que se analizó vale");
        b.reabrir();
        {
            // Con el turno cogido nadie puede calcular nada: basta con lo apuntado.
            let _turno = b.m.turno_de_huellas();
            b.m.situar_ed2k(&mut [], true).expect("situar");
            assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
            assert_eq!(b.de(&id), None);
        }
        // Alguien pone otra cosa en su sitio.
        std::fs::write(&mio, b"ajeno!").expect("cambiar");
        let despues = std::time::SystemTime::now() + Duration::from_secs(5);
        let abierto = std::fs::File::options().write(true).open(&mio);
        abierto
            .expect("abrir")
            .set_modified(despues)
            .expect("fecha");
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, None);
        assert_eq!(b.de(&id), Some(EnDisco::Falta));
    }

    /// Movido, borrado o con su disco sin conectar.
    #[tokio::test]
    async fn una_ruta_que_ya_no_existe_no_se_da_por_buena() {
        let b = Banco::nuevo("ya-no");
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &mio, HECHA);
        b.vuelta().await;
        let fuera = std::env::temp_dir().join(format!("undaload-fuera-{}", std::process::id()));
        std::fs::rename(&mio, &fuera).expect("mover");
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, None);
        assert_eq!(b.de(&id), Some(EnDisco::Falta));
        // Vuelve a su sitio: consta otra vez, con su análisis.
        std::fs::rename(&fuera, &mio).expect("devolver");
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
        assert!(b.analizada(&id) && b.de(&id).is_none());

        let sin_disco = Path::new("/Volumes/UndaloadDiscoInexistente99999/eD2k/mio.mp4");
        b.alta("bb", sin_disco, HECHA);
        b.vuelta().await;
        assert_eq!(b.ficha("bb").ruta, None);
        assert_eq!(
            b.de("bb"),
            Some(EnDisco::SinDisco("UndaloadDiscoInexistente99999".into()))
        );
    }

    /// Ni no poder leer el archivo, ni la carpeta, ni no poder apuntarlo son «no está».
    #[tokio::test]
    async fn un_fallo_al_mirar_no_es_que_falte() {
        use std::os::unix::fs::PermissionsExt as _;
        let b = Banco::nuevo("fallos");
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &mio, HECHA);
        let modo = |ruta: &Path, m| {
            std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(m)).expect("permiso");
        };
        let no_se_puede = |cual: &str| {
            let estado = b.de(&id);
            assert!(
                matches!(estado, Some(EnDisco::SinPoderMirar(_))),
                "{cual}: {estado:?}"
            );
        };
        modo(&mio, 0o000);
        b.vuelta().await;
        no_se_puede("leer el archivo");
        modo(&mio, 0o644);
        let carpeta = b.base.join("eD2k");
        modo(&carpeta, 0o000);
        b.vuelta().await;
        no_se_puede("leer la carpeta");
        modo(&carpeta, 0o755);
        b.m.store().sin_dejar("INSERT ON ed2k_en_disco");
        b.vuelta().await;
        no_se_puede("apuntarlo");
        b.m.store().dejar();
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, Some(mio.display().to_string()));
        assert_eq!(b.de(&id), None);
    }

    /// Un disco que deja la lectura colgada dejaba la suya en «Buscando», y a las demás detrás de ella.
    #[tokio::test(flavor = "multi_thread")]
    async fn un_disco_que_no_contesta_no_deja_buscando_ni_atasca_a_las_demas() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CALLADO: AtomicBool = AtomicBool::new(true);
        fn atascada(ruta: &Path, leido: &dyn Fn()) -> Result<String> {
            while CALLADO.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            crate::compartir::hash_ed2k_contando(ruta, leido)
        }
        /// Al fallar la prueba también: si no, el hilo parado la dejaría colgada en vez de en rojo.
        struct Suelta;
        impl Drop for Suelta {
            fn drop(&mut self) {
                CALLADO.store(false, Ordering::Release);
            }
        }
        let _suelta = Suelta;
        let b = Banco::nuevo("callado");
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &mio, HECHA);
        b.alta("bb", &mio, HECHA);
        b.m.busquedas().huella = Huella(atascada);
        let limite = Instant::now() + SIN_LEER * 5;
        let callan = |b: &Banco| {
            [&id, "bb"]
                .iter()
                .all(|id| matches!(b.de(id), Some(EnDisco::SinPoderMirar(m)) if m == NO_CONTESTA))
        };
        while !callan(&b) {
            assert!(Instant::now() < limite, "{:?}", b.m.en_disco());
            b.m.situar_ed2k(&mut [], true).expect("situar");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(b.m.busquedas().atascadas.len() <= 2, "no se apilan");
        // Vuelve a contestar: se encuentra sola.
        CALLADO.store(false, Ordering::Release);
        while b.ficha(&id).ruta.is_none() {
            assert!(
                Instant::now() < limite + SIN_LEER * 5,
                "{:?}",
                b.m.en_disco()
            );
            b.m.situar_ed2k(&mut [], true).expect("situar");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(b.de(&id), None);
    }

    /// Acabó mientras aMule se cerraba: al volver ya no la lista y la app la daba por empezada.
    #[tokio::test]
    async fn la_que_acabo_al_cerrar_consta_como_terminada() {
        let b = Banco::nuevo("acabo");
        let suya = b.base.join("Otros/eD2k");
        let mio = b.escribe("Otros/eD2k/mio(0).mp4", b"lo mio");
        b.escribe("Otros/eD2k/mio.mp4", b"ajeno!");
        let id = hash_ed2k(&mio).expect("huella");
        for id in [&id, "bb"] {
            b.alta(id, &suya, EstadoDescarga::Descargando);
        }
        b.m.situar_ed2k(&mut [], false).expect("apagado");
        assert_eq!(b.de("bb"), None, "sin aMule no se sabe");
        b.vuelta().await;
        let hecha = b.ficha(&id);
        assert_eq!(hecha.estado, HECHA);
        assert_eq!(hecha.ruta, Some(mio.display().to_string()));
        let perdida = b.ficha("bb");
        assert_eq!(perdida.estado, EstadoDescarga::Descargando);
        assert_eq!(
            perdida.ruta,
            Some(suya.display().to_string()),
            "para volver a pedirla"
        );
        assert_eq!(b.de("bb"), Some(EnDisco::Falta));
        b.m.la_tiene_amule("bb");
        assert_eq!(b.de("bb"), None);
    }

    /// La carpeta que se eligió no existe hasta que hay qué guardar en ella: aMule lo deja en la general y la app lo lleva.
    #[tokio::test]
    async fn la_carpeta_elegida_se_crea_al_llegar_algo() {
        let b = Banco::nuevo("al-llegar");
        let suya = b.base.join("Libros/eD2k");
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &suya, HECHA);
        assert!(!suya.exists());
        b.vuelta().await;
        let puesta = suya.join("mio.mp4");
        assert_eq!(b.ficha(&id).ruta, Some(puesta.display().to_string()));
        assert!(puesta.is_file() && !mio.exists());
        assert!(!b.analizada(&id) && b.de(&id).is_none());
        // Donde no se puede crear, se queda en la general y consta ahí.
        let otro = b.escribe("eD2k/mio.mp4", b"otro 6");
        b.escribe("Raro", b"un archivo");
        let id = hash_ed2k(&otro).expect("huella");
        b.alta(&id, &b.base.join("Raro/eD2k"), HECHA);
        b.vuelta().await;
        assert_eq!(b.ficha(&id).ruta, Some(otro.display().to_string()));
        assert!(otro.is_file());
    }

    /// Con sus fuentes, que al rehacerlo se perderían.
    const PEDIDA: &str =
        "ed2k://|file|mio.mp4|6|0123456789abcdef0123456789abcdef|/|sources,203.0.113.7:4662|/";

    /// Una vuelta de la app, preguntándole a aMule, y lo que tarde en decidirse.
    async fn vuelta_con(b: &Banco) {
        b.m.panorama().await.expect("vuelta");
        for _ in 0..400 {
            let buscando = |(e, _): &(EnDisco, Instant)| *e == EnDisco::Buscando;
            let ocupado = b.m.busquedas().estados.values().any(buscando)
                || b.m.inner.cola_de_huellas.try_lock().is_err();
            if !ocupado {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // Y lo que tarde en volver a pedirla.
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            if b.m.inner.altas_ed2k.try_lock().is_ok() && b.m.busquedas().estados.is_empty() {
                break;
            }
        }
    }

    /// Lo que vio la persona: aMule volvió sin ella y se quedó «Bajando, 0 %» para siempre.
    #[tokio::test]
    async fn la_que_amule_pierde_se_vuelve_a_pedir_sola_con_su_enlace_y_en_su_carpeta() {
        use crate::manager::pruebas::{AmuleQueApunta, UNA};
        for (estado, pausada) in [
            (EstadoDescarga::Descargando, false),
            (EstadoDescarga::EnCola, true),
            (EstadoDescarga::Pausada, true),
        ] {
            let b = Banco::nuevo(&format!("perdida-{estado:?}"));
            let amule = AmuleQueApunta::para(&b.m).await;
            let otra = b.base.join("Películas");
            let id =
                b.m.agregar_en(PEDIDA, Some(otra.clone()))
                    .await
                    .expect("alta");
            assert_eq!(b.ficha(&id).tamano, Some(6), "consta cuánto ocupa");
            b.m.store().actualizar(&id, estado, 3.0).expect("estado");
            if estado == EstadoDescarga::EnCola {
                b.m.maximo_activas(Some(0));
                b.m.poner_en_cola(&id);
            }
            amule.pedido();
            amule.tiene.lock().expect("lista").clear();
            vuelta_con(&b).await;
            assert_eq!(amule.tiene(), [UNA], "{estado:?}");
            let pedido = amule.pedido();
            assert_eq!(pedido.len(), 1, "una sola vez: {pedido:?}");
            assert!(pedido[0].contains("sources,203.0.113.7:4662"), "{pedido:?}");
            assert!(pedido[0].contains(r#""category_index":1"#), "{pedido:?}");
            assert_eq!(!amule.pausadas().is_empty(), pausada, "{estado:?}");
            let ficha = b.ficha(&id);
            assert_eq!(ficha.ruta, Some(otra.join("eD2k").display().to_string()));
            vuelta_con(&b).await;
            assert!(amule.pedido().is_empty(), "ya la tiene");
            assert!(b.de(&id).is_none());
        }
    }

    #[tokio::test]
    async fn la_que_se_quita_o_llego_a_terminar_no_se_vuelve_a_pedir() {
        use crate::manager::pruebas::AmuleQueApunta;
        let b = Banco::nuevo("no-perdida");
        let amule = AmuleQueApunta::para(&b.m).await;
        let mio = b.escribe("eD2k/mio.mp4", b"lo mio");
        let id = hash_ed2k(&mio).expect("huella");
        b.alta(&id, &b.base.join("eD2k"), EstadoDescarga::Descargando);
        vuelta_con(&b).await;
        assert_eq!(b.ficha(&id).estado, HECHA, "acabó mientras se cerraba");
        let quitada = b.m.agregar_en(PEDIDA, None).await.expect("alta");
        amule.pedido();
        amule.tiene.lock().expect("lista").clear();
        b.m.store().quitar(&quitada).expect("quitar");
        vuelta_con(&b).await;
        assert!(amule.pedido().is_empty());
        assert_eq!(b.m.store().enlace_de_ed2k(&quitada).expect("leer"), None);
    }

    /// aMule dice que sí y no se la queda: sigue por acabar, y se insiste con calma.
    #[tokio::test]
    async fn que_diga_que_si_no_basta() {
        use crate::manager::pruebas::{AlPedirle, AmuleQueApunta, UNA};
        let b = Banco::nuevo("dice-que-si");
        let amule = AmuleQueApunta::para(&b.m).await;
        *amule.hace.lock().expect("modo") = AlPedirle::AceptaYLoPierde;
        let id = b.m.agregar_en(PEDIDA, None).await.expect("consta");
        assert_eq!(b.m.store().cambios_a_medias().expect("leer").len(), 1);
        for _ in 0..5 {
            vuelta_con(&b).await;
        }
        // La del alta y dos más: la primera y la de un rato después. Las siguientes esperan.
        let intentos = amule.pedido().len();
        assert!((2..=3).contains(&intentos), "{intentos}");
        *amule.hace.lock().expect("modo") = AlPedirle::Acepta;
        b.m.busquedas().pedidas.clear();
        vuelta_con(&b).await;
        assert_eq!(amule.tiene(), [UNA]);
        assert!(b.m.store().cambios_a_medias().expect("leer").is_empty());
        assert_eq!(b.ficha(&id).estado, EstadoDescarga::Descargando);
    }

    /// Las de antes no guardaban el enlace; sin saber ni cuánto ocupa no se puede pedir, y tampoco bajar.
    #[tokio::test]
    async fn una_de_antes_se_rehace_con_lo_que_se_sabe_o_deja_de_constar_como_bajando() {
        use crate::manager::pruebas::{AmuleQueApunta, OTRA, UNA};
        let b = Banco::nuevo("de-antes");
        let amule = AmuleQueApunta::para(&b.m).await;
        for (id, tamano) in [(UNA, Some(6)), (OTRA, None)] {
            let d = Descarga {
                infohash: id.into(),
                nombre: "mio.mp4".into(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano,
                ruta: None,
            };
            b.m.store().alta(&d).expect("alta");
        }
        // Se buscan de una en una.
        for _ in 0..20 {
            vuelta_con(&b).await;
            if !amule.tiene().is_empty() && b.ficha(OTRA).estado == EstadoDescarga::Error {
                break;
            }
        }
        assert_eq!(amule.tiene(), [UNA]);
        assert_eq!(b.ficha(OTRA).estado, EstadoDescarga::Error);
        let dicho =
            b.m.retomar(OTRA)
                .await
                .expect_err("no hay con qué")
                .to_string();
        assert!(dicho.contains("Búscala"), "{dicho}");
    }
}

//! Snapshots offline con ETag/304 (capa 6 de anti-bloqueo): el catálogo de una fuente (el
//! `snapshot/catalog.jsonl` de OpenFace, por ejemplo) sirve con la fuente
//! bloqueada o rate-limited. El store guarda `etag` + body por clave y el cliente manda
//! `If-None-Match`; un 304 devuelve el body cacheado.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// TTL por defecto para feeds completos que se filtran en local (30 minutos).
pub const TTL_FEED_COMPLETO: Duration = Duration::from_secs(30 * 60);

/// Lo que ocupan, como mucho, las respuestas que no son un catálogo entero, y cuántas se guardan. Hay una por búsqueda.
const TOPE_BYTES: usize = 32 * 1024 * 1024;
const TOPE_ENTRADAS: usize = 512;

/// Lo que contestó la fuente. Son textos, que apretados ocupan cinco o diez veces menos.
#[derive(Clone, Debug)]
enum Cuerpo {
    Entero(Arc<Vec<u8>>),
    Apretado(Arc<Vec<u8>>),
}

impl Cuerpo {
    fn nuevo(body: Vec<u8>) -> Self {
        Self::Entero(Arc::new(body))
    }

    fn ocupa(&self) -> usize {
        let (Self::Entero(bytes) | Self::Apretado(bytes)) = self;
        bytes.len()
    }

    /// Como llegó. Nada si no se ha podido abrir: se vuelve a pedir.
    fn abierto(&self) -> Option<Arc<Vec<u8>>> {
        match self {
            Self::Entero(bytes) => Some(Arc::clone(bytes)),
            Self::Apretado(bytes) => {
                let mut salida = Vec::new();
                flate2::read::DeflateDecoder::new(bytes.as_slice())
                    .read_to_end(&mut salida)
                    .ok()?;
                Some(Arc::new(salida))
            }
        }
    }

    fn apretado(&self) -> Option<Self> {
        /// Con menos no compensa.
        const DESDE: usize = 16 * 1024;
        let Self::Entero(bytes) = self else {
            return None;
        };
        if bytes.len() < DESDE {
            return None;
        }
        let rapido = flate2::Compression::fast();
        let mut a = flate2::write::DeflateEncoder::new(Vec::new(), rapido);
        a.write_all(bytes).ok()?;
        let mut salida = a.finish().ok()?;
        salida.shrink_to_fit();
        (salida.len() < bytes.len() / 2).then(|| Self::Apretado(Arc::new(salida)))
    }
}

/// Entrada de snapshot.
#[derive(Clone, Debug)]
struct Entry {
    etag: Option<String>,
    body: Cuerpo,
    fetched_at: Instant,
    /// Es un catálogo entero, que se pide una vez cada mucho: no cuenta para el tope ni deja sitio a otras.
    catalogo: bool,
}

/// Store de snapshots por clave (`fuente|url`).
#[derive(Debug, Default)]
pub struct SnapshotStore {
    entries: Mutex<HashMap<String, Entry>>,
}

impl SnapshotStore {
    /// Store vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// El etag conocido de la clave y el body al que corresponde. Se piden juntos: mientras contesta la fuente, el body
    /// puede dejar sitio a otro, y un 304 solo no dice nada.
    pub fn conocido(&self, key: &str) -> Option<(String, Arc<Vec<u8>>)> {
        let (etag, body) = {
            let entries = self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = entries.get(key)?;
            (entry.etag.clone()?, entry.body.clone())
        };
        Some((etag, body.abierto()?))
    }

    /// Olvida lo que se ha preguntado, y las marcas con las que se pregunta si algo ha cambiado: mandadas por otro camino,
    /// dirían que es el mismo Mac. Los catálogos enteros se quedan: ahí se busca sin preguntar a nadie.
    pub fn olvidar_lo_preguntado(&self) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|_, e| e.catalogo);
        entries.values_mut().for_each(|e| e.etag = None);
    }

    /// Aprieta lo guardado: hace rato que nadie pregunta. Al hacer falta se abre, que tarda mucho menos que bajarlo.
    pub fn apretar(&self) {
        let abrir = || {
            self.entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        // De una en una y sin tener cogido lo demás mientras.
        let sueltas: Vec<(String, Cuerpo)> = abrir()
            .iter()
            .filter(|(_, e)| matches!(e.body, Cuerpo::Entero(_)))
            .map(|(clave, e)| (clave.clone(), e.body.clone()))
            .collect();
        for (clave, antes) in sueltas {
            let (Some(apretado), Cuerpo::Entero(antes)) = (antes.apretado(), antes) else {
                continue;
            };
            // Entretanto ha podido llegar otra.
            if let Some(e) = abrir().get_mut(&clave)
                && matches!(&e.body, Cuerpo::Entero(ahora) if Arc::ptr_eq(ahora, &antes))
            {
                e.body = apretado;
            }
        }
    }

    /// Guarda un catálogo entero (`etag: None` si la respuesta no lo trajo).
    pub fn store_at(&self, key: &str, etag: Option<String>, body: Vec<u8>, now: Instant) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                key.to_owned(),
                Entry {
                    etag,
                    body: Cuerpo::nuevo(body),
                    fetched_at: now,
                    catalogo: true,
                },
            );
    }

    /// Guarda una respuesta cualquiera por si al repetirla no ha cambiado. Si no caben, salen las más viejas.
    pub fn store_pasajera(&self, key: &str, etag: String, body: Vec<u8>, now: Instant) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // La misma dirección puede ser el catálogo de otra fuente: lo sigue siendo.
        let catalogo = entries.remove(key).is_some_and(|e| e.catalogo);
        if body.len() > TOPE_BYTES {
            return;
        }
        let mut pasajeras: Vec<(Instant, usize, String)> = entries
            .iter()
            .filter(|(_, e)| !e.catalogo)
            .map(|(k, e)| (e.fetched_at, e.body.ocupa(), k.clone()))
            .collect();
        let mut bytes = body.len() + pasajeras.iter().map(|p| p.1).sum::<usize>();
        if pasajeras.len() >= TOPE_ENTRADAS || bytes > TOPE_BYTES {
            // La más vieja, al final.
            pasajeras.sort_unstable_by_key(|p| std::cmp::Reverse(p.0));
            while pasajeras.len() >= TOPE_ENTRADAS || bytes > TOPE_BYTES {
                let Some((_, suyos, vieja)) = pasajeras.pop() else {
                    break;
                };
                bytes -= suyos;
                entries.remove(&vieja);
            }
        }
        entries.insert(
            key.to_owned(),
            Entry {
                etag: Some(etag),
                body: Cuerpo::nuevo(body),
                fetched_at: now,
                catalogo,
            },
        );
    }

    /// Renueva la fecha de validación de una entrada existente (p. ej. tras un 304).
    pub fn touch(&self, key: &str, now: Instant) {
        if let Some(entry) = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_mut(key)
        {
            entry.fetched_at = now;
        }
    }

    /// Body cacheado si fue obtenido/validado hace menos de `ttl`.
    pub fn fresh(&self, key: &str, now: Instant, ttl: Duration) -> Option<Vec<u8>> {
        let body = {
            let entries = self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = entries.get(key)?;
            let vale = now.saturating_duration_since(entry.fetched_at) < ttl;
            vale.then(|| entry.body.clone())?
        };
        body.abierto().map(Arc::unwrap_or_clone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sabido(store: &SnapshotStore, key: &str) -> Option<(String, Vec<u8>)> {
        store
            .conocido(key)
            .map(|(etag, body)| (etag, body.to_vec()))
    }

    #[test]
    fn reemplazo_de_etag_y_frescura() {
        let store = SnapshotStore::new();
        assert_eq!(sabido(&store, "k"), None);
        let t0 = Instant::now();
        store.store_at("k", Some("v1".to_owned()), b"a".to_vec(), t0);
        assert_eq!(
            store.fresh("k", t0 + Duration::from_secs(10), TTL_FEED_COMPLETO),
            Some(b"a".to_vec())
        );
        assert_eq!(
            store.fresh("k", t0 + TTL_FEED_COMPLETO, TTL_FEED_COMPLETO),
            None
        );
        store.touch("k", t0 + TTL_FEED_COMPLETO);
        assert_eq!(
            store.fresh(
                "k",
                t0 + TTL_FEED_COMPLETO + Duration::from_secs(60),
                TTL_FEED_COMPLETO
            ),
            Some(b"a".to_vec())
        );
        store.store_at("k", Some("v2".to_owned()), b"ab".to_vec(), t0);
        assert_eq!(sabido(&store, "k"), Some(("v2".into(), b"ab".to_vec())));
        store.store_at("k", None, b"c".to_vec(), t0);
        assert_eq!(
            sabido(&store, "k"),
            None,
            "sin etag no hay nada que validar"
        );
    }

    #[test]
    fn apretado_ocupa_menos_y_se_lee_igual() {
        let store = SnapshotStore::new();
        let t0 = Instant::now();
        let texto = "{\"titulo\":\"Metropolis\"},".repeat(10_000).into_bytes();
        store.store_at("catalogo", Some("c".into()), texto.clone(), t0);
        store.store_pasajera("corta", "p".into(), b"poco".to_vec(), t0);
        store.apretar();
        let ocupan: usize = {
            let entries = store.entries.lock().expect("lock");
            entries.values().map(|e| e.body.ocupa()).sum()
        };
        assert!(ocupan < texto.len() / 5, "{ocupan} de {}", texto.len());
        assert_eq!(
            sabido(&store, "catalogo"),
            Some(("c".into(), texto.clone()))
        );
        assert_eq!(store.fresh("catalogo", t0, TTL_FEED_COMPLETO), Some(texto));
        assert_eq!(
            sabido(&store, "corta"),
            Some(("p".into(), b"poco".to_vec()))
        );
    }

    #[test]
    fn mil_busquedas_no_llenan_la_memoria_ni_echan_a_un_catalogo() {
        let store = SnapshotStore::new();
        let t0 = Instant::now();
        store.store_at("catalogo", Some("c".into()), vec![0; TOPE_BYTES], t0);
        let ocupan = || {
            let entries = store.entries.lock().expect("lock");
            let suyas = entries.values().filter(|e| !e.catalogo);
            suyas.fold((0, 0), |(n, b), e| (n + 1, b + e.body.ocupa()))
        };
        for i in 0..1_000_u64 {
            let ahora = t0 + Duration::from_secs(i);
            store.store_pasajera(&format!("b{i}"), format!("e{i}"), vec![1; 100], ahora);
        }
        assert_eq!(ocupan().0, TOPE_ENTRADAS);
        assert!(sabido(&store, "b999").is_some() && sabido(&store, "b0").is_none());
        for i in 0..100_u64 {
            let ahora = t0 + Duration::from_secs(2_000 + i);
            store.store_pasajera(&format!("g{i}"), "e".into(), vec![1; 1 << 20], ahora);
        }
        assert!(ocupan().1 <= TOPE_BYTES, "{:?}", ocupan());
        assert!(sabido(&store, "g99").is_some());
        assert!(sabido(&store, "catalogo").is_some());
    }
}

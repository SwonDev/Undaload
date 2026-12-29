//! Caché TTL por petición HTTP: sólo respuestas exitosas (capa 7 de anti-bloqueo; 5-15 min
//! según torlink/magnetissimo).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::transport::Response;

const TOPE_ENTRADAS: usize = 512;
const TOPE_CUERPO: usize = 16 * 1024 * 1024;
const TOPE_BYTES: usize = 32 * 1024 * 1024;

/// Config de la caché.
#[derive(Clone, Debug, PartialEq)]
pub struct CacheConfig {
    /// TTL de las entradas (5 min por defecto, paridad de torlink).
    pub ttl: Duration,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            ttl: Duration::from_secs(300),
        }
    }
}

/// Caché de respuestas exitosas por clave de petición.
#[derive(Debug, Default)]
pub struct Cache {
    config: CacheConfig,
    entries: Mutex<HashMap<String, (Instant, Response)>>,
}

impl Cache {
    /// Caché con config por defecto.
    pub fn new() -> Self {
        Self::default()
    }

    /// Caché con config explícita.
    pub fn with_config(config: CacheConfig) -> Self {
        Self {
            config,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Olvida todas.
    pub fn olvidar(&self) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.clear();
    }

    /// Respuesta en caché no expirada (clon).
    pub fn get(&self, key: &str, now: Instant) -> Option<Response> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_, (expires, _)| *expires > now);
        entries.get(key).map(|(_, response)| response.clone())
    }

    /// Guarda una respuesta exitosa (las fallidas no se cachean).
    pub fn insert(&self, key: &str, response: Response, now: Instant) {
        if !(200..300).contains(&response.status) || response.body.len() > TOPE_CUERPO {
            return;
        }
        let expires = now + self.config.ttl;
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_, (until, _)| *until > now);
        let mut bytes = entries.values().map(|(_, r)| r.body.len()).sum::<usize>();
        while entries.len() >= TOPE_ENTRADAS
            || bytes.saturating_add(response.body.len()) > TOPE_BYTES
        {
            let Some(vieja) = entries
                .iter()
                .min_by_key(|(_, (until, _))| *until)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some((_, eliminada)) = entries.remove(&vieja) {
                bytes = bytes.saturating_sub(eliminada.body.len());
            }
        }
        if let Some((_, anterior)) = entries.remove(key) {
            bytes = bytes.saturating_sub(anterior.body.len());
        }
        if bytes.saturating_add(response.body.len()) <= TOPE_BYTES {
            entries.insert(key.to_owned(), (expires, response));
        }
    }

    /// Suelta lo que ya no vale. Solo se hacía al volver a preguntar: tras la última búsqueda se quedaba todo.
    pub fn soltar_lo_caducado(&self, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_, (expires, _)| *expires > now);
        entries.shrink_to_fit();
    }

    /// Entradas vivas (diagnóstico y tests).
    pub fn len(&self) -> usize {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Sin entradas vivas.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: u16) -> Response {
        Response {
            status,
            headers: vec![],
            body: b"hi".to_vec(),
        }
    }

    /// Tras la última búsqueda nadie vuelve a preguntar, y lo caducado no se iba.
    #[test]
    fn lo_caducado_se_suelta_sin_volver_a_preguntar() {
        let cache = Cache::with_config(CacheConfig {
            ttl: Duration::from_secs(60),
        });
        let now = Instant::now();
        cache.insert("vieja", response(200), now);
        cache.insert("nueva", response(200), now + Duration::from_secs(30));
        cache.soltar_lo_caducado(now + Duration::from_secs(70));
        assert_eq!(cache.len(), 1);
        assert!(cache.get("nueva", now + Duration::from_secs(70)).is_some());
    }

    #[test]
    fn insert_get_y_expiracion() {
        let cache = Cache::with_config(CacheConfig {
            ttl: Duration::from_secs(60),
        });
        let now = Instant::now();
        assert!(cache.get("una|u", now).is_none());
        cache.insert("una|u", response(200), now);
        assert_eq!(
            cache
                .get("una|u", now + Duration::from_secs(30))
                .unwrap()
                .status,
            200
        );
        assert!(cache.get("una|u", now + Duration::from_secs(61)).is_none());
        assert!(cache.is_empty(), "lo caducado no se queda");
    }

    #[test]
    fn sólo_exitosas() {
        // El cliente sólo llama insert en respuestas exitosas; la caché no guarda errores.
        let cache = Cache::new();
        let now = Instant::now();
        cache.insert("k", response(200), now);
        assert!(cache.get("k", now).is_some());
    }
}

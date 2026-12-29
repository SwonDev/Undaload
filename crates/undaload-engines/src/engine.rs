//! Motores de descarga disponibles para la app, estado de transferencias y normalización de
//! magnets.
//!
//! [`EngineKind`] dice qué motor lleva cada descarga y [`Transferencia`] es la proyección común que
//! producen todos.

use std::path::PathBuf;

use magnet_url::Magnet;

/// Motor de descarga que gestiona una transferencia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineKind {
    /// Torrents, con librqbit dentro del proceso.
    Rqbit,
    /// eD2k y Kad, con el `amuled` que gobierna la app.
    Amule,
    /// Descarga directa por HTTPS (`undaload_engines::directa::Directas`, IDs `"directa:…"`).
    Directa,
    /// Vídeo de una página pública (`undaload_engines::video::Videos`, IDs `"video:…"`).
    Video,
}

/// Estado de una transferencia, normalizado entre motores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EstadoDescarga {
    /// Descargando o inicializando (metadata, check, DHT).
    Descargando,
    /// Esperando turno en la cola de descargas activas.
    EnCola,
    /// Pausada por el usuario o sin actividad.
    Pausada,
    /// Completada (seed/completa).
    Completada,
    /// Error del motor o del disco.
    Error,
}

impl EstadoDescarga {
    const TODOS: [Self; 5] = [
        Self::Descargando,
        Self::EnCola,
        Self::Pausada,
        Self::Completada,
        Self::Error,
    ];

    /// Con qué se guarda.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Descargando => "descargando",
            Self::EnCola => "en_cola",
            Self::Pausada => "pausada",
            Self::Completada => "completada",
            Self::Error => "error",
        }
    }

    /// El que se guardó. Uno que no se conoce es de una versión posterior: se queda en pausa, que no arranca nada.
    pub(crate) fn de_id(id: &str) -> Self {
        let suyo = Self::TODOS.into_iter().find(|e| e.id() == id);
        suyo.unwrap_or(Self::Pausada)
    }
}

/// Transferencia normalizada que produce cada motor, para la interfaz.
#[derive(Clone, Debug, PartialEq)]
pub struct Transferencia {
    /// Infohash canónico: 40 hex minúsculas (BitTorrent) o 32 hex (ED2K).
    pub infohash: String,
    /// Nombre del torrent o del archivo.
    pub nombre: String,
    /// Progreso 0.0–100.0.
    pub progreso: f64,
    /// Estado normalizado.
    pub estado: EstadoDescarga,
    /// Tamaño total en bytes cuando el motor lo reporta.
    pub tamano: Option<u64>,
    /// Motor que la gestiona.
    pub motor: EngineKind,
    /// Velocidad de bajada en bytes por segundo, si el motor la da.
    pub velocidad: Option<u64>,
    /// Segundos que faltan, si el motor los estima.
    pub restante: Option<u64>,
    /// Archivo o carpeta del contenido en disco, si el motor lo dice.
    pub ruta: Option<PathBuf>,
    /// Velocidad de subida en bytes por segundo, si el motor la da.
    pub subida: Option<u64>,
    /// Total de bytes enviados, si el motor los da.
    pub subido: Option<u64>,
    /// Número de pares conectados, si el motor lo da.
    pub pares: Option<u32>,
    /// El motor revisa lo que hay en el disco antes de bajar o compartir: entonces `progreso` es
    /// lo revisado, no lo descargado. También en una descarga que quedará en pausa.
    pub comprobando: bool,
}

/// ¿Está entera? Un torrent entero que se dejó de compartir está en pausa, y sigue siendo algo terminado.
/// Mientras se comprueba el disco, `progreso` no dice lo que hay.
#[must_use]
pub fn terminada(
    motor: EngineKind,
    estado: EstadoDescarga,
    progreso: f64,
    comprobando: bool,
) -> bool {
    match estado {
        EstadoDescarga::Completada => true,
        EstadoDescarga::Pausada => motor == EngineKind::Rqbit && progreso >= 100.0 && !comprobando,
        EstadoDescarga::Descargando | EstadoDescarga::EnCola | EstadoDescarga::Error => false,
    }
}

impl Transferencia {
    /// ¿Está entera?
    #[must_use]
    pub fn terminada(&self) -> bool {
        terminada(self.motor, self.estado, self.progreso, self.comprobando)
    }
}

/// Infohash canónico (40 hex minúsculas) de un enlace magnet: el v1 (`btih`) si lo trae; si es solo
/// v2 (`btmh`), el suyo recortado, como lo identifican los programas de BitTorrent.
#[must_use]
pub fn magnet_infohash(link: &str) -> Option<String> {
    Magnet::new(link).ok()?;
    let consulta = link.split_once('?')?.1;
    let hash_de = |prefijo: &str, largo: usize| {
        consulta
            .split('&')
            .filter_map(|par| par.split_once('='))
            .filter(|(clave, _)| clave.eq_ignore_ascii_case("xt"))
            .filter_map(|(_, tema)| {
                let tema = tema.replace("%3A", ":").replace("%3a", ":");
                tema.to_ascii_lowercase()
                    .strip_prefix(prefijo)
                    .map(str::to_owned)
            })
            .find(|h| h.len() == largo && h.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    hash_de("urn:btih:", 40)
        // `1220`: SHA-256 de 32 bytes.
        .or_else(|| hash_de("urn:btmh:1220", 64).map(|v2| v2[..40].to_owned()))
}

/// Infohash v1 de un `.torrent` bien formado.
#[must_use]
pub fn torrent_infohash(bytes: &[u8]) -> Option<String> {
    librqbit::torrent_from_bytes(bytes)
        .ok()
        .map(|torrent| torrent.info_hash.as_string())
}

/// Infohash v2 entero (64 hex minúsculas) de un magnet, si lo trae.
#[must_use]
pub fn magnet_v2(link: &str) -> Option<String> {
    let magnet = librqbit::Magnet::parse(link).ok()?;
    magnet.as_id32().map(|v2| v2.as_string())
}

/// Nombre (`dn`) de un enlace magnet; `None` si no es un magnet parseable.
#[must_use]
pub fn magnet_nombre(link: &str) -> Option<String> {
    Magnet::new(link).ok()?.display_name().map(str::to_string)
}

/// Los rastreadores (`tr`) de un enlace magnet.
pub(crate) fn magnet_rastreadores(link: &str) -> Vec<String> {
    librqbit::Magnet::parse(link).map_or_else(|_| Vec::new(), |m| m.trackers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_estado_que_no_se_conoce_se_queda_en_pausa() {
        for estado in EstadoDescarga::TODOS {
            assert_eq!(EstadoDescarga::de_id(estado.id()), estado);
        }
        assert_eq!(EstadoDescarga::de_id("hibernando"), EstadoDescarga::Pausada);
    }

    const SINTEL: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel";
    const SINTEL_HASH: &str = "08ada5a7a6183aae1e09d831df6748d566095a10";

    #[test]
    fn magnet_infohash_canoniza_a_minúsculas() {
        assert_eq!(magnet_infohash(SINTEL).as_deref(), Some(SINTEL_HASH));
        // Xt= con hash en mayúsculas: canonicalización a minúsculas.
        let mayus = "magnet:?xt=urn:btih:08ADA5A7A6183AAE1E09D831DF6748D566095A10&dn=Sintel";
        assert_eq!(magnet_infohash(mayus).as_deref(), Some(SINTEL_HASH));
    }

    #[test]
    fn un_magnet_v2_se_conoce_por_su_hash_recortado_y_uno_hibrido_por_el_v1() {
        let v2 = "xt=urn:btmh:1220E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855";
        let v1 = format!("xt=urn:btih:{SINTEL_HASH}");
        assert_eq!(
            magnet_infohash(&format!("magnet:?{v2}&dn=x")).as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4")
        );
        for hibrido in [format!("magnet:?{v1}&{v2}"), format!("magnet:?{v2}&{v1}")] {
            assert_eq!(magnet_infohash(&hibrido).as_deref(), Some(SINTEL_HASH));
        }
        // Otra función de hash u otro largo no valen.
        for malo in ["1114", "1220"] {
            let enlace = format!("magnet:?xt=urn:btmh:{malo}{}", "ab".repeat(20));
            assert_eq!(magnet_infohash(&enlace), None);
        }
    }

    #[test]
    fn magnet_infohash_rechaza_lo_que_no_es_bittorrent() {
        // Sin xt: no hay hash.
        assert_eq!(magnet_infohash("magnet:?dn=SoloNombre").as_deref(), None);
        // Enlace ED2K: no es magnet.
        let ed2k = "ed2k://|file|ubuntu.iso|3825205248|8B54A3C20FAE9E4B9F7E0C2C8C01B6B1|/";
        assert_eq!(magnet_infohash(ed2k).as_deref(), None);
    }

    #[test]
    fn magnet_infohash_rechaza_hash_corto_o_no_hex() {
        // 39 caracteres: hash inválido.
        let corto = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a1";
        assert_eq!(magnet_infohash(corto).as_deref(), None);
        // 40 caracteres con 'z': no hex.
        let no_hex = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a1z";
        assert_eq!(magnet_infohash(no_hex).as_deref(), None);
    }

    #[test]
    fn magnet_nombre_extrae_dn() {
        assert_eq!(magnet_nombre(SINTEL).as_deref(), Some("Sintel"));
        // Sin dn: None.
        assert_eq!(
            magnet_nombre("magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10")
                .as_deref(),
            None
        );
    }
}

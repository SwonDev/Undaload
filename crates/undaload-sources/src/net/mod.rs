//! Capa de red de `undaload-sources`: transporte HTTP, política de retries, caché TTL, pacing,
//! singleflight, challenges Cloudflare, DoH, snapshots ETag/304 y cliente por fuente.

mod bloqueo;
pub mod cache;
pub mod challenge;
pub mod client;
mod de_verdad;
pub mod doh;
pub mod limites;
#[cfg(feature = "tor")]
pub(crate) mod nombre;
pub mod pace;
pub mod policy;
mod por_donde;
pub mod por_turno;
pub mod proxy;
pub mod snapshot;
pub mod transport;

pub use bloqueo::{Nombrada, preguntar_nombre};
pub use cache::{Cache, CacheConfig};
pub use client::{
    Obtenido, Propias, ReqwestTransport, SourceClient, SourceError, es_bencode_torrent,
    es_url_http, ip_es_local, url_es_local,
};
pub use de_verdad::{con_la_pregunta, de_verdad};
pub use doh::{
    DOH_IPS_FIJAS, DohConfig, DohResolver, codificar_consulta_dns, parsear_respuesta_dns,
    resolver_ips_por_doh_en_interfaz, resolver_por_doh_en_interfaz,
};
pub use pace::{Pacer, PacerConfig, Singleflight};
pub use policy::{Jitter, RetryPolicy};
pub use por_donde::conectar_por;
pub use por_turno::{PorTurno, Turnos};
pub use snapshot::{SnapshotStore, TTL_FEED_COMPLETO};
pub use transport::{HttpTransport, MAX_RESPONSE_BYTES, Method, Request, Response, TransportError};

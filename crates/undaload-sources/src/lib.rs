//! Capa de fuentes de contenido de Undaload: registro de fuentes públicas por categoría,
//! capa de anti-bloqueo (resolución, identidad, pacing, retries, challenges, snapshots,
//! caché, salud, magnet/trackers), ranking y dedupe.
//!
//! Una **fuente** es un endpoint público que se consulta por su adaptador y devuelve resultados normalizados ([`hit::SearchHit`]).
//!
//! # Vista general de los módulos
//!
//! - [`source`]: kinds de fuente (identificador estable + etiqueta).
//! - [`category`]: categorías de Undaload y sus códigos de fuente .
//! - [`hash`]: infohash v1/v2 (parseo y canonicalización hex).
//! - [`magnet`]: parseo y construcción de magnets con trackers de fallback.
//! - [`hit`]: resultado normalizado de búsqueda.
//! - [`abierto`]: proyectos y catálogos de archivos con versiones (GitHub, GitLab, [`homebrew`] y
//!   [`huggingface`]).
//! - [`explorar`]: qué modelos hay en Hugging Face y Civitai, si caben en este Mac y qué baja cada uno.
//! - [`rank`]: score combinado (relevancia + salud de swarm + frescura + confianza).
//! - [`cuentas`]: cuentas de la persona en otros sitios y a qué direcciones puede ir su clave.
//! - [`compras`]: lo que la persona ha comprado en itch.io: entrar con su cuenta, su lista y sus archivos.
//! - [`dedupe`]: dedupe por infohash, sha256 de manifiesto y similitud de título.
//! - [`health`]: salud y breaker por fuente.
//! - [`entera`]: la obra entera: temporadas, películas, discos, libros… con lo que ha dado cada fuente.
//! - [`fichas`]: qué es una obra y qué partes tiene, según TVmaze, Wikidata, `MusicBrainz` y Open Library.
//! - [`net`]: transporte HTTP, retries, caché, pacing, challenges, DoH, snapshots y cliente.
//! - [`piezas`]: trozos de un archivo partido, pistas de un disco y el sitio que encabeza un nombre.
//! - [`juego`]: ficha de un juego: permiso, si funciona en este Mac, y lo que hace falta para jugar.
//! - [`idioma`]: detección de idioma (español de España, latino, VOSE, multi…), expansión de
//!   consultas y resolución de títulos equivalentes vía Wikidata.
//! - [`red_privada`]: cliente Tor incrustado (`arti-client`, feature `tor`) para consultas y
//!   descargas de `.torrent` (nunca BitTorrent).
//! - [`torznab`]: indexador Torznab configurable (Jackett/Prowlarr/feed BoltTorrent) y su feed
//!   RSS 2.0/Atom/Torznab a [`hit::SearchHit`].
//! - [`adaptadores`]: hosts base, cobertura de categoría, rutas de consulta y parseo de cuerpos
//!   de las fuentes que no pasan por el consultor (Gutenberg, LibriVox, Open Library, Wikimedia Commons, LinuxTracker…).

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

pub mod a_quien;
pub mod abierto;
pub mod adaptadores;
pub mod android;
pub mod archivo;
pub mod audiolibro;
pub mod autoria;
pub mod buscador;
pub mod caratulas;
pub mod category;
pub mod cierre;
pub mod clasica;
pub mod clasicos;
pub mod comic;
pub mod compras;
pub mod cuentas;
pub mod dedupe;
pub mod enlaces_de_pagina;
pub mod entera;
pub mod errata;
pub mod explorar;
pub mod fichas;
pub mod firecrawl;
pub mod frases;
pub mod hash;
pub mod health;
pub mod hit;
pub mod homebrew;
pub mod homebrew_casks;
pub mod huggingface;
pub mod idioma;
pub mod juego;
pub mod leida;
pub mod magnet;
pub mod net;
pub mod numerada;
pub mod obra;
pub mod opinion;
pub mod piezas;
pub mod podcast;
pub mod por_dentro;
pub mod procedencia;
pub mod programa;
pub mod propio;
pub mod publicacion;
pub mod rank;
pub mod red_privada;
pub mod region;
pub mod rotulo;
pub mod secreto;
pub mod senas;
pub mod source;
pub mod subtitulos;
mod temas;
pub mod texto;
pub mod titulos;
#[cfg(feature = "tor")]
pub mod tor_atado;
pub mod torznab;
pub mod variantes;
pub mod veto;

pub use adaptadores::comunes::fecha;
pub use category::Category;
pub use hit::SearchHit;
pub use idioma::Idioma;
pub use red_privada::{EstadoTor, RedPrivada, TorTransport};
pub use source::SourceKind;

/// La dirección del repositorio público. Es por donde quien atiende un servicio puede encontrar a quien hace la app: lo piden
/// Wikimedia, MusicBrainz, Open Library y Modrinth. Sin ella no se compila.
pub const DIRECCION_PUBLICA: &str = "https://github.com/SwonDev/Undaload";
const _: () = assert!(
    !DIRECCION_PUBLICA.is_empty(),
    "falta la dirección del repositorio público"
);

/// Qué programa es y qué versión, sin nada de la persona.
pub const AGENTE: &str = concat!("Undaload/", env!("CARGO_PKG_VERSION"));

/// Con lo que la app se presenta a los servicios: su nombre, su versión y su dirección pública.
pub fn agente() -> String {
    format!("{AGENTE} ({DIRECCION_PUBLICA}; desktop application)")
}

#[cfg(test)]
mod pruebas_agente {
    use super::*;

    #[test]
    fn identifica_la_app_con_su_direccion_y_sin_datos_personales() {
        let agente = agente();
        assert!(agente.starts_with("Undaload/"));
        assert!(agente.contains("desktop application"));
        assert!(!agente.contains('@'));
        let suya = DIRECCION_PUBLICA
            .strip_prefix("https://github.com/")
            .expect("el repositorio público");
        assert_eq!(suya.split('/').filter(|p| !p.is_empty()).count(), 2);
        assert!(agente.contains(DIRECCION_PUBLICA));
    }
}

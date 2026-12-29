//! Las fuentes que no dejan buscar a quien llega por Tor. Se dice cuál es, y la persona elige con cada una: probar por otra
//! salida o preguntarle esa vez por su conexión. Nada de esto se hace solo.
//!
//! Lo mismo con las webs, en el navegador: `navegador::otra_salida`.

use undaload_sources::SourceKind;
use undaload_sources::red_privada::Via;

use crate::consultor;
use crate::runtime;
use crate::state::{Respuesta, State};

/// Lo que dice una fuente cuando contesta que no y se le ha preguntado por Tor.
pub(crate) const RECHAZA: &str = "No deja buscar por Tor";

/// El motivo de un fallo, si se le ha preguntado por Tor: a quien va por él, un «prohibido» le dice eso y no que haga falta ir a
/// su web.
pub(crate) fn motivo(error: String) -> String {
    const PROHIBIDO: [&str; 3] = ["error 403", "error 406", "error 451"];
    let rechaza = error == consultor::COMPROBACION || PROHIBIDO.iter().any(|p| error.ends_with(p));
    if rechaza { RECHAZA.to_owned() } else { error }
}

/// ¿Se puede probar con ella por otro lado? Las que siguen reintentándolo solas, todavía no.
pub(crate) fn hay_otro_camino(s: &State, kind: SourceKind) -> bool {
    let propia = matches!(
        kind,
        SourceKind::Torznab | SourceKind::Propio | SourceKind::Ed2k
    );
    let Some(b) = s.busqueda.as_ref().filter(|b| b.privada && !propia) else {
        return false;
    };
    let falla = b.fuentes.iter().any(|(k, r)| {
        let Respuesta::Fallo(m) = r else { return false };
        *k == kind && (!consultor::es_pasajero(m) || b.rendidas.contains(k))
    });
    s.preferencias.privada && s.via == Via::Tor && falla
}

/// Las que lo han dicho claro.
pub(crate) fn rechazan(s: &State) -> Vec<SourceKind> {
    let fuentes = s.busqueda.iter().flat_map(|b| &b.fuentes);
    fuentes
        .filter(|(k, r)| matches!(r, Respuesta::Fallo(m) if m == RECHAZA) && hay_otro_camino(s, *k))
        .map(|(k, _)| *k)
        .collect()
}

/// «Otra salida».
pub(crate) fn otra_salida(s: &mut State, kind: SourceKind) {
    if hay_otro_camino(s, kind) {
        s.entorno.infra().otra_salida(kind);
        runtime::preguntar_a_una(s, kind, false);
    }
}

/// «Preguntarle por mi conexión». Vale para esta búsqueda: la siguiente vuelve a ir por Tor.
pub(crate) fn por_mi_conexion(s: &mut State, kind: SourceKind) {
    if hay_otro_camino(s, kind) {
        runtime::preguntar_a_una(s, kind, true);
    }
}

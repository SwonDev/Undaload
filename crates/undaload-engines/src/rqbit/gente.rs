//! A quién se puede llamar de cada torrent, y volver a buscar más.

use std::net::SocketAddr;

use librqbit::PeerStatsFilter;

use super::RqbitEngine;

/// Con más, se tarda más en llamarlos que en encontrar otros.
const CUANTOS: usize = 40;

impl RqbitEngine {
    /// A quién se está conectado y se podría volver a llamar, por lo que ha dado. El que ha llamado él lo hizo desde un
    /// puerto cualquiera, y al que nos presentaron no se llega sin que nos vuelvan a presentar.
    pub(crate) fn a_quien_llamar(&self, infohash: &str) -> Vec<SocketAddr> {
        let Ok(handle) = self.torrent(infohash) else {
            return Vec::new();
        };
        // La gente de uno privado la reparte su rastreador, y nadie más.
        let privado = handle.with_metadata(|m| m.info.info().private);
        if privado.unwrap_or(true)
            || self.session.peer_net_of(&handle) == librqbit::i2p::PeerNet::I2pOnly
        {
            return Vec::new();
        }
        let Some(vivo) = handle.live() else {
            return Vec::new();
        };
        let gente = vivo
            .per_peer_stats_snapshot(PeerStatsFilter::default())
            .peers;
        let mut suyos: Vec<(u64, SocketAddr)> = gente
            .into_iter()
            .filter(|(_, p)| !p.incoming && !p.introduced)
            .filter_map(|(direccion, p)| Some((p.counters.fetched_bytes, direccion.parse().ok()?)))
            .collect();
        suyos.sort_unstable_by(|a, b| b.cmp(a));
        suyos.truncate(CUANTOS);
        suyos.into_iter().map(|(_, direccion)| direccion).collect()
    }

    /// Los llama. `false` si el torrent aún no está en marcha y no hay a quién dárselos.
    pub(crate) fn llamar_a(&self, infohash: &str, gente: &[SocketAddr]) -> bool {
        let Some(vivo) = self.torrent(infohash).ok().and_then(|t| t.live()) else {
            return false;
        };
        for direccion in gente {
            // Si ya está con él no hace nada, y a quien se ha vetado lo salta el motor.
            let _ = vivo.add_peer_if_not_seen(*direccion);
        }
        true
    }

    /// Pregunta ahora a sus rastreadores, sin esperar a que les toque. La red DHT ya se consulta sola cada poco.
    pub(crate) fn buscar_mas_gente(&self, infohash: &str) {
        if let Ok(torrent) = self.torrent(infohash) {
            torrent.reannounce();
        }
    }
}

use std::{sync::Arc, time::Instant};

use librqbit_core::speed_estimator::SpeedEstimator;
use parking_lot::Mutex;
use snapshot::SessionStatsSnapshot;
use tokio::sync::Notify;
use tracing::debug_span;

use crate::{
    Session,
    torrent_state::{live::speed::{self, Measured, Step}, peers::stats::AggregatePeerStatsAtomic},
};

pub mod snapshot;

gen_stats!(SessionCountersAtomic SessionCountersSnapshot, [
    fetched_bytes u64,
    uploaded_bytes u64,
    incoming u64,
    blocked_incoming u64,
    blocked_outgoing u64,
    wasted_bytes u64,
    request_latency_ms u64,
    requests_answered u64
], []);

pub struct SessionStats {
    pub counters: SessionCountersAtomic,
    pub peers: Arc<AggregatePeerStatsAtomic>,
    pub down_speed_estimator: SpeedEstimator,
    pub up_speed_estimator: SpeedEstimator,
    pub startup_time: Instant,
    /// Undaload: the live torrents, whose speed is measured (`start_measuring_torrents`).
    measured: Mutex<Vec<Measured>>,
    one_more: Notify,
}

impl SessionStats {
    pub fn new() -> Self {
        SessionStats {
            counters: Default::default(),
            peers: Default::default(),
            down_speed_estimator: SpeedEstimator::new(5),
            up_speed_estimator: SpeedEstimator::new(5),
            startup_time: Instant::now(),
            measured: Default::default(),
            one_more: Notify::new(),
        }
    }

    pub(crate) fn measure(&self, torrent: Measured) {
        self.measured.lock().push(torrent);
        self.one_more.notify_one();
    }
}

impl Default for SessionStats {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// Undaload (from BoltTorrent 2.8): the speeds of all live torrents, in one task. Without any it sleeps.
    pub(crate) fn start_measuring_torrents(self: &Arc<Self>) {
        let stats = Arc::downgrade(&self.stats);
        self.spawn(debug_span!(parent: self.rs(), "torrent_speeds"), "torrent_speeds", async move {
            loop {
                let Some(stats) = stats.upgrade() else {
                    return Ok(());
                };
                let (mut moving, now) = (false, Instant::now());
                let some = {
                    let mut measured = stats.measured.lock();
                    measured.retain_mut(|torrent| match torrent.measure(now) {
                        Step::Gone => false,
                        Step::Resting => true,
                        Step::Moving => {
                            moving = true;
                            true
                        }
                    });
                    !measured.is_empty()
                };
                if some {
                    tokio::time::sleep(if moving { speed::STEP } else { speed::REST }).await;
                } else {
                    stats.one_more.notified().await;
                }
            }
        });
    }

    pub fn stats_snapshot(&self) -> SessionStatsSnapshot {
        SessionStatsSnapshot::from((&*self.stats, self.connector.stats().snapshot()))
    }
}

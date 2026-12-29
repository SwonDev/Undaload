//! Undaload (from BoltTorrent 2.8, `de178477`): how fast a live torrent sends and receives, measured ten times a
//! second while something moves. One task of the session goes over all of them
//! (`Session::start_measuring_torrents`).

use std::{
    sync::{Arc, Weak, atomic::Ordering},
    time::{Duration, Instant},
};

use librqbit_core::speed_estimator::SpeedEstimator;

use super::TorrentStateLive;

pub(crate) const STEP: Duration = Duration::from_millis(100);
/// How often the torrents are looked at while none of them moves anything.
pub(crate) const REST: Duration = Duration::from_millis(500);
/// Steps in the window of the speeds (`SpeedEstimator::default`).
const WINDOW: u32 = 5;

pub(crate) struct Measured {
    torrent: Weak<TorrentStateLive>,
    /// Received and sent, at the last step.
    moved: [u64; 2],
    /// Steps since then in which nothing moved. With more than the window has, both speeds are 0.
    still: u32,
}

/// What a step says of a torrent.
pub(crate) enum Step {
    Gone,
    Resting,
    Moving,
}

impl Measured {
    pub(super) fn new(torrent: &Arc<TorrentStateLive>) -> Self {
        Self { torrent: Arc::downgrade(torrent), moved: [0; 2], still: 0 }
    }

    pub(crate) fn measure(&mut self, now: Instant) -> Step {
        let Some(t) = self.torrent.upgrade() else {
            return Step::Gone;
        };
        let moved = [&t.stats.fetched_bytes, &t.stats.uploaded_bytes]
            .map(|bytes| bytes.load(Ordering::Relaxed));
        if moved != self.moved {
            if self.still > WINDOW {
                rested(&t.down_speed_estimator, self.moved[0], now);
                rested(&t.up_speed_estimator, self.moved[1], now);
            }
            (self.moved, self.still) = (moved, 0);
        } else if self.still > WINDOW {
            return Step::Resting;
        } else {
            self.still += 1;
        }
        let remaining = {
            let g = t.lock_read("get_remaining_bytes");
            g.get_chunks().ok().map(|chunks| chunks.get_remaining_bytes())
        };
        if remaining.is_some() {
            t.down_speed_estimator.add_snapshot(moved[0], remaining, now);
            t.up_speed_estimator.add_snapshot(moved[1], None, now);
        }
        Step::Moving
    }
}

/// Something moves at `now` after a rest whose steps were not told: as if each had been, with nothing moved in it.
fn rested(speed: &SpeedEstimator, bytes: u64, now: Instant) {
    for before in (1..=WINDOW).rev().filter_map(|i| now.checked_sub(STEP * i)) {
        speed.add_snapshot(bytes, None, before);
    }
}

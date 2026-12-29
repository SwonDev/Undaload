//! Undaload: how many blocks to have asked of a peer at once.
//!
//! rqbit asked for 128 (2 MiB) of every peer. From one that is 100 ms away that is 20 MB/s at most,
//! however fast it is; and one that sends 100 KB/s gets work for 20 seconds, and with it pieces
//! that a faster peer could have brought long ago. Here it is what the peer sends in a while,
//! measured as it goes.

use std::time::{Duration, Instant};

/// How far ahead to ask: far more than any round trip, so the peer never runs out of work.
const AHEAD: f64 = 2.0;
/// While somebody watches a file as it downloads: what he needs next is asked for after all
/// that was asked before.
const AHEAD_STREAMING: f64 = 0.5;
/// Before anything is known of the peer.
const START: usize = 64;
const LEAST: usize = 8;
const MOST: usize = 2000;
/// For peers that do not say how many requests they keep (`reqq`): what libtorrent assumes.
const UNTOLD: usize = 250;
const MEASURED_EVERY: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub(super) struct RequestWindow {
    /// Set by the one who uses the library: it does not change by itself then.
    fixed: Option<usize>,
    ceiling: usize,
    /// Blocks per second.
    rate: Option<f64>,
    since: Instant,
    received: u32,
}

impl RequestWindow {
    pub(super) fn new(fixed: Option<usize>) -> Self {
        Self {
            fixed: fixed.map(|n| n.max(1)),
            ceiling: UNTOLD,
            rate: None,
            since: Instant::now(),
            received: 0,
        }
    }

    /// The peer said how many requests it keeps; it drops the others.
    pub(super) fn set_reqq(&mut self, reqq: usize) {
        self.ceiling = reqq.min(MOST);
    }

    pub(super) fn get(&self, streaming: bool) -> usize {
        if let Some(fixed) = self.fixed {
            return fixed.min(self.ceiling.max(1));
        }
        let ahead = if streaming { AHEAD_STREAMING } else { AHEAD };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let wanted = self.rate.map_or(START, |rate| (rate * ahead) as usize);
        wanted.max(LEAST).min(self.ceiling.max(1))
    }

    /// A block came. Returns whether the window may have changed.
    pub(super) fn on_block(&mut self, now: Instant) -> bool {
        self.received += 1;
        let elapsed = now.duration_since(self.since);
        if elapsed < MEASURED_EVERY {
            return false;
        }
        let rate = f64::from(self.received) / elapsed.as_secs_f64();
        // It follows a rise at once and a fall by halves: a pause does not empty the window.
        self.rate = Some(self.rate.map_or(rate, |before| rate.max((before + rate) / 2.0)));
        (self.since, self.received) = (now, 0);
        true
    }

    /// It was choked: the time without blocks says nothing of its speed.
    pub(super) fn restart(&mut self, now: Instant) {
        (self.since, self.received) = (now, 0);
    }
}

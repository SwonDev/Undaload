use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};

#[derive(Default, Debug)]
pub(crate) struct PeerCountersAtomic {
    pub fetched_bytes: AtomicU64,
    pub uploaded_bytes: AtomicU64,
    pub total_time_connecting_ms: AtomicU64,
    pub incoming_connections: AtomicU32,
    /// Undaload: those over TCP, which only come in through an open port.
    pub incoming_tcp_connections: AtomicU32,
    pub outgoing_connection_attempts: AtomicU32,
    pub outgoing_connections: AtomicU32,
    pub errors: AtomicU32,
    pub fetched_chunks: AtomicU32,
    pub downloaded_and_checked_pieces: AtomicU32,
    pub downloaded_and_checked_bytes: AtomicU64,
    /// Undaload: bytes of the blocks we asked it for, checked or not.
    pub asked_bytes: AtomicU64,
    /// Undaload: whole pieces of its own that failed the hash check.
    pub bad_pieces: AtomicU32,
    pub total_piece_download_ms: AtomicU64,
    pub times_stolen_from_me: AtomicU32,
    pub times_i_stole: AtomicU32,
    /// Connections whose payload was RC4-encrypted (MSE).
    pub encrypted_connections: AtomicU32,
}

impl PeerCountersAtomic {
    pub(crate) fn on_piece_completed(&self, piece_len: u64, elapsed: Duration) {
        #[allow(clippy::cast_possible_truncation)]
        let elapsed = elapsed.as_millis() as u64;
        self.total_piece_download_ms
            .fetch_add(elapsed, Ordering::Release);
        self.downloaded_and_checked_pieces
            .fetch_add(1, Ordering::Release);
        self.downloaded_and_checked_bytes
            .fetch_add(piece_len, Ordering::Relaxed);
    }

    pub(crate) fn average_piece_download_time(&self) -> Option<Duration> {
        let downloaded_pieces = self.downloaded_and_checked_pieces.load(Ordering::Acquire);
        let total_download_time = self.total_piece_download_ms.load(Ordering::Acquire);
        if total_download_time == 0 || downloaded_pieces == 0 {
            return None;
        }
        Some(Duration::from_millis(
            total_download_time / downloaded_pieces as u64,
        ))
    }
}

fn backoff() -> ExponentialBackoff {
    ExponentialBuilder::new()
        .with_min_delay(Duration::from_secs(10))
        .with_factor(6.)
        .with_jitter()
        .with_max_delay(Duration::from_secs(3600))
        .with_total_delay(Some(Duration::from_secs(86400)))
        .without_max_times()
        .build()
}

/// Undaload: a peer that was delivering and got cut (Wi-Fi drop, router hiccup) is retried after 1, 2,
/// 4 and 8 seconds before falling back to the slow schedule. With few peers, waiting 10-20 s for the
/// only good one stalled the whole torrent.
const QUICK_RETRIES: u32 = 4;

#[derive(Debug)]
pub(crate) struct PeerStats {
    pub counters: Arc<PeerCountersAtomic>,
    pub backoff: ExponentialBackoff,
    /// Verified bytes the peer had brought when it last died.
    delivered: u64,
    /// Quick retries already spent since it last delivered.
    quick: u32,
    /// What it had sent, checked or not, when it last died.
    sent: u64,
    /// Bad pieces it had sent when it last delivered.
    bad: u32,
    /// It got quick retries for data that was not checked yet. Once, until it delivers.
    trusted: bool,
}

impl Default for PeerStats {
    fn default() -> Self {
        Self {
            counters: Arc::new(Default::default()),
            backoff: backoff(),
            delivered: 0,
            quick: QUICK_RETRIES,
            sent: 0,
            bad: 0,
            trusted: false,
        }
    }
}

impl PeerStats {
    pub fn reset_backoff(&mut self) {
        self.backoff = backoff();
    }

    /// How long to wait before calling a peer that just died; `None` gives up on it.
    pub fn next_retry(&mut self) -> Option<Duration> {
        let delivered = self
            .counters
            .downloaded_and_checked_bytes
            .load(Ordering::Relaxed);
        let sent = self.counters.asked_bytes.load(Ordering::Relaxed);
        let bad = self.counters.bad_pieces.load(Ordering::Relaxed);
        let was_sending = sent > std::mem::replace(&mut self.sent, sent);
        if delivered > self.delivered {
            self.delivered = delivered;
            self.quick = 0;
            self.bad = bad;
            self.trusted = false;
            self.reset_backoff();
        } else if was_sending && !self.trusted && self.quick == QUICK_RETRIES && bad == self.bad {
            // The cut came before its first piece was whole, or before it was checked. It may be
            // sending garbage: it gets this once, and not again until a piece of its own is right.
            self.trusted = true;
            self.quick = 0;
        }
        if self.trusted && bad > self.bad {
            self.quick = QUICK_RETRIES;
        }
        if self.quick < QUICK_RETRIES {
            let wait = Duration::from_secs(1 << self.quick);
            self.quick += 1;
            return Some(wait);
        }
        self.backoff.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: [u64; 4] = [1, 2, 4, 8];

    fn sends(p: &PeerStats) {
        p.counters.asked_bytes.fetch_add(16_384, Ordering::Relaxed);
    }

    /// The waits of the next deaths, with the peer sending something before each one.
    fn waits(p: &mut PeerStats, deaths: usize) -> Vec<u64> {
        (0..deaths)
            .map(|_| {
                sends(p);
                p.next_retry().expect("not given up").as_secs()
            })
            .collect()
    }

    #[test]
    fn a_cut_before_the_first_checked_piece_is_retried_quickly_once() {
        let mut p = PeerStats::default();
        assert_eq!(waits(&mut p, 4), QUICK);
        // It never got a piece right: whatever it sends now, it waits like anybody.
        assert!(waits(&mut p, 2).iter().all(|w| *w >= 10));
        p.counters.on_piece_completed(1 << 18, Duration::from_secs(1));
        assert_eq!(waits(&mut p, 4), QUICK);
    }

    #[test]
    fn who_sends_bad_pieces_or_nothing_is_not_retried_quickly() {
        let mut silent = PeerStats::default();
        assert!(silent.next_retry().expect("first").as_secs() >= 10);

        let mut bad = PeerStats::default();
        bad.counters.bad_pieces.fetch_add(1, Ordering::Relaxed);
        assert!(waits(&mut bad, 2).iter().all(|w| *w >= 10));

        // The check may end after the cut: it loses the quick ones it had left.
        let mut late = PeerStats::default();
        assert_eq!(waits(&mut late, 1), [1]);
        late.counters.bad_pieces.fetch_add(1, Ordering::Relaxed);
        assert!(waits(&mut late, 2).iter().all(|w| *w >= 10));
    }
}

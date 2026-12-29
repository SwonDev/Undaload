//! Undaload: how the search for what a magnet holds is going, while there is no torrent to ask.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;

use parking_lot::Mutex;
use tracker_comms::TrackerEvent;

/// Past this many addresses new ones are not noted.
const MAX_NOTED: usize = 4_096;

/// What one tracker has said last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Nothing,
    Failed,
    Knows { seeders: u32, others: u32 },
}

#[derive(Debug, Default)]
struct Noted {
    trackers: HashMap<String, Said>,
    found: HashSet<SocketAddr>,
    failed: HashSet<SocketAddr>,
}

/// Given in [`crate::AddTorrentOptions::magnet_progress`], it is written as the search goes. The same one can
/// be given to several searches of the same magnet, one after another.
#[derive(Debug, Default)]
pub struct MagnetProgress(Mutex<Noted>);

/// The numbers of a [`MagnetProgress`] at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MagnetNumbers {
    /// Trackers that are being asked.
    pub trackers: usize,
    /// Those that have answered, and those that have not been able to.
    pub answered: usize,
    pub failed: usize,
    /// Those that know somebody.
    pub know: usize,
    /// The most people with the whole torrent that one of them has named.
    pub seeders: u32,
    /// Addresses found, by trackers, the DHT or the local network.
    pub found: usize,
    /// Those that could not be reached, or did not say what the torrent holds.
    pub closed: usize,
}

impl MagnetProgress {
    pub fn numbers(&self) -> MagnetNumbers {
        let noted = self.0.lock();
        let mut n = MagnetNumbers {
            trackers: noted.trackers.len(),
            found: noted.found.len(),
            closed: noted.failed.len(),
            ..Default::default()
        };
        for said in noted.trackers.values() {
            match said {
                Said::Nothing => {}
                Said::Failed => n.failed += 1,
                Said::Knows { seeders, others } => {
                    n.answered += 1;
                    n.know += usize::from(seeders + others > 0);
                    n.seeders = n.seeders.max(*seeders);
                }
            }
        }
        n
    }

    pub(crate) fn asking<'a>(&self, trackers: impl Iterator<Item = &'a url::Url>) {
        let mut noted = self.0.lock();
        for tracker in trackers {
            noted
                .trackers
                .entry(tracker.to_string())
                .or_insert(Said::Nothing);
        }
    }

    pub(crate) fn tracker(&self, tracker: &url::Url, event: &TrackerEvent) {
        let said = match event {
            TrackerEvent::Announced {
                seeders,
                leechers,
                peers,
                ..
            } => {
                // We count as one of those who do not have it yet, and get our own address back.
                let others = (*peers as u32)
                    .max(leechers.unwrap_or_default())
                    .saturating_sub(1);
                Said::Knows {
                    seeders: seeders.unwrap_or_default(),
                    others: others.min(u32::MAX / 2),
                }
            }
            TrackerEvent::Failed(_) => Said::Failed,
        };
        self.0.lock().trackers.insert(tracker.to_string(), said);
    }

    pub(crate) fn found(&self, addr: SocketAddr) {
        let mut noted = self.0.lock();
        if noted.found.len() < MAX_NOTED {
            noted.found.insert(addr);
        }
    }

    pub(crate) fn closed(&self, addr: SocketAddr) {
        let mut noted = self.0.lock();
        if noted.found.contains(&addr) {
            noted.failed.insert(addr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn numbers_follow_what_each_tracker_said_last() {
        let p = MagnetProgress::default();
        let urls: Vec<url::Url> = (1..=3)
            .map(|i| format!("udp://t{i}.example:1/a").parse().unwrap())
            .collect();
        p.asking(urls.iter());
        assert_eq!(p.numbers().trackers, 3);
        let said = |seeders, leechers| TrackerEvent::Announced {
            seeders: Some(seeders),
            leechers: Some(leechers),
            peers: 0,
            interval: Duration::from_secs(1),
            warning: None,
        };
        // Only we are there.
        p.tracker(&urls[0], &said(0, 1));
        p.tracker(&urls[1], &TrackerEvent::Failed("no".into()));
        let n = p.numbers();
        assert_eq!((n.answered, n.failed, n.know, n.seeders), (1, 1, 0, 0));
        p.tracker(&urls[1], &said(18, 0));
        let n = p.numbers();
        assert_eq!((n.answered, n.failed, n.know, n.seeders), (2, 0, 1, 18));
        // Asking again does not forget it.
        p.asking(urls.iter());
        assert_eq!(p.numbers().answered, 2);

        let a: SocketAddr = "192.0.2.1:5".parse().unwrap();
        p.closed(a);
        assert_eq!(p.numbers().closed, 0, "nobody had named it");
        p.found(a);
        p.found(a);
        p.closed(a);
        assert_eq!((p.numbers().found, p.numbers().closed), (1, 1));
    }
}

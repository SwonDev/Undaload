//! Undaload: BEP 55. Two peers behind routers that let nobody in can still talk if a third one,
//! connected to both, tells them to call each other at the same moment: each router has just seen
//! its own side write to the other, and lets the answer in. It takes uTP, and that all of it goes
//! through the one UDP port the session listens on.
//!
//! uTP is for this only: with one packet lost in two hundred it is several times slower than TCP.
//! What goes on in each torrent is in `torrent_state/live/introductions.rs`.

use std::{
    collections::HashMap,
    hash::Hash,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

/// Peers that call us over uTP without having been introduced. The rest find nobody there and
/// call over TCP, as they do with any program without uTP.
const UNEXPECTED: usize = 8;
/// Introduced peers called at once, and how many of them without having asked for it: nobody can
/// take the places of those we want to talk to.
const CALLS_AT_ONCE: usize = 6;
const UNASKED_AT_ONCE: usize = 4;
/// How long a call from outside says that others can call: a laptop changes networks.
const REACHABLE: Duration = Duration::from_secs(30 * 60);
const WINDOW: Duration = Duration::from_secs(60);
/// librqbit-utp ends a connection ten seconds after the last thing that came, also when it owes us
/// no answer, and those who can introduce us have little to say. More than what a peer may be
/// silent for, which is what counts. One that is gone is noticed all the same: what we send to it
/// is repeated a few times only.
pub(crate) const UTP_SILENCE: Duration = Duration::from_secs(180);

/// In a minute, what we ask others for.
const ASKED: u32 = 20;
const ASKED_OF_ONE: u32 = 6;
/// In a minute, calls made because somebody said so. Anybody can name any address, so few to one
/// computer, whatever the port.
const CALLS: u32 = 20;
const CALLS_BY_ONE: u32 = 6;
const CALLS_TO_ONE: u32 = 3;
/// In a minute, introductions made.
const MADE: u32 = 60;
const MADE_FOR_ONE: u32 = 6;
const MADE_TO_ONE: u32 = 6;

/// How many times something was done in this minute, in all and for each `K`.
struct PerMinute<K> {
    since: Instant,
    total: u32,
    each: HashMap<K, u32>,
}

impl<K: Eq + Hash + Copy> PerMinute<K> {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            total: 0,
            each: HashMap::new(),
        }
    }

    /// Whether it may be done once more; if so it counts for all of `keys`. No more of them are
    /// remembered than times it may be done.
    fn take<const N: usize>(&mut self, now: Instant, most: u32, keys: [(K, u32); N]) -> bool {
        if now.duration_since(self.since) >= WINDOW {
            self.since = now;
            self.total = 0;
            self.each.clear();
        }
        let done = |k: &K| self.each.get(k).copied().unwrap_or(0);
        if self.total >= most || keys.iter().any(|(k, most)| done(k) >= *most) {
            return false;
        }
        self.total += 1;
        for (k, _) in keys {
            *self.each.entry(k).or_default() += 1;
        }
        true
    }
}

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Key {
    /// The one who asks, or tells.
    By(IpAddr),
    /// The computer it is about.
    To(IpAddr),
    /// The peer it is about.
    Peer(SocketAddr),
}

struct Counts {
    asked: PerMinute<Key>,
    calls: PerMinute<Key>,
    made: PerMinute<Key>,
    told: PerMinute<Key>,
}

impl Counts {
    /// Whether we asked to be introduced to `addr` a moment ago.
    fn asked_for(&self, addr: SocketAddr) -> bool {
        self.asked.since.elapsed() < WINDOW && self.asked.each.contains_key(&Key::Peer(addr))
    }
}

/// What the torrents of a session share.
pub(crate) struct Introductions {
    counts: Mutex<Counts>,
    /// The introduced peers being called, that are calling us too.
    calling: watch::Sender<Vec<SocketAddr>>,
    unexpected: Arc<Semaphore>,
    /// When somebody from outside last called us over TCP: we need no introductions to be found.
    reached: Mutex<Option<Instant>>,
}

impl Introductions {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            counts: Mutex::new(Counts {
                asked: PerMinute::new(),
                calls: PerMinute::new(),
                made: PerMinute::new(),
                told: PerMinute::new(),
            }),
            calling: watch::Sender::new(Vec::new()),
            unexpected: Arc::new(Semaphore::new(UNEXPECTED)),
            reached: Mutex::new(None),
        })
    }

    pub(crate) fn note_reached(&self) {
        *self.reached.lock() = Some(Instant::now());
    }

    pub(crate) fn reachable(&self) -> bool {
        self.reached
            .lock()
            .is_some_and(|t| t.elapsed() < REACHABLE)
    }

    /// Whether to ask `introducer` for `target`, once a minute at most.
    pub(crate) fn may_ask(&self, introducer: IpAddr, target: SocketAddr) -> bool {
        self.counts.lock().asked.take(
            Instant::now(),
            ASKED,
            [
                (Key::By(introducer.to_canonical()), ASKED_OF_ONE),
                (Key::Peer(target), 1),
            ],
        )
    }

    /// Whether to look at what `by` asks for. Counted also if nothing comes of it.
    pub(crate) fn may_be_asked(&self, by: IpAddr) -> bool {
        self.counts.lock().made.take(
            Instant::now(),
            MADE,
            [(Key::By(by.to_canonical()), MADE_FOR_ONE)],
        )
    }

    /// Whether to bother `target` with one more introduction.
    pub(crate) fn may_introduce_to(&self, target: IpAddr) -> bool {
        self.counts.lock().told.take(
            Instant::now(),
            MADE,
            [(Key::To(target.to_canonical()), MADE_TO_ONE)],
        )
    }

    /// Whether to call `addr` because `by` says that it is calling us. As long as what is
    /// returned lives, its call is let in.
    pub(crate) fn call(self: &Arc<Self>, by: IpAddr, addr: SocketAddr) -> Option<Calling> {
        if !can_be_called(addr) {
            return None;
        }
        let mut may = false;
        self.calling.send_if_modified(|calling| {
            let mut counts = self.counts.lock();
            let asked = counts.asked_for(addr);
            let (at_once, most, by_one) = if asked {
                (CALLS_AT_ONCE, CALLS + ASKED, CALLS + ASKED)
            } else {
                (UNASKED_AT_ONCE, CALLS, CALLS_BY_ONE)
            };
            may = calling.len() < at_once
                && !calling.contains(&addr)
                && counts.calls.take(
                    Instant::now(),
                    most,
                    [
                        (Key::By(by.to_canonical()), by_one),
                        (Key::To(addr.ip()), CALLS_TO_ONE),
                    ],
                );
            if may {
                calling.push(addr);
            }
            may
        });
        may.then(|| Calling {
            of: self.clone(),
            addr,
        })
    }

    /// Whether a call from `addr` is that of a peer we are being introduced to: we are calling it, or
    /// we asked for it and it was told before us.
    pub(crate) fn expects(&self, addr: SocketAddr) -> bool {
        self.calling.borrow().contains(&addr) || self.counts.lock().asked_for(addr)
    }

    /// Waits until somebody may come in over uTP: with a place for whoever it is, or without
    /// one because an introduced peer is expected.
    pub(crate) async fn room(&self) -> Option<OwnedSemaphorePermit> {
        let mut calling = self.calling.subscribe();
        tokio::select! {
            biased;
            place = self.unexpected.clone().acquire_owned() => place.ok(),
            _ = calling.wait_for(|c| !c.is_empty()) => None,
        }
    }
}

/// An introduced peer is being called.
pub(crate) struct Calling {
    of: Arc<Introductions>,
    addr: SocketAddr,
}

impl Drop for Calling {
    fn drop(&mut self) {
        self.of.calling.send_modify(|c| c.retain(|a| *a != self.addr));
    }
}

/// Whether an address another peer gives can be that of a peer behind a router. Below 1024 are the
/// ports of other services, and routers give none of them out (RFC 4787, 4.2.2).
pub(crate) fn can_be_called(addr: SocketAddr) -> bool {
    let nobody = match addr.ip().to_canonical() {
        IpAddr::V4(ip) => ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast(),
        IpAddr::V6(ip) => ip.is_unspecified() || ip.is_multicast(),
    };
    addr.port() >= 1024 && !nobody
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn a_minute_has_its_limits_in_all_and_for_each() {
        let mut p = PerMinute::new();
        let start = p.since;
        assert!(p.take(start, 3, [(1, 2), (9, 5)]));
        assert!(p.take(start, 3, [(1, 2), (9, 5)]));
        assert!(!p.take(start, 3, [(1, 2), (9, 5)]), "two for this one");
        assert!(p.take(start, 3, [(2, 2), (9, 5)]));
        assert!(!p.take(start, 3, [(3, 2), (9, 5)]), "three in all");
        assert_eq!(p.each.len(), 3, "what is refused is not remembered");
        assert!(p.take(start + WINDOW, 3, [(1, 2), (9, 5)]));
        assert_eq!(p.each.len(), 2);
    }

    #[test]
    fn nobody_makes_us_call_the_same_computer_over_and_over() {
        let i = Introductions::new();
        let calls = |from: u8, port: u16| {
            i.call([203, 0, 113, from].into(), SocketAddr::from(([198, 51, 100, 7], port)))
        };
        // Told by several, and to other ports each time.
        let made = (0..200u16).filter(|n| calls((n % 50) as u8, 2000 + n).is_some());
        assert_eq!(made.count(), CALLS_TO_ONE as usize);
        // The same teller, about others.
        let made = (0..200u8).filter(|n| {
            let to = SocketAddr::from(([198, 51, 101, *n], 6881));
            i.call([192, 0, 2, 1].into(), to).is_some()
        });
        assert_eq!(made.count(), CALLS_BY_ONE as usize);
        let made = (0..200u8).filter(|n| {
            let to = SocketAddr::from(([198, 51, 102, *n], 6881));
            i.call([192, 0, 3, *n].into(), to).is_some()
        });
        assert_eq!(made.count() as u32, CALLS - CALLS_TO_ONE - CALLS_BY_ONE);
    }

    #[test]
    fn few_are_called_at_once_and_each_one_once() {
        let i = Introductions::new();
        let to = |n: u8| SocketAddr::from(([198, 51, 100, n], 6881));
        let mut calls: Vec<_> = (0..UNASKED_AT_ONCE as u8)
            .map(|n| i.call([192, 0, 2, n].into(), to(n)).unwrap())
            .collect();
        assert!(i.expects(to(0)));
        assert!(i.call([192, 0, 2, 100].into(), to(100)).is_none());
        calls.remove(0);
        assert!(!i.expects(to(0)));
        assert!(i.call([192, 0, 2, 101].into(), to(1)).is_none(), "under way");
        calls.push(i.call([192, 0, 2, 102].into(), to(100)).unwrap());

        // Those we asked for have places of their own, also once the minute's calls are spent.
        while i.counts.lock().calls.take(Instant::now(), CALLS, []) {}
        for n in 200..200 + (CALLS_AT_ONCE - UNASKED_AT_ONCE) as u8 {
            assert!(i.call([192, 0, 2, 1].into(), to(n)).is_none());
            assert!(i.may_ask([192, 0, 2, 1].into(), to(n)));
            calls.push(i.call([192, 0, 2, 1].into(), to(n)).unwrap());
        }
        assert!(i.may_ask([192, 0, 2, 1].into(), to(250)));
        assert!(i.call([192, 0, 2, 1].into(), to(250)).is_none());
    }

    #[test]
    fn introductions_are_made_with_measure() {
        let i = Introductions::new();
        let asks = |n: u8| (0..100).filter(|_| i.may_be_asked([192, 0, 2, n].into())).count();
        assert_eq!(asks(1), MADE_FOR_ONE as usize);
        let of_many: usize = (2..100).map(asks).sum();
        assert_eq!(of_many, (MADE - MADE_FOR_ONE) as usize);

        let i = Introductions::new();
        let target = [198, 51, 100, 7].into();
        let told = (0..100).filter(|_| i.may_introduce_to(target)).count();
        assert_eq!(told, MADE_TO_ONE as usize);

        assert!(i.may_ask([192, 0, 2, 1].into(), addr("198.51.100.7:6881")));
        assert!(!i.may_ask([192, 0, 2, 2].into(), addr("198.51.100.7:6881")));
        assert!(i.expects(addr("198.51.100.7:6881")) && !i.expects(addr("198.51.100.7:6882")));
    }

    #[test]
    fn some_addresses_are_of_no_peer() {
        for good in ["203.0.113.7:6881", "[2001:db8::7]:1024"] {
            assert!(can_be_called(addr(good)), "{good}");
        }
        for bad in [
            "203.0.113.7:0",
            "203.0.113.7:53",
            "203.0.113.7:1023",
            "0.0.0.0:6881",
            "255.255.255.255:6881",
            "224.0.0.251:5353",
            "[::]:6881",
            "[ff02::fb]:5353",
            "[::ffff:224.0.0.1]:6881",
        ] {
            assert!(!can_be_called(addr(bad)), "{bad}");
        }
    }

    #[tokio::test]
    async fn uninvited_callers_have_a_few_places() {
        let i = Introductions::new();
        let mut places = Vec::new();
        for _ in 0..UNEXPECTED {
            places.push(i.room().await.unwrap());
        }
        let short = Duration::from_millis(20);
        assert!(tokio::time::timeout(short, i.room()).await.is_err());
        // One is on its way: whoever comes is looked at.
        let call = i.call([192, 0, 2, 1].into(), addr("198.51.100.7:6881")).unwrap();
        assert!(i.room().await.is_none());
        drop(call);
        assert!(tokio::time::timeout(short, i.room()).await.is_err());
        places.pop();
        assert!(i.room().await.is_some());
    }
}

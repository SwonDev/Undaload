//! Undaload: what the torrents of a session know together about one tracker.
//!
//! Every torrent used to find out by itself that a tracker was down, and to try again on its own:
//! a thousand torrents with three dead trackers were three thousand retries, each with its timer
//! and its request. Here one of them asks for all, the others sleep without a timer, and when the
//! tracker answers they all announce, spread out a little.

use std::{collections::HashMap, pin::pin, sync::Arc, time::Duration};

use parking_lot::Mutex;
use tokio::{sync::Notify, time::Instant};
use url::Url;

use crate::tracker_comms::{Armed, retry_delay};

/// Announces without an answer, one after another and whoever sent them, until it counts as down.
const TOLERATES: u32 = 3;
/// How many ask at once a tracker that has not answered anybody yet.
const AT_ONCE: usize = 8;
/// A torrent that has just arrived asks a dead tracker itself if nobody did in this long.
const FRESH: Duration = Duration::from_secs(15);
/// When a tracker comes back, its torrents announce this far apart, and all within `SPREAD`.
const APART: Duration = Duration::from_millis(20);
const SPREAD: Duration = Duration::from_secs(30);
/// Torrents name their trackers: the ones nobody uses are forgotten past this many.
const KNOWN: usize = 512;

/// The tracker answered, and it was a no: it is not down, and the others may ask.
#[derive(Debug)]
pub(crate) struct Refusal(String);

impl Refusal {
    pub(crate) fn error(what: &anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(Self(format!("{what:#}")))
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

/// The trackers of a session, by scheme, host and port.
#[derive(Default)]
pub(crate) struct SharedTrackers(Mutex<HashMap<String, Arc<SharedTracker>>>);

impl SharedTrackers {
    pub(crate) fn of(&self, url: &Url) -> Arc<SharedTracker> {
        let key = format!(
            "{}://{}:{}",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            url.port_or_known_default().unwrap_or_default()
        );
        let mut known = self.0.lock();
        if known.len() >= KNOWN {
            known.retain(|_, t| Arc::strong_count(t) > 1);
        }
        known.entry(key).or_default().clone()
    }
}

#[derive(Default)]
pub(crate) struct SharedTracker {
    state: Mutex<State>,
    changed: Notify,
}

#[derive(Default)]
struct State {
    /// It answered the last time.
    answered: bool,
    /// Announces in a row without an answer.
    silent: u32,
    /// On their way, of those that took a place.
    asking: usize,
    /// Torrents waiting for it to come back.
    held: usize,
    last_try: Option<Instant>,
    down: Option<Down>,
    /// Within how long they announce now that it is back.
    spread: Duration,
}

struct Down {
    retry_at: Instant,
    failures: u32,
    /// Somebody is waiting for `retry_at`, or asking.
    taken: bool,
    error: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Took one of the places.
    Asking,
    /// Asks for everybody.
    ForAll,
    /// Asks because it was told to, or it is new.
    ByItself,
    Over,
}

enum Step {
    Go,
    ByItself,
    ForAll(Instant, Arc<str>),
    Hold(Arc<str>),
    Queue,
    Spread(Duration),
}

/// The right to announce now. Dropped without [`Turn::end`] (the torrent stopped), somebody else
/// gets it.
pub(crate) struct Turn {
    tracker: Arc<SharedTracker>,
    kind: Kind,
}

/// Counts a torrent that waits for the tracker to come back.
struct Held<'a>(&'a SharedTracker);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.state.lock().held -= 1;
    }
}

/// Ends when "reannounce now" is asked for.
async fn asked_for(armed: &mut Armed<'_>) {
    match armed {
        Some(now) => now.as_mut().await,
        None => std::future::pending().await,
    }
}

impl SharedTracker {
    /// Waits until this torrent may announce. `by_hand`: the person asked, it goes at once. `new`:
    /// the torrent has not asked this tracker yet. `tell` hears why, once, if the tracker is down.
    pub(crate) async fn turn(
        self: &Arc<Self>,
        by_hand: bool,
        new: bool,
        armed: &mut Armed<'_>,
        mut tell: impl FnMut(&str),
    ) -> Turn {
        let turn = |kind| Turn {
            tracker: self.clone(),
            kind,
        };
        if by_hand {
            return turn(Kind::ByItself);
        }
        let mut told = false;
        let mut was_held = false;
        loop {
            // Listening before looking: a change in between is not lost.
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            match self.step(new && !told, was_held) {
                Step::Go => return turn(Kind::Asking),
                Step::ByItself => return turn(Kind::ByItself),
                Step::ForAll(at, error) => {
                    if !std::mem::replace(&mut told, true) {
                        tell(&error);
                    }
                    let mine = turn(Kind::ForAll);
                    let mut until = pin!(tokio::time::sleep_until(at));
                    loop {
                        tokio::select! {
                            _ = until.as_mut() => return mine,
                            _ = asked_for(armed) => return turn(Kind::ByItself),
                            _ = changed.as_mut() => {}
                        }
                        changed.set(self.changed.notified());
                        changed.as_mut().enable();
                        // It answered somebody who asked by themselves.
                        if self.state.lock().down.is_none() {
                            break;
                        }
                    }
                }
                Step::Hold(error) => {
                    was_held = true;
                    if !std::mem::replace(&mut told, true) {
                        tell(&error);
                    }
                    let _held = Held(self);
                    tokio::select! {
                        _ = changed => {}
                        _ = asked_for(armed) => return turn(Kind::ByItself),
                    }
                }
                Step::Queue => tokio::select! {
                    _ = changed => {}
                    _ = asked_for(armed) => return turn(Kind::ByItself),
                },
                Step::Spread(within) => {
                    was_held = false;
                    let wait = within.mul_f32(rand::random_range(0.0..1.0));
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = asked_for(armed) => return turn(Kind::ByItself),
                    }
                }
            }
        }
    }

    /// What a torrent does now. It takes its place in the same go.
    fn step(&self, new: bool, was_held: bool) -> Step {
        let now = Instant::now();
        let mut guard = self.state.lock();
        let state = &mut *guard;
        let recent = state.last_try.is_some_and(|t| now < t + FRESH);
        if let Some(down) = &mut state.down {
            if new && !recent {
                state.last_try = Some(now);
                return Step::ByItself;
            }
            let error = down.error.clone();
            if !down.taken {
                down.taken = true;
                return Step::ForAll(down.retry_at, error);
            }
            state.held += 1;
            return Step::Hold(error);
        }
        if was_held {
            return Step::Spread(state.spread);
        }
        if !state.answered && state.asking >= AT_ONCE {
            return Step::Queue;
        }
        state.asking += 1;
        state.last_try = Some(now);
        Step::Go
    }
}

impl Turn {
    /// How the announce went: `silent` says why the tracker did not answer. A refusal is an
    /// answer. Returns whether the tracker is down now.
    pub(crate) fn end(mut self, silent: Option<&str>) -> bool {
        let kind = std::mem::replace(&mut self.kind, Kind::Over);
        let tracker = &self.tracker;
        let mut guard = tracker.state.lock();
        let state = &mut *guard;
        if kind == Kind::Asking {
            state.asking -= 1;
        }
        state.last_try = Some(Instant::now());
        let Some(error) = silent else {
            state.silent = 0;
            let first = !std::mem::replace(&mut state.answered, true);
            let back = state.down.take().is_some();
            if back {
                let held = u32::try_from(state.held).unwrap_or(u32::MAX);
                state.spread = APART.saturating_mul(held).min(SPREAD);
            }
            drop(guard);
            if first || back {
                tracker.changed.notify_waiters();
            }
            return false;
        };
        state.silent = state.silent.saturating_add(1);
        if let Some(down) = &mut state.down {
            if kind == Kind::ForAll {
                down.failures = down.failures.saturating_add(1);
                down.retry_at = Instant::now() + retry_delay(down.failures);
                down.taken = false;
                down.error = error.into();
            }
            return true;
        }
        let is_down = state.silent >= TOLERATES;
        if is_down {
            state.answered = false;
            state.down = Some(Down {
                retry_at: Instant::now() + retry_delay(TOLERATES),
                failures: TOLERATES,
                taken: false,
                error: error.into(),
            });
        }
        drop(guard);
        if is_down {
            // The ones waiting for a place wait for something else now.
            tracker.changed.notify_waiters();
        } else {
            tracker.changed.notify_one();
        }
        is_down
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        match self.kind {
            Kind::Asking => self.tracker.state.lock().asking -= 1,
            Kind::ForAll => {
                if let Some(down) = &mut self.tracker.state.lock().down {
                    down.taken = false;
                }
            }
            Kind::ByItself | Kind::Over => return,
        }
        self.tracker.changed.notify_one();
    }
}

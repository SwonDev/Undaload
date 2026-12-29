use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use std::{borrow::Cow, fmt::Display};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, trace};

/// Undaload: `librqbit_core::spawn_utils::spawn` without its trace line every five seconds, for which
/// each task, that of every peer included, woke the computer up.
#[track_caller]
pub(crate) fn spawn<E: Display + Send + 'static>(
    span: tracing::Span,
    name: impl Into<Cow<'static, str>>,
    fut: impl Future<Output = Result<(), E>> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    let name = name.into();
    let fut = async move {
        match fut.await {
            Ok(()) => trace!("finished"),
            Err(e) => error!("{name} finished with error: {e:#}"),
        }
    };
    tokio::spawn(fut.instrument(span))
}

#[track_caller]
pub(crate) fn spawn_with_cancel<E: Display + Send + 'static>(
    span: tracing::Span,
    name: impl Into<Cow<'static, str>>,
    cancellation_token: CancellationToken,
    fut: impl Future<Output = Result<(), E>> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    spawn(span, name, async move {
        tokio::select! {
            _ = cancellation_token.cancelled() => {
                debug!("task cancelled");
                Ok(())
            },
            r = fut => r
        }
    })
}

/// A tool to limit the number of blocking threads used concurrently to prevent
/// runtime starvation.
///
/// Also shortcuts for single-threaded tokio runtime to simply call the function, unlike
/// "tokio::task::block_in_place" which would panic.
#[derive(Clone, Debug)]
pub struct BlockingSpawner {
    allow_block_in_place: bool,
    concurrent_block_in_place_semaphore: Arc<Semaphore>,
    io: Arc<IoCounters>,
    pace: Arc<DiskPace>,
}

/// Undaload: whether the disk answers at once. Leaving the thread to the others for each block costs
/// far more than reading 16 KiB that are already in memory: sharing at full speed, four fifths of the
/// work was that. So a block is read or written in place, until one takes long; then the disk is given
/// threads of its own for a while.
#[derive(Debug)]
struct DiskPace {
    since: Instant,
    /// Until when jobs go to threads of their own, in milliseconds after `since`.
    slow_until: AtomicU64,
}

/// A job that takes this long kept a thread from the others.
const STALL: Duration = Duration::from_millis(4);
/// How long the disk is taken for slow after a stall.
const SLOW_FOR: Duration = Duration::from_millis(500);

impl Default for DiskPace {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            slow_until: AtomicU64::new(0),
        }
    }
}

impl DiskPace {
    fn millis(&self, at: Instant) -> u64 {
        u64::try_from(at.duration_since(self.since).as_millis()).unwrap_or(u64::MAX)
    }

    fn is_slow(&self) -> bool {
        self.millis(Instant::now()) < self.slow_until.load(Ordering::Relaxed)
    }

    fn took(&self, started: Instant) {
        let now = Instant::now();
        if now.duration_since(started) >= STALL {
            self.slow_until
                .store(self.millis(now + SLOW_FOR), Ordering::Relaxed);
        }
    }
}

/// The disk jobs behind the semaphore, for the statistics.
#[derive(Debug, Default)]
struct IoCounters {
    /// Jobs waiting for a place or running now.
    queued: AtomicU64,
    /// Bytes of the jobs that said their size (chunk reads and writes) waiting or running.
    queued_bytes: AtomicU64,
    /// Jobs that got a place, and how long they waited for it in all.
    started: AtomicU64,
    wait_us: AtomicU64,
}

/// Disk jobs now and their average wait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoStats {
    pub queued_jobs: u64,
    pub queued_bytes: u64,
    pub started_jobs: u64,
    /// Waited for a place, in all, microseconds.
    pub wait_us_total: u64,
}

struct Queued<'a> {
    io: &'a IoCounters,
    bytes: u64,
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.io.queued.fetch_sub(1, Ordering::Relaxed);
        self.io.queued_bytes.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl IoCounters {
    fn enter(&self, bytes: u64) -> Queued<'_> {
        self.queued.fetch_add(1, Ordering::Relaxed);
        self.queued_bytes.fetch_add(bytes, Ordering::Relaxed);
        Queued { io: self, bytes }
    }

    fn started(&self, since: Instant) {
        self.started.fetch_add(1, Ordering::Relaxed);
        let us = u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.wait_us.fetch_add(us, Ordering::Relaxed);
    }
}

impl BlockingSpawner {
    pub fn new(max_blocking_threads: usize) -> Self {
        let handle = tokio::runtime::Handle::current();
        let allow_block_in_place = match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::CurrentThread => false,
            tokio::runtime::RuntimeFlavor::MultiThread => true,
            _ => true,
        };
        Self {
            allow_block_in_place,
            concurrent_block_in_place_semaphore: Arc::new(Semaphore::new(
                max_blocking_threads.max(1),
            )),
            io: Default::default(),
            pace: Default::default(),
        }
    }

    /// Only call this if you can't call the async function block_in_place_with_semaphore
    /// E.g. if you you have non-send objects on the stack.
    pub fn block_in_place<F: FnOnce() -> R, R>(&self, f: F) -> R {
        if self.allow_block_in_place {
            return tokio::task::block_in_place(f);
        }

        f()
    }

    /// like "block_in_place" but limit concurrency.
    pub async fn block_in_place_with_semaphore<F: FnOnce() -> R, R>(&self, f: F) -> R {
        self.block_in_place_with_semaphore_sized(0, f).await
    }

    /// Like `block_in_place_with_semaphore`, for a job that moves `bytes` (counted in the
    /// statistics' queued size).
    pub async fn block_in_place_with_semaphore_sized<F: FnOnce() -> R, R>(
        &self,
        bytes: u64,
        f: F,
    ) -> R {
        let _queued = self.io.enter(bytes);
        let since = Instant::now();
        if self.allow_block_in_place {
            let _permit = self
                .concurrent_block_in_place_semaphore
                .acquire()
                .await
                .unwrap();
            self.io.started(since);
            let started = Instant::now();
            let done = if bytes > 0 && !self.pace.is_slow() {
                f()
            } else {
                tokio::task::block_in_place(f)
            };
            if bytes > 0 {
                self.pace.took(started);
            }
            return done;
        }

        self.io.started(since);
        f()
    }

    pub fn semaphore(&self) -> Arc<Semaphore> {
        self.concurrent_block_in_place_semaphore.clone()
    }

    pub fn io_stats(&self) -> IoStats {
        IoStats {
            queued_jobs: self.io.queued.load(Ordering::Relaxed),
            queued_bytes: self.io.queued_bytes.load(Ordering::Relaxed),
            started_jobs: self.io.started.load(Ordering::Relaxed),
            wait_us_total: self.io.wait_us.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn io_jobs_are_counted_while_they_run() {
        let s = BlockingSpawner::new(1);
        let inner = s.clone();
        let seen = s
            .block_in_place_with_semaphore_sized(100, || inner.io_stats())
            .await;
        assert_eq!(seen.queued_jobs, 1);
        assert_eq!(seen.queued_bytes, 100);
        let after = s.io_stats();
        assert_eq!(after.queued_jobs, 0);
        assert_eq!(after.queued_bytes, 0);
        assert_eq!(after.started_jobs, 1);
    }
}

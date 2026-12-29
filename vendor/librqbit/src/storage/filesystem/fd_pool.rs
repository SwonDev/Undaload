//! Undaload: how many files of all torrents are open at once.
//!
//! macOS lets an app open 256 files, sockets and everything else included, and a torrent may have
//! thousands. The files used last stay open; the others are opened again when somebody needs
//! them. A handle in use is never closed under its user: he has it by `Arc`.

use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, LazyLock, Weak},
};

use parking_lot::Mutex;

use super::opened_file::OpenedFileInner;

/// Of what the process may open, this part is for the files of torrents: the peers, the
/// databases and the interface need theirs.
const SHARE: u64 = 4;
const AT_LEAST: usize = 16;
/// More would only make closing the app slower.
const AT_MOST: usize = 4096;

pub(super) static POOL: LazyLock<FdPool> = LazyLock::new(|| FdPool {
    open: Mutex::new(VecDeque::new()),
});

pub(super) struct FdPool {
    /// In the order they were opened; one used since it was last looked at gets another turn.
    open: Mutex<VecDeque<Weak<OpenedFileInner>>>,
}

fn capacity() -> usize {
    #[cfg(unix)]
    let allowed = rlimit::Resource::NOFILE.get_soft().unwrap_or(256);
    #[cfg(not(unix))]
    let allowed = 8192u64;
    usize::try_from(allowed / SHARE)
        .unwrap_or(AT_MOST)
        .clamp(AT_LEAST, AT_MOST)
}

impl FdPool {
    /// `file` has just been opened: closes those not used for longest, if there are too many.
    pub(super) fn opened(&self, file: &Arc<OpenedFileInner>) {
        let mut open = self.open.lock();
        open.push_back(Arc::downgrade(file));
        let capacity = capacity();
        // Each is looked at twice at most: the first time it may only lose its turn.
        let mut looks = open.len() * 2;
        while open.len() > capacity && looks > 0 {
            looks -= 1;
            let Some(oldest) = open.pop_front() else { break };
            if let Some(file) = oldest.upgrade()
                && !file.close_if_idle()
            {
                open.push_back(oldest);
            }
        }
    }

    fn close_idle(&self, of: &dyn Fn(&Path) -> bool, now: bool) {
        self.open
            .lock()
            .retain(|file| file.upgrade().is_some_and(|file| !file.close_if(of, now)));
    }
}

/// Undaload: closes the files `of` picks by their path, so that their disk can be ejected: macOS
/// refuses while a file of it is open. They are opened again when somebody needs them. Without
/// `now`, those used since the last call stay open.
pub fn close_idle_files(of: impl Fn(&Path) -> bool, now: bool) {
    POOL.close_idle(&of, now);
}

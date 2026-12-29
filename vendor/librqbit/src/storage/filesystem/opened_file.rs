use std::{
    fs::{File, OpenOptions},
    io::IoSlice,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Context;
use parking_lot::RwLock;

use super::fd_pool::POOL;
use crate::Error;

pub trait OurFileExt {
    fn pwrite_all_vectored(&self, offset: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize>;
    fn pread_exact(&self, offset: u64, buf: &mut [u8]) -> anyhow::Result<()>;
    fn pwrite_all(&self, offset: u64, buf: &[u8]) -> anyhow::Result<()>;
}

impl OurFileExt for File {
    #[cfg(unix)]
    fn pwrite_all_vectored(&self, offset: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize> {
        // off_t is 32 bits on 32-bit Android (and on 32-bit Linux built without
        // _FILE_OFFSET_BITS=64), so pwritev cannot address anything past 2 GiB there.
        // pwrite_all goes through pwrite64 and takes the u64 as is, so past that point
        // write the two buffers one after the other instead.
        match nix::libc::off_t::try_from(offset) {
            Ok(offset) => {
                nix::sys::uio::pwritev(self, &bufs, offset).context("error calling pwritev")
            }
            Err(_) => pwrite_all_unvectored(self, offset, bufs),
        }
    }

    #[cfg(not(unix))]
    fn pwrite_all_vectored(&self, offset: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize> {
        match (bufs[0].len(), bufs[1].len()) {
            (len, 0) if len > 0 => {
                self.pwrite_all(offset, &bufs[0])?;
                Ok(len)
            }
            (0, len) if len > 0 => {
                self.pwrite_all(offset, &bufs[1])?;
                Ok(len)
            }
            (0, 0) => Ok(0),
            (l0, l1) => {
                // concatenate the buffers in memory so that we issue one write call instead of 2
                // assumes the message is <= CHUNK_SIZE
                use librqbit_core::constants::CHUNK_SIZE;
                let mut buf = [0u8; CHUNK_SIZE as usize];

                buf.get_mut(..l0)
                    .context("buf too small")?
                    .copy_from_slice(&bufs[0]);
                buf.get_mut(l0..l0 + l1)
                    .context("buf too small")?
                    .copy_from_slice(&bufs[1]);
                self.pwrite_all(offset, &buf[..l0 + l1])?;
                Ok(l0 + l1)
            }
        }
    }

    #[cfg(unix)]
    fn pread_exact(&self, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        use std::os::unix::fs::FileExt;

        Ok(self.read_exact_at(buf, offset)?)
    }

    #[cfg(windows)]
    fn pread_exact(&self, mut offset: u64, mut buf: &mut [u8]) -> anyhow::Result<()> {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            let n = self.seek_read(buf, offset)?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof").into());
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }

    #[cfg(not(any(windows, unix)))]
    fn pread_exact(&self, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        anyhow::bail!("pread_exact not implemented for your platform")
    }

    #[cfg(unix)]
    fn pwrite_all(&self, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        use std::os::unix::fs::FileExt;
        Ok(self.write_all_at(buf, offset)?)
    }

    #[cfg(windows)]
    fn pwrite_all(&self, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        use std::os::windows::fs::FileExt;

        let mut remaining = buf.len();
        let mut buf = buf;
        let mut offset = offset;
        while remaining > 0 {
            let written = self.seek_write(&buf[..remaining], offset)?;
            remaining -= written;
            offset += written as u64;
            buf = &buf[written..];
        }
        Ok(())
    }

    #[cfg(not(any(windows, unix)))]
    fn pwrite_all(&self, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        anyhow::bail!("pwrite_all not implemented for your platform")
    }
}

/// What pwrite_all_vectored() falls back to when the offset does not fit the platform's
/// pwritev: the same bytes, in two plain positional writes.
#[cfg(unix)]
fn pwrite_all_unvectored(
    file: &File,
    mut offset: u64,
    bufs: [IoSlice<'_>; 2],
) -> anyhow::Result<usize> {
    for buf in &bufs {
        file.pwrite_all(offset, buf)?;
        offset += buf.len() as u64;
    }
    Ok(bufs[0].len() + bufs[1].len())
}

#[derive(Default, Debug)]
struct OpenedFileLocked {
    path: PathBuf,
    fd: Option<Arc<File>>,
    /// Undaload: it is a file of ours, open or not. Not so the padding, and what `take_clone` left.
    exists: bool,
    /// Undaload: it belongs to the user: it is opened for reading and nothing else.
    read_only: bool,
    #[cfg(windows)]
    tried_marking_sparse: bool,
}

#[derive(Default, Debug)]
pub(super) struct OpenedFileInner {
    file: RwLock<OpenedFileLocked>,
    /// Since the pool last looked at it.
    used: AtomicBool,
}

impl OpenedFileInner {
    /// Closes it unless it was used lately or is being opened now. Returns whether it is closed.
    pub(super) fn close_if_idle(&self) -> bool {
        if self.used.swap(false, Ordering::Relaxed) {
            return false;
        }
        let Some(mut g) = self.file.try_write() else {
            return false;
        };
        g.fd = None;
        true
    }

    /// Closes it if it is one of those `of` picks and nobody used it since the last call, or
    /// anyway if it has to be `now`. Returns whether it is closed.
    pub(super) fn close_if(&self, of: &dyn Fn(&Path) -> bool, now: bool) -> bool {
        let Some(mut g) = self.file.try_write() else {
            return false;
        };
        if !of(&g.path) || (self.used.swap(false, Ordering::Relaxed) && !now) {
            return false;
        }
        g.fd = None;
        true
    }
}

/// Undaload: a file of a torrent. It is open only while the pool (`fd_pool`) has room for it.
#[derive(Debug)]
pub(crate) struct OpenedFile {
    inner: Arc<OpenedFileInner>,
}

impl OpenedFile {
    fn from_locked(locked: OpenedFileLocked) -> Self {
        let open = locked.fd.is_some();
        let inner = Arc::new(OpenedFileInner {
            file: RwLock::new(locked),
            used: AtomicBool::new(false),
        });
        if open {
            POOL.opened(&inner);
        }
        Self { inner }
    }

    pub fn new(path: PathBuf, f: File) -> Self {
        Self::from_locked(OpenedFileLocked {
            path,
            fd: Some(Arc::new(f)),
            exists: true,
            read_only: false,
            #[cfg(windows)]
            tried_marking_sparse: false,
        })
    }

    /// Undaload: a file that is only read. It is opened when somebody needs it.
    pub fn read_only(path: PathBuf) -> Self {
        Self::from_locked(OpenedFileLocked {
            path,
            exists: true,
            read_only: true,
            ..OpenedFileLocked::default()
        })
    }

    /// Undaload: the file it holds is another one from now on.
    pub fn replace(&self, path: PathBuf, f: File) {
        *self.inner.file.write() = OpenedFileLocked {
            path,
            fd: Some(Arc::new(f)),
            exists: true,
            read_only: false,
            #[cfg(windows)]
            tried_marking_sparse: false,
        };
        POOL.opened(&self.inner);
    }

    pub fn new_dummy() -> Self {
        Self::from_locked(OpenedFileLocked::default())
    }

    pub fn take_clone(&self) -> anyhow::Result<Self> {
        Ok(Self::from_locked(std::mem::take(
            &mut *self.inner.file.write(),
        )))
    }

    /// The file, opened again if it was closed. It is never created: if somebody deleted it, that
    /// is an error, and not an empty file.
    pub fn file(&self) -> crate::Result<Arc<File>> {
        self.inner.used.store(true, Ordering::Relaxed);
        {
            let g = self.inner.file.read();
            if let Some(f) = g.fd.as_ref() {
                return Ok(f.clone());
            }
            if !g.exists {
                return Err(Error::FsFileIsNone);
            }
        }
        let file = {
            let mut g = self.inner.file.write();
            // Somebody else may have opened it, or taken it, in the meantime.
            if let Some(f) = g.fd.as_ref() {
                return Ok(f.clone());
            }
            if !g.exists {
                return Err(Error::FsFileIsNone);
            }
            let f = OpenOptions::new()
                .read(true)
                .write(!g.read_only)
                .open(&g.path)
                .with_context(|| format!("error opening {:?}", g.path))
                .map_err(Error::Anyhow)?;
            let f = Arc::new(f);
            g.fd = Some(f.clone());
            f
        };
        // Without its lock: the pool takes those of others.
        POOL.opened(&self.inner);
        Ok(file)
    }

    #[cfg(windows)]
    pub fn try_mark_sparse(&self) -> crate::Result<Arc<File>> {
        let f = self.file()?;
        let mut g = self.inner.file.write();
        if !g.tried_marking_sparse {
            g.tried_marking_sparse = true;
            let marked = super::sparse::mark_file_sparse(&f);
            tracing::debug!(path=?g.path, marked, "marking sparse");
        }
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{IoSlice, Read};

    use librqbit_core::constants::CHUNK_SIZE;
    use peer_binary_protocol::DoubleBufHelper;
    use tempfile::TempDir;

    use crate::storage::filesystem::opened_file::OurFileExt;

    // Writes every split of a random buffer at `offset` with `write`, and checks the file
    // holds exactly those bytes there.
    fn check_pwrite_all_vectored(
        name: &str,
        offset: u64,
        write: impl Fn(&std::fs::File, u64, [IoSlice<'_>; 2]) -> anyhow::Result<usize>,
    ) {
        use std::io::Seek;

        let td = TempDir::with_prefix(name).unwrap();
        let mut tmp_buf = [0u8; CHUNK_SIZE as usize];
        for bufsize in [10000usize, CHUNK_SIZE as usize] {
            let mut buf = vec![0u8; bufsize];
            rand::fill(&mut buf[..]);
            for split_point in [0, bufsize / 2, bufsize] {
                let path = td.path().join(format!("file_{bufsize}_{split_point}"));
                let file = std::fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&path)
                    .unwrap();
                let (first, second) = buf.split_at(split_point);
                let bufs = DoubleBufHelper::new(first, second).as_ioslices(bufsize);
                assert_eq!(write(&file, offset, bufs).unwrap(), bufsize, "{path:?}");

                let mut file = std::fs::File::open(&path).unwrap();
                assert_eq!(
                    file.metadata().unwrap().len(),
                    offset + bufsize as u64,
                    "{path:?}"
                );
                file.seek(std::io::SeekFrom::Start(offset)).unwrap();
                file.read_exact(&mut tmp_buf[..bufsize]).unwrap();
                assert_eq!(&tmp_buf[..bufsize], buf);
            }
        }
    }

    #[test]
    fn test_pwrite_all_vectored() {
        check_pwrite_all_vectored("test_pwrite_all_vectored", 0, |f, offset, bufs| {
            f.pwrite_all_vectored(offset, bufs)
        });
    }

    // 2 GiB is where a 32-bit off_t runs out. On a 64-bit host this still goes through
    // pwritev, so it cannot reproduce the 32-bit failure; on a 32-bit target the same
    // test takes the fallback.
    //
    // Unix only, and not because the code under test is: writing at this offset leaves a
    // 2 GiB hole, which is free where files are sparse by default and is not on NTFS,
    // where Windows zero-fills it -- six files of it, more than a CI runner has room or
    // time for. Windows takes the seek_write path below, whose offset is a u64 with no
    // such boundary, so there is nothing there for this test to find.
    #[cfg(unix)]
    #[test]
    fn test_pwrite_all_vectored_past_2gib() {
        check_pwrite_all_vectored(
            "test_pwrite_all_vectored_past_2gib",
            1u64 << 31,
            |f, offset, bufs| f.pwrite_all_vectored(offset, bufs),
        );
    }

    // The fallback itself, at an offset a 32-bit off_t cannot hold: the path a 32-bit
    // Android device takes for every write past 2 GiB into a file.
    #[cfg(unix)]
    #[test]
    fn test_pwrite_all_unvectored_past_2gib() {
        check_pwrite_all_vectored(
            "test_pwrite_all_unvectored_past_2gib",
            (1u64 << 31) + 12345,
            super::pwrite_all_unvectored,
        );
    }
}

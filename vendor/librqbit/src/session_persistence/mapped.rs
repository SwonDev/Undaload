//! Undaload: the .torrent of each torrent stays in memory while it is in the list, and nearly all of it is the
//! hashes of its pieces, which nobody asks for once it is complete. Read where it is on the disk, it is not a copy
//! of ours: macOS brings in the part that is asked for and lets go of it when it needs the room.

use std::path::Path;

use bytes::Bytes;

/// Below this it takes less room as a copy: a mapping is whole pages.
#[cfg(target_os = "macos")]
const WORTH_IT: u64 = 8 << 10;

/// The contents of a file that is only ever replaced by another one, never written over.
#[cfg(target_os = "macos")]
pub(super) fn read(path: &Path) -> std::io::Result<Bytes> {
    let file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len < WORTH_IT {
        return Ok(std::fs::read(path)?.into_boxed_slice().into());
    }
    let len = usize::try_from(len).map_err(std::io::Error::other)?;
    Ok(Bytes::from_owner(mapping::Mapping::new(&file, len)?))
}

#[cfg(not(target_os = "macos"))]
pub(super) fn read(path: &Path) -> std::io::Result<Bytes> {
    Ok(std::fs::read(path)?.into_boxed_slice().into())
}

#[cfg(target_os = "macos")]
mod mapping {
    use std::{ffi::c_void, fs::File, os::fd::AsRawFd, ptr::NonNull};

    use nix::libc;

    /// `<sys/mman.h>`: what cannot be read, past the end of the file or on a disk that is gone, is zeroes instead of a
    /// signal that ends the app. Zeroes match no hash.
    const MAP_RESILIENT_MEDIA: libc::c_int = 0x4000;

    pub(super) struct Mapping {
        at: NonNull<u8>,
        len: usize,
    }

    // SAFETY: the memory is only read, and it is unmapped once, by the last owner.
    unsafe impl Send for Mapping {}
    // SAFETY: as above.
    unsafe impl Sync for Mapping {}

    impl Mapping {
        /// `len` is not 0.
        pub(super) fn new(file: &File, len: usize) -> std::io::Result<Self> {
            // SAFETY: a new mapping, wherever the system puts it, of a descriptor that is open.
            let at = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE | MAP_RESILIENT_MEDIA,
                    file.as_raw_fd(),
                    0,
                )
            };
            if at == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            let at = NonNull::new(at.cast()).ok_or_else(|| std::io::Error::other("mapped at 0"))?;
            Ok(Self { at, len })
        }
    }

    impl AsRef<[u8]> for Mapping {
        fn as_ref(&self) -> &[u8] {
            // SAFETY: `len` bytes mapped for reading until this is dropped. Nobody writes to that file: a new
            // .torrent is another file that takes its name (`write_atomically`).
            unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            // SAFETY: what `new` mapped, and nobody has it any more.
            unsafe { libc::munmap(self.at.as_ptr().cast::<c_void>(), self.len) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read;

    fn contents(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn it_is_what_the_file_has_and_outlives_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.torrent");
        for len in [0, 1, 8 << 10, (8 << 10) + 1, 70_000] {
            std::fs::write(&path, contents(len)).unwrap();
            let bytes = read(&path).unwrap();
            // Another one takes its name, and then it is deleted, while a part of it is still in use.
            let part = bytes.slice(len / 2..);
            drop(bytes);
            let other = dir.path().join("b");
            std::fs::write(&other, vec![0; len]).unwrap();
            std::fs::rename(&other, &path).unwrap();
            std::fs::remove_file(&path).unwrap();
            assert_eq!(part, contents(len)[len / 2..]);
        }
        assert!(read(&path).is_err());
    }

    /// Without it the app would end there and then.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_file_cut_short_does_not_end_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.torrent");
        std::fs::write(&path, contents(1 << 20)).unwrap();
        let bytes = read(&path).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_len(100).unwrap();
        assert_eq!(bytes.len(), 1 << 20);
        // Zeroes, or what it had if the system still had it.
        let last = *std::hint::black_box(&bytes).last().unwrap();
        assert!(last == 0 || last == contents(1 << 20)[(1 << 20) - 1]);
    }
}

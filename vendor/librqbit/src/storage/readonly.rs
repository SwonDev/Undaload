//! Read-only storage for seed-only clients.
//!
//! The stock filesystem storage creates directories, creates missing files, grows or
//! shrinks files to the length from the torrent and writes downloaded pieces over the
//! data. For a user who seeds their own release that is dangerous: a wrong folder or a
//! damaged file would be "repaired" with data from strangers, or files would be created
//! and truncated in the original folder. This storage only ever opens files for reading.

use std::{
    any::TypeId,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, bail};

use crate::{
    storage::{
        BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage,
        filesystem::{FilesystemStorageFactory, OpenedFile, OurFileExt},
    },
    torrent_state::{ManagedTorrentShared, TorrentMetadata},
};

#[derive(Default, Clone, Copy)]
pub struct ReadOnlyStorageFactory {}

impl StorageFactory for ReadOnlyStorageFactory {
    type Storage = ReadOnlyStorage;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        _metadata: &TorrentMetadata,
    ) -> anyhow::Result<ReadOnlyStorage> {
        Ok(ReadOnlyStorage {
            output_folder: shared.options.output_folder.clone(),
            files: Vec::new(),
        })
    }

    // Session persistence only accepts the filesystem storage. This one stores the same
    // data in the same place, so it identifies as one to keep persistence (and so
    // fast resume) working.
    fn is_type_id(&self, type_id: TypeId) -> bool {
        type_id == TypeId::of::<Self>() || type_id == TypeId::of::<FilesystemStorageFactory>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.boxed()
    }
}

pub struct ReadOnlyStorage {
    output_folder: PathBuf,
    /// Undaload: open only while the pool has room for them, like the ones that are written. A
    /// missing or unreadable file is not an error until somebody reads it: the pieces that need
    /// it just fail the check, and the torrent reports that files do not match.
    files: Vec<Arc<OpenedFile>>,
}

impl ReadOnlyStorage {
    /// BoltTorrent (issue #14): the files of a torrent where the caller says each one is, by
    /// file index (None: it is not there, or a padding file). One that cannot be opened reads as
    /// missing.
    pub fn at(paths: Vec<Option<PathBuf>>) -> Self {
        Self {
            output_folder: PathBuf::new(),
            files: paths.into_iter().map(entry).collect(),
        }
    }
}

fn entry(path: Option<PathBuf>) -> Arc<OpenedFile> {
    Arc::new(path.map_or_else(OpenedFile::new_dummy, OpenedFile::read_only))
}

impl TorrentStorage for ReadOnlyStorage {
    fn init(
        &mut self,
        _shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> anyhow::Result<()> {
        self.files = metadata
            .file_infos
            .iter()
            .map(|fi| {
                entry((!fi.attrs.padding).then(|| self.output_folder.join(&fi.relative_filename)))
            })
            .collect();
        Ok(())
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        self.files
            .get(file_id)
            .context("no such file")?
            .file()?
            .pread_exact(offset, buf)
    }

    fn pwrite_all(&self, _file_id: usize, _offset: u64, _buf: &[u8]) -> anyhow::Result<()> {
        bail!("read-only storage: writing is not allowed")
    }

    fn remove_file(&self, _file_id: usize, _filename: &Path) -> anyhow::Result<()> {
        bail!("read-only storage: files are never removed")
    }

    fn remove_directory_if_empty(&self, _path: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, _file_id: usize, _length: u64) -> anyhow::Result<()> {
        // Never grow or truncate the user's files.
        Ok(())
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            output_folder: self.output_folder.clone(),
            files: self.files.clone(),
        }))
    }
}

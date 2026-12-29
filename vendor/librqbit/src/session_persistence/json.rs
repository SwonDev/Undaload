use std::{
    any::TypeId,
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

use crate::{
    api::TorrentIdOrHash,
    bitv::{BitV, DiskBackedBitV, PendingFlushes},
    bitv_factory::BitVFactory,
    session::TorrentId,
    spawn_utils::BlockingSpawner,
    storage::filesystem::FilesystemStorageFactory,
    torrent_state::ManagedTorrentHandle,
    type_aliases::BF,
};
use anyhow::{Context, bail};
use async_trait::async_trait;
use futures::{StreamExt, stream::BoxStream};
use itertools::Itertools;
use librqbit_core::Id20;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{debug, trace, warn};

use super::{SerializedTorrent, SessionPersistenceStore};

/// How long a slow disk may take to save the last pieces of a torrent.
const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Serialize, Deserialize, Default)]
struct SerializedSessionDatabase {
    torrents: HashMap<usize, SerializedTorrent>,
}

pub struct JsonSessionPersistenceStore {
    output_folder: PathBuf,
    db_filename: PathBuf,
    db_content: tokio::sync::RwLock<SerializedSessionDatabase>,
    /// Undaload: how many times the list has changed, and with how many of them it is on the disk.
    changes: AtomicU64,
    flushed: tokio::sync::Mutex<u64>,
    /// Undaload: the next ID to give. A torrent gets into `db_content` some time after its ID is asked
    /// for, so those added at once would all take the same one.
    next_id: AtomicUsize,
    spawner: BlockingSpawner,
    /// By torrent, the bitfields on their way to the disk.
    flushes: parking_lot::Mutex<HashMap<Id20, Arc<PendingFlushes>>>,
    /// The caller keeps the list of torrents: nothing but the bitfields goes to the disk.
    bitfields_only: bool,
}

impl std::fmt::Debug for JsonSessionPersistenceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "JSON database: {:?}", self.output_folder)
    }
}

/// Undaload: where the session list of before the last change is.
pub const PREVIOUS: &str = "session.previous";

/// Undaload: a second name for the current list, which never stops being in its place.
async fn keep_previous(current: &std::path::Path) {
    let previous = current.with_file_name(PREVIOUS);
    let tmp = current.with_file_name("session.previous.tmp");
    let _ = tokio::fs::remove_file(&tmp).await;
    if tokio::fs::hard_link(current, &tmp).await.is_ok()
        || tokio::fs::copy(current, &tmp).await.is_ok()
    {
        let _ = tokio::fs::rename(&tmp, &previous).await;
        // After a cut both can be the same file, and then `rename` leaves this name behind.
        let _ = tokio::fs::remove_file(&tmp).await;
    }
}

/// Undaload: a cut leaves the old file or the new one, never half of it.
async fn write_atomically(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("torrent.tmp");
    let mut file = tokio::fs::File::create(&tmp).await?;
    file.write_all(data).await?;
    file.sync_all().await?;
    tokio::fs::rename(&tmp, path).await
}

impl JsonSessionPersistenceStore {
    pub async fn new(
        output_folder: PathBuf,
        spawner: BlockingSpawner,
        restore_torrents: bool,
    ) -> anyhow::Result<Self> {
        let db_filename = output_folder.join("session.json");
        tokio::fs::create_dir_all(&output_folder)
            .await
            .with_context(|| {
                format!("couldn't create directory {output_folder:?} for session storage")
            })?;

        let db = if !restore_torrents {
            // The bitfields are keyed by info hash and don't need the old ID mapping. The list
            // an older version wrote here is of no use to anybody.
            let _ = tokio::fs::remove_file(&db_filename).await;
            Default::default()
        } else {
            match tokio::fs::File::open(&db_filename).await {
                Ok(f) => {
                    let mut buf = Vec::new();
                    let mut rdr = tokio::io::BufReader::new(f);
                    rdr.read_to_end(&mut buf).await?;

                    serde_json::from_reader(&buf[..])
                        .context("error deserializing session database")?
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
                Err(e) => {
                    return Err(e).context(format!("error opening session file {db_filename:?}"));
                }
            }
        };

        let db: SerializedSessionDatabase = db;
        let next_id = db.torrents.keys().max().map_or(0, |max| max + 1);

        Ok(Self {
            db_filename,
            output_folder,
            db_content: tokio::sync::RwLock::new(db),
            changes: AtomicU64::new(0),
            flushed: Default::default(),
            next_id: AtomicUsize::new(next_id),
            spawner,
            flushes: Default::default(),
            bitfields_only: !restore_torrents,
        })
    }

    async fn to_hash(&self, id: TorrentIdOrHash) -> anyhow::Result<Id20> {
        match id {
            TorrentIdOrHash::Id(id) => self
                .db_content
                .read()
                .await
                .torrents
                .get(&id)
                .map(|v| *v.info_hash())
                .context("not found"),
            TorrentIdOrHash::Hash(h) => Ok(h),
        }
    }

    /// What counts the flushes of this torrent's bitfield from now on. Waits for those of the
    /// one before, so that what is read next from the disk is the last state.
    async fn new_flushes(&self, hash: Id20) -> Arc<PendingFlushes> {
        let new = Arc::new(PendingFlushes::default());
        let old = self.flushes.lock().insert(hash, new.clone());
        if let Some(old) = old
            && tokio::time::timeout(LONGEST_WAIT, old.finish()).await.is_err()
        {
            warn!(?hash, "the last pieces of the torrent are not saved yet");
        }
        new
    }

    /// Whether the list on the disk already has the torrent like this.
    async fn is_on_disk(&self, id: TorrentId, torrent: &SerializedTorrent) -> bool {
        if *self.flushed.lock().await < self.changes.load(Ordering::Acquire) {
            return false;
        }
        let known = self.db_content.read().await;
        known.torrents.get(&id).is_some_and(|k| k.same_as(torrent))
    }

    async fn change<R>(&self, f: impl FnOnce(&mut HashMap<usize, SerializedTorrent>) -> R) -> R {
        let mut db_content = self.db_content.write().await;
        self.changes.fetch_add(1, Ordering::AcqRel);
        f(&mut db_content.torrents)
    }

    async fn flush(&self) -> anyhow::Result<()> {
        if self.bitfields_only {
            return Ok(());
        }
        // Undaload: one at a time, and whoever waited finds its change already on the disk with
        // those of the others. A thousand torrents at once were a thousand times the whole list.
        let mine = self.changes.load(Ordering::Acquire);
        let mut flushed = self.flushed.lock().await;
        if *flushed >= mine {
            return Ok(());
        }
        let db_content = self.db_content.read().await;
        let with = self.changes.load(Ordering::Acquire);
        let tmp_filename = format!("{}.tmp", self.db_filename.to_str().unwrap());
        let mut tmp = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp_filename)
            .await
            .with_context(|| format!("error opening {tmp_filename:?}"))?;
        trace!(?tmp_filename, "opened temp file");

        let mut buf = Vec::new();
        serde_json::to_writer(&mut buf, &*db_content).context("error serializing")?;
        drop(db_content);

        trace!(?tmp_filename, "serialized DB as JSON");
        tmp.write_all(&buf)
            .await
            .with_context(|| format!("error writing {tmp_filename:?}"))?;
        // Undaload: on the disk before it takes the place of the good one, which is kept aside.
        tmp.sync_all()
            .await
            .with_context(|| format!("error syncing {tmp_filename:?}"))?;
        trace!(?tmp_filename, "wrote to temp file");
        keep_previous(&self.db_filename).await;

        tokio::fs::rename(&tmp_filename, &self.db_filename)
            .await
            .context("error renaming persistence file")?;
        trace!(filename=?self.db_filename, "wrote persistence");
        *flushed = with;
        Ok(())
    }

    fn torrent_bytes_filename(&self, info_hash: &Id20) -> PathBuf {
        self.output_folder.join(format!("{info_hash:?}.torrent"))
    }

    fn bitv_filename(&self, info_hash: &Id20) -> PathBuf {
        self.output_folder.join(format!("{info_hash:?}.bitv"))
    }

    async fn update_db(
        &self,
        id: TorrentId,
        torrent: &ManagedTorrentHandle,
        write_torrent_file: bool,
    ) -> anyhow::Result<()> {
        if !torrent
            .shared
            .storage_factory
            .is_type_id(TypeId::of::<FilesystemStorageFactory>())
        {
            bail!("storages other than FilesystemStorageFactory are not supported");
        }

        let st = SerializedTorrent {
            renames: torrent
                .metadata
                .load()
                .as_ref()
                .map(|m| m.renames.clone())
                .unwrap_or_default(),
            seed_only: torrent.shared().options.seed_only,
            // Undaload: with the metadata not there yet, a magnet link's names are new.
            name_rules: torrent
                .metadata
                .load()
                .as_ref()
                .map(|m| m.info.name_rules())
                .unwrap_or_default(),
            trackers: torrent
                .shared()
                .trackers
                .read()
                .iter()
                .map(|u| u.to_string())
                .collect(),
            info_hash: torrent.info_hash(),
            // we don't serialize this here, but to a file instead.
            torrent_bytes: Default::default(),
            only_files: torrent.only_files().clone(),
            is_paused: torrent.is_paused(),
            output_folder: torrent.shared().options.output_folder.clone(),
        };

        let torrent_bytes = torrent
            .metadata
            .load()
            .as_ref()
            .map(|i| i.torrent_bytes.clone())
            .unwrap_or_default();

        let torrent_bytes_file = self.torrent_bytes_filename(&torrent.info_hash());
        // Undaload: on opening the session every torrent comes from the disk as it is.
        if self.is_on_disk(id, &st).await
            && (!write_torrent_file
                || tokio::fs::metadata(&torrent_bytes_file)
                    .await
                    .is_ok_and(|m| m.len() == torrent_bytes.len() as u64))
        {
            return Ok(());
        }

        if write_torrent_file && !self.bitfields_only && !torrent_bytes.is_empty() {
            // Undaload: whole or not at all. It is what a damaged session is rebuilt from.
            if let Err(e) = write_atomically(&torrent_bytes_file, &torrent_bytes).await {
                warn!(error=?e, file=?torrent_bytes_file, "error writing torrent bytes")
            }
        }

        self.change(|torrents| torrents.insert(id, st)).await;
        self.flush().await?;

        Ok(())
    }

    async fn remove(&self, id: TorrentId, with_fastresume: bool) -> anyhow::Result<()> {
        debug!(?id, "attempting to delete");
        // BIG NOTE: DO NOT inline this variable. Otherwise Rust doesn't drop the lock and it deadlocks
        // when calling flush - because let bindings prolong the duration.
        let removed = self.change(|torrents| torrents.remove(&id)).await;
        if let Some(t) = removed {
            debug!(?id, "deleted from in-memory db, flushing");
            self.flush().await?;
            let mut files = vec![self.torrent_bytes_filename(&t.info_hash)];
            if with_fastresume {
                files.push(self.bitv_filename(&t.info_hash));
            }
            for tf in files {
                if let Err(e) = tokio::fs::remove_file(&tf).await {
                    if self.bitfields_only && e.kind() == std::io::ErrorKind::NotFound {
                        continue;
                    }
                    warn!(error=?e, filename=?tf, "error removing");
                } else {
                    debug!(filename=?tf, "removed");
                }
            }
        } else {
            bail!("error deleting: didn't find torrent id={id}")
        }

        Ok(())
    }
}

#[async_trait::async_trait]
impl BitVFactory for JsonSessionPersistenceStore {
    async fn load(&self, id: TorrentIdOrHash) -> anyhow::Result<Option<Box<dyn BitV>>> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        let flushes = self.new_flushes(h).await;
        match DiskBackedBitV::new(filename, self.spawner.clone(), flushes).await {
            Ok(bitv) => Ok(Some(bitv.into_dyn())),
            Err(e) => {
                if let Some(e) = e.downcast_ref::<std::io::Error>()
                    && matches!(e.kind(), std::io::ErrorKind::NotFound)
                {
                    return Ok(None);
                }
                return Err(e);
            }
        }
    }

    async fn clear(&self, id: TorrentIdOrHash) -> anyhow::Result<()> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        tokio::fs::remove_file(&filename)
            .await
            .with_context(|| format!("error removing {filename:?}"))
    }

    async fn store_initial_check(
        &self,
        id: TorrentIdOrHash,
        b: BF,
    ) -> anyhow::Result<Box<dyn BitV>> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        let flushes = self.new_flushes(h).await;
        let tmp_filename = format!("{}.tmp", filename.to_str().context("bug")?);
        let mut dst = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_filename)
            .await
            .with_context(|| format!("error opening {filename:?}"))?;
        tokio::io::copy(&mut b.as_raw_slice(), &mut dst)
            .await
            .context("error writing bitslice to {filename:?}")?;
        // Undaload: see `flush`.
        dst.sync_all()
            .await
            .with_context(|| format!("error syncing {tmp_filename:?}"))?;
        tokio::fs::rename(&tmp_filename, &filename)
            .await
            .with_context(|| format!("error renaming {tmp_filename:?} to {filename:?}"))?;
        trace!(?filename, "stored initial check bitfield");
        Ok(
            DiskBackedBitV::new(filename.clone(), self.spawner.clone(), flushes)
                .await
                .with_context(|| format!("error constructing MmapBitV from file {filename:?}"))?
                .into_dyn(),
        )
    }

    async fn finish_flushing(&self) {
        let all: Vec<_> = self.flushes.lock().values().cloned().collect();
        futures::future::join_all(all.iter().map(|f| f.finish())).await;
    }
}

#[async_trait]
impl SessionPersistenceStore for JsonSessionPersistenceStore {
    async fn next_id(&self) -> anyhow::Result<TorrentId> {
        Ok(self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    async fn delete(&self, id: TorrentId) -> anyhow::Result<()> {
        self.remove(id, true).await
    }

    async fn forget(&self, id: TorrentId) -> anyhow::Result<()> {
        self.remove(id, false).await
    }

    async fn get(&self, id: TorrentId) -> anyhow::Result<SerializedTorrent> {
        let mut st = self
            .db_content
            .read()
            .await
            .torrents
            .get(&id)
            .cloned()
            .context("no torrent found")?;
        let filename = self.torrent_bytes_filename(&st.info_hash);
        let path = filename.clone();
        // Undaload: not a copy of it, see `mapped`.
        match tokio::task::spawn_blocking(move || super::mapped::read(&path)).await? {
            Ok(bytes) => st.torrent_bytes = bytes,
            Err(e) => warn!(error=?e, ?filename, "error reading torrent bytes file"),
        }
        return Ok(st);
    }

    async fn stream_all(
        &self,
    ) -> anyhow::Result<BoxStream<'_, anyhow::Result<(TorrentId, SerializedTorrent)>>> {
        let all_ids = self
            .db_content
            .read()
            .await
            .torrents
            .keys()
            .copied()
            .collect_vec();
        Ok(futures::stream::iter(all_ids)
            .then(move |id| async move { self.get(id).await.map(move |st| (id, st)) })
            .boxed())
    }

    async fn store(&self, id: TorrentId, torrent: &ManagedTorrentHandle) -> anyhow::Result<()> {
        self.update_db(id, torrent, true).await
    }

    async fn update_metadata(
        &self,
        id: TorrentId,
        torrent: &ManagedTorrentHandle,
    ) -> anyhow::Result<()> {
        self.update_db(id, torrent, false).await
    }
}

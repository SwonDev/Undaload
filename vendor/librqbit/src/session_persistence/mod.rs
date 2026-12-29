pub mod json;
mod mapped;
#[cfg(feature = "postgres")]
pub mod postgres;

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

use anyhow::Context;
use async_trait::async_trait;
use bytes::Bytes;
use futures::stream::BoxStream;
use librqbit_core::Id20;
use librqbit_core::magnet::Magnet;
use librqbit_core::torrent_metainfo::NameRules;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    AddTorrent, AddTorrentOptions, bitv_factory::BitVFactory, session::TorrentId,
    torrent_state::ManagedTorrentHandle,
};

#[derive(Serialize, Deserialize, Clone)]
pub struct SerializedTorrent {
    #[serde(
        serialize_with = "serialize_info_hash",
        deserialize_with = "deserialize_info_hash"
    )]
    info_hash: Id20,
    #[serde(skip)]
    torrent_bytes: Bytes,
    trackers: HashSet<String>,
    output_folder: PathBuf,
    only_files: Option<Vec<usize>>,
    is_paused: bool,
    #[serde(default)]
    seed_only: bool,
    /// Undaload: the rules the file names were read by. rqbit 9.1.0 wrote no such field and knew
    /// only the old rules: read by the new ones, its files would not be found on the disk.
    #[serde(default = "rules_of_older_versions")]
    name_rules: NameRules,
    /// Undaload: see `AddTorrentOptions::renames`. Without it the files would be looked for
    /// under the torrent's names and downloaded again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    renames: BTreeMap<usize, PathBuf>,
}

fn rules_of_older_versions() -> NameRules {
    NameRules::Legacy
}

impl SerializedTorrent {
    pub fn info_hash(&self) -> &Id20 {
        &self.info_hash
    }

    /// Undaload: whether both say the same in the list, which does not have the metadata.
    fn same_as(&self, other: &Self) -> bool {
        let Self {
            info_hash,
            torrent_bytes: _,
            trackers,
            output_folder,
            only_files,
            is_paused,
            seed_only,
            name_rules,
            renames,
        } = self;
        *info_hash == other.info_hash
            && *trackers == other.trackers
            && *output_folder == other.output_folder
            && *only_files == other.only_files
            && *is_paused == other.is_paused
            && *seed_only == other.seed_only
            && *name_rules == other.name_rules
            && *renames == other.renames
    }

    pub fn into_add_torrent(self) -> anyhow::Result<(AddTorrent<'static>, AddTorrentOptions)> {
        let add_torrent = if !self.torrent_bytes.is_empty() {
            AddTorrent::TorrentFileBytes(self.torrent_bytes)
        } else {
            let magnet = Magnet::from_id20(
                self.info_hash,
                self.trackers.into_iter().collect(),
                self.only_files.clone(),
            )
            .to_string();
            AddTorrent::from_url(magnet)
        };

        let opts = AddTorrentOptions {
            paused: self.is_paused,
            seed_only: self.seed_only,
            output_folder: Some(
                self.output_folder
                    .to_str()
                    .context("broken path")?
                    .to_owned(),
            ),
            only_files: self.only_files,
            name_rules: self.name_rules,
            renames: self.renames,
            overwrite: true,
            ..Default::default()
        };

        Ok((add_torrent, opts))
    }
}

// TODO: make this info_hash first, ID-second.
#[async_trait]
pub trait SessionPersistenceStore: core::fmt::Debug + Send + Sync + BitVFactory {
    async fn next_id(&self) -> anyhow::Result<TorrentId>;
    async fn store(&self, id: TorrentId, torrent: &ManagedTorrentHandle) -> anyhow::Result<()>;
    async fn delete(&self, id: TorrentId) -> anyhow::Result<()>;
    /// Like `delete`, but the fastresume data (the bitfield of verified pieces) stays.
    async fn forget(&self, id: TorrentId) -> anyhow::Result<()> {
        self.delete(id).await
    }
    async fn get(&self, id: TorrentId) -> anyhow::Result<SerializedTorrent>;
    async fn update_metadata(
        &self,
        id: TorrentId,
        torrent: &ManagedTorrentHandle,
    ) -> anyhow::Result<()>;
    async fn stream_all(
        &self,
    ) -> anyhow::Result<BoxStream<'_, anyhow::Result<(TorrentId, SerializedTorrent)>>>;
}

fn serialize_info_hash<S>(id: &Id20, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    id.as_string().serialize(serializer)
}

fn deserialize_info_hash<'de, D>(deserializer: D) -> Result<Id20, D::Error>
where
    D: Deserializer<'de>,
{
    Id20::deserialize(deserializer)
}

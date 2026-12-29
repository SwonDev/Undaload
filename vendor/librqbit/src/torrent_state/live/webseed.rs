//! Web seeds (BEP 19): missing pieces are fetched over HTTP(S) with Range requests next to
//! the peers.
//!
//! Each web seed gets a few workers. A worker reserves a queued piece the way a peer does
//! (it never steals one; a slow web seed's piece can be stolen by a peer), fetches the
//! piece's byte ranges from the files that hold it, writes it and checks its hash as usual.
//! A web seed that fails (an HTTP error, a short answer, a wrong hash) gives the piece back
//! and backs off, longer after each failure in a row.
//!
//! Only for torrents that download: never in a seed-only torrent or session.
//!
//! Undaload: the requests are made by the program (`WebSeedTransport`), not by the session's HTTP
//! client, and only the first `MAX_WEB_SEEDS` of a torrent are used.

use std::{
    net::{IpAddr, Ipv6Addr, SocketAddr},
    num::NonZeroU32,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use librqbit_core::lengths::ValidPieceIndex;
use parking_lot::Mutex;
use peer_binary_protocol::Piece;
use tracing::{debug, debug_span, warn};

use crate::{
    Error,
    piece_tracker::{AcquireRequest, AcquireResult},
    type_aliases::PeerHandle,
};

use super::{TorrentStateLive, TorrentStateLocked};

/// Workers per web seed, i.e. pieces fetched from it at once.
const WORKERS: usize = 3;
/// How long a web seed may send nothing: before its answer and between the parts of it. Not a
/// limit for the whole piece, which a slow server needs minutes for.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(60);
/// Undaload: a worker keeps a whole piece in memory, and a torrent decides how large its pieces are
/// and how many web seeds it has. This is what all the workers of a session may hold at once; a
/// torrent with larger pieces (nobody makes them, the usual maximum is 16 to 64 MiB) goes without
/// web seeds.
pub(crate) const MEMORY: u32 = 128 * 1024 * 1024;
/// Undaload: what is read in vain, at most, of a file whose server ignores Range.
const MAX_THROWN_AWAY: u64 = 32 * 1024 * 1024;
/// Undaload: the most web seeds of each kind taken from a torrent, which may list any number.
const MAX_WEB_SEEDS: usize = 8;
const FIRST_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(300);

/// Undaload: makes the requests to the web seeds. A torrent can name any address, so whoever
/// implements this decides which ones are allowed, redirects included, and which way they go.
pub trait WebSeedTransport: Send + Sync {
    /// GET of `url`, of the bytes `first..=last` when a range is given.
    fn get(
        &self,
        url: url::Url,
        range: Option<(u64, u64)>,
    ) -> futures::future::BoxFuture<'_, Result<reqwest::Response, WebSeedError>>;
}

pub type WebSeedError = Box<dyn std::error::Error + Send + Sync>;

struct WebSeed {
    url: url::Url,
    /// Stands for the web seed where the piece tracker expects a peer. Port 0 in the
    /// discard prefix (100::/64): no real peer has it.
    addr: PeerHandle,
    /// The URL of every file of the torrent; None for padding files. Empty for a BEP 17
    /// HTTP seed, which is asked for whole pieces by number instead.
    file_urls: Vec<Option<url::Url>>,
    /// A BEP 17 HTTP seed (`httpseeds`), not a BEP 19 web seed.
    bep17: bool,
    transport: Arc<dyn WebSeedTransport>,
    memory: Arc<tokio::sync::Semaphore>,
    backoff: Mutex<Backoff>,
}

#[derive(Default)]
struct Backoff {
    failures: u32,
    until: Option<Instant>,
}

impl WebSeed {
    fn wait(&self) -> Option<Duration> {
        let until = self.backoff.lock().until?;
        until.checked_duration_since(Instant::now())
    }

    fn on_success(&self) {
        *self.backoff.lock() = Backoff::default();
    }

    fn on_failure(&self) -> Duration {
        let mut b = self.backoff.lock();
        b.failures = b.failures.saturating_add(1);
        let delay = FIRST_BACKOFF
            .saturating_mul(1u32 << b.failures.saturating_sub(1).min(16))
            .min(MAX_BACKOFF);
        b.until = Some(Instant::now() + delay);
        delay
    }
}

/// Only the host goes to the log: the rest of a URL can hold a personal key.
fn host_of(url: &url::Url) -> String {
    url.host_str().unwrap_or_default().to_owned()
}

async fn not_silent<T>(
    what: &'static str,
    timeout: Duration,
    f: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    tokio::time::timeout(timeout, f)
        .await
        .map_err(|_| anyhow::anyhow!("{what}: nothing came for {timeout:?}"))?
        .context(what)
}

/// The next part of an answer. The URL stays out of the log (see `host_of`).
async fn next_chunk(response: &mut reqwest::Response) -> anyhow::Result<Option<bytes::Bytes>> {
    Ok(response.chunk().await.map_err(|e| e.without_url())?)
}

fn without_i2p_hosts(urls: Vec<url::Url>) -> Vec<url::Url> {
    urls.into_iter()
        .filter(|u| {
            let i2p = crate::i2p::is_i2p_tracker(u);
            if i2p {
                debug!(host = %host_of(u), "I2P web seed skipped");
            }
            !i2p
        })
        .collect()
}

/// The URL of one file per BEP 19: a single-file torrent uses the URL as it is, or with the
/// torrent's name appended when it ends with a slash; a multi-file torrent appends the
/// name and the file's path.
fn file_url(base: &url::Url, multi_file: bool, name: &str, path: &[String]) -> Option<url::Url> {
    let mut url = base.clone();
    if !multi_file && !base.path().ends_with('/') {
        return Some(url);
    }
    {
        let mut segments = url.path_segments_mut().ok()?;
        segments.pop_if_empty();
        segments.push(name);
        if multi_file {
            for part in path {
                segments.push(part);
            }
        }
    }
    Some(url)
}

impl TorrentStateLive {
    pub(crate) fn start_web_seeds(self: &Arc<Self>) {
        let web_seeds = self.shared.web_seeds.read().clone();
        let http_seeds = self.shared.http_seeds.read().clone();
        if (web_seeds.is_empty() && http_seeds.is_empty()) || self.shared.options.only_read {
            return;
        }
        let Some(session) = self.shared.session.upgrade() else {
            return;
        };
        if session.seed_only {
            return;
        }
        let Some(transport) = session.web_seed_transport() else {
            debug!("web seeds are not used: the program gave no way to ask them");
            return;
        };
        // An I2P torrent (mixed mode off) never reaches the clearnet: no web seeds.
        if session.peer_net_for(self.shared.trackers.read().iter()) == crate::i2p::PeerNet::I2pOnly
        {
            debug!("web seeds are not used by an I2P torrent");
            return;
        }
        let memory = session.web_seed_memory.clone();
        drop(session);
        if self.lengths.default_piece_length() > MEMORY {
            debug!("web seeds are not used: the pieces are too large");
            return;
        }
        // `.i2p` web seeds would need I2P HTTP; their names must never reach a DNS server.
        let (web_seeds, http_seeds) = (
            without_i2p_hosts(web_seeds),
            without_i2p_hosts(http_seeds),
        );

        let info = &self.metadata.info;
        let multi_file = info.info().files.is_some();
        let name = info.name().map(|n| n.into_owned()).unwrap_or_default();
        let bep19 = web_seeds.iter().take(MAX_WEB_SEEDS).map(|base| (base, false));
        let bep17 = http_seeds.iter().take(MAX_WEB_SEEDS).map(|base| (base, true));
        for (idx, (base, bep17)) in bep19.chain(bep17).enumerate() {
            let file_urls = if bep17 {
                Vec::new()
            } else {
                info.iter_file_details()
                    .map(|fd| {
                        if fd.attrs().padding {
                            return None;
                        }
                        file_url(base, multi_file, &name, &fd.filename.to_vec())
                    })
                    .collect()
            };
            let ws = Arc::new(WebSeed {
                url: base.clone(),
                addr: SocketAddr::new(
                    IpAddr::V6(Ipv6Addr::new(
                        0x100,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        u16::try_from(idx).unwrap_or(u16::MAX),
                    )),
                    0,
                ),
                file_urls,
                bep17,
                transport: transport.clone(),
                memory: memory.clone(),
                backoff: Default::default(),
            });
            for worker in 0..WORKERS {
                self.spawn(
                    debug_span!(parent: self.shared.span.clone(), "web_seed", url = %host_of(base), worker),
                    format!("[{}]web_seed_{idx}_{worker}", self.shared.id),
                    self.clone().task_web_seed(ws.clone()),
                );
            }
        }
    }

    async fn task_web_seed(self: Arc<Self>, ws: Arc<WebSeed>) -> crate::Result<()> {
        loop {
            if let Some(wait) = ws.wait() {
                tokio::time::sleep(wait).await;
                continue;
            }
            // Before a piece is taken, so that none waits here while a peer could send it.
            let memory = ws
                .memory
                .acquire_many(self.lengths.default_piece_length().div_ceil(1024))
                .await?;
            let new_pieces = self.new_pieces_notify.notified();
            let piece = if self.is_finished_and_no_active_streams() {
                None
            } else {
                self.webseed_acquire(ws.addr)?
            };
            let Some(piece) = piece else {
                drop(memory);
                let _ = tokio::time::timeout(Duration::from_secs(5), new_pieces).await;
                continue;
            };
            match self.webseed_fetch(&ws, piece).await {
                Ok(()) => ws.on_success(),
                Err(e) => {
                    self.webseed_release(ws.addr, piece);
                    let delay = ws.on_failure();
                    warn!(
                        id = self.shared.id,
                        web_seed = %host_of(&ws.url),
                        %piece,
                        "web seed failed, trying again in {delay:?}: {e:#}"
                    );
                }
            }
        }
    }

    fn webseed_acquire(&self, addr: PeerHandle) -> crate::Result<Option<ValidPieceIndex>> {
        let result = {
            let mut g = self.lock_write("webseed_acquire");
            let TorrentStateLocked {
                pieces,
                file_priorities,
                ..
            } = &mut **g;
            let pieces = pieces.as_mut().ok_or(Error::ChunkTrackerEmpty)?;
            pieces.acquire_piece(AcquireRequest {
                peer: addr,
                // Never steals from a peer that sends: a web seed only takes pieces nobody is
                // fetching, or a peer that chokes us holds.
                peer_avg_time: None,
                priority_pieces: self.streams.iter_next_pieces(&self.lengths),
                file_priorities,
                file_infos: &self.metadata.file_infos,
                peer_has_piece: |_| true,
                can_steal: |p| self.per_piece_locks.of(p).try_write().is_some(),
            })
        };
        Ok(match result {
            AcquireResult::Reserved(piece) => Some(piece),
            AcquireResult::Stolen { piece, from_peer } => {
                // With the state lock released (lock order: peers, then state).
                self.peers.on_steal(from_peer, addr, piece);
                Some(piece)
            }
            AcquireResult::NoneAvailable => None,
        })
    }

    /// Gives back a piece the web seed could not deliver, if it still holds it.
    fn webseed_release(&self, addr: PeerHandle, piece: ValidPieceIndex) {
        {
            let mut g = self.lock_write("webseed_release");
            if let Ok(pieces) = g.get_pieces_mut()
                && pieces.get_inflight(piece).is_some_and(|i| i.peer == addr)
            {
                pieces.take_inflight(piece);
                pieces.mark_piece_hash_failed(piece);
            }
        }
        self.new_pieces_notify.notify_waiters();
    }

    async fn webseed_fetch(&self, ws: &WebSeed, piece: ValidPieceIndex) -> anyhow::Result<()> {
        let session = self.shared.session.upgrade();
        for chunk in self.lengths.iter_chunk_infos(piece) {
            let Some(size) = NonZeroU32::new(chunk.size) else {
                continue;
            };
            self.shared.ratelimits.prepare_for_download(size).await?;
            if let Some(session) = session.as_ref() {
                session.ratelimits.prepare_for_download(size).await?;
            }
        }
        drop(session);

        let piece_len = self.lengths.piece_length(piece) as usize;
        let mut data = vec![0u8; piece_len];
        if ws.bep17 {
            fetch_piece_bep17(
                ws.transport.as_ref(),
                &ws.url,
                self.shared.info_hash,
                piece.get(),
                &mut data,
                SILENCE_TIMEOUT,
            )
            .await?;
            self.add_fetched_bytes(piece_len as u64);
            let addr = ws.addr;
            return self
                .shared
                .spawner
                .block_in_place_with_semaphore(|| self.webseed_store(addr, piece, &data))
                .await;
        }
        let mut absolute = self.lengths.piece_offset(piece);
        let mut filled = 0usize;
        for (file_idx, fi) in self.metadata.file_infos.iter().enumerate() {
            if filled == piece_len {
                break;
            }
            let file_end = fi.offset_in_torrent + fi.len;
            if absolute >= file_end {
                continue;
            }
            let in_file = absolute - fi.offset_in_torrent;
            let len = usize::try_from((file_end - absolute).min((piece_len - filled) as u64))?;
            if let Some(url) = ws.file_urls.get(file_idx).and_then(|u| u.as_ref()) {
                let started = Instant::now();
                fetch_range(
                    ws.transport.as_ref(),
                    url,
                    in_file,
                    &mut data[filled..filled + len],
                    SILENCE_TIMEOUT,
                )
                .await?;
                debug!(file_idx, len, elapsed = ?started.elapsed(), "fetched from web seed");
                self.add_fetched_bytes(len as u64);
            }
            filled += len;
            absolute += len as u64;
        }
        if filled != piece_len {
            bail!("the files of the torrent do not cover piece {piece}");
        }

        let addr = ws.addr;
        self.shared
            .spawner
            .block_in_place_with_semaphore(|| self.webseed_store(addr, piece, &data))
            .await
    }

    /// Writes a fetched piece and checks it like a piece from peers.
    fn webseed_store(
        &self,
        addr: PeerHandle,
        piece: ValidPieceIndex,
        data: &[u8],
    ) -> anyhow::Result<()> {
        // While the per-piece lock is held, nobody can steal the piece.
        let piece_lock = {
            let g = self.lock_read("webseed_check_owner");
            let lock = self.per_piece_locks.of(piece).read();
            match g.get_pieces()?.get_inflight(piece) {
                Some(inflight) if inflight.peer == addr => lock,
                // A peer took it over or finished it: nothing to do.
                _ => return Ok(()),
            }
        };

        for chunk in self.lengths.iter_chunk_infos(piece) {
            let begin = chunk.offset as usize;
            let block = &data[begin..begin + chunk.size as usize];
            if let Err(e) = self.file_ops().write_chunk(
                addr,
                &Piece::from_data(piece.get(), chunk.offset, block),
                &chunk,
            ) {
                tracing::error!(
                    id = self.shared.id,
                    "FATAL: error writing chunk from a web seed to disk: {e:#}"
                );
                return self.on_fatal_error(e);
            }
        }

        let download_time = {
            let mut g = self.lock_write("webseed_mark_chunks");
            let pieces = g.get_pieces_mut()?;
            for chunk in self.lengths.iter_chunk_infos(piece) {
                let begin = chunk.offset as usize;
                let block = &data[begin..begin + chunk.size as usize];
                pieces.mark_chunk_downloaded(&Piece::from_data(piece.get(), chunk.offset, block));
            }
            pieces.take_inflight(piece)
        };
        drop(piece_lock);
        let Some(download_time) = download_time else {
            return Ok(());
        };

        if self.check_written_piece(piece)? {
            self.on_piece_verified(piece, download_time)
        } else {
            self.lock_write("webseed_hash_failed")
                .get_pieces_mut()?
                .mark_piece_hash_failed(piece);
            self.new_pieces_notify.notify_waiters();
            bail!("the data does not match the piece's hash")
        }
    }
}

/// Fills `out` with the bytes of `url` from `offset` on.
async fn fetch_range(
    transport: &dyn WebSeedTransport,
    url: &url::Url,
    offset: u64,
    out: &mut [u8],
    silence: Duration,
) -> anyhow::Result<()> {
    if out.is_empty() {
        return Ok(());
    }
    let last = offset + out.len() as u64 - 1;
    let request = transport.get(url.clone(), Some((offset, last)));
    let mut response = not_silent("request failed", silence, async {
        request.await.map_err(|e| anyhow::anyhow!(e))
    })
    .await?;
    let status = response.status();
    let mut skip = 0u64;
    match status {
        http::StatusCode::PARTIAL_CONTENT => {}
        // A server that ignores Range sends the whole file. Undaload: what comes before the part
        // asked for is thrown away, while it is not much.
        http::StatusCode::OK if offset <= MAX_THROWN_AWAY => skip = offset,
        _ => bail!("the web seed answered {status}"),
    }
    let mut filled = 0;
    while filled < out.len() {
        let Some(chunk) =
            not_silent("error reading the answer", silence, next_chunk(&mut response)).await?
        else {
            bail!("the web seed sent {filled} of {} bytes", out.len());
        };
        let thrown = skip.min(chunk.len() as u64);
        skip -= thrown;
        let chunk = &chunk[thrown as usize..];
        let n = chunk.len().min(out.len() - filled);
        out[filled..filled + n].copy_from_slice(&chunk[..n]);
        filled += n;
    }
    Ok(())
}

/// The address of one piece on a BEP 17 HTTP seed: `info_hash` and `piece` are added to the
/// seed's own query.
fn bep17_url(base: &url::Url, info_hash: librqbit_core::hash_id::Id20, piece: u32) -> url::Url {
    let mut url = base.clone();
    let mut query = url.query().map(|q| format!("{q}&")).unwrap_or_default();
    query.push_str("info_hash=");
    query.push_str(&urlencoding::encode_binary(&info_hash.0));
    query.push_str(&format!("&piece={piece}"));
    url.set_query(Some(&query));
    url
}

/// Fills `out` with one whole piece from a BEP 17 HTTP seed. A seed that is busy answers 503
/// with the seconds to wait in the body; that is an error here, so the usual back-off applies.
async fn fetch_piece_bep17(
    transport: &dyn WebSeedTransport,
    base: &url::Url,
    info_hash: librqbit_core::hash_id::Id20,
    piece: u32,
    out: &mut [u8],
    silence: Duration,
) -> anyhow::Result<()> {
    let request = transport.get(bep17_url(base, info_hash, piece), None);
    let mut response = not_silent("request failed", silence, async {
        request.await.map_err(|e| anyhow::anyhow!(e))
    })
    .await?;
    let status = response.status();
    if status == http::StatusCode::SERVICE_UNAVAILABLE {
        // The seconds to wait are its first few bytes; no more of the answer is read.
        let body = not_silent("error reading the answer", silence, next_chunk(&mut response))
            .await?
            .unwrap_or_default();
        let wait = String::from_utf8_lossy(&body[..body.len().min(32)]).into_owned();
        bail!("the HTTP seed is busy, it asks to wait {} s", wait.trim());
    }
    if status != http::StatusCode::OK {
        bail!("the HTTP seed answered {status}");
    }
    let mut filled = 0;
    while let Some(chunk) =
        not_silent("error reading the answer", silence, next_chunk(&mut response)).await?
    {
        if filled + chunk.len() > out.len() {
            bail!("the HTTP seed sent more than the piece");
        }
        out[filled..filled + chunk.len()].copy_from_slice(&chunk);
        filled += chunk.len();
    }
    if filled != out.len() {
        bail!("the HTTP seed sent {filled} of {} bytes", out.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{WebSeedTransport, bep17_url, fetch_range, file_url, without_i2p_hosts};

    impl WebSeedTransport for reqwest::Client {
        fn get(
            &self,
            url: url::Url,
            range: Option<(u64, u64)>,
        ) -> futures::future::BoxFuture<'_, Result<reqwest::Response, super::WebSeedError>> {
            let mut request = reqwest::Client::get(self, url);
            if let Some((first, last)) = range {
                request = request.header(http::header::RANGE, format!("bytes={first}-{last}"));
            }
            Box::pin(async move { Ok(request.send().await?) })
        }
    }

    /// Serves `parts` of an answer with a pause before each, then keeps the connection open.
    async fn slow_server(parts: Vec<&'static [u8]>, pause: Duration) -> url::Url {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/f", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            let len: usize = parts.iter().map(|p| p.len()).sum();
            let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {len}\r\n\r\n");
            s.write_all(head.as_bytes()).await.unwrap();
            for p in parts {
                tokio::time::sleep(pause).await;
                s.write_all(p).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        url::Url::parse(&url).unwrap()
    }

    #[tokio::test]
    async fn a_slow_web_seed_is_waited_for_and_a_silent_one_is_not() {
        // Straight to the local server, not through a proxy of the environment.
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let pause = Duration::from_millis(200);
        // Twice as long as the limit in all, but never silent for that long.
        let url = slow_server(vec![b"ab"; 10], pause).await;
        let mut out = [0u8; 20];
        fetch_range(&client, &url, 0, &mut out, Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(&out[..4], b"abab");

        let url = slow_server(vec![b"ab", b""], pause).await;
        let mut out = [0u8; 20];
        let e = tokio::time::timeout(
            Duration::from_secs(10),
            fetch_range(&client, &url, 0, &mut out, Duration::from_millis(50)),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(format!("{e:#}").contains("nothing came"), "{e:#}");
    }

    #[test]
    fn i2p_web_seeds_are_left_out() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let kept = without_i2p_hosts(vec![
            u("http://seed.i2p/x"),
            u("http://abc.b32.i2p/"),
            u("https://example.org/f"),
        ]);
        assert_eq!(kept, vec![u("https://example.org/f")]);
    }

    #[test]
    fn bep17_piece_urls() {
        let hash = librqbit_core::hash_id::Id20::new([0xab; 20]);
        let u = |s: &str| url::Url::parse(s).unwrap();
        assert_eq!(
            bep17_url(&u("http://h/seed.php"), hash, 7).as_str(),
            format!("http://h/seed.php?info_hash={}&piece=7", "%AB".repeat(20))
        );
        assert_eq!(
            bep17_url(&u("http://h/seed?k=1"), hash, 0).as_str(),
            format!("http://h/seed?k=1&info_hash={}&piece=0", "%AB".repeat(20))
        );
    }

    #[test]
    fn urls_per_bep19() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let path = vec!["dir a".to_owned(), "f#1.bin".to_owned()];
        assert_eq!(
            file_url(&u("http://h/x/file.iso"), false, "name.iso", &[]).unwrap().as_str(),
            "http://h/x/file.iso"
        );
        assert_eq!(
            file_url(&u("http://h/x/"), false, "name.iso", &[]).unwrap().as_str(),
            "http://h/x/name.iso"
        );
        assert_eq!(
            file_url(&u("http://h/x/"), true, "Rel", &path).unwrap().as_str(),
            "http://h/x/Rel/dir%20a/f%231.bin"
        );
        assert_eq!(
            file_url(&u("https://h/x"), true, "Rel", &path).unwrap().as_str(),
            "https://h/x/Rel/dir%20a/f%231.bin"
        );
    }
}

#[cfg(test)]
mod memory_tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use super::{MEMORY, WebSeedError, WebSeedTransport};
    use crate::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, Session, SessionOptions};

    /// Never answers; counts who asks.
    #[derive(Default)]
    struct Silent(AtomicUsize);

    impl WebSeedTransport for Silent {
        fn get(
            &self,
            _: url::Url,
            _: Option<(u64, u64)>,
        ) -> futures::future::BoxFuture<'_, Result<reqwest::Response, WebSeedError>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(std::future::pending())
        }
    }

    // Undaload: however many web seeds a torrent names, their pieces share a fixed memory.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_pieces_of_all_web_seeds_fit_in_a_fixed_memory() {
        const PIECE: u32 = 32 * 1024 * 1024;
        let src = tempfile::tempdir().unwrap();
        let file = src.path().join("x.bin");
        std::fs::File::create(&file)
            .unwrap()
            .set_len(8 * u64::from(PIECE))
            .unwrap();
        let torrent = crate::create_torrent(
            &file,
            CreateTorrentOptions {
                piece_length: Some(PIECE),
                web_seeds: (0..20).map(|i| format!("https://{i}.example/")).collect(),
                ..Default::default()
            },
            &crate::spawn_utils::BlockingSpawner::new(1),
        )
        .await
        .unwrap();
        let out = tempfile::tempdir().unwrap();
        let asked = Arc::new(Silent::default());
        let session = Session::new_with_opts(
            out.path().to_owned(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                web_seed_transport: Some(asked.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        session
            .add_torrent(
                AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                Some(AddTorrentOptions::default()),
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(asked.0.load(Ordering::SeqCst), (MEMORY / PIECE) as usize);
        session.stop().await;
    }
}

//! Super seeding (BEP 16).
//!
//! While it is on and we have every piece, a peer that connects gets no bitfield. It is told
//! (with HAVE) about one piece at a time: the rarest one it lacks, counting both the
//! bitfields of the connected peers and the pieces already offered to others. The next
//! piece is offered when the offered one shows up in a HAVE: from this peer (it got it) or
//! from another one (it was passed on). Requests are served as usual.
//!
//! Undaload: nobody is left waiting for a piece it does not want. The first peers are told about
//! everything; one that does not ask for what it is offered wants only some of the files, and is
//! told about everything too; one that got its piece without saying so is offered the next. When
//! there is another whole copy, super seeding goes off by itself.

use std::{
    sync::{Arc, Weak, atomic::Ordering},
    time::{Duration, Instant},
};

use librqbit_core::lengths::ValidPieceIndex;
use peer_binary_protocol::Message;
use tracing::{debug_span, trace};

use crate::{peer_connection::WriterRequest, type_aliases::PeerHandle};

use super::{TorrentStateLive, peer::LivePeerState};

/// Undaload: how many peers have to be there before one is told about the pieces one by one. With
/// nobody to pass them on to, that would only make it wait.
pub(super) const TOLD_EVERYTHING: u32 = 2;
/// Undaload: how long a peer may do nothing about an offer. One that wants the piece asks for it
/// within a round trip.
const PATIENCE: Duration = Duration::from_secs(3);

/// Undaload: what has come of an offer.
enum Offer {
    Over,
    GoingOn,
    Unwanted,
    /// It was asked for and sent, and the peer never said it had it.
    Silent,
}

impl TorrentStateLive {
    /// Super seeding is on and every piece is here.
    pub(crate) fn super_seeding_active(&self) -> bool {
        self.shared.super_seeding.load(Ordering::SeqCst)
            && self.get_approx_have_bytes() >= self.lengths.total_length()
    }

    /// For each piece, how many live peers have it or were offered it. `None` when they have a
    /// whole copy among them, not counting the offers.
    fn superseed_availability(&self) -> Option<Vec<u32>> {
        let mut counts = self.piece_availability();
        if counts.iter().all(|&n| n > 0) {
            return None;
        }
        for entry in self.peers.states.iter() {
            if let Some(piece) = entry.value().get_live().and_then(|l| l.superseed_offer) {
                counts[piece.get_usize()] += 1;
            }
        }
        Some(counts)
    }

    /// Tells `addr` about the rarest piece it lacks, unless it is still waiting on one.
    /// Only peers that did not get our bitfield take part.
    pub(crate) fn superseed_offer_next(self: &Arc<Self>, addr: PeerHandle) {
        if !self.super_seeding_active() {
            return;
        }
        if self.peers.with_live(addr, |live| live.seeder) == Some(true) {
            self.superseed_no_longer_alone();
            return;
        }
        // Looked at first: counting every peer's pieces is much work for a HAVE that needs no
        // answer.
        let total = self.lengths.total_pieces();
        let wants_offer = self.peers.with_live(addr, |live| {
            live.superseed_hidden
                && live.superseed_offer.is_none()
                && live.bitfield_known
                && (0..total).any(|i| {
                    !live.bitfield.get(i as usize).is_some_and(|b| *b)
                        && !live.superseed_announced.contains(&i)
                })
        });
        if wants_offer != Some(true) {
            return;
        }
        let Some(counts) = self.superseed_availability() else {
            self.superseed_no_longer_alone();
            return;
        };
        let offer = self
            .peers
            .with_live_mut(addr, "superseed_offer_next", |live| {
                if !live.superseed_hidden
                    || live.superseed_offer.is_some()
                    || !live.bitfield_known
                {
                    return None;
                }
                let has = |i: usize| live.bitfield.get(i).is_some_and(|b| *b);
                let index = (0..counts.len())
                    .filter(|&i| !has(i))
                    .filter(|&i| {
                        u32::try_from(i).is_ok_and(|i| !live.superseed_announced.contains(&i))
                    })
                    .min_by_key(|&i| (counts[i], rand::random::<u32>()))?;
                let piece = self
                    .lengths
                    .validate_piece_index(u32::try_from(index).ok()?)?;
                live.superseed_offer = Some(piece);
                live.superseed_asked = None;
                live.superseed_announced.insert(piece.get());
                Some((piece, live.tx.clone()))
            })
            .flatten();
        if let Some((piece, tx)) = offer {
            trace!(?addr, %piece, "super seeding: offering piece");
            let _ = tx.send(WriterRequest::Message(Message::Have(piece.get())));
            self.spawn(
                debug_span!(parent: self.shared.span.clone(), "superseed_watch"),
                "superseed_watch",
                Self::superseed_watch(Arc::downgrade(self), addr, piece),
            );
        }
    }

    /// `from` announced `piece`. Every peer that was offered it gets its next piece: the
    /// sender got it, or it reached the sender from the peer we gave it to. The sender gets
    /// one too if it waits for none.
    pub(crate) fn superseed_on_have(self: &Arc<Self>, from: PeerHandle, piece: u32) {
        if !self.super_seeding_active() {
            return;
        }
        let mut waiting = Vec::new();
        for mut entry in self.peers.states.iter_mut() {
            let addr = *entry.key();
            if let Some(live) = entry.value_mut().get_live_mut()
                && live.superseed_offer.is_some_and(|p| p.get() == piece)
            {
                live.superseed_offer = None;
                waiting.push(addr);
            }
        }
        if !waiting.contains(&from) {
            waiting.push(from);
        }
        for addr in waiting {
            self.superseed_offer_next(addr);
        }
    }

    /// Undaload: `addr` asks for a block of `piece`.
    pub(crate) fn superseed_on_request(&self, addr: PeerHandle, piece: ValidPieceIndex) {
        if !self.super_seeding_active() {
            return;
        }
        self.peers
            .with_live_mut(addr, "superseed_on_request", |live| {
                if live.superseed_offer == Some(piece) {
                    live.superseed_asked = Some(Instant::now());
                }
            });
    }

    /// Undaload: looks after an offer until something comes of it.
    async fn superseed_watch(
        state: Weak<Self>,
        addr: PeerHandle,
        piece: ValidPieceIndex,
    ) -> crate::Result<()> {
        let mut sent = 0;
        loop {
            tokio::time::sleep(PATIENCE).await;
            let Some(state) = state.upgrade() else {
                return Ok(());
            };
            match state.superseed_look_at(addr, piece, &mut sent) {
                Offer::GoingOn => continue,
                Offer::Over => {}
                Offer::Unwanted => {
                    trace!(?addr, %piece, "super seeding: not wanted, telling it everything");
                    state.superseed_tell_everything(addr);
                }
                Offer::Silent => {
                    state
                        .peers
                        .with_live_mut(addr, "superseed_silent", |live| {
                            live.superseed_offer = None;
                        });
                    state.superseed_offer_next(addr);
                }
            }
            return Ok(());
        }
    }

    fn superseed_look_at(&self, addr: PeerHandle, piece: ValidPieceIndex, sent: &mut u64) -> Offer {
        let sent_now = self
            .peers
            .with_peer(addr, |p| {
                p.stats.counters.uploaded_bytes.load(Ordering::Relaxed)
            })
            .unwrap_or(0);
        let moving = std::mem::replace(sent, sent_now) != sent_now;
        self.peers
            .with_live(addr, |live| {
                if !live.superseed_hidden || live.superseed_offer != Some(piece) {
                    return Offer::Over;
                }
                match live.superseed_asked {
                    // Choked, it could not ask.
                    _ if live.am_choking => Offer::GoingOn,
                    None => Offer::Unwanted,
                    Some(asked) if moving || asked.elapsed() < PATIENCE => Offer::GoingOn,
                    Some(_) => Offer::Silent,
                }
            })
            .unwrap_or(Offer::Over)
    }

    /// Undaload: whether a peer that hangs up has it all, by what it said and by what it was
    /// `sent`. Many hang up as soon as they finish, before saying that they have the last pieces.
    pub(super) fn superseed_left_whole(&self, live: &LivePeerState, sent: u64) -> bool {
        const LAST_ONES: u64 = 2;
        let total = self.lengths.total_pieces() as usize;
        let said = live.bitfield.get(..total).map_or(0, |b| b.count_ones()) as u64;
        let piece = u64::from(self.lengths.default_piece_length());
        let lacks = self.lengths.total_length().saturating_sub(said * piece);
        self.super_seeding_active()
            && said + sent > 0
            && (lacks <= LAST_ONES * piece || lacks <= sent)
    }

    /// Undaload: somebody else has it all, or the others do among them.
    pub(super) fn superseed_no_longer_alone(self: &Arc<Self>) {
        trace!("super seeding: there is another whole copy, off");
        if self.shared.super_seeding.swap(false, Ordering::SeqCst) {
            self.on_super_seeding_changed(false);
        }
    }

    /// Super seeding was switched on or off for this live torrent.
    pub(crate) fn on_super_seeding_changed(self: &Arc<Self>, on: bool) {
        let live_peers: Vec<PeerHandle> = self
            .peers
            .states
            .iter()
            .filter(|e| e.value().get_live().is_some())
            .map(|e| *e.key())
            .collect();
        for addr in live_peers {
            if on {
                // Peers that already have our bitfield know everything; only those without it
                // (connected during an earlier spell of super seeding) get offers.
                self.superseed_offer_next(addr);
            } else {
                self.superseed_tell_everything(addr);
            }
        }
    }

    /// Tells `addr` about every piece it has not heard of. From then on it is like any other peer.
    fn superseed_tell_everything(&self, addr: PeerHandle) {
        let have: Vec<u32> = {
            let g = self.lock_read("superseed_tell");
            let Ok(chunks) = g.get_chunks() else {
                return;
            };
            let total = self.lengths.total_pieces() as usize;
            chunks
                .get_have_pieces()
                .as_slice()
                .iter_ones()
                .filter(|&i| i < total)
                .filter_map(|i| u32::try_from(i).ok())
                .collect()
        };
        let msgs = self
            .peers
            .with_live_mut(addr, "superseed_tell", |live| {
                live.superseed_offer = None;
                if !std::mem::take(&mut live.superseed_hidden) {
                    return None;
                }
                let unknown: Vec<u32> = have
                    .into_iter()
                    .filter(|p| !live.superseed_announced.contains(p))
                    .filter(|&p| !live.bitfield.get(p as usize).is_some_and(|b| *b))
                    .collect();
                live.superseed_announced.clear();
                Some((live.tx.clone(), unknown))
            })
            .flatten();
        if let Some((tx, unknown)) = msgs {
            for piece in unknown {
                if tx
                    .send(WriterRequest::Message(Message::Have(piece)))
                    .is_err()
                {
                    break;
                }
            }
        }
    }
}

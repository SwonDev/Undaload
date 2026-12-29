//! Undaload: BEP 55 in a torrent: who asks for an introduction, who makes it and who is called.
//! What it is for and its limits, in `crate::introductions`.
//!
//! 1. Somebody we talk to over uTP tells us of a peer (PEX) that takes introductions. Calling it
//!    fails: we ask the one who told us ([`TorrentStateLive::ask_to_be_introduced`]).
//! 2. That one tells both of us to call each other ([`PeerHandler::introduce`]), each at the
//!    address it sees the other at.
//! 3. We both call ([`TorrentStateLive::call_introduced`]). If both calls get through, one of the
//!    connections is let go (`Peer::gives_way`).

use peer_binary_protocol::extended::{
    ut_holepunch::{HolepunchError, HolepunchKind, UtHolepunch},
    ut_pex::{PEX_HOLEPUNCH, PEX_UTP},
};

use super::*;
use crate::{Session, introductions::Introductions};

/// Connections made over uTP to those who can introduce us, in each torrent.
pub(super) const INTRODUCERS: usize = 3;
/// The same with those that turn out not to: they are as good as any other to download from, so they
/// stay, but over uTP, and there cannot be many.
pub(super) const UTP_LINKS: usize = 6;
/// How many of those who told us of a peer are remembered.
const REMEMBERED: usize = 4;

/// What was known of a peer before we were introduced to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Before {
    /// Nothing: it is forgotten if it does not answer.
    Unknown,
    /// We wanted nothing of it.
    Idle,
    /// A call to it had failed and there was going to be another.
    Waiting,
    /// It was being called, or was about to be.
    Calling,
}

/// What a peer called over uTP so that it introduces us holds.
pub(super) struct IntroducerPlace {
    /// As long as it can introduce us.
    introducer: Option<OwnedSemaphorePermit>,
    /// As long as it is connected.
    _link: OwnedSemaphorePermit,
}

impl TorrentStateLive {
    /// The introductions of the session, if this torrent may have them.
    fn introductions(&self) -> Option<(Arc<Session>, Arc<Introductions>)> {
        if self.metadata.info.info().private {
            return None;
        }
        let session = self.shared.session.upgrade()?;
        let introductions = session.introductions.clone()?;
        session
            .peer_net_for(self.shared.trackers.read().iter())
            .ip()
            .then_some((session, introductions))
    }

    /// The port we are told to be called at.
    pub(super) fn listening_port(&self) -> Option<u32> {
        self.shared.session.upgrade()?.announce_port.map(u32::from)
    }

    /// A place to call `addr` over uTP, so that it can introduce us. Only while nobody can call us:
    /// they take away from the speed of TCP.
    pub(super) fn introducer_place(&self, addr: SocketAddr) -> Option<IntroducerPlace> {
        let useless = self
            .peers
            .with_peer(addr, |p| p.cannot_introduce)
            .unwrap_or(false);
        if useless || crate::i2p::is_i2p_addr(&addr) || self.introductions()?.1.reachable() {
            return None;
        }
        Some(IntroducerPlace {
            introducer: Some(self.introducer_places.clone().try_acquire_owned().ok()?),
            _link: self.utp_links.clone().try_acquire_owned().ok()?,
        })
    }

    /// Undaload: whom to tell `this_peer` of, and what of each. To those we called, the ones that
    /// called us over uTP and can be introduced are added, at the address they are seen at.
    pub(super) fn peers_to_tell(&self, this_peer: SocketAddr) -> HashMap<SocketAddr, u8> {
        let mut peers: HashMap<SocketAddr, u8> = self
            .peers
            .live_outgoing_peers
            .read()
            .iter()
            .map(|a| (*a, 0))
            .collect();
        if let Some((session, _)) = self.introductions() {
            for peer in &self.peers.states {
                // The address of one in our network means nothing outside.
                if peer.get_live().is_some_and(|live| live.can_be_introduced())
                    && !session.local_peers.is_refused(peer.key().ip())
                {
                    peers.insert(*peer.key(), PEX_UTP | PEX_HOLEPUNCH);
                }
            }
        }
        peers.remove(&this_peer);
        peers
    }

    /// `addr` did not answer. If somebody we talk to told us of it, that one is asked.
    pub(super) fn ask_to_be_introduced(&self, addr: SocketAddr) {
        let Some((_, introductions)) = self.introductions() else {
            return;
        };
        let told_by = self
            .peers
            .with_peer(addr, |p| p.introducers.clone())
            .unwrap_or_default();
        let introducer = told_by.iter().rev().find_map(|by| {
            self.peers
                .with_live(*by, |live| {
                    live.can_be_introduced().then(|| (*by, live.tx.clone()))
                })
                .flatten()
        });
        if let Some((by, tx)) = introducer
            && introductions.may_ask(by.ip(), addr)
        {
            debug!(?addr, ?by, "asking to be introduced");
            let _ = tx.send(WriterRequest::UtHolepunch(UtHolepunch {
                kind: HolepunchKind::Rendezvous,
                addr,
            }));
        }
    }

    /// `by` says that `addr` is calling us: calls it too, now or never. Anybody can say so of any
    /// address, so it goes through all that any other address does, and more.
    fn call_introduced(self: &Arc<Self>, by: SocketAddr, addr: SocketAddr) {
        let Some((session, introductions)) = self.introductions() else {
            return;
        };
        let refused = session.local_peers.is_refused(addr.ip())
            || session.is_blocked(addr.ip())
            || session.allowlist.as_ref().is_some_and(|l| !l.has(addr.ip()))
            || session.ipv4_only && addr.is_ipv6();
        // With "seeding outgoing connections" off others can still come in, and this is how this one
        // does.
        let not_wanted =
            self.is_finished_and_no_active_streams() && self.shared.options.disable_upload();
        if refused || not_wanted || self.talks_to(addr) {
            debug!(?addr, ?by, "introduced, not calling it");
            return;
        }
        let permit = match (
            self.peer_semaphore.clone().try_acquire_owned(),
            session
                .peer_semaphore
                .clone()
                .map(|s| s.try_acquire_owned())
                .transpose(),
        ) {
            (Ok(torrent), Ok(session)) => PeerPermit {
                _torrent: torrent,
                _session: session,
            },
            // By the time there was a place it would have stopped calling.
            _ => return,
        };
        let Some(calling) = introductions.call(by.ip(), addr) else {
            debug!(?addr, ?by, "introduced to too many, not calling it");
            return;
        };
        let known = self.peers.add_if_not_seen(addr).is_none();
        let begun = self
            .peers
            .with_peer_mut(addr, "introduced", |p| p.introduced_call(&self.peers))
            .flatten();
        let Some((outgoing, before)) = begun else {
            return;
        };
        let before = if known { before } else { Before::Unknown };
        debug!(?addr, ?by, "introduced, calling it");
        let state = self.clone();
        self.spawn(
            debug_span!(parent: self.shared.span.clone(), "manage_introduced_peer", peer = ?addr),
            format!("[{}][addr={addr}]manage_introduced_peer", self.shared.id),
            aframe!(state.manage_outgoing_peer(
                addr,
                permit,
                outgoing,
                Why::Introduced(before, calling),
            )),
        );
    }

    /// Whether we talk to the peer at `addr`, maybe through another address.
    fn talks_to(&self, addr: SocketAddr) -> bool {
        self.peers.with_live(addr, |_| ()).is_some()
            || self
                .peers
                .states
                .iter()
                .any(|p| p.outgoing_address == Some(addr) && p.get_live().is_some())
    }

    /// Whether we talk to the peer with this ID through another address than `addr`.
    pub(super) fn talks_to_id(&self, id: Id20, addr: SocketAddr) -> bool {
        self.peers
            .states
            .iter()
            .any(|p| *p.key() != addr && p.get_live().is_some_and(|l| l.peer_id == id))
    }
}

impl PeerHandler {
    pub(super) fn introductions_on(&self) -> bool {
        !crate::i2p::is_i2p_addr(&self.addr) && self.state.introductions().is_some()
    }

    /// The peer said whether it takes introductions.
    pub(super) fn on_holepunch_support(&self, supported: bool) {
        let supported = supported && self.introductions_on();
        self.state
            .peers
            .with_live_mut(self.addr, "holepunch support", |live| {
                live.holepunch = supported;
            });
        if !supported && let Some(place) = self.introducer_place.lock().as_mut() {
            place.introducer = None;
            self.state
                .peers
                .with_peer_mut(self.addr, "cannot introduce", |p| p.cannot_introduce = true);
        }
    }

    /// This peer told us of `addr` and says that it can be introduced.
    pub(super) fn told_of(&self, addr: SocketAddr, flags: u8) {
        if flags & PEX_HOLEPUNCH == 0 || !self.can_be_introduced() {
            return;
        }
        self.state.peers.with_peer_mut(addr, "told_of", |p| {
            p.introducers.retain(|a| *a != self.addr);
            p.introducers.push(self.addr);
            if p.introducers.len() > REMEMBERED {
                p.introducers.remove(0);
            }
        });
    }

    fn can_be_introduced(&self) -> bool {
        self.state
            .peers
            .with_live(self.addr, |live| live.can_be_introduced())
            .unwrap_or(false)
    }

    pub(super) fn on_holepunch(&self, msg: UtHolepunch) {
        // From one that did not say it takes them, nothing (BEP 55).
        if !self
            .state
            .peers
            .with_live(self.addr, |live| live.holepunch)
            .unwrap_or(false)
        {
            debug!(?msg, "introductions: from a peer that does not take them");
            return;
        }
        match msg.kind {
            HolepunchKind::Rendezvous => self.introduce(msg.addr),
            HolepunchKind::Connect => self.state.call_introduced(self.addr, msg.addr),
            HolepunchKind::Error(e) => debug!(addr = ?msg.addr, "not introduced: {e:?}"),
        }
    }

    /// This peer wants to be introduced to the one at `target`. Nothing goes out but to the two of
    /// them, over the connections they have with us.
    fn introduce(&self, target: SocketAddr) {
        let Some((session, introductions)) = self.state.introductions() else {
            return;
        };
        if !introductions.may_be_asked(self.addr.ip()) {
            debug!("introductions: asked too often, ignoring it");
            return;
        }
        let tell = |tx: &PeerTx, kind, addr| {
            let _ = tx.send(WriterRequest::UtHolepunch(UtHolepunch { kind, addr }));
        };
        let refuse = |e| tell(&self.tx, HolepunchKind::Error(e), target);

        if target == self.addr {
            return refuse(HolepunchError::NoSelf);
        }
        let at_home = |a: SocketAddr| session.local_peers.is_refused(a.ip());
        if at_home(target) || at_home(self.addr) {
            return refuse(HolepunchError::NoSuchPeer);
        }
        let live = self
            .state
            .peers
            .with_live(target, |live| (live.can_be_introduced(), live.tx.clone()));
        match live {
            None => refuse(HolepunchError::NotConnected),
            // Over TCP we do not know where it can be called at, nor this one.
            Some((false, _)) => refuse(HolepunchError::NoSupport),
            Some(_) if !self.can_be_introduced() => refuse(HolepunchError::NoSupport),
            Some((true, tx)) => {
                if introductions.may_introduce_to(target.ip()) {
                    debug!(one = ?self.addr, other = ?target, "introducing them");
                    tell(&self.tx, HolepunchKind::Connect, target);
                    tell(&tx, HolepunchKind::Connect, self.addr);
                }
            }
        }
    }
}

//! Undaload: peers at the addresses the program refuses (the user's own computer and network) are
//! only talked to if they were found right there, by local service discovery. A tracker, the DHT,
//! another peer or a magnet link can name any address: `192.168.1.1:80` would make the program
//! connect to the user's router.

use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
};

use parking_lot::RwLock;

use crate::RefusedIp;

/// Anyone on the network can announce any number of times. More than enough for a home.
const MAX_FOUND: usize = 1024;

#[derive(Debug, Default)]
pub(crate) struct LocalPeers {
    refused: Option<RefusedIp>,
    found: RwLock<HashSet<SocketAddr>>,
}

fn plain(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

impl LocalPeers {
    pub(crate) fn new(refused: Option<RefusedIp>) -> Self {
        Self {
            refused,
            found: Default::default(),
        }
    }

    /// Local service discovery heard from this peer: the address is the sender's.
    pub(crate) fn note(&self, addr: SocketAddr) {
        let addr = plain(addr);
        // Another program of this same computer is not another computer of the network.
        if self.refused.is_none() || addr.ip().is_loopback() {
            return;
        }
        let mut found = self.found.write();
        if found.len() < MAX_FOUND {
            found.insert(addr);
        }
    }

    /// Whether it is an address of the user's own computer or network, found there or not.
    pub(crate) fn is_refused(&self, ip: IpAddr) -> bool {
        // An I2P peer's stand-in is no IP address.
        !crate::i2p::is_i2p_ip(&ip) && self.refused.is_some_and(|refused| refused(ip.to_canonical()))
    }

    /// Whether not to call this peer. The port counts: somebody else can name another service of
    /// the same computer.
    pub(crate) fn refuses(&self, addr: SocketAddr) -> bool {
        self.is_refused(addr.ip()) && !self.found.read().contains(&plain(addr))
    }

    /// Whether not to answer a call from this address, which comes from any port.
    pub(crate) fn refuses_incoming(&self, ip: IpAddr) -> bool {
        self.is_refused(ip) && {
            let ip = ip.to_canonical();
            !self.found.read().iter().any(|a| a.ip() == ip)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(ip) => ip.is_private() || ip.is_loopback(),
            IpAddr::V6(ip) => ip.is_loopback(),
        }
    }

    #[test]
    fn only_what_was_found_here_is_let_through() {
        let addr = |a: &str| a.parse::<SocketAddr>().unwrap();
        let peers = LocalPeers::new(Some(home));
        assert!(!peers.refuses(addr("203.0.113.5:6881")));
        assert!(peers.refuses(addr("192.168.1.5:6881")));
        assert!(peers.refuses(addr("[::ffff:192.168.1.5]:6881")));
        assert!(peers.refuses_incoming(addr("192.168.1.5:50000").ip()));

        peers.note(addr("[::ffff:192.168.1.5]:6881"));
        assert!(!peers.refuses(addr("192.168.1.5:6881")));
        assert!(peers.refuses(addr("192.168.1.5:80")), "another service");
        assert!(!peers.refuses_incoming(addr("192.168.1.5:50000").ip()));
        assert!(peers.refuses_incoming(addr("192.168.1.6:50000").ip()));

        peers.note(addr("127.0.0.1:631"));
        assert!(peers.refuses(addr("127.0.0.1:631")));
        assert!(!LocalPeers::default().refuses(addr("127.0.0.1:631")));
    }
}

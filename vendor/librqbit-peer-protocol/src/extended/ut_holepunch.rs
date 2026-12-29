//! Undaload: BEP 55. Two peers that nobody can call are introduced by a third one that talks to
//! both. The body is binary, unlike that of the other extended messages.

use std::net::{IpAddr, SocketAddr};

use crate::DoubleBufHelper;

const RENDEZVOUS: u8 = 0;
const CONNECT: u8 = 1;
const ERROR: u8 = 2;

/// The longest: IPv6 with the error code.
pub const MAX_LEN: usize = 2 + 16 + 2 + 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolepunchKind {
    /// Introduce me to this peer.
    Rendezvous,
    /// Call this peer now, over uTP: it is calling you.
    Connect,
    /// The introduction asked for cannot be made.
    Error(HolepunchError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolepunchError {
    NoSuchPeer,
    NotConnected,
    NoSupport,
    NoSelf,
    Other(u32),
}

impl HolepunchError {
    fn code(self) -> u32 {
        match self {
            Self::NoSuchPeer => 1,
            Self::NotConnected => 2,
            Self::NoSupport => 3,
            Self::NoSelf => 4,
            Self::Other(code) => code,
        }
    }

    fn from_code(code: u32) -> Self {
        match code {
            1 => Self::NoSuchPeer,
            2 => Self::NotConnected,
            3 => Self::NoSupport,
            4 => Self::NoSelf,
            code => Self::Other(code),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtHolepunch {
    pub kind: HolepunchKind,
    pub addr: SocketAddr,
}

impl UtHolepunch {
    /// Always with the error code, zero when there is none: libtorrent takes it with or without,
    /// others only with it.
    pub fn serialize(&self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        let (kind, code) = match self.kind {
            HolepunchKind::Rendezvous => (RENDEZVOUS, 0),
            HolepunchKind::Connect => (CONNECT, 0),
            HolepunchKind::Error(e) => (ERROR, e.code()),
        };
        // An IPv4 address seen through an IPv6 socket is an IPv4 address.
        match self.addr.ip().to_canonical() {
            IpAddr::V4(ip) => {
                out.write_all(&[kind, 0])?;
                out.write_all(&ip.octets())?;
            }
            IpAddr::V6(ip) => {
                out.write_all(&[kind, 1])?;
                out.write_all(&ip.octets())?;
            }
        }
        out.write_all(&self.addr.port().to_be_bytes())?;
        out.write_all(&code.to_be_bytes())
    }

    /// None if it is not one of the known ones.
    pub fn deserialize(mut buf: DoubleBufHelper<'_>) -> Option<Self> {
        let mut bytes = [0u8; MAX_LEN];
        let len = buf.len();
        if len > MAX_LEN {
            return None;
        }
        for b in &mut bytes[..len] {
            *b = buf.read_u8()?;
        }
        let (kind, rest) = bytes[..len].split_first()?;
        let (family, rest) = rest.split_first()?;
        let (ip, rest): (IpAddr, _) = match family {
            0 => rest.split_first_chunk::<4>().map(|(ip, r)| ((*ip).into(), r))?,
            1 => rest.split_first_chunk::<16>().map(|(ip, r)| ((*ip).into(), r))?,
            _ => return None,
        };
        let (port, rest) = rest.split_first_chunk::<2>()?;
        let code = match rest {
            [] => None,
            &[a, b, c, d] => Some(u32::from_be_bytes([a, b, c, d])),
            _ => return None,
        };
        let kind = match *kind {
            RENDEZVOUS => HolepunchKind::Rendezvous,
            CONNECT => HolepunchKind::Connect,
            ERROR => HolepunchKind::Error(HolepunchError::from_code(code?)),
            _ => return None,
        };
        Some(Self {
            kind,
            addr: SocketAddr::new(ip.to_canonical(), u16::from_be_bytes(*port)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Option<UtHolepunch> {
        let whole = UtHolepunch::deserialize(DoubleBufHelper::new(bytes, &[]));
        for i in 0..=bytes.len() {
            let (a, b) = bytes.split_at(i);
            assert_eq!(UtHolepunch::deserialize(DoubleBufHelper::new(a, b)), whole);
        }
        whole
    }

    #[test]
    fn what_is_written_is_read_back() {
        for addr in ["203.0.113.7:6881", "[2001:db8::7]:51413"] {
            for kind in [
                HolepunchKind::Rendezvous,
                HolepunchKind::Connect,
                HolepunchKind::Error(HolepunchError::NotConnected),
                HolepunchKind::Error(HolepunchError::Other(77)),
            ] {
                let msg = UtHolepunch {
                    kind,
                    addr: addr.parse().unwrap(),
                };
                let mut out = Vec::new();
                msg.serialize(&mut out).unwrap();
                assert_eq!(out.len(), if msg.addr.is_ipv4() { 12 } else { 24 });
                assert_eq!(read(&out), Some(msg));
            }
        }
    }

    #[test]
    fn as_the_bep_writes_it() {
        // Without the code: libtorrent.
        let short = [0, 0, 203, 0, 113, 7, 0x1a, 0xe1];
        let msg = read(&short).unwrap();
        assert_eq!(msg.kind, HolepunchKind::Rendezvous);
        assert_eq!(msg.addr, "203.0.113.7:6881".parse().unwrap());
        // An IPv4 address inside an IPv6 one is no way around the checks of IPv4.
        let mut mapped = vec![1, 1];
        mapped.extend("::ffff:192.168.1.1".parse::<std::net::Ipv6Addr>().unwrap().octets());
        mapped.extend([0, 80]);
        assert_eq!(read(&mapped).unwrap().addr, "192.168.1.1:80".parse().unwrap());
    }

    #[test]
    fn anything_else_is_nothing() {
        let good = [1, 0, 203, 0, 113, 7, 0x1a, 0xe1, 0, 0, 0, 0];
        for len in (0..good.len()).filter(|l| *l != 8) {
            assert_eq!(read(&good[..len]), None, "{len}");
        }
        let with = |i: usize, b: u8| {
            let mut m = good;
            m[i] = b;
            read(&m)
        };
        assert_eq!(with(0, 3), None);
        assert_eq!(with(1, 2), None);
        // An error without its code.
        assert_eq!(read(&[2, 0, 203, 0, 113, 7, 0x1a, 0xe1]), None);
        assert_eq!(read(&[0; MAX_LEN + 1]), None);
    }
}

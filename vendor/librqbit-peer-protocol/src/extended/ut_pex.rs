use std::net::{SocketAddr, SocketAddrV4, SocketAddrV6};

use buffers::{ByteBuf, ByteBufOwned, ByteBufT};
use librqbit_core::compact_ip::{
    CompactListInBuffer, CompactListInBufferOwned, CompactSerialize, CompactSerializeFixedLen,
};
use serde_derive::{Deserialize, Serialize};

/// Undaload: what is told of an address (BEP 11, and BEP 55 for the second).
pub const PEX_UTP: u8 = 0x04;
pub const PEX_HOLEPUNCH: u8 = 0x08;

pub struct PexPeerInfo {
    pub flags: u8,
    pub addr: SocketAddr,
}

impl core::fmt::Debug for PexPeerInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.addr)?;
        if self.flags != 0 {
            write!(f, ";flags={}", self.flags)?;
        }
        Ok(())
    }
}

#[derive(Eq, PartialEq)]
struct Flags(u8);

impl CompactSerialize for Flags {
    type Slice = [u8; 1];

    fn expecting() -> &'static str {
        "1 byte"
    }

    fn as_slice(&self) -> [u8; 1] {
        [self.0]
    }

    fn from_slice(buf: &[u8]) -> Option<Self> {
        Some(Flags(*buf.first()?))
    }
}

impl CompactSerializeFixedLen for Flags {
    fn fixed_len() -> usize {
        1
    }
}

#[derive(Serialize, Default, Deserialize, Eq, PartialEq)]
pub struct UtPex<B: ByteBufT> {
    #[serde(skip_serializing_if = "Option::is_none")]
    added: Option<CompactListInBuffer<B, SocketAddrV4>>,
    #[serde(rename = "added.f")]
    #[serde(skip_serializing_if = "Option::is_none")]
    added_f: Option<CompactListInBuffer<B, Flags>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added6: Option<CompactListInBuffer<B, SocketAddrV6>>,
    #[serde(rename = "added6.f")]
    #[serde(skip_serializing_if = "Option::is_none")]
    added6_f: Option<CompactListInBuffer<B, Flags>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dropped: Option<CompactListInBuffer<B, SocketAddrV4>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dropped6: Option<CompactListInBuffer<B, SocketAddrV6>>,
}

struct IterDebug<I>(I);
impl<I> core::fmt::Debug for IterDebug<I>
where
    I: Iterator<Item = PexPeerInfo> + Clone,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.0.clone()).finish()
    }
}

impl<ByteBuf: ByteBufT> core::fmt::Debug for UtPex<ByteBuf> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UtPex")
            .field("added", &IterDebug(self.as_borrowed().added_peers()))
            .field("dropped", &IterDebug(self.as_borrowed().dropped_peers()))
            .finish()
    }
}

impl<B: ByteBufT> UtPex<B> {
    pub fn as_borrowed(&self) -> UtPex<ByteBuf<'_>> {
        UtPex {
            added: self.added.as_ref().map(CompactListInBuffer::as_borrowed),
            added_f: self.added_f.as_ref().map(CompactListInBuffer::as_borrowed),
            added6: self.added6.as_ref().map(CompactListInBuffer::as_borrowed),
            added6_f: self.added6_f.as_ref().map(CompactListInBuffer::as_borrowed),
            dropped: self.dropped.as_ref().map(CompactListInBuffer::as_borrowed),
            dropped6: self.dropped6.as_ref().map(CompactListInBuffer::as_borrowed),
        }
    }
}

impl<'a> UtPex<ByteBuf<'a>> {
    fn added_peers_inner<T: CompactSerialize + CompactSerializeFixedLen + Into<SocketAddr>>(
        &self,
        buf: &Option<CompactListInBuffer<ByteBuf<'a>, T>>,
        flags: &Option<CompactListInBuffer<ByteBuf<'a>, Flags>>,
    ) -> impl Iterator<Item = PexPeerInfo> + Clone {
        buf.iter()
            .flat_map(|l| l.iter())
            .enumerate()
            .map(|(idx, ip)| PexPeerInfo {
                flags: flags
                    .as_ref()
                    .and_then(|f| f.get(idx).map(|f| f.0))
                    .unwrap_or(0),
                addr: ip.into(),
            })
    }

    pub fn added_peers(&self) -> impl Iterator<Item = PexPeerInfo> + Clone {
        self.added_peers_inner(&self.added, &self.added_f)
            .chain(self.added_peers_inner(&self.added6, &self.added6_f))
    }

    pub fn dropped_peers(&self) -> impl Iterator<Item = PexPeerInfo> + Clone {
        self.added_peers_inner(&self.dropped, &None)
            .chain(self.added_peers_inner(&self.dropped6, &None))
    }
}

impl UtPex<ByteBufOwned> {
    /// Undaload: the ones added come with their flags (`PEX_*`).
    pub fn from_addrs(
        added: impl Iterator<Item = (SocketAddr, u8)> + Clone,
        closed: impl Iterator<Item = SocketAddr> + Clone,
    ) -> Self {
        fn list<T>(items: impl Iterator<Item = T>) -> Option<CompactListInBufferOwned<T>>
        where
            T: CompactSerialize + CompactSerializeFixedLen,
        {
            let list = CompactListInBufferOwned::new_from_iter(items);
            if list.is_empty() { None } else { Some(list) }
        }
        fn v4(addr: SocketAddr) -> Option<SocketAddrV4> {
            match addr {
                SocketAddr::V4(a) => Some(a),
                SocketAddr::V6(_) => None,
            }
        }
        fn v6(addr: SocketAddr) -> Option<SocketAddrV6> {
            match addr {
                SocketAddr::V4(_) => None,
                SocketAddr::V6(a) => Some(a),
            }
        }

        Self {
            added: list(added.clone().filter_map(|(a, _)| v4(a))),
            added_f: list(added.clone().filter_map(|(a, f)| v4(a).map(|_| Flags(f)))),
            added6: list(added.clone().filter_map(|(a, _)| v6(a))),
            added6_f: list(added.filter_map(|(a, f)| v6(a).map(|_| Flags(f)))),
            dropped: list(closed.clone().filter_map(v4)),
            dropped6: list(closed.filter_map(v6)),
        }
    }
}

#[cfg(test)]
mod tests {
    use bencode::{bencode_serialize_to_writer, from_bytes};
    use buffers::ByteBuf;

    use super::*;

    fn decode_hex(s: &str) -> Vec<u8> {
        assert!(s.len().is_multiple_of(2));
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn test_pex_deserialization() {
        let msg = "64353a616464656431323ab99f9d14b56797f969861090373a61646465642e66323a0c00363a616464656436303a383a6164646564362e66303a373a64726f70706564303a383a64726f7070656436303a65";
        let bytes = decode_hex(msg);
        let pex = from_bytes::<UtPex<ByteBuf>>(&bytes).unwrap();
        let addrs: Vec<_> = pex.added_peers().collect();
        assert_eq!(2, addrs.len());
        assert_eq!(
            "185.159.157.20:46439".parse::<SocketAddr>().unwrap(),
            addrs[0].addr
        );
        assert_eq!(12, addrs[0].flags);
        assert_eq!(
            "151.249.105.134:4240".parse::<SocketAddr>().unwrap(),
            addrs[1].addr
        );
        assert_eq!(0, addrs[1].flags);
    }

    #[test]
    fn test_pex_roundtrip() {
        let a1 = "185.159.157.20:46439".parse::<SocketAddr>().unwrap();
        let a2 = "151.249.105.134:4240".parse::<SocketAddr>().unwrap();
        //IPV6
        let aa1 = "[5be8:dde9:7f0b:d5a7:bd01:b3be:9c69:573b]:46439"
            .parse::<SocketAddr>()
            .unwrap();
        let aa2 = "[f16c:f7ec:cfa2:e1c5:9a3c:cb08:801f:36b8]:4240"
            .parse::<SocketAddr>()
            .unwrap();

        let addrs = [a1, aa1, a2, aa2];
        let flags = [0, PEX_UTP, PEX_UTP | PEX_HOLEPUNCH, PEX_HOLEPUNCH];
        let pex = UtPex::from_addrs(
            addrs.iter().copied().zip(flags),
            addrs.iter().copied(),
        );
        let pex = pex.as_borrowed();
        let mut bytes = Vec::new();
        bencode_serialize_to_writer(&pex, &mut bytes).unwrap();
        let pex2 = from_bytes::<UtPex<ByteBuf>>(&bytes).unwrap();
        assert_eq!(4, pex2.added_peers().count());
        assert_eq!(pex.added_peers().count(), pex2.added_peers().count());
        let addrs2: Vec<_> = pex2.added_peers().collect();
        assert_eq!(a1, addrs2[0].addr);
        assert_eq!(a2, addrs2[1].addr);
        assert_eq!(aa1, addrs2[2].addr);
        assert_eq!(aa2, addrs2[3].addr);
        // IPv4 first, each with what was told of it.
        let told: Vec<_> = addrs2.iter().map(|p| p.flags).collect();
        assert_eq!(told, [flags[0], flags[2], flags[1], flags[3]]);
        let addrs2: Vec<_> = pex2.dropped_peers().collect();
        assert_eq!(a1, addrs2[0].addr);
        assert_eq!(a2, addrs2[1].addr);
        assert_eq!(aa1, addrs2[2].addr);
        assert_eq!(aa2, addrs2[3].addr);
    }
}

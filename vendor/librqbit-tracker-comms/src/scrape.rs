//! Undaload: how many people a tracker knows of some torrents, without joining any of them (BEP 48,
//! and the scrape of BEP 15).

use std::collections::HashMap;

use anyhow::{Context, bail};
use bencode::{BencodeValue, dyn_from_bytes};
use buffers::ByteBuf;
use librqbit_core::hash_id::Id20;
use url::Url;

use crate::net::TrackerNet;
use crate::tracker_comms::{UdpTrackerResolveResult, udp_tracker_to_socket_addrs};
use crate::tracker_comms_udp::UdpTrackerClient;

/// How many torrents go in one question over UDP; it has to fit in one packet. Over HTTP, in one address.
const AT_ONCE_UDP: usize = 50;
const AT_ONCE_HTTP: usize = 20;

/// What one tracker says of one torrent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scraped {
    pub seeders: u32,
    pub leechers: u32,
}

/// Where a tracker answers scrapes over HTTP: its last segment starts with `announce`, and that word is
/// changed. The others do not take them.
fn scrape_url(announce: &Url) -> Option<Url> {
    let (before, last) = announce.path().rsplit_once('/')?;
    let rest = last.strip_prefix("announce")?;
    let mut url = announce.clone();
    url.set_path(&format!("{before}/scrape{rest}"));
    Some(url)
}

fn with_hashes(url: &Url, hashes: &[Id20]) -> Url {
    let mut query = url.query().map(str::to_owned).unwrap_or_default();
    for hash in hashes {
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str("info_hash=");
        query.push_str(&urlencoding::encode_binary(&hash.0));
    }
    let mut url = url.clone();
    url.set_query(Some(&query));
    url
}

fn read_http(body: &[u8]) -> anyhow::Result<HashMap<Id20, Scraped>> {
    let answer = dyn_from_bytes::<ByteBuf<'_>>(body).map_err(|e| e.into_kind())?;
    let BencodeValue::Dict(answer) = answer else {
        bail!("the answer is not a dictionary");
    };
    let Some(BencodeValue::Dict(files)) = answer.get(&ByteBuf(b"files")) else {
        bail!("the tracker does not take scrapes");
    };
    let number = |of: &BencodeValue<ByteBuf<'_>>, key: &'static [u8]| match of {
        BencodeValue::Dict(d) => match d.get(&ByteBuf(key)) {
            Some(BencodeValue::Integer(n)) => u32::try_from((*n).max(0)).unwrap_or(u32::MAX),
            _ => 0,
        },
        _ => 0,
    };
    Ok(files
        .iter()
        .filter_map(|(hash, of)| {
            let hash = Id20::from_bytes(hash.0).ok()?;
            let said = Scraped {
                seeders: number(of, b"complete"),
                leechers: number(of, b"incomplete"),
            };
            Some((hash, said))
        })
        .collect())
}

async fn over_http(
    announce: &Url,
    hashes: &[Id20],
    net: &dyn TrackerNet,
) -> anyhow::Result<HashMap<Id20, Scraped>> {
    let url = scrape_url(announce).context("the tracker does not take scrapes")?;
    let mut all = HashMap::new();
    for some in hashes.chunks(AT_ONCE_HTTP) {
        let answer = net.http_get(with_hashes(&url, some)).await?;
        if !(200..300).contains(&answer.status) {
            bail!("tracker responded with HTTP {}", answer.status);
        }
        let mut said = read_http(&answer.body)?;
        // One that leaves it out does not know it, and that is an answer too.
        all.extend(
            some.iter()
                .map(|h| (*h, said.remove(h).unwrap_or_default())),
        );
    }
    Ok(all)
}

async fn over_udp(
    announce: &Url,
    hashes: &[Id20],
    net: &dyn TrackerNet,
    client: &UdpTrackerClient,
) -> anyhow::Result<HashMap<Id20, Scraped>> {
    let host = announce.host().context("missing host")?;
    let port = announce.port().context("missing port")?;
    let addr = match udp_tracker_to_socket_addrs(host, port, net).await? {
        UdpTrackerResolveResult::One(addr) => addr,
        UdpTrackerResolveResult::Two(v4, v6) => {
            if client.can_send_to(&v4.into()) {
                v4.into()
            } else {
                v6.into()
            }
        }
    };
    if !client.can_send_to(&addr) {
        bail!("the tracker at {addr} is unreachable from here");
    }
    let mut all = HashMap::new();
    for some in hashes.chunks(AT_ONCE_UDP) {
        let said = client.scrape(addr, some).await?;
        all.extend(some.iter().copied().zip(said));
    }
    Ok(all)
}

/// Asks one tracker how many people it knows of each of `hashes`. `announce` is its usual address.
pub async fn scrape(
    announce: &Url,
    hashes: &[Id20],
    net: &dyn TrackerNet,
    client: &UdpTrackerClient,
) -> anyhow::Result<HashMap<Id20, Scraped>> {
    match announce.scheme() {
        "http" | "https" => over_http(announce, hashes, net).await,
        "udp" => over_udp(announce, hashes, net, client).await,
        other => bail!("unsupported tracker scheme {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scrape_address_comes_from_the_announce_one() {
        let of = |u: &str| scrape_url(&u.parse().unwrap()).map(String::from);
        assert_eq!(
            of("https://a.example/x/announce.php?k=1").as_deref(),
            Some("https://a.example/x/scrape.php?k=1")
        );
        assert_eq!(
            of("http://a.example:80/announce").as_deref(),
            Some("http://a.example/scrape")
        );
        assert_eq!(of("http://a.example/a"), None);
        let url = with_hashes(
            &"http://a.example/scrape?k=1".parse().unwrap(),
            &[Id20::new([0xff; 20])],
        );
        assert_eq!(
            url.query(),
            Some(format!("k=1&info_hash={}", "%FF".repeat(20)).as_str())
        );
    }

    #[test]
    fn an_answer_over_http_is_read_and_nonsense_is_not() {
        let mut body = b"d5:filesd20:".to_vec();
        body.extend([7; 20]);
        body.extend(b"d8:completei18e10:downloadedi5e10:incompletei-3eeee");
        let said = read_http(&body).unwrap();
        assert_eq!(
            said[&Id20::new([7; 20])],
            Scraped {
                seeders: 18,
                leechers: 0
            }
        );
        assert!(read_http(b"d14:failure reason2:noe").is_err());
        assert!(read_http(b"<html>").is_err());
        assert!(read_http(b"").is_err());
    }
}

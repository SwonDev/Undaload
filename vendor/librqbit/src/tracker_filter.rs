//! Undaload: trackers named by a torrent never reach the addresses the program refuses (the
//! user's own computer and network). Whoever made the torrent chooses them: `http://192.168.1.1/…`
//! would make a request inside the user's network.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use futures::future::BoxFuture;
use tracker_comms::{HttpResponse, TrackerNet};
use url::Url;

/// Whether an address is refused.
pub type RefusedIp = fn(IpAddr) -> bool;

/// The refused address the URL names as it is. Names are looked up later.
fn literal(url: &Url) -> Option<IpAddr> {
    // `udp://` is not a "special" scheme for `url`: its IPv4 hosts come as names.
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
        .or_else(|| match Url::parse(&format!("http://{host}/")).ok()?.host()? {
            url::Host::Ipv4(ip) => Some(ip.into()),
            url::Host::Ipv6(ip) => Some(ip.into()),
            url::Host::Domain(_) => None,
        })
}

pub(crate) fn allowed(url: &Url, refused: RefusedIp) -> bool {
    literal(url).is_none_or(|ip| !refused(ip))
}

async fn lookup(host: &str, refused: RefusedIp) -> std::io::Result<Vec<IpAddr>> {
    let ips: Vec<IpAddr> = tokio::net::lookup_host((host, 0))
        .await?
        .map(|a| a.ip())
        .filter(|ip| !refused(*ip))
        .collect();
    if ips.is_empty() {
        return Err(std::io::Error::other("the tracker's address is not public"));
    }
    Ok(ips)
}

struct Resolver(RefusedIp);

impl reqwest::dns::Resolve for Resolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let refused = self.0;
        Box::pin(async move {
            let ips = lookup(name.as_str(), refused).await?;
            Ok(Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0))) as reqwest::dns::Addrs)
        })
    }
}

/// The client for the announces: every name it connects to is checked, also after a redirect.
pub(crate) fn guard(builder: reqwest::ClientBuilder, refused: RefusedIp) -> reqwest::ClientBuilder {
    builder
        .dns_resolver(Arc::new(Resolver(refused)))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many redirects")
            } else if !allowed(attempt.url(), refused) {
                attempt.error("redirect to an address that is not public")
            } else {
                attempt.follow()
            }
        }))
}

/// The same for the names of UDP trackers.
pub(crate) struct FilteredTrackerNet {
    pub inner: Arc<dyn TrackerNet>,
    pub refused: RefusedIp,
}

impl TrackerNet for FilteredTrackerNet {
    fn http_get(&self, url: Url) -> BoxFuture<'static, anyhow::Result<HttpResponse>> {
        self.inner.http_get(url)
    }

    fn resolve(&self, host: String) -> BoxFuture<'static, anyhow::Result<Vec<IpAddr>>> {
        let refused = self.refused;
        Box::pin(async move { Ok(lookup(&host, refused).await?) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback(ip: IpAddr) -> bool {
        ip.is_loopback()
    }

    #[test]
    fn addresses_written_in_any_form_are_seen() {
        for url in [
            "http://127.0.0.1:80/a",
            "udp://127.0.0.1:80",
            "udp://[::1]:80",
            "http://2130706433/a",
            "udp://0x7f.1:80",
        ] {
            assert!(!allowed(&url.parse().unwrap(), loopback), "{url}");
        }
        for url in ["udp://tracker.example:80", "http://1.1.1.1/announce"] {
            assert!(allowed(&url.parse().unwrap(), loopback), "{url}");
        }
    }
}

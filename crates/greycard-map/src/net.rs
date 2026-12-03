//! What a map may ask the network for (§3.6): nothing, until the user
//! agrees to a provider's hosts, and then only those hosts.
//!
//! Two locks, either of which keeps a request in. The network status:
//! offline, mln-rs sends nothing and draws from its cache. And the
//! guard, a resource transform every http(s) request passes before it
//! goes out, which refuses any host not agreed to, whatever a style
//! names, so a style that names a host the card didn't (a font server,
//! a sprite host) can't reach it.

use std::sync::{Arc, Mutex, RwLock};

use mln_rs::Runtime;
use mln_rs::mln_engine::storage::network_status::{NetworkStatus, Status};
use mln_rs::mln_engine::storage::response::{Reason, ResourceError};

use crate::common::Result;

/// A map's network: whether it is online, the hosts it may ask, and the
/// requests it refused.
#[derive(Clone)]
pub struct Net {
    status: Arc<NetworkStatus>,
    hosts: Arc<RwLock<Vec<String>>>,
    refused: Arc<Mutex<Vec<String>>>,
}

impl Net {
    /// Offline, with no host agreed to.
    pub fn new() -> Net {
        let status = Arc::new(NetworkStatus::new());
        status.set(Status::Offline);
        Net {
            status,
            hosts: Arc::default(),
            refused: Arc::default(),
        }
    }

    /// A runtime whose requests go through this network.
    pub(crate) fn runtime(&self) -> Result<Runtime> {
        let runtime = Runtime::new(&mln_rs::RuntimeOptions {
            network_status: Some(Arc::clone(&self.status)),
            ..mln_rs::RuntimeOptions::default()
        })?;
        let hosts = Arc::clone(&self.hosts);
        let refused = Arc::clone(&self.refused);
        runtime
            .set_resource_transform(move |_kind, url, done| {
                let agreed = host_of(url).is_some_and(|h| {
                    hosts
                        .read()
                        .map(|hosts| hosts.iter().any(|a| a.eq_ignore_ascii_case(h)))
                        .unwrap_or(false)
                });
                if agreed {
                    done(Ok(url.to_string()));
                } else {
                    // Only the host is kept: a URL can carry a key.
                    let host = host_of(url).unwrap_or("?").to_string();
                    tracing::debug!("map: refused a request to {host}");
                    if let Ok(mut r) = refused.lock()
                        && !r.contains(&host)
                    {
                        r.push(host);
                    }
                    done(Err(ResourceError::new(
                        Reason::Other,
                        "a host the user has not agreed to",
                    )));
                }
            })?
            .wait()?;
        Ok(runtime)
    }

    /// Whether the map may ask the network at all.
    pub fn set_online(&self, online: bool) {
        self.status.set(if online {
            Status::Online
        } else {
            Status::Offline
        });
    }

    pub fn online(&self) -> bool {
        self.status.get() == Status::Online
    }

    /// The hosts the user has agreed to, replacing those before.
    pub fn set_hosts<S: AsRef<str>>(&self, hosts: &[S]) {
        if let Ok(mut h) = self.hosts.write() {
            *h = hosts.iter().map(|s| s.as_ref().to_string()).collect();
        }
    }

    /// The hosts a request was refused for, since the map was made:
    /// what a style asked for that the user hasn't agreed to.
    pub fn refused(&self) -> Vec<String> {
        self.refused.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

impl Default for Net {
    fn default() -> Self {
        Net::new()
    }
}

/// The host of an http(s) URL, without its port; `None` for any other.
pub fn host_of(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_a_url() {
        assert_eq!(
            host_of("https://tiles.openfreemap.org/styles/dark"),
            Some("tiles.openfreemap.org")
        );
        assert_eq!(host_of("http://a.b:8080/x?y"), Some("a.b"));
        assert_eq!(host_of("https://u:p@a.b/x"), Some("a.b"));
        assert_eq!(host_of("https://[::1]:80/"), Some("::1"));
        assert_eq!(host_of("https://a.b?key=1"), Some("a.b"));
        assert_eq!(host_of("file:///x"), None);
        assert_eq!(host_of("pmtiles://file:///x"), None);
        assert_eq!(host_of("https://"), None);
    }
}

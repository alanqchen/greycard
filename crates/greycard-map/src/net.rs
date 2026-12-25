//! What a map may ask the network for (§3.6): nothing, until the user
//! agrees to a provider's hosts, and then only those hosts.
//!
//! Two locks, either of which keeps a request in. The network status:
//! offline, mln-rs sends nothing and draws from its cache. And the
//! guard, a resource transform every http(s) request passes before it
//! goes out, which refuses any host not agreed to, whatever a style
//! names, so a style that names a host the card didn't (a font server,
//! a sprite host) can't reach it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use mln_rs::mln_engine::storage::network_status::{NetworkStatus, Status};
use mln_rs::mln_engine::storage::resource_transform::{FinishedCallback, Transformed};
use mln_rs::mln_engine::storage::response::{Reason, ResourceError};
use mln_rs::mln_engine::storage::{FileSource, Kind, OnlineFileSource};
use mln_rs::{Context, ContextOptions};

use crate::cache::{Cached, TileCache};
use crate::common::Result;
use crate::keys::Keys;
use crate::provider::{Auth, Provider};
use crate::secret::Secret;

/// A map's network: whether it is online, the hosts it may ask, and the
/// requests it refused.
#[derive(Clone)]
pub struct Net {
    status: Arc<NetworkStatus>,
    hosts: Arc<RwLock<Vec<String>>>,
    refused: Arc<Mutex<Vec<String>>>,
    keyed: Arc<RwLock<Vec<Keyed>>>,
    /// The tiles kept on disk, for every context made here (§1049).
    cache: Arc<RwLock<Option<Arc<TileCache>>>>,
    /// The cache's own way to the network, behind the same status and
    /// guard as a context's; made when first asked for, and let go of
    /// by [`Net::shut`].
    online: Arc<Mutex<Option<Arc<OnlineFileSource>>>>,
}

/// A host whose requests carry the user's key, as the query parameter
/// `param`.
#[derive(Clone)]
struct Keyed {
    host: String,
    param: &'static str,
    key: Secret,
}

/// What the guard does with a request.
#[derive(Debug, PartialEq, Eq)]
enum Let {
    /// Out, as this URL (the key on it where the host takes one).
    Out(String),
    /// Kept in: the host isn't agreed to, or a key would go in clear.
    In,
}

/// The guard's rule, apart from the context so it can be tested: a URL
/// goes out only to a host agreed to, and a keyed host's request goes
/// out only over https, with its key added when the URL has none.
fn guard(url: &str, hosts: &[String], keyed: &[Keyed]) -> Let {
    let Some(host) = host_of(url) else {
        return Let::In;
    };
    if !hosts.iter().any(|a| a.eq_ignore_ascii_case(host)) {
        return Let::In;
    }
    let Some(k) = keyed.iter().find(|k| k.host.eq_ignore_ascii_case(host)) else {
        return Let::Out(url.to_string());
    };
    if !url.starts_with("https://") {
        return Let::In;
    }
    let (path, fragment) = match url.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (url, None),
    };
    let has = path
        .split_once('?')
        .is_some_and(|(_, q)| q.split('&').any(|kv| kv.split('=').next() == Some(k.param)));
    let mut out = path.to_string();
    if !has {
        out.push(if path.contains('?') { '&' } else { '?' });
        out.push_str(k.param);
        out.push('=');
        out.push_str(&encode_query(k.key.expose()));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    Let::Out(out)
}

/// `text` as a query value: everything but the unreserved characters
/// percent-encoded.
pub(crate) fn encode_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `text` with whatever follows a key's name in a query (`key=`,
/// `api_key=`, `token=`, `access_token=`) put out of sight: for a line
/// of the log or a message shown, which can carry a URL a key was put
/// on.
pub fn redact(text: &str) -> String {
    const NAMES: [&str; 4] = ["access_token=", "api_key=", "token=", "key="];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while !rest.is_empty() {
        for name in NAMES {
            if let Some(after) = rest.strip_prefix(name) {
                let at_start =
                    out.is_empty() || out.ends_with(['?', '&', ' ', '"', '\'', '(', ',', ';']);
                if at_start {
                    out.push_str(name);
                    out.push('…');
                    let end = after
                        .find(|c: char| {
                            matches!(c, '&' | ' ' | '"' | '\'' | ')' | '#' | ',' | ';')
                                || c.is_whitespace()
                        })
                        .unwrap_or(after.len());
                    rest = &after[end..];
                    continue 'outer;
                }
            }
        }
        let c = rest.chars().next().expect("not empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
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
            keyed: Arc::default(),
            cache: Arc::default(),
            online: Arc::default(),
        }
    }

    /// A context whose maps' requests go through this network, their
    /// tiles kept in memory by mln-rs and on disk by the cache
    /// [`Net::use_cache`] names (§1049).
    pub(crate) fn context(&self) -> Result<Context> {
        // Our own status, so the context never follows the system's
        // reachability: the map stays offline until the user agrees.
        let context = mln_rs::context(&ContextOptions {
            network_status: Some(Arc::clone(&self.status)),
            ..ContextOptions::default()
        })?;
        context.set_resource_transform(self.transform());
        let online = Arc::clone(
            self.online
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_or_insert_with(|| {
                    let online = OnlineFileSource::new(Arc::clone(&self.status));
                    online.set_resource_transform(Some(Arc::new(self.transform())));
                    Arc::new(online)
                }),
        );
        context.set_resource_provider(Cached {
            cache: Arc::clone(&self.cache),
            online: online as Arc<dyn FileSource>,
            status: Arc::clone(&self.status),
        });
        Ok(context)
    }

    /// The guard as a resource transform: every http(s) request passes
    /// it before it goes out.
    fn transform(&self) -> impl Fn(Kind, &str, FinishedCallback) + Send + Sync + 'static {
        let hosts = Arc::clone(&self.hosts);
        let refused = Arc::clone(&self.refused);
        let keyed = Arc::clone(&self.keyed);
        move |_kind, url, done| {
            let hosts = hosts.read().map(|h| h.clone()).unwrap_or_default();
            let keyed = keyed.read().map(|k| k.clone()).unwrap_or_default();
            match guard(url, &hosts, &keyed) {
                Let::Out(url) => done(Ok(Transformed {
                    url: Some(url),
                    headers: Vec::new(),
                })),
                Let::In => {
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
                        "a host the user has not agreed to, or a key over http",
                    )));
                }
            }
        }
    }

    /// The tile cache at `path`, holding at most `most` bytes, or none
    /// for `None`: for the contexts made here, those made already
    /// included.
    pub fn use_cache(&self, at: Option<(PathBuf, u64)>) {
        let Ok(mut cache) = self.cache.write() else {
            return;
        };
        match at {
            None => *cache = None,
            Some((path, most)) => match cache.as_ref() {
                Some(open) if open.path() == path => open.set_limit(most),
                _ => {
                    *cache = TileCache::open(&path, most)
                        .map_err(|e| tracing::warn!("map tile cache: {e}"))
                        .ok()
                        .map(Arc::new);
                }
            },
        }
    }

    /// The bytes the tile cache holds now.
    pub fn cache_used(&self) -> u64 {
        self.cache
            .read()
            .ok()
            .and_then(|c| c.as_ref().map(|c| c.used()))
            .unwrap_or(0)
    }

    /// Every tile kept let go of, and the file's space given back.
    pub fn clear_cache(&self) -> Result<()> {
        let cache = self.cache.read().ok().and_then(|c| c.clone());
        match cache {
            Some(cache) => cache.clear(),
            None => Ok(()),
        }
    }

    /// This side's hold on the network let go of, while the process
    /// still runs. The network's thread is joined when its last holder
    /// drops, which panics once the process is exiting and the thread
    /// already gone (Windows stops every other thread before the
    /// window's thread-locals drop). A map whose thread is still
    /// drawing holds the network too, so the join may come there, or
    /// never if the process ends first. Called as the window closes,
    /// after the maps made here are closed ([`crate::MapView::close`],
    /// §1066).
    pub fn shut(&self) {
        let online = self
            .online
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(online);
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

    /// `provider`'s key from `keys` put on the requests to its hosts, or
    /// taken off them when there is none: a key never leaves this crate
    /// but on a request.
    pub fn use_key(&self, keys: &Keys, provider: &Provider) {
        let param = match provider.auth {
            Auth::Key { param } => Some(param),
            _ => None,
        };
        let key = param.and_then(|_| keys.get(provider.id));
        if let Ok(mut k) = self.keyed.write() {
            k.retain(|k| {
                !provider
                    .hosts
                    .iter()
                    .any(|h| h.host.eq_ignore_ascii_case(&k.host))
            });
            if let (Some(param), Some(key)) = (param, key) {
                for h in &provider.hosts {
                    k.push(Keyed {
                        host: h.host.clone(),
                        param,
                        key: key.clone(),
                    });
                }
            }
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

    fn keyed(host: &str, param: &'static str) -> Vec<Keyed> {
        vec![Keyed {
            host: host.into(),
            param,
            key: Secret::new("s3cr t&").unwrap(),
        }]
    }

    #[test]
    fn a_key_goes_only_to_its_host_and_only_over_https() {
        let hosts = vec![
            "api.maptiler.com".to_string(),
            "tiles.openfreemap.org".to_string(),
        ];
        let k = keyed("api.maptiler.com", "key");
        assert_eq!(
            guard("https://api.maptiler.com/maps/x/style.json", &hosts, &k),
            Let::Out("https://api.maptiler.com/maps/x/style.json?key=s3cr%20t%26".into())
        );
        assert_eq!(
            guard("https://api.maptiler.com/t/1/2/3.pbf?v=2#f", &hosts, &k),
            Let::Out("https://api.maptiler.com/t/1/2/3.pbf?v=2&key=s3cr%20t%26#f".into())
        );
        // One the host wrote in already is kept as it is.
        assert_eq!(
            guard("https://api.maptiler.com/t?key=theirs", &hosts, &k),
            Let::Out("https://api.maptiler.com/t?key=theirs".into())
        );
        // In clear: kept in.
        assert_eq!(guard("http://api.maptiler.com/t", &hosts, &k), Let::In);
        // Another host agreed to: out, and no key on it.
        assert_eq!(
            guard("https://tiles.openfreemap.org/x", &hosts, &k),
            Let::Out("https://tiles.openfreemap.org/x".into())
        );
        // A host not agreed to: in, keyed or not.
        assert_eq!(guard("https://evil.example/x", &hosts, &k), Let::In);
        assert_eq!(guard("https://api.maptiler.com/x", &[], &k), Let::In);
    }

    #[test]
    fn a_kept_key_goes_on_its_providers_hosts_and_comes_off() {
        let net = Net::new();
        let keys = Keys::in_memory();
        let maptiler = Provider::maptiler();
        let hosts = vec!["api.maptiler.com".to_string()];
        let out = |net: &Net| {
            let keyed = net.keyed.read().unwrap().clone();
            guard("https://api.maptiler.com/s.json", &hosts, &keyed)
        };
        net.use_key(&keys, &maptiler);
        assert_eq!(
            out(&net),
            Let::Out("https://api.maptiler.com/s.json".into())
        );
        keys.set("maptiler", &Secret::new("k1").unwrap()).unwrap();
        net.use_key(&keys, &maptiler);
        assert_eq!(
            out(&net),
            Let::Out("https://api.maptiler.com/s.json?key=k1".into())
        );
        // Another entry's secret changes nothing here.
        keys.set("maptiler_usage", &Secret::new("k2").unwrap())
            .unwrap();
        net.use_key(&keys, &maptiler);
        assert_eq!(
            out(&net),
            Let::Out("https://api.maptiler.com/s.json?key=k1".into())
        );
        keys.forget("maptiler").unwrap();
        net.use_key(&keys, &maptiler);
        assert_eq!(
            out(&net),
            Let::Out("https://api.maptiler.com/s.json".into())
        );
    }

    #[test]
    fn a_context_keeps_its_tiles_in_the_cache_file_named() {
        let dir = std::env::temp_dir().join(format!("greycard-map-cache-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        let file = dir.join("deeper").join("cache.db");
        let net = Net::new();
        net.use_cache(Some((file.clone(), 1 << 20)));
        drop(net.context().unwrap());
        assert!(file.exists(), "{}", file.display());
        assert_eq!(net.cache_used(), 0);
        net.clear_cache().unwrap();
        // None: nothing kept, and nothing to clear.
        net.use_cache(None);
        assert_eq!(net.cache_used(), 0);
        net.clear_cache().unwrap();
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_line_of_the_log_says_no_key() {
        assert_eq!(
            redact("GET https://a.b/s.json?v=1&key=abc123&x=2 failed"),
            "GET https://a.b/s.json?v=1&key=…&x=2 failed"
        );
        assert_eq!(redact("https://a.b/?api_key=zz"), "https://a.b/?api_key=…");
        assert_eq!(redact("token=t0k; next"), "token=…; next");
        assert_eq!(redact("monkey=1 donkey=2"), "monkey=1 donkey=2");
    }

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

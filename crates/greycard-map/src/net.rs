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
    /// The tile cache's file and its limit in bytes, for the runtimes
    /// that keep one ([`Net::runtime_cached`]); `None` keeps it in
    /// memory.
    cache: Arc<RwLock<Option<(std::path::PathBuf, u64)>>>,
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

/// The guard's rule, apart from the runtime so it can be tested: a URL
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
        }
    }

    /// A runtime whose requests go through this network, its tiles kept
    /// in memory.
    pub(crate) fn runtime(&self) -> Result<Runtime> {
        self.runtime_at(None)
    }

    /// [`Net::runtime`], its tiles kept in the cache file
    /// [`Net::use_cache`] names, to its limit, where it names one.
    pub(crate) fn runtime_cached(&self) -> Result<Runtime> {
        let cache = self.cache.read().ok().and_then(|c| c.clone());
        self.runtime_at(cache)
    }

    fn runtime_at(&self, cache: Option<(std::path::PathBuf, u64)>) -> Result<Runtime> {
        if let Some(dir) = cache.as_ref().and_then(|(p, _)| p.parent()) {
            let _ = std::fs::create_dir_all(dir);
        }
        let runtime = Runtime::new(&mln_rs::RuntimeOptions {
            network_status: Some(Arc::clone(&self.status)),
            cache_path: cache.as_ref().map(|(p, _)| p.clone()),
            ..mln_rs::RuntimeOptions::default()
        })?;
        if let Some((_, most)) = cache {
            runtime.set_maximum_ambient_cache_size(most)?.wait()?;
        }
        let hosts = Arc::clone(&self.hosts);
        let refused = Arc::clone(&self.refused);
        let keyed = Arc::clone(&self.keyed);
        runtime
            .set_resource_transform(move |_kind, url, done| {
                let hosts = hosts.read().map(|h| h.clone()).unwrap_or_default();
                let keyed = keyed.read().map(|k| k.clone()).unwrap_or_default();
                match guard(url, &hosts, &keyed) {
                    Let::Out(url) => done(Ok(url)),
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

    /// Where the live map keeps the tiles it has fetched, and how many
    /// bytes of them at most, for a map made after; `None` for memory
    /// alone.
    pub fn use_cache(&self, at: Option<(std::path::PathBuf, u64)>) {
        if let Ok(mut c) = self.cache.write() {
            *c = at;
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
        // Another provider's key changes nothing here.
        keys.set("stadia", &Secret::new("k2").unwrap()).unwrap();
        net.use_key(&keys, &Provider::stadia());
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
    fn a_cached_runtime_keeps_its_tiles_in_the_file_named() {
        let dir = std::env::temp_dir().join(format!("greycard-map-cache-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        let file = dir.join("deeper").join("tiles.db");
        let net = Net::new();
        net.use_cache(Some((file.clone(), 1 << 20)));
        let runtime = net.runtime_cached().unwrap();
        drop(runtime);
        assert!(file.exists(), "{}", file.display());
        // The plain runtime keeps none.
        net.use_cache(None);
        drop(net.runtime_cached().unwrap());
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

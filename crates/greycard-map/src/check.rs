//! A key asked after at its provider, before the map leans on it: a
//! small document the provider serves only with a good key. Over https,
//! and the key in no message, so what Settings says of a failure can be
//! shown and logged as it is.

use std::time::Duration;

use crate::net::{encode_query, redact};
use crate::provider::{Auth, Provider};
use crate::secret::Secret;

/// What the provider said of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// It served the document.
    Accepted,
    /// It refused the key (401 or 403).
    Refused,
    /// No answer worth reading: the network, or the provider, in words.
    Failed(String),
}

/// Why a provider's tiles fail, as one request of its own says: what the
/// map's chip tells the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// It answered: the failure was the tiles', or has passed.
    Fine,
    /// It turned the key down (401 or 403).
    Refused,
    /// The key's allowance is spent, or the host asks to slow down (429).
    Limited,
    /// No answer, or the host failing (5xx and the like).
    Unreachable,
}

/// `provider` asked for a small document, with `key` where it takes one,
/// to learn why its tiles fail. Blocks for up to the timeout: call it
/// off the window's thread, and only for a provider the user agreed to.
pub fn probe(provider: &Provider, key: Option<&Secret>) -> Probe {
    let Some(url) = provider.probe_url() else {
        return Probe::Fine;
    };
    let param = match provider.auth {
        Auth::Key { param } => Some(param),
        _ => None,
    };
    probe_at(&url, param.zip(key))
}

pub(crate) fn probe_at(url: &str, key: Option<(&str, &Secret)>) -> Probe {
    match status(url, key) {
        Ok(200..=299) => Probe::Fine,
        Ok(401 | 403) => Probe::Refused,
        Ok(429) => Probe::Limited,
        Ok(_) | Err(_) => Probe::Unreachable,
    }
}

/// The status `url` answers with `key` on its query, or the failure in
/// words with no key in them.
fn status(url: &str, key: Option<(&str, &Secret)>) -> Result<u16, String> {
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !url.starts_with("https://") && !local {
        return Err("a key goes only over https".into());
    }
    let full = match key {
        Some((param, key)) => {
            let sep = if url.contains('?') { '&' } else { '?' };
            format!("{url}{sep}{param}={}", encode_query(key.expose()))
        }
        None => url.to_string(),
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    match agent.get(&full).call() {
        Ok(response) => Ok(response.status().as_u16()),
        // ureq's words can name the URL, and so the key on it.
        Err(e) => Err(redact(&e.to_string())),
    }
}

/// `key` tried at `provider`. Blocks for up to the timeout: call it off
/// the window's thread.
pub fn check_key(provider: &Provider, key: &Secret) -> Checked {
    let (Some(url), Auth::Key { param }) = (provider.check_url(), provider.auth) else {
        return Checked::Failed("this provider takes no key".into());
    };
    check_at(&url, param, key)
}

/// [`check_key`] at `url`, the key as `param`. Plain http only to this
/// machine, which is where the tests' stand-in for a provider listens.
pub(crate) fn check_at(url: &str, param: &str, key: &Secret) -> Checked {
    match status(url, Some((param, key))) {
        Ok(200..=299) => Checked::Accepted,
        Ok(401 | 403) => Checked::Refused,
        Ok(code) => Checked::Failed(format!("the provider answered {code}")),
        Err(e) => Checked::Failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A provider on this machine for one request: 200 when the query
    /// carries `key=good`, 401 otherwise. Returns its URL and what it
    /// was asked.
    fn provider() -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/style.json",
            listener.local_addr().unwrap().port()
        );
        let served = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let asked = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = asked.lines().next().unwrap_or("").to_string();
            let status = if line.contains("key=good") {
                "200 OK"
            } else {
                "401 Unauthorized"
            };
            let body = "{}";
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            line
        });
        (url, served)
    }

    /// A host on this machine that answers one request with `status`,
    /// and says what it was asked.
    fn answering(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/s.json",
            listener.local_addr().unwrap().port()
        );
        let served = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let line = String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            line
        });
        (url, served)
    }

    #[test]
    fn a_probe_tells_a_refused_key_from_a_spent_one_and_a_dead_host() {
        let key = Secret::new("k").unwrap();
        for (status, said) in [
            ("200 OK", Probe::Fine),
            ("401 Unauthorized", Probe::Refused),
            ("403 Forbidden", Probe::Refused),
            ("429 Too Many Requests", Probe::Limited),
            ("503 Service Unavailable", Probe::Unreachable),
        ] {
            let (url, served) = answering(status);
            assert_eq!(probe_at(&url, Some(("key", &key))), said, "{status}");
            assert!(served.join().unwrap().contains("s.json?key=k"));
        }
        // Keyless: nothing on the query.
        let (url, served) = answering("200 OK");
        assert_eq!(probe_at(&url, None), Probe::Fine);
        assert!(served.join().unwrap().contains("/s.json HTTP"));
        // Nobody listening.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        assert_eq!(
            probe_at(&format!("http://127.0.0.1:{port}/s"), None),
            Probe::Unreachable
        );
        // Each provider Settings offers has something to ask, over https.
        for p in Provider::listed() {
            assert!(
                p.probe_url().is_some_and(|u| u.starts_with("https://")),
                "{}",
                p.id
            );
        }
    }

    #[test]
    fn a_good_key_is_accepted_and_a_bad_one_refused() {
        let (url, served) = provider();
        assert_eq!(
            check_at(&url, "key", &Secret::new("good").unwrap()),
            Checked::Accepted
        );
        assert!(served.join().unwrap().contains("/style.json?key=good"));
        let (url, _served) = provider();
        assert_eq!(
            check_at(&url, "key", &Secret::new("bad").unwrap()),
            Checked::Refused
        );
    }

    #[test]
    fn a_key_goes_in_clear_to_nobody() {
        let key = Secret::new("good").unwrap();
        assert_eq!(
            check_at("http://example.com/style.json", "key", &key),
            Checked::Failed("a key goes only over https".into())
        );
        // Nobody listening: a failure, and the key not in its words.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let said = check_at(&format!("http://127.0.0.1:{port}/s"), "key", &key);
        match said {
            Checked::Failed(words) => assert!(!words.contains("good"), "{words}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_keyed_providers_say_where_to_check() {
        for p in Provider::keyed() {
            assert!(p.needs_key());
            assert!(p.check_url().unwrap().starts_with("https://"));
        }
        assert!(!Provider::free().needs_key());
        assert_eq!(Provider::free().check_url(), None);
    }
}

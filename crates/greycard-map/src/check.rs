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
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !url.starts_with("https://") && !local {
        return Checked::Failed("a key goes only over https".into());
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    let full = format!("{url}{sep}{param}={}", encode_query(key.expose()));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    match agent.get(&full).call() {
        Ok(response) => match response.status().as_u16() {
            200..=299 => Checked::Accepted,
            401 | 403 => Checked::Refused,
            code => Checked::Failed(format!("the provider answered {code}")),
        },
        // ureq's words can name the URL, and so the key on it.
        Err(e) => Checked::Failed(redact(&e.to_string())),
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

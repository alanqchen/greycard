//! What a MapTiler account has asked of MapTiler this billing period
//! (§1062), read with the user's service token from MapTiler's usage
//! analytics. The count is the account's, every key on it; it says
//! nothing of the plan, so the limit is the user's to give.

use std::time::Duration;

use serde_json::Value;

use crate::net::redact;
use crate::secret::Secret;

/// The service token's entry in [`crate::Keys`], beside the providers'
/// keys.
pub const USAGE_TOKEN: &str = "maptiler_usage";

const USAGE_URL: &str = "https://service.maptiler.com/v1/analytics/api_usage/top?period=current_billing_period&classifier=services";

/// The billing period's requests so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// The period's first and last days, as `YYYY-MM-DD`: the count
    /// starts again the day after `until`.
    pub since: String,
    pub until: String,
    /// Every request the account made, of any kind.
    pub requests: u64,
    /// Of them, map tiles and place lookups.
    pub tiles: u64,
    pub places: u64,
}

/// What MapTiler said when asked for the account's usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Counted {
    Counted(Usage),
    /// It turned the token down (401 or 403).
    Refused,
    /// No answer worth reading: the network, or MapTiler, in words with
    /// no token in them.
    Failed(String),
}

/// The account's usage this billing period, asked with `token`. Blocks
/// for up to the timeout: call it off the window's thread, and only for
/// a user who chose MapTiler and gave a token.
pub fn maptiler_usage(token: &Secret) -> Counted {
    usage_at(USAGE_URL, token)
}

/// [`maptiler_usage`] at `url`. Plain http only to this machine, which
/// is where the tests' stand-in for MapTiler listens.
pub(crate) fn usage_at(url: &str, token: &Secret) -> Counted {
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !url.starts_with("https://") && !local {
        return Counted::Failed("a token goes only over https".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    // In a header, never on the URL, so no log of a URL holds it.
    let auth = format!("Token {}", token.expose());
    let mut response = match agent.get(url).header("Authorization", &auth).call() {
        Ok(r) => r,
        Err(e) => return Counted::Failed(redact(&e.to_string())),
    };
    drop(auth);
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Counted::Refused,
        code => return Counted::Failed(format!("MapTiler answered {code}")),
    }
    let text = match response.body_mut().read_to_string() {
        Ok(t) => t,
        Err(e) => return Counted::Failed(redact(&e.to_string())),
    };
    match serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|json| read_usage(&json))
    {
        Some(usage) => Counted::Counted(usage),
        None => Counted::Failed("MapTiler's answer could not be read".into()),
    }
}

/// The usage document as [`Usage`]: its period's days, and the counts
/// of its `request` group by kind. `None` for a document with no period.
pub(crate) fn read_usage(json: &Value) -> Option<Usage> {
    let day = |v: &Value| {
        let s = v.as_str()?;
        let d = s.get(..10)?;
        let shaped = d.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
        shaped.then(|| d.to_string())
    };
    let since = day(&json["since"])?;
    let until = day(&json["until"])?;
    let (mut requests, mut tiles, mut places) = (0u64, 0u64, 0u64);
    let groups = json["datasets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for group in groups.iter().filter(|g| g["group_id"] == "request") {
        let data = group["data"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        for item in data {
            let n = item["value"]
                .as_u64()
                .or_else(|| item["value"].as_f64().map(|f| f.max(0.0).round() as u64))
                .unwrap_or(0);
            requests += n;
            match item["item_id"].as_str() {
                Some("request.tile") => tiles += n,
                Some("request.geocoding") => places += n,
                _ => {}
            }
        }
    }
    Some(Usage {
        since,
        until,
        requests,
        tiles,
        places,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const ANSWER: &str = r#"{
        "since": "2026-12-09",
        "until": "2027-01-08",
        "legend": [
            {"item_id": "request.tile", "label": "Tiles"},
            {"item_id": "request.geocoding", "label": "Geocoding"},
            {"item_id": "request.static", "label": "Static maps"}
        ],
        "datasets": [
            {"group_id": "request", "data": [
                {"item_id": "request.tile", "value": 61200},
                {"item_id": "request.geocoding", "value": 812},
                {"item_id": "request.static", "value": 40}
            ]},
            {"group_id": "session", "data": [
                {"item_id": "session.map", "value": 900}
            ]}
        ]
    }"#;

    /// MapTiler on this machine for one request: the usage document for
    /// `Authorization: Token good`, 401 otherwise. Returns its URL and
    /// what it was asked.
    fn maptiler() -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/v1/analytics/api_usage/top?period=current_billing_period",
            listener.local_addr().unwrap().port()
        );
        let served = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let asked = String::from_utf8_lossy(&buf[..n]).to_string();
            let good = asked
                .lines()
                .any(|l| l.eq_ignore_ascii_case("authorization: Token good"));
            let (status, body) = if good {
                ("200 OK", ANSWER)
            } else {
                ("401 Unauthorized", "")
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            asked
        });
        (url, served)
    }

    #[test]
    fn a_good_token_reads_the_period_s_requests() {
        let (url, served) = maptiler();
        let counted = usage_at(&url, &Secret::new("good").unwrap());
        assert_eq!(
            counted,
            Counted::Counted(Usage {
                since: "2026-12-09".into(),
                until: "2027-01-08".into(),
                requests: 62_052,
                tiles: 61_200,
                places: 812,
            })
        );
        let asked = served.join().unwrap();
        // The token in its header, and nowhere on the URL.
        assert!(
            asked
                .lines()
                .next()
                .unwrap()
                .contains("current_billing_period")
        );
        assert!(!asked.lines().next().unwrap().contains("good"));
    }

    #[test]
    fn a_bad_token_is_refused_and_goes_in_clear_to_nobody() {
        let (url, _served) = maptiler();
        assert_eq!(
            usage_at(&url, &Secret::new("bad").unwrap()),
            Counted::Refused
        );
        let token = Secret::new("good").unwrap();
        assert_eq!(
            usage_at("http://example.com/usage", &token),
            Counted::Failed("a token goes only over https".into())
        );
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        match usage_at(&format!("http://127.0.0.1:{port}/u"), &token) {
            Counted::Failed(words) => assert!(!words.contains("good"), "{words}"),
            other => panic!("{other:?}"),
        }
        assert!(USAGE_URL.starts_with("https://service.maptiler.com/"));
    }

    #[test]
    fn a_document_with_no_period_is_not_read() {
        assert_eq!(read_usage(&serde_json::json!({"datasets": []})), None);
        assert_eq!(
            read_usage(&serde_json::json!({"since": "soon", "until": "2027-01-01"})),
            None
        );
        // A period with nothing asked yet.
        let none = read_usage(&serde_json::json!({
            "since": "2026-12-01", "until": "2027-01-01", "datasets": []
        }))
        .unwrap();
        assert_eq!((none.requests, none.tiles, none.places), (0, 0, 0));
    }
}

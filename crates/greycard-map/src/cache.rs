//! The map's tiles kept on disk (§1015), in a SQLite file of our own.
//!
//! mln-rs keeps what it fetches in memory (§1014); this cache sits behind
//! that, as the runtime's resource provider. A request its memory
//! didn't answer comes here: a fresh copy on disk answers it, and
//! anything else is fetched through an online file source of our own,
//! which follows the map's network status and guard as the runtime's
//! does, so what comes back can be kept. A copy past its date is asked
//! for again with its ETag or date, and a "not modified" renews it. When
//! the network can't be had, a stale copy answers, unless its server
//! said it must not.
//!
//! Styles and TileJSON aren't kept: a keyed provider's carry the user's
//! key in their text. Tiles, glyphs, sprites and images are. A key in a
//! URL is left out of the name a copy is kept under.
//!
//! The provider answers a request once, where the library's own loading
//! goes on answering: retrying after an error, revalidating when a copy
//! expires. So a request the network failed, with no copy here to fall
//! back on, goes back to the library to load as it would have, retries
//! and all; only that answer isn't kept.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};

use mln_rs::mln_engine::storage::chrono::{Timestamp, now};
use mln_rs::mln_engine::storage::network_status::{NetworkStatus, Status};
use mln_rs::mln_engine::storage::response::{Caching, Data, Reason, Response};
use mln_rs::mln_engine::storage::{FileSource, Kind, Request, Resource, StoragePolicy};
use mln_rs::{ResourceProvider, ResourceRequest};
use rusqlite::{Connection, OptionalExtension, params};

use crate::common::{Error, Result};
use crate::net::redact;

/// What a copy on disk holds: the answer it was, less any error.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    data: Option<Data>,
    no_content: bool,
    tile_not_found: bool,
    modified: Option<Timestamp>,
    etag: Option<String>,
    caching: Caching,
}

impl Entry {
    fn of(response: &Response) -> Entry {
        Entry {
            data: response.data.clone(),
            no_content: response.no_content,
            tile_not_found: response.tile_not_found,
            modified: response.modified,
            etag: response.etag.clone(),
            caching: response.caching,
        }
    }

    fn response(&self) -> Response {
        Response {
            data: self.data.clone(),
            no_content: self.no_content,
            tile_not_found: self.tile_not_found,
            modified: self.modified,
            etag: self.etag.clone(),
            caching: self.caching,
            ..Response::default()
        }
    }
}

/// The name a copy of `url` is kept under: the URL with any key in it
/// left out, so a key changed or taken off finds the same copies.
pub(crate) fn key_of(url: &str) -> String {
    redact(url)
}

/// The kinds of resource kept: none whose text can carry a key.
fn kept_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Tile | Kind::Glyphs | Kind::SpriteImage | Kind::SpriteJSON | Kind::Image
    )
}

fn is_http(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

type Job = Box<dyn FnOnce(&mut Store) + Send>;

/// The cache file, worked on by a thread of its own so a lookup never
/// holds up the library's thread that asks.
pub(crate) struct TileCache {
    path: PathBuf,
    jobs: Mutex<mpsc::Sender<Job>>,
    used: Arc<AtomicU64>,
}

impl TileCache {
    /// The cache at `path`, made if it isn't there, holding at most
    /// `most` bytes.
    pub(crate) fn open(path: &Path, most: u64) -> Result<TileCache> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Error(format!("{}: {e}", dir.display())))?;
        }
        let used = Arc::new(AtomicU64::new(0));
        let mut store = Store::open(path, most, Arc::clone(&used))?;
        let (jobs, inbox) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("map tile cache".into())
            .spawn(move || {
                for job in inbox {
                    job(&mut store);
                }
            })
            .map_err(|e| Error(format!("the tile cache's thread: {e}")))?;
        Ok(TileCache {
            path: path.to_path_buf(),
            jobs: Mutex::new(jobs),
            used,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The bytes the copies take now.
    pub(crate) fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    fn send(&self, job: impl FnOnce(&mut Store) + Send + 'static) {
        if let Ok(jobs) = self.jobs.lock() {
            let _ = jobs.send(Box::new(job));
        }
    }

    /// Runs `job` on the cache's thread and waits for what it returns.
    fn wait<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Store) -> T + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        self.send(move |store| {
            let _ = tx.send(job(store));
        });
        rx.recv().ok()
    }

    /// The copy kept as `key`, to `done` on the cache's thread.
    fn lookup(&self, key: String, done: impl FnOnce(Option<Entry>) + Send + 'static) {
        self.send(move |store| {
            let kept = store.get(&key).unwrap_or_else(|e| {
                tracing::warn!("map tile cache: {e}");
                None
            });
            done(kept);
        });
    }

    fn put(&self, key: String, entry: Entry) {
        self.send(move |store| {
            if let Err(e) = store.put(&key, &entry) {
                tracing::warn!("map tile cache: {e}");
            }
        });
    }

    fn renew(&self, key: String, entry: Entry) {
        self.send(move |store| {
            if let Err(e) = store.renew(&key, &entry) {
                tracing::warn!("map tile cache: {e}");
            }
        });
    }

    /// The most bytes kept, the oldest used let go of past it.
    pub(crate) fn set_limit(&self, most: u64) {
        self.send(move |store| {
            store.most = most;
            if let Err(e) = store.evict() {
                tracing::warn!("map tile cache: {e}");
            }
        });
    }

    /// Every copy let go of, and the file's space given back.
    pub(crate) fn clear(&self) -> Result<()> {
        self.wait(Store::clear)
            .unwrap_or_else(|| Err(Error("the tile cache's thread has ended".into())))
    }

    /// Runs `job` on the cache's thread after what is queued.
    fn then(&self, job: impl FnOnce() + Send + 'static) {
        self.send(move |_| job());
    }
}

/// The cache's file, on its thread.
struct Store {
    db: Connection,
    most: u64,
    used: Arc<AtomicU64>,
}

const SCHEMA: i64 = 1;

impl Store {
    fn open(path: &Path, most: u64, used: Arc<AtomicU64>) -> Result<Store> {
        let db = Connection::open(path).map_err(sql)?;
        db.pragma_update(None, "journal_mode", "WAL").map_err(sql)?;
        db.pragma_update(None, "synchronous", "NORMAL")
            .map_err(sql)?;
        let version: i64 = db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(sql)?;
        if version != SCHEMA {
            db.execute_batch(
                "DROP TABLE IF EXISTS kept;
                 CREATE TABLE kept (
                     key TEXT PRIMARY KEY,
                     data BLOB,
                     no_content INTEGER NOT NULL,
                     tile_not_found INTEGER NOT NULL,
                     modified INTEGER,
                     etag TEXT,
                     expires INTEGER,
                     must_revalidate INTEGER NOT NULL,
                     used INTEGER NOT NULL,
                     size INTEGER NOT NULL
                 );
                 CREATE INDEX kept_used ON kept(used);",
            )
            .map_err(sql)?;
            db.pragma_update(None, "user_version", SCHEMA)
                .map_err(sql)?;
        }
        let total: i64 = db
            .query_row("SELECT COALESCE(SUM(size), 0) FROM kept", [], |r| r.get(0))
            .map_err(sql)?;
        used.store(total.max(0) as u64, Ordering::Relaxed);
        let mut store = Store { db, most, used };
        store.evict()?;
        Ok(store)
    }

    fn get(&mut self, key: &str) -> Result<Option<Entry>> {
        let entry = self
            .db
            .query_row(
                "SELECT data, no_content, tile_not_found, modified, etag, expires, must_revalidate
                 FROM kept WHERE key = ?1",
                params![key],
                |r| {
                    Ok(Entry {
                        data: r.get::<_, Option<Vec<u8>>>(0)?.map(Arc::new),
                        no_content: r.get(1)?,
                        tile_not_found: r.get(2)?,
                        modified: r.get::<_, Option<i64>>(3)?.map(Timestamp::from_secs),
                        etag: r.get(4)?,
                        caching: Caching {
                            expires: r.get::<_, Option<i64>>(5)?.map(Timestamp::from_secs),
                            must_revalidate: r.get(6)?,
                        },
                    })
                },
            )
            .optional()
            .map_err(sql)?;
        if entry.is_some() {
            self.db
                .execute(
                    "UPDATE kept SET used = ?2 WHERE key = ?1",
                    params![key, now().secs_since_epoch()],
                )
                .map_err(sql)?;
        }
        Ok(entry)
    }

    fn put(&mut self, key: &str, entry: &Entry) -> Result<()> {
        let size = (key.len() + entry.data.as_ref().map_or(0, |d| d.len()) + 64) as i64;
        let before: Option<i64> = self
            .db
            .query_row("SELECT size FROM kept WHERE key = ?1", params![key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql)?;
        self.db
            .execute(
                "INSERT OR REPLACE INTO kept
                 (key, data, no_content, tile_not_found, modified, etag, expires, must_revalidate, used, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    key,
                    entry.data.as_ref().map(|d| d.as_slice()),
                    entry.no_content,
                    entry.tile_not_found,
                    entry.modified.map(Timestamp::secs_since_epoch),
                    entry.etag,
                    entry.caching.expires.map(Timestamp::secs_since_epoch),
                    entry.caching.must_revalidate,
                    now().secs_since_epoch(),
                    size,
                ],
            )
            .map_err(sql)?;
        let used = self.used.load(Ordering::Relaxed);
        let used = used.saturating_sub(before.unwrap_or(0).max(0) as u64) + size as u64;
        self.used.store(used, Ordering::Relaxed);
        self.evict()
    }

    /// A copy the server said is still current: its dates and validators
    /// from the answer, its data as kept.
    fn renew(&mut self, key: &str, entry: &Entry) -> Result<()> {
        self.db
            .execute(
                "UPDATE kept SET modified = ?2, etag = ?3, expires = ?4, must_revalidate = ?5, used = ?6
                 WHERE key = ?1",
                params![
                    key,
                    entry.modified.map(Timestamp::secs_since_epoch),
                    entry.etag,
                    entry.caching.expires.map(Timestamp::secs_since_epoch),
                    entry.caching.must_revalidate,
                    now().secs_since_epoch(),
                ],
            )
            .map_err(sql)?;
        Ok(())
    }

    /// Past the limit, the copies used longest ago go until the cache
    /// is a tenth under it, so a run of new tiles doesn't evict at each.
    fn evict(&mut self) -> Result<()> {
        if self.used.load(Ordering::Relaxed) <= self.most {
            return Ok(());
        }
        let target = self.most / 10 * 9;
        while self.used.load(Ordering::Relaxed) > target {
            let oldest: Vec<(String, i64)> = {
                let mut q = self
                    .db
                    .prepare("SELECT key, size FROM kept ORDER BY used LIMIT 256")
                    .map_err(sql)?;
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(sql)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(sql)?
            };
            if oldest.is_empty() {
                self.used.store(0, Ordering::Relaxed);
                break;
            }
            let tx = self.db.transaction().map_err(sql)?;
            let mut used = self.used.load(Ordering::Relaxed);
            for (key, size) in oldest {
                if used <= target {
                    break;
                }
                tx.execute("DELETE FROM kept WHERE key = ?1", params![key])
                    .map_err(sql)?;
                used = used.saturating_sub(size.max(0) as u64);
            }
            tx.commit().map_err(sql)?;
            self.used.store(used, Ordering::Relaxed);
        }
        Ok(())
    }

    fn clear(&mut self) -> Result<()> {
        self.db.execute("DELETE FROM kept", []).map_err(sql)?;
        self.used.store(0, Ordering::Relaxed);
        self.db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")
            .map_err(sql)?;
        Ok(())
    }
}

fn sql(e: rusqlite::Error) -> Error {
    Error(format!("the tile cache: {e}"))
}

/// What a served request can be told: [`ResourceRequest`]'s answers,
/// apart from it so a test can stand in.
pub(crate) trait Answer: Send + 'static {
    fn respond(self: Box<Self>, response: Response);
    /// Back to the library, to load as it would without the cache.
    fn pass_through(self: Box<Self>);
    /// `cancelled` runs if the requester lets go before an answer.
    fn on_cancel(&self, cancelled: Box<dyn FnOnce() + Send>);
}

impl Answer for ResourceRequest {
    fn respond(self: Box<Self>, response: Response) {
        let _ = ResourceRequest::respond(*self, response);
    }

    fn pass_through(self: Box<Self>) {
        let _ = ResourceRequest::pass_through(*self);
    }

    fn on_cancel(&self, cancelled: Box<dyn FnOnce() + Send>) {
        let _ = ResourceRequest::on_cancel(self, cancelled);
    }
}

/// The runtime's resource provider: the cache [`crate::Net`] holds, if
/// any, in front of an online file source of our own.
pub(crate) struct Cached {
    pub(crate) cache: Arc<RwLock<Option<Arc<TileCache>>>>,
    pub(crate) online: Arc<dyn FileSource>,
    pub(crate) status: Arc<NetworkStatus>,
}

impl Cached {
    fn current(&self) -> Option<Arc<TileCache>> {
        self.cache.read().ok().and_then(|c| c.clone())
    }
}

impl ResourceProvider for Cached {
    fn serves(&self, kind: Kind, url: &str) -> bool {
        kept_kind(kind) && is_http(url) && self.current().is_some()
    }

    fn request(&self, request: ResourceRequest) {
        let Some(cache) = self.current() else {
            let _ = request.pass_through();
            return;
        };
        let resource = request.resource().clone();
        let offline = self.status.get() == Status::Offline;
        serve(
            cache,
            Arc::clone(&self.online),
            resource,
            offline,
            Box::new(request),
        );
    }
}

/// Answers `resource` from `cache`, or through `online` and keeps what
/// comes back. `offline` asks the network nothing.
pub(crate) fn serve(
    cache: Arc<TileCache>,
    online: Arc<dyn FileSource>,
    resource: Resource,
    offline: bool,
    answer: Box<dyn Answer>,
) {
    let key = key_of(&resource.url);
    let lookup = Arc::clone(&cache);
    lookup.lookup(key.clone(), move |kept| {
        let now = now();
        match kept {
            Some(entry) if entry.caching.is_fresh(now) => answer.respond(entry.response()),
            Some(entry) if offline && entry.caching.is_usable(now) => {
                answer.respond(entry.response());
            }
            // The library's own loading says what offline means for a
            // request with no copy here.
            _ if offline => answer.pass_through(),
            kept => fetch(cache, online, resource, key, kept, answer),
        }
    });
}

/// The network's request for a served one, let go of once answered or
/// once the requester lets go.
#[derive(Default)]
struct Slot {
    request: Option<Request>,
    done: bool,
}

fn retire(slot: &Mutex<Slot>) {
    let request = slot.lock().ok().and_then(|mut s| {
        s.done = true;
        s.request.take()
    });
    drop(request);
}

fn fetch(
    cache: Arc<TileCache>,
    online: Arc<dyn FileSource>,
    resource: Resource,
    key: String,
    kept: Option<Entry>,
    answer: Box<dyn Answer>,
) {
    let mut ask = resource;
    if let Some(entry) = &kept {
        ask.prior_data.clone_from(&entry.data);
        ask.prior_etag.clone_from(&entry.etag);
        ask.prior_modified = entry.modified;
        ask.prior_caching = entry.caching;
    }
    if ask.storage_policy == StoragePolicy::Volatile {
        // Nothing of it to keep: the library loads it as ever.
        answer.pass_through();
        return;
    }
    let slot = Arc::new(Mutex::new(Slot::default()));
    let cancelled = Arc::clone(&slot);
    answer.on_cancel(Box::new(move || retire(&cancelled)));
    let waiting = Arc::new(Mutex::new(Some(answer)));
    let answered = Arc::clone(&slot);
    let keep = Arc::clone(&cache);
    let (request, responder) = Request::new(move |response| {
        let Some(answer) = waiting.lock().ok().and_then(|mut a| a.take()) else {
            return;
        };
        // Not let go of here, inside its own callback: on the cache's
        // thread, after.
        let answered = Arc::clone(&answered);
        keep.then(move || retire(&answered));
        settle(&keep, &key, kept.as_ref(), response, answer);
    });
    online.load(&ask, responder);
    let late = match slot.lock() {
        Ok(mut s) if !s.done => {
            s.request = Some(request);
            None
        }
        _ => Some(request),
    };
    drop(late);
}

/// What the network's `response` makes of a request whose copy here was
/// `kept`.
fn settle(
    cache: &TileCache,
    key: &str,
    kept: Option<&Entry>,
    mut response: Response,
    answer: Box<dyn Answer>,
) {
    if let Some(error) = &response.error {
        match kept {
            Some(entry) if entry.caching.is_usable(now()) => answer.respond(entry.response()),
            // An answer that another try won't change.
            _ if matches!(error.reason, Reason::NotFound | Reason::Other) => {
                answer.respond(response);
            }
            _ => answer.pass_through(),
        }
        return;
    }
    if response.not_modified && response.data.is_none() {
        // A 304 for a copy with no data: the kept empty answer, or the
        // requester's own.
        match kept {
            Some(entry) => {
                let mut renewed = entry.clone();
                renewed.caching = response.caching;
                renewed.modified = response.modified.or(entry.modified);
                renewed.etag = response.etag.clone().or_else(|| entry.etag.clone());
                cache.renew(key.to_string(), renewed.clone());
                answer.respond(renewed.response());
            }
            None => answer.respond(response),
        }
        return;
    }
    if response.prior {
        // A 304 that delivered the copy kept here.
        cache.renew(key.to_string(), Entry::of(&response));
        // The requester didn't carry this copy: to it, it's new.
        response.prior = false;
    } else if !response.no_store {
        cache.put(key.to_string(), Entry::of(&response));
    }
    answer.respond(response);
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use mln_rs::mln_engine::storage::Responder;
    use mln_rs::mln_engine::storage::response::ResourceError;

    use super::*;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// A cache in a folder of its own, gone after the test.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("greycard-tile-cache-{}-{n}", std::process::id()));
            greycard_core::testing::remove_dir_retry(&dir);
            Dir(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join("deeper").join("cache.db")
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            greycard_core::testing::remove_dir_retry(&self.0);
        }
    }

    /// The network, as scripted: each load takes the next answer, or
    /// waits with none left.
    #[derive(Default)]
    struct Fake {
        asked: Mutex<Vec<Resource>>,
        answers: Mutex<VecDeque<Response>>,
        held: Mutex<Vec<Responder>>,
    }

    impl Fake {
        fn answering(answers: impl IntoIterator<Item = Response>) -> Arc<Fake> {
            Arc::new(Fake {
                answers: Mutex::new(answers.into_iter().collect()),
                ..Fake::default()
            })
        }

        fn asked(&self) -> Vec<Resource> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl FileSource for Fake {
        fn load(&self, resource: &Resource, responder: Responder) {
            self.asked.lock().unwrap().push(resource.clone());
            match self.answers.lock().unwrap().pop_front() {
                Some(response) => responder.send(response),
                None => self.held.lock().unwrap().push(responder),
            }
        }

        fn can_request(&self, _: &Resource) -> bool {
            true
        }
    }

    #[derive(Debug)]
    enum Said {
        Responded(Response),
        Passed,
    }

    type Cancel = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

    struct Probe {
        said: mpsc::Sender<Said>,
        cancel: Cancel,
    }

    impl Answer for Probe {
        fn respond(self: Box<Self>, response: Response) {
            let _ = self.said.send(Said::Responded(response));
        }

        fn pass_through(self: Box<Self>) {
            let _ = self.said.send(Said::Passed);
        }

        fn on_cancel(&self, cancelled: Box<dyn FnOnce() + Send>) {
            *self.cancel.lock().unwrap() = Some(cancelled);
        }
    }

    /// Serves `url` as a tile and waits for what it is told.
    fn ask(cache: &Arc<TileCache>, online: &Arc<Fake>, url: &str, offline: bool) -> Said {
        let (said, cancel) = ask_later(cache, online, url, offline);
        let _ = cancel;
        said.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn ask_later(
        cache: &Arc<TileCache>,
        online: &Arc<Fake>,
        url: &str,
        offline: bool,
    ) -> (mpsc::Receiver<Said>, Cancel) {
        let (tx, rx) = mpsc::channel();
        let cancel: Cancel = Arc::default();
        let mut resource = Resource::image(url);
        resource.kind = Kind::Tile;
        let online: Arc<dyn FileSource> = Arc::clone(online) as Arc<dyn FileSource>;
        serve(
            Arc::clone(cache),
            online,
            resource,
            offline,
            Box::new(Probe {
                said: tx,
                cancel: Arc::clone(&cancel),
            }),
        );
        (rx, cancel)
    }

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_secs(now().secs_since_epoch() + secs)
    }

    fn tile(bytes: &[u8], expires: i64) -> Response {
        Response {
            data: Some(Arc::new(bytes.to_vec())),
            etag: Some("\"v1\"".into()),
            caching: Caching {
                expires: Some(at(expires)),
                must_revalidate: false,
            },
            ..Response::default()
        }
    }

    fn failed(reason: Reason) -> Response {
        Response {
            error: Some(Box::new(ResourceError::new(reason, "no"))),
            ..Response::default()
        }
    }

    fn data(said: Said) -> Vec<u8> {
        match said {
            Said::Responded(r) => r.data.map(|d| d.to_vec()).unwrap_or_default(),
            Said::Passed => panic!("passed through"),
        }
    }

    /// Waits until the cache's thread has done what was queued.
    fn settled(cache: &TileCache) {
        cache.wait(|_| ()).unwrap();
    }

    const URL: &str = "https://tiles.example/v3/1/2/3.pbf?key=secret";

    #[test]
    fn a_key_in_the_url_is_not_part_of_the_name_kept_under() {
        assert_eq!(
            key_of("https://a.b/t/1/2/3.pbf?key=one"),
            key_of("https://a.b/t/1/2/3.pbf?key=two")
        );
        assert!(!key_of(URL).contains("secret"));
    }

    #[test]
    fn a_tile_fetched_once_is_answered_from_disk_after() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let online = Fake::answering([tile(b"abc", 3600)]);
        assert_eq!(data(ask(&cache, &online, URL, false)), b"abc");
        settled(&cache);
        assert_eq!(data(ask(&cache, &online, URL, false)), b"abc");
        assert_eq!(online.asked().len(), 1, "the second came from disk");
        assert!(cache.used() > 3);
        // And after the file is opened again, as in the next run.
        drop(cache);
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        assert_eq!(data(ask(&cache, &online, URL, true)), b"abc");
    }

    #[test]
    fn a_stale_copy_is_asked_for_with_its_etag_and_a_304_renews_it() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let not_modified = Response {
            not_modified: true,
            caching: Caching {
                expires: Some(at(3600)),
                must_revalidate: false,
            },
            ..Response::default()
        };
        // The fake answers as the online source does: a 304 delivers the
        // copy the request carried.
        let delivered = Response {
            data: Some(Arc::new(b"old".to_vec())),
            prior: true,
            ..not_modified.clone()
        };
        let online = Fake::answering([tile(b"old", -10), delivered]);
        ask(&cache, &online, URL, false);
        settled(&cache);
        let Said::Responded(r) = ask(&cache, &online, URL, false) else {
            panic!("passed through");
        };
        assert_eq!(r.data.unwrap().as_slice(), b"old");
        assert!(!r.prior, "to the requester the copy is new");
        let asked = online.asked();
        assert_eq!(asked[1].prior_etag.as_deref(), Some("\"v1\""));
        assert_eq!(
            asked[1].prior_data.as_deref().map(Vec::as_slice),
            Some(&b"old"[..])
        );
        settled(&cache);
        // Renewed: fresh now, so the network isn't asked again.
        assert_eq!(data(ask(&cache, &online, URL, false)), b"old");
        assert_eq!(online.asked().len(), 2);
    }

    #[test]
    fn when_the_network_fails_a_stale_copy_answers_unless_it_must_revalidate() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let online = Fake::answering([tile(b"old", -10), failed(Reason::Connection)]);
        ask(&cache, &online, URL, false);
        settled(&cache);
        assert_eq!(data(ask(&cache, &online, URL, false)), b"old");

        let strict = "https://tiles.example/strict.pbf";
        let mut must = tile(b"x", -10);
        must.caching.must_revalidate = true;
        let online = Fake::answering([must, failed(Reason::Connection)]);
        ask(&cache, &online, strict, false);
        settled(&cache);
        assert!(matches!(ask(&cache, &online, strict, false), Said::Passed));
    }

    #[test]
    fn offline_the_network_is_never_asked() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let online = Fake::answering([tile(b"old", -10)]);
        ask(&cache, &online, URL, false);
        settled(&cache);
        // A stale copy answers; a request with none goes back to the
        // library, whose loading knows it is offline.
        assert_eq!(data(ask(&cache, &online, URL, true)), b"old");
        assert!(matches!(
            ask(&cache, &online, "https://tiles.example/none.pbf", true),
            Said::Passed
        ));
        assert_eq!(online.asked().len(), 1);
    }

    #[test]
    fn a_failure_with_no_copy_goes_back_to_the_library_unless_final() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let online = Fake::answering([failed(Reason::Server), failed(Reason::NotFound)]);
        assert!(matches!(ask(&cache, &online, URL, false), Said::Passed));
        let Said::Responded(r) = ask(&cache, &online, URL, false) else {
            panic!("passed through");
        };
        assert_eq!(r.error.unwrap().reason, Reason::NotFound);
        settled(&cache);
        assert_eq!(cache.used(), 0, "no error is kept");
    }

    #[test]
    fn what_the_server_says_not_to_store_is_not_kept() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let mut once = tile(b"abc", 3600);
        once.no_store = true;
        let online = Fake::answering([once, tile(b"def", 3600)]);
        assert_eq!(data(ask(&cache, &online, URL, false)), b"abc");
        settled(&cache);
        assert_eq!(data(ask(&cache, &online, URL, false)), b"def");
        assert_eq!(online.asked().len(), 2);
    }

    #[test]
    fn past_the_limit_the_copies_used_longest_ago_go() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 10_000).unwrap());
        let big = vec![7u8; 3000];
        let urls: Vec<String> = (0..5)
            .map(|i| format!("https://t.example/{i}.pbf"))
            .collect();
        let online = Fake::answering(urls.iter().map(|_| tile(&big, 3600)));
        for url in &urls {
            ask(&cache, &online, url, false);
            settled(&cache);
        }
        assert!(cache.used() <= 10_000, "{}", cache.used());
        // The last is kept, the first is not.
        let none = Fake::answering([]);
        assert_eq!(data(ask(&cache, &none, &urls[4], true)), big);
        assert!(matches!(ask(&cache, &none, &urls[0], true), Said::Passed));
        // A lower limit lets more go.
        cache.set_limit(4000);
        settled(&cache);
        assert!(cache.used() <= 4000, "{}", cache.used());
    }

    #[test]
    fn clear_lets_every_copy_go() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        let online = Fake::answering([tile(b"abc", 3600)]);
        ask(&cache, &online, URL, false);
        settled(&cache);
        assert!(cache.used() > 0);
        cache.clear().unwrap();
        assert_eq!(cache.used(), 0);
        assert!(matches!(ask(&cache, &online, URL, true), Said::Passed));
    }

    #[test]
    fn a_request_let_go_of_lets_its_network_request_go() {
        let dir = Dir::new();
        let cache = Arc::new(TileCache::open(&dir.file(), 1 << 20).unwrap());
        // No answer: the network's request waits.
        let online = Fake::answering([]);
        let (said, cancel) = ask_later(&cache, &online, URL, false);
        settled(&cache);
        let held = online.held.lock().unwrap().pop().unwrap();
        assert!(!held.is_cancelled());
        let cancelled = cancel.lock().unwrap().take().unwrap();
        cancelled();
        assert!(held.is_cancelled());
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn only_kinds_whose_text_carries_no_key_are_served() {
        assert!(kept_kind(Kind::Tile) && kept_kind(Kind::Glyphs));
        assert!(!kept_kind(Kind::Style) && !kept_kind(Kind::Source));
        assert!(is_http("HTTPS://a.b/c") && !is_http("pmtiles://file:///x"));
    }
}

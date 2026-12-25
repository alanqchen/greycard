# §1048. mln-rs 0.0.24, and tiles kept in memory (2026-12-07)

**The bump.** mln-rs 0.0.21 to 0.0.24. Two things moved for us: the
screen point is `mln_style::geometry::Point` now that the `geometry`
re-export is gone, and SQLite became a feature of its own
(`sqlite-cache`, with `memory-cache` beside it), on by default.

**Its SQLite and ours.** mln-rs-engine 0.0.22 and later take rusqlite
`>=0.39, <0.41`. The cap is upstream's #1271: rusqlite 0.41 calls
SQLite functions that the system SQLite of iOS 15 and macOS 14 lacks,
and mln-rs links the system's on Apple platforms. We are on rusqlite
0.41 for RUSTSEC-2026-0459 (§622), and rusqlite 0.40 bundles SQLite
3.53.2, which the advisory covers. `libsqlite3-sys` links `sqlite3`,
so one build has one version, and the two ranges don't meet. Upstream's
answer for an app in our place (#1384, #1385) is to turn the feature
off and cache tiles itself, so we don't ask for the range to widen.

**Memory alone, for now.** Built with `memory-cache` and without
`sqlite-cache`, mln-rs keeps what it fetches in memory, to its default
of 50 MB, and has no cache file: `cache_path` is refused. The map
fetches a place again in each run. Settings › Map's cache group, its
limit and Clear, is hidden until tiles are kept on disk again; the
limit typed before stays in the settings. The `map-tiles.db` an
earlier version filled is deleted at start, so it doesn't sit there
unused.

**Our own cache, next.** mln-rs's resource provider
(`Runtime::set_resource_provider`) sees each network request after its
memory cache misses. A provider of ours, on our rusqlite, keeps the
answers on disk, revalidates stale ones with their ETag or date, and
evicts the least used past the limit, so the group comes back. A
request handed back to the library comes back without its bytes, so
the provider fetches for itself, and the offline lock (§1036) is then
ours whole. Each runtime still gets our own `NetworkStatus`: without
one, 0.0.24 follows the system's reachability, which would put the map
online without the user's yes.

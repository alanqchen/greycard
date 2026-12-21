# §1015. A tile cache of our own (2026-12-07)

**Why ours.** mln-rs's cache file needs a rusqlite older than the one we
keep for RUSTSEC-2026-0459, so since §1014 mln-rs keeps tiles in memory
alone. The disk cache comes back as ours, on our rusqlite, in
`map-cache.db` beside the thumbnails. The file mln-rs filled,
`map-tiles.db`, is deleted at start; the new one starts empty, so a
place is fetched once more.

**Where it sits.** mln-rs's resource provider
(`Runtime::set_resource_provider`) sees each network request its memory
cache didn't answer. Ours answers from disk when the copy is fresh.
Otherwise it fetches through an `OnlineFileSource` of its own, so the
HTTP, its caching headers and its 304s are mln-rs's code, not a second
copy of it. That source has the map's network status and the guard as
its transform, the same two locks as the runtime's (§1002): offline,
nothing goes out, and only hosts agreed to are asked. What comes back is
kept unless the server says `no-store` or the resource is volatile. A
stale copy is asked for with its ETag or date, and a 304 renews it.

**Answered once.** The library's own loading goes on answering a
request: it retries after an error, and asks again when a copy expires.
A provider answers once. So when the network fails, a stale copy here
answers, unless the server said it must revalidate; with none, the
request goes back to the library (`pass_through`), which loads it as it
would have, retries and all, and only that answer isn't kept. A 404
answers as it is: another try won't change it. Offline, the network is
never asked: a usable copy answers, and anything else goes back to the
library, whose loading knows what offline means. A requester that lets
go lets the network's request go.

**What isn't kept.** Styles and TileJSON: a keyed provider's carry the
user's key in their text, and the key belongs in the credential store,
not a cache file. Tiles, glyphs, sprites and images are kept. A key in a
request's URL is left out of the name a copy is kept under, so a new key
finds the same copies. With no network, then, a map whose style is a
provider's draws only the built-in base; a provider's style is loaded
before any tile of it is asked for.

**The limit.** Settings › Map's limit counts the bytes kept, the data and
a little for each row. Past it, the copies used longest ago go, until
the cache is a tenth under, so a run of new tiles doesn't evict at
each. Clear deletes every row and gives the file's space back. A thread
of the cache's own does the file's work, so a lookup never holds up the
library's thread that asked. METADATA's small map shares the cache:
there is one connection to the file, so nothing is written twice.

Tests: against a scripted network, a tile fetched once is answered from
disk after, and after the file is opened again; a stale copy is asked
for with its ETag and renewed by a 304; a failure answers with a stale
copy, or goes back to the library; offline, nothing is asked; `no-store`
isn't kept; the limit evicts the least used; Clear empties; a request
let go of lets its network request go.

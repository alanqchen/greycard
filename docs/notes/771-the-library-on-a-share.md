# §771. The library on a share: previews, a raw cache, and an outbox (2026-11-28)

A plan, agreed in outline and not yet built. It answers how greycard
should work when the raws live on a NAS or another slow disk, and
several machines open them.

## The shape: the folders as the server, each machine a client

The model asked for is a client and a server, like an app that keeps
a local copy of a remote database. The server is the source: the
raws and their `.gcd` sidecars, on a NAS or an internal drive. Each
machine is a client with a local SQLite database it can query
quickly, and local copies of what it needs to show and edit.

Most of that is already in place:

| Piece | Today |
|---|---|
| The source is the truth | Raws and sidecars (§72); no database crosses machines (§233) |
| A local database to query | Each machine's `library.sqlite` in its local data folder (§160) |
| Works with the source offline | The grid and the filter from the index's rows; an offline root greyed (§207) |
| Local pictures | Edited thumbnails (§270, §285); a 2048 px preview a frame (§210, §215) |
| Changes from other machines | A network root is polled at launch and every 10 minutes (§188) |
| Writes waiting for the source | `pending` and `archive_writes`, for a shoot with an archive copy only (§233) |
| Two writers on one sidecar | Meta joined by field times; an edit kept beside as `.gcd.other` (§722) |

What is not: a picture that shows the edit at screen size, the raw
kept locally, every save landing locally first, and the collections
and stacks shared between machines.

**Not one SQLite file on the share.** SQLite needs file locks and,
under WAL, a shared-memory file, which SMB and NFS do not give
reliably. Two machines writing one file over a share can corrupt it.
Lightroom Classic refuses a catalog on a network drive for the same
reason.

**Not a server we require.** A database or a greycard service on the
NAS would give real transactions, but it would make the folders
stop being the truth, ask the user to run something on the NAS, and
end editing on a laptop away from it. Edits made offline would still
need merging. An agent on the NAS that only *tells* clients what
changed is fine as an option later (step 9). The folders stay readable
without it.

**The index stays a cache.** Everything added to `library.sqlite` can
be rebuilt from the folders, the sidecars, and the collection and
stack files. The outbox (step 5) is the one thing that cannot, so it
lives in a file of its own beside the index, not in it.

## Lightroom's previews, for comparison

From what is known of Lightroom, not checked against Adobe's current
documentation:

- *Lightroom Classic.* Standard previews (screen size, with the edit);
  1:1 previews (full size, discarded after a set time); Smart Previews
  (a lossy DNG at 2560 px on the long edge, editable with the original
  offline, and optionally used in place of the original for speed);
  the Camera Raw cache (partly processed data of recently opened raws,
  so Develop loads faster); the next and previous photo loaded ahead
  in Develop. It keeps no local copy of a raw.
- *Lightroom (the cloud app).* A setting to store a copy of every
  original locally, and "Store Album Locally" or "Make Available
  Offline" per album.

Greycard's 2048 px preview is LrC's Standard preview without the
edit. Steps 2 to 4 and 6 fill the rest.

## The steps, in order

**1. Width and height in the index.** Two columns in `files`, the
picture's size before any turn, so the shown size is worked out with
the turns the row already holds. The first pass's metadata read
(§491) should already have the size from the decoder, so no file is
read again; to confirm per format, and against the crop a raw's
default crop makes. The schema bumps and an older index is rebuilt,
as §160 does for every change. Gives a grid laid out by aspect without a decode,
and `width:`, `height:`, `orientation:` and megapixel terms for the
filter.

**2. The local preview shows the edit.** Today the 2048 px preview is
the camera's JPEG with nothing of the edit (§210), so a frame culled
after an edit looks unedited in the loupe. Make it through the reduced
develop the edited thumbnails use (§285), at 2048, keyed as they are
by the edit (`develop_key`), and make it again when the edit changes,
on the same queue and behind the thumbnails. A frame with no edit
keeps the camera's JPEG, which costs nothing to make. Open: whether
the reduced develop at 2048 holds up against the full develop at that
size, which wants a measurement on a few edited frames before it
ships.

**3. Develop opens on the local preview.** A frame opened in Develop
from a network root shows its local preview at once while the raw is
read and developed, and an offline frame shows it with "the original
is not reachable" in place of nothing. A placeholder only: the fit
view at rest is still the export (§90, §115), so the full develop
replaces it when it lands, and nothing can be edited on it. Waits on
step 2, or it shows an unedited picture over an edited frame.

**4. A local raw cache.** Raws copied into a local cache keyed by the
content hash (§72), with a size limit in settings and the
least-recently used dropped first. Filled three ways: the frames on
either side of the open one, ahead of the arrow; a folder's
right-click "Keep offline", which pins its raws until it is taken off;
and every raw opened in Develop. A cached copy is used only while it
still matches the source by size, mtime and the head hash, and the
source is read when it does not. Its pixels are the original's, so
nothing about the develop or the export changes. Gives the open of a
NAS frame the cost of a local one, and full editing away from the NAS
for a folder kept offline. Open: the default size (raws are 25 to
110 MB, so a shoot is gigabytes), and where the cache's part files go
while a copy is in flight.

**5. The outbox.** Every sidecar save lands first in a local file
(the outbox, beside the index, its own schema version, never dropped
with the index), and a queue on the network lane (§215) delivers it
to the source's sidecar when the root answers, through §722's check.
The status line counts what waits ("3 edits not yet on Archive"), as
§233's does for the archive's copy, and a quit with any waiting
warns. `pending` and `archive_writes` become this outbox's first users.
Gives a save that never waits on a share, and offline edits (step 4
or 6) that reach the NAS by themselves. The cost: a second place
where the newest edit can be, so a laptop wiped before it syncs loses
what waited, and a folder backup does not hold it. More edits made
apart also means more joins, so this waits on §724's join by heads
(step 7 below).

**6. An editable offline proxy.** A linear DNG at about 2560 px,
through rawler's DNG writer, made per folder on request. Develop edits
on it when the original is missing and says so in the view; an export
always waits for the original. Every op whose result depends on the
scale needs a rule on the proxy: the capture and output sharpen, the
learned denoiser, the AI masks, repair and fill, and the lens
corrections. Waits on step 4 being measured: if a kept-offline folder
of raws is small enough on real disks, the proxy is not worth what
it costs.

**7. Safer editing from several machines.**
- §724's join by heads (its step 7; §734 built the rest of schema 10
  but not this). It turns a `.gcd.other` into a merge with a conflict
  copy only when both heads moved.
- An open frame's sidecar read again when another machine changes it,
  rather than found at our next save. The library track's line on an
  edit arriving when its frame or folder is opened (§244) is the same
  item.
- The open folder looked at more often than the whole root's
  10-minute pass.

**8. Collections and stacks shared between machines.** Their files
move from each machine's data folder (§273, §334) to a `.greycard/`
at the root they belong to, or stay local for a collection that spans
roots. Each is already one small file with a random id, referring to
pictures by hash. A delete leaves a tombstone, or another machine
brings the file back.

**9. Later, if wanted.** The shelf's bases (§378) kept on disk for a
few recent frames (a 45 MP base is about 270 MB, so not
library-wide); 1:1 previews for checking focus offline; an optional
agent on the NAS that tells clients what changed, in place of the
poll.

## Order of work

Steps 1 to 3 first: small, little risk, and the first thing anyone on
a NAS notices. Then 4. Then §724's join, with 5 and 8 after it. Step 6
only if step 4's disk use is a problem in practice.

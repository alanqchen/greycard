# §1032. mln-rs 0.0.26, and the map on the window's thread (2026-12-14)

**The bump.** mln-rs 0.0.24 to 0.0.26. In 0.0.25 upstream took out
the runtime that §1014 built on (maplibre/mln-rs#1565 to #1569, planned
in sargunv/mln-rs#18). A map used to live on a thread of the
library's, with its drawing on a second one, and every call to it was
a message and a wait. Now a `Context` holds what maps share (the
workers, the network, the cache) and owns no thread, and a `Map` is a
plain value that its owner drives: it takes in what the workers
finished (`process_events`), draws when something changed (`render`),
and calls a waker when its workers have something new.

**Why upstream did it.** Nearly all of a frame's work (placement,
layers, upload, draw) ran on the drawing thread already, and tiles,
text and the network ran on workers. The map's own thread mostly moved
the camera, so the two threads cost queues, waits and sequence
numbers while taking no real work off anyone. MapLibre GL JS and
MapLibre Native on iOS run the map and its drawing on one thread too.
The runtime with a thread of the library's is still there for the C
API, but it is no longer published, so a Rust app drives its map.

**On the window's thread, for now.** The live map is owned and driven
on the window's thread, as upstream means it to be. This is the least
code: calls that were a message and a wait (a camera move, the pins, a
hit test) are plain calls now. What it costs is that a frame's
placement and drawing run on the thread that draws the rest of the
window, where before they ran beside it. A slow frame would hold up
the panels and the strip for as long as it takes. If that shows, the
map moves to a thread of ours with a queue in front of it, which is
about the same work then as now.

**How it is driven.** `MapView::pump` draws a frame if the map changed,
takes in its events, and takes the newest finished frame, as before.
A wake asks for a pump: the map's workers call it, and so does each
call here that changes the map, since the map's own calls don't. The
wakes between two pumps ask for one pump, not one each. While the map
moves on its own (a glide, a fade, labels waiting to be placed) a pump
says when the next is due, and the window sets a timer for it. The
still map draws with `render_still`, which waits on its own loads, so
it stays on its thread.

**A host's style.** A view whose style is a host's document was loaded
by the map on a thread of its own and read back. Now the document is
fetched through the context's own file source, so it passes the same
guard and cache as a tile, on a thread of its own, and the map is given
it on the window's thread. A cluster's photos are read from the
frames' source in the style, as the runtime read them from the source
it last drew.

**Measured, against a budget for slower machines.** Each frame drawn
is timed on the window's thread, and every five seconds of drawing (60
frames at the least) the log has a line: "map: frames on the window's
thread: N frames, median, p95, max". ACH-FN, where it is tried, is much
faster than most of the machines greycard runs on, so a frame that
looks smooth there proves little. The bar there is a p95 under 4 ms, a
quarter of a frame at 60 Hz, so a machine three or four times slower
still fits. Over it, the map moves to its own thread. The line counts
the window's thread only: the GPU's share of a frame is not in it.

**A test brought up to date.** The online test of the free views asked
for a Terrain style, which the free provider has never drawn, and
failed on 0.0.24 too. It skips the views a provider doesn't draw.

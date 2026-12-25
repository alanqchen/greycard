# §1066. mln-rs 0.0.26, and the map on a thread of its own (2026-12-14)

**The bump.** mln-rs 0.0.24 to 0.0.26. In 0.0.25 upstream took out
the runtime that §1048 built on (maplibre/mln-rs#1565 to #1569, planned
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

**First on the window's thread, then on its own.** The live map was
first owned and driven on the window's thread, as upstream means it to
be, since that was the least code: calls that were a message and a
wait became plain calls. What it cost is that a frame's placement and
drawing ran on the thread that draws the rest of the window, so a slow
frame held up the panels and the strip for as long as it took. The
plan was to measure it and move the map to a thread of ours if it went
over a budget (below). It went over, and fast zooming stuttered where
0.0.24 had been smooth, so the map has a thread of its own.

**How it is driven.** The map's thread makes the map (a `Map` can't
move between threads, so it is made where it lives) and keeps it. The
window's calls on `MapView` are asks sent to that thread: a camera
move, the pins, a pin's picture, a new ring at a new size. Each round
the thread takes in every ask waiting, then draws a frame if the map
changed, so the scroll notches made during one slow frame are one zoom
on the next frame, not a frame each. It draws a frame only once the
window has taken the last one. Drawing on every ask, it drew about 290
frames a second while panning on ACH-FN, against the window's 110 or
so: frames nobody saw, which cost the GPU the window shares as much
as the ones shown, and over New York's 3D buildings the window fell to
about 60 frames a second with it. The map's workers wake the thread
when they finish something. While the map moves on its own (a glide,
a fade, labels waiting to be placed) the thread draws again when the
map says it is due. A finished frame is left for the window, which is
woken, takes the newest in `MapView::pump` and shows it. The frame the
window shows and the newest one it hasn't taken stay held, and the
thread gives the rest back to the map before it draws. The still map
draws with `render_still`, which waits on its own loads, so it stays
on its thread.

**Where things are, on the window's side.** The lasso, the stack's
card, a drop and a seek ask where a place is drawn or what place is
under a point, often while the map moves. Asking the map's thread
would mean waiting on a frame. The window keeps a map of its own
instead, with no style and nothing to draw into, set to the camera of
each frame it shows, and asks that one: the answers agree with what is
on the screen and come at once. The camera the window keeps for the
next run is that frame's too. A hit test asks the map's thread, since
only the map knows what it drew. On a press the window waits for the
answer, a frame at most. The pointer's moves over the map ask too,
many times a frame, and waiting on each would hold the window for as
long as a frame takes to draw. So a move asks without waiting, one
question out at a time and the newest point kept for when the answer
comes, and the answer arrives with a wake as a frame does. Setting a
style waits too, to know whether it took.

**A host's style.** A view whose style is a host's document was loaded
by the map on a thread of its own and read back. Now the document is
fetched through the context's own file source, so it passes the same
guard and cache as a tile, on a thread of its own, and the map is given
it on the window's thread. A cluster's photos are read from the
frames' source in the style, as the runtime read them from the source
it last drew.

**Measured, against a budget for slower machines.** Each frame drawn
is timed, and every five seconds of drawing (60 frames at the least)
the log has a line: "map: frames on the map's thread: N frames,
median, p95, max". ACH-FN, where it is tried, is much faster than
most of the machines greycard runs on, so a frame that looks smooth
there proves little. The bar for the window's thread was a p95 under
4 ms, a quarter of a frame at 60 Hz, so a machine three or four times
slower would still fit. The GPU's share of a frame is not in it. Fast
panning and zooming over a city on ACH-FN gave a median of 1 to 6 ms,
a p95 of 3.6 to 14.5 ms and frames of up to 62 ms, and 90 ms in an
earlier run: the frames that bring in a zoom's new tiles. On its own
thread a frame like that still comes late, but the window goes on
meanwhile.

**Quitting.** The context's network keeps a thread, which is joined as
the network drops. Left to the window's thread-locals, it dropped as
the process exited, and on Windows, where the other threads are
already stopped by then, the join panicked on every quit. The window
now lets the map, the device and the network go as it closes, while
the process still runs. Dropping the view doesn't wait for the map's
thread, which lets the map go on its own. The window's close does wait,
for a quarter of a second at most, so that the thread is not still
drawing on the window's device while the process goes down. A thread
that takes longer is left, as before.

**A thread that stopped.** If the map's thread panics, the window keeps
its last frame. The first ask after it says so in the log, and the
ones after are dropped without a line each.

**A test brought up to date.** The online test of the free views asked
for a Terrain style, which the free provider has never drawn, and
failed on 0.0.24 too. It skips the views a provider doesn't draw.

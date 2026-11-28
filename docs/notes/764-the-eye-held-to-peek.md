# §764. The eye held to peek (2026-11-27)

A section's eye (§757) flips it with a click, and the flip is a step
of the history. Held, it peeks instead: after 250 ms the section is
developed flipped for the view alone, and on release the panel's own
edit is developed again. A peek records nothing and saves nothing,
and the eye's switch is not moved; the release that ends one is not
taken for a click. It is Develop's alone; on the Masks tab the
sections are a mask's, and a hold there does nothing yet.

**How.** The window's `section-peeked(name, on)` comes from each
switchable section's slot. Rust flips the section's switch property,
reads the edit as the panel makes it (`read_edit`, so every section
maps the way it always has), flips the property back, and sends that
edit to the worker at a new generation, as a slider's move goes
(`panel::edit::install_peek`).

**Not measured yet.** The plan asked how long a 45 MP raw at fit takes
from the flip to its frame before building this, since a peek is
only worth having if it is quick, and the roadmap's kept render (the
last develop held when a section is switched) would make it so. This
machine had no such raw. `--time-eye N` measures it, as
`--time-sharpen` does a slider: it flips Light N times and prints the
mean. Over about 150 ms, the kept render is the next step, and the
peek is built on it without change to the window's side.

**The click before the release.** As first built, a hold in the app
flipped the section for good. The panel scrolls, and Slint's Flickable
holds a press back 100 ms to see whether it turns into a drag, then
replays it to the eye. A press replayed like that ends with the eye's
`clicked` before its `pointer-event` up, so the release had not yet
said "this was a hold" when the click arrived. The eye now marks the
click to be swallowed when the peek begins, and whichever of the two
comes first ends the peek. The first test's panel did not scroll, so
it never saw the replay; a second test holds the eye in a panel that
does.

**The develop starts on the press.** Measured with `--time-eye` on a
12 MP JPEG in a debug build, a flip took about 280 ms from the ask to
its frame. The peek asked only once the hold was known: 100 ms of the
Flickable's delay, then 250 ms of the hold. A hold of half a second
had its release's develop out before the peek's landed, so the peek
was dropped by its generation. The eye now flipped the icon but never
the picture, which is what a user saw. The eye now asks for the
flipped develop on the press itself. A click flips the section to
that same edit, so the work is never lost; a press that is neither (let
go off the eye, or taken by a scroll) asks for the panel's edit again.
The hold is 200 ms. The kept render stays the way to make the release
instant as well.

**The peek is drawn, not only developed.** Starting the develop on
the press did not fix it either: a user's recording showed Light held
off, the icon shut, and the picture unchanged. The develop's planes
were never the whole picture. Light, the color, the curves, the B&W,
the tint, the vignette, the grain and the output sharpen are the
shader's, applied as each frame is drawn from `view_edit`, which is
the panel's edit unless something stands in for it. The peek's develop
landed, and every frame then drew the panel's Light over it. The
tests only checked that a develop was sent, and no frame is drawn in
a test, so they could not see it.

The eye now does what a history row under the pointer does
(`history::peek`): the peeked edit stands in as `develop.peek`, so the
next frame draws it, and a section the shader previews flips at once
with no develop at all. Only what `finish::not_previewed` names
(denoise, demosaic, the camera profile, the lens, retouch, local
contrast, sharpen) asks for a develop, and its release asks for the
panel's edit again (`develop.eye_developed`). The tests now read the
edit a frame would be drawn with.

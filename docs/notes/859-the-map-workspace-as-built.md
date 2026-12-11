# §859. The Map workspace, as built (2026-12-03)

§759 chose mln-rs and laid out the map. This is what was built, where
it differs from that plan, and why.

**One device, no copy.** The map draws on the window's own wgpu device
(`greycard-map`'s `MapView`), into a ring of three textures the window
shows as images, a frame read only when mln-rs says one changed. The
spike §759 asked for came out the good way: mln-rs 0.0.21 takes a
host's device through `RenderTarget::Borrowed`, so there's neither a
second device nor a copy. The version is pinned exactly (`=0.0.21`),
and the window never sees an mln-rs type. METADATA's small map is a
`Still`, a static map with an offscreen device of its own, drawn on a
thread of its own and read back once. At a few hundred pixels square,
read back only when the selection moves, the copy costs nothing worth
sharing a device for.

**Nothing leaves the machine until asked.** Two locks, either of which
keeps a request in. The runtime's network status starts offline. And
every request passes a resource transform that refuses any host the
user hasn't agreed to, whatever a style names. The first open of Map
asks, naming the hosts. With no answer, or "Stay offline", the map
draws a base of its own (Natural Earth's land at 1:110m, bundled, with
a graticule), so pins and placing still work. METADATA's small map
shows a placeholder in that case, not that base, so it never looks
like a map of the place it isn't. Turning maps on in either place
turns them on in both.

**Keyless tiles, and why these.** Street is OpenFreeMap's own styles
(Dark with the dark window). Satellite is EOX's Sentinel-2 cloudless
2016 mosaic, the one year under CC BY 4.0, capped at zoom 14 where its
10 m pixels run out. Hybrid is that imagery under OpenFreeMap's roads
and labels, restyled to read over it. Esri's keyless World Imagery,
which TREK uses, is left out: its terms don't allow it without a key.
The credit each provider's terms ask for is on the map whenever its
tiles are.

**A position by hand is the frame's, over the camera's.** The sidecar
keeps `position`: absent while it's the camera's, `"removed"`, or a
point. Its write floor is 12, so a build that can't keep a position
won't write the file and lose one. XMP carries it as EXIF's GPS tags,
written as `DDD,MM.mmmmmmK`, and reads them back on import. The index
keeps the camera's GPS and the hand position side by side, and a generated column gives the one a frame
has, which the map, the filter's `has:gps` and the GPS row all read.
An export writes the frame's position: the hand one, the camera's, or
none when removed or when the sheet's Remove location is on. That
works by handing rawler a copy of the source's metadata with its GPS
replaced, since rawler writes the GPS directory itself.

**Placing is one change.** A drag up out of the strip carries the
cell's frame, or the selection when the cell is in it. It shows the
picture with a pin's tip at the pointer and, over the map, the
position it would land at. Held near an edge, the map moves under it.
A drop is one meta change over every frame carried, down the path a
rating takes, so one undo takes it all back. A pin dragged moves its
frame alone. Ctrl+K locks the pins, as Lightroom's Lock Markers does.
LOCATION's GPS row takes a typed position: decimal degrees, or degrees,
minutes and seconds with the hemispheres. METADATA's row is for
reading, with an arrow that opens Map on the chosen photos.

**A key of one's own.** MapTiler and Stadia Maps take the user's key,
typed in Settings › Map into a field that hides it. Save hands it to
the platform's credential store (the macOS keychain, Windows'
Credential Manager, the Secret Service on Linux, through keyring-core
and a store crate a platform) and clears the field; nothing hands it
back to the window. The map's guard adds it to a request only when
the request is for that provider's own hosts and over https, and
anything that could carry it into the log (a URL in an error) has it
cut out. With no credential store, a key lasts the run, and Settings
says so. Tests never touch the user's store or a provider: they use an
in-memory store, and a provider stand-in listening on this machine for
Check key.

**What the map keeps.** A cluster writes its count in the font the
style's own labels use, which its glyph host serves; the offline base
names no glyph host, and mln-rs then draws text from the system's
fonts, so the count needs no network either. The map follows the
window's theme: Positron and the light palette under Light. It opens
where it last looked, unless none of the photos shown would be in view
there, when it fits them as before. Its tiles go to `map-tiles.db` in
greycard's cache folder, up to 512 MB unless Settings › Map says
otherwise; METADATA's small map keeps its own in memory, so the two
runtimes never share the file. `greycard position` sets, removes or
gives back a position from the command line, through the same sidecar
write.

**Changed from §759.** Tiles aren't a PMTiles file we host. They're
the keyless providers above, a provider being data (hosts, views,
credit, terms), so a key of the user's own is one more entry and not a
second path. Search a place, track logs, and Esri's and Google's
tiles come later.

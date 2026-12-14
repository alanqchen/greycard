# §759. The map, drawn with mln-rs (2026-11-26)

The fourth workspace (§756) is a map: the frames' positions on tiles, a
click on a pin or a cluster to select its frames, and positions given
by hand. It answers issue 30 and the roadmap's map item.

**The map.** Frames with a position are pins, which gather into
clusters with a count as the view zooms out. A click on a pin or a
cluster selects its frames, and a lasso selects an area. The lasso
button readies one lasso: once it is drawn the button is off again, so
the next drag moves the map. Dragging a frame from the strip onto the
map gives it that position, and dragging a pin moves it. The strip can
show only frames without a position, each marked with a dot. The right sidebar shows the selection's
position and place. Copy position to the rest gives one frame's
position to the others selected, and Remove position takes it off.
Search a place moves the view. A track log (GPX, matched against the
capture time with the Shift capture time sheet's offset) comes later.

**Positions are written as metadata.** A position goes to the sidecar
and to XMP as `exif:GPSLatitude`, `exif:GPSLongitude` and
`exif:GPSAltitude`, and a camera's own EXIF GPS is read as the starting
value. The raw is never written to. rawler already writes the GPS
directory into a DNG export.

**Drawn with mln-rs.** We want vector tiles with a MapLibre style,
which is how Immich's map looks (MapLibre GL JS over its own tiles), but
drawn on our own wgpu device into a texture the window shows as it
shows the viewport, with no browser and no second graphics stack.

There are three Rust candidates, and they're easy to confuse.
maplibre-rs is an independent renderer that grew from Bevy's.
maplibre-native-rs is bindings to the C++ MapLibre Native, built
through cmake. mln-rs is a port of MapLibre Native's core to Rust,
with the C++ WebGPU backend ported onto wgpu. Read on 2026-11-26,
mln-rs fits us best:

- It's MapLibre Native's own engine, so a style that works in MapLibre
  GL works here. maplibre-rs matches the spec only as far as it has
  been written.
- It's on wgpu 30.0.1, our major (30.0.2 in our lock), and Rust 1.98,
  our minimum, so the build has one wgpu and can share one device.
  maplibre-rs pins wgpu 22.1.
- It has labels, symbol placement and collision, PMTiles, raster tiles,
  and GeoJSON sources with clustering, which give us the pins and
  clusters. maplibre-rs lists text, labels and symbols as missing.
- It's pure Rust: no C++ toolchain in our build, unlike the bindings.
  Its CI runs Linux, macOS and Windows, wgpu's backends included.
- It is BSD-2-Clause, compatible with our GPL-3.0.

**Its risk, faced first.** mln-rs calls itself experimental: it's at
0.0.x, released often, with breaking refactors week to week. We pin an
exact version and keep it behind a crate of our own (`greycard-map`),
so the window never sees its types, and we update on purpose. The open
question is the device. Its desktop example has the map own the wgpu
device; we need it to draw on Slint's, or failing that to copy its
frame onto ours. Its tracker says a host-provided device is still to
be designed, while wrapping a host's texture already works on wgpu 30.

So the first item is a spike, not the workspace: mln-rs with only its
wgpu backend, drawing a PMTiles style with labels into a texture the
Slint window shows, panned and zoomed at the window's rate on all three
platforms, with the build time and binary size it adds measured. Any
change it needs to share a device is offered upstream, as camera fixes
go to rawler. If it can neither share a device nor copy out at a
usable rate, the fallback is maplibre-native-rs and its C++ build. The
spike's result gets a section of its own before the workspace is built.

**Tiles.** We'll serve tiles as a Protomaps PMTiles file (one file,
range requests) from a host we choose, with the URL a setting so a user
can point at their own. Viewed tiles are cached for offline use. With
no network the map draws the pins over a plain graticule, so placing
and selecting still work. OpenStreetMap-derived tiles carry the ODbL
attribution on the map.

**Privacy.** A tile request tells the host where the photos were taken.
The map is off until its first open, which asks once and names the
host. Turning place names into keywords (reverse geocoding) raises the
same question and is a later step.

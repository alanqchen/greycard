# §845. A Terrain view, and the place shown once (2026-12-07)

**Terrain.** The map's views were Street, Satellite and Hybrid. A
fourth, Terrain, draws the land's shape, contours and hill shading
under trails and peaks: MapTiler's Outdoor (`outdoor-v4`) and Stadia's
Stamen Terrain, each on the host already agreed to for the provider,
so it asks for no new consent. OpenFreeMap has no such map.

**Each provider lists its views.** A provider's views were known in
three places that could drift apart: a match saying which it draws,
each host's views, and the match choosing each view's style. Now
`Provider::views` is the one list, in the switcher's order: MapTiler
Street, Satellite, Hybrid, Terrain; Stadia Street, Hybrid, Terrain
(it has no imagery without labels); the free maps Street, Satellite,
Hybrid; a custom URL or a local file one, its tiles. `draws` reads
the list, and a test holds each listed view to a style in either
theme and a host, and each host's views to the list. The switcher
offers the list and no more, and a provider with one view, or the
map offline, has no switcher. A view chosen and not had by a provider
chosen later draws the provider's first, and is kept: back on a
provider that has it, it is drawn again.

**The place shown once.** On the Map with its LOCATION tool open, the
right sidebar showed where a photo was taken twice: LOCATION's GPS and
place fields, and METADATA's Location group under it with the same
fields and a small map, on a screen that is a map. There METADATA now
says the place in one line, its names or else its position, and that
it is edited in LOCATION above. Elsewhere, Library and Develop and the
Map with another tool open, METADATA's Location group is the place's
editor, as before, and has the Fill in from position button LOCATION
has (§844), or the line saying where to choose a provider that names
places.

METADATA's Location group is open at first. Folded, it stays folded
from photo to photo, in every module and from run to run, until it is
opened again: it is kept with the sections' folds
(`metadata-location`).

# §845. A Terrain view, and the place shown once (2026-12-07)

**Terrain.** The map's views were Street, Satellite and Hybrid. A
fourth, Terrain, draws the land's shape, contours and hill shading
under paths, peaks and huts, from the provider's outdoor map:
MapTiler's Outdoor (`outdoor-v4`) and Stadia's Outdoors, each on the
host already agreed to for the provider, so it asks for no new
consent. OpenFreeMap has no outdoor map, and a custom or local source
has one style for every view.

The switcher shows all four for every provider and greys a view the
provider chosen has not, saying why on its tip, as Settings › Map says
which providers name places (§844); Stadia's plain imagery, which it
has not either, is greyed the same way. A view chosen and then not
had by a provider chosen later is drawn as Street, and kept: back on a
provider that has it, it is drawn again. Offline every view draws the
same plain map, and none is greyed.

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

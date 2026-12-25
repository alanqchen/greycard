# §947. A Lightroom catalog's position and place names (2026-12-21)

A catalog import carried the rating, flag, label, keywords, title and
caption, and nothing about where a photo was taken. A photo placed on
Lightroom's map arrived with no position, and the place names Lightroom
shows for it were lost. The import now carries both.

**Where the catalog keeps them.** Read from two Classic catalogs at
schema 1504001.

- The position is in `AgHarvestedExifMetadata`, as `gpsLatitude` and
  `gpsLongitude` in decimal degrees, with `hasGPS` set to 1. The image's
  XMP packet in `Adobe_AdditionalMetadata` holds the same point. The
  table has no altitude, so the import takes the altitude from the
  packet when the packet's point is the same one.
- The place names are in `AgHarvestedIptcMetadata`, as references into
  `AgInternedIptcLocation`, `AgInternedIptcCity`, `AgInternedIptcState`
  and `AgInternedIptcCountry`. They are not in the XMP packet.
- `locationDataOrigination` in the same table is `gps` when Lightroom
  looked the names up from the position, and `unset` for a photo with
  no names. Every named photo in both catalogs was `gps`.

- `locationGPSSequence` in that table and `gpsSequence` in
  `AgHarvestedExifMetadata` number the image's points. In the one
  catalog checked for it, all 27 images with looked-up names had the
  two equal, and images with no names had -1 and 0. The import takes
  unequal numbers to mean the names were looked up for a point the
  image has since left, and does not carry them. That reading is
  inferred from the names of the columns, since no catalog at hand had
  such an image. A catalog without the columns keeps its names.

A point of exactly 0,0 is skipped, as it is in a file's own EXIF.

**The camera's point or one set by hand.** The catalog does not say
which a position is. Lightroom harvests the camera's GPS into the same
columns it uses for a photo dragged onto its map. The import already
reads each file once for its starting edit and capture time, and that
read gives the camera's GPS. The catalog's point then goes through the
rule §946 wrote for another tool's XMP (`Meta::position_taken_from`). Within
about a metre of the camera's GPS, the position stays the camera's. A
camera with no GPS, or a point somewhere else, makes it a position set
by hand. A position removed in greycard stays removed when the catalog
only has the camera's point. A position set by hand in greycard becomes
the camera's again when the catalog's point is the camera's own and the
import is one that takes the catalog's position. No file is read a
second time.

**Looked-up names stay looked-up.** Names with the origin `gps` are
stored as §946's looked-up names (`place_found`) for the position, with
the credit "Adobe Lightroom". They show dimmed, follow the pin, and an
export with Remove location leaves them out, as greycard's own lookups
do. Since the photo then has names for its position, greycard does not
spend a lookup on it. Names with any other origin are laid as typed
text. A field left empty in Lightroom stays automatic, so a name
greycard looked up for it still shows. Looked-up names are not laid when
the photo ends with no position.

**Which side wins.** The location follows the rule the import's other
fields follow (`meta::Laid`).

- A new sidecar takes the catalog's location.
- A sidecar that is Lightroom's alone takes it where the photo's own
  says nothing or still holds what an earlier import laid. A position
  moved in greycard since, a place name typed here, and a field cleared
  here are kept. The record of what was laid gained the position and
  the four names for this.
- A position or a name an import laid and that was emptied in greycard
  since (the position put back to the camera's, the name deleted) stays
  empty. The location differs from the other fields in this, where a
  rating taken off here takes the catalog's again. The record of what
  was laid is kept for the emptied field, which is how the next import
  knows.
- A position or names deleted in Lightroom since an import laid them
  leave on the next import, where the photo still holds them as laid.
  The position goes back to the camera's and the typed names go. Names
  Lightroom looked up go when the catalog no longer gives looked-up
  names for a point. This holds for a forced import too.
- A forced import takes the catalog's location where the catalog has
  one. Where it has none, the position and names set in greycard stay.
  Before this change a forced import dropped them, since it replaced
  the whole meta. A capture time's shift is treated the same way.

Names greycard looked up itself are kept over Lightroom's for the same
position, except under a forced import. Lightroom's names from an
earlier import are replaced by the catalog's current ones.

**An older build.** The new keys in the `lightroom` record are ones an
older build may drop on a save. The position and names stay on the
photo. The next import from a newer build then counts them as set here
and keeps them, where it would have followed the catalog.

**The report.** The look before an import says how many files have a
position and how many have place names.

**Not handled.**

- A photo whose camera GPS was deleted in Lightroom. The catalog then
  has no point, and the import reads that as nothing to say, so the
  camera's position shows.
- A row of the position or place name tables that cannot be read is
  left out and counted in the log, and the import goes on. A catalog
  without one of those tables imports with no location, which the log
  says.
- The value `locationDataOrigination` takes for names typed in
  Lightroom. Neither catalog had one. Anything other than `gps` is
  taken as typed.
- A virtual copy's location. A copy takes its file's meta, as with its
  rating.
- A forced import still drops a credit set in greycard, since the
  catalog import carries no creator or copyright.

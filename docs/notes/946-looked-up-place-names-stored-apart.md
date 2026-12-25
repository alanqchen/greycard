# §946. Looked-up place names stored apart from typed ones (2026-12-15)

§924 wrote a looked-up place name into the same field the user types
into. Once saved, a looked-up city, a typed city and a city read from
the file were the same string, and nothing recorded which was which. A
move told them apart by comparing the field with the cached answer for
the old position. Removing a position didn't try, so the old place's
names stayed on a photo that no longer had a location. The comparison
also failed silently when the cache was cleared, the app language had
changed, or the lookup had happened on another machine.

**The sidecar stores decisions, and the rest is derived.** The rest of
the meta already works this way. An unset position means the camera's,
an unset time shift means the EXIF time, and As shot means the file's
white balance. The four place fields were the exception. They now hold
only typed text or text read from a file. Looked-up names are stored
beside them in `place_found`, with the provider's credit and the
position they belong to.

**Three states per field.** A place field is automatic, typed, or
cleared. It is automatic when nothing is typed in it. Clearing a field
that shows a looked-up name marks it cleared (`place_blank`). Providers
often return a sublocation nobody wants in an export, such as a shop,
an unnamed road or a home street. A cleared field stays cleared when
the pin moves, so nudging the pin doesn't bring the name back. This
matches how a removed position works. A Reset button beside the field
returns it to the looked-up name. It appears only when the current
position has a name to return to. Clearing a field with no looked-up
name under it just empties it, as before. Removing the position drops
the cleared marks, since nothing is left for them to hide.

**What is shown.** `Meta::shown` is the single reader. It returns the
typed text, nothing for a cleared field, or the looked-up name while
the photo still has the position the names belong to. The panel, the
XMP sidecar and exports all use it. The panel dims looked-up names.

**Which position the names belong to.** The record stores it the way
the meta stores a position: the camera's, or an exact point set by
hand. Readers can tell whether the names apply from the meta alone.
Nothing opens the image to read the camera's GPS, and no coordinates
are compared within a tolerance.

**Changing the position drops its names.** `Meta::set_position` drops
names that belong to another position in the same change. A deleted
pin leaves neither the old coordinates nor the old names in the file,
which matters when the reason for deleting it was privacy. The undo
stack carries the names with the position, so undoing a delete brings
both back without a new lookup. A moved pin shows no names until the
lookup for the new position returns. Before, it showed the old city in
the meantime.

**When a lookup is made.** Only for a photo with a position, no names
for it yet, and at least one automatic field. A photo whose four fields
are all typed or cleared would show none of the answer, so the lookup
would only use up the user's MapTiler quota. Fill in from position
follows the same rule.

**Typed and read-back names.** A name the user types or a metadata
preset sets is typed, even when it matches the looked-up name. An
export with Remove location then keeps it. A name read from a file is
different. The XMP sidecar carries the shown name so that Lightroom and
darktable see a city, and reading that city back must not turn it into
a typed value. So a name read from a file that equals the looked-up
name leaves an automatic field automatic (`Meta::put_text`). A name
another tool changed is typed. The packet's point is applied before its
names, so a point another tool moved drops our names first and the
packet's names then count as typed. A point we wrote reads back
slightly off after rounding, and is treated as the same point.

**Export with Remove location.** Looked-up names give away the location
as the point does, so an export without the position leaves them out.
Typed names are still written. The export's metadata records which
fields were looked up, and the fingerprint includes that only when a
field was, so existing exports keep their fingerprints.

**Joining two copies.** Looked-up names follow their position in a join
(§233), so no copy ends up with names for a place it isn't at. They
are not a field with a time of their own, and a lookup stamps no time.
If it did, a lookup on a copy that hadn't yet seen a position removed
elsewhere would count as the newer write and bring the position back.
When both copies have the same position and only one has names, the
join keeps them. A cleared mark is part of its field's value. Hashes
are unchanged for files without the new data.

**Older builds.** A file with looked-up names or a cleared field is
written at this fork's level for them (`levels::PLACE`), so an older
build opens it read-only instead of dropping them. Sidecars from before
this change read their place names as typed, including names greycard
looked up. We left those alone, since nothing in the file says which
they were.

**Undo.** The names arrive after the position is set, so they are still
joined to the position's undo step while it is the latest (§924).
Keeping them out of the undo stack was considered and dropped, because
a redo would then restore the position without its names. Undoing a
clear, a reset or a lookup gets its own word over the picture rather
than a bare "Undone". A placement undone before its lookup answered has
no names in its step, so a redo of it looks them up again and joins
them to the step. That is done only when nothing is left to redo,
since the names are a change and a change drops what was undone. With
more to redo, the names come from LOCATION's Fill in from position.

**Other photos.** Looked-up names never copy between photos. Copying a
position to the chosen photos looks each one up, as a placement does.
A metadata preset carries typed text only.

**The camera's point in another tool's XMP.** Lightroom and other tools
copy the camera's GPS into the XMP they write. If read as a hand-set
position, that point would drop the names looked up for the camera's
position, and the names in the same XMP would become typed. An export
with Remove location would then keep them. So when an XMP has a point
and the photo's position is still the camera's, greycard reads the
camera's GPS from the photo and compares the two. If they are within
about a metre, ignoring altitude, the point is the camera's. The
position stays the camera's and the looked-up names stay automatic. If
the camera has no GPS, the point becomes a hand-set position, as a
geotagger's does. A position removed in greycard also stays removed
when the camera's point comes back in an XMP. If the photo is not opened
(the export sheet's read of a photo the window does not list) or cannot
be read, the camera's GPS is unknown. The point is
then taken as a hand-set position, as it was before this change, with
two exceptions. If the photo already has names looked up for the
camera's position, the camera has a GPS, so the point is most likely a
copy of it, and the position and names are kept. And a removed position
is never brought back on an unknown. Bringing back a place the user
took off a photo is the worse mistake of the two. The export sheet's
read runs on the window's thread and never opens the photo, so it
leaves a removed position removed, and the export's worker reads the
sidecar again with the photo opened before it writes. A point another
tool set since is then exported, and a copy of the camera's is not.

**A hand-set point another tool wrote again.** A tool that rewrites the
XMP may round the point or leave out its altitude. A point within about
a metre of the hand-set one is the same place: the tool's numbers are
taken, the altitude held stays when the tool gives none, and the names
looked up for the point stay with it. Before, any difference past the
packet's own rounding dropped the names and turned the packet's copies
of them into typed text.

**A point of 0,0 in an XMP.** It is a receiver with no fix that another
tool copied from the file, as in a file's own EXIF, and is read as no
point at all.

**Lookups for photos with every field typed.** A photo whose four place
fields are all typed or cleared shows none of a lookup's answer, so
moving its pin does not look it up. Fill in from position still does,
because the user asked. The names are stored behind the typed text and
each field gets its Reset button. Since no field changes, the status
line says the names were found and points at Reset.

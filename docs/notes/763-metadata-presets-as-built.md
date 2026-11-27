# §763. Metadata presets as built (2026-11-27)

§758 planned the fields and where a preset is offered; this is what
the schema became.

**Two groups in the meta.** `Meta` gains `credit` (creator, copyright,
its status, the rights URL, the creator's work e-mail and website) and
`place` (sublocation, city, state, country), each left out of the file
while empty. Each group is one field of §243's join (`Field::Credit`,
`Field::Place`), stamped and joined as the title is: a copyright
changed on one machine and a city on the other both survive, while
two copyrights typed on two machines are one choice, the later. The
creator is a list, as `dc:creator` is a sequence; the status is
Unknown, Copyrighted or Public domain, as Lightroom's is, and
`xmpRights:Marked` says it (absent, True, False).

**A write floor, not a new schema.** The states are untouched, so the
state schema stays 10 and so does every file's read floor: an older
build still shows the picture. A file whose meta holds either group
is written with write floor 11 (`WRITES`), which is §734's contract
for a field an older build would drop on write: a 0.12 build reads it
and will not write it ("Read-only: made with a newer greycard"),
rather than writing it back without the creator. A file with neither
group keeps floor 10, so nothing changes for a frame no preset has
touched. A floor read is judged against `WRITES`, not `VERSION`.

**XMP.** The groups are written to the XMP greycard keeps for other
programs and read from one, under `dc:creator` (a `rdf:Seq`),
`dc:rights` (an `rdf:Alt`, `x-default`), `xmpRights:Marked`,
`xmpRights:WebStatement`, `Iptc4xmpCore:CreatorContactInfo`
(`CiEmailWork`, `CiUrlWork`, as attributes or as a resource),
`Iptc4xmpCore:Location` and `photoshop:City`, `photoshop:State`,
`photoshop:Country`: the names Lightroom and darktable write.

**A preset is the fields it ticks.** `meta::Preset` holds each field
as an option, ticked when there; applying it writes the ticked ones
and leaves the rest. Keywords are added, or replace the frame's when
the preset says so. A preset is a JSON file, `.gcm`, in the
configuration directory's `metadata presets` folder, apart from the
develop presets (`.gcp`). Applying one is a meta change
(`meta::Change::Preset`), the same path a rating key takes: every
frame chosen, one undo.

# §758. Metadata presets (2026-11-26)

A photographer writes the same creator, copyright and contact on every
frame, and often the same keywords and place on a whole shoot. Today
`Meta` (`greycard-edit/src/meta.rs`) holds a title, a caption and
keywords, typed on the selection. A metadata preset is a named set of
those fields, applied to every selected frame at once, as Lightroom's
metadata presets are.

**New fields.** Creator, copyright, copyright status, rights URL,
contact (e-mail, website), and location (sublocation, city, state,
country). They're written to the sidecar and to XMP under their
standard names: `dc:creator`, `dc:rights`, `xmpRights:Marked`,
`xmpRights:WebStatement`, `Iptc4xmpCore:CreatorContactInfo`,
`Iptc4xmpCore:Location`, `photoshop:City`, `photoshop:State` and
`photoshop:Country`. Lightroom and darktable read them as they read our
rating and keywords. The raw is never written to. This is a sidecar
schema change with a migration. The roadmap's known gap, that a
sidecar written again by an older build drops what that build doesn't
know, applies to these fields as to any new key. The camera's own
artist and copyright from EXIF are shown read-only beside them, which
the Cull roadmap already asked for.

**A preset writes only what it ticks.** Each field in the editor has a
tick, and only ticked fields are written. A copyright preset never
clears a title, and two presets can be applied one after the other.
Keywords are added to the frame's by default, or replace them where the
preset says so. A frame's GPS position isn't a preset field; it comes
from the Map (§759).

**Where a preset is offered.** In Library's Metadata section, a
Preset ▾ at the top fills the fields and **Apply to N** writes them to
the selection. With several frames selected, a field that differs
reads Mixed, as it does today. In the Import sheet, a preset is applied
as the files land. In the Metadata menu and the frame menu, Apply
metadata preset ▸ is offered. Edit metadata presets… opens the editor
as a sheet: a preset picker, Save, Save as…, and Delete, over the
ticked fields.

**Kept as files.** A metadata preset is a file of its own in the
configuration directory, beside the develop presets (`.gcp`,
`preset.rs`) but separate from them. A develop preset carries sections
of an edit, while this carries `Meta` fields, and the two are applied
from different places. Applying one is a metadata write like a rating
key's (`panel/words.rs`): it goes to every frame chosen, and undo takes
it back.

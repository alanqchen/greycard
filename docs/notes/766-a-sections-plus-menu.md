# §766. A section's + menu (2026-11-28)

The left pane's sections each had their own way to add something:
ROOTS two links at its foot ("+ Add this folder", "+ Add a root..."),
COLLECTIONS a link ("+ New collection..."), PRESETS two buttons
(Import..., Save...) under its list, SNAPSHOTS a Take button. Four
shapes for one kind of act, each at the foot of a list that grows, so
it moved down the pane as the list did, and was off screen under a
long one.

**One + on the header.** `Section` takes `adds`, a list of
`SectionAdd` (the words, a key, whether it can be chosen now), and
draws a + with a small chevron at the header's right, before the
reset and the eye's column. A click opens a menu of the entries; the
section's `add-chosen(key)` does what was chosen. It is on the header,
so it stays put however long the list is, and is there with the
section folded. ROOTS offers Add this folder (when the open folder is
in no root) and Add a root...; COLLECTIONS New collection...; PRESETS
Import preset... and Save current settings as preset... (the latter
greyed with no photo open); SNAPSHOTS Take snapshot. A section with
one entry still opens the menu, so the button means the same thing
everywhere.

**What stays.** Sync... in PRESETS is no adding, so it keeps its
button. A preset's own menu keeps New group..., which acts on that
preset. The filter's Presets menu keeps Save current filter..., the
bar's own.

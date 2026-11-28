# §770. The styling pass: the rest of the window as the mockups (2026-11-28)

The modules and tools strips (§769) were drawn to mockups whose look
the user then asked the rest of the window to meet. A second set of
mockups on the same canvas took it area by area, and the user agreed
them with one change, recorded below. Each part is its own commit.

**The export queue in the title row.** The queue was a row under
Library's roots (§756), which is a place to browse, and the queue is
work waiting. The first mockup put its sets in the jobs list; the
user kept them apart, since a ring does not say "export queue". So the
title row's right is the jobs ring, then the queue's button, then help.
The button is the Export icon with a blue count of the sets waiting;
its list has a row for each set (its name, its frames and where they
go, an x on a hover), Clear (after asking), Show in grid (the queue's
view, in Library, from any module) and Export now. A set is a job once
Export now starts it, and shows in the jobs list while it runs, as
every export already did. The jobs ring sits at the right with them, a
bare ring while nothing runs. Without the sidebars (the tests' window)
the row and the left panel's queue row are as they were.

**The grid's head.** One 44 px row: the name and a muted count, then
the size slider and quiet 28 px icons with hover cards (Filters, lit
with a dot while a filter holds; Rejects; Lightbox; Sort). Presets and
Clear move into the filter bar they act on.

**Library's left panel.** Open folder becomes a folder-plus icon in
the panel's head, beside collapse; the full-width button goes. An
empty section says so in a muted line and offers its first step as a
link; the icons beside section names go.

**One head for every panel.** The left panel, the right panel (which
had none: its first section stood in for it and scrolled away) and the
filmstrip's bar share a 36 px head: 11 px caps at 600, actions at its
right as 28 px icons, collapse last, a rule under it.

**Type and space by role.** The Theme's sizes are already the only
ones used; what changes is which goes where: caps only on heads, 13
for values, 12 for rows and buttons, a muted 11 for labels and counts,
15 for a sheet's title; spacing on the 4 px steps, 8 for layout.

**Sheets and menus.** One card for sheets, menus and popovers (the
raised ground, a 1 px edge, 10 px corners, one shadow), no boxes inside
it; groups are a caps name and space; what is seldom touched folds to
a line that says its setting; the button that does it last and blue.

**Built, and where it gives.** All of it is the sidebars' look: the
tests' window, which keeps the strips off, is drawn as before, through
a `Look.plain` global the window sets with `sidebars`. The queue's
button and list are the title row's, and the Export sheet keeps only
its count line (the list and its Export the queue and Clear moved).
The grid head's buttons are `PanelButton { quiet }` icons; Rejects
stays the menu it was (move, delete, archive the rejects), not the
show-or-hide toggle a mockup drew, and there is no Filters icon, the
filter bar being Settings' to show. The count keeps its size in pixels,
which the size's tests read. The panel heads are one `SideHead`; the
right panel's names its tool (EDIT, CROP, MASKS, REMOVE; INFO), and
Library's file section under it is FILE. Sections lose their icons.
A plain button is a fill with no edge, the edge left to the keys'
focus. The menus are Slint's own and keep its look; the sheets already
shared one card, so the pass changed what is in them, not the card.

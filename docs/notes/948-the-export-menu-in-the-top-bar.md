# §948. The Export menu in the top bar (2026-12-15)

Export was reachable from the File menu, a frame's right-click menu
and two keys. The top bar now has an Export button right of the export
queue's (§937), and under it a menu: the two export commands, two
quick JPEG exports, and the saved presets. This section is about how
the menu is built and how its exports run. The design it follows was
reviewed as mockups first, with the button left of the queue's. It
went right of it instead, so the jobs and the queue, the exports
running and the exports waiting, sit together, and the action ends
the group before the divider.

## The menu is a `PopMenu`

The bar's other popovers (Help, the update, the jobs) are plain
`PopupWindow`s with a `TouchArea` on each line. They take no keys.
This menu has up to eight rows and a submenu, so it is a `PopMenu` (§907) and
gets the menus' keys, their scrolling in a short window, and §946's
submenu for nothing. The kit grew four things for it, each usable by
any menu:

- **`PopMenu.popover`** draws the card as the bar's popovers are drawn
  (`Theme.raised`, the large radius, the wider shadow).
- **`PopMenu.menu-width`** fixes the card's width. A menu is otherwise
  as wide as its widest row, which a preset's second line would make
  the width of the window.
- **A tall `PopItem`.** `detail` is a second line under the words and
  `place` is said after it behind a folder icon. Either makes the row
  42 px tall. A tall row cuts its words short with `overflow: elide`
  and reports no minimum width, so it fits the menu's width and never
  widens it. `icon-size` is the picture's size, and `code` is the
  row's `accessible-id`, by which a test finds a row made by a `for`.
- **`PopHead`** is a heading, or with `title` the menu's own. It is
  not a row. The keys find the next row by asking for the one that
  starts where the last one ended, with room for two separators
  (`MenuSizes.is-asked`). A 24 px heading is more room than that, so a
  heading answers the ask as a row that is off does: it asks again
  from its own far edge. Down from Export... therefore lands on Small
  JPEG across a separator and QUICK EXPORT.

`PopSub` takes `roomy` (the tall rows' insets and a 30 px row),
`sub-width` and `popover`, which it hands to its submenu, and a `code`
as a row does.

The button is a `StripIcon`, which had no way to be off. It has
`enabled` now: the icon is drawn in `Theme.text-muted` at 60%, a click
does nothing, and the card still shows on a rest.

## When the button is on

`TopBar.export-enabled` is `can-export()`, the test Ctrl+Shift+E
already makes: a frame selected, the dialog shut, no develop running,
no export or queue run under way. Culling does not turn it off (§935).
One test for the key, the File menu and the button means they cannot
disagree. A menu left open when the test turns false is shut.

## The rows are read as the menu opens

`export-menu-opening` runs before the popup shows and Rust fills the
rows then (`panel::export_menu::show`). Nothing keeps them up to date
while the menu is shut. What they say comes from the settings file
(whether the dialog has exported, the recent presets), the presets in
memory and the dialog's fields, and none of those change while the
menu is up, since the menu holds the pointer and the keys.

The two commands are run in `app.slint` by the functions their keys
call (`export-asked`, and `export-again`, which is Ctrl+E's body moved
into a function). Their keys are shown as bound now through
`keys::bound_now`, as the strips' cards show theirs (§939). The menu
bar's `menu-key` answers with Slint's key type for a `MenuItem` and
has no text to put in a row.

Export with the last settings is left out until
`deliver::exported_before`, since Ctrl+E opens the dialog until then
and the row would be a second Export.... Its second line is the
dialog as it stands: the preset's name when `preset_in_use`, else the
format and size, then the last part of `sheet_folder`, or the
subfolder next to each original.

## An export that does not read the dialog

Ctrl+E reads the dialog's live fields (`read_sheet(app)` in
`export_gathered`), and Cancel keeps whatever was typed there. A quick
export that went through that path would have to put its settings on
the dialog first, and so overwrite fields the user never touched.

`export_gathered` now takes what to write with:

- `With::Dialog` is what it did before: the dialog's fields, the
  preset in use, the folder the Folder row shows.
- `With::Menu { sheet, preset, folder }` is a sheet of the menu's own.
  The app's fields are neither read nor set.

Both go through the same code from there: the checks, the names, the
overwrite sheet, `start_or_ask`. A menu export differs in three
places.

**The folder comes first.** A sheet with no subfolder asks for the
folder with the dialog's chooser (`ask_folder`), opened on
`sheet_folder`, before anything is read. The answer goes through
`remember_export_last_folder`, so it is where the dialog's Folder row
points and where the next chooser opens. That is the one piece of
shared state a menu export changes. The dialog's own Choose also
clears a typed Subfolder, since the subfolder would otherwise still
win. The menu's chooser does not, because that is a dialog field.
With a subfolder typed in the dialog, Ctrl+E keeps writing to it. A
sheet with a subfolder asks nothing and exports next to each original,
as it does from the dialog.

**The set is the one at the pick.** The frame on screen and the
selection are taken when the row is picked, and the sidecars are
asked for once the folder is chosen. What is selected by the time the
chooser is answered does not matter.

**It does not count as an export from the dialog.**
`remember_exported` is what makes Ctrl+E export without the dialog. A
menu export leaves it alone, since the dialog's settings have still
never been exported with.

## When a menu export cannot run

`sheet_problem` is the dialog's three checks in one function: a
watermark with nothing to draw, a profile file that is gone
(`space.check()`), a subfolder that climbs out. The menu runs it
before the chooser, so nobody picks a folder for an export that was
never going to start, and `export_gathered` runs it again as before.
The folder is looked at (`check_folder`) once it is picked.

A failure writes nothing and ends in `refuse`: the menu's sheet and
preset are put on the dialog, the dialog opens, and the status line
says why. This is the one case where a menu export sets the dialog's
fields. The alternative was a message with nowhere to fix the
problem. For a folder that fails its look, the dialog's own path asks
the chooser again. The menu's does not, since its chooser gave that
folder a moment ago, and the dialog's Folder row is where another is
chosen.

A write that fails later ends in the failure dialog every direct
export ends in. A name that is taken goes through `start_or_ask` as
every direct export's does: the overwrite sheet names the files and
asks, whatever the sheet's If it exists rule, and the rule decides the
rest. The design's mockups had a quick export add a number without
asking. That would have been a second rule for the same clash, so the
menu keeps the one there is.

## The presets listed

`Settings.export_recent_presets` is new: preset names, the latest
first, ten at most. A name goes to its front as an export under that
preset starts, from the menu or from the dialog (`preset_in_use`, so
an edited sheet is no preset). It is written at once, as the last
folder is, and the write at the window's close keeps the file's list
(`startup::merged`).

`export_menu::listed` gives the menu its two lists. The first is the
recent names that are still presets, three at most, filled to three
from the others by name. The second is the rest by name, for More
presets, which is there only when the second list is not empty. A
deleted preset's name is dropped where the list is read
(`export_menu::pruned`) and stays in the file until it falls off the
end. Dropping it at the delete would need the delete to know about the
menu.

## The words

A row's second line reuses the export queue's SET wording. `facts`
built the format and the size inline, so those became
`export_queue::format_said` and `edge_said`, and the subfolder's
"{sub}, next to each original" became `beside_said`. The menu says
"Full size" where SET says "Full", which reads clearly only beside its
Long edge label. A preset's line adds the color space when it is not
sRGB, then Watermark and Border, the dialog's own labels. The menu's
title is the dialog's title through `to-uppercase()`, so it needs no
string of its own.

The two quick exports are `Sheet::default()` with the size set:
`export_menu::small` at 2048 and `export_menu::full` as it is. They
are fixed in code and are not presets.

## Left as it was

- The label "Export with the last settings" is the File menu's. The
  command sends the dialog's current fields, which may never have been
  exported with, and the label still says "last".
- Rows that open the chooser have no ellipsis.
- Nothing is queued from the menu. Add to queue stays in the dialog.
- In the Export module the button follows `can-export()` as it does
  everywhere.

## Tests

`export_menu` (the library's) tests the two quick sheets, a preset's
line, the order of the two lists, and the recent list's moves and
pruning.

`panel::export_menu` drives the window, finding each row by its
`code` and never by its words. The button is dimmed in each
case `can-export()` refuses and not while culling, opens nothing while
dimmed, and is lit while the menu is up. The rows and headings are
checked before the first export, with no presets, two, and five, and
the last-settings line for a preset as saved, edited, and with a
subfolder. A quick export leaves `read_sheet(app)` and the chosen
preset as they were, does not set `exported`, and writes the file. A
canceled chooser exports nothing for a quick row and for a preset. A
preset with a subfolder exports with no chooser, and the recent list
follows exports from the menu and the dialog. A watermark with no text
and a folder that is gone each open the dialog on the menu's settings.
The keys cross the title and a heading, and Right and Left open and
shut More presets. In a window 260 px tall the last row is cut off
until Up scrolls to it.

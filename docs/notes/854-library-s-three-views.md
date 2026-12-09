# §854. Library's three views (2026-12-08)

Culling is Library's again: the grid, the Loupe on one photo and
Compare on two to four are three views of one module. This reverses
commit bf05afd5, which had made Cull a module of its own between
Library and Develop, and keeps what the Export module (§852) built
after it. The strip is Library, Develop and Map on Ctrl+1 to 3, and N
is no key.

**One workspace, a view derived.** `workspace` reads "library" over
the grid and over culling (`grid-open || cull-mode`), so every guard
that asks which module is on screen gives one answer for the three.
`library-view` is read from the same flags and holds no state of its
own: "grid" while `grid-open`, "compare" while `compare` is more than
one, else "loupe". The switch, the View menu and V all go through
`library-view-to`, which sets those flags. `library-in-loupe`
remembers that Library was left in its Loupe or Compare; it is set as
culling comes up with the grid closed and cleared as the grid opens,
so Library on the strip, or Ctrl+1, comes back from Develop to the
view left, and does nothing from the Loupe itself. Leaving the Export
module for Library opens the grid.

**The panels are Library's.** The Loupe and Compare had VIEW in the
right panel and FILTER and REJECTS in the left, a second home for
controls that each had a first one: the pill is the picture's switch,
the view switch and V are Compare, the brackets turn, the filmstrip
bar and the grid's header hold the filter, and the grid's Rejects
menu the rejects. With the sections gone the three views share one
left and one right panel. The Photo menu takes the turn, Move
rejects and the Advance switch, which had no way in from the Loupe
without a panel. The filter key opens the grid from the Loupe, as it
does from Develop.

**Compare on Developed.** The developed Loupe is the develop view
with Library's panels; Compare is the camera JPEG's loupe, which
draws tiles. Compare on Developed stays the second: `Cull::edits`
makes `shows_edit` true of every tile while `compare` is more than
one, and a tile is then drawn from the picture kept of its edit, the
way a versions compare's tiles (§320) already were. Two limits come
with that, the same two Compare versions has. A photo with no edit
has no such picture, and is drawn from the camera's JPEG. The edit's
picture is kept at the view's size alone, so at 1:1 every tile is
the camera's JPEG. A develop for each tile would lift both; it is
left in the backlog.

The two loupes are different states, so the ways between them are
explicit. `on_compare_changed` from the developed Loupe to two or
four enters the camera JPEG's loupe with `edits` on, and back to one
with the switch on Developed goes through `to_cull` to the develop
view. `compare_selection`, two to four photos chosen as the Loupe
opens, enters it the same way. `to_cull` in Compare changes only
what the tiles are drawn from, and fits them afresh.

**Room over the tiles.** Compare's pill, count and view switch sit
in a row over its photos, and each tile carries its own name and
marks at its top. `tile_rects` takes a `top`, the pixels two or more
tiles start down from the view's edge (`Cull::top`, 48 px of the
window's), so the row never covers them. One tile takes the whole
view, as the Loupe's controls sit in the photo's corners. `tile_at`
and the zoom's `cell` and `offset_in_tile` take the same `top`, so a
click and a zoom land on the tile drawn.

**The controls are the kit's.** The map's islands, a raised plate
with a shadow and its buttons, moved to the kit as `Island` and
`IslandRow`. Over the photo the switch is an `IslandRow` of
`IconToggle`s, and the pill and Compare's count are `PillToggle`s on
one each; in the grid's header the switch is a `RecessedTray` of
`TrayItem`s. An island says when the pointer is on it (`hovered`),
which is what holds the controls from fading.

**The controls fade.** One rule: the pill, the count, the marks and
the switch are shown for `PhotoControls.rest` (2 s) after the pointer
last moved over the photo. Leaving the photo is as resting on it,
and a control under the pointer holds them all. What wakes them
besides the pointer is a change in what one of them says: the view,
the count, the pill's picture, and the word a rating, flag or label
key puts over the photo. An arrow says no word and changes no
control's meaning, so it wakes nothing. `PhotoControls.mode`, Fade or Stay, is the Settings
sheet's Photo controls row, kept as the scroll bars' is. A capture
(`--snapshot`, `--screenshot`) forces Stay, since it is taken
however long the picture took to come up.

# Library's Grid, Loupe and Compare (2026-12-10)

Culling is Library's: the grid, the Loupe on one frame and Compare on
two to four are three views of one module, with the lightbox a fourth
beside them. The Cull fold slot and the Cull tool icon of the
sidebars (§841) go; the Loupe and Compare use Library's panels. This
adapts the fork's §854, §856 and §858 to master, which has no menu
bar, top bar or Export module.

**One workspace, a view derived.** `workspace` reads "library" over
the grid and over culling (`grid-open || cull-mode`). `library-view`
is read from the same flags and holds no state of its own: "grid"
while `grid-open`, "compare" while `compare` is more than one, else
"loupe". The view switch and V go through `library-view-to`, which
sets those flags and leaves the lightbox first. The panes' fold slots
(`panes::VIEWS`) and the tool strip are keyed on `workspace`, so the
three views share one left and one right panel, and FOLDERS keeps one
fold for Library and one for Develop.

**Library's toolbar.** The grid's header is `LibraryBar`, placed by
the window over the grid, the Loupe, Compare and the lightbox. The
grid keeps an empty room of the bar's height at its head
(`head-room`), so the scroll's hold under a header that grows is as
it was, and the viewport's column has the same room over the frame.
The bar's height is its own `high`, from the filter bar's lines; the
ranges' width it needs is set on `init` and on a change of width
rather than bound, since a binding runs through the window's layout
back to the bar. The status line and the tile size slider are over
the grid and the lightbox alone; elsewhere the viewport's own plate
says the frame. The view switch, `ViewSwitch`, ends the row: Grid,
Loupe, Compare and Lightbox, lit by `view`. The bar is away in
Develop, and over a frozen lightbox (the export queue's), which keeps
the bar of its own that fades (`bar-wake`), with its As exported
switch and sets.

**VIEW in the right panel.** The panel's Cull order is VIEW then
METADATA (`panel::order`; a saved order takes VIEW in by `reconcile`),
VIEW's fold is kept with the others (`FOLDS`, "view"), and
`ViewSection` holds two `Segmented` rows: Picture, Camera JPEG or
Developed, which asks `cull-source-asked`, and in Compare Side by
side, the count, which asks `compare-changed`. Both rows let the host
set the choice (`picks: false`), so the row always says what is on
screen. The frame's card (`PhotoCard`) sits over them, as beside the
grid. Nothing is drawn over the frames, so the tiles start at the
view's top under the toolbar, and `tile_rects`, `cell` and
`offset_in_tile` take no offset.

**The CULLING section's controls.** Each had to keep a way in:

- Picture and the compare count: VIEW, the view switch and V.
- Show (the filter) and Sort: the toolbar over the Loupe. The filter
  key opens the grid from the Loupe, as it does from Develop.
- Turn left and right: the frame menu, beside the brackets.
- Move on: the Settings sheet's Library category, under CULLING, and
  VIEW's last row in the Loupe and Compare. Both switches are bound to
  the one `cull-move-on` and ask the one `cull-move-on-changed`, so
  each shows what the other set and it is kept as before.
- Move rejects, Move back, Delete rejects folder and an archive's
  rejects: the toolbar's Rejects menu, which held them already.
- Delete selection: the frame menu's Delete..., and the Delete key.
- Develop: Return, D and the module strip.

The keys' hint under the section goes with it; the keys sheet has
them. The panel's head (the file's name, Undo, Redo and Sync) is
hidden in the Loupe as in Library's Info, the card naming the frame;
Ctrl+Z and the frame menu's Sync remain.

**Library's right panel, one state.** The grid's Info and the Loupe's
card, VIEW and METADATA are one right panel, folded once for the
three views. Its first state differs by view: closed beside the grid,
where the frames want the room, and open in the Loupe and Compare,
where VIEW is how the view is set. `library_right_set` in the settings
says whether that state has been set, by its first-time default or by
hand. Until it has, entering the Loupe or Compare opens the panel and
sets it (`library-right-default`, run as the workspace or `grid-open`
changes and as the folds are restored); the grid alone never opens
it. Once set, a show or hide in any of the three views is the state
in all of them and is kept with the other folds (`settings.sidebars`).
A settings file from before the key counts as set when it holds a
Library fold, so a panel someone already closed stays closed.

**The filter bar's stacked layout goes.** The narrow, stacked filter
bar (Stars, Flag and Label rows) was the CULLING section's Show; with
the section gone it has no user, so its layout, the chips' tight
spacing, the full facet list it read and the focus guard it needed
go with it. The toolbar's one-line bar is the filter everywhere.

**Compare on Developed.** The developed Loupe is the develop view with
Library's panels; Compare is the camera JPEG's loupe, which draws
tiles. Compare on Developed stays the second: `Cull::edits` makes
`shows_edit` true of every tile while `compare` is more than one, and
a tile is then drawn from the picture kept of its edit, the way a
versions compare's tiles (§320) already were. A frame with no edit has
no such picture and is drawn from the camera's JPEG, and since the
edit's picture is kept at the view's size alone, at 1:1 every tile is
the camera's JPEG.

The two loupes are different states, so the ways between them are
explicit. `on_compare_changed` from the developed Loupe to two or four
enters the camera JPEG's loupe with `edits` on, and back to one with
the switch on Developed goes through `to_cull` to the develop view.
`compare_selection`, two to four frames chosen as the Loupe opens,
enters Compare the same way. `say_compare_picture` keeps VIEW's
Picture row on Developed while `edits` is on.

**Double-click.** In the grid a double-click opens the Loupe on the
frame, as E does. The filmstrip takes none: here the grid covers it,
and in the Loupe and Develop its click has already shown the frame.

**Reopen where the last session left off.** The Start view setting
goes: earlier builds wrote its default into every settings file, so a
setting that defers to it would keep opening one view for everyone
who never touched it. `last_grid` is written as the window closes
(the grid up and no lightbox), and the next launch opens on the grid
when it is set, unless a file is named or the command line's flags
own the run (`opens_on_library`). An old file's `start_view` is
ignored.

Tests: `librarys_toolbar_is_over_every_view_of_it`,
`librarys_toolbar_stays_over_the_lightbox_and_its_switch_leaves_it`,
`views_picture_row_names_the_loupes_picture_and_swaps_it`,
`views_count_row_is_compares`,
`a_selection_of_two_opens_the_loupe_compared`,
`compare_on_developed_draws_the_edits_and_goes_back_to_the_developed_loupe`,
`the_frame_menu_turns_the_frame`,
`the_toolbars_rejects_menu_asks_over_the_grid_and_the_loupe`,
`the_move_on_switch_is_in_the_settings_sheet`,
`the_move_on_switch_in_view_is_the_settings_one`,
`librarys_right_panel_opens_first_in_the_loupe_and_is_one_state`,
`the_filter_key_opens_the_grid_from_the_loupe`,
`the_strips_open_their_panels_and_the_lit_one_shuts` (the Loupe's VIEW
and card), and
`a_launch_opens_where_the_last_left_off_unless_a_file_is_named`.

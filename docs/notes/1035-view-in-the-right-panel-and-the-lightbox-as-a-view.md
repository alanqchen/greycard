# §1035. VIEW in the right panel, and the lightbox as a view (2026-12-09)

Two parts of Library's views moved to where the rest of the app keeps
such things: the Loupe's and Compare's own settings into the right
panel, and the lightbox under Library's toolbar.

**VIEW, back in the right panel.** §1031 took the Loupe's VIEW section
out as a second home for the pill over the photo, and left the pill
(Camera JPEG or Developed) and Compare's count (2, 4, and 3 for a
photo's versions) floating over the frames, on islands that faded
with the marks. They covered the photo, they read as badges more than
controls, and in Compare they held a 48 px band over the tiles that
was black whenever the frames did not fill it. The maintainer asked
for them in the toolbar or the right panel, saw both mocked up, and
chose the panel: a section like METADATA, labelled rows on the
panel's label column, a band that folds.

So the panel's Cull order is VIEW then METADATA (`panel::order`, its
first order; a saved order takes VIEW in by `reconcile`), VIEW's fold
is kept with the others (`FOLDS`, "view"), and `ViewSection` holds
two `Segmented` rows: **Picture**, Camera JPEG or Developed, which
asks `cull-source-asked` as the pill did, and in Compare **Side by
side**, the count, which asks `compare-changed` as the islands did.
Both rows let the host set the choice (`picks: false`), so the row
always says what is on screen. This time the section is the only home:
the pills are gone from the viewport, with their hold on the fade (the
fade now times the frame's marks alone), and a soft proof's pill shows
in Cull as everywhere, no longer folded into the picture's.

With nothing over the frames, `compare_top_px` is 0 and the tiles
start at the view's top, under the toolbar. The `top` parameter it
fed through `tile_rects`, `offset_in_tile`, `cell` and `Cull::top` is
left in place at 0, and its removal is in the backlog. No key was
added for the picture: the maintainer chose to wait for one. V still
steps the count, so with the right panel shut the picture is the only
one of the two out of reach.

**The lightbox, a view of Library's.** The lightbox (§307) covered the
toolbar and drew its own bar over the tiles, which faded after two
seconds (§676). There was no switch back to the other views on
screen, and the bar's ×, its count and its slider were a second set
of what the toolbar already has. Now Library's toolbar stays over the
lightbox as over the grid, the Loupe and Compare: Lightbox is lit in
the view switch (`ViewSwitch.view` takes "lightbox"), the switch's
Grid, Loupe and Compare leave it (`library-view-to` already ran
`lightbox-leave` first), the tile size slider steps the tiles across,
and the status line says the frame and the count. The filter stays,
since the lightbox lays out what the filter leaves. What the lightbox
is for is kept: the canvas's dark, the frames as edited, no names,
badges or marks on the tiles, a ring only on the frame you are on.
The maintainer chose a toolbar that stays over one that fades with
the bar's timing.

The Export queue's lightbox (§1029) keeps the fading bar: its As
exported switch and its sets menu are on the bar and not on the
queue's toolbar, and moving them is its own change. `bar-wake` now
comes up only there, the grid's head keeps the toolbar's room
everywhere else, and the bar's tests run over the queue's lightbox.

Tests: `views_picture_row_names_cull_s_picture_and_swaps_it`,
`views_count_row_is_compares_and_the_frames_start_at_the_top`,
`librarys_toolbar_stays_over_the_lightbox_and_its_switch_leaves_it`,
and the lightbox's `no_badges_names_marks_or_header_in_the_lightbox`
with the switch lit.

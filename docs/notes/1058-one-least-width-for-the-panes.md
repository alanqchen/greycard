# §1058. One least width for the side panes (2026-12-09)

The left pane went no narrower than 334 px in Library's loupe and
compare, against 200 px in the grid, Develop, the Map and Export.
The floor was §756's: the loupe's left pane held FILTER then, whose
rows were laid out for the develop panel's default width, so in the
Cull tab the pane was held to that width (`left-wide`). §1057 moved the
filter into Library's toolbar, and the floor stayed behind with nothing
in the pane that needed it. A user dragged the pane narrow in the grid,
switched to the loupe, and watched it jump back out.

The panes' widths are now in one place, the theme: `left-pane-least`
(200 px), `left-pane` (240 px, the start and a double-click's),
`right-pane-least` (280 px) and `right-pane` (334 px, the narrowest at
which no English label of the develop panel is cut). The window's
`left-w` and `right-w` clamp to them in every module and view, the
edges' drags and double-clicks read them, and so does the Rust that
keeps a dragged width in the settings (`panel::sizes`, which keeps one
only when it differs from the theme's default). Before, 200, 240, 280
and 334 were each written out in two or three places, in Slint and
in Rust, and the Cull exception was a fifth number.

The rule this sets: a pane's content wraps to the pane's width and
never widens it. A section that needs room says so with its own
layout (a wrapped row, a narrower label column, as `LabelColumn`
does for the develop panel), not with a floor of its own on the pane.

**The icons round the window's edge.** The strips drew their icons
20 px in a 36 px button, written out in `StripIcon` and `FootIcon`;
the top bar used `IconToggle` at its middle size, 16 px in 28 px,
so its help and update icons looked smaller than the strips' beside
them. The theme now holds the one size, `strip-button` and
`strip-icon`, which the strips read and which `IconToggle` gives at
a new `ControlSize.lg`; the top bar's buttons and its jobs button
take it, and the bar's right padding puts its last button over the
right strip's column, centre on centre.

Tests: `the_theme_holds_the_panes_widths`, and
`the_left_pane_has_one_least_in_every_view`, which
sets the pane to its least and walks the grid, Develop and the loupe.

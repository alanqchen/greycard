# §1060. The top bar's buttons are the strips' (2026-12-09)

§1058 sized the top bar's buttons as the strips' icons but drew them
with the kit's `IconToggle` at a new `ControlSize.lg`. Side by side
with the module strip they still read as another kind of control. A
lit `IconToggle` draws an accent outline and tints its icon with the
accent, where a lit strip icon is a filled tile with a bright icon and
no outline. On a rest an `IconToggle` shows a tip at the pointer, where
a strip icon slides out a card with its name and its key. The export
queue's button, now a module's way in, showed no key at all.

The top bar's queue, update and help buttons are now the strip's
`StripIcon`, exported from `sidebars.slint`, so they light and hover
the way the strips' icons do. `StripCard` gains `below`, which opens
the card under the icon with its right edge on the icon's, so help's
card stays inside the window over the right strip. The queue's card
says Ctrl+Shift+X, its module's key (§1053). The jobs button keeps its
ring and its words and takes the same card, named Jobs. `StripIcon`
gains `spoken`, for a screen-reader label that says more than the
card does: the queue's count of sets, and the update's version.
`ControlSize.lg` went with the last `IconToggle` that used it.

**The jobs ring.** The arc of a job's progress was drawn on a 16-unit
view box with a radius of 6, so in the 20 px ring it ran at about
7.5 px from the centre. The grey track is the ring's 2 px border, at
9 px. The arc showed inside the track instead of over it. The arc is
now drawn on a 20-unit view box at a radius of 9, the middle of the
border, and covers the track.

Tests: `the_top_bar_holds_the_queue_and_help_and_settings_is_alone_at_the_foot`
also checks that the queue's button carries its key and is unlit
outside Export.

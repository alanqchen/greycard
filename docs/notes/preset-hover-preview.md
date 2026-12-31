# Preview a preset under the pointer

*2026-12-31*

Resting on a preset in the list shows the open photo with it applied
(issue 419). A finished preview is exactly what a click gives. This is
the first part: the presets the viewport can draw over the picture it
already has. Those that need a develop come later.

**One path for the fit.** What a click applies is not the preset as it
was saved. Its camera profile may be for another camera, its demosaic
for another sensor, and its white balance may be stored as an offset. The
click's code that settles this for the open photo is now
`preset_for_current` in `panel/sync.rs`, and the preview asks the same
function. The click may read the file to learn the camera or the sensor.
The preview uses what the open photo's develop already told the window,
and shows nothing where that is not known, so passing over the list
never reads a photo on the window's thread. A look's table is read on
its own thread, as for a click.

**Drawn as a history row is.** The resulting edit goes in
`Develop::peek`, which already draws a history row's state with no step
and no file written. The white balance, the masks, the crop, the scopes
and the Navigator follow it without more code. Unlike a history row, a
preset leaves the status line alone.

**All or nothing.** `beside::develops_alike` decides whether the picture
on the screen will do. It is the test a click uses to choose between a
redraw and a develop, so the two cannot disagree. The list of sections
that History uses for its own note does not name film, the effects or
the lens blur. A preset with an AI mask is left out too while its mask is
not made. We show nothing for these. A preset with only its light
applied, and not its sharpening, would pass for the whole one.

**The rest.** The 150 ms wait is the Look list's, on entering a row and
on leaving the list, so moving down the list never shows the photo's own
edit between two presets. A favorite is listed twice, so a row is known
by its place in the list and not by its preset.

**What ends it.** Slint reports no leave for a row that is destroyed.
The window says when the list goes off the screen or a menu opens over
it, and the code that rebuilds the rows ends the preview itself. Each
draw also compares the photo and the panel's edit with those the
preview was made from, and ends it when either differs. That covers a
slider moved by a key, an undo and anything else that changes the edit
without the pointer moving.

**The photo's masks.** Baking the masks for a draw drops the rasters of
shapes the drawn edit does not have. A preset that replaces the masks
would have thrown away the photo's own AI masks on a hover. While a
row's state is on show they are now kept, for history rows too.

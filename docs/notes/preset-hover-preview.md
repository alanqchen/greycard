# Preview a preset under the pointer

*2026-12-31*

Resting on a preset in the list shows the open photo with it applied
(issue 419). A finished preview is exactly what a click gives. A preset
the viewport can draw over the picture it already has shows at once. Any
other has the photo developed with it, which stops when the pointer goes
elsewhere.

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
redraw and a develop, so the two agree but for a refined mask, below.
Where it says no, nothing changes on the screen until the develop is
done. A preset with only its light applied, and not its sharpening,
would pass for the whole one. The bar in the status line runs meanwhile.

A mask with Refine edge is made against a small copy of the developed
picture, which a develop makes only for an edit that has such a mask. A
picture without that copy will not do for a preset with one, so the
photo is developed for it. The copy is then kept with the photo's own
picture where both develop alike, so a click has it at once. On a photo
with filled corners, which is not developed for a preview, such a mask
shows as after a click: the worker is asked for the copy, and the edge is
refined when it comes.

**A develop of its own.** `Job::Preview` walks the photo from a copy of
what its own develop kept, as the Original's does, so nothing of that
develop is written. It has its own place in the worker's queue, behind a
develop, and never takes the place of one. `Superseded` already stops a
develop for a newer one, and now stops a preview the same way: at once
when the pointer has left, and for the next preset only where nothing it
is making would serve that one too.

**What is kept.** The slow part of a develop is its base: the demosaic,
the denoise and the lens correction. A preview starts from the photo's
own base when the preset leaves that part alone, as sharpening, Dehaze
and local contrast do. A preset that changes it, such as one with a
white balance or with the lens profile off, makes a base of its own, and
the last three are kept for the presets after it. The develop a click
starts goes on from the preview's base too. They are counted as the
learned denoiser's resting pair is, and are let go where the machine has
no room beside the photo, its neighbors and the models. AI denoise has
its answer on disk already. A preview downloads nothing: the smaller
model file a Mac fetches in the background for AI denoise waits for the
next develop that needs AI denoise. A second hover of the last preset
shows the picture it made, with nothing developed.

On a 24 MP raw on an M1 Pro, a preset with sharpening shows in 0.1 to
0.2 s after the wait. One with a white balance takes about 1 s the
first time and one with noise reduction about 2.2 s, and either takes 0.2
s when hovered again after another preset.

**The photo's picture comes back.** The window keeps the photo's own
texture while a preview's is up, under the generation it had. Leaving
puts it back at once, and the photo's generation never moves, so its
corners, masks and saves go on as if nothing had happened. After a click
the preview's picture stays up until the photo's develop lands, and the
photo as it was does not flash between them. This takes one more texture
of the photo's size on the card, which goes with the Original's when a
removal is short of room.

**What still shows nothing.** A preset with an AI mask no model has made
yet, one with a lens blur on a photo whose depth map is not made yet, and
two kinds of photo under a preset that needs a develop: one with a Fill or
a removal that has to be made again, and one whose corners past the edge
are filled. The photo's own AI masks are drawn as they are, though a
preset that changes the base has them made again after a click.

Highlight recovery is no such case. The preview makes it in its own walk.
Nor is a computer without a GPU. The window draws on a software adapter
there and keeps the photo's picture the same way, and the develop runs on
the CPU.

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

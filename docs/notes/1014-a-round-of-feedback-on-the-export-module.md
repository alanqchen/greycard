# §1014. A round of feedback on the Export module (2026-12-08)

A tester's first pass over §1011 on Windows, with Nikon NEF and JPEG
pairs, and a few things around it.

**Untouched photos marked edited since queued.** A raw opened in
Develop takes its ISO's learned denoise blend as a seed (§724): laid
on the panel and its line as the develop lands, never written to the
sidecar, since nothing was edited. Queued from Develop, the frame
carried the seeded blend; the queue's view, which reads each file's
sidecar afresh, found the unseeded one, and the two edits' develop
keys differed. The seed is not an edit, so `queue_view::stale_at`
compares the two with the blend taken out wherever either side is
unseeded. The other order, a frame queued before its open's develop
landed, is the same case and is covered the same way.

**The tile says what the panel says.** A tile's Edited since queued
was made when the queue's view was listed, before a frame's sidecar
had been read; opening the frame read it, and the panel's PHOTO said
edited while its tile did not. The frame on screen moving now makes
the tiles' marks again (`current_moved` calls `marks`).

**PHOTO and SET in the Loupe.** The Loupe over a queued frame showed
Develop's frozen panel with a line and two buttons where its tabs
would be, and Library's INFO under them. The Export module's right
panel is drawn over it instead, in the Loupe as in the grid, so the
module has one right panel whichever view it is in.

**A drop line.** Dragging a set showed only the set moving; where it
would land was left to guess. A line in the accent's color now marks
the gap it goes into, before or after the set it would pass.

**Export while culling.** Library's Loupe browses in culling mode,
and Export... was greyed there with no word why: §123 disabled it
because the worker's open file was not the selection's. Exports have
since taken each frame not under the panel from its sidecar
(`deliver::pressed_frames_as`), culling included, so the export no
longer needs the open file, and the item is offered.

**Double-click in the strip goes to Cull.** It did nothing in Library
when culling was left on under the grid: the handler asked whether
culling was on, not which module was on screen. It now goes by the
module's own way in, as N does.

**Smaller things.** The jobs icon shows no count for one job, its
ring saying as much; a failure still counts. The folder pass's job is
named for what it indexes, "Index Shoot", or "Index 3 folders", not
"Index the folder". The strip bar's stars light up to the one under
the pointer, as a tile's do, the rating a click would set.

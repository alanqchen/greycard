# §1016. Thumbnail marks sized by the picture (2026-12-04)

A thumbnail's corner marks (edited, cropped, denoised, in a collection)
and a version's name were drawn at a fixed size: an 8 px glyph on the
strip, 11 px at most on the grid. In logical pixels that held on a
laptop's screen, but on a large monitor at scale 1 (a 27" 1440p, say)
the cells are larger and the marks stayed the same specks, too small to
tell a crop from the sliders.

**The marks grow with the picture** (`MarkFit.glyph`, in
`widgets/thumb-chrome.slint`): the glyph is a fourteenth of the
picture's size, the strip's photo height or the grid's cell, held
between 10 px, the least that reads, and 16 px, past which a row of
four would crowd a small picture's corner. The strip at its default
height draws them at 10 px, a strip dragged up to 200 px at 14 px, the
grid's default cell at about 13 px. The scrim's padding and the gap
between marks are in proportion, and a version's name is as tall as
the marks beside it.

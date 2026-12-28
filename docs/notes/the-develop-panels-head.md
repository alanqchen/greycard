# The Develop panel's head

The right panel opened with the file's name, Undo and Redo, four lines
about the frame, and, while several frames were selected, a Sync row.
The scopes came after all of that. The histogram is what is read
while a slider moves, and it started about 100 px down the panel. It
also moved: a second frame chosen in the strip pushed the scopes down
by the Sync row's height, and letting it go pulled them back.

## The scopes first

The scopes are now the first thing in the panel, with no heading, and
run to the panel's edges. The bar with the scope menu, Selection, the
proof, and the gamut warning stays under them.

They are not one of the sections, so they carry no band and no arrow
to fold them by. The arrow that stood before the file's name went with
the name's row. Shift+I still puts them away and brings them back, with
their bar, and the choice is still kept (`head_folded`).

The arrow was also in Library's Loupe and in Compare, which share the
choice, and Shift+I was Develop's alone. The key now works in all
three, or scopes put away in Develop could not be brought back there.

## The frame's card

The file's name and the four lines now sit on the one-line card the
Info tab already has (`PhotoCard` with `one-line`). Shut, it says the
exposure. A click opens it on the name, the camera and lens, the
size, and the time, and it stays as it was left across frames and
modules (`info_expanded`). It sits under the scopes and stays when
they are put away, since it describes the frame and not the scopes. A
panel that heads with a card of its own, as Library's Loupe does,
shows no second one.

No line is drawn between the scopes and the card. The scopes' bar and
the card sit on one ground, a section's. The card has as much room
over it as under it, and the line every section ends with is drawn
under it. The sections scroll under that line, so with a card the head
needs no other. With none, a rule still fades in there as the sections
scroll.

The vectorscope no longer hides the frame's lines to make room for
itself (§426). There is only one line now, and it stays.

## The Sync row under the card

The Sync row is as it was, with the same words and the same middle
click, but under the card. The scopes and the card stay still as the
selection changes. The sections under the row still move by its
height.

## No Undo and Redo buttons

The two buttons are gone from the panel. Undo is Ctrl+Z, redo is
Ctrl+Shift+Z, and a click on a line in HISTORY goes to that step.
What the buttons called (`undo-edit` and `redo-edit`, the edit's own
steps with no mark among them) is still there, driven by the tests.

## The histogram as lines over fills

The histogram drew each channel as solid bars at one strength. Where
channels overlapped they turned a flat grey or a full secondary color,
and a channel lying behind two others could only be read from the
color of the mix.

Each channel is now a line over a fill at 13% of the line's color. The
fills add up, so an overlap is still lighter and greyer, and the lines
are drawn after every fill, so each channel's shape can be followed
across the others. The heights and their scale are as before: the
square root of the count over the highest one, with the two end levels
left out of that scale.

The picture was 256 by 80, one column a level, and showed as steps on
a high-density screen. It is now 640 by 168, about two pixels to each
of the panel's. A line runs straight from each level's height to the
next, 3 px wide with a soft edge, and the fill follows it. The bins
and the pointer's marks are as they were.

## Left open

- The words changed in the interface are Shift+I's line in the key
  list.

# The masks list holds each mask's shapes

The Masks tab had two places for one mask. The list at the top named
the masks, and the MASK section under it held the chosen mask's name,
its switches, a row for each shape, a row for how the next shape
joins, and a grid of buttons that added one. A mask's shapes were a
scroll away from the list that chose it. The list now holds both: each
mask's row, and the chosen mask's shapes under it. MASK keeps what
sets the mask as a whole and the chosen shape's own settings.

## The list

Each mask's row has its name and an eye at its end that turns it off
and on. The chosen row also has its bin and a ⋯ that opens its menu,
the same menu a right-click opens. Under it are its shapes, each with
its own ⋯ and eye, then **Add** and **Subtract**. A click on the
chosen row folds its shapes away, and again brings them back. **Show
overlay** sits under the list, since it is about whichever mask is
chosen.

That switch was **Show mask**, as is its entry in the menu bar's View
menu. Both are now **Show overlay**, since a mask's menu has **Hide
mask** and **Show mask**, which turn the mask itself off and on as its
eye does. Using the same words for a view aid and for an edit toggle
would make it easy to turn a mask back on when trying to show the
overlay.

**New mask** is in the list's title and opens a menu of every kind of
shape. A mask is made with its first shape, never empty, so it is named
for that shape at once ("Subject 3") and the placeholder name a mask
carried until its first shape is not seen from the list. The menu bar's
**New mask** still makes an empty mask and hands its name the keys,
for someone who names a mask before giving it anything.

With no mask the tab is a picker: a button for each kind of shape, and
**Paste mask** while one is copied. The list comes when there is a mask
to list.

## Global is not a row

Global was the list's first row, and choosing it on the Masks tab gave
the global sliders under a list of masks. That is what the Develop tab
is for. The Masks tab now always has a mask chosen while there is one.
When a change would leave Global chosen there (a delete, an undo,
another photo), the mask chosen last is chosen again, held to the ones
left. It is done a turn later, from a timer, so the change that left
Global chosen has finished first.

**Esc**, past putting a tool down and the handles away, leaves for the
Develop tab, where Global is. It used to step out to Global on the
Masks tab. **Delete** with no mask does nothing, as it did with Global
chosen, and never asks to delete the frame.

## Renaming in the row

**Rename** in a mask's menu puts its name in a field in its row,
selected. **Enter**, **Esc**, or the keys going anywhere else end it.
Three things keep the field working where it lives now:

- It is made with the keys already in it, which no change of focus
  reports. The list counts it among the text boxes that keep the keys
  over the picture when it is made, and out again when it goes, even if
  it goes with the keys (another mask chosen).
- Its own right-click menu takes the keys from it. The field stays
  while that menu is up and closes once neither has them.
- A rename changes the list's names in place. A new model would build
  the rows again, and with them the field, so each letter typed would
  replace the last.

The space in MASK where the name was takes **Invert mask**, a switch
with its words rather than an icon.

## Joining shapes

The row that set how the next shape joins is gone. A shape added from
**Add** adds and one from **Subtract** takes away. **Subtract** shows
once the mask has a shape, since a first shape always adds.
**Intersect with** is in the mask's menu, a submenu of every kind of
shape, because intersecting is about limiting the whole mask.

A shape's menu has **Convert to subtract** or **Convert to add**, never
on the first shape, which has nothing above it to take from. It also
has **Invert**, **Duplicate**, **Hide**, **Remove**, **Copy**,
**Paste**, **Move up**, and **Move down**. A shape's row can be dragged
to another place. Whatever comes first adds. A move, a duplicate, a
paste, and a remove carry what is kept by a shape's place (its learned
raster, its tries, whether it failed) to its new place, so a move runs
no model again.

The shape clipboard is the window's, apart from the mask clipboard, so
a shape copied on one photo pastes into a mask on the next. **Paste
shape** in a mask's menu puts it at the end of that mask.

## A learned shape that finds nothing

A learned shape just added (Subject, Background, a person's part) that
finds nothing in the picture is taken out again, and its mask with it
when it was the mask's only shape. The status line says what was not
found. Only a shape just added is taken out: the shapes asked for are
kept in a set until their first answer, and a shape that has been there
longer stays whatever a later answer says.
A shape that failed on every try is not this. It keeps its warning
sign, and a click on it asks again.

## The list's height

The list shows whole masks' rows and the chosen mask's block of shapes
and **Add**. Its height is the rows the room allows times a row's pitch,
plus the block: 31 px and 26 px a shape. The block always has room for
three shapes and **Add**, so the list can edit its mask in the shortest
window. The rows the room allows leave the sections the view they had,
214 px, with the block counted. The height is set when the room, the
rows dragged to, the shapes, or their fold change, not bound: the room
answers to what is laid out in it, this list among it, and a binding
would be a loop.

## Not done

The eye is a plain switch. Holding it to look at the picture without
the mask, and letting go to have it back, is left for later, since the
view has no such look-without yet.

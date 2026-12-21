# §1009. A stack's card, and its positions removed (2026-12-08)

**The card.** A cluster has a card held over the stack: a photo of
it, its name, kind and when it was taken, "1 of N", and an arrow on
either edge of the photo. It comes up two ways.

- *A rest.* The pointer resting half a second on a stack puts its card
  up. It stays while the pointer is on the stack or on the card, and
  goes 300 ms after it is off both: the moment to cross the gap between
  them. Its arrows turn the card through the stack's photos and choose
  nothing.
- *A second click.* A click on a stack chooses every photo in it and
  opens the first in the list's order, as before. A second click on
  the stack so chosen pins its card up. It stays until a click
  elsewhere on the map (a pin, another stack, the bare map), a zoom, or
  the active photo being one outside the stack (Escape, a click in the
  strip). Its arrows make the next or the previous photo the active
  one, round at the ends, and keep the set chosen, as a Ctrl-click on a
  photo already chosen does: the panels show it, and Delete or the
  METADATA panel act on it.

A card up from a rest on the stack the click chooses stays up, and its
arrows then step the active photo. A click with Ctrl or Shift adds the
cluster to the set and pins no card: the set is no longer the stack.

The first version put the card up on the first click, and on Windows
a click on its arrows put the card away instead of stepping; it didn't
happen under the test backend. That arrow chose the photo alone and put
the rest of the set back after, so for a moment the set was one photo,
which ends the card. The arrows now open the photo with the set kept
(`open_row` extending it), so the set is never one photo along the way.
A zoom ends a pinned card rather than following it because the stack it
stood for may have split or merged.

**The stack's picture follows.** A pin now carries whether it is the
active photo, `cur`, and a cluster's cover counts it above everything
else (§1008's score, with `cur·8e9` on top). So the top card of the
stack is the photo the card shows, as the arrows step.

**A position taken off leaves the card.** Each time the pins are
drawn again, a stack's card keeps only the photos still placed: the
others drop out of its "1 of N" and the stack's spot moves to the rest's
middle, and with fewer than two left the card goes. A pinned card whose
active photo was taken off goes as well, the active photo being one
outside the stack now. A lone pin's card goes with its pin, rather than
waiting for the pointer to move.

**A lone pin's card is a stack's of one.** A lone pin's card first
came up at once under the pointer and went as soon as it left, so it
behaved unlike a stack's beside it. A lone pin is now a stack of one
to the card: it comes after the same rest, stays while the pointer is
on the pin or the card, and a second click on the pin, its photo the
only one chosen, pins it up. It has no arrows and no "1 of N", and
like a stack's it takes the clicks on it, rather than the map under it
taking them and putting a pinned card away. A click
on a pin that is one of several chosen makes it the only one, as
before, and puts up no card: the second click pins it.

**Where the card stands.** The map draws a cluster at its pins' middle;
the card stands over the mean of its photos' positions, close enough at
the zooms a cluster is drawn at. It is placed again on each frame the
map draws, so a drag carries it.

**Delete asks.** On the map, Delete or Backspace over more than one
chosen photo, which is what a click on a stack leaves, asks: all the
selected photos' positions, or only the active photo's. The active
photo is the default and Enter's, the smaller change; Cancel and
Escape take nothing off. Over one photo it takes the position off at
once, as before. Only chosen photos with a position count: with one of
them placed it asks nothing and takes that one's off, so Delete after
Active took one of two off acts on the other at once, and All selected
writes nothing on the photos that had none. When the active photo is one
with none, it asks still, but Active is off: a rest on it says "The
active photo has no position", and Enter is Cancel's. An off button
with words takes the pointer for its tip and nothing else, as an icon
button already did. LOCATION's Remove and the map's own button still act
on every chosen photo: they say so.

Tests: a chosen stack's arrows step the active photo through it, round
at the ends, keeping the set; a hovered stack's arrows turn only its
card; a click on an arrow reaches it and the card stays; a second click
on a chosen stack pins its card; a position taken off drops its photo
from a card, and a card with fewer than two goes; a hover's card goes when left and a
pinned one stays, going once the active photo leaves the stack; the
cover score puts the active photo first; Delete over two chosen photos
asks, and Cancel, Active and All selected each do what they say; over
one, or over several with one placed, it asks nothing; with the active
photo unplaced, Active is off, says why, and Enter cancels. The
rest's half second needs a drawn map to hit a cluster, so it is
checked by hand.

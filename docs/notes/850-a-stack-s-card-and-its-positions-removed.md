# §850. A stack's card, and its positions removed (2026-12-08)

**The card.** A click on a cluster chooses every photo in it and opens
the first in the list's order, as before. It now also puts up the
cluster's card, the hover card a lone pin has, held over the stack:
the active photo, its name, kind and when it was taken, "1 of N", and
an arrow on either edge of the photo. An arrow makes the next or the
previous photo in the stack the active one, round at the ends, and
keeps the set chosen: the panels show that photo, and Delete or the
METADATA panel act on it. The card follows the stack as the map moves,
over it or under it when there's no room above. It goes when the set is
one photo again (Escape, a click on a pin or the bare map, a click in
the strip), or when the active photo is one outside the stack. A click
with Ctrl or Shift adds the cluster to the set and puts up no card: the
set is no longer the stack.

**The stack's picture follows.** A pin now carries whether it is the
active photo, `cur`, and a cluster's cover counts it above everything
else (§849's score, with `cur·8e9` on top). So the top card of the
stack is the photo the card shows, as the arrows step.

**Where the card stands.** The map draws a cluster at its pins' middle;
the card stands over the mean of its photos' positions, close enough at
the zooms a cluster is drawn at. It is placed again on each frame the
map draws, so a drag or a zoom carries it.

**Delete asks.** On the map, Delete or Backspace over more than one
chosen photo, which is what a click on a stack leaves, asks: all the
selected photos' positions, or only the active photo's. The active
photo is the default and Enter's, the smaller change; Cancel and
Escape take nothing off. Over one photo it takes the position off at
once, as before. LOCATION's Remove and the map's own button still act
on every chosen photo: they say so.

Tests: the arrows step the active photo through the stack, round at
the ends, keeping the set, and the card goes when Escape collapses the
set; the cover score puts the active photo first; Delete over two
chosen photos asks, and Cancel, Active and All selected each do what
they say; over one, it asks nothing.

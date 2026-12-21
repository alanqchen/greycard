# §1013. Placing photos on the map, and dragging a pin off (2026-12-07)

**The filmstrip is the tray.** Photos with no position were placed by
filtering the strip to them, with the map's "N with no position"
button, and dragging them onto the map. That stays the way, with no
tray of its own: another branch's Map View drew a second strip of
unplaced photos over the map, which shows the same photos twice and
covers the map, and keeps its own list beside the filter's. Here the
button adds `has!=gps` to the filter's text and the strip is the tray.
The index's `pos_lat` and `pos_lon` hold a position set by hand over
the camera's, so a photo placed leaves the strip once its row is
written, and one whose position comes off joins it.

**A verb, then a mode.** "2 with no position" read as a fact about the
photos, and its × as closing a notice. Off, the button says what it
does: **Place 2 photos…**. On, it is the mode, **Placing · 2 left**,
counting down as photos are dropped, with **Done**; with none left,
**All placed** and the same Done. On, it is as solid as off, so the map
doesn't show through it, with an edge in the accent; Done is the
accent with the dark text a primary button has. It used to go when the count reached
none, leaving an empty strip and nothing on the map to undo the
filter with. The button keeps no state: it is on whenever the filter's
text asks for no position, however it got there (the button, typed, a
saved filter) and however it is spelled (`has!=location`). Done takes
out only those terms; the rest of the filter stays as typed.

**Faded pins.** The map draws the pins of the rows the strip lists. With
the strip filtered to photos with no position, it would draw none, and
a photo dropped would vanish from both once placed. While placing, the
map also draws, faded, the photos the filter would list without its
"no position": the same filter run once more, its index pass included,
when the list is made. A faded pin is not a row, so a click, a hover
or a lasso chooses nothing; it can still be dragged, to move it or
take it off. A cluster of nothing but faded pins is faded too. Their
ids start at `FADED` (10⁹), above any row's.

**Dragging a pin off.** A pin let go over the strip has its position
taken off, the same change as LOCATION's Remove: one undo step, the
camera's GPS hidden on the map and left out of exports until
LOCATION's Camera's brings it back. The strip says so while the pin is
over it. A pin drag carries its own photo alone, as before, so several
photos are taken off together with Remove; a cluster doesn't drag, and
locked pins (Ctrl+K) don't lift. Let go elsewhere off the map, or Esc,
and the pin goes back. The place names stay, as Remove leaves them;
whether to clear the names still reading what was looked up for the
old spot is open in the backlog.

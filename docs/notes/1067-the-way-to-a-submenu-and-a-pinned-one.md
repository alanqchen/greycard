# §1067. The way to a submenu, and a pinned one (2026-12-14)

§907 left three things about a submenu to a single rule: while one is
up, a row of the menu under it answers the pointer only after the
pointer has rested there for 250 ms. That rule kept a diagonal pass to
the submenu from switching to the rows it crossed, and it cost every
other move the same wait. A parent row did not light until the pointer
stopped, a pointer that kept moving along the parent menu changed
nothing, and a submenu shut the moment another row took over, with no
room to come back. This section replaces the rest with three rules.
The structure of §907 stays: each menu's popup covers the window, and
a submenu's backdrop sees the pointer over the menus under it.

**The way to the submenu.** The backdrop keeps the pointer's last
place. A move is on its way to the submenu when it goes toward the
card's near side and ends inside the triangle from where it began to
the two corners of that side, half a row past each
(`MenuSizes.aims`). The triangle is taken from the last place at every
move and not from where the pointer left the row, so a curved path
holds as long as each step heads for the card, and no record of the
leaving is needed. It reads the card's place in the window
(`MenuState.cards`), so a submenu on the left of its menu, or one
shifted to stay in the window, needs nothing of its own. A move on the
way lights no row. A stop on the way for 300 ms is a stop on the row
there.

**A lit row.** A move that is not on the way lights the row under the
pointer at once (`MenuState.warm`, a row's `hot`). The row is lit and
does not yet hold the keys: Slint gives a closing popup's keys back to
the row that opened it, so a row under a submenu takes them only as
the submenu shuts, as in §907. Onto the submenu's card, off every
card, or with the submenu shut, no row is lit by this
(`MenuState.cool`).

**The delays.** A submenu still opens after the pointer has rested
200 ms on its row. Under another row's submenu the same 200 ms run
from the row's being lit, and the new submenu takes the old one's
place. A plain row lit under a submenu shuts that submenu after
300 ms, counted by the row that opened it from the pointer's coming
to another row, and not started again by moves among the rows. The
pointer back on the submenu, or on its own row, within that time
keeps it. The same time forgives a step the triangle read wrong: the
next step toward the submenu puts the row out again. Off every menu,
nothing is lit and the submenu stays, as it did.

**A pinned submenu.** A submenu opened by a click on its row, or by
Right or Return, is pinned, and a click on the row of one the pointer
opened pins that. A pinned submenu does not shut when the pointer
leaves it, and a rest on another submenu's row opens nothing beside
it, since that would shut it. The rows under it still light. A click
on another row ends it: a submenu row opens its own, pinned in its
turn, and a plain row is picked. Left, Esc and a pick are as before.
A second click on a pinned row leaves it up, so a double click does
not open and shut it. The pin is for a hand that cannot hold the
pointer on a path, and for a trackpad that drifts. The menu at each
depth has one pin, kept by the submenu's number
(`MenuState.pins`), so a shut submenu's late word does not clear the
pin its successor has just taken.

**Left as it was.** A row that is off answers nothing under a
submenu, as in §907. A click on a row under a submenu acts at once.

**Tests.** `panel::pop_menu`'s tests move the pointer and the clock: a
slow pass toward Rating's submenu across Pick switches nothing, on the
right and on the left of the menu, and the same row crossed away from
the submenu shuts it. A stop on the way becomes a stop on the row. A
move down the menu opens Label's submenu after 200 ms. A submenu
outlives a short visit to another row and not a long one. A submenu
opened by a click, pinned by a click after the pointer opened it, or
opened by Right stays through a rest on other rows, and a click on
another submenu's row moves the pin. With `aims` made to answer no,
the three tests of the way fail.

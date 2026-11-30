# §773. The masks list popped out, by choice (2026-11-30)

§772 put the masks list back at the top of the Masks tab. Floating it
over the picture (§757's card) still has a use: on a short screen the
pinned list and the sections under it share the panel's height, and a
list over the picture gives the sections all of it. So the card stays,
as a choice the list's own header offers, off by default.

**One list in two places.** The button at the right of the list's
header, after New mask, pops it out; the same button on the card docks
it back. Both are the one `AdjustmentsList`, so its rows, menus and
the chosen mask's controls are the same either way; only its room
differs. In the panel it gives up rows before the sections' view goes
under 214 px; over the picture it has no sections under it and gives
them up only to stay inside the picture. The button is `Section`'s
`tool-icon` and `tool-label`, an icon after the header's action, so
another section can take one later without a component of its own.

**Kept.** `masks_popped` in the settings keeps the choice, written as
the button is pressed, and `masks_place` the card's place as a drag
of its grip ends, an offset from the picture's top right corner held
inside the picture.

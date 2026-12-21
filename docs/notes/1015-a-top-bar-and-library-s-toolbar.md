# §1015. A top bar, and Library's toolbar over every view (2026-12-08)

**The top bar.** A row across the window's top, `TopBar`, as tall as
the side strips are wide (`top-h`, `Theme.sidebar-strip`), with the
strips and the body starting under it. It takes the jobs, the update
and the help icons from the module strip's foot, at its right in that
order: jobs, a newer release while there is one, help. The strip is
48 px wide, which holds a ring
and a count and no words, so what the jobs were doing was a click
away in the popover's head; the bar has the room, and says it beside
the ring ("Exporting", "+1 · 2 pending"), with the list opening under
it. The count badge went with the icon (`jobs_badge`): the words say
the same. The bar's left is kept clear for moving back and forward
through what was shown, which is not built. It carries no name or
logo. The update's popover and the Help menu open under the bar's
right end, as the jobs' list does. The export queue's icon stays at
the module strip's foot over Settings: it opens a module, as the
icons over it do.

Everything placed in the window's own coordinates takes `top-h`: the
grid, the map (`map-top`, which a frame dragged from the strip is
measured from), the panels and their edges, the strips, and the room
at the head of the laid-out body.

**Library's toolbar.** The grid's header was the grid's own, so the
Loupe and Compare had none and carried a second view switch over the
photo. The header is now `LibraryBar`, placed by the window over the
grid, the Loupe and Compare alike; the grid keeps an empty room of
the same height at its head (`LibraryBarRoom.high`, said once for the
bar and both rooms), so the scroll's hold under a header that grows
is as it was, and the viewport's column has the same room over the
photo. The Export module's queue row is the same component, as it
was the same header. The bar is away in the lightbox, on the map and
in Develop.

In the row: the filter's tabs, the saved filters and Clear at the
left; the status line between; the archive's button and Rejects;
Sort; Tile size, over the grid alone; and the view switch last. The
saved filters sat in the middle of the row because `FilterPresets`
is a layout aligned to its end and took half the spare room; in the
bar it takes none. Lightbox is the switch's fourth item: it is a way
of seeing the folder, with the other three, and is never lit, since
the bar is away while it is up. The status line is said over the
grid alone, the viewport's own plate saying it elsewhere.

With the bar over the photo, the switch over the photo's corner is
gone, and the marks take the corner back. The pill and Compare's
count stay over the photo and fade as before (§1013).

**The menu bar in full screen.** `MenuBar`'s `visible` follows the
window's `full-screen`, so F11 leaves the picture the whole screen;
the menu's shortcuts are still the window's. Not on a Mac
(`menu-bar-leaves-full-screen`), whose own bar slides away by itself
and would lose its application menu.

**The photo's card.** The card's closed line in Library and on the
Map was when and which camera and lens, which no panel is wide enough
for, and all of it was said again under the line once open. In Library, on the
Map and in the Export module it is now two lines, closed: the file's name with when it was
taken at its right ("Jul 25, 10:08", `short_when`, an asterisk on a
shifted time), and the exposure under them, or the camera where there
is none. Open, the body and lens, the size, and the whole time with
the camera's JPEG beside it, nothing said twice. The two lines and
the body that opens under a rule are a kit component, `ExpandCard`,
for any card of that shape; the photo's card is its first use.
Develop's card is as it was: one line, the exposure, centred, opening
to the file's name and the rest. Its panel is the edit's, and one
line is all the card takes from it. It is the same `ExpandCard`, with
`one-line`: the line alone over the same body, its rows spaced as a
list.

**The small map's provider.** METADATA's small map is drawn again
only when what it shows has changed, told by a hash, and its style
is laid again only when the style's own hash has. Both hashed the
view's name and the theme's colors and not whose style it was, so
"street" from one provider and "street" from the next were the same
and the map kept the first provider's tiles. The hash takes the
provider's id and whether its key is in (`mini::styled`).

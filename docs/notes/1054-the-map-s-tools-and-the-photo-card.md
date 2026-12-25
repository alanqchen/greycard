# §1054. The Map's tools, and the photo's card in every module (2026-12-08)

Map had two tools (§759) that showed nearly the same panel. Location
was Library's sidebar with LOCATION put over it; Info was Library's
sidebar alone. The Info icon on the Map did nothing but hide LOCATION,
and METADATA's Location group, below, said the place a second time.

**Each tool holds its own.** Location is where: the photo's card, then
LOCATION (the position, its Copy to selected, Remove and Camera's, the
place names and Fill in from position). Info is Library's sidebar:
the card, then METADATA. On the Map, METADATA's Location group is one
line saying where, and a click on it lights the Location tool, the
one place the Map edits it. This keeps the panels apart as Develop's
are: no tool's panel holds another's.

**The card while placing.** The Location tool would otherwise not say
which photo it is placing, or when it was taken, which is what a
position is matched against (by eye now, against a track log later).
So it is headed by the photo's card: Develop's own (§757), not a new
look, lifted into a component of its own (`PhotoCard`). Closed, it
says when and which camera; a click opens it on the file, the lens,
the exposure and the size, and it stays open or shut as Develop's
does (`info_expanded`, one setting for all three modules).

**Library too.** Library's INFO section said the file's name and its
size and little else. The card takes its place, so each module heads
its right sidebar the same way, and opened it says more than INFO did.
Develop's card keeps leading with the exposure, which is what Develop
is about; Library's and the Map's lead with when and with what.

**Everywhere else INFO was.** Library's Loupe (§1055) kept INFO as a
section over METADATA, and Develop's Info tab, which leaves out the
panel's head and so its card, had INFO too. Both now open on the
card: the Loupe's leading with when and with what, as Library's grid
does, the Info tab's with the exposure, as Develop's other tabs do.
The Loupe's sections to order are METADATA alone, a saved order
naming INFO dropping it as any section gone. With no INFO left
anywhere, `InfoSection` and its fold go. The Export module (§1053)
heads its right panel with the card too, Library's, over PHOTO; PHOTO
loses its name line, the card's now, and keeps what the queue says of
the photo: its tags, its output size and the way to its edit.

**A row that wraps.** At the panel's narrowest (280 px) LOCATION's
Copy to selected, Remove and Camera's were cut to a few letters each,
as a horizontal layout shrinks what does not fit. They are now in
`WrapRow`, a kit component over Slint's `FlexboxLayout`: its children
left to right at their own widths, a child that does not fit on the
next line. It holds the one thing easy to get wrong, that a wrapping
layout does not tell the column around it its height for a width: the
row keeps the width it is given and takes the height of its lines. The
keyword chips, which did this by hand, use it too. A grid of equal
columns (three to two to one) is not in the kit: nothing in the panels
needs one, and a short last line in a flow would stretch unlike the
lines above.

**Left for later.** With several photos chosen, the card is still the
current photo's, as LOCATION's Copy to selected is. A count and the
span of their times ("3 photos · 6:42–7:10 PM") would need the times
of the whole set read for it, and waits.

**Tests.** `sidebars::the_card_heads_library_and_the_map_and_location_stands_alone`
counts the card, INFO, LOCATION and METADATA in Library and in each
Map tool, and clicks the Info tool's place line onto Location.
`sidebars::locations_buttons_wrap_whole_at_the_narrowest_panel` has the
three buttons on one line at 460 px and Camera's on a second at 280,
each as wide as before. The viewport test that opens Develop's
card finds it by its new ids.
`sidebars::the_loupe_s_panel_is_headed_by_the_card` has the Loupe's
card over METADATA and an order of METADATA alone; the strips' test
has the card on Develop's Info tab.

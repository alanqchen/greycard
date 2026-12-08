# §853. The Map's tools, and the photo's card in Library (2026-12-08)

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
is about; Library's and the Map's lead with when and with what. INFO
stays where it is still a section: Develop's Info tab and culling.

**Left for later.** With several photos chosen, the card is still the
current photo's, as LOCATION's Copy to selected is. A count and the
span of their times ("3 photos · 6:42–7:10 PM") would need the times
of the whole set read for it, and waits.

**Tests.** `sidebars::the_card_heads_library_and_the_map_and_location_stands_alone`
counts the card, INFO, LOCATION and METADATA in Library and in each
Map tool, and clicks the Info tool's place line onto Location. The
viewport test that opens Develop's card finds it by its new ids.

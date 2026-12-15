# §950. The filmstrip in tiles or fitted (2026-12-14)

At the default height the strip and its bar took 183 px and the
picture was 91 of them. Across the row the pictures sat 12 px apart,
and no cell was narrower than 124 px (§527, widened since for the
bottom line of §774), so a portrait was 61 px of picture at a pitch of
132. The vertical room was all spoken for: the two 16 px lines hold
9 and 10 px glyphs, and the foot is the scroll bar's press band. What
could give was the width, and the lines themselves for someone who
does not want them.

## The decision

The strip has three layouts, a divider that can be turned off, and
three things a cell may show, chosen from a right-click and in
Settings, Filmstrip.

**Flexible tiles,** the default (`Tiling::Shaped`). A cell is as wide as its picture and
its ring, and with a line never narrower than the 124 px floor, as the
strip was. Between two tiles is a 1 px line and nothing else, with
8 px at the row's ends, where cells were 8 px apart and had 12. A tile carries the name's line above the picture
and the rating's line below, as §774 has them, and each can be put
away. Each line put away gives its 18 px to the viewport, and with
both away the floor goes too, so a tile is its picture's width.

**Fixed tiles** (`Tiling::Even`). Every cell is one width, a landscape's at the row's
height (141 px at the default), with its picture centered in it. A
picture wider than the tile is drawn at the tile's width and shorter,
centered in the row's height. The divider and the lines are the
flexible tiles'. A row of one width reads evenly and a late shape moves
nothing, at the cost of room: a picture narrower than 4:3 has 141 px
where a flexible tile gives it 124.

**Edge-to-edge** (`Tiling::Fitted`). Every cell is its picture's shape at the row's height and
nothing else, with the strip's ground for a 1 px divider between one
and the next and no pad at the row's ends or above it: the pictures
start right under the strip's bar. A fitted cell has neither
line. The strip is 110 px tall at the default where tiles with both
lines are 147.

**Photo badges.** The marks on the picture's top right corner (an
edit, a crop, denoising, a collection, a location) can be put away in
any layout.

**Divider lines.** The 1 px divider can be turned off in any layout,
and its pixel goes with it, so neighbors touch.

The first names were Even tiles, Shaped tiles, Fitted and Status
marks. In use they did not say what they did: "shaped" and "even" read
as the same thing, and "status" named nothing a user could point at.
The new names say what changes: a tile's width is fixed or follows the
photo, the third layout runs the photos edge to edge, and the marks are the
badges on a photo. The code keeps the first names, and so does the
settings file, so a file written before still reads. The third layout
was first renamed Photos only, which said less than it showed: a
rating and a flag still sit on each picture. Edge-to-edge names what
sets it apart, photos touching each other and the bar.

## What moves when a line is away

With no bottom line, in tiles or fitted, a rating and a flag are read
on the picture's bottom left corner in the pill the loupe uses
(`ThumbBadges`), at the glyph size the top right badges take for the
picture's height (`MarkFit.glyph`, at most 12 px), so the two corners
match. The stars as a count and one star so the pill fits
the 46 px sliver that is the narrowest picture the strip draws. They
are set by the keys, the frame menu, and the bar's marks (§922). The
stack's control sits on the picture's bottom right corner, on every
member, since a member's place in plain words does not read over a
picture. Where the pill and the control do not both fit, the pill
gives way.

A cell with a line has a plate, and a color label tints it (§774). A
cell with no line has none, so the label is a 3 px band under the
picture, which the strip gives 3 px of room for.

A fitted picture has no room round it for a ring. The selection's
ring, and a faint one under the pointer, are drawn over the picture's
edge. An open stack's run wears a line along its pictures' top edge, drawn
over them, since there is no room above the row to hold it.

## The menu

The menu lists Flexible tiles, Fixed tiles and Edge-to-edge, then
Divider lines, then File names, Ratings and flags, and Photo badges.
It opens from a right-click on the strip's bar (with Hide filmstrip
under it) and on the strip's empty space, and a thumbnail's own frame
menu has it as a Filmstrip submenu, since a right-click on the strip
mostly lands on a photo. Under Edge-to-edge the two lines stay listed
and greyed. File names reads off, since the layout has no names.
Ratings and flags reads on, since a rating and a flag still show, on
the picture's corner. The menu
keeps one length in every layout, and going back to tiles brings back
the lines as they were. Settings has the same rows in a category of
its own, Filmstrip, after Library: Layout and Divider lines, then the
three things a thumbnail shows. Under Library they made a long sheet
longer and were hard to find. The look is kept
in the settings file as `strip_look`, written as a choice is made and
only when it is not the default.

## Where it lives

`strip::Look` is the layout (`strip::Tiling`), a tile's two lines and
whether there are dividers (`gap` is 0 without),
and `strip::cell` and `Layout::new` take it. The window's `StripLook` holds the choices
and derives what a cell draws from them: the ring, the lines' heights,
the band, and one number, `layout`, for what the row's arithmetic
reads. A change of that number calls `strip-sized`, the path a drag on
the strip's edge takes (§605), so the row is laid out again and held
still about the selected frame (`strip::held`). `cells::strip_layout`
caches by the look beside the height and the shapes' number. The
tile's ring and the divider are Rust's constants, set on the window
once.

**The divider.** One width, `strip::DIVIDER`, in every layout. We
tried 2 px and 4 px gaps between tiles and a 2 px divider between
fitted pictures in snapshots. A gap between tiles does not read, since
a tile's ground is the strip's, so the tiles' divider is a line the
cell draws after itself in the border's color, on every tile but the
last. At 1 px it parts the names and the stars of two neighbors and
stays quiet. Fitted pictures need no line: the ground between them is
lighter than a dark picture's edge.

The name's line and the rating's line are each under an `if`, so a
fitted strip makes neither's elements.

## The tests

`strip::tests` lay out the three looks: an even tile's one width and
its floor on a short row, a picture's size in it, a shaped tile's
width down to the floor, fitted cells a divider
apart from the row's start, what a scroll shows, the reveal, the hold
under late shapes, the hold across a change of look, and cells that
touch with the dividers off.
`panel::strip_look::tests` check in the window that the strip is as
tall as its look needs, that a cell draws the lines its look has and
sits where the layout puts it, that a rating reads on the picture
where its line is away and fits the narrowest picture, that another
look keeps the selected frame where it was, and that the bar's menu
lists and sets the choices, and that a thumbnail's frame menu offers
the Filmstrip submenu. `settings::tests` read the look
leniently.

## What it measured


On a folder of paintings, few of them as wide as a landscape, at 1500
wide and the default height, in a `--snapshot`: ten frames whole and
part of an eleventh before. Flexible tiles show the same ten and most
of the eleventh, fixed tiles nine and part of a tenth, flexible tiles
with both lines away thirteen and most of a fourteenth, and edge to
edge fourteen and part of a fifteenth. The strip is 2 px shorter in tiles with both
lines, 35 px shorter with neither, and 39 px shorter edge to edge.

# §944. The filmstrip in tiles or fitted (2026-12-14)

At the default height the strip and its bar took 183 px and the
picture was 91 of them. Across the row the pictures sat 12 px apart,
and no cell was narrower than 124 px (§527, widened since for the
bottom line of §774), so a portrait was 61 px of picture at a pitch of
132. The vertical room was all spoken for: the two 16 px lines hold
9 and 10 px glyphs, and the foot is the scroll bar's press band. What
could give was the width, and the lines themselves for someone who
does not want them.

## The decision

The strip has three layouts and three things a cell may show, chosen
by a right-click on the strip's bar and in Settings, Library,
Filmstrip.

**Shaped tiles,** the default. A cell is as wide as its picture and
its ring, and with a line never narrower than the 124 px floor, as the
strip was. Between two tiles is a 1 px line and nothing else, with
8 px at the row's ends, where cells were 8 px apart and had 12. A tile carries the name's line above the picture
and the rating's line below, as §774 has them, and each can be put
away. Each line put away gives its 18 px to the viewport, and with
both away the floor goes too, so a tile is its picture's width.

**Even tiles.** Every cell is one width, a landscape's at the row's
height (141 px at the default), with its picture centered in it. A
picture wider than the tile is drawn at the tile's width and shorter,
centered in the row's height. The divider and the lines are the
shaped tiles'. A row of one width reads evenly and a late shape moves
nothing, at the cost of room: a picture narrower than 4:3 has 141 px
where a shaped tile gives it 124.

**Fitted.** Every cell is its picture's shape at the row's height and
nothing else, with the strip's ground for a 1 px divider between one
and the next and no pad at the row's ends. A fitted cell has neither
line. The strip is 110 px tall at the default where tiles with both
lines are 147.

**Status marks.** The marks on the picture's corner can be put away
in either layout.

## What moves when a line is away

With no bottom line, in tiles or fitted, a rating and a flag are read
on the picture's bottom left corner in the pill the loupe uses
(`ThumbBadges`), the stars as a count and one star so the pill fits
the 46 px sliver that is the narrowest picture the strip draws. They
are set by the keys, the frame menu, and the bar's marks (§916). The
stack's control sits on the picture's bottom right corner, on every
member, since a member's place in plain words does not read over a
picture. Where the pill and the control do not both fit, the pill
gives way.

A cell with a line has a plate, and a color label tints it (§774). A
cell with no line has none, so the label is a 3 px band under the
picture, which the strip gives 3 px of room for.

A fitted picture has no room round it for a ring. The selection's
ring, and a faint one under the pointer, are drawn over the picture's
edge. An open stack's run wears a line over it where the tiles' band
would be.

## The menu

The bar's menu lists Even tiles, Shaped tiles and Fitted, then File
names, Ratings and flags, and Status marks, then Hide filmstrip. Under Fitted the two
lines stay listed, greyed and checked as they were chosen. The menu
keeps one length in every layout, and going back to tiles brings back
the lines as they were. Settings has the same rows. The look is kept
in the settings file as `strip_look`, written as a choice is made and
only when it is not the default.

## Where it lives

`strip::Look` is the layout (`strip::Tiling`) and a tile's two lines,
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
under late shapes, and the hold across a change of look.
`panel::strip_look::tests` check in the window that the strip is as
tall as its look needs, that a cell draws the lines its look has and
sits where the layout puts it, that a rating reads on the picture
where its line is away and fits the narrowest picture, that another
look keeps the selected frame where it was, and that the bar's menu
lists and sets the choices. `settings::tests` read the look
leniently.

## What it measured


On a folder of paintings, few of them as wide as a landscape, at 1500
wide and the default height, in a `--snapshot`: ten frames whole and
part of an eleventh before. Shaped tiles show the same ten and most of
the eleventh, even tiles nine and part of a tenth, shaped tiles with
both lines away thirteen and most of a fourteenth, and fitted fourteen
and part of a fifteenth. The strip is 2 px shorter in tiles with both
lines, 35 px shorter with neither, and 39 px shorter fitted.

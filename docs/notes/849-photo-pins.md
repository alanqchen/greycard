# §849. Photo pins (2026-12-07)

**What.** Each pin on the Map is its photo's thumbnail: a rounded square
in a frame, with a tail whose tip is the spot. A cluster is a stack of
two cards with its count on a badge, and its top card is one of its
photos. The frame takes the pin colours the dots had: light on the dark
themes, dark on the light one, and the chosen colour, with a ring of
the ground around it, for a chosen photo. A pin whose thumbnail hasn't
come yet is the strip's empty tile until it does. Faded pins (§846)
are the same pictures at the same 40%. METADATA's small map keeps its
dots: at its size a photo would be a smudge, and the photo is beside it.

**Drawn by us, named by the style.** Each pin's picture is a style
image drawn in `pin.rs`, on the CPU, at the map's pixel ratio: rounded
rectangles and the tail as signed distances, with coverage for the
edges, a soft shadow, and the photo cropped to its centre square and
box-sampled down. The style's pin, cluster and count layers become
symbol layers whose `icon-image` names the picture: `p-<key>` for a
photo, `c-<key>` for a cluster topped by that photo, `-sel` when it is
chosen. The key is the photo's index in the window's list. The map asks
for a picture the first time a frame wants it (`StyleImageMissing`),
and the window draws it from the thumbnail it already holds, turned as
the strip shows it. So only the pictures in view are drawn, and the
library's unused-image policy lets go of those long out of view, to be
asked for again.

**A cluster's photo.** A cluster's `cover` property is the largest of
`sel·4e9 + (1 − fade)·2e9 + key` over its pins, so its top card is a
chosen photo if it holds one, else one drawn in full over a faded one,
then the last in the list's order. The key is `cover mod 2e9`. Its
count sits on the picture's badge at a fixed offset, in ems of the
count's size, which scales with the pins.

**Size.** A pin is 44 px of photo at zoom 13 and in, down to 68% of
that at zoom 3, so a country's worth of trips stays readable. The
chosen pin is drawn above the rest (`symbol-sort-key`). Clicks still
hit the layer's features: a picture's box is the pin.

**When it is drawn again.** A thumbnail that comes or changes (an edit,
a turn) redraws the pictures of it the map holds. A theme change loads
the style again, which drops every picture; the map asks for them anew.

**Not yet.** The pin being dragged is still the drawn teardrop, and a
cluster's back card is a blank card, not a second photo.

Tests: a pin's picture at ratio 2 is its photo framed with a tail to the
spot; a chosen one is framed in the chosen colour, and one with no
photo has the empty fill; a stack's badge is where the style writes the
count; the style names each picture as above and keeps its layers'
order; on the live map, a pin's photo is drawn above its spot, follows a
drag and a zoom, and answers a click.

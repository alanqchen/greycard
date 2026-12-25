# §1050. Photo pins (2026-12-07)

**What.** Each pin on the Map is its photo's thumbnail: a rounded square
in a frame, with a tail whose tip is the spot. A cluster is a stack of
two cards with its count on a badge, and its top card is one of its
photos. The frame is light on every map and in every theme, as a
print's border is: the dots' colours, light on the dark themes and dark
on the light one, mixed both on one theme's maps, since a provider's
imagery and some light themes' maps are dark. A chosen photo's frame is
the window's accent (Lambda's orange, the others' blue), with a ring of
the ground around it. The count is dark on the badge, light or accent. A cluster's back card, turned
7°, is a second of its photos, in the plain frame a little darker; in
the chosen colour only when every photo in the cluster is chosen, so a
blue stack with a plain back card says "some of these". A pin whose
thumbnail hasn't come yet is the strip's empty tile until it does. Faded pins (§1047)
are the same pictures at the same 40%. METADATA's small map keeps its
dots: at its size a photo would be a smudge, and the photo is beside it.

**Drawn by us, named by the style.** Each pin's picture is a style
image drawn in `pin.rs`, on the CPU, at the map's pixel ratio: rounded
rectangles and the tail as signed distances, with coverage for the
edges, a soft shadow, and the photo cropped to its centre square and
box-sampled down. The style's pin, cluster and count layers become
symbol layers whose `icon-image` names the picture: `p-<key>` for a
photo, `c-<key>-<under>` for a cluster topped by photo `key` with
`under` behind it; `-sel` when it is chosen, and for a cluster `-all`
when its count of chosen frames is its size. The key is the photo's
index in the window's list. The map asks for a picture the first time
a frame wants it (`StyleImageMissing`), and the window draws it from
the thumbnail it already holds, turned as the strip shows it. So only the pictures in view are drawn, and the
library's unused-image policy lets go of those long out of view, to be
asked for again.

**A cluster's photo.** A cluster's `cover` property is the largest of
`sel·4e9 + (1 − fade)·2e9 + key` over its pins, so its top card is a
chosen photo if it holds one, else one drawn in full over a faded one,
then the last in the list's order. The key is `cover mod 2e9`. The
back card's photo is the cluster's lowest key or its highest
(`first`, `last`), whichever isn't on top: a cluster has two pins at
least, so the two cards always differ. Its
count sits on the picture's badge at a fixed offset, in ems of the
count's size, which scales with the pins, in the heaviest upright font
the style names: the first named was a provider's italic for water.
The count is 13 px at zoom 13, a size up from the style's labels, so it
reads on a stack drawn small (§1063).

**Size.** A pin is 44 px of photo at zoom 13 and in, down to 68% of
that at zoom 3, so a country's worth of trips stays readable. The
chosen pin is drawn above the rest (`symbol-sort-key`). Clicks still
hit the layer's features: a picture's box is the pin.

**When it is drawn again.** A thumbnail that comes or changes (an edit,
a turn) redraws the pictures of it the map holds. A theme change loads
the style again, which drops every picture; the map asks for them anew.

**A pin dragged.** The pin lifted off the map by a drag, over the map
or over the strip to take its position off, is the same picture: the
window draws it with `pin::draw` at its own scale and shows it as an
image, its tip above the pointer as the teardrop's was, so what is
carried is what lands. A frame dragged from the strip keeps its card
and the teardrop under it: it is a photo on its way to becoming a pin,
not a pin.

Tests: a pin's picture at ratio 2 is its photo framed with a tail to the
spot; a chosen one is framed in the chosen colour, and one with no
photo has the empty fill; a stack's badge is where the style writes the
count, its back card shows the second photo, and is in the chosen
colour only when every photo is; the style names each picture as above
and keeps its layers' order; a pin lifted is its photo drawn at the
map's size, or the empty card with no thumbnail. On the live map, two
pins close together ask for their cluster's picture with the chosen
photo on top and the other behind it, and for `-all` once both are
chosen; a pin's photo is drawn above its spot, follows a drag and a
zoom, and answers a click.

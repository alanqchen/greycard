# §1010. The map's photo card (2026-12-08)

The card a pin or a stack puts up on the map (§1008, §1009) was the
strip cell's hover made bigger: the name and kind on top, a small
photo, when it was taken under it, 184 px wide. It is now laid out for
the map, where the photo is the reason to look and the place is
already under it.

- **The photo leads.** It runs edge to edge along the card's top, 248
  px wide, in a frame of one height, a 4:3 box of 186 px, whatever the
  photo's shape; a photo of another shape is shown whole on the base
  inside it, not cropped, as everywhere else a photo stands for its
  file. The frame first followed the photo's shape, between 120 and
  200 px, and stepping through a stack moved the arrows and the words
  with each photo; one height keeps them still. For the same reason a
  stack's card keeps its second line, empty, for a photo the index
  hasn't read.
- **Under it, when and how.** When it was taken, in the text colour and
  semibold, and the exposure line the cull panel shows (focal length,
  aperture, shutter, ISO), read from the index the same way
  (`cull::shot_text`), in the secondary colour. A stack's card puts
  "2 of 3" at the end of the first line. A photo with no time says its
  name there instead; one the index hasn't read has no second line.
- **No name or kind.** The strip and the grid say those; on the map
  they crowded the line that says something the map doesn't.
- **Round arrows on the photo**, on the dense plate the strip's badges
  use, dark in every theme.
- **The caret stays,** in the card's raised colour under the words, so
  it hangs off the panel it belongs to. A card put under its pin, for
  want of room above, has the caret on its photo's edge, in the photo's
  base colour.
- **Its own picture.** The card first showed the photo its strip row
  carried, and a row carries its picture only while the strip or the
  grid has a cell for it (`settle_pictures`), so a pin whose row was
  scrolled off showed an empty card until a click brought the row
  into view. The card's picture is now made by Rust from the
  thumbnail in hand, by the strip's own code (`browser::picture_of`,
  which `show_thumb` uses too), when the card's photo changes, and
  again when its thumbnail comes while the card is up. Every frame's
  thumbnail is asked for when the folder opens, so none is made here.
- **Over its pin, not the pointer.** A lone pin's card first followed
  the pointer as it moved on the pin. It now stands over the pin's
  spot, as a stack's card does, 58 px up to clear the 56 px pin, and
  is kept there as the map moves: the card is the pin's, and holds
  still while the pointer is on it. It is the stack's card with one
  photo (§1009).

Everything but the arrows' plate is a theme token: raised, base,
border-strong, text, text-secondary, radius-lg. Mockups of the
directions weighed, and of this one in each theme, were made for the
choice; this is the one kept.

Tests: a stack's card keeps its arrows in place stepping from a wide
photo to a tall one (`the_card_holds_its_height_through_a_stack`), and
a pin's card moves with its pin's spot (`a_pin_s_card_stands_over_its_pin`),
and shows its photo with no strip cell for it, and once its thumbnail
comes (`a_pin_s_card_shows_its_photo_off_the_strip`).
The arrows' tests (§1009) still find them by their labels.

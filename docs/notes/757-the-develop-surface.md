# §757. The develop surface (2026-11-26)

With the sources gone to Library (§756), the Develop workspace is the
picture and the tools that act on it. This section covers what moves
onto the picture, what moves next to it, and the eye that turns each
tool on and off.

**The zoom lives in the Navigator.** The Navigator's header carries
Fit · Fill · 1:1 · ▾, with 2:1, 4:1 and the smaller ratios under the
arrow, as Lightroom's has. The zoom menu over the picture (the
`ContextMenuArea` in `app.slint`) goes, and with it the last control
drawn over the picture's top edge. Z and Space keep their meanings.
The Navigator already shows the view's rectangle, so the zoom's
controls sit beside what they change.

**The masks popover.** Choosing the Masks tab opens a popover in the
picture's top-right corner, as Lightroom does. It lists every mask
with its thumbnail and a ⋯ menu (rename, duplicate, invert, copy masks,
delete). Each mask's shapes are listed under it, each with its mode,
add, subtract or intersect. **＋ Create new mask** offers every shape
the window can make (Brush, Linear, Radial, Subject, Sky, Landscape,
People, Object, Luminance, Color). The selected mask's adjustments stay
in the right panel (`AdjustmentsSection`), which keeps the full panel's
width for its sliders. Only the list (`AdjustmentsList`) moves. The
popover can be dragged by its title and folded to its header, and
remembers both. Showing the shapes and their modes under each mask
answers the roadmap's "adding to and taking from an AI mask": the
tester who couldn't find how to cut a brush stroke from a Sky mask will
see the mask's shapes and the ＋/－ on each.

**Shapes are moved on the picture.** Much of this is already built. A
linear gradient has three handles: its centre moves it, and each end
pivots it about the centre. A radial has five: the centre moves it,
and each axis end sets that radius and turns the ellipse by its
direction (`Shape::dragged` in `greycard-edit/src/mask.rs`). A press on
either shape's body moves the whole. Shift holds the angle to steps and
Alt drags one end freely. Two things are missing, and both come with
the popover:

- **The feather.** The radial's feather ring is drawn
  (`mask-feather-scale`) but can't be held. It gets four handles of its
  own on the outer ring, and a drag there sets the feather. The linear
  gradient's band is its feather already.
- **Turning, shown.** A radial turns today only by dragging an axis
  end, which also changes its radius. Just outside each axis handle
  there's a rotate cursor, as in Lightroom: a drag there turns the
  shape and leaves its radii alone. A linear gradient turns from its
  ends as now.

The sliders stay in the panel and follow every drag, as the crop's do.
The handles show for the mask selected in the popover. Esc puts them
down (`handles-down`) as today. Retouch patches already move on the
picture (`patch-dragged`), and their size gets the same edge drag.

**The eye.** Every section header in the Develop tab, and every mask
and shape row in the popover, ends with an eye. It is the last thing on
the row, right-justified at one fixed column, so the eyes line up down
the panel and a hand finds them without reading. A section that
changes nothing keeps the column but draws no eye.

- **A click** switches the section off or on. It's an edit like any
  other: a history step ("Color off") and saved in the sidecar. Off,
  the title is greyed out and the sliders stay editable.
- **A press held** past about 250 ms is a peek. The section flips while
  held and flips back on release. It's only a view: no history step,
  nothing saved. A release before the threshold is a click.

The schema already has most of it: `enabled` is on Light, Noise,
Detail, Adjustment (a mask), color, curve, grading, mixer, bw, tint,
lens, vignette, grain, output sharpen and retouch. White balance has
none; its eye shows the frame at As Shot, and needs an `enabled` field
of its own and a migration. A peek is useful only if it's quick. The
roadmap's before-and-after item already wants the last render kept when
a section is switched, so the difference shows at once rather than
after the whole chain runs again. The peek needs the same thing and
should land with it or after it.

**Before/after goes on the picture; soft proof goes with the scopes.**
Before/after is a small chip in the picture's bottom-left corner,
facing the masks popover across the picture. Its ▾ picks side by side,
split or before only, and what "before" is: the original, a snapshot,
or a history step, which a row's context menu in Snapshots or History
can also set. `\` toggles it as now. The chip dims when the pointer is
elsewhere. Soft proof goes in the Scopes header: an on/off, the
profile's name and the gamut warning. When proofing, the scopes are
what you read, and the proofed histogram shows there. The profile and
intent defaults move to Settings › Display (§756). Both are in the View
menu too.

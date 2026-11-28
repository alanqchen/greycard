# §767. Alt shows what a slider moves (2026-11-28)

Lightroom Classic shows, while Option (Alt) is held through a slider's
drag, what the slider is moving: the clipping as Whites, Highlights,
Exposure or Dehaze go, the crushed shadows as Blacks or Shadows go,
the sharpening's mask as Masking goes. And an Option-click on a panel's
header turns its solo mode over. A hand from it reaches for both.

**From the overlays the window has.** greycard already paints each
side's clipping over the picture (the histogram's two squares, J) and
the sharpen's mask (Show mask in SHARPEN). An `EditSlider` takes
`alt-shows`, the overlay its drag asks for: Exposure and Dehaze
"both", Highlights and Whites "highlights", Shadows and Blacks
"shadows", the capture sharpen's Threshold (its masking) "sharpen-mask".
While the slider is pressed with Alt held it sets the global
`AltView.showing`; Alt or the button let go, it clears it, if it is
still its own. The frame's draw ORs it into the warnings and the
sharpen mask, so the switches the user set are untouched, and the
window draws again as it changes (`alt-view-changed`). Alt pressed or
let go mid-drag counts from the next pointer event, a move.

These are the overlays greycard has, coloured over the picture.
Lightroom's threshold view, black but for the clipped pixels, is a
mode the shader does not have yet; the overlay answers the same
question.

**Alt+click on a header** turns Settings' "one section open at a
time" (`Folds.one-open`, Lightroom's solo) over and opens the section,
and the window keeps it as the switch does (`Folds.solo-toggled`).

**Not done.** Lightroom's HSL sliders, Alt-dragged, show the range of
color they act on. greycard's mixer has no overlay of a band to borrow:
it needs the picture painted by how much each pixel falls in the band,
a new view in the shader. A later section.

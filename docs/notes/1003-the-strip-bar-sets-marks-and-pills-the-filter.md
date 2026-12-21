# §1003. The strip bar sets marks and pills the filter (2026-12-03)

The strip's bar (§765) carried the filter twice on a wide bar: a tray
of flags, stars and labels inline in the middle, and the filter button
at its right end opening the popover with the same controls and more.
The tray filtered. It took the middle of the bar, the place read at a
glance while working down the strip, for something set now and then,
and the selection's own marks could be seen only cell by cell.

**The middle shows and sets the selection's marks.** The flags (Pick,
Unflagged, Reject), the five stars and the five labels sit centred on
the bar's width and are the marks of the photos selected: what they
share is shown (one photo with three stars lights three; a flag or a
label they all carry is drawn chosen), and a mark the photos differ on
shows unset. A click sets it on every photo selected. It goes through
the path the keys and the frame menu take (`menu_change`,
`meta_on_selection`), so undo, the history and the sidecars' writes are
theirs, and the photos it reaches are `chosen_frames`, the one place
that says which photos a key acts on. A click on the rating the
photos have takes it off, as a cell's stars do; a label is a toggle
over the selection, as its key is (`Change::settled`). The values come
from the strip's rows, which the listing fills and every change of a
mark keeps, so a photo whose sidecar is not yet read counts too.
Ctrl+click exclusion and the counts are the filter's and are not here.

**It shows only while the pointer is over the filmstrip.** Hidden by
default, it fades in over 200 ms, on the glide the zoom and the masks'
pins fade by (`Motion.glide`), while the pointer is over the strip's
bar or its cells, and out when it leaves; a press begun on it holds it
up until the release. Hidden, it keeps its place, so nothing on the
bar moves, and takes no clicks; a screen reader, which has no pointer
to bring it in, still presses its controls. The pointer is read from the window's
own events, as the masks' pins are (`window_events`), since the bar
and the cells are laid out apart and no one element covers both. Its
buttons take no keyboard focus, as the bar's other buttons do not; the
keys already set the same marks.

**On a narrow bar, one button.** The group stands whole, or one marks
button takes its place; there is no step between. It stands whole
while the bar holds its preferred width and the left text's (the
source, the count and the file's name) on both sides, that width
capped at 360 px (`left-text-cap`): a long folder or file name moves
the point out until the cap, and past it the text is cut instead. Both
are preferred widths, so the point follows the language and the font.
The button shows what the selection shares in the group's colors (the
pick's or the reject's icon, a star and the rating, the label's
swatch), and what it does not share, or has unset, muted: an outline
flag, "–", an empty box. It fades with the group and stays up while
its popover is open. The popover, over the bar and centred on the
button, names the photo or how many are selected and has the Flag,
Rating and Label rows (No label first), the group's own parts, set by
the same path; it stays open so several marks go on in a row.

**The filter is one click further, and Clear is still one.** Off, the
right end is the filter button as it was. On, it becomes a pill: the
filter icon, then what the filter asks in icons (flag icons, a star
and N+ or N, the labels' swatches after an empty box for No label,
a search glass for text, a column for the metadata facets), a dot
between groups and an ellipsis past the third, then a × that clears
the whole filter. Everything in it is the accent's text color but the
swatches' own. The flags and labels shown are those a photo may have
and still show, so the rejects held out read as Pick and Unflagged,
what passes, and not as a phrase. Under 640 px of bar the icons give
way to how many groups the filter asks of; the × stays. The pill's
body opens the popover, unchanged, with its own Clear. A saved filter
in force exactly is named on the pill in place of its icons, as the
saved filters' dropdown names it. The summary is
built in Rust (`strip_bar::summary`) from the filter itself, so every
case is a unit test and not a layout read.

The filter's state and the Library's and Cull's filters are as they
were; only the strip bar's views of them changed.

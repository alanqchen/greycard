# §765. The Library filter in columns, and the strip's filter (2026-11-27)

§761 made the filter a row of chips, one a part in use, with **Add
filter** to add one and a popover for its choices. Used on a real
folder it hid what a filter is for. A count showed only once a kind
had been opened, so nothing said how many of the folder were by each
camera, or on each day, until it had been asked. And every look at one
facet was the same three presses: Add filter, the kind, the value.
Lightroom Classic's Library Filter shows those counts in columns that
stay open, and the columns can be chosen. People who come from it look
for that, and it is the better design here too. This section replaces
§761's chips and keeps everything under them.

**Library's bar: Text | Attribute | Metadata | None.** Over the grid
the bar is a row of four tabs, then the count, Presets, Clear and the
Sort button. A tab opens its section under the row. A click opens that
one alone; Shift+click opens it beside those already open, as
Lightroom's does. A closed section's criteria stay in force, and its
tab shows a dot while they do, so a filter never hides behind a closed
tab. **None** closes every section and clears the whole filter:
Lightroom's None turns its filters off.

- **Text**: the search field, with §160's terms as they were.
- **Attribute**: one row with the flags (Pick, Unflagged, Reject), the
  rating (a star chip a level, then "or more" or "exactly"), the color
  labels, and the kind where the folder has more than one. Each chip
  has its count. Ctrl+click (Cmd on a Mac) still holds a chip out,
  drawn red.
- **Metadata**: columns, four at first: Date, Camera, Lens, Keyword.
  A column's header is a menu of every facet (Camera, Lens, Kind,
  Style, ISO, Focal length, Date, Keyword), plus Remove column. A **+**
  after the last column adds one, up to six. A column lists **All**
  with the folder's count, then each value with its count. A click
  ticks or unticks a value, as a chip did, and All unticks them all.
  ISO and Focal length list their values the same way, and a click
  picks a range: the value alone, or with Shift from the range's
  other end to it. The columns chosen are kept in the settings, by
  facet field, so a new facet never shifts a saved choice.

**The counts are the chips' counts.** Each column counts the folder as
the rest of the filter leaves it, its own facet aside. That is
§761's `facet_rows`, unchanged. Lightroom's columns narrow from left
to right instead, each by the ones before it. Ours narrow by all the
others, so a column's counts do not depend on where the column sits.

**The strip's bar: a filter type, then that filter.** The strip under
the loupe and under Develop has a bar of its own (§756). After the
count it gets **Filter:**, a menu of types: Off, Flag, Rating, Label,
then each facet. Once a type is chosen, its controls sit on the bar:
the three flag chips, the stars with "or more", the label dots, or a
facet's values as a menu of checkable rows with their counts. It is
the same filter as Library's, not a second one. What the strip sets
shows in Library's bar, and the other way round. The type is kept in
the settings. Changing the type does not clear what the previous type
set; the count says a filter is on, and Clear sits beside the type.

**Cull's FILTER pane stacks the same parts.** Its pane is too narrow
for columns side by side (§756). It shows the same tabs, with the
count and buttons on a row of their own, the Attribute groups a line
each, and the Metadata columns one under another, each held to four
rows and scrolling past that. Its sections open and shut on their own,
apart from Library's, and start shut. Open, they made the pane tall
enough to push the sections below it out of view, and a shut tab's
dot already says what is in force.

**The header's height is spelled out.** The grid sizes its header
before the bar is laid out, so the sheet under it flows once (§761's
reason). `FilterRoom.sections` adds each open section's fixed height
to the two rows: the field's, the Attribute row's, and a column's at
six rows.

**What goes.** The part chips, Add filter, the popover and the range
sliders go, and so do `filter-parts`, `filter-part-cleared`,
`filter-open-ask` with its kind and code, the facet rows split for the
header, and `range_of`/`facet_ranges`. ISO and the focal length are
columns now (`filter::with_span` writes a picked range).
`filter::parts` and `clear_part` stay: All in a column clears its
facet through `clear_part`. Every other choice keeps the callback it
already had, so `filter::Filter` and its text are untouched.

**Not done.** Lightroom's Date column is a tree of year, month and
day. Ours lists the days flat, as the Day chips did.

**Toggles, not tabs, and no None (later the same day).** Used, the tabs
read as one section at a time, and Shift to open more was a key to
learn. The bar is now **Filters**, then Text, Attribute and Metadata,
each turned on and off by a click of its own, the others as they were;
on together, they lie top to bottom in that order. None is gone: a
section turned off keeps its criteria, its dot says so, and Clear is
what takes a filter off.

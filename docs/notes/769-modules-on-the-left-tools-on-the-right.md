# §769. Modules on the left, a module's tools on the right (2026-11-28)

The window grew its places one at a time: Library | Develop as words in
the title row, Develop's Develop | Crop | Masks | Retouch as tabs over
the right panel, Library's INFO and METADATA as sections in its right
sidebar, and an edge strip on three sides to put each pane away
(§756). A user set it beside Lightroom (the cloud app, not Classic)
and asked for its arrangement, which mockups then settled
(the round-4 canvas): a narrow strip of modules down the left edge, a
narrow strip of the current module's tools down the right, and the
title row all but empty.

**The module strip.** Down the window's left edge, under the title row,
an icon per module: Library, Develop, and Map once it is built (§759);
Settings at its foot. The lit one is the module on show. Its keys are
the workspaces' (G, D; Ctrl+1, Ctrl+2), Map's Ctrl+3. The title row
loses the Library | Develop words and keeps greycard's name and, at its
right, a help icon that opens the user guide.

**The tool strip.** Down the right edge, the module's tools, each an
icon that opens its panel in the right sidebar; the lit one is the
panel on show. Develop's are Edit, Crop, Masks and Remove, the tabs as
they were (Retouch is Lightroom's Remove); Library's Info and
Metadata. A tool's key opens it (Crop R, Masks M, Remove Q, new, as
Lightroom's), and the same key, or a click on the lit icon, shuts the
right sidebar: there is no handle for it. The left panel's lists
(Library's roots, folders and collections; Develop's navigator,
presets, snapshots and history) stay the left panel's, as the user
asked, and it is the same shape in every module.

**Hover cards.** A rest on a strip icon slides a card out beside it with
the tool's name and its key, as Lightroom's do; the icons carry no
words of their own.

**Collapse.** The right sidebar shuts from its lit icon. The left panel
and the filmstrip shut from a button that is the rightmost icon of
their own headers (the panel's title row, the strip's bar). Shut, each
leaves a thin handle: the left one just right of the module strip, the
filmstrip's along the window's foot. Open, there is no handle; the edge
strips of §756 go.

**A registry of modules and tools.** A module is an entry (id, icon,
name, key, its left panel, its tools); a tool too (id, icon, name, key,
its panel). The strips are drawn from the registry's models, so a later
module or tool is an entry added, not a tab hand-written into
`app.slint`. Slint cannot load components at run time, so a plugin is a
crate compiled in that registers its entries; its panel is a Slint
component that crate brings. The icons travel with the entries as SVG
data (`slint::Image::load_from_svg_data`), not as `@image-url`s fixed in
the window.

**What stays.** The lightbox (L, §307) stays a view of Library's, not a
module. The panels' contents do not change here, only where they open
from. The look is the themes' as they are, Charcoal first, which the
mockups were drawn to.

**Order of work.** The registry and the two strips first, the tool strip
driving the panel tabs that exist; the hover cards; the collapse and its
handles; then the title row's help icon. Each its own commit.

**Built, with two more from the same round.** The edges the strips
take are the window's left and right edges (`edge-l`, `edge-r`), the
foot its own (`edge-b`, nothing while the filmstrip shows, its handle
while it is shut); the tests' window keeps the strips off, as it keeps
§756's edge strips off, so every layout measured before is as it was.
The histogram is drawn as Resolve and Lightroom draw theirs, each
channel a line over a see-through fill of its color, the fills adding
toward grey where they overlap. And the words over the picture's foot
go: the Before/After chip (\ is the way to it) and the status line's
plate, which keeps only a develop's bar and a sync's note to click.

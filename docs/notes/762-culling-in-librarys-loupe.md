# §762. Culling in Library's loupe (2026-11-27)

§756 made Cull a workspace of its own, a tab between Library and
Develop. A tester who comes from Lightroom Classic looks for culling in
Library instead: there it is the Loupe view (E) beside the Grid (G),
with the flag keys and, since Assisted Culling, the culling panels on
Library's own right side. Looked at closely, greycard's Cull already
is that loupe: the camera's JPEG, the flag keys with Move on, 1:1 at
the focus point, compare, and the Picture switch for the developed
frame. What the tab added was a second set of sidebars and a second
place to look for the same frames.

**Library has two views, Grid and Loupe.** The tabs are Library and
Develop (Map joins them, §759), and `Ctrl+1`, `Ctrl+2` follow them.
Library's loupe is what Cull was, with no mode to turn on: the keys
that differ while culling are Move on's, and Move on is already its
own switch. `workspace` is "library" over the grid and over the loupe
in culling (`cull-mode`, which keeps its name under the hood), and
"develop" otherwise; the sidebars kept for "cull" are let go, and
Library's are the loupe's too.

**The sidebars.** Library's left pane is one list for both views:
roots, folders, collections and the queue, then FILTER and REJECTS,
which only the loupe shows, the grid having the filter in its header.
The loupe's pane is at least 334 px wide, for FILTER's rows (§761).
Library's right sidebar is INFO and METADATA over the grid, and INFO,
VIEW and METADATA over the loupe. Develop's left pane keeps the
Navigator, the presets, the snapshots and the history. The left pane's
two orders no longer share FOLDERS: Library's holds every section the
library has, Develop's its own.

**The keys.** Checked against the jobs a culling pass is made of:

| Job | Keys |
|---|---|
| A first pass over a card | Import, E, P and X with Move on, G, the filter on Pick, D |
| Between near-duplicates | Select two to four in the grid, E, V to cycle |
| Focus | Space for 1:1 where the camera focused, Shift+J for peaking |
| The edits at full size | Library's loupe, Picture on Developed |

- **E**, a double-click on a cell, and Return in the grid open
  Library's loupe on the frame, from anywhere; so does **C**, which
  meant Cull and now means the same, so a hand that learned it keeps
  it. G and E keep their Lightroom meanings.
- **Esc** in the loupe goes back to the grid, as Lightroom's does.
  In the grid it is no longer a way into the loupe, or the two would
  pass a frame back and forth on one key. **Return** and **D** go to
  Develop on the frame, Return as Cull's did, so the old way out
  still works. The Library tab over the loupe is the grid, as G.
- With no frame open there is nothing to cull: C says so, and E, G
  and Return in the grid show the empty loupe as they did.
- A double-click used to open the frame to edit; it now costs D to get
  there, as in Lightroom. It is the one step the change adds.

**Not copied: Assisted Culling's staged flags.** Lightroom's assisted
pass marks frames Selects and Rejects of its own, which become flags
only on Apply Batch Actions, and P and U mean something else until
then. greycard writes a flag when its key is pressed, and a key means
one thing. A staged pass earns its keep only with a machine's scores
to review, which greycard does not have.

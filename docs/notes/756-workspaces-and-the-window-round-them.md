# §756. Workspaces, and the window round them (2026-11-26)

The window has grown one tool at a time into two side panels and three
overlays. The left pane holds the sources (roots, folders, collections)
and the develop history (presets, snapshots, history) at once. The
right panel holds Develop, Crop, Masks, Retouch and Cull's section. The
grid, the lightbox and cull mode are drawn over the same picture. A
tester can't tell from the window which job they're in, and every new
tool has had to find room in a panel built for another. This section
plans the rework; §757 covers the develop surface, §758 metadata
presets, and §759 the map. The mockups behind it were made and judged
in the 2026-11-26 design session; none of this is built yet.

**Four workspaces, as tabs.** Library, Cull, Develop and Map, as
Lightroom's module picker has them: words, not icons, so a new user
reads them and a translation fits. They sit at the right of the title
row. `⌘1`–`⌘4` (`Ctrl` elsewhere) switch them, and G, E and D keep
their Lightroom meanings: G for Library's grid, E for Cull's loupe, and
D for Develop. A workspace replaces an overlay: Library is the grid,
Cull is cull mode with the lightbox's compare folded in, and Develop is
the picture with its tools. Merge and Export stay sheets, started from
the frame menu as they are today, since neither is done often enough
to earn a page.

**One frame round every workspace.** Each workspace has a left sidebar,
the picture or the grid in the middle, a right sidebar, and the strip
underneath. Both sidebars are always there, so the window has one
shape and a hand learns where things are. Each one folds away. F7, F8
and F6 work as in §178. The edge arrows become a handle on each
sidebar's inner border and on the strip's top border: a click folds or
unfolds, and a drag resizes, which is the `left-w`, `right-w` and
`strip-h` drag that §178 left for later. The sidebars are folded per
workspace (Cull wants both away; Develop wants both out). The strip is
one setting for every workspace, `hide_strip` as now, since it holds
the same frames everywhere.

| Workspace | Left | Middle | Right |
|---|---|---|---|
| Library | Roots, Folders, Collections, Recent | Filter bar (§655) over the grid | Navigator, Metadata with presets (§758), Info |
| Cull | Source picker, the cull filters, Show (camera JPEG or developed, rejects) | Loupe; compare when 2–4 frames are selected | Histogram, Info with the focus point, the frame's flags |
| Develop | Navigator with the zoom (§757), Presets, Snapshots, History | Picture, with the masks popover and before/after (§757) | Scopes with soft proof, then Develop · Crop · Masks · Retouch |
| Map | Source picker, frames without a position | Map (§759) | Location, Selection, the metadata's location fields |

Selecting more than one frame in Cull turns compare on, and selecting
one turns it off. V still toggles it. The keys act on the active tile,
Tab moves between tiles, and a reject drops that tile from the compare.
Two frames are shown side by side, three or four in a two-by-two grid,
and more in a survey grid, all with linked zoom.

**The title row and the menu bar are separate rows.** The title row
holds the greycard name, then the jobs button, then empty space and
the tabs. The menu bar goes through Slint's `MenuBar`, which the winit
backend hands to muda for the native bar on macOS and Windows, and
draws in the window on Linux. On macOS it's the system bar and the
title row is a unified title bar beside the traffic lights. On Windows
the native menu sits in the window's frame above the title row. On
Linux the drawn menu takes a row of its own above it. The menu and the
tabs never share a row. Squeezing both into one row would make the
tabs move whenever a translation lengthens a menu title, and Linux
would then differ in kind from the others.

The menus are File, Edit, Photo, Metadata, View, Window and Help. Each
entry calls a callback the window already has, and shows its chord
from the keys table, so the menus and the keys sheet can't drift
apart. This is the menu bar the roadmap already carried (a
contributor's offer, discussion 89), with a Metadata menu for §758 and
View entries for the workspaces.

**Jobs, in one place.** Long work reports today wherever it was started.
The import line sits under the left pane, the catalog imports have
`lr-busy-text` and `rt-busy-text`, the camera match has
`match-progress`, and the export queue (§213) has its own sheet. These
become jobs. A job has a name, a progress figure or a phase, a cancel,
and a result action (Reveal, Retry). One list in `greycard-ui` holds
them all: exports, merges, imports, catalog imports, the camera match,
back up and archive, model downloads, and preview rebuilds. The jobs
button beside the name shows how many are running and a ring of their
overall progress, and turns red when a job fails. A click opens the
list under it, as does Window › Jobs. Finished jobs stay until cleared,
so a failed export can be retried from where it's reported. The list
belongs to the UI, not to `greycard-core`, since a job is a thing the
window shows.

**What leaves the panels.** A row moves when it's about the screen,
about the app, or set once:

| Today | Goes to |
|---|---|
| MONITOR section | Settings, which already has Monitor and Canvas rows; the section is a duplicate |
| SOFT PROOF section | The profile and the intent go to Settings › Display; the on/off and the gamut warning go to the Scopes header (§757) |
| Zoom menu over the picture | The Navigator's header (§757) |
| Masks list in the right panel | The masks popover over the picture (§757) |
| Cull: Move on after a rating | Settings › Culling |
| Cull: Show, Delete rejects | The Cull sidebar; Photo › Delete rejects |
| Import buttons, Lightroom and RawTherapee catalogs | File menu, and Library's Import… |
| Keys, User guide, Report a problem | Help menu |
| METADATA, Roots, Folders and Collections in Develop | Library only; Develop's strip gets a source picker |

**Advanced options go to Settings.** Some choices belong to a camera
or to a taste, not to a frame: a user sets them once and rarely
changes one for a single picture. Demosaic is the clear case. Such a
choice moves to Settings as the default for new edits, and its section
leaves the panel. The edit keeps its field, so a sidecar reads exactly
as before, a frame that was given another value keeps it, and the
render is unchanged. The rare per-frame override is under Photo ›
Advanced and the frame menu, which say the frame's current value. The
first to move:

- Demosaic: Settings › Raw, one default for Bayer sensors and one for
  X-Trans, since they offer different methods.
- Show all cameras, in the camera profile list: Settings › Develop.
- Get lens profiles, and where they're kept: Settings › Develop, beside
  the existing "Lens corrections on new edits".
- Enlarged wheel (grading): a view preference, Settings › Interface.

The rest of the panel gets the same question section by section,
before the move. The test is whether a user would expect two frames
from one shoot to differ in the row. Where the answer is yes, the row
stays in the panel.

**What this costs.** The overlays' guards (`grid-open`, `cull-mode`,
`lightbox` across the key handling in `app.slint`) become one
`workspace` value, which removes more than it adds. The left pane's
sections are split between Library and Develop. The tests that measure
the panels (§670's fold heights, the Navigator's) move with them.
Screenshots (`--snapshot`, `--hide-panels`) take a workspace argument.

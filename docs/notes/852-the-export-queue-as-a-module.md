# §852. The export queue as a module (2026-12-08)

§843 gave the queue's view a bar of its own, but it was still a list
inside Library: Library stayed lit on the strip, the way in was the
strip foot's popover and its Open queue button, and the way out was a
Back button named for where it went. Testers asked for the queue to
be a module of its own, since exporting is the last step whatever
came before it.

**A workspace of its own.** `App.workspace` reads "export" whenever
the export queue's frames are listed (`queue-view-on`), in the grid
or the Loupe, ahead of Library, Cull and Develop; only the Map, drawn
over the grid, comes before it. The module keeps its own left and
right panels, as each module does (§756), saved under "export" in
the settings' `sidebars`. Its left panel starts away: Library's pane
of roots and collections is no way into the queue's sets.

**Its icon stays at the strip's foot.** The module is entered from
the export queue's icon over Help and Settings, not from the modules
at the strip's top: it is the step every workflow ends with, and the
top stays short. The icon is lit while the module is on screen, and
its badge still counts the sets. The popover that listed the sets is
gone: the module's bar runs, stops and clears the queue, and the
jobs list stops and removes a set while it runs.

**Ctrl+Shift+X.** The number keys stay for modules on the strip's top
(Ctrl+1–4, and those to come). Ctrl+Shift+X is free, sits by
Ctrl+Shift+E (Export...), and needs no AltGr, which Ctrl+Alt+E would
on keyboards where AltGr+E types €. Pressed in the module, it does
nothing. The View menu has the module under Develop.

**No way back.** The bar's Back button and Escape out of the grid are
gone: the module is left by the strip, as any module is. Another
module asked for leaves it for the view and the frame open before it
was entered (`queue_view::leave`), then goes on to the module asked.
Cull waits for that list to land and culls the frame it lands on.

**A section for each set.** The grid's headings were by destination,
and sets whose sheet and folder read the same shared one. In a module
whose sets are run, removed and soon reordered one by one, a set
hidden in another's section cannot be found, so each set is its own
section, in run order. Its heading is short, centered on a hairline
between the sets: the set's name, the last folder it goes to after a
folder's icon, and its count, "Web 2048 · web · 10 photos". The full
settings and path no longer fit there once a path is long, and are
the left and right panels' to say. A set with no preset is named
after its format, and its quality when the format has one, "JPEG
quality 92"; one exported next to each original says so in place of a
folder.

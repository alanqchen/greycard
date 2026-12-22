# §1029. The export queue as a module (2026-12-08)

§1020 gave the queue's view a bar of its own, but it was still a list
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
the settings' `sidebars`.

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

**The sets on the left.** The module's left panel, EXPORT QUEUE,
lists the sets in run order: a set's name and count, and where it
goes under them. Its × takes it off at once, as the popover's did. While
the queue runs, each set from the running one on carries its place in
the run ("Queue 2/3"), and its line says it is running or pending; the
running set has a bar and, in place of its ×, a square that stops it
alone, as its job's row does, the run going on to the next. The set
the photo on screen is in is lit, and a click on a set picks its first
photo, which brings its section into sight. With nothing queued the
panel has nothing to list, and is not drawn.

**PHOTO and SET on the right.** Library's INFO and METADATA say
nothing of what a queued photo will become, so the module's right
panel has two sections of its own. PHOTO is the photo on screen: its
name, the Edited since queued tag, the size its file will be
(`export::file_size`: the queued edit's picture fitted to the long
edge, never enlarged, the border added round it), and Open in Develop
and Use current edit, which were a line over the frozen Develop panel.
SET is its set's settings under the Export dialog's own labels and
words, so the two read alike; a set queued with no preset says None,
as the dialog's picker does. The right tool strip's one tool, Set
details, shows and hides the panel; its icon is a panel, not Info's,
so it is not taken for Library's metadata. The panel has no head of
its own, as the app's right panels have none.

**Dragged into order.** The list's order is the run's, so a set is
moved by dragging it there (`export_queue::reorder`), written to the
queue's file at once; "Drag sets to reorder." says so under the list
while there are two sets that can move. While the queue runs, the
running set and anything before it stay put: the run reaches its next
set by place, and the sets done or kept behind it are not to come
again in this run. The sets waiting move among themselves, so the run
goes on in the order the list shows.

**Edit queued set.** A set's settings are changed where they were
chosen, in the Export dialog, rather than in a second form of the
same controls in the panel. Edit... opens the dialog on the set's own
sheet, preset and folder, titled Edit queued set with the set's name
under it, and its one way forward is Update set (Enter): a plain Save
would read as saving a preset, beside Save as.... The dialog's own
choices are put back whenever it closes (`export_queue::edit_ended`),
and anything that would write them to the settings file meanwhile (a
preset saved, a folder chosen, the window closing) writes the ones it
held before instead, so Ctrl+E, which exports again as the dialog
stands, is never changed by editing a set. A set is found again at
Update set by one of its frames' ids, not its place, since a run can
end a set ahead of it meanwhile; the set being written is refused, as
its frames are the worker's already.

**The queue owns its failures.** A queued photo that fails, whatever
the reason (its file not there is one), stays in its set, in place, and
the next Export now is its retry. Until now a failure left the queue
and its job offered Retry: two owners of one photo, and a Retry that
would send again what the queue might send once more. Now a queue
set's job has no Retry; its row says how many failed and offers View
in export queue. Why each failed is kept in memory only
(`Work::queue_failures`, by the queued frame's id): the tile's mark
(Not found, Failed), PHOTO's reason, and the set's red "1 photo ·
1 failed" in the left panel. Nothing new goes into the queue's file,
so a file from before reads as it did; after a restart the photo is
still queued, unmarked, and marked again if it fails again. A set
kept for its failures has no place in the run that goes on, so no
tag, and stays put while it runs; the run goes on to the sets after
it. A frame stopped before it was written is not a failure, and
stays unmarked.

**A direct export's failures, in a dialog.** An export from the dialog
or Ctrl+E bypasses the queue and keeps no state, so it has no Retry
either: the jobs list's Retry held a failed export's frames to send
them again, a second owner of what the queue now owns. When such an
export ends with photos that did not go out, a dialog lists each with
why (`deliver::failure_said` turns a missing file and a full disk into
plain words, and leaves any other reason as the export gave it), under
"3 of 12 photos not exported", or "Photo not exported", "12 photos not
exported" when none went. It gives no advice it cannot back: the
reason on each line is what there is to say. It shows eight rows (264
px) and scrolls past that, a fade at its foot while there is more, so
it never grows past about 420 px. It only reports: OK closes it, and
the failed job stays on the jobs list until it is dismissed there, as
any failed job does; the jobs list keeps one owner, `Jobs`.

**As exported, in the lightbox.** The lightbox is where a set is
looked over before it goes, so in the module its bar names the set of
the photo on screen ("Web 2048 · 5 photos"), a menu of the sets under
it, a pick going to the set's first photo as the left panel's click
does. As exported, a switch on the bar, draws each tile with its set's
border and watermark (`queue_view::show_looks`): the picture and its
band fitted to the tile as the file's shape, the band its share of the
picture's long edge, and the mark at its corner, margin, width and
opacity as shares of the file's long edge, as `export::file_size` and
the watermark count them. It is drawn over the tile, not rendered: a
text mark is set in the app's font rather than the export's, and a
Match border takes the tile's mean. That is enough to see a border too
heavy or a mark in the way, which is what the view is for; the file is
still the one to judge exactly. The tiles stay the frames' edits now,
as the lightbox's are everywhere; the queued edit is the Loupe's. The
sets run on in one sheet rather than one at a time, so a pick from the
menu is a move, not a filter: a filter would hide frames the grid's
selection and keys still reach.

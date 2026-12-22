# §1020. The export queue as a place of its own (2026-12-06)

Testers found the queue's view hard to read as anything but Library
filtered: it opened under Library's filter bar, with the filter's
tabs, sort, saved filters and the rejects menu, and its only marker
was an "Export queue" pill among them, lit like a filter. Library
stayed lit in the module rail, and the way back was the pill's ×.
One tester asked for the queue to be more distinct, with export's
controls where the filter's are: by the time a set is queued, its
filtering is done.

**The queue's view has its own bar.** In the queue's view the grid's
header is the queue's: the way out, named for where it goes (Library
or Develop), "Export queue" and its count line (or,
while it runs, how far the run has got), then Clear and Export now.
The filter's tabs and their drawers, the saved filters, Clear the
filter, sort, the archive button and the rejects menu are not there.
The pill is gone: the way in is the title row's queue button, and its
list's button into the view. While a run is going, a 2 px line along
the bar's foot is its share done across its sets, as the list's bar
is.

**No Library filter over the queue.** The view lists what will export,
so a filter left on in Library no longer hides queued frames in it.
The filter is kept, and is in force again on the way out.

**Stop ends the whole run.** Export now becomes Stop while a run is
going, in the bar and in the title row's list. It stops the set being
written after the frame in hand, and no entry after it begins; a run
still looking for an entry's files lets the look go. Nothing is taken
out of the queue: the frames not written stay queued, in their
entries. A set's own Stop in the jobs list still ends that set alone
and lets the run go on to the next entry; the queue's Stop pressed
after it ends the run there. Clear is off while a run is going, and
is asked in the bar itself rather than in a sheet.

**The queue's button is lit, and Library with it.** The queue's view
is Library's, under its pane, so Library stays lit in the rail; the
title row's queue button is lit too, as the place within it. Its
list's button into the view reads Open queue, and is not there while
the view is open.

**The way out goes back to where the queue was opened, and says
where.** Opened from the grid, it reads Library and returns to the
grid; opened from Develop, it reads Develop and returns there, on the
frame open before. Escape over the queue's grid does the same. In the loupe of a queued frame, Escape returns
to the queue's grid, as it does in any loupe.

**A queued frame is opened where it can be changed.** A queued frame
keeps the edit it was queued with: the queue's view shows each one as
it will export, and its loupe edits nothing. The note there used to
send the user to the frame's folder to edit it, with no way there.
Now it says what the edit is ("This is the edit as it was queued. To
change it, edit the photo, then choose Use current edit."), with two
buttons under it, which the frame menu in the view carries too:

- **Open in Develop** leaves the queue's view for the frame's folder,
  the frame open in Develop under its own edit, not the queued one.
- **Use current edit** gives the chosen queued frames the edits on
  their files now, with their turns and seeds, and keeps the queue's
  file. A frame of the set being written is left as queued, since the
  worker has its edit already, and the status line says how many were
  left. In the note it is on only when the frame's file was edited
  since it was queued.

**Edited since queued.** A tile whose file's edit makes another
picture than the queued one, or whose turn is no longer the queued
one, carries an "Edited since queued" tag at its
picture's foot, so a queue left for a while tells which exports would
differ from what the files show. The edits are compared as the develop
key compares them, less what reaches no pixel: a file read again can
carry another schema version or process than the edit queued from it,
and that is no edit. The tag's words, as a version's name on a tile,
grow with the cell by a smaller step than the marks, near the file
kind's size. A library's rows stand in for
sidecars they hold no edit for, so the view reads the queued files'
sidecars on the pool once, each file asked once (one under an
offline root is not read); a tile is marked once its file is read.

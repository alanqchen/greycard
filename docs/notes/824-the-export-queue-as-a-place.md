# §824. The export queue as a place of its own (2026-12-06)

Testers found the queue's view hard to read as anything but Library
filtered: it opened under Library's filter bar, with the filter's
tabs, sort, saved filters and the rejects menu, and its only marker
was an "Export queue" pill among them, lit like a filter. Library
stayed lit in the module rail, and the way back was the pill's ×.
One tester asked for the queue to be more distinct, with export's
controls where the filter's are: by the time a set is queued, its
filtering is done.

**The queue's view has its own bar.** In the queue's view the grid's
header is the queue's: Back, "Export queue" and its count line (or,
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

**The queue's button is lit, not Library.** While the queue's view is
open, no module in the rail is lit; the title row's queue button is,
as a module is. Its list's button into the view reads Open queue, and
is not there while the view is open.

**Back goes back to where the queue was opened.** Opened from the
grid, Back returns to the grid; opened from a loupe (Develop's, or
Library's), to that loupe, on the frame open before. Escape over the
queue's grid is Back. In the loupe of a queued frame, Escape returns
to the queue's grid, as it does in any loupe.

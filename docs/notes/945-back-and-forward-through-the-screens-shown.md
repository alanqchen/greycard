# §945. Back and forward through the screens shown (2026-12-14)

Back and forward were the folders visited (§594, §620), reached by
Alt+arrows in the grid alone (§624) and by a mouse's side buttons,
which stepped photos in the Loupe instead (§685). §936 left the top
bar's left end clear for a way back through everything shown. This
section builds it on the same stacks.

**What a stop is.** A stop is a screen: a place (§594), a module, and
the module's view. Library has four views, the grid, the Loupe,
Compare and the lightbox. The Export module has the grid, the Loupe
and the lightbox. Develop and Map have none. A new stop is made when
any of the three changes. Nothing else makes one: a tool, a panel
tab, another photo, the selection, a filter, the sort, a sheet, a
menu, the map's position, or an edit.

The lightbox is a view because Library's view switch offers it with
the other three. Its own loupe is part of it and makes no stop.

**A literal history.** The stops are kept in the order shown, and a
screen gone back to by hand is kept again, as a browser keeps a page
visited twice. We looked at three rules that keep less: treating a
return to the screen behind as a step back, keeping each screen once,
and dropping a sequence that repeats the one before it. Each makes
the loop between the grid and Develop cost fewer presses. Each also
makes back differ from a browser's in some case, and the first fails
the plainest one: back after returning from Develop to the grid did
not go to Develop. We start with the literal history and no rule
over it. The cost is known: a loop of twenty photos between the grid
and Develop is forty stops, and the stacks hold a hundred (`KEPT`).

**The window says the screen.** `screen` in `app.slint` is read from
the flags that already decide the module and the view (`workspace`,
`library-view`, `lightbox`). Nothing that opens a screen tells the
history, so a way to a screen added later is recorded without being
told, as §594 has it for places. Not every way to a module goes
through `workspace-asked` (D sets the flags itself), which is why
the history reads the result and not the call.

**Read with the next event.** One action can change several flags,
and a folder opened from the Loupe changes the place as well. Slint
runs a `changed` handler with the next event and once for the turn,
so `changed screen` calls `screen-changed` when every flag is in. A
list that lands bumps `screen-tick` (`visited::heard`), which calls
the same. `Visited::landed` still makes the stop for a place left as
the place lands, since the photo it was left on is known only then.
It marks the screen unread, and the next read takes the screen as it
is and makes no second stop.

**Not read while a list is on its way.** Into the Export module from
Develop, the window shows Library's grid until the queue's photos
are in. That grid was never gone to. `roots::open_listing` and
`send_view` tell the history a read was sent (`Visited::reading`),
and the screen is not read until a list lands. A read that never
lands would hold the history for good, so the hold lets go after 20
seconds (`HELD`).

**A step in the place open.** When the nearest stop is in the place
open, no list changes. `step` moves the stacks at once and asks for
the screen by name through `show-screen`. That function goes to the
module by `workspace-asked` and to the view by `library-view-to`,
`lightbox-enter`, or the grid and the Loupe of the Export module. It
names the view because `workspace-asked("library")` alone follows
the Library setting for which view to come back to. §594 dropped a
stop whose place was the one open (`check` said it was gone). It is
now a stop to go to.

**A step to another place.** The place is opened first by §594's
path, with its look at the disk and its handling of a folder gone or
not answering. The stop's screen is kept (`then`) and asked for when
the list lands. A step in or out of the Export module reads a list
too and uses the same.

**The photo.** A stop keeps the photo it was left on (§620). It is
gone to only when the step changes the list. A step that changes no
list leaves the photo on screen where it is, as the module strip
does: back from Develop to the grid lands on the photo that was open
in Develop. The Export module already keeps the photo open before it
(`before_queue`) and that is unchanged.

**What Compare was showing.** A stop in Compare keeps what it was
comparing (`Compared`): the photos chosen, a file's versions, or a
stack. Back to Compare versions selects the file and calls
`versions::compare`, the photo menu's own function, and a stack's
calls `stacks::compare`. Compare of the photos chosen is rebuilt from
the selection as it is now. Both compare functions call `heard`, so
a set taken while already in Compare is read.

**A stop keeps what its own way can show again.** Anything a stop
keeps is put back by the function a hand would use, and that function
decides what happens when the thing is gone: a photo no longer in the
list falls back as §620 has it, and a file with no versions left says
so and compares nothing. The history has no checks of its own. A stop
holds a path or an id, never a row. After a step the history reads
the screen and takes whatever is shown. If the step showed the screen
it was taken from (the Loupe of a folder since emptied shows the
grid), the stop pushed for the screen left is taken back, so a screen
is not ahead of itself.

**One look for a place's stops.** A press looks at up to sixteen
folders (§594). With many stops in one folder the stops of a gone
folder would use them all. A stop in the place of a nearer candidate
shares that candidate's look (`Check::As`).

**Keys, menu and buttons.** Alt+Left and Alt+Right moved from the
grid's keys to the head of `on-chord`: every module, not under a
sheet, not while a menu is up, once for a held key. The key ids are
still `visit-back` and `visit-forward`, so a key moved in Settings
stays moved. The View menu has Back and Forward. The top bar has two
`StripIcon`s at its left, the first over the module strip's column.
`StripIcon` gains `enabled`, and `StripCard` gains `start`, which
opens the card from the icon's left edge so it stays in the window.
A button is dimmed with nothing its way (`visit-back-on`,
`visit-forward-on`). A press that finds every place gone or not
answering says so in the status line, since the button was lit.

**The side buttons are Settings' to say.** §685 gave them the photo
step in the Loupe and §594 the folders in the grid. One button doing
two things by view was the objection, and a mouse's back button
going back everywhere is what a browser and a file manager do. But
§685's step is what the buttons do today, and someone culling with a
thumb on them would lose it. So the Keys page of Settings has a
row under Navigation, below the keys for back and forward: Mouse
side buttons (`side_buttons` in settings.json, beside `keys` and not
in it, since it is no chord). Reset to defaults puts it back with
the bindings. "Previous or next
photo" is the default and is §685 unchanged: the step in the Loupe,
Shift adding, and nothing taken elsewhere, so the grid's own
`side-press` has the press and goes back or forward through the
screens, where it went through the folders. "Go back or forward"
asks for back or forward in every module and view. Both keep the
guards: not under a sheet, a menu, a text field, or a slider holding
the keys.

A row of its own and not a chord to bind (§390): the page's chips
name key chords and listen for a key, the photo step is a fixed line of
the table with no action to bind, and the default is two things by
view, which one binding cannot say.

**Left out.**
- The map's position is not kept with a Map stop. The map keeps it
  for the session already.
- A stop keeps a photo as a file, so a step to another folder lands
  on the file, not on the version of it that was open.
- A window with no place open (files from several folders handed
  over by the desktop) makes no stops until a folder or a collection
  is opened.
- A list of the stops behind, from a right-click on the back button.
- Any rule that shortens a loop. If the literal history proves
  tiresome in the loop between the grid and Develop, the three rules
  above are the candidates.

**Not proven.** No real mouse was pressed and no window was driven by
hand: the tests feed events to the testing backend. The 20-second
hold has no test of its own.

Tests: a module and a view are each a stop, and a photo is none; a
step in the place open reads no list and keeps the photo; a step to
another place shows its screen when the list lands, on the photo
left; a screen shown on the way to a list is no stop; into the
Export module from Develop is one stop, and back and forward go
through it; the lightbox is a view; a step that shows nothing new is
taken back; the stops of a place share one look; back to Compare
versions compares them again; the top bar's buttons dim and go; the
side buttons, set to, ask in every view and step no photo, and as
the window starts step the photo in the Loupe alone; Alt+arrows ask in
Develop, the grid and the lightbox, once for a held key, and not
under a sheet or in a field.

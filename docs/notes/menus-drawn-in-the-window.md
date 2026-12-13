# Menus drawn in the window

Every dropdown and right-click menu is drawn by greycard in its own
window, in the style of its panels and popovers. Slint's
`ContextMenuArea` is the system's own menu on macOS and Windows, with
the system's font, colors, and check marks, and beside the dark panels
it looks out of place. This is part of the interface
rework in discussion 303.

**The parts** (`kit/menu.slint`). `PopMenu` is a card in the popovers'
manner (`Theme.surface`, `border-strong`, `radius-md`, a soft shadow).
Its rows are its children: `PopItem` (words, a check or an icon
before them, a muted key hint after them), `PopLine` (a rule between
groups), and `PopSub` (a row that opens a menu beside it). A menu is
written as Slint's `Menu` is, with rows behind `if` and `for`, and
opened with `menu.open(x, y)`. Every menu uses them: the frame menu and
its submenus, the tiles', roots', collections', and presets' menus,
recent folders, help, import, the Fit button's zooms, the white balance
presets, the masks' menus and the People parts, the filter's sort,
type, and column menus, the grid's archive and rejects menus, a text
field's Undo to Select All, and every `DropdownButton`.

Rows are 24 px (`MenuFit.row`), in the panel's `font-sm`. The lists fed
to a menu are cut to what the window holds by that height.

**The keys.** A menu takes the keys as it opens. Down reaches its first
row, Up and Down move along it, Right or Return opens a submenu, Left
shuts it, Return or Space picks, and Esc shuts every menu. A row that
is off takes the keys too and does nothing with Return, so the count of
Downs to a row is its place. Slint gives a `FocusScope` no call to
focus another, so the rows find each other by where they are: the keys
ask (`MenuState.ask`) for the row that starts where the one with the
keys ends (or ends where it starts, going up), a separator's room
either way, and the row there takes the focus. A row knows its menu by
the number the menu took as it opened (`MenuState.building`), which
keeps a submenu's rows out of its parent's walk. A submenu also opens
when the pointer rests on its row for 200 ms, and shuts when another
row of its parent is come to.

**A pick shuts the menus first, from Rust** (`panel::pop_menu`). Slint
gives a closing popup's keys back to whatever had them when it opened.
A menu that shut after its pick would take the keys back from a sheet
the pick had opened (Move rejects, All archives...), and Return on the
sheet would answer nothing. So a pick asks Rust (`MenuState.shut-now`)
to close the menus at once, through Slint's popup list
(`WindowInner::close_popup`, the same list `side_buttons` reads for
`menu-up`), and only then does what it does. Rust closes the popups
opened from the first menu up, noted as each menu opens
(`MenuState.opening`), so a popover a menu sits in stays up. The closed
menus are held to the loop's next turn, since the row running its pick
may be one a `for` made, which goes with its menu. The window's 1 ms
hand-back of the keys after a pick (`menu-done`) leaves a menu opened
since alone (`MenuState.opened`).

**Placing.** A `PopMenu` has no size of its own. Outside a layout it
covers its parent, so `open`'s point is measured from the parent's top
left. Slint centers an element given a size and no place, which would
put the menu half its parent's size off. Inside a layout, where Slint
places it, the caller sizes it to nothing. A submenu opens at its row's
right, level with it. A click outside the menus shuts them.

**A text field's menu.** `TextField` puts a `TouchArea` around its
`TextInput`. The text lets a right press go by, so the area takes it
and opens the field's menu at the pointer. The menu key, and Shift+F10
on Windows, open it at the field's corner, as they open a
`ContextMenuArea`. Slint takes the focus from the field for a popup
with a reason that keeps its selection, and gives it back the same
way, so Cut and Copy act on what was selected.

**Tests.** The rows are elements of ours, found by their type
(`PopItem`, `PopSub`) and said by their words: `testing::menu_entries`
and the menu walks read them so. A row is a list item in a list to a
screen reader, a checked one said as checked, as Slint 1.19's
`AccessibleRole` has no menu item. A test's key press runs what the key
put off (`testing::press`), and every test window installs the menus'
Rust (`testing::window`). `panel::pop_menu`'s tests open the saved
filters' dropdown and a text field's menu and pick by the pointer and
by the keys.

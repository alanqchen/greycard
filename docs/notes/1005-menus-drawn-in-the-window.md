# §1005. Menus drawn in the window (2026-12-04)

Every dropdown and right-click menu was Slint's `ContextMenuArea`,
which on macOS and Windows is the system's own menu: a native NSMenu
with its vibrancy, its 13 pt system font and its own checkmarks. Beside
greycard's dark panels, its popovers and its in-window pills, the
strip's folder menu, the scopes' picker and the + menus read as another
application's. The menu bar is the exception that should stay native:
it is where a Mac's hand looks for the application's commands, and
macOS puts it outside the window anyway.

**Menus are drawn in the window** (`kit/menu.slint`): `PopMenu`, a card
in the popovers' manner (`Theme.surface`, `border-strong`, `radius-md`,
the popover's shadow), and its rows, `PopItem` (words, a check or an
icon before them, a key after), `PopLine` (a rule), and `PopSub` (a row
opening a menu beside it). A menu's rows are its children, so the menus
that were `ContextMenuArea { Menu { MenuItem ... } }` became
`PopMenu { PopItem ... }` row for row, rows behind `if` and `for` as
before, and `menu.show({x, y})` became `menu.open(x, y)`. Every menu in
the window moved: the strip's source menu, recent folders, roots,
collections, presets, the sections' + menus, the filter's sort and
column menus, the grid's archive and rejects menus, the navigator's
zooms, white balance's presets, the masks' menus and the People parts,
the metadata presets, help, and the frame menu with its submenus.
`DropdownButton` opens one too. The menu bar is left as it was.

Rows are 24 px (`MenuFit.row`, which the lists fed to a menu are cut to
fit the window by, was fluent's 32), in the panel's `font-sm`.

**The keys.** A menu takes the keys as it opens: Down reaches its first
row, Up and Down move along it, Right or Return opens a submenu, Left
shuts it, Return picks, Esc shuts every menu. A row that is off takes
the keys too and does nothing with Return, as Slint's own menus did, so
the count of Downs to a row is its place. Slint gives a FocusScope no
call to focus another, so the rows find each other by where they are:
the keys ask (`MenuState.ask`) for the row that starts where the one
with the keys ends (or ends where it starts, going up), a separator's
room either way, and the row there takes the focus. A row knows its
menu by the number the menu took as it opened (`MenuState.building`),
which keeps a submenu's rows out of its parent's walk.

**A pick shuts the menus first, from Rust** (`panel::pop_menu`). Slint
gives a closing popup's keys back to whatever had them when it opened.
A menu that shut after its pick took the keys back from a sheet the
pick had opened (Move rejects, All archives...), so Return answered
nothing. So a pick asks Rust (`MenuState.shut-now`) to close the menus
at once, through Slint's popup list (`WindowInner::close_popup`, the
same list `side_buttons` reads for `menu-up`), and only then does what
it does. Rust closes the popups opened from the first menu up, noted
as each menu opened (`MenuState.opening`), so a popover a menu sits in
stays up. The closed menus are held to the loop's next turn: the row
running its pick may be one a `for` made, which goes with its menu.

The window's 1 ms hand-back of the keys after a pick (`menu-done`)
leaves a menu opened since alone (`MenuState.opened`).

**Placing.** A `PopMenu` has no size: outside a layout it covers its
parent, so `open`'s point is from the parent's top left, as the
`ContextMenuArea`'s was. Given a size of nothing and no place, Slint
centres an element, which put every menu half its parent's size off;
inside a layout, where Slint places it, the caller still sizes it to
nothing. A submenu opens at its row's right, level with it.

**Tests.** The rows are elements of ours, found by their type
(`PopItem`, `PopSub`) and said by their words, where Slint's were its
`MenuItemBase` labels; `testing::menu_entries` and the menu walks read
them so. A test's key press now runs what the key put off
(`testing::press`), and every test window installs the menus' Rust
(`testing::window`).

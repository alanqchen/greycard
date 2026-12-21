# §1026. A menu opened from a popover (2026-12-14)

§907 placed every menu in the window by its element's
`absolute-position` and said a menu inside a popover would be placed
from the popover's corner, and that none was. One is: the strip's
filter popover holds the saved filters' dropdown, and its menu opened
near the window's top left, as far from there as the dropdown is from
the popover's corner.

Slint measures an element in a popup from the popup's corner. A menu's
own popup covers the window, so for its rows and its submenus that
corner is the window's and §907's reading holds. The menu itself is
declared in the popover, and nothing in Slint's language says where a
popup stands in the window.

**Rust says where the popover is.** A root menu already tells Rust it
is about to open (`MenuState.opening`), for the count of popups under
it. Rust now also reads the topmost popup's place from Slint's popup
list and hands it back (`MenuState.under-x`, `under-y`), nothing when
no popup is up. The menu keeps it for as long as it is open (`base-x`,
`base-y`) and adds it to its own place. A submenu takes none: its row
is in its menu's popup, which is the window's size at the window's
corner. Reading a popup's place needs `i-slint-core`'s
`PopupWindowLocation`, which Slint's re-exports leave out, so the crate
the tests already used is a dependency of the editor's too, at the
version Slint pins.

The topmost popup is taken as the one the menu is in. That is the
assumption the count of popups under a menu already makes, and it
holds while a press outside a popover shuts it.

**Tests.** `panel::pop_menu` opens the strip's filter popover, then
its dropdown, and finds the menu's card under the dropdown's place in
the window, and Esc shutting the menu with the popover left up. With
the corner left at nothing the card is at 301, 48 for a button at
1323, 628.

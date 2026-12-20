# §1011. Expanded menu bar and enabled states (2026-12-15)

Issue 647 requests a full macOS menu bar with export and "Edit in" actions, plus
macOS Help menu search (as in Pixelmator Pro). The initial menu bar (§760)
mostly covered Library actions and only disabled two items. Because macOS Help
search indexes menu bar entries, missing commands (masks, Develop tools, reset,
versions, Edit in, Map) could not be searched.

## Menu layout

All three platforms share five top-level menus—File, Edit, Photo, View, and
Help—following Lightroom's split. Edit contains selection and organizing
actions (collections, stacks, versions, delete, archive). Photo contains
per-photo actions (ratings, flags, labels, metadata, settings, masks, merges).
View contains navigation, panels, tools, overlays, and Jobs (replacing the
single-item Window menu).

```
File    Open folder...  Ctrl+O
        Recently opened >
        Import from a card or folder...  Ctrl+Shift+I
        Import a Lightroom catalog...
        Export...  Ctrl+Shift+E
        Export with the last settings  Ctrl+E
        Edit in...
        Reveal in file manager
        Go to folder
        Quit greycard

Edit    Undo  Ctrl+Z
        Redo  Ctrl+Shift+Z
        Select all  Ctrl+A
        Previous photo
        Next photo
        Add to collection >  Add to or remove from collection,
                             All collections..., New collection...
        Stack >  Stack selected photos  Ctrl+G, Unstack  Ctrl+Shift+G,
                 Expand stack, Set as top of stack, Remove from stack,
                 Compare stack, Stack bursts
        New version  Ctrl+'
        New version from the original
        Delete...
        Back up to >
        Move rejected photos...
        Remove from queue...
        Settings...  Ctrl+,

Photo   Rating >
        Flag >  Pick, Reject, Unflag
        Label >
        Advance to next photo after rating, flag, or label  (check)
        Shift capture time...
        Apply metadata preset >
        Remove location
        Turn left
        Turn right
        Copy settings  Ctrl+C
        Paste settings  Ctrl+V
        Sync settings...  Ctrl+Shift+S
        Use current edit
        Reset to Original
        Clear history
        Black and white  (check)
        New mask >  Subject, Sky, Background, Landscape, Object, Depth,
                    Brush, Linear, Radial, Luminance, Color, Paste mask
        Merge >  Merge to HDR, Merge to Panorama, Merge to Focus stack

View    Library  Ctrl+1
        Develop  Ctrl+2
        Map  Ctrl+3
        Export queue  Ctrl+Shift+X
        Grid
        Loupe
        Compare
        Lightbox
        Compare versions
        Filter  Ctrl+F
        Tools >  Edit, Crop and Transform, Masks, Retouch, Effects,
                 Film, Info, Location  Ctrl+L  (checks)
        Left panel  (check)
        Right panel  (check)
        Filmstrip  (check)
        Full screen  (check)
        Original
        Side by side  (check)
        Soft proof  (check)
        Clipping warnings  (check)
        Show mask  (check)
        Lock pins  Ctrl+K  (check)
        Jobs

Help    Keys
        User guide
        Report a problem...
        Request a feature...
        Camera or lens support...
        Check for updates...
        About greycard
```

Every item maps to an existing command. Items with shortcuts route through
`keys.on-chord` (§760); items without shortcuts dispatch through `menu-pick` to
the same callbacks used by the context menu and panels.

`About greycard` uses `role: about` so Slint moves it into the macOS
application menu (replacing the default About entry) while keeping it under Help
on Windows and Linux. Both `About greycard` and `Check for updates...` open
Settings to the About tab, and the latter triggers an immediate update check.

## Enabled states and checkmarks

The menu bar disables inapplicable items rather than hiding them, keeping item
positions stable and discoverable in macOS Help search. (The right-click context
menu still hides inapplicable items to stay compact.) The only hidden item is
the Depth mask when unavailable on the current machine.

| Condition | Disabled items |
|---|---|
| Modal sheet open | Everything except Help and Quit |
| No photo open | Photo menu, plus File/Edit/View items that require a photo |
| Text input focused | Undo, Redo, Select all, Copy settings, Paste settings |
| Single photo selected | Stack selected photos, Merge, Sync settings |
| Photo not in a stack | Expand stack, Set as top, Remove from stack, Compare stack |
| Grid or Map open | Soft proof, Clipping warnings |
| Outside Develop | Black and white, New mask, Develop tools, Original, Side by side, Show mask |
| Cropping | New mask |
| Outside Map | Remove location, Lock pins, Location |
| In Map | Grid, Loupe, Compare, Lightbox, Compare versions, Filter, Select all, Previous/Next photo |
| In Export queue | Paste settings, Sync, Reset, Clear history, Turn, Merge, Delete, stacks, New version. Remove from queue and Use current edit are enabled only here |
| Nothing to act on | Paste settings (empty clipboard), Clear history, Move rejected photos, Jobs, Go to folder, Compare versions |
| Empty dynamic list | Recently opened, Back up to, Edit in |
| Import running | Import from a card or folder |

Notes on specific items:

- **Stack selected photos / Unstack:** These bind `Ctrl+G` and
  `Ctrl+Shift+G`, and a disabled menu item can swallow its shortcut. So they
  rely only on live window state, not on debounced selection facts. Stack
  requires more than one selected photo. Unstack stays enabled whenever an
  editable photo is open, and does nothing on a photo outside a stack, matching
  the shortcut.
- **Advance after rating, flag, or label** and **Jobs:** Disabled while a modal
  sheet is open. Jobs also requires at least one job.
- **New mask:** Disabled while cropping. Opens the Masks tool first if another
  tool is active, then restores window focus.

- **Reset to Original** stays enabled anywhere a photo is editable, matching the
  context menu.
- **Undo / Redo** stay enabled whenever a photo is open and no text input is
  focused (`can-undo` only tracks the active photo's edit stack, not all
  undoable actions). Text-field Cut/Copy/Paste from the menu bar is deferred.
- **Static titles and checkmarks:** Panels, overlays, tools, and Full screen use
  checkmarks on fixed titles instead of toggling "Show..." / "Hide..." labels.
  `Move rejected photos...` keeps a fixed title without a count. Only
  `Expand stack` / `Collapse stack` and `Back up to` / `Bring back to` still
  change text.
- **No checkmarks on workspaces or views:** Native checkable items toggle their
  own checkmark on click, so clicking the already-active view would desync the
  checkmark.

## Shared selection state and right-click targeting

Per-selection properties (`menu-stack`, `menu-compare`, `menu-can-clear-history`,
archives, Edit in apps) are computed by `panel::menu::show_bar_facts` for both
menus. The context menu calls it through `show_facts`, which adds the
properties only that menu reads (file name, rating, flag, label, counts). The
menu bar calls it alone, through `bar-facts-asked`, for the selected photo.

The menu bar refreshes 150 ms after the latest selection, workspace,
selection-count, freeze, or undo change, as well as after handled key presses,
menu-bar actions, and context menu dismissal (which otherwise leaves the
right-clicked photo's properties populated). Refreshes are skipped while a
context menu or modal sheet is open, because a sheet opened from a context
menu (such as "All archives...") still depends on that menu's properties. The
refresh runs once the sheet closes. `bar-refresh()` explicitly stops and starts the timer because
Slint's `Timer::restart()` is a no-op when the timer is stopped.

`menu_asked` stores the right-clicked photo in `views.menu_file`, and Reveal,
Edit in, Go to folder, stacks, and versions prefer `menu_file` over
`st.current`. `menu-picked` therefore clears `views.menu_file` via `bar-aimed`
before dispatching. (`menu_file` cannot be cleared when the context menu closes
because §918 closes the popup before firing its action callback.)

## Shortcuts

Per §760, only modifier chords (`Ctrl`/`Cmd`, `Alt`, `Meta`) are bound as menu
shortcuts for now. Bare single keys (`P`, `G`, `S`, `J`, etc.) remain in the
window key handler because Slint's `MenuItem.shortcut` always intercepts keys,
fires on key repeat without a repeat flag, and runs before focused inputs.

Showing single-key labels cleanly requires two follow-up steps:

1. **Module-scoped shortcuts:** Split overloaded keys (`S`, `J`, `V`, `C`, `O`,
   `E`, `\`) into per-module commands so each menu item has an unambiguous
   binding.
2. **Display-only labels per platform:** Tab-separated label text on Windows
   (muda renders it without binding an accelerator), a custom §918 menu bar on
   Linux, and selective native shortcuts on macOS (non-repeating keys only,
   excluding held keys and arrows)—or an upstream display-only shortcut feature
   in Slint.

## Follow-up work

- **macOS Help and Window registration:** Slint's muda adapter does not call
  `set_as_help_menu_for_nsapp` or `set_as_windows_menu_for_nsapp`. Register both
  via `objc2` (and re-apply if the adapter resets the bar after 1M item IDs),
  add a macOS-only Window menu with Minimize and Zoom, and propose menu roles
  upstream in Slint.
- **Command palette:** Add an in-window command palette on all platforms, reading
  the same command list.
- **Remaining menu items:** Back and Forward (with navigation history), People
  masks (parts submenu), Sort by, thumbnail size, crop guides, focus peaking,
  and zoom.
- **Platform verification:** Confirm macOS Help search (including localized
  builds), Windows native bar, Linux drawn bar, and culling performance with
  debounced menu updates.

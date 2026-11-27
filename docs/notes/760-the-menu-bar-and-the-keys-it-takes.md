# §760. The menu bar, and the keys it takes (2026-11-26)

The menu bar §756 planned: File, Edit, Photo, View and Help, through
Slint's `MenuBar`. The winit backend hands it to muda for the system's
bar on macOS and Windows and draws it in the window on Linux. Settings
and Quit carry their roles, so on a Mac they go to the application
menu. A metadata menu waits for §758.

**An item a key does takes the key's own path.** The key handler's
body moved, unchanged, into `keys.on-chord(chord, text, repeat,
shift)`. A menu item calls it with its key's default chord, which is
the name a rebinding resolves to (`keys.rs`). So the rules a key
follows in each view are the menu's too: S is a stack in the grid and
the proof in the Loupe, and a sheet's guards hold. An item no key does
(Merge to HDR, the Lightroom import, the guide) names an action that
`menu-pick` maps to the window's existing callback.

**Only a chord with Ctrl is the menu's.** A `MenuItem`'s `shortcut`
both shows the keys and takes them: the native bar consumes the press
before the window sees it, and Slint matches the drawn bar's shortcuts
ahead of the focused item (`process_menubar_shortcuts` in i-slint-core's
window.rs). Taken that way, a single key would never reach a field
typed in, and a held one (Space for 1:1, `\` for the original) would
lose its release. So only a chord with Ctrl (Cmd on a Mac), Alt or
Meta becomes a shortcut, as bound now (`keys::menu_keys`), and a
single key's item shows none and leaves the key to the window; the
keys sheet lists them. The shortcuts are none at all while the
window's key scope does not have the focus, unless the drawn bar's
own menu holds it: a field typing, a slider's number, or the Settings
sheet recording a chord keeps Cmd+C, Cmd+V and the chord it waits for.
A rebinding bumps `keys-rev`, and every shortcut is asked again.

**The drawn bar and `root.height`.** Where there is no system bar,
Slint's lowering of a `MenuBar` (lower_menus.rs) moves the window's
children into an element inside a layout under the bar, and every
`root.height` becomes that element's. The element takes its size from
every child that is not placed, so the window's height stopped being an
input and became what the content's layout solved to. The Masks list
reads it for its room as it is built (`changed room`, and `fit-rows`
in its `init`), which laid the window out with the list's rows not yet
made. The section's fold then animated up from that half-made height.
With a running clock it settles in 120 ms, a visible jump on Linux each
time the tab opens. In the tests, whose clock stands still, it stayed
clipped, and New mask and the rows past the first were out of reach.
A reproduction outside greycard and a draft of the issue for Slint
were made with it, not filed yet.

The window's content is now placed (`content := VerticalLayout { x: 0;
y: 0; }`), so the wrapper takes no size from it and `root.height` is
the window's again, less the bar. Placed content says no least size, so
`App` says its own: the content's, and the drawn bar's row
(`bar-h`), assigned from the content's position rather than bound,
since that binding is a loop through the bar's layout. The least
height is the one it was where the bar is the system's, and grows by
the drawn bar's 40 px where it is drawn.

**The tests' window draws no bar** (`menu-bar-drawn` false, the bar's
`visible`), so places in it are a Mac's; its shortcuts are still
matched, and Ctrl+1–3 reach the workspaces through them.

**Quit** marks the close for the window's size tracker and dispatches
the window's own close request, so an import running asks first, as at
the window's button.

Left to see on the machines themselves: the native bar on Windows with
the femtovg-wgpu surface, and the drawn bar on Linux.

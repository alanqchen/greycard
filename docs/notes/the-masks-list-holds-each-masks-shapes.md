# The masks list holds each mask's shapes

Previously, the Masks tab split each mask across two places: the list at the top only showed mask names, while the MASK section below held the selected mask's name, toggles, shape rows, join-mode selector, and shape-creation buttons. That meant a mask's shapes could be scrolled far below the list that selected it. The list now holds both: each mask row and, directly underneath the selected mask, its shapes. The MASK section keeps mask-level controls (Invert, Opacity, Refine edge) and the selected shape's settings.

## The list

Each mask row shows its name, and reveals remove, More (ellipsis icon), and visibility eye buttons when the mask is selected or hovered. When a mask is hidden, its eye-off icon stays visible without hover or selection. Clicking More or right-clicking a row opens the mask context menu.

Under the selected mask are its shapes, each with a More menu button and an eye toggle, followed by **Add** and **Subtract**. **Show overlay** sits below the list.

A mask can be selected apart from its shapes. Clicking its row selects the mask itself, with no shape selected (`component` is -1). Clicking the row again, or its arrow at any time, folds or unfolds its shapes. **Ctrl+I** inverts and **Delete** removes whichever is selected, the mask or the shape. A mask with only one shape still shows that shape's settings and handles while the mask is selected, so the common case takes no extra click.

Both the overlay toggle and the View menu item are renamed from **Show mask** to **Show overlay** to avoid colliding with **Hide mask** / **Show mask** in the mask menu.

**New mask** in the list header opens a shape menu and creates the mask with its first shape immediately, so it is named after that shape (e.g. "Subject 3") rather than a placeholder. The menu bar's **New mask** still creates an empty mask and focuses its name field.

When a frame has no masks, the tab shows a shape picker (and **Paste mask** if a mask is on the clipboard) instead of an empty list.

## Global is not a row

Global was previously the first row of the masks list, showing the global edit's sliders under a list of masks. Those belong on the Edit tab. The Masks tab keeps a mask selected whenever one exists. If a delete, undo, or frame change clears target, a short timer re-selects the mask last selected (clamped to the remaining count).

**Esc** dismisses any active placement tool first, then hides handles, and then switches to the Edit tab. Pressing **Delete** with no masks does nothing and never deletes the frame.

## Inline renaming

**Rename** in a mask's context menu replaces the row's label with a focused, pre-selected text field. **Enter**, **Esc**, or focus loss commits and closes it.

- Because the field mounts already focused, `changed has-focus` does not fire on creation. It registers with the keyboard-focus guard on `init` and unregisters on destroy (including when switching masks).
- Opening the field's own context menu temporarily moves focus out of the field, so the field stays open while `menu-shown` is true.
- Renaming updates the list model in place rather than rebuilding rows, which would recreate the field on every keystroke.

**Invert** is a toggle button (`ToggleButton` in the kit) at the right of the MASK header, filled while the mask is inverted. The selected shape's settings have the same button in their heading, for that shape alone. Its tooltip shows the bound shortcut. The window takes the keyboard focus back when a focused button disappears with its shape or mask. A screen reader hears which one it is, as "Invert mask" or "Invert Linear mask". Shapes with no other setting, such as Subject and Brush, get a settings card for it.

## Joining shapes

The separate join-mode row is removed. **Add** adds a shape, **Subtract** (shown once the mask has at least one shape) subtracts, and **Intersect with** is a submenu of the mask's menu and of each shape's. Either menu appends the picked shape to limit the whole mask. Each always makes a new shape, even when a Brush, Object, or Sky is selected.

More strokes or clicks go into an existing shape through the shape itself. Selecting a Brush puts the brush in hand. A selected Object or Sky has a **Pick** button in its settings, filled while its clicks are taken. Selecting another shape puts either tool down, so clicks never land in a shape that is no longer selected.

Each shape's context menu provides **Convert to subtract** / **Convert to add** (disabled on the first shape, which always adds), **Invert**, **Duplicate**, **Hide**, **Remove**, **Copy**, **Paste**, **Move up**, and **Move down**. Shape rows can also be reordered by dragging. Whichever shape ends up first is forced to Add, whether by a move or because the shape above it was removed. Reordering, duplicating, pasting, and removing remap per-shape cached state (learned rasters, retry counts, and failure flags) so models do not rerun. A shape that moves while its model is running keeps its pending request along with the row it was sent from, so the worker's reply lands on its new row. Failure replies include the shape and file so they never mark another shape at that row. Deleting a mask drops its pending requests.

The shape clipboard is window-wide and separate from the mask clipboard, so a shape copied on one frame can be pasted into a mask on another via **Paste shape** in the mask menu.

## Shapes still being made

A learned shape's row shows a turning ring while its model runs ([a mask that is not made yet](1020-a-mask-that-is-not-made-yet.md)). The mask's own row shows the ring only when its shapes are folded or another mask is selected, avoiding two rings stacked together.

## Retracting empty learned shapes

When a newly added learned shape (Subject, Background, Sky, Landscape, or a person's part) produces an empty matte, it is automatically removed, along with its mask if it was the only shape, and the status bar reports what was not found. Only shapes tracked in the `tried` set are retracted. Existing shapes are preserved on later re-evaluations, and shapes that errored keep their retry warning icon.

## List height

The list allocates space for mask rows plus the selected mask's shape block (minimum room for three shapes and **Add**), capping automatic mask-row count so the slider sections below keep at least 214 px. Height is updated imperatively when available room, user drag height, shape count, or fold state changes, avoiding a reactive layout cycle with the parent container.

## Gradient handles

Radial square axis-end handles resize only. Note §29 had axis ends both resize and rotate, which caused accidental tilting while resizing. Axis ends project the pointer onto their own axis to set the radius. Only the round handles rotate the ellipse.

Rotation handles (four on a radial, one on a linear) sit 24 logical pixels past their axis ends at any size or zoom instead of scaling in image units. Because rotation only uses direction from the center, dragging from that fixed screen offset rotates the same way.

## Deferred

The eye icon is a standard toggle. A press-and-hold solo/bypass preview is left for later.

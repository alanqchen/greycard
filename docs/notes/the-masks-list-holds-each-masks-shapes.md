# The masks list holds each mask's shapes

Previously, the Masks tab split each mask across two places: the list at the top only showed mask names, while the MASK section below held the selected mask's name, toggles, shape rows, join-mode selector, and shape-creation buttons. That meant a mask's shapes could be scrolled far below the list that selected it. The list now holds both: each mask row and, directly underneath the selected mask, its shapes. The MASK section keeps mask-level controls (Invert, Opacity, Refine edge) and the selected shape's settings.

## The list

Each mask row shows its name, and reveals remove, More (ellipsis icon), and visibility eye buttons when the mask is selected or hovered. When a mask is hidden, its eye-off icon stays visible even without selection or hover so its disabled state remains clear. Clicking More or right-clicking a row opens the mask context menu.

Under the selected mask are its shapes, each with a More menu button and an eye toggle, followed by **Add** and **Subtract**. **Show overlay** sits below the list.

A mask can be selected apart from its shapes. Clicking its row selects the mask itself, with no shape selected (`component` is -1). Clicking the row again, or its arrow at any time, folds or unfolds its shapes. **Ctrl+I** inverts and **Delete** removes whichever is selected, the mask or the shape. A mask with only one shape still shows that shape's settings and handles while the mask is selected, so the common case takes no extra click.

That toggle was previously **Show mask** (and matched the View menu entry). Both are now **Show overlay** to avoid colliding with **Hide mask** / **Show mask** in the mask context menu, which toggle whether the mask is enabled rather than whether the red overlay is displayed.

**New mask** in the list header opens a shape menu and creates the mask with its first shape immediately, so it is named after that shape (e.g. "Subject 3") rather than a placeholder. The menu bar's **New mask** still creates an empty mask and focuses its name field.

When a frame has no masks, the tab displays a shape picker (plus **Paste mask** if the mask clipboard is populated) instead of an empty list.

## Global is not a row

Global was previously the first row of the masks list, showing the global edit's sliders under a list of masks. Those belong on the Edit tab. The Masks tab now always keeps a mask selected whenever at least one exists. If an operation (delete, undo, switching frames) leaves target unset while on the Masks tab, a deferred timer selects the previously selected mask (clamped to the remaining count) once the triggering update completes.

**Esc** dismisses any active placement tool first, then hides handles, and then switches to the Edit tab. Pressing **Delete** with no masks does nothing and never deletes the frame.

## Inline renaming

**Rename** in a mask's context menu replaces the row's label with a focused, pre-selected text field. **Enter**, **Esc**, or focus loss commits and closes it. Three details keep inline editing reliable:

- Because the field mounts already focused, `changed has-focus` does not fire on creation. It registers with the keyboard-focus guard on `init` and unregisters on destroy (including when switching masks).
- Opening the field's own context menu temporarily moves focus out of the field, so the field stays open while `menu-shown` is true.
- Renaming updates the list model in place rather than rebuilding rows, which would recreate the field on every keystroke.

**Invert** is a toggle button (`ToggleButton` in the kit) at the right of the MASK header, filled while the mask is inverted. The selected shape's settings have the same button in their heading, for that shape alone. Its tooltip gives the current key. A screen reader hears which one it is, as "Invert mask" or "Invert Linear mask". Shapes with no other setting, such as Subject and Brush, now have a settings card for it.

## Joining shapes

The separate join-mode row is removed. **Add** adds a shape, **Subtract** (shown once the mask has at least one shape) subtracts, and **Intersect with** is a submenu of the mask's menu and of each shape's. Both do the same thing: the picked shape is added last and limits the whole mask. It is always a new shape, also when a brush, an Object, or a Sky is selected, which **Add** would continue.

Each shape's context menu provides **Convert to subtract** / **Convert to add** (omitted on the first shape, which always adds), **Invert**, **Duplicate**, **Hide**, **Remove**, **Copy**, **Paste**, **Move up**, and **Move down**. Shape rows can also be reordered by dragging, and whichever shape ends up first is forced to Add. Reordering, duplicating, pasting, and removing remap per-shape cached state (learned rasters, retry counts, and failure flags) so models do not rerun. A shape that changes rows while its model still runs keeps its ask, with the row it was sent from, since the worker answers to that row. A failure says which shape and frame it was for, so it never marks the shape that took the row.

The shape clipboard is window-wide and separate from the mask clipboard, so a shape copied on one frame can be pasted into a mask on another via **Paste shape** in the mask menu.

## Shapes still being made

A learned shape's row shows a turning ring while its model runs ([a mask that is not made yet](1020-a-mask-that-is-not-made-yet.md)). The mask's own row shows the ring only while its shapes are folded away or another mask is chosen. With the shapes right under the row, both would show the same work one above the other.

## Retracting empty learned shapes

When a newly added learned shape (Subject, Background, Sky, Landscape, or a person's part) produces an empty matte, it is automatically removed, along with its mask if it was the only shape, and the status bar reports what was not found. Only shapes tracked in the `tried` set are retracted. Existing shapes are preserved on later re-evaluations, and shapes that errored keep their retry warning icon.

## List height

The list allocates space for mask rows plus the selected mask's shape block (minimum room for three shapes and **Add**), capping automatic mask-row count so the slider sections below keep at least 214 px. Height is updated imperatively when available room, user drag height, shape count, or fold state changes, avoiding a reactive layout cycle with the parent container.

## Gradient handles

Radial square axis-end handles now resize only. Note §29 originally had axis ends both resize and rotate toward the pointer, which made resizing easy to accidentally tilt once dedicated round rotation handles existed. Axis ends now project the pointer onto their own axis to set the radius, and only the round turn handles rotate the ellipse.

All rotation handles (four on a radial mask, one on a linear mask) are positioned 24 logical view pixels past their corresponding axis end regardless of shape size or zoom level. Previously they scaled in image units with the radius or gradient length, pushing them far away on large shapes or zoomed-in views. Because rotation only depends on direction from the center, drags start from the displayed handle position without changing rotation behavior.

## Deferred

The eye icon is a standard toggle. A press-and-hold solo/bypass preview is left for later.

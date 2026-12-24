# Alt erases with the brush

Cleaning up a painted edge meant going to the brush row for **Erase**, then back to **Add**, for every slip. Holding **Alt** (Option on a Mac) as a stroke starts makes that stroke an Erase. The row is left alone, so letting go is enough to paint again.

It is Erase rather than Subtract. Erase clears only the brush's own strokes, so it takes a slip back and touches nothing else. Subtract also cuts the shapes above the brush, which a quick cleanup should not do.

The operation is read at the press and kept for the whole stroke, in the cursor too. A stroke has one operation in the sidecar, and a key let go a moment early should not turn an Erase into paint. Shift and a click with Alt held erases in a straight line from the last stroke's end.

Some Linux desktops take Alt and a drag to move the window. Holding **Ctrl+Alt** works around that, as it does for a Linear's end line. Only Alt is checked, so no separate binding is needed.

The cursor follows the window's keys, so it changes with the pointer still. Every pointer event reads the key again, which corrects it after the key is let go in another window. The minus sits beside the pointer, clear of the crosshair, and shows for the row's own Erase too, since the stroke is the same.

The repair brushes are unchanged. They have no Erase.

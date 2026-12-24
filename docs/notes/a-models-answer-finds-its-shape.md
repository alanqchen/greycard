# A model's answer finds its shape

A learned shape is asked for by its mask and its row in that mask, and the worker answers to the same pair ([a mask that is not made yet](1020-a-mask-that-is-not-made-yet.md)). While a model ran, the row could stop meaning that shape. Deleting the shape above a waiting one moved it up a row, and its answer then came to a row it was no longer at. The shape kept waiting, or a failure put a warning on another shape. Deleting a whole mask left its asks behind, so the status line stayed busy for a mask that was gone.

A waiting shape that changes rows now keeps its ask together with the row it was sent from (`sent_from`), and an answer to that row is taken to where the shape is now (`answer_row`). A failure carries the shape and the file it was for, so it marks only that shape on that frame. Deleting a mask drops what was kept for it.

The worker's queue holds one ask a row, and a new one replaces the old. A second shape asked for from the row a waiting shape has left therefore takes its place in the queue, so the waiting shape is asked for again from its new row.

One depth map serves every Depth shape. Its answer now ends the wait of all of them and touches no other kind of shape at that row, and a second Depth shape does not ask while the first is still waiting.

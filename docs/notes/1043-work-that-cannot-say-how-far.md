# §1043. Work that cannot say how far it is (2026-12-05)

A root's pass in the background has no total to count against: it
walks the root's tree as it finds it, a folder at a time, and each
folder's pass knows only its own files. Counting the tree first would
be a second walk, slow over a network share, for a number that is
stale once the watcher adds a folder. Its job row therefore had no
progress (`JobRow.progress` below 0), and showed an empty track under
"Index …", and the title row's ring a still quarter, both reading as
stuck.

**Work that cannot say moves instead.** In the jobs popover, a running
row with no progress slides a third of its track across it every
1.4 s; a row waiting its turn keeps the empty track. The jobs ring
turns its quarter arc once a second while every job running cannot
say how far it is (`jobs-share` below 0); one that can gives the ring
its share. Both read `animation-tick()` only while they move, so the
window asks for no frames for them otherwise.

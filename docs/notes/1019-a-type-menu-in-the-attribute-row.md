# §1019. A Type menu in the Attribute row (2026-12-09)

A user asked for two buttons at the end of the filter's Attribute row,
after the color labels: show only raws, and show only the other
pictures. Both were there already, as the File type chips of the
Metadata section and as `kind:raw` and `kind!=raw` in the text field,
but two clicks away in a section most people leave shut, for a choice
made as often as a flag or a star.

**A menu, not chips or saved filters.** The row ends in Type and a
button naming what it shows: All, Raw, Not raw, or one format. Its
menu lists those three, a line, and each format this build reads but
a raw (JPEG, PNG, TIFF, and HEIF where the build reads HEIF), one at a
time. Two toggles or a three-way switch were drawn too, and take one
press rather than two, but a menu is the narrowest, says its choice in
words, and offers a single format without a second control. Saved
filters shipped for Raw and Not raw were turned down: a saved filter
replaces the whole filter, so neither would add to a star or a flag,
and they would be the first entries the app writes into the user's
own list.

**One state with the File type chips.** The menu keeps nothing of its
own. Raw is the Raw chip on; Not raw is the Raw chip held out (as
Ctrl+click holds it out); a format is its chip on; All is every chip
off. The menu reads its choice back from the chips, so a chip pressed
in the Metadata column is the menu's choice, and a set the menu has no
name for (two formats, a format with Raw held out) reads Mixed until
one is picked. Saved filters, the filter's description and the text
field see one filter.

**A raw with the camera's JPEG beside it is a raw.** Its kind is the
raw's, as the chips always took it: Raw shows it, and Not raw hides
it.

The Attribute tab's dot lights for a Type choice, and the Metadata
tab's with it, since the chips are that section's too. In Cull's
stacked pane the menu is a line of its own, under the labels.

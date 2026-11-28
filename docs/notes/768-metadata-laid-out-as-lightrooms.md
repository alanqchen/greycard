# §768. METADATA laid out as Lightroom's (2026-11-28)

The METADATA section said a photo's credit and place in two run-on
lines ("Alan Chen · Alan Chen · a@b · site"), with Title and Keywords
as boxed fields under them. A user set it beside Lightroom's, which
lists each field as a muted label over its value, and found ours hard
to read and impossible to change field by field.

**A row a field.** The window takes `meta-fields`, a list of
`MetaField` (the key, the label, the chosen photos' value, whether
they differ, whether it can be typed into), and draws each as a
`MetaRow`: the label small and muted, the value under it. A field that
can be typed into reads as plain text until it is clicked, a field
only while it has the keys; Enter or the focus going elsewhere sends
it, Esc puts it back. Empty, it shows a muted dash, or Mixed where the
photos chosen differ. The rows: Caption, Creator, Copyright, File Name
and Captured (read only), Location, City, State / Province, Country.
Title and Keywords keep their own fields, their labels in the rows'
style, as they carry more than a value (the title's Mixed and Esc, the
keywords' chips and completions).

**An edit is a one-field preset.** A row typed into lays a metadata
preset (§763) with that field alone ticked on every photo chosen,
through the change a preset menu lays. So there is no new kind of
change, the history and the sidecars take it as they take a preset's,
and empty clears the field. Creator is said and typed as names split
by semicolons.

**Captured** is the info line's time, which is read after the rows are
made; `show_shot_time` puts it into its row when it is.

**Also from the same round.** The strip's bar trades its filter type
menu (§765) for a filter button lit while a filter is on, whose
popover has Lightroom's rows, Rating, Flag and Color Label, all set at
once; it sets Library's filter as before. Lightroom's Edited row waits
on an edited term in the filter language. A wheel, a pinch or the
minus key never zoom out past Fit: the zoom that would leave canvas on
both sides lands on Fit, centered. The Navigator's levels are
Lightroom's (6% to 66%, 100%, 200% to 1600%), its FIT chevron answers
for itself (it was drawn beside the word but read at the button's
edge), and its header no longer repeats the zoom. A radial's feather
dot moves the panel's Feather slider with it: every frame reads the
feather back from the slider, so before, the drag was undone at once.
A mask's eye holds as a section's does (§764), the peek shared
(`panel::edit::peek_view`).

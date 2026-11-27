# §761. The filter, built up a part at a time (2026-11-27)

The filter laid every choice it had out at once: the stars, the flags,
the labels, both ranges, and a row of chips for every camera, lens,
kind and day in the folder. In Library's header that was four rows over
the grid; in Cull's narrow FILTER (§756) it ran on for a screen. A hand
looking to narrow by one camera read past all of it.

**One chip a part, and a way to add one.** The filter is now the parts
in use, each a chip saying what it asks ("Camera: NIKON Z6_3, D850",
"3 stars or more", "ISO 800–6400"), with its ✕ to take it off. **Add
filter** lists the kinds of part (Stars, Flag, Label, each facet the
folder has, and ISO and Focal length where the folder has a range of
them); a kind chosen opens a popover under the chip row with that
kind's choices: the star chips, the flag or label chips, a facet's
values as a list with their counts, or a range's slider. A press on a
part's chip opens its popover again. Further kinds narrow further, as
the parts did before: any-of within a part, all of the parts together.
The search field and the count stay beside the chips.

**Nothing under it changes.** The choices in a popover are the ones the
bar had, with the same callbacks (`filter-star-picked`,
`filter-facet-toggled`, `filter-range-moved` and the rest), and the
filter's state is the one `filter::Filter` and its text (§160's terms)
held. What is new is what the window is told: the parts in use, in a
model of their own (`filter-parts`, each its kind, its code and its
words, from `filter::parts`), and one callback that takes a part off
(`filter-part-cleared`): its chips, or its range's terms out of the
text.

**Presets are the saved filters.** "Save..." already keeps a filter as
a smart collection. The bar's Presets menu lists them and offers Save
current filter...; choosing one opens it, as the collections pane
does.

**The same bar in both places.** Library's header lays the chips in one
row; Cull's FILTER stacks them, a part to a line, in its pane at least
334 px wide (§756).

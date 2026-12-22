# §1018. Section headers on bands (2026-12-05)

§670 drew each of the panels' sections as a header over a raised box,
and the rework then moved the header into the box as its title bar,
so a header and its controls read as one section. That made two filled
layers per section, a lighter bar on a raised box on the panel, which
read as a container in a container, and every section, open or
folded, kept its box's border, its bar's rule and the 8 px gap under
it. Down Develop's dozen-odd sections, mostly folded, that was room
the controls did not get: about 95 px over the first eight in the
mockups compared.

**A section is a band, its body, and a divider.**

- The header is a band in `Theme.head`, two steps above the panel,
  square and with no border, 28 px tall (`Theme.section-head`, was
  32). It lightens to `head-hover` under the pointer, and the whole
  row still takes the press, as §670 asked.
- An open section's body sits on `Theme.section-body`, half a step
  over the panel, with no border or corners: the open section reads
  as one raised region under its band, the depth §670 kept for the
  panes, drawn without a box.
- Under every section, open or folded, is a 1 px line in
  `Theme.section-divider`, darker than the panel, a groove between
  the bands rather than another edge. The body folds down to it, and
  it is the line over the next section's band, so an open section's
  header has a line over it and none under it, and a folded one
  stands between two.
- Sections meet: `Theme.section-gap` is 0. The left pane's resize
  edge between two lists, which lay over the gap, lies over the foot
  of the list above, its body's bottom padding, so it is still never
  over a row or a header.

The two new tones are set per theme: Charcoal and Lambda `#232323`
and `#121212`, Grey `#404040` and `#2a2a2a`, Light `#dcdcdc` and
`#b4b4b4`.

**The bands meet the panes' sides.** With the boxes gone, the 4 px
margins round the sections were a strip of panel beside every band,
so the sections stand edge to edge in both panes, and under the pane's
head or the right panel's scopes with no margin above. The scroll bars
keep their places: the right panels' lane (`ScrollBars.lane`) stays
on the sections' right, and the left pane's bar, which takes no room,
lies over the sections' 6 px side padding as it lay over the margin
and that padding. The scopes and the photo card keep their own inset,
as controls rather than sections, and a 4 px margin under them. Once
the sections scroll under the scopes a rule in `Theme.border` fades
in under that margin (`Motion.fade`), so the pinned head reads as
apart from what passes beneath it; at the top it is not drawn. The
masks list's foot already draws one.

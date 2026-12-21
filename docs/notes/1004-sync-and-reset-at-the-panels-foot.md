# §1004. Sync and Reset at the panel's foot (2026-12-04)

The develop panel's Sync was a row of its own at the top of the panel,
over the scopes, shown only while more than one photo was selected:
"Sync 8 photos to this one...". A second photo chosen in the strip
pushed the histogram and every section down by a button's height, and
the last one let go pulled them back. The histogram is the thing read
while a slider moves, and it moved for something that had not changed.
The row also spent the panel's best place, the top, on a command used
once per batch.

**Sync and Reset sit at the panel's foot** (`PanelFoot`, in
`panel/panel-foot.slint`), two small buttons (`control-height-sm`) over
the panel's width with a rule over them, under the sections' scroll on
every edit tab, held as the panel's head is held over them. They are
always there, so nothing above them moves as the selection grows or
shrinks, and their words stay put too: a count in a button's words
would widen and narrow it at each click in the strip. What each
reaches is in its tip, and said to a screen reader:

- **Sync...** opens the sync sheet over the selection, as
  Ctrl+Shift+S and the frame menu's entry do; its tip names the
  photos it goes onto, the selection less the open one. With one
  photo it is dimmed. A middle click syncs at once on the last sync's
  sections, as the old button's did.
- **Reset** is the frame menu's Reset to Original (`menu-reset`), over
  the same selection (`chosen_frames`), its tip saying how many
  photos it puts back. Undo takes it back as it takes the menu's.

The foot is not on the Info tab, whose sections are metadata and which
has no head either, nor in culling. A queued export's preview dims
both buttons, as it leaves the edit alone.

**The sections' gaps are one constant.** Each section carries the room
under itself (`Section.gap`, so a stack's slot that holds nothing takes
none), and that room is now `Theme.section-gap` (8 px). Two stacks added
spacing of their own on top of it, the Info tab and Library's right
panel, so INFO and METADATA stood 16 px apart; they add none now. The
photo card over Develop's sections left 8 px under itself, to which the
scroll's own 4 px top padding was added; it leaves the section gap less
that padding, so the card sits 8 px over the first section as the
sections sit 8 px apart.

**The sections take the controls' corners.** The header band, the
body's box and the photo cards beside them (Develop's card, INFO's
exposure strip) were rounded at `radius-md` (6 px), which drawn on a
box the width of the panel read rounder than the rest of the panel's
small parts. They take `radius-sm` (4 px), the radius most of the
panel's inner parts already have.

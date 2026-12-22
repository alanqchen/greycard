# §1038. MapTiler usage in Settings (2026-12-11)

A MapTiler key brings maps and place names, and with them a monthly
allowance of requests that greycard spends for the user and never
showed. Settings › Map now has a USAGE group: the requests this billing
period, against a limit, and when the count starts again.

**Read from MapTiler, with a second key.** MapTiler's usage analytics
(`service.maptiler.com/v1/analytics/api_usage/top`, the current billing
period by service) answer only to a service token, not to the API key
the maps use. So the group asks for one, says why a second key, and
links to where it's made. It is kept as the API key is (§1012): in the
platform's credential store, under its own entry, in an
`Authorization` header and never on a URL, over https only. Save asks
MapTiler for the usage before keeping it: a token MapTiler turns down
stays in the field to be fixed and isn't kept; one that can't be
checked for want of a network is kept. A service token can manage the
account, so the words promise only what greycard does with it: reads
usage.

**Only once the maps work.** The group shows when MapTiler is chosen
and its API key is kept and not turned down. Before that a usage count
is no use, and a second key would be one too many to ask for at once.
Remove key takes the token away with the key: with the key gone the
group is gone too, and a token that can manage the account would be
left on the computer with nothing in sight to remove it by. Swapping
keys means pasting the token again, which is the smaller cost.

**The plan is the user's to say.** The analytics report the account's
requests and the period, not the plan or its limit. The limit is
Free's (100,000 requests a month) until the user picks Flex (500,000)
or types a Custom plan's own number, both MapTiler's published
figures. The pick is kept in the settings file; a Custom number is
kept when another plan is picked. The count is the whole account's,
every key on it, and the detail card says so.

**A bar of what's left.** It fills with what is left of the limit, and
a tick marks what would be left at an even pace through the period, so
a fill short of the tick is ahead of pace. Under a tenth left, or past
the limit, the figure and the bar turn red and a line says what
happens there, which depends on the plan: Free stops serving maps until
the reset and never charges, Flex charges for the extra, and a Custom
plan's terms are the user's own. Past the limit the figure is how many
over, never a negative share. Resting on the bar shows the detail:
plan, used, left, even pace, the reset and the days to it, tiles and
place lookups, and when the figures were read. A click on the bar pins
the card, so it stays as the pointer moves off; a click on the pinned
bar puts it away, and resting there doesn't bring it back until the
pointer has left the bar. A click anywhere else off the card puts it
away too, as a popover's does, and does nothing else; a click inside
it leaves it up. Another category or provider takes it down.
The card is drawn over the whole sheet, under the bar or above it
where the window has no room below, so the category's scrolling pane
doesn't cut it off. It is not a popup: a popup takes the pointer while
it's open, so the bar lost its hover and the card went down as the
pointer moved along it.

**Read when looked at.** The figures are read on Save, on Refresh, and
when the group comes into view if they are more than five minutes old;
never at start-up and never by the map. Can't reach MapTiler keeps the
figures up, dated, while their period lasts, and offers Try again; a
token turned down later takes the bar away, with Replace token and
Remove token beside the reason.

MapTiler gives the period as its first and last days (`since`
2026-12-09, `until` 2027-01-08 for a month that starts again on 9
January), so Resets is the day after `until`. Counts are grouped by thousands with commas in every
language for now.

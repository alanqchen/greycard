# §833. Map tiles asked for per provider (2026-12-05)

§828 had one switch for online maps and, beside it, a choice of
provider. Turning the switch on, or picking another provider while it
was on, sent requests with no word about who would get them. "Stay
offline" on the first-run card lasted the run, so the card came back
every time, and nothing on it said where to change the answer.

**One choice, and Offline is one of its answers.** Settings › Map is
now a list: Offline, Free maps, MapTiler, Stadia Maps. Each line says
what it draws and links each host's terms. The settings keep `tiles`,
the answer ("" until there is one), in place of the switch. An older
file's switch, on, counts as the provider it named agreed to: the user
did agree to it, on the card or in Settings.

**Asked before any request, per provider.** Picking a provider not yet
agreed to puts up a prompt naming each host it would ask, its domain,
what it serves and its terms. Cancel leaves the choice as it was. The
agreement is kept per provider, against the date its terms last changed
(`Policy::revised`, beside the date they were last read). A reading that
finds them unchanged moves `checked` only, so nobody is asked again for
nothing. One that finds them changed moves `revised`, and the map then
draws offline until the user agrees again, with "Stay offline" as the
other answer. The first-run card is the free maps' prompt: its button
agrees to their terms, and it says so.

**The map says why it's offline.** A chip at the top left says what
keeps the chosen maps from showing, with a way to fix it:
- offline, with a button to Settings;
- a provider that needs a key it doesn't have;
- a key it turned down;
- its allowance spent;
- no answer;
- terms changed.

mln-rs reports that a tile failed but not why: a 401 and a dropped
connection look the same, and 401 and 403 arrive as a bare "other"
error. So on the first failure the map asks the provider for one small
document of its own (its style, with the key where it takes one), and
reads the status: 401 or 403 is the key, 429 the allowance, anything
else or no answer is the host. A tile loading again clears the chip.
That request goes only to a provider already agreed to, while online.

**Words.** Tiles are "cached"; the key is "saved securely on this
computer", one phrase on every platform in place of a store's name.
Escape on the card is no answer: the map stays offline for the run, and
the card asks again next time.

# §1011. Place names from MapTiler (2026-12-06)

The Location fields (the place within the city, the city, the state or
province, the country) were typed by hand or read from the file. §759
left turning a position into those names for later, since it raises
the same question as tiles: a request tells a host where the photo was
taken.

**Asked of the map provider, and only one whose terms let the answer
be kept.** A name looked up goes into the frame's metadata and out
with every export, so the provider's terms have to allow storing it.
MapTiler's Cloud terms allow the results of its search services, the
Geocoding API among them, to be used outside the service (§6.4), and a
database built from them is allowed with its attribution marked in it
or beside it (§6.3). The requests go straight from the user's machine
with the user's own key, as its terms ask (§6.1, §3.2). Stadia Maps
lets geocoding results be stored only on its Standard plan or above,
and OpenFreeMap has no lookup. So only MapTiler names places:
`Provider::names_places`. Settings › Map says on every choice whether
it does, and LOCATION offers the lookup only while the provider chosen
can, and says where to choose one otherwise.

We didn't bundle a list of places to look positions up offline: it
would be a dataset to keep current with every release. Public
Nominatim allows one request a second for a whole application, summed
over its users, and discourages lookups from apps, so it is no default
either. A self-hosted Photon server is a later option.

**When a frame is placed, and only fields that are ours.** A frame
given a position by hand (a drop on the map, a dragged pin, a typed or
copied position, the camera's given back) has its place looked up for
where it now is, while the provider chosen names places. A field is
written where it is empty, or where it still reads the name looked up
for where the frame was: a pin moved from Paris to Sydney trades
Paris's names for Sydney's, and a field with no name at the new place
is emptied. What was typed, or came with the file, stays. The names
join the position's own undo step while it is the last one, so one
undo takes back a drop and its names together; a step taken in the
meantime leaves them a step of their own. An answer for a frame moved
again before it came is dropped, for the later move's lookup to fill.
Nothing is looked up at import, or for a frame whose position only
came with the file. LOCATION's Fill in from position does the same
for the chosen frames' empty fields, for frames placed before a key
was given, or placed by the camera.

**One request a place.** MapTiler's reverse lookup returns a feature
for each kind of place at the point, each with the larger places
around it as its context. A city is the municipality where there is
one (Paris, not its arrondissement), else the locality, place or joint
municipality. The state is the region, and the sublocation the
neighbourhood or municipal district, left out when it only repeats
the city. MapTiler's docs don't say which kinds are a city or a state,
so this mapping is ours and is checked against real answers. Names
come in the window's language where MapTiler has them.

Answers are kept by position rounded to four decimals, about ten
metres, and language, in `map-places.json` beside the tile cache, with
MapTiler's credit in the file as its terms ask. Frames taken within
that of each other share one request.

**Written together, undone together.** The lookups run one after
another off the window's thread. The fields are written once every
answer is in, and the writes are joined into one undo step, though
each frame gets its own names; a frame in two joined steps goes back
to where it was before the first. A refused key, a spent allowance or
no answer stops the run; what came back before is still written, and
the status line says which it was. A placement's lookup says nothing
on the status line when it goes well, as a drop says nothing either.

# Rename presets, and ask before replacing one

*2026-12-29*

A preset could not be renamed in the window, only by editing its file.
Looking into that found a worse fault. A preset's file name is its name
with everything but letters and digits made a dash, so "Portra 400" and
"Portra 400+" both come to `portra-400.gcp`. A save looked for a preset
of the same name, found none, and wrote to that file without looking at
what was in it: saving the second preset destroyed the first.

A save now writes over a preset only when the names match. Any other
name goes to the first free file, `portra-400-2.gcp` and so on, as a
move between groups and an import already did. A file that will not
read, such as one from a newer build, counts as taken. The save, the
import, the rename and a lookup by name share one comparison: the name
as it is shown, case aside. The save and the import compared case for
ASCII letters only, so "ÉTÉ" and "été" were two names to them and one
to a lookup.

A rename changes the name inside the file and leaves the file where it
is. Favorites and the default preset are kept by the file's path, so
they need no change, and the group is the folder the file is in. The
cost is a file name that no longer matches the preset's name, which
moves and imports could already cause. Only the `name` value is
changed. Reading the preset and saving it again would drop what this
build does not know, such as a slider a newer build added. The keys in
the file come out in alphabetical order.

The import sheet remembers its preset by name, so the rename updates
it, in the open window and in the settings file. History steps keep the
name the preset had when it was applied.

A renamed built-in preset is the user's. The next start does not write
over it or add it again. Settings then counts the built-in name as
missing, and **Restore** adds the original beside the renamed one.

The Save preset sheet asks before it replaces a preset. The question is
on the sheet and not in a second one, so the name can be corrected with
the checks still as they were. Enter does not answer it, as on the
overwrite and delete sheets. Replace takes the place of Save under the
pointer, so a click on it counts only half a second after the question
appears. Without that, a double-click on Save would answer it.

The rename checks the name as it is typed, as the sheets for a saved
filter and a new folder do: the reason in red under the field, and the
button off. The check reads the list in memory and uses the same
comparison as the store, which checks again against the disk when the
name is written. The sheet that names preset groups is the same one, so
a group's name is checked too. An empty field only turns the button
off, since a field is often emptied to type a new name.

`TextField` has an `error` for this. Its edge is red while there is
one, also when it has the focus, and a screen reader reads the reason
after the field's name. The sheets for collections, saved filters, new
folders and renaming a look set it too.

# Assigning flows

A flow is a reading stream rather than an area of the page: body text, footnotes,
info-boxes. `get_project` returns each flow with the user's description of it.

What you match those descriptions against is what the text IS. `get_page` gives each
carea's blocks with their kind and their text, and `get_block_image` shows how a stretch is
set when the words alone do not settle it. A carea's position is weak evidence here: body
text and a footnote share a column.

As with layouts, settle with the user first whether careas that already have a flow may be
changed -- `assign_flows` leaves them alone by default -- and if a flow has no description,
or one too vague to tell its stream from another's, ask them to write it in the project
Overview rather than inferring it from the name.

## For each page

1. `set_focus` on it.
2. `get_page`.
3. One `assign_flows` call with every carea you have decided about.

The result lists the careas still without a flow. The page is done only when that list is
empty.

## Merging

`assign_flows` can merge as it assigns, but a shared column is not a reason to merge for a
flow: two careas in one column can be body text and a footnote. Merge only careas that are
one stretch of one stream, and read `guide(["careas"])` first.

## Flows and layouts are two passes

Not one, and the order between them matters only in this: a pass that merged anything
leaves every consumed id stale. Call `get_page` again before the second pass over a page
you have just merged on.

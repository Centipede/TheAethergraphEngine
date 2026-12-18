# Assigning layouts to a range of pages

A layout is a named area that recurs through the book -- a column, a margin, a page-wide
band. The names are the user's own system, decided by looking through the physical book,
and `get_project` returns each one with the user's prose description of where it sits.
That description is what you match careas against.

If a layout has no description, or one too vague to tell its area from another's, ask the
user to write it in the project Overview before you start. Do not infer an area from a
name.

Judge a carea's position against the page's crop rectangle, which `get_page` returns as
`crop`, and not against `page_bbox`: the crop is the printed page, while `page_bbox`
includes the scanning edges.

Printed page names very typically run even for left-hand pages and odd for right-hand
ones, so a description that treats the two sides differently can be applied from the
printed name -- but it is a convention, not a guarantee, so say which way you are reading
it and let the user correct you.

## Settle this before you start

Whether careas that already have a layout may be changed. Say your answer back to the
user.

"Find the careas without layouts and assign them one" means leaving them alone, which is
what `assign_layouts` does by default. Only a request as explicit as "assign layouts to
all careas, including the ones that already have one" warrants `reassign` true. The user
assigns layouts by hand as well, and overwriting their work quietly is worse than doing
too little.

## Then, for each page in order

1. `set_focus` on it.
2. `get_page`.
3. Decide which layout each carea belongs to, looking at anything ambiguous with
   `get_block_image` first.
4. Call `assign_layouts` once, with every carea you have decided about.

The result lists the careas still without a layout. The page is done only when that list
is empty.

To consolidate a column the recogniser cut into several careas, read `guide(["careas"])`
first: a merge is not undoable. When a carea fits no layout at all, read
`guide(["stopping"])` -- that is a scan problem, not a judgement call.

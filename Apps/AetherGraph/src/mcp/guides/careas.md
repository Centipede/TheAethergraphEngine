# Consolidating careas

The recogniser routinely cuts one column into several careas, and `get_page` shows it.
`carea_clusters` groups the careas by the horizontal space they share, holds page-wide
bands apart from the columns so that one band crossing the page cannot chain every column
together, gives each vertical gap in multiples of the page's body leading, and says
whether a group is contiguous in document order.

Careas about a line apart whose left and right edges line up are one column. Careas
several lines apart, or whose edges do not line up, are separate areas.

## Before you merge

Only merge when the user has asked for careas to be consolidated, and say which careas you
mean to merge and why before you do it. A merge keeps only the first carea's id, flow and
layout, and drops the rest in silence; the only way back is restoring the page from its OCR
output, which loses every other edit on it.

Pass the group as one `assign_layouts` or `assign_flows` entry with `merge` true.

## What a merge refuses

Only a contiguous group can be merged. Where a group is not contiguous, the tool refuses
the whole call and names the careas in the way -- usually a heading or a band is sitting in
the middle of the column, and the honest answer is two careas both carrying that layout
rather than a reordered page.

Because a merge keeps only the first carea's values, a group whose careas carry different
layouts, or different flows, is also refused unless you pass `reassign` true.

A refused call writes nothing, so it is always safe to correct and retry.

## Afterwards

Every id consumed by a merge is stale. Call `get_page` again before the next pass over
that page, rather than reusing the list you already have.

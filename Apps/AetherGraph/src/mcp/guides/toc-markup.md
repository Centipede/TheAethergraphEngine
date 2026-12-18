# Marking a book up from its table of contents

Read the contents pages with `get_page_image` rather than `get_page`: they are usually
multi-column, and OCR interleaves the columns.

Before starting, ask the user how this book sets its headings, and turn what they say into
parameters rather than keeping it in your head -- "chapters appear as *Chapter 4:* above
the title" means `max_lines` 3 and `ignore_leading` `["Chapter"]`. Say back which
parameters you chose, so the user can correct you before a whole book is marked.

Then call `list_pages` once and keep the printed-name to stem mapping.

Work through the entries in book order. For each page:

1. `set_focus` on the page.
2. `find_heading_candidates` with every entry that cites that page, in one call.
3. `mark_heading` the runs that came back unique.

Look at anything ambiguous with `get_block_image` before marking it. Heading level is
usually carried by the typeface rather than by size, so compare two candidates as pictures
rather than reasoning from the metrics alone.

A page number in a table of contents is approximate: the heading sometimes sits on the
following page, and sometimes at the foot of the one before. Search a small window around
the cited page rather than concluding the heading is missing.

Where `find_heading_candidates` reports `split_needed`, the heading shares its block with
body text. `mark_heading` retypes whole blocks, so marking that block would turn the body
text into a heading too. Do not mark those. Report them as unmatched. Ask the user if you
should create a work item for each page with details on what the user must fix.

Keep a list of the entries you could not place, with the reason for each, and give the
user that list at the end. An honest miss list is worth more than a guess, because a wrong
heading is harder to find later than a missing one.

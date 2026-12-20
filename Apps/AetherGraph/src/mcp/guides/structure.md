# The structure tree

A book's sections, kept apart from its pages. `list_sections` returns the tree; everything
here takes a section's `path_full` (`ch4.main.sec2`), never its coded path.

Two addresses, and the difference matters:

- **path_full** identifies. Each ancestor's `path_id`, joined with dots.
- **path_coded** addresses. Each ancestor's `number_code`, joined with dots: `4.2`. Every
  section carries a code and no two compose the same path, so a coded path always resolves
  to one section -- which makes it safe to read back to the user and to accept from them.
  It is not an identity: renumbering a book moves it while `path_full` stays put.

Tell the user the coded path; pass `path_full` to tools.

## Codes

`number_sections` sweeps one level, rendering each section's position in that level's own
style -- which is how `IV.4.1` runs roman at chapter level and arabic below. Sections that
already have a code are left alone and listed under `skipped`, unless the user's wording
asked for a renumbering: "fill in the chapters that have no code" is the default, "renumber
all the chapters" is `reassign`. Say which reading you chose before starting.

A code is the bare code: `IV`, never `Chapter IV`. Codes are joined with dots, so the level
word would compose into `Chapter IV.4.1`. The word belongs in `title_prefix`, and only
where the book breaks its own pattern -- `Part One`, `Appendix A`.

A section with no code is a fault the tree reports under `problems`, not a case to fall
back on the `path_id` for. It is the one fault that does not stop a save, so a long book
can be worked through a section at a time.

## Flows

A flow is a parallel track inside a section -- footnotes, infoboxes, further reading --
rather than a tier of the book. `add_flows` reorganises sections to hold them: the section's
existing children move down into the book's default track, which rewrites their `path_full`
and changes no coded path, because the default track contributes no segment. That is what
makes it safe on a book somebody has already cited.

Flow names come from the project's vocabulary and nowhere else, so that a flow means the
same thing in every chapter. `get_project` lists them. A name the project does not list
refuses the whole call rather than leaving half a book under two conventions; if the user
wants a track the book does not list, ask them to add it in the project Overview.

Pass every section in one call -- all ten chapters at once, not ten calls.

## Headings and sections are never synced automatically

`mark_heading` adds a headline row and never a section. Which heading becomes a section,
and where it hangs, is the user's decision: a book that wants a flow level under each
chapter cannot have H2 headings filed under H1 by a machine. So the tree is built by hand,
yours or theirs, and nothing reconciles it behind you.

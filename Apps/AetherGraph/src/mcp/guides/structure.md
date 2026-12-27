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

## Names and codes, a list at a time

`change_section_properties` takes a list, one entry per section, each entry carrying its
own values. Work the titles out first -- read the pages, settle the wording with the user --
and then write the lot in one call rather than one call per chapter: the book is written
once, and a problem in the batch is reported against the whole of it.

Every `path_full` is read against the book as it stood before the call. A section named
twice, or an address the book does not hold, refuses the whole call and writes nothing, so
an entry cannot address a section by an address another entry in the same call creates --
renaming `ch4.sec1` to `ch4.intro` and then titling `ch4.intro` is two calls.

`reassign` is one flag for the whole call. Where some sections are to be overwritten and
others must keep what they have, that is two calls, not one with the flag on.

The report names every field it wrote and every one it left alone, so a call over forty
sections comes back long. That is a reason to size the batch to what you can read back to
the user, not a reason to split a settled list into forty calls.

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

## What a structure edit also writes

Once a section has been compiled, the book carries the mapping between the tree and the
blocks: one file per section under `sections/mappings/`, and an `in_section_pf` property on
every block of every page a section draws on. Both are derived, and every structure edit
rebuilds them in the same call that saves the tree. Three things follow that are worth
telling the user before a large edit rather than after:

- **Renaming a `path_id` rewrites pages.** `path_full` names the mapping files and the
  property on each block, so re-parenting or renaming a node rewrites the hOCR of every page
  beneath it. The text is untouched -- it is a relabelling -- but the files change, and on a
  long chapter that is hundreds of pages.
- **Deleting a section deletes its compiled output.** The mapping and the whole
  `compilations/<path_full>/` folder go with it, images included. The section's own
  properties are all that a later rebuild needs, so a section deleted by mistake is retyped
  rather than recovered. Ask before deleting a section that has been compiled.
- **A move keeps it.** A section that moves takes its compiled text with it, since nothing
  about a section's content depends on where it sits.

The report's `map` says what the pass did. A book nothing has been compiled from has no
mappings, and none of this happens at all.

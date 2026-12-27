# Section mapping — next steps

**Status December 27th 2026: the cache is in, and the mapping now appears by itself.** The core
landed on the 26th — `routes/projects/section_map.rs` derives the mapping,
`routes/projects/structure_commit.rs` is the one path a reshaped tree takes to disk, and
`AetherGraph.md` → *The mapping, as built* describes what they do. What follows that section's
account is what this file called for and what is left.

## Done

### The bootstrap

Both triggers used to be gated on mappings already existing, and the thing that was to create the
first one was Compile mode, which does not exist. `structure_commit` now asks the tree instead —
does it hold a section that is not orphaned and is linked to a headline — so promoting the first
headline writes `ch1.json` and the back-references in the same save. The page path keeps asking
`has_mappings`, which from that moment answers yes.

The guard is three questions, not one: the tree asks for mappings it has not got (create, and
repair a derived side somebody deleted), the signature below says something a mapping is derived
from moved (re-derive), or mappings exist that the tree no longer asks for (prune — deleting the
last section is precisely the case the first two answer no to).

### What it cost, measured

A release build, over a 400-page book of real 86 KiB pages — the length synthetic, the bytes not,
since the cost is bytes parsed per page. `cargo test measure_rebuild_cost -- --ignored --nocapture`
reproduces it, and reports nothing on a checkout with no `projects/` to read.

- 3.6 ms to parse one page, so 1.45 s of parsing in a 400-page sweep.
- 1.44 s for a sweep that confirmed what was already on disk, before the cache.
- 0.02 s for the same sweep reading through the cache.
- 3.45 s for a first build, which also writes a back-reference into all 400 pages.

### The facts cache

`pages/factscache.json`, as specified: whole `PageFacts` per page, stamped with the file they came
from and its mtime and length. **A cache file carries `cache` in its name.** A sweep stats each page
and parses only the movers. Missing, corrupt, half-written or from an older shape is a miss and
never a failure; deleting it costs one sweep. The back-reference write still parses the page it is
about to rewrite, which is rare after the first build and already counted as `pages_rewritten`.
`MapReport` gained `pages_parsed` beside `pages_read`, which is the figure to watch.

Two departures from the plan, both of them measurements. Figures throughout are from
[Timings.md](Timings.md), which is also where the diagnostic that produces them is described:

- **`before_on_disk` still parses its one page.** The plan had it answered from the cache.
  There is one cache file for the book, so a reader after a single page pays for all of it: 878 KiB
  at 2.2 KiB a page on the 400-page book, 3.0-3.4 ms to read and deserialise against 3.4-4.0 ms to
  parse the page. A wash at this length, and the two scale differently -- the parse is flat in the
  length of the book, the deserialise linear in it -- so the cache would lose from around five
  hundred pages on. Fingerprinting facts already in hand is 0.01 ms, which is why the sweep, holding
  the whole cache open, is where it pays.
- **Scope by stem is a correctness guard, not an optimisation.** The stamp already re-parses exactly
  the pages that were written. What it cannot see is two writes in the same millisecond that leave
  the file the same length — toggling a break hint does that — so a caller that knows it wrote a
  page says so, and `rebuild_touching` parses it whatever the stamp claims.

### The tree signature

`structure_commit` reads the tree it is replacing and compares signatures: every `path_full` in
order, and per section its headline, `is_orphaned`, `subsection_type` and `subsection_default_flow`.
Titles, `pure_title`, `title_prefix`, `is_suggested`, `is_linked` and `number_code` are out of it, so
renumbering a book end to end costs no sweep. A `path_id` change does, since it renames the file.

### Every write path

`section_map::sync_stems(projects_dir, machine_name, stems)` sits beside the `structure_sync` call
that each hOCR write path already made: the bulk save, auto-bridge by page and by block, the forced
rescan, `restore-original`, the PDF page import and the PDF text import. `auto_layout` needed
nothing — it is still a stub that writes no hOCR. `section_map::sync_book` covers what changes the
book without writing a page: the page database itself (renames, removals, inserts, reorders) and the
headline reconcile endpoint, which writes the tree through `structure_sync::apply` rather than
through `structure_commit`.

### Tests

Promoting a headline in an empty project writes a mapping; retitling and renumbering the whole book
sweeps nothing while moving a headline does; a second sweep parses nothing; touching one page
re-parses that page alone; a deleted cache rebuilds whole and comes out identical; a half-written
cache is ignored and replaced; a page written behind the mapping's back still reaches it; a caller
that says it wrote a page is believed over the stamp.

## Not doing

Per-section incremental rebuild. It needs an answer to "which sections did this change reach", which
a new headline makes unboundable, and a cached whole-book build is fast enough that the complexity
buys nothing.

## Still open

- **The compiler.** Compile mode's read-only half is built — the tree with a Content column on the
  left, the section read back from its mapping on the right, runs and all; see `Codex.md` →
  *Mode: Compile*, and `routes/projects/section_compile.rs`. What is left is the compiler proper:
  the button, the json/markdown/html output into `compilations/`, the images, and de-hyphenating
  what the scan broke across a line — real pages show `fæno- mener`, which the mapping is right to
  leave alone and a compiled text is not.
- **`edited.html` on discovery.** A rebuild writes `edited.html` for every page a mapping touches,
  so in a compiled book `storage::has_edits` reports true for pages nobody edited by hand, and a
  forced rescan warns about them. Creating `edited.html` the moment `original.html` appears, with
  the original kept only for emergency recovery, makes the whole question disappear. To settle with
  the planners.
- **path_id charset.** `a-z`, `0-9`, `-` and `_` only, because path_full names files. Nothing
  enforces it in `structure_validate` or the Codex editor yet; the only place the rule is applied is
  pruning, which refuses to delete a folder whose name is not shaped like a path_full.

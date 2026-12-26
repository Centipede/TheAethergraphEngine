# Section mapping — next steps

**Status December 26th 2026: the core is built.** `routes/projects/section_map.rs` derives
the mapping, `routes/projects/structure_commit.rs` is the one path a reshaped tree takes to
disk, and `AetherGraph.md` → *The mapping, as built* describes what the two of them do. What
follows is what the first cut deliberately left for later.

## The cost of a rebuild

`rebuild` parses the active hOCR of every page in the book, every time it runs — and it runs
on every structure save (where mappings exist) and on every page write whose fingerprint
moved. A 400-page book is 400 scraper parses per triggering edit. The guards keep it off the
hot path, so correcting a word costs one parse and no rebuild, but bridging a block,
retyping one, or renaming a chapter pays the full sweep.

A first cut, not a considered answer. It is the thing to fix next.

### Whole-book stays; the reading does not

The *build* has to stay whole-book: a section's stream is cut from the book's, so a heading
appearing on page 12 changes what every later page belongs to. But the build is pure and
works on `PageFacts` — vectors of ids, kinds, flows and break verdicts. It is the *reading*
of 400 HTML files to recover those facts that costs, and facts change one page at a time.

### The fix: cache the facts

A derived index beside the page database — `pages/blockfacts.json` — holding, per page, its
`PageFacts`, its fingerprint, and the hOCR file's mtime and length.

- A rebuild stats each page and re-parses only those whose mtime or length moved.
- Staleness by mtime, not by who called: rescan, PDF import, auto-flow and a hand edit in an
  editor all write hOCR, and none of them will remember to tell the cache.
- A pure cache: safe to delete, rebuilt on miss, a corrupt one ignored rather than fatal.
- The back-reference write still needs the page's HTML, so a page whose assignment changed
  is parsed then — rare after the first build, and already counted as `pages_rewritten`.
- `fingerprint_on_disk` stops parsing anything: the cached fingerprint is what
  `hocr_edit::persist` compares against.

### Two guards worth adding with it

- **A tree signature.** `structure_commit` rebuilds on any save. Only path_fulls, headline
  links, `is_orphaned`, `subsection_type` and `subsection_default_flow` can change a mapping,
  so a title sweep over forty sections should cost nothing. The same trick as the page
  fingerprint, applied to the tree.
- **Scope by stem.** Let a caller say which pages it wrote, so a bulk save re-parses those
  and trusts the cache for the rest.

## The write paths that skip the mapping

Several hOCR write paths call `structure_sync` and not the mapping: `save_all_pages`,
`auto_bridge_page`, `auto_bridge_block`, `auto_layout`, `auto_flow`, rescan, and the PDF text
import. Auto-bridge and auto-flow are the worst of them — breaks and tracks are precisely
what a mapping is derived from. The answer is one helper that every write path calls, the way
they already all call `structure_sync`, and it is affordable only once the cache exists,
which is why it belongs in the same piece of work.

## Order of work

1. Measure first: time a parse of a real page and a rebuild of a real book, and put the
   figures in the commit message. No optimisation on a guess.
2. The facts cache, with the mtime test, and the rebuild reading through it.
3. The tree signature in `structure_commit`.
4. The one helper, wired into every hOCR write path.
5. Tests: a second rebuild parses nothing; touching one page re-parses one page; a deleted
   cache rebuilds whole; a corrupt cache is ignored; auto-bridge updates a mapping.

## Not doing

Per-section incremental rebuild. It needs an answer to "which sections did this change
reach", which a new headline makes unboundable, and a cached whole-book build is fast enough
that the complexity buys nothing.

## Also still open

- **`edited.html` on discovery.** A rebuild writes `edited.html` for every page a mapping
  touches, so in a compiled book `storage::has_edits` reports true for pages nobody edited by
  hand, and a forced rescan warns about them. Creating `edited.html` the moment
  `original.html` appears, with the original kept only for emergency recovery, makes the
  whole question disappear. To settle with the planners.
- **path_id charset.** `a-z`, `0-9`, `-` and `_` only, because path_full names files.
  Nothing enforces it in `structure_validate` or the Codex editor yet; the only place the
  rule is applied is pruning, which refuses to delete a folder whose name is not shaped like
  a path_full.

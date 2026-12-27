# What the work costs

Measured figures, so that a decision about the mapping, the cache or a write path can be
argued from numbers rather than from a feeling about what ought to be slow. Everything
here is reproducible:

```bash
cd Apps/AetherGraph
cargo test --release measure_rebuild_cost -- --ignored --nocapture
```

The diagnostic is in `src/routes/projects/section_map/tests.rs`. It is `#[ignore]`d because
it is a measurement and not an assertion -- it builds a 400-page book out of a real scanned
page and prints what each step took.

**Conditions.** December 27th 2026, release build, a development laptop with a warm page
cache. The book is 400 pages, each a copy of `test-project/pages/hocr/side-005`: 86 KiB of
hOCR, 11 careas, 15 blocks. Ranges are across four runs; the spread is the machine, not the
code. A debug build is roughly twelve times slower -- 47.69 ms to parse a page against
3.9 ms -- which matters only in that nobody should take a timing from `cargo test` without
`--release`.

## The book

| What | Cost |
| --- | --- |
| Parse one page of hOCR | 3.5-4.3 ms |
| Parse all 400 | 1.4-1.7 s |
| Cold sweep: first mapping, 400 pages read and 400 rewritten with a back-reference | 3.4-3.9 s |
| Warm sweep through the cache: 400 pages read, 0 parsed, 0 rewritten | **0.02 s** |

The warm sweep is what the facts cache is for. Before it, a sweep that confirmed what was
already on disk still cost the full 1.4 s of parsing, and a structure save does one of
those.

## The facts cache

One file for the book, `pages/factscache.json`.

| What | Cost |
| --- | --- |
| On disk | 878 KiB, 2.20 KiB per page |
| Read the bytes | 0.17-0.38 ms |
| Read **and deserialise** | 3.0-4.1 ms |
| Fingerprint one page's facts, cache already in hand | 0.007-0.013 ms |
| Parse that one page instead | 3.4-4.4 ms |

This is why `before_on_disk` parses its page rather than asking the cache: a reader after a
single page pays for the whole file, which is a wash at 400 pages and a loss beyond roughly
five hundred, since the parse is flat in the length of the book and the deserialise is
linear in it. Where the cache pays is the sweep, which has it open anyway.

## One page write

A write that changes nothing a mapping is derived from -- a word-text fix, which is most of
an agent's run.

| Path | Cost |
| --- | --- |
| `persist`: reads the page again to learn what it used to say | 5.2-7.4 ms |
| `persist_knowing`: handed the `Before` the caller already had | 1.3-1.7 ms |

The difference is one parse of bytes the caller is holding. Every MCP write tool goes
through the second path. The HTTP handlers still take the first: they do parse the page on
the way in, but they mutate it in place and hand `save_and_report` only the result, so each
one would have to take its own `Before` straight after `parse_page`. Worth doing the day
the UI's edits are the ones in a hurry; an operator makes them one at a time.

## What costs a sweep at all

A page write sweeps only when its **fingerprint** moves, and a structure save only when the
**tree signature** moves. Both are deliberately narrow.

| A page edit that changes | Sweeps? |
| --- | --- |
| Word text, confidence, bounding boxes, line structure | no |
| A heading's level -- h1 to h2 | no, every heading is one `ContentKind` |
| A block's kind across kinds -- paragraph to heading, text to image | yes |
| Splitting, merging or removing a block | yes |
| A break verdict, either side -- what Bridge mode decides | yes |
| A carea's flow, or the careas' order | yes |
| The section back-reference the sweep itself writes into the page | no |

| A structure save that changes | Sweeps? |
| --- | --- |
| Titles, `pure_title`, `title_prefix` | no |
| `number_code` and everything composed from it, so renumbering a whole book | no |
| `is_suggested`, `is_linked` | no |
| A `path_id`, which renames the mapping file | yes |
| Orphaning or un-orphaning a section | yes |
| Flows against subsections, or the default flow | yes |
| Which headline a section hangs from | yes |

## Working in bulk

An agent's run is ten or twenty edits, and nothing in the write path batches across calls:
each one that moves a fingerprint sweeps. At 0.02 s a warm sweep that is a fifth of a second
for twenty structural edits, which is why there is no deferred sync point -- the machinery
for one exists (`rebuild_touching` already takes a list of stems), and it can be built the
day a run is visibly waiting.

Within a call there is nothing left to batch: an MCP write tool parses the page once, edits
it in memory however many times the call asks for, and writes once.

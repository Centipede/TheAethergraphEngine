# AetherGraph

AetherGraph is a tool implemented as a web service, but it runs as an executable directly on the computer used for work.

## Design

**Parts:**

- The backend tool with a web frontend. Language: Rust.
- The frontend UI. Language: HTML+JS and/or embedded Vue apps.
- Third-party tools: Tesseract primarily, plus olmOCR and Docling.
- Auxiliary microservices: I like to run Tesseract on a powerful computer and use a small laptop for AetherGraph. For that
  purpose, the system also provides a small executable that can be placed on a server and act as a bridge to AetherGraph.

**Data:**

A project is a folder with:

- A configuration file
- A number of page scan files
- A number of database JSON files: page database, structure database
- A number of OCR input files from external tools, such as Tesseract hOCR files, markdown from olmOCR, etc.

All data resides on the same computer on which AetherGraph is running.

## Concepts

- Section - a section of a book, which is a part of a chapter. Sections are nested inside chapters.
- Flow - a flow of content, which is a part of a section. Flows can be nested inside sections and sections can be nested inside flows.
- Page - a page of a book. Pages are nested inside chapters.
- hOCR careas - a rectangle on a page that belongs to a flow and a layout (unless there are no flows and/or layouts).
- hOCR blocks - either a textblock or an image. Blocks have type: image, paragraph, part, section, subsection, subsubsection ...

## Databases

### Page database

Contains information about page names, scanned image, dimensions etc.

### Per page folder

For each page there is a subfolder in
```
<project-folder>
  +--pages/
     +---pagedata.json
     +---hocr/
         +---<scan-filename-1>/
             +---original.html
             +---edited.html
     +---scans/
         +---<scan-filename-1>.jpg
         +---<scan-filename-2>.jpg
             ...
     +---thumbs/
         +---<scan-filename-1>.jpg
             ...
```

### Structure database

Though the documentation uses the term 'section', it is really meant to cover a mix of two concepts: **Flows** and **sections**.

This is best illustrated with an example:

```
<root>
  +--(S)chapter1
  |   +----(F)main
  |   |     +---(S)section1
  |   +----(F)infoboxes
  +--(S)chapter2
  |   +----(F)main
  |   +----(F)infoboxes
```

This is a book with two chapters and a similar top-level structure for each chapter: A _main_ flow and an _infoboxes_ flow.
What is a flow? Flows are _treated_ as sections but act as parallel sections or containers for subsections and content.

I.e., a section can contain text and optionally one of two subsection strategies:

- Child **sections**: Sequential collection of containers of content
- Child **flows**: Parallel collection of containers of content

👉 Either/or, no mixing inside of child strategies! 👈

In many textbooks you see this system where you have a main flow of content and a lot of margin boxes and inserted boxes with extra information.
Originally I simply discarded all those boxes which were not a strict part of the main flow. Later I moved them to top level flows.
But this design had the advantage of being able to bundle main-flow, footnotes, infoboxes, further reading, etc. into each chapter, which is also what a lot of books do.
This lowers the distance one has to jump to see infoboxes belonging to a chapter (remember, the section viewer doesn't adhere to a physical layout. The user is presented with the entire section at once).

The structure database really consists of two parts:
- Sections - the tree of sections/flows
- Headlines - pointers to all the pages that contain headlines which mark the beginning of new sections.

The reason one would want to maintain a list of headlines is to avoid having to parse hOCR for all pages on each operation.

#### Sections & flows

Curated list of sections / flows across the whole project.

Organised as a tree of section objects where each section object have these properties:

| Property | Required | As built | Description |
|---|---|---|---|
| **path_id** | yes | yes | Like machine name... unique within the scope of its parent. `ch4`. |
| **level** | yes | as `kind` | part, section, subsection ... |
| **type** | derived | not stored | section or flow. The parent's subsection_principle already says which of the two its children are, and a book cannot mix them under one parent, so a node's own type follows from where it sits. Storing it again would only make two fields that can disagree. |
| **number_code** | yes, except the default flow | yes | The human-facing code this section contributes to an abbreviated path. `IV` for "Chapter IV". The bare code only, never the level word: codes are joined with dots, so a number_code of "Chapter IV" would compose into "Chapter IV.4.1". **Unique among its siblings.** |
| **title** | yes | yes | The whole headline as the book prints it. "Chapter IV - The Mongol Invasion". Pure text, cleaned up... can be different from the OCR text in the associated headline. |
| **pure_title** | optional | yes | The human name with the bells and whistles stripped. "The Mongol Invasion". A book that numbers a chapter but does not name it has nothing to put here. |
| **title_prefix** | optional | yes | The printed designation. "Chapter IV". Normally composed from the level's title_word plus number_code; stored only where a book breaks its own pattern ("Part One", "Appendix A", a chapter whose designation the OCR renders as "IV ·"). |
| **is_floating** | yes | as `is_linked`, inverted | If yes, this section is not attached to a concrete headline. Usually, flows are not linked to headlines, sections are. It says nothing about content: a `footnotes` flow is handed its whole track and turns it into paragraphs. Having no headline costs a section its starting cut, never its blocks — which is to say it can have no *subsections*, since a subsection is a cut. |
| **is_orphaned** | yes | yes | If yes, the headline is no longer valid. They are only retained for survival's sake. |
| **linked_headline** | when not floating | as `headline` | The associated hOCR block element that causes this to exist: **page** and **block id** (hOCR block id). |
| **subsection_principle** | yes | as `subsection_type` | Section or flow: how subsections are organised. Either they come in _sequence (sections)_ or they are _parallel (flows)_, which basically means there is no concept of a first or last subsection. Use parallel sections for footnotes, boxes etc. A parent cannot have a mix of child sections and child flows. |
| **subsection_default_flow** | flows only | yes | The path_id of the default child flow — the track the viewer opens inline, that a bare coded path resolves to, and that the breadcrumb leaves out. **Obligatory whenever subsection_principle is flows**, and absent when it is sections. |
| **subsections** | yes, possibly empty | yes | Nested array of section objects. |

Two of those fields carry a rule that the table has no room for, and in both cases the rule is the
reason the field is not simply free text:

- **A number_code is generated, not typed.** It comes from the level's code_style, swept across the
  book over MCP, and is overridden by hand only where a book is irregular. A section without one is
  a validation error, not a case to fall back from. The one exception is a parent's default flow,
  which carries none — see *Flows and the coded path*.
- **The default flow is named by its parent.** subsection_default_flow sits on the parent rather
  than as a flag on each flow because the invariant is about the sibling set — exactly one default —
  which a per-node bool cannot enforce. Same reason subsection_principle lives there.

Two further addresses are derived by walking the tree rather than stored on a section. Both keep the
name Palimpsest already uses, since these are what travels across the handover:

- **path_full**: the machine path — each ancestor's path_id joined with dots, `ch4.sec4.subsec4`.
  Palimpsest routes its API on this one.
- **path_coded**: the human path — each ancestor's number_code joined with dots, `IV.4.1`. Because
  every section is required to carry a sibling-unique code, this is **total and unambiguous**: it
  always exists and always resolves to one section, which is what makes it safe to accept as typed
  input. It is still not the *identity* — codes move when a book is renumbered, and path_full is what
  Palimpsest routes and stores on. Guaranteed resolvable is not the same claim as stable.

Between them the five fields compose a section's name at whatever width is available: `IV.4.1`,
`Chapter IV`, `IV (The Mongol Invasion)`, or the full title. Lacking number_codes the user is forced
back onto path_ids and path_fulls wherever a section has to be named by hand.

As built (`routes/projects/models.rs`), every field above is stored, under the names the *As built*
column gives; validation, the Codex editor, the API and the MCP structure tools all carry them. What
is still missing is composition: `title` holds whatever the curator typed, title_prefix is another
hand-edited field, and nothing yet assembles a display title from the level's title_word plus a
number_code. The struct also carries one field this list does not — `is_suggested`, for a section
proposed rather than confirmed — which nothing currently sets.

#### Headlines

Curated list of headlines:

| Property | Required | As built | Description |
|---|---|---|---|
| **page** | yes | yes | Page name. |
| **block_id** | yes | yes | As always, one block must constitute the entire headline. Merge them if necessary. |
| **kind** | yes | yes, optional on old rows | The heading level the hOCR block carries - part, chapter, section ... Copied here so the list can be read and filtered by level without parsing hOCR, which is the whole point of keeping it. It is the one field of a headline that is a copy rather than a decision, so the sync owns it. Absent on rows written before the field existed; Assist mode's *Inject headlines* fills them in. |
| **linked_section** | yes | as `is_linked` | Fully qualified path... ch1.sec1.mainflow.point1 |
| **is_orphaned** | yes | via `is_linked` | If yes, the linked section no longer exists. |

As built, one `is_linked` bool stands in for both linked_section and is_orphaned: no path is stored
on a headline at all, and `structure_sync` resolves the link by walking the section tree instead.

All operations that can cause changes to potentially involved (page, block-id) for these sections must load the structure database and update both sections and headlines.

### Per section folder

Once the Codex's Compile mode has assembled a section, that section gets files of its own. None of
this goes into the structure database: `sectiondata.json` is parsed and revalidated on *any*
typographical structure edit, so it has to stay small enough to bear that on every one of them.
Per-section data therefore lives beside it, one file or folder per section, none of which the
structure editor ever has to read.

```
<project-folder>
  +--sections/
     +---sectiondata.json
     +---mappings/
         +---part1.ch7.sec1.point8.json
         +---part1.ch8.json
     +---compilations/
         +---part1.ch7.sec1.point8/
             +---section.json
             +---section.html
             +---section.md
             +---images/ (extracted images are stored here)
```

Three kinds of file, and only the first is curated:

- **sectiondata.json** — the structure database described above, sections and headlines together.
  Compile neither writes it nor adds to it.
- **mappings/** — one `<path_full>.json` per section, recording which page blocks make up which
  logical content block. Wholly derived from the pages; see below.
- **compilations/** — the assembled section, one folder per section. `section.json` is obligatory,
  since the Vue viewer loops over it; the other formats and the extracted images are products of the
  same run.

Where a mapping, `mappings/<path_full>.json`, looks like this:

```json
{
  "book_mn": "somebook",
  "path_full": "part1.ch7.sec1.point8",
  "content-blocks": [
    {
      "type": "paragraph",
      "blocks": [
        {
          "page": "20",
          "textblocks": ["par17", "par18"]
        }
      ]
    },
    {
      "type": "paragraph",
      "blocks": [
        {
          "page": "20",
          "textblocks": ["par19"]
        },
        {
          "page": "21",
          "textblocks": ["par1"]
        }
      ]
    },
    {
      "type": "image",
      "blocks": [
        {
          "page": "21",
          "textblocks": ["img1"]
        }
      ]
    }
  ]
}
```

Formats that we could consider support, all of them written into `compilations/<path_full>/`:
- JSON (obligatory, for quick rendering in Vue. It must be able to loop over the content blocks of a section.)
- Markdown 
- HTML

#### The mapping is derived, never edited

A mapping holds no decision of its own. Everything in it comes from work already done in Folios: the
careas of a page and the flow they belong to, the blocks inside them, and above all the continuations
that Bridge mode records as `break_from_preceding` and `break_from_following` on each block. Compile
reads those and joins what the pages already say belongs together — the second content block in the
example above is one paragraph only because `par19` on page 20 and `par1` on page 21 agree that there
is no break between them.

A wrong join is therefore never repaired in the mapping. It is repaired on the page, in Bridge mode,
and the mapping is rebuilt from the corrected blocks. That is what makes every mapping safe to delete
at any moment, and it is why the `original.html` / `edited.html` pairing of the hOCR folders has no
counterpart here: there is no hand-curated version of a mapping that a rebuild could destroy.

#### Two tabs, one book

The working arrangement this is designed around is two browser tabs on the same book: Folios → Bridge
in one, Codex → Compile in the other. The operator marks continuations on the pages in the first and
reads the assembled section in the second, going back and forth until the prose comes out whole.

Bridge mode is where the continuations are decided, so Bridge mode is what keeps the mapping current:
it writes the mapping as blocks are bridged, rather than leaving the work for whenever somebody next
asks Compile for a section. The Compile tab should then sense that the mapping on disk has changed,
rebuild the section, and show the result in the right-hand side of the working area. The round trip
costs the operator nothing that way — no refresh, no recompile button — which is the whole reason for
spreading the work across two tabs.

#### Blocks and mappings must stay in sync

A mapping is a live index into page-level blocks, and page-level blocks move. Edit mode merges and
splits them, Recognise regions rewrites a page wholesale, a rescan replaces its hOCR altogether. Any
of those can leave a mapping citing a block id that no longer exists — or, worse, one that has been
reused for different text, which nothing in the compiled output would reveal.

The rule the structure database already lives by extends to mappings: **every operation that can
change a (page, block id) pair must maintain the mappings that cite it**, in the same breath as it
maintains sections and headlines.

The sync runs both ways, and aggressively. Once a section exists, and with it a mapping, the blocks
on the page gain a property they did not carry before: the section they belong to. A page then holds
its own answer to "which sections is this page part of", so nothing has to read every mapping in the
project to find out, and Folios can colour a block by its section without consulting the structure
database at all.

Settled: it goes in the `title` microformat, as one more property.

```html
<p class="ocr_par" id="par19" title="bbox 94 1320 1520 1584; in_section_pf ch1.main.sec2">
```

The case for an attribute of its own was that this is a cross-reference AetherGraph maintains rather
than anything the OCR observed, and that the frontend could then select a section's blocks with one
selector instead of parsing a property string. Consistency won: flow and layout are the closest
analogue — also assigned by AetherGraph, also pointing at a project-level object — and both live in
`title` as `; flow main` (`hocr_parser/html.rs`). One place to look for a cross-reference on an hOCR
element is worth more than one convenient selector, and this is the rule for the next such field too.

Three consequences follow from the back-reference:

- **A move becomes a project-wide write.** path_full would now be written down in three places —
  mapping filenames, compilation folders, and every block of every page beneath the moved node — so
  re-parenting a chapter rewrites hOCR too. The Codex edits structure by the pick, in bulk, which
  makes this the ordinary case rather than the rare one.
- **Derived properties go in `edited.html`.** `original.html` stays as the OCR produced it, so the
  first compile of a section creates an edited copy of every page it touches, whether or not the
  operator has edited those pages by hand.
- **A block can be orphaned too.** A block citing a section that has since been deleted is the
  block-level counterpart of an orphaned headline. As built it is never left dangling: the rebuild
  runs inside the same save that deleted the section, so the property is cleared in the same breath.
  A dangling back-reference is therefore a bug rather than a state the model holds.

The headline block that opens a section carries the property too, pointing at the section it opens,
and appears in that section's mapping as a `heading` content block. The objection was that the
headlines list already records the link from the other side — the same objection that keeps **type**
off a section object — but it does not hold here. Leaving the heading out would make the mapping and
the back-references two *different* readings of one page instead of two spellings of the same one,
and that correspondence is what lets a page write be tested for "did this change anything a mapping
is derived from" without reading the book.

#### Moving a section renames its files

path_full names these files, and path_full is not fixed: moving a node in the Codex re-parents every
descendant and rewrites the path of each. The decision is that **a move renames** —
`mappings/<path_full>.json` and `compilations/<path_full>/` are renamed as part of the move itself,
for the moved section and for every descendant beneath it. Not left behind under the old name, and
not deleted for a later recompile to recreate: nothing about a section's content depends on where it
sits, so the compiled text is still correct after a move, and the operator should not have to
recompile a chapter to get back what moving it never changed.

The back-reference on the blocks is renamed in the same pass, for the same reason: the text it points
at has not changed either. Renaming therefore reaches every page the moved subtree draws on, which is
what makes a move the heaviest operation in the Codex — see *Blocks and mappings must stay in sync*.

#### path_id becomes a filename

Because path_full names files on disk, every path_id composing it has to be safe as a path segment:
**`a-z`, `0-9`, `-` and `_` only.** Lowercase is part of the rule rather than a matter of taste.
macOS and Windows treat `Sec1` and `sec1` as one name where Linux treats them as two, so a mixed-case
path_id would compile on one machine and collide on another — and the project is meant to be carried
between a laptop and a bigger machine. The rule is deliberately tighter than the one a project's
machine_name follows (`is_valid_machine_name`), which also admits uppercase and any Unicode letter.

As built, nothing enforces it: `structure_validate` checks that siblings do not share a path_id and
nothing further, and the Codex editor accepts whatever is typed into the field. The one place the
rule is applied is pruning: `section_map` refuses to delete a compilation folder whose name is not
shaped like a path_full, since that pass removes a directory tree and has no business trusting a
directory listing.

### The mapping, as built

`routes/projects/section_map.rs` holds all of it, built like `structure_sync`: a pure core over facts,
then a thin I/O wrapper.

**The machine.** The flow is the outer loop. A node whose children are parallel tracks hands each
track the blocks of the careas assigned to it, across every page, in document order; a node whose
children are sequential sections cuts its stream at its children's headlines; both recurse. That
order is not a detail. Because the stream is partitioned by track *before* `break_from_*` is read, a
footnote carea sitting between two body careas cannot interrupt a body paragraph that spans them.

**Joining.** Both sides of a boundary get a vote and the firmer one wins, so an operator's `assigned`
beats a detector's `suggested` whichever side it sits on. Equally firm and disagreeing is left as a
break, and so is silence: a page nobody has bridged compiles to one logical block per hOCR block.
Burying a doubtful join inside a compiled paragraph hides what Bridge mode is there to show.

**Scope.** A rebuild is whole-book, because a section's stream is cut from the book's: a heading
appearing on one page changes what every later page belongs to, so there is no honest way to rebuild
part of it. What keeps that affordable is a fingerprint of everything on a page the mapping is
derived from — carea tracks, block ids and kinds, both break verdicts, and nothing else.
`hocr_edit::persist` takes it from the file it is about to overwrite and compares it with what it
wrote, so correcting a word costs one page parse and no rebuild, while retyping a block, bridging
one, or moving a carea to another track triggers one. A book with no mappings at all pays nothing on
the page path: the question is not even asked.

A structure save asks a different question, because it is the save that has to *create* the first
mapping — gated on a mapping already existing, as it first was, nothing ever would. It asks the tree
instead: does it hold a section that is not orphaned and is linked to a headline. Promoting the first
headline therefore produces `ch1.json` and the back-references on the pages that carry it, and from
then on the page path's question answers yes too.

**The facts cache.** The build stays whole-book; the *reading* does not have to be. What a sweep
pays is parsing every page's hOCR to recover facts that change one page at a time, so the facts are
kept: `pages/factscache.json`, one entry per page, holding its careas with their tracks and the
blocks inside them, stamped with which of `edited.html` and `original.html` they came from and that
file's mtime and length. A sweep stats each page and parses only those whose stamp moved. Measured on
a 400-page book of real 86 KiB pages, a release build: 3.6 ms to parse one page, 1.44 s for a sweep
that parsed all of them, 0.02 s for the same sweep reading through the cache. Nothing in it is an
authority — missing, corrupt, half-written or written by an older build is a miss and never a
failure, and deleting it costs one sweep. Staleness is decided by the file and not by who called,
since a rescan, a PDF import, auto-flow and somebody editing the HTML in a text editor all write hOCR
and none of them will remember to tell a cache. A caller that knows it wrote a page can also say so,
and that page is parsed whatever its stamp claims: two writes in the same millisecond that leave the
file the same length are invisible to mtime and length both, which is exactly what toggling a break
hint does.

**The tree signature.** The page fingerprint's counterpart. In it are every `path_full` in order and,
per section, the headline it is cut at, whether it is orphaned, whether its children are tracks or
sections, and which track is the default; out of it is everything a reader sees and the mapping does
not. So renumbering a book from end to end — every `number_code`, every `path_coded`, every printed
designation — moves no mapping and costs no sweep, while changing a `path_id` does, because that
renames the file.

**Where it is called from.** Every path that writes a page or reshapes a tree, which is what the
cache bought: before it, calling the mapping from all of them was unaffordable, and only two did.
`hocr_edit::persist` is where a hand edit reaches disk, and it holds a before-and-after fingerprint,
so correcting a word costs one page parse and no sweep. `routes/projects/structure_commit.rs` is
where a tree does — the Codex's whole-tree PUT, its per-operation endpoints and the MCP structure
tools all go through it, where before each validated and wrote for itself. Validate, write, then
derive: by the time the mapping pass runs, the tree the operator asked for is already saved, so a
failed rebuild leaves stale mappings rather than a lost edit, and the next rebuild corrects them. The
rest — a bulk save, auto-bridge by page or by block, auto-flow, a rescan, a PDF text import — hold no
fingerprint and call `section_map::sync_stems` with the stems they wrote, beside the
`structure_sync` call they already made. A change to the page database itself calls
`section_map::sync_book`: renaming, removing, inserting or reordering pages writes no hOCR and still
moves the book's stream, which a mapping cites by page name and orders by the page database.

**A split inherits.** `split_block` hands both halves the section the block was in, since splitting a
paragraph moves no text off the page. A merge keeps the first block's, which it gets for free.

**What it costs.** Measured in [Timings.md](Timings.md), down to which edits move a
fingerprint and which move the tree signature, with the command that reproduces the figures.

**Reading it back.** `routes/projects/section_compile.rs` is the other direction: a mapping and the
pages it names, turned back into the words of one section. Not the compiler — nothing writes
`compilations/` yet, and it chooses no format and settles no editorial question — but it is what
makes the mapping checkable at all, since a content block that cites two pages comes out as one
paragraph. It is what the Codex's Compile mode shows, and it does not read the facts cache: the
cache holds ids, kinds and verdicts, and text is the one thing it leaves out.

**Pruning.** An orphaned or deleted section has its `mappings/<path_full>.json` and its whole
`compilations/<path_full>/` removed, images and all. Its properties stay in `sectiondata.json`, which
is everything an un-orphan needs, and the next rebuild restores the rest. A *moved* section is the
exception the decision above calls for: with no section identity to match on, a mapping about to be
deleted whose content blocks are identical to one just written under another name is that same
section at its new address, and its compilation folder is carried over rather than deleted.

## Level scheme

`path_id`, `number_code` and `title_prefix` all follow a pattern that belongs to the level rather
than to the section, so the scheme lives in the project's configuration file and the AetherGraph
worker must specify it:

```toml
[[levels]]
kind          = "chapter"
path_prefix   = "ch"           # → path_id      "ch4"
title_word    = "Chapter"      # → title_prefix "Chapter IV"
code_style    = "upper_roman"  # → number_code  "IV"
in_path_coded = true           # → the level appears in path_coded
```

| Key | Default | Description |
|---|---|---|
| **kind** | required | The level this entry governs — part, chapter, section, subsection ... |
| **path_prefix** | required | Prepended to the ordinal to make a path_id. |
| **title_word** | required | The word this book uses for the level, for composing a title_prefix. |
| **code_style** | `arabic` | How number_code is rendered here — arabic, upper_roman, lower_roman, upper_alpha, lower_alpha. Being per level is the point: it is what lets `IV.4.1` run roman at chapter level and arabic below, which is ordinary in print. |
| **in_path_coded** | `true` | Whether the level contributes a segment to path_coded at all. |

A level the configuration file says nothing about is not an error: it falls back to a conventional
scheme for its kind, so `project.toml` stays empty until somebody has an opinion about a particular
tier. Seeding every new project with a full scheme instead would leave books made before the scheme
existed composing different codes from books made after, for no reason the operator can see.

### Omitting a level from the coded path

A whole level can be dropped from path_coded when its codes carry no information. Some books number
parts and chapters independently:

```
Part 1: Ch 1, Ch 2, Ch 3
Part 2: Ch 4, Ch 5, Ch 6
```

The chapter number alone is already unambiguous here, so the library owner may well prefer `4.1` to
`2.4.1`. The part is real structure — worth keeping in path_full and in the section viewer — but it
is noise in a citation. `in_path_coded = false` on the part level drops it.

This is a property of the level, never of the section. Dropping a level is a deliberate editorial
choice about a whole tier of the book, and a section is not the place to express it: a section with
no code is simply invalid. Palimpsest, written when codes were laborious to assign, composes each
segment as `number_code if number_code else path_id` (`vault/models/structure.py`,
`full_path_coded()`) — so a blank code there quietly falls back to the machine code. AetherGraph does
not need that safety net and should not inherit it; every section it hands over carries a code, so
the fallback branch never fires.

Which leaves exactly one mechanism per concern, and no overloaded blanks:

| To drop | Use | Scope |
|---|---|---|
| a whole tier | `in_path_coded = false` | the level |
| one parallel track | `subsection_default_flow` | the parent |
| anything else | — | a missing code is a validation error |

There is precedent for the behaviour, though not for configuring it: `full_path_coded()` already
discards the first ancestor unconditionally, because the flow root is not part of anybody's chapter
numbering. Which raises the handover question — Palimpsest recomputes the coded path from its own
tree, so a level AetherGraph omits comes back unless either the export hands over path_coded
precomputed, or the per-level flag travels with the book.

### Flows and the coded path

A flow is a logical container, so it contributes nothing to path_coded: `ch4.main.sec2.point5` codes
to `4.2.5`, not `4.main.2.5`. That is what being invisible means in practice.

Which raises the question the old design never had to answer, because it discarded the boxes. When a
chapter has several flows, `ch4.main.sec2.point5` and `ch4.infoboxes.sec2.point5` both code to
`4.2.5`. The collision is not new: `full_path_coded()` drops only the first ancestor, so old-style
`main.ch4.sec2.point5` and `infoboxes.ch4.sec2.point5` collided in exactly the same way. Putting
flows under the chapter does not create it — it makes it visible, by placing both flows where a
reader meets them at once.

The rule: **one flow per parent is the default, and only the default is transparent.**

- `ch4.main.sec2.point5` → `4.2.5` — the default contributes nothing
- `ch4.infoboxes.sec2.point5` → `4.ib.2.5` — any other flow contributes its own number_code

A flow is transparent because it is *named* in subsection_default_flow, not because its code happens
to be blank. The default flow carries no number_code at all — it is the single node in the tree
exempt from the requirement — and every other flow carries one exactly as a section does. The
operator picks which track is the body; `main` and `ib` above are nothing but that choice written
down, and `main` is no longer a reserved word.

The handover still has to be settled. Palimpsest composes `number_code if number_code else path_id`
for every ancestor and knows nothing of section_type, so a codeless default flow renders downstream
as `4.main.2.5` — the ghost, returned through the fallback that was meant to be a kindness. Either
the Bindery hands over path_coded precomputed, or `full_path_coded()` learns to skip a parent's
default flow. Same question as the omitted levels above, and the same two answers.

The same rule governs what the user sees, so there is no per-surface decision about whether to show
a flow. It is invisible exactly when it is the default:

- **Breadcrumb**: `Chapter IV › §2 › point 5`, against `Chapter IV › Infoboxes › §2 › point 5`
- **Codex outline**: the default flow is a band with an empty code column; other flows are ordinary
  rows carrying codes. The empty column is itself the sign that a node is logical, not numbered.
- **Section viewer**: the default flow inline, the others as labelled tracks beside it.

One further property is worth having on purpose: with the default transparent, `ch4.main.sec2` and
`ch4.sec2` — sections straight under the chapter, no flow at all — both code to `4.2`. Interposing a
flow level later therefore rewrites path_full but changes no coded path, which is precisely the
restructuring this design is migrating towards. It also means a chapter with no parallel tracks
needs no flow node at all, which is the end of the mandatory *main*.

### What the guarantees buy

Five invariants, all of them cheap to enforce and to sweep over MCP:

1. Every section carries a number_code.
2. A number_code is unique among its siblings.
3. A parent organised into flows names one of them in subsection_default_flow.
4. The default flow carries no code; every other flow carries one.
5. No two sections compose the same path_coded.

Together they make path_coded **total and unambiguous**: every section has one, and no two sections
share one. That is what lifts a coded path from a label you print to a thing a user can type. It does
not make it an identifier — renumbering a book moves codes while path_full stays put — so the rule
stays: path_full identifies, path_coded addresses.

The fifth does not follow from the second, which is why it is listed separately. Sibling-uniqueness
is checked against a section's own siblings, but omitting a tier collapses sections that were never
siblings into the same coded path. A book that restarts its chapter numbering inside each part —

```
Part 1: Ch 1, Ch 2, Ch 3
Part 2: Ch 1, Ch 2, Ch 3
```

— has perfectly unique codes at every tier, and dropping the part tier still maps two different
chapters onto `1`. So `in_path_coded = false` is not always available: it is offered only where the
levels beneath the omitted tier are numbered continuously through it, which is the case in the
worked example further up but not here. Uniqueness has to be checked on the composed path, after
omissions are applied, not on the codes going in.

The invariants also mean ambiguity is prevented rather than reported. An earlier draft of this
section had the Codex warning about two sibling flows that both resolve to the same coded path; with
the default obligatory and codes required, that structure cannot be saved in the first place. The
remaining use for reacting to ambiguity in the UI is kinder than that: resolving what a user *typed*
against a tree that is itself unambiguous — abbreviations, a dropped tier, a code that moved in a
renumbering.

## Workflow

1. Create a project and open it.
2. Fill in the necessary metadata in the [Overview](Overview.md): author, title, physical dimensions, etc.
3. Ingest scans in the [Ingestor](Ingestor.md) and set up page metadata.
4. Mark physical properties of the pages in [Folios](Folios.md).
   These include crop areas, images, headers, columns, etc. There are helper tools for those tasks.
5. Check and edit the overall structure in [Codex](Codex.md).
   This entails assigning machine names to sections, short codes, usage hints, etc.
6. Export the project in the [Bindery](Bindery.md).

## Configuration

Sensitive configuration, such as API keys, is stored in a TOML file in the platform's standard configuration directory:

| Platform | Path                                                   |
|----------|--------------------------------------------------------|
| macOS    | `~/Library/Application Support/aethergraph/secrets.toml` |
| Linux    | `~/.config/aethergraph/secrets.toml`                     |
| Windows  | `%APPDATA%\aethergraph\secrets.toml`                     |

The file is created with `0600` permissions on Unix, meaning owner read/write only. In memory, secret values are wrapped in
`secrecy::Secret<String>` to prevent accidental exposure in logs or debug output.

## Workflow considerations

### Section creation workflow

Personal tastes matter here, but different projects can require different section-creation workflows.

#### Example: Book with irregular division into parts, chapters, subchapters, and sub-subchapters

A four-level partitioning is not unusual. Since a simple script cannot create the overall structure beforehand, I would
probably prefer to manually mark all the headers on each page and then gather them into a structure in one step.

#### Example: Modern textbook with predefined subchapters

Some modern textbooks use an almost predefined chapter subdivision. For example, *Arabs and Israelis* has these subchapters
for each chapter: Main Developments, Narratives, References, etc., along with these intermingling flows: Main/body,
Key Development, Key Figure, and Key Document.

In this case, I need to be able to pre-create the section structure, preferably using Python scripting.
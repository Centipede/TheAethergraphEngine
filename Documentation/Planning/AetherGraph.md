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
- **path_id**: like machine name... unique within the scope of its parent. `ch4`.
- **level**: part, section, subsection ...
- **type**: section or flow
- **number_code**: the human-facing code this section contributes to an abbreviated path. `IV` for
  "Chapter IV". The bare code only, never the level word: codes are joined with dots, so a
  number_code of "Chapter IV" would compose into "Chapter IV.4.1". **Required, and unique among its
  siblings.** Generated from the level's code_style, swept across the book over MCP, overridden by
  hand where a book is irregular; a section without one is a validation error, not a case to fall
  back from. The one exception is the default flow, which carries none — see *Flows and the coded
  path*.
- **title**: the whole headline as the book prints it. "Chapter IV - The Mongol Invasion". Pure
  text, cleaned up... can be different from the OCR text in the associated headline.
- **pure_title**: the human name with the bells and whistles stripped. "The Mongol Invasion".
  Optional: a book that numbers a chapter but does not name it has nothing to put here.
- **title_prefix**: the printed designation. "Chapter IV". Optional, and normally composed from the
  level's title_word plus number_code; stored only where a book breaks its own pattern ("Part One",
  "Appendix A", a chapter whose designation the OCR renders as "IV ·").
- **is_floating**: if yes, this section is not attached to a concrete headline. Usually, flows are not linked to headlines, sections are.
- **is_orphaned**: if yes, the headline is no longer valid. They are only retained for survival's sake
- **linked_headline**: the associated hOCR block element that causes this to exist
  - page
  - block id (hOCR block id)
- **subsection_principle** (section or flow): how subsections are organised. Either they come in _sequence (sections)_ or they are _parallel (flows)_, which basically means there is no concept of a first or last subsection. Use parallel sections for footnotes, boxes etc.
  - A parent cannot have a mix of child sections and child flows. 
- **subsection_default_flow**: the path_id of the default child flow — the track the viewer opens
  inline, that a bare coded path resolves to, and that the breadcrumb leaves out. **Obligatory
  whenever subsection_principle is flows**, and absent when it is sections. It sits on the parent
  rather than as a flag on each flow because the invariant is about the sibling set — exactly one
  default — which a per-node bool cannot enforce. Same reason subsection_principle lives here.
- **subsections**: nested array of section objects.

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

As built, a section object carries `path_id`, `kind` and `title` only; `number_code`, `pure_title`
and `title_prefix` are not implemented yet, and `title` currently holds whatever the curator typed.

#### Headlines

Curated list of headlines:
- **page**: page name
- **block_id**: as always, one block must constitute the entire headline. Merge them if necessary.
- **kind**: the heading level the hOCR block carries - part, chapter, section ... Copied here so the
  list can be read and filtered by level without parsing hOCR, which is the whole point of keeping
  it. It is the one field of a headline that is a copy rather than a decision, so the sync owns it.
  Absent on rows written before the field existed; Assist mode's *Inject headlines* fills them in.
- **linked_section**: fully qualified path... ch1.sec1.mainflow.point1
- **is_orphaned**: if yes, the linked section no longer exists. 

As built, a headline carries `is_linked` (a bool) in place of `linked_section` and `is_orphaned`;
`structure_sync` resolves the link by walking the section tree instead. 

All operations that can cause changes to potentially involved (page, block-id) for these sections must load the structure database and update both sections and headlines.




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

- **kind**: the level this entry governs — part, chapter, section, subsection ...
- **path_prefix**: prepended to the ordinal to make a path_id.
- **title_word**: the word this book uses for the level, for composing a title_prefix.
- **code_style**: how number_code is rendered here — arabic, upper_roman, lower_roman, upper_alpha,
  lower_alpha. Being per level is the point: it is what lets `IV.4.1` run roman at chapter level and
  arabic below, which is ordinary in print.
- **in_path_coded**: whether the level contributes a segment to path_coded at all.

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